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

/// The futures leave what each house needs to value its goods: within a few days most wants have a measured
/// persistence, every house has a drawdown rate for something it holds or uses, and every person's worth of a
/// point, a good or a coin is finite and not below nothing.
#[test]
fn the_futures_leave_persistence_and_drawdown() {
    let mut w = town(7, 120);
    engine::run_days(&mut w, 4);
    let measured = w.expect.carry.iter().enumerate().filter(|(i, x)| x[*i].2 > 0).count();
    assert!(measured * 2 >= N_WANT, "only {measured} wants measured");
    assert!(w.households.iter().filter(|h| !h.members.is_empty()).all(|h| h.belief.rate.iter().any(|r| r.1 > 0)), "a house learned no rate");
    for p in w.present_adults() {
        for k in ALL_WANTS.iter().map(|x| Kind::Want(*x)).chain((0..w.codex.goods.len()).map(|g| Kind::Good(GoodId(g as u16)))).chain([Kind::Coin]) {
            let v = mv(&w, p, k, 0.0);
            assert!(v.is_finite() && v >= 0.0, "{k:?} worth {v}");
        }
    }
}

/// Every coin in a house and every price it believes made ten times as much: a coin is worth a tenth of what it
/// was, ten coins what one was, and every good what it was. Nothing in valuation reads a coin amount but prices.
#[test]
fn a_tenfold_purse_is_valued_as_it_was() {
    let mut w = town(3, 120);
    engine::run_days(&mut w, 1);
    let goods: Vec<GoodId> = (0..w.codex.goods.len()).map(|g| GoodId(g as u16)).collect();
    // Prices a house might have seen: one coin per unit of each thing it values.
    let day = w.day();
    for h in w.households.iter_mut() { for g in &goods { h.belief.saw(*g, 1.0 + g.0 as f32 * 0.1, day); } h.money = 50.0; }
    let adults = w.present_adults();
    let before: Vec<(f32, f32, Vec<f32>)> = adults.iter().map(|p| {
        (mv(&w, *p, Kind::Coin, 0.0), worth(&w, *p, Holding::Coin, 5.0), goods.iter().map(|g| mv(&w, *p, Kind::Good(*g), 0.0)).collect())
    }).collect();
    assert!(before.iter().any(|b| b.0 > 0.0), "a coin buys something");
    for h in w.households.iter_mut() {
        h.money *= 10.0;
        h.econ.spend_avg *= 10.0;
        h.econ.spend_today *= 10.0;
        for x in h.belief.price.iter_mut() { x.1 *= 10.0; }
    }
    for (p, (m, v, gs)) in adults.iter().zip(before) {
        let close = |a: f32, b: f32| (a - b).abs() <= 1e-4 * (a.abs() + b.abs()) + 1e-9;
        assert!(close(mv(&w, *p, Kind::Coin, 0.0) * 10.0, m), "a coin is worth a tenth as much");
        assert!(close(worth(&w, *p, Holding::Coin, 50.0), v), "ten coins are worth what one was");
        for (g, x) in goods.iter().zip(gs) { assert!(close(mv(&w, *p, Kind::Good(*g), 0.0), x), "a good is worth what it was"); }
    }
}
