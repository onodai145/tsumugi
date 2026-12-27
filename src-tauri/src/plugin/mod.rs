//! プラグイン(Issue #559、実験的)。設計は `docs/superpowers/specs/2026-12-14-issue-559-plugins-design.md`。

pub mod approval;
pub mod dto;
pub mod endpoints;
pub mod engine;
pub mod host;
pub mod install;
pub mod manifest;
pub mod output;
pub mod runtime;
pub mod sandbox;
pub mod settings;
pub mod store;

#[cfg(test)]
mod sample_tests;
#[cfg(test)]
pub mod testutil;
