//! Changes of ownership ordered by statute. An owner who stands to lose
//! decides for themselves whether to give the thing up (`decide::would_break`);
//! if they refuse, the seizure happens only if some enforcer of the
//! jurisdiction is willing to carry it out.
//!
//! Land moves through `housing::convey` (price 0; compensation from the
//! treasury through `treasury_pay`); firms through `economy::set_owners`.
use super::ctx::*;
use super::*;
use crate::{decide, economy, enforce, housing, scope};

fn landless(w: &World) -> Vec<HouseholdId> {
    w.households.iter().filter(|h| !w.adults_of(h.id).is_empty() && h.holdings.parcels.is_empty()).map(|h| h.id).collect()
}

/// The household living in a building (the first dwelling unit with someone in it).
fn resident_of(w: &World, b: BuildingId) -> Option<HouseholdId> {
    w.buildings.get(b.ix())?.units.iter().find_map(|u| housing::occupant(w, *u)).filter(|h| !w.adults_of(*h).is_empty())
}

/// What a parcel and what stands on it are worth.
pub(crate) fn parcel_value(w: &World, p: ParcelId) -> f32 {
    let Some(pc) = w.parcels.get(p.ix()) else { return 0.0 };
    pc.land_value.max(0.0) + pc.building.and_then(|b| w.buildings.get(b.ix())).map(|b| b.value.max(0.0)).unwrap_or(0.0)
}

/// What a firm is worth to its owners: its till, its stock at going prices, its land and buildings.
pub(crate) fn firm_value(w: &World, f: FirmId) -> f32 {
    let Some(firm) = w.firms.get(f.ix()) else { return 0.0 };
    let stock: f32 = firm.stock.iter().enumerate().map(|(g, q)| q.max(0.0) * economy::market_price(w, GoodId(g as u16))).sum();
    firm.cash.max(0.0) + stock + firm.holdings.parcels.iter().map(|p| parcel_value(w, *p)).sum::<f32>()
}

/// Who a parcel would pass to: the new owner and, for an auction, the buyer and the price.
pub(crate) fn land_recipient(w: &World, jur: JurId, parcel: ParcelId, to: &Recipient, people: &[PersonId], turn: &mut usize) -> Option<(Owner, Option<(HouseholdId, f32)>)> {
    let pc = w.parcels.get(parcel.ix())?;
    let firm = pc.building.and_then(|b| w.buildings.get(b.ix())).and_then(|b| b.firms.first().copied());
    let resident = pc.building.and_then(|b| resident_of(w, b));
    let value = parcel_value(w, parcel);
    match to {
        Recipient::State => Some((Owner::State(jur), None)),
        Recipient::Person { id } => w.persons.get(id.ix()).filter(|p| p.present).map(|p| (Owner::Household(p.household), None)),
        Recipient::Occupants => match (firm, resident) {
            (_, Some(h)) => Some((Owner::Household(h), None)),
            (Some(f), None) => Some((Owner::Firm(f), None)),
            _ => None,
        },
        Recipient::Landless => {
            let poor = landless(w);
            let workers = |f: FirmId| w.firms.get(f.ix()).map(|x| x.staff.clone()).unwrap_or_default();
            let pick = resident.filter(|h| poor.contains(h))
                .or_else(|| firm.and_then(|f| poor.iter().copied().find(|h| w.households[h.ix()].members.iter().any(|m| workers(f).contains(m)))))
                .or_else(|| poor.iter().copied().min_by(|a, b| w.households[a.ix()].money.partial_cmp(&w.households[b.ix()].money).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(b))));
            pick.map(|h| (Owner::Household(h), None))
        }
        Recipient::Auction => {
            let best = w.households.iter().filter(|h| pc.owner != Owner::Household(h.id) && h.money > value * 0.5 && !w.adults_of(h.id).is_empty())
                .max_by(|a, b| a.money.partial_cmp(&b.money).unwrap_or(std::cmp::Ordering::Equal).then(b.id.cmp(&a.id)))?;
            let price = (best.money * 0.8).min(value * 1.1);
            Some((Owner::Household(best.id), Some((best.id, price))))
        }
        Recipient::People(_) => {
            if people.is_empty() { return None; }
            let p = people[*turn % people.len()];
            *turn += 1;
            Some((Owner::Household(w.person(p).household), None))
        }
    }
}

/// Who a firm would pass to: the new kind and shares, and for an auction the buyer and the price.
fn firm_recipient(w: &World, jur: JurId, f: FirmId, to: &Recipient, people: &[PersonId], turn: &mut usize) -> Option<(FirmKind, Vec<(Owner, f32)>, Option<(HouseholdId, f32)>)> {
    let firm = w.firms.get(f.ix())?;
    let value = firm_value(w, f);
    match to {
        Recipient::State => Some((FirmKind::Agency(jur), Vec::new(), None)),
        Recipient::Occupants => Some((FirmKind::Coop, Vec::new(), None)),
        Recipient::Person { id } => w.persons.get(id.ix()).filter(|p| p.present).map(|p| (FirmKind::Private, vec![(Owner::Household(p.household), 1.0)], None)),
        Recipient::Landless => {
            let poor = landless(w);
            let pick = poor.iter().copied().find(|h| w.households[h.ix()].members.iter().any(|m| firm.staff.contains(m)))
                .or_else(|| poor.iter().copied().min_by(|a, b| w.households[a.ix()].money.partial_cmp(&w.households[b.ix()].money).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(b))));
            pick.map(|h| (FirmKind::Private, vec![(Owner::Household(h), 1.0)], None))
        }
        Recipient::Auction => {
            let best = w.households.iter().filter(|h| firm.share_of(Owner::Household(h.id)) <= 0.0 && h.money > value * 0.5 && !w.adults_of(h.id).is_empty())
                .max_by(|a, b| a.money.partial_cmp(&b.money).unwrap_or(std::cmp::Ordering::Equal).then(b.id.cmp(&a.id)))?;
            let price = (best.money * 0.8).min(value * 1.1);
            Some((FirmKind::Private, vec![(Owner::Household(best.id), 1.0)], Some((best.id, price))))
        }
        Recipient::People(_) => {
            if people.is_empty() { return None; }
            let p = people[*turn % people.len()];
            *turn += 1;
            Some((FirmKind::Private, vec![(Owner::Household(w.person(p).household), 1.0)], None))
        }
    }
}

/// Would this enforcer carry out a seizure against this owner?
fn willing(w: &mut World, enforcer: PersonId, owner: PersonId, sid: StatuteId, loss: f32) -> bool {
    let commanded = enforce::squad_of(w, enforcer).is_some_and(|s| !w.polity.squads[s.ix()].def.commander.trim().is_empty());
    let dereliction = decide::daily_scale(w, enforcer) * 3.0;
    decide::would_enforce(w, enforcer, owner, sid, 0.0, if commanded { 0.5 } else { 0.1 }, dereliction, loss)
}

/// An owner who loses `loss` by an order decides whether to give way; if not, an enforcer must be found to make
/// them. True if the thing is to be taken.
fn yields(w: &mut World, sid: StatuteId, jur: JurId, head: PersonId, loss: f32, name: &str, title: &str) -> bool {
    let enforcers = enforce::enforcers_of(w, jur);
    let p_detect = if enforcers.is_empty() { 0.0 } else { (0.3 + 0.2 * enforcers.len() as f32).min(0.95) };
    let penalty = Sanction { jail_days: 3.0, ..Default::default() };
    let cost = decide::sanction_cost(w, head, &penalty, 0.0);
    if !decide::would_break(w, head, sid, loss, p_detect, cost) { return true; }
    if let Some(s) = w.statute_mut(sid) { s.stats.offences += 1; s.stats.today_offences += 1; }
    crate::life::broke(w, head, sid);
    let own = w.person(head).household;
    let mut taker = None;
    for e in enforcers.iter().copied() {
        if e == head || w.person(e).household == own { continue; }
        if willing(w, e, head, sid, loss) { taker = Some(e); break; }
    }
    match taker {
        None => {
            if let Some(s) = w.statute_mut(sid) { s.stats.ignored += enforcers.len() as u32; }
            let why = if enforcers.is_empty() { "There is no one to make me give it up." } else { "None of the watch would lay a hand on it." };
            w.note(head, "law", format!("They say {name} is no longer mine under \"{title}\". {why}"));
            false
        }
        Some(e) => {
            w.note(head, "crime", format!("Refused to hand over {name}. The watch took it anyway."));
            enforce::punish(w, head, sid, &penalty, 0.0, &format!("refusing to give up {name}"), Some(e));
            true
        }
    }
}

/// See `law::execute_transfer`.
pub fn execute_transfer(w: &mut World, sid: StatuteId, what: Holding, select: &str, to: &Recipient, compensation: f32, subject: Option<PersonId>) -> TransferOutcome {
    let mut out = TransferOutcome::default();
    let Some((jur, title)) = w.statute(sid).map(|s| (s.jur, s.title.clone())) else { return out };
    let people = match to {
        Recipient::People(sel) => events::select(w, jur, sel, subject),
        _ => Vec::new(),
    };
    let compensation = if compensation.is_finite() { compensation.clamp(0.0, 2.0) } else { 0.0 };
    let mut turn = 0usize;
    match what {
        Holding::Land => {
            let picked: Vec<ParcelId> = w.parcels.iter().filter(|p| within(w, p.jur, jur) && scope::parcel_bool(w, select, p.id, false)).map(|p| p.id).collect();
            out.matched = picked.len() as u32;
            for parcel in picked {
                let Some((new, sale)) = land_recipient(w, jur, parcel, to, &people, &mut turn) else { continue };
                let old = w.parcels[parcel.ix()].owner;
                if new == old { continue; }
                let value = parcel_value(w, parcel);
                let name = w.parcels[parcel.ix()].building.map(|b| w.buildings[b.ix()].name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("the plot at {},{}", w.parcels[parcel.ix()].rect.x, w.parcels[parcel.ix()].rect.y));
                if !matches!(old, Owner::State(_) | Owner::None) {
                    let comp = (value * compensation).min(w.purse(Owner::State(jur)).max(0.0));
                    let loss = value - comp;
                    let head = match old { Owner::Household(h) => w.head_of(h), Owner::Firm(f) => firm_person(w, f), _ => None };
                    if let (Some(head), true) = (head, loss > 0.5) {
                        if !yields(w, sid, jur, head, loss, &name, &title) { out.resisted += 1; continue; }
                    }
                    let paid = super::treasury_pay(w, jur, old, comp, Some(sid));
                    if let Owner::Household(oh) = old {
                        let adults = w.adults_of(oh);
                        for m in &adults {
                            fiscal::record_impact(w, *m, sid, -(value - paid) / adults.len().max(1) as f32);
                            let line = if paid >= value * 0.95 { format!("The state bought {name} from us for {} coins under \"{title}\".", coins(paid)) }
                                else if paid > 0.0 { format!("{name} was taken from us under \"{title}\" for only {} coins.", coins(paid)) }
                                else { format!("{name} was taken from us under \"{title}\".") };
                            w.note(*m, "law", line);
                        }
                    }
                }
                if let Some((buyer, price)) = sale {
                    let got = super::treasury_collect(w, jur, Owner::Household(buyer), price, Some(sid));
                    if got + 1e-3 < price { continue; }
                }
                if !housing::convey(w, parcel, new, 0.0) { continue; }
                out.moved.push((parcel, new));
                if let Owner::Household(h) = new {
                    let adults = w.adults_of(h);
                    let cost = sale.map(|(_, p)| p).unwrap_or(0.0);
                    for m in &adults {
                        fiscal::record_impact(w, *m, sid, (value - cost) / adults.len().max(1) as f32);
                        w.note(*m, "law", format!("{name} is ours now, under \"{title}\"."));
                    }
                }
                if let (Owner::Firm(f), Recipient::Occupants) = (new, to) {
                    // Land given to the firm that works it goes with the firm to those who work there.
                    if w.firms[f.ix()].kind == FirmKind::Private { economy::set_owners(w, f, FirmKind::Coop, Vec::new()); }
                }
            }
        }
        Holding::Firm => {
            let picked: Vec<FirmId> = w.firms.iter().filter(|f| f.open && binds_at(w, jur, firm_place(w, f.id)) && scope::firm_bool(w, select, f.id, false)).map(|f| f.id).collect();
            out.matched = picked.len() as u32;
            for firm in picked {
                let Some((kind, shares, sale)) = firm_recipient(w, jur, firm, to, &people, &mut turn) else { continue };
                let (old_kind, old_shares, name) = { let f = &w.firms[firm.ix()]; (f.kind, f.shares.clone(), f.name.clone()) };
                if old_kind == kind && old_shares == shares { continue; }
                let value = firm_value(w, firm);
                if !old_kind.jur().is_some() {
                    let comp = (value * compensation).min(w.purse(Owner::State(jur)).max(0.0));
                    let loss = value - comp;
                    let principal = w.firms[firm.ix()].principal();
                    let head = match principal { Owner::Household(h) => w.head_of(h), _ => firm_person(w, firm) };
                    if let (Some(head), true) = (head, loss > 0.5) {
                        if !yields(w, sid, jur, head, loss, &name, &title) { out.resisted += 1; continue; }
                    }
                    for (o, share) in &old_shares {
                        let paid = super::treasury_pay(w, jur, *o, comp * share, Some(sid));
                        if let Owner::Household(h) = o {
                            let adults = w.adults_of(*h);
                            for m in &adults { fiscal::record_impact(w, *m, sid, -(value * share - paid) / adults.len().max(1) as f32); }
                        }
                    }
                }
                if let Some((buyer, price)) = sale {
                    let got = super::treasury_collect(w, jur, Owner::Household(buyer), price, Some(sid));
                    if got + 1e-3 < price { continue; }
                }
                economy::set_owners(w, firm, kind, shares.clone());
                // Taken by the state, it carries on as an agency: its lines, its hands, its payroll funded.
                if let FirmKind::Agency(j) = kind { let def = crate::public::mandate_of(w, firm); crate::public::adopt_firm(w, j, firm, &def, Some(sid)); }
                let new = match (kind, shares.first()) { (FirmKind::Agency(j), _) => Owner::State(j), (_, Some((o, _))) => *o, _ => Owner::Firm(firm) };
                out.firms_moved.push((firm, new));
                if let Owner::Household(h) = new {
                    for m in w.adults_of(h) { w.note(m, "law", format!("{name} is ours now, under \"{title}\".")); }
                }
            }
        }
    }
    let dest = match to {
        Recipient::State => "the state",
        Recipient::Person { .. } => "a new owner",
        Recipient::Occupants => "their occupants",
        Recipient::Auction => "the highest bidders",
        Recipient::Landless => "the landless",
        Recipient::People(_) => "new owners",
    };
    let moved = out.moved.len() + out.firms_moved.len();
    let tail = match out.resisted {
        0 => String::new(),
        1 => "; 1 owner refused and could not be made to give way".to_string(),
        n => format!("; {n} owners refused and could not be made to give way"),
    };
    let things = if what == Holding::Firm { if moved == 1 { "firm" } else { "firms" } } else if moved == 1 { "property" } else { "properties" };
    if out.matched == 0 {
        w.chronicle_about("law", format!("\"{title}\": nothing matched, so nothing changed hands."), Vec::new(), Some(sid));
    } else {
        w.chronicle_about("law", format!("\"{title}\": {moved} {things} passed to {dest}{tail}."), Vec::new(), Some(sid));
    }
    out
}
