//! Generates the tonic client and server stubs for `proto/agent/v1`.

use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let descriptor_path = PathBuf::from(std::env::var("OUT_DIR")?).join("agent_descriptor.bin");

    tonic_prost_build::configure()
        .file_descriptor_set_path(descriptor_path)
        // Ordered maps make prost encoding deterministic, so the payload
        // digest the node deduplicates against is stable across retries.
        .btree_map(".")
        .compile_protos(&["proto/agent/v1/agent.proto"], &["proto"])?;

    println!("cargo:rerun-if-changed=proto/agent/v1/agent.proto");

    Ok(())
}
