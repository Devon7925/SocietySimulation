//! The law format. A [`Statute`] is a list of [`Clause`]s; this is what the
//! law-drafting model compiles English into, what townspeople in office
//! generate when they legislate, and what the simulation executes.
//!
//! Everything here is plain serde data with lenient defaults, so a drafter may
//! omit fields that do not matter. `law::validate` checks a draft and explains
//! what is wrong in words a drafter can act on; `law::describe` turns a
//! statute back into plain English.
//!
//! Expressions (type [`Expr`]) are strings in the language of `crate::expr`,
//! evaluated against the scopes defined in `crate::scope`.
//!
//! **Things of the world are named, never numbered.** A statute refers to a
//! good, a recipe, a practice, a craft, a building type, a field of study, a
//! hazard, a district, an office or a body by the name it bears in this world
//! (`Codex::*_named`, `Polity::*_by_name`), as a string. `law::validate`
//! resolves every such name and refuses a draft that names nothing. The same
//! statute text therefore means nothing on another world, which is as it
//! should be. In expressions the same names appear as string literals
//! (`good == "ashmel"`).
//!
//! **Units.** Coins. Wages in statutes are coins per HOUR (as engagements
//! are); salaries of offices, stipends and budgets are coins per day; rents
//! are coins per day; interest is a rate per day.
use crate::polity::Actor;
use crate::types::*;
use serde::{Deserialize, Deserializer, Serialize};

pub type Expr = String;

fn t() -> Expr { "true".to_string() }
fn zero() -> Expr { "0".to_string() }
fn one() -> Expr { "1".to_string() }
fn half() -> f32 { 0.5 }
fn yes() -> bool { true }
fn adult() -> Expr { "is_adult".to_string() }
/// A string field that also accepts `null` (as an older draft's "no particular good").
fn lenient_string<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> { Ok(Option::<String>::deserialize(d)?.unwrap_or_default()) }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatuteStatus {
    #[default]
    Draft,
    Pending,
    Active,
    Repealed,
    Rejected,
    // constitution:
    /// In force but suspended by another statute (`Clause::Suspend`): it binds nobody until the suspension ends.
    Suspended,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StatuteStats {
    /// Coins collected (taxes, fees, fines) since enactment.
    pub revenue: f32,
    /// Coins paid out (transfers, subsidies, bounties, salaries it created).
    pub paid_out: f32,
    pub offences: u32,
    /// Times someone wanted to do what it forbids and held back.
    pub refrained: u32,
    pub reported: u32,
    pub punished: u32,
    pub fines: f32,
    /// Tax known to have been hidden and never recovered.
    pub evaded: f32,
    pub bribes: u32,
    /// Enforcers who saw an offence and chose to let it pass.
    pub ignored: u32,
    pub today_offences: u32,
    pub today_refrained: u32,
    /// Smoothed share of occasions on which the rule was broken rather than kept (0..=1).
    pub flout_rate: f32,
    /// Mean opinion of the statute among adults, -1..=1 (refreshed daily).
    pub approval: f32,
    /// Coins its transfers have owed since enactment (paid or not; arrears are owed once, when they first fall due).
    pub owed: f32,
    /// Coins its transfers have paid since enactment, arrears included: against `owed`, what was kept.
    pub transfers_paid: f32,
    /// What its transfers owe a day, lately (smoothed over its last few payments; a weekly one's spread over the
    /// week): its claim on what the treasury pays out, when that is shared pro rata.
    pub owed_day: f32,
    /// The share of what its transfers promise that goes unpaid for want of funds (0..=1): for a bill, what was
    /// reckoned when it was introduced from the treasury's books (`law::expected_unpaid`); once in force, what
    /// has gone unpaid lately (smoothed over about a week of payments), or for transfers whose shortfall is owed
    /// as arrears, what of all they have owed is still unpaid. First-order readings of it count only what will
    /// be paid.
    pub unpaid: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Statute {
    #[serde(default)]
    pub id: StatuteId,
    pub title: String,
    /// One or two plain sentences on what it does.
    #[serde(default)]
    pub summary: String,
    /// The words it was proposed in.
    #[serde(default)]
    pub text: String,
    /// Name of the jurisdiction it applies in: "" for the whole town, or a district's name.
    #[serde(default)]
    pub jurisdiction: String,
    pub clauses: Vec<Clause>,
    /// Parts of the proposal the mechanics cannot express.
    #[serde(default)]
    pub unmodeled: Vec<String>,
    #[serde(default)]
    pub notes: String,

    // --- lifecycle, managed by the simulation ---
    #[serde(default)]
    pub jur: JurId,
    #[serde(default)]
    pub status: StatuteStatus,
    #[serde(default)]
    pub proposed_day: i32,
    #[serde(default)]
    pub enacted_day: Option<i32>,
    #[serde(default)]
    pub repealed_day: Option<i32>,
    #[serde(default)]
    pub sponsor: Option<Actor>,
    /// How it became law: "decree", "vote of the Council", "referendum", "uprising"...
    #[serde(default)]
    pub passed_by: String,
    /// Clauses a reviewing court has struck (indices into `clauses`): they stand in the text and bind nobody.
    #[serde(default)]
    pub struck: Vec<u32>,
    #[serde(default)]
    pub stats: StatuteStats,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Clause {
    /// Forbid or require an action.
    Conduct(Conduct),
    /// A tax, fee, toll or tariff.
    Levy(Levy),
    /// A regular payment from the treasury to people.
    Transfer(Transfer),
    /// The treasury pays part of the price of something.
    Subsidy(Subsidy),
    /// A legal minimum or maximum price, wage, rent or rate of interest.
    Price(PriceRule),
    /// A legal status (licence, rank, class, registration) and how it is gained and lost.
    Status(StatusRule),
    /// When something happens or on a schedule, do things. The general-purpose mechanism.
    Event(EventRule),
    /// A one-off change of ownership carried out when the statute takes effect.
    Property(PropertyTransfer),
    /// Create or replace an office (by name).
    Office(OfficeDef),
    /// Create or replace a deliberative body (by name).
    Body(BodyDef),
    /// How laws are made in this jurisdiction.
    Procedure(ProcedureDef),
    /// Create or replace an enforcement unit (by name). An `Agency` with an `enforce` task says the same thing more
    /// generally; this is kept because it is the plain way to write a watch. `law::enact` treats it as `AgencyDef::from_unit`.
    Unit(UnitDef),
    /// Switch a tool of detection on or off.
    Instrument(InstrumentDef),
    /// How guilt is decided, and whether the court may review statutes.
    Court(CourtDef),
    /// The jurisdiction employs clerks, who audit taxes and keep its registers. `wage` is coins per hour (0 = the going
    /// wage). Generalised by `Agency` with a `clerk` task (`AgencyDef::from_clerks`); kept as the plain way to write it.
    Clerks { count: u32, #[serde(default)] wage: f32 },
    /// An examination that measures something about a person, imperfectly, and puts the result on record.
    Assessment(AssessmentDef),
    /// Abolish an office, body, unit, agency or party by name.
    Abolish { name: String },
    /// Fund research. `field` names one of this world's fields of study (its scholars choose what to work at) or one
    /// particular discovery to aim for, by name. Generalised by `Agency` with a `research` task (`AgencyDef::from_research`).
    Research { field: String, per_day: f32 },
    /// The state offers jobs on public works. Generalised by `Agency` with `upkeep` / `build` tasks (`AgencyDef::from_public_works`).
    PublicWorks(PublicWorks),
    /// Strike new coin into the treasury.
    Mint { amount: f32, #[serde(default)] period: Period },
    /// Strike statutes from the book.
    Repeal { statutes: Vec<StatuteId> },
    /// A purely symbolic act.
    Declaration { text: String, #[serde(default)] rename_town: String },
    /// What may be built, and what use made of buildings, on the parcels it covers.
    Zone(ZoneDef),
    /// Create, merge or redraw the districts under a jurisdiction.
    Districts(DistrictsDef),
    /// Create or replace (by name) a body of the state with a mandate: keep up works, run recipes, build, hold
    /// stocks, hand out goods, lend, enforce, keep registers, study.
    Agency(AgencyDef),
    /// A production order binding the firms it names.
    Plan(PlanDef),
    /// What a level of government may legislate about.
    Competence(CompetenceDef),
    /// Something no statute may do. Only in a constitutional statute.
    Right(RightDef),
    // integration:
    /// A legal reserve: the share of what each bank it covers owes its depositors that it must keep in its till,
    /// lending none of it.
    Reserve(ReserveRule),
    /// The treasury borrows: it issues notes on stated terms to those who will (or, a forced loan, must) lend.
    Borrow(Borrowing),
    // constitution:
    /// Suspend statutes in force - a state of emergency, martial law, rights set aside: while this clause binds
    /// (and for at most `days`, if more than 0), what the named statutes require, forbid, levy, pay and protect
    /// binds nobody; the offices, bodies, agencies and procedures they set up stand. They bind again when the
    /// suspension ends: its days run out, or this statute lapses or is repealed. Changes the frame of government.
    Suspend { statutes: Vec<StatuteId>, #[serde(default)] days: u32 },
    /// A sunset: the statute lapses `days` after it comes into force. It is struck from the book, and the offices
    /// and bodies it created go with it (an emergency commissioner, a temporary council).
    Lapse { days: u32 },
    // parties:
    /// A party made by law, or a charter given to the party of that name: who it admits, the office whose holder
    /// leads it, the body that is its organ (choosing its list, its nominees and, with no leading office, its
    /// leader). A party made by law stands while the statute does, though nobody has joined it yet.
    Party(PartyDef),
    /// The law of parties: registration, bans, a closed list of lawful parties, whether only parties' nominees may
    /// stand, and a party whose organ vets every candidate.
    Parties(PartyLaw),
}
impl Clause {
    /// The clause's kind, as its JSON `type` (what a `Matter` names).
    pub fn kind(&self) -> &'static str {
        match self {
            Clause::Conduct(_) => "conduct", Clause::Levy(_) => "levy", Clause::Transfer(_) => "transfer", Clause::Subsidy(_) => "subsidy", Clause::Price(_) => "price", Clause::Status(_) => "status",
            Clause::Event(_) => "event", Clause::Property(_) => "property", Clause::Office(_) => "office", Clause::Body(_) => "body", Clause::Procedure(_) => "procedure", Clause::Unit(_) => "unit",
            Clause::Instrument(_) => "instrument", Clause::Court(_) => "court", Clause::Clerks { .. } => "clerks", Clause::Assessment(_) => "assessment", Clause::Abolish { .. } => "abolish",
            Clause::Research { .. } => "research", Clause::PublicWorks(_) => "public_works", Clause::Mint { .. } => "mint", Clause::Repeal { .. } => "repeal", Clause::Declaration { .. } => "declaration",
            Clause::Zone(_) => "zone", Clause::Districts(_) => "districts", Clause::Agency(_) => "agency", Clause::Plan(_) => "plan", Clause::Competence(_) => "competence", Clause::Right(_) => "right",
            Clause::Reserve(_) => "reserve", Clause::Borrow(_) => "borrow", Clause::Suspend { .. } => "suspend", Clause::Lapse { .. } => "lapse",
            Clause::Party(_) => "party", Clause::Parties(_) => "parties",
        }
    }
}
/// Every clause kind, as `Clause::kind` gives them.
pub const CLAUSE_KINDS: [&str; 34] = [
    "conduct", "levy", "transfer", "subsidy", "price", "status", "event", "property", "office", "body", "procedure", "unit", "instrument", "court", "clerks", "assessment", "abolish",
    "research", "public_works", "mint", "repeal", "declaration", "zone", "districts", "agency", "plan", "competence", "right", "reserve", "borrow", "suspend", "lapse",
    "party", "parties",
];

// ---------------------------------------------------------------- parties

/// A party made or chartered by law (`Clause::Party`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PartyDef {
    pub name: String,
    /// Who may join it (person scope; "" = anyone).
    #[serde(default)]
    pub admits: Expr,
    /// An office whose holder leads it, and is enrolled in it ("" = its members' or organ's choice).
    #[serde(default)]
    pub leader: String,
    /// A body whose members order its list, choose its nominees and, with no `leader` office, its leader
    /// ("" = its members, by their regard for one another).
    #[serde(default)]
    pub organ: String,
}

/// Who may stand for elected seats, as far as parties go (`PartyLaw::stand`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartyStanding {
    /// Anyone the candidacy rule allows; each party puts up no more of its members than there are seats.
    #[default]
    Open,
    /// Only the nominees of registered parties.
    Parties,
}

/// The law of parties (`Clause::Parties`). Several such clauses in force combine: bans and lists add up, the
/// strictest registration and standing rule hold, and the first vetting party named does the vetting.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PartyLaw {
    /// Registration: a party with fewer members may not put up candidates or lists (parties chartered by law are
    /// registered whatever their numbers).
    #[serde(default)]
    pub min_members: u32,
    /// Registration: nor may one founded fewer days ago.
    #[serde(default)]
    pub min_days: u32,
    /// Parties dissolved and forbidden, by name.
    #[serde(default)]
    pub ban: Vec<String>,
    /// If any are named, the only lawful parties: every other is dissolved and none may be founded (a one-party
    /// state names one).
    #[serde(default)]
    pub only: Vec<String>,
    #[serde(default)]
    pub stand: PartyStanding,
    /// A party whose organ (or, wanting one, its leader) must approve every candidate for an elected seat:
    /// its own nominees pass, others only if its judges find them of like mind.
    #[serde(default)]
    pub vet: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Period { #[default] Once, Day, Week, Year }

// ---------------------------------------------------------------- conduct

/// Every kind of act a person or a firm takes that the law can speak to. A
/// firm's acts are done by its manager, with `Act::firm` set.
///
/// The kinds are general; *which* good, recipe, practice, building or
/// district is meant is said in the clause's `when` (`good == "..."`,
/// `practice == "..."`, `district == "..."`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    // ---- things done of one's own accord (usually forbidden, conditionally)
    /// Buy a good or a service (`good`, `price`, `quantity`).
    Buy,
    Sell,
    /// Work a recipe (`recipe`; `good` is its principal output).
    Produce,
    /// Use up a good (`good`), whatever the practice.
    Consume,
    /// Do a practice (`practice`): a pastime, a rite, a lesson, a cure. May also be required.
    #[serde(alias = "practice")]
    Practise,
    /// Put up a building (`building` is its type; `parcel.*` where).
    Build,
    /// Let a unit to a tenant (`price` is the rent per day).
    Let,
    /// Take a room by the night, or take in or stay as a guest.
    Lodge,
    /// Lend coin (`price` is the daily rate, `quantity` the sum).
    Lend,
    Borrow,
    /// Take someone on (`worker.*`, `act_wage`, `skill`).
    #[serde(alias = "hire")]
    Employ,
    /// Work for pay (`hours_today`, `act_wage`, `skill`).
    Work,
    BeOutside,
    /// Enter a place (by district, by place, by type of building).
    #[serde(alias = "enter")]
    Visit,
    /// Make one's home somewhere (`district`, `building`).
    Dwell,
    Protest,
    /// Come to own land, a building or a firm (`units_owned` after the act; `share_of_market` for a firm's good).
    #[serde(alias = "own")]
    OwnProperty,
    Emigrate,
    Immigrate,
    HaveChild,
    Marry,
    Steal,
    /// Gather from land one does not own.
    Forage,
    /// Offer coin to someone in office to decide one's way.
    Bribe,
    StandForOffice,
    Petition,
    /// Found a standing association that puts up candidates, or join one.
    FoundParty,
    JoinParty,
    // ---- things people must be made to do (required)
    /// Take lessons (children, usually): any practice that teaches, at a hall of the landmark school type.
    #[serde(alias = "learn")]
    AttendSchool,
    /// Hold at least one engagement.
    HoldJob,
    PublicLabor,
    Attend,
    /// Cast a ballot when one is theirs to cast (compulsory voting is `require vote`).
    Vote,
    Inform,
    // law: the official's side of a bribe (`other` is the payer). `Bribe` is the payer's.
    /// Take coin from someone to decide their way (`worker.*` / `subject.*` is the payer, `amount` what is offered).
    #[serde(alias = "accept_bribe")]
    TakeBribe,
    // integration:
    /// End a marriage (`other` is the spouse). Formerly `Marry` with a negative gain.
    Divorce,
}
pub const ALL_ACTIONS: [Action; 36] = [
    Action::Buy, Action::Sell, Action::Produce, Action::Consume, Action::Practise, Action::Build, Action::Let, Action::Lodge, Action::Lend, Action::Borrow, Action::Employ, Action::Work,
    Action::BeOutside, Action::Visit, Action::Dwell, Action::Protest, Action::OwnProperty, Action::Emigrate, Action::Immigrate, Action::HaveChild, Action::Marry, Action::Steal, Action::Forage,
    Action::Bribe, Action::StandForOffice, Action::Petition, Action::FoundParty, Action::JoinParty, Action::AttendSchool, Action::HoldJob, Action::PublicLabor, Action::Attend, Action::Vote, Action::Inform,
    Action::TakeBribe, Action::Divorce,
];
impl Action {
    pub fn name(self) -> &'static str {
        match self {
            Action::Buy => "buy", Action::Sell => "sell", Action::Produce => "produce", Action::Consume => "consume", Action::Practise => "practise", Action::Build => "build", Action::Let => "let",
            Action::Lodge => "lodge", Action::Lend => "lend", Action::Borrow => "borrow", Action::Employ => "employ", Action::Work => "work",
            Action::BeOutside => "be_outside", Action::Visit => "visit", Action::Dwell => "dwell", Action::Protest => "protest", Action::OwnProperty => "own_property", Action::Emigrate => "emigrate",
            Action::Immigrate => "immigrate", Action::HaveChild => "have_child", Action::Marry => "marry", Action::Steal => "steal", Action::Forage => "forage",
            Action::Bribe => "bribe", Action::StandForOffice => "stand_for_office", Action::Petition => "petition", Action::FoundParty => "found_party", Action::JoinParty => "join_party",
            Action::AttendSchool => "attend_school", Action::HoldJob => "hold_job", Action::PublicLabor => "public_labor", Action::Attend => "attend", Action::Vote => "vote", Action::Inform => "inform",
            Action::TakeBribe => "take_bribe", Action::Divorce => "divorce",
        }
    }
    pub fn from_name(s: &str) -> Option<Action> { serde_json::from_value(serde_json::Value::String(s.trim().to_lowercase())).ok() }
    /// Actions that only make sense as requirements.
    pub fn is_duty(self) -> bool { matches!(self, Action::AttendSchool | Action::HoldJob | Action::PublicLabor | Action::Attend | Action::Vote | Action::Inform) }
    /// May a clause require it? (The duties, and a practice: a compulsory rite, lesson or cure.)
    pub fn may_be_required(self) -> bool { self.is_duty() || self == Action::Practise }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode { #[default] Forbid, Require }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sanction {
    /// Coins.
    #[serde(default = "zero")]
    pub fine: Expr,
    #[serde(default)]
    pub jail_days: f32,
    /// Seize the goods or property involved.
    #[serde(default)]
    pub confiscate: bool,
    #[serde(default)]
    pub exile: bool,
    #[serde(default)]
    pub execute: bool,
    /// Bar from having (further) children.
    #[serde(default)]
    pub sterilize: bool,
    /// Give or remove a legal status ("" for none).
    #[serde(default)]
    pub add_status: String,
    #[serde(default)]
    pub remove_status: String,
    /// The fine falls on the whole household rather than the offender alone.
    #[serde(default)]
    pub collective: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Conduct {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub mode: Mode,
    pub action: Action,
    /// Who the rule binds (person scope).
    #[serde(default = "t")]
    pub who: Expr,
    /// The circumstances in which it binds (act scope: person + act + place + moment).
    #[serde(default = "t")]
    pub when: Expr,
    /// For `attend`: where they must be - a place's name, a building type's name, or a kind of place ("square").
    #[serde(default)]
    pub place: String,
    /// For `public_labor`: unpaid hours owed each week.
    #[serde(default)]
    pub hours_per_week: f32,
    #[serde(default)]
    pub sanction: Sanction,
}

/// Something a person is about to do, as the law sees it. Built by whichever
/// module makes the person act and passed to `law::attempt`. Fill in
/// everything that is true of the act: a clause can only turn on what is here.
#[derive(Clone, Debug)]
pub struct Act {
    pub action: Action,
    /// Where it is done.
    pub place: PlaceId,
    /// The good bought, sold, consumed, made (a recipe's principal output) or stolen.
    pub good: Option<GoodId>,
    pub recipe: Option<RecipeId>,
    pub practice: Option<PracticeId>,
    /// The type of building being put up, or (for other acts) nothing: the type of the place itself is read from `place`.
    pub building_type: Option<BuildingTypeId>,
    /// The craft worked or hired in.
    pub skill: Option<SkillId>,
    /// The land concerned: built on, bought, let.
    pub parcel: Option<ParcelId>,
    /// The building or unit concerned (bought, let, lodged in).
    pub building: Option<BuildingId>,
    pub unit: Option<UnitId>,
    /// The firm acting (its manager is the person), or being bought, or the employer.
    pub firm: Option<FirmId>,
    /// Coins per unit (a price, a rent per day, a rate of interest per day).
    pub price: f32,
    pub quantity: f32,
    /// Coins per hour.
    pub wage: f32,
    pub hours_today: f32,
    /// The other party: the worker being employed, the intended spouse, the tenant, the official offered a bribe.
    pub other: Option<PersonId>,
    /// For own_property: how many units (dwellings, stations...) the actor's household or firm would then hold.
    pub units_owned: u32,
    /// For sell / produce / own_property of a firm: the share (0..=1) of yesterday's town sales of `good` the actor would hold.
    pub share_of_market: f32,
    /// What doing this is worth to the actor, in coins. Drives both the
    /// decision to break a rule and the felt cost of obeying it.
    pub value: f32,
}
impl Act {
    pub fn new(action: Action, place: PlaceId, value: f32) -> Self {
        Act { action, place, good: None, recipe: None, practice: None, building_type: None, skill: None, parcel: None, building: None, unit: None, firm: None, price: 0.0, quantity: 1.0, wage: 0.0, hours_today: 0.0, other: None, units_owned: 0, share_of_market: 0.0, value }
    }
    pub fn good(mut self, g: GoodId, price: f32, qty: f32) -> Self { self.good = Some(g); self.price = price; self.quantity = qty; self }
    pub fn recipe(mut self, r: RecipeId) -> Self { self.recipe = Some(r); self }
    pub fn practice(mut self, p: PracticeId) -> Self { self.practice = Some(p); self }
    pub fn building_type(mut self, b: BuildingTypeId) -> Self { self.building_type = Some(b); self }
    pub fn parcel(mut self, p: ParcelId) -> Self { self.parcel = Some(p); self }
    pub fn firm(mut self, f: FirmId) -> Self { self.firm = Some(f); self }
    pub fn other(mut self, o: PersonId) -> Self { self.other = Some(o); self }
    pub fn work(mut self, skill: SkillId, wage: f32, hours_today: f32) -> Self { self.skill = Some(skill); self.wage = wage; self.hours_today = hours_today; self }
}

/// A remembered occasion on which a person did, or wanted to do, something:
/// the act as it was then. People's sense of what a proposed rule would cost
/// them comes from replaying these (`scope::WishScope`, `law::direct_impact`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Wish {
    pub action: Action,
    pub place: PlaceId,
    /// The district it was done in, then.
    pub jur: JurId,
    #[serde(default)]
    pub good: Option<GoodId>,
    #[serde(default)]
    pub recipe: Option<RecipeId>,
    #[serde(default)]
    pub practice: Option<PracticeId>,
    #[serde(default)]
    pub building_type: Option<BuildingTypeId>,
    #[serde(default)]
    pub skill: Option<SkillId>,
    pub price: f32,
    pub quantity: f32,
    pub wage: f32,
    pub hours_today: f32,
    pub hour: f32,
    pub weekday: u32,
    pub value: f32,
    pub day: i32,
}
impl Wish {
    /// Remember an act done (or wanted) at this moment.
    pub fn of(w: &World, act: &Act) -> Wish {
        Wish { action: act.action, place: act.place, jur: w.jur_of_place(act.place), good: act.good, recipe: act.recipe, practice: act.practice, building_type: act.building_type, skill: act.skill, price: act.price, quantity: act.quantity, wage: act.wage, hours_today: act.hours_today, hour: w.hour(), weekday: w.weekday(), value: act.value, day: w.day() }
    }
}

// ----------------------------------------------------------------- fiscal

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LevyBase {
    /// All personal income: wages, profit, rent and interest. Withheld as it is paid.
    Income,
    Wage,
    Profit,
    /// Rent received.
    #[serde(alias = "rent")]
    RentIncome,
    /// Interest received.
    Interest,
    /// Fraction of net worth, charged weekly.
    Wealth,
    /// Fraction of the value of land owned, bare of what stands on it, charged weekly.
    LandValue,
    /// Fraction of the value of buildings owned, charged weekly.
    #[serde(alias = "property")]
    BuildingValue,
    /// A flat number of coins per person per week (`rate` is coins, not a fraction).
    Head,
    /// Fraction of each sale, taken from the seller. `good` or `what` says of what.
    #[serde(alias = "sales")]
    Sale,
    /// Fraction of the value of goods brought in from, or sent out to, the world outside.
    Import,
    Export,
    /// Fraction of wages paid, taken from the employer.
    Payroll,
    Inheritance,
    /// Coins (`rate` is coins) from each person entering the place named in `place`.
    Toll,
    /// Coins per week (`rate` is coins) on each unit standing vacant, from its owner.
    Vacancy,
    /// Coins per week per unit of nuisance (`Codex::nuisance_of`) made, from the firm making it.
    Nuisance,
    // integration:
    /// Fraction of what a firm makes over its costs, taken from the firm as it books each day's profit (a day
    /// at a loss pays nothing). `who` is firm scope.
    #[serde(alias = "profits_tax", alias = "corporate")]
    FirmProfit,
}
impl LevyBase {
    pub fn name(self) -> &'static str {
        match self {
            LevyBase::Income => "income", LevyBase::Wage => "wage", LevyBase::Profit => "profit", LevyBase::RentIncome => "rent_income", LevyBase::Interest => "interest", LevyBase::Wealth => "wealth",
            LevyBase::LandValue => "land_value", LevyBase::BuildingValue => "building_value", LevyBase::Head => "head", LevyBase::Sale => "sale", LevyBase::Import => "import", LevyBase::Export => "export",
            LevyBase::Payroll => "payroll", LevyBase::Inheritance => "inheritance", LevyBase::Toll => "toll", LevyBase::Vacancy => "vacancy", LevyBase::Nuisance => "nuisance",
            LevyBase::FirmProfit => "firm_profit",
        }
    }
}
pub const ALL_LEVY_BASES: [LevyBase; 18] = [
    LevyBase::Income, LevyBase::Wage, LevyBase::Profit, LevyBase::RentIncome, LevyBase::Interest, LevyBase::Wealth, LevyBase::LandValue, LevyBase::BuildingValue, LevyBase::Head, LevyBase::Sale,
    LevyBase::Import, LevyBase::Export, LevyBase::Payroll, LevyBase::Inheritance, LevyBase::Toll, LevyBase::Vacancy, LevyBase::Nuisance, LevyBase::FirmProfit,
];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Levy {
    #[serde(default)]
    pub label: String,
    pub base: LevyBase,
    /// A fraction of the base (or coins, for `head`, `toll`, `vacancy`, `nuisance`), evaluated per taxpayer with
    /// `amount` bound to the base; may be progressive. Any schedule can be written.
    pub rate: Expr,
    /// Who pays (person scope; for bases that fall on firms - sale, payroll, nuisance - firm scope).
    #[serde(default = "t")]
    pub who: Expr,
    /// For sale / import / export: which good, by name ("" = all).
    #[serde(default, deserialize_with = "lenient_string")]
    pub good: String,
    /// For sale / import / export / toll: a further condition on the transaction (act scope).
    #[serde(default = "t")]
    pub what: Expr,
    /// For toll: the place - its name, a building type's name, or a kind of place ("gate").
    #[serde(default)]
    pub place: String,
    /// A caught evader pays the tax plus this multiple of it.
    #[serde(default = "two")]
    pub evasion_fine_multiple: f32,
    #[serde(default)]
    pub evasion_jail_days: f32,
}
fn two() -> f32 { 2.0 }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Transfer {
    #[serde(default)]
    pub label: String,
    /// Coins per payment, per recipient.
    pub amount: Expr,
    #[serde(default = "per_day")]
    pub period: Period,
    #[serde(default = "t")]
    pub who: Expr,
    /// What happens when the treasury cannot pay everyone in full.
    #[serde(default)]
    pub shortfall: Shortfall,
}
fn per_day() -> Period { Period::Day }

/// What a transfer does when the treasury cannot pay what it owes. Either way everyone is paid the same share of
/// what they are owed that day (after the jurisdiction's own servants are paid).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shortfall {
    /// The rest is not owed: the payment is cut pro rata, and that is the end of it.
    #[default]
    Prorate,
    /// The rest is owed: it is carried as arrears and paid with later payments, as funds allow, for as long as
    /// the statute stands.
    Arrears,
}

// ---------------------------------------------------------------- public borrowing

/// The treasury of the enacting jurisdiction borrows: it issues notes, each a loan from one lender repaid in equal
/// weekly parts with its interest over `term_weeks`. Lenders weigh whether to lend and at what interest as anyone
/// weighs a return later against coin now (`decide::lending_rate`); the treasury takes the cheapest offers it may.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Borrowing {
    #[serde(default)]
    pub label: String,
    /// The most the treasury may owe under this clause at once, coins.
    pub limit: f32,
    /// The highest interest it may pay, per day on what it owes (a forced loan pays exactly this).
    pub rate: f32,
    /// Weeks over which each note is repaid.
    #[serde(default = "ten_weeks")]
    pub term_weeks: f32,
    /// Who may lend.
    #[serde(default = "usual_lenders")]
    pub lenders: Vec<Lender>,
    /// A forced loan: those who may lend must, each in proportion to what they have beyond their needs, at `rate`.
    #[serde(default)]
    pub compulsory: bool,
    /// Borrow, up to `limit`, when the treasury cannot pay what falls due (a week's worth at a time).
    #[serde(default = "yes")]
    pub on_shortfall: bool,
    /// Besides, raise this much every `period` while under `limit` (0: none; `period` "once": when enacted).
    #[serde(default)]
    pub amount: f32,
    #[serde(default)]
    pub period: Period,
    /// Whether what falls due to its lenders is paid before the treasury's other outlays or after them.
    #[serde(default)]
    pub service: DebtService,
    /// What happens when the treasury cannot pay its lenders what falls due.
    #[serde(default)]
    pub on_default: DebtDefault,
}
fn ten_weeks() -> f32 { 10.0 }
fn usual_lenders() -> Vec<Lender> { vec![Lender::Residents, Lender::Firms, Lender::Banks] }

/// Who may lend to a treasury.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lender {
    /// Households subject to the borrowing jurisdiction (their heads decide).
    Residents,
    /// Businesses other than banks (their managers decide).
    Firms,
    /// Banks, from what they may lend beyond their reserve.
    Banks,
    /// Other jurisdictions' treasuries, from what they hold beyond their own needs (their officials decide).
    Jurisdictions,
}

/// When a treasury pays what falls due on its debts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DebtService {
    /// Before anything else it pays out that day.
    #[default]
    First,
    /// From what is left after its other outlays.
    Last,
}

/// What a treasury does when it cannot pay its lenders what falls due.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DebtDefault {
    /// What it could not pay stays owed, with interest, and falls due again with the next payment.
    #[default]
    Arrears,
    /// The rest of the note is spread afresh over its full term from now.
    Reschedule,
    /// What it could not pay is written off: the lenders lose it.
    Partial,
}

/// Something with a price the law can bound or subsidise, resolved against
/// the codex. In statutes it is written as a `target` string - a good's name,
/// or one of the words "wage", "rent", "interest" - with an optional `skill`
/// for wages; see [`resolve_priced`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Priced {
    /// Coins per unit of a good or service.
    Good(GoodId),
    /// Coins per hour, in one craft or (None) any.
    Wage(Option<SkillId>),
    /// Coins per day for a leased unit.
    Rent,
    /// Rate per day on a loan.
    Interest,
}
/// Resolve a clause's `target` (and `skill`) against this world. "wage", "rent" and "interest" are reserved words;
/// anything else must be a good's name. None if it names nothing here.
pub fn resolve_priced(codex: &Codex, target: &str, skill: &str) -> Option<Priced> {
    match target.trim().to_lowercase().as_str() {
        "wage" | "wages" => if skill.trim().is_empty() { Some(Priced::Wage(None)) } else { codex.skill_named(skill).map(|s| Priced::Wage(Some(s))) },
        "rent" | "rents" => Some(Priced::Rent),
        "interest" => Some(Priced::Interest),
        _ => codex.good_named(target).map(Priced::Good),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Subsidy {
    #[serde(default)]
    pub label: String,
    /// What is subsidised: a good's name, "rent", "interest", or "wage" (which subsidises employers of matching workers).
    pub target: String,
    /// For `wage`: the craft, by name ("" = any).
    #[serde(default)]
    pub skill: String,
    /// Share of the price the treasury pays, 0..=1.
    #[serde(default = "one")]
    pub fraction: Expr,
    /// Which buyers (tenants, borrowers, workers) qualify.
    #[serde(default = "t")]
    pub who: Expr,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PriceRule {
    #[serde(default)]
    pub label: String,
    /// A good's name, "wage", "rent" or "interest".
    pub target: String,
    /// For `wage`: the craft, by name ("" = any).
    #[serde(default)]
    pub skill: String,
    /// Coins; "" for no floor.
    #[serde(default)]
    pub min: Expr,
    /// Coins; "" for no ceiling.
    #[serde(default)]
    pub max: Expr,
    /// Whose transactions it covers (the buyer, tenant, borrower or worker).
    #[serde(default = "t")]
    pub who: Expr,
    #[serde(default)]
    pub sanction: Sanction,
}

// --------------------------------------------------------------- statuses

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum StatusGain {
    /// Everyone for whom `when` holds has it.
    Auto { when: Expr },
    /// Anyone matching `who` may buy it for `fee`; people buy when it is worth it to them.
    Purchase { fee: Expr, #[serde(default = "t")] who: Expr },
    /// The holder of an office (or a body) confers it on whom they choose.
    Appoint { by_office: String, #[serde(default)] count: u32 },
    /// Drawn by lot from those matching `pool`.
    Lottery { pool: Expr, count: u32, #[serde(default)] period: Period },
    /// The `top` highest scorers by `score` among those matching `pool`.
    Rank { score: Expr, top: u32, #[serde(default = "t")] pool: Expr, #[serde(default)] period: Period },
    /// Children are born with it if a parent holds it.
    Birth,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum StatusLoss {
    When { when: Expr },
    AfterDays { days: u32 },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StatusRule {
    /// A short snake_case name, used in expressions as `has("name")`.
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub gain: Vec<StatusGain>,
    #[serde(default)]
    pub lose: Vec<StatusLoss>,
}

// ------------------------------------------------------------ event rules

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Birth, Death, Marriage, ComingOfAge, Conviction, Hire, Immigration, Election, Enactment,
    /// A household is put out of its dwelling (subject: its head).
    Eviction,
    /// A firm shuts for good (subject: its manager or principal owner).
    Closure,
    /// Something is discovered (no subject).
    Discovery,
    /// A hazard strikes (no subject).
    Calamity,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "on", rename_all = "snake_case")]
pub enum Trigger {
    /// At `hour` every day / on `weekday` (0-6) each week / on the first day of each year / once on enactment.
    Schedule { period: Period, #[serde(default)] weekday: u32, #[serde(default = "nine")] hour: f32 },
    /// Whenever such an event happens; the person it happens to is the `subject`.
    Event { event: EventKind },
}
fn nine() -> f32 { 9.0 }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pick { #[default] All, Random, Top, Bottom, Subject }

/// Chooses people.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Selector {
    /// Person scope. Ignored for `pick: subject`.
    #[serde(default = "t")]
    pub filter: Expr,
    #[serde(default)]
    pub pick: Pick,
    /// For top / bottom: the expression to rank by.
    #[serde(default)]
    pub by: Expr,
    /// For random / top / bottom: how many.
    #[serde(default = "one_u32")]
    pub n: u32,
}
fn one_u32() -> u32 { 1 }

/// Who pays or is paid by an event rule. (v1 called this `Party`; renamed because a `polity::Party` is now a
/// political party. The JSON is unchanged: `{"party": "treasury"}`.)
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "party", rename_all = "snake_case")]
pub enum Purse {
    Treasury,
    /// The person the triggering event happened to.
    Subject,
    People(Selector),
    /// Whoever holds the named office.
    Holder { office: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "to", rename_all = "snake_case")]
pub enum Recipient {
    State,
    Person { id: PersonId },
    /// Those who work in a firm come to own it as a co-operative; those who live in a dwelling come to own it.
    Occupants,
    /// Sold to the highest bidder, proceeds to the treasury.
    Auction,
    /// Households that own nothing, occupants first.
    Landless,
    People(Selector),
}

/// What an event rule does. (Not to be confused with `codex::Effect`, the
/// world's stranger properties.)
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Effect {
    /// Move coins. Amount is per payer->payee pair; people pay what they can.
    Pay { from: Purse, to: Purse, amount: Expr },
    SetStatus { whom: Selector, status: String, #[serde(default = "yes")] on: bool },
    Punish { whom: Selector, sanction: Sanction, #[serde(default)] reason: String },
    /// Change who owns what matches `select` (see `PropertyTransfer`).
    MoveProperty { #[serde(default)] what: Holding, select: Expr, to: Recipient, #[serde(default)] compensation: f32 },
    /// Install the selected person in the named office.
    Seat { office: String, whom: Selector },
    /// The two selected households exchange dwellings.
    SwapHomes { a: Selector, b: Selector },
    /// The treasury buys a good (by name) at market and hands it out.
    Give { whom: Selector, good: String, quantity: Expr },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EventRule {
    #[serde(default)]
    pub label: String,
    pub trigger: Trigger,
    /// Evaluated in the town scope (plus `subject.*` for event triggers); effects run only if true.
    #[serde(default = "t")]
    pub condition: Expr,
    pub effects: Vec<Effect>,
}

/// What kind of thing a change of ownership moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Holding {
    /// Parcels, with whatever stands on them (`select` in parcel scope).
    #[default]
    Land,
    /// Firms: their shares (`select` in firm scope). Taken by the state, a firm becomes an agency.
    Firm,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PropertyTransfer {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub what: Holding,
    /// Parcel scope for land, firm scope for firms.
    pub select: Expr,
    pub to: Recipient,
    /// Fraction of value paid to the previous owner from the treasury.
    #[serde(default)]
    pub compensation: f32,
}

// ----------------------------------------------------------- constitution

/// How a list vote is turned into seats.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Formula {
    /// Highest averages, divisors 1, 2, 3...: leans to the large.
    #[default]
    #[serde(alias = "d_hondt", alias = "d'hondt")]
    Dhondt,
    /// Highest averages, divisors 1, 3, 5...: nearer to exact shares.
    #[serde(alias = "sainte_lague")]
    SainteLague,
    /// A quota each, the remaining seats to the largest remainders.
    LargestRemainder,
}

/// How ballots are counted.
///
/// JSON: the plain methods are a string (`"plurality"`); list voting is either
/// the bare string `"proportional"` (D'Hondt, no threshold, closed lists, no
/// overhang: v1's meaning) or `{"proportional": {"formula": "sainte_lague", "threshold": 0.05, ...}}`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", try_from = "VoteMethodIn")]
pub enum VoteMethod {
    /// Most first choices wins. With more than one seat to fill: block voting (as many votes as seats, the leaders take them).
    Plurality,
    /// Top two face a second round unless one has a majority.
    Runoff,
    /// Ranked ballots: instant runoff for one seat; with more than one seat, the single transferable vote.
    Ranked,
    /// Vote for every acceptable candidate; most approvals wins.
    Approval,
    /// Points by rank.
    Borda,
    /// Seats in proportion to votes for each list (a party's, or a lone candidate's list of one).
    Proportional {
        formula: Formula,
        /// Share of the list vote a list needs to be given any seats (0 for none).
        threshold: f32,
        /// ...or it wins at least this many seats in the body's other groups (0 = no such waiver).
        waiver_seats: u32,
        /// Voters may reorder a list (seats within a list go by personal votes) rather than take the party's order.
        open: bool,
        /// A list that won more seats in the other groups than its share entitles it to keeps them, and the body grows by so many.
        overhang: bool,
    },
}
impl VoteMethod {
    /// List voting as v1 meant it: D'Hondt, no threshold, closed lists.
    pub const PROPORTIONAL: VoteMethod = VoteMethod::Proportional { formula: Formula::Dhondt, threshold: 0.0, waiver_seats: 0, open: false, overhang: false };
    pub fn is_list(&self) -> bool { matches!(self, VoteMethod::Proportional { .. }) }
}
#[derive(Deserialize)]
#[serde(untagged)]
enum VoteMethodIn { Name(String), Rules(VoteMethodRules) }
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum VoteMethodRules {
    Proportional { #[serde(default)] formula: Formula, #[serde(default)] threshold: f32, #[serde(default)] waiver_seats: u32, #[serde(default)] open: bool, #[serde(default)] overhang: bool },
}
impl TryFrom<VoteMethodIn> for VoteMethod {
    type Error = String;
    fn try_from(v: VoteMethodIn) -> Result<Self, String> {
        match v {
            VoteMethodIn::Rules(VoteMethodRules::Proportional { formula, threshold, waiver_seats, open, overhang }) => Ok(VoteMethod::Proportional { formula, threshold, waiver_seats, open, overhang }),
            VoteMethodIn::Name(n) => match n.as_str() {
                "plurality" => Ok(VoteMethod::Plurality), "runoff" => Ok(VoteMethod::Runoff), "ranked" => Ok(VoteMethod::Ranked), "approval" => Ok(VoteMethod::Approval), "borda" => Ok(VoteMethod::Borda),
                "proportional" => Ok(VoteMethod::PROPORTIONAL),
                other => Err(format!("unknown voting method \"{other}\": use plurality, runoff, ranked, approval, borda or proportional")),
            },
        }
    }
}

/// Who chooses, when the people do not choose directly.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum College {
    /// The members of the named body.
    Body { name: String },
    /// Electors returned by each child district of `under`: `electors` (district scope, e.g.
    /// `seats_in("House") + seats_in("Senate")`) says how many each has; the people of each district vote by
    /// `method`, and its electors all go to the district's winner (`winner_take_all`) or are shared by its vote.
    Districts { #[serde(default)] under: String, #[serde(default = "one")] electors: Expr, #[serde(default = "yes")] winner_take_all: bool, #[serde(default = "plurality")] method: VoteMethod },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum Selection {
    /// Nobody replaces the holder automatically.
    #[default]
    Fixed,
    Election {
        #[serde(default = "plurality")]
        method: VoteMethod,
        /// Who may vote (person scope).
        #[serde(default = "adult")]
        franchise: Expr,
        /// How much each ballot counts (person scope), e.g. "1" or "wealth".
        #[serde(default = "one")]
        weight: Expr,
        /// Who may stand (person scope), in addition to the office's `eligibility`.
        #[serde(default = "adult")]
        candidacy: Expr,
    },
    /// Drawn by lot from those matching `pool`.
    Lottery { #[serde(default = "adult")] pool: Expr },
    /// The eldest living child of the last holder, failing that their nearest kin.
    Heredity,
    /// Chosen by the holder of another office (who must have the `appoint` power), or by a body's vote. With
    /// `consent`, the choice stands only if the named body agrees by that share of votes cast.
    Appointment { appointer: String, #[serde(default)] consent: Option<(String, f32)> },
    /// Whoever scores highest on `score` among the eligible.
    Merit { score: Expr },
    /// The sitting members (or the outgoing holder) choose.
    Cooptation,
    /// Sold to the highest bidder; proceeds to the treasury.
    Auction,
    /// Held by whoever commands the strongest armed following; changes hands by coup.
    Force,
    /// Chosen by electors rather than by the people at large (an electoral college).
    Indirect { college: College },
    /// Parliamentary investiture: after `body` is returned (and whenever the office falls vacant), the parties
    /// seated in it bargain - the largest's leader first - over a coalition, sharing the `posts` (offices) by seats
    /// and weighing how near their members' views lie; the body then votes on the formateur by `majority`. After
    /// `attempts` failures, `fallback`. The office's term runs with the body's.
    Investiture {
        body: String,
        #[serde(default)]
        majority: Majority,
        #[serde(default = "three_u8")]
        attempts: u8,
        #[serde(default)]
        fallback: Fallback,
        #[serde(default)]
        posts: Vec<String>,
    },
}
fn three_u8() -> u8 { 3 }

/// What an investiture vote needs (`Selection::Investiture`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Majority {
    /// More ayes than half the body's seats.
    #[default]
    Absolute,
    /// More ayes than noes.
    Simple,
    /// Not a majority of the seats against (abstentions help the formateur).
    Negative,
}

/// What follows when every attempt at investiture fails (`Selection::Investiture`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fallback {
    /// The outgoing holder stays on as caretaker (or the formateur who came nearest acts as one), and formation
    /// begins again a week later.
    #[default]
    Caretaker,
    /// The body is dissolved and a fresh election held.
    Dissolve,
    /// A last vote: whoever had the most ayes is invested.
    Plurality,
}
fn plurality() -> VoteMethod { VoteMethod::Plurality }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Power {
    /// May enact and repeal statutes alone, bypassing the lawmaking procedure (within `OfficeDef::decree_matters`, if any are named).
    Decree,
    /// Directs enforcement units and agencies that name this office as commander or head.
    Command,
    /// May release prisoners and cancel sentences.
    Pardon,
    /// Decides cases when the court is a judge.
    Judge,
    /// Names holders wherever a selection says this office appoints.
    Appoint,
}

/// A subject of legislation: a kind of clause, optionally narrowed to what it is about.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Matter {
    /// A clause kind (`Clause::kind`: "levy", "conduct", "zone"...), or "any".
    pub clause: String,
    /// Optional narrowing: an action's name (conduct), a levy base (levy), a good's name (price, subsidy, plan), or "" for all.
    #[serde(default)]
    pub about: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OfficeDef {
    pub name: String,
    #[serde(default)]
    pub powers: Vec<Power>,
    #[serde(default)]
    pub selection: Selection,
    /// 0 = for life.
    #[serde(default)]
    pub term_days: u32,
    /// Terms one person may serve (0 = no limit).
    #[serde(default)]
    pub term_limit: u32,
    /// Coins per day from the treasury.
    #[serde(default)]
    pub salary: f32,
    /// Who may hold it (person scope).
    #[serde(default = "adult")]
    pub eligibility: Expr,
    /// First holder: "player", a person id as a number in a string ("12"), "" to fill by the selection rule, or "keep" to leave the current holder.
    #[serde(default)]
    pub holder: String,
    /// How a holder may be removed before their term is out: the steps that, passed in order, remove them (empty =
    /// they cannot be). One body step at a half is a vote of no confidence; a body step and then another body's at
    /// two thirds is impeachment and trial; a referendum is a recall.
    #[serde(default)]
    pub removal: Vec<Step>,
    /// Who may set a removal going.
    #[serde(default)]
    pub removal_by: Vec<Proposer>,
    /// Bodies this office may send to an early election.
    #[serde(default)]
    pub may_dissolve: Vec<String>,
    /// What a `decree` power reaches (empty = anything, as v1): an executive order can be confined to, say, agencies and units.
    #[serde(default)]
    pub decree_matters: Vec<Matter>,
    // constitution:
    /// For a hereditary office, who acts while the heir is a child: "" - a child heir is passed over and the next
    /// grown one in the line succeeds; "kin" - the heir's nearest grown kin (a parent, an elder brother or sister,
    /// a grandparent) holds the office as regent; or the name of an office whose holder does. The heir takes the
    /// office on coming of age. A child heir must meet `eligibility`, age apart (the default `is_adult` is read as
    /// met).
    #[serde(default)]
    pub regent: String,
    /// The body whose term this office's runs with: each time that body is returned whole at an election (its
    /// term out, or dissolved early), the office is filled afresh by its selection - a prime minister each new
    /// parliament chooses (or a monarch names with its consent). Until then the holder stays.
    #[serde(default)]
    pub serves_with: String,
}

/// Where the members for a group of seats are returned from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Constituency {
    /// The whole jurisdiction as one.
    #[default]
    AtLarge,
    /// Each child district of `under` ("" = the body's own jurisdiction) returns `seats_each` (the group's `seats` is then districts x this).
    EachDistrict { #[serde(default)] under: String, #[serde(default = "one_u32")] seats_each: u32 },
    /// The named districts together.
    Named { districts: Vec<String> },
    /// The group's `seats` are shared among the child districts of `under` by measure - "people", "adults", "land",
    /// or a person-scope expression whose matches are counted - each getting at least `min_each`, and reckoned
    /// again every `SeatGroup::reapportion_days`. With `single_member`, each district's share is returned one seat
    /// each from sub-districts drawn under that district's own `Districts` law; otherwise at large within it.
    Apportioned { #[serde(default)] under: String, #[serde(default = "by_people")] by: String, #[serde(default)] min_each: u32, #[serde(default)] single_member: bool },
}
fn by_people() -> String { "people".to_string() }

/// Some of a body's seats, filled in one way. A body is made of one or more
/// groups; a voter casts one ballot for each group whose roll they are on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SeatGroup {
    #[serde(default)]
    pub name: String,
    pub seats: u32,
    #[serde(default)]
    pub selection: Selection,
    #[serde(default)]
    pub constituency: Constituency,
    /// Who votes for these seats, among those the selection's franchise admits (person scope). Lets a law keep separate rolls.
    #[serde(default = "t")]
    pub roll: Expr,
    /// These seats are handed out after the body's other groups are filled, so that the make-up of the whole body
    /// matches this group's list vote (which must be `proportional`).
    #[serde(default)]
    pub compensatory: bool,
    /// 0 or 1: all elected together. n: in n classes elected in rotation, one class every `term_days / n`.
    #[serde(default)]
    pub classes: u8,
    /// For an apportioned constituency: days between reckonings (0 = once, at creation).
    #[serde(default)]
    pub reapportion_days: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BodyDef {
    pub name: String,
    /// Seats, when the body is a single group (ignored when `groups` is given).
    #[serde(default)]
    pub seats: u32,
    #[serde(default)]
    pub selection: Selection,
    #[serde(default)]
    pub term_days: u32,
    /// Terms one person may serve (0 = no limit).
    #[serde(default)]
    pub term_limit: u32,
    #[serde(default)]
    pub salary: f32,
    #[serde(default = "adult")]
    pub eligibility: Expr,
    /// Single-group bodies: one member per district (true) or all chosen at large (false).
    #[serde(default, alias = "by_ward")]
    pub by_district: bool,
    /// The seat groups. Empty: one group built from `seats`, `selection` and `by_district` (see [`BodyDef::seat_groups`]).
    #[serde(default)]
    pub groups: Vec<SeatGroup>,
    /// How a member may be removed, and who may set that going (as for an office).
    #[serde(default)]
    pub removal: Vec<Step>,
    #[serde(default)]
    pub removal_by: Vec<Proposer>,
}
impl BodyDef {
    /// The body's seat groups: as written, or the single group a plain body amounts to.
    pub fn seat_groups(&self) -> Vec<SeatGroup> {
        if !self.groups.is_empty() { return self.groups.clone(); }
        let constituency = if self.by_district { Constituency::EachDistrict { under: String::new(), seats_each: 1 } } else { Constituency::AtLarge };
        vec![SeatGroup { name: String::new(), seats: self.seats, selection: self.selection.clone(), constituency, roll: t(), compensatory: false, classes: 0, reapportion_days: 0 }]
    }
    /// Seats in all, before any overhang.
    pub fn total_seats(&self) -> u32 { if self.groups.is_empty() { self.seats } else { self.groups.iter().map(|g| g.seats).sum() } }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "who", rename_all = "snake_case")]
pub enum Proposer {
    Office { name: String },
    /// Any member of the body.
    Body { name: String },
    /// Any person matching `franchise` who gathers signatures from this fraction of them.
    Initiative { #[serde(default = "adult")] franchise: Expr, signatures: f32 },
}

/// How the districts of a jurisdiction say yes to something put to them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Ratify {
    /// Each district's own body of this name votes.
    Body { name: String },
    /// Each district's people vote.
    Referendum,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum Step {
    /// The office holder must assent.
    Assent { office: String },
    /// The body votes; passes with more than `threshold` of votes cast.
    Body { name: String, #[serde(default = "half")] threshold: f32 },
    /// A vote of the people.
    Referendum {
        #[serde(default = "adult")]
        franchise: Expr,
        #[serde(default = "one")]
        weight: Expr,
        #[serde(default = "half")]
        threshold: f32,
        /// Minimum share of the franchise that must vote for the result to stand.
        #[serde(default, alias = "turnout_min")]
        turnout: f32,
    },
    /// The child districts of `under` ("" = this jurisdiction) each decide; passes when at least `share` of them say yes.
    Districts { #[serde(default)] under: String, share: f32, by: Ratify },
    // constitution:
    /// A body votes, as in `Body`, with more to it. With `blocs` (person scope: a community, a party, the members
    /// returned by one region), the bill must also win more than `threshold` of the votes cast by the members
    /// matching each bloc - a concurrent majority, which gives each bloc a veto (a bloc none of whose members
    /// vote does not block). With `overrides`, a rejection here is not the end: the bill goes to those bodies in
    /// turn, and if each votes it through by its share, the step is passed - an upper house that a lower house may
    /// overrule.
    Chamber {
        name: String,
        #[serde(default = "half")]
        threshold: f32,
        #[serde(default)]
        blocs: Vec<Expr>,
        #[serde(default)]
        overrides: Vec<(String, f32)>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VetoDef {
    pub office: String,
    /// v1's single override: a body that can override, and the share of its votes needed ("" for none).
    #[serde(default)]
    pub override_body: String,
    #[serde(default = "two_thirds")]
    pub override_threshold: f32,
    /// Bodies that must each reach their share for the veto to be overridden. (With `override_body` too, that one as well.)
    #[serde(default)]
    pub overrides: Vec<(String, f32)>,
}
fn two_thirds() -> f32 { 0.667 }
impl VetoDef {
    /// Every body that must vote to override, with the share each needs: v1's single body and the list, together.
    /// Empty: the veto is absolute.
    pub fn required(&self) -> Vec<(String, f32)> {
        let mut out = Vec::new();
        if !self.override_body.trim().is_empty() { out.push((self.override_body.clone(), self.override_threshold)); }
        for (b, s) in &self.overrides { if !out.iter().any(|(x, _): &(String, f32)| x.eq_ignore_ascii_case(b)) { out.push((b.clone(), *s)); } }
        out
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProcedureDef {
    /// If true this is the procedure for changing offices, bodies and procedures
    /// themselves; otherwise the procedure for ordinary statutes.
    #[serde(default)]
    pub constitutional: bool,
    pub proposers: Vec<Proposer>,
    /// Every step must pass, in order.
    pub steps: Vec<Step>,
    #[serde(default)]
    pub veto: Option<VetoDef>,
    // constitution:
    /// The bills this procedure is for, when it is not for all of them: a procedure that names matters governs
    /// every bill (of its kind, ordinary or constitutional) any of whose clauses it covers - a money bill, an
    /// organic law, a matter put to the people or to a council of elders - in place of the jurisdiction's
    /// general procedure; a bill it does not cover follows the general one. Several may stand side by side; a bill
    /// two of them cover follows the one enacted first. One with no proposers and no steps removes the procedure
    /// for those matters.
    #[serde(default)]
    pub matters: Vec<Matter>,
}

/// What a level of government may legislate about.
///
/// A statute enacted at a level on a matter outside its competence is void:
/// validation refuses it, and if competence is narrowed later, statutes
/// standing outside it lapse. Where two levels are both competent and their
/// statutes conflict, the higher prevails unless the matter is exclusive to
/// the lower. While no competence clause is in force anywhere, every level
/// may legislate on anything (v1's behaviour).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CompetenceDef {
    /// A jurisdiction's name ("" = the town), or "districts of <name>" for every child district of it.
    #[serde(default)]
    pub of: String,
    pub matters: Vec<Matter>,
    /// No other level may legislate on these.
    #[serde(default)]
    pub exclusive: bool,
}

/// What a right protects.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Protection {
    /// No statute may forbid or burden this conduct (for those matching `who`, in the circumstances `when`).
    Conduct { action: Action, #[serde(default = "t")] who: Expr, #[serde(default = "t")] when: Expr },
    /// No statute's conditions may turn on these: person-scope variables ("sex", "wealth") or statuses by name.
    Equal { by: Vec<String> },
    /// No sanction beyond a fine of `max_fine` except by a court of this mode ("judge", "jury", "bench").
    Process { court: String, #[serde(default = "zero")] max_fine: Expr },
    /// Nothing may be taken without this share of its value being paid.
    Property { compensation: f32 },
    /// No levy on this base (a `LevyBase` name) above this rate.
    LevyCap { base: String, max_rate: Expr },
    /// These may not be denied the vote (person scope).
    Franchise { who: Expr },
}

// integration:
/// A legal reserve requirement (`Clause::Reserve`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReserveRule {
    #[serde(default)]
    pub label: String,
    /// The share (0..1) of what a bank owes its depositors that it must hold in coin; firm scope (the bank).
    pub ratio: Expr,
    /// Which banks it binds (firm scope).
    #[serde(default = "t")]
    pub who: Expr,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RightDef {
    pub name: String,
    pub protects: Protection,
}

// ------------------------------------------------------------ enforcement

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shift { #[default] Split, Day, Evening, Night }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UnitDef {
    pub name: String,
    pub staff: u32,
    /// Coins per hour (0 = the going wage).
    #[serde(default)]
    pub wage: f32,
    /// Share of each fine that goes to the enforcer who brought the case.
    #[serde(default)]
    pub fine_share: f32,
    /// Coins per conviction.
    #[serde(default)]
    pub bounty: f32,
    /// Convictions expected of each enforcer per week (0 = none), and the pay docked per shortfall.
    #[serde(default)]
    pub quota_per_week: f32,
    #[serde(default)]
    pub quota_penalty: f32,
    /// Which places they patrol (place scope).
    #[serde(default = "t")]
    pub posts: Expr,
    #[serde(default)]
    pub shift: Shift,
    /// Titles of the statutes they enforce; empty = all of their jurisdiction's.
    #[serde(default)]
    pub mandate: Vec<String>,
    /// Office that commands them ("" = nobody; they follow the statute book as they see fit).
    #[serde(default)]
    pub commander: String,
    #[serde(default = "yes")]
    pub armed: bool,
    #[serde(default = "adult")]
    pub eligibility: Expr,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InstrumentKind {
    /// Whoever reports an offence that leads to conviction gets `share` of the fine plus `flat` coins.
    InformerReward { #[serde(default)] share: f32, #[serde(default)] flat: f32 },
    /// Enforcers stop and check everyone passing through matching places.
    Checkpoint { places: Expr },
    /// Clerks keep a register; offences that leave a paper trail in it are far likelier to surface.
    Registry { of: Register },
    /// Homes of matching people are searched this many times a week on average.
    Search { who: Expr, per_week: f32 },
    /// A fixed post that watches matching places around the clock.
    Watchpost { places: Expr },
    /// Inspectors who watch the enforcers and officials themselves. `wage` is coins per hour (0 = the going wage).
    Inspectors { count: u32, #[serde(default)] wage: f32 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Register {
    Births,
    /// Who owns which land and buildings.
    Property,
    Income,
    /// Sales, by firm.
    Trade,
    Residence,
    /// Who is engaged by whom, at what wage.
    Employment,
    /// Loans and deposits.
    Lending,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InstrumentDef {
    #[serde(default)]
    pub label: String,
    #[serde(flatten)]
    pub kind: InstrumentKind,
    #[serde(default = "yes")]
    pub on: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum CourtMode {
    /// The enforcer who makes the arrest decides guilt and applies the sanction.
    #[default]
    Summary,
    /// The holder of an office with the `judge` power hears each case.
    Judge { office: String },
    /// A panel drawn by lot from those matching `pool` votes on each case.
    Jury { size: u32, #[serde(default = "adult")] pool: Expr },
    /// The members of a body sit as judges (`CourtDef::seats` of them on each case, drawn in turn). The body is made
    /// like any other: its selection, terms and removal are its `BodyDef`'s.
    Bench { body: String },
}
impl CourtMode {
    pub fn name(&self) -> &'static str { match self { CourtMode::Summary => "summary", CourtMode::Judge { .. } => "judge", CourtMode::Jury { .. } => "jury", CourtMode::Bench { .. } => "bench" } }
}

/// How guilt is decided in a jurisdiction, and whether its court may review
/// statutes. JSON: `{"mode": "judge", "office": "Justice", "review": true}`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CourtDef {
    #[serde(flatten)]
    pub mode: CourtMode,
    /// May hear a challenge to a statute and strike it, or one clause of it, if it offends a right or exceeds a
    /// competence. (What offends is mechanical: `law::offends`. Whether anyone brings the challenge, and whether
    /// the judges strike, are people's decisions: `decide::would_challenge`, `decide::would_strike`.)
    #[serde(default)]
    pub review: bool,
    /// Judges who sit on each case, for a bench (0 = all of them).
    #[serde(default)]
    pub seats: u32,
}
impl CourtDef {
    pub fn summary() -> CourtDef { CourtDef::default() }
}

/// An official test. Clerks examine the people it covers and record a score
/// from 0 to 1 that later statutes can read as `score("name")`. The score is
/// the person's true disposition seen through a fog: a cheap, hurried test by
/// poor record-keepers says little; a careful one says more, never everything.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AssessmentDef {
    /// A short snake_case name, used in expressions as `score("name")`.
    pub name: String,
    /// Which disposition the test tries to measure.
    pub measures: Pref,
    /// Who is examined (person scope).
    #[serde(default = "adult")]
    pub who: Expr,
    /// How often each person is re-examined (`once` = a single time).
    #[serde(default)]
    pub period: Period,
    /// Coins of clerks' time spent on each examination, from the treasury. More buys a sharper test.
    #[serde(default = "one_f32")]
    pub cost: f32,
    /// What befalls those who refuse to sit it.
    #[serde(default)]
    pub sanction: Sanction,
}
fn one_f32() -> f32 { 1.0 }

/// What a v1 public-works crew was set to. `amenities`: keep up the public works of the jurisdiction;
/// `housing`: put up dwellings of the landmark house type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Project { #[default] Amenities, Housing, None }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PublicWorks {
    #[serde(default)]
    pub label: String,
    pub jobs: u32,
    /// Coins per hour (0 = the going wage).
    #[serde(default)]
    pub wage: f32,
    #[serde(default)]
    pub project: Project,
    #[serde(default = "adult")]
    pub who: Expr,
}

// ------------------------------------------------------------------- land

/// What may be built, and what use made of buildings, on the parcels
/// matching `where`. Binds building and change of use (`law::may_build`,
/// `law::may_use`); what already stands is left standing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ZoneDef {
    pub name: String,
    /// Which parcels (parcel scope).
    #[serde(default = "t", rename = "where")]
    pub where_: Expr,
    /// Building classes ("dwelling", "works"...) or types (by name) allowed. Empty: anything not forbidden.
    #[serde(default)]
    pub allow: Vec<String>,
    #[serde(default)]
    pub forbid: Vec<String>,
    #[serde(default)]
    pub max_storeys: Option<u32>,
    /// Most units in one building.
    #[serde(default)]
    pub max_units: Option<u32>,
    /// Smallest lot that may be built on, in tiles.
    #[serde(default)]
    pub min_lot: Option<u32>,
    /// The most nuisance a recipe worked here may make (see `Codex::nuisance_of`).
    #[serde(default)]
    pub nuisance_max: Option<f32>,
}

/// What districts are measured by when they are drawn equal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Measure { #[default] People, Adults, Land }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Scheme {
    /// Each parcel goes to the district of the first rule whose expression (parcel scope) it matches; parcels
    /// matching none stay where they are. Districts named and not yet existing are created.
    Assign { rules: Vec<(Expr, String)> },
    /// `count` compact districts of equal measure.
    Equal { count: u32, #[serde(default)] by: Measure },
    /// `count` districts drawn to give those matching `favour` (person scope) a majority in as many as can be.
    Drawn { count: u32, favour: Expr },
}

/// Creates, merges and redraws the districts under a jurisdiction. Bodies
/// elected by district follow the new lines at their next election.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DistrictsDef {
    /// The jurisdiction whose child districts are drawn ("" = the town).
    #[serde(default)]
    pub under: String,
    pub scheme: Scheme,
}

// --------------------------------------------------------------- agencies

/// What an agency charges for what it makes or does.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "at", rename_all = "snake_case")]
pub enum Pricing {
    /// Given away.
    Free,
    /// Priced to cover what it costs to make.
    Cost,
    /// A set price (coins; person scope of the buyer).
    Set { price: Expr },
    /// Priced as a firm would price it: to earn.
    #[default]
    Market,
}

/// One thing an agency is charged with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "task", rename_all = "snake_case")]
pub enum Task {
    /// Keep up works: the building types named (empty = every public building of the jurisdiction).
    Upkeep { #[serde(default)] works: Vec<String> },
    /// Run these recipes (by name) and sell what they yield on these terms: lessons given free, cures at cost, a public store's goods at a set price.
    Operate { recipes: Vec<String>, #[serde(default)] pricing: Pricing },
    /// Put up `count` buildings of a type ("" = the landmark house) on public or bought land matching `where` (parcel scope).
    Build { #[serde(default)] building: String, #[serde(default = "one_u32")] count: u32, #[serde(default = "t", rename = "where")] where_: Expr },
    /// Buy and hold a stock of a good up to `target` units, paying no more than `max_price` ("" = whatever is asked).
    Stock { good: String, target: f32, #[serde(default)] max_price: Expr },
    /// Hand out a good from its stock: `quantity` per day to each person matching `who`.
    Distribute { good: String, #[serde(default = "one")] quantity: Expr, #[serde(default = "t")] who: Expr },
    /// Lend from its till at this daily rate to those matching `who`, up to `limit` coins each.
    Lend { rate: f32, #[serde(default = "t")] who: Expr, #[serde(default)] limit: Expr },
    /// Take deposits (a state bank), paying this daily rate.
    Bank { #[serde(default)] pays: f32 },
    /// Enforce the law: a watch. The agency's `head` is its commander. Fields as `UnitDef`.
    Enforce {
        #[serde(default)] fine_share: f32, #[serde(default)] bounty: f32, #[serde(default)] quota_per_week: f32, #[serde(default)] quota_penalty: f32,
        #[serde(default = "t")] posts: Expr, #[serde(default)] shift: Shift, #[serde(default)] mandate: Vec<String>, #[serde(default = "yes")] armed: bool,
    },
    /// Keep the jurisdiction's registers, audit its taxes, conduct its assessments.
    Clerk,
    /// Watch the enforcers and officials themselves.
    Inspect,
    /// Study: a field (its scholars choose what to work at) or one discovery, by name.
    Research { subject: String },
    /// Monetary policy (a central bank): each week its head - the governor - reads what the bank can see against
    /// the `mandate`, and sets the rate it lends at (within `rate_min`..`rate_max`, a daily rate; it pays half of
    /// it on deposits) and issues coin into its till or withdraws it from there, up to `issue` coins a week.
    Policy {
        mandate: Mandate,
        #[serde(default)]
        rate_min: f32,
        #[serde(default = "policy_rate_max")]
        rate_max: f32,
        #[serde(default)]
        issue: f32,
    },
}
fn policy_rate_max() -> f32 { 0.01 }

/// What a central bank is charged to keep (`Task::Policy`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "keep", rename_all = "snake_case")]
pub enum Mandate {
    /// Prices: the yearly rise of the price of what the town buys (its basket), at `target` (0.02 = 2% a year).
    Prices { #[serde(default)] target: f32 },
    /// Work: the share of working-age adults without work, at `target`.
    Employment { #[serde(default)] target: f32 },
    /// A peg: the price of `good` held at `price` coins.
    Peg { good: String, price: f32 },
}

/// A body of the state with a mandate. The watch, the clerks, schools, a
/// granary, a state bank and a planned industry are all agencies. An agency
/// is a firm owned by its jurisdiction (`FirmKind::Agency`); its staff are
/// engaged and paid like anyone, and unpaid, they leave.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgencyDef {
    pub name: String,
    pub tasks: Vec<Task>,
    /// The most the treasury puts into its till in a day: it is topped up to this each morning, an allotment and a
    /// cap. 0 with `staff` > 0 means "fund its payroll": what its hands earn a day - staff x wage x hours x
    /// working days, at `wage`, or the going wage for the craft where that is 0 (`public::agencies::allotment`).
    /// 0 with no staff: no grant; it must live on what it earns.
    #[serde(default)]
    pub budget: f32,
    /// Hands it may engage.
    #[serde(default)]
    pub staff: u32,
    /// Coins per hour it offers (0 = the going wage for the craft).
    #[serde(default)]
    pub wage: f32,
    /// The office that directs it ("" = nobody: it follows its mandate as its manager sees fit).
    #[serde(default)]
    pub head: String,
    /// Who may be engaged by it (person scope).
    #[serde(default = "adult")]
    pub eligibility: Expr,
}
impl AgencyDef {
    /// The agency a v1 `Unit` clause amounts to.
    pub fn from_unit(u: &UnitDef) -> AgencyDef {
        AgencyDef {
            name: u.name.clone(), budget: 0.0, staff: u.staff, wage: u.wage, head: u.commander.clone(), eligibility: u.eligibility.clone(),
            tasks: vec![Task::Enforce { fine_share: u.fine_share, bounty: u.bounty, quota_per_week: u.quota_per_week, quota_penalty: u.quota_penalty, posts: u.posts.clone(), shift: u.shift, mandate: u.mandate.clone(), armed: u.armed }],
        }
    }
    /// The enforcement unit this agency is, if it has an `enforce` task.
    pub fn as_unit(&self) -> Option<UnitDef> {
        self.tasks.iter().find_map(|t| match t {
            Task::Enforce { fine_share, bounty, quota_per_week, quota_penalty, posts, shift, mandate, armed } => Some(UnitDef {
                name: self.name.clone(), staff: self.staff, wage: self.wage, fine_share: *fine_share, bounty: *bounty, quota_per_week: *quota_per_week, quota_penalty: *quota_penalty,
                posts: posts.clone(), shift: *shift, mandate: mandate.clone(), commander: self.head.clone(), armed: *armed, eligibility: self.eligibility.clone(),
            }),
            _ => None,
        })
    }
    /// The agency a v1 `Clerks` clause amounts to (named for its jurisdiction by `law::enact`).
    pub fn from_clerks(name: &str, count: u32, wage: f32) -> AgencyDef {
        AgencyDef { name: name.to_string(), tasks: vec![Task::Clerk], budget: 0.0, staff: count, wage, head: String::new(), eligibility: adult() }
    }
    /// The agency a v1 `PublicWorks` clause amounts to.
    pub fn from_public_works(name: &str, p: &PublicWorks) -> AgencyDef {
        let tasks = match p.project { Project::Amenities => vec![Task::Upkeep { works: Vec::new() }], Project::Housing => vec![Task::Build { building: String::new(), count: 1, where_: t() }], Project::None => Vec::new() };
        AgencyDef { name: name.to_string(), tasks, budget: 0.0, staff: p.jobs, wage: p.wage, head: String::new(), eligibility: p.who.clone() }
    }
    /// The agency a v1 `Research` clause amounts to.
    pub fn from_research(name: &str, subject: &str, per_day: f32) -> AgencyDef {
        AgencyDef { name: name.to_string(), tasks: vec![Task::Research { subject: subject.to_string() }], budget: per_day, staff: 0, wage: 0.0, head: String::new(), eligibility: adult() }
    }
    pub fn has_task(&self, f: impl Fn(&Task) -> bool) -> bool { self.tasks.iter().any(f) }
}

/// A production order: the firms matching `for` must each sell `quota` units
/// of `good` a week, and at `price` if one is set. With `Agency` (operate,
/// distribute) and `Property` (take firms and land into state hands) this is
/// how a planned economy is written.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlanDef {
    #[serde(default)]
    pub label: String,
    /// Which firms are bound (firm scope).
    #[serde(default = "t", rename = "for")]
    pub for_: Expr,
    /// The good, by name.
    pub good: String,
    /// Units per week each firm must deliver (firm scope).
    pub quota: Expr,
    /// What they must sell it at ("" = as they please).
    #[serde(default)]
    pub price: Expr,
    /// What befalls the manager of a firm that falls short.
    #[serde(default)]
    pub sanction: Sanction,
}

impl Statute {
    /// A blank draft with the given title and clauses.
    pub fn draft(title: &str, clauses: Vec<Clause>) -> Statute {
        Statute { id: StatuteId(0), title: title.to_string(), summary: String::new(), text: String::new(), jurisdiction: String::new(), clauses, unmodeled: Vec::new(), notes: String::new(), jur: JurId(0), status: StatuteStatus::Draft, proposed_day: 0, enacted_day: None, repealed_day: None, sponsor: None, passed_by: String::new(), struck: Vec::new(), stats: StatuteStats::default() }
    }
    pub fn is_active(&self) -> bool { self.status == StatuteStatus::Active }
    /// Is clause `i` in force (the statute active and the clause not struck by a court)?
    pub fn clause_binds(&self, i: usize) -> bool { self.is_active() && !self.struck.contains(&(i as u32)) }
    /// Does it change the frame of government: offices, bodies, procedures, what each level may legislate on, rights?
    /// Such a statute must follow the amending procedure.
    pub fn is_constitutional(&self) -> bool {
        self.clauses.iter().any(|c| matches!(c, Clause::Office(_) | Clause::Body(_) | Clause::Procedure(_) | Clause::Abolish { .. } | Clause::Competence(_) | Clause::Right(_) | Clause::Suspend { .. }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn round(c: &Clause) -> Clause {
        let text = serde_json::to_string(c).unwrap();
        let back: Clause = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: {text}"));
        // The same JSON again: nothing is lost or reshaped on the way round.
        assert_eq!(serde_json::to_value(&back).unwrap(), serde_json::to_value(c).unwrap(), "{text}");
        assert_eq!(back.kind(), c.kind());
        back
    }
    fn parse(v: serde_json::Value) -> Clause { serde_json::from_value(v.clone()).unwrap_or_else(|e| panic!("{e}: {v}")) }

    /// One of every clause, from the JSON a drafter would write (omitting what may be omitted).
    fn one_of_each() -> Vec<Clause> {
        vec![
            parse(json!({"type": "conduct", "action": "consume", "when": "good == \"x\" && is_night", "sanction": {"fine": "5"}})),
            parse(json!({"type": "conduct", "mode": "require", "action": "practise", "when": "practice == \"y\"", "who": "is_child"})),
            parse(json!({"type": "levy", "base": "land_value", "rate": "0.01"})),
            parse(json!({"type": "levy", "base": "sales", "rate": "0.1", "good": null, "what": "share_of_market > 0.5"})),
            parse(json!({"type": "levy", "base": "toll", "rate": "1", "place": "gate"})),
            parse(json!({"type": "transfer", "amount": "3", "who": "is_elder"})),
            parse(json!({"type": "subsidy", "target": "rent", "fraction": "0.5", "who": "children > 2"})),
            parse(json!({"type": "price", "target": "wage", "skill": "anycraft", "min": "2"})),
            parse(json!({"type": "price", "target": "interest", "max": "0.01"})),
            parse(json!({"type": "status", "name": "licensed", "gain": [{"by": "purchase", "fee": "40"}, {"by": "birth"}], "lose": [{"by": "after_days", "days": 28}]})),
            parse(json!({"type": "event", "trigger": {"on": "event", "event": "calamity"}, "effects": [{"do": "give", "whom": {"filter": "housing == \"rough\""}, "good": "x", "quantity": "2"}, {"do": "move_property", "what": "firm", "select": "staff > 20", "to": {"to": "occupants"}}]})),
            parse(json!({"type": "event", "trigger": {"on": "schedule", "period": "week", "weekday": 3}, "effects": [{"do": "pay", "from": {"party": "treasury"}, "to": {"party": "people", "filter": "is_adult", "pick": "random", "n": 2}, "amount": "5"}]})),
            parse(json!({"type": "property", "select": "building_class == \"works\"", "to": {"to": "state"}, "compensation": 0.5})),
            parse(json!({"type": "office", "name": "Reeve", "powers": ["command", "appoint"], "selection": {"by": "election"}, "term_days": 56, "term_limit": 2})),
            parse(json!({"type": "body", "name": "Moot", "seats": 5, "selection": {"by": "election", "method": "proportional"}, "by_ward": true})),
            parse(json!({"type": "procedure", "proposers": [{"who": "body", "name": "Moot"}], "steps": [{"step": "body", "name": "Moot"}, {"step": "referendum", "turnout_min": 0.4}], "veto": {"office": "Reeve", "override_body": "Moot"}})),
            parse(json!({"type": "unit", "name": "Watch", "staff": 4, "commander": "Reeve"})),
            parse(json!({"type": "instrument", "kind": "registry", "of": "employment"})),
            parse(json!({"type": "instrument", "kind": "inspectors", "count": 2, "on": false})),
            parse(json!({"type": "court", "mode": "jury", "size": 5})),
            parse(json!({"type": "court", "mode": "bench", "body": "Justices", "review": true, "seats": 3})),
            parse(json!({"type": "clerks", "count": 2})),
            parse(json!({"type": "assessment", "name": "temper", "measures": "temperance"})),
            parse(json!({"type": "abolish", "name": "Moot"})),
            parse(json!({"type": "research", "field": "somefield", "per_day": 12.0})),
            parse(json!({"type": "public_works", "jobs": 3, "project": "housing"})),
            parse(json!({"type": "mint", "amount": 100.0, "period": "week"})),
            parse(json!({"type": "repeal", "statutes": [3, 4]})),
            parse(json!({"type": "suspend", "statutes": [2], "days": 7})),
            parse(json!({"type": "lapse", "days": 56})),
            parse(json!({"type": "party", "name": "Workers' Party", "admits": "is_adult", "leader": "General Secretary", "organ": "Politburo"})),
            parse(json!({"type": "parties", "min_members": 3, "min_days": 7, "ban": ["Old League"], "only": [], "stand": "parties", "vet": "Workers' Party"})),
            parse(json!({"type": "declaration", "text": "Be it known."})),
            parse(json!({"type": "zone", "name": "Quiet", "where": "district == \"North\"", "allow": ["dwelling"], "max_storeys": 2, "nuisance_max": 0.1})),
            parse(json!({"type": "districts", "under": "", "scheme": {"kind": "assign", "rules": [["x < 20", "West"], ["true", "East"]]}})),
            parse(json!({"type": "districts", "scheme": {"kind": "equal", "count": 4, "by": "adults"}})),
            parse(json!({"type": "districts", "scheme": {"kind": "drawn", "count": 3, "favour": "wealth_percentile > 50"}})),
            parse(json!({"type": "agency", "name": "Granary", "staff": 3, "budget": 20.0, "head": "Reeve", "tasks": [
                {"task": "stock", "good": "x", "target": 200.0}, {"task": "distribute", "good": "x", "who": "housing == \"rough\""}, {"task": "operate", "recipes": ["r"], "pricing": {"at": "set", "price": "1"}},
                {"task": "upkeep"}, {"task": "build", "count": 2, "where": "is_vacant"}, {"task": "lend", "rate": 0.002}, {"task": "bank"}, {"task": "enforce", "bounty": 2.0}, {"task": "clerk"}, {"task": "inspect"}, {"task": "research", "subject": "f"}]})),
            parse(json!({"type": "plan", "for": "makes(\"x\")", "good": "x", "quota": "staff * 10", "price": "2", "sanction": {"fine": "50"}})),
            parse(json!({"type": "competence", "of": "districts of Testhold", "matters": [{"clause": "zone"}, {"clause": "levy", "about": "land_value"}], "exclusive": true})),
            parse(json!({"type": "right", "name": "assembly", "protects": {"kind": "conduct", "action": "protest"}})),
            parse(json!({"type": "reserve", "ratio": "0.25", "who": "is_bank"})),
            parse(json!({"type": "levy", "base": "firm_profit", "rate": "0.2"})),
            parse(json!({"type": "borrow", "limit": 500.0, "rate": 0.003, "lenders": ["residents", "jurisdictions"], "compulsory": true, "service": "last", "on_default": "partial"})),
        ]
    }

    #[test]
    fn every_clause_goes_round_as_json() {
        let all = one_of_each();
        let mut seen: Vec<&str> = all.iter().map(|c| c.kind()).collect();
        seen.sort();
        seen.dedup();
        let mut kinds = CLAUSE_KINDS.to_vec();
        kinds.sort();
        assert_eq!(seen, kinds, "one_of_each must cover every clause kind");
        for c in &all { round(c); }
        let s = Statute::draft("Everything", all);
        let text = serde_json::to_string(&s).unwrap();
        let back: Statute = serde_json::from_str(&text).unwrap();
        assert_eq!(back.clauses.len(), s.clauses.len());
        assert!(back.is_constitutional());
    }

    #[test]
    fn lenient_defaults_and_old_spellings() {
        // v1 spellings still read.
        let Clause::Body(b) = parse(json!({"type": "body", "name": "Moot", "seats": 5, "selection": {"by": "election", "method": "proportional"}, "by_ward": true})) else { panic!() };
        assert!(b.by_district);
        assert_eq!(b.selection, Selection::Election { method: VoteMethod::PROPORTIONAL, franchise: "is_adult".into(), weight: "1".into(), candidacy: "is_adult".into() });
        let g = b.seat_groups();
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].constituency, Constituency::EachDistrict { under: String::new(), seats_each: 1 });
        assert_eq!(b.total_seats(), 5);
        let Clause::Levy(l) = parse(json!({"type": "levy", "base": "property", "rate": "0.01", "good": null})) else { panic!() };
        assert_eq!(l.base, LevyBase::BuildingValue);
        assert!(l.good.is_empty() && l.who == "true" && l.evasion_fine_multiple == 2.0);
        let Clause::Conduct(c) = parse(json!({"type": "conduct", "action": "hire"})) else { panic!() };
        assert_eq!(c.action, Action::Employ);
        assert_eq!(Action::from_name("own"), Some(Action::OwnProperty));
        assert_eq!(Action::from_name("vote"), Some(Action::Vote));
        assert!(Action::Vote.is_duty() && Action::Practise.may_be_required() && !Action::Buy.may_be_required());
        for a in ALL_ACTIONS { assert_eq!(Action::from_name(a.name()), Some(a)); }
        // A bad method is refused with words a drafter can act on.
        let bad: Result<Selection, _> = serde_json::from_value(json!({"by": "election", "method": "acclaim"}));
        assert!(bad.unwrap_err().to_string().contains("unknown voting method"));
        // v1's single override body and the new list read as one requirement.
        let v: VetoDef = serde_json::from_value(json!({"office": "Reeve", "override_body": "Moot", "overrides": [["Elders", 0.75]]})).unwrap();
        assert_eq!(v.required(), vec![("Moot".to_string(), 0.667), ("Elders".to_string(), 0.75)]);
        assert!(VetoDef { office: "Reeve".into(), ..Default::default() }.required().is_empty());
        // A v1 court clause is a court that does not review.
        let c: CourtDef = serde_json::from_value(json!({"mode": "judge", "office": "Reeve"})).unwrap();
        assert_eq!(c, CourtDef { mode: CourtMode::Judge { office: "Reeve".into() }, review: false, seats: 0 });
    }

    #[test]
    fn a_unit_is_an_agency_that_enforces() {
        let Clause::Unit(u) = parse(json!({"type": "unit", "name": "Watch", "staff": 4, "wage": 1.5, "bounty": 2.0, "commander": "Reeve", "mandate": ["The Peace"]})) else { panic!() };
        let a = AgencyDef::from_unit(&u);
        assert_eq!(a.head, "Reeve");
        assert_eq!(a.as_unit().unwrap(), u);
        assert!(AgencyDef::from_clerks("Clerks", 2, 0.0).as_unit().is_none());
        assert!(AgencyDef::from_research("Scholars", "f", 9.0).has_task(|t| matches!(t, Task::Research { .. })));
    }

    /// A mixed-member house as one statute: district seats by plurality on the general roll, a second roll
    /// returning its own district seats, list seats that top the house up to the list vote, three-year terms,
    /// and an executive chosen by and answerable to the house.
    #[test]
    fn a_mixed_member_house_can_be_written() {
        let s: Statute = serde_json::from_value(json!({
            "title": "The House Act",
            "clauses": [
                {"type": "status", "name": "second_roll", "gain": [{"by": "purchase", "fee": "0", "who": "has(\"old_families\")"}]},
                {"type": "body", "name": "House", "term_days": 84, "groups": [
                    {"name": "general seats", "seats": 6, "selection": {"by": "election", "method": "plurality"}, "constituency": {"kind": "each_district", "seats_each": 1}, "roll": "!has(\"second_roll\")"},
                    {"name": "second-roll seats", "seats": 2, "selection": {"by": "election", "method": "plurality"}, "constituency": {"kind": "named", "districts": ["North", "South"]}, "roll": "has(\"second_roll\")"},
                    {"name": "list seats", "seats": 5, "compensatory": true,
                     "selection": {"by": "election", "method": {"proportional": {"formula": "sainte_lague", "threshold": 0.05, "waiver_seats": 1, "overhang": true}}}}
                ]},
                {"type": "office", "name": "First Minister", "powers": ["command", "appoint"], "selection": {"by": "appointment", "appointer": "House"},
                 "removal": [{"step": "body", "name": "House"}], "removal_by": [{"who": "body", "name": "House"}], "may_dissolve": ["House"]},
                {"type": "conduct", "mode": "require", "action": "vote", "sanction": {"fine": "2"}},
                {"type": "conduct", "action": "found_party", "who": "!is_adult"}
            ]
        })).unwrap();
        assert!(s.is_constitutional());
        let Clause::Body(house) = &s.clauses[1] else { panic!() };
        assert_eq!(house.total_seats(), 13);
        let groups = house.seat_groups();
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].roll, "!has(\"second_roll\")");
        assert_eq!(groups[1].constituency, Constituency::Named { districts: vec!["North".into(), "South".into()] });
        assert!(groups[2].compensatory && groups[2].constituency == Constituency::AtLarge && groups[2].roll == "true");
        let Selection::Election { method, .. } = &groups[2].selection else { panic!() };
        assert_eq!(*method, VoteMethod::Proportional { formula: Formula::SainteLague, threshold: 0.05, waiver_seats: 1, open: false, overhang: true });
        let Clause::Office(pm) = &s.clauses[2] else { panic!() };
        assert_eq!(pm.selection, Selection::Appointment { appointer: "House".into(), consent: None });
        assert_eq!(pm.removal, vec![Step::Body { name: "House".into(), threshold: 0.5 }]);
        assert_eq!(pm.may_dissolve, vec!["House".to_string()]);
        for c in &s.clauses { round(c); }
    }

    /// A separated-powers frame at town scale, as a short series of constitutional statutes: two chambers
    /// (one apportioned by people with single-member seats and short terms, one of two per district in three
    /// staggered classes), an executive chosen through a college of the districts and limited to two terms,
    /// a veto both chambers must override, judges named with consent and removable only by impeachment and
    /// trial, a reviewing court, rights, competences split between the town and its districts, and amendment
    /// by both chambers and three quarters of the districts.
    #[test]
    fn a_separated_powers_frame_can_be_written() {
        let frame: Vec<Statute> = serde_json::from_value(json!([
            {"title": "Of the Chambers", "clauses": [
                {"type": "body", "name": "House", "term_days": 56, "groups": [
                    {"name": "members", "seats": 9, "reapportion_days": 280, "selection": {"by": "election", "method": "plurality"},
                     "constituency": {"kind": "apportioned", "by": "people", "min_each": 1, "single_member": true}}]},
                {"type": "body", "name": "Senate", "term_days": 168, "groups": [
                    {"name": "senators", "seats": 6, "classes": 3, "selection": {"by": "election"}, "constituency": {"kind": "each_district", "seats_each": 2}}]}
            ]},
            {"title": "Of the Executive", "clauses": [
                {"type": "office", "name": "President", "powers": ["decree", "command", "pardon", "appoint"], "term_days": 112, "term_limit": 2,
                 "decree_matters": [{"clause": "agency"}, {"clause": "unit"}, {"clause": "clerks"}],
                 "selection": {"by": "indirect", "college": {"kind": "districts", "electors": "seats_in(\"House\") + seats_in(\"Senate\")", "winner_take_all": true, "method": "plurality"}},
                 "removal": [{"step": "body", "name": "House"}, {"step": "body", "name": "Senate", "threshold": 0.667}], "removal_by": [{"who": "body", "name": "House"}]}
            ]},
            {"title": "Of the Courts", "clauses": [
                {"type": "body", "name": "Justices", "seats": 3, "term_days": 0, "selection": {"by": "appointment", "appointer": "President", "consent": ["Senate", 0.5]},
                 "removal": [{"step": "body", "name": "House"}, {"step": "body", "name": "Senate", "threshold": 0.667}], "removal_by": [{"who": "body", "name": "House"}]},
                {"type": "court", "mode": "bench", "body": "Justices", "review": true}
            ]},
            {"title": "Of Lawmaking", "clauses": [
                {"type": "procedure", "proposers": [{"who": "body", "name": "House"}, {"who": "body", "name": "Senate"}],
                 "steps": [{"step": "body", "name": "House"}, {"step": "body", "name": "Senate"}],
                 "veto": {"office": "President", "overrides": [["House", 0.667], ["Senate", 0.667]]}},
                {"type": "procedure", "constitutional": true, "proposers": [{"who": "body", "name": "House"}, {"who": "body", "name": "Senate"}],
                 "steps": [{"step": "body", "name": "House", "threshold": 0.667}, {"step": "body", "name": "Senate", "threshold": 0.667},
                           {"step": "districts", "share": 0.75, "by": {"kind": "body", "name": "Assembly"}}]}
            ]},
            {"title": "Of Rights", "clauses": [
                {"type": "right", "name": "assembly", "protects": {"kind": "conduct", "action": "protest", "when": "!is_night"}},
                {"type": "right", "name": "equal treatment", "protects": {"kind": "equal", "by": ["sex", "immigrant", "district"]}},
                {"type": "right", "name": "due process", "protects": {"kind": "process", "court": "jury", "max_fine": "10"}},
                {"type": "right", "name": "just compensation", "protects": {"kind": "property", "compensation": 1.0}},
                {"type": "right", "name": "no confiscatory tax", "protects": {"kind": "levy_cap", "base": "income", "max_rate": "0.5"}},
                {"type": "right", "name": "the vote", "protects": {"kind": "franchise", "who": "is_adult"}}
            ]},
            {"title": "Of the Town and its Districts", "clauses": [
                {"type": "competence", "of": "", "matters": [{"clause": "levy", "about": "import"}, {"clause": "levy", "about": "export"}, {"clause": "mint"}], "exclusive": true},
                {"type": "competence", "of": "districts of Testhold", "matters": [{"clause": "zone"}, {"clause": "levy", "about": "land_value"}, {"clause": "conduct"}]}
            ]}
        ])).unwrap();
        assert!(frame.iter().all(|s| s.is_constitutional() || s.title == "Of the Courts" || s.title == "Of Lawmaking"));
        for s in &frame { for c in &s.clauses { round(c); } }

        let Clause::Body(house) = &frame[0].clauses[0] else { panic!() };
        let g = &house.seat_groups()[0];
        assert_eq!(g.constituency, Constituency::Apportioned { under: String::new(), by: "people".into(), min_each: 1, single_member: true });
        assert_eq!((g.reapportion_days, house.term_days), (280, 56));
        let Clause::Body(senate) = &frame[0].clauses[1] else { panic!() };
        assert_eq!(senate.seat_groups()[0].classes, 3);

        let Clause::Office(pres) = &frame[1].clauses[0] else { panic!() };
        assert_eq!(pres.term_limit, 2);
        assert!(pres.powers.contains(&Power::Appoint) && pres.decree_matters.len() == 3);
        let Selection::Indirect { college: College::Districts { electors, winner_take_all, method, under } } = &pres.selection else { panic!() };
        assert!(electors.contains("seats_in") && *winner_take_all && *method == VoteMethod::Plurality && under.is_empty());
        assert_eq!(pres.removal.len(), 2);
        assert_eq!(pres.removal[1], Step::Body { name: "Senate".into(), threshold: 0.667 });

        let Clause::Body(justices) = &frame[2].clauses[0] else { panic!() };
        assert_eq!(justices.selection, Selection::Appointment { appointer: "President".into(), consent: Some(("Senate".into(), 0.5)) });
        assert_eq!(justices.term_days, 0);
        let Clause::Court(court) = &frame[2].clauses[1] else { panic!() };
        assert!(court.review && court.mode == CourtMode::Bench { body: "Justices".into() });

        let Clause::Procedure(ordinary) = &frame[3].clauses[0] else { panic!() };
        assert_eq!(ordinary.veto.as_ref().unwrap().required(), vec![("House".to_string(), 0.667), ("Senate".to_string(), 0.667)]);
        let Clause::Procedure(amend) = &frame[3].clauses[1] else { panic!() };
        assert!(amend.constitutional);
        assert_eq!(amend.steps[2], Step::Districts { under: String::new(), share: 0.75, by: Ratify::Body { name: "Assembly".into() } });

        let Clause::Right(r) = &frame[4].clauses[0] else { panic!() };
        assert_eq!(r.protects, Protection::Conduct { action: Action::Protest, who: "true".into(), when: "!is_night".into() });
        let Clause::Competence(c) = &frame[5].clauses[1] else { panic!() };
        assert!(!c.exclusive && c.of.starts_with("districts of") && c.matters[1] == Matter { clause: "levy".into(), about: "land_value".into() });
    }

    #[test]
    fn prices_resolve_by_name() {
        let codex = Codex::default();
        assert_eq!(resolve_priced(&codex, "Rent", ""), Some(Priced::Rent));
        assert_eq!(resolve_priced(&codex, "wage", ""), Some(Priced::Wage(None)));
        assert_eq!(resolve_priced(&codex, "wage", "nosuchcraft"), None);
        assert_eq!(resolve_priced(&codex, "nosuchgood", ""), None);
    }
}
