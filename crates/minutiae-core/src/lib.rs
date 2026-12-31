//! Recording, transcription and summarization of meetings.
//!
//! This crate holds all behaviour of Minutiae and knows nothing about any
//! user interface.

pub mod audio;
pub mod error;
pub mod meeting;
pub mod recorder;
pub mod store;
pub mod transcribe;

pub use error::{Error, Result};
