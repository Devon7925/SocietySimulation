//! Looking at a founded town: a coarse text map and a census line, for debugging and calibration.
use crate::codex::{BuildingClass, ALL_BUILDING_CLASSES};
use crate::space::ground;
use crate::types::*;

/// Counts that say what a founded town looks like.
#[derive(Clone, Debug, Default)]
pub struct Census {
    pub people: u32,
    pub households: u32,
    pub adults: u32,
    pub firms: u32,
    pub agencies: u32,
    pub multi_site: u32,
    pub multi_line: u32,
    /// Buildings standing, by class (in `ALL_BUILDING_CLASSES` order).
    pub buildings: [u32; 8],
    pub parcels: u32,
    pub built: u32,
    pub vacant: u32,
    pub wild: u32,
    pub districts: u32,
    pub quarters: u32,
    pub housing: HousingCount,
    /// Households owning more than their own home; dwelling units let and standing empty.
    pub landlords: u32,
    pub let_units: u32,
    pub empty_units: u32,
    pub engagements: u32,
    pub engaged: u32,
    pub two_jobs: u32,
    pub idle_adults: u32,
    /// The plan's hands, the stations the founding gave, and hands engaged at them.
    pub planned: f32,
    pub stations: u32,
    pub staffed: f32,
    pub largest_firm: u32,
    pub map: (i32, i32),
    pub water: f32,
    pub rough: f32,
    pub roads: u32,
    pub gates: u32,
}

/// Per founding recipe: (recipe, hands the plan asks for, stations given to it, hands engaged at them).
/// Hands engaged at a firm are shared among its lines by their stations.
pub fn staffing(w: &World) -> Vec<(RecipeId, f32, u32, f32)> {
    let wd = super::plan::working_days(&w.codex) as f32;
    let pop = w.settings.population as f32;
    let mut out: Vec<(RecipeId, f32, u32, f32)> = w.codex.founding.iter().map(|(r, s)| (*r, s * pop / 1000.0 * 7.0 / wd, 0, 0.0)).collect();
    for f in w.firms.iter().filter(|f| f.open && !f.is_agency()) {
        let total: u32 = f.lines.iter().map(|l| l.stations as u32).sum();
        if total == 0 { continue; }
        let hands = f.staff.len().min(total as usize) as f32;
        for l in &f.lines {
            if let Some(e) = out.iter_mut().find(|e| e.0 == l.recipe) { e.2 += l.stations as u32; e.3 += hands * l.stations as f32 / total as f32; }
        }
    }
    out
}

pub fn census(w: &World) -> Census {
    let mut c = Census { people: w.present().len() as u32, households: w.households.iter().filter(|h| !h.members.is_empty()).count() as u32, ..Census::default() };
    let day = w.day();
    for p in w.persons.iter().filter(|p| p.present) {
        if p.age_on(day) < ADULT_AGE { continue; }
        c.adults += 1;
        c.engagements += p.jobs.len() as u32;
        if !p.jobs.is_empty() { c.engaged += 1; }
        if p.jobs.len() >= 2 { c.two_jobs += 1; }
        if p.jobs.is_empty() && p.age_on(day) < ELDER_AGE { c.idle_adults += 1; }
    }
    for f in w.firms.iter().filter(|f| f.open) {
        if f.is_agency() { c.agencies += 1; continue; }
        c.firms += 1;
        if f.sites.len() > 1 { c.multi_site += 1; }
        if f.lines.len() > 1 { c.multi_line += 1; }
        c.largest_firm = c.largest_firm.max(f.staff.len() as u32);
    }
    for b in w.buildings.iter().filter(|b| b.standing) {
        let class = w.codex.building(b.kind).class;
        if let Some(i) = ALL_BUILDING_CLASSES.iter().position(|x| *x == class) { c.buildings[i] += 1; }
    }
    for p in &w.parcels {
        c.parcels += 1;
        if p.building.is_some() { c.built += 1; } else if p.owner == Owner::None { c.wild += 1; } else { c.vacant += 1; }
    }
    c.districts = w.polity.districts().len() as u32;
    c.quarters = w.polity.children(w.polity.town).iter().filter(|j| !w.polity.is_leaf(**j)).count() as u32;
    c.housing = w.stats.housing;
    for h in &w.households {
        let me = Owner::Household(h.id);
        if h.holdings.buildings.iter().any(|b| w.buildings[b.ix()].units.iter().any(|u| matches!(w.units[u.ix()].tenure, Tenure::Lease { .. }))) || h.holdings.buildings.iter().filter(|b| w.codex.building(w.buildings[b.ix()].kind).class == BuildingClass::Dwelling).count() > 1 { c.landlords += 1; }
        let _ = me;
    }
    for u in w.units.iter().filter(|u| u.kind == UnitKind::Dwelling) {
        match u.tenure { Tenure::Lease { .. } => c.let_units += 1, Tenure::Vacant => c.empty_units += 1, _ => {} }
    }
    for (_, planned, given, staffed) in staffing(w) { c.planned += planned; c.stations += given; c.staffed += staffed; }
    c.map = (w.map.w, w.map.h);
    let n = w.map.ground.len().max(1) as f32;
    c.water = w.map.ground.iter().filter(|g| **g == ground::WATER).count() as f32 / n;
    c.rough = w.map.ground.iter().filter(|g| **g == ground::ROUGH).count() as f32 / n;
    c.roads = w.map.road.iter().filter(|r| **r > 0).count() as u32;
    c.gates = w.map.gates.len() as u32;
    c
}

/// One line (in two halves) on what the town is.
pub fn summary(w: &World) -> String {
    let c = census(w);
    let classes: Vec<String> = ALL_BUILDING_CLASSES.iter().zip(c.buildings.iter()).filter(|(_, n)| **n > 0).map(|(k, n)| format!("{} {n}", k.name())).collect();
    let h = c.housing;
    format!(
        "{}: {} people ({} adults) in {} households; {} firms ({} on several sites, {} with several lines, largest {} hands) and {} agencies; buildings: {}; parcels {} ({} built, {} vacant, {} wild); {} districts in {} quarters; homes: {} owned, {} leased, {} guests, {} by the night, {} rough ({} landlords, {} units let, {} empty)\n  {} engagements ({} people engaged, {} with two, {} of working age without); plan: {:.0} hands asked, {} stations given, {:.0} staffed ({:.1}% of stations, {:.1}% of the plan); map {}x{}, {:.0}% water, {:.0}% rough, {} road tiles, {} gates",
        w.town_name, c.people, c.adults, c.households, c.firms, c.multi_site, c.multi_line, c.largest_firm, c.agencies, classes.join(", "), c.parcels, c.built, c.vacant, c.wild, c.districts, c.quarters,
        h.owned, h.leased, h.guest, h.nightly, h.rough, c.landlords, c.let_units, c.empty_units,
        c.engagements, c.engaged, c.two_jobs, c.idle_adults, c.planned, c.stations, c.staffed, 100.0 * c.staffed / c.stations.max(1) as f32, 100.0 * c.staffed / c.planned.max(1.0),
        c.map.0, c.map.1, c.water * 100.0, c.rough * 100.0, c.roads, c.gates
    )
}

fn class_char(c: BuildingClass) -> char {
    match c { BuildingClass::Dwelling => 'h', BuildingClass::Lodging => 'L', BuildingClass::Works => 'W', BuildingClass::Ground => 'f', BuildingClass::Venue => 'V', BuildingClass::Store => 'S', BuildingClass::Hall => 'H', BuildingClass::Infra => '+' }
}
fn class_rank(c: char) -> u8 { match c { '@' => 20, 'G' => 19, 'H' => 15, 'V' => 14, 'L' => 13, 'S' => 12, 'W' => 11, '+' => 10, 'h' => 9, 'f' => 8, '#' => 7, '.' => 6, ':' => 5, '*' => 4, '~' => 3, ',' => 2, '^' => 2, '`' => 1, _ => 0 } }

/// A coarse map: each character a square of tiles, showing the most telling thing in it. `@` the heart, `G` a
/// gate; buildings by class (`h` dwelling, `L` lodging, `W` works, `f` worked ground, `V` venue, `S` store,
/// `H` hall, `+` a work that serves); `#` a great road, `.` a street, `:` a vacant lot, `*` wilds; `~` water,
/// `,` wet ground, `^` rough, `` ` `` cover.
pub fn ascii(w: &World) -> String {
    let m = &w.map;
    if m.w <= 0 || m.h <= 0 { return String::new(); }
    let k = ((m.w.max(m.h) as f32 / 110.0).ceil() as i32).max(1);
    let (cw, ch) = ((m.w + k - 1) / k, (m.h + k - 1) / k);
    let mut cells = vec![' '; (cw * ch) as usize];
    let put = |cells: &mut Vec<char>, x: i32, y: i32, c: char| {
        if x < 0 || y < 0 || x >= m.w || y >= m.h { return; }
        let i = ((y / k) * cw + x / k) as usize;
        if class_rank(c) > class_rank(cells[i]) { cells[i] = c; }
    };
    for y in 0..m.h {
        for x in 0..m.w {
            let i = (y * m.w + x) as usize;
            let mut c = match m.ground[i] { ground::WATER => '~', ground::WET => ',', ground::ROUGH => '^', ground::COVER => '`', _ => ' ' };
            if m.road[i] > 0 { c = if m.road[i] >= 200 { '#' } else { '.' }; }
            if let Some(p) = m.parcel_at(x, y) {
                let pc = &w.parcels[p.ix()];
                c = match pc.building { Some(b) => class_char(w.codex.building(w.buildings[b.ix()].kind).class), None if pc.owner == Owner::None => '*', None => ':' };
            }
            put(&mut cells, x, y, c);
        }
    }
    for g in &m.gates { let p = w.places[g.ix()].pos; put(&mut cells, p.0, p.1, 'G'); }
    if let Some(h) = w.places.get(m.heart.ix()) { put(&mut cells, h.pos.0, h.pos.1, '@'); }
    let mut s = String::with_capacity(cells.len() + ch as usize);
    for y in 0..ch {
        let row: String = cells[(y * cw) as usize..((y + 1) * cw) as usize].iter().collect();
        s += row.trim_end();
        s.push('\n');
    }
    s
}
