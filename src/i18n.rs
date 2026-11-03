use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    // Older automatic-language preferences now resolve to the English default.
    #[serde(rename = "en", alias = "system")]
    English,
    #[serde(rename = "zh-CN")]
    Chinese,
}
impl Language {
    pub const ALL: [(Self, &'static str); 2] =
        [(Self::English, "English"), (Self::Chinese, "简体中文")];
    pub fn locale(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Chinese => "zh-CN",
        }
    }
    pub fn apply(self) {
        gpui_kit::component::set_locale(self.locale());
    }
}

// Keep existing display enums and command IDs stable; only presentation resolves aliases.
static SOURCES: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("i18n_sources.json")).expect("valid UI source aliases")
});
pub fn text(source: impl AsRef<str>) -> String {
    let source = source.as_ref();
    SOURCES
        .get(source)
        .or_else(|| SOURCES.get(&source.split_whitespace().collect::<Vec<_>>().join(" ")))
        .map(|key| rust_i18n::t!(key.as_str()).to_string())
        .unwrap_or_else(|| source.to_owned())
}

pub fn finding_status(source: &str) -> String {
    if source == "Open" {
        rust_i18n::t!("ui.status.open").to_string()
    } else {
        text(source)
    }
}
