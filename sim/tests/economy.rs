//! The economy in a stand-in town (`economy::synth`): stability over seeds and shocks, market structure,
//! banks, and what it costs per person-day.
use society::economy::{self, synth};
use society::types::*;
use society::codex::Want;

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
    assert!((w.coin() - coin0 - w.flows.net()).abs() < 1.0, "coin made or lost outside its doors: {} vs {}", w.coin() - coin0, w.flows.net());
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
    for d in 0..56 {
        synth::day(&mut w, &mut s);
        let mut line = format!("d{d:>2} fed {:.2} |", s.fed);
        for g in &goods {
            let fs: f32 = w.firms.iter().filter(|f| f.open).map(|f| f.has(*g)).sum();
            let hs: f32 = w.households.iter().map(|h| h.has(*g)).sum();
            let hands: usize = w.firms.iter().filter(|f| f.open && f.lines.iter().any(|l| w.codex.recipe(l.recipe).outputs[0].0 == *g)).map(|f| f.staff.len()).sum();
            let want: u16 = w.firms.iter().filter(|f| f.open && f.lines.iter().any(|l| w.codex.recipe(l.recipe).outputs[0].0 == *g)).map(|f| f.wanted.iter().map(|x| x.1).sum::<u16>()).sum();
            line += &format!(" {} st{:.0}/{:.0} sold{:.0} p{:.2} h{} w{} |", &w.codex.good(*g).name[..4.min(w.codex.good(*g).name.len())], fs, hs, w.stats.sold[g.ix()], w.stats.price[g.ix()] / w.codex.good(*g).base_price.max(1e-3), hands, want);
        }
        println!("{line}");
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
