use serde::{Deserialize, Serialize};

pub const DEFAULT_LOCALE: &str = "vi";
pub const SUPPORTED_LOCALES: &[&str] = &["vi", "en"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Locale {
    Vi,
    En,
}

impl Locale {
    pub fn parse(raw: &str) -> Self {
        let lower = raw.trim().to_ascii_lowercase();
        if lower.starts_with("en") {
            Self::En
        } else {
            Self::Vi
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Vi => "vi",
            Self::En => "en",
        }
    }
}

pub fn normalize_locale(raw: &str) -> String {
    Locale::parse(raw).as_str().to_string()
}

pub fn t(locale: Locale, key: &str) -> &'static str {
    match (locale, key) {
        (Locale::Vi, "site.not_installed_title") => "FerrousCMS chưa được cấu hình lần đầu",
        (Locale::En, "site.not_installed_title") => "FerrousCMS Initial Setup Required",
        (Locale::Vi, "site.not_installed_desc") => {
            "Hệ thống đã sẵn sàng. Hãy hoàn tất trình cài đặt lần đầu để tạo tài khoản quản trị và chọn mô hình website."
        }
        (Locale::En, "site.not_installed_desc") => {
            "The server is running. Complete the first-run setup wizard to create the administrator account and choose your site profile."
        }
        (Locale::Vi, "site.open_setup") => "Mở trình cài đặt lần đầu",
        (Locale::En, "site.open_setup") => "Open Setup Wizard",
        (Locale::Vi, "site.admin_portal") => "Trang quản trị",
        (Locale::En, "site.admin_portal") => "Admin Dashboard",
        (Locale::Vi, "site.powered_by") => "Vận hành bởi FerrousCMS · Thuần Rust",
        (Locale::En, "site.powered_by") => "Powered by FerrousCMS · Pure Rust",
        (Locale::Vi, "site.active_modules") => "Module đang bật",
        (Locale::En, "site.active_modules") => "Active Modules",
        (Locale::Vi, "site.dark_mode") => "Giao diện tối",
        (Locale::En, "site.dark_mode") => "Dark mode",
        (Locale::Vi, "site.language") => "Ngôn ngữ",
        (Locale::En, "site.language") => "Language",
        _ => "",
    }
}
