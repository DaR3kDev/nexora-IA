//! The page "Skills".

/// A guide for the AI, as shown and edited on its page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkillItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub body: String,
    pub active: bool,
    /// Page it was downloaded from.
    pub source: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RepositoryItem {
    /// "owner/name".
    pub name: String,
    pub description: String,
    pub stars: u64,
}

#[derive(Debug, Clone, Default)]
pub struct SkillsState {
    pub items: Vec<SkillItem>,
    /// Id of the skill in the editor.
    pub selected: Option<String>,
    /// Repositories found on GitHub.
    pub repositories: Vec<RepositoryItem>,
    /// The one that is open, and the names of its skills.
    pub repository: Option<String>,
    pub remote: Vec<String>,
    /// Id and new text of a skill, written by the AI and not saved yet.
    pub proposal: Option<(String, String)>,
    /// Clips the user marked as useful and as not useful.
    pub learned: (usize, usize),
    pub busy: bool,
    pub status: String,
}
