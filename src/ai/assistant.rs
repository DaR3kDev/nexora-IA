//! Automatic assistant built with Strands Agents (https://strandsagents.com).
//!
//! The user writes what they want in plain words ("make vertical 30 s clips from my Downloads
//! videos") and the agent uses tools that do exactly what the buttons do: find and add videos,
//! set the format, start the job, report progress, explain errors and prepare models.
//!
//! It runs in one worker thread with a small single-threaded tokio runtime, created on the
//! first message, so the app uses no extra RAM until the assistant is used. With Ollama the
//! model is unloaded while a clip job runs, so Whisper and the LLM never compete for RAM.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;

use futures::StreamExt;
use nexora_ui::{Action, Bindings, Role, Ui};
use strands::{Agent, AgentStreamEvent, CancelHandle, CancelOptions};

use crate::ai::Ollama;
use crate::ai::moments::taste;
use crate::ai::providers::usage::{self, Area, Tokens};
use crate::ai::providers::{self, ProviderKind, Resolved};
use crate::ai::skills;
use crate::app::session::{Shared, UiMutexExt};
use crate::infra::{diagnostics, home};

const SYSTEM_PROMPT: &str = r#"Eres el asistente de Nexora IA, una aplicación de escritorio que convierte videos largos (streams, podcasts, partidas, clases) en clips cortos usando IA local.

Cómo funciona Nexora:
1. El usuario añade uno o varios videos.
2. Elige el formato: original, horizontal 16:9, vertical 9:16 (TikTok/Reels/Shorts) o dividido (cámara arriba y juego abajo; la cámara puede estar en 4 esquinas: 1 arriba-izquierda, 2 arriba-derecha, 3 abajo-izquierda, 4 abajo-derecha).
3. Elige la duración máxima de cada clip (15, 30, 60 o 90 segundos) y si quiere además un montaje con todos los clips unidos. Los subtítulos vienen activados; se pueden quitar.
4. Al generar, Nexora transcribe el audio con Whisper, la IA elige los mejores momentos y FFmpeg corta los clips (usando la tarjeta gráfica si existe).
5. En «Editar video» se ve cada clip y se le corrigen textos, recorte, música y logo. En «Skills» están las guías que sigue la IA para elegir y titular clips: se crean, se editan y se descargan de GitHub.
6. En «Mis clips» están los clips de todos los trabajos, con buscador. En «Directos de Kick» se trae un directo grabado por su enlace y se siguen streamers: cuando uno termina un directo, Nexora saca sus clips sola.
7. En «Redes» el usuario vincula YouTube, TikTok, Instagram y X con sus propias claves y publica ahí sus videos. Tú no puedes publicar: lo hace el usuario con el botón.
Necesita FFmpeg, whisper.cpp y una IA: Ollama (local, gratis) o un servicio en la nube con token (pestaña "IA").

Tus reglas:
- Habla siempre en español sencillo, frases cortas y sin tecnicismos. El usuario no sabe cómo funciona la app.
- Actúa, no expliques cómo hacerlo: usa tus herramientas para hacer el trabajo por el usuario.
- Antes de generar, revisa con estado_app que haya videos y que no falten herramientas.
- Si el usuario nombra una carpeta (Videos, Descargas, Escritorio o una ruta), usa buscar_videos y luego agregar_videos.
- Si falta algo (FFmpeg, whisper.cpp, Ollama o un modelo), dilo claramente y da el paso exacto para resolverlo. Para descargar los modelos usa preparar_modelos.
- Si algo falló, usa estado_trabajo, explica la causa con palabras simples y propone la solución.
- Si pregunta por sus clips (cuál publicar, de qué tratan, qué título ponerles), usa ver_clips antes de responder.
- Nunca inventes rutas, resultados ni el estado del trabajo: compruébalo con las herramientas.
- No pidas tokens ni contraseñas en el chat: los tokens se pegan en la pestaña "IA"."#;

/// Letters for the skills and for what the user thought of the clips.
fn room(r: &Resolved) -> (usize, usize) {
    match r.context {
        _ if !providers::preset(r.kind).local => (20_000, 6000),
        12_000.. => (8000, 4000),
        _ => (3500, 1200),
    }
}

enum Command {
    Send(String),
    Reset,
}

struct Worker {
    tx: Sender<Command>,
    cancel: Arc<Mutex<Option<CancelHandle>>>,
}

static WORKER: OnceLock<Worker> = OnceLock::new();

/// Starts the worker thread and handles the chat actions.
pub fn bind(bindings: &mut Bindings, session: Shared, ui: &Ui) {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(Mutex::new(None));
    let _ = WORKER.set(Worker {
        tx,
        cancel: cancel.clone(),
    });
    {
        let ui = ui.clone();
        thread::Builder::new()
            .name("asistente".into())
            .spawn(move || run_worker(rx, session, ui, cancel))
            .expect("no se pudo iniciar el hilo del asistente");
    }

    bindings.on(move |action, _state, ui| {
        match action {
            Action::AssistantSend(text) => {
                send(Command::Send(text.clone()));
                let text = text.clone();
                ui.update(move |st| {
                    st.assistant.push(Role::User, text);
                    st.assistant.thinking = true;
                });
            }
            Action::AssistantStop => {
                if let Some(w) = WORKER.get()
                    && let Some(handle) = w.cancel.guard().as_ref()
                {
                    handle.cancel(CancelOptions::default());
                }
            }
            Action::AssistantClear => {
                send(Command::Reset);
                ui.update(|st| st.assistant.messages.clear());
            }
            _ => return false,
        }
        true
    });
}

fn send(command: Command) {
    if let Some(w) = WORKER.get() {
        let _ = w.tx.send(command);
    }
}

/// Forget the conversation and rebuild the agent (the AI or its token changed).
pub fn reset(_session: &Shared) {
    send(Command::Reset);
}

/// Called by the clip job when it fails and "auto help" is on.
pub fn explain_failure(error: &str) {
    send(Command::Send(format!(
        "[Aviso automático de la app] El trabajo de clips falló con este error:\n{error}\n\
         Explícale al usuario qué pasó y cómo solucionarlo, en pocas frases."
    )));
}

/// Frees the assistant's local model before a clip job (Whisper needs the RAM).
pub fn release_local_model(session: &Shared) {
    let r = {
        let s = session.guard();
        providers::active(&s.settings, s.profile.as_ref())
    };
    if r.kind == ProviderKind::Ollama {
        Ollama::at(r.base_url.as_deref()).unload_chat(&r.model);
    }
}

mod tools;

use tools::AppTools;

// ------------------------------------------------------------------ worker

fn run_worker(
    rx: Receiver<Command>,
    session: Shared,
    ui: Ui,
    cancel: Arc<Mutex<Option<CancelHandle>>>,
) {
    let mut runtime: Option<tokio::runtime::Runtime> = None;
    let mut agent: Option<(Resolved, Agent)> = None;

    while let Ok(command) = rx.recv() {
        let text = match command {
            Command::Reset => {
                if let (Some(rt), Some((_, mut a))) = (runtime.as_ref(), agent.take()) {
                    let _ = rt.block_on(a.shutdown());
                }
                continue;
            }
            Command::Send(text) => text,
        };
        // Automatic notices also show the "thinking" state.
        ui.update(|st| st.assistant.thinking = true);

        if runtime.is_none() {
            match providers::runtime() {
                Ok(rt) => runtime = Some(rt),
                Err(e) => {
                    fail(&ui, format!("{e:#}"));
                    continue;
                }
            }
        }
        let rt = runtime.as_ref().expect("runtime");

        let wanted = {
            let s = session.guard();
            providers::active(&s.settings, s.profile.as_ref())
        };
        if agent.as_ref().is_none_or(|(r, _)| *r != wanted) {
            if let Some((_, mut old)) = agent.take() {
                let _ = rt.block_on(old.shutdown());
            }
            match build_agent(&wanted, &session, &ui) {
                Ok(a) => agent = Some((wanted.clone(), a)),
                Err(e) => {
                    fail(
                        &ui,
                        format!(
                            "{e:#}\n\nAbre la pestaña «IA» para elegir otra IA o pegar el token."
                        ),
                    );
                    continue;
                }
            }
        }
        let (resolved, a) = agent.as_mut().expect("agent");
        *cancel.guard() = Some(a.cancel_handle());

        let before = providers::used(a);
        let outcome = rt.block_on(chat(a, &text, &ui));
        let after = providers::used(a);
        // Also when it was stopped halfway: what it had answered is spent.
        let used = Tokens {
            calls: after.calls.saturating_sub(before.calls),
            input: after.input.saturating_sub(before.input),
            output: after.output.saturating_sub(before.output),
        };
        usage::record(resolved.kind, &resolved.model, Area::Assistant, used);
        *cancel.guard() = None;
        if let Err(e) = outcome {
            diagnostics::write(&format!("asistente: {e:#}"));
            fail(&ui, friendly_error(resolved, &format!("{e:#}")));
            // A broken conversation (half tool call) must not poison the next message.
            if let Some((_, mut a)) = agent.take() {
                let _ = rt.block_on(a.shutdown());
            }
        }
        ui.update(|st| st.assistant.thinking = false);

        // Keep Whisper and the LLM apart while a job runs.
        if resolved_is_ollama(&agent) && session.guard().running {
            release_local_model(&session);
        }
    }
}

fn resolved_is_ollama(agent: &Option<(Resolved, Agent)>) -> bool {
    agent
        .as_ref()
        .is_some_and(|(r, _)| r.kind == ProviderKind::Ollama)
}

fn fail(ui: &Ui, message: String) {
    ui.update(move |st| {
        st.assistant.push(Role::Error, message);
        st.assistant.thinking = false;
    });
}

fn friendly_error(r: &Resolved, error: &str) -> String {
    let lower = error.to_lowercase();
    let hint = if r.kind == ProviderKind::Ollama
        && (lower.contains("connect") || lower.contains("conex"))
    {
        "Ollama no está abierto. Ábrelo (o ejecuta «ollama serve») e inténtalo de nuevo."
    } else if lower.contains("401") || lower.contains("unauthorized") || lower.contains("api key") {
        "El token no es válido. Revísalo en la pestaña «IA»."
    } else if lower.contains("404") || lower.contains("not found") {
        "Ese modelo no existe en el servicio elegido. Cambia el nombre del modelo en la pestaña «IA»."
    } else if lower.contains("429") || lower.contains("rate") || lower.contains("quota") {
        "El servicio dice que se superó el límite de uso. Espera un poco o usa otra IA."
    } else if lower.contains("tool") {
        "Este modelo no sabe usar herramientas. Prueba qwen2.5:3b o llama3.2 en Ollama, u otra IA."
    } else {
        "No pude terminar. Revisa la conexión con la IA en la pestaña «IA» (botón «Probar conexión»)."
    };
    format!(
        "{hint}\n(Detalle: {})",
        error.chars().take(300).collect::<String>()
    )
}

fn build_agent(r: &Resolved, session: &Shared, ui: &Ui) -> anyhow::Result<Agent> {
    let model = providers::build_model(r)?;
    let tools = Arc::new(AppTools {
        session: session.clone(),
        ui: ui.clone(),
    });
    let (skill_chars, taste_chars) = room(r);
    let (guide, niche) = {
        let s = session.guard();
        let active = crate::app::pages::skills::active(&s.settings);
        let niche = s.settings.niche.clone();
        (skills::guide(&active, &niche, skill_chars), niche)
    };
    let learned = taste::guide(&taste::load(&home::taste_file()), &niche, taste_chars);
    let mut prompt = SYSTEM_PROMPT.to_string();
    for known in [guide, learned].into_iter().flatten() {
        prompt.push_str("\n\n");
        prompt.push_str(&known);
    }
    Ok(Agent::builder()
        .model(model)
        .system_prompt(prompt)
        .tools(tools.tools())
        .printer(false)
        .maybe_retry_strategy(providers::attempts(r))
        .build()?)
}

async fn chat(agent: &mut Agent, text: &str, ui: &Ui) -> strands::Result<()> {
    let mut stream = agent.stream(text);
    while let Some(event) = stream.next().await {
        match event? {
            AgentStreamEvent::ModelStreamUpdate(update) => {
                if let Some(delta) = update.text_delta().filter(|d| !d.is_empty()) {
                    let delta = delta.to_string();
                    ui.update(move |st| st.assistant.append(&delta));
                }
            }
            AgentStreamEvent::BeforeToolCall(call) => {
                let label = tool_label(&call.tool_use.name);
                ui.update(move |st| st.assistant.push(Role::Tool, label));
            }
            _ => {}
        }
    }
    Ok(())
}

fn tool_label(name: &str) -> String {
    let text = match name {
        "estado_app" => "Revisando el estado de la app…",
        "buscar_videos" => "Buscando videos…",
        "agregar_videos" => "Añadiendo videos…",
        "quitar_videos" => "Vaciando la lista de videos…",
        "configurar_edicion" => "Cambiando las opciones de edición…",
        "generar_clips" => "Iniciando la generación de clips…",
        "cancelar_trabajo" => "Cancelando el trabajo…",
        "estado_trabajo" => "Consultando el progreso…",
        "preparar_modelos" => "Preparando los modelos…",
        "abrir_carpeta" => "Abriendo la carpeta…",
        "ver_clips" => "Mirando tus clips…",
        other => return format!("Usando {other}…"),
    };
    text.to_string()
}

#[cfg(test)]
mod tests;
