//! Public things in a synthetic town built from generated worlds: hazards and what they cost, works and what
//! they save, subscriptions and how far they fall short.
use society::codex::gen::{generate, GenOptions};
use society::public::harness::{self, Shields, Spec};
use society::testkit::check;

#[test]
fn a_synthetic_town_is_sound() {
    let codex = generate(3, GenOptions::default());
    let mut spec = Spec::new(3, 600);
    spec.shields = Shields::All;
    let (w, t) = harness::town(codex, &spec);
    let bad = check(&w);
    assert!(bad.is_empty(), "{:?}", &bad[..bad.len().min(8)]);
    assert!(w.persons.len() >= 590 && !t.works.is_empty(), "{} people, {} works, {} parcels", w.persons.len(), t.works.len(), w.parcels.len());
}

#[test]
#[ignore]
fn shield_works_cost_print() {
    for seed in 1..=4u64 {
        let codex = generate(seed, GenOptions::default());
        for b in codex.buildings.iter().filter(|b| b.class == society::codex::BuildingClass::Infra) {
            let mats: f32 = b.materials.iter().map(|(g, q)| codex.goods[g.ix()].base_price * q).sum();
            println!("seed {seed} {} reach {} per 10 tiles: {:.0} coins ({:.0} h labour = {:.0} coins, materials {:.0}), upkeep {:.1}%/yr, serves {:?}", b.name, b.reach, codex.build_cost(b.id), b.build_hours, b.build_hours * codex.base_wage, mats, b.upkeep * 100.0, b.serves);
        }
    }
}

#[test]
#[ignore]
fn hazard_costs_print() {
    let seeds: u64 = std::env::var("SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(4);
    let people: u32 = std::env::var("PEOPLE").ok().and_then(|s| s.parse().ok()).unwrap_or(1000);
    let years: u32 = std::env::var("YEARS").ok().and_then(|s| s.parse().ok()).unwrap_or(10);
    for seed in 1..=seeds {
        let codex = generate(seed, GenOptions::default());
        for sh in [Shields::None, Shields::All] {
            let c = harness::hazard_costs(&codex, seed, people, years, sh);
            let wage = codex.base_wage;
            for (hz, kind, h, cost) in &c.hazards {
                println!("seed {seed} {:?} {:?} {:?}: strikes {}/{}y loss/yr {:.0} = {:.2}% of product; shield cost/yr {:.0}; sick {} touched {} deaths {} ruined {}", sh, hz, kind, h.strikes, c.years, h.coins(wage) / c.years as f32, 100.0 * h.coins(wage) / c.years as f32 / c.product, cost, h.fell_sick, h.touched, h.deaths, h.buildings_ruined);
            }
            println!("seed {seed} {:?}: felt {:.2}% of income", sh, 100.0 * c.felt / c.income.max(1.0));
        }
    }
}
