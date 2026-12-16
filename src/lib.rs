//! Darter: fast parallel file copy.

pub mod closer;
pub mod copy;
pub mod disk;
pub mod engine;
pub mod meta;
pub mod paths;
pub mod report;
pub mod shell;
pub mod verify;
pub mod walk;

pub use engine::{run, Conflict, ConflictAsk, ConflictHook, Mode, Options, Summary};
