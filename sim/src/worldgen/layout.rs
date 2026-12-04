//! The plan of the town on the ground: roads grown outward from the first crossing, and lots carved beside them.
//!
//! The roads are laid in the order the town grew. First the great roads, each wandering from the crossing toward
//! the edge of the map in runs and jogs, bridging a river where it meets one and stopping at a shore; where one
//! leaves the map there is a gate. Then streets, each branching off a road already there - mostly near the
//! middle, so the town fills out from its heart - running until it meets another road or has gone far enough,
//! now and then with a jog in it, never so close beside another street that no lot would fit between. Lanes
//! wind out to ground that holds something the town needs. Every road tile remembers which street laid it:
//! that is the town's age, and the districts are drawn from it.
//!
//! Lots are rectangles fronting a road: the tile of road before a lot is its door. A lot is found for each
//! building wanted by looking along the roads in rings out from the middle, starting at the distance that kind
//! of building is wanted at.
use super::terrain::Terrain;
use crate::rng::Rng;
use crate::space::{ground, Rect};

pub const NONE: u32 = u32::MAX;
/// Width of the rings lots are looked for in, in tiles.
const RING: f32 = 4.0;
const DIRS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

#[derive(Clone, Copy, Debug)]
pub struct Lot {
    pub rect: Rect,
    /// The road tile before it.
    pub door: (i32, i32),
    /// The street its door is on (the order streets were laid in).
    pub age: u32,
}

#[derive(Clone, Copy, Debug)]
struct Slot {
    door: (i32, i32),
    dir: (i32, i32),
}

/// What is wanted of a lot.
#[derive(Clone, Debug)]
pub struct Want {
    /// Footprints that would do (either way round), best first.
    pub dims: Vec<(i32, i32)>,
    /// How far from the crossing it is wanted, in tiles.
    pub dist: f32,
    /// A resource the ground must hold, and on what share of the lot at least.
    pub res: Option<usize>,
    pub res_share: f32,
}

pub struct Layout {
    pub w: i32,
    pub h: i32,
    /// Road quality per tile (0 none).
    pub road: Vec<u8>,
    /// The street that laid each road tile.
    pub age: Vec<u32>,
    /// The lot each tile is in.
    pub taken: Vec<u32>,
    pub centre: (i32, i32),
    pub streets: u32,
    pub road_tiles: Vec<(i32, i32)>,
    /// The bearing of each great road from the crossing.
    pub arterials: Vec<f32>,
    pub gates: Vec<(i32, i32)>,
    pub lots: Vec<Lot>,
    rings: Vec<Vec<Slot>>,
    /// How far out the town is expected to reach (sets how road quality falls away).
    pub radius: f32,
}

impl Layout {
    pub fn new(t: &Terrain, centre: (i32, i32), radius: f32) -> Layout {
        let n = (t.w * t.h) as usize;
        Layout { w: t.w, h: t.h, road: vec![0; n], age: vec![NONE; n], taken: vec![NONE; n], centre, streets: 0, road_tiles: Vec::new(), arterials: Vec::new(), gates: Vec::new(), lots: Vec::new(), rings: Vec::new(), radius }
    }
    #[inline]
    pub fn ix(&self, x: i32, y: i32) -> Option<usize> { if x >= 0 && y >= 0 && x < self.w && y < self.h { Some((y * self.w + x) as usize) } else { None } }
    #[inline]
    pub fn is_road(&self, x: i32, y: i32) -> bool { self.ix(x, y).is_some_and(|i| self.road[i] > 0) }
    #[inline]
    fn is_taken(&self, x: i32, y: i32) -> bool { self.ix(x, y).is_none_or(|i| self.taken[i] != NONE) }
    pub fn dist(&self, p: (i32, i32)) -> f32 { (((p.0 - self.centre.0).pow(2) + (p.1 - self.centre.1).pow(2)) as f32).sqrt() }

    fn quality(&self, p: (i32, i32), top: f32, bottom: f32) -> u8 {
        let f = (self.dist(p) / self.radius.max(8.0)).min(1.5) / 1.5;
        (top - (top - bottom) * f).clamp(20.0, 255.0) as u8
    }
    fn lay(&mut self, p: (i32, i32), q: u8, age: u32) {
        let Some(i) = self.ix(p.0, p.1) else { return };
        if self.road[i] == 0 { self.road_tiles.push(p); self.age[i] = age; }
        self.road[i] = self.road[i].max(q);
    }

    // ------------------------------------------------------------ roads

    /// The great roads: `k` of them out from the crossing at bearings spread round the compass.
    pub fn arterials(&mut self, t: &Terrain, rng: &mut Rng, k: usize) {
        let c = self.centre;
        self.lay(c, 250, 0);
        self.streets = 1;
        let base = rng.range(0.0, std::f32::consts::TAU);
        for j in 0..k {
            let a = base + std::f32::consts::TAU * j as f32 / k as f32 + rng.range(-0.35, 0.35);
            self.arterials.push(a.rem_euclid(std::f32::consts::TAU));
            let age = self.streets;
            self.streets += 1;
            // The point on the edge it heads for.
            let (dx, dy) = (a.cos(), a.sin());
            let (hw, hh) = (self.w as f32 / 2.0, self.h as f32 / 2.0);
            let s = ((hw - 1.0) / dx.abs().max(1e-3)).min((hh - 1.0) / dy.abs().max(1e-3));
            let target = ((hw + dx * s).round().clamp(0.0, self.w as f32 - 1.0) as i32, (hh + dy * s).round().clamp(0.0, self.h as f32 - 1.0) as i32);
            let (mut x, mut y) = c;
            let mut blocked = 0;
            let mut reached = false;
            let mut guard = 0;
            while guard < 4 * (self.w + self.h) {
                guard += 1;
                let (ex, ey) = (target.0 - x, target.1 - y);
                if ex == 0 && ey == 0 { reached = true; break; }
                let horiz = if ex == 0 { false } else if ey == 0 { true } else { rng.f32() < ex.abs() as f32 / (ex.abs() + ey.abs()) as f32 };
                let (sx, sy) = if horiz { (ex.signum(), 0) } else { (0, ey.signum()) };
                let run = rng.int(4, 13).min(if horiz { ex.abs() } else { ey.abs() }).max(1);
                let mut moved = 0;
                for _ in 0..run {
                    let (nx, ny) = (x + sx, y + sy);
                    if self.ix(nx, ny).is_none() { reached = true; break; }
                    if t.water(nx, ny) {
                        // A river is bridged where it is narrow; a shore is where the road ends.
                        let mut far = 1;
                        while far < 10 && t.water(nx + sx * far, ny + sy * far) && self.ix(nx + sx * far, ny + sy * far).is_some() { far += 1; }
                        let i = t.ix(nx, ny).unwrap_or(0);
                        if !(t.river[i] && far < 10 && self.ix(nx + sx * far, ny + sy * far).is_some()) { break; }
                    }
                    x = nx;
                    y = ny;
                    let q = self.quality((x, y), 235.0, 150.0);
                    self.lay((x, y), q, age);
                    moved += 1;
                }
                if reached { break; }
                if moved == 0 { blocked += 1; if blocked > 6 { break; } } else { blocked = 0; }
            }
            if reached || x == 0 || y == 0 || x == self.w - 1 || y == self.h - 1 {
                self.gates.push((x, y));
            }
        }
        if self.gates.is_empty() {
            // Nowhere does a road reach the edge: the gate is where the longest one ends (a landing, a ford's end).
            let far = self.road_tiles.iter().copied().max_by(|a, b| self.dist(*a).total_cmp(&self.dist(*b))).unwrap_or(c);
            self.gates.push(far);
        }
    }

    /// Branch up to `n` new streets off the roads already there, preferring places near the middle.
    pub fn grow(&mut self, t: &Terrain, rng: &mut Rng, n: usize) -> usize {
        let mut made = 0;
        let mut tries = 0;
        while made < n && tries < n * 12 + 20 {
            tries += 1;
            if self.road_tiles.is_empty() { break; }
            // Of a few road tiles picked at random that have open land beside them, branch from the one nearest
            // the middle: the town fills out from its heart, and once the heart is full, grows at its edge.
            let mut pick: Option<(i32, i32)> = None;
            for _ in 0..8 {
                let q = self.road_tiles[rng.index(self.road_tiles.len())];
                if !self.open_beside(t, q) { continue; }
                if pick.is_none_or(|p| self.dist(q) < self.dist(p)) { pick = Some(q); }
            }
            let Some(pick) = pick else { continue };
            if self.street_from(t, rng, pick) { made += 1; }
        }
        made
    }

    /// Is there dry land free of roads and lots beside this tile?
    fn open_beside(&self, t: &Terrain, p: (i32, i32)) -> bool {
        DIRS.iter().any(|d| { let (x, y) = (p.0 + d.0, p.1 + d.1); self.ix(x, y).is_some() && !self.is_road(x, y) && !self.is_taken(x, y) && !t.water(x, y) })
    }

    fn street_from(&mut self, t: &Terrain, rng: &mut Rng, from: (i32, i32)) -> bool {
        let (x, y) = from;
        if t.water(x, y) { return false; }
        let horiz = self.is_road(x - 1, y) || self.is_road(x + 1, y);
        let vert = self.is_road(x, y - 1) || self.is_road(x, y + 1);
        let mut options: Vec<(i32, i32)> = DIRS.iter().copied().filter(|d| match (horiz, vert) { (true, false) => d.0 == 0, (false, true) => d.1 == 0, _ => true }).collect();
        rng.shuffle(&mut options);
        let Some(&dir0) = options.iter().find(|d| !self.is_road(x + d.0, y + d.1)) else { return false };
        let gap = rng.int(5, 8);
        let len = rng.int(6, 12 + (self.radius / 3.0) as i32);
        let jog_at = if rng.chance(0.3) { rng.int(3, len.max(4)) } else { -1 };
        let jog_len = rng.int(3, 8);
        let jog_dir = if rng.chance(0.5) { (dir0.1, dir0.0) } else { (-dir0.1, -dir0.0) };
        let mut path: Vec<(i32, i32)> = Vec::new();
        let mut cur = from;
        let mut joined = false;
        let mut step = 0;
        let mut joining = false;
        while step < len + jog_len + 40 {
            let in_jog = jog_at >= 0 && step >= jog_at && step < jog_at + jog_len;
            let dir = if in_jog { jog_dir } else { dir0 };
            if step >= len + if jog_at >= 0 { jog_len } else { 0 } && !joining { break; }
            let p = (cur.0 + dir.0, cur.1 + dir.1);
            if p.0 < 1 || p.1 < 1 || p.0 >= self.w - 1 || p.1 >= self.h - 1 { break; }
            if self.is_road(p.0, p.1) { if path.len() >= 2 { joined = true; } break; }
            if t.water(p.0, p.1) || self.is_taken(p.0, p.1) { break; }
            if !joining {
                // Room beside it for lots: no other road close alongside.
                let perp = (dir.1, dir.0);
                let crowded = path.len() >= 1 && (1..=gap).any(|k| self.is_road(p.0 + perp.0 * k, p.1 + perp.1 * k) || self.is_road(p.0 - perp.0 * k, p.1 - perp.1 * k));
                let crowded = crowded || (path.is_empty() && (2..=gap).any(|k| self.is_road(p.0 + perp.0 * k, p.1 + perp.1 * k) || self.is_road(p.0 - perp.0 * k, p.1 - perp.1 * k)));
                if crowded { break; }
                // A road not far ahead: run on and meet it.
                if !in_jog && (1..=gap).any(|k| self.is_road(p.0 + dir.0 * k, p.1 + dir.1 * k)) { joining = true; }
            }
            path.push(p);
            cur = p;
            step += 1;
        }
        if path.len() < 3 && !joined { return false; }
        if path.is_empty() { return false; }
        let age = self.streets;
        self.streets += 1;
        for p in path {
            let q = self.quality(p, 175.0, 95.0);
            self.lay(p, q, age);
        }
        true
    }

    /// A lane from the nearest road out to ground that holds resource `res` (where enough of it lies together for
    /// a lot), winding over open land. False if there is none within reach.
    pub fn lane_to(&mut self, t: &Terrain, res: usize, reach: u32) -> bool {
        let n = (self.w * self.h) as usize;
        let mut from = vec![u32::MAX; n];
        let mut dist = vec![u32::MAX; n];
        let mut queue = std::collections::VecDeque::new();
        for &(x, y) in &self.road_tiles {
            if let Some(i) = self.ix(x, y) { if !t.water(x, y) { dist[i] = 0; from[i] = i as u32; queue.push_back(i); } }
        }
        let mut found = None;
        while let Some(i) = queue.pop_front() {
            let (x, y) = ((i as i32) % self.w, (i as i32) / self.w);
            if dist[i] > 0 && t.has_res(x, y, res) && self.res_share(t, Rect::new(x - 2, y - 2, 5, 5), res) >= 0.5 && self.free(t, Rect::new(x - 2, y - 2, 5, 5)) {
                found = Some(i);
                break;
            }
            if dist[i] >= reach { continue; }
            for (dx, dy) in DIRS {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 1 || ny < 1 || nx >= self.w - 1 || ny >= self.h - 1 { continue; }
                let j = (ny * self.w + nx) as usize;
                if dist[j] != u32::MAX || t.water(nx, ny) || self.taken[j] != NONE || self.road[j] > 0 { continue; }
                dist[j] = dist[i] + 1;
                from[j] = i as u32;
                queue.push_back(j);
            }
        }
        let Some(mut i) = found else { return false };
        // Back along the way, as far as the edge of the patch (the lane stops at the field gate).
        let mut path = Vec::new();
        while dist[i] > 0 { path.push(i); i = from[i] as usize; }
        path.reverse();
        let stop = path.len().saturating_sub(3).max(1);
        let age = self.streets;
        self.streets += 1;
        for &k in path.iter().take(stop) {
            let p = ((k as i32) % self.w, (k as i32) / self.w);
            self.lay(p, 70, age);
        }
        true
    }

    // ------------------------------------------------------------ lots

    /// Is every tile of `r` dry, in the map, off the roads and in no lot?
    pub fn free(&self, t: &Terrain, r: Rect) -> bool {
        if r.x < 0 || r.y < 0 || r.x + r.w > self.w || r.y + r.h > self.h || r.w <= 0 || r.h <= 0 { return false; }
        for y in r.y..r.y + r.h {
            for x in r.x..r.x + r.w {
                let i = (y * self.w + x) as usize;
                if self.road[i] > 0 || self.taken[i] != NONE || t.ground[i] == ground::WATER { return false; }
            }
        }
        true
    }
    pub fn res_share(&self, t: &Terrain, r: Rect, res: usize) -> f32 {
        let mut n = 0;
        let mut all = 0;
        for y in r.y..r.y + r.h { for x in r.x..r.x + r.w { all += 1; if t.has_res(x, y, res) { n += 1; } } }
        n as f32 / all.max(1) as f32
    }

    /// Gather the places along the roads where a lot could front them, ring by ring out from the middle.
    pub fn index_slots(&mut self, t: &Terrain, rng: &mut Rng) {
        let rings = (((self.w.max(self.h)) as f32 * 0.75) / RING) as usize + 2;
        let mut out: Vec<Vec<Slot>> = vec![Vec::new(); rings];
        for &(x, y) in &self.road_tiles {
            if t.water(x, y) { continue; }
            for d in DIRS {
                let (nx, ny) = (x + d.0, y + d.1);
                if self.ix(nx, ny).is_none() || self.is_road(nx, ny) || self.is_taken(nx, ny) || t.water(nx, ny) { continue; }
                let k = ((self.dist((x, y)) / RING) as usize).min(rings - 1);
                out[k].push(Slot { door: (x, y), dir: d });
            }
        }
        for r in out.iter_mut() { rng.shuffle(r); }
        self.rings = out;
    }

    fn rect_for(s: Slot, frontage: i32, depth: i32, off: i32) -> Rect {
        let (x, y) = s.door;
        match s.dir {
            (0, -1) => Rect::new(x - off, y - depth, frontage, depth),
            (0, 1) => Rect::new(x - off, y + 1, frontage, depth),
            (-1, 0) => Rect::new(x - depth, y - off, depth, frontage),
            _ => Rect::new(x + 1, y - off, depth, frontage),
        }
    }

    /// Find and take a lot for a building. None if no slot along the roads will hold it.
    pub fn place(&mut self, t: &Terrain, want: &Want) -> Option<usize> {
        if self.rings.is_empty() { return None; }
        let k0 = ((want.dist / RING) as usize).min(self.rings.len() - 1);
        let n = self.rings.len();
        let mut order = vec![k0];
        for d in 1..n { if k0 + d < n { order.push(k0 + d); } if k0 >= d { order.push(k0 - d); } }
        for k in order {
            let mut i = 0;
            while i < self.rings[k].len() {
                let s = self.rings[k][i];
                let front = (s.door.0 + s.dir.0, s.door.1 + s.dir.1);
                if self.is_taken(front.0, front.1) || self.is_road(front.0, front.1) { self.rings[k].swap_remove(i); continue; }
                if let Some(res) = want.res { if !t.has_res(front.0, front.1, res) { i += 1; continue; } }
                for &(a, b) in &want.dims {
                    for (f, d) in [(a, b), (b, a)] {
                        for off in [f / 2, 0, f - 1] {
                            let r = Self::rect_for(s, f, d, off);
                            if !self.free(t, r) { continue; }
                            if let Some(res) = want.res { if self.res_share(t, r, res) < want.res_share { continue; } }
                            self.rings[k].swap_remove(i);
                            return Some(self.take(r, s.door));
                        }
                    }
                }
                i += 1;
            }
        }
        None
    }

    /// Mark a lot as taken.
    pub fn take(&mut self, r: Rect, door: (i32, i32)) -> usize {
        let id = self.lots.len();
        for y in r.y..r.y + r.h { for x in r.x..r.x + r.w { if let Some(i) = self.ix(x, y) { self.taken[i] = id as u32; } } }
        let age = self.ix(door.0, door.1).map(|i| self.age[i]).filter(|a| *a != NONE).unwrap_or(self.streets);
        self.lots.push(Lot { rect: r, door, age });
        id
    }

    /// The nearest road tile to a point, within `reach` tiles (a spiral search).
    pub fn nearest_road(&self, p: (i32, i32), reach: i32) -> Option<(i32, i32)> {
        for r in 0..=reach {
            let mut best: Option<((i32, i32), i32)> = None;
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx.abs() != r && dy.abs() != r { continue; }
                    let q = (p.0 + dx, p.1 + dy);
                    if self.is_road(q.0, q.1) { let d = dx * dx + dy * dy; if best.is_none_or(|b| d < b.1) { best = Some((q, d)); } }
                }
            }
            if let Some((q, _)) = best { return Some(q); }
        }
        None
    }

    /// A lot in open country where resource `res` lies, at least `min_dist` from the crossing where it can be (any
    /// distance otherwise), its door the nearest road. Looks at a bounded number of tiles picked at random.
    pub fn wild_lot(&mut self, t: &Terrain, rng: &mut Rng, res: usize, min_dist: f32, dims: (i32, i32)) -> Option<usize> {
        let mut best: Option<(Rect, (i32, i32), f32)> = None;
        for _ in 0..4000 {
            let (x, y) = (rng.int(1, self.w - 2), rng.int(1, self.h - 2));
            if !t.has_res(x, y, res) || self.is_taken(x, y) || self.is_road(x, y) { continue; }
            let r = Rect::new(x - dims.0 / 2, y - dims.1 / 2, dims.0, dims.1);
            if !self.free(t, r) || self.res_share(t, r, res) < 0.35 { continue; }
            let Some(door) = self.nearest_road(r.centre(), 30) else { continue };
            let d = self.dist((x, y));
            // Beyond the town and near a road is best.
            let score = if d >= min_dist { 1000.0 - d } else { d };
            if best.is_none_or(|b| score > b.2) { best = Some((r, door, score)); }
            if d >= min_dist && best.is_some() && rng.chance(0.05) { break; }
        }
        let (r, door, _) = best?;
        Some(self.take(r, door))
    }
}
