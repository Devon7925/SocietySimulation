//! Protest, uprising and what comes after.
//!
//! Nobody is a rebel by nature. A person goes out when they are aggrieved
//! (they find the government less than rightful and are faring worse than
//! they are used to), have something to gain from a change of rules, and are
//! bold enough - and it takes less boldness the more people are already out.
//! When a large part of the town has been out for days the town rises; every
//! enforcer then chooses a side by their own lights, and numbers and arms
//! decide it. If the government falls, the rebels' most-regarded figure
//! settles the constitution as suits what *they* care about.
use super::constitution::{actor_name, actor_persons, honor};
use super::draft;
use super::selection::{office_worth, seat_info, worth_base, SeatInfo};
use super::*;
use crate::forecast::{self, Change};
use crate::{decide, demography, enforce, law, scope};
use std::cmp::Ordering;

/// Share of adults out in protest that counts as the town being in the streets.
pub(super) const UPRISING_SHARE: f32 = 0.25;
/// Consecutive such days before the town rises.
pub(super) const UPRISING_DAYS: u32 = 3;
/// Below this share of adults a rising melts away.
const FIZZLE_SHARE: f32 = 0.1;
// Calibrates how aggrieved someone must be before they take to the square: ordinary discontent stays at home.
const MIN_GRIEVANCE: f32 = 0.25;
const MIN_STAKE: f32 = 0.1;
/// What an unarmed townsperson brings to a confrontation, beside an enforcer's `enforce::force_of`.
const CROWD_FORCE: f32 = 0.2;
/// Statutes the rebels strike if they win, at most.
const MAX_STRUCK: usize = 4;

/// How aggrieved a person is: how far they find the government less than
/// rightful, and how far they have fallen below the life they were used to.
pub fn grievance(w: &World, p: PersonId) -> f32 {
    let per = w.person(p);
    let fallen = if per.civic.accustomed_set { per.civic.accustomed - per.wellbeing.total } else { 0.0 };
    ((0.5 - per.trust) * 1.6).clamp(0.0, 0.8) + (fallen * 2.0).clamp(0.0, 0.6)
}

/// What a person has to gain from a change of rules: how much they dislike
/// the statutes in force, less what they would lose with the offices they hold.
pub fn stake_in_change(w: &World, p: PersonId) -> f32 {
    let per = w.person(p);
    let disliked: f32 = per.opinions.iter().filter(|(_, v)| *v < 0.0).filter(|(sid, _)| w.statute(*sid).map(|s| s.is_active()).unwrap_or(false)).map(|(_, v)| -v).sum();
    let invested = w.polity.offices.iter().filter(|o| !o.abolished && o.holder == Some(Actor::Person(p)) && !o.def.powers.is_empty()).count() as f32;
    disliked - invested
}

fn crowd_share(w: &World) -> f32 {
    let adults = w.stats.adults.max(1) as f32;
    (w.gov.unrest.out_now as f32 / adults).max(0.7 * w.gov.unrest.share_yesterday).min(1.0)
}

pub(super) fn wants_to_protest(w: &mut World, p: PersonId) -> bool {
    if w.is_fork() || p.ix() >= w.persons.len() { return false; }
    let per = w.person(p);
    if !per.present || per.jailed_until.is_some() || !w.is_adult(p) { return false; }
    if w.polity.player.possessing == Some(p) {
        if w.gov.unrest.uprising.is_some() { if let Some(v) = w.polity.player.overrides.rebel { return v; } }
        if let Some(v) = w.polity.player.overrides.protest { return v; }
    }
    if per.civic.rebelling && w.gov.unrest.uprising.is_some() { return true; }
    let g = grievance(w, p);
    if g < MIN_GRIEVANCE { return false; }
    // Someone with nothing to gain from a change of rules stays home, however sour.
    let stake = stake_in_change(w, p);
    if stake <= MIN_STAKE { return false; }
    // It takes less nerve to join a crowd than to start one, and conformists follow a crowd soonest.
    let pull = crowd_share(w) * (0.6 + 1.2 * per.prefs[Pref::Conformity]);
    let nerve_needed = 0.9 - 0.7 * per.prefs[Pref::Risk];
    g + 0.2 * stake.min(1.0) + pull > nerve_needed
}

/// Once an hour through the day, look at who is out.
pub(super) fn on_slot(w: &mut World) {
    if w.slot_of_day() % SLOTS_PER_HOUR != 0 || !(6.0..22.0).contains(&w.hour()) { return; }
    let day = w.day();
    let mut out = 0;
    for per in w.persons.iter_mut().filter(|x| x.present) {
        if per.civic.protesting || matches!(per.activity, Activity::Protest | Activity::Rebel) {
            per.civic.out_today = true;
            if per.age_on(day) >= ADULT_AGE { out += 1; }
        }
    }
    w.gov.unrest.out_now = out;
}

pub(super) fn end_of_day(w: &mut World) {
    let day = w.day();
    let adults = w.present_adults();
    let mut outs = Vec::new();
    for p in &adults {
        let per = w.person_mut(*p);
        let total = per.wellbeing.total;
        let c = &mut per.civic;
        if c.out_today || c.protesting { outs.push(*p); c.days_out += 1; } else { c.days_out = 0; }
        c.out_today = false;
        if c.accustomed_set { c.accustomed += (total - c.accustomed) / DAYS_PER_YEAR as f32; } else { c.accustomed = total; c.accustomed_set = true; }
    }
    let share = outs.len() as f32 / adults.len().max(1) as f32;
    w.gov.unrest.share_yesterday = share;
    w.gov.unrest.out_now = 0;
    if w.gov.unrest.uprising.is_some() {
        resolve(w, &outs);
        return;
    }
    w.gov.unrest.streak = if share >= UPRISING_SHARE { w.gov.unrest.streak + 1 } else { 0 };
    if w.gov.unrest.streak >= UPRISING_DAYS && day >= w.gov.unrest.quiet_until { begin(w, &outs); }
}

fn player_keeps_out(w: &World, p: PersonId) -> bool { w.polity.player.possessing == Some(p) && w.polity.player.overrides.rebel == Some(false) }

/// The town rises. Tomorrow it comes to a head.
fn begin(w: &mut World, outs: &[PersonId]) {
    let day = w.day();
    let mut n = 0;
    for p in outs {
        if player_keeps_out(w, *p) { continue; }
        w.person_mut(*p).civic.rebelling = true;
        w.note(*p, "politics", "We are done asking. Tomorrow we go to the plaza and do not go home.");
        n += 1;
    }
    w.gov.unrest.uprising = Some(Uprising { began_day: day });
    w.gov.unrest.risings += 1;
    let town = w.town_name.clone();
    w.chronicle_about("unrest", format!("After {} days of crowds in the plaza, {town} has risen against its government: {n} townspeople are in open revolt.", w.gov.unrest.streak), outs.to_vec(), None);
}

fn stand_down(w: &mut World, quiet_days: i32) {
    let day = w.day();
    for per in w.persons.iter_mut() { per.civic.rebelling = false; per.civic.days_out = 0; }
    let u = &mut w.gov.unrest;
    u.uprising = None;
    u.streak = 0;
    u.quiet_until = day + quiet_days;
}

/// Everyone on a watch payroll who could turn out tonight.
pub(super) fn all_enforcers(w: &World) -> Vec<PersonId> {
    let mut v = enforce::enforcers_of(w, w.polity.town);
    v.extend(w.persons.iter().filter(|p| matches!(p.job.as_ref().map(|j| j.role), Some(Role::Enforcer))).map(|p| p.id));
    v.retain(|p| w.persons.get(p.ix()).map(|x| x.present && x.jailed_until.is_none()).unwrap_or(false));
    v.sort();
    v.dedup();
    v
}

/// The statutes a crowd most opposes, worst first.
pub(super) fn opposed_statutes(w: &World, crowd: &[PersonId]) -> Vec<StatuteId> {
    if crowd.is_empty() { return Vec::new(); }
    let mut v: Vec<(StatuteId, f32)> = w.statutes.iter().filter(|s| s.is_active()).map(|s| (s.id, crowd.iter().map(|p| decide::opinion(w, *p, s.id)).sum::<f32>() / crowd.len() as f32)).filter(|(_, m)| *m < -0.15).collect();
    v.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0)));
    v.into_iter().take(MAX_STRUCK).map(|(s, _)| s).collect()
}

/// Would this enforcer rather the government stood? Positive: they stand by
/// it. They weigh their pay, how bound they feel to uphold the rules the
/// crowd wants gone and what they think of those rules themselves, how
/// rightful they find the government, their regard for the people in the
/// crowd, and their fear of it.
pub(super) fn loyalty(w: &World, e: PersonId, opposed: &[StatuteId], crowd: &[PersonId]) -> f32 {
    let p = w.person(e);
    let pay = p.job.as_ref().map(|j| j.wage).unwrap_or(0.0);
    let paid = (pay / w.stats.median_wage.max(1.0) - 0.8) * (0.5 + p.prefs[Pref::Wealth]) * 0.5;
    let (duty, view) = if opposed.is_empty() {
        (p.prefs[Pref::Conformity] * (0.3 + 0.7 * p.trust), 0.0)
    } else {
        let n = opposed.len() as f32;
        (opposed.iter().map(|s| decide::duty(w, e, *s)).sum::<f32>() / n, opposed.iter().map(|s| decide::opinion(w, e, *s)).sum::<f32>() / n)
    };
    let (dear, fear) = if crowd.is_empty() { (0.0, 0.0) } else {
        let adults = w.stats.adults.max(crowd.len() as u32).max(1) as f32;
        (crowd.iter().map(|r| decide::regard(w, e, *r)).sum::<f32>() / crowd.len() as f32, (1.0 - p.prefs[Pref::Risk]) * crowd.len() as f32 / adults)
    };
    paid + 0.6 * duty + 0.6 * view + (p.trust - 0.5) - 1.5 * dear - 0.5 * fear
}

/// The day after the town rose: who is still in it, and how it ends.
fn resolve(w: &mut World, outs: &[PersonId]) {
    let adults = w.present_adults();
    let rebels: Vec<PersonId> = adults.iter().copied().filter(|p| {
        let per = w.person(*p);
        if per.jailed_until.is_some() || player_keeps_out(w, *p) { return false; }
        if w.polity.player.possessing == Some(*p) && w.polity.player.overrides.rebel == Some(true) { return true; }
        // Those whose quarrel has been answered since yesterday go home.
        (per.civic.rebelling || outs.contains(p)) && stake_in_change(w, *p) > MIN_STAKE
    }).collect();
    if (rebels.len() as f32) < FIZZLE_SHARE * adults.len().max(1) as f32 || rebels.is_empty() {
        w.chronicle("unrest", "The rising melted away: too few came back to the plaza, and by night the town was quiet.");
        stand_down(w, 7);
        return;
    }
    let opposed = opposed_statutes(w, &rebels);
    let mut loyal = Vec::new();
    let mut turned = Vec::new();
    let mut aside = 0;
    for e in all_enforcers(w) {
        if rebels.contains(&e) { turned.push(e); continue; }
        let l = if w.polity.player.possessing == Some(e) { match w.polity.player.overrides.rebel { Some(true) => -1.0, Some(false) => 1.0, None => loyalty(w, e, &opposed, &rebels) } } else { loyalty(w, e, &opposed, &rebels) };
        if l > 0.0 { loyal.push(e); } else if l < -0.25 { turned.push(e); } else { aside += 1; }
    }
    let crowd: f32 = rebels.iter().filter(|r| !turned.contains(r)).map(|r| CROWD_FORCE * (1.0 + w.person(*r).prefs[Pref::Risk])).sum();
    let arms_with: f32 = turned.iter().map(|e| enforce::force_of(w, *e)).sum();
    let arms_against: f32 = loyal.iter().map(|e| enforce::force_of(w, *e)).sum();
    let (for_change, for_regime) = (crowd + arms_with, arms_against * w.rng.range(0.85, 1.15));
    let won = for_change > for_regime;
    // Blood is shed only where both sides stood.
    let mut dead = Vec::new();
    if for_regime > 0.0 {
        let (losers, winners, ratio): (Vec<PersonId>, Vec<PersonId>, f32) = if won {
            (loyal.clone(), rebels.iter().chain(turned.iter()).copied().collect(), for_change / for_regime.max(0.1))
        } else {
            (rebels.iter().chain(turned.iter()).copied().collect(), loyal.clone(), for_regime / for_change.max(0.1))
        };
        let lose = (0.05 * ratio).clamp(0.02, 0.3);
        for p in losers { if w.rng.chance(lose) { dead.push(p); } }
        for p in winners { if w.rng.chance(0.02) { dead.push(p); } }
        dead.sort();
        dead.dedup();
    }
    for p in w.present() { w.person_mut(p).felt.disorder += 2.0; }
    let sides = format!("{} townspeople{} against {} of the watch{}", rebels.len(),
        if turned.is_empty() { String::new() } else { format!(", {} of the watch with them,", turned.len()) }, loyal.len(),
        if aside > 0 { format!("; {aside} of the watch stood aside") } else { String::new() });
    let fallen = if dead.is_empty() { "Nobody was killed.".to_string() } else { format!("{} died: {}.", dead.len(), dead.iter().map(|p| w.person(*p).full_name()).collect::<Vec<_>>().join(", ")) };
    for p in &dead {
        w.person_mut(*p).felt.victimized += 10.0;
        demography::die(w, *p, "killed in the rising");
    }
    let rebels: Vec<PersonId> = rebels.into_iter().chain(turned).filter(|p| !dead.contains(p)).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    if won {
        w.gov.unrest.toppled += 1;
        w.chronicle_about("unrest", format!("The rising carried the day: {sides}. {fallen}"), rebels.clone(), None);
        overthrow(w, &rebels, &opposed);
        stand_down(w, 14);
    } else {
        w.chronicle_about("unrest", format!("The rising was put down: {sides}. {fallen}"), rebels.clone(), None);
        suppress(w, &rebels);
        stand_down(w, 7);
    }
}

/// The one the rebels hold in highest regard.
pub(super) fn leader_of(w: &World, rebels: &[PersonId]) -> Option<PersonId> {
    let mut best: Option<(PersonId, f32)> = None;
    for r in rebels {
        let s: f32 = rebels.iter().filter(|q| *q != r).map(|q| decide::regard(w, *q, *r)).sum();
        if best.map(|(_, b)| s > b).unwrap_or(true) { best = Some((*r, s)); }
    }
    best.map(|(p, _)| p)
}

/// The government has fallen.
fn overthrow(w: &mut World, rebels: &[PersonId], opposed: &[StatuteId]) {
    // The crowd has won; nobody need fear it tomorrow.
    w.gov.unrest.share_yesterday = 0.0;
    // Those who held the power to decree or to command are out (unless they stood with the crowd).
    let vacated: Vec<OfficeId> = w.polity.offices.iter().filter(|o| !o.abolished && o.def.powers.iter().any(|p| matches!(p, Power::Decree | Power::Command)))
        .filter(|o| !matches!(o.holder, Some(Actor::Person(p)) if rebels.contains(&p))).map(|o| o.id).collect();
    for o in &vacated { super::seat(w, *o, None, "overthrown in the rising"); }
    for s in opposed {
        let title = w.statute(*s).map(|x| x.title.clone()).unwrap_or_default();
        law::repeal(w, *s, "uprising");
        w.chronicle_about("unrest", format!("The rebels struck \"{title}\" from the book."), Vec::new(), Some(*s));
    }
    for r in rebels { let per = w.person_mut(*r); per.trust = per.trust.max(0.5); }
    let Some(leader) = leader_of(w, rebels) else { return };
    let who = w.person(leader).full_name();
    honor(w, Actor::Person(leader), 2.0);
    if vacated.is_empty() {
        w.chronicle_about("unrest", format!("The crowd looked to {who}, but there was no seat of power to take; the town's institutions stand as they were."), vec![leader], None);
        return;
    }
    let choice = choose_settlement(w, leader, &vacated);
    apply_settlement(w, leader, &vacated, choice);
    let text = match choice {
        Settlement::Rule => format!("The crowd raised up {who}, who has taken the vacant offices and will rule."),
        Settlement::Council => format!("The crowd raised up {who}, who has called an elected Council: laws will be made by its vote."),
        Settlement::Plebiscite => format!("The crowd raised up {who}, who has handed lawmaking to the people: laws will be made by their vote."),
        Settlement::Stand => format!("The crowd raised up {who}, who has left the constitution as it stood; the vacant offices will be filled by its rules."),
    };
    w.chronicle_about("unrest", text, vec![leader], None);
    w.note(leader, "politics", match choice {
        Settlement::Rule => "They put the town in my hands. I mean to keep it there.",
        Settlement::Council => "They put the town in my hands. I have called a Council; let it be the town's doing from here.",
        Settlement::Plebiscite => "They put the town in my hands. I have given the making of laws to everyone.",
        Settlement::Stand => "They put the town in my hands. I have left things to take their course.",
    });
}

/// What the leader of a successful rising may do with the constitution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Settlement {
    /// Keep the vacated offices for themselves.
    Rule,
    /// An elected council through which all lawmaking runs; the old offices answer to it.
    Council,
    /// Lawmaking by initiative and referendum; the old offices become elective.
    Plebiscite,
    /// Change nothing; let the vacant offices be filled by their own rules.
    Stand,
}

fn without_decree(powers: &[Power]) -> Vec<Power> { powers.iter().copied().filter(|p| *p != Power::Decree).collect() }
fn council_def(w: &World) -> BodyDef {
    let seats = (w.present_adults().len() as u32 / 3).clamp(3, 5);
    BodyDef { name: "Council".into(), seats, selection: Selection::Election { method: VoteMethod::Plurality, franchise: "is_adult".into(), weight: "1".into(), candidacy: "is_adult".into() }, term_days: DAYS_PER_YEAR, salary: 0.0, eligibility: "is_adult".into(), by_ward: false }
}

/// The clauses of a settlement, per jurisdiction-less list (all apply to the town or to the office's own jurisdiction).
fn settlement_clauses(w: &World, leader: PersonId, vacated: &[OfficeId], choice: Settlement) -> Vec<(JurId, Clause)> {
    let town = w.polity.town;
    let mut out = Vec::new();
    match choice {
        Settlement::Rule | Settlement::Stand => {}
        Settlement::Council => {
            out.push((town, Clause::Body(council_def(w))));
            for (constitutional, threshold) in [(false, 0.5), (true, 0.667)] {
                out.push((town, Clause::Procedure(ProcedureDef { constitutional, proposers: vec![Proposer::Body { name: "Council".into() }], steps: vec![Step::Body { name: "Council".into(), threshold }], veto: None })));
            }
            for o in vacated {
                let o = w.polity.office(*o);
                out.push((o.jur, Clause::Office(OfficeDef { powers: without_decree(&o.def.powers), selection: Selection::Appointment { appointer: "Council".into() }, term_days: DAYS_PER_YEAR, holder: leader.0.to_string(), ..o.def.clone() })));
            }
        }
        Settlement::Plebiscite => {
            for (constitutional, threshold) in [(false, 0.5), (true, 0.6)] {
                out.push((town, Clause::Procedure(ProcedureDef {
                    constitutional, proposers: vec![Proposer::Initiative { franchise: "is_adult".into(), signatures: 0.1 }],
                    steps: vec![Step::Referendum { franchise: "is_adult".into(), weight: "1".into(), threshold, turnout: 0.25 }], veto: None,
                })));
            }
            for o in vacated {
                let o = w.polity.office(*o);
                let open = Selection::Election { method: VoteMethod::Plurality, franchise: "is_adult".into(), weight: "1".into(), candidacy: "is_adult".into() };
                out.push((o.jur, Clause::Office(OfficeDef { powers: without_decree(&o.def.powers), selection: open, term_days: DAYS_PER_YEAR, holder: String::new(), ..o.def.clone() })));
            }
        }
    }
    out
}

/// The office among those vacated that carries most.
fn chief_office(w: &World, vacated: &[OfficeId]) -> Option<OfficeId> {
    vacated.iter().copied().max_by_key(|o| { let d = &w.polity.office(*o).def; (d.powers.contains(&Power::Decree) as usize, d.powers.len(), std::cmp::Reverse(o.0)) })
}

/// What a settlement holds for the leader on its face, with no forecast to
/// go by: what the place it leaves them is worth to them, and - as far as
/// they care for kin, neighbours and fair dealing - what it is worth to
/// others to have a hand in their own government.
pub(super) fn direct_stake(w: &World, leader: PersonId, vacated: &[OfficeId], choice: Settlement) -> f32 {
    let Some(chief) = chief_office(w, vacated) else { return 0.0 };
    let pr = w.person(leader).prefs;
    let Some(info) = seat_info(w, SeatRef::Office(chief)) else { return 0.0 };
    let lesser = SeatInfo { powers: without_decree(&info.powers), ..info.clone() };
    let shared = pr[Pref::Community] + 0.5 * pr[Pref::Family];
    match choice {
        // Sole rule: the whole office, and the next crowd's anger with it.
        Settlement::Rule => office_worth(w, leader, SeatRef::Office(chief)) - 0.3 * (1.0 - pr[Pref::Risk]),
        Settlement::Council => 0.7 * worth_base(w, leader, &lesser) + 0.3 * shared + 0.2 * pr[Pref::Fairness],
        Settlement::Plebiscite => 0.4 * worth_base(w, leader, &lesser) + 0.35 * shared + 0.25 * pr[Pref::Fairness] + 0.1 * pr[Pref::Autonomy] - 0.15 * pr[Pref::Leisure],
        Settlement::Stand => 0.0,
    }
}

/// The leader's own reading of a settlement against leaving things alone:
/// the forecast as they perceive it if one is to be had and has anything to say
/// about them and theirs, otherwise their direct stake.
fn settlement_value(w: &mut World, leader: PersonId, vacated: &[OfficeId], choice: Settlement) -> f32 {
    if choice == Settlement::Stand { return 0.0; }
    let change = match choice {
        Settlement::Rule => Change::Many(vacated.iter().map(|o| Change::Seat(*o, Some(Actor::Person(leader)))).collect()),
        _ => Change::Many(settlement_clauses(w, leader, vacated, choice).into_iter().map(|(j, c)| {
            let mut s = Statute::draft("Settlement", vec![c]);
            s.jurisdiction = if j == w.polity.town { String::new() } else { w.polity.jur(j).name.clone() };
            Change::Enact(s)
        }).collect()),
    };
    if let Some(f) = forecast::try_forecast_together(w, &change) {
        let v: f32 = draft::care_set(w, leader).iter().map(|(q, wt)| wt * f.of(*q)).sum();
        if v != 0.0 { return decide::perceive(w, leader, v); }
    }
    direct_stake(w, leader, vacated, choice)
}

/// The leader settles the constitution by their own interests: of the
/// courses open, the one they judge best for what they care about - and none
/// that they judge worse than leaving things as they stand.
pub(super) fn choose_settlement(w: &mut World, leader: PersonId, vacated: &[OfficeId]) -> Settlement {
    if w.polity.player.possessing == Some(leader) {
        // The player, living as the leader, takes power; what they then do with it is theirs to decide.
        return Settlement::Rule;
    }
    let mut best = (Settlement::Stand, 0.0);
    for choice in [Settlement::Rule, Settlement::Council, Settlement::Plebiscite] {
        let v = settlement_value(w, leader, vacated, choice);
        if v > best.1 { best = (choice, v); }
    }
    best.0
}

pub(super) fn apply_settlement(w: &mut World, leader: PersonId, vacated: &[OfficeId], choice: Settlement) {
    match choice {
        Settlement::Rule => for o in vacated { super::seat(w, *o, Some(Actor::Person(leader)), "raised up by the rising"); },
        Settlement::Stand => for o in vacated { super::selection::fill_office_now(w, *o); },
        _ => {
            // Procedures first, so that offices answering to the Council find it there.
            let mut clauses = settlement_clauses(w, leader, vacated, choice);
            clauses.sort_by_key(|(_, c)| match c { Clause::Body(_) => 0, Clause::Procedure(_) => 1, _ => 2 });
            for (jur, c) in clauses {
                match c {
                    Clause::Body(d) => { super::apply_body(w, jur, &d, None); }
                    Clause::Procedure(d) => super::apply_procedure(w, jur, &d),
                    Clause::Office(d) => { super::apply_office(w, jur, &d, None); }
                    _ => {}
                }
            }
        }
    }
}

/// The government held. Its commander punishes the ringleaders as far as the
/// statutes allow: if no statute forbids protest, there is nothing to punish them under.
fn suppress(w: &mut World, rebels: &[PersonId]) {
    let commander = w.polity.offices.iter().find(|o| !o.abolished && o.holder.is_some() && o.def.powers.contains(&Power::Command)).and_then(|o| o.holder);
    let Some(commander) = commander else { return };
    let rule = w.active_clauses().find_map(|(s, _, c)| match c { Clause::Conduct(k) if k.mode == Mode::Forbid && k.action == Action::Protest => Some((s.id, s.title.clone(), k.sanction.clone())), _ => None });
    let mut ring: Vec<(PersonId, f32)> = rebels.iter().map(|r| (*r, rebels.iter().filter(|q| *q != r).map(|q| decide::regard(w, *q, *r)).sum::<f32>())).collect();
    ring.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal).then(a.0.cmp(&b.0)));
    let ring: Vec<PersonId> = ring.into_iter().take(3).map(|(p, _)| p).collect();
    let Some((sid, title, sanction)) = rule else {
        w.chronicle_about("unrest", "No statute forbids protest, so the ringleaders could be charged with nothing and went home.", ring, None);
        return;
    };
    let mut punished = Vec::new();
    for r in ring {
        if !w.person(r).present { continue; }
        let fine = scope::person_num(w, &sanction.fine, r, 0.0).max(0.0);
        let by = match commander {
            Actor::Person(c) => {
                // A townsperson in command decides for themselves whether to go through with it.
                let severity = decide::sanction_cost(w, r, &sanction, fine);
                if w.polity.player.possessing != Some(c) && !decide::would_enforce(w, c, r, sid, 0.0, 0.0, 0.0, severity) { continue; }
                Some(c)
            }
            Actor::Player => None,
        };
        enforce::punish(w, r, sid, &sanction, fine, "leading the rising", by);
        punished.push(r);
    }
    if punished.is_empty() {
        w.chronicle("unrest", format!("{} chose not to punish the ringleaders.", super::constitution::cap(&actor_name(w, commander))));
    } else {
        let names = punished.iter().map(|p| w.person(*p).full_name()).collect::<Vec<_>>().join(", ");
        let mut persons = punished.clone();
        persons.extend(actor_persons(commander));
        w.chronicle_about("unrest", format!("On the order of {}, the ringleaders were punished under \"{title}\": {names}.", actor_name(w, commander)), persons, Some(sid));
    }
}
