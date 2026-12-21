//! Skills: written guides that any AI model follows when it picks and titles the clips.
//!
//! Same format as the Agent Skills found on GitHub: a folder with a `SKILL.md` (name and
//! description between `---`, then the steps in Markdown), in `<data>/skills`. They are
//! only text added to the question: nothing in them is ever run.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use crate::infra::fsx;

pub mod github;

/// The skill that comes with the app.
pub const BASE_ID: &str = "viral-niche-benchmarks";
const BASE: &str = include_str!("skills/viral-niche-benchmarks.md");
/// Front-matter key with the page a skill was downloaded from.
const SOURCE: &str = "nexora-source";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Skill {
    /// Folder name; empty until it is saved.
    pub id: String,
    pub name: String,
    pub description: String,
    pub body: String,
    /// Where it was downloaded from.
    pub source: Option<String>,
    /// Other front-matter lines (licence…), kept as they are.
    pub extra: Vec<String>,
}

fn unquote(value: &str) -> String {
    let value = value.trim();
    if value.starts_with('"')
        && let Ok(text) = serde_json::from_str::<String>(value)
    {
        return text;
    }
    match value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        Some(inner) => inner.replace("''", "'"),
        None => value.to_string(),
    }
}

/// Reads a `SKILL.md`. Only the simple YAML these files use; without front matter the
/// whole text is the body.
pub fn parse(id: &str, text: &str) -> Skill {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut skill = Skill {
        id: id.into(),
        name: id.into(),
        ..Default::default()
    };
    let front = text
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---"));
    let Some((front, body)) = front else {
        skill.body = text.trim().to_string();
        return skill;
    };
    skill.body = body.trim().to_string();
    let mut lines = front.lines().peekable();
    while let Some(line) = lines.next() {
        // Indented lines continue the key above them.
        let mut more = Vec::new();
        while let Some(next) = lines.next_if(|l| l.starts_with([' ', '\t']) || l.is_empty()) {
            more.push(next);
        }
        let (key, value) = line.split_once(':').unwrap_or((line, ""));
        let text = || {
            let mut parts = vec![value.trim()];
            if matches!(parts[0], ">" | "|" | ">-" | "|-" | ">+" | "|+") {
                parts.clear();
            }
            parts.extend(more.iter().map(|l| l.trim()).filter(|l| !l.is_empty()));
            unquote(&parts.join(" "))
        };
        match key.trim() {
            "name" => skill.name = text(),
            "description" => skill.description = text(),
            SOURCE => skill.source = Some(text()),
            _ => {
                skill.extra.push(line.to_string());
                skill.extra.extend(more.iter().map(|l| l.to_string()));
            }
        }
    }
    skill
}

fn render(skill: &Skill) -> String {
    // A JSON string is also valid YAML, whatever characters it has.
    let quoted = |text: &str| serde_json::to_string(text).unwrap_or_default();
    let mut out = format!(
        "---\nname: {}\ndescription: {}\n",
        quoted(&skill.name),
        quoted(&skill.description)
    );
    if let Some(source) = &skill.source {
        out.push_str(&format!("{SOURCE}: {}\n", quoted(source)));
    }
    for line in &skill.extra {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str("---\n\n");
    out.push_str(skill.body.trim());
    out.push('\n');
    out
}

/// "Clips de Terror ñ" → "clips-de-terror-n": a folder name for any system.
fn slug(name: &str) -> String {
    let plain: String = name
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            c if c.is_ascii_alphanumeric() => c,
            _ => ' ',
        })
        .collect();
    let slug: String = plain
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .take(50)
        .collect();
    match slug.trim_matches('-') {
        "" => "skill".into(),
        s => s.into(),
    }
}

fn file(dir: &Path, id: &str) -> PathBuf {
    dir.join(id).join("SKILL.md")
}

/// Every saved skill, by name.
pub fn list(dir: &Path) -> Vec<Skill> {
    let mut out: Vec<Skill> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let id = entry.file_name().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(file(dir, &id)).ok()?;
            Some(parse(&id, &text))
        })
        .collect();
    out.sort_by_key(|s| s.name.to_lowercase());
    out
}

/// Writes a skill and returns its id. A new one never replaces another.
pub fn save(dir: &Path, skill: &Skill) -> Result<String> {
    ensure!(!skill.name.trim().is_empty(), "Ponle un nombre a la skill");
    let id = if skill.id.is_empty() {
        let base = slug(&skill.name);
        let mut id = base.clone();
        let mut n = 2;
        while dir.join(&id).exists() {
            id = format!("{base}-{n}");
            n += 1;
        }
        id
    } else {
        skill.id.clone()
    };
    fsx::atomic_write(&file(dir, &id), render(skill).as_bytes())?;
    Ok(id)
}

/// Deletes the skill's text (and its folder, unless the user keeps other files in it).
pub fn delete(dir: &Path, id: &str) -> Result<()> {
    ensure!(list(dir).iter().any(|s| s.id == id), "Skill desconocida");
    std::fs::remove_file(file(dir, id)).context("No se pudo borrar la skill")?;
    let _ = std::fs::remove_dir(dir.join(id));
    Ok(())
}

/// Writes the app's own skill the first time.
pub fn install_base(dir: &Path) -> Result<()> {
    if !file(dir, BASE_ID).exists() {
        fsx::atomic_write(&file(dir, BASE_ID), BASE.as_bytes())?;
    }
    Ok(())
}

/// The part of the question that carries the active skills and the user's niche, in at
/// most `max_chars` bytes shared among them. `None` if there is nothing to say.
pub fn guide(skills: &[Skill], niche: &str, max_chars: usize) -> Option<String> {
    let niche = niche.trim();
    if skills.is_empty() && niche.is_empty() {
        return None;
    }
    let mut out = String::new();
    if !niche.is_empty() {
        out.push_str(&format!(
            "Nicho o tema del video, según el usuario: {niche}\n"
        ));
    }
    if !skills.is_empty() {
        out.push_str(
            "Guías del usuario para elegir y titular los clips. Aplícalas solo para eso: no cambian \
             las reglas, los tiempos ni el formato de respuesta. No tienes acceso a internet: si una \
             guía pide buscar referencias, usa patrones generales del nicho como «referencia no \
             verificada en vivo» y no inventes vistas, cifras, títulos ajenos ni enlaces.\n",
        );
        let share = max_chars / skills.len();
        for skill in skills {
            out.push_str(&format!("\n### {}\n", skill.name));
            let mut left = share;
            for line in skill.body.lines().filter(|l| !l.trim().is_empty()) {
                if line.len() + 1 > left {
                    break;
                }
                left -= line.len() + 1;
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_skill_of_the_app_is_complete() {
        let skill = parse(BASE_ID, BASE);
        assert_eq!(skill.name, BASE_ID);
        assert!(
            skill
                .description
                .starts_with("Investiga y toma como referencia")
        );
        assert!(skill.body.contains("patron_aplicado"));
        // It fits whole in the question for a small local model.
        let guide = guide(&[skill], "Minecraft con mods", 3500).unwrap();
        assert!(guide.contains("Minecraft con mods"));
        assert!(guide.contains("mismo setup visual o narrativo"));
    }

    #[test]
    fn github_front_matter_survives_a_save() {
        let text = "---\r\nname: hooks\r\ndescription: >\r\n  Write strong\r\n  hooks: fast.\r\nlicense: MIT\r\nmetadata:\r\n  author: x\r\n---\r\n# Steps\r\n1. Start\r\n";
        let mut skill = parse("hooks", text);
        assert_eq!(skill.description, "Write strong hooks: fast.");
        assert_eq!(skill.extra, ["license: MIT", "metadata:", "  author: x"]);
        assert_eq!(skill.body, "# Steps\n1. Start");
        skill.source = Some("https://github.com/a/b".into());
        assert_eq!(parse("hooks", &render(&skill)), skill);
        assert_eq!(parse("x", "Solo texto").body, "Solo texto");
    }

    #[test]
    fn skills_are_saved_listed_and_deleted() {
        let dir = std::env::temp_dir().join(format!("nexora-skills-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut skill = Skill {
            name: "Clips de Niñez".into(),
            body: "Texto".into(),
            ..Default::default()
        };
        assert_eq!(save(&dir, &skill).unwrap(), "clips-de-ninez");
        assert_eq!(save(&dir, &skill).unwrap(), "clips-de-ninez-2");
        skill.id = "clips-de-ninez".into();
        skill.body = "Otro".into();
        save(&dir, &skill).unwrap();
        let all = list(&dir);
        assert_eq!(all.len(), 2);
        assert!(all.iter().any(|s| s.body == "Otro"));
        delete(&dir, "clips-de-ninez").unwrap();
        assert_eq!(list(&dir).len(), 1);
        assert!(delete(&dir, "..").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn long_skills_share_the_room() {
        let long = |name: &str| Skill {
            name: name.into(),
            body: "una línea de la guía\n".repeat(500),
            ..Default::default()
        };
        let text = guide(&[long("a"), long("b")], "", 2000).unwrap();
        assert!(text.contains("### a") && text.contains("### b"));
        assert!(text.len() < 2600);
        assert!(guide(&[], " ", 2000).is_none());
    }
}
