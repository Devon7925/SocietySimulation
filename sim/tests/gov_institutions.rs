//! Government as institutions, on founded towns: elections of every kind, bills through their steps, vetoes and
//! overrides, consent to appointments, impeachment, recall, redistricting, judicial review, and the player losing
//! power by an amendment passed through procedure.
//!
//! `politics` (whose engineer gives people their political views) may still be stubs, so these tests give people
//! minds through the hook `gov::Minds` on `World::gov`: simple rules that read a person's age (their "side"), so
//! that what is tested is the institutions, not anyone's opinions.
use serde_json::json;
use society::gov::{self, Minds, Ruling, SeatRef};
use society::polity::*;
use society::statute::*;
use society::types::*;
use society::{engine, testkit, worldgen};
use std::cell::{Cell, RefCell};

// ------------------------------------------------------------ minds

thread_local! {
    /// People this old or older are on one side; the rest on the other.
    static CUTOFF: Cell<u32> = const { Cell::new(45) };
    /// Someone who leans against every bill (a president minded to veto, an official facing removal).
    static CONTRARY: Cell<Option<PersonId>> = const { Cell::new(None) };
    /// Every bill's lean for everyone else.
    static LEAN: Cell<f32> = const { Cell::new(1.0) };
    /// When set, the side is these people (a party's supporters) rather than the old.
    static BACKS: RefCell<Vec<PersonId>> = const { RefCell::new(Vec::new()) };
}

fn old(w: &World, p: PersonId) -> bool { w.person(p).age_on(w.day()) >= CUTOFF.with(|c| c.get()) as f32 }
fn side(w: &World, p: PersonId) -> usize { if backs(w, p) { 1 } else { 0 } }
fn backs(w: &World, p: PersonId) -> bool {
    BACKS.with(|b| { let v = b.borrow(); if v.is_empty() { old(w, p) } else { v.binary_search(&p).is_ok() } })
}
/// Everyone of age stands for whatever they may.
fn stand_all(_w: &mut World, _p: PersonId, _s: SeatRef) -> bool { true }
/// Some stand: one in three.
fn stand_some(_w: &mut World, p: PersonId, _s: SeatRef) -> bool { p.0 % 3 == 0 }
/// A voter likes candidates on their own side, a little more the lower their number (so ties never arise).
fn rate_by_side(w: &mut World, voter: PersonId, cand: PersonId, _sitting: bool) -> f32 {
    let base = if side(w, voter) == side(w, cand) { 1.0 } else { -1.0 };
    base - (cand.0 % 1000) as f32 * 1e-4
}
/// A voter's party: the one named for their side (by the party's leader's side).
fn rate_list_by_side(w: &mut World, voter: PersonId, party: PartyId) -> f32 {
    let Some(leader) = w.polity.parties[party.ix()].leader else { return -1.0 };
    if side(w, voter) == side(w, leader) { 1.0 } else { -1.0 }
}
fn lean(_w: &mut World, p: PersonId, _bill: BillId) -> f32 { if CONTRARY.with(|c| c.get()) == Some(p) { -1.0 } else { LEAN.with(|l| l.get()) } }

/// Nobody takes to the square. (With `life` real, a town's view of the statutes it lives under - and so its
/// protests and risings - follows how its first weeks go; a rising that repeals the frame under test is opinion,
/// which these tests leave out. `a_month_with_real_minds` keeps it in.)
fn stay_home(_w: &mut World, _p: PersonId) -> bool { false }

fn minds() -> Minds { Minds { will_stand: Some(stand_all), rate_candidate: Some(rate_by_side), rate_list: Some(rate_list_by_side), bill_lean: Some(lean), follows: None, office_worth: None, protests: Some(stay_home) } }

// ------------------------------------------------------------ the town and its days

fn town(seed: u64, population: u32) -> World {
    let mut w = worldgen::generate(seed, &Settings { population, forecast: ForecastMode::Experience, npc_legislation: false, immigration: false, ..Settings::default() });
    w.gov.minds = minds();
    CONTRARY.with(|c| c.set(None));
    LEAN.with(|l| l.set(1.0));
    BACKS.with(|b| b.borrow_mut().clear());
    w
}

/// `life` is not ours: here everyone who has a ballot casts it as soon as they have one.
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
        let day = w.day();
        engine::step(w);
        if w.day() != day { keep_health(w); }
        vote_all(w);
    }
    done(w)
}
/// `life` is not ours either: standing in for its healing (as `tests/common/synth.rs` does), health is brought back each
/// morning to what a body of that age keeps, so that the old do not die off for want of a want nobody tends.
fn keep_health(w: &mut World) {
    let day = w.day();
    for i in 0..w.persons.len() {
        if !w.persons[i].present { continue; }
        let p = w.persons[i].id;
        let keeps = (85.0 - (w.persons[i].age_on(day) - 45.0).max(0.0) * 0.6).clamp(30.0, 100.0);
        if society::life::want_now(w, p, Want::Health) < keeps {
            society::life::catch_up(w, p);
            w.persons[i].wants[Want::Health as usize] = keeps;
        }
    }
}
fn healthy(w: &World) {
    if std::env::var("GOV_DUMP").is_ok() { eprintln!("{}\n------", dump(w)); }
    let problems = testkit::check(w);
    assert!(problems.is_empty(), "{problems:#?}");
}
fn town_name(w: &World) -> String { w.polity.jur_name(w.polity.town).to_string() }
/// The player, still Sovereign, decrees a statute.
fn decree(w: &mut World, title: &str, clauses: Vec<Clause>) -> StatuteId {
    let mut s = Statute::draft(title, clauses);
    s.jurisdiction = town_name(w);
    gov::introduce(w, s, Actor::Player, BillKind::Enact, None).expect("the Sovereign decrees");
    w.statutes.last().unwrap().id
}
fn propose(w: &mut World, by: PersonId, title: &str, clauses: Vec<Clause>) -> Result<BillId, String> {
    let mut s = Statute::draft(title, clauses);
    s.jurisdiction = town_name(w);
    gov::introduce(w, s, Actor::Person(by), BillKind::Enact, None)
}
fn bill(w: &World, id: BillId) -> &Bill { w.polity.bills.iter().find(|b| b.id == id).expect("the bill is on record") }
fn finished(w: &World, id: BillId) -> bool { matches!(bill(w, id).state, BillState::Passed | BillState::Failed { .. }) }
fn persons(w: &World, b: BodyId) -> Vec<PersonId> { w.polity.body(b).members().filter_map(|a| match a { Actor::Person(p) => Some(p), _ => None }).collect() }
fn holder(w: &World, o: OfficeId) -> Option<PersonId> { match w.polity.office(o).holder { Some(Actor::Person(p)) => Some(p), _ => None } }
fn office(def: serde_json::Value) -> Clause { Clause::Office(serde_json::from_value(def).expect("an office")) }
fn body(def: serde_json::Value) -> Clause { Clause::Body(serde_json::from_value(def).expect("a body")) }
fn procedure(def: serde_json::Value) -> Clause { Clause::Procedure(serde_json::from_value(def).expect("a procedure")) }
fn chronicle_has(w: &World, needle: &str) -> bool { w.chronicle.iter().any(|c| c.text.contains(needle)) }
fn dump(w: &World) -> String { w.chronicle.iter().filter(|c| c.kind == "politics" || c.kind == "law").map(|c| format!("{:>5} {}", c.slot / SLOTS_PER_DAY, c.text)).collect::<Vec<_>>().join("\n") }

// ------------------------------------------------------------ mixed-member proportional

/// A New Zealand frame: a member for each district by plurality, and party list seats, compensatory, by
/// Sainte-Laguë with a 5% threshold waived for a list that wins a district, overhang kept.
#[test]
fn a_mixed_member_house_matches_the_party_vote() {
    let mut w = town(21, 260);
    // Three parties, one for each age band; everyone of age joins theirs.
    let adults = w.present_adults();
    let band = |w: &World, p: PersonId| { let a = w.person(p).age_on(w.day()); if a < 32.0 { 0 } else if a < 50.0 { 1 } else { 2 } };
    let mut parties = Vec::new();
    for b in 0..3 {
        let Some(founder) = adults.iter().copied().find(|p| band(&w, *p) == b) else { continue };
        let party = gov::found_party(&mut w, founder, &format!("Band {b}"));
        let joiners: Vec<PersonId> = adults.iter().copied().filter(|p| *p != founder && band(&w, *p) == b).collect();
        for p in joiners { gov::join_party(&mut w, p, Some(party)); }
        parties.push((b, party));
    }
    // Sides for the minds: a voter likes their own band's list and candidates.
    fn band_rate(w: &mut World, voter: PersonId, cand: PersonId, _: bool) -> f32 { if w.person(voter).civic.party == w.person(cand).civic.party { 1.0 - (cand.0 % 1000) as f32 * 1e-4 } else { -1.0 } }
    fn band_list(w: &mut World, voter: PersonId, party: PartyId) -> f32 { if w.person(voter).civic.party == Some(party) { 1.0 } else { -1.0 } }
    w.gov.minds.rate_candidate = Some(band_rate);
    w.gov.minds.rate_list = Some(band_list);
    // Everyone of age stands: a rule that picks people by number can leave a district with nobody standing, and what
    // is under test is how seats are shared, not who comes forward.
    w.gov.minds.will_stand = Some(stand_all);
    let districts = w.polity.children(w.polity.town).len() as u32;
    assert!(districts >= 2, "the founded town has districts");
    decree(&mut w, "The Representation Act", vec![body(json!({
        "name": "House", "term_days": 40,
        "groups": [
            {"name": "electorates", "seats": districts, "selection": {"by": "election", "method": "plurality"}, "constituency": {"kind": "each_district"}},
            {"name": "list", "seats": districts + 4, "compensatory": true, "selection": {"by": "election", "method": {"proportional": {"formula": "sainte_lague", "threshold": 0.05, "waiver_seats": 1, "overhang": true}}}}
        ]
    }))]);
    let house = w.polity.body_by_name(w.polity.town, "House").unwrap();
    assert!(run_until(&mut w, 8, |w| !w.polity.body(house).seats.is_empty() && w.gov.elections.is_empty()), "{}", dump(&w));
    healthy(&w);
    let seats = w.polity.body(house).seats.clone();
    let electorate_seats = seats.iter().filter(|s| s.group == 0).count() as u32;
    // The founding draws its quarters before anyone lives in them, and a quarter of farmland may have no one on its
    // roll: there the election is put off for want of candidates. Every district with voters returns a member.
    let lived_in = w.polity.children(w.polity.town).into_iter().filter(|d| w.households.iter().any(|h| !h.members.is_empty()
        && w.home_unit_of(h.id).is_some_and(|u| w.parcels[w.buildings[w.units[u.ix()].building.ix()].parcel.ix()].jur == *d)
        && h.members.iter().any(|m| w.person(*m).present && w.is_adult(*m)))).count() as u32;
    assert_eq!(electorate_seats, lived_in, "a member for every district with voters:\n{}", dump(&w));
    // The whole house matches the party vote: each party's share of seats is its share of the list vote among the
    // parties over the bar, as near as whole seats allow (more only by overhang).
    let total = seats.len() as f32;
    assert!(seats.len() as u32 >= lived_in + districts + 4 - 1, "the list seats are filled: {} seats", seats.len());
    let voted: Vec<PersonId> = w.present_adults();
    let votes: Vec<f32> = parties.iter().map(|(_, party)| voted.iter().filter(|p| w.person(**p).civic.party == Some(*party)).count() as f32).collect();
    let all: f32 = votes.iter().sum();
    let over: Vec<bool> = votes.iter().zip(&parties).map(|(v, (_, party))| *v / all >= 0.05 || seats.iter().any(|s| s.group == 0 && s.party == Some(*party))).collect();
    let counted: f32 = votes.iter().zip(&over).filter(|(_, o)| **o).map(|(v, _)| *v).sum();
    for (i, (_, party)) in parties.iter().enumerate() {
        let have = seats.iter().filter(|s| s.party == Some(*party)).count() as f32;
        let won = seats.iter().filter(|s| s.group == 0 && s.party == Some(*party)).count() as f32;
        if !over[i] { assert_eq!(have, 0.0); continue; }
        let due = votes[i] / counted * total;
        assert!(have >= won && (have - due).abs() <= 1.5 || have == won && won > due, "party {i}: {have} seats, {due:.2} due, {won} won in districts\n{}", dump(&w));
    }
    assert!(chronicle_has(&w, "The count for"), "{}", dump(&w));
    // Ballots were cast in person, once each.
    assert!(w.gov.elections.is_empty());
}

// ------------------------------------------------------------ a presidential frame

/// A United States frame: an elected president with a veto that both chambers must override by two thirds, a
/// house and a senate, a judge appointed by the president with the senate's consent, impeachment by the house and
/// trial by the senate, and a court that may strike what offends a right.
#[test]
fn a_presidential_frame_works_through_its_steps() {
    let mut w = town(7, 220);
    let town = w.polity.town;
    // The Sovereign lays down the frame and steps aside.
    decree(&mut w, "The Frame of Government", vec![
        Clause::Right(RightDef { name: "assembly".into(), protects: Protection::Conduct { action: Action::Protest, who: "true".into(), when: "true".into() } }),
        office(json!({"name": "President", "powers": ["appoint", "command"], "selection": {"by": "election", "method": "runoff"}, "term_days": 60, "holder": "",
            "removal": [{"step": "body", "name": "House", "threshold": 0.5}, {"step": "body", "name": "Senate", "threshold": 0.667}],
            "removal_by": [{"who": "body", "name": "House"}]})),
        body(json!({"name": "House", "seats": 5, "selection": {"by": "election", "method": "plurality"}, "term_days": 30})),
        body(json!({"name": "Senate", "seats": 3, "selection": {"by": "election", "method": "ranked"}, "term_days": 60})),
        office(json!({"name": "Judge", "powers": ["judge"], "selection": {"by": "appointment", "appointer": "President", "consent": ["Senate", 0.5]}, "holder": ""})),
        Clause::Court(CourtDef { mode: CourtMode::Judge { office: "Judge".into() }, review: true, seats: 0 }),
        procedure(json!({"proposers": [{"who": "body", "name": "House"}, {"who": "body", "name": "Senate"}],
            "steps": [{"step": "body", "name": "House"}, {"step": "body", "name": "Senate"}],
            "veto": {"office": "President", "overrides": [["House", 0.667], ["Senate", 0.667]]}})),
        Clause::Abolish { name: "Sovereign".into() },
    ]);
    assert_eq!(w.polity.player.deposed, 1, "the Sovereign stepped aside");
    let president = w.polity.office_by_name(town, "President").unwrap();
    let judge = w.polity.office_by_name(town, "Judge").unwrap();
    let house = w.polity.body_by_name(town, "House").unwrap();
    let senate = w.polity.body_by_name(town, "Senate").unwrap();
    assert!(run_until(&mut w, 14, |w| holder(w, president).is_some() && w.polity.body(house).seats.len() == 5 && w.polity.body(senate).seats.len() == 3), "{}", dump(&w));
    // The president names a judge; the senate consents at its sitting.
    assert!(run_until(&mut w, 10, |w| holder(w, judge).is_some()), "{}", dump(&w));
    assert!(chronicle_has(&w, "The Senate consents"), "{}", dump(&w));
    healthy(&w);

    // A bill passes both chambers; the president vetoes it; both chambers override.
    let pres = holder(&w, president).unwrap();
    CONTRARY.with(|c| c.set(Some(pres)));
    let sponsor = persons(&w, house).into_iter().find(|p| *p != pres).unwrap();
    let id = propose(&mut w, sponsor, "A Market Day Act", vec![Clause::Declaration { text: "Fridays are market days.".into(), rename_town: String::new() }]).unwrap();
    assert!(run_until(&mut w, 20, |w| finished(w, id)), "{}", dump(&w));
    let b = bill(&w, id);
    assert_eq!(b.state, BillState::Passed, "{:#?}", b.history);
    assert!(b.history.iter().any(|h| h.contains("forbade it")) && b.history.iter().any(|h| h.contains("override")), "{:#?}", b.history);
    assert_eq!(w.statute(b.statute.id).unwrap().passed_by, "votes overriding a veto");
    // With the chambers against it too, a veto stands.
    LEAN.with(|l| l.set(-1.0));
    let id2 = propose(&mut w, sponsor, "A Second Market Day Act", vec![Clause::Declaration { text: "Tuesdays too.".into(), rename_town: String::new() }]).unwrap();
    assert!(run_until(&mut w, 20, |w| finished(w, id2)), "{}", dump(&w));
    assert!(matches!(&bill(&w, id2).state, BillState::Failed { reason } if reason.contains("House")), "{:#?}", bill(&w, id2).history);
    LEAN.with(|l| l.set(1.0));

    // Impeachment by the house, conviction by the senate: the president is removed and an election called.
    let mover = persons(&w, house).into_iter().find(|p| *p != pres).unwrap();
    let outsider = w.present_adults().into_iter().find(|p| !persons(&w, house).contains(p)).unwrap();
    assert!(gov::move_removal(&mut w, Actor::Person(outsider), SeatRef::Office(president), None).is_err(), "only the House may impeach");
    let rid = gov::move_removal(&mut w, Actor::Person(mover), SeatRef::Office(president), None).unwrap();
    assert!(run_until(&mut w, 20, |w| finished(w, rid)), "{}", dump(&w));
    assert_eq!(bill(&w, rid).state, BillState::Passed, "{:#?}", bill(&w, rid).history);
    assert_ne!(holder(&w, president), Some(pres), "the president was removed");
    CONTRARY.with(|c| c.set(None));
    assert!(w.gov.elections.iter().any(|e| e.seat == SeatRef::Office(president)) || holder(&w, president).is_some(), "the office is filled again");
    healthy(&w);

    // A ban on protest offends the right of assembly; the judge strikes it.
    let ban = propose(&mut w, sponsor, "A Quiet Streets Act", testkit::ban(Action::Protest, "true", 2.0).clauses).unwrap();
    assert!(run_until(&mut w, 20, |w| finished(w, ban)), "{}", dump(&w));
    assert_eq!(bill(&w, ban).state, BillState::Passed, "{:#?}", bill(&w, ban).history);
    let sid = bill(&w, ban).statute.id;
    assert!(!society::law::offends(&w, w.statute(sid).unwrap()).is_empty());
    let j = holder(&w, judge).expect("a judge sits");
    {
        let charter = w.statutes.iter().find(|s| s.title == "The Frame of Government").unwrap().id;
        let p = &mut w.persons[j.ix()];
        p.prefs[Pref::Conformity] = 1.0;
        p.prefs[Pref::Esteem] = 0.0;
        p.prefs[Pref::Risk] = 1.0;
        p.trust = 1.0;
        p.set_opinion(sid, -1.0);
        p.set_opinion(charter, 1.0);
    }
    assert_eq!(gov::hear_challenge(&mut w, town, sid), Some(Ruling::Struck(vec![0])));
    assert!(!w.statute(sid).unwrap().clause_binds(0));
    // A statute that offends nothing is never taken to court.
    let fine = propose(&mut w, sponsor, "A Fair Act", vec![Clause::Declaration { text: "All is well.".into(), rename_town: String::new() }]).unwrap();
    assert!(run_until(&mut w, 20, |w| finished(w, fine)));
    let fsid = bill(&w, fine).statute.id;
    assert!(w.persons.iter().filter(|p| p.present).take(20).all(|p| !gov::bring_challenge(&mut w.clone(), p.id, fsid)));
    healthy(&w);
}

/// A court whose judge is the player does not rule by itself: the challenge waits on the player, who may strike
/// what offends or let it stand, and nothing else.
#[test]
fn the_player_sitting_as_judge_rules_on_a_challenge() {
    let mut w = town(7, 200);
    let town = w.polity.town;
    decree(&mut w, "The Bill of Rights", vec![
        Clause::Right(RightDef { name: "assembly".into(), protects: Protection::Conduct { action: Action::Protest, who: "true".into(), when: "true".into() } }),
        office(json!({"name": "Judge", "powers": ["judge"], "selection": {"by": "appointment", "appointer": "Sovereign"}, "holder": "player"})),
        Clause::Court(CourtDef { mode: CourtMode::Judge { office: "Judge".into() }, review: true, seats: 0 }),
    ]);
    let ban = decree(&mut w, "A Quiet Streets Act", testkit::ban(Action::Protest, "true", 2.0).clauses);
    let fair = decree(&mut w, "A Fair Act", vec![Clause::Declaration { text: "All is well.".into(), rename_town: String::new() }]);
    let who = w.present_adults()[0];
    let day = w.day();
    for sid in [ban, fair] { w.gov.challenges.push(gov::review::Challenge { court: town, statute: sid, challenger: who, filed_day: day, hearing_day: day + 1 }); }
    // The day of the hearing passes; nobody rules but the player.
    assert!(!run_until(&mut w, 3, |w| w.statute(ban).is_some_and(|s| !s.clause_binds(0))));
    assert!(w.gov.challenges.iter().any(|c| c.statute == ban), "the challenge waits on the player\n{}", dump(&w));
    assert!(chronicle_has(&w, "awaits the judgment of the player"), "{}", dump(&w));
    // What the player may not do.
    assert!(gov::player_rule(&mut w, town, fair, true).is_err(), "nothing in it offends");
    let other = w.polity.jurisdictions.iter().map(|j| j.id).find(|j| *j != town);
    if let Some(j) = other { assert!(gov::player_rule(&mut w, j, ban, true).is_err(), "not the player's court"); }
    // Let the fair act stand; strike the ban.
    assert!(gov::player_rule(&mut w, town, fair, false).is_ok());
    assert!(gov::player_rule(&mut w, town, ban, true).is_ok());
    assert!(!w.statute(ban).unwrap().clause_binds(0), "the ban is struck");
    assert!(w.statute(fair).unwrap().is_active());
    assert!(w.gov.challenges.is_empty());
    assert!(gov::player_rule(&mut w, town, ban, false).is_err(), "nothing left before the court");
    // A court whose judge is not the player is no business of the player's.
    let judge = w.polity.office_by_name(town, "Judge").unwrap();
    w.polity.offices[judge.ix()].holder = Some(Actor::Person(who));
    let ban2 = decree(&mut w, "A Second Quiet Streets Act", testkit::ban(Action::Protest, "true", 2.0).clauses);
    w.gov.challenges.push(gov::review::Challenge { court: town, statute: ban2, challenger: w.present_adults()[1], filed_day: w.day(), hearing_day: w.day() + 1 });
    assert!(gov::player_rule(&mut w, town, ban2, true).is_err());
    healthy(&w);
}

// ------------------------------------------------------------ redistricting

/// One member for each district, by plurality, and two parties, the Blue and the Gold, each putting up one member in
/// each district. A party's support keeps to neighbourhoods: the Blue's supporters are most of those living on the
/// town's west side and some on the east (as party support follows town and country, or street and estate), and every
/// voter backs the party they support. The Blue's share of the vote is its supporters' share of the town, which lines
/// do not change; how many seats that share wins is what lines change. Lines drawn for the Blue - the Gold's
/// supporters packed together, the Blue's own spread thin - win it more districts than lines drawn for the Gold,
/// which pack the Blue into as few as can be. Judged over ten towns (5 to 14): at the same share of the vote in each,
/// lines drawn each way part by at least two seats of seven on the mean (one town's gap runs from one to four with
/// where households happen to live), and equal lines fall between in at least eight of the ten. The assembly sits five days, so the lines are tried at the
/// election that follows their drawing, before many households have moved across them.
#[test]
fn redrawn_lines_change_who_is_returned() {
    let mut lines = Vec::new();
    let (mut gap, mut between) = (0i32, 0);
    for seed in 5u64..15 {
        let r = redraw_once(seed);
        let line = format!("seed {seed}: Blue share of voters {:.2} / {:.2} / {:.2}; Blue-majority districts {:?}; Blue seats on equal lines {}, drawn for the Blue {}, drawn for the Gold {}",
            r.share[0], r.share[1], r.share[2], r.majorities, r.won[0], r.won[1], r.won[2]);
        lines.push(line);
        let report = lines.join("\n");
        // The same share of the vote each time.
        assert!(r.share.iter().all(|x| (x - r.share[0]).abs() < 0.03), "the vote share holds while the lines move:\n{report}");
        gap += r.won[1] as i32 - r.won[2] as i32;
        if r.won[1] >= r.won[0] && r.won[2] <= r.won[0] { between += 1; }
    }
    let report = lines.join("\n");
    assert!(gap as f32 / 10.0 >= 2.0, "lines drawn for the Blue win it at least two more seats than lines drawn for the Gold, on the mean:\n{report}");
    assert!(between >= 8, "and equal lines fall between in at least eight towns of ten:\n{report}");
}
/// Districts where the side has a majority of the adults living there.
fn side_majorities(w: &World) -> usize {
    let ds: Vec<JurId> = w.polity.children(w.polity.town);
    let mut t = vec![(0usize, 0usize); ds.len()];
    for h in &w.households {
        let Some(u) = w.home_unit_of(h.id) else { continue };
        let j = w.parcels[w.buildings[w.units[u.ix()].building.ix()].parcel.ix()].jur;
        let Some(k) = ds.iter().position(|d| *d == j) else { continue };
        for m in &h.members { if w.person(*m).present && w.is_adult(*m) { if backs(w, *m) { t[k].0 += 1 } else { t[k].1 += 1 } } }
    }
    t.iter().filter(|(o, y)| o > y).count()
}
fn side_share(w: &World) -> f32 {
    let a = w.present_adults();
    a.iter().filter(|p| backs(w, **p)).count() as f32 / a.len().max(1) as f32
}
/// How far west someone lives (the centre of their home's lot), if they have a home.
fn home_x(w: &World, p: PersonId) -> Option<f32> {
    let u = w.home_unit_of(w.person(p).household)?;
    let r = w.parcels[w.buildings[w.units[u.ix()].building.ix()].parcel.ix()].rect;
    Some(r.x as f32 + r.w as f32 / 2.0)
}
fn redraw_once(seed: u64) -> Redraw {
    const N: u32 = 7;
    let mut w = town(seed, 300);
    // A town just founded is still finding its homes (with `life` and `housing` real, a quarter of its adults move
    // house in its first weeks): lines drawn on where people live mean something once it has settled.
    run_until(&mut w, 21, |_| false);
    // The Blue's supporters: four in five households of the western half, one in five of the eastern (by the
    // household's number, so whole households lean alike).
    let adults = w.present_adults();
    let mut xs: Vec<f32> = adults.iter().filter_map(|p| home_x(&w, *p)).collect();
    xs.sort_by(f32::total_cmp);
    let mid = xs[xs.len() / 2];
    let mut blue: Vec<PersonId> = adults.iter().copied().filter(|p| {
        let west = home_x(&w, *p).is_some_and(|x| x < mid);
        let h = w.person(*p).household.0 % 5;
        if west { h != 0 } else { h == 0 }
    }).collect();
    blue.sort_unstable();
    BACKS.with(|b| *b.borrow_mut() = blue.clone());
    // (Parties the law makes: they neither merge nor split, so each keeps its supporters.)
    let clause = |v: serde_json::Value| -> Clause { serde_json::from_value(v).expect("a clause") };
    decree(&mut w, "The Parties Act", vec![
        clause(json!({"type": "party", "name": "Blue"})), clause(json!({"type": "party", "name": "Gold"})),
        clause(json!({"type": "parties", "only": ["Blue", "Gold"], "stand": "parties"})),
    ]);
    let (ours, theirs) = (w.polity.party_by_name("Blue").unwrap(), w.polity.party_by_name("Gold").unwrap());
    for p in &adults { gov::join_party(&mut w, *p, Some(if blue.contains(p) { ours } else { theirs })); }
    decree(&mut w, "The Assembly Act", vec![
        Clause::Districts(DistrictsDef { under: String::new(), scheme: Scheme::Equal { count: N, by: Default::default() } }),
        body(json!({"name": "Assembly", "seats": N, "by_district": true, "selection": {"by": "election", "method": "plurality"}, "term_days": 5})),
    ]);
    let asm = w.polity.body_by_name(w.polity.town, "Assembly").unwrap();
    assert!(run_until(&mut w, 8, |w| w.polity.body(asm).seats.len() == N as usize && w.gov.elections.is_empty()), "{}", dump(&w));
    let won = |w: &World| w.polity.body(asm).seats.iter().filter(|s| s.party == Some(ours)).count();
    let (mut seats, mut majorities, mut share) = ([won(&w), 0, 0], [side_majorities(&w), 0, 0], [side_share(&w), 0.0, 0.0]);
    for (k, favour) in [(1, "party == \"Blue\""), (2, "party == \"Gold\"")] {
        let members_before = persons(&w, asm);
        decree(&mut w, &format!("The Lines Act {k}"), vec![Clause::Districts(DistrictsDef { under: String::new(), scheme: Scheme::Drawn { count: N, favour: favour.into() } })]);
        // Sitting members stay until the next election, which is held on the new lines.
        assert_eq!(persons(&w, asm), members_before);
        let start = w.day();
        assert!(run_until(&mut w, 20, |w| w.day() > start + 1 && w.polity.body(asm).seats.iter().all(|s| s.since_day > start) && w.polity.body(asm).seats.len() == N as usize), "{}", dump(&w));
        let districts: Vec<JurId> = w.polity.children(w.polity.town);
        assert!(w.polity.body(asm).seats.iter().all(|s| s.district.is_some_and(|d| districts.contains(&d))), "returned on the new lines");
        seats[k] = won(&w);
        majorities[k] = side_majorities(&w);
        share[k] = side_share(&w);
        healthy(&w);
    }
    Redraw { won: seats, majorities, share }
}
struct Redraw { won: [usize; 3], majorities: [usize; 3], share: [f32; 3] }

// ------------------------------------------------------------ recall

/// A council member is recalled by a petition and a vote of the people, and a by-election fills the seat.
#[test]
fn a_member_is_recalled_and_replaced() {
    let mut w = town(3, 200);
    decree(&mut w, "The Council Act", vec![body(json!({"name": "Council", "seats": 3, "selection": {"by": "election", "method": "plurality"}, "term_days": 90,
        "removal": [{"step": "referendum", "threshold": 0.5, "turnout": 0.2}],
        "removal_by": [{"who": "initiative", "signatures": 0.1}]}))]);
    let council = w.polity.body_by_name(w.polity.town, "Council").unwrap();
    assert!(run_until(&mut w, 8, |w| w.polity.body(council).seats.len() == 3 && w.gov.elections.is_empty()), "{}", dump(&w));
    let target = persons(&w, council)[0];
    CONTRARY.with(|c| c.set(Some(target)));
    let mover = w.present_adults().into_iter().find(|p| !persons(&w, council).contains(p)).unwrap();
    // Nobody would sign against them: no recall.
    LEAN.with(|l| l.set(0.0));
    assert!(gov::move_removal(&mut w, Actor::Person(mover), SeatRef::Body(council), Some(Actor::Person(target))).is_err());
    LEAN.with(|l| l.set(1.0));
    let rid = gov::move_removal(&mut w, Actor::Person(mover), SeatRef::Body(council), Some(Actor::Person(target))).unwrap();
    // The people vote on the day; anyone on the roll may.
    assert!(run_until(&mut w, 6, |w| w.gov.polls_today));
    assert!(gov::may_vote(&w, mover, rid));
    assert!(run_until(&mut w, 6, |w| finished(w, rid)), "{}", dump(&w));
    assert_eq!(bill(&w, rid).state, BillState::Passed, "{:#?}", bill(&w, rid).history);
    assert!(!w.polity.body(council).has_member(Actor::Person(target)));
    CONTRARY.with(|c| c.set(None));
    assert!(run_until(&mut w, 10, |w| w.polity.body(council).seats.len() == 3), "a by-election fills the seat\n{}", dump(&w));
    healthy(&w);
}

// ------------------------------------------------------------ the player loses power

/// The Sovereign sets up a council and lets constitutional amendments go to it and then to the people. The
/// council proposes to abolish the Sovereign; it passes both; the player is out.
#[test]
fn the_player_is_amended_out_of_power() {
    let mut w = town(13, 200);
    decree(&mut w, "The Council Act", vec![
        body(json!({"name": "Council", "seats": 5, "selection": {"by": "election", "method": "ranked"}, "term_days": 60})),
        procedure(json!({"constitutional": true, "proposers": [{"who": "office", "name": "Sovereign"}, {"who": "body", "name": "Council"}],
            "steps": [{"step": "body", "name": "Council", "threshold": 0.6}, {"step": "referendum", "threshold": 0.5}]})),
    ]);
    let council = w.polity.body_by_name(w.polity.town, "Council").unwrap();
    assert!(run_until(&mut w, 8, |w| w.polity.body(council).seats.len() == 5 && w.gov.elections.is_empty()), "{}", dump(&w));
    let member = persons(&w, council)[0];
    let id = propose(&mut w, member, "The Commonwealth Act", vec![
        Clause::Abolish { name: "Sovereign".into() },
        procedure(json!({"proposers": [{"who": "body", "name": "Council"}], "steps": [{"step": "body", "name": "Council"}]})),
    ]).unwrap();
    assert!(bill(&w, id).constitutional);
    assert_ne!(bill(&w, id).state, BillState::Passed, "it is not decreed");
    assert!(w.polity.has_power(Actor::Player, w.polity.town, Power::Decree), "the player rules until it passes");
    assert!(run_until(&mut w, 20, |w| finished(w, id)), "{}", dump(&w));
    let b = bill(&w, id);
    assert_eq!(b.state, BillState::Passed, "{:#?}", b.history);
    assert!(b.history.iter().any(|h| h.contains("Council")) && b.history.iter().any(|h| h.contains("people")), "{:#?}", b.history);
    assert_eq!(w.polity.player.deposed, 1);
    assert!(w.polity.offices_of(Actor::Player).is_empty());
    assert!(!gov::can_propose(&w, Actor::Player, w.polity.town, false));
    // The council now makes the laws alone.
    let law = propose(&mut w, member, "A Council Act", vec![Clause::Declaration { text: "The council sits.".into(), rename_town: String::new() }]).unwrap();
    assert!(run_until(&mut w, 10, |w| finished(w, law)));
    assert_eq!(bill(&w, law).state, BillState::Passed, "{:#?}", bill(&w, law).history);
    healthy(&w);
}

// ------------------------------------------------------------ the other ways of filling seats

/// Lots, co-optation, a college that is a body, a college of districts, staggered classes, inheritance, term
/// limits, early dissolution, and ratification by the districts' people.
#[test]
fn seats_are_filled_every_other_way_too() {
    let mut w = town(17, 240);
    let town = w.polity.town;
    let tn = town_name(&w);
    // A founder of a house: an adult with a grown child.
    let lord = w.present_adults().into_iter().find(|p| w.person(*p).children.iter().any(|c| w.persons[c.ix()].present && w.is_adult(*c))).expect("someone has a grown child");
    decree(&mut w, "The Many Ways Act", vec![
        office(json!({"name": "Doge", "selection": {"by": "lottery"}, "term_days": 5, "holder": ""})),
        body(json!({"name": "Guild", "seats": 3, "selection": {"by": "cooptation"}})),
        office(json!({"name": "Speaker", "selection": {"by": "indirect", "college": {"kind": "body", "name": "Guild"}}, "term_days": 30, "holder": ""})),
        office(json!({"name": "Governor", "selection": {"by": "indirect", "college": {"kind": "districts", "electors": "1", "winner_take_all": true, "method": "plurality"}}, "term_days": 30, "holder": ""})),
        body(json!({"name": "Senate", "term_days": 10, "groups": [{"name": "", "seats": 4, "classes": 2, "selection": {"by": "election", "method": "approval"}, "constituency": {"kind": "at_large"}}]})),
        office(json!({"name": "Laird", "selection": {"by": "heredity"}, "holder": lord.0.to_string()})),
        office(json!({"name": "Mayor", "selection": {"by": "election", "method": "borda"}, "term_days": 6, "term_limit": 1, "holder": "", "may_dissolve": ["Senate"]})),
        procedure(json!({"constitutional": true, "proposers": [{"who": "office", "name": "Mayor"}],
            "steps": [{"step": "districts", "share": 0.5, "by": {"kind": "referendum"}}]})),
    ]);
    let o = |w: &World, n: &str| w.polity.office_by_name(town, n).unwrap();
    let (doge, speaker, governor, laird, mayor) = (o(&w, "Doge"), o(&w, "Speaker"), o(&w, "Governor"), o(&w, "Laird"), o(&w, "Mayor"));
    let guild = w.polity.body_by_name(town, "Guild").unwrap();
    let senate = w.polity.body_by_name(town, "Senate").unwrap();
    assert!(run_until(&mut w, 10, |w| [doge, speaker, governor, mayor].iter().all(|x| holder(w, *x).is_some()) && w.polity.body(guild).seats.len() == 3 && w.polity.body(senate).seats.len() == 4), "{}", dump(&w));
    assert!(chronicle_has(&w, "drawn by lot") && chronicle_has(&w, "chosen by the sitting members"), "{}", dump(&w));
    assert!(chronicle_has(&w, "The count for Speaker") && chronicle_has(&w, "The count for Governor"), "{}", dump(&w));
    // The Speaker was chosen by the Guild's three members alone.
    assert!(w.chronicle.iter().any(|c| c.text.starts_with("The count for Speaker") && c.text.contains("of 3 votes cast")), "{}", dump(&w));
    healthy(&w);
    // Half the senate's seats come up at a time.
    let first: Vec<i32> = w.polity.body(senate).seats.iter().filter_map(|s| s.term_ends).collect();
    assert!(first.iter().min() < first.iter().max(), "staggered terms: {first:?}");
    // The laird steps down; the eldest child takes the seat.
    assert_eq!(holder(&w, laird), Some(lord));
    gov::seat(&mut w, laird, None, "stepped down");
    run_until(&mut w, 2, |w| holder(w, laird).is_some());
    let heir = holder(&w, laird).expect("an heir");
    assert!(w.person(lord).children.contains(&heir), "{}", dump(&w));
    // A mayor may serve only one term.
    let m1 = holder(&w, mayor).unwrap();
    let day = w.day();
    assert!(run_until(&mut w, 12, |w| holder(w, mayor).is_some_and(|h| h != m1) && w.day() > day), "{}", dump(&w));
    // The mayor sends the senate to the people early.
    let m2 = holder(&w, mayor).unwrap();
    assert!(gov::dissolve(&mut w, Actor::Player, senate).is_err());
    let when = w.day();
    gov::dissolve(&mut w, Actor::Person(m2), senate).unwrap();
    assert!(w.gov.elections.iter().any(|e| e.seat == SeatRef::Body(senate)));
    assert!(run_until(&mut w, 6, |w| w.polity.body(senate).seats.len() == 4 && w.polity.body(senate).seats.iter().all(|s| s.since_day > when)), "{}", dump(&w));
    healthy(&w);
    // An amendment the districts' people must ratify.
    let mut s = Statute::draft("The Herald Act", vec![office(json!({"name": "Herald", "holder": ""}))]);
    s.jurisdiction = tn;
    let m3 = holder(&w, mayor).unwrap();
    let id = gov::introduce(&mut w, s, Actor::Person(m3), BillKind::Enact, None).unwrap();
    assert!(run_until(&mut w, 8, |w| finished(w, id)), "{}", dump(&w));
    let b = bill(&w, id);
    assert_eq!(b.state, BillState::Passed, "{:#?}", b.history);
    assert!(b.history.iter().any(|h| h.contains("districts ratified")), "{:#?}", b.history);
    assert!(w.polity.office_by_name(town, "Herald").is_some());
    healthy(&w);
}

/// A field split three ways gives nobody a majority: the leading two meet in a second round.
#[test]
fn a_split_field_goes_to_a_second_round() {
    let mut w = town(29, 240);
    fn third(w: &World, p: PersonId) -> u32 { let a = w.person(p).age_on(w.day()); if a < 30.0 { 0 } else if a < 45.0 { 1 } else { 2 } }
    fn rate3(w: &mut World, voter: PersonId, cand: PersonId, _: bool) -> f32 { if third(w, voter) == third(w, cand) { 1.0 - (cand.0 % 1000) as f32 * 1e-4 } else { -0.5 - (cand.0 % 1000) as f32 * 1e-4 } }
    w.gov.minds.rate_candidate = Some(rate3);
    let counts: Vec<usize> = (0..3).map(|k| w.present_adults().iter().filter(|p| third(&w, **p) == k).count()).collect();
    let all: usize = counts.iter().sum();
    assert!(counts.iter().all(|c| c * 2 < all), "no third is a majority: {counts:?}");
    decree(&mut w, "The Provost Act", vec![office(json!({"name": "Provost", "selection": {"by": "election", "method": "runoff"}, "term_days": 30, "holder": ""}))]);
    let provost = w.polity.office_by_name(w.polity.town, "Provost").unwrap();
    assert!(run_until(&mut w, 12, |w| holder(w, provost).is_some()), "{}", dump(&w));
    assert!(chronicle_has(&w, "second round"), "{}", dump(&w));
    healthy(&w);
}

/// A player living as a townsperson marks that person's ballot as they say: the field in the order they gave,
/// whatever the person would have thought of the candidates.
#[test]
fn a_possessing_player_marks_their_own_ballot() {
    let mut w = town(17, 200);
    w.gov.minds.will_stand = Some(stand_some);
    decree(&mut w, "The Warden Act", vec![office(json!({"name": "Warden", "selection": {"by": "election", "method": "ranked"}, "term_days": 30, "holder": ""}))]);
    let warden = w.polity.office_by_name(w.polity.town, "Warden").unwrap();
    let me = w.present_adults().into_iter().find(|p| p.0 % 3 != 0).unwrap();
    // (The player is still Sovereign, so may not `possess` by the front door; the ballot is what is tested here.)
    w.polity.player.possessing = Some(me);
    // Everyone, latest-born first (by number): the order the person's own lights would never give.
    let mut order = w.present_adults();
    order.sort_by_key(|p| std::cmp::Reverse(p.0));
    w.polity.player.overrides.ballots = vec![("warden".to_string(), order.clone())];
    assert!(run_until(&mut w, 12, |w| w.gov.elections.iter().any(|e| e.seat == SeatRef::Office(warden) && e.ballots.iter().any(|b| b.voter == me))), "{}", dump(&w));
    let e = w.gov.elections.iter().find(|e| e.seat == SeatRef::Office(warden)).unwrap();
    let mine: Vec<PersonId> = e.ballots.iter().find(|b| b.voter == me).unwrap().ranking.iter().map(|c| e.candidates[*c as usize].person).collect();
    let field: Vec<PersonId> = order.iter().copied().filter(|p| e.candidates.iter().any(|c| c.person == *p)).collect();
    assert!(field.len() >= 2, "a field to choose from");
    assert_eq!(mine, field, "the ballot ranks the field as the player said");
    healthy(&w);
}

// ------------------------------------------------------------ the player's part

/// A bill the council passes waits on the Sovereign's assent; a seat in the Sovereign's gift waits on the player.
#[test]
fn the_player_assents_and_appoints() {
    let mut w = town(37, 200);
    decree(&mut w, "The Advice Act", vec![
        body(json!({"name": "Council", "seats": 3, "selection": {"by": "election", "method": "plurality"}, "term_days": 60})),
        office(json!({"name": "Clerk of the Rolls", "selection": {"by": "appointment", "appointer": "Sovereign"}, "holder": ""})),
        procedure(json!({"proposers": [{"who": "office", "name": "Sovereign"}, {"who": "body", "name": "Council"}],
            "steps": [{"step": "body", "name": "Council"}, {"step": "assent", "office": "Sovereign"}]})),
    ]);
    let council = w.polity.body_by_name(w.polity.town, "Council").unwrap();
    let clerk = w.polity.office_by_name(w.polity.town, "Clerk of the Rolls").unwrap();
    assert!(run_until(&mut w, 8, |w| w.polity.body(council).seats.len() == 3 && !gov::pending_appointments(w).is_empty()), "{}", dump(&w));
    let pick = w.present_adults()[5];
    assert!(gov::player_appoint(&mut w, SeatRef::Body(council), pick).is_err());
    gov::player_appoint(&mut w, SeatRef::Office(clerk), pick).unwrap();
    assert_eq!(holder(&w, clerk), Some(pick));
    let member = persons(&w, council)[0];
    let id = propose(&mut w, member, "A Lamp Act", vec![Clause::Declaration { text: "Lamps are lit at dusk.".into(), rename_town: String::new() }]).unwrap();
    assert!(gov::player_assent(&mut w, id, true).is_err(), "nothing waits on the player yet");
    assert!(run_until(&mut w, 10, |w| matches!(bill(w, id).state, BillState::Assent { .. })), "{:#?}", bill(&w, id).history);
    gov::player_assent(&mut w, id, true).unwrap();
    assert_eq!(bill(&w, id).state, BillState::Passed);
    assert_eq!(w.statute(bill(&w, id).statute.id).unwrap().passed_by, "assent of the Sovereign");
    healthy(&w);
}

// ------------------------------------------------------------ for politics

/// What `politics` asks of the institutions: who a removal removes, unseating a member, filling a vacancy now,
/// parties that empty dissolve, and the right to propose reaching down into districts.
#[test]
fn the_institutions_serve_politics() {
    let mut w = town(43, 200);
    let town = w.polity.town;
    decree(&mut w, "The Board Act", vec![
        body(json!({"name": "Board", "seats": 3, "selection": {"by": "election", "method": "plurality"}, "term_days": 60,
            "removal": [{"step": "body", "name": "Board"}], "removal_by": [{"who": "body", "name": "Board"}]})),
        office(json!({"name": "Warden", "selection": {"by": "lottery"}, "holder": ""})),
        procedure(json!({"proposers": [{"who": "body", "name": "Board"}], "steps": [{"step": "body", "name": "Board"}]})),
    ]);
    let board = w.polity.body_by_name(town, "Board").unwrap();
    let warden = w.polity.office_by_name(town, "Warden").unwrap();
    assert!(run_until(&mut w, 8, |w| w.polity.body(board).seats.len() == 3 && w.gov.elections.is_empty()), "{}", dump(&w));
    let members = persons(&w, board);
    let rid = gov::move_removal(&mut w, Actor::Person(members[0]), SeatRef::Body(board), Some(Actor::Person(members[1]))).unwrap();
    assert_eq!(gov::removal_of(&w, rid), Some((SeatRef::Body(board), Some(Actor::Person(members[1])))));
    gov::unseat(&mut w, board, Actor::Person(members[2]), "overthrown");
    assert!(!w.polity.body(board).has_member(Actor::Person(members[2])));
    // A vacancy is filled at once when asked.
    gov::seat(&mut w, warden, None, "resigned");
    gov::fill_vacancy(&mut w, warden);
    assert!(holder(&w, warden).is_some());
    // The Board's right to propose reaches down into a district with no procedure of its own.
    let district = w.polity.children(town)[0];
    assert!(gov::can_propose(&w, Actor::Person(members[0]), district, false));
    assert!(!gov::can_propose(&w, Actor::Person(members[2]), district, false));
    // A party whose last member leaves is gone.
    let party = gov::found_party(&mut w, members[0], "The Few");
    gov::join_party(&mut w, members[0], None);
    assert!(w.polity.parties[party.ix()].dissolved);
    healthy(&w);
}

/// With nobody's mind scripted: the real `politics` decides who stands, how people vote and lean. The
/// institutions run a month of a council and its elections without breaking the town's books.
#[test]
fn a_month_with_real_minds() {
    let mut w = town(47, 250);
    w.gov.minds = Minds::default();
    w.settings.npc_legislation = true;
    decree(&mut w, "The Council Act", vec![
        body(json!({"name": "Council", "seats": 5, "selection": {"by": "election", "method": "ranked"}, "term_days": 14, "by_district": false})),
        office(json!({"name": "Mayor", "selection": {"by": "election", "method": "runoff"}, "term_days": 21, "holder": ""})),
        procedure(json!({"proposers": [{"who": "body", "name": "Council"}, {"who": "office", "name": "Mayor"}], "steps": [{"step": "body", "name": "Council"}, {"step": "assent", "office": "Mayor"}]})),
    ]);
    for _ in 0..4 { run_until(&mut w, 7, |_| false); healthy(&w); }
    assert!(chronicle_has(&w, "An election for the Council") || chronicle_has(&w, "Nobody stood"), "{}", dump(&w));
    if std::env::var("GOV_DUMP").is_ok() { eprintln!("bills: {:#?}", w.polity.bills.iter().map(|b| (b.statute.title.clone(), b.state.clone())).collect::<Vec<_>>()); }
}

// ------------------------------------------------------------ trust from what one did

/// Live the rest of the day twice: as it is, and with nobody remembering any part they took in making law. What
/// each person's trust comes to the next morning, in the one and the other.
fn night_with_and_without_acts(w: &mut World) -> (Vec<f32>, Vec<f32>) {
    let mut twin = w.clone();
    for p in twin.persons.iter_mut() { p.civic.acts.clear(); }
    for x in [&mut *w, &mut twin] { let day = x.day(); while x.day() == day { engine::step(x); vote_all(x); } }
    (w.persons.iter().map(|p| p.trust).collect(), twin.persons.iter().map(|p| p.trust).collect())
}
/// Those old enough to vote in these tests (the rest have no ballot, and so do nothing).
const VOTERS: &str = "age >= 35";

/// Trust comes from having helped bring about a change one thinks good, not from voting as such: those whose
/// ballot carried a law they like gain trust the night it takes effect, and those who did nothing do not.
#[test]
fn a_ballot_that_carries_a_law_one_likes_builds_trust() {
    let mut w = town(5, 200);
    decree(&mut w, "Laws by the people", vec![procedure(json!({"proposers": [{"who": "initiative", "signatures": 0.0}], "steps": [{"step": "referendum", "franchise": VOTERS, "threshold": 0.5, "turnout": 0.2}]}))]);
    let sponsor = w.present_adults()[0];
    let id = propose(&mut w, sponsor, "Quiet in the square", vec![testkit::ban(Action::Protest, "true", 1.0).clauses[0].clone()]).expect("the people may propose");
    assert!(run_until(&mut w, 6, |w| finished(w, id)), "{}", dump(&w));
    assert_eq!(bill(&w, id).state, BillState::Passed, "{:#?}", bill(&w, id).history);
    let sid = bill(&w, id).statute.id;
    assert!(w.statute(sid).is_some_and(|s| s.is_active()));
    // Everyone thinks well of it (their minds here are scripted).
    let adults = w.present_adults();
    for p in &adults { w.person_mut(*p).set_opinion(sid, 0.8); }
    let voted: Vec<bool> = w.persons.iter().map(|p| p.civic.acts.iter().any(|a| a.kind == gov::ActKind::Ballot && a.sid == sid && a.for_it)).collect();
    let acted: Vec<bool> = w.persons.iter().map(|p| !p.civic.acts.is_empty()).collect();
    let (with, without) = night_with_and_without_acts(&mut w);
    let (mut voters, mut idle) = (0, 0);
    for p in adults.iter().filter(|p| **p != sponsor && w.persons[p.ix()].present) {
        let d = with[p.ix()] - without[p.ix()];
        if voted[p.ix()] {
            voters += 1;
            assert!(d > 0.02 && d < 0.04 + 1e-4, "{} voted for a law they like: trust {d:+}", w.person(*p).full_name());
        } else if !acted[p.ix()] {
            idle += 1;
            assert!(d.abs() < 1e-6, "{} did nothing, yet trust moved {d:+}", w.person(*p).full_name());
        }
    }
    assert!(voters > 20 && idle > 20, "{voters} voters, {idle} who did nothing");
    healthy(&w);
}

/// A member who votes a bill through that they think well of gains trust; so, a little, do those who voted them in.
#[test]
fn a_member_who_votes_through_a_law_they_like_gains_trust() {
    let mut w = town(9, 200);
    decree(&mut w, "The Council Act", vec![
        body(json!({"name": "Council", "seats": 3, "selection": {"by": "election", "method": "plurality", "franchise": VOTERS}, "term_days": 28})),
        procedure(json!({"proposers": [{"who": "body", "name": "Council"}], "steps": [{"step": "body", "name": "Council"}]})),
    ]);
    let council = w.polity.body_by_name(w.polity.town, "Council").unwrap();
    assert!(run_until(&mut w, 8, |w| w.polity.body(council).seats.len() == 3 && w.gov.elections.is_empty()), "{}", dump(&w));
    let members = persons(&w, council);
    let id = propose(&mut w, members[0], "Quiet in the square", vec![testkit::ban(Action::Protest, "true", 1.0).clauses[0].clone()]).expect("a member may propose");
    assert!(run_until(&mut w, 8, |w| finished(w, id)), "{}", dump(&w));
    assert_eq!(bill(&w, id).state, BillState::Passed, "{:#?}", bill(&w, id).history);
    let sid = bill(&w, id).statute.id;
    let adults = w.present_adults();
    for p in &adults { w.person_mut(*p).set_opinion(sid, 0.8); }
    let elected: Vec<bool> = w.persons.iter().map(|p| p.civic.acts.iter().any(|a| a.kind == gov::ActKind::Elected)).collect();
    let acted: Vec<bool> = w.persons.iter().map(|p| !p.civic.acts.is_empty()).collect();
    let (with, without) = night_with_and_without_acts(&mut w);
    let d = |p: PersonId| with[p.ix()] - without[p.ix()];
    for m in &members[1..] { assert!(d(*m) > 0.03, "member {} voted it through: trust {:+}", w.person(*m).full_name(), d(*m)); }
    assert!(d(members[0]) > d(members[1]), "the one who drafted it gains most");
    let (mut voters, mut idle) = (0, 0);
    for p in adults.iter().filter(|p| !members.contains(p) && w.persons[p.ix()].present) {
        if elected[p.ix()] { voters += 1; assert!(d(*p) > 0.005 && d(*p) < 0.02, "{:+}", d(*p)); }
        else if !acted[p.ix()] { idle += 1; assert!(d(*p).abs() < 1e-6); }
    }
    assert!(voters > 20 && idle > 20, "{voters} voters, {idle} who did nothing");
    healthy(&w);
}

// ------------------------------------------------------------ force

/// An office held by force goes to the commander of the strongest armed following whose hands will follow them.
#[test]
fn the_strongest_following_takes_an_office_held_by_force() {
    let mut w = town(31, 240);
    fn loyal(_: &World, _: PersonId, _: PersonId) -> bool { true }
    fn coveted(_: &World, _: PersonId, _: SeatRef) -> f32 { 1.0 }
    w.gov.minds.follows = Some(loyal);
    w.gov.minds.office_worth = Some(coveted);
    // The founding watch is put under a captain from its own ranks. (A commander from outside its ranks becomes its
    // manager without joining its staff, which `testkit::check` objects to: not this module's to mend.)
    let squad = w.polity.squads.iter().find(|s| !s.disbanded).expect("the town keeps a watch").clone();
    let captain = w.firms[squad.firm.ix()].staff[0];
    let mut watch = squad.def.clone();
    watch.commander = "Captain".into();
    watch.armed = true;
    let name = watch.name.clone();
    decree(&mut w, "The Guard Act", vec![
        office(json!({"name": "Captain", "holder": captain.0.to_string()})),
        Clause::Unit(watch),
        office(json!({"name": "Protector", "selection": {"by": "force"}, "holder": ""})),
    ]);
    let protector = w.polity.office_by_name(w.polity.town, "Protector").unwrap();
    let hands = |w: &World| w.polity.squad_by_name(&name).map(|s| w.firms[w.polity.squads[s.ix()].firm.ix()].staff.len()).unwrap_or(0);
    assert!(run_until(&mut w, 20, |w| holder(w, protector).is_some()), "the guard has {} hands; squads {:?}\n{}", hands(&w), w.polity.squads.iter().map(|s| (s.def.name.clone(), s.def.commander.clone(), w.firms[s.firm.ix()].staff.len())).collect::<Vec<_>>(), dump(&w));
    assert_eq!(holder(&w, protector), Some(captain), "{}", dump(&w));
    assert!(chronicle_has(&w, "took the office of Protector"), "{}", dump(&w));
    healthy(&w);
}

// ------------------------------------------------------------ what it costs

/// Government's own cost per person-day, on a polling day and on other days, in a town with a mixed-member house,
/// a president, a senate and a reviewing court. Run with `--ignored --nocapture` on a release build.
#[test]
#[ignore]
fn what_government_costs() {
    let pop: u32 = std::env::var("GOV_POP").ok().and_then(|s| s.parse().ok()).unwrap_or(1000);
    let mut w = town(41, pop);
    // GOV_REAL=1: people's own minds (`politics`), whose cost is then counted in too.
    if std::env::var("GOV_REAL").is_ok() { w.gov.minds = Minds::default(); }
    let districts = w.polity.children(w.polity.town).len() as u32;
    decree(&mut w, "The Frame", vec![
        office(json!({"name": "President", "powers": ["appoint"], "selection": {"by": "election", "method": "runoff"}, "term_days": 60, "holder": ""})),
        body(json!({"name": "House", "term_days": 40, "groups": [
            {"name": "electorates", "seats": districts, "selection": {"by": "election", "method": "plurality"}, "constituency": {"kind": "each_district"}},
            {"name": "list", "seats": districts + 4, "compensatory": true, "selection": {"by": "election", "method": {"proportional": {"formula": "sainte_lague", "threshold": 0.05}}}}]})),
        body(json!({"name": "Senate", "seats": 6, "selection": {"by": "election", "method": "ranked"}, "term_days": 60})),
        office(json!({"name": "Judge", "powers": ["judge"], "selection": {"by": "appointment", "appointer": "President", "consent": ["Senate", 0.5]}, "holder": ""})),
        Clause::Court(CourtDef { mode: CourtMode::Judge { office: "Judge".into() }, review: true, seats: 0 }),
        procedure(json!({"proposers": [{"who": "body", "name": "House"}], "steps": [{"step": "body", "name": "House"}, {"step": "body", "name": "Senate"}], "veto": {"office": "President", "overrides": [["House", 0.667]]}})),
    ]);
    // Government's work through one day, as the engine and `life` would ask for it: the morning, every slot, the
    // night; ballots cast by all who have one; and everyone asking hourly whether their seat summons them.
    let gov_day = |w: &World| -> (f64, u32) {
        let mut x = w.clone();
        let adults = x.present_adults().len() as u32;
        let ids: Vec<PersonId> = x.persons.iter().filter(|p| p.present).map(|p| p.id).collect();
        let mut parts = [0.0f64; 4];
        let mut lap = |i: usize, t: std::time::Instant| parts[i] += t.elapsed().as_secs_f64() * 1e6;
        for _ in 0..SLOTS_PER_DAY {
            let t = std::time::Instant::now();
            if x.slot_of_day() == 0 { x.day_begun = x.day(); gov::start_of_day(&mut x); }
            lap(0, t);
            let t = std::time::Instant::now();
            vote_all(&mut x);
            lap(1, t);
            let t = std::time::Instant::now();
            if x.slot_of_day() % SLOTS_PER_HOUR == 0 { for p in &ids { std::hint::black_box(gov::summons(&x, *p)); } }
            lap(2, t);
            let t = std::time::Instant::now();
            gov::on_slot(&mut x);
            if x.slot_of_day() == SLOTS_PER_DAY - 1 { gov::end_of_day(&mut x); }
            lap(3, t);
            x.slot += 1;
        }
        eprintln!("  (morning {:.0} us, ballots {:.0} us, summons {:.0} us, slots and night {:.0} us)", parts[0], parts[1], parts[2], parts[3]);
        (parts.iter().sum::<f64>(), adults)
    };
    let whole_day = |w: &World| -> f64 { let mut x = w.clone(); let t = std::time::Instant::now(); engine::run_days(&mut x, 1); t.elapsed().as_secs_f64() * 1e6 };
    let to_day = |w: &mut World, d: i32| { while w.day() < d || w.slot_of_day() != 0 { engine::step(w); vote_all(w); } };
    let people = |w: &World| w.persons.iter().filter(|p| p.present).count() as f64;
    to_day(&mut w, 3);
    assert!(w.gov.elections.iter().any(|e| e.poll_day == 3), "day 3 is polling day");
    let (poll, adults) = gov_day(&w);
    let n = people(&w);
    eprintln!("polling day: government {:.2} us/person-day ({} people, {adults} adults, {} elections)", poll / n, n, w.gov.elections.len());
    to_day(&mut w, 10);
    let mut ordinary = Vec::new();
    for d in 10..17 { to_day(&mut w, d); ordinary.push(gov_day(&w).0 / people(&w)); }
    let whole = whole_day(&w) / people(&w);
    eprintln!("other days: government {:.3} us/person-day (each of a week: {:?}); the whole engine {:.1} us/person-day", ordinary.iter().sum::<f64>() / 7.0, ordinary.iter().map(|x| (x * 1000.0).round() / 1000.0).collect::<Vec<_>>(), whole);
    healthy(&w);
}
