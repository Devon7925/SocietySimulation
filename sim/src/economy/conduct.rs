//! How a firm stands with the law. Nothing here says what a ban or a price
//! rule leads to: a manager is asked, at the hour and place where the thing
//! is done, whether they will do it (`law::attempt`, `decide::would_break`),
//! and what follows a breach is up to whoever is there to see it
//! (`enforce::report_offence`).
use super::*;
use crate::enforce::{self, Offence, Trail};
use crate::law::{self, Verdict};
use crate::statute::{Act, Action, Clause, Mode, Sanction};
use crate::{decide, scope};

/// Where a firm stands on one kind of act (making, selling) today.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    /// Not yet judged today.
    #[default]
    Unchecked,
    /// No rule forbids it.
    Lawful,
    /// Forbidden; the manager carries on regardless.
    Defying,
    /// Forbidden; the manager has stopped (or was stopped).
    Complying,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct LawCheck {
    pub day: i32,
    /// Absolute slot at which this was last judged.
    pub slot: u32,
    pub standing: Standing,
    /// The rule being defied or obeyed, when there is one.
    pub statute: StatuteId,
    pub clause: u32,
}

/// A lawful firm looks again this often, in case a rule about the hour has begun to bind.
const RECHECK_SLOTS: u32 = SLOTS_PER_HOUR;
/// The share of unlawful sales (or of an unlawful day's work) on which those present take notice.
const NOTICE: f32 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Breach { Produce, Sell, Cap }

fn check_mut(f: &mut Firm, action: Action) -> &mut LawCheck { if action == Action::Produce { &mut f.econ.produce } else { &mut f.econ.sell } }

pub(crate) fn defying(f: &Firm, action: Action, today: i32) -> bool {
    let c = if action == Action::Produce { &f.econ.produce } else { &f.econ.sell };
    c.day == today && c.standing == Standing::Defying
}

/// What a day of the firm's business is worth to the person who runs it, in
/// coins: an owner's profit, a member's share, a hired manager's wage.
pub(crate) fn stake(w: &World, fid: FirmId, mgr: PersonId) -> f32 {
    let f = &w.firms[fid.ix()];
    let (owner, wage) = w.person(mgr).job.as_ref().filter(|j| j.firm == fid).map(|j| (j.owner, j.wage)).unwrap_or((false, 0.0));
    let share = if owner { 1.0 } else if matches!(f.owner, Owner::Coop(_)) { 1.0 / f.workers.len().max(1) as f32 } else { 0.0 };
    (f.avg_profit.max(0.0) * share + wage).max(0.5 * w.stats.median_wage).max(2.0)
}

/// The firm's daily business as the law sees it: making or selling its good, valued at the manager's stake.
pub(crate) fn firm_act(w: &World, fid: FirmId, mgr: PersonId, action: Action, place: PlaceId, other: Option<PersonId>) -> Act {
    let f = &w.firms[fid.ix()];
    let mut act = Act::new(action, place, stake(w, fid, mgr));
    if let Some(g) = law_good(f.kind) {
        let price = if f.sell_price > 0.0 { f.sell_price } else { f.price };
        act = act.good(g, price, f.avg_sales.max(1.0));
    }
    act.firm = Some(fid);
    act.other = other;
    act
}

/// May the firm make (`Action::Produce`) or sell (`Action::Sell`) right now?
///
/// The first time each day the manager sets out to do it (`law::attempt`,
/// which records the wish and lets them choose). After that the answer
/// stands, checked again hourly in case a rule about the hour has begun to
/// bind. A manager who complies shuts the firm for the rest of the day; a
/// state firm never knowingly breaks the law.
pub(crate) fn clearance(w: &mut World, fid: FirmId, action: Action, place: PlaceId, other: Option<PersonId>) -> bool {
    let today = w.day();
    let (mgr, chk, state) = {
        let f = &mut w.firms[fid.ix()];
        let Some(mgr) = f.manager else { return true };
        (mgr, *check_mut(f, action), matches!(f.owner, Owner::State(_)))
    };
    let fresh = chk.day == today && chk.standing != Standing::Unchecked;
    if fresh {
        let recent = w.slot.saturating_sub(chk.slot) < RECHECK_SLOTS;
        match chk.standing {
            Standing::Defying => return true,
            Standing::Lawful if recent => return true,
            Standing::Complying if recent => return false,
            _ => {}
        }
    }
    let act = firm_act(w, fid, mgr, action, place, other);
    let lawful_now = if fresh || state { Some(law::permitted(w, mgr, &act)) } else { None };
    let (standing, sid) = match lawful_now {
        Some(true) => (Standing::Lawful, None),
        Some(false) if state || chk.standing == Standing::Complying => (Standing::Complying, None),
        _ => match law::attempt(w, mgr, &act) {
            Verdict::Lawful => (Standing::Lawful, None),
            Verdict::Violated(s) => (Standing::Defying, Some(s)),
            Verdict::Refrained(s) | Verdict::Stopped(s) => (Standing::Complying, Some(s)),
        },
    };
    let clause = match (standing, sid) { (Standing::Defying, Some(s)) => conduct_clause(w, s, mgr, &act) as u32, _ => 0 };
    let slot = w.slot;
    let f = &mut w.firms[fid.ix()];
    *check_mut(f, action) = LawCheck { day: today, slot, standing, statute: sid.unwrap_or(chk.statute), clause };
    match standing {
        Standing::Defying => { f.illicit = sid.or(f.illicit); true }
        Standing::Complying => { f.suspended = true; f.econ.shut_day = Some(today); false }
        _ => true,
    }
}

/// A sale is about to be made by `fid` to `buyer`. False if it does not go
/// ahead: the firm may not sell and its manager complies, or it was caught at it.
pub(crate) fn sale_allowed(w: &mut World, fid: FirmId, place: PlaceId, buyer: Option<PersonId>, over_cap: bool) -> bool {
    if !clearance(w, fid, Action::Sell, place, buyer) { return false; }
    let banned = defying(&w.firms[fid.ix()], Action::Sell, w.day());
    if (banned || over_cap) && w.rng.chance(NOTICE) {
        if banned && report(w, fid, Breach::Sell, place, buyer) { return false; }
        if over_cap && report(w, fid, Breach::Cap, place, buyer) { return false; }
    }
    if buyer.is_some() { w.firms[fid.ix()].econ.last_buyer = buyer; }
    true
}

/// Work is about to be turned into goods at `fid`. False if it may not be.
pub(crate) fn production_allowed(w: &mut World, fid: FirmId) -> bool {
    let place = w.firms[fid.ix()].place;
    if !clearance(w, fid, Action::Produce, place, None) { return false; }
    // About once in a working day those on the premises take notice of forbidden work.
    if defying(&w.firms[fid.ix()], Action::Produce, w.day()) && w.rng.chance(1.0 / WORK_DAY_SLOTS) && report(w, fid, Breach::Produce, place, None) { return false; }
    true
}

/// The firm's unlawful business has been noticed: hand it to `enforce`, where
/// witnesses and enforcers decide what comes of it. True if the manager was
/// stopped in the act, in which case the firm stops for the day.
pub(crate) fn report(w: &mut World, fid: FirmId, breach: Breach, place: PlaceId, other: Option<PersonId>) -> bool {
    let (mgr, sid, clause, action, kind, price, name) = {
        let f = &w.firms[fid.ix()];
        let Some(mgr) = f.manager else { return false };
        let (sid, clause, action) = match breach {
            Breach::Produce => (f.econ.produce.statute, f.econ.produce.clause, Action::Produce),
            Breach::Sell => (f.econ.sell.statute, f.econ.sell.clause, Action::Sell),
            Breach::Cap => match f.econ.cap { Some((s, c)) => (s, c, Action::Sell), None => return false },
        };
        (mgr, sid, clause as usize, action, f.kind, f.price, f.name.clone())
    };
    let act = firm_act(w, fid, mgr, action, place, other);
    let good = law_good(kind).map(|g| g.name()).unwrap_or("goods");
    let what = match breach {
        Breach::Produce => format!("making {good} at {name}"),
        Breach::Sell => format!("selling {good} unlawfully"),
        Breach::Cap => format!("selling {good} above the legal price"),
    };
    let indoors = !matches!(kind, FirmKind::Farm | FirmKind::Lumberyard);
    let trail = if breach == Breach::Produce && indoors { Trail::Private } else { Trail::Seen };
    let stopped = report_rule(w, mgr, sid, clause, place, trail, act.value, act.price * act.quantity, what, None, Some(&act), price);
    if stopped {
        let (today, slot) = (w.day(), w.slot);
        let f = &mut w.firms[fid.ix()];
        match breach {
            Breach::Cap => {
                f.econ.cap = None;
                if !defying(f, Action::Produce, today) && !defying(f, Action::Sell, today) { f.illicit = None; }
            }
            Breach::Produce | Breach::Sell => {
                let c = check_mut(f, action);
                c.standing = Standing::Complying;
                c.slot = slot;
                f.suspended = true;
                f.econ.shut_day = Some(today);
            }
        }
    }
    stopped
}

/// Report a breach of a clause to `enforce`. True if the offender was stopped in the act.
pub(crate) fn report_rule(w: &mut World, offender: PersonId, sid: StatuteId, clause: usize, place: PlaceId, trail: Trail, gain: f32, stake: f32, what: String, victim: Option<PersonId>, act: Option<&Act>, price: f32) -> bool {
    // A rule that has since been struck from the book is no longer anyone's business.
    if !w.statute(sid).map(|s| s.is_active()).unwrap_or(false) { return false; }
    let (sanction, fine) = sanction_of(w, sid, clause, offender, act, price);
    enforce::report_offence(w, Offence { offender, statute: sid, clause, place, trail, gain, stake, what, sanction, fine, victim, exposure: 1.0 })
}

/// Would `who` break this clause for `gain` coins? Weighs the sanction it
/// prescribes and the chance of being caught as they see it (`boost` scales
/// that chance for a breach repeated many times a day).
pub(crate) fn would_defy(w: &mut World, who: PersonId, sid: StatuteId, clause: usize, gain: f32, place: PlaceId, trail: Trail, boost: f32, price: f32) -> bool {
    let (sanction, fine) = sanction_of(w, sid, clause, who, None, price);
    let cost = decide::sanction_cost(w, who, &sanction, fine);
    let p = (enforce::detection_chance(w, who, sid, place, trail) * boost).clamp(0.0, 0.9);
    decide::would_break(w, who, sid, gain, p, cost)
}

/// Count one occasion on which a rule decided here (a price, wage or rent
/// limit) was broken or kept, so its flout rate reflects it.
pub(crate) fn tally(w: &mut World, sid: StatuteId, broke: bool) {
    if let Some(s) = w.statute_mut(sid) {
        if broke { s.stats.offences += 1; s.stats.today_offences += 1; } else { s.stats.refrained += 1; s.stats.today_refrained += 1; }
    }
}

/// The sanction a clause prescribes and the fine it would mean for `p`.
pub(crate) fn sanction_of(w: &World, sid: StatuteId, clause: usize, p: PersonId, act: Option<&Act>, price: f32) -> (Sanction, f32) {
    let Some(c) = w.statute(sid).and_then(|s| s.clauses.get(clause)) else { return (Sanction::default(), 0.0) };
    let sanction = match c {
        Clause::Conduct(c) => c.sanction.clone(),
        Clause::Price(r) => r.sanction.clone(),
        _ => return (Sanction::default(), 0.0),
    };
    let fine = if sanction.fine.trim().is_empty() { 0.0 } else {
        match act {
            Some(a) => scope::act_num(w, &sanction.fine, p, a, 0.0),
            None => scope::person_num_with(w, &sanction.fine, p, &[("price", price)], 0.0),
        }
    };
    (sanction, if fine.is_finite() { fine.max(0.0) } else { 0.0 })
}

/// Which clause of `sid` forbids this act (the first that binds this person here and now, else the first about the action).
fn conduct_clause(w: &World, sid: StatuteId, who: PersonId, act: &Act) -> usize {
    let Some(s) = w.statute(sid) else { return 0 };
    let mut first = None;
    for (i, c) in s.clauses.iter().enumerate() {
        if let Clause::Conduct(c) = c {
            if c.mode != Mode::Forbid || c.action != act.action { continue; }
            if first.is_none() { first = Some(i); }
            if scope::person_bool(w, &c.who, who, true) && scope::act_bool(w, &c.when, who, act, true) { return i; }
        }
    }
    first.unwrap_or(0)
}
