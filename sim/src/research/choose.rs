//! What is worth studying: an agency's choice among what can be worked on, and what a find looks worth to the
//! one choosing. Everything here reads what the town can see - `TechDef::guess`, `progress`, `shown_grants`, prices,
//! sales, the codex's plain descriptions - and never `TechDef::cost`.
use super::*;
use crate::codex::Recipe;

/// What the town reckons the part of a find nobody can yet make out is worth, in days of the going wage: "something
/// in <field>".
pub const HIDDEN_PRIOR: f32 = 3.0;
/// The spread of a manager's hunches about a find's worth (the sd of the log of a factor).
pub const HUNCH: f32 = 0.35;

/// What a recipe would clear in a station-day at today's prices: what a batch yields, less its inputs, over the
/// hours a batch takes, for eight hours, less the hand's wage for them. Coins; may be negative.
pub fn recipe_margin(w: &World, r: &Recipe) -> f32 {
    let hours: f32 = r.labour.iter().map(|l| l.1).sum::<f32>().max(0.25);
    let out: f32 = r.outputs.iter().map(|(g, q)| q * staff::price(w, *g)).sum::<f32>() * w.codex.yield_now(r.id);
    let inp: f32 = r.inputs.iter().map(|(g, q)| q * w.codex.thrift(r.id, *g) * staff::price(w, *g)).sum();
    let wage = r.labour.first().map(|(s, _)| w.stats.wage.get(s.ix()).copied().filter(|x| *x > 0.0).unwrap_or(w.stats.median_wage.max(w.codex.base_wage))).unwrap_or(w.codex.base_wage);
    (out - inp) / hours * work::DAY_HOURS - wage * work::DAY_HOURS
}

/// What a day of the town's output of a recipe's principal good is worth: what sells of it a day at its price.
fn trade_in(w: &World, r: &Recipe) -> f32 {
    let Some((g, _)) = r.outputs.first() else { return 0.0 };
    w.stats.sold.get(g.ix()).copied().unwrap_or(0.0) * staff::price(w, *g)
}

/// The weights a person puts on the kinds of thing a find can bring: (making and trade, pastimes, the town at large,
/// safety). From their preferences; even weights for nobody in particular.
fn leanings(w: &World, who: Option<PersonId>) -> [f32; 4] {
    let Some(per) = who.and_then(|p| w.get_person(p)) else { return [1.0; 4] };
    let pr = &per.prefs;
    [0.5 + pr[Pref::Wealth] + 0.5 * pr[Pref::Diligence], 0.5 + pr[Pref::Leisure] + 0.5 * pr[Pref::Comfort], 0.5 + pr[Pref::Community] + 0.5 * pr[Pref::Esteem], 0.5 + pr[Pref::Security] + 0.5 * pr[Pref::Family]]
}

/// What the town would gain a day from one grant, as someone with these leanings sees it, in coins.
pub fn grant_worth(w: &World, g: &TechGrant, lean: &[f32; 4]) -> f32 {
    let dw = w.day_wage().max(1e-3);
    let pop = (w.stats.population.max(1) as f32 / 100.0).sqrt();
    match *g {
        TechGrant::Recipe { recipe } => {
            let Some(r) = w.codex.recipes.get(recipe.ix()) else { return 0.0 };
            // A new thing to make counts for more than a new way to make an old one.
            let new_good = r.outputs.first().is_some_and(|(o, _)| !w.codex.recipes.iter().any(|x| x.id != r.id && w.codex.recipe_known(x.id) && x.outputs.first().is_some_and(|(y, _)| y == o)));
            lean[0] * (recipe_margin(w, r).max(0.0) * 2.0 + if new_good { 0.5 * dw } else { 0.0 })
        }
        TechGrant::Practice { .. } => lean[1] * 0.5 * dw * pop,
        TechGrant::Building { .. } => lean[2] * 0.5 * dw * pop,
        TechGrant::Yield { recipe, factor } => lean[0] * w.codex.recipes.get(recipe.ix()).map(|r| trade_in(w, r)).unwrap_or(0.0) * (factor - 1.0).max(0.0) + 0.1 * dw,
        TechGrant::Thrift { recipe, good, factor } => {
            let Some(r) = w.codex.recipes.get(recipe.ix()) else { return 0.0 };
            let per_out = r.inputs.iter().find(|(g, _)| *g == good).map(|(_, q)| *q).unwrap_or(0.0) / r.outputs.first().map(|o| o.1).unwrap_or(1.0).max(1e-3);
            let made = r.outputs.first().map(|(o, _)| w.stats.sold.get(o.ix()).copied().unwrap_or(0.0)).unwrap_or(0.0);
            lean[0] * made * per_out * staff::price(w, good) * (1.0 - factor).max(0.0) + 0.1 * dw
        }
        TechGrant::Capability { levels, .. } => lean[2] * levels as f32 * 1.5 * dw * pop,
        TechGrant::Shield { factor, .. } => lean[3] * (1.0 - factor).max(0.0) * 6.0 * dw * pop,
        TechGrant::Standing { .. } => lean[2] * 1.5 * dw * pop,
    }
}

/// What a find looks worth a day, by what is plain of it, to someone with these leanings: the grants shown, and a
/// guess at whatever is not yet plain. Coins a day.
pub fn tech_worth(w: &World, tech: TechId, lean: &[f32; 4]) -> f32 {
    let shown = shown_grants(w, tech);
    let plain: f32 = shown.iter().map(|g| grant_worth(w, g, lean)).sum();
    plain + HIDDEN_PRIOR * w.day_wage() * (lean.iter().sum::<f32>() / 4.0)
}

/// Scholar-days the town reckons a tech still wants: its guess less what has been done (never less than a tenth of
/// the guess: nobody is sure it is nearly done).
pub fn remaining(w: &World, tech: TechId) -> f32 {
    let t = w.codex.tech(tech);
    (t.guess - t.progress).max(0.1 * t.guess).max(1.0)
}

/// How fast work on a tech can go for want of its materials, as anyone can see it: 1 where every material is sold in
/// town or brought by the traders, else the pace of bare hands (`work::BARE_HANDS`).
pub fn pace(w: &World, tech: TechId) -> f32 {
    let had = |g: GoodId| w.stats.sellers.get(g.ix()).copied().unwrap_or(0) > 0 || w.econ.sellers.get(g.ix()).is_some_and(|s| !s.is_empty()) || crate::economy::import_price(w, g).is_some();
    if w.codex.tech(tech).materials.iter().all(|(g, _)| had(*g)) { 1.0 } else { work::BARE_HANDS }
}

/// What a tech is reckoned to cost to get to from here, in coins at a scholar's day of `wage_day` coins: the
/// scholar-days it still wants at the pace its materials allow, each with its materials.
pub fn outlay(w: &World, tech: TechId, wage_day: f32) -> f32 {
    remaining(w, tech) / pace(w, tech) * (wage_day + staff::materials_a_day(w, tech))
}

/// Who directs an agency's choices: the office holder at its head, else its manager.
pub fn director(w: &World, firm: FirmId) -> Option<PersonId> {
    crate::public::head_of(w, firm).or_else(|| w.get_firm(firm).and_then(|f| f.manager)).filter(|p| w.get_person(*p).is_some_and(|x| x.present))
}

/// The tech an agency told only a field picks among those available in it: the best worth for what it is reckoned to
/// cost, as its director sees it - by their own leanings, with a hunch of their own (the dice) - never by true cost.
/// None if nothing in the field can be worked on. Bounded by the techs.
pub fn pick_in_field(w: &mut World, firm: FirmId, field: FieldId) -> Option<TechId> {
    let lean = leanings(w, director(w, firm));
    let open: Vec<TechId> = available(w).into_iter().filter(|t| w.codex.tech(*t).field == field).collect();
    let mut best: Option<(f32, TechId)> = None;
    let mut dice = w.dice(crate::rng::key("research.hunch"), firm);
    for t in open {
        let worth = tech_worth(w, t, &lean);
        let hunch = (HUNCH * dice.gauss(0.0, 1.0)).exp();
        let score = worth * hunch / outlay(w, t, w.day_wage()).max(1e-3);
        if best.is_none_or(|(s, _)| score > s) { best = Some((score, t)); }
    }
    best.map(|(_, t)| t)
}

/// For an agency told one tech: that tech if it can be worked on now; else the first of what it needs that can (the
/// cheapest-looking), so that the way to it is cleared; None if it is known or nothing toward it can be studied.
pub fn toward(w: &World, tech: TechId) -> Option<TechId> {
    if w.codex.known.get(tech.ix()).copied().unwrap_or(true) { return None; }
    let open = available(w);
    if open.contains(&tech) { return Some(tech); }
    // Walk back through what it needs (bounded by the techs), gathering what can be studied now.
    let mut seen = vec![false; w.codex.techs.len()];
    let mut stack = vec![tech];
    let mut can: Vec<TechId> = Vec::new();
    while let Some(t) = stack.pop() {
        if seen[t.ix()] { continue; }
        seen[t.ix()] = true;
        if open.contains(&t) { can.push(t); continue; }
        for r in &w.codex.tech(t).requires { if !w.codex.known.get(r.ix()).copied().unwrap_or(true) { stack.push(*r); } }
    }
    can.into_iter().min_by(|a, b| remaining(w, *a).total_cmp(&remaining(w, *b)).then(a.cmp(b)))
}

/// What an agency's research task asks of it this morning: the tech to work on, if any. Keeps to the tech it is at
/// while that is still what the task asks (a field's pick is not made afresh each day).
pub fn agency_target(w: &mut World, firm: FirmId, subject: &str) -> Option<TechId> {
    let current = w.research.projects.iter().find(|p| p.funder == firm).map(|p| p.tech);
    if let Some(t) = w.codex.tech_named(subject) {
        if let Some(x) = toward(w, t) { return Some(x); }
        // Already known: carry on in its field.
        let field = w.codex.tech(t).field;
        return field_target(w, firm, field, current);
    }
    let field = w.codex.field_named(subject)?;
    field_target(w, firm, field, current)
}

fn field_target(w: &mut World, firm: FirmId, field: FieldId, current: Option<TechId>) -> Option<TechId> {
    if let Some(c) = current { if w.codex.tech(c).field == field && available(w).contains(&c) { return Some(c); } }
    pick_in_field(w, firm, field)
}
