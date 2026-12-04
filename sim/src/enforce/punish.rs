//! Carrying out sanctions - fines, forfeits, jail, exile, execution, marks of status, sterilisation - against
//! persons, their households and, for a firm's offence, the firm; what they do to the punished and to those who
//! care for them; the keeping, feeding and release of prisoners; pardons.
use super::units;
use crate::codex::Want;
use crate::polity::Actor;
use crate::statute::*;
use crate::types::*;
use crate::{decide, demography, economy, housing, law, life};

fn span(days: f32) -> String {
    let whole = days.round();
    if (days - whole).abs() < 0.05 { if whole == 1.0 { "1 day".to_string() } else { format!("{whole:.0} days") } } else { format!("{days:.1} days") }
}
fn list(parts: &[String]) -> String {
    match parts.len() {
        0 => String::new(),
        1 => parts[0].clone(),
        n => format!("{} and {}", parts[..n - 1].join(", "), parts[n - 1]),
    }
}

/// Take what is owed for confiscation beyond what the purse could give: a building of theirs that is not their
/// home, worth no more than twice what is owed and nearest to it, passes to the state (`housing::convey`). Bounded by holdings.
fn seize_building(w: &mut World, owner: Owner, owed: f32, jur: JurId) -> f32 {
    if owed <= 0.0 { return 0.0; }
    let home = match owner { Owner::Household(h) => w.home_place_of(h), _ => None };
    let Some(h) = w.holdings_of(owner) else { return 0.0 };
    let pick = h.buildings.iter().filter_map(|b| w.buildings.get(b.ix())).filter(|b| b.standing && Some(b.place) != home && b.value > 0.0 && b.value <= 2.0 * owed).min_by(|a, b| (a.value - owed).abs().partial_cmp(&(b.value - owed).abs()).unwrap_or(std::cmp::Ordering::Equal)).map(|b| (b.parcel, b.value));
    let Some((parcel, value)) = pick else { return 0.0 };
    if housing::convey(w, parcel, Owner::State(jur), 0.0) { value } else { 0.0 }
}

/// Carry out a sanction on `p`. `stake` is the value of goods involved (taken if the sanction confiscates);
/// `baseless` marks a charge with nothing behind it, which the accused and those close to them know; `firm` the firm
/// whose conduct it was. Returns the fine paid.
///
/// A firm answers first with its till for the fine and the forfeit, with its premises in the jurisdiction for exile
/// (they are shut), and with its existence for death (it is wound up); the person answers for the rest. One person
/// answers with their share of the household purse, a collective fine with all of it; what cannot be paid is
/// served in jail. Coins go to the treasury of the statute's jurisdiction through `law::treasury_collect`.
#[allow(clippy::too_many_arguments)]
pub(super) fn carry_out(w: &mut World, p: PersonId, sid: StatuteId, s: &Sanction, fine: f32, reason: &str, by: Option<PersonId>, stake: f32, baseless: bool, firm: Option<FirmId>) -> f32 {
    if !w.get_person(p).is_some_and(|q| q.present) { return 0.0; }
    let (title, jur) = match w.statute(sid) { Some(st) => (st.title.clone(), st.jur), None => (String::new(), w.polity.town) };
    let jur = if jur.ix() < w.polity.jurisdictions.len() { jur } else { w.polity.town };
    let under = if title.is_empty() { String::new() } else { format!(" under \"{title}\"") };
    let daily = decide::daily_scale(w, p);
    let hid = w.person(p).household;
    let name = w.person(p).full_name();
    let day = w.day();
    let firm = firm.filter(|f| w.get_firm(*f).is_some_and(|x| x.open));

    // The fine, and the forfeit of what was involved.
    let fine = if fine.is_finite() { fine.max(0.0) } else { 0.0 };
    let stake = if s.confiscate && stake.is_finite() { stake.max(0.0) } else { 0.0 };
    let (mut paid, mut seized) = (0.0, 0.0);
    if let Some(f) = firm {
        paid += law::treasury_collect(w, jur, Owner::Firm(f), fine, Some(sid));
        seized += law::treasury_collect(w, jur, Owner::Firm(f), stake, Some(sid));
        if seized + 0.5 < stake { seized += seize_building(w, Owner::Firm(f), stake - seized, jur); }
    }
    let adults = w.adults_of(hid).len().max(1) as f32;
    let purse = w.household(hid).money.max(0.0);
    let within_reach = if s.collective { purse } else { purse / adults };
    paid += law::treasury_collect(w, jur, Owner::Household(hid), (fine - paid).max(0.0).min(within_reach), Some(sid));
    if stake > seized + 0.5 {
        let left = w.household(hid).money.max(0.0);
        seized += law::treasury_collect(w, jur, Owner::Household(hid), (stake - seized).min(left), Some(sid));
        if stake > seized + 0.5 { seized += seize_building(w, Owner::Household(hid), stake - seized, jur); }
    }
    let unpaid = fine - paid;
    let mut jail = if s.jail_days.is_finite() { s.jail_days.max(0.0) } else { 0.0 };
    if unpaid > 0.5 { jail += (unpaid / daily).ceil().min(14.0); }
    let jail = jail.min(60.0);
    let firm_bears_exile = firm.is_some() && s.exile && !s.execute;
    let firm_bears_death = firm.is_some() && s.execute;
    let leaves = (s.exile || s.execute) && firm.is_none();

    // What it weighs, in coins: money lost, days lost, and the rest as the person would count it.
    let rest = if firm.is_some() { 0.0 } else { (decide::sanction_cost(w, p, s, 0.0) - s.jail_days.max(0.0) * daily * 1.5).max(0.0) };
    let weight = paid + seized + if leaves { 0.0 } else { jail * daily } + rest;

    if !s.add_status.trim().is_empty() { law::set_status(w, p, s.add_status.trim(), true); }
    if !s.remove_status.trim().is_empty() { law::set_status(w, p, s.remove_status.trim(), false); }
    let wronged = if baseless { 1.0 } else { (-decide::opinion(w, p, sid)).max(0.0) };
    {
        let q = w.person_mut(p);
        if s.sterilize { q.sterile = true; }
        q.convictions += 1;
        q.felt.punished += weight;
        // Punishment under a rule they reject, or for nothing, costs the government their trust.
        q.trust = (q.trust - 0.08 * wronged * (weight / daily / 3.0).clamp(0.3, 2.0)).max(0.0);
        q.legal.last_charge = Some((sid, day));
    }
    if let Some(st) = w.statute_mut(sid) { st.stats.punished += 1; st.stats.fines += paid + seized; }
    w.enforce.today.punished += 1;
    w.enforce.today.fines += paid + seized;
    let here = w.jur_of_place(w.person(p).loc);
    if let Some(l) = super::detect::local_mut(w, here) { l.punished += 1; }

    // The firm's own sentence.
    let mut firm_parts: Vec<String> = Vec::new();
    if let Some(f) = firm {
        let fname = w.firm(f).name.clone();
        if firm_bears_death {
            economy::close_firm(w, f, "wound up by order of the court");
            firm_parts.push(format!("{fname} wound up"));
        } else if firm_bears_exile {
            let sites: Vec<BuildingId> = w.firm(f).sites.iter().copied().filter(|b| w.buildings.get(b.ix()).is_some_and(|x| w.polity.within(w.jur_of_place(x.place), jur))).collect();
            for b in &sites { economy::leave_site(w, f, *b); }
            if !sites.is_empty() { firm_parts.push(format!("the premises of {fname} shut")); }
        }
    }

    let mut parts: Vec<String> = Vec::new();
    if paid > 0.0 { parts.push(format!("fined {paid:.1} coins")); }
    if seized > 0.0 { parts.push(format!("made to forfeit {seized:.1} coins' worth")); }
    if jail > 0.0 && !leaves { parts.push(format!("jailed for {}", span(jail))); }
    if s.sterilize { parts.push("barred from having children".to_string()); }
    if !s.add_status.trim().is_empty() { parts.push(format!("marked as {}", s.add_status.trim().replace('_', " "))); }
    if !s.remove_status.trim().is_empty() { parts.push(format!("stripped of the standing of {}", s.remove_status.trim().replace('_', " "))); }
    parts.extend(firm_parts);
    if s.exile && !s.execute && firm.is_none() { parts.push("banished".to_string()); }
    if s.execute && firm.is_none() { parts.push("put to death".to_string()); }
    let sentence = if parts.is_empty() { "let off with a warning".to_string() } else { list(&parts) };
    let grave = jail > 0.0 || leaves || s.sterilize || firm_bears_death || paid + seized >= 2.0 * daily;

    if baseless { w.note(p, "crime", format!("Charged with {reason}{under}, though I had done nothing: {sentence}.")); }
    else { w.note(p, "crime", format!("Caught {reason}{under}: {sentence}.")); }

    // The enforcer who brought the case: a line in the diary, a case toward the quota, and whatever the squad pays
    // by results (settled next morning).
    if let Some(e) = by.filter(|e| e.ix() < w.persons.len() && *e != p) {
        if let Some(si) = units::squad_ix_of(w, e) {
            let d = &w.polity.squads[si].def;
            let bonus = d.bounty.max(0.0) + d.fine_share.clamp(0.0, 1.0) * paid;
            let q = w.person_mut(e);
            q.legal.cases_week += 1;
            q.legal.bonus_due += bonus;
        }
        w.note(e, "work", format!("Brought {name} to book for {reason}: {sentence}."));
    }

    // A collective fine is felt by everyone who shares the purse.
    if s.collective && paid > 0.0 {
        let members = w.members(hid);
        let share = paid / members.len().max(1) as f32;
        for m in members {
            if m == p { continue; }
            w.person_mut(m).felt.punished += share;
            if !grave && w.is_adult(m) { w.note(m, "money", format!("The household was fined {paid:.1} coins{under} for what {name} did.")); }
        }
    }

    // Those who care for the punished person - their household, kin and friends, a bounded few - feel it with them,
    // and hold it against the government in proportion to how wrong they think the rule.
    let close = close_to(w, p);
    for q in close {
        let r = decide::regard(w, q, p);
        if r < 0.2 { continue; }
        let wrong = if baseless { 1.0 } else { (-decide::opinion(w, q, sid)).max(0.0) };
        let dq = decide::daily_scale(w, q);
        let scale = (weight / dq / 6.0).clamp(0.1, 3.0);
        let person = w.person_mut(q);
        person.felt.punished += (0.25 * r * weight).min(15.0 * dq);
        person.trust = (person.trust - r * (0.015 + 0.10 * wrong) * scale).max(0.0);
        if grave && r >= 0.3 { w.note(q, if leaves { "grief" } else { "family" }, format!("{name} was {sentence}{under} for {reason}.")); }
    }

    if leaves || s.sterilize || jail >= 3.0 || firm_bears_death || paid + seized >= 30.0 * w.codex.base_wage.max(0.1) {
        w.chronicle_about("crime", format!("{name} was {sentence}{under} for {reason}."), vec![p], Some(sid));
    }
    law::emit(w, EventKind::Conviction, p);

    if s.execute && firm.is_none() { demography::die(w, p, "executed"); }
    else if s.exile && firm.is_none() { demography::depart(w, p, &format!("banished for {reason}")); }
    else if jail > 0.0 { super::jail(w, p, jail, jur); }
    paid
}

/// The people who would feel a punishment with the punished: their household, spouse, parents, children and
/// friends. Bounded by those lists.
fn close_to(w: &World, p: PersonId) -> Vec<PersonId> {
    let per = w.person(p);
    let mut out: Vec<PersonId> = w.household(per.household).members.clone();
    out.extend(per.spouse);
    out.extend(per.mother);
    out.extend(per.father);
    out.extend(per.children.iter().copied());
    out.extend(per.friends.iter().map(|f| f.id));
    out.retain(|q| *q != p && w.get_person(*q).is_some_and(|x| x.present));
    out.sort_unstable();
    out.dedup();
    out
}

/// Every slot on which a prisoner falls due: free those whose time is up. Bounded by the prisoners.
pub(super) fn releases(w: &mut World) {
    let now = w.slot;
    let held = w.enforce.prisoners.clone();
    let mut next = 0u32;
    for p in held {
        match w.get_person(p).filter(|q| q.present).and_then(|q| q.jailed_until) {
            None => w.enforce.prisoners.retain(|x| *x != p),
            Some(u) if u <= now => super::release(w, p, "the sentence is served"),
            Some(u) => if next == 0 || u < next { next = u },
        }
    }
    w.enforce.next_release = next;
}

/// Morning: free those whose time is up and feed the rest (plain fare from the lock-up: enough to keep them; no coin
/// moves). Bounded by the prisoners.
pub(super) fn morning(w: &mut World) {
    releases(w);
    for p in w.enforce.prisoners.clone() {
        life::add_want(w, p, Want::Sustenance, 90.0);
        let now = w.slot;
        let q = w.person_mut(p);
        if q.legal.jailed_since.is_none() { q.legal.jailed_since = Some(now); }
    }
}

/// See `enforce::pardon`.
pub(super) fn pardon(w: &mut World, by: Actor, p: PersonId, jur: JurId) -> bool {
    if !w.polity.has_power(by, jur, Power::Pardon) { return false; }
    if !w.get_person(p).is_some_and(|q| q.present && q.jailed_until.is_some()) { return false; }
    let who = match by { Actor::Player => "the holder of the seal".to_string(), Actor::Person(x) => w.get_person(x).map(|q| q.full_name()).unwrap_or_default() };
    super::release(w, p, &format!("pardoned by {who}"));
    let name = w.person(p).full_name();
    w.chronicle_about("law", format!("{name} was pardoned by {who}."), vec![p], None);
    true
}
