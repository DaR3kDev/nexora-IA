//! How good each moment is. The AI that picked them always finds something in every block,
//! so a second question compares them side by side; how loud each one is tells what the
//! text cannot: shouts, laughter, a crowd.

use serde_json::{Map, Value};

use super::Moment;
use crate::ai::whisper::Segment;

/// Letters of each moment shown to the AI: its beginning and its end.
const EXCERPT: usize = 700;
/// Share of the loudness in the final score.
const LOUDNESS: f64 = 0.3;
/// Share of what the user's guides ask for in the score of the AI.
const ASKED: f64 = 0.33;
/// Share of how much a moment resembles the clips that were useful to the user.
const TASTE: f64 = 0.4;

/// Which of the moments become clips, for each video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// The good ones, more in longer videos.
    Best,
    Top(usize),
    All,
}

impl Keep {
    /// Position in the options of the window.
    pub fn from_index(index: usize) -> Self {
        match index {
            0 => Self::Best,
            1 => Self::Top(5),
            2 => Self::Top(10),
            _ => Self::All,
        }
    }
}

/// What is said in a moment, cut in the middle if it is long.
fn excerpt(moment: &Moment, segments: &[Segment]) -> String {
    let text = segments
        .iter()
        .filter(|s| s.end > moment.start && s.start < moment.end && !s.game)
        .map(|s| s.text.trim())
        .collect::<Vec<_>>()
        .join(" ");
    let letters: Vec<char> = text.chars().collect();
    if letters.len() <= EXCERPT {
        return text;
    }
    let half = EXCERPT / 2;
    let start: String = letters[..half].iter().collect();
    let end: String = letters[letters.len() - half..].iter().collect();
    format!("{start} […] {end}")
}

/// How many moments fit in one question.
pub fn batch(max_chars: usize) -> usize {
    (max_chars / (EXCERPT + 150)).clamp(2, 10)
}

pub fn prompt(
    moments: &[Moment],
    segments: &[Segment],
    niche: &str,
    guide: Option<&str>,
) -> String {
    let list: String = moments
        .iter()
        .enumerate()
        .map(|(i, m)| {
            format!(
                "CLIP {} ({:.0} segundos): {}\n\n",
                i + 1,
                m.end - m.start,
                excerpt(m, segments)
            )
        })
        .collect();
    let niche = match niche.trim() {
        "" => String::new(),
        niche => format!("Los videos son de: {niche}.\n"),
    };
    // What the user asks for has a mark of its own: mixed with the others it is forgotten.
    let (guide, taste, example) = match guide {
        Some(guide) => (
            format!("Lo que pide el dueño del canal:\n{guide}\nFin de lo que pide.\n\n"),
            "\n- \"gusto\": ¿es lo que piden las guías del dueño? 0 = es lo que pide dejar fuera; 10 = justo lo que busca.",
            ", \"gusto\": 4",
        ),
        None => (String::new(), "", ""),
    };
    format!(
        r#"{guide}Eres un editor muy exigente de TikTok, Reels y Shorts. Compara estos {n} clips y califica cada uno. {niche}Lo normal en un directo es relleno: la mayoría merece notas bajas y muy pocos pasan de 7.

Notas de 0 a 10 para cada clip:
- "gancho": ¿los primeros segundos hacen que alguien deje de deslizar? 0 = saludo, silencio o charla suelta; 10 = imposible no seguir viendo.
- "emocion": ¿hay risa, sorpresa, tensión, pelea, triunfo o una historia con final? 0 = no pasa nada; 10 = lo compartirías.
- "claro": ¿lo entiende alguien que no vio el resto? 0 = no se sabe de qué hablan; 10 = se entiende solo.{taste}

Usa notas distintas para clips distintos. Responde ÚNICAMENTE con un JSON válido, con los {n} clips:
{{"notas": [{{"clip": 1, "gancho": 2, "emocion": 3, "claro": 5{example}}}]}}

{list}"#,
        n = moments.len(),
    )
}

/// Score from 0 to 100 of each of the `count` moments; `None` where the AI said nothing.
pub fn read(items: &[Map<String, Value>], count: usize) -> Vec<Option<u8>> {
    let mut out = vec![None; count];
    let number = |item: &Map<String, Value>, key: &str| {
        let value = item.get(key)?;
        let value = value
            .as_f64()
            .or_else(|| value.as_str()?.trim().parse().ok())?;
        Some(value.clamp(0.0, 10.0))
    };
    for item in items {
        let clip = item.get("clip").and_then(|v| {
            v.as_u64()
                .or_else(|| v.as_str()?.trim().parse::<u64>().ok())
        });
        let parts = (
            number(item, "gancho"),
            number(item, "emocion"),
            number(item, "claro"),
        );
        if let (Some(clip), (Some(hook), Some(emotion), Some(clear))) = (clip, parts)
            && let Some(slot) = (clip as usize).checked_sub(1).and_then(|i| out.get_mut(i))
        {
            let score = hook * 3.5 + emotion * 4.0 + clear * 2.5;
            // When the user has written what they want, how close it is also counts.
            let score = number(item, "gusto")
                .map_or(score, |taste| score * (1.0 - ASKED) + taste * 10.0 * ASKED);
            *slot = Some(score.round() as u8);
        }
    }
    out
}

/// The score of the AI together with the loudness (both from 0 to 100).
pub fn combine(ai: Option<u8>, loudness: Option<f64>) -> Option<u8> {
    let ai = f64::from(ai?);
    let score = loudness.map_or(ai, |l| ai * (1.0 - LOUDNESS) + l * LOUDNESS);
    Some(score.round() as u8)
}

/// Asks what the moments resemble more: the clips that were useful to the user or the ones
/// that were not. A question of its own, because a small model forgets it among others.
pub fn taste_prompt(moments: &[Moment], segments: &[Segment], good: &str, bad: &str) -> String {
    let list: String = moments
        .iter()
        .enumerate()
        .map(|(i, m)| format!("CLIP {}: {}\n\n", i + 1, excerpt(m, segments)))
        .collect();
    format!(
        r#"El dueño de un canal ya dijo qué clips le sirven y cuáles no.

GRUPO A, los que SÍ le sirven:
{good}
GRUPO B, los que NO le sirven:
{bad}
Fíjate en qué tipo de contenido es cada grupo (anécdota, debate, broma, gritos, repeticiones, saludos…), no en el tema ni en las palabras.
Para cada uno de estos {n} clips nuevos di primero, en pocas palabras, qué "tipo" de contenido es; después a qué "grupo" se parece más, "A" o "B"; y la "seguridad" de 0 a 10.

{list}Responde ÚNICAMENTE con un JSON válido, con los {n} clips:
{{"parecido": [{{"clip": 1, "tipo": "…", "grupo": "B", "seguridad": 6}}]}}
"#,
        n = moments.len(),
    )
}

/// From 0 (like the rejected ones) to 100 (like the useful ones), for each moment.
pub fn read_taste(items: &[Map<String, Value>], count: usize) -> Vec<Option<u8>> {
    let mut out = vec![None; count];
    let number = |item: &Map<String, Value>, key: &str| {
        let value = item.get(key)?;
        value
            .as_f64()
            .or_else(|| value.as_str()?.trim().parse().ok())
    };
    for item in items {
        let group = item.get("grupo").and_then(Value::as_str).map(str::trim);
        let side = match group {
            Some("A" | "a") => 1.0,
            Some("B" | "b") => -1.0,
            _ => continue,
        };
        let sure = number(item, "seguridad").unwrap_or(5.0).clamp(0.0, 10.0);
        if let Some(clip) = number(item, "clip")
            && let Some(slot) = (clip as usize).checked_sub(1).and_then(|i| out.get_mut(i))
        {
            *slot = Some((50.0 + side * sure * 5.0) as u8);
        }
    }
    out
}

/// The score of a moment together with what the user likes (both from 0 to 100).
pub fn with_taste(score: Option<u8>, taste: Option<u8>) -> Option<u8> {
    let score = f64::from(score?);
    let score = taste.map_or(score, |t| score * (1.0 - TASTE) + f64::from(t) * TASTE);
    Some(score.round() as u8)
}

/// Separates the moments that become clips from the rest; both stay in order of time.
pub fn choose(moments: Vec<Moment>, keep: Keep, video_secs: f64) -> (Vec<Moment>, Vec<Moment>) {
    /// Of the best moment of the video: below it, a clip is filler.
    const SHARE: f64 = 0.7;
    const PER_HOUR: f64 = 6.0;
    let mut scores: Vec<u8> = moments.iter().filter_map(|m| m.score).collect();
    // Without scores there is no way to tell which are better.
    if keep == Keep::All || scores.is_empty() {
        return (moments, Vec::new());
    }
    scores.sort_by(|a, b| b.cmp(a));
    let (count, least) = match keep {
        Keep::Top(count) => (count, 0.0),
        _ => (
            ((video_secs / 3600.0 * PER_HOUR).ceil() as usize).max(3),
            f64::from(scores[0]) * SHARE,
        ),
    };
    let mut order: Vec<usize> = (0..moments.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(moments[i].score));
    let mut kept = vec![false; moments.len()];
    for &i in order.iter().take(count) {
        kept[i] = f64::from(moments[i].score.unwrap_or(0)) >= least;
    }
    let mut kept = kept.into_iter();
    moments
        .into_iter()
        .partition(|_| kept.next().unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::moments::extract_json_array;

    #[test]
    fn what_the_user_rejects_goes_down() {
        let answer = r#"{"parecido": [{"clip": 1, "tipo": "gritos", "grupo": "B", "seguridad": 9},
            {"clip": "2", "grupo": "a", "seguridad": "8"}, {"clip": 3, "grupo": "?"}]}"#;
        let taste = read_taste(&extract_json_array(answer), 3);
        assert_eq!(taste, [Some(5), Some(90), None]);
        assert_eq!(with_taste(Some(54), taste[0]), Some(34));
        assert_eq!(with_taste(Some(30), taste[1]), Some(54));
        assert_eq!(with_taste(Some(40), taste[2]), Some(40));
        assert_eq!(with_taste(None, taste[1]), None);
    }

    fn moment(start: f64, score: Option<u8>) -> Moment {
        Moment {
            start,
            end: start + 30.0,
            title: "Clip".into(),
            score,
            notes: Default::default(),
        }
    }

    #[test]
    fn reads_the_scores_of_the_ai() {
        let items = extract_json_array(
            r#"{"notas":[{"clip":2,"gancho":10,"emocion":10,"claro":10},{"clip":"1","gancho":"4","emocion":0,"claro":2},{"clip":9,"gancho":1,"emocion":1,"claro":1},{"clip":3,"gancho":5}]}"#,
        );
        assert_eq!(read(&items, 3), [Some(19), Some(100), None]);
    }

    #[test]
    fn loudness_moves_the_score_a_little() {
        assert_eq!(combine(Some(50), None), Some(50));
        assert_eq!(combine(Some(50), Some(100.0)), Some(65));
        assert_eq!(combine(Some(50), Some(0.0)), Some(35));
        assert_eq!(combine(None, Some(100.0)), None);
    }

    #[test]
    fn keeps_the_best_in_order_of_time() {
        let scores = [30, 80, 20, 60, 75, 58, 79, 57];
        let list: Vec<Moment> = (0..8)
            .map(|i| moment(i as f64 * 100.0, Some(scores[i])))
            .collect();
        let kept = |keep, secs| -> Vec<u8> {
            let (kept, rest) = choose(list.clone(), keep, secs);
            assert_eq!(kept.len() + rest.len(), 8);
            kept.iter().filter_map(|m| m.score).collect()
        };
        assert_eq!(kept(Keep::Best, 600.0), [80, 75, 79]);
        // Six fit in an hour; those far from the best one are left out.
        assert_eq!(kept(Keep::Best, 3600.0), [80, 60, 75, 58, 79, 57]);
        assert_eq!(kept(Keep::Top(5), 600.0), [80, 60, 75, 58, 79]);
        assert_eq!(kept(Keep::All, 600.0).len(), 8);
        // The AI gave no scores: nothing is thrown away.
        let blind = vec![moment(0.0, None); 5];
        assert_eq!(choose(blind, Keep::Best, 600.0).0.len(), 5);
    }

    #[test]
    fn long_moments_show_their_beginning_and_end() {
        let segments: Vec<Segment> = (0..30)
            .map(|i| Segment {
                start: i as f64,
                end: i as f64 + 1.0,
                text: format!("frase número {i} con ñ y más texto para llenar"),
                ..Default::default()
            })
            .collect();
        let text = excerpt(&moment(0.0, None), &segments);
        assert!(text.starts_with("frase número 0 ") && text.contains("[…]"));
        assert!(text.contains("número 29"));
        assert!(text.chars().count() < EXCERPT + 10);
    }
}
