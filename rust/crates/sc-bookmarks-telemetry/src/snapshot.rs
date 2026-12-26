//! `TelemetrySnapshot`: the normalized, data-only view of one telemetry frame.

use crate::normalize::*;
use crate::pb::{ActorLocomotionState, TelemetryStreamResponse};
use std::time::Instant;

/// Quantum travel info. ETA/remaining distance describe the trip to the **QT
/// destination**, not sc-bookmarks' bookmark closest-approach time.
#[derive(Debug, Clone, PartialEq)]
pub struct QuantumSnapshot {
    pub state: QtState,
    /// `Some(true)` travelling, `Some(false)` known not travelling, `None` unknown.
    pub traveling: Option<bool>,
    /// Seconds until planned QT arrival (only meaningful while travelling).
    pub qt_destination_eta_seconds: Option<f32>,
    /// Metres left along the QT path to the planned arrival.
    pub qt_remaining_distance_m: Option<f64>,
    /// Destination display name if the game set it. Issue #33: not set for stations,
    /// so nothing here depends on it.
    pub destination: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TelemetrySnapshot {
    /// Local monotonic time when this frame was received.
    pub received_at: Instant,
    /// `header.sequence`.
    pub sequence: Option<u64>,
    /// `header.game_time_unix_ms`.
    pub game_time_unix_ms: Option<i64>,
    /// Normalized shard id from `game.debug.shard_id` (only when Debug Info is on).
    pub shard_id: Option<String>,
    /// Raw `game.debug.shard_id`, kept for diagnostics when normalization rejects it.
    pub shard_id_raw: Option<String>,
    /// `game.debug` present at all (i.e. Debug Info enabled).
    pub debug_info_present: bool,
    /// Normalized star system from `actor.state.location.hierarchy[0]`.
    pub system: Option<String>,
    /// Raw outermost hierarchy display name / id for diagnostics.
    pub system_raw: Option<String>,
    /// `vehicle` sub-frame present ("present when controlling a vehicle").
    pub vehicle_present: bool,
    /// Quantum info; `None` when `vehicle` or `vehicle.state.quantum_travel` is absent
    /// (issue #21 ground vehicles, passengers, on foot).
    pub quantum: Option<QuantumSnapshot>,
    /// Sanitized `vehicle.state.flight.instruments.radar_altitude` (issue #24 guard).
    pub radar_altitude_m: Option<f32>,
    /// Sanitized `vehicle.state.flight.instruments.altitude`.
    pub altitude_m: Option<f32>,
    /// Sanitized `vehicle.state.flight.instruments.speed` (m/s).
    pub speed_mps: Option<f32>,
    /// `actor.state.locomotion`, as text, for diagnostics.
    pub locomotion: Option<&'static str>,
}

impl TelemetrySnapshot {
    /// Build a snapshot from one streamed frame. Every field is derived only from
    /// this frame, so a sub-frame that disappears (e.g. leaving a ship, issue #21)
    /// immediately becomes `None` instead of sticking at an old value.
    pub fn from_frame(frame: &TelemetryStreamResponse, received_at: Instant) -> Self {
        let debug = frame.game.as_ref().and_then(|g| g.debug.as_ref());
        let shard_raw = debug.and_then(|d| d.shard_id.clone()).filter(|s| !s.trim().is_empty());
        let shard_id = shard_raw.as_deref().and_then(normalize_shard_id);

        let first = frame
            .actor
            .as_ref()
            .and_then(|a| a.state.as_ref())
            .and_then(|s| s.location.as_ref())
            .and_then(|l| l.hierarchy.first());
        let system = system_from_hierarchy(first.map(|n| (n.id.as_str(), n.display_name.as_str())))
            .map(str::to_owned);
        let system_raw = first.map(|n| {
            if n.display_name.trim().is_empty() {
                n.id.clone()
            } else {
                n.display_name.clone()
            }
        });

        let locomotion = frame
            .actor
            .as_ref()
            .and_then(|a| a.state.as_ref())
            .map(|s| match ActorLocomotionState::try_from(s.locomotion) {
                Ok(ActorLocomotionState::OnFoot) => "on_foot",
                Ok(ActorLocomotionState::Eva) => "eva",
                Ok(ActorLocomotionState::Seated) => "seated",
                _ => "unspecified",
            });

        let vehicle_state = frame.vehicle.as_ref().and_then(|v| v.state.as_ref());
        let vehicle_present = frame.vehicle.is_some();

        // Issue #33: accept state/ETA/distance regardless of `destination`.
        let quantum = vehicle_state.and_then(|s| s.quantum_travel.as_ref()).map(|q| {
            let state = QtState::from_proto(q.state);
            QuantumSnapshot {
                state,
                traveling: state.traveling(),
                qt_destination_eta_seconds: q.eta_seconds.and_then(|v| sanitize_f32(v, true)),
                qt_remaining_distance_m: q.remaining_distance_m.and_then(|v| sanitize_f64(v, true)),
                destination: q
                    .destination
                    .as_ref()
                    .map(|d| d.display_name.clone())
                    .filter(|d| !d.trim().is_empty()),
            }
        });

        let instruments = vehicle_state
            .and_then(|s| s.flight.as_ref())
            .and_then(|f| f.instruments.as_ref());

        Self {
            received_at,
            sequence: frame.header.as_ref().map(|h| h.sequence),
            game_time_unix_ms: frame.header.as_ref().map(|h| h.game_time_unix_ms),
            shard_id,
            shard_id_raw: shard_raw,
            debug_info_present: debug.is_some(),
            system,
            system_raw,
            vehicle_present,
            quantum,
            radar_altitude_m: instruments.and_then(|i| sanitize_f32(i.radar_altitude, false)),
            altitude_m: instruments.and_then(|i| i.altitude).and_then(|v| sanitize_f32(v, false)),
            speed_mps: instruments.and_then(|i| sanitize_f32(i.speed, true)),
            locomotion,
        }
    }
}

/// Frame builders shared by unit tests.
#[cfg(test)]
pub(crate) mod fixtures {
    use crate::pb::*;

    pub fn base(seq: u64) -> TelemetryStreamResponse {
        TelemetryStreamResponse {
            header: Some(FrameHeader { sequence: seq, game_time_unix_ms: 1_800_000_000_000 }),
            game: Some(GameFrame { state: 3, ..Default::default() }),
            ..Default::default()
        }
    }

    pub fn with_debug_shard(mut f: TelemetryStreamResponse, shard: Option<&str>) -> TelemetryStreamResponse {
        f.game.as_mut().unwrap().debug = Some(GameDebugInfo {
            shard_id: shard.map(str::to_owned),
            ..Default::default()
        });
        f
    }

    pub fn with_location(mut f: TelemetryStreamResponse, names: &[(&str, &str)]) -> TelemetryStreamResponse {
        f.actor = Some(ActorFrame {
            state: Some(ActorState {
                locomotion: ActorLocomotionState::Seated as i32,
                location: Some(ActorLocation {
                    hierarchy: names
                        .iter()
                        .map(|(id, d)| LocationName { id: id.to_string(), display_name: d.to_string() })
                        .collect(),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        });
        f
    }

    pub fn with_quantum(
        mut f: TelemetryStreamResponse,
        state: QuantumTravelState,
        destination: Option<&str>,
        eta: Option<f32>,
        remaining: Option<f64>,
    ) -> TelemetryStreamResponse {
        f.vehicle = Some(VehicleFrame {
            state: Some(VehicleState {
                quantum_travel: Some(VehicleQuantumTravel {
                    state: state as i32,
                    destination: destination
                        .map(|d| LocationName { id: d.into(), display_name: d.into() }),
                    eta_seconds: eta,
                    remaining_distance_m: remaining,
                    ..Default::default()
                }),
                flight: Some(VehicleFlight {
                    instruments: Some(VehicleFlightInstruments {
                        radar_altitude: f32::MAX,
                        speed: 200.0,
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }),
        });
        f
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;
    use crate::pb::QuantumTravelState;

    #[test]
    fn extracts_shard_system_and_quantum() {
        let f = with_quantum(
            with_location(
                with_debug_shard(base(7), Some("pub_use1b_12881860_130")),
                &[("Stanton", "Stanton System"), ("Stanton2", "Crusader")],
            ),
            QuantumTravelState::Traveling,
            Some("Crusader"),
            Some(142.2),
            Some(29_592_945_217.9),
        );
        let s = TelemetrySnapshot::from_frame(&f, Instant::now());
        assert_eq!(s.sequence, Some(7));
        assert_eq!(s.shard_id.as_deref(), Some("pub_use1b_12881860_130"));
        assert_eq!(s.system.as_deref(), Some("Stanton"));
        let q = s.quantum.unwrap();
        assert_eq!(q.traveling, Some(true));
        assert_eq!(q.qt_destination_eta_seconds, Some(142.2));
        assert_eq!(q.qt_remaining_distance_m, Some(29_592_945_217.9));
        assert_eq!(s.locomotion, Some("seated"));
    }

    #[test]
    fn issue21_missing_vehicle_clears_quantum_and_instruments() {
        // Ground vehicle pilot: header, game, actor only.
        let f = with_location(base(1), &[("Stanton", "Stanton System")]);
        let s = TelemetrySnapshot::from_frame(&f, Instant::now());
        assert!(!s.vehicle_present);
        assert!(s.quantum.is_none());
        assert!(s.radar_altitude_m.is_none());
        assert!(s.speed_mps.is_none());
        // Actor-derived system still available.
        assert_eq!(s.system.as_deref(), Some("Stanton"));
    }

    #[test]
    fn issue24_radar_altitude_flt_max_is_sanitized() {
        let f = with_quantum(base(1), QuantumTravelState::Traveling, None, None, None);
        let s = TelemetrySnapshot::from_frame(&f, Instant::now());
        assert!(s.vehicle_present);
        assert_eq!(s.radar_altitude_m, None);
        assert_eq!(s.speed_mps, Some(200.0));
    }

    #[test]
    fn issue33_station_destination_missing_still_accepts_qt() {
        let f = with_quantum(
            base(1),
            QuantumTravelState::Traveling,
            None,
            Some(173.4),
            Some(36_435_045_441.9),
        );
        let q = TelemetrySnapshot::from_frame(&f, Instant::now()).quantum.unwrap();
        assert_eq!(q.destination, None);
        assert_eq!(q.state, QtState::Traveling);
        assert_eq!(q.traveling, Some(true));
        assert_eq!(q.qt_destination_eta_seconds, Some(173.4));
        assert_eq!(q.qt_remaining_distance_m, Some(36_435_045_441.9));
    }

    #[test]
    fn invalid_qt_numbers_are_dropped() {
        let f = with_quantum(
            base(1),
            QuantumTravelState::Traveling,
            None,
            Some(f32::NAN),
            Some(-1.0),
        );
        let q = TelemetrySnapshot::from_frame(&f, Instant::now()).quantum.unwrap();
        assert_eq!(q.qt_destination_eta_seconds, None);
        assert_eq!(q.qt_remaining_distance_m, None);
        assert_eq!(q.traveling, Some(true));
    }

    #[test]
    fn shard_absent_without_debug_info_or_invalid_format() {
        let s = TelemetrySnapshot::from_frame(&base(1), Instant::now());
        assert!(!s.debug_info_present);
        assert!(s.shard_id.is_none());

        let s = TelemetrySnapshot::from_frame(&with_debug_shard(base(1), None), Instant::now());
        assert!(s.debug_info_present);
        assert!(s.shard_id.is_none());

        let s = TelemetrySnapshot::from_frame(&with_debug_shard(base(1), Some("weird")), Instant::now());
        assert!(s.shard_id.is_none());
        assert_eq!(s.shard_id_raw.as_deref(), Some("weird"));
    }

    #[test]
    fn empty_or_unknown_location_gives_no_system() {
        let s = TelemetrySnapshot::from_frame(&with_location(base(1), &[]), Instant::now());
        assert!(s.system.is_none());
        let s = TelemetrySnapshot::from_frame(&with_location(base(1), &[("Terra", "Terra")]), Instant::now());
        assert!(s.system.is_none());
        assert_eq!(s.system_raw.as_deref(), Some("Terra"));
    }
}
