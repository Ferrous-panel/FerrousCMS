use minijinja::{AutoEscape, Environment, Value};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Default instruction budget per template render to prevent infinite loops or DoS in untrusted themes.
pub const DEFAULT_TEMPLATE_FUEL: u64 = 50_000;

#[derive(Debug, Error)]
pub enum ThemeError {
    #[error("invalid theme manifest: {0}")]
    InvalidManifest(String),
    #[error("template render error: {0}")]
    Render(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeSupports {
    #[serde(default = "default_true")]
    pub dark_mode: bool,
    #[serde(default)]
    pub modules: Vec<String>,
}

const fn default_true() -> bool {
    true
}

impl Default for ThemeSupports {
    fn default() -> Self {
        Self {
            dark_mode: true,
            modules: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeManifest {
    pub slug: String,
    pub name: String,
    pub version: String,
    pub category: String,
    #[serde(default)]
    pub parent: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub supports: ThemeSupports,
}

/// Sanitizes untrusted rich-text HTML using ammonia's strict allowlist before marking safe in templates.
pub fn sanitize_rich_html(raw: &str) -> String {
    ammonia::clean(raw)
}

/// Creates a sandboxed MiniJinja environment with strict HTML auto-escaping, bounded recursion/fuel,
/// and allowlisted safe filters only.
pub fn build_sandboxed_env<'a>() -> Environment<'a> {
    let mut env = Environment::new();
    env.set_auto_escape_callback(|name| {
        if name.ends_with(".html") || name.ends_with(".htm") || name.ends_with(".xml") {
            AutoEscape::Html
        } else {
            AutoEscape::None
        }
    });
    env.set_fuel(Some(DEFAULT_TEMPLATE_FUEL));
    env.set_recursion_limit(32);
    env.add_filter("sanitize_html", |raw: String| -> Value {
        Value::from_safe_string(sanitize_rich_html(&raw))
    });
    env
}

/// Parses and validates a `theme.toml` manifest.
pub fn parse_theme_manifest(raw_toml: &str) -> Result<ThemeManifest, ThemeError> {
    let manifest: ThemeManifest =
        toml::from_str(raw_toml).map_err(|e| ThemeError::InvalidManifest(e.to_string()))?;
    if manifest.slug.is_empty()
        || manifest.slug.len() > 64
        || !manifest
            .slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err(ThemeError::InvalidManifest(
            "theme slug must be 1..=64 chars of [a-z0-9_-]".to_string(),
        ));
    }
    Ok(manifest)
}

/// Renders a named template from a sandboxed MiniJinja environment with a fresh fuel budget.
pub fn render_sandboxed(
    env: &Environment<'_>,
    template_name: &str,
    ctx: serde_json::Value,
) -> Result<String, ThemeError> {
    let tmpl = env
        .get_template(template_name)
        .map_err(|e| ThemeError::Render(e.to_string()))?;
    tmpl.render(ctx)
        .map_err(|e| ThemeError::Render(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_auto_escapes_html_and_sanitizes_rich_html() -> Result<(), ThemeError> {
        let mut env = build_sandboxed_env();
        env.add_template(
            "page.html",
            "<h1>{{ title }}</h1><div>{{ body | sanitize_html }}</div>",
        )
        .map_err(|e| ThemeError::Render(e.to_string()))?;
        let rendered = render_sandboxed(
            &env,
            "page.html",
            serde_json::json!({
                "title": "<script>alert(1)</script>",
                "body": "<p>Xin chào</p><script>evil()</script><img src=x onerror=alert(1)>"
            }),
        )?;
        assert!(!rendered.contains("<script>"));
        assert!(rendered.contains("&lt;script&gt;alert(1)"));
        assert!(rendered.contains("<p>Xin chào</p>"));
        assert!(!rendered.contains("evil()"));
        assert!(!rendered.contains("onerror"));
        Ok(())
    }

    #[test]
    fn sandbox_halts_runaway_loops_with_fuel_limit() {
        let mut env = build_sandboxed_env();
        env.set_fuel(Some(500));
        let added = env.add_template("dos.html", "{% for i in range(10000) %}{{ i }}{% endfor %}");
        assert!(added.is_ok());
        let res = render_sandboxed(&env, "dos.html", serde_json::json!({}));
        assert!(res.is_err());
    }
}
