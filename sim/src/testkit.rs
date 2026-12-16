//! A tiny hand-built codex and world for unit tests. It uses no module's
//! generator, so every module can test against it on its own.
//!
//! Everything in it is as invented as a generated world's would be: the
//! names mean nothing. **Tests must not rely on them.** Find what you need by
//! property - `a_consumable(&w)`, `a_practice_for(&w, Want::Rest)`,
//! `a_recipe_making(&w, good)` - or through the handles in [`Tiny`], which
//! name roles in the test world (the owner, the tenant), not things of it.
//!
//! The codex ([`tiny_codex`]): nine goods (two raw, a material, two
//! consumables that answer the same want, a durable, a tool, two services),
//! ten recipes (one not yet known), eleven practices covering all eight
//! wants, nine building types (one not yet known), two crafts and common
//! labour, two resources, two seasons, one hazard, two fields and four techs
//! (two known).
//!
//! The world ([`tiny_world`]): the town "Testhold", a 40 x 40 map with a
//! crossing at its middle and two districts, North and South of the east-west
//! road. Fourteen parcels. Twelve people in five households:
//!
//!  * the owner's (North): owner, spouse, two children. Owns its home, a two-unit dwelling in the South (one
//!    unit let to the tenants, one empty), the works and a plot; owns and runs the firm `works`.
//!  * the tenants' (South): the tenant and their partner, who holds two engagements. They lease.
//!  * the keeper's (South): the keeper, who owns and runs the firm `venue`, and an elder. Owns its home.
//!  * the guests' (South): an adult with no engagement and a small child, staying with the keeper's household.
//!  * the official's (North): one engaged by the town's agency, one who owns and runs the bank. Owns its home.
//!
//! Four firms: `works` (private; makes and sells goods at three sites), `venue` (private; sells two services),
//! `agency` (the town's clerks, in the hall), `bank` (private; takes deposits; leases an office in the hall).
//! One office, "Sovereign", held by the player with every power, who alone makes law. The clock stands at
//! 06:00 on day 0, everyone at home.
use crate::codex::*;
use crate::polity::*;
use crate::statute::{Action, AgencyDef, Clause, Conduct, Mode, OfficeDef, Power, ProcedureDef, Proposer, Sanction, Selection, Statute, Step, Task};
use crate::types::*;
use crate::{economy, housing, public};

pub const TOWN: JurId = JurId(0);
pub const NORTH: JurId = JurId(1);
pub const SOUTH: JurId = JurId(2);

// ------------------------------------------------------------------ codex

fn good(id: u16, name: &str, gloss: &str, class: GoodClass, tier: u8, base_price: f32, taste: Taste) -> GoodDef {
    let lasting = matches!(class, GoodClass::Durable | GoodClass::Tool);
    GoodDef {
        id: GoodId(id), name: name.into(), gloss: gloss.into(), unit: "measure".into(), class, tier, bulk: if class == GoodClass::Service { 0.0 } else { 1.0 },
        perish: if class == GoodClass::Consumable { 0.05 } else { 0.0 }, life_days: if lasting { 200.0 } else { 0.0 }, taste, vice: 0.0, effects: Vec::new(),
        outside_price: base_price * 1.2, tradeable: class != GoodClass::Service, labour_hours: base_price, base_price, glyph: Glyph { shape: id as u8, hue: id * 37, tone: 3, mark: 0 },
    }
}
fn recipe(id: u16, name: &str, building: u16, inputs: &[(u16, f32)], labour: &[(u16, f32)], outputs: &[(u16, f32)]) -> Recipe {
    Recipe {
        id: RecipeId(id), name: name.into(), building: BuildingTypeId(building), site: None, inputs: inputs.iter().map(|(g, q)| (GoodId(*g), *q)).collect(), tools: Vec::new(),
        labour: labour.iter().map(|(s, h)| (SkillId(*s), *h)).collect(), outputs: outputs.iter().map(|(g, q)| (GoodId(*g), *q)).collect(), overhead_hours: 1.0, season: vec![1.0, 1.0], nuisance: Vec::new(), tech: None,
    }
}
fn practice(id: u16, name: &str, venue: Venue, company: Company, inputs: &[(u16, f32)], slots: u8, yields: &[(Want, f32)], hours: (f32, f32)) -> Practice {
    Practice {
        id: PracticeId(id), name: name.into(), did: format!("did {name}"), doing: format!("At {name}"), venue, company, inputs: inputs.iter().map(|(g, q)| (GoodId(*g), *q)).collect(), kit: Vec::new(), slots,
        yields: yields.to_vec(), taste: [0.0; TASTE_DIMS], vice: 0.0, from_hour: hours.0, to_hour: hours.1, seasons: Vec::new(), rest_day_only: false, rite: false, min_age: 0.0, max_age: 200.0,
        teaches: None, effects: Vec::new(), tech: None,
    }
}
fn building(id: u16, name: &str, class: BuildingClass, units_per_10: f32, quality: f32) -> BuildingType {
    BuildingType {
        id: BuildingTypeId(id), name: name.into(), gloss: format!("a {name}"), class, min_size: (3, 3), max_size: (10, 10), max_storeys: 1, units_per_10,
        materials: vec![(GoodId(2), 2.0)], build_hours: 30.0, builder: SkillId(0), upkeep: 0.1, serves: Vec::new(), reach: 0, quality, tech: None, style: [id as u8, 1, 2, 3, 4, 5],
    }
}

/// The tiny codex. See the module comment for what it holds; find things in it by property.
pub fn tiny_codex() -> Codex {
    use BuildingClass as B;
    use GoodClass as G;
    let goods = vec![
        good(0, "vell", "a pale root", G::Raw, 0, 0.4, [0.0; 4]),
        good(1, "korrin", "a grey reed", G::Raw, 0, 0.45, [0.0; 4]),
        good(2, "thassel", "pressed reed-fibre", G::Material, 1, 3.0, [0.0; 4]),
        good(3, "brannoc", "a root loaf", G::Consumable, 1, 1.2, [0.6, 0.1, -0.2, 0.0]),
        good(4, "ushk", "a reed porridge", G::Consumable, 1, 0.6, [-0.5, 0.3, 0.2, 0.0]),
        good(5, "pellam", "a woven mat", G::Durable, 2, 10.0, [0.1, 0.1, 0.1, 0.1]),
        good(6, "drave", "a pressing-frame", G::Tool, 2, 14.0, [0.0; 4]),
        good(7, "selm", "a seat at a gathering", G::Service, 1, 0.4, [0.2, -0.4, 0.5, 0.0]),
        good(8, "tirra", "a tending of the sick", G::Service, 1, 0.6, [0.0; 4]),
    ];
    let resources = vec![
        ResourceDef { id: ResourceId(0), name: "dunloam".into(), gloss: "a dark soil".into(), abundance: 0.2, patchiness: 0.4, ground: 0.2, renewal: 4.0, glyph: Glyph::default() },
        ResourceDef { id: ResourceId(1), name: "mirefen".into(), gloss: "a bed of reeds".into(), abundance: 0.1, patchiness: 0.7, ground: -0.6, renewal: 3.0, glyph: Glyph::default() },
    ];
    let skills = vec![
        SkillDef { id: SkillId(0), name: "toil".into(), role: "hand".into(), learn_days: 0.0, bookish: 0.0 },
        SkillDef { id: SkillId(1), name: "pressing".into(), role: "presser".into(), learn_days: 40.0, bookish: 0.1 },
        SkillDef { id: SkillId(2), name: "tending".into(), role: "tender".into(), learn_days: 80.0, bookish: 0.7 },
    ];
    // Building types: 0 cot, 1 longhouse, 2 plot, 3 presshouse, 4 gatherhall, 5 moothall, 6 wardroom, 7 meetground, 8 watchstone.
    let mut recipes = vec![
        recipe(0, "digging vell", 2, &[], &[(0, 2.0)], &[(0, 6.0)]),
        recipe(1, "cutting korrin", 2, &[], &[(0, 2.0)], &[(1, 5.0)]),
        recipe(2, "pressing thassel", 3, &[(1, 2.0)], &[(1, 1.5), (0, 0.5)], &[(2, 1.0)]),
        recipe(3, "baking brannoc", 3, &[(0, 2.0)], &[(0, 1.0)], &[(3, 3.0)]),
        recipe(4, "stewing ushk", 3, &[(1, 1.0)], &[(0, 0.5)], &[(4, 2.0)]),
        recipe(5, "weaving pellam", 3, &[(2, 2.0)], &[(1, 3.0)], &[(5, 1.0)]),
        recipe(6, "framing a drave", 3, &[(2, 3.0)], &[(1, 4.0)], &[(6, 1.0)]),
        recipe(7, "keeping the gathering", 4, &[(4, 0.2)], &[(0, 1.0)], &[(7, 6.0)]),
        recipe(8, "tending the sick", 4, &[], &[(2, 1.0)], &[(8, 2.0)]),
        recipe(9, "double-pressing", 3, &[(1, 3.0)], &[(1, 2.0)], &[(2, 2.0)]),
    ];
    recipes[0].site = Some((ResourceId(0), 1.0));
    recipes[0].season = vec![1.2, 0.6];
    recipes[1].site = Some((ResourceId(1), 1.0));
    recipes[1].season = vec![0.8, 1.1];
    recipes[2].tools = vec![(GoodId(6), 1.0)];
    recipes[2].tech = Some(TechId(1));
    recipes[2].nuisance = vec![Effect::Amenity { factor: 0.9 }];
    recipes[9].tech = Some(TechId(2));
    let any = (0.0, 24.0);
    let mut practices = vec![
        practice(0, "a loaf of brannoc", Venue::Home, Company::Household, &[(3, 1.0)], 2, &[(Want::Sustenance, 35.0)], any),
        practice(1, "a bowl of ushk", Venue::Home, Company::Household, &[(4, 1.0)], 2, &[(Want::Sustenance, 30.0)], any),
        practice(2, "a night's sleep", Venue::Home, Company::Alone, &[], 30, &[(Want::Rest, 70.0)], (20.0, 2.0)),
        practice(3, "an evening at the gathering", Venue::At(BuildingTypeId(4)), Company::Crowd, &[(7, 1.0)], 8, &[(Want::Company, 30.0), (Want::Diversion, 25.0)], (17.0, 22.0)),
        practice(4, "a turn about the meetground", Venue::Outdoors, Company::Friends, &[], 4, &[(Want::Diversion, 15.0), (Want::Health, 2.0)], (7.0, 20.0)),
        practice(5, "a call on friends", Venue::Visit, Company::Friends, &[], 6, &[(Want::Company, 25.0)], (10.0, 21.0)),
        practice(6, "a tending", Venue::At(BuildingTypeId(4)), Company::Alone, &[(8, 1.0)], 4, &[(Want::Health, 25.0)], (8.0, 18.0)),
        practice(7, "an hour on the pellam", Venue::Home, Company::Alone, &[], 4, &[(Want::Comfort, 20.0), (Want::Rest, 5.0)], any),
        practice(8, "the brightening rite", Venue::Outdoors, Company::Crowd, &[], 8, &[(Want::Standing, 20.0), (Want::Company, 15.0), (Want::Safety, 5.0)], (9.0, 13.0)),
        practice(9, "barring the door", Venue::Home, Company::Alone, &[], 1, &[(Want::Safety, 15.0)], (18.0, 23.0)),
        practice(10, "a pressing lesson", Venue::At(BuildingTypeId(5)), Company::Crowd, &[], 8, &[(Want::Standing, 5.0)], (9.0, 15.0)),
    ];
    practices[0].taste = goods[3].taste;
    practices[1].taste = goods[4].taste;
    practices[6].effects = vec![Effect::Heal { points: 5.0 }];
    practices[7].kit = vec![GoodId(5)];
    practices[8].rite = true;
    practices[8].rest_day_only = true;
    practices[8].seasons = vec![SeasonId(0)];
    practices[10].teaches = Some((SkillId(1), 0.5));
    practices[10].min_age = 8.0;
    practices[10].max_age = 30.0;
    let mut buildings = vec![
        building(0, "cot", B::Dwelling, 0.5, 0.6),
        building(1, "longhouse", B::Dwelling, 1.0, 0.45),
        building(2, "plot", B::Ground, 0.5, 0.0),
        building(3, "presshouse", B::Works, 1.5, 0.0),
        building(4, "gatherhall", B::Venue, 1.0, 0.0),
        building(5, "moothall", B::Hall, 1.0, 0.0),
        building(6, "wardroom", B::Hall, 0.5, 0.0),
        building(7, "meetground", B::Infra, 0.0, 0.0),
        building(8, "watchstone", B::Infra, 0.0, 0.0),
    ];
    buildings[7].serves = vec![Effect::Amenity { factor: 1.1 }];
    buildings[7].reach = 12;
    buildings[8].serves = vec![Effect::Watch { factor: 1.5 }];
    buildings[8].reach = 10;
    buildings[8].tech = Some(TechId(3));
    let fields = vec![
        FieldDef { id: FieldId(0), name: "rootlore".into(), gloss: "the study of what grows".into(), scholars: SkillId(2) },
        FieldDef { id: FieldId(1), name: "framecraft".into(), gloss: "the study of pressing and frames".into(), scholars: SkillId(1) },
    ];
    let tech = |id: u16, name: &str, field: u16, requires: &[u16], cost: f32, grants: Vec<TechGrant>| TechDef {
        id: TechId(id), name: name.into(), gloss: format!("what {name} teaches"), field: FieldId(field), requires: requires.iter().map(|t| TechId(*t)).collect(), cost, guess: cost * 1.5, grants, clarity: 0.5, materials: vec![(GoodId(2), 0.1)], progress: 0.0,
    };
    let techs = vec![
        tech(0, "the long furrow", 0, &[], 10.0, vec![TechGrant::Yield { recipe: RecipeId(0), factor: 1.1 }]),
        tech(1, "reed-binding", 1, &[], 10.0, vec![TechGrant::Recipe { recipe: RecipeId(2) }]),
        tech(2, "deep pressing", 1, &[1], 30.0, vec![TechGrant::Recipe { recipe: RecipeId(9) }, TechGrant::Capability { capability: Capability::Storeys, levels: 1 }]),
        tech(3, "the still watch", 0, &[2], 60.0, vec![TechGrant::Building { building: BuildingTypeId(8) }, TechGrant::Shield { hazard: HazardId(0), factor: 0.5 }, TechGrant::Standing { effect: Effect::Keeping { factor: 0.9 } }]),
    ];
    let hazards = vec![HazardDef { id: HazardId(0), name: "greyrot".into(), gloss: "a blight of the root-beds".into(), kind: HazardKind::Blight, chance: vec![0.0, 0.0015], severity: 0.5, days: 5, strikes: vec![ResourceId(0)], below: 0.0, deranges: Vec::new() }];
    let seasons = vec![
        SeasonDef { id: SeasonId(0), name: "brightening".into(), start: 0, days: 182, harshness: 0.2, going: 1.0 },
        SeasonDef { id: SeasonId(1), name: "dimming".into(), start: 182, days: 182, harshness: -0.5, going: 0.8 },
    ];
    let words = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let culture = Culture {
        weekdays: words(&["onesday", "twosday", "midsday", "foursday", "fivesday", "sixtide", "stillday"]), rest_days: vec![6], coin: "sken".into(), people_name: "holders".into(),
        tongue: Tongue { onsets: words(&["v", "k", "th", "br", "d", "m", "s", "t"]), vowels: words(&["a", "e", "o", "u", "i"]), codas: words(&["n", "l", "sh", "k"]), given_a: words(&["a", "en", "is"]), given_b: words(&["o", "an", "ek"]), family: words(&["im", "ow", "ary"]), place: words(&["hold", "fen"]), role: words(&["er"]) },
        rise: 6.0, work_from: 8.0, work_to: 16.0, sup: 18.0, meals: 3, meal: 0.0,
    };
    let outside = Outside { name: "the fen-barges".into(), every_days: 7, stay_days: 2, capacity: 50.0, buy: 0.6, sell: 1.6 };
    let mut yield_of = vec![1.0; recipes.len()];
    yield_of[0] = 1.1;
    Codex {
        seed: 7, goods, resources, skills, recipes, practices, buildings, fields, techs, hazards, seasons, culture, outside,
        known: vec![true, true, false, false], capability: [0; N_CAPABILITY], yield_of, thrift_of: Vec::new(), common: SkillId(0),
        landmarks: Landmarks { house: BuildingTypeId(0), hall: BuildingTypeId(5), watch_house: BuildingTypeId(6), market: BuildingTypeId(7), square: BuildingTypeId(7), green: BuildingTypeId(7), school: BuildingTypeId(5), store: BuildingTypeId(3) },
        founding: vec![(RecipeId(0), 40.0), (RecipeId(1), 30.0), (RecipeId(2), 15.0), (RecipeId(3), 20.0), (RecipeId(4), 15.0), (RecipeId(5), 6.0), (RecipeId(6), 2.0), (RecipeId(7), 12.0), (RecipeId(8), 4.0)],
        base_wage: 1.0,
        want_fall: crate::life::WANT_FALL,
        lending: None,
    }
}

// ------------------------------------------------------- finding by property

fn first_good(w: &World, class: GoodClass) -> GoodId { w.codex.goods.iter().find(|g| g.class == class).map(|g| g.id).expect("the codex has a good of every class") }
/// A consumable good.
pub fn a_consumable(w: &World) -> GoodId { first_good(w, GoodClass::Consumable) }
pub fn a_raw(w: &World) -> GoodId { first_good(w, GoodClass::Raw) }
pub fn a_material(w: &World) -> GoodId { first_good(w, GoodClass::Material) }
pub fn a_durable(w: &World) -> GoodId { first_good(w, GoodClass::Durable) }
pub fn a_tool(w: &World) -> GoodId { first_good(w, GoodClass::Tool) }
pub fn a_service(w: &World) -> GoodId { first_good(w, GoodClass::Service) }
/// Two consumables that are substitutes: each is the input of a known practice answering the same want.
pub fn substitutes(w: &World) -> (GoodId, GoodId, Want) {
    let c = &w.codex;
    let eaten: Vec<(GoodId, Want)> = c.practices.iter().filter(|p| c.practice_known(p.id) && p.inputs.len() == 1 && c.good(p.inputs[0].0).class == GoodClass::Consumable).flat_map(|p| p.yields.iter().map(move |(want, _)| (p.inputs[0].0, *want))).collect();
    for (i, (a, wa)) in eaten.iter().enumerate() { for (b, wb) in &eaten[i + 1..] { if a != b && wa == wb { return (*a, *b, *wa); } } }
    panic!("the codex has two consumables answering one want")
}
/// A known practice that answers a want (the one that yields most of it).
pub fn a_practice_for(w: &World, want: Want) -> PracticeId {
    let c = &w.codex;
    let got = |p: &Practice| p.yields.iter().filter(|(x, _)| *x == want).map(|(_, v)| *v).sum::<f32>();
    c.practices.iter().filter(|p| c.practice_known(p.id) && got(p) > 0.0).max_by(|a, b| got(a).partial_cmp(&got(b)).unwrap()).map(|p| p.id).expect("every want has a known practice")
}
/// A known recipe whose outputs include a good.
pub fn a_recipe_making(w: &World, good: GoodId) -> Option<RecipeId> { w.codex.recipes.iter().find(|r| w.codex.recipe_known(r.id) && r.outputs.iter().any(|(g, _)| *g == good)).map(|r| r.id) }
/// A known building type of a class.
pub fn a_building_of(w: &World, class: BuildingClass) -> BuildingTypeId { w.codex.buildings.iter().find(|b| b.class == class && w.codex.building_known(b.id)).map(|b| b.id).expect("the codex has a known building of that class") }
/// A craft that is not common labour.
pub fn a_craft(w: &World) -> SkillId { w.codex.skills.iter().find(|s| s.id != w.codex.common).map(|s| s.id).expect("the codex has a craft") }

/// A simple statute for tests: forbid `action` for everyone when `when` holds (act scope), with a fine.
pub fn ban(action: Action, when: &str, fine: f32) -> Statute {
    Statute::draft(&format!("Ban on {}", action.name()), vec![Clause::Conduct(Conduct { label: String::new(), mode: Mode::Forbid, action, who: "true".into(), when: when.into(), place: String::new(), hours_per_week: 0.0, sanction: Sanction { fine: fine.to_string(), ..Default::default() } })])
}

// ------------------------------------------------------------------ world

/// Handles on the notable things in [`tiny_world`]: roles in the test world, not things of its codex.
pub struct Tiny {
    /// The open place at the crossing (a square: outdoors, public).
    pub heart: PlaceId,
    /// The town's hall and its lock-up (both in the North, both the town's).
    pub hall_place: PlaceId,
    pub watch_place: PlaceId,
    /// A parcel with nothing on it, owned by the town (South).
    pub vacant_parcel: ParcelId,
    /// The dwelling unit the tenants lease, and the empty one beside it.
    pub let_unit: UnitId,
    pub spare_unit: UnitId,
    pub works: FirmId,
    pub venue: FirmId,
    pub agency: FirmId,
    pub bank: FirmId,
    /// The owner's household: owner (who runs `works`), spouse (engaged there in a craft), two children.
    pub owner: PersonId,
    pub spouse: PersonId,
    pub child: PersonId,
    pub child2: PersonId,
    /// The tenants: one engaged at `works`; their partner, who holds two engagements (`works` mornings, `venue` evenings).
    pub tenant: PersonId,
    pub two_jobs: PersonId,
    /// The keeper (who runs `venue`) and an elder.
    pub keeper: PersonId,
    pub elder: PersonId,
    /// The guests of the keeper's household: an adult with no engagement, and a small child.
    pub idle: PersonId,
    pub guest_child: PersonId,
    /// One engaged by `agency`; one who owns and runs `bank`.
    pub official: PersonId,
    pub lender: PersonId,
    pub sovereign: OfficeId,
}

fn person(w: &mut World, name: &str, hh: HouseholdId, sex: Sex, age: f32) -> PersonId {
    let surname = w.households[hh.ix()].name.clone();
    let home = w.home_place_of(hh).unwrap_or(w.map.heart);
    let birth = w.day() - (age * DAYS_PER_YEAR as f32) as i32;
    let mut p = Person::new(PersonId(0), name, &surname, sex, birth, hh, home);
    p.education = if age >= ADULT_AGE { 0.5 } else { 0.1 };
    p.income.avg = if age >= ADULT_AGE { 8.0 } else { 0.0 };
    p.taste = [0.1, 0.0, -0.1, 0.0];
    w.add_person(p)
}

/// Build the tiny world. The clock stands at 06:00 on day 0 (the first day of the week).
pub fn tiny_world() -> (World, Tiny) {
    let mut w = World::new(tiny_codex(), 7);
    w.town_name = "Testhold".into();
    w.settings.population = 12;

    // ---- the polity: the town, two districts, the Sovereign.
    let sovereign_proc = ProcedureDef { constitutional: false, proposers: vec![Proposer::Office { name: "Sovereign".into() }], steps: vec![Step::Assent { office: "Sovereign".into() }], veto: None, matters: Vec::new() };
    w.polity.add_jurisdiction("Testhold", None);
    w.polity.add_jurisdiction("North", Some(TOWN));
    w.polity.add_jurisdiction("South", Some(TOWN));
    w.polity.jurisdictions[0].treasury = 300.0;
    w.polity.jurisdictions[0].procedure = sovereign_proc.clone();
    w.polity.jurisdictions[0].amend = ProcedureDef { constitutional: true, ..sovereign_proc };
    w.polity.offices.push(Office {
        id: OfficeId(0), jur: TOWN,
        def: OfficeDef { name: "Sovereign".into(), powers: vec![Power::Decree, Power::Command, Power::Pardon, Power::Judge, Power::Appoint], selection: Selection::Fixed, term_days: 0, term_limit: 0, salary: 0.0, eligibility: "is_adult".into(), holder: "player".into(), removal: Vec::new(), removal_by: Vec::new(), may_dissolve: Vec::new(), decree_matters: Vec::new(), regent: String::new(), serves_with: String::new() },
        holder: Some(Actor::Player), since_day: 0, term_ends: None, abolished: false, created_by: None, served: vec![(Actor::Player, 1)],
    });
    w.polity.next_bill = 1;

    // ---- the map: a crossing of two roads; North is above the east-west road.
    w.map = Map::blank(40, 40);
    w.map.lay_road((0, 20), (39, 20), 200);
    w.map.lay_road((20, 0), (20, 39), 150);
    w.map.centre = (20, 20);
    for y in 30..40 { for x in 30..40 { let i = w.map.ix(x, y).unwrap(); w.map.ground[i] = ground::WET; w.map.height[i] = -60; } }
    let heart = w.add_place(PlaceKind::Square, "the Crossing", (20, 20), Rect::new(19, 19, 3, 3), NORTH, true, true);
    let street_n = w.add_place(PlaceKind::Street, "the North streets", (20, 17), Rect::new(0, 0, 40, 20), NORTH, true, true);
    let street_s = w.add_place(PlaceKind::Street, "the South streets", (20, 23), Rect::new(0, 21, 40, 19), SOUTH, true, true);
    let gate = w.add_place(PlaceKind::Gate, "the West Gate", (0, 20), Rect::new(0, 20, 1, 1), NORTH, true, true);
    w.add_place(PlaceKind::Wilds, "the Fen", (34, 34), Rect::new(30, 30, 10, 10), SOUTH, true, true);
    w.map.heart = heart;
    w.map.streets = vec![(NORTH, street_n), (SOUTH, street_s)];
    w.map.gates = vec![gate];

    // ---- households (before parcels, so that land can be given to them).
    let h_owner = w.add_household("Veshk");
    let h_tenant = w.add_household("Orrim");
    let h_keeper = w.add_household("Dunnel");
    let h_guest = w.add_household("Kessary");
    let h_official = w.add_household("Marowe");
    for (h, coin) in [(h_owner, 400.0), (h_tenant, 40.0), (h_keeper, 180.0), (h_guest, 12.0), (h_official, 250.0)] { w.mint(Owner::Household(h), coin, Door::Mint); }
    w.flows = Flows::default(); // the founding coin is where the count begins
    let works = economy::found_firm(&mut w, "Veshk Pressings", FirmKind::Private, vec![(Owner::Household(h_owner), 1.0)], None);

    // ---- parcels and what stands on them. North parcels open south onto the road; South parcels open north.
    let (house, row, plot, press, gather, hall, ward, ground_t) = (BuildingTypeId(0), BuildingTypeId(1), BuildingTypeId(2), BuildingTypeId(3), BuildingTypeId(4), BuildingTypeId(5), BuildingTypeId(6), BuildingTypeId(7));
    let lot = |w: &mut World, x: i32, north: bool, width: i32, owner: Owner, kind: Option<BuildingTypeId>, name: &str| -> (ParcelId, Option<BuildingId>) {
        let (y, jur) = if north { (15, NORTH) } else { (21, SOUTH) };
        let p = w.add_parcel(Rect::new(x, y, width, 5), jur, owner);
        w.parcels[p.ix()].door = (x + width / 2, if north { 19 } else { 21 });
        w.parcels[p.ix()].land_value = 4.0 * width as f32;
        (p, kind.and_then(|k| w.add_building(k, p, name, 1)))
    };
    let state = Owner::State(TOWN);
    let (_, b_owner_home) = lot(&mut w, 2, true, 4, Owner::Household(h_owner), Some(house), "the Veshk cot");
    let (_, b_official_home) = lot(&mut w, 7, true, 4, Owner::Household(h_official), Some(house), "the Marowe cot");
    let (_, b_press) = lot(&mut w, 12, true, 4, Owner::Household(h_owner), Some(press), "the Veshk presshouse");
    let (p_rootbed, b_rootbed) = lot(&mut w, 22, true, 6, Owner::Household(h_owner), Some(plot), "the root-beds");
    let (_, b_hall) = lot(&mut w, 29, true, 4, state, Some(hall), "the Moothall");
    let (_, b_ward) = lot(&mut w, 34, true, 4, state, Some(ward), "the Wardroom");
    let (_, b_row) = lot(&mut w, 2, false, 4, Owner::Household(h_owner), Some(row), "the Veshk longhouse");
    let (_, b_keeper_home) = lot(&mut w, 7, false, 4, Owner::Household(h_keeper), Some(house), "the Dunnel cot");
    let (_, b_gather) = lot(&mut w, 12, false, 4, Owner::Household(h_keeper), Some(gather), "the Dunnel gatherhall");
    let (p_reedbed, b_reedbed) = lot(&mut w, 22, false, 6, Owner::Firm(works), Some(plot), "the reed-beds");
    lot(&mut w, 29, false, 4, state, Some(ground_t), "the Meetground");
    let (vacant_parcel, _) = lot(&mut w, 34, false, 4, state, None, "");
    let stray = w.add_parcel(Rect::new(15, 28, 4, 4), SOUTH, Owner::None);
    w.parcels[stray.ix()].land_value = 6.0;
    let far = w.add_parcel(Rect::new(31, 31, 6, 6), SOUTH, Owner::None);
    w.parcels[p_rootbed.ix()].resources.push(Deposit { res: ResourceId(0), amount: 80.0, cap: 100.0 });
    w.parcels[p_reedbed.ix()].resources.push(Deposit { res: ResourceId(1), amount: 60.0, cap: 80.0 });
    w.parcels[far.ix()].resources.push(Deposit { res: ResourceId(1), amount: 200.0, cap: 200.0 });
    let (b_owner_home, b_official_home, b_press, b_rootbed, b_hall, b_ward, b_row, b_keeper_home, b_gather, b_reedbed) =
        (b_owner_home.unwrap(), b_official_home.unwrap(), b_press.unwrap(), b_rootbed.unwrap(), b_hall.unwrap(), b_ward.unwrap(), b_row.unwrap(), b_keeper_home.unwrap(), b_gather.unwrap(), b_reedbed.unwrap());
    let (hall_place, watch_place) = (w.building(b_hall).place, w.building(b_ward).place);

    // ---- how each household is housed.
    let unit_of = |w: &World, b: BuildingId, i: usize| w.building(b).units[i];
    for (h, b) in [(h_owner, b_owner_home), (h_official, b_official_home), (h_keeper, b_keeper_home)] {
        let u = unit_of(&w, b, 0);
        assert!(housing::move_in(&mut w, h, u, None));
    }
    let (let_unit, spare_unit) = (unit_of(&w, b_row, 0), unit_of(&w, b_row, 1));
    assert!(housing::move_in(&mut w, h_tenant, let_unit, Some(0.8)));
    w.units[spare_unit.ix()].tenure = Tenure::Vacant;
    w.units[spare_unit.ix()].ask = 0.9;
    w.housing.to_let.push(spare_unit);
    assert!(housing::take_in(&mut w, h_keeper, h_guest));

    // ---- people.
    let owner = person(&mut w, "Tavo", h_owner, Sex::Male, 40.0);
    let spouse = person(&mut w, "Brisa", h_owner, Sex::Female, 38.0);
    let child = person(&mut w, "Kel", h_owner, Sex::Male, 12.0);
    let child2 = person(&mut w, "Sada", h_owner, Sex::Female, 7.0);
    let tenant = person(&mut w, "Dume", h_tenant, Sex::Male, 31.0);
    let two_jobs = person(&mut w, "Thena", h_tenant, Sex::Female, 29.0);
    let keeper = person(&mut w, "Moka", h_keeper, Sex::Female, 45.0);
    let elder = person(&mut w, "Vuto", h_keeper, Sex::Male, 68.0);
    let idle = person(&mut w, "Sek", h_guest, Sex::Male, 27.0);
    let guest_child = person(&mut w, "Bria", h_guest, Sex::Female, 5.0);
    let official = person(&mut w, "Teso", h_official, Sex::Male, 35.0);
    let lender = person(&mut w, "Kuna", h_official, Sex::Female, 50.0);
    for (a, b) in [(owner, spouse), (tenant, two_jobs), (official, lender)] { w.persons[a.ix()].spouse = Some(b); w.persons[b.ix()].spouse = Some(a); }
    for kid in [child, child2] { w.persons[kid.ix()].mother = Some(spouse); w.persons[kid.ix()].father = Some(owner); w.persons[spouse.ix()].children.push(kid); w.persons[owner.ix()].children.push(kid); }
    w.persons[keeper.ix()].father = Some(elder);
    w.persons[elder.ix()].children.push(keeper);
    w.persons[guest_child.ix()].father = Some(idle);
    w.persons[idle.ix()].children.push(guest_child);
    for (a, b) in [(owner, keeper), (spouse, two_jobs), (tenant, idle), (keeper, idle), (official, owner)] { w.persons[a.ix()].befriend(b, 0.6); w.persons[b.ix()].befriend(a, 0.6); }
    w.persons[spouse.ix()].skills = vec![(SkillId(1), 0.7)];
    w.persons[owner.ix()].skills = vec![(SkillId(1), 0.5)];
    w.persons[elder.ix()].skills = vec![(SkillId(2), 0.8)];
    w.persons[keeper.ix()].skills = vec![(SkillId(2), 0.4)];

    // ---- firms: premises, lines, stock, prices, staff.
    let (common, craft) = (SkillId(0), SkillId(1));
    let weekdays = 0b0011111;
    let day_shift = Terms::Standing { days: weekdays, from: 32, slots: 32 }; // 08:00-16:00
    for b in [b_press, b_rootbed, b_reedbed] { economy::take_site(&mut w, works, b); }
    for (r, site, stations) in [(3, b_press, 1), (2, b_press, 1), (4, b_press, 1), (5, b_press, 1), (0, b_rootbed, 2), (1, b_reedbed, 1)] { economy::add_line(&mut w, works, RecipeId(r), site, stations).expect("the works' lines fit their sites"); }
    w.transfer(Owner::Household(h_owner), Owner::Firm(works), 150.0);
    for (g, q) in [(0, 20.0), (1, 20.0), (2, 6.0), (3, 10.0), (4, 10.0), (5, 1.0), (6, 2.0)] { economy::give_firm_stock(&mut w, works, GoodId(g), q); }
    for g in [2u16, 3, 4, 5] { let p = w.codex.good(GoodId(g)).base_price; w.firms[works.ix()].set_price(GoodId(g), p); }
    w.firms[works.ix()].set_wage(common, 1.0);
    w.firms[works.ix()].set_wage(craft, 1.6);
    assert!(economy::engage(&mut w, works, owner, common, day_shift, 0.0, true));
    assert!(economy::engage(&mut w, works, spouse, craft, day_shift, 1.6, false));
    assert!(economy::engage(&mut w, works, tenant, common, day_shift, 1.0, false));
    assert!(economy::engage(&mut w, works, two_jobs, common, Terms::Standing { days: weekdays, from: 24, slots: 16 }, 1.0, false)); // 06:00-10:00

    let venue = economy::found_firm(&mut w, "The Dunnel Gathering", FirmKind::Private, vec![(Owner::Household(h_keeper), 1.0)], None);
    economy::take_site(&mut w, venue, b_gather);
    economy::add_line(&mut w, venue, RecipeId(7), b_gather, 1).expect("the venue's lines fit its site");
    economy::add_line(&mut w, venue, RecipeId(8), b_gather, 1).expect("the venue's lines fit its site");
    w.transfer(Owner::Household(h_keeper), Owner::Firm(venue), 60.0);
    economy::give_firm_stock(&mut w, venue, GoodId(4), 6.0);
    for g in [7u16, 8] { let p = w.codex.good(GoodId(g)).base_price; w.firms[venue.ix()].set_price(GoodId(g), p); }
    w.firms[venue.ix()].set_wage(common, 1.0);
    assert!(economy::engage(&mut w, venue, keeper, common, Terms::Standing { days: Terms::ALL_DAYS, from: 56, slots: 32 }, 0.0, true)); // 14:00-22:00
    assert!(economy::engage(&mut w, venue, two_jobs, common, Terms::Standing { days: 0b0010101, from: 68, slots: 16 }, 1.1, false)); // 17:00-21:00, three days

    let agency = public::found_agency(&mut w, TOWN, &AgencyDef { name: "The Roll-Keepers".into(), tasks: vec![Task::Clerk], budget: 8.0, staff: 1, wage: 1.2, head: "Sovereign".into(), eligibility: "is_adult".into() }, None);
    economy::take_site(&mut w, agency, b_hall);
    assert!(economy::engage(&mut w, agency, official, common, day_shift, 1.2, false));
    w.firms[agency.ix()].wanted.clear();

    let bank = economy::found_firm(&mut w, "Marowe's Counting", FirmKind::Private, vec![(Owner::Household(h_official), 1.0)], None);
    w.firms[bank.ix()].bank = Some(Bank { deposits: Vec::new(), pays: 0.0005, charges: 0.002 });
    let office = unit_of(&w, b_hall, 1);
    w.units[office.ix()].tenure = Tenure::Vacant;
    assert!(housing::lease(&mut w, office, bank, 0.5));
    w.transfer(Owner::Household(h_official), Owner::Firm(bank), 120.0);
    assert!(economy::engage(&mut w, bank, lender, common, Terms::Standing { days: weekdays, from: 36, slots: 24 }, 0.0, true)); // 09:00-15:00

    // ---- larders.
    for h in [h_owner, h_tenant, h_keeper, h_guest, h_official] {
        economy::give_stock(&mut w, h, GoodId(3), 6.0);
        economy::give_stock(&mut w, h, GoodId(4), 4.0);
    }
    economy::give_stock(&mut w, h_owner, GoodId(5), 2.0);
    economy::give_stock(&mut w, h_keeper, GoodId(5), 1.0);

    crate::stats::refresh(&mut w);
    (w, Tiny { heart, hall_place, watch_place, vacant_parcel, let_unit, spare_unit, works, venue, agency, bank, owner, spouse, child, child2, tenant, two_jobs, keeper, elder, idle, guest_child, official, lender, sovereign: OfficeId(0) })
}

// ------------------------------------------------------------- invariants

/// Everything about a world that must always be true, whatever has happened in it: the books that are kept in
/// two places agree, every id points at something, nobody is in two places. Returns what is wrong, in words;
/// empty means sound. Every module's tests should end with `assert!(check(&w).is_empty())`, and `worldgen`'s
/// founding must pass it. Walks everything: for tests.
pub fn check(w: &World) -> Vec<String> {
    let mut bad = Vec::new();
    let n_goods = w.codex.n_goods();
    // People: where they are, when they wake, whom they work for, whose they are.
    if w.here.len() != w.places.len() { bad.push(format!("{} places but {} lists of who is where", w.places.len(), w.here.len())); }
    let mut seen = vec![0u32; w.persons.len()];
    for (place, list) in w.here.iter().enumerate() {
        for p in list {
            let Some(per) = w.persons.get(p.ix()) else { bad.push(format!("nobody {} is listed at place {place}", p.0)); continue };
            seen[p.ix()] += 1;
            if per.loc.ix() != place { bad.push(format!("{} is listed at place {place} but is at {}", per.full_name(), per.loc.0)); }
            if !per.present { bad.push(format!("{} is gone but still listed at place {place}", per.full_name())); }
        }
    }
    for p in &w.persons {
        let name = p.full_name();
        if p.present {
            if seen[p.id.ix()] != 1 { bad.push(format!("{name} is listed at {} places", seen[p.id.ix()])); }
            if !w.wheel.is_filed(p.id, p.until) { bad.push(format!("{name} is to wake at slot {} (now {}) but is not on the wheel for it", p.until, w.slot)); }
            if !w.households.get(p.household.ix()).is_some_and(|h| h.members.contains(&p.id)) { bad.push(format!("{name} is not on their household's roll")); }
            if p.travel.is_some() != (p.activity == Activity::Travel) { bad.push(format!("{name}'s walk and activity disagree")); }
        }
        if let Activity::Work(i) = p.activity { if i as usize >= p.jobs.len() { bad.push(format!("{name} is at work on an engagement they do not hold")); } }
        if p.wants.iter().any(|x| !(0.0..=100.0).contains(x)) { bad.push(format!("{name} has a want out of range")); }
        for (i, e) in p.jobs.iter().enumerate() {
            match w.firms.get(e.firm.ix()) {
                Some(f) if f.open && f.staff.contains(&p.id) => {}
                Some(f) => bad.push(format!("{name} is engaged by {} which {}", f.name, if f.open { "does not list them" } else { "has shut" })),
                None => bad.push(format!("{name} is engaged by a firm that does not exist")),
            }
            if p.jobs[i + 1..].iter().any(|o| o.terms.clashes(&e.terms, w.day())) { bad.push(format!("{name} holds engagements whose hours clash")); }
        }
        if let Some(id) = p.civic.party { if !w.polity.parties.get(id.ix()).is_some_and(|x| x.members.contains(&p.id)) { bad.push(format!("{name} is in a party that does not list them")); } }
        if let Some(s) = p.spouse { if w.persons.get(s.ix()).map(|x| x.spouse) != Some(Some(p.id)) { bad.push(format!("{name}'s spouse is not married to them")); } }
    }
    // Households: rolls, stocks, how they are housed.
    for h in &w.households {
        if h.stock.len() != n_goods { bad.push(format!("the {} household's stock is {} long, not {n_goods}", h.name, h.stock.len())); }
        if h.money < -1e-3 { bad.push(format!("the {} household's purse is below nothing", h.name)); }
        for m in &h.members { if !w.persons.get(m.ix()).is_some_and(|p| p.household == h.id && p.present) { bad.push(format!("the {} household lists someone who is not of it or not here", h.name)); } }
        match h.housing {
            Housing::Unit { unit } => match w.units.get(unit.ix()) {
                Some(u) if u.kind == UnitKind::Dwelling && housing::occupant(w, unit) == Some(h.id) && w.buildings[u.building.ix()].standing => {}
                _ => bad.push(format!("the {} household's dwelling is not a standing dwelling held by or let to it", h.name)),
            },
            Housing::Guest { host, .. } => if host == h.id || !w.households.get(host.ix()).is_some_and(|x| x.home.guests.contains(&h.id)) { bad.push(format!("the {} household's hosts do not count it a guest", h.name)); },
            Housing::Nightly { unit } => if !w.housing.rooms_taken.contains(&(unit, h.id)) { bad.push(format!("the {} household's room is not booked to it", h.name)); },
            Housing::Rough => {}
        }
        for g in &h.home.guests { if !matches!(w.households.get(g.ix()).map(|x| x.housing), Some(Housing::Guest { host, .. }) if host == h.id) { bad.push(format!("the {} household counts a guest who is not staying with it", h.name)); } }
        for (b, v) in &h.deposits { if !w.firms.get(b.ix()).and_then(|f| f.bank.as_ref()).is_some_and(|k| (k.deposit_of(Owner::Household(h.id)) - v).abs() < 1e-2) { bad.push(format!("the {} household's deposit is not on the bank's book", h.name)); } }
        for f in &h.firms { if !w.firms.get(f.ix()).is_some_and(|x| x.share_of(Owner::Household(h.id)) > 0.0) { bad.push(format!("the {} household is listed as owning a firm it has no share in", h.name)); } }
    }
    // Firms.
    for f in &w.firms {
        if f.stock.len() != n_goods { bad.push(format!("{}'s stock is {} long, not {n_goods}", f.name, f.stock.len())); }
        if f.cash < -1e-3 { bad.push(format!("{}'s till is below nothing", f.name)); }
        for p in &f.staff { if !w.persons.get(p.ix()).is_some_and(|x| x.present && x.works_for(f.id)) { bad.push(format!("{} lists staff who are not engaged by it", f.name)); } }
        // An agency may be directed from outside its staff by the holder of its head office (`economy`'s morning
        // puts the head in charge; one who has lost the office since is replaced the next morning). Anyone else
        // who manages a firm works there.
        if let Some(m) = f.manager {
            let head_outside = f.is_agency() && w.persons.get(m.ix()).is_some_and(|x| x.present);
            if f.open && !f.staff.contains(&m) && !head_outside { bad.push(format!("{}'s manager is not on its staff", f.name)); }
        }
        for b in &f.sites { if !w.buildings.get(b.ix()).is_some_and(|x| x.firms.contains(&f.id)) { bad.push(format!("{} has a site that does not list it", f.name)); } }
        for l in &f.lines {
            if !f.sites.contains(&l.site) { bad.push(format!("{} runs a line where it has no premises", f.name)); }
            if !w.codex.recipes.get(l.recipe.ix()).is_some_and(|r| w.buildings.get(l.site.ix()).is_some_and(|b| b.kind == r.building)) { bad.push(format!("{} runs a recipe in the wrong kind of building", f.name)); }
        }
        let total: f32 = f.shares.iter().map(|(_, s)| *s).sum();
        if !f.shares.is_empty() && (total - 1.0).abs() > 1e-3 { bad.push(format!("{}'s shares sum to {total}", f.name)); }
        for (o, _) in &f.shares { if let Owner::Household(h) = o { if !w.households.get(h.ix()).is_some_and(|x| x.firms.contains(&f.id)) { bad.push(format!("{} has an owner whose household does not list it", f.name)); } } }
        if let Some(bank) = &f.bank { for (o, v) in &bank.deposits { if let Owner::Household(h) = o { if !w.households.get(h.ix()).is_some_and(|x| x.deposits.iter().any(|(b, d)| *b == f.id && (d - v).abs() < 1e-2)) { bad.push(format!("{} owes a deposit its depositor has no record of", f.name)); } } } }
    }
    // Land and buildings.
    let owns = |o: Owner| w.holdings_of(o);
    for pc in &w.parcels {
        if !w.polity.jurisdictions.get(pc.jur.ix()).is_some_and(|j| !j.dissolved) || !w.polity.is_leaf(pc.jur) { bad.push(format!("parcel {} is not in a lowest-level district", pc.id.0)); }
        if pc.owner != Owner::None && !owns(pc.owner).is_some_and(|h| h.parcels.contains(&pc.id)) { bad.push(format!("parcel {}'s owner does not list it", pc.id.0)); }
        if let Some(b) = pc.building { if !w.buildings.get(b.ix()).is_some_and(|x| x.standing && x.parcel == pc.id) { bad.push(format!("parcel {} holds a building that is not standing on it", pc.id.0)); } }
        if w.map.parcel_at(pc.rect.x, pc.rect.y) != Some(pc.id) { bad.push(format!("parcel {} is not marked on the map", pc.id.0)); }
    }
    for b in &w.buildings {
        if b.owner != Owner::None && !owns(b.owner).is_some_and(|h| h.buildings.contains(&b.id)) { bad.push(format!("{}'s owner does not list it", b.name)); }
        if b.standing && w.parcels.get(b.parcel.ix()).map(|p| p.building) != Some(Some(b.id)) { bad.push(format!("{} stands on a parcel that does not hold it", b.name)); }
        if w.places.get(b.place.ix()).map(|p| p.kind) != Some(PlaceKind::Building(b.id)) { bad.push(format!("{}'s place is not it", b.name)); }
        if w.places.get(b.place.ix()).map(|p| p.jur) != w.parcels.get(b.parcel.ix()).map(|p| p.jur) { bad.push(format!("{} and its parcel are in different districts", b.name)); }
        for u in &b.units { if w.units.get(u.ix()).map(|x| x.building) != Some(b.id) { bad.push(format!("{} lists a unit that is not its own", b.name)); } }
        for f in &b.firms { if !w.firms.get(f.ix()).is_some_and(|x| x.sites.contains(&b.id)) { bad.push(format!("{} lists a firm that has no site there", b.name)); } }
    }
    for (kind, list) in [("household", w.households.iter().map(|h| (Owner::Household(h.id), &h.holdings)).collect::<Vec<_>>()), ("firm", w.firms.iter().map(|f| (Owner::Firm(f.id), &f.holdings)).collect()), ("jurisdiction", w.polity.jurisdictions.iter().map(|j| (Owner::State(j.id), &j.holdings)).collect())] {
        for (o, h) in list {
            if h.parcels.iter().any(|p| w.parcels.get(p.ix()).map(|x| x.owner) != Some(o)) { bad.push(format!("a {kind} lists a parcel it does not own")); }
            if h.buildings.iter().any(|b| w.buildings.get(b.ix()).map(|x| x.owner) != Some(o)) { bad.push(format!("a {kind} lists a building it does not own")); }
        }
    }
    // Loans, gigs, parties, seats.
    for l in w.loans.iter().filter(|l| !l.closed) {
        for o in [l.lender, l.borrower] {
            let listed = match o { Owner::Household(h) => w.households.get(h.ix()).is_some_and(|x| x.loans.contains(&l.id)), Owner::Firm(f) => w.firms.get(f.ix()).is_some_and(|x| x.loans.contains(&l.id)), _ => true };
            if !listed { bad.push(format!("loan {} is not in a party's own list", l.id.0)); }
        }
    }
    if w.gigs.windows(2).any(|g| g[0].id >= g[1].id) { bad.push("the gig board is out of order".to_string()); }
    for party in w.polity.parties.iter().filter(|p| !p.dissolved) { for m in &party.members { if w.persons.get(m.ix()).map(|x| x.civic.party) != Some(Some(party.id)) { bad.push(format!("the party {} lists a member who is not in it", party.name)); } } }
    for j in &w.polity.jurisdictions { if j.treasury < -1e-3 { bad.push(format!("the treasury of {} is below nothing", j.name)); } }
    bad
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scope;

    #[test]
    fn the_tiny_codex_holds_what_it_says() {
        let (w, _) = tiny_world();
        let c = &w.codex;
        let count = |class: GoodClass| c.goods.iter().filter(|g| g.class == class).count();
        assert_eq!((count(GoodClass::Raw), count(GoodClass::Material), count(GoodClass::Consumable), count(GoodClass::Durable), count(GoodClass::Tool), count(GoodClass::Service)), (2, 1, 2, 1, 1, 2));
        for want in ALL_WANTS { a_practice_for(&w, want); }
        let (a, b, want) = substitutes(&w);
        assert!(a != b && c.good(a).class == GoodClass::Consumable && c.good(b).class == GoodClass::Consumable && want == Want::Sustenance);
        assert!(c.recipes.iter().any(|r| !c.recipe_known(r.id)) && c.buildings.iter().any(|b| !c.building_known(b.id)));
        assert_eq!(c.known.iter().filter(|k| **k).count(), 2);
        assert_eq!((c.seasons.len(), c.hazards.len(), c.skills.len()), (2, 1, 3));
        // Every id in the tables points at something, and each table is indexed by its ids.
        for (i, g) in c.goods.iter().enumerate() { assert_eq!(g.id.ix(), i); }
        for (i, r) in c.recipes.iter().enumerate() {
            assert_eq!(r.id.ix(), i);
            assert!(r.building.ix() < c.buildings.len() && r.season.len() == c.seasons.len());
            for (g, _) in r.inputs.iter().chain(&r.outputs).chain(&r.tools) { assert!(g.ix() < c.goods.len()); }
            for (s, _) in &r.labour { assert!(s.ix() < c.skills.len()); }
        }
        for (i, p) in c.practices.iter().enumerate() { assert_eq!(p.id.ix(), i); for (g, _) in &p.inputs { assert!(g.ix() < c.goods.len()); } }
        // Everything that is made can be made from what the land gives.
        for g in &c.goods { if g.class != GoodClass::Raw || true { assert!(a_recipe_making(&w, g.id).is_some(), "nothing makes {}", g.name); } }
        assert_eq!(c.good_named(&c.good(a_durable(&w)).name), Some(a_durable(&w)));
        assert!(c.build_cost(c.landmarks.house) > 0.0 && c.nuisance_of(a_recipe_making(&w, a_material(&w)).unwrap()) > 0.0);
        assert!(c.good(a_raw(&w)).tier == 0 && c.good(a_tool(&w)).life_days > 0.0 && c.good(a_service(&w)).bulk == 0.0);
        assert_eq!(c.building(a_building_of(&w, BuildingClass::Hall)).class, BuildingClass::Hall);
        assert_ne!(a_craft(&w), c.common);
    }

    #[test]
    fn the_tiny_world_is_sound() {
        let (w, t) = tiny_world();
        let problems = check(&w);
        assert!(problems.is_empty(), "{problems:#?}");
        assert_eq!(w.present().len(), 12);
        assert_eq!(w.present_adults().len(), 9);
        assert_eq!((w.households.len(), w.firms.len(), w.parcels.len()), (5, 4, 14));
        assert_eq!(w.polity.districts(), vec![NORTH, SOUTH]);
        assert!(w.is_adult(t.owner) && !w.is_adult(t.child) && !w.is_adult(t.child2) && !w.is_adult(t.guest_child));
        assert!(w.polity.has_power(Actor::Player, SOUTH, Power::Decree));
        // The cases the kit promises.
        let landlord = Owner::Household(w.person(t.owner).household);
        assert!(w.holdings_of(landlord).unwrap().buildings.len() >= 2 && housing::is_landlord(&w, landlord));
        assert!(matches!(w.unit(t.let_unit).tenure, Tenure::Lease { tenant: Owner::Household(h), .. } if h == w.person(t.tenant).household));
        assert_eq!(w.unit(t.spare_unit).tenure, Tenure::Vacant);
        assert!(matches!(w.hh_of(t.idle).housing, Housing::Guest { host, .. } if host == w.person(t.keeper).household));
        assert_eq!(w.person(t.two_jobs).jobs.len(), 2);
        assert!(w.person(t.idle).jobs.is_empty() && w.person(t.elder).jobs.is_empty());
        assert!(w.firm(t.agency).is_agency() && w.firm(t.bank).is_bank() && !w.firm(t.works).is_agency());
        assert!(w.firm(t.works).sites.len() == 3 && w.firm(t.works).holdings.parcels.len() == 1);
        assert_eq!(w.polity.office(t.sovereign).holder, Some(Actor::Player));
        assert_eq!(w.jur_of_place(t.hall_place), NORTH);
        assert_eq!(w.place_type(t.watch_place), Some(w.codex.landmarks.watch_house));
        assert!(w.parcel(t.vacant_parcel).building.is_none() && w.parcel(t.vacant_parcel).owner == Owner::State(TOWN));
        assert!(w.place(t.heart).outdoor && w.place(t.heart).public && !w.place(t.hall_place).outdoor);
        assert!(scope::person_bool(&w, "is_adult && is_owner", t.owner, false));
        // Everyone starts at home.
        for p in &w.persons { assert_eq!(Some(p.loc), w.home_of(p.id), "{}", p.full_name()); }
    }

    #[test]
    fn the_world_goes_round_as_json() {
        let (w, _) = tiny_world();
        let json = serde_json::to_string(&w).unwrap();
        let back: World = serde_json::from_str(&json).unwrap();
        assert_eq!(serde_json::to_string(&back).unwrap(), json);
        assert!(check(&back).is_empty());
        let s = ban(Action::Consume, "good == \"anything\"", 5.0);
        let s2: Statute = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(s2.clauses.len(), 1);
        let _ = crate::statute::resolve_priced(&w.codex, "rent", "");
    }

    #[test]
    fn walking_takes_as_long_as_the_way_is() {
        let (mut w, t) = tiny_world();
        let home = w.home_of(t.owner).unwrap();
        let near = w.home_of(t.official).unwrap();
        assert_eq!(w.travel_slots(home, home), 0);
        assert_eq!(w.travel_slots(home, t.hall_place), w.travel_slots(t.hall_place, home));
        assert!(w.travel_slots(home, near) >= 1);
        assert!(w.travel_slots(home, t.watch_place) >= w.travel_slots(home, near));
        // A long way over open ground is slower than the same way by road, and slower again in a bad season.
        let a = w.add_place(PlaceKind::Wilds, "a", (2, 2), Rect::new(2, 2, 1, 1), NORTH, true, true);
        let b = w.add_place(PlaceKind::Wilds, "b", (2, 200), Rect::new(2, 200, 1, 1), NORTH, true, true);
        let c = w.add_place(PlaceKind::Wilds, "c", (0, 20), Rect::new(0, 20, 1, 1), NORTH, true, true);
        let d = w.add_place(PlaceKind::Wilds, "d", (198, 20), Rect::new(198, 20, 1, 1), NORTH, true, true);
        w.map = { let mut m = Map::blank(200, 220); m.lay_road((0, 20), (199, 20), 255); m.heart = w.map.heart; m.streets = w.map.streets.clone(); m };
        let (open, road) = (w.travel_slots(a, b), w.travel_slots(c, d));
        assert!(open > road && road >= 4, "{open} {road}");
        assert_eq!(open, ((198.0 * DETOUR / WALK_TILES_PER_SLOT).ceil()) as u32);
        w.slot += 182 * SLOTS_PER_DAY; // the second season, with worse going
        assert!(w.going() < 1.0 && w.travel_slots(a, b) > open);
        // Someone quickened gets there sooner.
        crate::life::dose(&mut w, t.owner, crate::codex::Effect::Pace { factor: 2.0, days: 1.0 });
        assert!(w.travel_slots_for(t.owner, a, b) < w.travel_slots(a, b));
        assert_eq!(w.travel_slots(a, PlaceId(9999)), 1);
    }

    #[test]
    fn the_calendar_is_the_cultures() {
        let (mut w, t) = tiny_world();
        assert_eq!((w.day(), w.hour(), w.weekday()), (0, 6.0, 0));
        assert_eq!(w.weekday_name(), w.codex.culture.weekdays[0]);
        assert!(!w.is_rest_day() && !w.is_night());
        assert_eq!(w.season(), w.codex.seasons[0].id);
        w.slot = 6 * SLOTS_PER_DAY + 23 * SLOTS_PER_HOUR;
        assert!(w.is_rest_day() && w.is_night());
        w.codex.culture.rest_days.clear(); // a place that keeps no day of rest
        assert!(!w.is_rest_day());
        w.slot = 20 * SLOTS_PER_DAY;
        assert_eq!(w.season(), w.codex.seasons[1].id);
        assert_eq!((w.day_of_year(), w.year()), (20, 0));
        w.slot = 30 * SLOTS_PER_DAY;
        assert_eq!((w.day_of_year(), w.year()), (2, 1));
        assert!(w.day_wage() > 0.0);
        // Who is at work when: the engagement's own hours.
        w.slot = 2 * SLOTS_PER_DAY + 40; // the third day, 10:00
        let (job, ends) = w.shift_at(t.tenant, w.slot).unwrap();
        assert_eq!((job, ends), (0, 2 * SLOTS_PER_DAY + 64));
        assert!(w.shift_at(t.idle, w.slot).is_none());
        assert!(w.shift_at(t.two_jobs, 2 * SLOTS_PER_DAY + 30).is_some_and(|(j, _)| j == 0));
        assert!(w.shift_at(t.two_jobs, 2 * SLOTS_PER_DAY + 70).is_some_and(|(j, _)| j == 1));
        assert!(w.shift_at(t.two_jobs, 2 * SLOTS_PER_DAY + 50).is_none());
        assert!(w.shift_at(t.tenant, 5 * SLOTS_PER_DAY + 40).is_none()); // not a working day for them
        assert_eq!(w.skill_of(t.idle, w.codex.common), 1.0);
        assert!(w.skill_of(t.spouse, a_craft(&w)) > 0.0 && w.skill_of(t.idle, a_craft(&w)) == 0.0);
        assert_eq!(w.owner_name(Owner::State(TOWN)), "Testhold");
        assert!(w.owner_name(Owner::Household(w.person(t.owner).household)).contains("household"));
    }

    #[test]
    fn check_notices_books_that_disagree() {
        let (mut w, t) = tiny_world();
        w.persons[t.idle.ix()].loc = t.hall_place; // moved without the door
        assert!(!check(&w).is_empty());
        let (mut w, t) = tiny_world();
        w.firms[t.works.ix()].staff.retain(|p| *p != t.tenant);
        assert!(check(&w).iter().any(|m| m.contains("engaged")));
        let (mut w, t) = tiny_world();
        w.parcels[t.vacant_parcel.ix()].owner = Owner::Household(HouseholdId(1));
        assert!(!check(&w).is_empty());
        let (mut w, t) = tiny_world();
        w.persons[t.idle.ix()].until = w.slot + 40; // an appointment nobody filed
        assert!(check(&w).iter().any(|m| m.contains("wheel")));
    }
}
