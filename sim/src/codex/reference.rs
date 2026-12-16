//! The reference codex: a small, hand-specified world whose supply chain is sound by construction, for proving
//! the economy on a town that can work (`run health --town reference`). It is a codex like any other - invented
//! names, nothing the engine knows of - founded through `worldgen::found` exactly as a generated one is.
//!
//! Four kinds of land, all of which come back as they are worked: a loam (grain and roots), a wood (timber, the
//! fuel and the boards), a marl bank (clay for bricks) and a reed fen (thatch, mats, cloaks). Every building is
//! of brick, board and thatch; every food is grain or roots, cooked with wood; every input of every recipe is made
//! in town from its own land. Seven crafts besides common labour. No hazards and no techs to find: the world
//! stands still while the economy is judged.
//!
//! The hours are written as relative weights and then settled as the generator settles its worlds
//! (`finish`): goods priced at their labour cost, all hours scaled by one factor until the subsistence standard
//! takes half the town's labour, the land's renewal set to what its stations draw with something over, and the
//! founding plan written from the planner. The numbers are frozen once `planner::liveability` and the budget
//! oracle pass; see `docs` in the hand-back for the record.
use super::gen::planner;
use super::*;
use super::Company as Co;

// Goods.
const OSK: u16 = 0; // grain
const TULL: u16 = 1; // a root
const WEND: u16 = 2; // timber
const MARL: u16 = 3; // clay
const FEN: u16 = 4; // reed
const LOAF: u16 = 5;
const STEW: u16 = 6;
const BRICK: u16 = 7;
const BOARD: u16 = 8;
const THATCH: u16 = 9;
const BREW: u16 = 10;
const MAT: u16 = 11;
const CLOAK: u16 = 12;
const SALVE: u16 = 13;
const SEAT: u16 = 14;
const TENDING: u16 = 15;
const LESSON: u16 = 16;
const NIGHT: u16 = 17;
// Crafts.
const TOIL: u16 = 0;
const TILL: u16 = 1;
const COOK: u16 = 2;
const MASON: u16 = 3;
const MAKER: u16 = 4;
const HEAL: u16 = 5;
const TEACH: u16 = 6;
const KEEP: u16 = 7;
// Buildings.
const COT: u16 = 0;
const ROW: u16 = 1;
const FIELD: u16 = 2;
const WOOD: u16 = 3;
const PIT: u16 = 4;
const BED: u16 = 5;
const BAKE: u16 = 6;
const KILN: u16 = 7;
const SHOP: u16 = 8;
const ALE: u16 = 9;
const SICK: u16 = 10;
const MOOT: u16 = 11;
const LOCK: u16 = 12;
const SCHOOL: u16 = 13;
const MARKET: u16 = 14;
const GREEN: u16 = 15;
const STORE: u16 = 16;
const SQUARE: u16 = 17;
const LODGE: u16 = 18;

fn good(id: u16, name: &str, gloss: &str, class: GoodClass, tier: u8, perish: f32, taste: Taste) -> GoodDef {
    let lasting = matches!(class, GoodClass::Durable | GoodClass::Tool);
    GoodDef {
        id: GoodId(id), name: name.into(), gloss: gloss.into(), unit: "measure".into(), class, tier, bulk: if class == GoodClass::Service { 0.0 } else { 1.0 },
        perish, life_days: if lasting { 240.0 } else { 0.0 }, taste, vice: 0.0, effects: Vec::new(), outside_price: 0.0, tradeable: class != GoodClass::Service,
        labour_hours: 0.0, base_price: 0.0, glyph: Glyph { shape: id as u8, hue: id * 37 % 360, tone: 90, mark: 0 },
    }
}

fn recipe(id: u16, name: &str, building: u16, site: Option<u16>, inputs: &[(u16, f32)], labour: &[(u16, f32)], outputs: &[(u16, f32)], overhead: f32, season: [f32; 2]) -> Recipe {
    Recipe {
        id: RecipeId(id), name: name.into(), building: BuildingTypeId(building), site: site.map(|r| (ResourceId(r), 1.0)), inputs: inputs.iter().map(|(g, q)| (GoodId(*g), *q)).collect(),
        tools: Vec::new(), labour: labour.iter().map(|(s, h)| (SkillId(*s), *h)).collect(), outputs: outputs.iter().map(|(g, q)| (GoodId(*g), *q)).collect(), overhead_hours: overhead,
        season: season.to_vec(), nuisance: Vec::new(), tech: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn practice(id: u16, name: &str, venue: Venue, company: Co, inputs: &[(u16, f32)], kit: &[u16], slots: u8, yields: &[(Want, f32)], hours: (f32, f32), min_age: f32) -> Practice {
    Practice {
        id: PracticeId(id), name: name.into(), did: format!("had {name}"), doing: format!("At {name}"), venue, company, inputs: inputs.iter().map(|(g, q)| (GoodId(*g), *q)).collect(),
        kit: kit.iter().map(|g| GoodId(*g)).collect(), slots, yields: yields.to_vec(), taste: [0.0; TASTE_DIMS], vice: 0.0, from_hour: hours.0, to_hour: hours.1, seasons: Vec::new(),
        rest_day_only: false, rite: false, min_age, max_age: 200.0, teaches: None, effects: Vec::new(), tech: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn building(id: u16, name: &str, class: BuildingClass, size: ((u8, u8), (u8, u8)), storeys: u8, units_per_10: f32, materials: &[(u16, f32)], build_hours: f32, quality: f32) -> BuildingType {
    BuildingType {
        id: BuildingTypeId(id), name: name.into(), gloss: format!("a {name}"), class, min_size: size.0, max_size: size.1, max_storeys: storeys, units_per_10,
        materials: materials.iter().map(|(g, q)| (GoodId(*g), *q)).collect(), build_hours: 0.4 * build_hours, builder: SkillId(MASON), upkeep: 0.04, serves: Vec::new(), reach: 0, quality, tech: None,
        style: [id as u8, 2, 3, 1, 4, 0],
    }
}

/// The reference codex, settled and with its founding plan.
pub fn reference() -> Codex {
    use BuildingClass as B;
    use GoodClass as G;
    use Want::*;
    let goods = vec![
        good(OSK, "osk", "a hard grain of the loam", G::Raw, 0, 0.005, [0.0; 4]),
        good(TULL, "tull", "a sweet root of the loam", G::Raw, 0, 0.03, [0.0; 4]),
        good(WEND, "wend", "timber of the tallwood", G::Raw, 0, 0.0, [0.0; 4]),
        good(MARL, "marl", "a red clay", G::Raw, 0, 0.0, [0.0; 4]),
        good(FEN, "fenreed", "a tough reed", G::Raw, 0, 0.01, [0.0; 4]),
        good(LOAF, "oskloaf", "a dark loaf of osk", G::Consumable, 1, 0.12, [0.3, 0.1, -0.1, 0.0]),
        good(STEW, "tullpot", "a pot of stewed tull", G::Consumable, 1, 0.2, [-0.2, 0.3, 0.1, 0.0]),
        good(BRICK, "redbrick", "a fired brick of marl", G::Material, 1, 0.0, [0.0; 4]),
        good(BOARD, "wendboard", "a sawn board", G::Material, 1, 0.0, [0.0; 4]),
        good(THATCH, "thatch", "a bound bundle of fenreed", G::Material, 1, 0.0, [0.0; 4]),
        good(BREW, "oskbrew", "a thin ale of osk", G::Consumable, 1, 0.02, [0.1, -0.2, 0.3, 0.1]),
        good(MAT, "reedmat", "a woven sleeping mat", G::Durable, 2, 0.0, [0.0; 4]),
        good(CLOAK, "fencloak", "a woven reed cloak", G::Durable, 2, 0.0, [0.1, 0.1, 0.0, 0.2]),
        good(SALVE, "tullsalve", "a salve of boiled tull", G::Consumable, 1, 0.01, [0.0; 4]),
        good(SEAT, "a seat at the alehall", "a seat and a cup among company", G::Service, 1, 0.0, [0.2, -0.3, 0.4, 0.0]),
        good(TENDING, "a tending", "the care of a healer", G::Service, 1, 0.0, [0.0; 4]),
        good(LESSON, "a lesson", "an hour's teaching", G::Service, 1, 0.0, [0.0; 4]),
        good(NIGHT, "a bed for the night", "a pallet in the lodging house", G::Service, 1, 0.0, [0.0; 4]),
    ];
    let res = |id: u16, name: &str, gloss: &str, abundance: f32, patchiness: f32, ground: f32| ResourceDef { id: ResourceId(id), name: name.into(), gloss: gloss.into(), abundance, patchiness, ground, renewal: 1.0, glyph: Glyph { shape: 200 + id as u8, hue: id * 70, tone: 80, mark: 0 } };
    let resources = vec![
        res(0, "brenloam", "a deep brown loam; gives osk and tull; it comes back as it is worked", 0.28, 0.35, 0.1),
        res(1, "tallwood", "a stand of tall straight trees; gives wend; it comes back as it is worked", 0.16, 0.35, 0.3),
        res(2, "redmarl", "a bank of red clay by the water; gives marl; it comes back as it is worked", 0.12, 0.4, -0.3),
        res(3, "reedfen", "a reed fen on the low wet ground; gives fenreed; it comes back as it is worked", 0.12, 0.3, -0.55),
    ];
    let skill = |id: u16, name: &str, role: &str, learn_days: f32, bookish: f32| SkillDef { id: SkillId(id), name: name.into(), role: role.into(), learn_days, bookish };
    let skills = vec![
        skill(TOIL, "toil", "hand", 0.0, 0.0),
        skill(TILL, "tilling", "tiller", 25.0, 0.05),
        skill(COOK, "cookery", "cook", 40.0, 0.1),
        skill(MASON, "masonry", "mason", 50.0, 0.1),
        skill(MAKER, "handcraft", "maker", 60.0, 0.15),
        skill(HEAL, "healing", "healer", 150.0, 0.8),
        skill(TEACH, "teaching", "teacher", 160.0, 1.0),
        skill(KEEP, "keeping", "keeper", 30.0, 0.05),
    ];
    let even = [1.0, 1.0];
    let recipes = vec![
        recipe(0, "tilling osk", FIELD, Some(0), &[], &[(TILL, 4.0), (TOIL, 1.0)], &[(OSK, 20.0)], 0.2, [1.3, 0.7]),
        recipe(1, "lifting tull", FIELD, Some(0), &[], &[(TILL, 3.5), (TOIL, 1.0)], &[(TULL, 22.0)], 0.2, [0.9, 1.1]),
        recipe(2, "felling wend", WOOD, Some(1), &[], &[(TOIL, 4.0)], &[(WEND, 12.0)], 0.2, even),
        recipe(3, "digging marl", PIT, Some(2), &[], &[(TOIL, 4.0)], &[(MARL, 15.0)], 0.2, even),
        recipe(4, "cutting fenreed", BED, Some(3), &[], &[(TOIL, 3.0)], &[(FEN, 18.0)], 0.2, even),
        recipe(5, "baking oskloaf", BAKE, None, &[(OSK, 6.0), (WEND, 0.5)], &[(COOK, 2.0), (TOIL, 0.5)], &[(LOAF, 15.0)], 1.0, even),
        recipe(6, "stewing tullpot", BAKE, None, &[(TULL, 6.0), (WEND, 0.5)], &[(COOK, 1.5), (TOIL, 0.5)], &[(STEW, 13.0)], 1.0, even),
        recipe(7, "firing redbrick", KILN, None, &[(MARL, 4.0), (WEND, 1.0)], &[(MAKER, 3.0), (TOIL, 1.0)], &[(BRICK, 5.0)], 0.5, even),
        recipe(8, "sawing wendboard", SHOP, None, &[(WEND, 4.0)], &[(MAKER, 3.0)], &[(BOARD, 5.0)], 0.3, even),
        recipe(9, "binding thatch", SHOP, None, &[(FEN, 4.0)], &[(TOIL, 2.0)], &[(THATCH, 5.0)], 0.2, even),
        recipe(10, "brewing oskbrew", BAKE, None, &[(OSK, 4.0), (WEND, 0.3)], &[(COOK, 2.0)], &[(BREW, 8.0)], 0.5, even),
        recipe(11, "weaving a reedmat", SHOP, None, &[(FEN, 3.0)], &[(MAKER, 3.0)], &[(MAT, 1.0)], 0.2, even),
        recipe(12, "weaving a fencloak", SHOP, None, &[(FEN, 3.0)], &[(MAKER, 4.0)], &[(CLOAK, 1.0)], 0.2, even),
        recipe(13, "boiling tullsalve", BAKE, None, &[(TULL, 1.0), (WEND, 0.2)], &[(HEAL, 1.0)], &[(SALVE, 6.0)], 0.2, even),
        recipe(14, "keeping the alehall", ALE, None, &[(BREW, 2.0)], &[(KEEP, 2.0)], &[(SEAT, 20.0)], 0.5, even),
        recipe(15, "tending the sick", SICK, None, &[], &[(HEAL, 3.0)], &[(TENDING, 6.0)], 0.3, even),
        recipe(16, "teaching", SCHOOL, None, &[], &[(TEACH, 4.0)], &[(LESSON, 40.0)], 0.3, even),
        recipe(17, "keeping the lodging house", LODGE, None, &[], &[(KEEP, 2.0)], &[(NIGHT, 10.0)], 0.3, even),
    ];
    let at = |b: u16| Venue::At(BuildingTypeId(b));
    let (any, evening) = ((0.0, 24.0), (16.5, 23.0));
    let mut practices = vec![
        practice(0, "a loaf of oskloaf", Venue::Home, Co::Household, &[(LOAF, 1.0)], &[], 2, &[(Sustenance, 34.0)], any, 0.0),
        practice(1, "a bowl of tullpot", Venue::Home, Co::Household, &[(STEW, 1.0)], &[], 2, &[(Sustenance, 34.0)], any, 0.0),
        practice(2, "a pot of boiled tull", Venue::Home, Co::Household, &[(TULL, 1.0), (WEND, 0.15)], &[], 3, &[(Sustenance, 28.0)], any, 0.0),
        practice(3, "a handful of osk", Venue::Anywhere, Co::Alone, &[(OSK, 1.0)], &[], 1, &[(Sustenance, 6.5)], any, 0.0),
        practice(4, "a night's sleep at home", Venue::Home, Co::Household, &[], &[], 32, &[(Rest, 85.0)], (19.5, 2.0), 0.0),
        practice(5, "a night on a reedmat", Venue::Home, Co::Household, &[], &[MAT], 32, &[(Rest, 100.0), (Comfort, 5.0)], (19.5, 2.0), 0.0),
        practice(6, "a doze", Venue::Anywhere, Co::Alone, &[], &[], 4, &[(Rest, 9.0)], (10.0, 18.0), 0.0),
        practice(7, "an evening with the household", Venue::Home, Co::Household, &[], &[], 4, &[(Company, 11.5)], evening, 0.0),
        practice(8, "a visit to friends", Venue::Visit, Co::Friends, &[], &[], 6, &[(Company, 19.0)], (8.5, 22.0), 0.0),
        practice(9, "a seat at the alehall", at(ALE), Co::Crowd, &[(SEAT, 1.0)], &[], 8, &[(Company, 26.5), (Diversion, 13.0)], evening, 14.0),
        practice(10, "talk at the market", Venue::Outdoors, Co::Crowd, &[], &[], 4, &[(Company, 10.5)], (6.5, 21.0), 0.0),
        practice(11, "street games", Venue::Outdoors, Co::Friends, &[], &[], 6, &[(Diversion, 29.0), (Company, 7.5)], (7.5, 20.0), 3.0),
        practice(12, "a walk on the green", Venue::Outdoors, Co::Alone, &[], &[], 4, &[(Diversion, 12.0)], (6.5, 21.0), 0.0),
        practice(13, "a cup of oskbrew", Venue::Home, Co::Alone, &[(BREW, 0.3)], &[], 3, &[(Diversion, 16.0), (Company, 2.0)], any, 14.0),
        practice(14, "tales by the door", Venue::Home, Co::Household, &[], &[], 4, &[(Diversion, 12.0), (Company, 4.0)], evening, 0.0),
        practice(15, "a day abed", Venue::Home, Co::Alone, &[], &[], 16, &[(Health, 4.0)], (6.0, 12.0), 0.0),
        practice(16, "a dab of tullsalve", Venue::Home, Co::Alone, &[(SALVE, 1.0)], &[], 1, &[(Health, 7.0)], any, 0.0),
        practice(17, "a tending at the sickhouse", at(SICK), Co::Alone, &[(TENDING, 1.0)], &[], 4, &[(Health, 17.5)], (7.5, 18.0), 0.0),
        practice(18, "an hour's ease at home", Venue::Home, Co::Household, &[], &[], 4, &[(Comfort, 8.5)], any, 0.0),
        practice(19, "an evening by a wend fire", Venue::Home, Co::Household, &[(WEND, 0.25)], &[], 5, &[(Comfort, 24.5), (Company, 3.0)], evening, 0.0),
        practice(20, "ease on a reedmat", Venue::Home, Co::Household, &[], &[MAT], 3, &[(Comfort, 12.5)], any, 0.0),
        practice(21, "holding forth at the market", Venue::Outdoors, Co::Crowd, &[], &[], 4, &[(Standing, 4.0), (Company, 1.5)], (8.5, 20.0), 16.0),
        practice(22, "walking out in a fencloak", Venue::Outdoors, Co::Crowd, &[], &[CLOAK], 3, &[(Standing, 7.5)], (8.5, 21.0), 0.0),
        practice(23, "the green rite", Venue::Outdoors, Co::Crowd, &[], &[], 6, &[(Company, 19.0), (Standing, 3.0), (Safety, 2.5)], (8.0, 14.0), 0.0),
        practice(24, "an offering of oskloaf", Venue::Home, Co::Household, &[(LOAF, 0.5)], &[], 2, &[(Safety, 4.5), (Standing, 4.0), (Company, 2.0)], any, 0.0),
        practice(25, "keeping watch by turns", Venue::Home, Co::Household, &[], &[], 8, &[(Safety, 4.5)], (21.0, 3.0), 14.0),
        practice(26, "walking home in company", Venue::Anywhere, Co::Friends, &[], &[], 2, &[(Safety, 3.5), (Company, 1.0)], (16.5, 24.0), 0.0),
        practice(27, "barring the door", Venue::Home, Co::Household, &[], &[], 1, &[(Safety, 8.0)], (18.0, 24.0), 0.0),
        practice(28, "a night at the lodging house", at(LODGE), Co::Alone, &[(NIGHT, 1.0)], &[], 32, &[(Rest, 95.0), (Comfort, 3.5)], (19.5, 2.0), 0.0),
        practice(29, "a night in the open", Venue::Outdoors, Co::Alone, &[], &[], 32, &[(Rest, 55.0)], (19.5, 2.0), 0.0),
        practice(30, "a hot supper of tullpot", Venue::Home, Co::Household, &[(STEW, 1.0), (BREW, 0.1)], &[], 3, &[(Sustenance, 38.5), (Comfort, 3.5)], evening, 0.0),
        practice(31, "the long-light feast", Venue::Home, Co::Household, &[(LOAF, 1.5), (BREW, 0.5)], &[], 8, &[(Sustenance, 43.5), (Company, 22.5), (Diversion, 13.0)], (11.0, 19.0), 0.0),
        practice(32, "keeping a table", Venue::Home, Co::Friends, &[(LOAF, 2.0), (STEW, 1.0)], &[], 8, &[(Standing, 15.5), (Company, 7.5), (Sustenance, 12.0)], evening, 0.0),
    ];
    practices[23].rest_day_only = true;
    practices[23].rite = true;
    practices[24].rite = true;
    practices[17].effects = vec![Effect::Heal { points: 18.0 }];
    practices[29].effects = vec![Effect::Heal { points: -1.5 }];
    practices[31].rest_day_only = true;
    for (k, &(craft, name)) in [(TILL, "tilling"), (COOK, "cookery"), (MASON, "masonry"), (MAKER, "handcraft"), (HEAL, "healing"), (TEACH, "teaching"), (KEEP, "keeping")].iter().enumerate() {
        let mut p = practice((33 + k) as u16, &format!("a lesson in {name}"), at(SCHOOL), Co::Crowd, &[(LESSON, 1.0)], &[], 8, &[(Standing, 1.0)], (8.5, 14.5), 6.0);
        p.teaches = Some((SkillId(craft), 1.0));
        p.max_age = 20.0;
        practices.push(p);
    }
    let n = practices.len() as u16;
    practices.push(practice(n, "lying together", Venue::Home, Co::Partner, &[], &[], 2, &[(Intimacy, 70.0), (Rest, 2.0)], (16.5, 2.0), crate::types::ADULT_AGE));
    let walls = [(BRICK, 25.0), (BOARD, 12.0), (THATCH, 8.0)];
    let small = [(BRICK, 12.0), (BOARD, 6.0), (THATCH, 4.0)];
    let ground = [(BOARD, 0.5)];
    let (s_home, s_works, s_ground, s_hall, s_open) = (((2, 2), (4, 4)), ((2, 2), (6, 6)), ((3, 3), (12, 12)), ((3, 3), (8, 8)), ((1, 1), (6, 6)));
    let mut buildings = vec![
        building(COT, "cot", B::Dwelling, s_home, 1, 0.6, &walls, 300.0, 0.55),
        building(ROW, "rowhouse", B::Dwelling, ((3, 3), (6, 6)), 2, 3.0, &walls, 600.0, 0.35),
        building(FIELD, "field", B::Ground, s_ground, 1, 0.6, &ground, 20.0, 0.0),
        building(WOOD, "woodlot", B::Ground, s_ground, 1, 0.5, &ground, 20.0, 0.0),
        building(PIT, "claypit", B::Ground, s_ground, 1, 0.5, &ground, 15.0, 0.0),
        building(BED, "reedbed", B::Ground, s_ground, 1, 0.6, &ground, 15.0, 0.0),
        building(BAKE, "bakehouse", B::Works, s_works, 1, 2.5, &small, 250.0, 0.0),
        building(KILN, "kiln", B::Works, s_works, 1, 2.5, &small, 250.0, 0.0),
        building(SHOP, "workshop", B::Works, s_works, 1, 2.5, &small, 250.0, 0.0),
        building(ALE, "alehall", B::Venue, s_works, 1, 3.0, &small, 300.0, 0.0),
        building(SICK, "sickhouse", B::Venue, s_works, 1, 2.0, &small, 300.0, 0.0),
        building(MOOT, "moothall", B::Hall, s_hall, 2, 1.8, &walls, 400.0, 0.0),
        building(LOCK, "lockhouse", B::Hall, s_hall, 1, 1.1, &walls, 400.0, 0.0),
        building(SCHOOL, "schoolhouse", B::Hall, s_hall, 1, 1.7, &walls, 400.0, 0.0),
        building(MARKET, "market hall", B::Venue, s_works, 1, 4.0, &small, 120.0, 0.0),
        building(GREEN, "green", B::Infra, ((1, 1), (8, 8)), 1, 0.0, &[(BOARD, 3.0)], 50.0, 0.0),
        building(STORE, "storehouse", B::Store, s_works, 1, 1.0, &small, 230.0, 0.0),
        building(SQUARE, "square", B::Infra, s_open, 1, 0.0, &[(BRICK, 20.0), (BOARD, 10.0)], 300.0, 0.0),
        building(LODGE, "lodging house", B::Lodging, ((3, 3), (6, 5)), 2, 4.7, &walls, 600.0, 0.5),
    ];
    buildings[SQUARE as usize].serves = vec![Effect::Amenity { factor: 1.04 }];
    buildings[SQUARE as usize].reach = 18;
    buildings[GREEN as usize].serves = vec![Effect::Amenity { factor: 1.12 }];
    buildings[GREEN as usize].reach = 26;
    let seasons = vec![
        SeasonDef { id: SeasonId(0), name: "the long light".into(), start: 0, days: 182, harshness: 0.2, going: 1.0 },
        SeasonDef { id: SeasonId(1), name: "the frost".into(), start: 182, days: 182, harshness: -0.4, going: 0.9 },
    ];
    let words = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let culture = Culture {
        weekdays: words(&["firstday", "loamday", "woodday", "midday", "marlday", "fenday", "stillday"]), rest_days: vec![6], coin: "penny".into(), people_name: "Brenfolk".into(),
        tongue: Tongue { onsets: words(&["b", "br", "t", "w", "m", "f", "s", "k", "d"]), vowels: words(&["a", "e", "o", "u", "i"]), codas: words(&["n", "l", "sk", "rd", "m"]), given_a: words(&["a", "en", "il"]), given_b: words(&["o", "an", "ek", "a"]), family: words(&["wick", "ley", "ford"]), place: words(&["holm", "fen"]), role: words(&["er"]) },
        rise: 6.5, work_from: 8.0, work_to: 16.0, sup: 18.0, meals: 3, meal: 0.0,
    };
    // (No customary meal is declared: the founding provisions food by the day's fall, as it always has.)
    let outside = Outside { name: "the river barges".into(), every_days: 7, stay_days: 2, capacity: 50.0, buy: 0.8, sell: 1.35 };
    let fields = vec![FieldDef { id: FieldId(0), name: "loamlore".into(), gloss: "the study of what grows".into(), scholars: SkillId(TEACH) }];
    let n = recipes.len();
    let mut c = Codex {
        seed: 0, goods, resources, skills, recipes, practices, buildings, fields, techs: Vec::new(), hazards: Vec::new(), seasons, culture, outside, known: Vec::new(),
        capability: [0; N_CAPABILITY], yield_of: vec![1.0; n], thrift_of: Vec::new(), common: SkillId(TOIL),
        landmarks: Landmarks { house: BuildingTypeId(COT), hall: BuildingTypeId(MOOT), watch_house: BuildingTypeId(LOCK), market: BuildingTypeId(MARKET), square: BuildingTypeId(SQUARE), green: BuildingTypeId(GREEN), school: BuildingTypeId(SCHOOL), store: BuildingTypeId(STORE) },
        founding: Vec::new(), base_wage: 4.0, want_fall: crate::life::WANT_FALL, lending: None,
    };
    finish(&mut c);
    c
}

/// The reference world as bands find it: the reference codex, with its tull and osk eaten as they come from the
/// land (a raw root as a handful of osk is, a fifth of a customary meal), its seasons laid by hand (tull best in
/// the long light and lean in the frost; osk ripening in the long light), and the work of winning each set from what
/// foragers are found to win of roots and of seeds (`bands::forage_rates`).
pub fn land() -> Codex {
    let mut c = reference();
    let n = c.practices.len() as u16;
    let raw = 0.2 * 1.13 * c.want_fall[Want::Sustenance as usize] / 3.0;
    c.practices.push(practice(n, "a raw tull", Venue::Anywhere, Co::Alone, &[(TULL, 1.0)], &[], 1, &[(Want::Sustenance, raw)], (0.0, 24.0), 0.0));
    for r in c.recipes.iter_mut() {
        match r.outputs.first().map(|x| x.0.0) { Some(TULL) => r.season = vec![1.4, 0.6], Some(OSK) => r.season = vec![1.8, 0.2], _ => {} }
    }
    super::bands::wild(&mut c);
    let kind = |g: GoodId| match g.0 { TULL => Some(super::bands::Forage::Root), OSK => Some(super::bands::Forage::Seed), _ => None };
    super::bands::digest(&mut c, kind);
    super::bands::forage_rates(&mut c, kind);
    c
}

/// Price the goods at their labour cost and scale every hour by one factor until the subsistence standard takes half
/// the town's labour (as the generator settles its worlds); then the land's renewal and the founding plan.
fn finish(c: &mut Codex) {
    let price = |c: &mut Codex| {
        let costs = planner::unit_costs(c, true);
        for g in c.goods.iter_mut() {
            let h = costs.hours[g.id.ix()];
            let h = if h.is_finite() { h } else { 0.0 };
            g.labour_hours = h;
            g.base_price = h * c.base_wage;
            g.outside_price = if g.tradeable { g.base_price * 1.3 } else { 0.0 };
        }
    };
    for _ in 0..8 {
        set_renewal(c);
        price(c);
        let p = planner::plan(c);
        if p.subsistence <= 0.0 || !p.subsistence.is_finite() { break; }
        let s = 0.5 * p.supply / p.subsistence;
        for r in c.recipes.iter_mut() {
            for l in r.labour.iter_mut() { l.1 *= s; }
            r.overhead_hours *= s;
        }
        for t in c.buildings.iter_mut() { t.build_hours *= s; }
        if (s - 1.0).abs() < 0.002 { break; }
    }
    set_renewal(c);
    price(c);
    c.founding = planner::plan(c).stations.into_iter().filter(|x| x.1 > 0.0).collect();
}

/// What a tile of each kind of land regains a day: what its stations draw on a working day, and half as much again.
fn set_renewal(c: &mut Codex) {
    let wd = (7.0 - c.culture.rest_days.len() as f32) / 7.0;
    for i in 0..c.resources.len() {
        let draw = planner::tile_draw(c, ResourceId(i as u16));
        if draw > 0.0 { c.resources[i].renewal = draw * wd * 1.5; }
    }
}
