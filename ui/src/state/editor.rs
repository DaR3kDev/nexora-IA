//! The page "Editar video".

use super::*;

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
