//! "5.0 Telemetry (Read-Only)" settings panel and telemetry runtime state.
//!
//! READ/DISPLAY ONLY: the sidecar subscribes to `TelemetryStream` on
//! 127.0.0.1 only. The passphrase lives in zeroizing memory, Windows Credential
//! Manager, or the `SC_TELEMETRY_PASSPHRASE` environment variable. It is never
//! written to sc-bookmarks config files, logs or git.

use sc_bookmarks_telemetry::adapter::TelemetryAdapter;
use sc_bookmarks_telemetry::fusion::{ConnectionState, QtDestinationContext, Source};
use sc_bookmarks_telemetry::normalize::QtState;
use sc_bookmarks_telemetry::passphrase::{
    ChainedPassphrase, CredentialStore, EnvPassphrase, OsCredentialPassphrase,
    PassphraseProvider, SessionPassphrase, ENV_VAR,
};
use sc_bookmarks_telemetry::wincred::{os_store_available, platform_store, WINDOWS_CREDENTIAL_TARGET};
use sc_bookmarks_telemetry::worker::{TelemetrySidecar, WorkerConfig};
use serde_json::Value;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};
use zeroize::Zeroize;

pub const DEFAULT_PORT: u16 = 2942;
const SETTINGS_ENABLED: &str = "telemetry_enabled";
const SETTINGS_PORT: &str = "telemetry_port";

pub struct TelemetryUi {
    pub adapter: TelemetryAdapter,
    pub enabled: bool,
    pub port: u16,
    port_text: String,
    /// Masked input buffer. Zeroized after use.
    input: String,
    session: SessionPassphrase,
    store: Option<Arc<dyn CredentialStore>>,
    saved_present: Option<bool>,
    env_present: bool,
    message: String,
    /// (time, header.sequence) of recent snapshots, for the Hz display.
    frames: VecDeque<(Instant, u64)>,
    last_sequence: Option<u64>,
    pub show_panel: bool,
}

impl Default for TelemetryUi {
    fn default() -> Self {
        Self {
            adapter: TelemetryAdapter::default(),
            enabled: false,
            port: DEFAULT_PORT,
            port_text: DEFAULT_PORT.to_string(),
            input: String::new(),
            session: SessionPassphrase::new(),
            store: platform_store(),
            saved_present: None,
            env_present: false,
            message: String::new(),
            frames: VecDeque::new(),
            last_sequence: None,
            show_panel: false,
        }
    }
}

impl Drop for TelemetryUi {
    fn drop(&mut self) {
        self.input.zeroize();
    }
}

impl TelemetryUi {
    /// Load non-secret settings (enabled flag and port) from organization.json extras.
    pub fn load_settings(&mut self, extra: &BTreeMap<String, Value>) {
        self.enabled = extra
            .get(SETTINGS_ENABLED)
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.port = extra
            .get(SETTINGS_PORT)
            .and_then(Value::as_u64)
            .and_then(|p| u16::try_from(p).ok())
            .filter(|p| *p >= 1024)
            .unwrap_or(DEFAULT_PORT);
        self.port_text = self.port.to_string();
        self.refresh_indicators();
    }

    /// Write only non-secret settings. The passphrase is never stored here.
    pub fn save_settings(&self, extra: &mut BTreeMap<String, Value>) {
        extra.insert(SETTINGS_ENABLED.into(), Value::Bool(self.enabled));
        extra.insert(SETTINGS_PORT.into(), Value::from(self.port));
    }

    fn refresh_indicators(&mut self) {
        self.saved_present = self.store.as_ref().map(|s| {
            matches!(
                s.read(
                    sc_bookmarks_telemetry::passphrase::CREDENTIAL_SERVICE,
                    sc_bookmarks_telemetry::passphrase::CREDENTIAL_ACCOUNT
                ),
                Ok(Some(_))
            )
        });
        self.env_present = std::env::var(ENV_VAR).map(|v| !v.trim().is_empty()).unwrap_or(false);
    }

    pub fn provider(&self) -> Arc<dyn PassphraseProvider> {
        let mut providers: Vec<Arc<dyn PassphraseProvider>> = vec![Arc::new(self.session.clone())];
        if let Some(store) = &self.store {
            providers.push(Arc::new(OsCredentialPassphrase::new(store.clone())));
        }
        providers.push(Arc::new(EnvPassphrase));
        Arc::new(ChainedPassphrase::new(providers))
    }

    pub fn endpoint(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    /// (Re)start the sidecar with the current port and passphrase chain.
    pub fn start(&mut self, ctx: &eframe::egui::Context) {
        self.adapter.detach();
        self.frames.clear();
        self.last_sequence = None;
        if !self.enabled {
            return;
        }
        let mut config = WorkerConfig::new(self.endpoint(), self.provider());
        let ctx = ctx.clone();
        config.repaint = Some(Arc::new(move || ctx.request_repaint()));
        self.adapter.attach(TelemetrySidecar::start(config));
    }

    pub fn stop(&mut self) {
        self.adapter.detach();
        self.frames.clear();
        self.last_sequence = None;
    }

    /// Non-blocking poll; call once per egui update.
    pub fn poll(&mut self) {
        self.adapter.poll();
        if let Some(seq) = self
            .adapter
            .view()
            .snapshot
            .as_ref()
            .and_then(|s| s.sequence)
        {
            if self.last_sequence != Some(seq) {
                self.last_sequence = Some(seq);
                self.frames.push_back((Instant::now(), seq));
            }
        }
        let cutoff = Instant::now() - Duration::from_secs(3);
        while self.frames.front().is_some_and(|(t, _)| *t < cutoff) {
            self.frames.pop_front();
        }
    }

    fn hz(&self) -> Option<f32> {
        if self.frames.len() < 3 {
            return None;
        }
        let (first, _) = *self.frames.front()?;
        let (last, _) = *self.frames.back()?;
        let span = last.duration_since(first).as_secs_f32();
        (span > 0.2).then(|| (self.frames.len() - 1) as f32 / span)
    }

    fn status_pill(&self) -> (String, eframe::egui::Color32) {
        use eframe::egui::Color32;
        if !self.enabled || !self.adapter.enabled() {
            return ("Off".into(), Color32::GRAY);
        }
        match &self.adapter.view().state {
            ConnectionState::Stopped => ("Off".into(), Color32::GRAY),
            ConnectionState::Connecting => ("Connecting".into(), Color32::from_rgb(230, 180, 60)),
            ConnectionState::Connected => (
                match self.hz() {
                    Some(hz) => format!("Connected ({hz:.1} Hz)"),
                    None => "Connected".into(),
                },
                Color32::from_rgb(80, 200, 120),
            ),
            ConnectionState::Reconnecting => (
                "Game Offline (OCR Fallback)".into(),
                Color32::from_rgb(230, 140, 60),
            ),
            ConnectionState::Unauthenticated => ("Auth Error".into(), Color32::from_rgb(230, 80, 80)),
            ConnectionState::NoPassphrase => (
                "Passphrase needed (OCR Fallback)".into(),
                Color32::from_rgb(230, 180, 60),
            ),
        }
    }

    fn take_input(&mut self) -> String {
        let v = self.input.trim().to_owned();
        self.input.zeroize();
        self.input.clear();
        v
    }

    /// Draw the panel. Returns true if non-secret settings changed and should be saved.
    pub fn show(&mut self, ui: &mut eframe::egui::Ui, ctx: &eframe::egui::Context) -> bool {
        use eframe::egui;
        let mut settings_changed = false;
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("5.0 Telemetry (Read-Only)").strong());
                let (text, color) = self.status_pill();
                ui.label(egui::RichText::new(format!("● {text}")).color(color));
            });
            ui.weak("Reads the game's local TelemetryStream on 127.0.0.1 only. Never sends anything to the game.");
            ui.horizontal(|ui| {
                if ui
                    .checkbox(&mut self.enabled, "Use game telemetry (read-only)")
                    .changed()
                {
                    settings_changed = true;
                    if self.enabled {
                        self.start(ctx);
                    } else {
                        self.stop();
                    }
                }
                ui.label("Host: 127.0.0.1 (fixed)");
                ui.label("Port:");
                let resp = ui.add(egui::TextEdit::singleline(&mut self.port_text).desired_width(60.));
                if resp.lost_focus() {
                    match self.port_text.trim().parse::<u16>() {
                        Ok(p) if p >= 1024 => {
                            if p != self.port {
                                self.port = p;
                                settings_changed = true;
                                if self.enabled {
                                    self.start(ctx);
                                }
                            }
                        }
                        _ => {
                            self.message = "Port must be 1024–65535.".into();
                            self.port_text = self.port.to_string();
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Passphrase:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.input)
                        .password(true)
                        .desired_width(200.)
                        .hint_text("Game Telemetry Passphrase"),
                );
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("Connect (Session Only)").clicked() {
                    let v = self.take_input();
                    match self.session.set(&v) {
                        Ok(()) => {
                            self.enabled = true;
                            settings_changed = true;
                            self.start(ctx);
                            self.message = "Using passphrase for this session only.".into();
                        }
                        Err(e) => self.message = e.to_string(),
                    }
                }
                let store_ok = self.store.is_some() && os_store_available();
                if ui
                    .add_enabled(store_ok, egui::Button::new("Save to Windows Credential Manager"))
                    .clicked()
                {
                    let v = self.take_input();
                    let os = OsCredentialPassphrase::new(self.store.clone().unwrap());
                    match os.save(&v) {
                        Ok(()) => {
                            // Prefer the saved credential over an older session entry.
                            self.session.clear();
                            self.enabled = true;
                            settings_changed = true;
                            self.start(ctx);
                            self.refresh_indicators();
                            self.message = format!("Saved to Windows Credential Manager ({WINDOWS_CREDENTIAL_TARGET}).");
                        }
                        Err(e) => self.message = e.to_string(),
                    }
                    let mut v = v;
                    v.zeroize();
                }
                if ui
                    .add_enabled(store_ok, egui::Button::new("Clear Saved"))
                    .clicked()
                {
                    if let Some(store) = self.store.clone() {
                        match OsCredentialPassphrase::new(store).forget() {
                            Ok(()) => self.message = "Saved passphrase removed.".into(),
                            Err(e) => self.message = e.to_string(),
                        }
                    }
                    self.refresh_indicators();
                    if self.enabled {
                        self.start(ctx);
                    }
                }
                if ui.button("Forget Session Passphrase").clicked() {
                    self.session.clear();
                    if self.enabled {
                        self.start(ctx);
                    }
                    self.message = "Session passphrase cleared.".into();
                }
            });
            ui.horizontal_wrapped(|ui| {
                let saved = match (self.store.is_some() && os_store_available(), self.saved_present) {
                    (false, _) => "Windows Credential Manager: not available on this platform".to_string(),
                    (true, Some(true)) => "Saved credential: present".to_string(),
                    (true, _) => "Saved credential: none".to_string(),
                };
                ui.weak(saved);
                ui.weak(if self.env_present {
                    format!("· {ENV_VAR}: set")
                } else {
                    format!("· {ENV_VAR}: not set")
                });
                if ui.small_button("Refresh").clicked() {
                    self.refresh_indicators();
                }
            });
            if let Some(err) = &self.adapter.view().last_error {
                ui.weak(format!("Last telemetry status: {err}"));
            }
            if !self.message.is_empty() {
                ui.weak(&self.message);
            }
        });
        settings_changed
    }

    /// Compact per-field source indicators.
    pub fn show_sources(
        &self,
        ui: &mut eframe::egui::Ui,
        shard: (&str, Source),
        system: (&str, Source),
        quantum: (Option<bool>, Source),
        qt: Option<&QtDestinationContext>,
        manual_system: bool,
    ) {
        use eframe::egui;
        let src = |s: Source| match s {
            Source::Telemetry => "Telemetry",
            Source::Ocr => "OCR",
            Source::None => "—",
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Sources:").weak());
            let show = |v: &str| if v.is_empty() { "Unknown".to_string() } else { v.to_string() };
            ui.label(format!("Shard {} [{}]", show(shard.0), src(shard.1)));
            ui.label(format!(
                "· System {} [{}]",
                show(system.0),
                if manual_system { "Manual" } else { src(system.1) }
            ));
            let q = match quantum.0 {
                Some(true) => "in QT",
                Some(false) => "not in QT",
                None => "unknown",
            };
            ui.label(format!("· QT {} [{}]", q, src(quantum.1)));
        });
        if let Some(q) = qt {
            if q.state == QtState::Traveling {
                let eta = q
                    .qt_destination_eta_seconds
                    .map(|s| format!("{s:.1} s"))
                    .unwrap_or_else(|| "—".into());
                let dist = q
                    .qt_remaining_distance_m
                    .map(|m| {
                        if m >= 1_000_000.0 {
                            format!("{:.1} Mm", m / 1_000_000.0)
                        } else {
                            format!("{:.1} km", m / 1000.0)
                        }
                    })
                    .unwrap_or_else(|| "—".into());
                let dest = q
                    .destination
                    .as_deref()
                    .map(|d| format!(" to {d}"))
                    .unwrap_or_default();
                ui.label(format!(
                    "QT destination{dest}: ETA {eta} · remaining {dist} (to QT destination, not bookmark closest approach)"
                ));
            }
        }
    }
}
