//! Tests of the law module against `testkit::tiny_world()`. The other
//! modules are stubs here (nobody is ever caught; the economy moves nothing),
//! so these exercise the law's own logic.
use super::*;
use crate::polity::{Actor, Body, Office};
use crate::testkit::{ban, tiny_world, Tiny, NORTH, SOUTH, TOWN};

fn clause(json: &str) -> Clause { serde_json::from_str(json).unwrap_or_else(|e| panic!("bad clause {json}: {e}")) }
fn statute(title: &str, clauses: &[&str]) -> Statute { Statute::draft(title, clauses.iter().map(|c| clause(c)).collect()) }

/// Someone who always keeps this statute: conformist, trusting, and in favour of it.
fn dutiful(w: &mut World, p: PersonId, sid: StatuteId) {
    let x = w.person_mut(p);
    x.prefs[Pref::Conformity] = 1.0;
    x.prefs[Pref::Risk] = 0.0;
    x.trust = 1.0;
    x.set_opinion(sid, 1.0);
}
/// Someone with no scruples and no fear.
fn scofflaw(w: &mut World, p: PersonId) {
    let x = w.person_mut(p);
    x.prefs[Pref::Conformity] = 0.0;
    x.prefs[Pref::Risk] = 1.0;
}
fn everyone_dutiful(w: &mut World, sid: StatuteId) { for p in w.present() { dutiful(w, p, sid); } }
fn treasury(w: &World, j: JurId) -> f32 { w.polity.jur(j).treasury }
fn total_money(w: &World) -> f32 { w.households.iter().map(|h| h.money).sum::<f32>() + w.polity.jurisdictions.iter().map(|j| j.treasury).sum::<f32>() }
fn has(w: &World, p: PersonId, status: &str) -> bool { w.status_ix(status).map(|i| w.person(p).has_status(i)).unwrap_or(false) }
fn holders(w: &World, status: &str) -> Vec<PersonId> { w.present().into_iter().filter(|p| has(w, *p, status)).collect() }
fn near(a: f32, b: f32) -> bool { (a - b).abs() < 0.01 }
fn ale(place: PlaceId, value: f32) -> Act { Act::new(Action::Consume, place, value).good(Good::Ale, 2.2, 1.0) }

// ------------------------------------------------------------------ conduct

#[test]
fn a_ban_is_kept_or_broken_by_conscience_and_risk() {
    let (mut w, t) = tiny_world();
    let id = enact(&mut w, ban(Action::Consume, "good == 'ale'", 5.0), "decree");
    dutiful(&mut w, t.ada, id);
    scofflaw(&mut w, t.finn);

    assert_eq!(attempt(&mut w, t.ada, &ale(t.tavern, 2.0)), Verdict::Refrained(id));
    assert_eq!(w.person(t.ada).wishes.len(), 1);
    assert!(near(w.person(t.ada).felt.constrained, 2.0));
    assert_eq!(w.person(t.ada).felt.slighted, 0.0, "a rule for everyone slights nobody");
    assert!(lived_impact(&w, t.ada, id) < 0.0);

    let v = attempt(&mut w, t.finn, &ale(t.tavern, 2.0));
    assert_eq!(v, Verdict::Violated(id));
    assert!(v.proceeds());
    assert_eq!(w.person(t.finn).felt.constrained, 0.0);

    let st = &w.statute(id).unwrap().stats;
    assert_eq!((st.refrained, st.offences, st.today_refrained, st.today_offences), (1, 1, 1, 1));

    // Other goods are untouched, and the scrupulous know what is forbidden.
    let food = Act::new(Action::Consume, t.tavern, 2.0).good(Good::Food, 2.0, 1.0);
    assert_eq!(attempt(&mut w, t.ada, &food), Verdict::Lawful);
    assert!(permitted(&w, t.ada, &food));
    assert!(!permitted(&w, t.ada, &ale(t.tavern, 2.0)));

    end_of_day(&mut w);
    assert!(near(w.statute(id).unwrap().stats.flout_rate, 0.1));
}

#[test]
fn a_rule_for_a_group_slights_those_it_bites() {
    let (mut w, t) = tiny_world();
    let mut s = ban(Action::Consume, "good == 'ale'", 5.0);
    if let Clause::Conduct(c) = &mut s.clauses[0] { c.who = "sex == 'female'".into(); }
    let id = enact(&mut w, s, "decree");
    dutiful(&mut w, t.ada, id);
    dutiful(&mut w, t.bram, id);
    assert_eq!(attempt(&mut w, t.ada, &ale(t.tavern, 3.0)), Verdict::Refrained(id));
    assert!(near(w.person(t.ada).felt.slighted, 3.0));
    assert_eq!(attempt(&mut w, t.bram, &ale(t.tavern, 3.0)), Verdict::Lawful);
    // The felt cost of one thwarted act is capped.
    assert_eq!(attempt(&mut w, t.ada, &ale(t.plaza, 50.0)), Verdict::Refrained(id));
    assert!(near(w.person(t.ada).felt.constrained, 15.0));
}

#[test]
fn wishes_are_capped_and_repeats_within_the_hour_fold() {
    let (mut w, t) = tiny_world();
    for _ in 0..5 { attempt(&mut w, t.ada, &ale(t.tavern, 1.0)); }
    assert_eq!(w.person(t.ada).wishes.len(), 1);
    assert!(near(w.person(t.ada).wishes[0].value, 5.0));
    for i in 0..120 {
        w.slot += 8;
        let act = if i % 2 == 0 { ale(t.tavern, 1.0) } else { Act::new(Action::Visit, t.plaza, 0.0) };
        attempt(&mut w, t.ada, &act);
    }
    let wishes = &w.person(t.ada).wishes;
    assert_eq!(wishes.len(), 40);
    assert!(wishes.iter().filter(|x| x.value > 0.0).count() >= 30, "worthless occasions are forgotten first");
}

#[test]
fn ward_statutes_bind_only_in_their_ward() {
    let (mut w, t) = tiny_world();
    let mut s = ban(Action::Work, "true", 5.0);
    s.jurisdiction = "South".into();
    let id = enact(&mut w, s, "decree");
    assert_eq!(w.statute(id).unwrap().jur, SOUTH);
    let (shop, farm) = (w.firm(t.workshop).place, w.firm(t.farm).place);
    assert!(applies_at(&w, id, shop));
    assert!(!applies_at(&w, id, farm));
    assert!(!applies_at(&w, id, t.plaza));
    dutiful(&mut w, t.hugo, id);
    dutiful(&mut w, t.bram, id);
    assert_eq!(attempt(&mut w, t.hugo, &Act::new(Action::Work, shop, 9.0)), Verdict::Refrained(id));
    // A northerner working in the south is bound; a southerner working in the north is not.
    assert_eq!(attempt(&mut w, t.bram, &Act::new(Action::Work, shop, 9.0)), Verdict::Refrained(id));
    assert_eq!(attempt(&mut w, t.hugo, &Act::new(Action::Work, farm, 9.0)), Verdict::Lawful);

    // A ward's levy falls on those who live there and is paid to the ward.
    let mut tithe = statute("South Tithe", &[r#"{"type":"levy","base":"income","rate":"0.2"}"#]);
    tithe.jurisdiction = "South".into();
    let tid = enact(&mut w, tithe, "decree");
    assert!(near(pay_income(&mut w, t.hugo, 10.0, IncomeKind::Wage), 8.0));
    assert!(near(pay_income(&mut w, t.bram, 10.0, IncomeKind::Wage), 10.0));
    assert!(near(treasury(&w, SOUTH), 2.0));
    assert!(near(treasury(&w, TOWN), 200.0));
    assert!(near(w.statute(tid).unwrap().stats.revenue, 2.0));
    assert!(near(direct_impact(&w, t.bram, w.statute(tid).unwrap()), 0.0));
    assert!(direct_impact(&w, t.hugo, w.statute(tid).unwrap()) < -1.0);
}

#[test]
fn duties_bind_and_are_tallied() {
    let (mut w, t) = tiny_world();
    let id = enact(&mut w, statute("Schooling", &[r#"{"type":"conduct","mode":"require","action":"attend_school","who":"age >= 6 && age < 14","sanction":{"fine":"3"}}"#]), "decree");
    let d = duty(&w, t.cai, Action::AttendSchool).expect("a twelve-year-old is bound");
    assert_eq!(d, Duty { statute: id, clause: 0 });
    assert!(duty(&w, t.ada, Action::AttendSchool).is_none());
    assert!(duty(&w, t.cai, Action::HoldJob).is_none());
    assert_eq!(duty_clause(&w, d).unwrap().action, Action::AttendSchool);
    assert!(!duty_outcome(&mut w, t.cai, d, true, 1.0));
    assert!(near(w.person(t.cai).felt.constrained, 1.0));
    assert!(near(w.person(t.cai).felt.slighted, 1.0));
    assert!(!duty_outcome(&mut w, t.cai, d, false, 1.0));
    let st = &w.statute(id).unwrap().stats;
    assert_eq!((st.refrained, st.offences), (1, 1));
    // The guardian decides, and a dutiful one does not shirk.
    dutiful(&mut w, t.bram, id);
    assert!(!would_shirk(&mut w, t.cai, d, 1.0));
}

// ------------------------------------------------------------------- fiscal

#[test]
fn a_progressive_income_levy_withholds_the_right_amount() {
    let (mut w, t) = tiny_world();
    let id = enact(&mut w, statute("Income Tax", &[r#"{"type":"levy","base":"income","rate":"income > 15 ? 0.3 : 0.1","who":"is_adult"}"#]), "decree");
    let before = w.hh_of(t.bram).money;
    assert!(near(pay_income(&mut w, t.bram, 10.0, IncomeKind::Wage), 9.0));
    assert!(near(w.hh_of(t.bram).money, before + 9.0));
    assert!(near(treasury(&w, TOWN), 201.0));
    w.person_mut(t.finn).income.avg = 20.0;
    assert!(near(pay_income(&mut w, t.finn, 10.0, IncomeKind::Wage), 7.0));
    assert!(near(treasury(&w, TOWN), 204.0));
    assert!(near(w.polity.jur(TOWN).revenue_today, 4.0));
    assert!(near(w.statute(id).unwrap().stats.revenue, 4.0));
    assert!(near(w.person(t.finn).income.tax, 3.0));
    assert!(near(w.person(t.finn).income.wage, 10.0));
    // Benefits are not income for this purpose.
    assert!(near(pay_income(&mut w, t.finn, 10.0, IncomeKind::Transfer), 10.0));
    assert!(near(expected_wage_tax(&w, t.bram, 9.0), 0.1));
    assert!(near(expected_wage_tax(&w, t.bram, 30.0), 0.3));
    // Bram's record: a wage of 9 and his half of the 1.6 a day the let house brings in.
    assert!(near(direct_impact(&w, t.bram, w.statute(id).unwrap()), -0.98));
    assert!(near(lived_impact(&w, t.bram, id), -1.0 / 7.0));
}

#[test]
fn a_transfer_from_an_empty_treasury_is_paid_pro_rata() {
    let (mut w, t) = tiny_world();
    w.polity.jur_mut(TOWN).treasury = 10.0;
    let id = enact(&mut w, statute("Dole", &[r#"{"type":"transfer","amount":"4","period":"day","who":"is_adult"}"#]), "decree");
    let money = total_money(&w);
    let before = w.hh_of(t.greta).money;
    start_of_day(&mut w);
    // Eight adults are owed 32 coins; ten are there.
    assert!(near(w.hh_of(t.greta).money, before + 1.25));
    assert!(treasury(&w, TOWN).abs() < 0.01);
    assert!(near(w.polity.jur(TOWN).shortfall_today, 22.0));
    assert!(near(w.polity.jur(TOWN).spending_today, 10.0));
    assert!(near(w.person(t.greta).fiscal.short_today, 2.75));
    assert!(near(w.statute(id).unwrap().stats.paid_out, 10.0));
    assert!(near(total_money(&w), money), "transfers move coin, they do not make it");
    assert!(near(direct_impact(&w, t.greta, w.statute(id).unwrap()), 4.0));
    assert!(near(direct_impact(&w, t.cai, w.statute(id).unwrap()), 0.0));
}

#[test]
fn a_childs_allowance_goes_to_the_head_of_the_household() {
    let (mut w, t) = tiny_world();
    let id = enact(&mut w, statute("Child Allowance", &[r#"{"type":"transfer","amount":"1","period":"day","who":"is_child"}"#]), "decree");
    let before = w.hh_of(t.cai).money;
    start_of_day(&mut w);
    assert!(near(w.hh_of(t.cai).money, before + 2.0));
    assert!(near(w.person(t.bram).income.transfer, 2.0), "the eldest adult receives it");
    assert!(near(direct_impact(&w, t.bram, w.statute(id).unwrap()), 2.0));
    assert!(near(direct_impact(&w, t.ada, w.statute(id).unwrap()), 0.0));
}

#[test]
fn evaders_hide_income_until_the_audit() {
    let (mut w, t) = tiny_world();
    let id = enact(&mut w, statute("Heavy Tax", &[r#"{"type":"levy","base":"wage","rate":"0.5"}"#]), "decree");
    everyone_dutiful(&mut w, id);
    scofflaw(&mut w, t.finn);
    fiscal::weekly(&mut w);
    assert_eq!(w.person(t.finn).fiscal.evading, vec![(id, 0)]);
    assert!(w.person(t.bram).fiscal.evading.is_empty());
    assert!(near(pay_income(&mut w, t.finn, 10.0, IncomeKind::Wage), 10.0));
    assert!(near(pay_income(&mut w, t.bram, 10.0, IncomeKind::Wage), 5.0));
    assert!(near(w.person(t.finn).fiscal.owed[0].2, 5.0));
    assert!(near(expected_wage_tax(&w, t.finn, 9.0), 0.0));
    // The owner lives on profit, which a wage tax does not touch.
    assert!(near(pay_income(&mut w, t.ada, 10.0, IncomeKind::Profit), 10.0));
    // With nobody to catch him (enforcement is a stub here) the debt is written off at the audit.
    fiscal::weekly(&mut w);
    assert!(w.person(t.finn).fiscal.owed.is_empty());
    let st = &w.statute(id).unwrap().stats;
    assert!(near(st.evaded, 5.0));
    assert_eq!(st.offences, 1);
}

#[test]
fn weekly_levies_fall_on_heads_wealth_and_property() {
    let (mut w, t) = tiny_world();
    let id = enact(&mut w, statute("Weekly Dues", &[
        r#"{"type":"levy","base":"head","rate":"2","who":"is_adult"}"#,
        r#"{"type":"levy","base":"wealth","rate":"wealth > 100 ? 0.1 : 0"}"#,
        r#"{"type":"levy","base":"property","rate":"0.01","who":"properties >= 3"}"#,
    ]), "decree");
    everyone_dutiful(&mut w, id);
    let money = total_money(&w);
    let (h1, h2, h3) = (w.hh_of(t.ada).money, w.hh_of(t.edith).money, w.hh_of(t.greta).money);
    fiscal::weekly(&mut w);
    // Ashdown: two heads (4) + two adults at 110 each (22) + 1% of home, let home and farm (150 + 150 + 420 = 720 -> 7.2).
    assert!(near(w.hh_of(t.ada).money, h1 - 4.0 - 22.0 - 7.2));
    // Birch: two heads only.
    assert!(near(w.hh_of(t.edith).money, h2 - 4.0));
    // Carver: one head, wealth 180 (18), and 1% of home, workshop and tavern (450 -> 4.5).
    assert!(near(w.hh_of(t.greta).money, h3 - 2.0 - 18.0 - 4.5));
    assert!(near(total_money(&w), money));
    let s = w.statute(id).unwrap();
    assert!(near(direct_impact(&w, t.edith, s), -2.0 / 7.0));
    assert!(near(direct_impact(&w, t.greta, s), -(2.0 + 18.0 + 4.5) / 7.0));
}

#[test]
fn sales_tariffs_and_estates_are_taxed() {
    let (mut w, t) = tiny_world();
    let id = enact(&mut w, statute("Duties", &[
        r#"{"type":"levy","base":"sale","rate":"0.2","good":"ale"}"#,
        r#"{"type":"levy","base":"import","rate":"0.25","good":"wares"}"#,
        r#"{"type":"levy","base":"export","rate":"0.1"}"#,
        r#"{"type":"levy","base":"inheritance","rate":"amount > 200 ? 0.3 : 0"}"#,
    ]), "decree");
    assert!(near(sale_tax(&mut w, t.tavern_firm, Good::Ale, 10.0), 2.0));
    assert!(near(sale_tax(&mut w, t.farm, Good::Food, 10.0), 0.0));
    assert!(near(sale_tax_rate(&w, t.tavern_firm, Good::Ale), 0.2));
    assert!(near(tariff_rate(&w, true, Good::Wares), 0.25));
    assert!(near(tariff_rate(&w, true, Good::Food), 0.0));
    assert!(near(tariff_rate(&w, false, Good::Food), 0.1));
    assert!(near(collect_tariff(&mut w, true, Good::Wares, 8.0), 2.0));
    assert!(near(inheritance_tax(&mut w, t.joss, 300.0), 90.0));
    assert!(near(inheritance_tax(&mut w, t.joss, 100.0), 0.0));
    assert!(near(treasury(&w, TOWN), 294.0));
    assert!(near(w.statute(id).unwrap().stats.revenue, 94.0));

    // A seller with no scruples keeps a second set of books; what is owed mounts up.
    scofflaw(&mut w, t.ida);
    w.firms[t.tavern_firm.ix()].avg_sales = 20.0;
    fiscal::weekly(&mut w);
    assert!(w.law.off_books.contains(&t.tavern_firm));
    assert!(near(sale_tax(&mut w, t.tavern_firm, Good::Ale, 10.0), 0.0));
    assert!(near(sale_tax_rate(&w, t.tavern_firm, Good::Ale), 0.0));
    assert!(near(w.person(t.ida).fiscal.owed[0].2, 2.0));
}

#[test]
fn price_limits_and_subsidies() {
    let (mut w, t) = tiny_world();
    let id = enact(&mut w, statute("Fair Dealing", &[
        r#"{"type":"price","target":"wage","min":"8","who":"is_adult","sanction":{"fine":"15"}}"#,
        r#"{"type":"price","target":"food","max":"1.5","sanction":{"fine":"5"}}"#,
        r#"{"type":"subsidy","target":"food","fraction":"0.5","who":"wealth < 50"}"#,
    ]), "decree");
    let b = price_bounds(&w, Priced::Wage, t.bram, 6.0).unwrap();
    assert!(near(b.min, 8.0) && b.max.is_infinite() && b.statute == id && b.clause == 0);
    assert!(price_bounds(&w, Priced::Rent, t.edith, 2.0).is_none());
    let b = price_bounds(&w, Priced::Food, t.ada, 2.0).unwrap();
    assert!(near(b.max, 1.5) && b.min == 0.0 && b.clause == 1);

    // The seller decides whether to honour the ceiling.
    dutiful(&mut w, t.ada, id);
    scofflaw(&mut w, t.greta);
    assert_eq!(price_breach(&mut w, t.ada, &b, Priced::Food, 2.0, 4.0, t.market), Verdict::Refrained(id));
    assert_eq!(price_breach(&mut w, t.greta, &b, Priced::Food, 2.0, 4.0, t.market), Verdict::Violated(id));
    assert_eq!(price_breach(&mut w, t.greta, &b, Priced::Food, 1.4, 4.0, t.market), Verdict::Lawful);

    assert!(near(subsidy_rate(&w, t.edith, Priced::Food), 0.5));
    assert!(near(subsidy_rate(&w, t.greta, Priced::Food), 0.0));
    assert!(near(subsidy(&mut w, t.edith, Priced::Food, 4.0), 2.0));
    assert!(near(subsidy(&mut w, t.greta, Priced::Food, 4.0), 0.0));
    assert!(near(treasury(&w, TOWN), 198.0));
    assert!(near(w.statute(id).unwrap().stats.paid_out, 2.0));

    // A ward's price rule binds deals struck in the ward.
    let mut s = statute("South Bread", &[r#"{"type":"price","target":"food","max":"1","sanction":{}}"#]);
    s.jurisdiction = "South".into();
    enact(&mut w, s, "decree");
    assert!(near(price_bounds(&w, Priced::Food, t.hugo, 2.0).unwrap().max, 1.5), "the market is in the north");
    assert!(near(price_bounds_at(&w, Priced::Food, t.hugo, 2.0, w.firm(t.workshop).place).unwrap().max, 1.0));
}

#[test]
fn the_mint_creates_money_and_books_roll_over() {
    let (mut w, _) = tiny_world();
    enact(&mut w, statute("Coinage", &[r#"{"type":"mint","amount":100,"period":"once"}"#, r#"{"type":"mint","amount":5,"period":"day"}"#]), "decree");
    assert!(near(treasury(&w, TOWN), 300.0));
    treasury_collect(&mut w, TOWN, 7.0, None);
    assert!(near(w.polity.jur(TOWN).revenue_today, 7.0));
    w.slot += SLOTS_PER_DAY;
    start_of_day(&mut w);
    assert!(near(treasury(&w, TOWN), 312.0));
    assert!(near(w.law.minted, 105.0));
    assert!(near(w.polity.jur(TOWN).revenue_today, 0.0), "a new day opens new books");
    assert!(near(treasury_pay(&mut w, TOWN, 1000.0, None), 312.0), "a treasury never goes below zero");
    assert!(near(w.polity.jur(TOWN).spending_today, 312.0));
}

// ----------------------------------------------------------------- statuses

#[test]
fn status_auto_and_losses() {
    let (mut w, t) = tiny_world();
    enact(&mut w, statute("Elders", &[r#"{"type":"status","name":"elder","gain":[{"by":"auto","when":"is_elder"}],"lose":[{"by":"when","when":"convictions > 0"}]}"#,
        r#"{"type":"status","name":"permit","gain":[],"lose":[{"by":"after_days","days":2}]}"#]), "decree");
    assert_eq!(holders(&w, "elder"), vec![t.joss]);
    w.person_mut(t.joss).convictions = 1;
    status::daily(&mut w);
    assert!(holders(&w, "elder").is_empty(), "a loss rule beats an automatic grant");

    assert!(set_status(&mut w, t.ada, "permit", true));
    w.slot += SLOTS_PER_DAY;
    status::daily(&mut w);
    assert!(has(&w, t.ada, "permit"));
    w.slot += SLOTS_PER_DAY;
    status::daily(&mut w);
    assert!(!has(&w, t.ada, "permit"), "it lapses two days after it was gained");
}

#[test]
fn status_purchase_when_it_is_worth_the_fee() {
    let (mut w, t) = tiny_world();
    let id = enact(&mut w, statute("Brewing Act", &[
        r#"{"type":"status","name":"brewing_licence","gain":[{"by":"purchase","fee":"10","who":"is_adult"}]}"#,
        r#"{"type":"conduct","mode":"forbid","action":"produce","who":"!has('brewing_licence')","when":"good == 'ale'","sanction":{"fine":"30"}}"#,
    ]), "decree");
    dutiful(&mut w, t.greta, id);
    let brew = Act::new(Action::Produce, w.firm(t.workshop).place, 6.0).good(Good::Ale, 3.0, 2.0);
    assert_eq!(attempt(&mut w, t.greta, &brew), Verdict::Refrained(id));
    assert!(near(status_value(&w, t.greta, "brewing_licence"), 6.0));
    assert!(near(status_value(&w, t.hugo, "brewing_licence"), 0.0));
    assert!(near(direct_impact(&w, t.greta, w.statute(id).unwrap()), -6.0));
    let before = w.hh_of(t.greta).money;
    status::daily(&mut w);
    assert_eq!(holders(&w, "brewing_licence"), vec![t.greta], "only the one who wants to brew buys");
    assert!(near(w.hh_of(t.greta).money, before - 10.0));
    assert!(near(treasury(&w, TOWN), 210.0));
    assert_eq!(attempt(&mut w, t.greta, &brew), Verdict::Lawful);
}

#[test]
fn status_appointment_by_a_townsperson_and_by_the_player() {
    let (mut w, t) = tiny_world();
    let mut def = w.polity.offices[0].def.clone();
    def.name = "Steward".into();
    def.powers.clear();
    w.polity.offices.push(Office { id: OfficeId(1), jur: TOWN, def, holder: Some(Actor::Person(t.ada)), since_day: 0, term_ends: None, abolished: false, created_by: None });
    let id = enact(&mut w, statute("Honours", &[
        r#"{"type":"status","name":"knight","gain":[{"by":"appoint","by_office":"Steward","count":2}]}"#,
        r#"{"type":"status","name":"peer","gain":[{"by":"appoint","by_office":"Sovereign","count":1}]}"#,
    ]), "decree");
    // Ada favours herself and then her own household.
    assert_eq!(holders(&w, "knight"), vec![t.ada, t.bram]);
    assert!(holders(&w, "peer").is_empty());
    assert_eq!(pending_appointments(&w), &[PendingAppointment { statute: id, clause: 1, status: "peer".into(), office: "Sovereign".into(), vacancies: 1 }]);
    assert!(resolve_appointment(&mut w, id, 1, &[t.finn, t.hugo]).is_err(), "only one place");
    assert!(resolve_appointment(&mut w, id, 1, &[PersonId(99)]).is_err());
    assert_eq!(resolve_appointment(&mut w, id, 1, &[t.finn]), Ok(1));
    assert_eq!(holders(&w, "peer"), vec![t.finn]);
    assert!(pending_appointments(&w).is_empty());
    status::daily(&mut w);
    assert!(pending_appointments(&w).is_empty(), "no vacancy, nothing pending");
    assert_eq!(holders(&w, "knight").len(), 2);
}

#[test]
fn status_lottery_rank_and_birth() {
    let (mut w, t) = tiny_world();
    let id = enact(&mut w, statute("Orders", &[
        r#"{"type":"status","name":"warden","gain":[{"by":"lottery","pool":"is_adult","count":2,"period":"day"}]}"#,
        r#"{"type":"status","name":"magnate","gain":[{"by":"rank","score":"wealth","top":1,"pool":"is_adult","period":"week"}]}"#,
        r#"{"type":"status","name":"noble","gain":[{"by":"birth"}]}"#,
        r#"{"type":"status","name":"founder","gain":[{"by":"lottery","pool":"is_child","count":1}]}"#,
    ]), "decree");
    let wardens = holders(&w, "warden");
    assert_eq!(wardens.len(), 2);
    assert!(wardens.iter().all(|p| w.is_adult(*p)));
    assert_eq!(holders(&w, "magnate"), vec![t.greta]);
    assert_eq!(holders(&w, "founder").len(), 1);

    // Each daily draw replaces the last; a one-off draw stands.
    let founder = holders(&w, "founder");
    for _ in 0..5 {
        w.slot += SLOTS_PER_DAY;
        status::daily(&mut w);
        assert_eq!(holders(&w, "warden").len(), 2);
    }
    assert_eq!(holders(&w, "founder"), founder);

    // The ranking is redone on the first day of the week.
    w.household_mut(w.person(t.edith).household).wealth = 5000.0;
    while w.weekday() != 0 { w.slot += SLOTS_PER_DAY; }
    status::daily(&mut w);
    assert_eq!(holders(&w, "magnate"), vec![t.edith]);

    // Born to it.
    set_status(&mut w, t.ada, "noble", true);
    emit(&mut w, EventKind::Birth, t.dara);
    assert_eq!(holders(&w, "noble"), vec![t.ada, t.dara]);

    // Repeal voids the statuses the statute alone defined.
    assert!(repeal(&mut w, id, "decree"));
    assert!(holders(&w, "noble").is_empty() && holders(&w, "warden").is_empty());
}

// -------------------------------------------------------------- event rules

const LOTTERY: &str = r#"{"type":"event","label":"Weekly lottery","trigger":{"on":"schedule","period":"week","weekday":5,"hour":12},"condition":"treasury > 50","effects":[{"do":"pay","from":{"party":"treasury"},"to":{"party":"people","filter":"is_adult","pick":"random","n":1},"amount":"20"}]}"#;

#[test]
fn a_weekly_lottery_pays_one_random_adult() {
    let (mut w, _) = tiny_world();
    let id = enact(&mut w, statute("Lottery", &[LOTTERY]), "decree");
    let before: Vec<f32> = w.households.iter().map(|h| h.money).collect();
    // Not at the wrong hour, nor on the wrong day.
    on_slot(&mut w);
    w.slot = 4 * SLOTS_PER_DAY + 12 * SLOTS_PER_HOUR;
    on_slot(&mut w);
    assert!(near(treasury(&w, TOWN), 200.0));
    w.slot = 5 * SLOTS_PER_DAY + 12 * SLOTS_PER_HOUR;
    on_slot(&mut w);
    assert!(near(treasury(&w, TOWN), 180.0));
    let gains: Vec<f32> = w.households.iter().zip(&before).map(|(h, b)| h.money - b).collect();
    assert_eq!(gains.iter().filter(|g| near(**g, 20.0)).count(), 1);
    assert_eq!(gains.iter().filter(|g| near(**g, 0.0)).count(), 3);
    let winners: Vec<&Person> = w.persons.iter().filter(|p| p.income.transfer > 0.0).collect();
    assert_eq!(winners.len(), 1);
    assert!(winners[0].age_on(w.day()) >= ADULT_AGE);
    assert!(near(w.statute(id).unwrap().stats.paid_out, 20.0));
    // One adult in eight wins 20 a week.
    assert!(near(direct_impact(&w, winners[0].id, w.statute(id).unwrap()), 20.0 / 8.0 / 7.0));
    // The condition is checked: a poor treasury holds no lottery.
    w.polity.jur_mut(TOWN).treasury = 40.0;
    w.slot += 7 * SLOTS_PER_DAY;
    on_slot(&mut w);
    assert!(near(treasury(&w, TOWN), 40.0));
}

#[test]
fn effects_move_coin_status_office_and_homes() {
    let (mut w, t) = tiny_world();
    let money = total_money(&w);
    let (h2, h3) = (w.person(t.edith).household, w.person(t.greta).household);
    let (home_b, home_c) = (w.household(h2).home.unwrap(), w.household(h3).home.unwrap());
    enact(&mut w, statute("Decrees", &[r#"{"type":"event","trigger":{"on":"schedule","period":"once"},"effects":[
        {"do":"pay","from":{"party":"people","filter":"is_adult","pick":"top","by":"wealth","n":1},"to":{"party":"treasury"},"amount":"money * 0.5"},
        {"do":"pay","from":{"party":"people","filter":"name == 'Ada'"},"to":{"party":"people","filter":"name == 'Hugo'"},"amount":"5"},
        {"do":"set_status","whom":{"filter":"is_child"},"status":"ward_of_town"},
        {"do":"seat","office":"Sovereign","whom":{"filter":"name == 'Joss'"}},
        {"do":"swap_homes","a":{"filter":"is_adult","pick":"top","by":"wealth","n":1},"b":{"filter":"is_adult","pick":"bottom","by":"wealth","n":1}},
        {"do":"give","whom":{"filter":"is_child"},"good":"food","quantity":"2"}
    ]}"#]), "decree");
    // Greta is richest (180 a head): half her purse to the treasury.
    assert!(near(w.household(h3).money, 90.0));
    assert!(near(treasury(&w, TOWN), 290.0));
    assert!(near(w.hh_of(t.ada).money, 215.0) && near(w.hh_of(t.hugo).money, 65.0));
    assert!(near(w.person(t.hugo).income.other, 5.0));
    assert_eq!(holders(&w, "ward_of_town"), vec![t.cai, t.dara]);
    assert_eq!(w.polity.office(t.sovereign).holder, Some(Actor::Person(t.joss)));
    // Wealth on record is refreshed nightly, so Greta still ranks richest: she swaps with the Birches, the poorest.
    assert_eq!(w.household(h3).home, Some(home_b));
    assert_eq!(w.household(h2).home, Some(home_c));
    assert_eq!(w.place(home_c).owner, Owner::Household(h2), "an owner-occupied home changes owner with the swap");
    assert_eq!(w.place(home_c).tenant, None);
    assert_eq!(w.place(home_b).tenant, Some(h3), "a rented home stays its landlord's; the tenancy changes hands");
    assert_eq!(w.place(home_b).owner, Owner::Household(w.person(t.ada).household));
    // The market (a stub here) supplied nothing, so the treasury paid for nothing.
    assert!(near(total_money(&w), money));
}

#[test]
fn event_rules_fire_on_events_with_a_subject() {
    let (mut w, t) = tiny_world();
    enact(&mut w, statute("Three Strikes", &[
        r#"{"type":"event","trigger":{"on":"event","event":"conviction"},"condition":"subject.convictions >= 3","effects":[{"do":"set_status","whom":{"pick":"subject"},"status":"outlaw","on":true},{"do":"pay","from":{"party":"subject"},"to":{"party":"treasury"},"amount":"10"}]}"#,
        r#"{"type":"event","trigger":{"on":"event","event":"death"},"effects":[{"do":"pay","from":{"party":"treasury"},"to":{"party":"people","filter":"id == subject.spouse"},"amount":"30"}]}"#,
    ]), "decree");
    w.person_mut(t.finn).convictions = 2;
    emit(&mut w, EventKind::Conviction, t.finn);
    assert!(!has(&w, t.finn, "outlaw"));
    w.person_mut(t.finn).convictions = 3;
    emit(&mut w, EventKind::Conviction, t.finn);
    assert!(has(&w, t.finn, "outlaw"));
    assert!(near(treasury(&w, TOWN), 210.0));
    let before = w.hh_of(t.ida).money;
    emit(&mut w, EventKind::Death, t.hugo);
    assert!(near(w.hh_of(t.ida).money, before + 30.0), "the widow is paid");
    assert!(near(treasury(&w, TOWN), 180.0));
}

// ----------------------------------------------------------------- property

#[test]
fn property_passes_to_the_state_the_occupants_and_the_landless() {
    let (mut w, t) = tiny_world();
    w.polity.jur_mut(TOWN).treasury = 2000.0;
    let (h1, h2, h3) = (w.person(t.ada).household, w.person(t.edith).household, w.person(t.greta).household);
    let (farm, shop) = (w.firm(t.farm).place, w.firm(t.workshop).place);
    let home_b = w.household(h2).home.unwrap();

    // Bought at full value: nobody loses, nobody resists.
    let id = enact(&mut w, statute("Nationalisation", &[r#"{"type":"property","select":"type == 'farm'","to":{"to":"state"},"compensation":1}"#]), "decree");
    assert_eq!(w.place(farm).owner, Owner::State(TOWN));
    assert_eq!(w.firm(t.farm).owner, Owner::State(TOWN));
    assert!(near(w.household(h1).money, 220.0 + 420.0));
    assert!(near(treasury(&w, TOWN), 1580.0));
    assert!(near(w.statute(id).unwrap().stats.paid_out, 420.0));

    // Workers of a business become a co-operative; tenants become owners.
    enact(&mut w, statute("To the Occupants", &[r#"{"type":"property","select":"type == 'workshop' || (is_home && is_rented)","to":{"to":"occupants"},"compensation":1}"#]), "decree");
    assert_eq!(w.place(shop).owner, Owner::Coop(t.workshop));
    assert_eq!(w.place(home_b).owner, Owner::Household(h2));
    assert_eq!(w.place(home_b).tenant, None);
    assert!(near(w.household(h3).money, 180.0 + 150.0));

    // Every household now owns something, so there are no landless left to take the tavern.
    let out = execute_transfer(&mut w, id, "type == 'tavern'", &Recipient::Landless, 1.0, None);
    assert_eq!((out.matched, out.moved.len()), (1, 0));
}

#[test]
fn the_landless_are_served_occupants_first() {
    let (mut w, t) = tiny_world();
    let h2 = w.person(t.edith).household;
    let home_b = w.household(h2).home.unwrap();
    let draft = statute("Homes for the Landless", &[r#"{"type":"property","select":"is_home && is_rented","to":{"to":"landless"},"compensation":0}"#]);
    // What it would mean to each, before it is law.
    assert!(near(direct_impact(&w, t.edith, &draft), 150.0 / 2.0 / 60.0));
    assert!(near(direct_impact(&w, t.bram, &draft), -150.0 / 2.0 / 60.0));
    // The landlords are scrupulous and in favour: they give the house up though no one could make them.
    let id = next_id(&mut w);
    dutiful(&mut w, t.bram, id);
    assert_eq!(enact(&mut w, Statute { id, ..draft }, "decree"), id);
    assert_eq!(w.place(home_b).owner, Owner::Household(h2));
}

#[test]
fn a_seizure_nobody_will_enforce_fails() {
    let (mut w, t) = tiny_world();
    let farm = w.firm(t.farm).place;
    let h1 = w.person(t.ada).household;
    scofflaw(&mut w, t.bram);
    let id = enact(&mut w, statute("Seizure", &[r#"{"type":"property","select":"type == 'farm'","to":{"to":"state"},"compensation":0}"#]), "decree");
    assert_eq!(w.place(farm).owner, Owner::Household(h1), "the owner refused and there is no watch");
    assert_eq!(w.statute(id).unwrap().stats.offences, 1);
    assert!(w.person(t.bram).diary.iter().any(|d| d.text.contains("no one to make me")));
    assert!(w.chronicle.iter().any(|c| c.text.contains("1 owner refused")));
}

// ---------------------------------------------------------- enact and repeal

#[test]
fn enact_assigns_ids_applies_clauses_and_repeal_undoes_them() {
    let (mut w, t) = tiny_world();
    let a = enact(&mut w, ban(Action::Consume, "good == 'ale'", 5.0), "decree");
    let mut s = statute("Reform", &[
        r#"{"type":"court","mode":"jury","size":5}"#,
        r#"{"type":"declaration","text":"We are free.","rename_town":"Freetown"}"#,
        r#"{"type":"repeal","statutes":[1]}"#,
        r#"{"type":"transfer","amount":"3","period":"once","who":"name == 'Joss'"}"#,
    ]);
    s.jurisdiction = "".into();
    let b = enact(&mut w, s, "vote of the people");
    assert_eq!((a, b), (StatuteId(1), StatuteId(2)));
    let sb = w.statute(b).unwrap();
    assert_eq!((sb.status, sb.enacted_day, sb.passed_by.as_str(), sb.jur), (StatuteStatus::Active, Some(0), "vote of the people", TOWN));
    assert!(matches!(w.polity.jur(TOWN).court, CourtDef::Jury { size: 5, .. }));
    assert_eq!(w.town_name, "Freetown");
    assert_eq!(w.statute(a).unwrap().status, StatuteStatus::Repealed);
    assert_eq!(w.statute(a).unwrap().repealed_day, Some(0));
    assert_eq!(attempt(&mut w, t.ada, &ale(t.tavern, 2.0)), Verdict::Lawful);
    assert!(near(w.hh_of(t.joss).money, 63.0), "a one-off grant is paid at once");
    assert!(w.chronicle.iter().any(|c| c.text.contains("\"Reform\" is now law (vote of the people)")));

    assert!(repeal(&mut w, b, "decree"));
    assert!(!repeal(&mut w, b, "decree"));
    assert!(!repeal(&mut w, StatuteId(77), "decree"));
    assert!(matches!(w.polity.jur(TOWN).court, CourtDef::Summary), "the court before returns");
    assert_eq!(w.statute(a).unwrap().status, StatuteStatus::Repealed, "repealing a repeal does not revive");

    // A ward statute by name; an unknown id is replaced by a fresh one.
    let mut s = ban(Action::Protest, "true", 1.0);
    s.jurisdiction = "north".into();
    let c = enact(&mut w, s, "decree");
    assert_eq!((c, w.statute(c).unwrap().jur), (StatuteId(3), NORTH));
}

#[test]
fn the_index_heals_after_a_load_and_after_hand_edits() {
    let (mut w, t) = tiny_world();
    let id = enact(&mut w, ban(Action::Consume, "good == 'ale'", 5.0), "decree");
    dutiful(&mut w, t.ada, id);
    let json = serde_json::to_string(&w).unwrap();
    let mut back: World = serde_json::from_str(&json).unwrap();
    assert!(!permitted(&back, t.ada, &ale(t.tavern, 2.0)), "read-only lookups work on stale tables");
    assert_eq!(attempt(&mut back, t.ada, &ale(t.tavern, 2.0)), Verdict::Refrained(id));
    // A statute pushed by hand is seen too.
    let mut s = ban(Action::Protest, "true", 1.0);
    s.id = StatuteId(9);
    s.status = StatuteStatus::Active;
    back.statutes.push(s);
    assert!(!permitted(&back, t.ada, &Act::new(Action::Protest, t.plaza, 1.0)));
    let fork = back.clone();
    assert!(!permitted(&fork, t.ada, &Act::new(Action::Protest, t.plaza, 1.0)));
}

// ------------------------------------------------------- drafting: validate

#[test]
fn validate_rejects_what_cannot_work() {
    let (w, _) = tiny_world();
    let errs = |clauses: &[&str]| validate(&w, &statute("Draft", clauses));
    assert!(validate(&w, &ban(Action::Consume, "good == 'ale'", 5.0)).is_empty());

    let e = errs(&[r#"{"type":"levy","base":"wealth","rate":"wealthh * 0.1"}"#]);
    assert!(e.len() == 1 && e[0].contains("clauses[0] (levy)") && e[0].contains("unknown variable(s) wealthh"), "{e:?}");
    let e = errs(&[r#"{"type":"conduct","action":"protest","who":"conformity < 0.5","sanction":{}}"#]);
    assert!(e[0].contains("cannot see what people want"), "{e:?}");
    let e = errs(&[r#"{"type":"transfer","amount":"4","who":"good == 'ale'"}"#]);
    assert!(e[0].contains("only in a conduct clause"), "{e:?}");
    let e = errs(&[r#"{"type":"court","mode":"judge","office":"Chancellor"}"#]);
    assert!(e[0].contains("no office called \"Chancellor\"") && e[0].contains("Sovereign"), "{e:?}");
    let e = errs(&[r#"{"type":"procedure","proposers":[{"who":"body","name":"Senate"}],"steps":[{"step":"assent","office":"Regent"}]}"#]);
    assert_eq!(e.len(), 2, "{e:?}");
    let e = errs(&[r#"{"type":"conduct","mode":"require","action":"buy","sanction":{"fine":"1"}}"#]);
    assert!(e[0].contains("\"require\" cannot be used with action \"buy\""), "{e:?}");
    let e = errs(&[r#"{"type":"conduct","mode":"forbid","action":"attend_school","sanction":{}}"#]);
    assert!(e[0].contains("can only be required"), "{e:?}");
    let e = errs(&[r#"{"type":"conduct","action":"produce","who":"!has('guild_member')","sanction":{}}"#]);
    assert!(e[0].contains("status that does not exist"), "{e:?}");
    let e = errs(&[r#"{"type":"levy","base":"income","rate":"15"}"#]);
    assert!(e[0].contains("fraction"), "{e:?}");
    let e = errs(&[r#"{"type":"event","trigger":{"on":"schedule","period":"day"},"effects":[{"do":"pay","from":{"party":"treasury"},"to":{"party":"subject"},"amount":"1"}]}"#]);
    assert!(e[0].contains("no subject"), "{e:?}");
    let e = errs(&[r#"{"type":"repeal","statutes":[5]}"#]);
    assert!(e[0].contains("no statute with id 5"), "{e:?}");
    let e = errs(&[r#"{"type":"property","select":"wealth > 100","to":{"to":"person","id":500}}"#]);
    assert_eq!(e.len(), 2, "{e:?}");
    let e = errs(&[r#"{"type":"price","target":"rent","sanction":{}}"#]);
    assert!(e[0].contains("needs a min or a max"), "{e:?}");
    let e = errs(&[r#"{"type":"office","name":"Mayor","selection":{"by":"election","method":"proportional"}}"#]);
    assert!(e[0].contains("only be used for a body"), "{e:?}");
    let e = errs(&[r#"{"type":"court","mode":"judge","office":"Mayor"}"#, r#"{"type":"office","name":"Mayor","powers":["command"]}"#]);
    assert!(e.len() == 1 && e[0].contains("does not have the \"judge\" power"), "{e:?}");
    let e = errs(&[r#"{"type":"conduct","action":"work","when":"hour >","sanction":{}}"#]);
    assert_eq!(e.len(), 1, "{e:?}");

    let mut s = statute("", &[]);
    s.jurisdiction = "Atlantis".into();
    let e = validate(&w, &s);
    assert_eq!(e.len(), 3, "{e:?}");
    assert!(e.iter().any(|x| x.contains("North, South")));

    // Names a statute defines itself may be used in it.
    assert!(errs(&[
        r#"{"type":"status","name":"guild_member","gain":[{"by":"appoint","by_office":"Guildmaster","count":3}]}"#,
        r#"{"type":"office","name":"Guildmaster","selection":{"by":"appointment","appointer":"Sovereign"}}"#,
        r#"{"type":"conduct","action":"produce","who":"!has('guild_member') && !holds('Guildmaster')","sanction":{"fine":"amount * 2"}}"#,
    ]).is_empty());
}

// ------------------------------------------- drafting: manual, round trips

/// A world in which the manual's clause examples make sense.
fn manual_world() -> (World, Tiny) {
    let (mut w, t) = tiny_world();
    w.status_names.push("licensed_brewer".into());
    w.status_names.push("outlaw".into());
    w.polity.bodies.push(Body { id: BodyId(0), jur: TOWN, def: BodyDef { name: "Council".into(), seats: 3, selection: Selection::Fixed, term_days: 0, salary: 0.0, eligibility: "is_adult".into(), by_ward: false }, members: Vec::new(), term_ends: None, abolished: false, created_by: None });
    let mut def = w.polity.offices[0].def.clone();
    def.name = "Magistrate".into();
    def.powers = vec![Power::Judge];
    w.polity.offices.push(Office { id: OfficeId(1), jur: TOWN, def, holder: None, since_day: 0, term_ends: None, abolished: false, created_by: None });
    enact(&mut w, ban(Action::Steal, "true", 6.0), "founding charter");
    enact(&mut w, statute("Motto", &[r#"{"type":"declaration","text":"Onward."}"#]), "founding charter");
    (w, t)
}

const KINDS: [&str; 21] = ["conduct", "levy", "transfer", "subsidy", "price", "status", "event", "property", "office", "body", "procedure", "unit", "instrument", "court", "clerks", "abolish", "research", "public_works", "mint", "repeal", "declaration"];

fn example_statute(e: &Example) -> Statute {
    if e.kind == "statute" { serde_json::from_str(e.json).unwrap_or_else(|x| panic!("example statute \"{}\" does not parse: {x}", e.what)) }
    else { serde_json::from_str(&format!(r#"{{"title":"Example","clauses":[{}]}}"#, e.json)).unwrap_or_else(|x| panic!("example {} \"{}\" does not parse: {x}", e.kind, e.what)) }
}

#[test]
fn every_manual_example_parses_validates_and_describes() {
    let (w, _) = manual_world();
    let examples = manual_examples();
    for k in KINDS { assert!(examples.iter().any(|e| e.kind == k), "no example of a {k} clause"); }
    for e in &examples {
        let s = example_statute(e);
        let errs = validate(&w, &s);
        assert!(errs.is_empty(), "example {} \"{}\" is invalid: {errs:?}", e.kind, e.what);
        let lines = describe(&w, &s);
        assert_eq!(lines.len(), s.clauses.len());
        assert!(lines.iter().all(|l| l.len() > 20 && l.ends_with('.')), "{lines:?}");
    }
}

#[test]
fn every_clause_type_round_trips() {
    let (w, _) = manual_world();
    let mut seen: Vec<&str> = Vec::new();
    for e in manual_examples().iter().filter(|e| e.kind != "statute") {
        let s = example_statute(e);
        let json = serde_json::to_string(&s).unwrap();
        let back: Statute = serde_json::from_str(&json).unwrap_or_else(|x| panic!("{} does not survive a round trip: {x}\n{json}", e.kind));
        assert_eq!(serde_json::to_string(&back).unwrap(), json);
        assert!(json.contains(&format!("\"type\":\"{}\"", e.kind)), "{json}");
        assert!(validate(&w, &back).is_empty());
        assert_eq!(describe(&w, &back), describe(&w, &s));
        if !seen.contains(&e.kind) { seen.push(e.kind); }
    }
    assert_eq!(seen.len(), KINDS.len());
}

#[test]
fn every_example_can_be_enacted_and_run() {
    for e in manual_examples() {
        let (mut w, _) = manual_world();
        let s = example_statute(&e);
        let id = enact(&mut w, s, "decree");
        for _ in 0..8 {
            w.slot = (w.day() as u32 + 1) * SLOTS_PER_DAY;
            start_of_day(&mut w);
            for _ in 0..SLOTS_PER_DAY { on_slot(&mut w); w.slot += 1; }
            w.slot -= 1;
            end_of_day(&mut w);
        }
        for p in w.present() { assert!(direct_impact(&w, p, w.statute(id).unwrap()).is_finite()); }
        assert!(w.households.iter().all(|h| h.money.is_finite() && h.money >= -0.01), "{}: a purse went negative", e.what);
        assert!(w.polity.jurisdictions.iter().all(|j| j.treasury >= -0.01), "{}: a treasury went negative", e.what);
    }
}

#[test]
fn the_manual_is_complete() {
    use crate::scope::{ACT_VARS, PERSON_VARS, PLACE_VARS, TOWN_VARS};
    let m = manual();
    for v in TOWN_VARS.iter().chain(&PERSON_VARS).chain(&ACT_VARS).chain(&PLACE_VARS) {
        assert!(manual::var_doc(v).is_some(), "variable {v} is not documented");
        assert!(m.contains(&format!("- `{v}`: ")), "variable {v} is missing from the manual");
    }
    for k in KINDS { assert!(m.contains(&format!("\"type\":\"{k}\"")), "clause type {k} has no shape in the manual"); }
    for a in [Action::Buy, Action::Sell, Action::Produce, Action::Consume, Action::Work, Action::Employ, Action::BeOutside, Action::Visit, Action::Protest, Action::OwnProperty, Action::Emigrate, Action::Immigrate,
        Action::HaveChild, Action::Marry, Action::Steal, Action::Forage, Action::Bribe, Action::StandForOffice, Action::Petition, Action::AttendSchool, Action::HoldJob, Action::PublicLabor, Action::Attend, Action::Vote, Action::Inform] {
        assert!(m.contains(&format!("`{}`", a.name())), "action {} is not in the manual", a.name());
    }
    for word in ["unmodeled", "has('", "holds(", "member(", "28 DAYS", "set_status", "swap_homes", "move_property", "informer_reward", "after_days", "proportional", "cooptation"] {
        assert!(m.contains(word), "the manual does not mention {word}");
    }
}

#[test]
fn describe_says_what_will_happen() {
    let (w, _) = tiny_world();
    let mut s = statute("Mixed", &[
        r#"{"type":"levy","base":"income","rate":"0.15"}"#,
        r#"{"type":"conduct","action":"consume","when":"good == 'ale'","sanction":{"fine":"5","jail_days":2}}"#,
        LOTTERY,
    ]);
    let d = describe(&w, &s);
    assert!(d[0].starts_with("Takes 15% of all income from wages, profit and rent from everyone, withheld each time it is paid, into the treasury of Testford."), "{}", d[0]);
    assert!(d[1].starts_with("Forbids everyone to consume whenever [good == 'ale']."), "{}", d[1]);
    assert!(d[1].ends_with("Penalty: a fine of 5 coins, 2 days in jail."), "{}", d[1]);
    assert!(d[2].starts_with("Every Marketday at 12:00, if [treasury > 50]: the treasury pays 20 coins to 1 chosen at random from those for whom [is_adult]"), "{}", d[2]);
    s.jurisdiction = "South".into();
    let d = describe(&w, &s);
    assert!(d[0].contains("everyone living in South") && d[0].contains("treasury of South"), "{}", d[0]);
    assert!(d[1].contains("(in South only)"), "{}", d[1]);
}

#[test]
fn zz_dump() {
    let (w, _) = manual_world();
    for e in manual_examples() {
        let s = example_statute(&e);
        for l in describe(&w, &s) { println!("[{}] {}", e.kind, l); }
    }
    println!("=====MANUAL=====\n{}", manual());
}
