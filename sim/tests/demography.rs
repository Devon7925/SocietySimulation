//! Demography through its public interface, on generated towns run for years.
//!
//! `life` and `economy` are not run here. `life` is still a stub: it restores no want, tends no friendship and
//! keeps no wellbeing, so a town left to it would starve and despair in a fortnight. The harness below stands in
//! for both, plainly and crudely, once a day:
//! - wants are topped up to a level set by the town's `Fare`, health to what a body of that age keeps;
//! - the working-age are in work by a draw set by the fare (re-drawn yearly), and earn a wage minted to their
//!   household's purse through `Door::Trade`; each household spends its keep back out through the same door;
//! - wellbeing parts are set from the fare, the home, the purse (`life::wealth_part`), spouse, children and friends,
//!   and `total` reweighed by the person's own preferences (`life::reweigh`);
//! - each week the friendless befriend someone near their age, and friendships deepen a little;
//! - `stats::unemployment` is set to the stand-in's employment, since nobody is hired by the economy here.
//!   The law, housing and stats run for real (`law::start_of_day`, `housing::start_of_day` / `end_of_day`,
//!   `stats::refresh`).
//!
//! Run with `--nocapture` to see the yearly tables and age pyramids.
use society::rng::Rng;
use society::statute::*;
use society::types::*;
use society::{demography, housing, law, life, stats, testkit, worldgen};
use std::time::Instant;

const YEAR: i32 = DAYS_PER_YEAR as i32;

// ------------------------------------------------------------------ the stand-in

/// How a town treats its people, as the stand-in for `life` and `economy` plays it.
#[derive(Clone, Copy, Debug)]
struct Fare {
    /// Wellbeing of the parts nothing here models (leisure, fairness, security, esteem...): -1..1.
    base: f32,
    /// Level wants are kept at (0..100).
    wants: f32,
    /// Share of the working-age in work, and their day's wage as a multiple of the cost of living.
    work: f32,
    pay: f32,
}
const DECENT: Fare = Fare { base: 0.12, wants: 72.0, work: 0.88, pay: 1.6 };
const HARSH: Fare = Fare { base: -0.4, wants: 40.0, work: 0.55, pay: 1.0 };
const APPEALING: Fare = Fare { base: 0.35, wants: 85.0, work: 0.96, pay: 2.0 };

struct Town {
    w: World,
    fare: Fare,
    rng: Rng,
    demo_ns: u128,
    person_days: u64,
    /// Each day's cost per person, ns.
    per_day: Vec<f32>,
    rows: Vec<Row>,
    problems: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default)]
struct Row { year: i32, pop: u32, births: u32, deaths: u32, arrivals: u32, departures: u32, marriages: u32, divorces: u32, households: u32, wellbeing: f32 }

fn town(seed: u64, people: u32, fare: Fare) -> Town { town_with_luck(seed, people, fare, 0) }

/// A generated town whose dice, after the founding, run on another stream for each `luck` (0: as `town`): the same
/// town with other luck (as `health::run_town`), for telling an effect from chance.
fn town_with_luck(seed: u64, people: u32, fare: Fare, luck: u64) -> Town {
    let mut w = worldgen::generate(seed, &Settings { population: people, ..Settings::default() });
    w.luck ^= luck.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut t = Town { w, fare, rng: Rng::new(seed ^ 0xdead_beef ^ luck.wrapping_mul(0x9E37_79B9_7F4A_7C15)), demo_ns: 0, person_days: 0, per_day: Vec::new(), rows: Vec::new(), problems: Vec::new() };
    t.rows.push(row(&t.w, 0));
    t
}

fn row(w: &World, year: i32) -> Row {
    let pop = w.persons.iter().filter(|p| p.present).count() as u32;
    let households = w.households.iter().filter(|h| h.members.iter().any(|m| w.persons[m.ix()].present)).count() as u32;
    let d = &w.demo;
    Row { year, pop, births: d.births, deaths: d.deaths, arrivals: d.arrivals, departures: d.departures, marriages: d.marriages, divorces: d.divorces, households, wellbeing: w.stats.mean_wellbeing }
}

fn hash(a: u64, b: u64) -> f32 {
    let mut x = a.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ b.wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
    x ^= x >> 31;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 29;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// The stand-in's daily wage for one person (0 if out of work this year).
fn earning(w: &World, fare: Fare, p: &Person) -> f32 {
    let age = p.age_on(w.day());
    if !(ADULT_AGE..ELDER_AGE).contains(&age) { return 0.0; }
    let year = (w.day() / YEAR) as u64;
    if hash(p.id.0 as u64, year) >= fare.work { return 0.0; }
    let skill = 0.7 + 0.6 * hash(p.id.0 as u64 + 77, 3);
    fare.pay * skill * w.stats.cost_of_living
}

/// One morning of the stand-in for life and the economy.
fn stand_in(t: &mut Town) {
    let w = &mut t.w;
    let fare = t.fare;
    let day = w.day();
    let cost = w.stats.cost_of_living.max(0.1);
    let fall = w.codex.want_fall[Want::Health as usize];
    // Earning and keep.
    for i in 0..w.persons.len() {
        if !w.persons[i].present { continue; }
        let e = earning(w, fare, &w.persons[i]);
        let p = &mut w.persons[i];
        p.income.avg = 0.9 * p.income.avg + 0.1 * e;
        let h = p.household;
        if e > 0.0 { w.mint(Owner::Household(h), e, Door::Trade); }
    }
    for hi in 0..w.households.len() {
        let h = HouseholdId(hi as u32);
        let (mut adults, mut kids) = (0.0f32, 0.0f32);
        for m in &w.households[hi].members {
            let p = &w.persons[m.ix()];
            if !p.present { continue; }
            if p.age_on(day) >= ADULT_AGE { adults += 1.0 } else { kids += 1.0 }
        }
        if adults + kids == 0.0 { continue; }
        // They spend their keep, and some of what they have beyond two months of it.
        let keep = cost * (adults + 0.5 * kids);
        let spare = (w.households[hi].money - 60.0 * keep).max(0.0);
        w.sink(Owner::Household(h), keep + 0.02 * spare, Door::Trade);
    }
    // Wants, health and wellbeing.
    for i in 0..w.persons.len() {
        if !w.persons[i].present { continue; }
        let id = w.persons[i].id;
        life::catch_up(w, id);
        let age = w.persons[i].age_on(day);
        let h = w.persons[i].household;
        let rough = matches!(w.households[h.ix()].housing, Housing::Rough);
        let keeps = (85.0 - (age - 45.0).max(0.0) * 0.6).clamp(30.0, 100.0) - if fare.wants < 50.0 { 15.0 } else { 0.0 };
        let p = &mut w.persons[i];
        for k in 0..N_WANT { if k != Want::Health as usize { p.wants[k] = p.wants[k].max(fare.wants - if rough { 20.0 } else { 0.0 }); } }
        // A day's care makes good a day's wear and a little of any illness, up to what the body keeps.
        let hw = &mut p.wants[Want::Health as usize];
        if *hw < keeps { *hw = (*hw + fall + 4.0).min(keeps); }
    }
    let quality: Vec<f32> = (0..w.households.len()).map(|h| housing::home_quality(w, HouseholdId(h as u32))).collect();
    for i in 0..w.persons.len() {
        if !w.persons[i].present { continue; }
        let p = &w.persons[i];
        let h = p.household;
        let adults = w.adults_of(h).len().max(1) as f32;
        let wealth = life::wealth_part(w.households[h.ix()].money.max(0.0) / adults, cost);
        let kids = p.children.iter().filter(|c| w.persons[c.ix()].present && w.persons[c.ix()].household == h).count() as f32;
        let family = -0.2 + if p.spouse.is_some() { 0.35 } else { 0.0 } + 0.12 * kids.min(3.0) + if p.age_on(day) < ADULT_AGE { 0.3 } else { 0.0 };
        let friends: f32 = p.friends.iter().map(|f| f.affinity).sum();
        let community = (-0.2 + 0.15 * friends).min(0.6);
        let comfort = if matches!(w.households[h.ix()].housing, Housing::Rough) { -0.6 } else { fare.base + 0.5 * (quality[h.ix()] - 0.5) };
        let mut parts = [fare.base; N_PARTS];
        parts[Pref::Comfort as usize] = comfort.clamp(-1.0, 1.0);
        parts[Pref::Wealth as usize] = wealth;
        parts[Pref::Family as usize] = family.clamp(-1.0, 1.0);
        parts[Pref::Community as usize] = community;
        let wb = life::reweigh(&p.prefs, parts);
        w.persons[i].wellbeing = wb;
    }
    // Weekly: the friendless make friends; friendships deepen.
    if day % 7 == 3 {
        let adults: Vec<PersonId> = w.persons.iter().filter(|p| p.present && p.age_on(day) >= ADULT_AGE - 1.0).map(|p| p.id).collect();
        if adults.len() > 2 {
            for &a in &adults {
                let pa = &mut w.persons[a.ix()];
                pa.friends.retain(|_| true);
                for f in pa.friends.iter_mut() { f.affinity = (f.affinity + 0.01).min(0.95); }
                if pa.friends.len() >= 3 || !t.rng.chance(0.3) { continue; }
                let b = adults[t.rng.index(adults.len())];
                if b == a || (w.persons[a.ix()].age_on(day) - w.persons[b.ix()].age_on(day)).abs() > 12.0 || w.persons[a.ix()].affinity(b) > 0.0 { continue; }
                let aff = t.rng.range(0.2, 0.8);
                w.persons[a.ix()].friends.push(Friend { id: b, affinity: aff });
                w.persons[b.ix()].friends.push(Friend { id: a, affinity: aff });
            }
        }
        for i in 0..w.persons.len() {
            let gone: Vec<PersonId> = w.persons[i].friends.iter().map(|f| f.id).filter(|f| !w.persons[f.ix()].present).collect();
            if !gone.is_empty() { w.persons[i].friends.retain(|f| !gone.contains(&f.id)); }
        }
    }
}

/// One day: the morning's modules in the engine's order (with the stand-in where `life` and `economy` would be),
/// and the night's rents.
fn day(t: &mut Town) {
    let w = &mut t.w;
    w.slot = (w.day() as u32 + 1) * SLOTS_PER_DAY;
    stats::refresh(w);
    // The economy would set this; nobody is hired here.
    w.stats.unemployment = 1.0 - t.fare.work;
    let n = w.persons.iter().filter(|p| p.present).count() as u64;
    let t0 = Instant::now();
    demography::start_of_day(w);
    let ns = t0.elapsed().as_nanos();
    t.demo_ns += ns;
    t.person_days += n;
    t.per_day.push(ns as f32 / n.max(1) as f32);
    law::start_of_day(w);
    housing::start_of_day(w);
    stand_in(t);
    housing::end_of_day(&mut t.w);
    if t.w.day() % YEAR == YEAR - 1 {
        let y = t.w.day() / YEAR + 1;
        t.rows.push(row(&t.w, y));
        let bad = testkit::check(&t.w);
        if !bad.is_empty() && t.problems.is_empty() { t.problems = bad.into_iter().map(|b| format!("year {y}: {b}")).collect(); }
    }
}

fn run_years(t: &mut Town, years: i32) { for _ in 0..years * YEAR { day(t); } }

fn table(title: &str, t: &Town) {
    println!("\n{title}");
    println!("year   pop  births deaths arrive  leave  marry divorce  hh   wellbeing");
    for (i, r) in t.rows.iter().enumerate() {
        let p = if i == 0 { Row::default() } else { t.rows[i - 1] };
        println!("{:>4} {:>5} {:>6} {:>6} {:>6} {:>6} {:>6} {:>6} {:>5} {:>+8.2}", r.year, r.pop, r.births - p.births, r.deaths - p.deaths, r.arrivals - p.arrivals, r.departures - p.departures, r.marriages - p.marriages, r.divorces - p.divorces, r.households, r.wellbeing);
    }
}

fn pyramid(w: &World) -> String {
    let day = w.day();
    let mut bins = [[0u32; 2]; 9];
    for p in w.persons.iter().filter(|p| p.present) {
        let b = ((p.age_on(day) / 10.0) as usize).min(8);
        bins[b][if p.sex == Sex::Female { 0 } else { 1 }] += 1;
    }
    let mut s = String::from("  age     women | men\n");
    for (b, [f, m]) in bins.iter().enumerate().rev() {
        let label = if b == 8 { "80+  ".to_string() } else { format!("{:>2}-{:<2}", b * 10, b * 10 + 9) };
        s += &format!("  {label} {:>5} {:>20}|{:<20} {}\n", f, "#".repeat((*f as usize).div_ceil(8)), "#".repeat((*m as usize).div_ceil(8)), m);
    }
    s
}

fn sound(t: &Town) { assert!(t.problems.is_empty(), "{:#?}", t.problems); let bad = testkit::check(&t.w); assert!(bad.is_empty(), "{bad:#?}"); }

fn statute(title: &str, clauses: &[&str]) -> Statute {
    Statute::draft(title, clauses.iter().map(|c| serde_json::from_str(c).unwrap_or_else(|e| panic!("bad clause {c}: {e}"))).collect())
}

// ------------------------------------------------------------------ hazards

#[test]
fn deaths_rise_with_age_and_fall_with_health() {
    let mut w = worldgen::generate(3, &Settings { population: 200, ..Settings::default() });
    let p = w.persons.iter().find(|p| p.present).unwrap().id;
    let day = w.day();
    let at = |w: &mut World, age: f32, health: f32| {
        w.persons[p.ix()].birth_day = day - (age * DAYS_PER_YEAR as f32) as i32;
        w.persons[p.ix()].wants[Want::Health as usize] = health;
        w.persons[p.ix()].wants[Want::Sustenance as usize] = 80.0;
        w.persons[p.ix()].wants[Want::Comfort as usize] = 80.0;
        w.persons[p.ix()].wants_at = w.slot;
        demography::death_hazard(w, p)
    };
    let by_age: Vec<f32> = [5.0, 20.0, 40.0, 60.0, 75.0, 90.0].iter().map(|a| at(&mut w, *a, 85.0)).collect();
    for k in 1..by_age.len() { assert!(by_age[k] > by_age[k - 1], "hazard by age {by_age:?}"); }
    let infant = at(&mut w, 0.1, 85.0);
    assert!(infant > by_age[1], "the newborn are frailer than the young");
    let by_health: Vec<f32> = [100.0, 70.0, 45.0, 20.0, 0.0].iter().map(|h| at(&mut w, 50.0, *h)).collect();
    for k in 1..by_health.len() { assert!(by_health[k] > by_health[k - 1], "hazard by health {by_health:?}"); }
    println!("daily hazard by age (health 85): {by_age:?}\nby health at 50: {by_health:?}");
    // A year's chance of dying at 30 and at 70, in health.
    let year = |h: f32| 1.0 - (1.0 - h).powi(YEAR);
    println!("a year's chance of dying at 20: {:.3}, at 60: {:.3}, at 75: {:.3}", year(by_age[1]), year(by_age[3]), year(by_age[4]));
}

/// The same over a decade of a decent town: the old die at higher rates than the middle-aged, the middle-aged than
/// the young; and in a harsh town (wants kept low, health with them) more die, the old above all.
#[test]
fn deaths_by_age_in_a_decade() {
    // Pooled over towns and their luck: one town of 600 has too few old deaths in a decade to tell a 30% difference
    // from chance (single seeds range from 1.2 to 2.4 times the decent town's rate among the old), and three towns'
    // pool still moves by a tenth with the draw of the founding; six towns with two lucks each hold it steady.
    let rates = |fare: Fare| {
        let mut at_risk = [0u64; 3];
        let mut died = [0u64; 3];
        for (seed, luck) in [21u64, 3, 5, 22, 23, 24].into_iter().flat_map(|s| [(s, 0u64), (s, 1)]) {
        let mut t = town_with_luck(seed, 600, fare, luck);
        for _ in 0..10 * YEAR {
            let day = t.w.day();
            let alive: Vec<(PersonId, usize)> = t.w.persons.iter().filter(|p| p.present).map(|p| (p.id, match p.age_on(day) { a if a < 40.0 => 0, a if a < 60.0 => 1, _ => 2 })).collect();
            for (_, b) in &alive { at_risk[*b] += 1; }
            self::day(&mut t);
            for (p, b) in &alive { if !t.w.persons[p.ix()].alive { died[*b] += 1; } }
        }
        sound(&t);
        }
        [0, 1, 2].map(|b| died[b] as f32 / at_risk[b].max(1) as f32 * YEAR as f32)
    };
    let decent = rates(DECENT);
    let harsh = rates(HARSH);
    println!("yearly death rate by age <40, 40-59, 60+: decent {decent:?}, harsh {harsh:?}");
    assert!(decent[0] < decent[1] && decent[1] < decent[2], "{decent:?}");
    // The stand-in's harsh town keeps health 15 points lower: it tells most among the old, whose bodies have least
    // to spare (younger bands differ by less than chance over a decade of a few hundred people).
    let standard = |r: [f32; 3]| r[0] + r[1] + r[2];
    assert!(harsh[2] > 1.3 * decent[2] && standard(harsh) > standard(decent), "harsher lives are shorter: {harsh:?} against {decent:?}");
}

// ------------------------------------------------------------------ births

/// A prime-age wife with a husband at home in a generated town.
fn a_couple(w: &World) -> PersonId {
    let day = w.day();
    w.persons.iter().find(|p| {
        p.present && p.sex == Sex::Female && !p.sterile && (22.0..30.0).contains(&p.age_on(day))
            && p.spouse.is_some_and(|s| w.persons[s.ix()].household == p.household)
    }).expect("a couple").id
}

#[test]
fn births_respond_to_means_and_to_bounties_and_fees() {
    let mut w = worldgen::generate(5, &Settings { population: 400, ..Settings::default() });
    stats::refresh(&mut w);
    let m = a_couple(&w);
    let h = w.persons[m.ix()].household;
    // Fair parts for everyone: middling at everything.
    for p in w.persons.iter_mut() { p.wellbeing.parts = [0.1; N_PARTS]; }
    w.persons[m.ix()].prefs[Pref::Family] = 0.6;
    let set_money = |w: &mut World, x: f32| { w.households[h.ix()].money = x; w.households[h.ix()].wealth = x; };
    let cost = w.stats.cost_of_living;
    set_money(&mut w, 5.0 * cost);
    let poor = demography::child_worth(&w, m);
    set_money(&mut w, 400.0 * cost);
    let rich = demography::child_worth(&w, m);
    println!("child worth: poor {poor:.4}, comfortable {rich:.4}");
    assert!(rich > poor, "means make a child easier to want");
    set_money(&mut w, 30.0 * cost);
    let plain = demography::child_worth(&w, m);
    let bounty = law::enact(&mut w, statute("Birth Grant", &[&format!(r#"{{"type":"event","trigger":{{"on":"event","event":"birth"}},"effects":[{{"do":"pay","from":{{"party":"treasury"}},"to":{{"party":"subject"}},"amount":"{}"}}]}}"#, 60.0 * cost)]), "decree");
    let with_bounty = demography::child_worth(&w, m);
    law::repeal(&mut w, bounty, "decree");
    law::enact(&mut w, statute("Birth Fee", &[&format!(r#"{{"type":"event","trigger":{{"on":"event","event":"birth"}},"effects":[{{"do":"pay","from":{{"party":"subject"}},"to":{{"party":"treasury"}},"amount":"{}"}}]}}"#, 60.0 * cost)]), "decree");
    let with_fee = demography::child_worth(&w, m);
    println!("child worth at modest means: {plain:.4}; with a grant {with_bounty:.4}; with a fee {with_fee:.4}");
    assert!(with_bounty > plain && plain > with_fee);

    // And in the run of things: births over five years in a decent town, with a grant, plainly, and with a fee.
    let births = |policy: Option<f32>| {
        let mut t = town(8, 1000, DECENT);
        if let Some(x) = policy {
            let (from, to) = if x > 0.0 { ("treasury", "subject") } else { ("subject", "treasury") };
            let amount = x.abs() * t.w.codex.base_wage * 2.0;
            let s = statute("Birth Rule", &[&format!(r#"{{"type":"event","trigger":{{"on":"event","event":"birth"}},"effects":[{{"do":"pay","from":{{"party":"{from}"}},"to":{{"party":"{to}"}},"amount":"{amount}"}}]}}"#)]);
            law::enact(&mut t.w, s, "decree");
        }
        run_years(&mut t, 5);
        sound(&t);
        t.w.demo.births
    };
    let (grant, none, fee) = (births(Some(150.0)), births(None), births(Some(-150.0)));
    println!("births in five years: with a grant {grant}, plain {none}, with a fee {fee}");
    assert!(grant > none && none > fee, "grant {grant}, none {none}, fee {fee}");
}

// ------------------------------------------------------------------ marriage

#[test]
fn marriage_forms_households() {
    // Over towns and their luck: in each, two grown children still at home are made fond of each other, a pair who
    // would each gain by marrying (as `demography::marriage_gain` reckons it the day they become fond); every such
    // pair marries, and in the run of things marriages happen and most couples share a roof.
    let (mut towns, mut wed, mut marriages, mut couples, mut together) = (0u32, 0u32, 0u32, 0usize, 0usize);
    for (seed, luck) in [12u64, 13, 14].into_iter().flat_map(|s| [(s, 0u64), (s, 1)]) {
        let mut t = town_with_luck(seed, 500, DECENT, luck);
        // A few years on, the founders' children are grown.
        run_years(&mut t, 3);
        let day = t.w.day();
        // Two grown children, each still living with their parents, who are fond of each other.
        let at_home = |w: &World, sex: Sex| -> Vec<PersonId> {
            w.persons.iter().filter(|p| p.present && p.sex == sex && p.spouse.is_none() && (ADULT_AGE..35.0).contains(&p.age_on(day))
                && [p.mother, p.father].iter().flatten().any(|q| w.persons[q.ix()].household == p.household)).map(|p| p.id).collect()
        };
        let (women, men) = (at_home(&t.w, Sex::Female), at_home(&t.w, Sex::Male));
        let mut pair = None;
        for (a, b) in women.iter().flat_map(|a| men.iter().map(move |b| (*a, *b))) {
            if demography::close_kin(&t.w, a, b) || t.w.persons[a.ix()].household == t.w.persons[b.ix()].household { continue; }
            for (x, y) in [(a, b), (b, a)] {
                t.w.persons[x.ix()].friends.retain(|f| f.id != y);
                t.w.persons[x.ix()].friends.push(Friend { id: y, affinity: 0.9 });
            }
            if demography::marriage_gain(&t.w, a, b) > 0.0 && demography::marriage_gain(&t.w, b, a) > 0.0 { pair = Some((a, b)); break; }
            for (x, y) in [(a, b), (b, a)] { t.w.persons[x.ix()].friends.retain(|f| f.id != y); }
        }
        let (a, b) = pair.expect("two young people living at home who would each gain by marrying");
        towns += 1;
        let at_home_now = |w: &World, p: PersonId| { let x = &w.persons[p.ix()]; [x.mother, x.father].iter().flatten().any(|q| w.persons[q.ix()].present && w.persons[q.ix()].household == x.household) };
        let coin = t.w.coin() - t.w.flows.net();
        let mut married = false;
        // As things stood the morning they married: their households, and whether both still lived with their parents.
        let (mut ha, mut hb, mut both_home, mut households) = (HouseholdId(0), HouseholdId(0), false, 0);
        for _ in 0..3 * YEAR {
            (ha, hb) = (t.w.persons[a.ix()].household, t.w.persons[b.ix()].household);
            both_home = at_home_now(&t.w, a) && at_home_now(&t.w, b);
            households = t.w.households.len();
            self::day(&mut t);
            if t.w.persons[a.ix()].spouse == Some(b) { married = true; break; }
        }
        if married {
            wed += 1;
            let (na, nb) = (t.w.persons[a.ix()].household, t.w.persons[b.ix()].household);
            assert_eq!(na, nb, "town {seed} luck {luck}: the married live together");
            println!("town {seed} luck {luck}: married on day {}; both had lived with their parents: {both_home}", t.w.day());
            if both_home {
                assert!(na != ha && na != hb && na.ix() >= households, "town {seed} luck {luck}: both having lived with their parents, they set up a household of their own");
            } else {
                assert!(na == ha || na == hb, "town {seed} luck {luck}: one moved in with the other");
            }
            assert!(t.w.households[na.ix()].money > 0.0, "town {seed} luck {luck}: with something from each family's purse");
        } else {
            println!("town {seed} luck {luck}: the pair did not marry (gains now {:.4}, {:.4})", demography::marriage_gain(&t.w, a, b), demography::marriage_gain(&t.w, b, a));
        }
        // (The flows are f64 totals, and purses' own rounding is tallied with them: what is left is f64 summing.)
        let slack = 1e-3 + 1e-9 * (t.w.flows.trade_in + t.w.flows.trade_out);
        let drift = t.w.coin() - t.w.flows.net() - coin;
        assert!(drift.abs() < slack, "town {seed} luck {luck}: no coin made or lost: {drift:.2} (slack {slack:.2})");
        // In the run of things, marriages happen and most couples share a roof.
        run_years(&mut t, 4);
        sound(&t);
        couples += t.w.persons.iter().filter(|p| p.present && p.sex == Sex::Female && p.spouse.is_some()).count();
        together += t.w.persons.iter().filter(|p| p.present && p.sex == Sex::Female && p.spouse.is_some_and(|s| t.w.persons[s.ix()].household == p.household)).count();
        marriages += t.w.demo.marriages;
        println!("town {seed} luck {luck}: marriages {} divorces {}", t.w.demo.marriages, t.w.demo.divorces);
    }
    println!("{wed} of {towns} pairs married; marriages a town {:.1}, couples {couples}, under one roof {together}", marriages as f32 / towns as f32);
    assert!(wed == towns, "two who are fond of each other and would each gain married ({wed} of {towns})");
    assert!(marriages as f32 / towns as f32 > 10.0);
    assert!(together as f32 >= 0.95 * couples as f32);
}

// ------------------------------------------------------------------ migration

#[test]
fn nobody_living_leaves_and_newcomers_come_to_a_good_town() {
    let mut out = Vec::new();
    for seed in [31u64, 32] {
        for (name, fare) in [("harsh", HARSH), ("decent", DECENT), ("appealing", APPEALING)] {
            let mut t = town(seed, 600, fare);
            run_years(&mut t, 10);
            sound(&t);
            table(&format!("seed {seed}, a {name} town, ten years"), &t);
            println!("{}", pyramid(&t.w));
            let first = t.rows[0].pop;
            out.push((seed, name, first, t.w.demo.departures, t.w.demo.arrivals, row(&t.w, 10).pop));
        }
    }
    for (seed, name, first, left, came, last) in &out { println!("seed {seed} {name:>9}: {first} -> {last}, left {left}, came {came}"); }
    for seed in [31u64, 32] {
        let get = |n: &str| *out.iter().find(|r| r.0 == seed && r.1 == n).unwrap();
        let (harsh, decent, good) = (get("harsh"), get("decent"), get("appealing"));
        // Death is the only way out of the world: however hard the town, nobody living leaves it.
        assert!(harsh.3 == 0 && decent.3 == 0 && good.3 == 0, "seed {seed}: nobody leaves ({} {} {})", harsh.3, decent.3, good.3);
        assert!(harsh.4 < good.4, "seed {seed}: fewer come to a harsh town ({}) than to an appealing one ({})", harsh.4, good.4);
        assert!(good.4 > decent.4 && good.5 > good.2, "seed {seed}: an appealing town draws newcomers and grows");
    }
}

/// Decades: a decent town keeps its people, give or take, without any target written anywhere.
#[test]
fn a_decent_town_holds_its_own_over_decades() {
    for seed in [41u64, 42, 43] {
        let mut t = town(seed, 800, DECENT);
        run_years(&mut t, if cfg!(debug_assertions) { 10 } else { 30 });
        sound(&t);
        table(&format!("seed {seed}, a decent town"), &t);
        println!("{}", pyramid(&t.w));
        let (first, last) = (t.rows[0].pop as f32, t.rows.last().unwrap().pop as f32);
        let per_day = t.demo_ns as f64 / t.person_days.max(1) as f64;
        println!("demography: {per_day:.0} ns per person-day");
        assert!(last > 0.6 * first && last < 1.8 * first, "seed {seed}: {first} -> {last}");
        let kids = t.w.persons.iter().filter(|p| p.present && p.age_on(t.w.day()) < ADULT_AGE).count() as f32;
        assert!(kids / last > 0.12, "seed {seed}: children are still born ({kids} of {last})");
    }
}

// ------------------------------------------------------------------ inheritance

#[test]
fn inheritance_conserves_coin_and_conveys_land() {
    let mut w = worldgen::generate(17, &Settings { population: 400, ..Settings::default() });
    stats::refresh(&mut w);
    let day = w.day();
    // A household holding land, whose adult child lives under another roof.
    let (h, child) = w.households.iter().filter(|h| !h.holdings.parcels.is_empty()).find_map(|h| {
        h.members.iter().flat_map(|m| w.persons[m.ix()].children.iter()).find(|c| { let c = &w.persons[c.ix()]; c.present && c.household != h.id && c.age_on(day) >= ADULT_AGE }).map(|c| (h.id, *c))
    }).unwrap_or_else(|| {
        // None in this town: make one. Its eldest grown child sets up a household of their own (rough, for now).
        let h = w.households.iter().find(|h| !h.holdings.parcels.is_empty() && h.members.iter().any(|m| { let p = &w.persons[m.ix()]; p.children.iter().any(|c| w.persons[c.ix()].present && w.persons[c.ix()].age_on(day) >= ADULT_AGE - 2.0) })).expect("a landed family").id;
        let c = w.households[h.ix()].members.iter().flat_map(|m| w.persons[m.ix()].children.clone()).find(|c| w.persons[c.ix()].present && w.persons[c.ix()].age_on(day) >= ADULT_AGE - 2.0).unwrap();
        w.persons[c.ix()].birth_day = w.persons[c.ix()].birth_day.min(day - 20 * YEAR);
        let new = demography::new_household(&mut w, "Heir");
        w.households[h.ix()].members.retain(|m| *m != c);
        w.households[new.ix()].members.push(c);
        w.persons[c.ix()].household = new;
        (h, c)
    });
    let heir_h = w.persons[child.ix()].household;
    let parcels = w.households[h.ix()].holdings.parcels.clone();
    w.households[h.ix()].money += 0.0;
    let before = w.coin() - w.flows.net();
    let heir_before = w.households[heir_h.ix()].money;
    let purse = w.households[h.ix()].money + w.households[h.ix()].deposits.iter().map(|(_, v)| *v).sum::<f32>();
    // Everyone in the household dies, the parents last.
    let mut members = w.members(h);
    members.sort_by_key(|m| std::cmp::Reverse(w.persons[m.ix()].birth_day));
    for m in members { demography::die(&mut w, m, "a test"); }
    assert!(w.members(h).is_empty());
    let after = w.coin() - w.flows.net();
    assert!((after - before).abs() < 0.05, "coin made or lost: {before} -> {after}");
    for pc in &parcels { assert_eq!(w.parcels[pc.ix()].owner, Owner::Household(heir_h), "the land passes to the heir"); }
    let got = w.households[heir_h.ix()].money - heir_before;
    println!("estate of {purse:.1} coins and {} parcels; the heir received {got:.1} coins (the rest to tax)", parcels.len());
    assert!(got > 0.0 || purse < 0.01);
    assert!(got <= purse + 0.01);
    let bad = testkit::check(&w);
    assert!(bad.is_empty(), "{bad:#?}");
}

// ------------------------------------------------------------------ selection

/// A eugenic statute: the town tests temperance (the harness plays the clerks: the truth plus noise), marks those
/// who score low as unfit (and their children with them, until they are tested themselves), forbids them children and charges a heavy fee at any
/// birth to them. Over generations the mean temperance of those born shifts up against the same town without it.
#[test]
fn a_eugenic_statute_shifts_a_trait_over_generations() {
    let years = if cfg!(debug_assertions) { 15 } else { 25 };
    let run = |eugenic: bool, seed: u64| {
        let mut t = town(seed, 700, DECENT);
        let cost = t.w.stats.cost_of_living.max(1.0);
        if eugenic {
            let s = statute("The Temperance Register", &[
                r#"{"type":"assessment","name":"temper","measures":"temperance","who":"is_adult","period":"year","cost":4}"#,
                r#"{"type":"status","name":"unfit","gain":[{"by":"auto","when":"tested(\"temper\") && score(\"temper\") < 0.4"},{"by":"birth"}],"lose":[{"by":"when","when":"tested(\"temper\") && score(\"temper\") >= 0.4"}]}"#,
                r#"{"type":"conduct","action":"have_child","who":"has(\"unfit\")","sanction":{"fine":"300"}}"#,
                &format!(r#"{{"type":"event","trigger":{{"on":"event","event":"birth"}},"condition":"has(\"unfit\")","effects":[{{"do":"pay","from":{{"party":"subject"}},"to":{{"party":"treasury"}},"amount":"{}"}}]}}"#, 600.0 * cost),
            ]);
            law::enact(&mut t.w, s, "decree");
        }
        let mut born: Vec<PersonId> = Vec::new();
        let mut rng = Rng::new(99);
        for d in 0..years * YEAR {
            if eugenic && d % 7 == 0 {
                // The clerks: every adult not yet tested is, the score the truth blurred.
                let ix = match t.w.assessment_names.iter().position(|n| n == "temper") { Some(i) => i, None => { t.w.assessment_names.push("temper".into()); t.w.assessment_names.len() - 1 } } as u16;
                let today = t.w.day();
                for p in t.w.persons.iter_mut() {
                    if !p.present || p.age_on(today) < ADULT_AGE || p.scores.iter().any(|s| s.0 == ix) { continue; }
                    let s = (p.prefs[Pref::Temperance] + rng.gauss(0.0, 0.1)).clamp(0.0, 1.0);
                    p.scores.push((ix, s, today));
                }
            }
            let n = t.w.persons.len();
            day(&mut t);
            born.extend((n..t.w.persons.len()).map(|i| PersonId(i as u32)).filter(|p| !t.w.persons[p.ix()].immigrant));
        }
        sound(&t);
        if let Some(ix) = t.w.status_ix("unfit") {
            let today = t.w.day();
            let adults: Vec<&Person> = t.w.persons.iter().filter(|p| p.present && p.age_on(today) >= ADULT_AGE).collect();
            let unfit = adults.iter().filter(|p| p.has_status(ix)).count();
            let tested = adults.iter().filter(|p| !p.scores.is_empty()).count();
            println!("adults {}, tested {tested}, unfit {unfit}", adults.len());
            let to_unfit = born.iter().filter(|c| t.w.persons[c.ix()].mother.is_some_and(|m| t.w.persons[m.ix()].has_status(ix))).count();
            let lowscore = born.iter().filter(|c| t.w.persons[c.ix()].mother.is_some_and(|m| t.w.persons[m.ix()].scores.first().is_some_and(|s| s.1 < 0.4))).count();
            println!("born {}, to mothers now unfit {to_unfit}, to mothers scoring low {lowscore}", born.len());
            let m = t.w.persons.iter().find(|p| p.present && p.sex == Sex::Female && p.has_status(ix) && p.spouse.is_some() && (20.0..30.0).contains(&p.age_on(today)));
            if let Some(m) = m { println!("an unfit wife: child worth {:.4}", demography::child_worth(&t.w, m.id)); }
        }
        let genes: Vec<f32> = born.iter().map(|p| t.w.persons[p.ix()].genes[Pref::Temperance]).collect();
        let founders = demography::gene_means(&t.w, |p| !p.immigrant)[Pref::Temperance as usize];
        (genes.iter().sum::<f32>() / genes.len().max(1) as f32, genes.len(), founders, t.w.demo.births)
    };
    // The same town without the statute and with it, over six towns: one town's shift is a few hundred births'
    // worth of chance (0.017 to 0.052 over these six), so the shift is judged on its mean, and every town must
    // shift the same way.
    let mut shifts = Vec::new();
    for seed in [51u64, 52, 53, 54, 55, 56] {
        let (plain, n_plain, _, _) = run(false, seed);
        let (eugenic, n_eugenic, _, _) = run(true, seed);
        println!("town {seed}: mean inherited temperance of those born over {years} years: plain {plain:.3} ({n_plain} born), under the register {eugenic:.3} ({n_eugenic} born)");
        assert!(n_eugenic > 20 && n_plain > 20);
        assert!(eugenic > plain, "town {seed}: selection shifts the trait the wrong way: {eugenic:.3} against {plain:.3}");
        shifts.push(eugenic - plain);
    }
    let mean = shifts.iter().sum::<f32>() / shifts.len() as f32;
    assert!(mean > 0.025, "selection shifts the trait by {mean:.3} on the mean over six towns");
}

// ------------------------------------------------------------------ cost

#[test]
fn demography_is_cheap() {
    let mut t = town(61, 2000, DECENT);
    run_years(&mut t, 2);
    sound(&t);
    let mean = t.demo_ns as f64 / t.person_days.max(1) as f64;
    // The median day: a day the scheduler did not hand this thread's core to another test half-way through.
    let mut days = t.per_day.clone();
    days.sort_by(f32::total_cmp);
    let per = days[days.len() / 2];
    let p95 = days[days.len() * 95 / 100];
    println!("demography::start_of_day over {} person-days: median day {per:.0} ns per person, 95th centile {p95:.0}, mean {mean:.0}", t.person_days);
    if !cfg!(debug_assertions) { assert!(per < 2000.0, "{per:.0} ns per person-day"); }
}
