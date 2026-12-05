//! Who could see an act and how likely each is to notice it; what a would-be offender expects (assembled from the
//! same parts as the real chain in `chain.rs`, with the dice replaced by their odds); the paper trail; and how
//! disorderly each district is.
//!
//! Nobody scans the town: those who could see are the people at the place (`World::people_at`) and, for an act
//! out of doors, those passing in the district's street - at most `MAX_SEEN` and `MAX_PASSING` of them, chosen
//! from a random point in the list, each standing for the others like them when the odds are reckoned.
use super::instruments::{self, WATCHPOST};
use super::{court, units, Local, Trail};
use crate::codex::{Capability, Want};
use crate::public::PlaceEffect;
use crate::statute::*;
use crate::types::*;
use crate::{decide, scope};

/// At most this many of those at the place are asked whether they noticed.
pub(super) const MAX_SEEN: usize = 12;
/// At most this many of those passing in the district's street.
pub(super) const MAX_PASSING: usize = 6;
/// A place with more people than this is not searched through for a watchman unless the hourly count put one there.
const SCAN_ALL: usize = 96;
/// How a crowd hides an act from a watchman: he notices `CROWD / (CROWD + n)` as much among `n` people as alone
/// (but never less than 0.4 as much: he is looking for it).
const CROWD: f32 = 12.0;
/// How a crowd hides an act from everyone else: each notices `HIDE / (HIDE + n)` as much among `n` people as alone,
/// so that however many are there, the chance that any of them notices levels off (at about four in five out of
/// doors) - a crowd is where a cutpurse works.
const HIDE: f32 = 3.0;

/// Someone in a position to notice an act.
#[derive(Clone, Copy, Debug)]
pub(super) struct Eye {
    pub who: PersonId,
    /// The chance they notice it.
    pub p: f32,
    /// The squad (by index) they are on duty for, if they are.
    pub duty: Option<usize>,
    /// How many like them this one stands for, in reckoning odds (1 = only themselves).
    pub weight: f32,
}

/// Too young, asleep, locked up or away: not looking.
fn looking(w: &World, q: &Person) -> bool {
    if !q.present || q.jailed_until.is_some() || q.age_on(w.day()) < 10.0 { return false; }
    match q.activity {
        Activity::Sleep | Activity::Jailed => false,
        // A practice that is mostly rest is sleep by another name.
        Activity::Practice(id) => !w.codex.practices.get(id.ix()).is_some_and(|pr| pr.slots >= 12 && pr.yields.iter().any(|(wt, v)| *wt == Want::Rest && *v >= 30.0)),
        _ => true,
    }
}

/// How much more (or less) is noticed of whatever members of this household do or suffer: what they hold that
/// carries `Effect::Watch` (a charm that hides its wearer; a ward that shows up a thief).
fn held_watch(w: &World, h: HouseholdId) -> f32 {
    let Some(hh) = w.get_household(h) else { return 1.0 };
    w.enforce.cache.watch_goods.iter().filter(|(g, _)| hh.has(*g) >= 1.0).map(|(_, f)| *f).product::<f32>().clamp(0.05, 20.0)
}

/// How well a household guards what is its own: the safety practices it has kept up lately (read through the
/// Safety want of its head) and what it owns that keeps a house (the kit of such practices: a bar, a lock).
pub(super) fn guard(w: &World, victim: PersonId) -> f32 {
    let Some(v) = w.get_person(victim) else { return 1.0 };
    let h = v.household;
    let head = w.head_of(h).unwrap_or(victim);
    let kept = crate::life::want_now(w, head, Want::Safety) / 100.0;
    let hh = w.household(h);
    let locks = w.enforce.cache.safety_kit.iter().filter(|g| hh.has(**g) >= 1.0).count().min(2) as f32;
    (0.8 + 0.5 * kept + 0.2 * locks) * held_watch(w, h)
}

/// What the scene does to every pair of eyes: wards and works that make offences here visible
/// (`public::effect_at(.., Watch)`), the dark out of doors (less so where the town knows how to light and watch
/// its streets), what the offender and the victim carry, and an offender everybody knows.
pub(super) fn scene(w: &World, offender: PersonId, place: PlaceId, victim: Option<PersonId>) -> f32 {
    let mut m = crate::public::effect_at(w, place, PlaceEffect::Watch);
    if w.get_place(place).is_some_and(|p| p.outdoor) && w.is_night() { m *= (0.35 + 0.15 * w.codex.level(Capability::Watching) as f32).min(1.0); }
    if let Some(o) = w.get_person(offender) {
        m *= held_watch(w, o.household);
        m *= 1.0 + 0.2 * o.convictions.min(4) as f32;
    }
    if let Some(v) = victim { m *= guard(w, v); }
    m.max(0.0)
}

/// Those in a position to notice an act (see the module comment). `offset` is where in each list to begin asking
/// (the real chain throws a die for it; an estimate begins at the start). Enforcers on duty at the place are always
/// among them.
pub(super) fn eyes(w: &World, offender: PersonId, place: PlaceId, trail: Trail, victim: Option<PersonId>, offset: usize) -> Vec<Eye> {
    eyes_upto(w, offender, place, trail, victim, offset, MAX_SEEN, MAX_PASSING)
}

/// How likely someone passing in the street is to have marked a figure coming or going at a house nearby (not the
/// act, which was behind its doors: only that someone was about), before the crowd hides them.
const MARKED_NEAR: f32 = 0.25;

/// Those who may have seen the offender about the place when a wrong done there unseen comes to light later (a
/// house found robbed): at most `MAX_PASSING` of those passing in the district's street at the time, each with the
/// chance they marked whoever came and went - what the watch can learn by asking around. Not the offender's own
/// household, nor the watch on duty (who would have acted then).
pub(super) fn seen_near(w: &World, offender: PersonId, place: PlaceId, offset: usize) -> Vec<(PersonId, f32)> {
    let mut out = Vec::new();
    let (Some(pl), Some(o)) = (w.get_place(place), w.get_person(offender)) else { return out };
    let street = w.street_of(pl.jur);
    let by = w.people_at(street);
    let ns = by.len();
    if ns == 0 { return out; }
    let m = scene(w, offender, street, None);
    let d = HIDE / (HIDE + ns as f32);
    let start = offset % ns;
    let mut k = 0;
    while k < ns && out.len() < MAX_PASSING {
        let q = by[(start + k) % ns];
        k += 1;
        let Some(per) = w.get_person(q) else { continue };
        if q == offender || per.household == o.household || !looking(w, per) || units::duty_squad(w, q).is_some() { continue; }
        out.push((q, (MARKED_NEAR * d.max(0.3) * m).clamp(0.0, 0.9)));
    }
    out
}

/// A reckoning asks fewer of those about than the event itself does (the rest are counted by weight).
const RECKON_SEEN: usize = 5;
const RECKON_PASSING: usize = 3;

/// As `eyes`, asking at most `max_seen` of those here and `max_passing` of those passing.
#[allow(clippy::too_many_arguments)]
fn eyes_upto(w: &World, offender: PersonId, place: PlaceId, trail: Trail, victim: Option<PersonId>, offset: usize, max_seen: usize, max_passing: usize) -> Vec<Eye> {
    let mut out = Vec::with_capacity(max_seen + max_passing + 4);
    if trail == Trail::Paper || place.ix() >= w.places.len() { return out; }
    let m = scene(w, offender, place, victim);
    let pl = w.place(place);
    let here = w.people_at(place);
    let n = here.len();
    let enforcer_bonus = instruments::watching(w);
    // Watchmen on duty here: always asked.
    let scan = n <= SCAN_ALL || w.enforce.cover.get(place.ix()).is_some_and(|c| *c > 0);
    let mut duty: Vec<PersonId> = Vec::new();
    if scan {
        for &q in here {
            if q == offender { continue; }
            if let Some(si) = units::duty_squad(w, q) {
                if units::writ_at(w, &w.polity.squads[si], place) && duty.len() < 4 {
                    duty.push(q);
                    // A watchman is looking for it: little escapes one in a small crowd, more in a throng.
                    let base = if pl.outdoor && trail != Trail::Private { 0.85 } else { 0.9 };
                    let d = if trail == Trail::Private { 1.0 } else { (CROWD / (CROWD + n as f32)).max(0.4) };
                    out.push(Eye { who: q, p: (base * d * enforcer_bonus * m).clamp(0.0, 0.97), duty: Some(si), weight: 1.0 });
                }
            }
        }
    }
    // The victim, if they are here: it is happening to them.
    if let Some(v) = victim.filter(|v| *v != offender && here.contains(v) && !duty.contains(v)) {
        // Half the time a deft hand goes unfelt.
        if w.get_person(v).is_some_and(|q| looking(w, q)) { out.push(Eye { who: v, p: (0.5 * m).clamp(0.0, 0.97), duty: None, weight: 1.0 }); }
    }
    // Others here.
    let (base, dilute) = match trail {
        Trail::Private => (0.85, 1.0),
        _ => (if pl.outdoor { 0.5 } else { 0.65 }, HIDE / (HIDE + n as f32)),
    };
    let others = n.saturating_sub(1 + duty.len());
    let mut asked = 0usize;
    if n > 0 {
        let start = offset % n;
        let mut k = 0;
        while k < n && asked < max_seen {
            let q = here[(start + k) % n];
            k += 1;
            if q == offender || duty.contains(&q) || Some(q) == victim { continue; }
            let Some(per) = w.get_person(q) else { continue };
            if !looking(w, per) { continue; }
            out.push(Eye { who: q, p: (base * dilute * m).clamp(0.0, 0.97), duty: None, weight: 1.0 });
            asked += 1;
        }
    }
    if asked > 0 && others > asked {
        let wt = others as f32 / asked as f32;
        for e in out.iter_mut().filter(|e| e.duty.is_none() && Some(e.who) != victim) { e.weight = wt; }
    }
    // Passers-by in the district's street, for an act out of doors.
    if trail == Trail::Seen && pl.outdoor && pl.kind != PlaceKind::Street {
        let street = w.street_of(pl.jur);
        if street != place {
            let by = w.people_at(street);
            let ns = by.len();
            if ns > 0 {
                let d = HIDE / (HIDE + ns as f32);
                let start = offset.wrapping_mul(7) % ns;
                let first = out.len();
                let mut taken = 0usize;
                let mut k = 0;
                while k < ns && taken < max_passing {
                    let q = by[(start + k) % ns];
                    k += 1;
                    if q == offender { continue; }
                    let Some(per) = w.get_person(q) else { continue };
                    if !looking(w, per) { continue; }
                    let si = units::duty_squad(w, q).filter(|si| units::writ_at(w, &w.polity.squads[*si], place));
                    // A watchman walking the beat glances into every square he passes; a townsperson seldom.
                    let (base, dd) = if si.is_some() { (0.35 * enforcer_bonus, d.max(0.4)) } else { (0.12, d) };
                    out.push(Eye { who: q, p: (base * dd * m).clamp(0.0, 0.9), duty: si, weight: 1.0 });
                    taken += 1;
                }
                if taken > 0 && ns > taken + 1 {
                    let wt = (ns - 1) as f32 / taken as f32;
                    for e in out[first..].iter_mut().filter(|e| e.duty.is_none()) { e.weight = wt; }
                }
            }
        }
    }
    // Behind closed doors, the household learns of it at home.
    if trail == Trail::Private {
        if let Some(o) = w.get_person(offender) {
            for &q in w.household(o.household).members.iter().take(8) {
                if q == offender || here.contains(&q) { continue; }
                let Some(per) = w.get_person(q) else { continue };
                if !per.present || per.age_on(w.day()) < 10.0 { continue; }
                out.push(Eye { who: q, p: 0.25, duty: None, weight: 1.0 });
            }
        }
    }
    out
}

/// See `enforce::chance_seen`.
pub(super) fn chance_seen(w: &World, offender: PersonId, place: PlaceId, trail: Trail, victim: Option<PersonId>) -> f32 { chance_seen_but(w, offender, place, trail, victim, &[]) }
/// As `chance_seen`, not counting the eyes of these households (those party to the act).
pub(super) fn chance_seen_but(w: &World, offender: PersonId, place: PlaceId, trail: Trail, victim: Option<PersonId>, party: &[HouseholdId]) -> f32 {
    if offender.ix() >= w.persons.len() || place.ix() >= w.places.len() || trail == Trail::Paper { return 0.0; }
    let mut unseen = 1.0f32;
    for e in eyes_upto(w, offender, place, trail, victim, offender.ix(), RECKON_SEEN, RECKON_PASSING) {
        if party.contains(&w.person(e.who).household) { continue; }
        unseen *= (1.0 - e.p).powf(e.weight);
    }
    if trail == Trail::Seen && instruments::marked(w, place, WATCHPOST) { unseen *= 1.0 - instruments::post_notices(w) * scene(w, offender, place, victim).min(1.0); }
    (1.0 - unseen).clamp(0.0, 1.0)
}

// ------------------------------------------------------------ the estimate

/// The heaviest sanction the statute carries, as it would fall on this person: (cost in coins, fine).
pub(super) fn typical_sanction(w: &World, offender: PersonId, st: &Statute) -> (f32, f32) {
    let mut best = (0.0, 0.0);
    for c in &st.clauses {
        let s = match c { Clause::Conduct(c) => &c.sanction, Clause::Price(p) => &p.sanction, Clause::Plan(p) => &p.sanction, _ => continue };
        let fine = scope::person_num(w, &s.fine, offender, 0.0).max(0.0);
        let cost = decide::sanction_cost(w, offender, s, fine);
        if cost >= best.0 { best = (cost, fine); }
    }
    best
}

/// If the watch is told, how likely is it that one of them acts? The mean willingness of a few of those on the
/// payroll whose business this statute is here (a few, from a different place in the roll for each offender, so
/// that no one watchman stands for the whole watch).
fn reach(w: &World, offender: PersonId, sid: StatuteId, place: PlaceId, fine: f32, severity: f32) -> f32 {
    const ASK: usize = 4;
    let (mut sum, mut n) = (0.0, 0u32);
    let jur = w.jur_of_place(place);
    for si in units::squads_at(w, place) {
        if !units::covers(w, &w.polity.squads[si], sid) { continue; }
        let firm = w.polity.squads[si].firm;
        let Some(roll) = w.firms.get(firm.ix()).map(|f| &f.staff) else { continue };
        let len = roll.len();
        let start = if len == 0 { 0 } else { offender.ix().wrapping_mul(2654435761) % len };
        let mut asked = 0;
        for k in 0..len {
            if asked >= ASK { break; }
            let e = roll[(start + k) % len];
            if e == offender || !w.persons.get(e.ix()).is_some_and(|p| p.present && p.jailed_until.is_none() && p.works_for(firm)) { continue; }
            asked += 1;
            let p_sup = units::supervision(w, e, jur);
            sum += decide::enforce_propensity(w, e, offender, sid, units::incentive(w, si, e, fine), p_sup, units::dereliction_cost(w, si, e), severity);
            n += 1;
        }
    }
    if n == 0 { 0.0 } else { sum / n as f32 }
}

/// See `enforce::detection_chance`.
pub(super) fn detection_chance(w: &World, offender: PersonId, sid: StatuteId, place: PlaceId, trail: Trail, wronged: Option<(PersonId, f32)>) -> f32 {
    if offender.ix() >= w.persons.len() || place.ix() >= w.places.len() { return 0.0; }
    let Some(st) = w.statute(sid) else { return 0.0 };
    if !st.is_active() || st.jur.ix() >= w.polity.jurisdictions.len() { return 0.0; }
    let (severity, fine) = typical_sanction(w, offender, st);
    // Nobody to act on it: nothing follows, whoever sees.
    let told = reach(w, offender, sid, place, fine, severity);
    if told <= 0.0 { return 0.0; }
    let p_court = court::estimate(w, st.jur, offender, sid, severity);
    if p_court <= 0.0 { return 0.0; }
    let jur = w.jur_of_place(place);
    let mut miss = 1.0f32;
    if trail == Trail::Paper {
        let mut best = paper_chance(w, st.jur, None);
        for ci in 0..st.clauses.len() { if let Some(r) = register_of(w, sid, ci) { best = best.max(paper_chance(w, st.jur, Some(r))); } }
        let clerks = super::clerks_of(w, st.jur);
        let mut willing = 0.0;
        for &c in clerks.iter().take(6) { willing += decide::enforce_propensity(w, c, offender, sid, 0.0, clerk_supervision(w, c, st.jur), 4.0 * units::official_pay(w, c).max(0.5 * w.day_wage()), severity); }
        if !clerks.is_empty() { willing /= clerks.len().min(6) as f32; }
        miss *= 1.0 - best * willing * told;
    } else {
        let reward = instruments::informer_reward(w, place, fine);
        let mut silent = 1.0f32;
        for e in eyes_upto(w, offender, place, trail, None, offender.ix(), RECKON_SEEN, RECKON_PASSING) {
            match e.duty {
                Some(si) if units::covers(w, &w.polity.squads[si], sid) => {
                    let p_sup = units::supervision(w, e.who, jur);
                    let act = e.p * decide::enforce_propensity(w, e.who, offender, sid, units::incentive(w, si, e.who, fine), p_sup, units::dereliction_cost(w, si, e.who), severity);
                    miss *= (1.0 - act).powf(e.weight);
                }
                _ => {
                    let tell = e.p * decide::report_propensity(w, e.who, offender, sid, reward, severity);
                    silent *= (1.0 - tell).powf(e.weight);
                }
            }
            if silent < 0.001 && miss < 0.001 { break; }
        }
        if trail == Trail::Seen && instruments::marked(w, place, WATCHPOST) { silent *= 1.0 - instruments::post_notices(w) * scene(w, offender, place, None).min(1.0); }
        miss *= 1.0 - (1.0 - silent) * told;
        // The one wronged finds it out later and goes to the watch, who ask about: those who saw it (asked again)
        // and those who may have marked the offender about the place.
        if let Some((v, loss)) = wronged.filter(|(v, _)| *v != offender && v.ix() < w.persons.len()) {
            let goes = decide::report_propensity_unknown(w, v, sid, reward + loss.max(0.0), severity);
            if goes > 0.0 {
                let mut unnamed = silent;
                for (q, p) in seen_near(w, offender, place, offender.ix()) {
                    unnamed *= 1.0 - p * decide::report_propensity(w, q, offender, sid, reward + decide::regard(w, q, v) * loss.max(0.0), severity);
                }
                miss *= 1.0 - goes * (1.0 - unnamed) * told;
            }
        }
        // Searches of the home, for what is done behind its doors.
        if trail == Trail::Private {
            if let Some(home) = w.home_of(offender) {
                let hid = w.person(offender).household;
                for ins in &w.polity.instruments {
                    let InstrumentKind::Search { who, per_week } = &ins.def.kind else { continue };
                    if !instruments::in_force(w, ins) || !instruments::reaches(w, ins, home) { continue; }
                    if !w.household(hid).members.iter().take(8).any(|m| scope::person_bool(w, who, *m, true)) { continue; }
                    let nightly = (per_week / DAYS_PER_WEEK as f32).clamp(0.0, 1.0) * instruments::search_finds(w);
                    let found = 1.0 - (1.0 - nightly).powi(instruments::MEMORY_DAYS);
                    miss *= 1.0 - found * told;
                }
            }
        }
        // Checkpoints in this district, for goods carried away and for being where one may not be.
        if trail == Trail::Seen && w.enforce.cache.checked_districts.contains(&jur) {
            let exposed = st.clauses.iter().any(|c| matches!(c, Clause::Conduct(c) if instruments::carried(c.action) || matches!(c.action, Action::BeOutside | Action::Visit)));
            if exposed { miss *= 1.0 - 0.2 * told; }
        }
    }
    ((1.0 - miss) * p_court).clamp(0.0, 0.98)
}

// ------------------------------------------------------------ paper trails

/// The register in which a breach of this clause would show, if one were kept.
pub(super) fn register_of(w: &World, sid: StatuteId, clause: usize) -> Option<Register> {
    Some(match w.statute(sid)?.clauses.get(clause)? {
        Clause::Conduct(c) => match c.action {
            Action::HaveChild | Action::Marry | Action::Divorce => Register::Births,
            Action::OwnProperty | Action::Build => Register::Property,
            Action::Work | Action::Employ | Action::HoldJob | Action::PublicLabor => Register::Employment,
            Action::Buy | Action::Sell | Action::Produce => Register::Trade,
            Action::Lend | Action::Borrow => Register::Lending,
            Action::Let | Action::Lodge | Action::Dwell | Action::Immigrate | Action::Emigrate | Action::AttendSchool | Action::Attend | Action::Vote => Register::Residence,
            _ => return None,
        },
        Clause::Levy(l) => match l.base {
            LevyBase::Income | LevyBase::Wage | LevyBase::Profit | LevyBase::RentIncome | LevyBase::Interest => Register::Income,
            LevyBase::Wealth | LevyBase::LandValue | LevyBase::BuildingValue | LevyBase::Vacancy => Register::Property,
            LevyBase::Head | LevyBase::Toll => Register::Residence,
            LevyBase::Sale | LevyBase::Import | LevyBase::Export | LevyBase::Nuisance | LevyBase::FirmProfit => Register::Trade,
            LevyBase::Payroll => Register::Employment,
            LevyBase::Inheritance => Register::Births,
        },
        Clause::Price(p) => match p.target.trim().to_lowercase().as_str() { "wage" => Register::Employment, "rent" => Register::Property, "interest" => Register::Lending, _ => Register::Trade },
        Clause::Plan(_) => Register::Trade,
        Clause::Transfer(_) | Clause::Subsidy(_) => Register::Income,
        // Who was called to an examination and did not come.
        Clause::Assessment(_) => Register::Residence,
        _ => return None,
    })
}

/// Households living in a jurisdiction (and those under it), as of this morning.
fn residents(w: &World, jur: JurId) -> u32 {
    let l = &w.enforce.local;
    if l.is_empty() { return w.households.len() as u32; }
    let own = l.get(jur.ix()).map(|x| x.residents).unwrap_or(0);
    if own > 0 { own } else { w.households.len() as u32 }
}

/// See `enforce::paper_chance`. One clerk keeps the books of some sixty households well; a register of the matching
/// kind makes a hole in them far plainer; `Capability::Records` sharpens both.
pub(super) fn paper_chance(w: &World, jur: JurId, register: Option<Register>) -> f32 {
    if jur.ix() >= w.polity.jurisdictions.len() { return 0.0; }
    let clerks = super::clerks_of(w, jur).len() as f32;
    if clerks <= 0.0 { return 0.0; }
    let rec = 1.0 + 0.3 * w.codex.level(Capability::Records) as f32;
    let coverage = (clerks * 60.0 / residents(w, jur).max(60) as f32).min(3.0);
    let base = (0.15 * coverage * rec).min(0.6);
    let kept = register.is_some_and(|r| instruments::register_kept(w, jur, r));
    let reg = if kept { ((0.25 + 0.1 * coverage) * rec).min(0.85) } else { 0.0 };
    (1.0 - (1.0 - base) * (1.0 - reg)).min(0.95)
}

/// How closely a clerk's own work is looked over: the books are open to whoever holds office over them, and to
/// inspectors.
pub(super) fn clerk_supervision(w: &World, clerk: PersonId, jur: JurId) -> f32 { 1.0 - 0.85 * (1.0 - units::supervision(w, clerk, jur)) }

// ------------------------------------------------------------ disorder

/// The district's book, grown to fit.
pub(super) fn local_mut(w: &mut World, jur: JurId) -> Option<&mut Local> {
    let n = w.polity.jurisdictions.len();
    if w.enforce.local.len() < n { w.enforce.local.resize(n, Local::default()); }
    w.enforce.local.get_mut(jur.ix())
}

/// See `enforce::disorder_of`.
pub(super) fn disorder_of(w: &World, jur: JurId) -> f32 { w.enforce.local.get(jur.ix()).map(|l| 1.0 - (-8.0 * l.rate).exp()).unwrap_or(0.0) }

/// See `enforce::note_theft_at`.
pub(super) fn note_theft_at(w: &mut World, place: PlaceId, victim: Option<PersonId>, value: f32) {
    w.enforce.today.thefts += 1;
    let jur = w.jur_of_place(place);
    if let Some(l) = local_mut(w, jur) { l.thefts += 1; }
    if let Some(v) = victim.filter(|v| v.ix() < w.persons.len()) {
        w.person_mut(v).felt.victimized += value.max(0.0);
    }
}

/// Morning: count who lives where, and fold yesterday's offences and thefts into each district's rate (the parents
/// of districts take the mean of what lies under them). Walks the households once.
pub(super) fn morning(w: &mut World) {
    let n = w.polity.jurisdictions.len();
    if w.enforce.local.len() < n { w.enforce.local.resize(n, Local::default()); }
    let mut count = vec![0u32; n];
    for h in 0..w.households.len() {
        if w.households[h].members.is_empty() { continue; }
        // Those without a home live where they are.
        let Some(home) = w.home_place_of(HouseholdId(h as u32)).or_else(|| w.households[h].members.first().and_then(|m| w.get_person(*m)).map(|p| p.loc)) else { continue };
        for j in w.polity.chain(w.jur_of_place(home)) { if let Some(c) = count.get_mut(j.ix()) { *c += 1; } }
    }
    let mut events = vec![0u32; n];
    for (j, l) in w.enforce.local.iter().enumerate().take(n) {
        let e = l.noticed + l.thefts;
        for a in w.polity.chain(JurId(j as u32)) { if let Some(x) = events.get_mut(a.ix()) { *x += e; } }
    }
    for (j, l) in w.enforce.local.iter_mut().enumerate().take(n) {
        l.residents = count[j];
        let today = events[j] as f32 / count[j].max(1) as f32;
        l.rate = 0.85 * l.rate + 0.15 * today;
        l.offences = 0;
        l.noticed = 0;
        l.thefts = 0;
        l.punished = 0;
    }
}
