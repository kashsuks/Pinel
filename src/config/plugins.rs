//! Plugins in `~/.config/pinel/plugins/<id>/`: their `plugin.toml`
//! manifests, and which ones the user enabled in `plugins.json`.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::theme_manager::get_config_dir;
use crate::scripting::Permission;

/// `plugin.toml` as written.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestFile {
    name: Option<String>,
    version: Option<String>,
    description: Option<String>,
    min_pinel: Option<String>,
    #[serde(default)]
    permissions: Vec<String>,
}

/// A plugin found on disk.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginInfo {
    /// Folder name; identifies the plugin in `plugins.json`.
    pub id: String,
    /// Display name (`name` in `plugin.toml`, or the id).
    pub name: String,
    /// `version` in `plugin.toml`, or empty.
    pub version: String,
    /// `description` in `plugin.toml`, or empty.
    pub description: String,
    /// Oldest Pinel version the plugin works with.
    pub min_pinel: Option<String>,
    /// Permissions the plugin asks for.
    pub permissions: Vec<Permission>,
    /// The plugin folder.
    pub dir: PathBuf,
    /// Why the plugin can't load at all (bad manifest, no `init.lua`).
    pub error: Option<String>,
}

/// What the user chose for one plugin.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginChoice {
    /// Load the plugin at startup.
    pub enabled: bool,
    /// Permissions the user approved, by name.
    #[serde(default)]
    pub approved: Vec<String>,
}

/// `~/.config/pinel/plugins.json`: the user's choice for each plugin id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginSettings {
    #[serde(default)]
    pub plugins: BTreeMap<String, PluginChoice>,
}

/// Whether a plugin loads, and if not, why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginStatus {
    /// Enabled, with every permission it asks for approved.
    Enabled,
    /// Not enabled.
    Disabled,
    /// Enabled, but it now asks for permissions the user hasn't approved.
    NeedsApproval(Vec<Permission>),
    /// Needs a newer Pinel.
    Incompatible(String),
    /// Can't load (see [`PluginInfo::error`]).
    Broken(String),
}

/// Where plugins live: `~/.config/pinel/plugins`.
pub fn plugins_dir() -> PathBuf {
    get_config_dir().join("plugins")
}

fn settings_path() -> PathBuf {
    get_config_dir().join("plugins.json")
}

/// Reads one plugin folder.
pub fn read_plugin(dir: &Path) -> PluginInfo {
    let id = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut info = PluginInfo {
        id: id.clone(),
        name: id,
        version: String::new(),
        description: String::new(),
        min_pinel: None,
        permissions: Vec::new(),
        dir: dir.to_path_buf(),
        error: None,
    };

    let manifest = match fs::read_to_string(dir.join("plugin.toml")) {
        Ok(text) => text,
        Err(err) => {
            info.error = Some(format!("couldn't read plugin.toml: {err}"));
            return info;
        },
    };
    let manifest: ManifestFile = match toml::from_str(&manifest) {
        Ok(manifest) => manifest,
        Err(err) => {
            info.error = Some(format!("plugin.toml: {}", err.message()));
            return info;
        },
    };

    if let Some(name) = manifest.name.filter(|n| !n.trim().is_empty()) {
        info.name = name;
    }
    info.version = manifest.version.unwrap_or_default();
    info.description = manifest.description.unwrap_or_default();
    info.min_pinel = manifest.min_pinel;
    for name in manifest.permissions {
        match Permission::parse(&name) {
            Some(p) if !info.permissions.contains(&p) => info.permissions.push(p),
            Some(_) => {},
            None => {
                info.error = Some(format!(
                    "plugin.toml: unknown permission \"{name}\" (use fs, shell or network)"
                ));
                return info;
            },
        }
    }
    if !dir.join("init.lua").is_file() {
        info.error = Some("no init.lua".to_string());
    }
    info
}

/// Every plugin folder in `dir`, sorted by id.
pub fn discover_plugins_in(dir: &Path) -> Vec<PluginInfo> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> =
        entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    dirs.iter().map(|d| read_plugin(d)).collect()
}

/// Every plugin in [`plugins_dir`].
pub fn discover_plugins() -> Vec<PluginInfo> {
    discover_plugins_in(&plugins_dir())
}

/// Reads `plugins.json`; missing or unreadable means nothing is enabled.
pub fn load_plugin_settings() -> PluginSettings {
    fs::read(settings_path())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Writes `plugins.json`.
pub fn save_plugin_settings(settings: &PluginSettings) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(settings).map_err(std::io::Error::other)?;
    crate::fs_util::write_atomic(&settings_path(), bytes)
}

/// Whether `plugin` loads, given the user's `settings` and Pinel's
/// `current_version`.
pub fn plugin_status(
    plugin: &PluginInfo,
    settings: &PluginSettings,
    current_version: &str,
) -> PluginStatus {
    if let Some(error) = &plugin.error {
        return PluginStatus::Broken(error.clone());
    }
    if let Some(min) = &plugin.min_pinel {
        match (
            semver::Version::parse(min),
            semver::Version::parse(current_version),
        ) {
            (Ok(min), Ok(current)) if current < min => {
                return PluginStatus::Incompatible(format!("needs Pinel {min} or newer"));
            },
            (Err(_), _) => {
                return PluginStatus::Broken(format!(
                    "plugin.toml: min_pinel \"{min}\" isn't a version"
                ));
            },
            _ => {},
        }
    }
    let Some(choice) = settings.plugins.get(&plugin.id).filter(|c| c.enabled) else {
        return PluginStatus::Disabled;
    };
    let missing: Vec<Permission> = plugin
        .permissions
        .iter()
        .copied()
        .filter(|p| !choice.approved.iter().any(|a| a == p.name()))
        .collect();
    if missing.is_empty() {
        PluginStatus::Enabled
    } else {
        PluginStatus::NeedsApproval(missing)
    }
}

impl PluginSettings {
    /// Enables `plugin`, approving every permission it asks for.
    pub fn enable(&mut self, plugin: &PluginInfo) {
        let choice = self.plugins.entry(plugin.id.clone()).or_default();
        choice.enabled = true;
        choice.approved = plugin.permissions.iter().map(|p| p.name().to_string()).collect();
    }

    /// Disables plugin `id`, forgetting its approvals.
    pub fn disable(&mut self, id: &str) {
        self.plugins.remove(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin_dir(
        root: &Path,
        id: &str,
        manifest: &str,
        with_init: bool,
    ) -> std::io::Result<PathBuf> {
        let dir = root.join(id);
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("plugin.toml"), manifest)?;
        if with_init {
            fs::write(dir.join("init.lua"), "")?;
        }
        Ok(dir)
    }

    #[test]
    fn test_read_plugin_full_manifest() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let dir = plugin_dir(
            root.path(),
            "word-count",
            "name = \"Word Count\"\nversion = \"1.0.0\"\ndescription = \"Counts\"\nmin_pinel = \"0.1.0\"\npermissions = [\"fs\", \"fs\", \"shell\"]\n",
            true,
        )?;
        let info = read_plugin(&dir);
        assert_eq!(info.error, None);
        assert_eq!(
            (info.id.as_str(), info.name.as_str(), info.version.as_str()),
            ("word-count", "Word Count", "1.0.0")
        );
        assert_eq!(info.permissions, vec![Permission::Fs, Permission::Shell]);
        Ok(())
    }

    #[test]
    fn test_read_plugin_reports_problems() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let bad_perm = read_plugin(&plugin_dir(
            root.path(),
            "a",
            "permissions = [\"root\"]",
            true,
        )?);
        assert!(bad_perm.error.unwrap_or_default().contains("unknown permission \"root\""));
        let no_init = read_plugin(&plugin_dir(root.path(), "b", "", false)?);
        assert_eq!(no_init.error.as_deref(), Some("no init.lua"));
        let typo = read_plugin(&plugin_dir(root.path(), "c", "nmae = \"x\"", true)?);
        assert!(typo.error.unwrap_or_default().starts_with("plugin.toml:"));
        let empty_dir = root.path().join("d");
        fs::create_dir(&empty_dir)?;
        assert!(read_plugin(&empty_dir).error.unwrap_or_default().contains("plugin.toml"));
        Ok(())
    }

    #[test]
    fn test_discover_plugins_in_sorted_dirs_only() -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        plugin_dir(root.path(), "zeta", "", true)?;
        plugin_dir(root.path(), "alpha", "", true)?;
        fs::write(root.path().join("README.md"), "not a plugin")?;
        let ids: Vec<String> = discover_plugins_in(root.path()).into_iter().map(|p| p.id).collect();
        assert_eq!(ids, vec!["alpha", "zeta"]);
        assert!(discover_plugins_in(&root.path().join("missing")).is_empty());
        Ok(())
    }

    fn info(permissions: Vec<Permission>) -> PluginInfo {
        PluginInfo {
            id: "p".into(),
            name: "p".into(),
            version: String::new(),
            description: String::new(),
            min_pinel: None,
            permissions,
            dir: PathBuf::from("/p"),
            error: None,
        }
    }

    #[test]
    fn test_plugin_status_enable_disable_and_approval() {
        let plugin = info(vec![Permission::Fs]);
        let mut settings = PluginSettings::default();
        assert_eq!(
            plugin_status(&plugin, &settings, "0.9.0"),
            PluginStatus::Disabled
        );

        settings.enable(&plugin);
        assert_eq!(
            plugin_status(&plugin, &settings, "0.9.0"),
            PluginStatus::Enabled
        );

        // The plugin now asks for more than was approved.
        let greedy = info(vec![Permission::Fs, Permission::Shell]);
        assert_eq!(
            plugin_status(&greedy, &settings, "0.9.0"),
            PluginStatus::NeedsApproval(vec![Permission::Shell])
        );

        settings.disable("p");
        assert_eq!(
            plugin_status(&plugin, &settings, "0.9.0"),
            PluginStatus::Disabled
        );
    }

    #[test]
    fn test_plugin_status_min_version_and_errors() {
        let mut plugin = info(vec![]);
        plugin.min_pinel = Some("1.2.0".into());
        let settings = PluginSettings::default();
        assert!(matches!(
            plugin_status(&plugin, &settings, "0.9.0"),
            PluginStatus::Incompatible(_)
        ));
        assert_eq!(
            plugin_status(&plugin, &settings, "1.2.0"),
            PluginStatus::Disabled
        );
        plugin.min_pinel = Some("soon".into());
        assert!(matches!(
            plugin_status(&plugin, &settings, "0.9.0"),
            PluginStatus::Broken(_)
        ));
        plugin.error = Some("no init.lua".into());
        assert_eq!(
            plugin_status(&plugin, &settings, "0.9.0"),
            PluginStatus::Broken("no init.lua".into())
        );
    }

    #[test]
    fn test_plugin_settings_json_roundtrip() -> Result<(), serde_json::Error> {
        let mut settings = PluginSettings::default();
        settings.enable(&info(vec![Permission::Shell]));
        let json = serde_json::to_string(&settings)?;
        assert_eq!(serde_json::from_str::<PluginSettings>(&json)?, settings);
        assert_eq!(
            serde_json::from_str::<PluginSettings>("{}")?,
            PluginSettings::default()
        );
        Ok(())
    }
}
