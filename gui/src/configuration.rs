//! # Configuration Module
//!
//! Defines persistent application configurations and window layout state structures,
//! including default layout templates and serde serialization implementations.

use crate::panels::TabSaveData;
use common::networking::messages::{SessionID, UserRole};
use common::networking::messages::UserRole::*;
use eframe::Theme;
use egui_dock::DockState;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Represents persistent application-wide preferences and session settings.
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct GuiConfig {
    /// Active UI theme.
    pub theme: Theme,
    /// Last used kernel server IP address.
    pub last_ip_address: String,
    /// Authentication data for the previous kernel session.
    pub session: SessionData,
}

impl Default for GuiConfig {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            last_ip_address: "127.0.0.1".to_string(),
            session: SessionData::default(),
        }
    }
}

impl GuiConfig {
    /// Loads application settings, migrating an existing standalone session file if necessary.
    pub fn load(path: &Path, legacy_session_path: &Path) -> Self {
        let file = match std::fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let legacy_session = SessionData::load_legacy(legacy_session_path);
                let migrated_session = legacy_session.is_some();
                let config = Self {
                    session: legacy_session.unwrap_or_default(),
                    ..Self::default()
                };
                if config.save(path) && migrated_session {
                    if let Err(error) = std::fs::remove_file(legacy_session_path) {
                        common::r_log!(
                            common::logging::LogLevel::Warning,
                            "Failed to remove migrated session data {:?}: {}",
                            legacy_session_path,
                            error
                        );
                    }
                }
                return config;
            }
            Err(error) => {
                common::r_log!(
                    common::logging::LogLevel::Error,
                    "Failed to open GUI config {:?}: {}",
                    path,
                    error
                );
                return Self::default();
            }
        };

        match serde_json::from_reader(file) {
            Ok(config) => config,
            Err(error) => {
                common::r_log!(
                    common::logging::LogLevel::Error,
                    "Failed to parse GUI config {:?}: {}",
                    path,
                    error
                );
                Self::default()
            }
        }
    }

    /// Persists application settings and session data as JSON.
    pub fn save(&self, path: &Path) -> bool {
        if let Some(parent) = path.parent() {
            if let Err(error) = std::fs::create_dir_all(parent) {
                common::r_log!(
                    common::logging::LogLevel::Error,
                    "Failed to create GUI config directory {:?}: {}",
                    parent,
                    error
                );
                return false;
            }
        }

        let file = match std::fs::File::create(path) {
            Ok(file) => file,
            Err(error) => {
                common::r_log!(
                    common::logging::LogLevel::Error,
                    "Failed to create GUI config {:?}: {}",
                    path,
                    error
                );
                return false;
            }
        };

        match serde_json::to_writer_pretty(file, self) {
            Ok(()) => true,
            Err(error) => {
                common::r_log!(
                    common::logging::LogLevel::Error,
                    "Failed to write GUI config {:?}: {}",
                    path,
                    error
                );
                false
            }
        }
    }
}

/// Stores the information needed to resume the last authenticated kernel session.
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct SessionData {
    /// Kernel-issued token used to resume the session.
    pub token: Option<SessionID>,
    /// Username used for the session.
    pub username: String,
    /// Role assigned to the session.
    pub role: UserRole,
}

impl Default for SessionData {
    fn default() -> Self {
        Self {
            token: None,
            username: "Default User".to_string(),
            role: UserRole::Programmer,
        }
    }
}

impl SessionData {
    /// Loads a session file created before session data was nested in [`GuiConfig`].
    fn load_legacy(path: &Path) -> Option<Self> {
        let file = match std::fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(error) => {
                common::r_log!(
                    common::logging::LogLevel::Error,
                    "Failed to open session data {:?}: {}",
                    path,
                    error
                );
                return None;
            }
        };

        match serde_json::from_reader(file) {
            Ok(session_data) => Some(session_data),
            Err(error) => {
                common::r_log!(
                    common::logging::LogLevel::Error,
                    "Failed to parse session data {:?}: {}",
                    path,
                    error
                );
                None
            }
        }
    }
}

/// Represents a serializable window layout preset, capturing docking surfaces and tab hierarchies.
#[derive(Serialize, Deserialize)]
pub struct GuiLayout {
    /// The target user role this layout is associated with.
    pub role: UserRole,
    /// Detailed description of the layout preset.
    pub description: String,
    /// Serialized docking tree state containing all open panels and tabs.
    pub window_layout: DockState<TabSaveData>,
}

impl Default for GuiLayout {
    /// Returns the default window layout containing an initial terminal tab.
    fn default() -> Self {
        Self {
            role: Programmer,
            description: "".to_string(),
            window_layout: DockState::new(vec![TabSaveData::Terminal]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GuiConfig, SessionData, Theme, UserRole};

    #[test]
    fn saves_and_loads_gui_config() {
        let dir = std::env::temp_dir().join(format!("photon-gui-config-{}", std::process::id()));
        let path = dir.join("gui_config.json");
        let legacy_path = dir.join("session.json");
        let config = GuiConfig {
            theme: Theme::Light,
            last_ip_address: "192.168.1.8".to_string(),
            session: SessionData {
                token: Some(42),
                username: "Test User".to_string(),
                role: UserRole::Showrunner,
            },
        };

        assert!(config.save(&path));
        let loaded = GuiConfig::load(&path, &legacy_path);

        assert_eq!(loaded.theme, Theme::Light);
        assert_eq!(loaded.last_ip_address, "192.168.1.8");
        assert_eq!(loaded.session.token, Some(42));
        assert_eq!(loaded.session.username, "Test User");
        assert_eq!(loaded.session.role, UserRole::Showrunner);
        assert!(!legacy_path.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn migrates_legacy_session_file() {
        let dir = std::env::temp_dir().join(format!("photon-gui-migration-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("gui_config.json");
        let legacy_path = dir.join("session.json");
        std::fs::write(
            &legacy_path,
            r#"{"token":42,"username":"Test User","role":"Showrunner"}"#,
        )
        .unwrap();

        let loaded = GuiConfig::load(&path, &legacy_path);

        assert_eq!(loaded.session.token, Some(42));
        assert_eq!(loaded.session.username, "Test User");
        assert_eq!(loaded.session.role, UserRole::Showrunner);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
