use crate::app::components::modal::Modal;
use crate::server::state::SongStatus;
use leptos::prelude::*;

#[component]
pub fn OffsetModal(
    #[prop(into)] path: String,
    #[prop(into)] status: SongStatus,
    #[prop(into)] on_apply: Callback<(String, f32)>,
    #[prop(into)] on_cancel: Callback<()>,
    #[prop(into)] on_toggle_lock: Callback<String>,
) -> impl IntoView {
    let offset_text = RwSignal::new("0.0".to_string());
    let parsed_offset = Signal::derive(move || {
        offset_text
            .get()
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
    });

    let is_locked = status == SongStatus::Locked;
    let is_synced = status == SongStatus::Synced;
    let title = if is_locked {
        "Locked File".to_string()
    } else {
        "Edit Lyric".to_string()
    };
    let path_text = path.clone();

    view! {
        <Modal title=title on_cancel=on_cancel>
            <div class="modal-path">
                {path_text}
            </div>

            {if is_locked {
                let p_unlock = path.clone();

                view! {
                    <div class="modal-alert warning">
                        "This file is protected. Unlock it to edit offsets or allow automated syncing."
                    </div>
                    <div class="modal-actions">
                        <button class="btn btn-outline flex-1" on:click=move |_| on_cancel.run(())>
                            "CANCEL"
                        </button>
                        <button class="btn btn-primary flex-1" on:click=move |_| on_toggle_lock.run(p_unlock.clone())>
                            "UNLOCK FILE"
                        </button>
                    </div>
                }.into_any()

            } else if !is_synced {
                let p_lock = path.clone();

                view! {
                    <div class="modal-alert error">
                        "This file does not have synced lyrics (.lrc). Offsets can only be applied to synced files."
                    </div>
                    <div class="modal-actions">
                        <button class="btn btn-outline flex-1" on:click=move |_| on_cancel.run(())>
                            "CLOSE"
                        </button>
                        <button class="btn btn-warning-outline flex-1" on:click=move |_| on_toggle_lock.run(p_lock.clone())>
                            "LOCK FILE"
                        </button>
                    </div>
                }.into_any()

            } else {
                let p_lock2 = path.clone();
                let p_apply = path.clone();

                view! {
                    <div class="form-group">
                        <label>"Offset in Seconds (e.g., -2.5 or 1.5)"</label>
                        <input
                            type="number"
                            step="0.1"
                            class="form-control"
                            placeholder="0.0"
                            prop:value=offset_text
                            on:input=move |ev| {
                                offset_text.set(event_target_value(&ev));
                            }
                        />
                    </div>

                    <div class="modal-actions">
                        <button class="btn btn-outline flex-1" on:click=move |_| on_cancel.run(())>
                            "CANCEL"
                        </button>
                        <button class="btn btn-warning-outline flex-1" on:click=move |_| on_toggle_lock.run(p_lock2.clone())>
                            "LOCK"
                        </button>
                        <button
                            class="btn btn-primary flex-2"
                            disabled=move || parsed_offset.get().is_none()
                            on:click=move |_| {
                                if let Some(offset) = parsed_offset.get() {
                                    on_apply.run((p_apply.clone(), offset));
                                }
                            }
                        >
                            "APPLY"
                        </button>
                    </div>
                }.into_any()
            }}
        </Modal>
    }
}
