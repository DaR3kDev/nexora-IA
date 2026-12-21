//! Headless commands (no window): `--hardware`, `--prepare`, `--process`.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail, ensure};

use crate::ai::Ollama;
use crate::ai::models;
use crate::app::setup;
use crate::infra::home;
use crate::system::hardware;
use crate::system::installer;
use crate::system::profile::Profile;
use crate::video::editor::Layout;
use crate::video::media::encoder;
use crate::video::pipeline::{self, Event, Job};

pub const HELP: &str = "\
Nexora IA — editor de clips con IA local

Uso:
  NexoraIA                         Abre la aplicación de escritorio
  NexoraIA --hardware              Muestra el equipo detectado y el perfil elegido
  NexoraIA --prepare               Descarga el modelo de Whisper y el modelo de IA
  NexoraIA --install [HERRAMIENTA] Instala lo que falta: ffmpeg, whisper, ollama (sin
                                   argumento, las tres). Lo que no se pueda instalar
                                   solo abre su página de descarga.
  NexoraIA --process VIDEO... [opciones]

Opciones de --process:
  -o, --output CARPETA     Carpeta de salida (por defecto: <carpeta del video>/nexora_clips)
  --layout FORMATO         original | horizontal | vertical | split   (por defecto: original)
  --camera N               Posición de la cámara en split: 1 arriba-izq, 2 arriba-der, 3 abajo-izq, 4 abajo-der
  --max-clip SEGUNDOS      Duración máxima de cada clip, 5-90 (por defecto: 90)
  --montage                Une todos los clips en montaje_final.mp4
  --subtitles              Pone subtítulos con lo que se dice en cada clip
  --skills                 Usa las skills activadas en la app
  --niche TEXTO            Nicho o tema de los videos
  --language CÓDIGO        Idioma del audio (por defecto: es)
  --ollama-model MODELO    Fuerza un modelo de Ollama
  --whisper-model MODELO   Fuerza un modelo de Whisper (tiny-q5_1, base-q5_1, small-q5_1, medium-q5_0, large-v3-turbo-q5_0)
  --software-encoder       No usar codificación por hardware (solo libx264)
  --keep-temp              Conserva los WAV temporales

Opciones generales:
  --home CARPETA           Carpeta de datos (ajustes, modelos, registros)
";

pub enum Command {
    Hardware,
    Prepare,
    Install(Vec<installer::Tool>),
    Process {
        job: Box<Job>,
        software_encoder: bool,
    },
    Help,
}

pub fn parse_process(args: &[String]) -> Result<Command> {
    let settings = home::load_settings();
    let mut videos = Vec::new();
    let mut output = None;
    let mut layout = "original".to_string();
    let mut camera = 2usize;
    let mut max_clip = 90.0;
    let mut montage = false;
    let mut subtitles = false;
    let mut use_skills = false;
    let mut niche = String::new();
    let mut language = settings.language.clone();
    let mut ollama_model = None;
    let mut whisper_model = None;
    let mut software_encoder = settings.software_encoder;
    let mut keep_temp = false;

    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .with_context(|| format!("Falta el valor de {name}"))
        };
        match arg.as_str() {
            "-o" | "--output" => output = Some(PathBuf::from(value(arg)?)),
            "--layout" => layout = value(arg)?.to_lowercase(),
            "--camera" => camera = value(arg)?.parse().context("--camera debe ser 1-4")?,
            "--max-clip" => {
                max_clip = value(arg)?
                    .parse()
                    .context("--max-clip debe ser un número")?
            }
            "--montage" => montage = true,
            "--subtitles" => subtitles = true,
            "--skills" => use_skills = true,
            "--niche" => niche = value(arg)?,
            "--language" => language = value(arg)?,
            "--ollama-model" => ollama_model = Some(value(arg)?),
            "--whisper-model" => whisper_model = Some(value(arg)?),
            "--software-encoder" => software_encoder = true,
            "--keep-temp" => keep_temp = true,
            other if other.starts_with('-') => bail!("Opción desconocida: {other}\n\n{HELP}"),
            video => videos.push(PathBuf::from(video)),
        }
    }
    ensure!(
        !videos.is_empty(),
        "Indica al menos un video para --process"
    );
    ensure!((1..=4).contains(&camera), "--camera debe ser 1-4");
    ensure!(
        (5.0..=90.0).contains(&max_clip),
        "--max-clip debe estar entre 5 y 90"
    );
    if let Some(m) = &whisper_model {
        ensure!(models::is_known(m), "Modelo de Whisper desconocido: {m}");
    }
    let index = match layout.as_str() {
        "original" => 0,
        "horizontal" | "landscape" => 1,
        "vertical" => 2,
        "split" => 3,
        other => bail!("Formato desconocido: {other} (usa original, horizontal, vertical o split)"),
    };
    let job = Job {
        videos,
        output_dir: output,
        layout: Layout::from_index(index, camera - 1),
        montage,
        subtitles,
        skills: if use_skills {
            crate::app::skills::active(&crate::infra::home::load_settings())
        } else {
            Vec::new()
        },
        niche,
        max_clip_secs: max_clip,
        language,
        ollama_model,
        remote_ai: None,
        whisper_model,
        keep_temp,
    };
    Ok(Command::Process {
        job: Box::new(job),
        software_encoder,
    })
}

/// A windows-subsystem program has no console: attach to the terminal that launched it.
pub fn attach_console() {
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn AttachConsole(process_id: u32) -> i32;
        }
        const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
        // SAFETY: plain Win32 call without pointers; failure just means no console.
        unsafe {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

fn detect() -> (hardware::Hardware, Profile) {
    let hw = hardware::detect();
    let profile = Profile::for_hardware(&hw);
    (hw, profile)
}

pub fn run(command: Command) -> Result<()> {
    match command {
        Command::Help => {
            println!("{HELP}");
            Ok(())
        }
        Command::Hardware => {
            let (hw, profile) = detect();
            for line in hw.describe() {
                println!("{line}");
            }
            println!("\nPerfil: {}", profile.summary());
            let settings = home::load_settings();
            let enc = encoder::choose(&profile, settings.software_encoder);
            println!(
                "Bloques de {:.0} s, contexto IA {} tokens, FFmpeg {} hilos",
                profile.block_secs, profile.ollama_num_ctx, profile.ffmpeg_threads
            );
            println!("\nHerramientas y modelos:");
            for t in setup::tool_status(&profile, &settings, Some(&enc)) {
                println!(
                    "  [{}] {:<28} {}",
                    if t.ok { "OK" } else { "--" },
                    t.name,
                    t.detail
                );
            }
            println!("\nDatos en: {}", home::dir().display());
            Ok(())
        }
        Command::Install(tools) => {
            let (_, profile) = detect();
            for tool in tools {
                println!("{}…", tool.name());
                let log = |line: String| println!("  {}", line.trim());
                match installer::install(tool, &profile, &log, None)? {
                    installer::Outcome::Installed => println!("  Instalado."),
                    installer::Outcome::Started => println!("  En marcha."),
                    installer::Outcome::OpenedPage(url) => {
                        println!("  No se puede instalar solo aquí; abrí {url}")
                    }
                }
            }
            Ok(())
        }
        Command::Prepare => {
            let (_, profile) = detect();
            let settings = home::load_settings();
            let whisper = settings
                .whisper_model
                .clone()
                .unwrap_or_else(|| profile.whisper_model.clone());
            println!("Descargando Whisper {whisper}…");
            models::download_whisper(
                &whisper,
                &|mb, total| eprint!("\r  {mb} / {total} MB   "),
                None,
            )?;
            eprintln!();
            let llm = settings
                .ollama_model
                .clone()
                .unwrap_or_else(|| profile.ollama_model.clone());
            let ollama = Ollama::new();
            ensure!(
                ollama.is_running(),
                "Ollama no está en ejecución (ábrelo o ejecuta 'ollama serve')."
            );
            if !ollama.has_model(&llm) {
                println!("Descargando {llm} con Ollama (puede tardar)…");
                ollama.pull(&llm, &|mb, total| eprint!("\r  {mb} / {total} MB   "), None)?;
                eprintln!();
            }
            println!("Modelos listos.");
            Ok(())
        }
        Command::Process {
            job,
            software_encoder,
        } => {
            let (_, profile) = detect();
            let enc = encoder::choose(&profile, software_encoder);
            let cancel = AtomicBool::new(false);
            let emit = |event: Event| match event {
                Event::Log(line) => println!("{line}"),
                Event::Progress { .. } => {}
                Event::Clip(clip) => println!("   ✓ {}", clip.path.display()),
            };
            let summary = pipeline::run(&job, &profile, &enc, &emit, &cancel)?;
            if let Some(m) = summary.montage {
                println!("Montaje: {}", m.display());
            }
            Ok(())
        }
    }
}
