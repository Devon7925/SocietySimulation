//! The world's stranger properties: which effects exist here, carried by
//! what, how strong. A plain world has only the plain ones (a physic heals,
//! a spear counts in a fight, a tannery stinks). As strangeness rises a world
//! draws a palette of effect kinds of its own and hangs them on draughts and
//! charms, herbs and rites, standing stones and discoveries.
use super::*;
use K::*;

/// The preferences a disposition may shift, by name, in the order of `types::ALL_PREFS` (`Effect::Disposition::pref`
/// indexes it): those that weigh wellbeing's parts and how people decide (not those for others and for children).
pub(crate) const PREFS: [&str; 14] = [
    "comfort", "leisure", "empathy", "autonomy", "continuity", "esteem", "curiosity", "meaning", "risk", "patience", "conformity",
    "diligence", "temperance", "sociability",
];

fn round2(x: f32) -> f32 {
    (x * 100.0).round() / 100.0
}

/// The kinds of effect a world may draw into its palette.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    WantRate,
    Mortality,
    Fertility,
    Disposition,
    Vigour,
    Aptitude,
    Pace,
    Might,
    Watch,
    Candour,
    Foresight,
    Bounty,
    Keeping,
    Amenity,
    Contagion,
    Heal,
}
const ALL_KINDS: [Kind; 16] = [
    Kind::WantRate, Kind::Mortality, Kind::Fertility, Kind::Disposition, Kind::Vigour, Kind::Aptitude, Kind::Pace, Kind::Might, Kind::Watch, Kind::Candour,
    Kind::Foresight, Kind::Bounty, Kind::Keeping, Kind::Amenity, Kind::Contagion, Kind::Heal,
];

/// What may carry an effect.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Carrier {
    Dose,
    Kept,
    Practice,
    Infra,
    Nuisance,
    Town,
}
fn suits(k: Kind, c: Carrier) -> bool {
    use Kind::*;
    match c {
        Carrier::Dose => matches!(k, WantRate | Mortality | Fertility | Disposition | Vigour | Aptitude | Pace | Might | Foresight | Heal),
        Carrier::Kept => matches!(k, Watch | Might | WantRate | Disposition | Mortality),
        Carrier::Practice => matches!(k, Disposition | Aptitude | Foresight | Fertility | Mortality | Vigour | Heal | WantRate),
        Carrier::Infra => matches!(k, Watch | Candour | Bounty | Keeping | Amenity | Contagion | Pace | WantRate | Fertility | Mortality | Disposition | Foresight | Aptitude | Vigour),
        Carrier::Nuisance => matches!(k, Amenity | Contagion | Bounty | Watch | WantRate | Disposition | Vigour),
        Carrier::Town => matches!(k, Candour | Watch | Keeping | Bounty | Contagion | Pace | Mortality | Foresight | Aptitude | Fertility | WantRate | Vigour | Disposition),
    }
}

/// An effect of a kind, sized for what carries it.
fn draw(g: &mut Gen, k: Kind, c: Carrier) -> Effect {
    let rng = &mut g.rng;
    // A dose lasts days; a thing kept or standing works while it is there; a discovery is for good.
    let lasting = matches!(c, Carrier::Dose | Carrier::Practice);
    let days = |rng: &mut Rng, lo: f32, hi: f32| if lasting { (rng.range(lo, hi) * 2.0).round() / 2.0 } else { 0.0 };
    // What stands or is known is milder than what is swallowed.
    let mild = if matches!(c, Carrier::Infra | Carrier::Town | Carrier::Nuisance) { 0.4 } else { 1.0 };
    let toward = |x: f32| round2(1.0 + (x - 1.0) * mild);
    match k {
        Kind::WantRate => {
            let want = match c {
                Carrier::Dose => [Want::Rest, Want::Rest, Want::Sustenance, Want::Company, Want::Diversion, Want::Health][rng.index(6)],
                Carrier::Kept => [Want::Safety, Want::Comfort, Want::Rest, Want::Standing][rng.index(4)],
                _ => ALL_WANTS[rng.index(N_WANT)],
            };
            let factor = if c == Carrier::Nuisance || rng.chance(0.12) { rng.range(1.15, 1.6) } else { rng.range(0.4, 0.85) };
            Effect::WantRate { want, factor: toward(factor), days: days(rng, 1.0, 4.0) }
        }
        Kind::Mortality => Effect::Mortality { factor: toward(rng.range(0.6, 0.92)), days: days(rng, 3.0, 14.0) },
        Kind::Fertility => {
            let f = if rng.chance(0.5) { rng.range(1.4, 2.5) } else { rng.range(0.05, 0.5) };
            Effect::Fertility { factor: toward(f), days: days(rng, 3.0, 14.0) }
        }
        Kind::Disposition => {
            // Only what is taken into the body reaches the blood.
            let heritable = c == Carrier::Dose && rng.chance(0.3);
            let sign = if rng.chance(0.5) { 1.0 } else { -1.0 };
            Effect::Disposition { pref: rng.index(PREFS.len()) as u8, shift: round2(sign * rng.range(0.08, 0.3) * if heritable { 0.4 } else { 1.0 } * mild.max(0.6)), days: if heritable && lasting { 28.0 } else { days(rng, 1.0, 7.0) }, heritable }
        }
        Kind::Vigour => {
            let f = if c == Carrier::Nuisance || rng.chance(0.15) { rng.range(0.7, 0.92) } else { rng.range(1.1, 1.4) };
            Effect::Vigour { factor: toward(f), days: days(rng, 0.5, 2.0) }
        }
        Kind::Aptitude => Effect::Aptitude { factor: toward(rng.range(1.2, 1.8)), days: days(rng, 1.0, 5.0) },
        Kind::Pace => Effect::Pace { factor: toward(rng.range(1.2, 1.7)), days: days(rng, 0.5, 2.0) },
        Kind::Might => Effect::Might { factor: round2(rng.range(1.2, 1.8)), days: days(rng, 0.5, 2.0) },
        Kind::Watch => Effect::Watch { factor: round2(if c == Carrier::Town { rng.range(1.1, 1.3) } else { rng.range(1.3, 2.2) }) },
        Kind::Candour => Effect::Candour { factor: round2(if c == Carrier::Town { rng.range(0.7, 0.9) } else { rng.range(0.25, 0.7) }) },
        Kind::Foresight => Effect::Foresight { factor: toward(rng.range(0.4, 0.8)), days: days(rng, 1.0, 7.0) },
        Kind::Bounty => Effect::Bounty { factor: round2(if c == Carrier::Nuisance { rng.range(0.8, 1.12) } else if c == Carrier::Town { rng.range(1.04, 1.12) } else { rng.range(1.1, 1.35) }) },
        Kind::Keeping => Effect::Keeping { factor: round2(if c == Carrier::Town { rng.range(0.8, 0.92) } else { rng.range(0.45, 0.8) }) },
        Kind::Amenity => Effect::Amenity { factor: round2(if c == Carrier::Nuisance { rng.range(0.85, 0.97) } else { rng.range(1.08, 1.3) }) },
        Kind::Contagion => Effect::Contagion { factor: round2(if c == Carrier::Nuisance { rng.range(1.08, 1.4) } else if c == Carrier::Town { rng.range(0.8, 0.92) } else { rng.range(0.5, 0.85) }) },
        Kind::Heal => Effect::Heal { points: (rng.range(5.0, 20.0)).round() },
    }
}

/// A kind from the palette that suits the carrier: the less used so far the likelier, so that a world's
/// strangeness is spread over its palette and not all of one kind.
fn from_palette(g: &mut Gen, palette: &[Kind], c: Carrier) -> Option<Kind> {
    let fit: Vec<Kind> = palette.iter().copied().filter(|k| suits(*k, c)).collect();
    if fit.is_empty() {
        return None;
    }
    let w: Vec<f32> = fit.iter().map(|k| 1.0 / (1.0 + g.kind_uses[*k as usize] as f32).powi(2)).collect();
    let k = fit[g.weighted(&w)];
    g.kind_uses[k as usize] += 1;
    Some(k)
}

pub(crate) fn build(g: &mut Gen) {
    plain(g);
    if g.strange >= 0.05 {
        strange(g);
    }
}

/// The effects every world has, strange or not.
fn plain(g: &mut Gen) {
    for i in 0..g.c.goods.len() {
        match g.gk[i] {
            Remedy => {
                let points = g.rng.range(5.0, 14.0).round();
                g.c.goods[i].effects.push(Effect::Heal { points });
            }
            Weapon => {
                let factor = round2(g.rng.range(1.2, 1.7));
                g.c.goods[i].effects.push(Effect::Might { factor, days: 0.0 });
            }
            Liquor if g.rng.chance(0.6) => {
                let factor = round2(g.rng.range(0.82, 0.95));
                g.c.goods[i].effects.push(Effect::Vigour { factor, days: 0.5 });
            }
            _ => {}
        }
    }
    // Work the neighbours would rather was done elsewhere.
    for (shop, p) in [(Shop::Tan, 0.9), (Shop::Kiln, 0.7), (Shop::Forge, 0.8), (Shop::Brew, 0.4), (Shop::Stillroom, 0.3), (Shop::Tavern, 0.5), (Shop::Den, 0.6), (Shop::Stage, 0.3)] {
        let Some(b) = g.shops.iter().find(|x| x.0 == shop).map(|x| x.1) else { continue };
        if !g.rng.chance(p) {
            continue;
        }
        let mut n = vec![Effect::Amenity { factor: round2(g.rng.range(0.86, 0.97)) }];
        if shop == Shop::Tan && g.rng.chance(0.6) {
            n.push(Effect::Contagion { factor: round2(g.rng.range(1.05, 1.25)) });
        }
        // Not every line of work in the place is foul: each recipe there has it or not.
        let all = g.rng.chance(0.5);
        for ri in 0..g.c.recipes.len() {
            if g.c.recipes[ri].building == b && g.c.recipes[ri].nuisance.is_empty() && (all || g.rng.chance(0.5)) {
                g.c.recipes[ri].nuisance = n.clone();
            }
        }
    }
}

fn strange(g: &mut Gen) {
    let s = g.strange;
    // The palette: the kinds of strangeness this world has. Small in a mild world, most of the list in a wild one.
    let mut all = ALL_KINDS.to_vec();
    g.rng.shuffle(&mut all);
    let palette: Vec<Kind> = all.into_iter().take((3.0 + s * 7.0).round() as usize).collect();
    let things = g.c.goods.len() + g.c.practices.len() + g.c.buildings.len() + 110;
    let budget = (s * 0.34 * things as f32).round() as usize;
    // Standing works and town-wide findings are few however strange the world: each is a building type or a tech of its own.
    let (n_practices, n_works, n_town) = ((budget as f32 * 0.2) as usize, ((budget as f32 * 0.2) as usize).min(12), ((budget as f32 * 0.2) as usize).min(10));
    let n_goods = budget.saturating_sub(n_practices + n_works + n_town);

    // Goods: every draught and charm has its virtue; the rest go on what is eaten, drunk, burnt or worn.
    let mut done = 0;
    for i in 0..g.c.goods.len() {
        let carrier = match g.gk[i] {
            Draught => Carrier::Dose,
            Charm => Carrier::Kept,
            _ => continue,
        };
        let k = match from_palette(g, &palette, carrier) {
            Some(k) => k,
            None => if carrier == Carrier::Dose { [Kind::WantRate, Kind::Vigour, Kind::Aptitude][g.rng.index(3)] } else { Kind::Watch },
        };
        let e = draw(g, k, carrier);
        g.c.goods[i].effects.push(e);
        if carrier == Carrier::Dose && g.rng.chance(0.3) {
            // The stronger draughts have a price beyond the purse.
            let harm = Effect::Heal { points: -g.rng.range(1.0, 5.0).round() };
            g.c.goods[i].effects.push(harm);
        }
        done += 1;
    }
    // Only what some practice takes or keeps can do anything to anyone.
    let mut touched = vec![false; g.c.goods.len()];
    for p in &g.c.practices {
        for x in p.inputs.iter().map(|x| x.0).chain(p.kit.iter().copied()) {
            touched[x.ix()] = true;
        }
    }
    let mut pool: Vec<usize> = (0..g.c.goods.len())
        .filter(|i| touched[*i] && g.c.goods[*i].effects.is_empty() && matches!(g.gk[*i], Brew | Smoke | Sweet | Liquor | Incense | Scent | Light | Jewel | Bedding | Idol | Finery | Staple | Dish | Leaf | Fungus | Fruit | Sap | Preserve | Garment | Book | Instrument | Lamp))
        .collect();
    g.rng.shuffle(&mut pool);
    // What is made with the world's potent stuff is the likeliest to carry something.
    pool.sort_by_key(|i| {
        let potent = g.gmade[*i].map(|r| g.c.recipes[r.ix()].inputs.iter().any(|x| matches!(g.gk[x.0.ix()], Potent | Essence))).unwrap_or(false);
        !potent
    });
    for i in pool {
        if done >= n_goods {
            break;
        }
        let carrier = if g.c.goods[i].class == GoodClass::Durable { Carrier::Kept } else { Carrier::Dose };
        // What a thing can do follows from what it is: a bed may deepen sleep, a book quicken learning, a smoke turn the mood.
        let (fit, want): (&[Kind], Want) = match g.gk[i] {
            Bedding => (&[Kind::WantRate, Kind::Mortality], Want::Rest),
            Garment => (&[Kind::WantRate, Kind::Mortality, Kind::Pace], Want::Comfort),
            Finery | Jewel => (&[Kind::WantRate, Kind::Disposition, Kind::Might], Want::Standing),
            Idol => (&[Kind::Disposition, Kind::Watch, Kind::WantRate], Want::Safety),
            Book | Instrument => (&[Kind::Aptitude, Kind::Disposition], Want::Diversion),
            Lamp => (&[Kind::Watch, Kind::WantRate], Want::Safety),
            Incense | Scent | Light => (&[Kind::Disposition, Kind::Foresight, Kind::WantRate, Kind::Fertility, Kind::Aptitude], Want::Rest),
            Staple | Dish | Preserve | Root | Grain | Fruit | Fungus | Sap => (&[Kind::WantRate, Kind::Mortality, Kind::Fertility, Kind::Vigour, Kind::Disposition], Want::Sustenance),
            _ => (&[Kind::WantRate, Kind::Mortality, Kind::Fertility, Kind::Disposition, Kind::Vigour, Kind::Aptitude, Kind::Pace, Kind::Foresight], [Want::Rest, Want::Company, Want::Diversion][g.rng.index(3)]),
        };
        let fit: Vec<Kind> = fit.iter().copied().filter(|k| palette.contains(k)).collect();
        if fit.is_empty() {
            continue;
        }
        let w: Vec<f32> = fit.iter().map(|k| 1.0 / (1.0 + g.kind_uses[*k as usize] as f32).powi(2)).collect();
        let k = fit[g.weighted(&w)];
        g.kind_uses[k as usize] += 1;
        let mut e = draw(g, k, carrier);
        if let Effect::WantRate { want: w, .. } = &mut e {
            *w = want;
        }
        g.c.goods[i].effects.push(e);
        done += 1;
    }

    // Practices: readings and wardings do what they say; then rites, lessons, cures and the rest.
    let mut done = 0;
    for pi in 0..g.c.practices.len() {
        let Some((x, _)) = g.c.practices[pi].inputs.first().copied() else { continue };
        let e = match g.gk[x.ix()] {
            Reading => Effect::Foresight { factor: round2(g.rng.range(0.4, 0.8)), days: g.rng.int(1, 7) as f32 },
            Warding => Effect::Watch { factor: round2(g.rng.range(1.3, 2.2)) },
            _ => continue,
        };
        g.c.practices[pi].effects.push(e);
        done += 1;
    }
    let mut pool: Vec<usize> = (0..g.c.practices.len()).filter(|i| g.c.practices[*i].effects.is_empty()).collect();
    g.rng.shuffle(&mut pool);
    for pi in pool {
        if done >= n_practices {
            break;
        }
        // What a practice might do beyond its wants depends on what it is: a rite moves the heart, a lesson
        // sharpens the wits, a cure mends more than it says, an evening out leaves its mark.
        let p = &g.c.practices[pi];
        let first = p.inputs.first().map(|x| g.gk[x.0.ix()]);
        let fit: &[Kind] = if p.rite {
            &[Kind::Disposition, Kind::Fertility, Kind::Mortality]
        } else if p.teaches.is_some() {
            &[Kind::Aptitude]
        } else {
            match first {
                Some(Cure) => &[Kind::Mortality, Kind::Heal, Kind::Vigour],
                Some(Bath) => &[Kind::Vigour, Kind::Mortality, Kind::WantRate],
                Some(Show) | Some(Play) | Some(Cup) | Some(Board) | Some(Trim) => &[Kind::Disposition, Kind::Vigour, Kind::WantRate],
                Some(Night) => &[Kind::WantRate],
                None if matches!(p.venue, Venue::Outdoors) && p.company == Company::Alone && p.slots == 4 => &[Kind::Vigour, Kind::WantRate],
                _ => &[],
            }
        };
        let lodging = first == Some(Night);
        let fit: Vec<Kind> = fit.iter().copied().filter(|k| palette.contains(k)).collect();
        if fit.is_empty() {
            continue;
        }
        let w: Vec<f32> = fit.iter().map(|k| 1.0 / (1.0 + g.kind_uses[*k as usize] as f32).powi(2)).collect();
        let k = fit[g.weighted(&w)];
        g.kind_uses[k as usize] += 1;
        let mut e = draw(g, k, Carrier::Practice);
        if let (true, Effect::WantRate { want, factor, .. }) = (lodging, &mut e) {
            // A good bed: sleep lasts longer.
            *want = Want::Rest;
            *factor = factor.min(0.9);
        }
        g.c.practices[pi].effects.push(e);
        done += 1;
    }

    // Standing works of the strange kind, and the side-effects of working with strange stuff.
    let potent: Vec<GoodId> = g.goods_of(&[Essence, Potent]);
    let n_infra = (n_works * 2 / 3).max(1);
    for _ in 0..n_infra {
        let Some(k) = from_palette(g, &palette, Carrier::Infra) else { break };
        let e = draw(g, k, Carrier::Infra);
        let nouns: &[&str] = match k {
            Kind::Candour => &["truth-stone", "oath-ring", "speaking-arch"],
            Kind::Watch => &["ward-post", "ring of witness-lights", "watching-pillar"],
            Kind::Bounty => &["field-blessing stone", "rain-pole", "growing-cairn"],
            Kind::Keeping => &["stillness-cairn", "cold-stone"],
            Kind::Amenity => &["singing fountain", "garden of lights"],
            Kind::Contagion => &["cleansing-fire", "sweet-air tower"],
            Kind::Pace => &["wind-road", "light-footed way"],
            Kind::WantRate => &["dream-well", "hearth-beacon", "quiet-stone"],
            Kind::Fertility => &["birth-shrine", "cradle-stone"],
            Kind::Mortality => &["life-spring", "elders' stone"],
            Kind::Disposition => &["concord-pillar", "calm-bell", "heart-stone"],
            Kind::Foresight => &["oracle-pool", "far-seeing mast"],
            Kind::Aptitude => &["lore-stone", "wits' fountain"],
            _ => &["waking-horn", "strength-stone"],
        };
        let noun = nouns[g.rng.index(nouns.len())];
        let (reach, founding, hours) = (g.rng.int(6, 30) as u16, g.rng.chance(0.3), g.rng.range(1200.0, 7000.0));
        let b = buildings::infra(g, noun, vec![e], reach, founding, hours);
        buildings::materials(g, b);
        // Such a work is raised with the potent stuff itself, where the world has it to be had.
        let ok: Vec<GoodId> = potent.iter().copied().filter(|x| !founding || (g.gfound[x.ix()] && g.glocal[x.ix()])).collect();
        if let Some(x) = g.rng.pick(&ok).copied() {
            let q = round2(g.rng.range(1.0, 4.0));
            g.c.buildings[b.ix()].materials.push((x, q));
            g.guses[x.ix()] += 1;
        }
    }
    let mut works: Vec<usize> = (0..g.c.recipes.len()).filter(|r| g.c.recipes[*r].nuisance.is_empty() && g.c.recipes[*r].inputs.iter().chain(g.c.recipes[*r].outputs.iter()).any(|x| matches!(g.gk[x.0.ix()], Potent | Essence))).collect();
    g.rng.shuffle(&mut works);
    for ri in works.into_iter().take(n_works - n_works * 2 / 3 + 1) {
        let Some(k) = from_palette(g, &palette, Carrier::Nuisance) else { break };
        let e = draw(g, k, Carrier::Nuisance);
        g.c.recipes[ri].nuisance.push(e);
    }

    // Things that become true of the whole town when someone works out how: the tech graph hands these out.
    for _ in 0..n_town {
        let Some(k) = from_palette(g, &palette, Carrier::Town) else { break };
        let e = draw(g, k, Carrier::Town);
        g.town_effects.push(e);
    }
}

fn pct(f: f32) -> i32 {
    ((f - 1.0).abs() * 100.0).round() as i32
}
fn span(days: f32) -> String {
    if days <= 0.0 {
        String::new()
    } else if days < 1.0 {
        " for part of a day".into()
    } else if days == 1.0 {
        " for a day".into()
    } else if days.fract() == 0.0 {
        format!(" for {} days", days as i32)
    } else {
        format!(" for {days:.1} days")
    }
}

/// An effect in plain words, as a clause that can follow "it" or stand in a list.
pub(crate) fn phrase(e: &Effect, c: &Codex) -> String {
    match *e {
        Effect::WantRate { want, factor, days } => {
            let need = ["hunger", "the need for sleep", "loneliness", "boredom", "ill health", "the want of comfort", "the hunger for standing", "fear for one's safety", "the want of intimacy"][want as usize];
            if (0.45..=0.55).contains(&factor) {
                format!("halves how fast {need} returns{}", span(days))
            } else if factor < 1.0 {
                format!("{need} returns {}% slower{}", pct(factor), span(days))
            } else {
                format!("{need} returns {}% faster{}", pct(factor), span(days))
            }
        }
        Effect::Heal { points } => if points >= 0.0 { format!("restores {points:.0} health") } else { format!("costs {:.1} health", -points) },
        Effect::Mortality { factor, days } => format!("death is {}% {} likely{}", pct(factor), if factor < 1.0 { "less" } else { "more" }, span(days)),
        Effect::Fertility { factor, days } => if factor >= 1.0 { format!("conceiving is {factor:.1} times as likely{}", span(days)) } else { format!("conceiving is {}% less likely{}", pct(factor), span(days)) },
        Effect::Disposition { pref, shift, days, heritable } => {
            let p = PREFS[(pref as usize) % PREFS.len()];
            let dir = if shift >= 0.0 { "more" } else { "less" };
            if heritable {
                format!("makes one {dir} given to {p}, in the blood: children take after it")
            } else {
                format!("makes one {dir} given to {p}{}", span(days))
            }
        }
        Effect::Vigour { factor, days } => format!("work goes {}% {}{}", pct(factor), if factor >= 1.0 { "faster" } else { "slower" }, span(days)),
        Effect::Aptitude { factor, days } => format!("skills are learned {}% {}{}", pct(factor), if factor >= 1.0 { "faster" } else { "slower" }, span(days)),
        Effect::Pace { factor, days } => format!("one gets about {}% {}{}", pct(factor), if factor >= 1.0 { "faster" } else { "slower" }, span(days)),
        Effect::Might { factor, days } => format!("counts for {factor:.1} in a fight{}", span(days)),
        Effect::Watch { factor } => format!("offences are noticed {}% {} often", pct(factor), if factor >= 1.0 { "more" } else { "less" }),
        Effect::Candour { factor } => format!("what is said under it is true: courts and assessors err {}% less", pct(factor)),
        Effect::Foresight { factor, days } => format!("forecasts read {}% {}{}", pct(factor), if factor <= 1.0 { "clearer" } else { "cloudier" }, span(days)),
        Effect::Bounty { factor } => format!("land-work yields {}% {}", pct(factor), if factor >= 1.0 { "more" } else { "less" }),
        Effect::Keeping { factor } => format!("stocks spoil {}% {}", pct(factor), if factor <= 1.0 { "slower" } else { "faster" }),
        Effect::Amenity { factor } => format!("the neighbourhood is {}% {} pleasant", pct(factor), if factor >= 1.0 { "more" } else { "less" }),
        Effect::Shield { hazard, factor } => {
            let h = c.hazards.get(hazard.ix()).map(|h| h.name.as_str()).unwrap_or("a hazard");
            format!("harm from the {h} is cut by {}%", pct(factor))
        }
        Effect::Contagion { factor } => format!("sickness spreads {}% {}", pct(factor), if factor <= 1.0 { "less" } else { "more" }),
    }
}

/// A short tag for the kind of an effect (for summaries and tests of variety).
pub fn kind_name(e: &Effect) -> &'static str {
    match e {
        Effect::WantRate { .. } => "want_rate",
        Effect::Heal { .. } => "heal",
        Effect::Mortality { .. } => "mortality",
        Effect::Fertility { .. } => "fertility",
        Effect::Disposition { .. } => "disposition",
        Effect::Vigour { .. } => "vigour",
        Effect::Aptitude { .. } => "aptitude",
        Effect::Pace { .. } => "pace",
        Effect::Might { .. } => "might",
        Effect::Watch { .. } => "watch",
        Effect::Candour { .. } => "candour",
        Effect::Foresight { .. } => "foresight",
        Effect::Bounty { .. } => "bounty",
        Effect::Keeping { .. } => "keeping",
        Effect::Amenity { .. } => "amenity",
        Effect::Shield { .. } => "shield",
        Effect::Contagion { .. } => "contagion",
    }
}
