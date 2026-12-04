//! Research through its public interface, on towns founded by `worldgen` on generated codices: an agency's scholars
//! at work, guesses sharpening, finds made and used, a firm's own research and how long it holds what it finds.
use society::codex::TechGrant;
use society::research::{self, HELD_DAYS};
use society::statute::*;
use society::types::*;
use society::{engine, law, testkit, worldgen};

fn town(seed: u64, people: u32) -> World { worldgen::generate(seed, &Settings { population: people, ..Settings::default() }) }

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
        engine::run_days(&mut w, 1);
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

#[allow(dead_code)]
fn recipe_of(w: &World, t: TechId) -> Option<RecipeId> { w.codex.tech(t).grants.iter().find_map(|g| match g { TechGrant::Recipe { recipe } => Some(*recipe), _ => None }) }

#[test]
#[ignore]
fn prospects() {
    let seed: u64 = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
    let people: u32 = std::env::var("PEOPLE").ok().and_then(|s| s.parse().ok()).unwrap_or(600);
    let mut w = town(seed, people);
    engine::run_days(&mut w, 3);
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
}
