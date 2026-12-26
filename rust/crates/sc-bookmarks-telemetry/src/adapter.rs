//! Integration adapter for sc-bookmarks (egui/eframe).
//!
//! Hook points in DrDronez/sc-bookmarks @ 9411288 (0.0.13-alpha):
//!
//! 1. `rust/src/main.rs`, `impl eframe::App for Desktop`, `fn update` (line 202).
//!    The live OCR observation is ingested at lines 337-347:
//!    ```ignore
//!    if let Some(o) = &self.capture.observation {
//!        self.live.ingest(o);
//!        if !self.organization.extra.get("auto_system")...unwrap_or(true) {
//!            self.live.system = self.organization.system.clone();
//!        }
//!    ```
//!    Call [`TelemetryAdapter::poll`] once per `update`, then arbitrate.
//!
//! 2. `rust/src/live_ui.rs`, `Live { system, shard, motion: TravelMotion { quantum, .. } }`.
//!    OCR shard/system land in `Live::ingest` (lines 60-118). The adapter does not
//!    mutate `Live`; it returns fused values that callers read instead.
//!
//! 3. Manual system override (`auto_system == false`) always wins over telemetry,
//!    exactly as it wins over OCR today.
//!
//! 4. Asteroid capture (`main.rs` ~296-330) reads `o.shard` / `o.system` from the
//!    same-frame scan observation; use [`TelemetryAdapter::fuse_observation_metadata`]
//!    with those values as the OCR fallback.

use crate::fusion::{fuse, ConnectionState, Freshness, FusedLive, OcrValues, QtDestinationContext, Source, TelemetryView};
use crate::worker::TelemetrySidecar;
use std::time::Instant;

/// Values sc-bookmarks should use this frame, after arbitration.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectiveLive {
    pub system: String,
    pub system_source: Source,
    pub shard: String,
    pub shard_source: Source,
    /// `None` means neither source knows; keep current behaviour.
    pub quantum: Option<bool>,
    pub quantum_source: Source,
    /// QT destination ETA/distance, never a bookmark closest-approach ETA.
    pub qt_destination: Option<QtDestinationContext>,
    pub telemetry_state: ConnectionState,
}

#[derive(Default)]
pub struct TelemetryAdapter {
    sidecar: Option<TelemetrySidecar>,
    view: TelemetryView,
    pub freshness: Freshness,
    changed: bool,
}

impl TelemetryAdapter {
    pub fn attach(&mut self, sidecar: TelemetrySidecar) {
        self.sidecar = Some(sidecar);
    }

    /// Stop and drop the sidecar (e.g. user disables telemetry in Settings).
    pub fn detach(&mut self) {
        self.sidecar = None;
        self.view = TelemetryView::default();
    }

    pub fn enabled(&self) -> bool {
        self.sidecar.is_some()
    }

    /// Non-blocking poll; call at the top of `eframe::App::update`.
    /// Returns true if the view changed since the previous poll.
    pub fn poll(&mut self) -> bool {
        self.changed = match self.sidecar.as_mut() {
            Some(s) => {
                let changed = s.take_changed();
                if changed {
                    self.view = s.latest();
                }
                changed
            }
            None => false,
        };
        self.changed
    }

    pub fn view(&self) -> &TelemetryView {
        &self.view
    }

    /// Raw per-field arbitration result.
    pub fn fuse(&self, ocr: &OcrValues, now: Instant) -> FusedLive {
        fuse(&self.view, ocr, now, self.freshness)
    }

    /// Arbitrate using sc-bookmarks' current `Live` OCR values.
    ///
    /// `manual_system`: `Some(organization.system)` when `auto_system` is false.
    pub fn effective(
        &self,
        live_system: &str,
        live_shard: &str,
        live_quantum: bool,
        manual_system: Option<&str>,
        now: Instant,
    ) -> EffectiveLive {
        let ocr = OcrValues {
            shard: (!live_shard.is_empty()).then(|| live_shard.to_owned()),
            system: (!live_system.is_empty()).then(|| live_system.to_owned()),
            quantum: Some(live_quantum),
        };
        let f = self.fuse(&ocr, now);
        let (system, system_source) = match manual_system {
            Some(m) => (m.to_owned(), Source::Ocr),
            None => (f.system.value.clone().unwrap_or_default(), f.system.source),
        };
        EffectiveLive {
            system,
            system_source,
            shard: f.shard.value.clone().unwrap_or_default(),
            shard_source: f.shard.source,
            quantum: f.quantum.value,
            quantum_source: f.quantum.source,
            qt_destination: f.qt_destination,
            telemetry_state: self.view.state.clone(),
        }
    }

    /// For asteroid capture metadata: prefer fresh telemetry, else the same-frame OCR read.
    pub fn fuse_observation_metadata(
        &self,
        ocr_shard: Option<String>,
        ocr_system: Option<String>,
        now: Instant,
    ) -> (Option<String>, Option<String>) {
        let f = self.fuse(&OcrValues { shard: ocr_shard, system: ocr_system, quantum: None }, now);
        (f.shard.value, f.system.value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::fixtures::*;
    use crate::snapshot::TelemetrySnapshot;

    #[test]
    fn disabled_adapter_is_pure_ocr() {
        let mut a = TelemetryAdapter::default();
        assert!(!a.poll());
        let e = a.effective("Pyro", "", false, None, Instant::now());
        assert_eq!(e.system, "Pyro");
        assert_eq!(e.system_source, Source::Ocr);
        assert_eq!(e.shard, "");
        assert_eq!(e.quantum, Some(false));
        assert_eq!(e.telemetry_state, ConnectionState::Stopped);
    }

    #[test]
    fn manual_system_override_wins() {
        let mut a = TelemetryAdapter::default();
        let now = Instant::now();
        a.view = TelemetryView {
            state: ConnectionState::Connected,
            snapshot: Some(TelemetrySnapshot::from_frame(
                &with_location(base(1), &[("Stanton", "Stanton System")]),
                now,
            )),
            last_error: None,
            connections: 1,
        };
        let e = a.effective("Pyro", "", false, None, now);
        assert_eq!((e.system.as_str(), e.system_source), ("Stanton", Source::Telemetry));
        let e = a.effective("Pyro", "", false, Some("Nyx"), now);
        assert_eq!(e.system, "Nyx");
    }
}
