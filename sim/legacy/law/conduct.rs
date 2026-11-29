//! Bans and duties: what a person may not do, what they must do, and what
//! they decide about it. The decision itself is always `decide::would_break`;
//! what follows a breach is always `enforce::report_offence`.
use super::ctx::*;
use super::index::{ensure, idx};
use super::*;
use crate::decide;
use crate::enforce::{self, Offence, Trail};
use crate::scope;

/// How many remembered occasions a person keeps.
const WISH_CAP: usize = 40;
/// The most one thwarted act adds to `Felt::constrained` (and `Felt::slighted`).
const FELT_CAP: f32 = 12.0;

/// Append to the person's log of things they did or wanted to do. Repeats of
/// the same act within the hour are folded into one entry so that a busy
/// hour does not push a week of other wishes out of the log.
fn remember(w: &mut World, p: PersonId, act: &Act) {
    let (hour, weekday, day) = (w.hour(), w.weekday(), w.day());
    let (place_kind, ward) = { let pl = &w.places[act.place.ix()]; (pl.kind, pl.ward) };
    let value = act.value.max(0.0);
    let wishes = &mut w.persons[p.ix()].wishes;
    if let Some(last) = wishes.last_mut() {
        if last.day == day && last.action == act.action && last.place_kind == place_kind && last.ward == ward && last.good == act.good && (last.hour - hour).abs() < 1.0 {
            last.value += value;
            last.quantity += act.quantity;
            last.price = act.price;
            last.wage = act.wage;
            last.hours_today = act.hours_today;
            return;
        }
    }
    wishes.push(Wish { action: act.action, place_kind, ward, good: act.good, price: act.price, quantity: act.quantity, wage: act.wage, hours_today: act.hours_today, hour, weekday, value, day });
    if wishes.len() > WISH_CAP {
        // Forget an occasion that was worth nothing before one that mattered.
        let cut = wishes.iter().position(|x| x.value <= 0.0).unwrap_or(0);
        wishes.remove(cut);
    }
}

/// How an offence of this kind comes to light: paper for matters of record
/// (hiring, deeds, marriages, births, candidacies, petitions), otherwise seen
/// by whoever is there in a public place, or private behind doors.
pub fn trail_for(w: &World, act: &Act) -> Trail {
    match act.action {
        Action::Employ | Action::OwnProperty | Action::Marry | Action::HaveChild | Action::StandForOffice | Action::Petition => Trail::Paper,
        _ => match w.places.get(act.place.ix()) {
            Some(pl) if pl.kind.public() => Trail::Seen,
            _ => Trail::Private,
        },
    }
}

/// The value of the goods or property an act involves.
fn stake_of(w: &World, act: &Act) -> f32 {
    match act.action {
        Action::OwnProperty => act.property.and_then(|p| w.places.get(p.ix())).map(|p| p.value).unwrap_or(0.0),
        _ => (act.price * act.quantity).max(0.0),
    }
}

fn act_words(w: &World, act: &Act) -> String {
    let good = act.good.map(|g| g.name()).unwrap_or("goods");
    let place = w.places.get(act.place.ix()).map(|p| p.kind.name()).unwrap_or("place");
    match act.action {
        Action::Buy => format!("buying {good}"),
        Action::Sell => format!("selling {good}"),
        Action::Produce => format!("making {good}"),
        Action::Consume => format!("consuming {good}"),
        Action::Work => "working when forbidden".into(),
        Action::Employ => "unlawful hiring".into(),
        Action::BeOutside => "being out of doors".into(),
        Action::Visit => format!("going to the {place}"),
        Action::Protest => "protesting".into(),
        Action::OwnProperty => "unlawful ownership".into(),
        Action::Emigrate => "leaving town".into(),
        Action::Immigrate => "settling in town".into(),
        Action::HaveChild => "having a child".into(),
        Action::Marry => "marrying".into(),
        Action::Steal => "theft".into(),
        Action::Forage => "foraging".into(),
        Action::Bribe => "offering a bribe".into(),
        Action::StandForOffice => "standing for office".into(),
        Action::Petition => "petitioning".into(),
        other => other.name().replace('_', " "),
    }
}

fn duty_words(c: &Conduct) -> String {
    match c.action {
        Action::AttendSchool => "keeping a child out of school".into(),
        Action::HoldJob => "being without work".into(),
        Action::PublicLabor => "shirking public labour".into(),
        Action::Attend => format!("staying away from the {}", if c.place.is_empty() { "appointed place" } else { c.place.as_str() }),
        Action::Vote => "not voting".into(),
        Action::Inform => "keeping silent about an offence".into(),
        other => format!("failing to {}", other.name().replace('_', " ")),
    }
}

/// Does this `Forbid` clause bind this person doing this, here and now?
fn bans<'a>(w: &'a World, r: &Ref, p: PersonId, act: &Act) -> Option<&'a Conduct> {
    if !binds_at(w, r.jur, act.place) { return None; }
    let c = r.conduct(w)?;
    if !person_truth(w, &c.who, p) { return None; }
    if !(is_everyone(&c.when) || scope::act_bool(w, &c.when, p, act, false)) { return None; }
    Some(c)
}

struct Hit {
    r: Ref,
    fine: f32,
    /// What being caught would cost the person, in coins.
    cost: f32,
    p_detect: f32,
    trail: Trail,
    /// The rule's `who` picks out a group rather than everyone.
    singled: bool,
}

/// The ban the person has most to fear from, among those that bind.
fn find_ban(w: &World, ix: &Index, p: PersonId, act: &Act) -> Option<Hit> {
    let mut best: Option<(f32, Hit)> = None;
    for r in ix.forbid(act.action) {
        let Some(c) = bans(w, r, p, act) else { continue };
        let fine = scope::act_num(w, &c.sanction.fine, p, act, 0.0).max(0.0);
        let trail = trail_for(w, act);
        let cost = decide::sanction_cost(w, p, &c.sanction, fine) + if c.sanction.confiscate { stake_of(w, act) } else { 0.0 };
        let p_detect = enforce::detection_chance(w, p, r.statute, act.place, trail).clamp(0.0, 1.0);
        let expected = p_detect * cost;
        if best.as_ref().map(|(e, _)| expected > *e).unwrap_or(true) {
            best = Some((expected, Hit { r: *r, fine, cost, p_detect, trail, singled: !is_everyone(&c.who) }));
        }
    }
    best.map(|(_, h)| h)
}

fn stats_mut<'a>(w: &'a mut World, r: &Ref) -> Option<&'a mut StatuteStats> {
    let pos = r.pos as usize;
    if w.statutes.get(pos).map(|s| s.id == r.statute).unwrap_or(false) { return Some(&mut w.statutes[pos].stats); }
    w.statute_mut(r.statute).map(|s| &mut s.stats)
}

/// The person kept the rule: tally it, and record what it cost them to.
fn kept(w: &mut World, r: &Ref, p: PersonId, felt: f32, singled: bool) {
    if let Some(st) = stats_mut(w, r) {
        st.refrained += 1;
        st.today_refrained += 1;
    }
    thwarted(w, p, felt, singled);
    if felt > 0.0 { fiscal::record_impact(w, p, r.statute, -felt * 0.6); }
}

/// Something the person wanted did not happen because of a rule.
fn thwarted(w: &mut World, p: PersonId, felt: f32, singled: bool) {
    let f = &mut w.persons[p.ix()].felt;
    f.constrained += felt;
    if singled { f.slighted += felt; }
}

fn broke(w: &mut World, r: &Ref) {
    if let Some(st) = stats_mut(w, r) {
        st.offences += 1;
        st.today_offences += 1;
    }
}

/// A person is about to do something. Records it as a wish, finds any rule
/// that forbids it here and now, lets the person choose (`decide::would_break`),
/// and hands offences to `enforce::report_offence`.
pub fn attempt(w: &mut World, p: PersonId, act: &Act) -> Verdict {
    if p.ix() >= w.persons.len() || act.place.ix() >= w.places.len() { return Verdict::Lawful; }
    ensure(w);
    remember(w, p, act);
    if w.law.index.forbid(act.action).is_empty() { return Verdict::Lawful; }
    let hit = {
        let w0: &World = w;
        find_ban(w0, &w0.law.index, p, act)
    };
    let Some(hit) = hit else { return Verdict::Lawful };
    let sid = hit.r.statute;
    let felt = act.value.clamp(0.0, FELT_CAP);
    if !decide::would_break(w, p, sid, act.value, hit.p_detect, hit.cost) {
        kept(w, &hit.r, p, felt, hit.singled);
        return Verdict::Refrained(sid);
    }
    broke(w, &hit.r);
    let sanction = hit.r.conduct(w).map(|c| c.sanction.clone()).unwrap_or_default();
    let victim = if act.action == Action::Steal { act.other.or_else(|| act.firm.and_then(|f| w.firms.get(f.ix())).and_then(|f| f.manager)) } else { None };
    let off = Offence {
        offender: p, statute: sid, clause: hit.r.clause as usize, place: act.place, trail: hit.trail, gain: act.value.max(0.0), stake: stake_of(w, act),
        what: act_words(w, act), sanction, fine: hit.fine, victim, exposure: 1.0
    };
    if enforce::report_offence(w, off) {
        thwarted(w, p, felt, hit.singled);
        Verdict::Stopped(sid)
    } else {
        Verdict::Violated(sid)
    }
}

/// Like `attempt` but for someone who will not knowingly break the law (state firms, the scrupulous).
pub fn permitted(w: &World, p: PersonId, act: &Act) -> bool {
    if p.ix() >= w.persons.len() || act.place.ix() >= w.places.len() { return true; }
    let ix = idx(w);
    !ix.forbid(act.action).iter().any(|r| bans(w, r, p, act).is_some())
}

/// The `Require` rule, if any, that binds this person to `action` right now.
/// A ward's duties bind those who live in the ward.
pub fn duty(w: &World, p: PersonId, action: Action) -> Option<Duty> {
    if p.ix() >= w.persons.len() { return None; }
    let ix = idx(w);
    let refs = ix.require(action);
    if refs.is_empty() { return None; }
    let loc = w.person(p).loc;
    if loc.ix() >= w.places.len() { return None; }
    let probe = Act::new(action, loc, 0.0);
    for r in refs {
        if !subject_to(w, p, r.jur) { continue; }
        let Some(c) = r.conduct(w) else { continue };
        if !person_truth(w, &c.who, p) { continue; }
        if !(is_everyone(&c.when) || scope::act_bool(w, &c.when, p, &probe, false)) { continue; }
        return Some(Duty { statute: r.statute, clause: r.clause as usize });
    }
    None
}

/// The clause behind a duty (for its `place`, `hours_per_week` and sanction).
pub fn duty_clause(w: &World, duty: Duty) -> Option<&Conduct> {
    match w.statute(duty.statute)?.clauses.get(duty.clause)? {
        Clause::Conduct(c) if c.mode == Mode::Require => Some(c),
        _ => None,
    }
}

fn duty_ref(w: &World, duty: Duty) -> Option<Ref> {
    let pos = w.statutes.iter().position(|s| s.id == duty.statute)?;
    Some(Ref { statute: duty.statute, pos: pos as u32, clause: duty.clause as u32, jur: w.statutes[pos].jur })
}

/// Who answers for a duty: the person, or for a child whoever heads their household.
fn answerable(w: &World, p: PersonId) -> PersonId {
    if w.is_adult(p) { p } else { w.head_of(w.person(p).household).unwrap_or(p) }
}

/// Where a breach of the duty would be noticed, and how.
fn duty_scene(w: &World, p: PersonId, c: &Conduct, jur: JurId) -> (PlaceId, Trail) {
    let loc = w.person(p).loc;
    if c.action == Action::Attend {
        let home = home_ward(w, p);
        let spot = w.places.iter().filter(|pl| pl.kind.name() == c.place && within(w, pl.ward, jur)).min_by_key(|pl| (Some(pl.ward) != home, pl.id)).map(|pl| pl.id);
        return (spot.unwrap_or(loc), Trail::Seen);
    }
    // Absence from a roll: a matter for clerks and registers.
    (w.home_of(p).unwrap_or(loc), Trail::Paper)
}

/// What the answerable person stands to lose by neglecting the duty: (chance of it coming to light, cost if it does, fine).
fn duty_risk(w: &World, p: PersonId, r: &Ref, c: &Conduct) -> (PersonId, PlaceId, Trail, f32, f32, f32) {
    let who = answerable(w, p);
    let (place, trail) = duty_scene(w, p, c, r.jur);
    let probe = Act::new(c.action, w.person(p).loc, 0.0);
    let fine = scope::act_num(w, &c.sanction.fine, p, &probe, 0.0).max(0.0);
    let cost = decide::sanction_cost(w, who, &c.sanction, fine);
    let p_detect = enforce::detection_chance(w, who, r.statute, place, trail).clamp(0.0, 1.0);
    (who, place, trail, p_detect, cost, fine)
}

/// Would the person (or, for a child, their guardian) neglect this duty,
/// given that fulfilling it costs them `cost` coins' worth of time or money?
pub fn would_shirk(w: &mut World, p: PersonId, duty: Duty, cost: f32) -> bool {
    let Some(r) = duty_ref(w, duty) else { return false };
    let Some(c) = duty_clause(w, duty).cloned() else { return false };
    let (who, _, _, p_detect, penalty, _) = duty_risk(w, p, &r, &c);
    decide::would_break(w, who, duty.statute, cost, p_detect, penalty)
}

/// The person has decided whether to fulfil a duty. Call once per occasion:
/// records refusals as offences (returns true if they were stopped / punished on the spot).
pub fn duty_outcome(w: &mut World, p: PersonId, duty: Duty, fulfilled: bool, cost: f32) -> bool {
    if p.ix() >= w.persons.len() { return false; }
    let Some(r) = duty_ref(w, duty) else { return false };
    let Some(c) = duty_clause(w, duty).cloned() else { return false };
    let singled = !is_everyone(&c.who);
    if fulfilled {
        kept(w, &r, p, cost.clamp(0.0, FELT_CAP), singled);
        return false;
    }
    broke(w, &r);
    let (who, place, trail, _, _, fine) = duty_risk(w, p, &r, &c);
    let off = Offence {
        offender: who, statute: duty.statute, clause: duty.clause, place, trail, gain: cost.max(0.0), stake: 0.0,
        what: duty_words(&c), sanction: c.sanction.clone(), fine, victim: None, exposure: 1.0
    };
    enforce::report_offence(w, off)
}

/// A seller, landlord or employer is about to charge or pay `price` where
/// `b` (from `price_bounds`) sets a legal limit. `gain` is what breaking the
/// limit is worth to them in coins. Returns `Lawful` if the price is within
/// bounds; `Refrained` if they will keep to the limit (the caller should then
/// use the bound); `Violated` if they go ahead off the books; `Stopped` if
/// they tried and were caught.
pub fn price_breach(w: &mut World, offender: PersonId, b: &Bounds, target: Priced, price: f32, gain: f32, place: PlaceId) -> Verdict {
    if price >= b.min - 1e-4 && price <= b.max + 1e-4 { return Verdict::Lawful; }
    if offender.ix() >= w.persons.len() { return Verdict::Refrained(b.statute); }
    let Some(r) = duty_ref(w, Duty { statute: b.statute, clause: b.clause }) else { return Verdict::Lawful };
    let Some(rule) = r.price(w).cloned() else { return Verdict::Lawful };
    let fine = person_num(w, &rule.sanction.fine, offender, &[("price", price)], 0.0).max(0.0);
    let place = if place.ix() < w.places.len() { place } else { w.person(offender).loc };
    let trail = match target {
        Priced::Wage | Priced::Rent => Trail::Paper,
        _ => if w.places.get(place.ix()).map(|pl| pl.kind.public()).unwrap_or(false) { Trail::Seen } else { Trail::Private },
    };
    let cost = decide::sanction_cost(w, offender, &rule.sanction, fine) + if rule.sanction.confiscate { price.max(0.0) } else { 0.0 };
    let p_detect = enforce::detection_chance(w, offender, b.statute, place, trail).clamp(0.0, 1.0);
    let felt = gain.clamp(0.0, FELT_CAP);
    if !decide::would_break(w, offender, b.statute, gain, p_detect, cost) {
        kept(w, &r, offender, felt, false);
        return Verdict::Refrained(b.statute);
    }
    broke(w, &r);
    let what = match target {
        Priced::Wage => "paying below the legal wage".to_string(),
        Priced::Rent => "charging unlawful rent".to_string(),
        t => format!("selling {} outside the legal price", t.name()),
    };
    let off = Offence { offender, statute: b.statute, clause: b.clause, place, trail, gain: gain.max(0.0), stake: price.max(0.0), what, sanction: rule.sanction.clone(), fine, victim: None, exposure: 1.0 };
    if enforce::report_offence(w, off) {
        thwarted(w, offender, felt, false);
        Verdict::Stopped(b.statute)
    } else {
        Verdict::Violated(b.statute)
    }
}
