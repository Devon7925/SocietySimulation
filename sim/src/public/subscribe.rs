//! What a work is worth to whom, and what people pay toward it of their own accord.
//!
//! A work's worth to a household is what it averts and adds where they live and work, by their own reckoning:
//! for each hazard it blunts, how often the town reckons that hazard comes (`strike_rate`) times what a strike
//! would cost this household (`exposure`) times how much of that the work would spare them over whatever else
//! shields them; for pleasantness, what a nicer neighbourhood does for their home; for sickness passing less
//! readily, the sickness spared. To that they add, as far as they care for others (`decide::regard`: a little for
//! strangers, more for friends), what it does for the rest of those it reaches.
//!
//! What they pay follows from what one more coin of theirs buys. A work's upkeep is shared by everyone who pays
//! toward it, so a coin buys a household only its worth over the work's whole upkeep - which is little where many
//! share it. A household pays while that is more than a coin weighs with it (`decide::dearness`), and no more
//! than the work still lacks after what others (and any agency keeping it) put in. Besides, a household may feel
//! bound to pay its part - the upkeep shared as the work's good is shared - as far as its head cares for the
//! community, the more readily the more of the upkeep it sees others meeting. Nothing here says how much the town
//! as a whole should or will raise.
use super::*;
use crate::codex::{BuildingClass, HazardKind};

/// The standing works whose reach covers a place.
pub fn works_reaching(w: &World, place: PlaceId) -> Vec<BuildingId> {
    let Some(pos) = w.places.get(place.ix()).map(|p| p.pos) else { return Vec::new() };
    let infra: Vec<BuildingId> = infra(w);
    infra.into_iter().filter(|b| reaches(w, *b, pos)).collect()
}

fn infra(w: &World) -> Vec<BuildingId> {
    w.buildings.iter().filter(|b| b.standing && w.codex.building(b.kind).class == BuildingClass::Infra && !w.codex.building(b.kind).serves.is_empty()).map(|b| b.id).collect()
}

fn reaches(w: &World, b: BuildingId, pos: (i32, i32)) -> bool {
    let bd = &w.buildings[b.ix()];
    let t = w.codex.building(bd.kind);
    if t.reach == 0 { return true; }
    let at = w.places[bd.place.ix()].pos;
    let (dx, dy) = (at.0 - pos.0, at.1 - pos.1);
    dx * dx + dy * dy <= (t.reach as i32).pow(2)
}

/// What a work kept up is worth to a household itself a day, in coins (see the module comment). Bounded by the
/// work's effects and the household's engagements.
pub fn own_worth(w: &World, h: HouseholdId, b: BuildingId) -> f32 {
    let Some(bd) = w.buildings.get(b.ix()) else { return 0.0 };
    if !bd.standing || w.households.get(h.ix()).is_none_or(|x| x.members.is_empty()) { return 0.0; }
    let t = w.codex.building(bd.kind);
    let home = w.home_place_of(h).unwrap_or(w.map.heart);
    let home_pos = w.places[home.ix()].pos;
    let at_home = reaches(w, b, home_pos);
    // Where they work, for what strikes land and premises.
    let at_work = w.members(h).iter().flat_map(|m| w.persons[m.ix()].jobs.iter()).any(|j| w.firms.get(j.firm.ix()).and_then(|f| f.sites.first()).is_some_and(|s| reaches(w, *s, w.places[w.buildings[s.ix()].place.ix()].pos)));
    let mut v = 0.0;
    for e in &t.serves {
        match *e {
            Effect::Shield { hazard, factor } => {
                let Some(def) = w.codex.hazards.get(hazard.ix()) else { continue };
                let exposed = at_home || (def.kind == HazardKind::Blight && at_work);
                if !exposed { continue; }
                let other = without(w, b, home, hazard, factor) * hazards::own_shield(w, h, hazard);
                let spared = (other - other.min(factor)).max(0.0);
                v += strike_rate(w, hazard) * exposure(w, h, hazard) * spared;
            }
            Effect::Contagion { factor } if at_home && factor < 1.0 => {
                for (i, def) in w.codex.hazards.iter().enumerate() {
                    if def.kind != HazardKind::Sickness { continue; }
                    let hz = HazardId(i as u16);
                    v += strike_rate(w, hz) * exposure(w, h, hz) * (1.0 - factor) * shield_at(w, home, hz);
                }
            }
            Effect::Amenity { factor } if at_home => v += crate::housing::shelter_worth(w, h) * crate::housing::home_quality(w, h) * (factor - 1.0),
            Effect::Watch { factor } if at_home => {
                let sec = w.head_of(h).map(|p| w.persons[p.ix()].prefs[Pref::Security]).unwrap_or(0.5);
                v += crate::housing::shelter_worth(w, h) * 0.05 * sec * (factor - 1.0).max(0.0);
            }
            _ => {}
        }
    }
    v
}

/// The shield a place would have against a hazard without this work: what reaches it now (the cache), less this
/// work's own part where it is the best shield in reach. O(1).
fn without(w: &World, b: BuildingId, place: PlaceId, hazard: HazardId, factor: f32) -> f32 {
    let now = shield_at(w, place, hazard);
    let this = 1.0 - (1.0 - factor) * w.buildings[b.ix()].condition.clamp(0.0, 1.0);
    if reaches(w, b, w.places[place.ix()].pos) && this > 0.0 { (now / this).min(1.0) } else { now }
}

/// How much one coin of a household weighs with it, and how far it cares for a stranger's good, from its head.
fn weights(w: &World, h: HouseholdId) -> (f32, f32) {
    match w.head_of(h) {
        Some(p) => (crate::decide::dearness(w, p), 0.12 * w.persons[p.ix()].prefs[Pref::Community]),
        None => (4.0, 0.0),
    }
}

/// What the work does for others, as far as this household cares: strangers at its regard for strangers, its
/// adults' friends (whose homes it reaches) at its regard for them.
fn for_others(w: &World, h: HouseholdId, b: BuildingId, own: f32) -> f32 {
    let (_, stranger) = weights(w, h);
    let total = w.public.worth.iter().find(|(x, _, _)| *x == b).map(|(_, v, _)| *v).unwrap_or(0.0);
    let mut v = stranger * (total - own).max(0.0);
    let Some(head) = w.head_of(h) else { return v };
    let mut seen: Vec<HouseholdId> = vec![h];
    for f in w.persons[head.ix()].friends.iter().take(8) {
        let Some(p) = w.persons.get(f.id.ix()).filter(|p| p.present) else { continue };
        if seen.contains(&p.household) { continue; }
        seen.push(p.household);
        let r = crate::decide::regard(w, head, f.id);
        if r > stranger { v += (r - stranger) * own_worth(w, p.household, b); }
    }
    v
}

pub(super) fn worth_to(w: &World, h: HouseholdId, b: BuildingId) -> f32 {
    let own = own_worth(w, h, b);
    own + for_others(w, h, b, own)
}

/// What a work kept up is worth to a firm a day: the harm it spares its stock, its premises and its land-work
/// where its sites are in reach, and the yield it adds there. Bounded by the firm's sites and the work's effects.
fn firm_worth(w: &World, f: FirmId, b: BuildingId) -> f32 {
    let Some(firm) = w.firms.get(f.ix()).filter(|x| x.open) else { return 0.0 };
    let t = w.codex.building(w.buildings[b.ix()].kind);
    let sites: Vec<BuildingId> = firm.sites.iter().copied().filter(|s| reaches(w, b, w.places[w.buildings[s.ix()].place.ix()].pos)).collect();
    if sites.is_empty() { return 0.0; }
    let share = sites.len() as f32 / firm.sites.len().max(1) as f32;
    let goods: f32 = firm.stock.iter().enumerate().map(|(g, q)| q * crate::economy::market_price(w, GoodId(g as u16))).sum::<f32>() * share;
    let walls: f32 = sites.iter().filter(|s| w.buildings[s.ix()].owner == Owner::Firm(f)).map(|s| w.buildings[s.ix()].value).sum();
    let output = firm.yesterday.revenue.max(0.0) * share;
    let mut v = 0.0;
    for e in &t.serves {
        match *e {
            Effect::Shield { hazard, factor } => {
                let Some(def) = w.codex.hazards.get(hazard.ix()) else { continue };
                let other = without(w, b, w.buildings[sites[0].ix()].place, hazard, factor);
                let spared = (other - other.min(factor)).max(0.0);
                let days = def.days.max(1) as f32;
                let exposed = match def.kind {
                    HazardKind::Blight => if firm.lines.iter().any(|l| w.codex.recipes.get(l.recipe.ix()).and_then(|r| r.site).is_some_and(|(res, _)| def.strikes.contains(&res))) { output * days } else { 0.0 },
                    HazardKind::Ruin => (goods + walls) * days * 0.05,
                    HazardKind::Inundation => goods + output * days,
                    HazardKind::Incursion => (goods + firm.cash) * 0.6,
                    _ => 0.0,
                };
                v += strike_rate(w, hazard) * def.severity * exposed * spared;
            }
            Effect::Bounty { factor } => if firm.lines.iter().any(|l| sites.contains(&l.site) && w.codex.recipes.get(l.recipe.ix()).is_some_and(|r| r.site.is_some())) { v += output * (factor - 1.0) * 0.3; },
            Effect::Keeping { factor } => v += goods * 0.02 * (1.0 - factor).max(0.0),
            _ => {}
        }
    }
    v
}

/// What an agency keeping a work up puts toward it a day, as others reckon it: its budget shared over the works it
/// keeps, no more than the work's upkeep.
fn agency_parts(w: &World, works: &[BuildingId]) -> Vec<(BuildingId, f32)> {
    let keepers: Vec<(BuildingId, Option<FirmId>)> = works.iter().map(|b| (*b, agencies::keeper_agency(w, *b))).collect();
    keepers.iter().map(|(b, k)| {
        let Some(a) = k.and_then(|f| w.polity.agency_of(f)) else { return (*b, 0.0) };
        let n = keepers.iter().filter(|(_, x)| *x == *k).count().max(1) as f32;
        (*b, (agencies::allotment(w, a.firm, &a.def) / n).min(crate::housing::upkeep_cost(w, *b).coins))
    }).collect()
}

/// The firm that holds what is subscribed toward a work no agency keeps up, made the first time anyone pays in.
fn fund_firm(w: &mut World, b: BuildingId) -> FirmId {
    if let Some((_, f)) = w.public.fund_firms.iter().find(|(x, f)| *x == b && w.firms.get(f.ix()).is_some_and(|y| y.open)) { return *f; }
    let name = format!("the {} fund", w.buildings[b.ix()].name);
    let f = crate::economy::found_firm(w, &name, FirmKind::Coop, Vec::new(), None);
    w.public.fund_firms.retain(|(x, _)| *x != b);
    w.public.fund_firms.push((b, f));
    f
}

/// Morning: what is subscribed is collected into the till of whoever keeps each work (its agency, or a fund of its
/// own) and funds spend on upkeep; weekly the town's worth of each work is reckoned, and by turns households and
/// firms weigh what they pay. Walks subscriptions daily; households and firms a seventh at a time.
pub(super) fn morning(w: &mut World) {
    let day = w.day();
    // Collection.
    let subs = w.public.subscriptions.clone();
    for s in subs {
        if !w.buildings.get(s.building.ix()).is_some_and(|b| b.standing) { w.public.subscriptions.retain(|x| x.building != s.building); continue; }
        let keeper = agencies::keeper_agency(w, s.building).unwrap_or_else(|| fund_firm(w, s.building));
        let paid = w.transfer(s.by, Owner::Firm(keeper), s.per_day);
        if paid <= 0.0 { continue; }
        if w.firms[keeper.ix()].is_agency() { w.firms[keeper.ix()].today.grant += paid; } else { w.firms[keeper.ix()].today.revenue += paid; }
        match w.public.funds.iter_mut().find(|(x, _)| *x == s.building) { Some(e) => e.1 += paid, None => w.public.funds.push((s.building, paid)) }
    }
    // Funds spend on their works.
    let funds = w.public.fund_firms.clone();
    for (b, f) in funds {
        if !w.firms.get(f.ix()).is_some_and(|x| x.open) || !w.buildings.get(b.ix()).is_some_and(|x| x.standing) { continue; }
        let have = w.purse(Owner::Firm(f));
        let spent = crate::housing::commission_upkeep(w, Owner::Firm(f), b, have);
        w.firms[f.ix()].today.upkeep += spent.min(have);
        if let Some(e) = w.public.funds.iter_mut().find(|(x, _)| *x == b) { e.1 = (e.1 - spent).max(0.0); }
    }
    let works = infra(w);
    if works.is_empty() { return; }
    if day.rem_euclid(DAYS_PER_WEEK as i32) == 0 || w.public.worth.is_empty() { reckon_worth(w, &works); }
    let parts = agency_parts(w, &works);
    // A seventh of households and of firms weigh their part.
    for h in 0..w.households.len() {
        if (h as i32 + day).rem_euclid(DAYS_PER_WEEK as i32) != 0 || w.households[h].members.is_empty() { continue; }
        let hid = HouseholdId(h as u32);
        let home = w.places[w.home_place_of(hid).unwrap_or(w.map.heart).ix()].pos;
        for &b in &works { if reaches(w, b, home) { weigh(w, Owner::Household(hid), b, &parts); } }
    }
    for f in 0..w.firms.len() {
        if (f as i32 + day).rem_euclid(DAYS_PER_WEEK as i32) != 0 || !w.firms[f].open || w.firms[f].is_agency() || w.public.fund_firms.iter().any(|(_, x)| x.ix() == f) { continue; }
        for &b in &works { weigh(w, Owner::Firm(FirmId(f as u32)), b, &parts); }
    }
}

/// Reckon each work's worth to everyone it reaches together (households' own worth, summed). Walks households
/// once for each work: weekly.
fn reckon_worth(w: &mut World, works: &[BuildingId]) {
    let day = w.day();
    let mut out = Vec::with_capacity(works.len());
    for &b in works {
        let mut total = 0.0;
        for h in 0..w.households.len() {
            if w.households[h].members.is_empty() { continue; }
            total += own_worth(w, HouseholdId(h as u32), b);
        }
        out.push((b, total, day));
    }
    w.public.worth = out;
}

/// How far one bound to their neighbours pays their part when they see nobody else paying (the rest of their part
/// they pay as they see the work's upkeep met by others).
const DUTY_ALONE: f32 = 0.3;

/// One payer weighs what to pay toward one work (see the module comment).
fn weigh(w: &mut World, by: Owner, b: BuildingId, parts: &[(BuildingId, f32)]) {
    if w.buildings[b.ix()].owner == by { return; }
    let upkeep = crate::housing::upkeep_cost(w, b).coins;
    if upkeep <= 0.0 { return; }
    let others: f32 = w.public.subscriptions.iter().filter(|s| s.building == b && s.by != by).map(|s| s.per_day).sum::<f32>() + parts.iter().find(|(x, _)| *x == b).map(|(_, v)| *v).unwrap_or(0.0);
    let lacking = (upkeep - others).max(0.0);
    let (worth, dear, means, duty) = match by {
        Owner::Household(h) => {
            let (dear, _) = weights(w, h);
            let income: f32 = w.adults_of(h).iter().map(|p| w.persons[p.ix()].income.avg).sum();
            let own = own_worth(w, h, b);
            let worth = own + for_others(w, h, b, own);
            // Their part, as they see it: the upkeep shared as the work's good is shared, paid as far as they
            // feel bound to their neighbours, and more readily the more they see others paying - if the work is
            // worth to the town what it costs (to them, their part is worth what their coin weighs).
            let total = w.public.worth.iter().find(|(x, _, _)| *x == b).map(|(_, v, _)| *v).unwrap_or(0.0);
            let part = if total > 0.0 { upkeep * own / total } else { 0.0 };
            let bound = w.head_of(h).map(|p| w.persons[p.ix()].prefs[Pref::Community]).unwrap_or(0.0);
            let seen = ((upkeep - lacking) / upkeep).clamp(0.0, 1.0);
            let duty = if part > 0.0 && worth >= part * dear { part * bound * (DUTY_ALONE + (1.0 - DUTY_ALONE) * seen) } else { 0.0 };
            (worth, dear, income.max(0.0), duty)
        }
        Owner::Firm(f) => (firm_worth(w, f, b), 1.0, w.firms[f.ix()].avg_profit.max(0.0) + 0.02 * w.firms[f.ix()].cash, 0.0),
        _ => return,
    };
    // What one more coin buys them: the work's worth to them over all it costs to keep.
    let per_coin = worth / upkeep;
    let reckoned = if per_coin > dear { means * 0.25 * (1.0 - dear / per_coin) } else { 0.0 };
    let pay = reckoned.max(duty).min(lacking).min(means * 0.25);
    subscribe(w, by, b, pay);
}
