//! The page "Mis clips".

use super::*;

/// Clips on screen before asking for more.
pub const HISTORY_PAGE: usize = 24;

/// A clip of any job, also from other days.
#[derive(Debug, Clone)]
pub struct PastClip {
    pub clip: ClipResult,
    /// "hace 3 días".
    pub when: String,
    /// Its file is still where it was saved.
    pub here: bool,
    /// Title, original and what is said, as [`searchable`] leaves them.
    pub search: String,
    pub picture: Option<Picture>,
}

impl PastClip {
    /// It has every word of the search.
    pub fn matches(&self, query: &str) -> bool {
        let query = searchable(query);
        query
            .split_whitespace()
            .all(|word| self.search.contains(word))
    }
}

/// Without capitals or accents, so that "persecucion" finds "Persecución".
pub fn searchable(text: &str) -> String {
    let plain = |c| match c {
        'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
        'é' | 'è' | 'ë' | 'ê' => 'e',
        'í' | 'ì' | 'ï' | 'î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
        'ú' | 'ù' | 'ü' | 'û' => 'u',
        c => c,
    };
    text.to_lowercase().chars().map(plain).collect()
}

#[derive(Debug, Clone, Default)]
pub struct HistoryState {
    /// The newest first.
    pub clips: Vec<PastClip>,
    /// They were already read, even if there is none.
    pub loaded: bool,
    /// Grows each time the list is read.
    pub changed: u64,
}

/// Why a clip is not useful.
pub const CLIP_REASONS: [&str; 4] = ["Aburrido", "No se entiende", "Mal cortado", "Mal título"];
