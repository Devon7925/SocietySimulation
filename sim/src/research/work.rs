//! The day's work of scholars: hours into progress, materials used up, guesses sharpened, finds made.
use super::*;

/// Hours of work that make one scholar-day of a fair hand.
pub const DAY_HOURS: f32 = 8.0;
/// Share of the work that still gets done with none of the materials a tech calls for (thinking costs nothing).
pub const BARE_HANDS: f32 = 0.25;
/// Of what a found tech took, the share that is a head start on each tech that needed it (and the most of a tech's
/// own cost such a head start may be).
pub const SPILL: f32 = 0.08;
pub const SPILL_MAX: f32 = 0.25;

/// How much a scholar gets done in an hour against a fair hand: mastery of the craft (a novice a quarter, a fair hand
/// one, a master a third more), and book-learning as far as the craft is bookish.
pub fn ability(w: &World, p: PersonId, craft: SkillId) -> f32 {
    let Some(per) = w.get_person(p) else { return 1.0 };
    let m = per.mastery(craft).clamp(0.0, 1.0);
    let hands = (0.25 + 0.75 * m / 0.67).clamp(0.25, 1.35);
    let bookish = w.codex.skills.get(craft.ix()).map(|s| s.bookish.clamp(0.0, 1.0)).unwrap_or(0.5);
    hands * (1.0 + bookish * (per.education.clamp(0.0, 1.0) - 0.5) * 0.6)
}

/// The scholars a funder has in a craft: those of its staff engaged there in it.
pub fn scholars(w: &World, funder: FirmId, craft: SkillId) -> Vec<PersonId> {
    let Some(f) = w.get_firm(funder) else { return Vec::new() };
    f.staff.iter().copied().filter(|p| w.persons[p.ix()].jobs.iter().any(|e| e.firm == funder && e.skill == craft && !e.owner)).collect()
}

/// Scholar-days a funder put in today on its project, before materials: the hours of the craft it was credited
/// today (`economy::labour_today`), each scholar's at their own ability, any other hours (gigs) at a fair hand's.
/// Bounded by the funder's staff.
pub fn scholar_days(w: &World, funder: FirmId, craft: SkillId) -> f32 {
    let hours = crate::economy::labour_today(w, funder, craft);
    if hours <= 0.0 { return 0.0; }
    let mut staff_hours = 0.0;
    let mut done = 0.0;
    for p in scholars(w, funder, craft) {
        let per = &w.persons[p.ix()];
        for (i, e) in per.jobs.iter().enumerate() {
            if e.firm != funder || e.skill != craft { continue; }
            let slots = per.work.slots_today.iter().find(|(j, _)| *j as usize == i).map(|(_, s)| *s).unwrap_or(0);
            let h = slots as f32 / SLOTS_PER_HOUR as f32;
            staff_hours += h;
            done += h * ability(w, p, craft);
        }
    }
    // Hours credited that no engaged scholar accounts for (gigs taken in the craft) count at a fair hand's pace;
    // hours a scholar's slots show beyond what was credited are not counted twice.
    let rest = (hours - staff_hours).max(0.0);
    let done = if staff_hours > hours { done * hours / staff_hours } else { done };
    (done + rest) / DAY_HOURS
}

/// The town's reckoning of what a tech will take, drawn from its first guess toward the truth as the work done on it
/// mounts: in proportion, the error falls away as the square root of the share done, roughly. Never less than what
/// has plainly been done already.
pub fn sharpen(w: &mut World, tech: TechId) {
    let Some(t) = w.codex.techs.get(tech.ix()) else { return };
    let (cost, progress, guess) = (t.cost.max(1e-3), t.progress, t.guess);
    let first = match w.research.first_guess.iter().find(|(x, _)| *x == tech) {
        Some((_, g)) => *g,
        None => { w.research.first_guess.push((tech, guess)); guess }
    };
    let k = (progress / cost).clamp(0.0, 1.0).powf(0.6);
    let err = (first.max(1e-3) / cost).ln() * (1.0 - k);
    let g = (cost * err.exp()).max(progress * 1.05 + 1.0);
    w.codex.techs[tech.ix()].guess = if k >= 1.0 { cost } else { g };
}

/// Add scholar-days to a tech and see whether it is found. `by` is the funder whose work this is. Returns true if the
/// tech was found by this work.
pub fn advance(w: &mut World, tech: TechId, days: f32, by: FirmId) -> bool {
    if days <= 0.0 || tech.ix() >= w.codex.techs.len() || w.codex.known.get(tech.ix()).copied().unwrap_or(false) { return false; }
    if !w.research.contrib.iter().any(|(t, f)| *t == tech && *f == by) { w.research.contrib.push((tech, by)); }
    // Record the first guess before the progress moves it.
    if !w.research.first_guess.iter().any(|(t, _)| *t == tech) { let g = w.codex.techs[tech.ix()].guess; w.research.first_guess.push((tech, g)); }
    let t = &mut w.codex.techs[tech.ix()];
    t.progress = (t.progress + days).min(t.cost);
    let found = t.progress >= t.cost - 1e-4;
    sharpen(w, tech);
    if found { find(w, tech); }
    found
}

/// A tech's cost is reached: it is discovered, by the firm that did all the work on it if a private firm did (that
/// firm then holds what it grants), else by the town. Those who needed it get a head start, and the private funders
/// who were at it let their scholars go.
pub fn find(w: &mut World, tech: TechId) {
    let workers: Vec<FirmId> = w.research.contrib.iter().filter(|(t, _)| *t == tech).map(|(_, f)| *f).collect();
    let alone = match workers.as_slice() { [f] if w.get_firm(*f).is_some_and(|x| !x.is_agency()) => Some(*f), _ => None };
    let cost = w.codex.techs[tech.ix()].cost;
    w.codex.techs[tech.ix()].progress = cost;
    w.codex.techs[tech.ix()].guess = cost;
    discover(w, tech, alone);
    w.research.contrib.retain(|(t, _)| *t != tech);
    // Spillover: what was learned is a start on what needed it. Bounded by the techs.
    let next: Vec<TechId> = w.codex.techs.iter().filter(|t| t.requires.contains(&tech) && !w.codex.known.get(t.id.ix()).copied().unwrap_or(false)).map(|t| t.id).collect();
    for n in next {
        let t = &mut w.codex.techs[n.ix()];
        let head = (SPILL * cost).min(SPILL_MAX * t.cost).min((t.cost - t.progress - 1.0).max(0.0));
        if head > 0.0 {
            if !w.research.first_guess.iter().any(|(x, _)| *x == n) { let g = w.codex.techs[n.ix()].guess; w.research.first_guess.push((n, g)); }
            w.codex.techs[n.ix()].progress += head;
            sharpen(w, n);
        }
    }
    for p in w.research.private.clone() {
        if p.tech == tech { super::private::wind_up(w, p.firm, "the work is done"); }
    }
}

/// The day's close: for each project, the scholar-days put in, as far as the materials go, become progress. Bounded
/// by the projects and their funders' staff.
pub fn close(w: &mut World) {
    w.research.done.clear();
    let projects = w.research.projects.clone();
    for p in projects {
        let Some(f) = w.get_firm(p.funder) else { continue };
        if !f.open { continue; }
        let Some(t) = w.codex.techs.get(p.tech.ix()) else { continue };
        if w.codex.known.get(p.tech.ix()).copied().unwrap_or(false) { continue; }
        let craft = w.codex.field(t.field).scholars;
        let mats = t.materials.clone();
        let days = scholar_days(w, p.funder, craft);
        if days <= 0.0 { continue; }
        // Materials: what the day's work calls for, from the funder's stock; short of them, less is done.
        let mut frac: f32 = 1.0;
        for (g, q) in &mats {
            let need = days * q;
            if need <= 1e-6 { continue; }
            let took = crate::economy::take_firm_stock(w, p.funder, *g, need);
            frac = frac.min((took / need).clamp(0.0, 1.0));
        }
        let done = days * (BARE_HANDS + (1.0 - BARE_HANDS) * frac);
        w.research.done.push((p.funder, done));
        w.research.total_done += done;
        advance(w, p.tech, done, p.funder);
    }
}
