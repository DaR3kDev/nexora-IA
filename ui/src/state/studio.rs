//! The page "Crear clips".

use super::*;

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
    /// The camera is being looked for.
    pub finding_camera: bool,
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
            finding_camera: false,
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
