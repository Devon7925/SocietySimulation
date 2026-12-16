//! Tools of detection: informer rewards, checkpoints, registers, home searches, watch-posts and inspectors. Each
//! raises the chance that an offence comes to light; none of them punishes anyone by itself - what they turn up
//! still has to be acted on by an enforcer and heard by the court. Those who are checked, watched and searched feel
//! it (`Felt::watched`). Also the look-up tables the rest of the module reads (`Cache`).
use super::chain::Case;
use super::{units, Trail};
use crate::codex::{Capability, Effect, GoodClass, Want};
use crate::polity::Instrument;
use crate::statute::*;
use crate::types::*;
use crate::scope;
use serde::{Deserialize, Serialize};

pub(super) const CHECKPOINT: u8 = 1;
pub(super) const WATCHPOST: u8 = 2;
/// Days for which what a household did behind closed doors can still be found by a search.
pub(super) const MEMORY_DAYS: i32 = 5;
/// How many offences waiting to be found are remembered at once, and per household.
const LATENT_CAP: usize = 300;
const LATENT_PER_HOUSEHOLD: usize = 6;

/// Look-up tables over the statute book, the instruments, the squads and the places. Rebuilt when any of those
/// change (`sig`) and each morning; kept with the world, so that a save carries on exactly as it would have.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Cache {
    /// What the tables were built from (0 = must rebuild).
    pub sig: u64,
    /// For each place: `CHECKPOINT`, `WATCHPOST` bits.
    pub marks: Vec<u8>,
    pub any_checkpoint: bool,
    pub any_watchpost: bool,
    /// The places that are checkpoints, and the districts that hold one.
    pub checkpoints: Vec<PlaceId>,
    pub checked_districts: Vec<JurId>,
    /// The places a watch-post overlooks.
    pub watchposts: Vec<PlaceId>,
    /// For each squad (by `SquadId`), the places it may be posted to.
    pub posts: Vec<Vec<PlaceId>>,
    /// Rules broken simply by being somewhere (out of doors, at a place): what a check can test on the spot.
    pub standing: Vec<(StatuteId, usize)>,
    /// Every rule that forbids something: what a charge can be brought under.
    pub chargeable: Vec<(StatuteId, usize)>,
    /// Rules that forbid offering a bribe.
    pub bribe_bans: Vec<(StatuteId, usize)>,
    /// Process rights in force: (the jurisdiction whose constitution declares it, the court required, the most it lets be fined without one).
    pub process: Vec<(JurId, String, Expr)>,
    /// Some squad pays by results (bounty, fine share or quota).
    pub by_results: bool,
    /// Goods that change how much is noticed of whoever holds them (`Effect::Watch`), and goods that count in a fight (`Effect::Might`).
    pub watch_goods: Vec<(GoodId, f32)>,
    pub might_goods: Vec<(GoodId, f32)>,
    /// Durables needed for a practice that answers Safety: what keeps a house (a bar, a lock).
    pub safety_kit: Vec<GoodId>,
    /// For each jurisdiction (by `JurId`): the chance inspectors come to know of what an official of it does.
    pub inspected: Vec<f32>,
}

/// What the tables depend on, as one number. O(statutes + instruments + squads + agencies): cheap.
fn signature(w: &World) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |x: u64| { h ^= x; h = h.wrapping_mul(0x100_0000_01b3); };
    mix(w.statutes.len() as u64);
    for s in &w.statutes { mix(s.status as u64 + 7 * s.struck.len() as u64); }
    mix(w.polity.instruments.len() as u64);
    for i in &w.polity.instruments { mix(i.def.on as u64 + 3 * i.jur.0 as u64); }
    for s in &w.polity.squads { mix(s.disbanded as u64 + 5 * s.jur.0 as u64 + 11 * s.firm.0 as u64); }
    mix(w.polity.squads.len() as u64);
    mix(w.polity.agencies.len() as u64 + 13 * w.polity.agencies.iter().filter(|a| a.dissolved).count() as u64);
    mix(w.places.len() as u64);
    mix(w.polity.jurisdictions.len() as u64);
    h | 1
}

/// Rebuild the tables if what they depend on has changed (or, `daily`, in any case: inspectors' reach moves with
/// whom the agencies have taken on).
pub(super) fn refresh(w: &mut World, daily: bool) {
    let sig = signature(w);
    if !daily && w.enforce.cache.sig == sig { return; }
    let mut c = Cache { sig, marks: vec![0; w.places.len()], ..Default::default() };
    for ins in &w.polity.instruments {
        if !in_force(w, ins) { continue; }
        let (expr, bit) = match &ins.def.kind {
            InstrumentKind::Checkpoint { places } => (places, CHECKPOINT),
            InstrumentKind::Watchpost { places } => (places, WATCHPOST),
            _ => continue,
        };
        // Walks the places once per instrument: only when the book or the map changes.
        for pl in &w.places {
            if w.polity.within(pl.jur, ins.jur) && scope::place_bool(w, expr, pl.id, false) { c.marks[pl.id.ix()] |= bit; }
        }
    }
    for (i, m) in c.marks.iter().enumerate() {
        if m & CHECKPOINT != 0 {
            c.checkpoints.push(PlaceId(i as u32));
            let j = w.places[i].jur;
            if !c.checked_districts.contains(&j) { c.checked_districts.push(j); }
        }
        if m & WATCHPOST != 0 { c.any_watchpost = true; c.watchposts.push(PlaceId(i as u32)); }
    }
    c.any_checkpoint = !c.checkpoints.is_empty();
    for s in &w.polity.squads {
        let mut posts = Vec::new();
        if !s.disbanded && s.jur.ix() < w.polity.jurisdictions.len() {
            // "Anywhere" means anywhere the public goes; a statute that wants the watch inside homes or works has to say so.
            let anywhere = s.def.posts.trim().is_empty() || s.def.posts.trim() == "true";
            for pl in &w.places {
                if !w.polity.within(pl.jur, s.jur) { continue; }
                if if anywhere { pl.public } else { scope::place_bool(w, &s.def.posts, pl.id, false) } { posts.push(pl.id); }
            }
            if s.def.bounty > 0.0 || s.def.fine_share > 0.0 || (s.def.quota_per_week > 0.0 && s.def.quota_penalty > 0.0) { c.by_results = true; }
        }
        c.posts.push(posts);
    }
    for (st, ci, cl) in w.active_clauses() {
        if !st.clause_binds(ci) { continue; }
        match cl {
            Clause::Conduct(cd) if cd.mode == Mode::Forbid => {
                c.chargeable.push((st.id, ci));
                if matches!(cd.action, Action::BeOutside | Action::Visit) { c.standing.push((st.id, ci)); }
                if cd.action == Action::Bribe { c.bribe_bans.push((st.id, ci)); }
            }
            Clause::Right(r) => {
                if let Protection::Process { court, max_fine } = &r.protects { c.process.push((st.jur, court.trim().to_lowercase(), max_fine.clone())); }
            }
            _ => {}
        }
    }
    for g in &w.codex.goods {
        if !matches!(g.class, GoodClass::Durable | GoodClass::Tool) { continue; }
        for e in &g.effects {
            match *e {
                Effect::Watch { factor } if factor > 0.0 => c.watch_goods.push((g.id, factor)),
                Effect::Might { factor, .. } if factor > 0.0 => c.might_goods.push((g.id, factor)),
                _ => {}
            }
        }
    }
    for pr in &w.codex.practices {
        if !pr.yields.iter().any(|(wt, v)| *wt == Want::Safety && *v > 0.0) { continue; }
        for k in &pr.kit { if !c.safety_kit.contains(k) { c.safety_kit.push(*k); } }
    }
    c.inspected = (0..w.polity.jurisdictions.len()).map(|j| units::inspection_reach(w, JurId(j as u32))).collect();
    w.enforce.cache = c;
}

/// An instrument works while it is switched on and the statute that set it up stands.
pub(super) fn in_force(w: &World, ins: &Instrument) -> bool {
    ins.def.on && ins.jur.ix() < w.polity.jurisdictions.len()
        && match ins.created_by.and_then(|s| w.statute(s)) { Some(st) => st.is_active(), None => true }
}
/// Does the instrument's jurisdiction take in this place?
pub(super) fn reaches(w: &World, ins: &Instrument, place: PlaceId) -> bool { w.polity.within(w.jur_of_place(place), ins.jur) }
pub(super) fn marked(w: &World, place: PlaceId, bit: u8) -> bool { w.enforce.cache.marks.get(place.ix()).is_some_and(|m| m & bit != 0) }

/// How sharp the town's watchers are (`Capability::Watching`): 1 at level 0.
pub(super) fn watching(w: &World) -> f32 { 1.0 + 0.25 * w.codex.level(Capability::Watching) as f32 }
/// Chance a search of a home turns up a given hidden offence.
pub(super) fn search_finds(w: &World) -> f32 { (0.6 * watching(w)).min(0.95) }
/// Chance a watch-post notices an offence done in the open in front of it.
pub(super) fn post_notices(w: &World) -> f32 { (0.45 * watching(w)).min(0.95) }

/// What informing on an offence here pays if it ends in a conviction with this fine.
pub(super) fn informer_reward(w: &World, place: PlaceId, fine: f32) -> f32 {
    let mut r = 0.0;
    for ins in &w.polity.instruments {
        if let InstrumentKind::InformerReward { share, flat } = &ins.def.kind {
            if in_force(w, ins) && reaches(w, ins, place) { r += share.clamp(0.0, 1.0) * fine.max(0.0) + flat.max(0.0); }
        }
    }
    if r.is_finite() { r } else { 0.0 }
}
/// Is a register of this kind kept for `jur` (by it or a jurisdiction above it)?
pub(super) fn register_kept(w: &World, jur: JurId, register: Register) -> bool {
    w.polity.instruments.iter().any(|i| matches!(&i.def.kind, InstrumentKind::Registry { of } if *of == register) && in_force(w, i) && w.polity.within(jur, i.jur))
}

// ------------------------------------------------------------ what lies waiting to be found

/// Acts that leave the offender carrying something a check would find.
pub(super) fn carried(a: Action) -> bool { matches!(a, Action::Buy | Action::Produce | Action::Steal | Action::Forage) }
fn action_of(w: &World, sid: StatuteId, clause: usize) -> Option<Action> {
    match w.statute(sid)?.clauses.get(clause)? { Clause::Conduct(c) => Some(c.action), _ => None }
}

/// Nobody acted. Keep what could still come to light: things done behind closed doors (a search may find them)
/// and goods carried off today (a checkpoint may). Bounded per household and in all.
pub(super) fn remember(w: &mut World, case: Case) {
    let keep = match case.offence.trail {
        Trail::Private => true,
        Trail::Seen => action_of(w, case.offence.statute, case.offence.clause).is_some_and(carried),
        Trail::Paper => false,
    };
    if !keep || case.offence.offender.ix() >= w.persons.len() { return; }
    let hid = w.person(case.offence.offender).household;
    let theirs = |w: &World, c: &Case| w.persons.get(c.offence.offender.ix()).is_some_and(|p| p.household == hid);
    if w.enforce.latent.iter().filter(|c| theirs(w, c)).count() >= LATENT_PER_HOUSEHOLD {
        if let Some(ix) = w.enforce.latent.iter().position(|c| theirs(w, c)) { w.enforce.latent.remove(ix); }
    }
    w.enforce.latent.push(case);
    if w.enforce.latent.len() > LATENT_CAP { w.enforce.latent.remove(0); }
}

// ------------------------------------------------- checkpoints and watch-posts

// ------------------------------------------------------------ home searches
