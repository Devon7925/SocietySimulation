//! What a roof is worth to a household, in its own coin: the yardsticks every housing decision is made with.
//!
//! A household weighs a place to live by what living there does for it - how good a place to rest it is, how
//! crowded it would be, how pleasant the neighbourhood (`public::effect_at(.., Amenity)`), how far from where its
//! members work - against what it costs, a coin weighing as `decide::dearness` says it does for them. Nothing
//! here is a rule about the market: each household reckons for itself.
use crate::decide;
use crate::public::{self, PlaceEffect};
use crate::types::*;

/// Share of what comes in a day that being well housed (rather than not at all) is worth to a household that
/// cares middling for comfort: those who care more for comfort value it more.
pub const SHELTER_SHARE: f32 = 0.5;

/// People sleeping under the roof a household sleeps under: its own members, and the hosts' and every guest's,
/// if it is a guest or a host. Bounded by the guests of one dwelling.
pub fn people_under(w: &World, h: HouseholdId) -> usize {
    let host = match w.households.get(h.ix()).map(|x| x.housing) { Some(Housing::Guest { host, .. }) => host, _ => h };
    let Some(hh) = w.households.get(host.ix()) else { return 0 };
    hh.members.len() + hh.home.guests.iter().filter_map(|g| w.households.get(g.ix())).map(|g| g.members.len()).sum::<usize>()
}

/// What being well housed is worth to a household a day, in coins: a share of what its adults' coin a day comes
/// to (`decide::daily_scale`), more for those who care for comfort. A home of quality 1 that is not crowded is
/// worth this much; worse homes less.
pub fn shelter_worth(w: &World, h: HouseholdId) -> f32 {
    let Some(hh) = w.households.get(h.ix()) else { return 0.0 };
    let day = w.day();
    let (mut income, mut comfort, mut n) = (0.0f32, 0.0f32, 0u32);
    for m in &hh.members {
        let p = &w.persons[m.ix()];
        if !p.present { continue; }
        comfort += p.prefs[Pref::Comfort];
        n += 1;
        if p.age_on(day) >= ADULT_AGE { income += decide::daily_scale(w, *m); }
    }
    if n == 0 { return 0.0; }
    let income = income.max(0.25 * w.day_wage());
    SHELTER_SHARE * income * (0.5 + comfort / n as f32)
}

/// How good a place to rest a unit would be for `people` sleeping in it: its quality, worn by the building's
/// condition, shared out as it is crowded, and as pleasant as the neighbourhood is; measured against the plain
/// house this world's households were founded in (1 = as good a roof as that, new).
pub fn quality_for(w: &World, unit: UnitId, people: usize) -> f32 {
    let Some(u) = w.units.get(unit.ix()) else { return 0.0 };
    let b = &w.buildings[u.building.ix()];
    if !b.standing { return 0.0; }
    let crowd = (people as f32 / 4.0).max(1.0);
    let amenity = public::effect_at(w, b.place, PlaceEffect::Amenity).clamp(0.3, 3.0);
    let plain = w.codex.buildings.get(w.codex.landmarks.house.ix()).map(|t| t.quality).filter(|q| *q > 0.0).unwrap_or(1.0);
    u.quality / plain * (0.4 + 0.6 * b.condition.clamp(0.0, 1.0)) / crowd.sqrt() * amenity
}

/// What the walk to work from a place would cost the household a day, in coins: each adult's engagements, there
/// and back, at the wage they earn there, on the days they work. Bounded by the household's engagements.
pub fn commute(w: &World, h: HouseholdId, place: PlaceId) -> f32 {
    let Some(hh) = w.households.get(h.ix()) else { return 0.0 };
    let mut cost = 0.0;
    for m in &hh.members {
        let p = &w.persons[m.ix()];
        if !p.present { continue; }
        for e in &p.jobs {
            let Some(site) = w.firms.get(e.firm.ix()).and_then(|f| f.sites.first()).and_then(|b| w.buildings.get(b.ix())) else { continue };
            let slots = w.travel_slots(place, site.place) as f32;
            let days = e.terms.hours_per_week() / ((e.terms.hours().1 as f32 / SLOTS_PER_HOUR as f32).max(0.25) * DAYS_PER_WEEK as f32);
            let wage = if e.wage > 0.0 { e.wage } else { w.stats.median_wage.max(w.codex.base_wage) };
            cost += 2.0 * slots / SLOTS_PER_HOUR as f32 * wage * days.clamp(0.0, 1.0);
        }
    }
    cost
}

/// How heavily a coin weighs with a household just now: its head's `decide::dearness` (1 with a cushion put by,
/// up to 4 with nothing).
pub fn dearness(w: &World, h: HouseholdId) -> f32 {
    match w.head_of(h) { Some(p) => decide::dearness(w, p), None => 4.0 }
}

/// What a way of being housed is worth to a household a day, net: what the roof does for them, less what it costs
/// them a day (as a coin weighs with them) and the walk to work from it. `people` is how many would sleep there,
/// them included. Rough sleeping (no unit) is worth nothing and costs nothing.
pub fn option_worth(w: &World, h: HouseholdId, unit: Option<UnitId>, people: usize, cost_per_day: f32) -> f32 {
    let Some(unit) = unit else { return 0.0 };
    let place = w.unit_place(unit);
    shelter_worth(w, h) * quality_for(w, unit, people) - cost_per_day.max(0.0) * dearness(w, h) - commute(w, h, place)
}

/// What living under another household's roof is worth against the same roof of one's own: there is no room
/// that is theirs, no say in the house, and the hosts' patience to mind.
pub const UNDER_ANOTHERS_ROOF: f32 = 0.6;
/// What each guest costs a host a day besides crowding (the house no longer its own), as a share of what its roof
/// is worth to it.
pub const GUEST_BOTHER: f32 = 0.08;

/// As `option_worth`, for staying as guests (or lodgers) under another's roof, paying `board` a day.
pub fn guest_worth(w: &World, h: HouseholdId, unit: UnitId, people: usize, board: f32) -> f32 {
    let place = w.unit_place(unit);
    shelter_worth(w, h) * quality_for(w, unit, people) * UNDER_ANOTHERS_ROOF - board.max(0.0) * dearness(w, h) - commute(w, h, place)
}

/// How many days of the future a household looks to when it weighs a cost now against coins a day later (a
/// purchase, a move, a building): from about a year for the impatient to six for the patient. Years here are short.
pub fn horizon_days(w: &World, h: HouseholdId) -> f32 {
    let patience = w.head_of(h).map(|p| w.person(p).prefs[Pref::Patience]).unwrap_or(0.5);
    DAYS_PER_YEAR as f32 * (1.0 + 5.0 * patience)
}

/// What coming and going costs: packing up and the bother of it, as days of what a roof is worth to them.
pub const MOVE_BOTHER_DAYS: f32 = 2.0;
