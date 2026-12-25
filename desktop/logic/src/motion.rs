// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Reduce motion (#1605): Settings › Appearance › Reduce motion picks
//! `system` (follow the desktop), `on` or `off`, and on KDE the desktop's
//! animation speed counts as its setting.

/// The choices, as saved: follow the system, always reduce, never reduce.
pub const CHOICES: [&str; 3] = ["system", "on", "off"];

/// The choice a new install starts with.
pub const DEFAULT: &str = "system";

/// One of [`CHOICES`]; anything else is [`DEFAULT`].
pub fn normalize(choice: &str) -> &'static str {
    CHOICES.iter().copied().find(|c| *c == choice).unwrap_or(DEFAULT)
}

/// Whether the app reduces its motion: `on` and `off` decide alone, and
/// `system` asks the desktop (`system` is only called then).
pub fn reduced(choice: &str, system: impl FnOnce() -> bool) -> bool {
    match normalize(choice) {
        "on" => true,
        "off" => false,
        _ => system(),
    }
}

/// KDE's animation speed (`AnimationDurationFactor` under `[KDE]` in
/// kdeglobals), when it's set: 1 is normal, 0 turns animations off, and more
/// than 1 slows them down.
pub fn kde_animation_factor(kdeglobals: &str) -> Option<f64> {
    let mut in_kde = false;
    let mut factor = None;
    for line in kdeglobals.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_kde = line == "[KDE]";
            continue;
        }
        if !in_kde {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        if key.trim() == "AnimationDurationFactor"
            && let Ok(value) = value.trim().parse::<f64>()
            && value.is_finite()
        {
            factor = Some(value);
        }
    }
    factor
}

/// Whether KDE's animation speed asks for less motion: animations turned
/// off (a factor of 0) or slowed down (more than 1).
pub fn kde_reduces_motion(kdeglobals: &str) -> bool {
    kde_animation_factor(kdeglobals).is_some_and(|factor| factor <= 0.0 || factor > 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_choices_follow_the_system() {
        assert_eq!(normalize("on"), "on");
        assert_eq!(normalize("off"), "off");
        assert_eq!(normalize("system"), "system");
        assert_eq!(normalize(""), "system");
        assert_eq!(normalize("On"), "system");
        assert_eq!(normalize("true"), "system");
    }

    #[test]
    fn on_and_off_override_the_system() {
        assert!(reduced("on", || false));
        assert!(!reduced("off", || true));
        assert!(reduced("system", || true));
        assert!(!reduced("system", || false));
        assert!(reduced("junk", || true));
    }

    #[test]
    fn on_and_off_never_ask_the_system() {
        let mut asked = false;
        let _ = reduced("on", || {
            asked = true;
            false
        });
        let _ = reduced("off", || {
            asked = true;
            false
        });
        assert!(!asked);
    }

    #[test]
    fn reads_kde_animation_speed_from_its_section() {
        let file = "[General]\nColorScheme=BreezeDark\n\n[KDE]\nLookAndFeelPackage=org.kde.breeze\nAnimationDurationFactor=0.5\n";
        assert_eq!(kde_animation_factor(file), Some(0.5));
        assert_eq!(kde_animation_factor("[KDE]\nAnimationDurationFactor = 2\n"), Some(2.0));
        // The same key in another section isn't the desktop's speed.
        assert_eq!(
            kde_animation_factor("[Other]\nAnimationDurationFactor=0\n[KDE]\nSingleClick=false\n"),
            None
        );
        assert_eq!(kde_animation_factor("[KDE]\nAnimationDurationFactor=fast\n"), None);
        assert_eq!(kde_animation_factor(""), None);
    }

    #[test]
    fn kde_animations_off_or_slowed_reduce_motion() {
        assert!(kde_reduces_motion("[KDE]\nAnimationDurationFactor=0\n"));
        assert!(kde_reduces_motion("[KDE]\nAnimationDurationFactor=4\n"));
        assert!(kde_reduces_motion("[KDE]\nAnimationDurationFactor=1.41421\n"));
        assert!(!kde_reduces_motion("[KDE]\nAnimationDurationFactor=1\n"));
        assert!(!kde_reduces_motion("[KDE]\nAnimationDurationFactor=0.25\n"));
        assert!(!kde_reduces_motion("[General]\nColorScheme=BreezeLight\n"));
    }
}
