//! Names of the town, its districts and its gates, in the tongue of the place.
use crate::types::World;

fn pick(w: &mut World, list: fn(&crate::codex::Tongue) -> &Vec<String>, fallback: &[&str]) -> String {
    let n = list(&w.codex.culture.tongue).len();
    if n > 0 { let i = w.rng.index(n); list(&w.codex.culture.tongue)[i].clone() } else { fallback[w.rng.index(fallback.len())].to_string() }
}

fn cap(s: &str) -> String { let mut c = s.chars(); match c.next() { Some(f) => f.to_uppercase().collect::<String>() + c.as_str(), None => String::new() } }

/// A place-name: a syllable or two and the tongue's ending for places.
pub fn place(w: &mut World) -> String {
    let mut s = String::new();
    let syllables = w.rng.int(1, 2);
    for k in 0..syllables {
        s += &pick(w, |t| &t.onsets, &["b", "d", "k", "l", "m", "n", "r", "t"]);
        s += &pick(w, |t| &t.vowels, &["a", "e", "i", "o", "u"]);
        if k + 1 == syllables && w.rng.chance(0.4) { s += &pick(w, |t| &t.codas, &["n", "r", "l", "s"]); }
    }
    s += &pick(w, |t| &t.place, &["ham", "by", "stead"]);
    cap(&s)
}

/// A place-name not yet used (compared without case), recorded as used.
pub fn unique(w: &mut World, used: &mut Vec<String>, suffix: &str) -> String {
    for _ in 0..40 {
        let n = format!("{}{suffix}", place(w));
        let key = n.to_lowercase();
        if !used.contains(&key) && w.codex.good_named(&n).is_none() && w.codex.building_named(&n).is_none() { used.push(key); return n; }
    }
    let n = format!("{} {}", place(w), used.len() + 1);
    used.push(n.to_lowercase());
    n
}

/// A gate: named for where its road goes.
pub fn gate_name(w: &mut World, _i: usize) -> String { format!("the {} Gate", place(w)) }
