//! Deterministic random numbers. All randomness in the simulation flows
//! through `World::rng` so that a world can be replayed from its seed and so
//! that a fork of the world diverges only because of the change being tested.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rng {
    s: u64,
    /// What the stream is for and whose it is (for the pairing trace only; not part of the numbers drawn).
    #[serde(skip)]
    tag: (u64, u64),
}

/// The name of a purpose a draw is for, as a key (FNV-1a of the name), so that a call site reads `key("court.doubt")`.
pub const fn key(name: &str) -> u64 {
    let b = name.as_bytes();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut i = 0;
    while i < b.len() { h = (h ^ b[i] as u64).wrapping_mul(0x0000_0100_0000_01b3); i += 1; }
    h
}

/// Whose a draw is: a person, a house, a building, a firm, or a pair of them (the first is the owner the pairing
/// trace charges it to). Ids carry their kind in the high bits, so person 3 and house 3 draw apart.
pub trait Who { fn who(&self) -> u64; fn owner(&self) -> u64 { self.who() } }
impl Who for u64 { fn who(&self) -> u64 { *self } }
impl Who for u32 { fn who(&self) -> u64 { *self as u64 } }
impl Who for u16 { fn who(&self) -> u64 { *self as u64 } }
impl Who for usize { fn who(&self) -> u64 { *self as u64 } }
impl<A: Who, B: Who> Who for (A, B) {
    fn who(&self) -> u64 { self.0.who() ^ self.1.who().wrapping_add(0x632B_E59B_D9B4_E019).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29) }
    fn owner(&self) -> u64 { self.0.owner() }
}
impl<A: Who, B: Who, C: Who> Who for (A, B, C) {
    fn who(&self) -> u64 { ((self.0.who(), self.1.who()), self.2.who()).who() }
    fn owner(&self) -> u64 { self.0.owner() }
}
impl<A: Who + ?Sized> Who for &A { fn who(&self) -> u64 { (**self).who() } fn owner(&self) -> u64 { (**self).owner() } }

/// The kind bits of an id type, from its name.
pub const fn kind_bits(name: &str) -> u64 { (key(name) & 0xFFFF) << 32 }

thread_local! {
    /// The pairing trace: when on, every number drawn is counted against its stream's (purpose, owner), with a
    /// running hash of the numbers, so two futures can be compared stream by stream.
    static TRACE: std::cell::RefCell<Option<std::collections::HashMap<(u64, u64), (u32, u64)>>> = const { std::cell::RefCell::new(None) };
    static TRACING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Begin (or end, with false) tracing draws on this thread; `take_trace` hands back and clears what was drawn.
pub fn trace(on: bool) {
    TRACING.with(|t| t.set(on));
    TRACE.with(|t| *t.borrow_mut() = if on { Some(Default::default()) } else { None });
}
pub fn take_trace() -> std::collections::HashMap<(u64, u64), (u32, u64)> {
    TRACE.with(|t| t.borrow_mut().as_mut().map(std::mem::take).unwrap_or_default())
}

impl Rng {
    #[track_caller]
    pub fn new(seed: u64) -> Self {
        // (An untagged stream is charged, in the pairing trace, to the line that began it.)
        let at = std::panic::Location::caller();
        let mut r = Rng { s: seed ^ 0x9E37_79B9_7F4A_7C15, tag: (key(at.file()), at.line() as u64) };
        r.step();
        r
    }
    /// The stream for one slot of a run: begun afresh from the run's luck and the slot's number. The engine starts
    /// every slot this way, so that two copies of a world that have done the same things so far draw the same
    /// numbers whatever either did with the dice in earlier slots (a forecast's two futures share their luck),
    /// and a run is the same on any machine however the host schedules its work.
    #[track_caller]
    pub fn for_slot(luck: u64, slot: u32) -> Self {
        Rng::new(luck ^ (slot as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }
    /// The stream for one part of one slot (`key`: a phase of the step, or the person being woken), begun afresh
    /// from the run's luck: what one part of the step draws does not shift what the next part draws. Two copies of a
    /// world that differ only in what one person did then draw alike for everyone else (common random numbers), so a
    /// small change to one person shows in the futures as that change, not as a reshuffle of everyone's luck.
    #[track_caller]
    pub fn keyed(luck: u64, slot: u32, key: u64) -> Self {
        Rng::new(luck ^ (slot as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (key.wrapping_add(1)).wrapping_mul(0xD6E8_FEB8_6659_FD93))
    }
    /// The stream for one draw (or a run of draws) for one purpose, of one person, house or thing, in one slot of
    /// a run, begun afresh from the run's luck. Nothing anyone else does, or draws, moves it: two futures that differ
    /// only in what one house did deal every other house the same luck (common random numbers by event).
    pub fn event(luck: u64, slot: u32, purpose: u64, who: &impl Who) -> Self {
        let k = purpose.wrapping_mul(0xD6E8_FEB8_6659_FD93) ^ who.who().wrapping_add(0x2545_F491_4F6C_DD1D).wrapping_mul(0xBF58_476D_1CE4_E5B9).rotate_left(17);
        let mut r = Rng::keyed(luck, slot, k);
        r.tag = (purpose, who.owner());
        r
    }
    /// Marks a stream as the common one of a phase or a waking (for the pairing trace).
    pub fn tagged(mut self, purpose: u64, owner: u64) -> Self { self.tag = (purpose, owner); self }
    /// splitmix64
    #[inline]
    fn step(&mut self) -> u64 {
        self.s = self.s.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.s;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn next_u64(&mut self) -> u64 {
        let z = self.step();
        if TRACING.with(|t| t.get()) {
            let tag = self.tag;
            TRACE.with(|t| if let Some(m) = t.borrow_mut().as_mut() { let e = m.entry(tag).or_insert((0, 0)); e.0 += 1; e.1 = (e.1 ^ z).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(7); });
        }
        z
    }
    /// Uniform in [0, 1).
    pub fn f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1u64 << 24) as f32)
    }
    /// Uniform in [lo, hi).
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + self.f32() * (hi - lo)
    }
    /// Uniform integer in [lo, hi] inclusive.
    pub fn int(&mut self, lo: i32, hi: i32) -> i32 {
        if hi <= lo {
            return lo;
        }
        lo + (self.next_u64() % ((hi - lo + 1) as u64)) as i32
    }
    pub fn index(&mut self, len: usize) -> usize {
        if len == 0 { 0 } else { (self.next_u64() % len as u64) as usize }
    }
    pub fn chance(&mut self, p: f32) -> bool {
        self.f32() < p
    }
    pub fn gauss(&mut self, mean: f32, sd: f32) -> f32 {
        let u = self.f32().max(1e-7);
        let v = self.f32();
        mean + sd * (-2.0 * u.ln()).sqrt() * (2.0 * std::f32::consts::PI * v).cos()
    }
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        if items.is_empty() { None } else { Some(&items[self.index(items.len())]) }
    }
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.index(i + 1);
            items.swap(i, j);
        }
    }
    /// An independent stream, for work that must not disturb the main sequence.
    pub fn split(&mut self) -> Rng {
        Rng::new(self.next_u64())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_seed_gives_the_same_numbers() {
        let (mut a, mut b) = (Rng::new(7), Rng::new(7));
        for _ in 0..50 { assert_eq!(a.next_u64(), b.next_u64()); }
        let mut c = Rng::new(8);
        assert_ne!(Rng::new(7).next_u64(), c.next_u64());
        assert_eq!(Rng::for_slot(3, 40).next_u64(), Rng::for_slot(3, 40).next_u64());
        assert_ne!(Rng::for_slot(3, 40).next_u64(), Rng::for_slot(3, 41).next_u64());
    }

    #[test]
    fn draws_stay_in_their_ranges() {
        let mut r = Rng::new(1);
        for _ in 0..1000 {
            let x = r.f32();
            assert!((0.0..1.0).contains(&x));
            let y = r.range(2.0, 3.0);
            assert!((2.0..3.0).contains(&y));
            let i = r.int(-2, 2);
            assert!((-2..=2).contains(&i));
            assert!(r.index(5) < 5);
        }
        assert_eq!(r.index(0), 0);
        assert_eq!(r.int(4, 1), 4);
        assert!(r.pick::<u8>(&[]).is_none());
        let mut v: Vec<u32> = (0..20).collect();
        r.shuffle(&mut v);
        v.sort();
        assert_eq!(v, (0..20).collect::<Vec<_>>());
    }
}
