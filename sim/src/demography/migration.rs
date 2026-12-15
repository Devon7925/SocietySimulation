//! Arriving from elsewhere. Strangers come when the town looks better from outside than the life they have; nobody
//! living leaves the world (death is the only way out of it). Every coin that crosses the gates goes through
//! `World::mint` at `Door::Gate`.
use crate::types::*;

/// How people fare, on the whole, in an ordinary town elsewhere: the bar this town is set against from outside.
const OUTSIDE_WELLBEING: f32 = 0.0;
/// A share of vacant dwellings (of households) at which newcomers count on finding a roof.
const ROOM_TO_SPARE: f32 = 0.03;
/// Unemployment ordinary anywhere.
const ORDINARY_IDLE: f32 = 0.08;

/// See `demography::town_appeal`: the going wage against the founding wage, whether there is work, whether there
/// are homes to be had, and how the people there fare against an ordinary town.
pub(super) fn town_appeal(w: &World) -> f32 {
    let s = &w.stats;
    let base = w.codex.base_wage.max(0.01);
    let wage = if s.median_wage > 0.0 { (s.median_wage / base - 1.0).clamp(-1.0, 1.0) } else { 0.0 };
    let work = -2.0 * (s.unemployment - ORDINARY_IDLE).max(0.0);
    let room = (s.vacant_dwellings as f32 / (ROOM_TO_SPARE * s.households.max(1) as f32)).min(1.0);
    let homes = 0.4 * room - 0.3;
    let fare = s.mean_wellbeing.clamp(-1.0, 1.0) - OUTSIDE_WELLBEING;
    wage + work + homes + fare
}
