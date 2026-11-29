//! The world's tongue: sound tables drawn from the seed, and every name made
//! from them. Related things share a root (a meal ground from a root carries
//! the root's name with the tongue's ending for ground things), so a player
//! who has learned a few words can guess at the rest.
use crate::codex::Tongue;
use crate::rng::Rng;
use std::collections::BTreeSet;

const CONS: [&str; 26] = [
    "t", "k", "n", "m", "l", "r", "s", "d", "v", "h", "p", "b", "g", "sh", "th", "z", "f", "w", "y", "kh", "ts", "ch", "j", "q", "x", "zh",
];
const VOWELS: [&str; 5] = ["a", "e", "i", "o", "u"];
const LONG_VOWELS: [&str; 12] = ["ae", "ai", "au", "ei", "ou", "oo", "ee", "ia", "oa", "ie", "ua", "eo"];
const CODAS: [&str; 24] = [
    "n", "r", "l", "s", "m", "th", "k", "sh", "t", "d", "ng", "sk", "lt", "rn", "nd", "x", "ss", "rr", "ll", "st", "mb", "rk", "v", "z",
];
/// Words a generated tongue must not land on by chance: the names of things in our own world, and a few worse.
const BLOCKED: [&str; 78] = [
    "wheat", "iron", "beer", "ale", "wine", "corn", "rice", "salt", "gold", "coal", "wood", "tin", "lead", "milk", "meat", "fish", "bread", "tea", "rum",
    "gin", "silk", "wool", "oak", "pine", "ash", "rye", "oat", "bean", "pea", "ham", "egg", "hen", "cow", "pig", "man", "war", "sin", "god", "sex", "ass",
    "tit", "dam", "hell", "shit", "piss", "dick", "cock", "cunt", "fuck", "slut", "arse", "anus", "nazi", "rape", "kill", "dead", "bank", "inn", "town",
    "king", "tax", "law", "the", "and", "not", "sun", "moon", "tree", "rock", "sand", "clay", "reed", "hemp", "flax", "ore", "stone", "water", "fire",
];

fn is_vowel(c: char) -> bool {
    matches!(c, 'a' | 'e' | 'i' | 'o' | 'u')
}

/// How a name is compared: as `Codex::*_named` does it (lower case, a last `s` dropped).
fn key(s: &str) -> String {
    let t = s.trim().to_lowercase().replace(['_', '-'], " ");
    t.strip_suffix('s').map(|x| x.to_string()).unwrap_or(t)
}

/// "a" or "an" before a word.
pub(crate) fn article(word: &str) -> &'static str {
    match word.chars().next() {
        Some(c) if is_vowel(c.to_ascii_lowercase()) => "an",
        _ => "a",
    }
}
/// "x", "x and y", "x, y and z".
pub(crate) fn join_and(items: &[String]) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        n => format!("{} and {}", items[..n - 1].join(", "), items[n - 1]),
    }
}
pub(crate) fn cap(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

pub(crate) struct Namer {
    pub tongue: Tongue,
    used: BTreeSet<String>,
    /// How often a syllable is left open, how often a word begins on a vowel, how often it runs long.
    open: f32,
    bare: f32,
    long: f32,
    /// Endings this tongue puts on a root to make a word for a kind of thing (see `ending`).
    endings: Vec<String>,
}

/// Slots in `Namer::endings` that are not kinds of good.
pub(crate) const END_CRAFT: usize = 100;
pub(crate) const END_WORKS: usize = 101;
pub(crate) const END_HALL: usize = 102;
pub(crate) const END_GROUND: usize = 103;
pub(crate) const END_LORE: usize = 104;
pub(crate) const END_DAY: usize = 105;
pub(crate) const END_SEASON: usize = 106;
pub(crate) const END_FINE: usize = 107;
pub(crate) const END_HOUSE: usize = 108;
pub(crate) const END_WARD: usize = 109;
const N_ENDINGS: usize = 110;

impl Namer {
    pub fn new(rng: &mut Rng) -> Namer {
        // Consonants: mostly from the common end of the list, a few from the rare end, so tongues differ in colour.
        let n_cons = rng.int(7, 13) as usize;
        let mut cons: Vec<&str> = Vec::new();
        while cons.len() < n_cons {
            let c = if rng.chance(0.6) { CONS[rng.index(10)] } else { CONS[rng.index(CONS.len())] };
            if !cons.contains(&c) {
                cons.push(c);
            }
        }
        let mut onsets: Vec<String> = cons.iter().map(|s| s.to_string()).collect();
        let glides: Vec<&str> = ["r", "l", "w", "y"].into_iter().filter(|_| rng.chance(0.5)).collect();
        if !glides.is_empty() {
            for _ in 0..rng.int(0, 5) {
                let c = cons[rng.index(cons.len())];
                let g = glides[rng.index(glides.len())];
                if c.len() == 1 && !matches!(c, "r" | "l" | "w" | "y" | "h" | "n" | "m") && c != g {
                    let cl = format!("{c}{g}");
                    if !onsets.contains(&cl) {
                        onsets.push(cl);
                    }
                }
            }
        }
        let mut vowels: Vec<String> = Vec::new();
        let n_v = rng.int(3, 5) as usize;
        while vowels.len() < n_v {
            let v = VOWELS[rng.index(5)].to_string();
            if !vowels.contains(&v) {
                vowels.push(v);
            }
        }
        for _ in 0..rng.int(0, 3) {
            let v = LONG_VOWELS[rng.index(LONG_VOWELS.len())].to_string();
            if !vowels.contains(&v) {
                vowels.push(v);
            }
        }
        let n_codas = rng.int(3, 8) as usize;
        let mut codas: Vec<String> = Vec::new();
        while codas.len() < n_codas {
            let c = if rng.chance(0.6) { CODAS[rng.index(9)] } else { CODAS[rng.index(CODAS.len())] }.to_string();
            if !codas.contains(&c) {
                codas.push(c);
            }
        }
        let mut nm = Namer {
            tongue: Tongue { onsets, vowels, codas, ..Tongue::default() },
            used: BTreeSet::new(),
            open: rng.range(0.15, 0.85),
            bare: rng.range(0.0, 0.3),
            long: rng.range(0.05, 0.5),
            endings: Vec::new(),
        };
        // Endings: one per kind of thing, all different, some closed and some open.
        let mut seen: Vec<String> = Vec::new();
        while seen.len() < N_ENDINGS + 24 {
            let closed = rng.chance(1.0 - nm.open * 0.7);
            let mut e = nm.make_ending(rng, closed);
            // A small tongue runs out of short endings: a taken one grows a syllable in front until it is new.
            let mut grown = 0;
            while seen.contains(&e) && grown < 6 {
                e = format!("{}{}{}", nm.pick(rng, 1), nm.pick(rng, 0), e);
                grown += 1;
            }
            if !seen.contains(&e) {
                seen.push(e);
            }
        }
        let tail = seen.split_off(N_ENDINGS);
        nm.endings = seen;
        nm.tongue.given_a = tail[0..5].to_vec();
        nm.tongue.given_b = tail[5..10].to_vec();
        nm.tongue.family = tail[10..15].to_vec();
        nm.tongue.place = tail[15..20].to_vec();
        nm.tongue.role = tail[20..22].to_vec();
        nm
    }

    /// One of the tongue's sounds, the earlier in its table the likelier: 0 onsets, 1 vowels, 2 codas.
    fn pick(&self, rng: &mut Rng, table: u8) -> String {
        let t = match table {
            0 => &self.tongue.onsets,
            1 => &self.tongue.vowels,
            _ => &self.tongue.codas,
        };
        let u = rng.f32();
        t[((u * u) * t.len() as f32) as usize % t.len()].clone()
    }

    fn make_ending(&self, rng: &mut Rng, closed: bool) -> String {
        if closed {
            format!("{}{}", self.pick(rng, 1), self.pick(rng, 2))
        } else if rng.chance(0.4) {
            self.pick(rng, 1)
        } else {
            format!("{}{}{}", self.pick(rng, 1), self.pick(rng, 0), self.pick(rng, 1))
        }
    }

    /// A word of so many syllables, not checked against anything.
    fn word(&self, rng: &mut Rng, syllables: usize) -> String {
        let mut w = String::new();
        for i in 0..syllables {
            let first = i == 0;
            let last = i + 1 == syllables;
            let mut onset = if first && rng.chance(self.bare) { String::new() } else { self.pick(rng, 0) };
            // No pile-up of consonants where two syllables meet.
            if let Some(prev) = w.chars().last() {
                if !is_vowel(prev) && onset.len() > 1 {
                    onset.truncate(1);
                }
                if onset.starts_with(prev) && !is_vowel(prev) {
                    onset.clear();
                }
                if onset.is_empty() && is_vowel(prev) {
                    onset = self.tongue.onsets[0].clone();
                }
            }
            w.push_str(&onset);
            w.push_str(&self.pick(rng, 1));
            let p = if last { 1.0 - self.open } else { (1.0 - self.open) * 0.3 };
            if rng.chance(p) {
                w.push_str(&self.pick(rng, 2));
            }
        }
        w
    }

    fn free(&self, w: &str) -> bool {
        let k = key(w);
        w.len() >= 3 && w.len() <= 11 && !self.used.contains(&k) && !BLOCKED.contains(&w) && !BLOCKED.contains(&k.as_str())
    }

    /// Take a name for good: nothing else in this world will be called the same.
    pub fn claim(&mut self, rng: &mut Rng, want: &str) -> String {
        let mut w = want.to_string();
        let mut tries = 0;
        while !self.free(&w) {
            tries += 1;
            w = if tries < 4 && want.len() < 9 { format!("{}{}", want, self.pick(rng, 1)) } else { self.word(rng, 2 + (tries > 12) as usize) };
        }
        self.used.insert(key(&w));
        w
    }

    /// A new root word.
    pub fn fresh(&mut self, rng: &mut Rng) -> String {
        loop {
            let u = rng.f32();
            let n = if u < 0.18 * (1.0 - self.long) { 1 } else if u < 1.0 - self.long * 0.45 { 2 } else { 3 };
            let w = self.word(rng, n);
            if self.free(&w) && w.len() <= 9 {
                self.used.insert(key(&w));
                return w;
            }
        }
    }

    /// The tongue's ending for a kind of thing.
    pub fn ending(&self, slot: usize) -> &str {
        &self.endings[slot % self.endings.len()]
    }

    /// A word built on another: its root with this ending (a final vowel gives way to a vowel).
    pub fn derive(&mut self, rng: &mut Rng, root: &str, slot: usize) -> String {
        let end = self.ending(slot).to_string();
        let mut stem = root.to_string();
        if end.chars().next().map(is_vowel).unwrap_or(false) {
            while stem.len() > 2 && stem.chars().last().map(is_vowel).unwrap_or(false) {
                stem.pop();
            }
        }
        if stem.len() > 7 {
            // Long roots are clipped at a consonant so words do not grow without end.
            let mut cut = 6;
            while cut > 3 && stem.as_bytes().get(cut - 1).map(|b| is_vowel(*b as char)).unwrap_or(false) {
                cut -= 1;
            }
            stem.truncate(cut);
        }
        let w = format!("{stem}{end}");
        if self.free(&w) {
            self.used.insert(key(&w));
            w
        } else {
            self.fresh(rng)
        }
    }

    /// Two roots run together with a hyphen ("vosk-talar"): for things named after two others.
    pub fn compound(&mut self, rng: &mut Rng, a: &str, b: &str) -> String {
        let w = format!("{a}-{b}");
        let k = key(&w);
        if w.len() <= 16 && !self.used.contains(&k) {
            self.used.insert(k);
            w
        } else {
            self.fresh(rng)
        }
    }
}
