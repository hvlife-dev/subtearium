use crate::server::state::{EngineCommand, EngineSummary, SongStatus};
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

