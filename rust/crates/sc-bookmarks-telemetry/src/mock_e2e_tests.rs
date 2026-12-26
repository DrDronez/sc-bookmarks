//! End-to-end test: local mock gRPC game on 127.0.0.1:<ephemeral>, real generated
//! protobuf frames, passphrase metadata verification, sidecar snapshots,
//! disconnect/reconnect, wrong passphrase, and clean shutdown.

use crate::fusion::{fuse, ConnectionState, Freshness, OcrValues, Source};
use crate::passphrase::{PassphraseProvider, SessionPassphrase};
use crate::pb::game_telemetry_service_server::{GameTelemetryService, GameTelemetryServiceServer};
use crate::pb::*;
use crate::worker::{TelemetrySidecar, WorkerConfig};
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Request, Response, Status};

const PASS: &str = "MockPass-123";

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Ship,
    /// Issue #21: ground vehicle pilot, no vehicle frame.
    GroundVehicle,
}

struct Mock {
    mode: Arc<Mutex<Mode>>,
    streams_opened: Arc<AtomicU32>,
    drop_after: Arc<Mutex<Option<u32>>>,
    seen_auth: Arc<Mutex<Vec<String>>>,
    action_calls: Arc<AtomicU32>,
}

fn frame(seq: u64, mode: Mode) -> TelemetryStreamResponse {
    let mut f = TelemetryStreamResponse {
        header: Some(FrameHeader { sequence: seq, game_time_unix_ms: 1_800_000_000_000 + seq as i64 * 50 }),
        game: Some(GameFrame {
            state: 3,
            debug: Some(GameDebugInfo { shard_id: Some("pub_use1b_12881860_130".into()), ..Default::default() }),
            ..Default::default()
        }),
        actor: Some(ActorFrame {
            state: Some(ActorState {
                locomotion: ActorLocomotionState::Seated as i32,
                location: Some(ActorLocation {
                    hierarchy: vec![
                        LocationName { id: "Stanton".into(), display_name: "Stanton System".into() },
                        LocationName { id: "Stanton2".into(), display_name: "Crusader".into() },
                    ],
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    if mode == Mode::Ship {
        f.vehicle = Some(VehicleFrame {
            state: Some(VehicleState {
                quantum_travel: Some(VehicleQuantumTravel {
                    state: QuantumTravelState::Traveling as i32,
                    destination: None, // issue #33: station destination not set
                    eta_seconds: Some(173.4),
                    remaining_distance_m: Some(36_435_045_441.9),
                    ..Default::default()
                }),
                flight: Some(VehicleFlight {
                    instruments: Some(VehicleFlightInstruments { radar_altitude: f32::MAX, ..Default::default() }),
                    ..Default::default()
                }),
                ..Default::default()
            }),
        });
    }
    f
}

#[tonic::async_trait]
impl GameTelemetryService for Mock {
    type TelemetryStreamStream =
        Pin<Box<dyn tokio_stream::Stream<Item = Result<TelemetryStreamResponse, Status>> + Send>>;

    async fn telemetry_stream(
        &self,
        request: Request<TelemetryStreamRequest>,
    ) -> Result<Response<Self::TelemetryStreamStream>, Status> {
        let auth = request
            .metadata()
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_owned();
        self.seen_auth.lock().unwrap().push(auth.clone());
        if auth != format!("Bearer {PASS}") {
            return Err(Status::unauthenticated("bad passphrase"));
        }
        self.streams_opened.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel(8);
        let mode = self.mode.clone();
        let drop_after = *self.drop_after.lock().unwrap();
        tokio::spawn(async move {
            let mut seq = 0u64;
            loop {
                seq += 1;
                let m = *mode.lock().unwrap();
                if tx.send(Ok(frame(seq, m))).await.is_err() {
                    break;
                }
                if drop_after.is_some_and(|n| seq >= n as u64) {
                    break; // simulate the game closing the stream
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        });
        Ok(Response::new(Box::pin(ReceiverStream::new(rx))))
    }

    async fn trigger_game_action(
        &self,
        _r: Request<TriggerGameActionRequest>,
    ) -> Result<Response<TriggerGameActionResponse>, Status> {
        self.action_calls.fetch_add(1, Ordering::SeqCst);
        Err(Status::unimplemented("mock"))
    }

    async fn list_triggerable_actions(
        &self,
        _r: Request<ListTriggerableActionsRequest>,
    ) -> Result<Response<ListTriggerableActionsResponse>, Status> {
        self.action_calls.fetch_add(1, Ordering::SeqCst);
        Err(Status::unimplemented("mock"))
    }
}

struct Harness {
    endpoint: String,
    mode: Arc<Mutex<Mode>>,
    streams_opened: Arc<AtomicU32>,
    drop_after: Arc<Mutex<Option<u32>>>,
    seen_auth: Arc<Mutex<Vec<String>>>,
    action_calls: Arc<AtomicU32>,
    shutdown: tokio::sync::oneshot::Sender<()>,
}

async fn start_mock() -> Harness {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mode = Arc::new(Mutex::new(Mode::Ship));
    let streams_opened = Arc::new(AtomicU32::new(0));
    let drop_after = Arc::new(Mutex::new(None));
    let seen_auth = Arc::new(Mutex::new(Vec::new()));
    let action_calls = Arc::new(AtomicU32::new(0));
    let mock = Mock {
        mode: mode.clone(),
        streams_opened: streams_opened.clone(),
        drop_after: drop_after.clone(),
        seen_auth: seen_auth.clone(),
        action_calls: action_calls.clone(),
    };
    let (shutdown, rx) = tokio::sync::oneshot::channel();
    let incoming = tokio_stream::wrappers::TcpListenerStream::new(listener);
    tokio::spawn(async move {
        tonic::transport::Server::builder()
            .add_service(GameTelemetryServiceServer::new(mock))
            .serve_with_incoming_shutdown(incoming, async {
                let _ = rx.await;
            })
            .await
            .unwrap();
    });
    Harness { endpoint: addr.to_string(), mode, streams_opened, drop_after, seen_auth, action_calls, shutdown }
}

fn wait_for(sidecar: &TelemetrySidecar, timeout: Duration, pred: impl Fn(&crate::fusion::TelemetryView) -> bool) -> Option<crate::fusion::TelemetryView> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        let v = sidecar.latest();
        if pred(&v) {
            return Some(v);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

fn config(endpoint: &str, pass: &str) -> WorkerConfig {
    let s = SessionPassphrase::new();
    s.set(pass).unwrap();
    let mut c = WorkerConfig::new(endpoint.to_owned(), Arc::new(s) as Arc<dyn PassphraseProvider>);
    c.backoff_initial = Duration::from_millis(100);
    c.backoff_max = Duration::from_millis(400);
    c
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sidecar_streams_updates_reconnects_and_shuts_down() {
    let h = start_mock().await;
    *h.drop_after.lock().unwrap() = Some(4);

    let repaints = Arc::new(AtomicU32::new(0));
    let rp = repaints.clone();
    let mut cfg = config(&h.endpoint, PASS);
    cfg.repaint = Some(Arc::new(move || {
        rp.fetch_add(1, Ordering::SeqCst);
    }));
    let mut sidecar = TelemetrySidecar::start(cfg);

    // First connection delivers frames with normalized fields.
    let v = wait_for(&sidecar, Duration::from_secs(5), |v| {
        v.state == ConnectionState::Connected && v.snapshot.as_ref().is_some_and(|s| s.quantum.is_some())
    })
    .expect("snapshot from first connection");
    let s = v.snapshot.clone().unwrap();
    assert_eq!(s.shard_id.as_deref(), Some("pub_use1b_12881860_130"));
    assert_eq!(s.system.as_deref(), Some("Stanton"));
    let q = s.quantum.clone().unwrap();
    assert_eq!(q.traveling, Some(true));
    assert_eq!(q.destination, None);
    assert_eq!(q.qt_destination_eta_seconds, Some(173.4));
    assert_eq!(s.radar_altitude_m, None, "FLT_MAX radar altitude sanitized");

    // Fusion prefers telemetry while fresh.
    let ocr = OcrValues { shard: None, system: Some("Pyro".into()), quantum: Some(false) };
    let fused = fuse(&sidecar.latest(), &ocr, Instant::now(), Freshness::default());
    assert_eq!(fused.system.source, Source::Telemetry);

    // Server drops after 4 frames; worker reconnects (drop_after stays 4, so it keeps cycling).
    let v = wait_for(&sidecar, Duration::from_secs(8), |v| v.connections >= 3)
        .expect("reconnected at least twice");
    assert!(v.connections >= 3);
    assert!(h.streams_opened.load(Ordering::SeqCst) >= 3);

    // Passphrase metadata was sent exactly as "Bearer <pass>".
    let seen = h.seen_auth.lock().unwrap().clone();
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|a| a == &format!("Bearer {PASS}")), "{seen:?}");

    // Issue #21: switch mock to ground vehicle -> quantum becomes None, system stays.
    *h.drop_after.lock().unwrap() = None;
    *h.mode.lock().unwrap() = Mode::GroundVehicle;
    let v = wait_for(&sidecar, Duration::from_secs(8), |v| {
        v.state == ConnectionState::Connected
            && v.snapshot.as_ref().is_some_and(|s| !s.vehicle_present && s.sequence.is_some_and(|q| q > 2))
    })
    .expect("ground vehicle frames");
    let s = v.snapshot.unwrap();
    assert!(s.quantum.is_none());
    assert_eq!(s.system.as_deref(), Some("Stanton"));
    let fused = fuse(&sidecar.latest(), &ocr, Instant::now(), Freshness::default());
    assert_eq!(fused.quantum.source, Source::Ocr);

    assert!(repaints.load(Ordering::SeqCst) > 0, "repaint hook invoked");
    assert_eq!(h.action_calls.load(Ordering::SeqCst), 0, "no action RPCs called");

    // Clean shutdown.
    let t = Instant::now();
    sidecar.shutdown();
    assert!(t.elapsed() < Duration::from_secs(3));
    assert!(sidecar.is_finished());
    assert_eq!(sidecar.latest().state, ConnectionState::Stopped);
    let _ = h.shutdown.send(());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wrong_passphrase_is_unauthenticated_and_falls_back_to_ocr() {
    let h = start_mock().await;
    let sidecar = TelemetrySidecar::start(config(&h.endpoint, "wrong-pass"));
    let v = wait_for(&sidecar, Duration::from_secs(5), |v| v.state == ConnectionState::Unauthenticated)
        .expect("unauthenticated state");
    assert!(v.snapshot.is_none());
    assert!(!format!("{v:?}").contains("wrong-pass"));
    let ocr = OcrValues { shard: None, system: Some("Pyro".into()), quantum: Some(false) };
    let fused = fuse(&v, &ocr, Instant::now(), Freshness::default());
    assert_eq!(fused.system.source, Source::Ocr);
    assert_eq!(h.streams_opened.load(Ordering::SeqCst), 0);
    drop(sidecar);
    let _ = h.shutdown.send(());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn game_not_running_reconnects_without_blocking_ui() {
    // Reserve then release a port so nothing listens there.
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = l.local_addr().unwrap().to_string();
    drop(l);
    let sidecar = TelemetrySidecar::start(config(&endpoint, PASS));
    let v = wait_for(&sidecar, Duration::from_secs(8), |v| v.state == ConnectionState::Reconnecting)
        .expect("reconnecting state");
    // UI-side reads are instant.
    let t = Instant::now();
    for _ in 0..1000 {
        let _ = sidecar.latest();
    }
    assert!(t.elapsed() < Duration::from_millis(500));
    let fused = fuse(&v, &OcrValues { system: Some("Nyx".into()), ..Default::default() }, Instant::now(), Freshness::default());
    assert_eq!(fused.system.value.as_deref(), Some("Nyx"));
    drop(sidecar); // Drop joins the thread
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn non_local_endpoint_is_refused() {
    let sidecar = TelemetrySidecar::start(config("192.168.1.50:2942", PASS));
    let v = wait_for(&sidecar, Duration::from_secs(5), |v| {
        v.last_error.as_deref().is_some_and(|e| e.contains("must be local"))
    });
    assert!(v.is_some(), "non-local endpoint refused");
    drop(sidecar);
}

struct HangOpen;

#[tonic::async_trait]
impl GameTelemetryService for HangOpen {
    type TelemetryStreamStream =
        Pin<Box<dyn tokio_stream::Stream<Item = Result<TelemetryStreamResponse, Status>> + Send>>;

    async fn telemetry_stream(
        &self,
        _request: Request<TelemetryStreamRequest>,
    ) -> Result<Response<Self::TelemetryStreamStream>, Status> {
        std::future::pending().await
    }

    async fn trigger_game_action(
        &self,
        _r: Request<TriggerGameActionRequest>,
    ) -> Result<Response<TriggerGameActionResponse>, Status> {
        Err(Status::unimplemented("hang mock"))
    }

    async fn list_triggerable_actions(
        &self,
        _r: Request<ListTriggerableActionsRequest>,
    ) -> Result<Response<ListTriggerableActionsResponse>, Status> {
        Err(Status::unimplemented("hang mock"))
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hung_stream_open_times_out_and_shutdown_does_not_block() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = listener.local_addr().unwrap().to_string();
    let incoming = tokio_stream::wrappers::TcpListenerStream::new(listener);
    let (shutdown, rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        tonic::transport::Server::builder()
            .add_service(GameTelemetryServiceServer::new(HangOpen))
            .serve_with_incoming_shutdown(incoming, async {
                let _ = rx.await;
            })
            .await
            .unwrap();
    });

    let mut cfg = config(&endpoint, PASS);
    cfg.read_timeout = Duration::from_millis(400);
    let sidecar = TelemetrySidecar::start(cfg);
    let timed_out = wait_for(&sidecar, Duration::from_secs(5), |v| {
        v.last_error
            .as_deref()
            .is_some_and(|e| e.contains("stream open timed out"))
    });
    assert!(timed_out.is_some(), "hung stream open should time out");

    let t = Instant::now();
    drop(sidecar);
    assert!(
        t.elapsed() < Duration::from_secs(2),
        "shutdown must not wait on a hung stream-open RPC"
    );
    let _ = shutdown.send(());
}
