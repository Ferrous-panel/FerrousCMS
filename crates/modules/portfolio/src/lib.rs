use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleMeta {
    pub id: &'static str,
    pub name_vi: &'static str,
    pub name_en: &'static str,
    pub description_vi: &'static str,
    pub description_en: &'static str,
    pub default_theme: &'static str,
}

pub const MODULE_META: ModuleMeta = ModuleMeta {
    id: "portfolio",
    name_vi: "Portfolio & Case Study",
    name_en: "Portfolio & Case Studies",
    description_vi: "Dự án, thư viện ảnh gallery và case study chi tiết.",
    description_en: "Projects, media galleries, and structured case studies.",
    default_theme: "ferrous-folio",
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortfolioGalleryItem {
    pub url: String,
    #[serde(default)]
    pub webp_url: String,
    #[serde(default)]
    pub avif_url: String,
    #[serde(default)]
    pub caption: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortfolioMetric {
    pub label: String,
    pub value: String,
}

pub fn validate_safe_external_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.len() > 512 || trimmed.chars().any(char::is_control) {
        return Err("URL must be <= 512 printable characters".to_string());
    }
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") || trimmed.starts_with('/')
    {
        Ok(trimmed.to_string())
    } else {
        Err("URL must start with https://, http://, or /".to_string())
    }
}
