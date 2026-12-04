//! Look-up tables over the clauses in force. They hold indices only (statute
//! id, its position in `World::statutes`, clause number, jurisdiction), never
//! references, so the world stays plain data.
//!
//! The tables carry a stamp of the statute book they were built from. Entry
//! points that may change the world call `ensure`; read-only ones call `idx`,
//! which borrows the tables when they are current and builds a temporary copy
//! when they are not (after a load, or when someone pushed a statute by hand).
//!
//! Cost. `attempt` is asked for every act of every person, so the bans are
//! filed by action and, where a clause's `when` pins the act to one good,
//! practice, recipe or craft (`good == "..."` as a conjunct), by that too: an
//! act is weighed only against the clauses that could possibly bind it. The
//! stamp is a walk over the statute book's headers (a few dozen statutes: well
//! under a microsecond).
use super::*;
use crate::codex::{BuildingClass, BuildingTypeId, GoodId, PracticeId, RecipeId, SkillId};
use crate::expr::{Ast, Value};
use std::borrow::Cow;

/// One clause of one statute in force.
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
    pub fn plan<'a>(&self, w: &'a World) -> Option<&'a PlanDef> { match self.get(w)? { Clause::Plan(c) => Some(c), _ => None } }
    pub fn assessment<'a>(&self, w: &'a World) -> Option<&'a AssessmentDef> { match self.get(w)? { Clause::Assessment(c) => Some(c), _ => None } }
    pub fn reserve<'a>(&self, w: &'a World) -> Option<&'a ReserveRule> { match self.get(w)? { Clause::Reserve(c) => Some(c), _ => None } }
}

/// What a ban's `when` pins the act to, when it says so plainly (a conjunct `good == "name"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Any,
    Good(GoodId),
    Practice(PracticeId),
    Recipe(RecipeId),
    Skill(SkillId),
}
impl Key {
    /// Could a clause with this key bind this act?
    pub fn admits(self, act: &Act) -> bool {
        match self {
            Key::Any => true,
            Key::Good(g) => act.good == Some(g),
            Key::Practice(p) => act.practice == Some(p),
            Key::Recipe(r) => act.recipe == Some(r),
            Key::Skill(s) => act.skill == Some(s),
        }
    }
    pub fn admits_wish(self, x: &Wish) -> bool {
        match self {
            Key::Any => true,
            Key::Good(g) => x.good == Some(g),
            Key::Practice(p) => x.practice == Some(p),
            Key::Recipe(r) => x.recipe == Some(r),
            Key::Skill(s) => x.skill == Some(s),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Forbid {
    pub r: Ref,
    pub key: Key,
}

/// Where a toll is taken: what a levy's `place` names, resolved once.
#[derive(Clone, Debug, PartialEq)]
pub enum PlaceSpec {
    /// Nothing named: every place in the jurisdiction.
    Any,
    /// A kind of place ("gate", "square", "street", "building"...).
    Kind(String),
    /// A building type.
    Type(BuildingTypeId),
    /// A class of building.
    Class(BuildingClass),
    /// A particular place, by its name.
    Named(String),
}
impl PlaceSpec {
    pub fn parse(w: &World, spec: &str) -> PlaceSpec {
        let s = spec.trim();
        if s.is_empty() || s.eq_ignore_ascii_case("any") { return PlaceSpec::Any; }
        let lower = s.to_lowercase();
        if ["building", "square", "green", "street", "gate", "wilds"].contains(&lower.as_str()) { return PlaceSpec::Kind(lower); }
        if let Some(t) = w.codex.building_named(s) { return PlaceSpec::Type(t); }
        if let Some(c) = BuildingClass::from_name(s) { return PlaceSpec::Class(c); }
        PlaceSpec::Named(lower)
    }
    /// Is this something the spec could mean (a kind, a type, a class, or the name of a place that exists)?
    pub fn exists(&self, w: &World) -> bool {
        match self { PlaceSpec::Named(n) => w.places.iter().any(|p| p.name.eq_ignore_ascii_case(n)), _ => true }
    }
    pub fn matches(&self, w: &World, place: PlaceId) -> bool {
        let Some(pl) = w.places.get(place.ix()) else { return false };
        match self {
            PlaceSpec::Any => true,
            PlaceSpec::Kind(k) => pl.kind.name() == k,
            PlaceSpec::Type(t) => w.place_type(place) == Some(*t),
            PlaceSpec::Class(c) => w.place_type(place).and_then(|t| w.codex.buildings.get(t.ix())).is_some_and(|t| t.class == *c),
            PlaceSpec::Named(n) => pl.name.eq_ignore_ascii_case(n),
        }
    }
}

/// A levy in force, with what it names resolved.
#[derive(Clone, Debug, PartialEq)]
pub struct LevyRef {
    pub r: Ref,
    /// For sale / import / export: the good it is confined to.
    pub good: Option<GoodId>,
    /// For a toll: where it is taken.
    pub place: PlaceSpec,
}

#[derive(Clone, Debug, Default)]
pub struct Index {
    /// What the statute book looked like when this was built.
    stamp: u64,
    built: bool,
    forbid: Vec<Vec<Forbid>>,
    require: Vec<Vec<Ref>>,
    levies: Vec<Vec<LevyRef>>,
    pub prices: Vec<(Priced, Ref)>,
    pub subsidies: Vec<(Priced, Ref)>,
    on_event: Vec<Vec<Ref>>,
    /// Event rules on a recurring schedule.
    pub schedules: Vec<Ref>,
    /// Transfers paid on a period (not once).
    pub transfers: Vec<Ref>,
    pub statuses: Vec<Ref>,
    /// Recurring mints.
    pub mints: Vec<Ref>,
    pub plans: Vec<Ref>,
    pub zones: Vec<Ref>,
    pub competences: Vec<Ref>,
    pub rights: Vec<Ref>,
    pub assessments: Vec<Ref>,
    // integration:
    /// Legal reserves on banks.
    pub reserves: Vec<Ref>,
}

fn slot<T>(v: &mut Vec<Vec<T>>, i: usize) -> &mut Vec<T> {
    if v.len() <= i { v.resize_with(i + 1, Vec::new); }
    &mut v[i]
}
fn at<T>(v: &[Vec<T>], i: usize) -> &[T] { v.get(i).map(|x| x.as_slice()).unwrap_or(&[]) }

/// What a ban's `when` pins the act to: the first top-level conjunct of the form `good == "name"` (or `practice`,
/// `recipe`, `skill`) naming something that exists.
pub fn key_of(w: &World, when: &str) -> Key {
    let Ok(ast) = crate::expr::compile(when) else { return Key::Any };
    let mut found = Key::Any;
    conjuncts(&ast, &mut |a| {
        if found != Key::Any { return; }
        if let Ast::Bin("==", l, r) = a {
            let pair = match (&**l, &**r) {
                (Ast::Var(p), Ast::Lit(Value::Str(s))) | (Ast::Lit(Value::Str(s)), Ast::Var(p)) if p.len() == 1 => Some((p[0].as_str(), s.as_str())),
                _ => None,
            };
            if let Some((var, name)) = pair {
                let c = &w.codex;
                found = match var {
                    "good" => c.good_named(name).map(Key::Good),
                    "practice" => c.practice_named(name).map(Key::Practice),
                    "recipe" => c.recipe_named(name).map(Key::Recipe),
                    "skill" => c.skill_named(name).map(Key::Skill),
                    _ => None,
                }.unwrap_or(Key::Any);
            }
        }
    });
    found
}
fn conjuncts(a: &Ast, f: &mut dyn FnMut(&Ast)) {
    match a {
        Ast::Bin("&&", l, r) => { conjuncts(l, f); conjuncts(r, f); }
        other => f(other),
    }
}

impl Index {
    pub fn forbid(&self, a: Action) -> &[Forbid] { at(&self.forbid, a as usize) }
    pub fn require(&self, a: Action) -> &[Ref] { at(&self.require, a as usize) }
    pub fn levies(&self, b: LevyBase) -> &[LevyRef] { at(&self.levies, b as usize) }
    pub fn on_event(&self, e: EventKind) -> &[Ref] { at(&self.on_event, e as usize) }
    pub fn all_forbid(&self) -> impl Iterator<Item = &Forbid> { self.forbid.iter().flatten() }
    pub fn all_require(&self) -> impl Iterator<Item = &Ref> { self.require.iter().flatten() }
    pub fn all_levies(&self) -> impl Iterator<Item = &LevyRef> { self.levies.iter().flatten() }
    pub fn has_levies(&self, bases: &[LevyBase]) -> bool { bases.iter().any(|b| !self.levies(*b).is_empty()) }

    pub fn build(w: &World) -> Index {
        let mut ix = Index { stamp: stamp(w), built: true, ..Default::default() };
        for (pos, s) in w.statutes.iter().enumerate() {
            if !s.is_active() { continue; }
            for (ci, c) in s.clauses.iter().enumerate() {
                if !s.clause_binds(ci) { continue; }
                let r = Ref { statute: s.id, pos: pos as u32, clause: ci as u32, jur: s.jur };
                match c {
                    Clause::Conduct(c) => match c.mode {
                        Mode::Forbid => slot(&mut ix.forbid, c.action as usize).push(Forbid { r, key: key_of(w, &c.when) }),
                        Mode::Require => slot(&mut ix.require, c.action as usize).push(r),
                    },
                    Clause::Levy(l) => {
                        let good = if l.good.trim().is_empty() { None } else { w.codex.good_named(&l.good) };
                        // A levy confined to a good this world does not have binds nothing.
                        if !l.good.trim().is_empty() && good.is_none() { continue; }
                        let place = if l.base == LevyBase::Toll { PlaceSpec::parse(w, &l.place) } else { PlaceSpec::Any };
                        slot(&mut ix.levies, l.base as usize).push(LevyRef { r, good, place });
                    }
                    Clause::Transfer(t) if t.period != Period::Once => ix.transfers.push(r),
                    Clause::Subsidy(x) => { if let Some(t) = resolve_priced(&w.codex, &x.target, &x.skill) { ix.subsidies.push((t, r)); } }
                    Clause::Price(x) => { if let Some(t) = resolve_priced(&w.codex, &x.target, &x.skill) { ix.prices.push((t, r)); } }
                    Clause::Status(_) => ix.statuses.push(r),
                    Clause::Event(e) => match &e.trigger {
                        Trigger::Schedule { period, .. } if *period != Period::Once => ix.schedules.push(r),
                        Trigger::Schedule { .. } => {}
                        Trigger::Event { event } => slot(&mut ix.on_event, *event as usize).push(r),
                    },
                    Clause::Mint { period, .. } if *period != Period::Once => ix.mints.push(r),
                    Clause::Plan(_) => ix.plans.push(r),
                    Clause::Zone(_) => ix.zones.push(r),
                    Clause::Competence(_) => ix.competences.push(r),
                    Clause::Right(_) => ix.rights.push(r),
                    Clause::Reserve(_) => ix.reserves.push(r),
                    Clause::Assessment(_) => ix.assessments.push(r),
                    _ => {}
                }
            }
        }
        ix
    }
}

/// A cheap fingerprint of the statute book in force.
fn stamp(w: &World) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ w.statutes.len() as u64;
    for (i, s) in w.statutes.iter().enumerate() {
        if !s.is_active() { continue; }
        let x = ((s.id.0 as u64) << 32) ^ ((i as u64) << 16) ^ ((s.jur.0 as u64) << 8) ^ (s.clauses.len() as u64) ^ ((s.struck.len() as u64) << 48);
        h = (h ^ x).wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Rebuild the look-up tables (after enactment, repeal, a court's striking, a load). Also registers the name of
/// every status and assessment a clause in force defines.
pub fn rebuild(w: &mut World) {
    let mut names: Vec<String> = Vec::new();
    let mut tests: Vec<String> = Vec::new();
    for (s, i, c) in w.active_clauses() {
        if !s.clause_binds(i) { continue; }
        match c {
            Clause::Status(r) => { if w.status_ix(&r.name).is_none() && !names.iter().any(|n| n.eq_ignore_ascii_case(&r.name)) { names.push(r.name.trim().to_string()); } }
            Clause::Assessment(a) => { if !w.assessment_names.iter().any(|n| n.eq_ignore_ascii_case(&a.name)) && !tests.iter().any(|n| n.eq_ignore_ascii_case(&a.name)) { tests.push(a.name.trim().to_string()); } }
            _ => {}
        }
    }
    for n in names { if !n.is_empty() { w.status_ix_or_add(&n); } }
    for n in tests { if !n.is_empty() { w.assessment_names.push(n); } }
    w.law.index = Index::build(w);
}

/// Rebuild if the statute book has changed under the tables.
pub(crate) fn ensure(w: &mut World) {
    if !w.law.index.built || w.law.index.stamp != stamp(w) { rebuild(w); }
}

/// The tables for reading: borrowed when current, built afresh when stale.
pub(crate) fn idx(w: &World) -> Cow<'_, Index> {
    if w.law.index.built && w.law.index.stamp == stamp(w) { Cow::Borrowed(&w.law.index) } else { Cow::Owned(Index::build(w)) }
}

/// The `Ref` of one clause of a statute in force (None if it is not in force or the clause is struck).
pub(crate) fn ref_of(w: &World, sid: StatuteId, clause: usize) -> Option<Ref> {
    let pos = w.statutes.iter().position(|s| s.id == sid && s.is_active())?;
    if !w.statutes[pos].clause_binds(clause) || clause >= w.statutes[pos].clauses.len() { return None; }
    Some(Ref { statute: sid, pos: pos as u32, clause: clause as u32, jur: w.statutes[pos].jur })
}
