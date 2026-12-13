//! An agency's day under its mandate: what its manager sets about each morning for each task.
//!
//! The firm is `economy`'s like any other (hiring, paying, making, selling); what is decided here is what the
//! agency is *for*: the works it keeps up (`housing::commission_upkeep`), the lines it runs and where, what it
//! builds (`housing::build_for`, paid from its till), the stocks it lays in (`economy::procure`), what it hands
//! out and to whom, whether it keeps a bank, on what terms it lends (`agency_loan_terms`, for `economy`'s lenders).
use super::*;
use crate::codex::BuildingClass;
use crate::scope;

/// The crafts an agency's tasks call for: a recipe's principal craft for each it is to operate, the builder's
/// craft for upkeep and building, the scholars' craft for research; common labour otherwise.
fn crafts_for(w: &World, def: &AgencyDef) -> Vec<SkillId> {
    let mut out: Vec<SkillId> = Vec::new();
    let mut add = |s: SkillId| if !out.contains(&s) { out.push(s) };
    for t in &def.tasks {
        match t {
            Task::Operate { recipes, .. } => for r in recipes { if let Some(id) = w.codex.recipe_named(r) { if let Some((s, _)) = w.codex.recipe(id).labour.first() { add(*s); } } },
            Task::Upkeep { works } => {
                let types: Vec<BuildingTypeId> = works.iter().filter_map(|n| w.codex.building_named(n)).collect();
                let b = types.first().copied().or_else(|| w.codex.buildings.iter().find(|t| t.class == BuildingClass::Infra).map(|t| t.id)).unwrap_or(w.codex.landmarks.house);
                add(w.codex.building(b).builder);
            }
            Task::Build { building, .. } => { let b = w.codex.building_named(building).unwrap_or(w.codex.landmarks.house); add(w.codex.building(b).builder); }
            Task::Research { subject } => {
                let field = w.codex.field_named(subject).or_else(|| w.codex.tech_named(subject).map(|t| w.codex.tech(t).field));
                if let Some(f) = field { add(w.codex.field(f).scholars); }
            }
            _ => add(w.codex.common),
        }
    }
    if out.is_empty() { out.push(w.codex.common); }
    out
}

/// What hands an agency wants, by craft: its staff shared among the crafts its tasks call for, at its wage or the
/// going wage in each.
pub(super) fn apply_staffing(w: &mut World, firm: FirmId, def: &AgencyDef) {
    let crafts = crafts_for(w, def);
    let going = w.stats.median_wage.max(w.codex.base_wage);
    let wages: Vec<f32> = crafts.iter().map(|s| if def.wage > 0.0 { def.wage } else { let x = w.stats.wage.get(s.ix()).copied().unwrap_or(0.0); if x > 0.0 { x } else { going } }).collect();
    let have = w.firms[firm.ix()].staff.len() as u32;
    let short = def.staff.saturating_sub(have);
    let n = crafts.len() as u32;
    let f = &mut w.firms[firm.ix()];
    f.wanted.clear();
    for (i, s) in crafts.iter().enumerate() {
        let k = short / n + if (i as u32) < short % n { 1 } else { 0 };
        if k > 0 { f.wanted.push((*s, k as u16)); }
        f.set_wage(*s, wages[i]);
    }
}

/// What the treasury grants an agency a day: its `budget` where that is set; where it is 0 and the agency has
/// staff, its payroll - what its engaged hands earn a day at their terms, and each hand it still lacks at its wage
/// (or the going wage for its crafts) for a customary day's hours, five days in seven. Bounded by its staff.
pub fn allotment(w: &World, firm: FirmId, def: &AgencyDef) -> f32 {
    if def.budget > 0.0 { return def.budget; }
    if def.staff == 0 { return 0.0; }
    let Some(f) = w.firms.get(firm.ix()) else { return 0.0 };
    let mut pay = 0.0;
    for p in &f.staff {
        for j in w.persons[p.ix()].jobs.iter().filter(|j| j.firm == firm) { pay += j.wage * j.terms.hours_per_week() / DAYS_PER_WEEK as f32; }
    }
    let lacking = def.staff.saturating_sub(f.staff.len() as u32);
    if lacking > 0 {
        let wage = if def.wage > 0.0 { def.wage } else {
            let crafts = crafts_for(w, def);
            let going = w.stats.median_wage.max(w.codex.base_wage);
            let ws: Vec<f32> = crafts.iter().map(|s| w.stats.wage.get(s.ix()).copied().filter(|x| *x > 0.0).unwrap_or(going)).collect();
            if ws.is_empty() { going } else { ws.iter().sum::<f32>() / ws.len() as f32 }
        };
        let (a, b) = w.work_hours();
        pay += lacking as f32 * wage * (b - a - 1.0).max(1.0) * 5.0 / DAYS_PER_WEEK as f32;
    }
    pay
}

/// An agency that enforces works from its jurisdiction's watch-house, one that keeps registers or inspects from
/// its hall, where the jurisdiction owns one.
pub(super) fn seat(w: &mut World, firm: FirmId, jur: JurId, def: &AgencyDef) {
    let want = if def.tasks.iter().any(|t| matches!(t, Task::Enforce { .. })) { Some(w.codex.landmarks.watch_house) } else if def.tasks.iter().any(|t| matches!(t, Task::Clerk | Task::Inspect)) { Some(w.codex.landmarks.hall) } else { None };
    let Some(kind) = want else { return };
    let site = w.polity.jurisdictions.get(jur.ix()).and_then(|j| j.holdings.buildings.iter().copied().find(|b| w.buildings[b.ix()].standing && w.buildings[b.ix()].kind == kind));
    if let Some(b) = site { crate::economy::take_site(w, firm, b); }
}

/// The buildings of a jurisdiction and those under it: what "the public buildings of the jurisdiction" are.
fn public_buildings(w: &World, jur: JurId) -> Vec<BuildingId> {
    w.polity.jurisdictions.iter().filter(|j| w.polity.within(j.id, jur)).flat_map(|j| j.holdings.buildings.iter().copied()).filter(|b| w.buildings[b.ix()].standing).collect()
}

/// Is this work one an agency keeps up (an upkeep task naming its type, or naming none, over its jurisdiction)?
pub(super) fn keeps(w: &World, a: &Agency, b: BuildingId) -> bool {
    let Some(bd) = w.buildings.get(b.ix()) else { return false };
    let Owner::State(j) = bd.owner else { return false };
    if !w.polity.within(j, a.jur) { return false; }
    a.def.tasks.iter().any(|t| match t { Task::Upkeep { works } => works.is_empty() || works.iter().any(|n| w.codex.building_named(n) == Some(bd.kind)), _ => false })
}

/// The agency that keeps a work up, if any does.
pub(super) fn keeper_agency(w: &World, b: BuildingId) -> Option<FirmId> {
    w.polity.agencies.iter().filter(|a| !a.dissolved && w.firms.get(a.firm.ix()).is_some_and(|f| f.open)).find(|a| keeps(w, a, b)).map(|a| a.firm)
}

/// Morning: each agency sets about its tasks. Bounded by the agencies and what their tasks reach.
pub(super) fn morning(w: &mut World) {
    for i in 0..w.polity.agencies.len() {
        let a = w.polity.agencies[i].clone();
        if a.dissolved || !w.firms.get(a.firm.ix()).is_some_and(|f| f.open) { continue; }
        keep_seat(w, &a);
        for t in &a.def.tasks {
            match t {
                Task::Upkeep { .. } => upkeep(w, &a),
                Task::Operate { recipes, .. } => operate(w, &a, recipes),
                Task::Build { building, count, where_ } => build(w, &a, building, *count, where_),
                Task::Stock { good, target, max_price } => stock(w, &a, good, *target, max_price),
                Task::Distribute { good, quantity, who } => distribute(w, &a, good, quantity, who),
                Task::Bank { pays } => {
                    let f = &mut w.firms[a.firm.ix()];
                    if f.bank.is_none() { f.bank = Some(Bank { deposits: Vec::new(), pays: *pays, charges: (*pays * 2.0).max(0.0005) }); } else if let Some(b) = f.bank.as_mut() { b.pays = *pays; }
                }
                _ => {}
            }
        }
    }
}

/// Keep up the public premises it works from, as any occupier keeps the roof over its work: from what its till
/// holds beyond a day's wages of its hands (its grant runs to a little over its payroll), so that its seat does not
/// wear away under it and leave its hands nowhere to work. Bounded by its sites.
fn keep_seat(w: &mut World, a: &Agency) {
    let f = &w.firms[a.firm.ix()];
    let pay: f32 = f.staff.iter().flat_map(|p| w.persons[p.ix()].jobs.iter().filter(|j| j.firm == a.firm)).map(|j| j.wage * j.terms.hours_per_week() / DAYS_PER_WEEK as f32).sum();
    for b in f.sites.clone() {
        if !matches!(w.buildings[b.ix()].owner, Owner::State(_)) || w.buildings[b.ix()].condition >= 0.98 { continue; }
        let spare = w.purse(Owner::Firm(a.firm)) - pay;
        if spare <= 0.0 { break; }
        let spent = crate::housing::commission_upkeep(w, Owner::Firm(a.firm), b, spare);
        w.firms[a.firm.ix()].today.upkeep += spent.min(spare);
    }
}

/// Keep up the works it is charged with, the most worn first, as far as its till goes.
fn upkeep(w: &mut World, a: &Agency) {
    let mut works: Vec<(f32, BuildingId)> = public_buildings(w, a.jur).into_iter().filter(|b| keeps(w, a, *b) && w.buildings[b.ix()].condition < 0.98).map(|b| (w.buildings[b.ix()].condition, b)).collect();
    works.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
    for (_, b) in works {
        let till = w.purse(Owner::Firm(a.firm));
        if till <= 0.0 { break; }
        let spent = crate::housing::commission_upkeep(w, Owner::Firm(a.firm), b, till);
        if let Some(e) = w.public.funds.iter_mut().find(|(x, _)| *x == b) { e.1 = (e.1 - spent).max(0.0); }
        w.firms[a.firm.ix()].today.upkeep += spent.min(till);
    }
}

/// Run the recipes it is charged with: at premises of its own of the right kind, else the jurisdiction's, else a
/// unit leased where one stands empty, else a building of its own put up on the jurisdiction's land.
fn operate(w: &mut World, a: &Agency, recipes: &[String]) {
    for name in recipes {
        let Some(r) = w.codex.recipe_named(name) else { continue };
        if !w.codex.recipe_known(r) || w.firms[a.firm.ix()].runs(r) { continue; }
        let kind = w.codex.recipe(r).building;
        let mine = w.firms[a.firm.ix()].sites.iter().copied().find(|b| w.buildings[b.ix()].kind == kind && w.buildings[b.ix()].standing);
        let site = mine.or_else(|| public_buildings(w, a.jur).into_iter().find(|b| w.buildings[b.ix()].kind == kind && w.buildings[b.ix()].firms.is_empty()));
        let site = match site {
            Some(b) => { crate::economy::take_site(w, a.firm, b); Some(b) }
            None => {
                // A station to lease in someone else's building of that kind, standing empty.
                let unit = w.units.iter().find(|u| u.tenure == Tenure::Vacant && w.buildings[u.building.ix()].standing && w.buildings[u.building.ix()].kind == kind && !matches!(u.kind, UnitKind::Dwelling | UnitKind::Room)).map(|u| (u.id, u.ask));
                match unit {
                    Some((u, ask)) if crate::housing::lease(w, u, a.firm, ask) => Some(w.units[u.ix()].building),
                    _ => { build_kind(w, a, kind, &String::new()); None }
                }
            }
        };
        let Some(site) = site else { continue };
        let stations = w.buildings[site.ix()].units.len().max(1) as u16;
        let _ = crate::economy::add_line(w, a.firm, r, site, stations);
    }
}

/// Put up a building of a kind on the jurisdiction's own empty land matching `where_` (or bought for it), paid from
/// the agency's till. At most one site at a time per agency.
fn build_kind(w: &mut World, a: &Agency, kind: BuildingTypeId, where_: &str) -> bool {
    if w.housing.sites.iter().any(|s| s.payer == Owner::Firm(a.firm)) { return false; }
    let t = w.codex.building(kind).clone();
    let fits = |w: &World, p: ParcelId| { let pc = &w.parcels[p.ix()]; pc.building.is_none() && pc.rect.w >= t.min_size.0 as i32 && pc.rect.h >= t.min_size.1 as i32 && !w.housing.sites.iter().any(|s| s.parcel == p) && (where_.trim().is_empty() || scope::parcel_bool(w, where_, p, false)) };
    let own: Option<ParcelId> = w.polity.jurisdictions.iter().filter(|j| w.polity.within(j.id, a.jur)).flat_map(|j| j.holdings.parcels.iter().copied()).find(|p| fits(w, *p));
    let owner_jur = own.map(|p| match w.parcels[p.ix()].owner { Owner::State(j) => j, _ => a.jur }).unwrap_or(a.jur);
    let parcel = match own {
        Some(p) => p,
        None => {
            let Some(p) = w.housing.for_sale.iter().copied().find(|p| fits(w, *p)) else { return false };
            let price = w.parcels[p.ix()].ext.ask.unwrap_or(0.0);
            let seller = w.parcels[p.ix()].owner;
            if w.purse(Owner::Firm(a.firm)) < price + 1.0 { return false; }
            w.transfer(Owner::Firm(a.firm), seller, price);
            if !crate::housing::convey(w, p, Owner::State(a.jur), 0.0) { return false; }
            p
        }
    };
    let name = format!("the {} of {}", t.name, w.polity.jur_name(a.jur));
    crate::housing::build_for(w, Owner::State(owner_jur), Owner::Firm(a.firm), parcel, kind, 1, &name).is_ok()
}

fn build(w: &mut World, a: &Agency, building: &str, count: u32, where_: &str) {
    let kind = if building.trim().is_empty() { Some(w.codex.landmarks.house) } else { w.codex.building_named(building) };
    let Some(kind) = kind else { return };
    if !w.codex.building_known(kind) { return; }
    let have = public_buildings(w, a.jur).into_iter().filter(|b| w.buildings[b.ix()].kind == kind).count() as u32
        + w.housing.sites.iter().filter(|s| s.kind == kind && s.payer == Owner::Firm(a.firm)).count() as u32;
    if have < count { build_kind(w, a, kind, where_); }
}

fn stock(w: &mut World, a: &Agency, good: &str, target: f32, max_price: &str) {
    let Some(g) = w.codex.good_named(good) else { return };
    let have = w.firms[a.firm.ix()].has(g);
    if have >= target { return; }
    let going = crate::economy::market_price(w, g).max(w.codex.good(g).base_price);
    let max = if max_price.trim().is_empty() { going * 3.0 } else { scope::town_num(w, max_price, None, going * 3.0) };
    let afford = (w.purse(Owner::Firm(a.firm)) / max.max(1e-3)).min(target - have);
    if afford <= 0.0 { return; }
    let (_, paid) = crate::economy::procure(w, Owner::Firm(a.firm), g, afford, max, Some(a.firm));
    w.firms[a.firm.ix()].today.input_cost += paid;
}

/// Hand out a good from its stock to each person the mandate names, as much as the mandate says, while it lasts.
/// Walks the people once a day for each such task.
fn distribute(w: &mut World, a: &Agency, good: &str, quantity: &str, who: &str) {
    let Some(g) = w.codex.good_named(good) else { return };
    if w.firms[a.firm.ix()].has(g) <= 0.0 { return; }
    for p in scope::select_people(w, who) {
        let q = scope::person_num(w, quantity, p, 1.0);
        if q <= 0.0 { continue; }
        let took = crate::economy::take_firm_stock(w, a.firm, g, q);
        if took <= 0.0 { break; }
        let h = w.persons[p.ix()].household;
        crate::economy::give_stock(w, h, g, took);
    }
}

/// The terms on which an agency charged with lending would lend to this borrower: (the agency, its daily rate, the
/// most it would lend), from the first agency whose `lend` task names them (its `who`, read of the household's
/// head; a firm, of its manager). For `economy::loan_offer` to set beside what other lenders offer.
pub fn agency_loan_terms(w: &World, borrower: Owner) -> Option<(FirmId, f32, f32)> {
    let person = w.answerable(borrower)?;
    for a in w.polity.agencies.iter().filter(|a| !a.dissolved) {
        if !w.firms.get(a.firm.ix()).is_some_and(|f| f.open) { continue; }
        for t in &a.def.tasks {
            if let Task::Lend { rate, who, limit } = t {
                if !scope::person_bool(w, who, person, false) { continue; }
                let cap = if limit.trim().is_empty() { w.purse(Owner::Firm(a.firm)) } else { scope::person_num(w, limit, person, 0.0) };
                // A central bank lends at the rate its governor sets.
                let rate = super::monetary::policy_rate(w, a.firm).unwrap_or(*rate);
                if cap > 0.0 { return Some((a.firm, rate, cap.min(w.purse(Owner::Firm(a.firm))))); }
            }
        }
    }
    None
}
