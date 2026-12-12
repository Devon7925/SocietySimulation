//! The polity at the founding and the founding charter: the town, the Sovereign who alone makes law, a common
//! peace, a levy that pays for the founding agencies, a watch and clerks.
use crate::polity::Actor;
use crate::statute::*;
use crate::types::*;

pub const SOVEREIGN: &str = "Sovereign";

/// The town jurisdiction and its one office.
pub fn polity(w: &mut World, name: &str) -> JurId {
    let town = crate::gov::create_jurisdiction(w, name, None);
    let rule = ProcedureDef { constitutional: false, proposers: vec![Proposer::Office { name: SOVEREIGN.into() }], steps: vec![Step::Assent { office: SOVEREIGN.into() }], veto: None, matters: Vec::new() };
    crate::gov::apply_procedure(w, town, &rule);
    crate::gov::apply_procedure(w, town, &ProcedureDef { constitutional: true, ..rule });
    let def = OfficeDef {
        name: SOVEREIGN.into(), powers: vec![Power::Decree, Power::Command, Power::Pardon, Power::Judge, Power::Appoint], selection: Selection::Fixed, term_days: 0, term_limit: 0, salary: 0.0,
        eligibility: "is_adult".into(), holder: "player".into(), removal: Vec::new(), removal_by: Vec::new(), may_dissolve: Vec::new(), decree_matters: Vec::new(), regent: String::new(), serves_with: String::new(),
    };
    crate::gov::apply_office(w, town, &def, None);
    if w.polity.next_bill == 0 { w.polity.next_bill = 1; }
    town
}

/// The founding agencies as the charter writes them.
pub struct Agencies {
    pub watch: AgencyDef,
    pub clerks: AgencyDef,
}

/// The watch and the clerks for a town of so many, paid at about the founding wage, each with a daily budget that
/// covers its hands on the days they work.
pub fn agencies(w: &World, pop: u32) -> Agencies {
    let wage = (w.codex.base_wage * 1.15).max(0.01);
    let watch_staff = ((pop as f32 / 130.0).round() as u32).max(2);
    let clerk_staff = ((pop as f32 / 450.0).round() as u32).max(1);
    let wd = super::plan::working_days(&w.codex) as f32;
    let budget = |staff: u32, days: f32| staff as f32 * wage * 8.0 * days / 7.0 * 1.1;
    let town = w.town_name.clone();
    Agencies {
        watch: AgencyDef {
            name: format!("The {town} Watch"), budget: budget(watch_staff, wd), staff: watch_staff, wage, head: SOVEREIGN.into(), eligibility: "is_adult".into(),
            tasks: vec![Task::Enforce { fine_share: 0.0, bounty: 0.0, quota_per_week: 0.0, quota_penalty: 0.0, posts: "true".into(), shift: Shift::Split, mandate: Vec::new(), armed: true }],
        },
        clerks: AgencyDef { name: format!("The {town} Rolls"), budget: budget(clerk_staff, wd), staff: clerk_staff, wage, head: SOVEREIGN.into(), eligibility: "is_adult".into(), tasks: vec![Task::Clerk] },
    }
}

fn charter(title: &str, summary: &str, clauses: Vec<Clause>) -> Statute {
    let mut s = Statute::draft(title, clauses);
    s.summary = summary.to_string();
    s.text = summary.to_string();
    s.sponsor = Some(Actor::Player);
    s
}

/// The founding statutes. `daily_income` is what the town is expected to earn in a day (wages and profits),
/// which sets the levy's rate so that it covers the agencies' budgets; the levy takes more while the chest holds
/// less than a fortnight of them, and less as it holds more, none at two fortnights: the chest spends what it takes.
pub fn statutes(a: &Agencies, daily_income: f32, coin: &str) -> Vec<Statute> {
    let cost = a.watch.budget + a.clerks.budget;
    let rate = (cost / daily_income.max(1.0)).clamp(0.01, 0.4);
    let pct = (rate * 100.0).round();
    let keep = 14.0 * cost;
    vec![
        charter(
            "The Common Peace",
            "No one may steal. A thief pays three times the worth of what was taken and spends two days in the watch-house.",
            vec![Clause::Conduct(Conduct {
                label: "theft".into(), mode: Mode::Forbid, action: Action::Steal, who: "true".into(), when: "true".into(), place: String::new(), hours_per_week: 0.0,
                sanction: Sanction { fine: "3 * amount".into(), jail_days: 2.0, ..Default::default() },
            })],
        ),
        charter(
            "The Levy",
            &format!("A share of everyone's income ({pct:.0} in the hundred) goes to the town's chest, enough to pay the watch and the clerks: more while the chest holds less than {keep:.0} {coin}, less as it holds more, and none while it holds twice that. What the chest holds beyond twice that (an estate left to no one, a fine) is shared among the adults, a quarter of it each day. The clerks keep a roll of incomes to see that the levy is paid."),
            vec![
                Clause::Levy(Levy { label: "levy".into(), base: LevyBase::Income, rate: format!("{rate:.3} * clamp(2 - treasury / {keep:.0}, 0, 2)"), who: "true".into(), good: String::new(), what: "true".into(), place: String::new(), evasion_fine_multiple: 2.0, evasion_jail_days: 0.0 }),
                Clause::Instrument(InstrumentDef { label: "income roll".into(), kind: InstrumentKind::Registry { of: Register::Income }, on: true }),
                Clause::Transfer(Transfer { label: "common share".into(), amount: format!("max(0, treasury - {:.0}) * 0.25 / max(1, adults)", 2.0 * keep), period: Period::Day, who: "is_adult".into(), shortfall: Shortfall::Prorate }),
            ],
        ),
        charter(
            "The Watch and the Rolls",
            &format!("The town keeps a watch of {} commanded by the Sovereign, and {} clerk{} to keep its rolls, each paid from the chest.", a.watch.staff, a.clerks.staff, if a.clerks.staff == 1 { "" } else { "s" }),
            vec![Clause::Agency(a.watch.clone()), Clause::Agency(a.clerks.clone())],
        ),
    ]
}
