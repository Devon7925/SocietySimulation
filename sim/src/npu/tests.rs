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

/// The reference town `days` in, and its two foods: osk, a hard grain that keeps (and bakes into loaves), and tull,
/// a sweet root that rots within weeks.
fn reference_town(days: u32) -> (World, GoodId, GoodId) {
    let mut w = crate::health::found(2, 120, true);
    engine::run_days(&mut w, days);
    let (osk, tull) = (w.codex.good_named("osk").unwrap(), w.codex.good_named("tull").unwrap());
    (w, osk, tull)
}

/// What food is worth follows where the house stands and the year: a unit of grain is worth more to a house whose
/// larder is empty than to one whose larder is full; and, the larder the same, more just before the lean season
/// (the frost) than as the season of plenty begins and the new crops come in.
#[test]
fn food_is_worth_more_to_an_empty_larder_and_before_the_lean_season() {
    let (mut w, osk, _) = reference_town(1);
    // Someone of middling patience.
    let mut adults = w.present_adults();
    adults.sort_by(|a, b| w.persons[a.ix()].prefs[Pref::Patience].total_cmp(&w.persons[b.ix()].prefs[Pref::Patience]));
    let p = adults[adults.len() / 2];
    let hh = w.persons[p.ix()].household;
    let food: Vec<GoodId> = (0..w.codex.goods.len()).map(|g| GoodId(g as u16)).filter(|g| pts(&w, *g, Want::Sustenance as usize) > 0.0).collect();
    let need = heads(&w, hh) * w.codex.want_fall[Want::Sustenance as usize];
    let per_unit = house_pts(&w, hh, osk)[Want::Sustenance as usize];
    assert!(per_unit > 0.0, "the house can eat osk");
    for g in &food { w.households[hh.ix()].stock[g.ix()] = 0.0; }
    let empty = mv(&w, p, Kind::Good(osk), 0.0);
    w.households[hh.ix()].stock[osk.ix()] = DAYS_PER_YEAR as f32 * need / per_unit;
    let full = mv(&w, p, Kind::Good(osk), 0.0);
    println!("a unit of osk: {empty:.3e} to an empty larder, {full:.3e} to a year's");
    assert!(empty > full && full >= 0.0, "empty {empty} full {full}");
    // A month's food in the larder, valued by the same fitted function on two days of the year.
    w.households[hh.ix()].stock[osk.ix()] = 30.0 * need / per_unit;
    let frost = w.codex.seasons.iter().find(|s| s.name == "the frost").unwrap().start as u32;
    let on = |doy: u32| good_worth_by(&w, p, &coef_of(&w, p, &harmonics(&w, doy)), osk, 1.0);
    let (before, after) = (on(frost - 7), on(7));
    println!("a unit of osk with a month in store: {before:.3e} a week before the frost, {after:.3e} a week into the long light");
    assert!(before > after, "before the lean season {before}, after the harvest {after}");
}

/// Facing a long lean season, the town goes into it with food enough to see it through, in whatever form it
/// chooses: held in its larders and its firms' stocks, or there to be won from its land over the season at the
/// season's yields (a root lifted through the frost as well as a grain laid by). And through the frost nine in
/// ten or more are fed (the town's own bar, `health`).
#[test]
fn the_town_goes_into_the_lean_season_with_food_enough_and_stays_fed() {
    let (mut w, osk, tull) = reference_town(1);
    let season = w.codex.seasons.iter().find(|s| s.name == "the frost").unwrap().clone();
    let frost = season.start as i32;
    while w.day() < frost { engine::step(&mut w); }
    let held = |w: &World, g: GoodId| w.households.iter().map(|h| h.has(g)).sum::<f32>();
    let (o, t) = (held(&w, osk), held(&w, tull));
    println!("at the frost: osk {o:.0}, tull {t:.0}");
    let (stores, land) = reach(&w, season.start as u32, season.days as u32);
    let need = w.present().len() as f32 * w.codex.want_fall[Want::Sustenance as usize] * season.days as f32;
    println!("at the frost: held {:.2}, from the land {:.2} of the frost's need", stores / need, land / need);
    assert!(stores + land >= need, "held {stores} and from the land {land} against a need of {need}");
    let mut book = crate::health::FedBook::new(&w);
    let (mut sum, mut n) = (0.0f32, 0u32);
    while w.day() < DAYS_PER_YEAR as i32 {
        engine::step(&mut w);
        if w.slot_of_day() == 88 {
            let eaten = book.read(&w);
            if w.day() >= frost + crate::health::FED_DAYS as i32 { sum += crate::health::fed_share(&w, &eaten); n += 1; }
        }
    }
    let fed = sum / n.max(1) as f32;
    println!("fed through the frost: {fed:.3}");
    assert!(fed >= 0.9, "fed through the frost {fed}");
}

/// The food, in points of sustenance, the town holds (in its larders and its firms' stocks, as each good is most
/// fillingly eaten), and what its land can give over the `days` from day of the year `doy`: what the land holding
/// each resource has now and regains over them, won by the most filling known recipe drawing on it at those days'
/// yields (its output eaten as it is, or made by one known recipe more into what is).
fn reach(w: &World, doy: u32, days: u32) -> (f32, f32) {
    let c = &w.codex;
    let pts = crate::health::food_points(w);
    let mut per = pts.clone();
    for r in c.recipes.iter().filter(|r| c.recipe_known(r.id) && r.site.is_none() && r.inputs.len() == 1) {
        let (g, q) = r.inputs[0];
        let v: f32 = r.outputs.iter().map(|(o, n)| pts[o.ix()] * n).sum::<f32>() / q.max(1e-6);
        if v > per[g.ix()] { per[g.ix()] = v; }
    }
    let of = |stock: &[f32]| stock.iter().enumerate().map(|(g, q)| q.max(0.0) * per[g]).sum::<f32>();
    let held = w.households.iter().map(|h| of(&h.stock)).sum::<f32>() + w.firms.iter().filter(|f| f.open).map(|f| of(&f.stock)).sum::<f32>();
    let mut land = 0.0f32;
    for res in &c.resources {
        let has: f32 = w.parcels.iter().map(|p| p.deposit(res.id)).sum();
        let tiles: f32 = w.parcels.iter().filter_map(|p| p.deposit_cap(res.id)).map(|cap| crate::codex::gen::planner::deposit_tiles(c, res.id, cap)).sum();
        let drawn = has + tiles * res.renewal.max(0.0) * days as f32;
        let best = c.recipes.iter().filter(|r| c.recipe_known(r.id) && r.site.is_some_and(|(x, _)| x == res.id)).map(|r| {
            let (_, draw) = r.site.unwrap();
            let season = (0..days).map(|d| crate::economy::book::season_on(w, r, doy + d)).sum::<f32>() / days.max(1) as f32;
            r.outputs.iter().map(|(o, n)| per[o.ix()] * n).sum::<f32>() * season / draw.max(1e-6)
        }).fold(0.0f32, f32::max);
        land += drawn * best;
    }
    (held, land)
}
