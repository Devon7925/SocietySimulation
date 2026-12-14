//! The economy's acceptance test (`society::health`): towns of 600 on seeds 1, 4 and 7 live ten years, and every
//! year after the first must keep nine in ten fed (by what they ate over the last week: `health::FedBook`), lose at most 1% to hunger, hold their population
//! within a quarter of the founding, and keep the food basket's price against break-even at most twice year
//! one's and not rising over the last three years. About ten seconds in release (the three towns on three
//! threads): `cargo test --release --test health -- --ignored --exact seeds_1_4_7_stay_healthy_for_ten_years`.
//! The held-out seeds 11, 12 and 13 (`held_out_seeds_11_12_13`) are for the end only. The reference town
//! (`the_reference_town_stays_healthy_over_six_lucks`) is the gate while the economy is proved on a viable town.
use society::health;

fn towns(seeds: &[u64]) {
    let (pop, days) = (600, 280);
    let results: Vec<(u64, Vec<health::Year>)> = std::thread::scope(|sc| {
        let hs: Vec<_> = seeds.iter().map(|&s| sc.spawn(move || (s, health::run(s, pop, days, |_| {})))).collect();
        hs.into_iter().map(|h| h.join().expect("a town")).collect()
    });
    let mut fails = Vec::new();
    for (seed, years) in &results {
        println!("seed {seed}\n{}", health::header());
        for y in years { println!("{}", health::line(y)); }
        for f in health::verdict(years, pop) { fails.push(format!("seed {seed}: {f}")); }
    }
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}

#[test]
#[ignore]
fn seeds_1_4_7_stay_healthy_for_ten_years() { towns(&[1, 4, 7]); }

#[test]
#[ignore]
fn held_out_seeds_11_12_13() { towns(&[11, 12, 13]); }

/// The reference town (`codex::reference`, founded on seed 2's land and people) over six lucks, three at a time:
/// the gate for the economy on a town that can work. Its founding must first pass `budget::viability`.
#[test]
#[ignore]
fn the_reference_town_stays_healthy_over_six_lucks() {
    let (pop, days) = (600, 280);
    let w = health::found(2, pop, true);
    let b = society::budget::reckon(&w);
    let not_viable: Vec<String> = society::budget::viability(&w, &b).into_iter().filter(|x| !x.1).map(|x| x.0).collect();
    assert!(not_viable.is_empty(), "the reference town is not viable: {not_viable:?}");
    let mut fails = Vec::new();
    for lucks in [[1u64, 2, 3], [4, 5, 6]] {
        let results: Vec<(u64, Vec<health::Year>)> = std::thread::scope(|sc| {
            let hs: Vec<_> = lucks.iter().map(|&k| sc.spawn(move || (k, health::run_town(health::found(2, pop, true), Some(k), days, |_| {})))).collect();
            hs.into_iter().map(|h| h.join().expect("a town")).collect()
        });
        for (k, years) in &results {
            println!("luck {k}\n{}", health::header());
            for y in years { println!("{}", health::line(y)); }
            for f in health::verdict(years, pop) { fails.push(format!("luck {k}: {f}")); }
        }
    }
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}

/// Survival must not need capital: towns of 600 on seeds 1, 4 and 7, each over lucks 1 and 2, with every private
/// firm shut at the founding (`health::strip`, "shut"), must still feed three in four on average over years two and
/// three - from what households grow, gather and make for themselves. About three minutes in release:
/// `cargo test --release --test health -- --ignored --exact a_town_with_no_firms_still_feeds_itself`.
#[test]
#[ignore]
fn a_town_with_no_firms_still_feeds_itself() {
    let (pop, days) = (600, 84);
    let runs: Vec<(u64, u64)> = [1u64, 4, 7].iter().flat_map(|&s| [1u64, 2].map(|k| (s, k))).collect();
    let mut fed = Vec::new();
    for chunk in runs.chunks(3) {
        let results: Vec<((u64, u64), Vec<health::Year>)> = std::thread::scope(|sc| {
            let hs: Vec<_> = chunk.iter().map(|&(s, k)| sc.spawn(move || {
                let mut w = health::found(s, pop, false);
                health::strip(&mut w, "shut");
                ((s, k), health::run_town(w, Some(k), days, |_| {}))
            })).collect();
            hs.into_iter().map(|h| h.join().expect("a town")).collect()
        });
        for ((s, k), years) in &results {
            println!("seed {s} luck {k} (no firms at the founding)\n{}", health::header());
            for y in years { println!("{}", health::line(y)); }
            fed.extend(years.iter().filter(|y| (2..=3).contains(&y.year)).map(|y| y.fed));
        }
    }
    let mean = fed.iter().sum::<f32>() / fed.len().max(1) as f32;
    println!("fed in years 2-3, mean over {} town-years: {mean:.3}", fed.len());
    assert!(mean >= 0.75, "with no firms at the founding, only {mean:.3} fed in years 2-3 (at least 0.75 wanted)");
}
