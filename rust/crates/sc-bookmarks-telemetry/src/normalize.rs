//! Normalization and quirk guards for telemetry values.

use crate::pb::QuantumTravelState;

/// Star systems sc-bookmarks recognizes (ocr_text.rs `SYSTEM` regex: `Nyx|Stanton|Pyro`).
pub const KNOWN_SYSTEMS: [&str; 3] = ["Stanton", "Pyro", "Nyx"];

/// Validate a shard id against sc-bookmarks' OCR acceptance rule.
///
/// Mirrors `ocr_text.rs::SHARD_VALUE`:
/// `^[A-Za-z]+[_-][A-Za-z0-9]+[_-]\d{5,}[_-]\d{3,}$`
/// e.g. `pub_use1b_12881860_130`. Telemetry text is not OCR output, so no OCR
/// damage repair is applied; only surrounding whitespace is trimmed. A value that
/// does not match is rejected so fusion falls back to the OCR shard.
pub fn normalize_shard_id(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let parts: Vec<&str> = s.split(['_', '-']).collect();
    if parts.len() != 4 {
        return None;
    }
    let [env, region, build, instance] = [parts[0], parts[1], parts[2], parts[3]];
    let ok = !env.is_empty()
        && env.chars().all(|c| c.is_ascii_alphabetic())
        && !region.is_empty()
        && region.chars().all(|c| c.is_ascii_alphanumeric())
        && build.len() >= 5
        && build.chars().all(|c| c.is_ascii_digit())
        && instance.len() >= 3
        && instance.chars().all(|c| c.is_ascii_digit());
    ok.then(|| s.to_owned())
}

/// Normalize one location name (id or display name) to `Stanton` / `Pyro` / `Nyx`.
///
/// Strips a trailing " System" (issue #33 shows the outermost display name as
/// "Stanton System"), is case-insensitive, and accepts ids such as
/// `Stanton_System` / `StantonSystem`. Unknown names return `None`.
pub fn normalize_system_name(raw: &str) -> Option<&'static str> {
    let mut s = raw.trim().to_ascii_lowercase();
    // Live 5.0 ids use the "SolarSystem" suffix (e.g. NyxSolarSystem), so strip
    // those longer suffixes before the plain "system" suffix.
    for suffix in [
        " solar system",
        "_solar_system",
        "solarsystem",
        " system",
        "_system",
        "system",
    ] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            if !stripped.trim().is_empty() {
                s = stripped.trim().to_owned();
                break;
            }
        }
    }
    KNOWN_SYSTEMS
        .iter()
        .copied()
        .find(|k| k.eq_ignore_ascii_case(&s))
}

/// Star system from `actor.state.location.hierarchy[0]` (`LocationName { id, display_name }`).
/// Prefers the display name, then the stable id. Empty hierarchy -> `None`.
pub fn system_from_hierarchy(first: Option<(&str, &str)>) -> Option<&'static str> {
    let (id, display) = first?;
    normalize_system_name(display).or_else(|| normalize_system_name(id))
}

/// Quantum drive state, mirroring `types.proto` `QuantumTravelState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QtState {
    Unspecified,
    Off,
    Idle,
    Aligning,
    Traveling,
    Cooldown,
    /// A value this build does not know (schema drift).
    Unknown(i32),
}

impl QtState {
    pub fn from_proto(v: i32) -> Self {
        match QuantumTravelState::try_from(v) {
            Ok(QuantumTravelState::Unspecified) => Self::Unspecified,
            Ok(QuantumTravelState::Off) => Self::Off,
            Ok(QuantumTravelState::Idle) => Self::Idle,
            Ok(QuantumTravelState::Aligning) => Self::Aligning,
            Ok(QuantumTravelState::Traveling) => Self::Traveling,
            Ok(QuantumTravelState::Cooldown) => Self::Cooldown,
            Err(_) => Self::Unknown(v),
        }
    }

    /// `Some(true)` only while travelling; `Some(false)` for known non-travel states;
    /// `None` when unspecified/unknown so OCR's heuristic decides.
    pub fn traveling(self) -> Option<bool> {
        match self {
            Self::Traveling => Some(true),
            Self::Off | Self::Idle | Self::Aligning | Self::Cooldown => Some(false),
            Self::Unspecified | Self::Unknown(_) => None,
        }
    }
}

/// True if `v` is the float32 sentinel seen for "no reading" (issue #24: radar
/// altitude ~3.4028235e38 in space). Also treats values at/above 1e38 as sentinels.
pub fn is_f32_sentinel(v: f32) -> bool {
    v.abs() >= f32::MAX || v.abs() >= 1.0e38
}

/// Sanitize a float32: reject NaN, +/-Inf, FLT_MAX sentinels, and negatives when
/// `non_negative` is set.
pub fn sanitize_f32(v: f32, non_negative: bool) -> Option<f32> {
    if !v.is_finite() || is_f32_sentinel(v) || (non_negative && v < 0.0) {
        None
    } else {
        Some(v)
    }
}

/// Sanitize a float64 (e.g. `remaining_distance_m`).
pub fn sanitize_f64(v: f64, non_negative: bool) -> Option<f64> {
    if !v.is_finite() || v.abs() >= f64::MAX || (non_negative && v < 0.0) {
        None
    } else {
        Some(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shard_accepts_sc_bookmarks_format() {
        assert_eq!(
            normalize_shard_id("pub_use1b_12881860_130").as_deref(),
            Some("pub_use1b_12881860_130")
        );
        assert_eq!(
            normalize_shard_id("  pub_use1b_12345678_290 ").as_deref(),
            Some("pub_use1b_12345678_290")
        );
        assert_eq!(
            normalize_shard_id("ptu-euw1b-12345678-130").as_deref(),
            Some("ptu-euw1b-12345678-130")
        );
    }

    #[test]
    fn shard_rejects_malformed() {
        for bad in [
            "",
            "   ",
            "pub_use1b_1288_130",
            "pub_use1b_12881860",
            "pub_use1b_12881860_13",
            "pub__12881860_130",
            "123_use1b_12881860_130",
            "pub_use1b_12881860_130_extra",
            "Stanton",
        ] {
            assert_eq!(normalize_shard_id(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn system_normalization() {
        assert_eq!(normalize_system_name("Stanton System"), Some("Stanton"));
        assert_eq!(normalize_system_name("stanton"), Some("Stanton"));
        assert_eq!(normalize_system_name("PYRO SYSTEM"), Some("Pyro"));
        assert_eq!(normalize_system_name("Nyx"), Some("Nyx"));
        assert_eq!(normalize_system_name("Stanton_System"), Some("Stanton"));
        assert_eq!(normalize_system_name("PyroSystem"), Some("Pyro"));
        assert_eq!(normalize_system_name("  nyx system "), Some("Nyx"));
        // Live 5.0 capture (2026-12-25): hierarchy[0].id == "NyxSolarSystem".
        assert_eq!(normalize_system_name("NyxSolarSystem"), Some("Nyx"));
        assert_eq!(normalize_system_name("StantonSolarSystem"), Some("Stanton"));
        assert_eq!(normalize_system_name("PyroSolarSystem"), Some("Pyro"));
        assert_eq!(normalize_system_name("pyro_solar_system"), Some("Pyro"));
        assert_eq!(normalize_system_name("SolarSystem"), None);
        assert_eq!(system_from_hierarchy(Some(("NyxSolarSystem", ""))), Some("Nyx"));
        for unknown in ["", "   ", "System", "Terra", "Odin System", "Crusader"] {
            assert_eq!(normalize_system_name(unknown), None, "{unknown:?}");
        }
    }

    #[test]
    fn system_from_hierarchy_prefers_display_then_id() {
        assert_eq!(
            system_from_hierarchy(Some(("Stanton", "Stanton System"))),
            Some("Stanton")
        );
        assert_eq!(system_from_hierarchy(Some(("Pyro", ""))), Some("Pyro"));
        assert_eq!(system_from_hierarchy(Some(("", ""))), None);
        assert_eq!(system_from_hierarchy(None), None);
    }

    #[test]
    fn qt_state_mapping() {
        assert_eq!(QtState::from_proto(4), QtState::Traveling);
        assert_eq!(QtState::Traveling.traveling(), Some(true));
        for s in [1, 2, 3, 5] {
            assert_eq!(QtState::from_proto(s).traveling(), Some(false));
        }
        assert_eq!(QtState::from_proto(0).traveling(), None);
        assert_eq!(QtState::from_proto(99), QtState::Unknown(99));
        assert_eq!(QtState::Unknown(99).traveling(), None);
    }

    #[test]
    fn float_sentinel_guards_issue24() {
        assert_eq!(sanitize_f32(f32::MAX, false), None);
        assert_eq!(sanitize_f32(3.4028235e38, true), None);
        assert_eq!(sanitize_f32(f32::INFINITY, false), None);
        assert_eq!(sanitize_f32(f32::NAN, false), None);
        assert_eq!(sanitize_f32(-1.0, true), None);
        assert_eq!(sanitize_f32(-1.0, false), Some(-1.0));
        assert_eq!(sanitize_f32(1234.5, true), Some(1234.5));
        assert_eq!(sanitize_f64(f64::NAN, true), None);
        assert_eq!(sanitize_f64(f64::INFINITY, true), None);
        assert_eq!(sanitize_f64(-5.0, true), None);
        assert_eq!(sanitize_f64(36_435_045_441.9, true), Some(36_435_045_441.9));
    }
}
