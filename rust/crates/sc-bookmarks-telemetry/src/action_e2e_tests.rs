//! Mock-game tests for the opt-in action path and Auto-Drop end to end.

use crate::actions::{ActionClient, ActionWorker, RpcFailure, TriggerStatus};
use crate::autodrop::{AutoDrop, Decision, DisarmReason, DropInput, DropMode};
use crate::normalize::QtState;
use crate::passphrase::{PassphraseProvider, SessionPassphrase};
use crate::pb::game_telemetry_service_server::{GameTelemetryService, GameTelemetryServiceServer};
use crate::pb::*;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tonic::{Request, Response, Status};

const PASS: &str = "MockPass-123";

#[derive(Default)]
struct ActionMock {
    list_calls: AtomicU32,
    trigger_calls: AtomicU32,
    triggers: Mutex<Vec<(String, Option<u32>)>>,
    reply_status: AtomicU32,
    rpc_unimplemented: AtomicBool,
    bad_auth: AtomicU32,
}

impl ActionMock {
    fn check(&self, md: &tonic::metadata::MetadataMap) -> Result<(), Status> {
        let auth = md.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("");
        if auth != format!("Bearer {PASS}") {
            self.bad_auth.fetch_add(1, Ordering::SeqCst);
            return Err(Status::unauthenticated("bad"));
        }
        Ok(())
    }

}

#[tonic::async_trait]
impl GameTelemetryService for Arc<ActionMock> {
    type TelemetryStreamStream =
        Pin<Box<dyn tokio_stream::Stream<Item = Result<TelemetryStreamResponse, Status>> + Send>>;

    async fn telemetry_stream(
        &self,
        _r: Request<TelemetryStreamRequest>,
    ) -> Result<Response<Self::TelemetryStreamStream>, Status> {
        Err(Status::unimplemented("not used"))
    }

    async fn trigger_game_action(
        &self,
        r: Request<TriggerGameActionRequest>,
    ) -> Result<Response<TriggerGameActionResponse>, Status> {
        self.check(r.metadata())?;
        self.trigger_calls.fetch_add(1, Ordering::SeqCst);
        let req = r.into_inner();
        self.triggers.lock().unwrap().push((req.action_name, req.hold_ms));
        if self.rpc_unimplemented.load(Ordering::SeqCst) {
            return Err(Status::unimplemented("actions disabled"));
        }
        Ok(Response::new(TriggerGameActionResponse {
            status: self.reply_status.load(Ordering::SeqCst) as i32,
            message: String::new(),
        }))
    }

    async fn list_triggerable_actions(
        &self,
        r: Request<ListTriggerableActionsRequest>,
    ) -> Result<Response<ListTriggerableActionsResponse>, Status> {
        self.check(r.metadata())?;
        self.list_calls.fetch_add(1, Ordering::SeqCst);
        if self.rpc_unimplemented.load(Ordering::SeqCst) {
            return Err(Status::unimplemented("actions disabled"));
        }
        let a = |n: &str, h: bool| TriggerableAction { action_name: n.into(), category: "vehicle".into(), holdable: h };
        Ok(Response::new(ListTriggerableActionsResponse {
            actions: vec![a("v_toggle_qdrive_engagement", true), a("v_power_set_off", false)],
        }))
    }
}

async fn start() -> (Arc<ActionMock>, String) {
    let mock = Arc::new(ActionMock::default());
    mock.reply_status.store(1, Ordering::SeqCst);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let svc = mock.clone();
    tokio::spawn(async move {
        tonic::transport::Server::builder()
            .add_service(GameTelemetryServiceServer::new(svc))
            .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener))
            .await
            .unwrap();
    });
    (mock, addr.to_string())
}

fn provider() -> Arc<dyn PassphraseProvider> {
    let s = SessionPassphrase::new();
    s.set(PASS).unwrap();
    Arc::new(s)
}

fn input(now: Instant) -> DropInput {
    DropInput {
        now,
        opt_in: true,
        connected: true,
        snapshot_at: Some(now),
        qt_state: Some(QtState::Traveling),
        qt_destination: None,
        remaining_distance_m: Some(2_000_000.0),
        eta_seconds: Some(20.0),
        nav_target_key: Some("bm".into()),
        nav_seconds_to_closest: Some(10.0),
        nav_along_track_km: None,
        nav_fresh: true,
    }
}

#[tokio::test]
async fn not_opted_in_sends_zero_action_calls() {
    let (mock, ep) = start().await;
    let flag = Arc::new(AtomicBool::new(false));
    let c = ActionClient::new(ep, provider(), flag);
    assert!(c.list().await.is_err());
    let out = c.trigger("v_toggle_qdrive_engagement", 0).await;
    assert_eq!(out.status, TriggerStatus::NotOptedIn);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(mock.list_calls.load(Ordering::SeqCst), 0);
    assert_eq!(mock.trigger_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn discovery_reports_holdable_and_missing_actions() {
    let (mock, ep) = start().await;
    let c = ActionClient::new(ep, provider(), Arc::new(AtomicBool::new(true)));
    let list = c.list().await.unwrap();
    assert_eq!(mock.list_calls.load(Ordering::SeqCst), 1);
    let q = list.iter().find(|a| a.action_name == "v_toggle_qdrive_engagement").unwrap();
    assert!(q.holdable);
    let p = list.iter().find(|a| a.action_name == "v_power_set_off").unwrap();
    assert!(!p.holdable);
    assert!(list.iter().all(|a| a.action_name != "v_power_toggle"));
}

#[tokio::test]
async fn trigger_sends_hold_only_when_nonzero_and_maps_statuses() {
    let (mock, ep) = start().await;
    let c = ActionClient::new(ep, provider(), Arc::new(AtomicBool::new(true)));
    assert_eq!(c.trigger("v_toggle_qdrive_engagement", 200).await.status, TriggerStatus::Ok);
    assert_eq!(c.trigger("v_power_set_off", 0).await.status, TriggerStatus::Ok);
    let sent = mock.triggers.lock().unwrap().clone();
    assert_eq!(sent[0], ("v_toggle_qdrive_engagement".to_string(), Some(200)));
    assert_eq!(sent[1], ("v_power_set_off".to_string(), None));
    for (code, want) in [
        (2, TriggerStatus::UnknownAction),
        (3, TriggerStatus::MapInactive),
        (4, TriggerStatus::RateLimited),
        (5, TriggerStatus::Failed),
        (6, TriggerStatus::HoldNotAllowed),
        (7, TriggerStatus::Filtered),
    ] {
        mock.reply_status.store(code, Ordering::SeqCst);
        assert_eq!(c.trigger("v_toggle_qdrive_engagement", 0).await.status, want);
    }
    mock.rpc_unimplemented.store(true, Ordering::SeqCst);
    assert_eq!(
        c.trigger("v_toggle_qdrive_engagement", 0).await.status,
        TriggerStatus::Rpc(RpcFailure::Unimplemented)
    );
    assert!(c.list().await.is_err());
}

#[tokio::test]
async fn non_loopback_action_endpoint_is_refused() {
    let c = ActionClient::new("192.168.1.5:2942".into(), provider(), Arc::new(AtomicBool::new(true)));
    assert!(c.list().await.unwrap_err().contains("local"));
    let out = c.trigger("v_toggle_qdrive_engagement", 0).await;
    assert_eq!(out.status, TriggerStatus::Rpc(RpcFailure::Unavailable));
}

fn wait_version(w: &ActionWorker, min: u64) {
    let end = Instant::now() + Duration::from_secs(5);
    while w.results().version < min && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Drives the controller like the app does and forwards Fire to the worker.
fn step(a: &mut AutoDrop, w: &ActionWorker, i: &DropInput, fires: &mut u32) {
    if a.evaluate(i) == Decision::Fire {
        *fires += 1;
        let hold = crate::autodrop::effective_hold_ms(a.hold_ms, Some(true));
        w.request_trigger(&a.action.clone(), hold);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_read_only_default_never_triggers_even_past_threshold() {
    let (mock, ep) = start().await;
    let w = ActionWorker::start(ep, provider());
    assert!(!w.opted_in(), "worker starts not opted in");
    let mut a = AutoDrop::default();
    let t0 = Instant::now();
    let mut i = input(t0);
    i.opt_in = false;
    assert!(a.arm(&i).is_err());
    let mut fires = 0;
    for s in [10.0, 1.0, 0.4, 0.0, -1.0] {
        i.nav_seconds_to_closest = Some(s);
        step(&mut a, &w, &i, &mut fires);
    }
    assert!(!w.request_list());
    assert!(!w.request_trigger("v_toggle_qdrive_engagement", 0));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(fires, 0);
    assert_eq!(mock.trigger_calls.load(Ordering::SeqCst), 0);
    assert_eq!(mock.list_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_armed_fires_exactly_once_and_disarms() {
    let (mock, ep) = start().await;
    let w = ActionWorker::start(ep, provider());
    w.set_opt_in(true);
    assert!(w.request_list());
    wait_version(&w, 1);
    assert!(w.results().actions.unwrap().iter().any(|a| a.action_name == "v_toggle_qdrive_engagement" && a.holdable));
    let mut a = AutoDrop::default();
    let t0 = Instant::now();
    let mut i = input(t0);
    a.arm(&i).unwrap();
    let mut fires = 0;
    for s in [8.0, 3.0, 0.51, 0.49, 0.3, 0.1, -0.2] {
        i.nav_seconds_to_closest = Some(s);
        step(&mut a, &w, &i, &mut fires);
    }
    wait_version(&w, 2);
    assert_eq!(fires, 1);
    assert!(!a.armed());
    assert_eq!(a.last_reason(), Some(DisarmReason::Fired));
    assert_eq!(mock.trigger_calls.load(Ordering::SeqCst), 1);
    assert_eq!(mock.triggers.lock().unwrap()[0], ("v_toggle_qdrive_engagement".to_string(), Some(200)));
    assert_eq!(w.results().last_trigger.unwrap().status, TriggerStatus::Ok);
}

#[tokio::test(flavor = "multi_thread")]
async fn e2e_manual_mode_and_disarm_paths_do_not_fire() {
    let (mock, ep) = start().await;
    let w = ActionWorker::start(ep, provider());
    w.set_opt_in(true);
    let mut fires = 0;
    let t0 = Instant::now();

    // Manual mode fires once when remaining - rate*lead <= threshold.
    let mut a = AutoDrop::default();
    a.mode = DropMode::ManualDistance;
    a.manual_threshold_m = 1_000_000.0;
    let mut i = input(t0);
    a.arm(&i).unwrap();
    for (k, d) in [2_000_000.0, 1_200_000.0, 1_040_000.0, 900_000.0].iter().enumerate() {
        let t = t0 + Duration::from_millis(50 * k as u64);
        i.now = t;
        i.snapshot_at = Some(t);
        i.remaining_distance_m = Some(*d);
        step(&mut a, &w, &i, &mut fires);
    }
    assert_eq!(fires, 1);

    // Disarm paths: each armed, then condition, then past threshold -> no fire.
    for case in 0..4 {
        let mut a = AutoDrop::default();
        let mut i = input(t0);
        a.arm(&i).unwrap();
        match case {
            0 => i.qt_state = Some(QtState::Cooldown),
            1 => i.connected = false,
            2 => a.disarm(DisarmReason::UserDisarm),
            _ => i.opt_in = false,
        }
        step(&mut a, &w, &i, &mut fires);
        assert!(!a.armed());
        let mut j = input(t0);
        j.nav_seconds_to_closest = Some(0.0);
        step(&mut a, &w, &j, &mut fires);
    }
    wait_version(&w, 1);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(fires, 1);
    assert_eq!(mock.trigger_calls.load(Ordering::SeqCst), 1);
}
