//! Firms, markets, wages, rents and the labour market. Prices and wages are
//! never set by rule: each firm nudges its own price toward what clears its
//! stock and hires while one more pair of hands pays for itself - which they
//! do only if what they would make can be sold (see `firms::market_view`: a
//! manager judges that by what all the makers of the good sell between them,
//! what they can make, and how their sheds stand).
//!
//! OWNER: economy agent. Contract in docs/DESIGN.md §Economy.
//!
//! Layout:
//!  * `market`   - the trader, offers, buying and selling, services, theft;
//!  * `firms`    - the morning plan, the 08:00 round of dealings, production, payroll;
//!  * `enterprise` - who sets up a business, buys a shut one, builds on, or gives up;
//!  * `conduct`  - how a firm stands with the law (lawful, defying, complying);
//!  * `labour`   - effort, reservation wages, vacancies, hiring and leaving;
//!  * `housing`  - rents, evictions, the weekly housing market, building;
//!  * `property` - changes of ownership and the founding of public bodies;
//!  * `money`    - the few doors through which coins pass to and from `law`.
//!
//! Production is `productivity(kind) * yield_of(labour)`: every firm spends
//! `OVERHEAD` of labour on itself before anything is made, with diminishing
//! returns to the rest, so firms have a sensible size (see `OVERHEAD`). What
//! the trader pays for exports (three quarters of the reference price) is the
//! floor under prices and, through what a hand can make for him, under wages:
//! when work is short at home, wage offers fall while anyone is idle until
//! labour is worth employing for the trader.
//!
//! Money. Coins are only ever moved here, never made or unmade, with one
//! exception: the travelling trader, through whom coins leave the town
//! (imports, outside builders) and enter it (exports). Both flows are tallied
//! in [`EconState`]. A firm's `cash` may dip a little below zero (a tab with
//! its suppliers and hands); that debt stays on its books until it is repaid.
//!
//! For callers in other modules:
//!  * `buy_good` runs the buyer's `law::attempt(Buy)` itself. `buy_service`
//!    does not (it is not told what the service is worth to the buyer): run
//!    `law::attempt` for Buy / Consume before calling it, and check
//!    `staff_present` if someone must be there to serve. `steal_goods` only
//!    moves the goods; the thief's `law::attempt(Steal)` is the caller's.
//!  * Payroll here pays every employee of every firm, public bodies
//!    included, `Job::wage` pro rata for `WorkState::slots_today`
//!    (`FULL_PAY_SLOTS` earns the full day). Those in a public body are kept
//!    by the day: they are paid for their day of rest too (`enforce::rest_day`
//!    says which day that is for a member of a unit). A unit's fine shares,
//!    bounties and quota penalties are extra and belong to `enforce`.
//!  * A public body posts a vacancy only while its treasury could keep the
//!    newcomer for a few days, so an empty chest does not hire and lose the
//!    same people week after week.
//!  * `qualifies` asks `enforce::eligible_for` as well as the firm's own rule.
//!  * A public body's head-count is `Firm::capacity` and its wage
//!    `Firm::wage_offer`; change them and the next morning's plan follows.
//!    `FirmEcon::eligibility` (a person-scope expression) limits who may be
//!    taken on. A works crew reads what it is building from the active
//!    `PublicWorks` clause of its jurisdiction; its labour raises
//!    `Jurisdiction::amenity` or goes toward public houses, built weekly.
//!  * `apply_for` emits `EventKind::Hire`; plain `hire` does not.
//!  * `reservation_wage` takes account of a `HoldJob` duty (`law::duty`).
//!
//! Where this departs from the prototype: a producer never prices below what
//! the trader would pay for its good and values extra output at no less than
//! that; a firm with room keeps lowering its wage offer until taking someone
//! on pays (the prototype stopped short, so shed workers were never taken
//! back); prices move a step or two in a hundred a day, never below cost
//! unless the shed is overflowing and never above what the trader asks; a firm left with nobody to run it may hire a manager; wages for
//! the part of a day worked are settled when someone leaves.
//!
//! Time. Plans that touch nobody else (prices, vacancies, the till) are made
//! in `start_of_day`, at midnight. Dealings the law may care about - buying
//! inputs, selling a glut, keeping someone on the payroll, charging above a
//! ceiling - happen in business hours (the 08:00 round, or the moment of the
//! sale or of the work itself), so that a rule about the hour or the place
//! is judged at the hour and the place where the thing is actually done.
use crate::statute::{Priced, Project};
use crate::types::*;
use serde::{Deserialize, Serialize};

mod conduct;
mod enterprise;
mod firms;
mod housing;
mod labour;
mod market;
mod money;
mod property;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod town_test;

pub use conduct::{LawCheck, Standing};
pub use housing::{build_home, move_in};
pub use labour::{apply_for, best_vacancy, effort_of, hire, leave_job, qualifies, reservation_wage, staff_present};
pub use market::{buy_good, buy_service, export_price, import_price, market_price, steal_goods};
pub use property::{found_public_firm, set_owner};

/// Slots in a full working day (07:00-17:00 less the dinner break).
pub const WORK_DAY_SLOTS: f32 = 36.0;
/// Slots of work that earn a full day's wage.
pub const FULL_PAY_SLOTS: f32 = 32.0;
/// The slot of the day at which firms do their dealings with others (08:00).
pub const BUSINESS_SLOT: u32 = 8 * SLOTS_PER_HOUR;

/// Town-level economic state: the travelling trader's terms and tallies.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct EconState {
    /// The trader's terms for each good this week: a multiplier on the base price, drifting within 0.8..=1.25.
    pub trader_mult: [f32; N_GOODS],
    /// Coins that have left the town through the trader since the beginning (imports, outside builders).
    pub trader_sold: f32,
    /// Coins that have entered the town through the trader (exports, including any export duty he paid).
    pub trader_bought: f32,
    /// Units of each good the trader has sold in town so far today, and usually sells in a day
    /// (a slow average). When townspeople are buying from him, the town's own makers are not
    /// meeting the demand: this is what tells a manager that more would sell.
    pub imported_today: [f32; N_GOODS],
    pub import_rate: [f32; N_GOODS],
    /// Businesses set up or bought and reopened by townspeople since the founding (`enterprise`).
    pub founded: u32,
    /// The least that anyone now without work would take for a day (0 when nobody is looking): firms
    /// with room try offering less only while there is someone who might take it. Refreshed each morning.
    pub idle_reserve: f32,
    /// The day someone last wanted to build premises and found no ground free.
    pub no_room_day: i32,
}
impl Default for EconState {
    fn default() -> Self { EconState { trader_mult: [1.0; N_GOODS], trader_sold: 0.0, trader_bought: 0.0, imported_today: [0.0; N_GOODS], import_rate: [0.0; N_GOODS], founded: 0, idle_reserve: 0.0, no_room_day: -10_000 } }
}

/// Per-firm state private to this module.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FirmEcon {
    /// Weeks running in which an owner working alone has cleared less than half a hand's wage.
    pub lean_weeks: u32,
    /// Shut by an owner who found it not worth their while (they will not reopen it; another may buy it).
    pub given_up: bool,
    /// The day a townsperson set it up or bought it shut (None for the founding firms).
    pub founded_day: Option<i32>,
    /// Hands the founder reckoned on taking on to begin with.
    pub crew_plan: u32,
    /// Days running at a loss (falls by one for each day without).
    pub loss_days: u32,
    /// Days the current vacancy has stayed open.
    pub unfilled: u32,
    /// Days on which the last hand has not paid for themselves (or custom has been thin).
    pub low_days: u32,
    /// Whole days shut because the work is forbidden.
    pub idle_days: u32,
    pub closed_day: i32,
    /// What one more worker would add to the day's takings, in coins.
    pub mrp: f32,
    /// How the firm stands with the law on making and on selling, as last judged.
    pub produce: LawCheck,
    pub sell: LawCheck,
    /// The price ceiling (statute, clause) the manager has chosen to sell above.
    pub cap: Option<(StatuteId, u32)>,
    /// The last day on which the manager shut up shop rather than break a rule.
    pub shut_day: Option<i32>,
    /// A customer recently served: whom the manager has in mind when weighing a price rule.
    pub last_buyer: Option<PersonId>,
    /// Works crews: what they are building, and hours of labour put in toward the next house.
    pub project: Project,
    pub progress: f32,
    /// Who may be taken on, as a person-scope expression ("" = anyone who qualifies).
    /// Set by whoever founds a public body with a rule about its staff.
    pub eligibility: String,
    /// What the firm's good has usually fetched of late (a slow average of its selling price):
    /// what the manager reckons on when deciding whether another hand would pay.
    pub usual_price: f32,
    /// Units usually sold, and usually made, in a day (slow averages over all days, rest days included).
    pub sales_rate: f32,
    pub made_rate: f32,
    /// How much has usually stood in the shed of late.
    pub shed: f32,
    /// Mornings on which the manager has taken stock of these (a week passes before they are acted on).
    pub watched: u32,
    /// This week's sales and output so far, and the days counted.
    pub week_sold: f32,
    pub week_made: f32,
    pub week_days: u32,
}

/// Per-household state private to this module.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HouseholdEcon {
    /// Coins spent today on goods, services and rent.
    pub spend_today: f32,
    /// Smoothed daily spending.
    pub spend_avg: f32,
}

/// Per-person working state.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WorkState {
    /// Slots worked today (reset at payroll).
    pub slots_today: u32,
    /// Effective labour this person supplies per slot while working (effort x skill).
    pub effort: f32,
    pub unpaid_days: u32,
}

/// Morning: each firm reviews yesterday, sets prices, decides hiring and
/// lay-offs, pays out profit. Workers review whether their job is still worth
/// it. Refreshes `w.stats.price` and the service prices.
pub fn start_of_day(w: &mut World) {
    firms::plan_firms(w);
    if w.weekday() == 1 { enterprise::weekly(w); }
    labour::review_jobs(w);
    market::refresh_prices(w);
}

/// Every slot: turn `Firm::effort_now` into output, then reset it. At 08:00
/// firms also do the day's dealings: inputs, gluts for the trader, the payroll's lawfulness.
pub fn on_slot(w: &mut World) {
    if w.slot_of_day() == BUSINESS_SLOT {
        firms::business_round(w);
        market::refresh_prices(w);
    }
    firms::produce(w);
}

/// Night: payroll, rents, household upkeep; weekly housing market and construction.
pub fn end_of_day(w: &mut World) {
    firms::payroll(w);
    housing::collect_rents(w);
    housing::upkeep(w);
    if w.weekday() == REST_DAY { housing::weekly(w); }
}

/// Labour every producing firm spends on itself before anything is made:
/// fetching and carrying, minding the stall, keeping tools and books. It is
/// most of one person's day, however many work there.
///
/// This is what gives a firm a sensible size. Output is `A * yield_of(labour)`
/// with diminishing returns to the labour that is left, so the first hands
/// add a great deal and later ones less: a business worked alone is a thin
/// living, three to six people share the overhead well, and a crowded one is
/// worth splitting. (Without it one person alone was the most productive firm
/// of all, and nobody could have paid a hand what the hand could make alone.)
pub const OVERHEAD: f32 = 0.8;

/// What `labour` units of effective labour yield, before the firm's productivity is applied.
pub fn yield_of(labour: f32) -> f32 { (labour - OVERHEAD).max(0.0).powf(0.7) }

/// Not a positive amount (zero, negative or not a number): nothing to move.
pub(crate) fn nothing(x: f32) -> bool { x.is_nan() || x <= 0.0 }

// ------------------------------------------------------------ firm kinds

/// Units of output per hour from one unit of effective labour (before diminishing returns and `Tech`).
pub(crate) fn productivity(kind: FirmKind) -> f32 {
    // Calibrates output per unit of labour: founding crews (four to a farm, a yard and a workshop, three
    // to the brewery) make about what the town uses, after the labour every firm spends on itself.
    match kind { FirmKind::Farm => 1.45, FirmKind::Lumberyard => 1.69, FirmKind::Workshop => 0.724, FirmKind::Brewery => 1.82, _ => 0.0 }
}
/// Units of input used per unit made (per cup, for a tavern).
pub(crate) fn input_per_unit(kind: FirmKind) -> f32 {
    // Calibrates food that goes into a unit of ale.
    match kind { FirmKind::Workshop => 1.0, FirmKind::Brewery => 0.6, FirmKind::Tavern => 0.5, _ => 0.0 }
}
pub(crate) fn is_service(kind: FirmKind) -> bool { matches!(kind, FirmKind::Tavern | FirmKind::Clinic | FirmKind::School) }
/// What research has done for this kind of firm's output.
pub(crate) fn tech_factor(w: &World, kind: FirmKind) -> f32 {
    match kind {
        FirmKind::Farm => w.tech[Field::Agronomy],
        FirmKind::Lumberyard => w.tech[Field::Forestry],
        FirmKind::Workshop | FirmKind::Brewery => w.tech[Field::Craft],
        _ => 1.0,
    }
}
/// The good a firm deals in as the law sees it: its output, or ale for a tavern.
pub(crate) fn law_good(kind: FirmKind) -> Option<Good> {
    if kind == FirmKind::Tavern { Some(Good::Ale) } else { kind.output() }
}
/// What a price rule calls the thing this firm sells.
pub(crate) fn priced_of(kind: FirmKind) -> Option<Priced> {
    match kind {
        FirmKind::Tavern => Some(Priced::Ale),
        FirmKind::Clinic => Some(Priced::Healthcare),
        FirmKind::School => Some(Priced::Education),
        _ => kind.output().map(Priced::of_good),
    }
}
/// Reference price of what a firm sells: a unit of its good, a cup, a treatment, a day of school.
pub(crate) fn base_price(kind: FirmKind) -> f32 {
    match kind { FirmKind::Tavern => 2.2, FirmKind::Clinic => 7.0, FirmKind::School => 0.8, _ => kind.output().map(|g| g.base_price()).unwrap_or(0.0) }
}
/// A tavern measure is about half a unit of ale, so a legal price for ale binds a cup at this fraction.
pub(crate) fn measure(kind: FirmKind) -> f32 { if kind == FirmKind::Tavern { 0.6 } else { 1.0 } }
