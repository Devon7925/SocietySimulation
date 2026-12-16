//! Buying officials. Any official discretion can be bought, through this one door: an arrest, a verdict, a
//! permit, a licence, an assessment, an inspection, a contract, a vote. The gainer decides whether to offer and how
//! much; the official whether to take; and afterwards the exchange may be found out like any other act - by
//! inspectors (or a commander) who come to know of it and choose to act, and, where a statute bans bribery, by
//! anyone who noticed the offer and tells the watch.
use super::{chain, detect, units, Bribe, Offence, Trail};
use crate::polity::Actor;
use crate::statute::*;
use crate::types::*;
use crate::{decide, law, scope};

/// No statute: what someone in office weighs is their general sense of what office asks (`decide::opinion` of a
/// rule that does not exist is neutral).
const NO_RULE: StatuteId = StatuteId(u32::MAX);
/// Days of the state's pay an official found out loses with their place, as they reckon it.
const DISMISSAL_DAYS: f32 = 20.0;

/// The jurisdiction whose officials this person is one of: of their agency or squad, of an office they hold, of a
/// body they sit in; failing all, where they stand.
pub(super) fn jur_of_official(w: &World, official: PersonId) -> JurId {
    let Some(p) = w.get_person(official) else { return w.polity.town };
    for e in &p.jobs {
        if let Some(a) = w.polity.agency_of(e.firm) { return a.jur; }
        if let Some(s) = w.polity.squad_of_firm(e.firm) { return s.jur; }
    }
    let a = Actor::Person(official);
    if let Some(o) = w.polity.offices.iter().find(|o| !o.abolished && o.holder == Some(a)) { return o.jur; }
    if let Some(b) = w.polity.bodies.iter().find(|b| !b.abolished && b.has_member(a)) { return b.jur; }
    w.jur_of_place(p.loc)
}

/// A ban on offering a bribe that binds this payer for this act, if any: (statute, clause, sanction, fine).
fn ban_on(w: &World, payer: PersonId, act: &Act) -> Option<(StatuteId, usize, Sanction, f32)> {
    for &(sid, ci) in &w.enforce.cache.bribe_bans {
        let Some(st) = w.statute(sid).filter(|s| s.clause_binds(ci)) else { continue };
        let Some(Clause::Conduct(c)) = st.clauses.get(ci) else { continue };
        if !law::applies_at(w, sid, act.place) || !scope::person_bool(w, &c.who, payer, true) || !scope::act_bool(w, &c.when, payer, act, true) { continue; }
        let fine = scope::act_num(w, &c.sanction.fine, payer, act, 0.0).max(0.0);
        return Some((sid, ci, c.sanction.clone(), fine));
    }
    None
}

/// What losing their place would cost an official: some weeks of the state's pay, or of their usual income if the
/// state pays them nothing.
fn dismissal_cost(w: &World, official: PersonId) -> f32 {
    let pay = units::official_pay(w, official);
    DISMISSAL_DAYS * if pay > 0.0 { pay } else { 0.5 * decide::daily_scale(w, official) }
}

/// See `enforce::offer_bribe`.
pub(super) fn offer(w: &mut World, payer: PersonId, official: PersonId, stake: f32, sid: Option<StatuteId>, what: &str) -> Bribe {
    if w.enforce.bribing || w.enforce.depth >= 3 { return Bribe::NotOffered; }
    w.enforce.depth += 1;
    let out = negotiate(w, payer, official, stake, sid, what);
    w.enforce.bribing = false;
    w.enforce.depth -= 1;
    out
}

fn negotiate(w: &mut World, payer: PersonId, official: PersonId, stake: f32, sid: Option<StatuteId>, what: &str) -> Bribe {
    if payer == official || !stake.is_finite() || stake <= 0.0 { return Bribe::NotOffered; }
    let (Some(pp), Some(op)) = (w.get_person(payer), w.get_person(official)) else { return Bribe::NotOffered };
    if !pp.present || !op.present || pp.household == op.household || !w.is_adult(payer) { return Bribe::NotOffered; }
    let place = op.loc;
    let sum = decide::bribe_offer(w, payer, stake);
    if sum < 0.02 * w.day_wage() { return Bribe::NotOffered; }
    super::instruments::refresh(w, false);
    let mut act = Act::new(Action::Bribe, place, stake - sum).other(official);
    act.price = sum;
    act.quantity = 1.0;
    // Offering is itself an act the law may forbid. The law weighs it (the payer may refrain), but a breach it
    // finds is held back (`EnforceState::holding_offer`): the offer is pursued once, below, when it is known
    // whether it was made at all and whether it was taken - by the official who refused and tells, by inspectors
    // who learn of it, or by the chain like any other offence.
    w.enforce.bribing = true;
    w.enforce.holding_offer = true;
    let verdict = law::attempt(w, payer, &act);
    w.enforce.holding_offer = false;
    if !verdict.proceeds() { w.enforce.bribing = false; return Bribe::NotOffered; }
    let ban = ban_on(w, payer, &act);
    let ojur = jur_of_official(w, official);
    let sup = units::supervision(w, official, ojur);
    // Anyone else about who might see coin change hands (the two households party to it will not tell).
    let party = [w.person(payer).household, w.person(official).household];
    let seen = detect::chance_seen_but(w, payer, place, Trail::Private, None, &party);
    // The payer's reckoning: what is kept of the stake, against being found out and what that would bring.
    let (p_caught, cost) = match &ban {
        Some((bsid, _, s, fine)) => {
            let p = 1.0 - (1.0 - super::detection_chance(w, payer, *bsid, place, Trail::Private)) * (1.0 - sup * 0.8);
            (p, decide::sanction_cost(w, payer, s, *fine) + sum)
        }
        None => (sup, 0.25 * stake),
    };
    let scruple = sid.or(ban.as_ref().map(|b| b.0));
    if !decide::would_bribe(w, payer, stake, sum, p_caught, cost, scruple) { return Bribe::NotOffered; }
    w.enforce.today.offered += 1;
    w.person_mut(payer).legal.bribes_offered += 1;
    // The official's reckoning: the sum, against being found out (from above, or by anyone who saw) and losing
    // their place and the sum with it.
    let p_off = 1.0 - (1.0 - sup) * (1.0 - 0.3 * seen);
    let cost_off = dismissal_cost(w, official) + sum;
    let (pname, oname) = (w.person(payer).full_name(), w.person(official).full_name());
    // Taking is an act of its own the law may forbid: the official, minded to take, still answers to it (and the
    // law hands a breach to the chain itself).
    let takes = decide::would_take_bribe(w, official, sum, p_off, cost_off, sid) && {
        let mut take = Act::new(Action::TakeBribe, place, sum).other(payer);
        take.price = sum;
        take.quantity = 1.0;
        law::attempt(w, official, &take).proceeds()
    };
    if !takes {
        w.enforce.today.refused += 1;
        w.note(official, "work", format!("{pname} offered me {sum:.1} coins for {what}. I would not take it."));
        w.enforce.bribing = false;
        // Where offering is an offence, the official now has one in front of them.
        if let Some((bsid, ci, s, fine)) = ban {
            let off = Offence { offender: payer, statute: bsid, clause: ci, place, trail: Trail::Private, gain: 0.0, stake: 0.0, what: format!("offering {oname} a bribe"), sanction: s, fine, victim: None, exposure: 1.0 };
            tally(w, &off);
            told_by(w, official, off);
        }
        return Bribe::Refused;
    }
    let (from, to) = (w.person(payer).household, w.person(official).household);
    let got = w.transfer(Owner::Household(from), Owner::Household(to), sum);
    w.enforce.bribing = false;
    if got <= 0.0 { return Bribe::NotOffered; }
    w.enforce.today.bribes += 1;
    if let Some(st) = scruple.and_then(|s| w.statute_mut(s)) { st.stats.bribes += 1; }
    w.person_mut(official).legal.bribes_taken += 1;
    { let p = w.person_mut(payer); p.trust = (p.trust - 0.03).max(0.0); }
    w.note(payer, "crime", format!("Paid {oname} {got:.1} coins for {what}."));
    w.note(official, "crime", format!("Took {got:.1} coins from {pname} for {what}."));
    // Found out from above?
    let exposed = found_out(w, official, ojur, scruple, got, "taking a bribe");
    // The payer's own offence, where there is a ban.
    if let Some((bsid, ci, s, fine)) = ban {
        let off = Offence { offender: payer, statute: bsid, clause: ci, place, trail: Trail::Private, gain: (stake - got).max(0.0), stake: got, what: format!("bribing {oname}"), sanction: s, fine, victim: None, exposure: 1.0 };
        if exposed {
            // What the inspectors learned goes to the watch as a report.
            tally(w, &off);
            let mut case = chain::Case::new(off, w.slot);
            case.declined.push(official);
            case.due = w.slot + 1;
            w.enforce.pending.push(case);
            w.enforce.today.reports += 1;
            if let Some(st) = w.statute_mut(bsid) { st.stats.reported += 1; }
        } else {
            w.enforce.depth += 1;
            chain::report_offence(w, off, None);
            w.enforce.depth -= 1;
        }
    }
    Bribe::Taken(got)
}

/// An offer that broke a ban, counted once as an offence (as `chain::report_offence` counts what it is handed).
fn tally(w: &mut World, off: &Offence) {
    crate::life::broke(w, off.offender, off.statute);
    w.enforce.today.offences += 1;
    if let Some(s) = w.statute_mut(off.statute) { s.stats.offences += 1; s.stats.today_offences += 1; }
    let jur = w.jur_of_place(off.place);
    if let Some(l) = detect::local_mut(w, jur) { l.offences += 1; }
}

/// An official who refused a bribe has the offer in front of them: a watchman covering the ban acts on it
/// themselves; anyone else decides whether to tell the watch, like any witness.
fn told_by(w: &mut World, official: PersonId, off: Offence) {
    let (payer, bsid, place) = (off.offender, off.statute, off.place);
    let severity = chain::severity_of(w, &off);
    let case = chain::Case::new(off, w.slot);
    if units::enforces(w, official, bsid, place) {
        chain::act_on(w, official, &case);
        return;
    }
    if decide::would_report(w, official, payer, bsid, 0.0, severity) {
        let mut case = case;
        case.informer = Some(official);
        case.due = w.slot + 1;
        w.enforce.pending.push(case);
        w.enforce.today.reports += 1;
        if let Some(st) = w.statute_mut(bsid) { st.stats.reported += 1; }
    }
}

/// An official has done something they should not (taken a bribe, brought a false charge). Do inspectors - or,
/// where there are none, whoever commands them - come to know of it, and act? If they do, the official forfeits
/// `forfeit` to the treasury and is dismissed from the state's service. An inspector may be bought in turn. True if
/// the official was found out and dismissed.
pub(super) fn found_out(w: &mut World, official: PersonId, jur: JurId, sid: Option<StatuteId>, forfeit: f32, wrong: &str) -> bool {
    let p = units::supervision(w, official, jur);
    let mut dice = w.dice(crate::rng::key("bribe.found_out"), (official, jur));
    if p <= 0.0 || !dice.chance(p) { return false; }
    let rule = sid.unwrap_or(NO_RULE);
    let stakes = dismissal_cost(w, official) + forfeit;
    let name = w.person(official).full_name();
    let watchers: Vec<PersonId> = super::inspectors_of(w, jur).into_iter().filter(|i| *i != official).collect();
    if !watchers.is_empty() {
        let inspector = watchers[dice.index(watchers.len())];
        if offer(w, official, inspector, stakes, sid, "an inspector's silence").bought() { return false; }
        if !decide::would_enforce(w, inspector, official, rule, 0.0, 0.0, 0.0, stakes) {
            w.note(inspector, "work", format!("Learned that {name} had been {wrong}, and let it lie."));
            return false;
        }
        w.note(inspector, "work", format!("Reported {name} for {wrong}."));
    }
    // Found out and acted on: the gain is forfeit, the place lost.
    let hid = w.person(official).household;
    let took = law::treasury_collect(w, jur, Owner::Household(hid), forfeit, sid.filter(|s| s.0 != NO_RULE.0));
    w.person_mut(official).felt.punished += took + 5.0 * units::official_pay(w, official);
    w.enforce.today.exposed += 1;
    w.note(official, "crime", format!("Found out {wrong}. I am dismissed from the state's service."));
    w.chronicle_about("crime", format!("{name} was dismissed from the state's service for {wrong}."), vec![official], sid);
    units::dismiss(w, official, wrong);
    true
}
