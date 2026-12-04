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
fn a_transfer_from_a_short_treasury_is_paid_pro_rata_and_a_childs_to_the_head() {
    let (mut w, t, _) = tiny_town();
    let all = treasury(&w, TOWN);
    let id = enact_valid(&mut w, statute("Dole", &[r#"{"type":"transfer","amount":"100","period":"day"}"#]));
    law::start_of_day(&mut w);
    assert!(treasury(&w, TOWN) < 0.01, "the treasury pays out all it has");
    assert!(w.polity.jur(TOWN).shortfall_today > 0.0);
    assert!(near(w.statute(id).unwrap().stats.paid_out, all));
    // The children's share went to the head of their household.
    assert_eq!(w.person(t.child).income.transfer, 0.0);
    assert!(w.person(t.owner).income.transfer > w.person(t.spouse).income.transfer);
    assert!(w.person(t.owner).fiscal.short_today > 0.0);
    sound(&w);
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
