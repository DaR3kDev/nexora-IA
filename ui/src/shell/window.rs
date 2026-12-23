//! The main window, the action dispatch and the thread-safe update channel.

use std::rc::Rc;
use std::sync::Arc;

use futures::StreamExt;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui::{
    App, AppContext, Bounds, Context, Entity, ExternalPaths, Focusable, InteractiveElement,
    IntoElement, KeyBinding, ParentElement, QuitMode, Render, RenderImage, ScrollHandle,
    SharedString, Styled, Subscription, TaskExt, TitlebarOptions, Window, WindowBounds,
    WindowOptions, div, px, rgb, size,
};
use gpui_platform::application;

use crate::pages::studio::work::WorkTab;
use crate::parts::icons::Icons;
use crate::parts::input::{Submitted, TextInput};
use crate::parts::theme;
use crate::parts::widgets::marks;
use crate::shell::layout::{CORNER, EDGE, MIN_WINDOW, Screen};
use crate::state::{Action, AppState, WindowSize};

pub type Update = Box<dyn FnOnce(&mut AppState) + Send>;
type Handler = Box<dyn Fn(&Action, &AppState, &Ui) -> bool>;

/// Thread-safe handle to change the view state from any thread (gpui's counterpart of
/// Slint's `upgrade_in_event_loop`). Updates are applied in order on the UI thread.
#[derive(Clone)]
pub struct Ui {
    tx: UnboundedSender<Update>,
}

impl Ui {
    /// A handle whose updates go to the returned receiver instead of a window (tests, CLI).
    pub fn detached() -> (Self, futures::channel::mpsc::UnboundedReceiver<Update>) {
        let (tx, rx) = unbounded();
        (Self { tx }, rx)
    }

    pub fn update(&self, f: impl FnOnce(&mut AppState) + Send + 'static) {
        let _ = self.tx.unbounded_send(Box::new(f));
    }
}

/// Action handlers registered by the feature modules' `bind` functions.
#[derive(Default)]
pub struct Bindings {
    handlers: Vec<Handler>,
}

impl Bindings {
    /// Registers a handler; it returns `true` when it handled the action.
    pub fn on(&mut self, handler: impl Fn(&Action, &AppState, &Ui) -> bool + 'static) {
        self.handlers.push(Box::new(handler));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tab {
    Assistant,
    Studio,
    History,
    Edit,
    Kick,
    Social,
    Skills,
    Providers,
    Setup,
}

impl Tab {
    pub(crate) const ALL: [Tab; 9] = [
        Tab::Assistant,
        Tab::Studio,
        Tab::Kick,
        Tab::Edit,
        Tab::History,
        Tab::Social,
        Tab::Skills,
        Tab::Providers,
        Tab::Setup,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Tab::Assistant => "Asistente",
            Tab::Studio => "Crear clips",
            Tab::History => "Mis clips",
            Tab::Edit => "Editar video",
            Tab::Kick => "Directos de Kick",
            Tab::Social => "Redes",
            Tab::Skills => "Skills",
            Tab::Providers => "IA",
            Tab::Setup => "Equipo y modelos",
        }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Tab::Assistant => "Asistente",
            Tab::Studio => "Crear clips",
            Tab::History => "Mis clips",
            Tab::Edit => "Editar video",
            Tab::Kick => "Directos de Kick",
            Tab::Social => "Redes sociales",
            Tab::Skills => "Skills",
            Tab::Providers => "Inteligencia artificial",
            Tab::Setup => "Equipo y modelos",
        }
    }

    pub(crate) fn subtitle(self) -> &'static str {
        match self {
            Tab::Assistant => "Dile lo que quieres con tus palabras y lo hace por ti",
            Tab::Studio => "Agrega tus videos, elige el formato y genera los clips",
            Tab::Edit => "Mira el resultado mientras recortas y agregas textos, música o tu logo",
            Tab::History => "Todos los clips que has sacado, para verlos, editarlos o publicarlos",
            Tab::Kick => "Trae un directo por su enlace, o sigue a un streamer y recibe sus clips",
            Tab::Social => "Vincula tus cuentas y publica tus videos sin salir de Nexora",
            Tab::Skills => "Guías que cualquier IA sigue para elegir y titular tus clips",
            Tab::Providers => "Elige qué IA usar y mira cuánto la usas",
            Tab::Setup => "Lo que detectamos en tu equipo y lo que falta instalar",
        }
    }

    pub(crate) fn icon(self) -> &'static str {
        match self {
            Tab::Assistant => "assistant",
            Tab::Studio => "clips",
            Tab::History => "library",
            Tab::Edit => "edit",
            Tab::Kick => "kick",
            Tab::Social => "social",
            Tab::Skills => "skills",
            Tab::Providers => "ai",
            Tab::Setup => "setup",
        }
    }

    /// `NEXORA_TAB=clips|historial|kick|editar|redes|skills|ia|uso|equipo` opens another tab first (handy for screenshots).
    fn from_env() -> Self {
        match std::env::var("NEXORA_TAB")
            .unwrap_or_default()
            .to_lowercase()
            .as_str()
        {
            "clips" | "editor" => Tab::Studio,
            "editar" => Tab::Edit,
            "historial" => Tab::History,
            "kick" => Tab::Kick,
            "redes" => Tab::Social,
            "skills" => Tab::Skills,
            "ia" | "uso" => Tab::Providers,
            "equipo" => Tab::Setup,
            _ => Tab::Assistant,
        }
    }
}

pub struct MainWindow {
    pub(crate) state: AppState,
    pub(crate) tab: Tab,
    /// Measures of the window, renewed on each draw.
    pub(crate) screen: Screen,
    /// Part of the page on screen when both don't fit, and the page it belongs to.
    pub(crate) pane: usize,
    pane_of: Tab,
    pub(crate) log_scroll: ScrollHandle,
    pub(crate) chat_scroll: ScrollHandle,
    pub(crate) assistant_input: Entity<TextInput>,
    pub(crate) key_input: Entity<TextInput>,
    /// Finds a model, or names one that is not in the list.
    pub(crate) model_input: Entity<TextInput>,
    pub(crate) models_open: bool,
    /// 0 the AIs to choose from, 1 what they have used; and the days shown there.
    pub(crate) ai_page: usize,
    pub(crate) usage_view: usize,
    pub(crate) url_input: Entity<TextInput>,
    /// Provider whose values are in the editor fields.
    pub(crate) editor_loaded_for: Option<usize>,
    /// The chat field is cleared on the next render (Enter has no window handle).
    pub(crate) pending_clear: bool,
    /// Subtitle line being corrected: `cues_version` and index.
    pub(crate) cue_selected: Option<(u64, usize)>,
    pub(crate) cue_input: Entity<TextInput>,
    /// Moment whose title is in the field, and its picture.
    pub(crate) review_shown: Option<(u64, usize)>,
    pub(crate) review_picture: Option<Arc<RenderImage>>,
    pub(crate) title_input: Entity<TextInput>,
    /// What is searched in "Mis clips", how many are shown and the list they are from.
    pub(crate) history_input: Entity<TextInput>,
    pub(crate) history_count: usize,
    pub(crate) history_seen: u64,
    /// Letters of this computer, read when the list is opened.
    pub(crate) font_names: Vec<SharedString>,
    pub(crate) fonts_open: bool,
    /// Every option of the subtitles is on view, not only the designs.
    pub(crate) look_open: bool,
    pub(crate) font_input: Entity<TextInput>,
    /// Frame on screen in the video editor.
    pub(crate) preview: Option<Arc<RenderImage>>,
    /// Pixels it fills.
    pub(crate) preview_area: (u32, u32),
    /// Where the camera began to be drawn.
    pub(crate) camera_corner: Option<(f32, f32)>,
    pub(crate) skills_page: usize,
    /// Id of the skill whose text is in the fields.
    pub(crate) skill_loaded: Option<String>,
    /// The delete button was pressed once.
    pub(crate) skill_delete: bool,
    /// The text in the fields was written by the AI and is not saved.
    pub(crate) skill_proposed: bool,
    /// The open skill is shown as Markdown, to edit it.
    pub(crate) skill_raw: bool,
    pub(crate) skill_name: Entity<TextInput>,
    pub(crate) skill_description: Entity<TextInput>,
    pub(crate) skill_body: Entity<TextInput>,
    pub(crate) skill_search: Entity<TextInput>,
    pub(crate) niche_input: Entity<TextInput>,
    pub(crate) social_page: usize,
    /// `form` of the text in the fields, and network whose keys are in theirs.
    pub(crate) post_loaded: u64,
    pub(crate) account_loaded: Option<(u64, usize)>,
    pub(crate) post_title: Entity<TextInput>,
    pub(crate) post_text: Entity<TextInput>,
    pub(crate) social_id: Entity<TextInput>,
    pub(crate) social_secret: Entity<TextInput>,
    pub(crate) social_token: Entity<TextInput>,
    /// `version` of the stream in the fields.
    pub(crate) kick_loaded: u64,
    pub(crate) kick_link: Entity<TextInput>,
    pub(crate) kick_from: Entity<TextInput>,
    pub(crate) kick_to: Entity<TextInput>,
    pub(crate) kick_channel: Entity<TextInput>,
    /// What the page of the clips shows of the job.
    pub(crate) work_tab: WorkTab,
    /// Current page of the first-run guide.
    pub(crate) onboarding_step: usize,
    /// Button that deletes something, pressed once: it asks before doing it.
    pub(crate) confirming: Option<(&'static str, usize)>,
    /// The page whose first field was already focused.
    entered: Option<Tab>,
    /// The pointer is over the notices, and the last one whose time is running.
    pub(crate) toasts_held: bool,
    pub(crate) toasts_timed: u64,
    bindings: Rc<Bindings>,
    ui: Ui,
    _subscriptions: Vec<Subscription>,
}

/// Ctrl+1 to Ctrl+9 (Cmd on a Mac) open the pages, in the order of the bar.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = nexora, no_json)]
struct GoTo(usize);

pub(crate) const SHORTCUT: &str = if cfg!(target_os = "macos") {
    "⌘ "
} else {
    "Ctrl "
};
pub(crate) const OPEN_KEY: &str = if cfg!(target_os = "macos") {
    "⌘ O"
} else {
    "Ctrl O"
};
pub(crate) const GENERATE_KEY: &str = if cfg!(target_os = "macos") {
    "⌘ Enter"
} else {
    "Ctrl Enter"
};

gpui::actions!(
    nexora,
    [
        NextControl,
        PreviousControl,
        OpenVideos,
        Generate,
        CloseNotice,
        Undo,
        Redo
    ]
);

/// Keys that work on any page.
fn app_keys() -> [KeyBinding; 8] {
    let (open, generate, undo, redo, again) = if cfg!(target_os = "macos") {
        ("cmd-o", "cmd-enter", "cmd-z", "cmd-shift-z", "cmd-y")
    } else {
        ("ctrl-o", "ctrl-enter", "ctrl-z", "ctrl-shift-z", "ctrl-y")
    };
    [
        KeyBinding::new("tab", NextControl, None),
        KeyBinding::new("shift-tab", PreviousControl, None),
        KeyBinding::new(open, OpenVideos, None),
        KeyBinding::new(generate, Generate, None),
        KeyBinding::new("escape", CloseNotice, None),
        KeyBinding::new(undo, Undo, None),
        KeyBinding::new(redo, Redo, None),
        KeyBinding::new(again, Redo, None),
    ]
}

fn page_keys() -> [KeyBinding; 9] {
    let keys = if cfg!(target_os = "macos") {
        [
            "cmd-1", "cmd-2", "cmd-3", "cmd-4", "cmd-5", "cmd-6", "cmd-7", "cmd-8", "cmd-9",
        ]
    } else {
        [
            "ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4", "ctrl-5", "ctrl-6", "ctrl-7", "ctrl-8",
            "ctrl-9",
        ]
    };
    let mut page = 0;
    keys.map(|key| {
        page += 1;
        KeyBinding::new(key, GoTo(page - 1), None)
    })
}

/// The last size, or a comfortable one; never larger than the screen.
fn window_bounds(last: Option<WindowSize>, cx: &App) -> WindowBounds {
    let last = last.unwrap_or(WindowSize {
        width: 1280.,
        height: 820.,
        maximized: false,
    });
    let (mut width, mut height) = (last.width.max(MIN_WINDOW.0), last.height.max(MIN_WINDOW.1));
    if let Some(display) = cx.primary_display() {
        let area = display.visible_bounds().size;
        width = width.min(f32::from(area.width) * 0.96);
        height = height.min(f32::from(area.height) * 0.94);
    }
    let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
    if last.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

impl MainWindow {
    pub(crate) fn go_to(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if tab != Tab::Edit {
            self.pause_preview();
        }
        self.save_skill(cx);
        self.confirming = None;
        self.tab = tab;
        if tab == Tab::History {
            self.dispatch(Action::HistoryShown);
        }
        if tab == Tab::Kick {
            self.dispatch(Action::KickShown);
        }
        cx.notify();
    }

    /// Covers the window while files are over it and says what dropping them does.
    fn drop_hint(&self) -> impl IntoElement + use<> {
        let (title, text) = match self.tab {
            Tab::Edit => ("Suelta para editar", "Se abre en el editor"),
            Tab::Social => (
                "Suelta para publicar",
                "Se prepara, pero no se publica todavía",
            ),
            _ => (
                "Suelta para sacar clips",
                "Se añade a la lista de «Crear clips»",
            ),
        };
        div()
            .absolute()
            .inset_0()
            .p_6()
            .bg(rgb(theme::BACKGROUND).opacity(0.98))
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .items_center()
                    .gap_2()
                    .children(marks(theme::ACCENT))
                    .child(div().text_2xl().child(title))
                    .child(div().text_sm().text_color(rgb(theme::MUTED)).child(text)),
            )
    }

    /// The first press of a button that deletes only asks; `true` on the second.
    pub(crate) fn confirmed(&mut self, what: (&'static str, usize)) -> bool {
        if self.confirming == Some(what) {
            self.confirming = None;
            return true;
        }
        self.confirming = Some(what);
        false
    }

    pub(crate) fn dispatch(&mut self, action: Action) {
        for handler in &self.bindings.handlers {
            if handler(&action, &self.state, &self.ui) {
                break;
            }
        }
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pending_clear {
            self.pending_clear = false;
            self.assistant_input
                .update(cx, |input, cx| input.clear(window, cx));
        }
        self.load_fonts(cx);
        self.screen = Screen::new(window.viewport_size());
        window.set_rem_size(px(16. * self.screen.scale()));
        if self.pane_of != self.tab {
            self.pane_of = self.tab;
            // While it works, what matters is how it goes.
            self.pane = usize::from(self.tab == Tab::Studio && self.state.studio.running);
        }
        if self.entered != Some(self.tab) && !self.state.onboarding {
            self.entered = Some(self.tab);
            // The chat is for writing: no click needed first.
            if self.tab == Tab::Assistant {
                let field = self.assistant_input.focus_handle(cx);
                window.focus(&field, cx);
            }
        }
        if self.state.onboarding {
            return div()
                .size_full()
                .relative()
                .child(self.render_onboarding(cx))
                .children(self.render_toasts(cx))
                .into_any_element();
        }
        let body = match self.tab {
            Tab::Assistant => self.render_assistant(cx).into_any_element(),
            Tab::Studio => self.render_studio(window, cx).into_any_element(),
            Tab::Edit => self.render_editor(window, cx),
            Tab::Kick => self.render_kick(cx),
            Tab::History => self.render_history(cx),
            Tab::Social => self.render_social(cx),
            Tab::Skills => self.render_skills(cx),
            Tab::Providers => self.render_ai(cx).into_any_element(),
            Tab::Setup => self.render_setup(cx).into_any_element(),
        };
        // Only files from outside are ever dragged over the window.
        let dropping = cx.has_active_drag().then(|| self.drop_hint());
        div()
            .size_full()
            .relative()
            .flex()
            .bg(rgb(theme::SIDEBAR))
            .text_color(rgb(theme::TEXT))
            .child(self.render_sidebar(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .my(px(EDGE))
                    .mr(px(EDGE))
                    .flex()
                    .flex_col()
                    .rounded(px(CORNER))
                    .border_1()
                    .border_color(rgb(theme::BORDER))
                    .bg(rgb(theme::BACKGROUND))
                    .child(self.render_header(cx))
                    .child(div().flex_1().min_h_0().child(body)),
            )
            .children(self.render_toasts(cx))
            .children(dropping)
            // Videos or folders dropped anywhere become clips, except on the video editor
            // and on the networks page.
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                let paths = paths.paths().to_vec();
                if this.tab == Tab::Edit {
                    this.dispatch(Action::EditorImport(paths));
                } else if this.tab == Tab::Social {
                    if let Some(path) = paths.into_iter().next() {
                        this.dispatch(Action::PublishVideo(path));
                    }
                } else {
                    this.tab = Tab::Studio;
                    this.dispatch(Action::AddVideos(paths));
                }
                cx.notify();
            }))
            .into_any_element()
    }
}

/// Opens the window and runs the app. `bind` registers the logic's handlers and can
/// start background work (hardware detection) with the given [`Ui`].
pub fn run(initial: AppState, bind: impl FnOnce(&mut Bindings, &Ui) + 'static) {
    application()
        .with_assets(Icons)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            crate::parts::input::bind_keys(cx);
            cx.bind_keys(page_keys());
            cx.bind_keys(app_keys());
            let (tx, mut rx) = unbounded::<Update>();
            let ui = Ui { tx };
            let mut bindings = Bindings::default();
            bind(&mut bindings, &ui);
            let bindings = Rc::new(bindings);

            let options = WindowOptions {
                window_bounds: Some(window_bounds(initial.window, cx)),
                window_min_size: Some(size(px(MIN_WINDOW.0), px(MIN_WINDOW.1))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Nexora IA — Editor de clips con IA local".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            cx.open_window(options, move |window, cx| {
                // The window is busy while it handles a key: the focus moves right after.
                let handle = window.window_handle();
                App::on_action(cx, move |_: &NextControl, cx| {
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, window, cx| window.focus_next(cx));
                    })
                });
                App::on_action(cx, move |_: &PreviousControl, cx| {
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, window, cx| window.focus_prev(cx));
                    })
                });
                let view = cx.new(move |cx: &mut Context<MainWindow>| {
                    let view = cx.weak_entity();
                    App::on_action(cx, move |GoTo(i): &GoTo, cx| {
                        let _ = view.update(cx, |this, cx| {
                            if !this.state.onboarding {
                                this.go_to(Tab::ALL[*i], cx);
                            }
                        });
                    });
                    let view = cx.weak_entity();
                    App::on_action(cx, move |_: &OpenVideos, cx| {
                        let _ = view.update(cx, |this, cx| {
                            if !this.state.onboarding {
                                this.open_videos(cx);
                            }
                        });
                    });
                    let view = cx.weak_entity();
                    App::on_action(cx, move |_: &Generate, cx| {
                        let _ = view.update(cx, |this, cx| {
                            if !this.state.onboarding && this.tab == Tab::Studio {
                                this.generate(cx);
                            }
                        });
                    });
                    let view = cx.weak_entity();
                    App::on_action(cx, {
                        let view = view.clone();
                        move |_: &Undo, cx| {
                            let _ = view.update(cx, |this, cx| this.step_edit(true, cx));
                        }
                    });
                    App::on_action(cx, {
                        let view = view.clone();
                        move |_: &Redo, cx| {
                            let _ = view.update(cx, |this, cx| this.step_edit(false, cx));
                        }
                    });
                    App::on_action(cx, move |_: &CloseNotice, cx| {
                        let _ = view.update(cx, |this, cx| this.close_last_toast(cx));
                    });
                    // Apply updates from worker threads, in batches, on the UI thread.
                    cx.spawn(async move |this, cx| {
                        while let Some(first) = rx.next().await {
                            let mut batch = vec![first];
                            while let Ok(more) = rx.try_recv() {
                                batch.push(more);
                            }
                            let applied = this.update(cx, |view, cx| {
                                // Who went up to read is left there.
                                let log = &view.log_scroll;
                                let at_the_end = log.max_offset().y + log.offset().y <= px(24.);
                                let chat = (
                                    view.state.assistant.messages.len(),
                                    view.state.assistant.messages.last().map(|m| m.text.len()),
                                );
                                let had_providers = !view.state.providers.items.is_empty();
                                let was_running = view.state.studio.running;
                                for update in batch {
                                    update(&mut view.state);
                                }
                                if at_the_end {
                                    view.log_scroll.scroll_to_bottom();
                                }
                                let chat_now = (
                                    view.state.assistant.messages.len(),
                                    view.state.assistant.messages.last().map(|m| m.text.len()),
                                );
                                if chat_now != chat {
                                    view.chat_scroll.scroll_to_bottom();
                                }
                                if !had_providers {
                                    // The page opens on the AI in use.
                                    view.state.providers.selected = view.state.providers.active;
                                    view.editor_loaded_for = None;
                                }
                                if view.history_seen != view.state.history.changed {
                                    view.history_pictures(cx);
                                }
                                // The steps while working; the clips once it is done.
                                match (was_running, view.state.studio.running) {
                                    (false, true) => view.work_tab = WorkTab::Steps,
                                    (true, false) if !view.state.studio.results.is_empty() => {
                                        view.work_tab = WorkTab::Clips
                                    }
                                    _ => {}
                                }
                                cx.notify();
                            });
                            if applied.is_err() {
                                break;
                            }
                        }
                    })
                    .detach();
                    let assistant_input =
                        cx.new(|cx| TextInput::new("Escribe lo que quieres hacer", cx).bare());
                    let key_input =
                        cx.new(|cx| TextInput::new("Pega aquí tu token", cx).masked(true));
                    let model_input =
                        cx.new(|cx| TextInput::new("Busca un modelo o escribe su nombre", cx));
                    let url_input = cx.new(|cx| TextInput::new("http://127.0.0.1:8080/v1", cx));
                    let cue_input = cx.new(|cx| TextInput::new("Texto de esta línea", cx));
                    let title_input = cx.new(|cx| TextInput::new("Título del clip", cx));
                    let titled = cx.observe(&title_input, |this: &mut MainWindow, input, cx| {
                        let text = input.read(cx).text();
                        this.title_typed(text, cx);
                    });
                    let history_input =
                        cx.new(|cx| TextInput::new("Busca por título, video o lo que se dice", cx));
                    let history = cx.observe(&history_input, |this: &mut MainWindow, _, cx| {
                        this.history_typed(cx)
                    });
                    let font_input = cx.new(|cx| TextInput::new("Buscar tipografía", cx));
                    let font_typed =
                        cx.observe(&font_input, |_: &mut MainWindow, _, cx| cx.notify());
                    let skill_name = cx.new(|cx| TextInput::new("Nombre", cx));
                    let skill_description = cx.new(|cx| TextInput::new("En una frase", cx));
                    let skill_body =
                        cx.new(|cx| TextInput::new("Escribe aquí los pasos…", cx).multiline());
                    let skill_search =
                        cx.new(|cx| TextInput::new("Tema o usuario/repositorio", cx));
                    let searched = cx.subscribe(
                        &skill_search,
                        |this: &mut MainWindow, _, _: &Submitted, cx| this.search_skills(cx),
                    );
                    let post_title = cx.new(|cx| TextInput::new("Título del video", cx));
                    let post_text = cx.new(|cx| {
                        TextInput::new("Cuenta de qué va y agrega hashtags…", cx).multiline()
                    });
                    let social_id = cx.new(|cx| TextInput::new("Pégalo aquí", cx));
                    let social_secret = cx.new(|cx| TextInput::new("Pégalo aquí", cx).masked(true));
                    let social_token = cx.new(|cx| TextInput::new("Pégalo aquí", cx).masked(true));
                    let kick_link =
                        cx.new(|cx| TextInput::new("Enlace del directo o nombre del canal", cx));
                    let kick_from = cx.new(|cx| TextInput::new("0:00:00", cx));
                    let kick_to = cx.new(|cx| TextInput::new("Hasta el final", cx));
                    let kick_channel = cx.new(|cx| TextInput::new("Canal de Kick", cx));
                    let kick = [
                        cx.subscribe(&kick_link, |this: &mut MainWindow, _, _: &Submitted, cx| {
                            this.kick_search(cx)
                        }),
                        cx.subscribe(
                            &kick_channel,
                            |this: &mut MainWindow, _, _: &Submitted, cx| this.kick_follow(cx),
                        ),
                        // The size estimate follows the times typed.
                        cx.observe(&kick_from, |_, _, cx| cx.notify()),
                        cx.observe(&model_input, |_, _, cx| cx.notify()),
                        cx.observe(&kick_to, |_, _, cx| cx.notify()),
                    ];
                    // The save button follows what is typed.
                    let edits = [&skill_name, &skill_description, &skill_body]
                        .map(|input| cx.observe(input, |_, _, cx| cx.notify()));
                    let niche = initial.studio.niche.clone();
                    let niche_input = cx.new(|cx| {
                        let mut input =
                            TextInput::new("Ej.: Minecraft con mods, charla, terror…", cx);
                        input.set_text(niche, cx);
                        input
                    });
                    let niche = cx.observe(&niche_input, |this: &mut MainWindow, input, cx| {
                        let text = input.read(cx).text();
                        if this.state.studio.niche != text {
                            this.state.studio.niche = text.clone();
                            this.dispatch(Action::SetNiche(text));
                        }
                    });
                    let typed = cx.observe(&cue_input, |this: &mut MainWindow, input, cx| {
                        let text = input.read(cx).text();
                        this.cue_typed(text, cx);
                    });
                    let subscription = cx.subscribe(
                        &assistant_input,
                        |this: &mut MainWindow, _, event: &Submitted, cx| {
                            let text = event.0.trim().to_string();
                            if text.is_empty() || this.state.assistant.thinking {
                                return;
                            }
                            this.pending_clear = true;
                            this.dispatch(Action::AssistantSend(text));
                            cx.notify();
                        },
                    );
                    MainWindow {
                        state: initial,
                        tab: Tab::from_env(),
                        log_scroll: ScrollHandle::new(),
                        chat_scroll: ScrollHandle::new(),
                        assistant_input,
                        key_input,
                        model_input,
                        screen: Screen {
                            width: 1280.,
                            height: 820.,
                        },
                        pane: 0,
                        pane_of: Tab::from_env(),
                        models_open: false,
                        url_input,
                        editor_loaded_for: None,
                        pending_clear: false,
                        cue_selected: None,
                        cue_input,
                        review_shown: None,
                        review_picture: None,
                        title_input,
                        history_input,
                        history_count: crate::state::HISTORY_PAGE,
                        history_seen: 0,
                        font_names: Vec::new(),
                        fonts_open: false,
                        look_open: false,
                        font_input,
                        preview: None,
                        preview_area: (0, 0),
                        skills_page: 0,
                        skill_loaded: None,
                        skill_delete: false,
                        skill_proposed: false,
                        skill_raw: false,
                        skill_name,
                        skill_description,
                        skill_body,
                        skill_search,
                        niche_input,
                        social_page: 0,
                        ai_page: usize::from(std::env::var("NEXORA_TAB").is_ok_and(|t| t == "uso")),
                        usage_view: 0,
                        post_loaded: 0,
                        account_loaded: None,
                        post_title,
                        post_text,
                        social_id,
                        social_secret,
                        social_token,
                        kick_loaded: 0,
                        kick_link,
                        kick_from,
                        kick_to,
                        kick_channel,
                        work_tab: WorkTab::Steps,
                        onboarding_step: 0,
                        confirming: None,
                        camera_corner: None,
                        entered: None,
                        toasts_held: false,
                        toasts_timed: 0,
                        bindings,
                        ui,
                        _subscriptions: [
                            subscription,
                            typed,
                            searched,
                            niche,
                            font_typed,
                            titled,
                            history,
                        ]
                        .into_iter()
                        .chain(edits)
                        .chain(kick)
                        .collect(),
                    }
                });
                let closing = view.clone();
                window.on_window_should_close(cx, move |window, cx| {
                    let bounds = window.window_bounds();
                    let area = bounds.get_bounds().size;
                    let size = WindowSize {
                        width: area.width.into(),
                        height: area.height.into(),
                        maximized: matches!(bounds, WindowBounds::Maximized(_)),
                    };
                    closing.update(cx, |this, _| this.dispatch(Action::WindowClosed(size)));
                    true
                });
                view
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

#[test]
fn every_page_has_a_shortcut() {
    assert_eq!(app_keys().len(), 8);
    // A key that gpui cannot read stops the app as it starts.
    assert_eq!(page_keys().len(), Tab::ALL.len());
}
