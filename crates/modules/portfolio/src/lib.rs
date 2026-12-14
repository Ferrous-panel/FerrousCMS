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
