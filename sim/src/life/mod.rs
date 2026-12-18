//! Daily life: the planner over practices, wants, doses, wellbeing, opinions,
//! voice.
//!
//! STATUS: contract and skeleton. The parts the engine and every other module
//! stand on are REAL: bringing a person's wants up to date (`catch_up`,
//! `want_now`), walking (`go` and arrival), holding and interrupting, doses,
//! learning. The planner itself (`next`) is a STUB that leaves people idle,
//! and wellbeing and opinions are stubs. v1's planner, wellbeing, opinions
//! and voice are in `sim/legacy/life/`: the wellbeing parts, trust, opinions
//! and the shape of the day carry over; its fixed list of activities does
//! not - what there is to do is the codex's practices, found by what they
//! yield.
//!
//! Nothing here gives anyone a goal. A person has wants, circumstances,
//! sixteen preferences and a taste; what they do follows from those.
//!
//! What this module owns
//! ---------------------
//!  * `Person::{wants, wants_at, doses, activity, until, travel, next, doing, thought}`, `Person::mind`;
//!  * `Person::{skills, education}` (through `learn`), `Person::friends`;
//!  * `Person::{wellbeing, trust, opinions}`; the nightly folding and clearing of `Person::felt`.
//!
//! The engine's bargain (design principle 9)
//! -----------------------------------------
//! Nobody is visited between the end of one activity and the end of the next. When a person's `until` comes
//! round, the engine calls `catch_up` and then `next`, once. `next` must leave them with something to do that
//! ends in the future (`World::wake_at`), or the engine parks them for a slot or two. So:
//!  * everything that happens *during* an activity is reckoned when it ends (or is cut short): wants over the
//!    interval in `catch_up`, work in `economy::work_done`, a practice's yields when it is finished;
//!  * anything another module needs a person to do or stop doing goes through `go`, `hold` or `interrupt`.
//!
//! What `next` must do (the planner)
//! ---------------------------------
//! In order: finish what just ended (arrive, if it was a walk: `set_loc`, `law::toll`, begin the `Plan`; credit
//! a practice's yields; report a stint with `economy::work_done`, a gig with `economy::gig_done`); honour what
//! binds them (jail; an engagement whose hours have come: `World::shift_at`; a duty: `law::duty`; a post:
//! `enforce::post_for`; a ballot: `gov::has_ballot`; a protest they mean to join: `gov::wants_to_protest`);
//! otherwise choose, by cheap arithmetic over their wants, the practice that best answers what is lowest for
//! what it costs them in coin and time - known practices only (`Codex::practice_known`), in season, at this hour,
//! of their age, lawful for them (`law::attempt(Practise)` and `(Consume)`), with its goods in the house
//! (`economy::take_stock`) or bought on the way (`economy::offer`, `buy`, `offer_at`, `buy_service`), its kit
//! owned, weighted by how its taste sits with theirs and (for a vice) by their temperance. Shopping, seeking work
//! (`economy::best_opening`, `apply_for`, `best_gig`) or lodging (`housing::seek`), and in want kin, foraging,
//! begging or theft, are choices of the same kind. Call `law::attempt` for every act the law might care about,
//! with a truthful `Act`, and honour the verdict.
//!
//! Large decisions - take or leave an engagement, move house, found a firm, borrow, have a child,
//! stand for office - are made by the modules that own those things, by asking `wellbeing_now` / `reweigh` with
//! and without. Use them; do not invent parallel arithmetic.
use crate::codex::Effect;
use crate::types::*;
use serde::{Deserialize, Serialize};

mod acts;
mod errands;
mod index;
mod menu;
pub use menu::KIT_HELD;
mod opinion;
mod plan;
mod sense;
mod efficacy;
pub mod standin;
pub mod tend;
mod trace;
mod voice;
mod wellbeing;

pub use index::Index;
pub use menu::Entry;
pub use errands::{helpings, larder_days};

/// Why goods went from one house to another (for reports): a gift brought, a gift asked for, food lent, a loan given
/// back, pay for work, board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moved { Gift, Asked, Lent, Repaid, Paid, Board }
pub const MOVED: [Moved; 6] = [Moved::Gift, Moved::Asked, Moved::Lent, Moved::Repaid, Moved::Paid, Moved::Board];
pub use errands::principal;
pub use plan::explain;
pub use trace::trace;
pub use wellbeing::{children_term, empathy, empathy_slope, empathy_with, comfort_at, comfort_part, part_slope, part_slope_at, free_slope, relish_slope, roof_slope, parts_now, want_terms, shield, ward};
pub use sense::{broke, hear, saw};

/// Points a day each want falls by of itself on a world that does not say otherwise (the test fixture's rates).
/// A generated world carries its own in `Codex::want_fall`, and that is what `level_at` reads.
pub const WANT_FALL: [f32; N_WANT] = [
    90.0, // sustenance: three meals' worth
    70.0, // rest: a night's worth
    35.0, // company
    35.0, // diversion
    2.0,  // health
    10.0, // comfort
    6.0,  // standing
    4.0,  // safety
    20.0, // intimacy: a couple's two or three times a week (Westoff 1974)
];

/// The most doses one person carries at once (the oldest is dropped).
pub const MAX_DOSES: usize = 12;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LifeState {
    /// Each statute's count of punishments as of last night, to tell which rules people were punished under today.
    pub punished_seen: Vec<(StatuteId, u32)>,
    /// Per household (by `HouseholdId`): who is out doing its marketing, what it is saving toward, who minds its
    /// small children.
    pub hh: Vec<HhMind>,
    /// What everyone shares and wellbeing is measured against, taken each night (so that reading one person's
    /// wellbeing never walks the town).
    pub town: Town,
    /// True when the neighbouring modules are played by `standin` (test drivers, traces and timings while
    /// `economy` and `housing` are being written). Never set in a real game.
    pub standin: bool,
    /// True when a test harness plays the households' buying and eating itself (`sim/tests/common/synth.rs`): people only go
    /// to what binds them (work, lessons, posts, summonses) and otherwise stay at home, buying, eating and stealing
    /// nothing. Never set in a real game.
    pub skeleton: bool,
    /// The stand-in's book of rooms let by the night: who took one, and when (it is theirs until the next morning).
    pub rooms: Vec<(HouseholdId, u32)>,
    /// The planner's look-up tables (places by building type, open-air places, practices by want), rebuilt each
    /// morning and whenever the town's buildings change in number. Not saved: rebuilt on first use after a load.
    #[serde(skip)]
    pub index: Index,
    /// Changes to the law already settled for what people did toward them (`efficacy`): the statute, whether it
    /// was a repeal, and the night it was settled (kept two nights).
    pub settled: Vec<(StatuteId, bool, i32)>,
    /// Points of sustenance eaten in town since the counter was last cleared (by whoever reads it: a diagnostic,
    /// what `budget::fed_from_eaten` reads fed from).
    pub eaten: f32,
    /// The same by way of eating (practice index), kept only while a diagnostic has sized it. Not saved.
    #[serde(skip)]
    pub eaten_by: Vec<f32>,
    /// Goods handed from one house to another since a report last read it (giver's house, receiver's, good,
    /// quantity, why), kept only while a report has set it. Not saved.
    #[serde(skip)]
    pub gifts: Option<Vec<(HouseholdId, HouseholdId, GoodId, f32, Moved)>>,
    /// Slots worked at winning things from the land for households since the counter was last cleared (a
    /// diagnostic). Not saved.
    #[serde(skip)]
    pub gathered: f32,
    /// What that work brought in, in points of sustenance by the best known way of eating each thing (a diagnostic).
    #[serde(skip)]
    pub gathered_pts: f32,
    /// Units of each good won from the land for households since the counter was last cleared, kept only while a
    /// diagnostic has sized it. Not saved.
    #[serde(skip)]
    pub gathered_by: Vec<f32>,
    /// What spoiled of households' food since the counter was last cleared, in points by the best way of eating each
    /// good (a diagnostic). Not saved.
    #[serde(skip)]
    pub spoiled_pts: f32,
    /// Sustenance eaten past fullness since the counter was last cleared, in points: what went to making up a loss
    /// (`room`), and what was laid on above a well-fed body (a diagnostic). Not saved.
    #[serde(skip)]
    pub past_full: (f32, f32),
    /// In a future run to measure what things are worth (`npu`): keep each night's day, part by part, for everyone
    /// (`day_parts`, by person; absent people's rows are zeros). Never set in the real world.
    #[serde(skip)]
    pub record_days: bool,
    #[serde(skip)]
    pub day_parts: Vec<[f32; N_PARTS]>,
}

/// What a household's members settle among themselves without a word: who is out buying, what the house is
/// saving toward, who stays in with the small children.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HhMind {
    /// Someone is out buying for the house until this slot.
    pub shop_until: u32,
    /// The kit (a durable some practice of theirs needs) the house is saving toward, and what it costs.
    pub saving_for: Option<(GoodId, f32)>,
    /// Who stays in with the small children today (None if there are none, or nobody can).
    pub minder: Option<PersonId>,
    /// Bumped when what the house owns changes enough that its members' shortlists should be drawn again.
    pub stamp: u32,
    /// Someone looked into what the house lacks: not looked into again until this slot (sooner once someone shops).
    pub quiet_until: u32,
    /// What they found the house lacks (good, worth, quantity), if anything, and who sells it (firm, where, price).
    pub need: Option<(GoodId, f32, f32)>,
    pub need_offer: Option<(FirmId, PlaceId, f32)>,
    /// The day (plus one) the home's quality was last read, and what it was (it changes slowly).
    pub q_home: (i32, f32),
    /// The day (plus one) the house last weighed what to eat, and the dish it settled on: kept to through the day
    /// unless what it needs can no longer be had (prices and stocks move daily; the weighing is redone then).
    pub food_pick: (i32, Option<PracticeId>),
    /// What the house could make for itself with its own hands, looked into with its shopping (`tend::weigh`).
    pub tend: Option<tend::Tend>,
    /// The stint one of them could best work for another house, for goods, looked into with it (`agree::help_offer`).
    #[serde(default)]
    pub help: Option<crate::agree::Help>,
}

/// The town-wide readings wellbeing is measured against, refreshed nightly: only what everyone can know (how the
/// law has changed). How others fare and how lawless the town is, each person hears from those they deal with.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Town {
    /// How much the rules have changed in the last fortnight.
    pub churn: f32,
}

/// What a person has lived through under one statute in force.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Lived {
    pub sid: StatuteId,
    /// Day they first lived under it.
    pub since: i32,
    /// Their wellbeing when it took effect.
    pub wb_at: f32,
    /// Its direct cost (-) or payment (+) to them, in days of income per day.
    pub direct: f32,
    /// Things it stopped them doing or made them do, in days of income (fades).
    pub hit: f32,
    pub known: bool,
    /// It was in force before their first night here: they have known no life without it to set the life since
    /// against.
    pub before: bool,
}

/// Per-person planner state and the history wellbeing and trust are judged against. Extend freely.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Mind {
    /// The day `flags` and the daily counters belong to.
    pub day: i32,
    pub flags: u32,
    /// Slots spent today at work, on compelled labour or locked up.
    pub toil: u16,
    /// The slot at which the present activity began (set whenever one begins): how long a stint cut short had run.
    pub began: u32,
    /// False until the first night's wellbeing has been taken.
    pub seen: bool,
    /// Their usual wellbeing: a slow average, what "how they used to fare" means.
    pub base: f32,
    /// Nights whose wellbeing has gone into `base` (counted up to the month it averages over).
    pub nights: u16,
    /// How unsettled their own circumstances have lately been (fades).
    pub upheaval: f32,
    pub lived: Vec<Lived>,
    /// The statute that most recently stopped them doing something, and when.
    pub barred: Option<(StatuteId, u32)>,

    // ---- the planner
    /// Their shortlist: the few practices they turn to for each want, with where they would do each.
    pub menu: Vec<Entry>,
    /// The day the shortlist was drawn, and the household stamp, home and what it was drawn from (`menu::drawn_from`)
    /// it was drawn for (stale when any moves).
    pub menu_day: i32,
    pub menu_stamp: u32,
    pub menu_home: Option<PlaceId>,
    #[serde(default)]
    pub menu_from: u64,
    /// What they set out to do (bought or begun on arrival, credited when done).
    pub intent: Intent,
    /// The practices done today and when.
    pub recent: Vec<(PracticeId, u32)>,
    /// Practices the law stopped them doing today (not tried again until tomorrow).
    pub blocked: Vec<PracticeId>,
    /// A gig they have taken, and the slot it begins: it binds them like a stint.
    pub gig: Option<(GigId, u32)>,
    /// The part of a helping the meal now begun was (0: a whole one), credited when it ends (`plan::helping`).
    pub portion: f32,

    // ---- the day as lived, for wellbeing
    /// Want levels summed over the slots since the morning, and the slots summed.
    pub sums: [f32; N_WANT],
    pub ticks: u32,
    /// The slot to which `sums` run (they may run past `wants_at`: the night's tally reads without catching up).
    pub summed_to: u32,
    /// Slots of the day that were their own (not at work, compelled or locked up).
    pub free: u16,
    /// Theft suffered lately, in days of income (fades): what makes a street feel unsafe.
    pub robbed: f32,
    /// Effects that work on a person and that others read (a ward that makes offences by or against them noticed,
    /// a candour, a shield against a hazard), each until a slot.
    pub wards: Vec<(Effect, u32)>,
    /// The shift in each preference that lasting `Disposition` doses have put on them, as last applied.
    pub applied: [f32; N_PREFS],
    /// Their own night (bed and rising hours) as reckoned on a day (plus one) with so many engagements.
    pub night: (i32, u8, f32, f32),
    /// What they have seen of their partner, by the hour of the day, when at home themselves: whether the partner
    /// was home and free (mean over the last `Foresight::window` times, and how many it rests on).
    pub partner_home: Vec<(f32, u32)>,

    // ---- what changed in their circumstances (for upheaval) and what they have come to expect
    pub snap_jobs: u32,
    pub snap_home: Option<PlaceId>,
    pub snap_household: HouseholdId,
    pub snap_size: u8,
    pub income_base: f32,
    pub transfer_base: f32,
    pub last_pay: f32,

    // ---- what they take the town to think
    /// What the people they deal with think of each statute, as they last heard it (`decide::perceived_approval`
    /// reads it; `sense::nightly` refreshes it every few nights, staggered, and at once for a statute new to them).
    /// Kept a while after a statute is struck: what was thought of it at the end is remembered.
    pub sense: Vec<Sensed>,
    /// Breaches of each statute they have committed, seen or suffered lately (`sense::broke`, `sense::saw`).
    pub witnessed: Vec<Witnessed>,
    /// How those they deal with fare and what trouble they tell of, as last heard (wellbeing's community and
    /// security parts read it).
    pub fellows: Fellows,
    /// Points of sustenance the body has taken in (up to full) since they came into the town: what they ate; and
    /// what it has drawn as of `Person::wants_at` (at the rate it falls for them, floor or no floor): what they
    /// needed. `health::FedBook` reads both a day at a time (`ate`, `drawn`).
    pub ate: f32,
    pub drew: f32,
    /// A cooked meal carried from home to be eaten away (a lunch pail; a small child's carried for them): the way of
    /// eating it is the meal of, and the home whose pot it was cooked in. Its goods left the larder when it was put
    /// up (`pack`); it is eaten away from home when hunger comes (`errands::bite`), and kept till then.
    pub carried: Option<(PracticeId, PlaceId)>,
}

/// What someone has gathered of how the people they deal with see one statute.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Sensed {
    pub sid: StatuteId,
    /// The weighted mean of the views they have heard (household, kin, friends by affinity, workmates)...
    pub heard: f32,
    /// ...and the weight of those voices together (0: they know nobody with a view).
    pub weight: f32,
    /// Their own view when they last heard (stands in for it once their own view is gone with the statute).
    pub own: f32,
    /// How far those they deal with have lately broken it, as heard: their weight among those adults (counting one
    /// who has broken it, and - at half weight - offences each tells of), and the weight of them all with those
    /// tales. `decide::perceived_flout` reads them with what the person has done and seen themselves.
    pub ring_broke: f32,
    pub ring: f32,
}

/// What someone knows at first hand of how one statute is kept: their own breaches of it lately, and those they
/// saw or suffered (each fading over a few weeks).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Witnessed {
    pub sid: StatuteId,
    pub broke: f32,
    pub seen: f32,
}

/// How the people someone deals with beyond their household and kin (friends, those they work beside, the
/// neighbours under their roof) fare, and the trouble everyone they deal with tells of, as last heard (`sense`).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Fellows {
    /// Their weighted mean self-regarding wellbeing, and the weight of them together (0: nobody).
    pub wellbeing: f32,
    pub weight: f32,
    /// Offences seen or suffered lately, per person they deal with (each counted up to a few).
    pub trouble: f32,
}

/// What someone set out to do: bought, served or taken when they arrive, credited when it is done.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "intent")]
pub enum Intent {
    #[default]
    None,
    /// A practice: from whom its service is bought (if it uses one), whose home it is done in (a visit), and the
    /// slots it was planned to take (a night may be cut to what is needed).
    Practice { practice: PracticeId, firm: Option<FirmId>, host: Option<PersonId>, slots: u16 },
    /// Sleep with no practice to name (sleeping where they can, at an hour no practice of sleep begins).
    Sleep,
    /// A stint of work at this firm (remembered by firm, not by index: indices shift when an engagement ends).
    Work { firm: FirmId },
    /// Buying for the household: the good chiefly wanted, from whom, how much.
    Shop { firm: FirmId, good: GoodId, qty: f32 },
    /// Looking for work (a gig or an opening), or for somewhere to stay.
    SeekWork,
    SeekHome,
    /// Taking what is not theirs.
    Steal { from: Mark, good: Option<GoodId>, value: f32 },
    /// Asking kin and friends for food.
    Ask,
    /// Taking food to someone they care for.
    Give { to: PersonId },
    /// Working a recipe for the household (`tend`): at home, or on a parcel.
    Tend { recipe: RecipeId, parcel: Option<ParcelId>, place: PlaceId },
    /// Working another house's recipe for goods (`agree::help_offer`), under agreement `deal`, for `slots`.
    Help { recipe: RecipeId, parcel: Option<ParcelId>, place: PlaceId, deal: u32, slots: u16 },
    /// Raising or mending the house's roof with their own hands (`tend::works_option`).
    Raise { parcel: ParcelId },
}

/// Whom a theft is from.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "mark", content = "id")]
pub enum Mark { Firm(FirmId), Household(HouseholdId), Person(PersonId) }

// ------------------------------------------------------------ wants and doses

/// What a body making up a loss takes beyond a full stomach, in points of sustenance: what it lacks of a well-fed
/// body (`demography::body::reserve`). Food eaten past fullness goes to that first: a wasted body feels hungrier
/// (its hunger returns faster, `Body::appetite`) and eats past fullness while there is food at hand - the
/// semi-starved of the Minnesota study ate 5,000 kcal and more a day once food was free (Keys et al. 1950), the
/// hyperphagia of refeeding. Nothing for any other want.
pub fn room(w: &World, p: PersonId, want: Want) -> f32 { if want == Want::Sustenance { (-crate::demography::body::reserve(w, p)).max(0.0) } else { 0.0 } }
/// What eating `sust` points of sustenance by a practice gives this person in pleasure, apart from the relief of
/// hunger: in customary meals' servings, by their taste for the way it is eaten (`acts::liked`: favoured food
/// pleases more), and less for each serving of the same food already eaten today, the k-th pleasing 1/k as much
/// (integrated over the helping, so it falls within a meal as well): a food's pleasantness falls as it is eaten
/// while that of others holds (sensory-specific satiety; offered sandwiches of four fillings rather than one,
/// people ate a third more, Rolls et al. 1981). The 1/k is the plainest falling form, not a measured curve. Cooked
/// food's greater pleasure (Wobber, Hare & Wrangham 2008) is in the codex's own yields for its hot and dressed
/// meals (comfort, diversion, company), not doubled here. As hungry, so pleased: the pleasure follows the body's
/// drive to eat (`Body::drive`), more for a wasted body, less for one carrying a surplus (alliesthesia: Cabanac 1971).
/// Weighed in the leisure part (`Within::relish`).
pub fn relish(w: &World, p: PersonId, pr: &crate::codex::Practice, sust: f32) -> f32 {
    let Some(per) = w.get_person(p) else { return 0.0 };
    let serving = w.codex.culture.meal.max(1e-3);
    let s = (sust / serving).max(0.0);
    if s <= 0.0 { return 0.0; }
    let good = pr.inputs.first().map_or(0, |x| x.0.ix() as u32 + 1);
    let had = if good != 0 && per.felt.ate_last.0 == good { per.felt.ate_last.1 } else { 0.0 };
    per.body.drive() * acts::liked(w, p, &pr.taste) * ((1.0 + had + s) / (1.0 + had)).ln()
}
/// Eaten: the pleasure of it felt (`relish`), and the food counted for the next helping's.
pub fn relished(w: &mut World, p: PersonId, pr: crate::codex::PracticeId, sust: f32) {
    let pr = w.codex.practice(pr);
    let r = relish(w, p, pr, sust);
    let good = pr.inputs.first().map_or(0, |x| x.0.ix() as u32 + 1);
    let s = (sust / w.codex.culture.meal.max(1e-3)).max(0.0);
    let Some(per) = w.persons.get_mut(p.ix()) else { return };
    per.felt.relished += r;
    per.felt.ate_last = if good != 0 && per.felt.ate_last.0 == good { (good, per.felt.ate_last.1 + s) } else { (good, s) };
}
/// A want's level for a person as of this slot, without writing anything: the stored level less what has fallen
/// since `wants_at` at the want's rate and whatever doses quicken or slow it. What anyone outside the planner
/// should read (`scope`'s `health`, `demography`'s mortality, `stats`). REAL.
pub fn want_now(w: &World, p: PersonId, want: Want) -> f32 {
    let Some(per) = w.get_person(p) else { return 0.0 };
    level_at(per, want, w.slot, &w.codex.want_fall)
}
/// How fed a person is, by the body's own rule (the one a night's sleep mends by): their sustenance where it
/// stands now, or as it has stood on average over the day so far (from four hours of it), whichever is higher,
/// over 40, at most 1. A whole 1 is a fed day; less and the night does not mend in full.
pub fn fed(w: &World, p: PersonId) -> f32 {
    let Some(per) = w.get_person(p) else { return 0.0 };
    let (s, fall) = (Want::Sustenance, &w.codex.want_fall);
    let (mut sum, mut ticks) = (per.mind.sums[s as usize], per.mind.ticks);
    let from = per.wants_at.max(per.mind.summed_to);
    if w.slot > from { sum += 0.5 * (level_at(per, s, from, fall) + level_at(per, s, w.slot, fall)) * (w.slot - from) as f32; ticks += w.slot - from; }
    let lately = if ticks >= 4 * SLOTS_PER_HOUR { sum / ticks as f32 } else { 0.0 };
    (level_at(per, s, w.slot, fall).max(lately) / 40.0).clamp(0.0, 1.0)
}
/// Sustenance a person's body has drawn since they came into the town, as of now (`Mind::drew`, brought up to date).
pub fn drawn(w: &World, p: PersonId) -> f32 { w.get_person(p).map_or(0.0, |per| drawn_at(per, w.slot, &w.codex.want_fall)) }
/// Sustenance a person's body has drawn that the stomach could not meet, all told, as of now (`Body::unmet`, brought
/// up to date).
pub fn unmet(w: &World, p: PersonId) -> f32 { w.get_person(p).map_or(0.0, |per| per.body.unmet + unmet_since(per, w.slot, &w.codex.want_fall)) }
fn unmet_since(per: &Person, slot: u32, fall: &[f32; N_WANT]) -> f32 {
    let s = Want::Sustenance;
    let draw = fall[s as usize] * per.want_rate(s, slot) * slot.saturating_sub(per.wants_at) as f32 / SLOTS_PER_DAY as f32;
    (draw - per.wants[s as usize]).max(0.0)
}
fn drawn_at(per: &Person, slot: u32, fall: &[f32; N_WANT]) -> f32 {
    let s = Want::Sustenance;
    per.mind.drew + fall[s as usize] * per.want_rate(s, slot) * slot.saturating_sub(per.wants_at) as f32 / SLOTS_PER_DAY as f32
}
/// For `health`'s account of who goes unfed: the practices that fed them so far today, whether the larder holds a
/// helping of any way of eating on their shortlist, and the slots of the day they have toiled.
pub fn meals_today(w: &World, p: PersonId) -> (u32, bool, u16) {
    let Some(per) = w.get_person(p) else { return (0, false, 0) };
    let start = w.slot - w.slot % SLOTS_PER_DAY;
    let facts = &w.life.index.facts;
    let feeds = |x: PracticeId| facts.get(x.ix()).is_some_and(|f| f.yields().iter().any(|(k, y)| *k == Want::Sustenance && *y > 0.0));
    let ate = per.mind.recent.iter().filter(|(x, s)| *s >= start && feeds(*x)).count() as u32;
    let larder = per.mind.menu.iter().any(|e| feeds(e.practice) && facts.get(e.practice.ix()).is_some_and(|f| f.n_goods > 0 && plan::helping(w, per.household, f) > 0.0));
    (ate, larder, if per.mind.day == w.day() { per.mind.toil } else { 0 })
}
fn level_at(per: &Person, want: Want, slot: u32, fall: &[f32; N_WANT]) -> f32 {
    let i = want as usize;
    let days = slot.saturating_sub(per.wants_at) as f32 / SLOTS_PER_DAY as f32;
    (per.wants[i] - fall[i] * per.want_rate(want, slot) * days).clamp(0.0, 100.0)
}
/// Every want's rate at once (`Person::want_rate` for each, in one pass over the doses: the same products).
#[inline]
fn rates_at(per: &Person, slot: u32) -> [f32; N_WANT] {
    let mut r = [1.0f32; N_WANT];
    for d in per.doses.iter().filter(|d| d.until > slot) {
        if let crate::codex::Effect::WantRate { want, factor, .. } = d.effect { r[want as usize] *= factor; }
    }
    r[Want::Sustenance as usize] *= per.body.appetite();
    r
}
/// Every want's level at a slot (`level_at` for each, the rates read once).
#[inline]
fn levels_at(per: &Person, slot: u32, fall: &[f32; N_WANT]) -> [f32; N_WANT] {
    let rate = rates_at(per, slot);
    let days = slot.saturating_sub(per.wants_at) as f32 / SLOTS_PER_DAY as f32;
    let mut l = [0.0f32; N_WANT];
    for i in 0..N_WANT { l[i] = (per.wants[i] - fall[i] * rate[i] * days).clamp(0.0, 100.0); }
    l
}

/// Add to the day's sums the stretch since they were last written, reading each want where it stands (it falls in
/// a straight line from `wants_at`) without bringing the person up to date. The night's tally calls this for
/// everyone; `catch_up` for one.
pub(crate) fn tally(per: &mut Person, slot: u32, fall: &[f32; N_WANT]) {
    let from = per.wants_at.max(per.mind.summed_to);
    if slot <= from { return; }
    let (a, b) = (levels_at(per, from, fall), levels_at(per, slot, fall));
    for i in 0..N_WANT { per.mind.sums[i] += 0.5 * (a[i] + b[i]) * (slot - from) as f32; }
    per.mind.ticks += slot - from;
    per.mind.summed_to = slot;
}

/// Bring a person up to date: write their wants forward to this slot and drop doses that have worn off. Called by
/// the engine just before `next`, and by anything about to change a want (a practice's yield, a cure, a blow).
/// Never called for everyone at once. REAL.
pub fn catch_up(w: &mut World, p: PersonId) {
    let (slot, fall) = (w.slot, w.codex.want_fall);
    let Some(per) = w.persons.get_mut(p.ix()) else { return };
    if per.wants_at >= slot && per.doses.iter().all(|d| d.until > slot) { return; }
    // The day as lived: each want's mean over the interval (it falls in a straight line) goes into the day's sums.
    tally(per, slot, &fall);
    per.mind.drew = drawn_at(per, slot, &fall);
    per.body.unmet += unmet_since(per, slot, &fall);
    per.wants = levels_at(per, slot, &fall);
    per.wants_at = slot;
    per.body.take_up();
    per.doses.retain(|d| d.until > slot);
}

/// Raise (or, negative, lower) one of a person's wants by so many points, as of now. The door for anything
/// outside the planner that feeds or harms someone directly: a hand-out eaten, a hazard's hurt, a beating. REAL.
pub fn add_want(w: &mut World, p: PersonId, want: Want, points: f32) {
    catch_up(w, p);
    let mut beyond = 0.0;
    if let Some(per) = w.persons.get_mut(p.ix()) {
        let v = &mut per.wants[want as usize];
        let was = *v;
        *v = (*v + points).clamp(0.0, 100.0);
        // Eaten past fullness goes to the body: making up a loss first (`room`), then laid on above a well-fed
        // weight (`demography::body`).
        if want == Want::Sustenance { beyond = (was + points - 100.0).max(0.0); }
        if want == Want::Sustenance { per.mind.ate += (*v - was).max(0.0) + beyond; }
    }
    if beyond > 0.0 {
        let made_up = beyond.min(room(w, p, Want::Sustenance));
        w.life.past_full.0 += made_up;
        w.life.past_full.1 += beyond - made_up;
        crate::demography::body::add_reserve(w, p, beyond);
    }
}

/// Something begins to work on a person: a good's or a practice's effect, a sickness, a derangement. Effects that
/// act at once do so (`Heal` moves health now; a heritable `Disposition` moves `genes`); those that last are
/// carried as a `Dose` for their `days` and read through the `Person` methods (`vigour`, `pace`, `want_rate`...).
/// A lasting `Disposition` shifts `prefs` while it lasts: `life`'s nightly pass applies and removes it. `Watch`,
/// `Candour` and `Shield` taken by a person work about that person for a day (read them with `ward`). Effects that
/// work only on places (`Bounty`, `Keeping`, `Amenity`, `Contagion`) are ignored here (`public::PlaceEffect`). REAL.
pub fn dose(w: &mut World, p: PersonId, effect: Effect) {
    catch_up(w, p);
    let slot = w.slot;
    let Some(per) = w.persons.get_mut(p.ix()) else { return };
    let days = match effect {
        Effect::Heal { points } => { let v = &mut per.wants[Want::Health as usize]; *v = (*v + points).clamp(0.0, 100.0); return; }
        Effect::Disposition { pref, shift, heritable: true, .. } => { if let Some(g) = per.genes.0.get_mut(pref as usize) { *g = (*g + shift).clamp(0.0, 1.0); } return; }
        Effect::WantRate { days, .. } | Effect::Mortality { days, .. } | Effect::Fertility { days, .. } | Effect::Disposition { days, .. } | Effect::Vigour { days, .. }
        | Effect::Aptitude { days, .. } | Effect::Pace { days, .. } | Effect::Might { days, .. } | Effect::Foresight { days, .. } => days,
        // Taken by a person (a charm, a sworn word, a warding draught), these work about that person for a day:
        // offences by or against them are noticed more (`ward`), what they say is truer, a hazard harms them less.
        Effect::Watch { .. } | Effect::Candour { .. } | Effect::Shield { .. } => {
            let until = slot + SLOTS_PER_DAY;
            let same = |e: &Effect| std::mem::discriminant(e) == std::mem::discriminant(&effect) && match (e, &effect) { (Effect::Shield { hazard: a, .. }, Effect::Shield { hazard: b, .. }) => a == b, _ => true };
            match per.mind.wards.iter_mut().find(|(e, _)| same(e)) { Some(x) => *x = (effect, until), None => { if per.mind.wards.len() >= 6 { per.mind.wards.remove(0); } per.mind.wards.push((effect, until)); } }
            return;
        }
        _ => return,
    };
    let until = slot + ((days.max(0.0) * SLOTS_PER_DAY as f32).round() as u32).max(1);
    // The same thing taken again lasts longer; it does not stack on itself.
    if let Some(d) = per.doses.iter_mut().find(|d| std::mem::discriminant(&d.effect) == std::mem::discriminant(&effect) && same_target(&d.effect, &effect)) {
        d.effect = effect;
        d.until = d.until.max(until);
        return;
    }
    if per.doses.len() >= MAX_DOSES { per.doses.remove(0); }
    per.doses.push(Dose { effect, until });
}
fn same_target(a: &Effect, b: &Effect) -> bool {
    match (a, b) {
        (Effect::WantRate { want: x, .. }, Effect::WantRate { want: y, .. }) => x == y,
        (Effect::Disposition { pref: x, .. }, Effect::Disposition { pref: y, .. }) => x == y,
        _ => true,
    }
}

/// A person has practised a craft for the equivalent of `days` days of work (a day's stint is about 1; a lesson
/// is what its practice says): their mastery rises toward 1 at the pace the craft's `learn_days` sets, quickened
/// or slowed by anything on them (`Person::aptitude`), and their book-learning with it as far as the craft is
/// bookish. Called by `economy::work_done` (learning by doing) and by the planner for practices that teach
/// (scaled there by `Capability::Teaching`). Common labour teaches nothing. REAL.
pub fn learn(w: &mut World, p: PersonId, skill: SkillId, days: f32) {
    if skill == w.codex.common || days <= 0.0 { return; }
    let Some(def) = w.codex.skills.get(skill.ix()) else { return };
    let (learn_days, bookish) = (def.learn_days.max(1.0), def.bookish.clamp(0.0, 1.0));
    let slot = w.slot;
    let Some(per) = w.persons.get_mut(p.ix()) else { return };
    let step = days * per.aptitude(slot) / learn_days;
    let have = per.mastery(skill);
    // A fair hand (about two thirds) after `learn_days`; mastery beyond comes ever more slowly.
    let now = (have + step * (1.0 - have)).clamp(0.0, 1.0);
    match per.skills.iter_mut().find(|(s, _)| *s == skill) { Some(e) => e.1 = now, None => per.skills.push((skill, now)) }
    per.education = (per.education + bookish * step * 0.5 * (1.0 - per.education)).clamp(0.0, 1.0);
}

// ------------------------------------------------------------ moving people

/// Send a person walking to a place to begin `plan` on arrival (at once if already there). While they walk they
/// are at the street of the district they are bound for. This does not ask the law whether they may go: someone
/// stepping out of their own accord at an hour when being outside is forbidden, or into a place they may not
/// enter, is the planner's to put to `law::attempt(BeOutside / Visit)` before calling this. People being marched
/// somewhere (to jail, out of town) are not asked. REAL.
pub fn go(w: &mut World, p: PersonId, to: PlaceId, plan: Plan) {
    if p.ix() >= w.persons.len() || to.ix() >= w.places.len() || !w.persons[p.ix()].present { return; }
    // Sent by another module: whatever the planner had in mind is set aside.
    w.persons[p.ix()].mind.intent = Intent::None;
    set_out(w, p, to, plan);
}

/// `go`, keeping the planner's intent (which the planner has just set).
fn set_out(w: &mut World, p: PersonId, to: PlaceId, plan: Plan) {
    if p.ix() >= w.persons.len() || to.ix() >= w.places.len() || !w.persons[p.ix()].present { return; }
    catch_up(w, p);
    // The banished go nowhere within the jurisdiction they were banished from but its gates: they stay where they are.
    if w.persons[p.ix()].legal.banished.is_some_and(|j| w.polity.within(w.jur_of_place(to), j)) && !w.map.gates.contains(&to) {
        w.persons[p.ix()].mind.intent = Intent::None;
        let doing = if w.is_fork() { String::new() } else { "Barred from the town".to_string() };
        begin(w, p, Plan { activity: Activity::Idle, slots: 4, doing, arg: 0 });
        return;
    }
    let from = w.persons[p.ix()].loc;
    if from == to && w.persons[p.ix()].travel.is_none() { begin(w, p, plan); return; }
    // Leaving home for a stint away (or a small child taken along): a cooked meal goes with them.
    let away = matches!(plan.activity, Activity::Work(_) | Activity::Tend | Activity::Patrol | Activity::Gig(_)) || plan.activity == Activity::Idle && w.age(p) < SMALL_CHILD_AGE;
    if away && w.persons[p.ix()].travel.is_none() && w.home_of(p) == Some(from) { pack(w, p, from); }
    let slot = w.slot;
    let n = w.travel_slots_for(p, from, to).max(1);
    let street = w.street_of(w.jur_of_place(to));
    let per = &mut w.persons[p.ix()];
    per.civic.protesting = false;
    per.travel = Some(Travel { from, to, depart: slot, arrive: slot + n });
    per.activity = Activity::Travel;
    per.next = Some(plan);
    w.set_loc(p, street);
    w.wake_at(p, slot + n);
    take_along(w, p, from, to);
}

/// A cooked meal put up at `home` to be eaten away (`Mind::carried`): of the ways of eating done at home with the
/// house's own kit whose goods the larder holds, the one worth most to them - what it gives of each want and its
/// pleasure, less what its goods are worth to the house kept (`npu::cost`) - if worth anything. Its goods leave the
/// larder now. Nothing if they carry one already. Bounded by the shortlist and the ways of eating.
fn pack(w: &mut World, p: PersonId, home: PlaceId) {
    let per = &w.persons[p.ix()];
    if per.mind.carried.is_some() || w.life.skeleton { return; }
    let h = &w.households[per.household.ix()];
    let mut pick: Option<(f32, PracticeId)> = None;
    for &id in w.life.index.by_want.get(Want::Sustenance as usize).map(|v| v.as_slice()).unwrap_or(&[]) {
        let pr = w.codex.practice(id);
        if pr.venue != crate::codex::Venue::Home || pr.kit.is_empty() || !errands::feeds_from_larder(w, pr) || !menu::of_age(pr, per.age_on(w.day())) { continue; }
        if pr.kit.iter().any(|k| h.has(*k) < menu::KIT_HELD) || pr.inputs.iter().any(|(g, q)| h.has(*g) < *q) { continue; }
        let mut v: f32 = pr.yields.iter().map(|(k, y)| crate::npu::want_worth(w, p, *k, *y) + if *k == Want::Sustenance { crate::npu::relish_worth(w, p, relish(w, p, pr, *y)) } else { 0.0 }).sum();
        for (g, q) in &pr.inputs { v -= crate::npu::cost(w, p, crate::npu::Holding::Good(*g), *q); }
        if v > 0.0 && pick.is_none_or(|b| v > b.0) { pick = Some((v, id)); }
    }
    let Some((_, x)) = pick else { return };
    let hh = per.household;
    for (g, q) in w.codex.practice(x).inputs.clone() { let took = crate::economy::take_stock(w, hh, g, q); crate::npu::note_use(w, g, crate::npu::via_practice(x), took); }
    w.persons[p.ix()].mind.carried = Some((x, home));
}

/// A grown-up of the house going out takes along any small child of the house who would otherwise be left with no
/// grown-up of the house where they are. Bounded by the household's members.
fn take_along(w: &mut World, p: PersonId, from: PlaceId, to: PlaceId) {
    let day = w.day();
    if w.persons[p.ix()].age_on(day) < 12.0 { return; }
    let hh = w.persons[p.ix()].household;
    let n = w.households[hh.ix()].members.len();
    for k in 0..n.min(16) {
        let m = w.households[hh.ix()].members[k];
        let child = &w.persons[m.ix()];
        // At the place being left, or on the way to it.
        let there = (child.loc == from && child.travel.is_none()) || child.travel.is_some_and(|t| t.to == from);
        if m == p || !child.present || child.age_on(day) >= SMALL_CHILD_AGE || !there || child.jailed_until.is_some() { continue; }
        let minded = w.households[hh.ix()].members.iter().any(|o| { let x = &w.persons[o.ix()]; *o != p && *o != m && x.present && x.loc == from && x.travel.is_none() && x.age_on(day) >= ALONE_AGE });
        if minded { continue; }
        catch_up(w, m);
        cut_short(w, m);
        w.persons[m.ix()].mind.intent = Intent::None;
        let doing = if w.is_fork() { String::new() } else { format!("Along with {}", w.persons[p.ix()].name) };
        set_out(w, m, to, Plan { activity: Activity::Idle, slots: 4, doing, arg: 0 });
    }
}

/// Start `plan` where the person stands: and if it is something of the planner's (a practice to be bought or
/// taken from the larder, a stint, a purchase, a theft), do the part of it that happens at the outset.
fn begin(w: &mut World, p: PersonId, plan: Plan) {
    let (slot, until) = (w.slot, w.slot + plan.slots.max(1));
    let per = &mut w.persons[p.ix()];
    if plan.activity != Activity::Protest { per.civic.protesting = false; }
    per.mind.began = slot;
    per.travel = None;
    per.next = None;
    per.activity = plan.activity;
    per.doing = plan.doing;
    w.wake_at(p, until);
    acts::on_begin(w, p);
}

/// A walk has run its time: put them where they were going and begin what they went for. True if they were walking.
fn arrive(w: &mut World, p: PersonId) -> bool {
    let Some(t) = w.persons[p.ix()].travel else { return false };
    if w.slot < t.arrive { return true; }
    w.set_loc(p, t.to);
    crate::law::toll(w, p, t.to);
    let plan = w.persons[p.ix()].next.take().unwrap_or(Plan { activity: Activity::Idle, slots: 1, doing: String::new(), arg: 0 });
    begin(w, p, plan);
    true
}

/// Keep a person at one activity until a given slot, whatever they were doing: jailed, summoned, struck down.
/// Any walk is cut off where it is (they are at the street they were walking in, unless the caller moves them
/// with `World::set_loc` first). REAL.
pub fn hold(w: &mut World, p: PersonId, activity: Activity, until: u32, doing: &str) {
    if p.ix() >= w.persons.len() { return; }
    catch_up(w, p);
    cut_short(w, p);
    let (fork, slot) = (w.is_fork(), w.slot);
    let per = &mut w.persons[p.ix()];
    per.civic.protesting = false;
    per.travel = None;
    per.next = None;
    per.mind.intent = Intent::None;
    per.activity = activity;
    per.mind.began = slot;
    per.doing = if fork { String::new() } else { doing.to_string() };
    w.wake_at(p, until);
}

/// Whatever a person is doing, they stop and choose again at the next slot: their engagement has ended under
/// them, the building has fallen, they have been released, something has happened that they must answer. REAL.
pub fn interrupt(w: &mut World, p: PersonId) {
    if p.ix() >= w.persons.len() || !w.persons[p.ix()].present { return; }
    catch_up(w, p);
    cut_short(w, p);
    let slot = w.slot;
    let per = &mut w.persons[p.ix()];
    per.civic.protesting = false;
    per.travel = None;
    per.next = None;
    per.mind.intent = Intent::None;
    per.activity = Activity::Idle;
    per.mind.began = slot;
    w.wake_at(p, slot + 1);
}

/// An activity is being ended before its time: reckon the part of it that was done. (Work begun is reported for
/// the slots worked, a gig paid for the part done; a long practice - a night's sleep - yields for the part slept,
/// a short one cut short yields nothing.) Private: `hold` and `interrupt` are the doors.
fn cut_short(w: &mut World, p: PersonId) {
    acts::finish(w, p, true);
}

// ------------------------------------------------------------ the planner

/// A person's activity has ended: finish it and choose what next. Called by the engine for each person the wheel
/// gives up this slot, after `catch_up`, and by nobody else. See the module comment for everything it must do.
///
/// REAL. How the choice is made is in `plan` (the module comment there); what happens as an activity begins and
/// ends is in `acts`; errands (shopping, seeking work or a roof, asking for help, theft) in `errands`.
pub fn next(w: &mut World, p: PersonId) {
    let slot = w.slot;
    let Some(per) = w.get_person(p) else { return };
    if !per.present { return; }
    if per.travel.is_some() { arrive(w, p); crate::engine::probe("life: arrive"); return; }
    if let Some(u) = per.jailed_until { if slot < u { hold(w, p, Activity::Jailed, u, ""); return; } }
    acts::finish(w, p, false);
    crate::engine::probe("life: finish");
    plan::choose(w, p);
    crate::engine::probe("life: choose");
}

// ------------------------------------------------------------ wellbeing and opinions

/// Wellbeing as it stands this instant, from current state (no smoothing): the ten parts (docs/DESIGN-v1.md, with
/// comfort and leisure now built from the eight wants: comfort from sustenance, rest, health, comfort and safety;
/// leisure from company, diversion and free hours), weighed by the person's preferences. The one number every
/// large decision compares. Forecasts sample it nightly. Cheap: it reads the person, their household and the
/// town readings taken last night, never the whole town. REAL (see `wellbeing` for the parts).
pub fn wellbeing_now(w: &World, p: PersonId) -> Wellbeing {
    let Some(per) = w.get_person(p) else { return Wellbeing::default() };
    reweigh(&per.prefs, parts_now(w, p))
}

/// The wealth part of wellbeing as it would stand for a household with `per_adult` coins and property for each
/// adult, where a day's living costs `cost_of_living`: measured against two months' living, and saturating. For
/// anyone weighing a course that would change what they hold. REAL (as v1).
pub fn wealth_part(per_adult: f32, cost_of_living: f32) -> f32 {
    let x = per_adult.max(0.0) / (60.0 * cost_of_living.max(0.01));
    1.0 - 2.0 / (1.0 + 3.0 * x)
}

/// Wellbeing from its parts as this person weighs them: for reckoning how a change in some of the parts would
/// leave them. REAL (as v1).
pub fn reweigh(prefs: &Prefs, parts: [f32; N_PARTS]) -> Wellbeing {
    let (mut own, mut own_w, mut total, mut total_w) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for k in 0..N_PARTS {
        let wt = prefs.0[k].max(0.0);
        total += wt * parts[k];
        total_w += wt;
        if k != Pref::Empathy as usize { own += wt * parts[k]; own_w += wt; }
    }
    Wellbeing { parts, own: if own_w > 1e-6 { own / own_w } else { 0.0 }, total: if total_w > 1e-6 { total / total_w } else { 0.0 } }
}

/// What a day's ordinary living costs one adult at present prices: the cheapest known practices that keep each
/// want answered through a day, their goods priced at `stats.price`, plus a day's median rent shared. `stats`
/// calls this once a day and keeps the answer in `Stats::cost_of_living`; `decide::cushion` and the wealth part
/// of wellbeing stand on it. Walks the practices once (bounded by the codex). REAL.
pub fn cost_of_living(w: &World) -> f32 { wellbeing::cost_of_living(w) }

/// Recompute everyone's opinion of one statute or bill now (used when a bill is introduced, and by the API). For a
/// bill, from its forecast as each person reads it (`forecast::stored`, `decide::perceive`); for a statute in
/// force, from what they have lived under it (`law::lived_impact`, `Mind::lived`). Walks all people: not per slot.
/// REAL (as v1).
pub fn form_opinions(w: &mut World, sid: StatuteId) { opinion::form(w, sid); }

// ------------------------------------------------------------ time

/// Morning (last of the morning routines): per-person daily resets, and the day's standing decisions that are
/// cheaper made once than at every waking: the hours each keeps today, who minds the small children, which
/// lasting dispositions apply. A walk over all people is allowed here. REAL.
pub fn start_of_day(w: &mut World) {
    index::refresh(w);
    if w.life.standin { standin::morning(w); }
    plan::morning(w);
}

/// Night: fold the day into each person's wellbeing (`Felt` is read and cleared), trust and opinions; tend
/// friendships weekly; evening diary lines. Reads `Person::income` before `stats` clears it. A walk over all
/// people is allowed here. REAL.
pub fn end_of_day(w: &mut World) {
    if w.life.standin { standin::night(w); }
    // The day's sums run to its end for everyone (read, not caught up: those held are not touched).
    let (slot, fall) = (w.slot, w.codex.want_fall);
    for per in w.persons.iter_mut().filter(|p| p.present) { tally(per, slot, &fall); }
    voice::evening_notes(w);
    crate::engine::probe("life night: tally, notes");
    // What people did toward the statutes struck lately, while their views of them are still held.
    efficacy::settle(w, true);
    crate::engine::probe("life night: efficacy");
    wellbeing::nightly(w);
    crate::engine::probe("life night: wellbeing");
    opinion::nightly(w);
    crate::engine::probe("life night: opinion");
    // ...and toward those enacted, now that everyone has a first view of them.
    efficacy::settle(w, false);
    crate::engine::probe("life night: efficacy");
    sense::nightly(w);
    crate::engine::probe("life night: sense");
    if w.weekday() == wellbeing::friendship_day(w) { wellbeing::tend_friendships(w); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    #[test]
    fn wants_fall_lazily_and_only_when_read() {
        let (mut w, t) = tiny_world();
        let s0 = w.person(t.tenant).wants[Want::Sustenance as usize];
        w.slot += SLOTS_PER_DAY / 2;
        // Nothing has been written; the reading knows how long it has been.
        assert_eq!(w.person(t.tenant).wants[Want::Sustenance as usize], s0);
        let now = want_now(&w, t.tenant, Want::Sustenance);
        assert!((now - (s0 - WANT_FALL[0] / 2.0).max(0.0)).abs() < 1e-3);
        catch_up(&mut w, t.tenant);
        assert_eq!(w.person(t.tenant).wants[Want::Sustenance as usize], now);
        assert_eq!(w.person(t.tenant).wants_at, w.slot);
        catch_up(&mut w, t.tenant); // twice is once
        assert_eq!(w.person(t.tenant).wants[Want::Sustenance as usize], now);
        add_want(&mut w, t.tenant, Want::Sustenance, 500.0);
        assert_eq!(want_now(&w, t.tenant, Want::Sustenance), 100.0);
    }

    #[test]
    fn doses_change_rates_and_wear_off() {
        let (mut w, t) = tiny_world();
        add_want(&mut w, t.tenant, Want::Rest, 100.0);
        dose(&mut w, t.tenant, Effect::WantRate { want: Want::Rest, factor: 0.5, days: 1.0 });
        dose(&mut w, t.tenant, Effect::WantRate { want: Want::Rest, factor: 0.5, days: 1.0 }); // again: no stacking
        dose(&mut w, t.tenant, Effect::Pace { factor: 2.0, days: 0.5 });
        assert_eq!(w.person(t.tenant).doses.len(), 2);
        assert_eq!(w.person(t.tenant).want_rate(Want::Rest, w.slot), 0.5);
        assert_eq!(w.person(t.tenant).pace(w.slot), 2.0);
        w.slot += SLOTS_PER_DAY / 2;
        assert!((want_now(&w, t.tenant, Want::Rest) - (100.0 - WANT_FALL[1] * 0.25)).abs() < 1e-3);
        w.slot += SLOTS_PER_DAY;
        catch_up(&mut w, t.tenant);
        assert!(w.person(t.tenant).doses.is_empty());
        let h = w.person(t.tenant).wants[Want::Health as usize];
        dose(&mut w, t.tenant, Effect::Heal { points: -20.0 });
        assert!((w.person(t.tenant).wants[Want::Health as usize] - (h - 20.0).max(0.0)).abs() < 1e-3);
    }

    #[test]
    fn walking_takes_time_and_keeps_the_place_lists_true() {
        let (mut w, t) = tiny_world();
        let from = w.person(t.idle).loc;
        let to = t.hall_place;
        assert_ne!(from, to);
        let n = w.travel_slots(from, to);
        go(&mut w, t.idle, to, Plan { activity: Activity::Attend, slots: 3, doing: "At the hall".into(), arg: 0 });
        assert_eq!(w.person(t.idle).activity, Activity::Travel);
        assert!(!w.people_at(from).contains(&t.idle) && !w.people_at(to).contains(&t.idle));
        assert!(w.people_at(w.street_of(w.jur_of_place(to))).contains(&t.idle));
        assert_eq!(w.person(t.idle).until, w.slot + n);
        assert!(w.wheel.is_filed(t.idle, w.slot + n));
        w.slot += n;
        next(&mut w, t.idle);
        assert!(w.people_at(to).contains(&t.idle));
        assert_eq!(w.person(t.idle).activity, Activity::Attend);
        assert_eq!(w.person(t.idle).until, w.slot + 3);
        interrupt(&mut w, t.idle);
        assert_eq!(w.person(t.idle).activity, Activity::Idle);
        assert_eq!(w.person(t.idle).until, w.slot + 1);
        let until = w.slot + 1000;
        hold(&mut w, t.idle, Activity::Jailed, until, "Locked up");
        assert!(w.wheel.is_filed(t.idle, w.slot + 1000));
        assert!(check(&w).is_empty(), "{:?}", check(&w));
    }

    #[test]
    fn crafts_are_learned_by_doing() {
        let (mut w, t) = tiny_world();
        let craft = w.codex.skills.iter().find(|s| s.id != w.codex.common).unwrap().id;
        let common = w.codex.common;
        let before = w.skill_of(t.idle, craft);
        learn(&mut w, t.idle, craft, 5.0);
        let after = w.skill_of(t.idle, craft);
        assert!(after > before && after < 1.0);
        learn(&mut w, t.idle, common, 5.0);
        assert_eq!(w.skill_of(t.idle, common), 1.0);
        assert!(w.person(t.idle).skills.iter().all(|(s, _)| *s != common));
    }

    /// The reference town a couple of days in, at mid-morning: someone of the given ages at home, their house
    /// holding a few days of tull and the fuel to boil it, and their belly emptied. What they would do now, and
    /// every option they weighed.
    fn hungry_at_home(young: bool) -> (World, PersonId, plan::Opt, Vec<plan::Cand>) {
        let mut w = crate::health::found(2, 120, true);
        crate::engine::run_days(&mut w, 2);
        while w.hour() < 10.0 { crate::engine::step(&mut w); }
        // The first moment someone of those ages is at home.
        let at_home = |w: &World| {
            let day = w.day();
            w.persons.iter().find(|p| {
                let age = p.age_on(day);
                p.present && (if young { age >= 1.0 && age < SMALL_CHILD_AGE } else { age >= ADULT_AGE }) && Some(p.loc) == w.home_place_of(p.household)
            }).map(|p| p.id)
        };
        for _ in 0..SLOTS_PER_DAY { if at_home(&w).is_some() { break; } crate::engine::step(&mut w); }
        let p = at_home(&w).expect("someone of that age at home");
        let hh = w.persons[p.ix()].household;
        let (tull, wend) = (w.codex.good_named("tull").unwrap(), w.codex.good_named("wend").unwrap());
        w.households[hh.ix()].stock[tull.ix()] += 20.0;
        w.households[hh.ix()].stock[wend.ix()] += 5.0;
        add_want(&mut w, p, Want::Sustenance, -100.0);
        index::ensure(&mut w);
        menu::ensure(&mut w, p);
        let c = plan::context(&w, p);
        let (best, _, _) = plan::best_two(&w, &c);
        let cands = plan::candidates(&w, &c);
        (w, p, best, cands)
    }

    fn feeds(w: &World, o: &plan::Opt) -> bool {
        matches!(o, plan::Opt::Practice { practice, .. } if w.codex.practice(*practice).yields.iter().any(|(k, y)| *k == Want::Sustenance && *y > 0.0))
    }

    /// Someone starving with food at hand eats before they go out to gather more.
    #[test]
    fn a_starving_adult_with_food_at_hand_eats_before_gathering() {
        let (mut w, p, best, _) = hungry_at_home(false);
        let why = explain(&mut w, p);
        println!("{why}");
        assert!(feeds(&w, &best), "chose {best:?}:\n{why}");
    }

    /// A small child's meal is worth something to them: the best way of eating open to a hungry toddler scores
    /// above nothing.
    #[test]
    fn a_toddlers_meal_scores_positive() {
        let (mut w, p, _, cands) = hungry_at_home(true);
        let meal = cands.iter().filter(|x| feeds(&w, &x.opt)).map(|x| x.value).fold(f32::NEG_INFINITY, f32::max);
        let why = explain(&mut w, p);
        println!("{why}");
        assert!(meal > 0.0, "the best meal is worth {meal}:\n{why}");
    }

    #[test]
    fn wellbeing_weighs_parts_by_preference() {
        let mut prefs = Prefs([0.0; N_PREFS]);
        prefs[Pref::Comfort] = 1.0;
        prefs[Pref::Family] = 1.0;
        let mut parts = [0.0; N_PARTS];
        parts[Pref::Comfort as usize] = 0.6;
        parts[Pref::Family as usize] = -0.2;
        let wb = reweigh(&prefs, parts);
        assert!((wb.total - 0.2).abs() < 1e-6 && (wb.own - 0.6).abs() < 1e-6);
        assert!(wealth_part(0.0, 5.0) < 0.0 && wealth_part(1e6, 5.0) > 0.9);
    }
}
