//! Plain view state (no gpui types), so worker threads can build updates for it.

use std::collections::BTreeMap;

use crate::camera::CameraBox;
use crate::download::Download;
use crate::picture::Picture;
use crate::text_look::{LookOf, TextLook};
use crate::undo::Undo;
use crate::work::Work;
use std::path::PathBuf;
use std::sync::Arc;

pub const LAYOUTS: [&str; 4] = ["Original", "Horizontal", "Vertical", "Dividido"];
/// Size of the finished video.
pub const QUALITIES: [&str; 4] = ["Automática", "1080p", "2K", "4K"];
pub const QUALITY_HINT: &str = "Automática usa toda la definición del video original. Una mayor pesa más, pero no añade detalle";
/// The last one is drawn by the user.
pub const CAMERA_POSITIONS: [&str; 5] = [
    "Arriba izq.",
    "Arriba der.",
    "Abajo izq.",
    "Abajo der.",
    "Marcarla…",
];
pub const CAMERA_DRAWN: usize = 4;
/// How many clips of each video.
pub const CLIP_COUNTS: [&str; 4] = ["Los mejores", "5", "10", "Todos"];
pub const DURATIONS: [&str; 4] = ["15 s", "30 s", "60 s", "90 s"];
pub const DURATION_SECS: [u32; 4] = [15, 30, 60, 90];

#[derive(Debug, Clone)]
pub struct VideoItem {
    pub name: String,
    pub path: PathBuf,
}

impl VideoItem {
    pub fn new(path: PathBuf) -> Self {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        Self { name, path }
    }
}

#[derive(Debug, Clone)]
pub struct ToolItem {
    pub name: String,
    pub ok: bool,
    pub detail: String,
    /// Label of the button that fixes it ("Instalar", "Ir a descargar"); `None` = no button.
    pub fix: Option<String>,
}

/// How a video looks in one format.
#[derive(Debug, Clone)]
pub struct Sample {
    pub picture: Picture,
    pub width: u32,
    pub height: u32,
}

impl Sample {
    /// Its size inside a box, without changing its shape.
    pub(crate) fn fit(&self, (width, height): (f32, f32)) -> (f32, f32) {
        let (w, h) = (self.width.max(1) as f32, self.height.max(1) as f32);
        let scale = (width / w).min(height / h);
        (w * scale, h * scale)
    }
}

#[test]
fn samples_keep_their_shape() {
    let sample = |width, height| Sample {
        picture: Picture::new(PreviewFrame {
            width: 1,
            height: 1,
            bgra: vec![0; 4],
        })
        .unwrap(),
        width,
        height,
    };
    assert_eq!(sample(1600, 900).fit((80., 80.)), (80., 45.));
    assert_eq!(sample(900, 1600).fit((80., 80.)), (45., 80.));
}

/// A finished clip, for the results list.
#[derive(Debug, Clone)]
pub struct ClipResult {
    pub title: String,
    /// Name of the video it comes from (or "Todos los videos" for the montage).
    pub source: String,
    pub secs: u32,
    /// From 0 to 100, if the AI rated it.
    pub score: Option<u8>,
    /// Why the AI chose it, if a skill asked for it.
    pub note: String,
    pub path: PathBuf,
    /// Whether it is useful to the user and, if not, the position of the reason.
    pub answer: Option<(bool, Option<usize>)>,
}

impl ClipResult {
    /// "1 min 05 s".
    pub(crate) fn length(&self) -> String {
        match self.secs / 60 {
            0 => format!("{} s", self.secs),
            minutes => format!("{minutes} min {:02} s", self.secs % 60),
        }
    }
}

/// Clips on screen before asking for more.
pub const HISTORY_PAGE: usize = 24;

/// A clip of any job, also from other days.
#[derive(Debug, Clone)]
pub struct PastClip {
    pub clip: ClipResult,
    /// "hace 3 días".
    pub when: String,
    /// Its file is still where it was saved.
    pub here: bool,
    /// Title, original and what is said, as [`searchable`] leaves them.
    pub search: String,
    pub picture: Option<Picture>,
}

impl PastClip {
    /// It has every word of the search.
    pub fn matches(&self, query: &str) -> bool {
        let query = searchable(query);
        query
            .split_whitespace()
            .all(|word| self.search.contains(word))
    }
}

/// Without capitals or accents, so that "persecucion" finds "Persecución".
pub fn searchable(text: &str) -> String {
    let plain = |c| match c {
        'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
        'é' | 'è' | 'ë' | 'ê' => 'e',
        'í' | 'ì' | 'ï' | 'î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
        'ú' | 'ù' | 'ü' | 'û' => 'u',
        c => c,
    };
    text.to_lowercase().chars().map(plain).collect()
}

#[derive(Debug, Clone, Default)]
pub struct HistoryState {
    /// The newest first.
    pub clips: Vec<PastClip>,
    /// They were already read, even if there is none.
    pub loaded: bool,
    /// Grows each time the list is read.
    pub changed: u64,
}

/// Why a clip is not useful.
pub const CLIP_REASONS: [&str; 4] = ["Aburrido", "No se entiende", "Mal cortado", "Mal título"];

/// A moment the AI found, before it is cut. Times are seconds of its video.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// Position of its video in the job.
    pub video: usize,
    pub source: String,
    pub title: String,
    pub start: f64,
    pub end: f64,
    /// How far the ends can go.
    pub from: f64,
    pub to: f64,
    pub score: Option<u8>,
    pub note: String,
    /// It becomes a clip.
    pub keep: bool,
    /// What is said around it: start, end and text.
    pub lines: Vec<(f64, f64, String)>,
}

impl Candidate {
    /// What is said in it.
    pub(crate) fn words(&self) -> String {
        let inside = |(start, end, _): &&(f64, f64, String)| {
            (self.start..self.end).contains(&((start + end) / 2.0))
        };
        let lines: Vec<&str> = self
            .lines
            .iter()
            .filter(inside)
            .map(|(_, _, text)| text.as_str())
            .collect();
        lines.join(" ")
    }

    /// Moves one end without passing the other nor its limits.
    pub(crate) fn trim(&mut self, is_start: bool, step: f64, shortest: f64) {
        if is_start {
            self.start = (self.start + step).min(self.end - shortest).max(self.from);
        } else {
            self.end = (self.end + step).max(self.start + shortest).min(self.to);
        }
    }
}

#[test]
fn the_ends_of_a_moment_stay_in_order() {
    let mut item = Candidate {
        video: 0,
        source: String::new(),
        title: String::new(),
        start: 10.0,
        end: 20.0,
        from: 7.0,
        to: 24.0,
        score: None,
        note: String::new(),
        keep: true,
        lines: vec![(8.0, 9.5, "antes".into()), (11.0, 13.0, "dentro".into())],
    };
    assert_eq!(item.words(), "dentro");
    item.trim(true, -5.0, 2.0);
    item.trim(false, 5.0, 2.0);
    assert_eq!((item.start, item.end), (7.0, 24.0));
    assert_eq!(item.words(), "antes dentro");
    item.trim(false, -50.0, 2.0);
    assert_eq!((item.start, item.end), (7.0, 9.0));
}

/// The moments waiting for the user; without any there is nothing to review.
#[derive(Debug, Clone, Default)]
pub struct ReviewState {
    /// Another for each job.
    pub id: u64,
    pub items: Vec<Candidate>,
    pub selected: usize,
    /// Seconds since the beginning of the clip.
    pub position: f64,
    pub playing: bool,
    pub frame: Option<PreviewFrame>,
}

/// Where the voice of the streamer is.
pub const MICROPHONES: [&str; 5] = ["Automática", "Pista 1", "Pista 2", "Pista 3", "Pista 4"];

#[derive(Debug, Clone)]
pub struct StudioState {
    pub videos: Vec<VideoItem>,
    /// The first video in each of [`LAYOUTS`]; empty until they are made.
    pub samples: Vec<Sample>,
    pub layout_index: usize,
    pub camera_index: usize,
    /// Where it is, if the user drew it.
    pub camera_box: CameraBox,
    pub quality_index: usize,
    pub duration_index: usize,
    pub count_index: usize,
    /// Position in [`MICROPHONES`].
    pub microphone: usize,
    pub montage: bool,
    /// Draw what is said on the clips.
    pub subtitles: bool,
    pub look: TextLook,
    /// Wait for the user before cutting.
    pub ask_first: bool,
    pub review: ReviewState,
    /// Niche or topic of the videos.
    pub niche: String,
    pub output_dir: Option<PathBuf>,
    pub ready: bool,
    pub running: bool,
    pub progress: f32,
    pub status: String,
    pub work: Work,
    pub last_output: Option<PathBuf>,
    pub hardware_summary: String,
    /// "Quedan unos 5 min"; empty when unknown.
    pub eta: String,
    /// Clips of the last job, in order (the montage first, if any).
    pub results: Vec<ClipResult>,
    /// A picture of each one, when it is ready.
    pub pictures: BTreeMap<PathBuf, Picture>,
}

impl Default for StudioState {
    fn default() -> Self {
        Self {
            videos: Vec::new(),
            samples: Vec::new(),
            layout_index: 0,
            camera_index: 1,
            camera_box: CameraBox::default(),
            quality_index: 0,
            duration_index: 3,
            count_index: 0,
            microphone: 0,
            montage: false,
            subtitles: true,
            look: TextLook::default(),
            ask_first: true,
            review: ReviewState::default(),
            niche: String::new(),
            output_dir: None,
            ready: false,
            running: false,
            progress: 0.0,
            status: "Detectando hardware…".into(),
            work: Work::default(),
            last_output: None,
            hardware_summary: "Detectando hardware…".into(),
            eta: String::new(),
            results: Vec::new(),
            pictures: BTreeMap::new(),
        }
    }
}

pub const TEXT_SIZES: [&str; 3] = ["Pequeño", "Normal", "Grande"];
pub const TEXT_POSITIONS: [&str; 3] = ["Abajo", "Centro", "Arriba"];
pub const PICTURE_PLACES: [&str; 5] = [
    "Arriba izq.",
    "Arriba der.",
    "Abajo izq.",
    "Abajo der.",
    "Centro",
];

/// A line of text on the video, in seconds of the original video.
#[derive(Debug, Clone, PartialEq)]
pub struct CueItem {
    pub start: f64,
    pub end: f64,
    pub text: String,
    /// When each word begins, if it is known.
    pub words: Vec<f64>,
}

/// A frame of the preview (BGRA). The window takes it out of the state to draw it.
#[derive(Clone)]
pub struct PreviewFrame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl std::fmt::Debug for PreviewFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PreviewFrame({}x{})", self.width, self.height)
    }
}

/// What the user decides about the clip being edited, which is what can be undone.
#[derive(Debug, Clone, PartialEq)]
pub struct Edit {
    start: f64,
    end: f64,
    layout_index: usize,
    camera_index: usize,
    camera_box: CameraBox,
    quality_index: usize,
    subtitles: bool,
    cues: Vec<CueItem>,
    cues_edited: bool,
    text_size: usize,
    text_position: usize,
    look: TextLook,
    voice: f32,
    music: Option<PathBuf>,
    music_volume: f32,
    picture: Option<PathBuf>,
    picture_place: usize,
    picture_width: f32,
}

/// The clip open in "Editar video". The view changes it and sends
/// [`Action::EditorChanged`]; the logic then refreshes the preview.
#[derive(Debug, Clone)]
pub struct EditorState {
    /// A video is open.
    pub open: bool,
    /// Being opened.
    pub loading: bool,
    pub title: String,
    /// Length of the original video, in seconds.
    pub duration: f64,
    /// Stretch of the original video that is kept.
    pub start: f64,
    pub end: f64,
    /// Seconds since `start`.
    pub position: f64,
    pub playing: bool,
    pub frame: Option<PreviewFrame>,
    pub layout_index: usize,
    pub camera_index: usize,
    /// Where it is, if the user drew it.
    pub camera_box: CameraBox,
    pub quality_index: usize,
    pub subtitles: bool,
    pub cues: Vec<CueItem>,
    /// Changed by hand: never rebuilt automatically.
    pub cues_edited: bool,
    /// Grows when the logic replaces `cues`.
    pub cues_version: u64,
    pub text_size: usize,
    pub text_position: usize,
    pub look: TextLook,
    /// Volume of the video, 1.0 = as recorded.
    pub voice: f32,
    pub music: Option<PathBuf>,
    pub music_volume: f32,
    pub picture: Option<PathBuf>,
    pub picture_place: usize,
    /// Share of the frame's width.
    pub picture_width: f32,
    pub exporting: bool,
    pub exported: Option<PathBuf>,
    pub status: String,
    /// The whole original video, to draw the camera on it.
    pub whole: Option<Sample>,
    pub undo: Undo<Edit>,
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            open: false,
            loading: false,
            title: String::new(),
            duration: 0.0,
            start: 0.0,
            end: 0.0,
            position: 0.0,
            playing: false,
            frame: None,
            layout_index: 0,
            camera_index: 1,
            camera_box: CameraBox::default(),
            quality_index: 0,
            subtitles: true,
            cues: Vec::new(),
            cues_edited: false,
            cues_version: 0,
            text_size: 1,
            text_position: 0,
            look: TextLook::default(),
            voice: 1.0,
            music: None,
            music_volume: 0.25,
            picture: None,
            picture_place: 1,
            picture_width: 0.25,
            exporting: false,
            exported: None,
            status: String::new(),
            whole: None,
            undo: Undo::default(),
        }
    }
}

impl EditorState {
    /// Length of the edited clip.
    pub fn length(&self) -> f64 {
        (self.end - self.start).max(0.0)
    }
}

#[derive(Debug, Clone)]
pub struct SetupState {
    pub hardware: Vec<String>,
    pub profile: String,
    pub tools: Vec<ToolItem>,
    pub busy: bool,
    /// What is being installed, in order; empty if nothing is.
    pub steps: Vec<Download>,
    pub status: String,
}

impl Default for SetupState {
    fn default() -> Self {
        Self {
            hardware: Vec::new(),
            profile: "Detectando…".into(),
            tools: Vec::new(),
            busy: true,
            steps: Vec::new(),
            status: "Detectando hardware y herramientas…".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
    /// "Using tool X" notes.
    Tool,
    Error,
}

#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub role: Role,
    pub text: String,
}

/// Suggestions shown under the chat so a new user knows what to ask.
pub const QUICK_PROMPTS: [&str; 4] = [
    "¿Qué me falta para empezar?",
    "Busca los videos de mi carpeta Videos y hazme clips verticales de 30 segundos",
    "Explícame cómo funciona Nexora paso a paso",
    "¿Cómo va el trabajo?",
];

#[derive(Debug, Clone, Default)]
pub struct AssistantState {
    pub messages: Vec<ChatMessage>,
    pub thinking: bool,
    /// Active AI provider, e.g. "Ollama (local) · qwen2.5:3b".
    pub provider_label: String,
}

impl AssistantState {
    pub fn push(&mut self, role: Role, text: impl Into<String>) {
        self.messages.push(ChatMessage {
            role,
            text: text.into(),
        });
        // A long chat must not grow without limit.
        if self.messages.len() > 200 {
            self.messages.drain(..self.messages.len() - 200);
        }
    }

    /// Appends streamed text to the last assistant message (or starts one).
    pub fn append(&mut self, delta: &str) {
        match self.messages.last_mut() {
            Some(m) if m.role == Role::Assistant => m.text.push_str(delta),
            _ => self.push(Role::Assistant, delta),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProviderItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub local: bool,
    pub needs_key: bool,
    /// e.g. "••••3f9a", empty when no token is saved.
    pub key_hint: String,
    pub model: String,
    pub model_placeholder: String,
    pub base_url: String,
    pub url_editable: bool,
    pub key_url: String,
    /// "Gratis", "De pago"…
    pub cost: String,
    /// Free up to a limit; then it charges.
    pub free_quota: bool,
    /// Shared, because some lists are long.
    pub models: Arc<Vec<ModelItem>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Price {
    Free,
    Paid,
}

/// A model to choose, with what it costs.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelItem {
    pub id: String,
    pub price: Price,
    pub detail: String,
    pub cheapest: bool,
    /// The assistant needs a model that can use tools.
    pub tools: bool,
}

/// Whether a model runs well on this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// Whole on the graphics card.
    Gpu,
    /// With the RAM and the processor.
    Slow,
    No,
}

/// A model of Ollama's catalog.
#[derive(Debug, Clone, PartialEq)]
pub struct FamilyItem {
    pub name: String,
    pub about: String,
    /// The assistant needs a model that can use tools.
    pub tools: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VersionItem {
    pub id: String,
    pub gigabytes: f64,
    /// "128K", "1M".
    pub context: String,
    /// Made for Apple computers.
    pub mlx: bool,
    /// `None` while the computer is being analysed.
    pub fit: Option<Fit>,
}

/// Ollama's catalog, on the IA page.
#[derive(Debug, Clone, Default)]
pub struct LibraryState {
    pub families: Vec<FamilyItem>,
    pub loading: bool,
    /// Every page was read.
    pub complete: bool,
    /// Family whose versions are shown.
    pub open: Option<String>,
    pub versions: Vec<VersionItem>,
    pub error: String,
    pub pull: Option<Download>,
}

/// From this share of the limit on, the app warns.
pub const USAGE_NEAR: f32 = 0.8;

/// What the AI was used for, as named on the page.
pub const USAGE_AREAS: [&str; 3] = ["Buscar clips", "Asistente", "Textos y pruebas"];

/// Tokens and USD of one day.
#[derive(Debug, Clone, Default)]
pub struct UsageDay {
    /// "22 dic".
    pub label: String,
    pub tokens: u64,
    pub cost: f64,
}

#[derive(Debug, Clone, Default)]
pub struct UsageModel {
    pub name: String,
    pub provider: String,
    /// It runs on this computer: free.
    pub local: bool,
    pub calls: u64,
    pub tokens: u64,
    pub cost: f64,
    /// Questions whose price is not known.
    pub unpriced: u64,
}

/// The last days, today included.
#[derive(Debug, Clone, Default)]
pub struct UsageReport {
    pub calls: u64,
    pub input: u64,
    pub output: u64,
    pub cost: f64,
    pub unpriced: u64,
    pub days: Vec<UsageDay>,
    /// The most used first.
    pub models: Vec<UsageModel>,
    /// Tokens for each of [`USAGE_AREAS`].
    pub areas: [u64; 3],
}

#[derive(Debug, Clone, Default)]
pub struct UsageState {
    /// USD a month from which the app warns; 0 is no limit.
    pub limit: u32,
    pub month_cost: f64,
    pub month_day: u32,
    pub month_days: u32,
    /// Day the month starts again, "1 ene".
    pub resets: String,
    /// The last 7 and 30 days.
    pub reports: [UsageReport; 2],
}

impl UsageState {
    /// Share of the limit already spent; `None` without a limit.
    pub fn spent(&self) -> Option<f32> {
        (self.limit > 0).then(|| (self.month_cost / f64::from(self.limit)) as f32)
    }

    /// The same as text, "27 %".
    pub fn percent(&self) -> String {
        format!("{:.0} %", (self.spent().unwrap_or(0.) * 100.).round())
    }
}

#[derive(Debug, Clone, Default)]
pub struct ProvidersState {
    pub items: Vec<ProviderItem>,
    pub active: usize,
    /// Provider shown in the editor.
    pub selected: usize,
    pub status: String,
    pub busy: bool,
    /// The list of prices could not be read.
    pub prices_failed: bool,
    /// The assistant explains failed jobs on its own.
    pub auto_help: bool,
}

/// A guide for the AI, as shown and edited on its page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkillItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub body: String,
    pub active: bool,
    /// Page it was downloaded from.
    pub source: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RepositoryItem {
    /// "owner/name".
    pub name: String,
    pub description: String,
    pub stars: u64,
}

#[derive(Debug, Clone, Default)]
pub struct SkillsState {
    pub items: Vec<SkillItem>,
    /// Id of the skill in the editor.
    pub selected: Option<String>,
    /// Repositories found on GitHub.
    pub repositories: Vec<RepositoryItem>,
    /// The one that is open, and the names of its skills.
    pub repository: Option<String>,
    pub remote: Vec<String>,
    /// Id and new text of a skill, written by the AI and not saved yet.
    pub proposal: Option<(String, String)>,
    /// Clips the user marked as useful and as not useful.
    pub learned: (usize, usize),
    pub busy: bool,
    pub status: String,
}

/// How a network is linked, and the account in use.
#[derive(Debug, Clone)]
pub struct NetworkItem {
    pub name: &'static str,
    pub note: &'static str,
    pub steps: &'static [&'static str],
    pub id_label: &'static str,
    /// Empty = the network does not ask for it (also the next two).
    pub secret_label: &'static str,
    pub token_label: &'static str,
    /// Address to register in the network's console.
    pub redirect: &'static str,
    pub app_id: String,
    pub secret_hint: String,
    pub account: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostState {
    Waiting,
    Working,
    Done,
    Failed,
}

/// How the video is doing on one network.
#[derive(Debug, Clone)]
pub struct PostResult {
    pub name: &'static str,
    pub state: PostState,
    pub progress: f32,
    pub text: String,
    pub url: Option<String>,
}

pub const PRIVACY: [&str; 3] = ["Privado", "Oculto", "Público"];

#[derive(Debug, Clone, Default)]
pub struct SocialState {
    pub items: Vec<NetworkItem>,
    /// Grows when `items` is read again.
    pub version: u64,
    /// Network whose link is on screen.
    pub selected: usize,
    /// Networks ticked for the next video.
    pub chosen: Vec<bool>,
    pub video: Option<PathBuf>,
    pub picture: Option<Picture>,
    pub title: String,
    pub text: String,
    /// Grows when the logic replaces `title` or `text`.
    pub form: u64,
    /// YouTube only.
    pub privacy: usize,
    pub kids: bool,
    /// Waiting for the permission in the browser.
    pub linking: bool,
    pub busy: bool,
    pub publishing: bool,
    pub results: Vec<PostResult>,
    pub status: String,
}

#[derive(Debug, Clone, Default)]
pub struct KickItem {
    pub title: String,
    /// "19 dic", in local time; empty when unknown.
    pub date: String,
    /// 0 = unknown.
    pub secs: f64,
    pub category: String,
    pub views: u64,
}

/// How a channel looks on Kick.
#[derive(Debug, Clone, Default)]
pub struct KickChannel {
    pub name: String,
    pub verified: bool,
    pub followers: u64,
    pub category: String,
    /// People watching, if it is live now.
    pub live: Option<u64>,
    pub photo: Option<Picture>,
    pub banner: Option<Picture>,
}

#[derive(Debug, Clone)]
pub struct KickStreamer {
    pub channel: String,
    /// Day of the last stream seen, "19 dic".
    pub last: String,
}

pub const KICK_QUALITIES: [&str; 3] = ["1080p", "720p", "480p"];
/// How much of each new stream is used.
pub const KICK_HOURS: [(&str, Option<u32>); 4] = [
    ("1 h", Some(1)),
    ("2 h", Some(2)),
    ("4 h", Some(4)),
    ("Todo", None),
];

#[derive(Debug, Clone, Default)]
pub struct KickState {
    /// Channel whose streams are listed.
    pub open: Option<String>,
    /// The channels known so far, by their name in the address.
    pub channels: BTreeMap<String, KickChannel>,
    pub items: Vec<KickItem>,
    pub selected: Option<usize>,
    /// Name and bytes per second.
    pub qualities: Vec<(String, u64)>,
    pub quality: usize,
    /// Grows when another stream is opened.
    pub version: u64,
    pub busy: bool,
    pub download: Option<Download>,
    pub status: String,
    /// Channels whose new streams become clips on their own.
    pub streamers: Vec<KickStreamer>,
    pub auto: bool,
    pub auto_quality: usize,
    pub auto_hours: usize,
    pub auto_delete: bool,
    pub auto_status: String,
    pub auto_download: Option<Download>,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateState {
    /// Version running now, e.g. "0.3.0".
    pub current: String,
    /// Newer version found, e.g. "0.4.0".
    pub available: Option<String>,
    /// What changed (release notes, shortened).
    pub notes: String,
    pub status: String,
    pub busy: bool,
    pub download: Option<Download>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Done,
    Info,
    /// The user has to do something.
    Need,
    Failed,
}

/// Where the button of a notice leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Assistant,
    Clips,
    Social,
    Setup,
    Ai,
    Usage,
}

#[derive(Debug, Clone)]
pub enum ToastButton {
    Go(Place),
    Do(Action),
}

/// How something ended, shown over any page. Progress is not told here: it stays next to
/// what is being done.
#[derive(Debug, Clone)]
pub struct Toast {
    /// Given when it is shown.
    pub id: u64,
    pub kind: ToastKind,
    pub title: String,
    pub text: String,
    pub button: Option<(String, ToastButton)>,
}

impl Toast {
    fn new(kind: ToastKind, title: impl Into<String>) -> Self {
        Self {
            id: 0,
            kind,
            title: title.into(),
            text: String::new(),
            button: None,
        }
    }

    pub fn done(title: impl Into<String>) -> Self {
        Self::new(ToastKind::Done, title)
    }

    pub fn info(title: impl Into<String>) -> Self {
        Self::new(ToastKind::Info, title)
    }

    pub fn need(title: impl Into<String>) -> Self {
        Self::new(ToastKind::Need, title)
    }

    pub fn failed(title: impl Into<String>) -> Self {
        Self::new(ToastKind::Failed, title)
    }

    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }

    pub fn go(mut self, label: impl Into<String>, place: Place) -> Self {
        self.button = Some((label.into(), ToastButton::Go(place)));
        self
    }

    pub fn act(mut self, label: impl Into<String>, action: Action) -> Self {
        self.button = Some((label.into(), ToastButton::Do(action)));
        self
    }
}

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

impl EditorState {
    /// Its decisions as they are now.
    pub(crate) fn decided(&self) -> Edit {
        Edit {
            start: self.start,
            end: self.end,
            layout_index: self.layout_index,
            camera_index: self.camera_index,
            camera_box: self.camera_box,
            quality_index: self.quality_index,
            subtitles: self.subtitles,
            cues: self.cues.clone(),
            cues_edited: self.cues_edited,
            text_size: self.text_size,
            text_position: self.text_position,
            look: self.look.clone(),
            voice: self.voice,
            music: self.music.clone(),
            music_volume: self.music_volume,
            picture: self.picture.clone(),
            picture_place: self.picture_place,
            picture_width: self.picture_width,
        }
    }

    /// Goes back to `edit`, stopped at the same place of the video if it is still there.
    fn restore(&mut self, edit: Edit) {
        let seen = self.start + self.position;
        self.playing = false;
        self.start = edit.start;
        self.end = edit.end;
        self.position = (seen - self.start).clamp(0.0, self.length());
        self.layout_index = edit.layout_index;
        self.camera_index = edit.camera_index;
        self.camera_box = edit.camera_box;
        self.quality_index = edit.quality_index;
        self.subtitles = edit.subtitles;
        if self.cues != edit.cues {
            self.cues = edit.cues;
            self.cues_version += 1;
        }
        self.cues_edited = edit.cues_edited;
        self.text_size = edit.text_size;
        self.text_position = edit.text_position;
        self.look = edit.look;
        self.voice = edit.voice;
        self.music = edit.music;
        self.music_volume = edit.music_volume;
        self.picture = edit.picture;
        self.picture_place = edit.picture_place;
        self.picture_width = edit.picture_width;
    }

    /// Undoes the last change, or does it again. `false` if there is none.
    pub(crate) fn step(&mut self, back: bool) -> bool {
        let now = self.decided();
        let edit = if back {
            self.undo.undo(now)
        } else {
            self.undo.redo(now)
        };
        let found = edit.is_some();
        if let Some(edit) = edit {
            self.restore(edit);
        }
        found
    }
}

#[test]
fn an_edit_is_undone_and_done_again() {
    let mut e = EditorState {
        duration: 60.0,
        end: 60.0,
        position: 30.0,
        ..Default::default()
    };
    let before = e.decided();
    e.start = 20.0;
    e.position = 0.0;
    e.layout_index = 3;
    e.undo.changed(before.clone(), std::time::Instant::now());
    let after = e.decided();
    assert!(e.step(true));
    assert_eq!(e.decided(), before);
    assert_eq!(e.position, 20.0, "still on the same picture");
    assert!(!e.step(true));
    assert!(e.step(false));
    assert_eq!(e.decided(), after);
}
