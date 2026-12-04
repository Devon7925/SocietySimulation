//! The words people use about their own day: the line that says what they are doing, the passing thought, the
//! diary. All of it is built from the person's actual situation and the codex's own phrasing (`Practice::did`,
//! `Practice::doing`, names), and none of it is written inside a forecast.
use super::menu::hash01;
use super::Mark;
use crate::codex::{Practice, Venue};
use crate::economy::Opening;
use crate::types::*;

/// A choice among `n` wordings that varies by person and moment without drawing on the world's random stream.
pub fn vary(w: &World, p: PersonId, n: usize) -> usize { ((hash01(p.0, w.slot, 0x77) * n as f32) as usize).min(n.max(1) - 1) }

fn cap(s: &str) -> String { let mut c = s.chars(); match c.next() { Some(f) => f.to_uppercase().collect::<String>() + c.as_str(), None => String::new() } }

/// How a place is spoken of: a building by its name, the open places by theirs.
pub fn place_label(w: &World, place: PlaceId) -> String {
    match w.places.get(place.ix()) { Some(pl) => pl.name.clone(), None => "somewhere".to_string() }
}

/// The line shown while someone does a practice: the codex's own "doing", with the place put in.
pub fn doing_line(w: &World, p: PersonId, pr: &Practice, place: PlaceId, host: Option<PersonId>) -> String {
    let templated = pr.doing.contains("{place}");
    // At home or wherever they stand, the codex's line as it is (one copy, no formatting).
    if !templated && host.is_none() && matches!(pr.venue, Venue::Home | Venue::Anywhere) { return pr.doing.clone(); }
    let here: &str = if w.home_of(p) == Some(place) { "home" } else { w.places.get(place.ix()).map(|x| x.name.as_str()).unwrap_or("somewhere") };
    let mut s = String::with_capacity(pr.doing.len() + here.len() + 24);
    if templated { s.push_str(&pr.doing.replace("{place}", here)); } else { s.push_str(&pr.doing); }
    if let Some(h) = host.and_then(|h| w.persons.get(h.ix())) { s.push_str(", calling on "); s.push_str(&h.name); s.push(' '); s.push_str(&h.surname); }
    else if !templated && !matches!(pr.venue, Venue::Home | Venue::Anywhere) { s.push_str(" at "); s.push_str(here); }
    s
}

pub fn at_home_line(w: &World, p: PersonId) -> String {
    let age = w.age(p);
    let opts: &[&str] = if age < 12.0 { &["Playing at home", "Under everyone's feet at home", "Amusing themselves at home"] }
        else if w.is_night() { &["Up late at home", "Sitting up at home"] }
        else { &["About the house", "Pottering at home", "Seeing to things at home", "Sitting at home"] };
    opts[vary(w, p, opts.len())].to_string()
}

pub fn work_line(w: &World, _p: PersonId, e: &Engagement) -> String {
    let firm = w.firms.get(e.firm.ix()).map(|f| f.name.as_str()).unwrap_or("work");
    if e.owner { format!("Running {firm}") } else { format!("At work as {} {} for {firm}", article(w.codex.role_of(e.skill)), w.codex.role_of(e.skill)) }
}

fn article(s: &str) -> &'static str { if s.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" } }

fn note(w: &mut World, p: PersonId, kind: &str, text: String) { if !w.is_fork() { w.note(p, kind, text); } }
fn think(w: &mut World, p: PersonId, text: String) { if !w.is_fork() { w.persons[p.ix()].thought = text; } }

pub fn work_note(w: &mut World, p: PersonId, firm: FirmId) {
    if w.is_fork() || vary(w, p, 4) != 0 { return; }
    let name = w.firms.get(firm.ix()).map(|f| f.name.clone()).unwrap_or_default();
    let t = ["Another day's work ahead.", "Off to work.", "Back to it."][vary(w, p, 3)];
    think(w, p, format!("{t} {name} will not run itself."));
}

pub fn gig_note(w: &mut World, p: PersonId, paid: f32) {
    if w.is_fork() { return; }
    let coin = w.codex.culture.coin.clone();
    note(w, p, "work", format!("Paid {paid:.1} {coin} for a day's hire."));
}

pub fn barred(w: &mut World, p: PersonId) {
    if w.is_fork() { return; }
    let Some((sid, _)) = w.persons[p.ix()].mind.barred else { return };
    let t = w.statute(sid).map(|s| s.title.clone()).unwrap_or_else(|| "the law".into());
    think(w, p, [format!("\"{t}\" stands in my way."), format!("I had a mind to, but \"{t}\" says no.")][vary(w, p, 2)].clone());
}

pub fn turned_away(w: &mut World, p: PersonId, practice: PracticeId) {
    if w.is_fork() { return; }
    let name = w.codex.practice(practice).name.clone();
    think(w, p, format!("No {name} to be had today."));
}

/// Now and then, a line in the diary for something done: the codex's own phrasing, with whom.
pub fn practice_note(w: &mut World, p: PersonId, practice: PracticeId, host: Option<PersonId>) {
    let pr = w.codex.practice(practice);
    let notable = pr.rite || host.is_some() || matches!(pr.venue, Venue::At(_) | Venue::Outdoors | Venue::Visit) || pr.teaches.is_some();
    // Not every one: a diary keeps the days apart, not every hour of them.
    if !notable || w.is_fork() || hash01(p.0, w.slot, 0x5e) > 0.2 { return; }
    let loc = w.persons[p.ix()].loc;
    let hh = w.persons[p.ix()].household;
    let mut with: Vec<String> = Vec::new();
    if let Some(h) = host { with.push(w.persons[h.ix()].name.clone()); }
    // Who else was there whom they know (bounded by a few looks).
    let me = &w.persons[p.ix()];
    for o in w.people_at(loc).iter().take(30) {
        if with.len() >= 2 || *o == p || Some(*o) == host { continue; }
        if me.affinity(*o) > 0.15 || w.persons[o.ix()].household == hh { with.push(w.persons[o.ix()].name.clone()); }
    }
    let at = if matches!(pr.venue, Venue::At(_) | Venue::Outdoors) && !pr.did.contains(" at ") { format!(" at {}", place_label(w, loc)) } else { String::new() };
    let did = cap(&pr.did);
    let text = match with.len() { 0 => format!("{did}{at}."), 1 => format!("{did}{at} with {}.", with[0]), _ => format!("{did}{at} with {} and {}.", with[0], with[1]) };
    let kind = if pr.rite { "family" } else { "leisure" };
    note(w, p, kind, text);
}

pub fn bought(w: &mut World, p: PersonId, good: GoodId, qty: f32, firm: FirmId) {
    if w.is_fork() || hash01(p.0, w.slot, 0x62) > 0.5 { return; }
    let (g, unit) = (w.codex.good(good).name.clone(), w.codex.good(good).unit.clone());
    let f = w.firms.get(firm.ix()).map(|f| f.name.clone()).unwrap_or_default();
    note(w, p, "money", format!("Bought {qty:.1} {unit} of {g} from {f}."));
}
pub fn not_bought(w: &mut World, p: PersonId, good: GoodId, firm: FirmId) {
    if w.is_fork() { return; }
    let g = w.codex.good(good).name.clone();
    let f = w.firms.get(firm.ix()).map(|f| f.name.clone()).unwrap_or_default();
    think(w, p, format!("Went to {f} for {g} and came away with none."));
}
pub fn caught(w: &mut World, p: PersonId) {
    note(w, p, "crime", "Caught with my hand where it should not have been, and chased off.".to_string());
}
pub fn stole(w: &mut World, p: PersonId, from: Mark, taken: f32) {
    if w.is_fork() { return; }
    let coin = w.codex.culture.coin.clone();
    let whom = match from { Mark::Firm(f) => w.firms.get(f.ix()).map(|f| f.name.clone()).unwrap_or_default(), Mark::Household(h) => format!("the {} house", w.households[h.ix()].name), Mark::Person(o) => w.persons[o.ix()].full_name() };
    note(w, p, "crime", format!("Took what was not mine from {whom}: {taken:.1} {coin}'s worth. Nobody saw."));
    think(w, p, "Needs must.".to_string());
}
pub fn was_robbed(w: &mut World, v: PersonId, from: Mark, value: f32) {
    if w.is_fork() { return; }
    let coin = w.codex.culture.coin.clone();
    let line = match from {
        Mark::Household(_) => format!("Someone has been in the house: {value:.1} {coin}'s worth gone."),
        Mark::Person(_) => format!("My purse is lighter by {value:.1} {coin}. Robbed in the crowd."),
        Mark::Firm(_) => format!("Goods gone from the shop: {value:.1} {coin}'s worth."),
    };
    note(w, v, "crime", line);
    think(w, v, ["Nothing is safe any more.", "Who would do such a thing?", "I shall bar the door from now on."][vary(w, v, 3)].to_string());
}
pub fn hired(w: &mut World, p: PersonId, o: &Opening) {
    if w.is_fork() { return; }
    let f = w.firms.get(o.firm.ix()).map(|f| f.name.clone()).unwrap_or_default();
    let coin = w.codex.culture.coin.clone();
    note(w, p, "work", format!("Taken on at {f} as {} {}, {:.1} {coin} an hour.", article(w.codex.role_of(o.skill)), w.codex.role_of(o.skill), o.wage));
}
pub fn no_work(w: &mut World, p: PersonId) {
    if w.is_fork() { return; }
    think(w, p, ["Nobody wants a pair of hands today.", "Asked all round. Nothing.", "There must be work somewhere."][vary(w, p, 3)].to_string());
}
pub fn housed(w: &mut World, p: PersonId) {
    if w.is_fork() { return; }
    let h = w.persons[p.ix()].household;
    let line = match w.households[h.ix()].housing {
        Housing::Unit { .. } => "Found a place of our own.".to_string(),
        Housing::Nightly { .. } => "A room for the night, at least.".to_string(),
        Housing::Guest { host, .. } => format!("The {} household will put us up.", w.households[host.ix()].name),
        Housing::Rough => return,
    };
    note(w, p, "home", line);
}
pub fn nobody_home(w: &mut World, p: PersonId) { think(w, p, "Nobody was in.".to_string()); }
pub fn refused(w: &mut World, p: PersonId, host: PersonId) {
    if w.is_fork() { return; }
    let n = w.persons[host.ix()].name.clone();
    note(w, p, "hardship", format!("Asked {n} for something to eat. They had nothing to spare."));
}
pub fn given_food(w: &mut World, p: PersonId, host: PersonId, q: f32) {
    if w.is_fork() { return; }
    let (n, me) = (w.persons[host.ix()].full_name(), w.persons[p.ix()].full_name());
    note(w, p, "hardship", format!("{n} gave us food ({q:.1}). We had nothing."));
    note(w, host, "kindness", format!("Gave {me} something to eat; they had none."));
}

/// A passing thought from whatever weighs most just now.
pub fn muse(w: &mut World, p: PersonId) {
    if w.is_fork() { return; }
    let per = &w.persons[p.ix()];
    let h = &w.households[per.household.ix()];
    let mut lv = [0.0; N_WANT];
    for want in ALL_WANTS { lv[want as usize] = super::want_now(w, p, want); }
    let v = vary(w, p, 3);
    let adult = w.is_adult(p);
    let text: String = if lv[Want::Sustenance as usize] < 20.0 {
        ["My stomach aches.", "I cannot think of anything but food.", "When did I last eat properly?"][v].into()
    } else if h.housing == Housing::Rough && adult {
        ["No roof over us. That is what it has come to.", "I would give a great deal for a door to close behind me.", "Another night out of doors ahead."][v].into()
    } else if lv[Want::Health as usize] < 40.0 {
        ["I feel poorly.", "This sickness is not lifting.", "Every step is an effort today."][v].into()
    } else if lv[Want::Rest as usize] < 20.0 {
        ["I am worn out.", "My legs are lead.", "I could sleep standing up."][v].into()
    } else if lv[Want::Safety as usize] < 30.0 {
        ["I do not feel safe in my own street.", "I keep looking over my shoulder.", "Thieves about. I can feel it."][v].into()
    } else if adult && h.money < w.stats.cost_of_living * h.members.len().max(1) as f32 {
        ["We are down to our last coins.", "The purse is nearly empty.", "I count the coins twice and there are no more of them."][v].into()
    } else if adult && per.jobs.is_empty() && w.age(p) < ELDER_AGE {
        ["Another day without work.", "Somebody in this town must need a pair of hands.", "No work, and the savings will not last."][v].into()
    } else if lv[Want::Company as usize] < 30.0 && !per.friends.is_empty() {
        let f = per.friends.iter().fold(per.friends[0], |a, b| if b.affinity > a.affinity { *b } else { a });
        let name = w.persons[f.id.ix()].name.clone();
        [format!("It is too long since I saw {name}."), format!("I should call on {name}."), "I have kept too much to myself lately.".to_string()][v].clone()
    } else if lv[Want::Diversion as usize] < 30.0 {
        ["All work and no cheer.", "I want something to look forward to.", "The days run together."][v].into()
    } else if per.wellbeing.total > 0.25 {
        ["Things are going well enough for us.", "I have little to complain of.", "A good season, this."][v].into()
    } else if per.wellbeing.total < -0.15 {
        ["It was easier once than it is now.", "I do not know how much longer we can go on like this.", "Something has to change."][v].into()
    } else {
        ["One day much like another.", "There is always something wanting doing.", "We get by."][v].into()
    };
    w.persons[p.ix()].thought = text;
}

/// Lines written at the close of the day: pay, going to bed hungry, a thought.
pub fn evening_notes(w: &mut World) {
    if w.is_fork() { return; }
    let median = w.stats.median_wage.max(0.1);
    let coin = w.codex.culture.coin.clone();
    for i in 0..w.persons.len() {
        let p = PersonId(i as u32);
        if !w.persons[i].present { continue; }
        muse(w, p);
        let per = &w.persons[i];
        let (wage, last, avg_s) = (per.income.wage, per.mind.last_pay, if per.mind.ticks > 0 { per.mind.sums[Want::Sustenance as usize] / per.mind.ticks as f32 } else { 50.0 });
        if wage > 0.05 {
            let changed = last <= 0.05 || (wage - last).abs() > 0.1 * last;
            if changed || hash01(p.0, w.slot, 0x99) < 0.15 {
                // (The firm's own tally of today's slots may already be cleared: the day's toil as they lived it.)
                let hours = per.work.slots_today.iter().map(|(_, s)| *s as f32).sum::<f32>().max(per.mind.toil as f32) / SLOTS_PER_HOUR as f32;
                let view = if hours > 0.0 && wage / hours < median * 0.8 { " Less than most earn here." } else if hours > 0.0 && wage / hours > median * 1.2 { " Better than most are paid." } else { "" };
                let text = if hours >= 0.5 { format!("Paid {wage:.1} {coin} for {hours:.0} hours' work.{view}") } else { format!("Paid {wage:.1} {coin}.") };
                w.note(p, "money", text);
            }
            w.persons[i].mind.last_pay = wage;
        }
        if avg_s < 25.0 { w.note(p, "hardship", ["Hungry all day.", "To bed hungry again.", "Little to eat today."][vary(w, p, 3)].to_string()); }
    }
}
