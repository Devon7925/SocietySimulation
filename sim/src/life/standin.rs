//! Stand-ins for the neighbouring modules, for `life`'s own test drivers, traces and timings while `economy`,
//! `housing` and `worldgen` are being written. Nothing in a real game touches this: it is switched on only by
//! `LifeState::standin`, which only `town` sets.
//!
//! What they play:
//!  * **the market**: every firm sells what its lines make, at the codex's base price, from a stock that never runs
//!    out, whenever someone of its staff is at work there; services likewise at its venue. Coin moves for real
//!    (`World::transfer`), so purses empty and fill.
//!  * **work**: wages are paid as each stint ends (`law::pay_income`), from the firm's till; owners take a share of
//!    a full till each night; a few gigs are posted each morning; an idle hand who asks about is taken on where a
//!    firm still wants hands.
//!  * **housing**: a household without a roof takes an empty dwelling it can afford, else a room for the night,
//!    else asks kin and friends to take it in. Rooms by the night are given up each morning.
//!  * **worldgen**: `town` founds a town on a generated codex from its founding plan - map, districts, buildings,
//!    firms with their lines and staff at hours their work keeps, households in owned, leased, shared, nightly and
//!    no housing, larders, kit and purses, friendships among neighbours and workmates.
use crate::codex::{BuildingClass, Codex, GoodClass, Venue};
use crate::economy::{self, Offer, Opening};
use crate::polity::{Actor, Office};
use crate::statute::{OfficeDef, Power, ProcedureDef, Proposer, Selection, Step};
use crate::types::*;

// ------------------------------------------------------------ the market

fn price_of(w: &World, f: FirmId, g: GoodId) -> f32 {
    w.firms.get(f.ix()).and_then(|x| x.price_of(g)).unwrap_or_else(|| w.codex.good(g).base_price).max(0.01)
}

pub fn offer(w: &World, p: PersonId, g: GoodId) -> Option<Offer> {
    let from = w.persons[p.ix()].loc;
    let sellers = w.life.index.sellers.get(g.ix())?;
    // Bounded by the sellers of one good. Those serving now first, then the nearest.
    sellers.iter().min_by_key(|(f, pl)| (!serving(w, *f, *pl), super::index::dist(w, from, *pl))).map(|(f, pl)| Offer { firm: *f, place: *pl, price: price_of(w, *f, g) })
}

pub fn offer_at(w: &World, p: PersonId, g: GoodId, at: BuildingTypeId) -> Option<Offer> {
    let from = w.home_of(p).unwrap_or(w.persons[p.ix()].loc);
    let sellers = w.life.index.sellers.get(g.ix())?;
    sellers.iter().filter(|(_, pl)| w.place_type(*pl) == Some(at)).min_by_key(|(_, pl)| super::index::dist(w, from, *pl)).map(|(f, pl)| Offer { firm: *f, place: *pl, price: price_of(w, *f, g) })
}

/// Is the firm selling at that place just now? A service, while its staff are there; goods, through the custom's
/// day (a shopkeeper minds the counter whoever is at the bench).
pub fn serving(w: &World, f: FirmId, place: PlaceId) -> bool {
    if f.ix() >= w.firms.len() { return false; }
    let services = w.life.index.serves.get(f.ix()).copied().unwrap_or(true);
    if !services { let h = w.hour(); return h >= w.rise_hour() + 1.0 && h < w.codex.culture.sup.max(w.rise_hour() + 10.0) + 3.0; }
    // Someone of theirs at work there (the first found will do).
    if w.place_building(place).is_none() { return true; }
    w.people_at(place).iter().any(|q| { let per = &w.persons[q.ix()]; matches!(per.activity, Activity::Work(i) if per.jobs.get(i as usize).is_some_and(|e| e.firm == f)) })
}

/// A room by the night is given up the morning after it was taken.
pub fn checkout(w: &mut World, p: PersonId) {
    let h = w.persons[p.ix()].household;
    if !matches!(w.households[h.ix()].housing, Housing::Nightly { .. }) { return; }
    let since = w.life.rooms.iter().find(|(x, _)| *x == h).map(|(_, s)| *s).unwrap_or(0);
    let rise = w.slot_at(w.rise_hour()) + 2 * SLOTS_PER_HOUR;
    // Not while one of them is still asleep in it.
    let asleep = w.households[h.ix()].members.iter().any(|m| matches!(w.persons[m.ix()].activity, Activity::Sleep | Activity::Practice(_)) && w.persons[m.ix()].until > w.slot && w.persons[m.ix()].travel.is_none() && *m != p);
    if w.slot >= rise && since < rise.saturating_sub(4 * SLOTS_PER_HOUR) && !asleep {
        crate::housing::vacate(w, h, "the night is over");
        w.life.rooms.retain(|(x, _)| *x != h);
    }
}

pub fn buy(w: &mut World, p: PersonId, f: FirmId, g: GoodId, qty: f32, max_price: f32) -> f32 {
    let price = price_of(w, f, g);
    let loc = w.persons[p.ix()].loc;
    if price > max_price || !serving(w, f, loc) { return 0.0; }
    let hh = w.persons[p.ix()].household;
    let q = qty.min(w.households[hh.ix()].money / price);
    if q <= 0.0 { return 0.0; }
    let paid = w.transfer(Owner::Household(hh), Owner::Firm(f), q * price);
    let q = paid / price;
    economy::take_firm_stock(w, f, g, q);
    economy::give_stock(w, hh, g, q);
    let fm = &mut w.firms[f.ix()];
    fm.today.revenue += paid;
    q
}

pub fn buy_service(w: &mut World, p: PersonId, f: FirmId, g: GoodId) -> bool {
    let price = price_of(w, f, g);
    let loc = w.persons[p.ix()].loc;
    if !serving(w, f, loc) { return false; }
    // So many can be served at once: a few for each station of the line that serves it.
    let stations: u16 = w.firms[f.ix()].lines.iter().filter(|l| w.codex.recipe(l.recipe).outputs.iter().any(|(x, _)| *x == g)).map(|l| l.stations).sum();
    if w.people_at(loc).len() > 8 * stations.max(1) as usize { return false; }
    let hh = w.persons[p.ix()].household;
    if w.households[hh.ix()].money < price { return false; }
    let paid = w.transfer(Owner::Household(hh), Owner::Firm(f), price);
    w.firms[f.ix()].today.revenue += paid;
    true
}

pub fn steal(w: &mut World, p: PersonId, f: FirmId, g: GoodId, q: f32) -> f32 {
    let hh = w.persons[p.ix()].household;
    economy::take_firm_stock(w, f, g, q);
    economy::give_stock(w, hh, g, q);
    q
}

/// A stint has ended: the firm pays for it at once (the stand-in for the day's payroll).
pub fn pay_stint(w: &mut World, p: PersonId, job: u8, slots: u32) {
    let Some(e) = w.persons[p.ix()].jobs.get(job as usize).copied() else { return };
    if e.owner || e.wage <= 0.0 { return; }
    let due = e.wage * slots as f32 / SLOTS_PER_HOUR as f32;
    let paid = crate::law::pay_income(w, Owner::Firm(e.firm), p, due, IncomeKind::Wage);
    if let Some(f) = w.firms.get_mut(e.firm.ix()) { f.today.wages += paid; }
}

pub fn best_gig(w: &World, p: PersonId) -> Option<GigId> {
    let slot = w.slot;
    let day = w.day();
    let from = w.persons[p.ix()].loc;
    // Bounded by the day's postings.
    w.gigs.iter().filter(|g| g.taker.is_none() && g.day == day && (g.from as u32 + g.slots as u32) > slot % SLOTS_PER_DAY + 2 && w.skill_of(p, g.skill) > 0.2)
        .filter(|g| !w.persons[p.ix()].jobs.iter().any(|e| e.terms.stint_at(day, g.from as u32).is_some()))
        .max_by(|a, b| (a.pay / (30.0 + super::index::dist(w, from, a.place) as f32)).total_cmp(&(b.pay / (30.0 + super::index::dist(w, from, b.place) as f32))))
        .map(|g| g.id)
}

pub fn best_opening(w: &World, p: PersonId) -> Option<Opening> {
    let day = w.day();
    let per = &w.persons[p.ix()];
    // Bounded by the firms (asked at most once a day, by those looking).
    for f in w.firms.iter().filter(|f| f.open && !f.is_agency()) {
        for (s, n) in &f.wanted {
            if *n == 0 || w.skill_of(p, *s) < 0.1 { continue; }
            let (a, b) = w.work_hours();
            let terms = Terms::Standing { days: workdays(&w.codex), from: (a * 4.0) as u8, slots: ((b - a) * 4.0) as u8 };
            if per.jobs.iter().any(|e| e.terms.clashes(&terms, day)) { continue; }
            return Some(Opening { firm: f.id, skill: *s, terms, wage: f.wage_of(*s).unwrap_or(w.codex.base_wage) });
        }
    }
    None
}

pub fn apply_for(w: &mut World, p: PersonId, o: &Opening) -> bool {
    if !economy::engage(w, o.firm, p, o.skill, o.terms, o.wage, false) { return false; }
    if let Some(e) = w.firms[o.firm.ix()].wanted.iter_mut().find(|(s, _)| *s == o.skill) { e.1 = e.1.saturating_sub(1); }
    true
}

/// A household looks for a roof: an empty dwelling it can afford for a fortnight, a room for the night, or kin and
/// friends who will have it.
pub fn seek(w: &mut World, h: HouseholdId) -> bool {
    let money = w.households[h.ix()].money;
    let n = w.households[h.ix()].members.len().max(1) as f32;
    // A handful of what is to let.
    let mut pick = None;
    for &u in w.housing.to_let.iter().take(12) {
        let unit = &w.units[u.ix()];
        if unit.kind != UnitKind::Dwelling || unit.tenure != Tenure::Vacant { continue; }
        let ask = unit.ask.max(w.codex.base_wage * 0.8);
        if money >= ask * 14.0 { pick = Some((u, ask)); break; }
    }
    if let Some((u, ask)) = pick { return crate::housing::move_in(w, h, u, Some(ask)); }
    // A room for the night.
    let rooms: Vec<UnitId> = w.units.iter().filter(|u| u.kind == UnitKind::Room && u.tenure == Tenure::Nightly).map(|u| u.id).take(64).collect();
    let price = w.codex.base_wage * 1.5 * n.sqrt();
    if money >= price * 2.0 {
        for u in rooms {
            if w.housing.rooms_taken.iter().any(|(r, _)| *r == u) { continue; }
            if crate::housing::take_room(w, h, u) {
                let slot = w.slot;
                w.life.rooms.retain(|(x, _)| *x != h);
                w.life.rooms.push((h, slot));
                // The keeper is paid for the night.
                if let Some(f) = w.buildings[w.units[u.ix()].building.ix()].firms.first().copied() { w.transfer(Owner::Household(h), Owner::Firm(f), price); }
                return true;
            }
        }
    }
    // Kin and friends.
    let Some(head) = w.head_of(h) else { return false };
    let per = &w.persons[head.ix()];
    let mut asks: Vec<PersonId> = [per.mother, per.father].into_iter().flatten().chain(per.children.iter().copied()).collect();
    let mut fr = per.friends.clone();
    fr.sort_by(|a, b| b.affinity.total_cmp(&a.affinity));
    asks.extend(fr.iter().take(5).map(|f| f.id));
    for k in asks {
        let Some(o) = w.persons.get(k.ix()) else { continue };
        if !o.present || o.household == h { continue; }
        let host = o.household;
        if !matches!(w.households[host.ix()].housing, Housing::Unit { .. }) { continue; }
        let care = crate::decide::regard(w, k, head);
        let crowd = w.home_unit_of(host).map(|u| crate::housing::crowding(w, u)).unwrap_or(9.0);
        if care > 0.25 + 0.2 * crowd && crate::housing::take_in(w, host, h) { return true; }
    }
    false
}

/// Morning: rooms by the night are given up; a few gigs are posted for the day.
pub fn morning(w: &mut World) {
    // (Rooms by the night are given up when their lodgers rise: `checkout`.)
    let day = w.day();
    let n = (w.persons.len() / 60).max(1);
    let firms: Vec<FirmId> = w.firms.iter().filter(|f| f.open && !f.sites.is_empty() && !f.is_agency()).map(|f| f.id).collect();
    if firms.is_empty() { return; }
    let (a, _) = w.work_hours();
    for _ in 0..n {
        let f = firms[w.rng.index(firms.len())];
        let site = w.firms[f.ix()].sites[0];
        let place = w.buildings[site.ix()].place;
        let from = ((a + w.rng.range(0.0, 4.0)) * 4.0) as u8;
        let pay = w.codex.base_wage * 4.0 * 1.2;
        let common = w.codex.common;
        economy::post_gig(w, Owner::Firm(f), place, common, day, from, 16, pay);
    }
}

/// Night: owners take a share of a full till.
pub fn night(w: &mut World) {
    let reserve = w.codex.base_wage * 150.0;
    for i in 0..w.firms.len() {
        let f = &w.firms[i];
        if !f.open || f.cash <= reserve { continue; }
        let Some(&(Owner::Household(h), _)) = f.shares.first() else { continue };
        let Some(head) = w.head_of(h) else { continue };
        let take = (f.cash - reserve) * 0.4;
        crate::law::pay_income(w, Owner::Firm(FirmId(i as u32)), head, take, IncomeKind::Profit);
    }
}

fn workdays(c: &Codex) -> u8 { (0..7u8).filter(|d| !c.culture.rest_days.contains(d)).fold(0u8, |m, d| m | (1 << d)) }

// ------------------------------------------------------------ the town

/// A lot to be laid out: what will stand on it.
struct Lot { kind: BuildingTypeId, size: (i32, i32), name: String }

/// Lays lots out in blocks between roads, outward from the centre.
struct Layout { block: i32, side: i32, blocks: Vec<(i32, i32)>, cur: usize, x: i32, y: i32, row: i32 }
impl Layout {
    fn new(side: i32) -> Layout {
        let block = 20;
        let n = side / block;
        let mut blocks: Vec<(i32, i32)> = (0..n).flat_map(|by| (0..n).map(move |bx| (bx * block, by * block))).collect();
        let c = side / 2;
        blocks.sort_by_key(|(x, y)| ((x + block / 2 - c).pow(2) + (y + block / 2 - c).pow(2), *y, *x));
        let (x, y) = blocks.first().map(|b| (b.0 + 2, b.1 + 2)).unwrap_or((2, 2));
        Layout { block, side, blocks, cur: 0, x, y, row: 0 }
    }
    /// The next free rectangle of this size, or None if the map is full.
    fn place(&mut self, size: (i32, i32)) -> Option<Rect> {
        let (w, h) = (size.0.clamp(2, self.block - 4), size.1.clamp(2, self.block - 4));
        loop {
            let (bx, by) = *self.blocks.get(self.cur)?;
            if self.x + w > bx + self.block - 1 { self.x = bx + 2; self.y += self.row + 1; self.row = 0; }
            if self.y + h > by + self.block - 1 {
                self.cur += 1;
                let (nx, ny) = *self.blocks.get(self.cur)?;
                self.x = nx + 2; self.y = ny + 2; self.row = 0;
                continue;
            }
            let r = Rect::new(self.x, self.y, w, h);
            self.x += w + 1;
            self.row = self.row.max(h);
            let _ = self.side;
            return Some(r);
        }
    }
}

/// Found a town of about `population` people on the codex generated from `seed`, with the stand-in neighbours
/// switched on. Deterministic in its arguments. Passes `testkit::check`.
pub fn town(seed: u64, population: u32) -> World {
    let codex = crate::codex::gen::generate(seed, Default::default());
    found(codex, seed, population)
}

/// As `town`, on a given codex.
pub fn found(codex: Codex, seed: u64, population: u32) -> World {
    let mut w = World::new(codex, seed);
    w.life.standin = true;
    w.settings.population = population;
    let pop = population.max(20) as f32;
    let k = pop / 1000.0;

    // ---- the polity: the town, four districts, the Sovereign.
    let town_name = { let s = crate::demography::family_name(&mut w); format!("{s}") };
    w.town_name = town_name.clone();
    let proc_ = ProcedureDef { constitutional: false, proposers: vec![Proposer::Office { name: "Sovereign".into() }], steps: vec![Step::Assent { office: "Sovereign".into() }], veto: None, matters: Vec::new() };
    let town = w.polity.add_jurisdiction(&town_name, None);
    w.polity.jurisdictions[town.ix()].procedure = proc_.clone();
    w.polity.jurisdictions[town.ix()].amend = ProcedureDef { constitutional: true, ..proc_ };
    w.polity.jurisdictions[town.ix()].treasury = 50.0 * pop;
    w.polity.offices.push(Office {
        id: OfficeId(0), jur: town,
        def: OfficeDef { name: "Sovereign".into(), powers: vec![Power::Decree, Power::Command, Power::Pardon, Power::Judge, Power::Appoint], selection: Selection::Fixed, term_days: 0, term_limit: 0, salary: 0.0, eligibility: "is_adult".into(), holder: "player".into(), removal: Vec::new(), removal_by: Vec::new(), may_dissolve: Vec::new(), decree_matters: Vec::new(), regent: String::new(), serves_with: String::new() },
        holder: Some(Actor::Player), since_day: 0, term_ends: None, abolished: false, created_by: None, served: vec![(Actor::Player, 1)],
    });
    let quarters = ["Upper", "Eastern", "Lower", "Western"];
    let districts: Vec<JurId> = quarters.iter().map(|q| w.polity.add_jurisdiction(&format!("{q} {town_name}"), Some(town))).collect();

    // ---- what is to be built: the founding plan's stations, in buildings of the types their recipes need.
    let c = w.codex.clone();
    let mut lots: Vec<(Lot, Option<(crate::codex::RecipeId, f32)>)> = Vec::new();
    for (r, per1000) in &c.founding {
        if !c.recipe_known(*r) { continue; }
        let rec = c.recipe(*r);
        let bt = c.building(rec.building);
        let stations = per1000 * k;
        if stations < 0.05 { continue; }
        // A building holds a few stations; more stations, more buildings (each its own firm).
        let per_building = if bt.class == BuildingClass::Ground { 3.0 } else { 5.0 };
        let n = (stations / per_building).ceil().max(1.0) as usize;
        for _ in 0..n { lots.push((Lot { kind: rec.building, size: bt.min_size.into_ints(), name: String::new() }, Some((*r, (stations / n as f32).max(0.5))))); }
    }
    for lm in [c.landmarks.hall, c.landmarks.watch_house, c.landmarks.school, c.landmarks.market, c.landmarks.green] {
        if c.building_known(lm) && !lots.iter().any(|(l, _)| l.kind == lm) { lots.push((Lot { kind: lm, size: c.building(lm).min_size.into_ints(), name: String::new() }, None)); }
    }
    // Homes: houses of the landmark type for most, some larger dwellings with several units to let.
    let households_wanted = (pop / 3.2).ceil() as usize;
    let house = c.landmarks.house;
    let multi = c.buildings.iter().filter(|b| b.class == BuildingClass::Dwelling && c.building_known(b.id) && b.units_per_10 > 1.0).map(|b| b.id).next();
    let n_multi = if multi.is_some() { households_wanted / 12 } else { 0 };
    for _ in 0..(households_wanted - n_multi * 3).max(1) + households_wanted / 20 { lots.push((Lot { kind: house, size: c.building(house).min_size.into_ints(), name: String::new() }, None)); }
    if let Some(m) = multi { for _ in 0..n_multi { lots.push((Lot { kind: m, size: c.building(m).min_size.into_ints(), name: String::new() }, None)); } }
    // Mix homes among the workplaces (so that some live near their work and some far), fields to the outside.
    w.rng.shuffle(&mut lots);
    lots.sort_by_key(|(l, _)| c.building(l.kind).class == BuildingClass::Ground);

    // ---- the map.
    let area: i32 = lots.iter().map(|(l, _)| (l.size.0.clamp(2, 16) + 1) * (l.size.1.clamp(2, 16) + 1)).sum();
    let side = ((130.0 * k.sqrt()) as i32).max(((area as f32 * 2.2).sqrt() * 1.25) as i32).max(60);
    let side = (side / 20 + 1) * 20;
    w.map = Map::blank(side, side);
    let centre = side / 2;
    for i in 0..=side / 20 {
        let v = i * 20;
        let q = (220 - ((v - centre).abs() * 2).min(150)) as u8;
        w.map.lay_road((0, v.min(side - 1)), (side - 1, v.min(side - 1)), q);
        w.map.lay_road((v.min(side - 1), 0), (v.min(side - 1), side - 1), q);
    }
    w.map.centre = (centre, centre);
    let quarter = |x: i32, y: i32| -> usize { match (x >= centre, y >= centre) { (false, false) => 0, (true, false) => 1, (true, true) => 2, (false, true) => 3 } };
    let heart = w.add_place(PlaceKind::Square, &format!("the {} Cross", town_name), (centre, centre), Rect::new(centre - 2, centre - 2, 4, 4), districts[0], true, true);
    w.map.heart = heart;
    for (i, d) in districts.iter().enumerate() {
        let (x, y) = [(centre - side / 4, centre - side / 4), (centre + side / 4, centre - side / 4), (centre + side / 4, centre + side / 4), (centre - side / 4, centre + side / 4)][i];
        let st = w.add_place(PlaceKind::Street, &format!("the streets of {}", w.polity.jur_name(*d)), (x, y), Rect::new(x - 5, y - 5, 10, 10), *d, true, true);
        w.map.streets.push((*d, st));
    }
    let gate = w.add_place(PlaceKind::Gate, "the Gate", (0, centre), Rect::new(0, centre, 1, 1), districts[3], true, true);
    w.map.gates.push(gate);
    // A green on each side of the town, and the wilds beyond.
    let green_name = c.building(c.landmarks.green).name.clone();
    for (i, (x, y)) in [(centre - 12, centre + 9), (centre + 11, centre - 13)].into_iter().enumerate() {
        w.add_place(PlaceKind::Green, &format!("the {} {green_name}", ["north", "south"][i]), (x, y), Rect::new(x, y, 3, 3), districts[quarter(x, y)], true, true);
    }
    for (i, res) in c.resources.iter().enumerate().take(4) {
        let (x, y) = [(2, 2), (side - 3, 2), (side - 3, side - 3), (2, side - 3)][i % 4];
        w.add_place(PlaceKind::Wilds, &format!("the {} wilds", res.name), (x, y), Rect::new(x, y, 2, 2), districts[quarter(x, y)], true, true);
    }

    // ---- households first (land is given to them), then lots, buildings, firms.
    let mut layout = Layout::new(side);
    let mut built: Vec<(BuildingId, Option<(crate::codex::RecipeId, f32)>)> = Vec::new();
    for (lot, line) in lots {
        let Some(rect) = layout.place(lot.size) else { break };
        let d = districts[quarter(rect.x, rect.y)];
        let parcel = w.add_parcel(rect, d, Owner::State(town));
        w.parcels[parcel.ix()].door = (rect.x + rect.w / 2, rect.y + rect.h);
        w.parcels[parcel.ix()].land_value = rect.area() as f32 * c.base_wage;
        if let Some((r, _)) = line { if let Some((res, _)) = c.recipe(r).site { w.parcels[parcel.ix()].resources.push(Deposit { res, amount: 1e6, cap: 1e6 }); } }
        let tname = c.building(lot.kind).name.clone();
        let name = if lot.name.is_empty() { format!("{} {}", crate::demography::family_name(&mut w), tname) } else { lot.name };
        if let Some(b) = w.add_building(lot.kind, parcel, &name, 1) { built.push((b, line)); }
    }

    // ---- people and households.
    let mut households: Vec<HouseholdId> = Vec::new();
    let mut people = 0u32;
    while people < population.max(20) {
        let surname = crate::demography::family_name(&mut w);
        let h = crate::demography::new_household(&mut w, &surname);
        households.push(h);
        let r = w.rng.f32();
        let add = |w: &mut World, age: f32, sex: Option<Sex>| -> PersonId { crate::demography::new_person(w, h, sex, age, &surname) };
        if r < 0.22 {
            { let age = w.rng.range(17.0, 70.0); add(&mut w, age, None) };
            people += 1;
        } else if r < 0.40 {
            let a = { let age = w.rng.range(20.0, 70.0); add(&mut w, age, Some(Sex::Female)) };
            let b = { let age = w.rng.range(20.0, 70.0); add(&mut w, age, Some(Sex::Male)) };
            w.persons[a.ix()].spouse = Some(b);
            w.persons[b.ix()].spouse = Some(a);
            people += 2;
        } else if r < 0.90 {
            let ma = w.rng.range(24.0, 44.0);
            let a = add(&mut w, ma, Some(Sex::Female));
            let b = { let age = ma + w.rng.range(-3.0, 6.0); add(&mut w, age, Some(Sex::Male)) };
            w.persons[a.ix()].spouse = Some(b);
            w.persons[b.ix()].spouse = Some(a);
            let kids = w.rng.int(1, 4);
            for _ in 0..kids {
                let age = (ma - 18.0) * w.rng.f32();
                let kid = add(&mut w, age.max(0.5), None);
                w.persons[kid.ix()].mother = Some(a);
                w.persons[kid.ix()].father = Some(b);
                w.persons[a.ix()].children.push(kid);
                w.persons[b.ix()].children.push(kid);
                let t = crate::demography::inherit_taste(&mut w, a, Some(b));
                w.persons[kid.ix()].taste = t;
            }
            people += 2 + kids as u32;
        } else {
            let e = { let age = w.rng.range(62.0, 80.0); add(&mut w, age, None) };
            let a = { let age = w.rng.range(25.0, 45.0); add(&mut w, age, None) };
            w.persons[a.ix()].mother = Some(e);
            w.persons[e.ix()].children.push(a);
            people += 2;
        }
        // A household shares a table: tastes drawn together.
        let members = w.households[h.ix()].members.clone();
        if let Some(&first) = members.first() {
            let base = w.persons[first.ix()].taste;
            for m in members.iter().skip(1) {
                let t = &mut w.persons[m.ix()].taste;
                for d in 0..TASTE_DIMS { t[d] = 0.6 * base[d] + 0.4 * t[d]; }
            }
        }
    }

    // ---- housing: most own a house, some lease units in the larger dwellings, a few are guests, lodge or sleep rough.
    let mut houses: Vec<UnitId> = Vec::new();
    let mut flats: Vec<UnitId> = Vec::new();
    let mut multi_buildings: Vec<BuildingId> = Vec::new();
    let mut rooms: Vec<UnitId> = Vec::new();
    for (b, _) in &built {
        let bt = c.building(w.buildings[b.ix()].kind);
        match bt.class {
            BuildingClass::Dwelling if w.buildings[b.ix()].units.len() == 1 => houses.push(w.buildings[b.ix()].units[0]),
            BuildingClass::Dwelling => { multi_buildings.push(*b); flats.extend(w.buildings[b.ix()].units.iter().copied()); }
            BuildingClass::Lodging => rooms.extend(w.buildings[b.ix()].units.iter().copied()),
            _ => {}
        }
    }
    for u in &rooms { w.units[u.ix()].tenure = Tenure::Nightly; }
    let n = households.len();
    let (mut hi, mut fi) = (0usize, 0usize);
    let mut rough_or_guest: Vec<HouseholdId> = Vec::new();
    for (i, h) in households.iter().enumerate() {
        let roll = (i * 7919 % 100) as f32 / 100.0;
        let give = |w: &mut World, u: UnitId, h: HouseholdId| {
            let b = w.units[u.ix()].building;
            let parcel = w.buildings[b.ix()].parcel;
            w.set_parcel_owner(parcel, Owner::Household(h));
            w.set_building_owner(b, Owner::Household(h));
            for uu in w.buildings[b.ix()].units.clone() { w.units[uu.ix()].tenure = Tenure::Held; }
            crate::housing::move_in(w, h, u, None);
        };
        if roll < 0.06 && n > 20 { rough_or_guest.push(*h); continue; }
        if roll < 0.30 && fi < flats.len() {
            let u = flats[fi];
            fi += 1;
            let rent = c.base_wage * w.rng.range(0.8, 1.6);
            crate::housing::move_in(&mut w, *h, u, Some(rent));
            continue;
        }
        if hi < houses.len() { give(&mut w, houses[hi], *h); hi += 1; continue; }
        if fi < flats.len() { let u = flats[fi]; fi += 1; crate::housing::move_in(&mut w, *h, u, Some(c.base_wage)); continue; }
        rough_or_guest.push(*h);
    }
    // Landlords: the larger dwellings belong to households who own a house.
    for (j, b) in multi_buildings.iter().enumerate() {
        let owners: Vec<HouseholdId> = households.iter().copied().filter(|h| matches!(w.households[h.ix()].housing, Housing::Unit { unit } if matches!(w.units[unit.ix()].tenure, Tenure::Held))).collect();
        if owners.is_empty() { break; }
        let o = owners[(j * 31) % owners.len()];
        let parcel = w.buildings[b.ix()].parcel;
        w.set_parcel_owner(parcel, Owner::Household(o));
        w.set_building_owner(*b, Owner::Household(o));
    }
    for u in houses.iter().skip(hi).chain(flats.iter().skip(fi)) {
        if w.units[u.ix()].tenure == Tenure::Vacant || matches!(w.units[u.ix()].tenure, Tenure::Held) && crate::housing::occupant(&w, *u).is_none() {
            w.units[u.ix()].tenure = Tenure::Vacant;
            w.units[u.ix()].ask = c.base_wage * 1.2;
            if !w.housing.to_let.contains(u) { w.housing.to_let.push(*u); }
        }
    }
    // The rest: guests of another household (the first third), a room by the night (some), the street.
    for (i, h) in rough_or_guest.iter().enumerate() {
        match i % 3 {
            0 => { let host = households[(i * 13 + 5) % n]; if host != *h && matches!(w.households[host.ix()].housing, Housing::Unit { .. }) { crate::housing::take_in(&mut w, host, *h); } }
            1 => if let Some(&u) = rooms.iter().find(|u| !w.housing.rooms_taken.iter().any(|(r, _)| r == *u)) { crate::housing::take_room(&mut w, *h, u); },
            _ => {}
        }
    }

    // ---- firms: one for each workplace, owned by a household, with its lines, stock, prices and wages.
    let mut firms: Vec<(FirmId, BuildingId, crate::codex::RecipeId, f32)> = Vec::new();
    let mut owner_pool: Vec<HouseholdId> = households.iter().copied().filter(|h| !w.adults_of(*h).is_empty()).collect();
    w.rng.shuffle(&mut owner_pool);
    let mut oi = 0;
    for (b, line) in &built {
        let Some((r, stations)) = line else {
            // Landmark halls belong to the town.
            let kind = w.buildings[b.ix()].kind;
            if c.building(kind).class != BuildingClass::Dwelling && c.building(kind).class != BuildingClass::Lodging {
                let parcel = w.buildings[b.ix()].parcel;
                w.set_parcel_owner(parcel, Owner::State(town));
                w.set_building_owner(*b, Owner::State(town));
            }
            continue;
        };
        let owner = owner_pool.get(oi % owner_pool.len().max(1)).copied();
        oi += 1;
        let name = format!("{}'s {}", w.households[owner.map(|h| h.ix()).unwrap_or(0)].name, c.building(w.buildings[b.ix()].kind).name);
        let shares = owner.map(|h| vec![(Owner::Household(h), 1.0)]).unwrap_or_default();
        let f = economy::found_firm(&mut w, &name, FirmKind::Private, shares, None);
        let parcel = w.buildings[b.ix()].parcel;
        w.set_parcel_owner(parcel, Owner::Firm(f));
        w.set_building_owner(*b, Owner::Firm(f));
        economy::take_site(&mut w, f, *b);
        let st = stations.ceil().max(1.0) as u16;
        if economy::add_line(&mut w, f, *r, *b, st).is_err() { continue; }
        let rec = c.recipe(*r);
        for (g, _) in &rec.outputs { economy::give_firm_stock(&mut w, f, *g, 1e5); w.firms[f.ix()].set_price(*g, c.good(*g).base_price.max(0.01)); }
        for (s, _) in &rec.labour { let wage = c.base_wage * if *s == c.common { 1.0 } else { 1.35 }; w.firms[f.ix()].set_wage(*s, wage); }
        w.mint(Owner::Firm(f), c.base_wage * 120.0 * st as f32, Door::Mint);
        firms.push((f, *b, *r, *stations));
    }

    // ---- engagements: each station a pair of hands for the hours its work keeps.
    let mut hands: Vec<PersonId> = w.persons.iter().filter(|p| { let a = p.age_on(0); (16.0..66.0).contains(&a) }).map(|p| p.id).collect();
    w.rng.shuffle(&mut hands);
    let rest_mask = workdays(&c);
    let (wf, wt) = w.work_hours();
    let day_terms = Terms::Standing { days: rest_mask, from: (wf * 4.0) as u8, slots: ((wt - wf) * 4.0).round() as u8 };
    let mut hi = 0usize;
    let idle_share = 0.08;
    let usable = ((hands.len() as f32) * (1.0 - idle_share)) as usize;
    for (f, _b, r, stations) in &firms {
        let rec = c.recipe(*r);
        let service = rec.outputs.first().map(|(g, _)| c.good(*g).class == GoodClass::Service).unwrap_or(false);
        // When the work is done: a service when its customers come (the hours of the practices that use it); else the working day.
        let shifts: Vec<Terms> = if service {
            let g = rec.outputs[0].0;
            let users: Vec<&crate::codex::Practice> = c.practices.iter().filter(|p| p.inputs.iter().any(|(x, _)| *x == g)).collect();
            let (from, to) = users.iter().fold((24.0f32, 0.0f32), |(a, b), p| (a.min(p.from_hour), b.max(if p.to_hour < p.from_hour { p.to_hour + 24.0 } else { p.to_hour })));
            let (from, to) = if users.is_empty() { (wf, wt) } else { (from - 0.25, to + 0.5) };
            // Open all hours by the practice: kept open from the custom's rising to late evening.
            let (from, to) = if to - from > 16.0 { (w.rise_hour(), 23.0) } else { (from, to) };
            let span = (to - from).clamp(4.0, 20.0);
            let open = if users.iter().any(|p| p.rest_day_only) { Terms::ALL_DAYS } else { Terms::ALL_DAYS };
            if span > 10.0 {
                let half = span / 2.0;
                vec![Terms::Standing { days: open, from: (from * 4.0) as u8, slots: (half * 4.0) as u8 + 1 }, Terms::Standing { days: open, from: ((from + half) * 4.0) as u8 % 96, slots: (half * 4.0) as u8 }]
            } else { vec![Terms::Standing { days: open, from: (from.rem_euclid(24.0) * 4.0) as u8, slots: (span * 4.0) as u8 }] }
        } else {
            let seasonal = rec.season.iter().cloned().fold(0.0f32, f32::max) > 1.25;
            if seasonal {
                // Extra hands for the season the work is best in.
                let best = rec.season.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|(i, _)| i).unwrap_or(0);
                let end = c.seasons.get(best).map(|s| (s.start + s.days) as i32 - 1).unwrap_or(27);
                vec![day_terms, Terms::Seasonal { until_day: end, days: rest_mask, from: (wf * 4.0) as u8, slots: ((wt - wf) * 4.0) as u8 }]
            } else { vec![day_terms] }
        };
        let n_hands = (stations.round() as usize).max(shifts.len());
        // The owner works their own place on the first shift.
        let owner_head = w.firms[f.ix()].shares.first().and_then(|(o, _)| if let Owner::Household(h) = o { w.head_of(*h) } else { None });
        let skill = rec.labour.first().map(|(s, _)| *s).unwrap_or(c.common);
        let mut placed = 0usize;
        if let Some(o) = owner_head {
            if w.persons[o.ix()].jobs.is_empty() && economy::engage(&mut w, *f, o, skill, shifts[0], 0.0, true) {
                let m = w.rng.range(0.4, 0.9);
                w.persons[o.ix()].skills.push((skill, m));
                placed += 1;
            }
        }
        for k in placed..n_hands {
            let terms = shifts[k % shifts.len()];
            // A second engagement for some: an evening shift for someone who works the day.
            let mut taken = false;
            if service && w.rng.chance(0.25) {
                for _ in 0..6 {
                    let cand = hands[w.rng.index(hands.len().max(1))];
                    let wage = w.firms[f.ix()].wage_of(skill).unwrap_or(c.base_wage); if w.persons[cand.ix()].jobs.len() == 1 && economy::engage(&mut w, *f, cand, skill, terms, wage, false) { taken = true; break; }
                }
            }
            if taken { continue; }
            while hi < usable.min(hands.len()) && !w.persons[hands[hi].ix()].jobs.is_empty() { hi += 1; }
            if hi >= usable.min(hands.len()) { break; }
            let p = hands[hi];
            hi += 1;
            let wage = w.firms[f.ix()].wage_of(skill).unwrap_or(c.base_wage) * w.rng.range(0.9, 1.15);
            if economy::engage(&mut w, *f, p, skill, terms, wage, false) && skill != c.common {
                let m = w.rng.range(0.25, 0.85);
                w.persons[p.ix()].skills.push((skill, m));
            }
        }
        if w.firms[f.ix()].manager.is_none() { w.firms[f.ix()].manager = w.firms[f.ix()].staff.first().copied(); }
        // Some firms want a hand more than they have.
        if w.rng.chance(0.2) { w.firms[f.ix()].wanted.push((c.common, 1)); }
    }

    // ---- larders, kit and purses.
    let staples: Vec<(GoodId, f32)> = c.practices.iter().filter(|p| c.practice_known(p.id) && p.venue == Venue::Home && p.kit.is_empty() && p.yields.iter().any(|(x, y)| *x == Want::Sustenance && *y > 15.0))
        .flat_map(|p| p.inputs.clone()).filter(|(g, _)| c.good(*g).class != GoodClass::Service).collect();
    let kit: Vec<GoodId> = { let mut v: Vec<GoodId> = c.practices.iter().filter(|p| c.practice_known(p.id)).flat_map(|p| p.kit.clone()).collect(); v.sort(); v.dedup(); v };
    let col = crate::life::cost_of_living(&w).max(0.1);
    for h in &households {
        let n = w.households[h.ix()].members.len() as f32;
        for (g, q) in staples.iter().take(3) { let x = q * n * w.rng.range(2.0, 6.0); economy::give_stock(&mut w, *h, *g, x); }
        for g in &kit { if w.rng.chance(0.55) { economy::give_stock(&mut w, *h, *g, 1.0); } }
        let purse = col * n * w.rng.range(3.0, 25.0) * if matches!(w.households[h.ix()].housing, Housing::Rough) { 0.1 } else { 1.0 };
        w.mint(Owner::Household(*h), purse, Door::Mint);
    }

    // ---- friendships: among neighbours of a street and among workmates.
    let by_district: Vec<Vec<PersonId>> = districts.iter().map(|d| w.persons.iter().filter(|p| w.home_of(p.id).map(|h| w.jur_of_place(h)) == Some(*d)).map(|p| p.id).collect()).collect();
    for i in 0..w.persons.len() {
        let p = PersonId(i as u32);
        let d = w.home_of(p).map(|h| w.jur_of_place(h)).and_then(|j| districts.iter().position(|x| *x == j)).unwrap_or(0);
        let pool = &by_district[d];
        if pool.is_empty() { continue; }
        let n = 2 + w.rng.index(4);
        for _ in 0..n {
            let o = pool[w.rng.index(pool.len())];
            if o == p || w.persons[o.ix()].household == w.persons[i].household || (w.age(o) - w.age(p)).abs() > 20.0 { continue; }
            let a = w.rng.range(0.15, 0.7);
            w.persons[i].befriend(o, a);
            w.persons[o.ix()].befriend(p, a);
        }
        let mates: Vec<PersonId> = w.persons[i].jobs.iter().flat_map(|e| w.firms[e.firm.ix()].staff.clone()).filter(|x| *x != p).take(3).collect();
        for o in mates { let a = w.rng.range(0.1, 0.5); w.persons[i].befriend(o, a); w.persons[o.ix()].befriend(p, a); }
    }

    // ---- everyone at home (or at the heart, for those with nowhere).
    for i in 0..w.persons.len() {
        let p = PersonId(i as u32);
        let at = w.home_of(p).unwrap_or(heart);
        w.set_loc(p, at);
        w.persons[i].income.avg = w.persons[i].jobs.iter().map(|e| e.wage * e.terms.hours_per_week() / 7.0).sum();
    }
    w.flows = Flows::default();
    w.reindex();
    crate::public::rebuild_reach(&mut w);
    crate::stats::refresh(&mut w);
    super::index::refresh(&mut w);
    w
}

trait IntoInts { fn into_ints(self) -> (i32, i32); }
impl IntoInts for (u8, u8) { fn into_ints(self) -> (i32, i32) { (self.0 as i32, self.1 as i32) } }
