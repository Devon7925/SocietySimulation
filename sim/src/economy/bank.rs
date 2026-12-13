//! Lending and banks. Anyone may lend: a household with coin to spare lends to a firm short of working coin at
//! what its head's patience and taste for risk ask (`decide::lending_rate`), as far as the law allows (`Lend`,
//! `Borrow`, the bounds on interest); a default loses it what the pledge does not cover. A bank is a firm that
//! takes deposits. It pays and charges rates it sets itself, lends to those it judges good risks (judged as well
//! as the town's reckoning lets it see), keeps what reserve it chooses, and fails when it cannot pay a depositor
//! what they ask. Depositors who fear that it will fail take their coin out first. A deposit is a claim on its
//! till, never coin.
use super::book::*;
use crate::codex::Capability;
use crate::statute::{Act, Action, Priced};
use crate::types::*;

/// Weeks over which a loan is to be paid off.
const TERM_WEEKS: f32 = 10.0;

/// The chance a lender reckons that a borrower it knows only by what it can see fails it, and what of the debt it
/// then loses (unsecured; a pledge brings most of it back).
const DOUBT: f32 = 0.1;
const LOSS: f32 = 0.6;
const LOSS_SECURED: f32 = 0.2;

/// Banks in town (a short list, rebuilt each morning), and the households with coin to spare that would lend
/// some of it: what they have beyond twice their cushion, more of it the more patient their head (as they would
/// put it by in a bank).
pub fn rebuild_banks(w: &mut World) {
    w.econ.banks = w.firms.iter().filter(|f| f.open && f.bank.is_some()).map(|f| f.id).collect();
    w.econ.lenders = w.households.iter().filter_map(|h| {
        let head = w.head_of(h.id)?;
        let spare = h.money - 2.0 * crate::decide::cushion(w, h);
        (spare > 1.0).then(|| (h.id, spare * (0.3 + 0.5 * w.persons[head.ix()].prefs[Pref::Patience])))
    }).collect();
}

/// The least a household would lend at over a loan's term (`decide::lending_rate`: its head's patience and taste
/// for risk against the doubt any lender has of a borrower), never below what a bank would pay it to put it by.
fn private_rate(w: &World, head: PersonId, secured: bool) -> f32 {
    let deposit = w.econ.banks.iter().filter_map(|b| w.firms[b.ix()].bank.as_ref()).map(|k| k.pays).fold(0.0f32, f32::max);
    crate::decide::lending_rate(w, head, DOUBT, if secured { LOSS_SECURED } else { LOSS }, TERM_WEEKS * 7.0).max(deposit)
}

/// A borrower's income a day as a lender can see it: a household's members' usual income, a firm's usual profit
/// and a fifth of its takings.
fn income_of(w: &World, o: Owner) -> f32 {
    match o {
        Owner::Household(h) => w.households.get(h.ix()).map(|hh| hh.members.iter().map(|m| w.persons[m.ix()].income.avg).sum()).unwrap_or(0.0),
        Owner::Firm(f) => w.get_firm(f).map(|f| f.avg_profit.max(0.0) + 0.2 * f.yesterday.revenue).unwrap_or(0.0),
        Owner::State(j) => w.polity.jurisdictions.get(j.ix()).map(|j| j.revenue_today).unwrap_or(0.0),
        Owner::None => 0.0,
    }
}
fn loans_of(w: &World, o: Owner) -> &[LoanId] {
    match o { Owner::Household(h) => w.households.get(h.ix()).map(|h| h.loans.as_slice()).unwrap_or(&[]), Owner::Firm(f) => w.get_firm(f).map(|f| f.loans.as_slice()).unwrap_or(&[]), _ => &[] }
}

/// A lender's judgement of a borrower: the daily rate it would lend at, or None. What it sees of the borrower's
/// income is off by an error that shrinks with the town's `Reckoning`; a record of missed payments counts
/// against; a building pledged of enough worth stands in for income.
pub fn judge(w: &World, lender: Owner, base_rate: f32, borrower: Owner, amount: f32, secured_on: Option<BuildingId>) -> Option<f32> {
    if lender == borrower || amount <= 0.0 { return None; }
    let reck = w.codex.level(Capability::Reckoning) as f32;
    let salt = match lender { Owner::Firm(f) => f.0 as u64, Owner::Household(h) => h.0 as u64 + 7_000_000, _ => 1 };
    let who = match borrower { Owner::Firm(f) => f.0 as u64, Owner::Household(h) => h.0 as u64 + 9_000_000, _ => 2 };
    let err = (hash01(salt, who, (w.day() / 7) as u64) - 0.5) * 1.6 / (1.0 + reck);
    let seen = income_of(w, borrower) * (1.0 + err).max(0.1);
    let (mut owed_weekly, mut missed) = (0.0, 0u32);
    for l in loans_of(w, borrower).iter().filter_map(|l| w.loans.get(l.ix())) {
        if l.borrower != borrower { continue; }
        if !l.closed { owed_weekly += l.weekly_due; }
        missed += l.missed as u32 + if l.closed && l.principal > 0.0 { 3 } else { 0 };
    }
    let rate = base_rate * (1.0 + 0.3 * missed as f32);
    let due = amount * (1.0 / TERM_WEEKS + rate * 7.0);
    let room = 0.35 * seen * 7.0 - owed_weekly;
    let pledge = secured_on.and_then(|b| w.get_building(b)).filter(|b| b.standing && b.owner == borrower).map(|b| b.value * b.condition).unwrap_or(0.0);
    if pledge >= 1.25 * amount { return Some(rate); }
    if due <= room && missed < 3 { return Some(rate * (1.0 + due / room.max(1e-3))); }
    None
}

// integration:
/// The share of what a bank owes its depositors that it keeps in its till: its own choice, or the law's floor
/// (`law::reserve_floor`) where that is higher.
pub(crate) fn reserve_of(w: &World, bank: FirmId) -> f32 {
    w.firms.get(bank.ix()).map(|f| f.ext.bank.reserve).unwrap_or(0.0).max(crate::law::reserve_floor(w, bank))
}

/// See `economy::loan_offer`.
pub fn loan_offer(w: &World, borrower: Owner, amount: f32, secured_on: Option<BuildingId>) -> Option<(Owner, f32)> { offer(w, borrower, amount, secured_on, false) }

fn offer(w: &World, borrower: Owner, amount: f32, secured_on: Option<BuildingId>, venture: bool) -> Option<(Owner, f32)> {
    let mut best: Option<(Owner, f32)> = None;
    let mut consider = |o: Owner, r: Option<f32>| if let Some(r) = r { if best.is_none_or(|b| r < b.1) { best = Some((o, r)); } };
    for b in &w.econ.banks {
        let f = &w.firms[b.ix()];
        let Some(bk) = f.bank.as_ref() else { continue };
        let lendable = f.cash - reserve_of(w, *b) * bk.owed();
        if lendable < amount { continue; }
        consider(Owner::Firm(*b), judge(w, Owner::Firm(*b), bk.charges, borrower, amount, secured_on));
    }
    // A state lender for such as this borrower, on the terms its mandate sets (`public` reckons who qualifies
    // and how much it will put out); it still judges the borrower as any lender would.
    if let Some((firm, rate, max)) = crate::public::agency_loan_terms(w, borrower) {
        if amount <= max && w.get_firm(firm).is_some_and(|f| f.open && f.cash >= amount) {
            consider(Owner::Firm(firm), judge(w, Owner::Firm(firm), rate, borrower, amount, secured_on));
        }
    }
    // Anyone with the coin to spare, at the least they would take, judging the borrower as a bank would.
    for &(h, can) in w.econ.lenders.iter().filter(|_| venture) {
        if can < amount { continue; }
        let Some(head) = w.head_of(h) else { continue };
        let rate = private_rate(w, head, secured_on.is_some());
        if rate.is_finite() { consider(Owner::Household(h), judge(w, Owner::Household(h), rate, borrower, amount, secured_on)); }
    }
    best
}

/// Borrow `amount` from the best lender who will (`venture`: for a firm's working coin, which townspeople with coin
/// to spare lend as well as the banks): the parties ask the law (`Lend`, `Borrow`, the bounds on interest), then
/// the coin moves. The loan, if made.
pub fn seek_loan(w: &mut World, borrower: Owner, amount: f32, venture: bool) -> Option<LoanId> {
    if amount <= 0.0 || amount.is_nan() { return None; }
    let secured = w.holdings_of(borrower).and_then(|h| h.buildings.iter().copied().find(|b| w.buildings[b.ix()].standing && !w.loans.iter().any(|l| !l.closed && l.secured_on == Some(*b))));
    let unsecured = offer(w, borrower, amount, None, venture);
    let offer = unsecured.or_else(|| secured.and_then(|b| offer(w, borrower, amount, Some(b), venture)));
    let Some((lender, mut rate)) = offer else {
        for b in w.econ.banks.clone() { let bb = &mut w.firms[b.ix()].ext.bank; bb.refused += amount; }
        return None;
    };
    let pledge = if unsecured.is_some() { None } else { secured };
    let place = w.map.heart;
    let (lp, bp) = (w.answerable(lender), w.answerable(borrower));
    if let Some(b) = bp {
        if let Some(bd) = crate::law::price_bounds(w, Priced::Interest, b, rate, place) {
            if rate > bd.max {
                let v = match lp { Some(l) => crate::law::price_breach(w, l, &bd, Priced::Interest, rate, (rate - bd.max) * amount * 70.0, place), None => crate::law::Verdict::Refrained(bd.statute) };
                match v { crate::law::Verdict::Refrained(_) => { if bd.max < rate * 0.6 { return None; } rate = bd.max; } crate::law::Verdict::Stopped(_) => return None, _ => {} }
            }
        }
    }
    let mut lend_act = Act::new(Action::Lend, place, amount * rate * 70.0);
    lend_act.price = rate;
    lend_act.quantity = amount;
    if let Owner::Firm(f) = lender { lend_act.firm = Some(f); }
    if let Some(l) = lp { if !crate::law::attempt(w, l, &lend_act).proceeds() { return None; } }
    let mut borrow_act = lend_act.clone();
    borrow_act.action = Action::Borrow;
    if let Some(b) = bp { if !crate::law::attempt(w, b, &borrow_act).proceeds() { return None; } }
    let weekly = amount * (1.0 / TERM_WEEKS + rate * 7.0);
    let id = super::lend(w, lender, borrower, amount, rate, weekly, pledge)?;
    if let Owner::Household(h) = lender { if let Some(e) = w.econ.lenders.iter_mut().find(|e| e.0 == h) { e.1 -= amount; } }
    if let Owner::Firm(f) = borrower { w.firms[f.ix()].ext.borrowed_day = w.day(); }
    Some(id)
}

/// Interest runs on every loan not yet closed. Each night; bounded by the loans open.
pub fn accrue(w: &mut World) {
    let open = std::mem::take(&mut w.econ.open_loans);
    let mut keep = Vec::with_capacity(open.len());
    for id in open {
        let Some(l) = w.loans.get_mut(id.ix()) else { continue };
        if l.closed { continue; }
        l.accrued += l.principal * l.rate;
        keep.push(id);
    }
    w.econ.open_loans = keep;
}

/// The week's payments on every open loan: the borrower pays what falls due; three weeks missed and the lender
/// takes what was pledged and writes off the rest.
pub fn service(w: &mut World) {
    for id in w.econ.open_loans.clone() {
        let l = w.loans[id.ix()].clone();
        // (A treasury's notes are paid as its law says: `law`'s public debt.)
        if l.closed || w.day() - l.since < 7 || matches!(l.borrower, Owner::State(_)) { continue; }
        let due = l.weekly_due.max(l.accrued).min(l.principal + l.accrued);
        // A borrower short of coin draws on its deposits first.
        if w.purse(l.borrower) < due {
            if let Owner::Household(h) = l.borrower {
                for (bank, amt) in w.households[h.ix()].deposits.clone() { if w.purse(l.borrower) >= due { break; } super::withdraw(w, l.borrower, bank, amt.min(due - w.purse(l.borrower))); }
            }
        }
        let paid = super::repay(w, id, due);
        let ln = &mut w.loans[id.ix()];
        if paid + 1e-3 < 0.9 * due { ln.missed = ln.missed.saturating_add(1); } else { ln.missed = 0; }
        if ln.missed >= 3 && !ln.closed { default(w, id); }
    }
}

/// A borrower has defaulted: the lender takes the building pledged (if the borrower still holds it), and what is
/// still owed beyond its worth is written off.
pub fn default(w: &mut World, id: LoanId) {
    let l = w.loans[id.ix()].clone();
    let owed = l.principal + l.accrued;
    let mut recovered = 0.0;
    if let Some(b) = l.secured_on {
        if w.buildings.get(b.ix()).is_some_and(|x| x.owner == l.borrower && x.standing) {
            let parcel = w.buildings[b.ix()].parcel;
            recovered = w.buildings[b.ix()].value * w.buildings[b.ix()].condition;
            crate::housing::convey(w, parcel, l.lender, 0.0);
        }
    }
    let lost = (owed - recovered).max(0.0);
    let ln = &mut w.loans[id.ix()];
    ln.closed = true;
    if let Owner::Firm(f) = l.lender { if let Some(fm) = w.firms.get_mut(f.ix()) { fm.ext.bank.written_off += lost; } }
    if !w.is_fork() {
        let (a, b) = (w.owner_name(l.lender), w.owner_name(l.borrower));
        w.chronicle("economy", format!("{} could not pay what they owed {}; {:.0} written off.", b, a, lost));
    }
}

/// Weekly: each bank pays its depositors their interest (as income), reconsiders its rates and its reserve; each
/// household with coin to spare weighs putting it by, and each depositor weighs whether its bank is safe.
pub fn week(w: &mut World) {
    for b in w.econ.banks.clone() {
        let f = &w.firms[b.ix()];
        let Some(bk) = f.bank.clone() else { continue };
        // Interest to depositors, in coin while the till allows; else added to what is owed them.
        for (o, amt) in bk.deposits.clone() {
            let due = amt * bk.pays * 7.0;
            if due <= 0.0 { continue; }
            let paid = match o {
                Owner::Household(h) => match w.head_of(h) { Some(p) => { let before = w.firms[b.ix()].cash; crate::law::pay_income(w, Owner::Firm(b), p, due, IncomeKind::Interest); before - w.firms[b.ix()].cash } None => 0.0 },
                other => w.transfer(Owner::Firm(b), other, due),
            };
            w.firms[b.ix()].today.interest += paid;
            if paid + 1e-4 < due { credit_claim(w, b, o, due - paid); }
        }
        // Rates and reserve, by what the week showed; never below what the law requires.
        let floor = crate::law::reserve_floor(w, b);
        let manager_risk = w.firms[b.ix()].manager.map(|m| w.persons[m.ix()].prefs[Pref::Risk]).unwrap_or(0.5);
        let f = &mut w.firms[b.ix()];
        let owed = f.bank.as_ref().map(|x| x.owed()).unwrap_or(0.0);
        let bb = &mut f.ext.bank;
        // The reserve it keeps: more the warier its manager and the more it has lately lost.
        let fear = (bb.written_off / owed.max(1.0)).min(0.5);
        bb.reserve = (0.12 + 0.25 * (1.0 - manager_risk) + fear).clamp(0.05, 0.9).max(floor);
        let idle = f.cash - bb.reserve * owed;
        let bank = f.bank.as_mut().expect("listed as a bank");
        if bb.short > 0.0 { bank.charges *= 1.05; bank.pays *= 1.05; } else if idle > 0.3 * owed.max(1.0) { bank.charges *= 0.97; bank.pays *= 0.95; }
        bank.charges = bank.charges.clamp(0.0001, 0.05);
        bank.pays = bank.pays.clamp(0.0, bank.charges * 0.8);
        bb.short = 0.0;
        bb.refused = 0.0;
        bb.failed *= 0.5;
        bb.written_off *= 0.8;
    }
    // Households: put by, or take out, or flee a bank they fear.
    if w.econ.banks.is_empty() { return; }
    for hi in 0..w.households.len() {
        if w.households[hi].members.is_empty() { continue; }
        let h = HouseholdId(hi as u32);
        let Some(head) = w.head_of(h) else { continue };
        let me = Owner::Household(h);
        // Fear of each bank it uses.
        for (bank, amt) in w.households[hi].deposits.clone() {
            if fears(w, head, bank, amt) { let got = super::withdraw(w, me, bank, amt); if got > 0.0 { w.note(head, "money", format!("Took {:.0} out of {} for fear it would fail.", got, w.firms[bank.ix()].name)); } }
        }
        let hh = &w.households[hi];
        let cushion = crate::decide::cushion(w, hh);
        let spare = hh.money - 2.0 * cushion;
        if spare > 0.0 {
            // The bank paying best among those it does not fear.
            let pick = w.econ.banks.iter().copied().filter(|b| !fears(w, head, *b, spare)).max_by(|a, b| {
                let (x, y) = (w.firms[a.ix()].bank.as_ref().map(|k| k.pays).unwrap_or(0.0), w.firms[b.ix()].bank.as_ref().map(|k| k.pays).unwrap_or(0.0));
                x.total_cmp(&y).then(b.cmp(a))
            });
            let patience = w.persons[head.ix()].prefs[Pref::Patience];
            if let Some(b) = pick { if w.firms[b.ix()].bank.as_ref().is_some_and(|k| k.pays > 0.0) { super::deposit(w, me, b, spare * (0.3 + 0.5 * patience)); } }
        } else if hh.money < cushion && hh.deposited() > 0.0 {
            let need = cushion * 1.5 - hh.money;
            for (bank, amt) in w.households[hi].deposits.clone() { let got = super::withdraw(w, me, bank, amt.min(need)); if got >= need { break; } }
        }
    }
}

/// Does a depositor fear for what they have in a bank? What they can see: a bank that has lately failed to pay
/// someone (word of it travels at once), or loans lately written off against what it owes, and - as far as the
/// town keeps records - how thin its till stands against its debts. Weighed against the interest they would
/// forgo, by how much they mind risk.
pub fn fears(w: &World, p: PersonId, bank: FirmId, amount: f32) -> bool {
    let Some(f) = w.get_firm(bank) else { return true };
    let Some(bk) = f.bank.as_ref() else { return true };
    if !f.open { return true; }
    let bb = &f.ext.bank;
    if bb.failed > 0.0 { return true; }
    let owed = bk.owed().max(1.0);
    let records = w.codex.level(Capability::Records) as f32;
    let thin = ((0.1 - f.cash / owed) / 0.1).clamp(0.0, 1.0) * (records / (1.0 + records));
    let losses = (bb.written_off / owed * 4.0).clamp(0.0, 1.0);
    let p_fail = (0.6 * losses + 0.4 * thin).clamp(0.0, 1.0);
    let risk = w.persons[p.ix()].prefs[Pref::Risk];
    let expected_loss = p_fail * amount * 0.5;
    let interest = amount * bk.pays * 28.0;
    expected_loss * (1.5 - risk) > interest + 0.02 * amount
}

/// Add to what a bank owes a depositor, without coin moving (interest it could not pay in coin).
fn credit_claim(w: &mut World, bank: FirmId, who: Owner, amount: f32) {
    if let Some(b) = w.firms[bank.ix()].bank.as_mut() { match b.deposits.iter_mut().find(|(o, _)| *o == who) { Some(e) => e.1 += amount, None => b.deposits.push((who, amount)) } }
    if let Owner::Household(h) = who { let d = &mut w.households[h.ix()].deposits; match d.iter_mut().find(|(b, _)| *b == bank) { Some(e) => e.1 += amount, None => d.push((bank, amount)) } }
}

/// The bank lends what it can spare to firms and households that come asking (they call `seek_loan`); a bank
/// with coin idle beyond its reserve also offers it at its rate to the firms it knows are short. (Their asking
/// is their own decision: see `manage::till`.)
pub fn bank_failed(w: &mut World, bank: FirmId, short: f32) {
    if let Some(f) = w.firms.get_mut(bank.ix()) { f.ext.bank.failed += short.max(1.0); }
    if !w.is_fork() { let n = w.firms[bank.ix()].name.clone(); w.chronicle("economy", format!("{} could not pay its depositors what they asked, and has failed.", n)); }
    super::close_firm(w, bank, "it could not meet its depositors");
}

/// A shut bank settles: its till is shared among depositors in proportion to their claims; what it cannot pay
/// they lose. Loans owed to it are left with its owners' estate (here: written off; borrowers keep the coin).
pub fn wind_up(w: &mut World, bank: FirmId) {
    let Some(bk) = w.firms[bank.ix()].bank.take() else { return };
    let owed = bk.owed();
    let cash = w.firms[bank.ix()].cash;
    let share = if owed > 0.0 { (cash / owed).min(1.0) } else { 0.0 };
    for (o, amt) in &bk.deposits {
        w.transfer(Owner::Firm(bank), *o, amt * share);
        if let Owner::Household(h) = o { w.households[h.ix()].deposits.retain(|(b, _)| *b != bank); }
    }
    for l in w.firms[bank.ix()].loans.clone() {
        let ln = &mut w.loans[l.ix()];
        if ln.lender == Owner::Firm(bank) && !ln.closed { ln.closed = true; }
    }
    w.firms[bank.ix()].bank = Some(Bank { deposits: Vec::new(), pays: bk.pays, charges: bk.charges });
}
