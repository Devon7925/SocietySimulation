//! Changes of ownership, and the founding of public bodies.
use super::housing::resident_of;
use super::labour::leave_job;
use super::*;

/// Change who owns a place, fixing up the firm in it (ownership, manager,
/// pay) and any tenancy.
///
/// * A home: whoever lives there becomes the new owner's tenant, unless they are the new owner.
/// * A business passing to a household: an adult of that household takes over as owner-manager; the old boss, if kept, becomes a paid hand.
/// * A business passing to the state or to its workers (`Owner::Coop`): nobody is owner any more; the old boss stays on as manager for a wage.
///
/// No coins move here; compensation and purchase prices are the caller's business.
pub fn set_owner(w: &mut World, place: PlaceId, owner: Owner) {
    if place.ix() >= w.places.len() { return; }
    let biz = w.places[place.ix()].firm.filter(|f| f.ix() < w.firms.len() && w.firms[f.ix()].place == place && !w.firms[f.ix()].kind.is_org());
    let owner = match owner {
        Owner::Coop(x) => match biz { Some(f) => Owner::Coop(f), None if x.ix() < w.firms.len() => Owner::Coop(x), None => Owner::None },
        Owner::Household(h) if h.ix() >= w.households.len() => Owner::None,
        Owner::State(j) if j.ix() >= w.polity.jurisdictions.len() => Owner::State(w.polity.town),
        o => o,
    };
    w.places[place.ix()].owner = owner;

    if w.places[place.ix()].kind == PlaceKind::Home {
        let res = resident_of(w, place);
        let going = if w.stats.median_rent > 0.0 { w.stats.median_rent } else { 1.6 };
        let name = res.map(|r| format!("{} House", w.households[r.ix()].name));
        let pl = &mut w.places[place.ix()];
        match res {
            Some(r) if owner != Owner::Household(r) => {
                pl.tenant = Some(r);
                if pl.rent <= 0.0 { pl.rent = going; }
            }
            Some(r) => { pl.tenant = None; w.households[r.ix()].arrears = 0.0; }
            None => pl.tenant = None,
        }
        w.places[place.ix()].name = name.unwrap_or_else(|| "Vacant House".to_string());
    }

    let Some(fid) = biz else { return };
    let today = w.day();
    let old_mgr = w.firms[fid.ix()].manager.filter(|m| w.persons[m.ix()].job.as_ref().map(|j| j.firm == fid).unwrap_or(false));
    let wage = w.firms[fid.ix()].wage_offer.max(w.stats.median_wage).max(1.0);
    {
        let f = &mut w.firms[fid.ix()];
        f.owner = owner;
        if let Owner::State(j) = owner { f.jur = j; }
        f.illicit = None;
        f.econ.cap = None;
        f.open = true;
    }
    let mut boss = None;
    if let Owner::Household(h) = owner {
        boss = old_mgr.filter(|m| w.persons[m.ix()].household == h).or_else(|| {
            let mut cands: Vec<PersonId> = w.adults_of(h).into_iter().filter(|c| {
                let p = w.person(*c);
                p.age_on(today) < 68.0 && p.jailed_until.is_none() && p.job.as_ref().map(|j| j.firm == fid || !j.owner).unwrap_or(true)
            }).collect();
            cands.sort_by(|a, b| w.person(*b).skill.total_cmp(&w.person(*a).skill).then(a.cmp(b)));
            cands.first().copied()
        });
    }
    // Whoever ran the place, or held it as an owner, and is not the new boss is now a paid hand
    // (a manager kept on by the state is paid above the going wage).
    for p in w.firms[fid.ix()].workers.clone() {
        if Some(p) == boss { continue; }
        let ran_it = Some(p) == old_mgr;
        if let Some(j) = w.persons[p.ix()].job.as_mut().filter(|j| j.firm == fid && (j.owner || ran_it)) {
            j.owner = false;
            j.wage = if matches!(owner, Owner::State(_)) && ran_it { wage * 1.25 } else { wage };
        }
    }
    if let Some(b) = boss {
        if !w.persons[b.ix()].job.as_ref().map(|j| j.firm == fid).unwrap_or(false) {
            leave_job(w, b, "");
            w.persons[b.ix()].job = Some(Job { firm: fid, wage: 0.0, role: w.firms[fid.ix()].kind.role(), since_day: today, owner: true });
            if !w.firms[fid.ix()].workers.contains(&b) { w.firms[fid.ix()].workers.push(b); }
        }
        if let Some(j) = w.persons[b.ix()].job.as_mut() { j.owner = true; j.wage = 0.0; }
        w.firms[fid.ix()].manager = Some(b);
    } else {
        // The old manager carries on if there is one; otherwise the next morning's plan finds someone.
        w.firms[fid.ix()].manager = old_mgr;
    }
}

/// Create a public body (watch unit, clerks' office, works crew, academy)
/// paid by `jur`: `capacity` posts at `wage` coins a day, open to applicants
/// at once. It is housed in the fitting public building. Returns its firm.
pub fn found_public_firm(w: &mut World, kind: FirmKind, jur: JurId, name: &str, capacity: u32, wage: f32) -> FirmId {
    let id = FirmId(w.firms.len() as u32);
    let jur = if jur.ix() < w.polity.jurisdictions.len() { jur } else { w.polity.town };
    let seat = match kind {
        FirmKind::Watch => PlaceKind::Watchhouse,
        FirmKind::Academy => PlaceKind::Academy,
        FirmKind::Works => PlaceKind::Plaza,
        _ => PlaceKind::Townhall,
    };
    let place = w.place_of_kind(seat).or_else(|| w.place_of_kind(PlaceKind::Townhall)).unwrap_or(w.map.plaza);
    w.firms.push(Firm {
        id, kind, name: name.to_string(), place, owner: Owner::State(jur), jur, manager: None, workers: Vec::new(), open: true, suspended: false, illicit: None,
        cash: 0.0, stock: 0.0, input: 0.0, price: 0.0, sell_price: 0.0, wage_offer: wage, vacancies: capacity, capacity,
        today: Ledger::default(), yesterday: Ledger::default(), avg_sales: 0.0, avg_profit: 0.0, effort_now: 0.0, econ: Default::default(),
    });
    // The building is marked as the body's seat if it has no occupant yet (a works crew has none).
    if kind != FirmKind::Works {
        if let Some(pl) = w.places.get_mut(place.ix()) { if pl.firm.is_none() { pl.firm = Some(id); } }
    }
    id
}
