//! The law module through its public interface, on `testkit`'s tiny world and on towns stood up on generated
//! codices. The other modules are stubs while this is written (nobody is ever caught; the economy moves
//! nothing of its own accord), so these exercise the law's own logic, playing the neighbouring modules' parts
//! where needed.
use society::codex::gen::{self, GenOptions};
use society::codex::{BuildingClass, Codex, GoodClass, Want};
use society::law::{self, Verdict};
use society::polity::Actor;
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
    gov::apply_office(&mut w, town, &OfficeDef { name: "Sovereign".into(), powers: all, selection: Selection::Fixed, term_days: 0, term_limit: 0, salary: 0.0, eligibility: "is_adult".into(), holder: "player".into(), removal: vec![], removal_by: vec![], may_dissolve: vec![], decree_matters: vec![] }, None);
    let proc = ProcedureDef { constitutional: false, proposers: vec![Proposer::Office { name: "Sovereign".into() }], steps: vec![Step::Assent { office: "Sovereign".into() }], veto: None };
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
        ("agency", format!(r#"{{"type":"agency","name":"Granary","staff":3,"budget":20.0,"head":"Sovereign","tasks":[{{"task":"stock","good":{good},"target":200.0}},{{"task":"distribute","good":{good},"who":"housing == \"rough\""}},{{"task":"operate","recipes":[{recipe}],"pricing":{{"at":"set","price":"1"}}}},{{"task":"upkeep"}},{{"task":"build","count":2,"where":"is_vacant"}},{{"task":"lend","rate":0.002}},{{"task":"bank"}},{{"task":"enforce","bounty":2.0}},{{"task":"clerk"}},{{"task":"inspect"}},{{"task":"research","subject":{field}}}]}}"#)),
        ("plan", format!(r#"{{"type":"plan","for":{},"good":{good},"quota":"stations * 10","price":"2","sanction":{{"fine":"50"}}}}"#, q(&format!("makes({good})")))),
        ("competence", format!(r#"{{"type":"competence","of":{},"matters":[{{"clause":"zone"}},{{"clause":"levy","about":"land_value"}},{{"clause":"conduct"}}]}}"#, q(&format!("districts of {town}")))),
        ("right", r#"{"type":"right","name":"assembly","protects":{"kind":"conduct","action":"protest"}}"#.into()),
        ("repeal", "REPEAL".into()),
        ("abolish", r#"{"type":"abolish","name":"Reeve"}"#.into()),
    ];
    lines.into_iter().map(|(kind, json)| {
        if json == "REPEAL" {
            let id = w.statutes.iter().find(|s| s.is_active()).map(|s| s.id.0).unwrap_or(1);
            return statute("Of repeal", &[&format!(r#"{{"type":"repeal","statutes":[{id}]}}"#)]);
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
