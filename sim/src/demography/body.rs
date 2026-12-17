//! The body: what going short of food does to it over weeks (wasting, and in the young stunting), what making it
//! up takes (a refeeding appetite), what milk and a pregnancy cost a mother, what cold does to the sheltered and the
//! unsheltered, and what all of it does to the chance of dying. World facts, set from physiology and epidemiology
//! (sources in the design notes, section 14), not decisions.
//! A day of the world is a day of the body's life.
use crate::types::*;

/// Energy in a kilogram of body mass lost or regained, mixed fat and lean (Hall 2008).
const KCAL_A_KG: f32 = 7_000.0;
/// Energy need a day per kilogram of body mass, by age in years (FAO/WHO/UNU 2004, moderate activity).
const NEED_A_KG: [(f32, f32); 6] = [(0.0, 82.0), (2.0, 82.0), (5.0, 76.0), (10.0, 62.0), (15.0, 50.0), (18.0, 40.0)];
/// Share of body mass lost at which a body cannot live on: BMI about 12-13 against about 21 (Henry 1990; Collins
/// 1995; hunger strikers dying after 45-75 days of fasting, Leiter & Marliss 1982).
pub const WASTED_LIMIT: f32 = 0.4;
/// All-cause hazard ratio by wasting: weight-for-height bands of one SD (about a tenth of median weight), z -1..-2,
/// -2..-3 and below -3, at their middles, against z above -1 (Olofin et al. 2013, pooled cohorts of children
/// under five). Applied at every age, for want of adult cohorts on the same scale.
const WASTING_HR: [(f32, f32); 4] = [(0.10, 1.0), (0.15, 1.52), (0.25, 3.4), (0.35, 11.6)];
/// All-cause hazard ratio by weight above a well-fed body's, as a share of its mass (BMI 21 well fed, so BMI
/// 21(1 + share)): the middles of BMI 25-27.5, 27.5-30, 30-35 and 35-40 against 22.5-25 (1.07, 1.20, 1.45, 1.94:
/// Global BMI Mortality Collaboration 2016, never-smokers in 239 cohorts), from BMI 25 at 1.
const OVER_HR: [(f32, f32); 4] = [(0.19, 1.0), (0.369, 1.20), (0.548, 1.45), (0.786, 1.94)];
/// The bands of the body the hazard is measured in (weight-for-height z above -1, -1..-2, -2..-3, below -3; and
/// above BMI 25): the futures measure what a point averts in each (`npu`).
pub const BANDS: usize = 5;
pub fn band(w: &World, p: PersonId) -> usize {
    let x = w.get_person(p).map_or(0.0, |x| x.body.wasted);
    if -x >= OVER_HR[0].0 { return BANDS - 1; }
    WASTING_HR.iter().skip(1).filter(|(edge, _)| x >= *edge - 0.05).count().min(BANDS - 2)
}
/// The least `Body::wasted` is kept at (a body three times its well-fed mass): a guard that never binds.
const GAINED_GUARD: f32 = -3.0;
/// The same by stunting (height-for-age z, magnitude), children under five (Olofin et al. 2013).
const STUNTING_HR: [(f32, f32); 4] = [(1.0, 1.0), (1.5, 1.23), (2.5, 2.28), (3.5, 5.48)];
const STUNTING_YEARS: f32 = 5.0;
/// Median height by age (cm, both sexes; WHO 2006 standards and WHO 2007 reference), and the spread of height
/// for age (an SD is about 4% of the median at every age).
const HEIGHT: [(f32, f32); 7] = [(0.0, 50.0), (1.0, 75.0), (2.0, 87.0), (5.0, 110.0), (10.0, 138.0), (15.0, 165.0), (18.0, 168.0)];
const HEIGHT_CV: f32 = 0.04;
/// What a body making up a deficit will eat at most, against plain need (therapeutic refeeding: 150-220 kcal/kg a
/// day against about 100, WHO 1999).
const REFEED_MAX: f32 = 2.0;
/// How far hunger falls back as a body carries more than a well-fed weight, a day's need of surplus at a time:
/// appetite is 1 / (1 + this x days of need laid on). Young men overfed about 1,000 kcal a day for 21 days (about
/// nine days' need laid on, less what they burned) then ate 2.1 MJ a day (about a fifth) less than before, until
/// the gain was gone (Roberts et al. 1990; 1994): 1 / (1 + 9k) = 0.78. Satiety signalling (leptin) rising with fat.
const RESTRAINT: f32 = 0.031;
/// Energy spent a slot, as a multiple of the basal rate, by what is being done (physical activity ratios, FAO/WHO/UNU
/// 2004, Annex 5, rounded): asleep 1.0; sitting, eating, at ease 1.5; cooking and handwork at home 2.1; standing
/// work and the trades 2.5; walking at an ordinary pace 3.2; gathering and field work 4.1.
pub const PAR_SLEEP: f32 = 1.0;
pub const PAR_EASE: f32 = 1.5;
pub const PAR_HANDWORK: f32 = 2.1;
pub const PAR_TRADE: f32 = 2.5;
pub const PAR_WALK: f32 = 3.2;
pub const PAR_FIELD: f32 = 4.1;
/// The activity level of the people the day's need (`codex::bands::KCAL_A_DAY`) was measured on: Hadza adults by
/// doubly labelled water, about 2.3 for men and 1.8 for women (Pontzer et al. 2012).
const PAL_MEASURED: f32 = 2.0;
/// Hours of sleep the body needs a night by age (years, hours): the middle of the US National Sleep Foundation's
/// recommended ranges (Hirshkowitz et al. 2015, Sleep Health 1: infants 12-15, toddlers 11-14, pre-school 10-13,
/// school age 9-11, teenagers 8-10, adults 7-9, older adults 7-8).
const SLEEP_NEED: [(f32, f32); 7] = [(0.0, 13.5), (2.0, 12.5), (4.0, 11.5), (9.0, 10.0), (15.5, 9.0), (25.0, 8.0), (65.0, 7.5)];
/// Hours of sleep a night the body needs at this age (`SLEEP_NEED`).
pub fn sleep_need(age: f32) -> f32 { interp(&SLEEP_NEED, age) }
/// A mother's extra need: milk at full feeding (FAO/WHO/UNU 2004: 505 kcal a day over the first six months), and
/// a pregnancy's mean over its trimesters (85, 285, 475 kcal a day, the same).
const MILK_KCAL: f32 = 505.0;
const PREGNANCY_KCAL: f32 = 280.0;
/// Feeding by the breast alone (no ovulation while it lasts and she is amenorrhoeic: Bellagio consensus, Kennedy
/// et al. 1989), and the age at weaning in non-industrial societies (Sellen 2001: mean 29 months).
pub const EXCLUSIVE_YEARS: f32 = 0.5;
const WEANING_YEARS: f32 = 29.0 / 12.0;
/// A pregnancy, in years (the world brings a child the day it is conceived; the body counts the months).
pub const GESTATION_YEARS: f32 = 0.75;
/// Excess winter mortality (winter deaths over the rest of the year's, less one) in well-built and poorly built
/// housing (Healy 2003: about 0.10 in Finland and Germany, 0.28 in Portugal), and all-cause mortality of those
/// without shelter against the housed (Aldridge et al. 2018: SMR 7.9 men, 11.9 women), read as at the bitterest
/// season (`SeasonDef::harshness` -1).
const EWM_SOUND: f32 = 0.10;
const EWM_POOR: f32 = 0.28;
const ROUGH_SMR: [f32; 2] = [7.9, 11.9];

/// A body's state, kept with the person.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Body {
    /// Share of a well-fed body's mass lost (0 well fed, `WASTED_LIMIT` dead; below 0, laid on above it).
    pub wasted: f32,
    /// Share of the height they would have reached lost to want while growing.
    pub stunted: f32,
    /// How much faster than the plain rate hunger returns (0 means plain): a deficit made up, milk made.
    pub appetite: f32,
    /// The part of `appetite` that is need (milk, a pregnancy), not making up.
    pub need: f32,
    /// The last reckoning's energy balance, in days of need (negative: short).
    pub balance: f32,
    /// The last reckoning's food met against the body's plain need (its energy availability, as a share of what
    /// balances it; 0 before the first reckoning).
    pub available: f32,
    /// Sustenance the body drew that the stomach could not meet (hunger at nothing), all told: written as wants
    /// are brought up to date (`life::catch_up`).
    pub unmet: f32,
    /// Marks at the last reckoning: sustenance drawn (`Mind::drew`) and unmet, and the day (0: never reckoned).
    pub drew: f32,
    pub unmet_mark: f32,
    pub day: i32,
    /// The appetite and need reckoned for the coming day, taken up when the person is next brought up to date (so
    /// that hunger already fallen is not refigured).
    pub next: (f32, f32),
    /// Energy spent since the last reckoning, as basal slots (activity ratio times slots), and the slots counted.
    pub exert: (f32, f32),
}
impl Body {
    /// The multiple of the plain rate at which hunger returns.
    pub fn appetite(&self) -> f32 { if self.appetite > 0.0 { self.appetite } else { 1.0 } }
    fn need_mult(&self) -> f32 { if self.need > 0.0 { self.need } else { 1.0 } }
    /// How much more (or less) than plain need hunger asks, the body's state alone: making up a loss, or held back by
    /// what it carries (`RESTRAINT`). The pleasure of eating follows it (`life::relish`).
    pub fn drive(&self) -> f32 { self.appetite() / self.need_mult() }
    /// Take up the appetite reckoned for the coming day (`life::catch_up`, with wants just brought up to date).
    pub fn take_up(&mut self) { if self.next.0 > 0.0 { (self.appetite, self.need) = self.next; self.next = (0.0, 0.0); } }
}
use serde::{Deserialize, Serialize};

fn interp(t: &[(f32, f32)], x: f32) -> f32 {
    if x <= t[0].0 { return t[0].1; }
    for p in t.windows(2) { if x <= p[1].0 { return p[0].1 + (p[1].1 - p[0].1) * (x - p[0].0) / (p[1].0 - p[0].0); } }
    t[t.len() - 1].1
}
/// Hazard ratio by a table of (x, ratio): log-linear between its points (and on past the last), 1 below the first.
fn ratio(t: &[(f32, f32); 4], x: f32) -> f32 {
    if x <= t[0].0 { return 1.0; }
    let i = (1..4).find(|i| x <= t[*i].0).unwrap_or(3);
    let (a, b) = (t[i - 1], t[i]);
    (a.1.ln() + (b.1.ln() - a.1.ln()) * (x - a.0) / (b.0 - a.0)).exp()
}

/// Share of body mass a day's full need missed costs a body of this age.
pub fn waste_a_day(age: f32) -> f32 { interp(&NEED_A_KG, age.max(0.0)) / KCAL_A_KG }

/// The body's reserve, in points of sustenance: what it would take to make good what it has lost (negative or 0).
pub fn reserve(w: &World, p: PersonId) -> f32 {
    let Some(per) = w.get_person(p) else { return 0.0 };
    -per.body.wasted / waste_a_day(per.age_on(w.day())) * w.codex.want_fall[Want::Sustenance as usize]
}

/// Days of plain need the body could still give of itself before it could not live (`WASTED_LIMIT`): its distance
/// from death by want, in the units a larder's food is counted in (more for a body carrying a surplus).
pub fn days_left(w: &World, p: PersonId) -> f32 {
    let Some(per) = w.get_person(p) else { return 0.0 };
    ((WASTED_LIMIT - per.body.wasted) / waste_a_day(per.age_on(w.day()))).max(0.0)
}

/// Move a body's reserve by `points` of sustenance (positive makes good some of what it lost). For the futures'
/// probes.
pub fn add_reserve(w: &mut World, p: PersonId, points: f32) {
    let (fall, day) = (w.codex.want_fall[Want::Sustenance as usize].max(1e-3), w.day());
    let Some(per) = w.persons.get_mut(p.ix()) else { return };
    let d = points / fall * waste_a_day(per.age_on(day));
    per.body.wasted = (per.body.wasted - d).clamp(GAINED_GUARD, 1.0);
}

/// A mother's extra need today, in kcal: a pregnancy, or milk for her youngest by how far it is weaned.
fn mothering_kcal(w: &World, p: &Person) -> f32 {
    if p.sex != Sex::Female { return 0.0; }
    let (n, youngest) = super::family::living_children(w, p.id);
    if n == 0 { return 0.0; }
    let t = youngest - GESTATION_YEARS;
    if t < 0.0 { PREGNANCY_KCAL } else { MILK_KCAL * milk(t) }
}
/// Share of a child's food that is its mother's milk, by its age since birth.
fn milk(t: f32) -> f32 {
    if t < EXCLUSIVE_YEARS { 1.0 } else if t < WEANING_YEARS { 1.0 - (t - EXCLUSIVE_YEARS) / (WEANING_YEARS - EXCLUSIVE_YEARS) } else { 0.0 }
}

/// Energy availability (food less exercise, a day, per kg of lean mass) at which a woman's ovulation holds and
/// below which it is disrupted: luteinising-hormone pulses unaffected down to 30 kcal/kg, disrupted below it,
/// against 45 that balances need (Loucks & Thuma 2003, J Clin Endocrinol Metab 88:297). Read here as what the
/// body met against its plain need.
const EA_DISRUPTED: f32 = 30.0;
const EA_BALANCED: f32 = 45.0;

/// Can she conceive now: not carrying a child; not feeding her youngest by the breast alone; and not short of food
/// (ovarian function waits on energy availability: Ellison 2003; Valeggia & Ellison 2004, 2009; the threshold
/// `EA_DISRUPTED`). How long a mother
/// nurses before she conceives again follows from what milk costs her and what she can eat.
pub fn ovulating(w: &World, m: PersonId) -> bool {
    let Some(p) = w.get_person(m) else { return false };
    let (n, youngest) = super::family::living_children(w, m);
    if n > 0 {
        let t = youngest - GESTATION_YEARS;
        if t < EXCLUSIVE_YEARS { return false; }
    }
    let available = if p.body.day == 0 { 1.0 } else { p.body.available };
    available >= EA_DISRUPTED / EA_BALANCED && p.body.wasted < WASTED_LIMIT
}

/// Each morning, for everyone: how the day's eating left the body (what it drew that was met, against its plain
/// need), what that does to its reserve and, while young, to its growth; then how hungry it will be (making up a
/// deficit, and a mother's extra). Walks the people once, reading their wants without bringing them up to date.
pub(super) fn reckon(w: &mut World) {
    let (day, fall) = (w.day(), w.codex.want_fall[Want::Sustenance as usize].max(1e-3));
    let kcal_a_day = crate::codex::bands::KCAL_A_DAY;
    for i in 0..w.persons.len() {
        if !w.persons[i].present { continue; }
        let id = PersonId(i as u32);
        let mothering = mothering_kcal(w, &w.persons[i]);
        let (drew, unmet) = (crate::life::drawn(w, id), crate::life::unmet(w, id));
        let per = &mut w.persons[i];
        let age = per.age_on(day);
        let b = &mut per.body;
        if b.day != 0 && day > b.day {
            // Plain need over the stretch (what was drawn, less the making up); what of the draw was met. Met
            // beyond plain need is made up; plain need unmet is lost.
            let refeed = b.appetite() / b.need_mult();
            let drawn = drew - b.drew;
            let met = (drawn - (unmet - b.unmet_mark)).max(0.0);
            let plain = drawn / refeed.max(1e-3);
            let days = (met - plain) / fall;
            b.balance = days;
            b.available = if plain > 0.0 { met / plain } else { 1.0 };
            b.wasted = (b.wasted - days * waste_a_day(age)).clamp(GAINED_GUARD, 1.0);
            if age < 18.0 && b.wasted > 0.0 {
                // Growth falters with the body's want, and what is not grown is not made up.
                let rel = (interp(&HEIGHT, age + 0.05) - interp(&HEIGHT, age)) / 0.05 / interp(&HEIGHT, age).max(1.0);
                b.stunted += (b.wasted / WASTED_LIMIT).min(1.0) * rel * (day - b.day) as f32 / DAYS_PER_YEAR as f32;
            }
        }
        // Hunger: what the body spent (its activity against the measured day's, `PAL_MEASURED`) with a mother's
        // extra, making up a deficit at up to the refeeding ceiling, or held back by a surplus (`RESTRAINT`).
        let pal = if b.exert.1 > 0.0 { b.exert.0 / b.exert.1 } else { PAL_MEASURED };
        b.exert = (0.0, 0.0);
        let need = pal / PAL_MEASURED + mothering / kcal_a_day;
        let days = b.wasted / waste_a_day(age);
        let drive = if days >= 0.0 { (1.0 + days).min(REFEED_MAX) } else { 1.0 / (1.0 - RESTRAINT * days) };
        b.next = (need * drive, need);
        b.drew = drew;
        b.unmet_mark = unmet;
        b.day = day.max(1);
    }
}

/// Spent `slots` at an activity ratio of `par` (`PAR_*`).
pub fn exert(w: &mut World, p: PersonId, par: f32, slots: u32) {
    if let Some(per) = w.persons.get_mut(p.ix()) { per.body.exert.0 += par * slots as f32; per.body.exert.1 += slots as f32; }
}

/// The body's hazard ratios today: (want of food, cold), each a multiple of the hazard it would have well fed and
/// warm.
pub fn ratios(w: &World, p: PersonId) -> (f32, f32) {
    let Some(per) = w.get_person(p) else { return (1.0, 1.0) };
    let age = per.age_on(w.day());
    let b = &per.body;
    let mut food = if b.wasted >= WASTED_LIMIT { f32::INFINITY } else if b.wasted < 0.0 { ratio(&OVER_HR, -b.wasted) } else { ratio(&WASTING_HR, b.wasted) };
    if age < STUNTING_YEARS { food *= ratio(&STUNTING_HR, b.stunted / HEIGHT_CV); }
    let cold = (-w.season_def().map_or(0.0, |s| s.harshness)).max(0.0);
    let excess = if w.home_unit_of(per.household).is_some() {
        let q = crate::housing::home_quality(w, per.household).clamp(0.0, 1.0);
        EWM_POOR - (EWM_POOR - EWM_SOUND) * q
    } else {
        ROUGH_SMR[(per.sex == Sex::Female) as usize] - 1.0
    };
    (food, 1.0 + cold * excess)
}

/// Wellbeing's and the planner's sense of the body: how far it is from the limit (1 sound, 0 at death's door).
pub fn nourished(w: &World, p: PersonId) -> f32 { w.get_person(p).map_or(1.0, |x| (1.0 - x.body.wasted / WASTED_LIMIT).clamp(0.0, 1.0)) }
