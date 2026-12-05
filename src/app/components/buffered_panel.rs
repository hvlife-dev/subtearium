use leptos::prelude::*;

use crate::app::components::divider::Divider;

#[component]
pub fn BufferedPanel(
    #[prop(into)] title: String,
    #[prop(into)] on_apply: Callback<()>,
    children: Children,
) -> impl IntoView {
    view! {
        <div class="card">
            <div class="panel-header">
                <h3>{title}</h3>
            </div>

            {children()}

            <Divider/>

            <button
                class="btn btn-primary btn-full"
                on:click=move |_| on_apply.run(())
            >
                "APPLY CHANGES"
            </button>
        </div>
    }
}
