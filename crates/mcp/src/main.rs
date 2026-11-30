//! Screenforge's MCP server: `claude mcp add screenforge -- screenforge-mcp`.
//!
//! It talks over stdin and stdout. A project that is open in the app is edited there; otherwise it
//! works on the project's file, so the app does not have to be running. Standard output carries the protocol and nothing else may be printed there.

mod activity;
mod captioning;
mod describe;
mod exports;
mod server;

use rmcp::{ServiceExt, transport::stdio};
use screenforge_core::{Library, paths};

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let library = Library::open(paths::data_dir());
    let service = server::Screenforge::new(library).serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}
