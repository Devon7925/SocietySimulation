//! Checking a draft.
use super::*;
use crate::expr::{self, EmptyScope};

/// The value of an expression that uses no variables, if it is one.
pub(crate) fn constant(src: &str) -> Option<f32> {
    if src.trim().is_empty() || expr::check(src, &[], &[]).is_err() { return None; }
    let v = expr::eval_num(src, &EmptyScope, f32::NAN);
    v.is_finite().then_some(v)
}

pub fn validate(_w: &World, _s: &Statute) -> Vec<String> { Vec::new() }
