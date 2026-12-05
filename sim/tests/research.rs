//! Research through its public interface, on towns founded by `worldgen` on generated codices: an agency's scholars
//! at work, guesses sharpening, finds made and used, a firm's own research and how long it holds what it finds.
use society::codex::TechGrant;
use society::research::{self, HELD_DAYS};
use society::statute::*;
use society::types::*;
use society::{economy, engine, law, testkit, worldgen};
use std::time::Instant;

fn town(seed: u64, people: u32) -> World { worldgen::generate(seed, &Settings { population: people, ..Settings::default() }) }

/// Run the town for some days, playing the part of `life` (still a stub, under which nobody eats or sleeps): each
/// night everyone is fed, rested and well, so that the town lives long enough for research to come to something.
fn live(w: &mut World, days: u32) {
    for _ in 0..days {
        engine::run_days(w, 1);
        for p in w.present() { for want in society::codex::ALL_WANTS { society::life::add_want(w, p, want, 100.0); } }
    }
}

fn clause(json: &str) -> Clause { serde_json::from_str(json).unwrap_or_else(|e| panic!("bad clause {json}: {e}")) }
fn statute(title: &str, clauses: &[&str]) -> Statute { Statute::draft(title, clauses.iter().map(|c| clause(c)).collect()) }
fn q(s: &str) -> String { serde_json::to_string(s).unwrap() }
fn sound(w: &World) { let bad = testkit::check(w); assert!(bad.is_empty(), "{bad:#?}"); }

/// Fund research in a field (or toward one tech) at so many coins a day.
fn fund(w: &mut World, subject: &str, per_day: f32) -> StatuteId {
    let s = statute("The Learning Act", &[&format!(r#"{{"type":"research","field":{},"per_day":{per_day}}}"#, q(subject))]);
    let bad = law::validate(w, &s);
    assert!(bad.is_empty(), "{bad:#?}");
    law::enact(w, s, "decree")
}

/// The field whose scholars are most to be had in town, and with something in it that can be studied.
fn likely_field(w: &World) -> String {
    let open = research::available(w);
    let mut best: Option<(usize, String)> = None;
    for f in &w.codex.fields {
        if !open.iter().any(|t| w.codex.tech(*t).field == f.id) { continue; }
        let n = research::staff::knowers(w, f.scholars).len();
        if best.as_ref().is_none_or(|b| n > b.0) { best = Some((n, f.name.clone())); }
    }
    best.expect("something can be studied").1
}

#[test]
#[ignore]
fn explore() {
    let seed: u64 = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
    let people: u32 = std::env::var("PEOPLE").ok().and_then(|s| s.parse().ok()).unwrap_or(600);
    let budget: f32 = std::env::var("BUDGET").ok().and_then(|s| s.parse().ok()).unwrap_or(60.0);
    let mut w = town(seed, people);
    let field = likely_field(&w);
    println!("field {field}: {} knowers; day wage {:.1}", research::staff::knowers(&w, w.codex.field(w.codex.field_named(&field).unwrap()).scholars).len(), w.day_wage());
    fund(&mut w, &field, budget);
    let known0 = w.stats.techs_known;
    for d in 0..120 {
        live(&mut w, 1);
        let ps: Vec<String> = w.research.projects.iter().map(|p| { let t = w.codex.tech(p.tech); format!("{}:{} {:.0}/{:.0}(g{:.0}) s{}", p.funder.0, t.name, t.progress, t.cost, t.guess, research::scholars_of(&w, p.funder)) }).collect();
        if d % 5 == 0 { println!("day {d}: known {} done {:?} {:?}", w.stats.techs_known - known0, w.research.done, ps); }
        if d < 3 {
            for p in w.research.projects.clone() {
                let craft = w.codex.field(w.codex.tech(p.tech).field).scholars;
                for s in research::work::scholars(&w, p.funder, craft) { let per = w.person(s); println!("   scholar {} m{:.2} edu{:.2} jobs {:?} loc {:?} act {:?}", s.0, per.mastery(craft), per.education, per.jobs, per.loc, per.activity); }
                for (g, q) in &w.codex.tech(p.tech).materials { println!("   material {} x{q}: price {:.2} sellers {} sold {:.1} stock {:.2} class {:?} import {:?}", w.codex.good(*g).name, research::staff::price(&w, *g), w.stats.sellers.get(g.ix()).copied().unwrap_or(0), w.stats.sold[g.ix()], w.firm(p.funder).has(*g), w.codex.good(*g).class, society::economy::import_price(&w, *g)); }
                println!("   sites {:?} labour yesterday {:?}", w.firm(p.funder).sites, w.firm(p.funder).ext.labour_yesterday);
            }
        }
    }
    println!("private {:?} held {:?}", w.research.private, w.research.held);
    for e in w.chronicle.iter().filter(|e| e.text.contains("worked out") || e.text.contains("common")) { println!("  day {}: {}", e.slot / SLOTS_PER_DAY, e.text); }
    sound(&w);
}

fn recipe_of(w: &World, t: TechId) -> Option<RecipeId> { w.codex.tech(t).grants.iter().find_map(|g| match g { TechGrant::Recipe { recipe } => Some(*recipe), _ => None }) }

#[test]
#[ignore]
fn prospects() {
    let seed: u64 = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
    let people: u32 = std::env::var("PEOPLE").ok().and_then(|s| s.parse().ok()).unwrap_or(600);
    let mut w = town(seed, people);
    live(&mut w, 3);
    let mut n = 0;
    for f in 0..w.firms.len() {
        let firm = FirmId(f as u32);
        if let Some((t, g, c, k)) = research::private::prospect(&w, firm) {
            n += 1;
            let mgr = w.firm(firm).manager;
            let v = mgr.map(|m| society::decide::venture_value(&w, m, g, 1.0, 30.0)).unwrap_or(0.0);
            println!("{} cash {:.0}: {} gain {:.0} cost {:.0} scholars {k} felt {:.0}", w.firm(firm).name, w.firm(firm).cash, w.codex.tech(t).name, g, c, v);
        }
    }
    println!("{n} of {} firms have a prospect", w.firms.len());
    // Why not: recipes shown, their margins at today's prices, and who could use or sell them.
    let shown: Vec<RecipeId> = research::available(&w).into_iter().flat_map(|t| research::shown_grants(&w, t)).filter_map(|g| match g { TechGrant::Recipe { recipe } => Some(recipe), _ => None }).collect();
    let hidden: usize = research::available(&w).into_iter().map(|t| w.codex.tech(t).grants.iter().filter(|g| matches!(g, TechGrant::Recipe { .. })).count()).sum();
    println!("{} recipes shown among the available techs ({hidden} in all)", shown.len());
    for r in &shown {
        let rec = w.codex.recipe(*r);
        let users = w.firms.iter().filter(|f| research::private::worth_to(&w, f.id, *r) > 0.0).count();
        let could = w.firms.iter().filter(|f| f.open && f.sites.iter().any(|b| w.buildings[b.ix()].kind == rec.building)).count();
        println!("  {}: margin {:.2} a station-day; {could} firms with premises of the kind, {users} would gain", rec.name, research::choose::recipe_margin(&w, rec));
    }
}

/// The available tech a town would most readily find and use: one granting a recipe plainly, its materials to be
/// had, the least the town guesses it takes. (The test reads only what the town sees.)
fn likely_tech(w: &World) -> Option<TechId> {
    research::available(w).into_iter()
        .filter(|t| research::choose::pace(w, *t) >= 1.0 && research::shown_grants(w, *t).iter().any(|g| match g {
            // A recipe worked in premises of a kind the town already has.
            TechGrant::Recipe { recipe } => { let k = w.codex.recipe(*recipe).building; w.buildings.iter().filter(|b| b.standing && b.kind == k).count() >= 3 }
            _ => false,
        }))
        .min_by(|a, b| { let k = |t: &TechId| w.codex.tech(*t).guess / (research::staff::knowers(w, w.codex.field(w.codex.tech(*t).field).scholars).len() as f32 + 0.5); k(a).total_cmp(&k(b)) })
}

/// Run a town with research funded until the first find, at most `days`. The day of the find, if any.
fn first_find(w: &mut World, days: u32) -> Option<u32> {
    let known = w.stats.techs_known;
    for d in 1..=days {
        live(w, 1);
        if w.stats.techs_known > known { return Some(d); }
    }
    None
}

#[test]
fn a_funded_agency_finds_a_tech_and_the_recipe_it_grants_is_taken_up() {
    // A town where some few know the craft of what is to be studied.
    let (mut w, tech) = [5u64, 3, 1, 2, 4, 6].iter().map(|s| town(*s, 1000)).find_map(|w| { let t = likely_tech(&w)?; (research::staff::knowers(&w, w.codex.field(w.codex.tech(t).field).scholars).len() >= 3).then_some((w, t)) }).expect("a town with something to study");
    let coin = w.coin();
    let kind_of = |w: &World, r: RecipeId| w.codex.recipe(r).building;
    let recipe = research::shown_grants(&w, tech).iter().find_map(|g| match g {
        TechGrant::Recipe { recipe } if w.buildings.iter().filter(|b| b.standing && b.kind == kind_of(&w, *recipe)).count() >= 3 => Some(*recipe),
        _ => None,
    }).unwrap();
    assert!(!w.codex.recipe_known(recipe));
    // Before it is found nobody may work it: the economy's own door asks.
    let premises = |w: &World| w.buildings.iter().find(|b| b.standing && b.kind == kind_of(w, recipe) && b.firms.iter().any(|f| w.firm(*f).open && !w.firm(*f).is_agency())).map(|b| (b.id, *b.firms.iter().find(|f| w.firm(**f).open && !w.firm(**f).is_agency()).unwrap()));
    let (b0, f0) = premises(&w).expect("a firm in premises of the kind");
    assert!(economy::add_line(&mut w.clone(), f0, recipe, b0, 1).is_err());
    let name = w.codex.tech(tech).name.clone();
    let guess = w.codex.tech(tech).guess;
    let budget = 8.0 * w.day_wage();
    fund(&mut w, &name, budget);
    let mut found = None;
    for d in 1..=300 { live(&mut w, 1); if w.codex.known[tech.ix()] { found = Some(d); break; }
        if std::env::var("TRACE").is_ok() && d % 10 == 0 { let a = w.polity.agencies.iter().find(|a| a.def.name.starts_with("Scholars of")).unwrap().firm; let c = w.codex.field(w.codex.tech(tech).field).scholars; let ks: Vec<String> = research::staff::knowers(&w, c).iter().map(|p| format!("{}:{:.2}r{:.2}{:?}", p.0, w.person(*p).mastery(c), economy::reservation_wage(&w, *p), w.person(*p).jobs.iter().map(|e| (e.firm.0, (e.wage * 100.0).round() / 100.0)).collect::<Vec<_>>())).collect(); println!("day {d}: staff {:?} wage {:?} wanted {:?} cash {:.0} going {:.2} knowers {ks:?}", w.firm(a).staff, w.firm(a).wage, w.firm(a).wanted, w.firm(a).cash, research::staff::going(&w, c)); } }
    let agency = w.polity.agencies.iter().find(|a| a.def.name.starts_with("Scholars of")).map(|a| a.firm).unwrap();
    println!("{name}: guessed {guess:.0} scholar-days, took {:.0}; found on day {found:?} by {} scholars; {:.1} scholar-days done in all", w.codex.tech(tech).cost, research::scholars_of(&w, agency).max(w.firm(agency).staff.len() as u32), w.research.total_done);
    let day = found.expect("found within the year's work");
    assert!(day >= 7, "work takes time");
    assert!(w.research.held.is_empty(), "the town's finds are nobody's to hold");
    assert!(w.firm(agency).sites.len() == 1, "seated in a public building");
    assert!(w.codex.recipe_known(recipe) && research::may_use(&w, f0, recipe));
    assert!(w.chronicle.iter().any(|e| e.text.contains(&name) && e.text.contains("worked out")));
    // Somebody takes it up: on their own account within a few weeks (entry is weighed weekly), or else - playing the
    // part of a founder - a firm already in premises of the kind, through the economy's door.
    let mut used = None;
    for d in 0..28 { if w.firms.iter().any(|f| f.open && f.runs(recipe)) { used = Some(d); break; } live(&mut w, 1); }
    println!("taken up of its own accord: {used:?}");
    if used.is_none() {
        let (b, f) = premises(&w).expect("premises of the kind still stand");
        assert_eq!(economy::add_line(&mut w, f, recipe, b, 1), Ok(()));
        live(&mut w, 2);
    }
    assert!(w.firms.iter().any(|f| f.open && f.runs(recipe)), "the recipe is worked by some firm");
    let drift = w.coin() - coin - w.flows.net();
    println!("coin {coin:.0} at the founding; unaccounted {drift:+.3}");
    assert!(drift.abs() < 3e-6 * coin.max(1e5), "coin moved only through its doors (f32 sums over a million coins aside)");
    sound(&w);
}

#[test]
fn guesses_draw_toward_the_truth_as_work_is_done() {
    let mut w = town(7, 300);
    // A tech the town has badly misjudged (the test may look at the truth; nobody in town does).
    let off = |w: &World, t: TechId| (w.codex.tech(t).guess / w.codex.tech(t).cost).ln().abs();
    let tech = research::available(&w).into_iter().max_by(|a, b| off(&w, *a).total_cmp(&off(&w, *b))).unwrap();
    let start = off(&w, tech);
    assert!(start > 0.3, "some guess is well out ({start})");
    let firm = w.polity.agencies[0].firm;
    let cost = w.codex.tech(tech).cost;
    let mut last = start;
    for k in 1..10 {
        research::work::advance(&mut w, tech, cost / 10.0 - 0.01, firm);
        let e = off(&w, tech);
        assert!(e <= last + 1e-4, "step {k}: {e} after {last}");
        assert!(w.codex.tech(tech).guess > w.codex.tech(tech).progress, "nobody thinks it done before it is");
        last = e;
    }
    println!("guess out by a factor of {:.2} at first, {:.2} at nine tenths done", start.exp(), last.exp());
    assert!(last < 0.4 * start);
    assert!(!w.codex.known[tech.ix()]);
    research::work::advance(&mut w, tech, cost, firm);
    assert!(w.codex.known[tech.ix()] && w.codex.tech(tech).guess == cost);
}

#[test]
fn an_unfunded_town_finds_nothing() {
    let mut w = town(5, 1000);
    let coin = w.coin();
    let known = w.stats.techs_known;
    let progress: f32 = w.codex.techs.iter().map(|t| t.progress).sum();
    let mut private = false;
    for _ in 0..120 {
        live(&mut w, 1);
        assert!(w.research.projects.iter().all(|p| !w.firm(p.funder).is_agency()), "no agency studies anything");
        private |= !w.research.private.is_empty();
    }
    println!("firms at research of their own: {private}; coin unaccounted {:+.3}", w.coin() - coin - w.flows.net());
    if !private {
        assert_eq!(w.stats.techs_known, known);
        assert_eq!(w.codex.techs.iter().map(|t| t.progress).sum::<f32>(), progress);
        assert_eq!(w.research.total_done, 0.0);
    }
    sound(&w);
}

/// A firm's own find, made alone: (the world, the firm, the recipe it holds). None if the town has nothing to find
/// that grants a recipe, or no firm to find it.
fn a_private_find(seed: u64) -> Option<(World, FirmId, RecipeId)> {
    let mut w = town(seed, 600);
    live(&mut w, 1);
    let tech = research::available(&w).into_iter().find(|t| recipe_of(&w, *t).is_some())?;
    let recipe = recipe_of(&w, tech)?;
    let firm = w.firms.iter().find(|f| f.open && !f.is_agency() && f.manager.is_some_and(|m| w.person(m).present) && !f.sites.is_empty()).map(|f| f.id)?;
    research::begin(&mut w, firm, tech).unwrap();
    let cost = w.codex.tech(tech).cost;
    assert!(research::work::advance(&mut w, tech, cost, firm), "the firm's scholars alone found it");
    Some((w, firm, recipe))
}

/// Pooled over towns: whether a manager who keeps the law gives a find up is a weighing (`decide::would_break`) of
/// what holding it is worth against the weight of the law with them, which drifts as they come to like the law less
/// for what it costs them; one town's manager can come down on either side on the day it first binds. So: in every
/// town the hold lasts without the statute and never ends before the statute says, and in most it ends early.
#[test]
fn a_firm_holds_its_find_and_a_statute_can_shorten_the_hold() {
    let (mut towns, mut early) = (0, 0);
    for seed in [5u64, 1, 2, 3, 4, 6] {
        let Some((mut w, firm, recipe)) = a_private_find(seed) else { continue };
        towns += 1;
        let other = w.firms.iter().find(|f| f.open && f.id != firm).map(|f| f.id).unwrap();
        assert!(w.codex.recipe_known(recipe));
        assert!(research::may_use(&w, firm, recipe) && !research::may_use(&w, other, recipe), "theirs alone for now");
        let until = w.research.held.iter().find(|h| h.0 == recipe).unwrap().2;
        assert_eq!(until, w.day() + HELD_DAYS);
        // Left alone, the hold lasts.
        let mut plain = w.clone();
        live(&mut plain, 14);
        assert!(!research::may_use(&plain, other, recipe) && research::may_use(&plain, firm, recipe), "seed {seed}: the hold lasts");
        // A statute: nobody may keep a find to themselves more than a week. A law-abiding manager gives it up.
        let m = w.firm(firm).manager.unwrap();
        let s = statute("The Open Workshops Act", &[r#"{"type":"conduct","mode":"forbid","action":"produce","when":"share_of_market >= 1 and quantity > 7","sanction":{"fine":"100000"}}"#]);
        assert!(law::validate(&w, &s).is_empty(), "{:?}", law::validate(&w, &s));
        let sid = law::enact(&mut w, s, "decree");
        { let p = w.person_mut(m); p.prefs[Pref::Conformity] = 1.0; p.prefs[Pref::Risk] = 0.0; p.trust = 1.0; p.set_opinion(sid, 1.0); }
        let mut released = None;
        for d in 1..=14 {
            live(&mut w, 1);
            if research::may_use(&w, other, recipe) { released = Some(d); break; }
        }
        println!("seed {seed}: held {HELD_DAYS} days without the statute; released on day {released:?} with it");
        if let Some(d) = released {
            assert!(d >= 7, "seed {seed}: not before the statute says");
            assert!(w.chronicle.iter().any(|e| e.text.contains("gives how to do")));
            early += 1;
        }
        sound(&w);
    }
    println!("the hold ended early under the statute in {early} of {towns} towns");
    assert!(towns >= 4, "enough towns had a find to make");
    assert!(early * 3 >= towns * 2, "the hold ends early under the statute in most towns");
}

#[test]
fn a_firm_weighs_its_own_research_by_its_guesses() {
    let mut w = town(5, 600);
    live(&mut w, 2);
    let mut seen = 0;
    for f in 0..w.firms.len() {
        let firm = FirmId(f as u32);
        let Some((t, gain, cost, n)) = research::private::prospect(&w, firm) else { continue };
        seen += 1;
        // Only what is shown to the town is weighed.
        assert!(research::shown_grants(&w, t).iter().any(|g| matches!(g, TechGrant::Recipe { .. })));
        assert!(gain > 0.0 && cost > 0.0 && (1..=research::private::MOST_SCHOLARS).contains(&n));
    }
    println!("{seen} of {} firms see research worth a look", w.firms.len());
    // A firm that begins offers places to scholars, and lets them go when it gives up.
    let (tech, firm) = {
        let firm = w.firms.iter().find(|f| f.open && !f.is_agency() && f.manager.is_some() && !f.sites.is_empty()).map(|f| f.id).unwrap();
        let t = research::available(&w).into_iter().find(|t| { let c = w.codex.field(w.codex.tech(*t).field).scholars; research::staff::knowers(&w, c).len() >= 2 }).unwrap();
        (t, firm)
    };
    research::begin(&mut w, firm, tech).unwrap();
    w.research.private.push(research::Private { firm, tech, scholars: 2, since: w.day(), gain: 1.0, cost: 1.0 });
    w.mint(Owner::Firm(firm), 100.0 * w.day_wage(), Door::Mint);
    let craft = w.codex.field(w.codex.tech(tech).field).scholars;
    for _ in 0..7 { live(&mut w, 1); }
    let had = research::work::scholars(&w, firm, craft).len();
    println!("a firm at its own research took on {had} scholars in a week");
    research::private::wind_up(&mut w, firm, "test");
    assert!(research::work::scholars(&w, firm, craft).is_empty() && !w.research.projects.iter().any(|p| p.funder == firm));
    sound(&w);
}

#[test]
fn research_costs_little_per_person_day() {
    let mut w = town(5, 2000);
    let field = likely_field(&w);
    let budget = 6.0 * w.day_wage();
    fund(&mut w, &field, budget);
    let (mut ns, mut days) = (0u128, 0u32);
    for _ in 0..28 {
        for _ in 0..SLOTS_PER_DAY {
            let sod = w.slot_of_day();
            if sod == 0 || sod == SLOTS_PER_DAY - 1 {
                let mut c = w.clone();
                let t = Instant::now();
                if sod == 0 { research::start_of_day(&mut c); } else { research::end_of_day(&mut c); }
                ns += t.elapsed().as_nanos();
            }
            engine::step(&mut w);
        }
        days += 1;
    }
    let per = ns as f64 / (days as f64 * w.stats.population.max(1) as f64);
    println!("research: {per:.1} ns per person-day ({} people, {} scholars, {} projects)", w.stats.population, w.research.projects.iter().map(|p| research::scholars_of(&w, p.funder)).sum::<u32>(), w.research.projects.len());
    if !cfg!(debug_assertions) { assert!(per < 1000.0, "{per} ns per person-day"); }
}

/// How long first finds take over several seeds at a few funding levels (budgets in days of the going wage).
/// `cargo test --release --test research first_finds -- --ignored --nocapture`
#[test]
#[ignore]
fn first_finds() {
    let seeds: Vec<u64> = std::env::var("SEEDS").ok().map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or(vec![1, 2, 3, 4, 5]);
    let people: u32 = std::env::var("PEOPLE").ok().and_then(|s| s.parse().ok()).unwrap_or(1000);
    for &seed in &seeds {
        let mut line = format!("seed {seed}:");
        for level in [1.0f32, 3.0, 8.0] {
            let mut w = town(seed, people);
            let field = likely_field(&w);
            let budget = level * w.day_wage();
            fund(&mut w, &field, budget);
            let d = first_find(&mut w, 336);
            let what = w.research.found_day.last().map(|(t, _)| { let t = w.codex.tech(*t); format!("{} ({:.0}sd, guessed {:.0})", t.name, t.cost, w.research.first_guess.iter().find(|(x, _)| *x == t.id).map(|(_, g)| *g).unwrap_or(t.guess)) }).unwrap_or_default();
            let sch: u32 = w.research.projects.iter().map(|p| research::scholars_of(&w, p.funder)).sum();
            line += &format!("  x{level}: {} {what} [{sch} scholars, {} knowers]", d.map(|d| format!("day {d}")).unwrap_or("none in 336 days".into()), research::staff::knowers(&w, w.codex.field(w.codex.field_named(&field).unwrap()).scholars).len());
        }
        println!("{line}");
    }
}
