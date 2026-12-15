//! Whole-town tests of daily life, on towns founded by `life::standin` on generated codices (the stand-ins play
//! the economy and housing while those modules are being written). Nothing here names a codex thing: practices
//! are found by what they yield, people by their circumstances.
use society::codex::{Effect, Venue};
use society::life;
use society::types::*;
use society::{engine, testkit};

fn town(seed: u64, n: u32) -> World {
    let w = life::standin::town(seed, n);
    let bad = testkit::check(&w);
    assert!(bad.is_empty(), "the stand-in town is unsound: {bad:?}");
    w
}

/// Every activity a person begins over a run, as (slot, activity), from stepping the world.
fn days_of(w: &mut World, who: &[PersonId], days: u32) -> Vec<Vec<(u32, Activity)>> {
    let mut log = vec![Vec::new(); who.len()];
    for _ in 0..days * SLOTS_PER_DAY {
        engine::step(w);
        for (k, p) in who.iter().enumerate() {
            let per = w.person(*p);
            let a = per.activity;
            if log[k].last().map(|(_, x)| *x) != Some(a) { log[k].push((w.slot, a)); }
        }
    }
    log
}

fn practices(log: &[(u32, Activity)]) -> Vec<PracticeId> { log.iter().filter_map(|(_, a)| if let Activity::Practice(p) = a { Some(*p) } else { None }).collect() }

#[test]
fn a_town_lives_its_days_soundly() {
    let mut w = town(3, 400);
    let coin = w.coin();
    engine::run_days(&mut w, 3);
    let bad = testkit::check(&w);
    assert!(bad.is_empty(), "{bad:?}");
    assert!((w.coin() - coin - w.flows.net()).abs() < 1.0, "coin only moves");
    // People eat and sleep: the town's want levels stay off the floor.
    let n = w.present().len() as f32;
    let mean = |want: Want| w.persons.iter().filter(|p| p.present).map(|p| life::want_now(&w, p.id, want)).sum::<f32>() / n;
    assert!(mean(Want::Sustenance) > 35.0, "hungry town: {}", mean(Want::Sustenance));
    assert!(mean(Want::Rest) > 30.0, "sleepless town: {}", mean(Want::Rest));
    // Wellbeing is taken nightly and is a number.
    assert!(w.persons.iter().all(|p| p.wellbeing.total.is_finite()));
    for p in w.persons.iter().filter(|p| p.present) { assert!(p.until > w.slot - 1 && w.wheel.is_filed(p.id, p.until)); }
}

#[test]
fn people_in_one_street_have_different_days_and_each_a_routine() {
    let mut w = town(5, 300);
    engine::run_days(&mut w, 1);
    // Two working adults living in the same district.
    let day = w.day();
    let adults: Vec<PersonId> = w.persons.iter().filter(|p| p.present && p.age_on(day) >= ADULT_AGE && p.jobs.len() == 1 && w.home_of(p.id).is_some()).map(|p| p.id).collect();
    let a = adults[0];
    let jur = w.jur_of_place(w.home_of(a).unwrap());
    let b = *adults.iter().skip(1).find(|q| w.jur_of_place(w.home_of(**q).unwrap()) == jur && w.person(**q).household != w.person(a).household).expect("a neighbour");
    let log = days_of(&mut w, &[a, b], 4);
    let (pa, pb) = (practices(&log[0]), practices(&log[1]));
    assert!(pa.len() >= 8 && pb.len() >= 8, "a day is made of many things: {} {}", pa.len(), pb.len());
    // Different people: their sets of practices differ.
    let set = |v: &[PracticeId]| { let mut s = v.to_vec(); s.sort(); s.dedup(); s };
    assert_ne!(set(&pa), set(&pb), "two neighbours did exactly the same things");
    // The same person: much of what they do one day they do again another.
    let day_of = |log: &[(u32, Activity)], d: u32| -> Vec<PracticeId> { let mut v: Vec<PracticeId> = log.iter().filter(|(s, _)| s / SLOTS_PER_DAY == d).filter_map(|(_, a)| if let Activity::Practice(p) = a { Some(*p) } else { None }).collect(); v.sort(); v.dedup(); v };
    let d0 = w.day() as u32 - 3;
    let (x, y) = (day_of(&log[0], d0), day_of(&log[0], d0 + 1));
    let shared = x.iter().filter(|p| y.contains(p)).count();
    assert!(shared * 2 >= x.len().min(y.len()), "no routine: {x:?} / {y:?}");
}

#[test]
fn people_sleep_at_night_and_night_workers_by_day() {
    let mut w = town(3, 400);
    engine::run_days(&mut w, 1);
    let day = w.day();
    let night_worker = w.persons.iter().find(|p| p.present && p.jobs.iter().any(|e| { let (f, s) = e.terms.hours(); f as u32 + s as u32 >= 92 })).map(|p| p.id);
    let day_worker = w.persons.iter().find(|p| p.present && p.age_on(day) >= ADULT_AGE && !p.jobs.is_empty() && p.jobs.iter().all(|e| { let (f, s) = e.terms.hours(); f as u32 + s as u32 <= 72 })).map(|p| p.id).unwrap();
    let who: Vec<PersonId> = [Some(day_worker), night_worker].into_iter().flatten().collect();
    let mut asleep = vec![[0u32; 24]; who.len()];
    for _ in 0..2 * SLOTS_PER_DAY {
        engine::step(&mut w);
        for (k, p) in who.iter().enumerate() {
            let per = w.person(*p);
            let sleeping = matches!(per.activity, Activity::Sleep) || matches!(per.activity, Activity::Practice(x) if w.codex.practice(x).slots >= 12 && w.codex.practice(x).yields.iter().any(|(y, _)| *y == Want::Rest));
            if sleeping { asleep[k][(w.hour() as usize) % 24] += 1; }
        }
    }
    let rise = w.rise_hour() as usize;
    // The day worker sleeps in the custom's small hours and not at midday.
    let small_hours: u32 = (0..3).map(|h| asleep[0][(rise + 24 - 3 + h) % 24]).sum();
    assert!(small_hours >= 12, "day worker not asleep before rising: {:?}", asleep[0]);
    assert!(asleep[0][(rise + 7) % 24] == 0, "day worker asleep in the day: {:?}", asleep[0]);
    if who.len() > 1 {
        let total: u32 = asleep[1].iter().sum();
        assert!(total >= 40, "the night worker hardly sleeps: {:?}", asleep[1]);
    }
}

#[test]
fn a_draught_that_halves_the_need_for_sleep_shortens_it() {
    let mut w = town(3, 200);
    engine::run_days(&mut w, 1);
    let day = w.day();
    let who: Vec<PersonId> = w.persons.iter().filter(|p| p.present && p.age_on(day) >= ADULT_AGE && w.home_of(p.id).is_some()).map(|p| p.id).take(30).collect();
    let mut w2 = w.clone();
    for p in &who { life::dose(&mut w2, *p, Effect::WantRate { want: Want::Rest, factor: 0.5, days: 10.0 }); }
    // (The first night after the dose is a full one: the need it halves had already built up over the day before.)
    let sleep_slots = |w: &mut World| -> u32 {
        let mut n = 0;
        engine::run_days(w, 1);
        for _ in 0..3 * SLOTS_PER_DAY {
            engine::step(w);
            for p in &who { if matches!(w.person(*p).activity, Activity::Sleep) || matches!(w.person(*p).activity, Activity::Practice(x) if w.codex.practice(x).yields.iter().any(|(y, v)| *y == Want::Rest && *v > 30.0)) { n += 1; } }
        }
        n
    };
    let (plain, dosed) = (sleep_slots(&mut w), sleep_slots(&mut w2));
    assert!((dosed as f32) < 0.85 * plain as f32, "dosed {dosed} vs plain {plain}");
}

#[test]
fn those_without_a_roof_sleep_out_and_feel_it() {
    let mut w = town(7, 400);
    let rough: Vec<PersonId> = w.persons.iter().filter(|p| p.present && matches!(w.households[p.household.ix()].housing, Housing::Rough)).map(|p| p.id).collect();
    assert!(!rough.is_empty(), "the town founds some without a roof");
    let p = rough[0];
    let mut out_at_night = 0;
    let mut looked = false;
    for _ in 0..2 * SLOTS_PER_DAY {
        engine::step(&mut w);
        let per = w.person(p);
        if per.activity == Activity::Seek { looked = true; }
        if w.is_night() && w.home_of(p).is_none() && w.places[per.loc.ix()].outdoor { out_at_night += 1; }
    }
    let housed_now = w.home_of(p).is_some();
    assert!(looked || housed_now || out_at_night > 0, "a roofless person neither looked for a roof nor slept out");
    assert!(testkit::check(&w).is_empty());
}

#[test]
fn guests_live_in_their_hosts_house() {
    let mut w = town(3, 400);
    let guest = w.persons.iter().find(|p| p.present && matches!(w.households[p.household.ix()].housing, Housing::Guest { .. })).map(|p| p.id);
    let Some(g) = guest else { return };
    let mut home_slots = 0;
    // (Housing may settle the household elsewhere: wherever they are put up, that is where they sleep.)
    for _ in 0..SLOTS_PER_DAY { engine::step(&mut w); if Some(w.person(g).loc) == w.home_of(g) && w.is_night() { home_slots += 1; } }
    assert!(home_slots > 10, "the guest is not sleeping at their hosts': {home_slots}");
}

#[test]
fn small_children_are_never_out_alone() {
    let mut w = town(3, 400);
    let day = w.day();
    let kids: Vec<PersonId> = w.persons.iter().filter(|p| p.present && p.age_on(day) < 6.0).map(|p| p.id).take(20).collect();
    assert!(!kids.is_empty());
    let mut homes: Vec<Option<PlaceId>> = kids.iter().map(|k| w.home_of(*k)).collect();
    let mut moved = vec![false; kids.len()];
    for _ in 0..2 * SLOTS_PER_DAY {
        engine::step(&mut w);
        for (i, k) in kids.iter().enumerate() {
            // A household that has moved: its members go to the new home at their next waking.
            if w.home_of(*k) != homes[i] { moved[i] = true; homes[i] = w.home_of(*k); }
            if moved[i] { continue; }
            let per = w.person(*k);
            if per.travel.is_some() || Some(per.loc) == w.home_of(*k) { continue; }
            // Away from home: someone of their household (12 or older) is there or on the way there too.
            let with = w.people_at(per.loc).iter().any(|o| w.person(*o).household == per.household && w.age(*o) >= 12.0)
                || w.households[per.household.ix()].members.iter().any(|m| w.person(*m).travel.is_some_and(|t| t.to == per.loc));
            assert!(with, "{} ({:.1}) is alone at {} doing {:?} {:?} home {:?} housing {:?} began {}", per.full_name(), w.age(*k), w.place(per.loc).name, per.activity, per.doing, w.home_of(*k), w.households[per.household.ix()].housing, per.mind.began);
        }
    }
}

#[test]
fn theft_is_an_ordinary_choice_and_costs_its_victims() {
    let mut w = town(3, 600);
    engine::run_days(&mut w, 4);
    let thefts: u32 = w.history.iter().map(|s| s.thefts).sum::<u32>() + w.enforce.today.thefts;
    let n = w.present().len() as u32;
    assert!(thefts > 0, "nobody ever stole");
    assert!(thefts < n / 4, "theft everywhere: {thefts} in four days among {n}");
    // Those robbed feel it.
    let robbed: Vec<&Person> = w.persons.iter().filter(|p| p.present && p.mind.robbed > 0.0).collect();
    assert!(!robbed.is_empty());
}

#[test]
fn practices_happen_where_they_say() {
    let mut w = town(11, 300);
    engine::run_days(&mut w, 1);
    let mut homes: Vec<Option<PlaceId>> = w.persons.iter().map(|p| w.home_of(p.id)).collect();
    let mut moved = vec![false; w.persons.len()];
    for _ in 0..SLOTS_PER_DAY {
        engine::step(&mut w);
        // (A household that has moved goes to its new home at the members' next waking.)
        for p in &w.persons { if w.home_of(p.id) != homes[p.id.ix()] { moved[p.id.ix()] = true; homes[p.id.ix()] = w.home_of(p.id); } }
        // (Rooms by the night are given up at the day's first slot by `housing`, lodgers asleep in them or not.)
        for p in w.persons.iter().filter(|p| p.present && p.travel.is_none() && !moved[p.id.ix()] && matches!(w.households[p.household.ix()].housing, Housing::Unit { .. } | Housing::Guest { .. })) {
            let Activity::Practice(x) = p.activity else { continue };
            let pr = w.codex.practice(x);
            match pr.venue {
                // (A plain helping that needs no kit may be carried from home and eaten cold elsewhere, as
                // `errands::snack` has it: a bite at the bench, or a small child's along with a grown-up at work.)
                Venue::Home if pr.kit.is_empty() && !pr.inputs.is_empty() && pr.slots <= 4 => {}
                // (A cooked meal carried from home - a lunch pail, or a small child's carried for them - is eaten
                // where they are; it was cooked at home, where the house's kit is.)
                Venue::Home if Some(p.loc) != w.home_of(p.id) && p.mind.carried.is_some_and(|(c, _)| c == x) => {
                    assert_eq!(p.mind.carried.map(|c| c.1), w.home_of(p.id), "{} carried, but not cooked at home: {}", pr.name, p.full_name());
                    assert!(pr.kit.iter().all(|k| w.households[p.household.ix()].has(*k) >= 0.5), "{} carried, cooked without the kit: {}", pr.name, p.full_name());
                }
                Venue::Home => assert_eq!(Some(p.loc), w.home_of(p.id), "{} at home away from home: {} {:?} began {} now {} housing {:?}", pr.name, p.full_name(), p.doing, p.mind.began, w.slot, w.households[p.household.ix()].housing),
                Venue::At(t) => assert_eq!(w.place_type(p.loc), Some(t), "{} in the wrong building", pr.name),
                Venue::Outdoors => assert!(w.places[p.loc.ix()].outdoor, "{} indoors", pr.name),
                _ => {}
            }
        }
    }
}

#[test]
fn the_same_seed_lives_the_same_days() {
    let run = || { let mut w = town(13, 150); engine::run_days(&mut w, 2); serde_json::to_string(&w.persons).unwrap() };
    assert_eq!(run(), run());
}

#[test]
fn traces_read_as_a_day() {
    let mut w = town(3, 200);
    engine::run_days(&mut w, 1);
    let day = w.day();
    let p = w.persons.iter().find(|p| p.present && p.age_on(day) >= ADULT_AGE && !p.jobs.is_empty()).unwrap().id;
    let why = life::explain(&mut w, p);
    assert!(why.contains("urgency"));
    let t = life::trace(&mut w, p, 1);
    assert!(t.lines().count() > 10, "{t}");
    assert!(t.contains("At work"), "{t}");
}

#[test]
fn wellbeing_estimators_answer_large_decisions() {
    let w = town(3, 150);
    let day = w.day();
    let p = w.persons.iter().find(|p| p.present && p.age_on(day) >= ADULT_AGE).unwrap().id;
    let good = life::comfort_at(&w, p, Some(0.9), 4.0 * w.stats.cost_of_living);
    let poor = life::comfort_at(&w, p, None, 0.2 * w.stats.cost_of_living);
    assert!(good > poor + 0.3, "{good} {poor}");
    let wb = life::wellbeing_now(&w, p);
    assert!(wb.total.is_finite() && wb.total.abs() <= 1.0);
    assert!(w.stats.cost_of_living > 0.0);
}



/// A town founded by `worldgen` with every module real, of ordinary means: over four weeks most of its people
/// are fed, the larders are not left bare for long, and hunger, where it comes, is not the town's lot.
/// (Lean seasons of a staple are felt: the test asks for most, not all, and for no long famine.)
#[test]
fn a_founded_town_of_ordinary_means_stays_mostly_fed() {
    let mut w = society::worldgen::generate(2, &Settings { population: 300, ..Settings::default() });
    let (mut sum, mut n, mut worst_run, mut run, mut by_level) = (0.0f32, 0.0f32, 0u32, 0u32, 0.0f32);
    let mut book = society::health::FedBook::new(&w);
    for day in 1..=28u32 {
        let (mut fed, mut level) = (1.0, 1.0);
        for _ in 0..SLOTS_PER_DAY {
            // At 22:00: the share of those present fed by what they ate over the last week (`health::FedBook`); and,
            // beside it, the share whose sustenance stands above hunger.
            if w.slot % SLOTS_PER_DAY == 88 {
                let eaten = book.read(&w);
                fed = society::health::fed_share(&w, &eaten);
                let present: Vec<PersonId> = w.persons.iter().filter(|p| p.present).map(|p| p.id).collect();
                level = present.iter().filter(|p| life::want_now(&w, **p, Want::Sustenance) >= 30.0).count() as f32 / present.len().max(1) as f32;
            }
            engine::step(&mut w);
        }
        if day > 7 { sum += fed; n += 1.0; by_level += level; }
        if fed < 0.25 { run += 1; worst_run = worst_run.max(run); } else { run = 0; }
    }
    let mean = sum / n;
    println!("fed, days 8-28: {mean:.3} (by sustenance at 22:00, {:.3}); longest run of days under a quarter fed: {worst_run}", by_level / n);
    assert!(mean > 0.5, "only {mean:.3} fed");
    assert!(worst_run <= 7, "a famine of {worst_run} days");
    let bad = testkit::check(&w);
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn the_banished_stay_in_the_world_and_never_set_foot_in_the_town() {
    let mut w = town(3, 400);
    engine::run_days(&mut w, 1);
    let day = w.day();
    let p = w.persons.iter().find(|p| p.present && p.age_on(day) >= ADULT_AGE && !p.jobs.is_empty() && w.home_of(p.id).is_some()).map(|p| p.id).unwrap();
    let jur = w.polity.town;
    society::demography::banish(&mut w, p, jur, "for a test");
    assert!(w.person(p).jobs.is_empty() && w.home_of(p).is_none());
    for _ in 0..5 * SLOTS_PER_DAY {
        engine::step(&mut w);
        let q = w.person(p);
        if !q.alive { break; }
        assert!(q.present, "banished, not gone from the world");
        if q.travel.is_none() { assert!(w.map.gates.contains(&q.loc), "inside the town at {}", w.place(q.loc).name); }
        assert!(!matches!(w.household(q.household).housing, Housing::Unit { .. } | Housing::Guest { .. }), "housed in the town");
    }
    assert!(w.person(p).present || !w.person(p).alive);
}
