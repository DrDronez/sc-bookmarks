//! Read-only gRPC client for `sc.game.telemetry.v1.GameTelemetryService`.
//!
//! Only `TelemetryStream` is reachable through this type. The action RPCs
//! (`TriggerGameAction`, `ListTriggerableActions`) exist in the generated code but
//! are not exposed, so the sidecar cannot send input to the game.

use crate::passphrase::Passphrase;
use crate::pb::game_telemetry_service_client::GameTelemetryServiceClient;
use crate::pb::{TelemetryStreamRequest, TelemetryStreamResponse};
use std::fmt;
use std::time::Duration;
use tonic::transport::{Channel, Endpoint};
use tonic::{Code, Streaming};

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientError {
    /// Endpoint is not a loopback address; refused to keep telemetry local.
    NotLocal(String),
    InvalidEndpoint(String),
    Connect(String),
    Unauthenticated,
    ResourceExhausted,
    Unavailable(String),
    Rpc(String),
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotLocal(e) => write!(f, "telemetry endpoint must be local (127.0.0.1/localhost): {e}"),
            Self::InvalidEndpoint(e) => write!(f, "invalid telemetry endpoint: {e}"),
            Self::Connect(e) => write!(f, "cannot connect to telemetry service: {e}"),
            Self::Unauthenticated => write!(f, "telemetry passphrase missing or rejected"),
            Self::ResourceExhausted => write!(f, "telemetry service temporarily refusing calls after wrong passphrases"),
            Self::Unavailable(e) => write!(f, "telemetry service unavailable: {e}"),
            Self::Rpc(e) => write!(f, "telemetry RPC error: {e}"),
        }
    }
}
impl std::error::Error for ClientError {}

impl From<tonic::Status> for ClientError {
    fn from(s: tonic::Status) -> Self {
        match s.code() {
            Code::Unauthenticated => Self::Unauthenticated,
            Code::ResourceExhausted => Self::ResourceExhausted,
            Code::Unavailable => Self::Unavailable(s.message().to_owned()),
            _ => Self::Rpc(format!("{:?}: {}", s.code(), s.message())),
        }
    }
}

/// Accept only `host:port` where host is 127.0.0.1, localhost or [::1].
pub fn check_local_endpoint(endpoint: &str) -> Result<(), ClientError> {
    let e = endpoint.trim();
    let host = if let Some(rest) = e.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        e.rsplit_once(':').map(|(h, _)| h).unwrap_or(e)
    };
    let host_l = host.to_ascii_lowercase();
    let loopback = host_l == "localhost"
        || host_l == "::1"
        || host_l
            .parse::<std::net::Ipv4Addr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false);
    if loopback && e.rsplit_once(':').is_some() {
        Ok(())
    } else {
        Err(ClientError::NotLocal(e.to_owned()))
    }
}

pub struct ReadOnlyTelemetryClient {
    inner: GameTelemetryServiceClient<Channel>,
    passphrase: Passphrase,
}

impl fmt::Debug for ReadOnlyTelemetryClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ReadOnlyTelemetryClient { passphrase: [redacted] }")
    }
}

impl ReadOnlyTelemetryClient {
    pub async fn connect(endpoint: &str, passphrase: Passphrase) -> Result<Self, ClientError> {
        check_local_endpoint(endpoint)?;
        let ep = Endpoint::from_shared(format!("http://{endpoint}"))
            .map_err(|e| ClientError::InvalidEndpoint(e.to_string()))?
            .connect_timeout(CONNECT_TIMEOUT)
            .tcp_nodelay(true);
        let channel = ep.connect().await.map_err(|e| ClientError::Connect(e.to_string()))?;
        Ok(Self { inner: GameTelemetryServiceClient::new(channel), passphrase })
    }

    /// Open `TelemetryStream`. Sends `authorization: Bearer <passphrase>` metadata.
    pub async fn stream(&mut self) -> Result<Streaming<TelemetryStreamResponse>, ClientError> {
        let mut req = tonic::Request::new(TelemetryStreamRequest {});
        let value = format!("Bearer {}", self.passphrase.expose());
        let mut meta = tonic::metadata::MetadataValue::try_from(value.as_str())
            .map_err(|_| ClientError::Unauthenticated)?;
        meta.set_sensitive(true);
        req.metadata_mut().insert("authorization", meta);
        let resp = self.inner.telemetry_stream(req).await?;
        Ok(resp.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_loopback_endpoints_allowed() {
        for ok in ["127.0.0.1:2942", "localhost:2942", "[::1]:2942", "127.0.0.5:1234"] {
            assert!(check_local_endpoint(ok).is_ok(), "{ok}");
        }
        for bad in ["192.168.1.10:2942", "10.0.0.2:2942", "example.com:2942", "0.0.0.0:2942", "127.0.0.1"] {
            assert!(matches!(check_local_endpoint(bad), Err(ClientError::NotLocal(_))), "{bad}");
        }
    }
}
