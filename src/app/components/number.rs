use leptos::prelude::*;

#[component]
pub fn NumberInput(
    #[prop(into)] label: String,
    #[prop(into)] value: Signal<i32>,
    #[prop(into)] on_input: Callback<i32>,
    #[prop(into, optional)] min: i32,
    #[prop(into, optional)] max: i32,
) -> impl IntoView {
    let raw_text = RwSignal::new(value.get_untracked().to_string());

    view! {
        <div class="form-group">
            <label>{label}</label>
            <input
                type="number"
                class="form-control"
                min=min
                max=max
                prop:value=raw_text
                on:input=move |ev| {
                    let val_str = event_target_value(&ev);
                    raw_text.set(val_str.clone());
                    if let Ok(val) = val_str.trim().parse::<i32>() {
                        on_input.run(val);
                    } else if val_str.trim().is_empty() {
                        on_input.run(0);
                    }
                }
                on:blur=move |_| {
                    raw_text.set(value.get_untracked().to_string());
                }
            />
        </div>
    }
}
