use crate::server::evaluator::search_single;
use crate::server::misc::is_synced;
use crate::server::misc::log;
use crate::server::state::{AppState, SongStatus};
use futures::stream::{self, StreamExt};
use lofty::file::FileType;
use std::path::Path;
use walkdir::{DirEntry, WalkDir};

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
pub fn cleanup(state: &AppState) {
    let paths_to_check: Vec<String> = {
        state.read().unwrap().library.keys().cloned().collect()
    };

    let mut missing_paths = Vec::new();
    for path in paths_to_check {
        if !Path::new(&path).exists() {
            missing_paths.push(path);
        }
    }

    if !missing_paths.is_empty() {
        let mut data = state.write().unwrap();
        for path in missing_paths {
            data.library.remove(&path);
        }
    }
}

// walk through every file in a library
pub async fn update_library(root_path: &str, state: &AppState, search_new: bool) {
    let concurrency_limit = 4;
    let base_client = if search_new {
        Some(state.read().unwrap().client.clone())
    } else {
        None
    };

    let walker = WalkDir::new(root_path)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .filter(|e| is_supported_audio(e.path()));

    stream::iter(walker)
        .for_each_concurrent(concurrency_limit, |e| {
            let client_clone = base_client.clone();
            
            async move {
                let new = update_entry(state, &e);
                let active = {state.read().unwrap().active};
                if // change physical files only on those conditions
                    active
                    && let Some(client) = client_clone
                    && new
                    && let Some(path) = e.path().to_str()
                {
                    let _ = search_single(state, &client, path).await;
                }
            }
        }).await;
}

// returns, if that entry is new
fn update_entry(state: &AppState, entry: &DirEntry) -> bool {
    // checking which status should be assigned to that entry, based on lyric path
    let status = {
        let binding = entry.path().with_extension("lrc");
        let lyric_path = Path::new(binding.as_path());
        
        if !lyric_path.exists() {
            SongStatus::Unaccounted
        } else if is_synced(lyric_path) {
            SongStatus::Synced
        } else {
            SongStatus::Plain
        }
    };

    // getting music file path, it's used as library key
    let path = if let Some(path) = entry.path().to_str() {
        path.to_string()
    } else {
        return false;
    };

    let mut data = state.write().unwrap();

    if let Some(existing) = data.library.get_mut(&path) {
        if *existing == SongStatus::Locked {
            return false;
        }

        if // allows for detecting lrc deletion, while preventing other causes to disappear
            status == SongStatus::Unaccounted
            && (*existing == SongStatus::TagErr || *existing == SongStatus::NoResult) 
        {
            return false; 
        }

        if *existing != status {
            *existing = status;
        }
        false
    } else {
        data.library.insert(path, status.clone());
        true
    }
}

pub async fn save_library(state: &AppState) -> bool {
    let toml_result = {
        let data = state.read().unwrap();
        toml::to_string(&*data)
    };

    if let Ok(toml_string) = toml_result {
        let _ = tokio::fs::create_dir_all("data").await;
        if tokio::fs::write("data/db.toml", toml_string).await.is_ok() {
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
