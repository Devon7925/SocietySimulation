//! A market town of about seventy, built by copying the tiny world's four
//! households and giving them a full set of firms, lived for a hundred days
//! with a plain stand-in for `life`. Not the real town (that is `worldgen`'s)
//! but enough people and firms for prices, wages and employment to find a
//! level, so that runaway dynamics show up here rather than in the game.
use super::*;
use crate::statute::Priced;
use crate::testkit::{tiny_world, NORTH};

const COPIES: u32 = 7;

fn add_firm(w: &mut World, kind: FirmKind, pk: PlaceKind, name: &str, owner_hh: u32, staff: usize, stock: f32, input: f32, sales: f32, cap: u32) -> FirmId {
    let place = PlaceId(w.places.len() as u32);
    let hid = HouseholdId(owner_hh);
    w.places.push(Place { id: place, kind: pk, name: name.into(), ward: NORTH, rect: Rect { x: 0, y: 0, w: 4, h: 3 }, door: (2, 3), owner: Owner::Household(hid), tenant: None, rent: 0.0, value: 300.0, firm: None, field: None });
    let id = FirmId(w.firms.len() as u32);
    let price = base_price(kind);
    w.firms.push(Firm {
        id, kind, name: name.into(), place, owner: Owner::Household(hid), jur: JurId(0), manager: None, workers: Vec::new(), open: true, suspended: false, illicit: None,
        cash: 90.0, stock, input, price, sell_price: price, wage_offer: 9.0, vacancies: 0, capacity: cap,
        today: Ledger::default(), yesterday: Ledger::default(), avg_sales: sales, avg_profit: 2.0, effort_now: 0.0, econ: Default::default(),
    });
    w.places[place.ix()].firm = Some(id);
    w.households[hid.ix()].money += 150.0;
    let boss = w.adults_of(hid).into_iter().find(|p| w.person(*p).job.is_none()).expect("an owner");
    hire(w, id, boss, 0.0);
    w.persons[boss.ix()].job.as_mut().unwrap().owner = true;
    w.persons[boss.ix()].skill = (w.persons[boss.ix()].skill + 0.3).min(1.0);
    w.firms[id.ix()].manager = Some(boss);
    w.firms[id.ix()].capacity = cap;
    let _ = staff;
    id
}

fn town() -> (World, FirmId) {
    let (mut w, _) = tiny_world();
    w.slot = 0;
    for p in &mut w.persons { p.job = None; }
    w.firms.clear();
    for pl in &mut w.places { pl.firm = None; }
    let (np, nh) = (w.persons.len() as u32, w.households.len() as u32);
    for c in 1..COPIES {
        let hh = |h: HouseholdId| HouseholdId(h.0 + c * nh);
        let pp = |p: PersonId| PersonId(p.0 + c * np);
        for h in 0..nh as usize {
            let mut home = w.places[w.households[h].home.unwrap().ix()].clone();
            home.id = PlaceId(w.places.len() as u32);
            if let Owner::Household(o) = home.owner { home.owner = Owner::Household(hh(o)); }
            home.tenant = home.tenant.map(hh);
            let mut house = w.households[h].clone();
            house.id = hh(house.id);
            house.home = Some(home.id);
            house.members = house.members.iter().map(|m| pp(*m)).collect();
            w.places.push(home);
            w.households.push(house);
        }
        for i in 0..np as usize {
            let mut p = w.persons[i].clone();
            p.id = pp(p.id);
            p.household = hh(p.household);
            p.spouse = p.spouse.map(pp);
            p.mother = p.mother.map(pp);
            p.father = p.father.map(pp);
            for k in &mut p.children { *k = pp(*k); }
            for f in &mut p.friends { f.id = pp(f.id); }
            p.loc = w.households[p.household.ix()].home.unwrap();
            w.persons.push(p);
        }
    }
    // Nobody is like their neighbour.
    for i in 0..w.persons.len() {
        for k in 0..N_PREFS { w.persons[i].prefs.0[k] = w.rng.gauss(0.5, 0.2).clamp(0.05, 0.95); }
        let age = w.persons[i].age_on(0);
        w.persons[i].skill = ((age - 16.0) / 25.0).clamp(0.0, 1.0);
        if age >= 16.0 { w.persons[i].education = w.rng.gauss(0.55, 0.15).clamp(0.0, 1.0); }
    }
    // Owners: the farming households (the first of each copy) and the single artisans (the third).
    for c in 0..5 { add_firm(&mut w, FirmKind::Farm, PlaceKind::Farm, &format!("Farm {}", c + 1), c * nh, 3, 30.0, 0.0, 18.0, 7); }
    add_firm(&mut w, FirmKind::Lumberyard, PlaceKind::Lumberyard, "Lumberyard", 5 * nh, 3, 12.0, 0.0, 8.0, 6);
    add_firm(&mut w, FirmKind::Workshop, PlaceKind::Workshop, "Upper Workshop", 2, 3, 12.0, 14.0, 8.0, 6);
    add_firm(&mut w, FirmKind::Workshop, PlaceKind::Workshop, "Lower Workshop", nh + 2, 3, 12.0, 14.0, 8.0, 6);
    add_firm(&mut w, FirmKind::Brewery, PlaceKind::Brewery, "Brewery", 2 * nh + 2, 2, 12.0, 14.0, 8.0, 5);
    let tavern = add_firm(&mut w, FirmKind::Tavern, PlaceKind::Tavern, "Tavern", 3 * nh + 2, 2, 0.0, 14.0, 8.0, 4);
    // Hands, taken from across the town rather than from one street.
    let today = w.day();
    for (f, staff) in [3usize, 3, 3, 3, 3, 3, 3, 3, 2, 2].into_iter().enumerate() {
        for i in 0..staff {
            let pool: Vec<PersonId> = w.persons.iter().filter(|p| p.job.is_none() && (16.0..62.0).contains(&p.age_on(today))).map(|p| p.id).collect();
            if pool.is_empty() { break; }
            hire(&mut w, FirmId(f as u32), pool[(i * 7 + f * 3) % pool.len()], 9.0);
        }
    }
    w.stats.population = w.persons.len() as u32;
    (w, tavern)
}

/// One day: the engine's calls into `economy`, with people working, seeking
/// work, shopping, drinking and eating in the plainest way.
fn live_day(w: &mut World, tavern: FirmId) {
    // What `stats` will do: the going wage.
    let mut wages: Vec<f32> = w.persons.iter().filter_map(|p| p.job.as_ref().filter(|j| !j.owner).map(|j| j.wage)).collect();
    wages.sort_by(|a, b| a.total_cmp(b));
    if !wages.is_empty() { w.stats.median_wage = wages[wages.len() / 2]; }
    for s in 0..SLOTS_PER_DAY {
        if s == 0 { start_of_day(w); }
        let hours = !w.is_rest_day() && ((28..48).contains(&s) || (52..68).contains(&s));
        for i in 0..w.persons.len() {
            let pid = PersonId(i as u32);
            let at_work = match w.persons[i].job.as_ref().map(|j| j.firm) {
                Some(fid) if hours && w.firm(fid).open && !w.firm(fid).suspended => Some(fid),
                _ => None,
            };
            match at_work {
                Some(fid) => {
                    if w.persons[i].activity != Activity::Work {
                        w.persons[i].activity = Activity::Work;
                        w.persons[i].loc = w.firm(fid).place;
                        w.persons[i].work.effort = effort_of(w, pid);
                    }
                    let e = w.persons[i].work.effort;
                    w.firms[fid.ix()].effort_now += e;
                    w.persons[i].work.slots_today += 1;
                }
                None => w.persons[i].activity = Activity::Idle,
            }
        }
        if s == 30 {
            for p in w.present_adults() {
                if w.person(p).job.is_some() || w.age(p) >= 72.0 { continue; }
                let least = reservation_wage(w, p);
                if let Some((f, _, _)) = best_vacancy(w, p, least) { apply_for(w, p, f); }
            }
        }
        if s == 40 {
            let px = w.stats.price;
            for h in 0..w.households.len() {
                let hid = HouseholdId(h as u32);
                let Some(head) = w.head_of(hid) else { continue };
                let n = w.members(hid).len() as f32;
                let need = w.adults_of(hid).len() as f32 * 0.4 + n * 0.6;
                let money = w.households[h].money;
                let mut want = need * 3.2 - w.households[h].stock[0];
                if money < need * px[0] * 3.0 { want = want.min(need * 1.6 - w.households[h].stock[0]); }
                if want > 0.3 { buy_good(w, head, Good::Food, want, (px[0] * 1.3).max(money / need.max(1.0)).min(12.0)); }
                let spare = |w: &World| (w.households[h].money - need * px[0] * 4.0 - 8.0).max(0.0);
                if w.households[h].stock[2] < n * 0.45 {
                    let q = (n - w.households[h].stock[2]).min(spare(w) * 0.45 / px[2]);
                    if q > 0.2 { buy_good(w, head, Good::Wares, q, px[2] * 1.25); }
                }
                if w.households[h].stock[1] < n * 0.25 {
                    let q = (n * 0.6).min(spare(w) * 0.2 / px[1]);
                    if q > 0.2 { buy_good(w, head, Good::Wood, q, px[1] * 1.25); }
                }
            }
        }
        if s == 62 && staff_present(w, tavern) > 0 {
            for p in w.present_adults() {
                let thirst = 1.0 - w.person(p).prefs[Pref::Temperance];
                let worth = 1.2 + thirst * 5.0 - w.person(p).prefs[Pref::Patience] * 1.2;
                let price = w.firm(tavern).sell_price;
                for _ in 0..(1.0 + thirst * 1.5) as u32 {
                    if price > worth || w.hh_of(p).money < price + 4.0 || !buy_service(w, p, tavern, Priced::Ale) { break; }
                }
            }
        }
        if s == 80 {
            for h in 0..w.households.len() {
                let hid = HouseholdId(h as u32);
                let eaten = w.adults_of(hid).len() as f32 * 0.5 + w.members(hid).len() as f32 * 0.75;
                let larder = &mut w.households[h].stock[0];
                *larder = (*larder - eaten).max(0.0);
            }
        }
        on_slot(w);
        if s == SLOTS_PER_DAY - 1 {
            end_of_day(w);
            // What `life` and `stats` will do: smooth incomes and clear the day's tallies.
            for p in &mut w.persons {
                let unearned = p.income.profit + p.income.rent + p.income.transfer;
                p.income.avg = 0.8 * p.income.avg + 0.2 * (p.income.wage + unearned);
                p.income.unearned_avg = 0.8 * p.income.unearned_avg + 0.2 * unearned;
                p.income = Income { avg: p.income.avg, unearned_avg: p.income.unearned_avg, ..Income::default() };
            }
        }
        w.slot += 1;
    }
}

#[test]
fn a_town_of_seventy_finds_its_level() {
    let (mut w, tavern) = town();
    let coins = |w: &World| w.households.iter().map(|h| h.money as f64).sum::<f64>() + w.firms.iter().map(|f| f.cash as f64).sum::<f64>() + w.polity.jurisdictions.iter().map(|j| j.treasury as f64).sum::<f64>();
    let base = coins(&w);
    let able = |w: &World, idle_only: bool| w.persons.iter().filter(|p| (16.0..62.0).contains(&p.age_on(w.day())) && !(idle_only && p.job.is_some())).count();
    let idle_at_start = able(&w, true);
    for _ in 0..100 { live_day(&mut w, tavern); }
    let drift = coins(&w) - base - (w.econ.trader_bought as f64 - w.econ.trader_sold as f64);
    assert!(drift.abs() < 2.0, "{drift} coins appeared from nowhere in a hundred days");

    // Nothing has run away: prices sit between what the trader pays and what he asks,
    // firms are still trading, people are fed and housed, and work has not dried up.
    for g in ALL_GOODS {
        let p = w.stats.price[g as usize];
        assert!(p >= export_price(&w, g) * 0.99 && p <= import_price(&w, g) * 1.01, "{} at {p}", g.name());
    }
    assert!(w.firms.iter().all(|f| f.open && f.cash > -40.0 && f.wage_offer >= 1.0 && f.wage_offer < 30.0));
    assert!(w.firms.iter().filter(|f| f.kind.output().is_some()).all(|f| f.yesterday.produced > 0.0 || w.day() % 7 == 0));
    let bare = w.households.iter().filter(|h| h.stock[0] < 0.5).count();
    assert!(bare <= 7, "most larders are stocked: {bare} of {} are bare, food at {:.2} (the trader asks {:.2})", w.households.len(), w.stats.price[0], import_price(&w, Good::Food));
    assert!(w.households.iter().filter(|h| h.home.is_none()).count() <= 3, "people are housed");
    assert!(w.stats.median_wage > 2.5 && w.stats.median_wage < 15.0, "the going wage is {}", w.stats.median_wage);
    // The town starts with more hands than places (and more farms than it can eat from). Firms
    // that shed workers in the first glut take people back as the wage they offer comes down.
    let (idle, all) = (able(&w, true), able(&w, false));
    assert!(idle * 2 < all, "{idle} of {all} without work (began with {idle_at_start})");
    assert!(w.firms.iter().map(|f| f.workers.len()).sum::<usize>() + idle >= all - 2, "everyone of working age is on some firm's books or looking");
}
