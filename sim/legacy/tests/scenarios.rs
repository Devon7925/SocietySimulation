//! A spread of statutes a player might write, each driven through the JSON
//! API exactly as the client drives it: validated, proposed (the player is
//! Sovereign and rules by decree at the founding), then lived under for
//! thirty days. Each must run without a panic, leave the town's books and
//! references sound, and visibly engage: its tallies move, or the thing it
//! creates exists.
use serde_json::{json, Value};
use society::api::{call_json, with_world};
use society::types::*;

const MONTH: u64 = 30 * SLOTS_PER_DAY as u64;

fn call(v: Value) -> Value {
    let reply: Value = serde_json::from_str(&call_json(&v.to_string())).expect("the reply is JSON");
    assert_eq!(reply["ok"], json!(true), "{} failed: {}", v["cmd"], reply["error"]);
    reply
}

/// A fresh town, a few days old so that everyone has settled into their week.
fn town(seed: u64) {
    call(json!({"cmd": "new", "seed": seed}));
    call(json!({"cmd": "step", "slots": 3 * SLOTS_PER_DAY}));
}

fn statute(title: &str, jurisdiction: &str, clauses: Value) -> Value {
    json!({"title": title, "summary": title, "jurisdiction": jurisdiction, "clauses": clauses})
}

/// Validate and propose; return the reply to `propose`.
fn propose(s: &Value) -> Value {
    let v = call(json!({"cmd": "validate", "statute": s}));
    assert_eq!(v["errors"], json!([]), "\"{}\" does not validate", s["title"]);
    assert!(!v["lines"].as_array().unwrap().is_empty(), "\"{}\" has no description", s["title"]);
    call(json!({"cmd": "propose", "statute": s}))
}

fn enact(s: &Value) {
    let r = propose(s);
    assert_eq!(r["enacted"], json!(true), "\"{}\" was not enacted by decree: {}", s["title"], r);
}

/// The statute's tallies as the client sees them.
fn stats_of(title: &str) -> Value {
    let all = call(json!({"cmd": "statutes"}));
    let s = all["statutes"].as_array().unwrap().iter().find(|s| s["title"] == title).unwrap_or_else(|| panic!("\"{title}\" is not on the book")).clone();
    assert_eq!(s["status"], json!("active"), "\"{title}\" is not in force");
    s["stats"].clone()
}
/// The same for a statute that may by now have been struck from the book.
fn stats_even_if_repealed(title: &str) -> (String, Value) {
    let all = call(json!({"cmd": "statutes"}));
    let s = all["statutes"].as_array().unwrap().iter().find(|s| s["title"] == title).unwrap_or_else(|| panic!("\"{title}\" is not on the book")).clone();
    (s["status"].as_str().unwrap_or("").to_string(), s["stats"].clone())
}
fn n(v: &Value, key: &str) -> f64 { v[key].as_f64().unwrap_or(0.0) }

/// Thirty more days, then: nothing is NaN, nobody's purse is deep in the red, every reference points at something.
fn live_a_month() {
    call(json!({"cmd": "step", "slots": MONTH}));
    let h = call(json!({"cmd": "history"}));
    assert!(h["day"].as_array().unwrap().len() >= 30);
    with_world(|w| {
        for h in &w.households {
            assert!(h.money.is_finite() && h.money > -1.0, "{} household has {} coins", h.name, h.money);
            assert!(h.stock.iter().all(|x| x.is_finite() && *x >= -0.01), "{} household's larder: {:?}", h.name, h.stock);
            if let Some(home) = h.home { assert!(home.ix() < w.places.len()); }
            for m in &h.members { assert!(m.ix() < w.persons.len()); }
        }
        for f in &w.firms {
            assert!(f.cash.is_finite() && f.stock.is_finite() && f.price.is_finite() && f.wage_offer.is_finite(), "{}", f.name);
            assert!(f.place.ix() < w.places.len());
            for p in &f.workers { assert_eq!(w.person(*p).job.as_ref().map(|j| j.firm), Some(f.id), "{} lists someone who does not work there", f.name); }
        }
        for j in &w.polity.jurisdictions { assert!(j.treasury.is_finite() && j.treasury > -0.5, "{} treasury {}", j.name, j.treasury); }
        for p in &w.persons {
            assert!(p.household.ix() < w.households.len() && p.loc.ix() < w.places.len());
            if !p.present { continue; }
            let nd = &p.needs;
            assert!([nd.hunger, nd.energy, nd.health, nd.social, nd.fun].iter().all(|x| x.is_finite()), "{}'s needs", p.full_name());
            assert!(p.wellbeing.total.is_finite() && p.trust.is_finite() && p.income.avg.is_finite());
            if let Some(j) = &p.job {
                assert!(j.firm.ix() < w.firms.len() && j.wage.is_finite());
                assert!(w.firms[j.firm.ix()].workers.contains(&p.id), "{} holds a job the firm does not know of", p.full_name());
            }
        }
        for pl in &w.places {
            if let Some(t) = pl.tenant { assert!(t.ix() < w.households.len()); }
            if let Owner::Household(h) = pl.owner { assert!(h.ix() < w.households.len()); }
        }
        let s = &w.stats;
        assert!(s.mean_wellbeing.is_finite() && s.median_wage.is_finite() && s.treasury.is_finite() && s.unemployment.is_finite() && s.price.iter().all(|p| p.is_finite() && *p > 0.0));
    }).expect("a world");
}

#[test]
fn an_ale_ban() {
    town(11);
    let title = "The Dry Town Act";
    enact(&statute(title, "", json!([
        {"type": "conduct", "mode": "forbid", "action": "consume", "who": "true", "when": "good == 'ale'", "sanction": {"fine": "5"}},
        {"type": "conduct", "mode": "forbid", "action": "sell", "who": "true", "when": "good == 'ale'", "sanction": {"fine": "20", "confiscate": true}},
    ])));
    live_a_month();
    // (A town deprived of its ale may not stand for it: in this seed the ban brings on a rising within
    // three weeks and the rebels strike it out. Either way it must have bitten while it stood.)
    let (status, s) = stats_even_if_repealed(title);
    assert!(status == "active" || status == "repealed");
    assert!(n(&s, "offences") + n(&s, "refrained") > 0.0, "nobody so much as thought of a drink: {s}");
    assert!(n(&s, "offences") > 0.0 || n(&s, "refrained") > 20.0);
}

#[test]
fn a_minimum_wage() {
    town(12);
    let title = "The Fair Wage Act";
    enact(&statute(title, "", json!([{"type": "price", "target": "wage", "min": "9.5", "max": "", "who": "is_adult", "sanction": {"fine": "15"}}])));
    live_a_month();
    let s = stats_of(title);
    let lowest = with_world(|w| w.persons.iter().filter(|p| p.present && p.age_on(w.day()) >= ADULT_AGE).filter_map(|p| p.job.as_ref()).filter(|j| !j.owner).map(|j| j.wage).fold(f32::MAX, f32::min)).unwrap();
    assert!(n(&s, "offences") + n(&s, "refrained") > 0.0 || lowest >= 9.49, "the floor touched nothing: lowest adult wage {lowest}, {s}");
    assert!(lowest >= 9.49 || n(&s, "offences") > 0.0, "wages below the floor ({lowest}) and nobody in breach: {s}");
}

#[test]
fn a_food_price_ceiling() {
    town(13);
    let title = "The Cheap Bread Act";
    enact(&statute(title, "", json!([{"type": "price", "target": "food", "max": "1.6", "min": "", "sanction": {"fine": "10"}}])));
    live_a_month();
    let s = stats_of(title);
    let dearest = with_world(|w| w.firms.iter().filter(|f| f.kind == FirmKind::Farm && f.open).map(|f| f.sell_price).fold(0.0, f32::max)).unwrap();
    assert!(n(&s, "offences") + n(&s, "refrained") > 0.0 || dearest <= 1.61, "the ceiling touched nothing: dearest farm price {dearest}, {s}");
}

#[test]
fn a_basic_income_from_a_wealth_levy() {
    town(14);
    let title = "The Common Dividend";
    enact(&statute(title, "", json!([
        {"type": "levy", "label": "Levy on fortunes", "base": "wealth", "rate": "wealth > 300 ? 0.02 : 0"},
        {"type": "transfer", "label": "Dividend", "amount": "1", "period": "day", "who": "is_adult"},
    ])));
    live_a_month();
    let s = stats_of(title);
    assert!(n(&s, "paid_out") > 100.0, "no dividend was paid: {s}");
    assert!(n(&s, "revenue") > 0.0 || n(&s, "evaded") > 0.0, "the levy fell on nobody: {s}");
}

#[test]
fn a_night_curfew() {
    town(15);
    let title = "The Curfew";
    enact(&statute(title, "", json!([{"type": "conduct", "mode": "forbid", "action": "be_outside", "who": "true", "when": "hour >= 21 || hour < 5", "sanction": {"fine": "2"}}])));
    live_a_month();
    let s = stats_of(title);
    assert!(n(&s, "offences") + n(&s, "refrained") > 0.0, "nobody was ever minded to be out at night: {s}");
}

#[test]
fn compulsory_schooling() {
    town(16);
    let title = "The Schooling Act";
    enact(&statute(title, "", json!([{"type": "conduct", "mode": "require", "action": "attend_school", "who": "age >= 6 && age < 14", "sanction": {"fine": "3"}}])));
    live_a_month();
    let s = stats_of(title);
    let (of_age, enrolled) = with_world(|w| {
        let kids: Vec<&Person> = w.persons.iter().filter(|p| p.present && (6.0..14.0).contains(&p.age_on(w.day()))).collect();
        (kids.len(), kids.iter().filter(|p| p.enrolled).count())
    }).unwrap();
    assert!(of_age > 0);
    assert!(n(&s, "offences") + n(&s, "refrained") > 0.0 || enrolled == of_age, "{enrolled} of {of_age} children enrolled and the statute's tallies never moved: {s}");
}

#[test]
fn seizing_one_named_farm() {
    town(17);
    let farm = with_world(|w| w.places.iter().find(|p| p.kind == PlaceKind::Farm && matches!(p.owner, Owner::Household(_))).map(|p| p.id).unwrap()).unwrap();
    let title = "The Farm Seizure";
    enact(&statute(title, "", json!([{"type": "property", "select": format!("id == {}", farm.0), "to": {"to": "state"}, "compensation": 0}])));
    let seized = |w: &mut World| (w.place(farm).owner, w.places.iter().filter(|p| p.kind == PlaceKind::Farm && matches!(p.owner, Owner::State(_))).count());
    let (owner, n_state) = with_world(seized).unwrap();
    assert!(matches!(owner, Owner::State(_)) && n_state == 1, "exactly the named farm passes to the town: {owner:?}, {n_state} state farms");
    live_a_month();
    let (owner, n_state) = with_world(seized).unwrap();
    assert!(matches!(owner, Owner::State(_)) && n_state == 1);
    // The firm on it follows the land, and is still a going concern or decently shut - not left pointing at its old owner.
    with_world(|w| { let f = w.place(farm).firm.map(|f| w.firm(f)).expect("the farm's firm"); assert!(matches!(f.owner, Owner::State(_)), "the firm is still {:?}", f.owner); });
    stats_of(title);
}

#[test]
fn a_licence_to_brew() {
    town(18);
    let title = "The Brewing Act";
    enact(&statute(title, "", json!([
        {"type": "status", "name": "licensed_brewer", "description": "May brew ale", "gain": [{"by": "purchase", "fee": "30", "who": "is_adult"}], "lose": [{"by": "after_days", "days": 28}]},
        {"type": "conduct", "mode": "forbid", "action": "produce", "who": "!has('licensed_brewer')", "when": "good == 'ale'", "sanction": {"fine": "30", "confiscate": true}},
    ])));
    live_a_month();
    let s = stats_of(title);
    let licensed = with_world(|w| w.status_names.iter().any(|x| x == "licensed_brewer") as u32 + w.persons.iter().filter(|p| p.statuses != 0).count() as u32).unwrap();
    assert!(licensed >= 1, "the status was never registered");
    assert!(n(&s, "revenue") > 0.0 || n(&s, "offences") + n(&s, "refrained") > 0.0, "nobody bought a licence, brewed without one, or gave up brewing: {s}");
}

#[test]
fn a_weekly_lottery() {
    town(19);
    let title = "The Lottery";
    enact(&statute(title, "", json!([{"type": "event", "label": "Weekly lottery", "trigger": {"on": "schedule", "period": "week", "weekday": 5, "hour": 12}, "condition": "treasury > 30",
        "effects": [{"do": "pay", "from": {"party": "treasury"}, "to": {"party": "people", "filter": "is_adult", "pick": "random", "n": 1}, "amount": "20"}]}])));
    live_a_month();
    let s = stats_of(title);
    assert!(n(&s, "paid_out") >= 20.0, "no prize was ever paid: {s}");
}

#[test]
fn an_elected_council_with_a_referendum() {
    town(20);
    let title = "The Council Act";
    enact(&statute(title, "", json!([
        // (The Sovereign keeps the office but gives up rule by decree, or the new procedure would never be used.)
        {"type": "office", "name": "Sovereign", "powers": ["command", "pardon", "judge"], "selection": {"by": "fixed"}, "holder": "keep"},
        {"type": "body", "name": "Council", "seats": 5, "selection": {"by": "election", "method": "proportional", "franchise": "is_adult"}, "term_days": 56, "salary": 1, "eligibility": "is_adult"},
        {"type": "procedure", "constitutional": false, "proposers": [{"who": "office", "name": "Sovereign"}, {"who": "body", "name": "Council"}],
            "steps": [{"step": "body", "name": "Council", "threshold": 0.5}, {"step": "referendum", "franchise": "is_adult", "weight": "1", "threshold": 0.5, "turnout": 0.2}]},
    ])));
    // A bill sent to the council before anyone sits on it waits for the first election rather than falling.
    let r = propose(&statute("A Motto", "", json!([{"type": "declaration", "text": "Slow and steady.", "rename_town": ""}])));
    assert_eq!(r["enacted"], json!(false), "ordinary law no longer passes by decree");
    call(json!({"cmd": "step", "slots": 2 * SLOTS_PER_DAY}));
    let fell_early = with_world(|w| w.chronicle.iter().any(|c| c.text.contains("A Motto") && (c.text.contains("fell") || c.text.contains("failed")))).unwrap();
    assert!(!fell_early, "the bill fell before the council had been elected");
    live_a_month();
    let g = call(json!({"cmd": "government"}));
    assert!(g.to_string().contains("Council"));
    let (seated, falls) = with_world(|w| {
        let b = w.polity.bodies.iter().find(|b| b.def.name == "Council" && !b.abolished).expect("the council exists");
        (b.members.len(), w.chronicle.iter().filter(|c| c.text.contains("A Motto") && c.text.contains("fell")).count())
    }).unwrap();
    assert!(seated > 0, "nobody was ever elected to the council");
    assert!(falls <= 1, "the chronicle records the same bill falling {falls} times");
    let decided = with_world(|w| w.statutes.iter().any(|s| s.title == "A Motto") || w.chronicle.iter().any(|c| c.text.contains("A Motto"))).unwrap();
    assert!(decided, "the bill vanished without a word in the chronicle");
}

#[test]
fn a_ward_only_rule() {
    town(21);
    let ward = with_world(|w| w.polity.jurisdictions[1].name.clone()).unwrap();
    let title = "The Ward Rate";
    enact(&statute(title, &ward, json!([{"type": "levy", "label": "Ward rate", "base": "head", "rate": "1", "who": "is_adult"}])));
    live_a_month();
    let s = stats_of(title);
    let (in_ward, elsewhere, chest) = with_world(|w| {
        let lives_in = |p: &Person| w.home_of(p.id).map(|h| w.place(h).ward == JurId(1)).unwrap_or(false);
        let adults: Vec<&Person> = w.persons.iter().filter(|p| p.present && p.age_on(w.day()) >= ADULT_AGE).collect();
        (adults.iter().filter(|p| lives_in(p)).count(), adults.iter().filter(|p| !lives_in(p)).count(), w.polity.jurisdictions[1].treasury)
    }).unwrap();
    assert!(in_ward > 0 && elsewhere > 0);
    let due = in_ward as f64 * 4.0;
    assert!(n(&s, "revenue") + n(&s, "evaded") > 0.0, "the ward rate fell on nobody: {s}");
    assert!(n(&s, "revenue") + n(&s, "evaded") <= due * 1.5 + 4.0, "more was levied than the ward's {in_ward} adults could owe in a month: {s}");
    assert!(chest > 0.0 || n(&s, "revenue") == 0.0, "the rate was paid but the ward's chest is empty");
}

#[test]
fn a_research_budget() {
    town(22);
    let title = "The Agronomy Fund";
    enact(&statute(title, "", json!([{"type": "research", "field": "agronomy", "per_day": 8}])));
    live_a_month();
    let s = stats_of(title);
    let (academy, materials, progress) = with_world(|w| (w.firms.iter().any(|f| f.kind == FirmKind::Academy), w.research.materials, w.research.progress.iter().sum::<f32>() + w.research.level.iter().sum::<u32>() as f32)).unwrap();
    assert!(academy, "no academy was founded");
    assert!(n(&s, "paid_out") > 0.0 || materials > 0.0 || progress > 0.0, "the fund paid for nothing: {s}, materials {materials}, progress {progress}");
}

#[test]
fn an_informer_reward_and_a_bounty_paid_watch() {
    town(23);
    let title = "The Vigilance Act";
    enact(&statute(title, "", json!([
        {"type": "instrument", "kind": "informer_reward", "share": 0.25, "flat": 2, "on": true},
        {"type": "unit", "name": "Bounty Men", "staff": 2, "wage": 4, "fine_share": 0.2, "bounty": 3, "quota_per_week": 0, "quota_penalty": 0, "posts": "type in ['plaza','market','street','tavern']", "shift": "day", "mandate": [], "commander": "Sovereign", "armed": true, "eligibility": "is_adult && convictions == 0"},
        {"type": "conduct", "mode": "forbid", "action": "consume", "who": "true", "when": "good == 'ale' && place == 'tavern' && hour >= 20", "sanction": {"fine": "4"}},
    ])));
    live_a_month();
    let s = stats_of(title);
    let (unit, reward) = with_world(|w| (
        w.polity.units.iter().any(|u| u.def.name == "Bounty Men" && !u.disbanded && u.firm.ix() < w.firms.len()),
        w.polity.instruments.iter().any(|i| matches!(i.def.kind, society::statute::InstrumentKind::InformerReward { .. })),
    )).unwrap();
    assert!(unit && reward, "the unit or the reward was not set up");
    assert!(n(&s, "offences") + n(&s, "refrained") > 0.0, "the late-drinking rule never came up: {s}");
}

#[test]
fn an_official_assessment_and_a_rule_that_reads_it() {
    town(24);
    let title = "The Industry Prize";
    enact(&statute(title, "", json!([
        {"type": "assessment", "name": "industry", "measures": "diligence", "who": "is_adult", "period": "year", "cost": 1, "sanction": {"fine": "2"}},
        {"type": "transfer", "label": "Prize for the industrious", "amount": "1", "period": "week", "who": "tested('industry') && score('industry') > 0.5"},
    ])));
    live_a_month();
    let s = stats_of(title);
    let tested = with_world(|w| w.persons.iter().filter(|p| p.present && !p.scores.is_empty()).count()).unwrap();
    assert!(tested > 0, "nobody was examined");
    assert!(n(&s, "paid_out") > 0.0, "nobody's recorded score earned them the prize: {s}");
}

/// Not a statute, but seen from the same side of the glass: after ten days every child old enough to
/// tell of their day has something in their diary, and none has a page a day.
#[test]
fn children_keep_a_sparse_diary() {
    call(json!({"cmd": "new", "seed": 25}));
    call(json!({"cmd": "step", "slots": 10 * SLOTS_PER_DAY}));
    with_world(|w| {
        let day = w.day();
        let kids: Vec<&Person> = w.persons.iter().filter(|p| p.present && (5.0..12.0).contains(&p.age_on(day))).collect();
        assert!(kids.len() > 5);
        let silent = kids.iter().filter(|p| p.diary.is_empty()).count();
        assert!(silent * 10 <= kids.len(), "{silent} of {} children have written nothing in ten days", kids.len());
        for p in &kids { assert!(p.diary.len() <= 10, "{} has {} entries in ten days", p.full_name(), p.diary.len()); }
    }).unwrap();
}

#[test]
fn a_harsh_law_on_the_first_day_of_play_is_resisted() {
    // A town started as the browser starts it has lived a year under its charter before the player's first
    // law, so people have a life they were used to: a two-thirds tithe and a ban on ale decreed at once are
    // resented and stood against, and within a few weeks the Sovereign who decreed them is out.
    let reply: Value = serde_json::from_str(&call_json(&json!({"cmd": "new", "seed": 1, "settle": 28}).to_string())).unwrap();
    assert_eq!(reply["ok"], json!(true));
    let hard = json!({"title": "The Hard Hand", "summary": "Two thirds of all income to the treasury, and no ale.", "jurisdiction": "", "clauses": [
        {"type": "levy", "label": "the great tithe", "base": "income", "rate": "0.66", "who": "true"},
        {"type": "conduct", "mode": "forbid", "action": "consume", "who": "true", "when": "good == 'ale'", "sanction": {"fine": "20"}}]});
    let r: Value = serde_json::from_str(&call_json(&json!({"cmd": "propose", "statute": hard}).to_string())).unwrap();
    assert_eq!(r["enacted"], json!(true), "{r}");
    let mut out_after = None;
    for d in 1..=42 {
        let f: Value = serde_json::from_str(&call_json(&json!({"cmd": "step", "slots": SLOTS_PER_DAY}).to_string())).unwrap();
        if f["in_office"] == json!(false) { out_after = Some(d); break; }
    }
    assert!(out_after.is_some(), "six weeks of a two-thirds tithe and the Sovereign still sits");
}
