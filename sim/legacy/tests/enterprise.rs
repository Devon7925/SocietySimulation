//! Enterprise, from the outside: a town that loses a business gets it back
//! because someone sees the trade is worth entering - unless the law forbids
//! taking business premises, in which case the doors stay shut and the town
//! goes on buying from the trader. And a wage floor far above what work
//! fetches still puts people out of work.
use serde_json::{json, Value};
use society::api::{call_json, with_world};
use society::types::*;

fn call(v: Value) -> Value {
    let reply: Value = serde_json::from_str(&call_json(&v.to_string())).expect("the reply is JSON");
    assert_eq!(reply["ok"], json!(true), "{} failed: {}", v["cmd"], reply["error"]);
    reply
}
fn days(n: u32) { call(json!({"cmd": "step", "slots": n * SLOTS_PER_DAY})); }

/// The brewery and one workshop are given up by their owners: everyone is out and the doors are shut.
fn abandon_two(w: &mut World) {
    let today = w.day();
    for kind in [FirmKind::Brewery, FirmKind::Workshop] {
        let fi = w.firms.iter().position(|f| f.kind == kind && f.open).expect("such a firm");
        for p in w.firms[fi].workers.clone() { society::economy::leave_job(w, p, "The business has shut."); }
        let f = &mut w.firms[fi];
        f.workers.clear();
        f.manager = None;
        f.open = false;
        f.vacancies = 0;
        f.econ.closed_day = today;
        f.econ.given_up = true;
    }
}

fn shut(w: &World) -> usize { w.firms.iter().filter(|f| !f.open && !f.kind.is_org()).count() }

#[test]
fn a_lost_business_is_taken_up_again_unless_the_law_forbids_it() {
    // Left to themselves, townspeople buy the shut premises and open them again (or set up afresh).
    call(json!({"cmd": "new", "seed": 3}));
    days(56);
    with_world(abandon_two).unwrap();
    days(280);
    let (founded, still_shut, coin_ok) = with_world(|w| (w.econ.founded, shut(w), w.households.iter().all(|h| h.money.is_finite() && h.money > -1.0))).unwrap();
    assert!(founded >= 1, "nobody took up either trade in ten months");
    assert!(still_shut <= 1, "{still_shut} businesses still stand shut");
    assert!(coin_ok);
    let said = with_world(|w| w.chronicle.iter().any(|c| c.text.contains("bought the shut") || c.text.contains("set up on their own account"))).unwrap();
    assert!(said, "the chronicle does not say who took the business up");

    // Under a ban on taking business premises nobody may, and nobody does.
    call(json!({"cmd": "new", "seed": 3}));
    let ban = json!({"title": "No New Trades", "summary": "Nobody may take business premises.", "jurisdiction": "", "clauses": [
        {"type": "conduct", "mode": "forbid", "action": "own_property", "who": "true", "when": "property_type != 'home'", "sanction": {"fine": "400", "jail_days": 14}}]});
    assert_eq!(call(json!({"cmd": "validate", "statute": ban}))["errors"], json!([]));
    assert_eq!(call(json!({"cmd": "propose", "statute": ban}))["enacted"], json!(true));
    days(56);
    with_world(abandon_two).unwrap();
    days(280);
    let (founded, still_shut) = with_world(|w| (w.econ.founded, shut(w))).unwrap();
    assert_eq!(founded, 0, "businesses were set up in the teeth of the ban");
    assert!(still_shut >= 1, "the shut businesses reopened although nobody could lawfully take them");
    let stats = call(json!({"cmd": "statutes"}))["statutes"].as_array().unwrap().iter().find(|s| s["title"] == "No New Trades").unwrap()["stats"].clone();
    assert!(stats["offences"].as_f64().unwrap_or(0.0) + stats["refrained"].as_f64().unwrap_or(0.0) > 0.0, "nobody ever wanted to: {stats}");
}

#[test]
fn a_wage_floor_far_above_the_market_still_costs_work() {
    let idle_after = |floor: bool| {
        call(json!({"cmd": "new", "seed": 4}));
        days(56);
        if floor {
            let s = json!({"title": "A High Floor", "summary": "Nobody may be paid less than 13 coins a day.", "jurisdiction": "", "clauses": [
                {"type": "price", "target": "wage", "min": "13", "max": "", "who": "is_adult", "sanction": {"fine": "30"}}]});
            assert_eq!(call(json!({"cmd": "propose", "statute": s}))["enacted"], json!(true));
        }
        // Unemployment averaged over the last two months of a further eight, as the town records it.
        days(224);
        let h = call(json!({"cmd": "history"}));
        let u: Vec<f64> = h["unemployment"].as_array().unwrap().iter().rev().take(56).map(|x| x.as_f64().unwrap()).collect();
        u.iter().sum::<f64>() / u.len() as f64
    };
    let (free, floored) = (idle_after(false), idle_after(true));
    assert!(free < 0.16, "without the floor {:.0}% are out of work", free * 100.0);
    assert!(floored > free + 0.08, "a floor of 13 put only {:.0}% out of work against {:.0}% without it", floored * 100.0, free * 100.0);
}

#[test]
fn a_cheap_trade_licence_is_bought_and_a_dear_one_shuts_the_trade() {
    // Where the law sells the right to take business premises, a would-be founder reckons the fee into
    // the venture: a small fee is paid and the business opens; a large one is a ban by another name.
    let founded_under = |fee: u32| {
        call(json!({"cmd": "new", "seed": 3}));
        let s = json!({"title": "The Trade Licence", "summary": "Business premises only for those who buy a licence.", "jurisdiction": "", "clauses": [
            {"type": "status", "name": "trade_licence", "description": "May take business premises", "gain": [{"by": "purchase", "fee": fee.to_string(), "who": "is_adult"}]},
            {"type": "conduct", "mode": "forbid", "action": "own_property", "who": "!has('trade_licence')", "when": "property_type != 'home'", "sanction": {"fine": "200"}}]});
        assert_eq!(call(json!({"cmd": "validate", "statute": s}))["errors"], json!([]));
        assert_eq!(call(json!({"cmd": "propose", "statute": s}))["enacted"], json!(true));
        days(56);
        with_world(abandon_two).unwrap();
        days(280);
        with_world(|w| {
            let ix = w.status_ix("trade_licence").expect("the status is registered");
            let licensed = w.persons.iter().filter(|p| p.has_status(ix)).count();
            (w.econ.founded, licensed)
        }).unwrap()
    };
    let (founded, licensed) = founded_under(30);
    assert!(founded >= 1 && licensed >= founded as usize, "under a 30-coin licence {founded} set up and {licensed} hold it");
    let (founded, _) = founded_under(400);
    assert_eq!(founded, 0, "a 400-coin licence did not keep anyone out");
}
