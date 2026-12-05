//! The charter format against the governments of the world: one small charter for each kind of system the
//! format can write (absolute and constitutional monarchy with succession and regency, parliamentary and
//! semi-presidential government, federal systems with judicial review, one-party states, theocracy, a junta's
//! emergency rule, direct democracy, consociational power-sharing, local self-government, the electoral systems,
//! franchise rules, bicameralism with unequal houses, an independent central bank, and the civil service by merit
//! or patronage). Each charter is checked by the clerk's validator, survives a JSON round trip, is decreed on a
//! founded town, and where it has a mechanism of its own, is run until that mechanism has worked.
//!
//! As in `gov_institutions`, people's minds are the stand-ins of `gov::Minds`: simple rules, so that what is
//! tested is the institutions, not anyone's opinions. The checklist with its verdicts is in `docs/DESIGN.md`.
use serde_json::{json, Value};
use society::gov::{self, Minds, SeatRef};
use society::polity::*;
use society::statute::*;
use society::types::*;
use society::{engine, law, scope, testkit, worldgen};
use std::cell::Cell;

// ------------------------------------------------------------ minds

thread_local! {
    /// Someone who leans against every bill (a minister facing a vote of no confidence).
    static CONTRARY: Cell<Option<PersonId>> = const { Cell::new(None) };
    /// How others lean on every bill: by a rule of the test's, or for it.
    static LEAN_BY: Cell<Option<fn(&World, PersonId) -> f32>> = const { Cell::new(None) };
    /// Someone indifferent to every bill: they abstain, and do not lobby for one they sponsor.
    static INDIFFERENT: Cell<Option<PersonId>> = const { Cell::new(None) };
    /// Whether voters differ in their favourites (else everyone ranks candidates and lists alike).
    static SPREAD: Cell<bool> = const { Cell::new(false) };
}

fn stand_all(_w: &mut World, _p: PersonId, _s: SeatRef) -> bool { true }
fn spread(voter: u32, x: u32) -> f32 { ((voter.wrapping_mul(2654435761) ^ x.wrapping_mul(40503)) % 997) as f32 / 997.0 }
fn rate(_w: &mut World, voter: PersonId, cand: PersonId, _sitting: bool) -> f32 {
    if SPREAD.with(|s| s.get()) { return spread(voter.0, cand.0); }
    1.0 - (cand.0 % 1000) as f32 * 1e-4
}
fn rate_list(_w: &mut World, voter: PersonId, party: PartyId) -> f32 {
    if SPREAD.with(|s| s.get()) { return spread(voter.0, party.0 + 7919); }
    1.0 - party.0 as f32 * 1e-3
}
fn lean(w: &mut World, p: PersonId, _bill: BillId) -> f32 {
    if CONTRARY.with(|c| c.get()) == Some(p) { return -1.0; }
    if INDIFFERENT.with(|c| c.get()) == Some(p) { return 0.0; }
    match LEAN_BY.with(|l| l.get()) { Some(f) => f(w, p), None => 1.0 }
}
fn stay_home(_w: &mut World, _p: PersonId) -> bool { false }
fn minds() -> Minds { Minds { will_stand: Some(stand_all), rate_candidate: Some(rate), rate_list: Some(rate_list), bill_lean: Some(lean), follows: None, office_worth: None, protests: Some(stay_home) } }

// ------------------------------------------------------------ the town and its days

fn town(seed: u64, population: u32) -> World {
    let mut w = worldgen::generate(seed, &Settings { population, forecast: ForecastMode::Experience, npc_legislation: false, immigration: false, ..Settings::default() });
    w.gov.minds = minds();
    CONTRARY.with(|c| c.set(None));
    LEAN_BY.with(|l| l.set(None));
    INDIFFERENT.with(|c| c.set(None));
    SPREAD.with(|s| s.set(false));
    w
}
fn vote_all(w: &mut World) {
    if !w.gov.polls_today { return; }
    let ps: Vec<PersonId> = w.persons.iter().filter(|p| p.present && p.alive).map(|p| p.id).collect();
    for p in ps { if gov::has_ballot(w, p) { gov::cast_ballots(w, p); } }
}
/// Run until `done` holds (checked each slot), at most `days`; true if it did.
fn run_until(w: &mut World, days: i32, done: impl Fn(&World) -> bool) -> bool {
    let end = w.day() + days;
    while w.day() < end {
        if done(w) { return true; }
        engine::step(w);
        vote_all(w);
    }
    done(w)
}
fn healthy(w: &World) {
    let problems = testkit::check(w);
    assert!(problems.is_empty(), "{problems:#?}");
}
fn town_name(w: &World) -> String { w.polity.jur_name(w.polity.town).to_string() }
fn dump(w: &World) -> String { w.chronicle.iter().filter(|c| c.kind == "politics" || c.kind == "law").map(|c| format!("{:>5} {}", c.slot / SLOTS_PER_DAY, c.text)).collect::<Vec<_>>().join("\n") }
fn chronicle_has(w: &World, needle: &str) -> bool { w.chronicle.iter().any(|c| c.text.contains(needle)) }
fn holder(w: &World, o: OfficeId) -> Option<PersonId> { match w.polity.office(o).holder { Some(Actor::Person(p)) => Some(p), _ => None } }
fn persons(w: &World, b: BodyId) -> Vec<PersonId> { w.polity.body(b).members().filter_map(|a| match a { Actor::Person(p) => Some(p), _ => None }).collect() }
fn bill(w: &World, id: BillId) -> &Bill { w.polity.bills.iter().find(|b| b.id == id).expect("the bill is on record") }
fn finished(w: &World, id: BillId) -> bool { matches!(bill(w, id).state, BillState::Passed | BillState::Failed { .. }) }
fn office_id(w: &World, name: &str) -> OfficeId { w.polity.office_by_name(w.polity.town, name).unwrap_or_else(|| panic!("no office {name}")) }
fn body_id(w: &World, name: &str) -> BodyId { w.polity.body_by_name(w.polity.town, name).unwrap_or_else(|| panic!("no body {name}")) }

/// A statute from clauses written as the clerk writes them.
fn statute_of(title: &str, jur: &str, clauses: Vec<Value>) -> Statute {
    let cs: Vec<Clause> = clauses.into_iter().map(|c| serde_json::from_value(c.clone()).unwrap_or_else(|e| panic!("{e}: {c}"))).collect();
    let mut s = Statute::draft(title, cs);
    s.jurisdiction = jur.to_string();
    s
}
/// The clerk's validator passes it, it survives a JSON round trip, and the Sovereign decrees it (in `jur`, "" for
/// the town).
fn charter_in(w: &mut World, title: &str, jur: &str, clauses: Vec<Value>) -> StatuteId {
    let jur = if jur.is_empty() { town_name(w) } else { jur.to_string() };
    let s = statute_of(title, &jur, clauses);
    let errs = law::validate(w, &s);
    assert!(errs.is_empty(), "{title}: {errs:#?}");
    let back: Statute = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(serde_json::to_value(&back).unwrap(), serde_json::to_value(&s).unwrap(), "{title} round trip");
    assert!(!law::describe(w, &s).is_empty());
    gov::introduce(w, s, Actor::Player, BillKind::Enact, None).expect("the Sovereign decrees");
    w.statutes.last().unwrap().id
}
fn charter(w: &mut World, title: &str, clauses: Vec<Value>) -> StatuteId { charter_in(w, title, "", clauses) }
fn propose(w: &mut World, by: PersonId, title: &str, clauses: Vec<Value>) -> Result<BillId, String> {
    let s = statute_of(title, &town_name(w), clauses);
    gov::introduce(w, s, Actor::Person(by), BillKind::Enact, None)
}
fn declaration(text: &str) -> Value { json!({"type": "declaration", "text": text}) }
fn has(w: &World, p: PersonId, status: &str) -> bool { scope::person_bool(w, &format!("has({})", json!(status)), p, false) }

// ------------------------------------------------------------ monarchy

/// An absolute monarchy: a hereditary king who decrees, appoints, pardons, commands and judges. The king's heir is
/// a child: their other parent rules as regent until the heir comes of age, and then the heir takes the throne.
#[test]
fn an_absolute_monarchy_passes_to_a_child_heir_under_a_regent() {
    let mut w = town(5, 260);
    // A parent whose eldest child is still a child, with the child's other parent at hand to be regent.
    let found = w.present_adults().into_iter().find_map(|p| {
        let mut kids: Vec<PersonId> = w.person(p).children.iter().copied().filter(|c| w.persons[c.ix()].present && w.persons[c.ix()].alive).collect();
        kids.sort_by_key(|c| (w.person(*c).birth_day, c.0));
        let heir = *kids.first()?;
        if w.is_adult(heir) || w.person(p).children.iter().any(|c| w.person(*c).birth_day < w.person(heir).birth_day) { return None; }
        let other = [w.person(heir).mother, w.person(heir).father].into_iter().flatten().find(|x| *x != p)?;
        (w.persons[other.ix()].present && w.is_adult(other)).then_some((p, heir, other))
    });
    let (founder, heir, other) = found.expect("a parent of young children");
    charter(&mut w, "The Crown", vec![
        json!({"type": "office", "name": "King", "powers": ["decree", "appoint", "pardon", "command", "judge"], "selection": {"by": "heredity"}, "eligibility": "true", "regent": "kin", "holder": founder.0.to_string()}),
        json!({"type": "procedure", "proposers": [{"who": "office", "name": "King"}], "steps": [{"step": "assent", "office": "King"}]}),
        json!({"type": "procedure", "constitutional": true, "proposers": [{"who": "office", "name": "King"}], "steps": [{"step": "assent", "office": "King"}]}),
        json!({"type": "abolish", "name": "Sovereign"}),
    ]);
    let king = office_id(&w, "King");
    assert_eq!(holder(&w, king), Some(founder));
    assert!(w.polity.has_power(Actor::Person(founder), w.polity.town, Power::Decree), "the king decrees");
    // The king abdicates: the child heir succeeds under a regent.
    gov::seat(&mut w, king, None, "abdicated");
    assert!(run_until(&mut w, 3, |w| holder(w, king).is_some()), "{}", dump(&w));
    assert_eq!(holder(&w, king), Some(other), "the heir's other parent is regent\n{}", dump(&w));
    assert!(w.gov.regencies.contains(&(king, heir)));
    assert!(chronicle_has(&w, "as regent for"), "{}", dump(&w));
    // The heir comes of age and takes the throne.
    let day = w.day();
    w.persons[heir.ix()].birth_day = day - (ADULT_AGE as i32 + 1) * DAYS_PER_YEAR as i32;
    assert!(run_until(&mut w, 3, |w| holder(w, king) == Some(heir)), "{}", dump(&w));
    assert!(chronicle_has(&w, "on coming of age"), "{}", dump(&w));
    assert!(w.gov.regencies.is_empty());
    healthy(&w);
}

/// A constitutional monarchy with parliamentary government: a hereditary monarch whose assent is a step, an
/// elected parliament, and a prime minister the parliament chooses, who serves with it (chosen afresh by each new
/// parliament), may send it to the people early, and falls on a vote of no confidence.
#[test]
fn a_parliament_chooses_its_prime_minister_and_can_dismiss_them() {
    let mut w = town(11, 220);
    let monarch = w.present_adults()[3];
    charter(&mut w, "The Constitution of the Realm", vec![
        json!({"type": "office", "name": "Monarch", "selection": {"by": "heredity"}, "holder": monarch.0.to_string()}),
        json!({"type": "body", "name": "Parliament", "seats": 5, "selection": {"by": "election", "method": "plurality"}, "term_days": 30}),
        json!({"type": "office", "name": "Prime Minister", "powers": ["command"], "selection": {"by": "appointment", "appointer": "Parliament"}, "serves_with": "Parliament",
            "removal": [{"step": "body", "name": "Parliament"}], "removal_by": [{"who": "body", "name": "Parliament"}], "may_dissolve": ["Parliament"]}),
        json!({"type": "procedure", "proposers": [{"who": "body", "name": "Parliament"}, {"who": "office", "name": "Prime Minister"}],
            "steps": [{"step": "body", "name": "Parliament"}, {"step": "assent", "office": "Monarch"}]}),
        json!({"type": "abolish", "name": "Sovereign"}),
    ]);
    let (parl, pm) = (body_id(&w, "Parliament"), office_id(&w, "Prime Minister"));
    assert!(run_until(&mut w, 14, |w| w.polity.body(parl).seats.len() == 5 && holder(w, pm).is_some()), "{}", dump(&w));
    // A bill passes the parliament and has the royal assent.
    let member = persons(&w, parl)[0];
    let id = propose(&mut w, member, "A Harbour Act", vec![declaration("The harbour is open to all.")]).unwrap();
    assert!(run_until(&mut w, 10, |w| finished(w, id)), "{}", dump(&w));
    assert_eq!(bill(&w, id).state, BillState::Passed, "{:#?}", bill(&w, id).history);
    assert_eq!(w.statute(bill(&w, id).statute.id).unwrap().passed_by, "assent of the Monarch");
    // The prime minister calls an election; the new parliament chooses afresh.
    let first = holder(&w, pm).unwrap();
    let when = w.day();
    gov::dissolve(&mut w, Actor::Person(first), parl).unwrap();
    assert!(run_until(&mut w, 14, |w| w.polity.body(parl).seats.iter().all(|s| s.since_day > when) && w.polity.office(pm).since_day > when && holder(w, pm).is_some()), "{}", dump(&w));
    assert!(chronicle_has(&w, "the Parliament was returned anew"), "{}", dump(&w));
    // No confidence: the parliament dismisses the prime minister, and chooses another.
    let pm_now = holder(&w, pm).unwrap();
    CONTRARY.with(|c| c.set(Some(pm_now)));
    let mover = persons(&w, parl).into_iter().find(|p| *p != pm_now).unwrap();
    let rid = gov::move_removal(&mut w, Actor::Person(mover), SeatRef::Office(pm), None).unwrap();
    assert!(run_until(&mut w, 10, |w| finished(w, rid)), "{}", dump(&w));
    assert_eq!(bill(&w, rid).state, BillState::Passed, "{:#?}", bill(&w, rid).history);
    assert_ne!(holder(&w, pm), Some(pm_now));
    healthy(&w);
}

/// A semi-presidential frame: a president elected by the people in two rounds, at most two terms, with a veto and
/// the power to dissolve the assembly; a prime minister the president names with the assembly's consent, whom the
/// assembly may dismiss.
#[test]
fn a_semi_presidential_frame_names_a_prime_minister_with_consent() {
    let mut w = town(13, 220);
    charter(&mut w, "The Fifth Constitution", vec![
        json!({"type": "office", "name": "President", "powers": ["appoint", "command"], "selection": {"by": "election", "method": "runoff"}, "term_days": 40, "term_limit": 2, "may_dissolve": ["Assembly"]}),
        json!({"type": "body", "name": "Assembly", "seats": 5, "selection": {"by": "election", "method": "runoff"}, "term_days": 30, "by_district": false}),
        json!({"type": "office", "name": "Prime Minister", "powers": ["command"], "selection": {"by": "appointment", "appointer": "President", "consent": ["Assembly", 0.5]},
            "removal": [{"step": "body", "name": "Assembly"}], "removal_by": [{"who": "body", "name": "Assembly"}]}),
        json!({"type": "procedure", "proposers": [{"who": "body", "name": "Assembly"}, {"who": "office", "name": "Prime Minister"}], "steps": [{"step": "body", "name": "Assembly"}],
            "veto": {"office": "President", "overrides": [["Assembly", 0.6]]}}),
        json!({"type": "abolish", "name": "Sovereign"}),
    ]);
    let (pres, pm) = (office_id(&w, "President"), office_id(&w, "Prime Minister"));
    assert!(run_until(&mut w, 24, |w| holder(w, pres).is_some() && holder(w, pm).is_some()), "{}", dump(&w));
    assert!(chronicle_has(&w, "The Assembly consents"), "{}", dump(&w));
    assert_eq!(w.polity.office(pres).def.term_limit, 2);
    healthy(&w);
}

// ------------------------------------------------------------ federal

/// A federal frame: the districts are states with their own councils; zoning is reserved to them alone; a senate
/// with a member for each state; a court that strikes what exceeds a level's competence or offends a right.
#[test]
fn a_federation_reserves_powers_to_its_states() {
    let mut w = town(17, 220);
    let tn = town_name(&w);
    let states = w.polity.children(w.polity.town);
    assert!(states.len() >= 2, "the town has districts");
    let state = w.polity.jur_name(states[0]).to_string();
    charter(&mut w, "The Federal Constitution", vec![
        json!({"type": "competence", "of": format!("districts of {tn}"), "matters": [{"clause": "zone"}], "exclusive": true}),
        json!({"type": "body", "name": "Senate", "term_days": 40, "groups": [{"seats": states.len(), "selection": {"by": "election"}, "constituency": {"kind": "each_district"}}]}),
        json!({"type": "office", "name": "Chief Justice", "powers": ["judge"], "selection": {"by": "merit", "score": "age"}}),
        json!({"type": "court", "mode": "judge", "office": "Chief Justice", "review": true}),
        json!({"type": "right", "name": "assembly", "protects": {"kind": "conduct", "action": "protest"}}),
    ]);
    charter_in(&mut w, "A State Council", &state, vec![
        json!({"type": "body", "name": "State Council", "seats": 3, "selection": {"by": "election"}, "term_days": 40}),
        json!({"type": "procedure", "proposers": [{"who": "body", "name": "State Council"}], "steps": [{"step": "body", "name": "State Council"}]}),
    ]);
    // Zoning is the states' alone: the federation may not zone; a state may.
    let zone = json!({"type": "zone", "name": "Quiet", "where": "true", "forbid": ["works"]});
    let federal = statute_of("A Federal Zoning Act", &tn, vec![zone.clone()]);
    assert!(!law::validate(&w, &federal).is_empty(), "zoning is reserved to the states");
    charter_in(&mut w, "A State Zoning Act", &state, vec![zone]);
    assert!(w.statutes.iter().any(|s| s.title == "A State Zoning Act" && s.is_active()));
    let senate = body_id(&w, "Senate");
    assert!(run_until(&mut w, 14, |w| w.polity.body(senate).seats.len() == states.len()), "{}", dump(&w));
    assert!(w.polity.body(senate).seats.iter().all(|s| s.district.is_some()), "a senator for each state");
    healthy(&w);
}

// ------------------------------------------------------------ one party, the clergy, the army

/// A one-party state: the party's cadres are named by its politburo (which co-opts its own members); only cadres
/// may stand for the assembly; the politburo chooses the general secretary; no other party may be founded.
#[test]
fn a_one_party_state_admits_only_its_cadres() {
    let mut w = town(19, 220);
    charter(&mut w, "The Leading Role of the Party", vec![
        json!({"type": "body", "name": "Politburo", "seats": 3, "selection": {"by": "cooptation"}}),
        json!({"type": "status", "name": "cadre", "description": "a member of the party", "gain": [{"by": "appoint", "by_office": "Politburo", "count": 12}]}),
        json!({"type": "body", "name": "Assembly", "seats": 5, "selection": {"by": "election", "candidacy": "has(\"cadre\")"}, "term_days": 40}),
        json!({"type": "office", "name": "General Secretary", "powers": ["decree", "command", "appoint"], "selection": {"by": "indirect", "college": {"kind": "body", "name": "Politburo"}}, "term_days": 60}),
        json!({"type": "conduct", "action": "found_party", "mode": "forbid", "sanction": {"fine": "50", "jail_days": 10}}),
        json!({"type": "abolish", "name": "Sovereign"}),
    ]);
    let (assembly, sec) = (body_id(&w, "Assembly"), office_id(&w, "General Secretary"));
    assert!(run_until(&mut w, 30, |w| w.polity.body(assembly).seats.len() == 5 && holder(w, sec).is_some()), "{}", dump(&w));
    let members = persons(&w, assembly);
    assert!(members.iter().all(|m| has(&w, *m, "cadre")), "only cadres sit in the assembly");
    healthy(&w);
}

/// A theocracy: a supreme leader chosen by an assembly of experts; clerics named by the leader; a guardian council
/// of clerics that vets every law (a step of the procedure) and every candidate (only those it approves may stand).
#[test]
fn a_guardian_council_vets_laws_and_candidates() {
    let mut w = town(23, 240);
    let leader = w.present_adults()[7];
    charter(&mut w, "The Constitution of the Faith", vec![
        json!({"type": "office", "name": "Supreme Leader", "powers": ["appoint", "command"], "selection": {"by": "indirect", "college": {"kind": "body", "name": "Assembly of Experts"}}, "holder": leader.0.to_string()}),
        json!({"type": "status", "name": "cleric", "gain": [{"by": "appoint", "by_office": "Supreme Leader", "count": 10}]}),
        json!({"type": "body", "name": "Assembly of Experts", "seats": 3, "selection": {"by": "election", "candidacy": "has(\"cleric\")"}, "term_days": 60}),
        json!({"type": "body", "name": "Guardian Council", "seats": 3, "selection": {"by": "appointment", "appointer": "Supreme Leader"}, "eligibility": "has(\"cleric\")"}),
        json!({"type": "status", "name": "approved", "description": "approved to stand", "gain": [{"by": "appoint", "by_office": "Guardian Council", "count": 30}]}),
        json!({"type": "body", "name": "Majlis", "seats": 5, "selection": {"by": "election", "candidacy": "has(\"approved\")"}, "term_days": 40}),
        json!({"type": "procedure", "proposers": [{"who": "body", "name": "Majlis"}], "steps": [{"step": "body", "name": "Majlis"}, {"step": "body", "name": "Guardian Council"}]}),
        json!({"type": "abolish", "name": "Sovereign"}),
    ]);
    let (majlis, council) = (body_id(&w, "Majlis"), body_id(&w, "Guardian Council"));
    assert!(run_until(&mut w, 30, |w| w.polity.body(majlis).seats.len() == 5 && w.polity.body(council).seats.len() == 3), "{}", dump(&w));
    assert!(persons(&w, council).iter().all(|m| has(&w, *m, "cleric")), "the guardians are clerics");
    assert!(persons(&w, majlis).iter().all(|m| has(&w, *m, "approved")), "only the approved sit");
    let member = persons(&w, majlis)[0];
    let id = propose(&mut w, member, "A Charity Act", vec![declaration("Alms are given on rest days.")]).unwrap();
    assert!(run_until(&mut w, 12, |w| finished(w, id)), "{}", dump(&w));
    assert!(bill(&w, id).history.iter().any(|h| h.contains("Guardian Council")), "{:#?}", bill(&w, id).history);
    healthy(&w);
}

/// A junta: power held by whoever commands the strongest armed following, by decree. Under a state of emergency
/// it suspends the bill of rights for a time, bans protest while it lasts, and appoints an emergency commissioner;
/// when the emergency lapses, the rights bind again and the commissioner's office is gone.
#[test]
fn a_junta_suspends_rights_for_an_emergency() {
    let mut w = town(29, 200);
    let rights = charter(&mut w, "The Bill of Rights", vec![json!({"type": "right", "name": "assembly", "protects": {"kind": "conduct", "action": "protest"}})]);
    let ban = json!({"type": "conduct", "action": "protest", "mode": "forbid", "sanction": {"fine": "20"}});
    assert!(!law::validate(&w, &statute_of("A Curfew", &town_name(&w), vec![ban.clone()])).is_empty(), "the right of assembly forbids a ban");
    charter(&mut w, "The Junta", vec![json!({"type": "office", "name": "Chairman of the Junta", "powers": ["decree", "command", "appoint"], "selection": {"by": "force"}, "holder": "player"})]);
    let general = w.present_adults()[2];
    let emergency = charter(&mut w, "The State of Emergency", vec![
        json!({"type": "suspend", "statutes": [rights.0], "days": 6}),
        json!({"type": "office", "name": "Emergency Commissioner", "powers": ["command"], "holder": general.0.to_string()}),
        json!({"type": "lapse", "days": 6}),
    ]);
    assert_eq!(w.statute(rights).unwrap().status, StatuteStatus::Suspended);
    assert!(!w.statute(rights).unwrap().is_active());
    // With the right suspended, protest may be banned.
    let curfew = charter(&mut w, "A Curfew", vec![ban, json!({"type": "lapse", "days": 5})]);
    assert!(w.polity.office_by_name(w.polity.town, "Emergency Commissioner").is_some());
    assert!(run_until(&mut w, 8, |w| w.statute(rights).is_some_and(|s| s.is_active())), "{}", dump(&w));
    assert!(!w.statute(curfew).unwrap().is_active() && !w.statute(emergency).unwrap().is_active(), "both lapsed");
    assert!(w.polity.office_by_name(w.polity.town, "Emergency Commissioner").is_none(), "the commissioner's office lapsed with its statute");
    assert!(chronicle_has(&w, "is in force again"), "{}", dump(&w));
    healthy(&w);
}

// ------------------------------------------------------------ the people

/// Direct democracy: citizens' initiatives, laws confirmed by the people only when they touch taxes (a procedure for
/// that matter), and recall of councillors.
#[test]
fn taxes_go_to_the_people_and_other_laws_do_not() {
    let mut w = town(31, 220);
    charter(&mut w, "The Popular Rights Act", vec![
        json!({"type": "body", "name": "Council", "seats": 5, "selection": {"by": "election"}, "term_days": 60,
            "removal": [{"step": "referendum", "turnout": 0.2}], "removal_by": [{"who": "initiative", "signatures": 0.1}]}),
        json!({"type": "procedure", "proposers": [{"who": "body", "name": "Council"}, {"who": "initiative", "signatures": 0.05}], "steps": [{"step": "body", "name": "Council"}]}),
        json!({"type": "procedure", "matters": [{"clause": "levy"}], "proposers": [{"who": "body", "name": "Council"}, {"who": "initiative", "signatures": 0.05}],
            "steps": [{"step": "body", "name": "Council"}, {"step": "referendum", "turnout": 0.2}]}),
    ]);
    assert_eq!(w.polity.jur(w.polity.town).by_matter.len(), 1);
    let council = body_id(&w, "Council");
    assert!(run_until(&mut w, 14, |w| w.polity.body(council).seats.len() == 5 && w.gov.elections.is_empty()), "{}", dump(&w));
    let member = persons(&w, council)[0];
    let plain = propose(&mut w, member, "A Fountain Act", vec![declaration("A fountain in the square.")]).unwrap();
    let tax = propose(&mut w, member, "A Hearth Tax", vec![json!({"type": "levy", "base": "head", "rate": "0.1", "period": "week"})]).unwrap();
    assert!(run_until(&mut w, 14, |w| finished(w, plain) && finished(w, tax)), "{}", dump(&w));
    let (p, t) = (bill(&w, plain), bill(&w, tax));
    assert_eq!(p.state, BillState::Passed, "{:#?}", p.history);
    assert!(!p.history.iter().any(|h| h.contains("people")), "an ordinary law is the council's: {:#?}", p.history);
    assert_eq!(t.state, BillState::Passed, "{:#?}", t.history);
    assert!(t.history.iter().any(|h| h.contains("Carried by the people")), "a tax goes to the people: {:#?}", t.history);
    // The procedure for taxes can be taken away by a procedure for the same matters with no steps.
    charter(&mut w, "The Tax Procedure Repeal", vec![json!({"type": "procedure", "matters": [{"clause": "levy"}], "proposers": [], "steps": []})]);
    assert!(w.polity.jur(w.polity.town).by_matter.is_empty());
    healthy(&w);
}

/// Consociational power-sharing: two communities, each with seats reserved to it on its own roll; a first minister
/// and a deputy, one from each; and laws that need a majority of each community's members as well as of the whole
/// (each community's veto).
#[test]
fn each_community_holds_a_veto() {
    let mut w = town(37, 240);
    charter(&mut w, "The Agreement", vec![
        json!({"type": "status", "name": "north", "gain": [{"by": "auto", "when": "id % 2 == 0"}, {"by": "birth"}]}),
        json!({"type": "status", "name": "south", "gain": [{"by": "auto", "when": "id % 2 == 1"}, {"by": "birth"}]}),
        json!({"type": "body", "name": "Assembly", "term_days": 60, "eligibility": "is_adult", "groups": [
            {"name": "northern seats", "seats": 4, "selection": {"by": "election", "candidacy": "has(\"north\")"}, "roll": "has(\"north\")"},
            {"name": "southern seats", "seats": 3, "selection": {"by": "election", "candidacy": "has(\"south\")"}, "roll": "has(\"south\")"}]}),
        json!({"type": "office", "name": "First Minister", "selection": {"by": "appointment", "appointer": "Assembly"}, "eligibility": "has(\"north\")", "serves_with": "Assembly"}),
        json!({"type": "office", "name": "Deputy First Minister", "selection": {"by": "appointment", "appointer": "Assembly"}, "eligibility": "has(\"south\")", "serves_with": "Assembly"}),
        json!({"type": "procedure", "proposers": [{"who": "body", "name": "Assembly"}], "steps": [{"step": "chamber", "name": "Assembly", "blocs": ["has(\"north\")", "has(\"south\")"]}]}),
        json!({"type": "abolish", "name": "Sovereign"}),
    ]);
    let assembly = body_id(&w, "Assembly");
    let (first, deputy) = (office_id(&w, "First Minister"), office_id(&w, "Deputy First Minister"));
    assert!(run_until(&mut w, 16, |w| w.polity.body(assembly).seats.len() == 7 && holder(w, first).is_some() && holder(w, deputy).is_some()), "{}", dump(&w));
    let members = persons(&w, assembly);
    assert_eq!(members.iter().filter(|m| has(&w, **m, "north")).count(), 4, "four northern seats");
    assert!(has(&w, holder(&w, first).unwrap(), "north") && has(&w, holder(&w, deputy).unwrap(), "south"));
    // The north backs a bill and the south is against it: carried four to three, and lost.
    fn north_for(w: &World, p: PersonId) -> f32 { if has(w, p, "south") { -1.0 } else { 1.0 } }
    LEAN_BY.with(|l| l.set(Some(north_for)));
    let sponsor = members.iter().copied().find(|m| has(&w, *m, "north")).unwrap();
    let id = propose(&mut w, sponsor, "A Flag Act", vec![declaration("The northern flag flies over the hall.")]).unwrap();
    assert!(run_until(&mut w, 10, |w| finished(w, id)), "{}", dump(&w));
    assert!(matches!(&bill(&w, id).state, BillState::Failed { reason } if reason.contains("has(\"south\")")), "{:#?}", bill(&w, id).history);
    // A bill both back passes.
    LEAN_BY.with(|l| l.set(None));
    let both = propose(&mut w, sponsor, "A Peace Act", vec![declaration("Both flags fly.")]).unwrap();
    assert!(run_until(&mut w, 10, |w| finished(w, both)), "{}", dump(&w));
    assert_eq!(bill(&w, both).state, BillState::Passed, "{:#?}", bill(&w, both).history);
    healthy(&w);
}

// ------------------------------------------------------------ levels of government

/// Local self-government with appointed governors: each district has its own elected council and its own laws,
/// and a governor named by the minister of the interior.
#[test]
fn districts_govern_themselves_under_appointed_governors() {
    let mut w = town(41, 220);
    let minister = w.present_adults()[4];
    charter(&mut w, "The Interior Act", vec![json!({"type": "office", "name": "Minister of the Interior", "powers": ["appoint"], "holder": minister.0.to_string()})]);
    let district = w.polity.children(w.polity.town)[0];
    let dn = w.polity.jur_name(district).to_string();
    charter_in(&mut w, "The Local Government Act", &dn, vec![
        json!({"type": "body", "name": "Local Council", "seats": 3, "selection": {"by": "election"}, "term_days": 40}),
        json!({"type": "procedure", "proposers": [{"who": "body", "name": "Local Council"}], "steps": [{"step": "body", "name": "Local Council"}]}),
        json!({"type": "office", "name": "Governor", "powers": ["command"], "selection": {"by": "appointment", "appointer": "Minister of the Interior"}, "term_days": 40}),
    ]);
    let council = w.polity.body_by_name(district, "Local Council").unwrap();
    let governor = w.polity.office_by_name(district, "Governor").unwrap();
    assert_eq!(w.polity.office(governor).jur, district);
    assert!(run_until(&mut w, 14, |w| w.polity.body(council).seats.len() == 3 && holder(w, governor).is_some()), "{}", dump(&w));
    assert!(chronicle_has(&w, "appointed by the Minister of the Interior"), "{}", dump(&w));
    // The district's council makes the district's laws.
    let member = persons(&w, council)[0];
    let s = statute_of("A Market Bylaw", &dn, vec![declaration("The market opens at dawn.")]);
    let id = gov::introduce(&mut w, s, Actor::Person(member), BillKind::Enact, None).unwrap();
    assert!(run_until(&mut w, 10, |w| finished(w, id)), "{}", dump(&w));
    assert_eq!(bill(&w, id).state, BillState::Passed, "{:#?}", bill(&w, id).history);
    assert_eq!(w.statute(bill(&w, id).statute.id).unwrap().jur, district);
    healthy(&w);
}

// ------------------------------------------------------------ elections and the vote

/// Every electoral system at once: first past the post by district, two rounds, the alternative vote, the single
/// transferable vote, party lists with a threshold, reserved seats on a separate roll, and indirect election.
#[test]
fn every_electoral_system_fills_its_seats() {
    let mut w = town(43, 260);
    SPREAD.with(|s| s.set(true));
    let districts = w.polity.children(w.polity.town).len();
    charter(&mut w, "The Elections Act", vec![
        json!({"type": "body", "name": "Commons", "term_days": 40, "groups": [{"seats": districts, "selection": {"by": "election", "method": "plurality"}, "constituency": {"kind": "each_district"}}]}),
        json!({"type": "office", "name": "President", "selection": {"by": "election", "method": "runoff"}, "term_days": 40}),
        json!({"type": "office", "name": "Mayor", "selection": {"by": "election", "method": "ranked"}, "term_days": 40}),
        json!({"type": "body", "name": "Senate", "seats": 3, "selection": {"by": "election", "method": "ranked"}, "term_days": 40}),
        json!({"type": "body", "name": "Diet", "seats": 5, "selection": {"by": "election", "method": {"proportional": {"formula": "sainte_lague", "threshold": 0.05}}}, "term_days": 40}),
        json!({"type": "body", "name": "Assembly", "term_days": 40, "groups": [
            {"name": "general seats", "seats": 4, "selection": {"by": "election"}},
            {"name": "seats for the old", "seats": 1, "selection": {"by": "election", "candidacy": "age >= 50"}, "roll": "age >= 50"}]}),
        json!({"type": "office", "name": "Speaker", "selection": {"by": "indirect", "college": {"kind": "body", "name": "Senate"}}, "term_days": 40}),
    ]);
    let bodies = [("Commons", districts), ("Senate", 3), ("Diet", 5), ("Assembly", 5)];
    let offices = ["President", "Mayor", "Speaker"];
    // A party for the list vote to choose.
    let founder = w.present_adults()[1];
    gov::found_party(&mut w, founder, "The Many");
    assert!(run_until(&mut w, 20, |w| bodies.iter().all(|(n, k)| w.polity.body(body_id(w, n)).seats.len() == *k) && offices.iter().all(|o| holder(w, office_id(w, o)).is_some())), "{}", dump(&w));
    let assembly = body_id(&w, "Assembly");
    let reserved: Vec<PersonId> = w.polity.body(assembly).seats.iter().filter(|s| s.group == 1).filter_map(|s| match s.member { Actor::Person(p) => Some(p), _ => None }).collect();
    assert!(reserved.iter().all(|p| w.person(*p).age_on(w.day()) >= 50.0), "the reserved seat went to the old");
    healthy(&w);
}

/// The franchise by age, property, citizenship, residence and sex: only those who meet every test are on the roll.
#[test]
fn the_franchise_is_whatever_the_law_says() {
    let mut w = town(47, 260);
    let franchise = "age >= 21 && owns_home && has(\"citizen\") && !immigrant && sex == \"male\"";
    charter(&mut w, "The Franchise Act", vec![
        json!({"type": "status", "name": "citizen", "gain": [{"by": "auto", "when": "!immigrant"}, {"by": "birth"}]}),
        json!({"type": "office", "name": "Reeve", "selection": {"by": "election", "franchise": franchise}, "term_days": 40}),
    ]);
    let reeve = office_id(&w, "Reeve");
    assert!(run_until(&mut w, 8, |w| w.gov.elections.iter().any(|e| e.seat == SeatRef::Office(reeve) && !e.ballots.is_empty())), "{}", dump(&w));
    let e = w.gov.elections.iter().find(|e| e.seat == SeatRef::Office(reeve)).unwrap();
    assert!(e.ballots.iter().all(|b| scope::person_bool(&w, franchise, b.voter, false)), "only the enfranchised voted");
    assert!(w.present_adults().iter().any(|p| !scope::person_bool(&w, franchise, *p, false)), "some are left out");
    healthy(&w);
}

/// Two houses with unequal powers: money bills are the lower house's alone; other bills need the upper house too,
/// but the lower may overrule its rejection by two thirds.
#[test]
fn the_lower_house_overrules_the_upper() {
    let mut w = town(53, 240);
    charter(&mut w, "The Parliament Act", vec![
        json!({"type": "body", "name": "Commons", "seats": 5, "selection": {"by": "election"}, "term_days": 60}),
        json!({"type": "body", "name": "Lords", "seats": 3, "selection": {"by": "lottery"}}),
        json!({"type": "procedure", "proposers": [{"who": "body", "name": "Commons"}],
            "steps": [{"step": "body", "name": "Commons"}, {"step": "chamber", "name": "Lords", "overrides": [["Commons", 0.667]]}]}),
        json!({"type": "procedure", "matters": [{"clause": "levy"}, {"clause": "transfer"}], "proposers": [{"who": "body", "name": "Commons"}], "steps": [{"step": "body", "name": "Commons"}]}),
        json!({"type": "abolish", "name": "Sovereign"}),
    ]);
    let (commons, lords) = (body_id(&w, "Commons"), body_id(&w, "Lords"));
    assert!(run_until(&mut w, 14, |w| w.polity.body(commons).seats.len() == 5 && w.polity.body(lords).seats.len() == 3 && w.gov.elections.is_empty()), "{}", dump(&w));
    fn lords_against(w: &World, p: PersonId) -> f32 {
        let lords = w.polity.body_by_name(w.polity.town, "Lords").unwrap();
        if w.polity.body(lords).has_member(Actor::Person(p)) { -1.0 } else { 1.0 }
    }
    LEAN_BY.with(|l| l.set(Some(lords_against)));
    let member = persons(&w, commons).into_iter().find(|p| !w.polity.body(lords).has_member(Actor::Person(*p))).unwrap();
    // (A sponsor who cares would lobby the lords for their votes.)
    INDIFFERENT.with(|c| c.set(Some(member)));
    let id = propose(&mut w, member, "A Reform Act", vec![declaration("The franchise is widened.")]).unwrap();
    let money = propose(&mut w, member, "A Finance Act", vec![json!({"type": "levy", "base": "head", "rate": "0.1", "period": "week"})]).unwrap();
    assert!(run_until(&mut w, 20, |w| finished(w, id) && finished(w, money)), "{}", dump(&w));
    let b = bill(&w, id);
    assert_eq!(b.state, BillState::Passed, "{:#?}", b.history);
    assert!(b.history.iter().any(|h| h.contains("The Lords may overrule") || h.contains("Commons may overrule")), "{:#?}", b.history);
    assert_eq!(w.statute(b.statute.id).unwrap().passed_by, "votes of the Commons overruling a rejection");
    let m = bill(&w, money);
    assert_eq!(m.state, BillState::Passed, "{:#?}", m.history);
    assert!(!m.history.iter().any(|h| h.contains("Lords")), "a money bill is the Commons' alone: {:#?}", m.history);
    healthy(&w);
}

// ------------------------------------------------------------ the state's servants

/// An independent central bank: a state bank that takes deposits and lends, a governor appointed by the president
/// with the senate's consent for a term longer than the president's and removable only by two thirds of the
/// senate, a reserve requirement on every bank, and a rule for the coinage.
#[test]
fn an_independent_central_bank() {
    let mut w = town(59, 200);
    let president = w.present_adults()[6];
    charter(&mut w, "The Central Bank Act", vec![
        json!({"type": "office", "name": "President", "powers": ["appoint"], "holder": president.0.to_string(), "term_days": 40}),
        json!({"type": "body", "name": "Senate", "seats": 3, "selection": {"by": "election"}, "term_days": 40}),
        json!({"type": "office", "name": "Governor of the Bank", "selection": {"by": "appointment", "appointer": "President", "consent": ["Senate", 0.5]}, "term_days": 120,
            "removal": [{"step": "body", "name": "Senate", "threshold": 0.667}], "removal_by": [{"who": "body", "name": "Senate"}]}),
        json!({"type": "agency", "name": "Central Bank", "staff": 2, "head": "Governor of the Bank", "tasks": [{"task": "bank", "pays": 0.0002}, {"task": "lend", "rate": 0.001, "who": "is_adult", "limit": "100"}]}),
        json!({"type": "reserve", "ratio": "0.2"}),
        json!({"type": "mint", "amount": 50, "period": "year"}),
    ]);
    let governor = office_id(&w, "Governor of the Bank");
    assert!(w.firms.iter().any(|f| f.is_agency() && f.name == "Central Bank"), "the bank is founded");
    assert!(run_until(&mut w, 16, |w| holder(w, governor).is_some()), "{}", dump(&w));
    assert!(chronicle_has(&w, "The Senate consents"), "{}", dump(&w));
    assert!(w.polity.office(governor).def.term_days > w.polity.office(office_id(&w, "President")).def.term_days);
    healthy(&w);
}

/// The civil service by merit and by patronage: an examination; an audit office filled by whoever scores best; a
/// revenue service open only to those who pass; and a works department open to the mayor's clients.
#[test]
fn the_civil_service_by_merit_and_by_patronage() {
    let mut w = town(61, 200);
    let mayor = w.present_adults()[8];
    charter(&mut w, "The Civil Service Act", vec![
        json!({"type": "clerks", "count": 2}),
        json!({"type": "assessment", "name": "exam", "measures": "diligence", "who": "is_adult", "period": "once"}),
        json!({"type": "office", "name": "Auditor", "selection": {"by": "merit", "score": "score(\"exam\")"}, "term_days": 40}),
        json!({"type": "agency", "name": "Revenue Service", "staff": 3, "tasks": [{"task": "clerk"}], "eligibility": "tested(\"exam\") && score(\"exam\") > 0.5"}),
        json!({"type": "office", "name": "Mayor", "powers": ["appoint"], "holder": mayor.0.to_string()}),
        json!({"type": "status", "name": "client", "gain": [{"by": "appoint", "by_office": "Mayor", "count": 6}]}),
        json!({"type": "agency", "name": "Works Department", "staff": 3, "tasks": [{"task": "upkeep"}], "eligibility": "has(\"client\")"}),
    ]);
    let auditor = office_id(&w, "Auditor");
    let staffed = |w: &World, name: &str| w.firms.iter().any(|f| f.is_agency() && f.name == name && !f.staff.is_empty());
    assert!(run_until(&mut w, 20, |w| holder(w, auditor).is_some() && staffed(w, "Revenue Service") && staffed(w, "Works Department")), "{}", dump(&w));
    let a = holder(&w, auditor).unwrap();
    assert!(chronicle_has(&w, "on merit"), "{}", dump(&w));
    let best = w.present_adults().into_iter().map(|p| scope::person_num(&w, "score(\"exam\")", p, -1.0)).fold(f32::NEG_INFINITY, f32::max);
    assert!(scope::person_num(&w, "score(\"exam\")", a, -1.0) >= best - 1e-6, "the best score holds it");
    for f in w.firms.iter().filter(|f| f.is_agency() && (f.name == "Revenue Service" || f.name == "Works Department")) {
        let rule = if f.name == "Revenue Service" { "tested(\"exam\") && score(\"exam\") > 0.5" } else { "has(\"client\")" };
        assert!(f.staff.iter().all(|p| scope::person_bool(&w, rule, *p, false)), "{} hires only by its rule", f.name);
    }
    healthy(&w);
}
