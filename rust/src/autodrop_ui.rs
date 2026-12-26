//! Opt-in QT Auto-Drop UI and controller glue.
//!
//! Disabled by default on every startup: the opt-in checkbox is session-only and
//! is never read from or written to config. While it is unchecked the action
//! worker refuses every call, so the app stays strictly read-only.
//!
//! Official SDK actions only (ListTriggerableActions / TriggerGameAction) on
//! 127.0.0.1. No keystrokes, mouse input or hooks.

use sc_bookmarks::guidance::approach;
use sc_bookmarks_telemetry::actions::{ActionResults, ActionWorker};
use sc_bookmarks_telemetry::autodrop::{
    effective_hold_ms, AutoDrop, Decision, DisarmReason, DropInput, DropMode, AUTO_DROP_ACTIONS,
    DEFAULT_HOLD_MS, MAX_HOLD_MS, MAX_LEAD_MS,
};
use sc_bookmarks_telemetry::fusion::ConnectionState;
use sc_bookmarks_telemetry::normalize::QtState;
use sc_bookmarks_telemetry::passphrase::PassphraseProvider;
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DistanceUnit {
    Km,
    Mm,
}

pub struct AutoDropUi {
    pub core: AutoDrop,
    /// Session-only opt-in. Always false at startup.
    pub opt_in: bool,
    worker: Option<ActionWorker>,
    worker_endpoint: String,
    listed_once: bool,
    pub unit: DistanceUnit,
    manual_text: String,
    lead_text: String,
    hold_text: String,
    pub message: String,
    pub last_fire: Option<String>,
    results: ActionResults,
    last_version: u64,
}

impl Default for AutoDropUi {
    fn default() -> Self {
        Self {
            core: AutoDrop::default(),
            opt_in: false,
            worker: None,
            worker_endpoint: String::new(),
            listed_once: false,
            unit: DistanceUnit::Km,
            manual_text: String::new(),
            lead_text: "500".into(),
            hold_text: DEFAULT_HOLD_MS.to_string(),
            message: String::new(),
            last_fire: None,
            results: ActionResults::default(),
            last_version: 0,
        }
    }
}

/// Navigation inputs computed by the app from live guidance.
pub struct NavInputs {
    pub target_key: Option<String>,
    pub seconds_to_closest: Option<f64>,
    pub along_track_km: Option<f64>,
    pub fresh: bool,
}

/// Closest-approach geometry, identical to sc-bookmarks guidance/ExitAlert:
///
///   d       = target - position                       (km)
///   seconds = dot(d, velocity) / dot(velocity, velocity)
///   along   = seconds * |velocity|                    (km still to fly to the closest point)
///
/// Fire when `seconds <= lead_ms / 1000`, after the approach was seen ahead of
/// the lead (or with seconds >= 0), while QT is TRAVELING and telemetry is fresh.
pub fn nav_from_guidance(
    position: Option<[f64; 3]>,
    target: Option<[f64; 3]>,
    velocity: [f64; 3],
    same_system: bool,
) -> (Option<f64>, Option<f64>) {
    let (Some(p), Some(t)) = (position, target) else {
        return (None, None);
    };
    if !same_system {
        return (None, None);
    }
    let a = approach(p, t, velocity);
    let speed = (velocity[0] * velocity[0] + velocity[1] * velocity[1] + velocity[2] * velocity[2]).sqrt();
    (a.seconds, a.seconds.map(|s| s * speed))
}

impl AutoDropUi {
    fn ensure_worker(&mut self, endpoint: &str, provider: Arc<dyn PassphraseProvider>) {
        if self.worker.is_none() || self.worker_endpoint != endpoint {
            self.worker = Some(ActionWorker::start(endpoint.to_owned(), provider));
            self.worker_endpoint = endpoint.to_owned();
            self.listed_once = false;
        }
        if let Some(w) = &self.worker {
            w.set_opt_in(self.opt_in);
        }
    }

    fn holdable(&self, action: &str) -> Option<bool> {
        self.results
            .actions
            .as_ref()
            .and_then(|l| l.iter().find(|a| a.action_name == action))
            .map(|a| a.holdable)
    }

    fn listed(&self, action: &str) -> Option<bool> {
        self.results.actions.as_ref().map(|l| l.iter().any(|a| a.action_name == action))
    }

    /// Build the controller input from the telemetry view and nav inputs.
    pub fn input(
        &self,
        view: &sc_bookmarks_telemetry::fusion::TelemetryView,
        nav: &NavInputs,
        now: Instant,
    ) -> DropInput {
        let snap = view.snapshot.as_ref();
        let q = snap.and_then(|s| s.quantum.as_ref());
        DropInput {
            now,
            opt_in: self.opt_in,
            connected: view.state == ConnectionState::Connected,
            snapshot_at: snap.map(|s| s.received_at),
            qt_state: q.map(|q| q.state),
            qt_destination: q.and_then(|q| q.destination.clone()),
            remaining_distance_m: q.and_then(|q| q.qt_remaining_distance_m),
            eta_seconds: q.and_then(|q| q.qt_destination_eta_seconds),
            nav_target_key: nav.target_key.clone(),
            nav_seconds_to_closest: nav.seconds_to_closest,
            nav_along_track_km: nav.along_track_km,
            nav_fresh: nav.fresh,
        }
    }

    /// Evaluate once per frame. Sends at most one TriggerGameAction per arming.
    pub fn tick(
        &mut self,
        endpoint: &str,
        provider: Arc<dyn PassphraseProvider>,
        view: &sc_bookmarks_telemetry::fusion::TelemetryView,
        nav: &NavInputs,
    ) {
        if self.opt_in {
            self.ensure_worker(endpoint, provider);
            if !self.listed_once {
                if let Some(w) = &self.worker {
                    w.request_list();
                }
                self.listed_once = true;
            }
        } else if let Some(w) = &self.worker {
            w.set_opt_in(false);
        }
        if let Some(w) = &self.worker {
            let r = w.results();
            if r.version != self.last_version {
                self.last_version = r.version;
            }
            self.results = r;
        }
        let input = self.input(view, nav, Instant::now());
        if self.core.evaluate(&input) == Decision::Fire {
            let action = self.core.action.clone();
            if self.listed(&action) == Some(false) {
                self.core.disarm(DisarmReason::ActionUnavailable);
                self.last_fire = Some(format!(
                    "Drop point reached, but {action} is not in the game's triggerable action list. Nothing was sent."
                ));
                return;
            }
            let hold = effective_hold_ms(self.core.hold_ms, self.holdable(&action));
            let sent = self
                .worker
                .as_ref()
                .map(|w| w.request_trigger(&action, hold))
                .unwrap_or(false);
            self.last_fire = Some(if sent {
                format!("Auto-Drop sent {action} (hold_ms {hold}) once and disarmed.")
            } else {
                format!("Auto-Drop reached the drop point but {action} was not sent (opt-in off).")
            });
        }
    }

    pub fn show(&mut self, ui: &mut eframe::egui::Ui, arm_input: &DropInput) {
        use eframe::egui;
        ui.group(|ui| {
            ui.label(egui::RichText::new("QT Auto-Drop (Opt-In Telemetry Actions)").strong());
            ui.weak("Off by default on every launch. Uses only the official ListTriggerableActions / TriggerGameAction calls on 127.0.0.1. Requires Game Telemetry Actions = Yes in Star Citizen settings.");
            let before = self.opt_in;
            ui.checkbox(&mut self.opt_in, "Allow QT Auto-Drop via Telemetry Actions");
            if before && !self.opt_in {
                self.core.disarm(DisarmReason::OptInOff);
                if let Some(w) = &self.worker {
                    w.set_opt_in(false);
                }
                self.listed_once = false;
            }
            if !self.opt_in {
                ui.weak("Read-only mode: no TriggerGameAction calls are made.");
                if let Some(r) = self.core.last_reason() {
                    ui.weak(r.label());
                }
                return;
            }

            ui.horizontal_wrapped(|ui| {
                ui.label("Mode:");
                ui.radio_value(&mut self.core.mode, DropMode::NavGuided, "Nav-Guided (stop between two points)");
                ui.radio_value(&mut self.core.mode, DropMode::ManualDistance, "Manual remaining distance");
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Action:");
                egui::ComboBox::from_id_salt("autodrop_action")
                    .selected_text(self.core.action.clone())
                    .show_ui(ui, |ui| {
                        for a in AUTO_DROP_ACTIONS {
                            ui.selectable_value(&mut self.core.action, a.to_string(), a);
                        }
                    });
                if ui.button("Refresh Actions").clicked() {
                    if let Some(w) = &self.worker {
                        w.request_list();
                    }
                }
            });
            for a in AUTO_DROP_ACTIONS {
                let text = match (self.listed(a), self.holdable(a)) {
                    (Some(true), Some(true)) => "available, holdable",
                    (Some(true), _) => "available, not holdable (tap)",
                    (Some(false), _) => "not listed by the game",
                    (None, _) => "not checked yet",
                };
                ui.weak(format!("  {a}: {text}"));
            }
            if let Some(e) = &self.results.list_error {
                ui.weak(format!("ListTriggerableActions: {e}"));
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("Lead time (ms):");
                if ui.add(egui::TextEdit::singleline(&mut self.lead_text).desired_width(60.)).changed() {
                    if let Ok(v) = self.lead_text.trim().parse::<u32>() {
                        self.core.lead_ms = v.min(MAX_LEAD_MS);
                    }
                }
                ui.label("Hold (ms):");
                if ui.add(egui::TextEdit::singleline(&mut self.hold_text).desired_width(60.)).changed() {
                    if let Ok(v) = self.hold_text.trim().parse::<u32>() {
                        self.core.hold_ms = v.min(MAX_HOLD_MS);
                    }
                }
                let h = self.holdable(&self.core.action);
                ui.weak(format!("sent hold_ms: {}", effective_hold_ms(self.core.hold_ms, h)));
            });
            if self.core.mode == DropMode::ManualDistance {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Drop when remaining <=");
                    if ui.add(egui::TextEdit::singleline(&mut self.manual_text).desired_width(80.)).changed() {
                        self.parse_manual();
                    }
                    if ui.radio_value(&mut self.unit, DistanceUnit::Km, "km").changed() {
                        self.parse_manual();
                    }
                    if ui.radio_value(&mut self.unit, DistanceUnit::Mm, "Mm").changed() {
                        self.parse_manual();
                    }
                });
            } else {
                ui.weak(format!(
                    "Nav-Guided: fires when seconds to closest approach to the selected bookmark <= {:.3} s (lead). seconds = dot(target - position, velocity) / dot(velocity, velocity).",
                    self.core.lead_s()
                ));
            }

            ui.horizontal(|ui| {
                if !self.core.armed() {
                    if ui.button("Arm Auto-Drop").clicked() {
                        match self.core.arm(arm_input) {
                            Ok(()) => self.message = "Armed for this jump. Fires at most once.".into(),
                            Err(e) => self.message = e.into(),
                        }
                    }
                }
                let disarm = egui::Button::new(egui::RichText::new("DISARM").strong().size(18.))
                    .fill(egui::Color32::from_rgb(170, 40, 40))
                    .min_size(egui::vec2(140., 32.));
                if ui.add_enabled(self.core.armed(), disarm).clicked() {
                    self.core.disarm(DisarmReason::UserDisarm);
                    self.message = "Disarmed.".into();
                }
                ui.label(if self.core.armed() {
                    egui::RichText::new("ARMED").strong().color(egui::Color32::from_rgb(240, 170, 40))
                } else {
                    egui::RichText::new("Disarmed").color(egui::Color32::GRAY)
                });
            });

            if self.core.armed() {
                let mode = match self.core.mode {
                    DropMode::NavGuided => "Nav-Guided",
                    DropMode::ManualDistance => "Manual remaining distance",
                };
                ui.label(format!("Mode: {mode} · Action: {}", self.core.action));
                match self.core.mode {
                    DropMode::NavGuided => {
                        ui.label(format!("Target drop threshold: closest approach within {:.3} s", self.core.lead_s()));
                        ui.label(format!(
                            "Seconds to closest approach: {} · along-track to closest point: {}",
                            arm_input.nav_seconds_to_closest.map(|s| format!("{s:.2} s")).unwrap_or_else(|| "—".into()),
                            arm_input.nav_along_track_km.map(|k| format!("{k:.1} km")).unwrap_or_else(|| "—".into())
                        ));
                    }
                    DropMode::ManualDistance => {
                        ui.label(format!(
                            "Target drop threshold: remaining <= {:.1} km (lead {:.3} s)",
                            self.core.manual_threshold_m / 1000.0,
                            self.core.lead_s()
                        ));
                    }
                }
                ui.label(format!(
                    "QT remaining_distance_m: {} · closing rate: {}",
                    arm_input.remaining_distance_m.map(|d| format!("{:.1} km", d / 1000.0)).unwrap_or_else(|| "—".into()),
                    self.core.readout.qt_closing_mps.map(|r| format!("{:.1} km/s", r / 1000.0)).unwrap_or_else(|| "—".into())
                ));
                ui.label(format!(
                    "Estimated countdown to trigger: {}",
                    self.core.readout.countdown_s.map(|c| format!("{c:.1} s")).unwrap_or_else(|| "—".into())
                ));
                ui.label(format!(
                    "QT state: {}",
                    match arm_input.qt_state {
                        Some(QtState::Traveling) => "TRAVELING",
                        Some(_) => "not traveling",
                        None => "unknown",
                    }
                ));
                if let Some(n) = &self.core.readout.note {
                    ui.weak(n);
                }
            }
            if let Some(r) = self.core.last_reason() {
                ui.weak(r.label());
            }
            if let Some(f) = &self.last_fire {
                ui.label(f);
            }
            if let Some(t) = &self.results.last_trigger {
                ui.label(format!("Last TriggerGameAction status: {}", t.human()));
            }
            if !self.message.is_empty() {
                ui.weak(&self.message);
            }
        });
    }

    fn parse_manual(&mut self) {
        if let Ok(v) = self.manual_text.trim().parse::<f64>() {
            let m = match self.unit {
                DistanceUnit::Km => v * 1000.0,
                DistanceUnit::Mm => v * 1_000_000.0,
            };
            if m.is_finite() && m >= 0.0 {
                self.core.manual_threshold_m = m;
            }
        }
    }
}
