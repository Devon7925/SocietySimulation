//! A stand-in town for testing the economy before `worldgen` founds real towns and `life` plans real days.
//!
//! `build` lays out a plain town on a generated codex from its founding plan: a grid of parcels, a firm for every
//! few stations of each recipe the plan calls for (premises of the recipe's building type, on land holding what it
//! draws on, with a spare station or two for whoever may want to set up beside them), households in houses, the
//! founding plan's hands engaged and the rest idle. `day` runs one day of the engine's order with a stand-in for
//! `life`'s planner: people go to work as `life`'s skeleton sends them (and `work_done` is called when they come
//! off); each household buys and uses up the planner's basket of practices (subsistence and comforts) - choosing
//! between practices that answer the same want by what they cost now against what they cost at the founding, and
//! doing without some when they are dear or the purse is thin; the idle look for work and gigs. Nothing here is
//! read by the economy; it only calls the economy's doors as `life` would.
//!
//! This is test scaffolding: `sim/tests/economy.rs` and `run synth` share it.
#![allow(dead_code)]
use society::codex::gen::planner;
use society::codex::{GoodClass, Venue, Want};
use society::types::*;
use std::time::Instant;

/// What the stand-in household knows of its basket.
#[derive(Clone, Debug, Default)]
pub struct Synth {
    /// Sessions of each practice per person per day in the founding plan, its chief want, and what a session
    /// cost at the founding's prices.
    pub sessions: Vec<f32>,
    pub chief: Vec<Option<Want>>,
    pub ref_cost: Vec<f32>,
    /// Practices that are services had at a venue: (practice, the service good, the building type).
    pub venues: Vec<(usize, GoodId, BuildingTypeId)>,
    /// Share of households holding each good as kit.
    pub kit: Vec<f32>,
    /// Per household and venue practice: sessions owed and not yet bought (fractions carried).
    pub owed: Vec<Vec<f32>>,
    /// Gigs taken this morning, to be reported done at night.
    pub gigs: Vec<(PersonId, GigId)>,
    /// Sustenance points eaten and wanted today (and the town's share fed, yesterday).
    pub ate: f64,
    pub wanted: f64,
    pub fed: f32,
    /// Coin paid to a stand-in levy on firms' takings (a share of revenue, set by a test), and the rate.
    pub levy: f32,
    /// Nanoseconds spent in the economy's own functions, and in the whole step, today.
    pub econ_ns: u128,
    /// The same, by part: morning, slots, close, job-seeking, shopping, services (summed over the run).
    pub parts: [u128; 6],
    pub total_ns: u128,
    /// This morning's seekers, openings they found, and how many were taken on.
    pub looked: u32,
    pub found: u32,
    pub taken: u32,
}

/// The founding cost of a practice session at base prices.
fn base_cost(w: &World, p: usize) -> f32 { w.codex.practices[p].inputs.iter().map(|(g, q)| q * w.codex.good(*g).base_price).sum() }

/// Lay out a town of about `people` on the codex of `seed`.
pub fn build(seed: u64, people: u32) -> (World, Synth) {
    let codex = society::codex::gen::generate(seed, society::codex::gen::GenOptions::default());
    build_on(codex, seed, people)
}

/// As `build`, on a given codex.
pub fn build_on(codex: Codex, seed: u64, people: u32) -> (World, Synth) {
    let plan = planner::plan(&codex);
    let mut w = World::new(codex, seed);
    w.settings.population = people;
    w.town_name = "Synthtown".into();
    // The households' buying and eating are played here: `life` sends people only to what binds them.
    w.life.skeleton = true;
    let town = w.polity.add_jurisdiction("Synthtown", None);
    // ---- the map: a grid of 10x10 cells around the centre, roads between them.
    let cells_needed = (people / 4 + 400) as i32;
    let side_cells = ((cells_needed as f32).sqrt().ceil() as i32 + 2).max(6);
    let side = side_cells * 11 + 2;
    w.map = Map::blank(side, side);
    // The ground lies as a founded town's would on this seed (so that the low ground, not the whole town, lies
    // under a flood).
    for (i, h) in society::worldgen::ground_heights(seed, people, side).into_iter().enumerate() { if let Some(x) = w.map.height.get_mut(i) { *x = (h * 127.0).round().clamp(-128.0, 127.0) as i8; } }
    for k in 0..=side_cells { let x = k * 11; w.map.lay_road((x, 0), (x, side - 1), 200); w.map.lay_road((0, x), (side - 1, x), 200); }
    w.map.centre = (side / 2, side / 2);
    let heart = w.add_place(PlaceKind::Square, "the Crossing", (side / 2, side / 2), Rect::new(side / 2 - 1, side / 2 - 1, 3, 3), town, true, true);
    let street = w.add_place(PlaceKind::Street, "the streets", (side / 2, side / 2 + 2), Rect::new(0, 0, side, side), town, true, true);
    let gate = w.add_place(PlaceKind::Gate, "the Gate", (0, side / 2), Rect::new(0, side / 2, 1, 1), town, true, true);
    w.map.heart = heart;
    w.map.streets = vec![(town, street)];
    w.map.gates = vec![gate];
    let mut cells: Vec<(i32, i32)> = (0..side_cells).flat_map(|i| (0..side_cells).map(move |j| (i, j))).collect();
    let c = side_cells as f32 / 2.0;
    cells.sort_by(|a, b| { let da = (a.0 as f32 - c).powi(2) + (a.1 as f32 - c).powi(2); let db = (b.0 as f32 - c).powi(2) + (b.1 as f32 - c).powi(2); da.total_cmp(&db).then(a.cmp(b)) });
    cells.reverse();
    let mut next_cell = move || cells.pop().map(|(i, j)| (i * 11 + 1, j * 11 + 1));

    // ---- households and people.
    let n_h = (people / 4).max(4) as usize;
    let mut households = Vec::new();
    for k in 0..n_h {
        let name = society::demography::family_name(&mut w);
        let h = society::demography::new_household(&mut w, &name);
        let (x, y) = next_cell().expect("room for houses");
        let p = w.add_parcel(Rect::new(x, y, 4, 4), town, Owner::Household(h));
        w.parcels[p.ix()].door = (x + 2, y + 4);
        w.parcels[p.ix()].land_value = 10.0;
        let house = w.codex.landmarks.house;
        let b = w.add_building(house, p, &format!("the {} house", name), 1).expect("a house stands");
        let unit = w.buildings[b.ix()].units[0];
        society::housing::move_in(&mut w, h, unit, None);
        let (adults, kids) = match k % 5 { 3 => (3, 1), 4 => (2, 1), _ => (2, 2) };
        for _ in 0..adults { let age = w.rng.range(19.0, 58.0); society::demography::new_person(&mut w, h, None, age, &name); }
        for _ in 0..kids { let age = w.rng.range(1.0, 15.0); society::demography::new_person(&mut w, h, None, age, &name); }
        // A household shares its corner of flavour space.
        let base: Taste = std::array::from_fn(|_| w.rng.range(-0.8, 0.8));
        for m in w.households[h.ix()].members.clone() { let t = &mut w.persons[m.ix()].taste; for d in 0..TASTE_DIMS { t[d] = (base[d] + w.rng.gauss(0.0, 0.2)).clamp(-1.0, 1.0); } }
        households.push(h);
    }
    let mut idle: Vec<PersonId> = w.persons.iter().filter(|p| p.age_on(0) >= ADULT_AGE).map(|p| p.id).collect();
    // Shuffle who is free so that every household has its chance of work.
    w.rng.shuffle(&mut idle);
    idle.reverse();

    // ---- firms from the founding plan.
    let scale = people as f32 / 1000.0;
    let mut owner_ix = 0usize;
    let founding = w.codex.founding.clone();
    for (r, st) in founding {
        let st = st * scale;
        if st < 0.35 { continue; }
        let rec = w.codex.recipe(r).clone();
        let size = (1.0 + rec.overhead_hours).clamp(2.0, 10.0);
        let n = ((st / size).round() as u32).max(1);
        let per = (st / n as f32).ceil().max(1.0) as u16;
        for _ in 0..n {
            let Some((x, y)) = next_cell() else { break };
            let owner = households[owner_ix % households.len()];
            owner_ix += 7;
            let t = w.codex.building(rec.building).clone();
            // Enough floor for its stations and one or two more.
            let want_units = per as f32 + 1.5;
            let per_tile = (t.units_per_10 / 10.0).max(0.01);
            let mut storeys = 1u8;
            let mut tiles = (want_units / per_tile).ceil();
            while tiles > 81.0 && storeys < 3 { storeys += 1; tiles = (want_units / per_tile / storeys as f32).ceil(); }
            let edge = (tiles.sqrt().ceil() as i32).clamp(2, 9);
            let pc = w.add_parcel(Rect::new(x, y, edge, edge), town, Owner::Household(owner));
            w.parcels[pc.ix()].door = (x + edge / 2, y + edge);
            w.parcels[pc.ix()].land_value = 10.0;
            let (all, _) = society::economy::book::batch_hours(&rec);
            if let Some((res, draw)) = rec.site { let cap = per as f32 * 8.0 / all * draw * 400.0 + 50.0; w.parcels[pc.ix()].resources.push(Deposit { res, amount: cap, cap }); }
            let fname = format!("the {} {}", w.households[owner.ix()].name, rec.name);
            let Some(b) = w.add_building(rec.building, pc, &fname, storeys) else { continue };
            let firm = society::economy::found_firm(&mut w, &fname, FirmKind::Private, vec![(Owner::Household(owner), 1.0)], None);
            society::economy::take_site(&mut w, firm, b);
            let units = w.buildings[b.ix()].units.clone();
            let stations = (per as usize).min(units.len().max(1)) as u16;
            // Units beyond the firm's stations stand to let.
            for u in units.iter().skip(stations as usize) { w.units[u.ix()].tenure = Tenure::Vacant; w.units[u.ix()].ask = w.codex.base_wage * 0.5; }
            if society::economy::add_line(&mut w, firm, r, b, stations).is_err() { society::economy::close_firm(&mut w, firm, "no line"); continue; }
            let skill = rec.labour[0].0;
            let terms = society::economy::book::standard_terms(&w, &rec, None);
            let wage = w.codex.base_wage;
            // The owner works it if they have nothing else; hands for the rest.
            let head = w.adults_of(owner).into_iter().find(|p| w.persons[p.ix()].jobs.is_empty());
            let mut hands = 0u16;
            if let Some(p) = head {
                if society::economy::engage(&mut w, firm, p, skill, terms, 0.0, true) { hands += 1; idle.retain(|x| *x != p); set_mastery(&mut w, p, skill); }
            }
            while hands < stations {
                let Some(p) = idle.pop() else { break };
                if society::economy::engage(&mut w, firm, p, skill, terms, wage, false) { hands += 1; set_mastery(&mut w, p, skill); }
            }
            if w.firms[firm.ix()].manager.is_none() { w.firms[firm.ix()].manager = w.firms[firm.ix()].staff.first().copied(); }
            // Prices, wages, a stake in the till, stock to begin with.
            let f = &mut w.firms[firm.ix()];
            f.set_wage(skill, wage);
            f.ext.skill(skill).base = wage;
            for (g, _) in &rec.outputs { let p = w.codex.good(*g).base_price.max(0.01); f.set_price(*g, p); f.ext.good(*g).base = p; }
            // Batches a day; what they yield on an average day; stock enough to carry its custom through the lean
            // stretch ahead (a town founded on the eve of a lean season has its stores in).
            let per_day = stations as f32 * 8.0 / all;
            let mean = society::economy::book::season_mean(&w, &rec);
            let cover = 3.0 + society::economy::manage::lean_ahead(&w, &rec);
            let stock: Vec<(GoodId, f32)> = rec.inputs.iter().map(|(g, q)| (*g, q * per_day * 4.0)).chain(rec.tools.iter().map(|(g, q)| (*g, q * stations as f32 * 1.5))).chain(rec.outputs.iter().filter(|(g, _)| w.codex.good(*g).class != GoodClass::Service).map(|(g, q)| (*g, q * per_day * mean * cover))).collect();
            for (g, q) in stock { society::economy::give_firm_stock(&mut w, firm, g, q); }
            for (g, q) in &rec.outputs { w.firms[firm.ix()].ext.good(*g).sales = q * per_day * mean; }
            let stake = wage * 8.0 * stations as f32 * 14.0;
            w.mint(Owner::Firm(firm), stake, Door::Mint);
        }
    }

    // ---- the basket, purses and larders.
    let mut s = Synth { sessions: plan.sessions.clone(), chief: w.codex.practices.iter().map(planner::chief_want).collect(), ref_cost: (0..w.codex.practices.len()).map(|p| base_cost(&w, p)).collect(), kit: plan.basket.kit.clone(), fed: 1.0, levy: 0.15, ..Default::default() };
    for (pi, p) in w.codex.practices.iter().enumerate() {
        if s.sessions[pi] <= 0.0 { continue; }
        if let Venue::At(b) = p.venue { if let Some((g, _)) = p.inputs.iter().find(|(g, _)| w.codex.good(*g).class == GoodClass::Service) { s.venues.push((pi, *g, b)); } }
    }
    s.owed = vec![vec![0.0; s.venues.len()]; w.households.len()];
    let per_person: f32 = (0..w.codex.practices.len()).map(|p| s.sessions[p] * s.ref_cost[p]).sum();
    for h in households.clone() {
        let n = w.households[h.ix()].members.len() as f32;
        w.mint(Owner::Household(h), per_person * n * 20.0 + w.codex.base_wage * 20.0, Door::Mint);
        for (pi, p) in w.codex.practices.clone().iter().enumerate() {
            if s.sessions[pi] <= 0.0 || matches!(p.venue, Venue::At(_)) { continue; }
            for (g, q) in &p.inputs { society::economy::give_stock(&mut w, h, *g, q * s.sessions[pi] * n * 3.0); }
        }
        for (g, k) in s.kit.clone().iter().enumerate() { if *k > 0.0 && society::economy::book::hash01(h.0 as u64, g as u64, 3) < *k { society::economy::give_stock(&mut w, h, GoodId(g as u16), 1.0); } }
    }
    w.polity.jurisdictions[town.ix()].treasury = 0.0;
    w.flows = Flows::default();
    w.reindex();
    society::stats::refresh(&mut w);
    (w, s)
}

fn set_mastery(w: &mut World, p: PersonId, skill: SkillId) {
    if skill == w.codex.common { return; }
    let m = w.rng.range(0.5, 0.9);
    let per = &mut w.persons[p.ix()];
    match per.skills.iter_mut().find(|(s, _)| *s == skill) { Some(e) => e.1 = e.1.max(m), None => per.skills.push((skill, m)) }
}

/// One day of the town: the engine's order, with the stand-in household routines at their hours.
pub fn day(w: &mut World, s: &mut Synth) {
    s.econ_ns = 0;
    s.total_ns = 0;
    let shop_slot = ((w.codex.culture.sup.clamp(12.0, 22.0)) * SLOTS_PER_HOUR as f32) as u32;
    let venue_slots: Vec<(usize, u32)> = s.venues.iter().enumerate().map(|(i, (_, g, _))| (i, society::economy::book::opening_slots(w, *g).map(|(f, n)| f as u32 + n as u32 / 3).unwrap_or(shop_slot))).collect();
    for _ in 0..SLOTS_PER_DAY {
        let t0 = Instant::now();
        w.rng = society::rng::Rng::for_slot(w.luck, w.slot);
        let d = w.day();
        if w.day_begun != d {
            w.day_begun = d;
            society::stats::refresh(w);
            society::demography::start_of_day(w);
            society::law::start_of_day(w);
            society::enforce::start_of_day(w);
            society::public::start_of_day(w);
            society::research::start_of_day(w);
            let t = Instant::now();
            society::economy::start_of_day(w);
            { let e = t.elapsed().as_nanos(); s.econ_ns += e; s.parts[0] += e; }
            society::housing::start_of_day(w);
            society::life::start_of_day(w);
            morning(w, s);
        }
        // integration: rooms by the night are given up at the rising hour, as the engine does.
        society::housing::on_slot(w);
        let slot = w.slot;
        for p in w.wheel.take_due(slot) {
            let Some(per) = w.persons.get(p.ix()) else { continue };
            if !per.present || per.until > slot { continue; }
            society::life::catch_up(w, p);
            society::life::next(w, p);
            if w.persons[p.ix()].present && w.persons[p.ix()].until <= slot { w.wake_at(p, slot + 1 + (p.0 & 1)); }
        }
        society::law::on_slot(w);
        let t = Instant::now();
        society::economy::on_slot(w);
        { let e = t.elapsed().as_nanos(); s.econ_ns += e; s.parts[1] += e; }
        let sod = w.slot_of_day();
        if sod == shop_slot { shop(w, s); }
        for (i, at) in &venue_slots { if *at == sod { services(w, s, *i); } }
        if sod == SLOTS_PER_DAY - 1 {
            society::research::end_of_day(w);
            // Gigs taken this morning are reported worked.
            for (p, g) in std::mem::take(&mut s.gigs) {
                let slots = w.gig(g).map(|x| x.slots as u32).unwrap_or(0);
                let t = Instant::now();
                society::economy::gig_done(w, p, g, slots);
                { let e = t.elapsed().as_nanos(); s.econ_ns += e; s.parts[2] += e; }
            }
            levy(w, s);
            let t = Instant::now();
            society::economy::end_of_day(w);
            { let e = t.elapsed().as_nanos(); s.econ_ns += e; s.parts[2] += e; }
            society::housing::end_of_day(w);
            society::public::end_of_day(w);
            society::law::end_of_day(w);
            society::stats::count_day(w);
            society::life::end_of_day(w);
            society::stats::end_of_day(w);
            s.fed = if s.wanted > 0.0 { (s.ate / s.wanted) as f32 } else { 1.0 };
            s.ate = 0.0;
            s.wanted = 0.0;
        }
        w.slot += 1;
        s.total_ns += t0.elapsed().as_nanos();
    }
}

/// A stand-in for a levy on firms' takings (the law's fiscal doors are not yet written): the town takes `levy` of
/// each firm's revenue today into its treasury, and pays it straight back out to households in equal shares.
fn levy(w: &mut World, s: &mut Synth) {
    if s.levy <= 0.0 { return; }
    let town = w.polity.town;
    let mut got = 0.0;
    for fi in 0..w.firms.len() {
        let due = w.firms[fi].today.revenue * s.levy;
        if due <= 0.0 { continue; }
        let t = society::law::treasury_collect(w, town, Owner::Firm(FirmId(fi as u32)), due, None);
        w.firms[fi].today.tax += t;
        got += t;
    }
    let hs: Vec<HouseholdId> = w.households.iter().filter(|h| !h.members.is_empty()).map(|h| h.id).collect();
    if hs.is_empty() { return; }
    let each = got / hs.len() as f32;
    for h in hs { society::law::treasury_pay(w, town, Owner::Household(h), each, None); }
}

/// The idle look for work and gigs; the employed now and then look for something better, and give up what pays
/// less than they would take.
fn morning(w: &mut World, s: &mut Synth) {
    let day = w.day();
    (s.looked, s.found, s.taken) = (0, 0, 0);
    // demography: standing in for life's healing, which this driver does not run: each morning everyone's health is
    // brought back up to what a body of their age keeps (the level `demography::new_person` founds them at), so
    // that deaths are those of age and chance, not of a want nobody here tends.
    for i in 0..w.persons.len() {
        if !w.persons[i].present { continue; }
        let p = w.persons[i].id;
        let keeps = (85.0 - (w.persons[i].age_on(day) - 45.0).max(0.0) * 0.6).clamp(30.0, 100.0);
        if society::life::want_now(w, p, Want::Health) < keeps {
            society::life::catch_up(w, p);
            w.persons[i].wants[Want::Health as usize] = keeps;
        }
    }
    let adults: Vec<PersonId> = w.persons.iter().filter(|p| p.present && p.age_on(day) >= ADULT_AGE && p.age_on(day) < ELDER_AGE + 5.0).map(|p| p.id).collect();
    for p in adults {
        let looks = w.persons[p.ix()].jobs.is_empty() || (p.0 as i32 + day).rem_euclid(7) == 0;
        if !looks { continue; }
        let t = Instant::now();
        s.looked += 1;
        if let Some(o) = society::economy::best_opening(w, p) { s.found += 1; if society::economy::apply_for(w, p, &o) { s.taken += 1; } }
        if w.persons[p.ix()].jobs.is_empty() {
            if let Some(g) = society::economy::best_gig(w, p) { if society::economy::take_gig(w, p, g) { s.gigs.push((p, g)); } }
        } else {
            let r = society::economy::reservation_wage(w, p);
            let poor: Vec<FirmId> = w.persons[p.ix()].jobs.iter().filter(|e| !e.owner && e.wage < 0.5 * r).map(|e| e.firm).collect();
            for f in poor { society::economy::leave_engagement(w, p, f, "it paid too little to be worth the hours"); }
        }
        { let e = t.elapsed().as_nanos(); s.econ_ns += e; s.parts[3] += e; }
    }
}

/// How dear a practice is now against the founding, from what its goods lately sold for.
fn dearness(w: &World, s: &Synth, p: usize) -> f32 {
    let now: f32 = w.codex.practices[p].inputs.iter().map(|(g, q)| q * society::economy::market_price(w, *g)).sum();
    if s.ref_cost[p] > 0.0 { now / s.ref_cost[p] } else { 1.0 }
}

/// Sessions per person per day a household of this purse would do of each practice: the plan's, shifted toward
/// what has grown cheaper among practices answering the same want, fewer of all when dear (needs least), and
/// fewer comforts when the purse is thin.
fn demand(w: &World, s: &Synth, h: HouseholdId) -> Vec<f32> {
    let n = w.codex.practices.len();
    let d: Vec<f32> = (0..n).map(|p| if s.sessions[p] > 0.0 { dearness(w, s, p).max(0.05) } else { 1.0 }).collect();
    let mut mean = [0.0f32; N_WANT];
    let mut wsum = [0.0f32; N_WANT];
    for p in 0..n { if let (true, Some(c)) = (s.sessions[p] > 0.0, s.chief[p]) { mean[c as usize] += s.sessions[p] * d[p]; wsum[c as usize] += s.sessions[p]; } }
    let mut out = vec![0.0f32; n];
    let mut need_cost = 0.0;
    let mut comfort_cost = 0.0;
    for p in 0..n {
        if s.sessions[p] <= 0.0 { continue; }
        let Some(c) = s.chief[p] else { continue };
        let m = if wsum[c as usize] > 0.0 { mean[c as usize] / wsum[c as usize] } else { 1.0 };
        let need = matches!(c, Want::Sustenance | Want::Rest);
        let own = if need { 0.3 } else { 1.0 };
        out[p] = s.sessions[p] * (d[p] / m).powf(-2.5) * m.powf(-own);
        let cost = out[p] * s.ref_cost[p] * d[p];
        if need { need_cost += cost; } else { comfort_cost += cost; }
    }
    let hh = &w.households[h.ix()];
    let people = hh.members.len().max(1) as f32;
    // What they will spend in a day: a sixth of the purse; the well-off buy more comforts (up to three times
    // the founding's), the short fewer, the poor go short of needs too.
    let purse = (hh.money / 6.0).max(0.0) / people;
    let (kn, kc) = if purse >= need_cost + comfort_cost { (1.0, ((purse - need_cost) / comfort_cost.max(1e-6)).min(3.0)) } else if purse >= need_cost { (1.0, (purse - need_cost) / comfort_cost.max(1e-6)) } else { (purse / need_cost.max(1e-6), 0.0) };
    for p in 0..n { if let Some(c) = s.chief[p] { out[p] *= if matches!(c, Want::Sustenance | Want::Rest) { kn } else { kc }; } }
    out
}

/// The evening's shopping and the day's using-up of goods, household by household.
fn shop(w: &mut World, s: &mut Synth) {
    for hi in 0..w.households.len() {
        let h = HouseholdId(hi as u32);
        let Some(buyer) = w.head_of(h) else { continue };
        let people = w.households[hi].members.iter().filter(|m| w.persons[m.ix()].present).count() as f32;
        if people <= 0.0 { continue; }
        let want = demand(w, s, h);
        // Goods needed for a day of the practices done at home, and kit.
        let mut need: Vec<(GoodId, f32)> = Vec::new();
        for (pi, x) in want.iter().enumerate() {
            if *x <= 0.0 || matches!(w.codex.practices[pi].venue, Venue::At(_)) { continue; }
            for (g, q) in &w.codex.practices[pi].inputs { let v = q * x * people; match need.iter_mut().find(|(k, _)| k == g) { Some(e) => e.1 += v, None => need.push((*g, v)) } }
        }
        let t = Instant::now();
        for (g, q) in &need {
            let short = 2.0 * q - w.households[hi].has(*g);
            if short <= 0.01 { continue; }
            let cap = w.codex.good(*g).base_price.max(0.01) * 6.0;
            for _ in 0..2 {
                let left = 2.0 * q - w.households[hi].has(*g);
                if left <= 0.01 { break; }
                let Some(o) = society::economy::offer(w, buyer, *g) else { break };
                if society::economy::buy(w, buyer, o.firm, *g, left, cap) <= 0.0 { society::economy::market::forget(w, h, *g, o.firm); }
            }
        }
        for (g, k) in s.kit.clone().iter().enumerate() {
            if *k <= 0.0 || society::economy::book::hash01(h.0 as u64, g as u64, 3) >= *k { continue; }
            let g = GoodId(g as u16);
            if w.households[hi].has(g) >= 0.5 { continue; }
            let cap = w.codex.good(g).base_price.max(0.01) * 4.0;
            if w.households[hi].money < cap * 3.0 { continue; }
            if let Some(o) = society::economy::offer(w, buyer, g) { society::economy::buy(w, buyer, o.firm, g, 1.0 - w.households[hi].has(g), cap); }
        }
        // What could not be had for one practice is made up with another answering the same want, as `life`
        // turns to whatever on its shortlist the larder allows: the shortfall (in what it would have given of the
        // want) shared among the other practices of that want the household does, whose goods it then buys too.
        let home: Vec<bool> = (0..want.len()).map(|pi| !matches!(w.codex.practices[pi].venue, Venue::At(_))).collect();
        let at_home = |pi: usize| home[pi];
        let gives = |w: &World, pi: usize, c: Want| w.codex.practices[pi].yields.iter().find(|y| y.0 == c).map(|y| y.1).unwrap_or(0.0).max(1e-3);
        let mut miss = [0.0f32; N_WANT];
        let mut short = vec![false; want.len()];
        for (pi, x) in want.iter().enumerate() {
            let Some(c) = s.chief[pi] else { continue };
            if *x <= 0.0 || !at_home(pi) { continue; }
            let full = x * people;
            let can = w.codex.practices[pi].inputs.iter().filter(|(_, q)| *q > 0.0).map(|(g, q)| w.households[hi].has(*g) / q).fold(full, f32::min);
            if can < 0.95 * full { miss[c as usize] += (full - can) * gives(w, pi, c); short[pi] = true; }
        }
        let mut extra = vec![0.0f32; want.len()];
        for c in 0..N_WANT {
            if miss[c] <= 0.0 { continue; }
            let alts: Vec<usize> = (0..want.len()).filter(|&pj| !short[pj] && want[pj] > 0.0 && at_home(pj) && s.chief[pj].is_some_and(|k| k as usize == c)).collect();
            let sum: f32 = alts.iter().map(|&pj| want[pj]).sum();
            if sum <= 0.0 { continue; }
            for pj in alts {
                let k = s.chief[pj].unwrap();
                let more = miss[c] * want[pj] / sum / gives(w, pj, k);
                extra[pj] = more;
                for (g, q) in w.codex.practices[pj].inputs.clone() {
                    let left = (want[pj] * people + more) * q - w.households[hi].has(g);
                    if left <= 0.01 { continue; }
                    let cap = w.codex.good(g).base_price.max(0.01) * 6.0;
                    if let Some(o) = society::economy::offer(w, buyer, g) { society::economy::buy(w, buyer, o.firm, g, left, cap); }
                }
            }
        }
        { let e = t.elapsed().as_nanos(); s.econ_ns += e; s.parts[4] += e; }
        // Use up a day of each practice as far as the larder allows.
        for (pi, x) in want.iter().enumerate() {
            if *x <= 0.0 || matches!(w.codex.practices[pi].venue, Venue::At(_)) { continue; }
            let inputs = w.codex.practices[pi].inputs.clone();
            let mut can = x * people + extra[pi];
            for (g, q) in &inputs { if *q > 0.0 { can = can.min(w.households[hi].has(*g) / q); } }
            for (g, q) in &inputs { society::economy::take_stock(w, h, *g, q * can); }
            feed(w, h, pi, can);
            if let Some(y) = w.codex.practices[pi].yields.iter().find(|y| y.0 == Want::Sustenance) {
                s.ate += (can * y.1) as f64;
                s.wanted += (s.sessions[pi] * people * y.1) as f64;
            }
        }
    }
}

/// What `sessions` of a practice done by a household give its members: its yields, shared among those present,
/// written to their wants (`life::add_want`). The stand-in plays the households' eating and pastimes, so it must
/// also feed the wants `life` reads - hunger, wellbeing and what those move (what work a person will take, who
/// dies, who leaves) - or every one of them would read as starving while the larders empty on schedule.
fn feed(w: &mut World, h: HouseholdId, practice: usize, sessions: f32) {
    if sessions <= 0.0 { return; }
    let members: Vec<PersonId> = w.households[h.ix()].members.iter().copied().filter(|m| w.persons[m.ix()].present).collect();
    if members.is_empty() { return; }
    let each = sessions / members.len() as f32;
    let yields = w.codex.practices[practice].yields.clone();
    for m in members { for (want, y) in &yields { if *y > 0.0 { society::life::add_want(w, m, *want, y * each); } } }
}

/// Sessions at a venue: each household buys what its members' share of the practice comes to.
fn services(w: &mut World, s: &mut Synth, vi: usize) {
    let (pi, good, at) = s.venues[vi];
    // (Only the economy's own calls are timed: the stand-in's reckoning of demand is not the economy's cost.)
    let mut spent = 0u128;
    // demography: households come and go (arrivals, marriages, children leaving home); each new one owes nothing yet.
    if s.owed.len() < w.households.len() { s.owed.resize(w.households.len(), vec![0.0; s.venues.len()]); }
    for hi in 0..w.households.len() {
        let h = HouseholdId(hi as u32);
        let Some(buyer) = w.head_of(h) else { continue };
        let people = w.households[hi].members.len() as f32;
        let x = demand(w, s, h)[pi] * people;
        s.owed[hi][vi] += x;
        let t = Instant::now();
        while s.owed[hi][vi] >= 1.0 {
            s.owed[hi][vi] -= 1.0;
            let Some(o) = society::economy::offer_at(w, buyer, good, at) else { break };
            if !society::economy::buy_service(w, buyer, o.firm, good) { s.owed[hi][vi] = s.owed[hi][vi].min(1.0); break; }
            feed(w, h, pi, 1.0);
        }
        spent += t.elapsed().as_nanos();
        s.owed[hi][vi] = s.owed[hi][vi].min(3.0);
    }
    s.econ_ns += spent;
    s.parts[5] += spent;
}

/// What the stability tests watch, one row a day.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reading {
    pub day: i32,
    /// Sales-weighted price over the founding's base price, over the goods sold.
    pub prices: f32,
    /// Share of working-age adults with an engagement.
    pub employed: f32,
    /// Coin in town over the founding coin.
    pub coin: f32,
    /// Median wage over the base wage.
    pub wage: f32,
    pub fed: f32,
    pub firms: u32,
}
pub fn read(w: &World, s: &Synth, coin0: f64) -> Reading {
    let (mut v, mut b) = (0.0f32, 0.0f32);
    for (g, q) in w.stats.sold.iter().enumerate() {
        if *q <= 0.0 { continue; }
        let base = w.codex.goods[g].base_price;
        if base <= 0.0 { continue; }
        v += q * w.stats.price[g];
        b += q * base;
    }
    let working = (w.stats.engaged + w.stats.idle).max(1) as f32;
    Reading { day: w.day(), prices: if b > 0.0 { v / b } else { 1.0 }, employed: w.stats.engaged as f32 / working, coin: (w.coin() / coin0.max(1.0)) as f32, wage: w.stats.median_wage / w.codex.base_wage.max(1e-3), fed: s.fed, firms: w.stats.firms }
}

/// What the households mean to eat at today's prices and purses (`demand`), as a share of what the plan has them
/// eat: below one where food is dear or purses thin (a diagnostic).
pub fn asked_share(w: &World, s: &Synth) -> f32 {
    let (mut asked, mut plan) = (0.0f64, 0.0f64);
    for hi in 0..w.households.len() {
        let h = HouseholdId(hi as u32);
        let people = w.households[hi].members.iter().filter(|m| w.persons[m.ix()].present).count() as f32;
        if people <= 0.0 { continue; }
        let want = demand(w, s, h);
        for (pi, x) in want.iter().enumerate() {
            let Some(y) = w.codex.practices[pi].yields.iter().find(|y| y.0 == Want::Sustenance) else { continue };
            asked += (x * people * y.1) as f64;
            plan += (s.sessions[pi] * people * y.1) as f64;
        }
    }
    if plan > 0.0 { (asked / plan) as f32 } else { 1.0 }
}
