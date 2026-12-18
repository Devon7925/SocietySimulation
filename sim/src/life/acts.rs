//! What happens as an activity begins (the service is bought, the goods come out of the larder, the law is asked,
//! the stint is begun) and when it ends (the practice's yields and effects, the stint reported, the gig paid,
//! company kept and friends made).
use super::menu::hash01;
use super::{errands, Intent};
use crate::codex::{Company, Effect, GoodClass, Venue};
use crate::law::Verdict;
use crate::statute::{Act, Action};
use crate::types::*;

/// A stint longer than this is worked in two halves, with a moment between to break for a bite.
pub(super) const CHUNK: u32 = 20;

/// The activity they have just begun came to nothing: they stand a moment and think again.
fn fizzle(w: &mut World, p: PersonId, line: &str) {
    let slot = w.slot;
    let fork = w.is_fork();
    let per = &mut w.persons[p.ix()];
    per.activity = Activity::Idle;
    per.mind.intent = Intent::None;
    if !fork { per.doing = line.to_string(); }
    w.wake_at(p, slot + 1);
}

/// They are about to do something the law may forbid: ask, and honour the verdict. True if it goes ahead.
pub fn lawful(w: &mut World, p: PersonId, act: &Act) -> bool {
    match crate::law::attempt(w, p, act) {
        Verdict::Lawful | Verdict::Violated(_) => true,
        Verdict::Refrained(sid) | Verdict::Stopped(sid) => {
            let slot = w.slot;
            w.persons[p.ix()].mind.barred = Some((sid, slot));
            false
        }
    }
}

/// Called by `begin` for every activity begun: the part of it that happens at the outset.
pub fn on_begin(w: &mut World, p: PersonId) {
    let per = &w.persons[p.ix()];
    let (activity, intent, loc) = (per.activity, per.mind.intent, per.loc);
    match (activity, intent) {
        (Activity::Practice(id), Intent::Practice { practice, firm, host, slots }) if id == practice => begin_practice(w, p, practice, firm, host, loc, slots as u32),
        (Activity::Work(i), Intent::Work { firm }) => {
            // Indices shift when an engagement ends: find this one by its firm.
            let Some(j) = w.persons[p.ix()].jobs.iter().position(|e| e.firm == firm) else { return fizzle(w, p, "No longer engaged there") };
            if j != i as usize { w.persons[p.ix()].activity = Activity::Work(j as u8); }
            let e = w.persons[p.ix()].jobs[j];
            let hours = w.persons[p.ix()].work.slots_today.iter().map(|(_, s)| *s as f32).sum::<f32>() / SLOTS_PER_HOUR as f32;
            let act = Act::new(Action::Work, loc, e.wage * 8.0).work(e.skill, e.wage, hours).firm(firm);
            if !lawful(w, p, &act) { return fizzle(w, p, "Turned back from work"); }
            if w.persons[p.ix()].mind.flags & super::plan::flag::WORK_NOTED == 0 {
                w.persons[p.ix()].mind.flags |= super::plan::flag::WORK_NOTED;
                super::voice::work_note(w, p, firm);
            }
        }
        (Activity::Shop, Intent::Shop { firm, good, qty }) => errands::shop_at(w, p, firm, good, qty),
        (Activity::Tend, Intent::Tend { recipe, parcel, .. }) => {
            // The law on making it, and on working ground that is not theirs.
            let good = w.codex.recipe(recipe).outputs[0].0;
            let value = crate::economy::market_price(w, good) * 4.0;
            let mut act = Act::new(Action::Produce, loc, value).recipe(recipe);
            act.good = Some(good);
            let hh = w.persons[p.ix()].household;
            let other = parcel.map(|x| w.parcels[x.ix()].owner).filter(|o| *o != Owner::Household(hh));
            let ok = lawful(w, p, &act) && (other.is_none() || lawful(w, p, &{ let mut a = act.clone(); a.action = Action::Forage; a.parcel = parcel; a }));
            if !ok {
                if let Some(m) = w.life.hh.get_mut(hh.ix()) { m.tend = None; }
                return fizzle(w, p, "Thinking better of it");
            }
        }
        (Activity::Crime, Intent::Steal { from, good, value }) => errands::steal_now(w, p, from, good, value),
        (Activity::Seek, Intent::Ask) => errands::ask(w, p),
        (Activity::Seek, Intent::Give { to }) => errands::give(w, p, to),
        (Activity::Gig(g), _) => {
            let skill = w.gig(g).map(|x| x.skill).unwrap_or(w.codex.common);
            let pay = w.gig(g).map(|x| x.pay).unwrap_or(0.0);
            if !lawful(w, p, &Act::new(Action::Work, loc, pay).work(skill, pay, 0.0)) { return fizzle(w, p, "Turned back from the work"); }
        }
        (Activity::Vote, _) => {
            crate::gov::cast_ballots(w, p);
            w.persons[p.ix()].mind.flags |= super::plan::flag::VOTED;
        }
        (Activity::Protest, _) => { let c = &mut w.persons[p.ix()].civic; c.protesting = true; c.out_today = true; }
        (Activity::Rebel, _) => w.persons[p.ix()].civic.out_today = true,
        _ => {}
    }
}

/// A practice begins where it is done: the law is asked, its service bought, its goods taken from the larder.
fn begin_practice(w: &mut World, p: PersonId, practice: PracticeId, firm: Option<FirmId>, host: Option<PersonId>, loc: PlaceId, planned: u32) {
    // A short practice planned for longer than it takes is done that many times over (a few handfuls, not one).
    let reps = repeats(w.codex.practice(practice).slots as u32, planned);
    // The practice's goods, copied out (a handful) so that the world can be changed while going through them.
    let mut inputs = [(GoodId(0), 0.0f32); 6];
    let mut ni = 0;
    for x in w.codex.practice(practice).inputs.iter().take(6) { inputs[ni] = *x; ni += 1; }
    let value = w.day_wage() * 0.1;
    if !lawful(w, p, &Act::new(Action::Practise, loc, value).practice(practice)) {
        w.persons[p.ix()].mind.blocked.push(practice);
        super::voice::barred(w, p);
        return fizzle(w, p, "Thinking better of it");
    }
    if let Some(h) = host {
        // Entering another's home: the law may say who may visit where.
        let act = Act::new(Action::Visit, loc, value).other(h);
        if !lawful(w, p, &act) { w.persons[p.ix()].mind.blocked.push(practice); return fizzle(w, p, "Turning back at the door"); }
    }
    let hh = w.persons[p.ix()].household;
    // A cooked meal carried from home, eaten away from it: its goods left the larder when it was put up.
    let carried = w.persons[p.ix()].mind.carried.is_some_and(|(x, _)| x == practice) && w.home_of(p) != Some(loc);
    // A part of a helping left in the larder is eaten as a smaller meal (`plan::helping`): its goods taken
    // in that part, and what it gives credited so when it ends.
    // No more than their body takes (`plan::portion`): one already full eats nothing.
    let (part, full) = match w.life.index.facts.get(practice.ix()) {
        Some(f) if f.n_goods > 0 && reps == 1 && !carried => { let h = super::plan::helping(w, hh, f); (super::plan::portion(w, p, hh, f), h > 0.0 && super::plan::appetite_for(w, p, f) <= 0.0) }
        _ => (1.0, false),
    };
    if full { return fizzle(w, p, "Not hungry after all"); }
    w.persons[p.ix()].mind.portion = if part > 0.0 && part != 1.0 { part } else { 0.0 };
    let part = if part > 0.0 { part } else { 1.0 };
    for (g, q) in &inputs[..ni] {
        let class = w.codex.good(*g).class;
        let price = crate::economy::market_price(w, *g);
        if class == GoodClass::Service {
            let Some(f) = firm else { return fizzle(w, p, "Nobody to serve them") };
            if !errands::buy_service(w, p, f, *g) {
                super::voice::turned_away(w, p, practice);
                // Not to be tried there again today.
                w.persons[p.ix()].mind.blocked.push(practice);
                return fizzle(w, p, "Turned away");
            }
        } else {
            let q = &(q * reps as f32 * if class == GoodClass::Service { 1.0 } else { part });
            if !lawful(w, p, &Act::new(Action::Consume, loc, price * q).good(*g, price, *q).practice(practice)) {
                w.persons[p.ix()].mind.blocked.push(practice);
                super::voice::barred(w, p);
                return fizzle(w, p, "Putting it back");
            }
            if carried { continue; }
            let took = crate::economy::take_stock(w, hh, *g, *q);
            crate::npu::note_use(w, *g, crate::npu::via_practice(practice), took);
            if took + 1e-4 < *q { return fizzle(w, p, "Finding the larder short"); }
        }
    }
}

/// How many times over a short practice is done in the slots planned for it (once, unless planned for longer).
pub(super) fn repeats(slots: u32, planned: u32) -> u32 { if slots >= 12 { 1 } else { (planned / slots.max(1)).clamp(1, 6) } }

/// Whatever was being done has ended (or is being cut short, `cut`): reckon it.
pub fn finish(w: &mut World, p: PersonId, cut: bool) {
    // The practice facts are a cache a loaded world rebuilds on first use: make sure they are there.
    super::index::ensure(w);
    let slot = w.slot;
    let per = &w.persons[p.ix()];
    let (activity, intent, began) = (per.activity, per.mind.intent, per.mind.began);
    let done = slot.saturating_sub(began);
    use crate::demography::body as b;
    let par = match activity {
        Activity::Sleep => b::PAR_SLEEP,
        Activity::Practice(id) => if w.life.index.facts.get(id.ix()).is_some_and(|f| f.long_rest) { b::PAR_SLEEP } else { b::PAR_EASE },
        Activity::Travel | Activity::Shop | Activity::Seek => b::PAR_WALK,
        Activity::Tend => match intent { Intent::Tend { parcel: Some(_), .. } | Intent::Help { parcel: Some(_), .. } | Intent::Raise { .. } => b::PAR_FIELD, _ => b::PAR_HANDWORK },
        Activity::Work(_) | Activity::Gig(_) | Activity::Patrol | Activity::Corvee | Activity::Protest | Activity::Rebel | Activity::Crime => b::PAR_TRADE,
        _ => b::PAR_EASE,
    };
    b::exert(w, p, par, done);
    match activity {
        Activity::Work(i) => {
            if done > 0 {
                crate::economy::work_done(w, p, i, done);
                if w.life.standin { super::standin::pay_stint(w, p, i, done); }
            }
            let m = &mut w.persons[p.ix()].mind;
            m.toil = m.toil.saturating_add(done as u16);
        }
        Activity::Gig(g) => {
            let paid = crate::economy::gig_done(w, p, g, done);
            w.persons[p.ix()].mind.gig = None;
            let m = &mut w.persons[p.ix()].mind;
            m.toil = m.toil.saturating_add(done as u16);
            if paid > 0.0 { super::voice::gig_note(w, p, paid); }
        }
        Activity::Patrol => {
            // A watch stood on a shift is that engagement's work (paid and counted like any stint).
            if let Intent::Work { firm } = intent {
                let job = w.persons[p.ix()].jobs.iter().position(|e| e.firm == firm);
                if let (Some(i), true) = (job, done > 0) { crate::economy::work_done(w, p, i as u8, done); }
            }
            let m = &mut w.persons[p.ix()].mind;
            m.toil = m.toil.saturating_add(done as u16);
        }
        Activity::Tend => {
            match (intent, done > 0) {
                (Intent::Tend { recipe, parcel, place }, true) => super::tend::done(w, p, recipe, parcel, place, done),
                (Intent::Help { recipe, parcel, place, deal, slots }, _) => crate::agree::helped(w, p, deal, recipe, parcel, place, done, slots as u32),
                (Intent::Raise { parcel }, true) => super::tend::raised(w, p, parcel, done),
                _ => {}
            }
            let m = &mut w.persons[p.ix()].mind;
            m.toil = m.toil.saturating_add(done as u16);
        }
        Activity::Jailed | Activity::Corvee => { let m = &mut w.persons[p.ix()].mind; m.toil = m.toil.saturating_add(done as u16); }
        Activity::Practice(id) => {
            if let Intent::Practice { practice, host, slots, .. } = intent {
                if practice == id && done > 0 { end_practice(w, p, practice, host, done, slots as u32, cut); }
            }
            // A carried meal eaten away from home is gone.
            let m = &w.persons[p.ix()];
            if m.mind.carried.is_some_and(|(x, _)| x == id) && w.home_of(p) != Some(m.loc) { w.persons[p.ix()].mind.carried = None; }
            add_free(w, p, done);
        }
        Activity::Sleep => {
            if intent == Intent::Sleep && done > 0 {
                let rough = w.home_of(p).is_none_or(|h| h != w.persons[p.ix()].loc);
                let (per_slot, bed) = super::plan::plain_rest(w, rough, home_factor(w, w.persons[p.ix()].household, w.persons[p.ix()].loc));
                super::add_want(w, p, Want::Rest, per_slot * done as f32);
                mend(w, p, done, bed);
            }
        }
        Activity::Seek => { if !cut { errands::seek_done(w, p, intent); } add_free(w, p, done); }
        Activity::Shop | Activity::Idle | Activity::Crime => add_free(w, p, done),
        _ => {}
    }
    w.persons[p.ix()].mind.intent = Intent::None;
}

fn add_free(w: &mut World, p: PersonId, done: u32) { let m = &mut w.persons[p.ix()].mind; m.free = m.free.saturating_add(done as u16); }

/// How much more (or less) a practice gives of diversion, company and comfort to someone, by how near its flavour
/// sits to their taste.
pub fn liked(w: &World, p: PersonId, taste: &Taste) -> f32 { 0.85 + 0.3 * super::menu::liking(&w.persons[p.ix()].taste, taste) }

/// How the place scales what resting and taking one's ease at home gives: the neighbourhood's pleasantness, as
/// the works the town keeps make it (`public::PlaceEffect::Amenity`; 1 where none). What the home itself is like
/// counts in the comfort of being under it (`life::wellbeing`'s roof). Read once a day per household (kept by
/// `plan`, which reads it first).
pub fn home_factor(w: &World, hh: HouseholdId, place: PlaceId) -> f32 {
    if let Some(m) = w.life.hh.get(hh.ix()) { if m.q_home.0 == w.day() + 1 { return m.q_home.1; } }
    crate::public::effect_at(w, place, crate::public::PlaceEffect::Amenity).max(0.0)
}

/// Their partner (spouse), if at `place` and not on the way somewhere.
pub fn partner_here(w: &World, p: PersonId, place: PlaceId) -> bool { partner_free(w, p, place).is_some() }

/// Their partner, if at `place` and free to join them: idle there, or about something of their leisure there (not
/// asleep, not at work).
pub fn partner_free(w: &World, p: PersonId, place: PlaceId) -> Option<PersonId> {
    let s = w.persons[p.ix()].spouse.and_then(|s| w.persons.get(s.ix()))?;
    let free = match s.activity { Activity::Idle => true, Activity::Practice(x) => { let x = w.codex.practice(x); x.venue == Venue::Home && x.slots < 12 } _ => false };
    (s.present && s.loc == place && s.travel.is_none() && s.jailed_until.is_none() && free).then_some(s.id)
}

/// How much company a practice will give, as a multiple, by whether those it is kept with are there: the partner,
/// others of the household, the friend visited or a friend, anyone at all for a crowd. Company is the presence of
/// others: with nobody there it gives none.
pub fn company_factor(w: &World, p: PersonId, company: Company, place: PlaceId, host: Option<PersonId>, hh: HouseholdId) -> f32 {
    let here = w.people_at(place);
    match company {
        Company::Alone => 1.0,
        // Only with one's partner there.
        Company::Partner => if partner_here(w, p, place) { 1.0 } else { 0.0 },
        Company::Household => {
            // Bounded by the household's members (a handful), whoever else is there.
            let n = w.households.get(hh.ix()).map(|h| h.members.iter().take(16).filter(|o| **o != p && w.persons[o.ix()].loc == place && w.persons[o.ix()].travel.is_none()).count()).unwrap_or(0);
            if n == 0 { 0.0 } else { 1.0 }
        }
        Company::Friends => match host {
            Some(h) => if w.persons.get(h.ix()).is_some_and(|x| x.loc == place) { 1.0 } else { 0.0 },
            None => {
                let me = &w.persons[p.ix()];
                // Bounded by their friends (a short list, kept short weekly), not by the crowd.
                let friend = me.friends.iter().take(32).any(|f| f.affinity > 0.0 && w.persons.get(f.id.ix()).is_some_and(|o| o.loc == place && o.travel.is_none()));
                if friend { 1.0 } else { 0.0 }
            }
        },
        Company::Crowd => if here.iter().any(|o| *o != p) { 1.0 } else { 0.0 },
    }
}

/// The body mends in sleep: `slots` of sleep in a bed of quality `quality` (1 a sound home) give back health at
/// the rate it falls of itself (`Codex::want_fall`) for a full night, as far as the body is nourished (what wasting
/// has left of it, `demography::body::nourished`), up to twice that for someone below a sound body's health (75) -
/// so the nourished and rested keep their health and get over an illness in a few nights, the wasted do not. (The codex's practices that yield health - physic, a bath - come on top.)
fn mend(w: &mut World, p: PersonId, slots: u32, quality: f32) {
    let g = mend_gain(w, p, slots, quality);
    if g > 0.0 { super::add_want(w, p, Want::Health, g); }
}

/// The health `slots` of sleep in a bed of quality `quality` would give back (see `mend`).
pub(super) fn mend_gain(w: &World, p: PersonId, slots: u32, quality: f32) -> f32 {
    if slots == 0 { return 0.0; }
    let fall = w.codex.want_fall[Want::Health as usize];
    let fed = crate::demography::body::nourished(w, p);
    let short = ((75.0 - super::want_now(w, p, Want::Health)) / 75.0).clamp(0.0, 1.0);
    let night = (slots as f32 / (8 * SLOTS_PER_HOUR) as f32).min(1.25);
    fall * night * fed * quality.max(0.0) * (1.0 + short)
}

/// A practice is done (or a long one cut short): its yields, its effects, what it teaches, the company kept.
fn end_practice(w: &mut World, p: PersonId, practice: PracticeId, host: Option<PersonId>, done: u32, planned: u32, cut: bool) {
    let pr = w.codex.practice(practice);
    let (slots, venue, company, taste, rite, teaches, has_effects) = (pr.slots, pr.venue, pr.company, pr.taste, pr.rite, pr.teaches, !pr.effects.is_empty());
    let mut yields = [(Want::Sustenance, 0.0f32); N_WANT];
    let mut ny = 0;
    for x in pr.yields.iter().take(N_WANT) { yields[ny] = *x; ny += 1; }
    let goods_act = pr.inputs.iter().any(|(g, _)| !w.codex.good(*g).effects.is_empty());
    let long = slots >= 12;
    if cut && !long { return; }
    let portion = std::mem::take(&mut w.persons[p.ix()].mind.portion);
    let share = if long { (done as f32 / slots.max(1) as f32).min(planned.max(1) as f32 / slots.max(1) as f32).min(1.0) } else if portion > 0.0 { portion } else { repeats(slots as u32, planned) as f32 };
    let (loc, hh) = (w.persons[p.ix()].loc, w.persons[p.ix()].household);
    let q_home = if venue == Venue::Home { home_factor(w, hh, loc) } else { 1.0 };
    let q_company = company_factor(w, p, company, loc, host, hh);
    let liked = liked(w, p, &taste);
    for (want, y) in &yields[..ny] {
        // A larger meal (`plan::portion`) feeds the more; the rest of what a sitting gives it gives once.
        let mut y = *y * if *want != Want::Sustenance && portion > 1.0 { 1.0 } else { share };
        if matches!(want, Want::Rest | Want::Comfort) { y *= q_home; }
        if *want == Want::Company || company == Company::Partner { y *= q_company; }
        if matches!(want, Want::Diversion | Want::Company | Want::Comfort) { y *= liked; }
        if *want == Want::Sustenance && y > 0.0 { let room = (100.0 - super::want_now(w, p, Want::Sustenance)).max(0.0) + super::room(w, p, Want::Sustenance); w.life.eaten += y.min(room); if let Some(x) = w.life.eaten_by.get_mut(practice.ix()) { *x += y.min(room); } super::relished(w, p, practice, y); }
        super::add_want(w, p, *want, y);
    }
    // What is done with one's partner is done by both: an idle partner shares in it (one about it themselves has
    // their own), and a child may come of it.
    if company == Company::Partner && !cut {
        // They were together when it began (`plan` asks it): whether the partner shares the yield now depends on
        // what they are about; a child may come of it either way.
        let spouse = w.persons[p.ix()].spouse.filter(|s| w.persons.get(s.ix()).is_some_and(|x| x.present && x.loc == loc && x.travel.is_none()));
        if let Some(s) = spouse {
            let theirs = matches!(w.persons[s.ix()].activity, Activity::Practice(x) if w.codex.practice(x).company == Company::Partner);
            if !theirs && partner_free(w, p, loc).is_some() { for (want, y) in &yields[..ny] { super::add_want(w, s, *want, *y * share); } }
            crate::demography::lay_together(w, p, s);
        }
    }
    // A night's sleep mends the body, as far as the sleeper is fed.
    if long { mend(w, p, done.min(slots as u32), q_home); }
    // What it taught them, and the rites they kept (curiosity and meaning).
    if teaches.is_some() { w.persons[p.ix()].felt.learned += share; }
    if rite { w.persons[p.ix()].felt.rites += share; }
    if !cut {
        if has_effects { let effects = w.codex.practice(practice).effects.clone(); for e in effects { apply_effect(w, p, e); } }
        // What its goods do beyond the practice that uses them (a draught, a balm).
        if goods_act {
            let goods: Vec<GoodId> = w.codex.practice(practice).inputs.iter().map(|(g, _)| *g).collect();
            for g in goods { let effects = w.codex.good(g).effects.clone(); for e in effects { apply_effect(w, p, e); } }
        }
        if let Some((skill, days)) = teaches {
            let teaching = 1.0 + 0.25 * w.codex.level(crate::codex::Capability::Teaching) as f32;
            super::learn(w, p, skill, days * teaching);
        }
    }
    // What they have done today.
    let slot = w.slot;
    {
        let m = &mut w.persons[p.ix()].mind;
        if m.recent.len() >= 8 { m.recent.remove(0); }
        m.recent.push((practice, slot));
    }
    // Company kept: the friend visited is glad of it; among others, acquaintance grows.
    if company != Company::Alone {
        if let Some(h) = host.filter(|h| w.persons.get(h.ix()).is_some_and(|x| x.loc == loc && matches!(x.activity, Activity::Idle | Activity::Practice(_)))) {
            let gift: f32 = yields[..ny].iter().filter(|(x, _)| *x == Want::Company).map(|(_, y)| *y).sum::<f32>() * 0.6;
            super::add_want(w, h, Want::Company, gift);
            befriend(w, p, h, KEPT);
        } else if matches!(company, Company::Friends | Company::Crowd) {
            meet(w, p, loc);
        }
    }
    // Time kept with those they live with: those of the house who are there, if it was time in company, or their
    // partner, grow closer as a friend visited does.
    if !cut {
        let social: f32 = yields[..ny].iter().filter(|(x, _)| *x == Want::Company).map(|(_, y)| *y).sum::<f32>() * share;
        let by = if company == Company::Household { KEPT * social.clamp(0.0, 100.0) / 100.0 } else { KEPT };
        let with: Vec<PersonId> = match company {
            Company::Household if social > 0.0 => w.households.get(hh.ix()).map(|h| h.members.iter().take(16).copied().filter(|o| *o != p && w.persons[o.ix()].loc == loc && w.persons[o.ix()].travel.is_none()).collect()).unwrap_or_default(),
            Company::Partner => w.persons[p.ix()].spouse.filter(|s| w.persons.get(s.ix()).is_some_and(|x| x.present && x.loc == loc && x.travel.is_none())).into_iter().collect(),
            _ => Vec::new(),
        };
        for o in with { befriend(w, p, o, by); }
    }
    if !w.is_fork() && !cut { super::voice::practice_note(w, p, practice, host); }
}

/// How much closer an hour or two of company kept with someone brings two people, before their sociability.
pub(super) const KEPT: f32 = 0.06;

/// An effect of a practice lands on the person who did it. `Heal` and the lasting effects go through `dose`;
/// effects that work only on places do nothing to a person and are left to `public`.
fn apply_effect(w: &mut World, p: PersonId, e: Effect) { super::dose(w, p, e); }

/// Two people grow closer by `by`, each as their sociability takes it.
pub(super) fn befriend(w: &mut World, a: PersonId, b: PersonId, by: f32) {
    if a == b { return; }
    let (sa, sb) = (w.persons[a.ix()].prefs[Pref::Sociability], w.persons[b.ix()].prefs[Pref::Sociability]);
    w.persons[a.ix()].befriend(b, by * (0.5 + sa));
    w.persons[b.ix()].befriend(a, by * (0.5 + sb));
    crate::agree::gossip(w, a, b);
}

/// Among whoever is at a place, they fall in with one or two (chosen without walking the crowd).
fn meet(w: &mut World, p: PersonId, place: PlaceId) {
    let n = w.people_at(place).len();
    if n < 2 { return; }
    let hh = w.persons[p.ix()].household;
    for k in 0..2u32 {
        let i = (hash01(p.0, w.slot, k) * n as f32) as usize % n;
        let o = w.people_at(place)[i];
        if o == p || w.persons[o.ix()].household == hh { continue; }
        let same_age = (w.age(o) - w.age(p)).abs() < 12.0;
        befriend(w, p, o, if same_age { 0.03 } else { 0.015 });
    }
    // Friendships are a short list: the faintest are forgotten when it is long (tended weekly).
}

/// Set out for (or carry on at) a stint of engagement `job` that runs until `ends`. False if there is nowhere to
/// go (the firm has no premises). Long stints are worked in chunks, so that there is a moment to eat.
pub fn go_to_work(w: &mut World, p: PersonId, job: usize, ends: u32) -> bool {
    let Some(e) = w.persons[p.ix()].jobs.get(job).copied() else { return false };
    let Some(site) = w.firms.get(e.firm.ix()).and_then(|f| f.sites.first().copied()) else { return false };
    let place = w.buildings[site.ix()].place;
    let slot = w.slot;
    // A watch's hands stand where their squad posts them, until the posting or the shift ends (`enforce::post_for`).
    if crate::enforce::shift_terms(w, e.firm).is_some() {
        if let Some(post) = crate::enforce::post_for(w, p).filter(|x| x.ix() < w.places.len()) {
            // Between one posting and the next, hungry, with something in the pocket: a bite first.
            if w.persons[p.ix()].activity == Activity::Patrol && !w.life.skeleton && errands::bite(w, p) { return true; }
            let walk = w.travel_slots_for(p, w.persons[p.ix()].loc, post);
            let until = w.persons[p.ix()].legal.post_until.min(ends).max(slot + walk + 1);
            let slots = until.saturating_sub(slot + walk).clamp(1, CHUNK);
            w.persons[p.ix()].mind.intent = Intent::Work { firm: e.firm };
            let doing = if w.is_fork() { String::new() } else { format!("On watch at {}", super::voice::place_label(w, post)) };
            super::set_out(w, p, post, Plan { activity: Activity::Patrol, slots, doing, arg: e.firm.0 as i64 });
            return true;
        }
    }
    let here = w.persons[p.ix()].loc == place;
    // At the bench already, hungry, with something in the pocket: a bite first.
    if here && !w.life.skeleton && errands::bite(w, p) { return true; }
    let walk = w.travel_slots_for(p, w.persons[p.ix()].loc, place);
    let left = ends.saturating_sub(slot + walk);
    if left == 0 { return false; }
    let slots = if left > CHUNK { (left + 1) / 2 } else { left };
    w.persons[p.ix()].mind.intent = Intent::Work { firm: e.firm };
    let doing = if w.is_fork() { String::new() } else { super::voice::work_line(w, p, &e) };
    super::set_out(w, p, place, Plan { activity: Activity::Work(job as u8), slots, doing, arg: e.firm.0 as i64 });
    true
}
