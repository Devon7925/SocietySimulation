//! Housing: the daily rent, arrears and eviction, the wear on household
//! goods, and once a week the housing market - landlords repricing, the
//! homeless looking for rooms, and those with savings building.
use super::conduct::{report_rule, tally, would_defy};
use super::market::{buy_materials, market_price};
use super::*;
use crate::enforce::Trail;
use crate::law;
use crate::statute::{Act, Action};

const DEFAULT_RENT: f32 = 1.6;
/// Days of unpaid rent after which a tenant is put out.
const EVICT_AFTER: f32 = 7.0;

fn going_rent(w: &World) -> f32 { if w.stats.median_rent > 0.0 { w.stats.median_rent } else { DEFAULT_RENT } }
fn lives(w: &World, h: &Household) -> bool { h.members.iter().any(|m| w.persons[m.ix()].present) }
/// The household living at `place`, if any.
pub(crate) fn resident_of(w: &World, place: PlaceId) -> Option<HouseholdId> {
    w.households.iter().find(|h| h.home == Some(place) && lives(w, h)).map(|h| h.id)
}
fn homeless(w: &World) -> Vec<HouseholdId> { w.households.iter().filter(|h| h.home.is_none() && lives(w, h)).map(|h| h.id).collect() }

// --------------------------------------------------------------------- rent

/// Night: every tenant household owes a day's rent. Coins go from the tenant
/// (and, for the subsidised share, from the treasury via `law::subsidy`) to
/// the landlord through `law::pay_income`, or to the treasury for public housing.
pub(crate) fn collect_rents(w: &mut World) {
    for i in 0..w.places.len() {
        if w.places[i].kind != PlaceKind::Home { continue; }
        let Some(hid) = w.places[i].tenant else { continue };
        let pid = PlaceId(i as u32);
        let owner = w.places[i].owner;
        if hid.ix() >= w.households.len() || w.households[hid.ix()].home != Some(pid) || owner == Owner::Household(hid) { w.places[i].tenant = None; continue; }
        if owner == Owner::None { continue; }
        let Some(head) = w.head_of(hid) else { continue };
        let lord = match owner { Owner::Household(o) if o.ix() < w.households.len() => w.head_of(o), _ => None };
        let mut rent = w.places[i].rent.max(0.0);
        if let Some(b) = law::price_bounds(w, Priced::Rent, head, rent) {
            if rent > b.max {
                // Over the legal rent: the landlord takes the lawful sum, or keeps charging and risks the books being read.
                let cap = b.max.max(0.0);
                let gain = (rent - cap) * DAYS_PER_WEEK as f32;
                let defy = match lord { Some(l) => would_defy(w, l, b.statute, b.clause, gain, pid, Trail::Paper, 1.0, rent), None => false };
                tally(w, b.statute, defy);
                if !defy {
                    if let Some(l) = lord { w.persons[l.ix()].felt.constrained += rent - cap; }
                    rent = cap;
                } else if let Some(l) = lord {
                    if w.rng.chance(1.0 / DAYS_PER_WEEK as f32) && report_rule(w, l, b.statute, b.clause, pid, Trail::Paper, gain, rent, "charging more rent than the law allows".to_string(), Some(head), None, rent) {
                        rent = cap;
                        w.places[i].rent = cap;
                    }
                }
            } else if rent < b.min {
                rent = b.min;
            }
        }
        let sub = law::subsidy_rate(w, head, Priced::Rent).clamp(0.0, 1.0);
        if w.households[hid.ix()].money >= rent * (1.0 - sub) {
            let covered = law::subsidy(w, head, Priced::Rent, rent).clamp(0.0, rent);
            let h = &mut w.households[hid.ix()];
            h.money -= rent - covered;
            h.econ.spend_today += rent - covered;
            h.arrears = (h.arrears - 0.5).max(0.0);
            match owner {
                Owner::Household(o) => match lord {
                    Some(l) => { money::pay(w, l, rent, IncomeKind::Rent); }
                    // No adult to receive it: it goes straight into the owning household's purse.
                    None => { if o.ix() < w.households.len() { w.households[o.ix()].money += rent; } else { w.households[hid.ix()].money += rent - covered; money::to_treasury(w, w.polity.town, covered); } }
                },
                Owner::State(j) => money::to_treasury(w, j, rent),
                Owner::Coop(f) => { if f.ix() < w.firms.len() { w.firms[f.ix()].cash += rent; } else { money::to_treasury(w, w.polity.town, rent); } }
                Owner::None => {}
            }
        } else {
            w.households[hid.ix()].arrears += 1.0;
            let arrears = w.households[hid.ix()].arrears;
            if arrears == 3.0 { w.note(head, "money", "We are behind on the rent. If this goes on we will be put out."); }
            if arrears > EVICT_AFTER { evict(w, hid, pid); }
        }
    }
}

fn evict(w: &mut World, hid: HouseholdId, place: PlaceId) {
    let h = &mut w.households[hid.ix()];
    h.home = None;
    h.arrears = 0.0;
    let name = h.name.clone();
    let pl = &mut w.places[place.ix()];
    pl.tenant = None;
    pl.name = "Vacant House".to_string();
    let members = w.members(hid);
    for m in &members { w.note(*m, "grief", "We have been evicted. We have nowhere to sleep."); }
    w.chronicle_about("economy", format!("The {name} household was evicted for unpaid rent."), members.into_iter().take(1).collect(), None);
}

/// Daily wear on household goods and the hearth; the larder spoils a little.
pub(crate) fn upkeep(w: &mut World) {
    for i in 0..w.households.len() {
        let n = w.households[i].members.iter().filter(|m| w.persons[m.ix()].present).count() as f32;
        let h = &mut w.households[i];
        // Household goods wear out in proportion to how much is kept and used.
        // Calibrates weekly wear of household wares and wood: sets the town's steady demand for both.
        h.stock[Good::Wares as usize] *= 1.0 - 0.2;
        h.stock[Good::Wood as usize] = (h.stock[Good::Wood as usize] - n * 0.1).max(0.0);
        h.stock[Good::Food as usize] *= 0.985;
        h.econ.spend_avg = h.econ.spend_avg * 0.8 + h.econ.spend_today * 0.2;
        h.econ.spend_today = 0.0;
    }
}

// ----------------------------------------------------------- weekly market

/// Weekly: landlords reprice, the homeless look for rooms, those who can
/// afford to build do, and public housing crews finish what they have worked on.
pub(crate) fn weekly(w: &mut World) {
    let homes: Vec<PlaceId> = w.places.iter().filter(|p| p.kind == PlaceKind::Home).map(|p| p.id).collect();
    let seekers = homeless(w);
    let vacant = homes.iter().filter(|b| resident_of(w, **b).is_none()).count();
    // An empty house is marked down; a let one goes up when people are looking and nothing stands empty.
    for &b in &homes {
        let empty = resident_of(w, b).is_none();
        let pl = &mut w.places[b.ix()];
        if !matches!(pl.owner, Owner::Household(_) | Owner::State(_)) { continue; }
        if empty { pl.rent = ((if pl.rent > 0.0 { pl.rent } else { DEFAULT_RENT }) * 0.92).max(0.3); }
        else if pl.tenant.is_some() && matches!(pl.owner, Owner::Household(_)) && (!seekers.is_empty() || vacant == 0) { pl.rent *= 1.03; }
    }
    // The homeless take the cheapest house they can pay for (their own, if they own an empty one); the best-off choose first.
    let mut order = seekers;
    order.sort_by(|a, b| w.households[b.ix()].money.total_cmp(&w.households[a.ix()].money).then(a.cmp(b)));
    for h in order {
        let mut best: Option<(f32, PlaceId)> = None;
        for &b in &homes {
            let pl = &w.places[b.ix()];
            if !matches!(pl.owner, Owner::Household(_) | Owner::State(_)) || resident_of(w, b).is_some() { continue; }
            let cost = if pl.owner == Owner::Household(h) { -1.0 } else { pl.rent.max(0.0) };
            if best.map(|x| cost < x.0).unwrap_or(true) { best = Some((cost, b)); }
        }
        let Some((rent, b)) = best else { break };
        let income: f32 = w.adults_of(h).iter().map(|a| w.person(*a).income.avg).sum();
        if rent > (income * 0.45).max(0.6) && w.households[h.ix()].money < rent * 10.0 { continue; }
        move_in(w, h, b);
    }
    // Building: a homeless household with the savings, else a property owner who sees houses wanted.
    let still = homeless(w);
    let crowded = homes.iter().all(|b| resident_of(w, *b).is_some());
    if !still.is_empty() || crowded {
        let cost = build_cost(w, true);
        let builder = still.iter().copied().find(|h| w.households[h.ix()].money > cost * 1.1).or_else(|| {
            w.households.iter().find(|h| h.home.is_some() && h.money > cost * 2.2 && lives(w, h) && w.places.iter().any(|p| p.owner == Owner::Household(h.id))).map(|h| h.id)
        });
        if let Some(h) = builder { household_builds(w, h); }
    }
    // Public housing crews: a house is finished once 90 hours of labour have gone into it.
    for i in 0..w.firms.len() {
        let f = &w.firms[i];
        if f.kind != FirmKind::Works || f.econ.project != Project::Housing || f.econ.progress < 90.0 { continue; }
        let jur = f.jur;
        let Some(b) = build(w, Owner::State(jur), false) else { continue };
        w.firms[i].econ.progress -= 90.0;
        w.chronicle("economy", "The public works crew finished a new house.");
        if let Some(h) = homeless(w).first().copied() { move_in(w, h, b); }
    }
}

fn household_builds(w: &mut World, h: HouseholdId) {
    let Some(head) = w.head_of(h) else { return };
    // Owning one more property is something the law may have a view on.
    let mut act = Act::new(Action::OwnProperty, w.person(head).loc, 20.0);
    act.property = w.households[h.ix()].home.or_else(|| w.place_of_kind(PlaceKind::Home));
    act.properties_owned = w.properties_of(h).len() as u32 + 1;
    if !law::attempt(w, head, &act).proceeds() { return; }
    let Some(b) = build(w, Owner::Household(h), true) else { return };
    if w.households[h.ix()].home.is_none() { move_in(w, h, b); }
    let name = w.households[h.ix()].name.clone();
    w.chronicle("economy", format!("The {name} household built a new house."));
}

// ----------------------------------------------------------------- building

/// Timber, wares and builders' pay for one house; research in building makes all three go further.
pub(super) fn materials(w: &World) -> (f32, f32, f32) {
    let k = 1.0 / w.tech[Field::Building].max(0.25);
    (12.0 * k, 5.0 * k, 60.0 * k)
}
fn build_cost(w: &World, with_builders: bool) -> f32 {
    let (wood, wares, labour) = materials(w);
    wood * market_price(w, Good::Wood) + wares * market_price(w, Good::Wares) + if with_builders { labour } else { 0.0 }
}

fn refund(w: &mut World, owner: Owner, amount: f32) {
    if nothing(amount) { return; }
    match owner {
        Owner::Household(h) => w.households[h.ix()].money += amount,
        Owner::State(j) => money::to_treasury(w, j, amount),
        Owner::Coop(f) => w.firms[f.ix()].cash += amount,
        Owner::None => {}
    }
}

/// Build a new house on a free lot for `owner`, who pays for it: timber and
/// wares bought at market, and journeymen builders from out of town. Returns
/// it, or None if there is no room or the owner cannot cover the cost.
pub fn build_home(w: &mut World, owner: Owner) -> Option<PlaceId> { build(w, owner, true) }

/// As `build_home`; a works crew that has put in the labour itself hires no builders.
pub(crate) fn build(w: &mut World, owner: Owner, hire_builders: bool) -> Option<PlaceId> {
    let (wood, wares, labour) = materials(w);
    let labour = if hire_builders { labour } else { 0.0 };
    let budget = build_cost(w, hire_builders);
    let (funds, name) = match owner {
        Owner::Household(h) if h.ix() < w.households.len() => (w.households[h.ix()].money, format!("{} House", w.households[h.ix()].name)),
        Owner::State(j) if j.ix() < w.polity.jurisdictions.len() => (w.polity.jur(j).treasury, "Public House".to_string()),
        Owner::Coop(f) if f.ix() < w.firms.len() => (w.firms[f.ix()].cash, format!("{} House", w.firms[f.ix()].name)),
        _ => return None,
    };
    if funds < budget { return None; }
    // Set the budget aside. A treasury is drawn on before the ground is broken, since it may pay short.
    let mut purse = 0.0;
    if let Owner::State(j) = owner {
        purse = money::from_treasury(w, j, budget);
        if purse < budget * 0.999 { refund(w, owner, purse); return None; }
    }
    let Some(place) = crate::worldgen::add_home(w, &name) else { refund(w, owner, purse); return None };
    match owner {
        Owner::Household(h) => { w.households[h.ix()].money -= budget; purse = budget; }
        Owner::Coop(f) => { w.firms[f.ix()].cash -= budget; purse = budget; }
        _ => {}
    }
    purse -= buy_materials(w, Good::Wood, wood, purse);
    purse -= buy_materials(w, Good::Wares, wares, purse);
    purse -= pay_builders(w, labour.min(purse.max(0.0)));
    refund(w, owner, purse);
    let rent = match owner { Owner::State(_) => (going_rent(w) * 0.5).max(0.3), _ => going_rent(w) };
    let pl = &mut w.places[place.ix()];
    if pl.value <= 0.0 { pl.value = 140.0; }
    pl.rent = rent;
    pl.tenant = None;
    set_owner(w, place, owner);
    Some(place)
}

/// Pay `fee` coins for the labour of putting up a building, and return what
/// was paid (all of it). The work goes first to townspeople without a place,
/// by the day at the going wage (a week's work each at most on one building);
/// for whatever they cannot cover, journeymen come from outside and take
/// their pay away with them - those coins leave the town.
pub(super) fn pay_builders(w: &mut World, fee: f32) -> f32 {
    if nothing(fee) { return 0.0; }
    let day = w.day();
    let wage = w.stats.median_wage.max(1.0);
    let mut idle: Vec<PersonId> = w.persons.iter()
        .filter(|p| p.present && p.job.is_none() && p.jailed_until.is_none() && (ADULT_AGE..ELDER_AGE).contains(&p.age_on(day)) && p.needs.health > 40.0)
        .map(|p| p.id).collect();
    // Those who have gone longest without earning are taken on first.
    idle.sort_by(|a, b| w.person(*a).income.avg.total_cmp(&w.person(*b).income.avg).then(a.cmp(b)));
    let mut left = fee;
    for p in idle {
        if left < 0.5 { break; }
        let pay = left.min(6.0 * wage);
        money::pay(w, p, pay, IncomeKind::Wage);
        w.note(p, "work", format!("Some days' building work: {pay:.1} coins."));
        left -= pay;
    }
    if left > 0.0 { w.econ.trader_sold += left; }
    fee
}

/// A household takes up residence (as owner or tenant, according to who owns the place).
pub fn move_in(w: &mut World, h: HouseholdId, place: PlaceId) {
    if h.ix() >= w.households.len() || place.ix() >= w.places.len() { return; }
    if let Some(old) = w.households[h.ix()].home.filter(|o| *o != place && o.ix() < w.places.len()) {
        w.households[h.ix()].home = None;
        let empty = resident_of(w, old).is_none();
        let op = &mut w.places[old.ix()];
        if op.tenant == Some(h) { op.tenant = None; }
        if empty && op.kind == PlaceKind::Home { op.name = "Vacant House".to_string(); }
    }
    let own = w.places[place.ix()].owner == Owner::Household(h);
    let hh = &mut w.households[h.ix()];
    hh.home = Some(place);
    hh.arrears = 0.0;
    let name = hh.name.clone();
    let pl = &mut w.places[place.ix()];
    pl.tenant = if own { None } else { Some(h) };
    pl.name = format!("{name} House");
    let rent = pl.rent;
    for m in w.members(h) {
        if own { w.note(m, "home", "We have a house of our own."); } else { w.note(m, "home", format!("We have taken a house at {rent:.1} coins a day.")); }
    }
}
