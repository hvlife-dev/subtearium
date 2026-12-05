use crate::app::components::library_explorer::LibraryExplorer;
use crate::app::hooks::use_engine::use_engine;
use crate::server::api::get_library;
use leptos::prelude::*;

#[component]
pub fn Status() -> impl IntoView {
    let engine = use_engine();

    let last_seen_version = RwSignal::new(None::<u64>);
    let fetch_trigger = RwSignal::new(0u64);

    Effect::new(move |_| {
        if let Some(Ok(data)) = engine.status.get() {
            match last_seen_version.get_untracked() {
                None => {
                    last_seen_version.set(Some(data.library_version));
                }
                Some(prev) if prev != data.library_version => {
                    last_seen_version.set(Some(data.library_version));
                    fetch_trigger.update(|n| *n += 1);
                }
                _ => {}
            }
        }
    });

    let library_res = Resource::new(
        move || fetch_trigger.get(),
        |_| async move { get_library().await },
    );

    view! {
        <div class="page-container">
            <Transition fallback=|| view! { <div>"Loading Library..."</div> }>
                {move || {
                    let library_sig = Signal::derive(move || {
                        library_res
                            .get()
                            .and_then(|res| res.ok())
                            .unwrap_or_default()
                    });
                    let has_loaded = Signal::derive(move || library_res.get().is_some());

                    view! {
                        <Show
                            when=move || has_loaded.get()
                            fallback=|| view! { <div>"Loading Library..."</div> }
                        >
                            <LibraryExplorer
                                library=library_sig
                                engine=engine
                            />
                        </Show>
                    }
                }}
            </Transition>
        </div>
    }
}

