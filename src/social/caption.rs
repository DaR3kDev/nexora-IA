//! Title, description and hashtags for a clip, written by the active AI from what is said
//! in it.

use anyhow::{Context, Result};
use serde_json::{Map, Value};

/// Text of the clip sent to the AI; more would not improve a short description.
const MAX_TRANSCRIPT: usize = 6000;

pub fn prompt(title: &str, transcript: &str, guide: Option<&str>) -> String {
    let transcript: String = transcript.chars().take(MAX_TRANSCRIPT).collect();
    let mut out = String::from(
        "Escribe el texto para publicar este clip en YouTube Shorts, TikTok, Instagram y X.\n\
         Reglas:\n\
         - En el idioma en que se habla en el clip.\n\
         - Título: menos de 70 caracteres, con gancho, sin prometer nada que no esté en el clip.\n\
         - Descripción: una o dos frases cortas.\n\
         - Entre 4 y 6 hashtags relacionados con el tema.\n\
         - No inventes nombres, cifras ni enlaces.\n\
         Responde solo con este JSON: {\"titulo\": \"…\", \"descripcion\": \"…\", \"hashtags\": [\"#…\"]}\n\n",
    );
    if let Some(guide) = guide {
        out.push_str(guide);
        out.push('\n');
    }
    out.push_str(&format!("Título actual: {title}\n"));
    if transcript.trim().is_empty() {
        out.push_str("No hay transcripción: guíate solo por el título.\n");
    } else {
        out.push_str(&format!("Lo que se dice en el clip:\n{transcript}\n"));
    }
    out
}

fn tags(value: Option<&Value>) -> String {
    let words: Vec<String> = match value {
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(Value::as_str)
            .map(String::from)
            .collect(),
        Some(Value::String(text)) => text.split([' ', ',']).map(String::from).collect(),
        _ => Vec::new(),
    };
    words
        .iter()
        // "#clip de humor" would only link "#clip".
        .map(|w| {
            w.chars()
                .filter(|c| c.is_alphanumeric() || *c == '_')
                .collect::<String>()
        })
        .filter(|w| !w.is_empty())
        .take(8)
        .map(|w| format!("#{w}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The title and the text of the AI's answer.
pub fn parse(answer: &str) -> Result<(String, String)> {
    // Models often add a greeting or a code fence around the object.
    let object: Map<String, Value> = answer
        .find('{')
        .zip(answer.rfind('}'))
        .and_then(|(start, end)| serde_json::from_str(answer.get(start..=end)?).ok())
        .context("La IA no respondió con el formato pedido. Prueba otra vez")?;
    let text = |key: &str| {
        object
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let body = format!(
        "{}\n\n{}",
        text("descripcion"),
        tags(object.get("hashtags"))
    );
    Ok((text("titulo"), body.trim().to_string()))
}

#[test]
fn reads_the_answer_of_the_ai() {
    let (title, text) = parse(
        "Claro:\n```json\n{\"titulo\": \"Se cayó todo\", \"descripcion\": \"Final épico.\", \
         \"hashtags\": [\"#gaming\", \"clip divertido\", \"\"]}\n```",
    )
    .unwrap();
    assert_eq!(title, "Se cayó todo");
    assert_eq!(text, "Final épico.\n\n#gaming #clipdivertido");
    assert!(parse("no sé").is_err());
}

/// Asks the local AI: `cargo test writes_with_the_local_ai -- --ignored --nocapture`.
#[test]
#[ignore]
fn writes_with_the_local_ai() {
    use crate::ai::providers::{ProviderKind, complete, resolve};
    let mut ai = resolve(ProviderKind::Ollama, &Default::default(), None);
    ai.model = crate::ai::Ollama::new()
        .installed_models()
        .unwrap()
        .remove(0);
    println!("{}", ai.model);
    let said = "No puede ser, quedaba un segundo y la metió desde la mitad de la cancha. Ganamos el torneo.";
    let answer = complete(
        &ai,
        &prompt("Final del torneo", said, None),
        crate::ai::providers::usage::Area::Texts,
    )
    .unwrap();
    crate::ai::Ollama::new().unload(&ai.model);
    let (title, text) = parse(&answer).unwrap();
    println!("{title}\n{text}");
    assert!(!title.is_empty() && text.contains('#'));
}
