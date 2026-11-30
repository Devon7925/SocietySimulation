//! The building types a world needs beyond its works and venues (which
//! `Gen::shop` raises as recipes ask for them): dwellings, the halls the
//! institutions look for, the market, a store, and the standing works that
//! serve everyone in reach. Then what each type is built of.
use super::*;
use K::*;

fn round2(x: f32) -> f32 {
    (x * 100.0).round() / 100.0
}

/// A new type with a name of its own.
fn raise(g: &mut Gen, class: BuildingClass, noun: &str, end: usize, founding: bool) -> BuildingTypeId {
    let root = g.nm.fresh(&mut g.rng);
    let name = g.nm.derive(&mut g.rng, &root, end);
    g.add_building(class, name, root, noun, founding)
}

/// A standing work: what it does for those in reach, and how far it reaches (0 = the whole town).
pub(crate) fn infra(g: &mut Gen, noun: &str, serves: Vec<Effect>, reach: u16, founding: bool, hours: f32) -> BuildingTypeId {
    let b = raise(g, BuildingClass::Infra, noun, END_WARD, founding);
    let t = &mut g.c.buildings[b.ix()];
    t.serves = serves;
    t.reach = reach;
    t.upkeep = (g.rng.range(0.08, 0.2) * 1000.0).round() / 1000.0;
    g.btarget[b.ix()] = hours;
    b
}

pub(crate) fn build(g: &mut Gen) {
    use BuildingClass::*;
    let storeys = 1 + g.c.capability[Capability::Storeys as usize];
    // Dwellings: a house for one household, something poorer, a block for many, and (often yet to be devised) something better.
    let house = raise(g, Dwelling, "house for one household", END_HOUSE, true);
    {
        let q = round2(g.rng.range(0.5, 0.65));
        let t = &mut g.c.buildings[house.ix()];
        t.units_per_10 = 0.6;
        t.quality = q;
        t.max_storeys = 1;
    }
    g.btarget[house.ix()] = g.rng.range(260.0, 520.0);
    if g.rng.chance(0.7) {
        let hut = raise(g, Dwelling, "hut for one household", END_HOUSE, true);
        let q = round2(g.rng.range(0.2, 0.35));
        let t = &mut g.c.buildings[hut.ix()];
        t.units_per_10 = 1.0;
        t.max_size = (3, 3);
        t.quality = q;
        g.btarget[hut.ix()] = g.btarget[house.ix()] * g.rng.range(0.25, 0.45);
    }
    let block = raise(g, Dwelling, "block of rooms let to many households", END_HOUSE, true);
    {
        let (per, q) = (round2(g.rng.range(2.0, 3.5)), round2(g.rng.range(0.32, 0.5)));
        let t = &mut g.c.buildings[block.ix()];
        t.units_per_10 = per;
        t.min_size = (3, 3);
        t.max_size = (6, 6);
        t.quality = q;
        t.max_storeys = storeys;
        g.btarget[block.ix()] = g.btarget[house.ix()] * g.rng.range(2.5, 4.0);
    }
    let known = g.rng.chance(0.4);
    let fine = raise(g, Dwelling, "great house for one household", END_HOUSE, known);
    {
        let q = round2(g.rng.range(0.8, 0.95));
        let t = &mut g.c.buildings[fine.ix()];
        t.units_per_10 = 0.4;
        t.min_size = (3, 3);
        t.max_size = (6, 6);
        t.quality = q;
        t.max_storeys = storeys.max(2);
        g.btarget[fine.ix()] = g.btarget[house.ix()] * g.rng.range(3.0, 6.0);
    }
    // Lodging: the house the night's lodging is sold in.
    let inn = g.shop(Shop::Inn);
    g.c.buildings[inn.ix()].quality = round2(g.rng.range(0.5, 0.8));
    g.c.buildings[inn.ix()].max_storeys = storeys;

    // What the institutions look for.
    let hall = raise(g, Hall, "hall where the town's business is done", END_HALL, true);
    g.c.buildings[hall.ix()].max_storeys = storeys.max(2);
    let watch = g.shop(Shop::GuardPost);
    g.bfound[watch.ix()] = true;
    let school = g.shop(Shop::School);
    g.bfound[school.ix()] = true;
    let market = raise(g, Venue, "open ground of stalls where anyone may sell", END_HALL, true);
    g.c.buildings[market.ix()].units_per_10 = round2(g.rng.range(4.0, 6.0));
    g.btarget[market.ix()] = g.rng.range(80.0, 200.0);
    let store = raise(g, Store, "store-house where goods are kept", END_WORKS, true);
    let amenity = round2(g.rng.range(1.03, 1.08));
    let reach = g.rng.int(12, 25) as u16;
    let square = infra(g, "paved meeting-ground", vec![Effect::Amenity { factor: amenity }], reach, true, 0.0);
    let amenity = round2(g.rng.range(1.05, 1.15));
    let reach = g.rng.int(15, 30) as u16;
    let green = infra(g, "common green", vec![Effect::Amenity { factor: amenity }], reach, true, 0.0);
    g.btarget[square.ix()] = g.rng.range(300.0, 900.0);
    g.btarget[green.ix()] = g.rng.range(150.0, 500.0);
    g.c.buildings[square.ix()].max_size = (6, 6);
    g.c.buildings[green.ix()].max_size = (8, 8);
    g.c.landmarks = Landmarks { house, hall, watch_house: watch, market, square, green, school, store };

    // Ordinary works for the common good: each world has a few, some of them not yet thought of.
    let mut plain: Vec<(&str, Effect, (i32, i32))> = vec![
        ("well-house", Effect::Contagion { factor: round2(g.rng.range(0.75, 0.9)) }, (10, 20)),
        ("run of covered drains", Effect::Contagion { factor: round2(g.rng.range(0.6, 0.85)) }, (15, 30)),
        ("row of night-lamps", Effect::Watch { factor: round2(g.rng.range(1.15, 1.35)) }, (8, 16)),
        ("paved causeway", Effect::Pace { factor: round2(g.rng.range(1.15, 1.35)), days: 0.0 }, (10, 25)),
        ("cold-pit", Effect::Keeping { factor: round2(g.rng.range(0.55, 0.8)) }, (6, 12)),
        ("shaded walk", Effect::Amenity { factor: round2(g.rng.range(1.08, 1.2)) }, (8, 16)),
    ];
    g.rng.shuffle(&mut plain);
    let n_plain = g.rng.int(2, 4) as usize;
    for (noun, effect, reach) in plain.into_iter().take(n_plain) {
        let founding = g.rng.chance(0.5);
        let reach = g.rng.int(reach.0, reach.1) as u16;
        let hours = g.rng.range(600.0, 3500.0);
        infra(g, noun, vec![effect], reach, founding, hours);
    }
    for b in 0..g.c.buildings.len() {
        materials(g, BuildingTypeId(b as u16));
    }
}

/// What a type is built of: stuffs that can be had when the type itself can be built.
pub(crate) fn materials(g: &mut Gen, b: BuildingTypeId) {
    if !g.c.buildings[b.ix()].materials.is_empty() {
        return;
    }
    let founding = g.bfound[b.ix()];
    let class = g.c.buildings[b.ix()].class;
    let quality = g.c.buildings[b.ix()].quality;
    let pick = |g: &mut Gen, kinds: &[K], fine: bool| -> Option<GoodId> {
        let c: Vec<GoodId> = g.goods_of(kinds).into_iter().filter(|x| (!founding || (g.gfound[x.ix()] && g.glocal[x.ix()])) && (fine || g.ggrade[x.ix()] == 0)).collect();
        if c.is_empty() {
            return None;
        }
        // The stuff fewest others use is the likeliest: every stuff should have a builder's use somewhere.
        let w: Vec<f32> = c.iter().map(|x| 1.0 / (1.0 + g.guses[x.ix()] as f32)).collect();
        Some(c[g.weighted(&w)])
    };
    let mut m: Vec<(GoodId, f32)> = Vec::new();
    let put = |m: &mut Vec<(GoodId, f32)>, x: Option<GoodId>, q: f32| {
        if let Some(x) = x {
            if !m.iter().any(|y| y.0 == x) {
                m.push((x, round2(q)));
            }
        }
    };
    use BuildingClass::*;
    let poor = class == Dwelling && quality < 0.4 && g.c.buildings[b.ix()].units_per_10 <= 1.0;
    let (q1, q2) = (g.rng.range(4.0, 9.0), g.rng.range(2.0, 6.0));
    match class {
        Ground => {
            let x = pick(g, &[Timber, Rope, Reed, Wood], false);
            put(&mut m, x, q1 * 0.3);
        }
        _ if poor => {
            let x = pick(g, &[Reed, Clay, Wood, Leaf, Peat], false);
            put(&mut m, x, q1);
            let x = pick(g, &[Rope, Binder, Timber], false);
            put(&mut m, x, q2 * 0.5);
        }
        Infra => {
            let x = pick(g, &[Block, Stone, Timber], false);
            put(&mut m, x, q1 * 1.5);
            let x = pick(g, &[Binder, Timber, Clay], false);
            put(&mut m, x, q2);
            if g.rng.chance(0.4) {
                let x = pick(g, &[Fitting, Metal, Rope, Glass], true);
                put(&mut m, x, 1.0);
            }
        }
        _ => {
            let x = pick(g, &[Timber, Block], false);
            put(&mut m, x, q1);
            let x = pick(g, &[Block, Timber, Clay, Reed, Stone], false);
            put(&mut m, x, q2);
            let x = pick(g, &[Binder], false);
            put(&mut m, x, g.rng.range(1.0, 3.0));
            let x = pick(g, &[Fitting, Rope], false);
            put(&mut m, x, g.rng.range(0.5, 2.0));
            if quality > 0.75 || (matches!(class, Hall | Lodging | Venue) && g.rng.chance(0.4)) {
                let x = pick(g, &[Glass, Cloth, Metal, Timber, Block, Dye], true);
                put(&mut m, x, g.rng.range(0.5, 2.0));
            }
        }
    }
    for (x, _) in &m {
        g.guses[x.ix()] += 1;
    }
    let t = &mut g.c.buildings[b.ix()];
    t.materials = m;
    t.build_hours = (g.rng.range(60.0, 140.0)).round();
}

/// A builder's use for a stuff nothing else takes.
pub(crate) fn use_up(g: &mut Gen, good: GoodId) {
    let fits: Vec<usize> = (0..g.c.buildings.len())
        .filter(|b| (g.gfound[good.ix()] && g.glocal[good.ix()] || !g.bfound[*b]) && g.c.buildings[*b].class != BuildingClass::Ground && !g.c.buildings[*b].materials.iter().any(|m| m.0 == good))
        .collect();
    if fits.is_empty() {
        return;
    }
    let b = fits[g.rng.index(fits.len())];
    let q = round2(g.rng.range(0.3, 1.5));
    g.c.buildings[b].materials.push((good, q));
    g.guses[good.ix()] += 1;
}
