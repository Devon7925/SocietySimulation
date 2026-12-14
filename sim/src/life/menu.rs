//! A person's shortlist: the few practices they turn to for each want, with where they would do each and what it
//! costs, drawn now and then (weekly, and when their home or what the house owns changes) so that choosing at each
//! waking is arithmetic over a dozen or two entries, never a walk over everything the world holds.
//!
//! What goes on it is their own: practices whose taste sits near theirs, vices as far as they are intemperate,
//! company as far as they are sociable, rites as far as custom holds them, and a liking of their own for each
//! (a stable quirk, so that two people in one street turn to different things and one person to the same things
//! from week to week).
use super::errands;
use crate::codex::{Company, GoodClass, Practice, Venue};
use crate::types::*;
use serde::{Deserialize, Serialize};

/// One practice on a person's shortlist.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub practice: PracticeId,
    /// Where they would do it, if it is done away from home at a fixed place (a venue, an open place); None for at
    /// home, wherever they stand, or a friend's house (chosen at the time).
    pub place: Option<PlaceId>,
    /// Who they would buy its service from.
    pub firm: Option<FirmId>,
    /// Coins it costs each time: the service bought, and what its goods would cost to replace.
    pub price: f32,
    /// Their standing liking for it, as a multiple (taste, vice, company, custom, their own quirk).
    pub mult: f32,
    /// The household lacks a durable it needs (it is on the list as something to save toward, not to do).
    pub kit_missing: bool,
    /// Slots of walking from home to its place at an ordinary pace (`u16::MAX`: not known, or not from home).
    pub walk: u16,
}

/// How many practices a person keeps in mind for each want.
pub const PER_WANT: usize = 2;

/// A stable number in 0..1 from some integers: the planner's quirks and jitters, drawn without touching the
/// world's random stream (so that wording and liking never alter the dice).
#[inline]
pub fn hash01(a: u32, b: u32, c: u32) -> f32 {
    let mut x = (a as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (b as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ (c as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 29;
    ((x >> 40) as f32) / ((1u64 << 24) as f32)
}

/// How much each want matters to this person, by their preferences: the scale on which a point of each is weighed.
pub fn weights(prefs: &Prefs, child: bool) -> [f32; N_WANT] {
    let pr = |p: Pref| prefs[p];
    let mut wt = [0.0; N_WANT];
    wt[Want::Sustenance as usize] = 1.1 + 0.3 * pr(Pref::Comfort);
    wt[Want::Rest as usize] = 1.0 + 0.3 * pr(Pref::Comfort);
    wt[Want::Company as usize] = 0.3 + 0.9 * pr(Pref::Sociability) + 0.3 * pr(Pref::Leisure);
    wt[Want::Diversion as usize] = 0.3 + 0.8 * pr(Pref::Leisure) + if child { 0.4 } else { 0.0 };
    wt[Want::Health as usize] = 1.0 + 0.4 * pr(Pref::Comfort);
    wt[Want::Comfort as usize] = 0.4 + 0.8 * pr(Pref::Comfort);
    wt[Want::Standing as usize] = 0.15 + 0.9 * pr(Pref::Esteem);
    wt[Want::Safety as usize] = 0.3 + 0.9 * pr(Pref::Security);
    wt
}

/// How near a thing's flavour sits to what they like best, 0..1.
pub fn liking(a: &Taste, b: &Taste) -> f32 {
    let d: f32 = a.iter().zip(b.iter()).map(|(x, y)| (x - y) * (x - y)).sum();
    (-d / 2.0).exp()
}

/// The standing multiple on a practice for one person: taste, vice, company, custom and their own quirk.
pub fn standing_mult(per: &Person, pr: &Practice, vice: f32) -> f32 {
    let prefs = &per.prefs;
    let soc = prefs[Pref::Sociability] - 0.5;
    let mut m = 0.6 + 0.8 * liking(&per.taste, &pr.taste);
    m *= (1.0 + vice * (0.9 - 1.8 * prefs[Pref::Temperance])).max(0.05);
    m *= match pr.company { Company::Alone => 1.0 - 0.5 * soc, Company::Household => 1.0 + 0.3 * soc, Company::Friends => 1.0 + 0.7 * soc, Company::Crowd => 1.0 + 0.9 * soc };
    if pr.rite { m *= (0.6 + 0.8 * (prefs[Pref::Continuity] + prefs[Pref::Conformity]) * 0.5 + 0.2).max(0.3); }
    m * (0.75 + 0.5 * hash01(per.id.0, pr.id.0 as u32, 0x51))
}

/// How far a practice is a vice: its own mark, or that of what it uses up.
pub fn vice_of(w: &World, pr: &Practice) -> f32 {
    pr.inputs.iter().map(|(g, _)| w.codex.goods.get(g.ix()).map(|d| d.vice).unwrap_or(0.0)).fold(pr.vice, f32::max)
}

/// Is a practice a lesson: a session that teaches a craft in earnest (a day's worth of practice or near it), as a
/// pastime that sharpens a skill a little does not? A child's lessons are the household's to send them to; grown-ups
/// choose them like anything else.
pub fn is_lesson(pr: &Practice) -> bool { pr.teaches.is_some_and(|(_, days)| days >= 0.5) }

/// Is a practice for someone of this age? (Lessons and pastimes have their years.)
pub fn of_age(pr: &Practice, age: f32) -> bool { age >= pr.min_age && age <= pr.max_age }

/// Draw a person's shortlist afresh. Walks the known practices once (bounded by the codex).
pub fn draw(w: &World, p: PersonId) -> Vec<Entry> {
    let per = &w.persons[p.ix()];
    let age = per.age_on(w.day());
    let hh = &w.households[per.household.ix()];
    let home = w.home_of(p);
    let from = home.unwrap_or(per.loc);
    let wt = weights(&per.prefs, age < ADULT_AGE);
    let ix = &w.life.index;
    let c = &w.codex;
    let mut picked: Vec<(Entry, f32)> = Vec::with_capacity(N_WANT * PER_WANT + 4);
    // Each practice reckoned once, however many wants it answers.
    let mut memo: Vec<Option<Option<Entry>>> = vec![None; c.practices.len()];
    for want in ALL_WANTS {
        let mut best: [(f32, Option<Entry>); PER_WANT] = [(f32::MIN, None); PER_WANT];
        // And the best that needs nobody else's counter or door (done at home or anywhere, from the larder): kept
        // as well, so that a want is never left with only what someone may turn them away from.
        let mut own: (f32, Option<Entry>) = (f32::MIN, None);
        // Bounded by the practices answering one want (a dozen or two).
        for &id in ix.by_want.get(want as usize).map(|v| v.as_slice()).unwrap_or(&[]) {
            let pr = c.practice(id);
            // A year's grace either side: the shortlist lasts a week.
            if age + 0.5 < pr.min_age || age > pr.max_age + 0.5 { continue; }
            if age < ADULT_AGE && is_lesson(pr) { continue; } // a child's lessons are chosen for them (see `plan::morning`)
            let e = match memo[id.ix()] { Some(x) => x, None => { let x = entry(w, p, pr, home, from); memo[id.ix()] = Some(x); x } };
            let Some(e) = e else { continue };
            let gain: f32 = pr.yields.iter().map(|(x, y)| y.max(0.0) * wt[*x as usize]).sum();
            let score = e.mult * gain / (pr.slots.max(1) as f32 + 2.0) - e.price / w.day_wage().max(0.1) * 30.0;
            let s = if e.kit_missing { score * 0.5 } else { score };
            // (Only what can be done as things stand: kit the house lacks is no way of meeting the want today.)
            if matches!(pr.venue, Venue::Home | Venue::Anywhere) && e.firm.is_none() && !e.kit_missing && score > own.0 { own = (score, Some(e)); }
            if let Some(k) = (0..PER_WANT).min_by(|a, b| best[*a].0.total_cmp(&best[*b].0)) { if s > best[k].0 { best[k] = (s, Some(e)); } }
        }
        let has_own = best.iter().any(|(_, e)| e.is_some_and(|e| e.firm.is_none() && !e.kit_missing && matches!(c.practice(e.practice).venue, Venue::Home | Venue::Anywhere)));
        let extra = if has_own { None } else { own.1.map(|e| (own.0, Some(e))) };
        for (s, e) in best.into_iter().chain(extra) { if let Some(e) = e { if !picked.iter().any(|(x, _)| x.practice == e.practice) { picked.push((e, s)); } } }
        // What there is in the larder is eaten, whatever one would rather: the ways of eating at home that its
        // goods allow are kept in mind too (a few, the most filling first).
        if want == Want::Sustenance {
            let mut n = 0;
            // (Bounded by the practices answering hunger, a dozen or two.)
            let mut ways: Vec<(f32, PracticeId)> = ix.by_want.get(want as usize).map(|v| v.as_slice()).unwrap_or(&[]).iter()
                .map(|&id| (c.practice(id).yields.iter().filter(|(x, _)| *x == Want::Sustenance).map(|(_, y)| *y).sum::<f32>(), id)).collect();
            ways.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (_, id) in ways {
                if n >= 3 { break; }
                let pr = c.practice(id);
                if picked.iter().any(|(x, _)| x.practice == id) || !of_age(pr, age) || pr.inputs.is_empty() || !matches!(pr.venue, Venue::Home | Venue::Anywhere) { continue; }
                if pr.inputs.iter().any(|(g, q)| c.good(*g).class == GoodClass::Service || hh.has(*g) < *q * super::plan::LEAST_HELPING) || pr.kit.iter().any(|g| hh.has(*g) < 0.5) { continue; }
                let e = match memo[id.ix()] { Some(x) => x, None => entry(w, p, pr, home, from) };
                if let Some(e) = e { picked.push((e, 0.0)); n += 1; }
            }
        }
    }
    // Children of school age keep a lesson or two in mind (whether they go is the household's to decide each morning).
    if (5.0..ADULT_AGE).contains(&age) {
        let mut n = 0;
        for pr in c.practices.iter().filter(|pr| c.practice_known(pr.id) && is_lesson(pr) && of_age(pr, age)) {
            if n >= 2 || picked.iter().any(|(x, _)| x.practice == pr.id) { continue; }
            if let Some(e) = entry(w, p, pr, home, from) { picked.push((e, 0.0)); n += 1; }
        }
    }
    let _ = hh;
    picked.into_iter().map(|(e, _)| e).collect()
}

/// One practice as this person would do it: where, from whom, at what price - or None if they cannot do it at all.
fn entry(w: &World, p: PersonId, pr: &Practice, home: Option<PlaceId>, from: PlaceId) -> Option<Entry> {
    let per = &w.persons[p.ix()];
    let hh = &w.households[per.household.ix()];
    let ix = &w.life.index;
    let (mut place, mut firm, mut price) = (None, None, 0.0f32);
    match pr.venue {
        // (Without a roof, what the larder makes is made over a fire out of doors: `plan::hearth`.)
        Venue::Home => { if home.is_none() && !super::errands::feeds_from_larder(w, pr) { return None; } }
        Venue::Visit => { if !per.friends.iter().any(|f| f.affinity > 0.1) { return None; } }
        Venue::Anywhere => {}
        Venue::Outdoors => {
            // One of the few nearest open places, the same one each time for the same practice (a habit of place).
            let mut near: [(u32, Option<PlaceId>); 3] = [(u32::MAX, None); 3];
            for &pl in &ix.outdoor {
                let d = super::index::dist(w, from, pl) as u32;
                if let Some(k) = (0..3).max_by_key(|k| near[*k].0) { if d < near[k].0 { near[k] = (d, Some(pl)); } }
            }
            let n = near.iter().filter(|x| x.1.is_some()).count();
            if n == 0 { return None; }
            near.sort_by_key(|x| x.0);
            let k = (super::menu::hash01(p.0, pr.id.0 as u32, 0x0d) * n as f32) as usize;
            place = near[k.min(n - 1)].1;
        }
        Venue::At(bt) => {
            if ix.places_of(bt).is_empty() { return None; }
            match pr.inputs.iter().find(|(g, _)| w.codex.good(*g).class == GoodClass::Service) {
                Some((g, q)) => { let o = errands::offer_at(w, p, *g, bt)?; place = Some(o.place); firm = Some(o.firm); price += o.price * q; }
                None => {
                    let pl = ix.places_of(bt).iter().copied().min_by_key(|pl| super::index::dist(w, from, *pl))?;
                    place = Some(pl);
                }
            }
        }
    }
    for (g, q) in &pr.inputs {
        if w.codex.good(*g).class == GoodClass::Service { continue; }
        price += crate::economy::market_price(w, *g) * q;
    }
    let kit_missing = pr.kit.iter().any(|g| hh.has(*g) < 0.5);
    let vice = vice_of(w, pr);
    let walk = match (home, place) { (Some(h), Some(pl)) => w.travel_slots(h, pl).min(u16::MAX as u32 - 1) as u16, _ => u16::MAX };
    Some(Entry { practice: pr.id, place, firm, price, mult: standing_mult(per, pr, vice), kit_missing, walk })
}

/// Is the shortlist stale? (Drawn more than a week ago, for another home, or before the house's stock of kit changed.)
pub fn stale(w: &World, p: PersonId) -> bool {
    let per = &w.persons[p.ix()];
    let m = &per.mind;
    // (An empty shortlist - a babe in arms has few practices - is drawn again no more than daily.)
    // (`menu_day` is the day drawn plus one, nought if never.)
    let today = w.day() + 1;
    if m.menu_day == 0 || (m.menu.is_empty() && m.menu_day != today) || today - m.menu_day >= 7 || m.menu_home != w.home_of(p) { return true; }
    let stamp = w.life.hh.get(per.household.ix()).map(|h| h.stamp).unwrap_or(0);
    if stamp != m.menu_stamp { return true; }
    // What there is in the larder is eaten, whatever one would rather: someone going hungry whose list has no way of
    // eating what the larder now holds (bought since the list was drawn) looks again.
    if super::want_now(w, p, Want::Sustenance) >= 35.0 || w.home_of(p).is_none() { return false; }
    let hh = &w.households[per.household.ix()];
    let age = per.age_on(w.day());
    let eats = |pr: &Practice| of_age(pr, age) && !pr.inputs.is_empty() && matches!(pr.venue, Venue::Home | Venue::Anywhere)
        && pr.inputs.iter().all(|(g, q)| w.codex.good(*g).class != GoodClass::Service && hh.has(*g) >= *q * super::plan::LEAST_HELPING) && pr.kit.iter().all(|g| hh.has(*g) >= 0.5)
        && pr.yields.iter().any(|(x, y)| *x == Want::Sustenance && *y > 0.0);
    if m.menu.iter().any(|e| eats(w.codex.practice(e.practice))) { return false; }
    w.life.index.by_want.get(Want::Sustenance as usize).is_some_and(|v| v.iter().any(|id| eats(w.codex.practice(*id))))
}

/// Draw the shortlist if it is stale. Returns true if it was drawn.
pub fn ensure(w: &mut World, p: PersonId) -> bool {
    if !stale(w, p) { return false; }
    let menu = draw(w, p);
    let (day, home) = (w.day() + 1, w.home_of(p));
    let stamp = w.life.hh.get(w.persons[p.ix()].household.ix()).map(|h| h.stamp).unwrap_or(0);
    let m = &mut w.persons[p.ix()].mind;
    m.menu = menu;
    m.menu_day = day;
    m.menu_home = home;
    m.menu_stamp = stamp;
    true
}
