//! Politics: what townspeople decide about their government. `life` is still mostly a stub here, so where a test
//! needs what life would do (opinions of statutes, trust worn down, people going to the square) it plays that part
//! itself and says so.
use society::forecast::{self, Change};
use society::gov::{self, politics, Proposal};
use society::polity::{Actor, Bill, BillKind, BillState, Seat};
use society::statute::*;
use society::testkit::{self, TOWN};
use society::types::*;
use society::worldgen;

fn town(seed: u64) -> World {
    let mut w = worldgen::generate(seed, &Settings { population: 300, ..Settings::default() });
    w.settings.forecast = ForecastMode::Experience;
    w
}

fn levy(title: &str, base: LevyBase, rate: &str, who: &str) -> Statute {
    Statute::draft(title, vec![Clause::Levy(Levy { label: title.into(), base, rate: rate.into(), who: who.into(), good: String::new(), what: "true".into(), place: String::new(), evasion_fine_multiple: 2.0, evasion_jail_days: 0.0 })])
}
fn stipend(title: &str, amount: f32, who: &str) -> Statute {
    Statute::draft(title, vec![Clause::Transfer(Transfer { label: title.into(), amount: amount.to_string(), period: Period::Day, who: who.into(), shortfall: Shortfall::Prorate })])
}

/// A bill before the town, as the institutions would hold it (they are not yet written: it is put there directly).
fn bill(w: &mut World, s: Statute, kind: BillKind, target: Option<StatuteId>) -> BillId {
    let id = BillId(w.polity.next_bill.max(1));
    w.polity.next_bill = id.0 + 1;
    let mut s = s;
    if kind == BillKind::Enact { s.id = society::law::next_id(w); }
    w.polity.bills.push(Bill { id, kind, statute: s, target, sponsor: Actor::Player, jur: TOWN, constitutional: false, step: 0, state: BillState::Queued, introduced_day: w.day(), history: Vec::new(), forecast: None });
    id
}

fn next_day(w: &mut World) { w.slot += SLOTS_PER_DAY; }

#[test]
fn a_voter_rates_the_candidate_who_would_serve_them_higher() {
    let (mut w, t) = testkit::tiny_world();
    let voter = t.owner;
    // A levy the voter pays: one candidate would strike it, the other would lay another on the voter's kind.
    let sid = society::law::enact(&mut w, levy("Levy on owners", LevyBase::Income, "0.3", "is_owner"), "test");
    let strike = Proposal { kind: BillKind::Repeal, statute: w.statute(sid).unwrap().clone(), target: Some(sid) };
    let more = Proposal { kind: BillKind::Enact, statute: levy("Second levy on owners", LevyBase::Income, "0.3", "is_owner"), target: None };
    let day = w.day();
    let other = t.idle;
    let before = [politics::rate_candidate(&mut w, voter, t.tenant, false), politics::rate_candidate(&mut w, voter, t.lender, false),
        politics::rate_candidate(&mut w, other, t.tenant, false), politics::rate_candidate(&mut w, other, t.lender, false)];
    for (cand, pr) in [(t.tenant, strike), (t.lender, more)] {
        w.politics.platforms.push(politics::Platform { person: cand, jur: TOWN, day, proposal: Some(pr), value: 0.1, job: None });
    }
    let good = politics::rate_candidate(&mut w, voter, t.tenant, false) - before[0];
    let bad = politics::rate_candidate(&mut w, voter, t.lender, false) - before[1];
    assert!(good > 0.0 && bad < 0.0, "the platform that strikes the voter's levy lifts its candidate ({good}); the one that adds to it sinks its own ({bad})");
    // A voter the levy does not touch is moved much less.
    let g2 = politics::rate_candidate(&mut w, other, t.tenant, false) - before[2];
    let b2 = politics::rate_candidate(&mut w, other, t.lender, false) - before[3];
    assert!((good - bad) > (g2 - b2), "the gap is the payer's interest: {} vs {}", good - bad, g2 - b2);
    // Views of the statutes in force: one who sees them as the voter does is aligned with them.
    let a = society::law::enact(&mut w, testkit::ban(Action::Forage, "true", 2.0), "test");
    for (p, v) in [(voter, -0.8), (t.tenant, -0.7), (t.lender, 0.8)] { w.person_mut(p).opinions.push((a, v)); w.person_mut(p).opinions.push((sid, v)); }
    assert!(politics::alignment(&w, voter, t.tenant) > politics::alignment(&w, voter, t.lender));
    assert!(testkit::check(&w).is_empty());
}

#[test]
fn bill_leans_follow_self_interest_and_care_for_others_shifts_them() {
    let (mut w, t) = testkit::tiny_world();
    let on_owners = bill(&mut w, levy("Levy on owners", LevyBase::Income, "0.2", "is_owner"), BillKind::Enact, None);
    let payer = politics::bill_lean(&mut w, t.owner, on_owners);
    let untouched = politics::bill_lean(&mut w, t.tenant, on_owners);
    assert!(payer < 0.0, "an owner should lean against a levy on owners: {payer}");
    assert!(payer < untouched, "the payer leans further against it ({payer}) than one it does not touch ({untouched})");
    // A stipend for the old: the elder leans for it; the keeper, who lives with the elder, leans for it the more the
    // more they care for family.
    let for_old = bill(&mut w, stipend("Stipend for the old", 3.0, "is_elder"), BillKind::Enact, None);
    let elder = politics::bill_lean(&mut w, t.elder, for_old);
    assert!(elder > 0.0, "the elder should favour a stipend for the old: {elder}");
    w.person_mut(t.keeper).prefs[Pref::Family] = 0.0;
    w.person_mut(t.keeper).prefs[Pref::Community] = 0.0;
    let cold = politics::bill_lean(&mut w, t.keeper, for_old);
    w.person_mut(t.keeper).prefs[Pref::Family] = 1.0;
    let warm = politics::bill_lean(&mut w, t.keeper, for_old);
    assert!(warm > cold, "care for kin should lift the lean: {cold} -> {warm}");
    // Repealing the levy: the payer favours it.
    let sid = society::law::enact(&mut w, levy("Standing levy on owners", LevyBase::Income, "0.2", "is_owner"), "test");
    let st = w.statute(sid).unwrap().clone();
    let repeal = bill(&mut w, st, BillKind::Repeal, Some(sid));
    assert!(politics::bill_lean(&mut w, t.owner, repeal) > 0.0);
}

#[test]
fn nobody_favours_a_bill_that_hurts_them_without_cause() {
    let (mut w, t) = testkit::tiny_world();
    let p = t.owner;
    for k in [Pref::Family, Pref::Community, Pref::Fairness, Pref::Autonomy, Pref::Security] { w.person_mut(p).prefs[k] = 0.0; }
    let b = bill(&mut w, levy("Levy on everyone", LevyBase::Income, "0.1", "true"), BillKind::Enact, None);
    assert!(politics::bill_lean(&mut w, p, b) < 0.0);
}

#[test]
fn a_drafters_bill_serves_them_by_forecast() {
    let mut w = town(3);
    let mut found = 0;
    for p in w.present_adults().into_iter().step_by(37).take(6) {
        let Some(pr) = politics::draft_for(&mut w, p, TOWN, true, false, true) else { continue };
        found += 1;
        let care = politics::care_set(&w, p);
        let change = match pr.kind { BillKind::Repeal => Change::Repeal(pr.target.unwrap()), _ => Change::Enact(pr.statute.clone()) };
        let f = forecast::now(&w, &change);
        let v = politics::reading(&mut w, p, &care, &pr, Some(&f));
        assert!(v > 0.0, "{} drafted \"{}\", which by their own reading does them and theirs no good ({v})", w.person(p).full_name(), pr.statute.title);
        if pr.kind == BillKind::Enact { assert!(society::law::validate(&w, &pr.statute).is_empty(), "{:?}", society::law::validate(&w, &pr.statute)); }
    }
    assert!(found >= 2, "most people find something worth proposing ({found} of 6)");
}

#[test]
fn drafts_vary_across_people_and_worlds() {
    let mut titles: Vec<Vec<String>> = Vec::new();
    for seed in [5u64, 6] {
        let mut w = town(seed);
        let mut here = Vec::new();
        for p in w.present_adults().into_iter().step_by(23).take(10) {
            if let Some(pr) = politics::draft_for(&mut w, p, TOWN, true, true, false) { here.push(pr.statute.title.clone()); }
        }
        let mut distinct = here.clone();
        distinct.sort();
        distinct.dedup();
        println!("seed {seed}: {here:#?}");
        assert!(distinct.len() >= 3, "ten people of seed {seed} should not all want the same few things: {here:?}");
        titles.push(distinct);
    }
    assert_ne!(titles[0], titles[1], "two worlds should not draft the same bills");
    // Preferences steer a person's draft: the same person with other tastes looks elsewhere.
    let mut w = town(5);
    let p = w.present_adults()[3];
    let before: Vec<String> = politics::survey(&w, p, TOWN).into_iter().take(10).map(|x| x.statute.title).collect();
    for k in 0..N_PARTS { let v = w.person(p).prefs.0[k]; w.person_mut(p).prefs.0[k] = 1.0 - v; }
    let after: Vec<String> = politics::survey(&w, p, TOWN).into_iter().take(10).map(|x| x.statute.title).collect();
    assert_ne!(before, after);
}

/// Life's part, played here: everyone who means to protest goes to the square (and is counted out today).
fn a_day_of_protest(w: &mut World) -> u32 {
    let mut out = 0;
    for p in w.present_adults() {
        if politics::wants_to_protest(w, p) { w.person_mut(p).civic.out_today = true; out += 1; }
    }
    politics::night(w);
    next_day(w);
    politics::morning(w);
    out
}

#[test]
fn a_harsh_statute_brings_grudges_protest_and_a_rising_that_unseats_the_player() {
    let mut w = town(8);
    w.settings.npc_legislation = false;
    let sovereign = w.polity.offices.iter().find(|o| o.holder == Some(Actor::Player)).map(|o| o.id).expect("the player rules a founded town");
    let harsh = levy("The Great Exaction", LevyBase::Wealth, "0.2", "true");
    let bid = gov::introduce(&mut w, harsh, Actor::Player, BillKind::Enact, None).expect("the sovereign decrees");
    let sid = w.polity.bills.iter().find(|b| b.id == bid).unwrap().statute.id;
    assert!(w.statute(sid).is_some_and(|s| s.is_active()), "a decree is law at once");
    // Life's part: those who live under it come to hate it, and lose faith in whoever rules them.
    let adults = w.present_adults();
    for p in &adults { let per = w.person_mut(*p); per.opinions.push((sid, -0.9)); per.trust = 0.15; }
    let mild = society::law::enact(&mut w, testkit::ban(Action::Forage, "true", 1.0), "test");
    for p in &adults { w.person_mut(*p).opinions.push((mild, -0.2)); }
    let g = politics::grudges(&w, adults[0]);
    assert!(g.contains(&sid) && !g.contains(&mild), "a view below the grudge line is held against the government, a mild one is not: {g:?}");
    assert!(politics::grievance(&w, adults[0]) > 0.3);
    // The watch stands down: its people side with the town (weak enforcement).
    for e in society::enforce::enforcers_of(&w, TOWN) { w.person_mut(e).opinions.push((sid, -0.9)); }
    let mut outs = Vec::new();
    for _ in 0..12 {
        outs.push(a_day_of_protest(&mut w));
        if w.gov.unrest.toppled > 0 { break; }
    }
    println!("out each day: {outs:?}; risings {} toppled {}", w.gov.unrest.risings, w.gov.unrest.toppled);
    assert!(outs[0] as f32 > 0.25 * adults.len() as f32, "a hated statute fills the square: {outs:?} of {}", adults.len());
    assert!(w.gov.unrest.risings >= 1, "days of full squares under a weak watch end in a rising");
    assert!(w.gov.unrest.toppled >= 1, "and it carries the day");
    assert!(!w.statute(sid).unwrap().is_active(), "the rebels strike what they rose against");
    assert_ne!(w.polity.office(sovereign).holder, Some(Actor::Player), "the player who decreed it is turned out");
    assert!(!w.polity.holds_any(Actor::Player), "and holds nothing now: they look on");
    assert!(w.polity.player.deposed >= 1);
    // What follows stands: the statute struck and those who made it turned out, the square empties and the town
    // does not rise again on the old quarrel.
    let after: Vec<u32> = (0..21).map(|_| a_day_of_protest(&mut w)).collect();
    println!("out each day after: {after:?}");
    assert_eq!(w.gov.unrest.risings, 1, "the town does not rise again at once: {after:?}");
    assert!((after[7..].iter().copied().max().unwrap_or(0) as f32) < 0.05 * adults.len() as f32, "the square empties: {after:?}");
    let problems = testkit::check(&w);
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn a_crowd_with_no_quarrel_stays_home() {
    let mut w = town(9);
    let adults = w.present_adults();
    for p in &adults { w.person_mut(*p).trust = 0.8; }
    let out = adults.iter().filter(|p| politics::wants_to_protest(&mut w, **p)).count();
    assert_eq!(out, 0, "nobody goes to the square with nothing to hold against the government");
}

/// A founded town with a council of five, seated by hand (elections are the institutions'), that may propose laws.
fn council_town(seed: u64) -> (World, Vec<PersonId>) {
    let mut w = town(seed);
    w.settings.npc_legislation = true;
    let council: BodyDef = serde_json::from_value(serde_json::json!({ "name": "Council", "seats": 5, "selection": { "by": "election" }, "term_days": 90 })).unwrap();
    let b = gov::apply_body(&mut w, TOWN, &council, None);
    let members: Vec<PersonId> = w.present_adults().into_iter().step_by(29).take(5).collect();
    for m in &members { w.polity.body_mut(b).seats.push(Seat { member: Actor::Person(*m), group: 0, district: None, class: 0, party: None, since_day: 0, term_ends: None }); }
    let mut proc = w.polity.jur(TOWN).procedure.clone();
    proc.proposers.push(Proposer::Body { name: "Council".into() });
    gov::apply_procedure(&mut w, TOWN, &proc);
    (w, members)
}

/// Run politics' morning and night alone for some days: (us per person-day in the mornings, at night).
fn politics_days(w: &mut World, days: u32) -> (f64, f64) {
    let people = w.present().len() as f64;
    let (mut tm, mut tn) = (0.0, 0.0);
    for _ in 0..days {
        let t0 = std::time::Instant::now();
        politics::morning(w);
        tm += t0.elapsed().as_secs_f64();
        let slot = w.slot;
        w.slot = slot + SLOTS_PER_DAY - 1;
        let t0 = std::time::Instant::now();
        politics::night(w);
        tn += t0.elapsed().as_secs_f64();
        w.slot = slot + SLOTS_PER_DAY;
    }
    (tm * 1e6 / (people * days as f64), tn * 1e6 / (people * days as f64))
}

#[test]
fn a_council_drafts_and_the_cost_is_small() {
    let (mut w, members) = council_town(12);
    let days = 28;
    let (m, n) = politics_days(&mut w, days);
    let us = m + n;
    let tally = w.politics.tally;
    println!("politics: {us:.2} us per person-day over {days} days (mornings {m:.2}, nights {n:.2}); {tally:?}");
    assert!(tally.drafts_begun >= 3, "council members sit down to draft: {tally:?}");
    assert!(tally.introduced + tally.repeals_introduced >= 1, "and some bring a bill: {tally:?}");
    let bills: Vec<&Bill> = w.polity.bills.iter().filter(|b| matches!(b.sponsor, Actor::Person(p) if members.contains(&p))).collect();
    for b in &bills { println!("  {} ({:?}) by {:?}", b.statute.title, b.kind, b.sponsor); }
    assert!(us < 40.0, "politics should cost little a person-day: {us:.2}");
    assert!(testkit::check(&w).is_empty());
}

#[test]
fn will_stand_weighs_the_seat() {
    let mut w = town(14);
    let council: BodyDef = serde_json::from_value(serde_json::json!({ "name": "Council", "seats": 5, "selection": { "by": "election" }, "term_days": 90, "salary": 3.0 })).unwrap();
    let b = gov::apply_body(&mut w, TOWN, &council, None);
    let mut proc = w.polity.jur(TOWN).procedure.clone();
    proc.proposers.push(Proposer::Body { name: "Council".into() });
    gov::apply_procedure(&mut w, TOWN, &proc);
    let adults = w.present_adults();
    let standing: Vec<PersonId> = adults.iter().copied().filter(|p| politics::will_stand(&mut w, *p, gov::SeatRef::Body(b))).collect();
    println!("{} of {} stand", standing.len(), adults.len());
    assert!(!standing.is_empty(), "someone wants a paid seat that makes laws");
    assert!(standing.len() < adults.len() / 2, "but not most people");
    // Those who stand care more for standing, or less for their ease, than those who do not.
    let mean = |v: &[PersonId], k: Pref| v.iter().map(|p| w.person(*p).prefs[k]).sum::<f32>() / v.len().max(1) as f32;
    let rest: Vec<PersonId> = adults.iter().copied().filter(|p| !standing.contains(p)).collect();
    assert!(mean(&standing, Pref::Esteem) - mean(&standing, Pref::Leisure) > mean(&rest, Pref::Esteem) - mean(&rest, Pref::Leisure));
}

/// The search covers the clause space this world allows, and what it drafts is law that could be enacted.
#[test]
fn the_search_covers_the_clause_space_and_drafts_valid_law() {
    let (w, members) = council_town(15);
    let all = politics::survey(&w, members[1], TOWN);
    let mut kinds: Vec<&str> = all.iter().flat_map(|p| p.statute.clauses.iter().map(|c| c.kind())).collect();
    kinds.sort();
    kinds.dedup();
    println!("{} drafts kept of kinds {kinds:?}", all.len());
    // Everything generated, before the screen: every kind of clause politics writes, and all of it valid.
    let mut bad = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for pr in politics::candidates(&w, members[1], TOWN) {
        for c in &pr.statute.clauses { let k = c.kind().to_string(); if !seen.contains(&k) { seen.push(k); } }
        if pr.kind == BillKind::Enact {
            let e = society::law::validate(&w, &pr.statute);
            if !e.is_empty() { bad.push(format!("{}: {e:?}", pr.statute.title)); }
        }
    }
    seen.sort();
    println!("generated kinds {seen:?}; {} invalid", bad.len());
    for b in bad.iter().take(20) { println!("  {b}"); }
    for k in ["levy", "transfer", "subsidy", "price", "conduct", "status", "event", "research", "agency", "zone", "districts", "plan", "repeal", "office", "body", "procedure"] {
        assert!(seen.iter().any(|s| s == k), "the search writes {k} clauses: {seen:?}");
    }
    assert!(bad.is_empty(), "drafts must be valid law: {bad:#?}");
}

/// A season of the whole engine with a council seated by hand (until elections are held by the institutions):
/// what it drafts and brings. Run with --ignored --nocapture.
#[test]
#[ignore]
fn a_season_with_a_council() {
    let (mut w, members) = council_town(21);
    let t0 = std::time::Instant::now();
    society::engine::run_days(&mut w, 90);
    let secs = t0.elapsed().as_secs_f64();
    let people = w.present().len() as f64;
    println!("90 days in {secs:.1}s ({:.1} us per person-day, whole engine); {:?}", secs * 1e6 / (people * 90.0), w.politics.tally);
    for b in w.polity.bills.iter().filter(|b| matches!(b.sponsor, Actor::Person(p) if members.contains(&p))) {
        println!("  day {}: {} ({:?}) - {:?}", b.introduced_day, b.statute.title, b.kind, b.state);
    }
    let parties: Vec<(String, usize)> = w.polity.parties.iter().filter(|p| !p.dissolved).map(|p| (p.name.clone(), p.members.len())).collect();
    println!("parties: {parties:?}");
    let problems = testkit::check(&w);
    assert!(problems.is_empty(), "{problems:#?}");
}

/// Where the time goes (run with --ignored --nocapture).
#[test]
#[ignore]
fn cost_breakdown() {
    for npc in [false, true] {
        let (mut w, members) = council_town(12);
        w.settings.npc_legislation = npc;
        let (m, n) = politics_days(&mut w, 28);
        println!("npc legislation {npc}: mornings {m:.2}, nights {n:.2} us per person-day");
        let t0 = std::time::Instant::now();
        let k = politics::survey(&w, members[0], TOWN).len();
        println!("  one survey: {:.2} ms, {k} drafts kept", t0.elapsed().as_secs_f64() * 1e3);
    }
}

#[test]
fn who_takes_up_arms_behind_a_commander_follows_from_grievance_nerve_and_loyalty() {
    let (mut w, t) = testkit::tiny_world();
    // The keeper holds no office: following them is a rising against the government.
    assert!(!w.polity.holds_any(Actor::Person(t.keeper)));
    let set = |w: &mut World, trust: f32, risk: f32, conformity: f32| {
        let p = w.person_mut(t.idle);
        p.trust = trust;
        p.prefs[Pref::Risk] = risk;
        p.prefs[Pref::Conformity] = conformity;
    };
    set(&mut w, 0.0, 1.0, 0.0);
    assert!(politics::follows(&w, t.idle, t.keeper), "the aggrieved and bold go with them");
    set(&mut w, 1.0, 0.0, 1.0);
    assert!(!politics::follows(&w, t.idle, t.keeper), "the content and wary stay home");
    assert!(politics::follows(&w, t.keeper, t.keeper));
}
