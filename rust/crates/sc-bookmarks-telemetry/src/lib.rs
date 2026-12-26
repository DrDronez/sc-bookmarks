//! Optional, read-only Star Citizen Alpha 5.0 Telemetry sidecar for sc-bookmarks.
//!
//! DATA ONLY. This crate subscribes to `GameTelemetryService.TelemetryStream` and
//! never calls `TriggerGameAction` or `ListTriggerableActions`. The generated
//! client type is kept private to [`client`], which exposes only the stream.
//!
//! Layers:
//! - [`client`]: read-only gRPC client with passphrase metadata.
//! - [`passphrase`]: secret wrapper and providers (session memory, OS credential store, env).
//! - [`normalize`]: shard / star system / QT normalization and float sentinel guards.
//! - [`snapshot`]: [`snapshot::TelemetrySnapshot`] built from each streamed frame.
//! - [`fusion`]: per-field arbitration between telemetry and the existing OCR values.
//! - [`worker`]: background thread + tokio runtime, reconnect with backoff, watch channel.
//! - [`adapter`]: hook points for sc-bookmarks' egui/eframe loop.

pub mod actions;
pub mod adapter;
pub mod autodrop;
pub mod client;
pub mod fusion;
pub mod normalize;
pub mod passphrase;
pub mod snapshot;
pub mod wincred;
pub mod worker;

#[cfg(test)]
mod action_e2e_tests;
#[cfg(test)]
mod mock_e2e_tests;

/// Generated protobuf types. The generated client/server stubs stay crate-private;
/// only [`client::ReadOnlyTelemetryClient`] is public, and it can only stream.
pub(crate) mod pb {
    #![allow(clippy::all)]
    tonic::include_proto!("sc.game.telemetry.v1");
}

/// Default local telemetry endpoint (telemetry-service.md: `grpc.client.server.port` = 2942).
pub const DEFAULT_ENDPOINT: &str = "127.0.0.1:2942";
