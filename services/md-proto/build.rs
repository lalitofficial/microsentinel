use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // proto/ lives at the repo root, two levels up from services/md-proto.
    let proto_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../proto")
        .canonicalize()?;

    let market = proto_root.join("market_data.proto");
    let surveillance = proto_root.join("surveillance.proto");

    println!("cargo:rerun-if-changed={}", market.display());
    println!("cargo:rerun-if-changed={}", surveillance.display());

    tonic_build::configure()
        .build_server(true)
        .build_client(true)
        .compile_protos(&[market, surveillance], &[proto_root])?;
    Ok(())
}
