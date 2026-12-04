//! The housing market in a synthetic town built from a generated world, driven by stand-ins for the neighbouring
//! modules (`public::harness`): rents and vacancy against scarcity, what a dominant landlord comes to charge, who
//! ends up as guests or on the street when incomes fall, arrears and eviction, building where it pays.
use society::codex::gen::{generate, GenOptions};
use society::housing;
use society::public::harness::{self, Spec};
use society::testkit::{check, tiny_world};
use society::types::*;

fn run(w: &mut World, days: u32, income: f32) { for _ in 0..days { harness::day(w, income); } }

/// Mean rent a day of leased dwellings, and the share of dwellings standing empty.
fn rents(w: &World) -> (f32, f32) {
    let (mut sum, mut n, mut empty, mut all) = (0.0, 0, 0, 0);
    for u in &w.units {
        if u.kind != UnitKind::Dwelling || !w.buildings[u.building.ix()].standing { continue; }
        all += 1;
        match u.tenure { Tenure::Lease { rent, .. } => { sum += rent; n += 1; } Tenure::Vacant => empty += 1, _ => {} }
    }
    (if n > 0 { sum / n as f32 } else { 0.0 }, empty as f32 / all.max(1) as f32)
}

fn counts(w: &World) -> HousingCount { society::stats::refresh(&mut w.clone()); let mut c = w.clone(); society::stats::refresh(&mut c); c.stats.housing }

#[test]
fn rents_and_vacancy_follow_scarcity() {
    let codex = generate(5, GenOptions::default());
    let mut out = Vec::new();
    for ratio in [0.9f32, 1.0, 1.25] {
        let mut spec = Spec::new(5, 800);
        spec.dwellings_per_household = ratio;
        spec.landlord_share = 0.5;
        let (mut w, _) = harness::town(codex.clone(), &spec);
        for d in 0..84 {
            if d % 21 == 0 {
                let leased: Vec<&Unit> = w.units.iter().filter(|u| matches!(u.tenure, Tenure::Lease { tenant: Owner::Household(_), .. })).take(3).collect();
                for u in leased { let Tenure::Lease { rent, .. } = u.tenure else { continue }; let b = &w.housing.book[u.id.ix()]; println!("    day {d} unit {}: rent {rent:.2} ask {:.2} anchor {:.2} cut {:.2} level {:.2}", u.id.0, u.ask, b.anchor, b.cut, w.housing.landlords.iter().find(|l| l.owner == w.buildings[u.building.ix()].owner).map(|l| l.level).unwrap_or(-1.0)); }
            }
            harness::day(&mut w, 1.0);
        }
        let (rent, vacancy) = rents(&w);
        let c = counts(&w);
        let house = w.codex.landmarks.house;
        let one = w.buildings.iter().find(|b| b.kind == house && b.standing).map(|b| b.id).unwrap();
        println!("  (a day's wage {:.1}; a house costs {:.0} to build; what a roof is worth a day to the first household {:.2}; land {:.1} a tile)", w.day_wage(), housing::build_cost(&w, house, w.buildings[one.ix()].rect.area() as f32).coins, housing::shelter_worth(&w, HouseholdId(0)), housing::land_value_per_tile(&w, w.buildings[one.ix()].parcel));
        println!("dwellings per household {ratio:.2}: mean rent {rent:.2}/day ({:.0}% of a day's wage), vacancy {:.1}%, owned {} leased {} guests {} nightly {} rough {}, built {}", 100.0 * rent / w.day_wage(), 100.0 * vacancy, c.owned, c.leased, c.guest, c.nightly, c.rough, w.housing.tally.built);
        let bad = check(&w);
        assert!(bad.is_empty(), "{:?}", &bad[..bad.len().min(6)]);
        out.push((rent, vacancy));
    }
    assert!(out[0].0 > out[2].0, "scarce housing lets dearer than plentiful: {out:?}");
    assert!(out[0].1 < out[2].1, "and stands empty less: {out:?}");
}

#[test]
fn a_dominant_landlord_finds_out_what_it_can_charge() {
    let codex = generate(8, GenOptions::default());
    let mut res = Vec::new();
    for big in [0.0f32, 0.9] {
        let mut spec = Spec::new(8, 800);
        spec.landlord_share = 0.6;
        spec.big_landlord = big;
        spec.dwellings_per_household = 1.0;
        let (mut w, t) = harness::town(codex.clone(), &spec);
        run(&mut w, 140, 1.0);
        let (rent, vacancy) = rents(&w);
        let level = t.big_landlord.and_then(|h| w.housing.landlords.iter().find(|l| l.owner == Owner::Household(h))).map(|l| l.level).unwrap_or(0.0);
        let mean_level = w.housing.landlords.iter().filter(|l| matches!(l.owner, Owner::Household(_))).map(|l| l.level).sum::<f32>() / w.housing.landlords.len().max(1) as f32;
        println!("largest landlord holds {:.0}% of let dwellings: mean rent {rent:.2} ({:.0}% of a day's wage), vacancy {:.1}%, its asking level {level:.2}, all landlords' mean level {mean_level:.2}", big * 100.0, 100.0 * rent / w.day_wage(), vacancy * 100.0);
        assert!(check(&w).is_empty());
        res.push(rent);
    }
    assert!(res[1] > res[0], "a landlord holding most of the town's let dwellings comes to charge more: {res:?}");
}

#[test]
fn when_incomes_fall_some_go_to_kin_or_the_street() {
    let codex = generate(11, GenOptions::default());
    let mut spec = Spec::new(11, 800);
    spec.landlord_share = 0.6;
    let (mut w, _) = harness::town(codex, &spec);
    run(&mut w, 42, 1.0);
    let before = counts(&w);
    let evicted = w.housing.tally.evictions;
    run(&mut w, 84, 0.25);
    let after = counts(&w);
    println!("before: owned {} leased {} guests {} nightly {} rough {}; after incomes fell to a quarter: owned {} leased {} guests {} nightly {} rough {}; evictions {}", before.owned, before.leased, before.guest, before.nightly, before.rough, after.owned, after.leased, after.guest, after.nightly, after.rough, w.housing.tally.evictions - evicted);
    assert!(after.leased < before.leased, "fewer can keep a lease");
    assert!(after.guest + after.rough + after.nightly > before.guest + before.rough + before.nightly);
    assert!(check(&w).is_empty());
}

/// What housing's and public's own routines cost a simulated day, per person (microseconds), in a synthetic town
/// of this many people with shields kept by an agency: the mornings and nights of both modules only.
fn timing(people: u32, days: u32) -> f64 {
    let codex = generate(21, GenOptions::default());
    let mut spec = Spec::new(21, people);
    spec.shields = harness::Shields::All;
    let (mut w, _) = harness::town(codex, &spec);
    run(&mut w, 7, 1.0);
    let mut spent = std::time::Duration::ZERO;
    for _ in 0..days {
        w.rng = society::rng::Rng::for_slot(w.luck, w.slot);
        society::stats::refresh(&mut w);
        let t0 = std::time::Instant::now();
        society::public::start_of_day(&mut w);
        housing::start_of_day(&mut w);
        spent += t0.elapsed();
        harness::stand_in(&mut w, 1.0);
        let t1 = std::time::Instant::now();
        housing::end_of_day(&mut w);
        society::public::end_of_day(&mut w);
        spent += t1.elapsed();
        society::stats::end_of_day(&mut w);
        w.slot += SLOTS_PER_DAY;
        w.day_begun = w.day() - 1;
    }
    spent.as_secs_f64() * 1e6 / days as f64 / w.persons.iter().filter(|p| p.present).count() as f64
}

#[test]
#[ignore]
fn timing_print() {
    for people in [2000u32, 10000] {
        println!("{people} people: housing and public together take {:.2} microseconds a person a simulated day", timing(people, 56));
    }
}

#[test]
fn a_tenant_who_cannot_pay_is_put_out_in_time() {
    let (mut w, t) = tiny_world();
    let tenants = w.person(t.tenant).household;
    let Housing::Unit { unit } = w.household(tenants).housing else { panic!() };
    let purse = w.household(tenants).money;
    w.sink(Owner::Household(tenants), purse, Door::Loss);
    let mut put_out = None;
    for d in 0..40 {
        housing::end_of_day(&mut w);
        w.slot += SLOTS_PER_DAY;
        housing::start_of_day(&mut w);
        if w.household(tenants).housing != (Housing::Unit { unit }) { put_out = Some(d); break; }
    }
    let d = put_out.expect("evicted at last");
    assert!(d >= 2, "not on the first night");
    assert!(w.housing.tally.evictions == 1);
    assert!(check(&w).is_empty(), "{:?}", check(&w));
}

#[test]
fn guests_are_kept_as_long_as_the_hosts_will_have_them() {
    let (mut w, t) = tiny_world();
    let host = w.person(t.keeper).household;
    let guests = w.person(t.idle).household;
    assert!(housing::would_host(&w, host, guests).is_some());
    // Strangers who would crowd the house to bursting are not taken in for nothing.
    for p in w.persons.iter_mut() { p.friends.clear(); }
    w.person_mut(t.keeper).prefs[Pref::Community] = 0.0;
    w.person_mut(t.elder).prefs[Pref::Community] = 0.0;
    let host_stays = housing::would_host(&w, host, guests);
    assert!(host_stays.is_none_or(|board| board > 0.0), "strangers pay board or go: {host_stays:?}");
}

#[test]
fn builders_build_where_it_pays() {
    let codex = generate(13, GenOptions::default());
    let mut spec = Spec::new(13, 800);
    spec.dwellings_per_household = 0.8;
    spec.landlord_share = 0.6;
    let (mut w, _) = harness::town(codex, &spec);
    // The well-off have coin to build with.
    for h in 0..w.households.len() { if h % 5 == 0 { w.mint(Owner::Household(HouseholdId(h as u32)), 400.0 * w.day_wage(), Door::Mint); } }
    let before = w.buildings.iter().filter(|b| b.standing).count();
    run(&mut w, 140, 1.0);
    let after = w.buildings.iter().filter(|b| b.standing).count();
    println!("sites opened and finished: {} built, {} going up; standing {before} -> {after}", w.housing.tally.built, w.housing.sites.len());
    assert!(w.housing.tally.built > 0, "someone found it worth building");
    assert!(check(&w).is_empty());
}
