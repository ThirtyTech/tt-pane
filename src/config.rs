mod compat;

use crate::geometry::Action;
use anyhow::{Context, Result, ensure};
use global_hotkey::hotkey::HotKey;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub action: Action,
    pub shortcut: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub version: u32,
    #[serde(default)]
    pub gaps: crate::geometry::SnapGaps,
    /// Start tt-pane when the user signs in. On by default.
    #[serde(default = "enabled")]
    pub launch_at_login: bool,
    /// Tray / menu-bar icon style (macOS and Linux; Windows always uses color).
    #[serde(default)]
    pub tray_icon: TrayIconStyle,
    #[serde(default)]
    pub center_layout: CenterLayout,
    #[serde(default)]
    pub tiling: Tiling,
    #[serde(default)]
    pub growth: Growth,
    #[serde(default)]
    pub width_resize: WidthResize,
    #[serde(default)]
    pub focus: Focus,
    #[serde(default)]
    pub animation: Animation,
    #[serde(default)]
    pub dock: Dock,
    pub bindings: Vec<Binding>,
}

fn enabled() -> bool {
    true
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TilingLayout {
    #[default]
    Dwindle,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tiling {
    pub enabled: bool,
    pub layout: TilingLayout,
    pub default_split_ratio: f64,
    pub split_width_multiplier: f64,
    pub preserve_split: bool,
    /// Retired: snaps always float and keep their space. Accepted so older
    /// configurations still load; never written back.
    #[serde(rename = "snap_rearranges", skip_serializing)]
    pub retired_snap_rearranges: bool,
    /// Exact executable basenames, matched without ASCII case sensitivity.
    pub float_apps: Vec<String>,
}

impl Default for Tiling {
    fn default() -> Self {
        Self {
            enabled: false,
            layout: TilingLayout::Dwindle,
            default_split_ratio: 0.5,
            split_width_multiplier: 1.0,
            preserve_split: true,
            retired_snap_rearranges: false,
            float_apps: Vec::new(),
        }
    }
}

impl Tiling {
    pub fn tree(&self) -> Result<crate::platform::tiling::Dwindle> {
        crate::platform::tiling::Dwindle::new(
            self.default_split_ratio,
            self.split_width_multiplier,
            self.preserve_split,
        )
        .map_err(|_| anyhow::anyhow!("Invalid tiling split settings"))
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CenterLayout {
    #[default]
    Offset,
    Stack,
}

/// How the tray (Linux) or menu-bar (macOS) icon is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrayIconStyle {
    /// The full-color app icon.
    Color,
    /// A single-color silhouette: a template image macOS tints to match the
    /// menu bar, and a white one on Linux for dark panels such as GNOME's.
    Monochrome,
}

impl Default for TrayIconStyle {
    /// Monochrome matches the macOS menu bar; Linux keeps the color icon.
    fn default() -> Self {
        if cfg!(target_os = "macos") {
            Self::Monochrome
        } else {
            Self::Color
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Growth {
    pub percent: u32,
    pub steps: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WidthResize {
    pub percent: u32,
}

/// Animated snapping. On by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Animation {
    pub enabled: bool,
    /// Total time of one snap, in milliseconds (50 to 1000).
    pub duration_ms: u32,
}

impl Default for Animation {
    fn default() -> Self {
        Self {
            enabled: true,
            duration_ms: 160,
        }
    }
}

impl Animation {
    pub const DURATION_RANGE: std::ops::RangeInclusive<u32> = 50..=1000;

    /// The animation length when snaps animate.
    pub fn duration(&self) -> Option<std::time::Duration> {
        self.enabled
            .then(|| std::time::Duration::from_millis(self.duration_ms.into()))
    }
}

/// Experimental dock panel with live window previews (Windows, macOS and GNOME). Off by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Dock {
    pub enabled: bool,
    pub edge: crate::dock::DockEdge,
    /// The end of the edge the panel grows from as windows are docked.
    pub fill: crate::dock::DockFill,
    /// The panel's share of the monitor's height (top, bottom) or width (sides).
    pub size_percent: u32,
    /// Park docked windows with a corner left on screen under the panel, so
    /// Chrome and other Chromium apps keep drawing them and their previews
    /// stay current. Off parks them fully off screen, where those apps stop
    /// drawing, which saves power (on battery, say) but freezes their previews.
    pub live_previews: bool,
    /// Keep the panel above floating windows. Off, floating windows can cover
    /// it. Maximized and full-screen windows cover it either way, and snapped
    /// windows keep clear of it.
    pub always_on_top: bool,
}

impl Default for Dock {
    fn default() -> Self {
        Self {
            enabled: false,
            edge: crate::dock::DockEdge::Bottom,
            fill: crate::dock::DockFill::Start,
            size_percent: 10,
            live_previews: true,
            always_on_top: true,
        }
    }
}

impl Dock {
    pub const SIZE_RANGE: std::ops::RangeInclusive<u32> = 5..=40;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "FocusInput")]
pub struct Focus {
    pub include_middle_windows: bool,
    pub visibility_filter_enabled: bool,
    pub minimum_visible_percent: u32,
    /// Send centered windows behind all others when an edge-snapped one is focused.
    pub lower_centered_windows: bool,
    pub glow_enabled: bool,
    pub glow_color: String,
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct FocusInput {
    include_middle_windows: Option<bool>,
    visibility_filter_enabled: Option<bool>,
    minimum_visible_percent: Option<u32>,
    include_obscured: Option<bool>,
    lower_centered_windows: Option<bool>,
    glow_enabled: Option<bool>,
    glow_color: Option<String>,
}

impl From<FocusInput> for Focus {
    fn from(input: FocusInput) -> Self {
        let defaults = Self::default();
        Self {
            include_middle_windows: input.include_middle_windows.unwrap_or(false),
            visibility_filter_enabled: input.visibility_filter_enabled.unwrap_or(false),
            minimum_visible_percent: input.minimum_visible_percent.unwrap_or_else(|| {
                if input.include_obscured == Some(false) {
                    50
                } else {
                    10
                }
            }),
            lower_centered_windows: input.lower_centered_windows.unwrap_or(false),
            glow_enabled: input.glow_enabled.unwrap_or(defaults.glow_enabled),
            glow_color: input.glow_color.unwrap_or(defaults.glow_color),
        }
    }
}

impl Default for Focus {
    fn default() -> Self {
        Self {
            include_middle_windows: false,
            visibility_filter_enabled: false,
            minimum_visible_percent: 10,
            lower_centered_windows: false,
            glow_enabled: true,
            glow_color: "#F2F0E8".into(),
        }
    }
}

impl Focus {
    pub fn glow_rgb(&self) -> Option<u32> {
        let hex = self.glow_color.strip_prefix('#')?;
        (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| u32::from_str_radix(hex, 16).ok())
            .flatten()
    }
}

impl Default for WidthResize {
    fn default() -> Self {
        Self { percent: 25 }
    }
}

impl Default for Growth {
    fn default() -> Self {
        Self {
            percent: 15,
            steps: 3,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        let keys = [
            "1",
            "2",
            "8",
            "5",
            "7",
            "9",
            "4",
            "6",
            "3",
            "0",
            "-",
            "=",
            ".",
            "ArrowUp",
            "ArrowDown",
            "h",
            "j",
            "k",
            "l",
        ];
        Self {
            version: 1,
            gaps: crate::geometry::SnapGaps::default(),
            launch_at_login: true,
            center_layout: CenterLayout::default(),
            tiling: Tiling::default(),
            tray_icon: TrayIconStyle::default(),
            growth: Growth::default(),
            width_resize: WidthResize::default(),
            focus: Focus::default(),
            animation: Animation::default(),
            dock: Dock::default(),
            bindings: Action::ALL
                .into_iter()
                .zip(keys.into_iter().map(Some).chain(std::iter::repeat(None)))
                .map(|(action, key)| Binding {
                    action,
                    shortcut: key.map_or_else(
                        || tiling_default_shortcut(action).unwrap_or_default().into(),
                        |key| format!("Ctrl+Alt+{key}"),
                    ),
                })
                .collect(),
        }
    }
}

// Windows-only defaults, except the dock's. Tiling uses Hyprland-style
// Super+Shift; the dock uses Ctrl+Alt+D beside the
// positioning keys, and Ctrl+Alt+P to pick a docked window. Tiling defaults are
// Windows-only, as Super+Shift letters belong to the shell on GNOME and to apps
// (Cmd) on macOS. Windows reserves Win+Shift+S/T/P/R/X, so the split toggle uses
// O (orientation) and toggle-tiling uses G (grid). Resize mode uses E, since R is taken.
fn tiling_default_shortcut(action: Action) -> Option<&'static str> {
    if cfg!(any(target_os = "linux", target_os = "macos")) {
        return match action {
            Action::Dock => Some("Ctrl+Alt+d"),
            Action::DockPick => Some("Ctrl+Alt+p"),
            _ => None,
        };
    }
    if !cfg!(windows) {
        return None;
    }
    Some(match action {
        Action::SwapLeft => "Shift+Super+h",
        Action::SwapDown => "Shift+Super+j",
        Action::SwapUp => "Shift+Super+k",
        Action::SwapRight => "Shift+Super+l",
        Action::ToggleFloat => "Shift+Super+f",
        Action::ToggleSplit => "Shift+Super+o",
        Action::ToggleTiling => "Shift+Super+g",
        Action::ResizeMode => "Shift+Super+e",
        Action::Dock => "Ctrl+Alt+d",
        Action::DockPick => "Ctrl+Alt+p",
        _ => return None,
    })
}

impl Config {
    pub fn path() -> Result<PathBuf> {
        let path = directories::ProjectDirs::from("", "", "tt-pane")
            .context("Could not locate the user configuration directory")?
            .config_dir()
            .join("config.toml");
        // Keep existing settings and adjacent cycle state usable after the rebrand.
        let legacy = directories::ProjectDirs::from("", "", "stile")
            .context("Could not locate the user configuration directory")?
            .config_dir()
            .join("config.toml");
        Self::existing_config_path(path, legacy)
    }

    fn existing_config_path(path: PathBuf, legacy: PathBuf) -> Result<PathBuf> {
        if !path.try_exists()? && legacy.try_exists()? {
            return Ok(legacy);
        }
        Ok(path)
    }

    /// Load settings, printing a warning for each entry this build skipped.
    pub fn load(path: &Path) -> Result<Self> {
        let (config, warnings) = Self::load_with_warnings(path)?;
        for warning in warnings {
            eprintln!("Warning: {} ({})", warning, path.display());
        }
        Ok(config)
    }

    /// Settings from another build (e.g. a branch with newer actions) must not
    /// prevent launch. Unsupported entries are skipped and invalid values reset.
    /// Only unreadable TOML or an unsupported format version is an error.
    pub fn load_with_warnings(path: &Path) -> Result<(Self, Vec<String>)> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok((Self::default(), Vec::new()));
            }
            Err(error) => return Err(error).with_context(|| format!("Read {}", path.display())),
        };
        let raw: toml::Table = text.parse().context("Invalid configuration TOML")?;
        let mut warnings = Vec::new();
        let raw = compat::sanitize(raw, &mut warnings);
        let mut config: Self = toml::Value::Table(raw)
            .try_into()
            .context("Invalid configuration TOML")?;
        ensure!(
            config.version == 1,
            "Unsupported configuration version {}",
            config.version
        );
        config.normalize_letter_keys();
        config.repair(&mut warnings);
        config.add_missing_bindings(|action| {
            action.focuses()
                || action.is_tiling()
                || action == Action::ResizeMode
                || action == Action::Dock
                || action == Action::DockPick
        });
        config.validate()?;
        Ok((config, warnings))
    }

    /// Reset out-of-range values and drop conflicting shortcuts, mirroring `validate`.
    fn repair(&mut self, warnings: &mut Vec<String>) {
        let defaults = Self::default();
        let mut reset = |invalid: bool, name: &str| {
            if invalid {
                warnings.push(format!("Using the default for out-of-range `{name}`"));
            }
            invalid
        };
        if reset(self.gaps.inner > 100 || self.gaps.outer > 100, "gaps") {
            self.gaps = defaults.gaps;
        }
        if reset(
            self.focus.minimum_visible_percent > 99,
            "focus.minimum_visible_percent",
        ) {
            self.focus.minimum_visible_percent = defaults.focus.minimum_visible_percent;
        }
        if reset(
            !Animation::DURATION_RANGE.contains(&self.animation.duration_ms),
            "animation.duration_ms",
        ) {
            self.animation.duration_ms = defaults.animation.duration_ms;
        }
        if reset(
            !Dock::SIZE_RANGE.contains(&self.dock.size_percent),
            "dock.size_percent",
        ) {
            self.dock.size_percent = defaults.dock.size_percent;
        }
        if reset(self.focus.glow_rgb().is_none(), "focus.glow_color") {
            self.focus.glow_color = defaults.focus.glow_color;
        }
        if reset(
            !(1..=99).contains(&self.width_resize.percent),
            "width_resize.percent",
        ) {
            self.width_resize = defaults.width_resize;
        }
        if reset(
            !(1..=100).contains(&self.growth.percent) || self.growth.steps > 20,
            "growth",
        ) {
            self.growth = defaults.growth;
        }
        let mut actions = HashSet::new();
        let mut keys = HashSet::new();
        self.bindings.retain_mut(|binding| {
            let name = binding.action.name();
            if !actions.insert(binding.action) {
                warnings.push(format!("Ignoring duplicate binding for {name}"));
                return false;
            }
            if binding.shortcut.is_empty() {
                return true;
            }
            let problem = match binding.shortcut.parse::<HotKey>() {
                Err(_) => Some("is not supported"),
                Ok(key) if key.mods.is_empty() => Some("needs a modifier"),
                Ok(key) if !keys.insert(key.id()) => Some("is already used"),
                Ok(_) => None,
            };
            if let Some(problem) = problem {
                warnings.push(format!(
                    "Unbinding {name}: shortcut {} {problem}",
                    binding.shortcut
                ));
                binding.shortcut.clear();
            }
            true
        });
    }

    // Match the recorder, which stores letter keys in lowercase.
    fn normalize_letter_keys(&mut self) {
        for binding in &mut self.bindings {
            if let Some((mods, key)) = binding.shortcut.rsplit_once('+')
                && key.len() == 1
                && key.as_bytes()[0].is_ascii_uppercase()
            {
                binding.shortcut = format!("{mods}+{}", key.to_ascii_lowercase());
            }
        }
    }

    // Introduce new defaults without overriding custom or disabled actions.
    // A default already assigned to another action stays unbound in Settings.
    fn add_missing_bindings(&mut self, include: impl Fn(Action) -> bool) {
        for mut binding in Self::default()
            .bindings
            .into_iter()
            .filter(|b| include(b.action))
        {
            if self.bindings.iter().any(|b| b.action == binding.action) {
                continue;
            }
            if let Ok(key) = binding.shortcut.parse::<HotKey>()
                && self.bindings.iter().any(|b| {
                    b.shortcut
                        .parse::<HotKey>()
                        .is_ok_and(|k| k.id() == key.id())
                })
            {
                binding.shortcut.clear();
            }
            self.bindings.push(binding);
        }
    }

    pub fn validate(&self) -> Result<()> {
        self.tiling.tree()?;
        ensure!(
            (0.1..=10.0).contains(&self.tiling.split_width_multiplier),
            "Tiling split width multiplier must be between 0.1 and 10"
        );
        ensure!(
            self.tiling.float_apps.len() <= 128
                && self
                    .tiling
                    .float_apps
                    .iter()
                    .all(|app| !app.trim().is_empty()
                        && app.len() <= 260
                        && !app.contains(['/', '\\', '*', '?'])),
            "Tiling float_apps must contain at most 128 executable basenames (no paths or wildcards)"
        );
        ensure!(
            self.gaps.inner <= 100 && self.gaps.outer <= 100,
            "Window gaps must be between 0 and 100"
        );
        ensure!(
            Animation::DURATION_RANGE.contains(&self.animation.duration_ms),
            "Animation duration must be between 50 and 1000 ms"
        );
        ensure!(
            Dock::SIZE_RANGE.contains(&self.dock.size_percent),
            "Dock size must be between 5% and 40% of the screen"
        );
        ensure!(
            self.focus.minimum_visible_percent <= 99,
            "Focus visibility percentage must be between 0 and 99"
        );
        ensure!(
            self.focus.glow_rgb().is_some(),
            "Focus glow color must be #RRGGBB"
        );
        ensure!(
            (1..=99).contains(&self.width_resize.percent),
            "Width adjustment percentage must be between 1 and 99"
        );
        ensure!(
            (1..=100).contains(&self.growth.percent),
            "Growth percentage must be between 1 and 100"
        );
        ensure!(
            self.growth.steps <= 20,
            "Growth steps must be between 0 and 20 (0 disables growth)"
        );
        ensure!(
            self.version == 1,
            "Unsupported configuration version {}",
            self.version
        );
        let mut actions = HashSet::new();
        let mut keys = HashSet::new();
        for binding in &self.bindings {
            ensure!(
                actions.insert(binding.action),
                "Duplicate action {}",
                binding.action.name()
            );
            if binding.shortcut.is_empty() {
                continue;
            }
            let key: HotKey = binding
                .shortcut
                .parse()
                .with_context(|| format!("Invalid shortcut for {}", binding.action.name()))?;
            ensure!(
                !key.mods.is_empty(),
                "Shortcut {} needs a modifier",
                binding.shortcut
            );
            ensure!(
                keys.insert(key.id()),
                "Duplicate shortcut {}",
                binding.shortcut
            );
        }
        Ok(())
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        std::fs::create_dir_all(parent)?;
        let mut document = toml::Table::try_from(self)?;
        // Keep entries another build (e.g. a different branch) understands.
        if let Ok(existing) = std::fs::read_to_string(path) {
            compat::preserve_foreign(&existing, &mut document);
        }
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(toml::to_string_pretty(&document)?.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(path).map_err(|e| e.error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tiling_defaults_migrate_and_roundtrip_without_enabling_shortcuts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "version = 1\nbindings = []").unwrap();
        let mut config = Config::load(&path).unwrap();
        assert_eq!(config.tiling, Tiling::default());
        for action in Action::TILING {
            let expected = tiling_default_shortcut(action).unwrap_or_default();
            assert!(
                config
                    .bindings
                    .iter()
                    .any(|b| b.action == action && b.shortcut == expected)
            );
        }
        // Explicitly disabled tiling bindings and taken keys stay unbound.
        std::fs::write(
            &path,
            "version = 1\n[[bindings]]\naction = 'swap-left'\nshortcut = ''\n\
             [[bindings]]\naction = 'left'\nshortcut = 'Shift+Super+j'",
        )
        .unwrap();
        let migrated = Config::load(&path).unwrap();
        for action in [Action::SwapLeft, Action::SwapDown] {
            assert!(
                migrated
                    .bindings
                    .iter()
                    .any(|b| b.action == action && b.shortcut.is_empty())
            );
        }
        if cfg!(windows) {
            assert!(
                Config::default()
                    .bindings
                    .iter()
                    .all(|b| { b.shortcut.is_empty() || b.shortcut.parse::<HotKey>().is_ok() })
            );
        }
        config.tiling = Tiling {
            enabled: true,
            default_split_ratio: 0.6,
            split_width_multiplier: 1.4,
            preserve_split: false,
            float_apps: vec!["notepad.exe".into()],
            ..Tiling::default()
        };
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap().tiling, config.tiling);
        for ratio in [0.0, 1.0, f64::NAN, f64::INFINITY] {
            let mut invalid = config.clone();
            invalid.tiling.default_split_ratio = ratio;
            assert!(invalid.validate().is_err());
        }
        for multiplier in [0.0, 11.0, f64::NAN, f64::INFINITY] {
            let mut invalid = config.clone();
            invalid.tiling.split_width_multiplier = multiplier;
            assert!(invalid.validate().is_err());
        }
        for app in ["", " ", "C:\\app.exe", "*.exe"] {
            let mut invalid = config.clone();
            invalid.tiling.float_apps = vec![app.into()];
            assert!(invalid.validate().is_err());
        }
        assert!(
            toml::from_str::<Config>("version=1\nbindings=[]\n[tiling]\nlayout='master'").is_err()
        );
    }
    #[test]
    fn retired_snap_rearranges_still_loads_and_is_not_written_back() {
        let config: Config = toml::from_str(
            "version=1
bindings=[]
[tiling]
snap_rearranges=true",
        )
        .unwrap();
        assert!(
            !toml::to_string(&config)
                .unwrap()
                .contains("snap_rearranges")
        );
    }
    #[test]
    fn existing_configs_keep_bindings_and_gain_default_growth() {
        let config: Config = toml::from_str(
            "version = 1\n[[bindings]]\naction = 'left'\nshortcut = 'Ctrl+Alt+Digit1'",
        )
        .unwrap();
        assert_eq!(
            config.growth,
            Growth {
                percent: 15,
                steps: 3
            }
        );
        assert_eq!(config.bindings[0].shortcut, "Ctrl+Alt+Digit1");
        assert_eq!(config.width_resize.percent, 25);
        let partial: Config =
            toml::from_str("version = 1\nbindings = []\n[growth]\npercent = 25").unwrap();
        assert_eq!(
            partial.growth,
            Growth {
                percent: 25,
                steps: 3
            }
        );
    }

    #[test]
    fn center_layout_defaults_and_round_trips() {
        let old: Config = toml::from_str("version = 1\nbindings = []").unwrap();
        assert_eq!(old.center_layout, CenterLayout::Offset);
        assert_eq!(Config::default().center_layout, CenterLayout::Offset);
        for layout in [CenterLayout::Offset, CenterLayout::Stack] {
            let config = Config {
                center_layout: layout,
                ..Config::default()
            };
            let saved = toml::to_string(&config).unwrap();
            let loaded: Config = toml::from_str(&saved).unwrap();
            assert_eq!(loaded.center_layout, layout);
        }
        assert!(
            toml::from_str::<Config>("version = 1\nbindings = []\ncenter_layout = 'invalid'")
                .is_err()
        );
    }

    #[test]
    fn width_shortcuts_and_settings_are_valid_and_persist() {
        let mut config = Config::default();
        for (action, key) in [
            (Action::ShrinkWidth, "Minus"),
            (Action::ExpandWidth, "Equal"),
        ] {
            let binding = config.bindings.iter().find(|b| b.action == action).unwrap();
            let actual: HotKey = binding.shortcut.parse().unwrap();
            let expected: HotKey = format!("Ctrl+Alt+{key}").parse().unwrap();
            assert_eq!(actual.id(), expected.id());
        }
        for percent in [0, 100] {
            config.width_resize.percent = percent;
            assert!(config.validate().is_err());
        }
        config.width_resize.percent = 40;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        config.save(&path).unwrap();
        assert_eq!(
            Config::load(&path).unwrap().width_resize,
            config.width_resize
        );
    }

    #[test]
    fn fill_gap_uses_period() {
        let config = Config::default();
        let binding = config
            .bindings
            .iter()
            .find(|b| b.action == Action::FillGap)
            .unwrap();
        let actual: HotKey = binding.shortcut.parse().unwrap();
        let expected: HotKey = "Ctrl+Alt+Period".parse().unwrap();
        assert_eq!(actual.id(), expected.id());
        config.validate().unwrap();
    }

    #[test]
    fn growth_limits_and_custom_settings_roundtrip() {
        let mut config = Config::default();
        for settings in [
            Growth {
                percent: 0,
                steps: 2,
            },
            Growth {
                percent: 101,
                steps: 2,
            },
            Growth {
                percent: 15,
                steps: 21,
            },
        ] {
            config.growth = settings;
            assert!(config.validate().is_err());
        }
        config.growth = Growth {
            percent: 25,
            steps: 4,
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap().growth, config.growth);
        config.growth.steps = 0;
        config.validate().unwrap();
    }
    #[test]
    fn defaults_roundtrip_and_duplicates_rejected() {
        let mut config = Config::default();
        config.validate().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        config.save(&path).unwrap();
        config.save(&path).unwrap();
        assert_eq!(
            Config::load(&path).unwrap().bindings.len(),
            Action::ALL.len()
        );
        config.bindings[1].shortcut = "Control+Alt+Digit1".into();
        assert!(config.validate().is_err());
    }
    #[test]
    fn invalid_config_is_not_silently_reset() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.toml");
        std::fs::write(&path, "broken").unwrap();
        assert!(Config::load(&path).is_err());
    }

    #[test]
    fn defaults_use_number_row_keys() {
        let config = Config::default();
        for (action, digit) in [(Action::Center, 3), (Action::Top, 8), (Action::Bottom, 5)] {
            let binding = config.bindings.iter().find(|b| b.action == action).unwrap();
            assert_eq!(binding.shortcut, format!("Ctrl+Alt+{digit}"));
        }
        for binding in config.bindings {
            if !Action::POSITIONS.contains(&binding.action) {
                continue;
            }
            let number_row: HotKey = binding.shortcut.parse().unwrap();
            let numpad: HotKey = binding
                .shortcut
                .replace("Alt+", "Alt+Numpad")
                .parse()
                .unwrap();
            assert_ne!(numpad.id(), number_row.id());
        }
    }
}

#[cfg(test)]
mod focus_binding_tests {
    use super::*;
    #[test]
    fn old_configs_gain_vim_defaults_without_overriding_user_bindings() {
        let mut config = Config::default();
        for (action, key) in [
            (Action::FocusLeft, "h"),
            (Action::FocusDown, "j"),
            (Action::FocusUp, "k"),
            (Action::FocusRight, "l"),
        ] {
            assert_eq!(
                config
                    .bindings
                    .iter()
                    .find(|b| b.action == action)
                    .unwrap()
                    .shortcut,
                format!("Ctrl+Alt+{key}")
            );
        }
        config.bindings.retain(|b| !b.action.focuses());
        config.bindings[0].shortcut = "Ctrl+Alt+H".into();
        config.bindings.push(Binding {
            action: Action::FocusDown,
            shortcut: String::new(),
        });
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        config.save(&path).unwrap();
        let loaded = Config::load(&path).unwrap();
        assert_eq!(loaded.bindings[0].shortcut, "Ctrl+Alt+h");
        for action in [Action::FocusLeft, Action::FocusDown] {
            assert!(
                loaded
                    .bindings
                    .iter()
                    .find(|b| b.action == action)
                    .unwrap()
                    .shortcut
                    .is_empty()
            );
        }
        assert_eq!(
            loaded
                .bindings
                .iter()
                .find(|b| b.action == Action::FocusRight)
                .unwrap()
                .shortcut,
            "Ctrl+Alt+l"
        );
        loaded.save(&path).unwrap();
        assert_eq!(
            Config::load(&path).unwrap().bindings.len(),
            loaded.bindings.len()
        );
    }
}

#[cfg(test)]
mod focus_visibility_tests {
    use super::*;
    #[test]
    fn glow_migrates_roundtrips_and_rejects_invalid_colors() {
        let mut config: Config =
            toml::from_str("version = 1\nbindings = []\n[focus]\ninclude_obscured = true").unwrap();
        assert!(config.focus.glow_enabled);
        assert_eq!(config.focus.glow_rgb(), Some(0xf2f0e8));
        config.focus.glow_enabled = false;
        config.focus.glow_color = "#12aBcD".into();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap().focus, config.focus);
        for invalid in ["red", "123456", "#fff", "#1234567", "#gg0000", "#é0000"] {
            config.focus.glow_color = invalid.into();
            assert!(config.validate().is_err(), "{invalid}");
        }
    }
    #[test]
    fn visibility_percentage_defaults_migrates_validates_and_roundtrips() {
        let old: Config = toml::from_str("version = 1\nbindings = []").unwrap();
        assert_eq!(old.focus.minimum_visible_percent, 10);
        assert!(!old.focus.visibility_filter_enabled);
        assert!(!Config::default().focus.visibility_filter_enabled);
        assert_eq!(Config::default().focus.minimum_visible_percent, 10);
        for (settings, expected) in [
            ("glow_enabled = false", 10),
            ("include_obscured = true", 10),
            ("include_obscured = false", 50),
            ("include_obscured = false\nminimum_visible_percent = 25", 25),
        ] {
            let config: Config =
                toml::from_str(&format!("version = 1\nbindings = []\n[focus]\n{settings}"))
                    .unwrap();
            assert_eq!(config.focus.minimum_visible_percent, expected);
            assert!(!config.focus.visibility_filter_enabled);
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        for value in [0, 10, 25, 50, 99] {
            let mut config = old.clone();
            config.focus.minimum_visible_percent = value;
            config.save(&path).unwrap();
            assert_eq!(
                Config::load(&path).unwrap().focus.minimum_visible_percent,
                value
            );
            assert!(
                !std::fs::read_to_string(&path)
                    .unwrap()
                    .contains("include_obscured")
            );
        }
        for enabled in [true, false] {
            let mut config = old.clone();
            config.focus.visibility_filter_enabled = enabled;
            config.focus.minimum_visible_percent = 35;
            config.save(&path).unwrap();
            assert_eq!(Config::load(&path).unwrap().focus, config.focus);
        }
        for value in [100, u32::MAX] {
            let mut config = old.clone();
            config.focus.minimum_visible_percent = value;
            assert!(config.validate().is_err());
        }
    }
}

#[cfg(test)]
mod rebrand_tests {
    use super::*;

    #[test]
    fn existing_settings_survive_rebrand_and_new_location_takes_precedence() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tt-pane/config.toml");
        let legacy = dir.path().join("stile/config.toml");
        assert_eq!(
            Config::existing_config_path(path.clone(), legacy.clone()).unwrap(),
            path
        );
        let mut config = Config::default();
        config.growth.percent = 27;
        config.bindings[0].shortcut.clear();
        config.save(&legacy).unwrap();
        let selected = Config::existing_config_path(path.clone(), legacy.clone()).unwrap();
        assert_eq!(selected, legacy);
        let loaded = Config::load(&selected).unwrap();
        assert_eq!(loaded.growth.percent, 27);
        assert!(loaded.bindings[0].shortcut.is_empty());
        Config::default().save(&path).unwrap();
        assert_eq!(
            Config::existing_config_path(path.clone(), legacy).unwrap(),
            path
        );
    }
}

#[cfg(test)]
mod middle_navigation_tests {
    use super::*;
    #[test]
    fn middle_inclusion_defaults_off_and_roundtrips_explicit_opt_in() {
        assert!(!Focus::default().include_middle_windows);
        let old: Focus = toml::from_str("visibility_filter_enabled = false").unwrap();
        assert!(!old.include_middle_windows);
        let enabled: Focus = toml::from_str("include_middle_windows = true").unwrap();
        assert!(enabled.include_middle_windows);
        assert_eq!(
            toml::from_str::<Focus>(&toml::to_string(&enabled).unwrap()).unwrap(),
            enabled
        );
    }

    #[test]
    fn lowering_centered_windows_defaults_off_and_survives_a_save() {
        assert!(!Focus::default().lower_centered_windows);
        let old: Config =
            toml::from_str("version = 1\nbindings = []\n[focus]\nglow_enabled = false").unwrap();
        assert!(!old.focus.lower_centered_windows);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        for enabled in [true, false] {
            let mut config = old.clone();
            config.focus.lower_centered_windows = enabled;
            config.save(&path).unwrap();
            assert_eq!(Config::load(&path).unwrap().focus, config.focus);
        }
    }
}

#[cfg(test)]
mod launch_at_login_tests {
    use super::*;
    #[test]
    fn launch_at_login_defaults_on_and_roundtrips_opt_out() {
        assert!(Config::default().launch_at_login);
        let old: Config = toml::from_str("version = 1\nbindings = []").unwrap();
        assert!(old.launch_at_login);
        let config = Config {
            launch_at_login: false,
            ..Config::default()
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        config.save(&path).unwrap();
        assert!(!Config::load(&path).unwrap().launch_at_login);
    }
}

#[cfg(test)]
mod gap_tests {
    use super::*;
    use crate::geometry::SnapGaps;

    #[test]
    fn animation_defaults_on_and_repairs_out_of_range_durations() {
        let config: Config = toml::from_str(
            "version = 1
bindings = []",
        )
        .unwrap();
        assert_eq!(config.animation, Animation::default());
        assert_eq!(
            config.animation.duration(),
            Some(std::time::Duration::from_millis(160))
        );
        let off: Config = toml::from_str(
            "version = 1
bindings = []
[animation]
enabled = false",
        )
        .unwrap();
        assert_eq!(off.animation.duration(), None);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "version = 1
bindings = []
[animation]
enabled = true
duration_ms = 5000
",
        )
        .unwrap();
        let (config, warnings) = Config::load_with_warnings(&path).unwrap();
        assert!(config.animation.enabled);
        assert_eq!(
            config.animation.duration(),
            Some(std::time::Duration::from_millis(160))
        );
        assert!(warnings.iter().any(|w| w.contains("animation.duration_ms")));
        let mut invalid = Config::default();
        invalid.animation.duration_ms = 10;
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn dock_defaults_off_parses_edges_and_repairs_out_of_range_sizes() {
        let config: Config = toml::from_str("version = 1\nbindings = []").unwrap();
        assert!(!config.dock.enabled);
        assert_eq!(config.dock.edge, crate::dock::DockEdge::Bottom);
        assert_eq!(config.dock.fill, crate::dock::DockFill::Start);
        assert_eq!(config.dock.size_percent, 10);
        assert!(config.dock.live_previews);
        assert!(config.dock.always_on_top);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "version = 1\nbindings = []\n[dock]\nenabled = true\nedge = \"left\"\nfill = \"end\"\nsize_percent = 90\nlive_previews = false\nalways_on_top = false\n",
        )
        .unwrap();
        let (config, warnings) = Config::load_with_warnings(&path).unwrap();
        assert!(config.dock.enabled);
        assert_eq!(config.dock.edge, crate::dock::DockEdge::Left);
        assert_eq!(config.dock.fill, crate::dock::DockFill::End);
        assert_eq!(config.dock.size_percent, 10);
        assert!(warnings.iter().any(|w| w.contains("dock.size_percent")));
        assert!(!config.dock.live_previews);
        assert!(!config.dock.always_on_top);
        // Older configs gain the dock shortcut without losing their own.
        let dock = config.bindings.iter().find(|b| b.action == Action::Dock);
        assert_eq!(
            dock.map(|b| b.shortcut.as_str()),
            Some(
                if cfg!(any(windows, target_os = "linux", target_os = "macos")) {
                    "Ctrl+Alt+d"
                } else {
                    ""
                }
            )
        );
        let pick = config
            .bindings
            .iter()
            .find(|b| b.action == Action::DockPick);
        assert_eq!(
            pick.map(|b| b.shortcut.as_str()),
            Some(
                if cfg!(any(windows, target_os = "linux", target_os = "macos")) {
                    "Ctrl+Alt+p"
                } else {
                    ""
                }
            )
        );
        let mut invalid = Config::default();
        invalid.dock.size_percent = 4;
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn gaps_migrate_validate_and_persist() {
        let old: Config = toml::from_str("version = 1\nbindings = []").unwrap();
        assert_eq!(
            old.gaps,
            SnapGaps {
                inner: 5,
                outer: 20
            }
        );
        let partial: Config =
            toml::from_str("version = 1\nbindings = []\n[gaps]\ninner = 0").unwrap();
        assert_eq!(
            partial.gaps,
            SnapGaps {
                inner: 0,
                outer: 20
            }
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        for gaps in [
            SnapGaps { inner: 0, outer: 0 },
            SnapGaps {
                inner: 17,
                outer: 100,
            },
        ] {
            let config = Config {
                gaps,
                ..Config::default()
            };
            config.save(&path).unwrap();
            assert_eq!(Config::load(&path).unwrap().gaps, gaps);
        }
        for gaps in [
            SnapGaps {
                inner: 101,
                outer: 0,
            },
            SnapGaps {
                inner: 0,
                outer: u32::MAX,
            },
        ] {
            assert!(
                Config {
                    gaps,
                    ..Config::default()
                }
                .validate()
                .is_err()
            );
        }
    }
}

#[cfg(test)]
mod compat_tests {
    use super::*;

    const OTHER_BRANCH: &str = r#"
version = 1
center_layout = "carousel"
future_mode = true

[gaps]
inner = 500
outer = 10

[focus]
glow_enabled = false
glow_shape = "rounded"

[growth]
percent = 20
steps = "many"

[[bindings]]
action = "left"
shortcut = "Ctrl+Alt+Digit1"

[[bindings]]
action = "future-action"
shortcut = "Ctrl+Alt+KeyF"

[[bindings]]
action = "right"
shortcut = "Ctrl+Alt+Digit1"
"#;

    #[test]
    fn settings_from_another_build_load_with_warnings_instead_of_failing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, OTHER_BRANCH).unwrap();
        let (config, warnings) = Config::load_with_warnings(&path).unwrap();
        let joined = warnings.join("\n");
        for expected in [
            "`future_mode`",
            "`focus.glow_shape`",
            "`future-action`",
            "`center_layout`",
            "`growth.steps`",
            "`gaps`",
            "Unbinding right",
        ] {
            assert!(
                joined.contains(expected),
                "{expected} missing from:\n{joined}"
            );
        }
        assert_eq!(config.center_layout, CenterLayout::default());
        assert_eq!(config.gaps, crate::geometry::SnapGaps::default());
        assert!(!config.focus.glow_enabled);
        assert_eq!((config.growth.percent, config.growth.steps), (20, 3));
        let shortcut = |action| {
            config
                .bindings
                .iter()
                .find(|b| b.action == action)
                .map(|b| b.shortcut.as_str())
        };
        assert_eq!(shortcut(Action::Left), Some("Ctrl+Alt+Digit1"));
        assert_eq!(shortcut(Action::Right), Some(""));
        config.validate().unwrap();
        // Unreadable TOML and unknown format versions are still errors.
        std::fs::write(&path, "version = 2\nbindings = []").unwrap();
        assert!(Config::load(&path).is_err());
    }

    #[test]
    fn saving_keeps_entries_only_another_build_understands() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, OTHER_BRANCH).unwrap();
        let mut config = Config::load(&path).unwrap();
        config.focus.glow_enabled = true;
        config.save(&path).unwrap();
        config.save(&path).unwrap();
        let saved: toml::Table = std::fs::read_to_string(&path).unwrap().parse().unwrap();
        assert_eq!(saved["future_mode"].as_bool(), Some(true));
        assert_eq!(saved["focus"]["glow_shape"].as_str(), Some("rounded"));
        assert_eq!(saved["focus"]["glow_enabled"].as_bool(), Some(true));
        let bindings = saved["bindings"].as_array().unwrap();
        let foreign: Vec<_> = bindings
            .iter()
            .filter(|b| b["action"].as_str() == Some("future-action"))
            .collect();
        assert_eq!(foreign.len(), 1, "preserved once across repeated saves");
        assert_eq!(foreign[0]["shortcut"].as_str(), Some("Ctrl+Alt+KeyF"));
        // This build still reads its own result.
        assert_eq!(
            toml::to_string(&Config::load(&path).unwrap()).unwrap(),
            toml::to_string(&config).unwrap()
        );
    }
}

#[cfg(test)]
mod tray_icon_tests {
    use super::*;
    #[test]
    fn tray_icon_defaults_per_platform_and_roundtrips() {
        let old: Config = toml::from_str("version = 1\nbindings = []").unwrap();
        assert_eq!(old.tray_icon, TrayIconStyle::default());
        assert_eq!(
            TrayIconStyle::default() == TrayIconStyle::Monochrome,
            cfg!(target_os = "macos")
        );
        let parsed: Config =
            toml::from_str("version = 1\ntray_icon = \"monochrome\"\nbindings = []").unwrap();
        assert_eq!(parsed.tray_icon, TrayIconStyle::Monochrome);
        let text = toml::to_string(&Config {
            tray_icon: TrayIconStyle::Color,
            ..Config::default()
        })
        .unwrap();
        assert!(text.contains("tray_icon = \"color\""));
        assert!(
            toml::from_str::<Config>("version = 1\ntray_icon = \"rainbow\"\nbindings = []")
                .is_err()
        );
    }
}
