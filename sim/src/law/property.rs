//! Changes of ownership ordered by statute. An owner who stands to lose
//! decides for themselves whether to give the property up
//! (`decide::would_break`); if they refuse, the seizure happens only if some
//! enforcer of the jurisdiction is willing to carry it out.
use super::ctx::*;
use super::*;
use crate::decide;
use crate::economy;
use crate::enforce;
use crate::scope;

/// What a property clause did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TransferOutcome {
    /// Properties the selection matched.
    pub matched: u32,
    /// Properties that changed hands, and to whom.
    pub moved: Vec<(PlaceId, Owner)>,
    /// Owners who refused and could not be made to give way.
    pub resisted: u32,
}

/// Make `owner` the owner of `place`. The economy does the work (the firm in
/// it, its manager, any tenancy); if it has not, the bare title is changed here.
pub(crate) fn assign(w: &mut World, place: PlaceId, owner: Owner) {
    economy::set_owner(w, place, owner);
    if w.place(place).owner == owner { return; }
    let resident = w.households.iter().find(|h| h.home == Some(place)).map(|h| h.id);
    let median_rent = w.stats.median_rent;
    let pl = w.place_mut(place);
    pl.owner = owner;
    if pl.kind == PlaceKind::Home {
        match resident {
            Some(h) if owner != Owner::Household(h) => {
                pl.tenant = Some(h);
                if pl.rent <= 0.0 { pl.rent = median_rent; }
            }
            _ => pl.tenant = None,
        }
    }
    if let Some(f) = pl.firm {
        if let Some(firm) = w.firms.get_mut(f.ix()) {
            if !firm.kind.is_org() { firm.owner = owner; }
        }
    }
}

fn landless(w: &World) -> Vec<HouseholdId> {
    w.households.iter().filter(|h| !w.adults_of(h.id).is_empty() && !w.places.iter().any(|pl| pl.owner == Owner::Household(h.id))).map(|h| h.id).collect()
}

/// Who a property would pass to: the new owner and, for an auction, the buyer and the price.
pub(crate) fn recipient(w: &World, jur: JurId, place: PlaceId, to: &Recipient, people: &[PersonId], turn: &mut usize) -> Option<(Owner, Option<(HouseholdId, f32)>)> {
    let pl = w.place(place);
    let firm = pl.firm.and_then(|f| w.firms.get(f.ix()));
    let resident = w.households.iter().find(|h| h.home == Some(place) && !w.adults_of(h.id).is_empty()).map(|h| h.id);
    match to {
        Recipient::State => Some((Owner::State(jur), None)),
        Recipient::Person { id } => w.persons.get(id.ix()).filter(|p| p.present).map(|p| (Owner::Household(p.household), None)),
        Recipient::Occupants => match firm {
            Some(f) if !f.kind.is_org() => Some((Owner::Coop(f.id), None)),
            _ => resident.map(|h| (Owner::Household(h), None)),
        },
        Recipient::Landless => {
            let poor = landless(w);
            let pick = resident.filter(|h| poor.contains(h))
                .or_else(|| firm.and_then(|f| poor.iter().copied().find(|h| w.household(*h).members.iter().any(|m| f.workers.contains(m)))))
                .or_else(|| poor.iter().copied().min_by(|a, b| w.household(*a).money.partial_cmp(&w.household(*b).money).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(b))));
            pick.map(|h| (Owner::Household(h), None))
        }
        Recipient::Auction => {
            let best = w.households.iter().filter(|h| pl.owner != Owner::Household(h.id) && h.money > pl.value * 0.5 && !w.adults_of(h.id).is_empty())
                .max_by(|a, b| a.money.partial_cmp(&b.money).unwrap_or(std::cmp::Ordering::Equal).then(b.id.cmp(&a.id)))?;
            let price = (best.money * 0.8).min(pl.value * 1.1);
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

/// Would this enforcer carry out a seizure against this owner?
fn willing(w: &mut World, enforcer: PersonId, owner: PersonId, sid: StatuteId, loss: f32) -> bool {
    let firm = w.person(enforcer).job.as_ref().map(|j| j.firm);
    let commanded = w.polity.units.iter().any(|u| !u.disbanded && Some(u.firm) == firm && !u.def.commander.trim().is_empty());
    let dereliction = decide::daily_scale(w, enforcer) * 3.0;
    decide::would_enforce(w, enforcer, owner, sid, 0.0, if commanded { 0.5 } else { 0.1 }, dereliction, loss)
}

/// Carry out a change of ownership under statute `sid`: every building in the
/// statute's jurisdiction matching `select` (place scope) passes to `to`,
/// with `compensation` (a fraction of its value) paid to a private owner from
/// the treasury as far as the treasury can.
pub fn execute_transfer(w: &mut World, sid: StatuteId, select: &str, to: &Recipient, compensation: f32, subject: Option<PersonId>) -> TransferOutcome {
    let mut out = TransferOutcome::default();
    let Some((jur, title)) = w.statute(sid).map(|s| (s.jur, s.title.clone())) else { return out };
    let picked: Vec<PlaceId> = w.places.iter().filter(|pl| !pl.kind.outdoor() && within(w, pl.ward, jur) && scope::place_bool(w, select, pl.id, false)).map(|pl| pl.id).collect();
    out.matched = picked.len() as u32;
    if picked.is_empty() {
        w.chronicle_about("law", format!("\"{title}\": no property matched, so nothing changed hands."), Vec::new(), Some(sid));
        return out;
    }
    let people = match to {
        Recipient::People(sel) => events::select(w, jur, sel, subject),
        _ => Vec::new(),
    };
    let mut turn = 0usize;
    let compensation = compensation.clamp(0.0, 2.0);
    for place in picked {
        let Some((new, sale)) = recipient(w, jur, place, to, &people, &mut turn) else { continue };
        let (old, value, name) = { let pl = w.place(place); (pl.owner, pl.value, pl.name.clone()) };
        if new == old { continue; }
        if let Owner::Household(oh) = old {
            let comp = (value * compensation).min(w.polity.jur(jur).treasury.max(0.0));
            let loss = value - comp;
            if let (Some(head), true) = (w.head_of(oh), loss > 0.5) {
                let enforcers = enforce::enforcers_of(w, jur);
                let p_detect = if enforcers.is_empty() { 0.0 } else { (0.3 + 0.2 * enforcers.len() as f32).min(0.95) };
                let penalty = Sanction { jail_days: 3.0, ..Default::default() };
                let cost = decide::sanction_cost(w, head, &penalty, 0.0);
                if decide::would_break(w, head, sid, loss, p_detect, cost) {
                    if let Some(s) = w.statute_mut(sid) { s.stats.offences += 1; }
                    let mut taker = None;
                    for e in enforcers.iter().copied() {
                        if e == head || w.person(e).household == oh { continue; }
                        if willing(w, e, head, sid, loss) { taker = Some(e); break; }
                    }
                    match taker {
                        None => {
                            out.resisted += 1;
                            if let Some(s) = w.statute_mut(sid) { s.stats.ignored += enforcers.len() as u32; }
                            let why = if enforcers.is_empty() { "There is no one to make me give it up." } else { "None of the watch would lay a hand on it." };
                            w.note(head, "law", format!("They say {name} is no longer mine under \"{title}\". {why}"));
                            continue;
                        }
                        Some(e) => {
                            w.note(head, "crime", format!("Refused to hand over {name}. The watch took it anyway."));
                            enforce::punish(w, head, sid, &penalty, 0.0, &format!("refusing to give up {name}"), Some(e));
                        }
                    }
                }
            }
            let paid = treasury_pay(w, jur, comp, Some(sid));
            w.household_mut(oh).money += paid;
            let adults = w.adults_of(oh);
            for m in &adults {
                fiscal::record_impact(w, *m, sid, -(value - paid) / adults.len().max(1) as f32);
                let line = if paid >= value * 0.95 { format!("The state bought {name} from us for {} coins under \"{title}\".", coins(paid)) }
                    else if paid > 0.0 { format!("{name} was taken from us under \"{title}\" for only {} coins.", coins(paid)) }
                    else { format!("{name} was taken from us under \"{title}\".") };
                w.note(*m, "law", line);
            }
        }
        if let Some((buyer, price)) = sale {
            let price = price.min(w.household(buyer).money.max(0.0));
            w.household_mut(buyer).money -= price;
            treasury_collect(w, jur, price, Some(sid));
        }
        assign(w, place, new);
        out.moved.push((place, new));
        match new {
            Owner::Household(h) => {
                let adults = w.adults_of(h);
                let cost = sale.map(|(_, p)| p).unwrap_or(0.0);
                for m in &adults {
                    fiscal::record_impact(w, *m, sid, (value - cost) / adults.len().max(1) as f32);
                    w.note(*m, "law", format!("{name} is ours now, under \"{title}\"."));
                }
            }
            Owner::Coop(f) => {
                let workers = w.firms.get(f.ix()).map(|x| x.workers.clone()).unwrap_or_default();
                for m in &workers {
                    fiscal::record_impact(w, *m, sid, value / workers.len().max(1) as f32);
                    w.note(*m, "law", format!("{name} now belongs to those of us who work it."));
                }
            }
            _ => {}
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
    let moved = out.moved.len();
    let tail = match out.resisted {
        0 => String::new(),
        1 => "; 1 owner refused and could not be made to give way".to_string(),
        n => format!("; {n} owners refused and could not be made to give way"),
    };
    w.chronicle_about("law", format!("\"{title}\": {moved} propert{} passed to {dest}{tail}.", if moved == 1 { "y" } else { "ies" }), Vec::new(), Some(sid));
    out
}
