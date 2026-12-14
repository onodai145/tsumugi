//! プラグイン(Issue #559、実験的)。設計は `docs/superpowers/specs/2026-12-14-issue-559-plugins-design.md`。
// まだ使っていないコードがある間の抑止。コマンドをつないだら外す。
#![allow(dead_code)]

pub mod approval;
pub mod dto;
pub mod endpoints;
pub mod engine;
pub mod host;
pub mod install;
pub mod manifest;
pub mod output;
pub mod runtime;
pub mod settings;
pub mod store;

#[cfg(test)]
pub mod testutil;
