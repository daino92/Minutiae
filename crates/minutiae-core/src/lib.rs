//! Recording, transcription and summarization of meetings.
//!
//! This crate holds all behaviour of Minutiae and knows nothing about any
//! user interface.

pub mod error;
pub mod meeting;
pub mod store;

pub use error::{Error, Result};
