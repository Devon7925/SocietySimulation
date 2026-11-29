//! Tests of the generator.
use super::*;

#[test]
fn one_world() {
    let c = generate(1, GenOptions::default());
    assert_eq!(validate(&c), Vec::<String>::new());
}
