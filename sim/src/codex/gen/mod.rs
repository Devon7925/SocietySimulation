//! The generator: a seed in, a world's codex out.
//!
//! A world is made in this order: its tongue and calendar; its crafts; what
//! its land holds; the goods made from that and the ways of making them; what
//! people do with goods and time (practices); the buildings all of it needs;
//! what goes wrong there and what blunts it; its stranger properties; what
//! can be discovered. Then the planner proves a town can live on it and sets
//! prices and the founding plan, and the glosses are written from the
//! structure as it finally stands.
use super::*;
use crate::rng::Rng;

mod buildings;
mod describe;
mod effects;
mod gloss;
mod goods;
mod hazards;
mod kinds;
mod names;
pub mod planner;
mod practices;
mod techs;
mod validate;
#[cfg(test)]
mod tests;

pub use describe::{describe, effect_carriers, effect_kinds, summary};
pub use effects::kind_name as effect_kind;
pub use validate::validate;

use kinds::*;
use names::*;

/// How large and how strange a world to make.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct GenOptions {
    /// Roughly how many goods (services included). 60 is a small world, 120 a rich one.
    pub goods: u16,
    /// 0..=1: how much of what is generated reaches past the mundane (see `Effect`).
    pub strangeness: f32,
}
impl Default for GenOptions {
    fn default() -> Self { GenOptions { goods: 100, strangeness: 0.5 } }
}

/// A world's codex from its seed. Always liveable (see `planner`): a draw that fails the proof is thrown
/// away and the next one, from a seed derived from this one, is tried.
pub fn generate(seed: u64, opt: GenOptions) -> Codex {
    let opt = GenOptions { goods: opt.goods.clamp(40, 220), strangeness: if opt.strangeness.is_finite() { opt.strangeness.clamp(0.0, 1.0) } else { 0.5 } };
    let mut last = None;
    for attempt in 0..12u64 {
        let g = attempt_world(seed, attempt, opt);
        let kinds = g.gk.clone();
        let mut c = g.c;
        let sound = planner::liveability(&c).problems.is_empty() && validate(&c).is_empty();
        // The world as its first people find it: bands of foragers (`codex::bands`), who must be able to eat from
        // the land with their hands alone, at the rates foragers are found to win food, through every stretch of
        // the year within a forager's ordinary hours (`bands::bands_fed`).
        super::bands::wild(&mut c);
        forage_rates(&mut c, &kinds);
        if sound && forager_fed(&c) && super::bands::bands_fed(&c) { return c; }
        last = Some(c);
    }
    last.unwrap_or_default()
}

/// The generator's kinds of wild food, as the foraging record knows them (`bands::Forage`): the food in what the
/// foragers eat made to add up (`bands::digest`), then the work of winning it set from what foragers win.
fn forage_rates(c: &mut Codex, kinds: &[K]) {
    use super::bands::Forage as F;
    let of: Vec<Option<F>> = kinds.iter().map(|k| match k { K::Root => Some(F::Root), K::Grain => Some(F::Seed), K::Fruit => Some(F::Fruit), K::Sap => Some(F::Sap), K::Fungus => Some(F::Fungus), K::Beast => Some(F::Game), K::Fish => Some(F::Fish), _ => None }).collect();
    super::bands::digest(c, |g| of.get(g.ix()).copied().flatten());
    super::bands::forage_rates(c, |g| of.get(g.ix()).copied().flatten());
}

/// Whether the foragers' ways feed: some known practice yielding sustenance, whose goods some known recipe makes.
pub fn forager_fed(c: &Codex) -> bool {
    c.practices.iter().filter(|p| c.practice_known(p.id) && p.yields.iter().any(|(w, y)| *w == Want::Sustenance && *y > 0.0)).any(|p| {
        p.inputs.iter().all(|(g, _)| c.recipes.iter().any(|r| c.recipe_known(r.id) && r.outputs.iter().any(|(o, _)| o == g)))
    })
}

fn attempt_world(seed: u64, attempt: u64, opt: GenOptions) -> Gen {
    let mut g = Gen::new(seed, attempt, opt);
    g.culture();
    g.crafts();
    techs::fields(&mut g);
    goods::land(&mut g);
    goods::network(&mut g);
    goods::forager_food(&mut g);
    buildings::build(&mut g);
    practices::build(&mut g);
    hazards::build(&mut g);
    goods::finish(&mut g);
    effects::build(&mut g);
    techs::build(&mut g);
    planner::settle(&mut g);
    planner::set_renewal(&mut g);
    gloss::write(&mut g);
    g
}

/// The land's kinds of holding.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ResKind {
    Soil,
    Stand,
    Seam,
    Water,
    Run,
    Air,
}

/// A world in the making: the codex so far, and beside it what the generator knows about each thing
/// that the codex has no place for (what form a good is, whether it is known at the founding...).
pub(crate) struct Gen {
    pub rng: Rng,
    pub opt: GenOptions,
    pub strange: f32,
    /// 0 a world of few stuffs and long chains, 1 one of many stuffs and short chains.
    pub broad: f32,
    pub c: Codex,
    pub nm: Namer,

    // per good
    pub gk: Vec<K>,
    pub gnoun: Vec<&'static str>,
    pub gadj: Vec<&'static str>,
    /// The root its name is built on (its own name, or that of what it is chiefly made from).
    pub groot: Vec<String>,
    /// Can be had at the founding (made by a founding recipe, or brought by the traders).
    pub gfound: Vec<bool>,
    /// Made from this world's own land all the way down.
    pub glocal: Vec<bool>,
    pub ggrade: Vec<u8>,
    pub gres: Vec<Option<ResourceId>>,
    /// The recipe it was first given, and for a better grade, what it is a grade of.
    pub gmade: Vec<Option<RecipeId>>,
    pub gfine_of: Vec<Option<GoodId>>,
    /// Its price outside as a multiple of its cost here.
    pub gfactor: Vec<f32>,
    /// How many recipes, practices and buildings use it so far.
    pub guses: Vec<u16>,

    // per recipe
    pub rfound: Vec<bool>,
    pub rverb: Vec<&'static str>,
    pub rcraft: Vec<Craft>,
    pub rroute: Vec<Option<&'static Route>>,
    /// A further way of making something that already has one.
    pub ralt: Vec<bool>,

    // per resource, building, practice
    pub res_kind: Vec<ResKind>,
    pub res_noun: Vec<&'static str>,
    pub grounds: Vec<BuildingTypeId>,
    pub bfound: Vec<bool>,
    pub broot: Vec<String>,
    pub bnoun: Vec<String>,
    pub pfound: Vec<bool>,
    /// Raised against a hazard.
    pub bshield: Vec<bool>,
    /// Hours of labour a typical building of the type is meant to cost (0: as it falls).
    pub btarget: Vec<f32>,
    /// Shields and town-wide effects that wait to be made into techs.
    pub shield_techs: Vec<(HazardId, f32)>,
    pub town_effects: Vec<Effect>,
    /// How many times each kind of strange effect has been handed out.
    pub kind_uses: [u16; 16],

    /// This world's premises for each kind of shop (several kinds may share one).
    pub shop_alias: Vec<Shop>,
    pub shops: Vec<(Shop, BuildingTypeId)>,
    pub craft_skill: [Option<SkillId>; N_CRAFT],
    /// The family each family of work is folded into in this world (itself, if it stands alone).
    pub craft_into: Vec<Craft>,
    /// The factor the planner has put on all hours so far.
    pub scale: f32,
    pub theme_field: [FieldId; N_THEME],
    /// How generous this world's practices are for each want.
    pub want_gain: [f32; N_WANT],
    /// The share of a town's labour the subsistence standard is to take here.
    pub hardship: f32,
    /// Hours of export labour a unit of each good from outside costs before prices are settled (0 = made here).
    pub import_hours: Vec<f32>,
}

impl Gen {
    fn new(seed: u64, attempt: u64, opt: GenOptions) -> Gen {
        let mut rng = Rng::new(seed.wrapping_mul(0x2545_F491_4F6C_DD1D).wrapping_add(attempt.wrapping_mul(0x9E37_79B9)) ^ 0xC0DE_C0DE);
        let nm = Namer::new(&mut rng);
        let broad = rng.f32();
        // Worlds are not all equally rich: a tenth or so either side of what was asked.
        let opt = GenOptions { goods: (opt.goods as f32 * rng.range(0.88, 1.12)).round() as u16, ..opt };
        let hardship = rng.range(0.465, 0.535);
        let mut want_gain = [1.0; N_WANT];
        for w in want_gain.iter_mut() {
            *w = rng.range(0.75, 1.35);
        }
        Gen {
            rng,
            opt,
            strange: opt.strangeness,
            broad,
            c: Codex { seed, common: SkillId(0), base_wage: 1.0, ..Codex::default() },
            nm,
            gk: Vec::new(),
            gnoun: Vec::new(),
            gadj: Vec::new(),
            groot: Vec::new(),
            gfound: Vec::new(),
            glocal: Vec::new(),
            ggrade: Vec::new(),
            gres: Vec::new(),
            gmade: Vec::new(),
            gfine_of: Vec::new(),
            gfactor: Vec::new(),
            guses: Vec::new(),
            rfound: Vec::new(),
            rverb: Vec::new(),
            rcraft: Vec::new(),
            rroute: Vec::new(),
            ralt: Vec::new(),
            res_kind: Vec::new(),
            res_noun: Vec::new(),
            grounds: Vec::new(),
            bfound: Vec::new(),
            broot: Vec::new(),
            bnoun: Vec::new(),
            pfound: Vec::new(),
            bshield: Vec::new(),
            btarget: Vec::new(),
            shield_techs: Vec::new(),
            town_effects: Vec::new(),
            kind_uses: [0; 16],
            shop_alias: Vec::new(),
            shops: Vec::new(),
            craft_skill: [None; N_CRAFT],
            craft_into: ALL_CRAFTS.to_vec(),
            scale: 1.0,
            theme_field: [FieldId(0); N_THEME],
            want_gain,
            hardship,
            import_hours: Vec::new(),
        }
    }

    /// One of several, by weight. Weights need not sum to one; all zero gives the first.
    pub fn weighted(&mut self, weights: &[f32]) -> usize {
        let total: f32 = weights.iter().map(|w| w.max(0.0)).sum();
        if total <= 0.0 {
            return 0;
        }
        let mut x = self.rng.f32() * total;
        for (i, w) in weights.iter().enumerate() {
            x -= w.max(0.0);
            if x < 0.0 {
                return i;
            }
        }
        weights.len() - 1
    }

    /// The tongue, the calendar, the customary day, and who comes to trade.
    fn culture(&mut self) {
        let rng = &mut self.rng;
        // Seasons: two to five, sharing out the year, none shorter than a seventh of it; uneven by steps of a
        // twenty-eighth (four weeks less a third).
        let year = crate::types::DAYS_PER_YEAR as u16;
        let (step, least) = (year / 28, year / 7);
        let n = [2usize, 3, 3, 4, 4, 4, 5, 5][rng.index(8)];
        let mut len = vec![year / n as u16; n];
        for i in 0..(year - (year / n as u16) * n as u16) as usize {
            len[i] += 1;
        }
        for _ in 0..n * 3 {
            let (a, b) = (rng.index(n), rng.index(n));
            if a != b && len[a] >= least + step {
                len[a] -= step;
                len[b] += step;
            }
        }
        let phase = rng.range(0.0, std::f32::consts::TAU);
        let (amp, off) = (rng.range(0.3, 1.0), rng.range(-0.3, 0.3));
        let mut start = 0;
        for i in 0..n {
            let harsh = (amp * (phase + std::f32::consts::TAU * i as f32 / n as f32).cos() + off).clamp(-1.0, 1.0);
            let going = (1.08 - 0.45 * rng.f32() * harsh.abs() - 0.1 * rng.f32()).clamp(0.55, 1.1);
            let root = self.nm.fresh(rng);
            let name = self.nm.derive(rng, &root, END_SEASON);
            self.c.seasons.push(SeasonDef { id: SeasonId(i as u16), name, start, days: len[i], harshness: harsh, going });
            start += len[i];
        }
        // The week.
        let mut weekdays = Vec::new();
        for _ in 0..7 {
            let root = self.nm.fresh(rng);
            weekdays.push(self.nm.derive(rng, &root, END_DAY));
        }
        let n_rest = [0usize, 1, 1, 1, 1, 1, 2, 2, 2][rng.index(9)];
        let mut rest_days: Vec<u8> = Vec::new();
        while rest_days.len() < n_rest {
            let d = rng.index(7) as u8;
            if !rest_days.contains(&d) {
                rest_days.push(d);
            }
        }
        rest_days.sort();
        let rise = (rng.range(4.5, 7.5) * 2.0).round() / 2.0;
        let work_from = rise + [1.0, 1.5, 2.0][rng.index(3)];
        let work_to = work_from + [8.0, 8.0, 8.5, 9.0, 9.5][rng.index(5)];
        let sup = work_to + [0.5, 1.0, 1.5, 2.0][rng.index(4)];
        let coin = self.nm.fresh(rng);
        let people_root = self.nm.fresh(rng);
        let end = self.nm.tongue.family[0].clone();
        let people_name = cap(&format!("{people_root}{end}"));
        self.c.culture = Culture { weekdays, rest_days, coin, people_name, tongue: Tongue::default(), rise, work_from, work_to, sup, meals: [2u8, 3, 3, 3, 4][rng.index(5)], meal: 0.0 };
        // The outside.
        let carriers: &[&str] = if self.strange > 0.6 && rng.chance(0.5) {
            &["sky-rafts", "tide-walkers", "wind-sledges", "lantern-barges"]
        } else {
            &["barges", "caravans", "pack-trains", "long boats", "wagon-folk", "pedlars' trains"]
        };
        let who = self.nm.fresh(rng);
        self.c.outside = Outside {
            name: format!("the {} {}", who, carriers[rng.index(carriers.len())]),
            every_days: rng.int(4, 14) as u16,
            stay_days: rng.int(1, 3) as u16,
            capacity: rng.range(20.0, 120.0).round(),
            buy: (rng.range(0.7, 0.9) * 100.0).round() / 100.0,
            sell: (rng.range(1.1, 1.4) * 100.0).round() / 100.0,
        };
        self.c.base_wage = [1.0, 2.0, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0][rng.index(8)];
        // What a day takes out of each want here.
        let fall = [100.0, 100.0, 34.0, 32.0, 6.0, 28.0, 12.0, 10.0, 20.0];
        for (i, f) in fall.iter().enumerate() {
            self.c.want_fall[i] = if i < 2 { *f } else { (f * rng.range(0.8, 1.25) * 10.0).round() / 10.0 };
        }
        // Capabilities each start at nothing or at a first level.
        for i in 0..N_CAPABILITY {
            self.c.capability[i] = rng.chance(0.4) as u8;
        }
    }

    /// The crafts: common labour first, then the families of work, some of them folded together in this world.
    fn crafts(&mut self) {
        let (role, name) = (self.nm.fresh(&mut self.rng), self.nm.fresh(&mut self.rng));
        self.c.skills.push(SkillDef { id: SkillId(0), name, role, learn_days: 0.0, bookish: 0.0 });
        let merges = [
            (Craft::Fire, Craft::Stone), (Craft::Build, Craft::Hew), (Craft::Hide, Craft::Loom), (Craft::Tend, Craft::Still), (Craft::Teach, Craft::Scribe),
            (Craft::Play, Craft::Host), (Craft::Host, Craft::Hearth), (Craft::Ward, Craft::Tend), (Craft::Land, Craft::Common), (Craft::Guard, Craft::Common),
        ];
        let mut into: Vec<Craft> = ALL_CRAFTS.to_vec();
        for (a, b) in merges {
            let p = if b == Craft::Common { 0.2 } else { 0.3 };
            // A family folds into another only if both still stand alone.
            let alone = |x: Craft, into: &Vec<Craft>| into[x as usize] == x && !into.iter().enumerate().any(|(i, y)| *y == x && i != x as usize);
            if self.rng.chance(p) && alone(a, &into) && into[b as usize] == b {
                into[a as usize] = b;
            }
        }
        self.craft_into = into;
        // Premises are folded likewise.
        use Shop::*;
        let all = [Mill, Bake, Brew, Weave, Tan, Joiner, Kiln, Forge, Stillroom, Script, Bench, Eatery, Tavern, Inn, Stage, Den, Bathhouse, Healer, School, Temple, Bank, Groomer, GuardPost, WardHouse, Seer];
        self.shop_alias = all.to_vec();
        let folds = [
            (Bake, Mill, 0.45), (Brew, Stillroom, 0.25), (Stillroom, Brew, 0.2), (Tan, Weave, 0.25), (Forge, Kiln, 0.3), (Script, Bench, 0.3), (Joiner, Bench, 0.25),
            (Tavern, Eatery, 0.35), (Den, Tavern, 0.5), (Groomer, Bathhouse, 0.5), (Seer, Temple, 0.5), (WardHouse, Temple, 0.4), (Bank, Temple, 0.2), (Bank, School, 0.15),
            (Healer, Bathhouse, 0.15), (Healer, Temple, 0.15), (Stage, Tavern, 0.2),
        ];
        for (a, b, p) in folds {
            if self.rng.chance(p) && self.shop_alias[a as usize] == a && self.shop_alias[b as usize] == b && !self.shop_alias.iter().enumerate().any(|(i, x)| *x == a && i != a as usize) {
                self.shop_alias[a as usize] = b;
            }
        }
    }

    /// This world's craft for a family of work. A craft comes into being the first time something needs it,
    /// so a world has no craft that nobody plies.
    pub fn skill(&mut self, c: Craft) -> SkillId {
        let root = self.craft_into[c as usize];
        if root == Craft::Common {
            return self.c.common;
        }
        if let Some(id) = self.craft_skill[root as usize] {
            return id;
        }
        let days = [0.0, 20.0, 40.0, 60.0, 50.0, 60.0, 70.0, 100.0, 110.0, 120.0, 25.0, 90.0, 130.0, 120.0, 40.0, 150.0, 70.0];
        let bookish = [0.0, 0.05, 0.05, 0.1, 0.05, 0.1, 0.15, 0.2, 0.5, 0.85, 0.1, 0.2, 0.5, 0.8, 0.05, 0.6, 0.2];
        let id = SkillId(self.c.skills.len() as u16);
        let role_end = self.nm.tongue.role[0].clone();
        let word = self.nm.fresh(&mut self.rng);
        let name = self.nm.derive(&mut self.rng, &word, END_CRAFT);
        let role = self.nm.claim(&mut self.rng, &format!("{word}{role_end}"));
        let jig = self.rng.range(0.7, 1.4);
        self.c.skills.push(SkillDef { id, name, role, learn_days: (days[root as usize] * jig).round(), bookish: bookish[root as usize] });
        self.craft_skill[root as usize] = Some(id);
        id
    }
    /// The craft for a family of work, if anything in this world plies it yet.
    pub fn skill_if(&self, c: Craft) -> Option<SkillId> {
        let root = self.craft_into[c as usize];
        if root == Craft::Common { None } else { self.craft_skill[root as usize] }
    }

    /// Goods of any of these forms, as made so far.
    pub fn goods_of(&self, kinds: &[K]) -> Vec<GoodId> {
        (0..self.gk.len()).filter(|i| kinds.contains(&self.gk[*i])).map(|i| GoodId(i as u16)).collect()
    }
    pub fn first_of(&self, k: K, founding: bool) -> Option<GoodId> {
        (0..self.gk.len()).find(|i| self.gk[*i] == k && (!founding || self.gfound[*i])).map(|i| GoodId(i as u16))
    }
    pub fn has_kind(&self, k: K) -> bool {
        self.gk.contains(&k)
    }

    /// A new good of this form. The caller sets its tier and gives it a recipe.
    pub fn add_good(&mut self, k: K, name: String, root: String, noun: &'static str, founding: bool, local: bool, like: Option<GoodId>) -> GoodId {
        let s = spec(k);
        let id = GoodId(self.c.goods.len() as u16);
        let mut taste = [0.0; TASTE_DIMS];
        for (d, t) in taste.iter_mut().enumerate() {
            let own = self.rng.range(-1.0, 1.0);
            *t = match like {
                Some(l) => 0.55 * self.c.goods[l.ix()].taste[d] + 0.45 * own,
                None => 0.85 * own,
            };
        }
        if matches!(k, K::Potent | K::Essence | K::Draught | K::Charm | K::Warding | K::Reading) {
            taste[3] = (taste[3].abs() * 0.5 + 0.5).min(1.0);
        }
        for t in taste.iter_mut() {
            *t = (t.clamp(-1.0, 1.0) * 100.0).round() / 100.0;
        }
        let j = self.rng.range(0.8, 1.25);
        let life = if s.life > 0.0 { (s.life * self.rng.range(0.7, 1.4)).round() } else { 0.0 };
        let vice = if s.vice > 0.0 { ((s.vice + self.rng.range(-0.2, 0.25)).clamp(0.1, 1.0) * 100.0).round() / 100.0 } else { 0.0 };
        let service = s.class == GoodClass::Service;
        // Dear outside and cheap, by turns; what rots or is all bulk is seldom carried.
        let u = self.rng.f32();
        let factor = if u < 0.3 { self.rng.range(0.5, 0.9) } else if u < 0.7 { self.rng.range(0.9, 1.4) } else { self.rng.range(1.4, 2.5) };
        let tradeable = !service && k != K::Water && (s.perish < 0.12 || self.rng.chance(0.2)) && self.rng.chance(if s.bulk >= 3.0 { 0.6 } else { 0.88 });
        let adj = if s.adjs.is_empty() { "" } else { s.adjs[self.rng.index(s.adjs.len())] };
        self.c.goods.push(GoodDef {
            id,
            name,
            gloss: String::new(),
            unit: s.unit.to_string(),
            class: s.class,
            tier: 0,
            bulk: (s.bulk * j * 100.0).round() / 100.0,
            perish: (s.perish * self.rng.range(0.6, 1.5) * 1000.0).round() / 1000.0,
            life_days: life,
            taste,
            vice,
            effects: Vec::new(),
            outside_price: 0.0,
            tradeable,
            labour_hours: 0.0,
            base_price: 0.0,
            glyph: Glyph { shape: k as u8, hue: self.rng.int(0, 359) as u16, tone: self.rng.int(0, 255) as u8, mark: self.rng.int(0, 255) as u8 },
        });
        self.gk.push(k);
        self.gnoun.push(noun);
        self.gadj.push(adj);
        self.groot.push(root);
        self.gfound.push(founding);
        self.glocal.push(local);
        self.ggrade.push(0);
        self.gres.push(None);
        self.gmade.push(None);
        self.gfine_of.push(None);
        self.gfactor.push(factor);
        self.guses.push(0);
        self.import_hours.push(0.0);
        id
    }

    pub fn add_recipe(&mut self, mut r: Recipe, founding: bool, verb: &'static str, craft: Craft, route: Option<&'static Route>, alt: bool) -> RecipeId {
        let id = RecipeId(self.c.recipes.len() as u16);
        r.id = id;
        if r.season.is_empty() {
            r.season = vec![1.0; self.c.seasons.len()];
        }
        for (g, _) in r.inputs.iter().chain(r.tools.iter()) {
            self.guses[g.ix()] += 1;
        }
        if founding {
            self.bfound[r.building.ix()] = true;
        }
        self.c.recipes.push(r);
        self.rfound.push(founding);
        self.rverb.push(verb);
        self.rcraft.push(craft);
        self.rroute.push(route);
        self.ralt.push(alt);
        id
    }

    /// Hours of a craft for a batch: mostly the craft's own, the rest common labour.
    pub fn labour(&mut self, craft: Craft, hours: f32) -> Vec<(SkillId, f32)> {
        let sk = self.skill(craft);
        let h = (hours * 100.0).round() / 100.0;
        if sk == self.c.common {
            return vec![(sk, h)];
        }
        let share = self.rng.range(0.55, 1.0);
        let own = (h * share * 100.0).round() / 100.0;
        let rest = ((h - own) * 100.0).round() / 100.0;
        if rest < 0.3 { vec![(sk, h)] } else { vec![(sk, own), (self.c.common, rest)] }
    }

    pub fn add_building(&mut self, class: BuildingClass, name: String, root: String, noun: &str, founding: bool) -> BuildingTypeId {
        let id = BuildingTypeId(self.c.buildings.len() as u16);
        let builder = self.skill(Craft::Build);
        let rng = &mut self.rng;
        use BuildingClass::*;
        let (min, max, per10) = match class {
            Dwelling => ((2, 2), (4, 4), 0.0),
            Lodging => ((3, 3), (6, 5), rng.range(3.0, 5.0)),
            Works => ((2, 2), (6, 6), rng.range(1.5, 3.0)),
            Ground => ((3, 3), (12, 12), rng.range(0.3, 0.8)),
            Venue => ((2, 2), (6, 6), rng.range(2.0, 4.0)),
            Store => ((2, 2), (6, 6), 1.0),
            Hall => ((3, 3), (8, 8), rng.range(1.0, 2.0)),
            Infra => ((1, 1), (4, 4), 0.0),
        };
        let mut style = [0u8; 6];
        for s in style.iter_mut() {
            *s = rng.int(0, 255) as u8;
        }
        self.c.buildings.push(BuildingType {
            id,
            name,
            gloss: String::new(),
            class,
            min_size: min,
            max_size: max,
            max_storeys: 1,
            units_per_10: (per10 * 10.0).round() / 10.0,
            materials: Vec::new(),
            build_hours: 0.0,
            builder,
            upkeep: (rng.range(0.03, 0.07) * 1000.0).round() / 1000.0,
            serves: Vec::new(),
            reach: 0,
            quality: 0.0,
            tech: None,
            style,
        });
        let target = match class {
            Dwelling => 380.0,
            Lodging => self.rng.range(1200.0, 2600.0),
            Works => self.rng.range(350.0, 1300.0),
            Ground => self.rng.range(50.0, 220.0),
            Venue => self.rng.range(400.0, 1300.0),
            Store => self.rng.range(350.0, 900.0),
            Hall => self.rng.range(1200.0, 4000.0),
            Infra => self.rng.range(600.0, 3500.0),
        };
        self.bfound.push(founding);
        self.broot.push(root);
        self.bnoun.push(noun.to_string());
        self.bshield.push(false);
        self.btarget.push(target);
        id
    }

    /// This world's premises for a kind of shop, raised the first time one is wanted.
    pub fn shop(&mut self, s: Shop) -> BuildingTypeId {
        let mut s = s;
        for _ in 0..3 {
            s = self.shop_alias[s as usize];
        }
        if let Some((_, b)) = self.shops.iter().find(|(x, _)| *x == s) {
            return *b;
        }
        use Shop::*;
        let (class, noun) = match s {
            Inn => (BuildingClass::Lodging, "house"),
            School | Temple | GuardPost => (BuildingClass::Hall, "hall"),
            Bank => (if self.rng.chance(0.5) { BuildingClass::Hall } else { BuildingClass::Venue }, "house"),
            x if x.is_works() => (BuildingClass::Works, ["works", "shed", "yard", "shop"][self.rng.index(4)]),
            _ => (BuildingClass::Venue, ["house", "hall", "parlour", "court"][self.rng.index(4)]),
        };
        let root = self.nm.fresh(&mut self.rng);
        let end = if class == BuildingClass::Works { END_WORKS } else { END_HALL };
        let name = self.nm.derive(&mut self.rng, &root, end);
        let b = self.add_building(class, name, root, noun, false);
        self.shops.push((s, b));
        b
    }
}
