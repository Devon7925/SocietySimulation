//! Building and keeping up: sites going up, repairs, the nightly wear, and who decides to build what.
//!
//! A site is worked morning by morning: its materials come first from what its payer has in stock, then are
//! bought (`economy::procure`); its builder-hours are posted as gigs in the type's builder craft
//! (`economy::post_gig`), paid by whoever pays for it as they are worked, and read back the next morning
//! (`economy::gig_worked`). Repairs go the same way. Whoever builds does so because, by their own reckoning, it
//! pays: a household for a roof of its own, anyone with coin to let what it puts up (`would_build`). Several
//! units on one parcel, and more storeys, pay where land is dear - because the land is then a large part of the
//! cost - not because anything here says so.
use super::value::{self, shelter_worth};
use super::*;
use crate::codex::BuildingClass;
use crate::law;
use crate::statute::{Act, Action};

/// Hours in one gig (a working day's stint).
const GIG_SLOTS: u8 = 32;
/// Gigs a site or a repair posts in a day at most (a crew).
const CREW: usize = 6;
/// The fewest hours a gig is posted for.
const MIN_STINT: f32 = 1.0;

/// The coin an hour of the builder's craft is going for: the median wage in that craft, or the town's.
fn builder_wage(w: &World, skill: SkillId) -> f32 {
    let s = w.stats.wage.get(skill.ix()).copied().unwrap_or(0.0);
    (if s > 0.0 { s } else { w.stats.median_wage.max(w.codex.base_wage) }) * 1.05
}

/// What a unit of a material is reckoned to cost: what it lately sold for, or its base price - or, where nobody in
/// town sells it, what the traders ask for it.
fn material_price(w: &World, g: GoodId) -> f32 {
    let p = crate::economy::market_price(w, g);
    let p = if p > 0.0 { p } else { w.codex.goods.get(g.ix()).map(|x| x.base_price).unwrap_or(0.0) };
    let none_here = w.econ.sellers.get(g.ix()).is_none_or(|v| v.is_empty());
    if none_here { p.max(crate::economy::trade::import_ask(w, g).unwrap_or(0.0)) } else { p }
}

/// See `housing::build`.
pub(super) fn build(w: &mut World, owner: Owner, payer: Owner, parcel: ParcelId, kind: BuildingTypeId, storeys: u8, name: &str) -> Result<(), String> {
    let Some(pc) = w.get_parcel(parcel) else { return Err("there is no such parcel".into()) };
    let Some(t) = w.codex.buildings.get(kind.ix()) else { return Err("there is no such kind of building".into()) };
    if pc.owner != owner { return Err("that land is not theirs to build on".into()); }
    if pc.building.is_some() || w.housing.sites.iter().any(|s| s.parcel == parcel) { return Err("that parcel is already built on".into()); }
    if !w.codex.building_known(kind) { return Err(format!("nobody here yet knows how to build a {}", t.name)); }
    if storeys > storey_limit(w, kind) { return Err(format!("nobody here can raise a {} of {} storeys", t.name, storeys)); }
    if pc.rect.w < t.min_size.0 as i32 || pc.rect.h < t.min_size.1 as i32 { return Err(format!("the parcel is too small for a {}", t.name)); }
    let floor = pc.rect.area() as f32 * storeys.max(1) as f32;
    let units = if UnitKind::of_class(t.class).is_some() { ((t.units_per_10 * floor / 10.0).round() as u32).max(1) } else { 0 };
    let tname = t.name.clone();
    if let Err((sid, _)) = crate::law::may_build(w, parcel, kind, storeys.max(1), units) {
        return Err(match w.statute(sid) { Some(s) => format!("\"{}\" does not allow a {} there", s.title, tname), None => format!("the zoning does not allow a {} there", tname) });
    }
    if let Some(p) = w.answerable(owner) {
        let mut act = Act::new(Action::Build, w.street_of(w.parcels[parcel.ix()].jur), w.codex.build_cost(kind) * floor / 10.0).building_type(kind).parcel(parcel);
        act.units_owned = units_owned(w, owner) + units;
        if !law::attempt(w, p, &act).proceeds() { return Err(format!("the law forbids them to build a {tname} there")); }
    }
    let cost = build_cost(w, kind, floor);
    let day = w.day();
    let payer = if payer == Owner::None { owner } else { payer };
    w.housing.sites.push(Site { parcel, kind, storeys: storeys.max(1), name: name.to_string(), owner, hours_left: cost.hours, materials_left: cost.materials, started: day, payer, hours_total: cost.hours, premium: 0.0, hands: false, worked: day });
    Ok(())
}

/// Materials for a site or a repair: first from the payer's own stock, then bought with what the purse holds over
/// `keep`. Returns the share of `want` (all goods together, by value) that was had.
fn get_materials(w: &mut World, payer: Owner, want: &mut [(GoodId, f32)], keep: f32) -> f32 {
    let (mut had, mut total) = (0.0f32, 0.0f32);
    for (g, q) in want.iter_mut() {
        if *q <= 1e-4 { continue; }
        let price = material_price(w, *g).max(1e-3);
        total += *q * price;
        let from_stock = match payer {
            Owner::Household(h) => crate::economy::take_stock(w, h, *g, *q),
            Owner::Firm(f) => crate::economy::take_firm_stock(w, f, *g, *q),
            _ => 0.0,
        };
        *q -= from_stock;
        had += from_stock * price;
        if *q > 1e-4 {
            let afford = ((w.purse(payer) - keep).max(0.0) / price).min(*q);
            if afford > 1e-4 {
                let (got, _) = crate::economy::procure(w, payer, *g, afford, price * 2.0, None);
                *q -= got.max(0.0).min(*q);
                had += got.max(0.0) * price;
            }
        }
    }
    if total <= 0.0 { 1.0 } else { (had / total).clamp(0.0, 1.0) }
}

/// Post gigs for up to `hours` builder-hours at a place, as far as the payer can pay for them. Returns the jobs.
fn post_hours(w: &mut World, payer: Owner, place: PlaceId, parcel: ParcelId, building: Option<BuildingId>, skill: SkillId, hours: f32, premium: f32) -> Vec<Job> {
    let day = w.day();
    let wage = builder_wage(w, skill) * (1.0 + premium.max(0.0));
    let per = GIG_SLOTS as f32 / SLOTS_PER_HOUR as f32;
    let from = (w.work_hours().0 * SLOTS_PER_HOUR as f32).round() as u8;
    let mut out = Vec::new();
    let mut left = hours;
    let mut purse = w.purse(payer);
    while left > 0.05 && out.len() < CREW {
        // (The last of a site's hours is still a stint worth walking to: an hour at least, paid as such - a
        // quarter-hour's pay is no one's errand, and the site would stand a few minutes short of done for ever. Not
        // so a repair, which is let by the wear it makes good, a little at a time.)
        let h = if building.is_none() { left.min(per).max(MIN_STINT.min(per)) } else { left.min(per) };
        let pay = h * wage;
        if purse < pay { break; }
        purse -= pay;
        let slots = ((h * SLOTS_PER_HOUR as f32).ceil() as u8).max(1);
        let gig = crate::economy::post_gig(w, payer, place, skill, day, from, slots, pay);
        out.push(Job { gig, parcel, building, hours: h, day });
        left -= h;
    }
    out
}

/// Morning: yesterday's gigs are read back (hours put into sites and repairs); sites buy what they lack, post
/// gigs for today, and stand up when nothing is wanting; owners who find it worth their while commission repairs.
pub(super) fn morning(w: &mut World) {
    let day = w.day();
    // What was worked.
    let jobs = std::mem::take(&mut w.housing.jobs);
    let mut keep = Vec::new();
    // Each site's hours offered yesterday and worked (bounded by the sites, a handful); and each repair's.
    let mut offered: Vec<(ParcelId, f32, f32)> = Vec::new();
    let mut mended: Vec<(BuildingId, f32, f32)> = Vec::new();
    for j in jobs {
        if j.day >= day { keep.push(j); continue; }
        let worked = crate::economy::gig_worked(w, j.gig).map(|s| s as f32 / SLOTS_PER_HOUR as f32).unwrap_or(0.0).min(j.hours);
        if j.building.is_none() && j.day + 1 == day {
            match offered.iter_mut().find(|o| o.0 == j.parcel) { Some(o) => { o.1 += j.hours; o.2 += worked; } None => offered.push((j.parcel, j.hours, worked)) }
        }
        if let (Some(b), true) = (j.building, j.day + 1 == day) {
            match mended.iter_mut().find(|o| o.0 == b) { Some(o) => { o.1 += j.hours; o.2 += worked; } None => mended.push((b, j.hours, worked)) }
        }
        if worked <= 0.0 { continue; }
        match j.building {
            Some(b) => {
                let up = upkeep_cost(w, b);
                let per_hour = if up.hours > 0.0 { daily_wear(w, b) / up.hours } else { 0.0 };
                repair(w, b, worked * per_hour);
            }
            None => if let Some(s) = w.housing.sites.iter_mut().find(|s| s.parcel == j.parcel) { s.hours_left = (s.hours_left - worked).max(0.0); },
        }
    }
    w.housing.jobs = keep;
    // A site whose hours went mostly begging offers more for them (a tenth of the going rate more, a morning at a
    // time, so long as the payer can stand it); one whose hours are taken up eases back. What it comes to is what
    // draws builders off other work, learners to the craft, and hands from elsewhere.
    for (parcel, hours, worked) in offered {
        if let Some(s) = w.housing.sites.iter_mut().find(|s| s.parcel == parcel) {
            if worked < 0.5 * hours { s.premium = (s.premium + 0.1).min(3.0); } else if worked >= 0.9 * hours { s.premium *= 0.9; }
        }
    }
    // So too an owner whose repairs went begging (whether it goes on paying that much is its own reckoning, in
    // `repairs`, against what the building is worth to it).
    for (b, hours, worked) in mended {
        let rp = &mut w.housing.repair_premium;
        let k = match rp.iter().position(|x| x.0 == b) { Some(k) => k, None => { rp.push((b, 0.0)); rp.len() - 1 } };
        if worked < 0.5 * hours { rp[k].1 = (rp[k].1 + 0.1).min(3.0); } else if worked >= 0.9 * hours { rp[k].1 *= 0.9; }
    }
    w.housing.repair_premium.retain(|(b, p)| *p > 0.01 && w.buildings.get(b.ix()).is_some_and(|x| x.standing));
    // Sites.
    let mut i = 0;
    while i < w.housing.sites.len() {
        let s = w.housing.sites[i].clone();
        // The land may have changed hands or been built on by other means; those raising it may be gone.
        let gone = match s.owner { Owner::Household(h) if s.hands => w.households[h.ix()].members.is_empty() || day - s.worked > 2 * DAYS_PER_WEEK as i32, o => w.parcels[s.parcel.ix()].owner != o };
        if gone || w.parcels[s.parcel.ix()].building.is_some() { w.housing.sites.remove(i); continue; }
        let mut mats = s.materials_left.clone();
        get_materials(w, s.payer, &mut mats, if s.hands { hands_keep(w, s.payer) } else { 0.0 });
        mats.retain(|(_, q)| *q > 1e-3);
        w.housing.sites[i].materials_left = mats.clone();
        if s.hours_left <= 0.05 && mats.is_empty() {
            w.housing.sites.remove(i);
            finish(w, &s);
            continue;
        }
        if s.hours_left > 0.05 && !s.hands && !w.housing.jobs.iter().any(|j| j.parcel == s.parcel && j.building.is_none() && j.day == day) {
            let place = w.street_of(w.parcels[s.parcel.ix()].jur);
            let skill = w.codex.building(s.kind).builder;
            let new = post_hours(w, s.payer, place, s.parcel, None, skill, s.hours_left, s.premium);
            w.housing.jobs.extend(new);
        }
        i += 1;
    }
    repairs(w);
}

/// A site has everything it wanted: the building stands.
fn finish(w: &mut World, s: &Site) {
    let Some(b) = w.add_building(s.kind, s.parcel, &s.name, s.storeys) else { return };
    w.housing.tally.built += 1;
    if s.hands {
        // Raised by a household's own hands, on its own ground or ground it may use: theirs to live in, half done.
        w.set_building_owner(b, s.owner);
        for u in w.buildings[b.ix()].units.clone() { w.units[u.ix()].tenure = Tenure::Held; }
        w.buildings[b.ix()].condition = HANDS_RAISE;
        w.housing.for_sale.retain(|x| *x != s.parcel);
        if let (Owner::Household(h), Some(&u)) = (s.owner, w.buildings[b.ix()].units.first()) {
            if matches!(w.households[h.ix()].housing, Housing::Rough | Housing::Nightly { .. }) { super::seek::take(w, h, HomeOption::Own { unit: u }); }
        }
    }
    tenancy::sync_book(w);
    tenancy::anchor_building(w, b);
    crate::public::rebuild_reach(w);
    let who = w.owner_name(s.owner);
    let t = w.codex.building(s.kind).name.clone();
    let n = w.buildings[b.ix()].units.len();
    w.chronicle("land", format!("{who} finished {} ({t}, {} storey{}, {n} unit{}).", s.name, s.storeys, if s.storeys == 1 { "" } else { "s" }, if n == 1 { "" } else { "s" }));
}

/// Owners weigh repairing what they hold: one that has worn below four fifths is restored, as far as the owner can
/// pay without hardship, if the repair costs them less than as much building would new - what it puts back is that
/// much more of its life, which they would otherwise lose and have to raise again. Public buildings are kept up by
/// agencies and subscriptions (`public`). Walks buildings once.
fn repairs(w: &mut World) {
    let day = w.day();
    for b in 0..w.buildings.len() {
        let bd = &w.buildings[b];
        if !bd.standing || bd.condition >= 0.8 || matches!(bd.owner, Owner::State(_) | Owner::None) { continue; }
        let bid = BuildingId(b as u32);
        if w.housing.jobs.iter().any(|j| j.building == Some(bid)) { continue; }
        let owner = bd.owner;
        let wear = daily_wear(w, bid);
        if wear <= 0.0 { continue; }
        let up = upkeep_cost(w, bid);
        let lost = 1.0 - w.buildings[b].condition;
        let days = lost / wear;
        // (What it has come to offer builders over the going rate, the hours dearer by as much.)
        let premium = w.housing.repair_premium.iter().find(|x| x.0 == bid).map(|x| x.1).unwrap_or(0.0);
        let per_day = up.coins + premium * up.hours * builder_wage(w, up.skill);
        // What it is worth to them: the life it puts back, at what as much building costs new.
        let new = build_cost(w, w.buildings[b].kind, w.buildings[b].rect.area() as f32 * w.buildings[b].storeys as f32).coins;
        let dear = match owner { Owner::Household(h) => value::dearness(w, h), _ => 1.0 };
        if per_day * days * dear > new * lost { continue; }
        // As much of it as they can pay for with half as much again to spare (a day's wear made good at the least).
        let days = days.min(w.purse(owner) / (1.5 * per_day).max(1e-6));
        if days < 1.0 { continue; }
        let mut mats: Vec<(GoodId, f32)> = up.materials.iter().map(|(g, q)| (*g, q * days)).collect();
        let had = get_materials(w, owner, &mut mats, 0.0);
        let hours = up.hours * days * had.max(if up.materials.is_empty() { 1.0 } else { 0.0 });
        if hours <= 0.0 { continue; }
        let (place, parcel) = (w.buildings[b].place, w.buildings[b].parcel);
        let new = post_hours(w, owner, place, parcel, Some(bid), up.skill, hours, premium);
        w.housing.jobs.extend(new);
        let _ = day;
    }
}

/// See `housing::commission_upkeep`.
pub(super) fn commission(w: &mut World, payer: Owner, building: BuildingId, max_coins: f32) -> f32 {
    let Some(b) = w.get_building(building) else { return 0.0 };
    if !b.standing || b.condition >= 0.999 || max_coins <= 0.0 { return 0.0; }
    let day = w.day();
    if w.housing.jobs.iter().any(|j| j.building == Some(building) && j.day == day) { return 0.0; }
    let wear = daily_wear(w, building);
    if wear <= 0.0 { return 0.0; }
    let up = upkeep_cost(w, building);
    let days = ((1.0 - w.buildings[building.ix()].condition) / wear).min(max_coins / up.coins.max(1e-3));
    if days <= 0.0 { return 0.0; }
    let before = w.purse(payer);
    let mut mats: Vec<(GoodId, f32)> = up.materials.iter().map(|(g, q)| (*g, q * days)).collect();
    let had = get_materials(w, payer, &mut mats, 0.0);
    let spent = (before - w.purse(payer)).max(0.0);
    let hours = up.hours * days * if up.materials.is_empty() { 1.0 } else { had };
    let (place, parcel) = (w.buildings[building.ix()].place, w.buildings[building.ix()].parcel);
    let new = post_hours(w, payer, place, parcel, Some(building), up.skill, hours, 0.0);
    let wage = builder_wage(w, up.skill);
    let posted: f32 = new.iter().map(|j| j.hours * wage).sum();
    w.housing.jobs.extend(new);
    spent + posted
}

/// The share of a dwelling's builder-hours and stuff a household raising it with its own hands puts in before it
/// moves in: plain work, not the builder's craft (`life::tend`), so it stands at that condition, rough, and the
/// rest is mended in as it is lived in (`hands`).
pub const HANDS_RAISE: f32 = 0.5;
/// A household mends a home of its own with its own hands once it has worn below this.
const HANDS_MEND: f32 = 0.85;

/// What a household raising its own roof keeps back from buying its stuff: its cushion (`decide::cushion`).
fn hands_keep(w: &World, o: Owner) -> f32 { match o { Owner::Household(h) => crate::decide::cushion(w, &w.households[h.ix()]), _ => f32::MAX } }

/// A household without a lasting roof, with none going up, sets about raising one with its own hands: the
/// plainest dwelling for one household the town knows how to build (the least work a tile), on a plot near where
/// its members work (else its head is), little bigger than it needs, that it may build on - its own bare ground, the commons
/// (ground nobody holds and the town's bare ground), or another's idle plot by their leave (`decide::grants_leave`)
/// - or, none being near, on the waste at the town's edge, laid out as the town lays out new land
/// (`worldgen::subdivide`); as the zoning and the law allow. No coin need pass: its members put in `HANDS_RAISE`
/// of the builder-hours and the stuff, gathered or made (`life::tend`). Walks the parcels once.
pub(super) fn raise(w: &mut World, h: HouseholdId) {
    let me = Owner::Household(h);
    if w.housing.sites.iter().any(|s| s.owner == me) { return; }
    let Some(head) = w.head_of(h) else { return };
    // Near where its members work, else where its head is.
    let work = w.households[h.ix()].members.iter().flat_map(|m| w.persons[m.ix()].jobs.iter()).find_map(|e| w.firms.get(e.firm.ix()).and_then(|f| f.sites.first()).map(|b| w.buildings[b.ix()].place));
    let at = w.places[work.unwrap_or(w.persons[head.ix()].loc).ix()].pos;
    let plain = w.codex.buildings.iter().filter(|t| t.class == BuildingClass::Dwelling && t.units_per_10 <= 1.0 && w.codex.building_known(t.id));
    let Some(kind) = plain.min_by(|a, b| w.codex.build_cost(a.id).total_cmp(&w.codex.build_cost(b.id))).map(|t| t.id) else { return };
    let t = w.codex.building(kind);
    let (lo, hi) = ((t.min_size.0 as i32, t.min_size.1 as i32), (t.max_size.0 as i32, t.max_size.1 as i32));
    let least = (lo.0 * lo.1) as f32;
    // A plot at the edge is reckoned a good walk off.
    let mut best: Option<(f32, ParcelId)> = None;
    for pc in &w.parcels {
        let (rw, rh, area) = (pc.rect.w, pc.rect.h, pc.rect.area() as f32);
        if pc.building.is_some() || rw < lo.0 || rh < lo.1 || rw > hi.0 || rh > hi.1 || area > 2.25 * least || (t.units_per_10 * area / 10.0).round() > 1.0 { continue; }
        if w.housing.sites.iter().any(|s| s.parcel == pc.id) || crate::law::may_build(w, pc.id, kind, 1, 1).is_err() { continue; }
        if !match pc.owner { Owner::None | Owner::State(_) => true, o => o == me || crate::decide::grants_leave(w, w.answerable(o), head) } { continue; }
        // The least work, near at hand; ground that yields something is left for those who work it.
        let d = ((pc.door.0 - at.0).abs() + (pc.door.1 - at.1).abs()) as f32;
        let score = area * (1.0 + d / 40.0) * if pc.resources.is_empty() { 1.0 } else { 1.5 };
        if best.is_none_or(|b| score < b.0) { best = Some((score, pc.id)); }
    }
    let parcel = match best {
        Some((score, p)) if score <= 2.0 * least => p,
        _ => {
            let Some(p) = crate::worldgen::subdivide(w, at, lo) else { return };
            law::rezone(w, Some(&[p]));
            if crate::law::may_build(w, p, kind, 1, 1).is_err() { return; }
            p
        }
    };
    let cost = build_cost(w, kind, w.parcels[parcel.ix()].rect.area() as f32);
    let mut act = Act::new(Action::Build, w.street_of(w.parcels[parcel.ix()].jur), cost.coins).building_type(kind).parcel(parcel);
    act.units_owned = units_owned(w, me) + 1;
    if !law::attempt(w, head, &act).proceeds() { return; }
    let name = format!("the {} {}", w.households[h.ix()].name, w.codex.building(kind).name);
    let hours = cost.hours * HANDS_RAISE;
    let materials = cost.materials.iter().map(|(g, q)| (*g, q * HANDS_RAISE)).collect();
    let day = w.day();
    w.housing.sites.push(Site { parcel, kind, storeys: 1, name, owner: me, hours_left: hours, materials_left: materials, started: day, payer: me, hours_total: hours, premium: 0.0, hands: true, worked: day });
}

/// The work a household has in hand on its own roof, for its members to put their hands to (`life::tend`).
pub struct Works {
    /// The plot going up or the home being mended, and where one stands to work it.
    pub parcel: ParcelId,
    pub place: PlaceId,
    /// Builder-hours still wanted, and the stuff still wanted beyond what the house holds.
    pub hours: f32,
    pub wants: Vec<(GoodId, f32)>,
    /// What an hour of it is worth to them in coin, and its stuff as a multiple of what that costs (`decide::roof_work`).
    pub hour: f32,
    pub stuff: f32,
}

/// What a household has in hand: its dwelling going up by its own hands, else a home of its own it lives in, worn,
/// with no builders hired to it, to mend.
pub fn works_for(w: &World, h: HouseholdId) -> Option<Works> {
    let hh = w.households.get(h.ix())?;
    let me = Owner::Household(h);
    let short = |m: &[(GoodId, f32)], k: f32| m.iter().map(|(g, q)| (*g, q * k - hh.has(*g))).filter(|x| x.1 > 1e-3).collect();
    if let Some(s) = w.housing.sites.iter().find(|s| s.hands && s.owner == me) {
        let t = w.codex.building(s.kind);
        let cost = build_cost(w, s.kind, w.parcels[s.parcel.ix()].rect.area() as f32);
        let plain = w.codex.building(w.codex.landmarks.house).quality.max(0.05);
        let gain = (shelter_worth(w, h) * t.quality / plain - super::seek::current_worth(w, h).max(0.0)) * value::horizon_days(w, h);
        let k = crate::decide::roof_work(gain, cost.coins * HANDS_RAISE);
        return Some(Works { parcel: s.parcel, place: w.street_of(w.parcels[s.parcel.ix()].jur), hours: s.hours_left, wants: short(&s.materials_left, 1.0), hour: k * builder_wage(w, t.builder), stuff: k });
    }
    let Housing::Unit { unit } = hh.housing else { return None };
    let b = w.units[unit.ix()].building;
    let bd = &w.buildings[b.ix()];
    if bd.owner != me || bd.condition >= HANDS_MEND || w.housing.jobs.iter().any(|j| j.building == Some(b)) { return None; }
    let (up, wear) = (upkeep_cost(w, b), daily_wear(w, b));
    if wear <= 0.0 || up.hours <= 0.0 { return None; }
    let days = (1.0 - bd.condition) / wear;
    let k = crate::decide::roof_work(0.0, 1.0);
    Some(Works { parcel: bd.parcel, place: bd.place, hours: up.hours * days, wants: short(&up.materials, days), hour: k * builder_wage(w, up.skill), stuff: k })
}

/// Hours of a household member's own work (at their pace, in the craft) go into what the household has in hand on
/// `parcel`: its dwelling going up, or its home, mended as far as the stuff the house holds for it goes.
pub fn hands(w: &mut World, h: HouseholdId, parcel: ParcelId, hours: f32) {
    let me = Owner::Household(h);
    let day = w.day();
    if let Some(s) = w.housing.sites.iter_mut().find(|s| s.hands && s.owner == me && s.parcel == parcel) { s.hours_left = (s.hours_left - hours).max(0.0); s.worked = day; return; }
    let Some(b) = w.parcels[parcel.ix()].building.filter(|b| w.buildings[b.ix()].owner == me) else { return };
    let (up, wear) = (upkeep_cost(w, b), daily_wear(w, b));
    if up.hours <= 0.0 { return; }
    let days = hours / up.hours;
    let had = up.materials.iter().map(|(g, q)| w.households[h.ix()].has(*g) / (q * days).max(1e-6)).fold(1.0f32, f32::min).clamp(0.0, 1.0);
    for (g, q) in &up.materials { crate::economy::take_stock(w, h, *g, q * days * had); }
    repair(w, b, days * wear * had);
}

/// Night: every standing building wears; its value follows its condition; what has worn to nothing falls.
pub(super) fn wear(w: &mut World) {
    for b in 0..w.buildings.len() {
        if !w.buildings[b].standing { continue; }
        let bid = BuildingId(b as u32);
        let wear = daily_wear(w, bid);
        let full = build_cost(w, w.buildings[b].kind, w.buildings[b].rect.area() as f32 * w.buildings[b].storeys as f32).coins;
        let bd = &mut w.buildings[b];
        bd.condition = (bd.condition - wear).max(0.0);
        bd.value = full * bd.condition;
        if bd.condition <= 0.0 { fall(w, bid); }
    }
}

/// A plan to build: on this parcel (bought first at `land` coins if not yet the builder's), this type, so many
/// storeys; what it would cost all told and earn a day, and the yield a year that comes to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub parcel: ParcelId,
    pub kind: BuildingTypeId,
    pub storeys: u8,
    pub units: u32,
    pub land: f32,
    pub cost: f32,
    pub per_day: f32,
    pub yield_year: f32,
}

/// What a unit of a building type would let for at a parcel, as a would-be builder reckons it from what units it
/// knows of nearby let for (a sample of a few dozen units within a walk, by quality), and how many of those stand
/// empty. (rent a day for a unit of quality 1, share standing empty).
fn rents_near(w: &mut World, parcel: ParcelId, nightly: bool) -> Option<(f32, f32)> {
    let pos = w.parcels[parcel.ix()].door;
    let (mut sum, mut n, mut empty) = (0.0f32, 0u32, 0u32);
    if w.units.is_empty() { return None; }
    for _ in 0..40 {
        let u = w.rng.index(w.units.len());
        let unit = &w.units[u];
        let b = &w.buildings[unit.building.ix()];
        if !b.standing || unit.quality <= 0.0 { continue; }
        let kind_ok = if nightly { unit.kind == UnitKind::Room } else { unit.kind == UnitKind::Dwelling };
        if !kind_ok { continue; }
        let p = w.places[b.place.ix()].pos;
        if (p.0 - pos.0).abs() + (p.1 - pos.1).abs() > 60 { continue; }
        let (rent, vacant) = match unit.tenure {
            Tenure::Lease { rent, .. } => (rent, false),
            Tenure::Vacant => (unit.ask, true),
            Tenure::Nightly => (unit.ask, !w.housing.rooms_taken.iter().any(|(r, _)| r.ix() == u)),
            Tenure::Held => continue,
        };
        if rent <= 0.0 { continue; }
        sum += rent / unit.quality;
        n += 1;
        if vacant { empty += 1; }
    }
    if n < 3 { return None; }
    Some((sum / n as f32, empty as f32 / n as f32))
}

/// Would this owner find it worth building, and what? It looks at parcels it holds that stand empty and one or two
/// on sale, at each kind of dwelling and lodging the town knows and the zoning allows, at each height it can raise,
/// and reckons what each would earn against what it would cost (land, materials, builder-hours). The best plan,
/// if any pays better than the owner's own rate of return. A household with no roof of its own also counts what
/// living in it would be worth to it.
pub fn would_build(w: &mut World, owner: Owner) -> Option<Plan> {
    let holdings = w.holdings_of(owner)?.parcels.clone();
    let mut parcels: Vec<(ParcelId, f32)> = holdings.into_iter().filter(|p| w.parcels[p.ix()].building.is_none() && !w.housing.sites.iter().any(|s| s.parcel == *p)).take(3).map(|p| (p, 0.0)).collect();
    for _ in 0..2 {
        if w.housing.for_sale.is_empty() { break; }
        let p = w.housing.for_sale[w.rng.index(w.housing.for_sale.len())];
        if w.parcels[p.ix()].building.is_none() && w.parcels[p.ix()].owner != owner && !parcels.iter().any(|(x, _)| *x == p) {
            if let Some(a) = w.parcels[p.ix()].ext.ask { parcels.push((p, a)); }
        }
    }
    if parcels.is_empty() { return None; }
    let rate = tenancy::owner_rate(w, owner);
    let lives_here = match owner { Owner::Household(h) => !matches!(w.households[h.ix()].housing, Housing::Unit { unit } if w.unit_owner(unit) == owner), _ => false };
    let here = match owner { Owner::Household(h) => super::seek::current_worth(w, h), _ => 0.0 };
    let mut best: Option<Plan> = None;
    let types: Vec<BuildingTypeId> = w.codex.buildings.iter().filter(|t| matches!(t.class, BuildingClass::Dwelling | BuildingClass::Lodging) && w.codex.building_known(t.id)).map(|t| t.id).collect();
    for (p, land) in parcels {
        let near = rents_near(w, p, false);
        let near_rooms = rents_near(w, p, true);
        let rect = w.parcels[p.ix()].rect;
        let amenity = w.parcels[p.ix()].building.map(|b| crate::public::effect_at(w, w.buildings[b.ix()].place, crate::public::PlaceEffect::Amenity)).unwrap_or(1.0);
        for &k in &types {
            let t = w.codex.building(k).clone();
            if rect.w < t.min_size.0 as i32 || rect.h < t.min_size.1 as i32 { continue; }
            let Some((rent_q, empty)) = (if t.class == BuildingClass::Lodging { near_rooms } else { near }) else { continue };
            for storeys in 1..=storey_limit(w, k) {
                let floor = rect.area() as f32 * storeys as f32;
                let units = ((t.units_per_10 * floor / 10.0).round() as u32).max(1);
                if crate::law::may_build(w, p, k, storeys, units).is_err() { continue; }
                let cost = build_cost(w, k, floor).coins;
                let occupancy = (1.0 - empty).clamp(0.2, 1.0);
                let mut per_day = rent_q * t.quality.max(0.05) * amenity * units as f32 * occupancy - cost * t.upkeep / DAYS_PER_YEAR as f32;
                if lives_here && t.class == BuildingClass::Dwelling {
                    if let Owner::Household(h) = owner {
                        // One unit is their own home: worth to them what a roof of that quality is, not its rent.
                        let plain = w.codex.building(w.codex.landmarks.house).quality.max(0.05);
                        let mine = shelter_worth(w, h) * t.quality.max(0.05) / plain * amenity;
                        // Against what they have now: a roof of their own is worth what it is to live in, less what
                        // their present way of being housed already gives them.
                        per_day += mine - rent_q * t.quality.max(0.05) * amenity * occupancy - here.max(0.0);
                    }
                }
                let total = cost + land;
                if total <= 0.0 || per_day <= 0.0 { continue; }
                let yield_year = per_day * DAYS_PER_YEAR as f32 / total;
                if yield_year > rate && best.is_none_or(|b| yield_year > b.yield_year) {
                    best = Some(Plan { parcel: p, kind: k, storeys, units, land, cost, per_day, yield_year });
                }
            }
        }
    }
    best
}

/// Morning: a few would-be builders weigh building (a handful drawn each day from those with the coin for it, and
/// every household with no roof of its own that owns empty land); those who find it pays buy the land if they
/// must and open a site. Bounded by the draws.
pub(super) fn develop(w: &mut World) {
    if w.households.is_empty() { return; }
    let mut cands: Vec<Owner> = Vec::new();
    for _ in 0..4 {
        let h = HouseholdId(w.rng.index(w.households.len()) as u32);
        if !w.households[h.ix()].members.is_empty() { cands.push(Owner::Household(h)); }
    }
    if !w.firms.is_empty() {
        let f = FirmId(w.rng.index(w.firms.len()) as u32);
        if w.firms[f.ix()].open && !w.firms[f.ix()].is_agency() { cands.push(Owner::Firm(f)); }
    }
    let mut seen: Vec<Owner> = Vec::new();
    cands.retain(|o| if seen.contains(o) { false } else { seen.push(*o); true });
    for o in cands {
        // Building is for those who could pay for a good part of it.
        let purse = w.purse(o);
        if purse < w.day_wage() * 20.0 { continue; }
        let Some(plan) = would_build(w, o) else { continue };
        // The whole of it must be to hand, or lent on the building to be.
        if purse < plan.land + plan.cost && crate::economy::loan_offer(w, o, plan.land + plan.cost - purse, None).is_none() { continue; }
        if plan.land > 0.0 {
            if let Some(p) = w.answerable(o) {
                let mut act = Act::new(Action::OwnProperty, w.street_of(w.parcels[plan.parcel.ix()].jur), plan.land).parcel(plan.parcel);
                act.units_owned = units_owned(w, o) + plan.units;
                if !law::attempt(w, p, &act).proceeds() { continue; }
            }
            if !convey(w, plan.parcel, o, plan.land) { continue; }
            w.housing.tally.sales += 1;
        }
        let name = match o { Owner::Household(h) => format!("the {} house", w.households[h.ix()].name), _ => format!("{}'s {}", w.owner_name(o), w.codex.building(plan.kind).name) };
        let _ = build(w, o, o, plan.parcel, plan.kind, plan.storeys, &name);
    }
}
