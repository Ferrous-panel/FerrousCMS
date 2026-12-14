use ferrous_cms_plugin_sdk::{PluginManifest, PLUGIN_API_VERSION};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PluginHostError {
    #[error("invalid plugin manifest: {0}")]
    InvalidManifest(String),
    #[error("unsupported plugin api_version {found}; host supports {expected}")]
    UnsupportedApiVersion { found: u32, expected: u32 },
}

/// Parses and validates a `plugin.toml` manifest before installation or permission review.
pub fn parse_and_validate_manifest(raw_toml: &str) -> Result<PluginManifest, PluginHostError> {
    let manifest: PluginManifest =
        toml::from_str(raw_toml).map_err(|e| PluginHostError::InvalidManifest(e.to_string()))?;
    if manifest.api_version != PLUGIN_API_VERSION {
        return Err(PluginHostError::UnsupportedApiVersion {
            found: manifest.api_version,
            expected: PLUGIN_API_VERSION,
        });
    }
    if manifest.slug.is_empty()
        || manifest.slug.len() > 64
        || !manifest
            .slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err(PluginHostError::InvalidManifest(
            "slug must be 1..=64 chars of [a-z0-9_-]".to_string(),
        ));
    }
    if manifest.limits.max_memory_mb == 0 || manifest.limits.max_memory_mb > 128 {
        return Err(PluginHostError::InvalidManifest(
            "max_memory_mb must be between 1 and 128".to_string(),
        ));
    }
    Ok(manifest)
}
