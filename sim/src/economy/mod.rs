//! Production, stocks, selling and buying, prices and wages, hiring and gigs,
//! the outside traders, lending.
//!
//! STATUS: written. The doc comment on each function is its contract; every body does what it says. The
//! pieces are in files of their own: `book` (what a manager keeps in mind, shared reckonings), `produce`
//! (hours into batches; perishing, wear, the land renewing), `market` (offers, the counter, services,
//! procurement), `trade` (the outside traders), `labour` (reservation wages, openings, hiring, payroll, gigs),
//! `manage` (each firm's morning: law, prices, hands, inputs, the till), `enterprise` (entry), `bank` (lending,
//! deposits, runs); the stand-in town that tests it is `sim/tests/common/synth.rs`. v1's economy is in `sim/legacy/economy/`. Nothing here may name a good, a recipe or a craft: ask the
//! codex.
//!
//! How prices and wages are found
//! ------------------------------
//! Each firm sets its own. Every day it asks a step above or below a base price (alternately, so that each
//! weekday is tried both ways in a fortnight) and counts what buyers asked for at each; from that it learns how
//! sharply its own custom answers its price. The base moves with stock against custom (and with custom turned
//! away), and is kept above what a unit costs it and what the traders bid. Hands are taken on while what one
//! more would add - output valued at the margin, i.e. the price less what selling more would lose on the rest,
//! by the firm's own learned answer - beats their cost; the wage offered rises while places stand empty. So a sole seller whose
//! custom has nowhere else to go learns that custom hardly falls when it asks more, values extra output at
//! little, makes less and charges more; among many sellers custom flees the dearer, and price sits near cost.
//! Nothing reads `stats.concentration` or the number of sellers to decide anything.
//!
//! What this module owns
//! ---------------------
//!  * `Firm` - everything on it (prices, wages, lines, stock, ledgers, `ext`); firms are made by `found_firm`
//!    (agencies by `public::found_agency`, which calls it) and ended by `close_firm`;
//!  * engagements: `Person::jobs` and `Firm::staff`, always through `engage` / `leave_engagement`; `Person::work`;
//!  * `World::gigs` and `World::loans`; `Household::deposits`, `Household::loans`, `Bank::deposits`;
//!  * `Household::stock` (through `give_stock` / `take_stock` and its own buying, perishing and wear) and `Household::econ`;
//!  * `Parcel::resources` once the world is founded (drawn down by land-work, renewed daily);
//!  * `Building::firms` / `Firm::sites` (`take_site` / `leave_site`; the lease itself is `housing`'s);
//!  * the outside traders and `Flows::trade_*`.
//!
//! How the pieces meet
//! -------------------
//!  * **Work.** `life` sends people to work: `World::shift_at` says which engagement has them now; they walk to
//!    the line's site and stand there with `Activity::Work(i)`. When the stint ends (or is cut short) `life` calls
//!    `work_done(p, i, slots)`. That one call is how labour reaches a firm: there is no per-slot tally. This
//!    module turns the hours into output (by the recipe, the worker's mastery and `Person::vigour`, tools on hand,
//!    the season, `public::effect_at(.., Bounty)` for land-work, `Codex::yield_now`), draws inputs and deposits,
//!    and at the day's close pays wages for the slots worked through `law::pay_income`. A stint is lawful work
//!    only if `law::attempt(Work)` (asked by `life` as the stint begins) allowed it.
//!  * **Selling.** A person buys at a firm's premises: `life` picks a seller with `offer` (the household's short
//!    remembered list, never a search of all firms), walks there, and calls `buy`. `buy` runs
//!    `law::attempt(Buy)` for the buyer and the seller's side (`Sell`, price rules, `law::sale_tax`,
//!    `law::subsidy`) itself. Services are bought with `buy_service` at the venue and are gone when done.
//!  * **Prices and wages** are each firm's own (`Firm::price`, `Firm::wage`), nudged at the day's close by what
//!    profit did after the last nudge. No rule here may look at how many sellers there are or what "the market
//!    price" is in order to set anything: `stats.price` and `stats.concentration` are measurements.
//!  * **Coin.** Every payment is a `World::transfer`; wages, dividends and gig pay go through `law::pay_income`.
//!    Coin enters and leaves only through the traders (`World::mint` / `sink` with `Door::Trade`). A till never
//!    goes below zero: what a firm cannot pay it owes (`FirmExt::wages_owed`), and staff unpaid for long leave.
//!  * **Premises.** A firm works where it has a site: a building its owner holds, units leased in someone
//!    else's (`housing::lease`, at the owner's asking rent), land bought (`housing::convey`) or built on
//!    (`housing::build`). `take_site` / `add_line` then record it here. Entry and exit (v1's `enterprise`) go
//!    through those doors, and through `law::attempt` for what the firm will do.
//!  * **Agencies** are firms like any other here: hired for, paid from their till, their lines run. What differs
//!    is who fills the till (`public` grants the budget each morning) and what they are for (their manager follows
//!    the mandate rather than profit: ask `public::pricing_of` before pricing an agency's goods, and never shut
//!    an agency for making a loss).
//!
//! Cost: `on_slot` must be bounded by what happens in the slot (sales, stints ending), never by the number of
//! firms or people. The morning and the close may walk all firms once.
use crate::statute::Action;
use crate::types::*;
use serde::{Deserialize, Serialize};

pub mod bank;
pub mod book;
pub mod enterprise;
pub mod labour;
pub mod manage;
pub mod market;
pub mod produce;
pub mod trade;

/// Town-level economic state.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EconState {
    /// The outside traders: the day they next call, the day they leave if they are in (None if away), and the
    /// bulk they can still bring in (beyond what they loaded for particular goods) and take out this call.
    pub traders_due: i32,
    pub traders_until: Option<i32>,
    pub hold_in: f32,
    pub hold_out: f32,
    /// What the traders brought for each good this call, beside the room left for odd lots (`hold_in`), and how
    /// it went: what loads them for the next call (`trade::morning`).
    #[serde(default)]
    pub cargo: Vec<trade::Cargo>,
    /// The id the next gig will be given.
    pub next_gig: u32,
    /// Gigs worked today (and yesterday's, until tonight): (gig, the day, slots of it worked). See `gig_worked`.
    pub gigs_done: Vec<(GigId, i32, u32)>,
    /// Firms founded by townspeople since the founding.
    pub founded: u32,
    /// Who sells each good (indexed by `GoodId`), rebuilt each morning: where a shopper trying somewhere new
    /// draws a stranger from. Never searched whole.
    /// (These three are rebuilt each morning but saved all the same: draws are made from them by position, and a
    /// town reloaded in the middle of a day must draw from the lists as they stood that morning, not as they
    /// would be rebuilt now, or it would not carry on as the town it was saved from.)
    pub sellers: Vec<Vec<FirmId>>,
    /// Places open this morning, (firm, craft): what a seeker hears of by word of mouth (a few drawn at random).
    pub hiring: Vec<(FirmId, SkillId)>,
    /// Banks in town (rebuilt each morning).
    pub banks: Vec<FirmId>,
    /// Households with coin to spare that they would lend, and how much (rebuilt each morning; less what they lend).
    pub lenders: Vec<(HouseholdId, f32)>,
    /// Parcels whose deposits have been drawn on and are coming back.
    pub drawn: Vec<ParcelId>,
    /// Loans not yet closed.
    pub open_loans: Vec<LoanId>,
    /// Coin paid to the traders and received from them today (for the books and tests).
    pub imported_today: f32,
    pub exported_today: f32,
    /// Firms shut since the founding.
    pub closed: u32,
    /// Stations firms have added to their own lines since the founding (`enterprise::expand`).
    pub expanded: u32,
    /// Which goods households buy to use up at home (some known practice takes them), rebuilt each morning: the
    /// goods whose sellers keep a counter for people coming in off the street.
    #[serde(skip)]
    pub home_goods: Vec<bool>,
    /// Premises going up for firms: (firm, the recipe it means to work there, the parcel, the founder who will
    /// work it). When the building stands the firm takes it and opens the line (`enterprise::expand`).
    pub raising: Vec<(FirmId, RecipeId, ParcelId, Option<PersonId>)>,
    /// Premises firms have put up for themselves since the founding.
    pub raised: u32,
    /// Who has been turned away short of a good today (a household for a good, a person, with the top bit set, for
    /// a service), so that a shopper who tries one seller after another is counted as custom lost at the first
    /// only, not once a seller (`market::turned_away`). Cleared each morning.
    pub turned: std::collections::BTreeSet<(u32, u16)>,
    /// What buyers in town wanted of each good and could not have here, and what the traders brought in of it
    /// (indexed by `GoodId`): what anyone weighing taking up a trade hears of besides what sold (`enterprise`).
    pub wants: Vec<Wanted>,
    /// Goods held beyond their holders' own use, (holder, good, units) by good, rebuilt each morning: offered to
    /// whoever bids for them (`market::procure`).
    pub spare: Vec<(Owner, GoodId, f32)>,
}

/// What a good's buyers went without, and what came in from outside, as the town hears of it: a day's use of it
/// that went unmet (units a day), the units buyers stood short of (a stock), the most they would pay a unit;
/// units the traders sold a day and what a unit cost with the duty. Slow averages of the day's tallies (`t_*`).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Wanted {
    pub flow: f32,
    pub short: f32,
    pub bid: f32,
    pub imported: f32,
    pub import_price: f32,
    pub t_flow: f32,
    pub t_short: f32,
    pub t_bid: f32,
    pub t_imp: f32,
    pub t_paid: f32,
}

/// Note what a buyer went without today: units a day of its use unmet, units short, at most `bid` a unit.
pub fn note_unmet(w: &mut World, good: GoodId, flow: f32, short: f32, bid: f32) {
    let n = w.codex.goods.len();
    if w.econ.wants.len() < n { w.econ.wants.resize(n, Wanted::default()); }
    let Some(x) = w.econ.wants.get_mut(good.ix()) else { return };
    x.t_flow += flow.max(0.0);
    x.t_short += short.max(0.0);
    x.t_bid += short.max(0.0) * bid.max(0.0);
}

/// The day's tallies of `Wanted` folded into their slow averages (about a fortnight).
fn fold_wants(w: &mut World) {
    const K: f32 = 1.0 / 14.0;
    for x in w.econ.wants.iter_mut() {
        if x.t_short > 1e-6 { let b = x.t_bid / x.t_short; x.bid = if x.bid <= 0.0 { b } else { x.bid + K * (b - x.bid) }; }
        if x.t_imp > 1e-6 { let p = x.t_paid / x.t_imp; x.import_price = if x.import_price <= 0.0 { p } else { x.import_price + K * (p - x.import_price) }; }
        x.flow += K * (x.t_flow - x.flow);
        x.short += K * (x.t_short - x.short);
        x.imported += K * (x.t_imp - x.imported);
        (x.t_flow, x.t_short, x.t_bid, x.t_imp, x.t_paid) = (0.0, 0.0, 0.0, 0.0, 0.0);
    }
}

/// Per-firm state private to this module. Extend freely.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FirmExt {
    /// Not operating because operating would be unlawful and the manager complies.
    pub suspended: bool,
    /// Operating in defiance of a statute.
    pub illicit: Option<StatuteId>,
    /// Hours of each craft put in today and not yet turned into output or read by `research` (see `labour_today`).
    pub labour: Vec<(SkillId, f32)>,
    /// The same, for the day before (kept through the day for `labour_yesterday`).
    pub labour_yesterday: Vec<(SkillId, f32)>,
    /// Wages earned by staff and not paid for want of coin.
    pub wages_owed: f32,
    /// Days running at a loss (falls by one for each day without).
    pub loss_days: u32,
    /// The day it shut, if it has, and why.
    pub closed_day: Option<i32>,
    pub closed_why: String,
    /// What it knows of each good it sells, each craft it engages, each line's day.
    pub goods: Vec<book::GoodBook>,
    pub skills: Vec<book::SkillBook>,
    pub lines: Vec<book::LineBook>,
    /// The hours on which it engages in each craft (and whether for the season), as this morning's plan has it.
    pub terms: Vec<(SkillId, Terms)>,
    /// Lines the manager will not work today (the law forbids them and the manager complies).
    pub stopped: Vec<RecipeId>,
    /// Servings of each service it can give today, and has given.
    pub capacity: Vec<(GoodId, f32)>,
    pub served: Vec<(GoodId, f32)>,
    /// Who it buys each input from (a few per good), and what it last paid a unit.
    pub suppliers: Vec<(GoodId, FirmId)>,
    pub paid: Vec<(GoodId, f32)>,
    /// Its usual costs a day (slow), the hands its founder reckoned on, units sent out with the traders today.
    pub costs: f32,
    pub plan_hands: u16,
    pub exported_today: f32,
    /// The day it last settled whether selling is lawful, and the answer.
    pub sell_checked: i32,
    pub sell_ok: bool,
    /// Production orders binding it this week and how it stands with each.
    pub orders: Vec<OrderBook>,
    /// A bank's own reckoning.
    pub bank: book::BankBook,
    /// The day it last borrowed.
    pub borrowed_day: i32,
    /// Coin it is keeping back from its owners toward premises of its own that its books say would pay
    /// (`enterprise::expand`): the land and the raising, as last reckoned. Nought when it means to build nothing.
    pub saving_for: f32,
}

/// A production order (`law::orders_for`) as a firm carries it through a week.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OrderBook {
    pub statute: StatuteId,
    pub clause: u32,
    pub good: GoodId,
    pub quota: f32,
    pub price: Option<f32>,
    /// Whether its manager means to keep to it, and what has been delivered (sold) so far this week.
    pub comply: bool,
    pub delivered: f32,
}

/// Per-household state private to this module. Extend freely.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HouseholdExt {
    /// The few sellers of each thing it uses that it knows of (short: a handful per good). Buying is local and remembered.
    pub known_sellers: Vec<(GoodId, FirmId)>,
    /// Coins spent today on goods, services and rent; and a slow average of that.
    pub spend_today: f32,
    pub spend_avg: f32,
}

/// Per-person working state.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkState {
    /// Slots worked today at each engagement, by index into `Person::jobs` (paid for at the day's close, read by
    /// `life` that night, cleared the next morning).
    pub slots_today: Vec<(u8, u16)>,
    /// Days running on which they were owed wages and not paid in full.
    pub unpaid_days: u32,
}

/// A seller's terms for one good, as a buyer finds them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Offer {
    pub firm: FirmId,
    /// Where to go to buy.
    pub place: PlaceId,
    /// Coins per unit, as posted (before any subsidy to this buyer).
    pub price: f32,
}

/// Work on offer, as a seeker finds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Opening {
    pub firm: FirmId,
    pub skill: SkillId,
    pub terms: Terms,
    /// Coins per hour offered.
    pub wage: f32,
}

// ------------------------------------------------------------ time

/// Morning (after `law`, `public` and `research`): each firm's manager looks at yesterday and plans today - what
/// to make on which line, what inputs to buy, how many hands are wanted in which craft (`Firm::wanted`), whether a
/// rule now makes the business unlawful (comply, defy or shut: v1's `conduct`);
/// seasonal engagements lapse; the traders arrive or leave; deposits in land renew; weekly, townspeople weigh
/// founding a firm or giving one up (v1's `enterprise`), and loans fall due. Walks firms once (and, weekly,
/// households once).
pub fn start_of_day(w: &mut World) {
    let day = w.day();
    // Yesterday's hours were paid for at its close and read by `life` that night: today's tally begins.
    for p in w.persons.iter_mut() { p.work.slots_today.clear(); }
    w.econ.turned.clear();
    let n = w.codex.goods.len();
    if w.econ.wants.len() != n { w.econ.wants.resize(n, Wanted::default()); }
    trade::morning(w);
    market::rebuild_sellers(w);
    market::rebuild_spare(w);
    bank::rebuild_banks(w);
    let mut home = vec![false; w.codex.goods.len()];
    for p in w.codex.practices.iter().filter(|p| w.codex.practice_known(p.id)) { for (g, _) in &p.inputs { if let Some(x) = home.get_mut(g.ix()) { *x = w.codex.good(*g).class != crate::codex::GoodClass::Service; } } }
    w.econ.home_goods = home;
    lapse_seasons(w);
    let weekly = day.rem_euclid(DAYS_PER_WEEK as i32) == 0;
    if weekly { plan_orders(w); }
    for fi in 0..w.firms.len() {
        if !w.firms[fi].open { continue; }
        manage::plan(w, FirmId(fi as u32));
    }
    // Inputs once every firm has planned: a seller lets go its day's store only once it has opened for the day.
    for fi in 0..w.firms.len() { if w.firms[fi].open { manage::buy_inputs(w, FirmId(fi as u32)); } }
    if traders_in(w) {
        // The traders deal with the firms in turn, starting somewhere different each call, while their holds have room.
        let n = w.firms.len();
        let start = if n > 0 { (day as usize * 7919) % n } else { 0 };
        for k in 0..n {
            let fi = (start + k) % n;
            if w.firms[fi].open { manage::exports(w, FirmId(fi as u32)); }
            if w.econ.hold_out <= 0.0 { break; }
        }
    }
    w.econ.hiring = w.firms.iter().filter(|f| f.open).flat_map(|f| f.wanted.iter().filter(|(_, n)| *n > 0).map(move |(s, _)| (f.id, *s))).collect();
    if weekly {
        bank::service(w);
        bank::week(w);
        enterprise::week(w);
    }
}

/// Seasonal engagements that have run their course end. Walks firms' staff.
fn lapse_seasons(w: &mut World) {
    let day = w.day();
    for fi in 0..w.firms.len() {
        let firm = FirmId(fi as u32);
        let lapsed: Vec<PersonId> = w.firms[fi].staff.iter().copied().filter(|p| w.persons[p.ix()].jobs.iter().any(|e| e.firm == firm && e.terms.lapsed(day))).collect();
        for p in lapsed { leave_engagement(w, p, firm, "the season's work is done"); }
    }
}

/// The week's production orders: last week's outcome reported, this week's read and each manager's decision
/// whether to keep to them (`decide::would_break` against the plan's sanction, as with any rule).
fn plan_orders(w: &mut World) {
    for fi in 0..w.firms.len() {
        let firm = FirmId(fi as u32);
        if !w.firms[fi].open { continue; }
        for o in std::mem::take(&mut w.firms[fi].ext.orders) {
            let order = crate::law::Order { statute: o.statute, clause: o.clause as usize, good: o.good, quota: o.quota, price: o.price };
            crate::law::plan_outcome(w, firm, &order, o.delivered);
        }
        let orders = crate::law::orders_for(w, firm);
        if orders.is_empty() { continue; }
        let manager = w.firms[fi].manager;
        let mut books = Vec::new();
        for o in orders {
            let comply = match manager {
                None => true,
                Some(m) => {
                    // What defying is worth: selling at its own price rather than the plan's, and not straining to the quota.
                    let own = w.firms[fi].ext.good_ref(o.good).map(|b| (b.base, b.sales)).unwrap_or((market_price(w, o.good), 0.0));
                    let gain = (own.0 - o.price.unwrap_or(own.0)).max(0.0) * own.1 * 7.0 + (o.quota - own.1 * 7.0).max(0.0) * own.0 * 0.2;
                    let fine = match w.statute(o.statute).and_then(|s| s.clauses.get(o.clause)) {
                        Some(crate::statute::Clause::Plan(p)) => { let s = p.sanction.clone(); let f = crate::scope::firm_num(w, &s.fine, firm, 0.0); crate::decide::sanction_cost(w, m, &s, f) }
                        _ => 0.0,
                    };
                    gain <= 0.0 || !crate::decide::would_break(w, m, o.statute, gain, 0.6, fine)
                }
            };
            books.push(OrderBook { statute: o.statute, clause: o.clause as u32, good: o.good, quota: o.quota, price: o.price, comply, delivered: 0.0 });
        }
        w.firms[fi].ext.orders = books;
    }
}

/// Every slot: selling, buying and work are reckoned when they happen (`buy`, `work_done`). Halfway through the
/// work day each firm goes to market again for whatever inputs the morning's buying left it short of.
pub fn on_slot(w: &mut World) {
    let (from, slots) = book::work_slots(w);
    if w.slot % SLOTS_PER_DAY != from as u32 + slots as u32 / 2 { return; }
    for fi in 0..w.firms.len() { if w.firms[fi].open { manage::buy_inputs(w, FirmId(fi as u32)); } }
}

/// The day's close: pay wages for the slots worked (`law::pay_income`, `law::payroll_tax`), profit to owners;
/// close each firm's ledger (`today` -> `yesterday`, `sold_today` -> `sold_yesterday`, `avg_profit`); each firm
/// learns (nudges a price or a wage, keeps what worked); stocks perish (`GoodDef::perish`, eased by
/// `Capability::Storage` and `public::effect_at(.., Keeping)`), durables and tools wear; unfilled gigs lapse;
/// firms that cannot pay their way shut. Walks firms (and their staff) and households once.
pub fn end_of_day(w: &mut World) {
    let day = w.day();
    labour::payroll(w);
    // integration: the day's profit is booked, and the law takes its levies on it (the state does not tax its own
    // agencies).
    for fi in 0..w.firms.len() {
        let f = &w.firms[fi];
        if !f.open || f.is_agency() { continue; }
        let profit = f.today.profit();
        if profit > 0.0 { crate::law::profit_tax(w, FirmId(fi as u32), profit); }
    }
    for fi in 0..w.firms.len() { if w.firms[fi].open { manage::till(w, FirmId(fi as u32)); } }
    // What each firm delivered against its orders.
    for f in w.firms.iter_mut() {
        let sold = f.sold_today.clone();
        for o in f.ext.orders.iter_mut() { o.delivered += sold.iter().find(|(g, _)| *g == o.good).map(|(_, q)| *q).unwrap_or(0.0); }
    }
    measure(w);
    for h in w.households.iter_mut() { h.econ.spend_avg += (h.econ.spend_today - h.econ.spend_avg) / DAYS_PER_WEEK as f32; h.econ.spend_today = 0.0; }
    fold_wants(w);
    produce::perish(w);
    produce::renew(w);
    bank::accrue(w);
    w.econ.imported_today = 0.0;
    w.econ.exported_today = 0.0;
    for f in w.firms.iter_mut() {
        f.yesterday = std::mem::take(&mut f.today);
        f.sold_yesterday = std::mem::take(&mut f.sold_today);
        f.avg_profit += (f.yesterday.profit() - f.avg_profit) / DAYS_PER_WEEK as f32;
        f.ext.labour_yesterday = std::mem::take(&mut f.ext.labour);
    }
    // (`WorkState::slots_today` is not cleared here but in the morning: `life`'s night, after this, reads the
    // hours each person put in today.)
    w.gigs.retain(|g| g.day > day);
    w.econ.gigs_done.retain(|(_, d, _)| *d >= day);
}

/// Measurements for `stats`, never inputs: each good's sellers, the mark-up of price over what it costs those
/// who make it (weighted by their sales), and each craft's employers. Walks firms once.
fn measure(w: &mut World) {
    let (n, k) = (w.codex.goods.len(), w.codex.skills.len());
    let mut sellers = vec![0u32; n];
    let (mut val, mut cost) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut employers = vec![0u32; k];
    for f in w.firms.iter().filter(|f| f.open) {
        for (g, q) in &f.sold_today {
            if g.ix() >= n || *q <= 0.0 { continue; }
            sellers[g.ix()] += 1;
            // The mark-up is over what the seller reckons a unit costs it to make (or to buy, selling again). A
            // by-product has no cost of its own (its batch is costed to the chief output), so it is not counted;
            // and a cost reckoned at next to nothing (a firm whose by-products pay for its batches) is read as
            // no less than a fifth of the good's reference cost, so that one such seller does not swamp the rest.
            let by_product = f.lines.iter().any(|l| { let r = w.codex.recipe(l.recipe); r.outputs.iter().skip(1).any(|o| o.0 == *g) }) && !f.lines.iter().any(|l| w.codex.recipe(l.recipe).outputs.first().is_some_and(|o| o.0 == *g));
            if by_product { continue; }
            if let Some(b) = f.ext.good_ref(*g) {
                let c = b.cost.max(0.2 * w.codex.goods[g.ix()].base_price);
                if c > 0.0 && c.is_finite() { val[g.ix()] += q * f.price_of(*g).unwrap_or(0.0); cost[g.ix()] += q * c; }
            }
        }
        for (s, _) in &f.wage { if s.ix() < k && f.staff.iter().any(|p| w.persons[p.ix()].jobs.iter().any(|e| e.firm == f.id && e.skill == *s && !e.owner)) { employers[s.ix()] += 1; } }
    }
    let s = &mut w.stats;
    s.sellers = sellers;
    s.markup = val.iter().zip(&cost).map(|(v, c)| if *c > 0.0 { v / c - 1.0 } else { 0.0 }).collect();
    s.employers = employers;
}

// ------------------------------------------------------------ firms

/// Bring a firm into being: named, owned in these shares, managed by this person, with nothing else - no site,
/// line, stock, staff or coin (the founder then takes a site, adds lines, puts in coin with `World::transfer`
/// and engages themselves with `engage(.., owner = true)`). Does not ask the law: whoever decides to found one
/// runs `law::attempt` for what the firm will do. REAL.
pub fn found_firm(w: &mut World, name: &str, kind: FirmKind, shares: Vec<(Owner, f32)>, manager: Option<PersonId>) -> FirmId {
    let id = w.add_firm(name, kind);
    w.firms[id.ix()].manager = manager;
    set_owners(w, id, kind, shares);
    id
}

/// Shut a firm for good: its staff are let go (`leave_engagement`), its lines stop, it leaves its sites (owned
/// premises come on the market through `housing`; leases end), its debts and deposits are settled as far as its
/// till and stock go (a bank's depositors lose what it cannot pay), what is left goes to its owners, and
/// `law::emit(Closure)`. What it owns of land and buildings goes to its owners (to its jurisdiction for an
/// agency), to sell or let as they please; leased units are given up (vacant, at their asking rent); its stock
/// goes to its principal owner.
pub fn close_firm(w: &mut World, firm: FirmId, why: &str) {
    let Some(f) = w.get_firm(firm) else { return };
    if !f.open { return; }
    let (staff, sites) = (f.staff.clone(), f.sites.clone());
    let manager = f.manager;
    let principal = f.principal();
    let shares = f.shares.clone();
    let kind = f.kind;
    for p in staff { leave_engagement(w, p, firm, why); }
    for b in sites {
        let units = w.buildings[b.ix()].units.clone();
        for u in units { if matches!(w.units[u.ix()].tenure, Tenure::Lease { tenant: Owner::Firm(t), .. } if t == firm) { w.units[u.ix()].tenure = Tenure::Vacant; } }
        leave_site(w, firm, b);
    }
    // A bank's depositors are paid what its till holds, in proportion; then what it owes on loans, as far as it goes.
    if w.firms[firm.ix()].bank.is_some() { bank::wind_up(w, firm); }
    for l in w.firms[firm.ix()].loans.clone() {
        let ln = w.loans[l.ix()].clone();
        if ln.closed || ln.borrower != Owner::Firm(firm) { continue; }
        repay(w, l, ln.principal + ln.accrued);
        // What the till could not cover the lender loses (taking what was pledged, if anything was).
        if !w.loans[l.ix()].closed { bank::default(w, l); }
    }
    if let Owner::Household(h) = principal {
        let stock: Vec<(usize, f32)> = w.firms[firm.ix()].stock.iter().enumerate().filter(|(_, q)| **q > 0.0).map(|(g, q)| (g, *q)).collect();
        for (g, q) in stock { take_firm_stock(w, firm, GoodId(g as u16), q); give_stock(w, h, GoodId(g as u16), q); }
    }
    let to: Vec<(Owner, f32)> = match kind { FirmKind::Agency(j) => vec![(Owner::State(j), 1.0)], _ => if shares.is_empty() { vec![(principal, 1.0)] } else { shares } };
    let cash = w.firms[firm.ix()].cash;
    for (o, s) in &to { if *o != Owner::None { w.transfer(Owner::Firm(firm), *o, cash * s); } }
    let land = w.firms[firm.ix()].holdings.parcels.clone();
    if let Some((heir, _)) = to.iter().find(|(o, _)| *o != Owner::None).copied() {
        // integration: the premises pass to the owners to be sold (at what the market reckons them worth), not
        // kept: unless the owner lives there, or it is the state's (which offers its idle land itself).
        let home = match heir { Owner::Household(h) => w.home_unit_of(h).map(|u| w.units[u.ix()].building), _ => None };
        for p in land {
            crate::housing::convey(w, p, heir, 0.0);
            let lives_there = home.is_some() && w.parcels[p.ix()].building == home;
            if !lives_there && !matches!(heir, Owner::State(_)) { crate::housing::offer_for_sale(w, p, 0.0); }
        }
    }
    let day = w.day();
    set_owners(w, firm, kind, Vec::new());
    let f = &mut w.firms[firm.ix()];
    f.open = false;
    f.lines.clear();
    f.wanted.clear();
    f.price.clear();
    f.ext.closed_day = Some(day);
    f.ext.closed_why = why.to_string();
    w.econ.closed += 1;
    if !w.is_fork() { let n = w.firms[firm.ix()].name.clone(); w.chronicle("economy", format!("{} has shut: {}.", n, why)); }
    if let Some(m) = manager { crate::law::emit(w, crate::statute::EventKind::Closure, m); }
}

/// Change who owns a firm (a sale, an inheritance, a seizure, workers taking it over). Shares are made to sum to 1.
/// Taken by the state it becomes an agency of that jurisdiction; handed to its occupants, a co-op. No coin moves. REAL.
pub fn set_owners(w: &mut World, firm: FirmId, kind: FirmKind, mut shares: Vec<(Owner, f32)>) {
    if firm.ix() >= w.firms.len() { return; }
    let total: f32 = shares.iter().map(|(_, s)| s.max(0.0)).sum();
    if total > 0.0 { for (_, s) in shares.iter_mut() { *s = s.max(0.0) / total; } }
    shares.retain(|(_, s)| *s > 0.0);
    if !matches!(kind, FirmKind::Private) { shares.clear(); }
    let old = std::mem::take(&mut w.firms[firm.ix()].shares);
    for (o, _) in old { if let Owner::Household(h) = o { if let Some(hh) = w.households.get_mut(h.ix()) { hh.firms.retain(|f| *f != firm); } } }
    for (o, _) in &shares { if let Owner::Household(h) = *o { if let Some(hh) = w.households.get_mut(h.ix()) { if !hh.firms.contains(&firm) { hh.firms.push(firm); } } } }
    let f = &mut w.firms[firm.ix()];
    f.kind = kind;
    f.shares = shares;
}

/// A firm takes premises in a building (it owns it, or `housing::lease` has let it units there). Keeps
/// `Firm::sites` and `Building::firms` in step. REAL.
pub fn take_site(w: &mut World, firm: FirmId, building: BuildingId) -> bool {
    if firm.ix() >= w.firms.len() || building.ix() >= w.buildings.len() { return false; }
    if !w.firms[firm.ix()].sites.contains(&building) { w.firms[firm.ix()].sites.push(building); }
    if !w.buildings[building.ix()].firms.contains(&firm) { w.buildings[building.ix()].firms.push(firm); }
    true
}
/// A firm gives up its premises in a building: its lines there stop. REAL.
pub fn leave_site(w: &mut World, firm: FirmId, building: BuildingId) {
    if let Some(f) = w.firms.get_mut(firm.ix()) { f.sites.retain(|b| *b != building); f.lines.retain(|l| l.site != building); }
    if let Some(b) = w.buildings.get_mut(building.ix()) { b.firms.retain(|f| *f != firm); }
}

/// A firm takes up a recipe at one of its sites, on so many stations. Refused (with the reason) if the recipe is
/// not yet known to the town (or held privately by another: `research::may_use`), the building is not of the
/// type the recipe is done in, the parcel lacks the resource it draws on, or zoning forbids the use
/// (`law::may_use`). The manager's `law::attempt(Produce)` is the caller's to run. REAL.
pub fn add_line(w: &mut World, firm: FirmId, recipe: RecipeId, site: BuildingId, stations: u16) -> Result<(), String> {
    let Some(r) = w.codex.recipes.get(recipe.ix()) else { return Err("there is no such recipe".into()) };
    let Some(f) = w.firms.get(firm.ix()) else { return Err("there is no such firm".into()) };
    let Some(b) = w.buildings.get(site.ix()) else { return Err("there is no such building".into()) };
    if !f.sites.contains(&site) { return Err(format!("{} has no premises at {}", f.name, b.name)); }
    if !crate::research::may_use(w, firm, recipe) { return Err(format!("nobody here yet knows how to do {}", r.name)); }
    if b.kind != r.building { return Err(format!("{} is not done in a {}", r.name, w.codex.building(b.kind).name)); }
    if let Some((res, _)) = r.site { if w.parcels[b.parcel.ix()].deposit(res) <= 0.0 { return Err(format!("there is no {} on that ground", w.codex.resource(res).name)); } }
    if crate::law::may_use(w, b.parcel, recipe).is_err() { return Err(format!("the zoning of that parcel does not allow {}", r.name)); }
    let f = &mut w.firms[firm.ix()];
    match f.lines.iter_mut().find(|l| l.recipe == recipe && l.site == site) { Some(l) => l.stations = stations, None => f.lines.push(Line { recipe, site, stations }) }
    Ok(())
}

/// The share (0..=1) of yesterday's town sales of a good that a firm made. A measurement for the law's
/// `share_of_market` and for `stats`; nothing in this module may steer by it. REAL.
pub fn share_of_market(w: &World, firm: FirmId, good: GoodId) -> f32 {
    let total = w.stats.sold.get(good.ix()).copied().unwrap_or(0.0);
    if total <= 0.0 { return 0.0; }
    (w.get_firm(firm).map(|f| f.sold_yesterday_of(good)).unwrap_or(0.0) / total).clamp(0.0, 1.0)
}

/// Batches of a recipe a firm has finished over the last seven days (today's so far included), on all its
/// lines doing it. REAL.
pub fn batches_this_week(w: &World, firm: FirmId, recipe: RecipeId) -> f32 {
    let day = w.day();
    let Some(f) = w.get_firm(firm) else { return 0.0 };
    f.ext.lines.iter().filter(|l| l.recipe == recipe).map(|l| (0..7).filter(|i| day - l.batch_day[*i] < 7 && l.batch_day[*i] <= day).map(|i| l.batches[i]).sum::<f32>()).sum()
}

/// Hours of a craft put in at a firm yesterday, on its staff's stints and on the gigs it posted (taken up and
/// reported done). For those who read the day's work the next morning, after `end_of_day` has cleared today's.
pub fn labour_yesterday(w: &World, firm: FirmId, skill: SkillId) -> f32 {
    w.get_firm(firm).and_then(|f| f.ext.labour_yesterday.iter().find(|(s, _)| *s == skill)).map(|(_, h)| *h).unwrap_or(0.0)
}

/// Hours of a craft put in at a firm so far today (from `work_done`). `research` reads the scholars' hours with
/// this at the day's close, before `end_of_day` here clears them. REAL.
pub fn labour_today(w: &World, firm: FirmId, skill: SkillId) -> f32 {
    w.get_firm(firm).and_then(|f| f.ext.labour.iter().find(|(s, _)| *s == skill)).map(|(_, h)| *h).unwrap_or(0.0)
}

// ------------------------------------------------------------ engagements

/// Bind a person to a firm: these hours, this craft, this wage. The bookkeeping under every hiring, founding and
/// appointment - it asks nobody and checks only that the two exist, that the hours do not clash with what the
/// person already holds, and that they do not already hold this craft there. `apply_for` is the door for an
/// ordinary hiring. False if refused. REAL.
pub fn engage(w: &mut World, firm: FirmId, p: PersonId, skill: SkillId, terms: Terms, wage: f32, owner: bool) -> bool {
    if firm.ix() >= w.firms.len() || p.ix() >= w.persons.len() || !w.firms[firm.ix()].open { return false; }
    let day = w.day();
    let per = &w.persons[p.ix()];
    if per.jobs.len() >= 250 || per.jobs.iter().any(|e| (e.firm == firm && e.skill == skill) || e.terms.clashes(&terms, day)) { return false; }
    w.persons[p.ix()].jobs.push(Engagement { firm, skill, terms, wage, since: day, owner });
    let f = &mut w.firms[firm.ix()];
    if !f.staff.contains(&p) { f.staff.push(p); }
    if owner && f.manager.is_none() { f.manager = Some(p); }
    true
}

/// A person seeks an opening and the firm decides. Must: check `qualifies`; run `law::attempt(Work)` for the
/// seeker and `law::attempt(Employ)` for the manager (with `Act::other`, `skill`, `wage`); respect
/// `law::price_bounds(Priced::Wage(..))`; `engage`; lower `Firm::wanted`; `law::emit(Hire)`; note both diaries.
/// False if they were not taken on. An opening that clashes with hours they already hold is taken only if
/// `best_opening` judged it worth giving those up: they are left first.
pub fn apply_for(w: &mut World, p: PersonId, opening: &Opening) -> bool { if p.ix() >= w.persons.len() { return false; } labour::apply_for(w, p, opening) }

/// End a person's engagement(s) with a firm, whoever ends it ("left for better pay", "laid off", "the firm
/// shut"). Wages for the part of today already worked there are settled on the spot (as far as the till goes);
/// the manager is replaced if it was them; if they are at work there now, `life::interrupt`s them. The indices
/// of `Person::jobs` shift when one is removed: a stint in progress at another engagement is re-pointed here, but
/// anything else that remembers an engagement across slots (a `Plan` for a walk to work) must remember the firm,
/// not the index. REAL.
pub fn leave_engagement(w: &mut World, p: PersonId, firm: FirmId, _why: &str) {
    let Some(per) = w.persons.get_mut(p.ix()) else { return };
    let before = per.jobs.len();
    let mut kept = Vec::new();
    let mut slots = Vec::new();
    let mut due = 0.0;
    let mut now_at = None; // the engagement they are at work on now, under its new index
    let working = match per.activity { Activity::Work(i) => Some(i as usize), _ => None };
    for (i, e) in per.jobs.iter().enumerate() {
        let done = per.work.slots_today.iter().find(|(j, _)| *j as usize == i).map(|(_, s)| *s).unwrap_or(0);
        if e.firm == firm { due += e.wage * done as f32 / SLOTS_PER_HOUR as f32; continue; }
        if done > 0 { slots.push((kept.len() as u8, done)); }
        if working == Some(i) { now_at = Some(kept.len() as u8); }
        kept.push(*e);
    }
    if kept.len() == before { return; }
    let at_work_there = working.is_some() && now_at.is_none();
    per.jobs = kept;
    per.work.slots_today = slots;
    if let Some(i) = now_at { per.activity = Activity::Work(i); }
    if let Some(f) = w.firms.get_mut(firm.ix()) {
        f.staff.retain(|x| *x != p);
        if f.manager == Some(p) { f.manager = f.staff.first().copied(); }
    }
    if due > 0.0 {
        let paid = crate::law::pay_income(w, Owner::Firm(firm), p, due, IncomeKind::Wage);
        if let Some(f) = w.firms.get_mut(firm.ix()) { f.today.wages += paid; }
    }
    if at_work_there { crate::life::interrupt(w, p); }
}

/// End all of a person's engagements (they died, left town, were jailed for long). REAL.
pub fn leave_all(w: &mut World, p: PersonId, why: &str) {
    let Some(per) = w.get_person(p) else { return };
    let firms: Vec<FirmId> = per.jobs.iter().map(|e| e.firm).collect();
    for f in firms { leave_engagement(w, p, f, why); }
}

/// May this firm take this person on in this craft? Its own rule (mastery enough for the work), an agency's
/// `eligibility` (`AgencyDef`, person scope), and for a watch `enforce::eligible_for`. A firm whose place in a
/// craft has stood empty a while takes on a learner.
pub fn qualifies(w: &World, firm: FirmId, p: PersonId, skill: SkillId) -> bool { labour::qualifies(w, firm, p, skill) }

/// The least this person would take for an hour of work just now: their own trade of coin against time. It rises
/// with what the household has put by and with income that does not depend on working, falls with diligence, and
/// takes account of the hours they already work and of a duty to hold a job (`law::duty(HoldJob)`). This is how
/// transfers reduce the supply of labour, if they do.
pub fn reservation_wage(w: &World, p: PersonId) -> f32 { labour::reservation_wage(w, p) }

/// The best opening this person knows of that fits around what they already do and clears their reservation wage
/// (net of `law::expected_tax`): from the few firms they know (where they shop, where kin and friends work, near
/// home), never a search of all firms.
pub fn best_opening(w: &World, p: PersonId) -> Option<Opening> { labour::best_opening(w, p) }

/// A stint of work has ended (or been cut short): `p` worked `slots` slots at engagement `job` (index into
/// `Person::jobs`). Called by `life`, once per stint, when the activity ends. Must: add to
/// `WorkState::slots_today`; credit the hours to the firm in that craft (`FirmExt::labour`) and turn them into
/// output on its lines as the recipes say (see the module comment); let the person learn by doing
/// (`life::learn`).
pub fn work_done(w: &mut World, p: PersonId, job: u8, slots: u32) {
    let Some(per) = w.persons.get_mut(p.ix()) else { return };
    let Some(e) = per.jobs.get(job as usize).copied() else { return };
    if slots == 0 { return; }
    let s16 = slots.min(u16::MAX as u32) as u16;
    match per.work.slots_today.iter_mut().find(|(j, _)| *j == job) { Some(x) => x.1 = x.1.saturating_add(s16), None => per.work.slots_today.push((job, s16)) }
    let hours = slots as f32 / SLOTS_PER_HOUR as f32;
    if let Some(f) = w.firms.get_mut(e.firm.ix()) {
        match f.ext.labour.iter_mut().find(|(s, _)| *s == e.skill) { Some(x) => x.1 += hours, None => f.ext.labour.push((e.skill, hours)) }
    }
    let at = w.place_building(w.persons[p.ix()].loc);
    let eff = book::efficiency(w, e.skill, w.skill_of(p, e.skill)) * w.persons[p.ix()].vigour(w.slot);
    produce::credit(w, e.firm, e.skill, hours * eff, at);
    crate::life::learn(w, p, e.skill, hours / 8.0);
}

/// How many of a firm's staff are at work in a building right now (someone must be there to serve). Bounded by
/// the people in the building. REAL.
pub fn staff_present(w: &World, firm: FirmId, building: BuildingId) -> u32 {
    let Some(b) = w.get_building(building) else { return 0 };
    // (A day hand working the firm's line keeps its counter too.)
    w.people_at(b.place).iter().filter(|p| serves(w, firm, **p)).count() as u32
}

/// `staff_present(..) > 0`, looking no further than the first found.
pub fn any_staff_present(w: &World, firm: FirmId, building: BuildingId) -> bool {
    let Some(b) = w.get_building(building) else { return false };
    w.people_at(b.place).iter().any(|p| serves(w, firm, *p))
}

fn serves(w: &World, firm: FirmId, p: PersonId) -> bool {
    let per = w.person(p);
    match per.activity {
        Activity::Work(i) => per.jobs.get(i as usize).is_some_and(|e| e.firm == firm),
        Activity::Gig(g) => w.gig(g).is_some_and(|g| g.poster == Owner::Firm(firm)),
        _ => false,
    }
}

// ------------------------------------------------------------ gigs

/// Post a piece of work for one day. Anyone may: a firm short of hands at harvest, a household wanting something
/// hauled or mended, `housing` for a building going up, an agency. The poster pays `pay` when it is done
/// (`gig_done`); nothing is held back meanwhile. REAL.
pub fn post_gig(w: &mut World, poster: Owner, place: PlaceId, skill: SkillId, day: i32, from: u8, slots: u8, pay: f32) -> GigId {
    let id = GigId(w.econ.next_gig);
    w.econ.next_gig += 1;
    w.gigs.push(Gig { id, poster, place, skill, day, from, slots, pay, taker: None });
    id
}

/// The gig on today's board that suits this person best: untaken, in a craft they can do, at hours that do not
/// clash with their engagements, worth their while against `reservation_wage`. May walk today's board (bounded by
/// the day's postings).
pub fn best_gig(w: &World, p: PersonId) -> Option<GigId> { labour::best_gig(w, p) }

/// `p` takes a gig. The caller (`life`) then walks them there for the hours with `Activity::Gig(id)`, after
/// `law::attempt(Work)`. False if it is gone or taken. REAL.
pub fn take_gig(w: &mut World, p: PersonId, gig: GigId) -> bool {
    match w.gig_mut(gig) { Some(g) if g.taker.is_none() => { g.taker = Some(p); true } _ => false }
}

/// A gig has been worked (`slots` of its slots): the poster pays for the part done, through `law::pay_income`,
/// and the gig comes off the board. What was worked is kept until the next night for whoever posted it to read
/// (`gig_worked`): a poster who wanted the work for something - `housing` for a building going up, an agency for
/// a work's upkeep - keeps its own note of which gig served what and reads the outcome in its next morning.
/// Called by `life` when `Activity::Gig` ends. Returns the coins paid. REAL.
pub fn gig_done(w: &mut World, p: PersonId, gig: GigId, slots: u32) -> f32 {
    let Some(g) = w.gig(gig).copied() else { return 0.0 };
    if g.taker != Some(p) { return 0.0; }
    let share = if g.slots == 0 { 1.0 } else { (slots as f32 / g.slots as f32).clamp(0.0, 1.0) };
    // A learner (taken on a work short of hands) is paid for what they get done, and learns by it.
    let mastery = if g.skill == w.codex.common { 1.0 } else { w.skill_of(p, g.skill) };
    let learner = mastery < 0.25;
    let done = if learner { labour::learner_share(w, g.skill, mastery) } else { 1.0 };
    let paid = crate::law::pay_income(w, g.poster, p, g.pay * share * done, IncomeKind::Wage);
    if learner { crate::life::learn(w, p, g.skill, slots.min(g.slots as u32) as f32 / SLOTS_PER_HOUR as f32 / 8.0); }
    // Work on a firm's line goes into its making like any stint.
    if let Owner::Firm(f) = g.poster {
        let hours = slots.min(g.slots as u32) as f32 / SLOTS_PER_HOUR as f32;
        if let Some(fm) = w.firms.get_mut(f.ix()) {
            fm.today.wages += paid;
            match fm.ext.labour.iter_mut().find(|(s, _)| *s == g.skill) { Some(x) => x.1 += hours, None => fm.ext.labour.push((g.skill, hours)) }
        }
        let at = w.place_building(g.place);
        let eff = book::efficiency(w, g.skill, w.skill_of(p, g.skill));
        produce::credit(w, f, g.skill, hours * eff, at);
    }
    w.gigs.retain(|x| x.id != gig);
    let day = w.day();
    // (What a learner did is counted at what it comes to in an able hand's slots.)
    let worked = slots.min(g.slots as u32);
    let worked = if learner && !matches!(g.poster, Owner::Firm(_)) { (worked as f32 * done).round() as u32 } else { worked };
    w.econ.gigs_done.push((gig, day, worked));
    paid
}

/// How many slots of a gig were worked, if it was worked today or yesterday (None: not taken up, or longer ago). REAL.
pub fn gig_worked(w: &World, gig: GigId) -> Option<u32> { w.econ.gigs_done.iter().find(|(g, _, _)| *g == gig).map(|(_, _, s)| *s) }

// ------------------------------------------------------------ buying and selling

/// What a unit of a good lately sold for in town (`stats.price`): a reference for anyone valuing a stock or a
/// theft. Not what any particular seller asks. REAL.
pub fn market_price(w: &World, good: GoodId) -> f32 { w.stats.price.get(good.ix()).copied().unwrap_or(0.0) }

/// The seller this person would go to for a good (or a service) just now: from the short list their household
/// remembers (`HouseholdExt::known_sellers`) and, now and then, one more they try - chosen by price, by distance
/// from where they are, and (for consumables, durables and services) by how the seller's variant sits with their
/// taste. Never a search of all firms. None if they know of nobody with any to sell.
pub fn offer(w: &World, p: PersonId, good: GoodId) -> Option<Offer> { if good.ix() >= w.codex.goods.len() { return None; } market::best_offer(w, p, good, None) }

/// As `offer`, for a service that must be had at premises of a given type (a practice with `Venue::At`).
pub fn offer_at(w: &World, p: PersonId, good: GoodId, at: BuildingTypeId) -> Option<Offer> { if good.ix() >= w.codex.goods.len() { return None; } market::best_offer(w, p, good, Some(at)) }

/// `buyer`, standing at the firm's premises, buys up to `qty` of a good for their household at no more than
/// `max_price` a unit. Must: run `law::attempt(Buy)` for the buyer; settle the seller's side (their
/// `attempt(Sell)`, `law::price_bounds`, `law::subsidy`, then `law::sale_tax`); move the coin
/// (`World::transfer`) and the goods (firm stock -> household stock); write both ledgers and `Firm::sold_today`;
/// remember the seller. Returns the quantity bought (0 if none: too dear, sold out, forbidden, nobody serving).
/// What a buyer asked for and could not have is noted by the seller: that is how it learns its custom.
pub fn buy(w: &mut World, buyer: PersonId, firm: FirmId, good: GoodId, qty: f32, max_price: f32) -> f32 { market::buy(w, buyer, firm, good, qty, max_price) }

/// `buyer`, at the venue, buys one serving of a service from a firm (a seat, a night, a cure, a lesson). As `buy`,
/// except nothing is stocked: the firm must have capacity left this slot (its service line's stations, staff
/// present) and the buyer has had it when this returns true. A buyer elsewhere books against the day's
/// capacity (a room for the night): then the firm need only have hands, not have them at the counter now. `life` then applies the practice. (Capacity is the
/// day's: hands engaged in the service's craft who work today, at the recipe's customers an hour; whatever a
/// serving uses up must be in stock.)
pub fn buy_service(w: &mut World, buyer: PersonId, firm: FirmId, good: GoodId) -> bool { market::buy_service(w, buyer, firm, good) }

/// Put goods into a household's stock (a gift, a hand-out, a harvest of their own, loot). REAL.
pub fn give_stock(w: &mut World, h: HouseholdId, good: GoodId, qty: f32) {
    if qty.is_nan() || qty <= 0.0 { return; }
    if let Some(s) = w.households.get_mut(h.ix()).and_then(|h| h.stock.get_mut(good.ix())) { *s += qty; }
}
/// Take up to `qty` of a good out of a household's stock (a practice using it up, a theft, a seizure). Returns
/// what was taken. `life` calls this for every practice's inputs. REAL.
pub fn take_stock(w: &mut World, h: HouseholdId, good: GoodId, qty: f32) -> f32 {
    if qty.is_nan() || qty <= 0.0 { return 0.0; }
    let Some(hh) = w.households.get_mut(h.ix()) else { return 0.0 };
    let Some(s) = hh.stock.get_mut(good.ix()) else { return 0.0 };
    let took = qty.min(s.max(0.0));
    *s -= took;
    if hh.used.len() <= good.ix() { hh.used.resize(good.ix() + 1, 0.0); }
    hh.used[good.ix()] += took;
    took
}
/// As `give_stock` / `take_stock`, for a firm's stock (an agency's granary, a seizure, a builder's materials). REAL.
pub fn give_firm_stock(w: &mut World, f: FirmId, good: GoodId, qty: f32) {
    if qty.is_nan() || qty <= 0.0 { return; }
    if let Some(s) = w.firms.get_mut(f.ix()).and_then(|f| f.stock.get_mut(good.ix())) { *s += qty; }
}
pub fn take_firm_stock(w: &mut World, f: FirmId, good: GoodId, qty: f32) -> f32 {
    if qty.is_nan() || qty <= 0.0 { return 0.0; }
    let Some(s) = w.firms.get_mut(f.ix()).and_then(|f| f.stock.get_mut(good.ix())) else { return 0.0 };
    let took = qty.min(s.max(0.0));
    *s -= took;
    took
}

/// A buyer who is not a person at a counter - a firm after inputs, an agency filling a granary, `housing` after
/// building materials - buys up to `qty` of a good at no more than `max_price`, from the sellers it knows or from
/// the traders when they are in. Goods go to `into` (a firm's stock; None = they are used at once by the caller).
/// Returns (quantity bought, coins paid).
pub fn procure(w: &mut World, buyer: Owner, good: GoodId, qty: f32, max_price: f32, into: Option<FirmId>) -> (f32, f32) { market::procure(w, buyer, good, qty, max_price, into) }

/// Goods are taken without payment from a firm's premises: only the goods move (to the thief's household). The
/// thief's `law::attempt(Steal)` and `enforce::note_theft` are the caller's. Returns what was taken.
pub fn steal(w: &mut World, thief: PersonId, from: FirmId, good: GoodId, qty: f32) -> f32 { market::steal(w, thief, from, good, qty) }

/// Are the outside traders in town today? REAL (reads `EconState`).
pub fn traders_in(w: &World) -> bool { w.econ.traders_until.is_some_and(|d| w.day() <= d) }
/// What the traders ask for a unit they bring in, and pay for one they take out, tariffs included
/// (`GoodDef::outside_price` times `Outside::sell` / `buy`, narrowed by `Capability::Carriage`). None for goods
/// they do not carry, or when they are away.
pub fn import_price(w: &World, good: GoodId) -> Option<f32> { trade::import_price(w, good) }
pub fn export_price(w: &World, good: GoodId) -> Option<f32> { trade::export_price(w, good) }

// ------------------------------------------------------------ lending

/// Make a loan: move `principal` from lender to borrower and record what is owed. Refused if the lender has not
/// the coin. The parties' `law::attempt(Lend / Borrow)` and `law::price_bounds(Priced::Interest)` are the
/// caller's (whoever arranged it: a bank's manager, an agency with a `lend` task, a neighbour). REAL.
pub fn lend(w: &mut World, lender: Owner, borrower: Owner, principal: f32, rate: f32, weekly_due: f32, secured_on: Option<BuildingId>) -> Option<LoanId> {
    if principal.is_nan() || principal <= 0.0 || w.purse(lender) + 1e-3 < principal { return None; }
    let moved = w.transfer(lender, borrower, principal);
    if moved <= 0.0 { return None; }
    let day = w.day();
    let id = w.add_loan(Loan { id: LoanId(0), lender, borrower, principal: moved, rate, weekly_due, secured_on, since: day, missed: 0, closed: false, accrued: 0.0 });
    w.econ.open_loans.push(id);
    for o in [lender, borrower] {
        match o { Owner::Household(h) => w.households[h.ix()].loans.push(id), Owner::Firm(f) => w.firms[f.ix()].loans.push(id), _ => {} }
    }
    Some(id)
}

// integration:
/// Hand a debt to another: `to` owes it from now on, on the same terms (an heir taking on the debts of an estate,
/// a buyer taking on a pledged house's loan). No coin moves. False if there is no such open loan, or `to` is
/// nobody, the lender, the borrower already, or not in the world. REAL.
pub fn assign_loan(w: &mut World, loan: LoanId, to: Owner) -> bool {
    let Some(l) = w.get_loan(loan) else { return false };
    if l.closed || to == Owner::None || to == l.lender || to == l.borrower { return false; }
    let exists = match to { Owner::Household(h) => h.ix() < w.households.len(), Owner::Firm(f) => f.ix() < w.firms.len(), Owner::State(j) => j.ix() < w.polity.jurisdictions.len(), Owner::None => false };
    if !exists { return false; }
    let from = l.borrower;
    match from { Owner::Household(h) => w.households[h.ix()].loans.retain(|x| *x != loan), Owner::Firm(f) => w.firms[f.ix()].loans.retain(|x| *x != loan), _ => {} }
    match to { Owner::Household(h) => w.households[h.ix()].loans.push(loan), Owner::Firm(f) => w.firms[f.ix()].loans.push(loan), _ => {} }
    let l = &mut w.loans[loan.ix()];
    l.borrower = to;
    l.missed = 0;
    true
}

/// Pay toward a loan: up to `amount` from the borrower to the lender, interest first (as `Interest` income to a
/// lending household's head through `law::pay_income`, by plain transfer to a firm or a treasury), the rest off
/// the principal; closes the loan when nothing is owed. Returns what was paid. (Interest runs nightly into
/// `Loan::accrued`.)
pub fn repay(w: &mut World, loan: LoanId, amount: f32) -> f32 {
    let Some(l) = w.get_loan(loan) else { return 0.0 };
    if l.closed || amount.is_nan() || amount <= 0.0 { return 0.0; }
    let (lender, borrower, owed, accrued) = (l.lender, l.borrower, l.principal, l.accrued.max(0.0));
    let want_i = amount.min(accrued);
    let paid_i = if want_i > 0.0 {
        match (lender, w.answerable(lender)) {
            (Owner::Household(_), Some(head)) => { let before = w.purse(borrower); crate::law::pay_income(w, borrower, head, want_i, IncomeKind::Interest); before - w.purse(borrower) }
            _ => w.transfer(borrower, lender, want_i),
        }
    } else { 0.0 };
    if let Owner::Firm(f) = borrower { if let Some(fm) = w.firms.get_mut(f.ix()) { fm.today.interest += paid_i; } }
    if let Owner::Firm(f) = lender { if let Some(fm) = w.firms.get_mut(f.ix()) { fm.today.revenue += paid_i; } }
    // (What left a large purse is read to within its float precision: a hair short of the interest is all of it.)
    let slack = 1e-6 + 1e-6 * w.purse(borrower).abs();
    let rest = if paid_i + slack >= want_i { (amount - paid_i).min(owed) } else { 0.0 };
    let paid_p = w.transfer(borrower, lender, rest);
    let l = &mut w.loans[loan.ix()];
    l.accrued = (l.accrued - paid_i).max(0.0);
    l.principal -= paid_p;
    if l.principal <= 1e-3 && l.accrued <= 1e-3 { l.principal = 0.0; l.closed = true; }
    paid_i + paid_p
}

/// The terms on which this borrower could have `amount` just now from the lenders they know (a bank they keep
/// coin with, an agency that lends, kin): (lender, daily rate). A lender judges the risk by what it can see - a
/// record of income and of loans kept or missed, something to secure it on - and the better the town's
/// `Capability::Reckoning`, the better it sees.
pub fn loan_offer(w: &World, borrower: Owner, amount: f32, secured_on: Option<BuildingId>) -> Option<(Owner, f32)> { bank::loan_offer(w, borrower, amount, secured_on) }

/// Put coin on deposit with a bank: the coin goes into the bank's till and the depositor holds a claim. Returns
/// what was deposited. REAL.
pub fn deposit(w: &mut World, who: Owner, bank: FirmId, amount: f32) -> f32 {
    if !w.get_firm(bank).is_some_and(|f| f.open && f.bank.is_some()) { return 0.0; }
    let moved = w.transfer(who, Owner::Firm(bank), amount);
    if moved <= 0.0 { return 0.0; }
    let book = &mut w.firms[bank.ix()].bank.as_mut().expect("checked above").deposits;
    match book.iter_mut().find(|(o, _)| *o == who) { Some(e) => e.1 += moved, None => book.push((who, moved)) }
    if let Owner::Household(h) = who {
        let d = &mut w.households[h.ix()].deposits;
        match d.iter_mut().find(|(b, _)| *b == bank) { Some(e) => e.1 += moved, None => d.push((bank, moved)) }
    }
    moved
}

/// Draw coin out of a bank: up to `amount` of what the depositor is owed, and no more than the till holds.
/// Returns what was paid out. A bank that pays less than was rightly asked has failed: when this module is
/// written that must set off its failure (the run, the loss to depositors, `close_firm`). A bank that pays less
/// than was rightly asked fails: it shuts and its depositors share what its till holds.
pub fn withdraw(w: &mut World, who: Owner, bank: FirmId, amount: f32) -> f32 {
    if amount.is_nan() || amount <= 0.0 { return 0.0; }
    let Some(owed) = w.get_firm(bank).and_then(|f| f.bank.as_ref()).map(|b| b.deposit_of(who)) else { return 0.0 };
    let asked = amount.min(owed);
    let paid = w.transfer(Owner::Firm(bank), who, asked);
    record_withdrawal(w, who, bank, paid);
    if paid + 1e-3 < asked && w.firms[bank.ix()].open { bank::bank_failed(w, bank, asked - paid); }
    paid
}
fn record_withdrawal(w: &mut World, who: Owner, bank: FirmId, paid: f32) {
    if paid <= 0.0 { return; }
    let Some(b) = w.firms[bank.ix()].bank.as_mut() else { return };
    let book = &mut b.deposits;
    if let Some(e) = book.iter_mut().find(|(o, _)| *o == who) { e.1 -= paid; }
    book.retain(|(_, v)| *v > 1e-3);
    if let Owner::Household(h) = who {
        let d = &mut w.households[h.ix()].deposits;
        if let Some(e) = d.iter_mut().find(|(b, _)| *b == bank) { e.1 -= paid; }
        d.retain(|(_, v)| *v > 1e-3);
    }
}

/// The act a firm's manager is about to do, as the law should see it: for `law::attempt` on the firm's behalf
/// (making, selling, employing, lending). Fills in the firm, the place of the site, the good and recipe, and
/// the firm's share of the market for the good. REAL.
pub fn firm_act(w: &World, firm: FirmId, action: Action, site: BuildingId, good: Option<GoodId>, recipe: Option<RecipeId>, value: f32) -> crate::statute::Act {
    let place = w.get_building(site).map(|b| b.place).unwrap_or(w.map.heart);
    let mut act = crate::statute::Act::new(action, place, value).firm(firm);
    act.good = good;
    act.recipe = recipe;
    act.building = Some(site);
    act.parcel = w.get_building(site).map(|b| b.parcel);
    if let Some(g) = good { act.share_of_market = share_of_market(w, firm, g); act.price = w.get_firm(firm).and_then(|f| f.price_of(g)).unwrap_or(0.0); }
    act
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    #[test]
    fn an_agency_posts_openings_for_its_mandates_crafts_and_takes_a_learner() {
        use crate::statute::{AgencyDef, Task};
        let (mut w, t) = tiny_world();
        // Scholars of rootlore: a craft no line of the agency works.
        let craft = w.codex.fields[0].scholars;
        let def = AgencyDef { name: "Academy".into(), tasks: vec![Task::Research { subject: "rootlore".into() }], budget: 30.0, staff: 1, wage: 2.0, head: String::new(), eligibility: "is_adult".into() };
        let firm = crate::public::found_agency(&mut w, TOWN, &def, None);
        assert!(w.firm(firm).lines.is_empty() && w.firm(firm).wants(craft) > 0);
        w.persons[t.idle.ix()].skills.retain(|(s, _)| *s != craft);
        assert!(w.skill_of(t.idle, craft) < 0.25);
        manage::plan(&mut w, firm);
        let o = labour::opening_at(&w, firm, craft).expect("the place is posted like any other");
        assert!(!labour::qualifies(&w, firm, t.idle, craft), "not yet open to a learner");
        // Two days with nobody applying, and a learner may have it.
        for _ in 0..2 { w.slot += SLOTS_PER_DAY; manage::plan(&mut w, firm); }
        assert!(labour::qualifies(&w, firm, t.idle, craft));
        assert!(labour::apply_for(&mut w, t.idle, &o) && w.person(t.idle).works_for(firm));
        assert_eq!(w.firm(firm).wants(craft), 0);
        assert!(check(&w).is_empty(), "{:?}", check(&w));
    }

    #[test]
    fn engagements_are_kept_on_both_sides() {
        let (mut w, t) = tiny_world();
        let common = w.codex.common;
        let evening = Terms::Standing { days: 0b0000011, from: 72, slots: 8 };
        assert!(!w.person(t.idle).works_for(t.venue));
        assert!(engage(&mut w, t.venue, t.idle, common, evening, 1.0, false));
        assert!(w.person(t.idle).works_for(t.venue) && w.firm(t.venue).staff.contains(&t.idle));
        // The same hours again elsewhere would mean being in two places at once.
        assert!(!engage(&mut w, t.works, t.idle, common, evening, 1.0, false));
        leave_engagement(&mut w, t.idle, t.venue, "left");
        assert!(w.person(t.idle).jobs.is_empty() && !w.firm(t.venue).staff.contains(&t.idle));
        // Someone with two engagements can drop one and keep the other.
        assert_eq!(w.person(t.two_jobs).jobs.len(), 2);
        let keep = w.person(t.two_jobs).jobs[1].firm;
        let drop = w.person(t.two_jobs).jobs[0].firm;
        leave_engagement(&mut w, t.two_jobs, drop, "left");
        assert_eq!(w.person(t.two_jobs).jobs.len(), 1);
        assert_eq!(w.person(t.two_jobs).jobs[0].firm, keep);
        assert!(check(&w).is_empty(), "{:?}", check(&w));
    }

    #[test]
    fn stock_and_gigs_move_as_asked() {
        let (mut w, t) = tiny_world();
        let g = a_consumable(&w);
        let h = w.person(t.tenant).household;
        let had = w.household(h).has(g);
        give_stock(&mut w, h, g, 3.0);
        assert_eq!(take_stock(&mut w, h, g, 1e9), had + 3.0);
        assert_eq!(w.household(h).has(g), 0.0);
        let before = w.coin();
        let day = w.day();
        let (common, place) = (w.codex.common, w.map.heart);
        let poster = Owner::Household(w.person(t.owner).household);
        let gig = post_gig(&mut w, poster, place, common, day, 40, 8, 4.0);
        assert!(take_gig(&mut w, t.idle, gig) && !take_gig(&mut w, t.tenant, gig));
        assert_eq!(gig_done(&mut w, t.idle, gig, 4), 2.0); // half done, half paid
        assert!(w.gig(gig).is_none());
        assert_eq!(gig_worked(&w, gig), Some(4));
        assert!((w.coin() - before).abs() < 1e-3);
    }

    #[test]
    fn deposits_and_loans_are_claims_not_coin() {
        let (mut w, t) = tiny_world();
        let before = w.coin();
        let h = w.person(t.tenant).household;
        let who = Owner::Household(h);
        let put = deposit(&mut w, who, t.bank, 10.0);
        assert_eq!(put, 10.0);
        assert_eq!(w.household(h).deposited(), 10.0);
        assert_eq!(w.firm(t.bank).bank.as_ref().unwrap().deposit_of(who), 10.0);
        assert_eq!(deposit(&mut w, who, t.works, 5.0), 0.0); // not a bank
        let loan = lend(&mut w, Owner::Firm(t.bank), Owner::Firm(t.works), 8.0, 0.001, 1.0, None).unwrap();
        assert!(w.firm(t.works).loans.contains(&loan) && w.firm(t.bank).loans.contains(&loan));
        assert_eq!(repay(&mut w, loan, 3.0), 3.0);
        assert_eq!(w.loan(loan).principal, 5.0);
        assert_eq!(withdraw(&mut w, who, t.bank, 4.0), 4.0);
        assert_eq!(w.household(h).deposited(), 6.0);
        assert!((w.coin() - before).abs() < 1e-3);
        assert!(check(&w).is_empty(), "{:?}", check(&w));
    }

    #[test]
    fn a_line_needs_the_right_premises() {
        let (mut w, t) = tiny_world();
        let line = w.firm(t.works).lines[0];
        let other = w.codex.recipes.iter().find(|r| r.building != w.building(line.site).kind && w.codex.recipe_known(r.id)).unwrap().id;
        assert!(add_line(&mut w, t.works, other, line.site, 1).is_err());
        assert!(add_line(&mut w, t.works, line.recipe, line.site, 3).is_ok());
        assert_eq!(w.firm(t.works).lines.iter().find(|l| l.recipe == line.recipe).unwrap().stations, 3);
        let unknown = w.codex.recipes.iter().find(|r| !w.codex.recipe_known(r.id)).unwrap().id;
        assert!(add_line(&mut w, t.works, unknown, line.site, 1).unwrap_err().contains("knows"));
    }
}
