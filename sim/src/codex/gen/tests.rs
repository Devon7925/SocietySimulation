//! Tests of the generator: every world valid and liveable, the same seed
//! the same world, different seeds different worlds, and quick to make.
//! Nothing here names a particular generated thing: worlds are searched by property.
use super::*;
use std::collections::BTreeSet;

fn check(c: &Codex) -> planner::Liveability {
    let bad = validate(c);
    assert!(bad.is_empty(), "seed {} is not valid: {:?}", c.seed, bad);
    let l = planner::liveability(c);
    assert!(l.problems.is_empty(), "seed {} is not liveable: {:?}", c.seed, l.problems);
    assert!((0.45..=0.55).contains(&l.subsistence), "seed {}: subsistence {}", c.seed, l.subsistence);
    assert!((0.2..=0.3).contains(&l.comfort), "seed {}: comfort {}", c.seed, l.comfort);
    assert!((0.6..=0.8).contains(&l.founding), "seed {}: founding plan {}", c.seed, l.founding);
    assert!(l.practices.iter().all(|n| *n >= 3), "seed {}: practices per want {:?}", c.seed, l.practices);
    assert!(l.imports < 0.2, "seed {}: {:.0}% of subsistence is bought from outside", c.seed, l.imports * 100.0);
    assert!((80..=150).contains(&c.techs.len()), "seed {}: {} techs", c.seed, c.techs.len());
    let known = c.known.iter().filter(|k| **k).count() as f32 / c.techs.len() as f32;
    assert!((0.12..=0.4).contains(&known), "seed {}: {:.0}% of techs known", c.seed, known * 100.0);
    assert!((2..=5).contains(&c.hazards.len()));
    l
}

fn strange_kinds(c: &Codex) -> Vec<&'static str> {
    // Kinds no plain world has: what is left when the effects of physic, arms, drink, wells, lamps, roads and cellars are set aside.
    effect_kinds(c).into_iter().filter(|k| !["heal", "might", "vigour", "amenity", "contagion", "shield", "watch", "pace", "keeping"].contains(k)).collect()
}

#[test]
fn two_hundred_worlds_are_valid_and_liveable() {
    let opt = GenOptions::default();
    let (mut sub, mut food, mut house) = ((1.0f32, 0.0f32), (1.0f32, 0.0f32), (1.0f32, 0.0f32));
    for seed in 1..=200u64 {
        let c = generate(seed, opt);
        let l = check(&c);
        let n = c.goods.len() as f32;
        assert!((85.0..=125.0).contains(&n), "seed {seed}: {n} goods for 100 asked");
        sub = (sub.0.min(l.subsistence), sub.1.max(l.subsistence));
        food = (food.0.min(l.by_want[0]), food.1.max(l.by_want[0]));
        house = (house.0.min(l.housing), house.1.max(l.housing));
    }
    // Worlds differ in how hard they are and in what the hardness is made of.
    assert!(sub.1 - sub.0 > 0.04, "every world is equally hard: {sub:?}");
    assert!(food.1 - food.0 > 0.2 && house.1 - house.0 > 0.05, "food {food:?} housing {house:?}");
}

#[test]
fn small_rich_plain_and_strange_worlds() {
    for (goods, strangeness) in [(60u16, 0.5f32), (140, 0.5), (100, 0.0), (100, 1.0), (60, 0.0), (140, 1.0), (60, 1.0), (140, 0.0)] {
        for seed in 1..=8u64 {
            let c = generate(seed, GenOptions { goods, strangeness });
            check(&c);
            let n = c.goods.len() as f32;
            assert!(n >= goods as f32 * 0.85 && n <= goods as f32 * 1.3, "seed {seed}: {n} goods for {goods} asked");
            let (with, of) = effect_carriers(&c);
            if strangeness == 0.0 {
                assert!(strange_kinds(&c).is_empty(), "seed {seed}: a plain world holds {:?}", strange_kinds(&c));
                assert!(c.hazards.iter().all(|h| h.kind != HazardKind::Derangement));
                assert!((with as f32) < 0.1 * of as f32);
            }
            if strangeness == 1.0 {
                assert!(strange_kinds(&c).len() >= 4, "seed {seed}: a strange world holds only {:?}", strange_kinds(&c));
                assert!(with as f32 > 0.17 * of as f32, "seed {seed}: {with} of {of} things carry an effect");
            }
            if strangeness == 0.5 {
                assert!(with as f32 > 0.1 * of as f32 && (with as f32) < 0.35 * of as f32, "seed {seed}: {with} of {of} things carry an effect");
            }
        }
    }
}

#[test]
fn the_same_seed_gives_the_same_world_byte_for_byte() {
    for (seed, opt) in [(7u64, GenOptions::default()), (8, GenOptions { goods: 60, strangeness: 1.0 }), (9, GenOptions { goods: 140, strangeness: 0.0 })] {
        let a = serde_json::to_string(&generate(seed, opt)).unwrap();
        let b = serde_json::to_string(&generate(seed, opt)).unwrap();
        assert_eq!(a, b);
        // And a codex survives being written down and read back.
        let back: Codex = serde_json::from_str(&a).unwrap();
        assert_eq!(serde_json::to_string(&back).unwrap(), a);
        assert!(validate(&back).is_empty());
        let other = serde_json::to_string(&generate(seed + 1000, opt)).unwrap();
        assert_ne!(a, other);
    }
}

#[test]
fn worlds_differ_in_structure_not_only_in_names() {
    let opt = GenOptions::default();
    let mut goods = BTreeSet::new();
    let mut raws = BTreeSet::new();
    let mut resources = BTreeSet::new();
    let mut depth = BTreeSet::new();
    let mut hazards = BTreeSet::new();
    let mut hazard_kinds = BTreeSet::new();
    let mut caps = BTreeSet::new();
    let mut effects = BTreeSet::new();
    let mut fields = BTreeSet::new();
    let mut seasons = BTreeSet::new();
    let mut rest = BTreeSet::new();
    let mut skills = BTreeSet::new();
    let mut bank = BTreeSet::new();
    let mut dearest = BTreeSet::new();
    let mut ways = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut long_chains = 0;
    for seed in 1..=50u64 {
        let c = generate(seed, opt);
        goods.insert(c.goods.len());
        raws.insert(c.goods.iter().filter(|g| g.class == GoodClass::Raw).count());
        resources.insert(c.resources.len());
        let d = c.goods.iter().map(|g| g.tier).max().unwrap();
        depth.insert(d);
        // A world of long chains has many goods far from the land.
        if c.goods.iter().filter(|g| g.tier >= 3).count() * 4 > c.goods.len() {
            long_chains += 1;
        }
        hazards.insert(c.hazards.len());
        hazard_kinds.insert(c.hazards.iter().map(|h| format!("{:?}", h.kind)).collect::<Vec<_>>().join("+"));
        caps.insert(c.capability);
        effects.insert(effect_kinds(&c).join(" "));
        fields.insert(c.fields.len());
        seasons.insert(c.seasons.len());
        rest.insert(c.culture.rest_days.len());
        skills.insert(c.skills.len());
        bank.insert(c.lending.and_then(|l| c.recipes.iter().find(|r| r.outputs[0].0 == l)).map(|r| planner::usable(&c, r)));
        // Which want, food apart, costs a town most to keep up.
        let l = planner::liveability(&c);
        let w = (1..N_WANT).max_by(|a, b| l.by_want[*a].total_cmp(&l.by_want[*b])).unwrap();
        dearest.insert(w);
        ways.insert((c.recipes.len() * 10 / c.goods.len()) as u32);
        names.insert(c.goods[0].name.clone());
        // Every world offers more ways of making things than it has things.
        assert!(c.recipes.len() as f32 > 1.25 * c.goods.len() as f32, "seed {seed}: {} recipes for {} goods", c.recipes.len(), c.goods.len());
    }
    assert!(goods.len() >= 10, "goods counts {goods:?}");
    assert!(raws.len() >= 5, "raw counts {raws:?}");
    assert!(resources.len() >= 4, "resource counts {resources:?}");
    assert!(depth.len() >= 2, "tier depths {depth:?}");
    assert!(long_chains > 3 && long_chains < 47, "{long_chains} of 50 worlds have long chains");
    assert!(hazards.len() >= 3, "hazard counts {hazards:?}");
    assert!(hazard_kinds.len() >= 15, "{} different sets of hazards", hazard_kinds.len());
    assert!(caps.len() >= 40, "{} different sets of founding capabilities", caps.len());
    assert!(effects.len() >= 35, "{} different sets of effect kinds", effects.len());
    assert!(fields.len() >= 3 && seasons.len() >= 3 && rest.len() == 3, "fields {fields:?} seasons {seasons:?} rest days {rest:?}");
    assert!(skills.len() >= 5, "craft counts {skills:?}");
    assert!(bank.len() == 2, "banking arrives the same way everywhere: {bank:?}");
    assert!(dearest.len() >= 3, "the same want is dearest everywhere: {dearest:?}");
    assert!(ways.len() >= 3, "recipes per ten goods {ways:?}");
    assert_eq!(names.len(), 50);
}

#[test]
fn every_world_holds_what_the_simulation_must_be_able_to_show() {
    for seed in 1..=40u64 {
        let c = generate(seed, GenOptions::default());
        // Substitutes in use: several practices for each want; in making: goods with several recipes from different inputs.
        let several = c.goods.iter().filter(|g| c.recipes.iter().filter(|r| r.outputs[0].0 == g.id).count() >= 2).count();
        assert!(several * 4 >= c.goods.len(), "seed {seed}: only {several} goods can be made more than one way");
        // Complements: practices that need two or more things together.
        assert!(c.practices.iter().filter(|p| c.has(p.tech) && p.inputs.len() + p.kit.len() >= 2).count() >= 3, "seed {seed}: few complements");
        // Joint products, tools made with tools, seasonal and unseasonal work, small and large overheads, nuisances.
        assert!(c.recipes.iter().any(|r| r.outputs.len() >= 2), "seed {seed}: no joint production");
        assert!(c.recipes.iter().any(|r| c.goods[r.outputs[0].0.ix()].class == GoodClass::Tool && !r.tools.is_empty()), "seed {seed}: no tool is made with tools");
        let swing = |r: &Recipe| r.season.iter().cloned().fold(0.0f32, f32::max) / r.season.iter().cloned().fold(f32::MAX, f32::min).max(0.01);
        assert!(c.recipes.iter().any(|r| swing(r) >= 2.5) && c.recipes.iter().any(|r| r.season.iter().all(|m| *m == 1.0)), "seed {seed}: seasons");
        let big = c.recipes.iter().map(|r| r.overhead_hours).fold(0.0f32, f32::max);
        let small = c.recipes.iter().map(|r| r.overhead_hours).fold(f32::MAX, f32::min);
        assert!(big > 1.5 && small < 0.5 && big > 8.0 * small.max(0.05), "seed {seed}: overheads {small}..{big}");
        assert!(c.recipes.iter().any(|r| !r.nuisance.is_empty()), "seed {seed}: no nuisance");
        // Most goods have more than one use.
        let uses = |g: GoodId| c.recipes.iter().filter(|r| r.inputs.iter().chain(&r.tools).any(|x| x.0 == g)).count() + c.practices.iter().filter(|p| p.inputs.iter().any(|x| x.0 == g) || p.kit.contains(&g)).count() + c.buildings.iter().filter(|b| b.materials.iter().any(|m| m.0 == g)).count();
        let multi = c.goods.iter().filter(|g| uses(g.id) >= 2).count();
        assert!(multi * 2 > c.goods.len(), "seed {seed}: only {multi} of {} goods have more than one use", c.goods.len());
        // A hotel, a school, a cure, a vice; a rite; banking possible; storeys to be raised.
        assert!(c.practices.iter().any(|p| p.teaches.is_some() && matches!(p.venue, Venue::At(_))));
        assert!(c.practices.iter().any(|p| planner::chief_want(p) == Some(Want::Health) && matches!(p.venue, Venue::At(_))));
        assert!(c.practices.iter().any(|p| p.vice >= 0.3) && c.practices.iter().any(|p| p.rite));
        assert!(c.techs.iter().any(|t| t.grants.iter().any(|g| matches!(g, TechGrant::Capability { capability: Capability::Storeys, .. }))));
        // The graph: costs over two orders of magnitude, guesses off, clarity varied, dependencies across fields.
        let unknown: Vec<&TechDef> = c.techs.iter().filter(|t| !c.known[t.id.ix()]).collect();
        let (lo, hi) = unknown.iter().fold((f32::MAX, 0.0f32), |a, t| (a.0.min(t.cost), a.1.max(t.cost)));
        assert!(hi > 80.0 * lo, "seed {seed}: tech costs {lo}..{hi}");
        assert!(unknown.iter().any(|t| t.guess > 1.8 * t.cost) && unknown.iter().any(|t| t.guess < t.cost / 1.8));
        assert!(unknown.iter().any(|t| t.clarity < 0.3) && unknown.iter().any(|t| t.clarity > 0.85));
        assert!(unknown.iter().any(|t| t.requires.iter().any(|r| c.techs[r.ix()].field != t.field)), "seed {seed}: no dependency crosses fields");
        // Prices: something worth exporting, something worth importing, something the traders will not carry.
        assert!(c.goods.iter().any(|g| g.tradeable && g.outside_price > 1.5 * g.base_price) && c.goods.iter().any(|g| g.tradeable && g.outside_price < 0.8 * g.base_price) && c.goods.iter().any(|g| !g.tradeable && g.class != GoodClass::Service));
    }
}

#[test]
fn the_planner_arithmetic_hangs_together() {
    let c = generate(11, GenOptions::default());
    let costs = planner::unit_costs(&c, false);
    for g in &c.goods {
        let i = g.id.ix();
        assert!((g.base_price - g.labour_hours * c.base_wage).abs() <= 0.002 + 0.001 * g.base_price, "{}: price {} for {} hours", g.name, g.base_price, g.labour_hours);
        if let planner::Source::Made(r) = costs.source[i] {
            // What is made at the founding carries the planner's own cost, and its recipe is one that yields it.
            assert!((g.labour_hours - costs.hours[i]).abs() <= 0.0002 + 0.001 * costs.hours[i], "{}", g.name);
            assert!(c.recipes[r.ix()].outputs.iter().any(|o| o.0 == g.id));
            // A thing costs at least the work done on its own batch, shared over what the batch yields.
            let rec = &c.recipes[r.ix()];
            if rec.outputs.len() == 1 {
                assert!(costs.hours[i] >= planner::batch_hours(rec) / planner::mean_output(&c, rec, 0) * 0.999, "{}", g.name);
            }
        }
    }
    // The plan's batches really do supply what they draw on: no good is used that is not made, bought or left over.
    let p = planner::plan(&c);
    let mut made = vec![0.0f32; c.goods.len()];
    let mut used = vec![0.0f32; c.goods.len()];
    for (r, b) in c.recipes.iter().zip(&p.batches) {
        for (i, o) in r.outputs.iter().enumerate() {
            made[o.0.ix()] += b * planner::mean_output(&c, r, i);
        }
        for (g, q) in &r.inputs {
            used[g.ix()] += b * planner::input_need(&c, r, *g, *q);
        }
    }
    for g in &c.goods {
        let i = g.id.ix();
        if matches!(costs.source[i], planner::Source::Made(_)) {
            assert!(made[i] >= used[i] * 0.995 - 1e-3, "{}: {} made, {} used by the makers", g.name, made[i], used[i]);
        }
    }
    // Founding stations are the plan's batches turned into pairs of hands.
    let hours: f32 = c.founding.iter().map(|(_, s)| s * planner::STATION_HOURS).sum();
    let direct: f32 = c.recipes.iter().zip(&p.batches).map(|(r, b)| b * planner::batch_hours(r)).sum();
    assert!((hours - direct).abs() < 0.01 * direct, "{hours} against {direct}");
}

#[test]
fn glosses_say_what_things_are_made_of() {
    for seed in [3u64, 17, 41] {
        let c = generate(seed, GenOptions { goods: 100, strangeness: 0.7 });
        for g in &c.goods {
            let ways: Vec<&Recipe> = c.recipes.iter().filter(|r| r.outputs.iter().any(|o| o.0 == g.id)).collect();
            let named = |x: &str| g.gloss.contains(x);
            let ok = if ways.is_empty() {
                // Brought by the traders.
                named("bring")
            } else {
                ways.iter().any(|r| {
                    r.inputs.iter().any(|i| named(&c.goods[i.0.ix()].name))
                        || r.site.map(|s| named(&c.resources[s.0.ix()].name)).unwrap_or(false)
                        || named(&c.goods[r.outputs[0].0.ix()].name)
                        || named(&c.buildings[r.building.ix()].name)
                })
            };
            assert!(ok, "seed {seed}: the gloss of {} says nothing of how it is come by: {}", g.name, g.gloss);
            for e in &g.effects {
                assert!(named(&effects::phrase(e, &c)), "seed {seed}: the gloss of {} is silent on {:?}", g.name, e);
            }
        }
        for b in c.buildings.iter().filter(|b| b.class == BuildingClass::Infra) {
            for e in &b.serves {
                assert!(b.gloss.contains(&effects::phrase(e, &c)));
            }
        }
        // Names are of this world's own making: lower case, and none borrowed from ours.
        for g in &c.goods {
            assert!(g.name.chars().all(|ch| ch.is_ascii_lowercase() || ch == '-'), "{}", g.name);
            for real in ["wheat", "iron", "beer", "bread", "wine", "wool", "steam", "gold", "coal"] {
                assert!(g.name != real);
            }
        }
    }
}

#[test]
fn a_world_is_made_quickly() {
    let start = std::time::Instant::now();
    for seed in 300..320u64 {
        generate(seed, GenOptions::default());
    }
    let each = start.elapsed().as_secs_f64() * 1000.0 / 20.0;
    assert!(each < 100.0, "{each:.1} ms a world");
}

/// Not a test of anything: prints what worlds look like in numbers (run with `--ignored --nocapture`).
#[test]
#[ignore]
fn survey() {
    let opt = GenOptions::default();
    let (mut lo, mut hi, mut sum) = (f32::MAX, 0.0f32, 0.0f32);
    let mut bad = 0;
    let mut rows: Vec<Vec<f32>> = Vec::new();
    let names = ["subsistence", "comfort", "founding plan", "sustenance", "rest", "company", "diversion", "health", "comfort (want)", "standing", "safety", "housing", "imports", "goods", "recipes", "practices", "buildings", "techs", "known techs", "things with effects %"];
    for seed in 1..=200u64 {
        let g = attempt_world(seed, 0, opt);
        let l = planner::liveability(&g.c);
        let v = validate(&g.c);
        if !l.problems.is_empty() || !v.is_empty() {
            bad += 1;
            println!("seed {seed}: first draw fails: {:?} {:?}", l.problems, v.iter().take(3).collect::<Vec<_>>());
        }
        lo = lo.min(g.scale);
        hi = hi.max(g.scale);
        sum += g.scale;
        let c = generate(seed, opt);
        let l = planner::liveability(&c);
        let (with, of) = effect_carriers(&c);
        let mut row = vec![l.subsistence, l.comfort, l.founding];
        row.extend(l.by_want);
        row.extend([l.housing, l.imports, c.goods.len() as f32 / 100.0, c.recipes.len() as f32 / 100.0, c.practices.len() as f32 / 100.0, c.buildings.len() as f32 / 100.0, c.techs.len() as f32 / 100.0]);
        row.push(c.known.iter().filter(|k| **k).count() as f32 / 100.0);
        row.push(with as f32 / of as f32);
        rows.push(row);
    }
    // How often the first draw fails the proof at other sizes and strangenesses (a failed draw is redrawn).
    for (goods, strangeness) in [(40u16, 0.5f32), (60, 0.0), (60, 1.0), (140, 0.0), (140, 1.0), (200, 0.5), (220, 1.0)] {
        let mut fails = Vec::new();
        for seed in 1..=150u64 {
            let g = attempt_world(seed, 0, GenOptions { goods, strangeness });
            let mut why = planner::liveability(&g.c).problems;
            why.extend(validate(&g.c));
            if !why.is_empty() {
                fails.push(format!("{seed}: {}", why[0]));
            }
        }
        println!("goods {goods} strangeness {strangeness}: {} of 150 first draws fail {:?}", fails.len(), fails.iter().take(4).collect::<Vec<_>>());
    }
    println!("first draws failing: {bad}/200; the planner's factor on hours {lo:.2}..{hi:.2}, mean {:.2}", sum / 200.0);
    for (i, name) in names.iter().enumerate() {
        let col: Vec<f32> = rows.iter().map(|r| r[i] * 100.0).collect();
        let (a, b) = col.iter().fold((f32::MAX, f32::MIN), |m, x| (m.0.min(*x), m.1.max(*x)));
        println!("  {name}: {a:.1} .. {b:.1}, mean {:.1}", col.iter().sum::<f32>() / col.len() as f32);
    }
}
