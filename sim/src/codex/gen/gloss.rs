//! The plain-English gloss of every generated thing, written last, from the
//! structure as it finally stands: a player meets an invented word and the
//! gloss says what the thing is in the mechanics (what it is made of, where,
//! what it is for, what it does).
use super::*;

/// A word for where a thing sits in flavour space, or nothing if it sits near the middle.
/// The four dimensions read, for what is eaten and drunk: sweet-bitter, sharp-mild, rich-thin, heady-earthy;
/// for what is kept or done: bright-sombre, bold-quiet, ornate-plain, outlandish-homely.
pub(crate) fn taste_word(t: &Taste, eaten: bool) -> &'static str {
    let (mut d, mut m) = (0, 0.0f32);
    for (i, x) in t.iter().enumerate() {
        if x.abs() > m {
            d = i;
            m = x.abs();
        }
    }
    if m < 0.3 {
        return "";
    }
    let pos = t[d] > 0.0;
    match (eaten, d, pos) {
        (true, 0, true) => "sweet",
        (true, 0, false) => "bitter",
        (true, 1, true) => "sharp",
        (true, 1, false) => "mild",
        (true, 2, true) => "rich",
        (true, 2, false) => "thin",
        (true, _, true) => "heady",
        (true, _, false) => "earthy",
        (false, 0, true) => "bright",
        (false, 0, false) => "sombre",
        (false, 1, true) => "bold",
        (false, 1, false) => "quiet",
        (false, 2, true) => "ornate",
        (false, 2, false) => "plain",
        (false, _, true) => "outlandish",
        (false, _, false) => "homely",
    }
}

/// "a bitter root", "fine beams": a noun with its describing word and article (a leading `*` marks a noun that takes none).
fn noun_phrase(adj: &str, noun: &str) -> String {
    let (bare, n) = match noun.strip_prefix('*') {
        Some(n) => (true, n),
        None => (false, noun),
    };
    let body = if adj.is_empty() { n.to_string() } else { format!("{adj} {n}") };
    if bare { body } else { format!("{} {}", article(&body), body) }
}

fn with_article(name: &str) -> String {
    format!("{} {}", article(name), name)
}

/// What a form is for, in the practices the generator gives it.
fn use_of(k: K) -> &'static str {
    use K::*;
    match k {
        Staple | Dish => "eaten as a meal",
        Preserve => "eaten anywhere; it keeps",
        Sweet => "eaten for pleasure",
        Brew => "steeped and drunk hot, alone or with friends",
        Liquor => "drunk for pleasure and at table",
        Smoke => "smoked for pleasure",
        Fuel => "burnt for warmth at home and for heat in the works",
        Light => "burnt for light of an evening",
        Remedy => "taken when ailing",
        Soap => "for washing",
        Scent => "worn to be noticed",
        Draught => "taken for what it does",
        Incense => "burnt as an offering",
        Garment => "worn for comfort",
        Finery => "worn to be seen in",
        Bedding => "slept on",
        Seat => "furniture for sitting easy at home",
        Pot => "kept for cooking at home",
        Cups => "kept for serving guests",
        Instrument => "kept and played",
        Game => "kept and played with friends",
        Jewel => "worn to be seen",
        Charm => "hung at the door for safety",
        Lock => "kept on the door for safety",
        Lamp => "kept to burn a light in",
        Book => "kept and read",
        Idol => "kept at home for offerings",
        Weapon => "kept to hand for safety",
        Pipe => "kept for smoking",
        HandTool | Frame | Vat | Cart | Net | Quern | Still | Press => "a tool that wears out in use",
        _ => "",
    }
}

fn names(g: &Gen, goods: &[GoodId]) -> String {
    let v: Vec<String> = goods.iter().map(|x| g.c.goods[x.ix()].name.clone()).collect();
    join_and(&v)
}

/// A recipe's inputs in words: "velk and tsuda", fuel apart ("over a fire of ormul").
fn made_from(g: &Gen, r: &Recipe) -> String {
    let (fuel, stuff): (Vec<GoodId>, Vec<GoodId>) = r.inputs.iter().map(|x| x.0).partition(|x| g.gk[x.ix()] == K::Fuel && g.gk[r.outputs[0].0.ix()] != K::Night && g.gk[r.outputs[0].0.ix()] != K::Bath);
    let mut s = names(g, &stuff);
    if let Some(f) = fuel.first() {
        if s.is_empty() {
            s = format!("over a fire of {}", g.c.goods[f.ix()].name);
        } else {
            s.push_str(&format!(" over a fire of {}", g.c.goods[f.ix()].name));
        }
    }
    s
}

fn effects_clause(c: &Codex, effects: &[Effect]) -> String {
    let v: Vec<String> = effects.iter().map(|e| effects::phrase(e, c)).collect();
    v.join("; ")
}

pub(crate) fn write(g: &mut Gen) {
    g.c.culture.tongue = g.nm.tongue.clone();
    recipe_names(g);

    // ---- goods
    for i in 0..g.c.goods.len() {
        let k = g.gk[i];
        let good = &g.c.goods[i];
        // What is eaten, drunk, smoked or smelt has a taste; what is kept or attended has a look; what is burnt or built with has neither.
        let eaten = matches!(k, K::Root | K::Grain | K::Fruit | K::Leaf | K::Fungus | K::Sap | K::Meal | K::Flesh | K::Staple | K::Dish | K::Preserve | K::Sweet | K::Brew | K::Liquor | K::Smoke | K::Draught | K::Remedy | K::Scent | K::Incense);
        let seen = matches!(good.class, GoodClass::Durable | GoodClass::Service);
        let adj = if !g.gadj[i].is_empty() { g.gadj[i] } else if eaten || seen { taste_word(&good.taste, eaten) } else { "" };
        let what = noun_phrase(adj, g.gnoun[i]);
        let mut s = match (g.gres[i], g.gmade[i], g.gfine_of[i]) {
            (Some(res), _, _) => {
                let won = match g.res_kind[res.ix()] {
                    _ if k == K::Potent => "drawn off at",
                    ResKind::Soil => "grown on",
                    ResKind::Stand => "gathered in",
                    ResKind::Seam => "dug from",
                    ResKind::Water => "taken from",
                    ResKind::Run => "kept on",
                    ResKind::Air => "caught at",
                };
                format!("{what} {won} {}", g.c.resources[res.ix()].name)
            }
            (None, None, _) => format!("{what} that this land does not give: {} bring it", g.c.outside.name),
            (None, Some(r), Some(src)) => format!("{} {}", g.c.goods[src.ix()].name, g.rverb[r.ix()]),
            (None, Some(r), None) => {
                let rec = &g.c.recipes[r.ix()];
                let place = &g.c.buildings[rec.building.ix()].name;
                if rec.outputs[0].0.ix() != i {
                    format!("{what} that comes of making {}", g.c.goods[rec.outputs[0].0.ix()].name)
                } else if good.class == GoodClass::Service {
                    let from = made_from(g, rec);
                    if from.is_empty() || g.rverb[r.ix()].is_empty() { format!("{what} at {}", with_article(place)) } else { format!("{what} at {}, {} {from}", with_article(place), g.rverb[r.ix()]) }
                } else {
                    format!("{what} {} {}", g.rverb[r.ix()], made_from(g, rec))
                }
            }
        };
        let use_ = use_of(k);
        if !use_.is_empty() {
            s.push_str(&format!("; {use_}"));
        }
        if good.vice >= 0.3 {
            s.push_str("; a vice");
        }
        if !good.effects.is_empty() {
            s.push_str(&format!("; {}", effects_clause(&g.c, &good.effects)));
        }
        g.c.goods[i].gloss = s;
    }

    // ---- resources
    for r in 0..g.c.resources.len() {
        let gives: Vec<GoodId> = (0..g.c.goods.len()).filter(|i| g.gres[*i] == Some(ResourceId(r as u16))).map(|i| GoodId(i as u16)).collect();
        let res = &g.c.resources[r];
        let lasting = if res.renewal > 0.0 { "it comes back as it is worked" } else { "once worked out it is gone" };
        let s = format!("{}; gives {}; {lasting}", res.gloss, names(g, &gives));
        g.c.resources[r].gloss = s;
    }

    // ---- buildings
    for b in 0..g.c.buildings.len() {
        let t = &g.c.buildings[b];
        let id = BuildingTypeId(b as u16);
        let noun = g.bnoun[b].clone();
        let hosted: Vec<&Recipe> = g.c.recipes.iter().filter(|r| r.building == id).collect();
        let mut outs: Vec<GoodId> = Vec::new();
        for r in &hosted {
            if !outs.contains(&r.outputs[0].0) {
                outs.push(r.outputs[0].0);
            }
        }
        let more = if outs.len() > 6 { format!(" and {} more", outs.len() - 5) } else { String::new() };
        if outs.len() > 6 {
            outs.truncate(5);
        }
        let list = format!("{}{more}", names(g, &outs));
        let s = match t.class {
            BuildingClass::Dwelling => {
                let q = if t.quality < 0.4 { "mean" } else if t.quality < 0.7 { "plain" } else { "fine" };
                if t.units_per_10 > 1.5 {
                    format!("a {q} {noun}, up to {} storeys with what is known", t.max_storeys)
                } else {
                    format!("a {q} {noun}")
                }
            }
            BuildingClass::Lodging => format!("a house where beds are let by the night ({list})"),
            BuildingClass::Works => format!("{} where {list} {} made", with_article(&noun), if outs.len() == 1 && more.is_empty() { "is" } else { "are" }),
            BuildingClass::Ground => {
                let res = hosted.first().and_then(|r| r.site).map(|s| g.c.resources[s.0.ix()].name.clone()).unwrap_or_default();
                format!("{} on {res} where {list} {} won", with_article(&noun), if outs.len() == 1 { "is" } else { "are" })
            }
            BuildingClass::Venue | BuildingClass::Hall | BuildingClass::Store => {
                let mut s = if noun.contains(' ') { with_article(&noun) } else if outs.is_empty() { format!("{} of the town", with_article(&noun)) } else { with_article(&noun) };
                if id == g.c.landmarks.watch_house {
                    s.push_str(" the watch works from");
                }
                if id == g.c.landmarks.school && !outs.is_empty() {
                    s.push_str(" of learning");
                }
                if !outs.is_empty() {
                    s.push_str(&format!(" where {list} {} sold", if outs.len() == 1 && more.is_empty() { "is" } else { "are" }));
                }
                s
            }
            BuildingClass::Infra => {
                let reach = if t.reach == 0 { "the whole town".to_string() } else { format!("those within {} tiles", t.reach) };
                format!("{} that serves {reach} while it is kept up: {}", with_article(&noun), effects_clause(&g.c, &t.serves))
            }
        };
        g.c.buildings[b].gloss = s;
    }

    // ---- hazards
    for h in 0..g.c.hazards.len() {
        let hz = &g.c.hazards[h];
        let worst = hz.chance.iter().cloned().fold(0.0f32, f32::max);
        let when: Vec<String> = hz.chance.iter().enumerate().filter(|(_, c)| **c >= worst * 0.5 && **c > 0.0).map(|(i, _)| g.c.seasons[i].name.clone()).collect();
        let pct = (hz.severity * 100.0).round();
        let harm = match hz.kind {
            HazardKind::Blight => {
                let res: Vec<String> = hz.strikes.iter().map(|r| g.c.resources[r.ix()].name.clone()).collect();
                format!("land-work on {} loses about {pct}% of its yield for {} days", join_and(&res), hz.days)
            }
            HazardKind::Sickness => format!("about {pct}% of those exposed fall sick for {} days and pass it on", hz.days),
            HazardKind::Ruin => format!("about {pct}% of buildings in its path are ruined, and the stocks in them"),
            HazardKind::Inundation => format!("ground lying below {:+.2} is overrun for {} days: work and travel stop there and about {pct}% of stocks spoil", hz.below, hz.days),
            HazardKind::Incursion => format!("about {pct}% of what is unguarded is taken, over {} days; it is met by might", hz.days),
            HazardKind::Derangement => format!("for {} days about {pct}% of the town is touched: {}", hz.days, effects_clause(&g.c, &hz.deranges)),
        };
        let s = format!("{}; it comes in {}; {harm}", hz.gloss, join_and(&when));
        g.c.hazards[h].gloss = s;
    }

    // ---- techs
    for t in 0..g.c.techs.len() {
        let tech = &g.c.techs[t];
        let mut parts: Vec<String> = Vec::new();
        let mut made: Vec<GoodId> = Vec::new();
        let mut and_practices = 0;
        for gr in &tech.grants {
            match gr {
                TechGrant::Recipe { recipe } => {
                    let r = &g.c.recipes[recipe.ix()];
                    let out = r.outputs[0].0;
                    if g.c.known[t] {
                        if !made.contains(&out) {
                            made.push(out);
                        }
                    } else if g.gmade[out.ix()] == Some(*recipe) {
                        let how = if r.site.is_some() { "how to win" } else if g.c.goods[out.ix()].class == GoodClass::Service { "how to offer" } else { "how to make" };
                        parts.push(format!("{how} {}: {}", g.c.goods[out.ix()].name, g.c.goods[out.ix()].gloss));
                    } else if let Some((res, _)) = r.site {
                        parts.push(format!("how to win {} from {} as well", g.c.goods[out.ix()].name, g.c.resources[res.ix()].name));
                    } else {
                        let from = made_from(g, r);
                        let verb = if g.rverb[recipe.ix()].is_empty() { "made with" } else { g.rverb[recipe.ix()] };
                        parts.push(format!("a new way to make {}: {verb} {}", g.c.goods[out.ix()].name, if from.is_empty() { "nothing but skill".to_string() } else { from }));
                    }
                }
                TechGrant::Practice { .. } => and_practices += 1,
                TechGrant::Building { building } => {
                    let b = &g.c.buildings[building.ix()];
                    parts.push(format!("how to raise {}: {}", with_article(&b.name), b.gloss));
                }
                TechGrant::Yield { recipe, factor } => {
                    let r = &g.c.recipes[recipe.ix()];
                    parts.push(format!("a way to get {}% more from {}", ((factor - 1.0) * 100.0).round(), r.name));
                }
                TechGrant::Thrift { recipe, good, factor } => {
                    let r = &g.c.recipes[recipe.ix()];
                    parts.push(format!("a way to make {} with {}% less {}", r.name, ((1.0 - factor) * 100.0).round(), g.c.goods[good.ix()].name));
                }
                TechGrant::Capability { capability, levels } => {
                    let means = match capability {
                        Capability::Storeys => "buildings may stand a storey higher",
                        Capability::Reckoning => "accounts are kept better: a lender can tell a good risk, a firm run more premises, a treasury audit",
                        Capability::Records => "registries and assessments know more of people and property, more cheaply",
                        Capability::Word => "news, prices and orders travel faster",
                        Capability::Carriage => "goods cost less to move across town and to the traders",
                        Capability::Storage => "stocks keep longer",
                        Capability::Healing => "the sick are better tended",
                        Capability::Teaching => "lessons teach more",
                        Capability::Arms => "those who bear arms count for more",
                        Capability::Watching => "a watcher sees more and further",
                        Capability::Raising => "buildings go up in fewer hours",
                        Capability::Works => "a firm's overhead spreads further: larger works become possible",
                    };
                    let by = if *levels > 1 { format!("{levels} levels") } else { "a level".to_string() };
                    parts.push(format!("raises the town's {} by {by}: {means}", capability.name()));
                }
                TechGrant::Shield { hazard, factor } => parts.push(format!("blunts the {} for good: its harm is cut by {}%", g.c.hazards[hazard.ix()].name, ((1.0 - factor) * 100.0).round())),
                TechGrant::Standing { effect } => parts.push(format!("from then on, everywhere in town: {}", effects::phrase(effect, &g.c))),
            }
        }
        if !made.is_empty() {
            let place = match tech.grants.first() {
                Some(TechGrant::Recipe { recipe }) => g.c.buildings[g.c.recipes[recipe.ix()].building.ix()].name.clone(),
                _ => String::new(),
            };
            parts.insert(0, format!("the old lore of the {place}: the making of {}", names(g, &made)));
        }
        if and_practices > 0 {
            let which: Vec<String> = tech.grants.iter().filter_map(|gr| if let TechGrant::Practice { practice } = gr { Some(g.c.practices[practice.ix()].name.clone()) } else { None }).collect();
            parts.push(format!("with it people may take up {}", join_and(&which)));
        }
        g.c.techs[t].gloss = parts.join("; ");
    }
}

/// Recipes are named for what they make and from what: "ormesh from velk and tsuda".
fn recipe_names(g: &mut Gen) {
    let mut seen: Vec<String> = Vec::new();
    for ri in 0..g.c.recipes.len() {
        let r = &g.c.recipes[ri];
        let out = g.c.goods[r.outputs[0].0.ix()].name.clone();
        let place = g.c.buildings[r.building.ix()].name.clone();
        let stuff: Vec<GoodId> = r.inputs.iter().map(|x| x.0).filter(|x| g.gk[x.ix()] != K::Fuel || r.inputs.len() == 1).take(2).collect();
        let mut name = if let Some((res, _)) = r.site {
            format!("{out} from {}", g.c.resources[res.ix()].name)
        } else if stuff.is_empty() {
            format!("{out} at the {place}")
        } else {
            format!("{out} from {}", names(g, &stuff))
        };
        if seen.contains(&name) {
            let extra: Vec<GoodId> = r.inputs.iter().map(|x| x.0).filter(|x| !stuff.contains(x)).chain(r.tools.iter().map(|x| x.0)).collect();
            for x in extra {
                let n = format!("{name} with {}", g.c.goods[x.ix()].name);
                if !seen.contains(&n) {
                    name = n;
                    break;
                }
            }
        }
        let base = name.clone();
        let mut i = 2;
        while seen.contains(&name) {
            name = format!("{base}, way {i}");
            i += 1;
        }
        seen.push(name.clone());
        g.c.recipes[ri].name = name;
    }
}
