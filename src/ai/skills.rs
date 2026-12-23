//! Skills: written guides that any AI model follows when it picks and titles the clips.
//!
//! Same format as the Agent Skills found on GitHub: a folder with a `SKILL.md` (name and
//! description between `---`, then the steps in Markdown), in `<data>/skills`. They are
//! only text added to the question: nothing in them is ever run.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use crate::infra::fsx;

pub mod github;

/// The skills that come with the app.
pub const BASE_ID: &str = "viral-niche-benchmarks";
const BASE: &str = include_str!("skills/viral-niche-benchmarks.md");
pub const STREAMS_ID: &str = "clips-de-directos";
const STREAMS: &str = include_str!("skills/clips-de-directos.md");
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

/// Writes one of the app's own skills the first time.
pub fn install(dir: &Path, id: &str) -> Result<()> {
    let text = if id == STREAMS_ID { STREAMS } else { BASE };
    if !file(dir, id).exists() {
        fsx::atomic_write(&file(dir, id), text.as_bytes())?;
    }
    Ok(())
}

/// The lines of a skill that help to pick clips: the part that tells a program when to
/// load the skill only takes room from the rest.
fn useful(body: &str) -> Vec<&str> {
    let mut skipping = None;
    body.lines()
        .filter(|line| {
            let level = line.chars().take_while(|c| *c == '#').count();
            if level > 0 && skipping.is_none_or(|open| level <= open) {
                let title = line[level..].trim().to_lowercase();
                let when = ["cuándo usar", "cuando usar", "when to use"];
                skipping = when.iter().any(|w| title.starts_with(w)).then_some(level);
            }
            skipping.is_none() && !line.trim().is_empty()
        })
        .collect()
}

/// Shares `room` among texts: the short ones go whole and the long ones split the rest.
fn shares(lengths: &[usize], room: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..lengths.len()).collect();
    order.sort_by_key(|&i| lengths[i]);
    let (mut out, mut left) = (vec![0; lengths.len()], room);
    for (done, i) in order.into_iter().enumerate() {
        out[i] = lengths[i].min(left / (lengths.len() - done));
        left -= out[i];
    }
    out
}

/// Asks for a better version of a skill, from its text and what the user thought of clips.
pub fn improve_prompt(name: &str, body: &str, niche: &str, learned: Option<&str>) -> String {
    let niche = match niche.trim() {
        "" => String::new(),
        niche => format!("El canal es de: {niche}.\n"),
    };
    let learned = learned.unwrap_or("Todavía no hay opiniones de clips anteriores.");
    format!(
        "Mejora esta guía. La lee una IA que solo ve la transcripción de un video, para elegir \
         momentos, decidir dónde cortar y poner títulos. No puede ver la imagen ni buscar en internet.\n\
         {niche}\nGUÍA ACTUAL «{name}»:\n{body}\n{learned}\n\n\
         Escribe la guía completa de nuevo, en español:\n\
         - Conserva lo que el usuario ya pide; no lo contradigas ni lo quites.\n\
         - Convierte las opiniones en reglas generales: qué tienen en común los que sirvieron y qué \
         falló en los otros. No cites esos clips ni sus títulos.\n\
         - Reglas concretas y cortas, que se puedan comprobar leyendo el texto. Nada de cifras inventadas.\n\
         - Cinco apartados con ## : 1. Qué momentos buscar, 2. Dónde empezar, 3. Dónde terminar, \
         4. Cómo titularlo, 5. Qué dejar fuera. De 2 a 5 puntos en cada uno; menos de 300 palabras en total.\n\
         Responde solo con la guía."
    )
}

/// The skill in the answer of the AI, without what it says around it.
pub fn improved(answer: &str) -> Result<String> {
    // Some models think aloud first.
    let answer = answer.rsplit("</think>").next().unwrap_or(answer);
    let start = if answer.starts_with("## ") {
        Some(0)
    } else {
        answer.find("\n## ").map(|i| i + 1)
    };
    let text = start.map_or("", |i| &answer[i..]);
    let text = text.split("\n```").next().unwrap_or(text).trim();
    ensure!(
        text.matches("## ").count() >= 3 && text.len() < 8000,
        "La IA no escribió una guía completa. Prueba otra vez o elige otro modelo en «IA»"
    );
    Ok(text.to_string())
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
        let texts: Vec<Vec<&str>> = skills.iter().map(|s| useful(&s.body)).collect();
        let lengths: Vec<usize> = texts
            .iter()
            .map(|lines| lines.iter().map(|l| l.len() + 1).sum())
            .collect();
        let shares = shares(&lengths, max_chars);
        for ((skill, lines), mut left) in skills.iter().zip(texts).zip(shares) {
            out.push_str(&format!("\n### {}\n", skill.name));
            for line in lines {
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
        // Both fit whole in the question for a local model.
        let streams = parse(STREAMS_ID, STREAMS);
        assert_eq!(streams.name, STREAMS_ID);
        let guide = guide(&[skill, streams], "Minecraft con mods", 4800).unwrap();
        assert!(!guide.contains("Cuándo usarla") && guide.contains("## Pasos"));
        assert!(guide.contains("quédate con el que tenga mejor final"));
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
    fn the_answer_of_the_ai_is_cleaned() {
        let guide = "## 1. Uno\n- a\n\n## 2. Dos\n- b\n\n## 3. Tres\n- c";
        let wrapped =
            format!("<think>## x</think>Claro:\n```markdown\n{guide}\n```\nEspero que sirva");
        assert_eq!(improved(&wrapped).unwrap(), guide);
        assert_eq!(improved(guide).unwrap(), guide);
        assert!(improved("No puedo ayudarte").is_err());
    }

    #[test]
    fn short_skills_leave_their_room_to_the_long_ones() {
        assert_eq!(shares(&[100, 900, 5000], 3000), [100, 900, 2000]);
        assert_eq!(shares(&[5000, 5000], 3000), [1500, 1500]);
        assert!(shares(&[], 3000).is_empty());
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
