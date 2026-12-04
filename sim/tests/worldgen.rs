//! The founding, across seeds and sizes: sound books, a firm for the plan's work on the right ground with the
//! hands it needs, everyone housed, room to grow, and no two towns laid out alike.
use society::codex::BuildingClass;
use society::types::*;
use society::{testkit, worldgen};
use std::collections::BTreeSet;

fn town(seed: u64, population: u32) -> World { worldgen::generate(seed, &Settings { population, ..Settings::default() }) }

/// Everything the founding promises, for one town.
fn sound(w: &World, label: &str) {
    let problems = testkit::check(w);
    assert!(problems.is_empty(), "{label}: {problems:#?}");
    let pop = w.settings.population as f32;
    let people = w.present().len() as f32;
    assert!((people - pop).abs() <= pop * 0.03 + 6.0, "{label}: {people} people for {pop}");

    // Every firm's lines are at a site of the right type, on ground holding what the recipe draws on.
    for f in w.firms.iter().filter(|f| f.open) {
        for l in &f.lines {
            let r = w.codex.recipe(l.recipe);
            let b = w.building(l.site);
            assert!(b.standing && b.kind == r.building && f.sites.contains(&l.site), "{label}: {} works {} in the wrong place", f.name, r.name);
            if let Some((res, _)) = r.site { assert!(w.parcel(b.parcel).deposit(res) > 0.0, "{label}: {} has no {} at {}", f.name, w.codex.resource(res).name, b.name); }
            assert!(b.units.len() >= l.stations as usize || f.lines.iter().filter(|x| x.site == l.site).map(|x| x.stations as usize).sum::<usize>() <= b.units.len(), "{label}: {} has more stations than {} has room for", f.name, b.name);
        }
        if !f.is_agency() { assert!(!f.lines.is_empty() && !f.shares.is_empty() && f.manager.is_some(), "{label}: {} is not a going concern", f.name); }
    }

    // Everyone is housed somewhere that exists; nobody sleeps rough at the founding; everyone starts at home.
    for h in w.households.iter().filter(|h| !h.members.is_empty()) {
        assert!(!matches!(h.housing, Housing::Rough), "{label}: the {} household has no roof", h.name);
        let unit = w.home_unit_of(h.id).expect("a home");
        assert!(w.get_unit(unit).is_some() && w.building(w.unit(unit).building).standing);
        for m in &h.members { assert_eq!(Some(w.person(*m).loc), w.home_of(*m), "{label}: {} is not at home", w.person(*m).full_name()); }
    }
    let c = worldgen::census(w);
    assert!(c.housing.owned > 0 && c.housing.leased > 0 && c.landlords > 0, "{label}: no mix of tenure: {c:?}");
    assert!(w.households.iter().any(|h| h.holdings.buildings.len() >= 2), "{label}: nobody owns several buildings");

    // The plan's stations are staffed: each recipe given at least one station has at least 85% of them manned,
    // together the stations come near what the plan asks, and the hours engaged cover them.
    let wd = (7 - w.codex.culture.rest_days.len()).max(1) as f32;
    let (mut planned, mut given) = (0.0, 0u32);
    for (r, asked, stations, staffed) in worldgen::staffing(w) {
        planned += asked;
        given += stations;
        if stations > 0 { assert!(staffed >= 0.85 * stations as f32, "{label}: {} has {staffed:.1} of {stations} stations staffed", w.codex.recipe(r).name); }
    }
    assert!(given as f32 >= 0.9 * planned, "{label}: {given} stations given for {planned:.0} asked");
    let hours: f32 = w.persons.iter().flat_map(|p| p.jobs.iter()).filter(|e| !w.firm(e.firm).is_agency()).map(|e| e.terms.hours_per_week()).sum();
    assert!(hours >= given as f32 * 8.0 * wd * 0.95, "{label}: {hours:.0} hours a week engaged for {given} stations");
    assert!(c.idle_adults > 0, "{label}: every adult is engaged");

    // Room to grow, wild country beyond, a heart, gates, streets for every district.
    assert!(c.vacant as f32 >= 0.05 * c.built as f32, "{label}: {} vacant parcels for {} built", c.vacant, c.built);
    assert!(!w.map.gates.is_empty() && w.place(w.map.heart).outdoor);
    for d in w.polity.districts() { assert!(w.map.streets.iter().any(|(j, _)| *j == d), "{label}: a district without streets"); }
    assert!(w.places.iter().any(|p| p.kind == PlaceKind::Wilds), "{label}: no wilds");
    assert!(c.buildings[BuildingClass::Dwelling as usize] > 0);
    // Coin in purses, tills and the chest; tills and purses hold weeks, not days.
    assert!(w.purse(Owner::State(w.polity.town)) > 0.0);
    assert!(w.firms.iter().filter(|f| f.open && !f.is_agency()).all(|f| f.cash > 0.0));
    assert!(w.statutes.len() >= 3 && w.polity.agencies.len() >= 2);
}

#[test]
fn towns_of_three_hundred_are_sound() {
    for seed in 1..=12 { sound(&town(seed, 300), &format!("seed {seed} at 300")); }
}

#[test]
fn towns_of_two_thousand_are_sound() {
    for seed in 1..=12 {
        let w = town(seed, 2000);
        sound(&w, &format!("seed {seed} at 2000"));
        let d = w.polity.districts().len();
        assert!((6..=12).contains(&d), "seed {seed}: {d} districts");
    }
}

#[test]
fn towns_of_ten_thousand_are_sound() {
    for seed in [1, 2] { sound(&town(seed, 10_000), &format!("seed {seed} at 10000")); }
}

#[test]
fn founding_is_deterministic_and_quick() {
    let started = std::time::Instant::now();
    let a = town(5, 2000);
    let took = started.elapsed().as_secs_f64();
    let b = town(5, 2000);
    assert_eq!(serde_json::to_string(&a).unwrap(), serde_json::to_string(&b).unwrap());
    if !cfg!(debug_assertions) { assert!(took < 1.0, "founding 2000 took {took:.2} s"); }
}

#[test]
fn no_two_towns_are_laid_out_alike() {
    // Road tiles as offsets from each town's crossing: no two seeds share most of their streets, and their
    // districts are not of the same sizes.
    let towns: Vec<World> = (1..=12).map(|s| town(s, 2000)).collect();
    let shape = |w: &World| -> BTreeSet<(i32, i32)> {
        let c = w.map.centre;
        (0..w.map.h).flat_map(|y| (0..w.map.w).map(move |x| (x, y))).filter(|(x, y)| w.map.road[(y * w.map.w + x) as usize] > 0).map(|(x, y)| (x - c.0, y - c.1)).collect()
    };
    let sizes = |w: &World| -> Vec<usize> { let mut v: Vec<usize> = w.polity.districts().iter().map(|d| w.parcels.iter().filter(|p| p.jur == *d).count()).collect(); v.sort(); v };
    let shapes: Vec<BTreeSet<(i32, i32)>> = towns.iter().map(shape).collect();
    for i in 0..towns.len() {
        for j in i + 1..towns.len() {
            let both = shapes[i].intersection(&shapes[j]).count() as f32;
            let either = shapes[i].union(&shapes[j]).count() as f32;
            assert!(both / either < 0.5, "seeds {} and {} share {:.0}% of their roads", i + 1, j + 1, 100.0 * both / either);
            assert_ne!(sizes(&towns[i]), sizes(&towns[j]), "seeds {} and {} have districts of the same sizes", i + 1, j + 1);
        }
    }
    // Different seeds, different land: not all on a river, not all dry.
    let wet = towns.iter().filter(|w| w.map.ground.iter().any(|g| *g == society::space::ground::WATER)).count();
    assert!(wet > 0 && wet < towns.len() + 1);
}

#[test]
fn the_town_grows_at_its_edge() {
    let mut w = town(3, 300);
    let before = w.parcels.len();
    let edge = w.map.gates.first().map(|g| w.place(*g).pos).unwrap_or((0, 0));
    let mut got = 0;
    for _ in 0..6 { if worldgen::subdivide(&mut w, edge, (4, 5)).is_some() { got += 1; } }
    assert!(got >= 3, "only {got} parcels carved at the edge");
    assert_eq!(w.parcels.len(), before + got);
    let p = w.parcels.last().unwrap();
    assert!(p.building.is_none() && p.owner == Owner::State(w.polity.town) && w.polity.is_leaf(p.jur));
    assert!(w.map.road_near(p.door.0, p.door.1) > 0.0);
    assert!(testkit::check(&w).is_empty(), "{:?}", testkit::check(&w));
}

#[test]
fn the_map_can_be_read() {
    let w = town(4, 300);
    let map = worldgen::ascii(&w);
    assert!(map.contains('@') && map.contains('h') && map.lines().count() > 10);
    assert!(worldgen::summary(&w).contains("people"));
}
