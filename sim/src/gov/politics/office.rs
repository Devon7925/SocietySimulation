//! What a seat is worth to a person, and whether they stand for it.
//!
//! Nobody is ambitious by nature. A seat is worth having for its pay against what the person usually earns (as
//! far as they care for wealth), for the standing it brings (as far as they care for esteem) and for what they
//! could do with it - the bill they would carry, by their own reading - less the bother of it (their taste for
//! leisure) and the danger of being in the crowd's sights (their aversion to risk). They stand when that, weighed
//! by how likely they are to win, is worth the trouble of a campaign.
use super::super::SeatRef;
use super::*;
use crate::polity::Actor;
use crate::statute::*;
use crate::{decide, forecast};

/// The most what a person could do with a seat adds to what it is worth to them.
pub const PLATFORM_CAP: f32 = 0.6;
/// How a platform's reading (wellbeing) is weighed against a seat's other worth.
const PLATFORM_WEIGHT: f32 = 4.0;
/// Full searches for a platform made in one day between everyone (each is a draft search; see `draft`).
pub const SEARCHES_A_DAY: u32 = 12;
/// Days a platform reckoned for someone is kept.
const PLATFORM_DAYS: i32 = 7;

/// What this module needs to know about a seat, office or body alike.
#[derive(Clone, Debug)]
pub struct SeatInfo {
    pub jur: JurId,
    pub name: String,
    pub salary: f32,
    pub powers: Vec<Power>,
    pub is_body: bool,
    /// Seats filled at once (1 for an office).
    pub seats: u32,
}

pub fn seat_info(w: &World, s: SeatRef) -> Option<SeatInfo> {
    match s {
        SeatRef::Office(id) => w.polity.offices.get(id.ix()).filter(|o| !o.abolished).map(|o| SeatInfo {
            jur: o.jur, name: o.def.name.clone(), salary: o.def.salary, powers: o.def.powers.clone(), is_body: false, seats: 1,
        }),
        SeatRef::Body(id) => w.polity.bodies.get(id.ix()).filter(|b| !b.abolished).map(|b| SeatInfo {
            jur: b.jur, name: b.def.name.clone(), salary: b.def.salary, powers: Vec::new(), is_body: true, seats: b.def.total_seats().max(1),
        }),
    }
}

/// Could the holder of this seat introduce ordinary bills, or constitutional ones, and where?
pub fn seat_legislates(w: &World, info: &SeatInfo) -> (bool, bool) {
    if info.powers.contains(&Power::Decree) { return (true, true); }
    let named = |p: &ProcedureDef| p.proposers.iter().any(|pr| match pr {
        Proposer::Office { name } => !info.is_body && name.eq_ignore_ascii_case(&info.name),
        Proposer::Body { name } => info.is_body && name.eq_ignore_ascii_case(&info.name),
        Proposer::Initiative { .. } => false,
    });
    let jurs = w.polity.chain(info.jur);
    let mine = |f: &dyn Fn(&crate::polity::Jurisdiction) -> bool| w.polity.jurisdictions.iter().filter(|j| !j.dissolved && (jurs.contains(&j.id) || w.polity.within(j.id, info.jur))).any(f);
    (mine(&|j| named(&j.procedure)), mine(&|j| named(&j.amend)))
}

/// What a seat is worth to a person before counting what they could do with it.
pub fn worth_base(w: &World, p: PersonId, info: &SeatInfo) -> f32 {
    let pr = &w.person(p).prefs;
    let pay = info.salary / decide::daily_scale(w, p) * (0.5 + pr[Pref::Wealth]);
    let prestige = if info.is_body { 0.35 } else { 0.5 } + 0.15 * info.powers.len() as f32;
    let bother = 0.1 + pr[Pref::Leisure] * if info.is_body { 0.35 } else { 0.5 };
    let exposed = info.powers.iter().any(|x| matches!(x, Power::Decree | Power::Command));
    let risk = (1.0 - pr[Pref::Risk]) * (0.1 + w.gov.unrest.share_yesterday * if exposed { 1.5 } else { 0.4 });
    pay + pr[Pref::Esteem] * prestige - bother - risk
}

/// The platform kept for this person and jurisdiction, if reckoned lately.
fn kept(w: &World, p: PersonId, jur: JurId) -> Option<&Platform> {
    let day = w.day();
    w.politics.platforms.iter().rev().find(|x| x.person == p && x.jur == jur && day - x.day < PLATFORM_DAYS)
}

pub fn office_worth(w: &World, p: PersonId, seat: SeatRef) -> f32 {
    let Some(info) = seat_info(w, seat) else { return 0.0 };
    if p.ix() >= w.persons.len() { return 0.0; }
    let (ordinary, constitutional) = seat_legislates(w, &info);
    let mut worth = worth_base(w, p, &info);
    if ordinary || constitutional {
        // What they would do with it, as last reckoned (`will_stand` reckons it, within a daily budget; a full
        // search here would make a walk over the eligible cost a search each).
        let v = kept(w, p, info.jur).map(|pl| pl.value).unwrap_or(0.0);
        worth += (PLATFORM_WEIGHT * v).clamp(0.0, PLATFORM_CAP);
    }
    worth
}

/// Reckon (or recall) what this person would carry in a seat of `jur`. Bounded by `SEARCHES_A_DAY` searches a day.
/// (Its forecast is commissioned only if they stand: `commission`.)
fn platform_for(w: &mut World, p: PersonId, info: &SeatInfo) -> f32 {
    let (ordinary, constitutional) = seat_legislates(w, info);
    if !ordinary && !constitutional { return 0.0; }
    if let Some(pl) = kept(w, p, info.jur) { return pl.value; }
    let day = w.day();
    if w.politics.searches.0 != day { w.politics.searches = (day, 0); }
    if w.politics.searches.1 >= SEARCHES_A_DAY { return 0.0; }
    w.politics.searches.1 += 1;
    let found = draft::platform(w, p, info.jur, ordinary, constitutional);
    let (proposal, value) = match found { Some((pr, v)) => (Some(pr), v), None => (None, 0.0) };
    w.politics.platforms.retain(|x| !(x.person == p && x.jur == info.jur) && day - x.day < 4 * PLATFORM_DAYS);
    w.politics.platforms.push(Platform { person: p, jur: info.jur, day, proposal, value, job: None });
    value
}

/// One who stands has their platform forecast for the voters to read on polling day (if it has none yet and the
/// day's forecasts are not all spent). Only the platforms of those who stand are ever read: forecasting those of
/// everyone who thought of standing spent the day's forecasts on futures nobody would weigh.
fn commission(w: &mut World, p: PersonId, jur: JurId) {
    let day = w.day();
    let Some(i) = w.politics.platforms.iter().rposition(|x| x.person == p && x.jur == jur && day - x.day < PLATFORM_DAYS) else { return };
    let pl = &w.politics.platforms[i];
    if pl.job.is_some() { return; }
    let Some(change) = pl.proposal.as_ref().map(draft::change_of) else { return };
    let due = (day as u32 + 1) * SLOTS_PER_DAY;
    let job = forecast::try_request(w, change, due);
    w.politics.platforms[i].job = job;
}

/// How many stand behind a person: their household's other adults, their friends, and, if they belong to one,
/// a share of their party.
fn following(w: &World, p: PersonId) -> f32 {
    let per = w.person(p);
    let house = w.adults_of(per.household).len().saturating_sub(1) as f32;
    let friends = per.friends.iter().filter(|f| f.affinity > 0.3).count() as f32;
    let party = per.civic.party.and_then(|x| w.polity.party(x)).map(|x| 0.5 * x.members.len().saturating_sub(1) as f32).unwrap_or(0.0);
    1.0 + house + friends + party
}

/// The chance, as they reckon it, that they would win: seats against an expected field, by how many stand
/// behind them against what most have; one who holds the seat now is better known.
fn chance_of_winning(w: &World, p: PersonId, info: &SeatInfo, seat: SeatRef) -> f32 {
    let seats = info.seats as f32;
    let field = seats + 3.0;
    let mut support = following(w, p) / 4.0;
    let sitting = match seat { SeatRef::Office(o) => w.polity.office(o).holder == Some(Actor::Person(p)), SeatRef::Body(b) => w.polity.body(b).has_member(Actor::Person(p)) };
    if sitting { support *= 1.6; }
    (seats / field * support.sqrt()).clamp(0.02, 0.95)
}

pub fn will_stand(w: &mut World, p: PersonId, seat: SeatRef) -> bool {
    let Some(info) = seat_info(w, seat) else { return false };
    let Some(per) = w.persons.get(p.ix()) else { return false };
    if !per.present || per.jailed_until.is_some() || !w.is_adult(p) { return false; }
    // The person the player lives as stands only on the player's word.
    if w.polity.player.possessing == Some(p) {
        return w.polity.player.overrides.stand.iter().find(|(n, _)| n.eq_ignore_ascii_case(&info.name)).map(|(_, v)| *v).unwrap_or(false);
    }
    let pr = per.prefs;
    let campaign = 0.03 + 0.05 * pr[Pref::Leisure] + 0.03 * (1.0 - pr[Pref::Risk]);
    let base = worth_base(w, p, &info);
    if base + PLATFORM_CAP <= 0.0 { return false; }
    let odds = chance_of_winning(w, p, &info, seat);
    if odds * (base + PLATFORM_CAP) <= campaign { return false; }
    let worth = base + (PLATFORM_WEIGHT * platform_for(w, p, &info)).clamp(0.0, PLATFORM_CAP);
    let stands = odds * worth > campaign;
    if stands {
        w.politics.tally.stood += 1;
        if seat_legislates(w, &info) != (false, false) { commission(w, p, info.jur); }
    }
    stands
}
