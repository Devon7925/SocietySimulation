//! What reaches each place: the cache `effect_at` and `shield_at` read.
//!
//! Rebuilt each morning (and when a work stands or falls) from: the town's discoveries (`research`'s standing
//! effects and shields), every standing `Infra` building's `serves` effects over the places within its `reach`
//! (scaled by its condition: a work half fallen does half its good), the `nuisance` of every line worked
//! yesterday over the places near it, and the stocks agencies hold of goods that blunt a hazard (covering their
//! jurisdiction as far as there is enough for everyone in it). Two works of the same kind in reach multiply their
//! pleasantness or nuisance; against a hazard, the best shield in reach is what counts.
use super::*;
use crate::codex::BuildingClass;

/// How far (tiles) a line's nuisance carries from where it is worked.
pub const NUISANCE_REACH: i32 = 8;
/// Places are found through a grid of squares this many tiles a side.
const CELL: i32 = 16;

/// The places in each square of the grid. Built afresh each time: places are few thousand.
struct Grid { cw: i32, ch: i32, cells: Vec<Vec<u32>> }
impl Grid {
    fn new(w: &World) -> Grid {
        let (cw, ch) = ((w.map.w.max(1) + CELL - 1) / CELL, (w.map.h.max(1) + CELL - 1) / CELL);
        let mut cells = vec![Vec::new(); (cw * ch) as usize];
        for p in &w.places {
            let (x, y) = (p.pos.0.clamp(0, w.map.w.max(1) - 1) / CELL, p.pos.1.clamp(0, w.map.h.max(1) - 1) / CELL);
            cells[(y * cw + x) as usize].push(p.id.0);
        }
        Grid { cw, ch, cells }
    }
    /// Every place within `r` tiles of `at`. Bounded by the squares the circle touches.
    fn within(&self, w: &World, at: (i32, i32), r: i32, mut f: impl FnMut(usize)) {
        let (x0, x1) = (((at.0 - r) / CELL).max(0), ((at.0 + r) / CELL).min(self.cw - 1));
        let (y0, y1) = (((at.1 - r) / CELL).max(0), ((at.1 + r) / CELL).min(self.ch - 1));
        for y in y0..=y1 { for x in x0..=x1 {
            for &p in &self.cells[(y * self.cw + x) as usize] {
                let pos = w.places[p as usize].pos;
                let (dx, dy) = (pos.0 - at.0, pos.1 - at.1);
                if dx * dx + dy * dy <= r * r { f(p as usize); }
            }
        } }
    }
}

/// A codex effect at a condition: a work kept up does all its good, one fallen to half does half.
fn scaled(f: f32, condition: f32) -> f32 { 1.0 + (f - 1.0) * condition.clamp(0.0, 1.0) }

pub(super) fn rebuild(w: &mut World) {
    let n = w.places.len();
    let nh = w.codex.hazards.len();
    let mut base = [1.0f32; N_PLACE_EFFECTS];
    for e in crate::research::standing_effects(w) { if let Some((k, f)) = PlaceEffect::of(&e) { base[k as usize] *= f; } }
    let mut reach = vec![base; n];
    // Works: the best shield in reach of each hazard, kept apart from the town-wide factors until the end.
    let mut best = vec![1.0f32; n * nh];
    let grid = Grid::new(w);
    for b in &w.buildings {
        if !b.standing { continue; }
        let t = w.codex.building(b.kind);
        if t.class != BuildingClass::Infra || t.serves.is_empty() { continue; }
        let at = w.places[b.place.ix()].pos;
        let mut apply = |p: usize| {
            for e in &t.serves {
                if let Some((k, f)) = PlaceEffect::of(e) { reach[p][k as usize] *= scaled(f, b.condition); }
                if let Effect::Shield { hazard, factor } = *e { if hazard.ix() < nh { let s = &mut best[p * nh + hazard.ix()]; *s = s.min(scaled(factor, b.condition)); } }
            }
        };
        if t.reach == 0 { for p in 0..n { apply(p); } } else { grid.within(w, at, t.reach as i32, &mut apply); }
    }
    // Nuisance of what was worked yesterday, around where it was worked.
    for f in &w.firms {
        if !f.open || f.yesterday.produced <= 0.0 && f.staff.is_empty() { continue; }
        for l in &f.lines {
            let Some(r) = w.codex.recipes.get(l.recipe.ix()) else { continue };
            if r.nuisance.is_empty() || l.stations == 0 { continue; }
            let Some(site) = w.buildings.get(l.site.ix()).filter(|b| b.standing) else { continue };
            let at = w.places[site.place.ix()].pos;
            grid.within(w, at, NUISANCE_REACH, |p| { for e in &r.nuisance { if let Some((k, x)) = PlaceEffect::of(e) { reach[p][k as usize] *= x; } } });
        }
    }
    // Stocks held against a hazard by agencies: enough for everyone in their jurisdiction blunts it fully there.
    let mut stocks: Vec<(JurId, HazardId, f32)> = Vec::new();
    if w.polity.agencies.iter().any(|a| !a.dissolved) {
        let mut people = vec![0u32; w.polity.jurisdictions.len()];
        for h in &w.households {
            let Some(j) = w.home_jur_of(h.id) else { continue };
            for jj in w.polity.chain(j) { if let Some(c) = people.get_mut(jj.ix()) { *c += h.members.len() as u32; } }
        }
        for a in w.polity.agencies.iter().filter(|a| !a.dissolved) {
            let Some(f) = w.firms.get(a.firm.ix()) else { continue };
            for (g, q) in f.stock.iter().enumerate() {
                if *q <= 0.0 { continue; }
                for e in &w.codex.goods[g].effects {
                    if let Effect::Shield { hazard, factor } = *e {
                        let cover = (*q / people.get(a.jur.ix()).copied().unwrap_or(0).max(1) as f32).min(1.0);
                        stocks.push((a.jur, hazard, 1.0 - (1.0 - factor) * cover));
                    }
                }
            }
        }
    }
    // Town-wide: what is known, then the stocks of each place's jurisdictions.
    let mut shield = best;
    for h in 0..nh {
        let k = crate::research::shield(w, HazardId(h as u16));
        if (k - 1.0).abs() > 1e-6 { for p in 0..n { shield[p * nh + h] *= k; } }
    }
    if !stocks.is_empty() {
        for p in 0..n {
            for j in w.polity.chain(w.places[p].jur) {
                for (sj, hz, f) in &stocks { if *sj == j && hz.ix() < nh { shield[p * nh + hz.ix()] *= f; } }
            }
        }
    }
    // Overrun: places on ground below an inundation in progress.
    let mut flooded = vec![false; n];
    for s in &w.public.strikes {
        let Some(def) = w.codex.hazards.get(s.hazard.ix()) else { continue };
        if def.kind != crate::codex::HazardKind::Inundation { continue; }
        // What blunts it there lowers the water: a dyke that averts two thirds of the harm keeps all but the lowest
        // third of the low ground dry.
        for (p, f) in flooded.iter_mut().enumerate() {
            let pos = w.places[p].pos;
            let k = if s.hazard.ix() < nh { shield[p * nh + s.hazard.ix()] } else { 1.0 };
            let line = def.below - (1.0 - k.clamp(0.0, 1.0)) * (def.below + 1.0);
            if w.map.height_at(pos.0, pos.1) < line && !matches!(w.places[p].kind, PlaceKind::Gate) { *f = true; }
        }
    }
    let ps = &mut w.public;
    ps.reach = reach;
    ps.shield = shield;
    ps.n_hazards = nh;
    ps.flooded = flooded;
    ps.stocks = stocks;
}

/// The best shield a work of this kind could give a point if it stood there kept up, against the shields already
/// there from elsewhere: for weighing a work not yet built. Walks the standing works once.
pub(super) fn shield_from_works_at(w: &World, at: (i32, i32), hazard: HazardId, except: Option<BuildingId>) -> f32 {
    let mut best = 1.0f32;
    for b in &w.buildings {
        if !b.standing || Some(b.id) == except { continue; }
        let t = w.codex.building(b.kind);
        if t.class != BuildingClass::Infra { continue; }
        for e in &t.serves {
            if let Effect::Shield { hazard: h, factor } = *e {
                if h != hazard { continue; }
                let pos = w.places[b.place.ix()].pos;
                let (dx, dy) = (pos.0 - at.0, pos.1 - at.1);
                if t.reach == 0 || dx * dx + dy * dy <= (t.reach as i32).pow(2) { best = best.min(scaled(factor, b.condition)); }
            }
        }
    }
    best
}
