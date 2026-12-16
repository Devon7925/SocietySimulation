//! Hazards: when they strike, and what each kind does.
//!
//! One roll a day per hazard, at the chance its season gives (none while it is already in progress). A strike
//! lasts the hazard's days and does its harm day by day through the other modules' doors, cut wherever it falls
//! by what blunts it there: `shield_at` (works in reach, what the town knows, the state's stocks), a household's
//! own stock of something that blunts it, and for an incursion the might the town can field. What it did is
//! tallied (`Harm`), felt by those it fell on (`Felt::stricken`), and remembered: what a household reckons a
//! hazard will cost it next time (`exposure`) and how often it comes (`strike_rate`) is what the works that blunt
//! it are worth to it.
use super::*;
use crate::codex::{HazardDef, HazardKind};

/// What one hazard has done since the founding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Harm {
    pub strikes: u32,
    /// Days it has been in progress.
    pub days: u32,
    /// Coins' worth of land-work's yield lost (at base prices).
    pub yield_lost: f32,
    /// Hours of work lost (the sick, the deranged, work stopped on overrun ground).
    pub work_lost: f32,
    /// Coins' worth of stocks spoiled, burnt or carried off.
    pub stock_lost: f32,
    /// Coin carried off.
    pub coin_lost: f32,
    /// Coins' worth of buildings ruined.
    pub walls_lost: f32,
    pub buildings_ruined: u32,
    pub deaths: u32,
    /// What the dead would have earned over the next `LIFE_YEARS` years (a child at the going wage).
    pub lives_lost: f32,
    pub fell_sick: u32,
    /// People dosed by a derangement.
    pub touched: u32,
}
impl Harm {
    /// All of it in coins, an hour of lost work at `wage`.
    pub fn coins(&self, wage: f32) -> f32 { self.yield_lost + self.work_lost * wage + self.stock_lost + self.coin_lost + self.walls_lost + self.lives_lost }
    /// Add another tally to this one.
    pub fn add(&mut self, o: &Harm) {
        self.strikes += o.strikes; self.days += o.days; self.yield_lost += o.yield_lost; self.work_lost += o.work_lost; self.stock_lost += o.stock_lost;
        self.coin_lost += o.coin_lost; self.walls_lost += o.walls_lost; self.buildings_ruined += o.buildings_ruined; self.deaths += o.deaths;
        self.lives_lost += o.lives_lost; self.fell_sick += o.fell_sick; self.touched += o.touched;
    }
}

/// How many days of the codex's reputation of a hazard a household's belief about how often it comes is worth, set
/// against what the town has seen of it since the founding.
const PRIOR_DAYS: f32 = 2.0 * DAYS_PER_YEAR as f32;
/// Raiders an incursion brings, per adult in the town, at full severity (they come for what there is to take).
const RAIDERS_PER_ADULT: f32 = 0.5;
/// What one unarmed adult, one armed with something that adds might, and one of the watch count for against them.
const UNARMED: f32 = 0.01;
const ARMED: f32 = 1.0;
const WATCHMAN: f32 = 8.0;
/// Of those a sickness lays low, the share it kills at full severity, before frailty and the town's healing.
const FATALITY: f32 = 0.03;
/// Years of what someone earned that a death is reckoned to lose (`Harm::lives_lost`).
pub const LIFE_YEARS: f32 = 10.0;

/// Someone dies of a hazard: through `demography::die`, tallied with what their life was worth in earnings.
fn kill(w: &mut World, p: PersonId, hz: HazardId, def: &HazardDef) {
    let scale = if w.is_adult(p) { crate::decide::daily_scale(w, p) } else { w.day_wage() * 0.5 };
    crate::demography::die(w, p, &format!("the {}", def.name));
    let x = harm_mut(w, hz);
    x.deaths += 1;
    x.lives_lost += scale * DAYS_PER_YEAR as f32 * LIFE_YEARS;
}

fn harm_mut(w: &mut World, h: HazardId) -> &mut Harm {
    if w.public.harm.len() < w.codex.hazards.len() { w.public.harm.resize(w.codex.hazards.len(), Harm::default()); }
    &mut w.public.harm[h.ix()]
}

/// How often a hazard comes, a day, as the town reckons it: what it is known for (the codex's chances over the
/// seasons) weighed with how often it has in fact come since the founding.
pub fn strike_rate(w: &World, hazard: HazardId) -> f32 {
    let Some(def) = w.codex.hazards.get(hazard.ix()) else { return 0.0 };
    let known: f32 = w.codex.seasons.iter().map(|s| def.chance.get(s.id.ix()).copied().unwrap_or(0.0) * s.days as f32).sum::<f32>() / DAYS_PER_YEAR as f32;
    let seen = w.public.harm.get(hazard.ix()).map(|x| x.strikes).unwrap_or(0) as f32;
    let days = w.day().max(0) as f32;
    (known * PRIOR_DAYS + seen) / (PRIOR_DAYS + days)
}

/// What a household holds of something that blunts a hazard, as a multiple on the harm to it: enough for each of
/// them blunts it as the good says. Bounded by the goods that blunt it (found once per codex).
pub fn own_shield(w: &World, h: HouseholdId, hazard: HazardId) -> f32 {
    let Some(hh) = w.households.get(h.ix()) else { return 1.0 };
    let n = hh.members.len().max(1) as f32;
    let mut s = 1.0;
    for (g, def) in w.codex.goods.iter().enumerate() {
        for e in &def.effects {
            if let Effect::Shield { hazard: x, factor } = *e { if x == hazard { s *= 1.0 - (1.0 - factor) * (hh.stock.get(g).copied().unwrap_or(0.0) / n).min(1.0); } }
        }
    }
    s
}

/// Coins' worth of a stock, at what goods lately sold for.
fn stock_value(w: &World, stock: &[f32]) -> f32 { stock.iter().enumerate().filter(|(_, q)| **q > 0.0).map(|(g, q)| q * crate::economy::market_price(w, GoodId(g as u16))).sum() }

/// What a line of land-work yields a day at base prices: its stations, a working day each, through its recipe.
fn line_value(w: &World, recipe: RecipeId, stations: u16) -> f32 {
    let Some(r) = w.codex.recipes.get(recipe.ix()) else { return 0.0 };
    let hours: f32 = r.labour.iter().map(|(_, h)| *h).sum::<f32>().max(0.1);
    let season = r.season.get(w.season().ix()).copied().unwrap_or(1.0);
    let out: f32 = r.outputs.iter().map(|(g, q)| q * w.codex.goods.get(g.ix()).map(|x| x.base_price).unwrap_or(0.0)).sum();
    let (a, b) = w.work_hours();
    stations as f32 * (b - a - 1.0).max(1.0) / hours * out * season * w.codex.yield_now(recipe)
}

/// What a household reckons a strike of this hazard would cost it, in coins, were nothing to blunt it: from what
/// it holds, earns and is, as the hazard is known to strike (its severity and days). The yardstick of what a
/// shield is worth to it (`subscribe`).
pub fn exposure(w: &World, h: HouseholdId, hazard: HazardId) -> f32 {
    let (Some(def), Some(hh)) = (w.codex.hazards.get(hazard.ix()), w.households.get(h.ix())) else { return 0.0 };
    let day = w.day();
    let adults: Vec<PersonId> = hh.members.iter().copied().filter(|m| w.persons[m.ix()].present && w.persons[m.ix()].age_on(day) >= ADULT_AGE).collect();
    let income: f32 = adults.iter().map(|p| crate::decide::daily_scale(w, *p)).sum();
    let days = def.days.max(1) as f32;
    let sev = def.severity;
    let goods = stock_value(w, &hh.stock);
    let walls: f32 = hh.holdings.buildings.iter().filter_map(|b| w.buildings.get(b.ix())).filter(|b| b.standing).map(|b| b.value).sum();
    match def.kind {
        HazardKind::Blight => {
            // Wages from land-work on what it strikes, and an owner's share of that work's yield.
            let struck = |f: &Firm| f.lines.iter().filter(|l| w.codex.recipes.get(l.recipe.ix()).and_then(|r| r.site).is_some_and(|(res, _)| def.strikes.contains(&res))).map(|l| line_value(w, l.recipe, l.stations)).sum::<f32>();
            let mut e = 0.0;
            for p in &adults {
                for j in &w.persons[p.ix()].jobs {
                    let Some(f) = w.firms.get(j.firm.ix()) else { continue };
                    if struck(f) > 0.0 { e += j.wage * j.terms.hours_per_week() / DAYS_PER_WEEK as f32; }
                }
            }
            for f in &hh.firms { if let Some(x) = w.firms.get(f.ix()) { e += x.share_of(Owner::Household(h)) * struck(x) * 0.3; } }
            e * days * sev
        }
        HazardKind::Sickness => {
            // Days lost to it, and the chance it takes one of them, at what their lives earn.
            let lives = hh.members.len() as f32 * FATALITY * sev * 1.5 * LIFE_YEARS * DAYS_PER_YEAR as f32 * (income / hh.members.len().max(1) as f32).max(0.25 * w.day_wage());
            sev * 1.3 * (income * days * 0.7 + lives)
        }
        HazardKind::Ruin => {
            let area = (w.map.w.max(1) * w.map.h.max(1)) as f32;
            let path = (std::f32::consts::PI * 13.0 * 13.0 / area).min(1.0);
            sev * path * (walls + goods) * days
        }
        HazardKind::Inundation => {
            let low = |p: PlaceId| { let pos = w.places[p.ix()].pos; w.map.height_at(pos.0, pos.1) < def.below };
            let home = w.home_place_of(h).is_some_and(low);
            let work: f32 = adults.iter().flat_map(|p| w.persons[p.ix()].jobs.iter()).filter(|j| w.firms.get(j.firm.ix()).and_then(|f| f.sites.first()).is_some_and(|b| low(w.buildings[b.ix()].place))).map(|j| j.wage * j.terms.hours_per_week() / DAYS_PER_WEEK as f32).sum();
            (if home { sev * goods } else { 0.0 }) + work * days
        }
        HazardKind::Incursion => sev * 0.6 * (hh.money + goods),
        HazardKind::Derangement => sev * days * income * 0.3,
    }
}

/// Put a coin-equivalent harm on a household's members as felt today, shared among them.
fn feel(w: &mut World, h: HouseholdId, coins: f32) {
    if coins <= 0.0 { return; }
    let members = w.members(h);
    let n = members.len().max(1) as f32;
    for m in members { w.persons[m.ix()].felt.stricken += coins / n; }
}

/// Salt for the sky's own stream (see `morning`).
const SKY: u64 = 0x5EA5_0E5B_1A57_C10D;

/// Morning: hazards in progress do their day's harm; then each hazard not already in progress rolls for today.
/// The rolls are the sky's, drawn from a stream of their own (the run's luck and the day), not from the slot's
/// common stream: whether a flood comes does not hang on how many dice the town threw before dawn, so that two
/// towns alike but for what their people did meet the same weather.
pub(super) fn morning(w: &mut World) {
    let day = w.day();
    let season = w.season();
    let mut sky = crate::rng::Rng::for_slot(w.luck ^ SKY, day.max(0) as u32).tagged(crate::rng::key("sky"), 0);
    for i in 0..w.codex.hazards.len() {
        let hz = HazardId(i as u16);
        let roll = sky.f32();
        if w.public.strikes.iter().any(|s| s.hazard == hz) { continue; }
        let p = w.codex.hazards[i].chance.get(season.ix()).copied().unwrap_or(0.0);
        if p <= 0.0 || roll >= p { continue; }
        begin(w, hz);
    }
    // Overrun ground follows the inundations now in progress.
    if w.public.strikes.iter().any(|s| w.codex.hazards.get(s.hazard.ix()).is_some_and(|d| d.kind == HazardKind::Inundation)) { super::reach::rebuild(w); }
    for k in 0..w.public.strikes.len() {
        let s = w.public.strikes[k].clone();
        if s.began > day || s.until < day { continue; }
        let def = w.codex.hazards[s.hazard.ix()].clone();
        harm_mut(w, s.hazard).days += 1;
        match def.kind {
            HazardKind::Blight => blight_day(w, &s, &def),
            HazardKind::Sickness => sickness_day(w, &s, &def, s.began == day),
            HazardKind::Ruin => ruin_day(w, &s, &def),
            HazardKind::Inundation => flood_day(w, &s, &def),
            HazardKind::Incursion => raid_day(w, &s, &def),
            HazardKind::Derangement => if s.began == day { derange(w, &s, &def) },
        }
    }
}

/// A hazard strikes: where, how far, and word of it.
pub fn begin(w: &mut World, hz: HazardId) {
    let day = w.day();
    let def = w.codex.hazards[hz.ix()].clone();
    let (mut centre, mut reach) = (w.map.centre, 0u16);
    if def.kind == HazardKind::Ruin {
        let standing: Vec<BuildingId> = w.buildings.iter().filter(|b| b.standing).map(|b| b.id).collect();
        let mut r = w.dice(crate::rng::key("hazard.where"), hz.0);
        if let Some(b) = r.pick(&standing).copied() { centre = w.places[w.buildings[b.ix()].place.ix()].pos; }
        reach = r.int(10, 30) as u16;
    }
    if def.kind == HazardKind::Incursion { if let Some(g) = w.dice(crate::rng::key("hazard.gate"), hz.0).pick(&w.map.gates.clone()).copied() { centre = w.places[g.ix()].pos; } }
    w.public.strikes.push(Strike { hazard: hz, began: day, until: day + def.days.max(1) as i32 - 1, centre, reach, severity: def.severity });
    harm_mut(w, hz).strikes += 1;
    crate::law::emit_about(w, crate::statute::EventKind::Calamity, None);
    w.chronicle("hazard", format!("The {} has come: {}.", def.name, def.gloss));
    if def.kind == HazardKind::Inundation { super::reach::rebuild(w); }
}

/// Evening: the sick who have run their course are well; strikes that have run their course end.
pub(super) fn evening(w: &mut World) {
    let day = w.day();
    w.public.sick.retain(|s| s.until > day);
    let before = w.public.strikes.len();
    w.public.strikes.retain(|s| s.until > day);
    if w.public.strikes.len() != before { super::reach::rebuild(w); }
}

pub(super) fn blight_at(w: &World, parcel: ParcelId, res: ResourceId) -> f32 {
    let mut f = 1.0;
    for s in &w.public.strikes {
        let Some(def) = w.codex.hazards.get(s.hazard.ix()) else { continue };
        if def.kind != HazardKind::Blight || !def.strikes.contains(&res) { continue; }
        let shield = match w.parcels.get(parcel.ix()).and_then(|p| p.building) {
            Some(b) => shield_at(w, w.buildings[b.ix()].place, s.hazard),
            None => w.parcels.get(parcel.ix()).map(|p| super::reach::shield_from_works_at(w, p.door, s.hazard, None) * crate::research::shield(w, s.hazard)).unwrap_or(1.0),
        };
        f *= 1.0 - (s.severity * shield).clamp(0.0, 1.0);
    }
    f
}

/// A day of blight: the yield it cuts is `blight_at`'s for `economy` to take; here it is tallied, and felt by those
/// whose wages and shares hang on it.
fn blight_day(w: &mut World, s: &Strike, def: &HazardDef) {
    let mut lost = 0.0;
    for f in 0..w.firms.len() {
        if !w.firms[f].open { continue; }
        let mut firm_lost = 0.0;
        for l in w.firms[f].lines.clone() {
            let Some((res, _)) = w.codex.recipes.get(l.recipe.ix()).and_then(|r| r.site) else { continue };
            if !def.strikes.contains(&res) { continue; }
            let parcel = w.buildings[l.site.ix()].parcel;
            firm_lost += line_value(w, l.recipe, l.stations) * (1.0 - blight_at(w, parcel, res));
        }
        if firm_lost <= 0.0 { continue; }
        lost += firm_lost;
        let shares = w.firms[f].shares.clone();
        for (o, sh) in shares { if let Owner::Household(h) = o { feel(w, h, firm_lost * sh * 0.3); } }
    }
    harm_mut(w, s.hazard).yield_lost += lost;
    // What is stored of what the struck land yields spoils too, as far as it is blunted where it is kept.
    let days = def.days.max(1) as f32;
    let struck: Vec<GoodId> = w.codex.recipes.iter().filter(|r| r.site.is_some_and(|(res, _)| def.strikes.contains(&res))).flat_map(|r| r.outputs.iter().map(|(g, _)| *g)).collect();
    if struck.is_empty() { return; }
    let mut spoiled = 0.0;
    for h in 0..w.households.len() {
        let hid = HouseholdId(h as u32);
        if w.households[h].members.is_empty() { continue; }
        let k = s.severity / days * shield_at(w, exposed_at(w, hid), s.hazard) * own_shield(w, hid, s.hazard);
        let mut lost = 0.0;
        for g in &struck { let q = w.households[h].has(*g) * k; lost += crate::economy::take_stock(w, hid, *g, q) * crate::economy::market_price(w, *g); }
        feel(w, hid, lost);
        spoiled += lost;
    }
    for f in 0..w.firms.len() {
        if !w.firms[f].open { continue; }
        let place = w.firms[f].sites.first().map(|b| w.buildings[b.ix()].place).unwrap_or(w.map.heart);
        let k = s.severity / days * shield_at(w, place, s.hazard);
        for g in &struck { let q = w.firms[f].has(*g) * k; spoiled += crate::economy::take_firm_stock(w, FirmId(f as u32), *g, q) * crate::economy::market_price(w, *g); }
    }
    harm_mut(w, s.hazard).stock_lost += spoiled;
}

/// Where a household is exposed, and how far that is blunted there: its home (or, sleeping rough, the town's heart).
fn exposed_at(w: &World, h: HouseholdId) -> PlaceId { w.home_place_of(h).unwrap_or(w.map.heart) }

/// A day of sickness: on the first, some fall sick of themselves; every day, those living with the sick catch it
/// from them, and anyone may from the town at large; all as far as the place they live blunts it and lets it pass
/// (`Contagion`). The sick are dosed (weaker, frailer, losing health at once), and those it leaves with nothing
/// die. Walks households and their members once a day while it lasts.
fn sickness_day(w: &mut World, s: &Strike, def: &HazardDef, first: bool) {
    let day = w.day();
    let days = def.days.max(1) as f32;
    let mut sick = vec![false; w.persons.len()];
    for x in &w.public.sick { if let Some(f) = sick.get_mut(x.person.ix()) { *f = true; } }
    // How much of the town is down with it: what anyone may catch going about.
    let present = w.persons.iter().filter(|p| p.present).count().max(1) as f32;
    let town = w.public.sick.iter().filter(|x| x.hazard == s.hazard).count() as f32 / present;
    let index_days = days.min(3.0);
    let new_cases = (day - s.began) < index_days as i32;
    let _ = first;
    for h in 0..w.households.len() {
        let hid = HouseholdId(h as u32);
        let members = w.members(hid);
        if members.is_empty() { continue; }
        let place = exposed_at(w, hid);
        let blunt = (shield_at(w, place, s.hazard) * effect_at(w, place, PlaceEffect::Contagion) * own_shield(w, hid, s.hazard)).clamp(0.0, 3.0);
        let sick_here = members.iter().filter(|m| sick[m.ix()]).count() as f32;
        // Those it falls on of itself (its severity's share, over its first days), and those who catch it from the
        // sick at home and about the town.
        let p = ((if new_cases { s.severity / index_days } else { 0.0 }) + 0.25 * sick_here / members.len() as f32 + 0.05 * town) * blunt;
        if p <= 0.0 { continue; }
        for m in members {
            if sick[m.ix()] || !w.dice(crate::rng::key("hazard.catch"), (m, s.hazard.0)).chance(p.min(1.0)) { continue; }
            sick[m.ix()] = true;
            fall_sick(w, m, s, def, day);
        }
    }
}

fn fall_sick(w: &mut World, p: PersonId, s: &Strike, def: &HazardDef, day: i32) {
    let days = def.days.max(1) as f32;
    w.public.sick.push(Sick { person: p, hazard: s.hazard, until: day + def.days.max(1) as i32 - 1 });
    crate::life::dose(w, p, Effect::Vigour { factor: 0.4, days });
    crate::life::dose(w, p, Effect::Heal { points: -(8.0 + 30.0 * s.severity) });
    let hours = w.persons[p.ix()].hours_per_week() / DAYS_PER_WEEK as f32;
    let scale = crate::decide::daily_scale(w, p);
    w.persons[p.ix()].felt.stricken += scale * 0.6;
    let x = harm_mut(w, s.hazard);
    x.fell_sick += 1;
    x.work_lost += hours * days * 0.6;
    w.note(p, "health", format!("I have the {}.", def.name));
    // Some it kills: the old and the very young the more, the town's healing the less; and any it leaves with no
    // health at all. (The deaths are dealt here rather than as a heavier `Mortality` dose, so that they do not wait
    // on, or double, `demography`'s own reckoning of who dies of age and ill health.)
    let age = w.persons[p.ix()].age_on(day);
    let frail = if age >= ELDER_AGE { 4.0 } else if age < 5.0 { 2.0 } else { 1.0 };
    let healing = 1.0 / (1.0 + 0.5 * w.codex.level(crate::codex::Capability::Healing) as f32);
    if crate::life::want_now(w, p, Want::Health) <= 0.5 || w.dice(crate::rng::key("hazard.fatal"), (p, s.hazard.0)).chance(FATALITY * s.severity * frail * healing) { kill(w, p, s.hazard, def); }
}

/// Take a share of a household's stock (spoiled, burnt or carried off). Returns its worth.
fn take_household_stock(w: &mut World, h: HouseholdId, share: f32) -> f32 {
    if share <= 0.0 { return 0.0; }
    let mut lost = 0.0;
    for g in 0..w.households[h.ix()].stock.len() {
        let q = w.households[h.ix()].stock[g] * share.min(1.0);
        if q <= 1e-4 { continue; }
        let took = crate::economy::take_stock(w, h, GoodId(g as u16), q);
        lost += took * crate::economy::market_price(w, GoodId(g as u16));
    }
    lost
}
fn take_firm_stock(w: &mut World, f: FirmId, share: f32) -> f32 {
    if share <= 0.0 { return 0.0; }
    let mut lost = 0.0;
    for g in 0..w.firms[f.ix()].stock.len() {
        let q = w.firms[f.ix()].stock[g] * share.min(1.0);
        if q <= 1e-4 { continue; }
        let took = crate::economy::take_firm_stock(w, f, GoodId(g as u16), q);
        lost += took * crate::economy::market_price(w, GoodId(g as u16));
    }
    lost
}

/// Harm to what is kept in a building: the stocks of the households living in it and a share of those of the firms
/// with premises there (a firm's stock is kept across its sites). Returns the worth lost.
fn spoil_in(w: &mut World, b: BuildingId, share: f32, hz: HazardId) -> f32 {
    let mut lost = 0.0;
    let units = w.buildings[b.ix()].units.clone();
    for u in units {
        if let Some(h) = crate::housing::occupant(w, u) {
            let l = take_household_stock(w, h, share * own_shield(w, h, hz));
            feel(w, h, l);
            lost += l;
        }
    }
    let firms = w.buildings[b.ix()].firms.clone();
    for f in firms {
        let n = w.firms[f.ix()].sites.len().max(1) as f32;
        lost += take_firm_stock(w, f, share / n);
    }
    lost
}

/// A day of ruin along its path: each building in reach of where it began may be struck, as far as what stands
/// there blunts it, losing a good part of its condition (and falling if that was all), and what is kept in it.
fn ruin_day(w: &mut World, s: &Strike, _def: &HazardDef) {
    let r2 = (s.reach as i32).pow(2);
    for b in 0..w.buildings.len() {
        if !w.buildings[b].standing { continue; }
        let place = w.buildings[b].place;
        let pos = w.places[place.ix()].pos;
        let (dx, dy) = (pos.0 - s.centre.0, pos.1 - s.centre.1);
        if dx * dx + dy * dy > r2 { continue; }
        let p = s.severity * shield_at(w, place, s.hazard);
        let bid = BuildingId(b as u32);
        let mut r = w.dice(crate::rng::key("hazard.ruin"), (bid, s.hazard.0));
        if !r.chance(p) { continue; }
        let share = r.range(0.3, 1.0);
        let before = w.buildings[b].value;
        let goods = spoil_in(w, bid, share, s.hazard);
        if let Owner::Household(h) = w.buildings[b].owner { feel(w, h, before * share); }
        crate::housing::damage(w, bid, share);
        let after = if w.buildings[b].standing { w.buildings[b].value } else { 0.0 };
        let lost = (before * share).max(before - after);
        let x = harm_mut(w, s.hazard);
        x.walls_lost += lost;
        x.stock_lost += goods;
        x.buildings_ruined += 1;
    }
}

/// A day of inundation: buildings on overrun ground have their stocks spoil (the strike's severity over its days,
/// as far as it is blunted there) and take a little harm; work stops there.
fn flood_day(w: &mut World, s: &Strike, def: &HazardDef) {
    let days = def.days.max(1) as f32;
    let (a, b0) = w.work_hours();
    let shift = (b0 - a - 1.0).max(1.0);
    for b in 0..w.buildings.len() {
        if !w.buildings[b].standing { continue; }
        let place = w.buildings[b].place;
        if !overrun(w, place) { continue; }
        let k = shield_at(w, place, s.hazard);
        let bid = BuildingId(b as u32);
        let goods = spoil_in(w, bid, s.severity * k / days, s.hazard);
        let before = w.buildings[b].value;
        crate::housing::damage(w, bid, 0.04 * s.severity * k);
        let after = if w.buildings[b].standing { w.buildings[b].value } else { 0.0 };
        let staff: f32 = w.buildings[b].firms.iter().map(|f| w.firms[f.ix()].staff.len() as f32 / w.firms[f.ix()].sites.len().max(1) as f32).sum();
        let x = harm_mut(w, s.hazard);
        x.stock_lost += goods;
        x.walls_lost += (before - after).max(0.0);
        x.work_lost += staff * shift * 5.0 / 7.0 * k;
    }
}

/// The might the town fields against raiders: its watch (every agency that enforces, each of its people as
/// `enforce::force_of` says), townspeople armed with what adds might, and the rest bare-handed. (Total, adults.)
fn might(w: &World) -> (f32, f32) {
    let mut watch = 0.0;
    for a in w.polity.agencies.iter().filter(|a| !a.dissolved && a.def.tasks.iter().any(|t| matches!(t, Task::Enforce { .. }))) {
        if let Some(f) = w.firms.get(a.firm.ix()) { for p in &f.staff { watch += crate::enforce::force_of(w, *p); } }
    }
    let arms: Vec<(usize, f32)> = w.codex.goods.iter().enumerate().filter_map(|(g, d)| d.effects.iter().find_map(|e| match e { Effect::Might { factor, .. } if *factor > 1.0 => Some((g, *factor)), _ => None })).collect();
    let day = w.day();
    let (mut people, mut adults_n) = (0.0f32, 0.0f32);
    for h in &w.households {
        let adults = h.members.iter().filter(|m| { let p = &w.persons[m.ix()]; p.present && p.age_on(day) >= ADULT_AGE }).count() as f32;
        if adults <= 0.0 { continue; }
        adults_n += adults;
        let (mut armed, mut best) = (0.0f32, 1.0f32);
        for (g, f) in &arms { let q = h.stock.get(*g).copied().unwrap_or(0.0); if q > 0.0 { armed = (armed + q).min(adults); best = best.max(*f); } }
        people += armed * ARMED * best + (adults - armed) * UNARMED;
    }
    (watch * WATCHMAN + people, adults_n)
}

/// A day of incursion: raiders, as many as the town is worth raiding, against the might it fields; the share they
/// carry off - coin, goods, from households and firms alike - is what their numbers win against it, as far as
/// walls and the like blunt it where each is; and a few die meeting them.
fn raid_day(w: &mut World, s: &Strike, def: &HazardDef) {
    let days = def.days.max(1) as f32;
    let (defence, adults) = might(w);
    let raiders = s.severity * RAIDERS_PER_ADULT * adults;
    if raiders <= 0.0 { return; }
    let share_day = s.severity * raiders / (raiders + defence) / days;
    let (mut coin, mut goods, mut dead) = (0.0f32, 0.0f32, 0u32);
    for h in 0..w.households.len() {
        let hid = HouseholdId(h as u32);
        if w.households[h].members.is_empty() { continue; }
        let place = exposed_at(w, hid);
        let k = share_day * shield_at(w, place, s.hazard) * own_shield(w, hid, s.hazard);
        let c = w.sink(Owner::Household(hid), w.households[h].money * k, Door::Loss);
        let g = take_household_stock(w, hid, k);
        feel(w, hid, c + g);
        coin += c;
        goods += g;
        for m in w.adults_of(hid) {
            if w.dice(crate::rng::key("hazard.raid"), (m, s.hazard.0)).chance(k * 0.02) { kill(w, m, s.hazard, def); dead += 1; }
        }
    }
    for f in 0..w.firms.len() {
        if !w.firms[f].open { continue; }
        let fid = FirmId(f as u32);
        let place = w.firms[f].sites.first().map(|b| w.buildings[b.ix()].place).unwrap_or(w.map.heart);
        let k = share_day * shield_at(w, place, s.hazard);
        coin += w.sink(Owner::Firm(fid), w.firms[f].cash * k, Door::Loss);
        goods += take_firm_stock(w, fid, k);
    }
    let x = harm_mut(w, s.hazard);
    x.coin_lost += coin;
    x.stock_lost += goods;
    let _ = dead;
}

/// The first day of a derangement: everyone it touches (as far as where they live blunts it) is dosed with what it
/// does, for its days.
fn derange(w: &mut World, s: &Strike, def: &HazardDef) {
    let days = def.days.max(1) as f32;
    let (a, b) = w.work_hours();
    let shift = (b - a - 1.0).max(1.0);
    let mut lost_hours_each = 0.0;
    for e in &def.deranges {
        match *e {
            Effect::Vigour { factor, .. } => lost_hours_each += shift * (1.0 - factor).max(0.0),
            Effect::WantRate { want: Want::Rest, factor, .. } => lost_hours_each += (8.0 * (factor - 1.0)).clamp(0.0, 8.0) * 0.5,
            Effect::Aptitude { .. } | Effect::Foresight { .. } | Effect::Disposition { .. } | Effect::WantRate { .. } => {}
            _ => {}
        }
    }
    let (mut touched, mut lost) = (0u32, 0.0f32);
    for h in 0..w.households.len() {
        let hid = HouseholdId(h as u32);
        let members = w.members(hid);
        if members.is_empty() { continue; }
        let place = exposed_at(w, hid);
        let p = s.severity * shield_at(w, place, s.hazard) * own_shield(w, hid, s.hazard);
        for m in members {
            if !w.dice(crate::rng::key("hazard.derange"), (m, s.hazard.0)).chance(p.min(1.0)) { continue; }
            for e in &def.deranges { crate::life::dose(w, m, *e); }
            touched += 1;
            let works = !w.persons[m.ix()].jobs.is_empty();
            if works { lost += lost_hours_each * days * 5.0 / 7.0; }
            let scale = crate::decide::daily_scale(w, m);
            w.persons[m.ix()].felt.stricken += scale * 0.2;
        }
    }
    let x = harm_mut(w, s.hazard);
    x.touched += touched;
    x.work_lost += lost;
}
