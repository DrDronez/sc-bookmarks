//! Fusion / arbitration between the telemetry sidecar and sc-bookmarks' existing OCR.
//!
//! Arbitration is **per field**: a fresh telemetry value wins; otherwise the OCR
//! value is used. Telemetry never supplies position or camera direction, so those
//! stay on OCR unconditionally.

use crate::snapshot::TelemetrySnapshot;
use crate::normalize::QtState;
use std::time::{Duration, Instant};

/// Connection state published by the worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    /// Sidecar not started or stopped.
    Stopped,
    Connecting,
    Connected,
    /// Stream ended or connect failed; worker is backing off before retrying.
    Reconnecting,
    /// Passphrase missing or rejected. Worker stops retrying until reconfigured.
    Unauthenticated,
    /// No passphrase available from any provider.
    NoPassphrase,
}

/// Latest state published to the UI thread through a `watch` channel.
#[derive(Debug, Clone)]
pub struct TelemetryView {
    pub state: ConnectionState,
    /// Last snapshot received on the current or previous connection.
    pub snapshot: Option<TelemetrySnapshot>,
    /// Secret-free description of the last error.
    pub last_error: Option<String>,
    /// Number of successful (re)connections so far.
    pub connections: u32,
}

impl Default for TelemetryView {
    fn default() -> Self {
        Self { state: ConnectionState::Stopped, snapshot: None, last_error: None, connections: 0 }
    }
}

/// Freshness limits. Telemetry streams at ~20 Hz by default
/// (`server.game.telemetry.stream.interval.ms = 50`).
#[derive(Debug, Clone, Copy)]
pub struct Freshness {
    /// Snapshot older than this is stale; OCR is used.
    pub ttl: Duration,
}

impl Default for Freshness {
    fn default() -> Self {
        // Well above the 50 ms frame interval, below sc-bookmarks' 2.5 s OCR freshness gate.
        Self { ttl: Duration::from_millis(1500) }
    }
}

/// Values sc-bookmarks currently derives from OCR.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OcrValues {
    pub shard: Option<String>,
    pub system: Option<String>,
    /// `Live.motion.quantum` heuristic from position deltas.
    pub quantum: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Telemetry,
    Ocr,
    None,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Fused<T> {
    pub value: Option<T>,
    pub source: Source,
}

impl<T> Fused<T> {
    fn pick(telemetry: Option<T>, ocr: Option<T>) -> Self {
        match (telemetry, ocr) {
            (Some(t), _) => Self { value: Some(t), source: Source::Telemetry },
            (None, Some(o)) => Self { value: Some(o), source: Source::Ocr },
            (None, None) => Self { value: None, source: Source::None },
        }
    }
}

/// QT destination context from telemetry. Deliberately a separate type from any
/// bookmark closest-approach ETA so the two cannot be confused.
#[derive(Debug, Clone, PartialEq)]
pub struct QtDestinationContext {
    pub state: QtState,
    pub qt_destination_eta_seconds: Option<f32>,
    pub qt_remaining_distance_m: Option<f64>,
    pub destination: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FusedLive {
    pub shard: Fused<String>,
    pub system: Fused<String>,
    pub quantum: Fused<bool>,
    /// Only present when telemetry is fresh and reports quantum travel info.
    pub qt_destination: Option<QtDestinationContext>,
    /// True when telemetry was connected and fresh at arbitration time.
    pub telemetry_fresh: bool,
}

/// Is the telemetry view usable right now?
pub fn telemetry_fresh(view: &TelemetryView, now: Instant, f: Freshness) -> bool {
    view.state == ConnectionState::Connected
        && view
            .snapshot
            .as_ref()
            .is_some_and(|s| now.saturating_duration_since(s.received_at) <= f.ttl)
}

/// Arbitrate telemetry vs OCR for shard, system and QT state.
pub fn fuse(view: &TelemetryView, ocr: &OcrValues, now: Instant, f: Freshness) -> FusedLive {
    let fresh = telemetry_fresh(view, now, f);
    let snap = if fresh { view.snapshot.as_ref() } else { None };

    let shard = Fused::pick(snap.and_then(|s| s.shard_id.clone()), ocr.shard.clone());
    let system = Fused::pick(snap.and_then(|s| s.system.clone()), ocr.system.clone());
    // Issue #21: no vehicle frame -> quantum None -> OCR heuristic decides.
    let quantum = Fused::pick(
        snap.and_then(|s| s.quantum.as_ref()).and_then(|q| q.traveling),
        ocr.quantum,
    );
    let qt_destination = snap.and_then(|s| s.quantum.as_ref()).map(|q| QtDestinationContext {
        state: q.state,
        qt_destination_eta_seconds: q.qt_destination_eta_seconds,
        qt_remaining_distance_m: q.qt_remaining_distance_m,
        destination: q.destination.clone(),
    });
    FusedLive { shard, system, quantum, qt_destination, telemetry_fresh: fresh }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pb::QuantumTravelState;
    use crate::snapshot::fixtures::*;

    fn ocr() -> OcrValues {
        OcrValues {
            shard: Some("pub_ocr1a_11111111_111".into()),
            system: Some("Pyro".into()),
            quantum: Some(false),
        }
    }

    fn view(state: ConnectionState, snap: Option<TelemetrySnapshot>) -> TelemetryView {
        TelemetryView { state, snapshot: snap, last_error: None, connections: 1 }
    }

    fn full_snapshot(at: Instant) -> TelemetrySnapshot {
        let f = with_quantum(
            with_location(with_debug_shard(base(1), Some("pub_use1b_12881860_130")), &[("Stanton", "Stanton System")]),
            QuantumTravelState::Traveling,
            None,
            Some(100.0),
            Some(1000.0),
        );
        TelemetrySnapshot::from_frame(&f, at)
    }

    #[test]
    fn connected_and_fresh_prefers_telemetry() {
        let now = Instant::now();
        let v = view(ConnectionState::Connected, Some(full_snapshot(now)));
        let out = fuse(&v, &ocr(), now, Freshness::default());
        assert!(out.telemetry_fresh);
        assert_eq!(out.shard, Fused { value: Some("pub_use1b_12881860_130".into()), source: Source::Telemetry });
        assert_eq!(out.system, Fused { value: Some("Stanton".into()), source: Source::Telemetry });
        assert_eq!(out.quantum, Fused { value: Some(true), source: Source::Telemetry });
        assert_eq!(out.qt_destination.unwrap().qt_destination_eta_seconds, Some(100.0));
    }

    #[test]
    fn stale_snapshot_falls_back_to_ocr() {
        let now = Instant::now();
        let old = now - Duration::from_secs(5);
        let v = view(ConnectionState::Connected, Some(full_snapshot(old)));
        let out = fuse(&v, &ocr(), now, Freshness::default());
        assert!(!out.telemetry_fresh);
        assert_eq!(out.shard.source, Source::Ocr);
        assert_eq!(out.system.value.as_deref(), Some("Pyro"));
        assert_eq!(out.quantum, Fused { value: Some(false), source: Source::Ocr });
        assert!(out.qt_destination.is_none());
    }

    #[test]
    fn disconnected_falls_back_even_with_recent_snapshot() {
        let now = Instant::now();
        for state in [
            ConnectionState::Reconnecting,
            ConnectionState::Unauthenticated,
            ConnectionState::NoPassphrase,
            ConnectionState::Stopped,
            ConnectionState::Connecting,
        ] {
            let v = view(state.clone(), Some(full_snapshot(now)));
            let out = fuse(&v, &ocr(), now, Freshness::default());
            assert_eq!(out.system.source, Source::Ocr, "{state:?}");
            assert_eq!(out.shard.source, Source::Ocr, "{state:?}");
        }
    }

    #[test]
    fn partial_fields_fall_back_individually() {
        let now = Instant::now();
        // Debug info off (no shard), location known, no vehicle (issue #21).
        let f = with_location(base(1), &[("Nyx", "Nyx System")]);
        let v = view(ConnectionState::Connected, Some(TelemetrySnapshot::from_frame(&f, now)));
        let out = fuse(&v, &ocr(), now, Freshness::default());
        assert_eq!(out.system, Fused { value: Some("Nyx".into()), source: Source::Telemetry });
        assert_eq!(out.shard, Fused { value: Some("pub_ocr1a_11111111_111".into()), source: Source::Ocr });
        assert_eq!(out.quantum, Fused { value: Some(false), source: Source::Ocr });
        assert!(out.qt_destination.is_none());
    }

    #[test]
    fn nothing_available_yields_none() {
        let now = Instant::now();
        let v = TelemetryView::default();
        let out = fuse(&v, &OcrValues::default(), now, Freshness::default());
        assert_eq!(out.shard.source, Source::None);
        assert_eq!(out.system.value, None);
        assert_eq!(out.quantum.value, None);
    }

    #[test]
    fn leaving_ship_does_not_stick_on_old_qt_state() {
        let now = Instant::now();
        // Previous frame travelling; next frame has no vehicle.
        let _prev = full_snapshot(now);
        let next = TelemetrySnapshot::from_frame(&with_location(base(2), &[("Stanton", "Stanton System")]), now);
        let v = view(ConnectionState::Connected, Some(next));
        let out = fuse(&v, &OcrValues { quantum: Some(false), ..Default::default() }, now, Freshness::default());
        assert_eq!(out.quantum, Fused { value: Some(false), source: Source::Ocr });
    }
}
