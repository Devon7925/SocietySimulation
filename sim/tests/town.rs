//! Whole-town tests through the public interface. Until `worldgen` is written the town is the tiny hand-built
//! one of `testkit`; these tests hold for any town and should go on passing when a generated one takes its place.
use society::forecast::{self, Change};
use society::statute::Action;
use society::types::*;
use society::{engine, testkit, worldgen};

fn town(seed: u64) -> World { worldgen::generate(seed, &Settings { population: 300, ..Settings::default() }) }

#[test]
fn a_month_passes_and_the_books_still_agree() {
    let mut w = town(11);
    let coin = w.coin();
    engine::run_days(&mut w, 28);
    assert_eq!(w.day(), 28);
    assert!((w.coin() - coin - w.flows.net()).abs() < 0.05, "coin was made or lost outside the doors meant for it");
    let problems = testkit::check(&w);
    assert!(problems.is_empty(), "{problems:#?}");
    assert_eq!(w.stats.population as usize, w.present().len());
}

#[test]
fn the_same_seed_and_commands_give_the_same_history() {
    let run = |seed: u64| { let mut w = town(seed); engine::run_days(&mut w, 5); serde_json::to_string(&w).unwrap() };
    assert_eq!(run(4), run(4));
}

/// A save taken mid-run, with a forecast commissioned from a host and not yet answered, carries on exactly as
/// the town it was taken from - and the forecast comes out the same whether the host answers or not.
#[test]
fn a_save_carries_on_as_the_town_would_have() {
    let mut a = town(9);
    a.settings.forecast = ForecastMode::Fork { horizon_days: 2, samples: 1 };
    for _ in 0..70 { engine::step(&mut a); }
    forecast::set_hosted(&mut a, true);
    let due = a.slot + 60;
    let job = forecast::request(&mut a, Change::Enact(testkit::ban(Action::Protest, "is_night", 2.0)), due);
    for _ in 0..20 { engine::step(&mut a); }
    let save = serde_json::to_string(&a).unwrap();
    let mut b: World = serde_json::from_str(&save).unwrap();
    // The first town's host answers; the reloaded town's never does.
    let answer = forecast::compute(&a, job).expect("the snapshot is kept with the world");
    assert!(forecast::deliver(&mut a, job, answer.clone()));
    for w in [&mut a, &mut b] { for _ in 0..80 { engine::step(w); } }
    assert_eq!(forecast::result(&a, job), Some(&answer));
    assert_eq!(forecast::result(&b, job), Some(&answer));
    let (fa, fb) = (forecast::take(&mut a, job), forecast::take(&mut b, job));
    assert_eq!(fa, fb);
    // Apart from how many forks each ran for itself, the two towns are the same town.
    a.forecast.forks_run = 0;
    b.forecast.forks_run = 0;
    assert_eq!(serde_json::to_string(&a).unwrap(), serde_json::to_string(&b).unwrap());
}
