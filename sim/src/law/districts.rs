//! Districts as law: carrying out a `Districts` clause.
//!
//! * `Assign` puts each parcel in the district of the first rule its parcel expression matches.
//! * `Equal` cuts the land under a jurisdiction into `count` compact districts of equal measure (people, adults
//!   or land) by recursive bisection along the longer side, then mends any district that came out in pieces.
//! * `Drawn` starts from equal districts of people and then moves parcels across district lines, one at a time,
//!   keeping every district in one piece and within a fifth of the mean population, whenever the move raises the
//!   expected number of districts in which those matching `favour` are a majority of the adults. Measured on
//!   that sum of close-run chances, concentrating the favoured pays while they lose everywhere (packing their
//!   strength into winnable districts) and spreading their surplus pays once they win (cracking the rest), while
//!   the others end up packed into the districts they win overwhelmingly. It is an honest hill-climb, not an
//!   optimum: it finds what boundary moves can find.
//!
//! Existing districts keep their names, treasuries and statutes where the new lines overlap them most; new ones
//! are named for the jurisdiction they lie under; those left with no land are dissolved (their treasury and
//! holdings pass up, their statutes lapse). Bodies elected by district follow the new lines at their next
//! election (`gov::districts_redrawn`). Walks the parcels several times over: for enactment, never per slot.
use super::ctx::*;
use super::*;
use crate::scope;
use std::collections::HashMap;

/// Tiles between two parcels across which they still count as neighbours (a road runs between).
const GAP: i32 = 3;
/// How far from the mean population a drawn district may stray.
const DRAWN_SLACK: f64 = 0.2;

struct Lot {
    id: ParcelId,
    centre: (f32, f32),
    weight: f64,
}

/// Neighbouring parcels (rects within `GAP` tiles of each other), found through a coarse grid.
fn adjacency(w: &World, ps: &[ParcelId]) -> Vec<Vec<usize>> {
    const CELL: i32 = 8;
    let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (i, p) in ps.iter().enumerate() {
        let r = w.parcels[p.ix()].rect;
        for cx in (r.x - GAP).div_euclid(CELL)..=(r.x + r.w + GAP).div_euclid(CELL) {
            for cy in (r.y - GAP).div_euclid(CELL)..=(r.y + r.h + GAP).div_euclid(CELL) { grid.entry((cx, cy)).or_default().push(i); }
        }
    }
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); ps.len()];
    let mut cells: Vec<_> = grid.into_iter().collect();
    cells.sort_by_key(|(k, _)| *k);
    for (_, list) in cells {
        for a in 0..list.len() {
            for b in a + 1..list.len() {
                let (i, j) = (list[a], list[b]);
                let (ri, rj) = (w.parcels[ps[i].ix()].rect, w.parcels[ps[j].ix()].rect);
                let near = ri.x - GAP < rj.x + rj.w && rj.x - GAP < ri.x + ri.w && ri.y - GAP < rj.y + rj.h && rj.y - GAP < ri.y + ri.h;
                if near && !adj[i].contains(&j) { adj[i].push(j); adj[j].push(i); }
            }
        }
    }
    for a in adj.iter_mut() { a.sort_unstable(); }
    adj
}

/// People (or adults) living on each parcel, by walking the households once.
fn residents_by_parcel(w: &World, adults_only: bool) -> HashMap<ParcelId, f64> {
    let day = w.day();
    let mut out: HashMap<ParcelId, f64> = HashMap::new();
    for h in &w.households {
        let Some(u) = w.home_unit_of(h.id) else { continue };
        let parcel = w.buildings[w.units[u.ix()].building.ix()].parcel;
        let n = h.members.iter().filter(|m| { let p = &w.persons[m.ix()]; p.present && (!adults_only || p.age_on(day) >= ADULT_AGE) }).count();
        *out.entry(parcel).or_default() += n as f64;
    }
    out
}

/// Cut lots into `k` groups of near-equal weight, each compact: recursive bisection along the longer side.
fn bisect(lots: &mut [Lot], k: usize, out: &mut Vec<Vec<ParcelId>>) {
    if lots.is_empty() { return; }
    if k <= 1 || lots.len() == 1 { out.push(lots.iter().map(|l| l.id).collect()); return; }
    let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for l in lots.iter() { x0 = x0.min(l.centre.0); x1 = x1.max(l.centre.0); y0 = y0.min(l.centre.1); y1 = y1.max(l.centre.1); }
    let along_x = x1 - x0 >= y1 - y0;
    lots.sort_by(|a, b| {
        let (pa, pb) = if along_x { ((a.centre.0, a.centre.1), (b.centre.0, b.centre.1)) } else { ((a.centre.1, a.centre.0), (b.centre.1, b.centre.0)) };
        pa.partial_cmp(&pb).unwrap_or(std::cmp::Ordering::Equal).then(a.id.cmp(&b.id))
    });
    let k1 = k / 2;
    let total: f64 = lots.iter().map(|l| l.weight).sum();
    let target = total * k1 as f64 / k as f64;
    let mut acc = 0.0;
    let mut cut = lots.len() / 2;
    for (i, l) in lots.iter().enumerate() {
        let next = acc + l.weight;
        if next >= target {
            cut = if (next - target) < (target - acc) { i + 1 } else { i };
            break;
        }
        acc = next;
    }
    // Each side must have at least as many lots as districts it is to make, where it can.
    let cut = cut.clamp(k1.min(lots.len() - 1).max(1), lots.len().saturating_sub(k - k1).max(1));
    let (a, b) = lots.split_at_mut(cut);
    bisect(a, k1, out);
    bisect(b, k - k1, out);
}

/// Connected pieces of one group under the adjacency.
fn pieces(members: &[usize], adj: &[Vec<usize>], group: &[usize], g: usize) -> Vec<Vec<usize>> {
    let mut seen: HashMap<usize, bool> = members.iter().map(|m| (*m, false)).collect();
    let mut out = Vec::new();
    for &start in members {
        if seen[&start] { continue; }
        let mut comp = vec![start];
        seen.insert(start, true);
        let mut i = 0;
        while i < comp.len() {
            let x = comp[i];
            i += 1;
            for &y in &adj[x] {
                if group[y] == g && !seen.get(&y).copied().unwrap_or(true) { seen.insert(y, true); comp.push(y); }
            }
        }
        out.push(comp);
    }
    out
}

/// Give stray pieces of a group to the neighbouring group they touch most, so that every group is in one piece
/// (where the land itself allows). The piece a group keeps is its weightiest (where its people live), not merely
/// the one with most lots: else a district could keep a run of empty lots and give all its people away.
fn mend(group: &mut [usize], adj: &[Vec<usize>], k: usize, weight: &[f64]) {
    for _ in 0..4 {
        let mut changed = false;
        for g in 0..k {
            let members: Vec<usize> = (0..group.len()).filter(|i| group[*i] == g).collect();
            if members.is_empty() { continue; }
            let mut parts = pieces(&members, adj, group, g);
            if parts.len() <= 1 { continue; }
            let heft = |p: &Vec<usize>| p.iter().map(|i| weight[*i]).sum::<f64>();
            parts.sort_by(|a, b| heft(b).total_cmp(&heft(a)).then(b.len().cmp(&a.len())));
            for part in parts.into_iter().skip(1) {
                let mut touch: Vec<(usize, usize)> = Vec::new();
                for &x in &part { for &y in &adj[x] { let h = group[y]; if h != g { match touch.iter_mut().find(|(t, _)| *t == h) { Some(e) => e.1 += 1, None => touch.push((h, 1)) } } } }
                if let Some((h, _)) = touch.into_iter().max_by_key(|(h, n)| (*n, std::cmp::Reverse(*h))) {
                    for x in part { group[x] = h; }
                    changed = true;
                }
            }
        }
        if !changed { break; }
    }
}

/// Equal districts: group index per lot (indices into `ps`).
fn equal_groups(w: &World, ps: &[ParcelId], adj: &[Vec<usize>], k: usize, by: Measure) -> Vec<usize> {
    let people = match by { Measure::People => Some(residents_by_parcel(w, false)), Measure::Adults => Some(residents_by_parcel(w, true)), Measure::Land => None };
    let mean_area = ps.iter().map(|p| w.parcels[p.ix()].rect.area() as f64).sum::<f64>() / ps.len().max(1) as f64;
    let mut lots: Vec<Lot> = ps.iter().map(|p| {
        let pc = &w.parcels[p.ix()];
        let area = pc.rect.area() as f64;
        let weight = match &people { Some(m) => m.get(p).copied().unwrap_or(0.0) + 0.01 * area / mean_area.max(1.0), None => area };
        let c = (pc.rect.x as f32 + pc.rect.w as f32 / 2.0, pc.rect.y as f32 + pc.rect.h as f32 / 2.0);
        Lot { id: *p, centre: c, weight }
    }).collect();
    let weight: Vec<f64> = lots.iter().map(|l| l.weight).collect();
    let mut out = Vec::new();
    bisect(&mut lots, k.max(1), &mut out);
    let pos: HashMap<ParcelId, usize> = ps.iter().enumerate().map(|(i, p)| (*p, i)).collect();
    let mut group = vec![0usize; ps.len()];
    for (g, list) in out.iter().enumerate() { for p in list { group[pos[p]] = g; } }
    mend(&mut group, adj, out.len(), &weight);
    group
}

/// How a district stands: favoured adults, others, everyone living there.
#[derive(Clone, Copy, Default)]
struct Tally { fav: f64, other: f64, pop: f64 }

/// The chance-weighted count of districts the favoured carry: a close-run district counts for about a half. `doubt`
/// is how wide a margin still counts as close. The drawing starts wide, so that a district some way short of a
/// majority still pulls (packing their opponents elsewhere pays before it carries anything), and ends at the
/// narrow reading.
fn expected_wins(t: &[Tally], doubt: f64) -> f64 {
    t.iter().map(|x| {
        let voters = x.fav + x.other;
        if voters <= 0.0 { return 0.0; }
        let m = (x.fav - x.other) / voters;
        1.0 / (1.0 + (-m / doubt).exp())
    }).sum()
}

/// The widths of doubt the drawing works through, widest first (see `expected_wins`): none so narrow that it
/// would chase majorities of a voter or two, which the next households to move house would undo - a twentieth still
/// counts a district carried by one voter in twenty-five as little more than half carried. It ends there because at a
/// tenth the count is nearly the favoured's mean margin, which no lines change, and so pays little for packing their
/// opponents or spreading their own strength.
const DOUBTS: [f64; 3] = [0.2, 0.1, 0.05];

/// Would taking lot `x` out of group `g` leave the piece of `g` it belongs to in one piece? (Its neighbours in `g`
/// must all still reach one another without it.) Only the piece `x` is in is asked about: a district may already lie
/// in more than one piece - a lot with no neighbour at all is a piece of its own - and that must not bar every move
/// out of it. The group must keep some lot.
fn whole_without(group: &[usize], adj: &[Vec<usize>], g: usize, x: usize) -> bool {
    if !group.iter().enumerate().any(|(i, h)| *h == g && i != x) { return false; }
    let near: Vec<usize> = adj[x].iter().copied().filter(|y| group[*y] == g).collect();
    let Some(&start) = near.first() else { return true };
    let mut seen = vec![false; group.len()];
    seen[start] = true;
    seen[x] = true;
    let mut stack = vec![start];
    let mut found = 1;
    while let Some(a) = stack.pop() {
        if found == near.len() { break; }
        for &b in &adj[a] {
            if !seen[b] && group[b] == g {
                seen[b] = true;
                if near.contains(&b) { found += 1; }
                stack.push(b);
            }
        }
    }
    found == near.len()
}

/// Districts drawn to favour those matching `favour`: equal districts, then boundary moves that raise the
/// favoured's expected count of majorities.
fn drawn_groups(w: &World, ps: &[ParcelId], adj: &[Vec<usize>], k: usize, favour: &str) -> Vec<usize> {
    let first = equal_groups(w, ps, adj, k, Measure::People);
    let k = first.iter().copied().max().map(|m| m + 1).unwrap_or(0);
    if k < 2 { return first; }
    // Who lives on each lot, and how many of the adults are favoured.
    let pos: HashMap<ParcelId, usize> = ps.iter().enumerate().map(|(i, p)| (*p, i)).collect();
    let mut lot = vec![Tally::default(); ps.len()];
    let day = w.day();
    for h in &w.households {
        let Some(u) = w.home_unit_of(h.id) else { continue };
        let parcel = w.buildings[w.units[u.ix()].building.ix()].parcel;
        let Some(&i) = pos.get(&parcel) else { continue };
        for m in &h.members {
            let p = &w.persons[m.ix()];
            if !p.present { continue; }
            lot[i].pop += 1.0;
            if p.age_on(day) < ADULT_AGE { continue; }
            if scope::person_bool(w, favour, p.id, false) { lot[i].fav += 1.0 } else { lot[i].other += 1.0 }
        }
    }
    let tally = |group: &[usize]| -> Vec<Tally> {
        let mut dist = vec![Tally::default(); k];
        for (i, t) in lot.iter().enumerate() { if let Some(d) = dist.get_mut(group[i]) { d.fav += t.fav; d.other += t.other; d.pop += t.pop; } }
        dist
    };
    let mean = tally(&first).iter().map(|d| d.pop).sum::<f64>() / k as f64;
    let (lo, hi) = (mean * (1.0 - DRAWN_SLACK), mean * (1.0 + DRAWN_SLACK));
    // Local search gets stuck where it starts: it starts from the equal districts by people, by adults and by land
    // (those whose districts are within the bounds on people), and the best drawing is kept.
    let mut best: Option<(f64, Vec<usize>)> = None;
    for by in [Measure::People, Measure::Adults, Measure::Land] {
        let start = if by == Measure::People { first.clone() } else { equal_groups(w, ps, adj, k, by) };
        if start.iter().any(|g| *g >= k) { continue; }
        let dist = tally(&start);
        if by != Measure::People && dist.iter().any(|d| d.pop < lo || d.pop > hi) { continue; }
        let (score, group) = climb(&lot, adj, start, dist, lo, hi);
        if best.as_ref().is_none_or(|(b, _)| score > *b + 1e-9) { best = Some((score, group)); }
    }
    best.map(|(_, g)| g).unwrap_or(first)
}

/// Whether a district of `pop` people may gain `by` (lose, if negative): it ends within `lo..=hi`, or no further
/// outside them than it was. (The equal districts the drawing starts from are equal by bisection, not exactly: one
/// may start below `lo` or above `hi`. It may be brought toward the bounds; barring every move that leaves it out of
/// them would leave the drawing stuck where it starts.)
fn may_shift(pop: f64, by: f64, lo: f64, hi: f64) -> bool {
    if by == 0.0 { return true; }
    let out = |x: f64| (lo - x).max(x - hi).max(0.0);
    let after = pop + by;
    out(after) == 0.0 || out(after) < out(pop)
}

/// Boundary moves of one lot at a time that raise the favoured's expected count of majorities, keeping each
/// district within `lo..=hi` people and in one piece; through the widths of doubt in turn. Returns the score at
/// the last width, and the drawing. Bounded: at most 60 passes over the lots at each width.
fn climb(lot: &[Tally], adj: &[Vec<usize>], mut group: Vec<usize>, mut dist: Vec<Tally>, lo: f64, hi: f64) -> (f64, Vec<usize>) {
    let mut score = 0.0;
    for doubt in DOUBTS {
        score = expected_wins(&dist, doubt);
        for _pass in 0..60 {
            let mut improved = false;
            for x in 0..lot.len() {
                let g1 = group[x];
                let mut targets: Vec<usize> = adj[x].iter().map(|y| group[*y]).filter(|g| *g != g1).collect();
                targets.sort_unstable();
                targets.dedup();
                if targets.is_empty() { continue; }
                let t = lot[x];
                for g2 in targets {
                    if !may_shift(dist[g1].pop, -t.pop, lo, hi) || !may_shift(dist[g2].pop, t.pop, lo, hi) { continue; }
                    let mut trial = dist.clone();
                    trial[g1].fav -= t.fav; trial[g1].other -= t.other; trial[g1].pop -= t.pop;
                    trial[g2].fav += t.fav; trial[g2].other += t.other; trial[g2].pop += t.pop;
                    let s = expected_wins(&trial, doubt);
                    if s > score + 1e-9 && whole_without(&group, adj, g1, x) {
                        dist = trial;
                        score = s;
                        group[x] = g2;
                        improved = true;
                        break;
                    }
                }
            }
            if !improved { break; }
        }
    }
    anneal(lot, adj, group, dist, lo, hi, score)
}

/// Climbing one lot at a time stops at the first drawing no single move betters, which is often a district or two
/// short of what the lines could give. Annealing goes on from there: a boundary lot is moved at random, a move that
/// does worse is still taken now and then - less often as it cools - and the best drawing seen is kept. Its dice are
/// its own, drawn from the lots themselves, so the same town always gets the same lines. Bounded: 400 tries a lot.
fn anneal(lot: &[Tally], adj: &[Vec<usize>], mut group: Vec<usize>, mut dist: Vec<Tally>, lo: f64, hi: f64, start: f64) -> (f64, Vec<usize>) {
    let doubt = DOUBTS[DOUBTS.len() - 1];
    let n = lot.len();
    if n < 2 { return (start, group); }
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15 ^ (n as u64).wrapping_mul(0x2545_F491_4F6C_DD1D) ^ lot.iter().map(|t| (t.fav * 7.0 + t.other * 13.0) as u64).sum::<u64>();
    let mut rand = move || { seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15); let mut z = seed; z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9); z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB); z ^ (z >> 31) };
    let mut score = start;
    let (mut best, mut best_group) = (start, group.clone());
    let tries = 400 * n;
    let (hot, cold) = (0.3f64, 0.002f64);
    for i in 0..tries {
        let temp = hot * (cold / hot).powf(i as f64 / tries as f64);
        let x = (rand() % n as u64) as usize;
        if adj[x].is_empty() { continue; }
        let y = adj[x][(rand() % adj[x].len() as u64) as usize];
        let (g1, g2) = (group[x], group[y]);
        if g1 == g2 { continue; }
        let t = lot[x];
        if !may_shift(dist[g1].pop, -t.pop, lo, hi) || !may_shift(dist[g2].pop, t.pop, lo, hi) { continue; }
        let mut trial = dist.clone();
        trial[g1].fav -= t.fav; trial[g1].other -= t.other; trial[g1].pop -= t.pop;
        trial[g2].fav += t.fav; trial[g2].other += t.other; trial[g2].pop += t.pop;
        let s = expected_wins(&trial, doubt);
        let take = s >= score || ((s - score) / temp).exp() > (rand() >> 11) as f64 / (1u64 << 53) as f64;
        if take && whole_without(&group, adj, g1, x) {
            dist = trial;
            score = s;
            group[x] = g2;
            if score > best + 1e-9 { best = score; best_group = group.clone(); }
        }
    }
    (best, best_group)
}

/// A name for a new district under `under` that no live jurisdiction bears.
fn fresh_name(w: &World, under: JurId, taken: &[String]) -> String {
    let base = jur_name(w, under);
    (1..).map(|n| format!("{base} {n}")).find(|n| w.polity.jur_by_name(n).is_none() && !taken.iter().any(|t| t.eq_ignore_ascii_case(n))).unwrap_or_default()
}

/// See `law::redistrict`.
pub fn redistrict(w: &mut World, under: JurId, def: &DistrictsDef, source: Option<StatuteId>) -> u32 {
    if under.ix() >= w.polity.jurisdictions.len() || w.polity.jurisdictions[under.ix()].dissolved { return 0; }
    let ps: Vec<ParcelId> = w.parcels.iter().filter(|p| within(w, p.jur, under)).map(|p| p.id).collect();
    if ps.is_empty() { return 0; }
    let adj = adjacency(w, &ps);
    let children: Vec<JurId> = w.polity.children(under);
    // The new lines, as a district name or an existing district for each parcel.
    let mut target: Vec<JurId> = vec![under; ps.len()];
    match &def.scheme {
        Scheme::Assign { rules } => {
            let mut made: Vec<(String, JurId)> = Vec::new();
            let mut taken: Vec<String> = Vec::new();
            let mut rest: Option<JurId> = None;
            for (i, p) in ps.iter().enumerate() {
                let hit = rules.iter().find(|(e, _)| scope::parcel_bool(w, e, *p, false)).map(|(_, n)| n.trim().to_string()).filter(|n| !n.is_empty());
                target[i] = match hit {
                    Some(name) => match made.iter().find(|(n, _)| n.eq_ignore_ascii_case(&name)) {
                        Some((_, j)) => *j,
                        None => {
                            let existing = w.polity.jur_by_name(&name);
                            let j = match existing {
                                Some(j) if w.polity.jurisdictions[j.ix()].parent == Some(under) => j,
                                Some(_) => { let n = fresh_name(w, under, &taken); taken.push(n.clone()); crate::gov::create_jurisdiction(w, &n, Some(under)) }
                                None => crate::gov::create_jurisdiction(w, &name, Some(under)),
                            };
                            made.push((name, j));
                            j
                        }
                    },
                    // Unmatched land stays where it was, unless that was `under` itself, which now has districts.
                    None => {
                        let cur = w.parcels[p.ix()].jur;
                        if cur != under { cur } else {
                            *rest.get_or_insert_with(|| { let n = fresh_name(w, under, &taken); taken.push(n.clone()); crate::gov::create_jurisdiction(w, &n, Some(under)) })
                        }
                    }
                };
            }
        }
        Scheme::Equal { count, .. } | Scheme::Drawn { count, .. } => {
            let k = (*count as usize).clamp(1, 64).min(ps.len());
            let group = match &def.scheme {
                Scheme::Drawn { favour, .. } => drawn_groups(w, &ps, &adj, k, favour),
                Scheme::Equal { by, .. } => equal_groups(w, &ps, &adj, k, *by),
                Scheme::Assign { .. } => vec![0; ps.len()],
            };
            let n = group.iter().copied().max().map(|m| m + 1).unwrap_or(0);
            // Each new district takes the name of the old one it overlaps most, greedily, largest overlaps first.
            let mut overlap: Vec<(usize, usize, JurId)> = Vec::new();
            for g in 0..n {
                for c in &children {
                    let o = (0..ps.len()).filter(|i| group[*i] == g && within(w, w.parcels[ps[*i].ix()].jur, *c)).count();
                    if o > 0 { overlap.push((o, g, *c)); }
                }
            }
            overlap.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
            let mut named: Vec<Option<JurId>> = vec![None; n];
            let mut used: Vec<JurId> = Vec::new();
            for (_, g, c) in overlap { if named[g].is_none() && !used.contains(&c) { named[g] = Some(c); used.push(c); } }
            let mut taken: Vec<String> = Vec::new();
            for slot in named.iter_mut() {
                if slot.is_none() { let name = fresh_name(w, under, &taken); taken.push(name.clone()); *slot = Some(crate::gov::create_jurisdiction(w, &name, Some(under))); }
            }
            for (i, g) in group.iter().enumerate() { target[i] = named[*g].unwrap_or(under); }
        }
    }
    // Move the parcels.
    let mut changed = 0u32;
    for (i, p) in ps.iter().enumerate() {
        if w.parcels[p.ix()].jur != target[i] { w.assign_district(*p, target[i]); changed += 1; }
    }
    // What once stood on land that moved (fallen, pulled down: no longer the parcel's building) is where its land is.
    for b in 0..w.buildings.len() {
        let (pl, pc) = (w.buildings[b].place, w.buildings[b].parcel);
        if let (Some(j), true) = (w.parcels.get(pc.ix()).map(|p| p.jur), pl.ix() < w.places.len()) { w.places[pl.ix()].jur = j; }
    }
    // Places that are not buildings (squares, gates, the wilds) follow the land they stand on.
    let others: Vec<PlaceId> = w.places.iter().filter(|pl| !matches!(pl.kind, PlaceKind::Building(_) | PlaceKind::Street) && within(w, pl.jur, under)).map(|pl| pl.id).collect();
    for pl in others {
        let pos = w.places[pl.ix()].pos;
        let at = w.map.parcel_at(pos.0, pos.1).filter(|p| ps.contains(p)).or_else(|| ps.iter().copied().min_by_key(|p| { let c = w.parcels[p.ix()].rect.centre(); (c.0 - pos.0).pow(2) + (c.1 - pos.1).pow(2) }));
        if let Some(p) = at { w.places[pl.ix()].jur = w.parcels[p.ix()].jur; }
    }
    settle_streets_and_dissolve(w, under, source);
    super::rezone(w, None);
    crate::gov::districts_redrawn(w, under);
    let name = jur_name(w, under);
    let n = w.polity.leaves_under(under).len();
    let how = source.map(|s| format!(" under \"{}\"", title_of(w, s))).unwrap_or_default();
    w.chronicle_about("politics", format!("The districts of {name} were redrawn{how}: {n} district{} now, {changed} plot{} moved.", if n == 1 { "" } else { "s" }, if changed == 1 { "" } else { "s" }), Vec::new(), source);
    changed
}

/// Every district under `under` with land gets a street place at the middle of its land; those left with no
/// land are dissolved (treasury and holdings pass up, statutes lapse).
fn settle_streets_and_dissolve(w: &mut World, under: JurId, source: Option<StatuteId>) {
    let all: Vec<JurId> = w.polity.jurisdictions.iter().filter(|j| !j.dissolved && j.id != under && within(w, j.id, under)).map(|j| j.id).collect();
    // Deepest first, so that a district emptied of its children is judged after them.
    let mut all = all;
    all.sort_by_key(|j| std::cmp::Reverse(w.polity.depth(*j)));
    for j in all {
        let land: Vec<ParcelId> = w.parcels.iter().filter(|p| within(w, p.jur, j)).map(|p| p.id).collect();
        if land.is_empty() {
            dissolve_district(w, j, under, source);
            continue;
        }
        if !w.polity.is_leaf(j) { continue; }
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        let (mut sx, mut sy) = (0i64, 0i64);
        for p in &land { let r = w.parcels[p.ix()].rect; x0 = x0.min(r.x); y0 = y0.min(r.y); x1 = x1.max(r.x + r.w); y1 = y1.max(r.y + r.h); let c = r.centre(); sx += c.0 as i64; sy += c.1 as i64; }
        let c = ((sx / land.len() as i64) as i32, (sy / land.len() as i64) as i32);
        let door = land.iter().map(|p| w.parcels[p.ix()].door).min_by_key(|d| (d.0 - c.0).pow(2) + (d.1 - c.1).pow(2)).unwrap_or(c);
        let rect = Rect::new(x0, y0, x1 - x0, y1 - y0);
        match w.map.streets.iter().find(|(d, _)| *d == j).map(|(_, p)| *p) {
            Some(pl) => { let place = &mut w.places[pl.ix()]; place.pos = door; place.rect = rect; place.jur = j; }
            None => {
                let name = format!("the {} streets", w.polity.jur_name(j));
                let pl = w.add_place(PlaceKind::Street, &name, door, rect, j, true, true);
                w.map.streets.push((j, pl));
            }
        }
    }
}

fn dissolve_district(w: &mut World, j: JurId, into: JurId, source: Option<StatuteId>) {
    let left = w.purse(Owner::State(j));
    w.transfer(Owner::State(j), Owner::State(into), left);
    let (parcels, buildings) = { let h = &w.polity.jurisdictions[j.ix()].holdings; (h.parcels.clone(), h.buildings.clone()) };
    for p in parcels { w.set_parcel_owner(p, Owner::State(into)); }
    for b in buildings { w.set_building_owner(b, Owner::State(into)); }
    if let Some(i) = w.map.streets.iter().position(|(d, _)| *d == j) {
        let (_, pl) = w.map.streets.remove(i);
        w.places[pl.ix()].jur = into;
    }
    w.polity.jurisdictions[j.ix()].dissolved = true;
    let lapsing: Vec<StatuteId> = w.statutes.iter().filter(|s| s.is_active() && s.jur == j).map(|s| s.id).collect();
    let name = w.polity.jur_name(j).to_string();
    for sid in lapsing { super::repeal(w, sid, &format!("lapsed: {name} is no more")); }
    w.chronicle_about("politics", format!("{name} is no longer a district."), Vec::new(), source);
}
