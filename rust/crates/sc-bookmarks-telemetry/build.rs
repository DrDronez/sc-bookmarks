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
    tonic_build::configure()
        .build_client(true)
        .build_server(true)
        .compile_protos(&protos[..1], &["proto"])?;
    Ok(())
}
