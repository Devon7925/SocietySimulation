//! A person's days as lines, for reading whether a life feels real: the hour, what they were doing, where, with
//! whom, and how their wants stood before and after. Runs the world forward to do it.
use crate::types::*;

const ABBR: [&str; N_WANT] = ["food", "rest", "comp", "fun", "health", "comf", "stand", "safe", "intim"];

fn clock(slot: u32) -> String { let s = slot % SLOTS_PER_DAY; format!("{:02}:{:02}", s / 4, (s % 4) * 15) }

fn wants(w: &World, p: PersonId) -> [f32; N_WANT] { let mut v = [0.0; N_WANT]; for x in ALL_WANTS { v[x as usize] = super::want_now(w, p, x); } v }

/// Who is with them: those of their household or their friends at the same place, by name; else how many others.
fn company(w: &World, p: PersonId, place: PlaceId) -> String {
    let me = &w.persons[p.ix()];
    let here = w.people_at(place);
    let mut names: Vec<String> = Vec::new();
    for o in here.iter().take(60) {
        if *o == p { continue; }
        let x = &w.persons[o.ix()];
        if x.household == me.household || me.affinity(*o) > 0.12 { if names.len() < 3 { names.push(x.name.clone()); } }
    }
    let others = here.len().saturating_sub(1 + names.len());
    match (names.is_empty(), others) {
        (true, 0) => String::new(),
        (true, n) => format!(" (among {n})"),
        (false, 0) => format!(" with {}", names.join(", ")),
        (false, n) => format!(" with {} and {n} more", names.join(", ")),
    }
}

/// Describe a person in a few lines: who they are, their household and roof, their work, what they are like.
pub fn header(w: &World, p: PersonId) -> String {
    let per = &w.persons[p.ix()];
    let h = &w.households[per.household.ix()];
    let age = per.age_on(w.day());
    let roof = match h.housing {
        Housing::Unit { unit } => { let tenure = match w.units[unit.ix()].tenure { Tenure::Lease { rent, .. } => format!("leased at {rent:.1}/day"), _ => "owned".into() }; format!("{} ({tenure})", w.place(w.unit_place(unit)).name) }
        Housing::Guest { host, .. } => format!("guests of the {} household at {}", w.households[host.ix()].name, w.home_place_of(host).map(|x| w.place(x).name.clone()).unwrap_or_else(|| "nowhere".into())),
        Housing::Nightly { unit } => format!("a room by the night at {}", w.place(w.unit_place(unit)).name),
        Housing::Rough => "sleeping rough".into(),
    };
    let mut s = format!("{} {}, {:.0}, of the {} household ({} people), {}; purse {:.1} {}\n", per.name, per.surname, age, h.name, h.members.len(), roof, h.money, w.codex.culture.coin);
    if per.jobs.is_empty() { s += "  no engagements\n"; }
    for e in &per.jobs {
        let (from, slots) = e.terms.hours();
        let days: String = (0..7).map(|d| if e.terms.works_on(w.day() - w.weekday() as i32 + d) { 'x' } else { '.' }).collect();
        let kind = match e.terms { Terms::Standing { .. } => "standing", Terms::Seasonal { .. } => "seasonal", Terms::Casual { .. } => "casual" };
        s += &format!("  {} {} at {}: {}-{} [{days}] {kind}, {:.2}/h{}\n", if e.owner { "owner," } else { "" }, w.codex.role_of(e.skill), w.firms[e.firm.ix()].name, clock(from as u32), clock(from as u32 + slots as u32), e.wage, if e.owner { " (lives on the profit)" } else { "" });
    }
    let pr = &per.prefs;
    s += &format!("  temperance {:.2} sociability {:.2} leisure {:.2} diligence {:.2} conformity {:.2} continuity {:.2} esteem {:.2} security {:.2} risk {:.2}\n",
        pr[Pref::Temperance], pr[Pref::Sociability], pr[Pref::Leisure], pr[Pref::Diligence], pr[Pref::Conformity], pr[Pref::Continuity], pr[Pref::Esteem], pr[Pref::Security], pr[Pref::Risk]);
    let (bed, rise) = super::plan::own_night(w, p);
    s += &format!("  keeps {:02.0}:{:02.0} to {:02.0}:{:02.0} as night; {} friends; shortlist: {}\n", bed.floor(), bed.fract() * 60.0, rise.floor(), rise.fract() * 60.0, per.friends.len(),
        per.mind.menu.iter().filter(|e| !e.kit_missing).map(|e| w.codex.practice(e.practice).name.clone()).collect::<Vec<_>>().join("; "));
    s
}

/// Run the world forward `days` days, writing down each thing `p` does. The world is changed (it has lived those
/// days). The owner reads these to judge whether lives feel real.
pub fn trace(w: &mut World, p: PersonId, days: u32) -> String {
    if p.ix() >= w.persons.len() { return "nobody of that number".into(); }
    let mut out = header(w, p);
    let end = w.slot + days * SLOTS_PER_DAY;
    let diary_from = w.persons[p.ix()].diary.len();
    let mut seg: Option<(u32, String, PlaceId, [f32; N_WANT], String)> = None;
    let mut day_shown = -1;
    let mut diary_seen = diary_from;
    let fmt_wants = |a: &[f32; N_WANT], b: &[f32; N_WANT]| -> String {
        let mut s = String::new();
        for k in 0..N_WANT {
            if (b[k] - a[k]).abs() >= 3.0 { s += &format!(" {} {:.0}>{:.0}", ABBR[k], a[k], b[k]); }
        }
        s
    };
    while w.slot < end && w.persons[p.ix()].present {
        if w.day() != day_shown {
            day_shown = w.day();
            let rest = if w.is_rest_day() { ", a day of rest" } else { "" };
            let season = w.season_def().map(|s| s.name.clone()).unwrap_or_default();
            let lv = wants(w, p);
            out += &format!("-- day {} ({}{rest}, {season}); wants: {}\n", w.day() + 1, w.weekday_name(), ABBR.iter().zip(lv.iter()).map(|(a, v)| format!("{a} {v:.0}")).collect::<Vec<_>>().join(" "));
        }
        crate::engine::step(w);
        let per = &w.persons[p.ix()];
        let key_doing = if per.travel.is_some() { format!("walking to {}", w.place(per.travel.unwrap().to).name) } else { per.doing.clone() };
        let started = if per.travel.is_some() { per.travel.unwrap().depart } else { per.mind.began };
        let changed = match &seg { None => true, Some((s, d, pl, _, _)) => *s != started || *d != key_doing || *pl != per.loc };
        if changed {
            let now = wants(w, p);
            if let Some((s, d, pl, before, with)) = seg.take() {
                let place = if w.home_of(p) == Some(pl) { "home".to_string() } else { w.place(pl).name.clone() };
                let what = if d.is_empty() { format!("{:?}", w.persons[p.ix()].activity) } else { d };
                out += &format!("  {}-{}  {:<48} @ {}{}{}\n", clock(s), clock(started.min(w.slot)), what, place, with, fmt_wants(&before, &now));
            }
            let per = &w.persons[p.ix()];
            let loc = per.loc;
            seg = Some((started.min(w.slot), key_doing, loc, now, company(w, p, loc)));
        }
        // Diary lines as they are written.
        let dl = w.persons[p.ix()].diary.len();
        if dl > diary_seen {
            for e in &w.persons[p.ix()].diary[diary_seen.min(dl)..] { out += &format!("      diary {}: {}\n", clock(e.slot), e.text); }
            diary_seen = dl;
        }
    }
    let per = &w.persons[p.ix()];
    out += &format!("  (thinking: \"{}\")  wellbeing {:.2} trust {:.2} purse {:.1}\n", per.thought, per.wellbeing.total, per.trust, w.households[per.household.ix()].money);
    out
}
