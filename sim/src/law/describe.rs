//! Statutes back into plain English.
use super::*;

pub fn describe(_w: &World, s: &Statute) -> Vec<String> { s.clauses.iter().map(|c| format!("A {} clause.", c.kind().replace('_', " "))).collect() }
