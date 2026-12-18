//! The planner: what a person does next, chosen when their last activity ends.
//!
//! How the choice is made
//! ----------------------
//! First what binds them: a stint of work whose hours have come (or are near enough that they must set out now), a
//! lesson the household has sent a child to, a post, a ballot, a summons, a crowd they mean to join. Otherwise
//! every option they have is given its net present worth to them (`npu`), over the slots of their time it takes,
//! and they take the best:
//!
//!  * each practice on their shortlist (`menu`) that can be begun here and now (its hours, season, day, their
//!    age, its kit owned, its goods in the larder or its service on sale where they would go), worth what it would
//!    give of each want as they would have it (their home, the company, their taste) - each point worth what a
//!    point of that want is worth to them now, as measured in the town's futures - less what it uses up of the
//!    house's holdings (its goods, or the coin its service costs), each worth what it is to them;
//!  * sleep where they lie, when no practice of sleep can be begun;
//!  * the errands (`errands`): buying for the household, making for it (`tend`), looking for work or a gig,
//!    looking for a roof, asking kin for food, taking what is not theirs - each valued the same way;
//!  * doing nothing much where they are, which gives nothing but the hours, as every pastime does.
//!
//! The culture's night is kept: in their own night (bed to rising) they sleep or stay in. Nothing else is
//! scheduled: a day is whatever these choices add up to.
//!
//! Cost: one waking scores the shortlist (about 15-25 entries, each a few dozen operations) and a handful of
//! errands. Nothing here walks the town.
use super::menu::{self, hash01};
use super::{acts, errands, set_out, Intent};
use crate::codex::{Company, Venue};
use crate::statute::Action;
use crate::types::*;

/// Flags in `Mind::flags`: things already done or decided today.
pub mod flag {
    pub const SCHOOL: u32 = 1 << 0;
    pub const SCHOOLED: u32 = 1 << 1;
    pub const BALLOT_ASKED: u32 = 1 << 2;
    pub const PROTEST_ASKED: u32 = 1 << 3;
    pub const SOUGHT_WORK: u32 = 1 << 4;
    pub const SOUGHT_HOME: u32 = 1 << 5;
    pub const STOLE: u32 = 1 << 6;
    pub const ASKED: u32 = 1 << 7;
    pub const WORK_NOTED: u32 = 1 << 8;
    pub const VOTED: u32 = 1 << 10;
    pub const SUMMONED: u32 = 1 << 11;
}

/// Everything a choice is made from, read once per waking.
impl Ctx {
    /// Slots to walk from where they are to a place, near enough for choosing (straight line, a usual road, the
    /// season's going and their own pace). The walk itself, once chosen, is reckoned exactly (`World::travel_slots`).
    pub fn walk(&self, w: &World, to: PlaceId) -> u32 { self.walk_between(w, self.loc, to) }
    pub fn larder(&self, w: &World) -> &crate::npu::Larder { self.larder.get_or_init(|| crate::npu::larder(w, self.hh)) }
    pub fn walk_between(&self, w: &World, a: PlaceId, b: PlaceId) -> u32 {
        if a == b { return 0; }
        let (Some(pa), Some(pb)) = (w.places.get(a.ix()), w.places.get(b.ix())) else { return 1 };
        let (dx, dy) = ((pa.pos.0 - pb.pos.0) as f32, (pa.pos.1 - pb.pos.1) as f32);
        let per_slot = WALK_TILES_PER_SLOT * (1.0 + (ROAD_GAIN - 1.0) * 0.5) * self.going * self.pace;
        (((dx * dx + dy * dy).sqrt() * DETOUR / per_slot.max(1.0)).ceil() as u32).max(1)
    }
}

pub struct Ctx {
    pub p: PersonId,
    pub slot: u32,
    pub hour: f32,
    pub age: f32,
    pub hh: HouseholdId,
    pub home: Option<PlaceId>,
    pub loc: PlaceId,
    pub levels: [f32; N_WANT],
    /// The slot by which they must be setting out for something that binds them (a stint, a lesson), if any.
    pub deadline: Option<u32>,
    /// Their own night: the hour they go to bed and the hour they rise.
    pub rise: f32,
    pub in_bed_hours: bool,
    /// Bedtime is within the hour and a half: a sleep begun now is the night's, not a nap.

    pub rest_day: bool,
    /// They are the one staying in with small children just now.
    pub minding: bool,
    /// Their pace just now (anything quickening or slowing them).
    pub pace: f32,
    /// What their home does for rest and comfort, and the household company to be had there now (read once).
    pub q_home: f32,
    pub q_household: f32,
    /// Their bed hour.
    pub bed: f32,
    /// Today's season (as an index).
    pub season: usize,
    /// The day's going (the season's pace), for reckoning walks.
    pub going: f32,
    /// What the household most lacks for their practices, if anyone has looked lately (see `choose`), and who
    /// sells it (firm, where, price).
    pub need: Option<(GoodId, f32, f32)>,
    pub need_offer: Option<(FirmId, PlaceId, f32)>,
    /// Their house's larder, as the value function reads it, worked out once when first wanted.
    pub larder: std::cell::OnceCell<crate::npu::Larder>,
}

#[inline]
fn in_hours(h: f32, from: f32, to: f32) -> bool { if from <= to { h >= from && h < to } else { h >= from || h < to } }
#[inline]
fn hours_until(h: f32, target: f32) -> f32 { wrap24(target - h) }
/// An hour brought into 0..24 (without the cost of a remainder, for hours no more than a day or two out).
#[inline]
pub fn wrap24(mut x: f32) -> f32 {
    if !x.is_finite() { return 0.0; }
    while x >= 24.0 { x -= 24.0; }
    while x < 0.0 { x += 24.0; }
    x
}

/// A person's own night (bed hour, rising hour): they rise at the custom's hour (`World::rise_hour`) shifted by
/// their own chronotype - a trait of theirs, spread as people's are (`CHRONOTYPE_SD`) - and go to bed as long before
/// as their body needs sleep at their age (`body::sleep_need`); work that ends in their night, or begins in it,
/// moves the night about it.
pub fn own_night(w: &World, p: PersonId) -> (f32, f32) {
    let per = &w.persons[p.ix()];
    let need = crate::demography::body::sleep_need(per.age_on(w.day()));
    // A uniform draw spread as the measured spread (its standard deviation is width / sqrt 12).
    let mut rise = w.rise_hour() + (hash01(p.0, 7, 1) - 0.5) * CHRONOTYPE_SD * 12f32.sqrt();
    let mut bed = rise - need;
    // Work that ends in their night, or begins in it, moves the night (bounded by their engagements, a handful).
    for e in &per.jobs {
        let (from, slots) = e.terms.hours();
        let (start, end) = (from as f32 / SLOTS_PER_HOUR as f32, ((from as f32 + slots as f32) / SLOTS_PER_HOUR as f32).rem_euclid(24.0));
        let (b, r) = (bed.rem_euclid(24.0), rise.rem_euclid(24.0));
        if in_hours(end, b, r) && end != r {
            bed = end;
            rise = bed + need;
        } else if in_hours(start, b, r) {
            rise = start;
            bed = rise - need;
        }
    }
    (bed.rem_euclid(24.0), rise.rem_euclid(24.0))
}
/// How far people's own hour of rising spreads about the custom's, in hours (one standard deviation): mid-sleep
/// on free days spreads by about an hour among adults (Roenneberg et al. 2007, "Epidemiology of the human circadian
/// clock", Sleep Medicine Reviews 11).
const CHRONOTYPE_SD: f32 = 1.0;

/// The helpings of a practice the household's larder holds, for a way of eating: what is left of a meal's goods is
/// eaten as a smaller meal, in its share of the time, for its share of what it gives (worth what it is,
/// `score_practice`); a practice that does not feed is had whole (1) or not at all.
pub fn helping(w: &World, hh: HouseholdId, f: &super::index::Facts) -> f32 {
    let h = &w.households[hh.ix()];
    let mut part = f32::MAX;
    for (g, q) in f.goods() { part = part.min(h.has(*g) / q.max(1e-4)); }
    let feeds = f.yields().iter().any(|(x, y)| *x == Want::Sustenance && *y > 0.0);
    if feeds { return if part > 0.0 && part.is_finite() { part } else { 0.0 }; }
    if part >= 1.0 - 1e-4 { 1.0 } else { 0.0 }
}

/// How much of a helping of a way of eating this person's body would take now (1 a whole one; more than 1 for a body
/// that would take more): enough to fill them, and for a body making up a loss what it lacks beyond (`life::room`).
/// Eating stops at fullness - satiation, the signals of a filling stomach and of nutrients absorbed that end a meal
/// (the satiety cascade: Blundell, Rogers & Hill 1987) - so a body of a well-fed weight lays nothing on from a meal.
/// What does not feed is had whole.
pub fn appetite_for(w: &World, p: PersonId, f: &super::index::Facts) -> f32 {
    let y: f32 = f.yields().iter().filter(|(k, _)| *k == Want::Sustenance).map(|(_, y)| *y).sum();
    if y <= 0.0 { return 1.0; }
    let s = Want::Sustenance;
    let v = (100.0 - super::want_now(w, p, s) + super::room(w, p, s)) / y;
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// The helpings this person eats at a sitting: what the larder holds (`helping`), no more than their body takes
/// (`appetite_for`), and past the first no more than fills the stomach - a meal ends at fullness (satiation), not
/// at a customary helping, so the hungry eat larger meals in the same sitting (meal size rises with the time since
/// the last and with a deficit: de Castro 1988; the refed of the Minnesota study, Keys et al. 1950). What a body
/// making up a loss takes beyond a full stomach it takes over more meals, as the stomach empties.
pub fn portion(w: &World, p: PersonId, hh: HouseholdId, f: &super::index::Facts) -> f32 {
    let h = helping(w, hh, f);
    if h <= 0.0 { return 0.0; }
    let y: f32 = f.yields().iter().filter(|(k, _)| *k == Want::Sustenance).map(|(_, y)| *y).sum();
    let fill = if y > 0.0 { (100.0 - super::want_now(w, p, Want::Sustenance)) / y } else { 1.0 };
    h.min(appetite_for(w, p, f)).min(fill.max(1.0))
}

pub(super) fn context(w: &World, p: PersonId) -> Ctx {
    let per = &w.persons[p.ix()];
    let slot = w.slot;
    let hour = w.hour();
    let age = per.age_on(w.day());
    let hh = per.household;
    let home = w.home_of(p);
    let today = w.day() + 1;
    let (bed, rise) = if per.mind.night.0 == today && per.mind.night.1 as usize == per.jobs.len() { (per.mind.night.2, per.mind.night.3) } else { own_night(w, p) };
    // Their own night, by the culture's custom and their work.
    let in_bed_hours = in_hours(hour, bed, rise);
    let levels = per.wants;
    let deadline = next_binding(w, p, slot);
    let minding = w.life.hh.get(hh.ix()).and_then(|h| h.minder) == Some(p) && small_ones_at_home(w, hh);
    Ctx { p, slot, hour, age, hh, home, loc: per.loc, levels, deadline, rise, in_bed_hours, rest_day: w.is_rest_day(), minding, pace: per.pace(slot).max(0.1),
        q_home: home.map(|h| super::acts::home_factor(w, hh, h)).unwrap_or(1.0),
        q_household: super::acts::company_factor(w, p, crate::codex::Company::Household, home.unwrap_or(per.loc), None, hh),
        going: w.going(), need: None, need_offer: None, bed, season: w.season().ix(), larder: Default::default() }
}

/// Keep what `context` reckoned that holds for the day: their night, the home's quality.
fn remember(w: &mut World, c: &Ctx) {
    let today = w.day() + 1;
    let per = &mut w.persons[c.p.ix()];
    if per.mind.night.0 != today || per.mind.night.1 as usize != per.jobs.len() {
        per.mind.night = (today, per.jobs.len().min(255) as u8, c.bed, c.rise);
    }
    if c.home.is_some() { if let Some(h) = w.life.hh.get_mut(c.hh.ix()) { if h.q_home.0 != today { h.q_home = (today, c.q_home); } } }
    // At home, they see whether their partner is home and free.
    if c.home == Some(c.loc) && w.persons[c.p.ix()].spouse.is_some() {
        let seen = super::acts::partner_here(w, c.p, c.loc) as u8 as f32;
        let window = w.settings.foresight.window.max(1);
        let b = &mut w.persons[c.p.ix()].mind.partner_home;
        b.resize(24, (0.0, 0));
        let e = &mut b[(c.hour as usize).min(23)];
        e.1 = (e.1 + 1).min(window);
        e.0 += (seen - e.0) / e.1 as f32;
    }
}

/// Their belief that their partner will be home and free at an hour: what they have seen at that hour (Laplace's
/// rule of succession over it: a half before anything is seen).
fn partner_expected(w: &World, p: PersonId, hour: f32) -> f32 {
    let e = w.persons[p.ix()].mind.partner_home.get((wrap24(hour) as usize).min(23)).copied().unwrap_or((0.0, 0));
    (e.0 * e.1 as f32 + 1.0) / (e.1 as f32 + 2.0)
}

/// Are any of the household's small children at home just now?
fn small_ones_at_home(w: &World, hh: HouseholdId) -> bool {
    let day = w.day();
    let Some(home) = w.home_place_of(hh) else { return false };
    w.households[hh.ix()].members.iter().any(|m| { let o = &w.persons[m.ix()]; o.present && o.age_on(day) < SMALL_CHILD_AGE && o.loc == home })
}

/// The slot by which they must set out for the next thing that binds them today: a stint (from the next start of
/// any engagement, less the walk) or a gig they have taken, or a lesson. None if nothing binds them before the day is out.
fn next_binding(w: &World, p: PersonId, slot: u32) -> Option<u32> {
    let per = &w.persons[p.ix()];
    let day = (slot / SLOTS_PER_DAY) as i32;
    let sod = slot % SLOTS_PER_DAY;
    let mut best: Option<u32> = None;
    // Bounded by their engagements (a handful) and two days.
    for e in &per.jobs {
        let (from, _) = e.terms.hours();
        for d in 0..2 {
            let dd = day + d;
            if !e.terms.works_on(dd) { continue; }
            let start = dd as u32 * SLOTS_PER_DAY + from as u32;
            if start <= slot { continue; }
            // The walk reckoned exactly only when the stint is near; further off, an hour's allowance will do.
            let walk = if start > slot + 16 { 4 } else { w.firms.get(e.firm.ix()).and_then(|f| f.sites.first()).map(|b| w.travel_slots_for(p, per.loc, w.buildings[b.ix()].place)).unwrap_or(1) };
            let leave = start.saturating_sub(walk + 1);
            if best.is_none_or(|b| leave < b) { best = Some(leave); }
            break;
        }
    }
    // And a gig they have taken.
    if let Some((gig, start)) = per.mind.gig {
        if start > slot {
            let walk = w.gig(gig).map(|g| w.travel_slots_for(p, per.loc, g.place)).unwrap_or(1);
            let leave = start.saturating_sub(walk + 1);
            if best.is_none_or(|b| leave < b) { best = Some(leave); }
        }
    }
    let _ = sod;
    best
}

// ------------------------------------------------------------ the morning

/// The morning pass: daily resets, who minds the small children, whether the children go to their lessons today.
/// Walks everyone once.
pub fn morning(w: &mut World) {
    let day = w.day();
    let slot = w.slot;
    if w.life.hh.len() < w.households.len() { w.life.hh.resize(w.households.len(), Default::default()); }
    for per in w.persons.iter_mut().filter(|p| p.present) {
        let m = &mut per.mind;
        m.day = day;
        m.flags = 0;
        m.toil = 0;
        m.free = 0;
        m.blocked.clear();
        m.robbed *= 0.85;
        m.wards.retain(|(_, u)| *u > slot);
        let today = slot - slot % SLOTS_PER_DAY;
        m.recent.retain(|(_, s)| *s >= today);
    }
    // Households: a minder for the small children - whichever of those old enough to mind them gives up least by
    // it (whose slot is worth least to them: `npu::slot_worth`). (Lessons are kept by firms and agencies, inert
    // until their step.)
    for h in 0..w.households.len() {
        let hid = HouseholdId(h as u32);
        let members = w.members(hid);
        if members.is_empty() { continue; }
        let small = members.iter().any(|m| w.age(*m) < SMALL_CHILD_AGE);
        let minder = if small {
            members.iter().copied().filter(|m| w.age(*m) >= ALONE_AGE).min_by(|a, b| crate::npu::slot_worth(w, *a).total_cmp(&crate::npu::slot_worth(w, *b)))
        } else { None };
        w.life.hh[h].minder = minder;
    }
    super::wellbeing::apply_dispositions(w);
}

// ------------------------------------------------------------ choosing

/// One option as scored.
#[derive(Clone, Copy, Debug)]
pub enum Opt {
    Idle,
    Practice { practice: PracticeId, place: PlaceId, firm: Option<FirmId>, host: Option<PersonId>, slots: u32 },
    Sleep { place: PlaceId, slots: u32 },
    Errand(errands::Errand),
}

/// Choose what next and set them about it. Called by `next` once whatever ended has been finished.
pub fn choose(w: &mut World, p: PersonId) {
    super::index::ensure(w);
    if w.life.hh.len() < w.households.len() { w.life.hh.resize(w.households.len(), Default::default()); }
    let slot = w.slot;
    if w.persons[p.ix()].mind.day != w.day() {
        // Woken before the morning's pass reached them (a new arrival): today's resets.
        let day = w.day();
        let m = &mut w.persons[p.ix()].mind;
        m.day = day;
        m.flags = 0;
        m.blocked.clear();
    }
    if w.life.standin { super::standin::checkout(w, p); }
    if bound(w, p) { return; }
    if w.life.skeleton { let c = context(w, p); idle(w, &c); if w.persons[p.ix()].until <= slot { w.wake_at(p, slot + 1); } return; }
    menu::ensure(w, p);
    let mut c = context(w, p);
    remember(w, &c);
    // What the house lacks, looked into by one of them at most every hour or two (and again once someone has shopped).
    if c.age >= ALONE_AGE {
        let quiet = w.life.hh.get(c.hh.ix()).map(|h| h.quiet_until).unwrap_or(0);
        if slot >= quiet {
            let pick;
            (c.need, c.need_offer, pick) = errands::shopping(w, &c);
            let (need, offer, day) = (c.need, c.need_offer, w.day() + 1);
            let _ = pick;
            let tend = super::tend::weigh(w, &c);
            let most = w.settings.foresight.stint_slots.max(1);
            let help = crate::agree::help_offer(w, c.p, c.larder(w), |to| c.walk(w, to), most);
            if let (Some((g, _, _)), Some((_, _, price))) = (need, offer) { w.households[c.hh.ix()].belief.saw(g, price, day - 1); }
            let every = w.settings.foresight.reweigh_slots.max(1);
            if let Some(h) = w.life.hh.get_mut(c.hh.ix()) { h.need = need; h.need_offer = offer; h.tend = tend; h.help = help; h.quiet_until = slot + every; }
        } else if let Some(h) = w.life.hh.get(c.hh.ix()) {
            c.need = h.need;
            c.need_offer = h.need_offer;
        }
    }
    let (best, _, _) = best_two(w, &c);
    carry_out(w, &c, best);
    // Whatever happened, they have something to do that ends in the future.
    if w.persons[p.ix()].until <= slot { w.wake_at(p, slot + 1); }
}

/// What binds them: work, lessons, posts, ballots, summonses, a crowd. True if they have been set about it.
fn bound(w: &mut World, p: PersonId) -> bool {
    let slot = w.slot;
    let age = w.age(p);
    // A stint whose hours have come, or are near enough that they must set out now.
    if let Some((job, ends)) = w.shift_at(p, slot) {
        if acts::go_to_work(w, p, job, ends) { return true; }
    } else if let Some(leave) = next_binding(w, p, slot) {
        if leave <= slot {
            // The stint begins within the walk: set out for it.
            let per = &w.persons[p.ix()];
            let day = w.day();
            let sod = slot % SLOTS_PER_DAY;
            let found = per.jobs.iter().enumerate().find_map(|(i, e)| {
                let (from, slots) = e.terms.hours();
                let (d, start) = if (from as u32) > sod { (day, day as u32 * SLOTS_PER_DAY + from as u32) } else { (day + 1, (day + 1) as u32 * SLOTS_PER_DAY + from as u32) };
                (e.terms.works_on(d) && start > slot && start <= slot + 12).then_some((i, start + slots as u32))
            });
            if let Some((job, ends)) = found { if acts::go_to_work(w, p, job, ends) { return true; } }
        }
    }
    // A gig they have taken binds them as a stint does: they set out for it when its hour comes.
    if w.persons[p.ix()].mind.gig.is_some() && errands::to_gig(w, p) { return true; }
    let flags = w.persons[p.ix()].mind.flags;
    // A child the household has sent to lessons today goes at the lesson's hour.
    if flags & flag::SCHOOL != 0 && flags & flag::SCHOOLED == 0 && errands::to_lesson(w, p) { return true; }
    if age >= ADULT_AGE {
        // A post, for those in an agency's service.
        let serves = w.persons[p.ix()].jobs.iter().any(|e| w.firms.get(e.firm.ix()).is_some_and(|f| f.is_agency()));
        if serves {
            if let Some(post) = crate::enforce::post_for(w, p) {
                if post.ix() < w.places.len() {
                    w.persons[p.ix()].mind.intent = Intent::None;
                    let doing = if w.is_fork() { String::new() } else { format!("On watch at {}", super::voice::place_label(w, post)) };
                    set_out(w, p, post, Plan { activity: Activity::Patrol, slots: 4, doing, arg: 0 });
                    return true;
                }
            }
        }
        // A summons to attend (asked at every waking: `gov` answers at once when nothing sits today).
        if flags & flag::SUMMONED == 0 {
            if let Some((place, until)) = crate::gov::summons(w, p) {
                if until > slot && place.ix() < w.places.len() {
                    w.persons[p.ix()].mind.flags |= flag::SUMMONED;
                    w.persons[p.ix()].mind.intent = Intent::None;
                    let doing = if w.is_fork() { String::new() } else { format!("Attending at {}", super::voice::place_label(w, place)) };
                    set_out(w, p, place, Plan { activity: Activity::Attend, slots: until - slot, doing, arg: 0 });
                    return true;
                }
            }
        }
        // A ballot, while the polls are open (8:00 to 20:00) and they are up: once they have voted, or found
        // nothing open to them today, not asked again today. Some go first thing, others later in the morning
        // (each their own hour, up to three after: the town does not all reckon its vote in one quarter-hour).
        let hour = w.hour();
        let later = 3.0 * hash01(p.0, 0xB0_7E, w.day().max(0) as u32);
        if flags & (flag::BALLOT_ASKED | flag::VOTED) == 0 && w.gov.polls_today && hour >= (w.rise_hour() + 1.0).min(10.0).max(8.0) + later && hour < 19.5 {
            w.persons[p.ix()].mind.flags |= flag::BALLOT_ASKED;
            if crate::gov::has_ballot(w, p) {
                let jur = w.home_jur_of(w.persons[p.ix()].household).unwrap_or(w.polity.town);
                let place = crate::gov::poll_place(w, jur);
                w.persons[p.ix()].mind.intent = Intent::None;
                let doing = if w.is_fork() { String::new() } else { format!("Voting at {}", super::voice::place_label(w, place)) };
                set_out(w, p, place, Plan { activity: Activity::Vote, slots: 2, doing, arg: 0 });
                return true;
            }
        }
        // In a rising, those who have risen go to the square from first light and do not go home till dark
        // (`gov::politics` sets `Civic::rebelling` and ends it).
        let rising = w.persons[p.ix()].civic.rebelling && w.gov.unrest.uprising.is_some();
        if rising && (7.0..21.0).contains(&hour) && crate::gov::wants_to_protest(w, p) {
            let heart = w.map.heart;
            w.persons[p.ix()].mind.intent = Intent::None;
            let doing = if w.is_fork() { String::new() } else { format!("Up in arms at {}", super::voice::place_label(w, heart)) };
            let slots = ((21.0 - hour) * SLOTS_PER_HOUR as f32).clamp(1.0, acts::CHUNK as f32) as u32;
            set_out(w, p, heart, Plan { activity: Activity::Rebel, slots, doing, arg: 0 });
            return true;
        }
        // A crowd they mean to join: asked once a day, in the day; the law has its say before they go.
        if !rising && flags & flag::PROTEST_ASKED == 0 && (10.0..18.0).contains(&hour) {
            w.persons[p.ix()].mind.flags |= flag::PROTEST_ASKED;
            if crate::gov::wants_to_protest(w, p) {
                let heart = w.map.heart;
                if super::acts::lawful(w, p, &crate::statute::Act::new(Action::Protest, heart, 0.0)) {
                    w.persons[p.ix()].mind.intent = Intent::None;
                    let doing = if w.is_fork() { String::new() } else { format!("Protesting at {}", super::voice::place_label(w, heart)) };
                    set_out(w, p, heart, Plan { activity: Activity::Protest, slots: 8, doing, arg: 0 });
                    w.persons[p.ix()].civic.protesting = true;
                    return true;
                }
            }
        }
    }
    // A small child with no grown-up of the house at home goes where one of them is; away from home, they eat there
    // first if that is worth more, as the grown-up does at work (`errands::bite`).
    if age < SMALL_CHILD_AGE {
        if w.home_of(p).is_some_and(|h| h != w.persons[p.ix()].loc) && errands::bite(w, p) { return true; }
        if errands::tag_along(w, p) { return true; }
    }
    false
}

/// An option as the planner weighs it: what it is worth (in utility, `npu`), the slots it takes (the walk there and
/// back included).
#[derive(Clone, Copy, Debug)]
pub struct Cand { pub opt: Opt, pub value: f32, pub slots: u32 }

/// Every option open to them now, weighed (`Cand`). Idle is among them: worth nothing, a slot.
pub fn candidates(w: &World, c: &Ctx) -> Vec<Cand> {
    let per = &w.persons[c.p.ix()];
    let mut out = vec![Cand { opt: Opt::Idle, value: 0.0, slots: 1 }];
    let avail = c.deadline.map(|d| d.saturating_sub(c.slot)).unwrap_or(u32::MAX);
    let small = c.age < SMALL_CHILD_AGE;
    let mut had_sleep = false;
    // Bounded by the shortlist (a couple of dozen entries).
    for e in &per.mind.menu {
        if e.kit_missing || per.mind.blocked.contains(&e.practice) { continue; }
        let Some(x) = score_cand(w, c, e, avail, small) else { continue };
        if w.life.index.facts.get(e.practice.ix()).is_some_and(|f| f.long_rest) { had_sleep = true; }
        out.push(x);
    }
    // Every way of eating what the larder holds, beside the shortlist: what to eat, in what form, is weighed afresh
    // each time (bounded by the practices answering hunger, a dozen or two).
    for e in larder_ways(w, c) {
        if per.mind.blocked.contains(&e.practice) { continue; }
        if let Some(x) = score_cand(w, c, &e, avail, small) { out.push(x); }
    }
    // Sleep where they lie, when no practice of sleep can be begun.
    if !had_sleep { if let Some(x) = plain_sleep(w, c, avail) { out.push(x); } }
    if !small {
        for (e, rate, slots) in errands::options(w, c, avail).iter() {
            out.push(Cand { opt: Opt::Errand(e), value: rate * slots.max(1) as f32, slots: slots.max(1) });
        }
    }
    out
}

/// Each option's score: what it is worth a slot of the time it takes. (Charging each option for what its time puts
/// off of the other wants, or ordering the day's acts by Smith's rule, was tried: neither did better, and the second
/// starved the long acts - re-weighed every few slots, a gathering trip that waiting costs little is put off behind
/// one short thing after another and never done. See the design notes, section 20.)
pub fn scores(_w: &World, _c: &Ctx, cands: &[Cand]) -> Vec<f32> {
    cands.iter().map(|x| x.value / x.slots.max(1) as f32).collect()
}

/// The best option now, what it is worth a slot of the time it takes, and the worth a slot of the best other
/// option (what the slot costs them at the margin).
pub fn best_two(w: &World, c: &Ctx) -> (Opt, f32, f32) {
    let cands = candidates(w, c);
    let s = scores(w, c, &cands);
    let i = (0..cands.len()).max_by(|a, b| s[*a].total_cmp(&s[*b])).unwrap_or(0);
    let rate = |x: &Cand| x.value / x.slots.max(1) as f32;
    let instead = cands.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, x)| rate(x)).fold(0.0f32, f32::max);
    let x = &cands[i];
    (x.opt, rate(x), instead)
}

/// The ways of eating from the larder not on their shortlist (done at home or anywhere, the house's kit to hand),
/// as entries to be weighed.
pub(super) fn larder_ways<'a>(w: &'a World, c: &'a Ctx) -> impl Iterator<Item = menu::Entry> + 'a {
    let per = &w.persons[c.p.ix()];
    let hh = &w.households[c.hh.ix()];
    w.life.index.by_want.get(Want::Sustenance as usize).map(|v| v.as_slice()).unwrap_or(&[]).iter().copied().filter_map(move |id| {
        let pr = w.codex.practice(id);
        if !errands::feeds_from_larder(w, pr) || per.mind.menu.iter().any(|e| e.practice == id) { return None; }
        if pr.kit.iter().any(|g| hh.has(*g) < menu::KIT_HELD) || pr.inputs.iter().any(|(g, _)| hh.has(*g) <= 0.0) { return None; }
        Some(menu::Entry { practice: id, place: None, firm: None, price: 0.0, kit_missing: false, walk: u16::MAX })
    })
}

/// The rest a slot of the best night's sleep the codex knows in a venue gives, without kit (the codex always has one
/// at home and one out of doors: `codex::gen::validate`).
fn rest_rate_at(w: &World, venue: Venue) -> Option<f32> {
    w.life.index.by_want.get(Want::Rest as usize).and_then(|v| v.iter().map(|id| w.codex.practice(*id)).filter(|p| p.slots >= 12 && p.venue == venue && p.kit.is_empty()).map(|p| p.yields.iter().filter(|(x, _)| *x == Want::Rest).map(|(_, y)| *y).sum::<f32>() / p.slots as f32).fold(None, |a: Option<f32>, b| Some(a.map_or(b, |a| a.max(b)))))
}

/// Sleep without a practice of its own, where they lie: the rest a slot gives, and the bed's quality for mending
/// (`acts::mend`). Under their own roof, as the best night's sleep at home gives, in the home's quality; without
/// one, as the best night in the open gives, its bed as good as that is against a night at home.
pub(super) fn plain_rest(w: &World, rough: bool, q_home: f32) -> (f32, f32) {
    let home = rest_rate_at(w, Venue::Home).filter(|r| *r > 0.0);
    let open = rest_rate_at(w, Venue::Outdoors).filter(|r| *r > 0.0);
    match (rough, home, open) {
        (true, Some(h), Some(o)) => (o, o / h),
        (true, None, Some(o)) => (o, 1.0),
        (_, Some(h), _) => (h * q_home, q_home),
        (_, None, Some(o)) => (o * q_home, q_home),
        _ => (0.0, 0.0),
    }
}

/// How many slots of sleep: enough to be rested; but sleep begun in their own night, or that would end in it, runs
/// to their rising - the body's clock holds a sleeper asleep through their biological night whatever the pressure
/// to sleep has fallen to (the two-process model of sleep: Borbely 1982; Daan, Beersma & Borbely 1984). No longer
/// than what binds them, no more than the practice runs.
fn sleep_slots(c: &Ctx, per_slot: f32, cap: u32, avail: u32) -> u32 {
    let need = ((100.0 - c.levels[Want::Rest as usize]).max(0.0) / per_slot.max(1e-3)).ceil() as u32;
    let to_rise = (hours_until(c.hour, c.rise) * SLOTS_PER_HOUR as f32).round() as u32;
    let wake = wrap24(c.hour + need as f32 / SLOTS_PER_HOUR as f32);
    let s = if c.in_bed_hours || (in_hours(wake, c.bed, c.rise) && to_rise > need) { to_rise.max(1) } else { need };
    s.min(cap).min(avail).max(1)
}

fn plain_sleep(w: &World, c: &Ctx, avail: u32) -> Option<Cand> {
    let rough = c.home.is_none();
    let (per_slot, bed) = plain_rest(w, rough, c.q_home);
    let slots = sleep_slots(c, per_slot, u32::MAX, avail);
    let place = c.home.unwrap_or_else(|| hearth(w, c));
    let walk = c.walk(w, place);
    let (rest, mend) = (per_slot * slots as f32, super::acts::mend_gain(w, c.p, slots, bed));
    let value = crate::npu::want_worth(w, c.p, Want::Rest, rest) + crate::npu::want_worth(w, c.p, Want::Health, mend);
    Some(Cand { opt: Opt::Sleep { place, slots }, value, slots: slots + walk })
}

/// Where someone without a roof lies and keeps their fire: where they are, if it is out of doors, or open ground.
fn hearth(w: &World, c: &Ctx) -> PlaceId { if w.places.get(c.loc.ix()).is_some_and(|p| p.outdoor) { c.loc } else { *w.life.index.outdoor.first().unwrap_or(&w.map.heart) } }

/// Score one shortlisted practice for now, or None if it cannot be begun. Reads the practice's facts as laid out
/// in the index (see `index::Facts`), not the codex's entry.
pub(super) fn score_practice(w: &World, c: &Ctx, e: &menu::Entry, avail: u32, small: bool) -> Option<(Opt, f32)> {
    score_cand(w, c, e, avail, small).map(|x| (x.opt, x.value / x.slots.max(1) as f32))
}

/// `score_practice`, as the planner weighs it (`Cand`).
pub(super) fn score_cand(w: &World, c: &Ctx, e: &menu::Entry, avail: u32, small: bool) -> Option<Cand> {
    let f = w.life.index.facts.get(e.practice.ix())?;
    if !in_hours(c.hour, f.from, f.to) { return None; }
    if f.rest_day_only && !c.rest_day { return None; }
    if f.seasons & (1u64 << (c.season as u64).min(63)) == 0 { return None; }
    if c.age < f.min_age || c.age > f.max_age || !f.known || (f.lesson && c.age < ADULT_AGE) { return None; } // a child's lessons are bound (see `errands::to_lesson`)
    // Its goods must be in the larder (services are bought where it is done); a part of a helping left over is
    // eaten as a smaller meal (see `helping`).
    let mut part = 1.0f32;
    if f.n_goods > 0 {
        part = portion(w, c.p, c.hh, f);
        if part <= 0.0 { return None; }
    }
    // Where.
    let mut host = None;
    let place = match f.venue {
        Venue::Home => match c.home { Some(h) => h, None if f.n_goods > 0 && !f.service => hearth(w, c), None => return None },
        Venue::Anywhere => c.loc,
        Venue::Outdoors => { if small { return None; } e.place? }
        Venue::At(_) => {
            // Children do not spend the household's coin on themselves.
            if small || c.age < ALONE_AGE && f.service { return None; }
            // They know whether it is open.
            let pl = e.place?;
            if let Some(firm) = e.firm { if (e.walk as u32) <= 4 && !errands::serving(w, firm, pl) { return None; } }
            pl
        }
        Venue::Visit => {
            if small { return None; }
            let (fr, pl) = errands::host_to_visit(w, c.p)?;
            host = Some(fr);
            pl
        }
    };
    // In their own night they stay in; whoever is minding the small children stays with them.
    if (c.in_bed_hours || c.minding) && Some(place) != c.home && place != c.loc { return None; }
    // The walk: from home as reckoned when the shortlist was drawn, else as the way lies now.
    let from_home = e.walk != u16::MAX && e.place == Some(place);
    let walk = if place == c.loc { 0 } else if from_home && c.home == Some(c.loc) { ((e.walk as f32 / c.pace).ceil() as u32).max(1) } else { c.walk(w, place) };
    // It must still be its hour when they get there.
    if walk > 0 && !in_hours(wrap24(c.hour + walk as f32 / SLOTS_PER_HOUR as f32), f.from, f.to) { return None; }
    // A night out of doors is for those without a roof (its exposure is felt when it is done: see `acts::finish`).
    if f.long_rest && matches!(f.venue, Venue::Outdoors) && c.home.is_some() { return None; }
    // What is done with one's partner wants them there: there now, or as they expect them to be at home by then.
    let q_partner = if f.company != Company::Partner { 1.0 }
        else if super::acts::partner_here(w, c.p, place) { 1.0 }
        else if Some(place) == c.home && w.persons[c.p.ix()].spouse.is_some_and(|s| w.persons[s.ix()].present) { partner_expected(w, c.p, c.hour + walk as f32 / SLOTS_PER_HOUR as f32) }
        else { return None };
    let slots = if f.long_rest { sleep_slots(c, f.rest_per_slot, f.slots as u32, avail.saturating_sub(walk)) } else if part < 1.0 { ((f.slots as f32 * part).ceil() as u32).max(1) } else { f.slots.max(1) as u32 };
    if walk + slots > avail { return None; }
    // What it gives of each want, as they would have it (as `acts::finish` gives it): a home's quality in rest and
    // comfort, company found or not, their taste for it.
    let share = if part < 1.0 { part } else { slots as f32 / f.slots.max(1) as f32 };
    // A larger meal feeds the more; the rest of what a sitting gives it gives once.
    let fed_share = if part > 1.0 { part } else { share };
    let at_home = matches!(f.venue, Venue::Home);
    let q_home = if at_home { c.q_home } else { 1.0 };
    let q_company = if !f.social || f.company == Company::Partner { 1.0 } else if at_home && f.company == Company::Household { c.q_household } else { super::acts::company_factor(w, c.p, f.company, place, host, c.hh) };
    let pr = w.codex.practice(e.practice);
    let liked = super::acts::liked(w, c.p, &pr.taste);
    let mut value = 0.0;
    for (want, y) in f.yields() {
        let mut y = *y * if *want == Want::Sustenance { fed_share } else { share };
        if matches!(want, Want::Rest | Want::Comfort) { y *= q_home; }
        if *want == Want::Company { y *= q_company; }
        if matches!(want, Want::Diversion | Want::Company | Want::Comfort) { y *= liked; }
        value += crate::npu::want_worth(w, c.p, *want, y * q_partner);
        if *want == Want::Sustenance && y > 0.0 { value += crate::npu::relish_worth(w, c.p, super::relish(w, c.p, pr, y)); }
    }
    // What may come of lying with one's partner.
    if f.company == Company::Partner { value += q_partner * crate::demography::lying_together_worth(w, c.p); }
    // A long rest mends the body (`acts::mend`).
    if f.slots >= 12 {
        let mend = super::acts::mend_gain(w, c.p, slots, q_home);
        value += crate::npu::want_worth(w, c.p, Want::Health, mend);
    }
    // Less what it uses up: the larder's goods (worth what they are to the house), and the coin its service costs.
    for (g, q) in f.goods() { value -= crate::npu::cost_in(w, c.p, c.larder(w), crate::npu::Holding::Good(*g), q * part); }
    if e.price > 0.0 { value -= crate::npu::cost_in(w, c.p, c.larder(w), crate::npu::Holding::Coin, e.price); }
    let back = match c.home { Some(h) if h != place => if from_home { e.walk as u32 } else { c.walk_between(w, place, h) }, _ => 0 };
    Some(Cand { opt: Opt::Practice { practice: e.practice, place, firm: e.firm, host, slots }, value, slots: slots + walk + back })
}

/// Why they would do what they would do now: each option they have, with its score (`scores`), best first (for
/// traces and for the player asking "why").
pub fn explain(w: &mut World, p: PersonId) -> String {
    super::index::ensure(w);
    menu::ensure(w, p);
    let mut c = context(w, p);
    (c.need, c.need_offer, _) = errands::shopping(w, &c);
    let avail = c.deadline.map(|d| d.saturating_sub(c.slot)).unwrap_or(u32::MAX);
    let cands = candidates(w, &c);
    let s = scores(w, &c, &cands);
    let name = |o: &Opt| match o {
        Opt::Idle => "nothing much".to_string(),
        Opt::Practice { practice, .. } => w.codex.practice(*practice).name.clone(),
        Opt::Sleep { .. } => "sleep where they lie".to_string(),
        Opt::Errand(e) => format!("{e:?}"),
    };
    let mut rows: Vec<(f32, String)> = cands.iter().zip(&s).map(|(x, sc)| (*sc, format!("{} (worth {:.2e} over {} slots, {:.2e} a slot)", name(&x.opt), x.value, x.slots, x.value / x.slots.max(1) as f32))).collect();
    let per = &w.persons[p.ix()];
    for e in &per.mind.menu {
        let n = w.codex.practice(e.practice).name.clone();
        if e.kit_missing { rows.push((f32::NEG_INFINITY, format!("{n} (lacks its kit)"))); }
        else if score_cand(w, &c, e, avail, c.age < SMALL_CHILD_AGE).is_none() { rows.push((f32::NEG_INFINITY, format!("{n} (not now)"))); }
    }
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out = format!("    worth of a point: {}; a slot of their time {:.2e}\n", ALL_WANTS.iter().map(|x| format!("{} {:.1e}", x.name(), crate::npu::mv(w, p, crate::npu::Kind::Want(*x), 0.0))).collect::<Vec<_>>().join(" "), crate::npu::slot_worth(w, p));
    for (r, n) in rows { if r.is_finite() { out += &format!("    {r:>10.2e}  {n}\n"); } else { out += &format!("            --  {n}\n"); } }
    out
}

/// Set them about the chosen option.
pub(super) fn carry_out(w: &mut World, c: &Ctx, o: Opt) {
    let p = c.p;
    match o {
        Opt::Idle => idle(w, c),
        Opt::Practice { practice, place, firm, host, slots } => {
            let pr = w.codex.practice(practice);
            w.persons[p.ix()].mind.intent = Intent::Practice { practice, firm, host, slots: slots as u16 };
            let doing = if w.is_fork() { String::new() } else { super::voice::doing_line(w, p, pr, place, host) };
            if place != c.loc && w.is_night_at(c.hour) && w.places.get(place.ix()).is_some_and(|x| x.outdoor) {
                // Out of doors at night: the law may have a word about it.
                let act = crate::statute::Act::new(Action::BeOutside, place, 1.0);
                if !crate::law::attempt(w, p, &act).proceeds() { w.persons[p.ix()].mind.blocked.push(practice); w.persons[p.ix()].mind.intent = Intent::None; idle(w, c); return; }
            }
            set_out(w, p, place, Plan { activity: Activity::Practice(practice), slots, doing, arg: 0 });
        }
        Opt::Sleep { place, slots } => {
            w.persons[p.ix()].mind.intent = Intent::Sleep;
            let doing = if w.is_fork() { String::new() } else if c.home == Some(place) { "Asleep at home".to_string() } else { format!("Sleeping rough at {}", super::voice::place_label(w, place)) };
            set_out(w, p, place, Plan { activity: Activity::Sleep, slots, doing, arg: 0 });
        }
        Opt::Errand(e) => errands::carry_out(w, c, e),
    }
}

/// Nothing worth doing: stay where they are (or go home), until the hour turns or something binds them.
pub fn idle(w: &mut World, c: &Ctx) {
    let p = c.p;
    w.persons[p.ix()].mind.intent = Intent::None;
    // Until the hour after next turns (an idle hour is chosen again little differently).
    let to_hour = SLOTS_PER_HOUR - c.slot % SLOTS_PER_HOUR;
    let mut slots = (to_hour + if c.minding || c.age < ALONE_AGE { 0 } else { SLOTS_PER_HOUR }).max(2);
    if let Some(d) = c.deadline { slots = slots.min(d.saturating_sub(c.slot).max(1)); }
    let fork = w.is_fork();
    // In their own night with nothing pressing: to bed, or lying in it, until they rise.
    if c.in_bed_hours && c.home.is_some() {
        let to_rise = ((hours_until(c.hour, c.rise) * SLOTS_PER_HOUR as f32).round() as u32).max(2);
        let slots = to_rise.min(c.deadline.map(|d| d.saturating_sub(c.slot).max(2)).unwrap_or(u32::MAX));
        let h = c.home.unwrap_or(c.loc);
        w.persons[p.ix()].mind.intent = Intent::Sleep;
        set_out(w, p, h, Plan { activity: Activity::Sleep, slots, doing: if fork { String::new() } else { "In bed".to_string() }, arg: 0 });
        return;
    }
    match c.home {
        Some(h) if h != c.loc => {
            let doing = if fork { String::new() } else { super::voice::at_home_line(w, p) };
            set_out(w, p, h, Plan { activity: Activity::Idle, slots: slots.max(2), doing, arg: 0 });
        }
        _ => {
            let doing = if fork { String::new() } else if c.home == Some(c.loc) { super::voice::at_home_line(w, p) } else { "Passing the time".to_string() };
            super::begin(w, p, Plan { activity: Activity::Idle, slots, doing, arg: 0 });
        }
    }
}
