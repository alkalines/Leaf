//! Composition root for the HTTP panel: wires config, services, adapters and axum.
//!
//! `leaf-api openapi` prints the `OpenAPI` document on stdout, which is what
//! `just gen-api` feeds to the frontend generator. The document is empty until
//! the resource crates register their routes.

use anyhow::{Context, bail};
use utoipa::openapi::OpenApi;

fn main() -> anyhow::Result<()> {
    match std::env::args().nth(1).as_deref() {
        Some("openapi") => print_openapi(),
        Some(other) => bail!("unknown command `{other}`; expected `openapi`"),
        None => bail!("missing command; expected `openapi`"),
    }
}

fn print_openapi() -> anyhow::Result<()> {
    let document = OpenApi::new(
        utoipa::openapi::Info::new("Leaf", "0.1.0"),
        utoipa::openapi::Paths::new(),
    );
    println!(
        "{}",
        document
            .to_pretty_json()
            .context("serializing the OpenAPI document")?
    );
    Ok(())
}
