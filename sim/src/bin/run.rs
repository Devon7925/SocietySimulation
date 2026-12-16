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
//! `cargo run --release --bin run -- calib [seed] [population] [days] [print-every] [--show a,b,...]`
//!
//! A worldgen town, every module real, measured for provisioning and calibration: the share fed at 13:00 and at
//! 22:00, food in the larders, prices against the codex's reference, wages against the founding's, wage spread,
//! unemployment, people holding two or more engagements, comfort and wellbeing, deaths; at the end, wages by how
//! many firms employ the craft (monopsony) and mark-ups by how many sell the good (market structure). `--show`
//! adds diagnostics: recipes, ways, ways-daily, fed, gigs, eat, mats, food, vacancy, good=<name> (with firms),
//! sites, pbe, goods; on `health`, capacity, money, roof, unfed, fed.
//!
//! `cargo run --release --bin run -- health [days] [population] [seed ...] [--lucks n] [--town reference] [--bare shut|broke] [--show capacity,roof,unfed,fed,...]`
//!
//! The economy's acceptance test (`society::health`): each seed (1, 4 and 7 by default; 280 days, 600 people)
//! founded and lived on its own thread, a line a year - fed by what was eaten over the last week (and, beside it,
//! by the level of sustenance), hunger deaths, population, the food basket's price against break-even - then the
//! verdict.
//!
//! `cargo run --release --bin run -- soak [seed] [days] [population] [council]`
//!
//! A worldgen town, every module real, lived day by day with the books checked every night (`testkit::check`)
//! and coin held to what came in and went out through the gates; stops at the first fault. Ends with the
//! chronicle's highlights: elections, bills and statutes, births and deaths, firms opened and shut. With
//! `council`, the Sovereign first decrees an elected council and mayor, a court, and a way to make law without
//! the Sovereign, and steps aside: the town then governs itself.
//!
//! `cargo run --release --bin run -- profile [seed] [population] [days] [council]`
//!
//! A worldgen town lives a day, then `days` more timed part by part (`engine::set_probe`): the time each part of
//! the step took in all, its worst single slot, and the worst slots of all with the hour they fell at.
//!
//! `cargo run --release --bin run -- digest [seed] [population] [days] [council]`
//!
//! A worldgen town lived so many days, then a hash of the whole world as saved, day by day: two builds that print
//! the same digests ran the same history (for checking that a change meant only for speed changed nothing).
//!
//! `cargo run --release --bin run -- fcast [seed] [population] [bills] [warm days] [horizons...]`
//!
//! A self-governing worldgen town lives `warm` days; then the drafts a few townspeople would bring are each
//! forecast as the settings stand (timed), and again with each other horizon given, and the answers set against
//! the first: how closely each person's forecast change agrees, and how often those who care which way a bill
//! goes would come down on the same side.
//!
//! The same stand-in town, timed: the cost of a simulated day per person (life is nearly all of it while the
//! other modules are stubs), and how many times a day each person was woken.
use society::types::*;
use society::{engine, life, testkit, worldgen};
use std::time::Instant;

/// The diagnostics asked for: `--show a,b` (repeatable) on `calib` and `health`; `good=<name>` names one good.
static SHOW: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
fn show(k: &str) -> bool { SHOW.get().is_some_and(|v| v.iter().any(|x| x == k)) }
fn show_val(k: &str) -> Option<String> { SHOW.get()?.iter().find_map(|x| x.strip_prefix(k)?.strip_prefix('=').map(String::from)) }

#[path = "../../tests/common/synth.rs"]
mod synth;

/// `--town reference` anywhere on the line: the reference codex's town (`codex::reference`) in place of the
/// generated one, for every subcommand that founds a town on a seed.
static REFERENCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
fn found_town(seed: u64, population: u32) -> World { society::health::found(seed, population, REFERENCE.get().copied().unwrap_or(false)) }

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let _ = REFERENCE.set(args.windows(2).any(|x| x[0] == "--town" && x[1] == "reference"));
    let _ = SHOW.set(args.windows(2).filter(|x| x[0] == "--show").flat_map(|x| x[1].split(',').map(String::from)).collect());
    match args.first().map(|s| s.as_str()) {
        Some("sleepwhy") => return sleepwhy(),
        Some("trace") => return trace(&args[1..], false),
        Some("bench") => return bench(&args[1..], false),
        Some("trace-real") => return trace(&args[1..], true),
        Some("bench-real") => return bench(&args[1..], true),
        Some("found") => return found(&args[1..]),
        Some("calib") => return calib(&args[1..]),
        Some("health") => return health(&args[1..]),
        Some("diag") => return diag(&args[1..]),
        Some("synth") => return synth_trace(&args[1..]),
        Some("soak") => return soak(&args[1..]),
        Some("profile") => return profile(&args[1..]),
        Some("digest") => return digest(&args[1..]),
        Some("fcast") => return fcast(&args[1..]),
        Some("clonecost") => return clonecost(&args[1..]),
        Some("npu") => return npu_report(&args[1..]),
        Some("forage") => return forage_report(&args[1..]),
        Some("why") => return why(&args[1..]),
        Some("pair") => return pair(&args[1..]),
        Some("platforms") => return platforms(&args[1..]),
        Some("budget") => return budget(&args[1..]),
        Some("trend") => return trend(&args[1..]),
        Some("forkday") => return forkday(&args[1..]),
        Some("draftacc") => return draftacc(&args[1..]),
        Some("platacc") => return platacc(&args[1..]),
        Some("agencies") => return agencies_probe(&args[1..]),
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
    if real { found_town(seed, population) } else { life::standin::town(seed, population) }
}

fn trace(args: &[String], real: bool) {
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, days, population) = (arg(0, 1), arg(1, 2) as u32, arg(2, 600) as u32);
    let mut w = town(seed, population, real);
    println!("{}: seed {seed}, {} people in {} households, {} firms; the codex's custom: rise {:.1}, work {:.1}-{:.1}, sup {:.1}, {} meals, rest days {:?}",
        w.town_name, w.present().len(), w.households.len(), w.firms.len(), w.codex.culture.rise, w.codex.culture.work_from, w.codex.culture.work_to, w.codex.culture.sup, w.codex.culture.meals, w.codex.culture.rest_days.iter().map(|d| w.codex.culture.weekdays.get(*d as usize).cloned().unwrap_or_default()).collect::<Vec<_>>());
    // (`TRACE_WARM=n` lets the town live n days before the people are followed; one by default.)
    let warm = std::env::var("TRACE_WARM").ok().and_then(|s| s.parse().ok()).unwrap_or(1u32);
    engine::run_days(&mut w, warm);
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

/// The Sovereign's last decree: a council and a mayor elected, a judge the mayor names, laws made by the council
/// with the mayor's assent, and no Sovereign.
fn self_government(w: &mut World) {
    use society::statute::*;
    let clause = |v: &str| -> Clause { serde_json::from_str(v).unwrap_or_else(|e| panic!("{v}: {e}")) };
    let mut s = Statute::draft("The Charter of Self-Government", vec![
        Clause::Right(RightDef { name: "assembly".into(), protects: Protection::Conduct { action: Action::Protest, who: "true".into(), when: "true".into() } }),
        clause(r#"{"type":"body","name":"Council","seats":7,"selection":{"by":"election","method":"plurality"},"term_days":28}"#),
        clause(r#"{"type":"office","name":"Mayor","powers":["appoint","command"],"selection":{"by":"election","method":"runoff"},"term_days":28,"holder":""}"#),
        clause(r#"{"type":"office","name":"Judge","powers":["judge"],"selection":{"by":"appointment","appointer":"Mayor","consent":["Council",0.5]},"holder":""}"#),
        Clause::Court(CourtDef { mode: CourtMode::Judge { office: "Judge".into() }, review: true, seats: 0 }),
        clause(r#"{"type":"procedure","proposers":[{"who":"body","name":"Council"}],"steps":[{"step":"body","name":"Council"}],"veto":{"office":"Mayor","overrides":[["Council",0.667]]}}"#),
        Clause::Abolish { name: "Sovereign".into() },
    ]);
    s.jurisdiction = w.polity.jur_name(w.polity.town).to_string();
    let errors = society::law::validate(w, &s);
    assert!(errors.is_empty(), "{errors:#?}");
    society::gov::introduce(w, s, society::polity::Actor::Player, society::polity::BillKind::Enact, None).expect("the Sovereign decrees");
}

/// A stress for the treasury (`soak ... dole`): the Sovereign's parting decree, a stipend for every adult of a
/// third of a day's living that the town's levy cannot pay for, which whoever governs next must deal with.
fn unfunded_dole(w: &mut World) {
    use society::statute::*;
    let amount = (w.stats.cost_of_living.max(0.5) / 3.0 * 100.0).round() / 100.0;
    let mut s = Statute::draft("The Founders' Dole", vec![Clause::Transfer(Transfer { label: "founders' dole".into(), amount: amount.to_string(), period: Period::Day, who: "is_adult".into(), shortfall: Shortfall::Prorate })]);
    s.jurisdiction = w.polity.jur_name(w.polity.town).to_string();
    let errors = society::law::validate(w, &s);
    assert!(errors.is_empty(), "{errors:#?}");
    society::gov::introduce(w, s, society::polity::Actor::Player, society::polity::BillKind::Enact, None).expect("the Sovereign decrees");
}

/// The Sovereign's decree that lets the treasury borrow (`soak ... loans`): notes up to half what it holds at the
/// founding when it cannot pay what falls due, at no more than 2% a day, repaid over ten weeks, before other
/// outlays, in arrears if it cannot.
fn loans_act(w: &mut World) {
    use society::statute::*;
    let limit = (w.polity.jur(w.polity.town).treasury * 0.5).round().max(100.0);
    let b: Clause = serde_json::from_str(&format!(r#"{{"type":"borrow","label":"treasury notes","limit":{limit},"rate":0.02,"term_weeks":10}}"#)).expect("a borrowing clause");
    let mut s = Statute::draft("The Loans Act", vec![b]);
    s.jurisdiction = w.polity.jur_name(w.polity.town).to_string();
    let errors = society::law::validate(w, &s);
    assert!(errors.is_empty(), "{errors:#?}");
    society::gov::introduce(w, s, society::polity::Actor::Player, society::polity::BillKind::Enact, None).expect("the Sovereign decrees");
}

/// `run soak [seed] [days] [population] [council] [dole] [loans]`: live a founded town day by day, checking its books
/// every night (`dole`: with a stipend the treasury cannot pay, `unfunded_dole`; `loans`: with a law to borrow by,
/// `loans_act`).
fn soak(args: &[String]) {
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, days, population) = (arg(0, 1), arg(1, 56) as u32, arg(2, 2000) as u32);
    let settings = Settings { population, ..Settings::default() };
    let mut w = worldgen::generate(seed, &settings);
    if args.iter().skip(3).any(|a| a == "dole") { unfunded_dole(&mut w); }
    if args.iter().skip(3).any(|a| a == "loans") { loans_act(&mut w); }
    if args.get(3).is_some_and(|a| a == "council") { self_government(&mut w); }
    let coin = w.coin();
    println!("{}: seed {seed}, {} people in {} households, {} firms; coin {coin:.1}", w.town_name, w.present().len(), w.households.len(), w.firms.len());
    let (from_empty, from_full) = society::gov::politics::expected_crowd(&w);
    println!("unrest expected from the founding: a crowd of {:.1}% of adults gathers of itself, {:.1}% once the square is full", from_empty * 100.0, from_full * 100.0);
    let mut unrest_base: Vec<Option<[f32; N_PARTS]>> = Vec::new();
    let mut trust_was: Vec<Option<f32>> = Vec::new();
    let mut fiscal_was: Vec<(f32, f32, f32)> = Vec::new();
    let (mut worst, mut slowest) = (0.0f64, 0.0f64);
    let started = Instant::now();
    for day in 1..=days {
        let t = Instant::now();
        let forks = w.forecast.forks_run;
        engine::run_days(&mut w, 1);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        slowest = slowest.max(ms);
        let drift = w.coin() - coin - w.flows.net();
        worst = worst.max(drift.abs());
        let problems = testkit::check(&w);
        let s = &w.stats;
        println!("day {day:>3}: {} people, wellbeing {:.3}, wage {:.2}, idle {:.1}%, rough {}, firms {}, treasury {:.0}; {ms:.0} ms ({} forks run); coin unaccounted {drift:+.6}; books {}", s.population, s.mean_wellbeing, s.median_wage, s.unemployment * 100.0, s.housing.rough, s.firms, s.treasury, w.forecast.forks_run - forks, if problems.is_empty() { "sound".to_string() } else { format!("{} problems", problems.len()) });
        if !problems.is_empty() {
            for p in problems.iter().take(20) { println!("  {p}"); }
            std::process::exit(1);
        }
        // Order and the law: trust, offences and punishments today, those out in protest, how far the rules that
        // forbid anything are flouted (mean over those statutes), and changes to the law so far.
        let forbids: Vec<f32> = w.statutes.iter().filter(|x| x.is_active() && x.clauses.iter().any(|c| matches!(c, society::statute::Clause::Conduct(k) if k.mode == society::statute::Mode::Forbid))).map(|x| x.stats.flout_rate).collect();
        let flout = forbids.iter().sum::<f32>() / forbids.len().max(1) as f32;
        let made = w.statutes.iter().filter(|x| x.enacted_day.is_some_and(|d| d > 0) && !x.passed_by.contains("founding")).count();
        let struck = w.statutes.iter().filter(|x| x.repealed_day.is_some()).count();
        println!("         civic: trust {:.3}, offences {}, punished {}, protesters {}, flout {:.3}; enacted {made}, repealed {struck}, risings {}", s.trust, s.offences, s.punished, s.protesters, flout, w.gov.unrest.risings);
        // The chain of enforcement today: offences, noticed, reported, stopped in the act, let pass, punished,
        // acquitted, cases waiting.
        let e = &w.enforce.yesterday;
        println!("         chain: offences {}, noticed {}, reported {}, stopped {}, ignored {}, bought off {}, acquitted {}, punished {}, adjourned {}, losses found {}, unsolved {}, pending {}, docket {}, enforcers {}, clerks {}", e.offences, e.noticed, e.reports, e.stopped, e.ignored, e.bribes, e.acquitted, e.punished, e.adjourned, e.discovered, e.unsolved, w.enforce.pending.len(), w.enforce.docket.len(), s.enforcers, society::enforce::clerks_of(&w, w.polity.town).len());
        unrest_line(&w, &mut unrest_base);
        trust_line(&w, &mut trust_was);
        fiscal_line(&w, &mut fiscal_was);
    }
    println!("{days} days in {:.1} s (slowest day {slowest:.0} ms); coin {coin:.1} -> {:.1}, {:+.1} through the gates; worst unaccounted {worst:.6}", started.elapsed().as_secs_f64(), w.coin(), w.flows.net());
    // Each statute anyone has broken: how often, how often reported, let pass, punished, and how far flouted.
    for x in w.statutes.iter().filter(|x| x.stats.offences > 0 || x.stats.flout_rate > 0.0) {
        let st = &x.stats;
        println!("statute {:?}{}: offences {}, refrained {}, reported {}, ignored {}, punished {}, flout {:.2}", x.title, if x.is_active() { "" } else { " (repealed)" }, st.offences, st.refrained, st.reported, st.ignored, st.punished, st.flout_rate);
    }
    let mut kinds: Vec<(String, usize)> = Vec::new();
    for c in &w.chronicle { match kinds.iter_mut().find(|(k, _)| *k == c.kind) { Some(x) => x.1 += 1, None => kinds.push((c.kind.clone(), 1)) } }
    println!("chronicle: {}", kinds.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", "));
    // Births and deaths by their count (and deaths by cause); everything else in full.
    let born = w.chronicle.iter().filter(|c| c.kind == "people" && c.text.contains("was born")).count();
    let mut causes: Vec<(String, usize)> = Vec::new();
    for c in w.chronicle.iter().filter(|c| c.kind == "people") {
        let Some(k) = c.text.find(" died of ") else { continue };
        let cause = c.text[k + 9..].trim_end_matches('.').to_string();
        match causes.iter_mut().find(|(x, _)| *x == cause) { Some(x) => x.1 += 1, None => causes.push((cause, 1)) }
    }
    causes.sort_by(|a, b| b.1.cmp(&a.1));
    println!("born {born}; died {} ({})", causes.iter().map(|x| x.1).sum::<usize>(), causes.iter().map(|(c, n)| format!("{c} {n}")).collect::<Vec<_>>().join(", "));
    for c in w.chronicle.iter().filter(|c| c.kind != "people") { println!("  day {:>3} [{}] {}", c.slot / SLOTS_PER_DAY + 1, c.kind, c.text); }
}

/// The day's protest by cause (read the next morning: those out are those the night's tally counted, `days_out`): who was out and what drew them (`gov::politics::weigh`, term by term), against what
/// holds them back; the crowd the town's numbers would settle at (`expected_crowd`); and how far those out have
/// fallen below the life they were used to, part by part of wellbeing (each part against its own month's average,
/// kept here by the same rule as `life::Mind::base`, so the parts sum to the whole).
fn unrest_line(w: &World, base: &mut Vec<Option<[f32; N_PARTS]>>) {
    use society::gov::politics::{grudges_weighed, weigh, expected_crowd};
    if base.len() < w.persons.len() { base.resize(w.persons.len(), None); }
    let adults = w.present_adults();
    let crowd = w.gov.unrest.share_yesterday;
    let (mut out, mut sums, mut rest) = (0u32, [0.0f32; 9], [0.0f32; 9]);
    let mut fell_by = [0.0f32; N_PARTS];
    let mut hungry_home = 0u32;
    let (barred, mut alone, mut rested, mut hungry_out, mut jobless_out, mut convicted_out) = (0u32, 0u32, 0u32, 0u32, 0u32, 0u32);
    let mut causes: Vec<(Option<StatuteId>, u32)> = Vec::new();
    for p in &adults {
        let per = w.person(*p);
        let held = grudges_weighed(w, *p);
        let k = weigh(w, *p, crowd, &held);
        // (The weighing of protest is inert until politics is rebuilt: only what is still measured is shown.)
        let _ = &k;
        let terms = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, per.trust, (per.mind.base - per.wellbeing.total), 0.0];
        if weigh(w, *p, 0.0, &held).goes() { alone += 1; }
        if per.civic.days_out > 0 {
            out += 1;
            for i in 0..9 { sums[i] += terms[i]; }
            let cause = per.civic.cause;
            match causes.iter_mut().find(|(c, _)| *c == cause) { Some(x) => x.1 += 1, None => causes.push((cause, 1)) }
            if let Some(b) = base[p.ix()] {
                let wt: f32 = (0..N_PARTS).map(|i| per.prefs.0[i].max(0.0)).sum::<f32>().max(1e-6);
                for i in 0..N_PARTS { fell_by[i] += per.prefs.0[i].max(0.0) * (b[i] - per.wellbeing.parts[i]) / wt; }
            }
            if life::want_now(w, *p, Want::Sustenance) < HUNGRY { hungry_out += 1; }
            if per.jobs.is_empty() { jobless_out += 1; }
            if per.convictions > 0 { convicted_out += 1; }
        } else {
            rested += 1;
            for i in 0..9 { rest[i] += terms[i]; }
            if life::want_now(w, *p, Want::Sustenance) < HUNGRY { hungry_home += 1; }
        }
    }
    // Each part's month average, by `life`'s rule (a newcomer's first night is their start).
    for per in w.persons.iter().filter(|x| x.present && x.mind.seen) {
        let b = base[per.id.ix()].get_or_insert(per.wellbeing.parts);
        let rate = (1.0 / per.mind.nights.max(1) as f32).max(1.0 / 28.0);
        for i in 0..N_PARTS { b[i] += (per.wellbeing.parts[i] - b[i]) * rate; }
    }
    let n = adults.len().max(1) as f32;
    let (o, r) = (out.max(1) as f32, rested.max(1) as f32);
    let (from_empty, from_full) = expected_crowd(w);
    causes.sort_by(|a, b| b.1.cmp(&a.1));
    let named: Vec<String> = causes.iter().take(4).map(|(c, k)| format!("{} {k}", c.and_then(|s| w.statute(s)).map(|s| format!("{:?}", s.title.chars().take(28).collect::<String>())).unwrap_or_else(|| "no statute".into()))).collect();
    println!("         unrest: out {out} ({:.1}% of adults), against {}; settles at {:.1}% from empty, {:.1}% from full; barred {:.1}%, would start alone {:.1}%", 100.0 * out as f32 / n, named.join(", "), 100.0 * from_empty, 100.0 * from_full, 100.0 * barred as f32 / n, 100.0 * alone as f32 / n);
    println!("           out vs home: distrust {:.2}/{:.2}, grudge {:.2}/{:.2} | nerve {:.2}/{:.2}, pay {:.2}/{:.2}, time {:.2}/{:.2}, said {:.2}/{:.2} | trust {:.2}/{:.2}, below usual {:.3}/{:.3}, heart {:.2}/{:.2}; of those out: hungry {hungry_out} (at home {:.0}%), no work {jobless_out}, ever convicted {convicted_out}",
        sums[0] / o, rest[0] / r, sums[2] / o, rest[2] / r, sums[3] / o, rest[3] / r, sums[4] / o, rest[4] / r, sums[1] / o, rest[1] / r, sums[5] / o, rest[5] / r, sums[6] / o, rest[6] / r, sums[7] / o, rest[7] / r, sums[8] / o, rest[8] / r, 100.0 * hungry_home as f32 / r);
    let parts: Vec<String> = (0..N_PARTS).map(|i| format!("{} {:+.3}", ALL_PREFS[i].name(), fell_by[i] / o)).collect();
    println!("           fallen by part (those out): {}", parts.join(", "));
    // Were those out asked to go further: what it would be worth to them and cost them (`gov::politics::rising_terms`).
    let crowd: Vec<PersonId> = adults.iter().copied().filter(|p| w.person(*p).civic.days_out > 0).collect();
    if !crowd.is_empty() {
        let (programme, terms) = society::gov::politics::rising_terms(w, &crowd);
        let m = |k: usize| terms.iter().map(|t| t[k]).sum::<f32>() / terms.len() as f32;
        let ready = terms.iter().filter(|t| t[0] + t[1] > t[2] + t[3] + t[4]).count();
        println!("           rising: {} statutes to strike; gain from striking {:.3}, from a way back {:.3} | danger {:.3}, upheaval {:.3}, hazard {:.3}; ready {ready} ({:.1}% of adults; {:.0}% needed, after {} days at {:.0}%)",
            programme.len(), m(0), m(1), m(2), m(3), m(4), 100.0 * ready as f32 / n, 100.0 * society::gov::politics::RISING_SHARE, society::gov::politics::UPRISING_DAYS, 100.0 * society::gov::politics::UPRISING_SHARE);
    }
}

/// Where the day's change in trust came from (adults here both nights): the drift toward how they fare (the target
/// `life` sets nightly from how they fare against their usual and how well they fare at all, approached an eighth a
/// night; read against tonight's numbers, so approximate), and the rest - punishment, payments promised and not
/// made, public pay owed, a part in a change of law that came about (`life::efficacy`), a rising.
fn trust_line(w: &World, was: &mut Vec<Option<f32>>) {
    if was.len() < w.persons.len() { was.resize(w.persons.len(), None); }
    let (mut n, mut change, mut drift, mut faring, mut level) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let mut fell = 0u32;
    let (mut owed_n, mut owed_rest) = (0.0f32, 0.0f32);
    for p in w.present_adults() {
        let per = w.person(p);
        if let Some(t0) = was[p.ix()] {
            let f = per.wellbeing.total - per.mind.base;
            let target = (0.5 + 2.5 * f + 0.3 * per.wellbeing.total).clamp(0.0, 1.0);
            n += 1.0;
            change += per.trust - t0;
            drift += 0.08 * (target - t0);
            faring += 0.08 * 2.5 * f;
            level += 0.08 * (0.5 + 0.3 * per.wellbeing.total - t0);
            if per.trust < t0 - 0.001 { fell += 1; }
            // Those used to a stipend (whom a payment not made costs trust).
            if per.mind.transfer_base > 0.2 { owed_n += 1.0; owed_rest += per.trust - t0 - 0.08 * (target - t0); }
        }
    }
    for per in w.persons.iter() { if per.present { was[per.id.ix()] = Some(per.trust); } }
    if n == 0.0 { return; }
    println!("           trust: change {:+.4} a night, toward how they fare {:+.4} (fall below their usual {:+.4}, the level they fare at and where trust stands {:+.4}), the rest (punishment, promises not kept, pay owed, causes won) {:+.4}, of it among the {:.0}% used to a stipend {:+.4}; {:.0}% saw it fall",
        change / n, drift / n, faring / n, level / n, (change - drift) / n, 100.0 * owed_n / n, owed_rest / n, 100.0 * fell as f32 / n);

}

/// The public purse today: the town's treasury, what came in and went out, what the law owed and the treasury could
/// not pay; stipends paid against owed, arrears outstanding, and the trust broken promises have cost and not been
/// made good (mean over adults); and each statute in force that levies or pays, with what it raised
/// or paid against what it owed today, to how many, and the share it has lately left unpaid.
fn fiscal_line(w: &World, was: &mut Vec<(f32, f32, f32)>) {
    use society::statute::{Clause, Shortfall};
    if was.len() < w.statutes.len() { was.resize(w.statutes.len(), (0.0, 0.0, 0.0)); }
    let s = &w.stats;
    let mut parts = Vec::new();
    let (mut paid, mut owed) = (0.0f32, 0.0f32);
    for (i, x) in w.statutes.iter().enumerate() {
        let pays = x.clauses.iter().any(|c| matches!(c, Clause::Transfer(_)));
        let levies = x.clauses.iter().any(|c| matches!(c, Clause::Levy(_) | Clause::Borrow(_)));
        let (r0, p0, o0) = was[i];
        was[i] = (x.stats.revenue, x.stats.paid_out, x.stats.owed);
        if pays { paid += x.stats.paid_out - p0; owed += x.stats.owed - o0; }
        if !(pays || levies) || !x.is_active() { continue; }
        let mut t = x.title.clone();
        if t.len() > 48 { let mut k = 48; while !t.is_char_boundary(k) { k -= 1; } t.truncate(k); }
        // Those its stipends are for, today.
        let to: usize = x.clauses.iter().filter_map(|c| match c { Clause::Transfer(t) => Some(w.persons.iter().filter(|q| q.present && society::scope::person_bool(w, &t.who, q.id, false)).count()), _ => None }).sum();
        let arrears = x.clauses.iter().any(|c| matches!(c, Clause::Transfer(t) if t.shortfall == Shortfall::Arrears));
        let pay = if pays { format!(" paid {:.0} of {:.0} to {to}, unpaid {:.2}{}", x.stats.paid_out - p0, x.stats.owed - o0, x.stats.unpaid, if arrears { " (arrears)" } else { "" }) } else { String::new() };
        parts.push(format!("{t:?} +{:.0}{pay}", x.stats.revenue - r0));
    }
    let adults = w.present_adults();
    let n = adults.len().max(1) as f32;
    let arrears: f32 = w.persons.iter().map(|p| p.fiscal.arrears.iter().map(|a| a.1).sum::<f32>()).sum();
    let let_down = adults.iter().map(|p| w.person(*p).fiscal.let_down).sum::<f32>() / n;
    // Public debt, everywhere: owed, borrowed and paid to lenders today, notes, record with lenders (worst).
    let (mut debt, mut borrowed, mut serviced, mut notes, mut reneged) = (0.0f32, 0.0f32, 0.0f32, 0usize, 0.0f32);
    for j in &w.polity.jurisdictions {
        debt += society::law::public_debt(w, j.id);
        borrowed += j.credit.borrowed_today;
        serviced += j.credit.serviced_today;
        notes += j.debts.len();
        reneged = reneged.max(j.credit.reneged);
    }
    let debt_part = if debt > 0.0 || borrowed > 0.0 || serviced > 0.0 { format!("; debt {debt:.0} in {notes} notes, borrowed {borrowed:.0}, paid lenders {serviced:.0}, reneged {reneged:.2}") } else { String::new() };
    println!("         purse: treasury {:.0}, in {:.0}, out {:.0}, owed and unpaid {:.0}, room {:.0}; stipends paid {paid:.0} of {owed:.0}, arrears {arrears:.0}, trust let down {let_down:.3}{debt_part}; {}", s.treasury, s.revenue, s.spending, s.shortfall, society::law::headroom(w, w.polity.town), parts.join(", "));
}

/// Hungry: sustenance below this.
const HUNGRY: f32 = 30.0;

/// What the founding pays an hour of a craft (as `worldgen` reckons it): the reference wages are measured against.
fn craft_wage(w: &World, s: SkillId) -> f32 {
    let learn = w.codex.skills.get(s.ix()).map(|d| d.learn_days).unwrap_or(0.0);
    w.codex.base_wage.max(0.01) * (1.0 + 0.5 * (learn / 150.0).min(1.6))
}

/// Goods some practice that answers hunger uses up (the larder's food).
fn food_goods(w: &World) -> Vec<bool> {
    let mut v = vec![false; w.codex.goods.len()];
    for p in &w.codex.practices {
        if !p.yields.iter().any(|(x, y)| *x == Want::Sustenance && *y > 0.0) { continue; }
        for (g, _) in &p.inputs { if w.codex.good(*g).class != society::codex::GoodClass::Service { v[g.ix()] = true; } }
    }
    v
}

fn fed_share(w: &World) -> (f32, f32) {
    let (mut n, mut fed, mut sum) = (0.0f32, 0.0f32, 0.0f32);
    for p in w.persons.iter().filter(|p| p.present) {
        let s = life::want_now(w, p.id, Want::Sustenance);
        n += 1.0;
        sum += s;
        if s >= HUNGRY { fed += 1.0; }
    }
    (fed / n.max(1.0), sum / n.max(1.0))
}

/// `--show money` on `health`: coin a day by year into (+) and out of (-) households by channel, then the treasury's
/// and the town's own doors (minted, and gone out through `World::sink`), from `World::ledger`. A channel is what
/// was paid (`pay:` income, `buy:` a household's purchases) or the source file that moved the coin.
fn money_table(years: &[society::health::Year]) {
    let who = |c: u8| ["household <4d", "firm", "agency", "treasury", "outside", "nobody", "household 4d+"][c.min(6) as usize];
    let chan = |k: &str| if k.starts_with("pay:") || k.starts_with("buy:") { k.to_string() } else {
        let f = k.split(':').next().unwrap_or(k);
        let f = f.trim_end_matches(".rs");
        if f == "life/errands" { if k.ends_with(":721") || k.ends_with(":722") { "kin gifts".into() } else { format!("{k}") } } else { f.to_string() }
    };
    for (title, side) in [("households under four days of living", 0u8), ("households with four days or more", 6u8), ("treasury", 3u8), ("outside the town", 4u8)] {
        let mut rows: std::collections::BTreeMap<String, Vec<f64>> = std::collections::BTreeMap::new();
        for (i, y) in years.iter().enumerate() {
            for ((k, a, b), v) in &y.money {
                if a == b && *a == side { continue; }
                let (sign, other) = if *b == side { (1.0, *a) } else if *a == side { (-1.0, *b) } else { continue };
                let label = format!("{} {} {}", chan(k), if sign > 0.0 { "from" } else { "to" }, who(other));
                let r = rows.entry(label).or_insert_with(|| vec![0.0; years.len()]);
                r[i] += sign * v / DAYS_PER_YEAR as f64;
            }
        }
        println!("money a day by year, {title} (+ in, - out)");
        let mut keys: Vec<(&String, &Vec<f64>)> = rows.iter().collect();
        keys.sort_by(|a, b| b.1.iter().map(|x| x.abs()).sum::<f64>().total_cmp(&a.1.iter().map(|x| x.abs()).sum::<f64>()));
        for (k, v) in keys.iter().take(24) { println!("  {:44} {}", k, v.iter().map(|x| format!("{x:>7.0}")).collect::<Vec<_>>().join(" ")); }
        let net: Vec<f64> = (0..years.len()).map(|i| rows.values().map(|r| r[i]).sum()).collect();
        println!("  {:44} {}", "net", net.iter().map(|x| format!("{x:>7.0}")).collect::<Vec<_>>().join(" "));
    }
}

/// `--show fed`: the share fed at 22:00 split by what may explain it - whether the household holds the kit of a way
/// of cooking, whether anyone in it works, whether today is a rest day - with each group's size and larder days.
fn fed_split(w: &World) {
    let kits: Vec<GoodId> = w.codex.practices.iter().filter(|p| p.yields.iter().any(|(x, y)| *x == Want::Sustenance && *y > 10.0)).flat_map(|p| p.kit.iter().copied()).collect();
    let mut g = [(0.0f32, 0.0f32, 0.0f32); 4]; // (people, fed, larder days) by kit x work
    for p in w.persons.iter().filter(|p| p.present) {
        let h = &w.households[p.household.ix()];
        let kit = kits.iter().any(|k| h.has(*k) >= 0.3) as usize;
        let work = h.members.iter().any(|m| !w.persons[m.ix()].jobs.is_empty()) as usize;
        let i = kit * 2 + work;
        g[i].0 += 1.0;
        if life::want_now(w, p.id, Want::Sustenance) >= HUNGRY { g[i].1 += 1.0; }
        g[i].2 += life::larder_days(w, h.id);
    }
    // And by the household's coin, in days of its living: under one, one to four, four and more.
    let mut m = [(0.0f32, 0.0f32, 0.0f32); 3];
    let col = w.stats.cost_of_living.max(0.01);
    for p in w.persons.iter().filter(|p| p.present) {
        let h = &w.households[p.household.ix()];
        let d = h.money / (col * h.members.len().max(1) as f32);
        let i = if d < 1.0 { 0 } else if d < 4.0 { 1 } else { 2 };
        m[i].0 += 1.0;
        if life::want_now(w, p.id, Want::Sustenance) >= HUNGRY { m[i].1 += 1.0; }
        m[i].2 += life::larder_days(w, h.id);
    }
    let f = |x: (f32, f32, f32)| format!("{:.2} of {:.0} (larder {:.1}d)", x.1 / x.0.max(1.0), x.0, x.2 / x.0.max(1.0));
    println!("  fed22 day {} {}: kit+work {} | kit idle {} | no kit+work {} | no kit idle {}", w.day(), if w.is_rest_day() { "REST" } else { "work" }, f(g[3]), f(g[2]), f(g[1]), f(g[0]));
    println!("  fed22 by coin: under a day's living {} | one to four days {} | four and more {}", f(m[0]), f(m[1]), f(m[2]));
}

/// What sold in town yesterday at what it fetched, against what it would cost to make at the founding's reference
/// wage and input prices (value-weighted at break-even).
fn price_over_breakeven(w: &World, be: &[f32]) -> f32 {
    let (mut pv, mut bv) = (0.0f32, 0.0f32);
    for g in 0..w.codex.goods.len() {
        let q = w.stats.sold.get(g).copied().unwrap_or(0.0);
        let b = be.get(g).copied().unwrap_or(0.0);
        if q <= 0.0 || b <= 0.0 || w.codex.goods[g].class == society::codex::GoodClass::Service { continue; }
        pv += q * w.stats.price[g];
        bv += q * b;
    }
    if bv > 0.0 { pv / bv } else { 0.0 }
}

/// The goods behind `price_over_breakeven`: the dearest against break-even among those that make up most of the
/// value sold, with their share of it (at break-even).
fn breakeven_goods(w: &World, be: &[f32]) -> String {
    let mut v: Vec<(f32, f32, usize)> = Vec::new();
    let mut tot = 0.0f32;
    for g in 0..w.codex.goods.len() {
        let q = w.stats.sold.get(g).copied().unwrap_or(0.0);
        let b = be.get(g).copied().unwrap_or(0.0);
        if q <= 0.0 || b <= 0.0 || w.codex.goods[g].class == society::codex::GoodClass::Service { continue; }
        v.push((q * b, w.stats.price[g] / b, g));
        tot += q * b;
    }
    v.sort_by(|a, b| b.0.total_cmp(&a.0));
    v.iter().take(8).map(|(x, r, g)| format!("{} {:.2} ({:.0}%)", w.codex.goods[*g].name, r, 100.0 * x / tot.max(1e-6))).collect::<Vec<_>>().join(", ")
}

/// Experiments on the founded town, to tell the causes of a shortfall apart (each taken away by an environment
/// variable): CF_NOREST no days of rest; CF_KIT every household holds the kit of every way of eating; CF_NOPERISH
/// no food perishes; CF_MEALS=n the custom's meals a day.
fn counterfactuals(w: &mut World, food: &[bool]) {
    if std::env::var("CF_NOREST").is_ok() { w.codex.culture.rest_days.clear(); }
    // CF_NOPERISH=1 all food; =hi only what spoils over a tenth a night; =lo only what spoils less.
    if let Ok(v) = std::env::var("CF_NOPERISH") { for (g, f) in food.iter().enumerate() { let x = w.codex.goods[g].perish; if *f && (v == "1" || (v == "hi" && x > 0.1) || (v == "lo" && x <= 0.1)) { w.codex.goods[g].perish = 0.0; } } }
    if let Some(m) = std::env::var("CF_MEALS").ok().and_then(|s| s.parse().ok()) { w.codex.culture.meals = m; }
    if let Some(x) = std::env::var("CF_POT").ok().and_then(|s| s.parse::<f32>().ok()) {
        // Home boiling and raw eating at the kitchens' rate: each raw good's meals a unit through the recipes that
        // make food of it.
        let c = &w.codex;
        let meal = 100.0 / c.culture.meals as f32;
        let mut per: Vec<(f32, f32)> = vec![(0.0, 0.0); c.goods.len()];
        for r in &c.recipes {
            let Some(&(out, q)) = r.outputs.first() else { continue };
            let pts = c.practices.iter().filter(|p| p.inputs.len() <= 2 && p.inputs.first().is_some_and(|x| x.0 == out)).map(|p| p.yields.iter().filter(|(k, _)| *k == Want::Sustenance).map(|(_, y)| *y).sum::<f32>() / p.inputs[0].1).fold(0.0f32, f32::max);
            if pts <= 0.0 { continue; }
            let Some(&(g, qi)) = r.inputs.first() else { continue };
            let tot: f32 = r.inputs.iter().filter(|(x, _)| food[x.ix()] || c.good(*x).class == society::codex::GoodClass::Raw).map(|(_, q)| q).sum::<f32>().max(qi);
            per[g.ix()].0 += q * pts / meal / tot; per[g.ix()].1 += 1.0;
        }
        let n = w.codex.practices.len();
        for i in 0..n {
            let p = &w.codex.practices[i];
            let Some(&(g, _)) = p.inputs.first() else { continue };
            let (m, k) = per[g.ix()];
            if k <= 0.0 || w.codex.goods[g.ix()].class != society::codex::GoodClass::Raw { continue; }
            let mpu = m / k;
            let y: f32 = p.yields.iter().filter(|(k, _)| *k == Want::Sustenance).map(|(_, y)| *y).sum::<f32>();
            if y <= 0.0 { continue; }
            let raw = p.kit.is_empty();
            let q = if raw { x * 0.5 / mpu } else { x / mpu };
            eprintln!("CF_POT {}: {} a unit -> {:.2} ({:.2} meals a unit at the kitchens)", p.name, p.inputs[0].1, q, mpu);
            w.codex.practices[i].inputs[0].1 = q;
        }
    }
    if std::env::var("CF_KIT").is_ok() {
        let kits: Vec<GoodId> = w.codex.practices.iter().filter(|p| p.yields.iter().any(|(x, y)| *x == Want::Sustenance && *y > 0.0)).flat_map(|p| p.kit.iter().copied()).collect();
        let hs: Vec<HouseholdId> = w.households.iter().filter(|h| !h.members.is_empty()).map(|h| h.id).collect();
        for h in hs { for k in &kits { if w.households[h.ix()].has(*k) < 1.0 { society::economy::give_stock(w, h, *k, 1.0); } } }
    }
}

fn calib(args: &[String]) {
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, population, days, every) = (arg(0, 4), arg(1, 600) as u32, arg(2, 56) as u32, arg(3, 7).max(1) as u32);
    let mut w = found_town(seed, population);
    let food = food_goods(&w);
    counterfactuals(&mut w, &food);
    // What each good costs to make at the founding's reference wage and input prices (the budget's break-even on
    // the mean day), for prices to be read against.
    let budget = society::budget::reckon(&w);
    let breakeven: Vec<f32> = w.codex.goods.iter().map(|g| budget.prices.iter().find(|b| b.name == g.name).map(|b| b.mean).unwrap_or(g.base_price)).collect();
    let houses0 = w.buildings.iter().filter(|b| b.standing).count();
    // `--show recipes`: the town's food chain as the codex has it - each known recipe making a food good, its inputs,
    // labour, seasons and the firms working it.
    if show("recipes") {
        let food = food_goods(&w);
        let c = &w.codex;
        for r in c.recipes.iter().filter(|r| c.recipe_known(r.id) && r.outputs.iter().any(|(g, _)| food[g.ix()] || c.recipes.iter().any(|x| x.outputs.first().is_some_and(|(o, _)| food[o.ix()]) && x.inputs.iter().any(|(i, _)| i == g)))) {
            let firms: Vec<String> = w.firms.iter().filter(|f| f.open && f.lines.iter().any(|l| l.recipe == r.id)).map(|f| format!("{}st/{}h", f.lines.iter().filter(|l| l.recipe == r.id).map(|l| l.stations).sum::<u16>(), f.staff.len())).collect();
            println!("  recipe {}: {:?} <- {:?} tools {:?} labour {:?} season {:?} site {:?} firms {:?}", r.name, r.outputs.iter().map(|(g, q)| format!("{}x{:.1}", c.good(*g).name, q)).collect::<Vec<_>>(), r.inputs.iter().map(|(g, q)| format!("{}x{:.2}", c.good(*g).name, q)).collect::<Vec<_>>(), r.tools.iter().map(|(g, q)| format!("{}x{:.2}", c.good(*g).name, q)).collect::<Vec<_>>(), r.labour.iter().map(|(s, h)| format!("{}:{:.1}h", s.0, h)).collect::<Vec<_>>(), r.season, r.site.map(|(x, q)| (c.resources[x.ix()].name.clone(), q)), firms);
        }
        println!("  seasons {:?}", c.seasons.iter().map(|s| (s.name.clone(), s.days)).collect::<Vec<_>>());
        // The ways of eating: each practice giving sustenance, its goods, its kit, where and when, and how many
        // households hold its kit at the founding.
        for p in c.practices.iter().filter(|p| p.yields.iter().any(|(x, y)| *x == Want::Sustenance && *y > 0.0)) {
            let kitted = w.households.iter().filter(|h| !h.members.is_empty() && p.kit.iter().all(|k| h.has(*k) >= 0.3)).count();
            println!("  practice {}: yields {:?} <- {:?} kit {:?} (held by {kitted} of {} households) venue {:?} slots {} hours {:.0}-{:.0} rest-only {} seasons {:?}", p.name, p.yields, p.inputs.iter().map(|(g, q)| format!("{}x{:.2}", c.good(*g).name, q)).collect::<Vec<_>>(), p.kit.iter().map(|g| c.good(*g).name.clone()).collect::<Vec<_>>(), w.households.iter().filter(|h| !h.members.is_empty()).count(), p.venue, p.slots, p.from_hour, p.to_hour, p.rest_day_only, p.seasons);
        }
    }
    let mut be_mid = 0.0f32;
    println!("{}: seed {seed}, {} people, {} households, {} firms", w.town_name, w.present().len(), w.households.len(), w.firms.len());
    println!("{:>4} {:>5} {:>6} {:>6} {:>5} {:>6} {:>5} {:>5} {:>6} {:>6} {:>6} {:>5} {:>5} {:>4} {:>6} {:>6} {:>6} {:>5} {:>6}",
        "day", "pop", "fed13", "fed22", "sus", "larder", "ldays", "bare", "price", "pmed", "wage", "wcv", "unemp", "2+", "comf", "wellb", "health", "dead", "us/pd");
    let (mut fed13, mut fed22, mut sus) = (0.0f32, 0.0f32, 0.0f32);
    let (mut acc13, mut acc22, mut accs, mut nacc) = (0.0f32, 0.0f32, 0.0f32, 0u32);
    let mut deaths = 0u32;
    let mut spoil = [0.0f32; 6];
    let mut eat_acc = 0.0f32;
    let mut eat_season: Vec<(f32, f32)> = Vec::new();
    let (mut by_season, mut by_rest): (Vec<(f32, f32)>, [(f32, f32); 2]) = (Vec::new(), [(0.0, 0.0); 2]);
    let mut cpu = 0.0f64;
    let mut pdays = 0.0f64;
    // `--show ways`: sustenance eaten by way of eating, on work days and on rest days (after the first week).
    let ways = show("ways") || show("ways-daily");
    let mut ways_acc: [Vec<f32>; 2] = [vec![0.0; w.codex.practices.len()], vec![0.0; w.codex.practices.len()]];
    let mut ways_n = [0.0f32; 2];
    let mut lean_acc: Vec<(String, usize, [f32; 11])> = Vec::new();
    let (mut round_days, mut round_adults, mut round_eaten, mut round_people) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let (mut round_used, mut round_held): (Vec<f32>, Vec<f32>) = (Vec::new(), Vec::new());
    if show("round") {
        let ng = w.codex.goods.len();
        round_used = (0..ng).map(|g| w.households.iter().map(|h| h.used.get(g).copied().unwrap_or(0.0)).sum()).collect();
        round_held = (0..ng).map(|g| w.households.iter().map(|h| h.has(GoodId(g as u16))).sum()).collect();
        w.life.gathered_by = vec![0.0; ng];
        if w.life.eaten_by.is_empty() { w.life.eaten_by = vec![0.0; w.codex.practices.len()]; }
    }
    // `--show births`: women of childbearing age a day, and of them: with a partner present, in energy balance, not
    // too wasted, carrying or nursing by the breast, ovulating, and lain with their partner that day; births.
    let mut births_acc = [0.0f64; 8];
    for day in 1..=days {
        if ways { w.life.eaten_by = vec![0.0; w.codex.practices.len()]; }
        let n0 = w.present().len() as f64;
        w.life.eaten = 0.0;
        let t = Instant::now();
        for _ in 0..SLOTS_PER_DAY {
            let sod = w.slot % SLOTS_PER_DAY;
            let t0 = Instant::now();
            if sod == 52 { let (f, s) = fed_share(&w); fed13 = f; sus = s; }
            if sod == 88 { fed22 = fed_share(&w).0; if show("fed") { fed_split(&w); } }
            if sod == 92 && show("births") {
                use society::demography::{body, MOTHER_MAX_AGE, MOTHER_MIN_AGE};
                for p in w.persons.iter().filter(|p| p.present && p.sex == Sex::Female) {
                    let age = p.age_on(w.day());
                    if !(MOTHER_MIN_AGE..MOTHER_MAX_AGE).contains(&age) { continue; }
                    let partner = p.spouse.is_some_and(|s| w.persons.get(s.ix()).is_some_and(|x| x.present));
                    let youngest = p.children.iter().filter_map(|c| w.persons.get(c.ix())).filter(|x| x.alive).map(|x| x.age_on(w.day())).fold(f32::MAX, f32::min);
                    let bound = youngest - body::GESTATION_YEARS < body::EXCLUSIVE_YEARS;
                    for (k, x) in [true, partner, p.body.balance >= 0.0, p.body.wasted < body::WASTED_LIMIT, bound, body::ovulating(&w, p.id), p.felt.lain > 0.0].into_iter().enumerate() { if x { births_acc[k] += 1.0; } }
                }
            }
            // `--show gigs`: at noon, the day's gigs posted by firms whose line makes food, and how many are taken.
            if sod == 48 && show("gigs") {
                let (mut posted, mut taken) = (0, 0);
                for g in w.gigs.iter().filter(|g| g.day == w.day()) {
                    let Owner::Firm(f) = g.poster else { continue };
                    if !w.firms[f.ix()].lines.iter().any(|l| w.codex.recipe(l.recipe).outputs.first().is_some_and(|(o, _)| food[o.ix()])) { continue; }
                    posted += 1; if g.taker.is_some() { taken += 1; }
                }
                println!("  gigs day {} {}: food firms posted {posted}, taken {taken}", w.day(), if w.is_rest_day() { "REST" } else { "work" });
                // Counters of fresh food: how many, how many served at noon, stock on them, price.
                let mut line = String::new();
                for f in w.firms.iter().filter(|f| f.open) {
                    let Some(l) = f.lines.iter().find(|l| society::economy::book::fresh_daily(&w, w.codex.recipe(l.recipe))) else { continue };
                    let g = w.codex.recipe(l.recipe).outputs[0].0;
                    if !food[g.ix()] { continue; }
                    let site = society::economy::market::counter(&w, f, g).unwrap_or(l.site);
                    let at = society::economy::any_staff_present(&w, f.id, site);
                    let hands = w.people_at(w.buildings[site.ix()].place).len();
                    line += &format!(" [{} serving {} here {} stock {:.0} p {:.2} sold {:.0}]", w.codex.good(g).name, at as u8, hands, f.has(g), f.price_of(g).unwrap_or(0.0), f.today.sold);
                }
                println!("   fresh counters:{line}");
                // What the households are out to buy just now, and whether whoever they would buy it of works today.
                let mut tally: Vec<(String, u32, u32)> = Vec::new();
                for h in w.life.hh.iter() {
                    let Some((g, _, _)) = h.need else { continue };
                    let open = h.need_offer.is_some_and(|(f, _, _)| w.firms[f.ix()].staff.iter().any(|p| w.persons[p.ix()].jobs.iter().any(|e| e.firm == f && e.terms.works_on(w.day()))));
                    let n = w.codex.good(g).name.clone();
                    match tally.iter_mut().find(|t| t.0 == n) { Some(t) => { t.1 += 1; t.2 += open as u32; } None => tally.push((n, 1, open as u32)) }
                }
                tally.sort_by(|a, b| b.1.cmp(&a.1));
                println!("   wanted (households, of whom their seller works today): {:?}", tally.iter().take(8).collect::<Vec<_>>());
            }
            cpu -= t0.elapsed().as_secs_f64();
            engine::step(&mut w);
        }
        cpu += t.elapsed().as_secs_f64();
        pdays += n0;
        deaths += w.history.last().map(|h| h.deaths).unwrap_or(0);
        if day > 7 { acc13 += fed13; acc22 += fed22; accs += sus; nacc += 1; }
        let eaten = w.life.eaten / (n0 as f32 * w.codex.want_fall[Want::Sustenance as usize]).max(1.0);
        if day > 7 { eat_acc += eaten; }
        { let si = w.codex.season_on((day - 1) % DAYS_PER_YEAR).ix(); if eat_season.len() <= si { eat_season.resize(si + 1, (0.0, 0.0)); } eat_season[si].0 += eaten; eat_season[si].1 += 1.0; }
        if ways && show("ways-daily") {
            let mut v: Vec<(f32, usize)> = w.life.eaten_by.iter().enumerate().filter(|(_, x)| **x > 0.0).map(|(i, x)| (x / n0 as f32, i)).collect();
            v.sort_by(|a, b| b.0.total_cmp(&a.0));
            println!("  ways day {day}: {}", v.iter().take(7).map(|(x, i)| format!("{} {:.1}", w.codex.practices[*i].name, x)).collect::<Vec<_>>().join(", "));
        }
        if ways && day > 7 {
            let rest = w.codex.culture.rest_days.contains(&(((day - 1) % DAYS_PER_WEEK) as u8)) as usize;
            for (i, x) in w.life.eaten_by.iter().enumerate() { ways_acc[rest][i] += x / n0 as f32; }
            ways_n[rest] += 1.0;
        }
        if show("eat") { println!("EAT {day} {eaten:.3} {fed22:.3} {}", w.codex.culture.rest_days.contains(&(((day - 1) % DAYS_PER_WEEK) as u8)) as u8); }
        // fed22 of the day just lived, by its season and by whether it was a day of rest.
        { let d = (w.day() - 1) as u32; let si = w.codex.season_on(d % DAYS_PER_YEAR).ix(); let rest = w.codex.culture.rest_days.contains(&((d % DAYS_PER_WEEK) as u8)) as usize;
          if by_season.len() <= si { by_season.resize(si + 1, (0.0, 0.0)); } by_season[si].0 += fed22; by_season[si].1 += 1.0; by_rest[rest].0 += fed22; by_rest[rest].1 += 1.0; }
        if show("mats") && society::economy::traders_in(&w) {
            let want: f32 = w.housing.sites.iter().map(|s| s.materials_left.iter().map(|(_, q)| q).sum::<f32>()).sum();
            println!("  traders in day {day}: hold left {:.0} of {:.0}, imported today {:.1}; sites want {:.1}", w.econ.hold_in, w.codex.outside.capacity * w.stats.population as f32 / 100.0, w.econ.imported_today, want);
        }
        // `--show food`: a daily line on food in sustenance points against the drain - made (principal outputs of
        // firms' lines), sold, held by makers, in larders - and on print days the same by good.
        if show("food") {
            let ng = w.codex.goods.len();
            let mut pts = vec![0.0f32; ng];
            for pr in w.codex.practices.iter().filter(|p| w.codex.practice_known(p.id)) {
                let y: f32 = pr.yields.iter().filter(|(k, _)| *k == Want::Sustenance).map(|(_, y)| *y).sum();
                if let Some((g, q)) = pr.inputs.first() { if y > 0.0 { pts[g.ix()] = pts[g.ix()].max(y / q.max(1e-3)); } }
            }
            let drain = w.present().len() as f32 * 100.0;
            let (mut made, mut held) = (vec![0.0f32; ng], vec![0.0f32; ng]);
            for fm in w.firms.iter().filter(|f| f.open) {
                if let Some((g, _)) = fm.lines.first().and_then(|l| w.codex.recipe(l.recipe).outputs.first()) { made[g.ix()] += fm.yesterday.produced; }
                for g in 0..ng { if pts[g] > 0.0 { held[g] += fm.has(GoodId(g as u16)); } }
            }
            let larder: Vec<f32> = (0..ng).map(|g| if pts[g] > 0.0 { w.households.iter().map(|h| h.has(GoodId(g as u16))).sum() } else { 0.0 }).collect();
            let sold: Vec<f32> = (0..ng).map(|g| w.stats.sold.get(g).copied().unwrap_or(0.0).max(0.0)).collect();
            let tot = |v: &[f32]| (0..ng).map(|g| v[g] * pts[g]).sum::<f32>() / drain;
            let col = w.stats.cost_of_living.max(0.01);
            let hs: Vec<&society::types::Household> = w.households.iter().filter(|h| h.members.iter().any(|m| w.persons[m.ix()].present)).collect();
            let poor = hs.iter().filter(|h| h.money < col * h.members.len() as f32).count() as f32 / hs.len().max(1) as f32;
            let noearn = hs.iter().filter(|h| !h.members.iter().any(|m| !w.persons[m.ix()].jobs.is_empty())).count() as f32 / hs.len().max(1) as f32;
            let rot = |v: &[f32]| (0..ng).map(|g| v[g] * pts[g] * w.codex.goods[g].perish.clamp(0.0, 1.0)).sum::<f32>() / drain;
            if day > 7 {
                let part = |v: &[f32], hi: bool| (0..ng).filter(|g| (w.codex.goods[*g].perish > 0.1) == hi).map(|g| v[g] * pts[g] * w.codex.goods[g].perish.clamp(0.0, 1.0)).sum::<f32>() / drain;
                spoil[0] += part(&held, true); spoil[1] += part(&larder, true); spoil[2] += part(&held, false); spoil[3] += part(&larder, false);
                spoil[4] += (0..ng).filter(|g| w.codex.goods[*g].perish > 0.1).map(|g| made[g] * pts[g]).sum::<f32>() / drain; spoil[5] += 1.0;
            }
            println!("  food day {day}: made {:.2} sold {:.2} held {:.1} larders {:.1} (x the day's drain); spoils a night at makers {:.2}, in larders {:.2}; households under a day's living in coin {poor:.2}, with no one in work {noearn:.2}; col {col:.2}", tot(&made), tot(&sold), tot(&held), tot(&larder), rot(&held), rot(&larder));
            if day % every == 0 {
                for g in 0..ng { if pts[g] > 0.0 && (made[g] + sold[g] + held[g] + larder[g]) > 0.0 {
                    println!("    {:12} pts {:5.1} perish {:.2} made {:.2} sold {:.2} held {:.2} larders {:.2} price {:.2}", w.codex.goods[g].name, pts[g], w.codex.goods[g].perish, made[g] * pts[g] / drain, sold[g] * pts[g] / drain, held[g] * pts[g] / drain, larder[g] * pts[g] / drain, w.stats.price[g]);
                } }
            }
        }
        // `--show lean`: each seasonal crop that feeds the town, a line a day - made, held by its makers, what they
        // would let go a day (`carry_rate`), sold, sent out, held by those who work it up and in larders, all in days
        // of the full-use draw of the lines that work it up; and those lines' batches against full use.
        if show("lean") { lean_day(&w, day, &mut lean_acc); }
        if show("births") && day % every == 0 {
            let born = w.chronicle.iter().filter(|c| c.kind == "people" && c.text.contains("was born")).count();
            let d = every as f64;
            println!("BIRTHS day {day}: women 17-44 {:.1} a day; with partner {:.1}, in balance {:.1}, not wasted {:.1}, carrying or nursing {:.1}, ovulating {:.1}, lain {:.1}; born so far {born}",
                births_acc[0] / d, births_acc[1] / d, births_acc[2] / d, births_acc[3] / d, births_acc[4] / d, births_acc[5] / d, births_acc[6] / d);
            births_acc = [0.0; 8];
        }
        // `--show round`: at each season's start, the food in larders in days of the town's need, and the hours a
        // day each adult spent winning things from the land over the season just ended.
        if show("round") && day % every == 0 {
            let land: Vec<String> = w.codex.resources.iter().map(|r| {
                let (a, c) = w.parcels.iter().flat_map(|p| p.resources.iter()).filter(|d| d.res == r.id).fold((0.0f32, 0.0f32), |x, d| (x.0 + d.amount, x.1 + d.cap));
                format!("{} {:.2}", r.name, a / c.max(1e-6))
            }).collect();
            println!("LAND day {day}: {} ; gathered so far this season {:.2} h an adult a day, {:.1} points an hour", land.join(" "), w.life.gathered / SLOTS_PER_HOUR as f32 / (round_adults.max(1.0)), w.life.gathered_pts / (w.life.gathered / SLOTS_PER_HOUR as f32).max(1e-6));
        }
        if show("round") {
            let doy = w.day_of_year();
            round_days += 1.0;
            round_adults += w.present_adults().len() as f32;
            round_people += w.present().len() as f32;
            round_eaten += w.life.eaten;
            if let Some(s) = w.codex.seasons.iter().find(|s| s.start as u32 == doy) {
                let pts = society::health::food_points(&w);
                let held: f32 = w.households.iter().map(|h| h.stock.iter().enumerate().map(|(g, q)| q * pts.get(g).copied().unwrap_or(0.0)).sum::<f32>()).sum();
                let need = w.present().len() as f32 * w.codex.want_fall[Want::Sustenance as usize];
                let hours = w.life.gathered / SLOTS_PER_HOUR as f32 / (round_adults / round_days.max(1.0)).max(1.0) / round_days.max(1.0);
                let land: Vec<String> = w.codex.resources.iter().map(|r| {
                    let (a, c) = w.parcels.iter().flat_map(|p| p.resources.iter()).filter(|d| d.res == r.id).fold((0.0f32, 0.0f32), |x, d| (x.0 + d.amount, x.1 + d.cap));
                    format!("{} {:.2}", r.name, a / c.max(1e-6))
                }).collect();
                println!("ROUND day {day} entering {}: larders {:.1} days' need; gathering {:.2} h an adult a day over the season before; land left {}", s.name, held / need.max(1e-6), hours, land.join(" "));
                // Bodies: the share of the present wasted (a tenth of their mass and more), well, and above BMI 25.
                let bodies: Vec<f32> = w.persons.iter().filter(|p| p.present).map(|p| p.body.wasted).collect();
                let n = bodies.len().max(1) as f32;
                println!("BODIES day {day}: wasted {:.2} well {:.2} over {:.2}; mean wasted {:.3}", bodies.iter().filter(|x| **x >= 0.10).count() as f32 / n,
                    bodies.iter().filter(|x| **x < 0.10 && **x > -0.19).count() as f32 / n, bodies.iter().filter(|x| **x <= -0.19).count() as f32 / n, bodies.iter().sum::<f32>() / n);
                // Where what was gathered went: points a person a day gathered (by the best way of eating each), eaten
                // (as eaten), and spoiled in larders (by the best way).
                let pp = round_people.max(1.0);
                println!("FOOD day {day}: a person a day gathered {:.0}, ate {:.0}, spoiled {:.0} points (need {:.0}); past fullness {:.1} made up a loss, {:.1} laid on", w.life.gathered_pts / pp, round_eaten / pp, w.life.spoiled_pts / pp, w.codex.want_fall[Want::Sustenance as usize], w.life.past_full.0 / pp, w.life.past_full.1 / pp);
                // Each body's balance by its state: the mean of the last reckoning's balance (days of need) among the
                // well and among those above BMI 25, and their mean activity (as the body reckons it).
                let (mut bw, mut nw, mut bo, mut no) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                for p in w.persons.iter().filter(|p| p.present) { if p.body.wasted <= -0.19 { bo += p.body.balance; no += 1.0; } else if p.body.wasted < 0.10 { bw += p.body.balance; nw += 1.0; } }
                println!("BALANCE day {day}: last day's balance, days of need: well {:+.3} ({:.0}), over {:+.3} ({:.0})", bw / nw.max(1.0), nw, bo / no.max(1.0), no);
                // Where each good won went over the round: won, used (eaten or worked up), held more at the end, and the
                // rest (spoiled, given out of the houses, taken).
                {
                    let ng = w.codex.goods.len();
                    let used: Vec<f32> = (0..ng).map(|g| w.households.iter().map(|h| h.used.get(g).copied().unwrap_or(0.0)).sum()).collect();
                    let held: Vec<f32> = (0..ng).map(|g| w.households.iter().map(|h| h.has(GoodId(g as u16))).sum()).collect();
                    let mut rows = Vec::new();
                    for g in 0..ng {
                        let won = w.life.gathered_by.get(g).copied().unwrap_or(0.0);
                        let u = used[g] - round_used.get(g).copied().unwrap_or(0.0);
                        let dh = held[g] - round_held.get(g).copied().unwrap_or(0.0);
                        if won.abs() + u.abs() + dh.abs() < 1.0 { continue; }
                        rows.push(format!("{} won {:.0} used {:.0} held {:+.0} rest {:.0}", w.codex.goods[g].name, won, u, dh, won - u - dh));
                    }
                    println!("GOODS day {day} (units over the round): {}", rows.join("; "));
                    let mut ways: Vec<(f32, String)> = w.life.eaten_by.iter().enumerate().filter(|(_, x)| **x > 0.0).map(|(i, x)| (*x, format!("{} {:.0}", w.codex.practices[i].name, x / pp))).collect();
                    ways.sort_by(|a, b| b.0.total_cmp(&a.0));
                    println!("EATEN day {day} (points a person a day): {}", ways.into_iter().map(|x| x.1).collect::<Vec<_>>().join("; "));
                    round_used = used;
                    round_held = held;
                    w.life.gathered_by = vec![0.0; ng];
                    w.life.eaten_by = vec![0.0; w.codex.practices.len()];
                }
                w.life.past_full = (0.0, 0.0);
                w.life.gathered = 0.0;
                w.life.gathered_pts = 0.0;
                w.life.spoiled_pts = 0.0;
                round_days = 0.0;
                round_adults = 0.0;
                round_people = 0.0;
                round_eaten = 0.0;
            }
        }
        // `--show vacancy`: on print days, each place standing unfilled and what keeps each idle adult from it.
        if show("vacancy") && day % every == 0 {
            use society::economy::labour as lab;
            let idle: Vec<PersonId> = w.persons.iter().filter(|x| x.present && w.is_adult(x.id) && x.jobs.is_empty() && x.jailed_until.is_none()).map(|x| x.id).collect();
            let none = idle.iter().filter(|q| lab::best_opening(&w, **q).is_none()).count();
            let mut res: Vec<f32> = idle.iter().map(|q| lab::reservation_wage(&w, *q)).collect();
            res.sort_by(|a, b| a.total_cmp(b));
            let fedv: f32 = idle.iter().map(|q| society::life::want_now(&w, *q, Want::Sustenance)).sum::<f32>() / idle.len().max(1) as f32;
            println!("  vacancies day {day}: idle adults {} (with no opening they would take {none}); reservation wage quartiles {:.2} {:.2} {:.2}; sustenance {:.0}; hiring firms {}", idle.len(), res.get(res.len() / 4).copied().unwrap_or(0.0), res.get(res.len() / 2).copied().unwrap_or(0.0), res.get(3 * res.len() / 4).copied().unwrap_or(0.0), fedv, w.econ.hiring.len());
            for fm in w.firms.iter().filter(|f| f.open && f.wanted.iter().any(|(_, n)| *n > 0)).take(25) {
                for (sk, n) in fm.wanted.iter().filter(|(_, n)| *n > 0) {
                    let Some(o) = lab::opening_at(&w, fm.id, *sk) else { continue };
                    let sb = fm.ext.skills.iter().find(|b| b.skill == *sk).cloned().unwrap_or_default();
                    let (mut noq, mut low, mut other, mut would) = (0, 0, 0, 0);
                    for q in &idle {
                        if !lab::qualifies(&w, fm.id, *q, *sk) { noq += 1; continue; }
                        if o.wage < lab::reservation_wage(&w, *q) { low += 1; continue; }
                        match lab::best_opening(&w, *q) { Some(b) if b.firm == fm.id && b.skill == *sk => would += 1, _ => other += 1 }
                    }
                    let holders = w.persons.iter().filter(|x| x.present && w.skill_of(x.id, *sk) >= 0.25).count();
                    let idle_holders = idle.iter().filter(|q| w.skill_of(**q, *sk) >= 0.25).count();
                    println!("    {:28} craft {} wants {n} wage {:.2} mrp {:.0}/{:.0} unfilled {} learners {} | idle: unqualified {noq} wage under reserve {low} prefer-other/unheard {other} would-take {would} | holders {holders} (idle {idle_holders})", fm.name, sk.0, o.wage, sb.mrp, sb.cost, sb.unfilled, sb.learners);
                }
            }
        }
        // `--show good=<name>`: a daily line on one good - made, sold, price, stock with its makers, with firms that
        // use it, and in larders.
        if let Some(g) = show_val("good").and_then(|n| w.codex.goods.iter().position(|x| x.name == n)) {
            let gid = GoodId(g as u16);
            let (mut made, mut at_makers, mut at_users, mut users_cash) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for fm in w.firms.iter().filter(|f| f.open) {
                let makes = fm.lines.iter().any(|l| w.codex.recipe(l.recipe).outputs.first().is_some_and(|(x, _)| *x == gid));
                let uses = fm.lines.iter().any(|l| { let r = w.codex.recipe(l.recipe); r.inputs.iter().chain(r.tools.iter()).any(|(x, _)| *x == gid) });
                if makes { made += fm.yesterday.produced; at_makers += fm.has(gid); }
                if uses { at_users += fm.has(gid); users_cash += fm.cash; }
            }
            let larders: f32 = w.households.iter().map(|h| h.has(gid)).sum();
            if show("firms") {
                let mut line = String::new();
                for fm in w.firms.iter().filter(|f| f.open && f.lines.iter().any(|l| w.codex.recipe(l.recipe).outputs.first().is_some_and(|(x, _)| *x == gid))).take(6) {
                    let b = fm.ext.good_ref(gid).cloned().unwrap_or_default();
                    let hands = fm.staff.len(); let sk = fm.ext.skills.iter().map(|k| format!("{}:{:.0}/{:.0} {}/{} u{} w{:.2}", k.skill.0, k.mrp, k.cost, k.hands, k.stations, k.unfilled, k.base)).collect::<Vec<_>>().join(","); let hands = format!("{hands} {sk} want{:?} cash{:.0}", fm.wanted, fm.cash);
                    let dep = fm.lines.first().and_then(|l| w.codex.recipe(l.recipe).site.and_then(|(res, _)| w.parcels[w.buildings[l.site.ix()].parcel.ix()].resources.iter().find(|d| d.res == res).map(|d| (d.amount, d.cap)))).unwrap_or((0.0, 0.0));
                    line += &format!(" [sv{:.0} dep{:.0}/{:.0} made{:.0} p{:.2} c{:.2} st{:.0} sales{:.0} lost{:.0} rel{:.0} T{:.0} e{:.1} h{}]", fm.ext.saving_for, dep.0, dep.1, fm.yesterday.produced, fm.price_of(gid).unwrap_or(0.0), b.cost, fm.has(gid), b.sales, b.lost, b.release.unwrap_or(-1.0), society::economy::manage::carry_rate(&w, fm, gid).unwrap_or(-1.0), b.elast, hands);
                }
                println!("   {line}");
            }
            let need: f32 = w.firms.iter().filter(|f| f.open).flat_map(|f| f.lines.iter()).map(|l| w.codex.recipe(l.recipe).tools.iter().filter(|(x, _)| *x == gid).map(|(_, q)| q * l.stations as f32).sum::<f32>()).sum();
            println!("  {} day {day}: made {made:.0} sold {:.0} price {:.2} at makers {at_makers:.0} at users {at_users:.0} (their cash {users_cash:.0}; as tools they need {need:.0}) larders {larders:.0}; traders in {} ask {:?}",
                w.codex.goods[g].name, w.stats.sold.get(g).copied().unwrap_or(0.0), w.stats.price.get(g).copied().unwrap_or(0.0), society::economy::traders_in(&w), society::economy::trade::import_ask(&w, gid));
        }
        if day == days / 2 { be_mid = price_over_breakeven(&w, &breakeven); }
        if day % every != 0 && day != days { continue; }
        let s = &w.stats;
        let n = s.population.max(1) as f32;
        let larder: f32 = w.households.iter().map(|h| h.stock.iter().enumerate().filter(|(g, _)| food[*g]).map(|(_, q)| *q).sum::<f32>()).sum::<f32>() / n;
        // Days of eating in the larders of households with a roof (mean), and the share of them with under half a day.
        let (mut ld, mut bare, mut nh) = (0.0f32, 0.0f32, 0.0f32);
        for h in w.households.iter().filter(|h| !h.members.is_empty()) {
            let home = w.home_place_of(h.id).is_some();
            if !home { continue; }
            let d = life::larder_days(&w, h.id);
            ld += d.min(10.0);
            if d < 0.5 { bare += 1.0; }
            nh += 1.0;
        }
        let (ldays, bare) = (ld / nh.max(1.0), bare / nh.max(1.0));
        // Prices against the reference, weighted by what was sold (value at reference), and their median.
        let (mut pv, mut pr, mut ratios) = (0.0f32, 0.0f32, Vec::new());
        for g in 0..w.codex.goods.len() {
            let base = w.codex.goods[g].base_price;
            let q = s.sold.get(g).copied().unwrap_or(0.0);
            if base <= 0.0 || q <= 0.0 { continue; }
            pv += q * s.price[g];
            pr += q * base;
            ratios.push(s.price[g] / base);
        }
        ratios.sort_by(|a, b| a.total_cmp(b));
        let pmed = ratios.get(ratios.len() / 2).copied().unwrap_or(0.0);
        // Wages against the founding's, and their spread within each craft.
        let (mut wr, mut wn, mut cv, mut cvn) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let mut by: Vec<Vec<f32>> = vec![Vec::new(); w.codex.skills.len()];
        for p in w.persons.iter().filter(|p| p.present) { for e in p.jobs.iter().filter(|e| !e.owner) { if let Some(v) = by.get_mut(e.skill.ix()) { v.push(e.wage); } } }
        for (k, v) in by.iter().enumerate() {
            if v.is_empty() { continue; }
            let m = v.iter().sum::<f32>() / v.len() as f32;
            wr += v.len() as f32 * m / craft_wage(&w, SkillId(k as u16));
            wn += v.len() as f32;
            if v.len() >= 3 && m > 0.0 { let var = v.iter().map(|x| (x - m) * (x - m)).sum::<f32>() / v.len() as f32; cv += v.len() as f32 * var.sqrt() / m; cvn += v.len() as f32; }
        }
        let multi = w.persons.iter().filter(|p| p.present && p.jobs.len() >= 2).count();
        // `--show sites`: each building going up - whose, what, since when, builder-hours and materials still wanted.
        if show("sites") {
            for st in &w.housing.sites {
                let who = match st.owner { Owner::Firm(f) => format!("firm {}", w.firms[f.ix()].name), Owner::Household(_) => "household".into(), _ => "other".into() };
                println!("  site day {day}: {} for {who} since {} hours {:.0}/{:.0} materials {:?} premium {:.2}", w.codex.building(st.kind).name, st.started, st.hours_left, st.hours_total, st.materials_left.iter().map(|(g, q)| format!("{} {:.1} (town {:.1}, sellers {}, import {:?}, makers {})", w.codex.good(*g).name, q, w.stats.sold.get(g.ix()).copied().unwrap_or(0.0), w.econ.sellers.get(g.ix()).map(|v| v.len()).unwrap_or(0), society::economy::trade::import_ask(&w, *g), w.firms.iter().filter(|f| f.open && f.lines.iter().any(|l| w.codex.recipe(l.recipe).outputs.iter().any(|o| o.0 == *g))).count())).collect::<Vec<_>>(), st.premium);
            }
        }
        // `--show tools`: each tool the open lines use - the sets they need, what the users hold, makers open, in
        // larders, and whether the traders would bring it.
        if show("tools") {
            let mut tl: Vec<GoodId> = Vec::new();
            for f in w.firms.iter().filter(|f| f.open) { for l in &f.lines { for (g, _) in &w.codex.recipe(l.recipe).tools { if !tl.contains(g) { tl.push(*g); } } } }
            for g in tl {
                let (mut need, mut held, mut makers, mut mstock) = (0.0f32, 0.0f32, 0, 0.0f32);
                for f in w.firms.iter().filter(|f| f.open) {
                    let n: f32 = f.lines.iter().map(|l| w.codex.recipe(l.recipe).tools.iter().filter(|(x, _)| *x == g).map(|(_, q)| q * l.stations as f32).sum::<f32>()).sum();
                    if n > 0.0 { need += n; held += f.has(g).min(n); }
                    if f.lines.iter().any(|l| w.codex.recipe(l.recipe).outputs.iter().any(|(o, _)| *o == g)) { makers += 1; mstock += f.has(g); }
                }
                let larders: f32 = w.households.iter().map(|h| h.has(g)).sum();
                println!("  tools day {day} {}: need {need:.0} covered {:.2} makers {makers} (stock {mstock:.0}) larders {larders:.0} import {:?} life {:.0}", w.codex.good(g).name, held / need.max(1e-3), society::economy::trade::import_ask(&w, g), w.codex.good(g).life_days);
                if day <= every { for r in w.codex.recipes.iter().filter(|r| r.outputs.first().is_some_and(|(o, _)| *o == g)) { println!("    made by {}: known {} building known {} out {:.1} <- {:?} labour {:?} price {:.2}", r.name, w.codex.recipe_known(r.id), w.codex.building_known(r.building), r.outputs[0].1, r.inputs.iter().map(|(i, q)| format!("{}x{:.2}", w.codex.good(*i).name, q)).collect::<Vec<_>>(), r.labour, society::economy::market_price(&w, g)); } }
            }
        }
        if show("pbe") { println!("  p/be day {day} {:.2}: {}", price_over_breakeven(&w, &breakeven), breakeven_goods(&w, &breakeven)); }
        println!("{:>4} {:>5} {:>6.3} {:>6.3} {:>5.1} {:>6.2} {:>5.2} {:>5.2} {:>6.2} {:>6.2} {:>6.2} {:>5.2} {:>5.3} {:>4} {:>6.1} {:>6.3} {:>6.1} {:>5} {:>6.1}",
            day, s.population, fed13, fed22, sus, larder, ldays, bare, if pr > 0.0 { pv / pr } else { 0.0 }, pmed, if wn > 0.0 { wr / wn } else { 0.0 }, if cvn > 0.0 { cv / cvn } else { 0.0 },
            s.unemployment, multi, s.want_mean[Want::Comfort as usize], s.mean_wellbeing, s.want_mean[Want::Health as usize], deaths, cpu * 1e6 / pdays.max(1.0));
    }
    if ways {
        let mut v: Vec<usize> = (0..w.codex.practices.len()).filter(|i| ways_acc[0][*i] + ways_acc[1][*i] > 0.0).collect();
        v.sort_by(|a, b| (ways_acc[0][*b] + ways_acc[1][*b]).total_cmp(&(ways_acc[0][*a] + ways_acc[1][*a])));
        println!("eaten a person a day by way of eating (points): work days | rest days");
        for i in v { println!("  {:40} {:6.1} | {:6.1}", w.codex.practices[i].name, ways_acc[0][i] / ways_n[0].max(1.0), ways_acc[1][i] / ways_n[1].max(1.0)); }
    }
    if !lean_acc.is_empty() {
        println!("lean: by crop and season, means a day in days of the full-use draw: made, makers' store, release, sold, exported, users' store, larders, store spoiled; work-up batches / full use; makers' hands / stations");
        for (g, s, a) in &lean_acc { let n = a[10].max(1.0); println!("  {:12} {:14} made {:5.2} store {:5.2} rel {:5.2} sold {:5.2} exp {:5.2} users {:5.2} larder {:5.2} spoil {:5.2} | workup {:4.2} | hands {:4.2}", g, w.codex.seasons[*s].name, a[0] / n, a[1] / n, a[2] / n, a[3] / n, a[4] / n, a[5] / n, a[6] / n, a[7] / n, a[8] / n, a[9] / n); }
    }
    let k = nacc.max(1) as f32;
    println!("after the first week: fed at 13:00 {:.3}, at 22:00 {:.3}, sustenance at 13:00 {:.1}; {deaths} deaths; {:.1} us per person-day", acc13 / k, acc22 / k, accs / k, cpu * 1e6 / pdays.max(1.0));
    if spoil[5] > 0.0 { let k = spoil[5]; println!("spoiled a day after the first week (x drain): fresh food at makers {:.3}, in larders {:.3}; keeping food at makers {:.3}, in larders {:.3}; fresh food made {:.3}", spoil[0] / k, spoil[1] / k, spoil[2] / k, spoil[3] / k, spoil[4] / k); }
    let hunger0 = w.chronicle.iter().filter(|c| c.kind == "people" && c.text.ends_with("died of hunger.")).count();
    let e = eat_acc / nacc.max(1) as f32;
    println!("eaten a day after the first week {:.3} of the drain: the budget reads fed22 {:.3} from it; its outlook from the founding eats {:.3}, fed {:.3}", e, society::budget::fed_from_eaten(e), budget.fed.eaten, budget.fed.fed);
    println!("  by season, eaten (budget's outlook) -> fed read from it: {}", eat_season.iter().enumerate().map(|(i, x)| { let e = x.0 / x.1.max(1.0); let o = budget.fed.seasons.get(i).map(|s| s.3).unwrap_or(0.0); format!("{} {:.2} ({:.2}) -> {:.2}", w.codex.seasons[i].name, e, o, society::budget::fed_from_eaten(e)) }).collect::<Vec<_>>().join(", "));
    let all22: f32 = by_rest.iter().map(|x| x.0).sum::<f32>() / by_rest.iter().map(|x| x.1).sum::<f32>().max(1.0);
    println!("fed22 every day {all22:.3}; work days {:.3}, rest days {:.3}; by season {}; died of hunger {hunger0}", by_rest[0].0 / by_rest[0].1.max(1.0), by_rest[1].0 / by_rest[1].1.max(1.0),
        by_season.iter().enumerate().map(|(i, x)| format!("{} {:.2}", w.codex.seasons[i].name, x.0 / x.1.max(1.0))).collect::<Vec<_>>().join(", "));
    // Monopsony: each employer's wage in a craft against the founding's, by how many firms employ the craft.
    let mut emp: Vec<Vec<(FirmId, f32)>> = vec![Vec::new(); w.codex.skills.len()];
    for p in w.persons.iter().filter(|p| p.present) { for e in p.jobs.iter().filter(|e| !e.owner) { if let Some(v) = emp.get_mut(e.skill.ix()) { v.push((e.firm, e.wage)); } } }
    let mut groups = [(0.0f32, 0u32, 0u32); 4];
    for (k, v) in emp.iter().enumerate() {
        if v.is_empty() || k == w.codex.common.ix() { continue; }
        let mut firms: Vec<FirmId> = v.iter().map(|x| x.0).collect();
        firms.sort();
        firms.dedup();
        let g = match firms.len() { 1 => 0, 2..=3 => 1, 4..=9 => 2, _ => 3 };
        for (_, wage) in v { groups[g].0 += wage / craft_wage(&w, SkillId(k as u16)); groups[g].1 += 1; }
        groups[g].2 += 1;
    }
    println!("monopsony: wage / founding wage, by employers in the craft (crafts, hands):");
    for (g, name) in ["1 employer", "2-3", "4-9", "10+"].iter().enumerate() { let (s, n, c) = groups[g]; if n > 0 { println!("  {:>10}: {:.3} ({c} crafts, {n} hands)", name, s / n as f32); } }
    // Market structure: mark-up over cost and price against reference, by how many sell the good.
    let mut groups = [(0.0f32, 0.0f32, 0.0f32, 0u32); 4];
    for g in 0..w.codex.goods.len() {
        let (n, q) = (w.stats.sellers.get(g).copied().unwrap_or(0), w.stats.sold.get(g).copied().unwrap_or(0.0));
        let base = w.codex.goods[g].base_price;
        if n == 0 || q <= 0.0 || base <= 0.0 { continue; }
        let k = match n { 1 => 0, 2..=3 => 1, 4..=9 => 2, _ => 3 };
        let v = q * base;
        groups[k].0 += v * w.stats.markup.get(g).copied().unwrap_or(0.0);
        groups[k].1 += v * w.stats.price[g] / base;
        groups[k].2 += v;
        groups[k].3 += 1;
    }
    println!("market structure: mark-up over cost, price / reference (value-weighted), by sellers of the good:");
    for (g, name) in ["1 seller", "2-3", "4-9", "10+"].iter().enumerate() { let (m, p, v, c) = groups[g]; if v > 0.0 { println!("  {:>10}: mark-up {:+.3}, price {:.2} ({c} goods)", name, m / v, p / v); } }
    // `--show goods`: each good sold, with its sellers, what sold, price and cost against reference, mark-up.
    if show("goods") {
        for g in 0..w.codex.goods.len() {
            let (n, q) = (w.stats.sellers.get(g).copied().unwrap_or(0), w.stats.sold.get(g).copied().unwrap_or(0.0));
            if n == 0 || q <= 0.0 { continue; }
            let base = w.codex.goods[g].base_price.max(1e-3);
            let (mut cq, mut cs) = (0.0f32, 0.0f32);
            for f in w.firms.iter().filter(|f| f.open) { if let Some(b) = f.ext.good_ref(GoodId(g as u16)) { if b.sales > 0.0 { cq += b.sales; cs += b.sales * b.cost; } } }
            println!("  {:<14} {:?} sellers {:>2} sold {:>7.1} price/ref {:>5.2} cost/ref {:>5.2} mark-up {:+.2} perish {:.2}", w.codex.goods[g].name, w.codex.goods[g].class, n, q, w.stats.price[g] / base, if cq > 0.0 { cs / cq / base } else { 0.0 }, w.stats.markup.get(g).copied().unwrap_or(0.0), w.codex.goods[g].perish);
        }
    }
    // `--show mats`: what sites still want, and for each such good who makes it (recipe known? its building known?
    // a maker open?) and whether the traders carry it.
    if show("mats") {
        let mut wanted: Vec<(GoodId, f32)> = Vec::new();
        for s in &w.housing.sites { for (g, q) in &s.materials_left { match wanted.iter_mut().find(|x| x.0 == *g) { Some(x) => x.1 += q, None => wanted.push((*g, *q)) } } }
        for (g, q) in wanted {
            let makers: Vec<String> = w.codex.recipes.iter().filter(|r| r.outputs.first().is_some_and(|o| o.0 == g)).map(|r| format!("{} known {} bld {} site {:?} open {}", r.name, w.codex.recipe_known(r.id), w.codex.building_known(r.building), r.site.map(|(res, _)| res), w.firms.iter().filter(|f| f.open && f.lines.iter().any(|l| l.recipe == r.id)).count())).collect();
            let gd = w.codex.good(g);
            println!("  site wants {:<12} {:>6.1}: base {:.2} market {:.2} outside {:.2} (sell x{:.2}, every {} days) tradeable {}; makers {:?}", gd.name, q, gd.base_price, society::economy::market_price(&w, g), gd.outside_price, w.codex.outside.sell, w.codex.outside.every_days, gd.tradeable, makers);
        }
    }
    let problems = testkit::check(&w);
    println!("firms: {} open; founded {}, premises raised {} (going up {}), stations added {}, shut {}", w.firms.iter().filter(|f| f.open).count(), w.econ.founded, w.econ.raised, w.econ.raising.len(), w.econ.expanded, w.econ.closed);
    // The run in one line: fed, deaths (of hunger), prices against break-even (half-way and at the end), idle,
    // two or more engagements, mark-up by sellers, buildings put up, wellbeing at the end.
    let hunger = w.chronicle.iter().filter(|c| c.kind == "people" && c.text.ends_with("died of hunger.")).count();
    let multi = w.persons.iter().filter(|p| p.present && p.jobs.len() >= 2).count();
    let raised = w.buildings.iter().filter(|b| b.standing).count().saturating_sub(houses0);
    let mk: Vec<String> = groups.iter().map(|(m, _, v, _)| if *v > 0.0 { format!("{:+.2}", m / v) } else { "-".into() }).collect();
    println!("SUMMARY fed13 {:.2} fed22 {:.2} deaths {deaths} hunger {hunger} p/be {:.2}->{:.2} unemp {:.2} 2+ {multi} markup(1/2-3/4-9/10+) {} raised {raised} (firms' {}) wellb {:.3}",
        acc13 / k, acc22 / k, be_mid, price_over_breakeven(&w, &breakeven), w.stats.unemployment, mk.join("/"), w.econ.raised, w.stats.mean_wellbeing);
    println!("books: {}", if problems.is_empty() { "sound".to_string() } else { format!("{} problems: {:?}", problems.len(), problems.iter().take(3).collect::<Vec<_>>()) });
}

/// `run synth <seed> <shock> [people]`: the economy's stand-in town (`sim/tests/common/synth.rs`) for 56 days, with a shock at
/// day 28 as the economy test lays it on (0 none, 1 shut the biggest, 2 halve the harvest for a fortnight, 3 double
/// the levy), a line a day: prices, fed, and for each seasonal raw crop its price, made, and stock with makers,
/// users and larders.
fn synth_trace(args: &[String]) {
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, shock, people) = (arg(0, 7), arg(1, 2), arg(2, 2000) as u32);
    let (mut w, mut s) = synth::build(seed, people);
    let coin0 = w.coin();
    let base_levy = s.levy;
    let crops: Vec<usize> = w.codex.recipes.iter().enumerate().filter(|(_, r)| {
        let g = w.codex.good(r.outputs[0].0);
        let hi = r.season.iter().cloned().fold(0.0f32, f32::max);
        let lo = r.season.iter().cloned().fold(f32::INFINITY, f32::min);
        g.class == society::codex::GoodClass::Raw && !r.season.is_empty() && hi > 1.2 * lo.max(1e-3)
    }).map(|(i, _)| i).collect();
    for &i in &crops { let r = &w.codex.recipes[i]; println!("crop {} season {:?} perish {:.3}", w.codex.good(r.outputs[0].0).name, r.season, w.codex.good(r.outputs[0].0).perish); }
    for pr in w.codex.practices.iter().filter(|p| p.yields.iter().any(|(x, y)| *x == Want::Sustenance && *y > 0.0)) {
        println!("  eats: {} {:?} inputs {:?} kit {:?} yields {:?}", pr.name, pr.venue, pr.inputs.iter().map(|(g, q)| (w.codex.good(*g).name.clone(), *q)).collect::<Vec<_>>(), pr.kit.iter().map(|g| w.codex.good(*g).name.clone()).collect::<Vec<_>>(), pr.yields);
    }
    let mut halved: Vec<(usize, Vec<(GoodId, f32)>)> = Vec::new();
    for _ in 0..56 {
        let d = w.day();
        if d == 28 {
            match shock {
                1 => { let f = w.firms.iter().filter(|f| f.open && !f.is_agency() && f.lines.iter().any(|l| w.codex.good(w.codex.recipe(l.recipe).outputs[0].0).class == society::codex::GoodClass::Consumable)).max_by(|a, b| a.yesterday.revenue.total_cmp(&b.yesterday.revenue)).map(|f| f.id); if let Some(f) = f { society::economy::close_firm(&mut w, f, "a test shut it"); } }
                2 => { for &i in &crops { let r = &mut w.codex.recipes[i]; halved.push((i, r.outputs.clone())); for o in r.outputs.iter_mut() { o.1 *= 0.5; } } }
                3 => s.levy = 2.0 * base_levy,
                _ => {}
            }
        }
        if d == 42 { for (i, o) in halved.drain(..) { w.codex.recipes[i].outputs = o; } }
        synth::day(&mut w, &mut s);
        let r = synth::read(&w, &s, coin0);
        let mut line = format!("day {:>2} prices {:.2} fed {:.2} employed {:.2} firms {}", r.day, r.prices, r.fed, r.employed, r.firms);
        for &i in &crops {
            let g = w.codex.recipes[i].outputs[0].0;
            let (mut made, mut at_makers, mut at_users) = (0.0f32, 0.0f32, 0.0f32);
            for fm in w.firms.iter().filter(|f| f.open) {
                if fm.lines.iter().any(|l| w.codex.recipe(l.recipe).outputs.first().is_some_and(|(x, _)| *x == g)) { made += fm.yesterday.produced; at_makers += fm.has(g); }
                if fm.lines.iter().any(|l| w.codex.recipe(l.recipe).inputs.iter().any(|(x, _)| *x == g)) { at_users += fm.has(g); }
            }
            let larders: f32 = w.households.iter().map(|h| h.has(g)).sum();
            line += &format!(" | {} p{:.2}/{:.2} made {:.0} sold {:.0} makers {:.0} users {:.0} larders {:.0}", w.codex.good(g).name, w.stats.price[g.ix()], w.codex.good(g).base_price, made, w.stats.sold[g.ix()], at_makers, at_users, larders);
        }
        if let Ok(names) = std::env::var("SYN_GOODS") {
            for name in names.split(',') {
                let Some(gi) = w.codex.goods.iter().position(|g| g.name == name) else { continue };
                let g = GoodId(gi as u16);
                for fm in w.firms.iter().filter(|f| f.open && f.lines.iter().any(|l| w.codex.recipe(l.recipe).outputs.first().is_some_and(|(x, _)| *x == g))) {
                    let Some(b) = fm.ext.goods.iter().find(|b| b.good == g) else { continue };
                    let ins: Vec<String> = fm.lines.iter().flat_map(|l| w.codex.recipe(l.recipe).inputs.iter()).map(|(x, _)| format!("{}:{:.0}", w.codex.good(*x).name, fm.has(*x))).collect();
                    line += &format!("\n   {} f{} staff {} stock {:.0} made {:.0} sales {:.1} lost {:.1} posted {:.2} cost {:.2} cash {:.0} [{}]", name, fm.id.0, fm.staff.len(), fm.has(g), b.made, b.sales, b.lost, b.posted, b.cost, fm.cash, ins.join(" "));
                }
            }
        }
        println!("{line}");
    }
}

/// `run budget [seed] [people]`: the founded town's budget (`society::budget`), worked out without stepping it:
/// food by season at full use and with ideal keeping, labour by craft, the wage against the cost of living and
/// what goods cost to make, and the land free to build on.
fn budget(args: &[String]) {
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, population) = (arg(0, 4), arg(1, 600) as u32);
    let w = society::health::found(seed, population, args.windows(2).any(|x| x[0] == "--town" && x[1] == "reference"));
    println!("{}: seed {seed}", w.town_name);
    let b = society::budget::reckon(&w);
    print!("{b}");
    for (line, ok) in society::budget::viability(&w, &b) { println!("VIABLE {}: {line}", if ok { "yes" } else { "NO" }); }
    // And the crowd its people would make in the square as founded (`gov::politics::expected_crowd`).
    let (from_empty, from_full) = society::gov::politics::expected_crowd(&w);
    println!("unrest: a crowd of {:.1}% of adults gathers of itself; {:.1}% would stay once the square is full", 100.0 * from_empty, 100.0 * from_full);
    if std::env::var("BUDGET_DEBUG").is_ok() {
        let plan = society::codex::gen::planner::plan(&w.codex);
        let c = &w.codex;
        let sus = |pi: usize| c.practices[pi].yields.iter().filter(|(x, _)| *x == Want::Sustenance).map(|(_, y)| *y).sum::<f32>();
        let b: f32 = plan.basket.sessions.iter().enumerate().map(|(pi, s)| s * sus(pi)).sum();
        let a: f32 = plan.sessions.iter().enumerate().map(|(pi, s)| s * sus(pi)).sum();
        println!("planner: sustenance a person a day: basket {b:.1}, with comforts {a:.1}, want_fall {:.1}, unmet {:.1}", c.want_fall[0], plan.basket.unmet[0]);
        for (pi, s) in plan.basket.sessions.iter().enumerate() { if *s > 0.0 && sus(pi) > 0.0 { let p = &c.practices[pi]; println!("  {} {:.3} sessions x {:.1} seasons {:?} inputs {:?}", p.name, s, sus(pi), p.seasons, p.inputs.iter().map(|(g, q)| format!("{}x{:.2}", c.good(*g).name, q)).collect::<Vec<_>>()); } }
    }
}

/// `run diag <seed> <population> <day> <hour> [person ...]`: live to that hour of that day and show the food trade
/// as it stands (each food good's sellers, their stock, staff at the counter, what households hold), what people
/// are doing, and why some would do what they would do.
fn diag(args: &[String]) {
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, population, day, hour) = (arg(0, 4), arg(1, 600) as u32, arg(2, 10) as u32, args.get(3).and_then(|s| s.parse::<f32>().ok()).unwrap_or(10.0) as u32);
    let mut w = found_town(seed, population);
    let quarter = args.get(3).and_then(|s| s.parse::<f32>().ok()).map(|h| (h.fract() * 4.0).round() as u32).unwrap_or(0);
    let target = day * SLOTS_PER_DAY + hour * SLOTS_PER_HOUR + quarter;
    { let food = food_goods(&w); counterfactuals(&mut w, &food); }
    while w.slot < target { engine::step(&mut w); }
    let food = food_goods(&w);
    println!("day {} {:02}:00; want_fall {:?}; culture rise {} work {}-{} sup {} meals {}", w.day(), w.hour() as u32, w.codex.want_fall, w.codex.culture.rise, w.codex.culture.work_from, w.codex.culture.work_to, w.codex.culture.sup, w.codex.culture.meals);
    for g in 0..w.codex.goods.len() {
        let kit = w.codex.practices.iter().any(|p| p.kit.iter().any(|k| k.ix() == g) && p.yields.iter().any(|(x, y)| *x == Want::Sustenance && *y > 0.0));
        if !food[g] && !kit { continue; }
        let gd = &w.codex.goods[g];
        let sellers = w.econ.sellers.get(g).cloned().unwrap_or_default();
        let mut line = String::new();
        let (mut stock, mut staffed, mut made) = (0.0f32, 0, 0.0f32);
        for f in &sellers {
            let fm = &w.firms[f.ix()];
            let site = fm.lines.iter().find(|l| w.codex.recipe(l.recipe).outputs.iter().any(|(x, _)| x.ix() == g)).map(|l| l.site).or(fm.sites.first().copied());
            let here = site.map(|b| society::economy::staff_present(&w, *f, b)).unwrap_or(0);
            if here > 0 { staffed += 1; }
            stock += fm.has(GoodId(g as u16));
            if fm.lines.first().is_some_and(|l| w.codex.recipe(l.recipe).outputs.first().is_some_and(|(x, _)| x.ix() == g)) { made += fm.yesterday.produced; }
            let sk: Vec<String> = fm.ext.skills.iter().map(|b| format!("{}/{} mrp{:.0} c{:.0}", b.hands, b.stations, b.mrp, b.cost)).collect();
            if line.len() < 600 { let gb = fm.ext.good_ref(GoodId(g as u16)).cloned().unwrap_or_default(); line += &format!(" [{} st{:.0} p{:.2} e{:.2} c{:.2} s{:.0} l{:.0} hands{} here{} cash{:.0} {:?}]", f.0, fm.has(GoodId(g as u16)), fm.price_of(GoodId(g as u16)).unwrap_or(-1.0), gb.elast, gb.cost, gb.sales, gb.lost, fm.staff.len(), here, fm.cash, sk); }
        }
        let hh: f32 = w.households.iter().map(|h| h.has(GoodId(g as u16))).sum();
        println!("{} ({:?}, base {:.2}, now {:.2}, perish {:.2}): made {made:.0} sold {:.1}, {} sellers ({} staffed now), firm stock {:.0}, larders {:.0}\n   {}", gd.name, gd.class, gd.base_price, w.stats.price[g], gd.perish, w.stats.sold[g], sellers.len(), staffed, stock, hh, line);
    }
    for p in &w.codex.practices {
        if !p.yields.iter().any(|(x, y)| *x == Want::Sustenance && *y > 0.0) || !w.codex.practice_known(p.id) { continue; }
        let kitted = w.households.iter().filter(|h| !h.members.is_empty() && p.kit.iter().all(|g| h.has(*g) >= 0.5)).count();
        let menus = w.persons.iter().filter(|q| q.present && q.mind.menu.iter().any(|e| e.practice == p.id)).count();
        println!("practice {}: {:?} {:?}-{:?} slots {} venue {:?} inputs {:?} yields {:?}; households with its kit {kitted}, on {menus} shortlists", p.name, p.id, p.from_hour, p.to_hour, p.slots, p.venue, p.inputs.iter().map(|(g, q)| (w.codex.good(*g).name.clone(), *q)).collect::<Vec<_>>(), p.yields);
    }
    let mut vac: std::collections::BTreeMap<String, (u32, u32)> = Default::default();
    for u in &w.units {
        if matches!(u.kind, UnitKind::Dwelling | UnitKind::Room) { continue; }
        let e = vac.entry(w.codex.building(w.buildings[u.building.ix()].kind).name.clone()).or_default();
        e.0 += 1;
        if u.tenure == Tenure::Vacant { e.1 += 1; }
    }
    println!("work units (all, vacant) by building: {:?}; sites going up {}", vac, w.housing.sites.len());
    let mut land: std::collections::BTreeMap<String, (u32, u32, u32, u32)> = Default::default();
    for pc in &w.parcels {
        for d in &pc.resources {
            if d.amount <= 0.0 { continue; }
            let e = land.entry(w.codex.resource(d.res).name.clone()).or_default();
            e.0 += 1;
            if pc.building.is_none() { e.1 += 1; if pc.owner == Owner::None { e.2 += 1; } if w.housing.for_sale.contains(&pc.id) { e.3 += 1; } }
        }
    }
    println!("parcels with a deposit (all, empty, unowned, for sale) {:?}", land);
    let empty_sale: Vec<(u32, i32, i32, Option<f32>)> = w.housing.for_sale.iter().filter(|p| w.parcels[p.ix()].building.is_none()).map(|p| (p.0, w.parcels[p.ix()].rect.w, w.parcels[p.ix()].rect.h, w.parcels[p.ix()].ext.ask)).take(12).collect();
    println!("parcels for sale {} (empty {}): {:?}; firms founded {} raised {} raising {:?}", w.housing.for_sale.len(), w.housing.for_sale.iter().filter(|p| w.parcels[p.ix()].building.is_none()).count(), empty_sale, w.econ.founded, w.econ.raised, w.econ.raising);
    let mut acts: std::collections::BTreeMap<String, u32> = Default::default();
    for p in w.persons.iter().filter(|p| p.present) { *acts.entry(format!("{:?}", p.activity).chars().take(14).collect()).or_default() += 1; }
    println!("activities: {:?}", acts);
    let today = w.day();
    let gf = w.gigs.iter().filter(|g| g.day == today && matches!(g.poster, Owner::Firm(_)));
    let (np, nt) = gf.fold((0, 0), |(a, b), g| (a + 1, b + g.taker.is_some() as u32));
    println!("firm gigs today: {np} open or taken, {nt} taken; done today {}", w.econ.gigs_done.iter().filter(|(_, d, _)| *d == today).count());
    let mut builders: Vec<SkillId> = w.housing.sites.iter().map(|s| w.codex.building(s.kind).builder).collect();
    builders.dedup();
    for sk in builders {
        let (mut n, mut idle, mut some) = (0, 0, 0);
        for p in w.persons.iter().filter(|p| p.present && w.is_adult(p.id)) {
            let k = w.skill_of(p.id, sk);
            if k >= 0.25 { n += 1; if p.jobs.is_empty() { idle += 1; } } else if k > 0.0 { some += 1; }
        }
        println!("builders of skill {}: {n} able ({idle} without work), {some} with a little; wage {:.2}", w.codex.skills[sk.ix()].name, w.stats.wage.get(sk.ix()).copied().unwrap_or(0.0));
    }
    for s in &w.housing.sites {
        let gigs: Vec<String> = w.housing.jobs.iter().filter(|j| j.parcel == s.parcel && j.building.is_none()).map(|j| {
            let g = w.gigs.iter().find(|g| g.id == j.gig);
            format!("{}h d{} {}", j.hours, j.day, g.map(|g| format!("pay{:.1} skill{} taken{}", g.pay, w.codex.skills[g.skill.ix()].name, g.taker.is_some())).unwrap_or("gone".into()))
        }).collect();
        let mats: Vec<String> = s.materials_left.iter().map(|(g, q)| format!("{} {q:.1}", w.codex.good(*g).name)).collect();
        println!("site {} for {:?} since day {}: {:.1}/{:.1} h left, materials {:?}, payer purse {:.0}; jobs {:?}", s.name, s.owner, s.started, s.hours_left, s.hours_total, mats, w.purse(s.payer), gigs);
    }
    let mut starts: std::collections::BTreeMap<u8, u32> = Default::default();
    for p in w.persons.iter().filter(|p| p.present) { for e in &p.jobs { *starts.entry(e.terms.hours().0).or_default() += 1; } }
    println!("engagements by first slot: {:?}; home goods {:?}", starts, w.econ.home_goods.iter().filter(|x| **x).count());
    for p in w.persons.iter().filter(|p| p.present && p.jobs.iter().any(|e| e.terms.hours().0 == 40)).take(6) { println!("  late hand {} {:?} {:?} {}", p.id.0, p.activity, p.jobs.iter().map(|e| (e.terms, e.owner)).collect::<Vec<_>>(), p.doing); }
    let mut who: Vec<PersonId> = args.iter().skip(4).filter_map(|s| s.parse().ok()).map(PersonId).collect();
    // The hungry, by what they are doing and whether their larder holds food.
    let mut hungry: std::collections::BTreeMap<String, (u32, u32)> = Default::default();
    let ids: Vec<PersonId> = w.persons.iter().filter(|p| p.present).map(|p| p.id).collect();
    for p in ids {
        if life::want_now(&w, p, Want::Sustenance) >= HUNGRY { continue; }
        let per = &w.persons[p.ix()];
        let held: f32 = (0..food.len()).filter(|g| food[*g]).map(|g| w.households[per.household.ix()].has(GoodId(g as u16))).sum();
        let e = hungry.entry(format!("{:?}", per.activity).chars().take(14).collect()).or_default();
        e.0 += 1;
        let bare = std::env::var("DIAG_BARE").is_ok();
        if bare && who.len() < 4 && args.len() <= 4 && matches!(per.activity, Activity::Idle) && life::larder_days(&w, per.household) < 0.3 { who.push(p); }
        if held > 2.0 { e.1 += 1; if !bare && who.len() < 4 && args.len() <= 4 && !matches!(per.activity, Activity::Work(_)) && life::larder_days(&w, per.household) > 1.5 { who.push(p); } }
    }
    println!("hungry by activity (all, with food at home): {:?}", hungry);
    // Sustenance by how well stocked the household's larder is, and by age.
    let mut by_ld = [(0u32, 0.0f32); 4];
    let mut by_age = [(0u32, 0.0f32); 3];
    for per in w.persons.iter().filter(|p| p.present) {
        let s = life::want_now(&w, per.id, Want::Sustenance);
        let home = w.home_place_of(per.household).is_some();
        let d = if home { life::larder_days(&w, per.household) } else { -1.0 };
        let k = if d < 0.0 { 0 } else if d < 0.5 { 1 } else if d < 1.5 { 2 } else { 3 };
        by_ld[k].0 += 1; by_ld[k].1 += s;
        let a = per.age_on(w.day());
        let j = if a < 12.0 { 0 } else if a < 60.0 { 1 } else { 2 };
        by_age[j].0 += 1; by_age[j].1 += s;
    }
    let show = |v: &[(u32, f32)]| v.iter().map(|(n, s)| format!("{n}: {:.0}", s / (*n).max(1) as f32)).collect::<Vec<_>>().join(", ");
    println!("sustenance by larder (no home, <0.5 d, <1.5 d, more): {}; by age (child, adult, old): {}", show(&by_ld), show(&by_age));
    for p in who {
        let hh = &w.households[w.persons[p.ix()].household.ix()];
        let held: Vec<(String, f32)> = (0..food.len()).filter(|g| food[*g] && hh.has(GoodId(*g as u16)) > 0.05).map(|g| (w.codex.goods[g].name.clone(), hh.has(GoodId(g as u16)))).collect();
        println!("-- {} of a household of {} (money {:.1}); larder {:?}; blocked {:?}", p.0, hh.members.len(), hh.money, held, w.persons[p.ix()].mind.blocked);
        let (a, f) = (w.persons[p.ix()].activity, life::want_now(&w, p, Want::Sustenance)); println!("== {} {:?} food {:.0}\n{}", p.0, a, f, life::explain(&mut w, p)); }
}

thread_local! {
    static PARTS: std::cell::RefCell<(Option<Instant>, Vec<(&'static str, f64, f64, f64)>)> = const { std::cell::RefCell::new((None, Vec::new())) };
}

/// The probe `profile` sets: the time since the last call is charged to `part` (in all, and in this step).
fn charge(part: &'static str) {
    let now = Instant::now();
    PARTS.with(|c| {
        let mut c = c.borrow_mut();
        let dt = c.0.map(|t| (now - t).as_secs_f64() * 1000.0).unwrap_or(0.0);
        c.0 = Some(now);
        match c.1.iter_mut().find(|x| x.0 == part) { Some(x) => { x.1 += dt; x.3 += dt; } None => c.1.push((part, dt, 0.0, dt)) }
    });
}

fn profile(args: &[String]) {
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, population, days) = (arg(0, 1), arg(1, 2000) as u32, arg(2, 3) as u32);
    let mut w = found_town(seed, population);
    if args.iter().any(|a| a == "council") { self_government(&mut w); }
    // `pool`: forecasts are left to a host (as in the browser), which here answers at once with nothing (outside
    // the timing), so that what is timed is the town's own step.
    let pool = args.iter().any(|a| a == "pool");
    let warm: u32 = args.iter().find_map(|a| a.strip_prefix("warm=").and_then(|x| x.parse().ok())).unwrap_or(1);
    if pool { society::forecast::set_hosted(&mut w, true); }
    let answer = |w: &mut World| if pool { for (id, _) in society::forecast::pending(w) { society::forecast::deliver(w, id, society::forecast::Forecast::default()); } };
    for _ in 0..warm * SLOTS_PER_DAY { engine::step(&mut w); answer(&mut w); }
    let n = w.present().len().max(1) as f64;
    println!("{}: seed {seed}, {} people", w.town_name, w.present().len());
    engine::set_probe(Some(charge));
    let mut worst: Vec<(f64, u32)> = Vec::new();
    let started = Instant::now();
    for _ in 0..days * SLOTS_PER_DAY {
        let slot = w.slot;
        let t = Instant::now();
        engine::step(&mut w);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        charge("(between steps)");
        // Each part's worst single step.
        PARTS.with(|c| for x in c.borrow_mut().1.iter_mut() { x.2 = x.2.max(x.3); x.3 = 0.0; });
        worst.push((ms, slot));
        answer(&mut w);
        PARTS.with(|c| c.borrow_mut().0 = Some(Instant::now()));
    }
    engine::set_probe(None);
    let total = started.elapsed().as_secs_f64() * 1000.0;
    println!("{days} days in {total:.0} ms: {:.1} ms a day, {:.2} us per person-day", total / days as f64, total * 1000.0 / days as f64 / n);
    PARTS.with(|c| {
        let mut v = c.borrow().1.clone();
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        println!("{:<28} {:>10} {:>8} {:>10}", "part", "ms a day", "share", "worst slot");
        for (p, t, m, _) in v { println!("{p:<28} {:>10.2} {:>7.1}% {:>10.2}", t / days as f64, t / total * 100.0, m); }
    });
    worst.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("worst slots: {}", worst.iter().take(8).map(|(ms, s)| format!("{ms:.1} ms at day {} {:02}:{:02}", s / SLOTS_PER_DAY, (s % SLOTS_PER_DAY) / 4, (s % 4) * 15)).collect::<Vec<_>>().join(", "));
}

fn fnv(text: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() { h = (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3); }
    h
}

fn digest(args: &[String]) {
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, population, days) = (arg(0, 1), arg(1, 600) as u32, arg(2, 3) as u32);
    let mut w = found_town(seed, population);
    if args.get(3).is_some_and(|a| a == "council") { self_government(&mut w); }
    for day in 1..=days {
        engine::run_days(&mut w, 1);
        // (Forecasts lately read, while there are none, are left out: digests stay comparable with those taken
        // before they were kept.)
        let mut text = serde_json::to_string(&w).expect("a world saves");
        if let Some(at) = text.find("\"forks_run\":") { if let Some(k) = text[at..].find(",\"recent\":[]") { text.replace_range(at + k..at + k + 12, ""); } }
        println!("day {day}: {:016x} ({} people, {} bytes)", fnv(&text), w.present().len(), text.len());
    }
}

/// The view a person forms of a bill from a forecast, before noise: what it does to those they care for.
fn seen(care: &[(PersonId, f32)], f: &society::forecast::Forecast) -> f32 { care.iter().map(|(q, wt)| wt * f.of(*q)).sum() }

fn fcast(args: &[String]) {
    use society::forecast::{self, Change};
    use society::polity::BillKind;
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, population, bills, warm) = (arg(0, 1), arg(1, 2000) as u32, arg(2, 4) as usize, arg(3, 3) as u32);
    // (A horizon written with an x after it is forecast with other luck: how far a forecast agrees with itself.)
    let horizons: Vec<(u32, bool)> = args.iter().skip(4).filter_map(|s| { let other = s.ends_with('x'); s.trim_end_matches('x').parse().ok().map(|h| (h, other)) }).collect();
    let mut w = found_town(seed, population);
    self_government(&mut w);
    w.settings.npc_legislation = false;
    engine::run_days(&mut w, warm);
    let town = w.polity.town;
    let day = w.day();
    // A few drafts, from adults taken in a fixed order.
    let mut changes: Vec<(String, Change)> = Vec::new();
    let n = w.persons.len();
    for i in 0..n {
        if changes.len() >= bills { break; }
        let p = PersonId(((i as u64 * 7919 + seed) % n as u64) as u32);
        if !w.persons[p.ix()].present || w.persons[p.ix()].age_on(day) < ADULT_AGE { continue; }
        for pr in society::gov::politics::survey(&w, p, town).into_iter().take(6) {
            let c = match pr.kind { BillKind::Enact if society::law::validate(&w, &pr.statute).is_empty() => Change::Enact(pr.statute.clone()), BillKind::Repeal => match pr.target { Some(t) => Change::Repeal(t), None => continue }, _ => continue };
            let title = pr.statute.title.clone();
            if changes.iter().any(|(t, _)| *t == title) { continue; }
            changes.push((title, c));
            break;
        }
    }
    let adults: Vec<PersonId> = w.persons.iter().filter(|p| p.present && p.age_on(day) >= ADULT_AGE).map(|p| p.id).collect();
    let cares: Vec<Vec<(PersonId, f32)>> = adults.iter().map(|p| society::gov::politics::care_set(&w, *p)).collect();
    println!("{}: {} people; {} drafts; forecast mode {:?}", w.town_name, w.present().len(), changes.len(), w.settings.forecast);
    let base_mode = w.settings.forecast;
    for (title, change) in &changes {
        let t = Instant::now();
        let reference = forecast::now(&w, change);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        println!("\n{title}: mean {:+.4}, better {:.2}, worse {:.2}; {ms:.0} ms", reference.summary.mean_delta, reference.summary.share_better, reference.summary.share_worse);
        let ref_seen: Vec<f32> = cares.iter().map(|c| seen(c, &reference)).collect();
        for (h, other) in &horizons {
            let mut v = w.clone();
            if *other { v.seed ^= 0x5EED_0F_07E5; }
            v.settings.forecast = match base_mode { ForecastMode::Blend { samples, .. } => ForecastMode::Blend { horizon_days: *h, samples }, ForecastMode::Fork { samples, .. } => ForecastMode::Fork { horizon_days: *h, samples }, m => m };
            let t = Instant::now();
            let f = forecast::now(&v, change);
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            let (a, b): (Vec<f32>, Vec<f32>) = adults.iter().map(|p| (reference.of(*p), f.of(*p))).unzip();
            let corr = pearson(&a, &b);
            let alt_seen: Vec<f32> = cares.iter().map(|c| seen(c, &f)).collect();
            let decided: Vec<usize> = (0..adults.len()).filter(|i| ref_seen[*i].abs() > 0.05).collect();
            let same = decided.iter().filter(|i| (ref_seen[**i] > 0.0) == (alt_seen[**i] > 0.0)).count();
            let mae = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len().max(1) as f32;
            println!("  horizon {h:>2}{}:", if *other { " (other luck)" } else { "" });
            println!("    mean {:+.4}, better {:.2}, worse {:.2}; per-adult r {corr:.3}, mean abs diff {mae:.4}; same side {}/{} ({:.1}%); {ms:.0} ms",
                f.summary.mean_delta, f.summary.share_better, f.summary.share_worse, same, decided.len(), 100.0 * same as f32 / decided.len().max(1) as f32);
        }
    }
}

fn pearson(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len()).max(1) as f64;
    let (ma, mb) = (a.iter().map(|x| *x as f64).sum::<f64>() / n, b.iter().map(|x| *x as f64).sum::<f64>() / n);
    let (mut sab, mut saa, mut sbb) = (0.0f64, 0.0f64, 0.0f64);
    for (x, y) in a.iter().zip(b) { let (dx, dy) = (*x as f64 - ma, *y as f64 - mb); sab += dx * dy; saa += dx * dx; sbb += dy * dy; }
    if saa <= 0.0 || sbb <= 0.0 { return 0.0; }
    (sab / (saa * sbb).sqrt()) as f32
}

/// `run clonecost [seed] [population] [days]`: what copying the world costs, and which parts of it.
fn clonecost(args: &[String]) {
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, population, days) = (arg(0, 1), arg(1, 10000) as u32, arg(2, 3) as u32);
    let mut w = found_town(seed, population);
    engine::run_days(&mut w, days);
    fn time<T: Clone>(name: &str, x: &T) { let t = Instant::now(); let y = x.clone(); let ms = t.elapsed().as_secs_f64() * 1000.0; drop(y); println!("{name:<14} {ms:8.2} ms"); }
    time("world", &w);
    time("persons", &w.persons);
    time("households", &w.households);
    time("firms", &w.firms);
    time("places", &w.places);
    time("buildings", &w.buildings);
    time("parcels", &w.parcels);
    time("map", &w.map);
    time("statutes", &w.statutes);
    time("chronicle", &w.chronicle);
    time("history", &w.history);
    time("codex", &w.codex);
    time("life", &w.life);
    time("forecast", &w.forecast);
    let wishes: usize = w.persons.iter().map(|p| p.wishes.len()).sum();
    let diary: usize = w.persons.iter().map(|p| p.diary.len()).sum();
    let menu: usize = w.persons.iter().map(|p| p.mind.menu.len()).sum();
    println!("wishes {wishes}, diary entries {diary}, menu entries {menu}");
    let ps: Vec<Vec<society::statute::Wish>> = w.persons.iter().map(|p| p.wishes.clone()).collect();
    time("wishes", &ps);
}

/// `run platforms [seed] [population] [warm days] [n]`: a self-governing town lives `warm` days, then `n` adults'
/// platforms (the draft search a would-be candidate makes) are reckoned, each timed.
fn platforms(args: &[String]) {
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, population, warm, n) = (arg(0, 1), arg(1, 10000) as u32, arg(2, 2) as u32, arg(3, 12) as usize);
    let mut w = found_town(seed, population);
    self_government(&mut w);
    engine::run_days(&mut w, warm);
    let town = w.polity.town;
    let day = w.day();
    let adults: Vec<PersonId> = w.persons.iter().filter(|p| p.present && p.age_on(day) >= ADULT_AGE).map(|p| p.id).collect();
    let t0 = Instant::now();
    for k in 0..n.min(adults.len()) {
        let p = adults[(k * 7919) % adults.len()];
        let t = Instant::now();
        let found = society::gov::politics::platform(&w, p, town, true, true);
        println!("{:>6}: {:7.2} ms  {}", p.0, t.elapsed().as_secs_f64() * 1000.0, found.map(|(pr, v)| format!("{v:+.3} {}", pr.statute.title)).unwrap_or_default());
    }
    println!("{n} platforms in {:.1} ms", t0.elapsed().as_secs_f64() * 1000.0);
}

/// Per day of a run: processor time of the town's own steps and of its forecasts apart (the forecasts computed as a
/// host would, right after the step that asked for them, with the same answers), forks run, jobs by kind, and what
/// a fork has to copy. `trend seed days population [council]`.
fn trend(args: &[String]) {
    use society::forecast::{self, Change};
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, days, population) = (arg(0, 1), arg(1, 56) as u32, arg(2, 600) as u32);
    let mut w = found_town(seed, population);
    if args.get(3).is_some_and(|a| a == "council") { self_government(&mut w); }
    forecast::set_hosted(&mut w, true);
    println!("{}: seed {seed}, {} people", w.town_name, w.present().len());
    println!("{:>4} {:>8} {:>9} {:>5} {:>7} {:>5} {:>17} {:>7} {:>8} {:>6} {:>6}", "day", "main ms", "fcast ms", "forks", "ms/fork", "jobs", "enact/rep/seat/many", "clone", "statutes", "bills", "people");
    let (mut main_all, mut fc_all) = (0u64, 0u64);
    let mut tally0 = (0u32, 0u32, 0u32, 0u32);
    for day in 1..=days {
        let (mut main, mut fc, mut forks) = (0u64, 0u64, 0u32);
        let mut kinds = [0u32; 4];
        let jobs_before = w.forecast.next_job;
        for _ in 0..SLOTS_PER_DAY {
            let c0 = cpu_ns().unwrap_or(0);
            engine::step(&mut w);
            let c1 = cpu_ns().unwrap_or(0);
            main += c1 - c0;
            let pending = forecast::pending(&w);
            if pending.is_empty() { continue; }
            // As `compute_inline`: the town's records are set aside, not copied into every fork.
            let chronicle = std::mem::take(&mut w.chronicle);
            let history = std::mem::take(&mut w.history);
            let diaries: Vec<_> = w.persons.iter_mut().map(|p| std::mem::take(&mut p.diary)).collect();
            let snaps = std::mem::take(&mut w.forecast.snaps);
            let c2 = cpu_ns().unwrap_or(0);
            for (id, _) in pending {
                let bases = w.forecast.base.len();
                let f = forecast::compute_keeping(&mut w, id).unwrap_or_default();
                forks += 1 + (w.forecast.base.len() - bases) as u32;
                forecast::deliver(&mut w, id, f);
            }
            fc += cpu_ns().unwrap_or(0) - c2;
            w.forecast.snaps = snaps;
            w.chronicle = chronicle;
            w.history = history;
            for (p, d) in w.persons.iter_mut().zip(diaries) { p.diary = d; }
        }
        for j in w.forecast.jobs.iter().filter(|j| j.id.0 >= jobs_before) {
            kinds[match j.change { Change::Enact(_) => 0, Change::Repeal(_) => 1, Change::Seat(..) => 2, Change::Many(_) => 3 }] += 1;
        }
        // What one fork copies: the world without its records.
        let chronicle = std::mem::take(&mut w.chronicle);
        let history = std::mem::take(&mut w.history);
        let c0 = cpu_ns().unwrap_or(0);
        let copy = w.clone();
        let clone_ms = (cpu_ns().unwrap_or(0) - c0) as f64 / 1e6;
        drop(copy);
        w.chronicle = chronicle;
        w.history = history;
        main_all += main;
        fc_all += fc;
        let open = w.polity.bills.iter().filter(|b| !matches!(b.state, society::polity::BillState::Passed | society::polity::BillState::Failed { .. })).count();
        let today = w.day() - 1;
        let (pf, pn) = w.politics.platforms.iter().filter(|x| x.day == today && x.proposal.is_some()).fold((0, 0), |(a, b), x| if x.job.is_some() { (a + 1, b) } else { (a, b + 1) });
        let t = &w.politics.tally;
        let tally = format!("drafts {} forecast {} introduced {} nothing {}; platforms {pf}+{pn}", t.drafts_begun - tally0.0, t.forecasts_asked - tally0.1, t.introduced + t.repeals_introduced - tally0.2, t.nothing_worth_it - tally0.3);
        tally0 = (t.drafts_begun, t.forecasts_asked, t.introduced + t.repeals_introduced, t.nothing_worth_it);
        println!("{day:>4} {:>8.1} {:>9.1} {forks:>5} {:>7.1} {:>5} {:>17} {clone_ms:>7.2} {:>8} {:>6} {:>6}  {tally}", main as f64 / 1e6, fc as f64 / 1e6, if forks > 0 { fc as f64 / 1e6 / forks as f64 } else { 0.0 }, w.forecast.next_job - jobs_before, format!("{}/{}/{}/{}", kinds[0], kinds[1], kinds[2], kinds[3]), w.statutes.len(), open, w.present().len());
    }
    let t = &w.politics.tally;
    println!("tally: drafts begun {}, forecasts asked {}, introduced {}, repeals introduced {}, refused {}, nothing worth it {}, stood {}", t.drafts_begun, t.forecasts_asked, t.introduced, t.repeals_introduced, t.refused, t.nothing_worth_it, t.stood);
    let n = w.present().len().max(1) as f64;
    println!("{days} days: main {:.1} s, forecasts {:.1} s; {:.0} us per person-day in all", main_all as f64 / 1e9, fc_all as f64 / 1e9, (main_all + fc_all) as f64 / 1e3 / days as f64 / n);
}

/// `forkday seed population warm [council] [real]`: run `warm` days (forecasts answered with nothing unless `real`),
/// then a day of the town and a forecast with a horizon of three days of a change that does nothing, each timed
/// (for a profiler: `forecast_from` holds the forecast, `engine::run_days` the town's day).
fn forkday(args: &[String]) {
    use society::forecast::{self, Change};
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, population, warm) = (arg(0, 1), arg(1, 600) as u32, arg(2, 3) as u32);
    let mut w = found_town(seed, population);
    if args.iter().any(|a| a == "council") { self_government(&mut w); }
    let real = args.iter().any(|a| a == "real");
    if !real { forecast::set_hosted(&mut w, true); }
    for _ in 0..warm * SLOTS_PER_DAY {
        engine::step(&mut w);
        if !real { for (id, _) in forecast::pending(&w) { forecast::deliver(&mut w, id, forecast::Forecast::default()); } }
    }
    // (Not inlined: a profiler can count this day alone, `--toggle-collect='run::forkday::forkday_day'`.)
    #[inline(never)]
    fn forkday_day(w: &mut World) { engine::run_days(w, 1); }
    let c0 = cpu_ns().unwrap_or(0);
    forkday_day(&mut w);
    let c1 = cpu_ns().unwrap_or(0);
    if !real { for (id, _) in forecast::pending(&w) { forecast::deliver(&mut w, id, forecast::Forecast::default()); } }
    w.settings.forecast = ForecastMode::Fork { horizon_days: 3, samples: 1 };
    let f = forecast::now(&w, &Change::Many(Vec::new()));
    let c2 = cpu_ns().unwrap_or(0);
    println!("{}: day {}, {} people, {} statutes; a day {:.1} ms, two forks of three days {:.1} ms ({:.1} ms a fork-day); mean {:+.4}",
        w.town_name, w.day(), w.present().len(), w.statutes.len(), (c1 - c0) as f64 / 1e6, (c2 - c1) as f64 / 1e6, (c2 - c1) as f64 / 6e6, f.summary.mean_delta);
}

/// `draftacc seed population drafters [council] days...`: at each of the given days (reached with forecasts answered
/// with nothing), some adults sit down to draft, and what they would introduce is decided as the town decides it
/// (each finalist forecast) and in cheaper ways, to see how often the cheaper ways come to the same.
fn draftacc(args: &[String]) {
    use society::forecast;
    use society::gov::politics::{bother, care_set, change_of, reading, shortlist};
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, population, k) = (arg(0, 1), arg(1, 600) as u32, arg(2, 8) as usize);
    let mut w = found_town(seed, population);
    if args.iter().any(|a| a == "council") { self_government(&mut w); }
    let days: Vec<i32> = args.iter().skip(3).filter_map(|s| s.parse().ok()).collect();
    forecast::set_hosted(&mut w, true);
    let names = ["forecast, other luck", "horizon 7", "horizon 10", "first finalist only", "first forecast, second first-order", "first-order only"];
    let mut agree = vec![0u32; names.len()];
    let mut introduced = vec![0u32; names.len() + 1];
    let mut cases = 0u32;
    let pick = |r: &[Option<f32>], least: f32| -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for (i, v) in r.iter().enumerate() { if let Some(v) = v { if *v > least && best.is_none_or(|(_, b)| *v > b) { best = Some((i, *v)); } } }
        best.map(|b| b.0)
    };
    for day in days {
        while w.day() < day {
            engine::step(&mut w);
            for (id, _) in forecast::pending(&w) { forecast::deliver(&mut w, id, forecast::Forecast::default()); }
        }
        let town = w.polity.town;
        let mut other = w.clone();
        other.seed ^= 0x5EED_0F_07E5;
        let with = |h: u32| { let mut v = w.clone(); v.settings.forecast = match v.settings.forecast { ForecastMode::Blend { samples, .. } => ForecastMode::Blend { horizon_days: h, samples }, m => m }; v };
        let (h7, h10) = (with(7), with(10));
        let n = w.persons.len() as u64;
        let mut found = 0;
        for i in 0..n * 4 {
            if found >= k { break; }
            let p = PersonId(((i * 7919 + seed + day as u64 * 31) % n) as u32);
            if !w.persons[p.ix()].present || !w.is_adult(p) { continue; }
            let constitutional = society::gov::can_propose(&w, society::polity::Actor::Person(p), town, true);
            let list = shortlist(&w, p, town, true, constitutional);
            if list.is_empty() { continue; }
            found += 1;
            cases += 1;
            let care = care_set(&w, p);
            let least = bother(&w, p);
            let read = |v: &World, w: &mut World, pr| { let f = forecast::now(v, &change_of(pr)); reading(w, p, &care, pr, Some(&f)) };
            let r_ref: Vec<Option<f32>> = list.iter().map(|pr| Some(read(&w.clone(), &mut w, pr))).collect();
            let r_other: Vec<Option<f32>> = list.iter().map(|pr| Some(read(&other, &mut w, pr))).collect();
            let r_h7: Vec<Option<f32>> = list.iter().map(|pr| Some(read(&h7, &mut w, pr))).collect();
            let r_h10: Vec<Option<f32>> = list.iter().map(|pr| Some(read(&h10, &mut w, pr))).collect();
            let r_fo: Vec<Option<f32>> = list.iter().map(|pr| Some(reading(&mut w, p, &care, pr, None))).collect();
            let r_one: Vec<Option<f32>> = (0..list.len()).map(|i| if i == 0 { r_ref[0] } else { None }).collect();
            let r_mix: Vec<Option<f32>> = (0..list.len()).map(|i| if i == 0 { r_ref[0] } else { r_fo[i] }).collect();
            let reference = pick(&r_ref, least);
            let picks = [pick(&r_other, least), pick(&r_h7, least), pick(&r_h10, least), pick(&r_one, least), pick(&r_mix, least), pick(&r_fo, least)];
            if reference.is_some() { introduced[0] += 1; }
            for (j, x) in picks.iter().enumerate() { if *x == reference { agree[j] += 1; } if x.is_some() { introduced[j + 1] += 1; } }
            let show = |r: &[Option<f32>]| r.iter().map(|x| x.map(|v| format!("{v:+.4}")).unwrap_or("-".into())).collect::<Vec<_>>().join(" ");
            println!("day {day} {:?} (bother {least:.4}): {} finalists; forecast [{}] other [{}] h7 [{}] h10 [{}] first-order [{}] -> {:?} / {:?}", w.persons[p.ix()].name, list.len(), show(&r_ref), show(&r_other), show(&r_h7), show(&r_h10), show(&r_fo), reference, picks);
        }
    }
    println!("{cases} drafters; the town's way introduces {}", introduced[0]);
    for (j, name) in names.iter().enumerate() { println!("  {name:<36} same choice {}/{cases} ({:.0}%), introduces {}", agree[j], 100.0 * agree[j] as f32 / cases.max(1) as f32, introduced[j + 1]); }
}

/// `platacc seed population candidates voters [council] days...`: some adults' platforms, each read by some voters
/// by its forecast, by a forecast with other luck, and by first reckoning; how often two platforms are put in the
/// same order by each (a voter's reading counts as in `rate_candidate`: ten times, within half again of one).
fn platacc(args: &[String]) {
    use society::forecast;
    use society::gov::politics::{care_set, change_of, platform, reading};
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, population, k, m) = (arg(0, 1), arg(1, 600) as u32, arg(2, 8) as usize, arg(3, 60) as usize);
    let mut w = found_town(seed, population);
    if args.iter().any(|a| a == "council") { self_government(&mut w); }
    let days: Vec<i32> = args.iter().skip(4).filter_map(|s| s.parse().ok()).collect();
    forecast::set_hosted(&mut w, true);
    let (mut pairs, mut same_other, mut same_first, mut same_mixed) = (0u32, 0u32, 0u32, 0u32);
    let (mut sign_n, mut sign_other, mut sign_first) = (0u32, 0u32, 0u32);
    for day in days {
        while w.day() < day {
            engine::step(&mut w);
            for (id, _) in forecast::pending(&w) { forecast::deliver(&mut w, id, forecast::Forecast::default()); }
        }
        let town = w.polity.town;
        let mut other = w.clone();
        other.seed ^= 0x5EED_0F_07E5;
        let n = w.persons.len() as u64;
        let mut plats = Vec::new();
        for i in 0..n * 4 {
            if plats.len() >= k { break; }
            let p = PersonId(((i * 7919 + seed + day as u64 * 31) % n) as u32);
            if !w.persons[p.ix()].present || !w.is_adult(p) { continue; }
            if let Some((pr, _)) = platform(&w, p, town, true, false) {
                let c = change_of(&pr);
                let f = forecast::now(&w, &c);
                let g = forecast::now(&other, &c);
                plats.push((pr, f, g));
            }
        }
        let voters: Vec<PersonId> = (0..n * 4).map(|i| PersonId(((i * 104_729 + 17 + day as u64) % n) as u32)).filter(|p| w.persons[p.ix()].present && w.is_adult(*p)).take(m).collect();
        for v in voters {
            let mut care = care_set(&w, v);
            care.sort_by(|a, b| b.1.total_cmp(&a.1));
            care.truncate(4);
            let score = |x: f32| (x * 10.0).clamp(-1.5, 1.5);
            let rf: Vec<f32> = plats.iter().map(|(pr, f, _)| score(reading(&mut w, v, &care, pr, Some(f)))).collect();
            let ro: Vec<f32> = plats.iter().map(|(pr, _, g)| score(reading(&mut w, v, &care, pr, Some(g)))).collect();
            let r1: Vec<f32> = plats.iter().map(|(pr, ..)| score(reading(&mut w, v, &care, pr, None))).collect();
            // The day's budget lets the first half be forecast; the rest are read by first reckoning.
            let half = plats.len() / 2;
            let rm: Vec<f32> = (0..plats.len()).map(|i| if i < half { rf[i] } else { r1[i] }).collect();
            for i in 0..plats.len() {
                if rf[i].abs() > 0.05 { sign_n += 1; if (ro[i] > 0.0) == (rf[i] > 0.0) { sign_other += 1; } if (r1[i] > 0.0) == (rf[i] > 0.0) { sign_first += 1; } }
                for j in i + 1..plats.len() {
                    if (rf[i] - rf[j]).abs() < 0.05 { continue; }
                    pairs += 1;
                    let o = rf[i] > rf[j];
                    if (ro[i] > ro[j]) == o { same_other += 1; }
                    if (r1[i] > r1[j]) == o { same_first += 1; }
                    if (rm[i] > rm[j]) == o { same_mixed += 1; }
                }
            }
        }
        println!("day {day}: {} platforms", plats.len());
    }
    let pc = |a: u32, b: u32| 100.0 * a as f32 / b.max(1) as f32;
    println!("pairs of platforms a voter tells apart by their forecasts: {pairs}");
    println!("  same order by a forecast with other luck: {:.0}%", pc(same_other, pairs));
    println!("  same order by first reckoning: {:.0}%", pc(same_first, pairs));
    println!("  same order with half forecast, half by first reckoning: {:.0}%", pc(same_mixed, pairs));
    println!("readings for or against ({sign_n}): same side with other luck {:.0}%, by first reckoning {:.0}%", pc(sign_other, sign_n), pc(sign_first, sign_n));
}

/// `run health [days] [population] [seed ...]`: the acceptance test, a table a seed and its verdict.
fn health(args: &[String]) {
    use society::health;
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (days, population) = (arg(0, 280) as u32, arg(1, 600) as u32);
    // `--town reference`: the reference codex's town (`codex::reference`) on each seed's land and people.
    // `--lucks n`: each town lived n times over, with lucks 1..n (`health::run_town`), three at a time.
    let opt = |k: &str| args.windows(2).find(|x| x[0] == k).map(|x| x[1].clone());
    let reference = opt("--town").is_some_and(|t| t == "reference");
    // `--bare shut|broke`: the town stripped of capital at the founding (`health::strip`).
    let bare = opt("--bare");
    let bare = &bare;
    let lucks: Vec<Option<u64>> = match opt("--lucks").and_then(|n| n.parse::<u64>().ok()) { Some(n) => (1..=n).map(Some).collect(), None => vec![std::env::var("HEALTH_LUCK").ok().and_then(|s| s.parse().ok())] };
    let mut seeds: Vec<u64> = args.iter().skip(2).take_while(|s| !s.starts_with("--")).filter_map(|s| s.parse().ok()).collect();
    if seeds.is_empty() { seeds = if reference { vec![1] } else { vec![1, 4, 7] }; }
    let started = Instant::now();
    let runs: Vec<(u64, Option<u64>)> = seeds.iter().flat_map(|&s| lucks.iter().map(move |&l| (s, l))).collect();
    let mut results: Vec<(u64, Vec<health::Year>, f64)> = Vec::new();
    for chunk in runs.chunks(3) {
        results.extend(std::thread::scope(|sc| {
            let hs: Vec<_> = chunk.iter().map(|&(seed, luck)| sc.spawn(move || {
                let t = Instant::now();
                let mut w = health::found(seed, population, reference);
                if let Some(b) = &bare { health::strip(&mut w, b); }
                w.ledger.on = show("money");
                let years = health::run_town(w, luck, days, |y| eprintln!("seed {seed} luck {luck:?} {}", health::line(y)));
                (seed, years, t.elapsed().as_secs_f64())
            })).collect();
            hs.into_iter().map(|h| h.join().expect("a town")).collect::<Vec<_>>()
        }));
    }
    let mut passed = 0;
    let mut tot = (0.0f32, 0.0f32, 0u32, 0u32, 0.0f32, 0.0f32);
    let mut lv = (0.0f32, 0.0f32);
    for (i, (seed, years, _)) in results.iter().enumerate() {
        let (fe, fl, hu, pop, pe, pl, fall) = health::summary(years);
        let seed = match runs[i].1 { Some(l) if lucks.len() > 1 => format!("{seed} luck {l}"), _ => seed.to_string() };
        let (le, ll) = health::level_summary(years);
        let ok = health::verdict(years, population).is_empty() as u8;
        // (And the verdict were fed read by the level of sustenance.)
        let lok = health::verdict(&years.iter().map(|y| health::Year { fed: y.level, ..y.clone() }).collect::<Vec<_>>(), population).is_empty() as u8;
        let (p0, ex, carry) = (years.first().map_or(0, |y| y.pop0), years.iter().map(|y| y.exposure).sum::<u32>(), years.last().map_or(0.0, |y| y.carry));
        let born: u32 = years.iter().map(|y| y.births).sum();
        println!("SUMMARY seed {seed}: fed y1 {fe:.3} y3+ {fl:.3} hunger {hu} pop {pop} p/be y1 {pe:.2} y3+ {pl:.2} fell {fall} level y1 {le:.3} y3+ {ll:.3} pass {ok} lpass {lok} pop0 {p0} born {born} exposure {ex} carry {carry:.0}");
        for f in health::verdict(years, population).iter().take(3) { eprintln!("  fail {seed}: {f}"); }
        tot.0 += fe; tot.1 += fl; tot.2 += hu; tot.3 += pop; tot.4 += pe; tot.5 += pl; lv.0 += le; lv.1 += ll;
    }
    let n = results.len().max(1) as f32;
    println!("SUMMARY all: fed y1 {:.3} y3+ {:.3} hunger {} pop {} p/be y1 {:.2} y3+ {:.2} level y1 {:.3} y3+ {:.3}", tot.0 / n, tot.1 / n, tot.2, tot.3, tot.4 / n, tot.5 / n, lv.0 / n, lv.1 / n);
    if std::env::var("HEALTH_QUIET").is_ok() { return; }
    for (i, (seed, years, secs)) in results.iter().enumerate() {
        let seed = match runs[i].1 { Some(l) if lucks.len() > 1 => format!("{seed} luck {l}"), _ => seed.to_string() };
        println!("seed {seed} ({population} people, {days} days, {secs:.0} s)\n{}", health::header());
        for y in years { println!("{}", health::line(y)); }
        // `--show capacity`: the food-making capacity table besides.
        if show("capacity") {
            println!("food-making capacity, seed {seed}\n{}", health::capacity_header());
            for y in years { println!("{}", health::capacity_line(y)); }
        }
        if show("money") { money_table(years); }
        // `--show roof`: who was without a lasting roof and why, a line a year (people a day; causes as shares of
        // the roofless; the stock a day).
        if show("roof") {
            println!("roof, seed {seed}\n  year {}", health::ROOF_COLS.iter().map(|c| format!("{c:>9}")).collect::<String>());
            for y in years {
                let (d, r) = (society::types::DAYS_PER_YEAR as f32, y.roof[1].max(1.0));
                let cells: String = y.roof.iter().enumerate().map(|(k, v)| match k { 0 | 1 | 16..=19 | 21 => format!("{:>8.1}", v / d), 20 => format!("{v:>8.0}"), _ => format!("{:>8.2}", v / r) }).collect();
                println!("  {:>4} {cells}", y.year);
            }
        }
        // `--show unfed`: who went unfed, by band, in shares of the band's unfed person-days; and (band "all") the
        // same circumstances over everyone, in shares of all person-days, to set them against.
        if show("unfed") {
            println!("unfed, seed {seed}: per band, people and unfed a day, then each cause as a share of the unfed (fed:ate as a share of the fed; for all, of everyone)\n  year band {}", health::UNFED_COLS.iter().map(|c| format!("{c:>9}")).collect::<String>());
            for y in years { for (b, row) in y.unfed.iter().enumerate() {
                let (n, u) = (row[0].max(1) as f32, if b == 2 { row[0] } else { row[1] }.max(1) as f32);
                let (fed, f0) = ((row[0] - row[1]).max(1) as f32, health::UNFED_COLS.len() - 4);
                let cells: String = row.iter().enumerate().map(|(k, v)| match k { 0 | 1 => format!("{:>9.1}", *v as f32 / society::types::DAYS_PER_YEAR as f32), k if k >= f0 => format!("{:>9.2}", *v as f32 / fed), _ => format!("{:>9.2}", *v as f32 / u) }).collect();
                println!("  {:>4} {:>4} {cells}   unfed share {:.3}", y.year, ["<4d", "4d+", "all"][b], row[1] as f32 / n);
            } }
        }
        // `--show fed`: fed by what was eaten against fed by the level of sustenance, in shares of person-days.
        if show("fed") {
            println!("fed by eating vs by level, seed {seed}: year, unfed by both, by level only, by eating only, fed by both");
            for y in years { let t = y.cross.iter().sum::<u32>().max(1) as f32; println!("  {:>4} {}", y.year, y.cross.iter().map(|c| format!("{:>7.3}", *c as f32 / t)).collect::<String>()); }
        }
        let fails = health::verdict(years, population);
        if fails.is_empty() { passed += 1; println!("PASS"); } else { println!("FAIL\n  {}", fails.join("\n  ")); }
    }
    println!("{passed} of {} seeds pass ({:.0} s)", results.len(), started.elapsed().as_secs_f64());
}

/// `--show lean` on `calib`: see the call. Each crop: a good some recipe with seasons makes as its principal
/// output, that keeps (perishes under a tenth a night) and that a line making food works up (or that is eaten).
/// Quantities are in days of the full-use draw of the lines in town that work it up (their stations at the
/// customary hours); `acc` gathers the means by crop and season.
fn lean_day(w: &World, day: u32, acc: &mut Vec<(String, usize, [f32; 11])>) {
    use society::economy::{book, manage};
    let c = &w.codex;
    let food = society::worldgen::plan::food_chain(c);
    let season = c.season_on((day - 1) % DAYS_PER_YEAR).ix();
    // Each recipe making what some way of eating takes, worked in town: its batches against full use, hands at
    // work, and each input's stock at its firms in days of full use.
    let eaten = society::health::food_goods(w);
    for r in c.recipes.iter().filter(|r| r.outputs.first().is_some_and(|o| eaten[o.0.ix()]) && !r.inputs.is_empty()) {
        let (mut full, mut batches, mut hands, mut st, mut pace) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let mut stock = vec![0.0f32; r.inputs.len()];
        for f in w.firms.iter().filter(|f| f.open) {
            for l in f.lines.iter().filter(|l| l.recipe == r.id) {
                let (all, _) = book::batch_hours(r);
                full += ((l.stations as f32 * book::hours_a_day(&book::standard_terms(w, r, None)) - r.overhead_hours).max(0.0)) / all;
                let lb = f.ext.lines.iter().find(|b| b.recipe == l.recipe && b.site == l.site);
                batches += lb.map(|b| b.batches.iter().zip(b.batch_day.iter()).filter(|(_, d)| **d == w.day() - 1).map(|(x, _)| *x).sum::<f32>()).unwrap_or(0.0);
                st += l.stations as f32;
                let s = r.labour[0].0;
                hands += f.staff.iter().filter(|p| w.persons[p.ix()].jobs.iter().any(|e| e.firm == f.id && e.skill == s && e.terms.works_on(w.day() - 1))).count() as f32;
                for (k, (g, _)) in r.inputs.iter().enumerate() { stock[k] += f.has(*g); }
                let cover = r.tools.iter().map(|(g, q)| f.has(*g) / (q * l.stations.max(1) as f32).max(1e-6)).fold(1.0f32, f32::min);
                pace += l.stations as f32 * (0.3 + 0.7 * cover.clamp(0.0, 1.0));
            }
        }
        if st <= 0.0 { continue; }
        let ins: Vec<String> = r.inputs.iter().enumerate().map(|(k, (g, q))| format!("{} {:.1}", c.good(*g).name, stock[k] / (full * q * c.thrift(r.id, *g)).max(1e-3))).collect();
        println!("  dish day {day} {}: {} batches {:.2} of full ({full:.1}), hands at work {hands:.0} of {st:.0} stations, tools' pace {:.2}; inputs in days {}; price {:.2}", c.seasons[season].name, r.name, batches / full.max(1e-3), pace / st, ins.join(", "), w.stats.price.get(r.outputs[0].0.ix()).copied().unwrap_or(0.0));
    }
    for g in 0..c.goods.len() {
        let gid = GoodId(g as u16);
        if !food[g] || c.goods[g].perish >= 0.1 { continue; }
        let seasonal = c.recipes.iter().any(|r| c.recipe_known(r.id) && r.outputs.first().is_some_and(|o| o.0 == gid) && r.season.len() == c.seasons.len() && r.season.iter().cloned().fold(0.0f32, f32::max) > 1.5 * r.season.iter().cloned().fold(f32::INFINITY, f32::min).max(1e-3));
        if !seasonal { continue; }
        let (mut made, mut store, mut rel, mut sold, mut exp, mut users, mut draw, mut batches, mut full, mut hands, mut st) = (0.0f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        let (mut wu_hands, mut wu_st, mut wu_in) = (0.0f32, 0.0f32, 0.0f32);
        for f in w.firms.iter().filter(|f| f.open) {
            let makes = f.lines.iter().any(|l| c.recipe(l.recipe).outputs.first().is_some_and(|o| o.0 == gid));
            if makes {
                let b = f.ext.good_ref(gid).cloned().unwrap_or_default();
                for l in f.lines.iter().filter(|l| c.recipe(l.recipe).outputs.first().is_some_and(|o| o.0 == gid)) {
                    let r = c.recipe(l.recipe);
                    let lb = f.ext.lines.iter().find(|b| b.recipe == l.recipe && b.site == l.site);
                    let n: f32 = lb.map(|b| b.batches.iter().zip(b.batch_day.iter()).filter(|(_, d)| **d == w.day() - 1).map(|(x, _)| *x).sum::<f32>()).unwrap_or(0.0);
                    made += n * book::yield_per_batch(w, r, book::season_on(w, r, (day - 1) % DAYS_PER_YEAR));
                }
                let _ = &b;
                store += f.has(gid);
                rel += manage::carry_rate(w, f, gid).unwrap_or(f.has(gid));
                sold += f.sold_yesterday.iter().find(|(x, _)| *x == gid).map(|(_, q)| *q).unwrap_or(0.0);
                exp += b.exported;
                for l in f.lines.iter().filter(|l| c.recipe(l.recipe).outputs.first().is_some_and(|o| o.0 == gid)) {
                    let s = c.recipe(l.recipe).labour[0].0;
                    st += l.stations as f32;
                    hands += f.staff.iter().filter(|p| w.persons[p.ix()].jobs.iter().any(|e| e.firm == f.id && e.skill == s && e.terms.works_on(w.day() - 1))).count() as f32;
                }
            }
            for l in &f.lines {
                let r = c.recipe(l.recipe);
                let Some((_, q)) = r.inputs.iter().find(|(x, _)| *x == gid) else { continue };
                let (all, _) = book::batch_hours(r);
                let per_day = ((l.stations as f32 * book::hours_a_day(&book::standard_terms(w, r, None)) - r.overhead_hours).max(0.0)) / all;
                draw += per_day * q * c.thrift(r.id, gid);
                full += per_day;
                let lb = f.ext.lines.iter().find(|b| b.recipe == l.recipe && b.site == l.site);
                batches += lb.map(|b| b.batches.iter().zip(b.batch_day.iter()).filter(|(_, d)| **d == w.day() - 1).map(|(x, _)| *x).sum::<f32>()).unwrap_or(0.0);
                users += f.has(gid);
                let s = r.labour[0].0;
                wu_hands += f.staff.iter().filter(|p| w.persons[p.ix()].jobs.iter().any(|e| e.firm == f.id && e.skill == s && e.terms.works_on(w.day() - 1))).count() as f32;
                wu_st += l.stations as f32;
                // Batches the inputs in stock now would make, against a day at full use.
                let can = r.inputs.iter().map(|(x, q)| f.has(*x) / (q * c.thrift(r.id, *x)).max(1e-6)).fold(f32::INFINITY, f32::min);
                wu_in += can.min(10.0 * per_day.max(1e-3)) / per_day.max(1e-3) * per_day;
            }
        }
        if draw <= 0.0 { continue; }
        let larder: f32 = w.households.iter().map(|h| h.has(gid)).sum();
        let d = draw.max(1e-3);
        let v = [made / d, store / d, rel / d, sold / d, exp / d, users / d, larder / d, store * c.goods[g].perish / d, batches / full.max(1e-3), hands / st.max(1.0), 1.0];
        println!("  lean day {day} {} {}: made {:.2} store {:.2} rel {:.2} sold {:.2} exp {:.2} users {:.2} larder {:.2} spoil {:.3} | workup {:.2} of full ({full:.1} batches) | work-up hands {wu_hands:.0} of {wu_st:.0} stations, inputs in stock for {:.2} days | makers' hands {hands:.0} of {st:.0} | price {:.2}", c.seasons[season].name, c.goods[g].name, v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8], wu_in / full.max(1e-3), w.stats.price.get(g).copied().unwrap_or(0.0));
        match acc.iter_mut().find(|(n, s, _)| *n == c.goods[g].name && *s == season) {
            Some((_, _, a)) => for k in 0..11 { a[k] += v[k]; },
            None => acc.push((c.goods[g].name.clone(), season, v)),
        }
    }
}

/// `run agencies [seed] [days] [population] [every]`: the founding agencies as they go - staff against the
/// mandate, places wanted and the wage offered, their till, what the treasury granted and what they paid out in
/// wages a day (means over the stretch), and the treasury.
fn agencies_probe(args: &[String]) {
    let arg = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, days, population, every) = (arg(0, 2), arg(1, 280) as u32, arg(2, 600) as u32, arg(3, 28).max(1) as u32);
    let mut w = found_town(seed, population);
    let n = w.polity.agencies.len();
    let (mut grant, mut wages, mut revenue) = (vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n]);
    for day in 1..=days {
        engine::run_days(&mut w, 1);
        for (i, a) in w.polity.agencies.iter().enumerate() { let f = &w.firms[a.firm.ix()]; grant[i] += f.yesterday.grant; wages[i] += f.yesterday.wages; revenue[i] += f.yesterday.revenue; }
        if day % every != 0 { continue; }
        let t: f32 = w.polity.jurisdictions.iter().map(|j| j.treasury).sum();
        println!("day {day} treasury {t:.0} median wage {:.2}", w.stats.median_wage);
        for (i, a) in w.polity.agencies.iter().enumerate() {
            let f = &w.firms[a.firm.ix()];
            let offers: Vec<String> = f.wage.iter().map(|(s, x)| format!("{}:{:.2}", s.0, x)).collect();
            let jobs: Vec<String> = f.staff.iter().flat_map(|p| w.persons[p.ix()].jobs.iter().filter(|e| e.firm == a.firm).map(|e| format!("{:.2}/{:.0}h", e.wage, e.terms.hours_per_week()))).collect();
            let k = every as f32;
            let sites: Vec<String> = f.sites.iter().map(|b| format!("{} cond {:.2} standing {}", w.codex.building(w.buildings[b.ix()].kind).name, w.buildings[b.ix()].condition, w.buildings[b.ix()].standing)).collect();
            println!("  sites {sites:?}");
            println!("  {} open {} staff {}/{} wanted {:?} offers {:?} jobs {:?} till {:.0} budget {:.1} granted {:.1} wages {:.1} revenue {:.1} a day", a.def.name, f.open, f.staff.len(), a.def.staff, f.wanted, offers, jobs, f.cash, a.def.budget, grant[i] / k, wages[i] / k, revenue[i] / k);
            grant[i] = 0.0; wages[i] = 0.0; revenue[i] = 0.0;
        }
    }
}

/// `run npu [seed] [population] [days] [mint_day] [mint_x] [--town reference]`: a town lived day by day, each
/// day what the futures say things are worth to a middling adult (utility per unit, and per what a unit costs),
/// the time each day takes, and - from `mint_day` - every household's coin multiplied by `mint_x` (by the mint).
/// `run why <seed> <population> <day> <hour> <person…>`: what each person weighs at that moment, best first.
fn why(args: &[String]) {
    let arg = |i: usize, default: f64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, population, day, hour) = (arg(0, 1.0) as u64, arg(1, 120.0) as u32, arg(2, 4.0) as u32, arg(3, 12.0) as f32);
    let mut w = found_town(seed, population);
    let target = day * SLOTS_PER_DAY + (hour * SLOTS_PER_HOUR as f32) as u32;
    // WHY_TRACE=<day>: from that day, each hour, where each listed person stands and what they do.
    let trace: Option<u32> = std::env::var("WHY_TRACE").ok().and_then(|s| s.parse().ok());
    let who: Vec<PersonId> = args.iter().skip(4).filter_map(|s| s.parse().ok()).map(PersonId).collect();
    while w.slot < target {
        engine::step(&mut w);
        if trace.is_some_and(|d| w.day() >= d as i32) && w.slot % SLOTS_PER_HOUR == 0 {
            for p in &who {
                let per = &w.persons[p.ix()];
                if !per.alive { continue; }
                let hh = &w.households[per.household.ix()];
                let food: Vec<String> = (0..w.codex.goods.len()).map(|g| GoodId(g as u16)).filter(|g| hh.has(*g) > 0.05 && society::npu::use_value(&w, *p, *g) > 0.0)
                    .map(|g| format!("{} {:.1} u{:.1e} mv{:.1e}", w.codex.good(g).name, hh.has(g), society::npu::use_value(&w, *p, g), society::npu::mv(&w, *p, society::npu::Kind::Good(g), 0.0))).collect();
                println!("t d{} h{:02} #{} {:?} sus {:.0} hea {:.0} rest {:.0} band {} res {:.0} at {} | {}", w.day(), w.hour(), p.0, per.activity, life::want_now(&w, *p, Want::Sustenance), life::want_now(&w, *p, Want::Health), life::want_now(&w, *p, Want::Rest), society::demography::body::band(&w, *p), society::demography::body::reserve(&w, *p), w.place(per.loc).name, food.join(", "));
            }
        }
    }
    for p in args.iter().skip(4).filter_map(|s| s.parse().ok()).map(PersonId) {
        let hh = &w.households[w.persons[p.ix()].household.ix()];
        let held: Vec<(String, f32)> = (0..w.codex.goods.len()).filter(|g| hh.has(GoodId(*g as u16)) > 0.05).map(|g| (w.codex.goods[g].name.clone(), hh.has(GoodId(g as u16)))).collect();
        let lv: Vec<String> = ALL_WANTS.iter().map(|k| format!("{} {:.0}", k.name(), life::want_now(&w, p, *k))).collect();
        println!("== {} ({:?}{}) {}; household of {}, holds {:?}", p.0, w.persons[p.ix()].activity, if w.persons[p.ix()].alive { if w.persons[p.ix()].present { "" } else { ", away" } } else { ", dead" }, lv.join(" "), hh.members.len(), held);
        println!("{}", life::explain(&mut w, p));
        let u: Vec<String> = (0..w.codex.goods.len()).map(|g| GoodId(g as u16)).filter(|g| society::npu::use_value(&w, p, *g) > 0.0).map(|g| format!("{} u {:.1e} mv {:.1e}", w.codex.good(g).name, society::npu::use_value(&w, p, g), society::npu::mv(&w, p, society::npu::Kind::Good(g), 0.0))).collect();
        println!("    goods: {}", u.join("; "));
        let all = society::npu::use_values(&w, p);
        let raw: Vec<String> = all.iter().enumerate().filter(|(_, x)| x.iter().any(|y| y.0 != 0.0 || y.1 != 0.0)).map(|(g, x)| format!("{} {:?}", w.codex.goods[g].name, x.iter().map(|y| (format!("{:.1e}", y.0), format!("{:.2}", y.1))).collect::<Vec<_>>())).collect();
        println!("    uses: {}; age {:.0}; home {:?}", raw.join("; "), w.persons[p.ix()].age_on(w.day()), w.home_of(p));
        let hour = society::npu::slot_worth(&w, p) * SLOTS_PER_HOUR as f32;
        let mv = |g: GoodId| society::npu::mv(&w, p, society::npu::Kind::Good(g), 0.0);
        let rs: Vec<String> = w.codex.recipes.iter().filter(|r| w.codex.recipe_known(r.id) && r.site.is_none()).filter_map(|r| {
            let (o, q) = *r.outputs.first()?;
            let (all, _) = society::economy::book::batch_hours(r);
            let inputs: f32 = r.inputs.iter().map(|(g, q)| q * mv(*g)).sum();
            Some(format!("{}: out {:.2e} inputs {:.2e} hours {:.1} x {:.2e}", r.name, q * mv(o), inputs, all / society::economy::produce::HOME_PACE, hour))
        }).collect();
        println!("    hour {:.2e} (free slot {:.2e} a slot); recipes at home: {}", hour, society::npu::free_slot(&w, p), rs.join("; "));
        {
            let hid = w.persons[p.ix()].household;
            if let Some(l) = w.expect.lean.get(hid.ix()) { println!("    lean: store {:.0} points in {:?}, {:.1} points a unit, {:.0} days ahead", l.store, l.good.map(|g| w.codex.good(g).name.clone()), l.points, l.ahead); }
        }
        if std::env::var("WHY_RECIPES").is_ok() {
            for r in w.codex.recipes.iter().filter(|r| w.codex.recipe_known(r.id)) {
                let f = |v: &[(GoodId, f32)]| v.iter().map(|(g, q)| format!("{q:.2} {}", w.codex.good(*g).name)).collect::<Vec<_>>().join(", ");
                println!("    recipe {}: {} -> {} (tools {}, site {:?})", r.name, f(&r.inputs), f(&r.outputs), f(&r.tools), r.site.map(|x| w.codex.resources[x.0.ix()].name.clone()));
            }
            for pr in w.codex.practices.iter().filter(|x| w.codex.practice_known(x.id) && (!x.inputs.is_empty() || !x.kit.is_empty())) {
                println!("    practice {}: {:?} kit {:?} yields {:?}", pr.name, pr.inputs.iter().map(|(g, q)| format!("{q:.2} {}", w.codex.good(*g).name)).collect::<Vec<_>>(), pr.kit.iter().map(|g| w.codex.good(*g).name.clone()).collect::<Vec<_>>(), pr.yields);
            }
        }
        if let Some(t) = w.life.hh.get(w.persons[p.ix()].household.ix()).and_then(|h| h.tend) {
            let held = w.households[w.persons[p.ix()].household.ix()].has(t.good);
            let per_unit = society::npu::worth(&w, p, society::npu::Holding::Good(t.good), t.want) / t.want.max(1e-6);
            println!("    tends {} for {} ({:.1} a stint, worth {:.2e} a slot): holds {:.1}, the next unit worth {:.2e}, a stint's worth {:.2e} a unit", w.codex.recipe(t.recipe).name, w.codex.good(t.good).name, t.want, t.worth, held, mv(t.good), per_unit);
        }
    }
}

/// The foragers' ways on a world's codex and the seasonal round they make: `forage <seed> [--town reference]`.
fn forage_report(args: &[String]) {
    use society::codex::bands;
    let seed: u64 = args.first().and_then(|s| s.parse().ok()).unwrap_or(1);
    let reference = args.windows(2).any(|x| x[0] == "--town" && x[1] == "reference");
    let c = if reference { let mut c = society::codex::reference::land(); bands::wild(&mut c); c } else { society::codex::gen::generate(seed, Default::default()) };
    for s in &c.seasons { println!("season {} days {}..{} harshness {:.2}", s.name, s.start, s.start + s.days, s.harshness); }
    let ws = bands::ways(&c);
    let kcal = bands::KCAL_A_DAY / c.want_fall[Want::Sustenance as usize];
    for (i, w) in ws.iter().enumerate() {
        let r = c.recipe(w.gather);
        let by: Vec<String> = c.seasons.iter().map(|s| format!("{:.0}", w.rate(r.season.get(s.id.ix()).copied().unwrap_or(1.0)) * kcal)).collect();
        println!("way {i}: {} [{}] -> {}{} eaten by {}: {:.1} pts/unit, perish {:.3}; kcal/h by season {} (mults {:?})", c.good(r.outputs[0].0).name, c.resources[w.res.ix()].name,
            w.steps.iter().map(|s| format!("{} -> ", c.recipe(*s).name)).collect::<String>(), c.good(w.eaten).name, c.practice(w.practice).name, w.points, w.perish, by.join("/"), r.season);
    }
    let h = bands::least_hours(&c);
    println!("least hours a head {:.2}; a worker {:.2} (ordinary {})", h, h / bands::WORKING_SHARE, bands::FORAGING_HOURS);
    let need = c.want_fall[Want::Sustenance as usize];
    let rd = bands::round(&c, &ws, need, bands::FORAGING_HOURS * bands::WORKING_SHARE);
    println!("round at ordinary hours: fed {}", rd.fed);
    for s in &c.seasons {
        let days = s.start as usize..(s.start + s.days) as usize;
        let n = s.days.max(1) as f32;
        let worked: f32 = rd.worked[days.clone()].iter().sum::<f32>() / n;
        let kept = rd.kept[s.start as usize].map(|k| c.good(ws[k].eaten).name.clone()).unwrap_or_default();
        println!("  {}: hours a head {:.2} (a worker {:.2}); store entering {:.1} days' need ({kept})", s.name, worked, worked / bands::WORKING_SHARE, rd.store[s.start as usize] / need);
    }
}

fn npu_report(args: &[String]) {
    use society::npu;
    let arg = |i: usize, default: f64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, population, days) = (arg(0, 1.0) as u64, arg(1, 120.0) as u32, arg(2, 14.0) as u32);
    let reference = args.windows(2).any(|x| x[0] == "--town" && x[1] == "reference");
    let t = Instant::now();
    let mut w = society::health::found(seed, population, reference);
    println!("founded in {:.0} ms; {} people", t.elapsed().as_secs_f64() * 1000.0, w.present().len());
    let t = Instant::now();
    npu::on_step(&mut w);
    println!("warm-up of {} looks: {:.0} ms", w.expect.looks, t.elapsed().as_secs_f64() * 1000.0);
    let food: Vec<GoodId> = society::health::food_points(&w).iter().enumerate().filter(|(_, p)| **p > 0.0).map(|(i, _)| GoodId(i as u16)).collect();
    for _ in 0..days {
        let t = Instant::now();
        engine::run_days(&mut w, 1);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let adults: Vec<PersonId> = w.present_adults();
        if adults.is_empty() { println!("nobody left"); return; }
        let p = adults[adults.len() / 2];
        let hh = w.persons[p.ix()].household;
        let persist = |k: Want| w.expect.carry.get(k as usize).map_or((0.0, 0), |x| (x[k as usize].0, x[k as usize].2));
        let mut line = format!("day {:>3} {:>6.0} ms  looks {}", w.day(), ms, w.expect.looks);
        for want in [Want::Sustenance, Want::Rest, Want::Diversion] {
            let (r, n) = persist(want);
            line += &format!("  {} pt {:.2e} (at {:.0}, lasts {:.2}/{n})", want.name(), npu::mv(&w, p, npu::Kind::Want(want), 0.0), life::want_now(&w, p, want), r);
        }
        line += &format!("\n    carry to health: {}", ALL_WANTS.iter().map(|k| format!("{} {:.3}", k.name(), w.expect.carry.get(*k as usize).map_or(0.0, |x| x[Want::Health as usize].0))).collect::<Vec<_>>().join(" "));
        line += &format!("\n    deaths averted a point (x1e6): {} reserve {:.2}/{}; to reserve: {}; reserve {:.0} wasted {:.3} life {:.1}",
            ALL_WANTS.iter().map(|k| format!("{} {}", k.name(), (0..society::demography::body::BANDS).map(|b| format!("{:.1}", w.expect.survive.get(*k as usize * society::demography::body::BANDS + b).map_or(0.0, |x| x.0 * 1e6))).collect::<Vec<_>>().join("/"))).collect::<Vec<_>>().join(" "),
            w.expect.survive.get(N_WANT * society::demography::body::BANDS + 3).map_or(0.0, |x| x.0 * 1e6), w.expect.survive.get(N_WANT * society::demography::body::BANDS + 3).map_or(0, |x| x.2),
            ALL_WANTS.iter().map(|k| format!("{} {:.3}", k.name(), w.expect.reserve.get(*k as usize).map_or(0.0, |x| x.0))).collect::<Vec<_>>().join(" "),
            society::demography::body::reserve(&w, p), w.persons[p.ix()].body.wasted, npu::life_worth(&w, p));
        println!("{line}");
        let mut d = String::from("    ");
        for g in &food {
            let held = w.households[hh.ix()].has(*g);
            if held <= 0.0 && npu::mv(&w, p, npu::Kind::Good(*g), 0.0) <= 0.0 { continue; }
            d += &format!(" {} {:.2e}/u (use {:.2e}, has {:.1}, rate {:.2}/d)", w.codex.good(*g).name, npu::mv(&w, p, npu::Kind::Good(*g), 0.0), npu::use_value(&w, p, *g), held, npu::rate(&w, hh, *g));
        }
        println!("{d}");
        if w.day() == 1 {
            let c = &w.codex;
            println!("    want_fall {:?} meal {}", c.want_fall, c.culture.meal);
            for r in c.recipes.iter().filter(|r| c.recipe_known(r.id) && r.site.is_some() && r.inputs.is_empty()) {
                let hours: f32 = r.labour.iter().map(|(_, h)| h).sum();
                let per_hour = |_o: GoodId, q: f32| q * c.yield_now(r.id) / (hours / (society::economy::produce::HOME_PACE * 0.5));
                for (o, q) in &r.outputs {
                    let pts = c.practices.iter().filter(|pr| c.practice_known(pr.id) && pr.kit.is_empty() && pr.inputs.len() == 1 && pr.inputs[0].0 == *o).map(|pr| pr.yields.iter().filter(|(k, _)| *k == Want::Sustenance).map(|(_, y)| y / pr.inputs[0].1).sum::<f32>()).fold(0.0f32, f32::max);
                    println!("    gather {} -> {} {:.2}/h bare ({:.0} sustenance/h) tools {:?} season {:?}", r.name, c.goods[o.ix()].name, per_hour(*o, *q), per_hour(*o, *q) * pts, r.tools.iter().map(|(g, _)| c.goods[g.ix()].name.clone()).collect::<Vec<_>>(), r.season);
                }
            }
            let u = npu::use_values(&w, p);
            for (g, v) in u.iter().enumerate() {
                if v.iter().all(|x| x.0 <= 0.0) { continue; }
                println!("      {} uses {:?} has {:.1}", c.goods[g].name, v, w.households[hh.ix()].has(GoodId(g as u16)));
                for pr in c.practices.iter().filter(|x| c.practice_known(x.id) && (x.inputs.iter().any(|(y, _)| y.ix() == g) || x.kit.iter().any(|y| y.ix() == g))) {
                    println!("        practice {} in {:?} kit {:?} yields {:?} slots {}", pr.name, pr.inputs.iter().map(|(y, q)| (c.goods[y.ix()].name.clone(), *q)).collect::<Vec<_>>(), pr.kit.iter().map(|y| c.goods[y.ix()].name.clone()).collect::<Vec<_>>(), pr.yields, pr.slots);
                }
                for r in c.recipes.iter().filter(|r| c.recipe_known(r.id) && r.inputs.iter().any(|(y, _)| y.ix() == g)) {
                    println!("        recipe {} in {:?} out {:?} hours {:.2} yield {:.2}", r.name, r.inputs.iter().map(|(y, q)| (c.goods[y.ix()].name.clone(), *q)).collect::<Vec<_>>(), r.outputs.iter().map(|(y, q)| (c.goods[y.ix()].name.clone(), *q)).collect::<Vec<_>>(), r.labour.iter().map(|(_, h)| h).sum::<f32>(), c.yield_now(r.id));
                }
            }
        }
    }
}

/// `run sleepwhy`: the stand-in town of `tests/life.rs`'s sleep test (seed 3, 400 people), its day worker picked as
/// the test picks them, and what they do hour by hour over two days, with their reasons whenever they are up in the
/// three hours before rising.
fn sleepwhy() {
    let mut w = life::standin::town(3, 400);
    engine::run_days(&mut w, 1);
    let day = w.day();
    let p = w.persons.iter().find(|p| p.present && p.age_on(day) >= ADULT_AGE && !p.jobs.is_empty() && p.jobs.iter().all(|e| { let (f, s) = e.terms.hours(); f as u32 + s as u32 <= 72 })).map(|p| p.id).unwrap();
    let rise = w.rise_hour();
    println!("day worker {} (rise {rise:.1}), jobs {:?}", p.0, w.persons[p.ix()].jobs.iter().map(|e| e.terms.hours()).collect::<Vec<_>>());
    for _ in 0..2 * SLOTS_PER_DAY {
        engine::step(&mut w);
        if w.slot % SLOTS_PER_HOUR == 0 {
            let per = &w.persons[p.ix()];
            let lv: Vec<String> = [Want::Sustenance, Want::Rest, Want::Health].iter().map(|k| format!("{} {:.0}", k.name(), life::want_now(&w, p, *k))).collect();
            println!("d{} h{:02} {:?} until +{} at {} | {}", w.day(), w.hour(), per.activity, per.until.saturating_sub(w.slot), w.place(per.loc).name, lv.join(" "));
            let h = w.hour();
            let before = (rise - h + 24.0) % 24.0;
            if before > 0.0 && before <= 3.0 && !matches!(per.activity, Activity::Sleep) { println!("{}", life::explain(&mut w, p)); }
        }
    }
}

/// `pair <seed> <people> <day> <days> [house] [good]`: two futures alike but for half a day's use of a good given to
/// one house; how far each other house's luck and life drew apart, day by day (`forecast::pair_trace`).
fn pair(args: &[String]) {
    let arg = |i: usize, default: f64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (seed, population, day, days) = (arg(0, 1.0) as u64, arg(1, 120.0) as u32, arg(2, 30.0) as u32, arg(3, 3.0) as u32);
    let mut w = found_town(seed, population);
    while w.slot < day * SLOTS_PER_DAY { engine::step(&mut w); }
    let hh = args.get(4).and_then(|s| s.parse().ok()).map(HouseholdId).unwrap_or_else(|| w.households.iter().find(|h| h.members.iter().any(|m| w.persons[m.ix()].present) && h.stock.iter().any(|x| *x > 1.0)).map(|h| h.id).unwrap_or(HouseholdId(0)));
    let g = args.get(5).and_then(|s| s.parse().ok()).map(GoodId).unwrap_or_else(|| {
        let h = &w.households[hh.ix()];
        (0..w.codex.goods.len()).map(|g| GoodId(g as u16)).filter(|g| w.codex.good(*g).class == society::codex::GoodClass::Consumable).max_by(|a, b| h.has(*a).total_cmp(&h.has(*b))).unwrap_or(GoodId(0))
    });
    let qty = w.households[hh.ix()].members.len().max(1) as f32;
    println!("house {} ({} members), given {qty} of {} on day {day}", hh.0, w.households[hh.ix()].members.len(), w.codex.good(g).name);
    const NAMES: &[&str] = &["src/polity.rs","src/npu/tests.rs","src/npu/mod.rs","src/rng.rs","src/stats.rs","src/health.rs","src/codex/reference.rs","src/codex/bands.rs","src/codex/gen/tests.rs","src/codex/gen/kinds.rs","src/codex/gen/gloss.rs","src/codex/gen/effects.rs","src/codex/gen/techs.rs","src/codex/gen/validate.rs","src/codex/gen/mod.rs","src/codex/gen/describe.rs","src/codex/gen/practices.rs","src/codex/gen/names.rs","src/codex/gen/planner.rs","src/codex/gen/hazards.rs","src/codex/gen/buildings.rs","src/codex/gen/goods.rs","src/codex/mod.rs","src/public/monetary.rs","src/public/mod.rs","src/public/reach.rs","src/public/harness.rs","src/public/hazards.rs","src/public/agencies.rs","src/public/subscribe.rs","src/research/work.rs","src/research/choose.rs","src/research/mod.rs","src/research/private.rs","src/research/staff.rs","src/engine.rs","src/decide.rs","src/enforce/court.rs","src/enforce/tests.rs","src/enforce/chain.rs","src/enforce/units.rs","src/enforce/mod.rs","src/enforce/instruments.rs","src/enforce/bribe.rs","src/enforce/punish.rs","src/enforce/detect.rs","src/worldgen/charter.rs","src/worldgen/bands.rs","src/worldgen/layout.rs","src/worldgen/mod.rs","src/worldgen/plan.rs","src/worldgen/terrain.rs","src/worldgen/people.rs","src/worldgen/names.rs","src/worldgen/render.rs","src/worldgen/town.rs","src/firm.rs","src/economy/manage.rs","src/economy/produce.rs","src/economy/labour.rs","src/economy/trade.rs","src/economy/mod.rs","src/economy/book.rs","src/economy/enterprise.rs","src/economy/bank.rs","src/economy/market.rs","src/housing/works.rs","src/housing/value.rs","src/housing/seek.rs","src/housing/tenancy.rs","src/housing/mod.rs","src/housing/land.rs","src/types.rs","src/lib.rs","src/budget.rs","src/scope.rs","src/testkit.rs","src/gov/tally.rs","src/gov/select.rs","src/gov/coalition.rs","src/gov/procedure.rs","src/gov/politics.rs","src/gov/politics/draft.rs","src/gov/politics/unrest.rs","src/gov/politics/office.rs","src/gov/politics/parties.rs","src/gov/politics/voters.rs","src/gov/mod.rs","src/gov/review.rs","src/expr.rs","src/law/debt.rs","src/law/index.rs","src/law/property.rs","src/law/enact.rs","src/law/fiscal.rs","src/law/plans.rs","src/law/events.rs","src/law/validate.rs","src/law/mod.rs","src/law/manual.rs","src/law/describe.rs","src/law/ctx.rs","src/law/conduct.rs","src/law/assess.rs","src/law/review.rs","src/law/districts.rs","src/law/status.rs","src/law/zoning.rs","src/law/impact.rs","src/space.rs","src/api.rs","src/forecast.rs","src/statute.rs","src/demography/kin.rs","src/demography/body.rs","src/demography/death.rs","src/demography/mod.rs","src/demography/family.rs","src/demography/upbringing.rs","src/demography/migration.rs","src/bin/codex.rs","src/bin/run.rs","src/life/voice.rs","src/life/index.rs","src/life/trace.rs","src/life/tend.rs","src/life/sense.rs","src/life/opinion.rs","src/life/menu.rs","src/life/standin.rs","src/life/mod.rs","src/life/plan.rs","src/life/acts.rs","src/life/wellbeing.rs","src/life/errands.rs","src/life/efficacy.rs","api.possess","birth","bribe.found_out","build.sample","chain.act","chain.books","chain.desk","chain.notice","chain.reporter","chain.unseen","conceive","court.doubt","court.hear","court.jury","firm.ground","gov.fill","gov.lot","gov.volunteers","ground.sample","hazard.catch","hazard.derange","hazard.fatal","hazard.gate","hazard.raid","hazard.ruin","hazard.where","law.exam","law.lottery","law.select","mortality","phase","rents.sample","research.hunch","review.jury","slot","theft.seen","unrest.battle","wake","watch.post"];
    for l in society::forecast::pair_trace(&w, hh, g, qty, days, NAMES) { println!("{l}"); }
}
