//! Birth, death, marriage, inheritance of preferences and taste, upbringing,
//! households forming and dissolving, migration.
//!
//! STATUS: written. v1's module (`sim/legacy/demography/`) carried over and ported to v2's types: health and
//! hunger are wants (`life::want_now`), sickness a dose (`life::dose`), households are housed through `housing`,
//! engagements end through `economy::leave_all`, estates pass through `law::inheritance_tax`, `housing::convey`
//! and `economy::set_owners`, coin at the gates is `World::mint` / `sink` with `Door::Gate`. Where a neighbour
//! is still a stub the work here waits on it and pretends nothing: with `life`'s wellbeing a stub every
//! wellbeing reads 0; with its friendships untended, nobody new
//! becomes anyone's friend, so courtship thins out over the years.
//!
//! Nothing here decides what a policy "results in". People die by a hazard
//! that depends on their age and health; couples have a child when one more
//! is worth it to them; friends marry when each would be better off;
//! outsiders come when the town looks better than the world outside. Nobody
//! living leaves the world: death is the only way out (exile aside, by law). Whatever a law does to the population it does through those.
//!
//! Files: `death` (the hazard, everyday sickness, dying and leaving, estates, orphans), `family` (children,
//! courtship and marriage, divorce, coming of age, leaving home), `migration` (arriving),
//! `kin` (the bookkeeping of who lives in which household, merges and splits), `upbringing` (the weekly shaping
//! of the young, and the means the charts read).
//!
//! What this module owns
//! ---------------------
//!  * `Person::{alive, present, household, genes, prefs, taste, spouse, mother, father, children, immigrant}`;
//!  * `Household::members`, and the making and emptying of households; `World::demo`.
//!
//! How the pieces meet
//! -------------------
//!  * **Health** is the want (`life::want_now(.., Want::Health)`); mortality reads it, age, anything on the
//!    person (`Person::mortality`), `Capability::Healing`, and how sickness passes where they live
//!    (`public::effect_at(.., Contagion)`). Sickness itself is a dose (`life::dose`).
//!  * **A death or departure** ties off every loose end through the owning module: engagements
//!    (`economy::leave_all`), offices (`gov::seat(.., None, ..)`), party (`gov::join_party(.., None)`), jail
//!    (`enforce::release`), the estate (`law::inheritance_tax`, then heirs: coin by `World::transfer`, land by
//!    `housing::convey` at price 0, shares by `economy::set_owners`), the household's home when its last member
//!    goes (`housing::vacate`), and `law::emit(Death)`.
//!  * **Coin at the gates.** What an arriving household carries is `World::mint(.., Door::Gate)`; what an exiled
//!    one carries out is `World::sink(.., Door::Gate)`. Nothing else here makes or loses coin.
//!  * **Each act the law may care about** goes to `law::attempt`: `HaveChild`, `Marry`, `Immigrate`. Events are emitted with `law::emit`: Birth, Death, Marriage, ComingOfAge, Immigration.
//!    (There is no `Divorce` action yet: a divorce is put to the law as `Marry` with `quantity` -1, so that a
//!    clause may speak to it with `quantity < 0`.)
//!  * **What things are worth** to people is reckoned the one way, by `npu`: what a step does to the parts of
//!    their wellbeing, weighed by their own preferences and held as long as they look ahead (a partner's intimacy,
//!    a child, holdings pooled or split). A value the law must weigh (an `Act::value`) is put in coins
//!    (`in_coins`) until the law is rebuilt on the same footing.
//!  * **Children come of lying together** (`lay_together`): a world fact of the body (fecundability, age,
//!    nursing), not a decision rule; what a child would be worth weighs on the choice to lie together.
//!  * **Inheritance of preferences** (`inherit`): the only way the distribution of desires in the town changes.
//!
//! Cost: everything here runs once a morning and may walk all people; nothing walks all pairs. Deaths and
//! departures look only at kin, household and friends. Measured in `tests/demography.rs`.
use crate::types::*;
use serde::{Deserialize, Serialize};

mod death;
mod family;
mod kin;
mod migration;
mod upbringing;

pub use death::{BACKGROUND_HAZARD, GOMPERTZ_RATE, ILLNESS_RATE, INFANT_HAZARD, SENESCENCE_AT_60};
pub use family::{MOTHER_MAX_AGE, MOTHER_MIN_AGE};
pub use upbringing::{gene_means, pref_means_of, taste_means};

/// Spread of heritable values among people drawn at random.
pub const GENE_SD: f32 = 0.2;
/// Mutation around the mean of two parents: puts back about the variance that averaging takes away.
pub const MUTATION_SD: f32 = 0.13;
/// Mutation when only the mother is known: wider, standing in for the unknown father.
pub const LONE_MUTATION_SD: f32 = 0.2;
/// Chance in how parents' ways are passed on.
pub const UPBRINGING_SD: f32 = 0.1;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DemoState {
    /// Running totals since the founding.
    pub births: u32,
    pub deaths: u32,
    pub arrivals: u32,
    pub departures: u32,
    /// The same, since this morning. (`stats` reads these at night.)
    pub births_today: u32,
    pub deaths_today: u32,
    pub arrivals_today: u32,
    pub departures_today: u32,
    // demography:
    /// Marriages and divorces since the founding, and since this morning.
    pub marriages: u32,
    pub divorces: u32,
    pub marriages_today: u32,
    pub divorces_today: u32,
    /// Coin carried in through the gates by arrivals, and out by those who left, since the founding.
    pub coin_in: f32,
    pub coin_out: f32,
    /// Arrivals turned back at the gate (or who would not enter against the law), since the founding.
    pub turned_back: u32,
}

#[inline]
fn clamp01(x: f32) -> f32 { x.clamp(0.0, 1.0) }

// ------------------------------------------------------------ names

/// A syllable or two from the sounds of the place (a plain fallback where the codex gives none).
fn stem(w: &mut World) -> String {
    const ONSETS: [&str; 8] = ["b", "d", "k", "l", "m", "n", "r", "t"];
    const VOWELS: [&str; 5] = ["a", "e", "i", "o", "u"];
    let pick = |w: &mut World, own: fn(&crate::codex::Tongue) -> &Vec<String>, fallback: &[&str]| -> String {
        let n = own(&w.codex.culture.tongue).len();
        if n > 0 { let i = w.rng.index(n); own(&w.codex.culture.tongue)[i].clone() } else { fallback[w.rng.index(fallback.len())].to_string() }
    };
    let mut s = String::new();
    for _ in 0..w.rng.int(1, 2) { s += &pick(w, |t| &t.onsets, &ONSETS); s += &pick(w, |t| &t.vowels, &VOWELS); }
    s
}
fn capital(s: &str) -> String { let mut c = s.chars(); match c.next() { Some(f) => f.to_uppercase().collect::<String>() + c.as_str(), None => String::new() } }
fn ending(w: &mut World, own: fn(&crate::codex::Tongue) -> &Vec<String>) -> String {
    let n = own(&w.codex.culture.tongue).len();
    if n > 0 { let i = w.rng.index(n); own(&w.codex.culture.tongue)[i].clone() } else { String::new() }
}
/// A given name in the tongue of the place. REAL.
pub fn given_name(w: &mut World, sex: Sex) -> String {
    let s = stem(w);
    let e = ending(w, if sex == Sex::Female { |t| &t.given_a } else { |t| &t.given_b });
    capital(&(s + &e))
}
/// A family name in the tongue of the place. REAL.
pub fn family_name(w: &mut World) -> String {
    let s = stem(w) + &stem(w);
    let e = ending(w, |t| &t.family);
    capital(&(s + &e))
}
/// A given name for a child of this household: one nobody living under its roof already bears, if a few tries
/// find one. Bounded by the household's size and a handful of tries.
pub fn name_for_child(w: &mut World, h: HouseholdId, sex: Sex) -> String {
    let mut name = given_name(w, sex);
    for _ in 0..4 {
        let taken = w.households.get(h.ix()).is_some_and(|hh| hh.members.iter().any(|m| w.persons[m.ix()].name == name));
        if !taken { break; }
        name = given_name(w, sex);
    }
    name
}

// ------------------------------------------------------------ making people

/// A new, empty household (no home, no coin, no stock). REAL.
pub fn new_household(w: &mut World, name: &str) -> HouseholdId { w.add_household(name) }

/// Create a person of this age and add them to a household: a name in the place's tongue, heritable values
/// drawn at random (use `inherit` for a child of known parents and overwrite `genes` / `prefs` / `taste`), wants
/// comfortably met, schooling and trust plausible for their age. They stand at the household's home (the town's
/// heart if it has none) and will be woken at the next slot. No correlation with wealth or work is imposed. REAL.
pub fn new_person(w: &mut World, household: HouseholdId, sex: Option<Sex>, age_years: f32, surname: &str) -> PersonId {
    let household = if household.ix() < w.households.len() { household } else { new_household(w, surname) };
    let sex = sex.unwrap_or_else(|| if w.rng.chance(0.5) { Sex::Female } else { Sex::Male });
    let name = given_name(w, sex);
    let age = if age_years.is_finite() { age_years.clamp(0.0, 110.0) } else { 0.0 };
    let birth_day = w.day() - (age * DAYS_PER_YEAR as f32).round() as i32;
    let loc = w.home_place_of(household).unwrap_or(w.map.heart);
    let mut p = Person::new(PersonId(0), &name, surname, sex, birth_day, household, loc);
    for i in 0..N_PREFS {
        // (The preferences for others and for children are drawn from a stream of their own, keyed by the person
        // to be: adding them left every town's people otherwise as they were.)
        let mut own = crate::rng::Rng::keyed(w.seed, w.persons.len() as u32, 0xC4_11D0 + i as u64);
        let r = if i < PREFS_OF_OLD { &mut w.rng } else { &mut own };
        let g = clamp01(r.gauss(0.5, GENE_SD));
        p.genes.0[i] = g;
        p.prefs.0[i] = clamp01(g + r.gauss(0.0, 0.08));
    }
    for t in p.taste.iter_mut() { *t = w.rng.range(-1.0, 1.0); }
    p.within = Within::draw(&mut crate::rng::Rng::keyed(w.seed ^ 0x5717_4D1E, w.persons.len() as u32, 0x317));
    p.wants[Want::Sustenance as usize] = w.rng.range(60.0, 90.0);
    p.wants[Want::Rest as usize] = w.rng.range(70.0, 100.0);
    p.wants[Want::Health as usize] = w.rng.gauss(85.0 - (age - 45.0).max(0.0) * 0.6, 8.0).clamp(30.0, 100.0);
    p.education = if age < 6.0 { 0.0 } else { clamp01(w.rng.gauss(((age - 6.0) * 0.055).min(0.55), 0.15)) };
    p.trust = clamp01(0.45 + (p.prefs[Pref::Conformity] - 0.5) * 0.4);
    w.add_person(p)
}

/// Genes and expressed preferences for a child of these parents under `Settings::heritability`: genes are the
/// mean of the parents' plus mutation; expressed preferences are that share of the genes and the rest upbringing,
/// which starts as the parents' own expressed ways plus chance. REAL (as v1).
/// The preferences people had before those for others and for children were added (drawn from the world's stream).
const PREFS_OF_OLD: usize = 14;

pub fn inherit(w: &mut World, mother: PersonId, father: Option<PersonId>) -> (Prefs, Prefs) {
    let h = w.settings.heritability.clamp(0.0, 1.0);
    let of = |w: &World, id: PersonId| w.persons.get(id.ix()).map(|p| (p.genes, p.prefs));
    let (mg, mp) = of(w, mother).unwrap_or_default();
    let dad = father.and_then(|f| of(w, f));
    let (mut genes, mut prefs) = (Prefs::default(), Prefs::default());
    for i in 0..N_PREFS {
        let (gene_mid, ways_mid, sd) = match dad {
            Some((fg, fp)) => (0.5 * (mg.0[i] + fg.0[i]), 0.5 * (mp.0[i] + fp.0[i]), MUTATION_SD),
            None => (mg.0[i], mp.0[i], LONE_MUTATION_SD),
        };
        let mut own = crate::rng::Rng::keyed(w.seed ^ w.slot as u64, w.persons.len() as u32 ^ (mother.0 << 8), 0xC4_11D0 + i as u64);
        let r = if i < PREFS_OF_OLD { &mut w.rng } else { &mut own };
        let g = clamp01(r.gauss(gene_mid, sd));
        let ways = clamp01(r.gauss(ways_mid, UPBRINGING_SD));
        genes.0[i] = g;
        prefs.0[i] = clamp01(h * g + (1.0 - h) * ways);
    }
    (genes, prefs)
}

/// The taste a child begins with: between the parents', with chance (and thereafter picked up from the table
/// they grow up at: the weekly upbringing pass). REAL.
pub fn inherit_taste(w: &mut World, mother: PersonId, father: Option<PersonId>) -> Taste {
    let m = w.persons.get(mother.ix()).map(|p| p.taste).unwrap_or_default();
    let f = father.and_then(|f| w.persons.get(f.ix())).map(|p| p.taste).unwrap_or(m);
    let mut t = [0.0; TASTE_DIMS];
    for i in 0..TASTE_DIMS { t[i] = (0.5 * (m[i] + f[i]) + w.rng.gauss(0.0, 0.2)).clamp(-1.0, 1.0); }
    t
}

// ------------------------------------------------------------ kin

/// Are two people too close to marry: the same person, parent and child, siblings, grandparent and grandchild,
/// aunt or uncle and niece or nephew? REAL (as v1).
pub fn close_kin(w: &World, a: PersonId, b: PersonId) -> bool {
    if a == b { return true; }
    let parents = |x: PersonId| -> [Option<PersonId>; 2] { w.persons.get(x.ix()).map(|p| [p.mother, p.father]).unwrap_or([None, None]) };
    let shares_parent = |x: PersonId, y: PersonId| { let (px, py) = (parents(x), parents(y)); px.iter().flatten().any(|p| py.contains(&Some(*p))) };
    let (pa, pb) = (parents(a), parents(b));
    if pa.contains(&Some(b)) || pb.contains(&Some(a)) || shares_parent(a, b) { return true; }
    for x in pa.iter().flatten() { if parents(*x).contains(&Some(b)) || shares_parent(*x, b) { return true; } }
    for y in pb.iter().flatten() { if parents(*y).contains(&Some(a)) || shares_parent(*y, a) { return true; } }
    false
}

// ------------------------------------------------------------ leaving the world

/// A person dies. Ties off every loose end (see the module comment): the law hears of it first (`law::emit(Death)`,
/// while they are still of the town, so that a rule may take its due from them); then they are out of work,
/// office, party, jail and their household's roll; those who cared grieve (`life::add_want` on Company and
/// Diversion, in proportion to their regard); the estate is settled - their share of the household's purse is
/// taxed (`law::inheritance_tax`), and if they were the last of it, what it had passes to heirs: children in town,
/// else close kin, else the friend they held dearest, else the town; children left with no adult are taken in by
/// kin or friends. Called by this module's mortality, by `enforce` (execution), by `public` (a hazard), by `gov`
/// (a rising's dead). REAL.
pub fn die(w: &mut World, p: PersonId, cause: &str) { death::die(w, p, cause) }

/// A person banished from `jur` by law. Nobody living leaves the world: they stay in it, cut loose from what held
/// them in the jurisdiction - engagements, offices, party, the household's roof - and set down at its edge (a gate
/// outside it, or the town's gate). They keep their purse: a lone adult takes their share of the household's, up
/// to a month's living, into a household of their own; the last of a household keeps all of it. From then on they
/// may not dwell or go anywhere within it but its gates (`LegalState::banished`, and the `exiled` status the law
/// may test). REAL.
pub fn banish(w: &mut World, p: PersonId, jur: JurId, why: &str) { death::banish(w, p, jur, why) }

/// What death and banishment share: out of work, out of office, out of the party, out of jail.
fn cut_ties(w: &mut World, p: PersonId, why: &str) {
    crate::economy::leave_all(w, p, why);
    // integration: an agency's head directs it from outside its staff; gone, they direct nothing (the economy's
    // morning finds whoever comes next). Walks firms once, on a death or a departure.
    for f in w.firms.iter_mut().filter(|f| f.manager == Some(p)) { f.manager = f.staff.first().copied(); }
    let actor = crate::polity::Actor::Person(p);
    for o in w.polity.offices_of(actor) { crate::gov::seat(w, o, None, why); }
    for b in w.polity.bodies_of(actor) { w.polity.body_mut(b).seats.retain(|s| s.member != actor); }
    crate::gov::join_party(w, p, None);
    w.enforce.prisoners.retain(|x| *x != p);
}

/// A death: the ties cut, off the map and out of the household's roll.
fn gone(w: &mut World, p: PersonId, why: &str) {
    cut_ties(w, p, why);
    w.unplace(p);
    let h = w.persons[p.ix()].household;
    w.households[h.ix()].members.retain(|m| *m != p);
    let per = &mut w.persons[p.ix()];
    per.present = false;
    per.jailed_until = None;
    per.travel = None;
    per.next = None;
    per.activity = Activity::Idle;
    if let Some(s) = per.spouse.take() { if let Some(x) = w.persons.get_mut(s.ix()) { x.spouse = None; } }
    // The head count stays true between `stats`' reckonings.
    w.stats.population = w.stats.population.saturating_sub(1);
}

// ------------------------------------------------------------ what people weigh

/// The chance this person dies today: a Gompertz curve in age (the species' biology: `BACKGROUND_HAZARD`,
/// `INFANT_HAZARD`, `SENESCENCE_AT_60` doubling about every six years), multiplied as health falls below what a
/// sound body keeps (four times at health 0), a little more while they are starving or without shelter
/// (Sustenance and Comfort near nothing), divided by the town's `Capability::Healing`, multiplied by anything on
/// them (`Person::mortality`). 0 for anyone not here. O(1). REAL.
pub fn death_hazard(w: &World, p: PersonId) -> f32 { death::hazard(w, p) }

/// How much a point more of a want, at `level`, lowers this person's chance of dying today (the slope of
/// `death_hazard` in that want; positive where a point more helps). O(1). REAL.
pub fn hazard_slope(w: &World, p: PersonId, want: Want, level: f32) -> f32 {
    let lo = level.clamp(0.0, 99.0);
    let d = death::hazard_at(w, p, Some((want, lo))) - death::hazard_at(w, p, Some((want, lo + 1.0)));
    if d.is_finite() { d } else { 0.0 }
}

/// What one more child would be worth to a mother and her husband (averaged over them; to her alone if she has
/// none), in their utility: the wish for children met, a person more to care for (empathy), against the household's
/// goods a child goes through over a childhood at what they are worth to them, and what the law pays or takes at
/// a birth. Negative when it is not worth it. What weighs on lying together while a child may come of it. REAL.
pub fn child_worth(w: &World, mother: PersonId) -> f32 {
    let f = w.persons[mother.ix()].spouse.filter(|s| w.persons[s.ix()].present).unwrap_or(mother);
    family::child_worth(w, mother, f)
}

/// A couple lay together today: whether a child comes of it (her fecundability, once a day; `law::attempt`
/// `HaveChild`, and if it proceeds, `birth`). Called when a practice done with one's partner ends. REAL.
pub fn lay_together(w: &mut World, a: PersonId, b: PersonId) { family::lay_together(w, a, b); }

/// What lying with their partner now is worth to `p` for the child it may bring: the chance of one, times what a
/// child would be worth to them. REAL.
pub fn lying_together_worth(w: &World, p: PersonId) -> f32 {
    let Some(s) = w.persons[p.ix()].spouse else { return 0.0 };
    let chance = family::conception_chance(w, p, s);
    if chance <= 0.0 { return 0.0; }
    let (m, f) = if w.persons[p.ix()].sex == Sex::Female { (p, s) } else { (s, p) };
    chance * family::child_worth_to(w, p, m, f)
}

/// What marrying `b` would be worth to `a`, in wellbeing (the change in `a`'s `Wellbeing::total`): the company of
/// someone dear to them as far as they care for family, against the freedom given up, what pooling purses does
/// to their share, the home they would share against the one they have, a gap in years, and the keep of any
/// children the other brings. Close kin gain nothing (`close_kin`): they may not. REAL.
pub fn marriage_gain(w: &World, a: PersonId, b: PersonId) -> f32 { family::marriage_gain(w, a, b) }

/// How the town looks from the road, against what a household could expect elsewhere: the going wage against
/// the region's (the codex's base wage), whether there is work, whether there is room to live, and how those
/// already here fare against an ordinary life elsewhere. Above zero, it looks better than staying away. Reads
/// `stats` only: O(1). REAL.
pub fn town_appeal(w: &World) -> f32 { migration::town_appeal(w) }

/// A parent and their child start out as close as the parent's `Pref::Bond` (each to the other); from there the
/// tie grows or fades as they live. REAL.
pub fn bond(w: &mut World, parent: PersonId, child: PersonId) {
    let b = w.persons[parent.ix()].prefs[Pref::Bond].clamp(0.0, 1.0);
    for (x, y) in [(parent, child), (child, parent)] {
        let have = w.persons[x.ix()].affinity(y);
        if b > have { w.persons[x.ix()].befriend(y, b - have); }
    }
}

/// A child is born to this mother (and father, if known): makes the person (`inherit`, `inherit_taste`), ties
/// the kin, `law::emit(Birth)`, counts it. The decision and `law::attempt(HaveChild)` come before. REAL.
pub fn birth(w: &mut World, mother: PersonId, father: Option<PersonId>) -> Option<PersonId> {
    let m = w.get_person(mother)?;
    if !m.present { return None; }
    let (h, surname) = (m.household, m.surname.clone());
    let (genes, prefs) = inherit(w, mother, father);
    let taste = inherit_taste(w, mother, father);
    let child = new_person(w, h, None, 0.0, &surname);
    w.stats.population += 1;
    let sex = w.persons[child.ix()].sex;
    let name = name_for_child(w, h, sex);
    let health = w.rng.gauss(88.0, 5.0).clamp(60.0, 100.0);
    let c = &mut w.persons[child.ix()];
    c.name = name;
    c.genes = genes;
    c.prefs = prefs;
    c.taste = taste;
    c.mother = Some(mother);
    c.father = father;
    c.trust = clamp01(0.45 + (c.prefs[Pref::Conformity] - 0.5) * 0.4);
    c.wants[Want::Health as usize] = health;
    w.persons[mother.ix()].children.push(child);
    if let Some(f) = father { if let Some(x) = w.persons.get_mut(f.ix()) { x.children.push(child); } }
    for parent in [Some(mother), father].into_iter().flatten() { bond(w, parent, child); }
    w.demo.births += 1;
    w.demo.births_today += 1;
    if !w.is_fork() {
        let word = if sex == Sex::Female { "daughter" } else { "son" };
        let (cname, mname) = (w.persons[child.ix()].name.clone(), w.persons[mother.ix()].full_name());
        let line = format!("Our {word} {cname} was born today.");
        w.note(mother, "family", line.clone());
        let text = match father {
            Some(f) => { w.note(f, "family", line); format!("A {word}, {cname}, was born to {mname} and {}.", w.persons[f.ix()].full_name()) }
            None => format!("A {word}, {cname}, was born to {mname}."),
        };
        let about = [Some(child), Some(mother), father].into_iter().flatten().collect();
        w.chronicle_about("people", text, about, None);
    }
    crate::law::emit(w, crate::statute::EventKind::Birth, child);
    Some(child)
}

/// Mean of each heritable value, and of each expressed preference, over living adults: for the history charts. REAL.
pub fn pref_means(w: &World) -> [f32; N_PREFS] {
    let day = w.day();
    let (mut sum, mut n) = ([0.0f32; N_PREFS], 0u32);
    for p in w.persons.iter().filter(|p| p.present && p.age_on(day) >= ADULT_AGE) { for k in 0..N_PREFS { sum[k] += p.prefs.0[k]; } n += 1; }
    for s in sum.iter_mut() { *s /= n.max(1) as f32; }
    sum
}

// ------------------------------------------------------------ reckoning worth

/// A lasting change in wellbeing of this much, as coins: what a coin a day is worth to them (`decide::daily_scale`)
/// times `WELLBEING_DAYS` days per point of wellbeing, over the days they look to (a season for the impatient,
/// two years for the patient). What goes into an `Act::value` the law weighs.
pub(crate) fn in_coins(w: &World, p: PersonId, wellbeing: f32) -> f32 {
    let Some(per) = w.get_person(p) else { return 0.0 };
    let horizon = DAYS_PER_YEAR as f32 * (0.5 + 1.5 * per.prefs[Pref::Patience]);
    wellbeing * WELLBEING_DAYS * crate::decide::daily_scale(w, p) * horizon
}
/// Days of a person's coin a day that one point of `Wellbeing::total`, held for a day, is worth to them: a change
/// of a tenth in how they fare matches about a day's income.
pub const WELLBEING_DAYS: f32 = 10.0;

// ------------------------------------------------------------ time

/// Morning (first of the modules, after `stats`): mortality (and everyday sickness); coming of age;
/// courtship and marriage, and divorce; the young leaving home; immigration when the town looks better than the
/// world outside (if `Settings::immigration`); weekly, the slow shaping of the young by family, lessons and friends (preferences and taste). Walks the people
/// a few times and the households once or twice; nothing walks pairs. REAL.
pub fn start_of_day(w: &mut World) {
    w.demo.births_today = 0;
    w.demo.deaths_today = 0;
    w.demo.arrivals_today = 0;
    w.demo.departures_today = 0;
    w.demo.marriages_today = 0;
    w.demo.divorces_today = 0;
    death::mortality(w);
    family::coming_of_age(w);
    family::courtship(w);
    family::divorces(w);
    family::leaving_home(w);
    migration::immigration(w);
    if w.weekday() == 0 { upbringing::upbringing(w); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    #[test]
    fn people_are_made_and_unmade_without_loose_ends() {
        let (mut w, t) = tiny_world();
        let h = w.person(t.owner).household;
        let n = w.present().len();
        let baby = birth(&mut w, t.spouse, Some(t.owner)).unwrap();
        assert_eq!(w.present().len(), n + 1);
        assert!(w.person(baby).mother == Some(t.spouse) && w.person(t.owner).children.contains(&baby));
        assert!(close_kin(&w, baby, t.child) && close_kin(&w, baby, t.owner) && !close_kin(&w, baby, t.tenant));
        assert_eq!(w.person(baby).household, h);
        assert!(!w.person(baby).name.is_empty());
        assert!(check(&w).is_empty(), "{:?}", check(&w));
        // The owner of a firm and holder of land dies: nobody is left on a payroll or in a room they are not in.
        let firm = w.person(t.owner).jobs[0].firm;
        die(&mut w, t.owner, "a fall");
        assert!(!w.person(t.owner).alive && !w.person(t.owner).present);
        assert!(!w.firm(firm).staff.contains(&t.owner) && w.firm(firm).manager != Some(t.owner));
        assert!(w.person(t.spouse).spouse.is_none());
        assert_eq!(w.demo.deaths_today, 1);
        assert!(check(&w).is_empty(), "{:?}", check(&w));
        die(&mut w, t.owner, "again"); // once is enough
        assert_eq!(w.demo.deaths, 1);
    }

    /// The last of a household dies owing: the debt passes to the heirs (`economy::assign_loan`), on its terms.
    #[test]
    fn a_debt_passes_to_the_heirs() {
        let (mut w, t) = tiny_world();
        let tenants = w.person(t.tenant).household;
        let heirs = w.person(t.elder).household;
        w.persons[t.tenant.ix()].mother = Some(t.elder);
        let loan = crate::economy::lend(&mut w, Owner::Firm(t.bank), Owner::Household(tenants), 20.0, 0.001, 2.0, None).expect("the bank lends");
        die(&mut w, t.two_jobs, "a test");
        die(&mut w, t.tenant, "a test");
        let l = w.loans[loan.ix()].clone();
        assert!(!l.closed && l.borrower == Owner::Household(heirs) && (l.principal - 20.0).abs() < 1e-3);
        assert!(w.household(heirs).loans.contains(&loan) && !w.household(tenants).loans.contains(&loan));
        assert!(!crate::economy::assign_loan(&mut w, loan, Owner::Firm(t.bank)), "not to the lender");
        assert!(check(&w).is_empty(), "{:?}", check(&w));
    }

    /// Leaving a marriage is its own act before the law (`Action::Divorce`), not a marriage of negative worth: a ban on
    /// it is not a ban on marrying, nor the other way about.
    #[test]
    fn divorce_is_its_own_act_before_the_law() {
        let (mut w, t) = tiny_world();
        let leaver = t.owner;
        let place = w.person(leaver).loc;
        let mut act = crate::statute::Act::new(crate::statute::Action::Divorce, place, 1.0);
        act.other = Some(t.spouse);
        assert_eq!(crate::law::attempt(&mut w, leaver, &act), crate::law::Verdict::Lawful);
        crate::law::enact(&mut w, ban(crate::statute::Action::Marry, "true", 1000.0), "test");
        assert_eq!(crate::law::attempt(&mut w, leaver, &act), crate::law::Verdict::Lawful, "a ban on marrying does not reach a divorce");
        let sid = crate::law::enact(&mut w, ban(crate::statute::Action::Divorce, "subject.age > 0", 1000.0), "test");
        let v = crate::law::attempt(&mut w, leaver, &act);
        assert!(matches!(v, crate::law::Verdict::Refrained(s) | crate::law::Verdict::Violated(s) | crate::law::Verdict::Stopped(s) if s == sid), "{v:?}");
    }

    #[test]
    fn the_banished_stay_in_the_world_with_their_purse() {
        let (mut w, t) = tiny_world();
        let h = w.person(t.idle).household;
        let before = w.coin();
        let purse = w.household(h).money;
        let members = w.members(h);
        let town = w.polity.town;
        for m in &members { banish(&mut w, *m, town, "for vagrancy"); }
        // Nobody leaves the world: they are still here, at the gate, with their purse; no coin went out.
        assert!(members.iter().all(|m| w.person(*m).present && w.map.gates.contains(&w.person(*m).loc)));
        assert_eq!(w.households.iter().filter(|x| members.iter().any(|m| x.members.contains(m))).map(|x| x.money).sum::<f32>(), purse);
        assert!((before - w.coin()).abs() < 1e-3);
        assert_eq!(w.flows.gate_out, 0.0);
        assert!(members.iter().all(|m| w.household(w.person(*m).household).housing == Housing::Rough));
        assert!(check(&w).is_empty(), "{:?}", check(&w));
    }

    #[test]
    fn children_take_after_their_parents() {
        let (mut w, t) = tiny_world();
        w.persons[t.owner.ix()].genes = Prefs([0.9; N_PREFS]);
        w.persons[t.spouse.ix()].genes = Prefs([0.9; N_PREFS]);
        w.persons[t.owner.ix()].prefs = Prefs([0.9; N_PREFS]);
        w.persons[t.spouse.ix()].prefs = Prefs([0.9; N_PREFS]);
        let mut mean = 0.0;
        for _ in 0..40 { let (g, _) = inherit(&mut w, t.spouse, Some(t.owner)); mean += g.0.iter().sum::<f32>() / N_PREFS as f32 / 40.0; }
        assert!(mean > 0.75, "{mean}");
        let a = given_name(&mut w, Sex::Female);
        let b = family_name(&mut w);
        assert!(!a.is_empty() && !b.is_empty() && a.chars().next().unwrap().is_uppercase());
    }

    #[test]
    fn the_old_and_the_ailing_are_likelier_to_die() {
        let (mut w, t) = tiny_world();
        crate::life::add_want(&mut w, t.elder, Want::Health, 100.0);
        crate::life::add_want(&mut w, t.tenant, Want::Health, 100.0);
        let (old, young) = (death_hazard(&w, t.elder), death_hazard(&w, t.tenant));
        assert!(old > 3.0 * young, "{old} {young}");
        crate::life::add_want(&mut w, t.tenant, Want::Health, -95.0);
        assert!(death_hazard(&w, t.tenant) > 3.0 * young);
    }
}
