//! What the planner looks up again and again, found once: the places of each kind of building, the open-air
//! places, the dwellings, the known practices by the want they answer. Rebuilt each morning and whenever the
//! town's buildings, places or firms change in number; never searched per person.
use crate::codex::{BuildingClass, GoodClass};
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
