//! Work: who would take what, the firm's side of a hiring, payroll at the close, gigs.
use super::book::*;
use super::Opening;
use crate::codex::Want;
use crate::statute::{Act, Action, Priced};
use crate::types::*;

/// How many openings a seeker hears of beyond the firms their household already deals with (word of mouth).
const HEARD_OF: usize = 4;

/// See `economy::reservation_wage`. The least they would take for an hour: what a day's living costs their
/// household shared over the hours its members work, raised by what they have put by and what comes in without
/// working, lowered by diligence; the more hours they already work, the dearer another hour. A duty to hold work
/// makes them less choosy.
pub fn reservation_wage(w: &World, p: PersonId) -> f32 {
    let Some(per) = w.get_person(p) else { return f32::INFINITY };
    let h = &w.households[per.household.ix()];
    let col = w.stats.cost_of_living.max(0.01);
    let members = h.members.iter().filter(|m| w.persons[m.ix()].present).count().max(1) as f32;
    let earners = h.members.iter().filter(|m| { let x = &w.persons[m.ix()]; x.present && x.age_on(w.day()) >= ADULT_AGE }).count().max(1) as f32;
    // Coins an hour the household must earn to live, with each earner working an ordinary day.
    let (from, slots) = work_slots(w);
    let _ = from;
    let day_hours = slots as f32 / SLOTS_PER_HOUR as f32;
    let need = col * members / earners / day_hours.max(1.0);
    let put_by = (h.money + h.deposited()) / (col * members * 30.0);
    let unearned = per.income.unearned_avg / (col * members).max(0.01);
    let diligence = per.prefs[Pref::Diligence];
    let leisure = per.prefs[Pref::Leisure];
    let worked = per.hours_per_week() / 40.0;
    let mut r = need * (0.5 + 0.6 * (1.0 - diligence) + 0.4 * leisure) * (1.0 + 0.5 * put_by.min(3.0) + unearned.min(2.0)) * (1.0 + worked * worked);
    if crate::law::duty(w, p, Action::HoldJob).is_some() { r *= 0.5; }
    // Hunger makes anyone less particular.
    let fed = crate::life::want_now(w, p, Want::Sustenance) / 100.0;
    r *= 0.6 + 0.4 * fed;
    r.max(0.0)
}

/// See `economy::qualifies`: present and adult; mastery enough for the work, unless the firm has had a place
/// standing empty long enough that it will take on a learner, or a learner's work would pay this morning (a
/// harvest that will not wait); an agency's eligibility; the watch's own rule.
pub fn qualifies(w: &World, firm: FirmId, p: PersonId, skill: SkillId) -> bool {
    let Some(per) = w.get_person(p) else { return false };
    if !per.present || !w.is_adult(p) || per.jailed_until.is_some() { return false; }
    let Some(f) = w.get_firm(firm) else { return false };
    if let Some(a) = w.polity.agency_of(firm) {
        if !a.def.eligibility.trim().is_empty() && !crate::scope::person_bool(w, &a.def.eligibility, p, true) { return false; }
        if a.def.tasks.iter().any(|t| matches!(t, crate::statute::Task::Enforce { .. })) && !crate::enforce::eligible_for(w, firm, p) { return false; }
    }
    if skill == w.codex.common { return true; }
    let m = w.skill_of(p, skill);
    let learners = f.ext.skills.iter().find(|b| b.skill == skill).is_some_and(|b| b.unfilled >= 2 || b.learners);
    m >= 0.25 || learners
}

/// What an opening is worth to someone by the hour, net of what the law would take.
fn net(w: &World, p: PersonId, wage: f32, hours: f32) -> f32 {
    if hours <= 0.0 { return wage; }
    let gross = wage * hours;
    (gross - crate::law::expected_tax(w, p, gross, IncomeKind::Wage)) / hours
}

/// The opening a firm has in a craft just now, on its terms.
pub fn opening_at(w: &World, firm: FirmId, skill: SkillId) -> Option<Opening> {
    let f = w.get_firm(firm)?;
    if !f.open || f.wants(skill) == 0 { return None; }
    let terms = f.ext.terms.iter().find(|(s, _)| *s == skill).map(|(_, t)| *t)?;
    Some(Opening { firm, skill, terms, wage: f.wage_of(skill)? })
}

/// See `economy::best_opening`. Openings at firms the household knows (where it shops, where its members
/// work) and a few it hears of; the best by net pay that clears the reservation wage and fits around their
/// engagements - or that pays enough better than an engagement it clashes with to be worth giving that one up.
pub fn best_opening(w: &World, p: PersonId) -> Option<Opening> {
    let per = w.get_person(p)?;
    if !per.present || !w.is_adult(p) || per.jailed_until.is_some() { return None; }
    let h = &w.households[per.household.ix()];
    let mut firms: Vec<FirmId> = Vec::new();
    // (Each firm once, in the order first heard of: a mark per firm rather than a look down the list.)
    let mut seen = vec![0u64; w.firms.len() / 64 + 1];
    let mut add = |f: FirmId| {
        let (k, b) = (f.ix() / 64, 1u64 << (f.ix() % 64));
        match seen.get_mut(k) { Some(x) => if *x & b == 0 { *x |= b; firms.push(f) }, None => if !firms.contains(&f) { firms.push(f) } }
    };
    for (_, f) in &h.econ.known_sellers { add(*f); }
    for m in &h.members { for e in &w.persons[m.ix()].jobs { add(e.firm); } }
    let n = w.econ.hiring.len();
    if n > 0 {
        for k in 0..HEARD_OF.min(n) {
            let i = (hash01(p.0 as u64, w.day() as u64, k as u64) * n as f32) as usize % n;
            add(w.econ.hiring[i].0);
        }
    }
    let reserve = reservation_wage(w, p);
    let day = w.day();
    // One who has a craft whose day-work is going begging today will not bind themselves for less than it pays (a
    // fifth off for its being by the day). A few gigs at most are looked at: today's, in their crafts.
    let reserve = {
        let mine = |s: SkillId| s != w.codex.common && w.skill_of(p, s) >= 0.25;
        let best = if per.skills.iter().any(|(s, m)| *s != w.codex.common && *m >= 0.25) {
            w.gigs.iter().filter(|g| g.day == day && g.taker.is_none() && mine(g.skill)).map(gross_rate).fold(0.0f32, f32::max)
        } else { 0.0 };
        if best > 0.0 { reserve.max(0.8 * net(w, p, best, 8.0)) } else { reserve }
    };
    // The walk there and back counts against an engagement's pay (an hour's pay for an hour on the road).
    let home = w.home_of(p).unwrap_or(per.loc);
    let commute = |f: FirmId, hours: f32| -> f32 {
        let walk = w.firms.get(f.ix()).and_then(|x| x.sites.first()).and_then(|b| w.buildings.get(b.ix())).map(|b| w.travel_slots(home, b.place)).unwrap_or(0);
        hours / (hours + 2.0 * walk as f32 / SLOTS_PER_HOUR as f32).max(0.1)
    };
    let mut best: Option<(f32, Opening)> = None;
    for f in firms {
        let Some(fm) = w.get_firm(f) else { continue };
        for (s, n) in &fm.wanted {
            if *n == 0 { continue; }
            let Some(o) = opening_at(w, f, *s) else { continue };
            if per.jobs.iter().any(|e| e.firm == f && e.skill == *s) || !qualifies(w, f, p, *s) { continue; }
            let hours = hours_a_day(&o.terms);
            let pay = net(w, p, o.wage * efficiency(w, *s, w.skill_of(p, *s)).max(0.5), hours) * commute(f, hours);
            // An opening that clashes must beat what it would replace by a margin.
            let clash: Vec<&Engagement> = per.jobs.iter().filter(|e| e.terms.clashes(&o.terms, day) || o.terms.clashes(&e.terms, day)).collect();
            let bar = if clash.is_empty() { reserve } else {
                if clash.iter().any(|e| e.owner) { continue; }
                clash.iter().map(|e| { let h = hours_a_day(&e.terms); net(w, p, e.wage, h) * commute(e.firm, h) }).fold(0.0, f32::max) * 1.15
            };
            if pay < bar { continue; }
            if best.as_ref().is_none_or(|b| pay > b.0) { best = Some((pay, o)); }
        }
    }
    best.map(|b| b.1)
}

/// See `economy::apply_for`.
pub fn apply_for(w: &mut World, p: PersonId, o: &Opening) -> bool {
    let Some(f) = w.get_firm(o.firm) else { return false };
    if !f.open { return false; }
    w.firms[o.firm.ix()].ext.skill(o.skill).applied_today += 1;
    let f = &w.firms[o.firm.ix()];
    if f.wants(o.skill) == 0 || !qualifies(w, o.firm, p, o.skill) { return false; }
    // The firm pays a learner less, by how far they fall short of a fair hand.
    let m = w.skill_of(p, o.skill);
    let mut wage = f.wage_of(o.skill).unwrap_or(o.wage) * (efficiency(w, o.skill, m) / efficiency(w, o.skill, 0.67)).clamp(0.5, 1.2);
    let site = f.sites.first().copied().unwrap_or(BuildingId(0));
    let place = w.get_building(site).map(|b| b.place).unwrap_or(w.map.heart);
    let manager = f.manager;
    // The law on wages: the manager keeps to a floor or does not.
    if let Some(b) = crate::law::price_bounds(w, Priced::Wage(Some(o.skill)), p, wage, place) {
        if wage < b.min || wage > b.max {
            let bound = wage.clamp(b.min, b.max);
            let v = match manager { Some(m) => crate::law::price_breach(w, m, &b, Priced::Wage(Some(o.skill)), wage, (wage - bound).abs() * 40.0, place), None => crate::law::Verdict::Refrained(b.statute) };
            match v { crate::law::Verdict::Refrained(_) => wage = bound, crate::law::Verdict::Stopped(_) => return false, _ => {} }
        }
    }
    let hours = hours_a_day(&o.terms);
    let work = Act::new(Action::Work, place, wage * hours * 5.0).work(o.skill, wage, hours).firm(o.firm);
    if !crate::law::attempt(w, p, &work).proceeds() { return false; }
    if let Some(m) = manager {
        if m != p {
            let mut act = Act::new(Action::Employ, place, wage * hours * 5.0).work(o.skill, wage, hours).firm(o.firm).other(p);
            act.building = Some(site);
            if !crate::law::attempt(w, m, &act).proceeds() { return false; }
        }
    }
    // Leave what this replaces.
    let day = w.day();
    let clash: Vec<FirmId> = w.persons[p.ix()].jobs.iter().filter(|e| e.terms.clashes(&o.terms, day) || o.terms.clashes(&e.terms, day)).map(|e| e.firm).collect();
    if clash.iter().any(|f| w.persons[p.ix()].jobs.iter().any(|e| e.firm == *f && e.owner)) { return false; }
    for c in clash { super::leave_engagement(w, p, c, "left for better pay"); }
    if !super::engage(w, o.firm, p, o.skill, o.terms, wage, false) { return false; }
    let f = &mut w.firms[o.firm.ix()];
    if let Some(e) = f.wanted.iter_mut().find(|(s, _)| *s == o.skill) { e.1 = e.1.saturating_sub(1); }
    f.wanted.retain(|(_, n)| *n > 0);
    f.ext.skill(o.skill).unfilled = 0;
    crate::law::emit(w, crate::statute::EventKind::Hire, p);
    let (fname, role) = (w.firms[o.firm.ix()].name.clone(), w.codex.role_of(o.skill).to_string());
    w.note(p, "work", format!("Taken on at {} as a {} at {:.2} an hour.", fname, role, wage));
    if let Some(m) = manager { if m != p { let who = w.persons[p.ix()].full_name(); w.note(m, "work", format!("Took on {} as a {}.", who, role)); } }
    true
}

/// The day's open gigs as they stood when a slot began: by their hours and craft, and in each, best paid an hour
/// first.
#[derive(Clone, Debug, Default)]
pub struct GigBoard {
    /// The slot it was drawn up in, plus one (nought: never).
    slot: u32,
    /// The gigs posted by then are those up to this one.
    upto: Option<GigId>,
    /// For each (from, slots) and craft: (pay an hour, gig, where it stood in `World::gigs`), best first, the
    /// earlier posted first among equals. (By craft, so that one who lacks it passes over a gig that starts too
    /// late for a learner without weighing each.)
    hours: Vec<((u8, u8), SkillId, Vec<(f32, GigId, u32)>)>,
}

/// Draw up the board for this slot (`World::gig_board`): before anyone wakes in it. Bounded by the gigs up.
pub fn board_gigs(w: &mut World) {
    let mut b = std::mem::take(&mut w.gig_board);
    let (day, now) = (w.day(), w.slot_of_day());
    b.slot = w.slot + 1;
    b.upto = w.gigs.last().map(|g| g.id);
    let mut open: Vec<((u8, u8), SkillId, f32, GigId, u32)> = w.gigs.iter().enumerate()
        .filter(|(_, g)| g.day == day && g.taker.is_none() && still_open(g, now))
        .map(|(i, g)| ((g.from, g.slots), g.skill, gross_rate(g), g.id, i as u32)).collect();
    open.sort_unstable_by(|x, y| x.0.cmp(&y.0).then(x.1.cmp(&y.1)).then(y.2.total_cmp(&x.2)).then(x.3.cmp(&y.3)));
    // (The lists are kept from slot to slot, emptied, so that their room is not asked for again each time.)
    let mut lists = std::mem::take(&mut b.hours);
    for (_, _, v) in lists.iter_mut() { v.clear(); }
    let mut k = 0;
    for (hours, skill, rate, id, at) in open {
        if !(k > 0 && b.hours[k - 1].0 == hours && b.hours[k - 1].1 == skill) {
            let mut v = lists.pop().map(|x| x.2).unwrap_or_default();
            v.clear();
            b.hours.push((hours, skill, v));
            k += 1;
        }
        b.hours[k - 1].2.push((rate, id, at));
    }
    w.gig_board = b;
}

/// Whether a gig untaken is still to be had: until half its hours are gone (whoever takes it late works and is
/// paid for what is left: `gig_done`).
fn still_open(g: &Gig, now: u32) -> bool { g.from as u32 + g.slots as u32 / 2 >= now }

/// What a gig pays an hour before tax and the walk.
fn gross_rate(g: &Gig) -> f32 { g.pay / (g.slots as f32 / SLOTS_PER_HOUR as f32).max(0.25) }

/// See `economy::best_gig`. The best by what it comes to an hour, net of tax and over the walk, of those that clear
/// the reservation wage and fit around their engagements (the first posted among equals).
pub fn best_gig(w: &World, p: PersonId) -> Option<GigId> {
    let per = w.get_person(p)?;
    if !per.present || !w.is_adult(p) { return None; }
    let day = w.day();
    let now = w.slot_of_day();
    // (Reckoned at the first gig that could be theirs: most wakings find none open.)
    let mut reserve: Option<f32> = None;
    let mut best: Option<(f32, GigId)> = None;
    // Whether gig hours clash with their engagements. (A gig's few slots today are all it covers, so asking of
    // each of them whether an engagement covers it - its stint begun yesterday included - finds every clash; walking
    // the engagement's fortnight of stints, as `Terms::clashes` the other way about would, finds no more.)
    let clashes = |(from, slots): (u8, u8)| -> bool {
        let t = Terms::Casual { day, from, slots };
        per.jobs.iter().any(|e| t.clashes(&e.terms, day))
    };
    // (Off the board, gigs keep a few hours between them: whether those clash is reckoned once each.)
    let seen: std::cell::RefCell<Vec<((u8, u8), bool)>> = Default::default();
    let clash = |h: (u8, u8)| -> bool {
        let mut m = seen.borrow_mut();
        match m.iter().find(|(x, _)| *x == h) {
            Some((_, c)) => *c,
            None => { let c = clashes(h); m.push((h, c)); c }
        }
    };
    // What a gig comes to for them an hour, if it is one they would take.
    let weigh = |g: &Gig, reserve: f32, best: Option<(f32, GigId)>| -> Option<f32> {
        let hours = g.slots as f32 / SLOTS_PER_HOUR as f32;
        // (What it pays before tax and the walk is the most it could come to.)
        let most = margin(gross_rate(g));
        if most < reserve || best.is_some_and(|b| most < b.0) { return None; }
        // A craft they lack: a work short of hands takes on whoever turns up as it starts (those who can do the
        // work have had their pick), paid for what a learner gets done - and the learner learns.
        let k = if g.skill == w.codex.common { 1.0 } else { w.skill_of(p, g.skill) };
        let learner = k < 0.25;
        if learner && now + SLOTS_PER_HOUR / 2 < g.from as u32 { return None; }
        let walk = w.travel_slots(per.loc, g.place) as f32 / SLOTS_PER_HOUR as f32;
        let share = if learner { learner_share(w, g.skill, k) } else { 1.0 };
        let wage = if learner { apprentice_share(w, per, g.skill, k, share) } else { 1.0 } * g.pay / hours.max(0.25);
        // Tax takes nothing back (no levy's rate is below nothing): the wage over the walk is the most it comes
        // to, and the tax need not be reckoned for a gig that could not be the best even untaxed.
        let most = margin(wage * hours / (hours + walk));
        if most < reserve || best.is_some_and(|b| most < b.0) { return None; }
        let per_hour = net(w, p, wage, hours) * hours / (hours + walk);
        (per_hour >= reserve).then_some(per_hour)
    };
    let better = |v: f32, id: GigId, best: Option<(f32, GigId)>| best.is_none_or(|b| v > b.0 || (v == b.0 && id < b.1));
    let board = &w.gig_board;
    if board.slot == w.slot + 1 {
        // (The lists of the same hours stand together: whether those clash is asked once.)
        let mut last: Option<((u8, u8), bool)> = None;
        for (hours, skill, list) in &board.hours {
            // Best paid first: once what one pays before tax and the walk cannot come to the best so far (or to
            // what they would work for), nor can any after it - and if the best paid cannot, the list is passed
            // over without asking whether its hours clash.
            let Some(&(top, ..)) = list.first() else { continue };
            let reserve = *reserve.get_or_insert_with(|| reservation_wage(w, p));
            if margin(top) < reserve || best.is_some_and(|b| margin(top) < b.0) { continue; }
            // A craft they lack, in hours that start too late for a learner to be taken on: none of these is theirs.
            if now + SLOTS_PER_HOUR / 2 < hours.0 as u32 && *skill != w.codex.common && w.skill_of(p, *skill) < 0.25 { continue; }
            let c = match last { Some((h, c)) if h == *hours => c, _ => { let c = clashes(*hours); last = Some((*hours, c)); c } };
            if c { continue; }
            for &(rate, id, at) in list {
                let g = match w.gigs.get(at as usize) { Some(g) if g.id == id => g, _ => match w.gig(id) { Some(g) => g, None => continue } };
                if g.taker.is_some() { continue; }
                let most = margin(rate);
                if most < reserve || best.is_some_and(|b| most < b.0) { break; }
                if let Some(v) = weigh(g, reserve, best) { if better(v, id, best) { best = Some((v, id)); } }
            }
        }
        // And any posted since the board was drawn up.
        let from = match board.upto { Some(u) => w.gigs.partition_point(|g| g.id <= u), None => 0 };
        for g in w.gigs[from..].iter().filter(|g| g.day == day && g.taker.is_none() && still_open(g, now)) {
            let reserve = *reserve.get_or_insert_with(|| reservation_wage(w, p));
            if clash((g.from, g.slots)) { continue; }
            if let Some(v) = weigh(g, reserve, best) { if better(v, g.id, best) { best = Some((v, g.id)); } }
        }
        return best.map(|b| b.1);
    }
    // No board for this slot (a world just loaded, or asked from outside a step): all of the day's postings.
    for g in w.gigs.iter().filter(|g| g.day == day && g.taker.is_none() && still_open(g, now)) {
        let reserve = *reserve.get_or_insert_with(|| reservation_wage(w, p));
        if clash((g.from, g.slots)) { continue; }
        if let Some(v) = weigh(g, reserve, best) { if better(v, g.id, best) { best = Some((v, g.id)); } }
    }
    best.map(|b| b.1)
}

/// A bound on a pay an hour, with a hair of room for the rounding of `net`.
fn margin(x: f32) -> f32 { x + x.abs() * 1e-5 + 1e-6 }

/// What a learner reckons a gig in a craft they lack is worth to them, as a share of what it pays a fair hand: what
/// they are paid of it now (`share`), and the full pay once they have learnt enough to be a fair hand, over the days
/// ahead they look to (half a year to two, by `Pref::Patience`), learning at the pace the craft sets (a day's
/// stint at a time: `life::learn`).
pub fn apprentice_share(w: &World, per: &Person, skill: SkillId, mastery: f32, share: f32) -> f32 {
    let learn_days = w.codex.skills.get(skill.ix()).map(|s| s.learn_days).unwrap_or(0.0).max(1.0) / per.aptitude(w.slot).max(0.1);
    // Days of stints to a fair hand (a quarter), and what they are paid on the way (from now to a fair hand's
    // first efficiency, on the mean).
    let to_fair = learn_days * ((1.0 - mastery.clamp(0.0, 0.24)) / 0.75).ln().max(0.0);
    let on_the_way = 0.5 * (share + learner_share(w, skill, 0.25).min(1.0));
    let ahead = DAYS_PER_YEAR as f32 * (0.5 + 1.5 * per.prefs[Pref::Patience].clamp(0.0, 1.0));
    ((to_fair.min(ahead) * on_the_way + (ahead - to_fair).max(0.0)) / ahead).clamp(share, 1.0)
}

/// What a learner (under a fair hand in the craft) is paid of a gig, and gets done of it: their efficiency at it.
pub fn learner_share(w: &World, skill: SkillId, mastery: f32) -> f32 { super::book::efficiency(w, skill, mastery).min(1.0) }

/// The day's close: each firm pays its hands for the slots worked today, as far as its till goes, through
/// `law::pay_income`; then the payroll levy. What it cannot pay it owes, and those unpaid for days leave.
/// Walks each firm's staff.
pub fn payroll(w: &mut World) {
    for fi in 0..w.firms.len() {
        if w.firms[fi].staff.is_empty() { continue; }
        let firm = FirmId(fi as u32);
        let staff = w.firms[fi].staff.clone();
        let mut paid_total = 0.0;
        let mut leavers = Vec::new();
        for p in staff {
            let per = &w.persons[p.ix()];
            let mut due = 0.0;
            for (i, e) in per.jobs.iter().enumerate() {
                if e.firm != firm || e.owner { continue; }
                let slots = per.work.slots_today.iter().find(|(j, _)| *j as usize == i).map(|(_, s)| *s).unwrap_or(0);
                due += e.wage * slots as f32 / SLOTS_PER_HOUR as f32;
            }
            if due <= 0.0 { continue; }
            // What `pay_income` returns is net of withholding: what left the till is the gross paid.
            let before = w.firms[fi].cash;
            crate::law::pay_income(w, Owner::Firm(firm), p, due, IncomeKind::Wage);
            let gross_paid = (before - w.firms[fi].cash).max(0.0);
            paid_total += gross_paid;
            let short = (due - gross_paid).max(0.0);
            let ws = &mut w.persons[p.ix()].work;
            if short > 0.01 * due { ws.unpaid_days += 1; w.firms[fi].ext.wages_owed += short; } else { ws.unpaid_days = 0; }
            if w.persons[p.ix()].work.unpaid_days >= 3 { leavers.push(p); }
        }
        w.firms[fi].today.wages += paid_total;
        if paid_total > 0.0 {
            let tax = crate::law::payroll_tax(w, firm, paid_total);
            w.firms[fi].today.tax += tax;
        }
        for p in leavers {
            w.persons[p.ix()].work.unpaid_days = 0;
            super::leave_engagement(w, p, firm, "went unpaid");
            w.note(p, "work", "Gave up working where the wages had not been paid.");
        }
    }
}

/// Owed wages are paid off first, when a till has coin again.
pub fn pay_arrears(w: &mut World, firm: FirmId) {
    let f = &w.firms[firm.ix()];
    let owed = f.ext.wages_owed;
    if owed <= 0.0 || f.cash <= 0.0 { return; }
    // Paid to the hands still there, shared as they stand; arrears to those gone are written off.
    let staff: Vec<PersonId> = f.staff.iter().copied().filter(|p| w.persons[p.ix()].jobs.iter().any(|e| e.firm == firm && !e.owner)).collect();
    let pay = owed.min(f.cash * 0.5);
    w.firms[firm.ix()].ext.wages_owed = 0.0;
    if staff.is_empty() { return; }
    let each = pay / staff.len() as f32;
    let mut total = 0.0;
    for p in staff { total += crate::law::pay_income(w, Owner::Firm(firm), p, each, IncomeKind::Wage); }
    w.firms[firm.ix()].today.wages += total;
    w.firms[firm.ix()].ext.wages_owed = (owed - pay).max(0.0);
}

/// Let go the most recently taken-on hand in a craft who is neither owner nor manager. False if there is none.
pub fn lay_off(w: &mut World, firm: FirmId, skill: SkillId, why: &str) -> bool {
    let f = &w.firms[firm.ix()];
    let mut pick: Option<(i32, PersonId)> = None;
    for p in &f.staff {
        if Some(*p) == f.manager { continue; }
        for e in w.persons[p.ix()].jobs.iter().filter(|e| e.firm == firm && e.skill == skill && !e.owner) {
            if pick.is_none_or(|(d, q)| e.since > d || (e.since == d && p.0 > q.0)) { pick = Some((e.since, *p)); }
        }
    }
    let Some((_, p)) = pick else { return false };
    let name = w.firms[firm.ix()].name.clone();
    super::leave_engagement(w, p, firm, why);
    w.note(p, "work", format!("Let go by {}: {}.", name, why));
    true
}
