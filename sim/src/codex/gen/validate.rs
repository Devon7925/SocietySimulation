//! Every structural promise a codex makes, checked. An empty list means the
//! codex can be handed to the rest of the simulation without any of it
//! having to defend itself against a dangling id or an unusable thing.
//! (Whether a town can *live* on the codex is the planner's question:
//! `planner::liveability`.)
use super::*;
use std::collections::BTreeSet;

fn key(s: &str) -> String {
    let t = s.trim().to_lowercase().replace(['_', '-'], " ");
    t.strip_suffix('s').map(|x| x.to_string()).unwrap_or(t)
}

struct Check<'a> {
    c: &'a Codex,
    out: Vec<String>,
}

impl Check<'_> {
    fn fail(&mut self, msg: String) {
        if self.out.len() < 200 {
            self.out.push(msg);
        }
    }
    fn need(&mut self, ok: bool, msg: impl FnOnce() -> String) {
        if !ok {
            self.fail(msg());
        }
    }
    fn good(&self, g: GoodId) -> bool {
        g.ix() < self.c.goods.len()
    }
    fn unique(&mut self, what: &str, names: Vec<String>) {
        let mut seen = BTreeSet::new();
        for n in names {
            if n.trim().is_empty() {
                self.fail(format!("{what} with an empty name"));
            } else if !seen.insert(key(&n)) {
                self.fail(format!("two {what}s are called {n}"));
            }
        }
    }
    fn effect(&mut self, e: &Effect, on: &str) {
        let ok = match *e {
            Effect::WantRate { factor, days, .. } => factor > 0.0 && days >= 0.0,
            Effect::Heal { points } => points.is_finite(),
            Effect::Mortality { factor, days } | Effect::Fertility { factor, days } | Effect::Vigour { factor, days } | Effect::Aptitude { factor, days } | Effect::Pace { factor, days } | Effect::Might { factor, days } | Effect::Foresight { factor, days } => factor > 0.0 && days >= 0.0,
            Effect::Disposition { pref, shift, days, .. } => pref < 16 && shift.abs() <= 1.0 && days >= 0.0,
            Effect::Watch { factor } | Effect::Candour { factor } | Effect::Bounty { factor } | Effect::Keeping { factor } | Effect::Amenity { factor } | Effect::Contagion { factor } => factor > 0.0,
            Effect::Shield { hazard, factor } => hazard.ix() < self.c.hazards.len() && (0.0..=1.0).contains(&factor),
        };
        self.need(ok, || format!("{on} carries an effect out of range: {e:?}"));
    }
}

pub fn validate(c: &Codex) -> Vec<String> {
    let mut k = Check { c, out: Vec::new() };
    let known = |t: Option<TechId>| c.has(t);

    // ---- ids are dense: the i-th thing has id i.
    macro_rules! dense {
        ($v:expr, $what:expr) => {
            for (i, x) in $v.iter().enumerate() {
                k.need(x.id.ix() == i, || format!("{} {} has id {}", $what, i, x.id.ix()));
            }
        };
    }
    dense!(c.goods, "good");
    dense!(c.resources, "resource");
    dense!(c.skills, "skill");
    dense!(c.recipes, "recipe");
    dense!(c.practices, "practice");
    dense!(c.buildings, "building type");
    dense!(c.fields, "field");
    dense!(c.techs, "tech");
    dense!(c.hazards, "hazard");
    dense!(c.seasons, "season");
    k.need(!c.goods.is_empty() && !c.recipes.is_empty() && !c.practices.is_empty() && !c.buildings.is_empty() && !c.skills.is_empty(), || "the codex is empty".into());
    if !k.out.is_empty() {
        return k.out;
    }

    // ---- names and glosses.
    k.unique("good", c.goods.iter().map(|x| x.name.clone()).collect());
    k.unique("resource", c.resources.iter().map(|x| x.name.clone()).collect());
    k.unique("recipe", c.recipes.iter().map(|x| x.name.clone()).collect());
    k.unique("practice", c.practices.iter().map(|x| x.name.clone()).collect());
    k.unique("building type", c.buildings.iter().map(|x| x.name.clone()).collect());
    k.unique("field", c.fields.iter().map(|x| x.name.clone()).collect());
    k.unique("tech", c.techs.iter().map(|x| x.name.clone()).collect());
    k.unique("hazard", c.hazards.iter().map(|x| x.name.clone()).collect());
    k.unique("season", c.seasons.iter().map(|x| x.name.clone()).collect());
    k.unique("craft", c.skills.iter().flat_map(|x| [x.name.clone(), x.role.clone()]).collect());
    for g in &c.goods {
        k.need(!g.gloss.is_empty() && !g.unit.is_empty(), || format!("good {} has no gloss or unit", g.name));
    }
    for b in &c.buildings {
        k.need(!b.gloss.is_empty(), || format!("building type {} has no gloss", b.name));
    }
    for t in &c.techs {
        k.need(!t.gloss.is_empty(), || format!("tech {} has no gloss", t.name));
    }
    for h in &c.hazards {
        k.need(!h.gloss.is_empty(), || format!("hazard {} has no gloss", h.name));
    }
    for p in &c.practices {
        k.need(!p.did.is_empty() && !p.doing.is_empty(), || format!("practice {} has no diary or activity line", p.name));
    }

    // ---- the calendar and the customs.
    k.need((2..=5).contains(&c.seasons.len()), || format!("{} seasons", c.seasons.len()));
    let mut day = 0;
    for s in &c.seasons {
        k.need(s.start == day && s.days >= 1, || format!("season {} starts on day {} (expected {})", s.name, s.start, day));
        k.need((-1.0..=1.0).contains(&s.harshness) && s.going > 0.0, || format!("season {} has weather out of range", s.name));
        day += s.days;
    }
    k.need(day as u32 == crate::types::DAYS_PER_YEAR, || format!("the seasons cover {day} days, not {}", crate::types::DAYS_PER_YEAR));
    let cu = &c.culture;
    k.need(cu.weekdays.len() == 7, || "a week must have seven named days".into());
    k.need(cu.rest_days.len() <= 2 && cu.rest_days.iter().all(|d| *d < 7) && cu.rest_days.iter().collect::<BTreeSet<_>>().len() == cu.rest_days.len(), || "rest days out of range".into());
    k.need(!cu.coin.is_empty() && !cu.people_name.is_empty(), || "the coin or the people have no name".into());
    k.need((1..=6).contains(&cu.meals) && cu.rise >= 0.0 && cu.work_from >= cu.rise && cu.work_to > cu.work_from && cu.sup <= 24.0, || "customary hours out of order".into());
    let t = &cu.tongue;
    k.need(!t.onsets.is_empty() && !t.vowels.is_empty() && !t.codas.is_empty() && !t.given_a.is_empty() && !t.given_b.is_empty() && !t.family.is_empty() && !t.place.is_empty() && !t.role.is_empty(), || "the tongue lacks a sound table".into());
    k.need(c.outside.every_days >= 1 && c.outside.stay_days >= 1 && c.outside.capacity > 0.0 && c.outside.buy > 0.0 && c.outside.buy < c.outside.sell && !c.outside.name.is_empty(), || "the outside traders are ill-defined".into());
    k.need(c.common == SkillId(0) && c.skills[0].learn_days == 0.0, || "common labour must be skill 0 and need no learning".into());
    k.need(c.base_wage > 0.0, || "no base wage".into());
    k.need(c.want_fall.iter().all(|f| *f > 0.0), || "a want that never falls".into());

    // ---- goods.
    for g in &c.goods {
        let n = &g.name;
        k.need(g.tier <= 5 && (g.class != GoodClass::Raw || g.tier == 0), || format!("good {n} has tier {}", g.tier));
        k.need(matches!(g.class, GoodClass::Durable | GoodClass::Tool) == (g.life_days > 0.0), || format!("good {n}: life_days {} does not suit its class", g.life_days));
        k.need(g.class != GoodClass::Service || (!g.tradeable && g.bulk == 0.0 && g.perish == 0.0), || format!("service {n} is stocked or traded"));
        k.need((0.0..1.0).contains(&g.perish) && g.bulk >= 0.0 && (0.0..=1.0).contains(&g.vice), || format!("good {n} has bulk, perish or vice out of range"));
        k.need(g.taste.iter().all(|t| (-1.0..=1.0).contains(t)), || format!("good {n} sits outside flavour space"));
        k.need(g.labour_hours.is_finite() && g.labour_hours > 0.0 && g.base_price > 0.0, || format!("good {n} has no labour cost or base price"));
        k.need(g.tradeable == (g.outside_price > 0.0), || format!("good {n}: tradeable {} but outside price {}", g.tradeable, g.outside_price));
        for e in &g.effects {
            k.effect(e, &format!("good {n}"));
        }
    }

    // ---- recipes.
    let mut made = vec![false; c.goods.len()];
    let mut used = vec![false; c.goods.len()];
    for r in &c.recipes {
        let n = &r.name;
        let ids_ok = r.inputs.iter().chain(&r.tools).chain(&r.outputs).all(|x| k.good(x.0) && x.1 > 0.0 && x.1.is_finite());
        k.need(ids_ok, || format!("recipe {n} names a good that does not exist, or a quantity that is not positive"));
        k.need(!r.outputs.is_empty(), || format!("recipe {n} makes nothing"));
        let Some(b) = c.buildings.get(r.building.ix()) else {
            k.fail(format!("recipe {n} is done in a building type that does not exist"));
            continue;
        };
        if !ids_ok || r.outputs.is_empty() {
            continue;
        }
        let service = c.goods[r.outputs[0].0.ix()].class == GoodClass::Service;
        let host_ok = match (r.site, service) {
            (Some((res, draw)), false) => b.class == BuildingClass::Ground && res.ix() < c.resources.len() && draw > 0.0,
            (None, true) => matches!(b.class, BuildingClass::Venue | BuildingClass::Lodging | BuildingClass::Hall) && r.outputs.len() == 1,
            (None, false) => b.class == BuildingClass::Works,
            (Some(_), true) => false,
        };
        k.need(host_ok, || format!("recipe {n} cannot be hosted by {} (a {:?})", b.name, b.class));
        k.need(!r.labour.is_empty() && r.labour.iter().all(|l| l.0.ix() < c.skills.len() && l.1 > 0.0 && l.1.is_finite()), || format!("recipe {n} has no labour, or labour of a craft that does not exist"));
        k.need(r.overhead_hours >= 0.0 && r.overhead_hours.is_finite(), || format!("recipe {n} has negative overhead"));
        k.need(r.inputs.iter().all(|x| c.goods[x.0.ix()].class != GoodClass::Service), || format!("recipe {n} uses up a service"));
        k.need(r.tools.iter().all(|x| c.goods[x.0.ix()].life_days > 0.0), || format!("recipe {n} has a tool that cannot wear"));
        k.need(r.outputs.iter().all(|o| !r.inputs.iter().any(|i| i.0 == o.0)), || format!("recipe {n} uses up what it makes"));
        k.need(r.outputs.iter().skip(1).all(|o| c.goods[o.0.ix()].class != GoodClass::Service), || format!("recipe {n} has a service as a by-product"));
        let mean: f32 = r.season.iter().zip(&c.seasons).map(|(m, s)| m * s.days as f32).sum::<f32>() / crate::types::DAYS_PER_YEAR as f32;
        k.need(r.season.len() == c.seasons.len() && r.season.iter().all(|m| *m >= 0.0 && m.is_finite()), || format!("recipe {n} has a season vector of the wrong length"));
        k.need(r.season.len() != c.seasons.len() || (0.97..=1.03).contains(&mean), || format!("recipe {n}: its seasons average {mean:.3} over the year, not 1"));
        k.need(r.tech.map(|t| t.ix() < c.techs.len()).unwrap_or(true), || format!("recipe {n} waits on a tech that does not exist"));
        for e in &r.nuisance {
            k.effect(e, &format!("recipe {n}"));
        }
        for (g, _) in &r.outputs {
            made[g.ix()] = true;
        }
        for (g, _) in r.inputs.iter().chain(&r.tools) {
            used[g.ix()] = true;
        }
    }

    // ---- practices.
    let mut answers = [0u32; N_WANT];
    let (mut home_rest, mut lodging_rest, mut rough_rest) = (false, false, false);
    for p in &c.practices {
        let n = &p.name;
        let ids_ok = p.inputs.iter().all(|x| k.good(x.0) && x.1 > 0.0) && p.kit.iter().all(|x| k.good(*x));
        k.need(ids_ok, || format!("practice {n} names a good that does not exist"));
        if !ids_ok {
            continue;
        }
        k.need((1..=96).contains(&p.slots), || format!("practice {n} takes {} slots", p.slots));
        k.need(!p.yields.is_empty() && p.yields.iter().all(|y| y.1.is_finite()), || format!("practice {n} answers no want"));
        k.need(p.kit.iter().all(|x| c.goods[x.ix()].class == GoodClass::Durable), || format!("practice {n} has a kit that is not a durable"));
        k.need(p.inputs.iter().all(|x| !matches!(c.goods[x.0.ix()].class, GoodClass::Durable | GoodClass::Tool)), || format!("practice {n} uses up a durable"));
        k.need((0.0..=24.0).contains(&p.from_hour) && (0.0..=24.0).contains(&p.to_hour) && p.min_age < p.max_age, || format!("practice {n} has hours or ages out of order"));
        k.need(p.seasons.iter().all(|s| s.ix() < c.seasons.len()), || format!("practice {n} names a season that does not exist"));
        k.need(p.teaches.map(|t| t.0.ix() < c.skills.len() && t.1 > 0.0).unwrap_or(true), || format!("practice {n} teaches a craft that does not exist"));
        k.need(p.tech.map(|t| t.ix() < c.techs.len()).unwrap_or(true), || format!("practice {n} waits on a tech that does not exist"));
        k.need(p.taste.iter().all(|t| (-1.0..=1.0).contains(t)) && (0.0..=1.0).contains(&p.vice), || format!("practice {n} has taste or vice out of range"));
        k.need(!p.rest_day_only || !c.culture.rest_days.is_empty(), || format!("practice {n} is kept only on rest days, and there are none"));
        let services: Vec<GoodId> = p.inputs.iter().map(|x| x.0).filter(|x| c.goods[x.ix()].class == GoodClass::Service).collect();
        match p.venue {
            Venue::At(b) => {
                let ok = c.buildings.get(b.ix()).map(|t| matches!(t.class, BuildingClass::Venue | BuildingClass::Lodging | BuildingClass::Hall)).unwrap_or(false);
                k.need(ok, || format!("practice {n} is done at premises that do not exist or take no customers"));
                for s in &services {
                    k.need(c.recipes.iter().any(|r| r.building == b && r.outputs[0].0 == *s), || format!("practice {n} buys {} where nobody can sell it", c.goods[s.ix()].name));
                }
            }
            _ => k.need(services.is_empty(), || format!("practice {n} needs a service but is not done at any premises")),
        }
        for e in &p.effects {
            k.effect(e, &format!("practice {n}"));
        }
        for x in p.inputs.iter().map(|x| x.0).chain(p.kit.iter().copied()) {
            used[x.ix()] = true;
        }
        if known(p.tech) {
            if let Some(w) = planner::chief_want(p) {
                answers[w as usize] += 1;
                if w == Want::Rest {
                    match p.venue {
                        Venue::Home => home_rest = true,
                        Venue::At(b) if c.buildings.get(b.ix()).map(|t| t.class == BuildingClass::Lodging).unwrap_or(false) && !services.is_empty() => lodging_rest = true,
                        Venue::Outdoors => rough_rest = true,
                        _ => {}
                    }
                }
            }
        }
    }
    for w in ALL_WANTS {
        k.need(answers[w as usize] >= 3, || format!("only {} practices known at the founding answer {}", answers[w as usize], w.name()));
    }
    k.need(home_rest && lodging_rest && rough_rest, || "sleep must be possible at home, at a lodging by the night, and out of doors".into());

    // ---- buildings.
    for b in &c.buildings {
        let n = &b.name;
        k.need(b.min_size.0 >= 1 && b.min_size.1 >= 1 && b.min_size.0 <= b.max_size.0 && b.min_size.1 <= b.max_size.1, || format!("building type {n} has sizes out of order"));
        k.need(b.max_storeys >= 1 && b.units_per_10 >= 0.0 && b.build_hours > 0.0 && b.upkeep > 0.0 && b.upkeep < 1.0, || format!("building type {n} has storeys, units, hours or upkeep out of range"));
        k.need(b.builder.ix() < c.skills.len(), || format!("building type {n} is built by a craft that does not exist"));
        k.need(b.materials.iter().all(|m| k.good(m.0) && m.1 > 0.0 && c.goods[m.0.ix()].class != GoodClass::Service), || format!("building type {n} is built of something that does not exist"));
        k.need((b.class == BuildingClass::Infra) == !b.serves.is_empty(), || format!("building type {n}: only standing works serve those around them, and all of them must"));
        k.need(b.tech.map(|t| t.ix() < c.techs.len()).unwrap_or(true), || format!("building type {n} waits on a tech that does not exist"));
        k.need(!matches!(b.class, BuildingClass::Dwelling | BuildingClass::Lodging) || b.quality > 0.0, || format!("{n} is lived in but has no quality"));
        for e in &b.serves {
            k.effect(e, &format!("building type {n}"));
        }
        for m in &b.materials {
            if k.good(m.0) {
                used[m.0.ix()] = true;
            }
        }
    }
    let at_founding = |f: &dyn Fn(&BuildingType) -> bool| c.buildings.iter().any(|b| known(b.tech) && f(b));
    k.need(at_founding(&|b| b.class == BuildingClass::Dwelling && b.units_per_10 <= 1.5), || "no single-household dwelling at the founding".into());
    k.need(at_founding(&|b| b.class == BuildingClass::Dwelling && b.units_per_10 > 1.5), || "no dwelling for many households at the founding".into());
    k.need(at_founding(&|b| b.class == BuildingClass::Lodging), || "no lodging at the founding".into());
    k.need(c.buildings.iter().any(|b| b.class == BuildingClass::Infra), || "no standing works".into());
    let lm = &c.landmarks;
    for (what, id, class) in [
        ("house", lm.house, BuildingClass::Dwelling),
        ("hall", lm.hall, BuildingClass::Hall),
        ("watch-house", lm.watch_house, BuildingClass::Hall),
        ("market", lm.market, BuildingClass::Venue),
        ("square", lm.square, BuildingClass::Infra),
        ("green", lm.green, BuildingClass::Infra),
        ("school", lm.school, BuildingClass::Hall),
        ("store", lm.store, BuildingClass::Store),
    ] {
        match c.buildings.get(id.ix()) {
            Some(b) => k.need(b.class == class && known(b.tech), || format!("the landmark {what} points at {}, a {:?} that may not be known at the founding", b.name, b.class)),
            None => k.fail(format!("the landmark {what} points at nothing")),
        }
    }

    // ---- hazards, and something to blunt each.
    k.need((2..=5).contains(&c.hazards.len()), || format!("{} hazards", c.hazards.len()));
    for h in &c.hazards {
        let n = &h.name;
        k.need(h.chance.len() == c.seasons.len() && h.chance.iter().all(|x| (0.0..=1.0).contains(x)) && h.chance.iter().any(|x| *x > 0.0), || format!("hazard {n} has chances of the wrong length or range"));
        k.need(h.severity > 0.0 && h.severity <= 1.0 && h.days >= 1, || format!("hazard {n} has severity or length out of range"));
        k.need(h.strikes.iter().all(|r| r.ix() < c.resources.len()), || format!("hazard {n} strikes a resource that does not exist"));
        k.need(h.kind != HazardKind::Blight || !h.strikes.is_empty(), || format!("blight {n} strikes nothing"));
        k.need(h.kind != HazardKind::Derangement || !h.deranges.is_empty(), || format!("derangement {n} does nothing"));
        k.need((-1.0..=1.0).contains(&h.below), || format!("hazard {n}: height out of range"));
        for e in &h.deranges {
            k.effect(e, &format!("hazard {n}"));
        }
        let shields = |e: &Effect| matches!(e, Effect::Shield { hazard, .. } if *hazard == h.id);
        let blunted = c.buildings.iter().any(|b| b.serves.iter().any(shields))
            || c.goods.iter().any(|g| g.effects.iter().any(shields))
            || c.techs.iter().any(|t| t.grants.iter().any(|g| matches!(g, TechGrant::Shield { hazard, .. } if *hazard == h.id) || matches!(g, TechGrant::Standing { effect } if shields(effect))));
        k.need(blunted, || format!("nothing blunts the hazard {n}"));
    }

    // ---- fields and techs.
    k.need((3..=6).contains(&c.fields.len()), || format!("{} fields", c.fields.len()));
    for f in &c.fields {
        k.need(f.scholars.ix() < c.skills.len() && f.scholars != c.common, || format!("field {} has no scholars' craft", f.name));
        k.need(c.techs.iter().any(|t| t.field == f.id), || format!("field {} holds no tech", f.name));
    }
    k.need((80..=150).contains(&c.techs.len()), || format!("{} techs", c.techs.len()));
    k.need(c.known.len() == c.techs.len(), || "`known` is not the length of `techs`".into());
    k.need(c.yield_of.len() == c.recipes.len(), || "`yield_of` is not the length of `recipes`".into());
    k.need(c.thrift_of.iter().all(|t| t.0.ix() < c.recipes.len() && k.good(t.1) && t.2 > 0.0), || "`thrift_of` names something that does not exist".into());
    // A capability stands at its founding level (none or one) plus whatever known techs have added.
    for cap in ALL_CAPABILITIES {
        let added: u32 = c.techs.iter().filter(|t| c.known.get(t.id.ix()).copied().unwrap_or(false)).flat_map(|t| &t.grants).map(|g| match g {
            TechGrant::Capability { capability, levels } if *capability == cap => *levels as u32,
            _ => 0,
        }).sum();
        let level = c.capability[cap as usize] as u32;
        k.need(level >= added && level <= added + 1, || format!("{} stands at level {level} with {added} levels learned", cap.name()));
    }
    let mut raised = [false; N_CAPABILITY];
    if c.known.len() == c.techs.len() {
        let n_known = c.known.iter().filter(|x| **x).count();
        k.need(n_known * 10 >= c.techs.len(), || format!("only {n_known} of {} techs are known", c.techs.len()));
        for t in &c.techs {
            let n = &t.name;
            k.need(t.field.ix() < c.fields.len(), || format!("tech {n} belongs to a field that does not exist"));
            k.need(t.requires.iter().all(|r| r.ix() < c.techs.len() && *r != t.id), || format!("tech {n} requires a tech that does not exist"));
            k.need(t.cost > 0.0 && t.guess > 0.0 && t.guess <= t.cost * 3.05 + 3.0 && t.guess >= t.cost / 3.05 - 3.0, || format!("tech {n}: guess {} against a true cost of {}", t.guess, t.cost));
            k.need((0.0..=1.0).contains(&t.clarity) && t.progress >= 0.0 && t.progress <= t.cost, || format!("tech {n} has clarity or progress out of range"));
            k.need(!t.grants.is_empty(), || format!("tech {n} grants nothing"));
            k.need(t.materials.iter().all(|m| k.good(m.0) && m.1 > 0.0), || format!("tech {n} uses up a good that does not exist"));
            if c.known[t.id.ix()] {
                k.need(t.progress == t.cost, || format!("tech {n} is known but not finished"));
                k.need(t.requires.iter().all(|r| c.known.get(r.ix()).copied().unwrap_or(false)), || format!("tech {n} is known though something it rests on is not"));
            }
            for m in &t.materials {
                if k.good(m.0) {
                    used[m.0.ix()] = true;
                }
            }
            for g in &t.grants {
                let ok = match g {
                    TechGrant::Recipe { recipe } => c.recipes.get(recipe.ix()).map(|r| r.tech == Some(t.id)).unwrap_or(false),
                    TechGrant::Practice { practice } => c.practices.get(practice.ix()).map(|p| p.tech == Some(t.id)).unwrap_or(false),
                    TechGrant::Building { building } => c.buildings.get(building.ix()).map(|b| b.tech == Some(t.id)).unwrap_or(false),
                    TechGrant::Yield { recipe, factor } => recipe.ix() < c.recipes.len() && *factor > 0.0,
                    TechGrant::Thrift { recipe, good, factor } => c.recipes.get(recipe.ix()).map(|r| r.inputs.iter().any(|i| i.0 == *good)).unwrap_or(false) && *factor > 0.0,
                    TechGrant::Capability { capability, levels } => {
                        raised[*capability as usize] = true;
                        *levels >= 1
                    }
                    TechGrant::Shield { hazard, factor } => hazard.ix() < c.hazards.len() && (0.0..=1.0).contains(factor),
                    TechGrant::Standing { effect } => {
                        k.effect(effect, &format!("tech {n}"));
                        true
                    }
                };
                k.need(ok, || format!("tech {n} grants something that does not exist or does not point back at it: {g:?}"));
            }
        }
        for cap in ALL_CAPABILITIES {
            k.need(raised[cap as usize], || format!("no tech raises {}", cap.name()));
        }
        // Whatever waits on a tech must be granted by it.
        for r in &c.recipes {
            if let Some(t) = r.tech.and_then(|t| c.techs.get(t.ix())) {
                k.need(t.grants.iter().any(|g| matches!(g, TechGrant::Recipe { recipe } if *recipe == r.id)), || format!("recipe {} waits on tech {} which does not grant it", r.name, t.name));
            }
        }
        for p in &c.practices {
            if let Some(t) = p.tech.and_then(|t| c.techs.get(t.ix())) {
                k.need(t.grants.iter().any(|g| matches!(g, TechGrant::Practice { practice } if *practice == p.id)), || format!("practice {} waits on tech {} which does not grant it", p.name, t.name));
            }
        }
        for b in &c.buildings {
            if let Some(t) = b.tech.and_then(|t| c.techs.get(t.ix())) {
                k.need(t.grants.iter().any(|g| matches!(g, TechGrant::Building { building } if *building == b.id)), || format!("building type {} waits on tech {} which does not grant it", b.name, t.name));
            }
        }
        // The graph has no cycles, so every tech can be reached from what is known.
        let n = c.techs.len();
        let mut state = vec![0u8; n];
        let mut cyclic = false;
        for start in 0..n {
            if state[start] != 0 {
                continue;
            }
            let mut stack = vec![(start, 0usize)];
            state[start] = 1;
            while let Some((t, i)) = stack.pop() {
                let req = &c.techs[t].requires;
                if i < req.len() {
                    stack.push((t, i + 1));
                    let r = req[i].ix();
                    if r >= n {
                        continue;
                    }
                    match state[r] {
                        0 => {
                            state[r] = 1;
                            stack.push((r, 0));
                        }
                        1 => cyclic = true,
                        _ => {}
                    }
                } else {
                    state[t] = 2;
                }
            }
        }
        k.need(!cyclic, || "the tech graph has a cycle".into());
    }

    // ---- nothing unmakeable, nothing useless.
    if let Some(l) = c.lending {
        if k.good(l) {
            used[l.ix()] = true;
            let ok = c.goods[l.ix()].class == GoodClass::Service && c.recipes.iter().any(|r| r.outputs[0].0 == l && matches!(c.buildings[r.building.ix()].class, BuildingClass::Venue | BuildingClass::Hall));
            k.need(ok, || "the loan's handling is not a service sold from a venue or hall".into());
        } else {
            k.fail("`lending` points at no good".into());
        }
    } else {
        k.fail("no service is the loan's handling: nobody could ever keep a bank".into());
    }
    for g in &c.goods {
        let i = g.id.ix();
        if g.class == GoodClass::Raw {
            k.need(made[i] || (g.tradeable && g.outside_price > 0.0), || format!("raw good {} is neither won from the land nor brought by the traders", g.name));
        } else {
            k.need(made[i], || format!("no recipe, known or to be discovered, makes {}", g.name));
        }
        k.need(used[i], || format!("{} has no use: no recipe, practice, building or study takes it", g.name));
    }

    // ---- the founding plan.
    k.need(!c.founding.is_empty(), || "no founding plan".into());
    let mut seen = BTreeSet::new();
    for (r, stations) in &c.founding {
        match c.recipes.get(r.ix()) {
            Some(rec) => {
                k.need(planner::usable(c, rec), || format!("the founding plan uses {}, which is not known at the founding", rec.name));
                k.need(*stations > 0.0 && stations.is_finite(), || format!("the founding plan gives {} no stations", rec.name));
                k.need(seen.insert(r.ix()), || format!("the founding plan lists {} twice", rec.name));
            }
            None => k.fail("the founding plan names a recipe that does not exist".into()),
        }
    }
    k.out
}
