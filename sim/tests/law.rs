//! The law module through its public interface, on `testkit`'s tiny world and on towns stood up on generated
//! codices. The other modules are stubs while this is written (nobody is ever caught; the economy moves
//! nothing of its own accord), so these exercise the law's own logic, playing the neighbouring modules' parts
//! where needed.
use society::codex::gen::{self, GenOptions};
use society::codex::{Codex, GoodClass};
use society::law::{self, Verdict};
use society::statute::*;
use society::testkit::{self, tiny_world, Tiny, NORTH, SOUTH, TOWN};
use society::types::*;
use society::{economy, gov, housing, public, scope};

// ------------------------------------------------------------------ helpers

fn parse(json: &str) -> Statute { serde_json::from_str(json).unwrap_or_else(|e| panic!("bad statute {json}: {e}")) }
fn clause(json: &str) -> Clause { serde_json::from_str(json).unwrap_or_else(|e| panic!("bad clause {json}: {e}")) }
fn statute(title: &str, clauses: &[&str]) -> Statute { Statute::draft(title, clauses.iter().map(|c| clause(c)).collect()) }
fn q(s: &str) -> String { serde_json::to_string(s).unwrap() }
fn near(a: f32, b: f32) -> bool { (a - b).abs() < 0.01 }
fn sound(w: &World) { let bad = testkit::check(w); assert!(bad.is_empty(), "{bad:#?}"); }
fn valid(w: &World, s: &Statute) { let e = law::validate(w, s); assert!(e.is_empty(), "\"{}\" should validate: {e:#?}", s.title); }
fn enact_valid(w: &mut World, s: Statute) -> StatuteId { valid(w, &s); law::enact(w, s, "decree") }
fn treasury(w: &World, j: JurId) -> f32 { w.polity.jur(j).treasury }

/// Someone who always keeps this statute: conformist, trusting, in favour of it.
fn dutiful(w: &mut World, p: PersonId, sid: StatuteId) {
    let x = w.person_mut(p);
    x.prefs[Pref::Conformity] = 1.0;
    x.prefs[Pref::Risk] = 0.0;
    x.trust = 1.0;
    x.set_opinion(sid, 1.0);
}
/// Someone with no scruples and no fear.
fn scofflaw(w: &mut World, p: PersonId) {
    let x = w.person_mut(p);
    x.prefs[Pref::Conformity] = 0.0;
    x.prefs[Pref::Risk] = 1.0;
}
fn has(w: &World, p: PersonId, status: &str) -> bool { w.status_ix(status).map(|i| w.person(p).has_status(i)).unwrap_or(false) }

/// The parts of a town on any codex that the tests need to find again.
struct Town {
    north: JurId,
    south: JurId,
    heart: PlaceId,
    gate: PlaceId,
    homes: Vec<HouseholdId>,
    works: FirmId,
    staple: GoodId,
}

/// A town of `cols` x `rows` plots stood up on any codex: a hall, a works running a known recipe, the rest
/// houses of the landmark dwelling type, each with a household of two adults and (every other one) a child;
/// two districts, North and South; a Sovereign held by the player. Founded through the modules' own doors, so
/// that `testkit::check` holds.
fn town_on(codex: Codex, seed: u64, cols: i32, rows: i32) -> (World, Town) {
    let mut w = World::new(codex, seed);
    w.town_name = "Gentown".into();
    let town = gov::create_jurisdiction(&mut w, "Gentown", None);
    let north = gov::create_jurisdiction(&mut w, "North", Some(town));
    let south = gov::create_jurisdiction(&mut w, "South", Some(town));
    let all = vec![Power::Decree, Power::Command, Power::Pardon, Power::Judge, Power::Appoint];
    gov::apply_office(&mut w, town, &OfficeDef { name: "Sovereign".into(), powers: all, selection: Selection::Fixed, term_days: 0, term_limit: 0, salary: 0.0, eligibility: "is_adult".into(), holder: "player".into(), removal: vec![], removal_by: vec![], may_dissolve: vec![], decree_matters: vec![], regent: String::new(), serves_with: String::new() }, None);
    let proc = ProcedureDef { constitutional: false, proposers: vec![Proposer::Office { name: "Sovereign".into() }], steps: vec![Step::Assent { office: "Sovereign".into() }], veto: None, matters: Vec::new() };
    gov::apply_procedure(&mut w, town, &proc);
    gov::apply_procedure(&mut w, town, &ProcedureDef { constitutional: true, ..proc });
    let (wd, ht) = (cols * 7 + 4, rows * 7 + 4);
    w.map = Map::blank(wd, ht);
    for r in 0..=rows { w.map.lay_road((0, r * 7 + 1), (wd - 1, r * 7 + 1), 150); }
    w.map.centre = (wd / 2, ht / 2);
    let mid = rows / 2;
    let heart = w.add_place(PlaceKind::Square, "the Crossing", (wd / 2, mid * 7 + 1), Rect::new(wd / 2 - 1, mid * 7, 3, 2), north, true, true);
    let sn = w.add_place(PlaceKind::Street, "the North streets", (wd / 2, 1), Rect::new(0, 0, wd, mid * 7), north, true, true);
    let ss = w.add_place(PlaceKind::Street, "the South streets", (wd / 2, ht - 2), Rect::new(0, mid * 7, wd, ht - mid * 7), south, true, true);
    let gate = w.add_place(PlaceKind::Gate, "the West Gate", (0, 1), Rect::new(0, 1, 1, 1), north, true, true);
    w.map.heart = heart;
    w.map.streets = vec![(north, sn), (south, ss)];
    w.map.gates = vec![gate];
    w.mint(Owner::State(town), 3000.0, Door::Mint);
    // The staple and the recipe that makes it (one needing no resource), and the kind of works it is done in.
    let c = &w.codex;
    let recipe = c.recipes.iter().find(|r| c.recipe_known(r.id) && r.site.is_none() && c.goods[r.outputs[0].0.ix()].class == GoodClass::Consumable && c.building_known(r.building)).or_else(|| c.recipes.iter().find(|r| c.recipe_known(r.id) && r.site.is_none() && c.building_known(r.building))).map(|r| r.id).expect("a known recipe needing no resource");
    let staple = c.recipe(recipe).outputs[0].0;
    let works_type = c.recipe(recipe).building;
    let (house, hall) = (c.landmarks.house, c.landmarks.hall);
    let mut homes = Vec::new();
    let mut works = None;
    let mut n = 0;
    for r in 0..rows {
        for col in 0..cols {
            let jur = if r < mid { north } else { south };
            let rect = Rect::new(2 + col * 7, 2 + r * 7, 5, 5);
            let p = w.add_parcel(rect, jur, Owner::None);
            w.parcels[p.ix()].door = (rect.x + 2, r * 7 + 1);
            w.parcels[p.ix()].land_value = 20.0 + col as f32;
            n += 1;
            if n == 1 {
                w.set_parcel_owner(p, Owner::State(town));
                w.add_building(hall, p, "the Hall", 1);
                continue;
            }
            if n == 2 {
                let h = w.add_household("Maker");
                w.mint(Owner::Household(h), 300.0, Door::Mint);
                w.set_parcel_owner(p, Owner::Household(h));
                let b = w.add_building(works_type, p, "the Works", 1).unwrap();
                let f = economy::found_firm(&mut w, "The Works", FirmKind::Private, vec![(Owner::Household(h), 1.0)], None);
                economy::take_site(&mut w, f, b);
                economy::add_line(&mut w, f, recipe, b, 1).expect("the works' line fits");
                w.transfer(Owner::Household(h), Owner::Firm(f), 100.0);
                w.firms[f.ix()].set_price(staple, w.codex.goods[staple.ix()].base_price);
                works = Some((f, h));
                continue;
            }
            let h = w.add_household(&format!("House{n}"));
            w.mint(Owner::Household(h), 100.0 + 10.0 * (n % 7) as f32, Door::Mint);
            w.set_parcel_owner(p, Owner::Household(h));
            let b = w.add_building(house, p, &format!("House {n}"), 1).unwrap();
            let unit = w.building(b).units[0];
            assert!(housing::move_in(&mut w, h, unit, None), "the founding household moves in");
            homes.push(h);
        }
    }
    let (works, maker) = works.expect("a works");
    // The maker's household lodges with the first house's.
    housing::take_in(&mut w, homes[0], maker);
    let mut pid = 0u32;
    let mut person = |w: &mut World, h: HouseholdId, age: f32, sex: Sex| -> PersonId {
        pid += 1;
        let home = w.home_place_of(h).unwrap_or(w.map.heart);
        let mut p = Person::new(PersonId(0), &format!("P{pid}"), &w.households[h.ix()].name.clone(), sex, w.day() - (age * DAYS_PER_YEAR as f32) as i32, h, home);
        p.income.avg = if age >= ADULT_AGE { 8.0 } else { 0.0 };
        w.add_person(p)
    };
    let boss = person(&mut w, maker, 40.0, Sex::Female);
    w.firms[works.ix()].manager = Some(boss);
    let common = w.codex.common;
    assert!(economy::engage(&mut w, works, boss, common, Terms::Standing { days: 0b0011111, from: 32, slots: 32 }, 0.0, true));
    for (i, h) in homes.clone().into_iter().enumerate() {
        let a = person(&mut w, h, 30.0 + (i % 20) as f32, Sex::Female);
        let b = person(&mut w, h, 32.0 + (i % 23) as f32, Sex::Male);
        w.persons[a.ix()].spouse = Some(b);
        w.persons[b.ix()].spouse = Some(a);
        if i % 2 == 0 { let k = person(&mut w, h, 6.0, Sex::Male); w.persons[a.ix()].children.push(k); w.persons[k.ix()].mother = Some(a); }
    }
    let clerk = person(&mut w, homes[1], 25.0, Sex::Male);
    let agency = public::found_agency(&mut w, town, &AgencyDef { name: "Town Clerks".into(), tasks: vec![Task::Clerk], budget: 10.0, staff: 1, wage: 0.0, head: String::new(), eligibility: "is_adult".into() }, None);
    let hall_b = w.buildings.iter().find(|b| b.kind == hall).map(|b| b.id).unwrap();
    economy::take_site(&mut w, agency, hall_b);
    assert!(economy::engage(&mut w, agency, clerk, common, Terms::Standing { days: 0b0011111, from: 32, slots: 32 }, 1.0, false));
    w.firms[agency.ix()].wanted.clear();
    w.flows = Flows::default();
    society::stats::refresh(&mut w);
    (w, Town { north, south, heart, gate, homes, works, staple })
}

fn gen_town(seed: u64) -> (World, Town) { town_on(gen::generate(seed, GenOptions::default()), seed, 8, 6) }

/// The tiny world, with the handles `Town` gives for any world.
fn tiny_town() -> (World, Tiny, Town) {
    let (w, t) = tiny_world();
    let staple = testkit::a_consumable(&w);
    let homes: Vec<HouseholdId> = w.households.iter().map(|h| h.id).collect();
    let town = Town { north: NORTH, south: SOUTH, heart: t.heart, gate: w.map.gates[0], homes, works: t.works, staple };
    (w, t, town)
}

// ------------------------------------------------------------------ one of every clause

/// One statute for each clause kind (some with a companion clause it needs), written with this world's names.
fn every_kind(w: &World, t: &Town) -> Vec<Statute> {
    let c = &w.codex;
    let good = q(&c.goods[t.staple.ix()].name);
    let recipe = q(&c.recipes.iter().find(|r| r.outputs.iter().any(|(g, _)| *g == t.staple)).unwrap().name);
    let practice = q(&c.practices.iter().find(|p| c.practice_known(p.id)).unwrap().name);
    let craft = q(&c.skills.iter().find(|s| s.id != c.common).unwrap().name);
    let field = q(&c.fields[0].name);
    let house = q(&c.buildings[c.landmarks.house.ix()].name);
    let town = w.polity.jur_name(w.polity.town).to_string();
    let lines: Vec<(&str, String)> = vec![
        ("conduct", format!(r#"{{"type":"conduct","action":"consume","when":{},"sanction":{{"fine":"5"}}}}"#, q(&format!("good == {good} && is_night")))),
        ("conduct", format!(r#"{{"type":"conduct","mode":"require","action":"practise","when":{},"who":"is_child","sanction":{{"fine":"1"}}}}"#, q(&format!("practice == {practice}")))),
        ("levy", r#"{"type":"levy","base":"land_value","rate":"0.01"}"#.into()),
        ("levy", format!(r#"{{"type":"levy","base":"sale","rate":"0.1","good":{good},"what":"share_of_market > 0.5"}}"#)),
        ("levy", r#"{"type":"levy","base":"toll","rate":"1","place":"gate"}"#.into()),
        ("levy", r#"{"type":"levy","base":"firm_profit","rate":"staff >= 4 ? 0.2 : 0.1"}"#.into()),
        ("transfer", r#"{"type":"transfer","amount":"3","who":"is_elder"}"#.into()),
        ("subsidy", r#"{"type":"subsidy","target":"rent","fraction":"0.5","who":"children > 2"}"#.into()),
        ("price", format!(r#"{{"type":"price","target":"wage","skill":{craft},"min":"2"}}"#)),
        ("price", r#"{"type":"price","target":"interest","max":"0.01"}"#.into()),
        ("status", r#"{"type":"status","name":"licensed","gain":[{"by":"purchase","fee":"40"},{"by":"birth"}],"lose":[{"by":"after_days","days":28}]}"#.into()),
        ("event", format!(r#"{{"type":"event","trigger":{{"on":"event","event":"calamity"}},"effects":[{{"do":"give","whom":{{"filter":"housing == \"rough\""}},"good":{good},"quantity":"2"}},{{"do":"move_property","what":"firm","select":"staff > 20","to":{{"to":"occupants"}}}}]}}"#)),
        ("event", r#"{"type":"event","trigger":{"on":"schedule","period":"week","weekday":3},"effects":[{"do":"pay","from":{"party":"treasury"},"to":{"party":"people","filter":"is_adult","pick":"random","n":2},"amount":"5"}]}"#.into()),
        ("property", r#"{"type":"property","select":"building_class == \"works\" && owner_type == \"private\"","to":{"to":"state"},"compensation":0.5}"#.into()),
        ("office", r#"{"type":"office","name":"Reeve","powers":["command","appoint"],"selection":{"by":"election"},"term_days":56,"term_limit":2}"#.into()),
        ("body", r#"{"type":"body","name":"Moot","seats":5,"selection":{"by":"election","method":"proportional"},"by_ward":true}"#.into()),
        ("procedure", r#"{"type":"procedure","proposers":[{"who":"office","name":"Sovereign"}],"steps":[{"step":"referendum","turnout_min":0.4}],"veto":{"office":"Sovereign"}}"#.into()),
        ("unit", r#"{"type":"unit","name":"Watch","staff":4,"commander":"Sovereign"}"#.into()),
        ("instrument", r#"{"type":"instrument","kind":"registry","of":"employment"}"#.into()),
        ("instrument", r#"{"type":"instrument","kind":"inspectors","count":2}"#.into()),
        ("court", r#"{"type":"court","mode":"jury","size":5}"#.into()),
        ("clerks", r#"{"type":"clerks","count":2}"#.into()),
        ("assessment", r#"{"type":"assessment","name":"temper","measures":"temperance"}"#.into()),
        ("research", format!(r#"{{"type":"research","field":{field},"per_day":12.0}}"#)),
        ("public_works", r#"{"type":"public_works","jobs":3,"project":"housing"}"#.into()),
        ("mint", r#"{"type":"mint","amount":100.0,"period":"week"}"#.into()),
        ("declaration", r#"{"type":"declaration","text":"Be it known."}"#.into()),
        ("zone", format!(r#"{{"type":"zone","name":"Quiet","where":"district == \"North\"","allow":["dwelling", {house}],"max_storeys":2,"nuisance_max":0.1}}"#)),
        ("districts", r#"{"type":"districts","scheme":{"kind":"equal","count":3,"by":"adults"}}"#.into()),
        ("agency", format!(r#"{{"type":"agency","name":"Granary","staff":3,"budget":20.0,"head":"Sovereign","tasks":[{{"task":"stock","good":{good},"target":200.0}},{{"task":"distribute","good":{good},"who":"housing == \"rough\""}},{{"task":"operate","recipes":[{recipe}],"pricing":{{"at":"set","price":"1"}}}},{{"task":"upkeep"}},{{"task":"build","count":2,"where":"is_vacant"}},{{"task":"lend","rate":0.002}},{{"task":"bank"}},{{"task":"policy","mandate":{{"keep":"prices","target":0.02}},"rate_max":0.005,"issue":20}},{{"task":"enforce","bounty":2.0}},{{"task":"clerk"}},{{"task":"inspect"}},{{"task":"research","subject":{field}}}]}}"#)),
        ("plan", format!(r#"{{"type":"plan","for":{},"good":{good},"quota":"stations * 10","price":"2","sanction":{{"fine":"50"}}}}"#, q(&format!("makes({good})")))),
        ("competence", format!(r#"{{"type":"competence","of":{},"matters":[{{"clause":"zone"}},{{"clause":"levy","about":"land_value"}},{{"clause":"conduct"}}]}}"#, q(&format!("districts of {town}")))),
        ("right", r#"{"type":"right","name":"assembly","protects":{"kind":"conduct","action":"protest"}}"#.into()),
        ("reserve", r#"{"type":"reserve","ratio":"0.25","who":"is_bank"}"#.into()),
        ("borrow", r#"{"type":"borrow","limit":300,"rate":0.01,"amount":50,"period":"once"}"#.into()),
        ("suspend", "SUSPEND".into()),
        ("lapse", r#"{"type":"lapse","days":4}"#.into()),
        ("party", r#"{"type":"party","name":"Commons Party","admits":"is_adult"}"#.into()),
        ("parties", r#"{"type":"parties","min_members":2,"min_days":0,"stand":"open","vet":"Commons Party"}"#.into()),
        ("repeal", "REPEAL".into()),
        ("abolish", r#"{"type":"abolish","name":"Reeve"}"#.into()),
    ];
    lines.into_iter().map(|(kind, json)| {
        if json == "REPEAL" {
            let id = w.statutes.iter().find(|s| s.is_active()).map(|s| s.id.0).unwrap_or(1);
            return statute("Of repeal", &[&format!(r#"{{"type":"repeal","statutes":[{id}]}}"#)]);
        }
        if json == "SUSPEND" {
            // The night ban on protest, held out of force for three days.
            let id = w.statutes.iter().rev().find(|s| s.is_active()).map(|s| s.id.0).unwrap_or(1);
            return statute("Of suspension", &[&format!(r#"{{"type":"suspend","statutes":[{id}],"days":3}}"#)]);
        }
        statute(&format!("Of {kind}"), &[&json])
    }).collect()
}

fn every_kind_on(mut w: World, t: Town) {
    let mut kinds: Vec<&str> = Vec::new();
    // A statute in force for the repeal to strike.
    law::enact(&mut w, testkit::ban(Action::Protest, "is_night", 1.0), "decree");
    for s in every_kind(&w, &t) {
        // Each is checked against the book as it then stands (the abolition needs the office made before it).
        valid(&w, &s);
        let lines = law::describe(&w, &s);
        assert_eq!(lines.len(), s.clauses.len());
        for l in &lines { assert!(l.len() > 30 && !l.ends_with(" clause."), "too thin a description: {l}"); }
        kinds.push(s.clauses[0].kind());
        let id = law::enact(&mut w, s, "decree");
        assert!(w.statute(id).is_some_and(|s| s.is_active() || s.repealed_day.is_some()));
    }
    let mut seen: Vec<&str> = kinds.clone();
    seen.sort_unstable();
    seen.dedup();
    let mut all = CLAUSE_KINDS.to_vec();
    all.sort_unstable();
    assert_eq!(seen, all, "every clause kind is exercised");
    society::engine::run_days(&mut w, 8);
    sound(&w);
}

/// `direct_impacts` (everyone at once, town-wide parts reckoned once) agrees with `direct_impact` asked person by
/// person, for every clause kind and for the parts that walk the town: a ban on theft (what others want to take),
/// selectors that pick the top few or by lot, land handed to the landless, an agency's jobs.
fn impacts_agree(mut w: World, t: Town) {
    society::engine::run_days(&mut w, 2);
    // Some have lately wanted to steal, more or less.
    let people: Vec<PersonId> = w.persons.iter().filter(|p| p.present).map(|p| p.id).collect();
    let place = t.heart;
    for (k, p) in people.iter().enumerate().filter(|(k, _)| k % 3 == 0) {
        let wish = Wish::of(&w, &Act::new(Action::Steal, place, 1.0 + k as f32));
        w.person_mut(*p).wishes.push(wish);
    }
    let mut all = every_kind(&w, &t);
    all.push(testkit::ban(Action::Steal, "true", 2.0));
    all.push(statute("Rewards", &[
        r#"{"type":"event","trigger":{"on":"schedule","period":"week","weekday":2},"effects":[{"do":"pay","from":{"party":"treasury"},"to":{"party":"people","filter":"is_adult","pick":"top","by":"wealth","n":3},"amount":"9"},{"do":"pay","from":{"party":"treasury"},"to":{"party":"people","filter":"is_adult","pick":"random","n":2},"amount":"4"},{"do":"punish","whom":{"filter":"is_adult","pick":"bottom","by":"age","n":2},"sanction":{"fine":"3"}}]}"#,
        r#"{"type":"property","select":"true","to":{"to":"landless"},"compensation":0.3}"#,
        r#"{"type":"property","what":"firm","select":"true","to":{"to":"occupants"},"compensation":0.5}"#,
    ]));
    for (k, s) in all.iter().enumerate() {
        let many = law::direct_impacts(&w, s);
        assert_eq!(many.len(), w.persons.len());
        if k + 2 >= all.len() { assert!(many.iter().any(|x| *x > 1e-4) && many.iter().any(|x| *x < -1e-4), "\"{}\" bears on some for good and some for ill: {many:?}", s.title); }
        for p in &w.persons {
            let one = law::direct_impact(&w, p.id, s);
            assert!((one - many[p.id.ix()]).abs() <= 1e-3 * (1.0 + one.abs()), "\"{}\" for {}: one by one {one}, all at once {}", s.title, p.id.0, many[p.id.ix()]);
        }
    }
}

#[test]
fn direct_impacts_for_everyone_agree_with_each_on_their_own() {
    let (w, _, t) = tiny_town();
    impacts_agree(w, t);
    let (w, t) = gen_town(5);
    impacts_agree(w, t);
}

#[test]
fn every_clause_kind_validates_enacts_and_is_described_on_the_tiny_world() {
    let (w, _, t) = tiny_town();
    every_kind_on(w, t);
}

#[test]
fn every_clause_kind_validates_enacts_and_is_described_on_a_generated_world() {
    let (w, t) = gen_town(3);
    sound(&w);
    every_kind_on(w, t);
}

// ------------------------------------------------------------------ the manual

fn examples_on(mut w: World) {
    let examples = law::manual_examples(&w);
    assert!(examples.len() >= 25, "only {} examples", examples.len());
    for e in &examples {
        let s = parse(&e.json);
        let errs = law::validate(&w, &s);
        assert!(errs.is_empty(), "example \"{}\" does not validate: {errs:#?}\n{}", e.what, e.json);
        assert_eq!(law::describe(&w, &s).len(), s.clauses.len());
    }
    // And each can be enacted (on its own copy of the town) and the town run on under it.
    for e in &examples {
        let mut v = w.clone();
        law::enact(&mut v, parse(&e.json), "decree");
        society::engine::run_days(&mut v, 1);
        sound(&v);
    }
    let m = law::manual(&w);
    w.slot += 1;
    assert!(m.contains("THE WORLD"));
}

#[test]
fn every_manual_example_validates_on_the_tiny_world() { let (w, _, _) = tiny_town(); examples_on(w); }

#[test]
fn every_manual_example_validates_on_a_generated_world() { let (w, _) = gen_town(5); examples_on(w); }

#[test]
fn the_manual_documents_every_variable_and_names_this_world() {
    let (w, _) = gen_town(7);
    let m = law::manual(&w);
    for (scope_name, vars) in [("town", scope::TOWN_VARS.to_vec()), ("person", scope::PERSON_VARS.to_vec()), ("household", scope::HOUSEHOLD_VARS.to_vec()), ("firm", scope::FIRM_VARS.to_vec()), ("parcel", scope::PARCEL_VARS.to_vec()), ("act", scope::ACT_VARS.to_vec()), ("place", scope::PLACE_VARS.to_vec()), ("district", scope::DISTRICT_VARS.to_vec())] {
        for v in vars { assert!(m.contains(&format!("`{v}` ")) && !m.contains(&format!("`{v}` ?")), "{scope_name}.{v} is not documented"); }
    }
    for k in CLAUSE_KINDS { assert!(m.contains(&format!("\"type\":\"{k}\"")), "clause {k} is not documented"); }
    for a in ALL_ACTIONS { assert!(m.contains(&format!("`{}`", a.name())), "action {} is not documented", a.name()); }
    for b in ALL_LEVY_BASES { assert!(m.contains(&format!("`{}`", b.name())), "levy base {} is not documented", b.name()); }
    for g in &w.codex.goods { assert!(m.contains(&g.name), "good {} missing from the glossary", g.name); }
    for p in &w.codex.practices { assert!(m.contains(&p.name)); }
    for r in &w.codex.recipes { assert!(m.contains(&r.name)); }
    for b in &w.codex.buildings { assert!(m.contains(&b.name)); }
    for t in &w.codex.techs { assert!(m.contains(&t.name)); }
    // About four characters to a token: a 100-good world's manual must fit a cached system prompt of ~25k tokens.
    let tokens = m.len() / 4;
    println!("manual for a default generated world: {} characters, about {tokens} tokens", m.len());
    assert!(tokens < 25_000, "the manual is {tokens} tokens");
}

// ------------------------------------------------------------------ names

#[test]
fn unknown_names_are_refused_with_the_nearest_real_ones() {
    let (w, t) = gen_town(9);
    let real = w.codex.goods[t.staple.ix()].name.clone();
    let typo = format!("{}x", &real[..real.len() - 1]);
    let s = statute("Typo", &[&format!(r#"{{"type":"conduct","action":"sell","when":{}}}"#, q(&format!("good == {}", q(&typo))))]);
    let errs = law::validate(&w, &s);
    assert!(errs.iter().any(|e| e.contains(&typo) && e.contains(&format!("\"{real}\""))), "{errs:#?}");
    // A misspelt variable, a preference, a district, an office and a status are all named in the refusal.
    let s = statute("Bad", &[
        r#"{"type":"conduct","action":"protest","who":"agee > 3"}"#,
        r#"{"type":"conduct","action":"protest","who":"temperance > 0.5"}"#,
        r#"{"type":"conduct","action":"protest","who":"district == \"Nroth\""}"#,
        r#"{"type":"status","name":"x","gain":[{"by":"appoint","by_office":"Soverign"}]}"#,
        r#"{"type":"conduct","action":"protest","who":"has(\"licenced\")"}"#,
        r#"{"type":"levy","base":"income","rate":"1.5"}"#,
        r#"{"type":"conduct","mode":"require","action":"buy"}"#,
    ]);
    let errs = law::validate(&w, &s).join("\n");
    for needle in ["\"age\"", "not on record", "\"North\"", "\"Sovereign\"", "licenced", "outside 0..1", "only attend_school"] { assert!(errs.contains(needle), "missing {needle} in:\n{errs}"); }
    let mut s = statute("Elsewhere", &[r#"{"type":"declaration","text":"x"}"#]);
    s.jurisdiction = "Sooth".into();
    assert!(law::validate(&w, &s).join(" ").contains("\"South\""));
}

// ------------------------------------------------------------------ conduct (ported from v1)

fn venue_place(w: &World, t: &Tiny) -> PlaceId { w.building(w.firm(t.venue).sites[0]).place }
fn consume(g: GoodId, place: PlaceId, value: f32) -> Act { Act::new(Action::Consume, place, value).good(g, 1.0, 1.0) }

#[test]
fn a_ban_on_a_vice_good_is_kept_or_broken_by_conscience_and_risk() {
    let (mut w, t) = gen_town(11);
    let c = &w.codex;
    let vice = c.goods.iter().filter(|g| g.class == GoodClass::Consumable).max_by(|a, b| a.vice.partial_cmp(&b.vice).unwrap()).unwrap().id;
    let other = c.goods.iter().find(|g| g.class == GoodClass::Consumable && g.id != vice).unwrap().id;
    let name = c.goods[vice.ix()].name.clone();
    let s = statute("The Abstinence Act", &[&format!(r#"{{"type":"conduct","action":"consume","when":{},"sanction":{{"fine":"5"}}}}"#, q(&format!("good == {}", q(&name))))]);
    let id = enact_valid(&mut w, s);
    let (a, b) = (w.adults_of(t.homes[2])[0], w.adults_of(t.homes[3])[0]);
    dutiful(&mut w, a, id);
    scofflaw(&mut w, b);
    let place = t.heart;
    assert_eq!(law::attempt(&mut w, a, &consume(vice, place, 2.0)), Verdict::Refrained(id));
    assert_eq!(w.person(a).wishes.len(), 1);
    assert!(near(w.person(a).felt.constrained, 2.0));
    assert_eq!(w.person(a).felt.slighted, 0.0, "a rule for everyone slights nobody");
    let v = law::attempt(&mut w, b, &consume(vice, place, 2.0));
    assert_eq!(v, Verdict::Violated(id));
    assert!(v.proceeds());
    let st = &w.statute(id).unwrap().stats;
    assert_eq!((st.refrained, st.offences, st.today_refrained, st.today_offences), (1, 1, 1, 1));
    // Other goods are untouched, and the scrupulous know what is forbidden.
    assert_eq!(law::attempt(&mut w, a, &consume(other, place, 2.0)), Verdict::Lawful);
    assert!(law::permitted(&w, a, &consume(other, place, 2.0)) && !law::permitted(&w, a, &consume(vice, place, 2.0)));
    assert_eq!(law::binding_ban(&w, a, &consume(vice, place, 2.0)).map(|r| r.statute), Some(id));
    // What it costs them is remembered and reckoned.
    assert!(law::direct_impact(&w, a, w.statute(id).unwrap()) < 0.0);
    assert!(near(law::direct_impact(&w, w.adults_of(t.homes[5])[0], w.statute(id).unwrap()), 0.0), "who never wanted it loses nothing");
    law::end_of_day(&mut w);
    assert!(near(w.statute(id).unwrap().stats.flout_rate, 0.1));
    w.slot += SLOTS_PER_DAY;
    law::start_of_day(&mut w);
    assert!(law::lived_impact(&w, a, id) < 0.0);
    sound(&w);
}

#[test]
fn a_rule_for_a_group_slights_those_it_bites_and_wishes_fold() {
    let (mut w, t, _) = tiny_town();
    let g = testkit::a_consumable(&w);
    let mut s = testkit::ban(Action::Consume, &format!("good == {}", q(&w.codex.goods[g.ix()].name)), 5.0);
    if let Clause::Conduct(c) = &mut s.clauses[0] { c.who = "sex == \"female\"".into(); }
    let id = law::enact(&mut w, s, "decree");
    dutiful(&mut w, t.keeper, id);
    dutiful(&mut w, t.owner, id);
    let place = venue_place(&w, &t);
    assert_eq!(law::attempt(&mut w, t.keeper, &consume(g, place, 3.0)), Verdict::Refrained(id));
    assert!(near(w.person(t.keeper).felt.slighted, 3.0));
    assert_eq!(law::attempt(&mut w, t.owner, &consume(g, place, 3.0)), Verdict::Lawful);
    // The felt cost of one thwarted act is capped; repeats within the hour fold into one wish.
    assert_eq!(law::attempt(&mut w, t.keeper, &consume(g, place, 50.0)), Verdict::Refrained(id));
    assert!(near(w.person(t.keeper).felt.constrained, 15.0));
    assert_eq!(w.person(t.keeper).wishes.len(), 1);
    for i in 0..120 {
        w.slot += 8;
        let act = if i % 2 == 0 { consume(g, place, 1.0) } else { Act::new(Action::Visit, t.heart, 0.0) };
        law::attempt(&mut w, t.owner, &act);
    }
    let wishes = &w.person(t.owner).wishes;
    assert_eq!(wishes.len(), 40);
    assert!(wishes.iter().filter(|x| x.value > 0.0).count() >= 30, "worthless occasions are forgotten first");
}

#[test]
fn a_district_curfew_binds_only_in_its_district_and_its_levy_only_its_people() {
    let (mut w, t, _) = tiny_town();
    let mut s = statute("North Curfew", &[r#"{"type":"conduct","action":"be_outside","when":"is_night","sanction":{"fine":"2"}}"#]);
    s.jurisdiction = "North".into();
    let id = enact_valid(&mut w, s);
    assert_eq!(w.statute(id).unwrap().jur, NORTH);
    w.slot = 23 * SLOTS_PER_HOUR; // 23:00 on the first day
    let (north_street, south_street) = (w.street_of(NORTH), w.street_of(SOUTH));
    for p in [t.owner, t.tenant] { dutiful(&mut w, p, id); }
    // A southerner out in the north at night is bound; a northerner out in the south is not.
    assert_eq!(law::attempt(&mut w, t.tenant, &Act::new(Action::BeOutside, north_street, 2.0)), Verdict::Refrained(id));
    assert_eq!(law::attempt(&mut w, t.owner, &Act::new(Action::BeOutside, south_street, 2.0)), Verdict::Lawful);
    w.slot = 12 * SLOTS_PER_HOUR;
    assert_eq!(law::attempt(&mut w, t.tenant, &Act::new(Action::BeOutside, north_street, 2.0)), Verdict::Lawful);
    // A district's levy falls on those who live there and is paid to the district.
    let mut tithe = statute("South Tithe", &[r#"{"type":"levy","base":"income","rate":"0.2"}"#]);
    tithe.jurisdiction = "South".into();
    let tid = enact_valid(&mut w, tithe);
    let (town_before, south_before) = (treasury(&w, TOWN), treasury(&w, SOUTH));
    assert!(near(law::pay_income(&mut w, Owner::Firm(t.works), t.tenant, 10.0, IncomeKind::Wage), 8.0));
    assert!(near(law::pay_income(&mut w, Owner::Firm(t.works), t.owner, 10.0, IncomeKind::Wage), 10.0));
    assert!(near(treasury(&w, SOUTH) - south_before, 2.0) && near(treasury(&w, TOWN), town_before));
    assert!(near(w.statute(tid).unwrap().stats.revenue, 2.0));
    assert!(near(w.person(t.tenant).income.tax, 2.0));
    assert!(near(law::direct_impact(&w, t.owner, w.statute(tid).unwrap()), 0.0));
    assert!(law::direct_impact(&w, t.tenant, w.statute(tid).unwrap()) < -0.5);
    sound(&w);
}

#[test]
fn duties_bind_are_shirked_and_tallied() {
    let (mut w, t, _) = tiny_town();
    let s = statute("Schooling", &[r#"{"type":"conduct","mode":"require","action":"attend_school","who":"age >= 6 && age < 14","sanction":{"fine":"3"}}"#,
        r#"{"type":"conduct","mode":"require","action":"attend","place":"square","when":"is_restday","sanction":{"fine":"1"}}"#]);
    let id = enact_valid(&mut w, s);
    let d = law::duty(&w, t.child, Action::AttendSchool).expect("the child is bound");
    assert_eq!(d.statute, id);
    assert!(law::duty(&w, t.owner, Action::AttendSchool).is_none());
    assert!(law::duty(&w, t.guest_child, Action::AttendSchool).is_none(), "a five-year-old is not of school age");
    dutiful(&mut w, t.owner, id);
    assert!(!law::would_shirk(&mut w, t.child, d, 1.0), "the child's dutiful father sends them");
    assert!(!law::duty_outcome(&mut w, t.child, d, true, 1.0));
    law::duty_outcome(&mut w, t.child, d, false, 1.0);
    let st = &w.statute(id).unwrap().stats;
    assert_eq!((st.refrained, st.offences), (1, 1));
    assert!(law::direct_impact(&w, t.owner, w.statute(id).unwrap()) <= 0.0);
}

#[test]
fn a_required_practice_binds_only_that_practice() {
    let (mut w, t, _) = tiny_town();
    let rite = w.codex.practices.iter().find(|p| p.name.contains("rite")).map(|p| p.id).unwrap_or(society::codex::PracticeId(8));
    let other = society::codex::PracticeId(0);
    let s = statute("The Rite", &[&format!(r#"{{"type":"conduct","mode":"require","action":"practise","when":{},"sanction":{{"fine":"1"}}}}"#, q(&format!("practice == {}", q(&w.codex.practices[rite.ix()].name))))]);
    enact_valid(&mut w, s);
    assert!(law::duty_to_practise(&w, t.owner, rite).is_some());
    assert!(law::duty_to_practise(&w, t.owner, other).is_none());
}

// ------------------------------------------------------------------ taxes

#[test]
fn a_progressive_income_tax_in_brackets_withholds_the_marginal_schedule() {
    let (mut w, t, _) = tiny_town();
    let s = statute("Income Tax", &[r#"{"type":"levy","base":"income","rate":"effective(income, [0, 5, 10], [0, 0.1, 0.3])","who":"is_adult"}"#]);
    let id = enact_valid(&mut w, s);
    // Usual income 8 a day: brackets give 0.1 x 3 = 0.3 of tax on 8, an effective rate of 3.75%.
    w.person_mut(t.tenant).income.avg = 8.0;
    let before = treasury(&w, TOWN);
    let net = law::pay_income(&mut w, Owner::Firm(t.works), t.tenant, 10.0, IncomeKind::Wage);
    assert!(near(net, 10.0 - 0.375), "net {net}");
    assert!(near(treasury(&w, TOWN) - before, 0.375));
    assert!(near(law::expected_tax(&w, t.tenant, 10.0, IncomeKind::Wage), 0.375));
    // Richer, a higher rate: on 20 a day the tax is 0.5 + 0.3 x 10 = 3.5, an effective 17.5%.
    w.person_mut(t.owner).income.avg = 20.0;
    assert!(near(law::expected_tax(&w, t.owner, 10.0, IncomeKind::Profit), 1.75));
    // Transfers are not income for this levy.
    assert!(near(law::expected_tax(&w, t.owner, 10.0, IncomeKind::Transfer), 0.0));
    assert!(w.statute(id).unwrap().stats.revenue > 0.0);
    sound(&w);
}

#[test]
fn evaders_hide_income_until_the_audit() {
    let (mut w, t, _) = tiny_town();
    let id = enact_valid(&mut w, statute("Wage Tax", &[r#"{"type":"levy","base":"wage","rate":"0.2"}"#]));
    scofflaw(&mut w, t.tenant);
    dutiful(&mut w, t.spouse, id);
    law::start_of_day(&mut w); // the first day of the week: choices to hide are made
    assert!(!w.person(t.tenant).fiscal.evading.is_empty(), "the fearless hide their wages");
    assert!(w.person(t.spouse).fiscal.evading.is_empty());
    let before = treasury(&w, TOWN);
    assert!(near(law::pay_income(&mut w, Owner::Firm(t.works), t.tenant, 10.0, IncomeKind::Wage), 10.0));
    assert!(near(treasury(&w, TOWN), before));
    assert!(near(w.person(t.tenant).fiscal.owed[0].2, 2.0));
    // A week on, the audit: nobody here is caught (the enforcers are stubs), so the tax is lost for good.
    w.slot += 7 * SLOTS_PER_DAY;
    law::start_of_day(&mut w);
    assert!(near(w.statute(id).unwrap().stats.evaded, 2.0));
}

#[test]
fn weekly_levies_on_land_heads_and_empty_dwellings() {
    let (mut w, t, _) = tiny_town();
    let id = enact_valid(&mut w, statute("Weekly Levies", &[
        r#"{"type":"levy","base":"land_value","rate":"0.01"}"#,
        r#"{"type":"levy","base":"head","rate":"2","who":"is_adult"}"#,
        r#"{"type":"levy","base":"vacancy","rate":"3"}"#,
    ]));
    for p in w.present() { dutiful(&mut w, p, id); }
    let owner_h = w.person(t.owner).household;
    let land: f32 = w.household(owner_h).holdings.parcels.iter().map(|p| w.parcel(*p).land_value).sum();
    let adults = w.adults_of(owner_h).len() as f32;
    let had = w.household(owner_h).money;
    let before = treasury(&w, TOWN);
    law::start_of_day(&mut w);
    // The owner's household: land at 1%, 2 a head for its adults, and 3 for the empty unit beside the tenants.
    let paid = had - w.household(owner_h).money;
    assert!(near(paid, land * 0.01 + 2.0 * adults + 3.0), "paid {paid}, land {land}");
    assert!(treasury(&w, TOWN) > before + paid - 0.01);
    assert!(w.statute(id).unwrap().stats.revenue > paid);
    // A firm that owns land pays its share from its till.
    assert!(w.firm(t.works).today.tax > 0.0);
    sound(&w);
}

#[test]
fn sales_tariffs_tolls_payrolls_and_estates_are_taxed() {
    let (mut w, t, town) = tiny_town();
    let good = q(&w.codex.goods[town.staple.ix()].name);
    let id = enact_valid(&mut w, parse(&format!(r#"{{"title":"Duties","clauses":[
        {{"type":"levy","base":"sale","good":{good},"rate":"0.1"}},
        {{"type":"levy","base":"import","good":{good},"rate":"0.3"}},
        {{"type":"levy","base":"toll","place":"gate","rate":"1"}},
        {{"type":"levy","base":"inheritance","rate":"amount > 200 ? 0.3 : 0"}},
        {{"type":"levy","base":"payroll","rate":"0.05"}}]}}"#)));
    let till = w.firm(t.works).cash;
    let place = w.building(w.firm(t.works).sites[0]).place;
    assert!(near(law::sale_tax(&mut w, t.works, town.staple, 20.0, place), 2.0));
    assert!(near(law::sale_tax_rate(&w, t.works, town.staple), 0.1));
    let material = testkit::a_material(&w);
    assert!(near(law::sale_tax(&mut w, t.works, material, 20.0, place), 0.0), "only the good named");
    assert!(near(law::tariff_rate(&w, true, town.staple), 0.3) && near(law::tariff_rate(&w, false, town.staple), 0.0));
    assert!(near(law::collect_tariff(&mut w, Owner::Firm(t.works), true, town.staple, 100.0), 30.0));
    assert!(near(law::payroll_tax(&mut w, t.works, 40.0), 2.0));
    assert!(near(till - w.firm(t.works).cash, 34.0));
    // A toll at the gate: the honest pay it, the fearless slip past.
    dutiful(&mut w, t.tenant, id);
    scofflaw(&mut w, t.idle);
    assert!(law::toll_due(&w, t.tenant, town.gate).is_some() && law::toll_due(&w, t.tenant, town.heart).is_none());
    assert!(near(law::toll(&mut w, t.tenant, town.gate), 1.0));
    assert!(near(law::toll(&mut w, t.idle, town.gate), 0.0));
    assert!(near(law::toll(&mut w, t.tenant, town.heart), 0.0));
    assert!(w.statute(id).unwrap().stats.offences >= 1);
    // Death duties: 30% of a large estate, from the dead person's household.
    let h = w.person(t.owner).household;
    let had = w.household(h).money;
    assert!(near(law::inheritance_tax(&mut w, t.owner, 300.0), 90.0));
    assert!(near(had - w.household(h).money, 90.0));
    assert!(near(law::inheritance_tax(&mut w, t.owner, 100.0), 0.0));
    sound(&w);
}

#[test]
fn a_profits_tax_takes_its_share_of_a_days_profit_and_a_reserve_binds_the_banks() {
    let (mut w, t, _) = tiny_town();
    assert_eq!(law::profit_tax(&mut w, t.works, 50.0), 0.0, "no levy, no tax");
    assert_eq!(law::reserve_floor(&w, t.bank), 0.0);
    let id = enact_valid(&mut w, parse(r#"{"title":"Profits and Banks","clauses":[
        {"type":"levy","base":"firm_profit","rate":"is_bank ? 0 : 0.2"},
        {"type":"reserve","ratio":"0.4","who":"is_bank"}]}"#));
    let (till, before) = (w.firm(t.works).cash, treasury(&w, TOWN));
    assert!(near(law::profit_tax(&mut w, t.works, 50.0), 10.0));
    assert!(near(till - w.firm(t.works).cash, 10.0) && near(treasury(&w, TOWN) - before, 10.0));
    assert!(near(w.firm(t.works).today.tax, 10.0), "booked against the day's profit");
    assert_eq!(law::profit_tax(&mut w, t.works, -5.0), 0.0, "a day at a loss pays nothing");
    assert_eq!(law::profit_tax(&mut w, t.bank, 50.0), 0.0, "as `who` and the rate say");
    // The reserve binds the bank and no other firm, and the bank lends nothing out of it.
    assert!(near(law::reserve_floor(&w, t.bank), 0.4) && law::reserve_floor(&w, t.works) == 0.0);
    let h = w.person(t.tenant).household;
    let cash = w.firm(t.bank).cash;
    let amount = w.household(h).money.min(100.0);
    let put = economy::deposit(&mut w, Owner::Household(h), t.bank, amount);
    assert!(put > 0.0);
    let lendable = w.firm(t.bank).cash - 0.4 * w.firm(t.bank).bank.as_ref().unwrap().owed();
    let asks_too_much = economy::loan_offer(&w, Owner::Firm(t.works), lendable + 1.0, None);
    assert!(asks_too_much.is_none_or(|(o, _)| o != Owner::Firm(t.bank)), "nothing lent out of the reserve (till {cash:.1} + {put:.1})");
    assert!(w.statute(id).is_some());
    sound(&w);
}

#[test]
fn a_transfer_from_a_short_treasury_is_paid_pro_rata_and_a_childs_to_the_head() {
    let (mut w, t, _) = tiny_town();
    let all = treasury(&w, TOWN);
    let kept = society::public::agencies_due(&w, TOWN);
    assert!(kept > 0.0 && kept < all, "the clerks are owed their day ({kept} of {all})");
    let id = enact_valid(&mut w, statute("Dole", &[r#"{"type":"transfer","amount":"100","period":"day"}"#]));
    law::start_of_day(&mut w);
    assert!(near(treasury(&w, TOWN), kept), "the treasury pays out all it has but what its own servants are owed");
    assert!(w.polity.jur(TOWN).shortfall_today > 0.0);
    assert!(near(w.statute(id).unwrap().stats.paid_out, all - kept));
    // The clerks are paid their day in full.
    let before = w.firm(t.agency).cash;
    society::public::start_of_day(&mut w);
    assert!(near(w.firm(t.agency).cash - before, kept), "{} {kept}", w.firm(t.agency).cash - before);
    // The children's share went to the head of their household.
    assert_eq!(w.person(t.child).income.transfer, 0.0);
    assert!(w.person(t.owner).income.transfer > w.person(t.spouse).income.transfer);
    assert!(w.person(t.owner).fiscal.short_today > 0.0);
    sound(&w);
}

#[test]
fn a_transfer_in_arrears_owes_what_it_could_not_pay_and_pays_it_when_it_can() {
    let (mut w, t, _) = tiny_town();
    let kept = society::public::agencies_due(&w, TOWN);
    let id = enact_valid(&mut w, statute("Dole", &[r#"{"type":"transfer","amount":"100","period":"day","shortfall":"arrears"}"#]));
    assert!(law::describe(&w, w.statute(id).unwrap()).concat().contains("arrears"), "the law says what becomes of a shortfall");
    law::start_of_day(&mut w);
    assert!(near(treasury(&w, TOWN), kept), "as much is paid as pro rata");
    let st = w.statute(id).unwrap().stats.clone();
    assert!(st.owed > st.paid_out + 1.0 && st.unpaid > 0.0, "owed {} paid {} unpaid {}", st.owed, st.paid_out, st.unpaid);
    let f = &w.person(t.owner).fiscal;
    let owed_back: f32 = f.arrears.iter().filter(|a| a.0 == id).map(|a| a.1).sum();
    let (a_day, got) = (f.owed_today, w.person(t.owner).income.transfer);
    assert!(f.short_today > 0.0 && near(f.deferred_today, f.short_today) && near(owed_back, f.short_today), "what was not paid is owed: {owed_back} of {}", f.short_today);
    // With the means to pay, the next payment brings the arrears with it, and nothing is owed after.
    w.mint(Owner::State(TOWN), 10_000.0, Door::Mint);
    law::start_of_day(&mut w);
    let f = &w.person(t.owner).fiscal;
    assert!(f.arrears.is_empty() && f.short_today == 0.0, "{:?}", f.arrears);
    assert!(near(w.person(t.owner).income.transfer - got, a_day + owed_back), "a day's due and what was owed: {} for {a_day} and {owed_back}", w.person(t.owner).income.transfer - got);
    sound(&w);
}

#[test]
fn a_stipend_its_levy_cannot_pay_for_is_reckoned_at_what_will_be_paid() {
    let (mut w, t, _) = tiny_town();
    // Nothing in the treasury's books to spare: what a levy on the town's small incomes would raise pays a part.
    let all = treasury(&w, TOWN);
    w.transfer(Owner::State(TOWN), Owner::Household(w.person(t.owner).household), all);
    let s = statute("Dole", &[r#"{"type":"transfer","amount":"100","period":"day"}"#, r#"{"type":"levy","base":"income","rate":"0.1"}"#]);
    let unpaid = law::expected_unpaid(&w, &s);
    assert!(unpaid > 0.5 && unpaid <= 1.0, "{unpaid}");
    // The first-order reading counts only what will be paid of the stipend, and the levy in full.
    let mut paid = s.clone();
    paid.stats.unpaid = unpaid;
    let levy = statute("Levy", &[r#"{"type":"levy","base":"income","rate":"0.1"}"#]);
    let (full, part, cost) = (law::direct_impact(&w, t.spouse, &s), law::direct_impact(&w, t.spouse, &paid), law::direct_impact(&w, t.spouse, &levy));
    assert!(near(part - cost, (1.0 - unpaid) * (full - cost)), "{part} of {full}, the levy {cost}");
    // With the means to pay it, nothing is expected to go unpaid; a statute with no transfer never is.
    w.mint(Owner::State(TOWN), 1_000_000.0, Door::Mint);
    assert_eq!(law::expected_unpaid(&w, &s), 0.0);
    assert_eq!(law::expected_unpaid(&w, &levy), 0.0);
}

/// Set the town's treasury to hold what its own servants are owed and `share` of a day's dues besides.
fn fund(w: &mut World, dues: f32, share: f32) {
    let target = public::agencies_due(w, TOWN) + share * dues;
    let have = treasury(w, TOWN);
    if have > target { let h = w.households[0].id; w.transfer(Owner::State(TOWN), Owner::Household(h), have - target); } else { w.mint(Owner::State(TOWN), target - have, Door::Mint); }
}

#[test]
fn a_promise_the_treasury_breaks_costs_trust_in_proportion_and_keeping_it_again_wins_some_back() {
    let (mut w0, t, _) = tiny_town();
    let id = enact_valid(&mut w0, statute("Dole", &[r#"{"type":"transfer","amount":"100","period":"day"}"#]));
    let dues = { let mut x = w0.clone(); fund(&mut x, 1.0e6, 1.0); law::start_of_day(&mut x); x.statute(id).unwrap().stats.owed };
    assert!(dues > 0.0);
    // The same day lived three times: the dole paid in full, half of it, none of it.
    let day = |share: f32| { let mut w = w0.clone(); fund(&mut w, dues, share); law::start_of_day(&mut w); society::life::end_of_day(&mut w); w };
    let (full, half, none) = (day(1.0), day(0.5), day(0.0));
    let (trust, let_down) = (|w: &World| w.person(t.owner).trust, |w: &World| w.person(t.owner).fiscal.let_down);
    assert_eq!(let_down(&full), 0.0);
    assert!(let_down(&half) > 0.0 && let_down(&none) > 1.8 * let_down(&half) && let_down(&none) < 2.2 * let_down(&half), "in proportion to what is missing: {} {}", let_down(&half), let_down(&none));
    assert!(trust(&none) < trust(&half) && trust(&half) < trust(&full), "{} {} {}", trust(&none), trust(&half), trust(&full));
    // The next day, paid in full again, part of what was lost comes back; left unpaid, more is lost.
    let next = |mut w: World, share: f32| { fund(&mut w, dues, share); law::start_of_day(&mut w); society::life::end_of_day(&mut w); w };
    let (kept, broken) = (next(none.clone(), 1.0), next(none.clone(), 0.0));
    assert!(let_down(&kept) < let_down(&none) && let_down(&broken) > let_down(&none), "{} {} {}", let_down(&kept), let_down(&none), let_down(&broken));
    assert!(trust(&kept) > trust(&broken) + 0.02, "{} {}", trust(&kept), trust(&broken));
}

// ------------------------------------------------------------------ prices

#[test]
fn a_price_ceiling_on_a_staple_and_a_floor_on_a_wage() {
    let (mut w, t, town) = tiny_town();
    let craft = testkit::a_craft(&w);
    let good = q(&w.codex.goods[town.staple.ix()].name);
    let craft_name = q(&w.codex.skills[craft.ix()].name);
    let id = enact_valid(&mut w, parse(&format!(r#"{{"title":"Fair Prices","clauses":[
        {{"type":"price","target":{good},"max":"1","sanction":{{"fine":"10"}}}},
        {{"type":"price","target":"wage","skill":{craft_name},"min":"1.5","who":"is_adult"}},
        {{"type":"subsidy","target":{good},"fraction":"0.5","who":"wealth_percentile < 101"}}]}}"#)));
    let place = venue_place(&w, &t);
    let b = law::price_bounds(&w, Priced::Good(town.staple), t.tenant, 1.5, place).expect("a ceiling");
    assert!(near(b.max, 1.0) && b.min == 0.0 && b.statute == id && b.clause == 0);
    assert!(law::price_bounds(&w, Priced::Good(testkit::a_material(&w)), t.tenant, 1.5, place).is_none());
    dutiful(&mut w, t.keeper, id);
    scofflaw(&mut w, t.owner);
    assert_eq!(law::price_breach(&mut w, t.keeper, &b, Priced::Good(town.staple), 1.5, 1.0, place), Verdict::Refrained(id));
    assert_eq!(law::price_breach(&mut w, t.owner, &b, Priced::Good(town.staple), 1.5, 1.0, place), Verdict::Violated(id));
    assert_eq!(law::price_breach(&mut w, t.owner, &b, Priced::Good(town.staple), 0.9, 1.0, place), Verdict::Lawful);
    let wb = law::price_bounds(&w, Priced::Wage(Some(craft)), t.spouse, 1.2, place).expect("a floor");
    assert!(near(wb.min, 1.5) && wb.max.is_infinite());
    assert!(law::price_bounds(&w, Priced::Wage(Some(w.codex.common)), t.spouse, 1.2, place).is_none(), "the floor is for one craft");
    assert!(law::price_bounds(&w, Priced::Wage(Some(craft)), t.child, 1.2, place).is_none(), "and for adults");
    // The subsidy pays half to the seller.
    assert!(near(law::subsidy_rate(&w, t.tenant, Priced::Good(town.staple)), 0.5));
    let till = w.firm(t.venue).cash;
    assert!(near(law::subsidy(&mut w, t.tenant, Priced::Good(town.staple), 4.0, Owner::Firm(t.venue)), 2.0));
    assert!(near(w.firm(t.venue).cash - till, 2.0));
    sound(&w);
}

#[test]
fn townspeople_with_coin_to_spare_lend_to_a_firm_short_of_it_unless_the_law_forbids_lending() {
    let (mut w, t, _) = tiny_town();
    economy::close_firm(&mut w, t.bank, "no bank in this town");
    let saver = w.person(t.owner).household;
    w.mint(Owner::Household(saver), 5000.0, Door::Mint);
    w.firm_mut(t.works).avg_profit = 40.0;
    economy::bank::rebuild_banks(&mut w);
    assert!(economy::loan_offer(&w, Owner::Firm(t.works), 50.0, None).is_none(), "only a firm's working coin is lent by townspeople");
    let loan = economy::bank::seek_loan(&mut w, Owner::Firm(t.works), 50.0, true).expect("someone with coin to spare lends");
    let l = w.loan(loan).clone();
    assert!(matches!(l.lender, Owner::Household(_)) && l.rate > 0.0 && near(l.principal, 50.0), "{l:?}");
    sound(&w);
    // A law against lending at all, and lenders who keep it: nobody lends.
    let id = enact_valid(&mut w, statute("No Lending", &[r#"{"type":"conduct","action":"lend","sanction":{"fine":"50"}}"#]));
    let people: Vec<PersonId> = w.persons.iter().map(|p| p.id).collect();
    for p in people { dutiful(&mut w, p, id); }
    economy::bank::rebuild_banks(&mut w);
    assert!(economy::bank::seek_loan(&mut w, Owner::Firm(t.works), 50.0, true).is_none());
    sound(&w);
}

#[test]
fn rent_control_an_interest_cap_and_a_reserve_requirement() {
    let (mut w, t, _) = tiny_town();
    let id = enact_valid(&mut w, statute("Tenants and Borrowers", &[
        r#"{"type":"price","target":"rent","max":"0.5","sanction":{"fine":"20"}}"#,
        r#"{"type":"price","target":"interest","max":"0.002","sanction":{"fine":"30"}}"#,
        r#"{"type":"conduct","action":"lend","when":"firm.is_bank && firm.cash - quantity < 0.2 * firm.deposits","sanction":{"fine":"50"}}"#,
    ]));
    let home = w.home_of(t.tenant).unwrap();
    let r = law::price_bounds(&w, Priced::Rent, t.tenant, 0.8, home).expect("rent is capped");
    assert!(near(r.max, 0.5) && r.clause == 0);
    let i = law::price_bounds(&w, Priced::Interest, t.tenant, 0.004, home).expect("interest is capped");
    assert!(near(i.max, 0.002) && i.clause == 1);
    // A bank lending more than its reserve allows breaks the rule; within it, it does not.
    let bank_place = w.building(w.firm(t.bank).sites[0]).place;
    let saver = Owner::Household(w.person(t.owner).household);
    economy::deposit(&mut w, saver, t.bank, 100.0);
    dutiful(&mut w, t.lender, id);
    let mut big = Act::new(Action::Lend, bank_place, 5.0).firm(t.bank);
    big.price = 0.001;
    big.quantity = w.firm(t.bank).cash - 5.0;
    let mut small = big.clone();
    small.quantity = 10.0;
    assert_eq!(law::attempt(&mut w, t.lender, &big), Verdict::Refrained(id));
    assert_eq!(law::attempt(&mut w, t.lender, &small), Verdict::Lawful);
    sound(&w);
}

#[test]
fn caps_on_owning_dwellings_and_on_holding_a_market() {
    let (mut w, t, town) = tiny_town();
    let id = enact_valid(&mut w, statute("Anti-Monopoly", &[
        r#"{"type":"conduct","action":"own_property","when":"units_owned > 3 && parcel.building_class == \"dwelling\"","sanction":{"fine":"100"}}"#,
        r#"{"type":"conduct","action":"sell","when":"share_of_market > 0.4","sanction":{"fine":"20"}}"#,
    ]));
    dutiful(&mut w, t.owner, id);
    let home = w.home_of(t.owner).unwrap();
    let parcel = w.building(w.place_building(home).unwrap()).parcel;
    let mut buy = Act::new(Action::OwnProperty, home, 10.0).parcel(parcel);
    buy.units_owned = 5;
    assert_eq!(law::attempt(&mut w, t.owner, &buy), Verdict::Refrained(id));
    buy.units_owned = 2;
    assert_eq!(law::attempt(&mut w, t.owner, &buy), Verdict::Lawful);
    let mut sell = economy::firm_act(&w, t.works, Action::Sell, w.firm(t.works).sites[0], Some(town.staple), None, 5.0);
    sell.share_of_market = 0.6;
    assert_eq!(law::attempt(&mut w, t.owner, &sell), Verdict::Refrained(id));
    sell.share_of_market = 0.2;
    assert_eq!(law::attempt(&mut w, t.owner, &sell), Verdict::Lawful);
}

#[test]
fn bribery_is_an_act_like_any_other() {
    let (mut w, t, _) = tiny_town();
    let id = enact_valid(&mut w, statute("Clean Hands", &[
        r#"{"type":"conduct","action":"bribe","sanction":{"fine":"amount * 3","jail_days":3}}"#,
        r#"{"type":"conduct","action":"take_bribe","sanction":{"fine":"amount * 5","add_status":"disgraced"}}"#,
        r#"{"type":"instrument","kind":"inspectors","count":2}"#,
    ]));
    dutiful(&mut w, t.owner, id);
    scofflaw(&mut w, t.official);
    let offer = Act::new(Action::Bribe, t.hall_place, 20.0).other(t.official).good(testkit::a_consumable(&w), 10.0, 1.0);
    assert_eq!(law::attempt(&mut w, t.owner, &offer), Verdict::Refrained(id));
    let take = Act::new(Action::TakeBribe, t.hall_place, 10.0).other(t.owner);
    assert_eq!(law::attempt(&mut w, t.official, &take), Verdict::Violated(id));
    assert_eq!(law::trail_for(&w, &offer), society::enforce::Trail::Seen, "the hall is public");
    assert!(w.polity.agencies.iter().any(|a| !a.dissolved && a.def.has_task(|t| matches!(t, Task::Inspect))), "the inspectors are an agency");
    assert!(w.status_ix("disgraced").is_some());
}

// ------------------------------------------------------------------ land

#[test]
fn a_zoning_ordinance_binds_building_and_use_through_the_cache() {
    let (mut w, t) = gen_town(13);
    let c = &w.codex;
    let (house, works_type) = (c.landmarks.house, w.building(w.firm(t.works).sites[0]).kind);
    let noisy = c.recipes.iter().filter(|r| c.nuisance_of(r.id) > 0.0).map(|r| r.id).next();
    let quiet = c.recipes.iter().find(|r| c.nuisance_of(r.id) == 0.0).map(|r| r.id).unwrap();
    let id = enact_valid(&mut w, statute("Zoning", &[
        r#"{"type":"zone","name":"Quiet quarter","where":"near(\"dwelling\", 8) >= 2","forbid":["works"],"nuisance_max":0.0}"#,
        r#"{"type":"zone","name":"Low town","where":"true","max_storeys":2}"#,
    ]));
    let lines = law::describe(&w, w.statute(id).unwrap());
    println!("{}", lines.join("\n"));
    let homes: Vec<ParcelId> = w.parcels.iter().filter(|p| p.building.is_some_and(|b| w.building(b).kind == house)).map(|p| p.id).collect();
    let inner = homes[homes.len() / 2];
    assert_eq!(w.parcel(inner).zone.zone, "Quiet quarter");
    assert_eq!(law::may_build(&w, inner, works_type, 1, 1), Err((id, 0)));
    assert!(law::may_build(&w, inner, house, 2, 1).is_ok());
    assert!(law::may_build(&w, inner, house, 3, 1).is_err(), "a height limit binds everywhere");
    if let Some(r) = noisy { assert!(law::may_use(&w, inner, r).is_err()); }
    assert!(law::may_use(&w, inner, quiet).is_ok());
    law::repeal(&mut w, id, "decree");
    assert!(w.parcel(inner).zone.is_free(), "the zones lift with the statute");
    sound(&w);
}

/// Districts drawn on a grid: are they each in one piece (plots within a road's width of each other)?
fn contiguous(w: &World, jur: JurId) -> bool {
    let ps: Vec<&Parcel> = w.parcels.iter().filter(|p| p.jur == jur).collect();
    if ps.is_empty() { return true; }
    let near = |a: &Rect, b: &Rect| a.x - 3 < b.x + b.w && b.x - 3 < a.x + a.w && a.y - 3 < b.y + b.h && b.y - 3 < a.y + a.h;
    let mut seen = vec![false; ps.len()];
    seen[0] = true;
    let mut stack = vec![0];
    while let Some(i) = stack.pop() { for j in 0..ps.len() { if !seen[j] && near(&ps[i].rect, &ps[j].rect) { seen[j] = true; stack.push(j); } } }
    seen.iter().all(|s| *s)
}
fn people_in(w: &World, jur: JurId) -> usize { w.persons.iter().filter(|p| p.present && w.home_jur_of(p.household) == Some(jur)).count() }
fn adult_majorities(w: &World, status: &str) -> usize {
    w.polity.districts().into_iter().filter(|d| {
        let adults: Vec<PersonId> = w.present_adults().into_iter().filter(|p| w.home_jur_of(w.person(*p).household) == Some(*d)).collect();
        let fav = adults.iter().filter(|p| has(w, **p, status)).count();
        fav * 2 > adults.len()
    }).count()
}

fn grid() -> (World, Town) { town_on(testkit::tiny_codex(), 21, 10, 8) }

#[test]
fn redistricting_by_rules_creates_and_dissolves_districts() {
    let (mut w, t) = grid();
    let mut local = statute("North Rule", &[r#"{"type":"conduct","action":"protest"}"#]);
    local.jurisdiction = "North".into();
    let local = law::enact(&mut w, local, "decree");
    let half = w.map.w / 2;
    let id = enact_valid(&mut w, statute("East and West", &[&format!(r#"{{"type":"districts","scheme":{{"kind":"assign","rules":[["x < {half}","West"],["true","East"]]}}}}"#)]));
    println!("{}", law::describe(&w, w.statute(id).unwrap()).join("\n"));
    let (west, east) = (w.polity.jur_by_name("West").unwrap(), w.polity.jur_by_name("East").unwrap());
    assert_eq!(w.polity.districts(), vec![west, east]);
    assert!(w.polity.jur_by_name("North").is_none() && w.polity.jur(t.north).dissolved && w.polity.jur(t.south).dissolved);
    assert!(w.parcels.iter().all(|p| (p.jur == west) == (p.rect.x < half)));
    assert!(!w.statute(local).unwrap().is_active(), "a dissolved district's statutes lapse");
    // Places follow the land; each new district has its streets.
    assert!(w.places.iter().all(|p| !w.polity.jur(p.jur).dissolved || p.kind == PlaceKind::Street));
    assert_ne!(w.street_of(west), w.street_of(east));
    let h = t.homes[0];
    assert!(w.home_jur_of(h) == Some(west) || w.home_jur_of(h) == Some(east));
    sound(&w);
}

#[test]
fn equal_districts_are_compact_contiguous_and_even() {
    let (mut w, _) = grid();
    enact_valid(&mut w, statute("Even Districts", &[r#"{"type":"districts","scheme":{"kind":"equal","count":4,"by":"people"}}"#]));
    let ds = w.polity.districts();
    assert_eq!(ds.len(), 4);
    let pops: Vec<usize> = ds.iter().map(|d| people_in(&w, *d)).collect();
    let mean = pops.iter().sum::<usize>() as f32 / 4.0;
    println!("equal districts: populations {pops:?}");
    for (d, p) in ds.iter().zip(&pops) {
        assert!((*p as f32 - mean).abs() <= mean * 0.3, "{pops:?}");
        assert!(contiguous(&w, *d), "district {} is in pieces", w.polity.jur_name(*d));
    }
    // The old districts keep their names where they overlap the new lines most.
    assert!(w.polity.jur_by_name("North").is_some() && w.polity.jur_by_name("South").is_some());
    sound(&w);
}

#[test]
fn drawn_districts_pack_and_crack_for_those_they_favour() {
    let (mut w, t) = grid();
    // Two households in five are "blue": a minority spread evenly over the town.
    for (i, h) in t.homes.iter().enumerate() {
        if i % 5 < 2 { for a in w.adults_of(*h) { law::set_status(&mut w, a, "blue", true); } }
    }
    let blue_share = w.present_adults().iter().filter(|p| has(&w, **p, "blue")).count() as f32 / w.present_adults().len() as f32;
    let mut even = w.clone();
    enact_valid(&mut even, statute("Even", &[r#"{"type":"districts","scheme":{"kind":"equal","count":4}}"#]));
    let fair = adult_majorities(&even, "blue");
    enact_valid(&mut w, statute("Partisan Map", &[r#"{"type":"districts","scheme":{"kind":"drawn","count":4,"favour":"has(\"blue\")"}}"#]));
    let drawn = adult_majorities(&w, "blue");
    let ds = w.polity.districts();
    let pops: Vec<usize> = ds.iter().map(|d| people_in(&w, *d)).collect();
    println!("blue are {:.0}% of adults: they carry {fair} of 4 even districts and {drawn} of 4 drawn ones (populations {pops:?})", blue_share * 100.0);
    assert_eq!(ds.len(), 4);
    assert!(drawn > fair && drawn >= 2, "a gerrymander should win the favoured more districts ({fair} -> {drawn})");
    let mean = pops.iter().sum::<usize>() as f32 / 4.0;
    for (d, p) in ds.iter().zip(&pops) {
        assert!(contiguous(&w, *d), "a drawn district is in pieces");
        assert!((*p as f32 - mean).abs() <= mean * 0.3, "{pops:?}");
    }
    sound(&w);
}

// ------------------------------------------------------------------ plans

#[test]
fn a_planned_sector_is_taken_into_state_hands_given_quotas_and_run_by_an_agency() {
    let (mut w, t) = gen_town(17);
    let c = &w.codex;
    let good = q(&c.goods[t.staple.ix()].name);
    let recipe = q(&c.recipes.iter().find(|r| r.outputs[0].0 == t.staple && c.recipe_known(r.id)).unwrap().name);
    let makes = q(&format!("makes({good})"));
    let s = parse(&format!(r#"{{"title":"The Planned Provision Act","clauses":[
        {{"type":"property","what":"firm","select":{makes},"to":{{"to":"state"}},"compensation":1.0}},
        {{"type":"plan","for":{makes},"good":{good},"quota":"stations * 30","price":"2","sanction":{{"fine":"50"}}}},
        {{"type":"agency","name":"Provision Board","staff":6,"budget":40,"tasks":[{{"task":"operate","recipes":[{recipe}],"pricing":{{"at":"cost"}}}},{{"task":"stock","good":{good},"target":200}},{{"task":"distribute","good":{good},"who":"homeless"}}]}}]}}"#));
    let maker = w.firm(t.works).principal();
    let paid_before = w.purse(maker);
    let id = enact_valid(&mut w, s);
    println!("{}", law::describe(&w, w.statute(id).unwrap()).join("\n"));
    assert!(matches!(w.firm(t.works).kind, FirmKind::Agency(j) if j == w.polity.town), "the maker is now the state's");
    assert!(w.purse(maker) > paid_before, "and its owners were paid for it");
    let orders = law::orders_for(&w, t.works);
    assert_eq!(orders.len(), 1);
    assert!(near(orders[0].quota, 30.0) && orders[0].price == Some(2.0) && orders[0].good == t.staple);
    let (_, cost) = law::plan_stakes(&w, t.works, &orders[0]);
    assert!(cost >= 50.0);
    law::plan_outcome(&mut w, t.works, &orders[0], 10.0);
    law::plan_outcome(&mut w, t.works, &orders[0], 40.0);
    let st = &w.statute(id).unwrap().stats;
    assert_eq!((st.offences, st.refrained), (1, 1));
    let board = w.polity.agency_by_name("Provision Board").expect("the board is founded").firm;
    assert_eq!(public::pricing_of(&w, board, t.staple), Some(Pricing::Cost));
    assert!(law::orders_for(&w, board).is_empty(), "the board makes nothing yet");
    sound(&w);
}

// ------------------------------------------------------------------ statuses and licences

#[test]
fn a_licence_is_offered_for_what_is_forbidden_without_it() {
    let (mut w, t, town) = tiny_town();
    let good = q(&w.codex.goods[town.staple.ix()].name);
    let id = enact_valid(&mut w, parse(&format!(r#"{{"title":"Licensing","clauses":[
        {{"type":"status","name":"licensed_seller","gain":[{{"by":"purchase","fee":"5","who":"is_adult"}}],"lose":[{{"by":"after_days","days":28}}]}},
        {{"type":"conduct","action":"sell","who":"!has(\"licensed_seller\")","when":{},"sanction":{{"fine":"20"}}}}]}}"#, q(&format!("good == {good}")))));
    let act = economy::firm_act(&w, t.works, Action::Sell, w.firm(t.works).sites[0], Some(town.staple), None, 4.0);
    assert!(!law::permitted(&w, t.owner, &act));
    let l = law::licence_for(&mut w, t.owner, &act).expect("a licence would make it lawful");
    assert!(near(l.fee, 5.0) && l.status == "licensed_seller" && l.statute == id);
    let before = treasury(&w, TOWN);
    assert!(law::buy_licence(&mut w, t.owner, &l));
    assert!(near(treasury(&w, TOWN) - before, 5.0));
    assert!(law::permitted(&w, t.owner, &act));
    assert!(law::licence_for(&mut w, t.owner, &act).is_none());
    // It lapses after its days.
    w.slot += 29 * SLOTS_PER_DAY;
    law::start_of_day(&mut w);
    assert!(!has(&w, t.owner, "licensed_seller"));
    // Holding it is worth to the seller what selling would have brought (from their remembered wishes).
    dutiful(&mut w, t.owner, id);
    law::attempt(&mut w, t.owner, &act);
    assert!(law::status_value(&w, t.owner, "licensed_seller") > 0.0);
}

#[test]
fn statuses_by_rule_by_lot_by_rank_by_birth_and_by_appointment() {
    let (mut w, t, _) = tiny_town();
    let id = enact_valid(&mut w, statute("Ranks", &[
        r#"{"type":"status","name":"elder_citizen","gain":[{"by":"auto","when":"is_elder"}],"lose":[{"by":"when","when":"jailed"}]}"#,
        r#"{"type":"status","name":"warden","gain":[{"by":"lottery","pool":"is_adult","count":2,"period":"week"}]}"#,
        r#"{"type":"status","name":"magnate","gain":[{"by":"rank","score":"wealth","top":1,"pool":"is_adult"},{"by":"birth"}]}"#,
        r#"{"type":"status","name":"herald","gain":[{"by":"appoint","by_office":"Sovereign","count":1}]}"#,
    ]));
    assert!(has(&w, t.elder, "elder_citizen") && !has(&w, t.owner, "elder_citizen"));
    assert_eq!(w.present().into_iter().filter(|p| has(&w, *p, "warden")).count(), 2);
    assert_eq!(w.present().into_iter().filter(|p| has(&w, *p, "magnate")).count(), 1);
    // The Sovereign is the player: the appointment waits for them.
    let pending = law::pending_appointments(&w).to_vec();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].status, "herald");
    assert!(law::resolve_appointment(&mut w, id, pending[0].clause, &[t.tenant, t.idle]).is_err(), "only one place");
    assert_eq!(law::resolve_appointment(&mut w, id, pending[0].clause, &[t.tenant]), Ok(1));
    assert!(has(&w, t.tenant, "herald") && law::pending_appointments(&w).is_empty());
    // A magnate's child is born one.
    let magnate = w.present().into_iter().find(|p| has(&w, *p, "magnate")).unwrap();
    let h = w.person(magnate).household;
    let home = w.home_place_of(h).unwrap_or(w.map.heart);
    let mut baby = Person::new(PersonId(0), "Baby", "X", Sex::Female, w.day(), h, home);
    baby.mother = Some(magnate);
    let b = w.add_person(baby);
    law::emit(&mut w, EventKind::Birth, b);
    assert!(has(&w, b, "magnate"));
    // Repealing the statute takes its statuses away.
    law::repeal(&mut w, id, "decree");
    assert!(!has(&w, t.elder, "elder_citizen") && !has(&w, t.tenant, "herald"));
}

// ------------------------------------------------------------------ event rules

#[test]
fn event_rules_fire_on_schedule_and_on_events() {
    let (mut w, t, _) = tiny_town();
    let id = enact_valid(&mut w, statute("Lottery and Grants", &[
        r#"{"type":"event","trigger":{"on":"schedule","period":"week","weekday":0,"hour":12},"condition":"treasury > 50","effects":[{"do":"pay","from":{"party":"treasury"},"to":{"party":"people","filter":"is_adult","pick":"random","n":1},"amount":"20"}]}"#,
        r#"{"type":"event","trigger":{"on":"event","event":"death"},"effects":[{"do":"pay","from":{"party":"treasury"},"to":{"party":"people","filter":"id == subject.spouse"},"amount":"30"},{"do":"set_status","whom":{"pick":"subject"},"status":"mourned"}]}"#,
    ]));
    let before = treasury(&w, TOWN);
    w.slot = 12 * SLOTS_PER_HOUR;
    law::on_slot(&mut w);
    assert!(near(before - treasury(&w, TOWN), 20.0));
    w.slot += 1;
    law::on_slot(&mut w);
    assert!(near(before - treasury(&w, TOWN), 20.0), "once at its hour");
    let widow_income = w.person(t.spouse).income.transfer;
    law::emit(&mut w, EventKind::Death, t.owner);
    assert!(near(w.person(t.spouse).income.transfer - widow_income, 30.0));
    assert!(has(&w, t.owner, "mourned"));
    assert!(w.statute(id).unwrap().stats.paid_out >= 50.0 - 0.01);
    sound(&w);
}

// ------------------------------------------------------------------ property

#[test]
fn let_dwellings_pass_to_their_tenants_and_a_seizure_nobody_will_carry_out_fails() {
    let (mut w, t, _) = tiny_town();
    let let_building = w.unit(t.let_unit).building;
    let let_parcel = w.building(let_building).parcel;
    let tenants = w.person(t.tenant).household;
    let charter = statute("Tenants' Charter", &[r#"{"type":"property","select":"building_class == \"dwelling\" && is_let","to":{"to":"occupants"},"compensation":0.5}"#]);
    // The landlord is dutiful toward the coming statute (it will have the next id).
    let next = law::next_id(&mut w);
    dutiful(&mut w, t.owner, next);
    let id = enact_valid(&mut w, charter);
    assert_eq!(id, next);
    assert_eq!(w.parcel(let_parcel).owner, Owner::Household(tenants));
    assert_eq!(w.building(let_building).owner, Owner::Household(tenants));
    // A landlord with no scruples, and nobody to make him give way, keeps what he has.
    let (mut v, t2, _) = tiny_town();
    scofflaw(&mut v, t2.owner);
    let charter = statute("Tenants' Charter", &[r#"{"type":"property","select":"building_class == \"dwelling\" && is_let","to":{"to":"occupants"},"compensation":0}"#]);
    let owner = v.parcel(let_parcel).owner;
    law::enact(&mut v, charter, "decree");
    assert_eq!(v.parcel(let_parcel).owner, owner, "the seizure failed");
    let sid = v.statutes.last().unwrap().id;
    let out = law::execute_transfer(&mut v, sid, Holding::Land, "building_class == \"dwelling\" && is_let", &Recipient::Occupants, 0.0, None);
    assert_eq!((out.matched, out.resisted), (1, 1));
    sound(&w);
    sound(&v);
}

// ------------------------------------------------------------------ the constitution

fn charter() -> Statute {
    parse(r#"{"title":"Charter","clauses":[
        {"type":"right","name":"assembly","protects":{"kind":"conduct","action":"protest","when":"!is_night"}},
        {"type":"right","name":"equal treatment","protects":{"kind":"equal","by":["sex"]}},
        {"type":"right","name":"due process","protects":{"kind":"process","court":"jury","max_fine":"10"}},
        {"type":"right","name":"no confiscatory tax","protects":{"kind":"levy_cap","base":"income","max_rate":"0.5"}},
        {"type":"right","name":"the vote","protects":{"kind":"franchise","who":"is_adult"}},
        {"type":"competence","of":"districts of Testhold","matters":[{"clause":"zone"},{"clause":"levy","about":"land_value"},{"clause":"conduct"}]}]}"#)
}

#[test]
fn a_competence_split_and_rights_that_later_statutes_offend() {
    let (mut w, t, _) = tiny_town();
    // A district's income tax made before the split lapses when competence is narrowed.
    let mut tithe = statute("North Tithe", &[r#"{"type":"levy","base":"income","rate":"0.1"}"#]);
    tithe.jurisdiction = "North".into();
    let tithe = law::enact(&mut w, tithe, "decree");
    let charter = enact_valid(&mut w, charter());
    assert!(!w.statute(tithe).unwrap().is_active(), "outside its level's competence it lapses");
    assert!(!law::competent(&w, NORTH, &clause(r#"{"type":"levy","base":"income","rate":"0.1"}"#)));
    assert!(law::competent(&w, NORTH, &clause(r#"{"type":"levy","base":"land_value","rate":"0.1"}"#)));
    assert!(law::competent(&w, TOWN, &clause(r#"{"type":"levy","base":"income","rate":"0.1"}"#)), "the town keeps the residue");
    let mut again = statute("North Tithe", &[r#"{"type":"levy","base":"income","rate":"0.1"}"#]);
    again.jurisdiction = "North".into();
    let errs = law::validate(&w, &again).join("\n");
    assert!(errs.contains("may not legislate"), "{errs}");
    // Each right refuses what offends it, naming it.
    let cases = [
        (r#"{"type":"conduct","action":"protest","sanction":{"fine":"5"}}"#, "assembly"),
        (r#"{"type":"conduct","action":"steal","who":"sex == \"male\"","sanction":{"fine":"5"}}"#, "equal treatment"),
        (r#"{"type":"conduct","action":"steal","sanction":{"fine":"5","jail_days":2}}"#, "due process"),
        (r#"{"type":"levy","base":"income","rate":"0.6"}"#, "no confiscatory tax"),
        (r#"{"type":"office","name":"Mayor","selection":{"by":"election","franchise":"is_adult && wealth > 100"}}"#, "the vote"),
    ];
    for (json, right) in cases {
        let s = statute("Offending", &[json]);
        let errs = law::validate(&w, &s).join("\n");
        assert!(errs.contains(&format!("\"{right}\"")), "{json} should offend {right}: {errs}");
        let o = law::offends(&w, &s);
        assert!(o.iter().any(|x| matches!(&x.ground, law::Ground::Right { name, statute, .. } if name == right && *statute == charter)), "{o:?}");
    }
    // What the rights leave alone passes.
    for json in [r#"{"type":"conduct","action":"protest","when":"is_night","sanction":{"fine":"5"}}"#, r#"{"type":"levy","base":"income","rate":"income > 20 ? 0.4 : 0.1"}"#, r#"{"type":"conduct","action":"steal","sanction":{"fine":"5"}}"#] {
        valid(&w, &statute("Lawful", &[json]));
    }
    // A statute in force that offends can be struck by a court, clause by clause.
    let ban = law::enact(&mut w, statute("Banned Marches", &[r#"{"type":"conduct","action":"protest","sanction":{"fine":"5"}}"#, r#"{"type":"conduct","action":"steal","sanction":{"fine":"5"}}"#]), "decree");
    assert_eq!(law::offends(&w, w.statute(ban).unwrap()).len(), 1);
    dutiful(&mut w, t.tenant, ban);
    assert_eq!(law::attempt(&mut w, t.tenant, &Act::new(Action::Protest, t.heart, 3.0)), Verdict::Refrained(ban));
    law::strike(&mut w, ban, Some(0), "the court");
    assert!(!w.statute(ban).unwrap().clause_binds(0) && w.statute(ban).unwrap().clause_binds(1));
    assert_eq!(law::attempt(&mut w, t.tenant, &Act::new(Action::Protest, t.heart, 3.0)), Verdict::Lawful);
    assert!(law::offends(&w, w.statute(ban).unwrap()).iter().all(|o| o.clause_ix == 0), "only the struck clause offended");
    assert!(law::describe(&w, w.statute(ban).unwrap())[0].starts_with("(Struck down"));
}

#[test]
fn the_new_zealand_and_united_states_frames_validate_and_enact() {
    let (mut w, _, _) = tiny_town();
    // The mixed-member house presumes a status of old families.
    w.status_ix_or_add("old_families");
    let nz = parse(r#"{
        "title": "The House Act",
        "clauses": [
            {"type": "status", "name": "second_roll", "gain": [{"by": "purchase", "fee": "0", "who": "has(\"old_families\")"}]},
            {"type": "body", "name": "House", "term_days": 84, "groups": [
                {"name": "general seats", "seats": 6, "selection": {"by": "election", "method": "plurality"}, "constituency": {"kind": "each_district", "seats_each": 1}, "roll": "!has(\"second_roll\")"},
                {"name": "second-roll seats", "seats": 2, "selection": {"by": "election", "method": "plurality"}, "constituency": {"kind": "named", "districts": ["North", "South"]}, "roll": "has(\"second_roll\")"},
                {"name": "list seats", "seats": 5, "compensatory": true,
                 "selection": {"by": "election", "method": {"proportional": {"formula": "sainte_lague", "threshold": 0.05, "waiver_seats": 1, "overhang": true}}}}
            ]},
            {"type": "office", "name": "First Minister", "powers": ["command", "appoint"], "selection": {"by": "appointment", "appointer": "House"},
             "removal": [{"step": "body", "name": "House"}], "removal_by": [{"who": "body", "name": "House"}], "may_dissolve": ["House"]},
            {"type": "conduct", "mode": "require", "action": "vote", "sanction": {"fine": "2"}},
            {"type": "conduct", "action": "found_party", "who": "!is_adult"}
        ]
    }"#);
    let mut v = w.clone();
    let id = enact_valid(&mut v, nz);
    println!("{}", law::describe(&v, v.statute(id).unwrap()).join("\n"));
    assert!(v.polity.body_by_name(TOWN, "House").is_some() && v.polity.office_by_name(TOWN, "First Minister").is_some());
    let us: Vec<Statute> = serde_json::from_str(r#"[
        {"title": "Of the Chambers", "clauses": [
            {"type": "body", "name": "House", "term_days": 56, "groups": [
                {"name": "members", "seats": 9, "reapportion_days": 280, "selection": {"by": "election", "method": "plurality"},
                 "constituency": {"kind": "apportioned", "by": "people", "min_each": 1, "single_member": true}}]},
            {"type": "body", "name": "Senate", "term_days": 168, "groups": [
                {"name": "senators", "seats": 6, "classes": 3, "selection": {"by": "election"}, "constituency": {"kind": "each_district", "seats_each": 2}}]}
        ]},
        {"title": "Of the Executive", "clauses": [
            {"type": "office", "name": "President", "powers": ["decree", "command", "pardon", "appoint"], "term_days": 112, "term_limit": 2,
             "decree_matters": [{"clause": "agency"}, {"clause": "unit"}, {"clause": "clerks"}],
             "selection": {"by": "indirect", "college": {"kind": "districts", "electors": "seats_in(\"House\") + seats_in(\"Senate\")", "winner_take_all": true, "method": "plurality"}},
             "removal": [{"step": "body", "name": "House"}, {"step": "body", "name": "Senate", "threshold": 0.667}], "removal_by": [{"who": "body", "name": "House"}]}
        ]},
        {"title": "Of the Courts", "clauses": [
            {"type": "body", "name": "Justices", "seats": 3, "term_days": 0, "selection": {"by": "appointment", "appointer": "President", "consent": ["Senate", 0.5]},
             "removal": [{"step": "body", "name": "House"}, {"step": "body", "name": "Senate", "threshold": 0.667}], "removal_by": [{"who": "body", "name": "House"}]},
            {"type": "court", "mode": "bench", "body": "Justices", "review": true}
        ]},
        {"title": "Of Lawmaking", "clauses": [
            {"type": "procedure", "proposers": [{"who": "body", "name": "House"}, {"who": "body", "name": "Senate"}],
             "steps": [{"step": "body", "name": "House"}, {"step": "body", "name": "Senate"}],
             "veto": {"office": "President", "overrides": [["House", 0.667], ["Senate", 0.667]]}},
            {"type": "procedure", "constitutional": true, "proposers": [{"who": "body", "name": "House"}, {"who": "body", "name": "Senate"}],
             "steps": [{"step": "body", "name": "House", "threshold": 0.667}, {"step": "body", "name": "Senate", "threshold": 0.667},
                       {"step": "districts", "share": 0.75, "by": {"kind": "body", "name": "Assembly"}}]}
        ]},
        {"title": "Of Rights", "clauses": [
            {"type": "right", "name": "assembly", "protects": {"kind": "conduct", "action": "protest", "when": "!is_night"}},
            {"type": "right", "name": "equal treatment", "protects": {"kind": "equal", "by": ["sex", "immigrant", "district"]}},
            {"type": "right", "name": "due process", "protects": {"kind": "process", "court": "jury", "max_fine": "10"}},
            {"type": "right", "name": "just compensation", "protects": {"kind": "property", "compensation": 1.0}},
            {"type": "right", "name": "no confiscatory tax", "protects": {"kind": "levy_cap", "base": "income", "max_rate": "0.5"}},
            {"type": "right", "name": "the vote", "protects": {"kind": "franchise", "who": "is_adult"}}
        ]},
        {"title": "Of the Town and its Districts", "clauses": [
            {"type": "competence", "of": "", "matters": [{"clause": "levy", "about": "import"}, {"clause": "levy", "about": "export"}, {"clause": "mint"}], "exclusive": true},
            {"type": "competence", "of": "districts of Testhold", "matters": [{"clause": "zone"}, {"clause": "levy", "about": "land_value"}, {"clause": "conduct"}]}
        ]}
    ]"#).unwrap();
    for s in us {
        let title = s.title.clone();
        let id = enact_valid(&mut w, s);
        println!("{title}:\n  {}", law::describe(&w, w.statute(id).unwrap()).join("\n  "));
    }
    assert!(w.polity.office_by_name(TOWN, "President").is_some() && w.polity.jur(TOWN).court.review);
    // Under the frame a district may zone but not tariff, and the town may not take without paying.
    assert!(law::competent(&w, NORTH, &clause(r#"{"type":"zone","name":"z","max_storeys":2}"#)));
    assert!(!law::competent(&w, NORTH, &clause(r#"{"type":"levy","base":"import","rate":"0.1"}"#)));
    let seizure = statute("Seizure", &[r#"{"type":"property","select":"is_public == false","to":{"to":"state"},"compensation":0.2}"#]);
    assert!(law::validate(&w, &seizure).join(" ").contains("just compensation"));
    sound(&w);
}

// ------------------------------------------------------------------ the book

#[test]
fn enactment_founds_agencies_and_courts_and_repeal_undoes_them() {
    let (mut w, _, _) = tiny_town();
    let court_before = w.polity.jur(TOWN).court.clone();
    let id = enact_valid(&mut w, statute("Institutions", &[
        r#"{"type":"unit","name":"Night Watch","staff":3,"commander":"Sovereign","shift":"night"}"#,
        r#"{"type":"clerks","count":2}"#,
        r#"{"type":"court","mode":"jury","size":5}"#,
        r#"{"type":"mint","amount":50}"#,
    ]));
    assert!(w.polity.squad_by_name("Night Watch").is_some());
    assert!(w.polity.agency_by_name("Night Watch").is_some() && w.polity.agency_by_name("Clerks of Testhold").is_some());
    assert_eq!(w.polity.jur(TOWN).court.mode.name(), "jury");
    assert!(near(w.flows.minted as f32, 50.0));
    law::repeal(&mut w, id, "decree");
    assert!(w.polity.squad_by_name("Night Watch").is_none() && w.polity.agency_by_name("Night Watch").is_none());
    assert!(w.polity.agency_by_name("Clerks of Testhold").is_none());
    assert_eq!(w.polity.jur(TOWN).court, court_before);
    assert!((w.coin() - w.flows.net()).abs() > 0.0);
    sound(&w);
}

#[test]
fn the_index_heals_after_a_load_and_after_hand_edits() {
    let (mut w, t, town) = tiny_town();
    let g = town.staple;
    let mut s = testkit::ban(Action::Consume, &format!("good == {}", q(&w.codex.goods[g.ix()].name)), 5.0);
    s.id = StatuteId(40);
    s.status = StatuteStatus::Active;
    w.statutes.push(s);
    dutiful(&mut w, t.owner, StatuteId(40));
    assert!(!law::permitted(&w, t.owner, &consume(g, t.heart, 1.0)), "a statute pushed by hand binds at once");
    assert_eq!(law::attempt(&mut w, t.owner, &consume(g, t.heart, 1.0)), Verdict::Refrained(StatuteId(40)));
    let text = serde_json::to_string(&w).unwrap();
    let mut back: World = serde_json::from_str(&text).unwrap();
    assert_eq!(law::attempt(&mut back, t.owner, &consume(g, t.heart, 1.0)), Verdict::Refrained(StatuteId(40)));
}

// ------------------------------------------------------------------ cost

#[test]
fn an_attempt_costs_microseconds() {
    let (mut w, t) = gen_town(19);
    // A busy statute book: bans on twenty goods and practices, a curfew, a few general rules.
    let c = &w.codex;
    let mut clauses: Vec<String> = c.goods.iter().filter(|g| g.class == GoodClass::Consumable).take(12).map(|g| format!(r#"{{"type":"conduct","action":"consume","when":{},"sanction":{{"fine":"5"}}}}"#, q(&format!("good == {} && hour > 20", q(&g.name))))).collect();
    clauses.extend(c.practices.iter().take(8).map(|p| format!(r#"{{"type":"conduct","action":"practise","who":"age < 18","when":{}}}"#, q(&format!("practice == {}", q(&p.name))))));
    clauses.push(r#"{"type":"conduct","action":"be_outside","who":"is_child","when":"is_night"}"#.into());
    clauses.push(r#"{"type":"conduct","action":"work","when":"hours_today >= 10"}"#.into());
    clauses.push(r#"{"type":"conduct","action":"buy","when":"price > 1000"}"#.into());
    let refs: Vec<&str> = clauses.iter().map(|s| s.as_str()).collect();
    law::enact(&mut w, statute("Busy Book", &refs), "decree");
    let people: Vec<PersonId> = w.present();
    let goods: Vec<GoodId> = w.codex.goods.iter().filter(|g| g.class == GoodClass::Consumable).map(|g| g.id).collect();
    let practices: Vec<society::codex::PracticeId> = w.codex.practices.iter().map(|p| p.id).collect();
    let n = 200_000;
    let start = std::time::Instant::now();
    let mut lawful = 0;
    for i in 0..n {
        let p = people[i % people.len()];
        let act = match i % 4 {
            0 => consume(goods[i % goods.len()], t.heart, 1.0),
            1 => Act::new(Action::Practise, t.heart, 1.0).practice(practices[i % practices.len()]),
            2 => Act::new(Action::Visit, t.heart, 0.5),
            _ => Act::new(Action::Buy, t.heart, 1.0).good(goods[i % goods.len()], 2.0, 1.0),
        };
        if i % 96 == 0 { w.slot += 1; }
        if law::attempt(&mut w, p, &act) == Verdict::Lawful { lawful += 1; }
    }
    let each = start.elapsed().as_secs_f64() * 1e6 / n as f64;
    println!("law::attempt: {each:.2} microseconds each over {n} acts by {} people against {} bans ({lawful} lawful)", people.len(), clauses.len());
    let limit = if cfg!(debug_assertions) { 400.0 } else { 25.0 };
    assert!(each < limit, "{each} microseconds an attempt");
}

// ------------------------------------------------------------------ agencies

#[test]
fn an_agency_enacted_again_is_updated_not_duplicated() {
    let (mut w, _t, _town) = tiny_town();
    let watch = r#"{"type":"agency","name":"Night Watch","staff":4,"budget":0,"tasks":[{"task":"enforce","bounty":0}]}"#;
    let before = w.polity.agencies.len();
    let a = enact_valid(&mut w, statute("Charter", &[watch]));
    let firm = w.polity.agencies.iter().find(|x| x.def.name == "Night Watch").unwrap().firm;
    let bigger = r#"{"type":"agency","name":"Night Watch","staff":6,"budget":0,"tasks":[{"task":"enforce","bounty":0}]}"#;
    let b = enact_valid(&mut w, statute("Watch Act", &[bigger]));
    assert_ne!(a, b);
    let same: Vec<_> = w.polity.agencies.iter().filter(|x| !x.dissolved && x.def.name == "Night Watch").collect();
    assert_eq!(same.len(), 1, "one watch, not two");
    assert_eq!(w.polity.agencies.len(), before + 1);
    assert_eq!(same[0].firm, firm);
    assert_eq!(same[0].def.staff, 6);
    assert_eq!(same[0].def.budget, 0.0, "a budget of 0 is left as written");
    assert!(law::repeal(&mut w, b, "decree"));
    let same: Vec<_> = w.polity.agencies.iter().filter(|x| !x.dissolved && x.def.name == "Night Watch").collect();
    assert_eq!(same.len(), 1, "the charter still founds it");
    assert_eq!(same[0].def.staff, 4, "as the charter writes it");
    sound(&w);
}


// ------------------------------------------------------------------ public borrowing

#[test]
fn a_borrowing_clause_goes_round_as_json_and_says_its_terms() {
    let (w, _, _) = tiny_town();
    let s = parse(r#"{"title":"Loans","clauses":[{"type":"borrow","label":"notes","limit":800,"rate":0.004,"term_weeks":6,"lenders":["banks","jurisdictions"],"compulsory":true,"on_shortfall":false,"amount":100,"period":"week","service":"last","on_default":"reschedule"}]}"#);
    valid(&w, &s);
    let back: Statute = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    match (&s.clauses[0], &back.clauses[0]) { (Clause::Borrow(a), Clause::Borrow(b)) => assert_eq!(a, b), _ => panic!("not a borrowing") }
    // Left out, the terms are the usual ones: on a shortfall, from residents, firms and banks, paid first, in arrears.
    let Clause::Borrow(d) = clause(r#"{"type":"borrow","limit":100,"rate":0.01}"#) else { panic!() };
    assert!(d.on_shortfall && !d.compulsory && d.term_weeks == 10.0 && d.lenders == vec![Lender::Residents, Lender::Firms, Lender::Banks] && d.service == DebtService::First && d.on_default == DebtDefault::Arrears);
    let text = law::describe(&w, &s).concat();
    for word in ["800", "forced loan", "6 weeks", "after its other outlays", "spread afresh"] { assert!(text.contains(word), "{word}: {text}"); }
    assert!(!law::validate(&w, &statute("Bad", &[r#"{"type":"borrow","limit":100,"rate":0.5}"#])).is_empty(), "a rate of half the debt a day is refused");
}

/// A town whose treasury holds only what its own servants are owed, with a dole it cannot pay, a lender with coin
/// to spare who would lend on almost any terms, and a law that lets it borrow.
fn borrowing_town(on_default: &str) -> (World, Tiny, StatuteId, StatuteId) { borrowing_town_for(on_default, 2) }
fn borrowing_town_for(on_default: &str, weeks: u32) -> (World, Tiny, StatuteId, StatuteId) {
    let (mut w, t, _) = tiny_town();
    let id = enact_valid(&mut w, statute("Dole", &[r#"{"type":"transfer","amount":"20","period":"day"}"#]));
    fund(&mut w, 0.0, 0.0);
    let h = w.person(t.owner).household;
    w.mint(Owner::Household(h), 50_000.0, Door::Mint);
    let x = w.person_mut(t.owner);
    x.prefs[Pref::Patience] = 1.0;
    x.prefs[Pref::Risk] = 1.0;
    x.trust = 1.0;
    let loans = enact_valid(&mut w, statute("Loans", &[&format!(r#"{{"type":"borrow","limit":5000,"rate":0.05,"term_weeks":{weeks},"lenders":["residents"],"on_default":{}}}"#, q(on_default))]));
    (w, t, id, loans)
}

#[test]
fn a_treasury_short_of_its_dues_borrows_from_willing_lenders_and_repays_them_with_interest() {
    let (mut w, t, dole, _) = borrowing_town("arrears");
    let h = w.person(t.owner).household;
    let coin = |w: &World| w.households.iter().map(|h| h.money).sum::<f32>() + w.polity.jurisdictions.iter().map(|j| j.treasury).sum::<f32>() + w.firms.iter().map(|f| f.cash).sum::<f32>();
    let before = coin(&w);
    law::start_of_day(&mut w);
    let st = w.statute(dole).unwrap().stats.clone();
    assert!(st.owed > 0.0 && near(st.paid_out, st.owed), "the dole is paid in full with borrowed coin: {} of {}", st.paid_out, st.owed);
    let debt = law::public_debt(&w, TOWN);
    assert!(debt > st.owed, "a week's worth is borrowed: {debt}");
    let note = w.polity.jur(TOWN).debts[0];
    let loan = w.loans[note.loan.ix()].clone();
    assert!(loan.lender == Owner::Household(h) && loan.borrower == Owner::State(TOWN) && loan.rate > 0.0 && loan.rate <= 0.05, "{loan:?}");
    assert!(w.households[h.ix()].loans.contains(&note.loan), "the lender holds the note");
    assert!(near(coin(&w), before), "no coin made or lost");
    // Funds come in; over the term the notes are paid off with their interest.
    w.mint(Owner::State(TOWN), 100_000.0, Door::Mint);
    let lent = loan.principal;
    let had = w.households[h.ix()].money + w.person(t.owner).income.transfer;
    for _ in 0..(3 * DAYS_PER_WEEK) {
        w.slot += SLOTS_PER_DAY;
        law::start_of_day(&mut w);
        society::economy::bank::accrue(&mut w);
    }
    assert!(w.loans[note.loan.ix()].closed, "repaid: {:?}", w.loans[note.loan.ix()]);
    assert_eq!(law::public_debt(&w, TOWN), 0.0);
    assert!(w.polity.jur(TOWN).debts.is_empty());
    let got = w.households[h.ix()].money + w.person(t.owner).income.transfer - had;
    assert!(got > lent, "the lender has back more than they lent: {got} for {lent}");
    assert_eq!(w.polity.jur(TOWN).credit.reneged, 0.0);
    sound(&w);
}

#[test]
fn a_treasury_that_cannot_pay_its_lenders_defaults_as_its_law_says_and_lenders_ask_more_after() {
    for rule in ["arrears", "partial"] {
        let (mut w, t, _, _) = borrowing_town(rule);
        let h = w.person(t.owner).household;
        law::start_of_day(&mut w);
        let note = w.polity.jur(TOWN).debts[0];
        let owed = law::public_debt(&w, TOWN);
        let risk_before = law::public_default_risk(&w, TOWN, Some(t.owner));
        // Nothing comes in, and nobody has more to lend: when the first payment falls due the treasury cannot meet it.
        let all = treasury(&w, TOWN);
        w.transfer(Owner::State(TOWN), Owner::Firm(t.works), all);
        let spare = w.households[h.ix()].money;
        w.transfer(Owner::Household(h), Owner::Firm(t.works), spare);
        let trust = w.person(t.owner).trust;
        for _ in 0..DAYS_PER_WEEK {
            w.slot += SLOTS_PER_DAY;
            law::start_of_day(&mut w);
            society::economy::bank::accrue(&mut w);
        }
        let l = w.loans[note.loan.ix()].clone();
        let j = w.polity.jur(TOWN);
        assert!(j.credit.reneged > 0.0, "{rule}: the failure is on its record");
        match rule {
            "arrears" => assert!(l.missed > 0 && !l.closed && l.principal + l.accrued > 0.9 * owed, "{rule}: still owed {l:?}"),
            _ => assert!(l.principal + l.accrued < 0.9 * owed, "{rule}: what it could not pay is written off: {l:?} of {owed}"),
        }
        let f = &w.person(t.owner).fiscal;
        assert!(f.short_today > 0.0 || f.let_down > 0.0 || w.person(t.owner).trust < trust, "{rule}: the lender feels it");
        // A record of failure (and debts it cannot carry) makes the next lender warier.
        assert!(law::public_default_risk(&w, TOWN, Some(t.owner)) > risk_before, "{rule}: risk {} after {}", law::public_default_risk(&w, TOWN, Some(t.owner)), risk_before);
        sound(&w);
    }
}

#[test]
fn a_forced_loan_takes_from_those_who_have_spare_and_owes_it_back() {
    let (mut w, t, _) = tiny_town();
    let h = w.person(t.owner).household;
    w.mint(Owner::Household(h), 10_000.0, Door::Mint);
    let had = w.households[h.ix()].money;
    let s = statute("Forced", &[r#"{"type":"borrow","limit":1000,"rate":0.001,"lenders":["residents"],"compulsory":true,"on_shortfall":false,"amount":1000,"period":"once"}"#]);
    // Lending against their will costs those with coin to spare, at first reading.
    assert!(law::direct_impact(&w, t.owner, &s) < 0.0);
    let id = enact_valid(&mut w, s);
    assert!(w.households[h.ix()].money < had, "they lent, like it or not");
    let debt = law::public_debt(&w, TOWN);
    assert!(debt > 999.0 && debt < 1000.5, "{debt}");
    assert!(w.polity.jur(TOWN).debts.iter().all(|d| d.statute == id && w.loans[d.loan.ix()].rate == 0.001));
    sound(&w);
}


#[test]
fn cutting_one_stipend_a_short_treasury_pays_pro_rata_raises_what_the_others_are_paid() {
    let (mut w, t, _) = tiny_town();
    let a = enact_valid(&mut w, statute("Dole", &[r#"{"type":"transfer","amount":"100","period":"day","who":"is_adult"}"#]));
    let b = enact_valid(&mut w, statute("Pension", &[r#"{"type":"transfer","amount":"60","period":"day"}"#]));
    // A few days of paying half of what is owed: each statute's claim and its share paid are on the books.
    let dues = { let mut x = w.clone(); fund(&mut x, 1.0e6, 1.0); law::start_of_day(&mut x); x.statute(a).unwrap().stats.owed + x.statute(b).unwrap().stats.owed };
    for _ in 0..6 { fund(&mut w, dues, 0.5); w.slot += SLOTS_PER_DAY; law::start_of_day(&mut w); }
    let (sa, sb) = (w.statute(a).unwrap().clone(), w.statute(b).unwrap().clone());
    assert!(sa.stats.unpaid > 0.3 && sb.stats.unpaid > 0.3 && sa.stats.owed_day > 0.0 && sb.stats.owed_day > 0.0, "{:?} {:?}", sa.stats, sb.stats);
    // Striking the dole: the owner loses what they are paid of it, and gains as much again of the pension's share.
    let repeal = statute("No dole", &[&format!(r#"{{"type":"repeal","statutes":[{}]}}"#, a.0)]);
    let lose = -law::direct_impact(&w, t.owner, &sa);
    let net = law::direct_impact(&w, t.owner, &repeal);
    assert!(net > -lose + 1.0, "the pension paid more fully counts: {net} against {lose} lost");
    // Read as it stands, the dole costs those it is not for what it takes of the pension.
    let child_of = w.members(w.person(t.owner).household).into_iter().find(|m| !w.is_adult(*m));
    if let Some(_c) = child_of { /* a child's pension is the owner's: counted through the head */ }
    // A new stipend the treasury cannot pay dilutes what the others are paid.
    let more = statute("More", &[r#"{"type":"transfer","amount":"500","period":"day","who":"is_elder"}"#]);
    let mut more_read = more.clone();
    more_read.stats.unpaid = law::expected_unpaid(&w, &more);
    if !w.persons.iter().any(|p| p.present && society::scope::person_bool(&w, "is_elder", p.id, false) && p.id == t.owner) {
        assert!(law::direct_impact(&w, t.owner, &more_read) < 0.0, "the owner, no elder, loses some of their pension's share");
    }
    sound(&w);
}

#[test]
fn a_note_in_arrears_falls_due_again_once() {
    let (mut w, t, _, _) = borrowing_town_for("arrears", 10);
    let h = w.person(t.owner).household;
    law::start_of_day(&mut w);
    let note = w.polity.jur(TOWN).debts[0];
    // Nobody left to lend, and the dole struck so that only the note draws on the treasury.
    let _ = h;
    for hh in w.households.iter().map(|x| (x.id, x.money)).collect::<Vec<_>>() { w.transfer(Owner::Household(hh.0), Owner::Firm(t.works), hh.1); }
    let all = treasury(&w, TOWN);
    w.transfer(Owner::State(TOWN), Owner::Firm(t.works), all);
    // (Nor any levy coming in on the day a payment falls due.)
    let gone: Vec<StatuteId> = w.statutes.iter().filter(|s| s.is_active() && (s.title == "Dole" || s.clauses.iter().any(|c| matches!(c, Clause::Levy(_))))).map(|s| s.id).collect();
    for id in gone { law::repeal(&mut w, id, "for the test"); }
    let weekly = w.loans[note.loan.ix()].weekly_due;
    let (mut owed_at, mut paid_at): (Vec<f32>, Vec<f32>) = (Vec::new(), Vec::new());
    for day in 1..=(2 * DAYS_PER_WEEK as i32) {
        w.slot += SLOTS_PER_DAY;
        // Before the first payment, half of it in the treasury; before the second, nothing.
        if day == DAYS_PER_WEEK as i32 { let need = weekly * 0.5 + public::agencies_due(&w, TOWN); let have = treasury(&w, TOWN); if need > have { w.mint(Owner::State(TOWN), need - have, Door::Mint); } }
        law::start_of_day(&mut w);
        society::economy::bank::accrue(&mut w);
        if day % DAYS_PER_WEEK as i32 == 0 { owed_at.push(w.polity.jur(TOWN).debts.iter().find(|d| d.loan == note.loan).map(|d| d.overdue).unwrap_or(0.0)); paid_at.push(w.polity.jur(TOWN).credit.serviced_today); }
    }
    assert!(owed_at[0] > 0.3 * weekly && owed_at[0] < 0.7 * weekly, "half the first payment overdue: {} of {weekly}", owed_at[0]);
    // The second week: its own part and what was overdue, once (not the whole first payment again), less what
    // was paid then.
    assert!((owed_at[1] - (weekly + owed_at[0] - paid_at[1])).abs() < 0.02 * weekly, "{} against {} + {} - {}", owed_at[1], weekly, owed_at[0], paid_at[1]);
    sound(&w);
}
