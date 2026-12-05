use crate::app::components::{
    buffered_panel::BufferedPanel,
    cleanup_modal::CleanupModal,
    divider::Divider,
    number::NumberInput,
    text::TextInput,
    toggle::Toggle,
};
use crate::app::hooks::use_engine::{use_engine, EngineController};
use crate::server::state::{EngineSummary, SettingsUpdate};
use leptos::prelude::*;

#[component]
pub fn Settings() -> impl IntoView {
    let engine = use_engine();
    let (show_cleanup, set_show_cleanup) = signal(false);

    let form_latch = RwSignal::new(None::<EngineSummary>);
    Effect::new(move |_| {
        if let Some(Ok(data)) = engine.status.get()
            && form_latch.get_untracked().is_none() {
                form_latch.set(Some(data));
            }
    });

    view! {
        <div class="page-container">

            <Transition fallback=|| "Connecting to Database...">
                {move || engine.status.get().map(|res| match res {
                    Ok(data) => view! {
                        
                        <Divider text="Buttons"/>
                        <div class="toggle-row">
                        
                            <Toggle 
                                label="Enable .lrc files creation" 
                                value=data.active
                                on_toggle=engine.set_active
                                on_text="Active"
                                off_text="Scan-only"
                            />
                            <Toggle 
                                label="Force recheck of incomplete files" 
                                value=data.nuke
                                on_toggle=engine.set_nuke
                                on_text="Scheduled"
                                off_text="Recheck"
                            />
                            <div class="form-group">
                                <label>"Remove duplicate, empty & orphaned lyrics"</label>
                                <button
                                    class="btn-toggle btn-action-warning"
                                    on:click=move |_| set_show_cleanup.set(true)
                                >
                                    "Cleanup"
                                </button>
                            </div>
                        </div>

                    }.into_any(),
                    
                    Err(e) => view! { 
                        <div class="card error">
                            "Connection Error: " {e.to_string()}
                        </div>
                    }.into_any()
                })}
            </Transition>
            
            <Divider text="Static Variables"/>

            <Transition fallback=|| "Loading Settings...">
                {move || form_latch.get().map(|data| view! {
                    <BufferedForm 
                        initial_workdir=data.workdir 
                        initial_interval=data.interval
                        initial_enable_synced=data.enable_synced
                        initial_enable_plain=data.enable_plain
                        initial_plain_as_txt=data.plain_as_txt
                        engine=engine
                    />
                })}
            </Transition>

            <Show when=move || show_cleanup.get()>
                <CleanupModal
                    on_close=move |_| set_show_cleanup.set(false)
                    on_complete=move |_| {
                        set_show_cleanup.set(false);
                        engine.status.refetch();
                    }
                />
            </Show>
        </div>
    }
}

#[component]
fn BufferedForm(
    initial_workdir: String,
    initial_interval: i32,
    initial_enable_synced: bool,
    initial_enable_plain: bool,
    initial_plain_as_txt: bool,
    engine: EngineController,
) -> impl IntoView {
    let workdir_buf = RwSignal::new(initial_workdir);
    let interval_buf = RwSignal::new(initial_interval);
    let enable_synced_buf = RwSignal::new(initial_enable_synced);
    let enable_plain_buf = RwSignal::new(initial_enable_plain);
    let plain_as_txt_buf = RwSignal::new(initial_plain_as_txt);

    view! {
        <BufferedPanel 
            title="Settings"
            on_apply=move |_| {
                engine.update_settings.run(SettingsUpdate {
                    workdir: workdir_buf.get(),
                    interval: interval_buf.get(),
                    enable_synced: enable_synced_buf.get(),
                    enable_plain: enable_plain_buf.get(),
                    plain_as_txt: plain_as_txt_buf.get(),
                });
            }
        >
            <TextInput 
                label="Workdir - your library path" 
                value=workdir_buf
                placeholder="Type library path..."
                on_input=move |v| workdir_buf.set(v)
            />
            <NumberInput 
                label="Scanning interval (0 - disabled) [minutes]" 
                value=interval_buf
                min=0
                max=144000
                on_input=move |v| interval_buf.set(v)
            />
            <Toggle 
                label="Download synced lyrics" 
                value=enable_synced_buf
                on_toggle=move |v| enable_synced_buf.set(v)
                on_text="Yes"
                off_text="Nope"
            />
            <Toggle 
                label="Download plain lyrics (as fallback)" 
                value=enable_plain_buf
                on_toggle=move |v| enable_plain_buf.set(v)
                on_text="Yes"
                off_text="Nope"
            />
            <Toggle 
                label="Save plain lyrics as .txt (instead of .lrc)" 
                value=plain_as_txt_buf
                on_toggle=move |v| plain_as_txt_buf.set(v)
                on_text="Yes"
                off_text="Nope"
            />
        </BufferedPanel>
    }
}
