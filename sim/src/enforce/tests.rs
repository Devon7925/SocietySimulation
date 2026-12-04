//! Tests of the enforcement chain on the tiny world. The other modules are stubs here, so each test builds what it
//! needs by hand: a watch (an agency firm with a squad record), its staff, an active statute, and people standing
//! where the test wants them.
use super::*;
use crate::testkit::*;

#[test]
fn squads_and_instruments_are_kept_by_name() {
    let (mut w, t) = tiny_world();
    let def: UnitDef = serde_json::from_str(r#"{"name": "Night Watch", "staff": 2, "commander": "Sovereign"}"#).unwrap();
    let id = apply_unit(&mut w, TOWN, &def, t.agency, None);
    assert_eq!(apply_unit(&mut w, TOWN, &UnitDef { staff: 5, ..def.clone() }, t.agency, None), id);
    assert_eq!(w.polity.squads[id.ix()].def.staff, 5);
    assert_eq!(squad_of(&w, t.official), Some(id));
    assert_eq!(enforcers_of(&w, TOWN), w.firm(t.agency).staff.clone());
    assert!(force_of(&w, t.official) > force_of(&w, t.idle));
    assert!(direct(&mut w, "night watch", t.hall_place, 2.0) && !direct(&mut w, "no such", t.hall_place, 2.0));
    assert!(disband(&mut w, "Night Watch") && !disband(&mut w, "Night Watch"));
    assert!(enforcers_of(&w, TOWN).is_empty());
    let inst: InstrumentDef = serde_json::from_str(r#"{"kind": "registry", "of": "trade"}"#).unwrap();
    apply_instrument(&mut w, TOWN, &inst, None);
    apply_instrument(&mut w, TOWN, &inst, None);
    assert_eq!(w.polity.instruments.len(), 1);
    apply_instrument(&mut w, TOWN, &InstrumentDef { on: false, ..inst }, None);
    assert!(w.polity.instruments.is_empty());
}

#[test]
fn jail_holds_and_release_frees() {
    let (mut w, t) = tiny_world();
    jail(&mut w, t.idle, 2.0, TOWN);
    let until = w.person(t.idle).jailed_until.unwrap();
    assert_eq!(until, w.slot + 2 * SLOTS_PER_DAY);
    assert_eq!(w.person(t.idle).activity, Activity::Jailed);
    assert_eq!(w.person(t.idle).until, until);
    assert_eq!(w.person(t.idle).loc, t.watch_place);
    release(&mut w, t.idle, "pardoned");
    assert!(w.person(t.idle).jailed_until.is_none() && w.enforce.prisoners.is_empty());
    assert_eq!(w.person(t.idle).until, w.slot + 1);
    assert!(check(&w).is_empty(), "{:?}", check(&w));
}
