//! The slow shaping of the young: each week a child's ways drift toward those of the adults they live with, their
//! friends, and the people who teach at the school; their taste toward their household's table. Only the part
//! of their preferences that is not inherited moves, so `Settings::heritability` stays what it says.
use super::clamp01;
use crate::types::*;

/// Weeks in a year: the pulls below are a year's, taken a week at a time.
const WEEKS: f32 = DAYS_PER_YEAR as f32 / DAYS_PER_WEEK as f32;
/// Weekly pull of a child's upbringing toward the adults at home, their friends, and the schoolteachers.
pub const HOME_PULL: f32 = 0.048 / WEEKS;
pub const PEER_PULL: f32 = 0.024 / WEEKS;
pub const SCHOOL_PULL: f32 = 0.032 / WEEKS;
/// Weekly pull of a child's taste toward their household's table.
pub const TABLE_PULL: f32 = 0.04 / WEEKS;
/// Ages at which children are at their lessons.
const SCHOOL_AGES: std::ops::Range<f32> = 6.0..ADULT_AGE;

#[derive(Clone, Copy)]
struct Mean { sum: [f32; N_PREFS], weight: f32 }
impl Mean {
    fn new() -> Mean { Mean { sum: [0.0; N_PREFS], weight: 0.0 } }
    fn add(&mut self, p: &Prefs, weight: f32) {
        for i in 0..N_PREFS { self.sum[i] += p.0[i] * weight; }
        self.weight += weight;
    }
    fn get(&self) -> Option<[f32; N_PREFS]> {
        if self.weight <= 0.0 { return None; }
        let mut out = self.sum;
        for v in out.iter_mut() { *v /= self.weight; }
        Some(out)
    }
}

/// Weekly. See the module.
pub(super) fn upbringing(w: &mut World) {
    let h = w.settings.heritability.clamp(0.0, 1.0);
    let day = w.day();
    let school = w.codex.landmarks.school;
    let mut staff = Mean::new();
    for f in &w.firms {
        if !f.open || !f.sites.iter().any(|b| w.buildings.get(b.ix()).is_some_and(|b| b.kind == school)) { continue; }
        for t in &f.staff {
            if let Some(t) = w.persons.get(t.ix()) { if t.present { staff.add(&t.prefs, 1.0); } }
        }
    }
    let staff = staff.get();
    let mut changed: Vec<(usize, Prefs, Taste)> = Vec::new();
    for (i, c) in w.persons.iter().enumerate() {
        if !c.present { continue; }
        let age = c.age_on(day);
        if age >= ADULT_AGE { continue; }
        let mut home = Mean::new();
        let mut table = [0.0f32; TASTE_DIMS];
        let mut at_table = 0.0f32;
        for m in &w.households[c.household.ix()].members {
            let a = &w.persons[m.ix()];
            if a.present && a.age_on(day) >= ADULT_AGE {
                home.add(&a.prefs, 1.0);
                for k in 0..TASTE_DIMS { table[k] += a.taste[k]; }
                at_table += 1.0;
            }
        }
        let mut peers = Mean::new();
        for f in &c.friends {
            if let Some(q) = w.persons.get(f.id.ix()) { if q.present && f.affinity > 0.0 { peers.add(&q.prefs, f.affinity); } }
        }
        let lessons = if SCHOOL_AGES.contains(&age) { staff } else { None };
        let pulls = [(home.get(), HOME_PULL), (peers.get(), PEER_PULL), (lessons, SCHOOL_PULL)];
        let mut out = c.prefs;
        if h < 0.999 {
            for k in 0..N_PREFS {
                let g = c.genes.0[k];
                let was = clamp01((c.prefs.0[k] - h * g) / (1.0 - h));
                let mut u = was;
                for (toward, rate) in pulls.iter() { if let Some(t) = toward { u += rate * (t[k] - was); } }
                out.0[k] = clamp01(h * g + (1.0 - h) * clamp01(u));
            }
        }
        let mut taste = c.taste;
        if at_table > 0.0 {
            for k in 0..TASTE_DIMS { taste[k] = (taste[k] + TABLE_PULL * (table[k] / at_table - taste[k])).clamp(-1.0, 1.0); }
        }
        if out != c.prefs || taste != c.taste { changed.push((i, out, taste)); }
    }
    for (i, prefs, taste) in changed {
        w.persons[i].prefs = prefs;
        w.persons[i].taste = taste;
    }
}

/// Mean of each expressed preference among the people in town for whom `who` holds. With nobody to count, every
/// mean reads 0.5.
pub fn pref_means_of(w: &World, who: impl Fn(&Person) -> bool) -> [f32; N_PREFS] {
    let mut m = Mean::new();
    for p in &w.persons { if p.present && who(p) { m.add(&p.prefs, 1.0); } }
    m.get().unwrap_or([0.5; N_PREFS])
}

/// Mean of each heritable value across everyone in town, children included (for whom `who` holds). Nobody in the
/// town can see this; it is for the charts and the tests.
pub fn gene_means(w: &World, who: impl Fn(&Person) -> bool) -> [f32; N_PREFS] {
    let mut m = Mean::new();
    for p in &w.persons { if p.present && who(p) { m.add(&p.genes, 1.0); } }
    m.get().unwrap_or([0.5; N_PREFS])
}

/// Mean taste of everyone in town.
pub fn taste_means(w: &World) -> Taste {
    let mut t = [0.0f32; TASTE_DIMS];
    let mut n = 0.0f32;
    for p in w.persons.iter().filter(|p| p.present) { for k in 0..TASTE_DIMS { t[k] += p.taste[k]; } n += 1.0; }
    if n > 0.0 { for x in t.iter_mut() { *x /= n; } }
    t
}
