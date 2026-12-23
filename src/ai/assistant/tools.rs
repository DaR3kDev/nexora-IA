//! The assistant's tools: what the agent can do in the app. Each one does exactly what a
//! button does (through the `studio` and `setup` functions).

use std::path::{Path, PathBuf};

use nexora_ui::Ui;
use strands::{ToolError, tools};

use crate::ai::moments::taste;
use crate::ai::providers;
use crate::app::pages::{setup, studio};
use crate::app::session::{Shared, UiMutexExt};
use crate::infra::home;
use crate::video::clip::recipe;

/// The app, as seen by the agent.
pub(super) struct AppTools {
    pub(super) session: Shared,
    pub(super) ui: Ui,
}

const LAYOUT_NAMES: [&str; 4] = ["original", "horizontal", "vertical", "dividido"];

pub(super) fn user_home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// "Videos", "Descargas", "Escritorio" or a path.
pub(super) fn resolve_folder(name: &str) -> Option<PathBuf> {
    let trimmed = name.trim().trim_matches('"');
    let direct = PathBuf::from(trimmed);
    if direct.is_absolute() {
        return Some(direct);
    }
    let home = user_home()?;
    let candidates: &[&str] = match trimmed.to_lowercase().as_str() {
        "videos" | "vídeos" | "video" | "mis videos" => &["Videos", "Vídeos", "Movies"],
        "descargas" | "downloads" | "download" => &["Downloads", "Descargas"],
        "escritorio" | "desktop" => &["Desktop", "Escritorio"],
        "documentos" | "documents" => &["Documents", "Documentos"],
        "" | "inicio" | "home" => return Some(home),
        _ => return Some(home.join(trimmed)),
    };
    candidates
        .iter()
        .map(|c| home.join(c))
        .find(|p| p.is_dir())
        .or_else(|| Some(home.join(candidates[0])))
}

/// Video files in a folder and its direct subfolders, newest first.
fn list_videos(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let scan = |d: &Path, depth: u8, found: &mut Vec<(std::time::SystemTime, PathBuf)>| {
        let Ok(entries) = std::fs::read_dir(d) else {
            return Vec::new();
        };
        let mut subdirs = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth == 0 {
                    subdirs.push(path);
                }
            } else if studio::is_video(&path) {
                let modified = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH);
                found.push((modified, path));
            }
        }
        subdirs
    };
    let subdirs = scan(dir, 0, &mut found);
    for sub in subdirs.into_iter().take(50) {
        scan(&sub, 1, &mut found);
    }
    found.sort_by_key(|a| std::cmp::Reverse(a.0));
    found.into_iter().map(|(_, p)| p).take(60).collect()
}

#[tools]
impl AppTools {
    /// Estado general: equipo, herramientas instaladas (✔/✖), videos en la lista, opciones de edición, IA activa y trabajo en curso. Úsala antes de actuar.
    #[tool]
    pub(super) async fn estado_app(&self) -> Result<String, ToolError> {
        let s = self.session.guard();
        let mut out = String::new();
        match (&s.profile, &s.hardware) {
            (Some(profile), Some(hw)) => {
                out.push_str(&format!(
                    "Equipo: {}\nPerfil: {}\n",
                    hw.describe().join(" · "),
                    profile.summary()
                ));
                out.push_str("Herramientas:\n");
                for t in setup::tool_status(profile, &s.settings, s.encoder.as_ref()) {
                    out.push_str(&format!(
                        "  {} {}: {}\n",
                        if t.ok { "✔" } else { "✖" },
                        t.name,
                        t.detail
                    ));
                }
            }
            _ => out.push_str("El equipo todavía se está analizando.\n"),
        }
        out.push_str(&format!("Videos en la lista ({}):\n", s.videos.len()));
        for v in &s.videos {
            out.push_str(&format!("  - {}\n", v.display()));
        }
        let st = &s.settings;
        out.push_str(&format!(
            "Opciones: formato {}, cámara {}, clips de hasta {} s, montaje {}, subtítulos {}, carpeta de salida {}\n",
            LAYOUT_NAMES[st.layout.min(3)],
            match st.camera_preset {
                corner @ 0..=3 => (corner + 1).to_string(),
                _ => "dibujada por el usuario".into(),
            },
            st.max_clip_secs,
            if st.montage { "sí" } else { "no" },
            if st.subtitles { "sí" } else { "no" },
            st.output_dir.as_ref().map(|d| d.display().to_string()).unwrap_or_else(|| "junto a cada video".into()),
        ));
        out.push_str(&format!(
            "IA activa: {}\n",
            providers::active(st, s.profile.as_ref()).label()
        ));
        out.push_str(&format!(
            "Trabajo: {}\n",
            if s.running {
                format!(
                    "en curso ({:.0} %) — {}",
                    s.job_progress * 100.0,
                    s.job_status
                )
            } else {
                "ninguno en curso".into()
            }
        ));
        Ok(out)
    }

    /// Lista los videos que hay en una carpeta (y sus subcarpetas directas), los más recientes primero. Acepta "Videos", "Descargas", "Escritorio", "Documentos" o una ruta completa.
    #[tool]
    pub(super) async fn buscar_videos(
        &self,
        /// Carpeta: "Videos", "Descargas", "Escritorio", "Documentos" o una ruta completa.
        carpeta: String,
    ) -> Result<String, ToolError> {
        let dir = resolve_folder(&carpeta)
            .ok_or_else(|| ToolError::msg("No encontré la carpeta de usuario"))?;
        if !dir.is_dir() {
            return Err(ToolError::msg(format!(
                "La carpeta no existe: {}",
                dir.display()
            )));
        }
        let videos = list_videos(&dir);
        if videos.is_empty() {
            return Ok(format!("No hay videos en {}", dir.display()));
        }
        let mut out = format!("{} video(s) en {}:\n", videos.len(), dir.display());
        for v in videos {
            out.push_str(&format!("  {}\n", v.display()));
        }
        Ok(out)
    }

    /// Añade videos a la lista del editor. Acepta rutas de archivos de video o de carpetas (se añaden todos sus videos).
    #[tool]
    pub(super) async fn agregar_videos(
        &self,
        /// Rutas completas de archivos de video o carpetas.
        rutas: Vec<String>,
    ) -> Result<String, ToolError> {
        let mut paths = Vec::new();
        let mut missing = Vec::new();
        for r in &rutas {
            let p = resolve_folder(r).unwrap_or_else(|| PathBuf::from(r));
            if p.is_dir() {
                paths.extend(list_videos(&p));
            } else if p.is_file() {
                paths.push(p);
            } else {
                missing.push(r.clone());
            }
        }
        let added = studio::add_videos(&self.session, &self.ui, &paths);
        let total = self.session.guard().videos.len();
        let mut out = format!("Añadidos {added} video(s). Ahora hay {total} en la lista.");
        if !missing.is_empty() {
            out.push_str(&format!(" No existen: {}", missing.join(", ")));
        }
        Ok(out)
    }

    /// Vacía la lista de videos del editor.
    #[tool]
    pub(super) async fn quitar_videos(&self) -> Result<String, ToolError> {
        if studio::clear_videos(&self.session, &self.ui) {
            Ok("Lista de videos vacía.".into())
        } else {
            Err(ToolError::msg(
                "No se puede vaciar mientras se generan clips",
            ))
        }
    }

    /// Cambia las opciones de edición. Deja vacío lo que no quieras cambiar.
    #[tool]
    #[allow(clippy::too_many_arguments)] // each one is a field for the AI
    pub(super) async fn configurar_edicion(
        &self,
        /// Formato: "original", "horizontal" (16:9), "vertical" (9:16, TikTok/Reels/Shorts) o "dividido" (cámara + juego).
        formato: Option<String>,
        /// Solo para "dividido": esquina de la cámara, 1 arriba-izquierda, 2 arriba-derecha, 3 abajo-izquierda, 4 abajo-derecha.
        camara: Option<u32>,
        /// Calidad: "automatica" (la del video original), "1080p", "2k" o "4k".
        calidad: Option<String>,
        /// Duración máxima de cada clip en segundos (15, 30, 60 o 90).
        duracion_segundos: Option<u32>,
        /// Cuántos clips sacar de cada video: "mejores" (descarta el relleno), "5", "10" o "todos".
        cantidad: Option<String>,
        /// true para crear además un video con todos los clips unidos.
        montaje: Option<bool>,
        /// true para poner en los clips subtítulos con lo que se dice; false para quitarlos.
        subtitulos: Option<bool>,
        /// Diseño de los subtítulos: "viral", "caja", "impacto", "karaoke", "neón", "cine" o "clásico".
        diseno_subtitulos: Option<String>,
        /// Carpeta donde guardar los clips (ruta completa, "Videos", "Escritorio"…).
        carpeta_salida: Option<String>,
    ) -> Result<String, ToolError> {
        let layout = match formato.as_deref().map(|f| f.trim().to_lowercase()) {
            None => None,
            Some(f) if f.is_empty() => None,
            Some(f) => Some(match f.as_str() {
                "original" => 0,
                "horizontal" | "16:9" | "youtube" => 1,
                "vertical" | "9:16" | "tiktok" | "reels" | "shorts" => 2,
                "dividido" | "split" | "camara" | "cámara" => 3,
                other => return Err(ToolError::msg(format!("Formato desconocido: {other}"))),
            }),
        };
        let quality = match calidad.as_deref().map(|c| c.trim().to_lowercase()) {
            None => None,
            Some(c) if c.is_empty() => None,
            Some(c) => Some(match c.as_str() {
                "automatica" | "automática" | "auto" => 0,
                "1080p" | "1080" | "full hd" => 1,
                "2k" | "1440p" | "1440" => 2,
                "4k" | "2160p" | "2160" => 3,
                other => return Err(ToolError::msg(format!("Calidad desconocida: {other}"))),
            }),
        };
        let clip_count = match cantidad.as_deref().map(|c| c.trim().to_lowercase()) {
            None => None,
            Some(c) if c.is_empty() => None,
            Some(c) => Some(match c.as_str() {
                "5" => 1,
                "10" => 2,
                "todos" => 3,
                c if c.contains("mejores") => 0,
                other => {
                    return Err(ToolError::msg(format!(
                        "Cantidad no disponible: {other}. Usa mejores, 5, 10 o todos"
                    )));
                }
            }),
        };
        let look = match diseno_subtitulos.map(|d| d.trim().to_lowercase()) {
            None => None,
            Some(d) if d.is_empty() => None,
            Some(d) => {
                let known = nexora_ui::TextLook::designs()
                    .into_iter()
                    .find(|(name, _)| name.to_lowercase() == d);
                let (_, look) =
                    known.ok_or_else(|| ToolError::msg(format!("Diseño desconocido: {d}")))?;
                Some(look)
            }
        };
        let output_dir = match carpeta_salida.filter(|c| !c.trim().is_empty()) {
            Some(c) => {
                let dir = resolve_folder(&c).ok_or_else(|| ToolError::msg("Carpeta no válida"))?;
                std::fs::create_dir_all(&dir).map_err(|e| {
                    ToolError::msg(format!("No se pudo crear {}: {e}", dir.display()))
                })?;
                Some(dir)
            }
            None => None,
        };
        let secs = studio::apply_options(
            &self.session,
            &self.ui,
            studio::Options {
                layout,
                camera: camara
                    .filter(|c| (1..=4).contains(c))
                    .map(|c| c as usize - 1),
                quality,
                max_clip_secs: duracion_segundos,
                clip_count,
                montage: montaje,
                subtitles: subtitulos,
                look,
                output_dir,
            },
        );
        let st = self.session.guard().settings.clone();
        Ok(format!(
            "Listo: formato {}, calidad {}, clips de hasta {secs} s, montaje {}, subtítulos {}.",
            LAYOUT_NAMES[st.layout.min(3)],
            nexora_ui::QUALITIES[st.quality.min(3)].to_lowercase(),
            if st.montage { "sí" } else { "no" },
            if st.subtitles { "sí" } else { "no" }
        ))
    }

    /// Empieza a generar los clips con los videos y opciones actuales. Tarda varios minutos; luego consulta estado_trabajo.
    #[tool]
    pub(super) async fn generar_clips(&self) -> Result<String, ToolError> {
        studio::start(&self.session, &self.ui).map_err(ToolError::msg)?;
        let mut text =
            "Generación iniciada. El progreso se ve en la pestaña «Crear clips».".to_string();
        if self.session.guard().settings.ask_first {
            text.push_str(" Antes de cortar, el usuario elige allí los momentos y pulsa «Cortar».");
        }
        Ok(text)
    }

    /// Cancela la generación de clips en curso.
    #[tool]
    pub(super) async fn cancelar_trabajo(&self) -> Result<String, ToolError> {
        if !self.session.guard().running {
            return Ok("No hay ningún trabajo en curso.".into());
        }
        studio::cancel(&self.session, &self.ui);
        Ok("Cancelando el trabajo…".into())
    }

    /// Progreso del trabajo actual o resultado del último: estado, porcentaje, carpeta de salida y error si lo hubo.
    #[tool]
    pub(super) async fn estado_trabajo(&self) -> Result<String, ToolError> {
        let s = self.session.guard();
        let mut out = if s.running {
            format!(
                "En curso: {:.0} % — {}",
                s.job_progress * 100.0,
                s.job_status
            )
        } else if s.job_status.is_empty() {
            "Todavía no se ha generado nada en esta sesión.".to_string()
        } else {
            format!("Último trabajo: {}", s.job_status)
        };
        if let Some(e) = &s.last_error {
            out.push_str(&format!("\nError: {e}"));
        }
        if let Some(dir) = &s.last_output {
            out.push_str(&format!("\nClips en: {}", dir.display()));
        }
        Ok(out)
    }

    /// Descarga el modelo de Whisper y el de Ollama recomendados para este equipo (solo la primera vez; puede tardar).
    #[tool]
    pub(super) async fn preparar_modelos(&self) -> Result<String, ToolError> {
        if self.session.guard().profile.is_none() {
            return Err(ToolError::msg(
                "Todavía se está analizando el equipo; espera unos segundos",
            ));
        }
        setup::prepare(self.session.clone(), self.ui.clone());
        Ok("Descarga iniciada. El progreso se ve en la pestaña «Equipo y modelos».".into())
    }

    /// Los últimos clips hechos, del más nuevo al más viejo: título, duración, video de origen, lo que se dice y si al usuario le sirvió.
    #[tool]
    pub(super) async fn ver_clips(
        &self,
        /// Cuántos, de 1 a 20 (por defecto 8).
        cuantos: Option<u32>,
    ) -> Result<String, ToolError> {
        let clips = recipe::recent(
            &home::edits_dir(),
            cuantos.unwrap_or(8).clamp(1, 20) as usize,
        );
        if clips.is_empty() {
            return Ok("Todavía no hay clips hechos en este equipo.".into());
        }
        let liked = taste::load(&home::taste_file());
        let mut out = String::new();
        for (n, clip) in clips.iter().enumerate() {
            let source = clip.source.file_name().unwrap_or_default();
            let said: String = clip.spoken().chars().take(300).collect();
            let opinion = liked
                .iter()
                .rev()
                .find(|e| e.title == clip.title)
                .map_or("sin opinión", |e| e.verdict.label());
            out.push_str(&format!(
                "{}. «{}» ({:.0} s, de {}). Opinión: {opinion}. Se dice: {said}\n",
                n + 1,
                clip.title,
                clip.end - clip.start,
                source.to_string_lossy(),
            ));
        }
        Ok(out)
    }

    /// Abre una carpeta en el explorador: "salida" (clips generados), "modelos" o "registros".
    #[tool]
    pub(super) async fn abrir_carpeta(
        &self,
        /// "salida", "modelos" o "registros".
        cual: String,
    ) -> Result<String, ToolError> {
        let dir = match cual.trim().to_lowercase().as_str() {
            "modelos" => home::models_dir(),
            "registros" | "logs" => home::logs_dir(),
            _ => {
                let s = self.session.guard();
                s.last_output.clone().or_else(|| s.settings.output_dir.clone()).ok_or_else(|| {
                    ToolError::msg("Todavía no hay carpeta de salida: los clips se guardan junto a cada video")
                })?
            }
        };
        let _ = std::fs::create_dir_all(&dir);
        open::that_detached(&dir).map_err(|e| ToolError::msg(format!("No se pudo abrir: {e}")))?;
        Ok(format!("Abierta: {}", dir.display()))
    }
}
