//! Bans and duties: what a person may not do, what they must do, and what
//! they decide about it. The decision itself is always `decide::would_break`;
//! what follows a breach is always `enforce::report_offence`.
use super::ctx::*;
use super::index::{ensure, idx, ref_of, Forbid, Index, Ref};
use super::*;
use crate::decide;
use crate::enforce::{self, Offence, Trail};
use crate::scope;

/// How many remembered occasions a person keeps.
pub(crate) const WISH_CAP: usize = 40;
/// The most one thwarted act adds to `Felt::constrained` (and `Felt::slighted`).
const FELT_CAP: f32 = 12.0;

/// Append to the person's log of things they did or wanted to do. Repeats of the same act within the hour are
/// folded into one entry so that a busy hour does not push a week of other wishes out of the log.
fn remember(w: &mut World, p: PersonId, act: &Act) {
    let wish = Wish::of(w, act);
    if w.wish_clean.len() < w.persons.len() { w.wish_clean.resize(w.persons.len(), 0); }
    let World { persons, wish_clean, .. } = w;
    let wishes = &mut persons[p.ix()].wishes;
    // (No wish before `clean` is worth nothing. A wish's worth only ever grows - it is pushed at no less than
    // nought and added to - so what was found worth something stays so; only `remove` moves them.)
    let clean = &mut wish_clean[p.ix()];
    if let Some(last) = wishes.last_mut() {
        if last.day == wish.day && last.action == wish.action && last.place == wish.place && last.good == wish.good && last.practice == wish.practice && last.recipe == wish.recipe && (last.hour - wish.hour).abs() < 1.0 {
            last.value += wish.value.max(0.0);
            last.quantity += wish.quantity;
            last.price = wish.price;
            last.wage = wish.wage;
            last.hours_today = wish.hours_today;
            return;
        }
    }
    wishes.push(Wish { value: wish.value.max(0.0), ..wish });
    if wishes.len() > WISH_CAP {
        // Forget an occasion that was worth nothing before one that mattered.
        let from = (*clean as usize).min(wishes.len());
        match wishes[from..].iter().position(|x| x.value <= 0.0) {
            Some(k) => { wishes.remove(from + k); *clean = (from + k).min(u8::MAX as usize) as u8; }
            None => { wishes.remove(0); *clean = wishes.len().min(u8::MAX as usize) as u8; }
        }
    }
}

/// How an act of this kind comes to light: paper for matters of record (hiring, letting, lending, deeds,
/// marriages, births, candidacies, petitions, parties), otherwise seen by whoever is there in the open, or
/// private behind doors.
pub fn trail_for(w: &World, act: &Act) -> Trail {
    match act.action {
        Action::Employ | Action::Let | Action::Lend | Action::Borrow | Action::OwnProperty | Action::Marry | Action::Divorce | Action::HaveChild | Action::StandForOffice | Action::Petition
        | Action::FoundParty | Action::JoinParty | Action::Immigrate | Action::Dwell => Trail::Paper,
        _ => match w.places.get(act.place.ix()) {
            Some(pl) if pl.outdoor || pl.public => Trail::Seen,
            _ => Trail::Private,
        },
    }
}

/// The value of the goods or property an act involves.
pub(crate) fn stake_of(w: &World, act: &Act) -> f32 {
    match act.action {
        Action::OwnProperty | Action::Build => {
            let land = act.parcel.and_then(|p| w.parcels.get(p.ix())).map(|p| p.land_value).unwrap_or(0.0);
            let b = act.building.or_else(|| act.parcel.and_then(|p| w.parcels.get(p.ix())).and_then(|p| p.building));
            land + b.and_then(|b| w.buildings.get(b.ix())).map(|b| b.value).unwrap_or(0.0)
        }
        _ => (act.price * act.quantity).max(0.0),
    }
}

fn good_name(w: &World, g: Option<crate::codex::GoodId>) -> String { g.and_then(|g| w.codex.goods.get(g.ix())).map(|g| g.name.clone()).unwrap_or_else(|| "goods".into()) }

/// What they did, in words for a diary or a charge sheet.
pub(crate) fn act_words(w: &World, act: &Act) -> String {
    let good = good_name(w, act.good);
    let place = w.places.get(act.place.ix()).map(|p| p.name.clone()).unwrap_or_else(|| "somewhere".into());
    match act.action {
        Action::Buy => format!("buying {good}"),
        Action::Sell => format!("selling {good}"),
        Action::Produce => format!("making {}", act.recipe.and_then(|r| w.codex.recipes.get(r.ix())).map(|r| r.name.clone()).unwrap_or(good)),
        Action::Consume => format!("consuming {good}"),
        Action::Practise => act.practice.and_then(|p| w.codex.practices.get(p.ix())).map(|p| p.name.clone()).unwrap_or_else(|| "a forbidden practice".into()),
        Action::Build => format!("building {}", act.building_type.and_then(|b| w.codex.buildings.get(b.ix())).map(|b| b.name.clone()).unwrap_or_else(|| "without leave".into())),
        Action::Let => "unlawful letting".into(),
        Action::Lodge => "unlawful lodging".into(),
        Action::Lend => "unlawful lending".into(),
        Action::Borrow => "unlawful borrowing".into(),
        Action::Work => "working when forbidden".into(),
        Action::Employ => "unlawful hiring".into(),
        Action::BeOutside => "being out of doors".into(),
        Action::Visit => format!("going to {place}"),
        Action::Dwell => "living where it is forbidden".into(),
        Action::Protest => "protesting".into(),
        Action::OwnProperty => "unlawful ownership".into(),
        Action::Emigrate => "leaving town".into(),
        Action::Immigrate => "settling in town".into(),
        Action::HaveChild => "having a child".into(),
        Action::Marry => "marrying".into(),
        Action::Divorce => "divorcing".into(),
        Action::Steal => format!("stealing {good}"),
        Action::Forage => "foraging".into(),
        Action::Bribe => "offering a bribe".into(),
        Action::TakeBribe => "taking a bribe".into(),
        Action::StandForOffice => "standing for office".into(),
        Action::Petition => "petitioning".into(),
        Action::FoundParty => "founding a party".into(),
        Action::JoinParty => "joining a party".into(),
        other => other.name().replace('_', " "),
    }
}

fn duty_words(w: &World, c: &Conduct) -> String {
    match c.action {
        Action::AttendSchool => "keeping a child from lessons".into(),
        Action::HoldJob => "being without work".into(),
        Action::PublicLabor => "shirking public labour".into(),
        Action::Attend => format!("staying away from {}", if c.place.is_empty() { "the appointed place".to_string() } else { c.place.clone() }),
        Action::Vote => "not voting".into(),
        Action::Inform => "keeping silent about an offence".into(),
        Action::Practise => format!("neglecting {}", practice_of(w, c).map(|p| w.codex.practice(p).name.clone()).unwrap_or_else(|| "a required practice".into())),
        other => format!("failing to {}", other.name().replace('_', " ")),
    }
}

/// The practice a `require practise` clause names in its `when`, if it names one plainly.
pub(crate) fn practice_of(w: &World, c: &Conduct) -> Option<crate::codex::PracticeId> {
    match super::index::key_of(w, &c.when) { super::index::Key::Practice(p) => Some(p), _ => None }
}

/// Does this `Forbid` clause bind this person doing this, here and now?
fn bans<'a>(w: &'a World, f: &Forbid, p: PersonId, act: &Act) -> Option<&'a Conduct> {
    if !f.key.admits(act) || !binds_at(w, f.r.jur, act.place) { return None; }
    let c = f.r.conduct(w)?;
    if !person_truth(w, &c.who, p) || !act_truth(w, &c.when, p, act) { return None; }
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

/// Whom an act wrongs, and what they lose by it: for a theft, the one stolen from (or the manager of the firm).
fn wronged(w: &World, act: &Act) -> Option<(PersonId, f32)> {
    if act.action != Action::Steal { return None; }
    let v = act.other.or_else(|| act.firm.and_then(|f| w.firms.get(f.ix())).and_then(|f| f.manager))?;
    Some((v, act.value.max(stake_of(w, act))))
}

/// The ban the person has most to fear from, among those that bind.
fn find_ban(w: &World, ix: &Index, p: PersonId, act: &Act) -> Option<Hit> {
    let mut best: Option<(f32, Hit)> = None;
    for f in ix.forbid(act.action) {
        let Some(c) = bans(w, f, p, act) else { continue };
        let fine = scope::act_num(w, &c.sanction.fine, p, act, 0.0).max(0.0);
        let trail = trail_for(w, act);
        let cost = decide::sanction_cost(w, p, &c.sanction, fine) + if c.sanction.confiscate { stake_of(w, act) } else { 0.0 };
        let p_detect = enforce::detection_chance_wronging(w, p, f.r.statute, act.place, trail, wronged(w, act)).clamp(0.0, 1.0);
        let expected = p_detect * cost + 1e-6 * cost;
        if best.as_ref().map(|(e, _)| expected > *e).unwrap_or(true) {
            best = Some((expected, Hit { r: f.r, fine, cost, p_detect, trail, singled: !is_everyone(&c.who) }));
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
pub(crate) fn kept(w: &mut World, r: &Ref, p: PersonId, felt: f32, singled: bool) {
    if let Some(st) = stats_mut(w, r) {
        st.refrained += 1;
        st.today_refrained += 1;
    }
    thwarted(w, p, felt, singled);
    if felt > 0.0 { fiscal::record_impact(w, p, r.statute, -felt * 0.6); }
}

/// Something the person wanted did not happen because of a rule.
fn thwarted(w: &mut World, p: PersonId, felt: f32, singled: bool) {
    let Some(per) = w.persons.get_mut(p.ix()) else { return };
    per.felt.constrained += felt;
    if singled { per.felt.slighted += felt; }
}

/// See `law::attempt`.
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
    let sanction = hit.r.conduct(w).map(|c| c.sanction.clone()).unwrap_or_default();
    let victim = wronged(w, act).map(|(v, _)| v);
    let off = Offence {
        offender: p, statute: sid, clause: hit.r.clause as usize, place: act.place, trail: hit.trail, gain: act.value.max(0.0), stake: stake_of(w, act),
        what: act_words(w, act), sanction, fine: hit.fine, victim, exposure: 1.0,
    };
    if enforce::report_offence(w, off) {
        thwarted(w, p, felt, hit.singled);
        Verdict::Stopped(sid)
    } else {
        Verdict::Violated(sid)
    }
}

/// See `law::permitted`.
pub fn permitted(w: &World, p: PersonId, act: &Act) -> bool {
    if p.ix() >= w.persons.len() || act.place.ix() >= w.places.len() { return true; }
    let ix = idx(w);
    !ix.forbid(act.action).iter().any(|f| bans(w, f, p, act).is_some())
}

/// The first `Forbid` clause that binds this act for this person, if any (for describing why, and for licences).
pub fn binding_ban(w: &World, p: PersonId, act: &Act) -> Option<Ref> {
    if p.ix() >= w.persons.len() || act.place.ix() >= w.places.len() { return None; }
    let ix = idx(w);
    ix.forbid(act.action).iter().find(|f| bans(w, f, p, act).is_some()).map(|f| f.r)
}

fn duty_for(w: &World, p: PersonId, action: Action, practice: Option<crate::codex::PracticeId>) -> Option<Duty> {
    if p.ix() >= w.persons.len() { return None; }
    let ix = idx(w);
    let refs = ix.require(action);
    if refs.is_empty() { return None; }
    let loc = w.person(p).loc;
    let loc = if loc.ix() < w.places.len() { loc } else { w.map.heart };
    let mut probe = Act::new(action, loc, 0.0);
    probe.practice = practice;
    for r in refs {
        if !subject(w, p, r.jur) { continue; }
        let Some(c) = r.conduct(w) else { continue };
        if action == Action::Practise {
            // A duty to practise names its practice: it binds this practice only.
            match (practice, practice_of(w, c)) { (Some(a), Some(b)) if a != b => continue, (None, Some(_)) => continue, _ => {} }
        }
        if !person_truth(w, &c.who, p) || !act_truth(w, &c.when, p, &probe) { continue; }
        return Some(Duty { statute: r.statute, clause: r.clause as usize });
    }
    None
}

/// See `law::duty`.
pub fn duty(w: &World, p: PersonId, action: Action) -> Option<Duty> { duty_for(w, p, action, None) }
/// See `law::duty_to_practise`.
pub fn duty_to_practise(w: &World, p: PersonId, practice: crate::codex::PracticeId) -> Option<Duty> { duty_for(w, p, Action::Practise, Some(practice)) }

/// Who answers for a duty: the person, or for a child whoever heads their household.
fn answerable(w: &World, p: PersonId) -> PersonId {
    if w.is_adult(p) { p } else { w.head_of(w.person(p).household).unwrap_or(p) }
}

/// Where someone bound by an `attend` duty must be: the nearest place matching the clause's `place` within the
/// statute's jurisdiction (their own district's first). Walks the places: ask at the hour the duty begins.
pub fn attend_place(w: &World, p: PersonId, d: Duty) -> Option<PlaceId> {
    let c = super::duty_clause(w, d)?;
    let jur = w.statute(d.statute)?.jur;
    let spec = super::index::PlaceSpec::parse(w, &c.place);
    let home = w.home_jur_of(w.person(p).household);
    let from = w.person(p).loc;
    w.places.iter().filter(|pl| within(w, pl.jur, jur) && spec.matches(w, pl.id))
        .min_by_key(|pl| (Some(pl.jur) != home, w.travel_slots(from, pl.id), pl.id))
        .map(|pl| pl.id)
}

/// Where a breach of the duty would be noticed, and how.
fn duty_scene(w: &World, p: PersonId, c: &Conduct, d: Duty) -> (PlaceId, Trail) {
    let loc = w.person(p).loc;
    if c.action == Action::Attend {
        return (attend_place(w, p, d).unwrap_or(loc), Trail::Seen);
    }
    // Absence from a roll: a matter for clerks and registers.
    (w.home_of(p).unwrap_or(loc), Trail::Paper)
}

/// What the answerable person stands to lose by neglecting the duty.
fn duty_risk(w: &World, p: PersonId, d: Duty, c: &Conduct) -> (PersonId, PlaceId, Trail, f32, f32, f32) {
    let who = answerable(w, p);
    let (place, trail) = duty_scene(w, p, c, d);
    let loc = w.person(p).loc;
    let probe = Act::new(c.action, if loc.ix() < w.places.len() { loc } else { w.map.heart }, 0.0);
    let fine = scope::act_num(w, &c.sanction.fine, p, &probe, 0.0).max(0.0);
    let cost = decide::sanction_cost(w, who, &c.sanction, fine);
    let p_detect = enforce::detection_chance(w, who, d.statute, place, trail).clamp(0.0, 1.0);
    (who, place, trail, p_detect, cost, fine)
}

/// See `law::would_shirk`.
pub fn would_shirk(w: &mut World, p: PersonId, d: Duty, cost: f32) -> bool {
    if p.ix() >= w.persons.len() { return false; }
    let Some(c) = super::duty_clause(w, d).cloned() else { return false };
    let (who, _, _, p_detect, penalty, _) = duty_risk(w, p, d, &c);
    decide::would_break(w, who, d.statute, cost, p_detect, penalty)
}

/// See `law::duty_outcome`.
pub fn duty_outcome(w: &mut World, p: PersonId, d: Duty, fulfilled: bool, cost: f32) -> bool {
    if p.ix() >= w.persons.len() { return false; }
    let Some(r) = ref_of(w, d.statute, d.clause) else { return false };
    let Some(c) = super::duty_clause(w, d).cloned() else { return false };
    let singled = !is_everyone(&c.who);
    if fulfilled {
        kept(w, &r, p, cost.clamp(0.0, FELT_CAP), singled);
        return false;
    }
    let (who, place, trail, _, _, fine) = duty_risk(w, p, d, &c);
    let off = Offence {
        offender: who, statute: d.statute, clause: d.clause, place, trail, gain: cost.max(0.0), stake: 0.0,
        what: duty_words(w, &c), sanction: c.sanction.clone(), fine, victim: None, exposure: 1.0,
    };
    enforce::report_offence(w, off)
}

/// See `law::price_breach`.
pub fn price_breach(w: &mut World, offender: PersonId, b: &Bounds, target: Priced, price: f32, gain: f32, place: PlaceId) -> Verdict {
    if price >= b.min - 1e-4 && price <= b.max + 1e-4 { return Verdict::Lawful; }
    if offender.ix() >= w.persons.len() { return Verdict::Refrained(b.statute); }
    let Some(r) = ref_of(w, b.statute, b.clause) else { return Verdict::Lawful };
    let Some(rule) = r.price(w).cloned() else { return Verdict::Lawful };
    let fine = person_num(w, &rule.sanction.fine, offender, &[("price", price)], 0.0).max(0.0);
    let place = if place.ix() < w.places.len() { place } else { w.person(offender).loc };
    let trail = match target {
        Priced::Wage(_) | Priced::Rent | Priced::Interest => Trail::Paper,
        Priced::Good(_) => if w.places.get(place.ix()).is_some_and(|pl| pl.outdoor || pl.public) { Trail::Seen } else { Trail::Private },
    };
    let cost = decide::sanction_cost(w, offender, &rule.sanction, fine) + if rule.sanction.confiscate { price.max(0.0) } else { 0.0 };
    let p_detect = enforce::detection_chance(w, offender, b.statute, place, trail).clamp(0.0, 1.0);
    let felt = gain.clamp(0.0, FELT_CAP);
    if !decide::would_break(w, offender, b.statute, gain, p_detect, cost) {
        kept(w, &r, offender, felt, false);
        return Verdict::Refrained(b.statute);
    }
    let what = match target {
        Priced::Wage(_) => if price < b.min { "paying below the legal wage".to_string() } else { "paying above the legal wage".to_string() },
        Priced::Rent => "charging unlawful rent".to_string(),
        Priced::Interest => "lending at unlawful interest".to_string(),
        Priced::Good(g) => format!("selling {} outside the legal price", good_name(w, Some(g))),
    };
    let off = Offence { offender, statute: b.statute, clause: b.clause, place, trail, gain: gain.max(0.0), stake: price.max(0.0), what, sanction: rule.sanction.clone(), fine, victim: None, exposure: 1.0 };
    if enforce::report_offence(w, off) {
        thwarted(w, offender, felt, false);
        Verdict::Stopped(b.statute)
    } else {
        Verdict::Violated(b.statute)
    }
}
