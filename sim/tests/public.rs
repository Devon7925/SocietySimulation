//! Public things in a synthetic town built from generated worlds: hazards and what they cost, works and what
//! they save, subscriptions and how far they fall short.
use society::codex::gen::{generate, GenOptions};
use society::public::harness::{self, Shields, Spec};
use society::testkit::check;

#[test]
fn a_synthetic_town_is_sound() {
    let codex = generate(5, GenOptions::default());
    let mut spec = Spec::new(5, 1000);
    spec.shields = Shields::All;
    let (w, t) = harness::town(codex, &spec);
    let bad = check(&w);
    assert!(bad.is_empty(), "{:?}", &bad[..bad.len().min(8)]);
    assert!(w.persons.len() >= 990 && !t.works.is_empty(), "{} people, {} works, {} parcels", w.persons.len(), t.works.len(), w.parcels.len());
}

/// Share of the shielding works' upkeep that the town's own subscriptions raise, with no agency keeping them, after
/// some weeks of households and firms weighing their part. (share raised, the works' worth to the town over their
/// upkeep, payers)
fn subscribed_share(seed: u64, people: u32, community: f32, weeks: u32) -> (f32, f32, usize, usize) {
    let codex = generate(seed, GenOptions::default());
    let mut spec = Spec::new(seed, people);
    spec.shields = Shields::All;
    let (mut w, t) = harness::town(codex, &spec);
    society::public::dissolve_agency(&mut w, "The Keepers of the Works");
    let k = society::types::Pref::Community as usize;
    for p in w.persons.iter_mut() { p.prefs.0[k] = (community + (p.prefs.0[k] - 0.5) * 0.4).clamp(0.0, 1.0); }
    for _ in 0..weeks * 7 { harness::day(&mut w, 1.0); }
    let (mut need, mut paid, mut worth) = (0.0, 0.0, 0.0);
    for (_, b) in &t.works {
        let up = society::housing::upkeep_cost(&w, *b).coins;
        let wo = w.public.worth.iter().find(|(x, _, _)| x == b).map(|(_, v, _)| *v).unwrap_or(0.0);
        need += up;
        paid += society::public::subscribed(&w, *b);
        worth += wo;
    }
    let payers = w.public.subscriptions.len();
    let bad = check(&w);
    assert!(bad.is_empty(), "{:?}", &bad[..bad.len().min(6)]);
    (paid / need.max(1e-6), worth / need.max(1e-6), payers, t.works.len())
}

#[test]
fn private_provision_falls_short_as_the_town_free_rides() {
    let (paid, worth, payers, works) = subscribed_share(5, 1000, 0.5, 3);
    assert!(works > 0);
    println!("1000 people, middling care for neighbours: subscriptions raise {:.0}% of the works' upkeep; the works are worth {:.2}x their upkeep to those they reach; {payers} payers", paid * 100.0, worth);
    assert!(paid < 1.0, "nobody is made to, and nobody does, pay for all of it");
}

#[test]
#[ignore]
fn free_riding_print() {
    let seeds: Vec<u64> = std::env::var("SEEDS").ok().map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or(vec![3]);
    let sizes: Vec<u32> = std::env::var("SIZES").ok().map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or(vec![100, 300, 1000, 3000]);
    for &seed in &seeds {
        for &people in &sizes {
            for community in [0.1f32, 0.5, 0.9] {
                let (paid, worth, payers, works) = subscribed_share(seed, people, community, 4);
                println!("seed {seed} {people:>5} people, mean care for neighbours {community:.1}: subscriptions raise {:>5.1}% of the upkeep of {works} works (worth {:.2}x their upkeep to those they reach), {payers} payers", paid * 100.0, worth);
            }
        }
    }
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
    // Per kind: (hazards seen, sum of unshielded share, sum of shielded share, sum of cost share, works that paid, deaths/yr/1000, strikes/yr)
    let mut by_kind: Vec<(String, u32, f32, f32, f32, u32, f32, f32)> = Vec::new();
    let (mut total_none, mut total_all, mut felt_none, mut felt_all, mut towns) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for seed in 1..=seeds {
        let codex = generate(seed, GenOptions::default());
        let none = harness::hazard_costs(&codex, seed, people, years, Shields::None);
        let all = harness::hazard_costs(&codex, seed, people, years, Shields::All);
        let wage = codex.base_wage;
        let y = years as f32;
        towns += 1.0;
        felt_none += none.felt / none.income.max(1.0);
        felt_all += all.felt / all.income.max(1.0);
        for (a, b) in none.hazards.iter().zip(all.hazards.iter()) {
            let (un, sh, cost) = (a.2.coins(wage) / y / none.product, b.2.coins(wage) / y / all.product, b.3 / all.product);
            total_none += un;
            total_all += sh + cost;
            let name = format!("{:?}", a.1);
            println!("seed {seed:>3} {name:<12} strikes/yr {:.2} unshielded {:>6.2}% shielded {:>6.2}% shields cost {:>6.2}% deaths/yr {:.1}", a.2.strikes as f32 / y, 100.0 * un, 100.0 * sh, 100.0 * cost, a.2.deaths as f32 / y);
            let i = match by_kind.iter().position(|k| k.0 == name) { Some(i) => i, None => { by_kind.push((name, 0, 0.0, 0.0, 0.0, 0, 0.0, 0.0)); by_kind.len() - 1 } };
            let k = &mut by_kind[i];
            k.1 += 1; k.2 += un; k.3 += sh; k.4 += cost; if un - sh > cost && cost > 0.0 { k.5 += 1; } k.6 += a.2.deaths as f32 / y * 1000.0 / people as f32; k.7 += a.2.strikes as f32 / y;
        }
    }
    println!("\nper kind over {seeds} worlds of {people} people, {years} years each (shares of a year's product):");
    for k in &by_kind {
        let n = k.1 as f32;
        println!("  {:<12} in {:>2} worlds: strikes/yr {:.2}, unshielded loss {:.2}%, shielded {:.2}% + shields' cost {:.2}%, works paid for themselves in {}/{}, deaths/yr per 1000 {:.2}", k.0, k.1, k.7 / n, 100.0 * k.2 / n, 100.0 * k.3 / n, 100.0 * k.4 / n, k.5, k.1, k.6 / n);
    }
    println!("  all hazards: unshielded {:.2}% a year; shielded, cost of shields included, {:.2}%; harm felt {:.2}% of income unshielded, {:.2}% shielded", 100.0 * total_none / towns, 100.0 * total_all / towns, 100.0 * felt_none / towns, 100.0 * felt_all / towns);
}
