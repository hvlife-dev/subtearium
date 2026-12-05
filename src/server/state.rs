use chrono::{DateTime, Utc};
#[cfg(feature = "ssr")]
use chrono::{Local, Timelike};
#[cfg(feature = "ssr")]
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
#[cfg(feature = "ssr")]
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum SongStatus {
    Unaccounted = 0,
    TagErr = 1,
    NoResult = 2,
    Plain = 3,
    Synced = 4,
    Locked = 5,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum EngineCommand {
    Workdir(String),
    Interval(i32),
    Active(bool),
    Nuke(bool),
    SaveTrig(bool),
    EnableSynced(bool),
    EnablePlain(bool),
    PlainAsTxt(bool),
    OffsetLyric(String, f32),
    ToggleLock(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobalState {
    pub workdir: String,
    pub interval: i32,
    pub active: bool,
    pub nuke: bool,
    pub enable_synced: bool,
    pub enable_plain: bool,
    pub plain_as_txt: bool,

    pub songs_amount: i32,
    pub songs_synced: i32,
    pub songs_plain: i32,
    pub songs_noresult: i32,
    pub songs_tagerr: i32,
    pub songs_unaccounted: i32,
    pub songs_locked: i32,

    pub scan_time: DateTime<Utc>,
    pub library: HashMap<String, SongStatus>,
    pub logs: VecDeque<String>,

    #[cfg(feature = "ssr")]
    #[serde(skip)]
    pub pending_offsets: VecDeque<(String, f32)>,
    #[cfg(feature = "ssr")]
    #[serde(skip)]
    pub pending_locks: VecDeque<String>,

    pub save_trig: bool,
    pub toast_counter: usize,
    pub latest_toast: Option<(u8, String)>,
    pub is_api_running: bool,

    #[cfg(feature = "ssr")]
    #[serde(skip)]
    pub client: Client,
}

impl Default for GlobalState {
    fn default() -> Self {
        #[cfg(feature = "ssr")]
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .user_agent(format!(
                "Subtearium/{} (https://github.com/hvlife-dev/subtearium)",
                env!("CARGO_PKG_VERSION")
            ))
            .build()
            .unwrap();

        Self {
            workdir: "/music".to_string(),
            interval: 60,
            active: false,
            nuke: false,
            enable_synced: true,
            enable_plain: true,
            plain_as_txt: false,

            #[cfg(feature = "ssr")]
            pending_offsets: VecDeque::new(),
            #[cfg(feature = "ssr")]
            pending_locks: VecDeque::new(),
            save_trig: false,

            songs_amount: 0,
            songs_synced: 0,
            songs_plain: 0,
            songs_noresult: 0,
            songs_tagerr: 0,
            songs_unaccounted: 0,
            songs_locked: 0,

            scan_time: Utc::now(),
            library: HashMap::new(),
            logs: VecDeque::new(),

            toast_counter: 0,
            latest_toast: None,
            is_api_running: false,

            #[cfg(feature = "ssr")]
            client,
        }
    }
}

#[cfg(feature = "ssr")]
pub type AppState = Arc<RwLock<GlobalState>>;

#[cfg(feature = "ssr")]
pub fn read_state(state: &AppState) -> RwLockReadGuard<'_, GlobalState> {
    state.read().unwrap_or_else(|e| e.into_inner())
}

#[cfg(feature = "ssr")]
pub fn write_state(state: &AppState) -> RwLockWriteGuard<'_, GlobalState> {
    state.write().unwrap_or_else(|e| e.into_inner())
}

#[cfg(feature = "ssr")]
pub struct ScannerGuard {
    state: AppState,
}

#[cfg(feature = "ssr")]
impl ScannerGuard {
    pub fn try_claim(state: AppState) -> Option<Self> {
        let mut data = write_state(&state);
        if !data.is_api_running {
            data.is_api_running = true;
            drop(data);
            Some(Self { state })
        } else {
            None
        }
    }
}

#[cfg(feature = "ssr")]
impl Drop for ScannerGuard {
    fn drop(&mut self) {
        let mut data = write_state(&self.state);
        data.is_api_running = false;
    }
}

#[cfg(feature = "ssr")]
pub fn init_state() -> AppState {
    let _ = std::fs::create_dir_all("data");
    let t = Local::now();
    let db_path = std::path::Path::new("data/db.toml");
    let msg;

    let mut state = if !db_path.exists() {
        msg = "No existing service state found, starting fresh";
        GlobalState::default()
    } else if let Ok(toml_str) = std::fs::read_to_string(db_path)
        && let Ok(state) = toml::from_str::<GlobalState>(&toml_str)
    {
        msg = "Service state successfully loaded";
        state
    } else {
        let _ = std::fs::copy(db_path, "data/db.toml.bak");
        msg = "Service state invalid, backed up to data/db.toml.bak and reset";
        GlobalState::default()
    };

    let formatted_msg = format!(
        "{:02}:{:02}:{:02} | {}",
        t.hour(),
        t.minute(),
        t.second(),
        msg
    );
    println!("{}", formatted_msg);
    state.logs.push_back(formatted_msg);
    if state.logs.len() > 256 {
        state.logs.pop_front();
    }

    state.is_api_running = false;
    state.toast_counter = 0;
    state.latest_toast = None;
    state.save_trig = false;

    Arc::new(RwLock::new(state))
}
