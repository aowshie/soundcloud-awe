use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use crate::adblock::AdblockState;
use crate::discord::DiscordHandle;
use crate::settings::SettingsStore;
use crate::track::Track;
use crate::updater::UpdateStatus;
use crate::waveform::WaveformState;

pub struct AppState {
    pub settings: SettingsStore,
    pub track: Mutex<Option<Track>>,
    pub discord: DiscordHandle,
    pub adblock: Arc<AdblockState>,
    pub quitting: AtomicBool,
    pub page_title: Mutex<String>,
    pub waveform: WaveformState,
    pub update: Mutex<UpdateStatus>,
}
