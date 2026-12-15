//! What people do with their own time: meals, sleep, company, pastimes,
//! cures, rites, lessons, and the small daily acts by which a durable thing
//! does its owner good. Each want gets several answers differing in goods,
//! time, venue and flavour; goods that one practice needs together are
//! complements, practices answering one want are substitutes.
use super::*;
use Want as W;
use K::*;

fn base(name: String, did: String, doing: &str, venue: Venue, company: Company, slots: u8, yields: &[(Want, f32)]) -> Practice {
    Practice {
        id: PracticeId(0),
        name,
        did,
        doing: doing.to_string(),
        venue,
        company,
        inputs: Vec::new(),
        kit: Vec::new(),
        slots,
        yields: yields.to_vec(),
        taste: [0.0; TASTE_DIMS],
        vice: 0.0,
        from_hour: 0.0,
        to_hour: 24.0,
        seasons: Vec::new(),
        rest_day_only: false,
        rite: false,
        min_age: 0.0,
        max_age: 120.0,
        teaches: None,
        effects: Vec::new(),
        tech: None,
    }
}

/// Enter a practice. Its flavour is that of the first thing it uses; it can be done at the founding
/// if everything it needs can be had then. A name already taken is not entered twice.
pub(crate) fn add(g: &mut Gen, mut p: Practice) -> Option<PracticeId> {
    if g.c.practices.iter().any(|x| x.name == p.name) {
        return None;
    }
    let id = PracticeId(g.c.practices.len() as u16);
    p.id = id;
    let like = p.inputs.first().map(|x| x.0).or(p.kit.first().copied());
    for d in 0..TASTE_DIMS {
        let own = g.rng.range(-1.0, 1.0);
        let t: f32 = match like {
            Some(l) => 0.7 * g.c.goods[l.ix()].taste[d] + 0.3 * own,
            None => 0.6 * own,
        };
        p.taste[d] = (t.clamp(-1.0, 1.0) * 100.0).round() / 100.0;
    }
    // A practice is as much a vice as the thing it is chiefly about (a feast is not one for the jug on the table).
    let vice: f32 = p.vice.max(p.inputs.first().map(|x| g.c.goods[x.0.ix()].vice).unwrap_or(0.0));
    p.vice = vice;
    if vice >= 0.3 {
        p.min_age = p.min_age.max(14.0);
    }
    for (w, y) in p.yields.iter_mut() {
        let gain = if matches!(w, W::Sustenance | W::Rest) { 1.0 } else { g.want_gain[*w as usize] };
        *y = (*y * gain * 2.0).round() / 2.0;
    }
    let mut founding = p.inputs.iter().map(|x| x.0).chain(p.kit.iter().copied()).all(|x| g.gfound[x.ix()]);
    if let Venue::At(b) = p.venue {
        founding &= g.bfound[b.ix()];
    }
    for x in p.inputs.iter().map(|x| x.0).chain(p.kit.iter().copied()) {
        g.guses[x.ix()] += 1;
    }
    g.c.practices.push(p);
    g.pfound.push(founding);
    Some(id)
}

/// The premises a service is sold in.
fn venue_of(g: &Gen, service: GoodId) -> Venue {
    g.c.recipes.iter().find(|r| r.outputs[0].0 == service).map(|r| Venue::At(r.building)).unwrap_or(Venue::Anywhere)
}
fn bname(g: &Gen, v: Venue) -> String {
    match v {
        Venue::At(b) => g.c.buildings[b.ix()].name.clone(),
        _ => String::new(),
    }
}
fn name(g: &Gen, x: GoodId) -> String {
    g.c.goods[x.ix()].name.clone()
}
/// Goods of a form, those to be had at the founding first.
fn of(g: &Gen, k: K) -> Vec<GoodId> {
    let mut v = g.goods_of(&[k]);
    v.sort_by_key(|x| !g.gfound[x.ix()]);
    v
}
/// The i-th good of a form, going round: each variant of a kit gets a practice that wants it.
fn turn(g: &Gen, k: K, i: usize, founding: bool) -> Option<GoodId> {
    let v = of(g, k);
    let f: Vec<GoodId> = v.iter().copied().filter(|x| g.gfound[x.ix()]).collect();
    if founding && !f.is_empty() {
        Some(f[i % f.len()])
    } else if v.is_empty() {
        None
    } else {
        Some(v[i % v.len()])
    }
}

pub(crate) fn build(g: &mut Gen) {
    let cu = g.c.culture.clone();
    // A customary meal: a share of the day's want and an eighth over (one who keeps to their mealtimes gets a
    // little ahead of the day's fall, so that a meal missed or short is made up rather than carried as a debt).
    let meal = 1.13 * g.c.want_fall[W::Sustenance as usize] / cu.meals as f32;
    g.c.culture.meal = meal;
    let evening = (cu.work_to, 23.0);
    let night = ((cu.sup + 1.5).min(23.5), 2.0);
    let square = g.c.buildings[g.c.landmarks.square.ix()].name.clone();
    let green = g.c.buildings[g.c.landmarks.green.ix()].name.clone();
    let cold: Vec<SeasonId> = g.c.seasons.iter().filter(|s| s.harshness < 0.0).map(|s| s.id).collect();

    // ---- sustenance
    for (i, s) in of(g, Staple).into_iter().enumerate() {
        let frame = ["a meal of", "a bowl of", "a helping of"][g.rng.index(3)];
        let mut p = base(format!("{frame} {}", name(g, s)), format!("ate {}", name(g, s)), "Eating", Venue::Home, Company::Household, 2, &[(W::Sustenance, meal)]);
        p.inputs = vec![(s, 1.0)];
        add(g, p);
        // The same warmed through at one's own hearth: better, and it wants a pot and a fire.
        if i < 2 {
            let found = g.gfound[s.ix()];
            let mut p = base(format!("a hot supper of {}", name(g, s)), format!("supped on hot {}", name(g, s)), "Cooking and eating", Venue::Home, Company::Household, 3, &[(W::Sustenance, meal * 1.15), (W::Comfort, 3.0)]);
            p.inputs = vec![(s, 1.0)];
            if let Some(f) = turn(g, Fuel, i + 2, found) {
                p.inputs.push((f, 0.1));
            }
            if let Some(pot) = turn(g, Pot, i + 1, found) {
                p.kit = vec![pot];
            }
            (p.from_hour, p.to_hour) = evening;
            add(g, p);
        }
    }
    for (i, r) in g.goods_of(&[Root, Grain, Fungus]).into_iter().enumerate().take(4) {
        let mut p = base(format!("a pot of boiled {}", name(g, r)), format!("boiled and ate {}", name(g, r)), "Cooking and eating", Venue::Home, Company::Household, 3, &[(W::Sustenance, meal * 0.85)]);
        p.inputs = vec![(r, 1.0)];
        if let Some(f) = turn(g, Fuel, i, g.gfound[r.ix()]) {
            p.inputs.push((f, 0.15));
        }
        if let Some(pot) = turn(g, Pot, i, g.gfound[r.ix()]) {
            p.kit = vec![pot];
        }
        add(g, p);
    }
    for r in g.goods_of(&[Root, Grain, Fruit, Fungus, Sap]) {
        let mut p = base(format!("a handful of raw {}", name(g, r)), format!("ate raw {}", name(g, r)), "Eating", Venue::Anywhere, Company::Alone, 1, &[(W::Sustenance, meal * 0.2)]);
        p.inputs = vec![(r, 1.0)];
        add(g, p);
    }
    // Meat and fish roasted over the fire, as foragers eat their kills.
    for r in g.goods_of(&[Flesh, Fish]) {
        let mut p = base(format!("a roast of {}", name(g, r)), format!("roasted and ate {}", name(g, r)), "Cooking and eating", Venue::Home, Company::Household, 2, &[(W::Sustenance, meal * 0.5)]);
        p.inputs = vec![(r, 1.0)];
        add(g, p);
    }
    for d in of(g, Dish) {
        let mut p = base(format!("a plate of {}", name(g, d)), format!("dined on {}", name(g, d)), "Dining", Venue::Home, Company::Household, 3, &[(W::Sustenance, meal * 1.1), (W::Diversion, 3.0), (W::Company, 3.0)]);
        p.inputs = vec![(d, 1.0)];
        add(g, p);
    }
    for d in of(g, Preserve) {
        let mut p = base(format!("a ration of {}", name(g, d)), format!("ate a ration of {}", name(g, d)), "Eating", Venue::Anywhere, Company::Alone, 1, &[(W::Sustenance, meal * 0.8)]);
        p.inputs = vec![(d, 1.0)];
        add(g, p);
    }
    for b in of(g, Board) {
        let v = venue_of(g, b);
        let mut p = base(format!("{} at the {}", name(g, b), bname(g, v)), format!("ate at the {}", bname(g, v)), "Eating at {place}", v, Company::Crowd, 4, &[(W::Sustenance, meal * 1.1), (W::Company, 10.0), (W::Diversion, 4.0)]);
        p.inputs = vec![(b, 1.0)];
        add(g, p);
    }
    for s in of(g, Sweet) {
        let mut p = base(format!("a piece of {}", name(g, s)), format!("ate a piece of {}", name(g, s)), "Eating a sweet", Venue::Anywhere, Company::Alone, 1, &[(W::Sustenance, 4.0), (W::Diversion, 9.0)]);
        p.inputs = vec![(s, 1.0)];
        add(g, p);
    }
    // A feast on the days of rest: food and drink together, and the household with them.
    let feast_food = g.first_of(Dish, true).or(g.first_of(Staple, true));
    let feast_drink = g.first_of(Liquor, true).or(g.first_of(Brew, true));
    if let (Some(f), Some(d), false) = (feast_food, feast_drink, cu.rest_days.is_empty()) {
        let word = g.nm.fresh(&mut g.rng);
        let mut p = base(format!("the {word} feast"), format!("kept the {word} feast"), "Feasting", Venue::Home, Company::Household, 8, &[(W::Sustenance, meal * 1.3), (W::Company, 24.0), (W::Diversion, 10.0)]);
        p.inputs = vec![(f, 1.5), (d, 0.5)];
        p.rest_day_only = true;
        p.rite = true;
        (p.from_hour, p.to_hour) = (11.0, 19.0);
        add(g, p);
    }

    // ---- rest
    let mut p = base("a night's sleep at home".into(), "slept at home".into(), "Sleeping", Venue::Home, Company::Household, 32, &[(W::Rest, 85.0)]);
    (p.from_hour, p.to_hour) = night;
    add(g, p);
    for (i, b) in of(g, Bedding).into_iter().enumerate() {
        let mut p = base(format!("a night on {} {}", article(&name(g, b)), name(g, b)), format!("slept on {} {}", article(&name(g, b)), name(g, b)), "Sleeping", Venue::Home, Company::Household, 32, &[(W::Rest, 100.0), (W::Comfort, 4.0)]);
        p.kit = vec![b];
        (p.from_hour, p.to_hour) = night;
        add(g, p);
        // In the cold seasons, the same with the fire banked for the night.
        if i == 0 && !cold.is_empty() && cold.len() < g.c.seasons.len() {
            if let Some(f) = turn(g, Fuel, 1, g.gfound[b.ix()]) {
                let mut p = base(format!("a night on {} {} with the fire banked", article(&name(g, b)), name(g, b)), "slept warm".into(), "Sleeping", Venue::Home, Company::Household, 32, &[(W::Rest, 100.0), (W::Comfort, 9.0)]);
                p.kit = vec![b];
                p.inputs = vec![(f, 0.2)];
                p.seasons = cold.clone();
                (p.from_hour, p.to_hour) = night;
                add(g, p);
            }
        }
    }
    for x in of(g, Night) {
        let v = venue_of(g, x);
        let mut p = base(format!("{} at the {}", name(g, x), bname(g, v)), format!("lodged the night at the {}", bname(g, v)), "Sleeping at {place}", v, Company::Alone, 32, &[(W::Rest, 95.0), (W::Comfort, 3.0)]);
        p.inputs = vec![(x, 1.0)];
        (p.from_hour, p.to_hour) = night;
        add(g, p);
    }
    let mut p = base("a night in the open".into(), "slept in the open".into(), "Sleeping rough", Venue::Outdoors, Company::Alone, 32, &[(W::Rest, 55.0)]);
    p.effects = vec![Effect::Heal { points: -1.5 }];
    (p.from_hour, p.to_hour) = night;
    add(g, p);
    let mut p = base("a doze".into(), "dozed".into(), "Dozing", Venue::Anywhere, Company::Alone, 4, &[(W::Rest, 9.0)]);
    (p.from_hour, p.to_hour) = (10.0, 18.0);
    add(g, p);

    // ---- intimacy: a couple's, at home, of an evening or the night.
    let mut p = base("lying together".into(), "lay together".into(), "Lying together", Venue::Home, Company::Partner, 2, &[(W::Intimacy, 70.0), (W::Rest, 2.0)]);
    (p.from_hour, p.to_hour) = (evening.0, night.1);
    p.min_age = crate::types::ADULT_AGE;
    add(g, p);

    // ---- company
    let mut p = base(format!("talk on the {square}"), format!("talked on the {square}"), "Talking at {place}", Venue::Outdoors, Company::Crowd, 4, &[(W::Company, 11.0)]);
    (p.from_hour, p.to_hour) = (cu.rise, 21.0);
    add(g, p);
    let mut p = base("an evening with the household".into(), "sat the evening with the household".into(), "Sitting with the household", Venue::Home, Company::Household, 4, &[(W::Company, 12.0)]);
    (p.from_hour, p.to_hour) = evening;
    add(g, p);
    let mut p = base("a visit to friends".into(), "visited friends".into(), "Visiting", Venue::Visit, Company::Friends, 6, &[(W::Company, 20.0)]);
    (p.from_hour, p.to_hour) = (cu.rise + 2.0, 22.0);
    add(g, p);
    for (i, b) in of(g, Brew).into_iter().enumerate() {
        let found = g.gfound[b.ix()];
        if i < 3 {
            let mut p = base(format!("a pot of {} with friends", name(g, b)), format!("shared a pot of {}", name(g, b)), "Drinking with friends", Venue::Home, Company::Friends, 5, &[(W::Company, 26.0), (W::Comfort, 4.0)]);
            p.inputs = vec![(b, 0.5)];
            if let Some(f) = turn(g, Fuel, i + 1, found) {
                p.inputs.push((f, 0.1));
            }
            if let Some(c) = turn(g, Cups, i, found) {
                p.kit = vec![c];
            }
            add(g, p);
        }
        if i != 1 {
            let mut p = base(format!("a quiet cup of {}", name(g, b)), format!("drank a cup of {}", name(g, b)), "Drinking", Venue::Home, Company::Alone, 2, &[(W::Comfort, 8.0)]);
            p.inputs = vec![(b, 0.25)];
            add(g, p);
        }
    }
    for c in of(g, Cup) {
        let v = venue_of(g, c);
        let mut p = base(format!("a round of {} at the {}", name(g, c), bname(g, v)), format!("drank at the {}", bname(g, v)), "Drinking at {place}", v, Company::Crowd, 8, &[(W::Company, 28.0), (W::Diversion, 10.0)]);
        p.inputs = vec![(c, 2.0)];
        (p.from_hour, p.to_hour) = evening;
        add(g, p);
    }
    // The shared rite: on the square for nothing, and (where the world has officiants) led in their hall for a fee.
    let rite_word = g.nm.fresh(&mut g.rng);
    let mut p = base(format!("the {rite_word} gathering"), format!("kept the {rite_word} gathering"), "At the gathering", Venue::Outdoors, Company::Crowd, 6, &[(W::Company, 20.0), (W::Standing, 3.0), (W::Safety, 2.0)]);
    p.rite = true;
    p.rest_day_only = !cu.rest_days.is_empty();
    (p.from_hour, p.to_hour) = if cu.rest_days.is_empty() { evening } else { (8.0, 14.0) };
    add(g, p);
    for o in of(g, Office) {
        let v = venue_of(g, o);
        let mut p = base(format!("the {rite_word} rite at the {}", bname(g, v)), format!("kept the {rite_word} rite"), "At the rite in {place}", v, Company::Crowd, 6, &[(W::Company, 24.0), (W::Standing, 5.0), (W::Safety, 4.0)]);
        p.inputs = vec![(o, 1.0)];
        p.rite = true;
        p.rest_day_only = !cu.rest_days.is_empty();
        (p.from_hour, p.to_hour) = if cu.rest_days.is_empty() { evening } else { (8.0, 14.0) };
        add(g, p);
    }

    // ---- diversion
    let mut p = base(format!("a walk on the {green}"), format!("walked on the {green}"), "Walking", Venue::Outdoors, Company::Alone, 4, &[(W::Diversion, 9.0)]);
    (p.from_hour, p.to_hour) = (cu.rise, 21.0);
    add(g, p);
    let mut p = base("tales by the door".into(), "told tales by the door".into(), "Telling tales", Venue::Home, Company::Household, 4, &[(W::Diversion, 9.0), (W::Company, 4.0)]);
    (p.from_hour, p.to_hour) = evening;
    add(g, p);
    let mut p = base("street games".into(), "played in the street".into(), "Playing", Venue::Outdoors, Company::Friends, 6, &[(W::Diversion, 22.0), (W::Company, 8.0)]);
    (p.min_age, p.max_age) = (3.0, 15.0);
    (p.from_hour, p.to_hour) = (cu.rise + 1.0, 20.0);
    add(g, p);
    for x in of(g, Game) {
        let mut p = base(format!("a game of {}", name(g, x)), format!("played {}", name(g, x)), "Playing a game", Venue::Home, Company::Friends, 6, &[(W::Diversion, 20.0), (W::Company, 9.0)]);
        p.kit = vec![x];
        add(g, p);
    }
    let play_skill = g.skill_if(Craft::Play);
    for x in of(g, Instrument) {
        let mut p = base(format!("playing the {}", name(g, x)), format!("played the {}", name(g, x)), "Making music", Venue::Home, Company::Alone, 6, &[(W::Diversion, 22.0)]);
        p.kit = vec![x];
        p.teaches = play_skill.map(|s| (s, 0.15));
        add(g, p);
    }
    for x in of(g, Show) {
        let v = venue_of(g, x);
        let mut p = base(format!("{} at the {}", name(g, x), bname(g, v)), format!("watched {} at the {}", name(g, x), bname(g, v)), "Watching at {place}", v, Company::Crowd, 8, &[(W::Diversion, 36.0), (W::Company, 6.0)]);
        p.inputs = vec![(x, 1.0)];
        (p.from_hour, p.to_hour) = evening;
        add(g, p);
    }
    for x in of(g, Play) {
        let v = venue_of(g, x);
        let mut p = base(format!("a night of {} at the {}", name(g, x), bname(g, v)), format!("gamed at the {}", bname(g, v)), "Gaming at {place}", v, Company::Crowd, 8, &[(W::Diversion, 32.0), (W::Company, 8.0)]);
        p.inputs = vec![(x, 1.0)];
        (p.from_hour, p.to_hour) = evening;
        add(g, p);
    }
    for (i, x) in of(g, Smoke).into_iter().enumerate() {
        let mut p = base(format!("a pipe of {}", name(g, x)), format!("smoked {}", name(g, x)), "Smoking", Venue::Anywhere, Company::Alone, 2, &[(W::Diversion, 10.0)]);
        p.inputs = vec![(x, 0.3)];
        if let Some(pipe) = turn(g, Pipe, i, g.gfound[x.ix()]) {
            p.kit = vec![pipe];
        }
        add(g, p);
    }
    for x in of(g, Liquor) {
        let mut p = base(format!("a cup of {}", name(g, x)), format!("drank {}", name(g, x)), "Drinking", Venue::Home, Company::Alone, 3, &[(W::Diversion, 12.0), (W::Company, 2.0)]);
        p.inputs = vec![(x, 0.3)];
        add(g, p);
    }
    let bookish: Vec<SkillId> = g.c.skills.iter().filter(|s| s.bookish >= 0.4).map(|s| s.id).collect();
    for (i, x) in of(g, Book).into_iter().enumerate() {
        let mut p = base(format!("reading {} {}", article(&name(g, x)), name(g, x)), format!("read {} {}", article(&name(g, x)), name(g, x)), "Reading", Venue::Home, Company::Alone, 6, &[(W::Diversion, 18.0)]);
        p.kit = vec![x];
        if let Some(l) = turn(g, Light, i, g.gfound[x.ix()]) {
            p.inputs = vec![(l, 0.2)];
        }
        if !bookish.is_empty() && g.rng.chance(0.6) {
            p.teaches = Some((bookish[g.rng.index(bookish.len())], 0.2));
        }
        add(g, p);
    }
    for x in of(g, Draught) {
        let mut p = base(format!("a dose of {}", name(g, x)), format!("took a dose of {}", name(g, x)), "Taking a draught", Venue::Home, Company::Alone, 1, &[(W::Diversion, 5.0)]);
        p.inputs = vec![(x, 1.0)];
        // Taken for what it does, and apt to become a habit.
        p.vice = 0.35;
        add(g, p);
    }

    // ---- health
    let mut p = base("a day abed".into(), "kept to bed".into(), "Resting abed", Venue::Home, Company::Alone, 16, &[(W::Health, 5.0)]);
    (p.from_hour, p.to_hour) = (6.0, 12.0);
    add(g, p);
    for x in of(g, Remedy) {
        let mut p = base(format!("a dose of {}", name(g, x)), format!("took {}", name(g, x)), "Taking physic", Venue::Home, Company::Alone, 1, &[(W::Health, 9.0)]);
        p.inputs = vec![(x, 1.0)];
        add(g, p);
    }
    let water = g.first_of(Water, true);
    for x in of(g, Soap) {
        let mut p = base(format!("a wash with {}", name(g, x)), format!("washed with {}", name(g, x)), "Washing", Venue::Home, Company::Alone, 2, &[(W::Health, 3.0), (W::Comfort, 5.0)]);
        p.inputs = vec![(x, 0.15)];
        if let (Some(w), true) = (water, g.gfound[x.ix()]) {
            p.inputs.push((w, 0.5));
        }
        add(g, p);
    }
    for x in of(g, Cure) {
        let v = venue_of(g, x);
        let mut p = base(format!("{} at the {}", name(g, x), bname(g, v)), format!("was tended at the {}", bname(g, v)), "Being tended at {place}", v, Company::Alone, 4, &[(W::Health, 22.0)]);
        p.inputs = vec![(x, 1.0)];
        (p.from_hour, p.to_hour) = (cu.rise + 1.0, cu.sup);
        add(g, p);
    }
    for x in of(g, Bath) {
        let v = venue_of(g, x);
        let mut p = base(format!("{} at the {}", name(g, x), bname(g, v)), format!("bathed at the {}", bname(g, v)), "Bathing at {place}", v, Company::Crowd, 5, &[(W::Health, 6.0), (W::Comfort, 12.0), (W::Company, 6.0)]);
        p.inputs = vec![(x, 1.0)];
        (p.from_hour, p.to_hour) = (cu.rise + 1.0, 22.0);
        add(g, p);
    }

    // ---- comfort
    let p = base("an hour's ease at home".into(), "took an hour's ease".into(), "Taking their ease", Venue::Home, Company::Household, 4, &[(W::Comfort, 7.0)]);
    add(g, p);
    for x in of(g, Fuel) {
        let mut p = base(format!("an evening by a fire of {}", name(g, x)), format!("sat by a fire of {}", name(g, x)), "Sitting by the fire", Venue::Home, Company::Household, 5, &[(W::Comfort, 20.0), (W::Company, 3.0)]);
        p.inputs = vec![(x, 0.25)];
        p.seasons = if cold.len() < g.c.seasons.len() { cold.clone() } else { Vec::new() };
        (p.from_hour, p.to_hour) = evening;
        add(g, p);
    }
    for x in of(g, Garment) {
        let mut p = base(format!("dressing in {} {}", article(&name(g, x)), name(g, x)), format!("dressed in {} {}", article(&name(g, x)), name(g, x)), "Dressing", Venue::Home, Company::Alone, 1, &[(W::Comfort, 9.0)]);
        p.kit = vec![x];
        (p.from_hour, p.to_hour) = (cu.rise, cu.rise + 4.0);
        add(g, p);
    }
    for x in of(g, Seat) {
        let mut p = base(format!("taking one's ease on {} {}", article(&name(g, x)), name(g, x)), format!("sat easy on {} {}", article(&name(g, x)), name(g, x)), "Sitting easy", Venue::Home, Company::Household, 3, &[(W::Comfort, 10.0)]);
        p.kit = vec![x];
        add(g, p);
    }
    let n_lamps = of(g, Lamp).len();
    let lights = of(g, Light);
    for i in 0..lights.len().max(if lights.is_empty() { 0 } else { n_lamps }) {
        let x = lights[i % lights.len()];
        let mut p = base(format!("an evening by the light of {}", name(g, x)), format!("sat up by the light of {}", name(g, x)), "Sitting up by lamplight", Venue::Home, Company::Household, 4, &[(W::Comfort, 11.0), (W::Diversion, 3.0)]);
        p.inputs = vec![(x, 0.25)];
        if let Some(l) = turn(g, Lamp, i, g.gfound[x.ix()]) {
            p.kit = vec![l];
            if i >= lights.len() {
                p.name = format!("an evening by {} {} lit with {}", article(&name(g, l)), name(g, l), name(g, x));
            }
        }
        (p.from_hour, p.to_hour) = evening;
        add(g, p);
    }

    // ---- standing
    let mut p = base(format!("holding forth on the {square}"), format!("held forth on the {square}"), "Holding forth at {place}", Venue::Outdoors, Company::Crowd, 4, &[(W::Standing, 4.0), (W::Company, 1.5)]);
    (p.from_hour, p.to_hour) = (cu.rise + 2.0, 20.0);
    p.min_age = 16.0;
    add(g, p);
    for x in of(g, Finery) {
        let mut p = base(format!("walking out in {} {}", article(&name(g, x)), name(g, x)), format!("walked out in {} {}", article(&name(g, x)), name(g, x)), "Walking out in their best", Venue::Outdoors, Company::Crowd, 3, &[(W::Standing, 8.0)]);
        p.kit = vec![x];
        (p.from_hour, p.to_hour) = (cu.rise + 2.0, 21.0);
        add(g, p);
    }
    for x in of(g, Jewel) {
        let mut p = base(format!("wearing {} {}", article(&name(g, x)), name(g, x)), format!("wore {} {}", article(&name(g, x)), name(g, x)), "Being seen", Venue::Anywhere, Company::Crowd, 1, &[(W::Standing, 6.0)]);
        p.kit = vec![x];
        add(g, p);
    }
    // Keeping a table: food, drink and the vessels to serve them, all at once.
    let foods: Vec<GoodId> = of(g, Dish).into_iter().chain(of(g, Staple)).collect();
    let drinks: Vec<GoodId> = of(g, Liquor).into_iter().chain(of(g, Brew)).collect();
    for i in 0..2usize.min(foods.len()).min(drinks.len()) {
        let (f, d) = (foods[i], drinks[i]);
        let mut p = base(format!("keeping a table of {} and {}", name(g, f), name(g, d)), format!("kept a table of {} and {}", name(g, f), name(g, d)), "Keeping a table", Venue::Home, Company::Friends, 8, &[(W::Standing, 16.0), (W::Company, 8.0), (W::Sustenance, 9.0)]);
        p.inputs = vec![(f, 1.5), (d, 0.6)];
        if let Some(c) = turn(g, Cups, i + 1, g.gfound[f.ix()] && g.gfound[d.ix()]) {
            p.kit = vec![c];
        }
        (p.from_hour, p.to_hour) = evening;
        p.min_age = 16.0;
        add(g, p);
    }
    for x in of(g, Scent) {
        let mut p = base(format!("a touch of {}", name(g, x)), format!("wore {}", name(g, x)), "Dressing", Venue::Home, Company::Alone, 1, &[(W::Standing, 5.0)]);
        p.inputs = vec![(x, 0.1)];
        add(g, p);
    }
    for x in of(g, Trim) {
        let v = venue_of(g, x);
        let mut p = base(format!("{} at the {}", name(g, x), bname(g, v)), format!("was groomed at the {}", bname(g, v)), "Being groomed at {place}", v, Company::Alone, 3, &[(W::Standing, 9.0), (W::Comfort, 3.0)]);
        p.inputs = vec![(x, 1.0)];
        (p.from_hour, p.to_hour) = (cu.rise + 1.0, cu.sup);
        add(g, p);
    }
    let incenses = of(g, Incense);
    let idols = of(g, Idol);
    for i in 0..incenses.len().max(if incenses.is_empty() { 0 } else { idols.len() }) {
        let x = incenses[i % incenses.len()];
        let mut p = base(format!("an offering of {}", name(g, x)), format!("made an offering of {}", name(g, x)), "Making an offering", Venue::Home, Company::Household, 2, &[(W::Standing, 4.0), (W::Safety, 4.0), (W::Company, 2.0)]);
        p.inputs = vec![(x, 0.5)];
        if let Some(idol) = turn(g, Idol, i, g.gfound[x.ix()]) {
            p.kit = vec![idol];
            p.name = format!("an offering of {} before the {}", name(g, x), name(g, idol));
        }
        p.rite = true;
        add(g, p);
    }

    // ---- safety
    let mut p = base("keeping watch by turns".into(), "kept watch".into(), "Keeping watch", Venue::Home, Company::Household, 8, &[(W::Safety, 4.0)]);
    (p.from_hour, p.to_hour) = (21.0, 3.0);
    p.min_age = 14.0;
    add(g, p);
    let mut p = base("walking home in company".into(), "walked home in company".into(), "Walking in company", Venue::Anywhere, Company::Friends, 2, &[(W::Safety, 3.0), (W::Company, 1.0)]);
    (p.from_hour, p.to_hour) = (cu.work_to, 24.0);
    add(g, p);
    for x in of(g, Lock) {
        let mut p = base(format!("barring the door with {} {}", article(&name(g, x)), name(g, x)), "barred the door".into(), "Barring the door", Venue::Home, Company::Household, 1, &[(W::Safety, 7.0)]);
        p.kit = vec![x];
        (p.from_hour, p.to_hour) = (cu.sup, 24.0);
        add(g, p);
    }
    for x in of(g, Weapon) {
        let mut p = base(format!("keeping {} {} to hand", article(&name(g, x)), name(g, x)), format!("kept {} {} to hand", article(&name(g, x)), name(g, x)), "Seeing to their arms", Venue::Home, Company::Alone, 1, &[(W::Safety, 5.0)]);
        p.kit = vec![x];
        p.min_age = 14.0;
        add(g, p);
    }
    for x in of(g, Charm) {
        let mut p = base(format!("hanging {} {} at the door", article(&name(g, x)), name(g, x)), format!("hung {} {} at the door", article(&name(g, x)), name(g, x)), "Seeing to the door-charm", Venue::Home, Company::Household, 1, &[(W::Safety, 6.0)]);
        p.kit = vec![x];
        add(g, p);
    }
    for x in of(g, Guard) {
        let v = venue_of(g, x);
        let mut p = base(format!("{} from the {}", name(g, x), bname(g, v)), format!("hired a watch from the {}", bname(g, v)), "Hiring a watch at {place}", v, Company::Alone, 2, &[(W::Safety, 9.0)]);
        p.inputs = vec![(x, 1.0)];
        p.min_age = 16.0;
        add(g, p);
    }
    for x in of(g, Warding) {
        let v = venue_of(g, x);
        let mut p = base(format!("{} at the {}", name(g, x), bname(g, v)), format!("was warded at the {}", bname(g, v)), "Being warded at {place}", v, Company::Alone, 2, &[(W::Safety, 12.0)]);
        p.inputs = vec![(x, 1.0)];
        add(g, p);
    }
    for x in of(g, Reading) {
        let v = venue_of(g, x);
        let mut p = base(format!("{} at the {}", name(g, x), bname(g, v)), format!("had a reading at the {}", bname(g, v)), "Having a reading at {place}", v, Company::Alone, 2, &[(W::Diversion, 8.0), (W::Safety, 4.0)]);
        p.inputs = vec![(x, 1.0)];
        p.min_age = 14.0;
        add(g, p);
    }

    // ---- lessons: the school teaches a few of the world's crafts, the bookish ones first.
    let mut teachable: Vec<SkillId> = g.c.skills.iter().filter(|s| s.id != g.c.common).map(|s| s.id).collect();
    g.rng.shuffle(&mut teachable);
    teachable.sort_by(|a, b| g.c.skills[b.ix()].bookish.partial_cmp(&g.c.skills[a.ix()].bookish).unwrap_or(std::cmp::Ordering::Equal));
    let lessons = of(g, Lesson);
    let n_taught = g.rng.int(3, 5) as usize;
    for (i, sk) in teachable.into_iter().take(n_taught.max(lessons.len())).enumerate() {
        if lessons.is_empty() {
            break;
        }
        let x = lessons[i % lessons.len()];
        let v = venue_of(g, x);
        let craft = g.c.skills[sk.ix()].name.clone();
        let what = if lessons.len() > 1 { format!("{} in {craft}", name(g, x)) } else { format!("a lesson in {craft}") };
        let mut p = base(format!("{what} at the {}", bname(g, v)), format!("had a lesson in {craft}"), "At lessons in {place}", v, Company::Crowd, 8, &[(W::Standing, 1.0)]);
        p.inputs = vec![(x, 1.0)];
        p.teaches = Some((sk, 1.0));
        (p.min_age, p.max_age) = (6.0, 40.0);
        (p.from_hour, p.to_hour) = (cu.work_from, cu.work_to - 2.0);
        add(g, p);
    }
    // The loan's handling is nobody's pastime: the lender's trade is its use.
    if let Some(h) = g.first_of(Handling, false) {
        g.c.lending = Some(h);
        g.guses[h.ix()] += 1;
    }
}

/// A practice for a thing nothing else uses.
pub(crate) fn fallback(g: &mut Gen, x: GoodId) {
    let nm = name(g, x);
    let p = match g.c.goods[x.ix()].class {
        GoodClass::Durable => {
            let mut p = base(format!("showing off {} {}", article(&nm), nm), format!("showed off {} {}", article(&nm), nm), "Showing off their things", Venue::Home, Company::Friends, 2, &[(W::Standing, 4.0), (W::Company, 4.0)]);
            p.kit = vec![x];
            p
        }
        GoodClass::Service => {
            let v = venue_of(g, x);
            let mut p = base(format!("{} at the {}", nm, bname(g, v)), format!("went to the {}", bname(g, v)), "At {place}", v, Company::Crowd, 4, &[(W::Diversion, 15.0)]);
            p.inputs = vec![(x, 1.0)];
            p
        }
        _ => {
            let mut p = base(format!("a taste of {nm}"), format!("tried {nm}"), "Tasting", Venue::Anywhere, Company::Alone, 1, &[(W::Diversion, 6.0)]);
            p.inputs = vec![(x, 1.0)];
            p
        }
    };
    add(g, p);
}
