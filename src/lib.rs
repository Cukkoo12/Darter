//! Darter: fast parallel file copy.

pub mod acl;
pub mod awake;
pub mod bigcopy;
pub mod closer;
pub mod copy;
pub mod disk;
pub mod engine;
pub mod meta;
pub mod mirror;
pub mod paths;
pub mod phone;
pub mod queue;
pub mod report;
pub mod resume;
pub mod shell;
pub mod shutdown;
pub mod space;
pub mod verify;
pub mod walk;

pub use engine::{
    run, Conflict, ConflictAsk, ConflictHook, ErrorAsk, ErrorHook, LargeEngine, Links, Mode, OnError, Options,
    Summary,
};
