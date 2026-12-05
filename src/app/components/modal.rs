use leptos::prelude::*;

#[component]
pub fn Modal(
    #[prop(into)] title: Signal<String>,
    #[prop(into)] on_cancel: Callback<()>,
    #[prop(optional)] wide: bool,
    children: Children,
) -> impl IntoView {
    let content_class = if wide {
        "modal-content modal-wide"
    } else {
        "modal-content"
    };

    view! {
        <div class="modal-overlay" on:click=move |_| on_cancel.run(())>
            <div class=content_class on:click=|ev| ev.stop_propagation()>
                <h3 class="modal-title">{move || title.get()}</h3>
                {children()}
            </div>
        </div>
    }
}
