//! Housing and land: tenure, letting and selling, lodging and sleeping rough,
//! guests and their hosts, building and decay, land values, zoning as it binds.
//!
//! STATUS: written. The bookkeeping doors (`move_in`, `vacate`, `take_in`, `lease`, `convey`, `damage`, `fall`...)
//! were REAL before; the rest is now real too: the search (`seek`), guests and lodgers, rooms by the night,
//! rents, arrears and eviction, owners' asking rents and prices, sales, building sites, upkeep and decay, land
//! values and growth at the edge. Where a neighbour is still a stub (`economy::procure`, `buy_service`,
//! `loan_offer`, `worldgen::subdivide`, `life` taking gigs) the work waits on it: nothing is pretended.
//!
//! Files: `value` (what a home is worth to a household, the yardsticks), `tenancy` (rents, arrears, eviction,
//! asking rents and how owners learn them), `seek` (the search, guests and lodgers, rooms by the night), `works`
//! (sites, repairs, wear, who decides to build), `land` (land values, sales, the edge).
//!
//! What this module owns
//! ---------------------
//!  * `Household::housing` and `Household::home` - how each household is housed (`move_in`, `vacate`, `take_in`,
//!    `take_room`, `sleep_rough`). Housing is a state, not a fact: it changes when it suits the household
//!    (`seek`: nearer work, a district whose rules they prefer, something they can afford) or is forced on it.
//!  * `Unit::tenure` and `Unit::ask`; `Building::condition`, `Building::value`, `Building::standing`;
//!    `Parcel::land_value`, `Parcel::ext`; `World::housing`.
//!  * Changes of ownership of land and buildings *by sale* (`convey`). (`World::set_parcel_owner` is the
//!    bookkeeping under it; `law` uses the same door for seizures.)
//!  * Building (`build`), upkeep and decay (`repair`, `damage`, the nightly wear), and the growth of the town:
//!    vacant parcels built on, the edge subdivided when land inside is dear (`worldgen::subdivide`).
//!
//! How the pieces meet
//! -------------------
//!  * **Rent** is collected here at the day's close: from the tenant's purse to the building's owner - through
//!    `law::pay_income(.., IncomeKind::Rent)` when the owner is a household (to its head), by `World::transfer`
//!    when a firm or a jurisdiction - after `law::price_bounds(Priced::Rent, ..)` and `law::subsidy`. Unpaid rent
//!    is `Tenure::Lease::arrears`; a landlord decides for themselves when to evict (`law::attempt(Let)` governs
//!    letting; eviction emits `EventKind::Eviction`).
//!  * **Asking rents and prices** are each owner's own, adjusted by how long a thing has stood empty and, week by
//!    week, by whether what they took in rose or fell after their last change (`tenancy`). No rule may set a rent
//!    from "the market": an owner with most of a district's units finds out what it can charge, or does not.
//!  * **Search is short.** A household looks at a handful of units on offer (`HousingState::to_let`), never all.
//!  * **Guests.** A household with nowhere to go asks kin and friends; hosts decide by their regard for the
//!    guests (`decide::regard`), how crowded they would be and how long it has been. Nobody is obliged. Hosts who
//!    care little for those asking may take them as lodgers, for board.
//!  * **What a home does for people** reaches them only through `life`: it asks `home_quality` and `crowding`
//!    when someone rests or sleeps, and `public::effect_at(.., Amenity)` for the neighbourhood.
//!  * **Building** is done by whoever finds it worth the cost: `build` checks the law (`law::may_build`,
//!    `law::attempt(Build)`), the storeys the town knows how to raise (`storey_limit`), and then needs materials
//!    (`economy::procure`) and builder-hours (gigs: `economy::post_gig` in the builder's craft at the parcel)
//!    before `World::add_building` stands it up.
//!  * **Decay.** Every building loses condition each night unless its upkeep is met. Private owners meet it (or
//!    not) here; a public work is kept up by an agency or by subscription (`public`), which call `repair`.
//!
//! Districts: nothing here is cached by district; whatever is reckoned by district (land values) is reckoned
//! afresh from `Parcel::jur` each time, so a redrawing by `law` is followed at once.
//!
//! Cost: the day's routines may walk all buildings and households once. Nothing here runs per slot.
use crate::types::*;
use serde::{Deserialize, Serialize};

mod land;
mod seek;
mod tenancy;
mod value;
mod works;

pub use land::{asking_price, land_value_per_tile};
pub use seek::{would_host, HomeOption};
pub use value::{option_worth, shelter_worth};
pub use works::{hands, would_build, works_for, Works};

/// A building going up.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Site {
    pub parcel: ParcelId,
    pub kind: BuildingTypeId,
    pub storeys: u8,
    pub name: String,
    /// Who is having it built (and will own it; they must own the parcel).
    pub owner: Owner,
    /// Builder-hours and materials still wanted.
    pub hours_left: f32,
    pub materials_left: Vec<(GoodId, f32)>,
    pub started: i32,
    // housing:
    /// Whose purse pays for it (an agency's till for a building of its jurisdiction; else the owner). None = the owner.
    #[serde(default)]
    pub payer: Owner,
    /// Builder-hours it took in all (for the chronicle and for how far along it is).
    #[serde(default)]
    pub hours_total: f32,
    // economy (builders' pay):
    /// What the payer has come to offer over the going rate in the builder's craft, as a share of it: raised a
    /// step each morning its hours went mostly unworked the day before, eased back as they are taken up.
    #[serde(default)]
    pub premium: f32,
    /// Raised by the owner's own hands (`works::raise`): no gigs posted, its stuff from the owner's own stock; and
    /// the last day hands went into it (left a fortnight, it is given up).
    #[serde(default)]
    pub hands: bool,
    #[serde(default)]
    pub worked: i32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HousingState {
    /// Dwellings and rooms standing empty and on offer: what a searching household draws its handful from. (A unit let
    /// during the day stays listed until the next morning's round drops it: check its tenure.)
    pub to_let: Vec<UnitId>,
    /// Parcels (with whatever stands on them) on offer for sale, each at its `ParcelExt::ask`.
    pub for_sale: Vec<ParcelId>,
    /// Buildings going up.
    pub sites: Vec<Site>,
    /// Who has each nightly room tonight.
    pub rooms_taken: Vec<(UnitId, HouseholdId)>,
    // housing:
    /// Rooms offered by the night (`Tenure::Nightly`), refreshed when buildings stand or fall.
    pub rooms: Vec<UnitId>,
    /// What each unit's owner remembers of it, by `UnitId` (grown as units are added).
    pub book: Vec<UnitBook>,
    /// Owners who let anything, and how each is feeling out its asking rents.
    pub landlords: Vec<Landlord>,
    /// Gigs posted for building sites and repairs, read the morning after.
    pub jobs: Vec<Job>,
    /// Recent sales of land (what the spot fetched, less what stood on it), newest last, capped.
    pub sales: Vec<Sale>,
    /// Running counts, for the chronicle and for tests: moves, evictions, buildings finished and fallen.
    pub tally: Tally,
    /// The last day the weekly routines ran.
    pub week_day: i32,
    // integration:
    /// The rooms that were taken before this morning's midnight: last night's, given up at the custom's rising
    /// hour (`on_slot`). Rooms taken since are for the night to come.
    pub rooms_ending: Vec<(UnitId, HouseholdId)>,
    // economy (builders' pay):
    /// What an owner has come to offer over the going rate for the upkeep of a building, as a share of it: raised a
    /// step each morning its repair hours went mostly unworked the day before, eased back as they are taken up (as a
    /// site's `premium`). Only buildings with such an offer standing are listed.
    pub repair_premium: Vec<(BuildingId, f32)>,
}

/// What an owner remembers about one of its units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UnitBook {
    /// The day it last fell empty (or was first offered).
    pub vacant_since: i32,
    /// How far the owner has marked it down for standing empty, 0..1.
    pub cut: f32,
    /// What the owner reckons it ought to earn a day: its share of what the building and land cost, at the
    /// owner's own rate of return and the building's upkeep. The asking rent is this times the owner's level.
    pub anchor: f32,
    /// Households that looked at it and would have taken it at the asking rent since it was last let.
    pub lookers: u16,
}

/// An owner that lets units, feeling out its asking rents: it moves all of them by `step` each week, keeps going
/// while what it took in rises, and turns back when it falls.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Landlord {
    pub owner: Owner,
    /// Multiple of each unit's anchor it asks.
    pub level: f32,
    /// What it tried last (+ up, - down), as a share.
    pub step: f32,
    /// Rent taken in so far this week; and last week's, as so much for each household renting in the town (see
    /// `tenancy::weekly`).
    pub earned: f32,
    pub last: f32,
}

/// Builder-hours posted as a gig, for a site or a repair.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Job {
    pub gig: GigId,
    /// The parcel of the site, or of the building repaired.
    pub parcel: ParcelId,
    /// The building repaired (None: a site going up).
    pub building: Option<BuildingId>,
    pub hours: f32,
    pub day: i32,
}

/// A sale of land: what the spot fetched less the value of what stood on it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sale {
    pub parcel: ParcelId,
    pub day: i32,
    /// Coins per tile of the land alone.
    pub per_tile: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tally {
    pub moves: u32,
    pub evictions: u32,
    pub built: u32,
    pub fallen: u32,
    pub sales: u32,
    pub guests_taken: u32,
    pub guests_put_out: u32,
    pub rooms_let: u32,
}

/// Per-parcel state private to this module. Extend freely.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParcelExt {
    /// What its owner asks for it (land and building together), if it is for sale.
    pub ask: Option<f32>,
    /// Days it has stood for sale, or vacant.
    pub idle_days: u32,
    // integration:
    /// The price its owner named in putting it up for sale (`offer_for_sale`), marked down from as it stands unsold;
    /// None to ask what the market reckons it worth.
    pub named_ask: Option<f32>,
}

/// Per-household state private to this module. Extend freely.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HouseholdExt {
    /// Households staying with this one as guests. Mirrors their `Housing::Guest`.
    pub guests: Vec<HouseholdId>,
    /// The day it last looked for somewhere (else) to live.
    pub looked_day: i32,
    // housing:
    /// Guests who pay board, and how much a day (a subset of `guests`).
    pub lodgers: Vec<(HouseholdId, f32)>,
    /// The few units on offer it has seen and remembers (short: a handful).
    pub known: Vec<UnitId>,
    /// Board owed to its hosts and unpaid, in coins.
    pub owing: f32,
}

/// What it takes to put up (or keep up) so much floor of a building type.
#[derive(Clone, Debug, PartialEq)]
pub struct Cost {
    pub materials: Vec<(GoodId, f32)>,
    /// Hours in the builder's craft.
    pub hours: f32,
    pub skill: SkillId,
    /// What that comes to at the codex's base prices and wage: a yardstick, not a quote.
    pub coins: f32,
}

/// Share of a building's full condition it loses in a year with no upkeep at all, for each share of its cost its
/// type asks in upkeep a year: a type that asks 5% a year and gets none is gone in about seven years. Restoring
/// what a year's neglect wore away costs a year's upkeep.
pub const WEAR_PER_UPKEEP: f32 = 3.0;

// ------------------------------------------------------------ how a household is housed

/// The household that lives in a dwelling or has a room tonight (not counting guests). Looks at the unit's tenure
/// and its owner's own housing: cheap. REAL.
pub fn occupant(w: &World, unit: UnitId) -> Option<HouseholdId> {
    let u = w.get_unit(unit)?;
    match u.tenure {
        Tenure::Lease { tenant: Owner::Household(h), .. } => Some(h),
        Tenure::Held => match w.unit_owner(unit) { Owner::Household(h) if w.households[h.ix()].housing == (Housing::Unit { unit }) => Some(h), _ => None },
        Tenure::Nightly => w.housing.rooms_taken.iter().find(|(r, _)| *r == unit).map(|(_, h)| *h),
        _ => None,
    }
}

/// A household makes a dwelling its home: as its owner (`rent` None; they must own the building) or on a lease
/// at `rent` coins a day. It leaves wherever it was first (`vacate`). No coin moves and nobody is asked here:
/// the search, the landlord's consent, `law::attempt(Dwell)` / `(Let)` and rent bounds are `seek`'s business.
/// False if the unit is not a dwelling, is taken, or (for an owner) is not theirs. REAL.
pub fn move_in(w: &mut World, h: HouseholdId, unit: UnitId, rent: Option<f32>) -> bool {
    let (Some(u), true) = (w.get_unit(unit), h.ix() < w.households.len()) else { return false };
    if u.kind != UnitKind::Dwelling || !w.buildings[u.building.ix()].standing || occupant(w, unit).is_some_and(|o| o != h) { return false; }
    let owner = w.unit_owner(unit);
    let tenure = match rent {
        None if owner == Owner::Household(h) => Tenure::Held,
        None => return false,
        Some(r) => Tenure::Lease { tenant: Owner::Household(h), rent: r.max(0.0), since: w.day(), arrears: 0.0 },
    };
    if w.households[h.ix()].housing != (Housing::Unit { unit }) { vacate(w, h, "moved"); }
    w.units[unit.ix()].tenure = tenure;
    w.households[h.ix()].housing = Housing::Unit { unit };
    // (It stays on the list to let until the morning's round drops what is no longer vacant.)
    w.households[h.ix()].home.known.retain(|x| *x != unit);
    tenancy::book_mut(w, unit).lookers = 0;
    w.housing.tally.moves += 1;
    true
}

/// A household leaves wherever it is housed and is, for the moment, without a roof (`Housing::Rough`): its lease
/// ends (arrears are written off - a landlord who wants them must have had them before the door closed), its
/// dwelling stands vacant, its room is free, its hosts are rid of it. Its own guests stay where they are, housed
/// for as long as whoever next holds the dwelling will have them: `home_place_of` follows the host. REAL.
pub fn vacate(w: &mut World, h: HouseholdId, _why: &str) {
    let Some(hh) = w.households.get(h.ix()) else { return };
    let day = w.day();
    match hh.housing {
        Housing::Unit { unit } => if let Some(u) = w.units.get_mut(unit.ix()) {
            u.tenure = Tenure::Vacant;
            if w.buildings[u.building.ix()].standing { w.housing.to_let.push(unit); }
            let b = tenancy::book_mut(w, unit);
            b.vacant_since = day;
            b.cut = 0.0;
            // Listed at what its owner would ask now, not at whatever it last asked (nothing, for a home its owner
            // lived in): it may be taken before the next morning's round reprices what is on offer.
            let ask = tenancy::ask_now(w, unit);
            w.units[unit.ix()].ask = ask;
        },
        Housing::Nightly { unit } => w.housing.rooms_taken.retain(|(r, x)| !(*r == unit && *x == h)),
        Housing::Guest { host, .. } => if let Some(x) = w.households.get_mut(host.ix()) { x.home.guests.retain(|g| *g != h); x.home.lodgers.retain(|(g, _)| *g != h); },
        Housing::Rough => {}
    }
    w.households[h.ix()].housing = Housing::Rough;
    w.households[h.ix()].home.owing = 0.0;
}

/// A household takes another in as guests. The asking and the hosts' consent are `seek`'s. False if the host has
/// no roof of its own to share or the two are the same. REAL.
pub fn take_in(w: &mut World, host: HouseholdId, guest: HouseholdId) -> bool {
    if host == guest || guest.ix() >= w.households.len() || w.home_unit_of(host).is_none() { return false; }
    if matches!(w.households[host.ix()].housing, Housing::Guest { host: x, .. } if x == guest) { return false; }
    vacate(w, guest, "taken in");
    let day = w.day();
    w.households[guest.ix()].housing = Housing::Guest { host, since: day };
    if !w.households[host.ix()].home.guests.contains(&guest) { w.households[host.ix()].home.guests.push(guest); }
    true
}

/// A household takes a room for tonight at what its keeper asks. Must: `law::attempt(Lodge)`; the night is a
/// service bought from the firm that runs the lodging (`economy::buy_service` for the service good its recipe
/// yields), so the keeper's price, the law's bounds and the tax are settled there; then the room is theirs until
/// morning. Where no firm runs the lodging (an owner letting rooms of their own), the owner's asking price is paid
/// to the owner as rent. False if the room is not free, the law forbids it, or the night could not be had.
pub fn take_room(w: &mut World, h: HouseholdId, unit: UnitId) -> bool { seek::take_room(w, h, unit) }

/// Let a unit to a firm (stations, a stall, an office) at `rent` a day; the firm takes the site
/// (`economy::take_site`). As with `move_in`, the bargain itself is the caller's. False if the unit is not free. REAL.
pub fn lease(w: &mut World, unit: UnitId, firm: FirmId, rent: f32) -> bool {
    let (Some(u), true) = (w.get_unit(unit), firm.ix() < w.firms.len()) else { return false };
    if !matches!(u.tenure, Tenure::Vacant) || matches!(u.kind, UnitKind::Dwelling | UnitKind::Room) { return false; }
    let building = u.building;
    w.units[unit.ix()].tenure = Tenure::Lease { tenant: Owner::Firm(firm), rent: rent.max(0.0), since: w.day(), arrears: 0.0 };
    w.housing.to_let.retain(|x| *x != unit);
    crate::economy::take_site(w, firm, building)
}

/// The household looks for somewhere (better) to live, by what it can afford and what would better its members'
/// lives: a handful of units on offer, buying against leasing, a room by the night, kin or friends who would take
/// them in, or the street. Called by `life` when someone spends an hour at it (`Activity::Seek`), and from this
/// module's morning for households newly without a home and, now and then, for everyone. True if they moved.
pub fn seek(w: &mut World, h: HouseholdId) -> bool { seek::seek(w, h) }

/// The household gives up its roof and sleeps rough (nothing forced it: the search found nothing better worth
/// having, or it chose to save the rent). REAL.
pub fn sleep_rough(w: &mut World, h: HouseholdId) { vacate(w, h, "slept rough"); }

/// How good a place to rest the household's home is, about 0..=1 and more for the best: the unit's quality, worn
/// by the building's condition, shared out as it is crowded. 0 for those sleeping rough. `life` reads this when
/// someone sleeps or rests at home (it scales what the practice yields in Rest and Comfort). REAL.
pub fn home_quality(w: &World, h: HouseholdId) -> f32 {
    let Some(unit) = w.home_unit_of(h) else { return 0.0 };
    let u = &w.units[unit.ix()];
    let b = &w.buildings[u.building.ix()];
    u.quality * (0.4 + 0.6 * b.condition.clamp(0.0, 1.0)) / crowding(w, unit).max(1.0).sqrt()
}

/// How crowded a dwelling is: people living in it (the household and any guests) for each four it comfortably
/// holds (1.0 = comfortably full). REAL.
pub fn crowding(w: &World, unit: UnitId) -> f32 {
    let Some(h) = occupant(w, unit) else { return 0.0 };
    value::people_under(w, h) as f32 / 4.0
}

/// How many units (of every kind) an owner holds, in all their buildings. What the law's `units_owned` reads. REAL.
pub fn units_owned(w: &World, o: Owner) -> u32 {
    w.holdings_of(o).map(|h| h.buildings.iter().filter_map(|b| w.buildings.get(b.ix())).filter(|b| b.standing).map(|b| b.units.len() as u32).sum()).unwrap_or(0)
}

/// Does this owner let anything to anyone? (A landlord, as the record shows it.) REAL.
pub fn is_landlord(w: &World, o: Owner) -> bool {
    w.holdings_of(o).is_some_and(|h| h.buildings.iter().filter_map(|b| w.buildings.get(b.ix())).any(|b| b.units.iter().any(|u| matches!(w.units[u.ix()].tenure, Tenure::Lease { .. } | Tenure::Nightly))))
}

// ------------------------------------------------------------ land and buildings

// integration:
/// Put a parcel, with whatever stands on it, up for sale at `ask` coins (0 or less: at what the market reckons it
/// worth, `land::asking_price`). It is marked down as it stands unsold, like anything else on offer, and whoever
/// buys it pays its owner (`convey`). False if there is no such parcel, nobody owns it, or a building is going up
/// on it. REAL.
pub fn offer_for_sale(w: &mut World, parcel: ParcelId, ask: f32) -> bool {
    let Some(pc) = w.get_parcel(parcel) else { return false };
    if pc.owner == Owner::None || w.housing.sites.iter().any(|s| s.parcel == parcel) { return false; }
    let x = &mut w.parcels[parcel.ix()].ext;
    x.named_ask = (ask.is_finite() && ask > 0.0).then_some(ask);
    x.idle_days = 0;
    let a = land::asking_price(w, parcel);
    w.parcels[parcel.ix()].ext.ask = Some(a);
    if !w.housing.for_sale.contains(&parcel) { w.housing.for_sale.push(parcel); }
    true
}

/// What the holder of a parcel would sell it for to a buyer who asks (`decide::parting_price`): the land and what
/// stands on it at what they are reckoned worth, the rents its units are asked at, and, where the holder lives
/// there, their home. None where nobody holds it, works are going up on it, it is the town's premises, or a firm
/// has premises in what stands on it (a going concern is not sold as a plot).
pub fn parting_price(w: &World, parcel: ParcelId) -> Option<f32> {
    let pc = w.get_parcel(parcel)?;
    if pc.owner == Owner::None || w.housing.sites.iter().any(|s| s.parcel == parcel) { return None; }
    let (mut market, mut a_day, mut home) = (pc.land_value, 0.0f32, None);
    if let Some(b) = pc.building.and_then(|b| w.get_building(b)) {
        if !b.firms.is_empty() || matches!(pc.owner, Owner::State(_)) { return None; }
        market += b.value;
        for u in &b.units {
            a_day += w.units[u.ix()].ask.max(0.0);
            if let Owner::Household(h) = pc.owner { if occupant(w, *u) == Some(h) { home = Some(value::MOVE_BOTHER_DAYS * value::shelter_worth(w, h)); } }
        }
    }
    let pid = match pc.owner { Owner::Household(h) => w.head_of(h), Owner::Firm(f) => w.firms.get(f.ix()).and_then(|f| f.manager), _ => None };
    Some(crate::decide::parting_price(w, pid, market, a_day, home))
}

/// Sell a parcel, with whatever stands on it, to a new owner for `price` coins: the coin goes from buyer to
/// seller (`World::transfer`; refused if the buyer has not got it), the parcel and building change hands, units
/// the seller held pass to the buyer as held, leases run on with the new owner as landlord. A household that
/// sells its own home is housed there no longer (`vacate`) unless the buyer lets it stay. The parties'
/// `law::attempt(OwnProperty)` (with `units_owned` as it would then be) is the caller's. `price` 0 is a gift or a
/// seizure. False if refused. REAL.
pub fn convey(w: &mut World, parcel: ParcelId, to: Owner, price: f32) -> bool {
    let Some(pc) = w.get_parcel(parcel) else { return false };
    let (from, building) = (pc.owner, pc.building);
    if from == to { return false; }
    if price > 0.0 {
        if w.purse(to) + 1e-3 < price { return false; }
        if from != Owner::None { w.transfer(to, from, price); }
    }
    // A seller living in what is sold has sold the roof over their head.
    if let (Owner::Household(h), Some(b)) = (from, building) {
        if let Housing::Unit { unit } = w.households[h.ix()].housing { if w.units[unit.ix()].building == b && w.units[unit.ix()].tenure == Tenure::Held { vacate(w, h, "sold"); } }
    }
    w.set_parcel_owner(parcel, to);
    // (A hut raised on the ground by leave, or on the commons, stays with those who raised it.)
    if let Some(b) = building.filter(|b| w.buildings[b.ix()].owner == from) {
        w.set_building_owner(b, to);
        // What stood empty in the seller's hands is the buyer's to use; if nobody owns it now, it stands vacant.
        let units = w.buildings[b.ix()].units.clone();
        for u in units {
            let t = &mut w.units[u.ix()].tenure;
            if to == Owner::None && *t == Tenure::Held { *t = Tenure::Vacant; }
            if to != Owner::None && *t == Tenure::Vacant && w.buildings[b.ix()].firms.is_empty() { *t = Tenure::Held; }
            if w.units[u.ix()].tenure == Tenure::Held { w.housing.to_let.retain(|x| *x != u); }
        }
        // The new owner reckons the units afresh.
        tenancy::anchor_building(w, b);
    }
    if price > 0.0 { land::record_sale(w, parcel, price); }
    w.parcels[parcel.ix()].ext.ask = None;
    w.parcels[parcel.ix()].ext.named_ask = None;
    w.parcels[parcel.ix()].ext.idle_days = 0;
    w.housing.for_sale.retain(|x| *x != parcel);
    true
}

/// The most storeys the town knows how to raise for a building type: the type's own limit plus what
/// `Capability::Storeys` has added; open ground that is worked is one storey whatever the town knows. REAL.
pub fn storey_limit(w: &World, kind: BuildingTypeId) -> u8 {
    w.codex.buildings.get(kind.ix()).map(|t| if t.class == crate::codex::BuildingClass::Ground { 1 } else { t.max_storeys.max(1).saturating_add(w.codex.level(crate::codex::Capability::Storeys)) }).unwrap_or(1)
}

/// What it takes to put up `floor` tiles (footprint times storeys) of a building type: its materials and
/// builder-hours per ten tiles, scaled, the hours eased by `Capability::Raising`. REAL.
pub fn build_cost(w: &World, kind: BuildingTypeId, floor: f32) -> Cost {
    let Some(t) = w.codex.buildings.get(kind.ix()) else { return Cost { materials: Vec::new(), hours: 0.0, skill: w.codex.common, coins: 0.0 } };
    let k = floor.max(0.0) / 10.0;
    let ease = 1.0 + 0.2 * w.codex.level(crate::codex::Capability::Raising) as f32;
    Cost { materials: t.materials.iter().map(|(g, q)| (*g, q * k)).collect(), hours: t.build_hours * k / ease, skill: t.builder, coins: w.codex.build_cost(kind) * k }
}

/// What a day's upkeep of a standing building takes: `BuildingType::upkeep` of its building cost each year. REAL.
pub fn upkeep_cost(w: &World, building: BuildingId) -> Cost {
    let Some(b) = w.get_building(building) else { return Cost { materials: Vec::new(), hours: 0.0, skill: w.codex.common, coins: 0.0 } };
    let t = w.codex.building(b.kind);
    let full = build_cost(w, b.kind, b.rect.area() as f32 * b.storeys as f32);
    let k = t.upkeep / DAYS_PER_YEAR as f32;
    Cost { materials: full.materials.iter().map(|(g, q)| (*g, q * k)).collect(), hours: full.hours * k, skill: full.skill, coins: full.coins * k }
}

/// Condition a building loses in a night with no upkeep (`WEAR_PER_UPKEEP` times its type's upkeep share, a year
/// spread over its days). A day's `upkeep_cost` spent on it puts this much back. REAL.
pub fn daily_wear(w: &World, building: BuildingId) -> f32 {
    w.get_building(building).and_then(|b| w.codex.buildings.get(b.kind.ix())).map(|t| WEAR_PER_UPKEEP * t.upkeep.max(0.0) / DAYS_PER_YEAR as f32).unwrap_or(0.0)
}

/// Begin putting up a building on a parcel the owner holds. Must: refuse a parcel that is built on or not
/// theirs, a type not yet known (`Codex::building_known`), more storeys than `storey_limit`, a footprint the
/// parcel cannot hold, and whatever `law::may_build` refuses (unless the permit is bought:
/// `enforce::offer_bribe`); run the owner's `law::attempt(Build)`; then open a `Site` and, morning by morning,
/// buy its materials (`economy::procure`) and post gigs for its builder-hours at the parcel, paying as it goes;
/// when nothing is left wanting, `World::add_building` and chronicle it. Err says why not, in words for the
/// player or a diary.
pub fn build(w: &mut World, owner: Owner, parcel: ParcelId, kind: BuildingTypeId, storeys: u8, name: &str) -> Result<(), String> {
    works::build(w, owner, owner, parcel, kind, storeys, name)
}

/// As `build`, with the cost met from another purse than the owner's (an agency building for its jurisdiction).
pub fn build_for(w: &mut World, owner: Owner, payer: Owner, parcel: ParcelId, kind: BuildingTypeId, storeys: u8, name: &str) -> Result<(), String> {
    works::build(w, owner, payer, parcel, kind, storeys, name)
}

/// Spend up to `max_coins` of `payer`'s on putting a standing building back in condition: materials from the
/// payer's own stock or bought (`economy::procure`), builder-hours posted as gigs at the building; what is worked is
/// read back the next morning and repaired (`repair`), a day's `upkeep_cost` restoring a day's `daily_wear`.
/// Returns the coins committed (materials bought now, gigs to be paid as they are worked). Nothing is posted if
/// the building wants nothing or work for it is already posted today. Called by `public` for works kept by
/// agencies and subscription funds.
pub fn commission_upkeep(w: &mut World, payer: Owner, building: BuildingId, max_coins: f32) -> f32 { works::commission(w, payer, building, max_coins) }

/// Work and materials have been put into a standing building's upkeep: its condition rises by `amount` (to at
/// most 1). Called by this module for private owners and by `public` for works kept up by agencies and
/// subscriptions, after they have spent what `upkeep_cost` says. REAL.
pub fn repair(w: &mut World, building: BuildingId, amount: f32) {
    if let Some(b) = w.buildings.get_mut(building.ix()) { if b.standing && amount > 0.0 { b.condition = (b.condition + amount).min(1.0); } }
}

/// Harm done to a building at a stroke (a hazard of ruin, a rising): it loses `share` of full condition; at
/// nothing it falls (`fall`). Stocks kept in it are `public`'s and `economy`'s to spoil. REAL.
pub fn damage(w: &mut World, building: BuildingId, share: f32) {
    let Some(b) = w.buildings.get_mut(building.ix()) else { return };
    if !b.standing || share.is_nan() || share <= 0.0 { return; }
    b.condition = (b.condition - share).max(0.0);
    if b.condition <= 0.0 { fall(w, building); }
}

/// A building falls or is pulled down: those who lived in it are without a roof (`vacate`), firms lose their
/// premises there (`economy::leave_site`), anyone inside is put out into the street of the district, and the
/// parcel is free to build on again. The record stays, `standing == false`. REAL.
pub fn fall(w: &mut World, building: BuildingId) {
    let Some(b) = w.get_building(building) else { return };
    if !b.standing { return; }
    let (units, firms, place, parcel, name) = (b.units.clone(), b.firms.clone(), b.place, b.parcel, b.name.clone());
    for u in &units {
        if let Some(h) = occupant(w, *u) { vacate(w, h, "the building fell"); }
        w.units[u.ix()].tenure = Tenure::Vacant;
        w.housing.to_let.retain(|x| x != u);
    }
    w.housing.rooms_taken.retain(|(r, _)| !units.contains(r));
    w.housing.rooms.retain(|r| !units.contains(r));
    for h in 0..w.households.len() { w.households[h].home.known.retain(|k| !units.contains(k)); }
    for f in firms { crate::economy::leave_site(w, f, building); }
    let street = w.street_of(w.jur_of_place(place));
    let inside: Vec<PersonId> = w.people_at(place).to_vec();
    for p in inside { w.set_loc(p, street); crate::life::interrupt(w, p); }
    let b = &mut w.buildings[building.ix()];
    b.standing = false;
    b.condition = 0.0;
    b.value = 0.0;
    if w.parcels[parcel.ix()].building == Some(building) { w.parcels[parcel.ix()].building = None; }
    w.housing.jobs.retain(|j| j.building != Some(building));
    w.housing.tally.fallen += 1;
    w.chronicle("land", format!("{name} has fallen."));
}

// ------------------------------------------------------------ time

/// Morning: the rooms taken by the night so far are marked as last night's (their lodgers keep them until the rising
/// hour, `on_slot`); hosts weigh their guests; landlords with arrears decide whether to evict;
/// owners offer what stands empty and reprice it; weekly, landlords learn from what they took in, sitting rents
/// are reviewed, land values are reckoned (from what land has fetched, what nearby units let for, the amenity of
/// the place, the roads), idle land is put up for sale and, when land inside is dear, the edge is subdivided;
/// sites and repairs are worked on (yesterday's gigs read, materials bought, gigs posted); households without a
/// roof look for one (`seek`), and a few of the rest look for something better; those with coin and reason
/// weigh building or buying.
pub fn start_of_day(w: &mut World) {
    // A driver that steps whole days never reaches the rising hour: the night before last is over by now.
    give_up_rooms(w);
    // The rooms taken so far are last night's: their lodgers are asleep in them, and keep them until the rising hour.
    w.housing.rooms_ending = w.housing.rooms_taken.clone();
    let day = w.day();
    tenancy::sync_book(w);
    seek::hosts_review(w);
    tenancy::evictions(w);
    tenancy::offer_empty(w);
    if day >= w.housing.week_day + DAYS_PER_WEEK as i32 || w.housing.week_day > day {
        w.housing.week_day = day;
        tenancy::weekly(w);
        land::weekly(w);
    }
    works::morning(w);
    seek::morning(w);
    land::market(w);
    works::develop(w);
}

/// Each slot: at the custom's rising hour, the night is over for those who took a room by the night before this
/// day began (`HousingState::rooms_ending`); the room is free again and they are out on the street until they take
/// another or find better. O(1) on every other slot; bounded by the rooms taken at that one.
pub fn on_slot(w: &mut World) {
    if w.housing.rooms_ending.is_empty() || w.slot != w.slot_at(w.rise_hour()) { return; }
    give_up_rooms(w);
}

/// The rooms of `HousingState::rooms_ending` are given up: free again, their lodgers out on the street.
fn give_up_rooms(w: &mut World) {
    let ending = std::mem::take(&mut w.housing.rooms_ending);
    for (unit, h) in ending {
        if !w.housing.rooms_taken.contains(&(unit, h)) { continue; }
        w.housing.rooms_taken.retain(|x| *x != (unit, h));
        if let Some(hh) = w.households.get_mut(h.ix()) { if hh.housing == (Housing::Nightly { unit }) { hh.housing = Housing::Rough; } }
    }
}

/// Owners reckon what their units ought to earn and offer what they do not use: dwellings to let, lodgings' rooms
/// by the night, each at its asking rent. Done weekly by the morning routine; for a town just founded, call it once
/// before anyone leases. Walks buildings once.
pub fn reckon_offers(w: &mut World) {
    tenancy::sync_book(w);
    tenancy::refresh_offers(w);
    tenancy::offer_empty(w);
}

/// The day's close: rents and board fall due and are paid or go to arrears (see the module comment for the
/// doors); every building wears a little, and what reaches nothing falls.
pub fn end_of_day(w: &mut World) {
    tenancy::collect_rents(w);
    works::wear(w);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    #[test]
    fn households_move_between_the_ways_of_being_housed() {
        let (mut w, t) = tiny_world();
        let tenants = w.person(t.tenant).household;
        let guests = w.person(t.idle).household;
        let Housing::Unit { unit } = w.household(tenants).housing else { panic!("the tenants lease a dwelling") };
        assert!(matches!(w.unit(unit).tenure, Tenure::Lease { .. }));
        assert_eq!(occupant(&w, unit), Some(tenants));
        assert!(matches!(w.household(guests).housing, Housing::Guest { .. }));
        assert!(w.home_place_of(guests).is_some());
        assert!(home_quality(&w, tenants) > 0.0);
        // The guests take the lease over; the tenants are on the street, then taken in by the guests in turn.
        vacate(&mut w, tenants, "left");
        assert_eq!(w.household(tenants).housing, Housing::Rough);
        assert_eq!(w.unit(unit).tenure, Tenure::Vacant);
        assert!(w.home_place_of(tenants).is_none() && home_quality(&w, tenants) == 0.0);
        assert!(move_in(&mut w, guests, unit, Some(1.0)));
        assert!(!move_in(&mut w, tenants, unit, Some(1.0))); // taken
        assert!(!move_in(&mut w, tenants, unit, None)); // and not theirs
        assert!(take_in(&mut w, guests, tenants));
        assert_eq!(w.home_place_of(tenants), w.home_place_of(guests));
        assert!(crowding(&w, unit) > 0.5);
        assert!(check(&w).is_empty(), "{:?}", check(&w));
    }

    #[test]
    fn land_changes_hands_for_coin() {
        let (mut w, t) = tiny_world();
        let before = w.coin();
        let buyer = Owner::Household(w.person(t.tenant).household);
        let seller = w.parcel(t.vacant_parcel).owner;
        let had = w.purse(buyer);
        assert!(!convey(&mut w, t.vacant_parcel, buyer, had + 1.0)); // cannot pay
        assert!(convey(&mut w, t.vacant_parcel, buyer, 5.0));
        assert_eq!(w.parcel(t.vacant_parcel).owner, buyer);
        assert!(w.holdings_of(buyer).unwrap().parcels.contains(&t.vacant_parcel));
        assert!(!w.holdings_of(seller).is_some_and(|h| h.parcels.contains(&t.vacant_parcel)));
        assert!((w.coin() - before).abs() < 1e-3);
        assert!(is_landlord(&w, Owner::Household(w.person(t.owner).household)));
        assert!(units_owned(&w, Owner::Household(w.person(t.owner).household)) >= 2);
    }

    #[test]
    fn building_asks_the_law_and_the_codex() {
        let (mut w, t) = tiny_world();
        let house = w.codex.landmarks.house;
        let owner = w.parcel(t.vacant_parcel).owner;
        assert!(build(&mut w, Owner::None, t.vacant_parcel, house, 1, "x").is_err() || owner == Owner::None);
        assert!(build(&mut w, owner, t.vacant_parcel, house, 99, "x").unwrap_err().contains("storeys"));
        let unknown = w.codex.buildings.iter().find(|b| !w.codex.building_known(b.id)).map(|b| b.id);
        if let Some(u) = unknown { assert!(build(&mut w, owner, t.vacant_parcel, u, 1, "x").is_err()); }
        w.parcel_mut(t.vacant_parcel).zone.forbid_types.push(house);
        assert!(build(&mut w, owner, t.vacant_parcel, house, 1, "x").unwrap_err().contains("zoning"));
        w.parcel_mut(t.vacant_parcel).zone = ZoneRules::default();
        assert!(build(&mut w, owner, t.vacant_parcel, house, 1, "x").is_ok());
        assert!(build(&mut w, owner, t.vacant_parcel, house, 1, "x").is_err()); // already going up
        let c = build_cost(&w, house, 20.0);
        assert!(c.hours > 0.0 && c.coins > 0.0);
    }

    /// A room taken for the night is slept in: it is still theirs after midnight, and given up at the rising hour.
    /// (The tiny town has no lodging, so the booking is made by hand, on the spare dwelling.)
    #[test]
    fn a_room_by_the_night_lasts_until_the_rising_hour() {
        let (mut w, t) = tiny_world();
        let h = w.person(t.elder).household;
        vacate(&mut w, h, "out");
        let unit = t.spare_unit;
        w.housing.rooms_taken.push((unit, h));
        w.households[h.ix()].housing = Housing::Nightly { unit };
        // Midnight: the morning's round marks the room as last night's, and leaves it booked.
        let midnight = (w.day() as u32 + 1) * SLOTS_PER_DAY;
        w.slot = midnight;
        w.housing.rooms_ending = w.housing.rooms_taken.clone();
        on_slot(&mut w);
        assert_eq!(w.household(h).housing, Housing::Nightly { unit }, "kept through the small hours");
        let rise = w.slot_at(w.rise_hour());
        assert!(rise > midnight);
        w.slot = rise - 1;
        on_slot(&mut w);
        assert_eq!(w.household(h).housing, Housing::Nightly { unit });
        w.slot = rise;
        on_slot(&mut w);
        assert_eq!(w.household(h).housing, Housing::Rough, "the night is over");
        assert!(w.housing.rooms_taken.is_empty() && w.housing.rooms_ending.is_empty());
        // A room taken after midnight is for the night to come: the rising hour leaves it be.
        w.housing.rooms_taken.push((unit, h));
        w.households[h.ix()].housing = Housing::Nightly { unit };
        on_slot(&mut w);
        assert_eq!(w.household(h).housing, Housing::Nightly { unit });
    }

    /// One who owned the home they leave offers it at a price: it is not had for nothing by the next to look.
    #[test]
    fn a_home_left_empty_is_offered_at_its_owners_ask() {
        let (mut w, t) = tiny_world();
        let owners = w.person(t.owner).household;
        let Some(unit) = w.home_unit_of(owners) else { panic!("the owners have a home") };
        w.units[unit.ix()].ask = 0.0;
        vacate(&mut w, owners, "left");
        assert!(w.housing.to_let.contains(&unit));
        assert!(w.unit(unit).ask > 0.0, "asked {}", w.unit(unit).ask);
    }

    #[test]
    fn a_shut_firms_premises_are_put_up_for_sale_and_an_owner_may_name_a_price() {
        let (mut w, t) = tiny_world();
        let owned: Vec<ParcelId> = w.firm(t.works).holdings.parcels.clone();
        assert!(!owned.is_empty(), "the works own the ground of the reed-beds");
        let heirs = Owner::Household(w.person(t.owner).household);
        crate::economy::close_firm(&mut w, t.works, "a test shut it");
        for &p in &owned {
            assert_eq!(w.parcel(p).owner, heirs, "the owners hold it until it sells");
            assert!(w.housing.for_sale.contains(&p) && w.parcel(p).ext.ask.is_some_and(|a| a > 0.0), "offered for sale");
        }
        // A named price, marked down from as it stands unsold; whoever buys it pays the owners.
        let p = owned[0];
        assert!(offer_for_sale(&mut w, p, 500.0));
        assert_eq!(w.parcel(p).ext.ask, Some(500.0));
        assert_eq!(w.housing.for_sale.iter().filter(|x| **x == p).count(), 1);
        for _ in 0..14 { land::market(&mut w); }
        let ask = w.parcel(p).ext.ask.unwrap();
        assert!(ask < 500.0 && ask >= 250.0, "{ask}");
        let buyer = Owner::Household(w.person(t.tenant).household);
        w.mint(buyer, ask, Door::Gate);
        let had = w.purse(heirs);
        assert!(convey(&mut w, p, buyer, ask));
        assert!((w.purse(heirs) - had - ask).abs() < 1e-3 && !w.housing.for_sale.contains(&p) && w.parcel(p).ext.named_ask.is_none());
        assert!(!offer_for_sale(&mut w, ParcelId(u32::MAX), 1.0));
        assert!(check(&w).is_empty(), "{:?}", check(&w));
    }

    #[test]
    fn a_building_that_falls_puts_everyone_out() {
        let (mut w, t) = tiny_world();
        let tenants = w.person(t.tenant).household;
        let Housing::Unit { unit } = w.household(tenants).housing else { panic!() };
        let b = w.unit(unit).building;
        let place = w.building(b).place;
        w.set_loc(t.tenant, place);
        damage(&mut w, b, 0.4);
        assert!(w.building(b).standing);
        damage(&mut w, b, 0.7);
        assert!(!w.building(b).standing);
        assert_eq!(w.household(tenants).housing, Housing::Rough);
        assert_ne!(w.person(t.tenant).loc, place);
        assert!(w.parcel(w.building(b).parcel).building.is_none());
        assert!(check(&w).is_empty(), "{:?}", check(&w));
    }
}
