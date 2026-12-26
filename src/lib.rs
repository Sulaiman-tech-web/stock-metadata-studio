//! Platform-independent core of Stock Metadata Studio.
//!
//! Everything here compiles both for the desktop app (`src/main.rs`, a local axum server) and
//! for WebAssembly (`webapp/wasm`, the browser version). Nothing in this crate touches the file
//! system or spawns processes on the hot path; desktop-only pieces (folder scanning, Ghostscript,
//! FFmpeg, the window shell) live in the binary.

pub mod ai;
pub mod batch;
pub mod config;
pub mod embed;
pub mod export;
pub mod imaging;
pub mod local_engine;
pub mod models;
pub mod platforms;
pub mod providers;
pub mod quality;
pub mod storage;
pub mod thumbnail;
