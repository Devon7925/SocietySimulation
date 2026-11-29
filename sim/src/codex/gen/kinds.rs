//! What the generator knows about the *forms* things can take on any world:
//! a root, a thread, a loaf, a lock, a night's lodging. A form says what a
//! thing is for and the ways it might be made; which forms a world has, what
//! each is made of here, by which craft, in what premises and under what
//! name is drawn from the seed. None of this reaches the codex except as
//! structure and as the words of a gloss.
use crate::codex::GoodClass;
use GoodClass::*;

/// A form. The order is the order of making: nothing is made from a form that comes after it
/// (tools aside, which are handed out once everything exists).
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord, Hash)]
#[rustfmt::skip]
pub(crate) enum K {
    // what the land gives
    Root, Grain, Fruit, Leaf, Fungus, Beast, Fish, Sap, Reed, Fleece, Wood, Stone, Clay, Ore, Sand, Salt, Peat, Water, Potent,
    // made to be made into something else
    Fuel, Meal, Flesh, Hide, Bone, Fat, Thread, Cloth, Leather, Binder, Timber, Block, Metal, Glass, Dye, Extract, Essence, Page, Ink, Fitting, Rope,
    // used up
    Staple, Dish, Preserve, Sweet, Brew, Liquor, Smoke, Light, Remedy, Soap, Scent, Draught, Incense,
    // kept by a household
    Garment, Finery, Bedding, Seat, Pot, Cups, Instrument, Game, Jewel, Charm, Lock, Lamp, Book, Idol, Weapon, Pipe,
    // kept by a firm
    HandTool, Frame, Vat, Cart, Net, Quern, Still, Press,
    // done for someone
    Board, Cup, Night, Show, Play, Bath, Cure, Lesson, Office, Handling, Trim, Guard, Warding, Reading,
}
use K::*;

/// A family of work. A world folds these into its own crafts (`Gen::crafts`), some worlds keeping apart what others join.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub(crate) enum Craft {
    Common, Land, Hearth, Loom, Hide, Hew, Stone, Fire, Still, Scribe, Host, Play, Tend, Teach, Guard, Ward, Build,
}
pub(crate) const N_CRAFT: usize = 17;
pub(crate) const ALL_CRAFTS: [Craft; N_CRAFT] = [
    Craft::Common, Craft::Land, Craft::Hearth, Craft::Loom, Craft::Hide, Craft::Hew, Craft::Stone, Craft::Fire, Craft::Still, Craft::Scribe,
    Craft::Host, Craft::Play, Craft::Tend, Craft::Teach, Craft::Guard, Craft::Ward, Craft::Build,
];

/// A kind of premises. Likewise folded by each world into its own building types.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub(crate) enum Shop {
    Mill, Bake, Brew, Weave, Tan, Joiner, Kiln, Forge, Stillroom, Script, Bench,
    Eatery, Tavern, Inn, Stage, Den, Bathhouse, Healer, School, Temple, Bank, Groomer, GuardPost, WardHouse, Seer,
}
impl Shop {
    pub fn is_works(self) -> bool { self <= Shop::Bench }
}

/// What a body of learning is about. A world gathers these into its fields.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub(crate) enum Theme {
    Land, Hearth, Thread, Fire, Raising, Body, Number, Unseen, Arms,
}
pub(crate) const N_THEME: usize = 9;
pub(crate) const ALL_THEMES: [Theme; N_THEME] = [Theme::Land, Theme::Hearth, Theme::Thread, Theme::Fire, Theme::Raising, Theme::Body, Theme::Number, Theme::Unseen, Theme::Arms];
impl Theme {
    pub fn of(c: Craft) -> Theme {
        match c {
            Craft::Common | Craft::Land => Theme::Land,
            Craft::Hearth | Craft::Host => Theme::Hearth,
            Craft::Loom | Craft::Hide => Theme::Thread,
            Craft::Stone | Craft::Fire => Theme::Fire,
            Craft::Hew | Craft::Build => Theme::Raising,
            Craft::Tend | Craft::Still => Theme::Body,
            Craft::Scribe | Craft::Teach | Craft::Play => Theme::Number,
            Craft::Ward => Theme::Unseen,
            Craft::Guard => Theme::Arms,
        }
    }
    pub fn phrase(self) -> &'static str {
        ["growing and gathering", "the hearth and the table", "thread and hide", "fire and stone", "building and carriage", "bodies and their cures", "number, word and record", "the unseen", "arms and the watch"][self as usize]
    }
}

/// How much a world needs a form.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Need {
    /// Every world has one, known at the founding.
    Must,
    /// Most worlds.
    Usual,
    /// Some worlds.
    Maybe,
    /// Only where the world is strange enough to have the stuff for it.
    Strange,
}

/// One way of making a form: a good from each slot (any of the listed forms will do), perhaps heat, perhaps tools.
pub(crate) struct Route {
    /// Overrides the form's own nouns where the way of making decides what the thing is ("tapers", not "a light").
    pub noun: &'static str,
    /// "ground from", "woven of": the gloss is "<noun> <verb> <inputs>".
    pub verb: &'static str,
    /// The first slot must be filled; a later one is left out where the world has nothing for it.
    pub ins: &'static [(&'static [K], f32)],
    /// Units of fuel a batch burns.
    pub heat: f32,
    pub tools: &'static [K],
    pub craft: Craft,
    pub shop: Shop,
    pub hours: f32,
    pub out: f32,
    /// Forms that come out alongside.
    pub by: &'static [(K, f32)],
    pub strange: bool,
}

pub(crate) struct Spec {
    pub k: K,
    pub class: GoodClass,
    pub need: Need,
    /// Plain words for it; a leading `*` marks one that takes no article ("*beams").
    pub nouns: &'static [&'static str],
    /// Words that may go before the noun where taste does not supply one.
    pub adjs: &'static [&'static str],
    pub unit: &'static str,
    pub bulk: f32,
    pub perish: f32,
    pub life: f32,
    /// How readily a world has several of it.
    pub more: f32,
    /// Made of the better grade of a stuff where there is one.
    pub fine: bool,
    pub vice: f32,
    pub routes: &'static [Route],
}

const fn rt(verb: &'static str, ins: &'static [(&'static [K], f32)], heat: f32, tools: &'static [K], craft: Craft, shop: Shop, hours: f32, out: f32) -> Route {
    Route { noun: "", verb, ins, heat, tools, craft, shop, hours, out, by: &[], strange: false }
}
const fn sp(k: K, class: GoodClass, need: Need, nouns: &'static [&'static str], unit: &'static str, bulk: f32, perish: f32, life: f32, more: f32, routes: &'static [Route]) -> Spec {
    Spec { k, class, need, nouns, adjs: &[], unit, bulk, perish, life, more, fine: false, vice: 0.0, routes }
}

const EDIBLE: &[K] = &[Root, Grain, Fruit, Fungus];
const GREEN: &[K] = &[Leaf, Fungus, Root, Sap, Fruit];
const HARD: &[K] = &[Bone, Stone, Wood];
const SHEET: &[K] = &[Cloth, Leather];
const STRING: &[K] = &[Thread, Rope, Hide, Leather];
use Craft as C;
use Need::*;
use Shop as S;

pub(crate) fn spec(k: K) -> &'static Spec {
    &SPECS[k as usize]
}
pub(crate) fn n_kinds() -> usize {
    SPECS.len()
}

/// Units of a raw form that four hours' gathering brings in, before the world's own luck with it.
pub(crate) fn raw_yield(k: K) -> f32 {
    match k {
        Root => 18.0, Grain => 13.0, Fruit => 15.0, Leaf => 12.0, Fungus => 10.0, Beast => 1.6, Fish => 10.0, Sap => 9.0, Reed => 16.0, Fleece => 6.0,
        Wood => 8.0, Stone => 5.0, Clay => 10.0, Ore => 4.0, Sand => 8.0, Salt => 6.0, Peat => 10.0, Water => 30.0, Potent => 3.0,
        _ => 1.0,
    }
}

#[rustfmt::skip]
pub(crate) static SPECS: &[Spec] = &[
    // ---- what the land gives
    sp(Root, Raw, Must, &["root", "tuber", "bulb", "corm"], "basket", 0.6, 0.02, 0.0, 1.0, &[]),
    sp(Grain, Raw, Must, &["grain", "seed", "kernel", "pulse"], "measure", 0.5, 0.005, 0.0, 1.0, &[]),
    sp(Fruit, Raw, Must, &["fruit", "berry", "pod", "gourd"], "basket", 0.6, 0.08, 0.0, 1.0, &[]),
    sp(Leaf, Raw, Must, &["leaf", "frond", "moss", "herb"], "bundle", 0.4, 0.05, 0.0, 1.0, &[]),
    sp(Fungus, Raw, Must, &["fungus", "cap", "puffball", "bracket"], "basket", 0.5, 0.06, 0.0, 1.0, &[]),
    Spec { adjs: &["slow", "horned", "shaggy", "six-legged", "armoured", "long-necked", "burrowing", "flightless"], ..sp(Beast, Raw, Must, &["herd-beast", "grazer", "crawler", "fowl"], "head", 6.0, 0.1, 0.0, 1.0, &[]) },
    Spec { adjs: &["blind", "spiny", "silver", "fat", "many-finned", "soft-shelled"], ..sp(Fish, Raw, Must, &["swimmer", "eel", "shell-creature", "mud-crawler"], "catch", 0.8, 0.2, 0.0, 1.0, &[]) },
    sp(Sap, Raw, Must, &["sap", "nectar", "milk", "gum"], "jar", 0.8, 0.05, 0.0, 1.0, &[]),
    Spec { adjs: &["tall", "tough", "hollow", "silver", "creeping", "jointed"], ..sp(Reed, Raw, Must, &["reed", "stalk", "vine", "rush"], "bundle", 1.0, 0.005, 0.0, 1.0, &[]) },
    Spec { adjs: &["long", "curled", "oily", "fine", "coarse"], ..sp(Fleece, Raw, Must, &["fleece", "down", "hair", "floss"], "sack", 0.8, 0.0, 0.0, 1.0, &[]) },
    Spec { adjs: &["pale", "dense", "springy", "black", "hollow", "scented", "red"], ..sp(Wood, Raw, Must, &["wood", "cane", "heartwood", "trunk-wood"], "load", 3.0, 0.0, 0.0, 1.0, &[]) },
    Spec { adjs: &["grey", "soft", "banded", "ringing", "white", "flaking"], ..sp(Stone, Raw, Must, &["stone", "slate", "chalk", "flint"], "load", 4.0, 0.0, 0.0, 1.0, &[]) },
    Spec { adjs: &["red", "white", "greasy", "blue", "yellow"], ..sp(Clay, Raw, Must, &["clay", "mud", "silt", "marl"], "load", 3.0, 0.0, 0.0, 1.0, &[]) },
    Spec { adjs: &["red", "green", "heavy", "glittering", "black", "brittle"], ..sp(Ore, Raw, Must, &["ore", "glance", "nodule", "lode-rock"], "load", 4.0, 0.0, 0.0, 1.0, &[]) },
    Spec { adjs: &["white", "black", "fine", "sharp", "glassy"], ..sp(Sand, Raw, Must, &["sand", "grit", "ash-sand", "shingle"], "load", 3.0, 0.0, 0.0, 1.0, &[]) },
    Spec { adjs: &["white", "pink", "bitter", "grey", "coarse"], ..sp(Salt, Raw, Must, &["salt", "crust-salt", "crystal", "rime"], "sack", 1.0, 0.0, 0.0, 1.0, &[]) },
    Spec { adjs: &["black", "brown", "fibrous", "oily", "crumbling"], ..sp(Peat, Raw, Must, &["peat", "turf", "tar", "black earth"], "load", 3.0, 0.0, 0.0, 1.0, &[]) },
    Spec { adjs: &["sweet", "hard", "warm", "cold", "chalky"], ..sp(Water, Raw, Must, &["water", "spring-water", "seep-water"], "cask", 2.0, 0.0, 0.0, 1.0, &[]) },
    Spec { adjs: &["cold", "singing", "slow", "restless", "pale", "heavy", "whispering", "bright"], ..sp(Potent, Raw, Strange, &["mist", "glimmer", "hum", "dew", "ember", "dust"], "flask", 0.3, 0.08, 0.0, 1.0, &[]) },

    // ---- made to be made into something else
    sp(Fuel, Consumable, Must, &["firing", "fuel"], "bundle", 2.0, 0.0, 0.0, 0.8, &[
        Route { noun: "*billets", ..rt("split from", &[(&[Wood], 2.0)], 0.0, &[HandTool], C::Common, S::Joiner, 2.0, 5.0) },
        Route { noun: "*turves", ..rt("cut and dried from", &[(&[Peat], 3.0)], 0.0, &[], C::Common, S::Joiner, 2.0, 4.0) },
        Route { noun: "*faggots", ..rt("bundled from", &[(&[Reed], 6.0)], 0.0, &[], C::Common, S::Joiner, 2.0, 4.0) },
        Route { noun: "*coals", ..rt("charred from", &[(&[Wood, Bone], 4.0)], 0.0, &[], C::Fire, S::Kiln, 4.0, 6.0) },
        Route { noun: "*fat-cakes", ..rt("pressed from", &[(&[Fat], 2.0), (&[Reed, Leaf, Peat], 2.0)], 0.0, &[Press], C::Common, S::Joiner, 2.0, 5.0) },
        Route { noun: "*ember-stones", strange: true, ..rt("kindled from", &[(&[Potent], 1.0), (&[Stone, Clay, Sand], 2.0)], 0.0, &[], C::Ward, S::Stillroom, 2.0, 5.0) },
    ]),
    sp(Meal, Material, Usual, &["meal", "flour", "*grits", "paste"], "measure", 0.5, 0.01, 0.0, 0.7, &[
        rt("pounded from", &[(EDIBLE, 6.0)], 0.0, &[Quern], C::Hearth, S::Mill, 3.0, 5.0),
        rt("dried and sifted from", &[(&[Root, Fungus, Leaf], 6.0)], 0.5, &[], C::Hearth, S::Mill, 3.0, 4.5),
    ]),
    sp(Flesh, Material, Usual, &["meat", "flesh", "*cuts"], "cut", 0.5, 0.15, 0.0, 0.5, &[
        Route { by: &[(Hide, 1.0), (Bone, 1.5), (Fat, 1.0)], ..rt("cut from", &[(&[Beast], 1.0)], 0.0, &[HandTool], C::Hearth, S::Tan, 2.0, 6.0) },
        Route { by: &[(Fat, 0.6), (Bone, 0.8)], ..rt("cleaned from", &[(&[Fish], 4.0)], 0.0, &[HandTool], C::Hearth, S::Tan, 2.0, 4.0) },
    ]),
    sp(Hide, Material, Usual, &["hide", "pelt", "skin"], "skin", 1.0, 0.02, 0.0, 0.2, &[]),
    sp(Bone, Material, Usual, &["bone", "horn", "shell", "scale"], "bundle", 1.0, 0.0, 0.0, 0.2, &[]),
    sp(Fat, Material, Usual, &["fat", "tallow", "oil", "grease"], "jar", 0.8, 0.02, 0.0, 0.3, &[
        Route { by: &[(Meal, 1.5)], ..rt("pressed from", &[(&[Fruit, Grain, Fish, Fungus], 5.0)], 0.0, &[Press], C::Hearth, S::Mill, 2.0, 2.5) },
    ]),
    sp(Thread, Material, Must, &["thread", "yarn", "twine", "strand"], "skein", 0.3, 0.0, 0.0, 0.7, &[
        rt("spun from", &[(&[Reed, Fleece, Leaf], 4.0)], 0.0, &[Frame], C::Loom, S::Weave, 4.0, 5.0),
        rt("drawn from", &[(&[Sap], 3.0)], 0.5, &[], C::Loom, S::Weave, 3.0, 4.0),
        rt("cut from", &[(&[Hide], 1.0)], 0.0, &[HandTool], C::Hide, S::Tan, 2.0, 5.0),
    ]),
    sp(Cloth, Material, Must, &["cloth", "weave", "web", "stuff"], "bolt", 1.0, 0.0, 0.0, 0.8, &[
        rt("woven of", &[(&[Thread], 5.0)], 0.0, &[Frame], C::Loom, S::Weave, 5.0, 2.0),
        Route { noun: "felt", ..rt("felted from", &[(&[Fleece], 5.0)], 0.0, &[], C::Loom, S::Weave, 4.0, 2.0) },
        Route { noun: "bark-cloth", ..rt("beaten from", &[(&[Reed, Leaf], 8.0), (&[Water], 2.0)], 0.0, &[HandTool], C::Loom, S::Weave, 5.0, 2.0) },
    ]),
    sp(Leather, Material, Usual, &["leather", "worked hide"], "skin", 1.0, 0.0, 0.0, 0.4, &[
        rt("cured from", &[(&[Hide], 2.0), (&[Salt, Leaf, Fat, Extract], 1.0)], 0.0, &[Vat], C::Hide, S::Tan, 4.0, 2.0),
    ]),
    sp(Binder, Material, Must, &["mortar", "glue", "pitch", "daub"], "tub", 1.0, 0.0, 0.0, 0.4, &[
        rt("burnt from", &[(&[Stone, Bone], 3.0)], 1.5, &[], C::Stone, S::Kiln, 3.0, 4.0),
        rt("boiled from", &[(&[Sap, Hide, Fish], 3.0)], 1.0, &[Vat], C::Still, S::Brew, 3.0, 4.0),
        rt("puddled from", &[(&[Clay, Peat], 4.0), (&[Water], 2.0)], 0.0, &[], C::Stone, S::Kiln, 2.0, 4.0),
    ]),
    sp(Timber, Material, Must, &["*beams", "*planks", "*poles", "*staves"], "load", 3.0, 0.0, 0.0, 0.5, &[
        Route { by: &[(Fuel, 1.0)], ..rt("hewn from", &[(&[Wood], 3.0)], 0.0, &[HandTool], C::Hew, S::Joiner, 4.0, 2.5) },
        rt("bound from", &[(&[Reed], 10.0), (&[Binder, Rope], 1.0)], 0.0, &[], C::Hew, S::Joiner, 4.0, 2.0),
    ]),
    sp(Block, Material, Must, &["*blocks", "*bricks", "*slabs", "*tiles"], "load", 4.0, 0.0, 0.0, 0.5, &[
        rt("cut from", &[(&[Stone], 3.0)], 0.0, &[HandTool], C::Stone, S::Kiln, 4.0, 2.5),
        rt("fired from", &[(&[Clay], 6.0)], 2.0, &[], C::Stone, S::Kiln, 5.0, 4.0),
        rt("cast from", &[(&[Sand], 5.0), (&[Binder], 1.0)], 0.0, &[], C::Stone, S::Kiln, 4.0, 3.0),
    ]),
    sp(Metal, Material, Usual, &["metal", "bright metal", "dark metal", "soft metal"], "bar", 2.0, 0.0, 0.0, 0.6, &[
        Route { by: &[(Block, 0.5)], ..rt("smelted from", &[(&[Ore], 4.0)], 3.0, &[HandTool], C::Fire, S::Forge, 5.0, 2.0) },
        Route { strange: true, ..rt("quickened out of", &[(&[Ore], 3.0), (&[Essence, Potent], 0.5)], 0.0, &[], C::Fire, S::Forge, 3.0, 2.0) },
    ]),
    sp(Glass, Material, Maybe, &["glass", "clear glass", "smoky glass"], "pane", 1.0, 0.0, 0.0, 0.4, &[
        rt("melted from", &[(&[Sand], 4.0), (&[Salt], 1.0)], 3.0, &[], C::Fire, S::Forge, 5.0, 3.0),
        Route { strange: true, ..rt("grown from", &[(&[Sand, Stone, Salt], 2.0), (&[Potent, Essence], 1.0)], 0.0, &[Vat], C::Fire, S::Forge, 4.0, 3.0) },
    ]),
    sp(Dye, Material, Must, &["dye", "stain", "pigment", "wash"], "pot", 0.3, 0.0, 0.0, 0.6, &[
        rt("steeped from", &[(&[Leaf, Fruit, Fungus, Root], 4.0), (&[Water], 2.0)], 0.5, &[Vat], C::Still, S::Brew, 3.0, 3.0),
        rt("ground from", &[(&[Ore, Stone, Bone, Clay], 2.0), (&[Fat], 0.5)], 0.0, &[Quern], C::Still, S::Brew, 3.0, 3.0),
    ]),
    sp(Extract, Material, Must, &["extract", "tincture", "decoction"], "phial", 0.2, 0.01, 0.0, 0.6, &[
        rt("steeped from", &[(GREEN, 3.0), (&[Water], 1.0)], 0.5, &[Vat], C::Still, S::Stillroom, 3.0, 3.0),
        rt("pressed from", &[(&[Leaf, Fungus, Fruit], 5.0)], 0.0, &[Press], C::Still, S::Stillroom, 2.0, 2.0),
    ]),
    sp(Essence, Material, Strange, &["essence", "quintessence", "spirit"], "phial", 0.2, 0.02, 0.0, 0.8, &[
        Route { strange: true, ..rt("condensed from", &[(&[Potent], 3.0)], 1.0, &[Still], C::Still, S::Stillroom, 4.0, 2.0) },
        Route { strange: true, ..rt("caught from", &[(&[Potent], 2.0), (&[Glass, Fat, Water, Salt], 1.0)], 0.0, &[Vat], C::Still, S::Stillroom, 3.0, 2.0) },
    ]),
    sp(Page, Material, Must, &["*sheets", "*leaves for writing", "scroll-stuff"], "quire", 0.3, 0.0, 0.0, 0.3, &[
        rt("pressed from", &[(&[Reed, Leaf, Cloth], 4.0), (&[Water], 2.0)], 0.0, &[Press], C::Scribe, S::Script, 4.0, 6.0),
        rt("scraped from", &[(&[Hide], 1.0)], 0.0, &[HandTool], C::Scribe, S::Script, 3.0, 4.0),
    ]),
    sp(Ink, Material, Must, &["ink", "writing-black"], "pot", 0.2, 0.0, 0.0, 0.2, &[
        rt("mixed from", &[(&[Dye], 1.0), (&[Binder, Fat, Sap], 0.5)], 0.0, &[], C::Scribe, S::Script, 2.0, 4.0),
    ]),
    sp(Fitting, Material, Must, &["*fittings", "*pegs and hooks", "*pins and rings"], "set", 0.5, 0.0, 0.0, 0.5, &[
        rt("wrought from", &[(&[Metal], 1.0)], 1.0, &[HandTool], C::Fire, S::Forge, 4.0, 4.0),
        rt("carved from", &[(HARD, 2.0)], 0.0, &[HandTool], C::Hew, S::Bench, 4.0, 3.0),
        rt("fired from", &[(&[Clay], 2.0)], 1.0, &[], C::Stone, S::Kiln, 3.0, 3.0),
    ]),
    sp(Rope, Material, Usual, &["rope", "cord", "cable"], "coil", 1.0, 0.0, 0.0, 0.3, &[
        rt("plaited from", &[(&[Thread], 4.0)], 0.0, &[], C::Loom, S::Weave, 3.0, 2.0),
        rt("twisted from", &[(&[Reed, Hide, Leaf], 5.0)], 0.0, &[], C::Loom, S::Weave, 3.0, 2.0),
    ]),

    // ---- used up
    sp(Staple, Consumable, Must, &["loaf", "flat cake", "porridge", "mash", "dumpling"], "meal", 0.33, 0.2, 0.0, 1.6, &[
        Route { noun: "loaf", ..rt("baked from", &[(&[Meal], 4.0), (&[Water], 1.0)], 1.0, &[Pot], C::Hearth, S::Bake, 3.0, 12.0) },
        Route { noun: "mash", ..rt("boiled from", &[(&[Root, Grain, Fungus], 5.0)], 1.0, &[Pot], C::Hearth, S::Bake, 2.0, 10.0) },
        Route { noun: "dumpling", ..rt("steamed from", &[(&[Meal], 3.0), (&[Fat, Fruit, Leaf], 1.0)], 1.0, &[Pot], C::Hearth, S::Bake, 3.0, 11.0) },
        Route { noun: "flat cake", ..rt("griddled from", &[(&[Meal, Grain], 4.0)], 1.0, &[Pot], C::Hearth, S::Bake, 3.0, 11.0) },
    ]),
    sp(Dish, Consumable, Usual, &["stew", "roast", "pie", "broth", "hash"], "meal", 0.4, 0.3, 0.0, 1.3, &[
        Route { noun: "stew", ..rt("stewed from", &[(&[Flesh], 2.0), (&[Root, Leaf, Fungus, Meal], 3.0)], 1.0, &[Pot], C::Hearth, S::Bake, 3.0, 8.0) },
        Route { noun: "hash", ..rt("fried from", &[(&[Root, Fungus, Grain, Meal], 4.0), (&[Fat], 1.0)], 1.0, &[Pot], C::Hearth, S::Bake, 3.0, 8.0) },
        Route { noun: "pie", ..rt("baked from", &[(&[Flesh, Fruit, Fungus], 2.0), (&[Meal], 2.0)], 1.0, &[], C::Hearth, S::Bake, 3.0, 8.0) },
        Route { noun: "broth", ..rt("simmered from", &[(&[Bone, Flesh, Fish, Fungus], 2.0), (&[Leaf, Root, Grain], 2.0)], 1.0, &[Pot], C::Hearth, S::Bake, 3.0, 8.0) },
    ]),
    sp(Preserve, Consumable, Usual, &["ration"], "meal", 0.25, 0.004, 0.0, 0.6, &[
        Route { noun: "salted ration", ..rt("salted down from", &[(&[Flesh, Fish, Fungus, Root], 3.0), (&[Salt], 1.0)], 0.0, &[Vat], C::Hearth, S::Bake, 2.0, 6.0) },
        Route { noun: "smoked ration", ..rt("smoked from", &[(&[Flesh, Fish, Fruit, Fungus], 3.0)], 1.0, &[], C::Hearth, S::Bake, 3.0, 6.0) },
        Route { noun: "dried ration", ..rt("dried from", &[(&[Fruit, Fungus, Root, Fish], 4.0)], 0.0, &[], C::Hearth, S::Bake, 2.0, 6.0) },
    ]),
    sp(Sweet, Consumable, Maybe, &["sweet", "comfit", "syrup-cake"], "piece", 0.1, 0.02, 0.0, 0.7, &[
        rt("boiled down from", &[(&[Sap, Fruit], 4.0)], 1.0, &[Pot], C::Hearth, S::Bake, 3.0, 8.0),
        rt("baked from", &[(&[Meal], 1.0), (&[Sap, Fruit], 2.0), (&[Fat], 0.5)], 1.0, &[], C::Hearth, S::Bake, 3.0, 8.0),
    ]),
    sp(Brew, Consumable, Usual, &["infusion", "steeping-blend", "hot drink"], "pot", 0.2, 0.01, 0.0, 0.9, &[
        rt("dried and blended from", &[(&[Leaf, Fungus, Fruit, Root], 3.0)], 0.3, &[], C::Hearth, S::Brew, 2.0, 10.0),
        rt("roasted from", &[(&[Grain, Root, Fruit], 3.0)], 0.5, &[Pot], C::Hearth, S::Brew, 2.0, 10.0),
    ]),
    Spec { vice: 0.6, ..sp(Liquor, Consumable, Usual, &["strong drink", "ferment", "heady drink", "sour drink"], "jug", 1.0, 0.01, 0.0, 1.1, &[
        rt("fermented from", &[(&[Fruit, Grain, Sap, Root], 5.0), (&[Water], 2.0)], 0.0, &[Vat], C::Hearth, S::Brew, 3.0, 5.0),
        rt("brewed from", &[(&[Meal, Grain], 3.0), (&[Leaf, Fruit, Sap], 1.0), (&[Water], 2.0)], 1.0, &[Vat], C::Hearth, S::Brew, 4.0, 6.0),
    ]) },
    Spec { vice: 0.7, ..sp(Smoke, Consumable, Maybe, &["smoking-leaf", "chewing-leaf", "snuff"], "twist", 0.1, 0.01, 0.0, 0.5, &[
        rt("cured from", &[(&[Leaf, Fungus], 3.0)], 0.3, &[], C::Hearth, S::Brew, 2.0, 6.0),
        rt("rolled from", &[(&[Leaf], 2.0), (&[Sap, Extract], 0.5)], 0.0, &[], C::Hearth, S::Brew, 2.0, 6.0),
    ]) },
    sp(Light, Consumable, Usual, &["light"], "night's worth", 0.2, 0.0, 0.0, 0.5, &[
        Route { noun: "*tapers", ..rt("dipped from", &[(&[Fat], 2.0), (&[Thread, Reed], 1.0)], 0.0, &[], C::Hearth, S::Bench, 2.0, 8.0) },
        Route { noun: "lamp-oil", ..rt("pressed from", &[(&[Fruit, Grain, Fish], 5.0)], 0.0, &[Press], C::Hearth, S::Mill, 2.0, 5.0) },
        Route { noun: "*rushlights", ..rt("soaked from", &[(&[Reed], 3.0), (&[Sap, Fat], 1.0)], 0.0, &[], C::Hearth, S::Bench, 2.0, 7.0) },
        Route { noun: "*glow-jars", strange: true, ..rt("filled from", &[(&[Potent, Essence], 1.0), (&[Glass, Clay], 1.0)], 0.0, &[], C::Ward, S::Stillroom, 2.0, 6.0) },
    ]),
    sp(Remedy, Consumable, Must, &["salve", "physic", "poultice", "cordial"], "dose", 0.1, 0.01, 0.0, 0.8, &[
        rt("mixed from", &[(&[Extract], 1.0), (&[Fat, Liquor, Sap, Water], 1.0)], 0.0, &[], C::Tend, S::Stillroom, 2.0, 6.0),
        rt("simmered from", &[(&[Extract], 1.0), (&[Root, Leaf, Fungus], 2.0)], 0.5, &[Pot], C::Tend, S::Stillroom, 2.0, 6.0),
        Route { strange: true, ..rt("quickened from", &[(&[Extract], 1.0), (&[Essence], 0.5)], 0.0, &[], C::Tend, S::Stillroom, 2.0, 6.0) },
    ]),
    sp(Soap, Consumable, Usual, &["soap", "scouring-paste", "wash-cake"], "cake", 0.2, 0.0, 0.0, 0.3, &[
        rt("boiled from", &[(&[Fat], 2.0), (&[Salt, Peat, Wood], 1.0)], 1.0, &[Vat], C::Still, S::Brew, 3.0, 10.0),
        rt("ground from", &[(&[Stone, Clay, Sand, Salt], 2.0), (&[Leaf, Sap, Root], 1.0)], 0.0, &[Quern], C::Still, S::Brew, 2.0, 8.0),
    ]),
    sp(Scent, Consumable, Maybe, &["scent", "unguent", "perfume"], "vial", 0.05, 0.0, 0.0, 0.5, &[
        rt("blended from", &[(&[Extract], 1.0), (&[Fat, Liquor], 1.0)], 0.0, &[], C::Still, S::Stillroom, 2.0, 5.0),
        Route { strange: true, ..rt("fixed from", &[(&[Extract], 1.0), (&[Essence], 0.3)], 0.0, &[], C::Still, S::Stillroom, 2.0, 5.0) },
    ]),
    sp(Draught, Consumable, Strange, &["draught", "philtre", "elixir", "potion"], "dose", 0.1, 0.01, 0.0, 1.6, &[
        Route { strange: true, ..rt("mixed from", &[(&[Essence], 1.0), (&[Liquor, Brew, Sap, Extract, Water], 1.0)], 0.0, &[], C::Still, S::Stillroom, 2.0, 4.0) },
    ]),
    sp(Incense, Consumable, Usual, &["incense", "smoke-offering", "burning-stick"], "stick", 0.05, 0.0, 0.0, 0.4, &[
        rt("rolled from", &[(&[Sap, Leaf, Fungus, Wood], 2.0), (&[Binder, Fat], 0.5)], 0.0, &[], C::Ward, S::Bench, 2.0, 8.0),
        rt("dried from", &[(&[Leaf, Fungus, Fruit], 3.0)], 0.0, &[], C::Ward, S::Bench, 2.0, 8.0),
        Route { strange: true, ..rt("steeped from", &[(&[Leaf, Wood, Reed], 2.0), (&[Essence, Potent], 0.3)], 0.0, &[], C::Ward, S::Stillroom, 2.0, 8.0) },
    ]),

    // ---- kept by a household
    sp(Garment, Durable, Must, &["coat", "robe", "wrap", "smock", "cloak"], "piece", 1.0, 0.0, 200.0, 1.0, &[
        rt("sewn from", &[(SHEET, 2.0), (&[Thread], 1.0)], 0.0, &[HandTool], C::Loom, S::Weave, 4.0, 2.0),
        rt("cut from", &[(SHEET, 3.0)], 0.0, &[HandTool], C::Loom, S::Weave, 3.0, 2.0),
    ]),
    Spec { fine: true, ..sp(Finery, Durable, Must, &["dress-robe", "mantle", "sash", "headdress"], "piece", 1.0, 0.0, 300.0, 0.8, &[
        rt("sewn from", &[(SHEET, 2.0), (&[Dye], 1.0), (&[Thread, Fitting], 1.0)], 0.0, &[HandTool], C::Loom, S::Weave, 6.0, 1.0),
        rt("worked from", &[(SHEET, 2.0), (&[Bone, Glass, Metal, Fleece], 1.0), (&[Dye], 1.0)], 0.0, &[HandTool], C::Loom, S::Weave, 6.0, 1.0),
    ]) },
    sp(Bedding, Durable, Must, &["pallet", "mattress", "sleeping-mat", "quilt"], "piece", 3.0, 0.0, 250.0, 0.5, &[
        rt("stuffed from", &[(SHEET, 1.0), (&[Fleece, Reed, Leaf], 4.0)], 0.0, &[], C::Loom, S::Weave, 3.0, 1.0),
        Route { noun: "sleeping-mat", ..rt("plaited from", &[(&[Reed, Thread, Rope], 6.0)], 0.0, &[], C::Loom, S::Weave, 3.0, 1.0) },
    ]),
    sp(Seat, Durable, Usual, &["bench", "chest", "table", "settle"], "piece", 4.0, 0.0, 500.0, 0.5, &[
        rt("joined from", &[(&[Timber], 2.0), (&[Fitting, Rope, Binder], 1.0)], 0.0, &[HandTool], C::Hew, S::Joiner, 5.0, 1.0),
        Route { noun: "cushioned ledge", ..rt("built from", &[(&[Block], 2.0), (SHEET, 1.0)], 0.0, &[HandTool], C::Stone, S::Kiln, 5.0, 1.0) },
    ]),
    sp(Pot, Durable, Must, &["cook-pot", "griddle", "cauldron", "hearth-bowl"], "piece", 2.0, 0.0, 300.0, 0.4, &[
        rt("fired from", &[(&[Clay], 3.0)], 1.5, &[], C::Stone, S::Kiln, 3.0, 2.0),
        rt("beaten from", &[(&[Metal], 1.0)], 1.0, &[HandTool], C::Fire, S::Forge, 3.0, 1.0),
        rt("carved from", &[(&[Stone, Wood], 2.0)], 0.0, &[HandTool], C::Stone, S::Kiln, 4.0, 1.0),
    ]),
    sp(Cups, Durable, Usual, &["set of cups", "set of bowls", "drinking-set"], "set", 1.0, 0.0, 200.0, 0.4, &[
        rt("turned from", &[(&[Timber, Wood], 1.0)], 0.0, &[HandTool], C::Hew, S::Joiner, 3.0, 1.0),
        rt("blown from", &[(&[Glass], 1.0)], 1.0, &[], C::Fire, S::Forge, 3.0, 1.0),
        rt("fired from", &[(&[Clay], 2.0)], 1.0, &[], C::Stone, S::Kiln, 3.0, 2.0),
    ]),
    Spec { fine: true, ..sp(Instrument, Durable, Usual, &["stringed frame", "skin drum", "bone flute", "bowed box", "sounding-horn"], "piece", 1.5, 0.0, 400.0, 0.8, &[
        rt("built from", &[(&[Timber, Bone], 1.0), (STRING, 1.0), (&[Fitting], 1.0)], 0.0, &[HandTool], C::Hew, S::Bench, 8.0, 1.0),
        Route { noun: "chime-rack", ..rt("cast from", &[(&[Metal, Glass], 1.0), (&[Fitting, Timber], 1.0)], 1.0, &[HandTool], C::Fire, S::Bench, 8.0, 1.0) },
    ]) },
    sp(Game, Durable, Must, &["board-game", "set of throwing-bones", "set of gaming tiles", "set of counters"], "set", 0.5, 0.0, 400.0, 0.7, &[
        rt("carved from", &[(&[Bone, Stone, Wood, Timber], 1.0)], 0.0, &[HandTool], C::Hew, S::Bench, 4.0, 2.0),
        rt("painted on", &[(&[Cloth, Leather, Page, Block], 1.0), (&[Dye], 1.0)], 0.0, &[], C::Hew, S::Bench, 3.0, 2.0),
    ]),
    Spec { fine: true, ..sp(Jewel, Durable, Usual, &["brooch", "ring", "pendant", "torc", "string of beads"], "piece", 0.05, 0.0, 2000.0, 0.9, &[
        rt("wrought from", &[(&[Metal, Glass], 1.0), (&[Fitting, Dye, Bone], 1.0)], 1.0, &[HandTool], C::Fire, S::Bench, 8.0, 1.0),
        Route { noun: "string of beads", ..rt("strung from", &[(&[Bone, Stone, Glass], 2.0), (&[Thread, Rope], 1.0)], 0.0, &[HandTool], C::Hew, S::Bench, 6.0, 1.0) },
        Route { strange: true, ..rt("set with", &[(&[Essence], 1.0), (&[Metal, Glass, Bone, Stone], 1.0)], 0.0, &[HandTool], C::Ward, S::Bench, 8.0, 1.0) },
    ]) },
    sp(Charm, Durable, Strange, &["charm", "ward-token", "amulet", "talisman"], "piece", 0.05, 0.0, 150.0, 1.4, &[
        Route { strange: true, ..rt("bound from", &[(&[Essence], 1.0), (&[Fitting, Rope, Bone, Thread], 1.0)], 0.0, &[], C::Ward, S::Stillroom, 4.0, 2.0) },
    ]),
    sp(Lock, Durable, Must, &["door-bar", "lock", "latch-and-bolt", "shutter-bar"], "piece", 1.0, 0.0, 600.0, 0.4, &[
        rt("made from", &[(&[Timber, Metal, Block], 1.0), (&[Fitting], 2.0)], 0.0, &[HandTool], C::Hew, S::Bench, 5.0, 1.0),
    ]),
    sp(Lamp, Durable, Usual, &["lamp", "lantern", "taper-stand"], "piece", 0.5, 0.0, 400.0, 0.3, &[
        rt("fired from", &[(&[Clay], 1.0)], 1.0, &[], C::Stone, S::Kiln, 2.0, 2.0),
        rt("made from", &[(&[Metal, Glass], 1.0), (&[Fitting], 1.0)], 0.5, &[HandTool], C::Fire, S::Bench, 4.0, 2.0),
        rt("carved from", &[(HARD, 1.0)], 0.0, &[HandTool], C::Hew, S::Bench, 3.0, 2.0),
    ]),
    Spec { fine: true, ..sp(Book, Durable, Must, &["book", "scroll", "folded book", "tally-book"], "piece", 0.5, 0.0, 600.0, 0.5, &[
        rt("bound from", &[(&[Page], 4.0), (&[Ink], 1.0), (&[Leather, Thread, Cloth, Binder], 1.0)], 0.0, &[], C::Scribe, S::Script, 10.0, 1.0),
    ]) },
    sp(Idol, Durable, Usual, &["house-idol", "hearth-shrine", "spirit-post", "household image"], "piece", 2.0, 0.0, 1500.0, 0.4, &[
        rt("carved from", &[(&[Stone, Timber, Wood, Bone], 2.0)], 0.0, &[HandTool], C::Hew, S::Bench, 6.0, 1.0),
        rt("moulded from", &[(&[Clay], 2.0), (&[Dye], 1.0)], 1.0, &[], C::Stone, S::Kiln, 5.0, 1.0),
    ]),
    sp(Weapon, Durable, Usual, &["spear", "club", "long knife", "sling-staff", "hooked blade"], "piece", 1.5, 0.0, 500.0, 0.6, &[
        rt("made from", &[(&[Metal, Stone, Bone, Glass], 1.0), (&[Timber, Wood], 1.0), (&[Rope, Leather, Thread, Binder], 1.0)], 0.0, &[HandTool], C::Fire, S::Bench, 6.0, 1.0),
    ]),
    sp(Pipe, Durable, Maybe, &["pipe", "smoking-bowl"], "piece", 0.1, 0.0, 300.0, 0.2, &[
        rt("carved from", &[(&[Bone, Stone, Wood, Clay], 1.0)], 0.0, &[HandTool], C::Hew, S::Bench, 2.0, 2.0),
    ]),

    // ---- kept by a firm
    Spec { fine: true, ..sp(HandTool, Tool, Must, &["set of hand-tools", "set of edge-tools", "set of blades and mallets"], "set", 2.0, 0.0, 200.0, 0.7, &[
        rt("made from", &[(&[Metal, Stone, Bone, Glass], 1.0), (&[Timber, Wood], 1.0)], 0.5, &[HandTool], C::Fire, S::Bench, 6.0, 2.0),
    ]) },
    sp(Frame, Tool, Must, &["loom-frame", "spinning-frame", "weaving-rack"], "piece", 6.0, 0.0, 600.0, 0.2, &[
        rt("joined from", &[(&[Timber], 3.0), (&[Rope, Thread, Fitting], 1.0)], 0.0, &[HandTool], C::Hew, S::Joiner, 10.0, 1.0),
    ]),
    sp(Vat, Tool, Must, &["vat", "great jar", "trough", "cask"], "piece", 6.0, 0.0, 400.0, 0.3, &[
        rt("coopered from", &[(&[Timber], 2.0), (&[Fitting, Rope, Binder], 1.0)], 0.0, &[HandTool], C::Hew, S::Joiner, 8.0, 1.0),
        rt("fired from", &[(&[Clay], 5.0)], 2.0, &[], C::Stone, S::Kiln, 6.0, 1.0),
        rt("lined from", &[(&[Block], 2.0), (&[Binder], 1.0)], 0.0, &[HandTool], C::Stone, S::Kiln, 7.0, 1.0),
    ]),
    sp(Cart, Tool, Usual, &["barrow", "sledge", "hand-cart", "drag-frame"], "piece", 8.0, 0.0, 400.0, 0.2, &[
        rt("built from", &[(&[Timber], 3.0), (&[Fitting], 2.0), (&[Rope, Leather], 1.0)], 0.0, &[HandTool], C::Hew, S::Joiner, 12.0, 1.0),
    ]),
    sp(Net, Tool, Usual, &["net", "snare-line", "trap"], "piece", 1.0, 0.0, 120.0, 0.2, &[
        rt("knotted from", &[(&[Rope, Thread], 3.0)], 0.0, &[], C::Loom, S::Weave, 5.0, 1.0),
    ]),
    sp(Quern, Tool, Usual, &["quern", "grinding-stone", "pounding-trough"], "piece", 6.0, 0.0, 800.0, 0.2, &[
        rt("cut from", &[(&[Stone, Block], 2.0)], 0.0, &[HandTool], C::Stone, S::Kiln, 8.0, 1.0),
        rt("hollowed from", &[(&[Wood, Timber], 2.0)], 0.0, &[HandTool], C::Hew, S::Joiner, 6.0, 1.0),
    ]),
    Spec { fine: true, ..sp(Still, Tool, Usual, &["still", "alembic", "condensing-jar"], "piece", 3.0, 0.0, 500.0, 0.2, &[
        rt("made from", &[(&[Glass, Metal, Clay], 2.0), (&[Fitting], 1.0)], 1.0, &[HandTool], C::Fire, S::Bench, 10.0, 1.0),
    ]) },
    sp(Press, Tool, Usual, &["press", "screw-press", "beam-press"], "piece", 8.0, 0.0, 600.0, 0.2, &[
        rt("built from", &[(&[Timber], 2.0), (&[Fitting], 1.0), (&[Block, Stone], 1.0)], 0.0, &[HandTool], C::Hew, S::Joiner, 10.0, 1.0),
    ]),

    // ---- done for someone
    sp(Board, Service, Usual, &["served meal", "hot supper", "place at table"], "sitting", 0.0, 0.0, 0.0, 0.6, &[
        rt("served from", &[(&[Staple, Dish], 12.0), (&[Brew, Liquor], 2.0)], 1.0, &[Pot, Cups, Seat], C::Host, S::Eatery, 4.0, 12.0),
    ]),
    Spec { vice: 0.3, ..sp(Cup, Service, Usual, &["seat and a cup", "round of drink"], "cup", 0.0, 0.0, 0.0, 0.8, &[
        rt("poured from", &[(&[Liquor, Brew], 3.0)], 0.0, &[Cups, Seat], C::Host, S::Tavern, 3.0, 12.0),
    ]) },
    sp(Night, Service, Must, &["night's lodging", "bed for the night"], "night", 0.0, 0.0, 0.0, 0.4, &[
        rt("kept with", &[(&[Fuel], 1.0), (&[Light], 0.5)], 0.0, &[Bedding, Seat], C::Host, S::Inn, 3.0, 6.0),
    ]),
    sp(Show, Service, Usual, &["seat at a performance", "seat at a recital", "place at the dancing", "seat at a telling of tales"], "seat", 0.0, 0.0, 0.0, 0.9, &[
        rt("", &[], 0.0, &[Instrument, Seat], C::Play, S::Stage, 6.0, 30.0),
    ]),
    Spec { vice: 0.5, ..sp(Play, Service, Maybe, &["seat at the gaming tables", "wager at the pits"], "seat", 0.0, 0.0, 0.0, 0.3, &[
        rt("", &[], 0.0, &[Game, Seat], C::Host, S::Den, 4.0, 16.0),
    ]) },
    sp(Bath, Service, Usual, &["hot soak", "steam and scrub"], "bath", 0.0, 0.0, 0.0, 0.3, &[
        rt("heated with", &[(&[Fuel], 2.0), (&[Soap, Scent, Extract], 1.0), (&[Water], 4.0)], 0.0, &[Vat], C::Tend, S::Bathhouse, 4.0, 12.0),
    ]),
    sp(Cure, Service, Must, &["healer's cure", "sickbed tending"], "visit", 0.0, 0.0, 0.0, 0.5, &[
        rt("given with", &[(&[Remedy], 6.0)], 0.0, &[], C::Tend, S::Healer, 4.0, 6.0),
    ]),
    sp(Lesson, Service, Must, &["lesson", "morning's schooling"], "lesson", 0.0, 0.0, 0.0, 0.3, &[
        rt("taught with", &[(&[Page], 1.0), (&[Ink], 0.3)], 0.0, &[Book], C::Teach, S::School, 4.0, 12.0),
    ]),
    sp(Office, Service, Usual, &["place at a led rite", "rite led by an officiant"], "place", 0.0, 0.0, 0.0, 0.3, &[
        rt("offered with", &[(&[Incense], 3.0)], 0.0, &[Idol], C::Ward, S::Temple, 3.0, 40.0),
    ]),
    sp(Handling, Service, Must, &["loan's handling", "keeping of an account"], "handling", 0.0, 0.0, 0.0, 0.0, &[
        rt("written with", &[(&[Page], 1.0), (&[Ink], 0.2)], 0.0, &[Book], C::Scribe, S::Bank, 4.0, 8.0),
    ]),
    sp(Trim, Service, Maybe, &["grooming", "dressing of the hair", "painting of the face"], "sitting", 0.0, 0.0, 0.0, 0.3, &[
        rt("done with", &[(&[Scent, Soap, Dye, Fat], 1.0)], 0.0, &[HandTool], C::Tend, S::Groomer, 4.0, 8.0),
    ]),
    sp(Guard, Service, Usual, &["night's watch on a door", "hired guard for the night"], "night", 0.0, 0.0, 0.0, 0.2, &[
        rt("", &[], 0.0, &[Weapon, Lamp], C::Guard, S::GuardPost, 8.0, 10.0),
    ]),
    sp(Warding, Service, Strange, &["warding", "laying of wards"], "warding", 0.0, 0.0, 0.0, 0.5, &[
        Route { strange: true, ..rt("laid with", &[(&[Essence], 1.0)], 0.0, &[Idol], C::Ward, S::WardHouse, 3.0, 6.0) },
    ]),
    sp(Reading, Service, Strange, &["reading of what is to come", "foretelling"], "reading", 0.0, 0.0, 0.0, 0.4, &[
        Route { strange: true, ..rt("read in", &[(&[Essence, Potent], 1.0)], 0.0, &[], C::Ward, S::Seer, 2.0, 4.0) },
    ]),
];

/// A better grade of a stuff: what is done to it, and what (if the world has it) that takes.
pub(crate) fn refinement(k: K) -> Option<(&'static str, &'static [K], f32)> {
    Some(match k {
        Cloth => ("fulled and bleached", &[Soap, Salt, Water], 0.0),
        Thread => ("combed and twice spun", &[], 0.0),
        Leather => ("oiled and worked supple", &[Fat, Extract], 0.0),
        Metal => ("worked again in the fire until it rings", &[], 2.0),
        Timber => ("seasoned and oiled", &[Fat, Sap], 0.5),
        Glass => ("ground and polished", &[Sand, Salt], 0.0),
        Block => ("dressed square and smooth", &[], 0.0),
        Essence => ("condensed a second time", &[], 1.0),
        Meal => ("sifted fine", &[], 0.0),
        Dye => ("boiled down and fixed", &[Salt, Binder], 1.0),
        Extract => ("drawn off and strengthened", &[Liquor, Fat], 0.5),
        _ => return None,
    })
}
