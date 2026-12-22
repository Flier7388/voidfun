//! Interface preferences kept across restarts, in `ui.json` beside the
//! session. They belong to the installation, not to an account, so logout
//! leaves them.

use std::path::Path;
use std::sync::{LazyLock, Mutex};

use serde::{Deserialize, Serialize};

use crate::i18n;
use crate::matrix_worker::{app_data_dir, ensure_private_dir};
use crate::theme;

const FILE: &str = "ui.json";

/// Smallest interface scale.
pub const SCALE_MIN: f64 = 0.2;
/// Largest interface scale.
pub const SCALE_MAX: f64 = 2.0;

/// Rounds to the 0.10 step and clamps to the allowed range.
pub fn snap_scale(scale: f64) -> f64 {
    if !scale.is_finite() {
        return 1.0;
    }
    ((scale * 10.0).round() / 10.0).clamp(SCALE_MIN, SCALE_MAX)
}

/// What the user has chosen for the interface.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiSettings {
    /// Interface scale, 1.0 = the design size.
    pub scale: f64,
    /// Width of the room list when shown.
    pub lobby_width: f64,
    /// Whether the room list was dragged shut.
    pub lobby_hidden: bool,
    /// Width of the People column.
    pub members_width: f64,
    /// Whether the People column is open.
    pub members_open: bool,
    /// A language code, or `system`.
    pub language: String,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            scale: 1.0,
            lobby_width: theme::LOBBY_WIDTH,
            lobby_hidden: false,
            members_width: theme::MEMBERS_WIDTH,
            members_open: true,
            language: i18n::SYSTEM.to_owned(),
        }
    }
}

impl UiSettings {
    /// Brings a hand-edited or outdated file back into range.
    fn sanitized(mut self) -> Self {
        let width = |value: f64, min: f64, max: f64, default: f64| {
            if value.is_finite() {
                value.clamp(min, max)
            } else {
                default
            }
        };
        self.scale = snap_scale(self.scale);
        self.lobby_width = width(
            self.lobby_width,
            theme::LOBBY_MIN_WIDTH,
            theme::LOBBY_MAX_WIDTH,
            theme::LOBBY_WIDTH,
        );
        self.members_width = width(
            self.members_width,
            theme::MEMBERS_MIN_WIDTH,
            theme::MEMBERS_MAX_WIDTH,
            theme::MEMBERS_WIDTH,
        );
        self
    }
}

fn load_from(dir: &Path) -> UiSettings {
    std::fs::read(dir.join(FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<UiSettings>(&bytes).ok())
        .unwrap_or_default()
        .sanitized()
}

fn save_to(dir: &Path, settings: &UiSettings) -> std::io::Result<()> {
    use std::io::Write;
    ensure_private_dir(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(&serde_json::to_vec_pretty(settings)?)?;
    file.persist(dir.join(FILE))?;
    Ok(())
}

static CURRENT: LazyLock<Mutex<UiSettings>> = LazyLock::new(|| {
    // Tests must not read the developer's own preferences.
    let settings = if cfg!(test) {
        UiSettings::default()
    } else {
        app_data_dir().map_or_else(|_| UiSettings::default(), |dir| load_from(&dir))
    };
    Mutex::new(settings)
});

/// The current preferences.
pub fn get() -> UiSettings {
    CURRENT.lock().unwrap().clone()
}

/// The current scale, without cloning the rest.
pub fn scale() -> f64 {
    CURRENT.lock().unwrap().scale
}

/// Changes the preferences and writes them out. A write failure is logged:
/// the change still holds until the app closes.
pub fn update(change: impl FnOnce(&mut UiSettings)) {
    let mut settings = CURRENT.lock().unwrap();
    let before = settings.clone();
    change(&mut settings);
    if *settings == before || cfg!(test) {
        return;
    }
    if let Err(error) = app_data_dir().and_then(|dir| save_to(&dir, &settings)) {
        tracing::warn!(%error, "could not save the interface settings");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let settings = UiSettings {
            scale: 1.3,
            lobby_width: 333.0,
            lobby_hidden: true,
            members_width: 222.0,
            members_open: false,
            language: "ru".to_owned(),
        };
        save_to(dir.path(), &settings).unwrap();
        assert_eq!(load_from(dir.path()), settings);
    }

    #[test]
    fn a_broken_or_out_of_range_file_is_repaired() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), "not json").unwrap();
        assert_eq!(load_from(dir.path()), UiSettings::default());
        std::fs::write(
            dir.path().join(FILE),
            r#"{"scale": 9, "lobby_width": 1, "members_width": 9000}"#,
        )
        .unwrap();
        let loaded = load_from(dir.path());
        assert_eq!(loaded.scale, SCALE_MAX);
        assert_eq!(loaded.lobby_width, theme::LOBBY_MIN_WIDTH);
        assert_eq!(loaded.members_width, theme::MEMBERS_MAX_WIDTH);
    }

    #[test]
    fn scale_moves_in_tenths() {
        assert_eq!(snap_scale(1.0499), 1.0);
        assert_eq!(snap_scale(0.0), SCALE_MIN);
        assert_eq!(snap_scale(1.26), 1.3);
        assert_eq!(snap_scale(f64::NAN), 1.0);
    }
}
