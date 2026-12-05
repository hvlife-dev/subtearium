use crate::app::components::library_explorer::LibraryExplorer;
use crate::app::hooks::use_engine::use_engine;
use crate::server::api::get_library;
use leptos::prelude::*;

#[component]
pub fn Status() -> impl IntoView {
    let engine = use_engine();

    let library_version = Memo::new(move |_| {
        engine
            .status
            .get()
            .and_then(|res| res.ok())
            .map(|d| d.library_version)
            .unwrap_or(0)
    });

    let library_res = Resource::new(
        move || library_version.get(),
        |_| async move { get_library().await },
    );

    let library_sig = Signal::derive(move || {
        library_res
            .get()
            .and_then(|res| res.ok())
            .unwrap_or_default()
    });

    let has_loaded = Signal::derive(move || library_res.get().is_some());

    view! {
        <div class="page-container">
            <Transition fallback=|| view! { <div>"Loading Library..."</div> }>
                <Show
                    when=move || has_loaded.get()
                    fallback=|| view! { <div>"Loading Library..."</div> }
                >
                    <LibraryExplorer
                        library=library_sig
                        engine=engine
                    />
                </Show>
            </Transition>
        </div>
    }
}

