//! Opt-in QT Auto-Drop decision logic (pure, no I/O).
//!
//! SAFETY MODEL
//! - Opt-in ("Allow QT Auto-Drop via Telemetry Actions") is never persisted and
//!   always starts unchecked. While it is unchecked this controller can never
//!   return a fire decision, so the app makes zero TriggerGameAction calls.
//! - Arming is explicit and per jump. The controller fires at most once per
//!   arming (one-shot latch) and disarms immediately after firing.
//! - It also disarms, without firing, when: QT leaves TRAVELING after having
//!   been in TRAVELING, telemetry disconnects or is older than
//!   [`STALE_AFTER`] (1.5 s), the QT destination or navigation target changes,
//!   opt-in is unchecked, or the user clicks DISARM.
//! - It only evaluates while `quantum_travel.state == TRAVELING` and telemetry
//!   is connected and fresh.

use crate::normalize::QtState;
use std::time::{Duration, Instant};

/// Telemetry older than this is stale for Auto-Drop purposes.
pub const STALE_AFTER: Duration = Duration::from_millis(1500);
/// Default lead-time offset: 0.5 s.
pub const DEFAULT_LEAD_MS: u32 = 500;
/// Largest lead-time offset accepted (10 s).
pub const MAX_LEAD_MS: u32 = 10_000;
/// Default hold duration for holdable actions.
pub const DEFAULT_HOLD_MS: u32 = 200;
/// Proto: hold_ms is clamped to 10 s by the game.
pub const MAX_HOLD_MS: u32 = 10_000;

pub const ACTION_QDRIVE: &str = "v_toggle_qdrive_engagement";
pub const ACTION_POWER_OFF: &str = "v_power_set_off";
pub const ACTION_POWER_TOGGLE: &str = "v_power_toggle";
pub const AUTO_DROP_ACTIONS: [&str; 3] = [ACTION_QDRIVE, ACTION_POWER_OFF, ACTION_POWER_TOGGLE];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DropMode {
    /// Stop between two points: drop at the closest approach to the active bookmark.
    #[default]
    NavGuided,
    /// Drop when telemetry remaining_distance_m reaches a user distance.
    ManualDistance,
}

/// Everything the controller needs for one evaluation.
#[derive(Debug, Clone)]
pub struct DropInput {
    pub now: Instant,
    /// Opt-in checkbox (session only).
    pub opt_in: bool,
    /// Telemetry connection is Connected.
    pub connected: bool,
    /// Receive time of the latest snapshot.
    pub snapshot_at: Option<Instant>,
    pub qt_state: Option<QtState>,
    pub qt_destination: Option<String>,
    pub remaining_distance_m: Option<f64>,
    pub eta_seconds: Option<f32>,
    /// Identity of the active navigation target (bookmark), if any.
    pub nav_target_key: Option<String>,
    /// Seconds until closest approach to the active bookmark, from
    /// sc-bookmarks `guidance::approach` (`seconds`). Negative = already passed.
    pub nav_seconds_to_closest: Option<f64>,
    /// Along-track distance still to fly to the closest-approach point (km).
    pub nav_along_track_km: Option<f64>,
    /// True when the OCR/live position used for nav guidance is fresh.
    pub nav_fresh: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisarmReason {
    Fired,
    UserDisarm,
    OptInOff,
    QtExited,
    TelemetryLost,
    TelemetryStale,
    DestinationChanged,
    TargetChanged,
    ActionUnavailable,
}

impl DisarmReason {
    pub fn label(self) -> &'static str {
        match self {
            Self::Fired => "Fired (one-shot) and disarmed",
            Self::UserDisarm => "Disarmed by user",
            Self::OptInOff => "Disarmed: Auto-Drop opt-in turned off",
            Self::QtExited => "Disarmed: quantum travel ended",
            Self::TelemetryLost => "Disarmed: telemetry disconnected",
            Self::TelemetryStale => "Disarmed: telemetry stale (> 1.5 s)",
            Self::DestinationChanged => "Disarmed: QT destination changed",
            Self::TargetChanged => "Disarmed: navigation target changed",
            Self::ActionUnavailable => "Disarmed: selected action not reported by the game",
        }
    }
}

/// Live values for the armed readout.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DropReadout {
    /// Closing rate of remaining_distance_m, m/s (positive = approaching).
    pub qt_closing_mps: Option<f64>,
    /// Threshold used, in the mode's own units (nav: lead seconds; manual: metres).
    pub manual_threshold_m: Option<f64>,
    /// Estimated seconds until the trigger condition, if computable.
    pub countdown_s: Option<f64>,
    pub note: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AutoDrop {
    pub mode: DropMode,
    pub action: String,
    /// Requested hold for holdable actions.
    pub hold_ms: u32,
    /// Lead-time offset in milliseconds.
    pub lead_ms: u32,
    /// Manual mode threshold in metres.
    pub manual_threshold_m: f64,
    armed: bool,
    seen_traveling: bool,
    /// Nav-guided: saw seconds-to-closest above the lead (or >= 0) since arming.
    seen_ahead: bool,
    armed_destination: Option<String>,
    armed_target: Option<String>,
    last_reason: Option<DisarmReason>,
    /// (time, remaining_distance_m) samples for the closing-rate estimate.
    samples: Vec<(Instant, f64)>,
    pub readout: DropReadout,
}

impl Default for AutoDrop {
    fn default() -> Self {
        Self {
            mode: DropMode::NavGuided,
            action: ACTION_QDRIVE.to_owned(),
            hold_ms: DEFAULT_HOLD_MS,
            lead_ms: DEFAULT_LEAD_MS,
            manual_threshold_m: 0.0,
            armed: false,
            seen_traveling: false,
            seen_ahead: false,
            armed_destination: None,
            armed_target: None,
            last_reason: None,
            samples: Vec::new(),
            readout: DropReadout::default(),
        }
    }
}

/// Result of one evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Idle,
    Fire,
}

impl AutoDrop {
    pub fn armed(&self) -> bool {
        self.armed
    }
    pub fn last_reason(&self) -> Option<DisarmReason> {
        self.last_reason
    }
    pub fn lead_s(&self) -> f64 {
        self.lead_ms.min(MAX_LEAD_MS) as f64 / 1000.0
    }

    /// Explicit per-jump arm. Refused unless opted in.
    pub fn arm(&mut self, input: &DropInput) -> Result<(), &'static str> {
        if !input.opt_in {
            return Err("Tick \"Allow QT Auto-Drop via Telemetry Actions\" first.");
        }
        if self.mode == DropMode::ManualDistance
            && !(self.manual_threshold_m.is_finite() && self.manual_threshold_m > 0.0)
        {
            return Err("Enter a manual drop distance greater than 0.");
        }
        if self.mode == DropMode::NavGuided && input.nav_target_key.is_none() {
            return Err("Select a bookmark/target for Nav-Guided Auto-Drop.");
        }
        self.armed = true;
        self.seen_traveling = input.qt_state == Some(QtState::Traveling);
        self.seen_ahead = false;
        self.armed_destination = input.qt_destination.clone();
        self.armed_target = input.nav_target_key.clone();
        self.last_reason = None;
        Ok(())
    }

    pub fn disarm(&mut self, reason: DisarmReason) {
        if self.armed {
            self.last_reason = Some(reason);
        }
        self.armed = false;
        self.seen_traveling = false;
        self.seen_ahead = false;
    }

    fn fresh(input: &DropInput) -> bool {
        input.connected
            && input
                .snapshot_at
                .is_some_and(|t| input.now.saturating_duration_since(t) <= STALE_AFTER)
    }

    /// Closing rate from remaining_distance_m samples over the last ~1 s,
    /// falling back to remaining_distance_m / eta_seconds.
    fn closing_rate(&self, input: &DropInput) -> Option<f64> {
        if self.samples.len() >= 2 {
            let (t0, d0) = self.samples[0];
            let (t1, d1) = *self.samples.last().unwrap();
            let dt = t1.saturating_duration_since(t0).as_secs_f64();
            if dt >= 0.2 {
                let rate = (d0 - d1) / dt;
                if rate.is_finite() && rate > 0.0 {
                    return Some(rate);
                }
            }
        }
        match (input.remaining_distance_m, input.eta_seconds) {
            (Some(d), Some(e)) if e > 0.05 && d.is_finite() => Some(d / e as f64),
            _ => None,
        }
    }

    /// Evaluate once per UI frame. Returns [`Decision::Fire`] at most once per arming.
    pub fn evaluate(&mut self, input: &DropInput) -> Decision {
        // Track remaining-distance samples regardless of arming (for the readout).
        if let (Some(t), Some(d)) = (input.snapshot_at, input.remaining_distance_m) {
            if d.is_finite() && self.samples.last().map(|(lt, _)| *lt != t).unwrap_or(true) {
                self.samples.push((t, d));
            }
        }
        let cutoff = input.now.checked_sub(Duration::from_millis(1200)).unwrap_or(input.now);
        self.samples.retain(|(t, _)| *t >= cutoff || *t == input.snapshot_at.unwrap_or(*t));
        if self.samples.len() > 64 {
            let drop = self.samples.len() - 64;
            self.samples.drain(..drop);
        }
        let rate = self.closing_rate(input);
        self.readout = DropReadout {
            qt_closing_mps: rate,
            manual_threshold_m: (self.mode == DropMode::ManualDistance).then_some(self.manual_threshold_m),
            countdown_s: None,
            note: None,
        };

        if !input.opt_in {
            self.disarm(DisarmReason::OptInOff);
            return Decision::Idle;
        }
        if !self.armed {
            return Decision::Idle;
        }
        if !input.connected {
            self.disarm(DisarmReason::TelemetryLost);
            return Decision::Idle;
        }
        if !Self::fresh(input) {
            self.disarm(DisarmReason::TelemetryStale);
            return Decision::Idle;
        }
        if input.qt_destination != self.armed_destination {
            self.disarm(DisarmReason::DestinationChanged);
            return Decision::Idle;
        }
        if self.mode == DropMode::NavGuided && input.nav_target_key != self.armed_target {
            self.disarm(DisarmReason::TargetChanged);
            return Decision::Idle;
        }
        let traveling = input.qt_state == Some(QtState::Traveling);
        if traveling {
            self.seen_traveling = true;
        } else if self.seen_traveling {
            self.disarm(DisarmReason::QtExited);
            return Decision::Idle;
        }
        if !traveling {
            self.readout.note = Some("Armed: waiting for quantum travel (TRAVELING).".into());
            return Decision::Idle;
        }

        let lead = self.lead_s();
        let fire = match self.mode {
            DropMode::NavGuided => {
                if !input.nav_fresh {
                    self.readout.note = Some("Waiting for fresh live coordinates for closest approach.".into());
                    false
                } else if let Some(t) = input.nav_seconds_to_closest.filter(|t| t.is_finite()) {
                    self.readout.countdown_s = Some(t - lead);
                    // Same rule as sc-bookmarks ExitAlert: must have been ahead of the
                    // lead (or still approaching, t >= 0) so arming after passing does not fire.
                    if t > lead {
                        self.seen_ahead = true;
                    }
                    (self.seen_ahead || t >= 0.0) && t <= lead
                } else {
                    self.readout.note = Some("Closest-approach time unavailable (no velocity estimate).".into());
                    false
                }
            }
            DropMode::ManualDistance => match input.remaining_distance_m.filter(|d| d.is_finite()) {
                Some(d) => {
                    let threshold = self.manual_threshold_m;
                    match rate {
                        Some(r) => {
                            self.readout.countdown_s = Some((d - threshold) / r - lead);
                            d - r * lead <= threshold
                        }
                        None => {
                            self.readout.countdown_s = None;
                            d <= threshold
                        }
                    }
                }
                None => {
                    self.readout.note = Some("Game is not reporting remaining_distance_m.".into());
                    false
                }
            },
        };
        if fire {
            // One-shot latch: disarm before the caller sends anything.
            self.armed = false;
            self.seen_traveling = false;
            self.seen_ahead = false;
            self.last_reason = Some(DisarmReason::Fired);
            Decision::Fire
        } else {
            Decision::Idle
        }
    }
}

/// hold_ms actually sent: 0 (tap) unless the game lists the action as holdable.
pub fn effective_hold_ms(requested: u32, holdable: Option<bool>) -> u32 {
    if holdable == Some(true) {
        requested.min(MAX_HOLD_MS)
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(t0: Instant) -> DropInput {
        DropInput {
            now: t0,
            opt_in: true,
            connected: true,
            snapshot_at: Some(t0),
            qt_state: Some(QtState::Traveling),
            qt_destination: Some("Port Olisar".into()),
            remaining_distance_m: Some(5_000_000.0),
            eta_seconds: Some(50.0),
            nav_target_key: Some("bm1".into()),
            nav_seconds_to_closest: Some(30.0),
            nav_along_track_km: None,
            nav_fresh: true,
        }
    }

    #[test]
    fn starts_disarmed_and_opt_in_required() {
        let mut a = AutoDrop::default();
        assert!(!a.armed());
        let mut i = base(Instant::now());
        i.opt_in = false;
        assert!(a.arm(&i).is_err());
        assert!(!a.armed());
    }

    #[test]
    fn read_only_never_fires_even_past_threshold() {
        let t0 = Instant::now();
        let mut a = AutoDrop::default();
        let mut i = base(t0);
        a.arm(&i).unwrap();
        i.opt_in = false;
        i.nav_seconds_to_closest = Some(0.1);
        for _ in 0..5 {
            assert_eq!(a.evaluate(&i), Decision::Idle);
        }
        assert!(!a.armed());
        assert_eq!(a.last_reason(), Some(DisarmReason::OptInOff));
    }

    #[test]
    fn nav_guided_fires_once_at_lead_and_disarms() {
        let t0 = Instant::now();
        let mut a = AutoDrop::default();
        let mut i = base(t0);
        a.arm(&i).unwrap();
        assert_eq!(a.evaluate(&i), Decision::Idle); // 30 s > 0.5 s
        i.nav_seconds_to_closest = Some(0.6);
        assert_eq!(a.evaluate(&i), Decision::Idle);
        i.nav_seconds_to_closest = Some(0.5);
        assert_eq!(a.evaluate(&i), Decision::Fire);
        assert!(!a.armed());
        assert_eq!(a.last_reason(), Some(DisarmReason::Fired));
        i.nav_seconds_to_closest = Some(0.0);
        for _ in 0..5 {
            assert_eq!(a.evaluate(&i), Decision::Idle);
        }
    }

    #[test]
    fn nav_guided_lead_time_is_tunable() {
        let t0 = Instant::now();
        let mut a = AutoDrop::default();
        a.lead_ms = 2000;
        let mut i = base(t0);
        a.arm(&i).unwrap();
        i.nav_seconds_to_closest = Some(2.5);
        assert_eq!(a.evaluate(&i), Decision::Idle);
        i.nav_seconds_to_closest = Some(1.9);
        assert_eq!(a.evaluate(&i), Decision::Fire);
    }

    #[test]
    fn nav_guided_does_not_fire_if_armed_after_passing() {
        let t0 = Instant::now();
        let mut a = AutoDrop::default();
        let mut i = base(t0);
        i.nav_seconds_to_closest = Some(-4.0);
        a.arm(&i).unwrap();
        assert_eq!(a.evaluate(&i), Decision::Idle);
    }

    #[test]
    fn nav_guided_needs_fresh_nav() {
        let t0 = Instant::now();
        let mut a = AutoDrop::default();
        let mut i = base(t0);
        a.arm(&i).unwrap();
        i.nav_fresh = false;
        i.nav_seconds_to_closest = Some(0.1);
        assert_eq!(a.evaluate(&i), Decision::Idle);
        assert!(a.armed());
    }

    #[test]
    fn manual_distance_uses_closing_rate_and_lead() {
        let t0 = Instant::now();
        let mut a = AutoDrop::default();
        a.mode = DropMode::ManualDistance;
        a.manual_threshold_m = 1_000_000.0; // 1000 km
        a.lead_ms = 500;
        let mut i = base(t0);
        // 100 km/s closing from eta: 5,000,000 m / 50 s
        i.remaining_distance_m = Some(1_060_000.0);
        a.arm(&i).unwrap();
        assert_eq!(a.evaluate(&i), Decision::Idle); // 1,060,000 - 50,000 = 1,010,000 > threshold
        i.snapshot_at = Some(t0 + Duration::from_millis(300));
        i.now = i.snapshot_at.unwrap();
        // (1,060,000 - 1,030,000) / 0.3 s = 100 km/s measured closing rate
        i.remaining_distance_m = Some(1_030_000.0);
        assert_eq!(a.evaluate(&i), Decision::Fire); // 1,049,000 - 50,000 <= 1,000,000
        assert!(!a.armed());
        assert_eq!(a.evaluate(&i), Decision::Idle);
    }

    #[test]
    fn manual_distance_without_rate_fires_at_threshold() {
        let t0 = Instant::now();
        let mut a = AutoDrop::default();
        a.mode = DropMode::ManualDistance;
        a.manual_threshold_m = 500_000.0;
        let mut i = base(t0);
        i.eta_seconds = None;
        i.remaining_distance_m = Some(500_001.0);
        a.arm(&i).unwrap();
        assert_eq!(a.evaluate(&i), Decision::Idle);
        i.remaining_distance_m = Some(500_000.0);
        assert_eq!(a.evaluate(&i), Decision::Fire);
    }

    #[test]
    fn manual_requires_positive_threshold_and_not_traveling_waits() {
        let t0 = Instant::now();
        let mut a = AutoDrop::default();
        a.mode = DropMode::ManualDistance;
        let i = base(t0);
        assert!(a.arm(&i).is_err());
        let mut b = AutoDrop::default();
        b.mode = DropMode::ManualDistance;
        b.manual_threshold_m = 9_000_000.0;
        let mut j = base(t0);
        j.qt_state = Some(QtState::Aligning);
        b.arm(&j).unwrap();
        assert_eq!(b.evaluate(&j), Decision::Idle);
        assert!(b.armed());
    }

    #[test]
    fn disarms_on_qt_exit_disconnect_stale_destination_target_and_user() {
        let t0 = Instant::now();
        let mk = || {
            let mut a = AutoDrop::default();
            a.arm(&base(t0)).unwrap();
            a
        };
        let mut a = mk();
        let mut i = base(t0);
        i.qt_state = Some(QtState::Cooldown);
        assert_eq!(a.evaluate(&i), Decision::Idle);
        assert_eq!(a.last_reason(), Some(DisarmReason::QtExited));

        let mut a = mk();
        let mut i = base(t0);
        i.connected = false;
        a.evaluate(&i);
        assert_eq!(a.last_reason(), Some(DisarmReason::TelemetryLost));

        let mut a = mk();
        let mut i = base(t0);
        i.now = t0 + Duration::from_millis(1600);
        a.evaluate(&i);
        assert_eq!(a.last_reason(), Some(DisarmReason::TelemetryStale));

        let mut a = mk();
        let mut i = base(t0);
        i.qt_destination = Some("Area18".into());
        a.evaluate(&i);
        assert_eq!(a.last_reason(), Some(DisarmReason::DestinationChanged));

        let mut a = mk();
        let mut i = base(t0);
        i.nav_target_key = Some("bm2".into());
        a.evaluate(&i);
        assert_eq!(a.last_reason(), Some(DisarmReason::TargetChanged));

        let mut a = mk();
        a.disarm(DisarmReason::UserDisarm);
        assert!(!a.armed());
        assert_eq!(a.last_reason(), Some(DisarmReason::UserDisarm));
    }

    #[test]
    fn stale_past_threshold_disarms_without_firing() {
        let t0 = Instant::now();
        let mut a = AutoDrop::default();
        a.arm(&base(t0)).unwrap();
        let mut i = base(t0);
        i.nav_seconds_to_closest = Some(0.0);
        i.now = t0 + Duration::from_secs(2);
        assert_eq!(a.evaluate(&i), Decision::Idle);
        assert_eq!(a.last_reason(), Some(DisarmReason::TelemetryStale));
    }

    #[test]
    fn hold_ms_forced_zero_when_not_holdable() {
        assert_eq!(effective_hold_ms(200, Some(true)), 200);
        assert_eq!(effective_hold_ms(20_000, Some(true)), 10_000);
        assert_eq!(effective_hold_ms(200, Some(false)), 0);
        assert_eq!(effective_hold_ms(200, None), 0);
    }
}
