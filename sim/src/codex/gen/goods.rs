//! What the land holds, the goods made from it, and the ways of making them.
//!
//! The land comes first: a handful of resources, each giving a few raw
//! goods. Then each form the world is to have (`kinds`) is made in turn from
//! what exists so far, by one of the form's routes, so that what cloth is
//! woven of and what tools are edged with differ from world to world. Further
//! variants of a form are made from other stuffs (substitutes in use), and
//! goods are given further recipes from other inputs (substitutes in making).
use super::*;
use K::*;

/// A route chosen and its slots filled.
struct Fill {
    ri: usize,
    ins: Vec<(GoodId, f32)>,
    heat: Option<GoodId>,
    founding: bool,
    local: bool,
}

fn round2(x: f32) -> f32 {
    (x * 100.0).round() / 100.0
}

/// How many times the quantities in `kinds` a batch is: sets how much a few hours' work yields, and so
/// how near the planner's scaling of hours comes to leaving them alone.
const BATCH: f32 = 1.4;

// ------------------------------------------------------------------ the land

/// Which raw forms each kind of holding may give, and how readily.
fn natures(kind: ResKind, strange: f32) -> Vec<(K, f32)> {
    match kind {
        ResKind::Soil => vec![(Root, 3.0), (Grain, 3.0), (Fruit, 2.0), (Leaf, 2.0), (Reed, 2.0), (Fungus, 1.0)],
        ResKind::Stand => vec![(Wood, 4.0), (Fruit, 2.0), (Leaf, 2.0), (Sap, 2.0), (Fungus, 2.0), (Reed, 1.0)],
        ResKind::Seam => vec![(Stone, 3.0), (Clay, 3.0), (Ore, 3.0), (Sand, 2.0), (Peat, 2.0), (Salt, 1.5), (Potent, 2.0 * strange)],
        ResKind::Water => vec![(Fish, 3.0), (Water, 3.0), (Reed, 2.0), (Salt, 1.5), (Clay, 1.0), (Sand, 1.0)],
        ResKind::Run => vec![(Beast, 4.0), (Fleece, 3.0), (Sap, 1.0)],
        ResKind::Air => vec![(Potent, 5.0), (Water, 0.5)],
    }
}

/// How strongly what the land gives of each kind of food rises and falls through the year (the range the strength
/// of its season is drawn from, `season_pattern`, whose shape also deepens with the world's coldest season, as
/// plant foods die back where winters are hard: Binford 2001), from what foragers are recorded to find:
///  * roots and tubers are there all year, the food people fall back on when others fail (Hadza tubers are
///    continuously available, Marlowe & Berbesque 2009): weak;
///  * game is hunted all year, best when beasts gather (the share of meat in the Hadza diet runs from about a
///    tenth to over half through the year, Marlowe & Berbesque 2009): moderate;
///  * fish run in their seasons but are taken through most of the year: moderate;
///  * fruits, berries, seeds and honey come in a few months and are scarce or gone the rest (berries
///    "super-abundant" in season; honey scarce five to seven months of the year; Marlowe & Berbesque 2009): strong;
///  * greens and fungi with the rains: between.
fn food_season(k: K) -> Option<(f32, f32)> {
    match k {
        Root => Some((0.05, 0.2)),
        Beast => Some((0.1, 0.35)),
        Fish => Some((0.15, 0.5)),
        Grain | Fruit | Sap => Some((0.7, 1.1)),
        Leaf | Fungus => Some((0.5, 0.9)),
        _ => None,
    }
}

/// Output through the year for work on a holding: best in the weather it likes, and the more so the stronger its season.
fn season_pattern(g: &mut Gen, strength: f32) -> Vec<f32> {
    let likes = g.rng.range(-0.4, 0.6);
    // Its best season is the one whose weather suits it; the further round the year from that, and the worse the weather, the less it gives.
    let n = g.c.seasons.len();
    let peak = (0..n).min_by(|a, b| (g.c.seasons[*a].harshness - likes).abs().total_cmp(&(g.c.seasons[*b].harshness - likes).abs())).unwrap_or(0);
    let mut v: Vec<f32> = (0..n)
        .map(|i| {
            let round = (i as i32 - peak as i32).unsigned_abs().min((n as i32 - (i as i32 - peak as i32).abs()).unsigned_abs()) as f32;
            (-strength * (2.2 * (g.c.seasons[i].harshness - g.c.seasons[peak].harshness).abs() + 1.6 * round)).exp().max(0.04)
        })
        .collect();
    let mean: f32 = v.iter().zip(&g.c.seasons).map(|(x, s)| x * s.days as f32).sum::<f32>() / crate::types::DAYS_PER_YEAR as f32;
    for x in v.iter_mut() {
        *x = round2(*x / mean);
    }
    // Rounding must not move the year's mean: the last season takes up the slack.
    let rest: f32 = v.iter().zip(&g.c.seasons).take(n - 1).map(|(x, s)| x * s.days as f32).sum();
    v[n - 1] = ((crate::types::DAYS_PER_YEAR as f32 - rest) / g.c.seasons[n - 1].days as f32).max(0.0);
    v
}

pub(crate) fn land(g: &mut Gen) {
    let n = g.opt.goods as f32;
    let n_res = g.rng.int(3 + (n / 60.0) as i32, (5 + (n / 30.0) as i32).min(10)) as usize;
    let strange = if g.strange < 0.05 { 0.0 } else { g.strange };
    let mut kinds = vec![ResKind::Soil, ResKind::Seam, if g.rng.chance(0.6) { ResKind::Stand } else { ResKind::Soil }];
    let all = [ResKind::Soil, ResKind::Stand, ResKind::Seam, ResKind::Water, ResKind::Run, ResKind::Air];
    while kinds.len() < n_res {
        let i = g.weighted(&[3.0, 3.0, 3.0, 2.5, 2.5, 4.0 * strange]);
        kinds.push(all[i]);
    }
    g.rng.shuffle(&mut kinds);

    // The raw goods: at least one from each holding, the rest where they fall.
    let foreign_n = [0usize, 0, 0, 1, 1, 1, 1, 2, 2][g.rng.index(9)];
    let n_raw = ((n * (0.11 + 0.07 * g.broad)).round() as usize).clamp(n_res + 2, 26).saturating_sub(foreign_n).max(n_res + 1);
    let mut raws: Vec<(usize, K)> = Vec::new();
    let draw = |g: &mut Gen, raws: &Vec<(usize, K)>, r: usize, kinds: &Vec<ResKind>| -> Option<K> {
        let table: Vec<(K, f32)> = natures(kinds[r], strange).into_iter().filter(|(k, w)| *w > 0.0 && !raws.contains(&(r, *k))).collect();
        if table.is_empty() {
            return None;
        }
        let w: Vec<f32> = table.iter().map(|t| t.1).collect();
        Some(table[g.weighted(&w)].0)
    };
    for r in 0..n_res {
        if let Some(k) = draw(g, &raws, r, &kinds) {
            raws.push((r, k));
        }
    }
    let mut tries = 0;
    while raws.len() < n_raw && tries < 200 {
        tries += 1;
        let r = g.rng.index(n_res);
        if raws.iter().filter(|x| x.0 == r).count() >= 4 {
            continue;
        }
        if let Some(k) = draw(g, &raws, r, &kinds) {
            raws.push((r, k));
        }
    }
    // Whatever else the land holds, people must be able to eat, build, burn and clothe themselves from it.
    let has = |raws: &Vec<(usize, K)>, set: &[K]| raws.iter().filter(|x| set.contains(&x.1)).count();
    let home = |kinds: &Vec<ResKind>, k: ResKind| kinds.iter().position(|x| *x == k);
    let soil = home(&kinds, ResKind::Soil).unwrap_or(0);
    let seam = home(&kinds, ResKind::Seam).unwrap_or(0);
    while has(&raws, &[Root, Grain, Fruit, Fungus]) < 2 {
        let k = [Root, Grain, Fruit][g.rng.index(3)];
        if !raws.contains(&(soil, k)) {
            raws.push((soil, k));
        }
    }
    if has(&raws, &[Root, Grain, Fungus]) == 0 {
        raws.push((soil, if g.rng.chance(0.5) { Root } else { Grain }));
    }
    // And game: no people has lived by plants alone (animal foods are a third to two thirds of what foragers eat,
    // Cordain et al. 2000). It ranges over open grazing, else the woods, else the open ground.
    if has(&raws, &[Beast]) == 0 {
        let at = home(&kinds, ResKind::Run).or(home(&kinds, ResKind::Stand)).unwrap_or(soil);
        raws.push((at, Beast));
    }
    if has(&raws, &[Wood, Reed]) == 0 {
        match home(&kinds, ResKind::Stand) {
            Some(st) if g.rng.chance(0.7) => raws.push((st, Wood)),
            _ => raws.push((soil, Reed)),
        }
    }
    if has(&raws, &[Stone, Clay]) == 0 {
        raws.push((seam, if g.rng.chance(0.5) { Stone } else { Clay }));
    }
    if has(&raws, &[Reed, Fleece, Leaf]) == 0 {
        raws.push((soil, if g.rng.chance(0.5) { Leaf } else { Reed }));
    }
    if has(&raws, &[Leaf, Fungus, Root, Sap, Fruit]) == 0 {
        raws.push((soil, Leaf));
    }
    if strange > 0.0 && has(&raws, &[Potent]) == 0 && g.rng.chance((0.35 + strange).min(1.0)) {
        raws.push((home(&kinds, ResKind::Air).unwrap_or(seam), Potent));
    }
    // A raw good or two that nobody here yet knows how to win.
    let essentials: [&[K]; 7] = [&[Root, Grain, Fruit, Fungus], &[Root, Grain, Fungus], &[Wood, Reed], &[Stone, Clay], &[Reed, Fleece, Leaf], &[Leaf, Fungus, Root, Sap, Fruit], &[Beast]];
    let mut hidden: Vec<usize> = Vec::new();
    let n_hidden = [0usize, 0, 1, 1, 1, 2, 2][g.rng.index(7)];
    let mut order: Vec<usize> = (0..raws.len()).collect();
    g.rng.shuffle(&mut order);
    for i in order {
        if hidden.len() >= n_hidden {
            break;
        }
        let ok = essentials.iter().enumerate().all(|(e, set)| {
            let left = raws.iter().enumerate().filter(|(j, x)| *j != i && !hidden.contains(j) && set.contains(&x.1)).count();
            left >= if e == 0 { 2 } else { 1 }
        });
        // A holding must keep something that can be worked from the first day.
        let alone = raws.iter().enumerate().filter(|(j, x)| x.0 == raws[i].0 && *j != i && !hidden.contains(j)).count() == 0;
        if ok && !alone {
            hidden.push(i);
        }
    }

    // The holdings themselves.
    let scarce = g.rng.index(n_res);
    for r in 0..n_res {
        let rng = &mut g.rng;
        let (nouns, adjs, ground, abundance, patchiness, renewal): (&[&'static str], &[&str], (f32, f32), (f32, f32), (f32, f32), (f32, f32)) = match kinds[r] {
            ResKind::Soil => (&["loam", "earth", "silt-land", "marl"], &["black", "red", "pale", "sour", "ashy", "deep"], (-0.6, 0.3), (0.08, 0.25), (0.2, 0.5), (0.5, 2.0)),
            ResKind::Stand => (&["hanging wood", "thicket", "grove of great stalks", "tangle-wood", "drowned wood"], &["old", "dark", "silver", "dripping", "wind-bent"], (-0.2, 0.8), (0.05, 0.2), (0.3, 0.6), (0.2, 1.0)),
            ResKind::Seam => (&["outcrop", "seam", "bed", "lode", "scree"], &["broken", "deep", "banded", "weathered", "narrow"], (0.2, 1.0), (0.01, 0.06), (0.6, 0.95), (0.0, 0.0)),
            ResKind::Water => (&["slow river", "chain of spring-pools", "tidal flat", "mere", "seep"], &["cold", "brown", "clear", "warm", "reed-choked"], (-1.0, -0.5), (0.02, 0.08), (0.4, 0.8), (1.0, 3.0)),
            ResKind::Run => (&["grazing", "warren-heath", "roosting-crag", "herd-plain"], &["open", "wide", "stony", "windy", "high"], (-0.2, 0.7), (0.1, 0.3), (0.2, 0.5), (0.3, 1.0)),
            ResKind::Air => (&["hollow where a mist gathers", "ridge where the wind hums", "ring of ground that glows at night", "cleft that breathes", "field of standing lights"], &["lonely", "old", "shunned", "quiet", "high"], (-0.5, 1.0), (0.004, 0.02), (0.85, 0.98), (0.0, 1.0)),
        };
        let noun = nouns[rng.index(nouns.len())];
        let adj = adjs[rng.index(adjs.len())];
        let gr = round2(rng.range(ground.0, ground.1));
        let lie = if gr < -0.35 { "on the low wet ground" } else if gr > 0.4 { "on the high dry ground" } else { "on the middle ground" };
        let mut ab = rng.range(abundance.0, abundance.1);
        if r == scarce && rng.chance(0.7) {
            // One holding in most worlds is rare enough that whoever has it has the trade.
            ab *= 0.3;
        }
        let renew = if kinds[r] == ResKind::Seam && rng.chance(0.75) { 0.0 } else { round2(rng.range(renewal.0, renewal.1.max(0.2))) };
        let name = g.nm.fresh(rng);
        g.c.resources.push(ResourceDef {
            id: ResourceId(r as u16),
            name: name.clone(),
            gloss: format!("{} {} {} {}", article(adj), adj, noun, lie),
            abundance: (ab * 1000.0).round() / 1000.0,
            patchiness: round2(rng.range(patchiness.0, patchiness.1)),
            ground: gr,
            renewal: renew,
            glyph: Glyph { shape: 200 + kinds[r] as u8, hue: rng.int(0, 359) as u16, tone: rng.int(0, 255) as u8, mark: rng.int(0, 255) as u8 },
        });
        g.res_kind.push(kinds[r]);
        g.res_noun.push(noun);
        let gnoun = match kinds[r] {
            ResKind::Soil => ["field", "plot", "garden-ground"][g.rng.index(3)],
            ResKind::Stand => ["cutting", "coppice", "gathering-ground"][g.rng.index(3)],
            ResKind::Seam => ["pit", "digging", "quarry"][g.rng.index(3)],
            ResKind::Water => ["weir", "fishery", "drawing-place"][g.rng.index(3)],
            ResKind::Run => ["fold", "run", "herd-ground"][g.rng.index(3)],
            ResKind::Air => ["catch-ground", "gathering-ring"][g.rng.index(2)],
        };
        let bname = g.nm.derive(&mut g.rng, &name, END_GROUND);
        let b = g.add_building(BuildingClass::Ground, bname, name, gnoun, false);
        g.grounds.push(b);
    }

    // The raw goods and the work of winning them.
    let fertility: Vec<f32> = (0..n_res).map(|_| g.rng.range(0.7, 1.4)).collect();
    let mut first_of_res: Vec<Option<RecipeId>> = vec![None; n_res];
    for (i, (r, k)) in raws.iter().copied().enumerate() {
        let founding = !hidden.contains(&i);
        let name = g.nm.fresh(&mut g.rng);
        let noun = spec(k).nouns[g.rng.index(spec(k).nouns.len())];
        let id = g.add_good(k, name.clone(), name, noun, founding, true, None);
        g.gres[id.ix()] = Some(ResourceId(r as u16));
        let strength = match food_season(k) {
            Some((lo, hi)) => g.rng.range(lo, hi),
            None => match kinds[r] {
            ResKind::Soil => g.rng.range(0.7, 1.1),
            ResKind::Stand => g.rng.range(0.2, 0.6),
            ResKind::Water => g.rng.range(0.1, 0.4),
            ResKind::Run => g.rng.range(0.1, 0.5),
            ResKind::Seam => if g.rng.chance(0.7) { 0.0 } else { 0.2 },
            ResKind::Air => g.rng.range(0.5, 1.0),
            },
        };
        let season = if strength > 0.0 { season_pattern(g, strength) } else { vec![1.0; g.c.seasons.len()] };
        let hours = round2(4.0 * g.rng.range(0.8, 1.25));
        let craft = if g.rng.chance(0.5) { Craft::Land } else { Craft::Common };
        let labour = g.labour(craft, hours);
        let out = round2(BATCH * raw_yield(k) * fertility[r] * g.rng.range(0.85, 1.2));
        let rec = Recipe {
            id: RecipeId(0),
            name: String::new(),
            building: g.grounds[r],
            site: Some((ResourceId(r as u16), 1.0)),
            inputs: Vec::new(),
            tools: Vec::new(),
            labour,
            outputs: vec![(id, out)],
            overhead_hours: round2(g.rng.range(0.0, 0.5)),
            season,
            nuisance: Vec::new(),
            tech: None,
        };
        let rid = g.add_recipe(rec, founding, "gathered", craft, None, false);
        g.gmade[id.ix()] = Some(rid);
        // Now and then what is won from a holding comes up together with something else there.
        match first_of_res[r] {
            None => first_of_res[r] = Some(rid),
            Some(first) => {
                if g.rng.chance(0.3) && (founding || !g.rfound[first.ix()]) && g.c.recipes[first.ix()].outputs.len() < 2 {
                    g.c.recipes[first.ix()].outputs.push((id, round2(out * 0.3)));
                }
            }
        }
    }
    // What the traders bring that this land has not got at all.
    let pool = [Ore, Sand, Salt, Sap, Fleece, Peat, Stone, Potent];
    for _ in 0..foreign_n {
        let absent: Vec<K> = pool.iter().copied().filter(|k| !g.has_kind(*k) && (*k != Potent || strange > 0.3)).collect();
        if absent.is_empty() {
            break;
        }
        let k = absent[g.rng.index(absent.len())];
        let name = g.nm.fresh(&mut g.rng);
        let noun = spec(k).nouns[g.rng.index(spec(k).nouns.len())];
        let id = g.add_good(k, name.clone(), name, noun, true, false, None);
        g.c.goods[id.ix()].tradeable = true;
        g.import_hours[id.ix()] = 4.0 / raw_yield(k) * g.rng.range(0.9, 1.8);
    }
}

// --------------------------------------------------------------- the network

fn cands(g: &Gen, kinds: &[K], founding: bool, local: bool) -> Vec<GoodId> {
    (0..g.gk.len()).filter(|i| kinds.contains(&g.gk[*i]) && (!founding || g.gfound[*i]) && (!local || g.glocal[*i])).map(|i| GoodId(i as u16)).collect()
}

/// One of the candidates, favouring what little else uses yet (so that stuffs get several uses each)
/// and, for fine work, the better grade.
fn choose(g: &mut Gen, c: &[GoodId], fine: bool, not: &[GoodId]) -> Option<GoodId> {
    let w: Vec<f32> = c
        .iter()
        .map(|x| if not.contains(x) { 0.0 } else { (1.0 / (1.0 + g.guses[x.ix()] as f32)) * if g.ggrade[x.ix()] > 0 { if fine { 6.0 } else { 0.15 } } else { 1.0 } })
        .collect();
    if w.iter().all(|x| *x <= 0.0) {
        return None;
    }
    Some(c[g.weighted(&w)])
}

/// Choose a route for a form and fill its slots from what exists. `avoid`: (route, first input) pairs
/// already taken by this form's other goods and recipes. `force`: a good that must be among the inputs.
fn fill(g: &mut Gen, k: K, founding: bool, local: bool, avoid: &[(usize, Option<GoodId>)], force: Option<GoodId>) -> Option<Fill> {
    let s = spec(k);
    let mut order: Vec<usize> = (0..s.routes.len()).collect();
    g.rng.shuffle(&mut order);
    // Strange ways are tried first in strange worlds and last in plain ones.
    let lean = g.rng.chance(g.strange);
    order.sort_by_key(|i| s.routes[*i].strange != lean);
    for ri in order {
        let rt = &s.routes[ri];
        if rt.strange && g.strange < 0.05 {
            continue;
        }
        let mut ins: Vec<(GoodId, f32)> = Vec::new();
        let mut ok = true;
        let mut forced = force.is_none();
        for (si, (kinds, q)) in rt.ins.iter().enumerate() {
            let c = cands(g, kinds, founding, local);
            let taken: Vec<GoodId> = ins.iter().map(|x| x.0).collect();
            let pick = match force {
                Some(f) if !forced && kinds.contains(&g.gk[f.ix()]) && !taken.contains(&f) => {
                    forced = true;
                    Some(f)
                }
                _ => {
                    let mut not = taken.clone();
                    if si == 0 {
                        not.extend(avoid.iter().filter(|a| a.0 == ri).filter_map(|a| a.1));
                    }
                    choose(g, &c, s.fine, &not)
                }
            };
            match pick {
                Some(p) => ins.push((p, round2(q * g.rng.range(0.8, 1.25)))),
                None if si == 0 => {
                    ok = false;
                    break;
                }
                None => {}
            }
        }
        if !ok || avoid.contains(&(ri, ins.first().map(|x| x.0))) {
            continue;
        }
        let mut heat = None;
        if rt.heat > 0.0 {
            let c = cands(g, &[Fuel], founding, local);
            heat = match force {
                Some(f) if !forced && g.gk[f.ix()] == Fuel => {
                    forced = true;
                    Some(f)
                }
                _ => choose(g, &c, false, &[]),
            };
            if heat.is_none() {
                continue;
            }
        }
        if !forced {
            continue;
        }
        let all_local = ins.iter().map(|x| x.0).chain(heat).all(|x| g.glocal[x.ix()]);
        let all_found = ins.iter().map(|x| x.0).chain(heat).all(|x| g.gfound[x.ix()]);
        return Some(Fill { ri, ins, heat, founding: founding && all_found, local: all_local });
    }
    None
}

/// The (route, first input) pairs by which goods of this form are already made.
fn taken(g: &Gen, k: K, only: Option<GoodId>) -> Vec<(usize, Option<GoodId>)> {
    let s = spec(k);
    let mut v = Vec::new();
    for (ri, r) in g.c.recipes.iter().enumerate() {
        let Some(rt) = g.rroute[ri] else { continue };
        let out = r.outputs[0].0;
        if g.gk[out.ix()] != k || only.map(|o| o != out).unwrap_or(false) {
            continue;
        }
        if let Some(ix) = s.routes.iter().position(|x| std::ptr::eq(x, rt)) {
            v.push((ix, r.inputs.first().map(|x| x.0)));
        }
    }
    v
}

/// The recipe for a filled route. By-products are joined on from what exists, or (hide, bone and the like) made anew.
fn recipe_for(g: &mut Gen, k: K, f: &Fill, out: GoodId, better: f32, room: bool) -> Recipe {
    let rt = &spec(k).routes[f.ri];
    let hours = rt.hours * g.rng.range(0.75, 1.35);
    let labour = g.labour(rt.craft, hours);
    let mut inputs: Vec<(GoodId, f32)> = f.ins.iter().map(|x| (x.0, round2(x.1 * BATCH))).collect();
    if let Some(h) = f.heat {
        inputs.push((h, round2(BATCH * rt.heat * g.rng.range(0.8, 1.25))));
    }
    let mut outputs = vec![(out, round2(BATCH * rt.out * g.rng.range(0.75, 1.35) * better))];
    for (bk, q) in rt.by {
        if !g.rng.chance(0.8) {
            continue;
        }
        let existing: Vec<GoodId> = cands(g, &[*bk], false, false).into_iter().filter(|x| (!f.founding || g.gfound[x.ix()]) && g.gfine_of[x.ix()].is_none() && *x != out).collect();
        let fresh_kind = matches!(bk, Hide | Bone | Fat);
        let by = if !existing.is_empty() && (!fresh_kind || !room || g.rng.chance(0.55)) {
            Some(existing[g.rng.index(existing.len())])
        } else if fresh_kind && room {
            let root = f.ins.first().map(|x| g.groot[x.0.ix()].clone()).unwrap_or_default();
            let name = g.nm.derive(&mut g.rng, &root, *bk as usize);
            let noun = spec(*bk).nouns[g.rng.index(spec(*bk).nouns.len())];
            let id = g.add_good(*bk, name, root, noun, f.founding, f.local, f.ins.first().map(|x| x.0));
            g.c.goods[id.ix()].tier = g.c.goods[out.ix()].tier;
            Some(id)
        } else {
            None
        };
        if let Some(b) = by {
            outputs.push((b, round2(BATCH * q * g.rng.range(0.7, 1.3))));
        }
    }
    let building = g.shop(rt.shop);
    Recipe {
        id: RecipeId(0),
        name: String::new(),
        building,
        site: None,
        inputs,
        tools: Vec::new(),
        labour,
        outputs,
        overhead_hours: round2(g.rng.range(0.0, 0.8)),
        season: Vec::new(),
        nuisance: Vec::new(),
        tech: None,
    }
}

/// What foragers eat besides plants, and how they keep food, which every world's first people know
/// (`codex::bands`): game is cut up and fish cleaned to be eaten (animal foods are a third to two thirds of forager
/// diets, Cordain et al. 2000), and food is dried or smoked to keep through the lean months, as foragers do where
/// the seasons are strong (Testart 1982; Binford 1980). Where the network left a world without these, they are
/// added: flesh from each founding beast and fish, and a food that keeps made from the founding food that rots
/// fastest that can be kept at all.
pub(crate) fn forager_food(g: &mut Gen) {
    let founding = |g: &Gen, ks: &[K]| (0..g.gk.len()).filter(|i| ks.contains(&g.gk[*i]) && g.gfound[*i]).map(|i| GoodId(i as u16)).collect::<Vec<_>>();
    let prey: Vec<GoodId> = founding(g, &[Beast, Fish]).into_iter().filter(|x| g.gres[x.ix()].is_some()).collect();
    for prey in prey {
        let cut = g.c.recipes.iter().enumerate().any(|(ri, r)| g.rfound[ri] && r.inputs.first().is_some_and(|x| x.0 == prey) && g.gk[r.outputs[0].0.ix()] == Flesh);
        if !cut {
            made_from(g, Flesh, prey);
        }
    }
    let kept = g.c.recipes.iter().enumerate().any(|(ri, r)| g.rfound[ri] && g.gk[r.outputs[0].0.ix()] == Preserve);
    if !kept {
        let mut foods = founding(g, &[Flesh, Fish, Fruit, Fungus, Root]);
        foods.sort_by(|a, b| g.c.goods[b.ix()].perish.total_cmp(&g.c.goods[a.ix()].perish).then(a.cmp(b)));
        for f in foods {
            if made_from(g, Preserve, f).is_some() {
                break;
            }
        }
    }
}

/// A new good of a form made at the founding from `input` by one of its routes that takes nothing else but heat
/// (`None` if no such route takes it).
fn made_from(g: &mut Gen, k: K, input: GoodId) -> Option<GoodId> {
    let s = spec(k);
    let f = (0..8).filter_map(|_| fill(g, k, true, false, &[], Some(input))).find(|f| f.ins.len() == 1 && f.ins[0].0 == input)?;
    let rt = &s.routes[f.ri];
    let root = g.groot[input.ix()].clone();
    let name = g.nm.derive(&mut g.rng, &root, k as usize);
    let noun = if rt.noun.is_empty() { s.nouns[g.rng.index(s.nouns.len())] } else { rt.noun };
    let id = g.add_good(k, name, root, noun, true, f.local, Some(input));
    let tier = f.ins.iter().map(|x| x.0).chain(f.heat).map(|x| g.c.goods[x.ix()].tier).max().unwrap_or(0) + 1;
    g.c.goods[id.ix()].tier = tier.min(5);
    let rec = recipe_for(g, k, &f, id, 1.0, false);
    let rid = g.add_recipe(rec, true, rt.verb, rt.craft, Some(rt), false);
    g.gmade[id.ix()] = Some(rid);
    Some(id)
}

/// A new good of a form, with its first recipe. `first`: the world's first of this form.
/// `force`: a stuff it must be made from.
fn make(g: &mut Gen, k: K, first: bool, force: Option<GoodId>) -> Option<GoodId> {
    let s = spec(k);
    let must = s.need == Need::Must && first && force.is_none();
    let hidden = match (first, s.need) {
        (true, Need::Must) => 0.0,
        (true, Need::Usual) => 0.2,
        (true, Need::Maybe) => 0.35,
        (true, Need::Strange) => 0.45,
        _ => 0.42,
    };
    let want_found = must || (!g.rng.chance(hidden) && force.map(|f| g.gfound[f.ix()]).unwrap_or(true));
    let avoid = taken(g, k, None);
    let f = match fill(g, k, want_found, must, &avoid, force) {
        Some(f) => f,
        None if must => fill(g, k, true, false, &avoid, None)?,
        None if want_found => fill(g, k, false, false, &avoid, force)?,
        None => return None,
    };
    let rt = &s.routes[f.ri];
    let principal = f.ins.first().map(|x| x.0);
    let (name, root) = match principal {
        Some(p) if g.rng.chance(0.55) => {
            let root = g.groot[p.ix()].clone();
            (g.nm.derive(&mut g.rng, &root, k as usize), root)
        }
        _ => {
            let n = g.nm.fresh(&mut g.rng);
            (n.clone(), n)
        }
    };
    let noun = if rt.noun.is_empty() { s.nouns[g.rng.index(s.nouns.len())] } else { rt.noun };
    let id = g.add_good(k, name, root, noun, f.founding, f.local, principal);
    let tier = f.ins.iter().map(|x| x.0).chain(f.heat).map(|x| g.c.goods[x.ix()].tier).max().unwrap_or(0) + 1;
    g.c.goods[id.ix()].tier = tier.min(5);
    let room = g.c.goods.len() < g.opt.goods as usize + 2;
    let rec = recipe_for(g, k, &f, id, 1.0, room);
    let by: Vec<GoodId> = rec.outputs.iter().skip(1).map(|x| x.0).collect();
    let rid = g.add_recipe(rec, f.founding, rt.verb, rt.craft, Some(rt), false);
    g.gmade[id.ix()] = Some(rid);
    for b in by {
        if g.gmade[b.ix()].is_none() {
            g.gmade[b.ix()] = Some(rid);
        }
    }
    Some(id)
}

/// A better grade of a stuff, made from the stuff itself.
fn make_fine(g: &mut Gen, src: GoodId) -> Option<GoodId> {
    let k = g.gk[src.ix()];
    let (verb, extra, heat) = refinement(k)?;
    let made = g.gmade[src.ix()]?;
    let founding = g.gfound[src.ix()] && g.rng.chance(0.5);
    let mut inputs = vec![(src, round2(BATCH * g.rng.range(1.15, 1.4)))];
    let c = cands(g, extra, founding, false);
    if let Some(x) = choose(g, &c, false, &[src]) {
        inputs.push((x, round2(BATCH * g.rng.range(0.2, 0.5))));
    }
    if heat > 0.0 {
        let c = cands(g, &[Fuel], founding, false);
        if let Some(f) = choose(g, &c, false, &[]) {
            inputs.push((f, round2(BATCH * heat * g.rng.range(0.8, 1.25))));
        }
    }
    let root = g.groot[src.ix()].clone();
    let name = g.nm.derive(&mut g.rng, &root, END_FINE);
    let id = g.add_good(k, name, root, g.gnoun[src.ix()], founding, g.glocal[src.ix()] && inputs.iter().all(|x| g.glocal[x.0.ix()]), Some(src));
    g.ggrade[id.ix()] = 1;
    g.gfine_of[id.ix()] = Some(src);
    g.c.goods[id.ix()].tier = (inputs.iter().map(|x| g.c.goods[x.0.ix()].tier).max().unwrap_or(0) + 1).min(5);
    let craft = g.rcraft[made.ix()];
    let hours = g.rng.range(2.0, 4.0);
    let rec = Recipe {
        id: RecipeId(0),
        name: String::new(),
        building: g.c.recipes[made.ix()].building,
        site: None,
        inputs,
        tools: Vec::new(),
        labour: g.labour(craft, hours),
        outputs: vec![(id, BATCH)],
        overhead_hours: round2(g.rng.range(0.0, 0.8)),
        season: Vec::new(),
        nuisance: Vec::new(),
        tech: None,
    };
    let rid = g.add_recipe(rec, founding, verb, craft, None, false);
    g.gmade[id.ix()] = Some(rid);
    Some(id)
}

/// A further way of making a good that has one already. `force`: a stuff the new way must use.
pub(crate) fn alternate(g: &mut Gen, good: GoodId, force: Option<GoodId>, allow_founding: bool) -> Option<RecipeId> {
    let k = g.gk[good.ix()];
    if g.gfine_of[good.ix()].is_some() || spec(k).routes.is_empty() {
        return None;
    }
    let avoid = taken(g, k, Some(good));
    let forced_found = force.map(|f| g.gfound[f.ix()]).unwrap_or(true);
    let want_found = allow_founding && g.gfound[good.ix()] && forced_found && g.rng.chance(0.45);
    let f = match fill(g, k, want_found, false, &avoid, force) {
        Some(f) => f,
        None if want_found => fill(g, k, false, false, &avoid, force)?,
        None => return None,
    };
    let rt = &spec(k).routes[f.ri];
    // A way yet to be found is worth finding: it gives more for the same work.
    let better = if f.founding { g.rng.range(0.85, 1.15) } else { g.rng.range(1.1, 1.5) };
    let rec = recipe_for(g, k, &f, good, better, false);
    Some(g.add_recipe(rec, f.founding, rt.verb, rt.craft, Some(rt), true))
}

pub(crate) fn network(g: &mut Gen) {
    let n = g.opt.goods as usize;
    let specs: Vec<&'static Spec> = (0..n_kinds()).map(|i| &SPECS[i]).filter(|s| s.class != GoodClass::Raw).collect();
    let musts = specs.iter().filter(|s| s.need == Need::Must).count();
    let spare = n as f32 - g.c.goods.len() as f32 - musts as f32 - 24.0;
    let p_usual = (0.5 + 0.36 * spare / 35.0).clamp(0.4, 0.88);
    let p_maybe = (0.25 + 0.25 * spare / 35.0).clamp(0.15, 0.55);
    let p_strange = if g.has_kind(Potent) { (0.35 + g.strange).min(1.0) } else { 0.0 };
    let p_fine = (1.0 - g.broad) * 0.6;
    let mut musts_left = musts;
    for s in &specs {
        if s.need == Need::Must {
            musts_left -= 1;
        }
        if s.routes.is_empty() || g.has_kind(s.k) {
            continue;
        }
        let wanted = match s.need {
            Need::Must => true,
            Need::Usual => g.rng.chance(p_usual),
            Need::Maybe => g.rng.chance(p_maybe),
            Need::Strange => g.rng.chance(p_strange),
        };
        let pointless = match s.k {
            Pipe => !g.has_kind(Smoke),
            Lamp => !g.has_kind(Light),
            Net => !g.has_kind(Fish) && !g.has_kind(Beast),
            Still => !g.has_kind(Potent) && g.rng.chance(0.5),
            _ => false,
        };
        let full = g.c.goods.len() + musts_left + 2 >= n;
        if !wanted || pointless || (full && s.need != Need::Must) {
            continue;
        }
        if let Some(id) = make(g, s.k, true, None) {
            if s.class == GoodClass::Material && g.rng.chance(p_fine) && g.c.goods.len() + musts_left + 4 < n {
                make_fine(g, id);
            }
        }
    }
    // No world is without a vice: where neither drink nor smoke fell to it by chance, it gets one.
    if !g.has_kind(Liquor) && !g.has_kind(Smoke) && make(g, Liquor, true, None).is_none() {
        make(g, Smoke, true, None);
    }
    // Further variants of the forms the world has, until it is as rich as asked.
    let present: Vec<&'static Spec> = specs.iter().copied().filter(|s| g.has_kind(s.k) && !s.routes.is_empty() && s.more > 0.0).collect();
    let weights: Vec<f32> = present.iter().map(|s| s.more).collect();
    let mut tries = 0;
    while g.c.goods.len() < n && tries < n * 8 && !present.is_empty() {
        tries += 1;
        let s = present[g.weighted(&weights)];
        if let Some(id) = make(g, s.k, false, None) {
            if s.class == GoodClass::Material && g.rng.chance(p_fine * 0.5) && g.c.goods.len() + 1 < n {
                make_fine(g, id);
            }
        }
    }
    // Further ways of making what there is.
    for i in 0..g.c.goods.len() {
        let id = GoodId(i as u16);
        let p = match g.c.goods[i].class {
            GoodClass::Raw => 0.0,
            GoodClass::Material => 0.7,
            GoodClass::Consumable => 0.65,
            GoodClass::Durable => 0.45,
            GoodClass::Tool => 0.45,
            GoodClass::Service => 0.5,
        };
        if g.rng.chance(p) {
            alternate(g, id, None, true);
            if g.rng.chance(0.3) {
                alternate(g, id, None, true);
            }
        }
    }
    use_everything(g);
    // Keeping accounts for others: known from the first where the town begins with some reckoning (and not always then).
    if g.c.capability[Capability::Reckoning as usize] == 0 || g.rng.chance(0.3) {
        for h in g.goods_of(&[Handling]) {
            g.gfound[h.ix()] = false;
            for ri in 0..g.c.recipes.len() {
                if g.c.recipes[ri].outputs[0].0 == h {
                    g.rfound[ri] = false;
                    let b = g.c.recipes[ri].building;
                    g.bfound[b.ix()] = (0..g.c.recipes.len()).any(|r| g.rfound[r] && g.c.recipes[r].building == b);
                }
            }
        }
    }
    // A raw good now and then can be won from a second holding.
    for i in 0..g.c.goods.len() {
        let (Some(res), Some(made)) = (g.gres[i], g.gmade[i]) else { continue };
        if !g.rng.chance(0.18) {
            continue;
        }
        let k = g.gk[i];
        let others: Vec<usize> = (0..g.res_kind.len()).filter(|r| *r != res.ix() && natures(g.res_kind[*r], g.strange).iter().any(|x| x.0 == k && x.1 > 0.0)).collect();
        if others.is_empty() {
            continue;
        }
        let r = others[g.rng.index(others.len())];
        let mut rec = g.c.recipes[made.ix()].clone();
        rec.building = g.grounds[r];
        rec.site = Some((ResourceId(r as u16), 1.0));
        rec.outputs = vec![(GoodId(i as u16), round2(rec.outputs[0].1 * g.rng.range(0.5, 0.9)))];
        rec.tools.clear();
        let founding = g.rfound[made.ix()] && g.rng.chance(0.6);
        g.add_recipe(rec, founding, "gathered", g.rcraft[made.ix()], None, true);
    }
    tools(g);
    // A few trades need a great deal of standing work before the first thing is made: there will not be many firms in them.
    let n_heavy = g.rng.int(3, 6);
    for _ in 0..n_heavy {
        let ri = g.rng.index(g.c.recipes.len());
        let b = g.c.recipes[ri].building;
        let oh = round2(g.rng.range(4.0, 12.0));
        for r in g.c.recipes.iter_mut().filter(|r| r.building == b) {
            if r.site.is_none() || r.id.ix() == ri {
                r.overhead_hours = oh;
            }
        }
    }
    // Some indoor work has its season too (drying wants dry weather; a bath-house fills in the cold).
    for ri in 0..g.c.recipes.len() {
        if g.c.recipes[ri].site.is_none() && g.rng.chance(0.08) {
            let strength = g.rng.range(0.08, 0.22);
            g.c.recipes[ri].season = season_pattern(g, strength);
        }
    }
}

/// Hand out tools: each recipe gets what its route asks for, where the world makes such a thing.
fn tools(g: &mut Gen) {
    for ri in 0..g.c.recipes.len() {
        let founding = g.rfound[ri];
        let out = g.c.recipes[ri].outputs[0].0;
        let wanted: Vec<K> = match g.rroute[ri] {
            Some(rt) => rt.tools.to_vec(),
            None if g.c.recipes[ri].site.is_some() => {
                let mut t = match g.gk[out.ix()] {
                    Fish => vec![Net],
                    Beast => vec![if g.rng.chance(0.5) { Net } else { HandTool }],
                    Wood | Stone | Ore | Peat | Clay | Reed | Salt | Sand => vec![HandTool],
                    Potent | Sap | Water => vec![Vat],
                    _ => if g.rng.chance(0.5) { vec![HandTool] } else { vec![] },
                };
                if g.rng.chance(0.35) {
                    t.push(Cart);
                }
                t
            }
            None => vec![],
        };
        for tk in wanted {
            if g.c.recipes[ri].tools.iter().any(|x| g.gk[x.0.ix()] == tk) {
                continue;
            }
            let c: Vec<GoodId> = cands(g, &[tk], founding, false).into_iter().filter(|x| *x != out || tk == HandTool).collect();
            if c.is_empty() {
                continue;
            }
            let t = if g.rng.chance(0.7) { c[0] } else { c[g.rng.index(c.len())] };
            if !g.c.recipes[ri].tools.iter().any(|x| x.0 == t) {
                g.c.recipes[ri].tools.push((t, 1.0));
                g.guses[t.ix()] += 1;
            }
        }
    }
}

/// Nothing a world makes is without a use: whatever no recipe, practice or building yet takes is given one.
pub(crate) fn finish(g: &mut Gen) {
    let mut i = 0;
    while i < g.c.goods.len() {
        i += 1;
        let i = i - 1;
        if g.guses[i] > 0 {
            continue;
        }
        let id = GoodId(i as u16);
        let k = g.gk[i];
        match g.c.goods[i].class {
            GoodClass::Consumable | GoodClass::Durable | GoodClass::Service => practices::fallback(g, id),
            GoodClass::Tool => {
                // Put it to work wherever its craft is plied.
                let craft = g.gmade[i].map(|r| g.rcraft[r.ix()]);
                let fits: Vec<usize> = (0..g.c.recipes.len()).filter(|r| (g.gfound[i] || !g.rfound[*r]) && g.c.recipes[*r].outputs[0].0 != id && (k == Cart || k == Net) == g.c.recipes[*r].site.is_some()).collect();
                let same: Vec<usize> = fits.iter().copied().filter(|r| Some(g.rcraft[*r]) == craft).collect();
                let pool = if same.is_empty() { fits } else { same };
                if !pool.is_empty() {
                    for _ in 0..2 {
                        let r = pool[g.rng.index(pool.len())];
                        if !g.c.recipes[r].tools.iter().any(|x| x.0 == id) {
                            g.c.recipes[r].tools.push((id, 1.0));
                            g.guses[i] += 1;
                        }
                    }
                }
            }
            GoodClass::Raw | GoodClass::Material => {
                // Find a form with a slot for it and give one of that form's goods a further recipe that uses it.
                let mut takers: Vec<GoodId> = Vec::new();
                for j in 0..g.c.goods.len() {
                    let kj = g.gk[j];
                    if j != i && g.gfine_of[j].is_none() && spec(kj).routes.iter().any(|rt| (g.strange >= 0.05 || !rt.strange) && (rt.ins.iter().any(|s| s.0.contains(&k)) || (k == Fuel && rt.heat > 0.0))) {
                        takers.push(GoodId(j as u16));
                    }
                }
                g.rng.shuffle(&mut takers);
                for t in takers {
                    if alternate(g, t, Some(id), true).is_some() {
                        break;
                    }
                }
            }
        }
        if g.guses[i] == 0 && g.c.goods[i].class != GoodClass::Service {
            // Last resort: the builders find a use for it.
            buildings::use_up(g, id);
        }
    }
    tools(g);
}

/// Every stuff the world has is given something to be made into: a further way of making some good that
/// has a place for it, or failing that a new good of a form that does (a beast nobody butchers gets its butcher).
fn use_everything(g: &mut Gen) {
    let mut i = 0;
    while i < g.c.goods.len() {
        let id = GoodId(i as u16);
        i += 1;
        if g.guses[id.ix()] > 0 || !matches!(g.c.goods[id.ix()].class, GoodClass::Raw | GoodClass::Material) {
            continue;
        }
        let k = g.gk[id.ix()];
        let takes = |g: &Gen, form: K| spec(form).routes.iter().any(|rt| (g.strange >= 0.05 || !rt.strange) && (rt.ins.iter().any(|s| s.0.contains(&k)) || (k == Fuel && rt.heat > 0.0)));
        let mut takers: Vec<GoodId> = (0..g.c.goods.len()).filter(|j| *j != id.ix() && g.gfine_of[*j].is_none() && takes(g, g.gk[*j])).map(|j| GoodId(j as u16)).collect();
        g.rng.shuffle(&mut takers);
        for t in takers.into_iter().take(12) {
            if alternate(g, t, Some(id), true).is_some() {
                break;
            }
        }
        if g.guses[id.ix()] > 0 {
            continue;
        }
        let mut forms: Vec<K> = (0..n_kinds()).map(|j| SPECS[j].k).filter(|f| SPECS[*f as usize].class != GoodClass::Raw && takes(g, *f)).collect();
        g.rng.shuffle(&mut forms);
        for f in forms {
            let first = !g.has_kind(f);
            if make(g, f, first, Some(id)).is_some() {
                break;
            }
        }
    }
}
