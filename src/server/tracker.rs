use crate::server::evaluator::search_single;
use crate::server::misc::{detect_lyric_status, log, sync_plain_lyric_extension};
use crate::server::state::{read_state, write_state, AppState, SongStatus};
use futures::stream::{self, StreamExt};
use lofty::file::FileType;
use std::collections::HashSet;
use std::path::Path;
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
    let paths_to_check: Vec<String> = { read_state(state).library.keys().cloned().collect() };

    let missing_paths = tokio::task::spawn_blocking(move || {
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

#[cfg(test)]
mod tests {
    use super::is_supported_audio;
    use std::path::Path;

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
}
