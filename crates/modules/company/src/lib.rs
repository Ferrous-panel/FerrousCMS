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

pub const VALID_LEAD_STATUSES: &[&str] = &["new", "read", "replied", "archived"];

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactSubmissionInput {
    pub name: String,
    pub email: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub company: String,
    #[serde(default)]
    pub subject: String,
    pub message: String,
    #[serde(default)]
    pub source_page: String,
    /// Invisible anti-spam honeypot field — human visitors leave this empty.
    #[serde(default)]
    pub website: String,
}

#[derive(Debug, Clone)]
pub struct CleanContactLead {
    pub name: String,
    pub email: String,
    pub phone: String,
    pub company: String,
    pub subject: String,
    pub message: String,
    pub source_page: String,
}

pub fn validate_contact_submission(
    input: &ContactSubmissionInput,
) -> Result<Option<CleanContactLead>, String> {
    // If hidden honeypot is filled, silently acknowledge without storing bot spam.
    if !input.website.trim().is_empty() {
        return Ok(None);
    }
    let name = input.name.trim();
    if name.is_empty() || name.len() > 120 || name.chars().any(char::is_control) {
        return Err("name must be 1..=120 printable characters".to_string());
    }
    let email = input.email.trim().to_ascii_lowercase();
    if email.len() < 5
        || email.len() > 160
        || !email.contains('@')
        || !email.contains('.')
        || email.chars().any(char::is_control)
    {
        return Err("valid email address is required".to_string());
    }
    let message = input.message.trim();
    if message.len() < 5 || message.len() > 4000 {
        return Err("message must be between 5 and 4000 characters".to_string());
    }
    let source = input.source_page.trim();
    let safe_source = if source.starts_with('/') && source.len() <= 200 {
        source.to_string()
    } else {
        "/".to_string()
    };
    Ok(Some(CleanContactLead {
        name: name.to_string(),
        email,
        phone: input.phone.trim().chars().take(32).collect(),
        company: input.company.trim().chars().take(120).collect(),
        subject: input.subject.trim().chars().take(180).collect(),
        message: message.to_string(),
        source_page: safe_source,
    }))
}
