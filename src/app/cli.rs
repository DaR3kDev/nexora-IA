//! Headless commands (no window): `--hardware`, `--prepare`, `--process`.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail, ensure};
use nexora_ui::{LineKind, TextLook};

use crate::ai::Ollama;
use crate::ai::moments::rating::Keep;
use crate::ai::whisper;
use crate::ai::whisper::models;
use crate::app::installer;
use crate::app::pages::setup;
use crate::app::settings;
use crate::infra::home;
use crate::system::hardware;
use crate::system::profile::Profile;
use crate::video::clip::editor::{Camera, Layout, Rect};
use crate::video::clip::quality::Quality;
use crate::video::media::encoder;
use crate::video::pipeline::{self, Event, Job};

const HELP: &str = "\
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
                           o X,Y,ANCHO,ALTO en % del video (por ejemplo 72,0,28,35)
  --quality CALIDAD        auto | 1080p | 2k | 4k   (por defecto: auto, la del video original)
  --max-clip SEGUNDOS      Duración máxima de cada clip, 5-90 (por defecto: 90)
  --clips CUÁNTOS          mejores | todos | un número por video (por defecto: mejores)
  --montage                Une todos los clips en montaje_final.mp4
  --subtitles              Pone subtítulos con lo que se dice en cada clip
  --subtitle-style DISEÑO  viral | caja | impacto | karaoke | neón | cine | clásico
                           (por defecto: el elegido en la app; también pone los subtítulos)
  --skills                 Usa las skills activadas en la app y lo que opinaste de otros clips
  --niche TEXTO            Nicho o tema de los videos
  --language CÓDIGO        Idioma del audio (por defecto: es)
  --mic-track N            Pista de audio con tu voz: 1, 2, 3… (0: la encuentra sola)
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

/// What the program was opened for.
#[allow(clippy::large_enum_variant)] // built once at start-up
pub enum Start {
    Window,
    Cli(Command),
}

pub fn arguments() -> Result<Start> {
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
        "-h" | "--help" => Command::Help,
        "--hardware" => {
            ensure!(args.len() == 1, "--hardware no admite más argumentos");
            Command::Hardware
        }
        "--prepare" => {
            ensure!(args.len() == 1, "--prepare no admite más argumentos");
            Command::Prepare
        }
        "--install" => {
            let tools = if args.len() == 1 {
                vec![
                    installer::Tool::Ffmpeg,
                    installer::Tool::Whisper,
                    installer::Tool::Ollama,
                ]
            } else {
                args[1..]
                    .iter()
                    .map(|a| match a.to_lowercase().as_str() {
                        "ffmpeg" => Ok(installer::Tool::Ffmpeg),
                        "whisper" | "whisper.cpp" => Ok(installer::Tool::Whisper),
                        "ollama" => Ok(installer::Tool::Ollama),
                        other => Err(anyhow::anyhow!(
                            "Herramienta desconocida: {other} (usa ffmpeg, whisper u ollama)"
                        )),
                    })
                    .collect::<Result<_>>()?
            };
            Command::Install(tools)
        }
        "--process" => parse_process(&args[1..])?,
        other => anyhow::bail!("Argumento desconocido: {other}\n\n{}", HELP),
    }))
}

/// "2" is a corner; "72,0,28,35", a place in hundredths of the video.
fn parse_camera(text: &str) -> Result<Camera> {
    const HELP: &str = "--camera debe ser 1-4 o X,Y,ANCHO,ALTO en % del video";
    if let Ok(corner @ 1..=4) = text.parse::<usize>() {
        return Ok(Camera::Preset(corner - 1));
    }
    let numbers: Vec<f64> = text
        .split(',')
        .map(|n| n.trim().parse().context(HELP))
        .collect::<Result<_>>()?;
    let [x, y, w, h] = numbers[..] else {
        bail!(HELP)
    };
    let fits = |from: f64, size: f64| from >= 0.0 && size >= 5.0 && from + size <= 100.0;
    ensure!(fits(x, w) && fits(y, h), "{HELP}, sin salirse de Ã©l");
    Ok(Camera::Drawn(Rect {
        x: x / 100.0,
        y: y / 100.0,
        w: w / 100.0,
        h: h / 100.0,
    }))
}

#[test]
fn the_camera_is_a_corner_or_a_place() {
    assert!(matches!(parse_camera("4"), Ok(Camera::Preset(3))));
    assert!(matches!(parse_camera("72, 0,28,35"), Ok(Camera::Drawn(r)) if r.h == 0.35));
    for bad in [
        "0",
        "5",
        "1,2,3",
        "80,0,28,35",
        "0,0,1,50",
        "a,b,c,d",
        "NaN,0,20,20",
    ] {
        assert!(parse_camera(bad).is_err(), "{bad}");
    }
}

fn parse_process(args: &[String]) -> Result<Command> {
    let settings = settings::load();
    let mut videos = Vec::new();
    let mut output = None;
    let mut layout = "original".to_string();
    let mut camera = Camera::Preset(1);
    let mut quality = Quality::Auto;
    let mut max_clip = 90.0;
    let mut keep = Keep::Best;
    let mut montage = false;
    let mut subtitles = false;
    let mut look = TextLook::from(&settings.look);
    let mut use_skills = false;
    let mut niche = String::new();
    let mut language = settings.language.clone();
    let mut microphone = settings.microphone;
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
            "--camera" => camera = parse_camera(&value(arg)?)?,
            "--quality" => {
                quality = match value(arg)?.to_lowercase().as_str() {
                    "auto" => Quality::Auto,
                    "1080" | "1080p" => Quality::FullHd,
                    "2k" | "1440" | "1440p" => Quality::TwoK,
                    "4k" | "2160" | "2160p" => Quality::FourK,
                    _ => bail!("--quality debe ser auto, 1080p, 2k o 4k"),
                }
            }
            "--max-clip" => {
                max_clip = value(arg)?
                    .parse()
                    .context("--max-clip debe ser un número")?
            }
            "--clips" => {
                keep = match value(arg)?.as_str() {
                    "mejores" => Keep::Best,
                    "todos" => Keep::All,
                    number => Keep::Top(
                        number
                            .parse()
                            .ok()
                            .filter(|n| *n > 0)
                            .context("--clips debe ser mejores, todos o un número")?,
                    ),
                }
            }
            "--montage" => montage = true,
            "--subtitles" => subtitles = true,
            "--subtitle-style" => {
                subtitles = true;
                let name = value(arg)?.to_lowercase();
                (_, look) = TextLook::designs()
                    .into_iter()
                    .find(|(known, _)| known.to_lowercase() == name)
                    .context("--subtitle-style: ese diseño no existe")?;
            }
            "--skills" => use_skills = true,
            "--niche" => niche = value(arg)?,
            "--language" => language = value(arg)?,
            "--mic-track" => {
                microphone = value(arg)?
                    .parse()
                    .context("--mic-track debe ser un número")?
            }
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
        layout: Layout::from_index(index, camera),
        quality,
        montage,
        subtitles,
        look,
        skills: if use_skills {
            crate::app::pages::skills::active(&crate::app::settings::load())
        } else {
            Vec::new()
        },
        niche,
        taste: if use_skills {
            crate::ai::moments::taste::load(&crate::infra::home::taste_file())
        } else {
            Vec::new()
        },
        max_clip_secs: max_clip,
        keep,
        language,
        microphone,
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
    let profile = Profile::with(&hw, whisper::vulkan::usable());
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
            let settings = settings::load();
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
                match installer::install(tool, &profile, &log, &|_, _| {}, None)? {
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
            let settings = settings::load();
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
                Event::Log(LineKind::Step, line) => println!("\n{line}"),
                Event::Log(LineKind::Warning, line) => println!("  Aviso: {line}"),
                Event::Log(_, line) => println!("  {line}"),
                Event::Clip(clip) => println!("  ✓ {}", clip.path.display()),
                _ => {}
            };
            let summary = pipeline::run(&job, &profile, &enc, &emit, None, &cancel)?;
            if let Some(m) = summary.montage {
                println!("Montaje: {}", m.display());
            }
            Ok(())
        }
    }
}
