//! Moment selection logic: the prompt, tolerant
//! JSON extraction from the model's answer, and normalisation of the moments.

use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::ai::whisper::Segment;

pub mod rating;
pub mod speech;
pub mod taste;

pub use speech::{snap, windows};

/// A highlight chosen by the AI. Keys are those of the report.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Moment {
    #[serde(rename = "inicio")]
    pub start: f64,
    #[serde(rename = "fin")]
    pub end: f64,
    #[serde(rename = "titulo")]
    pub title: String,
    /// From 0 to 100; `None` if the AI could not rate it.
    #[serde(
        rename = "puntuacion",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub score: Option<u8>,
    #[serde(flatten)]
    pub notes: Notes,
}

/// Why the AI chose a clip; only when a skill asks for it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Notes {
    #[serde(rename = "referencia_nicho", skip_serializing_if = "String::is_empty")]
    pub reference: String,
    #[serde(rename = "patron_aplicado", skip_serializing_if = "String::is_empty")]
    pub pattern: String,
    #[serde(rename = "riesgo_o_ajuste", skip_serializing_if = "String::is_empty")]
    pub risk: String,
}

impl Notes {
    fn read(item: &Map<String, Value>) -> Self {
        let text = |key: &str| {
            let text = item.get(key).and_then(Value::as_str).unwrap_or_default();
            text.trim().chars().take(200).collect()
        };
        Self {
            reference: text("referencia_nicho"),
            pattern: text("patron_aplicado"),
            risk: text("riesgo_o_ajuste"),
        }
    }

    /// One line for the results list; empty if there is nothing to tell.
    pub fn summary(&self) -> String {
        let part = |label: &str, text: &str| (!text.is_empty()).then(|| format!("{label}: {text}"));
        [part("Patrón", &self.pattern), part("Revisa", &self.risk)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// Clip length limits for a job.
#[derive(Debug, Clone, Copy)]
pub struct Durations {
    pub min: f64,
    pub max: f64,
    pub default: f64,
}

impl Durations {
    /// 20-90 s by default; a lower maximum (15/30/60 s) lowers the others with it.
    pub fn with_max(max: f64) -> Self {
        let max = max.clamp(5.0, 90.0);
        Self {
            min: 20.0_f64.min(max),
            max,
            default: 45.0_f64.min(max),
        }
    }
}

pub fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Numbers or strings like "125.4", "125s", "02:05", "1:02:05" → seconds.
pub fn parse_seconds(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let text = s.trim().to_lowercase();
            let text = text.trim_end_matches('s');
            if text.is_empty() {
                return None;
            }
            if text.contains(':') {
                let parts: Option<Vec<f64>> = text
                    .split(':')
                    .map(|p| p.trim().parse::<f64>().ok())
                    .collect();
                return match parts?.as_slice() {
                    [m, s] => Some(m * 60.0 + s),
                    [h, m, s] => Some(h * 3600.0 + m * 60.0 + s),
                    _ => None,
                };
            }
            text.parse().ok()
        }
        _ => None,
    }
}

fn first<'a>(item: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| item.get(*k))
}

/// One segment as "[12.0s - 15.3s] text"; `None` if it has no text.
fn format_line(seg: &Segment) -> Option<String> {
    let text = seg.text.trim();
    // The AI would take the lines of a character for the streamer's.
    (!text.is_empty() && !seg.game).then(|| {
        format!(
            "[{:.1}s - {:.1}s] {}",
            seg.start,
            seg.end.max(seg.start),
            text
        )
    })
}

/// Transcript as one line per segment, capped at `max_chars` (see [`windows`]).
pub fn format_segments(segments: &[Segment], max_chars: usize) -> String {
    let mut out = String::new();
    for line in segments.iter().filter_map(format_line) {
        if out.len() + line.len() + 1 > max_chars {
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&line);
    }
    out
}

pub fn build_prompt(
    range_min: f64,
    range_max: f64,
    target: usize,
    d: Durations,
    transcript: &str,
    guide: Option<&str>,
    before: &str,
) -> String {
    let ideal_max = 60.0_f64.min(d.max);
    let ideal_min = 25.0_f64.min(ideal_max);
    let before = match before {
        "" => String::new(),
        before => {
            format!("\nJusto antes de este tramo se dijo (no elijas nada de aquí): «{before}»\n")
        }
    };
    // The extra fields are only asked for when a skill gives them a meaning.
    let (guide, fields) = match guide {
        Some(guide) => (
            format!(
                "\n{guide}\nEn cada momento añade también, en pocas palabras: \"referencia_nicho\" (tipo de clip del nicho en el que te basas), \"patron_aplicado\" (por qué funciona) y \"riesgo_o_ajuste\" (qué revisar antes de publicar).\n"
            ),
            r#", "referencia_nicho": "…", "patron_aplicado": "…", "riesgo_o_ajuste": "…""#,
        ),
        None => (String::new(), ""),
    };
    format!(
        r#"Eres un editor experto en clips cortos virales para TikTok, Reels y Shorts.
Analiza ÚNICAMENTE este tramo de transcripción que va desde {range_min:.1}s hasta {range_max:.1}s.

Selecciona {target} momento(s) distintos, divertidos, tensos o llamativos dentro de este tramo.
Reglas obligatorias:
1. Cada clip debe durar entre {min:.0} y {max:.0} segundos (idealmente entre {ideal_min:.0} y {ideal_max:.0} segundos) y no solaparse con otro clip elegido.
2. "inicio" y "fin" deben estar en segundos absolutos dentro de [{range_min:.1}, {range_max:.1}] y cumplir inicio < fin.
3. "titulo" debe resumir con 3 a 8 palabras qué ocurre o se dice en ese tramo (nunca copies el ejemplo).
4. Responde ÚNICAMENTE con un JSON válido con la clave "momentos".

Ejemplo de estructura:
{{
  "momentos": [
    {{"inicio": 120.0, "fin": 165.0, "titulo": "Persecución policial y caos al volante"{fields}}}
  ]
}}
{guide}{before}
Transcripción:
{transcript}
"#,
        min = d.min,
        max = d.max,
    )
}

fn objects(values: Vec<Value>) -> Vec<Map<String, Value>> {
    values
        .into_iter()
        .filter_map(|v| match v {
            Value::Object(m) => Some(m),
            _ => None,
        })
        .collect()
}

/// Extracts the list of moment objects even if the model wraps it in Markdown or text.
pub fn extract_json_array(raw: &str) -> Vec<Map<String, Value>> {
    static FENCE: OnceLock<Regex> = OnceLock::new();
    static LIST: OnceLock<Regex> = OnceLock::new();
    static OBJECT: OnceLock<Regex> = OnceLock::new();
    if raw.trim().is_empty() {
        return Vec::new();
    }
    let fence = FENCE.get_or_init(|| Regex::new(r"(?i)```(?:json)?").unwrap());
    let clean = fence.replace_all(raw, "").trim().to_string();

    if let Ok(value) = serde_json::from_str::<Value>(&clean) {
        match value {
            Value::Array(items) => return objects(items),
            Value::Object(map) => {
                for key in [
                    "momentos", "notas", "parecido", "clips", "segments", "results", "data",
                ] {
                    if let Some(Value::Array(items)) = map.get(key) {
                        return objects(items.clone());
                    }
                }
                return vec![map];
            }
            _ => {}
        }
    }

    let list = LIST.get_or_init(|| Regex::new(r"\[[\s\S]*\]").unwrap());
    if let Some(m) = list.find(&clean)
        && let Ok(Value::Array(items)) = serde_json::from_str::<Value>(m.as_str())
    {
        return objects(items);
    }

    let object = OBJECT.get_or_init(|| Regex::new(r"\{[^{}]*\}").unwrap());
    object
        .find_iter(&clean)
        .filter_map(|m| match serde_json::from_str::<Value>(m.as_str()) {
            Ok(Value::Object(map)) => Some(map),
            _ => None,
        })
        .collect()
}

/// Normalises moments: inside `[range_min, range_max]`, start < end, length within
/// the job's limits, no duplicates (≥ 70 % overlap) and at most `max_clips`. If the
/// model gave nothing usable, the start of the block is used as a fallback.
pub fn normalize(
    candidates: &[Map<String, Value>],
    range_min: f64,
    range_max: f64,
    min_clips: usize,
    max_clips: usize,
    d: Durations,
    fallback: bool,
) -> Vec<Moment> {
    if range_max <= range_min {
        return Vec::new();
    }
    let span = range_max - range_min;
    let mut out: Vec<Moment> = Vec::new();

    for item in candidates {
        let start = first(item, &["inicio", "start", "from"]).and_then(parse_seconds);
        let end = first(item, &["fin", "end", "to"]).and_then(parse_seconds);
        let (mut start, mut end) = match (start, end) {
            (None, None) => continue,
            (None, Some(e)) => (e - d.default, e),
            (Some(s), None) => (s, s + d.default),
            (Some(s), Some(e)) => (s, e),
        };

        start = start.min(range_max - d.min.min(span)).max(range_min);
        end = end.min(range_max).max(start + 1.0);

        if span < d.min {
            start = range_min;
            end = range_max;
        } else {
            if end - start < d.min {
                end = start + d.min;
                if end > range_max {
                    end = range_max;
                    start = (end - d.min).max(range_min);
                }
            }
            if end - start > d.max {
                end = range_max.min(start + d.max);
            }
        }

        let duplicate = out.iter().any(|m| {
            let overlap = end.min(m.end) - start.max(m.start);
            let shorter = (end - start).min(m.end - m.start);
            overlap > 0.0 && shorter > 0.0 && overlap / shorter >= 0.7
        });
        if duplicate {
            continue;
        }

        let title = first(item, &["titulo", "title", "motivo"])
            .and_then(|v| {
                v.as_str()
                    .map(str::to_string)
                    .or_else(|| (!v.is_null()).then(|| v.to_string()))
            })
            .map(|t| t.trim().chars().take(80).collect::<String>())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Clip destacado".into());

        out.push(Moment {
            start: round2(start),
            end: round2(end),
            title,
            score: None,
            notes: Notes::read(item),
        });
        if out.len() >= max_clips {
            break;
        }
    }

    if out.len() < min_clips && fallback {
        let target = span.min(d.min.max(d.default));
        if target >= 5.0 {
            out.push(Moment {
                start: round2(range_min),
                end: round2(range_max.min(range_min + target)),
                title: "Momento destacado del bloque".into(),
                score: None,
                notes: Notes::default(),
            });
        }
    }
    out.truncate(max_clips);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const D: Durations = Durations {
        min: 20.0,
        max: 90.0,
        default: 45.0,
    };

    #[test]
    fn seconds_formats() {
        assert_eq!(parse_seconds(&json!(12.5)), Some(12.5));
        assert_eq!(parse_seconds(&json!("125s")), Some(125.0));
        assert_eq!(parse_seconds(&json!("02:05")), Some(125.0));
        assert_eq!(parse_seconds(&json!("1:00:05")), Some(3605.0));
        assert_eq!(parse_seconds(&json!("abc")), None);
        assert_eq!(parse_seconds(&json!(true)), None);
    }

    #[test]
    fn extracts_wrapped_json() {
        let raw = "Claro:\n```json\n{\"momentos\": [{\"inicio\": 10, \"fin\": 40, \"titulo\": \"Hola\"}]}\n```";
        assert_eq!(extract_json_array(raw).len(), 1);
        let raw = "texto [ {\"start\": \"00:10\", \"end\": \"00:50\"} ] fin";
        assert_eq!(extract_json_array(raw).len(), 1);
        let raw = "uno {\"inicio\": 1} y otro {\"inicio\": 2}";
        assert_eq!(extract_json_array(raw).len(), 2);
        assert!(extract_json_array("").is_empty());
    }

    #[test]
    fn normalizes_lengths_and_duplicates() {
        let items = extract_json_array(
            r#"{"momentos":[{"inicio":100,"fin":105,"titulo":"corto"},{"inicio":101,"fin":121,"titulo":"duplicado"},{"inicio":300,"fin":500,"titulo":"largo"}]}"#,
        );
        let m = normalize(&items, 0.0, 600.0, 1, 3, D, true);
        assert_eq!(m.len(), 2);
        assert_eq!((m[0].start, m[0].end), (100.0, 120.0));
        assert_eq!((m[1].start, m[1].end), (300.0, 390.0));
    }

    #[test]
    fn fallback_when_model_fails() {
        let m = normalize(&[], 600.0, 1200.0, 1, 2, D, true);
        assert_eq!(
            m,
            vec![Moment {
                start: 600.0,
                end: 645.0,
                title: "Momento destacado del bloque".into(),
                score: None,
                notes: Notes::default(),
            }]
        );
        assert!(normalize(&[], 600.0, 1200.0, 1, 2, D, false).is_empty());
    }

    #[test]
    fn short_max_duration() {
        let d = Durations::with_max(15.0);
        let items = extract_json_array(r#"[{"inicio":10,"fin":70}]"#);
        let m = normalize(&items, 0.0, 600.0, 1, 2, d, false);
        assert_eq!((m[0].start, m[0].end), (10.0, 25.0));
    }

    #[test]
    fn prompt_has_range_and_transcript() {
        let segs = vec![Segment {
            start: 0.0,
            end: 2.0,
            text: "hola".into(),
            ..Default::default()
        }];
        let p = build_prompt(0.0, 2.0, 1, D, &format_segments(&segs, 7000), None, "");
        assert!(p.contains("[0.0s - 2.0s] hola"));
        assert!(p.contains("entre 20 y 90 segundos"));
        assert!(!p.contains("patron_aplicado"));
        let p = build_prompt(0.0, 2.0, 1, D, "x", Some("Guía de terror"), "hola");
        assert!(p.contains("no elijas nada de aquí): «hola»"));
        assert!(p.contains("Guía de terror") && p.contains(r#""patron_aplicado": "…""#));
    }
}
