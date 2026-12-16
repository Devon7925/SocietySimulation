//! What a work is worth to whom, and what people pay toward it of their own accord.
//!
//! A work's worth to a household is what it averts and adds where they live and work, by their own reckoning:
//! for each hazard it blunts, how often the town reckons that hazard comes (`strike_rate`) times what a strike
//! would cost this household (`exposure`) times how much of that the work would spare them over whatever else
//! shields them; for pleasantness, what a nicer neighbourhood does for their home; for sickness passing less
//! readily, the sickness spared. To that they add, as far as they care for others (`decide::regard`: a little for
//! strangers, more for friends), what it does for the rest of those it reaches.
//!
//! What they pay follows from what one more coin of theirs buys. A work's upkeep is shared by everyone who pays
//! toward it, so a coin buys a household only its worth over the work's whole upkeep - which is little where many
//! share it. A household pays while that is more than a coin weighs with it (`decide::dearness`), and no more
//! than the work still lacks after what others (and any agency keeping it) put in. Besides, a household may feel
//! bound to pay its part - the upkeep shared as the work's good is shared - as far as its head cares for the
//! community, the more readily the more of the upkeep it sees others meeting. Nothing here says how much the town
//! as a whole should or will raise.
use super::*;
use crate::codex::{BuildingClass, HazardKind};

/// The standing works whose reach covers a place.
pub fn works_reaching(w: &World, place: PlaceId) -> Vec<BuildingId> {
    let Some(pos) = w.places.get(place.ix()).map(|p| p.pos) else { return Vec::new() };
    let infra: Vec<BuildingId> = infra(w);
    infra.into_iter().filter(|b| reaches(w, *b, pos)).collect()
}

fn infra(w: &World) -> Vec<BuildingId> {
    w.buildings.iter().filter(|b| b.standing && w.codex.building(b.kind).class == BuildingClass::Infra && !w.codex.building(b.kind).serves.is_empty()).map(|b| b.id).collect()
}

fn reaches(w: &World, b: BuildingId, pos: (i32, i32)) -> bool {
    let bd = &w.buildings[b.ix()];
    let t = w.codex.building(bd.kind);
    if t.reach == 0 { return true; }
    let at = w.places[bd.place.ix()].pos;
    let (dx, dy) = (at.0 - pos.0, at.1 - pos.1);
    dx * dx + dy * dy <= (t.reach as i32).pow(2)
}

/// What a work kept up is worth to a household itself a day, in coins (see the module comment). Bounded by the
/// work's effects and the household's engagements.
pub fn own_worth(w: &World, h: HouseholdId, b: BuildingId) -> f32 {
    let Some(bd) = w.buildings.get(b.ix()) else { return 0.0 };
    if !bd.standing || w.households.get(h.ix()).is_none_or(|x| x.members.is_empty()) { return 0.0; }
    let t = w.codex.building(bd.kind);
    let home = w.home_place_of(h).unwrap_or(w.map.heart);
    let home_pos = w.places[home.ix()].pos;
    let at_home = reaches(w, b, home_pos);
    // Where they work, for what strikes land and premises.
    let at_work = w.members(h).iter().flat_map(|m| w.persons[m.ix()].jobs.iter()).any(|j| w.firms.get(j.firm.ix()).and_then(|f| f.sites.first()).is_some_and(|s| reaches(w, *s, w.places[w.buildings[s.ix()].place.ix()].pos)));
    let mut v = 0.0;
    for e in &t.serves {
        match *e {
            Effect::Shield { hazard, factor } => {
                let Some(def) = w.codex.hazards.get(hazard.ix()) else { continue };
                let exposed = at_home || (def.kind == HazardKind::Blight && at_work);
                if !exposed { continue; }
                let other = without(w, b, home, hazard, factor) * hazards::own_shield(w, h, hazard);
                let spared = (other - other.min(factor)).max(0.0);
                v += strike_rate(w, hazard) * exposure(w, h, hazard) * spared;
            }
            Effect::Contagion { factor } if at_home && factor < 1.0 => {
                for (i, def) in w.codex.hazards.iter().enumerate() {
                    if def.kind != HazardKind::Sickness { continue; }
                    let hz = HazardId(i as u16);
                    v += strike_rate(w, hz) * exposure(w, h, hz) * (1.0 - factor) * shield_at(w, home, hz);
                }
            }
            Effect::Amenity { factor } if at_home => v += crate::housing::shelter_worth(w, h) * crate::housing::home_quality(w, h) * (factor - 1.0),
            Effect::Watch { factor } if at_home => {
                let sec = w.head_of(h).map(|p| w.persons[p.ix()].prefs[Pref::Security]).unwrap_or(0.5);
                v += crate::housing::shelter_worth(w, h) * 0.05 * sec * (factor - 1.0).max(0.0);
            }
            _ => {}
        }
    }
    v
}

/// The shield a place would have against a hazard without this work: what reaches it now (the cache), less this
/// work's own part where it is the best shield in reach. O(1).
fn without(w: &World, b: BuildingId, place: PlaceId, hazard: HazardId, factor: f32) -> f32 {
    let now = shield_at(w, place, hazard);
    let this = 1.0 - (1.0 - factor) * w.buildings[b.ix()].condition.clamp(0.0, 1.0);
    if reaches(w, b, w.places[place.ix()].pos) && this > 0.0 { (now / this).min(1.0) } else { now }
}

/// How much one coin of a household weighs with it, and how far it cares for a stranger's good, from its head.
fn weights(w: &World, h: HouseholdId) -> (f32, f32) {
    match w.head_of(h) {
        Some(p) => (crate::decide::dearness(w, p), 0.12 * w.persons[p.ix()].prefs[Pref::Community]),
        None => (4.0, 0.0),
    }
}

/// What the work does for others, as far as this household cares: strangers at its regard for strangers, its
/// adults' friends (whose homes it reaches) at its regard for them.
fn for_others(w: &World, h: HouseholdId, b: BuildingId, own: f32) -> f32 {
    let (_, stranger) = weights(w, h);
    let total = w.public.worth.iter().find(|(x, _, _)| *x == b).map(|(_, v, _)| *v).unwrap_or(0.0);
    let mut v = stranger * (total - own).max(0.0);
    let Some(head) = w.head_of(h) else { return v };
    let mut seen: Vec<HouseholdId> = vec![h];
    for f in w.persons[head.ix()].friends.iter().take(8) {
        let Some(p) = w.persons.get(f.id.ix()).filter(|p| p.present) else { continue };
        if seen.contains(&p.household) { continue; }
        seen.push(p.household);
        let r = crate::decide::regard(w, head, f.id);
        if r > stranger { v += (r - stranger) * own_worth(w, p.household, b); }
    }
    v
}

pub(super) fn worth_to(w: &World, h: HouseholdId, b: BuildingId) -> f32 {
    let own = own_worth(w, h, b);
    own + for_others(w, h, b, own)
}
