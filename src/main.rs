#![cfg_attr(windows, windows_subsystem = "windows")]
//! Nexora IA: local-AI clip editor (Windows, macOS, Linux; NVIDIA, AMD, Intel, Apple).

mod ai;
mod app;
mod infra;
mod social;
mod system;
mod video;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Result, ensure};

use ai::assistant;
use ai::providers::{self, usage};
use app::pages::{
    self, editor, kick, library, onboarding, setup, skills, social as networks, studio,
};
use app::session::Session;
use app::{cli, updater};
use infra::{diagnostics, home, instance, notify};

#[allow(clippy::large_enum_variant)] // built once at start-up
enum Start {
    Window,
    Cli(cli::Command),
}

fn arguments() -> Result<Start> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(i) = args.iter().position(|a| a == "--home") {
        ensure!(i + 1 < args.len(), "Falta la carpeta de --home");
        home::set_override(PathBuf::from(args.remove(i + 1)));
        args.remove(i);
    }
    let Some(first) = args.first().cloned() else {
        return Ok(Start::Window);
    };
    Ok(Start::Cli(match first.as_str() {
        "-h" | "--help" => cli::Command::Help,
        "--hardware" => {
            ensure!(args.len() == 1, "--hardware no admite más argumentos");
            cli::Command::Hardware
        }
        "--prepare" => {
            ensure!(args.len() == 1, "--prepare no admite más argumentos");
            cli::Command::Prepare
        }
        "--install" => {
            use system::installer::Tool;
            let tools = if args.len() == 1 {
                vec![Tool::Ffmpeg, Tool::Whisper, Tool::Ollama]
            } else {
                args[1..]
                    .iter()
                    .map(|a| match a.to_lowercase().as_str() {
                        "ffmpeg" => Ok(Tool::Ffmpeg),
                        "whisper" | "whisper.cpp" => Ok(Tool::Whisper),
                        "ollama" => Ok(Tool::Ollama),
                        other => Err(anyhow::anyhow!(
                            "Herramienta desconocida: {other} (usa ffmpeg, whisper u ollama)"
                        )),
                    })
                    .collect::<Result<_>>()?
            };
            cli::Command::Install(tools)
        }
        "--process" => cli::parse_process(&args[1..])?,
        other => anyhow::bail!("Argumento desconocido: {other}\n\n{}", cli::HELP),
    }))
}

fn window() {
    let Some(_lock) = instance::lock(home::dir(), Duration::from_secs(5)) else {
        cli::attach_console();
        eprintln!("Nexora IA ya está abierta.");
        notify::send("Nexora IA ya está abierta", "Usa la ventana que ya tienes.");
        return;
    };
    diagnostics::start("nexora.log");
    std::thread::spawn(instance::clean_temp);
    diagnostics::write(concat!(
        "Nexora IA ",
        env!("CARGO_PKG_VERSION"),
        " iniciada"
    ));
    let (settings, damaged) = home::load_settings_or_copy();
    let initial = studio::initial_state(&settings);
    let session = Arc::new(Mutex::new(Session {
        settings,
        ..Default::default()
    }));

    nexora_ui::run(initial, move |bindings, ui| {
        if let Some(copy) = damaged {
            let text = format!(
                "Se recuperó lo que se pudo. El archivo anterior está en {}",
                copy.display()
            );
            let toast = nexora_ui::Toast::info("Revisa tus ajustes: el archivo estaba dañado");
            ui.update(move |st| st.toast(toast.text(text)));
        }
        app::window::bind(bindings, session.clone());
        onboarding::bind(bindings, session.clone());
        studio::bind(bindings, session.clone());
        pages::history::bind(bindings, session.clone());
        editor::bind(bindings, session.clone(), ui);
        providers::bind(bindings, session.clone(), ui);
        usage::bind(bindings, session.clone(), ui);
        library::bind(bindings, session.clone());
        skills::bind(bindings, session.clone(), ui);
        kick::bind(bindings, session.clone(), ui);
        networks::bind(bindings, session.clone(), ui);
        assistant::bind(bindings, session.clone(), ui);
        updater::bind(bindings, session.clone(), ui);
        setup::bind(bindings, session, ui);
    });
}

fn main() -> ExitCode {
    match arguments() {
        Ok(Start::Window) => {
            window();
            ExitCode::SUCCESS
        }
        Ok(Start::Cli(command)) => {
            cli::attach_console();
            diagnostics::start("cli.log");
            match cli::run(command) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("Nexora IA: {e:#}");
                    ExitCode::FAILURE
                }
            }
        }
        Err(e) => {
            cli::attach_console();
            eprintln!("Nexora IA: {e:#}");
            ExitCode::from(2)
        }
    }
}
