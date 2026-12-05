//! The chain from an offence to its consequence. Every link is a person: a witness who notices or does not, who
//! tells or keeps quiet; a watchman who acts or looks away, who takes a bribe or refuses it; and (in `court`)
//! whoever sits in judgment. Nothing here says what a law results in; it only asks each person in turn.
use super::{bribe, court, detect, instruments, punish, units, Offence, Trail};
use crate::codex::Capability;
use crate::statute::*;
use crate::types::*;
use crate::{decide, law, scope};
use serde::{Deserialize, Serialize};

/// An offence on its way through the chain.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Case {
    pub offence: Offence,
    /// The townsperson who told the watch, if one did (they are owed any informer's reward).
    #[serde(default)]
    pub informer: Option<PersonId>,
    /// When it happened.
    pub slot: u32,
    /// When word of it reaches the watch.
    #[serde(default)]
    pub due: u32,
    /// Brought by an enforcer against someone who had done nothing.
    #[serde(default)]
    pub baseless: bool,
    /// Enforcers who have looked at it and let it pass.
    #[serde(default)]
    pub declined: Vec<PersonId>,
    /// The firm whose conduct it was, if a firm's (its till, stock and premises answer first).
    #[serde(default)]
    pub firm: Option<FirmId>,
    /// Reported by the one wronged, who does not know who did it: the watch must first find out, by asking those
    /// who may have seen the offender about (these). None for a case brought against a known offender.
    #[serde(default)]
    pub inquiry: Option<Vec<PersonId>>,
}
impl Case {
    pub fn new(offence: Offence, slot: u32) -> Case { Case { offence, informer: None, slot, due: slot, baseless: false, declined: Vec::new(), firm: None, inquiry: None } }
}

/// A charge waiting for a court that cannot sit yet (`court::can_sit`): the accused held meanwhile if the law lets
/// them be, else free until called.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Docketed {
    pub case: Case,
    /// The enforcer who brought it.
    pub enforcer: PersonId,
    /// When it was put off.
    pub since: u32,
    /// Held in the lock-up until it is heard (or `REMAND_DAYS` pass).
    pub remanded: bool,
}

/// A wrong done to a household (or a firm) behind its back, which nobody told the watch of then: the household
/// finds out when one of it next comes to where it was done (home, for a house or a purse; the premises, for a
/// shop), and then decides whether to go to the watch.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Loss {
    pub case: Case,
    /// The household that bears it, and where they will find it out.
    pub household: HouseholdId,
    pub at: PlaceId,
    /// Those who may have seen the offender about, with no one asking them yet.
    #[serde(default)]
    pub seen: Vec<PersonId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome { Ignored, Bribed, Acquitted, Convicted, Adjourned }

/// The most days someone may be held for a court that cannot sit; after that they go free until called.
const REMAND_DAYS: f32 = 7.0;
/// Days a case may wait for a court before it lapses.
const DOCKET_DAYS: u32 = 28;
/// The most charges waiting at once, and losses waiting to be found.
const DOCKET_CAP: usize = 400;
const LOSSES_CAP: usize = 300;
/// Days a loss can lie unfound before nobody can say when it happened.
const LOSS_DAYS: u32 = 3;

/// How deep the chain may call itself (a bribe reported inside a case, a duty to inform kept or broken).
const MAX_DEPTH: u8 = 3;

/// What the offender stands to lose if convicted, in coins.
pub(super) fn severity_of(w: &World, o: &Offence) -> f32 {
    decide::sanction_cost(w, o.offender, &o.sanction, o.fine.max(0.0)) + if o.sanction.confiscate { o.stake.max(0.0) } else { 0.0 }
}

pub(super) fn heat(w: &mut World, place: PlaceId) {
    let now = w.slot;
    let hot = &mut w.enforce.hot;
    hot.push((place, now));
    if hot.len() > 64 { hot.remove(0); }
}

/// How long word of an offence takes to reach the watch from here: the walk to where the squad keeps itself, cut by
/// how fast word travels in the town (`Capability::Word`). At least a slot.
fn delay(w: &World, place: PlaceId) -> u32 {
    let base = super::lockup_of(w, w.jur_of_place(place)).unwrap_or(w.map.heart);
    let word = 1.0 + 0.5 * w.codex.level(Capability::Word) as f32;
    ((w.travel_slots(place, base) as f32 / word).round() as u32).max(1)
}

/// Morning: let go of what can no longer be found, and reports nobody came for.
pub(super) fn forget(w: &mut World) {
    let (day, now) = (w.day(), w.slot);
    w.enforce.latent.retain(|c| {
        let d = (c.slot / SLOTS_PER_DAY) as i32;
        match c.offence.trail { Trail::Private => day - d <= instruments::MEMORY_DAYS, _ => d == day }
    });
    w.enforce.hot.retain(|(_, s)| now.saturating_sub(*s) <= 3 * SLOTS_PER_DAY);
    w.enforce.pending.retain(|c| now.saturating_sub(c.slot) <= SLOTS_PER_DAY);
}

/// See `enforce::report_offence`. `firm`: the firm whose conduct it was.
pub(super) fn report_offence(w: &mut World, off: Offence, firm: Option<FirmId>) -> bool {
    if off.offender.ix() >= w.persons.len() || !w.person(off.offender).present || off.place.ix() >= w.places.len() { return false; }
    let Some(st) = w.statute(off.statute) else { return false };
    if !st.clause_binds(off.clause) { return false; }
    instruments::refresh(w, false);
    w.enforce.today.offences += 1;
    if let Some(s) = w.statute_mut(off.statute) { s.stats.offences += 1; s.stats.today_offences += 1; }
    let jur_here = w.jur_of_place(off.place);
    // A wrong with a victim is known to the district whether or not anyone saw who did it.
    let wronged = off.victim.filter(|v| v.ix() < w.persons.len() && *v != off.offender);
    if let Some(l) = detect::local_mut(w, jur_here) { l.offences += 1; l.thefts += wronged.is_some() as u32; }
    if let Some(v) = wronged { w.person_mut(v).felt.victimized += off.stake.max(off.gain).max(0.0); }
    // The offender knows what they did; the one wronged knows it was done to them.
    crate::life::broke(w, off.offender, off.statute);
    if let Some(v) = wronged { crate::life::saw(w, v, off.statute); }
    if w.enforce.depth >= MAX_DEPTH { return false; }
    let (offender, sid, place, trail, victim) = (off.offender, off.statute, off.place, off.trail, off.victim);
    let mut case = Case::new(off, w.slot);
    case.firm = firm;

    // Who noticed: each pair of eyes in a position to, by its own chance.
    let offset = w.rng.index(1 << 16);
    let eyes = detect::eyes(w, offender, place, trail, victim, offset);
    let mut noticed: Vec<detect::Eye> = Vec::new();
    for e in eyes { if w.rng.chance(e.p) { noticed.push(e); } }
    let post_saw = trail == Trail::Seen && instruments::marked(w, place, instruments::WATCHPOST) && w.rng.chance(instruments::post_notices(w) * detect::scene(w, offender, place, victim).min(1.0));
    // Townspeople who saw it know it was done (a watchman on duty sees offences because his post takes him to them:
    // what he sees there is the job's, not the town's).
    for e in &noticed { if Some(e.who) != wronged && e.duty.is_none() { crate::life::saw(w, e.who, sid); } }
    if !noticed.is_empty() || post_saw {
        w.enforce.today.noticed += 1;
        if let Some(l) = detect::local_mut(w, jur_here) { l.noticed += 1; }
    }
    // Whoever sees a rule broken in the open sees a little disorder - more if someone was wronged by it, none if
    // they think the rule itself the wrong.
    if trail == Trail::Seen {
        let weight = if victim.is_some() { 1.0 } else { 0.5 };
        for e in noticed.iter().filter(|e| e.duty.is_none()) {
            let d = weight * (0.5 + 0.5 * decide::opinion(w, e.who, sid)).max(0.0);
            w.person_mut(e.who).felt.disorder += d;
        }
    }
    // With no one on any payroll whose business this is, there is nobody to stop it and nobody to tell.
    if !units::anyone_enforces(w, sid, place) {
        instruments::remember(w, case);
        return false;
    }
    w.enforce.depth += 1;
    let stopped = run(w, case, noticed, post_saw);
    w.enforce.depth -= 1;
    stopped
}

fn run(w: &mut World, mut case: Case, noticed: Vec<detect::Eye>, post_saw: bool) -> bool {
    let (offender, sid, place, trail) = (case.offence.offender, case.offence.statute, case.offence.place, case.offence.trail);
    // Watchmen standing there see it for themselves.
    let spot: Vec<PersonId> = noticed.iter().filter(|e| e.duty.is_some_and(|si| units::covers(w, &w.polity.squads[si], sid))).map(|e| e.who).take(3).collect();
    for e in spot {
        match act_on(w, e, &case) {
            Outcome::Ignored => case.declined.push(e),
            Outcome::Bribed => return false,
            Outcome::Acquitted | Outcome::Convicted | Outcome::Adjourned => {
                heat(w, place);
                w.enforce.today.stopped += 1;
                return true;
            }
        }
    }
    if trail == Trail::Paper {
        // Nobody sees it done. A clerk may find the hole in the books, and then has an offence in front of them like
        // any other official; what they find goes to the watch as a summons and is settled there and then.
        if find_in_books(w, &case) {
            if let Some(st) = w.statute_mut(sid) { st.stats.reported += 1; }
            w.enforce.today.reports += 1;
            w.enforce.today.noticed += 1;
            return summon(w, case);
        }
        return false;
    }
    // Otherwise it rests on someone telling the watch.
    match find_reporter(w, &case, &noticed) {
        Some(informer) => {
            if let Some(st) = w.statute_mut(sid) { st.stats.reported += 1; }
            w.enforce.today.reports += 1;
            case.informer = informer;
            case.due = w.slot + delay(w, place);
            heat(w, place);
            w.enforce.pending.push(case);
        }
        None if post_saw => {
            if let Some(st) = w.statute_mut(sid) { st.stats.reported += 1; }
            w.enforce.today.reports += 1;
            case.due = w.slot + delay(w, place);
            heat(w, place);
            w.enforce.pending.push(case);
        }
        None => {
            let _ = offender;
            unseen_loss(w, &case, &noticed);
            instruments::remember(w, case);
        }
    }
    false
}

/// Nobody told of a wrong with a victim: if the victim did not see it done, the loss waits to be found
/// (`discover`). Bounded by `LOSSES_CAP`.
fn unseen_loss(w: &mut World, case: &Case, noticed: &[detect::Eye]) {
    let o = &case.offence;
    let Some(v) = o.victim.filter(|v| *v != o.offender && v.ix() < w.persons.len()) else { return };
    if noticed.iter().any(|e| e.who == v) || o.stake.max(o.gain) <= 0.0 { return; }
    let household = w.person(v).household;
    // A house robbed is found so at home, a shop's stock short on its premises; a purse lifted in a crowd is missed
    // at home.
    let home = w.home_place_of(household);
    let premises = w.firms.iter().any(|f| f.open && f.manager == Some(v) && f.sites.iter().any(|b| w.buildings.get(b.ix()).is_some_and(|x| x.place == o.place)));
    let at = if home == Some(o.place) || premises { o.place } else { home.unwrap_or(o.place) };
    // Who could tell the watch something, if asked: those who noticed it and said nothing then, and those who may
    // have marked the offender about.
    let mut seen: Vec<PersonId> = noticed.iter().filter(|e| e.duty.is_none() && e.who != o.offender).map(|e| e.who).collect();
    let offset = w.rng.index(1 << 16);
    for (q, p) in detect::seen_near(w, o.offender, o.place, offset) {
        if !seen.contains(&q) && w.rng.chance(p) { seen.push(q); }
    }
    seen.truncate(8);
    if w.enforce.losses.len() >= LOSSES_CAP { w.enforce.losses.remove(0); }
    w.enforce.losses.push(Loss { case: case.clone(), household, at, seen });
}

/// Each slot: losses found by whoever of the household (or the one wronged) is now where it was done. Each who
/// finds one decides, as any witness does, whether to go to the watch - with what was lost counted for them and,
/// not knowing who did it, caring for the offender as for any stranger (`decide::would_report_unknown`). Told, the
/// watch has an inquiry on its hands (`resolve_pending`). Bounded by the losses waiting and eight of each household.
pub(super) fn discover(w: &mut World) {
    let now = w.slot;
    let losses = std::mem::take(&mut w.enforce.losses);
    let mut keep = Vec::new();
    for loss in losses {
        if now.saturating_sub(loss.case.slot) > LOSS_DAYS * SLOTS_PER_DAY { continue; }
        let victim = loss.case.offence.victim;
        let finder = w.get_household(loss.household).and_then(|h| h.members.iter().take(8).copied().find(|m| {
            w.get_person(*m).is_some_and(|p| p.present && p.loc == loss.at && p.jailed_until.is_none() && (Some(*m) == victim || p.age_on(w.day()) >= ADULT_AGE))
        }));
        let Some(d) = finder else { keep.push(loss); continue };
        found_loss(w, d, loss);
    }
    keep.append(&mut w.enforce.losses);
    w.enforce.losses = keep;
}

fn found_loss(w: &mut World, d: PersonId, loss: Loss) {
    let o = &loss.case.offence;
    let (sid, place) = (o.statute, o.place);
    w.enforce.today.discovered += 1;
    let lost = o.stake.max(o.gain).max(0.0);
    let severity = severity_of(w, o);
    let reward = instruments::informer_reward(w, place, o.fine);
    let what = if loss.at == place { "we had been robbed" } else { "a purse had been lifted" };
    // Nobody whose business it is: nobody to tell.
    let tells = units::anyone_enforces(w, sid, place) && decide::would_report_unknown(w, d, sid, reward + lost, severity);
    if !tells {
        w.note(d, "crime", format!("Found that {what} ({lost:.1} coins' worth). Did not go to the watch."));
        return;
    }
    w.note(d, "crime", format!("Found that {what} ({lost:.1} coins' worth), and went to the watch."));
    if let Some(st) = w.statute_mut(sid) { st.stats.reported += 1; }
    w.enforce.today.reports += 1;
    let mut case = loss.case;
    case.informer = Some(d);
    case.inquiry = Some(loss.seen);
    // The inquiry is the watch's: they come when they can (as for any report), a day from now at most.
    case.slot = w.slot;
    case.due = w.slot + delay(w, place);
    heat(w, place);
    w.enforce.pending.push(case);
}

/// The watch asks after a loss reported by the one who bore it: those who may have seen the offender are asked in
/// turn, each deciding as any witness does whether to name them. True if someone does (the case then stands
/// against the offender, with them as the informer); else the inquiry comes to nothing.
fn inquire(w: &mut World, case: &mut Case) -> bool {
    let Some(seen) = case.inquiry.take() else { return true };
    let o = &case.offence;
    let (offender, sid) = (o.offender, o.statute);
    let severity = severity_of(w, o);
    let reward = instruments::informer_reward(w, o.place, o.fine);
    let loss = o.stake.max(o.gain).max(0.0);
    let victim = o.victim;
    for q in seen {
        if !w.get_person(q).is_some_and(|p| p.present) || q == offender { continue; }
        let for_victim = victim.map_or(0.0, |v| decide::regard(w, q, v) * loss);
        if decide::would_report(w, q, offender, sid, reward + for_victim, severity) {
            case.informer = Some(q);
            return true;
        }
    }
    w.enforce.today.unsolved += 1;
    if let Some(v) = victim.filter(|v| w.get_person(*v).is_some_and(|p| p.present)) {
        w.note(v, "crime", "The watch asked about; nobody could say who robbed us.".to_string());
    }
    false
}

/// A paper offence: does a clerk find it in the books, and once found, bring it forward?
fn find_in_books(w: &mut World, case: &Case) -> bool {
    let o = &case.offence;
    let (offender, sid) = (o.offender, o.statute);
    let Some(jur) = w.statute(sid).map(|s| s.jur) else { return false };
    let clerks: Vec<PersonId> = super::clerks_of(w, jur).into_iter().filter(|c| *c != offender).collect();
    if clerks.is_empty() { return false; }
    let p = (detect::paper_chance(w, jur, detect::register_of(w, sid, o.clause)) * o.exposure.max(0.0)).min(0.95);
    if !w.rng.chance(p) { return false; }
    let clerk = clerks[w.rng.index(clerks.len())];
    let severity = severity_of(w, o);
    // The one who keeps the books may be bought like anyone in office.
    if bribe::offer(w, offender, clerk, severity, Some(sid), "a hole in the books").bought() { return false; }
    let p_sup = detect::clerk_supervision(w, clerk, jur);
    let derel = 4.0 * units::official_pay(w, clerk).max(0.5 * w.day_wage());
    if decide::would_enforce(w, clerk, offender, sid, 0.0, p_sup, derel, severity) {
        let name = w.person(offender).full_name();
        w.note(clerk, "work", format!("Found in the books that {name} had been {}, and reported it.", o.what));
        return true;
    }
    if let Some(st) = w.statute_mut(sid) { st.stats.ignored += 1; }
    w.enforce.today.ignored += 1;
    // A clerk who leaves a hole in the books alone is sometimes found out, like a watchman who looks away.
    if w.rng.chance(p_sup) {
        let docked = 2.0 * units::official_pay(w, clerk);
        let hid = w.person(clerk).household;
        let took = law::treasury_collect(w, jur, Owner::Household(hid), docked, None);
        let p = w.person_mut(clerk);
        p.felt.punished += took;
        p.legal.reprimands += 1;
        w.note(clerk, "work", format!("Reprimanded for leaving a hole in the books, and docked {took:.1} coins."));
    }
    false
}

/// A case found in the books: whoever of the watch has it on their desk decides on it at once, whatever the hour.
/// Two may look at it; if both let it pass it is dropped. True if it ended in a conviction.
fn summon(w: &mut World, mut case: Case) -> bool {
    let (off, sid, place) = (case.offence.offender, case.offence.statute, case.offence.place);
    for _ in 0..2 {
        // Whoever of them is on duty just now, if any is; otherwise any of them. Not always the same hands: the
        // desk it lands on is a matter of chance.
        let mut desk: Vec<PersonId> = Vec::new();
        let mut on_duty = false;
        for si in units::squads_at(w, place) {
            if !units::covers(w, &w.polity.squads[si], sid) { continue; }
            for e in units::staff(w, si) {
                if e == off || case.declined.contains(&e) || desk.contains(&e) { continue; }
                let duty = units::duty_squad(w, e).is_some();
                if duty && !on_duty { desk.clear(); on_duty = true; }
                if duty == on_duty { desk.push(e); }
            }
        }
        if desk.is_empty() { return false; }
        let e = desk[w.rng.index(desk.len())];
        match act_on(w, e, &case) {
            Outcome::Convicted => return true,
            Outcome::Acquitted | Outcome::Bribed | Outcome::Adjourned => return false,
            Outcome::Ignored => case.declined.push(e),
        }
    }
    false
}

/// What staying silent could cost a witness whom the law requires to inform.
fn silence_cost(w: &World, q: PersonId, place: PlaceId) -> (Option<law::Duty>, f32) {
    let Some(d) = law::duty(w, q, Action::Inform) else { return (None, 0.0) };
    let Some(Clause::Conduct(c)) = w.statute(d.statute).and_then(|s| s.clauses.get(d.clause)) else { return (Some(d), 0.0) };
    let fine = scope::person_num(w, &c.sanction.fine, q, 0.0).max(0.0);
    (Some(d), decide::sanction_cost(w, q, &c.sanction, fine) * detect::detection_chance(w, q, d.statute, place, Trail::Private, None))
}

/// Does anyone who noticed tell the watch? `Some(Some(p))` if townsperson `p` does. The one wronged has their own
/// reason to speak (what they lost); then those who noticed, beginning anywhere among them.
fn find_reporter(w: &mut World, case: &Case, noticed: &[detect::Eye]) -> Option<Option<PersonId>> {
    let o = &case.offence;
    let (offender, sid) = (o.offender, o.statute);
    let severity = severity_of(w, o);
    let reward = instruments::informer_reward(w, o.place, o.fine);
    // What was taken from the one wronged: theirs to want back, and their household's, friends' and kin's to want
    // back for them, as far as each cares for them - as a witness weighs the punishment by their care for the one
    // who would bear it.
    let victim = o.victim.filter(|v| *v != offender && v.ix() < w.persons.len());
    let loss = o.stake.max(o.gain).max(0.0);
    let for_victim = |w: &World, q: PersonId| victim.map_or(0.0, |v| decide::regard(w, q, v) * loss);
    if let Some(v) = victim.filter(|v| noticed.iter().any(|e| e.who == *v)) {
        if decide::would_report(w, v, offender, sid, reward + loss, severity) { return Some(Some(v)); }
    }
    let others: Vec<PersonId> = noticed.iter().filter(|e| Some(e.who) != o.victim).map(|e| e.who).collect();
    let n = others.len();
    if n == 0 { return None; }
    let start = w.rng.index(n);
    for k in 0..n.min(12) {
        let q = others[(start + k) % n];
        let (duty, at_risk) = if w.enforce.depth <= 1 { silence_cost(w, q, o.place) } else { (None, 0.0) };
        let tells = decide::would_report(w, q, offender, sid, reward + at_risk + for_victim(w, q), severity);
        if let Some(d) = duty {
            // A duty to inform was either kept or broken here.
            let cost = decide::regard(w, q, offender) * severity;
            law::duty_outcome(w, q, d, tells, cost);
        }
        if tells { return Some(Some(q)); }
    }
    None
}

/// The squad (by index) through which this enforcer could act on this case: one they serve in that covers the
/// statute and whose writ runs where it was done.
fn acting_squad(w: &World, e: PersonId, sid: StatuteId, place: PlaceId) -> Option<usize> {
    let p = w.get_person(e)?;
    p.jobs.iter().filter_map(|j| units::squad_ix_of_firm(w, j.firm)).find(|si| { let s = &w.polity.squads[*si]; units::covers(w, s, sid) && units::writ_at(w, s, place) })
}

/// An enforcer has an offence in front of them - seen, reported, or turned up by a search or a check. They decide
/// whether to act; the accused may try to buy them off; if not, the court hears it and the sentence is carried out.
pub(super) fn act_on(w: &mut World, enforcer: PersonId, case: &Case) -> Outcome {
    let o = &case.offence;
    let (offender, sid, place) = (o.offender, o.statute, o.place);
    let Some(si) = acting_squad(w, enforcer, sid, place) else { return Outcome::Ignored };
    if enforcer == offender || !w.get_person(offender).is_some_and(|p| p.present) { return Outcome::Ignored; }
    let Some(jur) = w.statute(sid).filter(|s| s.clause_binds(o.clause)).map(|s| s.jur) else { return Outcome::Ignored };
    let severity = severity_of(w, o);
    let name = w.person(offender).full_name();
    if !case.baseless {
        let p_sup = units::supervision(w, enforcer, w.polity.squads[si].jur);
        let (incentive, derel) = (units::incentive(w, si, enforcer, o.fine), units::dereliction_cost(w, si, enforcer));
        if !decide::would_enforce(w, enforcer, offender, sid, incentive, p_sup, derel, severity) {
            if let Some(st) = w.statute_mut(sid) { st.stats.ignored += 1; }
            w.enforce.today.ignored += 1;
            w.note(enforcer, "work", format!("Knew of {name} {} and let it pass.", o.what));
            // Looking away is sometimes noticed from above.
            if w.rng.chance(p_sup) { units::reprimand(w, enforcer, si); }
            return Outcome::Ignored;
        }
    }
    let day = w.day();
    w.person_mut(offender).legal.last_charge = Some((sid, day));
    // The accused may try to buy their way out: the charge is worth what the sentence would cost them.
    if bribe::offer(w, offender, enforcer, severity, Some(sid), &o.what).bought() {
        w.note(offender, "crime", format!("Caught {} - and paid to have it forgotten.", o.what));
        return Outcome::Bribed;
    }
    if !court::can_sit(w, jur, offender) {
        adjourn(w, case, enforcer, jur);
        return Outcome::Adjourned;
    }
    try_case(w, case, enforcer, jur, severity, 0.0)
}

/// The court hears a charge an enforcer has brought, and the sentence is carried out (less `served` days already
/// held for it).
fn try_case(w: &mut World, case: &Case, enforcer: PersonId, jur: JurId, severity: f32, served: f32) -> Outcome {
    let o = &case.offence;
    let offender = o.offender;
    let sid = o.statute;
    let name = w.person(offender).full_name();
    if !court::hear(w, case, enforcer, severity) {
        w.enforce.today.acquitted += 1;
        let by = w.person(enforcer).full_name();
        w.note(offender, "law", format!("Charged with {} by {by} of the watch. The court let me go.", o.what));
        w.note(enforcer, "work", format!("Charged {name} with {}; the court would not convict.", o.what));
        if case.baseless { let p = w.person_mut(offender); p.trust = (p.trust - 0.03).max(0.0); }
        return Outcome::Acquitted;
    }
    let mode = w.polity.jur(jur).court.mode.clone();
    let (mut sanction, fine) = court::within_rights(w, jur, &mode, &o.sanction, o.fine);
    if served > 0.0 && sanction.jail_days > 0.0 { sanction.jail_days = (sanction.jail_days - served).max(0.0); }
    let paid = punish::carry_out(w, offender, sid, &sanction, fine, &o.what, Some(enforcer), o.stake, case.baseless, case.firm);
    if let Some(i) = case.informer { pay_informer(w, i, case, paid); }
    Outcome::Convicted
}

/// The court cannot sit (its judge is yet to be appointed, its bench empty): the charge waits for it. The accused is
/// held meanwhile only where the law would let a court give more than a fine for it - the watch may not hold
/// someone untried for what could only cost them a fine, nor where a right in force forbids more than a fine
/// without a court (`court::within_rights` as for no court at all) - and then for `REMAND_DAYS` at most.
fn adjourn(w: &mut World, case: &Case, enforcer: PersonId, jur: JurId) {
    let o = &case.offence;
    w.enforce.today.adjourned += 1;
    let (held, _) = court::within_rights(w, jur, &CourtMode::Summary, &o.sanction, o.fine);
    let remanded = held.jail_days > 0.0 || held.exile || held.execute;
    let name = w.person(o.offender).full_name();
    if remanded {
        super::jail(w, o.offender, REMAND_DAYS, jur);
        w.note(o.offender, "law", format!("Charged with {}, and held until the court can sit.", o.what));
    } else {
        w.note(o.offender, "law", format!("Charged with {}; to answer it when the court can sit.", o.what));
    }
    w.note(enforcer, "work", format!("Charged {name} with {}; it waits for the court.", o.what));
    if w.enforce.docket.len() >= DOCKET_CAP {
        let old = w.enforce.docket.remove(0);
        if old.remanded { super::release(w, old.case.offence.offender, "the charge was let drop"); }
    }
    let since = w.slot;
    w.enforce.docket.push(Docketed { case: case.clone(), enforcer, since, remanded });
}

/// Every hour while charges wait: those whose court can now sit are heard (the remanded brought from the lock-up,
/// their days held counted against any jail given); those that have waited `DOCKET_DAYS` lapse. Bounded by the
/// docket.
pub(super) fn sit(w: &mut World) {
    let now = w.slot;
    let cases = std::mem::take(&mut w.enforce.docket);
    let mut keep = Vec::new();
    for d in cases {
        let off = d.case.offence.offender;
        let jur = w.statute(d.case.offence.statute).map(|s| s.jur);
        let here = w.get_person(off).is_some_and(|p| p.present);
        let lapsed = now.saturating_sub(d.since) > DOCKET_DAYS * SLOTS_PER_DAY;
        let Some(jur) = jur.filter(|_| here && !lapsed) else {
            if here && d.remanded && w.person(off).jailed_until.is_some() { super::release(w, off, "the charge was let drop"); }
            continue;
        };
        if !court::can_sit(w, jur, off) { keep.push(d); continue; }
        let served = if d.remanded && w.person(off).jailed_until.is_some() {
            let days = now.saturating_sub(w.person(off).legal.jailed_since.unwrap_or(now)) as f32 / SLOTS_PER_DAY as f32;
            super::release(w, off, "brought before the court");
            days
        } else { 0.0 };
        let severity = severity_of(w, &d.case.offence);
        w.enforce.depth += 1;
        try_case(w, &d.case, d.enforcer, jur, severity, served);
        w.enforce.depth -= 1;
    }
    keep.append(&mut w.enforce.docket);
    w.enforce.docket = keep;
}

/// The informer's reward: a share of the fine actually paid plus any flat sum, from the treasury that took the fine.
fn pay_informer(w: &mut World, informer: PersonId, case: &Case, paid: f32) {
    let o = &case.offence;
    // To be informed on is to have been watched by one's neighbours.
    w.person_mut(o.offender).felt.watched += 1.0;
    if !w.get_person(informer).is_some_and(|p| p.present) { return; }
    let reward = instruments::informer_reward(w, o.place, paid);
    if reward <= 0.0 { return; }
    let Some(jur) = w.statute(o.statute).map(|s| s.jur) else { return };
    let got = law::pay_income(w, Owner::State(jur), informer, reward, IncomeKind::Other);
    let name = w.person(o.offender).full_name();
    if got > 0.0 {
        w.polity.jurisdictions[jur.ix()].spending_today += got;
        if let Some(st) = w.statute_mut(o.statute) { st.stats.paid_out += got; }
        w.note(informer, "money", format!("Paid {got:.1} coins for telling the watch about {name}."));
    } else {
        law::treasury_shortfall(w, jur, reward);
        let p = w.person_mut(informer);
        p.trust = (p.trust - 0.02).max(0.0);
        w.note(informer, "money", format!("Told the watch about {name}; the reward was promised and not paid."));
    }
}

/// Reports that have reached the watch. Each goes to the enforcer on duty who can reach the accused soonest; if none
/// is on duty it waits (a day at most). Bounded by the cases due and the squads' staff.
pub(super) fn resolve_pending(w: &mut World) {
    let now = w.slot;
    let cases = std::mem::take(&mut w.enforce.pending);
    let mut keep = Vec::new();
    for mut case in cases {
        if case.due > now { keep.push(case); continue; }
        let off = case.offence.offender;
        if now.saturating_sub(case.slot) > SLOTS_PER_DAY || !w.get_person(off).is_some_and(|p| p.present) { continue; }
        let at = w.person(off).loc;
        let to = w.place(at).pos;
        // Nearest as the crow flies (the cheap reckoning; the real journey is the life module's business).
        let mut best: Option<(u32, PersonId)> = None;
        for si in units::squads_at(w, case.offence.place) {
            if !units::covers(w, &w.polity.squads[si], case.offence.statute) { continue; }
            for e in units::staff(w, si) {
                if e == off || case.declined.contains(&e) || units::duty_squad(w, e).is_none() { continue; }
                let from = w.place(w.person(e).loc).pos;
                let d = (from.0 - to.0).unsigned_abs() + (from.1 - to.1).unsigned_abs();
                if best.is_none_or(|(bd, be)| d < bd || (d == bd && e < be)) { best = Some((d, e)); }
            }
        }
        match best {
            None => keep.push(case),
            Some((_, e)) => {
                // A loss reported by the one who bore it: first, who did it?
                if case.inquiry.is_some() && !inquire(w, &mut case) { continue; }
                w.enforce.depth += 1;
                let out = act_on(w, e, &case);
                w.enforce.depth -= 1;
                if out == Outcome::Ignored {
                    case.declined.push(e);
                    if case.declined.len() < 2 { keep.push(case); }
                }
            }
        }
    }
    keep.append(&mut w.enforce.pending);
    w.enforce.pending = keep;
}

// ---------------------------------------------------------- baseless charges
//
// A squad that pays by the conviction, or docks pay for missing a quota, makes a charge worth something to the
// enforcer whether or not anything was done. Nothing below says that such schemes produce false charges. It asks,
// of an enforcer standing among people who have done nothing, the same question `decide::would_enforce` asks of
// one who has seen an offence - is bringing this charge worth it to me? - with conscience and the risk of exposure
// now weighing against acting instead of for it.

fn charge_name(a: Action) -> &'static str {
    match a {
        Action::Buy => "buying what is forbidden", Action::Sell => "selling what is forbidden", Action::Produce => "making what is forbidden",
        Action::Consume => "taking what is forbidden", Action::Practise => "a forbidden practice", Action::Work => "working when forbidden", Action::Employ => "unlawful hiring",
        Action::BeOutside => "being out of doors", Action::Visit => "being where it is forbidden", Action::Protest => "protesting",
        Action::OwnProperty => "unlawful ownership", Action::Emigrate => "trying to leave", Action::Immigrate => "unlawful entry",
        Action::HaveChild => "having a child", Action::Marry => "an unlawful marriage", Action::Divorce => "an unlawful divorce", Action::Steal => "theft", Action::Forage => "foraging",
        Action::Bribe => "offering a bribe", Action::TakeBribe => "taking a bribe", Action::StandForOffice => "standing for office", Action::Petition => "petitioning",
        _ => "breaking the law",
    }
}

/// Every couple of hours, in squads that pay by results, each enforcer on patrol looks at the people around them
/// with their pay in mind. Bounded by the enforcers and a dozen people each.
pub(super) fn consider_charges(w: &mut World) {
    for si in 0..w.polity.squads.len() {
        let pays = { let s = &w.polity.squads[si]; !s.disbanded && (s.def.bounty > 0.0 || s.def.fine_share > 0.0 || (s.def.quota_per_week > 0.0 && s.def.quota_penalty > 0.0)) };
        if !pays { continue; }
        let out: Vec<PersonId> = units::staff(w, si).filter(|e| units::duty_squad(w, *e) == Some(si) && w.person(*e).travel.is_none()).collect();
        for e in out { consider_charge(w, si, e); }
    }
}

fn consider_charge(w: &mut World, si: usize, e: PersonId) {
    let place = w.person(e).loc;
    let day = w.day();
    // Whom would it cost me least to charge? Someone I do not care for, who cannot easily make me regret it.
    let n = w.people_at(place).len();
    if n < 2 { return; }
    let start = w.rng.index(n);
    let here = w.people_at(place);
    let mut target: Option<(f32, PersonId)> = None;
    for k in 0..n.min(12) {
        let q = here[(start + k) % n];
        let per = w.person(q);
        if q == e || per.travel.is_some() || per.jailed_until.is_some() || per.age_on(day) < ADULT_AGE { continue; }
        if per.legal.last_charge.is_some_and(|(_, d)| d == day) || units::duty_squad(w, q).is_some() { continue; }
        let cost = decide::regard(w, e, q) + 0.5 * decide::reprisal(w, q);
        if target.is_none_or(|(c, _)| cost < c) { target = Some((cost, q)); }
    }
    let Some((_, t)) = target else { return };
    // Under which rule would the charge pay best?
    let jur = w.polity.squads[si].jur;
    let exposure = 12.0 * units::daily_pay(w, e, w.polity.squads[si].firm);
    let p_exposed = w.enforce.cache.inspected.get(jur.ix()).copied().unwrap_or(0.0);
    let rules: Vec<(StatuteId, usize)> = w.enforce.cache.chargeable.iter().copied().take(16).collect();
    let mut best: Option<(f32, Offence)> = None;
    for (sid, ci) in rules {
        let Some(st) = w.statute(sid).filter(|s| s.clause_binds(ci)) else { continue };
        let Some(Clause::Conduct(c)) = st.clauses.get(ci) else { continue };
        if !units::covers(w, &w.polity.squads[si], sid) || !law::applies_at(w, sid, place) || !scope::person_bool(w, &c.who, t, true) { continue; }
        let act = Act::new(c.action, place, 0.0);
        let fine = scope::act_num(w, &c.sanction.fine, t, &act, 0.0).max(0.0);
        let severity = decide::sanction_cost(w, t, &c.sanction, fine);
        // The charge pays only if it sticks; a court is less sure than the enforcer's own word.
        let sticks = match w.polity.jur(st.jur).court.mode { CourtMode::Summary => 1.0, _ => 0.5 * court::estimate(w, st.jur, t, sid, severity) };
        let incentive = units::incentive(w, si, e, fine) * sticks;
        let score = decide::frame_score(w, e, t, sid, incentive, p_exposed, exposure, severity);
        if best.as_ref().is_none_or(|(s, _)| score > *s) {
            let what = charge_name(c.action).to_string();
            best = Some((score, Offence { offender: t, statute: sid, clause: ci, place, trail: Trail::Seen, gain: 0.0, stake: 0.0, what, sanction: c.sanction.clone(), fine, victim: None, exposure: 1.0 }));
        }
    }
    let Some((score, off)) = best else { return };
    if !decide::would_frame(w, score) { return; }
    let sid = off.statute;
    let name = w.person(t).full_name();
    w.enforce.today.false_charges += 1;
    w.person_mut(e).legal.false_charges += 1;
    w.note(e, "work", format!("Charged {name} with {}. There was nothing in it, but it counts toward my number.", off.what));
    let mut case = Case::new(off, w.slot);
    case.baseless = true;
    let outcome = act_on(w, e, &case);
    // Inspectors may learn of it; if they act, the charge is undone as far as it can be.
    if bribe::found_out(w, e, jur, Some(sid), 0.0, "bringing a false charge") && outcome == Outcome::Convicted {
        super::release(w, t, "the charge was found to be false");
    }
}
