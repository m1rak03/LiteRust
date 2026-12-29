//! Exercise the controller state machine on Linux; its COM owner runs in the Windows binary tests.
#![cfg(not(windows))]

#[allow(dead_code)]
#[path = "../src/history_runtime.rs"]
mod history_runtime;
