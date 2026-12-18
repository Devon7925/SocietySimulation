//! Core data model. Everything the simulation knows lives in [`World`], which
//! is plain data: `Clone` (so the world can be forked for forecasts) and
//! serde-serialisable (saves, and the JSON API to the browser).
//!
//! Entities live in `Vec`s indexed by their id; ids are never reused. Dead
//! people, defunct firms and fallen buildings stay in place with a flag so
//! indices stay valid.
//!
//! What is particular to a world - its goods, crafts, buildings, pastimes -
//! is in `World::codex` and is referred to here only by id. Space is in
//! `space.rs`, firms and work in `firm.rs`; both are re-exported from here, so
//! `use crate::types::*` brings the whole model into scope. (The codex's
//! `Effect` is *not* re-exported, because `statute::Effect` is a different
//! thing: write `codex::Effect`.)
//!
//! Who may write what. Most fields have one owning module (named beside the
//! field); everyone else changes them through that module's functions. A few
//! things are shared by all and have a single door here on `World`:
//!
//!  * where a person is       - [`World::set_loc`] (keeps `World::here` true);
//!  * when a person next acts - [`World::wake_at`] (keeps the time wheel true);
//!  * who owns land and walls - [`World::set_parcel_owner`], [`World::set_building_owner`];
//!  * coin                    - [`World::transfer`] between purses, [`World::mint`] and
//!    [`World::sink`] for the few places coin enters or leaves the town.
use crate::rng::Rng;
use serde::{Deserialize, Serialize};

pub use crate::codex::{BuildingTypeId, Codex, FieldId, GoodId, HazardId, PracticeId, RecipeId, ResourceId, SeasonId, SkillId, Taste, TechId, Want, ALL_WANTS, N_WANT, TASTE_DIMS};
pub use crate::firm::*;
pub use crate::space::*;

// ------------------------------------------------------------------- time

/// One slot is 15 minutes of town time.
pub const SLOT_MINUTES: u32 = 15;
pub const SLOTS_PER_HOUR: u32 = 4;
pub const SLOTS_PER_DAY: u32 = 96;
pub const DAYS_PER_WEEK: u32 = 7;
/// A real year: 52 weeks, so that a week and the calendar keep step (four seasons of 91 days where a codex has four).
pub const DAYS_PER_YEAR: u32 = 364;
pub const ADULT_AGE: f32 = 16.0;
pub const ELDER_AGE: f32 = 60.0;
/// The age from which a child goes about on its own, minds the younger ones and runs errands: a custom of the
/// world, as `ADULT_AGE` is.
pub const ALONE_AGE: f32 = 12.0;
/// Under this age a child cannot be left without someone old enough to mind it: a fact of the body.
pub const SMALL_CHILD_AGE: f32 = 6.0;
/// The slot of day 0 at which a newly founded world's clock stands (06:00).
pub const FOUNDING_SLOT: u32 = 6 * SLOTS_PER_HOUR;

// -------------------------------------------------------------------- ids

macro_rules! id_type {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize, Default)]
        #[serde(transparent)]
        pub struct $name(pub u32);
        impl $name {
            #[inline]
            pub fn ix(self) -> usize { self.0 as usize }
        }
        impl crate::rng::Who for $name { fn who(&self) -> u64 { self.0 as u64 | crate::rng::kind_bits(stringify!($name)) } }
    };
}
pub(crate) use id_type;

id_type!(PersonId);
id_type!(HouseholdId);
id_type!(JurId);
id_type!(OfficeId);
id_type!(BodyId);
id_type!(StatuteId);
id_type!(BillId);
// An enforcement unit (`polity::Squad`). (v1 called this `UnitId`; in v2 a `UnitId` is a unit of a building.)
id_type!(SquadId);

// ------------------------------------------------------------ preferences

/// The base preferences and dispositions every person has, each in 0..=1.
///
/// This (with `Person::taste`) is the *only* place individual desires are
/// specified. Everything else a person wants - a job, an office, a law, a
/// revolt - is derived by asking what serves these, never assigned directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(usize)]
pub enum Pref {
    // What they want (weights on the parts of wellbeing).
    /// The body's needs met: food, rest, health, warmth, a roof, feeling safe.
    Comfort = 0,
    /// Company, amusement, intimacy and time of one's own.
    Leisure,
    /// How the people they are close to are faring (`life::wellbeing`'s closeness-weighted sum).
    Empathy,
    /// Not being commanded, forbidden, or watched.
    Autonomy,
    /// Custom and habit kept; the discomfort of upheaval.
    Continuity,
    /// Standing in the eyes of others, relative standing among them included.
    Esteem,
    /// Learning, novelty, understanding.
    Curiosity,
    /// Feeling one's life matters: rites kept, something greater belonged to.
    Meaning,
    // How they decide.
    /// Willingness to gamble on uncertain outcomes.
    Risk,
    /// Weight placed on the future relative to today.
    Patience,
    /// Pull toward doing what others do and what authority asks.
    Conformity,
    /// Willingness to work (inverse of the felt cost of labour).
    Diligence,
    /// Restraint with indulgences (what the codex marks as vice).
    Temperance,
    /// Appetite for company.
    Sociability,
    // Of the people they care for.
    /// The wish to have and raise children of one's own (each further child worth less).
    Children,
    /// How steeply their feeling for others falls off with closeness: high, only the closest few matter; low,
    /// everyone they know counts nearly alike.
    Closeness,
    /// How close a newborn child of theirs starts out to them (closeness then grows or fades as they live).
    Bond,
}
pub const N_PREFS: usize = 17;
pub const ALL_PREFS: [Pref; N_PREFS] = [
    Pref::Comfort, Pref::Leisure, Pref::Empathy, Pref::Autonomy, Pref::Continuity, Pref::Esteem, Pref::Curiosity, Pref::Meaning,
    Pref::Risk, Pref::Patience, Pref::Conformity, Pref::Diligence, Pref::Temperance, Pref::Sociability,
    Pref::Children, Pref::Closeness, Pref::Bond,
];
/// The first eight preferences are the weights on the eight parts of wellbeing.
pub const N_PARTS: usize = 8;
/// Parts of the old wellbeing that are gone, read by the decision families not yet rebuilt as the part each was
/// folded into (family and community into empathy, fairness into empathy, security's felt fear into comfort,
/// wealth's standing into esteem). Transitional: each goes when the last reader of it is ported.
#[allow(non_upper_case_globals)]
impl Pref {
    pub const Family: Pref = Pref::Empathy;
    pub const Community: Pref = Pref::Empathy;
    pub const Fairness: Pref = Pref::Empathy;
    pub const Security: Pref = Pref::Comfort;
    pub const Wealth: Pref = Pref::Esteem;
}
impl Pref {
    pub fn name(self) -> &'static str {
        ["comfort", "leisure", "empathy", "autonomy", "continuity", "esteem", "curiosity", "meaning", "risk", "patience", "conformity", "diligence", "temperance", "sociability", "children", "closeness", "bond"][self as usize]
    }
    pub fn from_name(s: &str) -> Option<Pref> { ALL_PREFS.iter().copied().find(|p| p.name() == s) }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(transparent)]
pub struct Prefs(pub [f32; N_PREFS]);
impl Default for Prefs {
    fn default() -> Self { Prefs([0.5; N_PREFS]) }
}
impl std::ops::Index<Pref> for Prefs {
    type Output = f32;
    #[inline]
    fn index(&self, p: Pref) -> &f32 { &self.0[p as usize] }
}
impl std::ops::IndexMut<Pref> for Prefs {
    #[inline]
    fn index_mut(&mut self, p: Pref) -> &mut f32 { &mut self.0[p as usize] }
}

/// How a person weighs the terms within the comfort and leisure parts (each set sums to one). Comfort's terms are
/// drawn around what people are seen to give each (`COMFORT_MEANS`), as spread as households are seen to differ
/// (`COMFORT_SPREAD`); leisure's, with nothing measured, with every weighing equally likely (a flat Dirichlet).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Within {
    /// Food, rest, health, warmth, a roof, feeling safe.
    pub comfort: [f32; 6],
    /// Company, amusement, intimacy, hours of one's own.
    pub leisure: [f32; 4],
    /// The share of the leisure part that is the pleasure of eating, apart from the relief of hunger (`relish`).
    #[serde(default = "relish_mean")]
    pub relish: f32,
}
/// The pleasure of eating, as a share of the leisure part: on average one term beside its four others (eating ranks
/// among the day's most enjoyed activities with company and relaxing, Kahneman et al. 2004; no measure puts it
/// above or below them), spread across people as much as the Enjoyment of Food scale is (mean 4.00, SD 0.74 on
/// 1..5, so an SD of a quarter of the mean once 1 is taken as none: Hunot et al. 2016).
pub const RELISH_MEAN: f32 = 0.2;
pub const RELISH_CV: f32 = 0.74 / 3.0;
fn relish_mean() -> f32 { RELISH_MEAN }
/// The mean weights of comfort's terms: the shares of a poor household's full day (its earnings and its hours) that
/// go to each, as a Cobb-Douglas reading of it. Food two thirds of spending (56-78%, Banerjee & Duflo 2007),
/// health a twentieth, fuel, light and clothing a tenth, housing a twentieth, of about eight hours' earnings; sleep
/// about 6.4 hours (5.7-7.1 among Hadza, San and Tsimane, Yetish et al. 2015). Safety has no measure of its own
/// and keeps the flat mean (a sixth); the five measured share the rest in their ratios. See the design notes, 14.
pub const COMFORT_MEANS: [f32; 6] = [0.3283, 0.4040, 0.0253, 0.0505, 0.0253, 0.1667];
/// The Dirichlet concentration that gives the food share the spread seen between poor households (an SD of about
/// 0.11 around 0.65: Deaton 1997).
pub const COMFORT_SPREAD: f32 = 18.0;
impl Default for Within {
    fn default() -> Self { Within { comfort: COMFORT_MEANS, leisure: [0.25; 4], relish: RELISH_MEAN } }
}
impl Within {
    pub fn draw(rng: &mut crate::rng::Rng) -> Within {
        /// A gamma draw of shape `a` (scale 1): Marsaglia and Tsang, boosted below shape 1.
        fn gamma(rng: &mut crate::rng::Rng, a: f32) -> f32 {
            if a < 1.0 { return gamma(rng, a + 1.0) * rng.f32().max(1e-12).powf(1.0 / a); }
            let d = a - 1.0 / 3.0;
            let c = 1.0 / (9.0 * d).sqrt();
            for _ in 0..64 {
                let x = rng.gauss(0.0, 1.0);
                let v = (1.0 + c * x).powi(3);
                if v <= 0.0 { continue; }
                let u = rng.f32().max(1e-12);
                if u.ln() < 0.5 * x * x + d - d * v + d * v.ln() { return d * v; }
            }
            d
        }
        fn dirichlet<const N: usize>(rng: &mut crate::rng::Rng, alpha: [f32; N]) -> [f32; N] {
            let mut x = [0.0f32; N];
            for (v, a) in x.iter_mut().zip(alpha) { *v = gamma(rng, a.max(1e-3)); }
            let s: f32 = x.iter().sum();
            for v in x.iter_mut() { *v /= s.max(1e-9); }
            x
        }
        let comfort = dirichlet(rng, COMFORT_MEANS.map(|m| m * COMFORT_SPREAD));
        let leisure = dirichlet(rng, [1.0; 4]);
        let relish = (RELISH_MEAN * (1.0 + RELISH_CV * rng.gauss(0.0, 1.0))).clamp(0.0, 1.0);
        Within { comfort, leisure, relish }
    }
}

/// A person's wellbeing, component by component. Components are roughly in
/// -1..=1 (0 = neutral). `own` is the self-regarding part (what others'
/// altruism looks at); `total` is the full weighted sum the person maximises.
/// Maintained by `life`; see docs/DESIGN-v1.md for the definitions of the parts.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Wellbeing {
    /// Smoothed components, indexed like the first `N_PARTS` preferences.
    pub parts: [f32; N_PARTS],
    pub own: f32,
    pub total: f32,
}

/// Things that happened to a person today that bear on their wellbeing.
/// Any module may add to these; `life::end_of_day` folds them into
/// [`Wellbeing`] and clears them.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Felt {
    /// Coin-equivalent value of things they wanted to do and did not because a rule forbade it, or were made to do.
    pub constrained: f32,
    /// How much they were watched, searched, checked or informed on (events, weighted by intrusiveness).
    pub watched: f32,
    /// Harm suffered from crime (coin-equivalent) today.
    pub victimized: f32,
    /// Punishment suffered (coin-equivalent, jail days valued at daily income).
    pub punished: f32,
    /// Disorder witnessed: crimes, riots, brawls seen.
    pub disorder: f32,
    /// Coin-equivalent of being treated worse than others by a rule that singles out their group.
    pub slighted: f32,
    /// Respect received (holding office, being deferred to, winning a vote).
    pub honored: f32,
    // public:
    /// Harm suffered today from a hazard - goods spoiled or carried off, coin taken, a home ruined, days sick -
    /// coin-equivalent (written by `public` when a strike falls on them).
    #[serde(default)]
    pub stricken: f32,
    /// What they learned today: lessons taken, ways tried for the first time (a count).
    #[serde(default)]
    pub learned: f32,
    /// Rites kept today (a count).
    #[serde(default)]
    pub rites: f32,
    /// Lain with their partner today (her day's chance of conceiving is taken once).
    #[serde(default)]
    pub lain: f32,
    /// The pleasure of today's eating, in servings as they relished them (`life::relish`).
    #[serde(default)]
    pub relished: f32,
    /// The food they last ate today (its good's index + 1; 0 none yet) and the servings of it eaten so far today.
    #[serde(default)]
    pub ate_last: (u32, f32),
}

// ----------------------------------------------------------------- people

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sex { Female, Male }

/// What a person is doing right now. `Person::doing` holds the human-readable line.
///
/// The variants are kinds of activity, never particular pastimes: a meal, a
/// night's sleep taken as a practice, an evening's amusement, a rite and a
/// lesson are all `Practice(id)`, and the codex says which.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Activity {
    #[default]
    Idle,
    Travel,
    /// Asleep where there is no practice to name (sleeping rough, dozing in a cell). Ordinary sleep is a practice.
    Sleep,
    Practice(PracticeId),
    /// At one of their engagements: the index into `Person::jobs`.
    Work(u8),
    Gig(GigId),
    Shop,
    /// Looking for work or for lodging.
    Seek,
    Patrol,
    Attend,
    Vote,
    Protest,
    Rebel,
    Campaign,
    Corvee,
    Jailed,
    /// Taking what is not theirs, or some other act the law will want a word about.
    Crime,
    Leaving,
    /// Working a recipe for their own household, at home or on the land (`life::tend`).
    Tend,
}
/// Names of the activity codes, in code order (the client's legend; see [`Activity::code`]).
pub const ACTIVITY_NAMES: [&str; 19] = ["idle", "travel", "sleep", "practice", "work", "gig", "shop", "seek", "patrol", "attend", "vote", "protest", "rebel", "campaign", "corvee", "jailed", "crime", "leaving", "tend"];
impl Activity {
    /// A small number for the kind of activity (index into [`ACTIVITY_NAMES`]), for flat arrays sent to the client.
    pub fn code(self) -> u8 {
        match self {
            Activity::Idle => 0, Activity::Travel => 1, Activity::Sleep => 2, Activity::Practice(_) => 3, Activity::Work(_) => 4, Activity::Gig(_) => 5, Activity::Shop => 6, Activity::Seek => 7,
            Activity::Patrol => 8, Activity::Attend => 9, Activity::Vote => 10, Activity::Protest => 11, Activity::Rebel => 12, Activity::Campaign => 13, Activity::Corvee => 14, Activity::Jailed => 15,
            Activity::Crime => 16, Activity::Leaving => 17, Activity::Tend => 18,
        }
    }
    pub fn name(self) -> &'static str { ACTIVITY_NAMES[self.code() as usize] }
}

/// A walk in progress. While travelling, `Person::loc` is the street place of
/// the destination's district (`World::street_of`), so "who is in this
/// building" stays truthful.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Travel {
    pub from: PlaceId,
    pub to: PlaceId,
    pub depart: u32,
    pub arrive: u32,
}

/// What to begin on arriving somewhere.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Plan {
    pub activity: Activity,
    /// Slots the activity will last.
    pub slots: u32,
    pub doing: String,
    /// Free-form payload for the planner (a firm id, a friend id, a good...).
    #[serde(default)]
    pub arg: i64,
}

/// Something at work on a person for a while: a draught, a sickness, a rite's
/// afterglow, the world's stranger weather. `life` adds and expires these
/// (`life::dose`); anyone may read them through the `Person` methods below.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dose {
    pub effect: crate::codex::Effect,
    /// Absolute slot at which it wears off.
    pub until: u32,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Income {
    // Received so far today, before tax, by kind. Written only by `law::pay_income`; cleared nightly by `stats`.
    pub wage: f32,
    pub profit: f32,
    pub rent: f32,
    pub interest: f32,
    pub transfer: f32,
    pub other: f32,
    /// Taxes paid today.
    pub tax: f32,
    /// Smoothed total gross income per day.
    pub avg: f32,
    /// Smoothed income per day not earned by labour (rent, profit, interest, transfers).
    pub unearned_avg: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IncomeKind { Wage, Profit, Rent, Interest, Transfer, Other }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiaryEntry {
    pub slot: u32,
    pub text: String,
    /// work | money | crime | law | politics | hardship | kindness | leisure | health | home | grief | family
    pub kind: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Friend {
    pub id: PersonId,
    /// 0..=1
    pub affinity: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Person {
    pub id: PersonId,
    pub name: String,
    pub surname: String,
    pub sex: Sex,
    /// May be negative for people born before the game began.
    pub birth_day: i32,
    pub alive: bool,
    /// False once they have died or been exiled. (Owner: `demography`.)
    pub present: bool,
    /// (Owner: `demography`.)
    pub household: HouseholdId,

    /// Heritable values behind the preferences (never observable in-world).
    pub genes: Prefs,
    /// Expressed base preferences: genes shaped by upbringing, lessons and peers. (Owner: `demography`.)
    pub prefs: Prefs,
    /// How they weigh the terms within comfort and leisure.
    #[serde(default)]
    pub within: Within,
    /// The body's state: reserve, growth, appetite (`demography::body`).
    #[serde(default)]
    pub body: crate::demography::body::Body,
    /// The corner of flavour space they like best: partly inherited, partly picked up at home. (Owner: `demography`.)
    #[serde(default)]
    pub taste: Taste,

    /// The eight material wants, each 0..=100 (100 = sated), as they stood at slot `wants_at`. They fall at the
    /// want's rate and are raised by practices; nobody keeps them current slot by slot. To read one as of now use
    /// `life::want_now`; `life::catch_up` writes them forward. `wants[Want::Health]` at 0 is death's door. (Owner: `life`.)
    pub wants: [f32; N_WANT],
    pub wants_at: u32,
    /// 0..=1 book-learning: how far they can follow a forecast or a ledger. (Owner: `life`, through `life::learn`.)
    pub education: f32,
    /// Mastery 0..=1 of each craft they have any of. Common labour is implicit at 1: use `World::skill_of`.
    /// Learned by doing and by lessons. (Owner: `life`, through `life::learn`.)
    #[serde(default)]
    pub skills: Vec<(SkillId, f32)>,
    /// Their engagements: all the work they are at present bound to. Nobody is of a trade; they are someone whose
    /// engagements at present are these. (Owner: `economy`: `engage`, `leave_engagement`. `Firm::staff` mirrors it.)
    #[serde(default)]
    pub jobs: Vec<Engagement>,
    /// (Owner: `life`.)
    #[serde(default)]
    pub doses: Vec<Dose>,

    /// Where they are. Never write this directly: `World::set_loc`.
    pub loc: PlaceId,
    /// What they are doing, and the absolute slot at which it ends and they choose again. (Owner: `life`; `until` is
    /// written only through `World::wake_at`, which also files them on the time wheel.)
    pub activity: Activity,
    pub until: u32,
    pub doing: String,
    pub thought: String,
    pub travel: Option<Travel>,
    pub next: Option<Plan>,

    // Kin. (Owner: `demography`.)
    pub spouse: Option<PersonId>,
    pub mother: Option<PersonId>,
    pub father: Option<PersonId>,
    pub children: Vec<PersonId>,
    /// (Owner: `life`; `demography` seeds it for newcomers.)
    pub friends: Vec<Friend>,

    /// Bitset over `World::status_names` (legal statuses defined by statutes). (Owner: `law::set_status`.)
    pub statuses: u64,
    /// (Owner: `enforce`.)
    pub convictions: u32,
    /// Absolute slot of release, if in jail. (Owner: `enforce`.)
    pub jailed_until: Option<u32>,
    pub sterile: bool,
    pub immigrant: bool,

    /// (Owner: `law::pay_income` writes the day's sums; `stats` folds and clears them nightly.)
    pub income: Income,
    pub felt: Felt,
    /// (Owner: `life`.)
    pub wellbeing: Wellbeing,
    /// 0..=1: how far they regard the government as rightful. (Owner: `life`.)
    pub trust: f32,
    /// Their view of each live statute or pending bill, -1..=1. (Owner: `life`.)
    pub opinions: Vec<(StatuteId, f32)>,
    pub diary: Vec<DiaryEntry>,
    /// Recent occasions on which they did, or wanted to do, something (newest last, capped). (Owner: `law::attempt`.)
    #[serde(default)]
    pub wishes: Vec<crate::statute::Wish>,
    /// Official test results on record: (index into `World::assessment_names`, score 0..=1, day taken). (Owner: `law`.)
    #[serde(default)]
    pub scores: Vec<(u16, f32, i32)>,

    /// Per-module state. Each struct is owned by the named module.
    #[serde(default)]
    pub mind: crate::life::Mind,
    #[serde(default)]
    pub fiscal: crate::law::FiscalState,
    #[serde(default)]
    pub civic: crate::gov::Civic,
    #[serde(default)]
    pub legal: crate::enforce::LegalState,
    #[serde(default)]
    pub work: crate::economy::WorkState,
    /// What they remember of how others kept their promises and gave, and how they stand in their circle. (Owner:
    /// `agree`.)
    #[serde(default)]
    pub memory: crate::agree::Memory,
}

impl Person {
    /// A newborn-blank person; callers fill in what they know. Wants start comfortably met.
    pub fn new(id: PersonId, name: &str, surname: &str, sex: Sex, birth_day: i32, household: HouseholdId, loc: PlaceId) -> Person {
        Person {
            id, name: name.to_string(), surname: surname.to_string(), sex, birth_day, alive: true, present: true, household,
            genes: Prefs::default(), prefs: Prefs::default(), within: Within::default(), body: Default::default(), taste: [0.0; TASTE_DIMS],
            wants: [75.0; N_WANT], wants_at: 0, education: 0.0, skills: Vec::new(), jobs: Vec::new(), doses: Vec::new(),
            loc, activity: Activity::Idle, until: 0, doing: String::new(), thought: String::new(), travel: None, next: None,
            spouse: None, mother: None, father: None, children: Vec::new(), friends: Vec::new(),
            statuses: 0, convictions: 0, jailed_until: None, sterile: false, immigrant: false,
            income: Income::default(), felt: Felt::default(), wellbeing: Wellbeing::default(), trust: 0.5, opinions: Vec::new(), diary: Vec::new(), wishes: Vec::new(), scores: Vec::new(),
            mind: Default::default(), fiscal: Default::default(), civic: Default::default(), legal: Default::default(), work: Default::default(), memory: Default::default(),
        }
    }
    pub fn full_name(&self) -> String { format!("{} {}", self.name, self.surname) }
    pub fn age_on(&self, day: i32) -> f32 { (day - self.birth_day) as f32 / DAYS_PER_YEAR as f32 }
    pub fn has_status(&self, ix: usize) -> bool { ix < 64 && self.statuses & (1u64 << ix) != 0 }
    pub fn set_status(&mut self, ix: usize, on: bool) {
        if ix < 64 { if on { self.statuses |= 1u64 << ix } else { self.statuses &= !(1u64 << ix) } }
    }
    pub fn opinion(&self, s: StatuteId) -> Option<f32> { self.opinions.iter().find(|(id, _)| *id == s).map(|(_, v)| *v) }
    pub fn set_opinion(&mut self, s: StatuteId, v: f32) {
        match self.opinions.iter_mut().find(|(id, _)| *id == s) { Some(e) => e.1 = v, None => self.opinions.push((s, v)) }
    }
    /// Their recorded score on an assessment, if they have sat it.
    pub fn score(&self, ix: usize) -> Option<f32> { self.scores.iter().find(|(i, _, _)| *i as usize == ix).map(|(_, v, _)| *v) }
    pub fn affinity(&self, other: PersonId) -> f32 { self.friends.iter().find(|f| f.id == other).map(|f| f.affinity).unwrap_or(0.0) }
    pub fn befriend(&mut self, other: PersonId, delta: f32) {
        match self.friends.iter_mut().find(|f| f.id == other) {
            Some(f) => f.affinity = (f.affinity + delta).clamp(0.0, 1.0),
            None => self.friends.push(Friend { id: other, affinity: delta.clamp(0.0, 1.0) }),
        }
    }
    /// Mastery of a craft as recorded (0 if none). Does not know which craft is common labour: prefer `World::skill_of`.
    pub fn mastery(&self, s: SkillId) -> f32 { self.skills.iter().find(|(k, _)| *k == s).map(|(_, v)| *v).unwrap_or(0.0) }
    /// Their engagement with a firm, if any (the first, should they hold two there in different crafts).
    pub fn job_at(&self, f: FirmId) -> Option<&Engagement> { self.jobs.iter().find(|e| e.firm == f) }
    pub fn works_for(&self, f: FirmId) -> bool { self.jobs.iter().any(|e| e.firm == f) }
    /// The engagement that pays them most by the week: what "their job" means where one must be named.
    pub fn main_job(&self) -> Option<&Engagement> {
        self.jobs.iter().max_by(|a, b| (a.wage * a.terms.hours_per_week()).partial_cmp(&(b.wage * b.terms.hours_per_week())).unwrap_or(std::cmp::Ordering::Equal))
    }
    /// Hours a week their standing and seasonal engagements bind them to.
    pub fn hours_per_week(&self) -> f32 { self.jobs.iter().map(|e| e.terms.hours_per_week()).sum() }

    // ---- doses: the product of every unexpired dose of one kind (1.0 when there is none).
    // Each loops over `doses`, which is short (bounded by `life::dose`'s cap).
    fn dose_product(&self, slot: u32, f: impl Fn(&crate::codex::Effect) -> Option<f32>) -> f32 {
        self.doses.iter().filter(|d| d.until > slot).filter_map(|d| f(&d.effect)).product()
    }
    /// How fast a want falls for them just now, as a multiple of its usual rate.
    /// How fast a want returns against its plain rate: doses, and for hunger the body's appetite (making up a
    /// deficit, a mother's extra).
    pub fn want_rate(&self, want: Want, slot: u32) -> f32 {
        let r = self.dose_product(slot, |e| match e { crate::codex::Effect::WantRate { want: w, factor, .. } if *w == want => Some(*factor), _ => None });
        if want == Want::Sustenance { r * self.body.appetite() } else { r }
    }
    pub fn vigour(&self, slot: u32) -> f32 { self.dose_product(slot, |e| match e { crate::codex::Effect::Vigour { factor, .. } => Some(*factor), _ => None }) }
    pub fn aptitude(&self, slot: u32) -> f32 { self.dose_product(slot, |e| match e { crate::codex::Effect::Aptitude { factor, .. } => Some(*factor), _ => None }) }
    pub fn pace(&self, slot: u32) -> f32 { self.dose_product(slot, |e| match e { crate::codex::Effect::Pace { factor, .. } => Some(*factor), _ => None }) }
    pub fn might(&self, slot: u32) -> f32 { self.dose_product(slot, |e| match e { crate::codex::Effect::Might { factor, .. } => Some(*factor), _ => None }) }
    pub fn mortality(&self, slot: u32) -> f32 { self.dose_product(slot, |e| match e { crate::codex::Effect::Mortality { factor, .. } => Some(*factor), _ => None }) }
    pub fn fertility(&self, slot: u32) -> f32 { self.dose_product(slot, |e| match e { crate::codex::Effect::Fertility { factor, .. } => Some(*factor), _ => None }) }
    pub fn foresight(&self, slot: u32) -> f32 { self.dose_product(slot, |e| match e { crate::codex::Effect::Foresight { factor, .. } => Some(*factor), _ => None }) }
}

// ------------------------------------------------------------- households

/// How a household is housed. A state, not a fact: it changes when it suits
/// them or when it is forced on them. (Owner: `housing`.)
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "housing")]
pub enum Housing {
    /// A dwelling they own or lease: the unit's `tenure` says which (`Held` by an owner who is this household, or a `Lease` to it).
    Unit { unit: UnitId },
    /// Staying with another household for as long as the hosts will have them.
    Guest { host: HouseholdId, since: i32 },
    /// A room taken by the night.
    Nightly { unit: UnitId },
    /// Sleeping rough.
    #[default]
    Rough,
}
impl Housing {
    pub fn name(self) -> &'static str { match self { Housing::Unit { .. } => "unit", Housing::Guest { .. } => "guest", Housing::Nightly { .. } => "nightly", Housing::Rough => "rough" } }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Household {
    pub id: HouseholdId,
    pub name: String,
    /// (Owner: `demography`.)
    pub members: Vec<PersonId>,
    /// The common purse. Individuals earn; the household holds and spends. Moved only by `World::transfer` and the money doors built on it.
    pub money: f32,
    /// Stocks of each good, indexed by `GoodId` (always `codex.n_goods()` long; services stay 0). (Owner: `economy`:
    /// `give_stock`, `take_stock`, and its own buying, perishing and wear.)
    pub stock: Vec<f32>,
    /// (Owner: `housing`.)
    pub housing: Housing,
    /// What it has on deposit, by bank: a claim on that bank's till, not coin. Mirrors `Bank::deposits`. (Owner: `economy`.)
    #[serde(default)]
    pub deposits: Vec<(FirmId, f32)>,
    /// Loans it owes or is owed (`World::loans`). (Owner: `economy`.)
    #[serde(default)]
    pub loans: Vec<LoanId>,
    /// Land and buildings it owns. Kept true by `World::set_parcel_owner` / `set_building_owner`; never write it directly.
    #[serde(default)]
    pub holdings: Holdings,
    /// Firms it holds shares in. Mirrors `Firm::shares`. (Owner: `economy`: `found_firm`, `set_owners`, `close_firm`.)
    #[serde(default)]
    pub firms: Vec<FirmId>,
    /// Money plus deposits plus property value less debts (refreshed daily by `stats`).
    pub wealth: f32,
    /// 1 = richest household (refreshed daily).
    pub wealth_rank: u32,
    /// 0 = poorest, 100 = richest (refreshed daily).
    pub wealth_pct: f32,
    #[serde(default)]
    pub econ: crate::economy::HouseholdExt,
    #[serde(default)]
    pub home: crate::housing::HouseholdExt,
    /// What the house believes of prices, from its own dealings (`npu::Belief`).
    #[serde(default)]
    pub belief: crate::npu::Belief,
    /// Units of each good the house has drawn from its stock, ever (eaten, used up, given or taken): what `npu`
    /// reads its drawdown from.
    #[serde(default)]
    pub used: Vec<f32>,
}
impl Household {
    pub fn new(id: HouseholdId, name: &str, n_goods: usize) -> Household {
        Household { id, name: name.to_string(), members: Vec::new(), money: 0.0, stock: vec![0.0; n_goods], housing: Housing::Rough, deposits: Vec::new(), loans: Vec::new(), holdings: Holdings::default(), firms: Vec::new(), wealth: 0.0, wealth_rank: 0, wealth_pct: 50.0, econ: Default::default(), home: Default::default(), belief: Default::default(), used: Vec::new() }
    }
    pub fn has(&self, g: GoodId) -> f32 { self.stock.get(g.ix()).copied().unwrap_or(0.0) }
    pub fn deposited(&self) -> f32 { self.deposits.iter().map(|(_, v)| *v).sum() }
}

// --------------------------------------------------------- world settings

/// How people form a view of something they have not lived through.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "mode")]
pub enum ForecastMode {
    /// Fork the world, apply the change, run it forward and compare wellbeing.
    Fork { horizon_days: u32, samples: u32 },
    /// No foresight: people judge only by how changes have treated them so far,
    /// and judge proposals by their most direct, first-order effect on them.
    Experience,
    /// Fork, but each person trusts the forecast only as far as their education
    /// lets them follow it, leaning on experience for the rest.
    Blend { horizon_days: u32, samples: u32 },
    /// Fork and run everyone, but compare only this share of households; the rest take the plain first-order
    /// reading of the change plus what the compared found it to do beyond that, on average.
    Sampled { horizon_days: u32, samples: u32, share: f32 },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Share of a child's preferences set by inheritance (the rest by upbringing, lessons, peers and chance).
    pub heritability: f32,
    /// How townspeople and the player foresee a change. By default a blend over 14 days: as close to a 21-day run
    /// as two 21-day runs of other luck are to each other many times over, for two thirds of the cost (`run fcast`).
    pub forecast: ForecastMode,
    /// Spread of individual error in reading a forecast (shrinks with education).
    pub forecast_noise: f32,
    /// Whether townspeople in office draft their own bills.
    pub npc_legislation: bool,
    pub immigration: bool,
    /// How many people the founding town is to have (worldgen sizes the map and the founding plan to it).
    pub population: u32,
    /// How large and how strange a world the codex generator is asked for.
    pub gen: crate::codex::gen::GenOptions,
    /// How the townspeople look ahead to learn what things are worth to them (`npu`): the futures run, how far,
    /// how often, and how many are probed. The only numbers the valuation of anything rests on besides the world's
    /// own facts and each person's preferences.
    pub foresight: crate::npu::Foresight,
}
impl Default for Settings {
    fn default() -> Self {
        Settings { heritability: 0.5, forecast: ForecastMode::Blend { horizon_days: 14, samples: 1 }, forecast_noise: 0.35, npc_legislation: true, immigration: true, population: 2000, gen: Default::default(), foresight: Default::default() }
    }
}

// ------------------------------------------------------------------- stats

/// Households by how they are housed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HousingCount {
    pub owned: u32,
    pub leased: u32,
    pub guest: u32,
    pub nightly: u32,
    pub rough: u32,
}

/// Town-wide aggregates, refreshed each day by `stats` (see there for when each
/// part is current). Per-good and per-skill vectors are indexed by `GoodId` /
/// `SkillId` and are always as long as the codex's lists.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Stats {
    pub day: i32,
    pub population: u32,
    pub adults: u32,
    pub households: u32,
    pub mean_wellbeing: f32,
    /// Mean trust in the government, 0..=1.
    pub trust: f32,

    /// Coins per HOUR: the median over all engagements that are not an owner's own.
    pub median_wage: f32,
    /// Coins per day.
    pub median_income: f32,
    pub median_wealth: f32,
    /// Coins per day, over leased dwellings.
    pub median_rent: f32,
    /// What a day's ordinary living costs one adult (from `life::cost_of_living`).
    pub cost_of_living: f32,
    pub gini: f32,

    // Work, by engagements.
    /// Adults of working age with at least one engagement / with none / all engagements held.
    pub engaged: u32,
    pub idle: u32,
    pub engagements: u32,
    /// `idle` as a share of adults of working age.
    pub unemployment: f32,
    /// Mean hours a week that adults of working age are engaged for.
    pub hours_week: f32,
    /// Median hourly wage by craft (0 where nobody is engaged in it).
    pub wage: Vec<f32>,

    // Markets, per good.
    /// What a unit lately sold for: the mean of sellers' posted prices weighted by what each sold yesterday
    /// (unweighted if none sold; the codex's base price until anyone posts one).
    pub price: Vec<f32>,
    /// Units sold in town yesterday.
    pub sold: Vec<f32>,
    /// How concentrated yesterday's sales were among sellers: the sum of squared shares (1 = one seller, near 0 = many; 0 if none sold).
    /// A measure, never an input: nothing in the simulation reads it to decide anything.
    pub concentration: Vec<f32>,

    // Housing.
    pub housing: HousingCount,
    pub vacant_dwellings: u32,
    pub firms: u32,

    // The public purse (all jurisdictions together, except `treasury`, which is the town's own).
    pub treasury: f32,
    pub revenue: f32,
    pub spending: f32,
    /// Coins the law owed people that day and the treasury could not pay (see `law::fiscal::disburse`).
    pub shortfall: f32,

    // Order.
    pub offences: u32,
    pub punished: u32,
    pub bribes: u32,
    pub thefts: u32,
    pub protesters: u32,
    pub enforcers: u32,

    // People coming and going.
    pub births: u32,
    pub deaths: u32,
    pub arrivals: u32,
    pub departures: u32,

    // Money.
    /// All coin in purses, tills and treasuries.
    pub money_supply: f32,
    /// Claims on banks, and loans outstanding (neither is coin).
    pub deposits: f32,
    pub lent: f32,

    pub techs_known: u32,
    /// Mean of each expressed preference across living adults, and of each want's level across everyone.
    pub pref_mean: [f32; N_PREFS],
    pub want_mean: [f32; N_WANT],
    // economy:
    /// Per good: firms that sold any yesterday, and the mark-up of what it sold for over what it cost those who
    /// made it (weighted by sales; 0 where unknown). Per craft: firms employing hands in it. Measures, never
    /// inputs: nothing in the simulation reads them to decide anything.
    #[serde(default)]
    pub sellers: Vec<u32>,
    #[serde(default)]
    pub markup: Vec<f32>,
    #[serde(default)]
    pub employers: Vec<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChronicleEntry {
    pub slot: u32,
    /// law | politics | economy | crime | people | research | unrest | hazard | land
    pub kind: String,
    pub text: String,
    #[serde(default)]
    pub persons: Vec<PersonId>,
    #[serde(default)]
    pub statute: Option<StatuteId>,
}

// ------------------------------------------------------------------- wheel

/// The time wheel: who is to be woken at which slot (design principle 9).
///
/// Nobody is visited between the end of one activity and the end of the next.
/// When a person's activity is set to end at slot `s` they are filed under
/// `s`; each slot the engine takes that slot's people and no others.
///
/// Entries are never removed when plans change: a person re-filed for another
/// slot simply has a stale entry left behind, and the engine ignores anyone
/// it wakes whose `Person::until` is still in the future. Use
/// [`World::wake_at`] rather than this directly, so `until` and the wheel
/// agree.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Wheel {
    /// The next slot not yet taken.
    now: u32,
    /// `ring[s % SPAN]`: those due at slot `s`, for `now <= s < now + SPAN`.
    ring: Vec<Vec<PersonId>>,
    /// Those due further off than the ring reaches (long sentences, long absences), re-filed as the ring comes round.
    far: Vec<(u32, PersonId)>,
}
impl Wheel {
    /// Slots the ring covers (about two and a half days).
    pub const SPAN: u32 = 256;
    pub fn new(now: u32) -> Wheel { Wheel { now, ring: vec![Vec::new(); Self::SPAN as usize], far: Vec::new() } }
    /// File `p` to be woken at `slot`. A slot already past means the very next one taken.
    pub fn schedule(&mut self, p: PersonId, slot: u32) {
        let slot = slot.max(self.now);
        if slot - self.now < Self::SPAN { self.ring[(slot % Self::SPAN) as usize].push(p); } else { self.far.push((slot, p)); }
    }
    /// Everyone filed for `slot` or earlier and not yet taken, in id order, each once.
    /// Cost: the number taken, plus (once every `SPAN` slots) the length of the far list.
    pub fn take_due(&mut self, slot: u32) -> Vec<PersonId> {
        let mut out = Vec::new();
        while self.now <= slot {
            let s = self.now;
            if s.is_multiple_of(Self::SPAN) && !self.far.is_empty() {
                // The ring has come round: everything within its new reach is brought in from the far list.
                let mut i = 0;
                while i < self.far.len() {
                    if self.far[i].0 < s + Self::SPAN { let (at, p) = self.far.swap_remove(i); self.ring[(at.max(s) % Self::SPAN) as usize].push(p); } else { i += 1; }
                }
            }
            out.append(&mut self.ring[(s % Self::SPAN) as usize]);
            self.now = s + 1;
        }
        out.sort_unstable();
        out.dedup();
        out
    }
    /// How many entries (stale ones included) are waiting.
    pub fn len(&self) -> usize { self.ring.iter().map(|b| b.len()).sum::<usize>() + self.far.len() }
    pub fn is_empty(&self) -> bool { self.len() == 0 }
    /// Is `p` filed for exactly `slot`? (For tests and invariants; scans one bucket or the far list.)
    pub fn is_filed(&self, p: PersonId, slot: u32) -> bool {
        if slot < self.now { return false; }
        // integration: one filed far off stays on the far list until the ring next comes round, even once its slot is
        // within the ring's reach.
        (slot - self.now < Self::SPAN && self.ring[(slot % Self::SPAN) as usize].contains(&p)) || self.far.contains(&(slot, p))
    }
}
impl Default for Wheel {
    fn default() -> Self { Wheel::new(0) }
}

// ------------------------------------------------------------------- coin

/// The doors through which coin enters or leaves the town. Everything else only moves it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Door {
    /// The outside traders (`economy`).
    Trade,
    /// What migrants carry in and out at the gates (`demography`).
    Gate,
    /// `Clause::Mint` (`law`).
    Mint,
    /// Coin lost for good with nobody the richer: taken by an incursion, burnt with a building (`public`).
    Loss,
}

/// Diagnostic tally of coin moved, for tools only (`run --show money`): off unless turned on, never read by the
/// simulation. Each movement is keyed by `tag` if one is set (what `law::pay_income` pays, what a household
/// buys) or else by the source line that moved it, with the classes of payer and payee (`World::ledger_class`;
/// 4 is outside the town).
#[derive(Clone, Debug, Default)]
pub struct Ledger { pub on: bool, pub tag: &'static str, pub rows: std::collections::BTreeMap<(String, u8, u8), f64> }

/// Running totals of coin that has entered and left the town since the founding. With these,
/// `World::coin()` at any moment equals the founding coin plus `Flows::net()`: the conservation test.
/// The totals are kept in f64 (a run of a year moves millions of coins through each door, far past what an f32
/// total can count to the coin).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Flows {
    pub trade_in: f64,
    pub trade_out: f64,
    pub gate_in: f64,
    pub gate_out: f64,
    pub minted: f64,
    pub lost: f64,
    // integration:
    /// What purses gained (+) or lost (-) to rounding: they are kept in f32, so a coin moved from a large purse
    /// to a small one does not always come to exactly the same amount on both sides. Every door tallies it here
    /// to the last bit (two f32 purses sum exactly in f64), so that the books balance to f64 precision and the
    /// rounding is seen for what it is - not hidden in the doors' totals.
    #[serde(default)]
    pub rounding: f64,
}
impl Flows {
    pub fn net(&self) -> f64 { self.trade_in - self.trade_out + self.gate_in - self.gate_out + self.minted - self.lost + self.rounding }
}

// ------------------------------------------------------------------- world

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct World {
    pub seed: u64,
    /// All chance is drawn from here. The engine begins it afresh each slot from the seed and the slot's number
    /// (`rng::Rng::for_slot`), so that a fork and its twin share their luck and a run is the same on any machine.
    pub rng: Rng,
    /// What the per-slot streams are begun from: the seed, in the real world; in a forecast fork, a seed of the
    /// forecast's own, so that a fork does not foresee the real world's dice.
    #[serde(default)]
    pub luck: u64,
    /// Absolute slot count since the first midnight.
    pub slot: u32,
    pub town_name: String,
    pub settings: Settings,
    /// 0 for the real world; >0 inside a forecast fork. Forks must not fork again,
    /// must not write to the chronicle or diaries, and have no politics.
    pub depth: u8,

    /// The generated world: what there is to make, do, build, learn and fear. Immutable except for what research moves.
    pub codex: Codex,

    pub map: Map,
    pub parcels: Vec<Parcel>,
    pub buildings: Vec<Building>,
    pub units: Vec<Unit>,
    pub places: Vec<Place>,
    /// Who is at each place, indexed by `PlaceId` (those walking count at the street of the district they are
    /// bound for). Kept by `World::set_loc`; order within a place is arbitrary but the same on every run.
    pub here: Vec<Vec<PersonId>>,

    pub persons: Vec<Person>,
    pub households: Vec<Household>,
    pub firms: Vec<Firm>,
    /// Every loan ever made, by `LoanId` (repaid ones stay, `closed`). (Owner: `economy`.)
    pub loans: Vec<Loan>,
    /// Work posted for the day and not yet done or lapsed, in ascending id order. (Owner: `economy`.)
    pub gigs: Vec<Gig>,
    pub polity: crate::polity::Polity,
    pub statutes: Vec<crate::statute::Statute>,
    /// Names of legal statuses; a person's `statuses` bitset indexes this.
    pub status_names: Vec<String>,
    /// Names of official assessments; `Person::scores` indexes this.
    #[serde(default)]
    pub assessment_names: Vec<String>,

    #[serde(default)]
    pub wheel: Wheel,
    #[serde(default)]
    pub flows: Flows,

    pub stats: Stats,
    pub history: Vec<Stats>,
    pub chronicle: Vec<ChronicleEntry>,
    /// The last day whose morning routines have run (-1 before the first).
    #[serde(default = "minus_one")]
    pub day_begun: i32,

    /// Per-module state. Each struct is owned by the named module.
    #[serde(default)]
    pub econ: crate::economy::EconState,
    #[serde(default)]
    pub housing: crate::housing::HousingState,
    #[serde(default)]
    pub public: crate::public::PublicState,
    #[serde(default)]
    pub law: crate::law::LawState,
    #[serde(default)]
    pub enforce: crate::enforce::EnforceState,
    #[serde(default)]
    pub gov: crate::gov::GovState,
    #[serde(default)]
    pub life: crate::life::LifeState,
    #[serde(default)]
    pub demo: crate::demography::DemoState,
    #[serde(default)]
    pub research: crate::research::ResearchState,
    #[serde(default)]
    pub forecast: crate::forecast::ForecastState,
    // politics: what people make of their government - drafts awaiting their forecasts, platforms, the day's
    // protest reckonings, the programme of a rising (`gov::politics::PoliticsState`).
    #[serde(default)]
    pub politics: crate::gov::politics::PoliticsState,
    /// What the townspeople have learned from the futures about what things are worth to them (`npu`).
    #[serde(default)]
    pub expect: crate::npu::ExpectState,
    /// Promises between people still to be kept, and how promises have gone (`agree`).
    #[serde(default)]
    pub agree: crate::agree::AgreeState,
    // engine: where each person stands in their place's list in `here` (a hint kept by `set_loc`, checked before
    // it is trusted, so that moving someone out of a crowded street is not a search of it). Not saved.
    #[serde(skip)]
    pub here_ix: Vec<u32>,
    // engine: the road beside each place's door (`Map::road_near` at its `pos`, by `PlaceId`), read by
    // `travel_slots` for every walk weighed. Taken each morning (`refresh_place_roads`); a place made since is
    // reckoned afresh. Not saved.
    #[serde(skip)]
    pub place_road: Vec<f32>,
    // law: for each person, how many of their remembered wishes, from the first, are known to be worth something
    // (`law::conduct::remember` forgets the first worth nothing when the list is full, and need not look again
    // where it has looked). Nought is always safe. Not saved.
    #[serde(skip)]
    pub wish_clean: Vec<u8>,
    // economy: the day's open gigs as they stood when this slot began, best paid an hour first
    // (`economy::labour::board_gigs`), for `best_gig` to stop at the first that cannot be the best. Not saved.
    #[serde(skip)]
    pub gig_board: crate::economy::labour::GigBoard,
    // diagnostics: coin moved, by the call that moved it (see `Ledger`). Off unless a tool turns it on. Not saved.
    #[serde(skip)]
    pub ledger: Ledger,
}

fn minus_one() -> i32 { -1 }

/// How far a walker gets in one slot over open ground in fair going, in tiles; a made road is up to
/// `ROAD_GAIN` times quicker. With these a town of two thousand is some five or six slots across.
pub const WALK_TILES_PER_SLOT: f32 = 36.0;
pub const ROAD_GAIN: f32 = 1.6;
/// Streets do not run straight: how much longer the way is than the crow's.
pub const DETOUR: f32 = 1.3;

impl World {
    /// A world of this codex with nothing in it: no map, no people, no government. The clock stands at 06:00 on day 0.
    pub fn new(codex: Codex, seed: u64) -> World {
        let (goods, skills) = (codex.goods.len(), codex.skills.len());
        let stats = Stats { price: codex.goods.iter().map(|g| g.base_price).collect(), sold: vec![0.0; goods], concentration: vec![0.0; goods], wage: vec![0.0; skills], median_wage: codex.base_wage, ..Stats::default() };
        World {
            seed, rng: Rng::new(seed), luck: seed, slot: FOUNDING_SLOT, town_name: String::new(), settings: Settings::default(), depth: 0,
            codex,
            map: Map::default(), parcels: Vec::new(), buildings: Vec::new(), units: Vec::new(), places: Vec::new(), here: Vec::new(),
            persons: Vec::new(), households: Vec::new(), firms: Vec::new(), loans: Vec::new(), gigs: Vec::new(),
            polity: Default::default(), statutes: Vec::new(), status_names: Vec::new(), assessment_names: Vec::new(),
            wheel: Wheel::new(FOUNDING_SLOT), flows: Flows::default(),
            stats, history: Vec::new(), chronicle: Vec::new(), day_begun: -1,
            econ: Default::default(), housing: Default::default(), public: Default::default(), law: Default::default(), enforce: Default::default(), gov: Default::default(),
            life: Default::default(), demo: Default::default(), research: Default::default(), forecast: Default::default(),
            politics: Default::default(), expect: Default::default(), agree: Default::default(), here_ix: Vec::new(), place_road: Vec::new(), wish_clean: Vec::new(), ledger: Default::default(), gig_board: Default::default(),
        }
    }
    /// As `new`, with an empty codex (for tests of things that need no codex).
    pub fn empty(seed: u64) -> World { World::new(Codex::default(), seed) }

    /// Active statutes' clauses: (statute, clause index, clause).
    pub fn active_clauses(&self) -> impl Iterator<Item = (&crate::statute::Statute, usize, &crate::statute::Clause)> {
        self.statutes.iter().filter(|s| s.is_active()).flat_map(|s| s.clauses.iter().enumerate().map(move |(i, c)| (s, i, c)))
    }
    pub fn statute(&self, id: StatuteId) -> Option<&crate::statute::Statute> { self.statutes.iter().find(|s| s.id == id) }
    pub fn statute_mut(&mut self, id: StatuteId) -> Option<&mut crate::statute::Statute> { self.statutes.iter_mut().find(|s| s.id == id) }

    // ---- time
    #[inline] pub fn day(&self) -> i32 { (self.slot / SLOTS_PER_DAY) as i32 }
    #[inline] pub fn slot_of_day(&self) -> u32 { self.slot % SLOTS_PER_DAY }
    #[inline] pub fn hour(&self) -> f32 { self.slot_of_day() as f32 / SLOTS_PER_HOUR as f32 }
    #[inline] pub fn weekday(&self) -> u32 { (self.slot / SLOTS_PER_DAY) % DAYS_PER_WEEK }
    /// What the people here call today (the culture's name for the weekday; "day N" if it has none).
    pub fn weekday_name(&self) -> String { self.codex.culture.weekdays.get(self.weekday() as usize).cloned().unwrap_or_else(|| format!("day {}", self.weekday() + 1)) }
    #[inline] pub fn day_of_year(&self) -> u32 { (self.slot / SLOTS_PER_DAY) % DAYS_PER_YEAR }
    /// Years since the founding, from 0.
    #[inline] pub fn year(&self) -> u32 { self.slot / SLOTS_PER_DAY / DAYS_PER_YEAR }
    /// The season today falls in (`SeasonId(0)` on a codex with no seasons).
    pub fn season(&self) -> SeasonId { self.codex.season_on(self.day_of_year()) }
    pub fn season_def(&self) -> Option<&crate::codex::SeasonDef> { self.codex.seasons.get(self.season().ix()) }
    /// Getting about today, as a multiple of the usual pace (the season's going).
    pub fn going(&self) -> f32 { self.season_def().map(|s| s.going).filter(|g| *g > 0.0).unwrap_or(1.0) }
    /// Is today a day of rest by the custom of the place? (Some places keep none.)
    pub fn is_rest_day(&self) -> bool { self.is_rest_weekday(self.weekday()) }
    pub fn is_rest_weekday(&self, weekday: u32) -> bool { self.codex.culture.rest_days.contains(&(weekday as u8)) }
    /// The hour people here rise by custom (06:00 on a codex that does not say).
    pub fn rise_hour(&self) -> f32 { let r = self.codex.culture.rise; if r > 0.0 && r < 24.0 { r } else { 6.0 } }
    /// The customary working day: (first hour, last hour). 07:00-17:00 on a codex that does not say.
    pub fn work_hours(&self) -> (f32, f32) { let c = &self.codex.culture; if c.work_to > c.work_from { (c.work_from, c.work_to) } else { (7.0, 17.0) } }
    /// Night: from sixteen hours after the customary rising until the next rising.
    pub fn is_night(&self) -> bool { self.is_night_at(self.hour()) }
    pub fn is_night_at(&self, hour: f32) -> bool { (hour - self.rise_hour()).rem_euclid(24.0) >= 16.0 }
    /// Absolute slot for `hour` today.
    pub fn slot_at(&self, hour: f32) -> u32 { self.day() as u32 * SLOTS_PER_DAY + (hour * SLOTS_PER_HOUR as f32).round() as u32 }
    pub fn is_fork(&self) -> bool { self.depth > 0 }
    /// The luck of one event: what it is for (`rng::key("...")`) and whose it is, this slot (`Rng::event`).
    #[inline]
    pub fn dice(&self, purpose: u64, who: impl crate::rng::Who) -> Rng { Rng::event(self.luck, self.slot, purpose, &who) }
    /// Run `f` with the common stream set to this event's own (`dice`), then put the common stream back as it was.
    pub fn with_dice<T>(&mut self, purpose: u64, who: impl crate::rng::Who, f: impl FnOnce(&mut World) -> T) -> T {
        let r = self.dice(purpose, who);
        let old = std::mem::replace(&mut self.rng, r);
        let t = f(self);
        self.rng = old;
        t
    }
    /// What a customary day's work pays at the median hourly wage: the yardstick for "a day's coin"
    /// where someone has no income of their own to go by.
    pub fn day_wage(&self) -> f32 { let (a, b) = self.work_hours(); self.stats.median_wage.max(self.codex.base_wage) * (b - a - 1.0).max(1.0) }

    // ---- access (unchecked: for ids that came from the world itself)
    #[inline] pub fn person(&self, id: PersonId) -> &Person { &self.persons[id.ix()] }
    #[inline] pub fn person_mut(&mut self, id: PersonId) -> &mut Person { &mut self.persons[id.ix()] }
    #[inline] pub fn household(&self, id: HouseholdId) -> &Household { &self.households[id.ix()] }
    #[inline] pub fn household_mut(&mut self, id: HouseholdId) -> &mut Household { &mut self.households[id.ix()] }
    #[inline] pub fn firm(&self, id: FirmId) -> &Firm { &self.firms[id.ix()] }
    #[inline] pub fn firm_mut(&mut self, id: FirmId) -> &mut Firm { &mut self.firms[id.ix()] }
    #[inline] pub fn place(&self, id: PlaceId) -> &Place { &self.places[id.ix()] }
    #[inline] pub fn place_mut(&mut self, id: PlaceId) -> &mut Place { &mut self.places[id.ix()] }
    #[inline] pub fn parcel(&self, id: ParcelId) -> &Parcel { &self.parcels[id.ix()] }
    #[inline] pub fn parcel_mut(&mut self, id: ParcelId) -> &mut Parcel { &mut self.parcels[id.ix()] }
    #[inline] pub fn building(&self, id: BuildingId) -> &Building { &self.buildings[id.ix()] }
    #[inline] pub fn building_mut(&mut self, id: BuildingId) -> &mut Building { &mut self.buildings[id.ix()] }
    #[inline] pub fn unit(&self, id: UnitId) -> &Unit { &self.units[id.ix()] }
    #[inline] pub fn unit_mut(&mut self, id: UnitId) -> &mut Unit { &mut self.units[id.ix()] }
    #[inline] pub fn loan(&self, id: LoanId) -> &Loan { &self.loans[id.ix()] }
    #[inline] pub fn loan_mut(&mut self, id: LoanId) -> &mut Loan { &mut self.loans[id.ix()] }
    // ---- access (checked: for ids that came from outside - the API, a statute, a save)
    pub fn get_person(&self, id: PersonId) -> Option<&Person> { self.persons.get(id.ix()) }
    pub fn get_household(&self, id: HouseholdId) -> Option<&Household> { self.households.get(id.ix()) }
    pub fn get_firm(&self, id: FirmId) -> Option<&Firm> { self.firms.get(id.ix()) }
    pub fn get_place(&self, id: PlaceId) -> Option<&Place> { self.places.get(id.ix()) }
    pub fn get_parcel(&self, id: ParcelId) -> Option<&Parcel> { self.parcels.get(id.ix()) }
    pub fn get_building(&self, id: BuildingId) -> Option<&Building> { self.buildings.get(id.ix()) }
    pub fn get_unit(&self, id: UnitId) -> Option<&Unit> { self.units.get(id.ix()) }
    pub fn get_loan(&self, id: LoanId) -> Option<&Loan> { self.loans.get(id.ix()) }
    /// A gig still on the board (binary search: `gigs` is in id order).
    pub fn gig(&self, id: GigId) -> Option<&Gig> { self.gigs.binary_search_by_key(&id, |g| g.id).ok().map(|i| &self.gigs[i]) }
    pub fn gig_mut(&mut self, id: GigId) -> Option<&mut Gig> { self.gigs.binary_search_by_key(&id, |g| g.id).ok().map(move |i| &mut self.gigs[i]) }

    pub fn hh_of(&self, p: PersonId) -> &Household { &self.households[self.persons[p.ix()].household.ix()] }
    pub fn hh_of_mut(&mut self, p: PersonId) -> &mut Household { let h = self.persons[p.ix()].household; &mut self.households[h.ix()] }
    pub fn age(&self, p: PersonId) -> f32 { self.persons[p.ix()].age_on(self.day()) }
    pub fn is_adult(&self, p: PersonId) -> bool { self.age(p) >= ADULT_AGE }
    /// Mastery of a craft, 0..=1. Common labour is 1 for everyone.
    pub fn skill_of(&self, p: PersonId, s: SkillId) -> f32 { if s == self.codex.common { 1.0 } else { self.persons[p.ix()].mastery(s) } }

    /// Ids of everyone alive and in town. Walks all people: for the day's routines, never per slot.
    pub fn present(&self) -> Vec<PersonId> { self.persons.iter().filter(|p| p.present).map(|p| p.id).collect() }
    /// As `present`, adults only. Walks all people.
    pub fn present_adults(&self) -> Vec<PersonId> { let d = self.day(); self.persons.iter().filter(|p| p.present && p.age_on(d) >= ADULT_AGE).map(|p| p.id).collect() }
    /// Present members of a household.
    pub fn members(&self, h: HouseholdId) -> Vec<PersonId> { self.households[h.ix()].members.iter().copied().filter(|m| self.persons[m.ix()].present).collect() }
    pub fn adults_of(&self, h: HouseholdId) -> Vec<PersonId> { let d = self.day(); self.households[h.ix()].members.iter().copied().filter(|m| { let p = &self.persons[m.ix()]; p.present && p.age_on(d) >= ADULT_AGE }).collect() }
    /// The eldest present adult of a household: who answers for it.
    pub fn head_of(&self, h: HouseholdId) -> Option<PersonId> { self.adults_of(h).into_iter().min_by_key(|m| self.persons[m.ix()].birth_day) }
    /// The person who answers for an owner: a household's head, a firm's manager, nobody for the state (ask `polity` for an office).
    pub fn answerable(&self, o: Owner) -> Option<PersonId> {
        match o { Owner::Household(h) => self.households.get(h.ix()).and_then(|_| self.head_of(h)), Owner::Firm(f) => self.firms.get(f.ix()).and_then(|f| f.manager), _ => None }
    }

    // ---- space
    /// The building a place is, if it is one.
    pub fn place_building(&self, place: PlaceId) -> Option<BuildingId> { match self.places.get(place.ix())?.kind { PlaceKind::Building(b) => Some(b), _ => None } }
    /// The codex type of the building a place is.
    pub fn place_type(&self, place: PlaceId) -> Option<BuildingTypeId> { self.place_building(place).and_then(|b| self.buildings.get(b.ix())).map(|b| b.kind) }
    pub fn building_type(&self, b: BuildingId) -> &crate::codex::BuildingType { self.codex.building(self.buildings[b.ix()].kind) }
    /// The place people are at when they are in a unit (its building's).
    pub fn unit_place(&self, u: UnitId) -> PlaceId { self.buildings[self.units[u.ix()].building.ix()].place }
    /// Who owns the building a unit is part of.
    pub fn unit_owner(&self, u: UnitId) -> Owner { self.buildings[self.units[u.ix()].building.ix()].owner }
    /// The parcel a tile lies in, if any.
    pub fn parcel_at(&self, x: i32, y: i32) -> Option<ParcelId> { self.map.parcel_at(x, y) }
    /// The lowest-level district a place lies in.
    pub fn jur_of_place(&self, place: PlaceId) -> JurId { self.places.get(place.ix()).map(|p| p.jur).unwrap_or(self.polity.town) }
    /// The jurisdictions whose statutes bind at a place: its district first, then each ancestor up to the town.
    pub fn jurs_at(&self, place: PlaceId) -> Vec<JurId> { self.polity.chain(self.jur_of_place(place)) }
    /// People at a place just now (those still walking to it are not: they are at a street).
    pub fn people_at(&self, place: PlaceId) -> &[PersonId] { self.here.get(place.ix()).map(|v| v.as_slice()).unwrap_or(&[]) }
    /// The street place of a district: where people on their way to somewhere in it are while they walk.
    /// A district with none of its own (newly drawn) uses its parent's; failing all, the town's heart.
    pub fn street_of(&self, jur: JurId) -> PlaceId {
        let mut cur = Some(jur);
        let mut guard = 0;
        while let Some(j) = cur {
            if let Some((_, p)) = self.map.streets.iter().find(|(d, _)| *d == j) { return *p; }
            cur = self.polity.jurisdictions.get(j.ix()).and_then(|x| x.parent);
            guard += 1;
            if guard > 16 { break; }
        }
        self.map.heart
    }
    /// Where a household lives, as a place: its dwelling's building, its room's, or its hosts' home. None if it sleeps rough
    /// (or its hosts do).
    pub fn home_place_of(&self, h: HouseholdId) -> Option<PlaceId> { self.home_unit_of(h).map(|u| self.unit_place(u)) }
    /// The unit a household sleeps in: its own, its room for the night, or its hosts' (followed through at most a few hosts).
    pub fn home_unit_of(&self, h: HouseholdId) -> Option<UnitId> {
        let mut cur = h;
        for _ in 0..4 {
            match self.households.get(cur.ix())?.housing {
                Housing::Unit { unit } | Housing::Nightly { unit } => return self.units.get(unit.ix()).map(|u| u.id),
                Housing::Guest { host, .. } => cur = host,
                Housing::Rough => return None,
            }
        }
        None
    }
    pub fn home_of(&self, p: PersonId) -> Option<PlaceId> { self.home_place_of(self.persons[p.ix()].household) }
    /// The district a household lives in (which local laws reach it at home). None for those sleeping rough, who answer only to the town.
    pub fn home_jur_of(&self, h: HouseholdId) -> Option<JurId> { self.home_place_of(h).map(|p| self.jur_of_place(p)) }

    /// Slots to walk between two places (at least 1 if they differ). O(1): the straight-line distance between
    /// their doors times [`DETOUR`], over the pace of the day - walking pace, the season's going, and how good the
    /// roads are along the way (sampled at each end and in the middle). There is no travel matrix; the client
    /// finds a path over the tiles for show.
    pub fn travel_slots(&self, a: PlaceId, b: PlaceId) -> u32 {
        if a == b { return 0; }
        let (Some(pa), Some(pb)) = (self.places.get(a.ix()), self.places.get(b.ix())) else { return 1 };
        let (dx, dy) = ((pa.pos.0 - pb.pos.0) as f32, (pa.pos.1 - pb.pos.1) as f32);
        let dist = (dx * dx + dy * dy).sqrt() * DETOUR;
        let mid = ((pa.pos.0 + pb.pos.0) / 2, (pa.pos.1 + pb.pos.1) / 2);
        let at = |x: PlaceId, pos: (i32, i32)| self.place_road.get(x.ix()).copied().unwrap_or_else(|| self.map.road_near(pos.0, pos.1));
        let road = (at(a, pa.pos) + at(b, pb.pos) + self.map.road_near(mid.0, mid.1)) / 3.0;
        let pace = WALK_TILES_PER_SLOT * (1.0 + (ROAD_GAIN - 1.0) * road) * self.going();
        ((dist / pace.max(1.0)).ceil() as u32).max(1)
    }
    /// Take the road beside every place's door afresh (`place_road`): each morning, and after the roads change.
    pub fn refresh_place_roads(&mut self) {
        let mut v = std::mem::take(&mut self.place_road);
        v.clear();
        v.extend(self.places.iter().map(|p| self.map.road_near(p.pos.0, p.pos.1)));
        self.place_road = v;
    }
    /// As `travel_slots`, for one person: anything quickening or slowing them (`Effect::Pace`) is reckoned in.
    pub fn travel_slots_for(&self, p: PersonId, a: PlaceId, b: PlaceId) -> u32 {
        let base = self.travel_slots(a, b);
        if base == 0 { return 0; }
        let pace = self.persons[p.ix()].pace(self.slot).max(0.1);
        ((base as f32 / pace).ceil() as u32).max(1)
    }

    /// Put a person at a place. The one way `Person::loc` changes.
    pub fn set_loc(&mut self, p: PersonId, place: PlaceId) {
        if place.ix() >= self.places.len() || p.ix() >= self.persons.len() { return; }
        let old = self.persons[p.ix()].loc;
        if old == place && self.here_pos(p, old).is_some() { return; }
        self.leave_here(p, old);
        self.here[place.ix()].push(p);
        self.note_here(p, self.here[place.ix()].len() - 1);
        self.persons[p.ix()].loc = place;
    }
    /// Where a person stands in a place's list, if they are in it (the hint first, else a search).
    fn here_pos(&self, p: PersonId, place: PlaceId) -> Option<usize> {
        let v = self.here.get(place.ix())?;
        match self.here_ix.get(p.ix()) {
            Some(&i) if v.get(i as usize) == Some(&p) => Some(i as usize),
            _ => v.iter().position(|x| *x == p),
        }
    }
    fn note_here(&mut self, p: PersonId, i: usize) {
        if self.here_ix.len() <= p.ix() { self.here_ix.resize(self.persons.len().max(p.ix() + 1), u32::MAX); }
        self.here_ix[p.ix()] = i as u32;
    }
    /// Take a person out of a place's list, as `swap_remove` does (the last moved into their room).
    fn leave_here(&mut self, p: PersonId, place: PlaceId) {
        let Some(i) = self.here_pos(p, place) else { return };
        let v = &mut self.here[place.ix()];
        v.swap_remove(i);
        if let Some(&moved) = v.get(i) { self.note_here(moved, i); }
    }
    /// Take a person off the map altogether (dead or exiled): they are at no place and will not be woken.
    pub fn unplace(&mut self, p: PersonId) {
        let old = self.persons[p.ix()].loc;
        self.leave_here(p, old);
    }
    /// Set the slot at which a person's present activity ends and file them on the wheel for it. The one way
    /// `Person::until` changes. A slot not after the present one means the next slot.
    pub fn wake_at(&mut self, p: PersonId, slot: u32) {
        let slot = slot.max(self.slot + 1);
        self.persons[p.ix()].until = slot;
        self.wheel.schedule(p, slot);
    }
    /// Which of a person's engagements, if any, has them at work at `slot`: (index into `jobs`, the absolute slot
    /// at which that stint ends). Engagements must not clash; should two cover the slot, the first is given.
    pub fn shift_at(&self, p: PersonId, slot: u32) -> Option<(usize, u32)> {
        let (day, sod) = ((slot / SLOTS_PER_DAY) as i32, slot % SLOTS_PER_DAY);
        self.persons[p.ix()].jobs.iter().enumerate().find_map(|(i, e)| e.terms.stint_at(day, sod).map(|left| (i, slot + left)))
    }

    // ---- ownership
    /// The land and buildings an owner holds.
    pub fn holdings_of(&self, o: Owner) -> Option<&Holdings> {
        match o {
            Owner::Household(h) => self.households.get(h.ix()).map(|h| &h.holdings),
            Owner::Firm(f) => self.firms.get(f.ix()).map(|f| &f.holdings),
            Owner::State(j) => self.polity.jurisdictions.get(j.ix()).map(|j| &j.holdings),
            Owner::None => None,
        }
    }
    fn holdings_mut(&mut self, o: Owner) -> Option<&mut Holdings> {
        match o {
            Owner::Household(h) => self.households.get_mut(h.ix()).map(|h| &mut h.holdings),
            Owner::Firm(f) => self.firms.get_mut(f.ix()).map(|f| &mut f.holdings),
            Owner::State(j) => self.polity.jurisdictions.get_mut(j.ix()).map(|j| &mut j.holdings),
            Owner::None => None,
        }
    }
    /// Change who owns a parcel (the land only: a building on it is separate, though normally in the same hands).
    /// No coin moves and nobody is asked: this is the bookkeeping under `housing::convey` and the law's seizures.
    pub fn set_parcel_owner(&mut self, parcel: ParcelId, to: Owner) {
        if parcel.ix() >= self.parcels.len() { return; }
        let old = self.parcels[parcel.ix()].owner;
        if let Some(h) = self.holdings_mut(old) { h.parcels.retain(|x| *x != parcel); }
        if let Some(h) = self.holdings_mut(to) { if !h.parcels.contains(&parcel) { h.parcels.push(parcel); } }
        self.parcels[parcel.ix()].owner = to;
    }
    /// Change who owns a building. Units `Held` by the old owner pass to the new one as they stand; leases run on.
    pub fn set_building_owner(&mut self, building: BuildingId, to: Owner) {
        if building.ix() >= self.buildings.len() { return; }
        let old = self.buildings[building.ix()].owner;
        if let Some(h) = self.holdings_mut(old) { h.buildings.retain(|x| *x != building); }
        if let Some(h) = self.holdings_mut(to) { if !h.buildings.contains(&building) { h.buildings.push(building); } }
        self.buildings[building.ix()].owner = to;
    }
    /// Move a parcel (and the place of any building on it) into another lowest-level district. Called by `law` when districts are redrawn.
    pub fn assign_district(&mut self, parcel: ParcelId, jur: JurId) {
        let Some(pc) = self.parcels.get_mut(parcel.ix()) else { return };
        pc.jur = jur;
        if let Some(b) = pc.building { let place = self.buildings[b.ix()].place; self.places[place.ix()].jur = jur; }
    }
    /// What to call an owner in a sentence: "the Ashdown household", a firm's name, a jurisdiction's, "nobody".
    pub fn owner_name(&self, o: Owner) -> String {
        match o {
            Owner::None => "nobody".to_string(),
            Owner::Household(h) => self.households.get(h.ix()).map(|h| format!("the {} household", h.name)).unwrap_or_else(|| "a household".into()),
            Owner::Firm(f) => self.firms.get(f.ix()).map(|f| f.name.clone()).unwrap_or_else(|| "a firm".into()),
            Owner::State(j) => self.polity.jurisdictions.get(j.ix()).map(|j| j.name.clone()).unwrap_or_else(|| "the town".into()),
        }
    }

    // ---- coin
    /// The coin an owner has to hand (a household's purse, a firm's till, a jurisdiction's treasury). 0 for nobody.
    pub fn purse(&self, o: Owner) -> f32 {
        match o {
            Owner::Household(h) => self.households.get(h.ix()).map(|h| h.money).unwrap_or(0.0),
            Owner::Firm(f) => self.firms.get(f.ix()).map(|f| f.cash).unwrap_or(0.0),
            Owner::State(j) => self.polity.jurisdictions.get(j.ix()).map(|j| j.treasury).unwrap_or(0.0),
            Owner::None => 0.0,
        }
    }
    fn purse_mut(&mut self, o: Owner) -> Option<&mut f32> {
        match o {
            Owner::Household(h) => self.households.get_mut(h.ix()).map(|h| &mut h.money),
            Owner::Firm(f) => self.firms.get_mut(f.ix()).map(|f| &mut f.cash),
            Owner::State(j) => self.polity.jurisdictions.get_mut(j.ix()).map(|j| &mut j.treasury),
            Owner::None => None,
        }
    }
    /// Move coin from one purse to another: as much of `amount` as the payer has, never more, never to or from
    /// nobody. Returns what moved. Coin is neither made nor lost here; this is the only way it changes hands.
    /// (It records nothing - no income, no tax, no ledger: the money doors of `law` and `economy` do that around it.)
    #[track_caller]
    pub fn transfer(&mut self, from: Owner, to: Owner, amount: f32) -> f32 {
        if amount.is_nan() || amount <= 0.0 || from == to { return 0.0; }
        if self.purse_mut(to).is_none() { return 0.0; }
        let Some(src) = self.purse_mut(from) else { return 0.0 };
        let moved = amount.min(src.max(0.0));
        if moved <= 0.0 { return 0.0; }
        let was = *src as f64;
        *src -= moved;
        let lost = was - *src as f64 - moved as f64;
        let Some(dst) = self.purse_mut(to) else { return moved };
        let had = *dst as f64;
        *dst += moved;
        let gained = *dst as f64 - had - moved as f64;
        self.flows.rounding += gained - lost;
        if self.ledger.on { let (a, b) = (self.ledger_class(from), self.ledger_class(to)); self.note_coin(a, b, moved, std::panic::Location::caller()); }
        moved
    }
    /// The ledger's class of an owner: 0 a household holding under four days of its living, 6 one holding more,
    /// 1 a firm, 2 an agency, 3 a treasury, 5 nobody.
    pub fn ledger_class(&self, o: Owner) -> u8 {
        match o { Owner::Household(h) => self.households.get(h.ix()).map_or(0, |x| if x.money < 4.0 * self.stats.cost_of_living * x.members.len().max(1) as f32 { 0 } else { 6 }), Owner::Firm(f) => if self.firms.get(f.ix()).is_some_and(|x| x.is_agency()) { 2 } else { 1 }, Owner::State(_) => 3, Owner::None => 5 }
    }
    fn note_coin(&mut self, from: u8, to: u8, amount: f32, at: &std::panic::Location) {
        let key = if self.ledger.tag.is_empty() { format!("{}:{}", at.file().trim_start_matches("src/"), at.line()) } else { self.ledger.tag.to_string() };
        *self.ledger.rows.entry((key, from, to)).or_insert(0.0) += amount as f64;
    }
    /// Coin comes into the town from outside, or is struck: `amount` appears in `to`'s purse and is tallied in `flows`.
    #[track_caller]
    pub fn mint(&mut self, to: Owner, amount: f32, door: Door) -> f32 {
        if amount.is_nan() || amount <= 0.0 { return 0.0; }
        let Some(dst) = self.purse_mut(to) else { return 0.0 };
        let had = *dst as f64;
        *dst += amount;
        let off = *dst as f64 - had - amount as f64;
        let a = amount as f64;
        match door { Door::Trade => self.flows.trade_in += a, Door::Gate => self.flows.gate_in += a, Door::Mint => self.flows.minted += a, Door::Loss => self.flows.lost -= a }
        self.flows.rounding += off;
        if self.ledger.on { let b = self.ledger_class(to); self.note_coin(4, b, amount, std::panic::Location::caller()); }
        amount
    }
    /// Coin leaves the town: as much of `amount` as `from` has goes out through `door` and is tallied. Returns what left.
    #[track_caller]
    pub fn sink(&mut self, from: Owner, amount: f32, door: Door) -> f32 {
        if amount.is_nan() || amount <= 0.0 { return 0.0; }
        let Some(src) = self.purse_mut(from) else { return 0.0 };
        let gone = amount.min(src.max(0.0));
        if gone <= 0.0 { return 0.0; }
        let had = *src as f64;
        *src -= gone;
        let off = (had - *src as f64) - gone as f64;
        let g = gone as f64;
        match door { Door::Trade => self.flows.trade_out += g, Door::Gate => self.flows.gate_out += g, Door::Mint => self.flows.minted -= g, Door::Loss => self.flows.lost += g }
        // A purse that gave up a little more (or less) than `gone` to rounding.
        self.flows.rounding -= off;
        if self.ledger.on { let a = self.ledger_class(from); self.note_coin(a, 4, gone, std::panic::Location::caller()); }
        gone
    }
    /// All the coin in town: purses, tills and treasuries. (Deposits and loans are claims, not coin.)
    pub fn coin(&self) -> f64 {
        self.households.iter().map(|h| h.money as f64).sum::<f64>() + self.firms.iter().map(|f| f.cash as f64).sum::<f64>() + self.polity.jurisdictions.iter().map(|j| j.treasury as f64).sum::<f64>()
    }

    // ---- making things (bookkeeping only: nobody is charged, asked or told)
    /// Add a place. `pos` is the tile people step onto there (a building's door).
    pub fn add_place(&mut self, kind: PlaceKind, name: &str, pos: (i32, i32), rect: Rect, jur: JurId, public: bool, outdoor: bool) -> PlaceId {
        let id = PlaceId(self.places.len() as u32);
        self.places.push(Place { id, kind, name: name.to_string(), pos, rect, jur, public, outdoor });
        self.here.push(Vec::new());
        id
    }
    /// Add a parcel of land and mark its tiles on the map. Its door is the middle of its lower edge until someone says otherwise.
    pub fn add_parcel(&mut self, rect: Rect, jur: JurId, owner: Owner) -> ParcelId {
        let id = ParcelId(self.parcels.len() as u32);
        self.parcels.push(Parcel { id, rect, jur, owner: Owner::None, resources: Vec::new(), building: None, door: (rect.x + rect.w / 2, rect.y + rect.h), land_value: 0.0, zone: ZoneRules::default(), ext: Default::default() });
        self.map.stamp_parcel(id, rect);
        self.set_parcel_owner(id, owner);
        id
    }
    /// Stand a finished building of a codex type on a parcel (covering the whole parcel), with its place and its
    /// units, all in the parcel owner's hands. The number and kind of units follow the type (`units_per_10` of its
    /// floor over all storeys; `UnitKind::of_class`); they begin `Held` by the owner (`Vacant` if nobody owns it).
    /// Its value is what it would cost to put up at the codex's base prices. Nothing is paid and no law is asked:
    /// `housing::build` is the process, this is the result. None if the parcel is taken or the ids are bad.
    pub fn add_building(&mut self, kind: BuildingTypeId, parcel: ParcelId, name: &str, storeys: u8) -> Option<BuildingId> {
        if kind.ix() >= self.codex.buildings.len() || parcel.ix() >= self.parcels.len() || self.parcels[parcel.ix()].building.is_some() { return None; }
        let (rect, jur, owner, door) = { let p = &self.parcels[parcel.ix()]; (p.rect, p.jur, p.owner, p.door) };
        let t = self.codex.building(kind).clone();
        let storeys = storeys.max(1);
        let id = BuildingId(self.buildings.len() as u32);
        let outdoor = t.class == crate::codex::BuildingClass::Ground || [self.codex.landmarks.square, self.codex.landmarks.green, self.codex.landmarks.market].contains(&kind);
        let public = !matches!(t.class, crate::codex::BuildingClass::Dwelling | crate::codex::BuildingClass::Works | crate::codex::BuildingClass::Ground | crate::codex::BuildingClass::Store) || outdoor && t.class != crate::codex::BuildingClass::Ground;
        let place = self.add_place(PlaceKind::Building(id), name, door, rect, jur, public, outdoor);
        let floor = (rect.w * rect.h).max(1) as f32 * storeys as f32;
        let value = self.codex.build_cost(kind) * floor / 10.0;
        self.buildings.push(Building { id, kind, parcel, place, name: name.to_string(), rect, storeys, condition: 1.0, owner: Owner::None, units: Vec::new(), built_day: self.day(), value, firms: Vec::new(), standing: true });
        self.parcels[parcel.ix()].building = Some(id);
        self.set_building_owner(id, owner);
        if let Some(uk) = UnitKind::of_class(t.class) {
            let n = ((t.units_per_10 * floor / 10.0).round() as usize).max(1);
            let tenure = if owner == Owner::None { Tenure::Vacant } else { Tenure::Held };
            for _ in 0..n { self.add_unit(id, uk, tenure, t.quality); }
        }
        Some(id)
    }
    /// Add one unit to a building.
    pub fn add_unit(&mut self, building: BuildingId, kind: UnitKind, tenure: Tenure, quality: f32) -> UnitId {
        let id = UnitId(self.units.len() as u32);
        self.units.push(Unit { id, building, kind, tenure, ask: 0.0, quality });
        self.buildings[building.ix()].units.push(id);
        id
    }
    /// Add an empty household with nothing (stock sized to the codex).
    pub fn add_household(&mut self, name: &str) -> HouseholdId {
        let id = HouseholdId(self.households.len() as u32);
        self.households.push(Household::new(id, name, self.codex.n_goods()));
        id
    }
    /// Add a firm with nothing: no owners, sites, lines, staff or coin (stock sized to the codex). `economy::found_firm` is the fuller door.
    pub fn add_firm(&mut self, name: &str, kind: FirmKind) -> FirmId {
        let id = FirmId(self.firms.len() as u32);
        self.firms.push(Firm::new(id, name, kind, self.codex.n_goods(), self.day()));
        id
    }
    /// Add a person to the world and to their household, standing at `loc`, to be woken at the next slot. Sets the
    /// id; everything else is as given. (`demography::new_person` is the fuller door: it draws preferences and a name.)
    pub fn add_person(&mut self, mut p: Person) -> PersonId {
        let id = PersonId(self.persons.len() as u32);
        p.id = id;
        p.wants_at = self.slot;
        let (h, loc) = (p.household, p.loc);
        self.persons.push(p);
        if let Some(hh) = self.households.get_mut(h.ix()) { if !hh.members.contains(&id) { hh.members.push(id); } }
        if let Some(v) = self.here.get_mut(loc.ix()) { v.push(id); let i = v.len() - 1; self.note_here(id, i); }
        self.wake_at(id, self.slot);
        id
    }
    /// Record a loan (the coin itself is moved by `economy::lend`).
    pub fn add_loan(&mut self, mut l: Loan) -> LoanId {
        let id = LoanId(self.loans.len() as u32);
        l.id = id;
        self.loans.push(l);
        id
    }

    // ---- logging
    /// A line in a person's own diary. Nothing is written inside a fork.
    pub fn note(&mut self, p: PersonId, kind: &str, text: impl Into<String>) {
        if self.depth > 0 { return; }
        let slot = self.slot;
        let Some(per) = self.persons.get_mut(p.ix()) else { return };
        let d = &mut per.diary;
        d.push(DiaryEntry { slot, text: text.into(), kind: kind.to_string() });
        if d.len() > 120 { let cut = d.len() - 120; d.drain(0..cut); }
    }
    /// A line in the town chronicle. Nothing is written inside a fork.
    pub fn chronicle(&mut self, kind: &str, text: impl Into<String>) {
        self.chronicle_about(kind, text, Vec::new(), None);
    }
    pub fn chronicle_about(&mut self, kind: &str, text: impl Into<String>, persons: Vec<PersonId>, statute: Option<StatuteId>) {
        if self.depth > 0 { return; }
        self.chronicle.push(ChronicleEntry { slot: self.slot, kind: kind.to_string(), text: text.into(), persons, statute });
        if self.chronicle.len() > 600 { let cut = self.chronicle.len() - 600; self.chronicle.drain(0..cut); }
    }

    // ---- statuses
    pub fn status_ix(&self, name: &str) -> Option<usize> { self.status_names.iter().position(|s| s.eq_ignore_ascii_case(name)) }
    /// Index of a status name, registering it if new (up to 64).
    pub fn status_ix_or_add(&mut self, name: &str) -> Option<usize> {
        if let Some(i) = self.status_ix(name) { return Some(i); }
        if self.status_names.len() >= 64 { return None; }
        self.status_names.push(name.to_string());
        Some(self.status_names.len() - 1)
    }

    /// Rebuild what can be rebuilt from the rest: who is where (`here`), and everyone's place on the wheel.
    /// For worldgen's last step and after loading a save made by an older build.
    pub fn reindex(&mut self) {
        self.here = vec![Vec::new(); self.places.len()];
        self.wheel = Wheel::new(self.slot);
        for i in 0..self.persons.len() {
            if !self.persons[i].present { continue; }
            let (id, loc, until) = (self.persons[i].id, self.persons[i].loc, self.persons[i].until);
            if let Some(v) = self.here.get_mut(loc.ix()) { v.push(id); let i = v.len() - 1; self.note_here(id, i); }
            self.wheel.schedule(id, until.max(self.slot));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_gives_each_their_slot_once_and_in_order() {
        let mut wh = Wheel::new(10);
        wh.schedule(PersonId(3), 12);
        wh.schedule(PersonId(1), 12);
        wh.schedule(PersonId(1), 12); // filed twice: woken once
        wh.schedule(PersonId(2), 11);
        wh.schedule(PersonId(9), 5); // already past: the next slot taken
        assert_eq!(wh.take_due(10), vec![PersonId(9)]);
        assert_eq!(wh.take_due(11), vec![PersonId(2)]);
        assert_eq!(wh.take_due(12), vec![PersonId(1), PersonId(3)]);
        assert!(wh.take_due(13).is_empty());
        assert!(wh.is_empty());
    }

    #[test]
    fn the_wheel_keeps_far_appointments() {
        let mut wh = Wheel::new(0);
        let far = Wheel::SPAN * 3 + 7;
        wh.schedule(PersonId(4), far);
        wh.schedule(PersonId(5), Wheel::SPAN - 1);
        wh.schedule(PersonId(6), Wheel::SPAN);
        assert!(wh.is_filed(PersonId(4), far));
        let mut woken = Vec::new();
        for s in 0..=far { for p in wh.take_due(s) { woken.push((s, p)); } }
        assert_eq!(woken, vec![(Wheel::SPAN - 1, PersonId(5)), (Wheel::SPAN, PersonId(6)), (far, PersonId(4))]);
    }

    #[test]
    fn the_wheel_catches_up_over_skipped_slots() {
        let mut wh = Wheel::new(0);
        wh.schedule(PersonId(1), 3);
        wh.schedule(PersonId(2), 700);
        assert_eq!(wh.take_due(5), vec![PersonId(1)]);
        assert_eq!(wh.take_due(800), vec![PersonId(2)]);
    }

    #[test]
    fn coin_only_moves() {
        let mut w = World::empty(1);
        let a = w.add_household("A");
        let b = w.add_household("B");
        w.mint(Owner::Household(a), 10.0, Door::Mint);
        assert_eq!(w.transfer(Owner::Household(a), Owner::Household(b), 4.0), 4.0);
        assert_eq!(w.transfer(Owner::Household(a), Owner::Household(b), 40.0), 6.0); // only what is there
        assert_eq!(w.transfer(Owner::Household(a), Owner::None, 1.0), 0.0);
        assert_eq!(w.transfer(Owner::Household(b), Owner::Firm(FirmId(99)), 1.0), 0.0); // nobody there: nothing leaves
        assert_eq!(w.sink(Owner::Household(b), 3.0, Door::Trade), 3.0);
        assert!((w.coin() - 7.0).abs() < 1e-6);
        assert!((w.flows.net() - 7.0).abs() < 1e-6);
    }
}
