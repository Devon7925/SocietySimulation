//! The economy's acceptance test (`society::health`): towns of 600 on seeds 1, 4 and 7 live ten years, and every
//! year after the first must keep nine in ten fed by evening, lose at most 1% to hunger, hold their population
//! within a quarter of the founding, and keep the food basket's price against break-even at most twice year
//! one's and not rising over the last three years. About ten seconds in release (the three towns on three
//! threads): `cargo test --release --test health -- --ignored --exact seeds_1_4_7_stay_healthy_for_ten_years`.
//! The held-out seeds 11, 12 and 13 (`held_out_seeds_11_12_13`) are for the end only.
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
