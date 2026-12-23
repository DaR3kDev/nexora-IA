//! State shared between the UI thread and the worker threads.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::app::settings::Settings;
use crate::system::hardware::Hardware;
use crate::system::profile::Profile;
use crate::video::media::encoder::EncoderConfig;

#[derive(Default)]
pub struct Session {
    pub hardware: Option<Hardware>,
    pub profile: Option<Profile>,
    pub encoder: Option<EncoderConfig>,
    pub settings: Settings,
    pub videos: Vec<PathBuf>,
    pub cancel: Arc<AtomicBool>,
    pub running: bool,
    pub busy_setup: bool,
    /// Apart from `cancel`: stopping a download does not stop the clips.
    pub cancel_setup: Arc<AtomicBool>,
    /// Last job state, for the assistant's "how is it going?".
    pub job_status: String,
    pub job_progress: f32,
    pub last_error: Option<String>,
    pub last_output: Option<PathBuf>,
    /// Newer version of the app found by the updater.
    pub pending_update: Option<crate::app::updater::Release>,
}

pub type Shared = Arc<Mutex<Session>>;

/// UI state stays reachable after a worker thread panicked while holding the lock.
pub trait UiMutexExt<T> {
    fn guard(&self) -> MutexGuard<'_, T>;
}

impl<T> UiMutexExt<T> for Mutex<T> {
    fn guard(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
