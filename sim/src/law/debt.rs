//! Public borrowing (`Clause::Borrow`). A treasury issues notes: each one a loan in `World::loans` from one lender
//! to the treasury (`Owner::State`), repaid in equal weekly parts with its interest over the clause's term. Coin
//! moves only through `economy::lend` and `economy::repay` (so through `World::transfer`).
//!
//! Who lends, and at what interest, is each lender's own decision by the shared psychology (`decide::lending_rate`:
//! their patience and taste for risk against how likely they reckon it that the treasury fails them, from its
//! record with lenders, the weight of its debts on what it takes in, and their trust in the government). The
//! treasury takes the cheapest offers up to the highest rate its law allows. A forced loan (`compulsory`) asks
//! nobody: each who may lend must, in proportion to what they have beyond their needs, at the law's rate.
//!
//! What falls due is paid before the treasury's other outlays or after them, as the law says (`DebtService`);
//! what it cannot pay is carried in arrears, rescheduled or written off, as the law says (`DebtDefault`). A
//! failure to pay costs the lenders' trust (as any broken promise does: `Fiscal::short_today`) and marks the
//! treasury's record (`Credit::reneged`), which raises what the next lender asks.
use super::ctx::*;
use super::*;
use crate::decide;
use crate::firm::FirmKind;
use crate::polity::{Actor, PublicDebt};

/// What a lender reckons it would lose of what is owed if the treasury failed it, by what its law says happens
/// then: written off is lost; arrears and rescheduling come late.
pub(crate) fn loss_if_default(d: DebtDefault) -> f32 {
    match d { DebtDefault::Partial => 0.6, DebtDefault::Arrears => 0.25, DebtDefault::Reschedule => 0.15 }
}

/// Borrowing clauses in force (in `jur`, or anywhere): statute, clause index, jurisdiction, terms.
fn in_force(w: &World, jur: Option<JurId>) -> Vec<(StatuteId, u32, JurId, Borrowing)> {
    let mut out = Vec::new();
    for s in w.statutes.iter().filter(|s| s.is_active() && jur.is_none_or(|j| s.jur == j)) {
        for (i, c) in s.clauses.iter().enumerate() {
            if let Clause::Borrow(b) = c { if s.clause_binds(i) { out.push((s.id, i as u32, s.jur, b.clone())); } }
        }
    }
    out
}

/// The terms a note was raised on (its clause, even if the statute has since been repealed: a debt outlives the
/// law that raised it).
fn terms_of(w: &World, d: &PublicDebt) -> Borrowing {
    match w.statute(d.statute).and_then(|s| s.clauses.get(d.clause as usize)) {
        Some(Clause::Borrow(b)) => b.clone(),
        _ => Borrowing { label: String::new(), limit: 0.0, rate: 0.0, term_weeks: 10.0, lenders: Vec::new(), compulsory: false, on_shortfall: false, amount: 0.0, period: Period::Once, service: DebtService::First, on_default: DebtDefault::Arrears },
    }
}

/// What the treasury of `jur` owes on its notes (principal and interest run up), all of them or those raised under
/// one clause. REAL.
pub(crate) fn owed(w: &World, jur: JurId, under: Option<(StatuteId, u32)>) -> f32 {
    let Some(j) = w.polity.jurisdictions.get(jur.ix()) else { return 0.0 };
    j.debts.iter().filter(|d| under.is_none_or(|(s, c)| d.statute == s && d.clause == c)).filter_map(|d| w.loans.get(d.loan.ix())).filter(|l| !l.closed).map(|l| l.principal + l.accrued).sum()
}

/// What falls due on the notes of `jur` in a week. REAL.
pub(crate) fn weekly_service(w: &World, jur: JurId) -> f32 {
    let Some(j) = w.polity.jurisdictions.get(jur.ix()) else { return 0.0 };
    j.debts.iter().filter_map(|d| w.loans.get(d.loan.ix())).filter(|l| !l.closed).map(|l| l.weekly_due).sum()
}

/// How likely a lender (`who`, or the ordinary one) reckons it that the treasury of `jur` fails to pay a note that
/// would add `more_weekly` to what falls due each week (`decide::public_default_risk`). REAL.
pub(crate) fn default_risk(w: &World, jur: JurId, who: Option<PersonId>, more_weekly: f32) -> f32 {
    let Some(j) = w.polity.jurisdictions.get(jur.ix()) else { return 1.0 };
    let records = w.codex.level(crate::codex::Capability::Records) as f32;
    let clarity = records / (1.0 + records);
    decide::public_default_risk(w, who, j.credit.reneged, weekly_service(w, jur) + more_weekly, super::takings(w, jur).max(0.0) * DAYS_PER_WEEK as f32, clarity)
}

/// What the unused borrowing the law allows `jur` adds to what it can bear a day, reckoned as prudently as its
/// reserve (spread over a few years) and as far as lenders can be expected to lend. REAL.
pub(crate) fn credit_per_day(w: &World, jur: JurId) -> f32 {
    let clauses = in_force(w, Some(jur));
    if clauses.is_empty() { return 0.0; }
    let risk = default_risk(w, jur, None, 0.0);
    clauses.iter().filter(|(_, _, _, b)| b.on_shortfall).map(|(sid, ci, _, b)| (b.limit - owed(w, jur, Some((*sid, *ci)))).max(0.0)).sum::<f32>() * (1.0 - risk) / spread_days()
}

/// The same for a clause not yet in force (a bill's own), as the ordinary lender would see it.
pub(crate) fn credit_of(w: &World, jur: JurId, b: &Borrowing) -> f32 {
    if !b.on_shortfall { return 0.0; }
    b.limit.max(0.0) * (1.0 - default_risk(w, jur, None, 0.0)) / spread_days()
}

/// The days over which a cushion (a reserve, or room to borrow) is reckoned to help pay for what a treasury takes on.
fn spread_days() -> f32 { super::RESERVE_YEARS * DAYS_PER_YEAR as f32 }

/// One offer to lend: who, how much, at what daily rate.
struct Offer { lender: Owner, amount: f32, rate: f32 }

/// The most households asked when a treasury issues notes (every so many, from a place that moves day by day).
const ASKED: usize = 96;

/// What those who may lend under `b` have beyond their needs, with who decides for them: (lender, decider, spare,
/// a floor on what they would ask - what they could have for it elsewhere). Households are a sample (`ASKED`)
/// unless the loan is forced, which reaches everyone it names.
fn lenders(w: &World, jur: JurId, b: &Borrowing) -> Vec<(Owner, PersonId, f32, f32)> {
    let mut out = Vec::new();
    let deposit = w.econ.banks.iter().filter_map(|f| w.get_firm(*f)).filter_map(|f| f.bank.as_ref()).map(|k| k.pays).fold(0.0f32, f32::max);
    if b.lenders.contains(&Lender::Residents) {
        let n = w.households.len();
        if n > 0 {
            let step = if b.compulsory { 1 } else { (n / ASKED).max(1) };
            let start = if b.compulsory { 0 } else { (crate::economy::book::hash01(w.day() as u64, jur.0 as u64, 0xB0D5) * step as f32) as usize % step };
            for hi in (start..n).step_by(step) {
                let hh = &w.households[hi];
                if hh.members.is_empty() { continue; }
                let Some(head) = w.head_of(hh.id) else { continue };
                if !subject(w, head, jur) { continue; }
                let spare = hh.money - 2.0 * decide::cushion(w, hh);
                if spare > 1.0 { out.push((Owner::Household(hh.id), head, spare, deposit)); }
            }
        }
    }
    for f in w.firms.iter().filter(|f| f.open) {
        let Some(m) = f.manager else { continue };
        if let Some(bk) = f.bank.as_ref() {
            if !b.lenders.contains(&Lender::Banks) { continue; }
            let spare = f.cash - crate::economy::bank::reserve_of(w, f.id) * bk.owed();
            if spare > 1.0 { out.push((Owner::Firm(f.id), m, spare, bk.charges)); }
        } else if b.lenders.contains(&Lender::Firms) && f.kind == FirmKind::Private {
            let spare = f.cash - 2.0 * (f.ext.costs.max(0.5) * DAYS_PER_WEEK as f32).max(w.codex.base_wage * 8.0);
            if spare > 1.0 { out.push((Owner::Firm(f.id), m, 0.5 * spare, deposit)); }
        }
    }
    if b.lenders.contains(&Lender::Jurisdictions) {
        for j in w.polity.jurisdictions.iter().filter(|j| !j.dissolved && j.id != jur) {
            let Some(official) = w.polity.offices.iter().filter(|o| !o.abolished && o.jur == j.id).find_map(|o| match o.holder { Some(Actor::Person(p)) => Some(p), _ => None }) else { continue };
            let outlays = j.books.iter().map(|d| d[1]).sum::<f32>() / j.books.len().max(1) as f32;
            let spare = j.treasury - DAYS_PER_YEAR as f32 * outlays;
            if spare > 1.0 { out.push((Owner::State(j.id), official, spare, 0.0)); }
        }
    }
    out
}

/// Those who would lend on `b`'s terms, each with what they would lend and the least rate they would take,
/// cheapest first.
fn offers(w: &World, jur: JurId, b: &Borrowing, want: f32) -> Vec<Offer> {
    let term = b.term_weeks.max(1.0) * DAYS_PER_WEEK as f32;
    let loss = loss_if_default(b.on_default);
    let mut out: Vec<Offer> = Vec::new();
    for (lender, who, spare, floor) in lenders(w, jur, b) {
        // What they would put in: a household some of what it has spare, as it would put coin by; others what
        // they can spare.
        let amount = match lender { Owner::Household(_) => spare * (0.3 + 0.5 * w.person(who).prefs[Pref::Patience]), _ => spare }.min(want);
        let more = amount * (1.0 / b.term_weeks.max(1.0));
        let risk = default_risk(w, jur, Some(who), more);
        let rate = decide::lending_rate(w, who, risk, loss, term).max(floor);
        if rate.is_finite() && rate <= b.rate { out.push(Offer { lender, amount, rate }); }
    }
    out.sort_by(|a, b| a.rate.total_cmp(&b.rate).then(owner_key(a.lender).cmp(&owner_key(b.lender))));
    out
}

fn owner_key(o: Owner) -> (u8, u32) { match o { Owner::Household(h) => (0, h.0), Owner::Firm(f) => (1, f.0), Owner::State(j) => (2, j.0), Owner::None => (3, 0) } }

/// A forced loan: each who may lend puts in their share of `want`, in proportion to what they have spare.
fn assessed(w: &World, jur: JurId, b: &Borrowing, want: f32) -> Vec<Offer> {
    let all = lenders(w, jur, b);
    let total: f32 = all.iter().map(|x| x.2).sum();
    if !(total > 0.0) { return Vec::new(); }
    let share = (want / total).min(1.0);
    all.into_iter().map(|(lender, _, spare, _)| Offer { lender, amount: spare * share, rate: b.rate }).collect()
}

/// Issue notes under one clause for up to `want` coins (as far as its limit allows and lenders will). What was raised.
pub(crate) fn issue(w: &mut World, jur: JurId, sid: StatuteId, clause: u32, b: &Borrowing, want: f32) -> f32 {
    if jur.ix() >= w.polity.jurisdictions.len() || !(b.rate >= 0.0) { return 0.0; }
    let room = (b.limit - owed(w, jur, Some((sid, clause)))).max(0.0);
    let want = want.min(room);
    if !(want >= 1.0) { return 0.0; }
    let offers = if b.compulsory { assessed(w, jur, b, want) } else { offers(w, jur, b, want) };
    let mut raised = 0.0;
    let (mut lenders, mut interest) = (0u32, 0.0f32);
    for o in offers {
        let amt = o.amount.min(want - raised);
        if amt < 1.0 { continue; }
        let weekly = amt * (1.0 / b.term_weeks.max(1.0) + o.rate * DAYS_PER_WEEK as f32);
        if let Some(id) = crate::economy::lend(w, o.lender, Owner::State(jur), amt, o.rate, weekly, None) {
            let got = w.loans[id.ix()].principal;
            raised += got;
            lenders += 1;
            interest += got * o.rate;
            w.polity.jur_mut(jur).debts.push(PublicDebt { loan: id, statute: sid, clause, overdue: 0.0 });
        }
        if raised >= want - 0.5 { break; }
    }
    if raised > 0.0 {
        w.polity.jur_mut(jur).credit.borrowed_today += raised;
        if !w.is_fork() {
            let name = jur_name(w, jur);
            let title = w.statute(sid).map(|s| s.title.clone()).unwrap_or_default();
            let how = if b.compulsory { "was made to lend" } else { "lent" };
            w.chronicle_about("economy", format!("The treasury of {name} borrowed {:.0} under \"{title}\": {lenders} {how}, at about {:.2}% a day.", raised, 100.0 * interest / raised), Vec::new(), Some(sid));
        }
    }
    raised
}

/// The treasury of `jur` cannot pay `need` that falls due: borrow toward it under the clauses that allow it (a
/// week's worth at a time, as the caller asks). What was raised. REAL.
pub(crate) fn raise(w: &mut World, jur: JurId, need: f32) -> f32 {
    let mut got = 0.0;
    for (sid, ci, _, b) in in_force(w, Some(jur)).into_iter().filter(|x| x.3.on_shortfall) {
        if got >= need { break; }
        got += issue(w, jur, sid, ci, &b, need - got);
    }
    got
}

/// Notes the law says to raise on a schedule (`amount` every `period`).
pub(crate) fn planned(w: &mut World) {
    for (sid, ci, jur, b) in in_force(w, None) {
        if b.amount > 0.0 && period_due(w, b.period) { issue(w, jur, sid, ci, &b, b.amount); }
    }
}

/// Who feels it when a note to this lender goes unpaid: a household's head, a firm's manager.
fn lender_person(w: &World, o: Owner) -> Option<PersonId> { w.answerable(o) }

/// Pay what falls due today on the notes whose law puts them `when` (before or after the treasury's other outlays);
/// what cannot be paid is dealt with as the law says.
pub(crate) fn service(w: &mut World, when: DebtService) {
    let day = w.day();
    for ji in 0..w.polity.jurisdictions.len() {
        if w.polity.jurisdictions[ji].debts.is_empty() { continue; }
        let jur = JurId(ji as u32);
        let mut due: Vec<(PublicDebt, Borrowing, f32)> = Vec::new();
        for d in w.polity.jurisdictions[ji].debts.clone() {
            let Some(l) = w.loans.get(d.loan.ix()) else { continue };
            if l.closed || day <= l.since || (day - l.since) % DAYS_PER_WEEK as i32 != 0 { continue; }
            let terms = terms_of(w, &d);
            if terms.service != when { continue; }
            // This week's part and whatever is overdue from before (once: what is paid of it is no longer owed).
            let owe = (l.weekly_due + d.overdue).max(l.accrued).min(l.principal + l.accrued);
            if owe > 0.0 { due.push((d, terms, owe)); }
        }
        if due.is_empty() { continue; }
        let total: f32 = due.iter().map(|x| x.2).sum();
        // Short of it: borrow toward it where the law allows (rolling the debt over), as for any outlay.
        if w.purse(Owner::State(jur)) < total { raise(w, jur, total - w.purse(Owner::State(jur)).max(0.0)); }
        let scale = (w.purse(Owner::State(jur)).max(0.0) / total).min(1.0);
        let mut failed = 0.0;
        for (d, terms, owe) in due {
            let lender = w.loans[d.loan.ix()].lender;
            let paid = crate::economy::repay(w, d.loan, owe * scale);
            {
                let j = w.polity.jur_mut(jur);
                j.spending_today += paid;
                j.credit.serviced_today += paid;
            }
            // (Dust of interest left by float precision is forgiven: the note is paid.)
            { let l = &mut w.loans[d.loan.ix()]; if !l.closed && l.principal <= 1e-3 && l.accrued <= 0.05 { l.principal = 0.0; l.accrued = 0.0; l.closed = true; } }
            let unpaid = if w.loans[d.loan.ix()].closed { 0.0 } else { (owe - paid).max(0.0) };
            let broken = unpaid > 0.02 * owe && unpaid > 0.01;
            if let Some(p) = lender_person(w, lender) {
                let f = &mut w.persons[p.ix()].fiscal;
                f.owed_today += owe;
                if broken {
                    f.short_today += unpaid;
                    if terms.on_default != DebtDefault::Partial { f.deferred_today += unpaid; }
                }
            }
            let overdue = if broken && terms.on_default == DebtDefault::Arrears { unpaid } else { 0.0 };
            if let Some(x) = w.polity.jur_mut(jur).debts.iter_mut().find(|x| x.loan == d.loan) { x.overdue = overdue; }
            if !broken { w.loans[d.loan.ix()].missed = 0; continue; }
            failed += unpaid;
            let share = unpaid / total;
            let weight = match terms.on_default { DebtDefault::Partial => 1.0, DebtDefault::Arrears => 0.5, DebtDefault::Reschedule => 0.25 };
            w.polity.jur_mut(jur).credit.reneged += weight * share;
            let l = &mut w.loans[d.loan.ix()];
            match terms.on_default {
                DebtDefault::Arrears => l.missed = l.missed.saturating_add(1),
                DebtDefault::Reschedule => {
                    l.weekly_due = l.principal * (1.0 / terms.term_weeks.max(1.0) + l.rate * DAYS_PER_WEEK as f32);
                    l.missed = 0;
                }
                DebtDefault::Partial => {
                    let off_i = unpaid.min(l.accrued);
                    l.accrued -= off_i;
                    let off_p = (unpaid - off_i).min(l.principal);
                    l.principal -= off_p;
                    l.missed = 0;
                    if l.principal <= 1e-3 && l.accrued <= 1e-3 { l.principal = 0.0; l.accrued = 0.0; l.closed = true; }
                    if let Owner::Firm(f) = lender { if let Some(fm) = w.firms.get_mut(f.ix()) { fm.ext.bank.written_off += off_i + off_p; } }
                }
            }
        }
        if failed > 0.0 {
            super::treasury_shortfall(w, jur, failed);
            let noted = w.polity.jurisdictions[ji].credit.noted;
            if !w.is_fork() && (noted == 0 || day - noted >= 14) {
                w.polity.jur_mut(jur).credit.noted = day.max(1);
                let name = jur_name(w, jur);
                w.chronicle("economy", format!("The treasury of {name} could not pay its lenders {failed:.0} of the {total:.0} that fell due."));
            }
        }
        let loans = &w.loans;
        w.polity.jurisdictions[ji].debts.retain(|d| loans.get(d.loan.ix()).is_some_and(|l| !l.closed));
    }
}

/// Morning: clear the day's borrowing tallies; once a week, lenders' memory of a treasury's failures fades.
pub(crate) fn fold_day(w: &mut World) {
    let week = w.weekday() == 0;
    for j in w.polity.jurisdictions.iter_mut() {
        j.credit.borrowed_today = 0.0;
        j.credit.serviced_today = 0.0;
        if week { j.credit.reneged *= 0.9; }
    }
}
