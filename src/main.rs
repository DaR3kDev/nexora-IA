#![cfg_attr(windows, windows_subsystem = "windows")]
//! Nexora IA: local-AI clip editor (Windows, macOS, Linux; NVIDIA, AMD, Intel, Apple).

mod ai;
mod app;
mod infra;
mod social;
mod system;
mod video;

use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::pages::{
    self, assistant, editor, kick, library, onboarding, providers, setup, skills,
    social as networks, studio,
};
use app::session::Session;
use app::{cli, settings, updater};
use infra::{diagnostics, home, instance, notify};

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
    let (settings, damaged) = settings::load_or_copy();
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
        providers::usage::bind(bindings, session.clone(), ui);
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
    match cli::arguments() {
        Ok(cli::Start::Window) => {
            window();
            ExitCode::SUCCESS
        }
        Ok(cli::Start::Cli(command)) => {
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
