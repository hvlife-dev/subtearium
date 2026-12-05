use crate::app::components::modal::Modal;
use crate::server::api::{execute_cleanup, preview_cleanup};
use crate::server::state::{CleanupCandidate, CleanupReason};
use leptos::prelude::*;
use std::collections::HashSet;

#[component]
pub fn CleanupModal(
    #[prop(into)] on_close: Callback<()>,
    #[prop(into)] on_complete: Callback<()>,
) -> impl IntoView {
    let preview = Resource::new(|| (), |_| async move { preview_cleanup().await });
    // Store excluded paths so every candidate starts selected by default.
    let excluded = RwSignal::new(HashSet::<String>::new());
    let exec_error = RwSignal::new(None::<String>);

    let delete_action = Action::new(|paths: &Vec<String>| {
        let paths = paths.clone();
        async move { execute_cleanup(paths).await }
    });

    let is_deleting = delete_action.pending();

    Effect::new(move |_| {
        if let Some(res) = delete_action.value().get() {
            match res {
                Ok(_) => on_complete.run(()),
                Err(e) => exec_error.set(Some(e.to_string())),
            }
        }
    });

    let safe_close = Callback::new(move |()| {
        if !is_deleting.get_untracked() {
            on_close.run(());
        }
    });

    view! {
        <Modal title="Library Cleanup" on_cancel=safe_close wide=true>
            <Suspense fallback=move || view! {
                <div class="modal-alert info">
                    "Scanning library for duplicate, empty, and orphaned lyric files..."
                </div>
                <div class="modal-actions">
                    <button class="btn btn-outline flex-1" on:click=move |_| safe_close.run(())>
                        "CANCEL"
                    </button>
                </div>
            }>
                {move || preview.get().map(|res| match res {
                    Err(e) => view! {
                        <div class="modal-alert error">
                            "Failed to scan library: " {e.to_string()}
                        </div>
                        <div class="modal-actions">
                            <button class="btn btn-outline flex-1" on:click=move |_| safe_close.run(())>
                                "CLOSE"
                            </button>
                        </div>
                    }.into_any(),

                    Ok(candidates) if candidates.is_empty() => view! {
                        <div class="modal-alert success">
                            "Your library is clean. No duplicate, empty, or orphaned lyric files were found."
                        </div>
                        <div class="modal-actions">
                            <button class="btn btn-primary flex-1" on:click=move |_| safe_close.run(())>
                                "CLOSE"
                            </button>
                        </div>
                    }.into_any(),

                    Ok(candidates) => {
                        let all_paths: Vec<String> =
                            candidates.iter().map(|c| c.path.clone()).collect();
                        let total_count = candidates.len();

                        let all_paths_toggle = all_paths.clone();
                        let all_paths_delete = all_paths.clone();

                        let selected_count = Signal::derive(move || {
                            let excluded_count = excluded.with(|ex| {
                                all_paths.iter().filter(|p| ex.contains(*p)).count()
                            });
                            total_count.saturating_sub(excluded_count)
                        });

                        let all_selected = Signal::derive(move || {
                            selected_count.get() == total_count
                        });

                        view! {
                            <div class="modal-alert warning">
                                "Found " <strong>{total_count}</strong> " file(s) eligible for cleanup. Uncheck any file you want to keep."
                            </div>

                            {move || exec_error.get().map(|err| view! {
                                <div class="modal-alert error">{err}</div>
                            })}

                            <div class="cleanup-table-wrapper">
                                <table class="cleanup-table">
                                    <thead>
                                        <tr>
                                            <th class="col-check">
                                                <input
                                                    type="checkbox"
                                                    class="cleanup-checkbox"
                                                    aria-label="Select all"
                                                    prop:checked=move || all_selected.get()
                                                    on:change=move |_| {
                                                        if all_selected.get_untracked() {
                                                            excluded.set(
                                                                all_paths_toggle
                                                                    .iter()
                                                                    .cloned()
                                                                    .collect(),
                                                            );
                                                        } else {
                                                            excluded.set(HashSet::new());
                                                        }
                                                    }
                                                />
                                            </th>
                                            <th>"File"</th>
                                            <th class="col-reason">"Reason"</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {candidates
                                            .into_iter()
                                            .map(|item: CleanupCandidate| {
                                                let path = item.path;
                                                let reason = item.reason;

                                                let p = std::path::Path::new(&path);
                                                let file_name = p
                                                    .file_name()
                                                    .and_then(|n| n.to_str())
                                                    .unwrap_or(&path)
                                                    .to_string();
                                                let parent_dir = p
                                                    .parent()
                                                    .and_then(|parent| parent.to_str())
                                                    .unwrap_or("")
                                                    .to_string();
                                                let parent_display = if parent_dir.is_empty() {
                                                    String::new()
                                                } else {
                                                    format!("{}/", parent_dir)
                                                };

                                                let path_checked = path.clone();
                                                let path_toggle = path.clone();
                                                let path_row = path.clone();

                                                let toggle_item = move |target: &str| {
                                                    excluded.update(|ex| {
                                                        if !ex.remove(target) {
                                                            ex.insert(target.to_string());
                                                        }
                                                    });
                                                };

                                                let badge_class = match reason {
                                                    CleanupReason::DuplicateSynced => "cleanup-badge badge-synced",
                                                    CleanupReason::DuplicatePlain => "cleanup-badge badge-plain",
                                                    CleanupReason::EmptyLyric => "cleanup-badge badge-empty",
                                                    CleanupReason::OrphanedLrc => "cleanup-badge badge-orphan",
                                                };

                                                view! {
                                                    <tr
                                                        class=move || {
                                                            if excluded.with(|ex| ex.contains(&path_row)) {
                                                                "cleanup-row is-excluded"
                                                            } else {
                                                                "cleanup-row"
                                                            }
                                                        }
                                                        on:click=move |_| toggle_item(&path_toggle)
                                                    >
                                                        <td class="col-check">
                                                            <input
                                                                type="checkbox"
                                                                class="cleanup-checkbox"
                                                                prop:checked=move || {
                                                                    !excluded.with(|ex| ex.contains(&path_checked))
                                                                }
                                                                on:click=|ev| ev.stop_propagation()
                                                                on:change={
                                                                    let p = path.clone();
                                                                    move |_| toggle_item(&p)
                                                                }
                                                            />
                                                        </td>
                                                        <td class="col-file">
                                                            <div class="library-item-content">
                                                                <span class="library-item-name" title=file_name.clone()>
                                                                    {file_name.clone()}
                                                                </span>
                                                                <span class="library-item-path" title=parent_display.clone()>
                                                                    {parent_display.clone()}
                                                                </span>
                                                            </div>
                                                        </td>
                                                        <td class="col-reason">
                                                            <span class=badge_class>
                                                                {reason.label()}
                                                            </span>
                                                        </td>
                                                    </tr>
                                                }
                                            })
                                            .collect_view()}
                                    </tbody>
                                </table>
                            </div>

                            <div class="modal-actions">
                                <button
                                    class="btn btn-outline flex-1"
                                    disabled=move || is_deleting.get()
                                    on:click=move |_| safe_close.run(())
                                >
                                    "CANCEL"
                                </button>
                                <button
                                    class="btn btn-danger flex-2"
                                    disabled=move || selected_count.get() == 0 || is_deleting.get()
                                    on:click=move |_| {
                                        exec_error.set(None);
                                        let to_delete: Vec<String> = excluded.with_untracked(|ex| {
                                            all_paths_delete
                                                .iter()
                                                .filter(|p| !ex.contains(*p))
                                                .cloned()
                                                .collect()
                                        });
                                        if !to_delete.is_empty() {
                                            delete_action.dispatch(to_delete);
                                        }
                                    }
                                >
                                    {move || {
                                        if is_deleting.get() {
                                            "DELETING...".to_string()
                                        } else {
                                            format!("DELETE SELECTED ({})", selected_count.get())
                                        }
                                    }}
                                </button>
                            </div>
                        }.into_any()
                    }
                })}
            </Suspense>
        </Modal>
    }
}
