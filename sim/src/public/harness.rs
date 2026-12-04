//! A synthetic town built from a generated codex, and stand-ins for the neighbouring modules, for measuring what
//! hazards cost and what shields save, and for driving the housing market while `worldgen`, `economy` and
//! `life` are being written. Nothing in the simulation calls this; tests and the calibration runs do.
//!
//! The town: a square map sized to its people (`130 * sqrt(people / 1000)` tiles a side) with a rolling height
//! field and wet hollows, roads every ten tiles, four districts, blocks cut into parcels; the codex's founding
//! plan scaled to the people (each recipe's stations in buildings of its type, a firm for each, a hand engaged
//! for each station); households of one to six, housed in houses of the landmark type - some owned by those
//! living in them, the rest let by landlords (one of whom may hold a large share) - and whoever has no dwelling
//! taken in by others or sleeping rough; the shielding works the codex offers (`Shields`), kept by an agency; a
//! watch. Stand-ins (`stand_in`) pay wages, buy a day's living, take the gigs on the board, sell builders their
//! materials, and keep people's health up, in place of `economy` and `life`.
use super::*;
use crate::codex::{BuildingClass, Codex, HazardKind};
use crate::rng::Rng;
use crate::statute::Shift;

/// Which of the shielding works a synthetic town is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shields {
    None,
    /// Those the town knows how to build at the founding, where it reckons they pay.
    Known,
    /// Every shielding work the codex holds, known or not (as if all were discovered), where the town reckons it
    /// pays: built only where the harm it would spare a year, by households' own reckoning of their exposure,
    /// passes what it costs to keep and to have built; likewise stocks held against hazards.
    All,
}

/// What a synthetic town is to be.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub seed: u64,
    pub people: u32,
    /// Dwellings built for each household (below 1: some must be guests or sleep rough).
    pub dwellings_per_household: f32,
    /// Share of the dwellings owned by landlords rather than by those living in them.
    pub landlord_share: f32,
    /// Share of the landlords' dwellings held by the largest of them.
    pub big_landlord: f32,
    pub shields: Shields,
    /// Members of the watch for each thousand people.
    pub watch_per_1000: f32,
}
impl Spec {
    pub fn new(seed: u64, people: u32) -> Spec { Spec { seed, people, dwellings_per_household: 1.05, landlord_share: 0.35, big_landlord: 0.2, shields: Shields::None, watch_per_1000: 4.0 } }
}

/// Handles on what the synthetic town holds.
#[derive(Clone, Debug, Default)]
pub struct Town {
    /// The largest landlord, if any.
    pub big_landlord: Option<HouseholdId>,
    pub keepers: Option<FirmId>,
    pub watch: Option<FirmId>,
    /// The shielding works put up, by hazard.
    pub works: Vec<(HazardId, BuildingId)>,
}

const ROAD: i32 = 10;
const LOT: i32 = 4;

fn height_field(side: i32, rng: &mut Rng) -> Vec<f32> {
    let bumps: Vec<(f32, f32, f32, f32)> = (0..7).map(|_| (rng.range(0.0, side as f32), rng.range(0.0, side as f32), rng.range(-1.0, 1.0), rng.range(side as f32 / 8.0, side as f32 / 3.0))).collect();
    let mut h = vec![0.0f32; (side * side) as usize];
    for y in 0..side { for x in 0..side {
        let mut v = 0.0;
        for (bx, by, a, s) in &bumps { let d2 = (x as f32 - bx).powi(2) + (y as f32 - by).powi(2); v += a * (-d2 / (2.0 * s * s)).exp(); }
        h[(y * side + x) as usize] = v;
    } }
    let (lo, hi) = h.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    for v in h.iter_mut() { *v = -1.0 + 2.0 * (*v - lo) / (hi - lo).max(1e-6); }
    h
}

/// Build a synthetic town on a codex (see the module comment). Deterministic in the codex and the spec.
pub fn town(codex: Codex, spec: &Spec) -> (World, Town) {
    let mut w = World::new(codex, spec.seed);
    let mut rng = Rng::new(spec.seed ^ 0x5eed_7041);
    w.town_name = "Proving".into();
    w.settings.population = spec.people;
    let side = ((150.0 * (spec.people as f32 / 1000.0).sqrt()).round() as i32 + ROAD).max(80) / ROAD * ROAD + 1;
    // ---- the polity
    let town = w.polity.add_jurisdiction("Proving", None);
    let quarters: Vec<JurId> = ["Northwest", "Northeast", "Southwest", "Southeast"].iter().map(|n| w.polity.add_jurisdiction(n, Some(town))).collect();
    w.polity.jurisdictions[town.ix()].treasury = 0.0;
    // ---- the map
    w.map = Map::blank(side, side);
    let hf = height_field(side, &mut rng);
    for i in 0..(side * side) as usize {
        w.map.height[i] = (hf[i] * 127.0).round().clamp(-127.0, 127.0) as i8;
        if hf[i] < -0.45 { w.map.ground[i] = ground::WET; }
    }
    let c = side / 2 / ROAD * ROAD;
    w.map.centre = (c, c);
    for k in 0..=side / ROAD {
        let at = (k * ROAD).min(side - 1);
        let q = (220 - 6 * (at - c).abs() / ROAD).clamp(60, 220) as u8;
        w.map.lay_road((0, at), (side - 1, at), q);
        w.map.lay_road((at, 0), (at, side - 1), q);
    }
    let quarter_of = |x: i32, y: i32| -> usize { (if y >= c { 2 } else { 0 }) + if x >= c { 1 } else { 0 } };
    let heart = w.add_place(PlaceKind::Square, "the Crossing", (c, c), Rect::new(c - 1, c - 1, 3, 3), quarters[quarter_of(c, c)], true, true);
    w.map.heart = heart;
    for (i, q) in quarters.iter().enumerate() {
        let pos = (if i % 2 == 0 { c / 2 } else { c + c / 2 }, if i < 2 { c / 2 } else { c + c / 2 });
        let st = w.add_place(PlaceKind::Street, &format!("the {} streets", w.polity.jur_name(*q)), pos, Rect::new(pos.0 - 1, pos.1 - 1, 3, 3), *q, true, true);
        w.map.streets.push((*q, st));
    }
    for pos in [(0, c), (side - 1, c), (c, 0), (c, side - 1)] {
        let g = w.add_place(PlaceKind::Gate, "a gate", pos, Rect::new(pos.0, pos.1, 1, 1), quarters[quarter_of(pos.0, pos.1)], true, true);
        w.map.gates.push(g);
    }
    // ---- blocks, nearest the crossing first; the outer ones go to worked ground.
    let mut blocks: Vec<(i32, i32)> = Vec::new();
    for by in 0..side / ROAD { for bx in 0..side / ROAD { blocks.push((bx * ROAD + 1, by * ROAD + 1)); } }
    blocks.retain(|(x, y)| x + ROAD - 1 < side && y + ROAD - 1 < side);
    blocks.sort_by_key(|(x, y)| ((x + 4 - c).pow(2) + (y + 4 - c).pow(2), *y, *x));
    let mut lots: Vec<Rect> = Vec::new();
    let n_ground_blocks = {
        let mut n = 0.0;
        for (r, st) in &w.codex.founding { if w.codex.recipes[r.ix()].site.is_some() && w.codex.recipe_known(*r) { n += st * spec.people as f32 / 1000.0; } }
        (n / 3.0).ceil() as usize + 2
    };
    let split = blocks.len().saturating_sub(n_ground_blocks);
    let mut ground_blocks: Vec<Rect> = blocks[split..].iter().map(|(x, y)| Rect::new(*x, *y, ROAD - 1, ROAD - 1)).collect();
    ground_blocks.reverse();
    for (x, y) in &blocks[..split] { for (dx, dy) in [(0, 0), (LOT + 1, 0), (0, LOT + 1), (LOT + 1, LOT + 1)] { lots.push(Rect::new(x + dx, y + dy, LOT, LOT)); } }
    lots.reverse(); // pop() takes the nearest
    let add_lot = |w: &mut World, r: Rect, owner: Owner| -> ParcelId {
        let jur = quarters[quarter_of(r.x + r.w / 2, r.y + r.h / 2)];
        let p = w.add_parcel(r, jur, owner);
        let top = (r.y - 1) % ROAD == 0;
        w.parcels[p.ix()].door = (r.x + r.w / 2, if top { r.y - 1 } else { r.y + r.h });
        w.parcels[p.ix()].land_value = r.area() as f32 * 0.5 * w.codex.base_wage;
        p
    };
    // ---- households
    let n_h = ((spec.people as f32 / 3.2).round() as usize).max(2);
    let mut hhs: Vec<HouseholdId> = Vec::with_capacity(n_h);
    let mut made = 0u32;
    while made < spec.people && hhs.len() < n_h * 2 {
        let name = crate::demography::family_name(&mut w);
        let h = crate::demography::new_household(&mut w, &name);
        let size = [1, 1, 2, 2, 2, 3, 3, 4, 4, 5, 6][rng.index(11)].min((spec.people - made) as usize).max(1);
        let adults = if size == 1 { 1 } else if rng.chance(0.8) { 2 } else { 1 };
        for k in 0..size {
            let age = if k < adults { rng.range(19.0, 70.0) } else { rng.range(0.0, 15.0) };
            crate::demography::new_person(&mut w, h, None, age, &name);
        }
        made += size as u32;
        let coin = rng.range(8.0, 40.0) * w.day_wage();
        w.mint(Owner::Household(h), coin, Door::Mint);
        hhs.push(h);
    }
    // Friends among neighbours of the list (a few each).
    let n_p = w.persons.len();
    for p in 0..n_p {
        for _ in 0..3 {
            let q = (p + 1 + rng.index(40)) % n_p;
            let a = rng.range(0.2, 0.8);
            w.persons[p].befriend(PersonId(q as u32), a);
            w.persons[q].befriend(PersonId(p as u32), a);
        }
    }
    // ---- work: the founding plan scaled to the people.
    let state = Owner::State(town);
    let mut adults: Vec<PersonId> = w.persons.iter().filter(|p| p.age_on(0) >= ADULT_AGE && p.age_on(0) < 65.0).map(|p| p.id).collect();
    rng.shuffle(&mut adults);
    let (wf, wt) = w.work_hours();
    let shift = Terms::Standing { days: Terms::ALL_DAYS & !(1 << 6), from: (wf * SLOTS_PER_HOUR as f32).round() as u8, slots: ((wt - wf - 1.0).max(4.0) * SLOTS_PER_HOUR as f32).round() as u8 };
    let founding = w.codex.founding.clone();
    // Fields of one resource lie together, about where it was first found.
    let mut anchors: Vec<(ResourceId, (i32, i32))> = Vec::new();
    for (r, per_1000) in founding {
        if !w.codex.recipe_known(r) { continue; }
        let recipe = w.codex.recipe(r).clone();
        let mut stations = (per_1000 * spec.people as f32 / 1000.0).round() as i32;
        if stations <= 0 { continue; }
        let kind = recipe.building;
        let craft = recipe.labour.first().map(|(s, _)| *s).unwrap_or(w.codex.common);
        let owner_h = hhs[rng.index(hhs.len())];
        let fname = format!("{} works", w.codex.building(kind).name);
        let firm = crate::economy::found_firm(&mut w, &fname, FirmKind::Private, vec![(Owner::Household(owner_h), 1.0)], None);
        w.mint(Owner::Firm(firm), 20.0 * w.day_wage(), Door::Mint);
        while stations > 0 {
            let ground = w.codex.building(kind).class == BuildingClass::Ground;
            let rect = if ground {
                if ground_blocks.is_empty() { break; }
                let res = recipe.site.map(|(r, _)| r).unwrap_or_default();
                let at = match anchors.iter().find(|(x, _)| *x == res) { Some((_, a)) => *a, None => { let b = ground_blocks[rng.index(ground_blocks.len())]; anchors.push((res, (b.x, b.y))); (b.x, b.y) } };
                let i = (0..ground_blocks.len()).min_by_key(|i| (ground_blocks[*i].x - at.0).pow(2) + (ground_blocks[*i].y - at.1).pow(2)).unwrap_or(0);
                ground_blocks.remove(i)
            } else { match lots.pop() { Some(r) => r, None => break } };
            let p = add_lot(&mut w, rect, Owner::Household(owner_h));
            if let Some((res, _)) = recipe.site { w.parcels[p.ix()].resources.push(Deposit { res, amount: 1e6, cap: 1e6 }); }
            let Some(b) = w.add_building(kind, p, &format!("the {} {}", w.households[owner_h.ix()].name, w.codex.building(kind).name), 1) else { break };
            crate::economy::take_site(&mut w, firm, b);
            let n = (w.buildings[b.ix()].units.len() as i32).min(stations).max(1);
            if crate::economy::add_line(&mut w, firm, r, b, n as u16).is_err() { stations -= n; continue; }
            for _ in 0..n {
                let Some(person) = adults.pop() else { break };
                let wage = w.codex.base_wage * rng.range(1.0, 1.5);
                if crate::economy::engage(&mut w, firm, person, craft, shift, wage, false) {
                    if craft != w.codex.common { w.persons[person.ix()].skills.push((craft, 0.6)); }
                    w.persons[person.ix()].income.avg = wage * shift.hours_per_week() / DAYS_PER_WEEK as f32;
                }
            }
            stations -= n;
        }
    }
    // ---- dwellings
    let house = w.codex.landmarks.house;
    let n_d = ((hhs.len() as f32 * spec.dwellings_per_household).round() as usize).max(1);
    let n_let = (n_d as f32 * spec.landlord_share).round() as usize;
    let n_big = (n_let as f32 * spec.big_landlord).round() as usize;
    let mut order = hhs.clone();
    rng.shuffle(&mut order);
    let big = if n_big > 0 { Some(order[0]) } else { None };
    let mut small_landlords: Vec<HouseholdId> = order.iter().copied().skip(1).take((n_let / 3).max(1)).collect();
    if small_landlords.is_empty() { small_landlords.push(order[0]); }
    let mut owner_occupiers = order.iter().copied();
    let mut housed: Vec<HouseholdId> = Vec::new();
    let mut let_units: Vec<UnitId> = Vec::new();
    for i in 0..n_d {
        let Some(rect) = lots.pop() else { break };
        let owner = if i < n_big { big.unwrap_or(order[0]) } else if i < n_let { small_landlords[i % small_landlords.len()] } else {
            match owner_occupiers.by_ref().find(|h| !housed.contains(h)) { Some(h) => h, None => small_landlords[i % small_landlords.len()] }
        };
        let p = add_lot(&mut w, rect, Owner::Household(owner));
        let name = format!("the {} house", w.households[owner.ix()].name);
        let Some(b) = w.add_building(house, p, &name, 1) else { continue };
        let u = w.buildings[b.ix()].units[0];
        if i >= n_let && !housed.contains(&owner) && crate::housing::move_in(&mut w, owner, u, None) { housed.push(owner); } else { w.units[u.ix()].tenure = Tenure::Vacant; let_units.push(u); }
    }
    crate::housing::reckon_offers(&mut w); // the owners reckon their units and offer them
    for u in let_units {
        let Some(h) = hhs.iter().copied().find(|h| !housed.contains(h) && Some(*h) != big) else { break };
        let ask = w.units[u.ix()].ask.max(0.1);
        if crate::housing::move_in(&mut w, h, u, Some(ask)) { housed.push(h); }
    }
    for h in hhs.iter().copied() {
        if housed.contains(&h) { continue; }
        let host = housed[rng.index(housed.len().max(1)).min(housed.len().saturating_sub(1))];
        if host != h && crate::housing::take_in(&mut w, host, h) { housed.push(h); }
    }
    for h in &hhs { let home = w.home_place_of(*h).unwrap_or(heart); for m in w.households[h.ix()].members.clone() { w.set_loc(m, home); } }
    // ---- shielding works where what they shield lies, and those who keep them; stocks held against hazards.
    let mut t = Town { big_landlord: big, ..Default::default() };
    let mut upkeep = 0.0;
    if spec.shields != Shields::None {
        let types: Vec<(HazardId, BuildingTypeId, u16)> = w.codex.buildings.iter().filter(|b| b.class == BuildingClass::Infra && (spec.shields == Shields::All || w.codex.building_known(b.id)))
            .flat_map(|b| b.serves.iter().filter_map(move |e| match e { Effect::Shield { hazard, .. } => Some((*hazard, b.id, b.reach)), _ => None })).collect();
        // What each hazard would cost the town's households a year, by their own reckoning (`exposure`), and the
        // part of a year a work must spare to pay its keep: the town builds only what it reckons pays.
        let year = DAYS_PER_YEAR as f32;
        let at_stake: Vec<f32> = (0..w.codex.hazards.len()).map(|i| { let hz = HazardId(i as u16); strike_rate(&w, hz) * year * hhs.iter().map(|h| exposure(&w, *h, hz)).sum::<f32>() }).collect();
        for (hz, kind, reach) in types {
            let def = w.codex.hazards[hz.ix()].clone();
            let factor = w.codex.building(kind).serves.iter().find_map(|e| match e { Effect::Shield { hazard, factor } if *hazard == hz => Some(*factor), _ => None }).unwrap_or(1.0);
            // What lies exposed to it, by weight.
            let mut points: Vec<((i32, i32), f32)> = Vec::new();
            match def.kind {
                HazardKind::Blight => for p in &w.parcels { if p.building.is_some() && p.resources.iter().any(|d| def.strikes.contains(&d.res)) { points.push((p.door, 1.0)); } },
                HazardKind::Inundation => for b in w.buildings.iter().filter(|b| b.standing) { let pos = w.places[b.place.ix()].pos; if w.map.height_at(pos.0, pos.1) < def.below { points.push((pos, 1.0)); } },
                _ => for h in &hhs { if let Some(pl) = w.home_place_of(*h) { points.push((w.places[pl.ix()].pos, w.households[h.ix()].members.len() as f32)); } },
            }
            let total: f32 = points.iter().map(|(_, x)| x).sum();
            if total <= 0.0 { continue; }
            for _ in 0..8 {
                // The town's empty lot that would cover the most of what is still uncovered.
                let r2 = (reach as i32).pow(2);
                let gain = |l: &Rect| -> f32 { if reach == 0 { return points.iter().map(|(_, x)| x).sum(); } let (cx, cy) = (l.x + 1, l.y + 1); points.iter().filter(|((x, y), _)| (x - cx).pow(2) + (y - cy).pow(2) <= r2).map(|(_, x)| x).sum() };
                let best = (0..lots.len()).map(|i| (gain(&lots[i]), i)).max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
                let Some((g, i)) = best else { break };
                if g < 0.08 * total { break; }
                let spared = at_stake[hz.ix()] * g / total * (1.0 - factor);
                let full = w.codex.build_cost(kind) * 0.9; // a 3x3 lot; costs are per 10 tiles
                let keep = full * w.codex.building(kind).upkeep + full / 20.0;
                if spared < keep { break; }
                let l = lots.remove(i);
                let p = add_lot(&mut w, Rect::new(l.x, l.y, 3, 3), state);
                let name = format!("the {}", w.codex.building(kind).name);
                if let Some(b) = w.add_building(kind, p, &name, 1) { t.works.push((hz, b)); upkeep += crate::housing::upkeep_cost(&w, b).coins; }
                let (cx, cy) = (l.x + 1, l.y + 1);
                if reach == 0 { points.clear(); } else { points.retain(|((x, y), _)| (x - cx).pow(2) + (y - cy).pow(2) > r2); }
                if points.is_empty() { break; }
            }
        }
        let def = AgencyDef { name: "The Keepers of the Works".into(), tasks: vec![Task::Upkeep { works: Vec::new() }], budget: upkeep * 1.5, staff: 4, wage: 0.0, head: String::new(), eligibility: "is_adult".into() };
        let keepers = found_agency(&mut w, town, &def, None);
        t.keepers = Some(keepers);
        // A stock of each thing that blunts a hazard, enough for everyone, where what it spares is worth what it
        // costs to hold.
        let people = w.persons.len() as f32;
        for g in 0..w.codex.goods.len() {
            let d = &w.codex.goods[g];
            let spared: f32 = d.effects.iter().map(|e| match e { Effect::Shield { hazard, factor } => at_stake.get(hazard.ix()).copied().unwrap_or(0.0) * (1.0 - factor), _ => 0.0 }).sum();
            let hold = people * d.base_price * (d.perish * year + 0.1).min(1.0);
            if spared > hold && spared > 0.0 { crate::economy::give_firm_stock(&mut w, keepers, GoodId(g as u16), people); }
        }
    }
    // ---- the rest of the land is the town's, to sell to whoever would build.
    while let Some(r) = lots.pop() { add_lot(&mut w, r, state); }
    while let Some(r) = ground_blocks.pop() { add_lot(&mut w, r, state); }
    let watch_n = (spec.people as f32 / 1000.0 * spec.watch_per_1000).round() as u32;
    if watch_n > 0 {
        let def = AgencyDef { name: "The Watch".into(), tasks: vec![Task::Enforce { fine_share: 0.0, bounty: 0.0, quota_per_week: 0.0, quota_penalty: 0.0, posts: "true".into(), shift: Shift::Day, mandate: Vec::new(), armed: true }], budget: 0.0, staff: watch_n, wage: 0.0, head: String::new(), eligibility: "is_adult".into() };
        let f = found_agency(&mut w, town, &def, None);
        let mut taken = 0;
        let (common, wage) = (w.codex.common, w.codex.base_wage);
        while taken < watch_n { let Some(p) = adults.pop() else { break }; if crate::economy::engage(&mut w, f, p, common, shift, wage, false) { taken += 1; } }
        w.firms[f.ix()].wanted.clear();
        t.watch = Some(f);
    }
    let treasury = 200.0 * w.day_wage() + upkeep * 60.0;
    w.mint(state, treasury, Door::Mint);
    w.flows = Flows::default();
    w.reindex();
    rebuild_reach(&mut w);
    crate::stats::refresh(&mut w);
    (w, t)
}

/// What the town's people earn a year at their engagements: the yardstick hazard losses are measured against.
pub fn yearly_product(w: &World) -> f32 {
    w.persons.iter().filter(|p| p.present).flat_map(|p| p.jobs.iter()).map(|e| e.wage * e.terms.hours_per_week() / DAYS_PER_WEEK as f32).sum::<f32>() * DAYS_PER_YEAR as f32
}

/// A day of the neighbouring modules' parts, played by stand-ins: wages paid (times `income` of what the
/// engagement says) from the firm's till, refilled from outside; a day's living bought from outside; every gig on
/// today's board taken and worked by someone with time; materials for every site and every repair wanted sold to
/// whoever pays for it; health kept up. Walks people, households and buildings once.
pub fn stand_in(w: &mut World, income: f32) {
    let day = w.day();
    // Wages.
    for p in 0..w.persons.len() {
        if !w.persons[p].present { continue; }
        let jobs = w.persons[p].jobs.clone();
        for e in jobs {
            if e.wage <= 0.0 { continue; }
            let pay = e.wage * e.terms.hours_per_week() / DAYS_PER_WEEK as f32 * income;
            w.mint(Owner::Firm(e.firm), pay, Door::Trade);
            crate::law::pay_income(w, Owner::Firm(e.firm), PersonId(p as u32), pay, IncomeKind::Wage);
        }
        let health = crate::life::want_now(w, PersonId(p as u32), Want::Health);
        if health < 75.0 { crate::life::add_want(w, PersonId(p as u32), Want::Health, 80.0 - health); }
    }
    // A day's living, bought from outside.
    let living = 0.12 * w.day_wage();
    for h in 0..w.households.len() {
        let n = w.households[h].members.len() as f32;
        if n <= 0.0 { continue; }
        w.sink(Owner::Household(HouseholdId(h as u32)), living * n, Door::Trade);
    }
    // Gigs: taken by those with no engagement first.
    let mut idle: Vec<PersonId> = w.persons.iter().filter(|p| p.present && p.jobs.is_empty() && p.age_on(day) >= ADULT_AGE).map(|p| p.id).collect();
    if idle.is_empty() { idle = w.persons.iter().filter(|p| p.present && p.age_on(day) >= ADULT_AGE).map(|p| p.id).collect(); }
    let gigs: Vec<(GigId, u8)> = w.gigs.iter().filter(|g| g.day == day && g.taker.is_none()).map(|g| (g.id, g.slots)).collect();
    for (k, (g, slots)) in gigs.into_iter().enumerate() {
        if idle.is_empty() { break; }
        let p = idle[k % idle.len()];
        if crate::economy::take_gig(w, p, g) { crate::economy::gig_done(w, p, g, slots as u32); }
    }
    w.gigs.retain(|g| g.day > day);
    // Materials, from the traders, at base prices.
    let sites: Vec<(Owner, Vec<(GoodId, f32)>)> = w.housing.sites.iter().map(|s| (s.payer, s.materials_left.clone())).collect();
    for (payer, mats) in sites { sell(w, payer, &mats); }
    for b in 0..w.buildings.len() {
        if !w.buildings[b].standing || w.buildings[b].condition >= 0.98 { continue; }
        let bid = BuildingId(b as u32);
        let payer = match w.buildings[b].owner { Owner::State(_) => keeper_of(w, bid).map(Owner::Firm), o => Some(o) };
        let Some(payer) = payer else { continue };
        let up = crate::housing::upkeep_cost(w, bid);
        let wear = crate::housing::daily_wear(w, bid).max(1e-6);
        let days = (1.0 - w.buildings[b].condition) / wear;
        let mats: Vec<(GoodId, f32)> = up.materials.iter().map(|(g, q)| (*g, q * days)).collect();
        sell(w, payer, &mats);
    }
}

/// Sell goods from outside into a payer's stock, at base prices, as far as it can pay.
fn sell(w: &mut World, payer: Owner, mats: &[(GoodId, f32)]) {
    for (g, q) in mats {
        let have = match payer { Owner::Household(h) => w.households[h.ix()].has(*g), Owner::Firm(f) => w.firms[f.ix()].has(*g), _ => 0.0 };
        let want = (q - have).max(0.0);
        if want <= 0.0 { continue; }
        let price = w.codex.good(*g).base_price.max(0.01);
        let can = (w.purse(payer) * 0.5 / price).min(want);
        if can <= 0.0 { continue; }
        w.sink(payer, can * price, Door::Trade);
        match payer { Owner::Household(h) => crate::economy::give_stock(w, h, *g, can), Owner::Firm(f) => crate::economy::give_firm_stock(w, f, *g, can), _ => {} }
    }
}

/// One day in the synthetic town: the morning routines of `public` and `housing`, the stand-ins' day (at `income`
/// times the wages engaged for), the night routines, the day recorded.
pub fn day(w: &mut World, income: f32) {
    w.rng = Rng::for_slot(w.luck, w.slot);
    let d = w.day();
    if w.day_begun != d {
        w.day_begun = d;
        crate::stats::refresh(w);
        start_of_day(w);
        crate::housing::start_of_day(w);
    }
    stand_in(w, income);
    crate::housing::end_of_day(w);
    end_of_day(w);
    crate::stats::end_of_day(w);
    w.slot = (d as u32 + 1) * SLOTS_PER_DAY + FOUNDING_SLOT % SLOTS_PER_DAY;
}

/// The keeper of a work: the agency that keeps it up, or the fund its subscribers pay into.
pub fn keeper_of(w: &World, b: BuildingId) -> Option<FirmId> {
    agencies::keeper_agency(w, b).or_else(|| w.public.fund_firms.iter().find(|(x, f)| *x == b && w.firms.get(f.ix()).is_some_and(|y| y.open)).map(|(_, f)| *f))
}

/// What hazards of each kind cost a synthetic town over some years, with and without shields.
#[derive(Clone, Debug, Default)]
pub struct Costs {
    pub years: u32,
    pub product: f32,
    /// Per hazard of the codex: its kind, what it did, and what keeping the works that shield it cost a year
    /// (upkeep, and building spread over twenty years).
    pub hazards: Vec<(HazardId, HazardKind, Harm, f32)>,
    /// Coin-equivalent harm felt by the townspeople, all hazards together, and their income over the same years.
    pub felt: f32,
    pub income: f32,
}

/// Run a synthetic town's hazards for so many years (each year begun from the town as founded, so that harm does
/// not compound): only `public`'s mornings and nights, with health kept up. Returns what each hazard did.
pub fn hazard_costs(codex: &Codex, seed: u64, people: u32, years: u32, shields: Shields) -> Costs {
    let mut spec = Spec::new(seed, people);
    spec.shields = shields;
    let (base, t) = town(codex.clone(), &spec);
    let nh = base.codex.hazards.len();
    let mut total = vec![Harm::default(); nh];
    let (mut felt, mut income) = (0.0f32, 0.0f32);
    for y in 0..years {
        let mut w = base.clone();
        w.slot = FOUNDING_SLOT + y * DAYS_PER_YEAR * SLOTS_PER_DAY;
        w.day_begun = w.day() - 1;
        for _ in 0..DAYS_PER_YEAR {
            w.rng = Rng::for_slot(w.luck, w.slot);
            for p in 0..w.persons.len() {
                if !w.persons[p].present { continue; }
                let health = crate::life::want_now(&w, PersonId(p as u32), Want::Health);
                if health < 75.0 { crate::life::add_want(&mut w, PersonId(p as u32), Want::Health, 80.0 - health); }
            }
            start_of_day(&mut w);
            end_of_day(&mut w);
            for p in w.persons.iter_mut().filter(|p| p.present) { felt += p.felt.stricken; p.felt.stricken = 0.0; income += p.income.avg; }
            w.slot += SLOTS_PER_DAY;
        }
        for (i, h) in w.public.harm.iter().enumerate() { total[i].add(h); }
    }
    let hazards = (0..nh).map(|i| {
        let hz = HazardId(i as u16);
        let mut cost: f32 = t.works.iter().filter(|(h, _)| *h == hz).map(|(_, b)| { let c = crate::housing::upkeep_cost(&base, *b).coins * DAYS_PER_YEAR as f32; c + base.buildings[b.ix()].value / 20.0 }).sum();
        // Stocks held against it: what perishes of them in a year, and the coin they tie up.
        if let Some(k) = t.keepers {
            for (g, d) in base.codex.goods.iter().enumerate() {
                if d.effects.iter().any(|e| matches!(e, Effect::Shield { hazard, .. } if *hazard == hz)) { cost += base.firms[k.ix()].stock[g] * d.base_price * (d.perish * DAYS_PER_YEAR as f32 + 0.1).min(1.0); }
            }
        }
        (hz, base.codex.hazards[i].kind, total[i], cost)
    }).collect();
    Costs { years, product: yearly_product(&base), hazards, felt, income }
}
