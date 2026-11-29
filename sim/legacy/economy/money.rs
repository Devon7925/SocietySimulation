//! The doors through which coins pass between this module and `law`: income
//! payments (which `law` credits to the household, less tax) and the
//! treasuries. Everything else in `economy` moves coins directly between
//! households and firms.
use crate::law;
use crate::types::*;

/// Pay a wage, dividend or rent. `law::pay_income` credits the household and
/// withholds tax; the payer must already have been debited. Returns the net received.
pub(crate) fn pay(w: &mut World, p: PersonId, amount: f32, kind: IncomeKind) -> f32 {
    if amount <= 0.0 || amount.is_nan() { return 0.0; }
    #[cfg(test)]
    if stand_in::active() { return stand_in::pay_income(w, p, amount, kind); }
    law::pay_income(w, p, amount, kind)
}

/// Draw on a jurisdiction's treasury. Returns what it actually paid (the caller credits exactly that).
pub(crate) fn from_treasury(w: &mut World, jur: JurId, amount: f32) -> f32 {
    if amount <= 0.0 || amount.is_nan() || jur.ix() >= w.polity.jurisdictions.len() { return 0.0; }
    #[cfg(test)]
    if stand_in::active() { return stand_in::treasury_pay(w, jur, amount); }
    law::treasury_pay(w, jur, amount, None).clamp(0.0, amount)
}

/// Hand coins to a jurisdiction's treasury (the caller has already debited the payer).
pub(crate) fn to_treasury(w: &mut World, jur: JurId, amount: f32) {
    if amount <= 0.0 || amount.is_nan() { return; }
    let jur = if jur.ix() < w.polity.jurisdictions.len() { jur } else { w.polity.town };
    #[cfg(test)]
    if stand_in::active() { return stand_in::treasury_collect(w, jur, amount); }
    law::treasury_collect(w, jur, amount, None);
}

/// Tests only. While `crate::law` is still a stub its money functions move
/// nothing, so coins handed to them would vanish and no test of conservation
/// could pass. These stand in for the documented contract (no taxes) until
/// the real module is present; `active` probes for that once, and with the
/// real module none of this runs.
#[cfg(test)]
pub(crate) mod stand_in {
    use super::*;
    use std::sync::OnceLock;

    pub(crate) fn active() -> bool {
        static STUB: OnceLock<bool> = OnceLock::new();
        *STUB.get_or_init(|| {
            let (mut w, t) = crate::testkit::tiny_world();
            let held = |w: &World| w.hh_of(t.bram).money + w.polity.jurisdictions.iter().map(|j| j.treasury).sum::<f32>();
            let before = held(&w);
            let net = law::pay_income(&mut w, t.bram, 1.0, IncomeKind::Wage);
            net == 0.0 && held(&w) == before
        })
    }
    pub(crate) fn pay_income(w: &mut World, p: PersonId, amount: f32, kind: IncomeKind) -> f32 {
        let inc = &mut w.persons[p.ix()].income;
        match kind {
            IncomeKind::Wage => inc.wage += amount,
            IncomeKind::Profit => inc.profit += amount,
            IncomeKind::Rent => inc.rent += amount,
            IncomeKind::Transfer => inc.transfer += amount,
            IncomeKind::Other => inc.other += amount,
        }
        w.hh_of_mut(p).money += amount;
        amount
    }
    pub(crate) fn treasury_pay(w: &mut World, jur: JurId, amount: f32) -> f32 {
        let j = w.polity.jur_mut(jur);
        let paid = amount.min(j.treasury.max(0.0));
        j.treasury -= paid;
        j.spending_today += paid;
        paid
    }
    pub(crate) fn treasury_collect(w: &mut World, jur: JurId, amount: f32) {
        let j = w.polity.jur_mut(jur);
        j.treasury += amount;
        j.revenue_today += amount;
    }
}
