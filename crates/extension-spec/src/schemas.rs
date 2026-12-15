pub const SCHEMA_THEME_MANIFEST_V1: &str =
    include_str!("../../../schemas/theme-manifest.v1.schema.json");
pub const SCHEMA_PLUGIN_MANIFEST_V1: &str =
    include_str!("../../../schemas/plugin-manifest.v1.schema.json");
pub const SCHEMA_SETTINGS_V1: &str =
    include_str!("../../../schemas/settings-schema.v1.schema.json");
pub const SCHEMA_REGISTRY_INDEX_V1: &str =
    include_str!("../../../schemas/registry-index.v1.schema.json");
pub const SCHEMA_LAYOUT_CONFIG_V1: &str =
    include_str!("../../../schemas/layout-config.v1.schema.json");

pub const SCHEMA_NAMES: &[&str] = &[
    "theme-manifest.v1.schema.json",
    "plugin-manifest.v1.schema.json",
    "settings-schema.v1.schema.json",
    "registry-index.v1.schema.json",
    "layout-config.v1.schema.json",
];

pub fn get_json_schema(name: &str) -> Option<&'static str> {
    match name.trim() {
        "theme-manifest.v1.schema.json" | "theme-manifest" => Some(SCHEMA_THEME_MANIFEST_V1),
        "plugin-manifest.v1.schema.json" | "plugin-manifest" => Some(SCHEMA_PLUGIN_MANIFEST_V1),
        "settings-schema.v1.schema.json" | "settings-schema" => Some(SCHEMA_SETTINGS_V1),
        "registry-index.v1.schema.json" | "registry-index" => Some(SCHEMA_REGISTRY_INDEX_V1),
        "layout-config.v1.schema.json" | "layout-config" => Some(SCHEMA_LAYOUT_CONFIG_V1),
        _ => None,
    }
}
