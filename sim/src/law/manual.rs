//! The drafter's manual.
use super::*;

/// One worked example in the manual.
pub struct Example {
    pub kind: &'static str,
    pub what: String,
    pub json: String,
}

pub fn manual_examples(_w: &World) -> Vec<Example> { Vec::new() }

pub fn manual(w: &World) -> String { w.codex.goods.iter().map(|g| g.name.clone()).collect::<Vec<_>>().join(", ") }
