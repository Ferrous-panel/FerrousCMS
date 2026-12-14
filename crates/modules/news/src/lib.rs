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
    id: "news",
    name_vi: "Tin tức & Tạp chí",
    name_en: "News & Editorial",
    description_vi: "Chuyên mục, thẻ, hồ sơ tác giả, bài nổi bật, tìm kiếm FTS, RSS & sitemap.",
    description_en:
        "Categories, tags, author profiles, featured stories, FTS search, RSS & sitemap.",
    default_theme: "ferrous-press",
};
