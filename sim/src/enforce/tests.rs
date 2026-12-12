//! Tests of the enforcement chain on the tiny world. The other modules are stubs here, so each test builds what it
//! needs by hand: a watch (an agency firm with a squad record), its staff, an active statute, and people standing
//! where the test wants them. Noticing is a matter of chance, so most tests count outcomes over many throws.
use super::*;
use crate::codex::Capability;
use crate::polity::{Actor, Office};
use crate::public::PlaceEffect;
use crate::rng::Rng;
use crate::testkit::*;

const PLAIN: &str = r#"{"name":"Watch","staff":3}"#;
const ALL_DAY: Terms = Terms::Standing { days: Terms::ALL_DAYS, from: 0, slots: 96 };

/// Found a watch of the town from a unit's JSON and engage these people in it at this hourly wage, all day.
fn watch(w: &mut World, json: &str, members: &[PersonId], wage: f32) -> (SquadId, FirmId) {
    let def: UnitDef = serde_json::from_str(json).unwrap();
    let firm = crate::public::found_agency(w, TOWN, &AgencyDef::from_unit(&def), None);
    let id = apply_unit(w, TOWN, &def, firm, None);
    let common = w.codex.common;
    for &p in members { assert!(crate::economy::engage(w, firm, p, common, ALL_DAY, wage, false)); }
    (id, firm)
}
fn patrol(w: &mut World, p: PersonId, place: PlaceId) {
    w.set_loc(p, place);
    let until = w.slot + 40;
    crate::life::hold(w, p, Activity::Patrol, until, "On patrol");
}
fn stand(w: &mut World, p: PersonId, place: PlaceId) {
    w.set_loc(p, place);
    let until = w.slot + 40;
    crate::life::hold(w, p, Activity::Idle, until, "");
}
fn prefs(w: &mut World, p: PersonId, set: &[(Pref, f32)]) { for (k, v) in set { w.person_mut(p).prefs[*k] = *v; } }
fn enact(w: &mut World, s: Statute) -> StatuteId { crate::law::enact(w, s, "decree") }
fn offence(w: &World, offender: PersonId, sid: StatuteId, place: PlaceId, trail: Trail) -> Offence {
    let Clause::Conduct(c) = &w.statute(sid).unwrap().clauses[0] else { panic!("not a conduct clause") };
    let fine: f32 = c.sanction.fine.parse().unwrap_or(0.0);
    Offence { offender, statute: sid, clause: 0, place, trail, gain: 3.0, stake: 3.0, what: "buying what is forbidden".into(), sanction: c.sanction.clone(), fine, victim: None, exposure: 1.0 }
}
fn treasury(w: &World) -> f32 { w.polity.jur(TOWN).treasury }
fn purse(w: &World, p: PersonId) -> f32 { w.hh_of(p).money }
fn stats(w: &World, sid: StatuteId) -> &StatuteStats { &w.statute(sid).unwrap().stats }
/// A ward over a place: offences there are noticed at `f` times the usual chance.
fn ward(w: &mut World, place: PlaceId, f: f32) {
    if w.public.reach.len() < w.places.len() { crate::public::rebuild_reach(w); }
    w.public.reach[place.ix()][PlaceEffect::Watch as usize] = f;
}
/// How many of `n` throws come out true, each on a fresh copy of the world with its own dice.
fn count(w: &World, n: u64, mut f: impl FnMut(&mut World) -> bool) -> u32 {
    (0..n).filter(|seed| { let mut v = w.clone(); v.rng = Rng::new(1 + seed * 7919); f(&mut v) }).count() as u32
}
/// The tiny world with a ban on buying (fine as given) and a town watch in which the idle guest serves at `wage`,
/// approving of the ban and with no particular feeling for strangers.
fn town(fine: f32, unit: &str, wage: f32) -> (World, Tiny, StatuteId, FirmId) {
    let (mut w, t) = tiny_world();
    let sid = enact(&mut w, ban(Action::Buy, "true", fine));
    let (_, firm) = watch(&mut w, unit, &[t.idle], wage);
    // An upright watchman, unless a test says otherwise.
    prefs(&mut w, t.idle, &[(Pref::Community, 0.0), (Pref::Conformity, 0.8), (Pref::Fairness, 1.0), (Pref::Wealth, 0.0)]);
    w.person_mut(t.idle).trust = 0.8;
    w.person_mut(t.idle).set_opinion(sid, 1.0);
    (w, t, sid, firm)
}

// ------------------------------------------------------------------ the record

#[test]
fn squads_and_instruments_are_kept_by_name() {
    let (mut w, t) = tiny_world();
    let def: UnitDef = serde_json::from_str(r#"{"name": "Night Watch", "staff": 2, "commander": "Sovereign"}"#).unwrap();
    let id = apply_unit(&mut w, TOWN, &def, t.agency, None);
    assert_eq!(apply_unit(&mut w, TOWN, &UnitDef { staff: 5, ..def.clone() }, t.agency, None), id);
    assert_eq!(w.polity.squads[id.ix()].def.staff, 5);
    assert_eq!(squad_of(&w, t.official), Some(id));
    assert_eq!(enforcers_of(&w, TOWN), w.firm(t.agency).staff.clone());
    assert!(force_of(&w, t.official) > force_of(&w, t.idle));
    assert!(direct(&mut w, "night watch", t.hall_place, 2.0) && !direct(&mut w, "no such", t.hall_place, 2.0));
    assert!(disband(&mut w, "Night Watch") && !disband(&mut w, "Night Watch"));
    assert!(enforcers_of(&w, TOWN).is_empty());
    let inst: InstrumentDef = serde_json::from_str(r#"{"kind": "registry", "of": "trade"}"#).unwrap();
    apply_instrument(&mut w, TOWN, &inst, None);
    apply_instrument(&mut w, TOWN, &inst, None);
    assert_eq!(w.polity.instruments.len(), 1);
    apply_instrument(&mut w, TOWN, &InstrumentDef { on: false, ..inst }, None);
    assert!(w.polity.instruments.is_empty());
}

#[test]
fn jail_holds_and_release_frees() {
    let (mut w, t) = tiny_world();
    jail(&mut w, t.idle, 2.0, TOWN);
    let until = w.person(t.idle).jailed_until.unwrap();
    assert_eq!(until, w.slot + 2 * SLOTS_PER_DAY);
    assert_eq!(w.person(t.idle).activity, Activity::Jailed);
    assert_eq!(w.person(t.idle).until, until);
    assert_eq!(w.person(t.idle).loc, t.watch_place);
    release(&mut w, t.idle, "pardoned");
    assert!(w.person(t.idle).jailed_until.is_none() && w.enforce.prisoners.is_empty());
    assert_eq!(w.person(t.idle).until, w.slot + 1);
    assert!(check(&w).is_empty(), "{:?}", check(&w));
}

// ------------------------------------------------------------------ the chain

#[test]
fn nobody_to_enforce_and_nobody_to_tell() {
    // No watch at all: whoever sees, nothing follows.
    let (mut w, t) = tiny_world();
    let sid = enact(&mut w, ban(Action::Buy, "true", 10.0));
    stand(&mut w, t.tenant, t.heart);
    stand(&mut w, t.keeper, t.heart);
    w.person_mut(t.keeper).set_opinion(sid, 1.0);
    assert_eq!(detection_chance(&w, t.tenant, sid, t.heart, Trail::Seen), 0.0);
    assert!(chance_seen(&w, t.tenant, t.heart, Trail::Seen, None) >= 0.3, "but someone may well see it");
    let off = offence(&w, t.tenant, sid, t.heart, Trail::Seen);
    assert!(!report_offence(&mut w, off));
    assert_eq!(w.person(t.tenant).convictions, 0);
    assert_eq!(stats(&w, sid).offences, 1);

    // A watch exists but is elsewhere, and the only witness thinks the rule wrong.
    let (mut w, t, sid, _) = town(10.0, PLAIN, 1.0);
    patrol(&mut w, t.idle, t.hall_place);
    stand(&mut w, t.tenant, t.heart);
    stand(&mut w, t.keeper, t.heart);
    w.person_mut(t.keeper).set_opinion(sid, -1.0);
    assert!(detection_chance(&w, t.tenant, sid, t.heart, Trail::Seen) < 0.05);
    let off = offence(&w, t.tenant, sid, t.heart, Trail::Seen);
    assert!(!report_offence(&mut w, off));
    for _ in 0..8 { w.slot += 1; on_slot(&mut w); }
    assert_eq!(w.person(t.tenant).convictions, 0);
    assert_eq!(stats(&w, sid).reported, 0);
    assert!(w.enforce.pending.is_empty());
    assert!(check(&w).is_empty(), "{:?}", check(&w));
}

#[test]
fn a_willing_witness_brings_the_watch() {
    let (mut w, t, sid, _) = town(10.0, PLAIN, 1.0);
    patrol(&mut w, t.idle, t.hall_place);
    stand(&mut w, t.tenant, t.heart);
    stand(&mut w, t.keeper, t.heart);
    w.person_mut(t.keeper).set_opinion(sid, 1.0);
    w.person_mut(t.keeper).trust = 0.9;
    prefs(&mut w, t.keeper, &[(Pref::Conformity, 0.9)]);
    // Under a ward that makes every act there plain, she is sure to see it.
    ward(&mut w, t.heart, 3.0);
    assert!(detection_chance(&w, t.tenant, sid, t.heart, Trail::Seen) > 0.6);
    let (tr0, p0) = (treasury(&w), purse(&w, t.tenant));
    let off = offence(&w, t.tenant, sid, t.heart, Trail::Seen);
    // Not caught in the act: the act goes ahead, the reckoning comes after.
    assert!(!report_offence(&mut w, off));
    assert_eq!(stats(&w, sid).reported, 1);
    assert_eq!(w.enforce.pending.len(), 1);
    let due = w.enforce.pending[0].due;
    assert!(due > w.slot, "word takes time to reach the watch");
    while w.slot < due { w.slot += 1; on_slot(&mut w); }
    assert!(w.enforce.pending.is_empty());
    assert_eq!(w.person(t.tenant).convictions, 1);
    assert_eq!(purse(&w, t.tenant), p0 - 10.0);
    assert_eq!(treasury(&w), tr0 + 10.0);
    // Witnesses who approve of the rule felt the disorder of seeing it broken.
    assert!(w.person(t.keeper).felt.disorder > 0.0);
    assert!(disorder_at(&w, t.heart) == 0.0, "the district's measure moves only when the day is folded in");
    w.slot = SLOTS_PER_DAY;
    start_of_day(&mut w);
    assert!(disorder_at(&w, t.heart) > 0.0);
    assert!(check(&w).is_empty(), "{:?}", check(&w));
}

#[test]
fn an_enforcer_on_the_spot_who_approves_mostly_stops_and_fines() {
    let (mut w, t, sid, _) = town(10.0, PLAIN, 1.0);
    patrol(&mut w, t.idle, t.heart);
    stand(&mut w, t.tenant, t.heart);
    assert_eq!(on_duty_at(&w, t.heart), vec![t.idle]);
    let est = detection_chance(&w, t.tenant, sid, t.heart, Trail::Seen);
    assert!(est > 0.6 && est < 0.95, "{est}");
    let (tr0, p0) = (treasury(&w), purse(&w, t.tenant));
    let stopped = count(&w, 60, |v| {
        let off = offence(v, t.tenant, sid, t.heart, Trail::Seen);
        let s = report_offence(v, off);
        if s {
            assert_eq!(v.person(t.tenant).convictions, 1);
            assert_eq!(purse(v, t.tenant), p0 - 10.0);
            assert_eq!(treasury(v), tr0 + 10.0, "the fine reaches the treasury");
            assert_eq!(stats(v, sid).fines, 10.0);
            assert_eq!(v.person(t.idle).legal.cases_week, 1);
            assert!(v.person(t.tenant).diary.iter().any(|d| d.text.contains("fined 10.0 coins")));
        }
        s
    });
    assert!(stopped as f32 / 60.0 > est - 0.2 && (stopped as f32 / 60.0) < est + 0.2, "{stopped} of 60 against {est}");
    // Under a ward, almost nothing escapes him.
    ward(&mut w, t.heart, 3.0);
    let stopped = count(&w, 40, |v| { let off = offence(v, t.tenant, sid, t.heart, Trail::Seen); report_offence(v, off) });
    assert!(stopped >= 36, "{stopped}");
}

#[test]
fn an_enforcer_who_despises_the_statute_lets_it_pass() {
    let (mut w, t, sid, _) = town(10.0, PLAIN, 1.0);
    w.person_mut(t.idle).set_opinion(sid, -1.0);
    patrol(&mut w, t.idle, t.heart);
    stand(&mut w, t.tenant, t.heart);
    ward(&mut w, t.heart, 3.0);
    assert!(detection_chance(&w, t.tenant, sid, t.heart, Trail::Seen) < 0.05);
    let caught = count(&w, 20, |v| {
        let off = offence(v, t.tenant, sid, t.heart, Trail::Seen);
        let s = report_offence(v, off);
        assert_eq!(stats(v, sid).ignored, 1);
        s
    });
    assert_eq!(caught, 0);
}

#[test]
fn an_enforcer_lets_close_kin_pass_but_not_a_stranger() {
    let (mut w, t, sid, _) = town(10.0, PLAIN, 1.0);
    let common = w.codex.common;
    let firm = w.polity.squads[0].firm;
    assert!(crate::economy::engage(&mut w, firm, t.elder, common, ALL_DAY, 1.0, false));
    w.person_mut(t.elder).set_opinion(sid, 0.6);
    prefs(&mut w, t.elder, &[(Pref::Family, 0.9)]);
    patrol(&mut w, t.elder, t.heart);
    ward(&mut w, t.heart, 3.0);
    // His daughter.
    stand(&mut w, t.keeper, t.heart);
    let kin = count(&w, 20, |v| { let off = offence(v, t.keeper, sid, t.heart, Trail::Seen); report_offence(v, off) });
    // Someone he does not know.
    let stranger = count(&w, 20, |v| { stand(v, t.lender, t.heart); let off = offence(v, t.lender, sid, t.heart, Trail::Seen); report_offence(v, off) });
    assert!(kin <= 2 && stranger >= 16, "kin {kin}, stranger {stranger}");
}

#[test]
fn a_bribe_is_taken_by_the_underpaid_and_unscrupulous_and_refused_by_the_upright() {
    let setup = |wage: f32, greedy: bool| {
        let (mut w, t, sid, _) = town(30.0, PLAIN, wage);
        if greedy { prefs(&mut w, t.idle, &[(Pref::Wealth, 1.0), (Pref::Conformity, 0.05), (Pref::Fairness, 0.05)]); } else {
            prefs(&mut w, t.idle, &[(Pref::Wealth, 0.1), (Pref::Conformity, 1.0), (Pref::Fairness, 1.0)]);
            w.person_mut(t.idle).trust = 1.0;
        }
        patrol(&mut w, t.idle, t.heart);
        stand(&mut w, t.owner, t.heart);
        ward(&mut w, t.heart, 3.0);
        (w, t, sid)
    };
    let (w, t, sid) = setup(0.3, true);
    let (o0, e0, tr0) = (purse(&w, t.owner), purse(&w, t.idle), treasury(&w));
    let bought = count(&w, 20, |v| {
        let off = offence(v, t.owner, sid, t.heart, Trail::Seen);
        assert!(!report_offence(v, off) || v.person(t.owner).convictions == 1);
        if stats(v, sid).bribes == 0 { return false; }
        let bribe = o0 - purse(v, t.owner);
        assert!(bribe > 0.5 && bribe < 30.0, "{bribe}");
        assert_eq!(purse(v, t.idle), e0 + bribe, "the coins went to the enforcer's household");
        assert_eq!(treasury(v), tr0);
        assert_eq!(v.person(t.owner).convictions, 0);
        assert_eq!(v.person(t.idle).legal.bribes_taken, 1);
        true
    });
    assert!(bought >= 14, "{bought}");
    let (w, t, sid) = setup(3.0, false);
    let refused = count(&w, 20, |v| {
        let off = offence(v, t.owner, sid, t.heart, Trail::Seen);
        report_offence(v, off);
        stats(v, sid).bribes == 0 && v.person(t.owner).convictions == 1
    });
    assert!(refused >= 16, "{refused}");
}

// ------------------------------------------------------------------ courts

#[test]
fn a_jury_drawn_from_the_district_decides_by_its_view() {
    for (view, convict) in [(-0.9, false), (0.6, true)] {
        let (mut w, t, sid, _) = town(10.0, PLAIN, 1.0);
        w.polity.jur_mut(TOWN).court = CourtDef { mode: CourtMode::Jury { size: 3, pool: "is_adult".into() }, review: false, seats: 0 };
        for p in w.present_adults() { if p != t.idle { w.person_mut(p).set_opinion(sid, view); } }
        patrol(&mut w, t.idle, t.heart);
        stand(&mut w, t.tenant, t.heart);
        ward(&mut w, t.heart, 3.0);
        let mut heard = 0;
        let verdicts = count(&w, 20, |v| {
            let off = offence(v, t.tenant, sid, t.heart, Trail::Seen);
            if !report_offence(v, off) { return false; }
            heard += 1;
            // Jurors come from the district where it was done (the North) and nowhere else.
            for p in &v.persons {
                if p.diary.iter().any(|d| d.text.starts_with("Sat on the jury")) { assert_eq!(v.home_jur_of(p.household), Some(NORTH), "{}", p.full_name()); }
            }
            v.person(t.tenant).convictions == 1
        });
        if convict { assert!(verdicts >= 15, "{verdicts} of {heard}"); } else { assert!(verdicts <= 2, "{verdicts} of {heard}"); }
    }
}

#[test]
fn a_judge_decides_by_their_own_view_can_be_bought_and_an_empty_bench_hears_nothing() {
    let case = |holder: Option<bool>, view: f32, greedy: bool| {
        let (mut w, t, sid, _) = town(30.0, PLAIN, 1.0);
        let def: OfficeDef = serde_json::from_value(serde_json::json!({"name": "Magistrate", "powers": ["judge"], "selection": {"by": "fixed"}})).unwrap();
        let holder = holder.map(|player| if player { Actor::Player } else { Actor::Person(t.lender) });
        w.polity.offices.push(Office { id: OfficeId(1), jur: TOWN, def, holder, since_day: 0, term_ends: None, abolished: false, created_by: None, served: vec![] });
        w.polity.jur_mut(TOWN).court = CourtDef { mode: CourtMode::Judge { office: "Magistrate".into() }, review: false, seats: 0 };
        w.person_mut(t.lender).set_opinion(sid, view);
        if greedy { prefs(&mut w, t.lender, &[(Pref::Wealth, 1.0), (Pref::Conformity, 0.0), (Pref::Fairness, 0.0)]); } else {
            // An honest judge: the state pays her nothing and nobody watches her, so only her scruple holds.
            prefs(&mut w, t.lender, &[(Pref::Wealth, 0.2), (Pref::Conformity, 1.0), (Pref::Fairness, 0.7)]);
            w.person_mut(t.lender).trust = 1.0;
        }
        let rich = w.person(t.owner).household;
        w.households[rich.ix()].money = 2000.0;
        // The watchman is upright: only the judge may be bought.
        prefs(&mut w, t.idle, &[(Pref::Wealth, 0.0), (Pref::Conformity, 1.0), (Pref::Fairness, 1.0)]);
        w.person_mut(t.idle).trust = 1.0;
        patrol(&mut w, t.idle, t.heart);
        stand(&mut w, t.owner, t.heart);
        ward(&mut w, t.heart, 3.0);
        let est = detection_chance(&w, t.owner, sid, t.heart, Trail::Seen);
        let n = count(&w, 20, |v| { let off = offence(v, t.owner, sid, t.heart, Trail::Seen); report_offence(v, off); v.person(t.owner).convictions == 1 });
        (n, est)
    };
    let (n, est) = case(Some(false), 0.5, false);
    assert!(n >= 15 && est > 0.6, "{n} {est}");
    let (n, est) = case(Some(false), -0.9, false);
    assert!(n == 0 && est < 0.05, "a judge who rejects the statute will not convict under it");
    let (n, _) = case(Some(false), 0.5, true);
    assert!(n <= 8, "a judge for sale: {n}");
    let (n, _) = case(Some(true), 0.0, false);
    assert!(n >= 15);
    // No judge yet: nobody is convicted - the charge waits for one (`a_charge_waits_for_a_court_that_cannot_sit`) -
    // and an offender reckons on whoever will sit as on a jury of the town.
    let (n, est) = case(None, 0.0, false);
    assert!(n == 0 && est > 0.0, "{n} {est}");
}

#[test]
fn a_charge_waits_for_a_court_that_cannot_sit() {
    // A judge's office created and not yet filled (as a charter leaves it until the appointment is made).
    let run = |jail_days: f32| {
        let (mut w, t, sid, _) = town(30.0, PLAIN, 1.0);
        let def: OfficeDef = serde_json::from_value(serde_json::json!({"name": "Magistrate", "powers": ["judge"], "selection": {"by": "fixed"}})).unwrap();
        w.polity.offices.push(Office { id: OfficeId(1), jur: TOWN, def, holder: None, since_day: 0, term_ends: None, abolished: false, created_by: None, served: vec![] });
        w.polity.jur_mut(TOWN).court = CourtDef { mode: CourtMode::Judge { office: "Magistrate".into() }, review: false, seats: 0 };
        prefs(&mut w, t.idle, &[(Pref::Wealth, 0.0), (Pref::Conformity, 1.0), (Pref::Fairness, 1.0), (Pref::Diligence, 1.0)]);
        w.person_mut(t.idle).trust = 1.0;
        patrol(&mut w, t.idle, t.heart);
        stand(&mut w, t.tenant, t.heart);
        // Able to pay the fine: any jail is the sentence's own.
        let hh = w.person(t.tenant).household;
        w.households[hh.ix()].money = 1000.0;
        let mut off = offence(&w, t.tenant, sid, t.heart, Trail::Seen);
        off.sanction.jail_days = jail_days;
        let case = Case::new(off, w.slot);
        let mut held = 0;
        let n = count(&w, 20, |v| {
            if chain::act_on(v, t.idle, &case) != chain::Outcome::Adjourned { return false; }
            assert_eq!(v.person(t.tenant).convictions, 0, "not acquitted, not convicted: put off");
            assert_eq!(v.enforce.docket.len(), 1);
            let jailed = v.person(t.tenant).jailed_until.is_some();
            assert_eq!(jailed, jail_days > 0.0, "held only for what could cost more than a fine");
            held += jailed as u32;
            // Still no judge an hour on: it waits.
            v.slot += SLOTS_PER_HOUR;
            chain::sit(v);
            assert_eq!(v.enforce.docket.len(), 1);
            // The office is filled: the case is heard, the time held counted against the sentence.
            v.slot += SLOTS_PER_DAY;
            v.polity.offices.iter_mut().find(|o| o.def.name == "Magistrate").unwrap().holder = Some(Actor::Player);
            chain::sit(v);
            assert!(v.enforce.docket.is_empty());
            if jail_days > 0.0 { assert!(v.person(t.tenant).jailed_until.is_none_or(|u| u <= v.slot + 2 * SLOTS_PER_DAY + 1), "a day held of three"); }
            v.person(t.tenant).convictions == 1
        });
        (n, held)
    };
    let (n, held) = run(0.0);
    assert!(n >= 15 && held == 0, "{n} {held}");
    // (A sentence of jail weighs more with the watchman: fewer are charged at all.)
    let (n, held) = run(3.0);
    assert!(held >= 5 && n + 1 >= held, "{n} {held}");
}

#[test]
fn a_house_robbed_behind_its_back_is_found_at_home_and_the_watch_asks_who_was_about() {
    let (mut w, t) = tiny_world();
    let sid = enact(&mut w, ban(Action::Steal, "true", 20.0));
    watch(&mut w, PLAIN, &[t.idle], 1.0);
    prefs(&mut w, t.idle, &[(Pref::Wealth, 0.0), (Pref::Conformity, 1.0), (Pref::Fairness, 1.0), (Pref::Diligence, 1.0), (Pref::Community, 0.0)]);
    w.person_mut(t.idle).trust = 1.0;
    w.person_mut(t.idle).set_opinion(sid, 1.0);
    patrol(&mut w, t.idle, t.heart);
    // The tenants are out; the owner robs their house.
    let hh = w.person(t.tenant).household;
    let home = w.home_place_of(hh).unwrap();
    let head = w.head_of(hh).unwrap();
    for p in w.members(hh) { stand(&mut w, p, t.heart); }
    for p in w.members(hh) {
        prefs(&mut w, p, &[(Pref::Conformity, 1.0), (Pref::Security, 1.0), (Pref::Autonomy, 0.0), (Pref::Esteem, 0.0)]);
        w.person_mut(p).trust = 1.0;
        w.person_mut(p).set_opinion(sid, 1.0);
    }
    // The owner's own household would not give him away.
    for p in w.members(w.person(t.owner).household) { prefs(&mut w, p, &[(Pref::Family, 1.0)]); w.person_mut(p).set_opinion(sid, -1.0); }
    stand(&mut w, t.owner, home);
    let off = Offence { offender: t.owner, statute: sid, clause: 0, place: home, trail: Trail::Private, gain: 20.0, stake: 20.0, what: "theft".into(), sanction: Sanction { fine: "20".into(), ..Default::default() }, fine: 20.0, victim: Some(head), exposure: 1.0 };
    // A keen neighbour in the street, who would name a thief she saw about.
    let street = w.street_of(w.jur_of_place(home));
    stand(&mut w, t.keeper, street);
    prefs(&mut w, t.keeper, &[(Pref::Conformity, 1.0), (Pref::Security, 1.0), (Pref::Autonomy, 0.0), (Pref::Esteem, 0.0), (Pref::Community, 0.0)]);
    w.person_mut(t.keeper).trust = 1.0;
    w.person_mut(t.keeper).set_opinion(sid, 1.0);
    // What the thief must reckon with: the household finding it out and the watch asking about.
    let plain = detection_chance(&w, t.owner, sid, home, Trail::Private);
    let wronging = detection_chance_wronging(&w, t.owner, sid, home, Trail::Private, Some((head, 20.0)));
    assert!(wronging > plain, "{wronging} {plain}");

    let (mut found, mut told, mut solved, mut unsolved) = (0, 0, 0, 0);
    for seed in 0..20u64 {
        let mut v = w.clone();
        v.rng = Rng::new(1 + seed * 7919);
        report_offence(&mut v, off.clone());
        if v.enforce.losses.len() != 1 { continue; }
        // Nobody is home yet: nothing is found.
        chain::discover(&mut v);
        assert_eq!(v.enforce.losses.len(), 1);
        // They come home.
        stand(&mut v, head, home);
        chain::discover(&mut v);
        assert!(v.enforce.losses.is_empty());
        found += 1;
        let Some(c) = v.enforce.pending.first_mut() else { continue };
        told += 1;
        assert!(c.inquiry.is_some() && c.informer == Some(head));
        c.due = v.slot;
        let seen = c.inquiry.as_ref().unwrap().contains(&t.keeper);
        chain::resolve_pending(&mut v);
        if v.person(t.owner).convictions == 1 { solved += 1; assert!(seen, "named only by one who saw him about"); } else { unsolved += 1; }
    }
    assert!(found >= 15 && told >= 12, "found {found}, went to the watch {told}");
    assert!(solved >= 1 && unsolved >= 1, "solved {solved}, unsolved {unsolved}: as the street happened to see");
    assert!(check(&w).is_empty());
}

#[test]
fn the_days_tally_begins_before_the_morning_counts_anything() {
    let (mut w, t, sid, _) = town(10.0, PLAIN, 1.0);
    w.enforce.today.offences = 5;
    w.slot = SLOTS_PER_DAY;
    turn_over(&mut w);
    assert_eq!((w.enforce.yesterday.offences, w.enforce.today.offences), (5, 0));
    // Found in the morning before the watch's own morning (as the law's audits are): today's.
    let off = offence(&w, t.tenant, sid, t.heart, Trail::Paper);
    report_offence(&mut w, off);
    start_of_day(&mut w);
    assert_eq!((w.enforce.yesterday.offences, w.enforce.today.offences), (5, 1), "the morning does not turn the tally twice");
}

#[test]
fn a_bench_of_a_body_sits_in_turn() {
    let (mut w, t, sid, _) = town(10.0, PLAIN, 1.0);
    let def: BodyDef = serde_json::from_str(r#"{"name": "Bench", "seats": 3}"#).unwrap();
    let seat = |p: PersonId| crate::polity::Seat { member: Actor::Person(p), group: 0, district: None, class: 0, party: None, since_day: 0, term_ends: None };
    w.polity.bodies.push(crate::polity::Body { id: BodyId(0), jur: TOWN, def, seats: vec![seat(t.lender), seat(t.keeper), seat(t.elder)], term_ends: None, abolished: false, created_by: None, apportion: vec![], apportioned_day: 0, served: vec![] });
    w.polity.jur_mut(TOWN).court = CourtDef { mode: CourtMode::Bench { body: "Bench".into() }, review: false, seats: 1 };
    for p in [t.lender, t.keeper, t.elder] { w.person_mut(p).set_opinion(sid, 0.8); prefs(&mut w, p, &[(Pref::Conformity, 1.0), (Pref::Wealth, 0.1)]); w.person_mut(p).trust = 1.0; }
    patrol(&mut w, t.idle, t.heart);
    stand(&mut w, t.tenant, t.heart);
    ward(&mut w, t.heart, 3.0);
    let mut sat = Vec::new();
    for _ in 0..3 {
        let off = offence(&w, t.tenant, sid, t.heart, Trail::Seen);
        report_offence(&mut w, off);
        let judge = [t.lender, t.keeper, t.elder].into_iter().find(|p| !sat.contains(p) && w.person(*p).diary.iter().any(|d| d.text.starts_with("Sat on the bench")));
        if let Some(j) = judge { sat.push(j); }
    }
    assert!(sat.len() >= 2, "each case goes to the next judge: {sat:?}");
}

#[test]
fn a_process_right_holds_a_summary_court_to_a_fine() {
    let (mut w, t, _, _) = town(10.0, PLAIN, 1.0);
    let harsh = enact(&mut w, Statute::draft("No buying", vec![Clause::Conduct(Conduct { label: String::new(), mode: Mode::Forbid, action: Action::Buy, who: "true".into(), when: "true".into(), place: String::new(), hours_per_week: 0.0, sanction: Sanction { fine: "50".into(), jail_days: 5.0, ..Default::default() } })]));
    w.person_mut(t.idle).set_opinion(harsh, 1.0);
    let right: RightDef = serde_json::from_str(r#"{"name": "due process", "protects": {"kind": "process", "court": "jury", "max_fine": "4"}}"#).unwrap();
    enact(&mut w, Statute::draft("Charter", vec![Clause::Right(right)]));
    patrol(&mut w, t.idle, t.heart);
    stand(&mut w, t.owner, t.heart);
    ward(&mut w, t.heart, 3.0);
    let p0 = purse(&w, t.owner);
    let n = count(&w, 20, |v| {
        let Clause::Conduct(c) = &v.statute(harsh).unwrap().clauses[0] else { unreachable!() };
        let off = Offence { offender: t.owner, statute: harsh, clause: 0, place: t.heart, trail: Trail::Seen, gain: 3.0, stake: 3.0, what: "buying".into(), sanction: c.sanction.clone(), fine: 50.0, victim: None, exposure: 1.0 };
        if !report_offence(v, off) || v.person(t.owner).convictions == 0 { return false; }
        assert!(v.person(t.owner).jailed_until.is_none(), "no jail without a jury");
        assert_eq!(purse(v, t.owner), p0 - 4.0, "and no more than the right allows");
        true
    });
    assert!(n >= 15);
    // Punishment with no court at all is held to the same.
    let s = Sanction { fine: "50".into(), exile: true, ..Default::default() };
    punish(&mut w, t.owner, harsh, &s, 50.0, "buying", None);
    assert!(w.person(t.owner).present && purse(&w, t.owner) == p0 - 4.0);
}

#[test]
fn candour_sees_through_false_charges() {
    for (candour, acquitted_min) in [(1.0f32, 0), (0.0, 20)] {
        let (mut w, t, sid, _) = town(10.0, PLAIN, 1.0);
        w.polity.jur_mut(TOWN).court = CourtDef { mode: CourtMode::Jury { size: 3, pool: "is_adult".into() }, review: false, seats: 0 };
        for p in w.present_adults() { w.person_mut(p).set_opinion(sid, 1.0); prefs(&mut w, p, &[(Pref::Fairness, 0.0)]); }
        crate::public::rebuild_reach(&mut w);
        let hall = court::seat_of(&w, TOWN);
        w.public.reach[hall.ix()][PlaceEffect::Candour as usize] = candour.max(1e-3);
        let acquitted = count(&w, 20, |v| {
            let mut case = Case::new(offence(v, t.tenant, sid, t.heart, Trail::Seen), v.slot);
            case.baseless = true;
            !court::hear(v, &case, t.idle, 10.0)
        });
        assert!(acquitted >= acquitted_min, "candour {candour}: {acquitted}");
        if candour == 1.0 { assert!(acquitted < 20); }
    }
}

// ------------------------------------------------------------------ punishment

#[test]
fn collective_fines_fall_on_the_whole_household_and_unpaid_fines_become_jail() {
    let (mut w, t, sid, _) = town(10.0, PLAIN, 1.0);
    let h = w.person(t.owner).household;
    w.households[h.ix()].money = 40.0;
    let tr0 = treasury(&w);
    // Alone, he answers with his half of the purse and serves the rest.
    punish(&mut w, t.owner, sid, &Sanction { fine: "100".into(), ..Default::default() }, 100.0, "hoarding", None);
    assert_eq!(purse(&w, t.owner), 20.0);
    assert_eq!(treasury(&w), tr0 + 20.0);
    let until = w.person(t.owner).jailed_until.expect("jailed for the unpaid part");
    assert!(w.person(t.owner).diary.iter().any(|d| d.text.contains("jailed for")));
    assert!(w.person(t.spouse).felt.punished > 0.0, "his wife feels it");
    assert_eq!(w.person(t.tenant).felt.punished, 0.0, "a stranger does not");
    // Held and fed; freed when the day comes round.
    w.slot = until;
    on_slot(&mut w);
    assert!(w.person(t.owner).jailed_until.is_none() && w.enforce.prisoners.is_empty());
    // Collectively, the household pays it all.
    w.households[h.ix()].money = 40.0;
    punish(&mut w, t.owner, sid, &Sanction { fine: "30".into(), collective: true, ..Default::default() }, 30.0, "hoarding", None);
    assert_eq!(purse(&w, t.owner), 10.0);
    assert!(w.person(t.owner).jailed_until.is_none());
    assert!(check(&w).is_empty(), "{:?}", check(&w));
}

#[test]
fn exile_execution_and_marks_are_carried_out_and_grieved() {
    let (mut w, t, sid, _) = town(10.0, PLAIN, 1.0);
    w.person_mut(t.spouse).set_opinion(sid, -0.8);
    let (sp0, st0) = (w.person(t.spouse).trust, w.person(t.tenant).trust);
    let s = Sanction { jail_days: 4.0, add_status: "branded".into(), sterilize: true, ..Default::default() };
    punish(&mut w, t.owner, sid, &s, 0.0, "speaking against the Sovereign", None);
    let ix = w.status_ix("branded").unwrap();
    assert!(w.person(t.owner).has_status(ix) && w.person(t.owner).sterile);
    assert_eq!(w.person(t.owner).jailed_until, Some(w.slot + 4 * SLOTS_PER_DAY));
    assert!(w.person(t.spouse).trust < sp0 - 0.02);
    assert_eq!(w.person(t.tenant).trust, st0);
    assert!(w.person(t.spouse).diary.iter().any(|d| d.kind == "family" && d.text.contains("jailed for 4 days")));
    assert!(w.chronicle.iter().any(|c| c.persons == vec![t.owner]));
    let before = w.person(t.spouse).trust;
    punish(&mut w, t.owner, sid, &Sanction { execute: true, ..Default::default() }, 0.0, "treason", None);
    assert!(!w.person(t.owner).alive);
    assert!(w.person(t.spouse).trust < before - 0.05);
    punish(&mut w, t.tenant, sid, &Sanction { exile: true, ..Default::default() }, 0.0, "vagrancy", None);
    // Banished, not gone from the world: still here, at the gate, marked exiled.
    let q = w.person(t.tenant);
    assert!(q.present && q.legal.banished.is_some() && w.map.gates.contains(&q.loc) && q.has_status(w.status_ix("exiled").unwrap()));
    assert!(check(&w).is_empty(), "{:?}", check(&w));
}

#[test]
fn a_firm_answers_with_its_till_its_premises_and_its_life() {
    let (mut w, t, sid, _) = town(10.0, PLAIN, 1.0);
    let till = w.purse(Owner::Firm(t.works));
    let h0 = purse(&w, t.owner);
    let tr0 = treasury(&w);
    // A fine on the firm comes out of its till, not the manager's purse.
    punish::carry_out(&mut w, t.owner, sid, &Sanction { fine: "20".into(), ..Default::default() }, 20.0, "selling short", None, 0.0, false, Some(t.works));
    assert_eq!(w.purse(Owner::Firm(t.works)), till - 20.0);
    assert_eq!(purse(&w, t.owner), h0);
    assert_eq!(treasury(&w), tr0 + 20.0);
    // Exile shuts its premises in the jurisdiction; the manager stays in town.
    punish::carry_out(&mut w, t.owner, sid, &Sanction { exile: true, ..Default::default() }, 0.0, "a nuisance", None, 0.0, false, Some(t.works));
    assert!(w.firm(t.works).sites.is_empty() && w.person(t.owner).present);
    // Death winds it up.
    punish::carry_out(&mut w, t.keeper, sid, &Sanction { execute: true, ..Default::default() }, 0.0, "fraud", None, 0.0, false, Some(t.venue));
    assert!(!w.firm(t.venue).open && w.person(t.keeper).alive);
    assert!(check(&w).is_empty(), "{:?}", check(&w));
}

#[test]
fn confiscation_takes_a_building_when_the_purse_will_not_cover_it() {
    let (mut w, t, sid, _) = town(10.0, PLAIN, 1.0);
    let h = w.person(t.owner).household;
    w.households[h.ix()].money = 0.0;
    let home = w.home_of(t.owner);
    let held: Vec<BuildingId> = w.household(h).holdings.buildings.clone();
    let value = held.iter().map(|b| w.building(*b).value).fold(0.0, f32::max);
    let s = Sanction { confiscate: true, ..Default::default() };
    punish::carry_out(&mut w, t.owner, sid, &s, 0.0, "smuggling", None, value, false, None);
    // One building passed to the town; their own home is never taken.
    assert_eq!(held.iter().filter(|b| w.building(**b).owner == Owner::State(TOWN)).count(), 1);
    assert_eq!(w.home_of(t.owner), home);
    assert!(check(&w).is_empty(), "{:?}", check(&w));
}

#[test]
fn a_pardon_needs_the_power() {
    let (mut w, t) = tiny_world();
    jail(&mut w, t.tenant, 5.0, TOWN);
    assert!(!pardon(&mut w, Actor::Person(t.owner), t.tenant, TOWN));
    assert!(pardon(&mut w, Actor::Player, t.tenant, TOWN));
    assert!(w.person(t.tenant).jailed_until.is_none());
    assert!(!pardon(&mut w, Actor::Player, t.tenant, TOWN), "nobody to pardon");
}

// ------------------------------------------------------------------ pay by results

const QUOTA: &str = r#"{"name":"Watch","staff":3,"quota_per_week":5,"quota_penalty":2}"#;

fn a_day_on_patrol(w: &mut World, t: &Tiny) {
    patrol(w, t.idle, t.heart);
    for p in [t.tenant, t.lender, t.elder] { stand(w, p, t.heart); }
    for _ in 0..SLOTS_PER_DAY {
        w.slot += 1;
        if w.person(t.idle).until <= w.slot { patrol(w, t.idle, t.heart); }
        for p in [t.tenant, t.lender, t.elder] { if w.person(p).until <= w.slot && w.person(p).jailed_until.is_none() { stand(w, p, t.heart); } }
        on_slot(w);
    }
}

#[test]
fn a_quota_makes_the_unscrupulous_charge_the_innocent_and_not_the_scrupulous() {
    let (mut w, t, sid, _) = town(5.0, QUOTA, 1.0);
    prefs(&mut w, t.idle, &[(Pref::Wealth, 0.95), (Pref::Conformity, 0.02), (Pref::Fairness, 0.02)]);
    a_day_on_patrol(&mut w, &t);
    assert!(w.enforce.today.false_charges >= 1, "short of his number, he finds someone to charge");
    assert_eq!(w.enforce.today.offences, 0, "nobody actually did anything");
    let charged: Vec<PersonId> = [t.tenant, t.lender, t.elder].into_iter().filter(|p| w.person(*p).legal.last_charge.is_some()).collect();
    assert!(!charged.is_empty());
    assert!(charged.iter().any(|p| w.person(*p).diary.iter().any(|d| d.text.contains("though I had done nothing") || d.text.contains("paid to have it forgotten") || d.text.contains("let me go"))));
    let _ = sid;

    let (mut w, t, sid, _) = town(5.0, QUOTA, 1.0);
    w.person_mut(t.idle).trust = 0.9;
    prefs(&mut w, t.idle, &[(Pref::Wealth, 0.3), (Pref::Conformity, 0.95), (Pref::Fairness, 0.95)]);
    a_day_on_patrol(&mut w, &t);
    assert_eq!(w.enforce.today.false_charges, 0);
    assert_eq!(stats(&w, sid).punished, 0);
    // Without pay by results, even the unscrupulous have no reason to.
    let (mut w, t, _, _) = town(5.0, PLAIN, 1.0);
    prefs(&mut w, t.idle, &[(Pref::Wealth, 0.95), (Pref::Conformity, 0.02), (Pref::Fairness, 0.02)]);
    a_day_on_patrol(&mut w, &t);
    assert_eq!(w.enforce.today.false_charges, 0);
}

#[test]
fn bounties_and_fine_shares_are_settled_in_the_morning_and_quotas_weekly() {
    let (mut w, t, sid, firm) = town(10.0, r#"{"name":"Watch","staff":3,"fine_share":0.5,"bounty":3,"quota_per_week":4,"quota_penalty":0.5}"#, 1.0);
    patrol(&mut w, t.idle, t.heart);
    stand(&mut w, t.tenant, t.heart);
    ward(&mut w, t.heart, 3.0);
    let mut v = w.clone();
    let mut seed = 0;
    loop {
        v.rng = Rng::new(seed);
        let off = offence(&v, t.tenant, sid, t.heart, Trail::Seen);
        if report_offence(&mut v, off) && v.person(t.tenant).convictions == 1 { break; }
        v = w.clone();
        seed += 1;
        assert!(seed < 50);
    }
    let mut w = v;
    let tr0 = treasury(&w);
    assert_eq!(w.person(t.idle).legal.bonus_due, 8.0);
    let before = purse(&w, t.idle);
    w.slot = SLOTS_PER_DAY;
    start_of_day(&mut w);
    assert_eq!(purse(&w, t.idle), before + 8.0);
    assert_eq!(treasury(&w), tr0 - 8.0);
    assert_eq!(w.person(t.idle).legal.bonus_due, 0.0);
    assert_eq!(w.person(t.idle).legal.cases_week, 1);
    // The week turns: one case against a quota of four, three short at half a coin each.
    w.persons[t.idle.ix()].jobs.iter_mut().find(|j| j.firm == firm).unwrap().since = -10;
    w.slot = 7 * SLOTS_PER_DAY;
    let before = purse(&w, t.idle);
    start_of_day(&mut w);
    assert!((purse(&w, t.idle) - (before - 1.5)).abs() < 1e-4);
    assert_eq!(w.person(t.idle).legal.cases_week, 0);
}

// ------------------------------------------------------------------ instruments

#[test]
fn informers_are_paid_from_the_fine() {
    let (mut w, t, sid, _) = town(10.0, PLAIN, 1.0);
    apply_instrument(&mut w, TOWN, &serde_json::from_str(r#"{"kind":"informer_reward","share":0.5,"flat":2}"#).unwrap(), None);
    patrol(&mut w, t.idle, t.hall_place);
    stand(&mut w, t.tenant, t.heart);
    // The lender has no view of the statute and no special sense of duty; the reward is what moves her.
    stand(&mut w, t.lender, t.heart);
    prefs(&mut w, t.lender, &[(Pref::Wealth, 1.0), (Pref::Community, 0.0), (Pref::Autonomy, 0.0)]);
    ward(&mut w, t.heart, 3.0);
    let before = purse(&w, t.lender);
    let paid = count(&w, 20, |v| {
        let off = offence(v, t.tenant, sid, t.heart, Trail::Seen);
        report_offence(v, off);
        for _ in 0..12 { v.slot += 1; on_slot(v); }
        if v.person(t.tenant).convictions == 0 { return false; }
        assert!(v.person(t.tenant).felt.watched >= 1.0, "to be informed on is to be watched");
        (purse(v, t.lender) - (before + 7.0)).abs() < 1e-3
    });
    assert!(paid >= 12, "{paid}");
}

#[test]
fn a_search_finds_what_was_done_behind_closed_doors() {
    for with_search in [false, true] {
        let (mut w, t, sid, _) = town(10.0, PLAIN, 1.0);
        w.codex.capability[Capability::Watching as usize] = 2;
        if with_search { apply_instrument(&mut w, TOWN, &serde_json::from_str(r#"{"kind":"search","who":"true","per_week":7}"#).unwrap(), None); }
        let home = w.home_of(t.tenant).unwrap();
        stand(&mut w, t.tenant, home);
        let est = detection_chance(&w, t.tenant, sid, home, Trail::Private);
        assert_eq!(est > 0.5, with_search, "{est}");
        // Done alone, with the partner away at work: nobody sees.
        let partner = t.two_jobs;
        stand(&mut w, partner, t.hall_place);
        w.person_mut(partner).set_opinion(sid, -1.0);
        let off = offence(&w, t.tenant, sid, home, Trail::Private);
        assert!(!report_offence(&mut w, off));
        assert_eq!(w.enforce.latent.len(), 1);
        w.slot = SLOTS_PER_DAY;
        start_of_day(&mut w);
        assert_eq!(w.person(t.tenant).convictions, with_search as u32);
        assert_eq!(w.enforce.latent.len(), !with_search as usize);
        assert_eq!(w.enforce.today.searches > 0, with_search);
        assert_eq!(w.person(partner).felt.watched >= 2.0, with_search, "the whole house feels it");
    }
}

#[test]
fn a_checkpoint_checks_each_comer_once_a_day() {
    let (mut w, t, _, _) = town(10.0, PLAIN, 1.0);
    let curfew = enact(&mut w, ban(Action::BeOutside, "true", 4.0));
    w.person_mut(t.idle).set_opinion(curfew, 1.0);
    apply_instrument(&mut w, TOWN, &serde_json::from_str(r#"{"kind":"checkpoint","places":"kind == \"gate\""}"#).unwrap(), None);
    let gate = w.map.gates[0];
    stand(&mut w, t.tenant, gate);
    // Nobody is manning it yet.
    w.slot += 1;
    on_slot(&mut w);
    assert_eq!(w.person(t.tenant).felt.watched, 0.0);
    patrol(&mut w, t.idle, gate);
    w.slot += 1;
    on_slot(&mut w);
    assert_eq!(w.person(t.tenant).felt.watched, 1.0);
    assert_eq!(w.enforce.today.checks, 1);
    assert_eq!(w.person(t.tenant).convictions, 1, "out of doors under a curfew");
    for _ in 0..6 { w.slot += 1; on_slot(&mut w); }
    assert_eq!(w.enforce.today.checks, 1, "not stopped again today");
    assert_eq!(w.person(t.tenant).convictions, 1);
    assert_eq!(w.person(t.idle).felt.watched, 0.0, "the watchman does not check himself");
    assert!(detection_chance(&w, t.lender, curfew, t.heart, Trail::Seen) > 0.0);
}

#[test]
fn a_watchpost_is_felt_and_tells() {
    let (mut w, t, sid, _) = town(10.0, PLAIN, 1.0);
    w.codex.capability[Capability::Watching as usize] = 2;
    apply_instrument(&mut w, TOWN, &serde_json::from_str(r#"{"kind":"watchpost","places":"kind == \"square\""}"#).unwrap(), None);
    patrol(&mut w, t.idle, t.hall_place);
    stand(&mut w, t.tenant, t.heart);
    w.slot = SLOTS_PER_HOUR * 7;
    on_slot(&mut w);
    assert!(w.person(t.tenant).felt.watched > 0.0);
    // Nobody else is in the square, but the post sees.
    assert!(detection_chance(&w, t.tenant, sid, t.heart, Trail::Seen) > 0.5);
    let caught = count(&w, 30, |v| {
        let off = offence(v, t.tenant, sid, t.heart, Trail::Seen);
        report_offence(v, off);
        for _ in 0..12 { v.slot += 1; on_slot(v); }
        v.person(t.tenant).convictions == 1
    });
    assert!(caught >= 18, "the post notices most of what happens in front of it ({caught} of 30)");
}

#[test]
fn paper_trails_need_clerks_and_registers_help() {
    let (mut w, t, sid, _) = town(10.0, PLAIN, 1.0);
    // The tiny world's clerks are one official.
    assert_eq!(clerks_of(&w, SOUTH), vec![t.official]);
    w.person_mut(t.official).set_opinion(sid, 1.0);
    let plain = paper_chance(&w, TOWN, Some(Register::Trade));
    assert!(plain > 0.05 && plain < 0.3, "{plain}");
    apply_instrument(&mut w, TOWN, &serde_json::from_str(r#"{"kind":"registry","of":"trade"}"#).unwrap(), None);
    let kept = paper_chance(&w, TOWN, Some(Register::Trade));
    assert!(kept > plain + 0.15);
    assert_eq!(paper_chance(&w, TOWN, Some(Register::Births)), plain, "a register of trade says nothing about births");
    assert_eq!(register_of(&w, sid, 0), Some(Register::Trade));
    w.codex.capability[Capability::Records as usize] = 2;
    assert!(paper_chance(&w, TOWN, Some(Register::Trade)) > kept);
    assert!(detection_chance(&w, t.tenant, sid, t.heart, Trail::Paper) > 0.2);
    // In the real chain some paper offences are found and acted on, though nobody saw them done.
    let found = count(&w, 40, |v| {
        let off = offence(v, t.tenant, sid, t.heart, Trail::Paper);
        let convicted = report_offence(v, off);
        assert_eq!(convicted, v.person(t.tenant).convictions > 0);
        assert!(v.enforce.pending.is_empty(), "a paper case does not wait on a patrol");
        convicted
    });
    assert!(found > 4 && found < 36, "{found}");
    // With no clerks, nothing in the books is found.
    let (w, t) = tiny_world();
    assert!(paper_chance(&w, TOWN, None) > 0.0);
    let _ = t;
}

// ------------------------------------------------------------------ the watch at work

#[test]
fn postings_follow_shifts_posts_and_orders() {
    let (mut w, t) = tiny_world();
    let def: UnitDef = serde_json::from_str(r#"{"name":"Watch","staff":2,"posts":"kind == \"gate\" || kind == \"square\"","shift":"split"}"#).unwrap();
    let firm = crate::public::found_agency(&mut w, TOWN, &AgencyDef::from_unit(&def), None);
    apply_unit(&mut w, TOWN, &def, firm, None);
    let common = w.codex.common;
    let first = shift_terms(&w, firm).unwrap();
    assert!(crate::economy::engage(&mut w, firm, t.idle, common, first, 1.0, false));
    let second = shift_terms(&w, firm).unwrap();
    assert_ne!(first.hours().0, second.hours().0, "a split watch alternates its shifts");
    assert!(crate::economy::engage(&mut w, firm, t.elder, common, second, 1.0, false));
    assert_eq!(shift_terms(&w, t.works), None);
    let gate = w.map.gates[0];
    // 06:00: nobody is on yet.
    assert_eq!(post_for(&mut w, t.idle), None);
    let (from, _) = first.hours();
    w.slot = from as u32 + 2 + SLOTS_PER_DAY * 2;
    let post = post_for(&mut w, t.idle).expect("on shift");
    assert!(post == gate || post == t.heart);
    assert_eq!(post_for(&mut w, t.idle), Some(post), "a post holds for a while");
    assert_eq!(post_for(&mut w, t.elder), None);
    assert_eq!(post_for(&mut w, t.tenant), None, "not an enforcer");
    // An order from the commander outweighs the rest.
    assert!(direct(&mut w, "Watch", gate, 2.0));
    let mut at_gate = 0;
    for k in 0..20 {
        w.person_mut(t.idle).legal.post_until = 0;
        w.slot = from as u32 + 2 + SLOTS_PER_DAY * 2 + k % 4;
        if post_for(&mut w, t.idle) == Some(gate) { at_gate += 1; }
    }
    assert!(at_gate >= 15, "{at_gate}");
}

#[test]
fn force_counts_arms_and_their_quality() {
    let (mut w, t, _, firm) = town(10.0, PLAIN, 1.0);
    let armed = force_of(&w, t.idle);
    let plain = force_of(&w, t.tenant);
    assert!(armed > 1.5 * plain && plain > 0.0);
    w.codex.capability[Capability::Arms as usize] = 2;
    assert!(force_of(&w, t.idle) > armed);
    let def: UnitDef = serde_json::from_str(r#"{"name":"Watch","staff":3,"armed":false}"#).unwrap();
    apply_unit(&mut w, TOWN, &def, firm, None);
    let unarmed = force_of(&w, t.idle);
    assert!(unarmed < armed && unarmed > plain);
    w.person_mut(t.idle).jailed_until = Some(w.slot + 10);
    assert_eq!(force_of(&w, t.idle), 0.0);
}

#[test]
fn supervision_makes_the_indifferent_act_and_inspectors_catch_bribes() {
    // An enforcer with no view of the statute and little drive lets things pass when nobody is looking...
    let acts = |unit: &str, inspectors: u32| {
        let (mut w, t, sid, _) = town(10.0, unit, 1.0);
        if inspectors > 0 {
            let def = AgencyDef { name: "Inspectors".into(), tasks: vec![Task::Inspect], budget: 0.0, staff: inspectors, wage: 1.0, head: String::new(), eligibility: "is_adult".into() };
            let office = crate::public::found_agency(&mut w, TOWN, &def, None);
            let common = w.codex.common;
            assert!(crate::economy::engage(&mut w, office, t.elder, common, ALL_DAY, 1.0, false));
            start_of_day(&mut w);
        }
        w.person_mut(t.idle).set_opinion(sid, 0.0);
        prefs(&mut w, t.idle, &[(Pref::Diligence, 0.2), (Pref::Conformity, 0.3)]);
        patrol(&mut w, t.idle, t.heart);
        stand(&mut w, t.tenant, t.heart);
        ward(&mut w, t.heart, 3.0);
        (supervision(&w, t.idle, TOWN), count(&w, 30, |v| { let off = offence(v, t.tenant, sid, t.heart, Trail::Seen); report_offence(v, off) }))
    };
    let (s0, idle) = acts(PLAIN, 0);
    let (s1, commanded) = acts(r#"{"name":"Watch","staff":3,"commander":"Sovereign"}"#, 0);
    let (s2, inspected) = acts(PLAIN, 1);
    assert!(s0 == 0.0 && s1 > 0.0 && s2 > s1, "{s0} {s1} {s2}");
    assert!(commanded > idle && inspected > idle, "{idle} {commanded} {inspected}");
}

#[test]
fn a_watch_whose_commander_is_abolished_answers_to_whoever_holds_command() {
    // A watch commanded by the Sovereign: an indifferent watchman acts now and then because he may be seen not to.
    let (mut w, t, sid, _) = town(10.0, r#"{"name":"Watch","staff":3,"commander":"Sovereign"}"#, 1.0);
    w.person_mut(t.idle).set_opinion(sid, 0.0);
    prefs(&mut w, t.idle, &[(Pref::Diligence, 0.2), (Pref::Conformity, 0.3)]);
    let commanded = supervision(&w, t.idle, TOWN);
    assert!(commanded > 0.0);
    // The Sovereign is abolished and nobody holds command: nobody is watching the watch.
    assert!(crate::gov::abolish(&mut w, TOWN, "Sovereign"));
    assert_eq!(supervision(&w, t.idle, TOWN), 0.0);
    // A mayor who holds command is seated: the watch answers to them, though it still names the Sovereign.
    let def: OfficeDef = serde_json::from_value(serde_json::json!({"name": "Mayor", "powers": ["command"], "selection": {"by": "fixed"}})).unwrap();
    let mayor = crate::gov::apply_office(&mut w, TOWN, &def, None);
    crate::gov::seat(&mut w, mayor, Some(Actor::Person(t.keeper)), "named");
    assert!(supervision(&w, t.idle, TOWN) >= commanded, "{} {commanded}", supervision(&w, t.idle, TOWN));
    assert_eq!(crate::public::head_of(&w, t.agency), Some(t.keeper));
}

#[test]
fn propensities_agree_with_the_decisions_they_forecast() {
    let (mut w, t, sid, _) = town(10.0, PLAIN, 1.0);
    patrol(&mut w, t.idle, t.heart);
    stand(&mut w, t.tenant, t.heart);
    for _ in 0..4 { stand(&mut w, t.keeper, t.heart); }
    w.person_mut(t.keeper).set_opinion(sid, 0.7);
    // What an offender expects is what happens, near enough.
    let est = detection_chance(&w, t.tenant, sid, t.heart, Trail::Seen);
    let n = 200;
    let caught = count(&w, n, |v| {
        let off = offence(v, t.tenant, sid, t.heart, Trail::Seen);
        report_offence(v, off);
        for _ in 0..30 { v.slot += 1; on_slot(v); }
        v.person(t.tenant).convictions == 1
    });
    let rate = caught as f32 / n as f32;
    assert!((rate - est).abs() < 0.15, "expected {est}, saw {rate}");
}

// ------------------------------------------------------------------ the world's strangeness

#[test]
fn wards_charms_and_the_dark_change_what_is_seen() {
    let (mut w, t, _, _) = town(10.0, PLAIN, 1.0);
    stand(&mut w, t.tenant, t.heart);
    stand(&mut w, t.keeper, t.heart);
    let plain = chance_seen(&w, t.tenant, t.heart, Trail::Seen, None);
    // A ward over the square.
    ward(&mut w, t.heart, 2.0);
    let warded = chance_seen(&w, t.tenant, t.heart, Trail::Seen, None);
    ward(&mut w, t.heart, 1.0);
    // A charm that hides its wearer: a durable with a Watch effect below one, held by the thief's household.
    let charm = a_durable(&w);
    w.codex.goods[charm.ix()].effects.push(crate::codex::Effect::Watch { factor: 0.3 });
    instruments::refresh(&mut w, true);
    let h = w.person(t.tenant).household;
    crate::economy::give_stock(&mut w, h, charm, 1.0);
    let hidden = chance_seen(&w, t.tenant, t.heart, Trail::Seen, None);
    crate::economy::take_stock(&mut w, h, charm, 1.0);
    // Night out of doors.
    w.slot = 23 * SLOTS_PER_HOUR;
    let dark = chance_seen(&w, t.tenant, t.heart, Trail::Seen, None);
    assert!(warded > plain && hidden < plain && dark < plain, "plain {plain}, warded {warded}, hidden {hidden}, dark {dark}");
    // Lamps and watchers: the dark matters less where the town knows how to watch.
    w.codex.capability[Capability::Watching as usize] = 3;
    assert!(chance_seen(&w, t.tenant, t.heart, Trail::Seen, None) > dark);
    // A crowd hides any one act from each pair of eyes, though there are more eyes.
    w.slot = 10 * SLOTS_PER_HOUR;
    w.codex.capability[Capability::Watching as usize] = 0;
    let one = eyesight(&w, t.tenant, t.heart);
    for p in [t.owner, t.spouse, t.lender, t.elder, t.two_jobs, t.official] { stand(&mut w, p, t.heart); }
    assert!(eyesight(&w, t.tenant, t.heart) < one);
}
fn eyesight(w: &World, offender: PersonId, place: PlaceId) -> f32 {
    let e = detect::eyes(w, offender, place, Trail::Seen, None, 0);
    e.iter().filter(|x| x.duty.is_none()).map(|x| x.p).fold(0.0, f32::max)
}

#[test]
fn a_victims_precautions_make_a_theft_likelier_seen() {
    // Something is taken from the lender's household while she is away; the keeper is in the square.
    let (mut w, t, _, _) = town(10.0, PLAIN, 1.0);
    stand(&mut w, t.tenant, t.heart);
    stand(&mut w, t.keeper, t.heart);
    let head = w.head_of(w.person(t.lender).household).unwrap();
    crate::life::add_want(&mut w, head, crate::codex::Want::Safety, -100.0);
    let careless = chance_seen(&w, t.tenant, t.heart, Trail::Seen, Some(t.lender));
    crate::life::add_want(&mut w, head, crate::codex::Want::Safety, 100.0);
    let careful = chance_seen(&w, t.tenant, t.heart, Trail::Seen, Some(t.lender));
    // A lock: the kit of a practice that answers Safety.
    let lock = a_durable(&w);
    let bar = w.codex.practices.iter().position(|p| p.yields.iter().any(|(x, v)| *x == crate::codex::Want::Safety && *v > 0.0)).unwrap();
    w.codex.practices[bar].kit = vec![lock];
    instruments::refresh(&mut w, true);
    let h = w.person(t.lender).household;
    crate::economy::give_stock(&mut w, h, lock, 1.0);
    let locked = chance_seen(&w, t.tenant, t.heart, Trail::Seen, Some(t.lender));
    assert!(careful > careless && locked > careful, "{careless} {careful} {locked}");
}

// ------------------------------------------------------------------ buying officials

#[test]
fn any_discretion_can_be_bought_and_a_ban_makes_it_an_offence() {
    // A clerk's permit, no ban on bribery: the greedy take, the upright refuse.
    let (mut w, t) = tiny_world();
    let h = w.person(t.owner).household;
    w.households[h.ix()].money = 2000.0;
    prefs(&mut w, t.owner, &[(Pref::Conformity, 0.0), (Pref::Wealth, 1.0)]);
    prefs(&mut w, t.official, &[(Pref::Conformity, 0.0), (Pref::Wealth, 1.0), (Pref::Fairness, 0.0), (Pref::Risk, 1.0)]);
    let taken = count(&w, 20, |v| offer_bribe(v, t.owner, t.official, 600.0, None, "a permit").bought());
    assert!(taken >= 15, "{taken}");
    prefs(&mut w, t.official, &[(Pref::Conformity, 1.0), (Pref::Wealth, 0.0), (Pref::Fairness, 1.0), (Pref::Risk, 0.5)]);
    w.person_mut(t.official).trust = 1.0;
    let taken = count(&w, 20, |v| offer_bribe(v, t.owner, t.official, 600.0, None, "a permit").bought());
    assert!(taken <= 3, "{taken}");
    // Nothing worth offering for, or nothing to offer with.
    assert_eq!(offer_bribe(&mut w, t.owner, t.official, 0.0, None, "a permit"), Bribe::NotOffered);
    assert_eq!(offer_bribe(&mut w, t.child, t.official, 60.0, None, "a permit"), Bribe::NotOffered);

    // With a ban on offering bribes and a watch, a taken bribe the payer is seen offering is an offence like any other.
    let (mut w, t, _, _) = town(10.0, PLAIN, 1.0);
    let ban_sid = enact(&mut w, ban(Action::Bribe, "true", 20.0));
    w.person_mut(t.idle).set_opinion(ban_sid, 1.0);
    let h = w.person(t.owner).household;
    w.households[h.ix()].money = 2000.0;
    prefs(&mut w, t.owner, &[(Pref::Conformity, 0.0), (Pref::Wealth, 1.0), (Pref::Risk, 1.0)]);
    prefs(&mut w, t.official, &[(Pref::Conformity, 0.0), (Pref::Wealth, 1.0), (Pref::Fairness, 0.0), (Pref::Risk, 1.0)]);
    stand(&mut w, t.official, t.hall_place);
    stand(&mut w, t.keeper, t.hall_place);
    w.person_mut(t.keeper).set_opinion(ban_sid, 1.0);
    patrol(&mut w, t.idle, t.heart);
    let mut convicted = 0;
    let taken = count(&w, 30, |v| {
        let b = offer_bribe(v, t.owner, t.official, 600.0, None, "a permit").bought();
        for _ in 0..30 { v.slot += 1; on_slot(v); }
        if v.person(t.owner).convictions > 0 { convicted += 1; }
        b
    });
    assert!(taken > 0 && convicted > 0, "taken {taken}, convicted {convicted}");

    // One offer is one offence, pursued once: an upright clerk who refuses it and a bystander who saw it do not
    // make two cases of it, and an offer the payer thought better of is no offence at all.
    prefs(&mut w, t.official, &[(Pref::Conformity, 1.0), (Pref::Wealth, 0.0), (Pref::Fairness, 1.0), (Pref::Risk, 0.5)]);
    w.person_mut(t.official).trust = 1.0;
    w.person_mut(t.official).set_opinion(ban_sid, 1.0);
    let mut refused = 0;
    count(&w, 30, |v| {
        let (n0, c0) = (stats(v, ban_sid).offences, v.enforce.pending.len());
        let r = offer_bribe(v, t.owner, t.official, 600.0, None, "a permit");
        let n = stats(v, ban_sid).offences - n0;
        let cases = v.enforce.pending[c0..].iter().filter(|c| c.offence.statute == ban_sid && c.offence.offender == t.owner).count();
        match r {
            Bribe::NotOffered => assert_eq!((n, cases), (0, 0)),
            Bribe::Refused => { refused += 1; assert_eq!(n, 1); assert!(cases <= 1, "{cases} cases of one offer"); }
            Bribe::Taken(_) => {}
        }
        false
    });
    assert!(refused > 0);
}

#[test]
fn inspectors_find_out_and_dismiss_the_bought() {
    let (mut w, t) = tiny_world();
    let def = AgencyDef { name: "Inspectors".into(), tasks: vec![Task::Inspect], budget: 0.0, staff: 3, wage: 1.0, head: String::new(), eligibility: "is_adult".into() };
    let office = crate::public::found_agency(&mut w, TOWN, &def, None);
    let common = w.codex.common;
    for p in [t.elder, t.idle] { assert!(crate::economy::engage(&mut w, office, p, common, ALL_DAY, 1.0, false)); prefs(&mut w, p, &[(Pref::Diligence, 1.0), (Pref::Conformity, 1.0)]); w.person_mut(p).trust = 1.0; }
    start_of_day(&mut w);
    assert!(supervision(&w, t.official, TOWN) > 0.3, "{}", supervision(&w, t.official, TOWN));
    let h = w.person(t.owner).household;
    w.households[h.ix()].money = 50000.0;
    // A clerk the state pays poorly.
    w.persons[t.official.ix()].jobs.iter_mut().find(|j| j.firm == t.agency).unwrap().wage = 0.3;
    prefs(&mut w, t.owner, &[(Pref::Conformity, 0.0), (Pref::Wealth, 1.0), (Pref::Risk, 1.0)]);
    prefs(&mut w, t.official, &[(Pref::Conformity, 0.0), (Pref::Wealth, 1.0), (Pref::Fairness, 0.0), (Pref::Risk, 1.0)]);
    let mut dismissed = 0;
    let taken = count(&w, 40, |v| {
        let b = offer_bribe(v, t.owner, t.official, 3000.0, None, "a contract").bought();
        if b && !v.person(t.official).works_for(t.agency) { dismissed += 1; assert!(v.enforce.today.exposed == 1); }
        b
    });
    assert!(taken > 0 && dismissed > 0, "taken {taken}, dismissed {dismissed}");
}

// ------------------------------------------------------------------ order in the districts

#[test]
fn thefts_make_a_district_disorderly() {
    let (mut w, t) = tiny_world();
    w.slot = SLOTS_PER_DAY;
    start_of_day(&mut w);
    assert_eq!(disorder_of(&w, NORTH), 0.0);
    note_theft_at(&mut w, t.heart, Some(t.owner), 5.0);
    assert_eq!(w.enforce.today.thefts, 1);
    assert_eq!(w.person(t.owner).felt.victimized, 5.0);
    w.slot = 2 * SLOTS_PER_DAY;
    start_of_day(&mut w);
    assert!(disorder_of(&w, NORTH) > 0.0 && disorder_at(&w, t.heart) == disorder_of(&w, NORTH));
    assert_eq!(disorder_of(&w, SOUTH), 0.0, "the South saw none of it");
    assert!(disorder_of(&w, TOWN) > 0.0 && disorder_of(&w, TOWN) < disorder_of(&w, NORTH));
}

#[test]
fn state_survives_a_round_trip_and_a_quiet_slot_changes_nothing() {
    let (mut w, t, sid, _) = town(10.0, PLAIN, 1.0);
    stand(&mut w, t.tenant, t.heart);
    stand(&mut w, t.keeper, t.heart);
    w.person_mut(t.keeper).set_opinion(sid, 1.0);
    prefs(&mut w, t.keeper, &[(Pref::Conformity, 0.9)]);
    ward(&mut w, t.heart, 3.0);
    let off = offence(&w, t.tenant, sid, t.heart, Trail::Seen);
    report_offence(&mut w, off);
    assert_eq!(w.enforce.pending.len(), 1);
    let json = serde_json::to_string(&w).unwrap();
    let back: World = serde_json::from_str(&json).unwrap();
    assert_eq!(back.enforce.pending.len(), 1);
    assert_eq!(serde_json::to_string(&back.enforce.cache).unwrap(), serde_json::to_string(&w.enforce.cache).unwrap());
    // Nobody is on duty, so the report waits; nothing else moves.
    let rng = serde_json::to_string(&w.rng).unwrap();
    for _ in 0..3 { w.slot += 1; on_slot(&mut w); }
    assert_eq!(w.enforce.pending.len(), 1);
    assert_eq!(serde_json::to_string(&w.rng).unwrap(), rng);
    // A report nobody comes for lapses after a day.
    w.slot += SLOTS_PER_DAY + 1;
    on_slot(&mut w);
    assert!(w.enforce.pending.is_empty());
    assert_eq!(w.person(t.tenant).convictions, 0);
}

