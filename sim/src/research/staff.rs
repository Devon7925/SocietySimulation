//! Scholars: where a funder's scholars work, and how a funder short of them finds some.
//!
//! An agency founded for research has a budget and, from a `Research` clause, no set number of hands; one with
//! premises it does not need has none. Here its budget becomes places for scholars - as many as it can pay for a
//! day at its wage with the materials their work uses up - and it is seated in a public building of its
//! jurisdiction. A firm researching on its own account wants the scholars its manager chose to keep.
//!
//! Finding them: `economy` posts openings only for crafts a firm's lines use, so a funder short of scholars
//! offers its places itself, each morning, to those in town who know the craft (mastery a quarter or better, the
//! least `economy` takes on), best first, a few a day. Each takes it if it pays them as `economy::best_opening`
//! would reckon it - above what they would work for, and well above anything it means giving up - and the hiring
//! itself goes through `economy::apply_for`, which asks the law for both sides.
use super::*;

/// Most offers a funder makes in one morning.
pub const OFFERS_A_DAY: usize = 6;
/// A scholar's day: the customary working hours on the customary working days.
pub fn terms(w: &World) -> Terms {
    let (a, b) = w.work_hours();
    let from = (a * SLOTS_PER_HOUR as f32).round().clamp(0.0, 95.0) as u8;
    let slots = ((b - a) * SLOTS_PER_HOUR as f32).round().clamp(4.0, 48.0) as u8;
    let mut days = Terms::ALL_DAYS;
    for d in &w.codex.culture.rest_days { days &= !(1u8 << (*d as u32 % DAYS_PER_WEEK)); }
    if days == 0 { days = Terms::ALL_DAYS; }
    Terms::Standing { days, from, slots }
}

/// What a craft goes for an hour in town, else the going wage.
pub fn going(w: &World, craft: SkillId) -> f32 {
    let going = w.stats.median_wage.max(w.codex.base_wage);
    w.stats.wage.get(craft.ix()).copied().filter(|x| *x > 0.0).unwrap_or(going)
}

/// What a funder offers a scholar an hour: what it has set, else what the craft goes for in town.
pub fn wage(w: &World, funder: FirmId, craft: SkillId) -> f32 {
    w.get_firm(funder).and_then(|f| f.wage_of(craft)).filter(|x| *x > 0.0).unwrap_or_else(|| going(w, craft))
}

/// A funder whose places went begging this morning while some who know the craft turned them down offers a little
/// more next time (three in a hundred), up to its cap: what `economy`'s firms do with a place that stands empty.
pub const RAISE: f32 = 1.03;

/// What one scholar costs a funder a day on average over the week, wages and the materials their work uses up.
pub fn cost_a_day(w: &World, funder: FirmId, tech: TechId) -> f32 {
    let t = w.codex.tech(tech);
    let craft = w.codex.field(t.field).scholars;
    let tm = terms(w);
    let pay = wage(w, funder, craft) * tm.hours_per_week() / DAYS_PER_WEEK as f32;
    pay + materials_a_day(w, tech) * tm.hours_per_week() / DAYS_PER_WEEK as f32 / work::DAY_HOURS
}

/// What the materials of a scholar-day on a tech cost at today's prices.
pub fn materials_a_day(w: &World, tech: TechId) -> f32 {
    w.codex.tech(tech).materials.iter().map(|(g, q)| q * price(w, *g)).sum()
}

/// What a unit of a good goes for: lately in town, else what the traders ask, else its base price.
pub fn price(w: &World, g: GoodId) -> f32 {
    let p = crate::economy::market_price(w, g);
    if p > 0.0 { return p; }
    crate::economy::import_price(w, g).filter(|x| *x > 0.0).unwrap_or_else(|| w.codex.goods.get(g.ix()).map(|d| d.base_price).unwrap_or(1.0))
}

/// An agency without premises is seated in a public building of its jurisdiction: the landmark school where it has
/// one, else its hall, else any standing building it owns. Bounded by the jurisdiction's holdings.
pub fn seat(w: &mut World, funder: FirmId) {
    let Some(f) = w.get_firm(funder) else { return };
    if !f.sites.is_empty() { return; }
    let Some(jur) = f.kind.jur() else { return };
    let Some(j) = w.polity.jurisdictions.get(jur.ix()) else { return };
    let mine: Vec<BuildingId> = j.holdings.buildings.iter().copied().filter(|b| w.buildings.get(b.ix()).is_some_and(|x| x.standing)).collect();
    let lm = &w.codex.landmarks;
    let pick = mine.iter().copied().find(|b| w.buildings[b.ix()].kind == lm.school)
        .or_else(|| mine.iter().copied().find(|b| w.buildings[b.ix()].kind == lm.hall))
        .or_else(|| mine.first().copied())
        .or_else(|| {
            // The town's own buildings, for a district's agency that holds none.
            let town = w.polity.town;
            w.polity.jurisdictions.get(town.ix()).and_then(|j| j.holdings.buildings.iter().copied().find(|b| w.buildings.get(b.ix()).is_some_and(|x| x.standing && x.kind == lm.hall)))
        });
    if let Some(b) = pick { crate::economy::take_site(w, funder, b); }
}

/// Those in town who know a craft well enough to be taken on in it (mastery a quarter or better), present and
/// adult, the most masterly first (offers go to them in turn, a different few first each day). Walks the people once.
pub fn knowers(w: &World, craft: SkillId) -> Vec<PersonId> {
    let mut out: Vec<(f32, PersonId)> = Vec::new();
    for per in w.persons.iter() {
        if !per.present || per.jailed_until.is_some() { continue; }
        let m = per.mastery(craft);
        if m < 0.25 || !w.is_adult(per.id) { continue; }
        out.push((m, per.id));
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    out.into_iter().map(|(_, p)| p).collect()
}

/// Would this person take a scholar's place at this wage? As `economy::best_opening` reckons any opening: it must pay
/// them, at their own pace, at least what they would work for, and an engagement it clashes with must pay well
/// short of it (an owner does not leave their own firm).
fn would_take(w: &World, p: PersonId, funder: FirmId, craft: SkillId, tm: &Terms, offer: f32) -> bool {
    let per = &w.persons[p.ix()];
    if per.jobs.iter().any(|e| e.firm == funder && e.skill == craft) { return false; }
    let day = w.day();
    let pay = offer * (0.25 + 0.75 * per.mastery(craft) / 0.67).clamp(0.5, 1.35);
    let clash: Vec<&Engagement> = per.jobs.iter().filter(|e| e.terms.clashes(tm, day) || tm.clashes(&e.terms, day)).collect();
    if clash.iter().any(|e| e.owner) { return false; }
    let bar = if clash.is_empty() { crate::economy::reservation_wage(w, p) } else { clash.iter().map(|e| e.wage).fold(0.0, f32::max) * 1.15 };
    pay >= bar
}

/// Offer a funder's places in a craft to those who know it, until it has `want` scholars or has made its day's
/// offers; if some turned the offer down, it offers a little more tomorrow, up to `cap` an hour. `pool` is `knowers`
/// of the craft. Returns how many were taken on.
pub fn recruit(w: &mut World, funder: FirmId, craft: SkillId, want: u16, pool: &[PersonId], cap: f32) -> u16 {
    let have = work::scholars(w, funder, craft).len() as u16;
    if have >= want || pool.is_empty() { return 0; }
    let short = want - have;
    let offer = wage(w, funder, craft);
    let tm = terms(w);
    {
        let f = &mut w.firms[funder.ix()];
        if f.wage_of(craft).is_none() { f.set_wage(craft, offer); }
        match f.wanted.iter_mut().find(|(s, _)| *s == craft) { Some(e) => e.1 = short, None => f.wanted.push((craft, short)) }
    }
    let mut taken = 0;
    let mut tried = 0;
    let mut refused = false;
    // Start somewhere different each day so that the same few are not asked over and over.
    let start = (w.day() as usize).wrapping_mul(31).wrapping_add(funder.0 as usize) % pool.len();
    for k in 0..pool.len() {
        if taken >= short || tried >= OFFERS_A_DAY { break; }
        let p = pool[(start + k) % pool.len()];
        if !w.persons[p.ix()].present || w.persons[p.ix()].jobs.iter().any(|e| e.firm == funder && e.skill == craft) { continue; }
        if !would_take(w, p, funder, craft, &tm, offer) { refused = true; continue; }
        tried += 1;
        let o = crate::economy::Opening { firm: funder, skill: craft, terms: tm, wage: offer };
        if crate::economy::apply_for(w, p, &o) { taken += 1; }
    }
    if taken < short && refused && offer * RAISE <= cap { w.firms[funder.ix()].set_wage(craft, offer * RAISE); }
    taken
}

/// A funder lets its scholars in a craft go (its own research is over). Bounded by its staff.
pub fn release(w: &mut World, funder: FirmId, craft: SkillId, why: &str) {
    for p in work::scholars(w, funder, craft) { crate::economy::leave_engagement(w, p, funder, why); }
    if let Some(f) = w.firms.get_mut(funder.ix()) { f.wanted.retain(|(s, _)| *s != craft); }
}
