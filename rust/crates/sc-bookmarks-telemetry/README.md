# sc-bookmarks-telemetry (prototype)

Optional, read-only Star Citizen Alpha 5.0 Telemetry sidecar for sc-bookmarks.
Data only: subscribes to `GameTelemetryService.TelemetryStream`; never calls action RPCs.

    cargo build
    cargo test

Build uses a vendored `protoc` binary, so a system protobuf compiler is not
required. See the architecture spec in
`team-notes/personal/star-citizen/sc-bookmarks-telemetry-sidecar-spec.md`.
