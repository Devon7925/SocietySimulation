//! Making things: hours of work become batches of a recipe when a stint ends, drawing inputs, the land and the
//! wear of tools; and at night stocks perish, durables wear, and the land comes back.
use super::book::*;
use crate::codex::{Capability, GoodClass};
use crate::public::PlaceEffect;
use crate::types::*;

/// The most hours a line carries over toward an unfinished batch: a full day of its stations. (A line short of
/// inputs does not bank its hands' idle hours for ever.)
fn carry_cap(stations: u16) -> f32 { 10.0 * stations.max(1) as f32 }

/// Hours of a craft (already scaled by the worker's mastery and vigour) reach a firm: they go to the line at the
/// building the worker is in that uses the craft (any line that does, failing that), work off its overhead for
/// the day, and finish what batches they can. Returns units of principal output made.
pub fn credit(w: &mut World, firm: FirmId, skill: SkillId, hours: f32, at: Option<BuildingId>) -> f32 {
    if hours <= 0.0 || hours.is_nan() { return 0.0; }
    let Some(f) = w.firms.get(firm.ix()) else { return 0.0 };
    if !f.open || f.ext.suspended { return 0.0; }
    let common = w.codex.common;
    // The line: at this building and in this craft first; else any in this craft; else (common labour) any line.
    let pick = |pred: &dyn Fn(&Line) -> bool| f.lines.iter().position(|l| pred(l) && !f.ext.stopped.contains(&l.recipe));
    let uses = |l: &Line, s: SkillId| w.codex.recipe(l.recipe).labour.iter().any(|(k, _)| *k == s);
    let ix = pick(&|l| Some(l.site) == at && uses(l, skill))
        .or_else(|| pick(&|l| uses(l, skill)))
        .or_else(|| if skill == common { pick(&|_| true) } else { None });
    let Some(ix) = ix else { return 0.0 };
    let line = f.lines[ix];
    let r = w.codex.recipe(line.recipe).clone();
    if is_service(w, &r) { return 0.0; } // a venue's hands serve whoever comes; nothing is stocked
    let day = w.day();
    let works = w.codex.level(Capability::Works) as f32;
    let principal = r.labour[0].0;
    {
        let lb = w.firms[firm.ix()].ext.line(line.recipe, line.site);
        if lb.day != day {
            lb.day = day;
            lb.overhead_due = r.overhead_hours / (1.0 + 0.5 * works);
        }
        let mut h = hours;
        let o = h.min(lb.overhead_due);
        lb.overhead_due -= o;
        h -= o;
        let cap = carry_cap(line.stations);
        lb.hours = (lb.hours + h).min(cap);
        if skill == principal || principal == common { lb.craft_hours = (lb.craft_hours + h).min(cap); }
    }
    make(w, firm, ix)
}

/// Finish as many batches on a line as the hours put in, the inputs in stock, the land and the tools allow.
fn make(w: &mut World, firm: FirmId, ix: usize) -> f32 {
    let line = w.firms[firm.ix()].lines[ix];
    let r = w.codex.recipe(line.recipe).clone();
    let (all, craft) = batch_hours(&r);
    let lb = *w.firms[firm.ix()].ext.line(line.recipe, line.site);
    let mut batches = (lb.hours / all).min(lb.craft_hours / craft);
    if batches <= 1e-4 { return 0.0; }
    // Inputs in stock.
    let f = &w.firms[firm.ix()];
    for (g, q) in &r.inputs {
        let need = q * w.codex.thrift(r.id, *g);
        if need > 0.0 { batches = batches.min(f.has(*g) / need); }
    }
    // The land.
    let parcel = w.buildings[line.site.ix()].parcel;
    if let Some((res, per)) = r.site {
        if per > 0.0 { batches = batches.min(w.parcels[parcel.ix()].deposit(res) / per); }
    }
    if batches <= 1e-4 {
        // Nothing to work with: the hours are spent standing about (all but what is carried).
        return 0.0;
    }
    // Tools: a station without its set works at a third of the pace.
    let mut cover = 1.0f32;
    for (g, q) in &r.tools {
        let need = q * line.stations.max(1) as f32;
        if need > 0.0 { cover = cover.min(f.has(*g) / need); }
    }
    let pace = tool_pace(cover);
    let out_mult = out_mult(w, &r, parcel, w.buildings[line.site.ix()].place);
    // Draw down.
    for (g, q) in &r.inputs { super::take_firm_stock(w, firm, *g, batches * q * w.codex.thrift(r.id, *g)); }
    for (g, q) in &r.tools { super::take_firm_stock(w, firm, *g, batches * q * (all / crate::codex::gen::planner::STATION_HOURS) / w.codex.good(*g).life_days.max(1.0)); }
    if let Some((res, per)) = r.site {
        if let Some(d) = w.parcels[parcel.ix()].resources.iter_mut().find(|d| d.res == res) { d.amount = (d.amount - batches * per).max(0.0); }
        if !w.econ.drawn.contains(&parcel) { w.econ.drawn.push(parcel); }
    }
    {
        let lb = w.firms[firm.ix()].ext.line(line.recipe, line.site);
        lb.hours = (lb.hours - batches * all).max(0.0);
        lb.craft_hours = (lb.craft_hours - batches * craft).max(0.0);
    }
    let made_batches = batches * pace;
    {
        let day = w.day();
        let lb = w.firms[firm.ix()].ext.line(line.recipe, line.site);
        let i = day.rem_euclid(7) as usize;
        if lb.batch_day[i] != day { lb.batch_day[i] = day; lb.batches[i] = 0.0; }
        lb.batches[i] += made_batches;
    }
    let mut principal = 0.0;
    for (i, (g, q)) in r.outputs.iter().enumerate() {
        let n = made_batches * q * out_mult;
        super::give_firm_stock(w, firm, *g, n);
        if i == 0 { principal = n; }
        let f = &mut w.firms[firm.ix()];
        f.today.produced += n;
        if !f.price.iter().any(|(k, _)| k == g) { let p = super::market_price(w, *g).max(w.codex.good(*g).base_price); w.firms[firm.ix()].set_price(*g, p); }
        let f = &mut w.firms[firm.ix()];
        let posted = f.price_of(*g).unwrap_or(0.0);
        let b = f.ext.good(*g);
        b.made_today += n;
        if b.base <= 0.0 { b.base = posted; }
    }
    principal
}

/// A station without its set of tools works at a third of the pace; with part of a set, between.
pub fn tool_pace(cover: f32) -> f32 { 0.3 + 0.7 * cover.clamp(0.0, 1.0) }

/// What a batch yields as a multiple, today, worked at a place on a parcel: the season, what the town knows, and
/// for land-work what is done for the place and any blight on the ground.
fn out_mult(w: &World, r: &crate::codex::Recipe, parcel: ParcelId, place: PlaceId) -> f32 {
    let m = season_now(w, r) * w.codex.yield_now(r.id);
    match r.site { Some((res, _)) => m * crate::public::effect_at(w, place, PlaceEffect::Bounty) * crate::public::blight_at(w, parcel, res), None => m }
}

/// How much of a station's pace a person makes working a recipe for their own household with their own hands,
/// lacking the station and the premises a firm works it in; and the part of that they keep without the recipe's
/// tools (one pair of hands without them is slowed, not stopped, and spoils nothing).
pub const HOME_PACE: f32 = 0.7;
pub const HOME_BARE: f32 = 0.5;

/// A person working a recipe for their household, at home or on a parcel: batches a slot (each craft's hours at
/// their mastery and vigour, at `HOME_PACE`, slowed toward `HOME_BARE` for want of the household's own tools), what
/// a batch yields as a multiple (the season and the land, as for a line in `make`), and the most batches the
/// larder's inputs and the land allow.
pub fn home_rate(w: &World, p: PersonId, r: &crate::codex::Recipe, parcel: Option<ParcelId>, place: PlaceId) -> (f32, f32, f32) {
    home_rate_for(w, p, w.persons[p.ix()].household, r, parcel, place)
}

/// `home_rate` with household `hh`'s tools and larder (a stint worked for another house).
pub fn home_rate_for(w: &World, p: PersonId, hh: HouseholdId, r: &crate::codex::Recipe, parcel: Option<ParcelId>, place: PlaceId) -> (f32, f32, f32) {
    let h = &w.households[hh.ix()];
    let hours: f32 = r.labour.iter().map(|(s, q)| q / super::book::efficiency(w, *s, w.skill_of(p, *s))).sum();
    let cover = r.tools.iter().map(|(g, q)| h.has(*g) / q.max(1e-3)).fold(1.0f32, f32::min);
    let mult = parcel.map(|pc| out_mult(w, r, pc, place)).unwrap_or_else(|| season_now(w, r) * w.codex.yield_now(r.id));
    let mut most = r.inputs.iter().map(|(g, q)| h.has(*g) / (q * w.codex.thrift(r.id, *g)).max(1e-6)).fold(f32::MAX, f32::min);
    if let (Some((res, per)), Some(pc)) = (r.site, parcel) { if per > 0.0 { most = most.min(w.parcels[pc.ix()].deposit(res) / per); } }
    (w.persons[p.ix()].vigour(w.slot) * HOME_PACE * (HOME_BARE + (1.0 - HOME_BARE) * cover.clamp(0.0, 1.0)) / (hours.max(1e-3) * SLOTS_PER_HOUR as f32), mult, most)
}

/// `slots` of a person's time spent working a recipe for their household (`life`'s tending): batches by
/// `home_rate`, drawing the larder's inputs, the land and the wear of the household's tools, into the larder - less
/// the share of the crop the owner of the ground takes when it is another's (`decide::CROP_SHARE`). The worker
/// learns its crafts as at a line. Returns units of principal output kept.
pub fn home(w: &mut World, p: PersonId, h: HouseholdId, rid: RecipeId, parcel: Option<ParcelId>, place: PlaceId, slots: u32) -> f32 {
    let r = w.codex.recipe(rid).clone();
    let (rate, made, most) = home_rate_for(w, p, h, &r, parcel, place);
    let (all, _) = batch_hours(&r);
    let begun = (rate * slots as f32).min(most).max(0.0);
    if begun <= 1e-5 { return 0.0; }
    for (g, q) in &r.inputs { let took = super::take_stock(w, h, *g, begun * q * w.codex.thrift(rid, *g)); crate::npu::note_use(w, *g, crate::npu::via_recipe(rid), took); }
    for (g, q) in &r.tools { super::take_stock(w, h, *g, begun * q * (all / crate::codex::gen::planner::STATION_HOURS) / w.codex.good(*g).life_days.max(1.0)); }
    if let (Some((res, per)), Some(pc)) = (r.site, parcel) {
        if let Some(d) = w.parcels[pc.ix()].resources.iter_mut().find(|d| d.res == res) { d.amount = (d.amount - begun * per).max(0.0); }
        if !w.econ.drawn.contains(&pc) { w.econ.drawn.push(pc); }
    }
    let hours = slots as f32 / SLOTS_PER_HOUR as f32;
    for (s, q) in &r.labour { crate::life::learn(w, p, *s, hours * q / all / 8.0); }
    // What the work yielded, against its plain yield at the pace it went: what the house now believes of the
    // recipe's seasons (`npu::Belief::season_mult`), the land's running short and its bounty included.
    if r.season.len() == w.codex.seasons.len() && rate > 0.0 {
        let found = begun / (rate * slots as f32) * made / w.codex.yield_now(rid).max(1e-6);
        let doy = w.day_of_year();
        let c = &w.codex;
        w.households[h.ix()].belief.found(c, &r, doy, found, hours / 8.0);
    }
    let mut kept = 0.0;
    for (i, (g, q)) in r.outputs.iter().enumerate() {
        let n = begun * made * q;
        // (A share for the ground's holder is a bargain of the land market, not yet rebuilt: the grower keeps it all.)
        super::give_stock(w, h, *g, n);
        if i == 0 { kept = n; }
    }
    kept
}

/// How fast stocks kept at a place perish there, as a multiple: storage the town knows, and what keeps things nearby.
fn keeping(w: &World, place: PlaceId) -> f32 { crate::public::effect_at(w, place, PlaceEffect::Keeping) / (1.0 + 0.3 * w.codex.level(Capability::Storage) as f32) }

/// The night: stocks perish (firms' and households'), durables in households wear with use over their life,
/// tools wear in `make` as they are used. Walks firms and households once, with their stock vectors.
pub fn perish(w: &mut World) {
    let n = w.codex.goods.len();
    let rate: Vec<f32> = w.codex.goods.iter().map(|g| g.perish.clamp(0.0, 1.0)).collect();
    let wear: Vec<f32> = w.codex.goods.iter().map(|g| if g.class == GoodClass::Durable { 1.0 / g.life_days.max(1.0) } else { 0.0 }).collect();
    for fi in 0..w.firms.len() {
        if !w.firms[fi].open { continue; }
        let k = w.firms[fi].sites.first().map(|b| keeping(w, w.buildings[b.ix()].place)).unwrap_or(1.0);
        for (g, s) in w.firms[fi].stock.iter_mut().enumerate().take(n) {
            if *s > 0.0 && rate[g] > 0.0 { *s *= 1.0 - (rate[g] * k).min(1.0); if *s < 1e-4 { *s = 0.0; } }
        }
    }
    let storage = 1.0 / (1.0 + 0.3 * w.codex.level(Capability::Storage) as f32);
    // (What spoils of the households' food, in points by the best way of eating each good: a diagnostic.)
    let pts = if w.is_fork() { Vec::new() } else { crate::health::food_points(w) };
    let mut spoiled = 0.0;
    for h in w.households.iter_mut() {
        if h.members.is_empty() { continue; }
        for (g, s) in h.stock.iter_mut().enumerate().take(n) {
            if *s <= 0.0 { continue; }
            let loss = rate[g] * storage + wear[g];
            if loss > 0.0 { spoiled += *s * loss.min(1.0) * pts.get(g).copied().unwrap_or(0.0); *s *= 1.0 - loss.min(1.0); if *s < 1e-4 { *s = 0.0; } }
        }
    }
    w.life.spoiled_pts += spoiled;
}

/// What a deposit regains a day: its resource's renewal for each tile of ground it covers.
pub fn renewal_of(w: &World, d: &Deposit) -> f32 {
    let r = w.codex.resources.get(d.res.ix()).map(|r| r.renewal).unwrap_or(0.0);
    if r <= 0.0 { return 0.0; }
    r * crate::codex::gen::planner::deposit_tiles(&w.codex, d.res, d.cap)
}

/// The land comes back: each deposit that has been drawn on regains its resource's renewal for each tile it
/// covers, up to what it holds. Bounded by the parcels drawn on (a seam that never renews is dropped from the
/// list once worked out) and the resources (what a tile holds is reckoned once a night for each).
pub fn renew(w: &mut World) {
    if w.econ.drawn.is_empty() { return; }
    let per_tile: Vec<(f32, f32)> = (0..w.codex.resources.len()).map(|r| {
        let id = ResourceId(r as u16);
        (w.codex.resources[r].renewal, crate::codex::gen::planner::tile_stock(&w.codex, id))
    }).collect();
    let mut keep = Vec::with_capacity(w.econ.drawn.len());
    for p in std::mem::take(&mut w.econ.drawn) {
        let Some(pc) = w.parcels.get_mut(p.ix()) else { continue };
        let mut more = false;
        for d in pc.resources.iter_mut() {
            let (r, stock) = per_tile.get(d.res.ix()).copied().unwrap_or((0.0, 1.0));
            if d.amount < d.cap && r > 0.0 { d.amount = (d.amount + r * d.cap / stock.max(1e-3)).min(d.cap); more |= d.amount < d.cap; }
        }
        if more { keep.push(p); }
    }
    w.econ.drawn = keep;
}
