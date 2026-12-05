use crate::app::components::offset_modal::OffsetModal;
use crate::app::hooks::use_engine::EngineController;
use crate::server::state::SongStatus;
use leptos::prelude::*;
use std::collections::HashMap;

const PAGE_STEP: usize = 200;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct LibraryCounts {
    total: usize,
    synced: usize,
    plain: usize,
    noresult: usize,
    tagerr: usize,
    unaccounted: usize,
    locked: usize,
}

#[component]
pub fn LibraryExplorer(
    #[prop(into)] library: Signal<HashMap<String, SongStatus>>,
    engine: EngineController,
) -> impl IntoView {
    let (filter_status, set_filter) = signal(None::<SongStatus>);
    let (search_query, set_search) = signal(String::new());
    let (selected_item, set_selected) = signal(None::<(String, SongStatus)>);
    let (visible_limit, set_visible_limit) = signal(PAGE_STEP);

    // Sort once per library update instead of on every keystroke/tab click.
    let sorted_entries = Memo::new(move |_| {
        let mut items: Vec<(String, SongStatus)> = library
            .get()
            .into_iter()
            .collect();
        items.sort_by(|(a, _), (b, _)| a.cmp(b));
        items
    });

    // Single-pass tab counts per library update.
    let counts = Memo::new(move |_| {
        let mut c = LibraryCounts::default();
        library.with(|lib| {
            c.total = lib.len();
            for status in lib.values() {
                match status {
                    SongStatus::Synced => c.synced += 1,
                    SongStatus::Plain => c.plain += 1,
                    SongStatus::NoResult => c.noresult += 1,
                    SongStatus::TagErr => c.tagerr += 1,
                    SongStatus::Unaccounted => c.unaccounted += 1,
                    SongStatus::Locked => c.locked += 1,
                }
            }
        });
        c
    });

    // Reset visible window when changing filter or search query.
    Effect::new(move |_| {
        filter_status.track();
        search_query.track();
        set_visible_limit.set(PAGE_STEP);
    });

    let filtered_items = Memo::new(move |_| {
        let q = search_query.get().to_lowercase();
        let s = filter_status.get();

        sorted_entries.with(|entries| {
            entries
                .iter()
                .filter(|(path, status)| {
                    let status_match = match &s {
                        Some(target) => status == target,
                        None => true,
                    };
                    let search_match = if q.is_empty() {
                        true
                    } else {
                        path.to_lowercase().contains(&q)
                    };
                    status_match && search_match
                })
                .cloned()
                .collect::<Vec<(String, SongStatus)>>()
        })
    });

    let visible_items = move || {
        let limit = visible_limit.get();
        filtered_items.with(|items| items.iter().take(limit).cloned().collect::<Vec<_>>())
    };

    view! {
        <div class="card library-card">

            <div class="filter-header">
                <div class="filter-tabs-wrapper">
                    <FilterTab
                        label="All"
                        active=move || filter_status.get().is_none()
                        count=Signal::derive(move || counts.get().total)
                        on_click=move |_| set_filter.set(None)
                    />
                    <FilterTab
                        label="Synced"
                        active=move || filter_status.get() == Some(SongStatus::Synced)
                        count=Signal::derive(move || counts.get().synced)
                        on_click=move |_| set_filter.set(Some(SongStatus::Synced))
                    />
                    <FilterTab
                        label="Plain"
                        active=move || filter_status.get() == Some(SongStatus::Plain)
                        count=Signal::derive(move || counts.get().plain)
                        on_click=move |_| set_filter.set(Some(SongStatus::Plain))
                    />
                    <FilterTab
                        label="Missing"
                        active=move || filter_status.get() == Some(SongStatus::NoResult)
                        count=Signal::derive(move || counts.get().noresult)
                        on_click=move |_| set_filter.set(Some(SongStatus::NoResult))
                    />
                    <FilterTab
                        label="Bad Tag"
                        active=move || filter_status.get() == Some(SongStatus::TagErr)
                        count=Signal::derive(move || counts.get().tagerr)
                        on_click=move |_| set_filter.set(Some(SongStatus::TagErr))
                    />
                    <FilterTab
                        label="Unknown"
                        active=move || filter_status.get() == Some(SongStatus::Unaccounted)
                        count=Signal::derive(move || counts.get().unaccounted)
                        on_click=move |_| set_filter.set(Some(SongStatus::Unaccounted))
                    />
                    <FilterTab
                        label="Locked"
                        active=move || filter_status.get() == Some(SongStatus::Locked)
                        count=Signal::derive(move || counts.get().locked)
                        on_click=move |_| set_filter.set(Some(SongStatus::Locked))
                    />
                </div>

                <input
                    type="text"
                    class="form-control"
                    placeholder="Search songs..."
                    on:input=move |ev| set_search.set(event_target_value(&ev))
                    prop:value=search_query
                />
            </div>

            <div class="library-list-wrapper">
                <ul class="library-list">
                    <For
                        each=visible_items
                        key=|(path, status)| (path.clone(), status.clone())
                        children=move |(path, status)| {
                            let click_path = path.clone();
                            let click_status = status.clone();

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

                            view! {
                                <li
                                    class="library-item"
                                    on:click=move |_| {
                                        set_selected.set(Some((click_path.clone(), click_status.clone())));
                                    }
                                >
                                    <StatusIcon status=status.clone() />
                                    <div class="library-item-content">
                                        <span class="library-item-name" title=file_name.clone()>
                                            {file_name.clone()}
                                        </span>
                                        <span class="library-item-path" title=parent_display.clone()>
                                            {parent_display.clone()}
                                        </span>
                                    </div>
                                </li>
                            }
                        }
                    />
                </ul>

                <Show when=move || {
                    let total = filtered_items.with(Vec::len);
                    visible_limit.get() < total
                }>
                    <div class="library-load-more">
                        <button
                            class="btn btn-outline btn-full"
                            on:click=move |_| set_visible_limit.update(|n| *n += PAGE_STEP)
                        >
                            {move || {
                                let total = filtered_items.with(Vec::len);
                                let shown = visible_limit.get().min(total);
                                format!("Show more ({} / {})", shown, total)
                            }}
                        </button>
                    </div>
                </Show>
            </div>

            {move || selected_item.get().map(|(path, status)| {
                view! {
                    <OffsetModal
                        path=path
                        status=status
                        on_apply=move |(p, offset)| {
                            engine.offset_lyric.run((p, offset));
                            set_selected.set(None);
                        }
                        on_toggle_lock=move |p| {
                            engine.toggle_lock.run(p);
                            set_selected.set(None);
                        }
                        on_cancel=move |_| set_selected.set(None)
                    />
                }
            })}
        </div>
    }
}

#[component]
fn FilterTab(
    label: &'static str,
    active: impl Fn() -> bool + 'static + Copy + std::marker::Send,
    #[prop(into)] count: Signal<usize>,
    #[prop(into)] on_click: Callback<()>,
) -> impl IntoView {
    view! {
        <button
            class=move || if active() { "filter-tab active" } else { "filter-tab" }
            on:click=move |_| on_click.run(())
        >
            {label}
            <span class="badge">{move || count.get()}</span>
        </button>
    }
}

#[component]
fn StatusIcon(status: SongStatus) -> impl IntoView {
    let (color_class, icon) = match status {
        SongStatus::Synced => ("text-synced", "✓"),
        SongStatus::Plain => ("text-plain", "≡"),
        SongStatus::TagErr => ("text-error", "✕"),
        SongStatus::NoResult => ("text-warning", "!"),
        SongStatus::Unaccounted => ("text-muted", "-"),
        SongStatus::Locked => ("text-locked", "#"),
    };

    view! {
        <span class=format!("status-icon {}", color_class)>
            {icon}
        </span>
    }
}
