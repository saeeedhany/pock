use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Translation {
    pub source_text: String,
    pub text: String,
    pub source_lang: String,
    pub target_lang: String,
    pub engine: String,
    pub source_translit: Option<String>,
    pub target_translit: Option<String>,
    pub dictionary: Vec<DictGroup>,
    pub alternatives: Vec<String>,
    pub definitions: Vec<DefinitionGroup>,
    pub examples: Vec<String>,
    #[serde(skip)]
    pub saved: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DictGroup {
    pub pos: String,
    pub entries: Vec<DictEntry>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DictEntry {
    pub word: String,
    pub reverse: Vec<String>,
    pub score: f32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DefinitionGroup {
    pub pos: String,
    pub items: Vec<Definition>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Definition {
    pub gloss: String,
    pub example: Option<String>,
}
