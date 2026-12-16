//! Event rules: when something happens, or on a schedule, do things.
//!
//! A scheduled rule fires at its hour from `on_slot`; an event rule fires from
//! `emit`, which other modules call when someone is born, dies, marries, comes
//! of age, is convicted, hired, arrives, is evicted, closes a firm or wins an
//! election, and from `emit_about` for events with no one at their centre. A
//! district's rules choose among, and answer to events befalling, those who
//! live in the district.
use super::ctx::*;
use super::index::{ensure, Ref};
use super::*;
use crate::polity::Actor;
use crate::{economy, enforce, gov, housing, scope};
use std::cmp::Ordering;

/// Event rules never nest deeper than this (an effect that causes an event that fires a rule...).
const MAX_DEPTH: u8 = 3;

/// The slot of the day a scheduled rule fires at.
fn fire_slot(hour: f32) -> u32 { ((hour.clamp(0.0, 23.75) * SLOTS_PER_HOUR as f32).round() as u32).min(SLOTS_PER_DAY - 1) }

/// Is a scheduled rule due at this slot?
fn due_now(w: &World, t: &Trigger) -> bool {
    match t {
        Trigger::Schedule { period, weekday, hour } => fire_slot(*hour) == w.slot_of_day() && match period {
            Period::Once => false,
            Period::Day => true,
            Period::Week => w.weekday() == *weekday % DAYS_PER_WEEK,
            Period::Year => w.day().rem_euclid(DAYS_PER_YEAR as i32) == 0,
        },
        _ => false,
    }
}

/// See `law::on_slot`. Bounded by the scheduled rules in force (a handful); nothing at all when there are none.
pub fn on_slot(w: &mut World) {
    ensure(w);
    if w.law.index.schedules.is_empty() { return; }
    let mut i = 0;
    while i < w.law.index.schedules.len() {
        let r = w.law.index.schedules[i];
        i += 1;
        let due = r.event(w).is_some_and(|e| due_now(w, &e.trigger));
        if due { fire(w, &r, None); }
    }
}

/// See `law::emit_about`.
pub fn emit_about(w: &mut World, event: EventKind, subject: Option<PersonId>) {
    if subject.is_some_and(|s| s.ix() >= w.persons.len()) { return; }
    ensure(w);
    if event == EventKind::Birth { if let Some(s) = subject { status::on_birth(w, s); } }
    let mut i = 0;
    while let Some(r) = w.law.index.on_event(event).get(i).copied() {
        i += 1;
        if let Some(s) = subject { if !super::subject_to(w, s, r.jur) { continue; } }
        fire(w, &r, subject);
    }
}

/// Run one event rule: check its condition, then carry out its effects in order.
pub(crate) fn fire(w: &mut World, r: &Ref, subject: Option<PersonId>) {
    if w.law.depth >= MAX_DEPTH { return; }
    let Some(rule) = r.event(w).cloned() else { return };
    if !is_everyone(&rule.condition) && !scope::town_bool(w, &rule.condition, subject, false) { return; }
    w.law.depth += 1;
    for e in &rule.effects { run_effect(w, r, e, subject); }
    w.law.depth -= 1;
}

/// Resolve a selector against the people now living in `jur`.
pub(crate) fn select(w: &mut World, jur: JurId, sel: &Selector, subject: Option<PersonId>) -> Vec<PersonId> {
    if sel.pick == Pick::Subject {
        return subject.filter(|s| w.persons.get(s.ix()).map(|p| p.present).unwrap_or(false)).into_iter().collect();
    }
    let mut c: Vec<PersonId> = residents(w, jur).into_iter().filter(|p| subject_truth(w, &sel.filter, *p, subject)).collect();
    let n = sel.n.max(1) as usize;
    let mut dice = w.dice(crate::rng::key("law.select"), (jur, subject.map_or(u32::MAX, |s| s.0)));
    match sel.pick {
        Pick::All | Pick::Subject => {}
        Pick::Random => {
            dice.shuffle(&mut c);
            c.truncate(n);
        }
        Pick::Top | Pick::Bottom => {
            let mut scored: Vec<(f32, PersonId)> = c.iter().map(|p| (subject_num(w, &sel.by, *p, subject, 0.0), *p)).collect();
            let top = sel.pick == Pick::Top;
            scored.sort_by(|a, b| {
                let o = a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal);
                (if top { o.reverse() } else { o }).then(a.1.cmp(&b.1))
            });
            c = scored.into_iter().take(n).map(|(_, p)| p).collect();
        }
    }
    c
}

#[derive(Clone, Copy, PartialEq)]
enum Side { Treasury, Person(PersonId) }

fn sides(w: &mut World, r: &Ref, purse: &Purse, subject: Option<PersonId>) -> Vec<Side> {
    match purse {
        Purse::Treasury => vec![Side::Treasury],
        Purse::Subject => subject.filter(|s| w.persons.get(s.ix()).map(|p| p.present).unwrap_or(false)).map(Side::Person).into_iter().collect(),
        Purse::People(sel) => select(w, r.jur, sel, subject).into_iter().map(Side::Person).collect(),
        Purse::Holder { office } => {
            // The player in their own right has no purse; living as a townsperson they have that person's.
            let holder = w.polity.office_by_name(r.jur, office).and_then(|o| w.polity.office(o).holder);
            let person = match holder { Some(Actor::Person(p)) => Some(p), Some(Actor::Player) => w.polity.player.possessing, None => None };
            person.filter(|p| w.persons.get(p.ix()).map(|x| x.present).unwrap_or(false)).map(Side::Person).into_iter().collect()
        }
    }
}

fn pay(w: &mut World, r: &Ref, from: &Purse, to: &Purse, amount: &str, subject: Option<PersonId>) {
    let payers = sides(w, r, from, subject);
    let payees = sides(w, r, to, subject);
    // The amount is reckoned on the payer when the payer is a person, otherwise on the payee.
    let mut pairs: Vec<(Side, Side, f32)> = Vec::new();
    for f in &payers {
        for t in &payees {
            let on = match (f, t) {
                (Side::Person(a), Side::Person(b)) if a == b => continue,
                (Side::Person(a), _) => *a,
                (Side::Treasury, Side::Person(b)) => *b,
                (Side::Treasury, Side::Treasury) => continue,
            };
            let x = subject_num(w, amount, on, subject, 0.0);
            if x > 0.0 && x.is_finite() { pairs.push((*f, *t, x)); }
        }
    }
    let mut grants: Vec<(Ref, PersonId, f32)> = Vec::new();
    for (f, t, x) in pairs {
        match (f, t) {
            (Side::Treasury, Side::Person(b)) => grants.push((*r, b, x)),
            (Side::Person(a), t) => {
                let ha = w.person(a).household;
                match t {
                    Side::Treasury => {
                        let paid = super::treasury_collect(w, r.jur, Owner::Household(ha), x, Some(r.statute));
                        fiscal::record_impact(w, a, r.statute, -paid);
                    }
                    Side::Person(b) => {
                        let b = payee_for(w, b);
                        if w.person(b).household == ha { continue; }
                        let net = super::pay_income(w, Owner::Household(ha), b, x, IncomeKind::Other);
                        fiscal::record_impact(w, a, r.statute, -net);
                        fiscal::record_impact(w, b, r.statute, net);
                    }
                }
            }
            (Side::Treasury, Side::Treasury) => {}
        }
    }
    // What the treasury owes is paid like any benefit: pro rata if it is short.
    fiscal::disburse(w, grants);
}

/// The unit a household calls home and whether it owns it (and, if leased, at what rent).
fn home_terms(w: &World, h: HouseholdId) -> Option<(UnitId, bool, f32)> {
    let Housing::Unit { unit } = w.households.get(h.ix())?.housing else { return None };
    let u = w.units.get(unit.ix())?;
    match u.tenure {
        Tenure::Held => Some((unit, w.unit_owner(unit) == Owner::Household(h), 0.0)),
        Tenure::Lease { rent, .. } => Some((unit, false, rent)),
        _ => None,
    }
}

/// Two households exchange homes. Where a household owned the home it lived in, the title passes to the household
/// that moves in; a leased home stays its landlord's and the tenancy changes hands.
fn swap_homes(w: &mut World, a: HouseholdId, b: HouseholdId) {
    let (Some((ua, own_a, rent_a)), Some((ub, own_b, rent_b))) = (home_terms(w, a), home_terms(w, b)) else { return };
    if a == b || ua == ub { return; }
    housing::vacate(w, a, "moved by order");
    housing::vacate(w, b, "moved by order");
    let parcel_of = |w: &World, u: UnitId| w.buildings[w.units[u.ix()].building.ix()].parcel;
    if own_a { let p = parcel_of(w, ua); housing::convey(w, p, Owner::Household(b), 0.0); }
    if own_b { let p = parcel_of(w, ub); housing::convey(w, p, Owner::Household(a), 0.0); }
    housing::move_in(w, a, ub, if own_b { None } else { Some(rent_b) });
    housing::move_in(w, b, ua, if own_a { None } else { Some(rent_a) });
    for (h, unit) in [(a, ub), (b, ua)] {
        let name = w.buildings[w.units[unit.ix()].building.ix()].name.clone();
        for m in w.adults_of(h) { w.note(m, "home", format!("By order we have been moved to {name}.")); }
    }
}

/// Book coin a treasury spent through another module's door (a purchase at market).
pub(crate) fn book_spending(w: &mut World, jur: JurId, amount: f32, sid: Option<StatuteId>) {
    if amount <= 0.0 { return; }
    if let Some(j) = w.polity.jurisdictions.get_mut(jur.ix()) { j.spending_today += amount; }
    if let Some(s) = sid.and_then(|s| w.statute_mut(s)) { s.stats.paid_out += amount; }
}

/// The treasury buys `quantity` of a good at market for each person and hands it over. It pays only for what
/// the market actually supplies, at no more than a quarter over the going price.
fn give(w: &mut World, r: &Ref, whom: &Selector, good: &str, quantity: &str, subject: Option<PersonId>) {
    let Some(g) = w.codex.good_named(good) else { return };
    let people = select(w, r.jur, whom, subject);
    let limit = economy::market_price(w, g).max(0.01) * 1.25;
    for p in people {
        let want = subject_num(w, quantity, p, subject, 0.0);
        if want <= 0.0 || !want.is_finite() { continue; }
        let (got, paid) = economy::procure(w, Owner::State(r.jur), g, want, limit, None);
        book_spending(w, r.jur, paid, Some(r.statute));
        if got <= 0.0 { continue; }
        let to = payee_for(w, p);
        let h = w.person(to).household;
        economy::give_stock(w, h, g, got);
        fiscal::record_impact(w, to, r.statute, paid);
        w.note(to, "money", format!("Was given {} of {} by the treasury.", coins(got), good));
    }
}

pub(crate) fn run_effect(w: &mut World, r: &Ref, effect: &Effect, subject: Option<PersonId>) {
    let sid = r.statute;
    match effect {
        Effect::Pay { from, to, amount } => pay(w, r, from, to, amount, subject),
        Effect::SetStatus { whom, status, on } => {
            for p in select(w, r.jur, whom, subject) { super::set_status(w, p, status, *on); }
        }
        Effect::Punish { whom, sanction, reason } => {
            let title = title_of(w, sid);
            let reason = if reason.trim().is_empty() { format!("falling under \"{title}\"") } else { reason.clone() };
            for p in select(w, r.jur, whom, subject) {
                if !w.person(p).present { continue; }
                let fine = subject_num(w, &sanction.fine, p, subject, 0.0).max(0.0);
                enforce::punish(w, p, sid, sanction, fine, &reason, None);
            }
        }
        Effect::MoveProperty { what, select, to, compensation } => {
            super::execute_transfer(w, sid, *what, select, to, *compensation, subject);
        }
        Effect::Seat { office, whom } => {
            let Some(oid) = w.polity.office_by_name(r.jur, office) else { return };
            let Some(p) = select(w, r.jur, whom, subject).first().copied() else { return };
            let title = title_of(w, sid);
            gov::seat(w, oid, Some(Actor::Person(p)), &format!("installed under \"{title}\""));
        }
        Effect::SwapHomes { a, b } => {
            let Some(pa) = select(w, r.jur, a, subject).first().copied() else { return };
            let ha = w.person(pa).household;
            let Some(pb) = select(w, r.jur, b, subject).into_iter().find(|p| w.person(*p).household != ha) else { return };
            let hb = w.person(pb).household;
            swap_homes(w, ha, hb);
        }
        Effect::Give { whom, good, quantity } => give(w, r, whom, good, quantity, subject),
    }
}
