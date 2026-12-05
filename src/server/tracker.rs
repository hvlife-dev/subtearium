use crate::server::evaluator::search_single;
use crate::server::misc::{detect_lyric_status, is_synced, log, sync_plain_lyric_extension};
use crate::server::state::{
    read_state, write_state, AppState, CleanupCandidate, CleanupReason, CleanupResult, SongStatus,
};
use futures::stream::{self, StreamExt};
use lofty::file::FileType;
use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// Returns true if `path` has an audio extension supported by `lofty`.
/// Uses `FileType::from_ext` (case-insensitive) plus container-probed audio extensions
/// (`adts`, `oga`) handled via `Probe::guess_file_type`.
pub fn is_supported_audio(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };

    if FileType::from_ext(ext).is_some() {
        return true;
    }

    matches!(ext.to_ascii_lowercase().as_str(), "adts" | "oga")
}

// remove key from library, if physical song disappeared
pub async fn cleanup(state: &AppState) {
    let (workdir, paths_to_check): (String, Vec<String>) = {
        let data = read_state(state);
        (data.workdir.clone(), data.library.keys().cloned().collect())
    };

    let missing_paths = tokio::task::spawn_blocking(move || {
        // Guard against temporarily unmounted/disconnected network shares wiping the library state.
        if !Path::new(&workdir).exists() {
            return Vec::new();
        }
        paths_to_check
            .into_iter()
            .filter(|path| !Path::new(path).exists())
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();

    if !missing_paths.is_empty() {
        let mut data = write_state(state);
        for path in missing_paths {
            data.library.remove(&path);
        }
        data.library.shrink_to_fit();
        data.library_version = data.library_version.wrapping_add(1);
    }
}

// walk through every file in a library
pub async fn update_library(root_path: &str, state: &AppState, search_new: bool) {
    let concurrency_limit = 4;
    let (base_client, active, plain_as_txt, locked_paths) = {
        let data = read_state(state);
        let client = if search_new {
            Some(data.client.clone())
        } else {
            None
        };
        let locked: HashSet<String> = data
            .library
            .iter()
            .filter_map(|(path, status)| {
                if *status == SongStatus::Locked {
                    Some(path.clone())
                } else {
                    None
                }
            })
            .collect();
        (client, data.active, data.plain_as_txt, locked)
    };

    let root = root_path.to_string();
    let (scanned_entries, migrated_count) = tokio::task::spawn_blocking(move || {
        let mut migrated = 0usize;
        let entries = WalkDir::new(root)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_file())
            .filter(|e| is_supported_audio(e.path()))
            .filter_map(|e| {
                let path = e.path();
                let path_str = path.to_str()?.to_string();
                if active
                    && !locked_paths.contains(&path_str)
                    && sync_plain_lyric_extension(path, plain_as_txt)
                {
                    migrated += 1;
                }
                let status = detect_lyric_status(path);
                Some((path_str, status))
            })
            .collect::<Vec<_>>();
        (entries, migrated)
    })
    .await
    .unwrap_or_default();

    if migrated_count > 0 {
        let target_ext = if plain_as_txt { ".txt" } else { ".lrc" };
        log(
            state,
            1,
            &format!(
                "Converted {} plain lyric file(s) to {}",
                migrated_count, target_ext
            ),
        );
    }

    let mut new_paths = Vec::new();
    {
        let mut data = write_state(state);
        let mut changed = false;
        for (path, status) in scanned_entries {
            if let Some(existing) = data.library.get_mut(&path) {
                if *existing == SongStatus::Locked {
                    continue;
                }

                // allows detecting lrc deletion, while preserving TagErr/NoResult
                if status == SongStatus::Unaccounted
                    && (*existing == SongStatus::TagErr || *existing == SongStatus::NoResult)
                {
                    continue;
                }

                if *existing != status {
                    *existing = status;
                    changed = true;
                }
            } else {
                data.library.insert(path.clone(), status);
                new_paths.push(path);
                changed = true;
            }
        }
        if changed {
            data.library_version = data.library_version.wrapping_add(1);
        }
    }

    if let Some(client) = base_client {
        stream::iter(new_paths)
            .for_each_concurrent(concurrency_limit, |path| {
                let client_clone = client.clone();
                async move {
                    let active = read_state(state).active;
                    if active {
                        let _ = search_single(state, &client_clone, &path).await;
                    }
                }
            })
            .await;
    }
}

pub async fn save_library(state: &AppState) -> bool {
    let toml_result = {
        let data = read_state(state);
        toml::to_string(&*data)
    };

    if let Ok(toml_string) = toml_result {
        let _ = tokio::fs::create_dir_all("data").await;
        let tmp_path = "data/db.toml.tmp";
        if tokio::fs::write(tmp_path, toml_string).await.is_ok()
            && tokio::fs::rename(tmp_path, "data/db.toml").await.is_ok()
        {
            return true;
        }
    }

    log(state, 3, "Saving service state failed");
    false
}

fn is_file_empty(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if meta.len() == 0 {
        return true;
    }
    if meta.len() > 4096 {
        return false;
    }
    fs::read_to_string(path)
        .map(|s| s.trim().is_empty())
        .unwrap_or(false)
}

fn stem_key(path: &Path) -> (PathBuf, OsString) {
    (
        path.parent().unwrap_or_else(|| Path::new("")).to_path_buf(),
        path.file_stem().unwrap_or_default().to_os_string(),
    )
}

/// Scans `root_path` for duplicate, empty, and orphaned lyric files without mutating disk.
/// Respects locked tracks and never flags unrelated `.txt` files (such as READMEs or rip logs).
pub fn scan_cleanup_candidates(
    root_path: &str,
    plain_as_txt: bool,
    locked_paths: &HashSet<String>,
) -> Vec<CleanupCandidate> {
    let mut audio_files = Vec::new();
    let mut audio_stems = HashSet::new();
    let mut lrc_files = Vec::new();

    for entry in WalkDir::new(root_path)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
    {
        let path = entry.path();
        if is_supported_audio(path) {
            audio_stems.insert(stem_key(path));
            audio_files.push(path.to_path_buf());
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("lrc"))
        {
            lrc_files.push(path.to_path_buf());
        }
    }

    let mut candidates: BTreeMap<String, CleanupReason> = BTreeMap::new();

    for audio in &audio_files {
        if audio
            .to_str()
            .is_some_and(|s| locked_paths.contains(s))
        {
            continue;
        }

        let lrc = audio.with_extension("lrc");
        let txt = audio.with_extension("txt");
        let lrc_exists = lrc.is_file();
        let txt_exists = txt.is_file();
        let lrc_empty = lrc_exists && is_file_empty(&lrc);
        let txt_empty = txt_exists && is_file_empty(&txt);

        if lrc_empty && let Some(s) = lrc.to_str() {
            candidates.insert(s.to_string(), CleanupReason::EmptyLyric);
        }
        if txt_empty && let Some(s) = txt.to_str() {
            candidates.insert(s.to_string(), CleanupReason::EmptyLyric);
        }

        if lrc_exists && !lrc_empty && txt_exists && !txt_empty {
            if is_synced(&lrc) {
                if let Some(s) = txt.to_str() {
                    candidates.insert(s.to_string(), CleanupReason::DuplicateSynced);
                }
            } else if plain_as_txt {
                if let Some(s) = lrc.to_str() {
                    candidates.insert(s.to_string(), CleanupReason::DuplicatePlain);
                }
            } else if let Some(s) = txt.to_str() {
                candidates.insert(s.to_string(), CleanupReason::DuplicatePlain);
            }
        }
    }

    for lrc in lrc_files {
        if !audio_stems.contains(&stem_key(&lrc))
            && let Some(s) = lrc.to_str()
        {
            candidates
                .entry(s.to_string())
                .or_insert(CleanupReason::OrphanedLrc);
        }
    }

    candidates
        .into_iter()
        .map(|(path, reason)| CleanupCandidate { path, reason })
        .collect()
}

/// Safely deletes only verified `.lrc`/`.txt` files located inside `root_path` that do not belong to locked tracks.
pub fn delete_cleanup_files(
    root_path: &str,
    paths: Vec<String>,
    locked_paths: &HashSet<String>,
) -> CleanupResult {
    let Ok(canon_root) = fs::canonicalize(root_path) else {
        return CleanupResult {
            removed: 0,
            failed: paths.len(),
        };
    };

    let locked_stems: HashSet<(PathBuf, OsString)> = locked_paths
        .iter()
        .filter_map(|p| fs::canonicalize(p).ok())
        .map(|p| stem_key(&p))
        .collect();

    let mut removed = 0;
    let mut failed = 0;

    for path_str in paths {
        let path = Path::new(&path_str);
        let valid_ext = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("lrc") || e.eq_ignore_ascii_case("txt"));

        if !valid_ext {
            failed += 1;
            continue;
        }

        let Ok(canon_path) = fs::canonicalize(path) else {
            failed += 1;
            continue;
        };

        if !canon_path.starts_with(&canon_root)
            || !canon_path.is_file()
            || locked_stems.contains(&stem_key(&canon_path))
        {
            failed += 1;
            continue;
        }

        if fs::remove_file(&canon_path).is_ok() {
            removed += 1;
        } else {
            failed += 1;
        }
    }

    CleanupResult { removed, failed }
}

#[cfg(test)]
mod tests {
    use super::{delete_cleanup_files, is_supported_audio, scan_cleanup_candidates};
    use crate::server::state::CleanupReason;
    use std::collections::HashSet;
    use std::fs;
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(name: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("subtearium_cleanup_{name}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn recognizes_lofty_and_probed_audio_extensions_case_insensitively() {
        for ext in [
            "aac", "adts", "aiff", "aif", "afc", "aifc", "ape", "flac", "mp3", "mp2", "mp1",
            "mp4", "m4a", "m4b", "m4p", "m4r", "m4v", "3gp", "mpc", "mp+", "mpp", "ogg", "oga",
            "opus", "spx", "wav", "wave", "wv", "FLAC", "MP3", "M4A", "OGA", "ADTS",
        ] {
            let file = format!("track.{ext}");
            assert!(
                is_supported_audio(Path::new(&file)),
                "expected {file} to be supported"
            );
        }
    }

    #[test]
    fn rejects_non_audio_and_sidecar_extensions() {
        for ext in ["lrc", "txt", "jpg", "png", "wvc", "cue", "nfo", "m3u"] {
            let file = format!("track.{ext}");
            assert!(
                !is_supported_audio(Path::new(&file)),
                "expected {file} to be rejected"
            );
        }
        assert!(!is_supported_audio(Path::new("no_extension")));
    }

    #[test]
    fn scans_all_cleanup_categories_and_respects_locks_and_unrelated_txt() {
        let dir = make_temp_dir("scan");

        // 1. Synced .lrc + duplicate .txt -> flags .txt
        let s1 = dir.join("01_synced.flac");
        fs::write(&s1, b"audio").unwrap();
        fs::write(dir.join("01_synced.lrc"), "[00:01.00]Synced").unwrap();
        fs::write(dir.join("01_synced.txt"), "Plain duplicate").unwrap();

        // 2. Plain .lrc + plain .txt -> flags .lrc when plain_as_txt=true, .txt when false
        let s2 = dir.join("02_plain.mp3");
        fs::write(&s2, b"audio").unwrap();
        fs::write(dir.join("02_plain.lrc"), "Plain lrc").unwrap();
        fs::write(dir.join("02_plain.txt"), "Plain txt").unwrap();

        // 3. Empty .lrc -> flags EmptyLyric
        let s3 = dir.join("03_empty.ogg");
        fs::write(&s3, b"audio").unwrap();
        fs::write(dir.join("03_empty.lrc"), "   \n").unwrap();

        // 4. Orphaned .lrc -> flags OrphanedLrc
        fs::write(dir.join("04_orphan.lrc"), "[00:01.00]Ghost").unwrap();

        // 5. Unrelated README.txt -> must NOT be flagged
        fs::write(dir.join("README.txt"), "Album notes").unwrap();

        // 6. Locked track with duplicates -> must NOT be flagged
        let s6 = dir.join("06_locked.flac");
        fs::write(&s6, b"audio").unwrap();
        fs::write(dir.join("06_locked.lrc"), "Locked plain").unwrap();
        fs::write(dir.join("06_locked.txt"), "Locked txt").unwrap();

        let mut locked = HashSet::new();
        locked.insert(s6.to_str().unwrap().to_string());

        let root = dir.to_str().unwrap();

        let res_txt = scan_cleanup_candidates(root, true, &locked);
        assert_eq!(res_txt.len(), 4);
        assert!(res_txt.iter().any(|c| c.path.ends_with("01_synced.txt")
            && c.reason == CleanupReason::DuplicateSynced));
        assert!(res_txt.iter().any(|c| c.path.ends_with("02_plain.lrc")
            && c.reason == CleanupReason::DuplicatePlain));
        assert!(res_txt.iter().any(|c| c.path.ends_with("03_empty.lrc")
            && c.reason == CleanupReason::EmptyLyric));
        assert!(res_txt.iter().any(|c| c.path.ends_with("04_orphan.lrc")
            && c.reason == CleanupReason::OrphanedLrc));

        let res_lrc = scan_cleanup_candidates(root, false, &locked);
        assert!(res_lrc.iter().any(|c| c.path.ends_with("02_plain.txt")
            && c.reason == CleanupReason::DuplicatePlain));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_cleanup_files_enforces_root_ext_and_lock_boundaries() {
        let dir = make_temp_dir("delete");
        let outside = make_temp_dir("outside");

        let ok_lrc = dir.join("orphan.lrc");
        let audio = dir.join("song.flac");
        let locked_audio = dir.join("locked.flac");
        let locked_txt = dir.join("locked.txt");
        let outside_lrc = outside.join("escape.lrc");

        fs::write(&ok_lrc, "orphan").unwrap();
        fs::write(&audio, b"audio").unwrap();
        fs::write(&locked_audio, b"audio").unwrap();
        fs::write(&locked_txt, "locked").unwrap();
        fs::write(&outside_lrc, "outside").unwrap();

        let mut locked = HashSet::new();
        locked.insert(locked_audio.to_str().unwrap().to_string());

        let result = delete_cleanup_files(
            dir.to_str().unwrap(),
            vec![
                ok_lrc.to_str().unwrap().to_string(),
                audio.to_str().unwrap().to_string(),
                locked_txt.to_str().unwrap().to_string(),
                outside_lrc.to_str().unwrap().to_string(),
            ],
            &locked,
        );

        assert_eq!(result.removed, 1);
        assert_eq!(result.failed, 3);
        assert!(!ok_lrc.exists());
        assert!(audio.exists());
        assert!(locked_txt.exists());
        assert!(outside_lrc.exists());

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&outside);
    }
}
