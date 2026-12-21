//! "Equipo y modelos": hardware detection, tool checks, one-click install and models.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use nexora_ui::{Action, Bindings, ToolItem, Ui};

use crate::ai::Ollama;
use crate::ai::{models, whisper};
use crate::app::session::{Shared, UiMutexExt};
use crate::infra::{diagnostics, home, process};
use crate::system::hardware;
use crate::system::installer::{self, Outcome, Tool};
use crate::system::profile::Profile;
use crate::video::media::encoder;

pub fn bind(bindings: &mut Bindings, session: Shared, ui: &Ui) {
    detect(session.clone(), ui.clone());
    bindings.on(move |action, state, ui| match action {
        Action::Detect => {
            detect(session.clone(), ui.clone());
            true
        }
        Action::Prepare => {
            prepare(session.clone(), ui.clone());
            true
        }
        Action::InstallAll => {
            install(session.clone(), ui.clone(), None);
            true
        }
        Action::FixTool(index) => {
            if let Some(item) = state.setup.tools.get(*index) {
                match tool_for_row(&item.name) {
                    Some(tool) => install(session.clone(), ui.clone(), Some(tool)),
                    None => prepare(session.clone(), ui.clone()),
                }
            }
            true
        }
        Action::OpenModels => {
            let dir = home::models_dir();
            let _ = std::fs::create_dir_all(&dir);
            let _ = open::that_detached(dir);
            true
        }
        Action::OpenLogs => {
            let _ = open::that_detached(home::logs_dir());
            true
        }
        _ => false,
    });
}

/// The installer tool behind a row of the list (`None` = a model).
fn tool_for_row(name: &str) -> Option<Tool> {
    match name {
        "FFmpeg" | "FFprobe" => Some(Tool::Ffmpeg),
        "whisper.cpp" => Some(Tool::Whisper),
        "Ollama" => Some(Tool::Ollama),
        _ => None,
    }
}

/// Tools and models status for the setup page (and for `--hardware`).
pub fn tool_status(
    profile: &Profile,
    settings: &home::Settings,
    encoder: Option<&encoder::EncoderConfig>,
) -> Vec<ToolItem> {
    let tool = |tool: Tool, name: &str, found: Option<std::path::PathBuf>, missing: &str| {
        let ok = found.is_some();
        ToolItem {
            name: name.into(),
            ok,
            detail: found
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| missing.into()),
            fix: (!ok).then(|| tool.fix_label().to_string()),
        }
    };
    let mut items = vec![
        tool(
            Tool::Ffmpeg,
            "FFmpeg",
            process::find("ffmpeg"),
            "Corta y une los videos. No está instalado.",
        ),
        tool(
            Tool::Ffmpeg,
            "FFprobe",
            process::find("ffprobe"),
            "Viene incluido con FFmpeg.",
        ),
        tool(
            Tool::Whisper,
            "whisper.cpp",
            whisper::locate(),
            "Convierte la voz de tus videos en texto. No está instalado.",
        ),
    ];
    if let Some(enc) = encoder.filter(|_| process::find("ffmpeg").is_some()) {
        items.push(ToolItem {
            name: "Codificador de video".into(),
            ok: true,
            detail: format!(
                "{}{}",
                enc.encoder.ffmpeg_name(),
                if enc.encoder.is_hardware() {
                    " (aceleración por hardware)"
                } else {
                    " (CPU)"
                }
            ),
            fix: None,
        });
    }

    let whisper_name = settings
        .whisper_model
        .clone()
        .unwrap_or_else(|| profile.whisper_model.clone());
    let installed = models::whisper_installed(&whisper_name);
    items.push(ToolItem {
        name: format!("Modelo de voz {whisper_name}"),
        ok: installed,
        detail: if installed {
            models::whisper_path(&whisper_name).display().to_string()
        } else {
            "Sin descargar. Se descarga una sola vez.".into()
        },
        fix: (!installed).then(|| "Descargar".into()),
    });

    let ollama = Ollama::new();
    let running = ollama.is_running();
    let ollama_installed = process::find("ollama").is_some();
    items.push(ToolItem {
        name: "Ollama".into(),
        ok: running,
        detail: if running {
            "En ejecución".into()
        } else if ollama_installed {
            "Instalado pero detenido.".into()
        } else {
            "La IA local, gratis y privada. No está instalado.".into()
        },
        fix: (!running).then(|| Tool::Ollama.fix_label().to_string()),
    });
    let llm = settings
        .ollama_model
        .clone()
        .unwrap_or_else(|| profile.ollama_model.clone());
    let has = running && ollama.has_model(&llm);
    items.push(ToolItem {
        name: format!("Modelo de IA {llm}"),
        ok: has,
        detail: if has {
            "Instalado".into()
        } else if running {
            "Sin descargar. Se descarga una sola vez.".into()
        } else {
            "Se descarga cuando Ollama esté en marcha.".into()
        },
        fix: (!has && running).then(|| "Descargar".into()),
    });
    items
}

pub fn detect(session: Shared, ui: Ui) {
    {
        let mut s = session.guard();
        if s.busy_setup {
            return;
        }
        s.busy_setup = true;
    }
    ui.update(|state| {
        state.setup.busy = true;
        state.setup.progress = 0.3;
        state.setup.status = "Revisando tu equipo y las herramientas…".into();
    });
    thread::spawn(move || {
        let hw = hardware::detect();
        let profile = Profile::for_hardware(&hw);
        let software_only = session.guard().settings.software_encoder;
        let enc = encoder::choose(&profile, software_only);
        let settings = session.guard().settings.clone();
        let tools = tool_status(&profile, &settings, Some(&enc));
        diagnostics::write(&format!("hardware: {}", profile.summary()));
        diagnostics::write(&format!("codificador: {}", enc.encoder.ffmpeg_name()));

        let lines = hw.describe();
        let summary = profile.summary();
        let all_ok = tools.iter().all(|t| t.ok);
        {
            let mut s = session.guard();
            s.hardware = Some(hw);
            s.profile = Some(profile);
            s.encoder = Some(enc);
            s.busy_setup = false;
        }
        ui.update(move |state| {
            state.setup.hardware = lines;
            state.setup.profile = summary.clone();
            state.setup.tools = tools;
            state.setup.busy = false;
            state.setup.status = String::new();
            state.studio.hardware_summary = summary;
            state.studio.ready = true;
            if !state.studio.running {
                state.studio.status = if all_ok {
                    "Listo para empezar".into()
                } else {
                    "Faltan herramientas: revisa «Equipo y modelos»".into()
                };
            }
        });
        crate::ai::providers::refresh(&session, &ui);
    });
}

/// Marks the setup page busy; `None` if something else is already running there.
fn begin(
    session: &Shared,
    ui: &Ui,
) -> Option<(Profile, home::Settings, std::sync::Arc<AtomicBool>)> {
    let (profile, settings, cancel) = {
        let mut s = session.guard();
        let profile = s.profile.clone()?;
        if s.busy_setup {
            return None;
        }
        s.busy_setup = true;
        (profile, s.settings.clone(), s.cancel.clone())
    };
    cancel.store(false, Ordering::Relaxed);
    ui.update(|state| {
        state.setup.busy = true;
        state.setup.progress = 0.0;
    });
    Some((profile, settings, cancel))
}

/// Ends a busy period: shows `message` and checks everything again.
fn finish(session: Shared, ui: Ui, message: String) {
    session.guard().busy_setup = false;
    ui.update(move |state| {
        state.setup.busy = false;
        state.setup.progress = 1.0;
    });
    detect(session, ui.clone());
    // `detect` clears the status line; the result must stay visible.
    ui.update(move |state| state.setup.status = message);
}

/// Downloads the Whisper model and the Ollama model if they are missing.
fn prepare_models(
    profile: &Profile,
    settings: &home::Settings,
    status: &dyn Fn(String, f32),
    cancel: &AtomicBool,
) -> anyhow::Result<()> {
    let whisper = settings
        .whisper_model
        .clone()
        .unwrap_or_else(|| profile.whisper_model.clone());
    let llm = settings
        .ollama_model
        .clone()
        .unwrap_or_else(|| profile.ollama_model.clone());
    models::download_whisper(
        &whisper,
        &|mb, total| {
            let fraction = if total > 0 {
                mb as f32 / total as f32 * 0.5
            } else {
                0.25
            };
            status(
                format!("Descargando el modelo de voz {whisper}: {mb} / {total} MB"),
                fraction,
            );
        },
        Some(cancel),
    )?;
    let ollama = Ollama::new();
    if !ollama.is_running() {
        anyhow::bail!("Ollama no está en marcha: instálalo o inícialo y vuelve a intentarlo.");
    }
    if !ollama.has_model(&llm) {
        status(
            format!("Descargando el modelo de IA {llm} (puede tardar varios minutos)…"),
            0.5,
        );
        ollama.pull(
            &llm,
            &|mb, total| {
                status(
                    format!("Descargando el modelo de IA {llm}: {mb} / {total} MB"),
                    0.5 + mb as f32 / total.max(1) as f32 * 0.5,
                );
            },
            Some(cancel),
        )?;
    }
    Ok(())
}

pub fn prepare(session: Shared, ui: Ui) {
    let Some((profile, settings, cancel)) = begin(&session, &ui) else {
        return;
    };
    thread::spawn(move || {
        let status = |text: String, progress: f32| {
            ui.update(move |state| {
                state.setup.status = text;
                state.setup.progress = progress;
            })
        };
        let message = match prepare_models(&profile, &settings, &status, &cancel) {
            Ok(()) => "Modelos listos.".to_string(),
            Err(e) => {
                diagnostics::write(&format!("preparar modelos: {e:#}"));
                format!("No se pudo terminar: {e:#}")
            }
        };
        finish(session, ui, message);
    });
}

/// Installs one tool, or every missing tool and then the models (`only == None`).
pub fn install(session: Shared, ui: Ui, only: Option<Tool>) {
    let Some((profile, settings, cancel)) = begin(&session, &ui) else {
        return;
    };
    thread::spawn(move || {
        let status = |text: String, progress: f32| {
            ui.update(move |state| {
                state.setup.status = text;
                state.setup.progress = progress;
            })
        };
        let missing: Vec<Tool> = match only {
            Some(tool) => vec![tool],
            None => [
                (
                    Tool::Ffmpeg,
                    process::find("ffmpeg").is_some() && process::find("ffprobe").is_some(),
                ),
                (Tool::Whisper, whisper::locate().is_some()),
                (Tool::Ollama, Ollama::new().is_running()),
            ]
            .into_iter()
            .filter(|(_, ok)| !ok)
            .map(|(tool, _)| tool)
            .collect(),
        };

        let mut done = Vec::new();
        let mut pages = Vec::new();
        let mut failed = Vec::new();
        for (n, tool) in missing.iter().enumerate() {
            let fraction = n as f32 / (missing.len() as f32 + 1.0);
            status(format!("Instalando {}…", tool.name()), fraction);
            let log = |line: String| {
                diagnostics::write(&line);
                let line = line.trim().to_string();
                if !line.starts_with('$') {
                    status(format!("{}: {line}", tool.name()), fraction);
                }
            };
            match installer::install(*tool, &profile, &log, Some(&cancel)) {
                Ok(Outcome::Installed | Outcome::Started) => done.push(tool.name()),
                Ok(Outcome::OpenedPage(_)) => pages.push(tool.name()),
                Err(e) => {
                    diagnostics::write(&format!("instalar {}: {e:#}", tool.name()));
                    failed.push(format!("{} ({e:#})", tool.name()));
                }
            }
        }

        // Then the models, when installing everything.
        let mut models_error = None;
        if only.is_none() {
            let status_models = |text: String, p: f32| status(text, 0.75 + p * 0.25);
            if let Err(e) = prepare_models(&profile, &settings, &status_models, &cancel) {
                diagnostics::write(&format!("preparar modelos: {e:#}"));
                models_error = Some(format!("{e:#}"));
            }
        }

        let mut parts = Vec::new();
        if !done.is_empty() {
            parts.push(format!("Listo: {}.", done.join(", ")));
        }
        if !pages.is_empty() {
            parts.push(format!(
                "Abrí la página de descarga de {}: instálalo y pulsa «Volver a revisar».",
                pages.join(", ")
            ));
        }
        if !failed.is_empty() {
            parts.push(format!("No se pudo instalar: {}.", failed.join("; ")));
        }
        if let Some(e) = models_error {
            parts.push(format!("Modelos: {e}"));
        } else if only.is_none() {
            parts.push("Modelos listos.".into());
        }
        finish(session, ui, parts.join(" "));
    });
}
