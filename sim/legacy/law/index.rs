//! Lookup tables over the active statutes. They hold indices only (statute
//! id, its position in `World::statutes`, clause number, jurisdiction), never
//! references, so the world stays plain data.
//!
//! The tables carry a stamp of the statute book they were built from. Entry
//! points that can mutate the world call `ensure`; read-only ones call `idx`,
//! which borrows the tables when they are current and builds a temporary copy
//! when they are not (after a load, or if someone pushed a statute by hand).
use super::*;
use std::borrow::Cow;

/// One clause of one active statute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ref {
    pub statute: StatuteId,
    /// Position of the statute in `World::statutes`.
    pub pos: u32,
    pub clause: u32,
    /// The jurisdiction the statute belongs to.
    pub jur: JurId,
}

impl Ref {
    pub fn statute<'a>(&self, w: &'a World) -> Option<&'a Statute> {
        w.statutes.get(self.pos as usize).filter(|s| s.id == self.statute).or_else(|| w.statute(self.statute))
    }
    pub fn get<'a>(&self, w: &'a World) -> Option<&'a Clause> { self.statute(w)?.clauses.get(self.clause as usize) }
    pub fn conduct<'a>(&self, w: &'a World) -> Option<&'a Conduct> { match self.get(w)? { Clause::Conduct(c) => Some(c), _ => None } }
    pub fn levy<'a>(&self, w: &'a World) -> Option<&'a Levy> { match self.get(w)? { Clause::Levy(c) => Some(c), _ => None } }
    pub fn transfer<'a>(&self, w: &'a World) -> Option<&'a Transfer> { match self.get(w)? { Clause::Transfer(c) => Some(c), _ => None } }
    pub fn subsidy<'a>(&self, w: &'a World) -> Option<&'a Subsidy> { match self.get(w)? { Clause::Subsidy(c) => Some(c), _ => None } }
    pub fn price<'a>(&self, w: &'a World) -> Option<&'a PriceRule> { match self.get(w)? { Clause::Price(c) => Some(c), _ => None } }
    pub fn status<'a>(&self, w: &'a World) -> Option<&'a StatusRule> { match self.get(w)? { Clause::Status(c) => Some(c), _ => None } }
    pub fn event<'a>(&self, w: &'a World) -> Option<&'a EventRule> { match self.get(w)? { Clause::Event(c) => Some(c), _ => None } }
}

#[derive(Clone, Debug, Default)]
pub struct Index {
    /// What the statute book looked like when this was built.
    stamp: (u32, u32, u64),
    /// `Forbid` conduct clauses by `Action as usize`.
    forbid: Vec<Vec<Ref>>,
    /// `Require` conduct clauses by `Action as usize`.
    require: Vec<Vec<Ref>>,
    /// Levies by `LevyBase as usize`.
    levies: Vec<Vec<Ref>>,
    /// Price rules by `Priced as usize`.
    prices: Vec<Vec<Ref>>,
    /// Subsidies by `Priced as usize`.
    subsidies: Vec<Vec<Ref>>,
    /// Event rules triggered by an event, by `EventKind as usize`.
    on_event: Vec<Vec<Ref>>,
    /// Event rules on a recurring schedule.
    pub schedules: Vec<Ref>,
    pub transfers: Vec<Ref>,
    pub statuses: Vec<Ref>,
    /// Recurring mints.
    pub mints: Vec<Ref>,
}

fn slot(v: &mut Vec<Vec<Ref>>, i: usize) -> &mut Vec<Ref> {
    if v.len() <= i { v.resize(i + 1, Vec::new()); }
    &mut v[i]
}
fn at(v: &[Vec<Ref>], i: usize) -> &[Ref] { v.get(i).map(|x| x.as_slice()).unwrap_or(&[]) }

impl Index {
    pub fn forbid(&self, a: Action) -> &[Ref] { at(&self.forbid, a as usize) }
    pub fn require(&self, a: Action) -> &[Ref] { at(&self.require, a as usize) }
    pub fn levies(&self, b: LevyBase) -> &[Ref] { at(&self.levies, b as usize) }
    pub fn prices(&self, t: Priced) -> &[Ref] { at(&self.prices, t as usize) }
    pub fn subsidies(&self, t: Priced) -> &[Ref] { at(&self.subsidies, t as usize) }
    pub fn on_event(&self, e: EventKind) -> &[Ref] { at(&self.on_event, e as usize) }
    /// Every `Forbid` clause, whatever the action.
    pub fn all_forbid(&self) -> impl Iterator<Item = &Ref> { self.forbid.iter().flatten() }
    pub fn all_require(&self) -> impl Iterator<Item = &Ref> { self.require.iter().flatten() }
    pub fn all_levies(&self) -> impl Iterator<Item = &Ref> { self.levies.iter().flatten() }
    pub fn all_prices(&self) -> impl Iterator<Item = &Ref> { self.prices.iter().flatten() }
    pub fn all_subsidies(&self) -> impl Iterator<Item = &Ref> { self.subsidies.iter().flatten() }

    pub fn build(w: &World) -> Index {
        let mut ix = Index { stamp: stamp(w), ..Default::default() };
        for (pos, s) in w.statutes.iter().enumerate() {
            if !s.is_active() { continue; }
            for (ci, c) in s.clauses.iter().enumerate() {
                let r = Ref { statute: s.id, pos: pos as u32, clause: ci as u32, jur: s.jur };
                match c {
                    Clause::Conduct(c) => match c.mode {
                        Mode::Forbid => slot(&mut ix.forbid, c.action as usize).push(r),
                        Mode::Require => slot(&mut ix.require, c.action as usize).push(r),
                    },
                    Clause::Levy(l) => slot(&mut ix.levies, l.base as usize).push(r),
                    Clause::Transfer(t) if t.period != Period::Once => ix.transfers.push(r),
                    Clause::Subsidy(x) => slot(&mut ix.subsidies, x.target as usize).push(r),
                    Clause::Price(x) => slot(&mut ix.prices, x.target as usize).push(r),
                    Clause::Status(_) => ix.statuses.push(r),
                    Clause::Event(e) => match &e.trigger {
                        Trigger::Schedule { period, .. } if *period != Period::Once => ix.schedules.push(r),
                        Trigger::Schedule { .. } => {}
                        Trigger::Event { event } => slot(&mut ix.on_event, *event as usize).push(r),
                    },
                    Clause::Mint { period, .. } if *period != Period::Once => ix.mints.push(r),
                    _ => {}
                }
            }
        }
        ix
    }
}

/// A cheap fingerprint of the active statute book.
fn stamp(w: &World) -> (u32, u32, u64) {
    let mut active = 0u32;
    let mut h = 0u64;
    for (i, s) in w.statutes.iter().enumerate() {
        if s.is_active() {
            active += 1;
            h = h.wrapping_mul(1_000_003).wrapping_add(((s.id.0 as u64) << 24) ^ ((i as u64) << 12) ^ ((s.jur.0 as u64) << 6) ^ s.clauses.len() as u64);
        }
    }
    (w.statutes.len() as u32, active, h)
}

/// Rebuild the lookup tables (after enactment, repeal, load). Also makes
/// sure every status an active statute defines has its name registered.
pub fn rebuild(w: &mut World) {
    let mut names: Vec<String> = Vec::new();
    for (_, _, c) in w.active_clauses() {
        if let Clause::Status(r) = c {
            if w.status_ix(&r.name).is_none() && !names.iter().any(|n| n.eq_ignore_ascii_case(&r.name)) { names.push(r.name.clone()); }
        }
    }
    for n in names { w.status_ix_or_add(&n); }
    w.law.index = Index::build(w);
}

/// Rebuild if the statute book has changed under the tables.
pub(crate) fn ensure(w: &mut World) {
    if w.law.index.stamp != stamp(w) { rebuild(w); }
}

/// The tables for reading: borrowed when current, built afresh when stale.
pub(crate) fn idx(w: &World) -> Cow<'_, Index> {
    if w.law.index.stamp == stamp(w) { Cow::Borrowed(&w.law.index) } else { Cow::Owned(Index::build(w)) }
}

/// Does this statute bind acts done at this place?
pub fn applies_at(w: &World, sid: StatuteId, place: PlaceId) -> bool {
    match w.statute(sid) {
        Some(s) => ctx::binds_at(w, s.jur, place),
        None => false,
    }
}
