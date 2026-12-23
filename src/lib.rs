//! Scan a repository and describe it for coding agents.
//!
//! The pipeline is `scan` (files to facts), `render` (facts to Markdown) and
//! `output` (Markdown to disk without losing hand-written text).

pub mod output;
pub mod render;
pub mod scan;
