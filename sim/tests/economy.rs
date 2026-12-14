//! The economy in a stand-in town (`common/synth.rs`): stability over seeds and shocks, market structure,
//! banks, and what it costs per person-day.
use society::economy;
#[path = "common/synth.rs"]
mod synth;
use society::types::*;
use society::codex::{GoodClass, Want};

fn run(seed: u64, people: u32, days: u32, show: bool) -> (World, synth::Synth, Vec<synth::Reading>) {
    let (mut w, mut s) = synth::build(seed, people);
    let coin0 = w.coin();
    let mut rows = Vec::new();
    for _ in 0..days {
        synth::day(&mut w, &mut s);
        let r = synth::read(&w, &s, coin0);
        if show {
            let hh: f32 = w.households.iter().map(|h| h.money).sum();
            let ff: f32 = w.firms.iter().map(|f| f.cash).sum();
            let mut purses: Vec<f32> = w.households.iter().map(|h| h.money).collect();
            purses.sort_by(|a, b| a.total_cmp(b));
            let stations: u32 = w.firms.iter().filter(|f| f.open).map(|f| f.lines.iter().map(|l| l.stations as u32).sum::<u32>()).sum();
            let full = w.firms.iter().filter(|f| f.open && !f.lines.is_empty() && f.staff.len() as u32 >= f.lines.iter().map(|l| l.stations as u32).sum::<u32>()).count();
            println!("seek {}/{}/{}", s.looked, s.found, s.taken);
            println!("{:?} hired {} stations {} full {} open {} founded {} closed {} grew {} | hh {:.0} firms {:.0} purse p10 {:.0} p50 {:.0} p90 {:.0}", r, w.stats.engagements, stations, full, w.econ.hiring.len(), w.econ.founded, w.econ.closed, w.econ.expanded, hh, ff, purses[purses.len() / 10], purses[purses.len() / 2], purses[purses.len() * 9 / 10]);
        }
        rows.push(r);
    }
    assert!((w.coin() - coin0 - w.flows.net()).abs() < slack(&w), "coin made or lost outside its doors: {} vs {}", w.coin() - coin0, w.flows.net());
    (w, s, rows)
}

#[test]
#[ignore]
fn explore() {
    let seed: u64 = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
    let people: u32 = std::env::var("PEOPLE").ok().and_then(|s| s.parse().ok()).unwrap_or(2000);
    let days: u32 = std::env::var("DAYS").ok().and_then(|s| s.parse().ok()).unwrap_or(56);
    let (w, _, _) = run(seed, people, days, true);
    println!("firms {} people {}", w.firms.len(), w.persons.len());
    let mut tally: Vec<(String, u32)> = Vec::new();
    for p in &w.persons {
        for d in &p.diary {
            let k: String = if d.text.starts_with("Let go") { d.text.split(": ").nth(1).unwrap_or("").to_string() } else { d.text.split(' ').take(3).collect::<Vec<_>>().join(" ") };
            match tally.iter_mut().find(|(x, _)| *x == k) { Some(e) => e.1 += 1, None => tally.push((k, 1)) }
        }
    }
    tally.sort_by(|a, b| b.1.cmp(&a.1));
    for (k, n) in tally.iter().take(15) { println!("{n:>6} {k}"); }
    let mut goods: Vec<(f32, usize)> = w.stats.sold.iter().enumerate().map(|(g, q)| (q * w.codex.goods[g].base_price, g)).collect();
    goods.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (v, g) in goods.iter().take(20) {
        let d = &w.codex.goods[*g];
        let stock: f32 = w.firms.iter().filter(|f| f.open).map(|f| f.has(GoodId(*g as u16))).sum();
        let hands: usize = w.firms.iter().filter(|f| f.open && f.lines.iter().any(|l| w.codex.recipe(l.recipe).outputs[0].0 .0 as usize == *g)).map(|f| f.staff.len()).sum();
        let st: u32 = w.firms.iter().filter(|f| f.open).flat_map(|f| f.lines.iter()).filter(|l| w.codex.recipe(l.recipe).outputs[0].0 .0 as usize == *g).map(|l| l.stations as u32).sum();
        println!("{:<12} {:?} value{:.0} sold{:.0} p/base {:.2} markup {:.2} sellers {} stock {:.0} hands {}/{}", d.name, d.class, v, w.stats.sold[*g], w.stats.price[*g] / d.base_price.max(1e-3), w.stats.markup.get(*g).copied().unwrap_or(0.0), w.stats.sellers.get(*g).copied().unwrap_or(0), stock, hands, st);
    }
    let mut rise: Vec<(f32, usize)> = w.stats.sold.iter().enumerate().map(|(g, q)| (q * (w.stats.price[g] - w.codex.goods[g].base_price), g)).collect();
    rise.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (v, g) in rise.iter().take(10) {
        let d = &w.codex.goods[*g];
        let stock: f32 = w.firms.iter().filter(|f| f.open).map(|f| f.has(GoodId(*g as u16))).sum();
        let lost: f32 = w.firms.iter().filter(|f| f.open).flat_map(|f| f.ext.goods.iter()).filter(|b| b.good.0 as usize == *g).map(|b| b.lost).sum();
        let sales: f32 = w.firms.iter().filter(|f| f.open).flat_map(|f| f.ext.goods.iter()).filter(|b| b.good.0 as usize == *g).map(|b| b.sales).sum();
        let cost: f32 = w.firms.iter().filter(|f| f.open).flat_map(|f| f.ext.goods.iter()).filter(|b| b.good.0 as usize == *g).map(|b| b.cost).sum::<f32>() / w.stats.sellers.get(*g).copied().unwrap_or(1).max(1) as f32;
        println!("rise {:<12} {:?} {:.0} p/base {:.2} cost/base {:.2} sellers {} stock {:.0} sales {:.1} lost {:.1} perish {:.3}", d.name, d.class, v, w.stats.price[*g] / d.base_price, cost / d.base_price, w.stats.sellers.get(*g).copied().unwrap_or(0), stock, sales, lost, d.perish);
    }
    let top = goods.iter().take(30).map(|(_, g)| *g).filter(|g| w.stats.sellers.get(*g).copied().unwrap_or(0) >= 5).max_by(|a, b| w.stats.markup[*a].total_cmp(&w.stats.markup[*b])).unwrap_or(goods[4].1);
    println!("most marked up with five sellers or more: {}", w.codex.goods[top].name);
    for f in w.firms.iter().filter(|f| f.open && f.price.iter().any(|(g, _)| g.0 as usize == top)).take(8) {
        let b = f.ext.goods.iter().find(|b| b.good.0 as usize == top).cloned().unwrap_or_default();
        println!("{:<24} stock {:>6.0} price {:.2} base {:.2} cost {:.2} e {:.1} sales {:.1} lost {:.1} asked {:.1} made {:.1} hands {} cash {:.0}", f.name, f.has(GoodId(top as u16)), f.price_of(GoodId(top as u16)).unwrap_or(0.0), b.base, b.cost, b.elast, b.sales, b.lost, b.asked_today, b.made, f.staff.len(), f.cash);
    }
    for f in w.firms.iter().filter(|f| f.open && f.ext.skills.iter().any(|b| b.hands < b.stations)).take(14) {
        let b = &f.ext.skills[0];
        let r = w.codex.recipe(f.lines[0].recipe);
        let g = r.outputs[0].0;
        let gb = f.ext.goods.iter().find(|x| x.good == g).cloned().unwrap_or_default();
        println!("{:<36} {:?} age{} h{}/{} mrp{:.1} cost{:.1} cash{:.0} costs{:.1} p{:.2} c{:.2} e{:.1} stock{:.0} sales{:.1} season{:.2}", r.name, w.codex.good(g).class, w.day() - f.founded_day, b.hands, b.stations, b.mrp, b.cost, f.cash, f.ext.costs, gb.base, gb.cost, gb.elast, f.has(g), gb.sales, society::economy::book::season_now(&w, r));
    }
    for f in w.firms.iter().filter(|f| f.open && (f.ext.loss_days > 7 || f.ext.wages_owed > 0.0)).take(0) {
        let Some(l) = f.lines.first() else { continue };
        let r = w.codex.recipe(l.recipe);
        let g = r.outputs[0].0;
        let b = f.ext.goods.iter().find(|b| b.good == g).cloned().unwrap_or_default();
        println!("{:<40} {:?} st{} staff{} cash{:.0} owed{:.0} prof{:.1} loss{} sales{:.1} lost{:.1} stock{:.0} p{:.2} cost{:.2} e{:.1} wanted{:?}", r.name, w.codex.good(g).class, l.stations, f.staff.len(), f.cash, f.ext.wages_owed, f.avg_profit, f.ext.loss_days, b.sales, b.lost, f.has(g), b.base, b.cost, b.elast, f.wanted);
    }
}

/// How high the buildings of founded towns stand (what `synth` lays its stand-in ground after).
#[test]
#[ignore]
fn heights() {
    for seed in 1..=12u64 {
        let w = society::worldgen::generate(seed, &Settings { population: 600, ..Settings::default() });
        let mut h: Vec<f32> = w.buildings.iter().filter(|b| b.standing).map(|b| { let p = w.places[b.place.ix()].pos; w.map.height_at(p.0, p.1) }).collect();
        h.sort_by(|a, b| a.total_cmp(b));
        let q = |f: f32| h[((h.len() - 1) as f32 * f) as usize];
        let below = |x: f32| h.iter().filter(|v| **v < x).count() as f32 / h.len() as f32;
        println!("seed {seed:>2} {} buildings: p0 {:.3} p10 {:.3} p25 {:.3} p50 {:.3} p75 {:.3} p90 {:.3} p100 {:.3}; below .04 {:.2} .10 {:.2} .15 {:.2}", h.len(), q(0.0), q(0.1), q(0.25), q(0.5), q(0.75), q(0.9), q(1.0), below(0.04), below(0.10), below(0.15));
        let (w, _) = synth::build(seed, 2000);
        let mut h: Vec<f32> = w.buildings.iter().filter(|b| b.standing).map(|b| { let p = w.places[b.place.ix()].pos; w.map.height_at(p.0, p.1) }).collect();
        h.sort_by(|a, b| a.total_cmp(b));
        let q = |f: f32| h[((h.len() - 1) as f32 * f) as usize];
        let below = |x: f32| h.iter().filter(|v| **v < x).count() as f32 / h.len() as f32;
        println!("  synth {} buildings: p0 {:.3} p10 {:.3} p25 {:.3} p50 {:.3} p75 {:.3} p90 {:.3} p100 {:.3}; below .04 {:.2} .10 {:.2} .15 {:.2}", h.len(), q(0.0), q(0.1), q(0.25), q(0.5), q(0.75), q(0.9), q(1.0), below(0.04), below(0.10), below(0.15));
    }
}

/// Day by day, for the goods the basket's food takes: stock in firms and larders, sales, price over base, hands.
#[test]
#[ignore]
fn food() {
    let seed: u64 = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
    let (mut w, mut s) = synth::build(seed, 2000);
    let mut goods: Vec<GoodId> = Vec::new();
    for (pi, p) in w.codex.practices.iter().enumerate() {
        if s.sessions[pi] > 0.0 && s.chief[pi] == Some(Want::Sustenance) { for (g, _) in &p.inputs { if !goods.contains(g) { goods.push(*g); } } }
    }
    // And what they are made from.
    for g in goods.clone() { if let Some(r) = w.codex.recipes.iter().find(|r| w.codex.recipe_known(r.id) && r.outputs[0].0 == g) { for (i, _) in &r.inputs { if !goods.contains(i) { goods.push(*i); } } } }
    for (pi, p) in w.codex.practices.iter().enumerate() {
        if s.sessions[pi] <= 0.0 || s.chief[pi] != Some(Want::Sustenance) { continue; }
        let y = p.yields.iter().find(|y| y.0 == Want::Sustenance).map(|y| y.1).unwrap_or(0.0);
        println!("PRACTICE {} sessions {:.3} gives {:.0} venue {:?} inputs {:?}", p.name, s.sessions[pi], y, p.venue, p.inputs.iter().map(|(g, q)| (w.codex.good(*g).name.clone(), *q)).collect::<Vec<_>>());
    }
    for g in &goods {
        let d = w.codex.good(*g);
        let rs: Vec<String> = w.codex.recipes.iter().filter(|r| w.codex.recipe_known(r.id) && r.outputs[0].0 == *g).map(|r| format!("{} out{:.1} in{:?} season{:?}", r.name, r.outputs[0].1, r.inputs.iter().map(|(i, q)| (w.codex.good(*i).name.clone(), *q)).collect::<Vec<_>>(), r.season)).collect();
        println!("GOOD {} {:?} perish {:.3} base {:.2} | {}", d.name, d.class, d.perish, d.base_price, rs.join(" / "));
    }
    // NOHAZ=1: a town no hazard visits.
    if std::env::var("NOHAZ").is_ok() { for h in w.codex.hazards.iter_mut() { for c in h.chance.iter_mut() { *c = 0.0; } } }
    let crops = harvests(&w);
    let mut halved: Vec<(usize, Vec<(GoodId, f32)>)> = Vec::new();
    for d in 0..56 {
        // HALVE=1: the harvest short a fortnight from the turn of the year, as `stability_over_seeds_and_shocks`.
        if std::env::var("HALVE").is_ok() {
            if w.day() == SHOCK_DAY { for &i in &crops { let r = &mut w.codex.recipes[i]; halved.push((i, r.outputs.clone())); for o in r.outputs.iter_mut() { o.1 *= 0.5; } } }
            if w.day() == SHOCK_DAY + 14 { for (i, o) in halved.drain(..) { w.codex.recipes[i].outputs = o; } }
        }
        synth::day(&mut w, &mut s);
        let mut line = format!("d{d:>2} fed {:.2} asked {:.2} open {} |", s.fed, synth::asked_share(&w, &s), w.firms.iter().filter(|f| f.open).count());
        for g in &goods {
            let fs: f32 = w.firms.iter().filter(|f| f.open).map(|f| f.has(*g)).sum();
            let hs: f32 = w.households.iter().map(|h| h.has(*g)).sum();
            let hands: usize = w.firms.iter().filter(|f| f.open && f.lines.iter().any(|l| w.codex.recipe(l.recipe).outputs[0].0 == *g)).map(|f| f.staff.len()).sum();
            let want: u16 = w.firms.iter().filter(|f| f.open && f.lines.iter().any(|l| w.codex.recipe(l.recipe).outputs[0].0 == *g)).map(|f| f.wanted.iter().map(|x| x.1).sum::<u16>()).sum();
            let st: u32 = w.firms.iter().filter(|f| f.open).flat_map(|f| f.lines.iter()).filter(|l| w.codex.recipe(l.recipe).outputs[0].0 == *g).map(|l| l.stations as u32).sum();
            let made: f32 = w.firms.iter().filter(|f| f.open).flat_map(|f| f.ext.goods.iter()).filter(|b| b.good == *g).map(|b| b.made).sum();
            line += &format!(" {} st{:.0}/{:.0} sold{:.0} made{:.0} p{:.2} h{}/{} w{} |", &w.codex.good(*g).name[..4.min(w.codex.good(*g).name.len())], fs, hs, w.stats.sold[g.ix()], made, w.stats.price[g.ix()] / w.codex.good(*g).base_price.max(1e-3), hands, st, want);
        }
        println!("{line}");
        for e in w.chronicle.iter().filter(|e| e.kind == "hazard" && e.slot / SLOTS_PER_DAY == w.day() as u32 - 1) { println!("  HAZARD {}", e.text); }
        if let Ok(name) = std::env::var("FIRMS_OF") {
            let Some(g) = goods.iter().copied().find(|g| w.codex.good(*g).name == name) else { continue };
            println!("  season {} ({} days)", w.season().ix(), w.codex.seasons[w.season().ix()].days);
            let mut holders: Vec<&society::firm::Firm> = w.firms.iter().filter(|f| f.open).collect();
            if std::env::var("HOLDERS").is_ok() { holders.sort_by(|a, b| b.has(g).total_cmp(&a.has(g))); } else { holders.retain(|f| f.lines.iter().any(|l| w.codex.recipe(l.recipe).outputs[0].0 == g)); }
            for f in holders.into_iter().take(4) {
                let ln = f.lines.first().map(|l| w.codex.recipe(l.recipe).name.clone()).unwrap_or_default(); print!("  [{ln} {:?}]", f.kind);
                let b = f.ext.goods.iter().find(|b| b.good == g).cloned().unwrap_or_default();
                let sk = f.ext.skills.first().cloned().unwrap_or_default();
                let wanted: u16 = f.wanted.iter().map(|x| x.1).sum();
                println!("  {:<20} h{}/{} want{} mrp{:.1} yr{:.1} cost{:.1} v{:.3} base{:.2} e{:.2} rel{:?} stock{:.0} sales{:.0} lost{:.0} exp{:.0}/{:.0} need{:?} cash{:.0} slack{} unf{} wage{:.2}", f.name, sk.hands, sk.stations, wanted, sk.mrp, sk.mrp_year, sk.cost, society::economy::manage::margin_value(&w, f, g), b.base, b.elast, b.release, f.has(g), b.sales, b.lost, b.exported, f.ext.exported_today, society::economy::manage::carry_need(&w, f, g, b.sales, false), f.cash, sk.slack, sk.unfilled, sk.base);
            }
        }
    }
}

/// Why the idle do not take the places open: for each idle adult and each place open anywhere, whether they
/// qualify and whether it clears what they would take.
#[test]
#[ignore]
fn seekers() {
    let (w, _, _) = run(3, 2000, 40, false);
    let day = w.day();
    let idle: Vec<PersonId> = w.persons.iter().filter(|p| p.present && p.jobs.is_empty() && p.age_on(day) >= ADULT_AGE && p.age_on(day) < ELDER_AGE).map(|p| p.id).collect();
    let (mut pairs, mut qual, mut clears) = (0u32, 0u32, 0u32);
    let mut res: Vec<f32> = Vec::new();
    for p in &idle {
        let r = economy::reservation_wage(&w, *p);
        res.push(r);
        for (f, s) in &w.econ.hiring {
            let Some(o) = economy::labour::opening_at(&w, *f, *s) else { continue };
            pairs += 1;
            if !economy::qualifies(&w, *f, *p, *s) { continue; }
            qual += 1;
            if o.wage >= r { clears += 1; }
        }
    }
    res.sort_by(|a, b| a.total_cmp(b));
    let wages: Vec<f32> = w.econ.hiring.iter().filter_map(|(f, s)| economy::labour::opening_at(&w, *f, *s)).map(|o| o.wage).collect();
    println!("idle {} openings {} pairs {} qualify {} clear {} | reservation p10 {:.2} p50 {:.2} p90 {:.2} | wages offered {:?} base {:.2}", idle.len(), w.econ.hiring.len(), pairs, qual, clears, res[res.len() / 10], res[res.len() / 2], res[res.len() * 9 / 10], wages, w.codex.base_wage);
}

#[test]
#[ignore]
fn chronicle() {
    let seed: u64 = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
    let (mut w, mut s) = synth::build(seed, 2000);
    for c in w.chronicle.iter().take(10) { println!("{}", c.text); }
    let mut seen = w.chronicle.len();
    for _ in 0..15 { synth::day(&mut w, &mut s); for c in &w.chronicle[seen..] { println!("d{} {}", c.slot / 96, c.text); } seen = w.chronicle.len(); }
    for r in w.codex.founding.iter() {
        let rec = w.codex.recipe(r.0);
        let g = w.codex.good(rec.outputs[0].0);
        println!("{:>6.2} st {:<28} perish {:.3} season {:?} oh {:.1} class {:?}", r.1 * 2.0, rec.name, g.perish, rec.season, rec.overhead_hours, g.class);
    }
}

// ------------------------------------------------------------------ stability over seeds and shocks

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shock { None, ShutBiggest, HalveHarvest, DoubleLevy }

/// The day the shocks fall (the first of the second year) and the length of the run.
const SHOCK_DAY: i32 = 28;
const DAYS: u32 = 56;

fn mean(rows: &[synth::Reading], from: i32, to: i32, f: impl Fn(&synth::Reading) -> f32) -> f32 {
    let xs: Vec<f32> = rows.iter().filter(|r| r.day >= from && r.day < to).map(f).collect();
    xs.iter().sum::<f32>() / xs.len().max(1) as f32
}

/// The recipes whose output is a raw good that comes with the season: the harvest, found by property.
fn harvests(w: &World) -> Vec<usize> {
    w.codex.recipes.iter().enumerate().filter(|(_, r)| {
        let g = w.codex.good(r.outputs[0].0);
        let hi = r.season.iter().cloned().fold(0.0f32, f32::max);
        let lo = r.season.iter().cloned().fold(f32::INFINITY, f32::min);
        g.class == GoodClass::Raw && !r.season.is_empty() && hi > 1.2 * lo.max(1e-3)
    }).map(|(i, _)| i).collect()
}

fn shocked(seed: u64, people: u32, shock: Shock) -> (Vec<synth::Reading>, World) {
    let (mut w, mut s) = synth::build(seed, people);
    let coin0 = w.coin();
    let base_levy = s.levy;
    let crops = harvests(&w);
    let mut halved: Vec<(usize, Vec<(GoodId, f32)>)> = Vec::new();
    let mut rows = Vec::new();
    for _ in 0..DAYS {
        let d = w.day();
        if d == SHOCK_DAY {
            match shock {
                Shock::None => {}
                Shock::ShutBiggest => {
                    // The firm that took most yesterday among those making things households eat or use up.
                    let f = w.firms.iter().filter(|f| f.open && !f.is_agency() && f.lines.iter().any(|l| w.codex.good(w.codex.recipe(l.recipe).outputs[0].0).class == GoodClass::Consumable)).max_by(|a, b| a.yesterday.revenue.total_cmp(&b.yesterday.revenue)).map(|f| f.id);
                    if let Some(f) = f { economy::close_firm(&mut w, f, "a test shut it"); }
                }
                Shock::HalveHarvest => {
                    for &i in &crops { let r = &mut w.codex.recipes[i]; halved.push((i, r.outputs.clone())); for o in r.outputs.iter_mut() { o.1 *= 0.5; } }
                }
                Shock::DoubleLevy => s.levy = 2.0 * base_levy,
            }
        }
        // The harvest is short for a fortnight, then the land yields as before.
        if d == SHOCK_DAY + 14 { for (i, o) in halved.drain(..) { w.codex.recipes[i].outputs = o; } }
        synth::day(&mut w, &mut s);
        rows.push(synth::read(&w, &s, coin0));
    }
    assert!((w.coin() - coin0 - w.flows.net()).abs() < slack(&w), "seed {seed} {shock:?}: coin made or lost outside its doors");
    (rows, w)
}

#[derive(Clone, Copy, Debug, Default)]
struct Settled { prices: f32, employed: f32, fed: f32, coin: f32, wage: f32, drift: f32 }

fn settled(rows: &[synth::Reading]) -> Settled {
    let (a, b) = (DAYS as i32 - 14, DAYS as i32 + 1);
    Settled {
        prices: mean(rows, a, b, |r| r.prices),
        employed: mean(rows, a, b, |r| r.employed),
        fed: mean(rows, a, b, |r| r.fed),
        coin: mean(rows, a, b, |r| r.coin),
        wage: mean(rows, a, b, |r| r.wage),
        // How far prices moved between the last two weeks (a trend still running shows here).
        drift: mean(rows, a + 7, b, |r| r.prices) / mean(rows, a, a + 7, |r| r.prices).max(1e-3) - 1.0,
    }
}

/// Twelve towns (three in a debug build), each run two years as founded and again with each shock at the
/// turn of the year; the second year's last fortnight is compared with the unshocked town's.
#[test]
fn stability_over_seeds_and_shocks() {
    let seeds: Vec<u64> = if cfg!(debug_assertions) { (1..=3).collect() } else { (1..=12).collect() };
    let shocks = [Shock::None, Shock::ShutBiggest, Shock::HalveHarvest, Shock::DoubleLevy];
    let results: Vec<(u64, Vec<Settled>, Vec<String>)> = std::thread::scope(|sc| {
        let hs: Vec<_> = seeds.iter().map(|&seed| sc.spawn(move || {
            let mut out = Vec::new();
            let mut bad = Vec::new();
            for sh in shocks {
                let (rows, w) = shocked(seed, 2000, sh);
                bad.extend(society::testkit::check(&w).into_iter().map(|m| format!("seed {seed} {sh:?}: {m}")));
                out.push(settled(&rows));
            }
            (seed, out, bad)
        })).collect();
        hs.into_iter().map(|h| h.join().expect("a town panicked")).collect()
    });
    println!("seed | shock        | prices employed   fed  coin  wage  drift");
    for (seed, out, _) in &results {
        for (k, s) in out.iter().enumerate() {
            println!("{seed:>4} | {:<12} | {:>6.2} {:>8.2} {:>5.2} {:>5.2} {:>5.2} {:>+6.3}", format!("{:?}", shocks[k]), s.prices, s.employed, s.fed, s.coin, s.wage, s.drift);
        }
    }
    for (seed, out, bad) in &results {
        assert!(bad.is_empty(), "{bad:?}");
        let base = out[0];
        // The town as founded settles: prices within a band of the plan's, most at work, most fed, coin held.
        assert!(base.prices > 0.6 && base.prices < 2.2, "seed {seed}: prices settled at {:.2} of the founding's", base.prices);
        assert!(base.employed > 0.5, "seed {seed}: only {:.2} at work", base.employed);
        assert!(base.fed > 0.4, "seed {seed}: only {:.2} fed", base.fed);
        assert!(base.coin > 0.8 && base.coin < 1.3, "seed {seed}: coin at {:.2} of the founding's", base.coin);
        assert!(base.drift.abs() < 0.2, "seed {seed}: prices still running ({:+.3} a week)", base.drift);
        // Each shock is got over: a fortnight to a month on, the town is near where it would have been.
        for (k, s) in out.iter().enumerate().skip(1) {
            assert!((s.prices / base.prices - 1.0).abs() < 0.3, "seed {seed} {:?}: prices {:.2} against {:.2}", shocks[k], s.prices, base.prices);
            assert!((s.employed - base.employed).abs() < 0.12, "seed {seed} {:?}: employment {:.2} against {:.2}", shocks[k], s.employed, base.employed);
        }
    }
    // How fed the town is after a shock, against where it would have been, pooled over the seeds (one draw a seed
    // leans on its luck: a town that would have been well fed has further to fall in a lean fortnight). A halved
    // harvest leaves a different town to compare with: fewer born and more dead in the lean months move the base it
    // is measured against (with `life` real, how fed a town is follows who is in it), so that shock is allowed 0.3
    // (as approved for the integration), the others 0.2.
    for (k, sh) in shocks.iter().enumerate().skip(1) {
        let fall = results.iter().map(|(_, out, _)| out[0].fed - out[k].fed).sum::<f32>() / results.len() as f32;
        let margin = if matches!(sh, Shock::HalveHarvest) { 0.3 } else { 0.2 };
        assert!(fall < margin, "{sh:?}: fed falls {fall:.2} on average over the seeds");
    }
}

/// What the books may be out by: `Flows` keeps its running totals in f64 and tallies what purses (kept in f32)
/// gain or lose to rounding, so only f64 summing is left.
fn slack(w: &World) -> f64 {
    let f = &w.flows;
    1e-3 + 1e-9 * (f.trade_in + f.trade_out + f.gate_in + f.gate_out + f.minted.abs() + f.lost.abs())
}

// ------------------------------------------------------------------ market structure

/// How a market in one good is set up for a run: how many of its makers are left standing at the founding,
/// and what stands in the way of anyone else taking it up.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Barrier { Open, NoPremises, Overhead, Zoning }

/// The good the harness works on, found by property: the consumable made by the most firms at the founding
/// whose recipe draws on no particular ground.
fn subject(w: &World) -> (GoodId, usize) {
    let mut best: Option<(usize, GoodId, usize)> = None;
    for (ri, r) in w.codex.recipes.iter().enumerate() {
        let g = r.outputs[0].0;
        if w.codex.good(g).class != GoodClass::Consumable || r.site.is_some() { continue; }
        let n = w.firms.iter().filter(|f| f.open && f.lines.iter().any(|l| l.recipe.ix() == ri)).count();
        if best.is_none_or(|b| n > b.0) { best = Some((n, g, ri)); }
    }
    let (_, g, r) = best.expect("a consumable made by somebody");
    (g, r)
}

/// No premises to be had for the recipe's kind of building: every vacant unit there is given over to living
/// in, and nothing of that kind is for sale.
fn block_premises(w: &mut World, recipe: usize) {
    let kind = w.codex.recipes[recipe].building;
    for u in w.units.iter_mut() {
        if u.tenure == Tenure::Vacant && w.buildings[u.building.ix()].kind == kind && !matches!(u.kind, UnitKind::Dwelling | UnitKind::Room) { u.kind = UnitKind::Dwelling; }
    }
    let for_sale: Vec<ParcelId> = w.housing.for_sale.clone();
    for p in for_sale { if w.parcels[p.ix()].building.is_some_and(|b| w.buildings[b.ix()].kind == kind) { w.housing.for_sale.retain(|x| *x != p); } }
}

#[derive(Clone, Copy, Debug, Default)]
struct Structure { sellers: f32, entrants: u32, price: f32, cost: f32, sold: f32, wage: f32, employers: f32, profit: f32 }

/// A town where only `keep` of the subject good's makers are left at the founding (`None`: all), run two years
/// behind the barrier; the second year's last fortnight read.
fn structure(seed: u64, keep: Option<usize>, barrier: Barrier) -> Structure {
    let (mut w, mut s) = synth::build(seed, 2000);
    let coin0 = w.coin();
    let (g, r) = subject(&w);
    let skill = w.codex.recipes[r].labour[0].0;
    let makers: Vec<FirmId> = w.firms.iter().filter(|f| f.open && f.lines.iter().any(|l| l.recipe.ix() == r)).map(|f| f.id).collect();
    if let Some(k) = keep { for f in makers.iter().skip(k) { economy::close_firm(&mut w, *f, "a test shut it"); } }
    if barrier == Barrier::Overhead { w.codex.recipes[r].overhead_hours = w.codex.recipes[r].overhead_hours.max(1.0) * 12.0; }
    if barrier == Barrier::Zoning {
        // As a zone would that holds the work's nuisance too great for everywhere but where it is done now (the
        // rules a statute's zone sets on each parcel, written here directly): `law::may_use` then refuses it.
        let kept: Vec<ParcelId> = makers.iter().take(keep.unwrap_or(usize::MAX)).flat_map(|f| w.firms[f.ix()].sites.clone()).map(|b| w.buildings[b.ix()].parcel).collect();
        let cap = w.codex.nuisance_of(RecipeId(r as u16)) - 1.0;
        for p in w.parcels.iter_mut() { if !kept.contains(&p.id) { p.zone.nuisance_max = Some(cap); } }
    }
    let first = makers.iter().take(keep.unwrap_or(usize::MAX)).copied().collect::<Vec<_>>();
    let mut acc = Structure::default();
    let mut n = 0.0;
    for _ in 0..DAYS {
        if barrier == Barrier::NoPremises { block_premises(&mut w, r); }
        synth::day(&mut w, &mut s);
        if w.day() > DAYS as i32 - 14 {
            let sellers: Vec<&Firm> = w.firms.iter().filter(|f| f.open && f.lines.iter().any(|l| l.recipe.ix() == r)).collect();
            let cost: f32 = sellers.iter().filter_map(|f| f.ext.goods.iter().find(|b| b.good == g)).map(|b| b.cost).sum::<f32>() / sellers.len().max(1) as f32;
            acc.sellers += sellers.len() as f32;
            acc.price += w.stats.price[g.ix()];
            acc.cost += cost;
            acc.sold += w.stats.sold[g.ix()];
            acc.profit += sellers.iter().map(|f| f.avg_profit).sum::<f32>() / sellers.len().max(1) as f32;
            // The wage the subject's craft is paid by its makers, and how many firms employ the craft at all.
            let ws: Vec<f32> = sellers.iter().filter_map(|f| f.wage_of(skill)).collect();
            acc.wage += ws.iter().sum::<f32>() / ws.len().max(1) as f32;
            acc.employers += w.firms.iter().filter(|f| f.open && f.staff.iter().any(|p| w.persons[p.ix()].jobs.iter().any(|e| e.firm == f.id && e.skill == skill))).count() as f32;
            n += 1.0;
        }
    }
    assert!((w.coin() - coin0 - w.flows.net()).abs() < slack(&w), "coin made or lost outside its doors");
    let entrants = w.firms.iter().filter(|f| f.open && !first.contains(&f.id) && f.lines.iter().any(|l| l.recipe.ix() == r) && keep.is_some()).count() as u32;
    let k = 1.0 / n;
    Structure { sellers: acc.sellers * k, entrants, price: acc.price * k, cost: acc.cost * k, sold: acc.sold * k, wage: acc.wage * k, employers: acc.employers * k, profit: acc.profit * k }
}

/// One maker, two, or all of them; with entry open, with no premises to be had, and with an overhead too
/// large for a small newcomer. Prices over cost, the craft's wage, how many come in.
#[test]
fn market_structure_by_sellers_and_barriers() {
    let seeds: Vec<u64> = if cfg!(debug_assertions) { vec![3] } else { vec![3, 5, 7] };
    let cases: [(Option<usize>, Barrier); 8] = [
        (None, Barrier::Open), (Some(2), Barrier::Open), (Some(2), Barrier::NoPremises), (Some(1), Barrier::Open),
        (Some(1), Barrier::NoPremises), (Some(1), Barrier::Overhead), (None, Barrier::NoPremises), (Some(1), Barrier::Zoning),
    ];
    let rows: Vec<(u64, usize, Structure)> = std::thread::scope(|sc| {
        let hs: Vec<_> = seeds.iter().flat_map(|&seed| cases.iter().enumerate().map(move |(i, (k, b))| (seed, i, *k, *b))).map(|(seed, i, k, b)| sc.spawn(move || (seed, i, structure(seed, k, b)))).collect();
        hs.into_iter().map(|h| h.join().expect("a town panicked")).collect()
    });
    println!("seed | makers at founding | barrier    | sellers entrants | price  cost  p/cost  sold/day | wage employers | profit/day");
    for (seed, i, s) in &rows {
        let (k, b) = cases[*i];
        println!("{seed:>4} | {:<18} | {:<10} | {:>7.1} {:>8} | {:>5.2} {:>5.2} {:>6.2} {:>9.1} | {:>4.2} {:>9.1} | {:>8.1}", k.map(|x| x.to_string()).unwrap_or("all".into()), format!("{b:?}"), s.sellers, s.entrants, s.price, s.cost, s.price / s.cost.max(1e-3), s.sold, s.wage, s.employers, s.profit);
    }
    // A lone maker behind a wall prices further over its cost than many makers do - over the seeds together: each
    // firm learns how its custom answers its price from a few fortnights' trials, so one town's lone maker may not
    // yet have found what its custom will bear by the time it is read (pooled; a single seed leaned on its luck).
    let markup = |i: usize| seeds.iter().map(|&seed| rows.iter().find(|(s, j, _)| *s == seed && *j == i).map(|x| x.2.price / x.2.cost.max(1e-3)).expect("ran")).sum::<f32>() / seeds.len() as f32;
    assert!(markup(4) > markup(0), "a sheltered monopoly marks up no more than many sellers ({:.2} against {:.2}, over the seeds)", markup(4), markup(0));
    for &seed in &seeds {
        let get = |i: usize| rows.iter().find(|(s, j, _)| *s == seed && *j == i).map(|x| x.2).expect("ran");
        // Behind the wall nobody comes in.
        assert_eq!(get(4).entrants, 0, "seed {seed}: someone came in with no premises to be had");
        assert_eq!(get(2).entrants, 0, "seed {seed}: someone came in with no premises to be had");
        // The zoning leaves only the survivor's own parcel open to the work: fewer come in than with no zone.
        assert!(get(7).entrants < get(3).entrants.max(1), "seed {seed}: the zoning kept nobody out");
    }
}

// ------------------------------------------------------------------ banks

#[derive(Clone, Copy, Debug, Default)]
struct BankDay { day: i32, open: bool, cash: f32, owed: f32, depositors: usize, lent: f32, loans: usize, pays: f32, charges: f32, written_off: f32 }

fn bank_day(w: &World, b: FirmId) -> BankDay {
    let f = w.firm(b);
    let bk = f.bank.clone().unwrap_or(Bank { deposits: Vec::new(), pays: 0.0, charges: 0.0 });
    let open: Vec<&Loan> = w.loans.iter().filter(|l| !l.closed && l.lender == Owner::Firm(b)).collect();
    BankDay { day: w.day(), open: f.open, cash: f.cash, owed: bk.owed(), depositors: bk.deposits.iter().filter(|(_, v)| *v > 0.01).count(), lent: open.iter().map(|l| l.principal).sum(), loans: open.len(), pays: bk.pays, charges: bk.charges, written_off: f.ext.bank.written_off }
}

/// A bank set up in the stand-in town: it takes deposits and lends; then a large borrower fails owing it much,
/// word of the loss goes round, and depositors take their coin out. Coin is conserved throughout; what the
/// bank could not pay its depositors they lose, and nothing else.
#[test]
fn a_bank_lends_then_a_loss_brings_a_run() {
    let (mut w, mut s) = synth::build(3, 2000);
    let coin0 = w.coin();
    // The richest household sets up the bank, in a vacant office or stall if there is one.
    let h = w.households.iter().filter(|h| !h.members.is_empty()).max_by(|a, b| a.money.total_cmp(&b.money)).map(|h| h.id).expect("households");
    let head = w.head_of(h).expect("a head");
    let bank = economy::found_firm(&mut w, "the Counting House", FirmKind::Private, vec![(Owner::Household(h), 1.0)], Some(head));
    w.firms[bank.ix()].bank = Some(Bank { deposits: Vec::new(), pays: 0.0005, charges: 0.002 });
    if let Some(u) = w.units.iter().find(|u| u.tenure == Tenure::Vacant && !matches!(u.kind, UnitKind::Dwelling | UnitKind::Room)).map(|u| u.id) { let ask = w.units[u.ix()].ask; society::housing::lease(&mut w, u, bank, ask); }
    let stake = 0.5 * w.households[h.ix()].money;
    w.transfer(Owner::Household(h), Owner::Firm(bank), stake);
    let mut days: Vec<BankDay> = Vec::new();
    for _ in 0..21 { synth::day(&mut w, &mut s); days.push(bank_day(&w, bank)); }
    let before = *days.last().expect("days");
    assert!(before.depositors > 0 && before.owed > 0.0, "nobody put coin by: {before:?}");
    // A large borrower: the bank lends it most of what it holds; the coin goes out of the firm (spent on a
    // venture that comes to nothing), and the firm shuts owing it.
    let borrower = w.firms.iter().filter(|f| f.open && f.bank.is_none() && !f.is_agency() && f.id != bank && !f.lines.is_empty()).max_by(|a, b| a.cash.total_cmp(&b.cash)).map(|f| f.id).expect("a firm");
    let big = 0.8 * w.firms[bank.ix()].cash;
    let loan = economy::lend(&mut w, Owner::Firm(bank), Owner::Firm(borrower), big, 0.002, big / 8.0, None).expect("lent");
    let gone = w.firms[borrower.ix()].cash;
    let sink_to = w.households.iter().filter(|x| !x.members.is_empty() && x.id != h).map(|x| x.id).next().expect("someone");
    w.transfer(Owner::Firm(borrower), Owner::Household(sink_to), gone);
    economy::close_firm(&mut w, borrower, "its venture came to nothing");
    assert!(w.loans[loan.ix()].closed, "the loan stands open after its borrower shut");
    for _ in 0..21 { synth::day(&mut w, &mut s); days.push(bank_day(&w, bank)); }
    println!("day open   cash   owed depositors   lent loans  pays/wk charges/wk written_off");
    for d in &days { println!("{:>3} {:>5} {:>6.0} {:>6.0} {:>10} {:>6.0} {:>5} {:>8.4} {:>10.4} {:>11.0}", d.day, d.open, d.cash, d.owed, d.depositors, d.lent, d.loans, d.pays * 7.0, d.charges * 7.0, d.written_off); }
    let after = *days.last().expect("days");
    let peak_loss = days.iter().map(|d| d.written_off).fold(0.0, f32::max);
    assert!(peak_loss > 0.0, "the loss was never written off");
    // The depositors took their coin out (or the bank failed paying them).
    assert!(!after.open || after.owed < 0.5 * before.owed, "no run: owed {:.0} before, {:.0} after", before.owed, after.owed);
    let failed = w.chronicle.iter().any(|c| c.text.contains("could not pay its depositors"));
    println!("failed: {failed}; deposits before the loss {:.0}, after {:.0}", before.owed, after.owed);
    assert!((w.coin() - coin0 - w.flows.net()).abs() < slack(&w), "coin made or lost outside its doors");
    let bad = society::testkit::check(&w);
    assert!(bad.is_empty(), "{bad:?}");
}

/// What a person-day of the economy costs, in a town of two thousand and one of ten thousand.
#[test]
#[ignore]
fn timing() {
    for people in [2000u32, 10000] {
        let (mut w, mut s) = synth::build(3, people);
        let (mut econ, mut total, mut pd) = (0u128, 0u128, 0u64);
        for d in 0..28 {
            synth::day(&mut w, &mut s);
            if d >= 7 { econ += s.econ_ns; total += s.total_ns; pd += w.persons.iter().filter(|p| p.present).count() as u64; }
        }
        println!("{people:>6} people, {} firms: economy {:.2} us a person-day; the whole stand-in day {:.2} us", w.firms.iter().filter(|f| f.open).count(), econ as f64 / pd as f64 / 1000.0, total as f64 / pd as f64 / 1000.0);
        let all: u128 = s.parts.iter().sum();
        println!("        by part (morning, slots, close, seeking, shopping, services): {:?}", s.parts.iter().map(|x| format!("{:.0}%", 100.0 * *x as f64 / all.max(1) as f64)).collect::<Vec<_>>());
    }
}
