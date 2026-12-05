//! Monetary policy (`Task::Policy`): a central bank's governor - the holder of the office at its head - reads
//! each week what the bank can see against the mandate the law gives it, sets the daily rate the bank lends at
//! (within the bounds the law sets; it pays half of it on deposits), and issues coin into the bank's till or
//! withdraws it from there (`World::mint`/`World::sink` through the mint's door), up to the law's weekly limit.
//!
//! What the bank can see: the town's prices and what sold (`Stats::price`, `Stats::sold`), weighed in a basket fixed
//! by what sold the week it first looked; the share of working-age adults without work; the price of a pegged good.
//! How hard the governor leans against what they see is theirs (`decide::monetary_stance`): the reading of anyone
//! (with its error) and their caution. A bank with nobody at its head holds its rate and issues nothing. A governor
//! with a long term who may be removed only with difficulty is as independent as the law makes them.
use crate::statute::{Mandate, Task};
use crate::types::*;
use serde::{Deserialize, Serialize};

/// Weekly levels of the basket kept.
const LEVELS: usize = 12;
/// Decisions kept for the record.
const DECISIONS: usize = 12;
/// The misses from the mandate that count as a full gap (-1..=1 before the governor's reading): five points of
/// yearly price rise, five of joblessness, a tenth of the peg.
const PRICE_SPAN: f32 = 0.05;
const JOBS_SPAN: f32 = 0.05;
const PEG_SPAN: f32 = 0.1;
/// How far a full lean moves the rate, as a share of the band the law allows.
const RATE_STEP: f32 = 0.25;

/// A central bank's policy as it stands.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Policy {
    pub firm: FirmId,
    /// The daily rate it lends at now.
    pub rate: f32,
    /// What each good weighs in its basket (what sold the week it first looked).
    #[serde(default)]
    pub basket: Vec<f32>,
    /// The basket's price, weekly: (day, level).
    #[serde(default)]
    pub levels: Vec<(i32, f32)>,
    /// Coin issued and withdrawn since it began.
    #[serde(default)]
    pub issued: f32,
    #[serde(default)]
    pub withdrawn: f32,
    #[serde(default)]
    pub last_day: i32,
    /// Its latest decisions: (day, what it saw against the mandate, the gap (+ too loose), the rate set, coin issued (+) or withdrawn (-)).
    #[serde(default)]
    pub decisions: Vec<(i32, f32, f32, f32, f32)>,
}

/// The rate a central bank lends at now, if `firm` is one.
pub fn policy_rate(w: &World, firm: FirmId) -> Option<f32> { w.public.policies.iter().find(|p| p.firm == firm).map(|p| p.rate) }

fn level(w: &World, basket: &[f32]) -> f32 {
    let (mut s, mut n) = (0.0, 0.0);
    for (g, wt) in basket.iter().enumerate() { if let Some(p) = w.stats.price.get(g) { s += wt * p; n += wt; } }
    if n > 0.0 { s / n } else { 0.0 }
}

/// Weekly: each central bank's governor reads what the bank sees and decides.
pub(super) fn morning(w: &mut World) {
    let day = w.day();
    for i in 0..w.polity.agencies.len() {
        let a = w.polity.agencies[i].clone();
        if a.dissolved || !w.firms.get(a.firm.ix()).is_some_and(|f| f.open) { continue; }
        let Some((mandate, lo, hi, issue)) = a.def.tasks.iter().find_map(|t| match t { Task::Policy { mandate, rate_min, rate_max, issue } => Some((mandate.clone(), *rate_min, *rate_max, *issue)), _ => None }) else { continue };
        let (lo, hi) = (lo.min(hi), hi.max(lo));
        let k = match w.public.policies.iter().position(|p| p.firm == a.firm) {
            Some(k) => k,
            None => {
                let start = a.def.tasks.iter().find_map(|t| match t { Task::Lend { rate, .. } => Some(*rate), _ => None }).unwrap_or((lo + hi) / 2.0).clamp(lo, hi);
                w.public.policies.push(Policy { firm: a.firm, rate: start, basket: Vec::new(), levels: Vec::new(), issued: 0.0, withdrawn: 0.0, last_day: day - DAYS_PER_WEEK as i32, decisions: Vec::new() });
                w.public.policies.len() - 1
            }
        };
        let p = &w.public.policies[k];
        let mut rate = p.rate.clamp(lo, hi);
        if day - p.last_day < DAYS_PER_WEEK as i32 { set_bank(w, a.firm, rate); continue; }
        // What the bank sees.
        if p.basket.is_empty() || p.basket.len() != w.stats.price.len() {
            let sold = w.stats.sold.clone();
            let basket = if sold.iter().sum::<f32>() > 0.0 && sold.len() == w.stats.price.len() { sold } else { vec![1.0; w.stats.price.len()] };
            w.public.policies[k].basket = basket;
        }
        let now = level(w, &w.public.policies[k].basket);
        let p = &mut w.public.policies[k];
        p.last_day = day;
        p.levels.push((day, now));
        if p.levels.len() > LEVELS { p.levels.remove(0); }
        let levels = p.levels.clone();
        let (seen, gap) = match &mandate {
            Mandate::Prices { target } => {
                // The yearly rise: from the oldest level within the last year to now.
                let year = DAYS_PER_YEAR as i32;
                let Some(&(d0, l0)) = levels.iter().find(|(d, _)| day - *d <= year && *d < day) else { set_bank(w, a.firm, rate); continue };
                if l0 <= 0.0 || now <= 0.0 { set_bank(w, a.firm, rate); continue; }
                let rise = (now / l0).powf(year as f32 / (day - d0) as f32) - 1.0;
                (rise, (rise - target) / PRICE_SPAN)
            }
            Mandate::Employment { target } => { let u = w.stats.unemployment; (u, (target - u) / JOBS_SPAN) }
            Mandate::Peg { good, price } => {
                let Some(g) = w.codex.good_named(good) else { set_bank(w, a.firm, rate); continue };
                let at = w.stats.price.get(g.ix()).copied().unwrap_or(*price);
                (at, if *price > 0.0 { (at - price) / price / PEG_SPAN } else { 0.0 })
            }
        };
        // The governor decides; with nobody at the head, nothing changes.
        let governor = w.polity.office_by_name(a.jur, &a.def.head).and_then(|o| match w.polity.office(o).holder { Some(crate::polity::Actor::Person(g)) => Some(g), _ => None }).filter(|g| w.persons[g.ix()].present);
        let Some(g) = governor else { set_bank(w, a.firm, rate); continue };
        let stance = crate::decide::monetary_stance(w, g, gap.clamp(-3.0, 3.0));
        let was = rate;
        rate = (rate + stance * RATE_STEP * (hi - lo)).clamp(lo, hi);
        let mut moved = 0.0;
        if issue > 0.0 {
            let want = -stance * issue;
            if want > 0.0 { moved = w.mint(Owner::Firm(a.firm), want, Door::Mint); }
            else if want < 0.0 { moved = -w.sink(Owner::Firm(a.firm), -want, Door::Mint); }
        }
        let p = &mut w.public.policies[k];
        p.rate = rate;
        if moved > 0.0 { p.issued += moved; } else { p.withdrawn -= moved; }
        p.decisions.push((day, seen, gap, rate, moved));
        if p.decisions.len() > DECISIONS { p.decisions.remove(0); }
        set_bank(w, a.firm, rate);
        if (rate - was).abs() > 1e-6 || moved.abs() > 0.01 {
            let what = match &mandate {
                Mandate::Prices { target } => format!("prices rising {:.1}% a year against a mandate of {:.1}%", seen * 100.0, target * 100.0),
                Mandate::Employment { target } => format!("{:.1}% out of work against a mandate of {:.1}%", seen * 100.0, target * 100.0),
                Mandate::Peg { good, price } => format!("{good} at {seen:.2} against a peg of {price:.2}"),
            };
            let verb = if rate > was + 1e-6 { "raised" } else if rate < was - 1e-6 { "lowered" } else { "held" };
            let coin = if moved > 0.01 { format!(" and issued {moved:.0} coins") } else if moved < -0.01 { format!(" and withdrew {:.0} coins", -moved) } else { String::new() };
            let office = a.def.head.trim().to_string();
            w.chronicle_about("economy", format!("The {office}, seeing {what}, {verb} the {}'s rate to {:.2}% a day{coin}.", a.def.name, rate * 100.0), vec![g], a.created_by);
        }
    }
}

/// A central bank that takes deposits pays half its rate on them, and charges its rate.
fn set_bank(w: &mut World, firm: FirmId, rate: f32) {
    if let Some(b) = w.firms[firm.ix()].bank.as_mut() { b.pays = rate / 2.0; b.charges = rate.max(b.pays); }
}
