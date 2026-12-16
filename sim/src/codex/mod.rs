//! The codex: everything about a world that is generated rather than written
//! down in code. What there is to eat, make, build, learn and fear on this
//! world; how one thing is made from another; what people here do with an
//! evening; what can be discovered and what it would change.
//!
//! The simulation's code knows only the *kinds* of thing a codex can hold
//! (a good, a recipe, a practice, an effect...) and the handful of wants every
//! person has. It never names a particular good, trade, building or pastime:
//! those come from `codex::generate(seed)`, differ from world to world, and
//! are referred to everywhere by id (in code) or by name (in statutes).
//!
//! A codex is immutable once generated, except for `Codex::known` /
//! `TechDef::progress`, which research moves.
use serde::{Deserialize, Serialize};

pub mod bands;
pub mod gen;
pub mod reference;

macro_rules! cid {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default)]
        #[serde(transparent)]
        pub struct $name(pub u16);
        impl $name {
            #[inline]
            pub fn ix(self) -> usize { self.0 as usize }
        }
    };
}
cid!(GoodId);
cid!(RecipeId);
cid!(PracticeId);
cid!(SkillId);
cid!(BuildingTypeId);
cid!(TechId);
cid!(FieldId);
cid!(ResourceId);
cid!(HazardId);
cid!(SeasonId);

// ------------------------------------------------------------------ wants

/// What every person wants from the material world, whatever world it is.
/// These are the only fixed points: a codex decides what satisfies them.
/// (What people want from each other and from their government is the
/// business of the preferences and of wellbeing, not of the codex.)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(usize)]
pub enum Want {
    /// Not being hungry.
    Sustenance = 0,
    /// Sleep, and how good it is.
    Rest,
    /// Time with other people.
    Company,
    /// Amusement, novelty, play.
    Diversion,
    /// Being well; healing when not.
    Health,
    /// Warmth, shelter, furnishings, clothing: the standing comfort of a home.
    Comfort,
    /// Things had or done to be seen having or doing them.
    Standing,
    /// Protection of body and property.
    Safety,
    /// Closeness and sex with a partner.
    Intimacy,
}
pub const N_WANT: usize = 9;
pub const ALL_WANTS: [Want; N_WANT] = [Want::Sustenance, Want::Rest, Want::Company, Want::Diversion, Want::Health, Want::Comfort, Want::Standing, Want::Safety, Want::Intimacy];
impl Want {
    pub fn name(self) -> &'static str { ["sustenance", "rest", "company", "diversion", "health", "comfort", "standing", "safety", "intimacy"][self as usize] }
    pub fn from_name(s: &str) -> Option<Want> { ALL_WANTS.iter().copied().find(|w| w.name() == s) }
}

/// A point in "flavour space". Every consumable variant and every practice
/// sits somewhere in it and every person has a spot they like best
/// (`Person::taste`, partly inherited, partly picked up from the household
/// they grew up in). Liking falls off with distance. Two goods close together
/// are near substitutes for the people who like that corner; this is where
/// imperfect substitution, product differentiation and local fashion come from.
pub const TASTE_DIMS: usize = 4;
pub type Taste = [f32; TASTE_DIMS];

// ------------------------------------------------------------------ goods

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoodClass {
    /// Taken from the land or water: needs a resource on the parcel.
    Raw,
    /// Made to be made into something else.
    Material,
    /// Used up when used (food, fuel, draughts).
    Consumable,
    /// Kept and used many times by a household (furnishings, clothing, charms). Wears out over `life_days`.
    Durable,
    /// Kept and used many times by a firm or a builder (tools, engines, vessels). Wears out with use.
    Tool,
    /// Done for someone at a place and gone when done (a seat, a night's lodging, a cure, a lesson, a loan's handling).
    /// Never stocked: a service recipe has a capacity per slot instead of an output.
    Service,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GoodDef {
    pub id: GoodId,
    /// Singular name in the world's own tongue, lower case ("ashmel").
    pub name: String,
    /// A plain gloss a player can read ("a bitter grain", "a seat at a singing-hall").
    pub gloss: String,
    /// What a quantity of 1.0 is ("measure", "bolt", "night").
    pub unit: String,
    pub class: GoodClass,
    /// Distance from the land in production steps (raw = 0).
    pub tier: u8,
    /// How much room and effort a unit takes to store and carry (1 = a day's food for one).
    pub bulk: f32,
    /// Share of a stock lost per day to rot, leak or fade (0 for things that keep).
    pub perish: f32,
    /// Days a durable or tool lasts in ordinary use (0 for other classes).
    pub life_days: f32,
    /// Where in flavour space it sits (meaningful for consumables, durables and services).
    pub taste: Taste,
    /// How far it is a vice: wanted most by the intemperate, habit-forming. 0..=1.
    pub vice: f32,
    /// What having or using one unit does beyond the practice that uses it (see [`Effect`]).
    #[serde(default)]
    pub effects: Vec<Effect>,
    /// Price in the wider world, in coins, and whether the traders who come here carry it at all.
    pub outside_price: f32,
    pub tradeable: bool,
    /// Labour-hours embodied in one unit by the cheapest founding chain (set by the generator's planner);
    /// `base_price` is that at the founding wage plus materials. A reference point, not a rule: firms price as they please.
    pub labour_hours: f32,
    pub base_price: f32,
    /// Seeds for the client's procedural icon.
    pub glyph: Glyph,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Glyph {
    pub shape: u8,
    pub hue: u16,
    pub tone: u8,
    pub mark: u8,
}

// -------------------------------------------------------------- resources

/// Something the land itself holds: a soil, a seam, a spring, a stand of
/// something, a place where the air is thick with whatever it is thick with.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResourceDef {
    pub id: ResourceId,
    pub name: String,
    pub gloss: String,
    /// How it lies on the map: a share of the land, in how many patches, liking what ground.
    pub abundance: f32,
    pub patchiness: f32,
    /// -1 wet lowland .. +1 high dry ground; where it is most often found.
    pub ground: f32,
    /// Does working it use it up (a seam) or does it come back (a soil, a spring)? Units a tile of ground holding it
    /// regains per day (a parcel as many times over as it has tiles of it: `planner::deposit_tiles`), 0 for never.
    pub renewal: f32,
    pub glyph: Glyph,
}

// ----------------------------------------------------------------- skills

/// A craft: something that can be learned and that work asks for.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkillDef {
    pub id: SkillId,
    /// The craft ("glasswork") and what one who follows it is called ("glasswright").
    pub name: String,
    pub role: String,
    /// Days of practice for a fair hand. Common labour is 0: anyone can do it at once.
    pub learn_days: f32,
    /// How far book-learning helps it (0 a knack of the hands, 1 pure scholarship).
    pub bookish: f32,
}

// ---------------------------------------------------------------- recipes

/// A way of making something (or of doing a service for someone).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recipe {
    pub id: RecipeId,
    pub name: String,
    /// The kind of premises it is done in.
    pub building: BuildingTypeId,
    /// A resource the parcel must hold, and how much of it one batch draws.
    #[serde(default)]
    pub site: Option<(ResourceId, f32)>,
    /// Used up per batch.
    pub inputs: Vec<(GoodId, f32)>,
    /// Needed on the premises per station worked; wear out by `1/life_days` per day of use.
    #[serde(default)]
    pub tools: Vec<(GoodId, f32)>,
    /// Hours of each skill per batch. The first entry is the principal craft.
    pub labour: Vec<(SkillId, f32)>,
    /// What a batch yields. More than one entry is joint production (the second and later are by-products).
    /// For a service recipe: the one service good, and the yield is how many customers a batch serves.
    pub outputs: Vec<(GoodId, f32)>,
    /// Hours of overhead a day however little is made: what gives firms a size, and where it is large, natural monopoly.
    pub overhead_hours: f32,
    /// Output multiplier in each season of the year (len = seasons). All 1.0 for work that knows no season.
    pub season: Vec<f32>,
    /// What it does to the neighbourhood per batch (smoke, stench, song, a glow that keeps thieves off).
    #[serde(default)]
    pub nuisance: Vec<Effect>,
    /// Must be known before anyone can use it. None: known at the founding.
    #[serde(default)]
    pub tech: Option<TechId>,
}

// -------------------------------------------------------------- practices

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Venue {
    /// In one's own dwelling (or wherever one is lodging).
    Home,
    /// In someone else's dwelling, as their guest.
    Visit,
    /// At premises of this type, bought from whoever runs them.
    At(BuildingTypeId),
    /// Out of doors in a public place (a square, a green, the wilds).
    Outdoors,
    /// Wherever one happens to be.
    Anywhere,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Company {
    Alone,
    /// With those of the household who are there.
    Household,
    /// With a friend or two.
    Friends,
    /// Among whoever else is there.
    Crowd,
    /// With one's partner, alone together.
    Partner,
}

/// Something a person does with their own time that answers a want: a meal,
/// a night's sleep, an evening's amusement, a rite, a lesson, a cure. A
/// practice is to a household what a recipe is to a firm - goods and hours
/// in, satisfaction out - and it is here that goods are substitutes (two
/// practices answering the same want) or complements (one practice needing both).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Practice {
    pub id: PracticeId,
    /// "a bowl of ashmel", "an evening at the singing-hall", "the turning-day rite".
    pub name: String,
    /// Diary phrasing: "ate a bowl of ashmel", "sang at the hall".
    pub did: String,
    /// The activity line while doing it: "Eating", "Singing at {place}".
    pub doing: String,
    pub venue: Venue,
    pub company: Company,
    /// Used up each time, per person.
    pub inputs: Vec<(GoodId, f32)>,
    /// Durables the household must own to do it at all (a hearth-stone, a loom-harp).
    #[serde(default)]
    pub kit: Vec<GoodId>,
    /// 15-minute slots it takes.
    pub slots: u8,
    /// What it gives, per person, in points on the want's 0..100 scale (see `life`).
    pub yields: Vec<(Want, f32)>,
    pub taste: Taste,
    pub vice: f32,
    /// Hours of the day it may begin in (0..24, `from > to` wraps midnight).
    pub from_hour: f32,
    pub to_hour: f32,
    /// Seasons it is done in (empty = all).
    #[serde(default)]
    pub seasons: Vec<SeasonId>,
    /// Only on the custom's rest days / only on its feast days.
    #[serde(default)]
    pub rest_day_only: bool,
    /// A rite: shared custom whose keeping feeds continuity and community, and whose banning is felt as more than an inconvenience.
    #[serde(default)]
    pub rite: bool,
    /// Youngest and oldest who do it (years).
    pub min_age: f32,
    pub max_age: f32,
    /// A skill it teaches, and how many days' worth of practice one session is.
    #[serde(default)]
    pub teaches: Option<(SkillId, f32)>,
    #[serde(default)]
    pub effects: Vec<Effect>,
    #[serde(default)]
    pub tech: Option<TechId>,
}

// -------------------------------------------------------------- buildings

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildingClass {
    /// People live in its units. One unit: a house. Many: lodgings let by the year.
    Dwelling,
    /// Rooms let by the night to whoever pays (a service recipe sells the nights).
    Lodging,
    /// Things are made here.
    Works,
    /// Open ground that is worked (a field, a grove, a pit, a pool).
    Ground,
    /// Customers come here for a service or to buy.
    Venue,
    /// Goods are kept here.
    Store,
    /// Offices, halls, courts, watch-houses, schools of the state or of anyone.
    Hall,
    /// Serves everyone around it by standing there and being kept up (a well, a wall, a ward-stone, a road-shrine).
    Infra,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BuildingType {
    pub id: BuildingTypeId,
    pub name: String,
    pub gloss: String,
    pub class: BuildingClass,
    /// Footprint in tiles, smallest and largest.
    pub min_size: (u8, u8),
    pub max_size: (u8, u8),
    /// Storeys it may have with what is known at the founding; techs with `Capability::Storeys` raise the limit for all types.
    pub max_storeys: u8,
    /// Units (dwellings, rooms, stalls, work stations) per ten tiles of floor.
    pub units_per_10: f32,
    /// Goods and builder-hours to put up ten tiles of floor, and the craft that builds it.
    pub materials: Vec<(GoodId, f32)>,
    pub build_hours: f32,
    pub builder: SkillId,
    /// Share of its building cost needed in upkeep each year, or it decays.
    pub upkeep: f32,
    /// For `Infra`: what it does for those within `reach` tiles while kept up (0 reach = the whole town).
    #[serde(default)]
    pub serves: Vec<Effect>,
    #[serde(default)]
    pub reach: u16,
    /// How good a place to live or sleep its units are (dwellings and lodgings; feeds Rest and Comfort).
    #[serde(default)]
    pub quality: f32,
    #[serde(default)]
    pub tech: Option<TechId>,
    /// Seeds for the client's procedural drawing: roof, wall, palette, ornament.
    pub style: [u8; 6],
}

// ---------------------------------------------------------------- effects

/// What a thing can do to a person, a place or the town beyond answering a
/// want. This is the vocabulary of the world's stranger properties: the code
/// knows how to apply each kind; a codex decides which exist here, carried by
/// what, at what strength and at what cost. Magnitudes are multipliers
/// (1.0 = no change) or additive shifts as noted. `days` is how long one dose
/// or one application lasts on a person (0 = while present / while kept up).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "effect")]
pub enum Effect {
    /// The want builds (or the need returns) at this multiple of its usual rate. `Rest` at 0.5: half the sleep.
    WantRate { want: Want, factor: f32, days: f32 },
    /// Health restored at once (points), or lost if negative (a poison, a slow harm).
    Heal { points: f32 },
    /// Chance of dying of age or sickness on a given day, multiplied.
    Mortality { factor: f32, days: f32 },
    /// Chance of conceiving, multiplied.
    Fertility { factor: f32, days: f32 },
    /// One of the preferences pushed up or down while it lasts (index into `ALL_PREFS`).
    /// `heritable`: it is the inborn disposition that moves, and children take after it.
    Disposition { pref: u8, shift: f32, days: f32, heritable: bool },
    /// Work done at this multiple of the usual pace (a stimulant) or worse (a stupor).
    Vigour { factor: f32, days: f32 },
    /// Skills learned at this multiple.
    Aptitude { factor: f32, days: f32 },
    /// Getting about at this multiple of walking pace.
    Pace { factor: f32, days: f32 },
    /// What one counts for in a fight (arms, armour, a ward), multiplied.
    Might { factor: f32, days: f32 },
    /// Offences near here (or by or against this person) are noticed at this multiple of the usual chance.
    Watch { factor: f32 },
    /// What is said under it is true: courts and assessments err at this multiple of their usual error.
    Candour { factor: f32 },
    /// Foresight: forecasts read at this multiple of the usual noise.
    Foresight { factor: f32, days: f32 },
    /// Yield of land-work (recipes with a `site`) nearby, multiplied.
    Bounty { factor: f32 },
    /// Stocks kept nearby perish at this multiple of their usual rate.
    Keeping { factor: f32 },
    /// The neighbourhood is this much more (or less, if below 1) pleasant to live in: feeds the Comfort of those dwelling within reach, and what land there is worth.
    Amenity { factor: f32 },
    /// Harm from a hazard is multiplied (0.3 = seven tenths averted).
    Shield { hazard: HazardId, factor: f32 },
    /// Sickness passes between people nearby at this multiple.
    Contagion { factor: f32 },
}

// ---------------------------------------------------------------- hazards

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HazardKind {
    /// Land-work fails over a tract: a season's yield cut.
    Blight,
    /// People fall sick and pass it on.
    Sickness,
    /// Buildings burn (or crumble, or are eaten) and stocks with them.
    Ruin,
    /// Low or exposed ground is overrun for some days: travel and work stop there, stocks spoil.
    Inundation,
    /// Something comes from outside and takes: stocks, coin, lives. Met by might.
    Incursion,
    /// The world's stranger weather: dispositions, vigour or sleep disturbed town-wide for a time.
    Derangement,
}

/// Something that goes wrong on this world from time to time. Private
/// precaution helps a little; what really blunts a hazard is usually
/// something that protects everyone at once and that nobody can be made to
/// pay for by being left out - the standing reason for a common purse.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HazardDef {
    pub id: HazardId,
    pub name: String,
    pub gloss: String,
    pub kind: HazardKind,
    /// Chance per day in each season of the year (len = seasons).
    pub chance: Vec<f32>,
    /// 0..=1: the share of what is exposed that an unblunted strike harms.
    pub severity: f32,
    pub days: u8,
    /// For `Blight`: the resources it strikes. For `Inundation`: ground below this height (-1..1).
    #[serde(default)]
    pub strikes: Vec<ResourceId>,
    #[serde(default)]
    pub below: f32,
    /// For `Derangement`: what it does to everyone while it lasts.
    #[serde(default)]
    pub deranges: Vec<Effect>,
}

// ------------------------------------------------------------------ techs

/// What the town as a body is able to do, by degrees. Mechanics that are not
/// goods read these levels (`Codex::capability`). Every world starts each at
/// level 0 or 1 as generated and may or may not hold techs that raise them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(usize)]
pub enum Capability {
    /// Storeys a building may have: 1 + level.
    Storeys = 0,
    /// Keeping accounts: how well a lender can tell a good risk, a firm run many premises, a treasury audit.
    Reckoning,
    /// Keeping records of people and property: what registries and assessments can know, and how cheaply.
    Records,
    /// Sending word: how fast news, prices and orders travel; how large a body can act as one.
    Word,
    /// Moving bulk: what it costs to carry goods across town and to and from the world outside.
    Carriage,
    /// Keeping things: stocks perish more slowly.
    Storage,
    /// Tending the sick.
    Healing,
    /// Teaching.
    Teaching,
    /// Arms and their use.
    Arms,
    /// Watching: what a watcher sees and how far.
    Watching,
    /// Building: hours to put up a given floor.
    Raising,
    /// Making more of the makers: how far a firm's overhead spreads (large works become possible).
    Works,
}
pub const N_CAPABILITY: usize = 12;
pub const ALL_CAPABILITIES: [Capability; N_CAPABILITY] = [
    Capability::Storeys, Capability::Reckoning, Capability::Records, Capability::Word, Capability::Carriage, Capability::Storage,
    Capability::Healing, Capability::Teaching, Capability::Arms, Capability::Watching, Capability::Raising, Capability::Works,
];
impl Capability {
    pub fn name(self) -> &'static str {
        ["storeys", "reckoning", "records", "word", "carriage", "storage", "healing", "teaching", "arms", "watching", "raising", "works"][self as usize]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "grants")]
pub enum TechGrant {
    Recipe { recipe: RecipeId },
    Practice { practice: PracticeId },
    Building { building: BuildingTypeId },
    /// An existing recipe yields this multiple from now on.
    Yield { recipe: RecipeId, factor: f32 },
    /// An existing recipe needs this multiple of an input (0.7 = thrift).
    Thrift { recipe: RecipeId, good: GoodId, factor: f32 },
    /// A capability rises by this many levels.
    Capability { capability: Capability, levels: u8 },
    /// A hazard's harm is multiplied town-wide for good.
    Shield { hazard: HazardId, factor: f32 },
    /// Something true of the whole town from now on.
    Standing { effect: Effect },
}

/// A discipline people can study and money can be put into.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FieldDef {
    pub id: FieldId,
    pub name: String,
    pub gloss: String,
    /// The craft whose practitioners advance it.
    pub scholars: SkillId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TechDef {
    pub id: TechId,
    pub name: String,
    pub gloss: String,
    pub field: FieldId,
    pub requires: Vec<TechId>,
    /// Scholar-days of work it truly takes. Hidden from everyone in the town: what they see is `guess`.
    pub cost: f32,
    /// What the town's scholars reckon it will take: wrong by up to a factor of three either way at first,
    /// drawn toward the truth as `progress` accumulates. Research (the module) maintains it.
    pub guess: f32,
    /// What it grants, truly, and how much of that is plain before it is found (0 = only "something in <field>", 1 = exactly).
    pub grants: Vec<TechGrant>,
    pub clarity: f32,
    /// Materials used up per scholar-day spent on it.
    #[serde(default)]
    pub materials: Vec<(GoodId, f32)>,
    /// Scholar-days done so far.
    #[serde(default)]
    pub progress: f32,
}

// ---------------------------------------------------------------- seasons

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SeasonDef {
    pub id: SeasonId,
    pub name: String,
    /// First day of the year it covers (0-based) and how many days.
    pub start: u16,
    pub days: u16,
    /// -1 bitter .. +1 sweltering: drives how much keeping warm (or cool) a household needs.
    pub harshness: f32,
    /// Getting about, as a multiple of the usual pace.
    pub going: f32,
}

// ---------------------------------------------------------------- culture

/// The customs and the tongue of the place.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Culture {
    /// Names of the seven days, and which of them are days of rest by custom (possibly none).
    pub weekdays: Vec<String>,
    pub rest_days: Vec<u8>,
    /// What they call their coin, their town's chief, a district, a household, the place itself.
    pub coin: String,
    pub people_name: String,
    /// Sound tables for making names (see `gen::names`).
    pub tongue: Tongue,
    /// Usual hours: when people here rise, when work starts and ends, when they sup.
    pub rise: f32,
    pub work_from: f32,
    pub work_to: f32,
    pub sup: f32,
    /// Meals in a day by custom.
    pub meals: u8,
    /// What a customary meal does for hunger, in points of sustenance (0: the day's fall shared over the meals).
    #[serde(default)]
    pub meal: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Tongue {
    pub onsets: Vec<String>,
    pub vowels: Vec<String>,
    pub codas: Vec<String>,
    /// Endings for given names (two sets, used by sex), family names, places, and for crafts' role nouns.
    pub given_a: Vec<String>,
    pub given_b: Vec<String>,
    pub family: Vec<String>,
    pub place: Vec<String>,
    pub role: Vec<String>,
}

// ------------------------------------------------------------------ trade

/// The world outside: who comes to trade, how often, and how much they can carry.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Outside {
    /// What the traders are called and how they come ("the salt-barges").
    pub name: String,
    /// A call every this many days, staying this many.
    pub every_days: u16,
    pub stay_days: u16,
    /// Bulk they can bring in and take out per call, per hundred townspeople.
    pub capacity: f32,
    /// They buy at `outside_price * buy` and sell at `outside_price * sell` (carriage capability narrows the gap).
    pub buy: f32,
    pub sell: f32,
}

// ------------------------------------------------------------------ codex

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Codex {
    pub seed: u64,
    pub goods: Vec<GoodDef>,
    pub resources: Vec<ResourceDef>,
    pub skills: Vec<SkillDef>,
    pub recipes: Vec<Recipe>,
    pub practices: Vec<Practice>,
    pub buildings: Vec<BuildingType>,
    pub fields: Vec<FieldDef>,
    pub techs: Vec<TechDef>,
    pub hazards: Vec<HazardDef>,
    pub seasons: Vec<SeasonDef>,
    pub culture: Culture,
    pub outside: Outside,

    /// Which techs are known (indexed by `TechId`).
    pub known: Vec<bool>,
    /// Current level of each capability (founding level plus what known techs have added).
    pub capability: [u8; N_CAPABILITY],
    /// Current multiplier on each recipe's yield from known techs (indexed by `RecipeId`), and on particular inputs.
    pub yield_of: Vec<f32>,
    pub thrift_of: Vec<(RecipeId, GoodId, f32)>,

    /// Common labour: the skill everyone has (always `SkillId(0)`), and the builder's and the scholar's crafts are found through types.
    pub common: SkillId,
    /// The dwelling type a founding household lives in, the hall of government, the watch-house, the lock-up, the market ground:
    /// the few building types the institutions need to find. All generated like any other; these are just pointers to them.
    pub landmarks: Landmarks,
    /// Founding plan: how many stations of each recipe a town of a thousand needs to feed, house and amuse itself
    /// with some to spare (the generator's planner; `worldgen` scales it to the town's size).
    pub founding: Vec<(RecipeId, f32)>,
    /// The founding wage for an hour of common labour, in coins: the yardstick `base_price` was reckoned in.
    pub base_wage: f32,
    /// Points each want falls by in a day on this world (indexed by `Want as usize`): the rates the generator
    /// sized its practices' yields and the founding plan against. A world where company fades fast is one
    /// whose people spend more of their evenings seeking it.
    #[serde(default)]
    pub want_fall: [f32; N_WANT],
    /// The service that is a loan's handling on this world. Whoever can run a recipe that yields it
    /// (in the premises that recipe names, once any tech it needs is known) can keep accounts: take deposits and lend.
    #[serde(default)]
    pub lending: Option<GoodId>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Landmarks {
    pub house: BuildingTypeId,
    pub hall: BuildingTypeId,
    pub watch_house: BuildingTypeId,
    pub market: BuildingTypeId,
    pub square: BuildingTypeId,
    pub green: BuildingTypeId,
    pub school: BuildingTypeId,
    pub store: BuildingTypeId,
}

impl Codex {
    #[inline] pub fn good(&self, g: GoodId) -> &GoodDef { &self.goods[g.ix()] }
    #[inline] pub fn recipe(&self, r: RecipeId) -> &Recipe { &self.recipes[r.ix()] }
    #[inline] pub fn practice(&self, p: PracticeId) -> &Practice { &self.practices[p.ix()] }
    #[inline] pub fn skill(&self, s: SkillId) -> &SkillDef { &self.skills[s.ix()] }
    #[inline] pub fn building(&self, b: BuildingTypeId) -> &BuildingType { &self.buildings[b.ix()] }
    #[inline] pub fn tech(&self, t: TechId) -> &TechDef { &self.techs[t.ix()] }
    #[inline] pub fn n_goods(&self) -> usize { self.goods.len() }
    #[inline] pub fn level(&self, c: Capability) -> u8 { self.capability[c as usize] }
    /// Is this (optional) tech requirement met?
    #[inline] pub fn has(&self, t: Option<TechId>) -> bool { t.map(|t| self.known.get(t.ix()).copied().unwrap_or(false)).unwrap_or(true) }
    /// The season a day of the year (0-based) falls in.
    pub fn season_on(&self, day_of_year: u32) -> SeasonId {
        self.seasons.iter().find(|s| (day_of_year as u16) >= s.start && (day_of_year as u16) < s.start + s.days).map(|s| s.id).unwrap_or_default()
    }
    /// Look a thing up by the name a statute or a player would use (case and plural-insensitive on the last `s`).
    pub fn good_named(&self, name: &str) -> Option<GoodId> { let n = norm(name); self.goods.iter().find(|g| is_norm(&g.name, &n)).map(|g| g.id) }
    pub fn recipe_named(&self, name: &str) -> Option<RecipeId> { let n = norm(name); self.recipes.iter().find(|g| is_norm(&g.name, &n)).map(|g| g.id) }
    pub fn practice_named(&self, name: &str) -> Option<PracticeId> { let n = norm(name); self.practices.iter().find(|g| is_norm(&g.name, &n)).map(|g| g.id) }
    pub fn skill_named(&self, name: &str) -> Option<SkillId> { let n = norm(name); self.skills.iter().find(|g| is_norm(&g.name, &n) || is_norm(&g.role, &n)).map(|g| g.id) }
    pub fn building_named(&self, name: &str) -> Option<BuildingTypeId> { let n = norm(name); self.buildings.iter().find(|g| is_norm(&g.name, &n)).map(|g| g.id) }
    pub fn field_named(&self, name: &str) -> Option<FieldId> { let n = norm(name); self.fields.iter().find(|g| is_norm(&g.name, &n)).map(|g| g.id) }
    pub fn tech_named(&self, name: &str) -> Option<TechId> { let n = norm(name); self.techs.iter().find(|g| is_norm(&g.name, &n)).map(|g| g.id) }
    pub fn hazard_named(&self, name: &str) -> Option<HazardId> { let n = norm(name); self.hazards.iter().find(|g| is_norm(&g.name, &n)).map(|g| g.id) }
}

fn norm(s: &str) -> String {
    let t = s.trim().to_lowercase().replace(['_', '-'], " ");
    t.strip_suffix('s').map(|x| x.to_string()).unwrap_or(t)
}

/// `norm(s) == n`, for `n` already normalised: without making a string when `s` is plain ASCII (as the codex's own
/// names are; a lookup by name compares against every entry, and scopes look names up as they are evaluated).
fn is_norm(s: &str, n: &str) -> bool {
    if !s.is_ascii() { return norm(s) == n; }
    // (What `char::is_whitespace` holds to be white among the ASCII characters.)
    let white = |b: &u8| matches!(*b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r');
    let b = s.as_bytes();
    let (Some(i), Some(j)) = (b.iter().position(|x| !white(x)), b.iter().rposition(|x| !white(x))) else { return n.is_empty() };
    let t = &b[i..=j];
    if t.len() != n.len() && t.len() != n.len() + 1 { return false; }
    let low = |b: u8| match b.to_ascii_lowercase() { b'_' | b'-' => b' ', x => x };
    let len = if t.last().is_some_and(|b| low(*b) == b's') { t.len() - 1 } else { t.len() };
    len == n.len() && t[..len].iter().zip(n.as_bytes()).all(|(a, b)| low(*a) == *b)
}

// ------------------------------------------------- additions for the core
//
// Small conveniences the core data model and the scopes need. Nothing above
// is changed by them; they only read the tables.

impl GoodClass {
    pub fn name(self) -> &'static str { match self { GoodClass::Raw => "raw", GoodClass::Material => "material", GoodClass::Consumable => "consumable", GoodClass::Durable => "durable", GoodClass::Tool => "tool", GoodClass::Service => "service" } }
}
pub const ALL_BUILDING_CLASSES: [BuildingClass; 8] = [BuildingClass::Dwelling, BuildingClass::Lodging, BuildingClass::Works, BuildingClass::Ground, BuildingClass::Venue, BuildingClass::Store, BuildingClass::Hall, BuildingClass::Infra];
impl BuildingClass {
    pub fn name(self) -> &'static str {
        match self { BuildingClass::Dwelling => "dwelling", BuildingClass::Lodging => "lodging", BuildingClass::Works => "works", BuildingClass::Ground => "ground", BuildingClass::Venue => "venue", BuildingClass::Store => "store", BuildingClass::Hall => "hall", BuildingClass::Infra => "infra" }
    }
    pub fn from_name(s: &str) -> Option<BuildingClass> { let n = norm(s); ALL_BUILDING_CLASSES.iter().copied().find(|c| norm(c.name()) == n) }
}
impl HazardKind {
    pub fn name(self) -> &'static str { match self { HazardKind::Blight => "blight", HazardKind::Sickness => "sickness", HazardKind::Ruin => "ruin", HazardKind::Inundation => "inundation", HazardKind::Incursion => "incursion", HazardKind::Derangement => "derangement" } }
}
impl Capability {
    pub fn from_name(s: &str) -> Option<Capability> { let n = s.trim().to_lowercase(); ALL_CAPABILITIES.iter().copied().find(|c| c.name() == n) }
}

impl Codex {
    #[inline] pub fn resource(&self, r: ResourceId) -> &ResourceDef { &self.resources[r.ix()] }
    #[inline] pub fn hazard(&self, h: HazardId) -> &HazardDef { &self.hazards[h.ix()] }
    #[inline] pub fn field(&self, f: FieldId) -> &FieldDef { &self.fields[f.ix()] }
    pub fn resource_named(&self, name: &str) -> Option<ResourceId> { let n = norm(name); self.resources.iter().find(|g| is_norm(&g.name, &n)).map(|g| g.id) }
    pub fn season_named(&self, name: &str) -> Option<SeasonId> { let n = norm(name); self.seasons.iter().find(|g| is_norm(&g.name, &n)).map(|g| g.id) }
    /// Is this recipe / practice / building type usable with what the town knows?
    pub fn recipe_known(&self, r: RecipeId) -> bool { self.recipes.get(r.ix()).is_some_and(|x| self.has(x.tech)) }
    pub fn practice_known(&self, p: PracticeId) -> bool { self.practices.get(p.ix()).is_some_and(|x| self.has(x.tech)) }
    pub fn building_known(&self, b: BuildingTypeId) -> bool { self.buildings.get(b.ix()).is_some_and(|x| self.has(x.tech)) }
    /// The multiple of an input a recipe needs with what is known (1.0 where no thrift has been found).
    pub fn thrift(&self, r: RecipeId, g: GoodId) -> f32 { self.thrift_of.iter().filter(|(rr, gg, _)| *rr == r && *gg == g).map(|(_, _, f)| *f).product() }
    /// What a recipe yields with what is known, as a multiple (1.0 where nothing has been found).
    pub fn yield_now(&self, r: RecipeId) -> f32 { self.yield_of.get(r.ix()).copied().filter(|y| *y > 0.0).unwrap_or(1.0) }
    /// Coins to put up ten tiles of floor of a building type at the base prices and the base wage.
    pub fn build_cost(&self, b: BuildingTypeId) -> f32 {
        let Some(t) = self.buildings.get(b.ix()) else { return 0.0 };
        t.materials.iter().map(|(g, q)| self.goods.get(g.ix()).map(|d| d.base_price).unwrap_or(0.0) * q).sum::<f32>() + t.build_hours * self.base_wage
    }
    /// How much a recipe troubles its neighbours, as one number: how far it lowers the pleasantness of the
    /// place (`Effect::Amenity` below 1) plus how far it spreads sickness (`Effect::Contagion` above 1), per batch.
    /// What a zone's `nuisance_max` is measured against.
    pub fn nuisance_of(&self, r: RecipeId) -> f32 {
        let Some(x) = self.recipes.get(r.ix()) else { return 0.0 };
        x.nuisance.iter().map(|e| match e { Effect::Amenity { factor } => (1.0 - factor).max(0.0), Effect::Contagion { factor } => (factor - 1.0).max(0.0), _ => 0.0 }).sum()
    }
    /// What one who follows a craft is called ("glasswright"); "hand" for a craft the codex does not hold.
    pub fn role_of(&self, s: SkillId) -> &str { self.skills.get(s.ix()).map(|d| d.role.as_str()).unwrap_or("hand") }
}

#[cfg(test)]
mod name_tests {
    use super::*;

    #[test]
    fn a_name_is_matched_as_its_normal_form_is() {
        let names = ["bread", "Bread", " Breads ", "BREADS", "salt-fish", "salt_fish", "Salt Fishes", "s", "S", "", " ", "ss", "glass", "glasses", "\u{b}loaves\t", "fish-", "\u{d6}lbrot", "\u{3a3}\u{39f}\u{3a6}\u{399}\u{391}\u{3a3}", "caf\u{e9}"];
        for a in names { for b in names { assert_eq!(is_norm(a, &norm(b)), norm(a) == norm(b), "{a:?} against {b:?}"); } }
    }
}
