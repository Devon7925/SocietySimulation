//! What the planner looks up again and again, found once: the places of each kind of building, the open-air
//! places, the dwellings, the known practices by the want they answer. Rebuilt each morning and whenever the
//! town's buildings, places or firms change in number; never searched per person.
use crate::codex::{BuildingClass, Company, GoodClass, Venue};
use crate::types::*;

#[derive(Clone, Debug, Default)]
pub struct Index {
    /// What it was built from: (buildings, places, firms, techs known). Stale when any differs.
    pub key: (usize, usize, usize, usize),
    pub day: i32,
    /// Places of standing buildings of each type (by `BuildingTypeId`).
    pub by_type: Vec<Vec<PlaceId>>,
    /// Public open-air places: squares, greens, open landmark grounds, the wilds. (Streets are not somewhere one
    /// goes to; they are where one is while going.)
    pub outdoor: Vec<PlaceId>,
    /// Places of standing dwellings (what a housebreaker chooses among).
    pub dwellings: Vec<PlaceId>,
    /// Known practices that yield each want, most first.
    pub by_want: Vec<Vec<PracticeId>>,
    /// For each good: the practices that use it up or need it as kit (what buying it is for).
    pub uses: Vec<Vec<PracticeId>>,
    /// For the stand-in market only: who makes or keeps each good, and where to buy it.
    pub sellers: Vec<Vec<(FirmId, PlaceId)>>,
    /// For the stand-in market: does each firm sell a service (and so serve only while its staff are there)?
    pub serves: Vec<bool>,
    /// What the planner reads of each practice at every waking, laid out together (by `PracticeId`).
    pub facts: Vec<Facts>,
    /// For each good: the known recipes (not services) that yield it, which a household may work for itself (`tend`).
    pub makes: Vec<Vec<RecipeId>>,
    /// For each resource: the ground holding it that anyone may work without coin (`tend`) and where one stands to
    /// work it - land nobody holds and the state's bare land (the commons), and others' ground lying idle (on
    /// shares: no firm's line works it and no building but open ground stands on it).
    pub land: Vec<Vec<(ParcelId, PlaceId)>>,
}

/// The part of a practice the planner weighs again and again, copied out of the codex once a morning.
#[derive(Clone, Copy, Debug)]
pub struct Facts {
    pub from: f32,
    pub to: f32,
    pub min_age: f32,
    pub max_age: f32,
    /// The seasons it is done in, as bits of `SeasonId` (all ones: every season).
    pub seasons: u64,
    pub rest_day_only: bool,
    pub known: bool,
    /// A lesson (`menu::is_lesson`): for a child, bound rather than chosen.
    pub lesson: bool,
    /// Uses a service, bought where it is done.
    pub service: bool,
    /// Yields company.
    pub social: bool,
    /// A long rest (a night's sleep): its length is fitted to the need.
    pub long_rest: bool,
    pub rest_per_slot: f32,
    /// A meal (yields a good deal of sustenance).
    pub meal: bool,
    pub venue: Venue,
    pub company: Company,
    pub slots: u16,
    pub vice: f32,
    pub yields: [(Want, f32); N_WANT],
    pub n_yields: u8,
    /// Goods (not services) used up, which must be in the larder.
    pub goods: [(GoodId, f32); 4],
    pub n_goods: u8,
}

impl Facts {
    #[inline]
    pub fn yields(&self) -> &[(Want, f32)] { &self.yields[..self.n_yields as usize] }
    #[inline]
    pub fn goods(&self) -> &[(GoodId, f32)] { &self.goods[..self.n_goods as usize] }
}

fn facts(c: &crate::codex::Codex) -> Vec<Facts> {
    c.practices.iter().map(|pr| {
        let mut yields = [(Want::Sustenance, 0.0f32); N_WANT];
        let n_yields = pr.yields.len().min(N_WANT);
        for (k, y) in pr.yields.iter().take(N_WANT).enumerate() { yields[k] = *y; }
        let mut goods = [(GoodId(0), 0.0f32); 4];
        let mut n_goods = 0;
        for (g, q) in pr.inputs.iter().filter(|(g, _)| c.good(*g).class != GoodClass::Service).take(4) { goods[n_goods] = (*g, *q); n_goods += 1; }
        let rest: f32 = pr.yields.iter().filter(|(x, _)| *x == Want::Rest).map(|(_, y)| *y).sum();
        let seasons = if pr.seasons.is_empty() { u64::MAX } else { pr.seasons.iter().fold(0u64, |m, s| m | (1u64 << (s.ix() as u64).min(63))) };
        Facts {
            from: pr.from_hour, to: pr.to_hour, min_age: pr.min_age, max_age: pr.max_age, seasons,
            rest_day_only: pr.rest_day_only, known: c.practice_known(pr.id),
            lesson: super::menu::is_lesson(pr),
            service: pr.inputs.iter().any(|(g, _)| c.good(*g).class == GoodClass::Service),
            social: pr.yields.iter().any(|(x, _)| *x == Want::Company),
            long_rest: pr.slots >= 12 && rest > 0.0, rest_per_slot: rest / pr.slots.max(1) as f32,
            meal: pr.yields.iter().any(|(x, y)| *x == Want::Sustenance && *y >= 10.0),
            venue: pr.venue, company: pr.company, slots: pr.slots as u16,
            vice: pr.inputs.iter().map(|(g, _)| c.goods.get(g.ix()).map(|d| d.vice).unwrap_or(0.0)).fold(pr.vice, f32::max),
            yields, n_yields: n_yields as u8, goods, n_goods: n_goods as u8,
        }
    }).collect()
}

impl Index {
    pub fn places_of(&self, t: BuildingTypeId) -> &[PlaceId] { self.by_type.get(t.ix()).map(|v| v.as_slice()).unwrap_or(&[]) }
}

fn key(w: &World) -> (usize, usize, usize, usize) { (w.buildings.len(), w.places.len(), w.firms.len(), w.codex.known.len()) }

/// How far apart two places are, roughly, in tiles (for ranking what is near; `World::travel_slots` for the walk).
#[inline]
pub fn dist(w: &World, a: PlaceId, b: PlaceId) -> i32 {
    match (w.places.get(a.ix()), w.places.get(b.ix())) { (Some(x), Some(y)) => (x.pos.0 - y.pos.0).abs() + (x.pos.1 - y.pos.1).abs(), _ => i32::MAX / 4 }
}

/// Make sure the index is current (cheap when it is: four lengths compared).
pub fn ensure(w: &mut World) {
    if w.life.index.key != key(w) || w.life.index.by_want.is_empty() { build(w); }
}

/// Each morning: rebuilt whatever, since buildings fall and are put up without the counts always moving.
pub fn refresh(w: &mut World) { build(w); }

fn build(w: &mut World) {
    let c = &w.codex;
    let mut ix = Index { key: key(w), day: w.day(), by_type: vec![Vec::new(); c.buildings.len()], ..Default::default() };
    // Bounded by the buildings and places of the town: a morning's walk.
    for b in w.buildings.iter().filter(|b| b.standing) {
        if let Some(v) = ix.by_type.get_mut(b.kind.ix()) { v.push(b.place); }
        if c.buildings.get(b.kind.ix()).is_some_and(|t| t.class == BuildingClass::Dwelling) { ix.dwellings.push(b.place); }
    }
    for pl in &w.places {
        let open = match pl.kind {
            PlaceKind::Square | PlaceKind::Green | PlaceKind::Wilds => true,
            PlaceKind::Building(b) => pl.outdoor && pl.public && w.buildings.get(b.ix()).is_some_and(|b| b.standing),
            _ => false,
        };
        if open { ix.outdoor.push(pl.id); }
    }
    ix.facts = facts(c);
    ix.by_want = vec![Vec::new(); N_WANT];
    ix.uses = vec![Vec::new(); c.goods.len()];
    for p in c.practices.iter().filter(|p| c.practice_known(p.id)) {
        for (want, y) in &p.yields { if *y > 0.0 { ix.by_want[*want as usize].push(p.id); } }
        for (g, _) in &p.inputs { if let Some(v) = ix.uses.get_mut(g.ix()) { if !v.contains(&p.id) { v.push(p.id); } } }
        for g in &p.kit { if let Some(v) = ix.uses.get_mut(g.ix()) { if !v.contains(&p.id) { v.push(p.id); } } }
    }
    for (k, v) in ix.by_want.iter_mut().enumerate() {
        let got = |p: &PracticeId| c.practice(*p).yields.iter().filter(|(x, _)| *x as usize == k).map(|(_, y)| *y).sum::<f32>();
        v.sort_by(|a, b| got(b).total_cmp(&got(a)).then(a.cmp(b)));
    }
    ix.makes = vec![Vec::new(); c.goods.len()];
    for r in c.recipes.iter().filter(|r| c.recipe_known(r.id) && r.outputs.first().is_some_and(|(g, _)| c.good(*g).class != GoodClass::Service)) {
        for (g, _) in &r.outputs { if let Some(v) = ix.makes.get_mut(g.ix()) { v.push(r.id); } }
    }
    ix.land = vec![Vec::new(); c.resources.len()];
    let wilds: Vec<(Rect, PlaceId)> = w.places.iter().filter(|x| x.kind == PlaceKind::Wilds).map(|x| (x.rect, x.id)).collect();
    for pc in &w.parcels {
        let b = pc.building.map(|b| &w.buildings[b.ix()]).filter(|b| b.standing);
        if b.is_some_and(|b| c.building(b.kind).class != BuildingClass::Ground || b.firms.iter().any(|f| w.firms[f.ix()].open)) { continue; }
        let place = b.map(|b| b.place).or_else(|| wilds.iter().find(|x| x.0 == pc.rect).map(|x| x.1)).unwrap_or_else(|| w.street_of(pc.jur));
        for d in &pc.resources { if let Some(v) = ix.land.get_mut(d.res.ix()) { v.push((pc.id, place)); } }
    }
    if w.life.standin {
        ix.serves = w.firms.iter().map(|f| f.lines.iter().any(|l| c.recipe(l.recipe).outputs.iter().any(|(g, _)| c.good(*g).class == GoodClass::Service))).collect();
        ix.sellers = vec![Vec::new(); c.goods.len()];
        for f in w.firms.iter().filter(|f| f.open) {
            let Some(site) = f.sites.first() else { continue };
            let place = w.buildings[site.ix()].place;
            for l in &f.lines {
                for (g, _) in &c.recipe(l.recipe).outputs {
                    let Some(v) = ix.sellers.get_mut(g.ix()) else { continue };
                    let lp = w.buildings.get(l.site.ix()).map(|b| b.place).unwrap_or(place);
                    // Goods are sold where they are kept: a firm's first site that is not open ground.
                    let shop = if c.good(*g).class == GoodClass::Service { lp } else { f.sites.iter().map(|b| &w.buildings[b.ix()]).find(|b| c.building(b.kind).class != BuildingClass::Ground).map(|b| b.place).unwrap_or(lp) };
                    if !v.iter().any(|(x, _)| *x == f.id) { v.push((f.id, shop)); }
                }
            }
        }
    }
    w.life.index = ix;
}
