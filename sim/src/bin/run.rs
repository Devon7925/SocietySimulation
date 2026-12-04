//! Headless runner, for calibration and profiling:
//!
//! `cargo run --release --bin run -- [seed] [days] [population] [print-every]`
//!
//! Builds a world from the seed with whatever `worldgen` there is, steps it, and prints a line of town
//! statistics every `print-every` days with the wall-clock cost of a simulated day - in milliseconds, and in
//! microseconds per person (the design's target is 30). Ends with a check that coin was only moved, and that the
//! world's books still agree (`testkit::check`).
//!
//! `cargo run --release --bin run -- trace [seed] [days] [population] [person ...]`
//!
//! Founds a town on the seed's codex with `life`'s stand-ins playing the economy and housing (`life::standin`),
//! lets it live a day, then follows people through `days` days (`life::trace`): the hour, what they were doing,
//! where, with whom, and how their wants moved. Without persons named, three who differ are chosen: someone with
//! a household and a day's work, someone with two engagements or a night's work, and someone without a roof or
//! without work.
//!
//! `cargo run --release --bin run -- bench [seed] [population] [days]`
//!
//! (`trace-real` and `bench-real` do the same in a town founded by `worldgen`, every module real.)
//!
//! The same stand-in town, timed: the cost of a simulated day per person (life is nearly all of it while the
//! other modules are stubs), and how many times a day each person was woken.
use society::types::*;
use society::{engine, life, testkit, worldgen};
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("trace") => return trace(&args[1..], false),
        Some("bench") => return bench(&args[1..], false),
        Some("trace-real") => return trace(&args[1..], true),
        Some("bench-real") => return bench(&args[1..], true),
        Some("found") => return found(&args[1..]),
        _ => {}
    }
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, days, population, every) = (arg(0, 1), arg(1, 28) as u32, arg(2, 2000) as u32, arg(3, 7).max(1) as u32);

    let settings = Settings { population, ..Settings::default() };
    let started = Instant::now();
    let mut w = worldgen::generate(seed, &settings);
    println!("{}: seed {seed}, {} people in {} households, {} firms, {} parcels, {} goods ({:.0} ms to found)", w.town_name, w.present().len(), w.households.len(), w.firms.len(), w.parcels.len(), w.codex.n_goods(), started.elapsed().as_secs_f64() * 1000.0);
    run(&mut w, days, every);
}

fn run(w: &mut World, days: u32, every: u32) {
    let coin = w.coin();
    println!("{:>5} {:>6} {:>7} {:>7} {:>7} {:>6} {:>6} {:>6} {:>9} {:>8} {:>9}", "day", "people", "wellb", "wage/h", "idle%", "rough", "firms", "techs", "treasury", "ms/day", "us/person");
    let mut span = Instant::now();
    for day in 1..=days {
        engine::run_days(w, 1);
        if day % every == 0 || day == days {
            let n = if day % every == 0 { every } else { days % every };
            let ms = span.elapsed().as_secs_f64() * 1000.0 / n.max(1) as f64;
            let s = &w.stats;
            println!("{:>5} {:>6} {:>7.3} {:>7.2} {:>7.1} {:>6} {:>6} {:>6} {:>9.0} {:>8.2} {:>9.1}", day, s.population, s.mean_wellbeing, s.median_wage, s.unemployment * 100.0, s.housing.rough, s.firms, s.techs_known, s.treasury, ms, ms * 1000.0 / s.population.max(1) as f64);
            span = Instant::now();
        }
    }
    let drift = w.coin() - coin - w.flows.net();
    println!("coin: {:.1} at the start, {:.1} now, {:+.1} through the gates, the traders and the mint; unaccounted {:+.3}", coin, w.coin(), w.flows.net(), drift);
    let problems = testkit::check(w);
    if problems.is_empty() { println!("books: sound"); } else { println!("books: {} problems", problems.len()); for p in problems.iter().take(20) { println!("  {p}"); } }
    for e in w.chronicle.iter().rev().take(8).rev() { println!("  day {:>3}: {}", e.slot / SLOTS_PER_DAY + 1, e.text); }
}

/// Three people who differ: a parent with a day's work; someone with two engagements or night work; someone
/// without a roof or without work.
fn pick_three(w: &World) -> Vec<PersonId> {
    let day = w.day();
    let adult = |p: &Person| p.present && p.age_on(day) >= ADULT_AGE;
    let parent = w.persons.iter().find(|p| adult(p) && p.jobs.len() == 1 && !p.children.is_empty() && w.households[p.household.ix()].members.len() >= 3 && !p.jobs[0].owner).map(|p| p.id);
    let night = |p: &Person| p.jobs.iter().any(|e| { let (f, s) = e.terms.hours(); f as u32 + s as u32 > 88 || (f as u32) < 20 });
    let busy = w.persons.iter().find(|p| adult(p) && (p.jobs.len() >= 2 || night(p))).map(|p| p.id);
    let poor = w.persons.iter().find(|p| adult(p) && matches!(w.households[p.household.ix()].housing, Housing::Rough))
        .or_else(|| w.persons.iter().find(|p| adult(p) && matches!(w.households[p.household.ix()].housing, Housing::Guest { .. } | Housing::Nightly { .. })))
        .or_else(|| w.persons.iter().find(|p| adult(p) && p.jobs.is_empty())).map(|p| p.id);
    let child = w.persons.iter().find(|p| p.present && (6.0..12.0).contains(&p.age_on(day))).map(|p| p.id);
    [parent, busy, poor, child].into_iter().flatten().collect()
}

/// The town to follow: `life`'s stand-in town (its own market and lettings), or one founded by `worldgen` with
/// every module real (`trace-real`, `bench-real`).
fn town(seed: u64, population: u32, real: bool) -> World {
    if real { worldgen::generate(seed, &Settings { population, ..Settings::default() }) } else { life::standin::town(seed, population) }
}

fn trace(args: &[String], real: bool) {
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, days, population) = (arg(0, 1), arg(1, 2) as u32, arg(2, 600) as u32);
    let mut w = town(seed, population, real);
    println!("{}: seed {seed}, {} people in {} households, {} firms; the codex's custom: rise {:.1}, work {:.1}-{:.1}, sup {:.1}, {} meals, rest days {:?}",
        w.town_name, w.present().len(), w.households.len(), w.firms.len(), w.codex.culture.rise, w.codex.culture.work_from, w.codex.culture.work_to, w.codex.culture.sup, w.codex.culture.meals, w.codex.culture.rest_days.iter().map(|d| w.codex.culture.weekdays.get(*d as usize).cloned().unwrap_or_default()).collect::<Vec<_>>());
    engine::run_days(&mut w, 1);
    let named: Vec<PersonId> = args.iter().skip(3).filter_map(|s| s.parse().ok()).map(PersonId).collect();
    let who = if named.is_empty() { pick_three(&w) } else { named };
    // Each person is followed over the same days, from the same starting world.
    let start = w.clone();
    for p in who {
        let mut w = start.clone();
        println!("\n==== {} ====", p.0);
        print!("{}", life::trace(&mut w, p, days));
    }
}

/// Nanoseconds this thread has spent on a processor (Linux), if the system says.
fn cpu_ns() -> Option<u64> {
    std::fs::read_to_string("/proc/thread-self/schedstat").ok()?.split_whitespace().next()?.parse().ok()
}

fn bench(args: &[String], real: bool) {
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, population, days) = (arg(0, 1), arg(1, 2000) as u32, arg(2, 7) as u32);
    let started = Instant::now();
    let mut w = town(seed, population, real);
    println!("{}: seed {seed}, {} people, {} households, {} firms ({:.0} ms to found)", w.town_name, w.present().len(), w.households.len(), w.firms.len(), started.elapsed().as_secs_f64() * 1000.0);
    engine::run_days(&mut w, 1);
    let t = Instant::now();
    let cpu0 = cpu_ns();
    engine::run_days(&mut w, days);
    let secs = t.elapsed().as_secs_f64();
    let cpu = cpu_ns().zip(cpu0).map(|(b, a)| (b - a) as f64 / 1e9);
    let n = w.present().len().max(1) as f64;
    println!("{} days in {:.1} ms: {:.2} ms a day, {:.2} us per person-day", days, secs * 1000.0, secs * 1000.0 / days as f64, secs * 1e6 / days as f64 / n);
    // On a busy machine the wall clock overstates: the time this thread actually ran, where the system says.
    if let Some(c) = cpu { println!("on the processor: {:.1} ms, {:.2} us per person-day", c * 1000.0, c * 1e6 / days as f64 / n); }
    // How often each person is woken in a day (counted on a further day, outside the timing).
    let mut wakes = 0u64;
    for _ in 0..SLOTS_PER_DAY { let slot = w.slot; wakes += w.persons.iter().filter(|p| p.present && p.until <= slot).count() as u64; engine::step(&mut w); }
    println!("{:.1} wakings per person a day", wakes as f64 / n);
    run(&mut w, 0, 1);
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
