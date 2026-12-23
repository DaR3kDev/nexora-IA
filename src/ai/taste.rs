//! What the user thought of the clips already made. The latest answers go as examples in
//! every question to the AI, so that it picks more of what works: the model itself is
//! never trained, and this works the same with a local one and in the cloud.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::infra::fsx;

/// Answers kept; the oldest ones go first.
const KEEP: usize = 80;
/// Letters of what is said in each example.
const EXCERPT: usize = 180;
/// Examples of each kind in a question.
const SHOWN: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Verdict {
    Good,
    Boring,
    Unclear,
    /// The moment was good, but not where it was cut.
    BadCut,
    BadTitle,
    /// No reason given.
    Bad,
    /// Taken out, or brought back, before cutting.
    Removed,
    Chosen,
}

impl Verdict {
    fn is_good(self) -> bool {
        matches!(self, Self::Good | Self::Chosen)
    }

    /// From the buttons of the window: whether it is useful and why not.
    pub fn new(liked: bool, reason: Option<usize>) -> Self {
        match (liked, reason) {
            (true, _) => Self::Good,
            (_, Some(0)) => Self::Boring,
            (_, Some(1)) => Self::Unclear,
            (_, Some(2)) => Self::BadCut,
            (_, Some(3)) => Self::BadTitle,
            _ => Self::Bad,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Good => "SÍ le sirvió",
            Self::Boring => "NO le sirvió, es aburrido",
            Self::Unclear => "NO le sirvió, no se entiende sin ver el resto",
            Self::BadCut => "Buen momento, pero mal cortado (empieza o termina donde no debe)",
            Self::BadTitle => "Buen momento, pero con mal título",
            Self::Bad => "NO le sirvió",
            Self::Removed => "NO lo quiso, lo quitó antes de cortarlo",
            Self::Chosen => "SÍ lo quiso, aunque la IA lo había descartado",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Example {
    pub clip: PathBuf,
    pub title: String,
    /// What is said in it.
    pub text: String,
    pub niche: String,
    pub verdict: Verdict,
}

/// Every answer, from the oldest to the newest.
pub fn load(file: &Path) -> Vec<Example> {
    std::fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Saves the answer about a clip in place of the one it had; `None` takes it back.
pub fn answer(file: &Path, clip: &Path, example: Option<Example>) -> Result<Vec<Example>> {
    let mut all = load(file);
    all.retain(|e| e.clip != clip);
    all.extend(example);
    keep(file, all)
}

/// Adds what the user did with the moments of a video, in place of what they did before.
pub fn add(file: &Path, new: Vec<Example>) -> Result<Vec<Example>> {
    let mut all = load(file);
    all.retain(|e| new.iter().all(|n| n.clip != e.clip));
    all.extend(new);
    keep(file, all)
}

fn keep(file: &Path, mut all: Vec<Example>) -> Result<Vec<Example>> {
    let old = all.len().saturating_sub(KEEP);
    all.drain(..old);
    fsx::write_json(file, &all)?;
    Ok(all)
}

/// How many were useful and how many were not.
pub fn count(all: &[Example]) -> (usize, usize) {
    let good = all.iter().filter(|e| e.verdict.is_good()).count();
    (good, all.len() - good)
}

/// Useful clips and rejected ones, as two lists to compare with. `None` until there are a
/// few of each: with less, anything would look like one of them.
pub fn groups(all: &[Example], niche: &str) -> Option<(String, String)> {
    const LEAST: usize = 2;
    let list = |good: bool| {
        // A bad cut or title says nothing against the moment.
        let picked = newest(all, niche, |v| match v {
            Verdict::Good | Verdict::Chosen => good,
            Verdict::Boring | Verdict::Unclear | Verdict::Bad | Verdict::Removed => !good,
            Verdict::BadCut | Verdict::BadTitle => false,
        });
        (picked.len() >= LEAST).then(|| {
            picked
                .iter()
                .map(|e| format!("- «{}»: {}…\n", e.title, excerpt(e)))
                .collect::<String>()
        })
    };
    Some((list(true)?, list(false)?))
}

fn excerpt(example: &Example) -> String {
    example.text.chars().take(EXCERPT).collect()
}

/// The answers to show of one kind: the same niche first, then the newest.
fn newest<'a>(all: &'a [Example], niche: &str, kind: impl Fn(Verdict) -> bool) -> Vec<&'a Example> {
    let niche = niche.trim().to_lowercase();
    let mut list: Vec<&Example> = all.iter().rev().filter(|e| kind(e.verdict)).collect();
    list.sort_by_key(|e| e.niche.trim().to_lowercase() != niche);
    list.truncate(SHOWN);
    list
}

/// The answers as text for a question, in at most about `max_chars` bytes: the same
/// niche first, then the newest, as many good as bad. `None` if there are none.
pub fn guide(all: &[Example], niche: &str, max_chars: usize) -> Option<String> {
    let good = newest(all, niche, Verdict::is_good);
    let bad = newest(all, niche, |v| !v.is_good());
    let mut lines = String::new();
    'examples: for n in 0..good.len().max(bad.len()) {
        for e in [good.get(n), bad.get(n)].into_iter().flatten() {
            let text = excerpt(e);
            let line = format!("- {}: «{}». Se dice: {text}…\n", e.verdict.label(), e.title);
            if lines.len() + line.len() > max_chars {
                break 'examples;
            }
            lines.push_str(&line);
        }
    }
    (!lines.is_empty()).then(|| {
        format!(
            "\nLo que este usuario opinó de clips anteriores. Aprende qué tipo de momento le sirve y \
             busca otros parecidos; no copies sus títulos ni los confundas con este video:\n{lines}"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(name: &str, niche: &str, verdict: Verdict) -> Example {
        Example {
            clip: name.into(),
            title: name.into(),
            text: "algo que se dice ".repeat(40),
            niche: niche.into(),
            verdict,
        }
    }

    #[test]
    fn answers_replace_each_other_and_can_be_taken_back() {
        let dir = std::env::temp_dir().join(format!("nexora-taste-{}", std::process::id()));
        let file = dir.join("gustos.json");
        let clip = Path::new("a");
        answer(&file, clip, Some(example("a", "", Verdict::Good))).unwrap();
        let all = answer(&file, clip, Some(example("a", "", Verdict::Boring))).unwrap();
        assert_eq!(count(&all), (0, 1));
        assert_eq!(load(&file), all);
        assert!(answer(&file, clip, None).unwrap().is_empty());
        let many: Vec<Example> = (0..KEEP + 5)
            .map(|n| example(&n.to_string(), "", Verdict::Good))
            .collect();
        fsx::write_json(&file, &many).unwrap();
        let all = answer(&file, clip, None).unwrap();
        assert_eq!((all.len(), all[0].title.as_str()), (KEEP, "5"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_question_has_both_kinds_and_the_niche_first() {
        let mut all = vec![
            example("viejo del nicho", "GTA", Verdict::Good),
            example("corte", "gta ", Verdict::BadCut),
        ];
        all.extend((0..20).map(|n| example(&format!("otro {n}"), "Charla", Verdict::Good)));
        let text = guide(&all, "GTA", 1400).unwrap();
        assert!(text.contains("viejo del nicho") && text.contains("mal cortado"));
        assert!(text.contains("otro 19") && !text.contains("otro 0»"));
        assert!(text.len() < 1700);
        assert!(guide(&[], "GTA", 1400).is_none());
        // A bad cut is not a rejected kind of moment.
        assert!(groups(&all, "GTA").is_none());
        all.push(example("gritos", "", Verdict::Boring));
        all.push(example("saludo", "", Verdict::Bad));
        let (good, bad) = groups(&all, "GTA").unwrap();
        assert!(good.starts_with("- «viejo del nicho»"));
        assert!(bad.contains("gritos") && bad.contains("saludo") && !bad.contains("corte"));
    }
}
