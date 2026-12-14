use serde::{Deserialize, Serialize};

pub const PLUGIN_API_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginLimits {
    pub max_memory_mb: u32,
    pub max_execution_ms: u64,
    pub max_fuel: u64,
}

impl Default for PluginLimits {
    fn default() -> Self {
        Self {
            max_memory_mb: 16,
            max_execution_ms: 200,
            max_fuel: 5_000_000,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginPermissions {
    #[serde(default)]
    pub kv_storage: bool,
    #[serde(default)]
    pub routes: Vec<String>,
    #[serde(default)]
    pub hooks: Vec<String>,
    #[serde(default)]
    pub http_outbound: Vec<String>,
    #[serde(default)]
    pub fs_data: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    pub slug: String,
    pub name: String,
    pub version: String,
    pub api_version: u32,
    pub wasm_file: String,
    #[serde(default)]
    pub dev_only: bool,
    #[serde(default)]
    pub limits: PluginLimits,
    #[serde(default)]
    pub permissions: PluginPermissions,
}
