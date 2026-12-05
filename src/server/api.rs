use crate::server::state::{
    CleanupCandidate, CleanupResult, EngineCommand, EngineSummary, SongStatus,
};
use leptos::prelude::*;
use std::collections::HashMap;

#[server(GetEngineStatus, "/api")]
pub async fn get_engine_status() -> Result<EngineSummary, ServerFnError> {
    use crate::server::state::{read_state, AppState};
    use axum::Extension;
    use leptos_axum::extract;

    let Extension(state): Extension<AppState> = extract().await?;
    let summary = read_state(&state).to_summary();

    Ok(summary)
}

#[server(GetLibrary, "/api/library")]
pub async fn get_library() -> Result<HashMap<String, SongStatus>, ServerFnError> {
    use crate::server::state::{read_state, AppState};
    use axum::Extension;
    use leptos_axum::extract;

    let Extension(state): Extension<AppState> = extract().await?;
    let library = read_state(&state).library.clone();

    Ok(library)
}

#[server(SendCommand, "/api/command")]
pub async fn send_command(cmd: EngineCommand) -> Result<(), ServerFnError> {
    use crate::server::state::{write_state, AppState};
    use axum::Extension;
    use leptos_axum::extract;

    let Extension(state): Extension<AppState> = extract().await?;
    let mut data = write_state(&state);

    match cmd {
        EngineCommand::Active(v) => {
            data.active = v;
            data.save_trig = true;
        }
        EngineCommand::Nuke(v) => {
            data.nuke = v;
        }
        EngineCommand::UpdateSettings(settings) => {
            data.workdir = settings.workdir;
            data.interval = settings.interval.clamp(0, 144000);
            data.enable_synced = settings.enable_synced;
            data.enable_plain = settings.enable_plain;
            data.plain_as_txt = settings.plain_as_txt;
            data.save_trig = true;
        }
        EngineCommand::OffsetLyric(path, offset) => {
            data.pending_offsets.push_back((path, offset));
        }
        EngineCommand::ToggleLock(v) => {
            data.pending_locks.push_back(v);
        }
    }

    Ok(())
}

#[server(PreviewCleanup, "/api/cleanup/preview")]
pub async fn preview_cleanup() -> Result<Vec<CleanupCandidate>, ServerFnError> {
    use crate::server::state::{read_state, AppState};
    use crate::server::tracker::scan_cleanup_candidates;
    use axum::Extension;
    use leptos_axum::extract;
    use std::collections::HashSet;

    let Extension(state): Extension<AppState> = extract().await?;

    let (workdir, plain_as_txt, locked_paths) = {
        let data = read_state(&state);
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
        (data.workdir.clone(), data.plain_as_txt, locked)
    };

    let candidates = tokio::task::spawn_blocking(move || {
        scan_cleanup_candidates(&workdir, plain_as_txt, &locked_paths)
    })
    .await
    .map_err(|e| ServerFnError::new(format!("Cleanup scan failed: {e}")))?;

    Ok(candidates)
}

#[server(ExecuteCleanup, "/api/cleanup/execute")]
pub async fn execute_cleanup(paths: Vec<String>) -> Result<CleanupResult, ServerFnError> {
    use crate::server::evaluator::update_stats;
    use crate::server::misc::log;
    use crate::server::state::{read_state, AppState, ScannerGuard};
    use crate::server::tracker::{delete_cleanup_files, save_library, update_library};
    use axum::Extension;
    use leptos_axum::extract;
    use std::collections::HashSet;

    let Extension(state): Extension<AppState> = extract().await?;

    let Some(_guard) = ScannerGuard::try_claim(state.clone()) else {
        return Err(ServerFnError::new(
            "Cannot run cleanup while a library scan is active",
        ));
    };

    let (workdir, locked_paths) = {
        let data = read_state(&state);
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
        (data.workdir.clone(), locked)
    };

    let workdir_for_delete = workdir.clone();
    let result = tokio::task::spawn_blocking(move || {
        delete_cleanup_files(&workdir_for_delete, paths, &locked_paths)
    })
    .await
    .map_err(|e| ServerFnError::new(format!("Cleanup failed: {e}")))?;

    if result.removed > 0 {
        update_library(&workdir, &state, false).await;
        let _ = update_stats(&state);
        save_library(&state).await;
    }

    if result.failed > 0 {
        log(
            &state,
            3,
            &format!(
                "Cleanup finished: removed {} file(s), {} failed",
                result.removed, result.failed
            ),
        );
    } else {
        log(
            &state,
            2,
            &format!("Cleanup complete: removed {} file(s)", result.removed),
        );
    }

    Ok(result)
}

