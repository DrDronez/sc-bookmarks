//! Background telemetry sidecar: a `std::thread` owning a tokio runtime that
//! streams frames and publishes the latest [`TelemetryView`] over a
//! `tokio::sync::watch` channel. The UI thread only calls `borrow()`/`has_changed()`,
//! which never await and never block on the network.

use crate::client::{ClientError, ReadOnlyTelemetryClient};
use crate::fusion::{ConnectionState, TelemetryView};
use crate::passphrase::{Passphrase, PassphraseProvider};
use crate::snapshot::TelemetrySnapshot;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tokio::sync::watch;

/// Called by the worker after publishing a new view, e.g. to wake egui.
pub type RepaintHook = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
pub struct WorkerConfig {
    /// `host:port`; must be loopback.
    pub endpoint: String,
    pub passphrase: Arc<dyn PassphraseProvider>,
    pub backoff_initial: Duration,
    pub backoff_max: Duration,
    /// If no frame arrives for this long, the stream is treated as dead.
    pub read_timeout: Duration,
    pub repaint: Option<RepaintHook>,
}

impl std::fmt::Debug for WorkerConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkerConfig")
            .field("endpoint", &self.endpoint)
            .field("passphrase_provider", &self.passphrase.kind())
            .field("backoff_initial", &self.backoff_initial)
            .field("backoff_max", &self.backoff_max)
            .field("read_timeout", &self.read_timeout)
            .finish()
    }
}

impl WorkerConfig {
    pub fn new(endpoint: impl Into<String>, passphrase: Arc<dyn PassphraseProvider>) -> Self {
        Self {
            endpoint: endpoint.into(),
            passphrase,
            backoff_initial: Duration::from_millis(500),
            backoff_max: Duration::from_secs(15),
            read_timeout: Duration::from_secs(5),
            repaint: None,
        }
    }
}

/// Handle owned by the egui app. Dropping it stops the worker and joins the thread.
pub struct TelemetrySidecar {
    rx: watch::Receiver<TelemetryView>,
    shutdown: Arc<AtomicBool>,
    cancel: Option<watch::Sender<bool>>,
    thread: Option<JoinHandle<()>>,
}

impl TelemetrySidecar {
    pub fn start(config: WorkerConfig) -> Self {
        let (tx, rx) = watch::channel(TelemetryView::default());
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let shutdown = Arc::new(AtomicBool::new(false));
        let flag = shutdown.clone();
        let thread = std::thread::Builder::new()
            .name("sc-telemetry-sidecar".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                    Ok(rt) => rt,
                    Err(_) => return,
                };
                rt.block_on(run(config, tx, cancel_rx, flag));
            })
            .expect("spawn telemetry sidecar thread");
        Self { rx, shutdown, cancel: Some(cancel_tx), thread: Some(thread) }
    }

    /// Non-blocking: clone the latest view.
    pub fn latest(&self) -> TelemetryView {
        self.rx.borrow().clone()
    }

    /// Non-blocking: true if a new view was published since the last call.
    pub fn take_changed(&mut self) -> bool {
        match self.rx.has_changed() {
            Ok(true) => {
                let _ = self.rx.borrow_and_update();
                true
            }
            _ => false,
        }
    }

    pub fn shutdown(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(c) = self.cancel.take() {
            let _ = c.send(true);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }

    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().map(|t| t.is_finished()).unwrap_or(true)
    }
}

impl Drop for TelemetrySidecar {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct Publisher {
    tx: watch::Sender<TelemetryView>,
    repaint: Option<RepaintHook>,
}

impl Publisher {
    fn update(&self, f: impl FnOnce(&mut TelemetryView)) {
        self.tx.send_modify(f);
        if let Some(r) = &self.repaint {
            r();
        }
    }
}

async fn run(
    config: WorkerConfig,
    tx: watch::Sender<TelemetryView>,
    mut cancel: watch::Receiver<bool>,
    shutdown: Arc<AtomicBool>,
) {
    let publisher = Publisher { tx, repaint: config.repaint.clone() };
    let mut backoff = config.backoff_initial;
    let stopped = |c: &watch::Receiver<bool>| *c.borrow() || shutdown.load(Ordering::SeqCst);

    while !stopped(&cancel) {
        let passphrase: Option<Passphrase> = match config.passphrase.load() {
            Ok(p) => p,
            Err(e) => {
                publisher.update(|v| {
                    v.state = ConnectionState::NoPassphrase;
                    v.last_error = Some(e.to_string());
                });
                None
            }
        };
        let Some(passphrase) = passphrase else {
            publisher.update(|v| {
                if v.state != ConnectionState::NoPassphrase {
                    v.state = ConnectionState::NoPassphrase;
                    v.last_error = Some("no telemetry passphrase configured".into());
                }
            });
            if sleep_or_cancel(Duration::from_secs(2), &mut cancel).await {
                break;
            }
            continue;
        };

        publisher.update(|v| v.state = ConnectionState::Connecting);
        let mut auth_failed = false;
        let mut got_frame = false;

        let connect = tokio::select! {
            _ = cancel.changed() => break,
            result = ReadOnlyTelemetryClient::connect(&config.endpoint, passphrase) => result,
        };
        let outcome: Result<(), ClientError> = match connect {
            Ok(mut client) => {
                let opened = tokio::select! {
                    _ = cancel.changed() => None,
                    result = tokio::time::timeout(config.read_timeout, client.stream()) => Some(result),
                };
                match opened {
                    None => break,
                    Some(Err(_)) => Err(ClientError::Unavailable(
                        "telemetry stream open timed out".into(),
                    )),
                    Some(Ok(Err(e))) => Err(e),
                    Some(Ok(Ok(mut stream))) => {
                        publisher.update(|v| {
                            v.state = ConnectionState::Connected;
                            v.last_error = None;
                            v.connections += 1;
                            // Drop any snapshot from a previous connection until a new frame arrives.
                            v.snapshot = None;
                        });
                        loop {
                            tokio::select! {
                                _ = cancel.changed() => break Ok(()),
                                next = tokio::time::timeout(config.read_timeout, stream.message()) => {
                                    match next {
                                        Err(_) => break Err(ClientError::Unavailable("no telemetry frame within read timeout".into())),
                                        Ok(Ok(Some(frame))) => {
                                            got_frame = true;
                                            let snap = TelemetrySnapshot::from_frame(&frame, Instant::now());
                                            publisher.update(|v| {
                                                v.state = ConnectionState::Connected;
                                                v.snapshot = Some(snap);
                                            });
                                        }
                                        Ok(Ok(None)) => break Err(ClientError::Unavailable("stream ended".into())),
                                        Ok(Err(status)) => break Err(status.into()),
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Err(e) => Err(e),
        };

        if stopped(&cancel) {
            break;
        }
        if let Err(e) = outcome {
            auth_failed = matches!(e, ClientError::Unauthenticated);
            publisher.update(|v| {
                v.state = if auth_failed { ConnectionState::Unauthenticated } else { ConnectionState::Reconnecting };
                v.last_error = Some(e.to_string());
                // Never keep serving values from a dead stream as "connected".
            });
        } else {
            publisher.update(|v| v.state = ConnectionState::Reconnecting);
        }

        if got_frame {
            backoff = config.backoff_initial;
        }
        // Wrong passphrase will not fix itself; poll slowly so a newly entered
        // passphrase is picked up without hammering the service (RESOURCE_EXHAUSTED).
        let wait = if auth_failed { config.backoff_max } else { backoff };
        if sleep_or_cancel(wait, &mut cancel).await {
            break;
        }
        if !auth_failed {
            backoff = (backoff * 2).min(config.backoff_max);
        }
    }
    publisher.update(|v| {
        v.state = ConnectionState::Stopped;
        v.snapshot = None;
    });
}

/// Sleep unless cancelled. Returns true if cancelled.
async fn sleep_or_cancel(d: Duration, cancel: &mut watch::Receiver<bool>) -> bool {
    if *cancel.borrow() {
        return true;
    }
    tokio::select! {
        _ = tokio::time::sleep(d) => false,
        _ = cancel.changed() => true,
    }
}
