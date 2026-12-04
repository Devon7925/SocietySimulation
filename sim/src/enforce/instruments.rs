//! Tools of detection: informer rewards, checkpoints, registers, home searches, watch-posts and inspectors. Each
//! raises the chance that an offence comes to light; none of them punishes anyone by itself - what they turn up
//! still has to be acted on by an enforcer and heard by the court. Those who are checked, watched and searched feel
//! it (`Felt::watched`). Also the look-up tables the rest of the module reads (`Cache`).
use super::chain::{self, Case};
use super::{units, Offence, Trail};
use crate::codex::{Capability, Effect, GoodClass, Want};
use crate::polity::Instrument;
use crate::statute::*;
use crate::types::*;
use crate::{law, scope};
use serde::{Deserialize, Serialize};

pub(super) const CHECKPOINT: u8 = 1;
pub(super) const WATCHPOST: u8 = 2;
/// Days for which what a household did behind closed doors can still be found by a search.
pub(super) const MEMORY_DAYS: i32 = 5;
/// How many offences waiting to be found are remembered at once, and per household.
const LATENT_CAP: usize = 300;
const LATENT_PER_HOUSEHOLD: usize = 6;
/// People one watchman at a checkpoint can stop in a slot.
const CHECKS_PER_SLOT: usize = 6;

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
/// Chance a check of a person turns up goods they got unlawfully today.
fn check_finds(w: &World) -> f32 { (0.55 * watching(w)).min(0.95) }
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

/// Every slot, if there are checkpoints: at each one a watchman on duty stands at, those there who have not been
/// stopped there today are stopped, a few a slot. Bounded by checkpoints and those at them.
pub(super) fn man_checkpoints(w: &mut World) {
    let day = w.day();
    let points = w.enforce.cache.checkpoints.clone();
    for place in points {
        let guards: Vec<PersonId> = units::on_duty_at(w, place);
        if guards.is_empty() { continue; }
        let mut stop: Vec<PersonId> = Vec::new();
        for &q in w.people_at(place).iter().take(CHECKS_PER_SLOT * 8) {
            if stop.len() >= CHECKS_PER_SLOT * guards.len() { break; }
            let per = w.person(q);
            if guards.contains(&q) || per.jailed_until.is_some() || per.legal.checked == Some((place, day)) || per.age_on(day) < 10.0 { continue; }
            if units::duty_squad(w, q).is_some() { continue; }
            stop.push(q);
        }
        for (k, q) in stop.into_iter().enumerate() {
            let e = guards[k % guards.len()];
            check_person(w, e, q, place);
        }
    }
}

/// The rule in clause `ci` of `sid`, if `p` is breaking it simply by being at `place` now.
fn standing_offence(w: &World, p: PersonId, sid: StatuteId, ci: usize, place: PlaceId) -> Option<Offence> {
    let st = w.statute(sid)?;
    if !st.clause_binds(ci) { return None; }
    let Clause::Conduct(c) = st.clauses.get(ci)? else { return None };
    if c.mode != Mode::Forbid { return None; }
    let pl = w.place(place);
    let what = match c.action {
        Action::BeOutside if pl.outdoor => "being out of doors".to_string(),
        Action::Visit => format!("being at {}", pl.name),
        _ => return None,
    };
    if !law::applies_at(w, sid, place) { return None; }
    let act = Act::new(c.action, place, 0.0);
    if !scope::person_bool(w, &c.who, p, true) || !scope::act_bool(w, &c.when, p, &act, true) { return None; }
    let fine = scope::act_num(w, &c.sanction.fine, p, &act, 0.0).max(0.0);
    Some(Offence { offender: p, statute: sid, clause: ci, place, trail: Trail::Seen, gain: 0.0, stake: 0.0, what, sanction: c.sanction.clone(), fine, victim: None, exposure: 1.0 })
}

/// A watchman at a checkpoint stops someone: they are questioned, what they carry is looked through, and their
/// right to be there is checked.
fn check_person(w: &mut World, e: PersonId, p: PersonId, place: PlaceId) {
    let day = w.day();
    w.enforce.today.checks += 1;
    let first_today = {
        let q = w.person_mut(p);
        q.felt.watched += 1.0;
        q.legal.checked = Some((place, day));
        let first = q.legal.stopped_day != Some(day);
        q.legal.stopped_day = Some(day);
        first
    };
    if first_today {
        let at = w.place(place).name.clone();
        w.note(p, "law", format!("Stopped and questioned by the watch at {at}."));
    }
    // Goods got unlawfully today are still on them.
    let find = check_finds(w);
    let mut found = Vec::new();
    let mut i = 0;
    while i < w.enforce.latent.len() {
        let c = &w.enforce.latent[i];
        let carried = c.offence.offender == p && c.offence.trail == Trail::Seen && c.slot / SLOTS_PER_DAY == day as u32;
        if carried && units::enforces(w, e, c.offence.statute, place) && w.rng.chance(find) {
            found.push(w.enforce.latent.remove(i));
            continue;
        }
        i += 1;
    }
    for c in found { chain::act_on(w, e, &c); }
    // Rules they break by being here at all: a curfew, a place barred to them, a pass they lack.
    let standing = w.enforce.cache.standing.clone();
    for (sid, ci) in standing.into_iter().take(16) {
        let q = w.person(p);
        if !q.present || q.jailed_until.is_some() { break; }
        if q.legal.last_charge == Some((sid, day)) || !units::enforces(w, e, sid, place) { continue; }
        let Some(off) = standing_offence(w, p, sid, ci, place) else { continue };
        let case = Case::new(off, w.slot);
        chain::act_on(w, e, &case);
    }
}

/// Once an hour: those standing where a watch-post overlooks them feel watched. Bounded by the people at a few places.
pub(super) fn watchposts_felt(w: &mut World, places: &[PlaceId]) {
    if !w.enforce.cache.any_watchpost { return; }
    let felt = 0.3 * watching(w).min(3.0);
    for &pl in places {
        if !marked(w, pl, WATCHPOST) { continue; }
        let here: Vec<PersonId> = w.people_at(pl).iter().copied().take(40).collect();
        for q in here { w.person_mut(q).felt.watched += felt; }
    }
}

// ------------------------------------------------------------ home searches

/// Each morning, the homes of households a search order singles out are searched with the stated frequency - if
/// there is a watchman of the jurisdiction to do it (each can go through only a few houses before the day's work).
/// Walks the households once per order (a morning routine), rolling the dice before reading the order's `who`.
pub(super) fn run_searches(w: &mut World) {
    let orders: Vec<(JurId, String, f32)> = w.polity.instruments.iter().filter(|i| in_force(w, i)).filter_map(|i| match &i.def.kind {
        InstrumentKind::Search { who, per_week } => Some((i.jur, who.clone(), *per_week)),
        _ => None,
    }).collect();
    if orders.is_empty() { return; }
    let mut load: Vec<(PersonId, u8)> = Vec::new();
    for (jur, who, per_week) in orders {
        let p_day = (per_week / DAYS_PER_WEEK as f32).clamp(0.0, 1.0);
        if p_day.is_nan() || p_day <= 0.0 { continue; }
        for h in 0..w.households.len() {
            if !w.rng.chance(p_day) { continue; }
            let hid = HouseholdId(h as u32);
            let Some(home) = w.home_place_of(hid) else { continue };
            if !w.polity.within(w.jur_of_place(home), jur) { continue; }
            let members = w.members(hid);
            if members.is_empty() || !members.iter().any(|m| scope::person_bool(w, &who, *m, true)) { continue; }
            let mut hands: Vec<PersonId> = Vec::new();
            for s in units::squads_at(w, home) {
                for e in units::staff(w, s) {
                    let busy = load.iter().find(|(x, _)| *x == e).map(|(_, n)| *n).unwrap_or(0);
                    if w.person(e).household != hid && busy < 4 && !hands.contains(&e) { hands.push(e); }
                }
            }
            if hands.is_empty() { continue; }
            let e = hands[w.rng.index(hands.len())];
            match load.iter_mut().find(|(x, _)| *x == e) { Some(l) => l.1 += 1, None => load.push((e, 1)) }
            search_home(w, e, hid, home);
        }
    }
}

fn search_home(w: &mut World, e: PersonId, hid: HouseholdId, home: PlaceId) {
    w.enforce.today.searches += 1;
    for m in w.members(hid) {
        w.person_mut(m).felt.watched += 2.0;
        if w.is_adult(m) { w.note(m, "law", "The watch came before dawn and went through the house."); }
    }
    let house = w.household(hid).name.clone();
    w.note(e, "work", format!("Searched the {house} house."));
    let find = search_finds(w);
    let mut found = Vec::new();
    let mut i = 0;
    while i < w.enforce.latent.len() {
        let c = &w.enforce.latent[i];
        let theirs = c.offence.trail == Trail::Private && w.persons.get(c.offence.offender.ix()).is_some_and(|p| p.present && p.household == hid);
        if theirs && units::enforces(w, e, c.offence.statute, home) && w.rng.chance(find) {
            found.push(w.enforce.latent.remove(i));
            continue;
        }
        i += 1;
    }
    for c in found { chain::act_on(w, e, &c); }
}
