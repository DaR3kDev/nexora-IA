use std::path::PathBuf;
use std::thread;

use nexora_ui::Ui;

use super::tools::{resolve_folder, user_home};
use super::{build_agent, chat, tool_label};
use crate::ai::providers::{self, ProviderKind, Resolved};
use crate::app::session::{Shared, UiMutexExt};

#[test]
fn folder_aliases() {
    let home = user_home().unwrap();
    assert_eq!(resolve_folder("").unwrap(), home);
    assert!(resolve_folder("Descargas").unwrap().starts_with(&home));
    let abs = if cfg!(windows) {
        "C:\\clips"
    } else {
        "/tmp/clips"
    };
    assert_eq!(resolve_folder(abs).unwrap(), PathBuf::from(abs));
}

/// Fake OpenAI-compatible server: first answer asks for a tool, second one is text.
fn fake_openai_server() -> (String, std::sync::mpsc::Receiver<String>) {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let (seen_tx, seen_rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let chunk = |delta: &str, finish: &str| {
            format!(
                "data: {{\"id\":\"1\",\"object\":\"chat.completion.chunk\",\"created\":0,\"model\":\"m\",\"choices\":[{{\"index\":0,\"delta\":{delta},\"finish_reason\":{finish}}}]}}\n\n"
            )
        };
        let answers = [
            chunk(
                r#"{"role":"assistant","tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"estado_trabajo","arguments":"{}"}}]}"#,
                "null",
            ) + &chunk("{}", "\"tool_calls\""),
            chunk(r#"{"role":"assistant","content":"Todo en orden."}"#, "null")
                + &chunk("{}", "\"stop\""),
        ];
        for answer in answers {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
                if line == "\r\n" {
                    break;
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let _ = seen_tx.send(String::from_utf8_lossy(&body).into_owned());
            let payload = format!("{answer}data: [DONE]\n\n");
            write!(
                    stream,
                    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{payload}",
                    payload.len()
                )
                .unwrap();
        }
    });
    (url, seen_rx)
}

#[test]
fn agent_calls_app_tools_through_openai_compatible_server() {
    let (url, seen) = fake_openai_server();
    let session: Shared = Default::default();
    session.guard().job_status = "Terminado: 3 clip(s)".into();
    let (ui, _updates) = Ui::detached();
    let resolved = Resolved {
        kind: ProviderKind::LlamaCpp,
        model: "m".into(),
        base_url: Some(url),
        key: None,
    };
    let mut agent = build_agent(&resolved, &session, &ui).unwrap();
    let rt = providers::runtime().unwrap();
    rt.block_on(chat(&mut agent, "¿Cómo va?", &ui)).unwrap();

    let first = seen.recv().unwrap();
    assert!(
        first.contains("estado_trabajo") && first.contains("generar_clips"),
        "tools offered"
    );
    let second = seen.recv().unwrap();
    assert!(
        second.contains("Terminado: 3 clip(s)"),
        "tool result sent back: {second}"
    );
    let reply = agent
        .messages()
        .last()
        .map(|m| format!("{m:?}"))
        .unwrap_or_default();
    assert!(reply.contains("Todo en orden."));
    let _ = rt.block_on(agent.shutdown());
}

#[test]
fn labels_for_every_tool() {
    for name in ["estado_app", "generar_clips", "abrir_carpeta"] {
        assert!(!tool_label(name).starts_with("Usando"));
    }
}
