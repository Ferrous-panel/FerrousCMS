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
    id: "company",
    name_vi: "Doanh nghiệp & Landing Page",
    name_en: "Company & Landing Pages",
    description_vi: "Landing page ghép từ block (hero, dịch vụ, bảng giá, FAQ, biểu mẫu liên hệ).",
    description_en: "Composable landing pages (hero, services, pricing tiers, FAQ, contact form).",
    default_theme: "ferrous-foundry",
};
