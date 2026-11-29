//! Tests of the economy on the tiny world. `life` is a stub while this is
//! written, so where a day has to be lived `live_day` stands in for it: it
//! sends the employed to work, sets their effort, and has households shop,
//! drink and eat.
use super::*;
use crate::statute::Priced;
use crate::testkit::{tiny_world, Tiny, TOWN};

/// Every coin in town: households, firms' tills and treasuries.
fn coins(w: &World) -> f64 {
    w.households.iter().map(|h| h.money as f64).sum::<f64>() + w.firms.iter().map(|f| f.cash as f64).sum::<f64>() + w.polity.jurisdictions.iter().map(|j| j.treasury as f64).sum::<f64>()
}
/// Coins that have come in through the trader less those that have gone out.
fn trader_net(w: &World) -> f64 { w.econ.trader_bought as f64 - w.econ.trader_sold as f64 }
fn near(a: f32, b: f32) -> bool { (a - b).abs() < 1e-3 * (1.0 + a.abs().max(b.abs())) }

/// Jobs, staff lists, managers and tenancies must agree with each other.
fn assert_books_agree(w: &World) {
    for f in &w.firms {
        for (i, p) in f.workers.iter().enumerate() {
            assert_eq!(w.person(*p).job.as_ref().map(|j| j.firm), Some(f.id), "{} lists {} who does not work there", f.name, w.person(*p).name);
            assert!(!f.workers[..i].contains(p), "{} lists someone twice", f.name);
        }
        if let Some(m) = f.manager { assert!(f.workers.contains(&m), "the manager of {} is not on its staff", f.name); }
        assert!(f.cash.is_finite() && f.stock.is_finite() && f.input.is_finite() && f.price.is_finite() && f.wage_offer.is_finite());
        assert!(f.stock >= 0.0 && f.input >= 0.0, "{} has negative stock", f.name);
        if !f.kind.is_org() { assert_eq!(w.place(f.place).owner, f.owner, "{} and its premises disagree about the owner", f.name); }
    }
    for p in &w.persons {
        if let Some(j) = &p.job { assert!(w.firm(j.firm).workers.contains(&p.id), "{} has a job the firm does not know of", p.name); }
    }
    for pl in &w.places {
        if let Some(t) = pl.tenant { assert_eq!(w.household(t).home, Some(pl.id)); assert_ne!(pl.owner, Owner::Household(t)); }
    }
    for h in &w.households { assert!(h.money.is_finite() && h.stock.iter().all(|s| s.is_finite() && *s >= 0.0)); }
}

/// One day of the engine's calls into this module, with a plain stand-in for `life`.
fn live_day(w: &mut World, t: &Tiny) {
    assert_eq!(w.slot_of_day(), 0);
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
        if s == 40 {
            for h in 0..w.households.len() {
                let hid = HouseholdId(h as u32);
                let Some(head) = w.head_of(hid) else { continue };
                let n = w.members(hid).len() as f32;
                let food = n * 2.5 - w.households[h].stock[Good::Food as usize];
                if food > 0.3 { buy_good(w, head, Good::Food, food, 6.0); }
                if w.households[h].stock[Good::Wares as usize] < n * 0.45 { let q = n - w.households[h].stock[Good::Wares as usize]; buy_good(w, head, Good::Wares, q, w.stats.price[Good::Wares as usize] * 1.25); }
                if w.households[h].stock[Good::Wood as usize] < n * 0.25 { buy_good(w, head, Good::Wood, n * 0.6, w.stats.price[Good::Wood as usize] * 1.25); }
            }
        }
        if s == 60 && staff_present(w, t.tavern_firm) > 0 {
            for p in w.present_adults() { if w.hh_of(p).money > 20.0 { buy_service(w, p, t.tavern_firm, Priced::Ale); } }
        }
        if s == 80 {
            for h in 0..w.households.len() {
                let n = w.members(HouseholdId(h as u32)).len() as f32;
                let larder = &mut w.households[h].stock[Good::Food as usize];
                *larder = (*larder - 0.9 * n).max(0.0);
            }
        }
        on_slot(w);
        if s == SLOTS_PER_DAY - 1 { end_of_day(w); }
        w.slot += 1;
    }
}

/// A farm whose manager has watched it for some weeks sell all it can make and more, with the shed bare.
fn selling_out(w: &mut World, farm: FirmId) {
    let e = &mut w.firms[farm.ix()].econ;
    e.watched = 30;
    e.sales_rate = 60.0;
    e.made_rate = 20.0;
    e.shed = 0.0;
}

#[test]
fn production_consumes_inputs() {
    let (mut w, t) = tiny_world();
    let i = t.workshop.ix();
    w.firms[i].effort_now = 2.0;
    on_slot(&mut w);
    let out = productivity(FirmKind::Workshop) * yield_of(2.0) / 4.0;
    assert!(near(w.firms[i].stock, 20.0 + out) && near(w.firms[i].input, 10.0 - out), "one unit of wood per unit of wares");
    assert!(near(w.firms[i].today.produced, out));
    assert_eq!(w.firms[i].effort_now, 0.0, "effort is spent each slot");

    // Short of wood, the bench makes only what the wood allows.
    w.firms[i].input = 0.05;
    w.firms[i].effort_now = 2.0;
    let before = w.firms[i].stock;
    on_slot(&mut w);
    assert!(near(w.firms[i].stock, before + 0.05) && w.firms[i].input.abs() < 1e-6);

    // Better craft makes more from the same effort.
    w.tech[Field::Craft] = 2.0;
    w.firms[i].input = 10.0;
    w.firms[i].effort_now = 2.0;
    let before = w.firms[i].stock;
    on_slot(&mut w);
    assert!(near(w.firms[i].stock, before + 2.0 * out));

    // A farm needs no input; a shut firm makes nothing.
    let f = t.farm.ix();
    w.firms[f].effort_now = 3.0;
    w.firms[i].open = false;
    w.firms[i].effort_now = 2.0;
    let before = w.firms[i].stock;
    on_slot(&mut w);
    assert!(near(w.firms[f].stock, 20.0 + productivity(FirmKind::Farm) * yield_of(3.0) / 4.0) && near(w.firms[f].input, 10.0));
    assert!(w.firms[i].stock == before && w.firms[i].effort_now == 0.0);
}

#[test]
fn sold_out_firm_raises_price_and_glutted_firm_cuts_it() {
    let (mut w, t) = tiny_world();
    let i = t.farm.ix();
    w.firms[i].stock = 0.0;
    w.firms[i].today.sold = 8.0;
    start_of_day(&mut w);
    assert!(w.firms[i].price > 2.0 && near(w.firms[i].sell_price, w.firms[i].price));
    assert!(near(w.stats.price[Good::Food as usize], import_price(&w, Good::Food)), "with the farm's shelves bare only the trader has food");

    let (mut w, t) = tiny_world();
    w.firms[i].stock = 100.0;
    w.firms[i].today.sold = 8.0;
    start_of_day(&mut w);
    assert!(w.firms[i].price < 2.0);
    assert!(near(w.stats.price[Good::Food as usize], w.firms[t.farm.ix()].sell_price), "the cheapest price on offer is the farm's");

    // Between the two (a shed holding about what the firm likes to keep) the price is left alone.
    let (mut w, _) = tiny_world();
    w.firms[i].stock = 1.4 * firms::daily_output(&w, FirmKind::Farm, 4.0 * 0.8) * 6.0 / 7.0;
    w.firms[i].today.sold = 8.0;
    start_of_day(&mut w);
    assert!(near(w.firms[i].price, 2.0));
}

#[test]
fn profitable_marginal_worker_means_a_vacancy_that_an_applicant_fills() {
    let (mut w, t) = tiny_world();
    let i = t.farm.ix();
    for p in [t.ada, t.bram, t.edith, t.finn] { w.persons[p.ix()].work.effort = 1.2; }
    w.firms[i].stock = 10.0;
    w.firms[i].today.sold = 8.0;
    selling_out(&mut w, t.farm);
    start_of_day(&mut w);
    assert_eq!(w.firms[i].vacancies, 1);
    assert!(w.firms[i].econ.mrp > w.firms[i].wage_offer, "a fifth hand would add more than the wage");
    let (firm, wage, net) = best_vacancy(&w, t.joss, 0.0).expect("an open place");
    assert_eq!(firm, t.farm);
    assert!(near(wage, w.firms[i].wage_offer) && net <= wage);
    assert!(best_vacancy(&w, t.joss, 50.0).is_none(), "nothing pays that well");
    assert!(best_vacancy(&w, t.bram, 0.0).is_none(), "one's own employer is not a new place");
    assert!(apply_for(&mut w, t.joss, t.farm));
    assert_eq!(w.person(t.joss).job.as_ref().map(|j| (j.firm, j.owner)), Some((t.farm, false)));
    assert!(w.firms[i].workers.contains(&t.joss) && w.firms[i].vacancies == 0);
    assert!(!apply_for(&mut w, t.ida, t.farm), "the place is taken");
    assert_books_agree(&w);

    // At a wage a fifth hand could never earn back: no vacancy.
    let (mut w, t) = tiny_world();
    for p in [t.ada, t.bram, t.edith, t.finn] { w.persons[p.ix()].work.effort = 1.2; }
    w.firms[i].wage_offer = 60.0;
    w.firms[i].stock = 10.0;
    w.firms[i].today.sold = 8.0;
    selling_out(&mut w, t.farm);
    start_of_day(&mut w);
    assert_eq!(w.firms[i].vacancies, 0);

    // While the town is not short of the good, what a hand would make is worth only what the trader
    // gives for it: nobody is taken on when he pays poorly...
    let (mut w, t) = tiny_world();
    for p in [t.ada, t.bram, t.edith, t.finn] { w.persons[p.ix()].work.effort = 1.2; }
    w.econ.trader_mult[Good::Food as usize] = 0.8;
    w.firms[i].stock = 10.0;
    w.firms[i].today.sold = 8.0;
    start_of_day(&mut w);
    assert_eq!(w.firms[i].vacancies, 0);
    // ...and a place is opened when he pays well enough for the hand to earn their wage at his price.
    let (mut w2, _) = tiny_world();
    for p in [t.ada, t.bram, t.edith, t.finn] { w2.persons[p.ix()].work.effort = 1.2; }
    w2.econ.trader_mult[Good::Food as usize] = 1.25;
    w2.firms[i].stock = 10.0;
    w2.firms[i].today.sold = 8.0;
    start_of_day(&mut w2);
    assert_eq!(w2.firms[i].vacancies, 1);
    assert!(!apply_for(&mut w, t.joss, t.farm));
}

#[test]
fn unfilled_vacancy_raises_the_offer_and_an_unpaying_hand_is_let_go() {
    let (mut w, t) = tiny_world();
    let i = t.farm.ix();
    for p in [t.ada, t.bram, t.edith, t.finn] { w.persons[p.ix()].work.effort = 1.3; }
    let offer = w.firms[i].wage_offer;
    for _ in 0..3 {
        w.firms[i].stock = 10.0;
        w.firms[i].today.sold = 8.0;
        selling_out(&mut w, t.farm);
        firms::plan_firms(&mut w);
    }
    assert!(w.firms[i].vacancies == 1 && w.firms[i].wage_offer > offer, "a place nobody takes is offered at more");

    // Hands paid so much that the last brings in less than half their wage: after a week of such mornings they are let go.
    let (mut w, t) = tiny_world();
    for p in [t.ada, t.bram, t.edith, t.finn] {
        w.persons[p.ix()].work.effort = 1.3;
        if let Some(j) = w.persons[p.ix()].job.as_mut() { if !j.owner { j.wage = 90.0; } }
    }
    for _ in 0..6 {
        w.firms[i].stock = 10.0;
        w.firms[i].today.sold = 8.0;
        firms::plan_firms(&mut w);
    }
    assert_eq!(w.firms[i].workers.len(), 3);
    assert!(w.person(t.ada).job.is_some(), "the owner is never laid off");
    assert_eq!([t.bram, t.edith, t.finn].iter().filter(|p| w.person(**p).job.is_none()).count(), 1);
    assert_books_agree(&w);
}

#[test]
fn payroll_moves_coins_from_firm_to_household_without_creating_any() {
    let (mut w, t) = tiny_world();
    for p in [t.ada, t.bram, t.edith, t.finn] { w.persons[p.ix()].work.slots_today = 32; }
    let before = coins(&w);
    let (till, h1, h2) = (w.firm(t.farm).cash, w.hh_of(t.bram).money, w.hh_of(t.edith).money);
    firms::payroll(&mut w);
    assert!(near(w.firm(t.farm).cash, till - 27.0), "three hands at nine coins; the owner draws no wage");
    assert!(near(w.hh_of(t.bram).money, h1 + 9.0) && near(w.hh_of(t.edith).money, h2 + 18.0));
    assert!(near(w.firm(t.farm).today.wages, 27.0));
    assert!((coins(&w) - before).abs() < 1e-3);
    assert!(w.persons.iter().all(|p| p.work.slots_today == 0));
    assert!(w.person(t.bram).skill > 0.5, "a day's work is a little experience");

    // Half a day earns half a wage; a day not worked earns nothing.
    w.persons[t.hugo.ix()].work.slots_today = 16;
    let (till, h4) = (w.firm(t.workshop).cash, w.hh_of(t.hugo).money);
    firms::payroll(&mut w);
    assert!(near(w.firm(t.workshop).cash, till - 4.5) && near(w.hh_of(t.hugo).money, h4 + 4.5));
    assert!((coins(&w) - before).abs() < 1e-3);

    // A firm with an empty till cannot pay; after two such days the hand quits.
    w.firms[t.workshop.ix()].cash = -10.0;
    let before = coins(&w);
    w.persons[t.hugo.ix()].work.slots_today = 32;
    firms::payroll(&mut w);
    assert!(w.person(t.hugo).job.is_some() && w.person(t.hugo).work.unpaid_days == 1);
    w.persons[t.hugo.ix()].work.slots_today = 32;
    firms::payroll(&mut w);
    assert!(w.person(t.hugo).job.is_none() && !w.firm(t.workshop).workers.contains(&t.hugo));
    assert!((coins(&w) - before).abs() < 1e-3);
    assert_books_agree(&w);
}

#[test]
fn tenant_pays_rent_and_one_who_cannot_is_eventually_evicted() {
    let (mut w, t) = tiny_world();
    let h2 = w.person(t.edith).household;
    let home = w.household(h2).home.unwrap();
    let before = coins(&w);
    let (tenant, lord) = (w.household(h2).money, w.hh_of(t.ada).money);
    housing::collect_rents(&mut w);
    assert!(near(w.household(h2).money, tenant - 1.6) && near(w.hh_of(t.ada).money, lord + 1.6));
    assert!((coins(&w) - before).abs() < 1e-3);

    w.households[h2.ix()].money = 0.0;
    for night in 1..=7 {
        housing::collect_rents(&mut w);
        assert_eq!(w.household(h2).home, Some(home), "still housed after {night} nights unpaid");
        assert_eq!(w.household(h2).arrears, night as f32);
    }
    housing::collect_rents(&mut w);
    assert_eq!(w.household(h2).home, None);
    assert_eq!(w.place(home).tenant, None);
    assert!(w.person(t.edith).diary.iter().any(|d| d.text.contains("evicted")));
    assert!(near(w.hh_of(t.ada).money, lord + 1.6), "no rent was conjured for the landlord");

    // The empty house is marked down, and the family, in funds again, takes it back.
    w.households[h2.ix()].money = 30.0;
    housing::weekly(&mut w);
    assert!(w.place(home).rent < 1.6);
    assert_eq!(w.household(h2).home, Some(home));
    assert_eq!(w.place(home).tenant, Some(h2));
    assert_books_agree(&w);
}

#[test]
fn buy_good_takes_cheapest_seller_then_falls_back_to_trader() {
    let (mut w, t) = tiny_world();
    let low = FirmId(w.firms.len() as u32);
    let mut f = w.firms[t.farm.ix()].clone();
    f.id = low;
    f.name = "Low Farm".into();
    f.price = 1.5;
    f.sell_price = 1.5;
    f.stock = 3.0;
    f.workers.clear();
    f.manager = None;
    w.firms.push(f);
    assert!(near(market_price(&w, Good::Food), 1.5));
    let hid = w.person(t.ada).household;
    let (money, larder, till, low_till, before) = (w.household(hid).money, w.household(hid).stock[0], w.firm(t.farm).cash, w.firm(low).cash, coins(&w));

    assert_eq!(buy_good(&mut w, t.ada, Good::Food, 30.0, 1.0), 0.0, "nothing is on offer that cheap");
    let got = buy_good(&mut w, t.ada, Good::Food, 30.0, 5.0);
    let import = import_price(&w, Good::Food);
    assert!(near(got, 30.0));
    assert!(w.firm(low).stock < 1e-4 && w.firm(t.farm).stock < 1e-4, "both farms were bought out before the trader was used");
    assert!(near(w.firm(low).cash, low_till + 4.5) && near(w.firm(t.farm).cash, till + 40.0));
    assert!(near(w.econ.trader_sold, 7.0 * import));
    assert!(near(w.household(hid).money, money - 4.5 - 40.0 - 7.0 * import));
    assert!(near(w.household(hid).stock[0], larder + 30.0));
    assert!(near(w.firm(t.farm).today.sold, 20.0) && near(w.firm(t.farm).today.revenue, 40.0));
    assert!((coins(&w) - before + w.econ.trader_sold as f64).abs() < 1e-3, "the only coins gone are those the trader took away");

    // A buyer who will not pay the trader's price gets only what the farms have; a poor one only what they can pay for.
    let (mut w, t) = tiny_world();
    assert!(near(buy_good(&mut w, t.ada, Good::Food, 30.0, 2.5), 20.0));
    assert_eq!(w.econ.trader_sold, 0.0);
    let (mut w, t) = tiny_world();
    w.hh_of_mut(t.edith).money = 3.0;
    assert!(near(buy_good(&mut w, t.edith, Good::Food, 10.0, 5.0), 1.5));
    assert!(w.hh_of(t.edith).money.abs() < 1e-4);
}

#[test]
fn trader_terms_follow_commerce_and_inputs_and_gluts_pass_through_him() {
    let (mut w, t) = tiny_world();
    assert!(near(import_price(&w, Good::Food), 3.8) && near(export_price(&w, Good::Food), 1.5));
    assert!(near(market_price(&w, Good::Ale), import_price(&w, Good::Ale)), "nobody in town brews");
    w.tech[Field::Commerce] = 2.0;
    assert!(near(import_price(&w, Good::Food), 2.9) && near(export_price(&w, Good::Food), 1.75), "better commerce narrows the spread");
    w.tech[Field::Commerce] = 1.0;

    // At 08:00 the workshop, low on wood, buys from the trader (no lumberyard here), and the farm ships its glut out.
    w.slot = BUSINESS_SLOT;
    w.firms[t.workshop.ix()].input = 0.0;
    w.firms[t.farm.ix()].stock = 200.0;
    let before = coins(&w);
    let (shop_till, farm_till) = (w.firm(t.workshop).cash, w.firm(t.farm).cash);
    on_slot(&mut w);
    let bought = w.firm(t.workshop).input;
    assert!(bought > 1.0);
    assert!(near(w.firm(t.workshop).cash, shop_till - bought * import_price(&w, Good::Wood)));
    assert!(near(w.firm(t.workshop).today.input_cost, bought * import_price(&w, Good::Wood)));
    assert!(near(w.firm(t.farm).stock, 40.0), "stock above two and a half times the sales target is exported");
    assert!(near(w.firm(t.farm).cash, farm_till + 160.0 * export_price(&w, Good::Food)));
    assert!(w.econ.trader_sold > 0.0 && near(w.econ.trader_bought, 160.0 * export_price(&w, Good::Food)));
    assert!((coins(&w) - before - trader_net(&w)).abs() < 1e-3);
}

#[test]
fn set_owner_to_coop_and_to_state_leaves_a_consistent_firm() {
    let (mut w, t) = tiny_world();
    let farm_place = w.firm(t.farm).place;
    set_owner(&mut w, farm_place, Owner::Coop(t.farm));
    let f = w.firm(t.farm);
    assert_eq!(f.owner, Owner::Coop(t.farm));
    assert_eq!(w.place(farm_place).owner, Owner::Coop(t.farm));
    assert_eq!(f.manager, Some(t.ada), "the old boss stays on to run it");
    assert!(f.open && f.workers.len() == 4);
    for p in &f.workers { let j = w.person(*p).job.as_ref().unwrap(); assert!(!j.owner && j.wage > 0.0); }
    assert_books_agree(&w);
    // Members share what is in the till beyond the float, by time worked.
    for p in [t.ada, t.bram, t.edith, t.finn] { w.persons[p.ix()].work.slots_today = 32; }
    let (before, h2) = (coins(&w), w.hh_of(t.edith).money);
    firms::payroll(&mut w);
    assert!(near(w.firm(t.farm).cash, 12.0) && near(w.hh_of(t.edith).money, h2 + 34.0));
    assert!((coins(&w) - before).abs() < 1e-3);
    // A member has a stake in the result that a hired hand has not.
    let (mut hired, _) = tiny_world();
    hired.persons[t.bram.ix()].prefs[Pref::Diligence] = 0.9;
    w.persons[t.bram.ix()].prefs[Pref::Diligence] = 0.9;
    assert!(effort_of(&w, t.bram) > effort_of(&hired, t.bram));

    let shop_place = w.firm(t.workshop).place;
    set_owner(&mut w, shop_place, Owner::State(crate::testkit::SOUTH));
    let f = w.firm(t.workshop);
    assert_eq!((f.owner, f.jur), (Owner::State(crate::testkit::SOUTH), crate::testkit::SOUTH));
    assert_eq!(w.place(shop_place).owner, f.owner);
    assert_eq!(f.manager, Some(t.greta));
    let j = w.person(t.greta).job.as_ref().unwrap();
    assert!(!j.owner && near(j.wage, 9.0 * 1.25), "the former owner now manages for a salary");
    assert_books_agree(&w);
    // A state firm's wages come from its till and then its jurisdiction; with both empty, nobody is paid.
    w.firms[t.workshop.ix()].cash = 0.0;
    w.persons[t.hugo.ix()].work.slots_today = 32;
    let before = coins(&w);
    firms::payroll(&mut w);
    assert_eq!(w.person(t.hugo).work.unpaid_days, 1);
    assert!((coins(&w) - before).abs() < 1e-3);

    // Passed to a household, one of its adults takes over and the old manager becomes a hand.
    let h4 = w.person(t.hugo).household;
    set_owner(&mut w, shop_place, Owner::Household(h4));
    let f = w.firm(t.workshop);
    assert_eq!((f.owner, f.manager), (Owner::Household(h4), Some(t.hugo)));
    let j = w.person(t.hugo).job.as_ref().unwrap();
    assert!(j.owner && j.wage == 0.0);
    assert!(!w.person(t.greta).job.as_ref().unwrap().owner);
    assert_books_agree(&w);

    // A home that changes hands: its residents become tenants; given to them, owners again.
    let home = w.household(h4).home.unwrap();
    let h1 = w.person(t.ada).household;
    set_owner(&mut w, home, Owner::Household(h1));
    assert!(w.place(home).tenant == Some(h4) && w.place(home).rent > 0.0);
    set_owner(&mut w, home, Owner::Household(h4));
    assert_eq!(w.place(home).tenant, None);
    set_owner(&mut w, home, Owner::State(TOWN));
    assert_eq!((w.place(home).owner, w.place(home).tenant), (Owner::State(TOWN), Some(h4)));
    let (before, treasury) = (coins(&w), w.polity.jur(TOWN).treasury);
    housing::collect_rents(&mut w);
    assert!(w.polity.jur(TOWN).treasury > treasury, "rent on public housing goes to the treasury");
    assert!((coins(&w) - before).abs() < 1e-3);
    assert_books_agree(&w);
}

#[test]
fn public_body_hires_to_capacity_is_paid_by_its_treasury_and_loses_unpaid_staff() {
    let (mut w, t) = tiny_world();
    let watch = found_public_firm(&mut w, FirmKind::Watch, TOWN, "Town Watch", 2, 10.0);
    let f = w.firm(watch);
    assert_eq!((f.place, f.owner, f.jur, f.vacancies), (t.watchhouse, Owner::State(TOWN), TOWN, 2));
    assert_eq!(w.place(t.watchhouse).firm, Some(watch));
    assert!(!qualifies(&w, watch, t.joss) && !qualifies(&w, watch, t.cai), "too old and too young for the watch");
    assert_eq!(best_vacancy(&w, t.hugo, 9.5).map(|v| v.0), Some(watch));
    assert!(apply_for(&mut w, t.hugo, watch) && apply_for(&mut w, t.ida, watch));
    assert!(!apply_for(&mut w, t.finn, watch), "both posts are filled");
    assert!(!w.firm(t.workshop).workers.contains(&t.hugo) && w.firm(t.tavern_firm).manager.is_none());
    assert_eq!(w.person(t.hugo).job.as_ref().map(|j| j.role), Some(Role::Enforcer));
    assert_books_agree(&w);

    for p in [t.hugo, t.ida] { w.persons[p.ix()].work.slots_today = 32; }
    let (before, treasury, h4) = (coins(&w), w.polity.jur(TOWN).treasury, w.hh_of(t.hugo).money);
    firms::payroll(&mut w);
    assert!(near(w.polity.jur(TOWN).treasury, treasury - 20.0) && near(w.hh_of(t.hugo).money, h4 + 20.0));
    assert!((coins(&w) - before).abs() < 1e-3);

    // Cut the establishment and the last hired is dismissed; the wage follows `wage_offer`.
    w.firms[watch.ix()].capacity = 1;
    w.firms[watch.ix()].wage_offer = 12.0;
    start_of_day(&mut w);
    assert_eq!(w.firm(watch).workers, vec![t.hugo]);
    assert!(w.person(t.ida).job.is_none() && near(w.person(t.hugo).job.as_ref().unwrap().wage, 12.0));

    // An empty treasury: no vacancies are posted, and unpaid staff quit after two days.
    w.firms[watch.ix()].capacity = 3;
    w.polity.jur_mut(TOWN).treasury = 0.0;
    start_of_day(&mut w);
    assert_eq!(w.firm(watch).vacancies, 0);
    w.persons[t.hugo.ix()].work.slots_today = 32;
    firms::payroll(&mut w);
    assert!(w.person(t.hugo).job.is_some());
    assert!(w.polity.jur(TOWN).shortfall_today >= 12.0);
    w.persons[t.hugo.ix()].work.slots_today = 32;
    firms::payroll(&mut w);
    assert!(w.person(t.hugo).job.is_none() && w.firm(watch).workers.is_empty());
    assert_books_agree(&w);

    // A works crew turns its labour into amenity.
    let works = found_public_firm(&mut w, FirmKind::Works, TOWN, "Works Crew", 4, 6.0);
    assert_eq!(w.firm(works).place, t.plaza);
    w.firms[works.ix()].effort_now = 4.0;
    on_slot(&mut w);
    assert!(w.polity.jur(TOWN).amenity > 0.0 && w.firm(works).effort_now == 0.0);
}

#[test]
fn effort_and_reservation_wage_follow_the_person() {
    let (mut w, t) = tiny_world();
    assert!(effort_of(&w, t.ada) > effort_of(&w, t.bram), "the fruit of the owner's work is her own");
    assert_eq!(effort_of(&w, t.joss), 0.0, "no job, no effort");
    let base = effort_of(&w, t.bram);
    w.persons[t.bram.ix()].prefs[Pref::Diligence] = 0.9;
    assert!(effort_of(&w, t.bram) > base);
    w.persons[t.bram.ix()].prefs[Pref::Diligence] = 0.5;
    w.persons[t.bram.ix()].needs.hunger = 90.0;
    assert!(effort_of(&w, t.bram) < base);
    w.persons[t.bram.ix()].needs.hunger = 25.0;
    w.persons[t.bram.ix()].needs.health = 40.0;
    assert!(effort_of(&w, t.bram) < base);
    w.persons[t.bram.ix()].needs.health = 90.0;
    w.persons[t.bram.ix()].job.as_mut().unwrap().wage = 14.0;
    assert!(effort_of(&w, t.bram) > base, "better paid than most, they give more");
    w.persons[t.bram.ix()].job.as_mut().unwrap().wage = 9.0;
    // A lazy hand works harder under a boss who minds the takings.
    w.persons[t.bram.ix()].prefs[Pref::Diligence] = 0.1;
    let slack = effort_of(&w, t.bram);
    w.persons[t.ada.ix()].prefs[Pref::Wealth] = 1.0;
    assert!(effort_of(&w, t.bram) > slack);

    let r = reservation_wage(&w, t.edith);
    assert!(r > 0.0 && r < 9.0);
    w.hh_of_mut(t.edith).money += 400.0;
    let rich = reservation_wage(&w, t.edith);
    assert!(rich > r, "savings make work less pressing");
    w.hh_of_mut(t.edith).money -= 400.0;
    w.persons[t.edith.ix()].income.unearned_avg = 4.0;
    assert!(reservation_wage(&w, t.edith) > r, "so does income that comes without labour");
    w.persons[t.edith.ix()].income.unearned_avg = 0.0;
    w.persons[t.edith.ix()].prefs[Pref::Diligence] = 0.9;
    assert!(reservation_wage(&w, t.edith) < r, "the diligent ask less");

    // Someone whose wage is far below what they would work for leaves, once they have given the job a few days.
    w.persons[t.edith.ix()].prefs[Pref::Diligence] = 0.0;
    w.persons[t.edith.ix()].income.unearned_avg = 12.0;
    w.slot = 4 * SLOTS_PER_DAY;
    start_of_day(&mut w);
    assert!(w.person(t.edith).job.is_none() && w.person(t.finn).job.is_some());
    assert!(w.person(t.edith).diary.iter().any(|d| d.text.contains("without the wage")));
    assert_books_agree(&w);
}

#[test]
fn tavern_sells_cups_from_its_ale() {
    let (mut w, t) = tiny_world();
    let i = t.tavern_firm.ix();
    let (before, money, till) = (coins(&w), w.hh_of(t.bram).money, w.firms[i].cash);
    assert!(buy_service(&mut w, t.bram, t.tavern_firm, Priced::Ale));
    assert!(near(w.firms[i].input, 9.5), "a cup is half a unit of ale");
    assert!(near(w.hh_of(t.bram).money, money - 2.0) && near(w.firms[i].cash, till + 2.0));
    assert!(near(w.firms[i].today.sold, 1.0) && near(w.firms[i].today.revenue, 2.0));
    assert!((coins(&w) - before).abs() < 1e-3);
    assert!(!buy_service(&mut w, t.bram, t.tavern_firm, Priced::Healthcare), "a tavern is not a clinic");
    assert!(!buy_service(&mut w, t.bram, t.farm, Priced::Food), "a farm sells no services");
    w.hh_of_mut(t.edith).money = 1.0;
    assert!(!buy_service(&mut w, t.edith, t.tavern_firm, Priced::Ale), "cannot pay");
    w.firms[i].input = 0.3;
    assert!(!buy_service(&mut w, t.bram, t.tavern_firm, Priced::Ale), "the barrels are dry");

    // A busy tavern puts its price up, an empty one down; low on ale, it restocks at 08:00.
    w.firms[i].today.sold = 60.0;
    w.firms[i].avg_sales = 60.0;
    start_of_day(&mut w);
    assert!(w.firms[i].price > 2.0);
    assert!(near(w.stats.drink_price, w.firms[i].sell_price));
    w.slot = BUSINESS_SLOT;
    on_slot(&mut w);
    assert!(w.firms[i].input > 1.0 && w.econ.trader_sold > 0.0, "ale is bought in (from the trader, there being no brewer)");
    let (mut w, t) = tiny_world();
    w.firms[i].price = 5.0;
    w.firms[i].avg_sales = 1.0;
    start_of_day(&mut w);
    assert!(w.firm(t.tavern_firm).price < 5.0);
    assert!(w.firm(t.tavern_firm).price > market_price(&w, Good::Ale) * 0.5, "never below what the ale in the cup costs");
}

#[test]
fn a_firm_that_has_shut_rather_than_break_a_rule_sells_and_makes_nothing() {
    // `law` forbids nothing while it is a stub, so the manager's standing is set by hand.
    let (mut w, t) = tiny_world();
    let i = t.farm.ix();
    w.firms[i].effort_now = 3.0;
    on_slot(&mut w);
    assert_eq!((w.firms[i].econ.produce.standing, w.firms[i].econ.produce.day), (Standing::Lawful, w.day()), "the day's first work is put to the law");
    assert!(near(buy_good(&mut w, t.greta, Good::Food, 1.0, 5.0), 1.0));
    assert_eq!(w.firms[i].econ.sell.standing, Standing::Lawful);
    assert_eq!(w.firms[i].econ.last_buyer, Some(t.greta));

    // The manager has just decided to comply with a ban on selling: buyers must go to the trader.
    w.firms[i].econ.sell = LawCheck { day: w.day(), slot: w.slot, standing: Standing::Complying, statute: StatuteId(1), clause: 0 };
    let (stock, till) = (w.firms[i].stock, w.firms[i].cash);
    assert!(near(buy_good(&mut w, t.greta, Good::Food, 2.0, 5.0), 2.0));
    assert!(w.firms[i].stock == stock && w.firms[i].cash == till && w.econ.trader_sold > 0.0);
    assert_eq!(buy_good(&mut w, t.greta, Good::Food, 2.0, 2.5), 0.0, "and those who will not pay his price go without");
    // Defying it instead, the farm sells as before.
    w.firms[i].econ.sell.standing = Standing::Defying;
    assert!(near(buy_good(&mut w, t.greta, Good::Food, 2.0, 2.5), 2.0));
    assert!(near(w.firms[i].stock, stock - 2.0));

    // A firm suspended for the day turns no effort into goods, and is not on the market at all.
    w.firms[i].suspended = true;
    w.firms[i].effort_now = 3.0;
    let stock = w.firms[i].stock;
    on_slot(&mut w);
    assert!(w.firms[i].stock == stock && w.firms[i].effort_now == 0.0);
    assert!(near(market_price(&w, Good::Food), import_price(&w, Good::Food)));
    // Next morning it opens its doors again and the question is put afresh.
    w.slot = SLOTS_PER_DAY;
    start_of_day(&mut w);
    assert!(!w.firms[i].suspended && w.firms[i].illicit.is_none());
    w.firms[i].effort_now = 3.0;
    on_slot(&mut w);
    assert!(w.firms[i].stock > stock * 0.97, "work goes on");
    assert_eq!((w.firms[i].econ.produce.standing, w.firms[i].econ.produce.day), (Standing::Lawful, 1));
}

#[test]
fn theft_moves_goods_not_coins() {
    let (mut w, t) = tiny_world();
    let before = coins(&w);
    let larder = w.hh_of(t.finn).stock[0];
    assert_eq!(steal_goods(&mut w, t.finn, Good::Food, 2.0), (2.0, Some(t.farm)));
    assert!(near(w.firm(t.farm).stock, 18.0) && near(w.hh_of(t.finn).stock[0], larder + 2.0));
    assert_eq!(steal_goods(&mut w, t.finn, Good::Ale, 1.0), (0.0, None), "nobody has a stall of ale");
    assert_eq!(steal_goods(&mut w, t.finn, Good::Food, 50.0).0, 18.0, "no more than is on the stall");
    assert_eq!(coins(&w), before);
}

#[test]
fn failing_firm_closes_and_reopens_when_its_owners_can_stake_it() {
    let (mut w, t) = tiny_world();
    let i = t.workshop.ix();
    let h3 = w.person(t.greta).household;
    w.firms[i].cash = -50.0;
    w.firms[i].econ.loss_days = 8;
    w.households[h3.ix()].money = 0.0;
    let before = coins(&w);
    start_of_day(&mut w);
    assert!(!w.firms[i].open && w.firms[i].workers.is_empty() && w.firms[i].vacancies == 0);
    assert!(w.person(t.hugo).job.is_none() && w.person(t.greta).job.is_none());
    assert!(w.chronicle.iter().any(|c| c.text.contains("has closed")));
    assert!((coins(&w) - before).abs() < 1e-3, "its debts stay on its books");
    assert!(best_vacancy(&w, t.hugo, 0.0).map(|v| v.0) != Some(t.workshop));

    w.slot += SLOTS_PER_DAY;
    w.households[h3.ix()].money = 300.0;
    let before = coins(&w);
    start_of_day(&mut w);
    assert!(!w.firms[i].open, "not so soon");
    w.slot += 5 * SLOTS_PER_DAY;
    start_of_day(&mut w);
    assert!(w.firms[i].open && w.firms[i].cash >= 0.0);
    assert_eq!(w.firms[i].manager, Some(t.greta));
    assert!(w.person(t.greta).job.as_ref().map(|j| j.owner).unwrap_or(false));
    assert!((coins(&w) - before).abs() < 1e-3, "the stake came out of the owners' purse");
    assert_books_agree(&w);
}

#[test]
fn owners_draw_profit_and_refill_an_empty_till() {
    let (mut w, t) = tiny_world();
    let i = t.farm.ix();
    w.firms[i].cash = 500.0;
    let (before, h1) = (coins(&w), w.hh_of(t.ada).money);
    firms::plan_firms(&mut w);
    assert!(w.firms[i].cash < 500.0 && w.hh_of(t.ada).money > h1);
    assert!(w.person(t.ada).income.profit > 0.0 || !money::stand_in::active());
    assert!((coins(&w) - before).abs() < 1e-3);
    w.firms[i].cash = -20.0;
    let (before, h1) = (coins(&w), w.hh_of(t.ada).money);
    firms::plan_firms(&mut w);
    assert!(near(w.firms[i].cash, 0.0) && near(w.hh_of(t.ada).money, h1 - 20.0));
    assert!((coins(&w) - before).abs() < 1e-3);
}

#[test]
fn building_charges_the_owner_only_for_a_house_that_stands() {
    let (mut w, t) = tiny_world();
    let h3 = w.person(t.greta).household;
    w.households[h3.ix()].money = 400.0;
    let (before, homes) = (coins(&w), w.places.len());
    match build_home(&mut w, Owner::Household(h3)) {
        Some(p) => {
            assert_eq!(w.place(p).owner, Owner::Household(h3));
            assert!(w.household(h3).money < 400.0 && w.place(p).rent > 0.0);
            assert!((coins(&w) - before - trader_net(&w)).abs() < 1e-2, "paid to sellers in town or to the trader and the builders from outside");
        }
        None => {
            assert_eq!(w.places.len(), homes);
            assert_eq!(coins(&w), before, "no room, no charge");
        }
    }
    w.households[h3.ix()].money = 5.0;
    let before = coins(&w);
    assert!(build_home(&mut w, Owner::Household(h3)).is_none(), "cannot cover the cost");
    assert!(build_home(&mut w, Owner::None).is_none());
    assert_eq!(coins(&w), before);
}

#[test]
fn move_in_makes_owner_or_tenant() {
    let (mut w, t) = tiny_world();
    let (h2, h4) = (w.person(t.edith).household, w.person(t.hugo).household);
    let (rented, owned) = (w.household(h2).home.unwrap(), w.household(h4).home.unwrap());
    // The tenants leave their rented house for one given to them.
    w.households[h4.ix()].home = None;
    set_owner(&mut w, owned, Owner::Household(h2));
    move_in(&mut w, h2, owned);
    assert_eq!((w.household(h2).home, w.place(owned).tenant, w.place(rented).tenant), (Some(owned), None, None));
    assert_eq!(w.place(rented).name, "Vacant House");
    // The household without a home takes the vacated one as tenants.
    move_in(&mut w, h4, rented);
    assert_eq!((w.household(h4).home, w.place(rented).tenant), (Some(rented), Some(h4)));
    assert!(w.person(t.hugo).diary.iter().any(|d| d.text.contains("taken a house")));
    assert_books_agree(&w);
}

#[test]
fn coins_change_only_by_trader_flows_over_a_week() {
    let (mut w, t) = tiny_world();
    w.slot = 0;
    let base = coins(&w);
    for day in 0..7 {
        live_day(&mut w, &t);
        let drift = coins(&w) - base - trader_net(&w);
        assert!(drift.abs() < 0.05, "day {day}: {drift} coins appeared from nowhere");
        assert_books_agree(&w);
    }
    assert!(w.econ.trader_sold > 0.0, "the workshop's wood and the tavern's ale had to be imported");
    assert!(w.persons.iter().any(|p| p.income.wage > 0.0) || !money::stand_in::active());
    assert!(w.firm(t.farm).yesterday.produced > 0.0 && w.firm(t.workshop).yesterday.produced > 0.0);
    assert!(w.households.iter().all(|h| h.econ.spend_avg > 0.0));

    // The same week lived again from the same start comes out the same.
    let (mut w2, t2) = tiny_world();
    w2.slot = 0;
    for _ in 0..7 { live_day(&mut w2, &t2); }
    assert_eq!(coins(&w), coins(&w2));
    assert_eq!(w.firm(t.farm).price, w2.firm(t.farm).price);
}

#[test]
fn two_months_of_trade_stay_sane() {
    let (mut w, t) = tiny_world();
    w.slot = 0;
    let base = coins(&w);
    for _ in 0..60 { live_day(&mut w, &t); }
    assert_books_agree(&w);
    assert!((coins(&w) - base - trader_net(&w)).abs() < 1.0);
    for f in &w.firms {
        if let Some(g) = f.kind.output() { assert!(f.price >= g.base_price() * 0.25 - 1e-3 && f.price <= import_price(&w, g) * 1.7 + 1e-3, "{} asks {}", f.name, f.price); }
        assert!(f.wage_offer >= 1.0 && f.wage_offer < 100.0);
    }
    assert!(w.stats.price.iter().all(|p| *p > 0.0 && p.is_finite()));
    let json = serde_json::to_string(&w).unwrap();
    let back: World = serde_json::from_str(&json).unwrap();
    assert_eq!(back.econ.trader_sold, w.econ.trader_sold);
    assert_eq!(back.firms[t.farm.ix()].econ.loss_days, w.firms[t.farm.ix()].econ.loss_days);
}

#[test]
fn leaving_settles_the_part_day_worked() {
    let (mut w, t) = tiny_world();
    w.persons[t.finn.ix()].work.slots_today = 16;
    let (before, till, h2) = (coins(&w), w.firm(t.farm).cash, w.hh_of(t.finn).money);
    leave_job(&mut w, t.finn, "Left to try my luck elsewhere.");
    assert!(w.person(t.finn).job.is_none() && !w.firm(t.farm).workers.contains(&t.finn));
    assert!(near(w.firm(t.farm).cash, till - 4.5) && near(w.hh_of(t.finn).money, h2 + 4.5), "half a day's wage for half a day");
    assert_eq!(w.person(t.finn).work.slots_today, 0);
    assert!(w.person(t.finn).diary.iter().any(|d| d.text.contains("try my luck")));
    assert!((coins(&w) - before).abs() < 1e-3);
    // The manager leaving leaves the firm without one until the next morning's plan finds another.
    leave_job(&mut w, t.ida, "");
    assert_eq!(w.firm(t.tavern_firm).manager, None);
    leave_job(&mut w, t.ida, "");
    assert_books_agree(&w);
}
