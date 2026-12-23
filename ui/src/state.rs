//! Plain view state (no gpui types), so worker threads can build updates for it.

use std::collections::BTreeMap;

use crate::pages::studio::work::Work;
use crate::parts::camera::CameraBox;
use crate::parts::download::Download;
use crate::parts::picture::Picture;
use crate::parts::text_look::{LookOf, TextLook};
use crate::parts::undo::Undo;
use std::path::PathBuf;
use std::sync::Arc;

mod assistant;
mod editor;
mod history;
mod kick;
mod providers;
mod setup;
mod skills;
mod social;
mod studio;
mod toast;

pub use assistant::*;
pub use editor::*;
pub use history::*;
pub use kick::*;
pub use providers::*;
pub use setup::*;
pub use skills::*;
pub use social::*;
pub use studio::*;
pub use toast::*;

#[derive(Debug, Clone, Default)]
pub struct AppState {
    pub studio: StudioState,
    pub history: HistoryState,
    pub editor: EditorState,
    /// Letters the window does not know yet (the content of their files).
    pub new_fonts: Vec<Vec<u8>>,
    pub skills: SkillsState,
    pub social: SocialState,
    pub kick: KickState,
    pub setup: SetupState,
    pub assistant: AssistantState,
    pub providers: ProvidersState,
    pub usage: UsageState,
    pub library: LibraryState,
    pub update: UpdateState,
    /// Show the first-run guide.
    pub onboarding: bool,
    /// Notices on screen, the oldest first, and the last one's number.
    pub toasts: Vec<Toast>,
    pub last_toast: u64,
    /// Size it had the last time.
    pub window: Option<WindowSize>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowSize {
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

/// What the user did. The root crate's `bind` functions handle these.
#[derive(Debug, Clone)]
pub enum Action {
    AddVideos(Vec<PathBuf>),
    RemoveVideo(usize),
    ClearVideos,
    /// `None` = back to the default folder.
    SetOutput(Option<PathBuf>),
    /// Look for the camera in the first video.
    FindCamera,
    /// Layout, camera, duration or montage changed (already applied to the state).
    OptionsChanged,
    Start,
    Cancel,
    OpenOutput,
    /// Play a clip.
    OpenClip(PathBuf),
    /// Open the folder that holds a clip.
    RevealClip(PathBuf),
    /// "Mis clips" is on screen: read the list.
    HistoryShown,
    /// Make the pictures of these clips, and no others.
    HistoryPictures(Vec<PathBuf>),
    /// Take a clip out of the list, without deleting its file.
    ForgetClip(PathBuf),
    // Skills
    NewSkill,
    SaveSkill(SkillItem),
    DeleteSkill(String),
    SetSkillActive(String, bool),
    /// Niche or topic of the videos.
    SetNiche(String),
    /// Words, or a repository, to look for on GitHub.
    SearchSkills(String),
    OpenSkillRepository(String),
    /// One of the open repository, by position.
    DownloadSkill(usize),
    // Social networks
    /// Save the keys and link the account; an empty secret keeps the saved one.
    LinkAccount {
        index: usize,
        id: String,
        secret: String,
        token: String,
    },
    UnlinkAccount(usize),
    /// Stop waiting for the browser, or stop publishing.
    CancelSocial,
    /// Get a clip ready to publish.
    PublishClip {
        clip: PathBuf,
        title: String,
    },
    PublishVideo(PathBuf),
    /// Ask the AI for the text; carries the title typed so far.
    WritePost(String),
    Publish {
        title: String,
        text: String,
    },
    /// Open the network's console, or its page to upload by hand.
    OpenNetwork {
        index: usize,
        console: bool,
    },
    OpenPost(usize),
    // Kick
    /// A link or a channel.
    KickSearch(String),
    /// The page is shown: bring the channels up to date.
    KickShown,
    KickSelect(usize),
    KickDownload {
        from: String,
        to: String,
        /// Start the clips when it is done.
        clips: bool,
    },
    KickCancel,
    KickFollow(String),
    KickUnfollow(String),
    /// Keeps the camera of "Crear clips" for this channel, or forgets the kept one.
    KickCamera(String),
    /// An option of the automatic clips changed (already applied to the state).
    KickAutoChanged,
    /// Look for new streams now.
    KickCheck,
    // Video editor
    /// Open a clip in the editor.
    EditClip(PathBuf),
    /// Open any video in the editor.
    EditVideo(PathBuf),
    /// A letter for the subtitles, from a file.
    AddFont(PathBuf, LookOf),
    /// Another moment, or its ends, or play: refresh its picture.
    ReviewChanged,
    /// Cut the moments that are kept.
    ReviewDone,
    /// Something of [`EditorState`] changed (already applied): refresh the preview.
    EditorChanged,
    /// Pixels the preview fills in the window.
    EditorScreen(u32, u32),
    /// Use this file as background music.
    EditorMusic(PathBuf),
    /// Put this picture on top.
    EditorPicture(PathBuf),
    /// Files dropped on the editor: a video, music or a picture.
    EditorImport(Vec<PathBuf>),
    EditorExport,
    EditorCancelExport,
    EditorPlayExport,
    EditorRevealExport,
    /// The first-run guide was completed or skipped.
    /// `None` takes the answer back.
    RateClip {
        clip: PathBuf,
        answer: Option<(bool, Option<usize>)>,
    },
    ForgetTaste,
    /// Ask the AI for a better version of a skill, without saving it.
    ImproveSkill(SkillItem),
    FinishOnboarding,
    /// The window is about to close.
    WindowClosed(WindowSize),
    Detect,
    Prepare,
    /// Install or download everything that is missing.
    InstallAll,
    /// Stops what is being installed or downloaded.
    SetupCancel,
    /// Fix one row of the tools list.
    FixTool(usize),
    OpenModels,
    OpenLogs,
    // Assistant
    AssistantSend(String),
    AssistantStop,
    AssistantClear,
    // AI providers
    /// Make this provider the one used by the assistant and the clip finder.
    UseProvider(usize),
    SaveProvider {
        index: usize,
        key: Option<String>,
        model: String,
        base_url: String,
    },
    DeleteKey(usize),
    TestProvider(usize),
    /// Look again for installed models and prices.
    RefreshModels,
    /// Read Ollama's catalog, unless it already was.
    LibraryLoad,
    /// Show or hide the versions of a model.
    LibraryOpen(String),
    /// Name and size in GB.
    LibraryPull(String, f64),
    LibraryCancel,
    SetAutoHelp(bool),
    /// Count the use of the AI again (the day may have changed).
    RefreshUsage,
    /// USD a month; 0 is no limit.
    SetUsageLimit(u32),
    OpenUrl(String),
    // Updates of the app itself
    CheckUpdate,
    /// Download the new version, replace the app and restart.
    InstallUpdate,
}
