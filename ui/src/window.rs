//! The main window, the action dispatch and the thread-safe update channel.

use std::rc::Rc;
use std::sync::Arc;

use futures::StreamExt;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui::{
    App, AppContext, Bounds, Context, Entity, ExternalPaths, InteractiveElement, IntoElement,
    ParentElement, QuitMode, Render, RenderImage, ScrollHandle, Styled, Subscription, TaskExt,
    TitlebarOptions, UniformListScrollHandle, Window, WindowBounds, WindowOptions, div, px, rgb,
    size,
};
use gpui_platform::application;

use crate::input::{Submitted, TextInput};
use crate::state::{Action, AppState};
use crate::theme;
use crate::widgets::page_header;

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
    Edit,
    Kick,
    Social,
    Skills,
    Providers,
    Setup,
}

impl Tab {
    pub(crate) const ALL: [Tab; 8] = [
        Tab::Assistant,
        Tab::Studio,
        Tab::Kick,
        Tab::Edit,
        Tab::Social,
        Tab::Skills,
        Tab::Providers,
        Tab::Setup,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Tab::Assistant => "Asistente",
            Tab::Studio => "Crear clips",
            Tab::Edit => "Editar video",
            Tab::Kick => "Directos de Kick",
            Tab::Social => "Redes",
            Tab::Skills => "Skills",
            Tab::Providers => "IA",
            Tab::Setup => "Equipo y modelos",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Tab::Assistant => "Asistente",
            Tab::Studio => "Crear clips",
            Tab::Edit => "Editar video",
            Tab::Kick => "Directos de Kick",
            Tab::Social => "Redes sociales",
            Tab::Skills => "Skills",
            Tab::Providers => "Inteligencia artificial",
            Tab::Setup => "Equipo y modelos",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Tab::Assistant => "Dile lo que quieres con tus palabras y lo hace por ti.",
            Tab::Studio => "Agrega tus videos, elige el formato y genera los clips.",
            Tab::Edit => "Mira el resultado mientras recortas y agregas textos, música o tu logo.",
            Tab::Kick => "Trae un directo por su enlace, o sigue a un streamer y recibe sus clips.",
            Tab::Social => "Vincula tus cuentas y publica tus videos sin salir de Nexora.",
            Tab::Skills => "Guías que cualquier IA sigue para elegir y titular tus clips.",
            Tab::Providers => "Elige qué IA usar: local y gratis, o en la nube con tu token.",
            Tab::Setup => "Lo que detectamos en tu equipo y lo que falta instalar.",
        }
    }

    /// `NEXORA_TAB=clips|kick|editar|redes|skills|ia|equipo` opens another tab first (handy for screenshots).
    fn from_env() -> Self {
        match std::env::var("NEXORA_TAB")
            .unwrap_or_default()
            .to_lowercase()
            .as_str()
        {
            "clips" | "editor" => Tab::Studio,
            "editar" => Tab::Edit,
            "kick" => Tab::Kick,
            "redes" => Tab::Social,
            "skills" => Tab::Skills,
            "ia" => Tab::Providers,
            "equipo" => Tab::Setup,
            _ => Tab::Assistant,
        }
    }
}

pub struct MainWindow {
    pub(crate) state: AppState,
    pub(crate) tab: Tab,
    pub(crate) log_scroll: UniformListScrollHandle,
    pub(crate) chat_scroll: ScrollHandle,
    pub(crate) assistant_input: Entity<TextInput>,
    pub(crate) key_input: Entity<TextInput>,
    pub(crate) model_input: Entity<TextInput>,
    pub(crate) url_input: Entity<TextInput>,
    /// Provider whose values are in the editor fields.
    pub(crate) editor_loaded_for: Option<usize>,
    /// The chat field is cleared on the next render (Enter has no window handle).
    pub(crate) pending_clear: bool,
    /// Subtitle line being corrected: `cues_version` and index.
    pub(crate) cue_selected: Option<(u64, usize)>,
    pub(crate) cue_input: Entity<TextInput>,
    /// Frame on screen in the video editor.
    pub(crate) preview: Option<Arc<RenderImage>>,
    pub(crate) skills_page: usize,
    /// Id of the skill whose text is in the fields.
    pub(crate) skill_loaded: Option<String>,
    /// The delete button was pressed once.
    pub(crate) skill_delete: bool,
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
    /// Show the activity log instead of the finished clips.
    pub(crate) show_log: bool,
    /// Current page of the first-run guide.
    pub(crate) onboarding_step: usize,
    bindings: Rc<Bindings>,
    ui: Ui,
    _subscriptions: Vec<Subscription>,
}

impl MainWindow {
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
        if self.state.onboarding {
            return self.render_onboarding(cx).into_any_element();
        }
        let body = match self.tab {
            Tab::Assistant => self.render_assistant(cx).into_any_element(),
            Tab::Studio => self.render_studio(cx).into_any_element(),
            Tab::Edit => self.render_editor(window, cx),
            Tab::Kick => self.render_kick(cx),
            Tab::Social => self.render_social(cx),
            Tab::Skills => self.render_skills(cx),
            Tab::Providers => self.render_providers(cx).into_any_element(),
            Tab::Setup => self.render_setup(cx).into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .bg(rgb(theme::BACKGROUND))
            .text_color(rgb(theme::TEXT))
            .child(self.render_sidebar(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .px_6()
                    .pt_5()
                    .pb_4()
                    .child(page_header(self.tab.title(), self.tab.subtitle()))
                    .child(div().flex_1().min_h_0().child(body)),
            )
            // Videos or folders dropped anywhere become clips, except on the video editor
            // and on the networks page.
            .drag_over::<ExternalPaths>(|style, _, _, _| style.bg(rgb(theme::ACCENT_SOFT)))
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
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            crate::input::bind_keys(cx);
            let (tx, mut rx) = unbounded::<Update>();
            let ui = Ui { tx };
            let mut bindings = Bindings::default();
            bind(&mut bindings, &ui);
            let bindings = Rc::new(bindings);

            let bounds = Bounds::centered(None, size(px(1120.0), px(760.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Nexora IA — Editor de clips con IA local".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            cx.open_window(options, move |_, cx| {
                cx.new(move |cx: &mut Context<MainWindow>| {
                    // Apply updates from worker threads, in batches, on the UI thread.
                    cx.spawn(async move |this, cx| {
                        while let Some(first) = rx.next().await {
                            let mut batch = vec![first];
                            while let Ok(more) = rx.try_recv() {
                                batch.push(more);
                            }
                            let applied = this.update(cx, |view, cx| {
                                let lines = view.state.studio.log.len();
                                let chat = (
                                    view.state.assistant.messages.len(),
                                    view.state.assistant.messages.last().map(|m| m.text.len()),
                                );
                                let had_providers = !view.state.providers.items.is_empty();
                                let was_running = view.state.studio.running;
                                for update in batch {
                                    update(&mut view.state);
                                }
                                if view.state.studio.log.len() != lines || view.state.studio.running
                                {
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
                                    view.editor_loaded_for = None;
                                }
                                // Activity while working; the clips once it is done.
                                match (was_running, view.state.studio.running) {
                                    (false, true) => view.show_log = true,
                                    (true, false) => {
                                        view.show_log = view.state.studio.results.is_empty()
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
                    let assistant_input = cx.new(|cx| {
                        TextInput::new("Escribe lo que quieres hacer y pulsa Enter…", cx)
                    });
                    let key_input =
                        cx.new(|cx| TextInput::new("Pega aquí tu token", cx).masked(true));
                    let model_input = cx.new(|cx| TextInput::new("Modelo", cx));
                    let url_input = cx.new(|cx| TextInput::new("http://127.0.0.1:8080/v1", cx));
                    let cue_input = cx.new(|cx| TextInput::new("Texto de esta línea", cx));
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
                        log_scroll: UniformListScrollHandle::new(),
                        chat_scroll: ScrollHandle::new(),
                        assistant_input,
                        key_input,
                        model_input,
                        url_input,
                        editor_loaded_for: None,
                        pending_clear: false,
                        cue_selected: None,
                        cue_input,
                        preview: None,
                        skills_page: 0,
                        skill_loaded: None,
                        skill_delete: false,
                        skill_name,
                        skill_description,
                        skill_body,
                        skill_search,
                        niche_input,
                        social_page: 0,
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
                        show_log: true,
                        onboarding_step: 0,
                        bindings,
                        ui,
                        _subscriptions: [subscription, typed, searched, niche]
                            .into_iter()
                            .chain(edits)
                            .chain(kick)
                            .collect(),
                    }
                })
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
