//! Research: scholars, progress, discovery; a firm's own research.
//!
//! STATUS: written. Files: `work` (the day's close: hours into scholar-days, materials, guesses, finds and their
//! spillover), `staff` (where scholars work, what they are offered, finding them), `choose` (what a find looks
//! worth and what an agency picks), `private` (a firm's own research and holding what it finds). v1's
//! `sim/legacy/research/` funded ten fixed fields; here the fields and techs are the codex's graph.
//!
//! How it works
//! ------------
//!  * A **project** is a funder (an agency with a `research` task, or any firm that chooses to) pointing its
//!    scholars at one tech whose requirements are known. Scholars are its staff engaged in the craft of the
//!    tech's field (`FieldDef::scholars`). An agency told only a *field* lets its manager pick among what is
//!    available by the town's guesses (`TechDef::guess`, `shown_grants`).
//!  * Each day's close (before `economy` clears the day's labour): for each project, the scholar-hours put in
//!    (`economy::labour_today(firm, craft)`), scaled by each scholar's mastery and learning, turn into
//!    scholar-days of `TechDef::progress`, using up the tech's `materials` per scholar-day from the funder's stock
//!    (`economy::take_firm_stock`; short of materials, less is done).
//!  * The town works from **guesses**. `TechDef::cost` is hidden: nothing outside this module may read it. What
//!    people see is `guess` (wrong by up to a factor of three at first, drawn toward the truth as progress
//!    accumulates: maintain it here) and `shown_grants` (how much of what it grants is plain depends on `clarity`).
//!  * On reaching its cost a tech is **discovered** (`discover`). If a firm did it alone the recipes it grants
//!    are that firm's alone for a time (`ResearchState::held`) before they become common knowledge - unless the
//!    law says otherwise. Each morning the holder's manager puts keeping it to the law as producing the recipe as
//!    its only maker (`law::attempt(Produce)` with `recipe` set, `share_of_market` 1, `quantity` the days held): a
//!    statute that forbids that shortens the hold (or, written without the days, forbids holding), and a manager
//!    who keeps the law gives the recipe to the town (`private::holds`).
//!  * **Agencies.** An agency with a `research` task is seated in a public building of its jurisdiction and offers
//!    places in the field's craft: as many as its budget pays for at the going wage with their materials, or the
//!    staff its mandate sets. `economy` posts openings only for crafts on a firm's lines, so a funder short of
//!    scholars offers its places itself to those who know the craft (`staff::recruit`, hiring through
//!    `economy::apply_for`), and offers a little more each day that some turn it down, up to what its budget bears.
//!  * **Private research.** Each morning a twenty-eighth of the firms look (`consider_private`): what holding a
//!    shown recipe alone for `HELD_DAYS` would clear, against scholars and materials by the town's guess, weighed
//!    by the manager (`decide::would_venture`). A firm at its own research keeps a few scholars and gives up when
//!    its till cannot carry them or none can be had.
//!  * **Learning.** Scholars learn their craft by doing (`economy::work_done` calls `life::learn`), so a funder's
//!    pace rises as its scholars master the craft; a find gives each tech that needed it a head start.
//!
//! What this module owns: `Codex::{known, capability, yield_of, thrift_of}` and `TechDef::{progress, guess}` (the
//! only parts of the codex that ever change), and `World::research`.
use crate::codex::{Effect, TechGrant};
use crate::types::*;
use serde::{Deserialize, Serialize};

pub mod choose;
pub mod private;
pub mod staff;
pub mod work;

/// Someone's scholars pointed at something.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub funder: FirmId,
    pub tech: TechId,
    pub since: i32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ResearchState {
    pub projects: Vec<Project>,
    /// Recipes held by the firm that found them, and the day they become common knowledge.
    pub held: Vec<(RecipeId, FirmId, i32)>,
    /// What is true of the whole town from techs found (`TechGrant::Standing`), and hazards blunted town-wide.
    pub standing: Vec<Effect>,
    pub shields: Vec<(crate::codex::HazardId, f32)>,
    /// The day each tech was found (by `TechId`; -1 for those known at the founding).
    pub found_day: Vec<(TechId, i32)>,
    // research:
    /// What the town reckoned each tech would take before anyone worked at it (the codex's first `guess`), kept
    /// from the first day of work so that the guess can be drawn from it toward the truth.
    pub first_guess: Vec<(TechId, f32)>,
    /// Who has put work into each tech so far. A firm whose scholars alone found a tech holds what it grants.
    pub contrib: Vec<(TechId, FirmId)>,
    /// Firms researching on their own account: what they mean to keep on, and when they began.
    pub private: Vec<Private>,
    /// Scholar-days of work each funder got done at the last close (after materials), for those who watch.
    pub done: Vec<(FirmId, f32)>,
    /// Scholar-days done since the founding, all funders together.
    pub total_done: f32,
}

/// A firm's own research, as its manager means to carry it on.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Private {
    pub firm: FirmId,
    pub tech: TechId,
    /// Scholars it means to keep.
    pub scholars: u16,
    pub since: i32,
    /// What the manager reckoned, on beginning, the find would bring in over the hold, and cost.
    pub gain: f32,
    pub cost: f32,
}

/// Days a firm keeps to itself a recipe it discovered alone, where no statute says otherwise.
pub const HELD_DAYS: i32 = 2 * DAYS_PER_YEAR as i32;

/// The techs that could be worked on now: not yet known, every requirement known. REAL.
pub fn available(w: &World) -> Vec<TechId> {
    let known = |t: TechId| w.codex.known.get(t.ix()).copied().unwrap_or(false);
    w.codex.techs.iter().filter(|t| !known(t.id) && t.requires.iter().all(|r| known(*r))).map(|t| t.id).collect()
}

/// What is plain to the town about what an undiscovered tech would grant: all of it when found; before that,
/// the first `clarity` share of its grants, to the nearest whole grant (so a tech that grants one thing shows it when its
/// clarity is a half or more). The rest is "something in <field>". REAL.
pub fn shown_grants(w: &World, tech: TechId) -> Vec<TechGrant> {
    let Some(t) = w.codex.techs.get(tech.ix()) else { return Vec::new() };
    if w.codex.known.get(tech.ix()).copied().unwrap_or(false) { return t.grants.clone(); }
    let n = ((t.clarity.clamp(0.0, 1.0) * t.grants.len() as f32).round() as usize).min(t.grants.len());
    t.grants.iter().take(n).cloned().collect()
}

/// May this firm work this recipe: is it known to the town (and not held by another firm that found it), or is
/// it this firm's own find? `economy::add_line` asks. REAL.
pub fn may_use(w: &World, firm: FirmId, recipe: RecipeId) -> bool {
    let day = w.day();
    if let Some((_, holder, until)) = w.research.held.iter().find(|(r, _, _)| *r == recipe) { if *until > day { return *holder == firm; } }
    w.codex.recipe_known(recipe)
}

/// What is true of the whole town from what it has found: `public::rebuild_reach` folds the place effects among
/// these into every place, and `life` / `demography` read the rest as they would a dose on everyone. REAL.
pub fn standing_effects(w: &World) -> Vec<Effect> { w.research.standing.clone() }
/// The multiple by which a hazard's harm is cut town-wide by what is known. REAL.
pub fn shield(w: &World, hazard: crate::codex::HazardId) -> f32 { w.research.shields.iter().filter(|(h, _)| *h == hazard).map(|(_, f)| *f).product() }

/// Point a funder's scholars at a tech (replacing whatever they were at). Err if it cannot be worked on yet. REAL.
pub fn begin(w: &mut World, funder: FirmId, tech: TechId) -> Result<(), String> {
    if funder.ix() >= w.firms.len() { return Err("there is no such firm".into()); }
    if !available(w).contains(&tech) { return Err("that cannot be studied yet".into()); }
    let day = w.day();
    w.research.projects.retain(|p| p.funder != funder);
    w.research.projects.push(Project { funder, tech, since: day });
    Ok(())
}

/// A tech becomes known: everything it grants applies from now on - recipes, practices and building types
/// become usable (`Codex::has`), yields and thrift change, capabilities rise, hazards are blunted, standing
/// effects hold. `by` is the firm that found it alone, if one did: the recipes it grants are then that firm's
/// for `HELD_DAYS`. Chronicles it and `law::emit_about(Discovery)`. Also the door for tests and for worldgen's
/// "known at the founding". REAL.
pub fn discover(w: &mut World, tech: TechId, by: Option<FirmId>) {
    let Some(t) = w.codex.techs.get(tech.ix()).cloned() else { return };
    if w.codex.known.len() < w.codex.techs.len() { w.codex.known.resize(w.codex.techs.len(), false); }
    if w.codex.known[tech.ix()] { return; }
    w.codex.known[tech.ix()] = true;
    if w.codex.yield_of.len() < w.codex.recipes.len() { w.codex.yield_of.resize(w.codex.recipes.len(), 1.0); }
    let day = w.day();
    for g in &t.grants {
        match *g {
            TechGrant::Recipe { recipe } => if let Some(f) = by { w.research.held.push((recipe, f, day + HELD_DAYS)); },
            TechGrant::Practice { .. } | TechGrant::Building { .. } => {}
            TechGrant::Yield { recipe, factor } => if let Some(y) = w.codex.yield_of.get_mut(recipe.ix()) { *y = if *y > 0.0 { *y * factor } else { factor }; },
            TechGrant::Thrift { recipe, good, factor } => w.codex.thrift_of.push((recipe, good, factor)),
            TechGrant::Capability { capability, levels } => { let c = &mut w.codex.capability[capability as usize]; *c = c.saturating_add(levels); }
            TechGrant::Shield { hazard, factor } => w.research.shields.push((hazard, factor)),
            TechGrant::Standing { effect } => w.research.standing.push(effect),
        }
    }
    w.research.projects.retain(|p| p.tech != tech);
    w.research.found_day.push((tech, day));
    w.stats.techs_known = w.codex.known.iter().filter(|k| **k).count() as u32;
    let who = by.and_then(|f| w.get_firm(f)).map(|f| format!(" by the scholars of {}", f.name)).unwrap_or_default();
    w.chronicle("research", format!("{} has been worked out{who}: {}.", t.name, t.gloss));
    crate::law::emit_about(w, crate::statute::EventKind::Discovery, None);
}

/// Morning (after `public` has funded the agencies, before `economy` plans): held recipes whose time is up become
/// common knowledge, and holders ask the law whether they may go on holding (`private::holds`); agencies with a
/// `research` task choose or confirm what they study (`begin`; told a field, the director picks by the town's
/// guesses and what is shown, see `choose`), are seated, and offer the places their budget pays for; firms at their
/// own research keep on or give up, and a rotating share of firms weigh beginning (`consider_private`); every
/// funder lays in the materials for the day's work (`economy::procure`). Bounded by the agencies, the projects, a
/// twenty-eighth of the firms, and - only on a morning when some funder is short of scholars - one walk over the
/// people per craft wanted.
pub fn start_of_day(w: &mut World) {
    private::holds(w);
    // Projects whose funder has shut, whose tech is found, or (an agency) whose mandate no longer asks for it, end.
    let keep: Vec<bool> = w.research.projects.iter().map(|p| {
        let open = w.get_firm(p.funder).is_some_and(|f| f.open);
        let known = w.codex.known.get(p.tech.ix()).copied().unwrap_or(true);
        let mandated = !w.get_firm(p.funder).is_some_and(|f| f.is_agency()) || research_task(w, p.funder).is_some();
        open && !known && mandated
    }).collect();
    let mut i = 0;
    w.research.projects.retain(|_| { i += 1; keep[i - 1] });
    // Agencies: bounded by the agencies.
    // (funder, craft, scholars wanted, most it would offer an hour, and for an agency whose budget is all it has to go
    // on: that budget, the materials a scholar uses a day, a scholar's hours a day)
    let mut short: Vec<(FirmId, SkillId, u16, f32, Option<(f32, f32, f32)>)> = Vec::new();
    for ai in 0..w.polity.agencies.len() {
        let a = &w.polity.agencies[ai];
        if a.dissolved || !w.get_firm(a.firm).is_some_and(|f| f.open) { continue; }
        let firm = a.firm;
        let Some(subject) = research_task(w, firm) else { continue };
        let current = w.research.projects.iter().find(|p| p.funder == firm).map(|p| p.tech);
        match choose::agency_target(w, firm, &subject) {
            Some(t) if current != Some(t) => { let _ = begin(w, firm, t); }
            Some(_) => {}
            None => { w.research.projects.retain(|p| p.funder != firm); continue; }
        }
        staff::seat(w, firm);
        let Some(tech) = w.research.projects.iter().find(|p| p.funder == firm).map(|p| p.tech) else { continue };
        let craft = w.codex.field(w.codex.tech(tech).field).scholars;
        let have = work::scholars(w, firm, craft).len() as u16;
        let def = &w.polity.agencies[ai].def;
        // Its budget buys so many scholars at the going wage for the craft (or its own set wage), with their materials;
        // it will offer up to what keeps that many within the budget.
        let budget = crate::public::allotment(w, firm, def);
        let tm = staff::terms(w);
        let h_day = (tm.hours_per_week() / DAYS_PER_WEEK as f32).max(1.0);
        let mats = staff::materials_a_day(w, tech) * h_day / work::DAY_HOURS;
        let base = if def.wage > 0.0 { def.wage } else { staff::going(w, craft) };
        let want = if def.staff > 0 { have + w.firms[firm.ix()].wants(craft) } else {
            (budget / (base * h_day + mats).max(1e-3)).floor().clamp(0.0, MOST_AGENCY_SCHOLARS as f32) as u16
        };
        let cap = if def.wage > 0.0 { def.wage } else { ((budget / want.max(1) as f32 - mats) / h_day).max(base) };
        let spread = if def.wage > 0.0 || def.staff > 0 { None } else { Some((budget, mats, h_day)) };
        if want > have { short.push((firm, craft, want, cap, spread)); }
    }
    private::keep_on(w);
    // A rotating share of firms weigh research of their own. Bounded by a twenty-eighth of the firms.
    let day = w.day();
    let n = w.firms.len();
    for fi in 0..n {
        if (fi as i32 + day).rem_euclid(private::LOOK_EVERY) != 0 { continue; }
        consider_private(w, FirmId(fi as u32));
    }
    for p in w.research.private.clone() {
        let craft = w.codex.field(w.codex.tech(p.tech).field).scholars;
        let cap = 2.0 * staff::going(w, craft);
        if (work::scholars(w, p.firm, craft).len() as u16) < p.scholars { short.push((p.firm, craft, p.scholars, cap, None)); }
    }
    // Places offered to those who know the craft: one walk over the people for each craft wanted this morning.
    let mut pools: Vec<(SkillId, Vec<PersonId>)> = Vec::new();
    for (firm, craft, want, cap, spread) in short {
        if !pools.iter().any(|(c, _)| *c == craft) { let k = staff::knowers(w, craft); pools.push((craft, k)); }
        let pool = &pools.iter().find(|(c, _)| *c == craft).map(|(_, k)| k.clone()).unwrap_or_default();
        // Where fewer know the craft than the budget would pay for, it may offer those few more.
        let (want, cap) = match spread {
            Some((budget, mats, h_day)) => { let n = want.min(pool.len().max(1) as u16).max(1); (n, cap.max((budget / n as f32 - mats) / h_day)) }
            None => (want, cap),
        };
        staff::recruit(w, firm, craft, want, pool, cap);
    }
    // Materials for the day's work. Bounded by the projects and their materials.
    let tm = staff::terms(w);
    let working = tm.works_on(day);
    for p in w.research.projects.clone() {
        if !working { break; }
        let t = w.codex.tech(p.tech);
        if t.materials.is_empty() { continue; }
        let craft = w.codex.field(t.field).scholars;
        let mats = t.materials.clone();
        let n = work::scholars(w, p.funder, craft).len() as f32;
        if n <= 0.0 { continue; }
        let days = n * tm.hours().1 as f32 / SLOTS_PER_HOUR as f32 / work::DAY_HOURS * 1.2;
        for (g, q) in mats {
            let need = days * q - w.firms[p.funder.ix()].has(g);
            if need <= 1e-3 { continue; }
            let cap = staff::price(w, g) * 2.0;
            let (_, paid) = crate::economy::procure(w, Owner::Firm(p.funder), g, need, cap, Some(p.funder));
            w.firms[p.funder.ix()].today.input_cost += paid;
        }
    }
}

/// Most scholars an agency's budget engages.
pub const MOST_AGENCY_SCHOLARS: u16 = 200;

/// The subject of an agency's (first) research task, if it has one.
pub fn research_task(w: &World, firm: FirmId) -> Option<String> {
    w.polity.agency_of(firm)?.def.tasks.iter().find_map(|t| match t { crate::statute::Task::Research { subject } => Some(subject.clone()), _ => None })
}

/// A firm with spare means weighs researching, on its own account, a tech that would grant a recipe it could use
/// (it has premises of the recipe's kind) or sell (it sells what the recipe makes): what holding that recipe alone
/// for `HELD_DAYS` would bring in, on what it would clear a day by today's prices, against what the scholars and
/// materials would cost to get there by the town's guess - weighed by its manager as any uncertain outlay that pays
/// later (`decide::would_venture`: patience, taste for risk, and how far the guess may be out). Only what is shown of
/// a tech's grants counts. If it goes ahead it begins (`begin`) and offers places for a few scholars from the next
/// morning on. Called from this module's morning for a rotating share of firms. True if it began. Bounded by the
/// techs available and their grants.
pub fn consider_private(w: &mut World, firm: FirmId) -> bool { private::consider(w, firm) }

/// Scholars a funder has at work on its project now.
pub fn scholars_of(w: &World, funder: FirmId) -> u32 {
    let Some(p) = w.research.projects.iter().find(|p| p.funder == funder) else { return 0 };
    let craft = w.codex.field(w.codex.tech(p.tech).field).scholars;
    work::scholars(w, funder, craft).len() as u32
}

/// The day's close, before `economy::end_of_day`: scholars' hours become progress; guesses sharpen; techs whose
/// cost is reached are discovered. See the module comment. Bounded by the projects and their funders' staff.
pub fn end_of_day(w: &mut World) { work::close(w) }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    #[test]
    fn a_discovery_grants_what_it_grants() {
        let (mut w, t) = tiny_world();
        let open = available(&w);
        assert!(!open.is_empty());
        // The tiny codex holds one unknown tech that grants a recipe and raises a capability.
        let tech = *open.iter().find(|x| w.codex.tech(**x).grants.iter().any(|g| matches!(g, TechGrant::Recipe { .. }))).unwrap();
        let recipe = w.codex.tech(tech).grants.iter().find_map(|g| match g { TechGrant::Recipe { recipe } => Some(*recipe), _ => None }).unwrap();
        assert!(!w.codex.recipe_known(recipe) && !may_use(&w, t.works, recipe));
        let shown = shown_grants(&w, tech).len();
        assert!(shown <= w.codex.tech(tech).grants.len());
        let levels = w.codex.capability;
        assert!(begin(&mut w, t.works, tech).is_ok());
        discover(&mut w, tech, Some(t.works));
        assert!(w.codex.recipe_known(recipe));
        assert!(may_use(&w, t.works, recipe) && !may_use(&w, t.venue, recipe)); // theirs alone, for a time
        assert!(w.research.projects.is_empty());
        assert!(w.codex.capability.iter().zip(levels.iter()).all(|(a, b)| a >= b));
        assert_eq!(shown_grants(&w, tech).len(), w.codex.tech(tech).grants.len());
        w.slot += (HELD_DAYS as u32 + 1) * SLOTS_PER_DAY;
        start_of_day(&mut w);
        assert!(may_use(&w, t.venue, recipe));
        // What needed it can now be studied.
        assert!(available(&w).iter().all(|x| w.codex.tech(*x).requires.iter().all(|r| w.codex.known[r.ix()])));
        assert!(begin(&mut w, t.works, tech).is_err());
    }
}
