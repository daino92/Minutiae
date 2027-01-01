//! Recording, transcription and summarization of meetings.
//!
//! This crate holds all behaviour of Minutiae and knows nothing about any
//! user interface.

pub mod audio;
pub mod config;
pub mod error;
pub mod llm;
pub mod meeting;
pub mod minutes;
pub mod recorder;
pub mod store;
pub mod summarize;
pub mod transcribe;
pub mod video;

pub use error::{Error, Result};
