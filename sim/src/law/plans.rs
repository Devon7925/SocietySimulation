//! Production orders (`Clause::Plan`): which firms must deliver what, at what
//! price, and what follows a shortfall. Whether a firm complies is its
//! manager's decision, made by `economy` with `decide::would_break` against
//! what `plan_stakes` says a shortfall risks; the week's outcome comes back
//! through `plan_outcome`, and a shortfall is an offence with a paper trail.
use super::ctx::*;
use super::index::{idx, ref_of};
use super::*;
use crate::enforce::{self, Offence, Trail};

/// See `law::orders_for`.
pub fn orders_for(w: &World, firm: FirmId) -> Vec<Order> {
    let Some(f) = w.firms.get(firm.ix()) else { return Vec::new() };
    if !f.open { return Vec::new(); }
    let ix = idx(w);
    if ix.plans.is_empty() { return Vec::new(); }
    let place = firm_place(w, firm);
    let mut out = Vec::new();
    for r in &ix.plans {
        let Some(p) = r.plan(w) else { continue };
        if !binds_at(w, r.jur, place) || !firm_truth_with(w, &p.for_, firm, &[]) { continue; }
        let Some(good) = w.codex.good_named(&p.good) else { continue };
        let quota = firm_num_with(w, &p.quota, firm, &[], 0.0);
        if !(quota > 0.0) || !quota.is_finite() { continue; }
        let price = if p.price.trim().is_empty() { None } else { Some(firm_num_with(w, &p.price, firm, &[], 0.0)).filter(|x| x.is_finite() && *x >= 0.0) };
        out.push(Order { statute: r.statute, clause: r.clause as usize, good, quota, price });
    }
    out
}

/// What falling short of an order risks for the firm's manager: (the chance it comes to light, what it would cost
/// them). What `economy` weighs with `decide::would_break` when deciding whether the firm complies.
pub fn plan_stakes(w: &World, firm: FirmId, order: &Order) -> (f32, f32) {
    let Some(m) = firm_person(w, firm) else { return (0.0, 0.0) };
    let Some(r) = ref_of(w, order.statute, order.clause) else { return (0.0, 0.0) };
    let Some(p) = r.plan(w) else { return (0.0, 0.0) };
    let fine = firm_num_with(w, &p.sanction.fine, firm, &[("amount", order.quota)], 0.0).max(0.0);
    let cost = crate::decide::sanction_cost(w, m, &p.sanction, fine);
    let p_detect = enforce::detection_chance(w, m, order.statute, firm_place(w, firm), Trail::Paper).clamp(0.0, 1.0);
    (p_detect, cost)
}

/// See `law::plan_outcome`.
pub fn plan_outcome(w: &mut World, firm: FirmId, order: &Order, delivered: f32) {
    if firm.ix() >= w.firms.len() { return; }
    let Some(r) = ref_of(w, order.statute, order.clause) else { return };
    let Some(p) = r.plan(w).cloned() else { return };
    if delivered + 1e-3 >= order.quota {
        if let Some(s) = w.statute_mut(order.statute) { s.stats.refrained += 1; s.stats.today_refrained += 1; }
        return;
    }
    let Some(m) = firm_person(w, firm) else { return };
    conduct::broke(w, &r);
    let short = (order.quota - delivered).max(0.0);
    let gain = short * crate::economy::market_price(w, order.good);
    let fine = firm_num_with(w, &p.sanction.fine, firm, &[("amount", short)], 0.0).max(0.0);
    let good = w.codex.goods.get(order.good.ix()).map(|g| g.name.clone()).unwrap_or_default();
    let place = firm_place(w, firm);
    enforce::report_offence(w, Offence {
        offender: m, statute: order.statute, clause: order.clause, place, trail: Trail::Paper, gain, stake: gain,
        what: format!("falling {} short of the plan for {good}", coins(short)), sanction: p.sanction.clone(), fine, victim: None, exposure: 2.0,
    });
}
