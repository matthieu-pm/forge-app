//! Local Codex runtime: discovery, supervision, the app-server protocol, the
//! ChatGPT plan connection and the broker behind [`crate::bridge::LocalRuntimes`].
//! Ported from `apps/forge/electron/main/model-broker`.

pub mod app_server;
pub mod broker;
pub mod chatgpt;
pub mod discovery;
pub mod normalizer;
pub mod process;
#[cfg(test)]
pub(crate) mod tests;
