//! "Equipo y modelos": hardware detection, tool checks, one-click install and models.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use nexora_ui::{Action, Bindings, Download, Stage, Toast, ToolItem, Ui};

use crate::ai::Ollama;
use crate::ai::whisper::{self, models};
use crate::app::installer::{self, Outcome, Tool};
use crate::app::notice;
use crate::app::session::{Shared, UiMutexExt};
use crate::app::settings::Settings;
use crate::infra::process::is_cancelled;
use crate::infra::{diagnostics, home, process};
use crate::system::hardware;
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
        Action::SetupCancel => {
            let s = session.guard();
            if s.busy_setup {
                s.cancel_setup.store(true, Ordering::Relaxed);
                ui.update(|st| {
                    let working = st.setup.steps.iter_mut();
                    for step in working.filter(|d| d.stage == Stage::Working) {
                        step.start("Cancelando…");
                    }
                });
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
    settings: &Settings,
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
        name: voice_row(&whisper_name),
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
        name: llm_row(&llm),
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
        state.setup.status = "Revisando tu equipo y las herramientas…".into();
    });
    thread::spawn(move || {
        let hw = hardware::detect();
        let profile = Profile::with(&hw, whisper::vulkan::usable());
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
        super::providers::refresh(&session, &ui);
    });
}

/// Marks the setup page busy; `None` if something else is already running there.
fn begin(session: &Shared, ui: &Ui) -> Option<(Profile, Settings, std::sync::Arc<AtomicBool>)> {
    let (profile, settings, cancel) = {
        let mut s = session.guard();
        let profile = s.profile.clone()?;
        if s.busy_setup {
            return None;
        }
        s.busy_setup = true;
        (profile, s.settings.clone(), s.cancel_setup.clone())
    };
    cancel.store(false, Ordering::Relaxed);
    ui.update(|state| {
        state.setup.busy = true;
        state.setup.status.clear();
    });
    Some((profile, settings, cancel))
}

/// Ends a busy period: says how it went and checks everything again.
fn finish(session: Shared, ui: Ui, toast: Toast) {
    session.guard().busy_setup = false;
    ui.update(move |state| {
        state.setup.busy = false;
        state.setup.steps.clear();
        state.toast(toast);
    });
    detect(session, ui);
}

/// Names of the Whisper model and the Ollama model to use.
fn model_names(profile: &Profile, settings: &Settings) -> (String, String) {
    let whisper = settings.whisper_model.as_ref();
    let llm = settings.ollama_model.as_ref();
    (
        whisper.unwrap_or(&profile.whisper_model).clone(),
        llm.unwrap_or(&profile.ollama_model).clone(),
    )
}

/// As named on the list of tools, which shows their state too.
fn voice_row(name: &str) -> String {
    format!("Modelo de voz {name}")
}

fn llm_row(name: &str) -> String {
    format!("Modelo de IA {name}")
}

/// The models that still have to be downloaded.
fn missing_models((whisper, llm): &(String, String)) -> Vec<Download> {
    let voice = (!models::whisper_installed(whisper)).then(|| voice_row(whisper));
    let llm = (!Ollama::new().has_model(llm)).then(|| llm_row(llm));
    voice
        .into_iter()
        .chain(llm)
        .map(Download::waiting)
        .collect()
}

/// Changes the step called `name` on the page.
fn step(ui: &Ui, name: &str, change: impl FnOnce(&mut Download) + Send + 'static) {
    let name = name.to_string();
    ui.update(move |st| {
        if let Some(d) = st.setup.steps.iter_mut().find(|d| d.name == name) {
            change(d);
        }
    });
}

/// Downloads the Whisper model and the Ollama model if they are missing.
fn prepare_models(names: &(String, String), ui: &Ui, cancel: &AtomicBool) -> anyhow::Result<()> {
    let (whisper, llm) = names;
    let row = voice_row(whisper);
    let begin = |d: &mut Download| d.start("Conectando…");
    step(ui, &row, begin);
    let progress = |mb, total| step(ui, &row, move |d| d.measure(mb, total));
    models::download_whisper(whisper, &progress, Some(cancel))?;
    step(ui, &row, Download::finish);

    let row = llm_row(llm);
    step(ui, &row, begin);
    let ollama = Ollama::new();
    if !ollama.is_running() {
        anyhow::bail!("Ollama no está en marcha: instálalo o inícialo y vuelve a intentarlo.");
    }
    if !ollama.has_model(llm) {
        let progress = |mb, total| step(ui, &row, move |d| d.measure(mb, total));
        ollama.pull(llm, &progress, Some(cancel))?;
    }
    step(ui, &row, Download::finish);
    Ok(())
}

fn cancelled() -> Toast {
    Toast::info("Descarga cancelada").text("Lo que ya se había instalado se queda")
}

pub fn prepare(session: Shared, ui: Ui) {
    let Some((profile, settings, cancel)) = begin(&session, &ui) else {
        return;
    };
    thread::spawn(move || {
        let names = model_names(&profile, &settings);
        let steps = missing_models(&names);
        ui.update(move |st| st.setup.steps = steps);
        let toast = match prepare_models(&names, &ui, &cancel) {
            Ok(()) => Toast::done("Modelos listos"),
            Err(e) if is_cancelled(&e) => cancelled(),
            Err(e) => {
                diagnostics::write(&format!("preparar modelos: {e:#}"));
                notice::failed("No se pudieron preparar los modelos", &e)
            }
        };
        finish(session, ui, toast);
    });
}

/// How an installation went. What is left for the user comes before what went well.
fn outcome(done: &[&str], pages: &[&str], failed: &[String]) -> Toast {
    let good = match done {
        [] => String::new(),
        done => format!("Ya quedó: {}. ", done.join(", ")),
    };
    if !pages.is_empty() {
        let also = match failed {
            [] => String::new(),
            failed => format!(" No se pudo: {}", failed.join("; ")),
        };
        return Toast::need(format!("Termina de instalar {}", pages.join(", ")))
            .text(format!("{good}Se abrió su página de descarga.{also}"))
            .act("Ya lo instalé", Action::Detect);
    }
    if !failed.is_empty() {
        return Toast::failed("No se pudo instalar todo")
            .text(format!("{good}{}", failed.join("; ")))
            .act("Reintentar", Action::InstallAll);
    }
    Toast::done("Instalación terminada").text(good.trim_end())
}

/// Installs one tool, or every missing tool and then the models (`only == None`).
pub fn install(session: Shared, ui: Ui, only: Option<Tool>) {
    let Some((profile, settings, cancel)) = begin(&session, &ui) else {
        return;
    };
    thread::spawn(move || {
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

        let names = model_names(&profile, &settings);
        let mut steps: Vec<Download> = missing
            .iter()
            .map(|t| Download::waiting(t.name()))
            .collect();
        if only.is_none() {
            steps.extend(missing_models(&names));
        }
        ui.update(move |st| st.setup.steps = steps);

        let mut done = Vec::new();
        let mut pages = Vec::new();
        let mut failed = Vec::new();
        for tool in &missing {
            let row = tool.name();
            step(&ui, row, |d| {
                d.start("Instalando, puede tardar unos minutos")
            });
            let log = |line: String| diagnostics::write(&line);
            let progress = |mb, total| step(&ui, row, move |d| d.measure(mb, total));
            match installer::install(*tool, &profile, &log, &progress, Some(&cancel)) {
                Ok(Outcome::Installed | Outcome::Started) => {
                    step(&ui, row, Download::finish);
                    done.push(row);
                }
                Ok(Outcome::OpenedPage(_)) => {
                    step(&ui, row, |d| d.stop("Termínalo en su página de descarga"));
                    pages.push(row);
                }
                Err(e) if is_cancelled(&e) => return finish(session, ui, cancelled()),
                Err(e) => {
                    diagnostics::write(&format!("instalar {row}: {e:#}"));
                    step(&ui, row, |d| d.stop("No se pudo instalar"));
                    failed.push(format!("{row} ({e:#})"));
                }
            }
            if cancel.load(Ordering::Relaxed) {
                return finish(session, ui, cancelled());
            }
        }

        // Then the models, when installing everything.
        let mut models_error = None;
        if only.is_none()
            && let Err(e) = prepare_models(&names, &ui, &cancel)
        {
            if is_cancelled(&e) {
                return finish(session, ui, cancelled());
            }
            diagnostics::write(&format!("preparar modelos: {e:#}"));
            models_error = Some(format!("{e:#}"));
        }

        failed.extend(models_error.map(|e| format!("Modelos ({e})")));
        finish(session, ui, outcome(&done, &pages, &failed));
    });
}
