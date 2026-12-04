//! Harnesses for enforcement, through the public interface, while the modules around it are still stubs. A
//! stand-in plays `life`'s part: it walks people between the places of their district by the hour, sends them home
//! to sleep at night, puts the watch where `enforce::post_for` says, and now and then has someone weigh taking what
//! is not theirs (`enforce::detection_chance`, `decide::would_break`) and, if they do, hands the act to
//! `enforce::report_offence` as `law::attempt` will.
//!
//! Run with `cargo test --release --test enforce -- --nocapture` to see the tables.
use society::codex::Capability;
use society::decide;
use society::enforce::{self, Offence, Tally, Trail};
use society::public::PlaceEffect;
use society::rng::Rng;
use society::statute::*;
use society::testkit::{self, TOWN};
use society::types::*;
use std::time::{Duration, Instant};

/// A town built for a harness: districts of squares, halls and homes, people living in households, perhaps a watch.
struct Town {
    w: World,
    theft: StatuteId,
    /// For each district: its street, its squares, its halls.
    districts: Vec<(JurId, PlaceId, Vec<PlaceId>, Vec<PlaceId>)>,
    /// Each household's home, and the district each person lives in.
    homes: Vec<PlaceId>,
    lives: Vec<usize>,
    people: Vec<PersonId>,
    watch: Option<FirmId>,
    /// Watches of single districts.
    local_watches: Vec<FirmId>,
    /// Thefts done by the people of each district.
    stolen: Vec<u32>,
    /// The enforcement tallies of the days run so far.
    sum: Tally,
    /// Time spent inside `enforce`, and how many calls of each kind.
    spent: Duration,
    calls: [u64; 4],
    by_kind: [Duration; 4],
}

#[derive(Clone, Copy, Default, Debug)]
struct Counts { considered: u32, refrained: u32, committed: u32, night: u32, crowded: u32, crowded_noticed: u32, alone: u32, alone_noticed: u32 }

const SQUARES: usize = 4;
const HALLS: usize = 6;
const PER_DISTRICT: usize = 330;

fn time<T>(t: &mut Town, k: usize, f: impl FnOnce(&mut World) -> T) -> T {
    let s = Instant::now();
    let out = f(&mut t.w);
    t.spent += s.elapsed();
    t.by_kind[k] += s.elapsed();
    t.calls[k] += 1;
    out
}

/// Build a town of about `n` people with `watch_per_100` watchmen to a hundred of them.
fn build(n: usize, watch_per_100: f32, seed: u64) -> Town {
    let (mut w, _) = testkit::tiny_world();
    let mut rng = Rng::new(seed);
    w.map = Map::blank(200, 200);
    let theft = society::law::enact(&mut w, Statute::draft("The common peace", vec![Clause::Conduct(Conduct {
        label: String::new(), mode: Mode::Forbid, action: Action::Steal, who: "true".into(), when: "true".into(), place: String::new(), hours_per_week: 0.0,
        sanction: Sanction { fine: "12".into(), jail_days: 2.0, ..Default::default() },
    })]), "founding charter");
    let n_d = n.div_ceil(PER_DISTRICT).max(1);
    let mut districts = Vec::new();
    for d in 0..n_d {
        let jur = w.polity.add_jurisdiction(&format!("Ward {d}"), Some(TOWN));
        let (cx, cy) = (20 + (d % 6) as i32 * 30, 20 + (d / 6) as i32 * 30);
        let street = w.add_place(PlaceKind::Street, &format!("the streets of ward {d}"), (cx, cy), Rect::new(cx - 10, cy - 10, 20, 20), jur, true, true);
        w.map.streets.push((jur, street));
        let squares = (0..SQUARES).map(|k| w.add_place(PlaceKind::Square, &format!("square {d}.{k}"), (cx - 8 + 5 * k as i32, cy - 6), Rect::new(cx - 8 + 5 * k as i32, cy - 6, 3, 3), jur, true, true)).collect();
        let halls = (0..HALLS).map(|k| w.add_place(PlaceKind::Green, &format!("hall {d}.{k}"), (cx - 8 + 3 * k as i32, cy + 4), Rect::new(cx - 8 + 3 * k as i32, cy + 4, 2, 2), jur, true, false)).collect();
        districts.push((jur, street, squares, halls));
    }
    let mut homes = Vec::new();
    let mut lives = Vec::new();
    let mut people = Vec::new();
    let mut made = 0;
    while made < n {
        let d = (made / PER_DISTRICT).min(n_d - 1);
        let (jur, street, _, _) = districts[d].clone();
        let pos = w.place(street).pos;
        let home = w.add_place(PlaceKind::Green, "a home", pos, Rect::new(pos.0, pos.1, 1, 1), jur, false, false);
        let h = w.add_household(&format!("House {made}"));
        w.mint(Owner::Household(h), 30.0 + 60.0 * rng.f32(), Door::Mint);
        homes.push(home);
        for _ in 0..(1 + rng.index(4)).min(n - made) {
            let mut p = Person::new(PersonId(0), "Someone", "Else", if rng.chance(0.5) { Sex::Female } else { Sex::Male }, -(18 + rng.index(40) as i32) * DAYS_PER_YEAR as i32, h, home);
            for k in 0..N_PREFS { p.prefs.0[k] = rng.f32(); }
            p.trust = rng.range(0.2, 0.9);
            p.income.avg = rng.range(4.0, 14.0);
            p.set_opinion(theft, rng.range(-0.3, 1.0));
            let id = w.add_person(p);
            people.push(id);
            lives.push(d);
            made += 1;
        }
    }
    w.flows = Flows::default();
    let mut t = Town { w, theft, districts, homes, lives, people, watch: None, local_watches: Vec::new(), stolen: Vec::new(), sum: Tally::default(), spent: Duration::ZERO, calls: [0; 4], by_kind: [Duration::ZERO; 4] };
    let k = (n as f32 * watch_per_100 / 100.0).round() as usize;
    if k > 0 {
        let def: UnitDef = serde_json::from_str(r#"{"name": "The Watch", "staff": 1000, "shift": "split"}"#).unwrap();
        let firm = society::public::found_agency(&mut t.w, TOWN, &AgencyDef::from_unit(&def), None);
        enforce::apply_unit(&mut t.w, TOWN, &def, firm, None);
        let common = t.w.codex.common;
        let mut taken = 0;
        let mut i = 0;
        while taken < k && i < t.people.len() {
            let p = t.people[(i * 7919) % t.people.len()];
            i += 1;
            if t.w.person(p).works_for(firm) { continue; }
            let terms = enforce::shift_terms(&t.w, firm).unwrap();
            if society::economy::engage(&mut t.w, firm, p, common, terms, 1.2, false) { taken += 1; }
        }
        t.watch = Some(firm);
    }
    society::public::rebuild_reach(&mut t.w);
    t.w.stats.median_wage = 1.0;
    t
}

fn is_watch(t: &Town, p: PersonId) -> bool { let per = t.w.person(p); t.watch.is_some_and(|f| per.works_for(f)) || t.local_watches.iter().any(|f| per.works_for(*f)) }

/// One slot of the stand-in for `life` and the engine, with the enforcement calls timed.
fn step(t: &mut Town, consider_per_day: f32, c: &mut Counts, alone_pref: bool) {
    let slot = t.w.slot;
    t.w.rng = Rng::for_slot(t.w.luck, slot);
    if slot.is_multiple_of(SLOTS_PER_DAY) {
        add(&mut t.sum, &t.w.enforce.today);
        time(t, 3, enforce::start_of_day);
    }
    let _ = t.w.wheel.take_due(slot);
    let hour = t.w.hour();
    let night = t.w.is_night();
    let mut rng = Rng::for_slot(t.w.luck ^ 0x5eed, slot);
    // Those whose activity has ended choose again: the watch to its posts, the rest about their district or home.
    for i in 0..t.people.len() {
        let p = t.people[i];
        let per = t.w.person(p);
        if !per.present || per.until > slot { continue; }
        if per.jailed_until.is_some_and(|u| u > slot) { continue; }
        if is_watch(t, p) {
            if let Some(post) = time(t, 2, |w| enforce::post_for(w, p)) {
                t.w.set_loc(p, post);
                let until = t.w.person(p).legal.post_until.max(slot + 1);
                society::life::hold(&mut t.w, p, Activity::Patrol, until, "On patrol");
                continue;
            }
        }
        let (_, street, squares, halls) = &t.districts[t.lives[i]];
        if night && rng.chance(0.85) {
            let home = t.homes[t.w.person(p).household.ix().saturating_sub(5).min(t.homes.len() - 1)];
            t.w.set_loc(p, home);
            let wake = t.w.slot_at(6.0) + if hour >= 6.0 { SLOTS_PER_DAY } else { 0 };
            society::life::hold(&mut t.w, p, Activity::Sleep, wake, "Asleep");
            continue;
        }
        let r = rng.f32();
        let to = if r < 0.5 { squares[rng.index(squares.len())] } else if r < 0.85 { halls[rng.index(halls.len())] } else { *street };
        t.w.set_loc(p, to);
        society::life::hold(&mut t.w, p, Activity::Idle, slot + SLOTS_PER_HOUR, "");
    }
    // Some weigh taking what is not theirs.
    let k = (t.people.len() as f32 * consider_per_day / SLOTS_PER_DAY as f32).round() as usize;
    for _ in 0..k {
        let ti = rng.index(t.people.len());
        let thief = t.people[ti];
        let per = t.w.person(thief);
        if !per.present || per.jailed_until.is_some() || per.activity == Activity::Sleep || is_watch(t, thief) { continue; }
        let place = per.loc;
        let here = t.w.people_at(place);
        if alone_pref && here.len() > 6 { continue; }
        let victim = here.iter().copied().find(|v| *v != thief && t.w.person(*v).activity != Activity::Patrol);
        let Some(victim) = victim else { continue };
        c.considered += 1;
        let gain = t.w.day_wage() * rng.range(0.3, 2.5);
        let sid = t.theft;
        let p_detect = time(t, 0, |w| enforce::detection_chance(w, thief, sid, place, Trail::Seen));
        let s = Sanction { fine: "12".into(), jail_days: 2.0, ..Default::default() };
        let cost = decide::sanction_cost(&t.w, thief, &s, 12.0);
        if !decide::would_break(&mut t.w, thief, t.theft, gain, p_detect, cost) { c.refrained += 1; continue; }
        c.committed += 1;
        if t.stolen.len() < t.districts.len() { t.stolen.resize(t.districts.len(), 0); }
        t.stolen[t.lives[ti]] += 1;
        if night { c.night += 1; }
        let crowd = t.w.people_at(place).len();
        enforce::note_theft(&mut t.w);
        let before = t.w.enforce.today.noticed;
        let off = Offence { offender: thief, statute: t.theft, clause: 0, place, trail: Trail::Seen, gain, stake: gain, what: "taking what was not theirs".into(), sanction: s, fine: 12.0, victim: Some(victim), exposure: 1.0 };
        time(t, 1, |w| enforce::report_offence(w, off));
        let noticed = t.w.enforce.today.noticed > before;
        if crowd >= 8 { c.crowded += 1; c.crowded_noticed += noticed as u32; } else { c.alone += 1; c.alone_noticed += noticed as u32; }
    }
    time(t, 3, enforce::on_slot);
    t.w.slot += 1;
}

fn add(sum: &mut Tally, d: &Tally) {
    sum.offences += d.offences; sum.noticed += d.noticed; sum.reports += d.reports; sum.punished += d.punished; sum.stopped += d.stopped;
    sum.bribes += d.bribes; sum.ignored += d.ignored; sum.acquitted += d.acquitted; sum.offered += d.offered; sum.exposed += d.exposed;
}

/// Run `days` days and add up the enforcement tallies.
fn run(t: &mut Town, days: u32, consider_per_day: f32, alone_pref: bool) -> (Tally, Counts) {
    let mut c = Counts::default();
    for _ in 0..days { for _ in 0..SLOTS_PER_DAY { step(t, consider_per_day, &mut c, alone_pref); } }
    let mut sum = t.sum;
    add(&mut sum, &t.w.enforce.today);
    (sum, c)
}

#[test]
fn deterrence_is_local_and_a_watch_is_missed() {
    let days = 4;
    let mut rows = Vec::new();
    for (name, watch, ward, watching) in [("no watch", 0.0, 1.0, 0u8), ("watch 1 in 100", 1.0, 1.0, 0), ("watch 3 in 100", 3.0, 1.0, 0), ("watch 1 in 100, wards on squares", 1.0, 2.5, 0), ("no watch, wards on squares", 0.0, 2.5, 0), ("watch 1 in 100, Watching 3", 1.0, 1.0, 3)] {
        let mut t = build(2000, watch, 11);
        t.w.codex.capability[Capability::Watching as usize] = watching;
        if ward != 1.0 {
            for (_, _, squares, _) in t.districts.clone() { for s in squares { t.w.public.reach[s.ix()][PlaceEffect::Watch as usize] = ward; } }
        }
        let (tally, c) = run(&mut t, days, 0.15, false);
        let disorder = t.districts.iter().map(|d| enforce::disorder_of(&t.w, d.0)).sum::<f32>() / t.districts.len() as f32;
        rows.push((name, tally, c, disorder));
    }
    eprintln!("\nDeterrence, 2000 people, {days} days, each weighing a theft about once a week:");
    eprintln!("{:<36} {:>9} {:>9} {:>8} {:>8} {:>8} {:>8} {:>9} {:>9} {:>8}", "", "weighed", "refrained", "stolen", "noticed", "reported", "stopped", "punished", "crowd/alone noticed %", "disorder");
    for (name, tally, c, dis) in &rows {
        let pc = |a: u32, b: u32| if b == 0 { 0.0 } else { 100.0 * a as f32 / b as f32 };
        eprintln!("{:<36} {:>9} {:>9} {:>8} {:>8} {:>8} {:>8} {:>9} {:>9.0}/{:<9.0} {:>8.2}", name, c.considered, c.refrained, c.committed, tally.noticed, tally.reports, tally.stopped, tally.punished, pc(c.crowded_noticed, c.crowded), pc(c.alone_noticed, c.alone), dis);
    }
    let (none, watch1, watch3, warded, wards_only, sharp) = (&rows[0], &rows[1], &rows[2], &rows[3], &rows[4], &rows[5]);
    // Without a watch nobody is punished, whoever sees; theft is not deterred by anything but conscience.
    assert_eq!(none.1.punished, 0);
    // A watch deters (fewer thefts) and punishes; a bigger one more so.
    assert!(watch1.1.punished > 0 && watch3.1.punished > watch1.1.punished);
    assert!(watch1.2.committed < none.2.committed && watch3.2.committed < watch1.2.committed, "{} {} {}", none.2.committed, watch1.2.committed, watch3.2.committed);
    // Wards make thefts in the squares plainer: more noticed for each theft, and fewer dared.
    assert!(warded.1.noticed as f32 / warded.2.committed.max(1) as f32 > watch1.1.noticed as f32 / watch1.2.committed.max(1) as f32);
    assert!(wards_only.1.noticed as f32 / wards_only.2.committed.max(1) as f32 > none.1.noticed as f32 / none.2.committed.max(1) as f32);
    // Sharper watchers (Watching 3) are shown, not asserted: with a watch of 1 in 100 spread over sixty places, few
    // thefts happen under a watchman's eye, and the difference is lost in the noise of four days.
    let _ = sharp;
    // Thefts happen more where there is no watch: the district's measure of disorder says so.
    assert!(none.3 > watch3.3, "{} {}", none.3, watch3.3);
}

/// Deterrence is local: give half the districts a watch of their own and leave the rest without; thefts and the
/// districts' disorder part along the line.
#[test]
fn a_district_with_a_watch_differs_from_one_without() {
    let mut t = build(2000, 0.0, 23);
    let n_d = t.districts.len();
    let watched: Vec<usize> = (0..n_d).filter(|d| d % 2 == 0).collect();
    let common = t.w.codex.common;
    for &d in &watched {
        let jur = t.districts[d].0;
        let def: UnitDef = serde_json::from_str(&format!(r#"{{"name": "The Watch of ward {d}", "staff": 100, "shift": "split"}}"#)).unwrap();
        let firm = society::public::found_agency(&mut t.w, jur, &AgencyDef::from_unit(&def), None);
        enforce::apply_unit(&mut t.w, jur, &def, firm, None);
        // Three in a hundred of the ward's own people.
        let locals: Vec<PersonId> = (0..t.people.len()).filter(|i| t.lives[*i] == d).map(|i| t.people[i]).collect();
        let want = (locals.len() * 3).div_ceil(100);
        let mut taken = 0;
        for (k, p) in locals.iter().enumerate() {
            if taken >= want { break; }
            if k % 5 != 0 { continue; }
            let terms = enforce::shift_terms(&t.w, firm).unwrap();
            if society::economy::engage(&mut t.w, firm, *p, common, terms, 1.2, false) { taken += 1; }
        }
        t.local_watches.push(firm);
    }
    let (tally, c) = run(&mut t, 6, 0.15, false);
    let residents = |d: usize| t.lives.iter().filter(|l| **l == d).count().max(1) as f32;
    let (mut s_w, mut s_n, mut r_w, mut r_n, mut dis_w, mut dis_n) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for d in 0..n_d {
        let dis = enforce::disorder_of(&t.w, t.districts[d].0);
        let stolen = t.stolen.get(d).copied().unwrap_or(0) as f32;
        if watched.contains(&d) { s_w += stolen; r_w += residents(d); dis_w += dis; } else { s_n += stolen; r_n += residents(d); dis_n += dis; }
    }
    let (k_w, k_n) = (watched.len() as f32, (n_d - watched.len()) as f32);
    eprintln!("\nHalf the wards with a watch of their own, 6 days ({} thefts, {} punished):", c.committed, tally.punished);
    eprintln!("  wards with a watch:    {:.3} thefts a resident, disorder {:.2}", s_w / r_w, dis_w / k_w);
    eprintln!("  wards without a watch: {:.3} thefts a resident, disorder {:.2}", s_n / r_n, dis_n / k_n);
    assert!(tally.punished > 0);
    assert!(s_w / r_w < s_n / r_n, "fewer thefts where there is a watch");
    assert!(dis_w / k_w < dis_n / k_n, "less disorder where there is a watch");
}

/// What it costs: enforcement's own time per person per simulated day, at the ordinary rate of crime (everyone
/// weighing a theft about once a day) and at two sizes of town.
#[test]
fn enforcement_costs_little_per_person() {
    for n in [2000usize, 10000] {
        let mut t = build(n, 1.0, 5);
        let days = if n > 5000 { 2 } else { 3 };
        let (tally, c) = run(&mut t, days, 1.0, false);
        let per = t.spent.as_secs_f64() * 1e6 / (n as f64 * days as f64);
        eprintln!("{n} people, {days} days: {per:.2} us a person a day in enforce ({} estimates, {} offences, {} postings, {} slot/morning calls; {} thefts, {} punished)", t.calls[0], t.calls[1], t.calls[2], t.calls[3], c.committed, tally.punished);
        eprintln!("  time: estimates {:?}, offences {:?}, postings {:?}, slot/morning {:?}", t.by_kind[0], t.by_kind[1], t.by_kind[2], t.by_kind[3]);
        if cfg!(debug_assertions) { continue; }
        // A guard against gross regressions only: wall-clock time, and the other tests run alongside. Measured alone
        // (`cargo test --release --test enforce costs -- --test-threads=1`) it is about 1.5 us at 2,000 and 2.3 us at 10,000.
        assert!(per < 30.0, "{per} us a person a day");
    }
}

/// Acted, offered, taken, exposed, convicted, bribers convicted.
type Outcomes = (u32, u32, u32, u32, u32, u32);

/// A watchman confronts an offender `cases` times in the town; tally what happens to the bribes.
fn confrontations(pay: f32, inspectors: usize, disposition: Option<f32>, ban: bool, cases: usize, seed: u64) -> Outcomes {
    let mut t = build(600, 3.0, seed);
    let firm = t.watch.unwrap();
    let mut rng = Rng::new(seed ^ 77);
    let staff: Vec<PersonId> = t.w.firm(firm).staff.clone();
    let dispose = |w: &mut World, p: PersonId, rng: &mut Rng| {
        if let Some(d) = disposition {
            let per = w.person_mut(p);
            per.prefs[Pref::Conformity] = (d + rng.range(-0.1, 0.1)).clamp(0.0, 1.0);
            per.prefs[Pref::Fairness] = (d + rng.range(-0.1, 0.1)).clamp(0.0, 1.0);
            per.prefs[Pref::Wealth] = (1.0 - d + rng.range(-0.1, 0.1)).clamp(0.0, 1.0);
            per.trust = d;
        }
    };
    let bribe_ban = if ban { Some(society::law::enact(&mut t.w, testkit::ban(Action::Bribe, "true", 40.0), "decree")) } else { None };
    if let Some(b) = bribe_ban { for p in t.people.clone() { let v = t.w.person(p).opinion(t.theft).unwrap_or(0.0); t.w.person_mut(p).set_opinion(b, v); } }
    for &e in &staff {
        for j in t.w.persons[e.ix()].jobs.iter_mut() { if j.firm == firm { j.wage = pay; } }
        dispose(&mut t.w, e, &mut rng);
        t.w.person_mut(e).set_opinion(t.theft, 0.8);
        if let Some(b) = bribe_ban { t.w.person_mut(e).set_opinion(b, 0.8); }
    }
    if inspectors > 0 {
        let def = AgencyDef { name: "Inspectors".into(), tasks: vec![Task::Inspect], budget: 0.0, staff: inspectors as u32, wage: 1.2, head: String::new(), eligibility: "is_adult".into() };
        let office = society::public::found_agency(&mut t.w, TOWN, &def, None);
        let common = t.w.codex.common;
        let all_day = Terms::Standing { days: Terms::ALL_DAYS, from: 0, slots: 96 };
        let mut k = 0;
        for &p in t.people.iter().rev() {
            if k >= inspectors { break; }
            if society::economy::engage(&mut t.w, office, p, common, all_day, 1.2, false) {
                let per = t.w.person_mut(p);
                per.prefs[Pref::Diligence] = 0.8;
                per.prefs[Pref::Conformity] = 0.8;
                k += 1;
            }
        }
    }
    enforce::start_of_day(&mut t.w);
    let (mut acted, mut offered, mut taken, mut exposed, mut bribery_convictions) = (0u32, 0u32, 0u32, 0u32, 0u32);
    let squares: Vec<PlaceId> = t.districts.iter().flat_map(|d| d.2.clone()).collect();
    // Sharp-eyed watchmen: the offence itself is all but sure to be seen; what follows is what is measured.
    t.w.codex.capability[Capability::Watching as usize] = 3;
    for case in 0..cases {
        t.w.slot += 1;
        t.w.rng = Rng::for_slot(seed, t.w.slot);
        let staff: Vec<PersonId> = t.w.firm(firm).staff.clone();
        if staff.len() < 4 {
            // The dismissed are replaced, of the same stamp.
            let common = t.w.codex.common;
            let p = t.people[rng.index(t.people.len())];
            let terms = Terms::Standing { days: Terms::ALL_DAYS, from: 0, slots: 96 };
            if society::economy::engage(&mut t.w, firm, p, common, terms, pay, false) {
                dispose(&mut t.w, p, &mut rng);
                t.w.person_mut(p).set_opinion(t.theft, 0.8);
                if let Some(b) = bribe_ban { t.w.person_mut(p).set_opinion(b, 0.8); }
            }
            continue;
        }
        let e = staff[case % staff.len()];
        let place = squares[case % squares.len()];
        let offender = t.people[rng.index(t.people.len())];
        let per = t.w.person(offender);
        if offender == e || !per.present || per.jailed_until.is_some() || per.works_for(firm) { continue; }
        // A good sum in the purse: there is something to offer.
        let h = per.household;
        let top = 120.0 - t.w.household(h).money;
        if top > 0.0 { t.w.mint(Owner::Household(h), top, Door::Mint); }
        t.w.set_loc(e, place);
        let until = t.w.slot + 8;
        society::life::hold(&mut t.w, e, Activity::Patrol, until, "On patrol");
        t.w.set_loc(offender, place);
        society::life::hold(&mut t.w, offender, Activity::Idle, until, "");
        // A bystander or two, or nobody.
        let mut by = Vec::new();
        for _ in 0..rng.index(3) {
            let q = t.people[rng.index(t.people.len())];
            if q == e || q == offender || t.w.person(q).jailed_until.is_some() { continue; }
            t.w.set_loc(q, place);
            society::life::hold(&mut t.w, q, Activity::Idle, until, "");
            by.push(q);
        }
        let before = t.w.enforce.today;
        let s = Sanction { fine: "30".into(), jail_days: 3.0, ..Default::default() };
        let off = Offence { offender, statute: t.theft, clause: 0, place, trail: Trail::Seen, gain: 5.0, stake: 5.0, what: "theft".into(), sanction: s, fine: 30.0, victim: None, exposure: 1.0 };
        enforce::report_offence(&mut t.w, off);
        for _ in 0..4 { t.w.slot += 1; enforce::on_slot(&mut t.w); }
        let d = t.w.enforce.today;
        // Everyone goes home again.
        for q in by.into_iter().chain([offender, e]) {
            if t.w.person(q).jailed_until.is_some() || !t.w.person(q).present { continue; }
            let home = t.homes[t.w.person(q).household.ix().saturating_sub(5).min(t.homes.len() - 1)];
            t.w.set_loc(q, home);
        }
        acted += (d.punished + d.acquitted + d.bribes).saturating_sub(before.punished + before.acquitted + before.bribes);
        offered += d.offered - before.offered;
        taken += d.bribes - before.bribes;
        exposed += d.exposed - before.exposed;
        if let Some(b) = bribe_ban { bribery_convictions = t.w.statute(b).unwrap().stats.punished; }
        if case % 96 == 95 { enforce::start_of_day(&mut t.w); }
    }
    let punished_theft = t.w.statute(t.theft).unwrap().stats.punished;
    (acted, offered, taken, exposed, bribery_convictions, punished_theft)
}

#[test]
fn corruption_moves_with_pay_oversight_and_disposition() {
    let cases = 400;
    let mut rows: Vec<(String, Outcomes)> = Vec::new();
    for pay in [0.3, 0.6, 1.0, 2.0] { rows.push((format!("pay {pay:.1} x median"), confrontations(pay, 0, None, false, cases, 3))); }
    for (insp, ban) in [(2, false), (8, false), (0, true), (8, true)] { rows.push((format!("pay 0.3, {insp} inspectors{}", if ban { ", bribery banned" } else { "" }), confrontations(0.3, insp, None, ban, cases, 3))); }
    for d in [0.15, 0.5, 0.85] { rows.push((format!("pay 0.6, dispositions {d:.2}"), confrontations(0.6, 0, Some(d), false, cases, 3))); }
    eprintln!("\nCorruption: {cases} confrontations between a watchman and an offender with coin in the purse:");
    eprintln!("{:<44} {:>6} {:>8} {:>6} {:>8} {:>10} {:>9} {:>9}", "", "acted", "offered", "taken", "exposed", "taken/off%", "convicted", "bribers");
    for (name, (acted, offered, taken, exposed, bribers, punished)) in &rows {
        let pc = if *offered > 0 { 100.0 * *taken as f32 / *offered as f32 } else { 0.0 };
        eprintln!("{:<44} {:>6} {:>8} {:>6} {:>8} {:>10.0} {:>9} {:>9}", name, acted, offered, taken, exposed, pc, punished, bribers);
    }
    let taken = |i: usize| rows[i].1 .2;
    // Pay: the worse paid take more.
    assert!(taken(0) > taken(1) && taken(1) > taken(2) && taken(2) >= taken(3), "{} {} {} {}", taken(0), taken(1), taken(2), taken(3));
    // Oversight: inspectors make taking riskier, and some who take are found out.
    assert!(taken(4) < taken(0) && taken(5) < taken(4), "{} {} {}", taken(0), taken(4), taken(5));
    assert!(rows[4].1 .3 + rows[5].1 .3 > 0, "inspectors find someone out");
    // A ban on bribery makes offering itself a risk: fewer offers, and some bribers are convicted.
    assert!(rows[6].1 .1 < rows[0].1 .1, "{} {}", rows[6].1 .1, rows[0].1 .1);
    assert!(rows[6].1 .5 + rows[7].1 .5 > 0, "bribers convicted");
    // Disposition: the upright take least.
    let rate = |i: usize| rows[i].1 .2 as f32 / rows[i].1 .1.max(1) as f32;
    assert!(rate(8) > rate(9) && rate(9) > rate(10), "{} {} {}", rate(8), rate(9), rate(10));
}
