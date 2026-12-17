//! Only non-sensitive, per-device preferences belong outside the encrypted vault.
use serde::{Deserialize, Serialize};
/// The auto-lock choices in minutes. 0 locks only when the device locks, sleeps or switches user: offered where the
/// system always reports that (macOS, Windows); Linux desktops, whose lock detection depends on the desktop, and phones
/// keep an idle timer.
pub const AUTO_LOCK_MINUTES: &[u64] =
    if cfg!(any(target_os = "macos", target_os = "windows")) { &[1, 5, 15, 30, 0] } else { &[1, 5, 15, 30] };
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Language {
    #[default]
    System,
    En,
    Hans,
    Hant,
}
/// When the Dock (macOS) shows the app; other desktops always show a taskbar entry while a window is open.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DockIcon {
    Always,
    #[default]
    MainWindow,
    Never,
}
/// A global shortcut: a platform virtual key code and modifier bits (macOS: Carbon `cmdKey` 0x100, `shiftKey` 0x200,
/// `optionKey` 0x800, `controlKey` 0x1000).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotkey {
    pub key: u16,
    pub modifiers: u32,
}
/// Command+Option on macOS and Linux (Super there). Ctrl+Alt on Windows: the Windows key belongs to the shell.
const DEFAULT_HOTKEY_MODIFIERS: u32 = if cfg!(target_os = "windows") { 0x1000 | 0x800 } else { 0x100 | 0x800 };
/// What Windows shipped before Ctrl+Alt: Win+Alt, stored as Command+Option.
#[cfg(target_os = "windows")]
const WINDOWS_WIN_ALT: u32 = 0x100 | 0x800;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub language: Language,
    pub appearance: Appearance,
    /// macOS: the windows' see-through materials and Liquid Glass (default on); off, every surface is opaque.
    pub transparency: bool,
    pub cards: bool,
    pub auto_lock_minutes: u64,
    /// The core's wait curve after repeated wrong passwords. Turning it off needs the master password.
    pub failure_delay: bool,
    /// Menu bar (macOS) or notification-area (Windows/Linux) icon.
    pub tray_icon: bool,
    pub dock_icon: DockIcon,
    /// Start without opening the main window; only the tray entry appears.
    pub background_launch: bool,
    /// Biometric unlock where the hardware is present (default on where enrollment is silent; off on Windows, where
    /// enabling it opens a Windows Hello prompt).
    pub touch_id: bool,
    /// Opens the menu bar panel (default ⌥⌘Z; Ctrl+Alt+Z on Windows).
    pub hotkey_panel: Option<Hotkey>,
    /// Brings up the main window (default ⌥⌘X; Ctrl+Alt+X on Windows).
    pub hotkey_main: Option<Hotkey>,
    /// Selects a QR code on screen and imports it (default ⌥⌘A; Ctrl+Alt+A on Windows).
    pub hotkey_capture: Option<Hotkey>,
    /// The menu bar panel's account scope: one category, or all accounts. A deleted category reads as all.
    pub menu_bar_category: Option<uuid::Uuid>,
    /// Fetch icons from websites when accounts are added or their website changes (default on).
    pub site_icons: bool,
    /// Daily update checks: `None` until the user answers the question asked on the second launch.
    pub update_checks: Option<bool>,
    /// A newer version downloads in the background and installs when the app quits.
    pub update_downloads: bool,
    /// Launches so far (the update question waits for the second).
    pub launches: u32,
    /// When updates were last checked (Unix ms).
    pub last_update_check_ms: i64,
    /// The version the user chose to skip (major, minor, patch): automatic checks don't offer it.
    pub skipped_update: Option<(u32, u32, u32)>,
    /// The third-party plugin interface (Alfred, Raycast, Tinycast through AppleScript; macOS). Off by default.
    pub launcher: bool,
    /// Reminds to change the keys of accounts added [`Self::key_reminder_days`] ago or more (default on).
    pub key_reminders: bool,
    /// One of [`safay_core::reminder::DAYS`].
    pub key_reminder_days: u32,
    /// The last key reminder shown on this device (Unix ms) and its newest due account's creation time.
    pub key_reminder_shown_ms: i64,
    pub key_reminder_newest_ms: i64,
    /// Added to this device's clock for codes only (ms): a time check's result the user chose to use
    /// ([`crate::time_check`]). 0 uses the system clock.
    pub code_time_offset_ms: i64,
    /// When that offset was taken (Unix ms), shown in Settings; 0 with no offset.
    pub code_time_set_ms: i64,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: Language::System,
            appearance: Appearance::System,
            transparency: true,
            cards: true,
            auto_lock_minutes: 5,
            failure_delay: true,
            tray_icon: true,
            dock_icon: DockIcon::MainWindow,
            background_launch: false,
            touch_id: !cfg!(target_os = "windows"),
            hotkey_panel: Some(Hotkey { key: 6, modifiers: DEFAULT_HOTKEY_MODIFIERS }),
            hotkey_main: Some(Hotkey { key: 7, modifiers: DEFAULT_HOTKEY_MODIFIERS }),
            hotkey_capture: Some(Hotkey { key: 0, modifiers: DEFAULT_HOTKEY_MODIFIERS }),
            menu_bar_category: None,
            site_icons: true,
            update_checks: None,
            update_downloads: false,
            launches: 0,
            last_update_check_ms: 0,
            skipped_update: None,
            launcher: false,
            key_reminders: true,
            key_reminder_days: safay_core::reminder::DEFAULT_DAYS,
            key_reminder_shown_ms: 0,
            key_reminder_newest_ms: 0,
            code_time_offset_ms: 0,
            code_time_set_ms: 0,
        }
    }
}
impl Preferences {
    /// Out-of-range values fall back to defaults; the tray and the Dock icon are never both hidden.
    pub fn validated(self) -> Self {
        let mut next = if AUTO_LOCK_MINUTES.contains(&self.auto_lock_minutes) { self } else { Self { auto_lock_minutes: 5, ..self } };
        if !safay_core::reminder::DAYS.contains(&next.key_reminder_days) {
            next.key_reminder_days = safay_core::reminder::DEFAULT_DAYS;
        }
        if !next.tray_icon && next.dock_icon == DockIcon::Never {
            next.dock_icon = DockIcon::MainWindow;
        }
        if !next.tray_icon {
            next.background_launch = false;
        }
        if next.code_time_offset_ms == 0 || next.code_time_offset_ms.abs() > crate::time_check::MAX_OFFSET_MS {
            (next.code_time_offset_ms, next.code_time_set_ms) = (0, 0);
        }
        // Downloading on its own only follows automatic checks.
        if next.update_checks != Some(true) {
            next.update_downloads = false;
        }
        // A shortcut needs at least one of Command, Option or Control, and the two cannot be the same.
        for h in [&mut next.hotkey_panel, &mut next.hotkey_main, &mut next.hotkey_capture] {
            if h.is_some_and(|k| k.modifiers & (0x100 | 0x800 | 0x1000) == 0 || k.key > 0x7f) {
                *h = None;
            }
        }
        if next.hotkey_panel.is_some() && next.hotkey_panel == next.hotkey_main {
            next.hotkey_main = None;
        }
        if next.hotkey_capture.is_some() && (next.hotkey_capture == next.hotkey_panel || next.hotkey_capture == next.hotkey_main) {
            next.hotkey_capture = None;
        }
        // The factory Win+Alt+Z, X and A set becomes Ctrl+Alt. A combination someone recorded, including the Windows
        // key, stays.
        #[cfg(target_os = "windows")]
        if [next.hotkey_panel, next.hotkey_main, next.hotkey_capture]
            == [
                Some(Hotkey { key: 6, modifiers: WINDOWS_WIN_ALT }),
                Some(Hotkey { key: 7, modifiers: WINDOWS_WIN_ALT }),
                Some(Hotkey { key: 0, modifiers: WINDOWS_WIN_ALT }),
            ]
        {
            next.hotkey_panel = Some(Hotkey { key: 6, modifiers: DEFAULT_HOTKEY_MODIFIERS });
            next.hotkey_main = Some(Hotkey { key: 7, modifiers: DEFAULT_HOTKEY_MODIFIERS });
            next.hotkey_capture = Some(Hotkey { key: 0, modifiers: DEFAULT_HOTKEY_MODIFIERS });
        }
        next
    }
}

#[cfg(test)]
mod capture_and_scope_tests {
    use super::*;
    #[test]
    fn older_files_read_with_new_defaults() {
        let p: Preferences = serde_json::from_str(r#"{"cards":false}"#).unwrap();
        assert!(!p.cards);
        assert_eq!(p.hotkey_capture, Some(Hotkey { key: 0, modifiers: DEFAULT_HOTKEY_MODIFIERS }));
        assert_eq!(p.menu_bar_category, None);
        assert_eq!((p.key_reminders, p.key_reminder_days, p.key_reminder_shown_ms), (true, 180, 0));
    }
    #[test]
    fn key_reminder_days_are_one_of_the_choices() {
        assert_eq!(Preferences { key_reminder_days: 60, ..Default::default() }.validated().key_reminder_days, 60);
        assert_eq!(Preferences { key_reminder_days: 7, ..Default::default() }.validated().key_reminder_days, 180);
    }
    #[cfg(target_os = "windows")]
    #[test]
    fn a_saved_win_alt_factory_set_is_read_as_ctrl_alt() {
        let factory = |key| Some(Hotkey { key, modifiers: WINDOWS_WIN_ALT });
        let saved =
            Preferences { hotkey_panel: factory(6), hotkey_main: factory(7), hotkey_capture: factory(0), ..Default::default() }.validated();
        let ctrl_alt = |key| Some(Hotkey { key, modifiers: DEFAULT_HOTKEY_MODIFIERS });
        assert_eq!((saved.hotkey_panel, saved.hotkey_main, saved.hotkey_capture), (ctrl_alt(6), ctrl_alt(7), ctrl_alt(0)));
        assert_eq!(saved.validated(), saved);
        // One different key means the set was chosen, so the Windows key stays on all three.
        let chosen = Preferences { hotkey_panel: factory(6), hotkey_main: factory(16), hotkey_capture: factory(0), ..Default::default() }
            .validated();
        assert_eq!((chosen.hotkey_panel, chosen.hotkey_main, chosen.hotkey_capture), (factory(6), factory(16), factory(0)));
        let cleared = Preferences { hotkey_capture: None, ..chosen }.validated();
        assert_eq!((cleared.hotkey_panel, cleared.hotkey_capture), (factory(6), None));
    }
    #[test]
    fn capture_shortcut_never_duplicates_another() {
        let mut p = Preferences::default();
        p.hotkey_capture = p.hotkey_panel;
        assert_eq!(p.validated().hotkey_capture, None);
        let p = Preferences { hotkey_capture: Some(Hotkey { key: 0, modifiers: 0x200 }), ..Default::default() };
        assert_eq!(p.validated().hotkey_capture, None, "Shift alone is not enough");
    }
    #[test]
    fn menu_bar_scope_round_trips() {
        let id = uuid::Uuid::from_u128(7);
        let p = Preferences { menu_bar_category: Some(id), ..Default::default() };
        let back: Preferences = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back.menu_bar_category, Some(id));
    }
}

#[cfg(test)]
mod update_tests {
    use super::*;
    #[test]
    fn update_settings_default_to_asking_and_need_checks_for_downloads() {
        let p: Preferences = serde_json::from_str(r#"{"cards":true}"#).unwrap();
        assert_eq!((p.update_checks, p.update_downloads, p.launches), (None, false, 0));
        let p = Preferences { update_checks: Some(false), update_downloads: true, ..Default::default() }.validated();
        assert!(!p.update_downloads);
        let p = Preferences { update_checks: Some(true), update_downloads: true, ..Default::default() }.validated();
        assert!(p.update_downloads);
    }
    #[test]
    fn code_time_offset_stays_within_a_day() {
        let day = crate::time_check::MAX_OFFSET_MS;
        for offset in [-day, -64_000, 64_000, day] {
            let p = Preferences { code_time_offset_ms: offset, code_time_set_ms: 1, ..Default::default() }.validated();
            assert_eq!((p.code_time_offset_ms, p.code_time_set_ms), (offset, 1));
        }
        for offset in [-day - 1, 0, day + 1] {
            let p = Preferences { code_time_offset_ms: offset, code_time_set_ms: 1, ..Default::default() }.validated();
            assert_eq!((p.code_time_offset_ms, p.code_time_set_ms), (0, 0));
        }
    }
    #[test]
    fn auto_lock_takes_the_offered_times_only() {
        for &minutes in AUTO_LOCK_MINUTES {
            assert_eq!(Preferences { auto_lock_minutes: minutes, ..Default::default() }.validated().auto_lock_minutes, minutes);
        }
        assert_eq!(Preferences { auto_lock_minutes: 60, ..Default::default() }.validated().auto_lock_minutes, 5);
    }
}
