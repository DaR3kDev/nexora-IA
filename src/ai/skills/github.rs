//! Finds skills in public GitHub repositories and downloads their `SKILL.md`. Without an
//! account GitHub allows about 10 searches a minute. Scripts and other files of a skill
//! are never downloaded: Nexora only uses the text.

use std::io::Read;

use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;

use super::{Skill, parse};
use crate::infra::download::{self, encode};

/// Topics that authors put on repositories with skills.
const TOPICS: [&str; 2] = ["claude-skills", "agent-skills"];
const MAX_REPOS: usize = 30;
const MAX_SKILLS: usize = 200;
/// A guide longer than this would not fit in any model anyway.
const MAX_BYTES: u64 = 128 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Repository {
    /// "owner/name".
    pub name: String,
    pub description: String,
    pub stars: u64,
}

/// A `SKILL.md` inside a repository.
#[derive(Debug, Clone, PartialEq)]
pub struct Remote {
    pub repository: String,
    pub path: String,
    pub name: String,
}

/// "https://github.com/owner/name/tree/main/x", "owner/name" → "owner/name".
pub fn repository(text: &str) -> Option<String> {
    let text = text.trim();
    let rest = ["https://", "http://"]
        .iter()
        .find_map(|p| text.strip_prefix(p))
        .unwrap_or(text);
    let rest = rest
        .strip_prefix("www.")
        .unwrap_or(rest)
        .strip_prefix("github.com/")
        .unwrap_or(rest);
    let mut parts = rest.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    let name = name.strip_suffix(".git").unwrap_or(name);
    let valid = |s: &str| {
        !s.is_empty()
            && !s.starts_with('.')
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (valid(owner) && valid(name)).then(|| format!("{owner}/{name}"))
}

fn get(url: &str) -> Result<Value> {
    let response = download::agent()
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .call();
    match response {
        Ok(mut response) => Ok(response
            .body_mut()
            .with_config()
            .limit(32 * 1024 * 1024)
            .read_json()?),
        Err(ureq::Error::StatusCode(403 | 429)) => {
            bail!("GitHub limita las búsquedas sin cuenta. Espera un minuto y prueba otra vez")
        }
        Err(ureq::Error::StatusCode(404)) => {
            bail!("Ese repositorio no existe o es privado")
        }
        Err(e) => Err(e).context("No se pudo consultar GitHub. Revisa tu conexión"),
    }
}

fn repositories(answer: &Value) -> Vec<Repository> {
    answer["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            Some(Repository {
                name: repository(r["full_name"].as_str()?)?,
                description: r["description"].as_str().unwrap_or_default().into(),
                stars: r["stargazers_count"].as_u64().unwrap_or_default(),
            })
        })
        .collect()
}

/// Repositories with skills about something, the most starred first.
pub fn search(words: &str) -> Result<Vec<Repository>> {
    let mut found: Vec<Repository> = Vec::new();
    for topic in TOPICS {
        let query = encode(&format!("{} topic:{topic}", words.trim()));
        let answer = get(&format!(
            "https://api.github.com/search/repositories?per_page={MAX_REPOS}&sort=stars&q={query}"
        ))?;
        for repo in repositories(&answer) {
            if found.iter().all(|r| r.name != repo.name) {
                found.push(repo);
            }
        }
    }
    found.sort_by_key(|r| std::cmp::Reverse(r.stars));
    found.truncate(MAX_REPOS);
    Ok(found)
}

fn skills_in(repository: &str, tree: &Value) -> Vec<Remote> {
    tree["tree"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f["path"].as_str())
        .filter_map(|path| {
            let (folder, file) = path.rsplit_once('/').unwrap_or(("", path));
            if !file.eq_ignore_ascii_case("SKILL.md") {
                return None;
            }
            // At the root, the repository itself is the skill.
            let name = match folder.rsplit('/').next() {
                Some(name) if !name.is_empty() => name,
                _ => repository.split('/').next_back()?,
            };
            Some(Remote {
                repository: repository.into(),
                path: path.into(),
                name: name.into(),
            })
        })
        .take(MAX_SKILLS)
        .collect()
}

/// The skills inside a repository.
pub fn list(repository: &str) -> Result<Vec<Remote>> {
    let tree = get(&format!(
        "https://api.github.com/repos/{repository}/git/trees/HEAD?recursive=1"
    ))?;
    Ok(skills_in(repository, &tree))
}

/// The text of a skill, not saved yet.
pub fn fetch(remote: &Remote) -> Result<Skill> {
    let path: Vec<String> = remote.path.split('/').map(encode).collect();
    let path = path.join("/");
    let response = download::agent()
        .get(format!(
            "https://raw.githubusercontent.com/{}/HEAD/{path}",
            remote.repository
        ))
        .call()
        .context("No se pudo descargar la skill")?;
    let mut bytes = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_BYTES,
        "Esa skill es demasiado grande"
    );
    let text = String::from_utf8(bytes).context("Esa skill no es un archivo de texto")?;
    let mut skill = parse(&remote.name, &text);
    skill.id.clear();
    skill.source = Some(format!(
        "https://github.com/{}/blob/HEAD/{path}",
        remote.repository
    ));
    ensure!(!skill.body.is_empty(), "Esa skill está vacía");
    Ok(skill)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn repositories_are_read_from_names_and_links() {
        let expected = Some("anthropics/skills".to_string());
        assert_eq!(repository("anthropics/skills"), expected);
        assert_eq!(
            repository(" https://github.com/anthropics/skills/tree/main/x "),
            expected
        );
        assert_eq!(repository("github.com/anthropics/skills.git"), expected);
        assert_eq!(repository("clips virales"), None);
        assert_eq!(repository("../x"), None);
        assert_eq!(repository("a/b?c=d"), None);
        assert_eq!(encode("año x"), "a%C3%B1o%20x");
    }

    #[test]
    fn skills_are_found_in_the_file_list() {
        let tree = json!({"tree": [
            {"path": "README.md"}, {"path": "skills/hooks/SKILL.md"},
            {"path": "skills/hooks/run.py"}, {"path": "SKILL.md"}
        ]});
        let names: Vec<String> = skills_in("me/clips", &tree)
            .into_iter()
            .map(|s| s.name)
            .collect();
        assert_eq!(names, ["hooks", "clips"]);
    }

    #[test]
    #[ignore = "needs internet"]
    fn real_github() {
        assert!(!search("video").unwrap().is_empty());
        let skills = list("anthropics/skills").unwrap();
        assert!(!skills.is_empty());
        let skill = fetch(&skills[0]).unwrap();
        println!(
            "{} de {:?}: {}",
            skill.name, skill.source, skill.description
        );
        assert!(!skill.description.is_empty());
    }
}
