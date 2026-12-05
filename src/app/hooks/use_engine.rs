use crate::server::api::{get_engine_status, send_command};
use crate::server::state::{EngineCommand, EngineSummary, SettingsUpdate};
use leptos::prelude::*;

#[derive(Clone, Copy)]
pub struct EngineController {
    pub status: Resource<Result<EngineSummary, ServerFnError>>,

    pub set_active: Callback<bool>,
    pub set_nuke: Callback<bool>,
    pub update_settings: Callback<SettingsUpdate>,
    pub offset_lyric: Callback<(String, f32)>,
    pub toggle_lock: Callback<String>,
}

/// Initializes a single shared `EngineController` with one polling interval and provides it via context.
pub fn provide_engine() -> EngineController {
    let status = Resource::new(|| (), |_| async move { get_engine_status().await });

    #[cfg(feature = "hydrate")]
    Effect::new(move |_| {
        if let Ok(handle) =
            set_interval_with_handle(move || status.refetch(), std::time::Duration::from_secs(1))
        {
            on_cleanup(move || handle.clear());
        }
    });

    let dispatch = Action::new(|cmd: &EngineCommand| {
        let cmd = cmd.clone();
        async move { send_command(cmd).await }
    });

    let set_active = Callback::new(move |new_val: bool| {
        dispatch.dispatch(EngineCommand::Active(new_val));
        status.update(|data| {
            if let Some(Ok(state)) = data {
                state.active = new_val;
            }
        });
        set_timeout(
            move || status.refetch(),
            std::time::Duration::from_millis(200),
        );
    });

    let set_nuke = Callback::new(move |new_val: bool| {
        dispatch.dispatch(EngineCommand::Nuke(new_val));
        status.update(|data| {
            if let Some(Ok(state)) = data {
                state.nuke = new_val;
            }
        });
        set_timeout(
            move || status.refetch(),
            std::time::Duration::from_millis(200),
        );
    });

    let update_settings = Callback::new(move |mut settings: SettingsUpdate| {
        settings.interval = settings.interval.clamp(0, 144000);
        let optimistic = settings.clone();
        dispatch.dispatch(EngineCommand::UpdateSettings(settings));
        status.update(|data| {
            if let Some(Ok(state)) = data {
                state.workdir = optimistic.workdir;
                state.interval = optimistic.interval;
                state.enable_synced = optimistic.enable_synced;
                state.enable_plain = optimistic.enable_plain;
                state.plain_as_txt = optimistic.plain_as_txt;
            }
        });
        set_timeout(
            move || status.refetch(),
            std::time::Duration::from_millis(200),
        );
    });

    let offset_lyric = Callback::new(move |(path, offset): (String, f32)| {
        dispatch.dispatch(EngineCommand::OffsetLyric(path, offset));
        set_timeout(
            move || status.refetch(),
            std::time::Duration::from_millis(200),
        );
    });

    let toggle_lock = Callback::new(move |path: String| {
        dispatch.dispatch(EngineCommand::ToggleLock(path));
        set_timeout(
            move || status.refetch(),
            std::time::Duration::from_millis(200),
        );
    });

    let controller = EngineController {
        status,
        set_active,
        set_nuke,
        update_settings,
        offset_lyric,
        toggle_lock,
    };

    provide_context(controller);
    controller
}

/// Returns the shared `EngineController` provided by the root `Navbar` layout.
pub fn use_engine() -> EngineController {
    expect_context::<EngineController>()
}
