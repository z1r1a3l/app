//! Provider-neutral prompt programs, lorebooks, matching, and typed bindings.
//!
//! This crate is deliberately pure: the renderer and matcher accept complete
//! snapshots, and repository traits describe synchronous lifecycle operations
//! without exposing a database, settings store, or transaction handle.

#![deny(unsafe_op_in_unsafe_fn)]

mod bindings;
pub mod fork_aether;
pub mod fork_helper;
pub mod fork_lorebook;
pub mod fork_macros;
pub mod fork_regex;
mod lorebook;
mod lorebook_pattern;
mod prompt;
mod prompt_placeholders;
mod token_count;

pub use bindings::*;
pub use lorebook::*;
pub use prompt::*;
pub use prompt_placeholders::{
    PromptPlaceholders, missing_required_placeholders, prompt_placeholders,
};
pub use token_count::{TokenizerUnavailable, count_tokens_batch};
