//! The whole job as a user runs it from a terminal: `NexoraIA --process` with a real video
//! and the real FFmpeg. Only the two models are played by others: this same program answers
//! as whisper.cpp, and a small server as Ollama. Nothing of the user's data is touched.
//!
//! Without FFmpeg it is skipped, unless `NEXORA_E2E=1` (CI) says that it must be there.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Tells this program to answer as whisper.cpp; its value is the file where it counts.
const AS_WHISPER: &str = "NEXORA_TEST_WHISPER";
const MODEL: &str = "prueba:latest";
static QUESTIONS: AtomicUsize = AtomicUsize::new(0);

/// Three phrases, in the format of `whisper-cli -ojf`.
fn whisper(calls: &Path) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let after = |name: &str| {
        let i = args.iter().position(|a| a == name);
        i.and_then(|i| args.get(i + 1)).cloned()
    };
    // Asked for the language, it cannot tell: the job must go on.
    let Some(out) = after("-of") else {
        std::process::exit(1)
    };
    let wav = after("-f").expect("no audio");
    assert!(std::fs::metadata(wav).unwrap().len() > 100_000, "no sound");
    let phrases = [
        (500, 4000, "Hola a todos."),
        (4500, 12000, "No me lo puedo creer, ganamos la partida."),
        (12500, 19000, "Ha sido la mejor de todas."),
    ]
    .map(|(from, to, text)| {
        serde_json::json!({ "offsets": { "from": from, "to": to }, "text": text })
    });
    let answer = serde_json::json!({ "transcription": phrases });
    std::fs::write(format!("{out}.json"), answer.to_string()).unwrap();
    let mut calls = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(calls)
        .unwrap();
    calls.write_all(b"1").unwrap();
}

fn answer(mut socket: TcpStream) -> std::io::Result<()> {
    let mut reader = BufReader::new(socket.try_clone()?);
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" {
            break;
        }
        let line = line.to_lowercase();
        if let Some(value) = line.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
    let reply = if first.contains("/api/tags") {
        serde_json::json!({ "models": [{ "name": MODEL, "size": 1000 }] })
    } else if let Some(prompt) = body["prompt"].as_str() {
        QUESTIONS.fetch_add(1, Ordering::Relaxed);
        let said = if prompt.contains("\"notas\"") {
            r#"{"notas": [{"clip": 1, "gancho": 9, "emocion": 9, "claro": 9}]}"#
        } else {
            assert!(prompt.contains("ganamos la partida"), "{prompt}");
            r#"{"momentos": [{"inicio": 4.5, "fin": 19, "titulo": "Ganamos: ¡al fin!"}]}"#
        };
        serde_json::json!({ "response": said, "done": true })
    } else {
        serde_json::json!({ "version": "0" })
    };
    let reply = format!("{reply}\n");
    write!(
        socket,
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
        reply.len()
    )
}

fn ollama() -> String {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for socket in server.incoming().flatten() {
            std::thread::spawn(move || answer(socket));
        }
    });
    address
}

/// Deletes the folder also when something fails.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn good(what: &str, output: Output) -> String {
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{what}: {text}\n{errors}");
    text
}

/// Width, height and seconds.
fn measure(video: &Path) -> (u32, u32, f64) {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0"])
        .args(["-show_entries", "stream=width,height:format=duration"])
        .args(["-of", "default=nw=1:nk=1"])
        .arg(video)
        .output()
        .unwrap();
    let text = good("ffprobe", output);
    let mut lines = text.lines().map(|l| l.trim().parse::<f64>().unwrap());
    let mut next = || lines.next().unwrap();
    (next() as u32, next() as u32, next())
}

/// Colour of a point of the first frame.
fn colour(video: &Path, (x, y): (u32, u32)) -> [u8; 3] {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(video)
        .args(["-vf", &format!("crop=2:2:{x}:{y},format=rgb24")])
        .args(["-frames:v", "1", "-f", "rawvideo", "-"])
        .output()
        .unwrap();
    assert!(output.status.success());
    output.stdout[..3].try_into().unwrap()
}

fn main() {
    if let Some(calls) = std::env::var_os(AS_WHISPER) {
        return whisper(Path::new(&calls));
    }
    // `cargo test -- --list` and the like.
    if std::env::args().any(|a| a == "--list") {
        return;
    }
    if Command::new("ffmpeg").arg("-version").output().is_err() {
        assert!(
            std::env::var("NEXORA_E2E").unwrap_or_default().is_empty(),
            "falta FFmpeg"
        );
        println!("process: omitida, no hay FFmpeg");
        return;
    }
    let folder = Folder(std::env::temp_dir().join(format!("nexora-e2e-{}", std::process::id())));
    let dir = &folder.0;
    let models = dir.join("home").join("models");
    std::fs::create_dir_all(&models).unwrap();
    // Only their presence is checked.
    std::fs::write(models.join("ggml-tiny-q5_1.bin"), vec![0; 2 << 20]).unwrap();
    std::fs::write(models.join("ggml-silero-v6.2.0.bin"), b"x").unwrap();

    // Blue, with a red camera that is not in a corner.
    let video = dir.join("directo de prueba.mp4");
    let source = "color=blue:s=640x360:r=30:d=24,drawbox=x=256:y=108:w=128:h=144:color=red:t=fill";
    let made = Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i", source])
        .args(["-f", "lavfi", "-i", "sine=frequency=300:duration=24"])
        .args(["-c:v", "libx264", "-preset", "ultrafast"])
        .args(["-pix_fmt", "yuv420p", "-shortest"])
        .arg(&video)
        .output();
    good("video de prueba", made.unwrap());

    let (address, calls) = (ollama(), dir.join("whisper.txt"));
    let process = |name: &str, options: &[&str]| -> (PathBuf, String) {
        let out = dir.join(name);
        let output = Command::new(env!("CARGO_BIN_EXE_NexoraIA"))
            .arg("--process")
            .arg(&video)
            .args(["--whisper-model", "tiny-q5_1", "--ollama-model", MODEL])
            .args(["--software-encoder", "--max-clip", "15"])
            .args(options)
            .arg("-o")
            .arg(&out)
            .env("NEXORA_HOME", dir.join("home"))
            .env_remove("NEXORA_MODELS")
            .env("NEXORA_WHISPER_CLI", std::env::current_exe().unwrap())
            .env("OLLAMA_HOST", &address)
            .env(AS_WHISPER, &calls)
            .output();
        let log = good(name, output.unwrap());
        let clips: Vec<PathBuf> = std::fs::read_dir(&out)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "mp4"))
            .collect();
        assert_eq!(clips.len(), 1, "{log}");
        assert!(out.join("resumen_ia.json").is_file());
        (clips[0].clone(), log)
    };

    let (clip, _) = process("vertical", &["--layout", "vertical", "--subtitles"]);
    let (width, height, secs) = measure(&clip);
    assert_eq!(width * 16, height * 9, "{width}x{height}");
    // From 4.5 to 19 s, with half a second on each side.
    assert!((14.0..=17.0).contains(&secs), "{secs} s");
    assert!(clip.to_string_lossy().contains("Ganamos"), "{clip:?}");

    // Another format of the same video listens to nothing and asks nothing again.
    let asked = QUESTIONS.load(Ordering::Relaxed);
    let (clip, log) = process("split", &["--layout", "split", "--camera", "40,30,20,40"]);
    assert_eq!(std::fs::read(&calls).unwrap().len(), 1, "{log}");
    assert_eq!(QUESTIONS.load(Ordering::Relaxed), asked, "{log}");
    // The camera fills the upper half; the edges of the game are blue.
    let (width, height, _) = measure(&clip);
    let red = colour(&clip, (width / 10, height / 4));
    let blue = colour(&clip, (width / 10, height * 9 / 10));
    assert!(red[0] > 180 && red[2] < 80, "{red:?}");
    assert!(blue[2] > 180 && blue[0] < 80, "{blue:?}");
    println!("process: ok");
}
