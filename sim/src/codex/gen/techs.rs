//! What can be discovered. Everything a world holds that is not known at
//! the founding is put behind a tech here: goods nobody yet makes, further
//! ways of making known ones, building types, better yields, thrift, the
//! twelve capabilities by degrees, shields against the hazards, and things
//! that become true of the whole town. What is known at the founding is
//! written down as techs too (the old lore of each trade), so that the graph
//! has its roots in what the town already does.
use super::*;

fn round2(x: f32) -> f32 {
    (x * 100.0).round() / 100.0
}

/// A tech before it has its number.
struct Draft {
    name: String,
    theme: Theme,
    requires: Vec<usize>,
    grants: Vec<TechGrant>,
    /// Scholar-days before depth and luck.
    cost: f32,
    known: bool,
    /// Its workings are of the unseen kind: harder to guess at.
    dark: bool,
    plain: bool,
}

struct Words {
    making: String,
    way: String,
    mastery: String,
    raising: String,
    warding: String,
    lore: String,
    ordinals: [String; 3],
}

struct Build<'a> {
    g: &'a mut Gen,
    d: Vec<Draft>,
    w: Words,
    used: Vec<String>,
    /// The draft that makes each good available, each building type buildable.
    good: Vec<Option<usize>>,
    building: Vec<Option<usize>>,
    recipe: Vec<Option<usize>>,
}

impl Build<'_> {
    fn name(&mut self, base: String) -> String {
        let mut n = base.clone();
        let mut i = 0;
        while self.used.contains(&n) {
            n = if i < 3 { format!("{base} {}", self.w.ordinals[i]) } else { self.g.nm.fresh(&mut self.g.rng) };
            i += 1;
        }
        self.used.push(n.clone());
        n
    }
    fn push(&mut self, name: String, theme: Theme, mut requires: Vec<usize>, grants: Vec<TechGrant>, cost: f32) -> usize {
        requires.sort();
        requires.dedup();
        let name = self.name(name);
        self.d.push(Draft { name, theme, requires, grants, cost, known: false, dark: theme == Theme::Unseen, plain: false });
        self.d.len() - 1
    }
    /// The drafts that must come before a recipe can be used: those of whatever it needs that is not had at the founding.
    fn needs(&self, r: &Recipe) -> Vec<usize> {
        let mut v: Vec<usize> = r.inputs.iter().chain(r.tools.iter()).filter_map(|x| self.good[x.0.ix()]).collect();
        v.extend(self.building[r.building.ix()]);
        v
    }
    /// A root or two for a new draft: something already known in its field, and now and then a finding from another.
    fn roots(&mut self, theme: Theme, n_known: usize) -> Vec<usize> {
        let mut v = Vec::new();
        let same: Vec<usize> = (0..n_known).filter(|i| self.d[*i].theme == theme).collect();
        if !same.is_empty() && self.g.rng.chance(0.6) {
            v.push(same[self.g.rng.index(same.len())]);
        }
        if self.d.len() > n_known && self.g.rng.chance(0.3) {
            let i = n_known + self.g.rng.index(self.d.len() - n_known);
            if self.g.theme_field[self.d[i].theme as usize] != self.g.theme_field[theme as usize] {
                v.push(i);
            }
        }
        v
    }
}

fn effect_theme(e: &Effect) -> Theme {
    match e {
        Effect::Watch { .. } | Effect::Might { .. } => Theme::Arms,
        Effect::Contagion { .. } | Effect::Heal { .. } | Effect::Mortality { .. } | Effect::Fertility { .. } | Effect::Vigour { .. } => Theme::Body,
        Effect::Bounty { .. } => Theme::Land,
        Effect::Keeping { .. } => Theme::Hearth,
        Effect::Pace { .. } | Effect::Amenity { .. } => Theme::Raising,
        Effect::Candour { .. } | Effect::Aptitude { .. } => Theme::Number,
        _ => Theme::Unseen,
    }
}
fn hazard_theme(k: HazardKind) -> Theme {
    match k {
        HazardKind::Blight => Theme::Land,
        HazardKind::Sickness => Theme::Body,
        HazardKind::Ruin | HazardKind::Inundation => Theme::Raising,
        HazardKind::Incursion => Theme::Arms,
        HazardKind::Derangement => Theme::Unseen,
    }
}
fn capability_theme(c: Capability) -> Theme {
    match c {
        Capability::Storeys | Capability::Carriage | Capability::Raising => Theme::Raising,
        Capability::Reckoning | Capability::Records | Capability::Word | Capability::Teaching => Theme::Number,
        Capability::Storage => Theme::Hearth,
        Capability::Healing => Theme::Body,
        Capability::Arms | Capability::Watching => Theme::Arms,
        Capability::Works => Theme::Fire,
    }
}

/// The techs that raise one capability, each resting on the one before. Returns the first.
fn capability_chain(b: &mut Build, cap: Capability, n_known: usize, most: usize) -> usize {
    let levels = (1 + b.g.weighted(&[0.35, 0.45, 0.2])).min(most.max(1));
    let word = b.g.nm.fresh(&mut b.g.rng);
    let theme = capability_theme(cap);
    let mut prev: Option<usize> = None;
    let mut first = 0;
    for l in 0..levels {
        let mut requires: Vec<usize> = prev.into_iter().collect();
        if l == 0 || b.g.rng.chance(0.5) {
            requires.extend(b.roots(theme, n_known));
        }
        if b.g.rng.chance(0.35) && b.d.len() > n_known {
            requires.push(n_known + b.g.rng.index(b.d.len() - n_known));
        }
        let step = if l + 1 == levels && b.g.rng.chance(0.15) { 2 } else { 1 };
        let cost = [120.0, 380.0, 1100.0][l] * b.g.rng.range(0.6, 1.7) * step as f32;
        let t = b.push(word.clone(), theme, requires, vec![TechGrant::Capability { capability: cap, levels: step }], cost);
        if l == 0 {
            first = t;
        }
        prev = Some(t);
    }
    first
}

/// The fields of study: the world's themes gathered three to six ways, each with its scholars' craft.
pub(crate) fn fields(g: &mut Gen) {
    let n = g.rng.int(3, 6) as usize;
    let mut themes = ALL_THEMES.to_vec();
    g.rng.shuffle(&mut themes);
    let role_end = g.nm.tongue.role[1].clone();
    for f in 0..n {
        let mine: Vec<Theme> = themes.iter().enumerate().filter(|(i, _)| i % n == f).map(|(_, t)| *t).collect();
        let root = g.nm.fresh(&mut g.rng);
        let name = g.nm.derive(&mut g.rng, &root, END_LORE);
        let sid = SkillId(g.c.skills.len() as u16);
        let craft = g.nm.derive(&mut g.rng, &root, END_CRAFT);
        let role = g.nm.claim(&mut g.rng, &format!("{root}{role_end}"));
        g.c.skills.push(SkillDef { id: sid, name: craft, role, learn_days: g.rng.range(150.0, 260.0).round(), bookish: round2(g.rng.range(0.85, 1.0)) });
        let phrases: Vec<String> = mine.iter().map(|t| t.phrase().to_string()).collect();
        g.c.fields.push(FieldDef { id: FieldId(f as u16), name, gloss: format!("the study of {}", join_and(&phrases)), scholars: sid });
        for t in mine {
            g.theme_field[t as usize] = FieldId(f as u16);
        }
    }
}

pub(crate) fn build(g: &mut Gen) {
    let w = Words {
        making: g.nm.fresh(&mut g.rng),
        way: g.nm.fresh(&mut g.rng),
        mastery: g.nm.fresh(&mut g.rng),
        raising: g.nm.fresh(&mut g.rng),
        warding: g.nm.fresh(&mut g.rng),
        lore: g.nm.fresh(&mut g.rng),
        ordinals: [g.nm.fresh(&mut g.rng), g.nm.fresh(&mut g.rng), g.nm.fresh(&mut g.rng)],
    };
    let (ng, nb, nr) = (g.c.goods.len(), g.c.buildings.len(), g.c.recipes.len());
    let mut b = Build { g, d: Vec::new(), w, used: Vec::new(), good: vec![None; ng], building: vec![None; nb], recipe: vec![None; nr] };

    // ---- the old lore: what the town knows how to make on the first day, a trade at a time.
    let mut old: Vec<usize> = (0..nr).filter(|r| b.g.rfound[*r] && b.g.c.recipes[*r].site.is_none()).collect();
    old.sort_by_key(|r| (b.g.c.recipes[*r].building, *r));
    // The graph is to hold no more than a hundred and fifty techs. What must each have one of its own is counted
    // first: new goods, building types, the capabilities (two apiece at most on average), shields, town-wide findings.
    let new_goods = (0..ng).filter(|i| !b.g.gfound[*i] && b.g.gmade[*i].map(|r| b.g.c.recipes[r.ix()].outputs[0].0.ix() == *i).unwrap_or(false)).count();
    let new_ways = (0..nr).filter(|r| !b.g.rfound[*r] && b.g.ralt[*r]).count();
    let fixed = (0..nb).filter(|i| !b.g.bfound[*i]).count() + 2 * N_CAPABILITY + 4 + b.g.shield_techs.len() + b.g.town_effects.len() + 6;
    let n_known = (((new_goods + new_ways + 40) as f32 / 3.4).round() as usize).clamp(15, 32).min(old.len().max(1));
    // Where new goods alone would crowd the graph, a good made from another new good is found along with it.
    let mut to_fold = (new_goods + fixed + n_known + 10).saturating_sub(150);
    let per = (old.len() as f32 / n_known as f32).ceil().max(1.0) as usize;
    let mut chunk: Vec<usize> = Vec::new();
    let flush = |b: &mut Build, chunk: &mut Vec<usize>| {
        if chunk.is_empty() {
            return;
        }
        let first = chunk[0];
        let theme = Theme::of(b.g.rcraft[first]);
        let bname = b.g.c.buildings[b.g.c.recipes[first].building.ix()].name.clone();
        let name = format!("{bname} {}", b.w.lore);
        let grants: Vec<TechGrant> = chunk.iter().map(|r| TechGrant::Recipe { recipe: RecipeId(*r as u16) }).collect();
        let before: Vec<usize> = (0..b.d.len()).filter(|i| b.d[*i].theme == theme).collect();
        let requires = if !before.is_empty() && b.g.rng.chance(0.3) { vec![before[b.g.rng.index(before.len())]] } else { Vec::new() };
        let cost = b.g.rng.range(20.0, 200.0);
        let i = b.push(name, theme, requires, grants, cost);
        b.d[i].known = true;
        for r in chunk.drain(..) {
            b.recipe[r] = Some(i);
        }
    };
    for r in old {
        let new_place = chunk.first().map(|c| b.g.c.recipes[*c].building != b.g.c.recipes[r].building).unwrap_or(false);
        if chunk.len() >= per || (new_place && chunk.len() * 2 >= per) {
            flush(&mut b, &mut chunk);
        }
        chunk.push(r);
    }
    flush(&mut b, &mut chunk);
    let n_known = b.d.len();

    // Keeping accounts for others waits on a step in reckoning, where the town does not begin with the art.
    let reckoning = match b.g.c.lending {
        Some(l) if !b.g.gfound[l.ix()] => Some(capability_chain(&mut b, Capability::Reckoning, n_known, 3)),
        _ => None,
    };

    // ---- goods nobody yet makes.
    for i in 0..ng {
        if b.g.gfound[i] || b.good[i].is_some() {
            continue;
        }
        let Some(r) = b.g.gmade[i] else { continue };
        if let Some(t) = b.recipe[r.ix()] {
            // It comes out alongside something else that is not made yet either.
            b.good[i] = Some(t);
            continue;
        }
        let rec = b.g.c.recipes[r.ix()].clone();
        let theme = Theme::of(b.g.rcraft[r.ix()]);
        let mut requires = b.needs(&rec);
        let new_place = !b.g.bfound[rec.building.ix()] && b.building[rec.building.ix()].is_none();
        if let (true, Some(t), false, false) = (to_fold > 0, requires.iter().copied().max(), new_place, b.g.c.lending == Some(GoodId(i as u16))) {
            to_fold -= 1;
            requires.retain(|x| *x != t);
            b.d[t].requires.extend(requires);
            b.d[t].requires.sort();
            b.d[t].requires.dedup();
            b.d[t].grants.push(TechGrant::Recipe { recipe: r });
            b.d[t].cost *= 1.5;
            b.recipe[r.ix()] = Some(t);
            for (o, _) in &rec.outputs {
                if !b.g.gfound[o.ix()] && b.good[o.ix()].is_none() {
                    b.good[o.ix()] = Some(t);
                }
            }
            continue;
        }
        requires.extend(b.roots(theme, n_known));
        if b.g.c.lending == Some(GoodId(i as u16)) {
            requires.extend(reckoning);
        }
        let mut grants = vec![TechGrant::Recipe { recipe: r }];
        if !b.g.bfound[rec.building.ix()] && b.building[rec.building.ix()].is_none() {
            grants.insert(0, TechGrant::Building { building: rec.building });
        }
        let tier = b.g.c.goods[i].tier as f32;
        let cost = b.g.rng.range(60.0, 260.0) * (1.0 + 0.25 * tier);
        let name = format!("{} {}", b.g.c.goods[i].name, b.w.making);
        let t = b.push(name, theme, requires, grants, cost);
        b.recipe[r.ix()] = Some(t);
        if !b.g.bfound[rec.building.ix()] && b.building[rec.building.ix()].is_none() {
            b.building[rec.building.ix()] = Some(t);
        }
        for (o, _) in &rec.outputs {
            if !b.g.gfound[o.ix()] && b.good[o.ix()].is_none() {
                b.good[o.ix()] = Some(t);
            }
        }
    }

    // ---- further ways of making things. Where a world has a great many, they are found two at a time.
    let alts: Vec<usize> = (0..nr).filter(|r| !b.g.rfound[*r] && b.recipe[*r].is_none()).collect();
    // The graph is to stay under a hundred and fifty: what else is to come needs some forty places.
    let room = 144usize.saturating_sub(b.d.len() + fixed).max(3);
    let group = alts.len().div_ceil(room);
    let pair = group > 1;
    let mut last: Option<(usize, Theme)> = None;
    for r in alts {
        let rec = b.g.c.recipes[r].clone();
        let out = rec.outputs[0].0;
        let theme = Theme::of(b.g.rcraft[r]);
        let mut requires = b.needs(&rec);
        requires.extend(b.good[out.ix()]);
        let new_place = !b.g.bfound[rec.building.ix()] && b.building[rec.building.ix()].is_none();
        let t = match last {
            Some((t, _)) if pair && !new_place && b.d[t].grants.len() < group => {
                requires.retain(|x| *x != t);
                b.d[t].requires.extend(requires);
                b.d[t].requires.sort();
                b.d[t].requires.dedup();
                b.d[t].grants.push(TechGrant::Recipe { recipe: RecipeId(r as u16) });
                b.d[t].cost *= 1.6;
                t
            }
            _ => {
                requires.extend(b.roots(theme, n_known));
                let mut grants = vec![TechGrant::Recipe { recipe: RecipeId(r as u16) }];
                if new_place {
                    grants.insert(0, TechGrant::Building { building: rec.building });
                }
                let cost = b.g.rng.range(35.0, 220.0);
                let name = format!("{} {}", b.g.c.goods[out.ix()].name, b.w.way);
                let t = b.push(name, theme, requires, grants, cost);
                if new_place {
                    b.building[rec.building.ix()] = Some(t);
                }
                t
            }
        };
        b.recipe[r] = Some(t);
        last = Some((t, theme));
    }

    // ---- practices that wait on something: they come with the last thing they wait for.
    for pi in 0..b.g.c.practices.len() {
        if b.g.pfound[pi] {
            continue;
        }
        let p = &b.g.c.practices[pi];
        let mut waits: Vec<usize> = p.inputs.iter().map(|x| x.0).chain(p.kit.iter().copied()).filter_map(|x| b.good[x.ix()]).collect();
        if let Venue::At(v) = p.venue {
            waits.extend(b.building[v.ix()]);
        }
        waits.sort();
        waits.dedup();
        let Some(t) = waits.pop() else { continue };
        b.d[t].grants.push(TechGrant::Practice { practice: PracticeId(pi as u16) });
        b.d[t].requires.extend(waits);
        b.d[t].requires.sort();
        b.d[t].requires.dedup();
        b.g.c.practices[pi].tech = Some(TechId(t as u16));
    }

    // ---- building types not yet devised.
    for bi in 0..nb {
        if b.g.bfound[bi] || b.building[bi].is_some() {
            continue;
        }
        let t = b.g.c.buildings[bi].clone();
        let theme = match t.class {
            BuildingClass::Infra => t.serves.first().map(|e| match e {
                Effect::Shield { hazard, .. } => hazard_theme(b.g.c.hazards[hazard.ix()].kind),
                e => effect_theme(e),
            }).unwrap_or(Theme::Raising),
            _ => Theme::Raising,
        };
        let mut requires: Vec<usize> = t.materials.iter().filter_map(|x| b.good[x.0.ix()]).collect();
        requires.extend(b.roots(theme, n_known));
        let cost = match (t.class, b.g.bshield[bi]) {
            (_, true) => b.g.rng.range(250.0, 1100.0),
            (BuildingClass::Infra, _) => b.g.rng.range(150.0, 900.0),
            _ => b.g.rng.range(180.0, 600.0),
        };
        let name = format!("{} {}", t.name, b.w.raising);
        let i = b.push(name, theme, requires, vec![TechGrant::Building { building: BuildingTypeId(bi as u16) }], cost);
        b.building[bi] = Some(i);
    }

    // ---- the capabilities, a level at a time.
    let mut caps = ALL_CAPABILITIES.to_vec();
    b.g.rng.shuffle(&mut caps);
    let after = b.g.shield_techs.len() + b.g.town_effects.len() + 6;
    for (i, cap) in caps.into_iter().enumerate() {
        if cap != Capability::Reckoning || reckoning.is_none() {
            // Each capability gets its first step whatever happens; further steps only while the graph has room.
            let room = 150usize.saturating_sub(b.d.len() + after + (N_CAPABILITY - i));
            capability_chain(&mut b, cap, n_known, 1 + room);
        }
    }

    // ---- shields and things true of the whole town.
    for (h, factor) in b.g.shield_techs.clone() {
        let hz = b.g.c.hazards[h.ix()].clone();
        let theme = hazard_theme(hz.kind);
        let mut requires = b.roots(theme, n_known);
        if b.d.len() > n_known + 4 && b.g.rng.chance(0.6) {
            requires.push(n_known + b.g.rng.index(b.d.len() - n_known));
        }
        let cost = b.g.rng.range(350.0, 1500.0) * (1.0 + (1.0 - factor));
        let name = format!("{} {}", hz.name, b.w.warding);
        b.push(name, theme, requires, vec![TechGrant::Shield { hazard: h, factor }], cost);
    }
    for e in b.g.town_effects.clone() {
        let theme = if b.g.rng.chance(0.5) { Theme::Unseen } else { effect_theme(&e) };
        let mut requires = b.roots(theme, n_known);
        // The deep things rest on other findings.
        for _ in 0..b.g.rng.int(1, 2) {
            if b.d.len() > n_known {
                requires.push(n_known + b.g.rng.index(b.d.len() - n_known));
            }
        }
        let cost = b.g.rng.range(450.0, 2600.0);
        let name = b.g.nm.fresh(&mut b.g.rng);
        let t = b.push(name, theme, requires, vec![TechGrant::Standing { effect: e }], cost);
        b.d[t].dark = true;
    }

    // ---- better yields and thrift, until the graph is as large as the world is rich.
    let target = ((b.g.opt.goods as f32 * b.g.rng.range(1.0, 1.25)).round() as usize).clamp(82, 148).max(b.d.len() + 8).min(150);
    let mut by_theme: Vec<Vec<usize>> = vec![Vec::new(); N_THEME];
    let mut guard = 0;
    while b.d.len() < target && guard < 600 {
        guard += 1;
        let r = b.g.rng.index(nr);
        let rec = b.g.c.recipes[r].clone();
        let theme = Theme::of(b.g.rcraft[r]);
        let out = rec.outputs[0].0;
        let mut requires: Vec<usize> = b.recipe[r].into_iter().collect();
        requires.extend(b.good[out.ix()]);
        // A deeper finding builds on a shallower one in the same line of work, and is worth more.
        let deeper = !by_theme[theme as usize].is_empty() && b.g.rng.chance(0.4);
        if deeper {
            let v = &by_theme[theme as usize];
            requires.push(v[b.g.rng.index(v.len())]);
        } else {
            requires.extend(b.roots(theme, n_known));
        }
        let boost = if deeper { 1.6 } else { 1.0 };
        let thrift = !rec.inputs.is_empty() && b.g.rng.chance(0.35);
        let (grants, cost) = if thrift {
            let (x, _) = rec.inputs[b.g.rng.index(rec.inputs.len())];
            let factor = round2(b.g.rng.range(0.6, 0.88));
            (vec![TechGrant::Thrift { recipe: RecipeId(r as u16), good: x, factor }], (1.0 - factor) * 300.0 * boost)
        } else {
            let gain = b.g.rng.range(0.08, 0.3) * boost;
            let mut grants = vec![TechGrant::Yield { recipe: RecipeId(r as u16), factor: round2(1.0 + gain) }];
            let mut cost = gain * 260.0;
            // Now and then a finding betters everything done in one kind of premises.
            if b.g.rng.chance(0.2) {
                for r2 in 0..nr {
                    if r2 != r && b.g.c.recipes[r2].building == rec.building && b.g.rfound[r2] == b.g.rfound[r] && grants.len() < 4 && b.recipe[r2] == b.recipe[r] {
                        grants.push(TechGrant::Yield { recipe: RecipeId(r2 as u16), factor: round2(1.0 + gain * 0.7) });
                        cost *= 1.5;
                    }
                }
            }
            (grants, cost)
        };
        let name = format!("{} {}", b.g.c.goods[out.ix()].name, b.w.mastery);
        let luck = b.g.rng.range(0.6, 1.5);
        let t = b.push(name, theme, requires, grants, cost * luck);
        b.d[t].plain = true;
        by_theme[theme as usize].push(t);
    }

    // ---- number them and write them into the codex.
    let n = b.d.len();
    // No field of study is left empty: one with nothing in it takes over a plain finding from a fuller one.
    let mut field_of: Vec<FieldId> = b.d.iter().map(|d| b.g.theme_field[d.theme as usize]).collect();
    for f in 0..b.g.c.fields.len() {
        if !field_of.iter().any(|x| x.ix() == f) {
            let spare: Vec<usize> = (0..n).filter(|i| !b.d[*i].known && field_of.iter().filter(|x| **x == field_of[*i]).count() > 3).collect();
            let plain: Vec<usize> = spare.iter().copied().filter(|i| b.d[*i].plain).collect();
            let pool = if plain.is_empty() { spare } else { plain };
            for _ in 0..3.min(pool.len()) {
                let i = pool[b.g.rng.index(pool.len())];
                field_of[i] = FieldId(f as u16);
            }
        }
    }
    let mut depth = vec![0u32; n];
    for i in 0..n {
        b.d[i].requires.retain(|x| *x < i);
        depth[i] = b.d[i].requires.iter().filter(|x| !b.d[**x].known).map(|x| depth[*x] + 1).max().unwrap_or(0);
    }
    // Whatever else, there is something cheap to find and something very dear: two orders of magnitude between them.
    let unknown: Vec<usize> = (0..n).filter(|i| !b.d[*i].known).collect();
    let cost_of = |b: &Build, i: usize| (b.d[i].cost * (1.0 + 0.3 * depth[i] as f32)).round().max(8.0);
    let dearest = unknown.iter().map(|i| cost_of(&b, *i)).fold(0.0f32, f32::max);
    let mut cheap: Vec<usize> = unknown.iter().copied().filter(|i| b.d[*i].plain && depth[*i] == 0).collect();
    if cheap.is_empty() {
        cheap = unknown.iter().copied().filter(|i| depth[*i] == 0).collect();
    }
    cheap.sort_by(|x, y| cost_of(&b, *x).total_cmp(&cost_of(&b, *y)));
    for (j, i) in cheap.into_iter().take(3).enumerate() {
        let most = dearest / (130.0 - 25.0 * j as f32);
        if cost_of(&b, i) > most {
            b.d[i].cost = most.max(8.0);
        }
    }
    let founding_goods: Vec<GoodId> = [K::Page, K::Ink, K::Light, K::Book, K::Extract, K::Essence, K::Potent, K::Dye, K::Metal, K::Glass]
        .iter()
        .flat_map(|k| b.g.goods_of(&[*k]))
        .filter(|x| b.g.gfound[x.ix()])
        .collect();
    for i in 0..n {
        let d = &b.d[i];
        let cost = if d.known { d.cost.round() } else { (d.cost * (1.0 + 0.3 * depth[i] as f32)).round().max(8.0) };
        let (guess, clarity, progress) = if d.known {
            (cost, 1.0, cost)
        } else {
            let wrong = 3f32.powf(b.g.rng.range(-1.0, 1.0));
            let clarity = if d.dark { b.g.rng.range(0.05, 0.6) } else if d.plain { b.g.rng.range(0.6, 1.0) } else { b.g.rng.range(0.2, 1.0) };
            ((cost * wrong).round().max(3.0), round2(clarity), 0.0)
        };
        let mut materials = Vec::new();
        if !d.known && !founding_goods.is_empty() && b.g.rng.chance(0.6) {
            for _ in 0..b.g.rng.int(1, 2) {
                let x = founding_goods[b.g.rng.index(founding_goods.len())];
                if !materials.iter().any(|m: &(GoodId, f32)| m.0 == x) {
                    materials.push((x, round2(b.g.rng.range(0.05, 0.5))));
                }
            }
        }
        let d = &b.d[i];
        let id = TechId(i as u16);
        for gr in &d.grants {
            match gr {
                TechGrant::Recipe { recipe } => b.g.c.recipes[recipe.ix()].tech = Some(id),
                TechGrant::Practice { practice } => b.g.c.practices[practice.ix()].tech = Some(id),
                TechGrant::Building { building } => b.g.c.buildings[building.ix()].tech = Some(id),
                _ => {}
            }
        }
        b.g.c.techs.push(TechDef {
            id,
            name: d.name.clone(),
            gloss: String::new(),
            field: field_of[i],
            requires: d.requires.iter().map(|x| TechId(*x as u16)).collect(),
            cost,
            guess,
            grants: d.grants.clone(),
            clarity,
            materials,
            progress,
        });
        b.g.c.known.push(d.known);
    }
    b.g.c.yield_of = vec![1.0; nr];
}
