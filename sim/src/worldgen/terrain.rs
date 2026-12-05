//! The lie of the land: height, water and ground, and where each of the codex's resources lies.
//!
//! Every map is drawn from the seed: a rolling plain of noise, perhaps a river crossing it, a sea along one
//! side, a lake, hills rising somewhere near the middle. What a given seed gets is chance; the town is then
//! founded wherever on it a first crossing suits.
use crate::codex::Codex;
use crate::rng::Rng;
use crate::space::ground;

/// How the land lies, as the summary names it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Landform {
    pub river: bool,
    pub sea: bool,
    pub lake: bool,
    /// 0..1: how hilly.
    pub hills: f32,
}
impl Landform {
    pub fn name(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if self.hills > 0.6 { parts.push("hill"); }
        if self.river { parts.push("river"); }
        if self.sea { parts.push("coast"); }
        if self.lake { parts.push("lake"); }
        if parts.is_empty() { parts.push("plain"); }
        parts.join("-")
    }
}

/// The land as worldgen works with it (floats; written into the `Map` at the end).
pub struct Terrain {
    pub w: i32,
    pub h: i32,
    /// -1..1.
    pub height: Vec<f32>,
    pub ground: Vec<u8>,
    /// Tiles of a river (bridgeable), as against standing water.
    pub river: Vec<bool>,
    /// Steps to the nearest water (capped).
    pub to_water: Vec<u16>,
    /// Bit `r` set where resource `r` lies (the first 32 resources).
    pub res: Vec<u32>,
    pub form: Landform,
}

impl Terrain {
    #[inline]
    pub fn ix(&self, x: i32, y: i32) -> Option<usize> { if x >= 0 && y >= 0 && x < self.w && y < self.h { Some((y * self.w + x) as usize) } else { None } }
    #[inline]
    pub fn water(&self, x: i32, y: i32) -> bool { self.ix(x, y).map(|i| self.ground[i] == ground::WATER).unwrap_or(true) }
    #[inline]
    pub fn has_res(&self, x: i32, y: i32, r: usize) -> bool { r < 32 && self.ix(x, y).is_some_and(|i| self.res[i] & (1 << r) != 0) }
}

// ------------------------------------------------------------ noise

#[inline]
fn hash(seed: u64, x: i32, y: i32) -> f32 {
    let mut h = seed ^ (x as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    h ^= h >> 33;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// Smooth value noise, 0..1.
fn value(seed: u64, x: f32, y: f32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (ix, iy) = (x0 as i32, y0 as i32);
    let a = hash(seed, ix, iy);
    let b = hash(seed, ix + 1, iy);
    let c = hash(seed, ix, iy + 1);
    let d = hash(seed, ix + 1, iy + 1);
    let top = a + (b - a) * sx;
    let bot = c + (d - c) * sx;
    top + (bot - top) * sy
}

/// Fractal noise, about -1..1, with features about `scale` tiles across.
pub fn fbm(seed: u64, x: f32, y: f32, scale: f32, octaves: u32) -> f32 {
    let (mut amp, mut freq, mut sum, mut norm) = (1.0f32, 1.0 / scale.max(1.0), 0.0f32, 0.0f32);
    for o in 0..octaves {
        sum += amp * (value(seed.wrapping_add(o as u64 * 7919), x * freq, y * freq) * 2.0 - 1.0);
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / norm.max(1e-6)
}

// ------------------------------------------------------------ the land

/// Below this the land is under standing water.
pub(super) const SEA_LEVEL: f32 = -0.42;

/// Raise the land for a town of the given map size.
pub fn raise(rng: &mut Rng, side_w: i32, side_h: i32) -> Terrain {
    let (w, h) = (side_w, side_h);
    let n = (w * h) as usize;
    let seed = rng.next_u64();
    let side = w.min(h) as f32;
    let form = Landform {
        river: rng.chance(0.5),
        sea: rng.chance(0.32),
        lake: false,
        hills: rng.f32().powf(1.3),
    };
    let form = Landform { lake: !form.sea && rng.chance(0.3), ..form };
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let mut height = vec![0.0f32; n];
    // Hills: a rise somewhere near the middle (a hill town), a ridge, or nothing much.
    let hill_at = (cx + rng.range(-0.25, 0.25) * side, cy + rng.range(-0.25, 0.25) * side);
    let hill_r = side * rng.range(0.18, 0.4);
    // The sea lies along one side.
    let sea_dir = rng.range(0.0, std::f32::consts::TAU);
    let (sdx, sdy) = (sea_dir.cos(), sea_dir.sin());
    let shore = rng.range(0.42, 0.75);
    // A lake off to one side of the middle.
    let lake_a = rng.range(0.0, std::f32::consts::TAU);
    let lake_d = side * rng.range(0.22, 0.38);
    let lake_at = (cx + lake_a.cos() * lake_d, cy + lake_a.sin() * lake_d);
    let lake_r = side * rng.range(0.06, 0.12);
    let rough = 0.35 + 0.35 * form.hills;
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32, y as f32);
            let mut v = rough * fbm(seed, fx, fy, side / 3.0, 5);
            if form.hills > 0.05 {
                let d = ((fx - hill_at.0).powi(2) + (fy - hill_at.1).powi(2)).sqrt() / hill_r;
                v += form.hills * 0.75 * (-d * d).exp();
            }
            if form.sea {
                let along = ((fx - cx) * sdx + (fy - cy) * sdy) / (side / 2.0) + 0.12 * fbm(seed ^ 0x5ea, fx, fy, side / 4.0, 3);
                if along > shore { v -= (along - shore) * 3.0; }
            }
            if form.lake {
                let d = ((fx - lake_at.0).powi(2) + (fy - lake_at.1).powi(2)).sqrt() / lake_r + 0.3 * fbm(seed ^ 0x1a4e, fx, fy, lake_r, 2);
                if d < 1.6 { v -= 0.9 * (1.6 - d).min(1.0); }
            }
            height[(y * w + x) as usize] = v.clamp(-1.0, 1.0);
        }
    }
    let mut ground_v = vec![ground::OPEN; n];
    for i in 0..n { if height[i] < SEA_LEVEL { ground_v[i] = ground::WATER; } }
    let mut river = vec![false; n];
    if form.river {
        // From one edge to the far one, passing the middle a little to one side, winding as it goes.
        let a0 = rng.range(0.0, std::f32::consts::TAU);
        let edge = |a: f32| -> (f32, f32) {
            let (dx, dy) = (a.cos(), a.sin());
            let t = (cx / dx.abs().max(1e-3)).min(cy / dy.abs().max(1e-3));
            (cx + dx * t, cy + dy * t)
        };
        let start = edge(a0);
        let end = edge(a0 + std::f32::consts::PI + rng.range(-0.5, 0.5));
        let off = side * rng.range(0.06, 0.16) * if rng.chance(0.5) { 1.0 } else { -1.0 };
        let (mx, my) = ((start.0 + end.0) / 2.0, (start.1 + end.1) / 2.0);
        let (lx, ly) = { let (dx, dy) = (end.0 - start.0, end.1 - start.1); let l = (dx * dx + dy * dy).sqrt().max(1.0); (-dy / l, dx / l) };
        let mid = (mx + lx * off, my + ly * off);
        let width = 1.0 + side / 160.0;
        let wind = side * rng.range(0.02, 0.05);
        let steps = (side * 4.0) as i32;
        let rs = rng.next_u64();
        for k in 0..=steps {
            let t = k as f32 / steps as f32;
            // A quadratic through the three points, wound by noise across its line.
            let (ax, ay) = ((1.0 - t) * (1.0 - t) * start.0 + 2.0 * t * (1.0 - t) * (2.0 * mid.0 - 0.5 * (start.0 + end.0)) + t * t * end.0, (1.0 - t) * (1.0 - t) * start.1 + 2.0 * t * (1.0 - t) * (2.0 * mid.1 - 0.5 * (start.1 + end.1)) + t * t * end.1);
            let wob = wind * fbm(rs, t * side, 0.0, side / 6.0, 3) * 2.0;
            let (px, py) = (ax + lx * wob, ay + ly * wob);
            let r = width * (0.8 + 0.4 * value(rs ^ 9, t * 20.0, 0.0));
            let ri = r.ceil() as i32;
            for dy in -ri..=ri {
                for dx in -ri..=ri {
                    if (dx * dx + dy * dy) as f32 > r * r { continue; }
                    let (x, y) = (px.round() as i32 + dx, py.round() as i32 + dy);
                    if x >= 0 && y >= 0 && x < w && y < h {
                        let i = (y * w + x) as usize;
                        river[i] = true;
                        ground_v[i] = ground::WATER;
                    }
                }
            }
        }
    }
    // Distance to water, by a breadth-first walk out from every wet tile.
    let mut to_water = vec![u16::MAX; n];
    let mut queue: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
    for i in 0..n { if ground_v[i] == ground::WATER { to_water[i] = 0; queue.push_back(i); } }
    while let Some(i) = queue.pop_front() {
        let d = to_water[i];
        if d >= 40 { continue; }
        let (x, y) = ((i as i32) % w, (i as i32) / w);
        for (nx, ny) in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
            if nx < 0 || ny < 0 || nx >= w || ny >= h { continue; }
            let j = (ny * w + nx) as usize;
            if to_water[j] == u16::MAX { to_water[j] = d + 1; queue.push_back(j); }
        }
    }
    // Rivers cut valleys: the land near one lies lower.
    if form.river {
        for i in 0..n { if !river[i] && to_water[i] < 14 { height[i] = (height[i] - 0.18 * (1.0 - to_water[i] as f32 / 14.0)).max(SEA_LEVEL + 0.02); } }
    }
    // Ground kinds.
    let cover_seed = rng.next_u64();
    let stone_seed = rng.next_u64();
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if ground_v[i] == ground::WATER { continue; }
            let v = height[i];
            let near = to_water[i];
            let cover = fbm(cover_seed, x as f32, y as f32, side / 6.0, 3);
            let stone = fbm(stone_seed, x as f32, y as f32, side / 8.0, 3);
            ground_v[i] = if v < SEA_LEVEL + 0.12 || (near <= 2 && v < 0.0) {
                ground::WET
            } else if v > 0.55 || (v > 0.3 && stone > 0.35) {
                ground::ROUGH
            } else if cover > 0.28 && v > -0.25 {
                ground::COVER
            } else {
                ground::OPEN
            };
        }
    }
    Terrain { w, h, height, ground: ground_v, river, to_water, res: vec![0; n], form }
}

/// Lay each resource on the land as patches: as much of it as its abundance says, in as many patches as its
/// patchiness says, on the ground it likes (-1 wet lowland .. +1 high dry ground).
pub fn lay_resources(t: &mut Terrain, codex: &Codex, rng: &mut Rng) {
    let land: Vec<usize> = (0..t.ground.len()).filter(|i| t.ground[*i] != ground::WATER).collect();
    if land.is_empty() { return; }
    let scale = (land.len() as f32 / 40_000.0).clamp(0.15, 6.0);
    for (ri, r) in codex.resources.iter().enumerate().take(32) {
        let bit = 1u32 << ri;
        let target = (r.abundance.clamp(0.0, 0.6) * land.len() as f32).max(12.0);
        let patches = (1.0 + r.patchiness.clamp(0.0, 1.0) * 10.0 * scale).round().max(1.0) as usize;
        let per = (target / patches as f32).max(6.0);
        let want_h = r.ground.clamp(-1.0, 1.0) * 0.5;
        let wet_lover = r.ground < -0.4;
        for _ in 0..patches {
            // Where it starts: the best of a few tiles for its liking.
            let mut best = (f32::MIN, land[0]);
            for _ in 0..24 {
                let i = land[rng.index(land.len())];
                let mut fit = -(t.height[i] - want_h).abs() * 3.0 + rng.range(0.0, 0.6);
                if wet_lover { fit -= t.to_water[i].min(30) as f32 * 0.05; }
                if fit > best.0 { best = (fit, i); }
            }
            // How it spreads: tile by tile from there, by the same liking, with chance.
            let mut frontier = vec![best.1];
            let mut placed = 0.0f32;
            let mut tries = 0;
            while placed < per && !frontier.is_empty() && tries < (per as usize) * 6 + 50 {
                tries += 1;
                let k = rng.index(frontier.len());
                let i = frontier.swap_remove(k);
                if t.res[i] & bit != 0 || t.ground[i] == ground::WATER { continue; }
                let fit = (t.height[i] - want_h).abs();
                if fit > 0.45 && rng.chance(0.7) { continue; }
                t.res[i] |= bit;
                placed += 1.0;
                let (x, y) = ((i as i32) % t.w, (i as i32) / t.w);
                for (nx, ny) in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                    if let Some(j) = t.ix(nx, ny) { if t.res[j] & bit == 0 { frontier.push(j); } }
                }
            }
        }
    }
}
