//! Coin is conserved: over a month of the generated town, all the coin there
//! is (household purses, firm tills, treasuries) changes only through the
//! doors meant for it.
//!
//! The doors, and where each is counted:
//!
//! * the travelling trader - coin leaves when townspeople or firms buy from
//!   him (`econ.trader_sold`, import duty excluded: that goes to the treasury)
//!   and enters when firms sell him their surplus (`econ.trader_bought`);
//! * the mint - coin a statute has struck into a treasury (`law.minted`);
//! * the gates - what newcomers carry in (`demo.coin_in`) and what those who
//!   leave carry out (`demo.coin_out`);
//! * research - materials bought from outside with a research budget
//!   (`research.materials`).
//!
//! Everything else is a transfer inside the town: wages, profit, rent, sales,
//! taxes, fines, transfers, bounties, bribes, thefts, docked pay, estates (to
//! heirs, or to the town when there are none).
use society::types::*;
use society::{engine, worldgen};

fn coin(w: &World) -> f64 {
    w.households.iter().map(|h| h.money as f64).sum::<f64>()
        + w.firms.iter().map(|f| f.cash as f64).sum::<f64>()
        + w.polity.jurisdictions.iter().map(|j| j.treasury as f64).sum::<f64>()
}

fn flows(w: &World) -> f64 {
    w.econ.trader_bought as f64 - w.econ.trader_sold as f64 + w.law.minted as f64 + w.demo.coin_in as f64 - w.demo.coin_out as f64 - w.research.materials as f64
}

#[test]
fn coin_changes_only_by_intended_flows() {
    for seed in [1u64, 2, 3, 4] {
        let mut w = worldgen::generate(seed);
        let (coin0, flows0) = (coin(&w), flows(&w));
        let mut moved = 0.0f64;
        for day in 0..30 {
            let before = (coin(&w), flows(&w));
            for _ in 0..SLOTS_PER_DAY { engine::step(&mut w); }
            let (dc, df) = (coin(&w) - before.0, flows(&w) - before.1);
            // Within rounding: thousands of coins are summed in single precision.
            assert!((dc - df).abs() < 0.05, "seed {seed}, day {day}: coin changed by {dc:+.3} but {df:+.3} came through the doors");
            moved += df.abs();
        }
        let (dc, df) = (coin(&w) - coin0, flows(&w) - flows0);
        assert!((dc - df).abs() < 0.2, "seed {seed}: over the month coin changed by {dc:+.3}, the doors account for {df:+.3}");
        assert!(moved > 1.0, "seed {seed}: the trader did no business at all in a month");
        for h in &w.households { assert!(h.money.is_finite() && h.money > -1.0, "seed {seed}: {} has {} coins", h.name, h.money); }
    }
}
