use crate::server::evaluator::{lock_lrc, offset_lrc, search_missing, update_stats};
use crate::server::misc::log;
use crate::server::state::{read_state, write_state, AppState, ScannerGuard};
use crate::server::tracker::{cleanup, save_library, update_library};
use chrono::Utc;
use tokio::time::{sleep, Duration};

pub async fn run_lyrics_engine(state: AppState) {
    save_library(&state).await;

    let mut last_quick_scan = std::time::Instant::now();
    log(&state, 1, "Subtearium ready");

    loop {
        let path;
        let interval_trigger;
        let save_trig;
        let nuke;
        let pending_offsets: Vec<(String, f32)>;
        let pending_locks: Vec<String>;
        {
            let mut data = write_state(&state);
            path = data.workdir.clone();
            interval_trigger = data.interval > 0
                && Utc::now()
                    .signed_duration_since(data.scan_time)
                    .num_minutes()
                    >= data.interval as i64;

            save_trig = data.save_trig;
            if save_trig {
                data.save_trig = false;
            }
            nuke = data.nuke;
            pending_offsets = data.pending_offsets.drain(..).collect();
            pending_locks = data.pending_locks.drain(..).collect();
        }

        let should_search = nuke || interval_trigger;

        // main search loop, if inactive it only updates file state
        if should_search && let Some(_guard) = ScannerGuard::try_claim(state.clone()) {
            {
                let mut data = write_state(&state);
                data.nuke = false;
            }

            let bg_state = state.clone();
            let bg_path = path.clone();

            tokio::spawn(async move {
                let _active_guard = _guard;
                log(&bg_state, 1, "Begin library API search");

                cleanup(&bg_state).await;
                update_library(&bg_path, &bg_state, false).await;
                let _ = update_stats(&bg_state);

                let active = read_state(&bg_state).active;
                if active {
                    let _ = search_missing(&bg_state).await;
                    let _ = update_stats(&bg_state);
                }

                {
                    let mut data = write_state(&bg_state);
                    data.scan_time = Utc::now();
                }
                save_library(&bg_state).await;
                log(&bg_state, 1, "API search complete");
            });
        }

        // periodic check for newly added music files
        if !should_search
            && last_quick_scan.elapsed().as_secs() >= 240
            && let Some(_guard) = ScannerGuard::try_claim(state.clone())
        {
            last_quick_scan = std::time::Instant::now();
            let bg_state = state.clone();
            let bg_path = path.clone();
            tokio::spawn(async move {
                let _active_guard = _guard;
                update_library(&bg_path, &bg_state, true).await;
                let _ = update_stats(&bg_state);
                save_library(&bg_state).await;
            });
        }

        if save_trig {
            log(&state, 1, "Saved settings");
            save_library(&state).await;
        }

        for (offset_path, offset) in pending_offsets {
            offset_lrc(&state, offset_path, offset).await;
        }

        for lock_path in pending_locks {
            lock_lrc(&state, lock_path).await;
        }

        sleep(Duration::from_millis(100)).await;
    }
}

