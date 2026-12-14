//! The planner: what a person does next, chosen when their last activity ends.
//!
//! How the choice is made
//! ----------------------
//! First what binds them: a stint of work whose hours have come (or are near enough that they must set out now), a
//! lesson the household has sent a child to, a post, a ballot, a summons, a crowd they mean to join. Otherwise
//! every option they have is given one number - what it is worth per slot of their time - and they take the best:
//!
//!  * each practice on their shortlist (`menu`) that can be begun here and now (its hours, season, day, their
//!    age, its kit owned, its goods in the larder or its service on sale where they would go), worth what it yields
//!    of each want, each point weighed by how much that want matters to them (`menu::weights`) and how low it has
//!    fallen (a want nearly sated is worth little more; one near empty, a great deal), times their standing
//!    liking for it (taste, vice, company, custom, quirk), less for having done it lately, less what it costs in
//!    coin (weighed by how dear coin is to them: `decide::dearness`), over the slots it takes with the walk there;
//!  * sleep where they lie, when no practice of sleep begins at this hour (a night-worker coming off at three);
//!  * the errands (`errands`): buying for the household, looking for work or a gig, looking for a roof, asking kin
//!    for food, taking what is not theirs - each valued in the same units by what it would let them do or spare them;
//!  * doing nothing much where they are, which is worth a little.
//!
//! Custom enters as the hour: the culture's rising and supper and the number of its meals make hunger press harder
//! at mealtimes and sleep press at night (each person keeping their own hours about the custom, and a night-worker
//! keeping theirs about their work). Nothing else is scheduled: a day is whatever these choices add up to.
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

/// Coin-equivalent of a day's income, in the planner's units of value (a point of a want, weighed): what lets a
/// purchase be set against what it does for them.
pub const COIN_UNITS: f32 = 70.0;
/// What an idle slot is worth: pottering about, sitting, being.
pub const IDLE_RATE: f32 = 0.25;

/// Everything a choice is made from, read once per waking.
impl Ctx {
    /// Slots to walk from where they are to a place, near enough for choosing (straight line, a usual road, the
    /// season's going and their own pace). The walk itself, once chosen, is reckoned exactly (`World::travel_slots`).
    pub fn walk(&self, w: &World, to: PlaceId) -> u32 { self.walk_between(w, self.loc, to) }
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
    /// How much a point of each want is worth just now (weight x how low it is x the hour).
    pub urgency: [f32; N_WANT],
    /// The slot by which they must be setting out for something that binds them (a stint, a lesson), if any.
    pub deadline: Option<u32>,
    /// Their own night: the hour they go to bed and the hour they rise.
    pub rise: f32,
    pub in_bed_hours: bool,
    /// Bedtime is within the hour and a half: a sleep begun now is the night's, not a nap.
    pub near_bed: bool,
    pub rest_day: bool,
    /// How heavily a coin weighs with them (1 comfortable, up to 4 with nothing put by), per day of income.
    pub coin: f32,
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

/// A person's own night (bed hour, rising hour): the custom's, shifted a little by temperament and age, and moved
/// about their work if their work keeps them up or gets them up.
pub fn own_night(w: &World, p: PersonId) -> (f32, f32) {
    let per = &w.persons[p.ix()];
    let age = per.age_on(w.day());
    let mut rise = w.rise_hour() + (hash01(p.0, 7, 1) - 0.4) * 1.5 + if age < ADULT_AGE { 0.5 } else { 0.0 } - if age > ELDER_AGE { 0.4 } else { 0.0 };
    // Children need more sleep: earlier to bed the younger they are.
    let mut bed = rise - 8.0 - if age < ADULT_AGE { 1.0 + (12.0 - age).clamp(0.0, 8.0) * 0.25 } else { 0.0 };
    // Work that ends in their night, or begins in it, moves the night (bounded by their engagements, a handful).
    for e in &per.jobs {
        let (from, slots) = e.terms.hours();
        let (start, end) = (from as f32 / 4.0, ((from as f32 + slots as f32) / 4.0).rem_euclid(24.0));
        let (b, r) = (bed.rem_euclid(24.0), rise.rem_euclid(24.0));
        if in_hours(end, b, r) && end != r {
            // A late finisher: to bed after work, up eight hours later.
            bed = end + 0.5;
            rise = bed + 8.0;
        } else if in_hours(start, b, r) {
            // An early starter: up before work, to bed eight hours before that.
            rise = start - 0.75;
            bed = rise - 8.0;
        }
    }
    (bed.rem_euclid(24.0), rise.rem_euclid(24.0))
}

/// How full someone must be for a meal just eaten to hold them till the next (on the want's 0..100 scale): below
/// it, a second helping is still wanted. A meal's helping is about a quarter of a day's want, so that a day of the
/// customary meals only keeps a person level; someone who lets the want run near empty at night sits down to the
/// first meal famished, and one helping leaves them as hungry as the day goes on.
pub const SATED: f32 = 50.0;

/// The least of a helping that is still sat down to: what is left in the larder of a meal's goods (a part kept
/// over, or what spoiled of it overnight) is eaten as a smaller meal - in its share of the time, for its share of
/// what it gives - rather than thrown out for want of a whole one.
pub const LEAST_HELPING: f32 = 0.3;

/// The part of a helping of a practice the household's larder holds (1 a whole one or more), for a way of eating;
/// a practice that does not feed is had whole or not at all.
pub fn helping(w: &World, hh: HouseholdId, f: &super::index::Facts) -> f32 {
    let h = &w.households[hh.ix()];
    let mut part = 1.0f32;
    for (g, q) in f.goods() { part = part.min(h.has(*g) / q.max(1e-4)); }
    if part >= 1.0 - 1e-4 { return 1.0; }
    let feeds = f.yields().iter().any(|(x, y)| *x == Want::Sustenance && *y > 0.0);
    if feeds && part >= LEAST_HELPING { part } else { 0.0 }
}

/// The customary mealtimes: the first soon after rising, the last at supper or, where supper comes early in their
/// day, an hour and a half before bed (the day's eating spread over the hours they are up), the rest between.
pub fn near_meal(w: &World, hour: f32, rise: f32, bed: f32) -> bool {
    let cu = &w.codex.culture;
    let meals = cu.meals.clamp(1, 6) as f32;
    let first = rise + 0.5;
    let sup = if cu.sup > first { cu.sup } else { first + 11.0 };
    let last = rise + hours_until(rise, bed) - 1.5;
    let sup = if last > sup { last } else { sup };
    if meals <= 1.0 { return (hour - sup).abs() < 1.25; }
    let step = (sup - first) / (meals - 1.0);
    (0..meals as usize).any(|k| { let t = first + step * k as f32; (hour - t).abs() < 1.0 || (hour + 24.0 - t).abs() < 1.0 })
}

fn context(w: &World, p: PersonId) -> Ctx {
    let per = &w.persons[p.ix()];
    let slot = w.slot;
    let hour = w.hour();
    let age = per.age_on(w.day());
    let hh = per.household;
    let home = w.home_of(p);
    let today = w.day() + 1;
    let (bed, rise) = if per.mind.night.0 == today && per.mind.night.1 as usize == per.jobs.len() { (per.mind.night.2, per.mind.night.3) } else { own_night(w, p) };
    // Their night - unless they are already rested (a draught that halves the need for sleep leaves them up early).
    // (Rested in the small hours, they lie on till nearer the morning, unless wholly rested: a draught that halves the need for sleep has them up.)
    let in_bed_hours = in_hours(hour, bed, rise) && (per.wants[Want::Rest as usize] < 88.0 || (hours_until(hour, rise) > 3.5 && per.wants[Want::Rest as usize] < 97.0));
    let levels = per.wants;
    let wt = menu::weights(&per.prefs, age < ADULT_AGE);
    let mut urgency = [0.0; N_WANT];
    let meal = near_meal(w, hour, rise, bed);
    for want in ALL_WANTS {
        let i = want as usize;
        let d = ((100.0 - levels[i]) / 100.0).clamp(0.0, 1.0);
        let custom = match want {
            Want::Rest => if in_bed_hours { 5.0 } else if levels[i] < 25.0 { 1.0 } else { 0.25 },
            Want::Sustenance => if meal { 2.0 } else if levels[i] < 30.0 { 1.2 } else { 0.45 },
            _ => 1.0,
        };
        urgency[i] = wt[i] * custom * (0.03 + 2.2 * d * d);
    }
    // A meal lately eaten: the next can wait (one meal at a sitting, not three) - once it has filled them. Someone who
    // sat down famished and rises still hungry takes a second helping while the meal is on.
    let ate = per.mind.recent.iter().any(|(x, s)| slot.saturating_sub(*s) < 2 * SLOTS_PER_HOUR && w.life.index.facts.get(x.ix()).is_some_and(|f| f.meal));
    if ate && levels[Want::Sustenance as usize] >= SATED { urgency[Want::Sustenance as usize] *= 0.25; }
    // In their own night, being up is for something pressing: everything but sleep counts for less.
    if in_bed_hours { for want in ALL_WANTS { if want != Want::Rest { urgency[want as usize] *= 0.35; } } }
    let deadline = next_binding(w, p, slot);
    let coin = crate::decide::dearness(w, p) * COIN_UNITS / crate::decide::daily_scale(w, p);
    let minding = w.life.hh.get(hh.ix()).and_then(|h| h.minder) == Some(p) && small_ones_at_home(w, hh);
    Ctx { p, slot, hour, age, hh, home, loc: per.loc, levels, urgency, deadline, rise, in_bed_hours, near_bed: hours_until(hour, bed) < 1.5, rest_day: w.is_rest_day(), coin, minding, pace: per.pace(slot).max(0.1),
        q_home: home.map(|h| super::acts::home_factor(w, hh, h)).unwrap_or(1.0),
        q_household: home.map(|h| super::acts::company_factor(w, p, crate::codex::Company::Household, h, None, hh)).unwrap_or(0.35),
        going: w.going(), need: None, need_offer: None, bed, season: w.season().ix() }
}

/// Keep what `context` reckoned that holds for the day: their night, the home's quality.
fn remember(w: &mut World, c: &Ctx) {
    let today = w.day() + 1;
    let per = &mut w.persons[c.p.ix()];
    if per.mind.night.0 != today || per.mind.night.1 as usize != per.jobs.len() {
        per.mind.night = (today, per.jobs.len().min(255) as u8, c.bed, c.rise);
    }
    if c.home.is_some() { if let Some(h) = w.life.hh.get_mut(c.hh.ix()) { if h.q_home.0 != today { h.q_home = (today, c.q_home); } } }
}

/// Are any of the household's small children at home just now?
fn small_ones_at_home(w: &World, hh: HouseholdId) -> bool {
    let day = w.day();
    let Some(home) = w.home_place_of(hh) else { return false };
    w.households[hh.ix()].members.iter().any(|m| { let o = &w.persons[m.ix()]; o.present && o.age_on(day) < 6.0 && o.loc == home })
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
        m.habit *= 0.93;
        m.custom *= 0.9;
        m.robbed *= 0.85;
        m.wards.retain(|(_, u)| *u > slot);
        m.recent.retain(|(_, s)| slot.saturating_sub(*s) < 3 * SLOTS_PER_DAY);
    }
    // Households: a minder for the small children, and the children's lessons.
    for h in 0..w.households.len() {
        let hid = HouseholdId(h as u32);
        let members = w.members(hid);
        if members.is_empty() { continue; }
        let small = members.iter().any(|m| w.age(*m) < 6.0);
        let minder = if small {
            // Whoever of the grown-ups is least bound today: fewest hours of work, then the eldest.
            members.iter().copied().filter(|m| w.age(*m) >= 12.0).min_by_key(|m| {
                let hours: u32 = w.persons[m.ix()].jobs.iter().filter(|e| e.terms.works_on(day)).map(|e| e.terms.hours().1 as u32).sum();
                (hours, w.persons[m.ix()].birth_day)
            })
        } else { None };
        w.life.hh[h].minder = minder;
        for m in members {
            let age = w.age(m);
            if (5.0..ADULT_AGE).contains(&age) && errands::send_to_lessons(w, m) { w.persons[m.ix()].mind.flags |= flag::SCHOOL; }
        }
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
    if c.age >= 12.0 {
        let quiet = w.life.hh.get(c.hh.ix()).map(|h| h.quiet_until).unwrap_or(0);
        if slot >= quiet {
            let pick;
            (c.need, c.need_offer, pick) = errands::shopping(w, &c);
            let (need, offer, day) = (c.need, c.need_offer, w.day() + 1);
            let tend = super::tend::weigh(w, &c);
            if let Some(h) = w.life.hh.get_mut(c.hh.ix()) { h.need = need; h.need_offer = offer; h.tend = tend; if pick.is_some() { h.food_pick = (day, pick); } h.quiet_until = slot + if need.is_some() { 2 * SLOTS_PER_HOUR } else { 3 * SLOTS_PER_HOUR }; }
        } else if let Some(h) = w.life.hh.get(c.hh.ix()) {
            c.need = h.need;
            c.need_offer = h.need_offer;
        }
    }
    let (best, rate) = best_option(w, &c);
    let _ = rate;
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
        // (Not on an empty stomach with food in the house: they eat first, and are asked again after.)
        let famished = super::want_now(w, p, Want::Sustenance) < 25.0 && errands::food_in_house(w, w.persons[p.ix()].household) >= 1.0;
        if !rising && !famished && flags & flag::PROTEST_ASKED == 0 && (10.0..18.0).contains(&hour) {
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
    // Off a stint in the field and hungry: a meal there from what they brought, as at the bench.
    if w.persons[p.ix()].activity == Activity::Tend && errands::snack(w, p) { return true; }
    // A small child with no grown-up of the house at home goes where one of them is; away from home and hungry, they
    // have a bite from the pocket first, as the grown-up has at work (`errands::snack`).
    if age < 6.0 {
        if w.home_of(p).is_some_and(|h| h != w.persons[p.ix()].loc) && errands::snack(w, p) { return true; }
        if errands::tag_along(w, p) { return true; }
    }
    false
}

/// The best thing to do now, and what it is worth per slot.
pub fn best_option(w: &World, c: &Ctx) -> (Opt, f32) {
    let per = &w.persons[c.p.ix()];
    // Lying in bed in the night is worth more than being up and about for nothing.
    let mut best = (Opt::Idle, if c.in_bed_hours { 4.0 * IDLE_RATE } else { IDLE_RATE });
    let avail = c.deadline.map(|d| d.saturating_sub(c.slot)).unwrap_or(u32::MAX);
    let small = c.age < 6.0;
    let mut had_sleep = false;
    // Bounded by the shortlist (a couple of dozen entries).
    for e in &per.mind.menu {
        if e.kit_missing || per.mind.blocked.contains(&e.practice) { continue; }
        let Some((opt, rate)) = score_practice(w, c, e, avail, small) else { continue };
        if matches!(opt, Opt::Practice { slots, .. } if slots >= 12) { had_sleep = true; }
        if rate > best.1 { best = (opt, rate); }
    }
    // Sleep where they lie, when no practice of sleep can be begun.
    if !had_sleep && (c.in_bed_hours || c.levels[Want::Rest as usize] < 20.0) {
        if let Some((opt, rate)) = plain_sleep(w, c, avail) { if rate > best.1 { best = (opt, rate); } }
    }
    if !small {
        for e in errands::options(w, c, avail).iter() { if e.1 > best.1 { best = (Opt::Errand(e.0), e.1); } }
    }
    best
}

/// The rest a practice gives per slot (for sleep without a practice, set against the best sleep they know).
pub(super) fn rest_rate(w: &World) -> f32 {
    w.life.index.by_want.get(Want::Rest as usize).and_then(|v| v.iter().map(|id| w.codex.practice(*id)).filter(|p| p.slots >= 12 && p.venue == Venue::Home && p.kit.is_empty()).map(|p| p.yields.iter().filter(|(x, _)| *x == Want::Rest).map(|(_, y)| *y).sum::<f32>() / p.slots as f32).fold(None, |a: Option<f32>, b| Some(a.map_or(b, |a| a.max(b))))).unwrap_or(85.0 / 32.0)
}

/// How many slots of sleep: enough to be rested, no later than their rising or what binds them, no more than the practice runs.
fn sleep_slots(c: &Ctx, per_slot: f32, cap: u32, avail: u32) -> u32 {
    let need = ((100.0 - c.levels[Want::Rest as usize]).max(0.0) / per_slot.max(0.1) * 1.05).ceil() as u32;
    let to_rise = (hours_until(c.hour, c.rise) * SLOTS_PER_HOUR as f32).round() as u32;
    // In their night they sleep through to their rising, unless they need much less (a draught that halves the need).
    let night = c.in_bed_hours || c.near_bed;
    let mut s = if night && need * 13 >= to_rise * 10 { to_rise } else { need };
    s = s.min(cap + cap / 4);
    if night { s = s.min(to_rise.max(4)); } else { s = s.min(if c.levels[Want::Rest as usize] < 10.0 { 16 } else { 8 }); } // by day, a nap
    s.min(avail).max(2)
}

fn plain_sleep(w: &World, c: &Ctx, avail: u32) -> Option<(Opt, f32)> {
    if c.levels[Want::Rest as usize] >= 88.0 { return None; }
    let rough = c.home.is_none();
    let per_slot = rest_rate(w) * if rough { 0.6 } else { 0.85 };
    let slots = sleep_slots(c, per_slot, 40, avail);
    if slots < 2 { return None; }
    let place = c.home.unwrap_or_else(|| hearth(w, c));
    let walk = c.walk(w, place);
    let gain = (per_slot * slots as f32).min(100.0 - c.levels[Want::Rest as usize]);
    let rate = gain * c.urgency[Want::Rest as usize] / (slots + walk) as f32;
    Some((Opt::Sleep { place, slots }, rate))
}

/// Where someone without a roof lies and keeps their fire: where they are, if it is out of doors, or open ground.
fn hearth(w: &World, c: &Ctx) -> PlaceId { if w.places.get(c.loc.ix()).is_some_and(|p| p.outdoor) { c.loc } else { *w.life.index.outdoor.first().unwrap_or(&w.map.heart) } }

/// Score one shortlisted practice for now, or None if it cannot be begun. Reads the practice's facts as laid out
/// in the index (see `index::Facts`), not the codex's entry.
fn score_practice(w: &World, c: &Ctx, e: &menu::Entry, avail: u32, small: bool) -> Option<(Opt, f32)> {
    let f = w.life.index.facts.get(e.practice.ix())?;
    if !in_hours(c.hour, f.from, f.to) { return None; }
    if f.rest_day_only && !c.rest_day { return None; }
    if f.seasons & (1u64 << (c.season as u64).min(63)) == 0 { return None; }
    if c.age < f.min_age || c.age > f.max_age || !f.known || (f.lesson && c.age < ADULT_AGE) { return None; } // a child's lessons are bound (see `errands::to_lesson`)
    // Its goods must be in the larder (services are bought where it is done).
    // (And how plentifully: what a house holds more of than it will soon use is worth less to it, a unit at a time.)
    // (A part of a helping left over is eaten as a smaller meal: see `LEAST_HELPING`.)
    let mut plenty = 1.0f32;
    let mut part = 1.0f32;
    if f.n_goods > 0 {
        part = helping(w, c.hh, f);
        if part <= 0.0 { return None; }
        let hh = &w.households[c.hh.ix()];
        let uses = 2.0 * hh.members.len().max(1) as f32;
        for (g, q) in f.goods() {
            let held = hh.has(*g);
            plenty = plenty.min((uses * q.max(1e-3) / held.max(1e-3)).min(1.0));
        }
    }
    // Where.
    let mut host = None;
    let place = match f.venue {
        Venue::Home => match c.home { Some(h) => h, None if f.n_goods > 0 && !f.service => hearth(w, c), None => return None },
        Venue::Anywhere => c.loc,
        Venue::Outdoors => { if small { return None; } e.place? }
        Venue::At(_) => {
            // Children do not spend the household's coin on themselves.
            if small || c.age < 14.0 && f.service { return None; }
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
    // The walk: from home as reckoned when the shortlist was drawn, else as the way lies now.
    let from_home = e.walk != u16::MAX && e.place == Some(place);
    let walk = if place == c.loc { 0 } else if from_home && c.home == Some(c.loc) { ((e.walk as f32 / c.pace).ceil() as u32).max(1) } else { c.walk(w, place) };
    // It must still be its hour when they get there.
    if walk > 0 && !in_hours(wrap24(c.hour + walk as f32 / SLOTS_PER_HOUR as f32), f.from, f.to) { return None; }
    let back = match c.home { Some(h) if h != place => if from_home { e.walk as u32 } else { c.walk_between(w, place, h) }, _ => 0 };
    // Nobody settles to a night's sleep already rested (they lie in bed, or get up).
    if f.long_rest && c.levels[Want::Rest as usize] >= 88.0 { return None; }
    // A night out of doors is for those without a roof (its exposure is felt when it is done: see `acts::finish`).
    if f.long_rest && matches!(f.venue, Venue::Outdoors) && c.home.is_some() { return None; }
    let slots = if f.long_rest { sleep_slots(c, f.rest_per_slot, f.slots as u32, avail.saturating_sub(walk)) } else if part < 1.0 { ((f.slots as f32 * part).ceil() as u32).max(1) } else { f.slots.max(1) as u32 };
    if walk + slots > avail { return None; }
    // What it yields of each want, as they would have it: a home's quality in rest and comfort, company found or not.
    let share = if part < 1.0 { part } else { slots as f32 / f.slots.max(1) as f32 };
    let at_home = matches!(f.venue, Venue::Home);
    let q_home = if at_home { c.q_home } else { 1.0 };
    let q_company = if !f.social { 1.0 } else if at_home && f.company == Company::Household { c.q_household } else { super::acts::company_factor(w, c.p, f.company, place, host, c.hh) };
    let mut value = 0.0;
    for (want, y) in f.yields() {
        let i = *want as usize;
        let mut y = *y * share;
        if matches!(want, Want::Rest | Want::Comfort) { y *= q_home; }
        if *want == Want::Company { y *= q_company; }
        let room = (100.0 - c.levels[i]).max(0.0);
        value += y.min(room) * c.urgency[i];
        if y < 0.0 { value += y * c.urgency[i]; }
    }
    // Their liking, the pull of a vice they have taken to, the wish for something different, a jitter of the day.
    let m = &w.persons[c.p.ix()].mind;
    let mut mult = e.mult * (1.0 + m.habit * f.vice);
    // Done already this morning or afternoon: little wish to do it again so soon; done yesterday, a little less.
    // (The hungry are less particular: the same food again is food.)
    let feeds = f.yields().iter().any(|(x, y)| *x == Want::Sustenance && *y > 0.0);
    let hunger = if feeds { (1.0 - c.levels[Want::Sustenance as usize] / 50.0).clamp(0.0, 1.0) } else { 0.0 };
    for (x, s) in m.recent.iter() {
        if *x != e.practice { continue; }
        let ago = c.slot.saturating_sub(*s);
        let pen = if ago < 8 * SLOTS_PER_HOUR { 0.2 } else if ago < SLOTS_PER_DAY { 0.7 } else { 0.9 };
        mult *= pen + (1.0 - pen) * hunger;
    }
    mult *= 0.85 + 0.3 * hash01(c.p.0, e.practice.0 as u32, c.slot / SLOTS_PER_DAY);
    if c.minding && place != c.home.unwrap_or(place) { mult *= 0.3; }
    // A child's outings are a child's: near home.
    if c.age < 12.0 && walk > 3 { mult *= 0.5; }
    // What it costs: a service bought in full; goods from the larder at half what they would cost to replace, and
    // less where the house holds more of them than it will use in a day (a store eaten down is not bought again
    // unit for unit, and what lies over spoils).
    let cost = e.price * c.coin * if matches!(f.venue, Venue::At(_)) { 1.0 } else { 0.5 * plenty * part };
    let rate = (value * mult - cost) / (slots as f32 + walk as f32 + 0.5 * back as f32);
    Some((Opt::Practice { practice: e.practice, place, firm: e.firm, host, slots }, rate))
}

/// Why they would do what they would do now: each option they have, with its worth per slot, best first (for
/// traces and for the player asking "why").
pub fn explain(w: &mut World, p: PersonId) -> String {
    super::index::ensure(w);
    menu::ensure(w, p);
    let mut c = context(w, p);
    (c.need, c.need_offer, _) = errands::shopping(w, &c);
    let avail = c.deadline.map(|d| d.saturating_sub(c.slot)).unwrap_or(u32::MAX);
    let per = &w.persons[p.ix()];
    let mut rows: Vec<(f32, String)> = vec![(IDLE_RATE, "nothing much".into())];
    for e in &per.mind.menu {
        let name = w.codex.practice(e.practice).name.clone();
        if e.kit_missing { rows.push((f32::NEG_INFINITY, format!("{name} (lacks its kit)"))); continue; }
        match score_practice(w, &c, e, avail, c.age < 6.0) { Some((_, r)) => rows.push((r, name)), None => rows.push((f32::NEG_INFINITY, format!("{name} (not now)"))) }
    }
    if let Some((_, r)) = plain_sleep(w, &c, avail) { rows.push((r, "sleep where they lie".into())); }
    for (e, r) in errands::options(w, &c, avail).iter() { rows.push((r, format!("{e:?}"))); }
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut s = format!("    urgency: {}\n", ALL_WANTS.iter().map(|x| format!("{} {:.2}", x.name(), c.urgency[*x as usize])).collect::<Vec<_>>().join(" "));
    for (r, n) in rows { if r.is_finite() { s += &format!("    {r:>7.2}  {n}\n"); } else { s += &format!("       --  {n}\n"); } }
    s
}

/// Set them about the chosen option.
fn carry_out(w: &mut World, c: &Ctx, o: Opt) {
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
    let mut slots = (to_hour + if c.minding || c.age < 12.0 { 0 } else { SLOTS_PER_HOUR }).max(2);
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
