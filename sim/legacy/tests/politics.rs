//! The town's politics, run whole: what a forecast is worth, what an elected
//! council does with the right to make laws, and what a hated law or an
//! oppressive bundle of them brings. Each test runs a generated town for some
//! weeks; none asserts an outcome the rules were told to produce, only the
//! broad shape of what people in the town do.
use society::forecast::{self, Change};
use society::polity::{Actor, BillKind};
use society::statute::*;
use society::types::*;
use society::{engine, gov, law, worldgen};

fn draft(title: &str, clauses: Vec<Clause>) -> Statute {
    let mut s = Statute::draft(title, clauses);
    s.summary = title.to_string();
    s
}
fn ban(action: Action, when: &str) -> Clause {
    Clause::Conduct(Conduct { label: "ban".into(), mode: Mode::Forbid, action, who: "true".into(), when: when.into(), place: String::new(), hours_per_week: 0.0, sanction: Sanction { fine: "8".into(), ..Default::default() } })
}
fn ale_ban() -> Statute { draft("A ban on ale", vec![ban(Action::Consume, "good == \"ale\"")]) }
/// The Sovereign decrees it, as the player would.
fn decree(w: &mut World, s: Statute) { gov::introduce(w, s, Actor::Player, BillKind::Enact, None).expect("the Sovereign may decree"); }
/// An elected council of five that alone makes the laws.
fn council() -> Statute {
    let open = Selection::Election { method: VoteMethod::Plurality, franchise: "is_adult".into(), weight: "1".into(), candidacy: "is_adult".into() };
    draft("The Council", vec![
        Clause::Body(BodyDef { name: "Council".into(), seats: 5, selection: open, term_days: 56, salary: 1.0, eligibility: "is_adult".into(), by_ward: false }),
        Clause::Procedure(ProcedureDef { constitutional: false, proposers: vec![Proposer::Body { name: "Council".into() }], steps: vec![Step::Body { name: "Council".into(), threshold: 0.5 }], veto: None }),
    ])
}
fn in_force<'a>(w: &'a World, title: &str) -> Option<&'a Statute> { w.statutes.iter().find(|s| s.is_active() && s.title == title) }
fn chronicled(w: &World, text: &str) -> bool { w.chronicle.iter().any(|c| c.text.contains(text)) }
fn adults_delta(w: &World, f: &forecast::Forecast) -> (f32, f32) {
    let adults = w.present_adults();
    let n = adults.len() as f32;
    let mean = adults.iter().map(|p| f.of(*p)).sum::<f32>() / n;
    let sd = (adults.iter().map(|p| (f.of(*p) - mean).powi(2)).sum::<f32>() / n).sqrt();
    (mean, sd)
}

/// Two futures that differ by nothing that matters must come out nearly the
/// same for everybody: a forecast is the difference the change makes, not
/// the difference between two rolls of the dice.
#[test]
fn a_forecast_of_nothing_is_nearly_nothing() {
    let mut w = worldgen::generate(1);
    engine::run_days(&mut w, 20);
    w.settings.forecast = ForecastMode::Fork { horizon_days: 21, samples: 1 };
    let nothing = draft("Nothing", vec![Clause::Declaration { text: "Nothing changes.".into(), rename_town: String::new() }]);
    let f = forecast::forecast(&w, &Change::Enact(nothing.clone()));
    let (mean, sd) = adults_delta(&w, &f);
    assert!(mean.abs() < 0.015, "a law that does nothing moved the town's wellbeing by {mean}");
    assert!(sd < 0.05, "a law that does nothing scattered people's fortunes by {sd}");
    // And the same question asked twice has the same answer.
    let again = forecast::forecast(&w, &Change::Enact(nothing));
    assert_eq!(f.delta, again.delta);
    // Something that does matter stands clear of that: a tithe of two-thirds is forecast to hurt nearly everyone.
    let heavy = draft("The Great Tithe", vec![Clause::Levy(Levy { label: "great tithe".into(), base: LevyBase::Income, rate: "0.567".into(), who: "true".into(), good: None, evasion_fine_multiple: 2.0, evasion_jail_days: 0.0 })]);
    let g = forecast::forecast(&w, &Change::Enact(heavy));
    assert!(g.summary.mean_delta < -0.02 && g.summary.share_worse > 0.6 && g.summary.share_better < 0.1, "{:?}", g.summary);
}

/// Forecasts taken while the town sleeps are set against one run of the
/// unchanged town, not one each.
#[test]
fn a_nights_forecasts_share_one_baseline() {
    let mut w = worldgen::generate(3);
    engine::run_days(&mut w, 10);
    while w.slot_of_day() != 1 { engine::step(&mut w); }
    let before = w.forecast.forks_run;
    let first = forecast::try_forecast(&mut w, &Change::Enact(ale_ban())).expect("there is budget for it");
    assert_eq!(w.forecast.forks_run - before, 2);
    engine::step(&mut w);
    let curfew = draft("A curfew", vec![ban(Action::BeOutside, "is_night")]);
    forecast::try_forecast(&mut w, &Change::Enact(curfew)).expect("there is budget for it");
    assert_eq!(w.forecast.forks_run - before, 3, "the second forecast of the night ran its own baseline");
    // Asked again the same day, the first costs nothing and says the same.
    let again = forecast::try_forecast(&mut w, &Change::Enact(ale_ban())).unwrap();
    assert_eq!(w.forecast.forks_run - before, 3);
    assert_eq!(first.delta, again.delta);
}

/// A town handed to an elected council is still a town a hundred and forty
/// days on: its members pass laws that suit them, but not a stack of them,
/// and nobody is driven into the streets.
#[test]
fn a_council_governs_without_wrecking_the_town() {
    let mut w = worldgen::generate(1);
    law::enact(&mut w, council(), "founding charter");
    let founded = w.present().len();
    engine::run_days(&mut w, 140);
    assert_eq!(w.gov.unrest.risings, 0);
    assert!(w.present().len() * 10 >= founded * 8, "the town has shrunk from {founded} to {}", w.present().len());
    assert!(w.stats.mean_wellbeing > 0.15, "mean wellbeing {}", w.stats.mean_wellbeing);
    // The council has sat and has done something - and the book is still short enough to read.
    assert!(!w.polity.bills.is_empty());
    let book: Vec<&Statute> = w.statutes.iter().filter(|s| s.is_active()).collect();
    assert!(book.len() <= 10, "{} statutes in force", book.len());
    // One statute on a matter: no two in force pay the same people or tax the same base of the same people.
    let mut matters: Vec<String> = Vec::new();
    for s in &book {
        for c in &s.clauses {
            let m = match c { Clause::Transfer(t) => format!("pay {}", t.who), Clause::Levy(l) => format!("tax {:?} {}", l.base, l.who), Clause::Price(p) => format!("price {:?} {}", p.target, p.max.is_empty()), _ => continue };
            assert!(!matters.contains(&m), "two statutes in force on the same matter ({m}): {:?}", book.iter().map(|s| &s.title).collect::<Vec<_>>());
            matters.push(m);
        }
    }
    assert!(book.iter().all(|s| !s.title.ends_with(')') || s.title.ends_with("(amended)")), "{:?}", book.iter().map(|s| &s.title).collect::<Vec<_>>());
}

/// The same seed gives the same town, legislators, forecasts and all.
#[test]
fn a_town_under_a_council_is_deterministic() {
    let run = || {
        let mut w = worldgen::generate(5);
        law::enact(&mut w, council(), "founding charter");
        engine::run_days(&mut w, 45);
        (w.stats.population, w.stats.treasury.to_bits(), w.stats.mean_wellbeing.to_bits(), w.forecast.forks_run, w.polity.bills.len(), w.chronicle.len())
    };
    assert_eq!(run(), run());
}

/// One hated law, decreed and enforced: people break it, grumble, and stand
/// in the plaza against that law by name - and the town does not rise.
#[test]
fn a_ban_on_ale_brings_evasion_and_protest_not_a_rising() {
    let mut w = worldgen::generate(1);
    engine::run_days(&mut w, 28);
    let trust = w.stats.trust;
    decree(&mut w, ale_ban());
    engine::run_days(&mut w, 50);
    let ban = in_force(&w, "A ban on ale").expect("the ban still stands");
    assert!(ban.stats.offences > 50, "the ban was broken {} times", ban.stats.offences);
    assert!(ban.stats.approval < -0.2, "approval {}", ban.stats.approval);
    assert!(chronicled(&w, "stood in the plaza today against \"A ban on ale\""));
    assert!(w.stats.trust < trust);
    assert_eq!(w.gov.unrest.risings, 0, "one unpopular law brought the town out in revolt");
    assert!(in_force(&w, "The Common Peace").is_some() && in_force(&w, "The Tithe").is_some());
}

/// A tithe of two-thirds, a curfew and a ban on ale together are another
/// matter: the town rises, strikes what it holds against the government and
/// turns out whoever decreed it - and leaves alone the law against theft,
/// which nobody had a quarrel with.
#[test]
fn an_oppressive_bundle_brings_a_rising_that_strikes_what_it_hates() {
    let mut w = worldgen::generate(1);
    engine::run_days(&mut w, 28);
    decree(&mut w, ale_ban());
    decree(&mut w, draft("A curfew", vec![ban(Action::BeOutside, "is_night")]));
    decree(&mut w, draft("The Great Tithe", vec![Clause::Levy(Levy { label: "great tithe".into(), base: LevyBase::Income, rate: "0.567".into(), who: "true".into(), good: None, evasion_fine_multiple: 2.0, evasion_jail_days: 0.0 })]));
    engine::run_days(&mut w, 30);
    assert!(w.gov.unrest.risings >= 1 && w.gov.unrest.toppled >= 1, "risings {} toppled {}", w.gov.unrest.risings, w.gov.unrest.toppled);
    assert!(chronicled(&w, "Their quarrel is with \"The Great Tithe\""));
    assert!(in_force(&w, "The Great Tithe").is_none(), "the rebels left the great tithe standing");
    assert!(in_force(&w, "The Common Peace").is_some(), "the rebels struck the law against theft");
    assert!(w.polity.offices_of(Actor::Player).is_empty(), "whoever decreed it still holds office");
}
