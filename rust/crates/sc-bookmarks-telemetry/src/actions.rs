//! Opt-in action path for QT Auto-Drop, using only the official
//! `sc.game.telemetry.v1` RPCs `ListTriggerableActions` and `TriggerGameAction`
//! over loopback (127.0.0.1).
//!
//! This is the ONLY place in the crate that can call an action RPC. Every call
//! first checks the opt-in flag; while it is false (the default, and always at
//! startup) no request is sent. No keystrokes, mouse input or hooks are used.

use crate::client::{check_local_endpoint, ClientError, CONNECT_TIMEOUT};
use crate::passphrase::{Passphrase, PassphraseProvider};
use crate::pb::game_telemetry_service_client::GameTelemetryServiceClient;
use crate::pb::{
    ListTriggerableActionsRequest, TriggerGameActionRequest, TriggerGameActionStatus,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use tonic::transport::{Channel, Endpoint};
use tonic::Code;

/// One action as reported by `ListTriggerableActions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionInfo {
    pub action_name: String,
    pub category: String,
    pub holdable: bool,
}

/// Result of a `TriggerGameAction` call, mapped for display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerOutcome {
    pub status: TriggerStatus,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerStatus {
    Ok,
    UnknownAction,
    MapInactive,
    RateLimited,
    Failed,
    HoldNotAllowed,
    Filtered,
    Unspecified,
    /// gRPC-level failure.
    Rpc(RpcFailure),
    /// Refused locally because opt-in is off. No request was sent.
    NotOptedIn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RpcFailure {
    Unauthenticated,
    Unavailable,
    Unimplemented,
    ResourceExhausted,
    Other,
}

impl TriggerOutcome {
    pub fn human(&self) -> String {
        let base = match self.status {
            TriggerStatus::Ok => "OK: the game accepted the action.",
            TriggerStatus::UnknownAction => "ACTION NOT FOUND: the game does not know this action name.",
            TriggerStatus::MapInactive => "MAP INACTIVE: the action's input map is not active (for example, not piloting).",
            TriggerStatus::RateLimited => "RATE LIMITED: triggered too recently, or a hold is still pending.",
            TriggerStatus::Failed => "FAILED: the game could not run the action. If Game Telemetry Actions is Off in Star Citizen settings, turn it to Yes.",
            TriggerStatus::HoldNotAllowed => "HOLD NOT ALLOWED: hold_ms was set for an action that is not holdable.",
            TriggerStatus::Filtered => "FILTERED: the game is blocking this action right now (cutscene, menu, incapacitated).",
            TriggerStatus::Unspecified => "UNSPECIFIED status returned by the game.",
            TriggerStatus::Rpc(RpcFailure::Unauthenticated) => "AUTH ERROR: telemetry passphrase rejected.",
            TriggerStatus::Rpc(RpcFailure::Unavailable) => "UNAVAILABLE: telemetry service not reachable, or no passphrase set in the game.",
            TriggerStatus::Rpc(RpcFailure::Unimplemented) => "UNIMPLEMENTED: this game build does not offer telemetry actions.",
            TriggerStatus::Rpc(RpcFailure::ResourceExhausted) => "RESOURCE EXHAUSTED: too many wrong passphrases; retry shortly.",
            TriggerStatus::Rpc(RpcFailure::Other) => "RPC ERROR.",
            TriggerStatus::NotOptedIn => "Not sent: Auto-Drop opt-in is off.",
        };
        if self.message.trim().is_empty() {
            base.to_owned()
        } else {
            format!("{base} ({})", self.message.trim())
        }
    }
}

pub fn map_status(code: i32, message: String) -> TriggerOutcome {
    let status = match TriggerGameActionStatus::try_from(code) {
        Ok(TriggerGameActionStatus::Ok) => TriggerStatus::Ok,
        Ok(TriggerGameActionStatus::UnknownAction) => TriggerStatus::UnknownAction,
        Ok(TriggerGameActionStatus::MapInactive) => TriggerStatus::MapInactive,
        Ok(TriggerGameActionStatus::RateLimited) => TriggerStatus::RateLimited,
        Ok(TriggerGameActionStatus::Failed) => TriggerStatus::Failed,
        Ok(TriggerGameActionStatus::HoldNotAllowed) => TriggerStatus::HoldNotAllowed,
        Ok(TriggerGameActionStatus::Filtered) => TriggerStatus::Filtered,
        _ => TriggerStatus::Unspecified,
    };
    TriggerOutcome { status, message }
}

fn rpc_outcome(code: Code, message: &str) -> TriggerOutcome {
    let f = match code {
        Code::Unauthenticated => RpcFailure::Unauthenticated,
        Code::Unavailable => RpcFailure::Unavailable,
        Code::Unimplemented => RpcFailure::Unimplemented,
        Code::ResourceExhausted => RpcFailure::ResourceExhausted,
        _ => RpcFailure::Other,
    };
    TriggerOutcome { status: TriggerStatus::Rpc(f), message: message.to_owned() }
}

fn with_auth<T>(msg: T, pass: &Passphrase) -> tonic::Request<T> {
    let mut req = tonic::Request::new(msg);
    if let Ok(mut v) = tonic::metadata::MetadataValue::try_from(format!("Bearer {}", pass.expose()).as_str()) {
        v.set_sensitive(true);
        req.metadata_mut().insert("authorization", v);
    }
    req
}

async fn connect(endpoint: &str) -> Result<GameTelemetryServiceClient<Channel>, ClientError> {
    check_local_endpoint(endpoint)?;
    let ep = Endpoint::from_shared(format!("http://{endpoint}"))
        .map_err(|e| ClientError::InvalidEndpoint(e.to_string()))?
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(std::time::Duration::from_secs(3))
        .tcp_nodelay(true);
    let channel = ep.connect().await.map_err(|e| ClientError::Connect(e.to_string()))?;
    Ok(GameTelemetryServiceClient::new(channel))
}

/// Loopback action client. Refuses every call unless `opt_in` is true.
pub struct ActionClient {
    endpoint: String,
    passphrase: Arc<dyn PassphraseProvider>,
    opt_in: Arc<AtomicBool>,
}

impl ActionClient {
    pub fn new(endpoint: String, passphrase: Arc<dyn PassphraseProvider>, opt_in: Arc<AtomicBool>) -> Self {
        Self { endpoint, passphrase, opt_in }
    }

    fn gate(&self) -> Result<Passphrase, String> {
        if !self.opt_in.load(Ordering::SeqCst) {
            return Err("not opted in".into());
        }
        match self.passphrase.load() {
            Ok(Some(p)) => Ok(p),
            Ok(None) => Err("no telemetry passphrase configured".into()),
            Err(e) => Err(e.to_string()),
        }
    }

    pub async fn list(&self) -> Result<Vec<ActionInfo>, String> {
        let pass = self.gate()?;
        let mut c = connect(&self.endpoint).await.map_err(|e| e.to_string())?;
        let resp = c
            .list_triggerable_actions(with_auth(ListTriggerableActionsRequest {}, &pass))
            .await
            .map_err(|s| format!("{:?}: {}", s.code(), s.message()))?;
        Ok(resp
            .into_inner()
            .actions
            .into_iter()
            .map(|a| ActionInfo { action_name: a.action_name, category: a.category, holdable: a.holdable })
            .collect())
    }

    /// Send exactly one TriggerGameAction. `hold_ms` must already be resolved
    /// with [`crate::autodrop::effective_hold_ms`].
    pub async fn trigger(&self, action_name: &str, hold_ms: u32) -> TriggerOutcome {
        let pass = match self.gate() {
            Ok(p) => p,
            Err(e) if e == "not opted in" => {
                return TriggerOutcome { status: TriggerStatus::NotOptedIn, message: String::new() }
            }
            Err(e) => return TriggerOutcome { status: TriggerStatus::Rpc(RpcFailure::Unauthenticated), message: e },
        };
        // Re-check right before sending.
        if !self.opt_in.load(Ordering::SeqCst) {
            return TriggerOutcome { status: TriggerStatus::NotOptedIn, message: String::new() };
        }
        let mut c = match connect(&self.endpoint).await {
            Ok(c) => c,
            Err(e) => return TriggerOutcome { status: TriggerStatus::Rpc(RpcFailure::Unavailable), message: e.to_string() },
        };
        let req = TriggerGameActionRequest {
            action_name: action_name.to_owned(),
            hold_ms: (hold_ms > 0).then_some(hold_ms.min(10_000)),
        };
        match c.trigger_game_action(with_auth(req, &pass)).await {
            Ok(r) => {
                let r = r.into_inner();
                map_status(r.status, r.message)
            }
            Err(s) => rpc_outcome(s.code(), s.message()),
        }
    }
}

enum Cmd {
    List,
    Trigger { action: String, hold_ms: u32 },
}

#[derive(Default)]
pub struct ActionResults {
    pub actions: Option<Vec<ActionInfo>>,
    pub list_error: Option<String>,
    pub last_trigger: Option<TriggerOutcome>,
    pub busy: bool,
    /// Number of results produced; lets the UI notice changes.
    pub version: u64,
}

/// Background thread with its own tokio runtime for action calls, so the UI never blocks.
pub struct ActionWorker {
    tx: mpsc::Sender<Cmd>,
    results: Arc<Mutex<ActionResults>>,
    opt_in: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl ActionWorker {
    pub fn start(endpoint: String, passphrase: Arc<dyn PassphraseProvider>) -> Self {
        let (tx, rx) = mpsc::channel::<Cmd>();
        let results = Arc::new(Mutex::new(ActionResults::default()));
        let opt_in = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let (r2, o2, s2) = (results.clone(), opt_in.clone(), stop.clone());
        std::thread::Builder::new()
            .name("sc-telemetry-actions".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
                    return;
                };
                let client = ActionClient::new(endpoint, passphrase, o2);
                while let Ok(cmd) = rx.recv() {
                    if s2.load(Ordering::SeqCst) {
                        break;
                    }
                    match cmd {
                        Cmd::List => {
                            let res = rt.block_on(client.list());
                            let mut g = r2.lock().unwrap_or_else(|e| e.into_inner());
                            match res {
                                Ok(list) => {
                                    g.actions = Some(list);
                                    g.list_error = None;
                                }
                                Err(e) => g.list_error = Some(e),
                            }
                            g.busy = false;
                            g.version += 1;
                        }
                        Cmd::Trigger { action, hold_ms } => {
                            let out = rt.block_on(client.trigger(&action, hold_ms));
                            let mut g = r2.lock().unwrap_or_else(|e| e.into_inner());
                            g.last_trigger = Some(out);
                            g.busy = false;
                            g.version += 1;
                        }
                    }
                }
            })
            .ok();
        Self { tx, results, opt_in, stop }
    }

    pub fn set_opt_in(&self, on: bool) {
        self.opt_in.store(on, Ordering::SeqCst);
    }
    pub fn opted_in(&self) -> bool {
        self.opt_in.load(Ordering::SeqCst)
    }
    /// Queue a ListTriggerableActions call. Ignored (returns false) unless opted in.
    pub fn request_list(&self) -> bool {
        if !self.opted_in() {
            return false;
        }
        self.results.lock().unwrap_or_else(|e| e.into_inner()).busy = true;
        self.tx.send(Cmd::List).is_ok()
    }
    /// Queue exactly one TriggerGameAction. Ignored (returns false) unless opted in.
    pub fn request_trigger(&self, action: &str, hold_ms: u32) -> bool {
        if !self.opted_in() {
            return false;
        }
        self.results.lock().unwrap_or_else(|e| e.into_inner()).busy = true;
        self.tx
            .send(Cmd::Trigger { action: action.to_owned(), hold_ms })
            .is_ok()
    }
    pub fn results(&self) -> ActionResults {
        let g = self.results.lock().unwrap_or_else(|e| e.into_inner());
        ActionResults {
            actions: g.actions.clone(),
            list_error: g.list_error.clone(),
            last_trigger: g.last_trigger.clone(),
            busy: g.busy,
            version: g.version,
        }
    }
}

impl Drop for ActionWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.opt_in.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_mapping_is_human_readable() {
        assert_eq!(map_status(1, "".into()).status, TriggerStatus::Ok);
        assert_eq!(map_status(2, "".into()).status, TriggerStatus::UnknownAction);
        assert_eq!(map_status(3, "".into()).status, TriggerStatus::MapInactive);
        assert_eq!(map_status(4, "".into()).status, TriggerStatus::RateLimited);
        assert!(map_status(5, "".into()).human().contains("Game Telemetry Actions"));
        assert_eq!(map_status(6, "".into()).status, TriggerStatus::HoldNotAllowed);
        assert!(map_status(7, "".into()).human().starts_with("FILTERED"));
        assert_eq!(map_status(99, "".into()).status, TriggerStatus::Unspecified);
    }
}
