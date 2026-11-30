//! Print a generated world:
//!
//! `cargo run --release --bin codex -- <seed> [goods] [strangeness] [flags]`
//!
//! Prints the gazetteer (`codex::gen::describe`), then the one-line summary
//! and the validation result. Flags after the numbers:
//!
//! * `brief`      only the summary line and the validation result
//! * `seeds=a-b`  one summary line for each seed a..=b (no gazetteer)
//! * `json`       the codex itself as JSON, and nothing else
use society::codex::gen::{self, planner, GenOptions};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let nums: Vec<f64> = args.iter().filter_map(|a| a.parse().ok()).collect();
    let seed = nums.first().copied().unwrap_or(1.0) as u64;
    let mut opt = GenOptions::default();
    if let Some(g) = nums.get(1) {
        opt.goods = *g as u16;
    }
    if let Some(s) = nums.get(2) {
        opt.strangeness = *s as f32;
    }
    let flag = |f: &str| args.iter().any(|a| a == f);
    if let Some(range) = args.iter().find_map(|a| a.strip_prefix("seeds=")) {
        let (a, b) = range.split_once('-').unwrap_or((range, range));
        let (a, b): (u64, u64) = (a.parse().unwrap_or(1), b.parse().unwrap_or(1));
        for seed in a..=b {
            let c = gen::generate(seed, opt);
            let bad = gen::validate(&c);
            println!("{}{}", gen::summary(&c), if bad.is_empty() { String::new() } else { format!(" | INVALID: {}", bad.join("; ")) });
        }
        return;
    }
    let start = std::time::Instant::now();
    let c = gen::generate(seed, opt);
    let took = start.elapsed();
    if flag("json") {
        println!("{}", serde_json::to_string_pretty(&c).unwrap_or_default());
        return;
    }
    if !flag("brief") {
        println!("{}", gen::describe(&c));
    }
    println!("{}", gen::summary(&c));
    let bad = gen::validate(&c);
    let live = planner::liveability(&c);
    if bad.is_empty() && live.problems.is_empty() {
        println!("valid and liveable (generated in {:.1} ms)", took.as_secs_f64() * 1000.0);
    } else {
        for b in bad.iter().chain(&live.problems) {
            println!("PROBLEM: {b}");
        }
    }
}
