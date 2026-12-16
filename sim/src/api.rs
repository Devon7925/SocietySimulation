//! The JSON command interface used by the browser (through wasm) and by tests.
//!
//! One entry point: [`call_json`] takes `{"cmd": "...", ...}` and returns
//! `{"ok": true, ...}` or `{"ok": false, "error": "..."}`. The world lives in
//! a thread-local, so a page (or a worker, or a test) drives exactly one town.
//! Never panics on bad input: every id from outside is checked.
//!
//! Commands
//! --------
//! Making and keeping a world:
//!  * `new {seed, population?, settings?, gen?, settle?}` - generate this seed's codex, found the town on it
//!    (`worldgen::generate`), optionally let it live `settle` days under its charter; replies as `static`.
//!  * `save` -> `{save: "<json>"}`; `load {save}` -> as `static`.
//!  * `static` - what does not change from slot to slot: the codex, the map (tiles, parcels, buildings with
//!    type, rect, storeys and style), places, districts, the legend of activity codes.
//!  * `codex` - the codex alone (after a discovery the client asks again).
//!
//! Running it:
//!  * `step {slots?, view?, follow?}` - advance, then reply as `frame`.
//!  * `frame {view: [x, y, w, h]?, follow?}` - the clock, headline stats, and the people in the viewport as one
//!    flat array, eight numbers a person: id, place, activity code, flags, from, to, depart, arrive (the last
//!    four are a walk in progress: places and slots; -1 when not walking). Flags: 1 protesting, 2 rebelling,
//!    4 jailed, 8 child, 16 elder, 32 enforcer, 64 female. Without `view`, nobody is listed.
//!
//! Looking closer (each a panel's worth, on demand):
//!  * `roster {offset?, limit?}`, `person {id}`, `household {id}`, `place {id}`, `parcel {id}` / `parcel {x, y}`,
//!    `firm {id}`, `market`, `government`, `statutes`, `history`, `chronicle {since?}`, `names {ids}`, `brief`, `manual`.
//!
//! Law and government:
//!  * `validate {statute}`, `propose {statute, text?}`, `repeal {id}`, `assent {bill, approve}`, `appoint`,
//!    `confer`, `direct {unit, place, days}`, `possess {id?}`, `possess_random`, `override {overrides}`,
//!    `opinions {id, refresh?}`, `settings {set?}`.
//!
//! Forecasts (jobs: see `forecast.rs`):
//!  * `forecast {statute, due_in?}` -> `{job, due}`; `forecast_result {job}` -> `{ready, summary?, spread?}`.
//!  * For a host that computes jobs on other threads: `forecast_host {on}`, `forecast_pending` ->
//!    `{jobs: [[id, as_of]...]}`, `forecast_compute {job}` (run on a copy of the world) -> `{forecast}`,
//!    `forecast_deliver {job, forecast}`.
//!
//! Commands whose module is still a skeleton reply truthfully with what there is (no errors in a draft, an empty
//! market): the shapes are what the client can build against.
use crate::forecast::{self, Change, JobId};
use crate::polity::*;
use crate::statute::*;
use crate::types::*;
use crate::{engine, gov, law, life, stats, worldgen};
use serde_json::{json, Value};
use std::cell::RefCell;

thread_local! {
    static WORLD: RefCell<Option<World>> = const { RefCell::new(None) };
}

fn actor_name(w: &World, a: Option<Actor>) -> String {
    match a { None => "vacant".into(), Some(Actor::Player) => "You".into(), Some(Actor::Person(p)) => w.persons.get(p.ix()).map(|p| p.full_name()).unwrap_or_else(|| "?".into()) }
}
fn actor_json(w: &World, a: Option<Actor>) -> Value {
    match a { None => Value::Null, Some(Actor::Player) => json!({"player": true, "name": "You"}), Some(Actor::Person(p)) => json!({"person": p.0, "name": actor_name(w, a)}) }
}
fn jur_name(w: &World, j: JurId) -> String { w.polity.jur_name(j).to_string() }
fn place_name(w: &World, p: PlaceId) -> String { w.places.get(p.ix()).map(|p| p.name.clone()).unwrap_or_default() }
fn person_name(w: &World, p: PersonId) -> String { w.persons.get(p.ix()).map(|p| p.full_name()).unwrap_or_default() }
fn owner_json(w: &World, o: Owner) -> Value {
    let (kind, id) = match o { Owner::None => ("none", None), Owner::Household(h) => ("household", Some(h.0)), Owner::Firm(f) => ("firm", Some(f.0)), Owner::State(j) => ("state", Some(j.0)) };
    json!({"kind": kind, "id": id, "name": w.owner_name(o)})
}
fn rect_json(r: Rect) -> Value { json!([r.x, r.y, r.w, r.h]) }
fn person_ref(w: &World, p: PersonId) -> Value { json!({"id": p.0, "name": person_name(w, p)}) }
fn party_name(w: &World, p: PersonId) -> Option<String> { w.persons.get(p.ix()).and_then(|x| x.civic.party).and_then(|x| w.polity.party(x)).map(|x| x.name.clone()) }
/// The parties: who leads them, who is in them, what the law makes of them, the seats they hold, the platform they run on.
fn parties_view(w: &World) -> Vec<Value> {
    let pl = &w.polity;
    let law = gov::party_law(w);
    pl.parties.iter().filter(|p| !p.dissolved).map(|p| {
        let seats: Vec<Value> = pl.bodies.iter().filter(|b| !b.abolished).filter_map(|b| { let n = b.seats.iter().filter(|s| s.party == Some(p.id)).count(); (n > 0).then(|| json!({"body": b.def.name, "seats": n, "of": b.seats.len()})) }).collect();
        let author = p.order.iter().copied().find(|m| w.politics.platforms.iter().any(|x| x.person == *m && x.proposal.is_some()));
        let platform = author.and_then(|a| w.politics.platforms.iter().rev().find(|x| x.person == a).and_then(|x| x.proposal.as_ref()).map(|pr| json!({"by": person_ref(w, a), "title": pr.statute.title})));
        json!({"id": p.id.0, "name": p.name, "leader": p.leader.map(|x| person_ref(w, x)), "members": p.members.len(), "founded_day": p.founded_day,
            "list": p.order.iter().take(12).map(|m| person_ref(w, *m)).collect::<Vec<_>>(), "member_ids": p.members.iter().map(|m| m.0).collect::<Vec<_>>(),
            "registered": gov::party_registered(w, &law, p.id), "by_law": p.created_by.is_some(), "charter": p.charter, "seats": seats, "platform": platform})
    }).collect()
}
fn good_name(w: &World, g: GoodId) -> &str { w.codex.goods.get(g.ix()).map(|g| g.name.as_str()).unwrap_or("?") }

fn static_view(w: &World) -> Value {
    json!({
        "town": w.town_name, "seed": w.seed,
        "codex": codex_view(w),
        "map": {"w": w.map.w, "h": w.map.h, "height": w.map.height, "ground": w.map.ground, "road": w.map.road, "centre": [w.map.centre.0, w.map.centre.1], "heart": w.map.heart.0,
            "gates": w.map.gates.iter().map(|g| g.0).collect::<Vec<_>>()},
        "parcels": w.parcels.iter().map(|p| json!({"id": p.id.0, "rect": rect_json(p.rect), "district": p.jur.0, "door": [p.door.0, p.door.1], "building": p.building.map(|b| b.0)})).collect::<Vec<_>>(),
        "buildings": w.buildings.iter().filter(|b| b.standing).map(|b| json!({"id": b.id.0, "type": b.kind.0, "parcel": b.parcel.0, "place": b.place.0, "name": b.name, "rect": rect_json(b.rect), "storeys": b.storeys,
            "style": w.codex.buildings.get(b.kind.ix()).map(|t| t.style), "class": w.codex.buildings.get(b.kind.ix()).map(|t| t.class.name())})).collect::<Vec<_>>(),
        "places": w.places.iter().map(|p| json!({"id": p.id.0, "kind": p.kind.name(), "name": p.name, "pos": [p.pos.0, p.pos.1], "rect": rect_json(p.rect), "district": p.jur.0, "public": p.public, "outdoor": p.outdoor})).collect::<Vec<_>>(),
        "districts": w.polity.jurisdictions.iter().filter(|j| !j.dissolved).map(|j| json!({"id": j.id.0, "name": j.name, "parent": j.parent.map(|p| p.0), "lowest": w.polity.is_leaf(j.id)})).collect::<Vec<_>>(),
        "activities": ACTIVITY_NAMES, "prefs": ALL_PREFS.iter().map(|p| p.name()).collect::<Vec<_>>(), "wants": ALL_WANTS.iter().map(|x| x.name()).collect::<Vec<_>>(),
        "slots_per_day": SLOTS_PER_DAY, "days_per_week": DAYS_PER_WEEK, "days_per_year": DAYS_PER_YEAR,
    })
}

/// The people at the places a viewport shows, as one flat array (see the module comment). Walks the places, and
/// the people at those in view: never all the people.
fn people_in(w: &World, view: Rect) -> Vec<i64> {
    let day = w.day();
    let mut out = Vec::new();
    let mut push = |p: &Person| {
        let age = p.age_on(day);
        let mut flags = 0;
        if p.civic.protesting { flags |= 1; }
        if p.civic.rebelling { flags |= 2; }
        if p.jailed_until.is_some() { flags |= 4; }
        if age < ADULT_AGE { flags |= 8; }
        if age >= ELDER_AGE { flags |= 16; }
        if crate::enforce::squad_of(w, p.id).is_some() { flags |= 32; }
        if p.sex == Sex::Female { flags |= 64; }
        // At a practice: which one, above the flag bits (practice id + 1), so the map can colour by what it is for.
        if let Activity::Practice(x) = p.activity { flags |= (x.0 as i64 + 1) << 8; }
        let (from, to, dep, arr) = match p.travel { Some(t) => (t.from.0 as i64, t.to.0 as i64, t.depart as i64, t.arrive as i64), None => (-1, -1, 0, 0) };
        out.extend([p.id.0 as i64, p.loc.0 as i64, p.activity.code() as i64, flags, from, to, dep, arr]);
    };
    let seen = |place: PlaceId| w.places.get(place.ix()).is_some_and(|pl| view.contains(pl.pos.0, pl.pos.1) || view.overlaps(&pl.rect));
    for pl in &w.places {
        if pl.kind == PlaceKind::Street {
            // Walkers are at a street: show those setting out from or bound for somewhere in view; anyone else there
            // (working a bare plot of the quarter) where the street itself is in view.
            for p in w.people_at(pl.id) {
                let per = &w.persons[p.ix()];
                if match per.travel { Some(t) => seen(t.from) || seen(t.to), None => seen(pl.id) } { push(per); }
            }
        } else if view.contains(pl.pos.0, pl.pos.1) || view.overlaps(&pl.rect) {
            for p in w.people_at(pl.id) { push(&w.persons[p.ix()]); }
        }
    }
    out
}

fn frame(w: &World, c: &Value) -> Value {
    let s = &w.stats;
    let view = c.get("view").and_then(|v| v.as_array()).filter(|a| a.len() == 4).map(|a| { let n = |i: usize| a[i].as_i64().unwrap_or(0) as i32; Rect::new(n(0), n(1), n(2), n(3)) });
    // `bin`: the people go into the flat buffer of 32-bit numbers (`bin_ptr` / `bin_len`) instead of the JSON.
    let bin = c.get("bin").and_then(|x| x.as_bool()).unwrap_or(false);
    if bin { BIN.with(|b| { let mut b = b.borrow_mut(); b.clear(); if let Some(v) = view { b.extend(people_in(w, v).into_iter().map(|x| x as i32)); } }); }
    let mut out = json!({
        "slot": w.slot, "day": w.day(), "hour": w.hour(), "weekday": w.weekday(), "weekday_name": w.weekday_name(), "season": w.season().0, "rest_day": w.is_rest_day(), "town": w.town_name,
        "people": if bin { Vec::new() } else { view.map(|v| people_in(w, v)).unwrap_or_default() },
        "stats": {"population": s.population, "wellbeing": s.mean_wellbeing, "trust": s.trust, "treasury": w.purse(Owner::State(w.polity.town)), "median_wage": s.median_wage, "unemployment": s.unemployment,
            "cost_of_living": s.cost_of_living, "rough": s.housing.rough, "protesters": s.protesters},
        "bills_open": w.polity.bills.iter().filter(|b| !matches!(b.state, BillState::Passed | BillState::Failed { .. })).count(),
        "forecasts_pending": forecast::pending(w).len(),
        "possessing": w.polity.player.possessing.map(|p| p.0),
        "in_office": w.polity.holds_any(Actor::Player),
        "chronicle_len": w.chronicle.len(),
        "last_chronicle_slot": w.chronicle.last().map(|c| c.slot).unwrap_or(0),
        "techs_known": s.techs_known,
        "player_out": !w.polity.holds_any(Actor::Player) && w.polity.player.possessing.is_none(),
        "unrest": w.gov.unrest.out_now, "uprising": w.gov.unrest.uprising.is_some(), "elections": w.gov.elections.len(),
    });
    if let Some(p) = pid(c, "follow").and_then(|f| w.persons.get(f.ix())) {
        let wants: Vec<f32> = ALL_WANTS.iter().map(|x| life::want_now(w, p.id, *x)).collect();
        out["follow"] = json!({"id": p.id.0, "present": p.present, "alive": p.alive, "doing": p.doing, "thought": p.thought, "activity": p.activity, "wants": wants, "wellbeing": p.wellbeing.total,
            "place": p.loc.0, "place_name": place_name(w, p.loc), "travel": p.travel, "money": w.households[p.household.ix()].money,
            "name": p.full_name(), "activity_code": p.activity.code(), "until": p.until});
    }
    out
}

fn roster(w: &World, c: &Value) -> Value {
    let day = w.day();
    let offset = c.get("offset").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
    let limit = c.get("limit").and_then(|x| x.as_u64()).unwrap_or(200).min(2000) as usize;
    let rows: Vec<Value> = w.persons.iter().filter(|p| p.present).skip(offset).take(limit).map(|p| {
        let h = &w.households[p.household.ix()];
        let job = p.main_job().map(|e| w.codex.role_of(e.skill)).unwrap_or(if p.age_on(day) < ADULT_AGE { "child" } else { "none" });
        json!({"id": p.id.0, "name": p.full_name(), "age": p.age_on(day).floor(), "sex": p.sex, "job": job, "engagements": p.jobs.len(), "household": h.id.0,
            "district": w.home_jur_of(h.id).map(|j| jur_name(w, j)).unwrap_or_default(), "housing": h.housing.name(), "tenure": tenure_label(w, h), "wellbeing": p.wellbeing.total, "trust": p.trust, "wealth": h.wealth,
            "office": w.polity.offices_of(Actor::Person(p.id)).first().map(|o| w.polity.office(*o).def.name.clone()), "party": party_name(w, p.id)})
    }).collect();
    json!({"people": rows, "offset": offset, "total": w.stats.population})
}

fn household_json(w: &World, h: &Household) -> Value {
    let stock: Vec<Value> = h.stock.iter().enumerate().filter(|(_, q)| **q > 0.0).map(|(g, q)| json!({"good": g, "name": good_name(w, GoodId(g as u16)), "quantity": q})).collect();
    let home = w.home_unit_of(h.id).map(|u| { let unit = &w.units[u.ix()]; json!({"unit": u.0, "building": unit.building.0, "place": w.unit_place(u).0, "name": place_name(w, w.unit_place(u)), "tenure": unit.tenure, "quality": unit.quality,
        "district": jur_name(w, w.jur_of_place(w.unit_place(u)))}) });
    json!({"id": h.id.0, "name": h.name, "tenure": tenure_label(w, h), "money": h.money, "deposits": h.deposited(), "wealth": h.wealth, "rank": h.wealth_rank, "housing": h.housing, "home": home, "stock": stock,
        "parcels": h.holdings.parcels.iter().map(|p| p.0).collect::<Vec<_>>(), "buildings": h.holdings.buildings.iter().map(|b| b.0).collect::<Vec<_>>(), "firms": h.firms.iter().map(|f| f.0).collect::<Vec<_>>(),
        "guests": h.home.guests.iter().map(|g| g.0).collect::<Vec<_>>(),
        "members": w.members(h.id).iter().map(|m| json!({"id": m.0, "name": person_name(w, *m), "age": w.age(*m).floor()})).collect::<Vec<_>>()})
}

fn person_view(w: &World, id: PersonId) -> Result<Value, String> {
    let p = w.persons.get(id.ix()).ok_or("no such person")?;
    let h = &w.households[p.household.ix()];
    let day = w.day();
    let rel = |o: Option<PersonId>| o.and_then(|x| w.persons.get(x.ix())).map(|x| json!({"id": x.id.0, "name": x.full_name(), "alive": x.alive}));
    let prefs: serde_json::Map<String, Value> = ALL_PREFS.iter().map(|k| (k.name().to_string(), json!(p.prefs[*k]))).collect();
    let parts: serde_json::Map<String, Value> = ALL_PREFS.iter().take(N_PARTS).enumerate().map(|(i, k)| (k.name().to_string(), json!(p.wellbeing.parts[i]))).collect();
    let wants: serde_json::Map<String, Value> = ALL_WANTS.iter().map(|x| (x.name().to_string(), json!(life::want_now(w, id, *x)))).collect();
    let mut friends: Vec<&Friend> = p.friends.iter().filter(|f| w.persons.get(f.id.ix()).is_some_and(|x| x.present)).collect();
    friends.sort_by(|a, b| b.affinity.partial_cmp(&a.affinity).unwrap_or(std::cmp::Ordering::Equal));
    let opinions: Vec<Value> = p.opinions.iter().filter_map(|(sid, v)| {
        let title = w.statute(*sid).map(|s| (s.title.clone(), s.is_active())).or_else(|| w.polity.bills.iter().find(|b| b.statute.id == *sid).map(|b| (b.statute.title.clone(), false)))?;
        Some(json!({"statute": sid.0, "title": title.0, "active": title.1, "opinion": v}))
    }).collect();
    let jobs: Vec<Value> = p.jobs.iter().map(|e| json!({"firm": e.firm.0, "firm_name": w.firms.get(e.firm.ix()).map(|f| f.name.as_str()), "craft": w.codex.skills.get(e.skill.ix()).map(|s| s.name.as_str()), "role": w.codex.role_of(e.skill),
        "wage": e.wage, "terms": e.terms, "hours_per_week": e.terms.hours_per_week(), "since": e.since, "owner": e.owner})).collect();
    Ok(json!({
        "id": p.id.0, "name": p.full_name(), "first_name": p.name, "sex": p.sex, "age": p.age_on(day), "alive": p.alive, "present": p.present, "is_child": p.age_on(day) < ADULT_AGE,
        "doing": p.doing, "thought": p.thought, "activity": p.activity, "until": p.until, "place": {"id": p.loc.0, "name": place_name(w, p.loc)}, "travel": p.travel,
        "jobs": jobs, "skills": p.skills.iter().map(|(s, v)| json!({"craft": w.codex.skills.get(s.ix()).map(|d| d.name.as_str()), "mastery": v})).collect::<Vec<_>>(),
        "household": household_json(w, h), "wants": wants, "doses": p.doses, "taste": p.taste, "education": p.education, "prefs": prefs,
        "wellbeing": {"total": p.wellbeing.total, "own": p.wellbeing.own, "parts": parts}, "trust": p.trust, "income": p.income, "convictions": p.convictions, "jailed_until": p.jailed_until,
        "sterile": p.sterile, "immigrant": p.immigrant, "spouse": rel(p.spouse), "mother": rel(p.mother), "father": rel(p.father),
        "children": p.children.iter().filter_map(|c| w.persons.get(c.ix())).map(|c| json!({"id": c.id.0, "name": c.full_name(), "alive": c.alive, "age": c.age_on(day).floor()})).collect::<Vec<_>>(),
        "friends": friends.iter().take(8).map(|f| json!({"id": f.id.0, "name": person_name(w, f.id), "affinity": f.affinity})).collect::<Vec<_>>(),
        "scores": p.scores.iter().filter_map(|(i, v, d)| w.assessment_names.get(*i as usize).map(|n| json!({"assessment": n, "score": v, "day": d}))).collect::<Vec<_>>(),
        "statuses": w.status_names.iter().enumerate().filter(|(i, _)| p.has_status(*i)).map(|(_, n)| n.clone()).collect::<Vec<_>>(),
        "offices": w.polity.offices_of(Actor::Person(id)).iter().map(|o| w.polity.office(*o).def.name.clone()).collect::<Vec<_>>(),
        "bodies": w.polity.bodies_of(Actor::Person(id)).iter().map(|b| w.polity.body(*b).def.name.clone()).collect::<Vec<_>>(),
        "party": p.civic.party.and_then(|x| w.polity.party(x)).map(|x| x.name.clone()),
        "opinions": opinions, "protesting": p.civic.protesting, "rebelling": p.civic.rebelling,
        "diary": p.diary.iter().rev().take(80).collect::<Vec<_>>(),
        "tenure": tenure_label(w, h), "until_slot": p.until, "slot": w.slot, "weekday": w.weekday(),
        "today": p.diary.iter().filter(|e| e.slot / SLOTS_PER_DAY == w.slot / SLOTS_PER_DAY).collect::<Vec<_>>(),
        "schedule": p.jobs.iter().map(|e| { let (from, slots) = e.terms.hours(); json!({"firm": e.firm.0, "from": from, "slots": slots, "today": e.terms.works_on(day),
            "kind": match e.terms { crate::firm::Terms::Standing { .. } => "standing", crate::firm::Terms::Seasonal { .. } => "seasonal", crate::firm::Terms::Casual { .. } => "casual" }}) }).collect::<Vec<_>>(),
        "gigs": w.gigs.iter().filter(|g| g.taker == Some(id)).map(|g| json!({"id": g.id, "place": g.place.0, "place_name": place_name(w, g.place), "day": g.day, "from": g.from, "slots": g.slots, "pay": g.pay,
            "craft": w.codex.skills.get(g.skill.ix()).map(|s| s.name.as_str())})).collect::<Vec<_>>(),
    }))
}

fn firm_json(w: &World, f: &Firm) -> Value {
    let goods = |v: &[(GoodId, f32)]| v.iter().map(|(g, q)| json!({"good": g.0, "name": good_name(w, *g), "value": q})).collect::<Vec<_>>();
    json!({
        "id": f.id.0, "name": f.name, "kind": f.kind.name(), "jurisdiction": f.kind.jur().map(|j| jur_name(w, j)), "open": f.open, "founded_day": f.founded_day,
        "owners": f.shares.iter().map(|(o, s)| json!({"owner": owner_json(w, *o), "share": s})).collect::<Vec<_>>(),
        "manager": f.manager.map(|m| person_ref(w, m)), "staff": f.staff.iter().map(|m| person_ref(w, *m)).collect::<Vec<_>>(),
        "sites": f.sites.iter().filter_map(|b| w.buildings.get(b.ix())).map(|b| json!({"building": b.id.0, "place": b.place.0, "name": b.name})).collect::<Vec<_>>(),
        "lines": f.lines.iter().map(|l| json!({"recipe": l.recipe.0, "name": w.codex.recipes.get(l.recipe.ix()).map(|r| r.name.as_str()), "site": l.site.0, "stations": l.stations})).collect::<Vec<_>>(),
        "cash": f.cash, "stock": f.stock.iter().enumerate().filter(|(_, q)| **q > 0.0).map(|(g, q)| json!({"good": g, "name": good_name(w, GoodId(g as u16)), "quantity": q})).collect::<Vec<_>>(),
        "prices": goods(&f.price), "sold_yesterday": goods(&f.sold_yesterday),
        "wages": f.wage.iter().map(|(s, v)| json!({"craft": w.codex.skills.get(s.ix()).map(|d| d.name.as_str()), "wage": v})).collect::<Vec<_>>(),
        "wanted": f.wanted.iter().map(|(s, n)| json!({"craft": w.codex.skills.get(s.ix()).map(|d| d.name.as_str()), "hands": n})).collect::<Vec<_>>(),
        "yesterday": f.yesterday, "avg_profit": f.avg_profit, "bank": f.bank.as_ref().map(|b| json!({"owed": b.owed(), "depositors": b.deposits.len(), "pays": b.pays, "charges": b.charges})),
        "mandate": w.polity.agency_of(f.id).map(|a| &a.def),
    })
}

fn building_json(w: &World, b: &Building) -> Value {
    let t = w.codex.buildings.get(b.kind.ix());
    json!({"id": b.id.0, "type": b.kind.0, "type_name": t.map(|t| t.name.as_str()), "class": t.map(|t| t.class.name()), "name": b.name, "parcel": b.parcel.0, "place": b.place.0, "storeys": b.storeys,
        "condition": b.condition, "value": b.value, "built_day": b.built_day, "owner": owner_json(w, b.owner), "firms": b.firms.iter().filter_map(|f| w.firms.get(f.ix())).map(|f| json!({"id": f.id.0, "name": f.name})).collect::<Vec<_>>(),
        "units": b.units.iter().map(|u| { let x = &w.units[u.ix()]; json!({"id": u.0, "kind": x.kind.name(), "tenure": x.tenure, "ask": x.ask, "quality": x.quality, "occupant": crate::housing::occupant(w, *u).map(|h| h.0)}) }).collect::<Vec<_>>()})
}

fn parcel_view(w: &World, id: ParcelId) -> Result<Value, String> {
    let p = w.parcels.get(id.ix()).ok_or("no such parcel")?;
    Ok(json!({"id": p.id.0, "rect": rect_json(p.rect), "district": jur_name(w, p.jur), "owner": owner_json(w, p.owner), "land_value": p.land_value, "for_sale": p.ext.ask, "zone": p.zone,
        "resources": p.resources.iter().map(|d| json!({"resource": d.res.0, "name": w.codex.resources.get(d.res.ix()).map(|r| r.name.as_str()), "amount": d.amount, "cap": d.cap})).collect::<Vec<_>>(),
        "building": p.building.and_then(|b| w.buildings.get(b.ix())).map(|b| building_json(w, b))}))
}

fn place_view(w: &World, id: PlaceId) -> Result<Value, String> {
    let p = w.places.get(id.ix()).ok_or("no such place")?;
    let present: Vec<Value> = w.people_at(id).iter().take(200).map(|m| json!({"id": m.0, "name": person_name(w, *m), "doing": w.persons[m.ix()].doing, "activity": w.persons[m.ix()].activity.code()})).collect();
    Ok(json!({"id": p.id.0, "kind": p.kind.name(), "name": p.name, "district": jur_name(w, p.jur), "public": p.public, "outdoor": p.outdoor, "count": w.people_at(id).len(), "present": present,
        "building": w.place_building(id).and_then(|b| w.buildings.get(b.ix())).map(|b| building_json(w, b))}))
}

/// Each good's market as measured: price, units sold, concentration, and who sells it at what.
fn market_view(w: &World) -> Value {
    let s = &w.stats;
    let rows: Vec<Value> = w.codex.goods.iter().map(|g| {
        let sellers: Vec<Value> = w.firms.iter().filter(|f| f.open).filter_map(|f| f.price_of(g.id).map(|p| json!({"firm": f.id.0, "name": f.name, "price": p, "sold": f.sold_yesterday_of(g.id)}))).collect();
        json!({"good": g.id.0, "name": g.name, "class": g.class.name(), "price": s.price.get(g.id.ix()), "sold": s.sold.get(g.id.ix()), "concentration": s.concentration.get(g.id.ix()), "sellers": sellers})
    }).collect();
    json!({"goods": rows, "wages": w.codex.skills.iter().map(|k| json!({"craft": k.name, "wage": s.wage.get(k.id.ix())})).collect::<Vec<_>>(), "traders_in": crate::economy::traders_in(w), "gigs": w.gigs.len()})
}

/// A voting method in a few words.
fn method_words(m: &crate::statute::VoteMethod) -> String {
    match m {
        crate::statute::VoteMethod::Proportional { formula, threshold, open, .. } => {
            let f = serde_json::to_value(formula).ok().and_then(|v| v.as_str().map(|x| x.replace('_', " "))).unwrap_or_default();
            format!("{} list vote{}{}", if f.is_empty() { "a" } else { f.as_str() }, if *threshold > 0.0 { format!(", {:.0}% of the vote to win a seat", threshold * 100.0) } else { String::new() }, if *open { ", open lists" } else { "" })
        }
        other => serde_json::to_value(other).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default(),
    }
}
fn describe_selection(s: &Selection) -> String {
    match s {
        Selection::Fixed => "held until removed".into(),
        Selection::Election { method, franchise, weight, .. } => format!("elected ({}) by those for whom `{franchise}`{}", method_words(method), if weight == "1" { String::new() } else { format!(", ballots weighted by `{weight}`") }),
        Selection::Lottery { pool } => format!("drawn by lot from those for whom `{pool}`"),
        Selection::Heredity => "inherited by the holder's eldest child".into(),
        Selection::Appointment { appointer, consent } => match consent { Some((body, share)) => format!("appointed by {appointer} with the consent of {:.0}% of the {body}", share * 100.0), None => format!("appointed by {appointer}") },
        Selection::Merit { score } => format!("goes to whoever scores highest on `{score}`"),
        Selection::Cooptation => "chosen by the sitting members".into(),
        Selection::Auction => "sold to the highest bidder".into(),
        Selection::Force => "held by whoever commands the most force".into(),
        Selection::Indirect { college: College::Body { name } } => format!("chosen by the members of the {name}"),
        Selection::Investiture { body, majority, fallback, .. } => format!("invested by the {body} after the parties form a coalition ({} majority; failing that, {})", match majority { Majority::Absolute => "absolute", Majority::Simple => "simple", Majority::Negative => "negative" }, match fallback { Fallback::Caretaker => "a caretaker", Fallback::Dissolve => "a fresh election", Fallback::Plurality => "the most ayes" }),
        Selection::Indirect { college: College::Districts { electors, winner_take_all, .. } } => format!("chosen by electors of the districts (`{electors}` each{})", if *winner_take_all { ", all to each district's winner" } else { "" }),
    }
}
fn describe_step(s: &Step) -> String {
    match s {
        Step::Assent { office } => format!("the {office} must assent"),
        Step::Body { name, threshold } => format!("the {name} votes; passes with more than {:.0}%", threshold * 100.0),
        Step::Chamber { name, threshold, blocs, overrides } => format!("the {name} votes; passes with more than {:.0}%{}{}", threshold * 100.0,
            if blocs.is_empty() { String::new() } else { format!(" overall and among the voting members of each of {}", blocs.iter().map(|e| format!("`{e}`")).collect::<Vec<_>>().join(", ")) },
            if overrides.is_empty() { String::new() } else { format!("; a rejection is overruled by {}", overrides.iter().map(|(b, s)| format!("{:.0}% of the {b}", s * 100.0)).collect::<Vec<_>>().join(" then ")) }),
        Step::Referendum { franchise, threshold, turnout, weight } => format!("a vote of everyone for whom `{franchise}`; passes with more than {:.0}%{}{}", threshold * 100.0, if *turnout > 0.0 { format!(" if at least {:.0}% turn out", turnout * 100.0) } else { String::new() }, if weight == "1" { String::new() } else { format!(", ballots weighted by `{weight}`") }),
        Step::Districts { share, by, .. } => format!("{:.0}% of the districts must agree, each by {}", share * 100.0, match by { Ratify::Body { name } => format!("its {name}"), Ratify::Referendum => "a vote of its people".into() }),
    }
}
fn describe_procedure(p: &ProcedureDef) -> Vec<String> {
    let mut out = Vec::new();
    if p.proposers.is_empty() { out.push("Nobody here may propose laws; this place is governed from above.".to_string()); return out; }
    let who: Vec<String> = p.proposers.iter().map(|x| match x {
        Proposer::Office { name } => format!("the {name}"),
        Proposer::Body { name } => format!("any member of the {name}"),
        Proposer::Initiative { franchise, signatures } => format!("anyone for whom `{franchise}` with signatures from {:.0}% of them", signatures * 100.0),
    }).collect();
    out.push(format!("May propose: {}.", who.join("; ")));
    for (i, s) in p.steps.iter().enumerate() { out.push(format!("Step {}: {}.", i + 1, describe_step(s))); }
    if let Some(v) = &p.veto {
        let over = v.required();
        out.push(if over.is_empty() { format!("The {} may veto.", v.office) } else { format!("The {} may veto; overridden by {}.", v.office, over.iter().map(|(b, s)| format!("{:.0}% of the {b}", s * 100.0)).collect::<Vec<_>>().join(" and ")) });
    }
    out
}

fn bill_json(w: &World, b: &Bill) -> Value {
    json!({
        "id": b.id.0, "kind": b.kind, "title": b.statute.title, "summary": b.statute.summary, "statute": b.statute.id.0, "target": b.target.map(|t| t.0),
        "sponsor": actor_json(w, Some(b.sponsor)), "jurisdiction": jur_name(w, b.jur), "constitutional": b.constitutional, "step": b.step, "state": b.state,
        "introduced_day": b.introduced_day, "history": b.history, "forecast": b.forecast, "lines": law::describe(w, &b.statute),
        "awaiting_you": matches!(&b.state, BillState::Assent { office, .. } if w.polity.offices.get(office.ix()).is_some_and(|o| o.holder == Some(w.polity.player_actor()))),
        "you_may_vote": w.polity.player.possessing.map(|p| gov::may_vote(w, p, b.id)).unwrap_or(false),
    })
}

fn government_view(w: &World) -> Value {
    let pl = &w.polity;
    let player = pl.player_actor();
    json!({
        "jurisdictions": pl.jurisdictions.iter().filter(|j| !j.dissolved).map(|j| json!({
            "id": j.id.0, "name": j.name, "parent": j.parent.map(|p| p.0), "treasury": j.treasury, "court": j.court,
            "procedure": describe_procedure(&j.procedure), "amend": describe_procedure(&j.amend),
            "by_matter": j.by_matter.iter().map(|p| json!({ "matters": p.matters, "constitutional": p.constitutional, "lines": describe_procedure(p) })).collect::<Vec<_>>(), "has_legislature": !j.procedure.proposers.is_empty(),
            "you_may_propose": gov::can_propose(w, player, j.id, false), "you_may_amend": gov::can_propose(w, player, j.id, true),
            "you_may_decree": pl.has_power(player, j.id, Power::Decree),
        })).collect::<Vec<_>>(),
        "offices": pl.offices.iter().filter(|o| !o.abolished).map(|o| json!({
            "id": o.id.0, "name": o.def.name, "jurisdiction": jur_name(w, o.jur), "holder": actor_json(w, o.holder), "powers": o.def.powers, "selection": describe_selection(&o.def.selection),
            "term_days": o.def.term_days, "term_limit": o.def.term_limit, "term_ends": o.term_ends, "salary": o.def.salary, "since_day": o.since_day, "eligibility": o.def.eligibility,
            "removal": o.def.removal.iter().map(describe_step).collect::<Vec<_>>(), "may_dissolve": o.def.may_dissolve,
        })).collect::<Vec<_>>(),
        "bodies": pl.bodies.iter().filter(|b| !b.abolished).map(|b| json!({
            "id": b.id.0, "name": b.def.name, "jurisdiction": jur_name(w, b.jur), "seats": b.def.total_seats(), "term_days": b.def.term_days, "term_ends": b.term_ends, "salary": b.def.salary,
            "groups": b.def.seat_groups().iter().map(|g| json!({"name": g.name, "seats": g.seats, "selection": describe_selection(&g.selection), "constituency": g.constituency, "compensatory": g.compensatory, "classes": g.classes})).collect::<Vec<_>>(),
            "members": b.seats.iter().map(|s| json!({"member": actor_json(w, Some(s.member)), "group": s.group, "district": s.district.map(|d| jur_name(w, d)), "party": s.party.and_then(|p| pl.party(p)).map(|p| p.name.clone()), "term_ends": s.term_ends})).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "parties": parties_view(w),
        "party_law": gov::party_law(w),
        "coalitions": w.gov.coalitions.iter().map(|c| json!({"office": pl.office(c.office).def.name, "body": pl.body(c.body).def.name, "head": person_ref(w, c.head), "caretaker": c.caretaker,
            "blocs": c.blocs.iter().map(|b| gov::coalition::bloc_name(w, *b)).collect::<Vec<_>>(), "seats": c.seats, "of": c.of, "formed_day": c.formed_day,
            "posts": c.posts.iter().map(|(o, b)| json!({"office": pl.office(*o).def.name, "bloc": gov::coalition::bloc_name(w, *b), "holder": actor_json(w, pl.office(*o).holder)})).collect::<Vec<_>>(),
            "programme": c.programme.iter().map(|(s, v)| json!({"statute": s.0, "title": w.statute(*s).map(|x| x.title.clone()).unwrap_or_default(), "view": v})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "formations": w.gov.formations.iter().map(|f| json!({"office": pl.office(f.office).def.name, "body": pl.body(f.body).def.name, "attempt": f.attempt, "next_day": f.next_day,
            "tried": f.tried.iter().map(|b| gov::coalition::bloc_name(w, *b)).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "units": pl.squads.iter().filter(|u| !u.disbanded).map(|u| json!({"id": u.id.0, "name": u.def.name, "jurisdiction": jur_name(w, u.jur), "def": u.def, "firm": u.firm.0,
            "staff": w.firms.get(u.firm.ix()).map(|f| f.staff.iter().map(|m| person_ref(w, *m)).collect::<Vec<_>>()).unwrap_or_default()})).collect::<Vec<_>>(),
        "agencies": pl.agencies.iter().filter(|a| !a.dissolved).map(|a| json!({"name": a.def.name, "jurisdiction": jur_name(w, a.jur), "firm": a.firm.0, "def": a.def,
            "staff": w.firms.get(a.firm.ix()).map(|f| f.staff.len()).unwrap_or(0), "till": w.purse(Owner::Firm(a.firm)),
            "policy": w.public.policies.iter().find(|p| p.firm == a.firm).map(|p| json!({"rate": p.rate, "issued": p.issued, "withdrawn": p.withdrawn, "levels": p.levels,
                "decisions": p.decisions.iter().map(|(d, seen, gap, rate, moved)| json!({"day": d, "seen": seen, "gap": gap, "rate": rate, "coin": moved})).collect::<Vec<_>>()}))})).collect::<Vec<_>>(),
        "instruments": pl.instruments.iter().map(|i| json!({"jurisdiction": jur_name(w, i.jur), "def": i.def})).collect::<Vec<_>>(),
        "bills": pl.bills.iter().rev().take(40).map(|b| bill_json(w, b)).collect::<Vec<_>>(),
        "player": {"possessing": pl.player.possessing.map(|p| person_ref(w, p)), "deposed": pl.player.deposed, "offices": pl.offices_of(Actor::Player).iter().map(|o| pl.office(*o).def.name.clone()).collect::<Vec<_>>(), "overrides": pl.player.overrides},
        "appointments": pending_view(w),
        "statuses": w.status_names, "assessments": w.assessment_names,
        "capabilities": crate::codex::ALL_CAPABILITIES.iter().map(|c| json!({"name": c.name(), "level": w.codex.level(*c)})).collect::<Vec<_>>(),
        "research": {"projects": w.research.projects, "available": crate::research::available(w).iter().map(|t| { let d = w.codex.tech(*t); json!({"tech": t.0, "name": d.name, "field": d.field.0, "guess": d.guess, "progress": d.progress, "shown": crate::research::shown_grants(w, *t)}) }).collect::<Vec<_>>()},
        "hazards": crate::public::strikes(w),
        "settings": w.settings,
        "elections": elections_view(w),
        "unrest": unrest_view(w),
        "politics": w.chronicle.iter().rev().filter(|e| e.kind == "politics").take(40).collect::<Vec<_>>(),
    })
}

/// Decisions waiting on the player: seats and statuses that are theirs to confer.
fn pending_view(w: &World) -> Value {
    let seats: Vec<Value> = gov::pending_appointments(w).iter().map(|a| {
        let (kind, id, name) = match a.seat {
            gov::SeatRef::Office(o) => ("office", o.0, w.polity.offices.get(o.ix()).map(|x| x.def.name.clone()).unwrap_or_default()),
            gov::SeatRef::Body(b) => ("body", b.0, w.polity.bodies.get(b.ix()).map(|x| x.def.name.clone()).unwrap_or_default()),
        };
        json!({"what": "seat", "kind": kind, "id": id, "name": name, "by": a.by, "since_day": a.since_day})
    }).collect();
    let statuses: Vec<Value> = law::pending_appointments(w).iter().map(|a| json!({"what": "status", "statute": a.statute.0, "clause": a.clause, "status": a.status, "office": a.office, "vacancies": a.vacancies, "title": w.statute(a.statute).map(|s| s.title.clone())})).collect();
    json!({"seats": seats, "statuses": statuses})
}

fn statute_json(w: &World, s: &Statute) -> Value {
    json!({"id": s.id.0, "title": s.title, "summary": s.summary, "text": s.text, "status": s.status, "jurisdiction": jur_name(w, s.jur), "enacted_day": s.enacted_day, "repealed_day": s.repealed_day,
        "passed_by": s.passed_by, "sponsor": actor_json(w, s.sponsor), "stats": s.stats, "lines": law::describe(w, s), "unmodeled": s.unmodeled, "notes": s.notes, "clauses": s.clauses, "struck": s.struck})
}

fn history_view(w: &World) -> Value {
    let h = &w.history;
    let col = |f: &dyn Fn(&Stats) -> f32| -> Vec<f32> { h.iter().map(f).collect() };
    json!({
        "day": h.iter().map(|s| s.day).collect::<Vec<_>>(),
        "population": col(&|s| s.population as f32), "wellbeing": col(&|s| s.mean_wellbeing), "trust": col(&|s| s.trust), "median_wage": col(&|s| s.median_wage), "median_wealth": col(&|s| s.median_wealth),
        "median_rent": col(&|s| s.median_rent), "cost_of_living": col(&|s| s.cost_of_living), "unemployment": col(&|s| s.unemployment), "hours_week": col(&|s| s.hours_week), "gini": col(&|s| s.gini),
        "treasury": col(&|s| s.treasury), "revenue": col(&|s| s.revenue), "spending": col(&|s| s.spending), "offences": col(&|s| s.offences as f32), "punished": col(&|s| s.punished as f32),
        "bribes": col(&|s| s.bribes as f32), "protesters": col(&|s| s.protesters as f32), "money_supply": col(&|s| s.money_supply), "deposits": col(&|s| s.deposits), "lent": col(&|s| s.lent),
        "rough": col(&|s| s.housing.rough as f32), "leased": col(&|s| s.housing.leased as f32), "owned": col(&|s| s.housing.owned as f32), "guests": col(&|s| s.housing.guest as f32), "firms": col(&|s| s.firms as f32),
        "goods": w.codex.goods.iter().map(|g| json!({"good": g.id.0, "name": g.name, "price": h.iter().map(|s| s.price.get(g.id.ix()).copied().unwrap_or(0.0)).collect::<Vec<_>>(),
            "concentration": h.iter().map(|s| s.concentration.get(g.id.ix()).copied().unwrap_or(0.0)).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "prefs": ALL_PREFS.iter().map(|p| json!({"name": p.name(), "mean": h.iter().map(|s| s.pref_mean[*p as usize]).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "wants": ALL_WANTS.iter().map(|x| json!({"name": x.name(), "mean": h.iter().map(|s| s.want_mean[*x as usize]).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "now": w.stats,
    })
}

/// The snapshot of the town handed to the drafting model with each request (with `manual`, which is the grammar
/// and this world's glossary). Sized for a town of thousands: institutions, laws and aggregates, not a census.
fn brief(w: &World) -> String {
    let mut o = String::new();
    let s = &w.stats;
    let coin = if w.codex.culture.coin.is_empty() { "coins" } else { w.codex.culture.coin.as_str() };
    o += &format!("Town: {} - day {} ({}), year {}, season {}. Population {} ({} adults) in {} households. Money is counted in {coin}.\n", w.town_name, w.day() + 1, w.weekday_name(), w.year() + 1,
        w.season_def().map(|d| d.name.as_str()).unwrap_or("-"), s.population, s.adults, s.households);
    o += &format!("Money: median wage {:.2} an hour, median income {:.1} a day, median household wealth {:.0}, cost of living {:.1} a day, median rent {:.2} a day. Without work: {:.0}% of working-age adults. Housing: {} households own, {} lease, {} are guests, {} lodge by the night, {} sleep rough.\n",
        s.median_wage, s.median_income, s.median_wealth, s.cost_of_living, s.median_rent, s.unemployment * 100.0, s.housing.owned, s.housing.leased, s.housing.guest, s.housing.nightly, s.housing.rough);
    o += "\nPrices (what a unit lately sold for; share of sales by the largest sellers as concentration 0-1):\n";
    for g in &w.codex.goods { o += &format!("- {} ({}): {:.2}, concentration {:.2}\n", g.name, g.gloss, s.price.get(g.id.ix()).copied().unwrap_or(0.0), s.concentration.get(g.id.ix()).copied().unwrap_or(0.0)); }
    o += "\nJurisdictions:\n";
    for j in w.polity.jurisdictions.iter().filter(|j| !j.dissolved) {
        o += &format!("- \"{}\"{} treasury {:.0}. {}\n", j.name, j.parent.map(|p| format!(" (district of {})", jur_name(w, p))).unwrap_or_else(|| " (the town)".into()), j.treasury, describe_procedure(&j.procedure).join(" "));
    }
    o += "\nOffices:\n";
    for of in w.polity.offices.iter().filter(|o| !o.abolished) {
        o += &format!("- \"{}\" in {}: held by {}; powers {:?}; {}; term {} days; salary {:.1} a day.\n", of.def.name, jur_name(w, of.jur), actor_name(w, of.holder), of.def.powers, describe_selection(&of.def.selection), of.def.term_days, of.def.salary);
    }
    if w.polity.bodies.iter().any(|b| !b.abolished) { o += "\nBodies:\n"; }
    for b in w.polity.bodies.iter().filter(|b| !b.abolished) { o += &format!("- \"{}\" in {}: {} seats, {} filled.\n", b.def.name, jur_name(w, b.jur), b.def.total_seats(), b.seats.len()); }
    if w.polity.agencies.iter().any(|a| !a.dissolved) { o += "\nAgencies:\n"; }
    for a in w.polity.agencies.iter().filter(|a| !a.dissolved) {
        o += &format!("- \"{}\" in {}: {} staff of {} wanted, budget {:.1} a day, head \"{}\".\n", a.def.name, jur_name(w, a.jur), w.firms.get(a.firm.ix()).map(|f| f.staff.len()).unwrap_or(0), a.def.staff, a.def.budget, a.def.head);
    }
    if !w.status_names.is_empty() { o += &format!("\nLegal statuses in use: {}.\n", w.status_names.join(", ")); }
    o += "\nStatutes in force (id, title, what it does):\n";
    for st in w.statutes.iter().filter(|s| s.is_active()) {
        o += &format!("- {} \"{}\" [{}]: {}\n", st.id.0, st.title, jur_name(w, st.jur), if st.summary.is_empty() { law::describe(w, st).join(" ") } else { st.summary.clone() });
    }
    o
}

// ------------------------------------------------------------ the client's views (v2)

/// The codex as the town knows it. The true cost of a tech is nobody's to know (`research`), so it is left out;
/// of an undiscovered tech only the grants `research::shown_grants` makes plain are sent, its gloss is rewritten
/// from those alone, and the recipes, practices and building types that only its hidden grants would bring are
/// sent as bare placeholders (`{"id", "hidden": true}`) so that ids still index the lists.
pub fn codex_view(w: &World) -> Value {
    use crate::codex::TechGrant;
    let c = &w.codex;
    let mut v = serde_json::to_value(c).unwrap_or(Value::Null);
    let known = |t: TechId| c.known.get(t.ix()).copied().unwrap_or(false);
    let mut hidden_recipe = vec![false; c.recipes.len()];
    let mut hidden_practice = vec![false; c.practices.len()];
    let mut hidden_building = vec![false; c.buildings.len()];
    let mark = |g: &TechGrant, to: bool, r: &mut Vec<bool>, p: &mut Vec<bool>, b: &mut Vec<bool>| match g {
        TechGrant::Recipe { recipe } => { if let Some(x) = r.get_mut(recipe.ix()) { *x = to; } }
        TechGrant::Practice { practice } => { if let Some(x) = p.get_mut(practice.ix()) { *x = to; } }
        TechGrant::Building { building } => { if let Some(x) = b.get_mut(building.ix()) { *x = to; } }
        _ => {}
    };
    let shown: Vec<Vec<TechGrant>> = c.techs.iter().map(|t| crate::research::shown_grants(w, t.id)).collect();
    let mut techs: Vec<Value> = Vec::with_capacity(c.techs.len());
    for (t, shown) in c.techs.iter().zip(&shown) {
        if !known(t.id) { for g in t.grants.iter().filter(|g| !shown.contains(g)) { mark(g, true, &mut hidden_recipe, &mut hidden_practice, &mut hidden_building); } }
        let gloss = if known(t.id) { t.gloss.clone() } else { shown_gloss(w, t.field, shown) };
        techs.push(json!({"id": t.id.0, "name": t.name, "gloss": gloss, "field": t.field.0, "requires": t.requires, "guess": t.guess, "progress": t.progress,
            "grants": shown, "materials": t.materials, "known": known(t.id), "available": !known(t.id) && t.requires.iter().all(|r| known(*r))}));
    }
    // A thing a shown grant brings is plain even if another, hidden, grant would bring it too.
    for (t, shown) in c.techs.iter().zip(&shown) { if !known(t.id) { for g in shown { mark(g, false, &mut hidden_recipe, &mut hidden_practice, &mut hidden_building); } } }
    let blank = |list: &mut Value, hide: &[bool]| {
        if let Some(a) = list.as_array_mut() {
            for (i, x) in a.iter_mut().enumerate() { if hide.get(i).copied().unwrap_or(false) { *x = json!({"id": i, "hidden": true, "name": "", "gloss": ""}); } }
        }
    };
    if let Some(o) = v.as_object_mut() {
        o.insert("techs".into(), Value::Array(techs));
        if let Some(x) = o.get_mut("recipes") { blank(x, &hidden_recipe); }
        if let Some(x) = o.get_mut("practices") { blank(x, &hidden_practice); }
        if let Some(x) = o.get_mut("buildings") { blank(x, &hidden_building); }
        o.insert("redacted".into(), Value::Bool(true));
    }
    v
}

/// What the town can say of an undiscovered tech: its plain grants in a few words, and that there may be more.
fn shown_gloss(w: &World, field: crate::codex::FieldId, shown: &[crate::codex::TechGrant]) -> String {
    use crate::codex::TechGrant;
    let c = &w.codex;
    let rn = |r: crate::codex::RecipeId| c.recipes.get(r.ix()).map(|x| x.name.clone()).unwrap_or_default();
    let mut parts: Vec<String> = shown.iter().map(|g| match g {
        TechGrant::Recipe { recipe } => format!("the making of {}", c.recipes.get(recipe.ix()).map(|r| r.outputs.iter().filter_map(|(g, _)| c.goods.get(g.ix()).map(|d| d.name.clone())).collect::<Vec<_>>().join(" and ")).unwrap_or_default()),
        TechGrant::Practice { practice } => format!("a new way to spend one's time: {}", c.practices.get(practice.ix()).map(|p| p.name.as_str()).unwrap_or("?")),
        TechGrant::Building { building } => format!("how to raise a {}", c.buildings.get(building.ix()).map(|b| b.name.as_str()).unwrap_or("?")),
        TechGrant::Yield { recipe, factor } => format!("about {:.0}% more from {}", (factor - 1.0) * 100.0, rn(*recipe)),
        TechGrant::Thrift { recipe, good, factor } => format!("{} with about {:.0}% less {}", rn(*recipe), (1.0 - factor) * 100.0, c.goods.get(good.ix()).map(|g| g.name.as_str()).unwrap_or("?")),
        TechGrant::Capability { capability, levels } => format!("the town's {} raised by {levels}", capability.name()),
        TechGrant::Shield { hazard, .. } => format!("a lasting defence against the {}", c.hazards.get(hazard.ix()).map(|h| h.name.as_str()).unwrap_or("?")),
        TechGrant::Standing { .. } => "a lasting change to the whole town".to_string(),
    }).collect();
    let field = c.fields.get(field.ix()).map(|f| f.name.as_str()).unwrap_or("its field");
    parts.push(format!("perhaps more besides, in the way of {field}"));
    parts.join("; ")
}

/// How a household is housed, in the words the client shows: owner, renter, guest, lodger or rough.
fn tenure_label(w: &World, h: &Household) -> &'static str {
    match h.housing {
        Housing::Unit { unit } => match w.units.get(unit.ix()).map(|u| u.tenure) { Some(Tenure::Lease { .. }) => "renter", _ => "owner" },
        Housing::Guest { .. } => "guest",
        Housing::Nightly { .. } => "lodger",
        Housing::Rough => "rough",
    }
}

/// The map's slowly changing layers, per parcel and per district, for the overlays (districts, zoning, land value,
/// disorder, hazard reach, ownership). Columnar arrays indexed by parcel id.
fn layers_view(w: &World) -> Value {
    let n = w.parcels.len();
    let mut zones: Vec<String> = vec![String::new()];
    let mut district = Vec::with_capacity(n);
    let mut okind = Vec::with_capacity(n);
    let mut oid = Vec::with_capacity(n);
    let mut value = Vec::with_capacity(n);
    let mut zone = Vec::with_capacity(n);
    let mut sale = Vec::with_capacity(n);
    let mut units = Vec::with_capacity(n);
    let mut vacant = Vec::with_capacity(n);
    for p in &w.parcels {
        district.push(p.jur.0);
        let (k, id) = match p.owner { Owner::None => (0, 0), Owner::Household(h) => (1, h.0), Owner::Firm(f) => (2, f.0), Owner::State(j) => (3, j.0) };
        okind.push(k);
        oid.push(id);
        let area = p.rect.area().max(1) as f32;
        value.push((p.land_value / area * 100.0).round() / 100.0);
        let z = if p.zone.zone.is_empty() && p.zone.is_free() { 0 } else {
            let name = if p.zone.zone.is_empty() { "(unnamed)".to_string() } else { p.zone.zone.clone() };
            match zones.iter().position(|x| *x == name) { Some(i) => i, None => { zones.push(name); zones.len() - 1 } }
        };
        zone.push(z);
        sale.push(u8::from(p.ext.ask.is_some()));
        let (mut u, mut v) = (0u32, 0u32);
        if let Some(b) = p.building.and_then(|b| w.buildings.get(b.ix())).filter(|b| b.standing) {
            for x in b.units.iter().filter_map(|x| w.units.get(x.ix())) { u += 1; if x.tenure == Tenure::Vacant { v += 1; } }
        }
        units.push(u);
        vacant.push(v);
    }
    let works: Vec<Value> = w.buildings.iter().filter(|b| b.standing).filter_map(|b| {
        let t = w.codex.buildings.get(b.kind.ix())?;
        if t.serves.is_empty() { return None; }
        Some(json!({"building": b.id.0, "name": b.name, "type": b.kind.0, "rect": rect_json(b.rect), "reach": t.reach, "condition": b.condition, "serves": t.serves}))
    }).collect();
    json!({
        "parcels": {"district": district, "owner_kind": okind, "owner": oid, "land_value": value, "zone": zone, "for_sale": sale, "units": units, "vacant": vacant},
        "zones": zones,
        "districts": w.polity.jurisdictions.iter().filter(|j| !j.dissolved).map(|j| json!({"id": j.id.0, "name": j.name, "parent": j.parent.map(|p| p.0), "lowest": w.polity.is_leaf(j.id),
            "disorder": crate::enforce::disorder_of(w, j.id)})).collect::<Vec<_>>(),
        "works": works,
        "strikes": crate::public::strikes(w),
        "flooded": w.places.iter().filter(|p| crate::public::overrun(w, p.id)).map(|p| p.id.0).collect::<Vec<_>>(),
    })
}

/// Every firm in a line or two: what it makes, where, with how many, and how its books stand.
fn firms_view(w: &World, c: &Value) -> Value {
    let all = c.get("closed").and_then(|x| x.as_bool()).unwrap_or(false);
    let rows: Vec<Value> = w.firms.iter().filter(|f| all || f.open).map(|f| {
        let mut outs: Vec<u16> = Vec::new();
        for l in &f.lines { if let Some(r) = w.codex.recipes.get(l.recipe.ix()) { for (g, _) in &r.outputs { if !outs.contains(&g.0) { outs.push(g.0); } } } }
        json!({"id": f.id.0, "name": f.name, "kind": f.kind.name(), "open": f.open, "staff": f.staff.len(), "manager": f.manager.map(|m| person_ref(w, m)),
            "lines": f.lines.iter().map(|l| json!({"recipe": l.recipe.0, "stations": l.stations, "site": l.site.0})).collect::<Vec<_>>(), "makes": outs,
            "sites": f.sites.iter().map(|b| b.0).collect::<Vec<_>>(), "cash": f.cash, "profit": f.yesterday.profit(), "avg_profit": f.avg_profit, "revenue": f.yesterday.revenue, "wages": f.yesterday.wages,
            "bank": f.bank.is_some(), "agency": w.polity.agency_of(f.id).is_some(), "wanted": f.wanted.iter().map(|(_, n)| *n as u32).sum::<u32>(), "founded_day": f.founded_day})
    }).collect();
    json!({"firms": rows})
}

/// Banks, lenders and what is owed to whom.
fn finance_view(w: &World) -> Value {
    let open: Vec<&crate::firm::Loan> = w.loans.iter().filter(|l| !l.closed).collect();
    let banks: Vec<Value> = w.firms.iter().filter(|f| f.open).filter_map(|f| {
        let b = f.bank.as_ref()?;
        let mine = || open.iter().filter(|l| l.lender == Owner::Firm(f.id));
        Some(json!({"firm": f.id.0, "name": f.name, "owed": b.owed(), "depositors": b.deposits.len(), "pays": b.pays, "charges": b.charges, "cash": f.cash,
            "lent": mine().map(|l| l.principal).sum::<f32>(), "loans": mine().count()}))
    }).collect();
    let mut loans = open.clone();
    loans.sort_by(|a, b| b.principal.partial_cmp(&a.principal).unwrap_or(std::cmp::Ordering::Equal));
    let s = &w.stats;
    json!({"banks": banks, "open_loans": open.len(), "missed": open.iter().filter(|l| l.missed > 0).count(),
        "loans": loans.iter().take(150).map(|l| json!({"id": l.id.0, "lender": owner_json(w, l.lender), "borrower": owner_json(w, l.borrower), "principal": l.principal, "rate": l.rate,
            "weekly_due": l.weekly_due, "missed": l.missed, "since": l.since, "secured": l.secured_on.map(|b| b.0)})).collect::<Vec<_>>(),
        "money_supply": s.money_supply, "deposits": s.deposits, "lent": s.lent})
}

/// Land and housing by district: values, rents, what stands empty and what is for sale or to let.
fn land_view(w: &World) -> Value {
    use crate::space::UnitKind;
    #[derive(Default)]
    struct Acc { parcels: u32, built: u32, value: f32, tiles: f32, dwellings: u32, vacant: u32, leased: u32, held: u32, for_sale: u32, rents: Vec<f32>, rooms: u32, rooms_free: u32 }
    let leaves = w.polity.districts();
    let mut acc: Vec<Acc> = leaves.iter().map(|_| Acc::default()).collect();
    for p in &w.parcels {
        let Some(i) = leaves.iter().position(|x| *x == p.jur) else { continue };
        let a = &mut acc[i];
        a.parcels += 1;
        a.value += p.land_value;
        a.tiles += p.rect.area() as f32;
        if p.ext.ask.is_some() { a.for_sale += 1; }
        let Some(b) = p.building.and_then(|b| w.buildings.get(b.ix())).filter(|b| b.standing) else { continue };
        a.built += 1;
        for u in b.units.iter().filter_map(|u| w.units.get(u.ix())) {
            match u.kind {
                UnitKind::Dwelling => match u.tenure {
                    Tenure::Vacant => { a.dwellings += 1; a.vacant += 1; }
                    Tenure::Held => { a.dwellings += 1; a.held += 1; }
                    Tenure::Lease { rent, .. } => { a.dwellings += 1; a.leased += 1; a.rents.push(rent); }
                    Tenure::Nightly => a.dwellings += 1,
                },
                UnitKind::Room => { a.rooms += 1; if crate::housing::occupant(w, u.id).is_none() { a.rooms_free += 1; } }
                _ => {}
            }
        }
    }
    let districts: Vec<Value> = leaves.iter().zip(acc.iter_mut()).map(|(j, a)| {
        a.rents.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
        let median = a.rents.get(a.rents.len() / 2).copied().unwrap_or(0.0);
        json!({"id": j.0, "name": jur_name(w, *j), "parcels": a.parcels, "built": a.built, "value_per_tile": if a.tiles > 0.0 { a.value / a.tiles } else { 0.0 },
            "dwellings": a.dwellings, "vacant": a.vacant, "leased": a.leased, "held": a.held, "median_rent": median, "for_sale": a.for_sale, "rooms": a.rooms, "rooms_free": a.rooms_free,
            "disorder": crate::enforce::disorder_of(w, *j)})
    }).collect();
    let mut sale: Vec<&crate::space::Parcel> = w.parcels.iter().filter(|p| p.ext.ask.is_some()).collect();
    sale.sort_by(|a, b| a.ext.ask.partial_cmp(&b.ext.ask).unwrap_or(std::cmp::Ordering::Equal));
    let mut to_let: Vec<&crate::space::Unit> = w.units.iter().filter(|u| u.kind == UnitKind::Dwelling && u.tenure == Tenure::Vacant && w.buildings.get(u.building.ix()).is_some_and(|b| b.standing)).collect();
    to_let.sort_by(|a, b| a.ask.partial_cmp(&b.ask).unwrap_or(std::cmp::Ordering::Equal));
    let s = &w.stats;
    json!({"districts": districts, "housing": s.housing, "vacant_dwellings": s.vacant_dwellings, "median_rent": s.median_rent,
        "for_sale": sale.iter().take(60).map(|p| json!({"parcel": p.id.0, "ask": p.ext.ask, "district": jur_name(w, p.jur), "owner": owner_json(w, p.owner), "idle_days": p.ext.idle_days,
            "building": p.building.and_then(|b| w.buildings.get(b.ix())).filter(|b| b.standing).map(|b| b.name.clone())})).collect::<Vec<_>>(),
        "to_let": to_let.iter().take(60).map(|u| { let pl = w.unit_place(u.id); json!({"unit": u.id.0, "ask": u.ask, "quality": u.quality, "building": u.building.0, "place": pl.0, "name": place_name(w, pl),
            "district": jur_name(w, w.jur_of_place(pl))}) }).collect::<Vec<_>>()})
}

/// Elections called and not yet counted.
fn elections_view(w: &World) -> Vec<Value> {
    w.gov.elections.iter().map(|e| {
        let (kind, name) = match e.seat {
            gov::SeatRef::Office(o) => ("office", w.polity.offices.get(o.ix()).map(|x| x.def.name.clone()).unwrap_or_default()),
            gov::SeatRef::Body(b) => ("body", w.polity.bodies.get(b.ix()).map(|x| x.def.name.clone()).unwrap_or_default()),
        };
        json!({"id": e.id, "kind": kind, "seat": name, "district": e.district.map(|d| jur_name(w, d)), "seats": e.seats, "method": e.method, "phase": e.phase, "called_day": e.called_day,
            "poll_day": e.poll_day, "electorate": e.electorate.len(), "voted": e.voted.len(), "compensatory": e.compensatory,
            "candidates": e.candidates.iter().map(|c| json!({"id": c.person.0, "name": person_name(w, c.person), "party": c.party.and_then(|p| w.polity.party(p)).map(|p| p.name.clone())})).collect::<Vec<_>>()})
    }).collect()
}

/// Unrest as it stands: who is out, against what, and the risings so far.
fn unrest_view(w: &World) -> Value {
    let u = &w.gov.unrest;
    json!({"out_now": u.out_now, "share_yesterday": u.share_yesterday, "streak": u.streak, "uprising": u.uprising.as_ref().map(|x| x.began_day), "risings": u.risings, "toppled": u.toppled,
        "causes": u.causes.iter().map(|(s, share)| json!({"statute": s.0, "title": w.statute(*s).map(|x| x.title.clone()), "share": share})).collect::<Vec<_>>()})
}

fn need(w: &mut Option<World>) -> Result<&mut World, String> { w.as_mut().ok_or_else(|| "no world yet: send {\"cmd\":\"new\"} first".to_string()) }
fn pid(v: &Value, key: &str) -> Option<PersonId> { v.get(key).and_then(|x| x.as_u64()).map(|x| PersonId(x as u32)) }
fn num(v: &Value, key: &str) -> Result<u32, String> { v.get(key).and_then(|x| x.as_u64()).map(|x| x as u32).ok_or_else(|| format!("missing \"{key}\"")) }

fn parse_statute(w: &World, v: &Value) -> Result<Statute, String> {
    let mut s: Statute = serde_json::from_value(v.clone()).map_err(|e| format!("the statute is not in the right shape: {e}"))?;
    s.id = StatuteId(0);
    s.status = StatuteStatus::Draft;
    s.stats = StatuteStats::default();
    s.struck.clear();
    s.enacted_day = None;
    s.repealed_day = None;
    s.jur = w.polity.jur_by_name(&s.jurisdiction).ok_or_else(|| format!("there is no jurisdiction called \"{}\"", s.jurisdiction))?;
    Ok(s)
}

fn forecast_json(w: &World, f: &forecast::Forecast) -> Value {
    // Who the forecast says would gain and lose (before each person's own misreading of it).
    let mut by: Vec<(PersonId, f32)> = w.present_adults().into_iter().map(|p| (p, f.of(p))).collect();
    by.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let row = |(p, d): &(PersonId, f32)| json!({"id": p.0, "name": person_name(w, *p), "delta": d});
    json!({"summary": f.summary, "spread": {
        "better": by.iter().filter(|x| x.1 > 0.01).count(), "worse": by.iter().filter(|x| x.1 < -0.01).count(), "unmoved": by.iter().filter(|x| x.1.abs() <= 0.01).count(),
        "winners": by.iter().take(5).filter(|x| x.1 > 0.01).map(row).collect::<Vec<_>>(),
        "losers": by.iter().rev().take(5).filter(|x| x.1 < -0.01).map(row).collect::<Vec<_>>(),
    }})
}

fn dispatch(slot: &mut Option<World>, c: &Value) -> Result<Value, String> {
    let cmd = c.get("cmd").and_then(|x| x.as_str()).ok_or("missing \"cmd\"")?;
    match cmd {
        "new" => {
            let seed = c.get("seed").and_then(|x| x.as_u64()).unwrap_or(1);
            let mut settings = Settings::default();
            if let Some(s) = c.get("settings") { settings = serde_json::from_value::<Settings>(s.clone()).map_err(|e| format!("the settings are not in the right shape: {e}"))?; }
            if let Some(n) = c.get("population").and_then(|x| x.as_u64()) { settings.population = n.clamp(10, 20_000) as u32; }
            if let Some(g) = c.get("gen") { settings.gen = serde_json::from_value(g.clone()).map_err(|e| format!("the generator options are not in the right shape: {e}"))?; }
            let mut w = worldgen::generate(seed, &settings);
            // `settle`: days the town lives under its founding charter before the player takes it in hand, so that
            // people have a life they are used to (earnings, habits, a sense of how things were) to set new laws against.
            let settle = c.get("settle").and_then(|x| x.as_u64()).unwrap_or(0).min(112) as u32;
            if settle > 0 {
                engine::run_days(&mut w, settle);
                let town = w.town_name.clone();
                w.chronicle("law", format!("{settle} days after the founding, the Sovereign of {town} takes up the work of government."));
            }
            let v = static_view(&w);
            *slot = Some(w);
            Ok(v)
        }
        "load" => {
            let text = c.get("save").and_then(|x| x.as_str()).ok_or("missing \"save\"")?;
            let mut w: World = serde_json::from_str(text).map_err(|e| format!("could not read the save: {e}"))?;
            if w.here.len() != w.places.len() { w.reindex(); }
            law::rebuild(&mut w);
            let v = static_view(&w);
            *slot = Some(w);
            Ok(v)
        }
        _ => {
            let w = need(slot)?;
            match cmd {
                "static" => Ok(static_view(w)),
                "codex" => Ok(json!({"codex": codex_view(w)})),
                "manual" => Ok(json!({"manual": law::manual(w)})),
                "step" => {
                    let n = c.get("slots").and_then(|x| x.as_u64()).unwrap_or(1).min(96 * 400);
                    for _ in 0..n { engine::step(w); }
                    Ok(frame(w, c))
                }
                "frame" => Ok(frame(w, c)),
                "roster" => Ok(roster(w, c)),
                "person" => person_view(w, pid(c, "id").ok_or("missing \"id\"")?),
                "household" => w.households.get(num(c, "id")? as usize).map(|h| household_json(w, h)).ok_or_else(|| "no such household".to_string()),
                "place" => place_view(w, PlaceId(num(c, "id")?)),
                "parcel" => {
                    let id = match (c.get("x").and_then(|x| x.as_i64()), c.get("y").and_then(|x| x.as_i64())) { (Some(x), Some(y)) => w.parcel_at(x as i32, y as i32).ok_or("no parcel there")?, _ => ParcelId(num(c, "id")?) };
                    parcel_view(w, id)
                }
                "firm" => w.firms.get(num(c, "id")? as usize).map(|f| firm_json(w, f)).ok_or_else(|| "no such firm".to_string()),
                "market" => Ok(market_view(w)),
                "government" => Ok(government_view(w)),
                "statutes" => Ok(json!({"statutes": w.statutes.iter().rev().map(|s| statute_json(w, s)).collect::<Vec<_>>()})),
                "history" => Ok(history_view(w)),
                "chronicle" => {
                    let since = c.get("since").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                    Ok(json!({"entries": w.chronicle.iter().filter(|e| e.slot >= since).collect::<Vec<_>>()}))
                }
                "brief" => Ok(json!({"brief": brief(w)})),
                "layers" => Ok(layers_view(w)),
                "firms" => Ok(firms_view(w, c)),
                "finance" => Ok(finance_view(w)),
                "land" => Ok(land_view(w)),
                "validate" => {
                    let s = match parse_statute(w, c.get("statute").ok_or("missing \"statute\"")?) { Ok(s) => s, Err(e) => return Ok(json!({"errors": [e], "lines": []})) };
                    let errors = law::validate(w, &s);
                    let lines = if errors.is_empty() { law::describe(w, &s) } else { Vec::new() };
                    let player = w.polity.player_actor();
                    Ok(json!({"errors": errors, "lines": lines, "constitutional": s.is_constitutional(), "may_propose": gov::can_propose(w, player, s.jur, s.is_constitutional()), "decree": gov::may_decree(w, player, &s), "jurisdiction": jur_name(w, s.jur)}))
                }
                "forecast" => {
                    let s = parse_statute(w, c.get("statute").ok_or("missing \"statute\"")?)?;
                    let errors = law::validate(w, &s);
                    if !errors.is_empty() { return Err(errors.join("; ")); }
                    // The player's own are always forecast, and due a few slots on.
                    let due = w.slot + c.get("due_in").and_then(|x| x.as_u64()).unwrap_or(4).min(96) as u32;
                    let id = forecast::request(w, Change::Enact(s), due);
                    Ok(json!({"job": id.0, "due": due}))
                }
                "forecast_result" => {
                    let id = JobId(num(c, "job")?);
                    match forecast::result(w, id) { Some(f) => { let mut v = forecast_json(w, f); v["ready"] = Value::Bool(true); Ok(v) } None => Ok(json!({"ready": false})) }
                }
                "forecast_host" => { forecast::set_hosted(w, c.get("on").and_then(|x| x.as_bool()).unwrap_or(true)); Ok(json!({"hosted": w.forecast.hosted})) }
                "forecast_pending" => Ok(json!({"jobs": forecast::pending(w).iter().map(|(id, as_of)| json!([id.0, as_of, w.forecast.jobs.iter().find(|j| j.id == *id).map(|j| j.due)])).collect::<Vec<_>>()})),
                "forecast_compute" => forecast::compute_keeping(w, JobId(num(c, "job")?)).map(|f| json!({"forecast": f})).ok_or_else(|| "this copy of the world cannot compute that job".to_string()),
                "forecast_deliver" => {
                    let f: forecast::Forecast = serde_json::from_value(c.get("forecast").cloned().unwrap_or(Value::Null)).map_err(|e| e.to_string())?;
                    Ok(json!({"accepted": forecast::deliver(w, JobId(num(c, "job")?), f)}))
                }
                "propose" => {
                    let mut s = parse_statute(w, c.get("statute").ok_or("missing \"statute\"")?)?;
                    if let Some(t) = c.get("text").and_then(|x| x.as_str()) { s.text = t.to_string(); }
                    let errors = law::validate(w, &s);
                    if !errors.is_empty() { return Err(errors.join("; ")); }
                    let sponsor = w.polity.player_actor();
                    let before = w.statutes.len();
                    let bill = gov::introduce(w, s, sponsor, BillKind::Enact, None)?;
                    let enacted = w.statutes.len() > before;
                    Ok(json!({"bill": bill.0, "enacted": enacted, "bill_view": w.polity.bills.iter().find(|b| b.id == bill).map(|b| bill_json(w, b))}))
                }
                "repeal" => {
                    let id = StatuteId(num(c, "id")?);
                    let target = w.statute(id).filter(|s| s.is_active()).cloned().ok_or("no such statute in force")?;
                    let sponsor = w.polity.player_actor();
                    let bill = gov::introduce(w, target, sponsor, BillKind::Repeal, Some(id))?;
                    Ok(json!({"bill": bill.0, "repealed": w.statute(id).map(|s| !s.is_active()).unwrap_or(true)}))
                }
                "assent" => {
                    gov::player_assent(w, BillId(num(c, "bill")?), c.get("approve").and_then(|x| x.as_bool()).unwrap_or(true))?;
                    Ok(json!({}))
                }
                "direct" => {
                    // A commander's order: {"cmd":"direct","unit":"<name>","place":12,"days":3} sends the unit
                    // to keep that post for some days. Only for whoever holds the power of command over it.
                    let unit = c.get("unit").and_then(|x| x.as_str()).ok_or("missing \"unit\"")?;
                    let place = PlaceId(num(c, "place")?);
                    let days = c.get("days").and_then(|x| x.as_f64()).unwrap_or(1.0) as f32;
                    let jur = w.polity.squad_by_name(unit).map(|s| w.polity.squads[s.ix()].jur).ok_or_else(|| format!("there is no unit called \"{unit}\""))?;
                    let player = w.polity.player_actor();
                    if !w.polity.has_power(player, jur, Power::Command) { return Err("you hold no command over that unit".into()); }
                    if !crate::enforce::direct(w, unit, place, days) { return Err("there is no such place".into()); }
                    Ok(json!({"unit": unit, "place": place_name(w, place), "days": days}))
                }
                "possess" => {
                    gov::possess(w, pid(c, "id"))?;
                    Ok(json!({"possessing": w.polity.player.possessing.map(|p| p.0)}))
                }
                "possess_random" => {
                    let adults = w.present_adults();
                    if adults.is_empty() { return Err("there is nobody to become".into()); }
                    let pick = adults[w.dice(crate::rng::key("api.possess"), adults.len()).index(adults.len())];
                    gov::possess(w, Some(pick))?;
                    Ok(json!({"possessing": pick.0, "name": person_name(w, pick)}))
                }
                "override" => {
                    let o: Overrides = serde_json::from_value(c.get("overrides").cloned().unwrap_or(Value::Null)).map_err(|e| e.to_string())?;
                    w.polity.player.overrides = o;
                    Ok(json!({}))
                }
                "settings" => {
                    if let Some(s) = c.get("set") { w.settings = serde_json::from_value(s.clone()).map_err(|e| e.to_string())?; }
                    Ok(json!({"settings": w.settings}))
                }
                "opinions" => {
                    // How the town divides on one statute or bill, for the UI: a flat array of person, opinion.
                    let sid = StatuteId(num(c, "id")?);
                    if c.get("refresh").and_then(|x| x.as_bool()).unwrap_or(false) { life::form_opinions(w, sid); }
                    let ops: Vec<Value> = w.present_adults().iter().filter_map(|p| w.person(*p).opinion(sid).map(|o| json!([p.0, o]))).collect();
                    Ok(json!({"opinions": ops}))
                }
                "appoint" => {
                    // The player names someone to a seat that is theirs to fill: {kind: "office"|"body", id, person}.
                    let id = num(c, "id")?;
                    let seat = match c.get("kind").and_then(|x| x.as_str()) { Some("body") => gov::SeatRef::Body(BodyId(id)), _ => gov::SeatRef::Office(OfficeId(id)) };
                    let person = pid(c, "person").filter(|p| p.ix() < w.persons.len()).ok_or("missing or unknown \"person\"")?;
                    gov::player_appoint(w, seat, person)?;
                    Ok(json!({}))
                }
                "confer" => {
                    // The player confers a legal status that is theirs to give: {statute, clause, people: [ids]}.
                    let sid = StatuteId(num(c, "statute")?);
                    let clause = c.get("clause").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
                    let people: Vec<PersonId> = c.get("people").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|v| v.as_u64()).map(|v| PersonId(v as u32)).filter(|p| p.ix() < w.persons.len()).collect()).unwrap_or_default();
                    let n = law::resolve_appointment(w, sid, clause, &people)?;
                    Ok(json!({"appointed": n}))
                }
                "names" => {
                    // Names for any people by id, including the dead and departed.
                    let ids: Vec<u64> = c.get("ids").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|v| v.as_u64()).collect()).unwrap_or_default();
                    Ok(json!({"names": ids.iter().filter_map(|i| w.persons.get(*i as usize).map(|p| json!({"id": p.id.0, "name": p.full_name(), "alive": p.alive, "present": p.present}))).collect::<Vec<_>>()}))
                }
                "refresh_stats" => { stats::refresh(w); Ok(json!({})) }
                "save" => Ok(json!({"save": serde_json::to_string(&*w).map_err(|e| e.to_string())?})),
                other => Err(format!("unknown command \"{other}\"")),
            }
        }
    }
}

/// Run one command. Never panics on bad input.
pub fn call_json(input: &str) -> String {
    let parsed: Result<Value, _> = serde_json::from_str(input);
    let out = match parsed {
        Err(e) => Err(format!("bad JSON: {e}")),
        Ok(c) => WORLD.with(|w| dispatch(&mut w.borrow_mut(), &c)),
    };
    match out {
        Ok(mut v) => {
            if !v.is_object() { v = json!({"value": v}); }
            v["ok"] = Value::Bool(true);
            v.to_string()
        }
        Err(e) => json!({"ok": false, "error": e}).to_string(),
    }
}

/// Run a closure against the live world (tests and the headless runner).
pub fn with_world<R>(f: impl FnOnce(&mut World) -> R) -> Option<R> {
    WORLD.with(|w| w.borrow_mut().as_mut().map(f))
}
/// Put a world in place as the live one (tests and the headless runner).
pub fn set_world(world: World) { WORLD.with(|w| *w.borrow_mut() = Some(world)); }

// ------------------------------------------------------------ wasm exports
//
// A minimal ABI with no generated glue: the host writes UTF-8 JSON into
// memory obtained from `alloc`, calls `call`, and reads the reply from
// `out_ptr` / `out_len`. (These few lines are the crate's only `unsafe`.)

thread_local! {
    static OUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut buf = Vec::<u8>::with_capacity(len.max(1));
    let p = buf.as_mut_ptr();
    std::mem::forget(buf);
    p
}

/// # Safety
/// `ptr` must come from `alloc(len)` with the same `len`.
#[no_mangle]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    drop(Vec::from_raw_parts(ptr, 0, len.max(1)));
}

/// # Safety
/// `ptr..ptr+len` must be valid UTF-8 written by the host into memory from `alloc`.
#[no_mangle]
pub unsafe extern "C" fn call(ptr: *const u8, len: usize) {
    let input = std::str::from_utf8(std::slice::from_raw_parts(ptr, len)).unwrap_or("{}");
    let reply = call_json(input);
    OUT.with(|o| *o.borrow_mut() = reply.into_bytes());
}

thread_local! {
    /// The people of the last `frame {bin: true}`, eight 32-bit numbers each (as `frame`'s `people`).
    static BIN: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
}
#[no_mangle]
pub extern "C" fn bin_ptr() -> *const i32 { BIN.with(|b| b.borrow().as_ptr()) }
/// In 32-bit numbers, not bytes.
#[no_mangle]
pub extern "C" fn bin_len() -> usize { BIN.with(|b| b.borrow().len()) }

#[no_mangle]
pub extern "C" fn out_ptr() -> *const u8 { OUT.with(|o| o.borrow().as_ptr()) }
#[no_mangle]
pub extern "C" fn out_len() -> usize { OUT.with(|o| o.borrow().len()) }

#[cfg(test)]
mod tests {
    use super::*;

    fn call(v: Value) -> Value {
        let out: Value = serde_json::from_str(&call_json(&v.to_string())).unwrap();
        out
    }

    #[test]
    fn a_session_through_the_json_door() {
        assert_eq!(call(json!({"cmd": "frame"}))["ok"], false);
        assert_eq!(serde_json::from_str::<Value>(&call_json("not json")).unwrap()["ok"], false);
        let st = call(json!({"cmd": "new", "seed": 5, "population": 500}));
        assert_eq!(st["ok"], true);
        assert!(st["codex"]["goods"].as_array().is_some_and(|g| !g.is_empty()));
        assert!(st["map"]["w"].as_i64().unwrap() > 0 && !st["buildings"].as_array().unwrap().is_empty());
        let (mw, mh) = (st["map"]["w"].as_i64().unwrap(), st["map"]["h"].as_i64().unwrap());

        // Step a day; the whole map in view shows everyone, eight numbers each; a sliver shows fewer.
        let f = call(json!({"cmd": "step", "slots": 96, "view": [0, 0, mw, mh], "follow": 0}));
        assert_eq!(f["ok"], true);
        assert_eq!(f["day"], 1);
        let pop = f["stats"]["population"].as_u64().unwrap() as usize;
        assert_eq!(f["people"].as_array().unwrap().len(), pop * 8);
        assert!(f["follow"]["wants"].as_array().unwrap().len() == 8);
        let sliver = call(json!({"cmd": "frame", "view": [0, 0, 1, 1]}));
        assert!(sliver["people"].as_array().unwrap().len() < pop * 8);
        assert!(call(json!({"cmd": "frame"}))["people"].as_array().unwrap().is_empty());

        // The panels answer, and ids from outside are checked.
        for cmd in ["static", "codex", "manual", "roster", "market", "government", "statutes", "history", "chronicle", "brief", "forecast_pending"] { assert_eq!(call(json!({"cmd": cmd}))["ok"], true, "{cmd}"); }
        assert_eq!(call(json!({"cmd": "person", "id": 0}))["ok"], true);
        assert_eq!(call(json!({"cmd": "person", "id": 99999}))["ok"], false);
        assert_eq!(call(json!({"cmd": "firm", "id": 0}))["ok"], true);
        assert_eq!(call(json!({"cmd": "firm", "id": 99999}))["ok"], false);
        assert_eq!(call(json!({"cmd": "place", "id": 0}))["ok"], true);
        assert_eq!(call(json!({"cmd": "parcel", "id": 0}))["ok"], true);
        assert_eq!(call(json!({"cmd": "parcel", "x": -5, "y": 3}))["ok"], false);
        assert_eq!(call(json!({"cmd": "household", "id": 0}))["ok"], true);
        assert_eq!(call(json!({"cmd": "no_such_thing"}))["ok"], false);

        // A law in the player's own words, as the clerk would compile it: validated, forecast as a job, decreed, repealed.
        let statute = json!({"title": "No night gatherings", "clauses": [{"type": "conduct", "action": "protest", "when": "is_night", "sanction": {"fine": "2"}}]});
        let v = call(json!({"cmd": "validate", "statute": statute}));
        assert!(v["errors"].as_array().unwrap().is_empty() && v["decree"] == true);
        assert_eq!(call(json!({"cmd": "validate", "statute": {"title": "x"}}))["errors"].as_array().unwrap().len(), 1);
        call(json!({"cmd": "settings", "set": {"forecast": {"mode": "fork", "horizon_days": 1, "samples": 1}}}));
        let job = call(json!({"cmd": "forecast", "statute": statute, "due_in": 2}));
        assert_eq!(call(json!({"cmd": "forecast_result", "job": job["job"]}))["ready"], false);
        call(json!({"cmd": "step", "slots": 2}));
        let res = call(json!({"cmd": "forecast_result", "job": job["job"]}));
        assert!(res["ready"] == true && res["summary"]["horizon_days"] == 1);
        let p = call(json!({"cmd": "propose", "statute": statute, "text": "Nobody is to gather in protest at night."}));
        assert!(p["ok"] == true && p["enacted"] == true);
        let id = call(json!({"cmd": "statutes"}))["statutes"][0]["id"].as_u64().unwrap();
        assert_eq!(call(json!({"cmd": "repeal", "id": id}))["repealed"], true);
        assert_eq!(call(json!({"cmd": "possess_random"}))["ok"], false); // the player still holds office

        // A save reloads to the same town.
        let save = call(json!({"cmd": "save"}))["save"].as_str().unwrap().to_string();
        let before = call(json!({"cmd": "frame"}));
        assert_eq!(call(json!({"cmd": "load", "save": save}))["ok"], true);
        let after = call(json!({"cmd": "frame"}));
        assert_eq!(before["slot"], after["slot"]);
        assert_eq!(call(json!({"cmd": "save"}))["save"].as_str().unwrap(), save);
        assert_eq!(call(json!({"cmd": "load", "save": "{"}))["ok"], false);
    }
}
