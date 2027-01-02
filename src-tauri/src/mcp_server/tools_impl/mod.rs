//! Real implementations for MCP tools.
//!
//! Each function takes `Arc<McpContext>` and returns the tool's result struct from the
//! `mcp-results` crate, whose `Display` is the markdown an agent reads and whose `Serialize`
//! is the `structuredContent`. They call the same `*_internal` functions used by Tauri commands.
//!
//! Add the result type to `crates/mcp-results`. Register the route and its help entry
//! in the matching area under `tools/`. Follow the checklist at `tool_catalog()` in
//! `tools/mod.rs`, including the game-state-changed event for writes.

pub mod club;
pub mod contracts;
pub mod game;
pub mod help;
pub mod helpers;
pub mod inbox;
pub mod info;
pub mod live_match;
pub mod scouting;
pub mod season;
pub mod squad;
#[cfg(test)]
pub(crate) mod testkit;
pub mod time;
pub mod training;
pub mod transfers;
