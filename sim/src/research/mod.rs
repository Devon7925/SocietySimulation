//! Research: scholars, progress, discovery; a firm's own research.
//!
//! STATUS: contract and skeleton. `discover` (applying what a tech grants)
//! and the readings other modules need (`may_use`, `standing_effects`,
//! `available`, `shown_grants`) are REAL; the daily work of scholars is a
//! STUB. v1's `sim/legacy/research/` funded ten fixed fields; here the fields
//! and techs are the codex's graph.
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
//!    law says otherwise (a statute may shorten or lengthen that, or forbid it: `law::attempt(Produce)` with
//!    `recipe` set is what a rival copying early would face).
//!
//! What this module owns: `Codex::{known, capability, yield_of, thrift_of}` and `TechDef::{progress, guess}` (the
//! only parts of the codex that ever change), and `World::research`.
use crate::codex::{Effect, TechGrant};
use crate::types::*;
use serde::{Deserialize, Serialize};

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
}

/// Days a firm keeps to itself a recipe it discovered alone, where no statute says otherwise.
pub const HELD_DAYS: i32 = 2 * DAYS_PER_YEAR as i32;

/// The techs that could be worked on now: not yet known, every requirement known. REAL.
pub fn available(w: &World) -> Vec<TechId> {
    let known = |t: TechId| w.codex.known.get(t.ix()).copied().unwrap_or(false);
    w.codex.techs.iter().filter(|t| !known(t.id) && t.requires.iter().all(|r| known(*r))).map(|t| t.id).collect()
}

/// What is plain to the town about what an undiscovered tech would grant: all of it when found; before that,
/// the first `clarity` share of its grants (at least none, at most all). The rest is "something in <field>". REAL.
pub fn shown_grants(w: &World, tech: TechId) -> Vec<TechGrant> {
    let Some(t) = w.codex.techs.get(tech.ix()) else { return Vec::new() };
    if w.codex.known.get(tech.ix()).copied().unwrap_or(false) { return t.grants.clone(); }
    let n = (t.clarity.clamp(0.0, 1.0) * t.grants.len() as f32).floor() as usize;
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

/// Morning: agencies with a `research` task choose or confirm what they study (`begin`); held recipes whose time
/// is up become common knowledge. STUB: releases held recipes.
pub fn start_of_day(w: &mut World) {
    let day = w.day();
    w.research.held.retain(|(_, _, until)| *until > day);
}

/// The day's close, before `economy::end_of_day`: scholars' hours become progress; guesses sharpen; techs whose
/// cost is reached are discovered. See the module comment. STUB.
pub fn end_of_day(_w: &mut World) {}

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
