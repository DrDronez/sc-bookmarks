fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Schemas copied verbatim from the Star Citizen SDK (sc.game.telemetry.v1).
    // Server code is generated only so the test suite can run a local mock game.
    let protos = [
        "proto/sc/game/telemetry/v1/api.proto",
        "proto/sc/game/telemetry/v1/types.proto",
    ];
    for p in protos {
        println!("cargo:rerun-if-changed={p}");
    }
    // GitHub Actions windows-latest and typical Windows build machines do not
    // ship protoc. Use the vendored binary so locked CI builds succeed.
    let protoc = protoc_bin_vendored::protoc_bin_path()
        .map_err(|e| format!("vendored protoc is unavailable: {e}"))?;
    // SAFETY: build scripts are single-threaded at this point; tonic-build reads
    // PROTOC immediately afterwards.
    unsafe {
        std::env::set_var("PROTOC", protoc);
    }
    tonic_build::configure()
        .build_client(true)
        .build_server(true)
        .compile_protos(&protos[..1], &["proto"])?;
    Ok(())
}
