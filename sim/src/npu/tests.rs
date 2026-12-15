use super::*;
use crate::{engine, worldgen};

fn town(seed: u64, population: u32) -> World { worldgen::generate(seed, &Settings { population, ..Settings::default() }) }

/// Looking ahead is part of the town's own course: two runs of one town agree, and a town saved between looks and
/// loaded again carries on exactly as the first.
#[test]
fn looks_ahead_alike_and_carries_on_after_a_save() {
    let mut a = town(5, 120);
    let mut c = town(5, 120);
    engine::run_days(&mut a, 2);
    engine::run_days(&mut c, 2);
    assert!(a.expect.looks > a.settings.foresight.warmup, "looked ahead on the way");
    assert_eq!(serde_json::to_string(&a).unwrap(), serde_json::to_string(&c).unwrap());
    let save = serde_json::to_string(&a).unwrap();
    let mut b: World = serde_json::from_str(&save).unwrap();
    engine::run_days(&mut a, 3);
    engine::run_days(&mut b, 3);
    assert_eq!(serde_json::to_string(&a).unwrap(), serde_json::to_string(&b).unwrap());
}

/// The estimates are fitted on what the futures showed: within a few days every want and coin has a fit (a small
/// town needs more than the warm-up's looks to probe each kind often enough), and what a coin is worth to anyone is
/// finite and not below nothing.
#[test]
fn the_futures_leave_estimates_for_wants_and_coin() {
    let mut w = town(7, 300);
    engine::run_days(&mut w, 4);
    for k in (0..N_WANT).map(Kind::of).chain([Kind::Coin]) {
        assert!(w.expect.fits.get(k.ix()).is_some_and(|f| f.beta.len() == F * N_PARTS), "{k:?} has no fit");
    }
    for p in w.present_adults() {
        let v = mv(&w, p, Kind::Coin, 0.0);
        assert!(v.is_finite() && v >= 0.0);
    }
}

/// Every coin in a house and every price it has paid made ten times as much: the valuation sees the same purse in
/// real terms - a coin worth a tenth as much, ten coins worth what one was, every good worth what it was.
#[test]
fn a_tenfold_purse_is_valued_as_it_was() {
    let mut w = town(3, 120);
    engine::run_days(&mut w, 1);
    let adults = w.present_adults();
    let before: Vec<(f32, f32, Vec<f32>)> = adults.iter().map(|p| {
        let hh = w.persons[p.ix()].household;
        let q = w.households[hh.ix()].money * 0.25;
        (mv(&w, *p, Kind::Coin, 0.0), worth(&w, *p, Holding::Coin, q), used_goods(&w).iter().map(|g| mv(&w, *p, Kind::Good(*g), 0.0)).collect())
    }).collect();
    for h in w.households.iter_mut() {
        h.money *= 10.0;
        h.econ.spend_avg *= 10.0;
        h.econ.spend_today *= 10.0;
        for x in h.belief.price.iter_mut() { x.1 *= 10.0; }
    }
    w.expect.spend *= 10.0;
    for (p, (m, v, goods)) in adults.iter().zip(before) {
        let hh = w.persons[p.ix()].household;
        let q = w.households[hh.ix()].money * 0.25;
        let close = |a: f32, b: f32| (a - b).abs() <= 1e-4 * (a.abs() + b.abs()) + 1e-9;
        assert!(close(mv(&w, *p, Kind::Coin, 0.0) * 10.0, m), "a coin is worth a tenth as much");
        assert!(close(worth(&w, *p, Holding::Coin, q), v), "a quarter of the purse is worth what it was");
        for (g, x) in used_goods(&w).iter().zip(goods) { assert!(close(mv(&w, *p, Kind::Good(*g), 0.0), x), "a good is worth what it was"); }
    }
}
