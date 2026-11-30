//! A codex as a gazetteer a person can read: what there is on this world,
//! how each thing is made, what people do with their time, what goes wrong,
//! what can be discovered. `summary` is the same world in one line.
use super::*;
use std::fmt::Write;

fn num(x: f32) -> String {
    if x >= 100.0 {
        format!("{x:.0}")
    } else if x >= 10.0 {
        format!("{x:.1}")
    } else {
        format!("{x:.2}")
    }
}

fn list(c: &Codex, items: &[(GoodId, f32)]) -> String {
    let v: Vec<String> = items.iter().map(|(g, q)| format!("{} {}", num(*q), c.goods[g.ix()].name)).collect();
    v.join(" + ")
}

fn tech_tag(c: &Codex, t: Option<TechId>) -> String {
    match t {
        Some(t) if !c.has(Some(t)) => format!(" [needs {}]", c.techs[t.ix()].name),
        _ => String::new(),
    }
}

fn class_name(c: GoodClass) -> &'static str {
    match c {
        GoodClass::Raw => "raw",
        GoodClass::Material => "material",
        GoodClass::Consumable => "consumable",
        GoodClass::Durable => "durable",
        GoodClass::Tool => "tool",
        GoodClass::Service => "service",
    }
}

fn recipe_line(c: &Codex, r: &Recipe) -> String {
    let mut s = String::new();
    let hours: f32 = planner::batch_hours(r);
    let craft = &c.skills[r.labour[0].0.ix()].name;
    let from = if r.inputs.is_empty() { String::new() } else { format!("{} -> ", list(c, &r.inputs)) };
    let _ = write!(s, "{from}{} | {} h of {craft} at a {}", list(c, &r.outputs), num(hours), c.buildings[r.building.ix()].name);
    if let Some((res, _)) = r.site {
        let _ = write!(s, " on {}", c.resources[res.ix()].name);
    }
    if !r.tools.is_empty() {
        let t: Vec<String> = r.tools.iter().map(|x| c.goods[x.0.ix()].name.clone()).collect();
        let _ = write!(s, " | tools: {}", t.join(", "));
    }
    if r.overhead_hours >= 2.0 {
        let _ = write!(s, " | overhead {} h a day", num(r.overhead_hours));
    }
    if r.season.iter().any(|m| (m - 1.0).abs() > 0.05) {
        let v: Vec<String> = r.season.iter().zip(&c.seasons).map(|(m, se)| format!("{} x{m:.1}", se.name)).collect();
        let _ = write!(s, " | {}", v.join(", "));
    }
    if !r.nuisance.is_empty() {
        let v: Vec<String> = r.nuisance.iter().map(|e| effects::phrase(e, c)).collect();
        let _ = write!(s, " | nearby: {}", v.join("; "));
    }
    s.push_str(&tech_tag(c, r.tech));
    s
}

/// A lesson bought at a school: done for what it teaches, not for any want it answers.
fn lesson(p: &Practice) -> bool {
    p.teaches.is_some() && matches!(p.venue, Venue::At(_)) && p.yields.iter().map(|y| y.1).sum::<f32>() <= 3.0
}

/// The kinds of effect a codex holds anywhere, sorted.
pub fn effect_kinds(c: &Codex) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = Vec::new();
    let mut see = |e: &Effect| {
        let k = effects::kind_name(e);
        if !v.contains(&k) {
            v.push(k);
        }
    };
    c.goods.iter().flat_map(|g| &g.effects).for_each(&mut see);
    c.practices.iter().flat_map(|p| &p.effects).for_each(&mut see);
    c.buildings.iter().flat_map(|b| &b.serves).for_each(&mut see);
    c.recipes.iter().flat_map(|r| &r.nuisance).for_each(&mut see);
    c.hazards.iter().flat_map(|h| &h.deranges).for_each(&mut see);
    for t in &c.techs {
        for g in &t.grants {
            if let TechGrant::Standing { effect } = g {
                see(effect);
            }
        }
    }
    v.sort();
    v
}

/// How many goods, practices, building types and techs carry an effect, and out of how many.
/// (Recipes with a nuisance are counted apart: see `summary`.)
pub fn effect_carriers(c: &Codex) -> (usize, usize) {
    let with = c.goods.iter().filter(|g| !g.effects.is_empty()).count()
        + c.practices.iter().filter(|p| !p.effects.is_empty()).count()
        + c.buildings.iter().filter(|b| !b.serves.is_empty()).count()
        + c.techs.iter().filter(|t| t.grants.iter().any(|g| matches!(g, TechGrant::Standing { .. } | TechGrant::Shield { .. }))).count();
    (with, c.goods.len() + c.practices.len() + c.buildings.len() + c.techs.len())
}

/// A world in one line.
pub fn summary(c: &Codex) -> String {
    let l = planner::liveability(c);
    let raw = c.goods.iter().filter(|g| g.class == GoodClass::Raw).count();
    let services = c.goods.iter().filter(|g| g.class == GoodClass::Service).count();
    let depth = c.goods.iter().map(|g| g.tier).max().unwrap_or(0);
    let hazards: Vec<String> = c.hazards.iter().map(|h| format!("{:?}", h.kind).to_lowercase()).collect();
    let caps: String = c.capability.iter().map(|l| char::from(b'0' + (*l).min(9))).collect();
    let (with, of) = effect_carriers(c);
    let bank = match c.lending.and_then(|l| c.recipes.iter().find(|r| r.outputs[0].0 == l)) {
        Some(r) if planner::usable(c, r) => "bank at founding",
        Some(_) => "bank to be discovered",
        None => "no bank",
    };
    format!(
        "seed {}: {} ({}) | {} goods ({} raw from {} resources, {} services, tiers 0-{}) {} recipes {} practices {} buildings | {} fields {} techs ({} known) caps {} | hazards {} | effects on {}/{} [{}] | {} | subsistence {:.1}% comfort {:.1}% of labour, {} seasons, {} rest days{}",
        c.seed,
        c.culture.people_name,
        c.culture.coin,
        c.goods.len(),
        raw,
        c.resources.len(),
        services,
        depth,
        c.recipes.len(),
        c.practices.len(),
        c.buildings.len(),
        c.fields.len(),
        c.techs.len(),
        c.known.iter().filter(|k| **k).count(),
        caps,
        hazards.join("+"),
        with,
        of,
        effect_kinds(c).join(" "),
        bank,
        l.subsistence * 100.0,
        l.comfort * 100.0,
        c.seasons.len(),
        c.culture.rest_days.len(),
        if l.problems.is_empty() { String::new() } else { format!(" | NOT LIVEABLE: {}", l.problems.join("; ")) },
    )
}

/// The gazetteer.
pub fn describe(c: &Codex) -> String {
    let mut s = String::new();
    let cu = &c.culture;
    let _ = writeln!(s, "THE WORLD OF THE {} (seed {})", cu.people_name.to_uppercase(), c.seed);
    let _ = writeln!(s, "{}", summary(c));

    let _ = writeln!(s, "\n== CALENDAR AND CUSTOM ==");
    let seasons: Vec<String> = c.seasons.iter().map(|x| format!("{} (days {}-{}, {}, going x{:.2})", x.name, x.start + 1, x.start + x.days, if x.harshness < -0.33 { "bitter" } else if x.harshness > 0.33 { "sweltering" } else { "mild" }, x.going)).collect();
    let _ = writeln!(s, "Seasons: {}", seasons.join("; "));
    let days: Vec<String> = cu.weekdays.iter().enumerate().map(|(i, d)| if cu.rest_days.contains(&(i as u8)) { format!("{d} (rest)") } else { d.clone() }).collect();
    let _ = writeln!(s, "Week: {}", days.join(", "));
    let _ = writeln!(s, "They rise at {:.1}, work {:.1}-{:.1}, sup at {:.1}, and eat {} meals a day. Their coin is the {}; an hour of common labour is reckoned at {} of them.", cu.rise, cu.work_from, cu.work_to, cu.sup, cu.meals, cu.coin, num(c.base_wage));
    let o = &c.outside;
    let _ = writeln!(s, "Traders: {} call every {} days and stay {}, carrying {:.0} bulk per hundred townspeople; they buy at {:.0}% and sell at {:.0}% of the price outside.", o.name, o.every_days, o.stay_days, o.capacity, o.buy * 100.0, o.sell * 100.0);
    let falls: Vec<String> = ALL_WANTS.iter().map(|w| format!("{} {}", w.name(), num(c.want_fall[*w as usize]))).collect();
    let _ = writeln!(s, "Wants fall each day by: {}", falls.join(", "));
    let caps: Vec<String> = ALL_CAPABILITIES.iter().map(|x| format!("{} {}", x.name(), c.level(*x))).collect();
    let _ = writeln!(s, "Capabilities: {}", caps.join(", "));

    let _ = writeln!(s, "\n== CRAFTS ==");
    for sk in &c.skills {
        let makes: Vec<String> = {
            let mut v: Vec<String> = Vec::new();
            for r in c.recipes.iter().filter(|r| r.labour[0].0 == sk.id) {
                let n = c.goods[r.outputs[0].0.ix()].name.clone();
                if !v.contains(&n) {
                    v.push(n);
                }
            }
            let more = v.len().saturating_sub(6);
            v.truncate(6);
            if more > 0 {
                v.push(format!("and {more} more"));
            }
            v
        };
        let field = c.fields.iter().find(|f| f.scholars == sk.id).map(|f| format!("the scholars of {}", f.name));
        let what = field.unwrap_or(if makes.is_empty() { if sk.id == c.common { "common labour: anyone can do it".into() } else { "building, and the town's other work".into() } } else { format!("makes {}", makes.join(", ")) });
        let _ = writeln!(s, "  {} (one who follows it: {}), {:.0} days to learn: {}", sk.name, sk.role, sk.learn_days, what);
    }

    let _ = writeln!(s, "\n== THE LAND ==");
    for r in &c.resources {
        let _ = writeln!(s, "  {}: {} (covers {:.1}% of the land)", r.name, r.gloss, r.abundance * 100.0);
    }

    let _ = writeln!(s, "\n== GOODS ==");
    for tier in 0..=5u8 {
        let here: Vec<&GoodDef> = c.goods.iter().filter(|g| g.tier == tier).collect();
        if here.is_empty() {
            continue;
        }
        let _ = writeln!(s, "-- tier {tier} --");
        for g in here {
            let trade = if g.tradeable { format!("outside {}", num(g.outside_price)) } else { "not traded".to_string() };
            let _ = writeln!(s, "  {} [{}, per {}]: {}. ({} h of labour, base price {}, {})", g.name, class_name(g.class), g.unit, g.gloss, num(g.labour_hours), num(g.base_price), trade);
            for r in c.recipes.iter().filter(|r| r.outputs.iter().any(|o| o.0 == g.id)) {
                let role = if r.outputs[0].0 == g.id { "made" } else { "by-product" };
                let _ = writeln!(s, "      {role}: {}", recipe_line(c, r));
            }
            let mut uses: Vec<String> = Vec::new();
            for r in c.recipes.iter().filter(|r| r.inputs.iter().chain(&r.tools).any(|x| x.0 == g.id)) {
                let n = c.goods[r.outputs[0].0.ix()].name.clone();
                if !uses.contains(&n) {
                    uses.push(n);
                }
            }
            let n_made = uses.len();
            uses.truncate(8);
            if n_made > 8 {
                uses.push(format!("{} more", n_made - 8));
            }
            let built: Vec<String> = c.buildings.iter().filter(|b| b.materials.iter().any(|m| m.0 == g.id)).map(|b| b.name.clone()).take(4).collect();
            if !uses.is_empty() {
                let _ = writeln!(s, "      goes into: {}", uses.join(", "));
            }
            if !built.is_empty() {
                let _ = writeln!(s, "      built into: {}", built.join(", "));
            }
        }
    }

    let _ = writeln!(s, "\n== PRACTICES ==");
    for w in ALL_WANTS {
        let _ = writeln!(s, "-- {} --", w.name());
        for p in c.practices.iter().filter(|p| planner::chief_want(p) == Some(w) && !lesson(p)) {
            let venue = match p.venue {
                Venue::Home => "at home".to_string(),
                Venue::Visit => "as a guest".to_string(),
                Venue::At(b) => format!("at a {}", c.buildings[b.ix()].name),
                Venue::Outdoors => "out of doors".to_string(),
                Venue::Anywhere => "anywhere".to_string(),
            };
            let yields: Vec<String> = p.yields.iter().map(|(w, y)| format!("{} {}{}", w.name(), if *y >= 0.0 { "+" } else { "" }, num(*y))).collect();
            let mut line = format!("  {}: {venue}, {} slots; {}", p.name, p.slots, yields.join(", "));
            if !p.inputs.is_empty() {
                let _ = write!(line, "; uses {}", list(c, &p.inputs));
            }
            if !p.kit.is_empty() {
                let k: Vec<String> = p.kit.iter().map(|x| c.goods[x.ix()].name.clone()).collect();
                let _ = write!(line, "; needs {}", k.join(", "));
            }
            if p.rest_day_only {
                line.push_str("; rest days only");
            }
            if p.rite {
                line.push_str("; a rite");
            }
            if p.vice >= 0.3 {
                line.push_str("; a vice");
            }
            if !p.seasons.is_empty() {
                let v: Vec<String> = p.seasons.iter().map(|x| c.seasons[x.ix()].name.clone()).collect();
                let _ = write!(line, "; in {}", v.join(", "));
            }
            if let Some((sk, d)) = p.teaches {
                let _ = write!(line, "; teaches {} ({} days' worth)", c.skills[sk.ix()].name, num(d));
            }
            if !p.effects.is_empty() {
                let v: Vec<String> = p.effects.iter().map(|e| effects::phrase(e, c)).collect();
                let _ = write!(line, "; {}", v.join("; "));
            }
            line.push_str(&tech_tag(c, p.tech));
            let _ = writeln!(s, "{line}");
        }
    }

    let _ = writeln!(s, "-- lessons --");
    for p in c.practices.iter().filter(|p| lesson(p)) {
        if let (Some((sk, d)), Venue::At(b)) = (p.teaches, p.venue) {
            let _ = writeln!(s, "  {}: at a {}, {} slots; uses {}; teaches {} ({} days' worth){}", p.name, c.buildings[b.ix()].name, p.slots, list(c, &p.inputs), c.skills[sk.ix()].name, num(d), tech_tag(c, p.tech));
        }
    }

    let _ = writeln!(s, "\n== BUILDINGS ==");
    let lm = &c.landmarks;
    for b in &c.buildings {
        let mut marks: Vec<&str> = Vec::new();
        for (id, what) in [(lm.house, "the founding house"), (lm.hall, "hall of government"), (lm.watch_house, "watch-house"), (lm.market, "market"), (lm.square, "square"), (lm.green, "green"), (lm.school, "school"), (lm.store, "store")] {
            if id == b.id {
                marks.push(what);
            }
        }
        let mark = if marks.is_empty() { String::new() } else { format!(" <{}>", marks.join(", ")) };
        let costs = format!("{} + {} h of {} per ten tiles, upkeep {:.1}% a year", list(c, &b.materials), num(b.build_hours), c.skills[b.builder.ix()].name, b.upkeep * 100.0);
        let _ = writeln!(s, "  {} [{:?}]{mark}: {}. Built of {costs}{}", b.name, b.class, b.gloss, tech_tag(c, b.tech));
    }

    let _ = writeln!(s, "\n== HAZARDS ==");
    for h in &c.hazards {
        let per_year: f32 = h.chance.iter().zip(&c.seasons).map(|(p, se)| p * se.days as f32).sum();
        let _ = writeln!(s, "  {} [{:?}]: {}. (about {:.2} strikes a year)", h.name, h.kind, h.gloss, per_year);
        let shields = |e: &Effect| matches!(e, Effect::Shield { hazard, .. } if *hazard == h.id);
        for b in c.buildings.iter().filter(|b| b.serves.iter().any(shields)) {
            let costs = planner::unit_costs(c, true);
            let hours = planner::building_cost(&costs, b) * planner::typical_floor(b) / 10.0;
            let _ = writeln!(s, "      blunted by {} ({}), about {:.0} hours to raise: {:.1}% of a year's labour of a thousand people{}", b.name, b.gloss, hours, hours / (planner::labour_supply(c) * 28.0) * 100.0, tech_tag(c, b.tech));
        }
        for g in c.goods.iter().filter(|g| g.effects.iter().any(shields)) {
            let _ = writeln!(s, "      blunted by a stock of {}", g.name);
        }
        for t in c.techs.iter().filter(|t| t.grants.iter().any(|g| matches!(g, TechGrant::Shield { hazard, .. } if *hazard == h.id))) {
            let _ = writeln!(s, "      blunted by the finding {} ({} scholar-days)", t.name, num(t.cost));
        }
    }

    let _ = writeln!(s, "\n== FIELDS AND FINDINGS ==");
    for f in &c.fields {
        let _ = writeln!(s, "-- {}: {} (scholars: {}) --", f.name, f.gloss, c.skills[f.scholars.ix()].role);
        for t in c.techs.iter().filter(|t| t.field == f.id) {
            let req: Vec<String> = t.requires.iter().map(|r| c.techs[r.ix()].name.clone()).collect();
            let state = if c.known[t.id.ix()] { "known".to_string() } else { format!("{} scholar-days (they guess {}), clarity {:.0}%", num(t.cost), num(t.guess), t.clarity * 100.0) };
            let after = if req.is_empty() { String::new() } else { format!("; after {}", req.join(", ")) };
            let mats = if t.materials.is_empty() { String::new() } else { format!("; uses {} a day", list(c, &t.materials)) };
            let _ = writeln!(s, "  {} [{state}{after}{mats}]: {}", t.name, t.gloss);
        }
    }

    let _ = writeln!(s, "\n== THE FOUNDING PLAN (per thousand people) ==");
    let l = planner::liveability(c);
    let _ = writeln!(s, "A thousand people offer {:.0} hours of labour a day. Subsistence takes {:.1}% of it; services and comforts in the plan {:.1}%; the plan's stations employ {:.1}%.", l.supply, l.subsistence * 100.0, l.comfort * 100.0, l.founding * 100.0);
    let shares: Vec<String> = ALL_WANTS.iter().map(|w| format!("{} {:.0}%", w.name(), l.by_want[*w as usize] * 100.0)).collect();
    let _ = writeln!(s, "Of subsistence labour: {}; housing {:.0}%; bought from outside {:.1}%.", shares.join(", "), l.housing * 100.0, l.imports * 100.0);
    let counts: Vec<String> = ALL_WANTS.iter().map(|w| format!("{} {}", w.name(), l.practices[*w as usize])).collect();
    let _ = writeln!(s, "Practices to hand at the founding: {}", counts.join(", "));
    let p = planner::plan(c);
    let costs = planner::unit_costs(c, false);
    let _ = writeln!(s, "The subsistence standard, per person per day:");
    for (pi, n) in p.basket.sessions.iter().enumerate().filter(|x| *x.1 > 0.0) {
        let pr = &c.practices[pi];
        let _ = writeln!(s, "  {:>5.2} x {} ({} h of labour in what it uses up)", n, pr.name, num(planner::session_cost(&costs, pr).max(0.0)));
    }
    let _ = writeln!(s, "The work that supplies it, in hours a day:");
    let mut work: Vec<(f32, &Recipe)> = c.recipes.iter().zip(&p.subsistence_batches).map(|(r, b)| (b * (planner::batch_hours(r) + planner::overhead_per_batch(r)), r)).filter(|x| x.0 >= 1.0).collect();
    work.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (h, r) in work.iter().take(25) {
        let _ = writeln!(s, "  {:>7.1} h: {}", h, r.name);
    }
    let _ = writeln!(s, "Stations of the whole plan (subsistence and comforts):");
    let mut st = c.founding.clone();
    st.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (r, n) in st {
        let _ = writeln!(s, "  {:>7.2} stations: {}", n, c.recipes[r.ix()].name);
    }
    if !l.problems.is_empty() {
        let _ = writeln!(s, "NOT LIVEABLE: {}", l.problems.join("; "));
    }
    s
}
