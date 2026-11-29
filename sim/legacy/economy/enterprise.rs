//! Enterprise: who starts a business, who takes over a shut one, who builds
//! on, and who gives up.
//!
//! Once a week every adult with the means looks at each trade as anyone at
//! market can see it - what the good fetches, how much of it is bought, how
//! much of that the town has to fetch from the trader - and reckons what
//! working for themselves at it would bring them. Whether to do it is a
//! large decision, and is weighed in the terms every other part of their life
//! is weighed in: the parts of their own wellbeing as it stands
//! (`Person::wellbeing`), re-reckoned as they expect it to stand with the
//! business (wealth by the same saturating measure, the standing of an owner,
//! the leisure given up, the upheaval), weighted by what they care about
//! (`life::reweigh`) and read as imperfectly as any forecast
//! (`decide::perceive`). Diligence and a taste for wealth tell through the
//! work they expect of themselves; risk through how heavily the chance of
//! losing the stake weighs. Nothing here says how many firms a town should
//! have: a good that pays well to make draws makers until it no longer does,
//! and a trade that brings in less than a wage is given up.
//!
//! Premises come from the same market as everything else: timber and wares
//! bought in town and builders hired from outside for a new building on a
//! free lot (`worldgen::add_premises`), or half its worth paid to the owner
//! of one that has stood shut. Taking a building is `Action::OwnProperty`,
//! which the law may forbid or license like any other acquisition - and since
//! premises cannot be taken in secret, a forbidden taking does not happen.
use super::firms::{close_firm, daily_output, market_view, wanted_of};
use super::market::{buy_materials, export_price, import_price, market_price};
use super::*;
use crate::law;
use crate::statute::{Act, Action};

/// The trades someone can set up in on their own account.
const TRADES: [FirmKind; 4] = [FirmKind::Farm, FirmKind::Lumberyard, FirmKind::Workshop, FirmKind::Brewery];
/// How far ahead someone thinking of setting up looks: two months.
const HORIZON: f32 = 56.0;
/// Coins a founder puts in the till to start with.
const STAKE: f32 = 40.0;
/// A change in wellbeing smaller than this is not worth turning one's life over for.
const WORTH_IT: f32 = 0.01;
/// A shut business stands this long before others may make an offer for it.
const TO_LET_AFTER: i32 = 7;

fn premises(kind: FirmKind) -> PlaceKind {
    match kind { FirmKind::Farm => PlaceKind::Farm, FirmKind::Lumberyard => PlaceKind::Lumberyard, FirmKind::Brewery => PlaceKind::Brewery, _ => PlaceKind::Workshop }
}

/// Timber, wares and builders' pay for new premises: a workshop or a
/// brewery is a building like a house; a farm or a timber yard is mostly
/// ground, with a shed on it.
fn materials(w: &World, kind: FirmKind) -> (f32, f32, f32) {
    let (wood, wares, labour) = housing::materials(w);
    let k = if matches!(kind, FirmKind::Farm | FirmKind::Lumberyard) { 0.5 } else { 1.0 };
    (wood * k, wares * k, labour * k)
}
fn build_cost(w: &World, kind: FirmKind) -> f32 {
    let (wood, wares, labour) = materials(w, kind);
    wood * market_price(w, Good::Wood) + wares * market_price(w, Good::Wares) + labour
}

/// A trade as it looks this week to someone thinking of entering it.
struct Trade {
    kind: FirmKind,
    /// What a unit fetches (a little under the cheapest on offer), what goes into it, and what the trader would give.
    price: f32,
    inputs: f32,
    floor: f32,
    /// Units a day that custom takes, the trader's share included.
    custom: f32,
    /// A shut business of the kind that could be bought, and for how much.
    to_let: Option<(FirmId, f32)>,
    /// What new premises would cost.
    build: f32,
}

fn trade(w: &World, kind: FirmKind) -> Option<Trade> {
    let good = kind.output()?;
    let m = market_view(w, good);
    let gate = import_price(w, good);
    let price = market_price(w, good).min(gate) * 0.95;
    let inputs = kind.input().map(|g| market_price(w, g)).unwrap_or(0.0) * input_per_unit(kind);
    let today = w.day();
    let to_let = w.firms.iter().filter(|f| f.kind == kind && !f.open && today - f.econ.closed_day >= TO_LET_AFTER && matches!(f.owner, Owner::Household(_) | Owner::None))
        // (The asking price starts at half what the place is reckoned worth and comes down a tenth for every week it stands empty.)
        .map(|f| (f.id, if f.owner == Owner::None { 0.0 } else { 0.5 * w.place(f.place).value.max(0.0) * 0.9f32.powi((today - f.econ.closed_day) / DAYS_PER_WEEK as i32) }))
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    Some(Trade { kind, price, inputs, floor: export_price(w, good), custom: (m.sales + w.econ.import_rate[good as usize]).max(1.0), to_let, build: build_cost(w, kind) })
}

/// What someone setting up in a trade would expect to clear in a day, and
/// with how many hired hands (none to three, whichever pays best): what they
/// would make between them, sold at what the good would fetch once that is
/// added to what custom already takes (it is the same coin chasing more
/// goods; never less than the trader gives), less what goes into it and the
/// hands' wages at the going rate.
fn prospect(w: &World, t: &Trade, p: PersonId, spare: f32) -> (f32, u32) {
    let own = labour::effort_as_owner(w, p);
    let wage = w.stats.median_wage.max(1.0);
    let mut best = (f32::MIN, 0);
    for hands in 0..=3u32 {
        // (No more hands than they could pay for a week before anything is sold.)
        if hands > 0 && hands as f32 * wage * 7.0 > spare { break; }
        let made = daily_output(w, t.kind, own + hands as f32 * 0.85) * 6.0 / DAYS_PER_WEEK as f32;
        let price = (t.price * t.custom / (t.custom + made)).max(t.floor);
        let clear = made * (price - t.inputs) - hands as f32 * wage;
        if clear > best.0 { best = (clear, hands); }
    }
    best
}

/// How the venture would change the wellbeing of `p` as they reckon it, and what it would cost them to start.
fn appeal(w: &World, t: &Trade, p: PersonId, fee: f32) -> Option<(f32, f32, u32)> {
    let per = w.person(p);
    let h = w.household(per.household);
    // They do not stake the roof over their heads or next week's bread.
    // (A licence the law asks for is part of the price of starting.)
    let premises = t.to_let.map(|x| x.1).unwrap_or(t.build).min(t.build) + STAKE + fee;
    let spare = h.money - premises - crate::decide::cushion(w, h);
    if spare < 0.0 { return None; }
    let (clear, hands) = prospect(w, t, p, spare);
    // The till must hold a week's wages for the hands before anything is sold.
    let outlay = premises + hands as f32 * w.stats.median_wage.max(1.0) * 7.0;
    let day = w.day();
    let adults = h.members.iter().filter(|m| { let o = w.person(**m); o.present && o.age_on(day) >= ADULT_AGE }).count().max(1) as f32;
    let owned: f32 = w.places.iter().filter(|pl| pl.owner == Owner::Household(h.id)).map(|pl| pl.value).sum();
    let col = w.stats.cost_of_living.max(1.0);
    let wealth = |coins: f32| crate::life::wealth_part((h.money + owned + coins) / adults, col);

    let now = per.income.avg.max(0.0);
    let gain = (clear - now) * HORIZON;
    // If it fails: the builders' pay and the stake are gone, and a season's wages with them.
    let lost = 0.6 * outlay + now * HORIZON * 0.25;
    let sure = 0.55 + 0.25 * per.skill.clamp(0.0, 1.0);
    let fear = 1.7 - 1.3 * per.prefs[Pref::Risk];

    let mut parts = per.wellbeing.parts;
    let w0 = wealth(0.0);
    parts[Pref::Wealth as usize] = (w0 + sure * (wealth(gain) - w0) - (1.0 - sure) * fear * (w0 - wealth(-lost))).clamp(-1.0, 1.0);
    // The standing of someone with a business of their own (as `life` reckons it), the hours no longer theirs, the upheaval.
    let standing = match &per.job { Some(j) if j.owner => 0.15, Some(_) => 0.05, None => -0.15 };
    parts[Pref::Esteem as usize] = (parts[Pref::Esteem as usize] + 0.15 - standing).clamp(-1.0, 1.0);
    if per.job.is_none() { parts[Pref::Leisure as usize] = (parts[Pref::Leisure as usize] - 0.3).clamp(-1.0, 1.0); }
    parts[Pref::Continuity as usize] = (parts[Pref::Continuity as usize] - 0.04).clamp(-1.0, 1.0);
    let delta = crate::life::reweigh(&per.prefs, parts).total - crate::life::reweigh(&per.prefs, per.wellbeing.parts).total;
    Some((delta, outlay, hands))
}

fn may_found(w: &World, p: &Person, day: i32) -> bool {
    if !p.present || p.jailed_until.is_some() || w.demo.is_leaving(p.household) { return false; }
    let age = p.age_on(day);
    if !(17.0..ELDER_AGE - 4.0).contains(&age) || p.job.as_ref().is_some_and(|j| j.owner) { return false; }
    // One business to a household: whoever has one already puts their coin into that (see `build_on`).
    !w.firms.iter().any(|f| f.owner == Owner::Household(p.household) && !f.kind.is_org())
}

/// The week's reckoning: giving up, building on, setting up.
pub(crate) fn weekly(w: &mut World) {
    give_up(w);
    build_on(w);
    let day = w.day();
    for kind in TRADES {
        let Some(t) = trade(w, kind) else { continue };
        // Of all who would, the keenest goes first; the rest wait to see how it goes for them.
        let mut best: Option<(PersonId, f32, u32)> = None;
        for i in 0..w.persons.len() {
            if !may_found(w, &w.persons[i], day) { continue; }
            let p = PersonId(i as u32);
            let Some((mut delta, _, mut hands)) = appeal(w, &t, p, 0.0) else { continue };
            if delta <= WORTH_IT { continue; }
            // Where the law sells the right to trade, they reckon again with the fee in the price.
            let act = taking(w, p, &t);
            if let Some(l) = law::licence_for(w, p, &act) {
                let Some((d, _, n)) = appeal(w, &t, p, l.fee) else { continue };
                (delta, hands) = (d, n);
            }
            if delta > WORTH_IT && best.map(|b| delta > b.1).unwrap_or(true) { best = Some((p, delta, hands)); }
        }
        let Some((p, delta, hands)) = best else { continue };
        if crate::decide::perceive(w, p, delta) <= WORTH_IT { continue; }
        set_up(w, p, &t, hands);
    }
}

fn firm_name(w: &World, h: HouseholdId, kind: FirmKind) -> String {
    let what = match kind { FirmKind::Farm => "Holding", FirmKind::Lumberyard => "Timber Yard", FirmKind::Brewery => "Brewhouse", _ => "Workshop" };
    let base = format!("{} {what}", w.households[h.ix()].name);
    let taken = |n: &str| w.firms.iter().any(|f| f.name == n) || w.places.iter().any(|pl| pl.name == n);
    if !taken(&base) { return base; }
    (2..).map(|k| format!("{base} {k}")).find(|n| !taken(n)).unwrap_or(base)
}

/// Put `p` in charge of a firm as its working owner (leaving whatever place they had).
fn install(w: &mut World, fid: FirmId, p: PersonId) {
    labour::leave_job(w, p, "");
    let (role, today) = (w.firms[fid.ix()].kind.role(), w.day());
    w.persons[p.ix()].job = Some(Job { firm: fid, wage: 0.0, role, since_day: today, owner: true });
    let f = &mut w.firms[fid.ix()];
    if !f.workers.contains(&p) { f.workers.push(p); }
    f.manager = Some(p);
}

/// The act of taking premises for the trade, as the law sees it.
fn taking(w: &World, p: PersonId, t: &Trade) -> Act {
    let like = t.to_let.map(|(f, _)| w.firms[f.ix()].place).or_else(|| w.place_of_kind(premises(t.kind)));
    let mut act = Act::new(Action::OwnProperty, w.person(p).loc, t.build.max(20.0));
    act.property = like;
    act.properties_owned = w.properties_of(w.person(p).household).len() as u32 + 1;
    act
}

/// `p` sets up in a trade: buys a shut business of the kind if one is to be had, otherwise builds.
fn set_up(w: &mut World, p: PersonId, t: &Trade, hands: u32) {
    let float = STAKE + hands as f32 * w.stats.median_wage.max(1.0) * 7.0;
    let h = w.person(p).household;
    let kind = t.kind;
    // Taking a building is something the law may have a view on.
    let act = taking(w, p, t);
    if let Some(l) = law::licence_for(w, p, &act) { if !law::buy_licence(w, p, &l) { return; } }
    // (And unlike a cup drunk behind a closed door, premises cannot be taken on the quiet: a deed the law
    // will not recognise gives nobody a business. The attempt is still theirs to make - it is remembered as
    // something they wanted, and answered for if they pressed it - but nothing is built or bought.)
    let lawful = law::permitted(w, p, &act);
    let verdict = law::attempt(w, p, &act);
    if !lawful || !verdict.proceeds() { return; }
    let who = w.person(p).full_name();

    if let Some((fid, price)) = t.to_let {
        let place = w.firms[fid.ix()].place;
        if let Owner::Household(old) = w.firms[fid.ix()].owner {
            if old == h || old.ix() >= w.households.len() { return; }
            w.households[h.ix()].money -= price;
            w.households[old.ix()].money += price;
        }
        install(w, fid, p);
        set_owner(w, place, Owner::Household(h));
        let today = w.day();
        let name = w.firms[fid.ix()].name.clone();
        // The new owner clears what the old one owed and puts a float in the till.
        let debt = (-w.firms[fid.ix()].cash).max(0.0);
        let put = (float + debt).min(w.households[h.ix()].money.max(0.0));
        w.households[h.ix()].money -= put;
        let f = &mut w.firms[fid.ix()];
        f.cash += put;
        f.price = f.price.min(t.price).max(t.floor);
        f.sell_price = f.price;
        f.vacancies = 0;
        f.econ = FirmEcon { founded_day: Some(today), crew_plan: hands, ..FirmEcon::default() };
        w.econ.founded += 1;
        w.chronicle_about("economy", format!("{who} bought the shut {name} and opened it again."), vec![p], None);
        w.note(p, "work", format!("I have bought {name}. From now on I work for myself."));
        return;
    }

    let name = firm_name(w, h, kind);
    let Some(place) = crate::worldgen::add_premises(w, premises(kind), &name) else {
        // No ground left to build on: the town has grown to its edges.
        if w.day() - w.econ.no_room_day >= DAYS_PER_YEAR as i32 {
            w.econ.no_room_day = w.day();
            w.chronicle_about("economy", format!("{who} would have set up as a {}, but there is no ground left in town to build on.", kind.role().name()), vec![p], None);
        }
        return;
    };
    let (wood, wares, labour) = materials(w, kind);
    let budget = t.build.min(w.households[h.ix()].money.max(0.0));
    let mut purse = budget;
    w.households[h.ix()].money -= budget;
    purse -= buy_materials(w, Good::Wood, wood, purse);
    purse -= buy_materials(w, Good::Wares, wares, purse);
    purse -= housing::pay_builders(w, labour.min(purse.max(0.0)));
    let put = float.min((w.households[h.ix()].money + purse).max(0.0));
    w.households[h.ix()].money += purse - put;

    let id = FirmId(w.firms.len() as u32);
    let today = w.day();
    w.firms.push(Firm {
        id, kind, name: name.clone(), place, owner: Owner::None, jur: w.polity.town, manager: None, workers: Vec::new(), open: true, suspended: false, illicit: None,
        cash: put, stock: 0.0, input: 0.0, price: t.price.max(t.floor), sell_price: t.price.max(t.floor), wage_offer: w.stats.median_wage.max(1.0), vacancies: 0,
        capacity: crate::worldgen::firm_capacity(kind), today: Ledger::default(), yesterday: Ledger::default(), avg_sales: 0.0, avg_profit: 0.0, effort_now: 0.0,
        econ: FirmEcon { founded_day: Some(today), crew_plan: hands, ..FirmEcon::default() },
    });
    w.places[place.ix()].firm = Some(id);
    install(w, id, p);
    set_owner(w, place, Owner::Household(h));
    w.econ.founded += 1;
    w.chronicle_about("economy", format!("{who} has set up on their own account: {name} is open."), vec![p], None);
    w.note(p, "work", format!("I have put our savings into {name}. From now on I work for myself."));
}

/// Someone working a business alone that for a month has brought in less
/// than half of what a hired hand is paid shuts it and looks for a place.
/// The premises stand to let.
fn give_up(w: &mut World) {
    let median = w.stats.median_wage.max(1.0);
    for i in 0..w.firms.len() {
        let f = &w.firms[i];
        if !f.open || f.suspended || f.kind.output().is_none() || !matches!(f.owner, Owner::Household(_)) || f.workers.len() != 1 || f.econ.watched < 28 {
            w.firms[i].econ.lean_weeks = 0;
            continue;
        }
        let lean = f.avg_profit < 0.4 * median;
        let e = &mut w.firms[i].econ;
        e.lean_weeks = if lean { e.lean_weeks + 1 } else { 0 };
        if e.lean_weeks >= 4 {
            e.lean_weeks = 0;
            e.given_up = true;
            close_firm(w, FirmId(i as u32), "it never brought in a living");
        }
    }
}

/// A firm working with as many hands as its premises hold, where one more
/// would still pay - at the going price if the town's makers cannot meet their
/// custom, at what the trader gives if they can - builds on to hold another,
/// provided the building pays for itself within the season.
fn build_on(w: &mut World) {
    let week = 6.0 / DAYS_PER_WEEK as f32;
    for i in 0..w.firms.len() {
        let (kind, n, cap, wage, cash, usual) = { let f = &w.firms[i]; (f.kind, f.workers.len(), f.capacity as usize, f.wage_offer, f.cash, f.econ.usual_price) };
        let Some(good) = kind.output() else { continue };
        if !w.firms[i].open || w.firms[i].suspended || !matches!(w.firms[i].owner, Owner::Household(_) | Owner::Coop(_)) { continue; }
        if cap == 0 || n < cap || cap >= 2 * crate::worldgen::firm_capacity(kind) as usize || w.firms[i].econ.watched < 28 { continue; }
        let eff = w.firms[i].workers.iter().map(|p| { let e = w.person(*p).work.effort; if e > 0.0 { e } else { 0.8 } }).sum::<f32>() / n.max(1) as f32;
        let more = daily_output(w, kind, (n + 1) as f32 * eff) - daily_output(w, kind, n as f32 * eff);
        let m = market_view(w, good);
        let short = wanted_of(w, good, &m) - m.can_make > 0.5 * more * week;
        let inputs = kind.input().map(|g| market_price(w, g)).unwrap_or(0.0) * input_per_unit(kind);
        let price = if short { usual.max(export_price(w, good)) } else { export_price(w, good) };
        let worth = more * (price - inputs) - wage;
        // One more place costs a fifth of what a building of the kind does.
        let cost = 0.2 * build_cost(w, kind);
        if worth * week * HORIZON < cost || cash < cost + 20.0 { continue; }
        let (wood, wares, labour) = materials(w, kind);
        let mut purse = cost;
        w.firms[i].cash -= cost;
        purse -= buy_materials(w, Good::Wood, wood * 0.2, purse);
        purse -= buy_materials(w, Good::Wares, wares * 0.2, purse);
        purse -= housing::pay_builders(w, (labour * 0.2).min(purse.max(0.0)));
        let f = &mut w.firms[i];
        f.cash += purse;
        f.capacity += 1;
        let name = f.name.clone();
        w.chronicle("economy", format!("{name} has built on, to make room for another pair of hands."));
    }
}
