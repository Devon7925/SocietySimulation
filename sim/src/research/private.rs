//! A firm's own research: whether to begin, keeping at it, giving it up, and holding what it finds.
use super::*;
use crate::statute::{Act, Action};

/// Scholars a firm means to keep at most on its own research.
pub const MOST_SCHOLARS: u16 = 4;
/// Days a firm keeps trying to find scholars before it gives the work up.
pub const PATIENCE_DAYS: i32 = 28;
/// A firm looks at research once in this many days (a rotating share of firms each morning).
pub const LOOK_EVERY: i32 = 28;

/// What holding a recipe alone would bring this firm a day: what it would clear on as many stations as it has of the
/// recipe's kind of premises (at least one, at most four), less what the lines it would give up for them clear.
/// Zero if it has no premises where the recipe can be worked and does not sell what it makes. Coins a day.
pub fn worth_to(w: &World, firm: FirmId, recipe: RecipeId) -> f32 {
    let Some(f) = w.get_firm(firm) else { return 0.0 };
    let Some(r) = w.codex.recipes.get(recipe.ix()) else { return 0.0 };
    let premises = f.sites.iter().any(|b| w.buildings.get(b.ix()).is_some_and(|x| x.standing && x.kind == r.building));
    let sells = r.outputs.first().is_some_and(|(g, _)| f.price_of(*g).is_some() || f.has(*g) > 0.0);
    if !premises && !sells { return 0.0; }
    let stations: u16 = f.lines.iter().filter(|l| w.buildings.get(l.site.ix()).is_some_and(|b| b.kind == r.building)).map(|l| l.stations).sum();
    let stations = (stations.max(1)).min(4) as f32;
    let new = choose::recipe_margin(w, r);
    // What it now makes of the same good, by the best of its own ways.
    let old = f.lines.iter().filter(|l| w.codex.recipe(l.recipe).outputs.first().map(|o| o.0) == r.outputs.first().map(|o| o.0)).map(|l| choose::recipe_margin(w, w.codex.recipe(l.recipe))).fold(f32::NEG_INFINITY, f32::max);
    let gain = if old.is_finite() { new - old.max(0.0) } else { new };
    (gain * stations).max(0.0)
}

/// Does the firm's work already use this craft (so that scholars' hours there could not be told from the lines')?
fn uses_craft(w: &World, firm: FirmId, craft: SkillId) -> bool {
    w.get_firm(firm).is_some_and(|f| f.lines.iter().any(|l| w.codex.recipe(l.recipe).labour.iter().any(|(s, _)| *s == craft)))
}

/// The best research a firm could take up on its own account, as its manager would see it: the tech (one whose shown
/// grants include a recipe it could use or sell, studied in a craft its lines do not use), what holding that recipe
/// for `HELD_DAYS` would bring in, what getting there would cost (scholars and materials, by the town's guess), and
/// how many scholars it would keep. None if nothing is worth a look. Bounded by the techs available and their grants.
pub fn prospect(w: &World, firm: FirmId) -> Option<(TechId, f32, f32, u16)> {
    let f = w.get_firm(firm)?;
    if !f.open || f.is_agency() || f.is_bank() || f.sites.is_empty() { return None; }
    let cash = f.cash;
    let tm = staff::terms(w);
    let n_days = tm.hours_per_week() / DAYS_PER_WEEK as f32 / work::DAY_HOURS;
    let mut best: Option<(f32, TechId, f32, f32, u16)> = None; // (gain over cost, tech, gain, cost, scholars)
    for t in available(w) {
        let craft = w.codex.field(w.codex.tech(t).field).scholars;
        if uses_craft(w, firm, craft) { continue; }
        let a_day: f32 = shown_grants(w, t).iter().map(|g| match g { TechGrant::Recipe { recipe } => worth_to(w, firm, *recipe), _ => 0.0 }).sum();
        if a_day <= 0.0 { continue; }
        let gain = a_day * HELD_DAYS as f32;
        let left = choose::remaining(w, t) / choose::pace(w, t);
        let one = staff::cost_a_day(w, firm, t);
        // As many scholars as it could keep for a fortnight from half its till, within reason.
        let n = ((cash / 2.0 / (one * 14.0).max(1e-3)).floor() as u16).clamp(0, MOST_SCHOLARS);
        if n == 0 { continue; }
        let cost = left / (n as f32 * n_days).max(1e-3) * one * n as f32;
        let ratio = gain / cost.max(1e-3);
        if best.is_none_or(|b| ratio > b.0) { best = Some((ratio, t, gain, cost, n)); }
    }
    best.map(|(_, t, g, c, n)| (t, g, c, n))
}

/// See `research::consider_private`.
pub fn consider(w: &mut World, firm: FirmId) -> bool {
    let Some(f) = w.get_firm(firm) else { return false };
    if w.research.projects.iter().any(|p| p.funder == firm) { return false; }
    let Some(manager) = f.manager.filter(|m| w.get_person(*m).is_some_and(|p| p.present)) else { return false };
    let Some((tech, gain, cost, n)) = prospect(w, firm) else { return false };
    let t = w.codex.tech(tech);
    // How sure anyone can be of the guess: less the further the work has gone.
    let spread = 1.0 - (t.progress / t.guess.max(1.0)).clamp(0.0, 0.9);
    let tm = staff::terms(w);
    let n_days = tm.hours_per_week() / DAYS_PER_WEEK as f32 / work::DAY_HOURS;
    let wait = choose::remaining(w, tech) / choose::pace(w, tech) / (n as f32 * n_days).max(1e-3);
    if !crate::decide::would_venture(w, manager, gain, spread, cost, wait) { return false; }
    if begin(w, firm, tech).is_err() { return false; }
    let day = w.day();
    w.research.private.retain(|p| p.firm != firm);
    w.research.private.push(Private { firm, tech, scholars: n, since: day, gain, cost });
    let (fname, tname) = (w.firms[firm.ix()].name.clone(), w.codex.tech(tech).name.clone());
    w.note(manager, "work", format!("Set scholars of {fname}'s own to work at {tname}, reckoning it worth {gain:.0} against {cost:.0}."));
    true
}

/// A firm's own research ends: its project is dropped and its scholars let go.
pub fn wind_up(w: &mut World, firm: FirmId, why: &str) {
    let Some(p) = w.research.private.iter().find(|p| p.firm == firm).copied() else { return };
    w.research.private.retain(|x| x.firm != firm);
    w.research.projects.retain(|x| x.funder != firm);
    let craft = w.codex.field(w.codex.tech(p.tech).field).scholars;
    if w.get_firm(firm).is_some_and(|f| f.open) && !uses_craft(w, firm, craft) { staff::release(w, firm, craft, why); }
}

/// Morning, for each firm at its own research: give it up if the firm has shut, the tech is no longer to be had, the
/// till can no longer carry the scholars a few days, or no scholar could be found for weeks. Bounded by the
/// firms at research.
pub fn keep_on(w: &mut World) {
    let day = w.day();
    for p in w.research.private.clone() {
        let open = w.get_firm(p.firm).is_some_and(|f| f.open);
        let at_it = w.research.projects.iter().any(|x| x.funder == p.firm && x.tech == p.tech);
        if !open || !at_it || !available(w).contains(&p.tech) { wind_up(w, p.firm, "the firm's own research has ended"); continue; }
        let craft = w.codex.field(w.codex.tech(p.tech).field).scholars;
        let have = work::scholars(w, p.firm, craft).len() as f32;
        let a_day = staff::cost_a_day(w, p.firm, p.tech);
        if w.firms[p.firm.ix()].cash < 3.0 * a_day * have.max(1.0) { wind_up(w, p.firm, "the firm can no longer pay for its scholars"); continue; }
        if have == 0.0 && day - p.since > PATIENCE_DAYS { wind_up(w, p.firm, "no scholars were to be had"); continue; }
    }
}

/// Morning: held recipes whose day has come become common knowledge, and each holder asks whether it may lawfully
/// go on keeping its find to itself. Keeping it is put to the law as the holder producing the recipe as its only
/// maker: `Action::Produce` with `recipe` set, `share_of_market` 1 and `quantity` the days it has been held. A
/// statute that forbids that - `forbid produce when share_of_market >= 1 and quantity > 14`, say - shortens the hold
/// for those who keep the law, and a holder who would rather comply (`law::attempt`) gives the recipe to the town.
/// Bounded by the recipes held.
pub fn holds(w: &mut World) {
    let day = w.day();
    let lapsed: Vec<RecipeId> = w.research.held.iter().filter(|(_, _, until)| *until <= day).map(|(r, _, _)| *r).collect();
    w.research.held.retain(|(_, _, until)| *until > day);
    for r in lapsed { let n = w.codex.recipe(r).name.clone(); w.chronicle("research", format!("How to do {n} is common knowledge now.")); }
    for (r, firm, until) in w.research.held.clone() {
        let Some(f) = w.get_firm(firm) else { continue };
        if !f.open { w.research.held.retain(|h| h.0 != r); continue; }
        let Some(manager) = f.manager.filter(|m| w.get_person(*m).is_some_and(|p| p.present)) else { continue };
        let site = f.lines.iter().find(|l| l.recipe == r).map(|l| l.site).or_else(|| f.sites.first().copied()).unwrap_or(BuildingId(0));
        let good = w.codex.recipe(r).outputs.first().map(|o| o.0);
        let left = (until - day).max(1) as f32;
        let value = worth_to(w, firm, r).max(0.1 * w.day_wage()) * left;
        let mut act: Act = crate::economy::firm_act(w, firm, Action::Produce, site, good, Some(r), value);
        act.share_of_market = 1.0;
        act.quantity = (day - (until - HELD_DAYS)).max(0) as f32;
        if !crate::law::attempt(w, manager, &act).proceeds() {
            w.research.held.retain(|h| h.0 != r);
            let (fname, rname) = (w.firms[firm.ix()].name.clone(), w.codex.recipe(r).name.clone());
            w.chronicle("research", format!("{fname} gives how to do {rname} to the town, as the law now asks."));
        }
    }
}
