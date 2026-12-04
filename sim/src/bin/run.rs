//! Headless runner, for calibration and profiling:
//!
//! `cargo run --release --bin run -- [seed] [days] [population] [print-every]`
//!
//! Builds a world from the seed with whatever `worldgen` there is, steps it, and prints a line of town
//! statistics every `print-every` days with the wall-clock cost of a simulated day - in milliseconds, and in
//! microseconds per person (the design's target is 30). Ends with a check that coin was only moved, and that the
//! world's books still agree (`testkit::check`).
use society::types::*;
use society::{engine, testkit, worldgen};
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(|s| s.as_str()) == Some("found") { return found(&args[1..]); }
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, days, population, every) = (arg(0, 1), arg(1, 28) as u32, arg(2, 2000) as u32, arg(3, 7).max(1) as u32);

    let settings = Settings { population, ..Settings::default() };
    let started = Instant::now();
    let mut w = worldgen::generate(seed, &settings);
    println!("{}: seed {seed}, {} people in {} households, {} firms, {} parcels, {} goods ({:.0} ms to found)", w.town_name, w.present().len(), w.households.len(), w.firms.len(), w.parcels.len(), w.codex.n_goods(), started.elapsed().as_secs_f64() * 1000.0);
    let coin = w.coin();

    println!("{:>5} {:>6} {:>7} {:>7} {:>7} {:>6} {:>6} {:>6} {:>9} {:>8} {:>9}", "day", "people", "wellb", "wage/h", "idle%", "rough", "firms", "techs", "treasury", "ms/day", "us/person");
    let mut span = Instant::now();
    for day in 1..=days {
        engine::run_days(&mut w, 1);
        if day % every == 0 || day == days {
            let n = if day % every == 0 { every } else { days % every };
            let ms = span.elapsed().as_secs_f64() * 1000.0 / n.max(1) as f64;
            let s = &w.stats;
            println!("{:>5} {:>6} {:>7.3} {:>7.2} {:>7.1} {:>6} {:>6} {:>6} {:>9.0} {:>8.2} {:>9.1}", day, s.population, s.mean_wellbeing, s.median_wage, s.unemployment * 100.0, s.housing.rough, s.firms, s.techs_known, s.treasury, ms, ms * 1000.0 / s.population.max(1) as f64);
            span = Instant::now();
        }
    }

    let drift = w.coin() - coin - w.flows.net();
    println!("coin: {:.1} at the founding, {:.1} now, {:+.1} through the gates, the traders and the mint; unaccounted {:+.3}", coin, w.coin(), w.flows.net(), drift);
    let problems = testkit::check(&w);
    if problems.is_empty() { println!("books: sound"); } else { println!("books: {} problems", problems.len()); for p in problems.iter().take(20) { println!("  {p}"); } }
    for e in w.chronicle.iter().rev().take(8).rev() { println!("  day {:>3}: {}", e.slot / SLOTS_PER_DAY + 1, e.text); }
}

/// `run found <seed> [population]`: found a town (codex and all) and print what it looks like - a coarse map, the
/// census, the time it took, and whether its books agree.
fn found(args: &[String]) {
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, population) = (arg(0, 1), arg(1, 2000) as u32);
    let settings = Settings { population, ..Settings::default() };
    let started = Instant::now();
    let codex = society::codex::gen::generate(seed, settings.gen);
    let made = started.elapsed().as_secs_f64() * 1000.0;
    let w = worldgen::found(codex, seed, &settings);
    let founded = started.elapsed().as_secs_f64() * 1000.0 - made;
    print!("{}", worldgen::ascii(&w));
    println!("{}", worldgen::summary(&w));
    println!("seed {seed}: codex {made:.0} ms, founding {founded:.0} ms");
    let problems = testkit::check(&w);
    if problems.is_empty() { println!("books: sound"); } else { println!("books: {} problems", problems.len()); for p in problems.iter().take(20) { println!("  {p}"); } }
}
