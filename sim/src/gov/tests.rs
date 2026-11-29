//! Tests of government on the tiny world. Other modules may be stubs or the
//! real thing: these tests set opinions, trust and preferences by hand and
//! check this module's own logic, asserting on offices, bills and the chronicle.
use super::constitution::add_member;
use super::draft::{self, Sight};
use super::unrest::{self, Settlement};
use super::*;
use crate::law;
use crate::testkit::{ban, tiny_world, Tiny, NORTH, SOUTH, TOWN};

fn world() -> (World, Tiny) {
    let (mut w, t) = tiny_world();
    w.settings.forecast = ForecastMode::Experience;
    w.settings.npc_legislation = false;
    (w, t)
}
/// One slot of government time.
fn tick(w: &mut World) {
    w.slot += 1;
    if w.slot_of_day() == 0 { start_of_day(w); }
    on_slot(w);
}
fn go(w: &mut World, day: i32, hour: f32) {
    let target = day as u32 * SLOTS_PER_DAY + (hour * SLOTS_PER_HOUR as f32) as u32;
    while w.slot < target { tick(w); }
}
/// Put a statute in force by hand.
fn on_book(w: &mut World, mut s: Statute) -> StatuteId {
    let id = law::next_id(w);
    s.id = id;
    s.status = StatuteStatus::Active;
    s.jur = TOWN;
    s.enacted_day = Some(w.day());
    w.statutes.push(s);
    id
}
fn ale_ban() -> Statute { ban(Action::Consume, "good == \"ale\"", 5.0) }
fn op(w: &mut World, who: &[PersonId], sid: StatuteId, v: f32) { for p in who { w.person_mut(*p).set_opinion(sid, v); } }
fn office_def(name: &str, selection: Selection, holder: &str) -> OfficeDef {
    OfficeDef { name: name.into(), powers: vec![], selection, term_days: 0, salary: 0.0, eligibility: "is_adult".into(), holder: holder.into() }
}
fn office(w: &mut World, name: &str, selection: Selection, holder: &str) -> OfficeId { apply_office(w, TOWN, &office_def(name, selection, holder), None) }
fn body(w: &mut World, name: &str, seats: u32, selection: Selection, members: &[PersonId]) -> BodyId {
    let id = apply_body(w, TOWN, &BodyDef { name: name.into(), seats, selection, term_days: 0, salary: 0.0, eligibility: "is_adult".into(), by_ward: false }, None);
    for m in members { assert!(add_member(w, id, Actor::Person(*m), "seated for the test", None)); }
    id
}
fn election(method: VoteMethod) -> Selection { Selection::Election { method, franchise: "is_adult".into(), weight: "1".into(), candidacy: "is_adult".into() } }
fn holder(w: &World, o: OfficeId) -> Option<Actor> { w.polity.office(o).holder }
fn person(p: PersonId) -> Option<Actor> { Some(Actor::Person(p)) }
/// Someone who would like an office for its own sake.
fn keen(w: &mut World, p: PersonId) {
    let pr = &mut w.person_mut(p).prefs;
    pr[Pref::Esteem] = 1.0;
    pr[Pref::Leisure] = 0.0;
}
fn bill(w: &World, id: BillId) -> &Bill { w.polity.bills.iter().find(|b| b.id == id).unwrap() }
fn passed(w: &World, id: BillId) -> bool { bill(w, id).state == BillState::Passed }
fn fell(w: &World, id: BillId) -> String { match &bill(w, id).state { BillState::Failed { reason } => reason.clone(), _ => String::new() } }
fn chronicled(w: &World, text: &str) -> bool { w.chronicle.iter().any(|c| c.text.contains(text)) }
fn adults(t: &Tiny) -> [PersonId; 8] { [t.ada, t.bram, t.edith, t.finn, t.greta, t.hugo, t.ida, t.joss] }
fn repeal(w: &mut World, sponsor: PersonId, target: StatuteId) -> Result<BillId, String> {
    // Tests reuse one statute for several repeal bills; put it back on the book if an earlier bill struck it.
    if let Some(st) = w.statute_mut(target) { if !st.is_active() { st.status = crate::statute::StatuteStatus::Active; st.repealed_day = None; crate::law::rebuild(w); } }
    repeal_bill(w, sponsor, target)
}
fn repeal_bill(w: &mut World, sponsor: PersonId, target: StatuteId) -> Result<BillId, String> { introduce(w, Statute::draft("", vec![]), Actor::Person(sponsor), BillKind::Repeal, Some(target)) }
fn procedure(w: &mut World, constitutional: bool, proposers: Vec<Proposer>, steps: Vec<Step>, veto: Option<VetoDef>) { apply_procedure(w, TOWN, &ProcedureDef { constitutional, proposers, steps, veto }); }
fn by_office(name: &str) -> Proposer { Proposer::Office { name: name.into() } }
fn by_body(name: &str) -> Proposer { Proposer::Body { name: name.into() } }
fn assent(name: &str) -> Step { Step::Assent { office: name.into() } }
fn vote_of(name: &str, threshold: f32) -> Step { Step::Body { name: name.into(), threshold } }

/// A watch unit made by hand: its firm, its men on the payroll, and the office that commands it.
fn watch(w: &mut World, men: &[PersonId], commander: &str) {
    let mut firm = w.firms[0].clone();
    firm.id = FirmId(w.firms.len() as u32);
    firm.kind = FirmKind::Watch;
    firm.name = "Town Watch".into();
    firm.owner = Owner::State(TOWN);
    firm.manager = None;
    firm.workers = men.to_vec();
    let fid = firm.id;
    w.firms.push(firm);
    for m in men { w.person_mut(*m).job = Some(Job { firm: fid, wage: 10.0, role: Role::Enforcer, since_day: 0, owner: false }); }
    w.polity.units.push(Unit {
        id: UnitId(w.polity.units.len() as u32), jur: TOWN, firm: fid, disbanded: false, created_by: None,
        def: UnitDef { name: "Town Watch".into(), staff: men.len() as u32, wage: 10.0, fine_share: 0.0, bounty: 0.0, quota_per_week: 0.0, quota_penalty: 0.0, posts: "true".into(), shift: Shift::Split, mandate: vec![], commander: commander.into(), armed: true, eligibility: "is_adult".into() },
    });
}

// ------------------------------------------------------------ constitution

#[test]
fn jurisdictions_offices_and_bodies() {
    let (mut w, t) = world();
    let j = create_jurisdiction(&mut w, "Riverside", Some(TOWN));
    assert_eq!(j, JurId(3));
    assert_eq!(w.polity.jur(j).parent, Some(TOWN));
    assert_eq!(create_jurisdiction(&mut w, "riverside", None), j);
    assert_eq!(w.polity.wards, vec![NORTH, SOUTH]);
    assert_eq!(w.polity.town, TOWN);

    // An office with a named first holder: holding it honours.
    let reeve = office(&mut w, "Reeve", Selection::Fixed, &t.ada.0.to_string());
    assert_eq!(holder(&w, reeve), person(t.ada));
    assert!(w.person(t.ada).felt.honored > 0.0);
    assert!(chronicled(&w, "Ada Ashdown became Reeve of Testford"));
    // Replaced by name, keeping the holder.
    let mut d = office_def("reeve", Selection::Fixed, "keep");
    d.salary = 3.0;
    d.term_days = 10;
    assert_eq!(apply_office(&mut w, TOWN, &d, None), reeve);
    assert_eq!(holder(&w, reeve), person(t.ada));
    assert_eq!(w.polity.office(reeve).def.salary, 3.0);
    assert_eq!(w.polity.office(reeve).term_ends, Some(10));
    // Losing it is felt.
    w.person_mut(t.ada).felt = Felt::default();
    seat(&mut w, reeve, person(t.greta), "appointed");
    assert_eq!(holder(&w, reeve), person(t.greta));
    assert!(w.person(t.ada).felt.honored < 0.0);
    assert!(w.person(t.greta).felt.honored > 0.0);
    // The dead and the absent cannot be seated.
    w.person_mut(t.joss).present = false;
    seat(&mut w, reeve, person(t.joss), "appointed");
    assert_eq!(holder(&w, reeve), person(t.greta));
    // A named holder by full name; an unknown name leaves it to the rule.
    let crier = office(&mut w, "Crier", Selection::Fixed, "Hugo Dunmore");
    assert_eq!(holder(&w, crier), person(t.hugo));
    let ghost = office(&mut w, "Ghost", Selection::Fixed, "Nobody Atall");
    assert_eq!(holder(&w, ghost), None);

    assert!(abolish(&mut w, TOWN, "Reeve"));
    assert!(w.polity.office(reeve).abolished && holder(&w, reeve).is_none());
    assert!(!abolish(&mut w, TOWN, "Reeve"));
    assert!(w.polity.office_by_name(TOWN, "Reeve").is_none());
    // A ward cannot abolish what belongs to the town.
    assert!(!abolish(&mut w, NORTH, "Sovereign"));

    let council = body(&mut w, "Council", 3, Selection::Fixed, &[t.bram, t.edith]);
    assert_eq!(w.polity.body(council).members.len(), 2);
    assert!(!add_member(&mut w, council, Actor::Person(t.bram), "again", None));
    // Fewer seats: the last in loses their place.
    apply_body(&mut w, TOWN, &BodyDef { name: "Council".into(), seats: 1, selection: Selection::Fixed, term_days: 0, salary: 0.0, eligibility: "is_adult".into(), by_ward: false }, None);
    assert_eq!(w.polity.body(council).members, vec![Actor::Person(t.bram)]);
    assert!(abolish(&mut w, TOWN, "council"));
    assert!(w.polity.body(council).abolished && w.polity.body(council).members.is_empty());

    procedure(&mut w, false, vec![by_office("Crier")], vec![assent("Crier")], None);
    procedure(&mut w, true, vec![by_office("Sovereign")], vec![], None);
    assert!(matches!(&w.polity.jur(TOWN).procedure.proposers[0], Proposer::Office { name } if name == "Crier"));
    assert!(w.polity.jur(TOWN).amend.constitutional && w.polity.jur(TOWN).amend.steps.is_empty());
}

#[test]
fn the_player_is_deposed_when_the_sovereign_becomes_elective() {
    let (mut w, t) = world();
    assert!(possess(&mut w, Some(t.greta)).is_err());
    // What `law::enact` does with a statute saying "the Sovereign shall be elected".
    let mut d = w.polity.office(t.sovereign).def.clone();
    d.selection = election(VoteMethod::Plurality);
    d.term_days = 28;
    d.holder = String::new();
    apply_office(&mut w, TOWN, &d, Some(StatuteId(1)));
    assert_eq!(holder(&w, t.sovereign), None);
    assert_eq!(w.polity.player.deposed, 1);
    assert!(chronicled(&w, "holds no office"));
    assert!(chronicled(&w, "An election for Sovereign of Testford is called"));
    assert_eq!(w.gov.elections.len(), 1);
    // No office, no decree, no right to propose.
    assert!(!can_propose(&w, Actor::Player, TOWN, false));
    assert!(introduce(&mut w, ale_ban(), Actor::Player, BillKind::Enact, None).is_err());
    // But now they may live as a townsperson.
    assert!(possess(&mut w, Some(t.greta)).is_ok());
    assert_eq!(w.polity.player_actor(), Actor::Person(t.greta));
}

#[test]
fn keeping_the_holder_does_not_depose() {
    let (mut w, t) = world();
    let mut d = w.polity.office(t.sovereign).def.clone();
    d.selection = election(VoteMethod::Plurality);
    d.term_days = 28;
    d.holder = "keep".into();
    apply_office(&mut w, TOWN, &d, None);
    assert_eq!(holder(&w, t.sovereign), Some(Actor::Player));
    assert_eq!(w.polity.player.deposed, 0);
    assert_eq!(w.polity.office(t.sovereign).term_ends, Some(28));
    assert!(w.gov.elections.is_empty());
    // The election is called as the term runs out, and the player - who is nobody's candidate - loses the office at the count.
    keen(&mut w, t.greta);
    go(&mut w, 25, 1.0);
    assert_eq!(w.gov.elections.len(), 1);
    assert_eq!(holder(&w, t.sovereign), Some(Actor::Player));
    go(&mut w, 28, 10.0);
    assert_eq!(holder(&w, t.sovereign), Some(Actor::Player));
    for p in adults(&t) { cast_ballots(&mut w, p); }
    go(&mut w, 28, 20.0);
    assert!(matches!(holder(&w, t.sovereign), Some(Actor::Person(_))));
    assert_eq!(w.polity.player.deposed, 1);
}

#[test]
fn possession_rules() {
    let (mut w, t) = world();
    assert!(possess(&mut w, Some(t.ada)).unwrap_err().contains("Sovereign"));
    seat(&mut w, t.sovereign, None, "abdicated");
    assert_eq!(w.polity.player.deposed, 1);
    assert!(possess(&mut w, Some(t.cai)).unwrap_err().contains("child"));
    assert!(possess(&mut w, Some(PersonId(99))).is_err());
    w.person_mut(t.joss).present = false;
    assert!(possess(&mut w, Some(t.joss)).is_err());
    assert!(possess(&mut w, Some(t.ada)).is_ok());
    w.polity.player.overrides.protest = Some(true);
    assert_eq!(w.polity.player_actor(), Actor::Person(t.ada));
    // Changing person starts afresh; stopping clears everything.
    assert!(possess(&mut w, Some(t.greta)).is_ok());
    assert_eq!(w.polity.player.overrides.protest, None);
    assert!(possess(&mut w, None).is_ok());
    assert_eq!(w.polity.player_actor(), Actor::Player);
    // The life ends with the person.
    possess(&mut w, Some(t.greta)).unwrap();
    w.person_mut(t.greta).alive = false;
    w.person_mut(t.greta).present = false;
    go(&mut w, 1, 0.0);
    assert_eq!(w.polity.player.possessing, None);
    // An office the person wins is the player's; losing it counts.
    possess(&mut w, Some(t.hugo)).unwrap();
    let reeve = office(&mut w, "Reeve", Selection::Fixed, &t.hugo.0.to_string());
    assert!(!w.polity.offices_of(w.polity.player_actor()).is_empty());
    seat(&mut w, reeve, None, "dismissed");
    assert_eq!(w.polity.player.deposed, 2);
    // Back in office as themselves, the player is nobody else.
    seat(&mut w, t.sovereign, Some(Actor::Player), "restored");
    assert_eq!(w.polity.player.possessing, None);
}

// --------------------------------------------------------------- selection

#[test]
fn election_by_plurality() {
    let (mut w, t) = world();
    keen(&mut w, t.ada);
    keen(&mut w, t.greta);
    let mayor = office(&mut w, "Mayor", election(VoteMethod::Plurality), "");
    assert_eq!(holder(&w, mayor), None);
    let e = &w.gov.elections[0];
    assert_eq!(e.candidates.iter().map(|c| c.person).collect::<Vec<_>>(), vec![t.ada, t.greta]);
    assert_eq!((e.phase, e.poll_day), (ElectionPhase::Nominations, 3));
    assert!(!has_ballot(&w, t.ada));
    go(&mut w, 3, 7.0);
    assert_eq!(w.gov.elections[0].phase, ElectionPhase::Polling);
    assert!(!has_ballot(&w, t.ada), "the polls are not open before eight");
    go(&mut w, 3, 10.0);
    assert!(has_ballot(&w, t.ada) && !has_ballot(&w, t.cai));
    for p in adults(&t) { cast_ballots(&mut w, p); }
    assert!(!has_ballot(&w, t.ada));
    cast_ballots(&mut w, t.ada);
    assert_eq!(w.gov.elections[0].ballots.len(), 8, "nobody votes twice");
    assert_eq!(holder(&w, mayor), None);
    go(&mut w, 3, 20.0);
    // Ada has her household and a friend; Greta one friend; the indifferent split by the order of the ballot paper.
    assert_eq!(holder(&w, mayor), person(t.ada));
    assert!(w.gov.elections.is_empty());
    assert!(chronicled(&w, "The count for Mayor of Testford"));
    assert!(w.person(t.ada).diary.iter().any(|d| d.text.contains("I put my name forward")));
}

#[test]
fn turnout_is_whoever_went() {
    let (mut w, t) = world();
    keen(&mut w, t.ada);
    keen(&mut w, t.greta);
    let mayor = office(&mut w, "Mayor", election(VoteMethod::Plurality), "");
    go(&mut w, 3, 10.0);
    // Only Greta and her friend bother.
    cast_ballots(&mut w, t.greta);
    cast_ballots(&mut w, t.ida);
    go(&mut w, 3, 20.0);
    assert_eq!(holder(&w, mayor), person(t.greta));
}

#[test]
fn nobody_votes_nobody_wins() {
    let (mut w, t) = world();
    keen(&mut w, t.ada);
    keen(&mut w, t.greta);
    let mayor = office(&mut w, "Mayor", election(VoteMethod::Plurality), "");
    go(&mut w, 4, 1.0);
    assert_eq!(holder(&w, mayor), None);
    assert!(w.gov.elections.is_empty());
    assert!(chronicled(&w, "Nobody came to vote"));
    // It is tried again a week on.
    go(&mut w, 10, 1.0);
    assert_eq!(w.gov.elections.len(), 1);
}

#[test]
fn unopposed_and_unsought() {
    let (mut w, t) = world();
    keen(&mut w, t.greta);
    let crier = office(&mut w, "Crier", election(VoteMethod::Approval), "");
    go(&mut w, 3, 1.0);
    assert_eq!(holder(&w, crier), person(t.greta));
    assert!(chronicled(&w, "stood unopposed"));
    // Nobody wants this one.
    w.person_mut(t.greta).prefs = Prefs::default();
    let drudge = office(&mut w, "Drudge", election(VoteMethod::Plurality), "");
    assert!(w.gov.elections[0].candidates.is_empty());
    go(&mut w, 6, 1.0);
    assert_eq!(holder(&w, drudge), None);
    assert!(chronicled(&w, "Nobody stood for Drudge"));
}

#[test]
fn a_runoff_goes_to_a_second_round() {
    let (mut w, t) = world();
    for p in [t.ada, t.greta, t.hugo] { keen(&mut w, p); }
    w.person_mut(t.greta).befriend(t.hugo, 0.9);
    let mayor = office(&mut w, "Mayor", election(VoteMethod::Runoff), "");
    go(&mut w, 3, 10.0);
    for p in adults(&t) { cast_ballots(&mut w, p); }
    go(&mut w, 3, 20.0);
    // Hugo 4, Ada 3, Greta 1: nobody has more than half.
    assert_eq!(holder(&w, mayor), None);
    let e = &w.gov.elections[0];
    assert_eq!((e.phase, e.poll_day, e.ballots.len()), (ElectionPhase::SecondRound, 5, 0));
    let pair = e.runoff.unwrap();
    assert_eq!((e.candidates[pair.0 as usize].person, e.candidates[pair.1 as usize].person), (t.hugo, t.ada));
    go(&mut w, 4, 10.0);
    assert!(!has_ballot(&w, t.ada));
    go(&mut w, 5, 10.0);
    assert!(has_ballot(&w, t.ada));
    for p in adults(&t) { cast_ballots(&mut w, p); }
    assert!(w.gov.elections[0].ballots.iter().all(|b| b.ranking.len() == 2));
    go(&mut w, 5, 20.0);
    // Greta's vote goes to her friend.
    assert_eq!(holder(&w, mayor), person(t.hugo));
    assert!(w.gov.elections.is_empty());
}

#[test]
fn a_term_ends_in_an_election() {
    let (mut w, t) = world();
    let mut d = office_def("Mayor", election(VoteMethod::Ranked), &t.ada.0.to_string());
    d.term_days = 7;
    let mayor = apply_office(&mut w, TOWN, &d, None);
    assert_eq!((holder(&w, mayor), w.polity.office(mayor).term_ends), (person(t.ada), Some(7)));
    assert!(w.gov.elections.is_empty());
    keen(&mut w, t.greta);
    keen(&mut w, t.hugo);
    go(&mut w, 5, 1.0);
    // Called three days ahead; the incumbent serves until the count.
    assert_eq!(w.gov.elections.len(), 1);
    assert_eq!(w.gov.elections[0].poll_day, 7);
    assert_eq!(holder(&w, mayor), person(t.ada));
    go(&mut w, 7, 10.0);
    w.person_mut(t.ada).felt = Felt::default();
    for p in adults(&t) { cast_ballots(&mut w, p); }
    go(&mut w, 7, 20.0);
    assert_eq!(holder(&w, mayor), person(t.hugo));
    assert_eq!(w.polity.office(mayor).term_ends, Some(14));
    assert!(w.person(t.ada).felt.honored < 0.0);
}

#[test]
fn a_body_elected_by_lists() {
    let (mut w, t) = world();
    for p in [t.ada, t.edith, t.greta, t.hugo, t.joss] { keen(&mut w, p); }
    let id = apply_body(&mut w, TOWN, &BodyDef { name: "Assembly".into(), seats: 3, selection: election(VoteMethod::Proportional), term_days: 28, salary: 0.0, eligibility: "is_adult".into(), by_ward: false }, None);
    assert_eq!(w.gov.elections[0].candidates.len(), 5);
    go(&mut w, 3, 10.0);
    let e = &w.gov.elections[0];
    assert_eq!(e.lists.len(), 2);
    assert_eq!(e.lists.iter().map(|l| l.len()).sum::<usize>(), 5);
    for p in adults(&t) { cast_ballots(&mut w, p); }
    go(&mut w, 3, 20.0);
    let b = w.polity.body(id);
    assert_eq!(b.members.len(), 3);
    assert_eq!(b.term_ends, Some(31));
    // The best-regarded figure heads the larger list and is in.
    assert!(b.members.contains(&Actor::Person(t.hugo)));
    assert!(w.person(t.hugo).felt.honored > 0.0);
    assert!(w.gov.elections.is_empty());
}

#[test]
fn a_body_elected_by_ward() {
    let (mut w, t) = world();
    for p in [t.ada, t.bram, t.greta, t.hugo] { keen(&mut w, p); }
    let id = apply_body(&mut w, TOWN, &BodyDef { name: "Wardmoot".into(), seats: 2, selection: election(VoteMethod::Borda), term_days: 28, salary: 0.0, eligibility: "is_adult".into(), by_ward: true }, None);
    assert_eq!(w.gov.elections.len(), 2);
    assert_eq!(w.gov.elections.iter().map(|e| e.ward).collect::<Vec<_>>(), vec![Some(NORTH), Some(SOUTH)]);
    assert!(w.gov.elections.iter().all(|e| e.seats == 1 && e.candidates.len() == 2));
    go(&mut w, 3, 10.0);
    for p in adults(&t) { cast_ballots(&mut w, p); }
    // Each votes only in their own ward.
    assert!(w.gov.elections.iter().all(|e| e.ballots.len() == 4));
    go(&mut w, 3, 20.0);
    assert_eq!(w.polity.body(id).members.len(), 2);
    let sits_for = |ward| w.gov.ward_seats.iter().find(|s| s.body == id && s.ward == ward).map(|s| s.member);
    assert_eq!(sits_for(NORTH), person(t.ada));
    assert_eq!(sits_for(SOUTH), person(t.hugo));
    // A member who leaves is replaced in their own ward.
    w.person_mut(t.hugo).present = false;
    go(&mut w, 4, 1.0);
    assert_eq!(w.polity.body(id).members, vec![Actor::Person(t.ada)]);
    assert_eq!(w.gov.elections.len(), 1);
    assert_eq!(w.gov.elections[0].ward, Some(SOUTH));
}

#[test]
fn lottery_merit_and_heredity() {
    let (mut w, t) = world();
    let crier = office(&mut w, "Crier", Selection::Lottery { pool: "ward == \"South\"".into() }, "");
    match holder(&w, crier) { Some(Actor::Person(p)) => assert!([t.greta, t.hugo, t.ida, t.joss].contains(&p)), other => panic!("lot fell on {other:?}") }
    assert!(chronicled(&w, "drawn by lot"));

    w.person_mut(t.finn).education = 0.95;
    let scholar = office(&mut w, "Scholar", Selection::Merit { score: "education".into() }, "");
    assert_eq!(holder(&w, scholar), person(t.finn));
    // Merit is looked at again when the term is up.
    w.polity.office_mut(scholar).def.term_days = 5;
    w.polity.office_mut(scholar).term_ends = Some(5);
    w.person_mut(t.ida).education = 0.99;
    go(&mut w, 4, 1.0);
    assert_eq!(holder(&w, scholar), person(t.finn));
    go(&mut w, 5, 1.0);
    assert_eq!(holder(&w, scholar), person(t.ida));
    assert_eq!(w.polity.office(scholar).term_ends, Some(10));

    let squire = office(&mut w, "Squire", Selection::Heredity, &t.joss.0.to_string());
    assert_eq!(holder(&w, squire), person(t.joss));
    w.person_mut(t.joss).alive = false;
    w.person_mut(t.joss).present = false;
    go(&mut w, 6, 1.0);
    // His son; and when the son dies childless, the son's wife.
    assert_eq!(holder(&w, squire), person(t.hugo));
    assert!(chronicled(&w, "by inheritance"));
    w.person_mut(t.hugo).alive = false;
    w.person_mut(t.hugo).present = false;
    go(&mut w, 7, 1.0);
    assert_eq!(holder(&w, squire), person(t.ida));
    // A line can die out.
    w.person_mut(t.ida).present = false;
    go(&mut w, 8, 1.0);
    assert_eq!(holder(&w, squire), None);
    // Children inherit before anyone, once they may hold the office.
    assert_eq!(super::selection::heir(&w, t.ada, "true"), Some(t.cai));
    assert_eq!(super::selection::heir(&w, t.ada, "is_adult"), Some(t.bram));
}

#[test]
fn appointment_and_cooptation() {
    let (mut w, t) = world();
    // A townsperson appoints whom they hold dear and agree with: Ada's husband.
    office(&mut w, "Reeve", Selection::Fixed, &t.ada.0.to_string());
    let bailiff = office(&mut w, "Bailiff", Selection::Appointment { appointer: "Reeve".into() }, "");
    assert_eq!(holder(&w, bailiff), person(t.bram));
    // A body appoints by its members' choices.
    body(&mut w, "Elders", 2, Selection::Fixed, &[t.joss, t.greta]);
    let herald = office(&mut w, "Herald", Selection::Appointment { appointer: "Elders".into() }, "");
    assert!(matches!(holder(&w, herald), Some(Actor::Person(p)) if p == t.hugo || p == t.ida));

    // Agreement about the laws counts too.
    let law1 = on_book(&mut w, ale_ban());
    op(&mut w, &[t.ada, t.greta], law1, 0.9);
    op(&mut w, &[t.bram], law1, -0.9);
    let clerk = office(&mut w, "Clerk", Selection::Appointment { appointer: "Reeve".into() }, "");
    assert_eq!(holder(&w, clerk), person(t.greta));

    // The player is asked.
    let steward = office(&mut w, "Steward", Selection::Appointment { appointer: "Sovereign".into() }, "");
    assert_eq!(holder(&w, steward), None);
    assert_eq!(pending_appointments(&w), &[PendingAppointment { seat: SeatRef::Office(steward), by: "Sovereign".into(), since_day: 0 }]);
    go(&mut w, 2, 1.0);
    assert_eq!(pending_appointments(&w).len(), 1);
    assert!(player_appoint(&mut w, SeatRef::Office(steward), t.cai).is_err());
    assert!(player_appoint(&mut w, SeatRef::Office(bailiff), t.hugo).is_err());
    assert!(player_appoint(&mut w, SeatRef::Office(steward), t.hugo).is_ok());
    assert_eq!(holder(&w, steward), person(t.hugo));
    assert!(pending_appointments(&w).is_empty());

    // An office waits for its appointer to exist.
    let page = office(&mut w, "Page", Selection::Appointment { appointer: "Chamberlain".into() }, "");
    assert_eq!(holder(&w, page), None);
    office(&mut w, "Chamberlain", Selection::Fixed, &t.finn.0.to_string());
    go(&mut w, 3, 1.0);
    assert_eq!(holder(&w, page), person(t.edith));

    // Co-optation: the outgoing holder names the next - Greta's friend.
    let abbot = office(&mut w, "Abbot", Selection::Cooptation, &t.greta.0.to_string());
    w.person_mut(t.greta).opinions.clear();
    w.person_mut(t.greta).present = false;
    go(&mut w, 4, 1.0);
    assert_eq!(holder(&w, abbot), person(t.ida));
    assert!(chronicled(&w, "named by their predecessor"));

    // A body that renews itself chooses its own new members.
    let chapter = apply_body(&mut w, TOWN, &BodyDef { name: "Chapter".into(), seats: 2, selection: Selection::Cooptation, term_days: 0, salary: 0.0, eligibility: "is_adult".into(), by_ward: false }, None);
    assert_eq!(w.polity.body(chapter).members.len(), 2, "a first member by lot, who chooses the second");
}

#[test]
fn an_office_sold_at_auction() {
    let (mut w, t) = world();
    w.person_mut(t.greta).prefs[Pref::Esteem] = 1.0;
    let before = w.hh_of(t.greta).money;
    let mut d = office_def("Tollkeeper", Selection::Auction, "");
    d.salary = 5.0;
    let id = apply_office(&mut w, TOWN, &d, None);
    // Greta wants it most and has the purse; she pays just over what the next bidder would.
    assert_eq!(holder(&w, id), person(t.greta));
    let paid = before - w.hh_of(t.greta).money;
    assert!((95.0..115.0).contains(&paid), "paid {paid}");
    assert!(chronicled(&w, "bought at auction"));
    // An office nobody finds worth a coin stays empty.
    w.person_mut(t.greta).prefs = Prefs::default();
    let dull = office(&mut w, "Sweeper", Selection::Auction, "");
    assert_eq!(holder(&w, dull), None);
}

#[test]
fn an_office_held_by_force() {
    let (mut w, t) = world();
    w.polity.office_mut(t.sovereign).def.selection = Selection::Force;
    office(&mut w, "Captain", Selection::Fixed, &t.hugo.0.to_string());
    watch(&mut w, &[t.edith, t.finn], "Captain");
    w.person_mut(t.hugo).prefs[Pref::Esteem] = 1.0;
    w.person_mut(t.hugo).prefs[Pref::Leisure] = 0.0;
    w.person_mut(t.hugo).prefs[Pref::Risk] = 1.0;
    // His men trust the government and will not march.
    for p in [t.edith, t.finn] { w.person_mut(p).trust = 1.0; w.person_mut(p).prefs[Pref::Conformity] = 1.0; }
    go(&mut w, 20, 1.0);
    assert_eq!(holder(&w, t.sovereign), Some(Actor::Player));
    // Once they have lost faith in it, his friend among them follows him, and nobody stands in the way.
    for p in [t.edith, t.finn] { w.person_mut(p).trust = 0.3; w.person_mut(p).prefs[Pref::Conformity] = 0.3; }
    go(&mut w, 21, 1.0);
    assert_eq!(holder(&w, t.sovereign), person(t.hugo));
    assert_eq!(w.polity.player.deposed, 1);
    assert!(chronicled(&w, "took the office of Sovereign"));
    // An ordinary term or vacancy never moves such an office.
    seat(&mut w, t.sovereign, None, "fled");
    w.person_mut(t.hugo).prefs = Prefs::default();
    w.person_mut(t.hugo).prefs[Pref::Leisure] = 1.0;
    w.person_mut(t.hugo).prefs[Pref::Esteem] = 0.0;
    go(&mut w, 23, 1.0);
    assert_eq!(holder(&w, t.sovereign), None);
}

// --------------------------------------------------------------- lawmaking

#[test]
fn who_may_propose() {
    let (mut w, t) = world();
    assert!(can_propose(&w, Actor::Player, TOWN, false) && can_propose(&w, Actor::Player, NORTH, true));
    assert!(!can_propose(&w, Actor::Person(t.ada), TOWN, false));
    assert!(!can_propose(&w, Actor::Player, JurId(9), false));
    office(&mut w, "Reeve", Selection::Fixed, &t.ada.0.to_string());
    let council = body(&mut w, "Council", 3, Selection::Fixed, &[t.bram]);
    procedure(&mut w, false, vec![by_office("Reeve"), by_body("Council"), Proposer::Initiative { franchise: "is_elder".into(), signatures: 0.0 }], vec![vote_of("Council", 0.5)], None);
    assert!(can_propose(&w, Actor::Person(t.ada), TOWN, false));
    // A ward with no legislature of its own is governed from above.
    assert!(can_propose(&w, Actor::Person(t.ada), SOUTH, false));
    assert!(can_propose(&w, Actor::Person(t.bram), TOWN, false));
    assert!(can_propose(&w, Actor::Person(t.joss), TOWN, false), "the initiative is open to elders");
    assert!(!can_propose(&w, Actor::Person(t.greta), TOWN, false));
    // The amending procedure is its own thing.
    assert!(!can_propose(&w, Actor::Person(t.ada), TOWN, true));
    assert!(introduce(&mut w, ale_ban(), Actor::Person(t.greta), BillKind::Enact, None).unwrap_err().contains("no right"));
    let mut s = ale_ban();
    s.jurisdiction = "Atlantis".into();
    assert!(introduce(&mut w, s, Actor::Player, BillKind::Enact, None).unwrap_err().contains("Atlantis"));
    assert!(repeal(&mut w, t.ada, StatuteId(77)).is_err());
    assert!(!may_vote(&w, t.bram, BillId(5)) && !w.polity.body(council).members.is_empty());
    w.depth = 1;
    assert!(introduce(&mut w, ale_ban(), Actor::Player, BillKind::Enact, None).is_err());
}

#[test]
fn decree() {
    let (mut w, t) = world();
    let id = introduce(&mut w, ale_ban(), Actor::Player, BillKind::Enact, None).unwrap();
    assert!(passed(&w, id));
    assert!(bill(&w, id).history.iter().any(|h| h.contains("decree")));
    assert_ne!(bill(&w, id).statute.id, StatuteId(0));
    assert_eq!(bill(&w, id).statute.sponsor, Some(Actor::Player));
    // A townsperson with the power decrees just the same, in a ward as in the town.
    let mut d = office_def("Regent", Selection::Fixed, &t.ada.0.to_string());
    d.powers = vec![Power::Decree];
    apply_office(&mut w, TOWN, &d, None);
    let mut s = ale_ban();
    s.jurisdiction = "South".into();
    let id2 = introduce(&mut w, s, Actor::Person(t.ada), BillKind::Enact, None).unwrap();
    assert!(passed(&w, id2));
    assert_eq!(bill(&w, id2).jur, SOUTH);
    assert_ne!(bill(&w, id).statute.id, bill(&w, id2).statute.id);
    // Repeal by decree.
    let x = on_book(&mut w, ale_ban());
    let id3 = introduce(&mut w, Statute::draft("", vec![]), Actor::Player, BillKind::Repeal, Some(x)).unwrap();
    assert!(passed(&w, id3));
    assert_eq!(bill(&w, id3).target, Some(x));
}

#[test]
fn assent_of_a_townsperson() {
    let (mut w, t) = world();
    office(&mut w, "Reeve", Selection::Fixed, &t.ada.0.to_string());
    let bailiff = office(&mut w, "Bailiff", Selection::Fixed, &t.greta.0.to_string());
    procedure(&mut w, false, vec![by_office("Reeve")], vec![assent("Bailiff")], None);
    let x = on_book(&mut w, ale_ban());
    // Greta has found the law a burden: she assents to striking it.
    op(&mut w, &[t.greta], x, -0.5);
    let a = repeal(&mut w, t.ada, x).unwrap();
    assert!(passed(&w, a));
    assert!(bill(&w, a).history.iter().any(|h| h.contains("Greta Carver, Bailiff, assents")));
    // (A second repeal of the same statute cannot be put while one is pending; this one is finished.)
    op(&mut w, &[t.greta], x, 0.5);
    let b = repeal(&mut w, t.ada, x).unwrap();
    assert!(fell(&w, b).contains("refused assent"));
    assert!(chronicled(&w, "refused assent"));
    // With no view of it either way she does not put her name to it.
    w.person_mut(t.greta).opinions.clear();
    let c = repeal(&mut w, t.ada, x).unwrap();
    assert!(fell(&w, c).contains("refused assent"));

    // The proposer's own assent is taken as given.
    procedure(&mut w, false, vec![by_office("Reeve")], vec![assent("Reeve")], None);
    let d = repeal(&mut w, t.ada, x).unwrap();
    assert!(passed(&w, d));

    // A vacant office: the bill waits, and the next holder answers.
    procedure(&mut w, false, vec![by_office("Reeve")], vec![assent("Bailiff")], None);
    seat(&mut w, bailiff, None, "resigned");
    let e = repeal(&mut w, t.ada, x).unwrap();
    assert!(matches!(bill(&w, e).state, BillState::Assent { office, .. } if office == bailiff));
    assert!(repeal(&mut w, t.ada, x).is_err(), "one repeal of a statute at a time");
    op(&mut w, &[t.hugo], x, -0.7);
    seat(&mut w, bailiff, person(t.hugo), "appointed");
    go(&mut w, 1, 1.0);
    assert!(passed(&w, e));
    // Or it lapses.
    seat(&mut w, bailiff, None, "resigned");
    let f = repeal(&mut w, t.ada, x).unwrap();
    go(&mut w, 5, 1.0);
    assert!(fell(&w, f).contains("stood empty"));
    // An office that does not exist cannot assent.
    procedure(&mut w, false, vec![by_office("Reeve")], vec![assent("Archon")], None);
    let g = repeal(&mut w, t.ada, x).unwrap();
    assert!(fell(&w, g).contains("no Archon"));
}

#[test]
fn assent_of_the_player() {
    let (mut w, t) = world();
    office(&mut w, "Reeve", Selection::Fixed, &t.ada.0.to_string());
    procedure(&mut w, false, vec![by_office("Reeve")], vec![assent("Sovereign")], None);
    let x = on_book(&mut w, ale_ban());
    let a = repeal(&mut w, t.ada, x).unwrap();
    assert!(matches!(bill(&w, a).state, BillState::Assent { office, .. } if office == t.sovereign));
    assert!(player_assent(&mut w, BillId(99), true).is_err());
    assert!(player_assent(&mut w, a, true).is_ok());
    assert!(passed(&w, a));
    assert!(player_assent(&mut w, a, true).is_err());

    let b = repeal(&mut w, t.ada, x).unwrap();
    player_assent(&mut w, b, false).unwrap();
    assert!(fell(&w, b).contains("refused assent"));

    // Unanswered, it lapses after three days.
    let c = repeal(&mut w, t.ada, x).unwrap();
    go(&mut w, 2, 23.0);
    assert!(matches!(bill(&w, c).state, BillState::Assent { .. }));
    go(&mut w, 3, 7.0);
    assert!(fell(&w, c).contains("gave no answer"));

    // The decision belongs to whoever holds the office.
    let d = repeal(&mut w, t.ada, x).unwrap();
    seat(&mut w, t.sovereign, None, "abdicated");
    assert!(player_assent(&mut w, d, true).is_err());
}

#[test]
fn a_body_votes_at_its_sitting() {
    let (mut w, t) = world();
    let council = body(&mut w, "Council", 3, Selection::Fixed, &[t.bram, t.edith, t.finn]);
    assert_eq!(sitting_days(council), [1, 4]);
    assert!(sits_on(council, 8) && !sits_on(council, 6) && next_sitting(council, 1) == 4);
    procedure(&mut w, false, vec![by_body("Council")], vec![vote_of("Council", 0.5)], None);
    let x = on_book(&mut w, ale_ban());
    op(&mut w, &[t.bram, t.edith], x, -0.5);
    op(&mut w, &[t.finn], x, 0.5);
    let a = repeal(&mut w, t.bram, x).unwrap();
    assert_eq!(bill(&w, a).state, BillState::Queued);
    assert!(may_vote(&w, t.bram, a) && !may_vote(&w, t.greta, a));
    go(&mut w, 1, 12.0);
    assert!(matches!(bill(&w, a).state, BillState::Voting { .. }));
    assert!(!has_ballot(&w, t.bram), "members vote in the chamber, not at the polls");
    go(&mut w, 1, 18.0);
    assert!(passed(&w, a));
    assert!(bill(&w, a).history.iter().any(|h| h == "Passed the Council, 2 to 1."));
    assert!(bill(&w, a).history.iter().any(|h| h.contains("vote of the Council")));
    assert!(!may_vote(&w, t.bram, a));

    // Defeated.
    op(&mut w, &[t.edith], x, 0.5);
    let b = repeal(&mut w, t.bram, x).unwrap();
    go(&mut w, 4, 18.0);
    assert_eq!(fell(&w, b), "defeated in the Council, 1 to 2");

    // A new law: views form after it is introduced. A jailed member cannot vote; a tie does not carry.
    let c = introduce(&mut w, ale_ban(), Actor::Person(t.bram), BillKind::Enact, None).unwrap();
    let sid = bill(&w, c).statute.id;
    assert_eq!(bill(&w, c).statute.status, StatuteStatus::Pending);
    op(&mut w, &[t.bram, t.edith], sid, 0.4);
    op(&mut w, &[t.finn], sid, -0.4);
    w.person_mut(t.edith).jailed_until = Some(u32::MAX);
    go(&mut w, 8, 18.0);
    assert_eq!(fell(&w, c), "defeated in the Council, 1 to 1");
    assert_eq!(bill(&w, c).statute.status, StatuteStatus::Rejected);
    assert!(w.person(t.bram).opinion(sid).is_none(), "views of a dead bill are dropped");
    w.person_mut(t.edith).jailed_until = None;
    let d = introduce(&mut w, ale_ban(), Actor::Person(t.bram), BillKind::Enact, None).unwrap();
    let sid = bill(&w, d).statute.id;
    op(&mut w, &[t.bram, t.edith], sid, 0.4);
    op(&mut w, &[t.finn], sid, -0.4);
    go(&mut w, 11, 18.0);
    assert!(passed(&w, d));
    // Nobody with a view: nobody votes.
    let e = repeal(&mut w, t.bram, x).unwrap();
    w.person_mut(t.bram).opinions.clear();
    w.person_mut(t.edith).opinions.clear();
    w.person_mut(t.finn).opinions.clear();
    go(&mut w, 15, 18.0);
    assert!(fell(&w, e).contains("no member of the Council voted"));
}

#[test]
fn a_member_who_wants_the_seat_heeds_the_voters() {
    for elected in [false, true] {
        let (mut w, t) = world();
        let council = body(&mut w, "Council", 3, Selection::Fixed, &[t.bram, t.edith, t.finn]);
        for p in [t.bram, t.edith, t.finn] { keen(&mut w, p); }
        if elected { w.polity.body_mut(council).def.selection = election(VoteMethod::Plurality); }
        procedure(&mut w, false, vec![by_body("Council")], vec![vote_of("Council", 0.5)], None);
        let x = on_book(&mut w, ale_ban());
        // Bram and Edith mildly want the law gone; the town is fond of it; Finn has no view of his own.
        op(&mut w, &[t.ada, t.greta, t.hugo, t.ida, t.joss], x, 0.8);
        op(&mut w, &[t.bram, t.edith], x, -0.2);
        let a = repeal(&mut w, t.bram, x).unwrap();
        w.gov.elections.clear();
        go(&mut w, 1, 18.0);
        if elected { assert_eq!(fell(&w, a), "defeated in the Council, 0 to 3"); } else { assert!(passed(&w, a)); }
    }
}

#[test]
fn a_vote_of_the_people() {
    let (mut w, t) = world();
    let people = Step::Referendum { franchise: "is_adult".into(), weight: "1".into(), threshold: 0.5, turnout: 0.5 };
    procedure(&mut w, false, vec![Proposer::Initiative { franchise: "is_adult".into(), signatures: 0.0 }], vec![people.clone()], None);
    let x = on_book(&mut w, ale_ban());
    op(&mut w, &[t.ada, t.bram, t.edith], x, -0.5);
    op(&mut w, &[t.finn, t.greta], x, 0.5);
    let a = repeal(&mut w, t.hugo, x).unwrap();
    assert_eq!(bill(&w, a).state, BillState::Queued);
    assert!(may_vote(&w, t.ada, a) && !may_vote(&w, t.cai, a));
    go(&mut w, 1, 12.0);
    assert!(!has_ballot(&w, t.ada));
    go(&mut w, 2, 7.0);
    assert!(!has_ballot(&w, t.ada));
    go(&mut w, 2, 10.0);
    assert!(has_ballot(&w, t.ada) && !has_ballot(&w, t.cai));
    for p in [t.ada, t.bram, t.edith, t.finn, t.greta] { cast_ballots(&mut w, p); }
    cast_ballots(&mut w, t.ada);
    assert!(!has_ballot(&w, t.ada) && has_ballot(&w, t.joss));
    assert!(matches!(&bill(&w, a).state, BillState::Voting { yes, no, voted, .. } if *yes == 3.0 && *no == 2.0 && voted.len() == 5));
    go(&mut w, 2, 20.0);
    assert!(passed(&w, a));
    assert!(bill(&w, a).history.iter().any(|h| h.contains("Carried by the people, 3 to 2; 5 of 8 voted")));
    assert!(w.person(t.finn).diary.iter().any(|d| d.text.contains("Voted against the repeal")));

    // Too few turn out.
    let b = repeal(&mut w, t.hugo, x).unwrap();
    go(&mut w, 4, 10.0);
    cast_ballots(&mut w, t.ada);
    cast_ballots(&mut w, t.bram);
    go(&mut w, 4, 20.0);
    assert!(fell(&w, b).contains("too few voted"));
    // Rejected.
    op(&mut w, &[t.edith], x, 0.5);
    let c = repeal(&mut w, t.hugo, x).unwrap();
    go(&mut w, 6, 10.0);
    for p in [t.ada, t.bram, t.edith, t.finn, t.greta] { cast_ballots(&mut w, p); }
    go(&mut w, 6, 20.0);
    assert_eq!(fell(&w, c), "rejected by the people, 2 to 3");

    // Ballots weighted by wealth: the Ashdowns outweigh the rest.
    let rich = Step::Referendum { franchise: "is_adult".into(), weight: "wealth".into(), threshold: 0.5, turnout: 0.0 };
    procedure(&mut w, false, vec![Proposer::Initiative { franchise: "is_adult".into(), signatures: 0.5 }], vec![rich], None);
    // An initiative needs signatures: the sponsor and whoever favours it.
    assert!(repeal(&mut w, t.hugo, x).unwrap_err().contains("signatures"));
    op(&mut w, &[t.ida], x, -0.5);
    let d = repeal(&mut w, t.hugo, x).unwrap();
    go(&mut w, 8, 10.0);
    for p in adults(&t) { cast_ballots(&mut w, p); }
    go(&mut w, 8, 20.0);
    assert!(passed(&w, d), "{:?}", bill(&w, d).history);
}

#[test]
fn veto_and_override() {
    let (mut w, t) = world();
    body(&mut w, "Council", 3, Selection::Fixed, &[t.bram, t.edith, t.finn]);
    office(&mut w, "Reeve", Selection::Fixed, &t.greta.0.to_string());
    let veto = VetoDef { office: "Reeve".into(), override_body: "Council".into(), override_threshold: 0.667 };
    procedure(&mut w, false, vec![by_body("Council")], vec![vote_of("Council", 0.5)], Some(veto));
    let x = on_book(&mut w, ale_ban());
    op(&mut w, &[t.bram, t.edith, t.finn], x, -0.5);
    op(&mut w, &[t.greta], x, 0.5);
    // Passed 3 to 0, forbidden by the Reeve, and the veto overruled at the next sitting.
    let a = repeal(&mut w, t.bram, x).unwrap();
    go(&mut w, 1, 18.0);
    assert_eq!(bill(&w, a).state, BillState::Queued);
    assert!(bill(&w, a).history.iter().any(|h| h.contains("Greta Carver, Reeve, forbade it")));
    assert!(may_vote(&w, t.finn, a));
    go(&mut w, 4, 18.0);
    assert!(passed(&w, a));
    assert!(bill(&w, a).history.iter().any(|h| h.contains("overruled the veto, 3 to 0")));
    assert!(bill(&w, a).history.iter().any(|h| h.contains("over a veto")));

    // 2 to 1 is enough to pass but not to overrule.
    op(&mut w, &[t.finn], x, 0.5);
    let b = repeal(&mut w, t.bram, x).unwrap();
    go(&mut w, 8, 18.0);
    assert_eq!(bill(&w, b).state, BillState::Queued);
    go(&mut w, 11, 18.0);
    assert!(fell(&w, b).contains("did not overrule it (2 to 1)"));

    // A Reeve who does not mind lets it through.
    op(&mut w, &[t.greta], x, -0.5);
    let c = repeal(&mut w, t.bram, x).unwrap();
    go(&mut w, 15, 18.0);
    assert!(passed(&w, c));

    // The player's veto, with no body to overrule it.
    let absolute = VetoDef { office: "Sovereign".into(), override_body: String::new(), override_threshold: 0.667 };
    procedure(&mut w, false, vec![by_body("Council")], vec![vote_of("Council", 0.5)], Some(absolute));
    let d = repeal(&mut w, t.bram, x).unwrap();
    go(&mut w, 18, 18.0);
    assert!(matches!(bill(&w, d).state, BillState::Assent { office, .. } if office == t.sovereign));
    player_assent(&mut w, d, false).unwrap();
    assert!(fell(&w, d).contains("vetoed by the founder"));
    // Silence is not a veto.
    let e = repeal(&mut w, t.bram, x).unwrap();
    go(&mut w, 22, 18.0);
    assert!(matches!(bill(&w, e).state, BillState::Assent { .. }));
    go(&mut w, 25, 19.0);
    assert!(passed(&w, e));
    let f = repeal(&mut w, t.bram, x).unwrap();
    go(&mut w, 29, 18.0);
    player_assent(&mut w, f, true).unwrap();
    assert!(passed(&w, f));
}

#[test]
fn constitutional_bills_follow_the_amending_procedure() {
    let (mut w, t) = world();
    office(&mut w, "Reeve", Selection::Fixed, &t.ada.0.to_string());
    body(&mut w, "Council", 3, Selection::Fixed, &[t.bram, t.edith, t.finn]);
    procedure(&mut w, false, vec![by_office("Reeve")], vec![assent("Reeve")], None);
    procedure(&mut w, true, vec![by_office("Reeve")], vec![vote_of("Council", 0.667)], None);
    let ordinary = introduce(&mut w, ale_ban(), Actor::Person(t.ada), BillKind::Enact, None).unwrap();
    assert!(passed(&w, ordinary) && !bill(&w, ordinary).constitutional);
    let charter = Statute::draft("A Crier for the town", vec![Clause::Office(office_def("Crier", Selection::Lottery { pool: "is_adult".into() }, ""))]);
    let a = introduce(&mut w, charter, Actor::Person(t.ada), BillKind::Enact, None).unwrap();
    assert!(bill(&w, a).constitutional);
    assert_eq!(bill(&w, a).state, BillState::Queued);
    assert!(bill(&w, a).history.iter().any(|h| h.contains("Sent to the Council")));
    let sid = bill(&w, a).statute.id;
    op(&mut w, &[t.bram, t.edith], sid, 0.5);
    op(&mut w, &[t.finn], sid, -0.5);
    go(&mut w, 1, 18.0);
    // Two of three is not more than two thirds.
    assert_eq!(fell(&w, a), "defeated in the Council, 2 to 1");
}

#[test]
fn a_new_procedure_restarts_bills() {
    let (mut w, t) = world();
    office(&mut w, "Reeve", Selection::Fixed, &t.ada.0.to_string());
    body(&mut w, "Council", 3, Selection::Fixed, &[t.bram, t.edith, t.finn]);
    procedure(&mut w, false, vec![by_office("Reeve")], vec![vote_of("Council", 0.5)], None);
    let x = on_book(&mut w, ale_ban());
    let a = repeal(&mut w, t.ada, x).unwrap();
    assert_eq!(bill(&w, a).state, BillState::Queued);
    procedure(&mut w, false, vec![by_office("Reeve")], vec![assent("Reeve")], None);
    assert!(bill(&w, a).history.iter().any(|h| h.contains("begins again")));
    go(&mut w, 1, 1.0);
    assert!(passed(&w, a));
    // The body it was waiting on is abolished under it.
    procedure(&mut w, false, vec![by_office("Reeve")], vec![vote_of("Council", 0.5)], None);
    let b = repeal(&mut w, t.ada, x).unwrap();
    abolish(&mut w, TOWN, "Council");
    go(&mut w, 5, 1.0);
    assert!(fell(&w, b).contains("no Council"));
}

#[test]
fn the_player_speaks_through_the_person_they_live_as() {
    let (mut w, t) = world();
    let council = body(&mut w, "Council", 3, Selection::Fixed, &[t.bram, t.edith, t.finn]);
    procedure(&mut w, false, vec![by_body("Council")], vec![vote_of("Council", 0.5)], None);
    seat(&mut w, t.sovereign, None, "abdicated");
    possess(&mut w, Some(t.bram)).unwrap();
    assert!(can_propose(&w, w.polity.player_actor(), TOWN, false));
    let x = on_book(&mut w, ale_ban());
    op(&mut w, &[t.bram, t.edith], x, -0.5);
    op(&mut w, &[t.finn], x, 0.5);
    let me = w.polity.player_actor();
    let a = introduce(&mut w, Statute::draft("", vec![]), me, BillKind::Repeal, Some(x)).unwrap();
    // Bram would vote aye; the player has him vote no.
    w.polity.player.overrides.votes.push((a, false));
    go(&mut w, 1, 18.0);
    assert_eq!(fell(&w, a), "defeated in the Council, 1 to 2");
    assert!(sits_on(council, 1));

    // Standing: an unwilling person stands on the player's word; a willing one stays out.
    w.polity.player.overrides.stand.push(("Mayor".into(), true));
    let mayor = office(&mut w, "Mayor", election(VoteMethod::Plurality), "");
    assert!(w.gov.elections[0].candidates.is_empty());
    go(&mut w, 4, 1.0);
    assert_eq!(holder(&w, mayor), person(t.bram));
    keen(&mut w, t.bram);
    w.polity.player.overrides.stand = vec![("Crier".into(), false)];
    let crier = office(&mut w, "Crier", election(VoteMethod::Plurality), "");
    go(&mut w, 8, 1.0);
    assert_eq!(holder(&w, crier), None);
}

#[test]
fn bills_and_elections_survive_saving_and_forking() {
    let (mut w, t) = world();
    keen(&mut w, t.ada);
    keen(&mut w, t.greta);
    keen(&mut w, t.hugo);
    let mayor = office(&mut w, "Mayor", election(VoteMethod::Ranked), "");
    body(&mut w, "Council", 3, Selection::Fixed, &[t.bram, t.edith, t.finn]);
    let people = Step::Referendum { franchise: "is_adult".into(), weight: "1".into(), threshold: 0.5, turnout: 0.25 };
    procedure(&mut w, false, vec![by_body("Council")], vec![people, vote_of("Council", 0.5)], None);
    let x = on_book(&mut w, ale_ban());
    op(&mut w, &[t.ada, t.bram, t.edith, t.finn, t.hugo], x, -0.6);
    op(&mut w, &[t.greta, t.ida], x, 0.6);
    go(&mut w, 1, 1.0);
    let a = repeal(&mut w, t.bram, x).unwrap();
    // Day 3: the election and the referendum are both under way, with half the town having voted.
    go(&mut w, 3, 10.0);
    for p in [t.ada, t.bram, t.edith, t.greta] { cast_ballots(&mut w, p); }
    assert!(matches!(&bill(&w, a).state, BillState::Voting { voted, .. } if voted.len() == 4));
    assert_eq!(w.gov.elections[0].ballots.len(), 4);

    let json = serde_json::to_string(&w).unwrap();
    let mut loaded: World = serde_json::from_str(&json).unwrap();
    let mut forked = w.clone();
    assert_eq!(serde_json::to_string(&loaded).unwrap(), json);
    let mut worlds = [&mut w, &mut loaded, &mut forked];
    let mut ends = Vec::new();
    for w in worlds.iter_mut() {
        go(w, 3, 12.0);
        for p in [t.finn, t.hugo, t.ida, t.joss] { cast_ballots(w, p); }
        go(w, 3, 20.0);
        assert!(w.gov.elections.is_empty());
        assert!(bill(w, a).history.iter().any(|h| h.contains("Carried by the people")), "{:?}", bill(w, a).history);
        go(w, 4, 18.0);
        assert!(passed(w, a));
        ends.push((holder(w, mayor), bill(w, a).history.clone(), w.chronicle.len(), w.rng.clone().next_u64()));
    }
    assert!(ends[0].0.is_some());
    assert_eq!(ends[0], ends[1]);
    assert_eq!(ends[0], ends[2]);
}

// ------------------------------------------------------ townspeople's bills

fn elder_levy() -> Proposal {
    let levy = Clause::Levy(Levy { label: "levy on the old".into(), base: LevyBase::Head, rate: "5".into(), who: "is_elder".into(), good: None, evasion_fine_multiple: 2.0, evasion_jail_days: 0.0 });
    Proposal { statute: Statute::draft("A levy on the old", vec![levy]), kind: BillKind::Enact, target: None }
}
fn elder_stipend() -> Proposal {
    let pay = Clause::Transfer(Transfer { label: "stipend".into(), amount: "2".into(), period: Period::Day, who: "is_elder".into() });
    Proposal { statute: Statute::draft("A stipend for the old", vec![pay]), kind: BillKind::Enact, target: None }
}
/// A stand-in for `law::direct_impact`: levies cost whoever they name five coins a day, transfers pay them two.
fn reckon(w: &World, p: PersonId, s: &Statute) -> f32 {
    s.clauses.iter().map(|c| match c {
        Clause::Levy(l) if crate::scope::person_bool(w, &l.who, p, false) => -5.0,
        Clause::Transfer(x) if crate::scope::person_bool(w, &x.who, p, false) => 2.0,
        _ => 0.0,
    }).sum()
}

#[test]
fn nobody_proposes_against_their_own_interests() {
    let (mut w, t) = world();
    let sight = Sight { impact: &reckon, foresee: false };
    office(&mut w, "Reeve", Selection::Fixed, &t.joss.0.to_string());
    procedure(&mut w, false, vec![by_office("Reeve")], vec![assent("Reeve")], None);
    let care = draft::care_set(&w, t.joss);
    assert_eq!(care[0], (t.joss, 1.0));
    // Handed only bills that would cost him, the old man introduces nothing.
    assert!(draft::judge(&mut w, t.joss, &care, &elder_levy(), sight) < 0.0);
    assert!(draft::choose(&mut w, t.joss, &care, vec![elder_levy(), elder_levy()], sight).is_none());
    assert!(draft::choose(&mut w, t.joss, &care, Vec::new(), sight).is_none());
    // Offered one that serves him among those that do not, he picks that one.
    let pick = draft::choose(&mut w, t.joss, &care, vec![elder_levy(), elder_stipend(), elder_levy()], sight).unwrap();
    assert_eq!(pick.statute.title, "A stipend for the old");
    // The same bills look the other way round to someone who would pay or not be paid: Greta cares little for Joss.
    let hers = draft::care_set(&w, t.greta);
    assert!(draft::judge(&mut w, t.greta, &hers, &elder_levy(), sight).abs() < 0.02);
    // Repealing a law that pays him is against his interests too; repealing one that costs him is not.
    let pays = on_book(&mut w, elder_stipend().statute);
    let costs = on_book(&mut w, elder_levy().statute);
    let strike = |sid: StatuteId, w: &World| Proposal { statute: w.statute(sid).unwrap().clone(), kind: BillKind::Repeal, target: Some(sid) };
    let offered = vec![strike(pays, &w)];
    assert!(draft::choose(&mut w, t.joss, &care, offered, sight).is_none());
    let offered = vec![strike(pays, &w), strike(costs, &w)];
    assert_eq!(draft::choose(&mut w, t.joss, &care, offered, sight).unwrap().target, Some(costs));
    assert!(w.polity.bills.is_empty());
}

#[test]
fn a_legislator_with_nothing_to_gain_introduces_nothing() {
    let (mut w, t) = world();
    w.settings.npc_legislation = true;
    office(&mut w, "Reeve", Selection::Fixed, &t.joss.0.to_string());
    procedure(&mut w, false, vec![by_office("Reeve")], vec![assent("Reeve")], None);
    procedure(&mut w, true, vec![by_office("Reeve")], vec![assent("Reeve")], None);
    // Everything he could propose would, by his reckoning, cost him and his: he proposes nothing.
    let bleak = Sight { impact: &|_: &World, _: PersonId, _: &Statute| -1.0, foresee: false };
    assert!(draft::survey(&w, t.joss, TOWN).len() > 50);
    assert!(draft::draft_for(&mut w, t.joss, TOWN, true, true, bleak).is_none());
    assert!(w.polity.bills.is_empty());
    // Where a stipend would pay him and his, that is what he drafts - and, having the right, introduces.
    let sight = Sight { impact: &reckon, foresee: false };
    let pr = draft::draft_for(&mut w, t.joss, TOWN, true, true, sight).unwrap();
    assert!(matches!(&pr.statute.clauses[0], Clause::Transfer(x) if crate::scope::person_bool(&w, &x.who, t.joss, false)), "{}", pr.statute.title);
    assert!(pr.statute.text.starts_with("Joss Dunmore proposes"));
    assert!(!pr.statute.summary.is_empty());
    let id = introduce(&mut w, pr.statute, Actor::Person(t.joss), pr.kind, pr.target).unwrap();
    assert!(passed(&w, id));
}

#[test]
fn drafting_in_the_morning_is_modest() {
    let (mut w, t) = world();
    w.settings.npc_legislation = true;
    let reeve = office(&mut w, "Reeve", Selection::Fixed, &t.joss.0.to_string());
    procedure(&mut w, false, vec![by_office("Reeve")], vec![assent("Reeve")], None);
    // He sits down to it on his office's day, once in four weeks at most, and never inside a forecast.
    let day = (0..7).find(|d| sits_on(BodyId(reeve.0), *d)).unwrap();
    go(&mut w, day, 1.0);
    assert_eq!(w.gov.drafted, vec![(t.joss, day)]);
    go(&mut w, day + 21, 1.0);
    assert_eq!(w.gov.drafted, vec![(t.joss, day)]);
    go(&mut w, day + 28, 1.0);
    assert_eq!(w.gov.drafted, vec![(t.joss, day + 28)]);
    w.gov.drafted.clear();
    w.settings.npc_legislation = false;
    go(&mut w, day + 56, 1.0);
    assert!(w.gov.drafted.is_empty());
}

#[test]
fn the_search_covers_the_statute_space() {
    let (mut w, t) = world();
    w.polity.jur_mut(TOWN).treasury = 5000.0;
    let levy = on_book(&mut w, Statute::draft("The Tithe", vec![Clause::Levy(Levy { label: "tithe".into(), base: LevyBase::Income, rate: "0.1".into(), who: "true".into(), good: None, evasion_fine_multiple: 2.0, evasion_jail_days: 0.0 })]));
    let all = draft::survey(&w, t.hugo, TOWN);
    let has = |f: &dyn Fn(&Clause) -> bool| all.iter().any(|p| p.kind == BillKind::Enact && p.statute.clauses.iter().any(f));
    assert!(has(&|c| matches!(c, Clause::Levy(l) if l.base == LevyBase::Wealth)));
    assert!(has(&|c| matches!(c, Clause::Levy(l) if l.base == LevyBase::Inheritance)));
    assert!(has(&|c| matches!(c, Clause::Transfer(x) if x.who == "is_elder")));
    assert!(has(&|c| matches!(c, Clause::Transfer(x) if x.who == "job == \"crafter\"")), "groups are drawn from the drafter's own records");
    assert!(has(&|c| matches!(c, Clause::Subsidy(x) if x.target == Priced::Rent)));
    assert!(has(&|c| matches!(c, Clause::Price(x) if x.target == Priced::Wage && !x.min.is_empty())));
    assert!(has(&|c| matches!(c, Clause::Conduct(x) if x.mode == Mode::Forbid && x.action == Action::BeOutside)));
    assert!(has(&|c| matches!(c, Clause::Conduct(x) if x.mode == Mode::Require && x.action.is_duty())));
    assert!(has(&|c| matches!(c, Clause::PublicWorks(_))));
    assert!(has(&|c| matches!(c, Clause::Research { field: Field::Medicine, .. })));
    assert!(has(&|c| matches!(c, Clause::Unit(_))));
    assert!(has(&|c| matches!(c, Clause::Instrument(_))));
    assert!(has(&|c| matches!(c, Clause::Office(d) if matches!(d.selection, Selection::Election { .. }))), "making an office elective");
    assert!(has(&|c| matches!(c, Clause::Body(_))), "creating a council");
    assert!(has(&|c| matches!(c, Clause::Procedure(p) if p.steps.iter().any(|s| matches!(s, Step::Referendum { .. })))));
    // Changes to the numbers in the law that stands, and its repeal.
    assert!(all.iter().any(|p| p.statute.title == "The Tithe (amended)" && matches!(&p.statute.clauses[0], Clause::Levy(l) if l.rate == "0.05") && matches!(p.statute.clauses.last(), Some(Clause::Repeal { statutes }) if statutes == &vec![levy])));
    assert!(all.iter().any(|p| p.kind == BillKind::Repeal && p.target == Some(levy)));
    // Every draft is plain data in the statute format, and says where it applies.
    for p in &all {
        let back: Statute = serde_json::from_str(&serde_json::to_string(&p.statute).unwrap()).unwrap();
        assert_eq!(back.clauses.len(), p.statute.clauses.len());
        assert!(!p.statute.title.is_empty());
        if p.kind == BillKind::Enact { assert!(!p.statute.summary.is_empty(), "{}", p.statute.title); }
    }
    // Spending the treasury cannot bear comes paired with a levy that covers it, or not at all.
    w.polity.jur_mut(TOWN).treasury = 0.0;
    let all = draft::survey(&w, t.hugo, TOWN);
    assert!(all.iter().any(|p| p.statute.title.contains(", paid for by ")));
    assert!(!all.iter().any(|p| p.kind == BillKind::Enact && p.statute.clauses.len() == 1 && matches!(&p.statute.clauses[0], Clause::Transfer(_))));
    // In a ward, drafts are for the ward.
    assert!(draft::survey(&w, t.hugo, SOUTH).iter().all(|p| p.kind == BillKind::Repeal || p.statute.jurisdiction == "South"));
    // An abolition mends the procedure it would otherwise break.
    office(&mut w, "Reeve", Selection::Fixed, &t.ada.0.to_string());
    procedure(&mut w, false, vec![by_office("Reeve"), by_office("Sovereign")], vec![assent("Reeve"), assent("Sovereign")], None);
    procedure(&mut w, true, vec![by_office("Reeve"), by_office("Sovereign")], vec![assent("Reeve"), assent("Sovereign")], None);
    let all = draft::survey(&w, t.ada, TOWN);
    let abolition = all.iter().find(|p| p.statute.title == "Abolition of the Sovereign").unwrap();
    assert!(matches!(&abolition.statute.clauses[1], Clause::Procedure(p) if p.proposers.len() == 1 && p.steps.len() == 1));
    assert!(!all.iter().any(|p| p.statute.title == "Abolition of the Reeve"), "nobody drafts away their own office");
}

// ------------------------------------------------------------------ unrest

#[test]
fn who_takes_to_the_streets() {
    let (mut w, t) = world();
    let x = on_book(&mut w, ale_ban());
    let asked = |w: &mut World, p: PersonId| { let v = wants_to_protest(w, p); w.person_mut(p).civic.stints_today = 0; v };
    // (Leave pay out of it to begin with: nobody here has work to miss.)
    for p in adults(&t) { w.person_mut(p).job = None; }
    assert!(!asked(&mut w, t.ada), "the content stay home");
    // A law she has found bad to live under is a quarrel, and with ordinary nerve and deep enough distrust she goes.
    op(&mut w, &[t.ada], x, -0.8);
    assert!((stake_in_change(&w, t.ada) - 0.8).abs() < 1e-6);
    assert_eq!(grudges(&w, t.ada), vec![(x, 0.8)]);
    assert!(!asked(&mut w, t.ada), "a grudge alone does not carry someone of ordinary nerve into an empty plaza");
    w.person_mut(t.ada).trust = 0.1;
    assert!(grievance(&w, t.ada) > 0.5);
    assert!(asked(&mut w, t.ada));
    assert_eq!(w.person(t.ada).civic.cause, Some(x), "and it is that law she is out against");
    // A mild dislike - what an ordinary tax earns - is not a grudge.
    op(&mut w, &[t.bram], x, -0.2);
    assert!(grudges(&w, t.bram).is_empty() && !asked(&mut w, t.bram));
    // A fall from what one is used to is a grievance too.
    w.person_mut(t.ada).trust = 0.5;
    assert!(!asked(&mut w, t.ada));
    w.person_mut(t.ada).civic.accustomed = 0.4;
    w.person_mut(t.ada).civic.accustomed_set = true;
    w.person_mut(t.ada).wellbeing.total = 0.0;
    assert!(asked(&mut w, t.ada));
    w.person_mut(t.ada).trust = 0.1;
    // The timid wait for a crowd.
    w.person_mut(t.ada).prefs[Pref::Risk] = 0.0;
    w.person_mut(t.ada).civic.accustomed = 0.0;
    assert!(!asked(&mut w, t.ada));
    w.gov.unrest.out_now = 4;
    assert!(asked(&mut w, t.ada));
    w.gov.unrest.out_now = 0;
    w.gov.unrest.share_yesterday = 0.6;
    assert!(asked(&mut w, t.ada));
    // But no crowd draws out someone with no quarrel.
    assert!(!asked(&mut w, t.hugo));
    // Having been out once today, there is less to say the second time and the third.
    w.person_mut(t.ada).prefs[Pref::Risk] = 0.5;
    w.gov.unrest.share_yesterday = 0.0;
    assert!(wants_to_protest(&mut w, t.ada));
    assert_eq!(w.person(t.ada).civic.stints_today, 1);
    let mut times = 1;
    while wants_to_protest(&mut w, t.ada) { times += 1; assert!(times < 10); }
    assert!(times <= 3);
    w.person_mut(t.ada).civic.stints_today = 0;
    // An afternoon in the plaza is an afternoon's pay: with work to go to and nothing put by, she cannot spare it - except on the rest day.
    w.person_mut(t.ada).trust = 0.25;
    assert!(asked(&mut w, t.ada));
    w.person_mut(t.ada).job = Some(Job { firm: t.farm, wage: 9.0, role: Role::Farmer, since_day: 0, owner: false });
    let hh = w.person(t.ada).household;
    w.households[hh.ix()].money = 0.0;
    assert!(!asked(&mut w, t.ada));
    w.slot = REST_DAY * SLOTS_PER_DAY + 40;
    assert!(asked(&mut w, t.ada));
    w.slot = 0;
    w.person_mut(t.ada).job = None;
    w.person_mut(t.ada).trust = 0.1;
    // Those with an office to lose have more to lose than to gain.
    let mut d = office_def("Reeve", Selection::Fixed, &t.ada.0.to_string());
    d.powers = vec![Power::Judge];
    apply_office(&mut w, TOWN, &d, None);
    assert!(!asked(&mut w, t.ada));
    abolish(&mut w, TOWN, "Reeve");
    assert!(asked(&mut w, t.ada));
    // Not from a cell, not as a child.
    w.person_mut(t.ada).jailed_until = Some(u32::MAX);
    assert!(!asked(&mut w, t.ada));
    w.person_mut(t.ada).jailed_until = None;
    assert!(!asked(&mut w, t.cai));
    // Inside a forecast people take to the plaza as they would outside one: a forecast must show what a hated law brings.
    w.depth = 1;
    assert!(asked(&mut w, t.ada));
    w.depth = 0;
    // The player decides for the person they live as.
    seat(&mut w, t.sovereign, None, "abdicated");
    possess(&mut w, Some(t.ada)).unwrap();
    w.polity.player.overrides.protest = Some(false);
    assert!(!asked(&mut w, t.ada));
    possess(&mut w, Some(t.greta)).unwrap();
    w.polity.player.overrides.protest = Some(true);
    assert!(asked(&mut w, t.greta));
}

/// Four of the eight adults hate a statute and have been out three days running; two others are the watch.
fn risen(watch_trust: f32, watch_view: f32) -> (World, Tiny, StatuteId) {
    let (mut w, t) = world();
    let x = on_book(&mut w, ale_ban());
    let rebels = [t.ada, t.bram, t.edith, t.finn];
    for p in rebels {
        w.person_mut(p).trust = 0.1;
        w.person_mut(p).set_opinion(x, -0.8);
        // Bold enough to face an armed watch over it.
        w.person_mut(p).prefs[Pref::Risk] = 1.0;
        if p != t.ada { w.person_mut(p).befriend(t.ada, 0.9); }
    }
    watch(&mut w, &[t.greta, t.joss], "Sovereign");
    for p in [t.greta, t.joss] {
        let per = w.person_mut(p);
        per.trust = watch_trust;
        per.prefs[Pref::Conformity] = watch_trust;
        per.set_opinion(x, watch_view);
    }
    for day in 0..3 {
        go(&mut w, day, 12.0);
        for p in rebels { w.person_mut(p).civic.protesting = true; }
        go(&mut w, day, 13.0);
        assert!(w.person(t.ada).civic.out_today);
        assert_eq!(w.gov.unrest.out_now, 4);
        assert!(w.gov.unrest.uprising.is_none());
        end_of_day(&mut w);
        assert_eq!(w.gov.unrest.streak, day as u32 + 1);
    }
    assert!(w.gov.unrest.uprising.is_some());
    assert!(w.person(t.ada).civic.rebelling && !w.person(t.hugo).civic.rebelling);
    assert_eq!(w.person(t.ada).civic.days_out, 3);
    assert!(chronicled(&w, "has risen against its government"));
    assert!(wants_to_protest(&mut w, t.ada));
    (w, t, x)
}

#[test]
fn a_rising_put_down() {
    let (mut w, t, _) = risen(0.9, 0.8);
    // The watch thinks well of the law and of the government.
    assert!(unrest::loyalty(&w, t.greta, &unrest::opposed_statutes(&w, &[t.ada, t.bram]), &[t.ada, t.bram]) > 0.0);
    go(&mut w, 3, 12.0);
    end_of_day(&mut w);
    assert!(w.gov.unrest.uprising.is_none());
    assert!(chronicled(&w, "The rising was put down: 4 townspeople against 2 of the watch"));
    assert!(chronicled(&w, "No statute forbids protest"));
    assert_eq!(holder(&w, t.sovereign), Some(Actor::Player));
    assert_eq!((w.polity.player.deposed, w.gov.unrest.risings, w.gov.unrest.toppled), (0, 1, 0));
    assert!(w.persons.iter().all(|p| !p.civic.rebelling));
    assert_eq!(w.gov.unrest.quiet_until, 10);
    assert!(w.person(t.hugo).felt.disorder > 0.0);
    // The town does not rise again while it is still licking its wounds.
    for day in 4..8 {
        go(&mut w, day, 12.0);
        for p in [t.ada, t.bram, t.edith, t.finn] { w.person_mut(p).civic.out_today = true; }
        end_of_day(&mut w);
        assert!(w.gov.unrest.uprising.is_none());
    }
}

#[test]
fn ringleaders_are_punished_only_as_the_statutes_allow() {
    let (mut w, _, _) = risen(0.9, 0.8);
    on_book(&mut w, ban(Action::Protest, "true", 5.0));
    go(&mut w, 3, 12.0);
    end_of_day(&mut w);
    assert!(chronicled(&w, "The rising was put down"));
    assert!(chronicled(&w, "the ringleaders were punished under \"Ban on protest\""));
    assert!(!chronicled(&w, "No statute forbids protest"));
}

#[test]
fn a_rising_that_wins_and_a_leader_who_keeps_power() {
    let (mut w, t, _) = risen(0.1, -0.8);
    // The watch has no more love for the law or the government than the crowd has.
    assert!(unrest::loyalty(&w, t.greta, &unrest::opposed_statutes(&w, &[t.ada, t.bram]), &[t.ada, t.bram]) < -0.25);
    let pr = &mut w.person_mut(t.ada).prefs;
    for (k, v) in [(Pref::Esteem, 1.0), (Pref::Risk, 1.0), (Pref::Leisure, 0.0), (Pref::Community, 0.0), (Pref::Family, 0.0), (Pref::Fairness, 0.0), (Pref::Autonomy, 0.0)] { pr[k] = v; }
    go(&mut w, 3, 12.0);
    end_of_day(&mut w);
    assert!(chronicled(&w, "The rising carried the day: 4 townspeople, 2 of the watch with them, against 0 of the watch. Nobody was killed."));
    assert!(chronicled(&w, "The rebels struck \"Ban on consume\" from the book"));
    assert_eq!((w.polity.player.deposed, w.gov.unrest.toppled), (1, 1));
    assert!(chronicled(&w, "holds no office"));
    // Ada wants the office and fears nothing: she keeps it, decree and all.
    assert_eq!(holder(&w, t.sovereign), person(t.ada));
    assert!(w.polity.office(t.sovereign).def.powers.contains(&Power::Decree));
    assert!(chronicled(&w, "Ada Ashdown, who has taken the vacant offices and will rule"));
    assert!(w.gov.unrest.uprising.is_none() && w.persons.iter().all(|p| !p.civic.rebelling));
    assert!(w.person(t.bram).trust >= 0.5, "it is their government now");
    assert_eq!(w.gov.unrest.quiet_until, 17);
}

#[test]
fn a_rising_that_wins_and_a_leader_who_gives_power_away() {
    let (mut w, t, _) = risen(0.1, -0.8);
    let pr = &mut w.person_mut(t.ada).prefs;
    for (k, v) in [(Pref::Esteem, 0.0), (Pref::Risk, 0.0), (Pref::Leisure, 0.5), (Pref::Community, 1.0), (Pref::Family, 1.0), (Pref::Fairness, 1.0), (Pref::Autonomy, 1.0)] { pr[k] = v; }
    go(&mut w, 3, 12.0);
    end_of_day(&mut w);
    assert_eq!(w.polity.player.deposed, 1);
    // Ada has no wish to rule and cares for everyone's say: lawmaking goes to the people.
    assert!(chronicled(&w, "handed lawmaking to the people"));
    let town = w.polity.jur(TOWN);
    assert!(matches!(town.procedure.proposers[0], Proposer::Initiative { .. }));
    assert!(matches!(town.procedure.steps[0], Step::Referendum { .. }));
    assert!(matches!(town.amend.steps[0], Step::Referendum { threshold, .. } if threshold > 0.5));
    let sov = w.polity.office(t.sovereign);
    assert!(!sov.def.powers.contains(&Power::Decree) && sov.def.powers.contains(&Power::Command));
    assert!(matches!(sov.def.selection, Selection::Election { .. }));
    assert_eq!(sov.holder, None);
    assert!(w.gov.elections.iter().any(|e| e.seat == SeatRef::Office(t.sovereign)));
    // And any adult may now carry a bill to the vote.
    assert!(can_propose(&w, Actor::Person(t.hugo), TOWN, false));
    assert!(!can_propose(&w, Actor::Player, TOWN, false));
}

#[test]
fn settlements() {
    let (mut w, t) = world();
    seat(&mut w, t.sovereign, None, "overthrown");
    let vacated = [t.sovereign];
    let set = |w: &mut World, v: [f32; 7]| {
        let pr = &mut w.person_mut(t.ada).prefs;
        for (k, x) in [Pref::Esteem, Pref::Risk, Pref::Leisure, Pref::Community, Pref::Family, Pref::Fairness, Pref::Autonomy].into_iter().zip(v) { pr[k] = x; }
    };
    // Someone who likes office and also cares that others have a say prefers a council to a plebiscite.
    set(&mut w, [1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0]);
    assert!(unrest::direct_stake(&w, t.ada, &vacated, Settlement::Council) > unrest::direct_stake(&w, t.ada, &vacated, Settlement::Plebiscite));
    assert!(unrest::direct_stake(&w, t.ada, &vacated, Settlement::Plebiscite) > 0.0);
    assert_eq!(unrest::direct_stake(&w, t.ada, &vacated, Settlement::Stand), 0.0);
    // Someone for whom every course is a burden chooses none of them: no settlement against their own interests.
    set(&mut w, [0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
    for s in [Settlement::Rule, Settlement::Council, Settlement::Plebiscite] { assert!(unrest::direct_stake(&w, t.ada, &vacated, s) < 0.0); }
    assert_eq!(unrest::choose_settlement(&mut w, t.ada, &vacated), Settlement::Stand);
    unrest::apply_settlement(&mut w, t.ada, &vacated, Settlement::Stand);
    assert_eq!(holder(&w, t.sovereign), None);
    assert!(w.polity.office(t.sovereign).def.powers.contains(&Power::Decree));
    // The council settlement, applied: an elected Council through which all lawmaking runs, the old office answering to it.
    unrest::apply_settlement(&mut w, t.ada, &vacated, Settlement::Council);
    let council = w.polity.body_by_name(TOWN, "Council").unwrap();
    assert!(matches!(w.polity.body(council).def.selection, Selection::Election { .. }));
    assert!(w.gov.elections.iter().any(|e| e.seat == SeatRef::Body(council)));
    let town = w.polity.jur(TOWN);
    assert!(matches!(&town.procedure.proposers[..], [Proposer::Body { name }] if name == "Council"));
    assert!(matches!(&town.procedure.steps[..], [Step::Body { name, .. }] if name == "Council"));
    assert!(matches!(&town.amend.steps[..], [Step::Body { threshold, .. }] if *threshold > 0.6));
    let sov = w.polity.office(t.sovereign);
    assert_eq!(sov.holder, person(t.ada));
    assert!(!sov.def.powers.contains(&Power::Decree));
    assert!(matches!(&sov.def.selection, Selection::Appointment { appointer } if appointer == "Council"));
    assert!(!can_propose(&w, Actor::Person(t.ada), TOWN, false), "the interim holder cannot decree or propose");
}

#[test]
fn a_rising_melts_away_when_its_cause_is_removed() {
    let (mut w, t, x) = risen(0.9, 0.8);
    // Overnight the government gives way: the crowd's quarrel with the law is gone, and with the government.
    for p in [t.ada, t.bram, t.edith, t.finn] { w.person_mut(p).set_opinion(x, 0.2); w.person_mut(p).trust = 0.6; }
    go(&mut w, 3, 12.0);
    end_of_day(&mut w);
    assert!(chronicled(&w, "The rising melted away"));
    assert!(w.gov.unrest.uprising.is_none());
    assert_eq!(holder(&w, t.sovereign), Some(Actor::Player));
    assert!(w.persons.iter().all(|p| !p.civic.rebelling));
}

#[test]
fn nothing_happens_inside_a_forecast() {
    let (mut w, t) = world();
    keen(&mut w, t.greta);
    w.depth = 1;
    let mayor = office(&mut w, "Mayor", election(VoteMethod::Plurality), "");
    let lot = office(&mut w, "Crier", Selection::Lottery { pool: "true".into() }, "");
    // The structure changes; nothing is set in motion.
    assert!(w.polity.office_by_name(TOWN, "Mayor").is_some());
    assert!(w.gov.elections.is_empty() && holder(&w, mayor).is_none() && holder(&w, lot).is_none());
    for p in adults(&t) { w.person_mut(p).civic.protesting = true; }
    for _ in 0..(5 * SLOTS_PER_DAY) { tick(&mut w); }
    for _ in 0..5 { end_of_day(&mut w); }
    assert!(w.gov.unrest.uprising.is_none() && w.gov.unrest.streak == 0);
    assert!(!has_ballot(&w, t.ada));
    assert!(w.chronicle.is_empty());
}

#[test]
fn rebels_strike_only_what_most_of_them_hold_against_the_government() {
    let (mut w, t) = world();
    let ale = on_book(&mut w, ale_ban());
    let theft = on_book(&mut w, ban(Action::Steal, "true", 5.0));
    let crowd = [t.ada, t.bram, t.edith, t.finn];
    op(&mut w, &crowd, ale, -0.8);
    // One of them is a thief with every reason to hate the law against theft; the rest have no quarrel with it.
    op(&mut w, &[t.ada], theft, -0.95);
    assert_eq!(unrest::opposed_statutes(&w, &crowd), vec![ale]);
    // A dislike no stronger than an ordinary tax earns is not a thing to strike a statute for.
    op(&mut w, &crowd, ale, -0.2);
    assert!(unrest::opposed_statutes(&w, &crowd).is_empty());
}

#[test]
fn rebels_turn_out_those_they_blame() {
    let (mut w, t) = world();
    let reeve = office(&mut w, "Reeve", Selection::Fixed, &t.greta.0.to_string());
    let council = body(&mut w, "Council", 3, Selection::Fixed, &[t.hugo, t.ida, t.joss]);
    let rebels = [t.ada, t.bram, t.edith, t.finn];
    for p in rebels { w.person_mut(p).trust = 0.4; }
    // A statute the Reeve put their name to and decreed: the Reeve goes, the Sovereign who had no hand in it stays.
    let x = on_book(&mut w, ale_ban());
    { let s = w.statute_mut(x).unwrap(); s.sponsor = Some(Actor::Person(t.greta)); s.passed_by = "decree".into(); }
    assert_eq!(unrest::blamed(&w, &rebels, &[x], false), (vec![reeve], vec![]));
    // One the Council voted: the Council is turned out as well as whoever proposed it.
    w.statute_mut(x).unwrap().passed_by = "vote of the Council".into();
    assert_eq!(unrest::blamed(&w, &rebels, &[x], false), (vec![reeve], vec![council]));
    // If the watch was set on them, or they find the government as such not rightful, those who rule go too.
    assert!(unrest::blamed(&w, &rebels, &[x], true).0.contains(&t.sovereign));
    for p in rebels { w.person_mut(p).trust = 0.1; }
    assert!(unrest::blamed(&w, &rebels, &[x], false).0.contains(&t.sovereign));
    // Nobody who stood with the crowd is turned out.
    assert!(!unrest::blamed(&w, &[t.ada, t.bram, t.greta], &[x], false).0.contains(&reeve));
}

#[test]
fn a_full_plaza_does_not_rise_over_little() {
    let (mut w, t) = world();
    let x = on_book(&mut w, ale_ban());
    let crowd = [t.ada, t.bram, t.edith, t.finn];
    // They dislike the law enough to stand in the plaza, but still find the government rightful.
    for p in crowd { w.person_mut(p).set_opinion(x, -0.5); }
    for day in 0..4 {
        go(&mut w, day, 12.0);
        for p in crowd { w.person_mut(p).civic.protesting = true; }
        go(&mut w, day, 13.0);
        end_of_day(&mut w);
    }
    assert!(w.gov.unrest.streak >= unrest::UPRISING_DAYS);
    assert!(w.gov.unrest.uprising.is_none() && w.gov.unrest.risings == 0);
    assert!(chronicled(&w, "ready to go further than shouting"));
    assert_eq!(protest_against(&w, x), 0.5);
    assert_eq!(holder(&w, t.sovereign), Some(Actor::Player));
}

#[test]
fn one_statute_on_a_matter() {
    let (mut w, t) = world();
    let stipend = |who: &str| Clause::Transfer(Transfer { label: "stipend".into(), amount: "1".into(), period: Period::Day, who: who.into() });
    let pays = |pr: &Proposal, who: &str| pr.kind == BillKind::Enact && pr.statute.clauses.iter().any(|c| matches!(c, Clause::Transfer(x) if x.who == who));
    let amends = |pr: &Proposal| pr.statute.clauses.iter().any(|c| matches!(c, Clause::Repeal { .. }));
    assert!(draft::survey(&w, t.joss, TOWN).iter().any(|pr| pays(pr, "is_elder") && !amends(pr)));
    // Once the old have a stipend, nobody drafts them a second: the only drafts that pay them are amendments of the first.
    let x = on_book(&mut w, Statute::draft("A stipend for the old", vec![stipend("is_elder")]));
    let all = draft::survey(&w, t.joss, TOWN);
    assert!(all.iter().filter(|pr| pays(pr, "is_elder")).all(amends));
    assert!(all.iter().any(|pr| pays(pr, "is_elder") && amends(pr) && pr.statute.title == "A stipend for the old (amended)"));
    assert!(all.iter().any(|pr| pays(pr, "is_child") && !amends(pr)), "other matters are still open");
    // And while a bill to strike it is before the town, nobody drafts another change to it.
    body(&mut w, "Council", 3, Selection::Fixed, &[t.bram, t.edith, t.finn]);
    procedure(&mut w, false, vec![by_body("Council")], vec![vote_of("Council", 0.5)], None);
    repeal_bill(&mut w, t.bram, x).unwrap();
    assert!(w.polity.bills.iter().any(|b| b.target == Some(x) && !matches!(b.state, BillState::Passed | BillState::Failed { .. })));
    let all = draft::survey(&w, t.joss, TOWN);
    assert!(!all.iter().any(|pr| pr.target == Some(x) || pr.statute.clauses.iter().any(|c| matches!(c, Clause::Repeal { statutes } if statutes.contains(&x)))));
}

#[test]
fn a_body_needs_half_its_members_to_decide() {
    let (mut w, t) = world();
    body(&mut w, "Council", 5, Selection::Fixed, &[t.bram, t.edith, t.finn, t.hugo, t.ida]);
    procedure(&mut w, false, vec![by_body("Council")], vec![vote_of("Council", 0.5)], None);
    let x = on_book(&mut w, ale_ban());
    // Two want it gone; three do not care either way.
    op(&mut w, &[t.bram, t.edith], x, -0.6);
    let a = repeal(&mut w, t.bram, x).unwrap();
    go(&mut w, 8, 18.0);
    assert!(fell(&w, a).contains("too few of the Council voted"), "{}", fell(&w, a));
    // With a third behind it, it carries.
    op(&mut w, &[t.finn], x, -0.6);
    let b = repeal(&mut w, t.bram, x).unwrap();
    go(&mut w, 16, 18.0);
    assert!(passed(&w, b), "{}", fell(&w, b));
}
