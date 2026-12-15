//! A codex as bands of foragers find it: what the land gives to hands alone is known, and everything else lies ahead
//! on a path of discovery.
//!
//! Known at the founding (the foragers' ways):
//!  * **gathering**: every way of winning a raw good from the land (a recipe on a resource, with no inputs), on its
//!    own seasons, drawing on ground that comes back or does not (`ResourceDef::renewal`). Tools help where there are
//!    any, but hands alone will do, more slowly (`economy::produce::home_rate`): the tools themselves may lie ahead;
//!  * **handwork**: ways of making something from what is gathered (one step from the land), tools or none;
//!  * **living**: the practices whose goods and kit are all of these, done at home, out of doors or anywhere (never at
//!    premises someone keeps);
//!  * **shelter**: the poorest dwelling whose stuff is all gathered or handmade - and, where the world has none, a
//!    shelter of the commonest gathered stuff, raised by hand.
//!
//! Everything else is put behind the world's techs: a tech that granted anything beyond these is unknown at the
//! founding, and what was known with no tech at all is put behind new techs, one for each step further from the land
//! its goods lie (each needing the one before), so that the path leads on from the foragers' ways to the rest. The
//! capabilities and the multipliers on yields and inputs are reckoned again from the techs still known.
use super::*;

/// What a day of an adult forager's food comes to, in kilocalories: about 2,250 (energy expenditure of Hadza adults
/// 1,900-2,600 by doubly labelled water, Pontzer et al. 2012; the 2,000-2,500 Kelly 2013, ch. 4, takes for
/// foragers' needs).
pub const KCAL_A_DAY: f32 = 2250.0;

/// Kinds of wild food, as the foraging record sorts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Forage { Root, Seed, Fruit, Sap, Fungus }

/// What foragers win of each kind of wild food eaten as gathered, in kilocalories an hour of work once it is found
/// and in season, its handling included: middling values of the post-encounter return rates compiled by Kelly
/// (2013, The Lifeways of Hunter-Gatherers, 2nd ed., table 3-3; from Simms 1987, O'Connell & Hawkes 1981, Hawkes,
/// Hill & O'Connell 1982, Hurtado & Hill 1990 and others): roots and tubers 1,000-6,000 (1,500 taken), seeds and
/// grains 100-1,700 (600), fruits and nuts 600-4,700 (1,500), honey and sap 1,000-3,300 (2,000); fungi, for which
/// the compilations give nothing, as greens, a few hundred (500).
pub fn forage_kcal_an_hour(k: Forage) -> f32 {
    match k { Forage::Root => 1500.0, Forage::Seed => 600.0, Forage::Fruit => 1500.0, Forage::Sap => 2000.0, Forage::Fungus => 500.0 }
}

/// Set how long winning each wild food from the land takes from what foragers are found to win
/// (`forage_kcal_an_hour`, by `kind`): a unit's food is what eating it as gathered yields of a day's need
/// (`KCAL_A_DAY`); the work a batch takes is set so that one at a household's pace (`economy::produce::HOME_PACE`),
/// with the recipe's tools, in its best season, wins that many kilocalories an hour. Nothing else changes.
pub fn forage_rates(c: &mut Codex, kind: impl Fn(GoodId) -> Option<Forage>) {
    let kcal_a_point = KCAL_A_DAY / c.want_fall[Want::Sustenance as usize].max(1e-3);
    for r in 0..c.recipes.len() {
        let rec = &c.recipes[r];
        if rec.site.is_none() || !rec.inputs.is_empty() || !c.recipe_known(rec.id) { continue; }
        let Some(&(g, out)) = rec.outputs.first() else { continue };
        let Some(k) = kind(g) else { continue };
        // Points of sustenance a unit gives eaten as it comes.
        let points = c.practices.iter().filter(|p| p.inputs.len() == 1 && p.inputs[0].0 == g && p.kit.is_empty())
            .filter_map(|p| p.yields.iter().find(|(w, _)| *w == Want::Sustenance).map(|(_, y)| y / p.inputs[0].1.max(1e-3))).fold(0.0f32, f32::max);
        let peak = if rec.season.is_empty() { 1.0 } else { rec.season.iter().copied().fold(0.0f32, f32::max) };
        let hours: f32 = rec.labour.iter().map(|(_, q)| *q).sum();
        if points <= 0.0 || hours <= 0.0 || out <= 0.0 || peak <= 0.0 { continue; }
        let want = crate::economy::produce::HOME_PACE * out * peak * points * kcal_a_point / forage_kcal_an_hour(k);
        let f = want / hours;
        for (_, q) in c.recipes[r].labour.iter_mut() { *q *= f; }
    }
}

/// What the bands know: which goods, recipes, practices and building types are theirs at the founding.
pub struct Foraging {
    pub goods: Vec<bool>,
    pub recipes: Vec<bool>,
    pub practices: Vec<bool>,
    pub buildings: Vec<bool>,
    pub shelter: Option<BuildingTypeId>,
}

/// The foragers' ways in this codex (as it stands, before anything is put behind a tech).
pub fn foraging(c: &Codex) -> Foraging {
    let ng = c.goods.len();
    let mut goods = vec![false; ng];
    let mut recipes = vec![false; c.recipes.len()];
    let known = |r: &Recipe| c.has(r.tech);
    for r in &c.recipes {
        if known(r) && r.site.is_some() && r.inputs.is_empty() {
            recipes[r.id.ix()] = true;
            for (g, _) in &r.outputs { goods[g.ix()] = true; }
        }
    }
    // One step on, by hand.
    let gathered = goods.clone();
    for r in &c.recipes {
        if recipes[r.id.ix()] || !known(r) || r.site.is_some() { continue; }
        let made = r.outputs.first().is_some_and(|(g, _)| c.good(*g).class != GoodClass::Service);
        if made && !r.inputs.is_empty() && r.inputs.iter().all(|(g, _)| gathered[g.ix()]) {
            recipes[r.id.ix()] = true;
            for (g, _) in &r.outputs { goods[g.ix()] = true; }
        }
    }
    let mut practices = vec![false; c.practices.len()];
    for p in &c.practices {
        let here = matches!(p.venue, Venue::Home | Venue::Outdoors | Venue::Anywhere | Venue::Visit);
        practices[p.id.ix()] = c.practice_known(p.id) && here && p.inputs.iter().all(|(g, _)| goods[g.ix()]) && p.kit.iter().all(|g| goods[g.ix()]);
    }
    let mut buildings = vec![false; c.buildings.len()];
    let mut shelter: Option<(f32, BuildingTypeId)> = None;
    for b in &c.buildings {
        match b.class {
            BuildingClass::Ground => buildings[b.id.ix()] = true,
            BuildingClass::Dwelling if b.materials.iter().all(|(g, _)| goods[g.ix()]) && c.building_known(b.id) => {
                // The poorest such: the least work to raise.
                let work = b.build_hours + b.materials.iter().map(|(_, q)| q).sum::<f32>();
                if shelter.is_none_or(|s| work < s.0) { shelter = Some((work, b.id)); }
            }
            _ => {}
        }
    }
    if let Some((_, s)) = shelter { buildings[s.ix()] = true; }
    Foraging { goods, recipes, practices, buildings, shelter: shelter.map(|s| s.1) }
}

/// Make a codex the bands' (see the module comment). Idempotent: a codex already the bands' is left as it is.
pub fn wild(c: &mut Codex) {
    let mut f = foraging(c);
    if f.shelter.is_none() { f.shelter = Some(raise_shelter(c, &f)); f.buildings.push(true); }
    let shelter = f.shelter.unwrap();
    c.landmarks.house = shelter;
    // Techs that granted anything beyond the foragers' ways are not yet found; what they granted of the foragers'
    // ways is known without them.
    let nt = c.techs.len();
    c.known.resize(nt, false);
    for t in 0..nt {
        if !c.known[t] { continue; }
        let beyond = c.techs[t].grants.iter().any(|g| match g {
            TechGrant::Recipe { recipe } => !f.recipes[recipe.ix()],
            TechGrant::Practice { practice } => !f.practices[practice.ix()],
            TechGrant::Building { building } => !f.buildings.get(building.ix()).copied().unwrap_or(false),
            _ => true,
        });
        if beyond { c.known[t] = false; }
    }
    for r in c.recipes.iter_mut() { if f.recipes[r.id.ix()] { r.tech = None; } }
    for p in c.practices.iter_mut() { if f.practices[p.id.ix()] { p.tech = None; } }
    for b in c.buildings.iter_mut() { if f.buildings.get(b.id.ix()).copied().unwrap_or(false) { b.tech = None; } }
    // What was known with no tech, and is beyond the foragers' ways: behind new techs, a step from the land at a time.
    let step_of_good = |c: &Codex, g: GoodId| c.good(g).tier.max(1) as usize;
    let mut steps: Vec<Vec<TechGrant>> = Vec::new();
    let put = |steps: &mut Vec<Vec<TechGrant>>, k: usize, g: TechGrant| { if steps.len() < k { steps.resize(k, Vec::new()); } steps[k - 1].push(g); };
    for r in &c.recipes {
        if r.tech.is_some() || f.recipes[r.id.ix()] { continue; }
        let k = r.outputs.iter().map(|(g, _)| step_of_good(c, *g)).max().unwrap_or(1);
        put(&mut steps, k, TechGrant::Recipe { recipe: r.id });
    }
    for p in &c.practices {
        if p.tech.is_some() || f.practices[p.id.ix()] { continue; }
        let k = p.inputs.iter().map(|(g, _)| step_of_good(c, *g)).chain(p.kit.iter().map(|g| step_of_good(c, *g))).max().unwrap_or(1);
        put(&mut steps, k, TechGrant::Practice { practice: p.id });
    }
    for b in &c.buildings {
        if b.tech.is_some() || f.buildings.get(b.id.ix()).copied().unwrap_or(false) { continue; }
        let k = b.materials.iter().map(|(g, _)| step_of_good(c, *g)).max().unwrap_or(1);
        put(&mut steps, k, TechGrant::Building { building: b.id });
    }
    let old_techs = c.techs.len();
    let field = c.fields.first().map(|x| x.id).unwrap_or(FieldId(0));
    let cost = if c.techs.is_empty() { 100.0 } else { c.techs.iter().map(|t| t.cost).sum::<f32>() / c.techs.len() as f32 };
    let mut prev: Option<TechId> = None;
    for (i, grants) in steps.into_iter().enumerate() {
        if grants.is_empty() { continue; }
        let id = TechId(c.techs.len() as u16);
        for g in &grants {
            match g {
                TechGrant::Recipe { recipe } => c.recipes[recipe.ix()].tech = Some(id),
                TechGrant::Practice { practice } => c.practices[practice.ix()].tech = Some(id),
                TechGrant::Building { building } => c.buildings[building.ix()].tech = Some(id),
                _ => {}
            }
        }
        let name = format!("the {} step from the land", ordinal(i + 1));
        c.techs.push(TechDef { id, name, gloss: "ways of making and living a step further from what the land gives to bare hands".into(), field, requires: prev.into_iter().collect(), cost: cost * (i + 1) as f32, guess: cost * (i + 1) as f32, grants, clarity: 0.5, materials: Vec::new(), progress: 0.0 });
        c.known.push(false);
        prev = Some(id);
    }
    // Every other tech not yet found that stood on nothing waits on the step its own grants stand at.
    let made_step = |c: &Codex, g: &TechGrant| -> usize { match g {
        TechGrant::Recipe { recipe } => c.recipes[recipe.ix()].outputs.iter().map(|(x, _)| step_of_good(c, *x)).max().unwrap_or(1),
        TechGrant::Practice { practice } => c.practices[practice.ix()].inputs.iter().map(|(x, _)| step_of_good(c, *x)).max().unwrap_or(1),
        TechGrant::Building { building } => c.buildings[building.ix()].materials.iter().map(|(x, _)| step_of_good(c, *x)).max().unwrap_or(1),
        _ => 1,
    } };
    let step_techs: Vec<TechId> = (old_techs..c.techs.len()).map(|t| TechId(t as u16)).collect();
    for t in 0..old_techs {
        if c.known[t] || !c.techs[t].requires.is_empty() || step_techs.is_empty() { continue; }
        let k = c.techs[t].grants.iter().map(|g| made_step(c, g)).max().unwrap_or(1).min(step_techs.len());
        c.techs[t].requires.push(step_techs[k - 1]);
    }
    reckon(c);
}

fn ordinal(n: usize) -> &'static str { ["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth"].get(n - 1).copied().unwrap_or("further") }

/// Capabilities and the multipliers on yields and inputs, from the techs known (and nothing else).
pub fn reckon(c: &mut Codex) {
    c.capability = [0; N_CAPABILITY];
    c.yield_of = vec![1.0; c.recipes.len()];
    c.thrift_of.clear();
    for t in 0..c.techs.len() {
        if !c.known.get(t).copied().unwrap_or(false) { continue; }
        for g in c.techs[t].grants.clone() {
            match g {
                TechGrant::Capability { capability, levels } => c.capability[capability as usize] = c.capability[capability as usize].saturating_add(levels),
                TechGrant::Yield { recipe, factor } => if let Some(y) = c.yield_of.get_mut(recipe.ix()) { *y *= factor; },
                TechGrant::Thrift { recipe, good, factor } => c.thrift_of.push((recipe, good, factor)),
                _ => {}
            }
        }
    }
}

/// A shelter where the world has no dwelling of gathered stuff: raised by hand from the gathered stuff the poorest
/// dwelling the world knows is made of most (or, failing that, the commonest gathered stuff that is not food), with
/// the work its house takes for each tile, a single household's.
fn raise_shelter(c: &mut Codex, f: &Foraging) -> BuildingTypeId {
    let mut food = vec![false; c.goods.len()];
    for p in &c.practices { if p.yields.iter().any(|(w, y)| *w == Want::Sustenance && *y > 0.0) { for (g, _) in &p.inputs { food[g.ix()] = true; } } }
    let poorest = c.buildings.iter().filter(|b| b.class == BuildingClass::Dwelling).min_by(|a, b| a.quality.total_cmp(&b.quality)).cloned();
    let stuff = (0..c.goods.len()).filter(|g| f.goods[*g] && !food[*g] && c.goods[*g].class != GoodClass::Service)
        .max_by(|a, b| c.goods[*a].bulk.total_cmp(&c.goods[*b].bulk).then(b.cmp(a))).map(|g| GoodId(g as u16));
    let id = BuildingTypeId(c.buildings.len() as u16);
    let (hours, builder, style, q) = poorest.as_ref().map(|b| (b.build_hours, b.builder, b.style, b.quality)).unwrap_or((60.0, c.common, [0; 6], 0.3));
    let qty = poorest.as_ref().map(|b| b.materials.iter().map(|(_, q)| q).sum::<f32>()).unwrap_or(6.0);
    c.buildings.push(BuildingType {
        id, name: "shelter".into(), gloss: "a shelter of gathered stuff, raised by hand".into(), class: BuildingClass::Dwelling,
        min_size: (2, 2), max_size: (2, 2), max_storeys: 1, units_per_10: 2.5, materials: stuff.map(|g| vec![(g, qty)]).unwrap_or_default(),
        build_hours: hours, builder, upkeep: poorest.as_ref().map(|b| b.upkeep).unwrap_or(0.1), serves: Vec::new(), reach: 0, quality: q * 0.6, tech: None, style,
    });
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A generated world is found by foragers: they can eat from the land by hand and raise a shelter, nothing they
    /// know needs premises or tools they cannot make, and the rest of the world's ways lie ahead behind techs.
    #[test]
    fn a_generated_world_is_found_by_foragers() {
        for seed in 1..=8u64 {
            let c = crate::codex::gen::generate(seed, crate::codex::gen::GenOptions::default());
            assert!(crate::codex::gen::forager_fed(&c), "seed {seed}: the foragers cannot eat");
            assert!(c.building_known(c.landmarks.house) && c.building(c.landmarks.house).class == BuildingClass::Dwelling, "seed {seed}: no shelter");
            let f = foraging(&c);
            for r in c.recipes.iter().filter(|r| c.recipe_known(r.id)) {
                assert!(r.inputs.iter().all(|(g, _)| f.goods[g.ix()]), "seed {seed}: {} needs what foragers lack", r.name);
            }
            for p in c.practices.iter().filter(|p| c.practice_known(p.id)) { assert!(!matches!(p.venue, Venue::At(_)), "seed {seed}: {} needs premises", p.name); }
            let (kr, kp, unknown) = (c.recipes.iter().filter(|r| c.recipe_known(r.id)).count(), c.practices.iter().filter(|p| c.practice_known(p.id)).count(), c.known.iter().filter(|k| !**k).count());
            assert!(unknown > 0, "seed {seed}: nothing left to find");
            eprintln!("seed {seed}: {kr} of {} recipes, {kp} of {} practices known; {unknown} techs to find; shelter {}", c.recipes.len(), c.practices.len(), c.building(c.landmarks.house).name);
        }
    }
}
