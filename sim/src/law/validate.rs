//! Checking a draft. Every message says where the problem is and what would
//! fix it, in words a drafter (a person or the drafting model) can act on.
use super::*;
use crate::expr::{self, Ast, EmptyScope, Value};
use crate::scope::{ACT_VARS, PERSON_FUNCS, PERSON_VARS, PLACE_VARS, TOWN_VARS};

/// Which variables an expression may use.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Sc {
    /// A person (plus the town and the moment).
    Person,
    /// A person, with the subject of the triggering event as `subject.*`.
    PersonSubject,
    /// A person doing something somewhere.
    Act,
    /// A building.
    Place,
    /// An event rule's condition, on a schedule (no subject) or on an event (`subject.*`).
    Condition { subject: bool },
    /// A person, plus `price`.
    Priced,
    /// A person, plus `amount` (the base being taxed).
    LevyPerson,
    /// The seller, plus `amount`, `good`, `firm_type`, `firm_owner`.
    LevySale,
    /// The town, plus `amount` and `good`.
    LevyBorder,
}

impl Sc {
    pub(crate) fn vars(self) -> Vec<&'static str> {
        let mut v: Vec<&'static str> = TOWN_VARS.to_vec();
        match self {
            Sc::Condition { subject: false } => {}
            Sc::Condition { subject: true } => v.push("subject"),
            Sc::Person => v.extend(PERSON_VARS),
            Sc::PersonSubject => { v.extend(PERSON_VARS); v.push("subject"); }
            Sc::Act => { v.extend(PERSON_VARS); v.extend(ACT_VARS); }
            Sc::Place => v.extend(PLACE_VARS),
            Sc::Priced => { v.extend(PERSON_VARS); v.push("price"); }
            Sc::LevyPerson => { v.extend(PERSON_VARS); v.push("amount"); }
            Sc::LevySale => { v.extend(PERSON_VARS); v.extend(["amount", "good", "firm_type", "firm_owner"]); }
            Sc::LevyBorder => v.extend(["amount", "good"]),
        }
        v
    }
    pub(crate) fn funcs(self) -> &'static [&'static str] {
        match self {
            Sc::Place | Sc::LevyBorder | Sc::Condition { subject: false } => &[],
            _ => &PERSON_FUNCS,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Sc::Condition { subject: false } => "the town variables only",
            Sc::Condition { subject: true } => "the town variables and subject.<person variable>",
            Sc::Person => "the person and town variables",
            Sc::PersonSubject => "the person and town variables and subject.<person variable>",
            Sc::Act => "the person, town and act variables",
            Sc::Place => "the place and town variables",
            Sc::Priced => "the person and town variables and price",
            Sc::LevyPerson => "the person and town variables and amount",
            Sc::LevySale => "the seller's person variables, the town variables, amount, good, firm_type and firm_owner",
            Sc::LevyBorder => "the town variables, amount and good",
        }
    }
}

/// The value of an expression that uses no variables, if it is one.
pub(crate) fn constant(src: &str) -> Option<f32> {
    if src.trim().is_empty() || expr::check(src, &[], &[]).is_err() { return None; }
    let v = expr::eval_num(src, &EmptyScope, f32::NAN);
    v.is_finite().then_some(v)
}

/// Calls in an expression with their first argument when it is a literal string.
fn calls(ast: &Ast, out: &mut Vec<(String, Option<String>)>) {
    match ast {
        Ast::Call(name, args) => {
            let first = match args.first() { Some(Ast::Lit(Value::Str(s))) => Some(s.clone()), _ => None };
            out.push((name.clone(), first));
            args.iter().for_each(|a| calls(a, out));
        }
        Ast::List(items) => items.iter().for_each(|a| calls(a, out)),
        Ast::Not(e) | Ast::Neg(e) => calls(e, out),
        Ast::Tern(c, a, b) => { calls(c, out); calls(a, out); calls(b, out); }
        Ast::Bin(_, l, r) => { calls(l, out); calls(r, out); }
        Ast::Lit(_) | Ast::Var(_) => {}
    }
}

fn status_name_ok(name: &str) -> bool {
    let mut ch = name.chars();
    matches!(ch.next(), Some(c) if c.is_ascii_lowercase()) && name.len() <= 32 && ch.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn has_name(list: &[String], name: &str) -> bool { list.iter().any(|x| x.eq_ignore_ascii_case(name.trim())) }

fn clause_kind(c: &Clause) -> &'static str {
    match c {
        Clause::Conduct(_) => "conduct", Clause::Levy(_) => "levy", Clause::Transfer(_) => "transfer", Clause::Subsidy(_) => "subsidy", Clause::Price(_) => "price",
        Clause::Status(_) => "status", Clause::Event(_) => "event", Clause::Property(_) => "property", Clause::Office(_) => "office", Clause::Body(_) => "body",
        Clause::Procedure(_) => "procedure", Clause::Unit(_) => "unit", Clause::Instrument(_) => "instrument", Clause::Court(_) => "court", Clause::Clerks { .. } => "clerks", Clause::Assessment(_) => "assessment",
        Clause::Abolish { .. } => "abolish", Clause::Research { .. } => "research", Clause::PublicWorks(_) => "public_works", Clause::Mint { .. } => "mint",
        Clause::Repeal { .. } => "repeal", Clause::Declaration { .. } => "declaration",
    }
}

fn place_kinds() -> Vec<&'static str> {
    use PlaceKind::*;
    [Home, Farm, Lumberyard, Workshop, Brewery, Tavern, Clinic, School, Academy, Market, Townhall, Watchhouse, Chapel, Plaza, Park, Forest, Street, Gate].iter().map(|k| k.name()).collect()
}

struct Check<'a> {
    w: &'a World,
    s: &'a Statute,
    errs: Vec<String>,
    /// Where we are: "clauses[2] (levy)".
    at: String,
    /// Names known in the world or defined by this statute.
    statuses: Vec<String>,
    assessments: Vec<String>,
    clerks_in_statute: bool,
    jur: JurId,
    offices: Vec<String>,
    bodies: Vec<String>,
}

impl Check<'_> {
    fn bad(&mut self, msg: impl std::fmt::Display) {
        let line = if self.at.is_empty() { msg.to_string() } else { format!("{}: {}", self.at, msg) };
        if !self.errs.contains(&line) { self.errs.push(line); }
    }

    /// A number that must lie in a range.
    fn range(&mut self, field: &str, x: f32, lo: f32, hi: f32, unit: &str) {
        if !x.is_finite() || x < lo || x > hi { self.bad(format!("{field} must be between {lo} and {hi}{unit} (got {x})")); }
    }

    /// An expression: it must parse, use only the variables its place allows, and name only things that exist.
    fn expr(&mut self, field: &str, src: &str, sc: Sc, required: bool) {
        if src.trim().is_empty() {
            if required { self.bad(format!("{field} is empty; write an expression (use \"true\" for everyone / always)")); }
            return;
        }
        let vars = sc.vars();
        if let Err(e) = expr::check(src, &vars, sc.funcs()) {
            let mut hint = format!("; {field} may use {}", sc.name());
            if let Some(rest) = e.strip_prefix("unknown variable(s) ") {
                let names: Vec<&str> = rest.split(" in \"").next().unwrap_or("").split(", ").collect();
                if names.iter().any(|n| ALL_PREFS.iter().any(|p| p.name() == *n)) { hint.push_str(". The law cannot see what people want: preferences are not on record. Use a proxy that is (age, wealth, job, convictions, a status)"); }
                else if sc != Sc::Act && names.iter().any(|n| ACT_VARS.contains(n)) { hint.push_str(". Variables about the act (good, price, place, hours_today...) exist only in a conduct clause's `when`"); }
            }
            if e.starts_with("unknown function") && sc.funcs().is_empty() { hint.push_str(" (has / holds / member are about a person and are not available here)"); }
            self.bad(format!("{field}: {e}{hint}"));
            return;
        }
        let Ok(ast) = expr::parse(src) else { return };
        let mut found = Vec::new();
        calls(&ast, &mut found);
        for (func, arg) in found {
            let Some(arg) = arg else { continue };
            match func.as_str() {
                "has" if !has_name(&self.statuses, &arg) => {
                    let known = if self.statuses.is_empty() { "none yet".to_string() } else { self.statuses.join(", ") };
                    self.bad(format!("{field}: has(\"{arg}\") names a status that does not exist (known: {known}); define it with a status clause in this statute"));
                }
                "holds" if !has_name(&self.offices, &arg) => self.bad(format!("{field}: holds(\"{arg}\") names an office that does not exist (known: {})", self.offices.join(", "))),
                "score" | "tested" if !has_name(&self.assessments, &arg) => {
                    let known = if self.assessments.is_empty() { "none yet".to_string() } else { self.assessments.join(", ") };
                    self.bad(format!("{field}: {func}(\"{arg}\") names an assessment that does not exist (known: {known}); establish it with an assessment clause first"));
                }
                "member" if !has_name(&self.bodies, &arg) => self.bad(format!("{field}: member(\"{arg}\") names a body that does not exist (known: {})", if self.bodies.is_empty() { "none".to_string() } else { self.bodies.join(", ") })),
                _ => {}
            }
        }
    }

    /// A constant expression must fall in a range (non-constant ones are checked when evaluated).
    fn const_range(&mut self, field: &str, src: &str, lo: f32, hi: f32, hint: &str) {
        if let Some(v) = constant(src) {
            if v < lo || v > hi { self.bad(format!("{field} is {v}, outside {lo}..{hi}{hint}")); }
        }
    }

    fn office(&mut self, field: &str, name: &str) {
        if name.trim().is_empty() { self.bad(format!("{field} is empty; name an office")); }
        else if !has_name(&self.offices, name) {
            let hint = if has_name(&self.bodies, name) { " (that is a body, not an office)" } else { "" };
            self.bad(format!("{field}: there is no office called \"{name}\"{hint}; existing offices: {}. Create it with an office clause in this statute or use an existing one", self.offices.join(", ")));
        }
    }
    fn body(&mut self, field: &str, name: &str) {
        if name.trim().is_empty() { self.bad(format!("{field} is empty; name a body")); }
        else if !has_name(&self.bodies, name) {
            let known = if self.bodies.is_empty() { "none".to_string() } else { self.bodies.join(", ") };
            self.bad(format!("{field}: there is no body called \"{name}\"; existing bodies: {known}. Create it with a body clause in this statute or use an existing one"));
        }
    }
    fn office_or_body(&mut self, field: &str, name: &str) {
        if name.trim().is_empty() { self.bad(format!("{field} is empty; name an office or a body")); }
        else if !has_name(&self.offices, name) && !has_name(&self.bodies, name) {
            self.bad(format!("{field}: there is no office or body called \"{name}\"; offices: {}; bodies: {}", self.offices.join(", "), if self.bodies.is_empty() { "none".to_string() } else { self.bodies.join(", ") }));
        }
    }

    fn sanction(&mut self, field: &str, s: &Sanction, sc: Sc) {
        self.expr(&format!("{field}.fine"), &s.fine, sc, false);
        self.const_range(&format!("{field}.fine"), &s.fine, 0.0, 100_000.0, " coins");
        self.range(&format!("{field}.jail_days"), s.jail_days, 0.0, 280.0, " (a year is 28 days)");
        for (which, name) in [("add_status", &s.add_status), ("remove_status", &s.remove_status)] {
            if name.trim().is_empty() { continue; }
            if !status_name_ok(name.trim()) { self.bad(format!("{field}.{which} \"{name}\" is not a valid status name; use a short snake_case name such as \"felon\"")); }
            else if which == "remove_status" && !has_name(&self.statuses, name) { self.bad(format!("{field}.remove_status names a status that does not exist: \"{name}\"")); }
        }
    }

    fn selector(&mut self, field: &str, sel: &Selector, subject: bool) {
        if sel.pick == Pick::Subject {
            if !subject { self.bad(format!("{field}.pick is \"subject\", but a rule on a schedule has no subject; use an event trigger or pick people with a filter")); }
            return;
        }
        self.expr(&format!("{field}.filter"), &sel.filter, if subject { Sc::PersonSubject } else { Sc::Person }, false);
        if matches!(sel.pick, Pick::Top | Pick::Bottom) { self.expr(&format!("{field}.by"), &sel.by, if subject { Sc::PersonSubject } else { Sc::Person }, true); }
        if sel.pick != Pick::All && (sel.n == 0 || sel.n > 500) { self.bad(format!("{field}.n must be between 1 and 500 (got {})", sel.n)); }
    }

    fn party(&mut self, field: &str, p: &Party, subject: bool) {
        match p {
            Party::Treasury => {}
            Party::Subject => { if !subject { self.bad(format!("{field} is \"subject\", but a rule on a schedule has no subject; use an event trigger or {{\"party\":\"people\", ...}}")); } }
            Party::People(sel) => self.selector(field, sel, subject),
            Party::Holder { office } => self.office(&format!("{field}.office"), office),
        }
    }

    fn recipient(&mut self, field: &str, r: &Recipient, subject: bool) {
        match r {
            Recipient::Person { id } => {
                if !self.w.persons.get(id.ix()).map(|p| p.present).unwrap_or(false) { self.bad(format!("{field}.id {} is not a person living in the town", id.0)); }
            }
            Recipient::People(sel) => self.selector(field, sel, subject),
            Recipient::State | Recipient::Occupants | Recipient::Auction | Recipient::Landless => {}
        }
    }

    fn selection(&mut self, field: &str, sel: &Selection, own: &str, is_body: bool) {
        match sel {
            Selection::Election { method, franchise, weight, candidacy } => {
                if *method == VoteMethod::Proportional && !is_body { self.bad(format!("{field}.method \"proportional\" fills several seats and can only be used for a body; for one office use plurality, runoff, ranked, approval or borda")); }
                self.expr(&format!("{field}.franchise"), franchise, Sc::Person, true);
                self.expr(&format!("{field}.weight"), weight, Sc::Person, true);
                self.const_range(&format!("{field}.weight"), weight, 0.0, 1_000_000.0, "");
                self.expr(&format!("{field}.candidacy"), candidacy, Sc::Person, true);
            }
            Selection::Lottery { pool } => self.expr(&format!("{field}.pool"), pool, Sc::Person, true),
            Selection::Appointment { appointer } => {
                if appointer.trim().eq_ignore_ascii_case(own.trim()) { self.bad(format!("{field}.appointer cannot be \"{own}\" itself; use by \"cooptation\" if it should choose its own successors")); }
                else { self.office_or_body(&format!("{field}.appointer"), appointer); }
            }
            Selection::Merit { score } => self.expr(&format!("{field}.score"), score, Sc::Person, true),
            Selection::Fixed | Selection::Heredity | Selection::Cooptation | Selection::Auction | Selection::Force => {}
        }
    }

    fn conduct(&mut self, c: &Conduct) {
        let a = c.action;
        let duties = "attend_school, hold_job, public_labor, attend, vote, inform";
        if c.mode == Mode::Require && !a.is_duty() {
            self.bad(format!("mode \"require\" cannot be used with action \"{}\": only {duties} can be required. To compel something else, forbid its opposite or use an event rule", a.name()));
        }
        if c.mode == Mode::Forbid && a.is_duty() {
            let instead = match a {
                Action::AttendSchool => "forbid \"visit\" with when: place == \"school\"",
                Action::HoldJob => "forbid \"work\" (or \"employ\" with worker.* conditions)",
                Action::Attend => "forbid \"visit\" with a condition on place",
                Action::Vote => "narrow the franchise of the election or referendum",
                Action::PublicLabor => "repeal the rule that requires it",
                _ => "there is no way to forbid it; put it in unmodeled",
            };
            self.bad(format!("action \"{}\" can only be required (mode \"require\"), not forbidden; to keep people from it, {instead}", a.name()));
        }
        self.expr("who", &c.who, Sc::Person, false);
        self.expr("when", &c.when, Sc::Act, false);
        if a == Action::Attend && c.mode == Mode::Require {
            if !place_kinds().contains(&c.place.as_str()) { self.bad(format!("place must say where they are to attend, one of: {} (got \"{}\")", place_kinds().join(", "), c.place)); }
        } else if !c.place.trim().is_empty() {
            self.bad("place is only for action \"attend\"; to limit a rule to a kind of place put place == \"...\" in `when`");
        }
        if a == Action::PublicLabor && c.mode == Mode::Require {
            if !(c.hours_per_week > 0.0 && c.hours_per_week <= 60.0) { self.bad(format!("hours_per_week must be more than 0 and at most 60 for public_labor (got {})", c.hours_per_week)); }
        } else if c.hours_per_week != 0.0 {
            self.bad("hours_per_week is only for action \"public_labor\"; to cap working hours forbid \"work\" when hours_today >= N");
        }
        self.sanction("sanction", &c.sanction, Sc::Act);
    }

    fn levy(&mut self, l: &Levy) {
        let border = matches!(l.base, LevyBase::Import | LevyBase::Export);
        let sc = match l.base {
            LevyBase::Sale => Sc::LevySale,
            LevyBase::Import | LevyBase::Export => Sc::LevyBorder,
            _ => Sc::LevyPerson,
        };
        self.expr("rate", &l.rate, sc, true);
        self.expr("who", &l.who, sc, false);
        match l.base {
            LevyBase::Head => self.const_range("rate", &l.rate, 0.0, 1000.0, "; for a head tax the rate is coins per person per week"),
            LevyBase::Import => self.const_range("rate", &l.rate, 0.0, 5.0, "; the rate is a fraction of the value (0.5 = 50%)"),
            _ => self.const_range("rate", &l.rate, 0.0, 1.0, "; the rate is a fraction of the base: write 0.15 (or 15%) for fifteen per cent"),
        }
        if l.good.is_some() && !(border || l.base == LevyBase::Sale) { self.bad("good only applies to sale, import and export levies; remove it"); }
        self.range("evasion_fine_multiple", l.evasion_fine_multiple, 0.0, 20.0, "");
        self.range("evasion_jail_days", l.evasion_jail_days, 0.0, 60.0, "");
    }

    fn status(&mut self, r: &StatusRule) {
        if !status_name_ok(&r.name) { self.bad(format!("name \"{}\" is not valid: use a short snake_case name (lower-case letters, digits, underscores; at most 32 characters) such as \"licensed_brewer\"", r.name)); }
        for (i, g) in r.gain.iter().enumerate() {
            let f = format!("gain[{i}]");
            match g {
                StatusGain::Auto { when } => self.expr(&format!("{f}.when"), when, Sc::Person, true),
                StatusGain::Purchase { fee, who } => {
                    self.expr(&format!("{f}.fee"), fee, Sc::Person, true);
                    self.const_range(&format!("{f}.fee"), fee, 0.0, 100_000.0, " coins");
                    self.expr(&format!("{f}.who"), who, Sc::Person, false);
                }
                StatusGain::Appoint { by_office, count } => {
                    self.office_or_body(&format!("{f}.by_office"), by_office);
                    if *count > 200 { self.bad(format!("{f}.count must be at most 200 (0 = no fixed number)")); }
                }
                StatusGain::Lottery { pool, count, .. } => {
                    self.expr(&format!("{f}.pool"), pool, Sc::Person, true);
                    if *count == 0 || *count > 200 { self.bad(format!("{f}.count must be between 1 and 200 (got {count})")); }
                }
                StatusGain::Rank { score, top, pool, .. } => {
                    self.expr(&format!("{f}.score"), score, Sc::Person, true);
                    self.expr(&format!("{f}.pool"), pool, Sc::Person, false);
                    if *top == 0 || *top > 200 { self.bad(format!("{f}.top must be between 1 and 200 (got {top})")); }
                }
                StatusGain::Birth => {}
            }
        }
        for (i, l) in r.lose.iter().enumerate() {
            match l {
                StatusLoss::When { when } => self.expr(&format!("lose[{i}].when"), when, Sc::Person, true),
                StatusLoss::AfterDays { days } => { if *days == 0 || *days > 2800 { self.bad(format!("lose[{i}].days must be between 1 and 2800 (got {days})")); } }
            }
        }
    }

    fn event(&mut self, e: &EventRule) {
        let subject = match &e.trigger {
            Trigger::Schedule { weekday, hour, .. } => {
                if *weekday > 6 { self.bad(format!("trigger.weekday must be 0..6 (0 = {}, 6 = {}, the rest day); got {weekday}", WEEKDAYS[0], WEEKDAYS[6])); }
                if !(*hour >= 0.0 && *hour < 24.0) { self.bad(format!("trigger.hour must be at least 0 and less than 24 (got {hour})")); }
                false
            }
            Trigger::Event { .. } => true,
        };
        self.expr("condition", &e.condition, Sc::Condition { subject }, false);
        if e.effects.is_empty() { self.bad("effects is empty; an event rule must do something"); }
        if e.effects.len() > 12 { self.bad("at most 12 effects per event rule"); }
        let person = if subject { Sc::PersonSubject } else { Sc::Person };
        for (i, eff) in e.effects.iter().enumerate() {
            let f = format!("effects[{i}]");
            match eff {
                Effect::Pay { from, to, amount } => {
                    self.party(&format!("{f}.from"), from, subject);
                    self.party(&format!("{f}.to"), to, subject);
                    if matches!((from, to), (Party::Treasury, Party::Treasury)) { self.bad(format!("{f}: from and to are both the treasury; one side must be people")); }
                    if matches!((from, to), (Party::Subject, Party::Subject)) { self.bad(format!("{f}: from and to are both the subject")); }
                    self.expr(&format!("{f}.amount"), amount, person, true);
                    self.const_range(&format!("{f}.amount"), amount, 0.0, 1_000_000.0, " coins");
                }
                Effect::SetStatus { whom, status, on } => {
                    self.selector(&format!("{f}.whom"), whom, subject);
                    if !status_name_ok(status.trim()) { self.bad(format!("{f}.status \"{status}\" is not a valid status name (short snake_case)")); }
                    else if !*on && !has_name(&self.statuses, status) { self.bad(format!("{f}.status \"{status}\" does not exist, so it cannot be removed")); }
                }
                Effect::Punish { whom, sanction, .. } => {
                    self.selector(&format!("{f}.whom"), whom, subject);
                    self.sanction(&format!("{f}.sanction"), sanction, person);
                }
                Effect::MoveProperty { select, to, compensation } => {
                    self.expr(&format!("{f}.select"), select, Sc::Place, true);
                    self.recipient(&format!("{f}.to"), to, subject);
                    self.range(&format!("{f}.compensation"), *compensation, 0.0, 2.0, " (a fraction of the property's value)");
                }
                Effect::Seat { office, whom } => {
                    self.office(&format!("{f}.office"), office);
                    self.selector(&format!("{f}.whom"), whom, subject);
                }
                Effect::SwapHomes { a, b } => {
                    self.selector(&format!("{f}.a"), a, subject);
                    self.selector(&format!("{f}.b"), b, subject);
                }
                Effect::Give { whom, quantity, .. } => {
                    self.selector(&format!("{f}.whom"), whom, subject);
                    self.expr(&format!("{f}.quantity"), quantity, person, true);
                    self.const_range(&format!("{f}.quantity"), quantity, 0.0, 10_000.0, " units");
                }
            }
        }
    }

    fn procedure(&mut self, p: &ProcedureDef) {
        if p.proposers.is_empty() && !p.steps.is_empty() { self.bad("there are steps but no proposers, so no bill could ever be introduced; name who may propose (leave both empty to have no legislature here)"); }
        for (i, pr) in p.proposers.iter().enumerate() {
            let f = format!("proposers[{i}]");
            match pr {
                Proposer::Office { name } => self.office(&format!("{f}.name"), name),
                Proposer::Body { name } => self.body(&format!("{f}.name"), name),
                Proposer::Initiative { franchise, signatures } => {
                    self.expr(&format!("{f}.franchise"), franchise, Sc::Person, true);
                    if !(*signatures > 0.0 && *signatures <= 1.0) { self.bad(format!("{f}.signatures is the share of the franchise who must sign: more than 0, at most 1 (got {signatures})")); }
                }
            }
        }
        for (i, st) in p.steps.iter().enumerate() {
            let f = format!("steps[{i}]");
            match st {
                Step::Assent { office } => self.office(&format!("{f}.office"), office),
                Step::Body { name, threshold } => {
                    self.body(&format!("{f}.name"), name);
                    if !(*threshold >= 0.0 && *threshold < 1.0) { self.bad(format!("{f}.threshold must be at least 0 and less than 1: a bill passes with MORE than this share of votes cast (got {threshold})")); }
                }
                Step::Referendum { franchise, weight, threshold, turnout } => {
                    self.expr(&format!("{f}.franchise"), franchise, Sc::Person, true);
                    self.expr(&format!("{f}.weight"), weight, Sc::Person, true);
                    if !(*threshold >= 0.0 && *threshold < 1.0) { self.bad(format!("{f}.threshold must be at least 0 and less than 1: a bill passes with MORE than this share of votes cast (got {threshold})")); }
                    self.range(&format!("{f}.turnout"), *turnout, 0.0, 1.0, "");
                }
            }
        }
        if let Some(v) = &p.veto {
            self.office("veto.office", &v.office);
            if !v.override_body.trim().is_empty() {
                self.body("veto.override_body", &v.override_body);
                if !(v.override_threshold >= 0.0 && v.override_threshold < 1.0) { self.bad(format!("veto.override_threshold must be at least 0 and less than 1 (got {})", v.override_threshold)); }
            }
        }
    }

    fn name(&mut self, field: &str, name: &str) {
        if name.trim().is_empty() { self.bad(format!("{field} is empty")); }
        else if name.len() > 40 { self.bad(format!("{field} is too long (at most 40 characters)")); }
    }

    fn clause(&mut self, c: &Clause) {
        let w = self.w;
        match c {
            Clause::Conduct(c) => self.conduct(c),
            Clause::Levy(l) => self.levy(l),
            Clause::Transfer(t) => {
                self.expr("amount", &t.amount, Sc::Person, true);
                self.const_range("amount", &t.amount, 0.0, 100_000.0, " coins per payment");
                if constant(&t.amount) == Some(0.0) { self.bad("amount is 0, so nothing would be paid"); }
                self.expr("who", &t.who, Sc::Person, false);
            }
            Clause::Subsidy(s) => {
                self.expr("fraction", &s.fraction, Sc::Person, true);
                self.const_range("fraction", &s.fraction, 0.0, 1.0, "; it is the share of the price the treasury pays (1 = free to the buyer)");
                self.expr("who", &s.who, Sc::Person, false);
            }
            Clause::Price(p) => {
                if p.min.trim().is_empty() && p.max.trim().is_empty() { self.bad("a price rule needs a min or a max (leave the other as \"\")"); }
                self.expr("min", &p.min, Sc::Priced, false);
                self.expr("max", &p.max, Sc::Priced, false);
                self.const_range("min", &p.min, 0.0, 100_000.0, " coins");
                self.const_range("max", &p.max, 0.0, 100_000.0, " coins");
                if let (Some(lo), Some(hi)) = (constant(&p.min), constant(&p.max)) {
                    if lo > hi { self.bad(format!("min ({lo}) is above max ({hi})")); }
                }
                self.expr("who", &p.who, Sc::Priced, false);
                self.sanction("sanction", &p.sanction, Sc::Priced);
            }
            Clause::Status(r) => self.status(r),
            Clause::Event(e) => self.event(e),
            Clause::Property(p) => {
                self.expr("select", &p.select, Sc::Place, true);
                self.recipient("to", &p.to, false);
                self.range("compensation", p.compensation, 0.0, 2.0, " (a fraction of the property's value: 0 = seizure, 1 = purchase at full value)");
            }
            Clause::Office(o) => {
                self.name("name", &o.name);
                if has_name(&w.polity.bodies.iter().filter(|b| !b.abolished).map(|b| b.def.name.clone()).collect::<Vec<_>>(), &o.name) { self.bad(format!("name \"{}\" is already the name of a body; choose another", o.name)); }
                self.selection("selection", &o.selection, &o.name, false);
                if o.term_days > 2800 { self.bad("term_days must be at most 2800 (0 = for life; a year is 28 days)"); }
                self.range("salary", o.salary, 0.0, 1000.0, " coins a day");
                self.expr("eligibility", &o.eligibility, Sc::Person, true);
                let h = o.holder.trim();
                if !(h.is_empty() || h == "player" || h == "keep") {
                    match h.parse::<u32>() {
                        Ok(id) if w.persons.get(id as usize).map(|p| p.present).unwrap_or(false) => {}
                        _ => self.bad(format!("holder must be \"player\", \"keep\", \"\" (fill by the selection rule) or the id of a person living in the town as a string (got \"{h}\")")),
                    }
                }
            }
            Clause::Body(b) => {
                self.name("name", &b.name);
                if has_name(&w.polity.offices.iter().filter(|o| !o.abolished).map(|o| o.def.name.clone()).collect::<Vec<_>>(), &b.name) { self.bad(format!("name \"{}\" is already the name of an office; choose another", b.name)); }
                if b.seats == 0 || b.seats > 50 { self.bad(format!("seats must be between 1 and 50 (got {})", b.seats)); }
                self.selection("selection", &b.selection, &b.name, true);
                if b.term_days > 2800 { self.bad("term_days must be at most 2800 (0 = for life; a year is 28 days)"); }
                self.range("salary", b.salary, 0.0, 1000.0, " coins a day per member");
                self.expr("eligibility", &b.eligibility, Sc::Person, true);
            }
            Clause::Procedure(p) => self.procedure(p),
            Clause::Unit(u) => {
                self.name("name", &u.name);
                if u.staff > 40 { self.bad(format!("staff must be at most 40 (got {})", u.staff)); }
                self.range("wage", u.wage, 0.0, 1000.0, " coins a day");
                self.range("fine_share", u.fine_share, 0.0, 1.0, "");
                self.range("bounty", u.bounty, 0.0, 1000.0, " coins per conviction");
                self.range("quota_per_week", u.quota_per_week, 0.0, 100.0, "");
                self.range("quota_penalty", u.quota_penalty, 0.0, 1000.0, " coins");
                self.expr("posts", &u.posts, Sc::Place, true);
                self.expr("eligibility", &u.eligibility, Sc::Person, true);
                if !u.commander.trim().is_empty() { self.office("commander", &u.commander); }
                for t in &u.mandate {
                    let known = t.eq_ignore_ascii_case(&self.s.title) || w.statutes.iter().any(|s| s.is_active() && s.title.eq_ignore_ascii_case(t));
                    if !known { self.bad(format!("mandate names \"{t}\", but no statute in force has that title; use exact titles, or leave mandate empty for all statutes")); }
                }
            }
            Clause::Instrument(i) => match &i.kind {
                InstrumentKind::InformerReward { share, flat } => {
                    self.range("share", *share, 0.0, 1.0, " (a share of the fine)");
                    self.range("flat", *flat, 0.0, 1000.0, " coins");
                    if i.on && *share == 0.0 && *flat == 0.0 { self.bad("an informer reward needs a share of the fine or a flat sum"); }
                }
                InstrumentKind::Checkpoint { places } | InstrumentKind::Watchpost { places } => self.expr("places", places, Sc::Place, true),
                InstrumentKind::Registry { .. } => {}
                InstrumentKind::Search { who, per_week } => {
                    self.expr("who", who, Sc::Person, true);
                    self.range("per_week", *per_week, 0.0, 14.0, " searches a week");
                }
                InstrumentKind::Inspectors { count, wage } => {
                    if *count > 20 { self.bad(format!("count must be at most 20 (got {count})")); }
                    self.range("wage", *wage, 0.0, 1000.0, " coins a day");
                }
            },
            Clause::Court(d) => match d {
                CourtDef::Summary => {}
                CourtDef::Judge { office } => {
                    self.office("office", office);
                    // The office must carry the power to judge: as this statute defines it, else as it stands.
                    let here = self.s.clauses.iter().find_map(|c| match c { Clause::Office(o) if o.name.eq_ignore_ascii_case(office.trim()) => Some(o.powers.contains(&Power::Judge)), _ => None });
                    let standing = w.polity.offices.iter().find(|o| !o.abolished && o.def.name.eq_ignore_ascii_case(office.trim())).map(|o| o.def.powers.contains(&Power::Judge));
                    if here.or(standing) == Some(false) { self.bad(format!("office \"{office}\" does not have the \"judge\" power; add it to the office's powers")); }
                }
                CourtDef::Jury { size, pool } => {
                    if *size == 0 || *size > 25 { self.bad(format!("size must be between 1 and 25 (got {size})")); }
                    self.expr("pool", pool, Sc::Person, true);
                }
            },
            Clause::Assessment(a) => {
                if !status_name_ok(&a.name) { self.bad(format!("name \"{}\" must be a short snake_case word (letters, digits, underscores), since it is used as score(\"name\")", a.name)); }
                self.expr("who", &a.who, Sc::Person, false);
                self.range("cost", a.cost, 0.0, 50.0, " coins per examination");
                self.sanction("sanction", &a.sanction, Sc::Person);
                let chain = w.polity.chain(self.jur);
                let clerks = w.firms.iter().any(|f| f.kind == FirmKind::Office && f.open && chain.contains(&f.jur) && f.capacity > 0);
                let hires = self.clerks_in_statute;
                if !clerks && !hires { self.bad("examinations are carried out by clerks, and this jurisdiction employs none: add a clerks clause"); }
            }
            Clause::Clerks { count, wage } => {
                if *count > 20 { self.bad(format!("count must be at most 20 (got {count})")); }
                self.range("wage", *wage, 0.0, 1000.0, " coins a day");
            }
            Clause::Abolish { name } => {
                let exists = w.polity.offices.iter().any(|o| !o.abolished && o.def.name.eq_ignore_ascii_case(name.trim()))
                    || w.polity.bodies.iter().any(|b| !b.abolished && b.def.name.eq_ignore_ascii_case(name.trim()))
                    || w.polity.units.iter().any(|u| !u.disbanded && u.def.name.eq_ignore_ascii_case(name.trim()));
                if !exists { self.bad(format!("there is no office, body or unit called \"{name}\" to abolish")); }
            }
            Clause::Research { per_day, .. } => {
                if !(*per_day > 0.0 && *per_day <= 10_000.0) { self.bad(format!("per_day must be more than 0 and at most 10000 coins (got {per_day})")); }
            }
            Clause::PublicWorks(p) => {
                if p.jobs == 0 || p.jobs > 60 { self.bad(format!("jobs must be between 1 and 60 (got {})", p.jobs)); }
                self.range("wage", p.wage, 0.0, 1000.0, " coins a day");
                self.expr("who", &p.who, Sc::Person, true);
            }
            Clause::Mint { amount, .. } => {
                if !(*amount > 0.0 && *amount <= 1_000_000.0) { self.bad(format!("amount must be more than 0 and at most 1000000 coins (got {amount})")); }
            }
            Clause::Repeal { statutes } => {
                if statutes.is_empty() { self.bad("statutes is empty; list the ids of the statutes to strike"); }
                for id in statutes {
                    if self.s.id.0 != 0 && *id == self.s.id { self.bad("a statute cannot repeal itself"); continue; }
                    match w.statute(*id) {
                        Some(t) if t.is_active() => {}
                        Some(t) => self.bad(format!("statute {} (\"{}\") is not in force", id.0, t.title)),
                        None => {
                            let live: Vec<String> = w.statutes.iter().filter(|s| s.is_active()).map(|s| format!("{} \"{}\"", s.id.0, s.title)).collect();
                            self.bad(format!("there is no statute with id {}; statutes in force: {}", id.0, if live.is_empty() { "none".to_string() } else { live.join(", ") }));
                        }
                    }
                }
            }
            Clause::Declaration { text, rename_town } => {
                if text.trim().is_empty() && rename_town.trim().is_empty() { self.bad("a declaration needs text or rename_town"); }
                if text.len() > 400 { self.bad("text is too long (at most 400 characters)"); }
                if rename_town.len() > 30 { self.bad("rename_town is too long (at most 30 characters)"); }
            }
        }
    }
}

/// Check a draft. Returns problems in words its author can act on; empty means valid.
pub fn validate(w: &World, s: &Statute) -> Vec<String> {
    let mut statuses = w.status_names.clone();
    let mut offices: Vec<String> = w.polity.offices.iter().filter(|o| !o.abolished).map(|o| o.def.name.clone()).collect();
    let mut bodies: Vec<String> = w.polity.bodies.iter().filter(|b| !b.abolished).map(|b| b.def.name.clone()).collect();
    let add = |list: &mut Vec<String>, name: &str| {
        let n = name.trim();
        if !n.is_empty() && !has_name(list, n) { list.push(n.to_string()); }
    };
    for c in &s.clauses {
        match c {
            Clause::Status(r) => add(&mut statuses, &r.name),
            Clause::Office(o) => add(&mut offices, &o.name),
            Clause::Body(b) => add(&mut bodies, &b.name),
            Clause::Conduct(c) => add(&mut statuses, &c.sanction.add_status),
            Clause::Price(p) => add(&mut statuses, &p.sanction.add_status),
            Clause::Event(e) => {
                for eff in &e.effects {
                    match eff {
                        Effect::SetStatus { status, on: true, .. } => add(&mut statuses, status),
                        Effect::Punish { sanction, .. } => add(&mut statuses, &sanction.add_status),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    let n_statuses = statuses.len();
    let mut assessments = w.assessment_names.clone();
    for c in &s.clauses { if let Clause::Assessment(a) = c { add(&mut assessments, &a.name); } }
    let clerks_in_statute = s.clauses.iter().any(|c| matches!(c, Clause::Clerks { count, .. } if *count > 0));
    let jur = w.polity.jur_by_name(&s.jurisdiction).unwrap_or(w.polity.town);
    let mut ck = Check { w, s, errs: Vec::new(), at: String::new(), statuses, assessments, clerks_in_statute, jur, offices, bodies };

    if s.title.trim().is_empty() { ck.bad("title is empty; give the statute a short name"); }
    if s.title.len() > 80 { ck.bad("title is too long (at most 80 characters)"); }
    if !s.jurisdiction.trim().is_empty() && w.polity.jur_by_name(&s.jurisdiction).is_none() {
        let wards: Vec<&str> = w.polity.wards.iter().filter_map(|j| w.polity.jurisdictions.get(j.ix())).map(|j| j.name.as_str()).collect();
        ck.bad(format!("jurisdiction: there is no ward called \"{}\"; use \"\" for the whole town or one of: {}", s.jurisdiction, wards.join(", ")));
    }
    if s.clauses.is_empty() { ck.bad("clauses is empty; a statute must do something (for a purely symbolic act use a declaration clause, and list what cannot be modelled under unmodeled)"); }
    if s.clauses.len() > 24 { ck.bad(format!("at most 24 clauses per statute (got {}); split it into several statutes", s.clauses.len())); }
    if n_statuses > 64 { ck.bad(format!("the town can keep at most 64 legal statuses; this statute would bring the number to {n_statuses}")); }
    let mut seen: Vec<String> = Vec::new();
    for c in &s.clauses {
        let key = match c {
            Clause::Status(r) => format!("status {}", r.name.to_ascii_lowercase()),
            Clause::Office(o) => format!("office {}", o.name.trim().to_ascii_lowercase()),
            Clause::Body(b) => format!("body {}", b.name.trim().to_ascii_lowercase()),
            Clause::Unit(u) => format!("unit {}", u.name.trim().to_ascii_lowercase()),
            _ => continue,
        };
        if seen.contains(&key) { ck.bad(format!("the {key} is defined twice in this statute; define it once")); }
        seen.push(key);
    }
    for (i, c) in s.clauses.iter().take(24).enumerate() {
        ck.at = format!("clauses[{i}] ({})", clause_kind(c));
        ck.clause(c);
    }
    ck.errs
}
