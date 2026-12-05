//! The watch itself: who serves in a squad and whether they are on duty, the terms of their shifts, where each
//! is posted, the pay scheme's extras, how closely officials are watched from above, and the force a watchman
//! brings to a confrontation.
use super::instruments::{self, CHECKPOINT};
use crate::codex::{Capability, Want};
use crate::polity::{Actor, Squad};
use crate::statute::*;
use crate::types::*;
use crate::{economy, law, scope};

// ------------------------------------------------------------- membership

/// Squads (by index) whose writ runs at a place. Bounded by squads.
pub(super) fn squads_at(w: &World, place: PlaceId) -> Vec<usize> {
    let jur = w.jur_of_place(place);
    w.polity.squads.iter().enumerate().filter(|(_, s)| !s.disbanded && w.polity.within(jur, s.jur)).map(|(i, _)| i).collect()
}
/// The squad (by index) a firm is the hands of.
pub(super) fn squad_ix_of_firm(w: &World, firm: FirmId) -> Option<usize> { w.polity.squads.iter().position(|s| !s.disbanded && s.firm == firm) }
/// A squad a person serves in (by index), through any engagement.
pub(super) fn squad_ix_of(w: &World, p: PersonId) -> Option<usize> { w.get_person(p)?.jobs.iter().find_map(|e| squad_ix_of_firm(w, e.firm)) }

/// Members of a squad who are in town and at liberty.
pub(super) fn staff(w: &World, si: usize) -> impl Iterator<Item = PersonId> + '_ {
    let firm = w.polity.squads.get(si).map(|s| s.firm).unwrap_or(FirmId(u32::MAX));
    w.firms.get(firm.ix()).into_iter().flat_map(|f| f.staff.iter().copied()).filter(move |e| w.persons.get(e.ix()).is_some_and(|p| p.present && p.jailed_until.is_none() && p.works_for(firm)))
}

/// Does the squad's writ run at this place?
pub(super) fn writ_at(w: &World, s: &Squad, place: PlaceId) -> bool { !s.disbanded && w.polity.within(w.jur_of_place(place), s.jur) }

/// Is this statute the squad's business? It must be in force where the squad's writ runs - made by the squad's
/// jurisdiction, one beneath it (a ward's bylaw, for the town's watch) or one above it (the town's law, for a
/// ward's watch) - and named in the mandate if there is one.
pub(super) fn covers(w: &World, s: &Squad, sid: StatuteId) -> bool {
    let Some(st) = w.statute(sid) else { return false };
    if !st.is_active() || !(w.polity.within(st.jur, s.jur) || w.polity.within(s.jur, st.jur)) { return false; }
    s.def.mandate.is_empty() || s.def.mandate.iter().any(|t| t.trim().eq_ignore_ascii_case(st.title.trim()))
}

/// Could this person, as a member of some squad, act on this statute at this place?
pub(super) fn enforces(w: &World, e: PersonId, sid: StatuteId, place: PlaceId) -> bool {
    let Some(p) = w.get_person(e) else { return false };
    p.jobs.iter().filter_map(|j| squad_ix_of_firm(w, j.firm)).any(|si| { let s = &w.polity.squads[si]; covers(w, s, sid) && writ_at(w, s, place) })
}

/// Is there anyone on any payroll who could be brought to act on this statute here?
pub(super) fn anyone_enforces(w: &World, sid: StatuteId, place: PlaceId) -> bool {
    w.polity.squads.iter().enumerate().any(|(i, s)| writ_at(w, s, place) && covers(w, s, sid) && staff(w, i).next().is_some())
}

/// The squad (by index) a person is on duty for just now, if they are: out on patrol, walking to a post, or at
/// work at the squad's engagement (at the watch-house, say).
pub(super) fn duty_squad(w: &World, p: PersonId) -> Option<usize> {
    let per = w.get_person(p)?;
    if !per.present || per.jailed_until.is_some() || per.jobs.is_empty() { return None; }
    let job_squad = |i: usize| per.jobs.get(i).and_then(|e| squad_ix_of_firm(w, e.firm));
    match per.activity {
        Activity::Patrol => w.shift_at(p, w.slot).and_then(|(i, _)| job_squad(i)).or_else(|| squad_ix_of(w, p)),
        Activity::Work(i) => job_squad(i as usize),
        Activity::Travel => match per.next.as_ref().map(|n| n.activity) {
            Some(Activity::Patrol) => squad_ix_of(w, p),
            Some(Activity::Work(i)) => job_squad(i as usize),
            _ => None,
        },
        _ => None,
    }
}

/// Enforcers whose squad's writ runs at `place` and who stand there on duty now. Bounded by those at the place.
pub fn on_duty_at(w: &World, place: PlaceId) -> Vec<PersonId> {
    let mut out: Vec<PersonId> = w.people_at(place).iter().copied().filter(|e| duty_squad(w, *e).is_some_and(|si| writ_at(w, &w.polity.squads[si], place))).collect();
    out.sort_unstable();
    out
}

// ------------------------------------------------------------- shifts

/// The terms a watch offers its next hand (see `enforce::shift_terms`).
pub(super) fn shift_terms(w: &World, firm: FirmId) -> Option<Terms> {
    let si = squad_ix_of_firm(w, firm)?;
    let n = w.firms.get(firm.ix()).map(|f| f.staff.len()).unwrap_or(0);
    let (from_h, _) = w.work_hours();
    let base = (from_h * SLOTS_PER_HOUR as f32).round() as u32 % SLOTS_PER_DAY;
    let third = SLOTS_PER_DAY / 3;
    let which = match w.polity.squads[si].def.shift {
        Shift::Day => 0,
        Shift::Evening => 1,
        Shift::Night => 2,
        Shift::Split => (n % 2) as u32,
    };
    let from = (base + which * third) % SLOTS_PER_DAY;
    let rest = (w.codex.culture.rest_days.first().copied().unwrap_or(0) as usize + n) % DAYS_PER_WEEK as usize;
    Some(Terms::Standing { days: Terms::ALL_DAYS & !(1u8 << rest), from: from as u8, slots: third as u8 })
}

// ------------------------------------------------------------- postings

/// Where an enforcer on shift should stand (see `enforce::post_for`).
pub(super) fn post_for(w: &mut World, e: PersonId) -> Option<PlaceId> {
    let per = w.get_person(e)?;
    if !per.present || per.jailed_until.is_some() { return None; }
    let slot = w.slot;
    let Some((job, ends)) = w.shift_at(e, slot) else {
        w.persons[e.ix()].legal.post = None;
        return None;
    };
    let si = squad_ix_of_firm(w, per.jobs[job].firm)?;
    if let Some(post) = per.legal.post {
        if slot < per.legal.post_until && post.ix() < w.places.len() && writ_at(w, &w.polity.squads[si], post) { return Some(post); }
    }
    instruments::refresh(w, false);
    let sid = w.polity.squads[si].id;
    let since = slot.saturating_sub(2 * SLOTS_PER_DAY);
    // A handful of the squad's posts, chosen at random, and wherever trouble or orders call: a bounded choice.
    let all = w.enforce.cache.posts.get(si).cloned().unwrap_or_default();
    let mut cands: Vec<PlaceId> = Vec::new();
    for d in w.enforce.directed.iter().filter(|d| d.squad == sid && d.until > slot) { cands.push(d.place); }
    for (pl, s) in w.enforce.hot.iter().rev().take(8) { if *s >= since && writ_at(w, &w.polity.squads[si], *pl) && !cands.contains(pl) { cands.push(*pl); } }
    for _ in 0..10.min(all.len()) { let pl = all[w.rng.index(all.len())]; if !cands.contains(&pl) { cands.push(pl); } }
    let mut weights = Vec::with_capacity(cands.len());
    let mut total = 0.0;
    for &pl in &cands {
        let crowd = w.people_at(pl).len().min(40) as f32;
        let reports = w.enforce.hot.iter().filter(|(h, s)| *h == pl && *s >= since).count() as f32;
        let ordered = w.enforce.directed.iter().any(|d| d.squad == sid && d.place == pl && d.until > slot);
        let checkpoint = instruments::marked(w, pl, CHECKPOINT);
        let disorder = super::detect::disorder_of(w, w.jur_of_place(pl));
        let fellows = w.enforce.cover.get(pl.ix()).copied().unwrap_or(0) as f32;
        let pull = 1.0 + 0.3 * crowd + 3.0 * reports + 8.0 * disorder + if ordered { 40.0 } else { 0.0 } + if checkpoint { 6.0 } else { 0.0 };
        let wt = pull / (1.0 + 2.0 * fellows);
        weights.push(wt);
        total += wt;
    }
    let post = if cands.is_empty() || total <= 0.0 {
        let firm = w.polity.squads[si].firm;
        w.firms.get(firm.ix()).and_then(|f| f.sites.first()).and_then(|b| w.buildings.get(b.ix())).map(|b| b.place).unwrap_or(w.map.heart)
    } else {
        let mut r = w.rng.f32() * total;
        let mut chosen = cands[cands.len() - 1];
        for (i, wt) in weights.iter().enumerate() {
            if r < *wt { chosen = cands[i]; break; }
            r -= wt;
        }
        chosen
    };
    let until = ends.min(slot + 2 * SLOTS_PER_HOUR);
    if let Some(c) = w.enforce.cover.get_mut(post.ix()) { *c = c.saturating_add(1); }
    let p = &mut w.persons[e.ix()].legal;
    p.post = Some(post);
    p.post_until = until;
    Some(post)
}

/// Once an hour: count where the watch stands (`EnforceState::cover`, each district's `Local::watch`); those
/// around a watchman on duty feel steadier, and in a home, intruded upon; those under a watch-post feel watched.
/// Bounded by the enforcers and a few dozen people at each of their places.
pub(super) fn hourly(w: &mut World) {
    let n_places = w.places.len();
    w.enforce.cover.clear();
    w.enforce.cover.resize(n_places, 0);
    let n_jur = w.polity.jurisdictions.len();
    if w.enforce.local.len() < n_jur { w.enforce.local.resize(n_jur, Default::default()); }
    for l in w.enforce.local.iter_mut() { l.watch = 0; }
    let mut spots: Vec<PlaceId> = Vec::new();
    for si in 0..w.polity.squads.len() {
        if w.polity.squads[si].disbanded { continue; }
        let on: Vec<PersonId> = staff(w, si).filter(|e| duty_squad(w, *e).is_some()).collect();
        for e in on {
            let loc = w.person(e).loc;
            if let Some(c) = w.enforce.cover.get_mut(loc.ix()) { *c = c.saturating_add(1); }
            let j = w.jur_of_place(loc);
            if let Some(l) = w.enforce.local.get_mut(j.ix()) { l.watch = l.watch.saturating_add(1); }
            if w.person(e).travel.is_none() && !spots.contains(&loc) { spots.push(loc); }
        }
    }
    for &pl in &spots {
        let private = !w.place(pl).public;
        let here: Vec<PersonId> = w.people_at(pl).iter().copied().take(40).collect();
        for q in here {
            if duty_squad(w, q).is_some() { continue; }
            let f = &mut w.person_mut(q).felt;
            f.disorder -= 0.04;
            if private { f.watched += 0.25; }
        }
    }
    let posts = w.enforce.cache.watchposts.clone();
    instruments::watchposts_felt(w, &posts);
}

// ------------------------------------------------- incentives and oversight

/// What a day at the squad's engagement pays this person (their wage times the stint's hours); the going day's wage
/// if they have none there.
pub(super) fn daily_pay(w: &World, e: PersonId, firm: FirmId) -> f32 {
    w.get_person(e).and_then(|p| p.job_at(firm)).map(|j| j.wage * j.terms.hours().1 as f32 / SLOTS_PER_HOUR as f32).filter(|x| *x > 0.0).unwrap_or_else(|| w.day_wage())
}
/// What a day in the state's service pays an official: their best-paid engagement with an agency.
pub(super) fn official_pay(w: &World, e: PersonId) -> f32 {
    let Some(p) = w.get_person(e) else { return 0.0 };
    p.jobs.iter().filter(|j| w.firms.get(j.firm.ix()).is_some_and(|f| f.is_agency())).map(|j| j.wage * j.terms.hours().1 as f32 / SLOTS_PER_HOUR as f32).fold(0.0, f32::max)
}

/// Coins this enforcer personally gains by bringing a conviction carrying `fine`: the bounty, their share of the
/// fine, and one step out of a quota shortfall.
pub(super) fn incentive(w: &World, si: usize, e: PersonId, fine: f32) -> f32 {
    let d = &w.polity.squads[si].def;
    let relief = if d.quota_per_week > 0.0 && (w.person(e).legal.cases_week as f32) < d.quota_per_week { d.quota_penalty.max(0.0) } else { 0.0 };
    d.bounty.max(0.0) + d.fine_share.clamp(0.0, 1.0) * fine.max(0.0) + relief
}

/// What being caught looking away costs: docked pay now and a step toward dismissal - some four days' pay.
pub(super) fn dereliction_cost(w: &World, si: usize, e: PersonId) -> f32 { 4.0 * daily_pay(w, e, w.polity.squads[si].firm) }

/// The chance a commander notices what one of the squad does or fails to do: something, if the office is filled.
/// The office named, or - once it is abolished - whoever now holds command (`Polity::commanding_office`).
fn command_watch(w: &World, jur: JurId, office: &str) -> f32 {
    let Some(o) = w.polity.commanding_office(jur, office) else { return 0.0 };
    match w.polity.office(o).holder {
        Some(Actor::Player) => 0.15,
        Some(Actor::Person(c)) if w.get_person(c).is_some_and(|p| p.present) => 0.2,
        _ => 0.0,
    }
}

/// The chance inspectors of `jur` (and above) come to know of what an official of it does: how many there are for
/// the officials they watch, sharpened by `Capability::Watching`. Reckoned each morning into the cache.
pub(super) fn inspection_reach(w: &World, jur: JurId) -> f32 {
    let n = super::inspectors_of(w, jur).len() as f32;
    if n <= 0.0 { return 0.0; }
    let officials: usize = w.polity.agencies.iter().filter(|a| !a.dissolved && !a.def.has_task(|t| matches!(t, Task::Inspect))).filter_map(|a| w.firms.get(a.firm.ix())).map(|f| f.staff.len()).sum::<usize>()
        + w.polity.offices.iter().filter(|o| !o.abolished && o.holder.is_some()).count()
        + w.polity.bodies.iter().filter(|b| !b.abolished).map(|b| b.seats.len()).sum::<usize>();
    (1.0 - (-3.0 * n / officials.max(1) as f32 * instruments::watching(w)).exp()).clamp(0.0, 0.9)
}

/// See `enforce::supervision`.
pub(super) fn supervision(w: &World, official: PersonId, jur: JurId) -> f32 {
    let p_insp = w.enforce.cache.inspected.get(jur.ix()).copied().unwrap_or_else(|| inspection_reach(w, jur));
    let mut p_cmd: f32 = 0.0;
    if let Some(p) = w.get_person(official) {
        for e in &p.jobs {
            if let Some(si) = squad_ix_of_firm(w, e.firm) { let s = &w.polity.squads[si]; p_cmd = p_cmd.max(command_watch(w, s.jur, &s.def.commander)); }
            if let Some(a) = w.polity.agency_of(e.firm) { p_cmd = p_cmd.max(command_watch(w, a.jur, &a.def.head)); }
        }
    }
    1.0 - (1.0 - p_cmd) * (1.0 - p_insp)
}

/// A superior noticed the enforcer let an offence pass: two days' pay is docked to the treasury, and the third
/// such reprimand costs them their place.
pub(super) fn reprimand(w: &mut World, e: PersonId, si: usize) {
    let (jur, firm, source, name) = { let s = &w.polity.squads[si]; (s.jur, s.firm, s.created_by, s.def.name.clone()) };
    let docked = 2.0 * daily_pay(w, e, firm);
    let hid = w.person(e).household;
    let took = law::treasury_collect(w, jur, Owner::Household(hid), docked, source);
    let p = w.person_mut(e);
    p.felt.punished += took;
    p.legal.reprimands += 1;
    let strikes = p.legal.reprimands;
    w.note(e, "work", format!("Reprimanded for looking the other way, and docked {took:.1} coins."));
    if strikes >= 3 {
        w.person_mut(e).legal.reprimands = 0;
        w.note(e, "work", format!("Dismissed from the {name} for neglect of duty."));
        economy::leave_engagement(w, e, firm, "dismissed for neglect of duty");
    }
}

/// An official found out: dismissed from every engagement with the state.
pub(super) fn dismiss(w: &mut World, e: PersonId, why: &str) {
    let firms: Vec<FirmId> = w.get_person(e).map(|p| p.jobs.iter().filter(|j| w.firms.get(j.firm.ix()).is_some_and(|f| f.is_agency())).map(|j| j.firm).collect()).unwrap_or_default();
    for f in firms { economy::leave_engagement(w, e, f, why); }
    if let Some(p) = w.persons.get_mut(e.ix()) { p.legal.bonus_due = 0.0; p.legal.post = None; p.legal.exposed += 1; }
}

// ------------------------------------------------------------ the morning

/// Settle the parts of the pay scheme that depend on results, and let go anyone the squad's rule no longer allows
/// to serve. Each morning: bounties and fine shares earned since the last settlement, paid from the squad's
/// treasury as far as it can. On the first day of the week: pay docked for each conviction short of the quota, and
/// the tally starts again. Bounded by squads and their staff.
pub(super) fn morning(w: &mut World) {
    let day = w.day();
    let weekly = w.weekday() == 0 && day > 0;
    for si in 0..w.polity.squads.len() {
        let (jur, firm, source, quota, penalty, disbanded, elig, name) = { let s = &w.polity.squads[si]; (s.jur, s.firm, s.created_by, s.def.quota_per_week, s.def.quota_penalty, s.disbanded, s.def.eligibility.clone(), s.def.name.clone()) };
        if disbanded { continue; }
        let members = w.firms.get(firm.ix()).map(|f| f.staff.clone()).unwrap_or_default();
        for e in members {
            if !w.get_person(e).is_some_and(|p| p.present) { continue; }
            if !scope::person_bool(w, &elig, e, true) {
                w.note(e, "work", format!("No longer allowed to serve in the {name}."));
                economy::leave_engagement(w, e, firm, "no longer eligible");
                continue;
            }
            let due = w.person(e).legal.bonus_due;
            if due > 0.01 {
                let got = law::pay_income(w, Owner::State(jur), e, due, IncomeKind::Wage);
                if got > 0.0 {
                    w.polity.jurisdictions[jur.ix()].spending_today += got;
                    if let Some(st) = source.and_then(|s| w.statute_mut(s)) { st.stats.paid_out += got; }
                    w.note(e, "money", format!("Paid {got:.1} coins for the cases I brought."));
                }
                w.person_mut(e).legal.bonus_due = (due - got).max(0.0);
                if got + 0.01 < due {
                    law::treasury_shortfall(w, jur, due - got);
                    let p = w.person_mut(e);
                    p.trust = (p.trust - 0.02).max(0.0);
                    w.note(e, "money", "The treasury could not pay all I was owed for my cases.");
                }
            }
            if !weekly { continue; }
            let (cases, served, hid) = { let p = w.person(e); (p.legal.cases_week, p.job_at(firm).is_some_and(|j| j.since <= day - DAYS_PER_WEEK as i32), p.household) };
            let short = (quota - cases as f32).max(0.0);
            if served && penalty > 0.0 && short > 0.0 {
                let cap = 5.0 * daily_pay(w, e, firm);
                let took = law::treasury_collect(w, jur, Owner::Household(hid), (short * penalty).min(cap), source);
                w.person_mut(e).felt.punished += took;
                w.note(e, "money", format!("Docked {took:.1} coins for bringing {cases} cases against a quota of {quota:.0}."));
            }
            w.person_mut(e).legal.cases_week = 0;
        }
    }
}

// ------------------------------------------------------------- force

/// See `enforce::force_of`.
pub(super) fn force_of(w: &World, e: PersonId) -> f32 {
    let Some(per) = w.get_person(e) else { return 0.0 };
    if !per.present || per.jailed_until.is_some() { return 0.0; }
    let body = (crate::life::want_now(w, e, Want::Health) / 100.0).clamp(0.3, 1.0);
    let si = squad_ix_of(w, e);
    let armed = si.is_some_and(|i| w.polity.squads[i].def.armed);
    let base = if armed { 2.0 + 0.5 * w.codex.level(Capability::Arms) as f32 } else if si.is_some() { 1.25 } else { 1.0 };
    // Arms and armour to hand: the best thing the household holds, or the squad's armoury has one of for each.
    let hh = w.hh_of(e);
    let mut kit: f32 = 1.0;
    for (g, f) in &w.enforce.cache.might_goods {
        if hh.has(*g) >= 1.0 { kit = kit.max(*f); }
        if let Some(i) = si {
            let firm = &w.firms[w.polity.squads[i].firm.ix()];
            if firm.stock.get(g.ix()).copied().unwrap_or(0.0) >= firm.staff.len().max(1) as f32 { kit = kit.max(*f); }
        }
    }
    base * kit * body * per.might(w.slot)
}
