//! Event rules: when something happens, or on a schedule, do things.
//!
//! A scheduled rule fires at its hour from `on_slot`; an event rule fires
//! from `emit`, which other modules call when someone is born, dies, marries,
//! comes of age, is convicted, hired, arrives, or wins an election. A ward's
//! rules choose among, and answer to events befalling, those who live in the ward.
use super::ctx::*;
use super::index::ensure;
use super::*;
use crate::economy;
use crate::enforce;
use crate::gov;
use crate::polity::Actor;
use crate::scope;
use std::cmp::Ordering;

/// Event rules never nest deeper than this (an effect that causes an event that fires a rule...).
const MAX_DEPTH: u8 = 3;

/// Event rules scheduled for this hour.
pub fn on_slot(w: &mut World) {
    ensure(w);
    if w.law.index.schedules.is_empty() { return; }
    let now = w.slot_of_day();
    let mut i = 0;
    while i < w.law.index.schedules.len() {
        let r = w.law.index.schedules[i];
        i += 1;
        let due = match r.event(w).map(|e| &e.trigger) {
            Some(Trigger::Schedule { period, weekday, hour }) => {
                let at = ((hour.clamp(0.0, 23.75) * SLOTS_PER_HOUR as f32).round() as u32).min(SLOTS_PER_DAY - 1);
                at == now && match period {
                    Period::Once => false,
                    Period::Day => true,
                    Period::Week => w.weekday() == *weekday % DAYS_PER_WEEK,
                    Period::Year => w.day().rem_euclid(DAYS_PER_YEAR as i32) == 0,
                }
            }
            _ => false,
        };
        if due { fire(w, &r, None); }
    }
}

/// Announce that something happened to someone, so event rules can fire.
pub fn emit(w: &mut World, event: EventKind, subject: PersonId) {
    if subject.ix() >= w.persons.len() { return; }
    emit_about(w, event, Some(subject));
}

/// As `emit`, for events that may have no person as their subject (an enactment by the player).
pub(crate) fn emit_about(w: &mut World, event: EventKind, subject: Option<PersonId>) {
    ensure(w);
    if event == EventKind::Birth {
        if let Some(s) = subject { status::on_birth(w, s); }
    }
    let mut i = 0;
    while let Some(r) = w.law.index.on_event(event).get(i).copied() {
        i += 1;
        if let Some(s) = subject {
            if !subject_to(w, s, r.jur) { continue; }
        }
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
    match sel.pick {
        Pick::All | Pick::Subject => {}
        Pick::Random => {
            w.rng.shuffle(&mut c);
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

fn party(w: &mut World, r: &Ref, party: &Party, subject: Option<PersonId>) -> Vec<Side> {
    match party {
        Party::Treasury => vec![Side::Treasury],
        Party::Subject => subject.filter(|s| w.persons.get(s.ix()).map(|p| p.present).unwrap_or(false)).map(Side::Person).into_iter().collect(),
        Party::People(sel) => select(w, r.jur, sel, subject).into_iter().map(Side::Person).collect(),
        Party::Holder { office } => {
            // The player in their own right has no purse; living as a townsperson they have that person's.
            let holder = w.polity.office_by_name(r.jur, office).and_then(|o| w.polity.office(o).holder);
            let person = match holder {
                Some(Actor::Person(p)) => Some(p),
                Some(Actor::Player) => w.polity.player.possessing,
                None => None,
            };
            person.filter(|p| w.persons.get(p.ix()).map(|x| x.present).unwrap_or(false)).map(Side::Person).into_iter().collect()
        }
    }
}

fn pay(w: &mut World, r: &Ref, from: &Party, to: &Party, amount: &str, subject: Option<PersonId>) {
    let payers = party(w, r, from, subject);
    let payees = party(w, r, to, subject);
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
            if x > 0.0 { pairs.push((*f, *t, x)); }
        }
    }
    let mut grants: Vec<(Ref, PersonId, f32)> = Vec::new();
    for (f, t, x) in pairs {
        match (f, t) {
            (Side::Treasury, Side::Person(b)) => grants.push((*r, b, x)),
            (Side::Person(a), t) => {
                let h = w.hh_of_mut(a);
                let paid = x.min(h.money.max(0.0));
                if paid <= 0.0 { continue; }
                h.money -= paid;
                fiscal::record_impact(w, a, r.statute, -paid);
                match t {
                    Side::Treasury => treasury_collect(w, r.jur, paid, Some(r.statute)),
                    Side::Person(b) => {
                        let b = payee_for(w, b);
                        pay_income(w, b, paid, IncomeKind::Other);
                        fiscal::record_impact(w, b, r.statute, paid);
                    }
                }
            }
            (Side::Treasury, Side::Treasury) => {}
        }
    }
    // What the treasury owes is paid like any benefit: pro rata if it is short.
    fiscal::disburse(w, grants);
}

/// Unhouse a household without disturbing anyone else's tenancy.
fn vacate(w: &mut World, h: HouseholdId) {
    if let Some(home) = w.household(h).home {
        if w.place(home).tenant == Some(h) { w.place_mut(home).tenant = None; }
    }
    w.household_mut(h).home = None;
}

fn settle(w: &mut World, h: HouseholdId, home: Option<PlaceId>) {
    let Some(place) = home else { return };
    economy::move_in(w, h, place);
    if w.household(h).home == Some(place) { return; }
    w.household_mut(h).home = Some(place);
    let pl = w.place_mut(place);
    pl.tenant = if pl.owner == Owner::Household(h) { None } else { Some(h) };
}

/// Two households exchange homes. Where a household owned the home it lived
/// in, the title passes to the household that moves in; a rented home stays
/// its landlord's and the tenancy changes hands.
fn swap_homes(w: &mut World, a: HouseholdId, b: HouseholdId) {
    let (home_a, home_b) = (w.household(a).home, w.household(b).home);
    if a == b || home_a == home_b { return; }
    let owns_a = home_a.map(|h| w.place(h).owner == Owner::Household(a)).unwrap_or(false);
    let owns_b = home_b.map(|h| w.place(h).owner == Owner::Household(b)).unwrap_or(false);
    vacate(w, a);
    vacate(w, b);
    if let (Some(h), true) = (home_a, owns_a) { property::assign(w, h, Owner::Household(b)); }
    if let (Some(h), true) = (home_b, owns_b) { property::assign(w, h, Owner::Household(a)); }
    settle(w, a, home_b);
    settle(w, b, home_a);
    for (h, home) in [(a, home_b), (b, home_a)] {
        let name = home.map(|p| w.place(p).name.clone()).unwrap_or_else(|| "the street".to_string());
        for m in w.adults_of(h) { w.note(m, "home", format!("By order we have been moved to {name}.")); }
    }
}

/// The treasury buys `quantity` of a good at market for each person and
/// hands it over. It pays only for what the market actually supplies.
fn give(w: &mut World, r: &Ref, whom: &Selector, good: Good, quantity: &str, subject: Option<PersonId>) {
    let people = select(w, r.jur, whom, subject);
    for p in people {
        let want = subject_num(w, quantity, p, subject, 0.0);
        if want <= 0.0 { continue; }
        let price = economy::market_price(w, good).max(0.01);
        let limit = price * 1.25;
        let budget = want * limit;
        let grant = treasury_pay(w, r.jur, budget, Some(r.statute));
        if grant < budget - 0.01 { treasury_shortfall(w, r.jur, budget - grant); }
        if grant <= 0.0 { continue; }
        let to = payee_for(w, p);
        let qty = want * grant / budget;
        let before = w.hh_of(to).money;
        w.hh_of_mut(to).money += grant;
        let got = economy::buy_good(w, to, good, qty, limit);
        let spent = (before + grant - w.hh_of(to).money).clamp(0.0, grant);
        w.hh_of_mut(to).money -= grant - spent;
        fiscal::treasury_refund(w, r.jur, grant - spent, Some(r.statute));
        if got > 0.0 {
            fiscal::record_impact(w, to, r.statute, spent);
            w.note(to, "money", format!("Was given {} of {} by the treasury.", coins(got), good.name()));
        }
    }
}

pub(crate) fn run_effect(w: &mut World, r: &Ref, effect: &Effect, subject: Option<PersonId>) {
    let sid = r.statute;
    match effect {
        Effect::Pay { from, to, amount } => pay(w, r, from, to, amount, subject),
        Effect::SetStatus { whom, status, on } => {
            for p in select(w, r.jur, whom, subject) { status::set_status(w, p, status, *on); }
        }
        Effect::Punish { whom, sanction, reason } => {
            let title = w.statute(sid).map(|s| s.title.clone()).unwrap_or_default();
            let reason = if reason.trim().is_empty() { format!("falling under \"{title}\"") } else { reason.clone() };
            for p in select(w, r.jur, whom, subject) {
                if !w.person(p).present { continue; }
                let fine = subject_num(w, &sanction.fine, p, subject, 0.0).max(0.0);
                enforce::punish(w, p, sid, sanction, fine, &reason, None);
            }
        }
        Effect::MoveProperty { select, to, compensation } => {
            property::execute_transfer(w, sid, select, to, *compensation, subject);
        }
        Effect::Seat { office, whom } => {
            let Some(oid) = w.polity.office_by_name(r.jur, office) else { return };
            let Some(p) = select(w, r.jur, whom, subject).first().copied() else { return };
            let title = w.statute(sid).map(|s| s.title.clone()).unwrap_or_default();
            let holder = Some(Actor::Person(p));
            gov::seat(w, oid, holder, &format!("installed under \"{title}\""));
            if w.polity.office(oid).holder != holder {
                let day = w.day();
                let o = w.polity.office_mut(oid);
                o.holder = holder;
                o.since_day = day;
            }
        }
        Effect::SwapHomes { a, b } => {
            let Some(pa) = select(w, r.jur, a, subject).first().copied() else { return };
            let ha = w.person(pa).household;
            let Some(pb) = select(w, r.jur, b, subject).into_iter().find(|p| w.person(*p).household != ha) else { return };
            let hb = w.person(pb).household;
            swap_homes(w, ha, hb);
        }
        Effect::Give { whom, good, quantity } => give(w, r, whom, *good, quantity, subject),
    }
}
