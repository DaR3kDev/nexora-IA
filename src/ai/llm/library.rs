//! The catalog of ollama.com: models that run on this computer, and the versions of each.
//! There is no public API for it, so its two public pages are read. If they change, the
//! list comes out empty and the installed models still work.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Result, ensure};
use nexora_ui::{FamilyItem, Fit, VersionItem};

use crate::infra::{diagnostics, download, fsx, home};
use crate::system::hardware::Hardware;

const SITE: &str = "https://ollama.com";

/// Memory (GB) to run models with.
#[derive(Debug, Clone, Copy)]
pub struct Room {
    pub vram: f64,
    pub ram: f64,
}

impl Room {
    pub fn of(hw: &Hardware) -> Self {
        let vram = hw.gpus.iter().filter(|g| !g.integrated);
        Self {
            vram: vram.filter_map(|g| g.vram_mb).max().unwrap_or(0) as f64 / 1024.0,
            ram: hw.ram_total_gb(),
        }
    }

    /// A model takes its file and some more for the conversation.
    fn fit(self, gigabytes: f64) -> Fit {
        let needed = gigabytes * 1.1 + 0.8;
        // The system and the app need their part of the RAM.
        let ram = (self.ram * 0.7 - 1.0).max(0.0);
        if needed <= self.vram {
            Fit::Gpu
        } else if needed <= self.vram.max(0.0) + ram {
            Fit::Slow
        } else {
            Fit::No
        }
    }
}

fn page(url: &str) -> Result<String> {
    // The header is what the page itself sends to ask for the next part of the list.
    let text = download::agent()
        .get(url)
        .header("HX-Request", "true")
        .call()?
        .body_mut()
        .read_to_string()?;
    Ok(text)
}

fn between<'a>(text: &'a str, from: &str, to: &str) -> Option<&'a str> {
    let start = text.find(from)? + from.len();
    let end = text[start..].find(to)?;
    Some(&text[start..start + end])
}

fn plain(html: &str) -> String {
    html.replace("&#39;", "'")
        .replace("&#34;", "\"")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// A name that is safe to put in an address and to give to Ollama.
fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.:/".contains(c))
}

fn read_families(html: &str) -> Vec<FamilyItem> {
    html.split("<a href=\"/library/")
        .skip(1)
        .filter_map(|part| {
            let part = part.split("</a>").next()?;
            let name = part.split('"').next().filter(|n| is_name(n))?;
            let has = |what: &str| part.contains(&format!(">{what}</span>"));
            // These do not write text.
            if has("embedding") || has("decision") {
                return None;
            }
            let about = between(part, "<p ", "</p>")
                .and_then(|p| p.split_once('>'))
                .map(|p| plain(p.1))
                .unwrap_or_default();
            Some(FamilyItem {
                name: name.into(),
                about,
                tools: has("tools"),
            })
        })
        .collect()
}

/// The catalog as it was read today, if it was.
pub fn saved() -> Option<Vec<FamilyItem>> {
    const A_DAY: Duration = Duration::from_secs(24 * 3600);
    let file = file();
    let age = file.metadata().ok()?.modified().ok()?.elapsed().ok()?;
    if age > A_DAY {
        return None;
    }
    let list: Vec<(String, String, bool)> =
        serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    Some(
        list.into_iter()
            .map(|(name, about, tools)| FamilyItem { name, about, tools })
            .collect(),
    )
}

pub fn save(list: &[FamilyItem]) {
    let list: Vec<_> = list.iter().map(|f| (&f.name, &f.about, f.tools)).collect();
    if let Err(e) = fsx::write_json(&file(), &list) {
        diagnostics::write(&format!("no se guardó el catálogo de Ollama: {e:#}"));
    }
}

fn file() -> PathBuf {
    home::dir().join("catalogo.json")
}

/// The whole catalog, page by page: `add` gets each one and says whether to go on.
pub fn all(mut add: impl FnMut(Vec<FamilyItem>) -> bool) -> Result<()> {
    /// Far more than there are today.
    const MOST: usize = 100;
    for number in 1..=MOST {
        let html = page(&format!("{SITE}/search?c=local&page={number}"))?;
        // The last thing on a page asks for the next one.
        let more = html.contains(&format!("page={}\"", number + 1));
        let families = read_families(&html);
        ensure!(number > 1 || !families.is_empty(), "la página cambió");
        if !add(families) || !more {
            break;
        }
    }
    Ok(())
}

fn read_versions(html: &str, room: Option<Room>) -> Vec<VersionItem> {
    html.split("<a href=\"/library/")
        .skip(1)
        .filter_map(|part| {
            let part = part.split("</a>").next()?;
            let id = part.split('"').next().filter(|n| is_name(n))?;
            // "38658790d3d7</span> • 37GB • 1M context window • Text, Image input • 5 days ago"
            let mut facts = part.split('•').map(str::trim).skip(1);
            let size = facts.next()?;
            let bytes = size
                .strip_suffix("GB")
                .and_then(|n| n.parse::<f64>().ok())
                .or_else(|| Some(size.strip_suffix("MB")?.parse::<f64>().ok()? / 1000.0))?;
            let context = facts.next()?.split(' ').next()?;
            Some(VersionItem {
                id: id.into(),
                gigabytes: bytes,
                context: context.into(),
                mlx: part.contains(">MLX</span>"),
                fit: room.map(|r| r.fit(bytes)),
            })
        })
        .collect()
}

/// Every version of a model.
pub fn versions(name: &str, room: Option<Room>) -> Result<Vec<VersionItem>> {
    ensure!(is_name(name), "Nombre de modelo no válido");
    let list = read_versions(&page(&format!("{SITE}/library/{name}/tags"))?, room);
    ensure!(
        !list.is_empty(),
        "Ollama no muestra versiones de {name} para descargar"
    );
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_catalog() {
        let html = r#"<a href="/library/qwen4" class="x"><h2 title="qwen4"><span >qwen4</span></h2>
            <span class="a">vision</span><span class="a">tools</span>
            <p class="mt-1">Qwen 4 is Alibaba&#39;s   newest</p></a>
          <a href="/library/embed" class="x"><span class="a">embedding</span><p class="b">x</p></a>
          <a href="/library/old" class="x"><p class="b">Old one</p></a>"#;
        let list = read_families(html);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "qwen4");
        assert_eq!(list[0].about, "Qwen 4 is Alibaba's newest");
        assert!(list[0].tools && !list[1].tools);
    }

    #[test]
    fn reads_the_versions_and_says_if_they_fit() {
        let row = |id: &str, facts: &str, extra: &str| {
            format!(
                r#"<a href="/library/{id}" class="md:hidden"><span>{id}</span>{extra}
                <span class="font-mono">38658790d3d7</span> • {facts}</a><a href="/library/{id}" class="block">{id}</a>"#
            )
        };
        let html = [
            row(
                "a:3b",
                "2.0GB  • 128K context window  • Text  • 2 years ago",
                "",
            ),
            row(
                "a:35b",
                "20GB  • 1M context window  • Text, Image  • 1 week ago",
                "<span class=\"b\">MLX</span>",
            ),
            row(
                "a:big",
                "114GB  • 1M context window  • Text  • 1 week ago",
                "",
            ),
            row(
                "a:tiny",
                "815MB  • 32K context window  • Text  • 1 week ago",
                "",
            ),
            row(
                "a:cloud",
                "-  • 128K context window  • Text  • 1 year ago",
                "",
            ),
        ]
        .concat();
        let room = Room {
            vram: 8.0,
            ram: 32.0,
        };
        let list = read_versions(&html, Some(room));
        let seen: Vec<_> = list.iter().map(|v| (v.id.as_str(), v.fit)).collect();
        assert_eq!(
            seen,
            [
                ("a:3b", Some(Fit::Gpu)),
                ("a:35b", Some(Fit::Slow)),
                ("a:big", Some(Fit::No)),
                ("a:tiny", Some(Fit::Gpu)),
            ]
        );
        assert!(list[1].mlx && !list[0].mlx);
        assert_eq!(list[1].context, "1M");
    }

    /// Uses the network.
    #[test]
    #[ignore]
    fn the_real_pages_can_be_read() {
        let mut names = Vec::new();
        all(|page| {
            names.extend(page.into_iter().map(|f| f.name));
            true
        })
        .unwrap();
        println!("{} modelos", names.len());
        assert!(names.len() > 100);
        for name in ["qwen4", "llama3.1", "gpt-oss"] {
            let list = versions(name, None).unwrap();
            println!("{name}: {} versiones", list.len());
            assert!(
                list.iter()
                    .all(|v| v.id.starts_with(name) && v.gigabytes > 0.1)
            );
        }
    }
}
