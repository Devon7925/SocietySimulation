//! Headless runner, used for calibration and profiling:
//!
//! `cargo run --release --bin run -- [seed] [days] [print-every] [chronicle-lines] [flags...]`
//!
//! Prints a line of town statistics every `print-every` days and the last
//! `chronicle-lines` of the chronicle. Flags (any order, after the numbers):
//!
//! * `firms`    a table of every firm at each printed day
//! * `flows`    treasury revenue and spending, and where coin entered and left
//! * `jobless`  who is without work, and why (reservation wage against the best offer)
//! * `people`   distribution of wellbeing parts, trust, protest arithmetic
//! * `time`     wall-clock per phase of the day (and time spent inside forecasts)
//! * `nolaw`    switch off townspeople's own legislation (`Settings::npc_legislation`)
//! * `elect`    hand the town to an elected council on day 1, so townspeople legislate
//! * `seeds=a-b` run seeds a..=b and print one summary line each (no daily table)
//! * `starve` / `triple`  on day 57 strike out the tithe / add two more tenths to it (does the town respond?)
//! * `minwage`  on day 57 a minimum wage of 13 coins; `shock` on day 57 the brewery and a workshop are abandoned
//! * `ban` / `fee` / `fee=N`  from day 1 nobody may take business premises / only holders of a 400-coin (N-coin) licence may
//! * `detect`   who keeps the books and walks the beat, and what a tax evader reckons their chances are
//! * `aleban`   on day 29 the Sovereign decrees a ban on ale (does a single hated law bring a rising?)
//! * `oppress`  on day 29 the Sovereign decrees a tithe of two-thirds, a curfew and a ban on ale together
//! * `weakwatch` with either of the two above: the watch's pay is cut to one coin a day the same morning
//! * `unrest`   at each printed day: who is aggrieved, who is out, and against what
use society::statute::*;
use society::types::*;
use society::{demography, economy, engine, enforce, gov, law, life, research, stats, worldgen};
use std::time::{Duration, Instant};

/// All the coin in town: purses, tills and treasuries.
fn coin(w: &World) -> f64 {
    w.households.iter().map(|h| h.money as f64).sum::<f64>() + w.firms.iter().map(|f| f.cash as f64).sum::<f64>() + w.polity.jurisdictions.iter().map(|j| j.treasury as f64).sum::<f64>()
}
/// Coin that has entered (+) or left (-) through the doors meant for it.
fn flows(w: &World) -> f64 {
    w.econ.trader_bought as f64 - w.econ.trader_sold as f64 + w.law.minted as f64 + w.demo.coin_in as f64 - w.demo.coin_out as f64 - w.research.materials as f64
}

fn firm_table(w: &World) {
    println!("    {:<22} {:>3} {:>3} {:>6} {:>6} {:>6} {:>6} {:>6} {:>6} {:>6} {:>6} {:>6} {:>5}", "firm", "n", "vac", "cash", "stock", "price", "offer", "wageμ", "prod", "sold", "profit", "mrp", "eff");
    for f in &w.firms {
        if !f.open && f.workers.is_empty() { continue; }
        let wages: Vec<f32> = f.workers.iter().filter_map(|p| w.person(*p).job.as_ref()).filter(|j| !j.owner).map(|j| j.wage).collect();
        let mean = if wages.is_empty() { 0.0 } else { wages.iter().sum::<f32>() / wages.len() as f32 };
        let eff = if f.workers.is_empty() { 0.0 } else { f.workers.iter().map(|p| w.person(*p).work.effort).sum::<f32>() / f.workers.len() as f32 };
        println!("    {:<22} {:>3} {:>3} {:>6.0} {:>6.1} {:>6.2} {:>6.2} {:>6.2} {:>6.1} {:>6.1} {:>6.1} {:>6.1} {:>5.2}{}", f.name.chars().take(22).collect::<String>(), f.workers.len(), f.vacancies, f.cash, f.stock, f.sell_price, f.wage_offer, mean, f.yesterday.produced, f.yesterday.sold, f.avg_profit, f.econ.mrp, eff, if f.open { "" } else { " (shut)" });
    }
    let food: f32 = w.households.iter().map(|h| h.stock[0]).sum();
    let wares: f32 = w.households.iter().map(|h| h.stock[2]).sum();
    println!("    larders: food {:.0} wares {:.0}; trader mult {:?}; rent {:.2}", food, wares, w.econ.trader_mult, w.stats.median_rent);
}

fn jobless_table(w: &World) {
    let day = w.day();
    for p in w.persons.iter().filter(|p| p.present && p.job.is_none()) {
        let age = p.age_on(day);
        if !(ADULT_AGE..62.0).contains(&age) { continue; }
        let res = economy::reservation_wage(w, p.id);
        let best = economy::best_vacancy(w, p.id, 0.0);
        let h = w.household(p.household);
        println!("    {:<20} age {:>2.0} dil {:.2} money {:>5.0} unearned {:>4.1} reserve {:>5.2} best offer {}", p.full_name(), age, p.prefs[Pref::Diligence], h.money, p.income.unearned_avg, res, best.map(|(f, _, net)| format!("{net:.2} at {}", w.firm(f).name)).unwrap_or_else(|| "none".into()));
    }
}

fn people_table(w: &World) {
    let adults = w.present_adults();
    let n = adults.len().max(1) as f32;
    let mut parts = [0.0f32; N_WANTS];
    for p in &adults { for k in 0..N_WANTS { parts[k] += w.person(*p).wellbeing.parts[k] / n; } }
    let names: Vec<String> = ALL_PREFS.iter().take(N_WANTS).enumerate().map(|(k, p)| format!("{} {:+.2}", p.name(), parts[k])).collect();
    println!("    parts: {}", names.join(", "));
    let aggrieved = adults.iter().filter(|p| gov::grievance(w, **p) >= 0.15).count();
    let staked = adults.iter().filter(|p| gov::stake_in_change(w, **p) > 0.1).count();
    let low_trust = adults.iter().filter(|p| w.person(**p).trust < 0.35).count();
    let hungry = w.persons.iter().filter(|p| p.present && p.needs.hunger > 80.0).count();
    let sick = w.persons.iter().filter(|p| p.present && p.needs.health < 55.0).count();
    println!("    aggrieved {aggrieved}, with a stake in change {staked}, trust<0.35 {low_trust}, hungry {hungry}, unwell {sick}, protest streak {}, share out yesterday {:.2}", w.gov.unrest.streak, w.gov.unrest.share_yesterday);
    for s in w.statutes.iter().filter(|s| s.is_active()) {
        println!("    \"{}\": approval {:+.2} flout {:.2} off {} pun {} evaded {:.0} rev {:.0} paid {:.0}", s.title, s.stats.approval, s.stats.flout_rate, s.stats.offences, s.stats.punished, s.stats.evaded, s.stats.revenue, s.stats.paid_out);
    }
}

#[derive(Default)]
struct Clock { parts: Vec<(&'static str, Duration)>, forks: u32 }
impl Clock {
    fn add(&mut self, name: &'static str, d: Duration) {
        match self.parts.iter_mut().find(|(n, _)| *n == name) { Some(e) => e.1 += d, None => self.parts.push((name, d)) }
    }
}

/// `engine::step`, phase by phase, with a stopwatch on each (kept in step with `engine.rs`).
fn timed_step(w: &mut World, c: &mut Clock) {
    macro_rules! t { ($name:expr, $e:expr) => {{ let t0 = Instant::now(); $e; c.add($name, t0.elapsed()); }}; }
    let day = w.day();
    let forks0 = w.forecast.forks_run;
    if w.day_begun != day {
        w.day_begun = day;
        w.forecast.forks_today = 0;
        t!("stats", stats::refresh(w));
        t!("demography", demography::start_of_day(w));
        t!("law", law::start_of_day(w));
        t!("enforce", enforce::start_of_day(w));
        t!("assess", society::assess::start_of_day(w));
        t!("economy", economy::start_of_day(w));
        t!("research", research::start_of_day(w));
        t!("gov", gov::start_of_day(w));
        t!("life", life::start_of_day(w));
    }
    t!("law", law::on_slot(w));
    let t0 = Instant::now();
    let mut i = 0;
    while i < w.persons.len() {
        if w.persons[i].present { life::update_person(w, PersonId(i as u32)); }
        i += 1;
    }
    c.add("life (people)", t0.elapsed());
    t!("economy", economy::on_slot(w));
    t!("enforce", enforce::on_slot(w));
    t!("gov", gov::on_slot(w));
    if w.slot_of_day() == SLOTS_PER_DAY - 1 {
        t!("research", research::end_of_day(w));
        t!("economy", economy::end_of_day(w));
        t!("law", law::end_of_day(w));
        stats::count_day(w);
        t!("life (night)", life::end_of_day(w));
        t!("gov", gov::end_of_day(w));
        t!("stats", stats::end_of_day(w));
    }
    w.slot += 1;
    c.forks += w.forecast.forks_run - forks0;
}

/// A founding reform for the `elect` flag: an elected council that makes the laws.
fn elected_council() -> Statute {
    let open = Selection::Election { method: VoteMethod::Plurality, franchise: "is_adult".into(), weight: "1".into(), candidacy: "is_adult".into() };
    let mut s = Statute::draft("The Council", vec![
        Clause::Body(society::statute::BodyDef { name: "Council".into(), seats: 5, selection: open, term_days: 56, salary: 1.0, eligibility: "is_adult".into(), by_ward: false }),
        Clause::Procedure(ProcedureDef { constitutional: false, proposers: vec![Proposer::Body { name: "Council".into() }], steps: vec![Step::Body { name: "Council".into(), threshold: 0.5 }], veto: None }),
    ]);
    s.summary = "An elected council of five makes the town's laws.".into();
    s
}

/// The decrees of the `aleban` and `oppress` flags.
fn decree_of(title: &str, summary: &str, clauses: Vec<Clause>) -> Statute {
    let mut s = Statute::draft(title, clauses);
    s.summary = summary.into();
    s
}
fn ban(label: &str, action: Action, when: &str, fine: &str) -> Clause {
    Clause::Conduct(Conduct { label: label.into(), mode: Mode::Forbid, action, who: "true".into(), when: when.into(), place: String::new(), hours_per_week: 0.0, sanction: Sanction { fine: fine.into(), ..Default::default() } })
}
fn hard_decrees(w: &mut World, oppress: bool, weak_watch: bool) {
    let mut laws = vec![decree_of("A ban on ale", "Nobody may drink ale; fine 8.", vec![ban("ale", Action::Consume, "good == \"ale\"", "8")])];
    if oppress {
        laws.push(decree_of("A curfew", "Nobody may be out of doors at night; fine 8.", vec![ban("curfew", Action::BeOutside, "is_night", "8")]));
        laws.push(decree_of("The Great Tithe", "A further 57 parts in a hundred of everyone's income go to the treasury: two-thirds in all.", vec![Clause::Levy(Levy { label: "great tithe".into(), base: LevyBase::Income, rate: "0.567".into(), who: "true".into(), good: None, evasion_fine_multiple: 2.0, evasion_jail_days: 0.0 })]));
    }
    if weak_watch {
        let def = w.polity.units.iter().find(|u| !u.disbanded).map(|u| u.def.clone());
        if let Some(d) = def { laws.push(decree_of("The Watch on Short Pay", "The watch is to serve for one coin a day.", vec![Clause::Unit(UnitDef { wage: 1.0, ..d })])); }
    }
    // As the player would: by the Sovereign's own decree, with the Sovereign's name on it.
    for s in laws { if gov::introduce(w, s.clone(), society::polity::Actor::Player, society::polity::BillKind::Enact, None).is_err() { law::enact(w, s, "decree"); } }
}

/// Who is aggrieved, who is out, and against what.
fn unrest_table(w: &World) {
    let adults = w.present_adults();
    let u = &w.gov.unrest;
    let g: Vec<f32> = adults.iter().map(|p| gov::grievance(w, *p)).collect();
    let mean = g.iter().sum::<f32>() / g.len().max(1) as f32;
    let staked = adults.iter().filter(|p| gov::stake_in_change(w, **p) > 0.1).count();
    let out = adults.iter().filter(|p| w.person(**p).civic.days_out > 0).count();
    println!("    unrest: grievance mean {mean:.2}, over 0.25: {}; with a stake {staked}; out yesterday {out} ({:.2}); streak {}; risings {} (toppled {})", g.iter().filter(|x| **x >= 0.25).count(), u.share_yesterday, u.streak, u.risings, u.toppled);
    for s in w.statutes.iter().filter(|s| s.is_active()) {
        let against = adults.iter().filter(|p| w.person(**p).opinion(s.id).unwrap_or(0.0) < -0.2).count();
        println!("      \"{}\": approval {:+.2}, {against} against, flout {:.2}, offences {} punished {}", s.title, s.stats.approval, s.stats.flout_rate, s.stats.offences, s.stats.punished);
    }
}

struct Summary { pop: u32, wage: f32, food: f32, unemp: f32, treasury: f32, well: f32, protesters: u32, risings: u32, deaths_hunger: u32, evictions: u32, max_unemp: f32, min_treasury: f32 }

fn detect_table(w: &World) {
    let Some(st) = w.statutes.iter().find(|s| s.title.contains("Tithe")) else { return };
    let clerks = enforce::clerks_of(w, st.jur);
    let watch = enforce::enforcers_of(w, st.jur);
    let name = |p: &PersonId| { let x = w.person(*p); format!("{} (dil {:.2} conf {:.2} trust {:.2} unpaid {})", x.full_name(), x.prefs[Pref::Diligence], x.prefs[Pref::Conformity], x.trust, x.work.unpaid_days) };
    println!("      clerks: {:?}", clerks.iter().map(name).collect::<Vec<_>>());
    println!("      watch: {:?}", watch.iter().map(name).collect::<Vec<_>>());
    let adults = w.present_adults();
    let mut ds: Vec<f32> = adults.iter().map(|p| enforce::detection_chance(w, *p, st.id, w.home_of(*p).unwrap_or(w.person(*p).loc), society::enforce::Trail::Paper)).collect();
    ds.sort_by(|a, b| a.total_cmp(b));
    let ev = adults.iter().filter(|p| !w.person(**p).fiscal.evading.is_empty()).count();
    if !ds.is_empty() { println!("      paper detection: min {:.2} median {:.2} max {:.2}; evading {} of {}", ds[0], ds[ds.len() / 2], ds[ds.len() - 1], ev, adults.len()); }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let nums: Vec<u64> = args.iter().filter_map(|s| s.parse().ok()).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let seed = nums.first().copied().unwrap_or(1);
    let days = nums.get(1).copied().unwrap_or(30) as u32;
    let every = nums.get(2).copied().unwrap_or(1).max(1) as u32;
    let lines = nums.get(3).copied().unwrap_or(15) as usize;
    let seeds: Vec<u64> = match args.iter().find_map(|a| a.strip_prefix("seeds=")) {
        Some(r) => { let (a, b) = r.split_once('-').unwrap_or((r, r)); (a.parse().unwrap_or(1)..=b.parse().unwrap_or(1)).collect() }
        None => vec![seed],
    };
    let many = seeds.len() > 1;
    for seed in seeds {
        let mut w = worldgen::generate(seed);
        if flag("nolaw") { w.settings.npc_legislation = false; }
        if flag("elect") { law::enact(&mut w, elected_council(), "founding charter"); }
        if !many { println!("{} - seed {seed}: {} people, {} households, {} firms, {} places", w.town_name, w.present().len(), w.households.len(), w.firms.len(), w.places.len()); }
        if flag("census") {
            let day = w.day();
            let age = |p: &Person| p.age_on(day);
            let kids = w.persons.iter().filter(|p| age(p) < ADULT_AGE).count();
            let small = w.persons.iter().filter(|p| age(p) < 12.0).count();
            let old = w.persons.iter().filter(|p| age(p) >= 62.0).count();
            let working: Vec<&Person> = w.persons.iter().filter(|p| (ADULT_AGE..62.0).contains(&age(p))).collect();
            let owners = working.iter().filter(|p| p.job.as_ref().map(|j| j.owner).unwrap_or(false)).count();
            let hands = working.iter().filter(|p| p.job.as_ref().map(|j| !j.owner).unwrap_or(false)).count();
            let idle = working.iter().filter(|p| p.job.is_none()).count();
            let staff: Vec<String> = w.firms.iter().map(|f| format!("{}{}", &f.kind.name()[..2], f.workers.len())).collect();
            println!("seed {seed}: {} people; {kids} under 16 ({small} under 12), {old} over 62; working age {}: {owners} owners, {hands} hands, {idle} idle; firms {}", w.persons.len(), working.len(), staff.join(" "));
            if many { continue; }
        }
        let coin0 = coin(&w);
        let mut clock = Clock::default();
        let (mut slowest, mut over) = (0.0f64, 0u32);
        let t = Instant::now();
        if !many { println!("{:>4} {:>4} {:>6} {:>6} {:>6} {:>5} {:>5} {:>6} {:>6} {:>6} {:>6} {:>7} {:>5} {:>4} {:>4} {:>4} {:>4}", "day", "pop", "well", "trust", "wage", "unemp", "gini", "food", "wood", "wares", "ale", "treas", "money", "off", "pun", "home", "prot"); }
        let mut sum = Summary { pop: 0, wage: 0.0, food: 0.0, unemp: 0.0, treasury: 0.0, well: 0.0, protesters: 0, risings: 0, deaths_hunger: 0, evictions: 0, max_unemp: 0.0, min_treasury: f32::MAX };
        let (mut rev, mut spend) = (0.0f32, 0.0f32);
        let mut prot_peak = 0u32;
        let (mut made, mut sold) = ([0.0f32; 5], [0.0f32; 5]);
        let (mut bought0, mut sold0) = (0.0f32, 0.0f32);
        // More scratch experiments (see the header): a ban or a fee on taking business premises from day 1,
        // a minimum wage and the loss of two firms two months in.
        let decree = |w: &mut World, json: &str| { let s: Statute = serde_json::from_str(json).expect("a statute"); law::enact(w, s, "decree"); };
        if flag("ban") { decree(&mut w, r#"{"title":"No New Trades","summary":"Nobody may take business premises.","jurisdiction":"","clauses":[{"type":"conduct","mode":"forbid","action":"own_property","who":"true","when":"property_type != 'home'","sanction":{"fine":"400","jail_days":14,"confiscate":true}},{"type":"instrument","kind":"registry","of":"property"},{"type":"clerks","count":2,"wage":12}]}"#); }
        let fee = args.iter().find_map(|a| a.strip_prefix("fee=")).map(|x| x.to_string()).or_else(|| flag("fee").then(|| "400".to_string()));
        if let Some(fee) = fee { decree(&mut w, &r#"{"title":"The Trade Licence","summary":"Business premises only for those who buy a licence.","jurisdiction":"","clauses":[{"type":"status","name":"trade_licence","description":"May take business premises","gain":[{"by":"purchase","fee":"FEE","who":"is_adult"}]},{"type":"conduct","mode":"forbid","action":"own_property","who":"!has('trade_licence')","when":"property_type != 'home'","sanction":{"fine":"200"}}]}"#.replace("FEE", &fee)); }
        for d in 0..days {
            if d == 56 && flag("minwage") { decree(&mut w, r#"{"title":"A High Floor","summary":"Nobody may be paid less than 13 coins a day.","jurisdiction":"","clauses":[{"type":"price","target":"wage","min":"13","max":"","who":"is_adult","sanction":{"fine":"30"}}]}"#); }
            if d == 56 && flag("shock") {
                // The brewery and one workshop are given up by their owners: everyone is out, the doors are shut.
                let today = w.day();
                for kind in [FirmKind::Brewery, FirmKind::Workshop] {
                    let Some(fi) = w.firms.iter().position(|f| f.kind == kind && f.open) else { continue };
                    for p in w.firms[fi].workers.clone() { economy::leave_job(&mut w, p, "The business has shut."); }
                    let f = &mut w.firms[fi];
                    f.workers.clear();
                    f.manager = None;
                    f.open = false;
                    f.vacancies = 0;
                    f.econ.closed_day = today;
                    f.econ.given_up = true;
                }
            }
            // Scratch experiments in responsiveness, two months in: the tithe struck out, or trebled.
            if d == 56 && (flag("starve") || flag("triple")) {
                let tithe = w.statutes.iter().find(|s| s.title == "The Tithe" && s.is_active()).map(|s| s.id);
                if let Some(id) = tithe {
                    if flag("starve") { law::repeal(&mut w, id, "decree"); }
                    if flag("triple") {
                        let mut s = Statute::draft("The Heavier Tithe", vec![Clause::Levy(Levy { label: "second and third tenths".into(), base: LevyBase::Income, rate: "0.2".into(), who: "true".into(), good: None, evasion_fine_multiple: 2.0, evasion_jail_days: 0.0 })]);
                        s.summary = "Two more tenths of everyone's income go to the treasury.".into();
                        law::enact(&mut w, s, "decree");
                    }
                }
            }
            if d == 28 && (flag("aleban") || flag("oppress")) { hard_decrees(&mut w, flag("oppress"), flag("weakwatch")); }
            for _ in 0..SLOTS_PER_DAY {
                let t0 = Instant::now();
                if flag("time") { timed_step(&mut w, &mut clock); } else { engine::step(&mut w); }
                let dt = t0.elapsed().as_secs_f64() * 1000.0;
                if dt > slowest { slowest = dt; }
                if dt > 60.0 { over += 1; }
                if w.slot_of_day() == 14 * SLOTS_PER_HOUR { prot_peak = prot_peak.max(w.persons.iter().filter(|p| p.present && p.civic.protesting).count() as u32); }
            }
            for f in &w.firms {
                let k = match f.kind { FirmKind::Farm => 0, FirmKind::Lumberyard => 1, FirmKind::Workshop => 2, FirmKind::Brewery => 3, FirmKind::Tavern => 4, _ => continue };
                made[k] += f.yesterday.produced;
                sold[k] += f.yesterday.sold;
            }
            let Some(s) = w.history.last().cloned() else { continue };
            rev += s.revenue;
            spend += s.spending;
            sum.max_unemp = sum.max_unemp.max(s.unemployment);
            sum.min_treasury = sum.min_treasury.min(s.treasury);
            if (d + 1) % every == 0 && !many {
                println!("{:>4} {:>4} {:>6.3} {:>6.2} {:>6.2} {:>5.2} {:>5.2} {:>6.2} {:>6.2} {:>6.2} {:>6.2} {:>7.0} {:>5.0} {:>4} {:>4} {:>4} {:>4}", s.day + 1, s.population, s.mean_wellbeing, s.trust, s.median_wage, s.unemployment, s.gini, s.price[0], s.price[1], s.price[2], s.price[3], s.treasury, s.money_supply, s.offences, s.punished, s.homeless, prot_peak);
                if flag("flows") {
                    println!("    treasury: revenue {:.1}/day spending {:.1}/day over the last {every} days; trader bought {:.0} sold {:.0}; minted {:.0}; migrants in {:.0} out {:.0}; materials {:.0}; unaccounted {:+.2}", rev / every as f32, spend / every as f32, w.econ.trader_bought, w.econ.trader_sold, w.law.minted, w.demo.coin_in, w.demo.coin_out, w.research.materials, coin(&w) - coin0 - flows(&w));
                    let hh: f32 = w.households.iter().map(|h| h.money).sum();
                    let firms: f32 = w.firms.iter().map(|f| f.cash).sum();
                    println!("    coin: households {hh:.0}, firms {firms:.0}, treasuries {:.0}; births {} deaths {} arrivals {} departures {}", w.polity.jurisdictions.iter().map(|j| j.treasury).sum::<f32>(), w.demo.births, w.demo.deaths, w.demo.arrivals, w.demo.departures);
                }
                if flag("firms") {
                    let e = every as f32;
                    println!("    per day over the last {every}: food made {:.1} sold {:.1}; wood {:.1}/{:.1}; wares {:.1}/{:.1}; ale {:.1}/{:.1}; cups {:.1}; exports {:.1} coins/day, imports {:.1} coins/day", made[0] / e, sold[0] / e, made[1] / e, sold[1] / e, made[2] / e, sold[2] / e, made[3] / e, sold[3] / e, sold[4] / e, (w.econ.trader_bought - bought0) / e, (w.econ.trader_sold - sold0) / e);
                    firm_table(&w);
                }

                if flag("heads") {
                    let heads: Vec<String> = w.firms.iter().map(|f| format!("{}{}", &f.kind.name()[..2], f.workers.len())).collect();
                    let e = every as f32;
                    println!("    {} | food {:.0}/{:.0} wood {:.0}/{:.0} wares {:.0}/{:.0} ale {:.0}/{:.0} cups {:.0} | cup {:.2} | hh coin {:.0} | rev {:.0} spend {:.0} | aggrieved {} lowtrust {} hungry {} pupils {}", heads.join(" "), made[0] / e, sold[0] / e, made[1] / e, sold[1] / e, made[2] / e, sold[2] / e, made[3] / e, sold[3] / e, sold[4] / e, w.stats.drink_price, w.households.iter().map(|h| h.money).sum::<f32>(), rev / e, spend / e,
                        w.present_adults().iter().filter(|p| gov::grievance(&w, **p) >= 0.15).count(), w.present_adults().iter().filter(|p| w.person(**p).trust < 0.35).count(), w.persons.iter().filter(|p| p.present && p.needs.hunger > 80.0).count(), w.persons.iter().filter(|p| p.present && p.enrolled).count());
                }
                if flag("budget") {
                    // Income and spending a day (smoothed), by the kind of household: owners of a business, landlords without one, the rest.
                    let mut rows = [[0.0f32; 6]; 3];
                    for h in &w.households {
                        if !h.members.iter().any(|m| w.person(*m).present) { continue; }
                        let owner = w.places.iter().any(|pl| pl.owner == Owner::Household(h.id) && pl.firm.is_some());
                        let lord = w.places.iter().any(|pl| pl.owner == Owner::Household(h.id) && pl.tenant.is_some());
                        let k = if owner { 0 } else if lord { 1 } else { 2 };
                        let inc: f32 = h.members.iter().map(|m| w.person(*m)).filter(|x| x.present).map(|x| x.income.avg).sum();
                        let earners = h.members.iter().filter(|m| w.person(**m).present && w.person(**m).job.is_some()).count() as f32;
                        rows[k][0] += 1.0;
                        rows[k][1] += inc;
                        rows[k][2] += h.econ.spend_avg;
                        rows[k][3] += h.money;
                        rows[k][4] += earners;
                        rows[k][5] += h.stock[Good::Wares as usize];
                    }
                    for (k, name) in ["owners", "landlords", "others"].iter().enumerate() {
                        let r = rows[k];
                        if r[0] > 0.0 { println!("      {name:<9} {:>2.0} households: income {:>5.1}/day each, spending {:>5.1}, purse {:>5.0}, earners {:.1}, wares {:.1}", r[0], r[1] / r[0], r[2] / r[0], r[3] / r[0], r[4] / r[0], r[5] / r[0]); }
                    }
                    if flag("rich") {
                        let mut hs: Vec<&Household> = w.households.iter().filter(|h| h.members.iter().any(|m| w.person(*m).present)).collect();
                        hs.sort_by(|a, b| b.money.total_cmp(&a.money));
                        for h in hs.iter().take(8) {
                            let inc: f32 = h.members.iter().map(|m| w.person(*m)).filter(|x| x.present).map(|x| x.income.avg).sum();
                            let firm = w.firms.iter().find(|f| f.owner == Owner::Household(h.id)).map(|f| f.name.clone()).unwrap_or_default();
                            println!("        {:<12} n {} purse {:>5.0} income {:>5.1} spend {:>5.1} wares {:>4.1} wanted {:>4.1} food {:>4.1} {}", h.name, h.members.len(), h.money, inc, h.econ.spend_avg, h.stock[2], society::decide::wares_wanted(&w, h), h.stock[0], firm);
                        }
                    }
                    let firms_cash: f32 = w.firms.iter().map(|f| f.cash).sum();
                    println!("      firms hold {firms_cash:.0}; treasury {:.0}; exports {:.0}/day imports {:.0}/day", w.stats.treasury, (w.econ.trader_bought - bought0) / every as f32, (w.econ.trader_sold - sold0) / every as f32);
                }
                if flag("grudges") {
                    for p in w.present_adults() {
                        let x = w.person(p);
                        if x.trust >= 0.4 { continue; }
                        let h = w.household(x.household);
                        let parts: Vec<String> = (0..N_WANTS).map(|k| format!("{:+.1}", x.wellbeing.parts[k])).collect();
                        let ops: Vec<String> = x.opinions.iter().map(|(s, v)| format!("{}:{:+.2}", s.0, v)).collect();
                        println!("      {:<18} trust {:.2} well {:+.2} base {:+.2} acc {:+.2} griev {:.2} stake {:.2} job {} conv {} money {:.0} risk {:.2} parts [{}] ops [{}]", x.full_name(), x.trust, x.wellbeing.total, x.mind.base, x.civic.accustomed, gov::grievance(&w, p), gov::stake_in_change(&w, p), x.job.as_ref().map(|j| if j.owner { "own".to_string() } else { format!("{:.1}", j.wage) }).unwrap_or_else(|| "-".into()), x.convictions, h.money, x.prefs[Pref::Risk], parts.join(" "), ops.join(" "));
                    }
                }
                if flag("detect") { detect_table(&w); }
                if flag("jobless") { jobless_table(&w); }
                if flag("people") { people_table(&w); }
                if flag("unrest") { unrest_table(&w); }
                rev = 0.0;
                spend = 0.0;
                prot_peak = 0;
                made = [0.0; 5];
                sold = [0.0; 5];
                bought0 = w.econ.trader_bought;
                sold0 = w.econ.trader_sold;
            }
            sum.pop = s.population; sum.wage = s.median_wage; sum.food = s.price[0]; sum.unemp = s.unemployment; sum.treasury = s.treasury; sum.well = s.mean_wellbeing; sum.protesters = s.protesters;
        }
        sum.risings = w.gov.unrest.risings;
        sum.deaths_hunger = w.chronicle.iter().filter(|c| c.text.contains("died of hunger") || c.text.contains("starv")).count() as u32;
        sum.evictions = w.chronicle.iter().filter(|c| c.text.contains("evicted")).count() as u32;
        let el = t.elapsed().as_secs_f64();
        if many {
            println!("seed {seed:>3} day {days}: pop {:>3} wage {:>5.2} food {:>4.2} unemp {:>4.2} (max {:>4.2}) treasury {:>5.0} (min {:>5.0}) well {:>5.3} protesters {:>2} risings {} hunger deaths {} evictions(recent) {} | {:.2} ms/day | firms {} (+{} set up, {} shut) imports {:.0}/day | trust {:.2} statutes {} toppled {} forks {}", sum.pop, sum.wage, sum.food, sum.unemp, sum.max_unemp, sum.treasury, sum.min_treasury, sum.well, sum.protesters, sum.risings, sum.deaths_hunger, sum.evictions, el * 1000.0 / days.max(1) as f64, w.firms.iter().filter(|f| f.open && !f.kind.is_org()).count(), w.econ.founded, w.firms.iter().filter(|f| !f.open && !f.kind.is_org()).count(), w.econ.trader_sold / days.max(1) as f32, w.history.last().map(|h| h.trust).unwrap_or(0.0), w.statutes.iter().filter(|s| s.is_active()).count(), w.gov.unrest.toppled, w.forecast.forks_run);
        } else {
            println!("{days} days in {:.2}s ({:.2} ms/day); {} forks run; statutes in force {}; coin unaccounted for {:+.2}", el, el * 1000.0 / days.max(1) as f64, w.forecast.forks_run, w.statutes.iter().filter(|s| s.is_active()).count(), coin(&w) - coin0 - flows(&w));
            println!("slowest single step {slowest:.1} ms; steps over 60 ms: {over}");
            if flag("time") {
                let total: f64 = clock.parts.iter().map(|(_, d)| d.as_secs_f64()).sum();
                let mut parts = clock.parts.clone();
                parts.sort_by(|a, b| b.1.cmp(&a.1));
                for (name, d) in parts { println!("    {:<16} {:>8.3} ms/day {:>5.1}%", name, d.as_secs_f64() * 1000.0 / days.max(1) as f64, 100.0 * d.as_secs_f64() / total.max(1e-9)); }
                println!("    ({} forks, counted inside whichever phase asked for them)", clock.forks);
            }
            for c in w.chronicle.iter().rev().take(lines).rev() { println!("  [day {}] {}", c.slot / SLOTS_PER_DAY + 1, c.text); }
        }
    }
}
