//! Competences and rights: what each level may legislate about, and what no
//! statute may do. All of it is mechanical comparison of clauses with clauses;
//! whether anyone challenges a statute and whether judges strike it are
//! people's decisions (`gov`, `decide`).
//!
//! Competence, while any `Competence` clause is in force:
//!  * clauses that frame government (office, body, procedure, court, abolish, competence, right, repeal,
//!    declaration) are within every level's competence;
//!  * a matter granted `exclusive`ly belongs to the levels it is granted to and to no other;
//!  * a level named in a competence clause that is not exclusive has enumerated powers: it may legislate only on
//!    the matters granted to it;
//!  * any other level keeps the residue: whatever is not exclusively another's.
//!
//! A right declared by a statute of some jurisdiction protects against statutes of that jurisdiction and of every
//! district under it.
use super::ctx::*;
use super::index::idx;
use super::*;
use crate::expr::{Ast, Value};

/// Clause kinds that frame government and so are never outside a level's competence.
pub(crate) fn frames(c: &Clause) -> bool {
    matches!(c, Clause::Office(_) | Clause::Body(_) | Clause::Procedure(_) | Clause::Court(_) | Clause::Abolish { .. } | Clause::Competence(_) | Clause::Right(_) | Clause::Repeal { .. } | Clause::Declaration { .. })
}

/// The levels a competence clause grants to.
pub(crate) fn grantees(w: &World, of: &str) -> Vec<JurId> {
    let t = of.trim();
    let lower = t.to_lowercase();
    if let Some(rest) = lower.strip_prefix("districts of") {
        let parent = if rest.trim().is_empty() { Some(w.polity.town) } else { w.polity.jur_by_name(&t[t.len() - rest.len()..]) };
        return parent.map(|p| w.polity.children(p)).unwrap_or_default();
    }
    if lower == "districts" { return w.polity.children(w.polity.town); }
    w.polity.jur_by_name(t).into_iter().collect()
}

/// Is `of` something a competence clause can name in this world?
pub(crate) fn grantee_exists(w: &World, of: &str) -> bool {
    let t = of.trim().to_lowercase();
    if t.is_empty() || t == "districts" { return true; }
    if let Some(rest) = t.strip_prefix("districts of") { return rest.trim().is_empty() || w.polity.jur_by_name(rest.trim()).is_some(); }
    w.polity.jur_by_name(&t).is_some()
}

fn competences(w: &World) -> Vec<CompetenceDef> {
    let ix = idx(w);
    ix.competences.iter().filter_map(|r| match r.get(w) { Some(Clause::Competence(c)) => Some(c.clone()), _ => None }).collect()
}

/// Is `jur` competent for clause `c`, and if not, which level is (the first granted it)?
fn competence(w: &World, comps: &[CompetenceDef], jur: JurId, c: &Clause) -> Result<(), Option<JurId>> {
    if comps.is_empty() || frames(c) { return Ok(()); }
    let covers = |d: &CompetenceDef| d.matters.iter().any(|m| crate::gov::matter_covers(m, c));
    let exclusive: Vec<&CompetenceDef> = comps.iter().filter(|d| d.exclusive && covers(d)).collect();
    if !exclusive.is_empty() {
        let to: Vec<JurId> = exclusive.iter().flat_map(|d| grantees(w, &d.of)).collect();
        return if to.contains(&jur) { Ok(()) } else { Err(to.first().copied()) };
    }
    let enumerated = comps.iter().any(|d| !d.exclusive && grantees(w, &d.of).contains(&jur));
    if !enumerated { return Ok(()); }
    if comps.iter().any(|d| grantees(w, &d.of).contains(&jur) && covers(d)) { return Ok(()); }
    Err(comps.iter().filter(|d| covers(d)).flat_map(|d| grantees(w, &d.of)).next())
}

/// See `law::competent`.
pub fn competent(w: &World, jur: JurId, clause: &Clause) -> bool { competence(w, &competences(w), jur, clause).is_ok() }

// ------------------------------------------------------------------ rights

/// Every expression in a clause (what a protected distinction might be read in).
pub(crate) fn exprs_of(c: &Clause) -> Vec<&str> {
    let mut v: Vec<&str> = Vec::new();
    fn sel<'a>(v: &mut Vec<&'a str>, s: &'a Selector) { v.push(&s.filter); v.push(&s.by); }
    fn sanction<'a>(v: &mut Vec<&'a str>, s: &'a Sanction) { v.push(&s.fine); }
    fn selection<'a>(v: &mut Vec<&'a str>, s: &'a Selection) {
        match s {
            Selection::Election { franchise, weight, candidacy, .. } => { v.push(franchise); v.push(weight); v.push(candidacy); }
            Selection::Lottery { pool } => v.push(pool),
            Selection::Merit { score } => v.push(score),
            Selection::Indirect { college: College::Districts { electors, .. } } => v.push(electors),
            _ => {}
        }
    }
    match c {
        Clause::Conduct(x) => { v.push(&x.who); v.push(&x.when); sanction(&mut v, &x.sanction); }
        Clause::Levy(x) => { v.push(&x.who); v.push(&x.rate); v.push(&x.what); }
        Clause::Transfer(x) => { v.push(&x.who); v.push(&x.amount); }
        Clause::Subsidy(x) => { v.push(&x.who); v.push(&x.fraction); }
        Clause::Price(x) => { v.push(&x.who); v.push(&x.min); v.push(&x.max); sanction(&mut v, &x.sanction); }
        Clause::Status(x) => {
            for g in &x.gain {
                match g {
                    StatusGain::Auto { when } => v.push(when),
                    StatusGain::Purchase { fee, who } => { v.push(fee); v.push(who); }
                    StatusGain::Lottery { pool, .. } => v.push(pool),
                    StatusGain::Rank { score, pool, .. } => { v.push(score); v.push(pool); }
                    _ => {}
                }
            }
            for l in &x.lose { if let StatusLoss::When { when } = l { v.push(when); } }
        }
        Clause::Event(e) => {
            v.push(&e.condition);
            for eff in &e.effects {
                match eff {
                    Effect::Pay { from, to, amount } => { for p in [from, to] { if let Purse::People(s) = p { sel(&mut v, s); } } v.push(amount); }
                    Effect::SetStatus { whom, .. } | Effect::Seat { whom, .. } => sel(&mut v, whom),
                    Effect::Punish { whom, sanction: s, .. } => { sel(&mut v, whom); sanction(&mut v, s); }
                    Effect::MoveProperty { select, to, .. } => { v.push(select); if let Recipient::People(s) = to { sel(&mut v, s); } }
                    Effect::SwapHomes { a, b } => { sel(&mut v, a); sel(&mut v, b); }
                    Effect::Give { whom, quantity, .. } => { sel(&mut v, whom); v.push(quantity); }
                }
            }
        }
        Clause::Property(p) => { v.push(&p.select); if let Recipient::People(s) = &p.to { sel(&mut v, s); } }
        Clause::Office(o) => { v.push(&o.eligibility); selection(&mut v, &o.selection); }
        Clause::Body(b) => { v.push(&b.eligibility); selection(&mut v, &b.selection); for g in &b.groups { v.push(&g.roll); selection(&mut v, &g.selection); } }
        Clause::Procedure(p) => {
            for pr in &p.proposers { if let Proposer::Initiative { franchise, .. } = pr { v.push(franchise); } }
            for st in &p.steps {
                match st {
                    Step::Referendum { franchise, weight, .. } => { v.push(franchise); v.push(weight); }
                    Step::Chamber { blocs, .. } => { for e in blocs { v.push(e); } }
                    _ => {}
                }
            }
        }
        Clause::Unit(u) => { v.push(&u.posts); v.push(&u.eligibility); }
        Clause::Assessment(a) => { v.push(&a.who); sanction(&mut v, &a.sanction); }
        Clause::PublicWorks(p) => v.push(&p.who),
        Clause::Zone(z) => v.push(&z.where_),
        Clause::Districts(d) => match &d.scheme { Scheme::Assign { rules } => { for (e, _) in rules { v.push(e); } } Scheme::Drawn { favour, .. } => v.push(favour), Scheme::Equal { .. } => {} },
        Clause::Agency(a) => {
            v.push(&a.eligibility);
            for t in &a.tasks {
                match t {
                    Task::Build { where_, .. } => v.push(where_),
                    Task::Distribute { quantity, who, .. } => { v.push(quantity); v.push(who); }
                    Task::Lend { who, limit, .. } => { v.push(who); v.push(limit); }
                    Task::Stock { max_price, .. } => v.push(max_price),
                    Task::Operate { pricing: Pricing::Set { price }, .. } => v.push(price),
                    Task::Enforce { posts, .. } => v.push(posts),
                    _ => {}
                }
            }
        }
        Clause::Plan(p) => { v.push(&p.for_); v.push(&p.quota); v.push(&p.price); sanction(&mut v, &p.sanction); }
        Clause::Party(p) => v.push(&p.admits),
        _ => {}
    }
    v.retain(|e| !e.trim().is_empty());
    v
}

/// Names an expression reads: every part of every variable path, and the literal arguments of `has`, `holds`,
/// `member`, `score`, `tested`, `works_as`.
pub(crate) fn names_read(e: &str) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(a: &Ast, out: &mut Vec<String>) {
        match a {
            Ast::Var(p) => out.extend(p.iter().map(|x| x.to_lowercase())),
            Ast::Call(name, args) => {
                if let (true, Some(Ast::Lit(Value::Str(s)))) = (["has", "holds", "member", "score", "tested", "works_as"].contains(&name.as_str()), args.first()) { out.push(s.to_lowercase()); }
                for x in args { walk(x, out); }
            }
            Ast::List(l) => l.iter().for_each(|x| walk(x, out)),
            Ast::Not(x) | Ast::Neg(x) => walk(x, out),
            Ast::Tern(a, b, c) => { walk(a, out); walk(b, out); walk(c, out); }
            Ast::Bin(_, l, r) => { walk(l, out); walk(r, out); }
            Ast::Lit(_) => {}
        }
    }
    if let Ok(a) = crate::expr::compile(e) { walk(&a, &mut out); }
    out
}

/// What conduct a levy burdens (for rights that protect conduct).
fn burdened_by(b: LevyBase) -> &'static [Action] {
    match b {
        LevyBase::Toll => &[Action::Visit, Action::BeOutside],
        LevyBase::Sale => &[Action::Sell],
        LevyBase::Payroll => &[Action::Employ],
        LevyBase::Wage | LevyBase::Income => &[Action::Work],
        LevyBase::Profit => &[Action::Produce, Action::Sell],
        LevyBase::RentIncome => &[Action::Let],
        LevyBase::Interest => &[Action::Lend],
        LevyBase::Import => &[Action::Buy],
        LevyBase::Export => &[Action::Sell],
        LevyBase::Wealth | LevyBase::LandValue | LevyBase::BuildingValue | LevyBase::Vacancy => &[Action::OwnProperty],
        LevyBase::Head => &[Action::Dwell],
        LevyBase::Nuisance => &[Action::Produce],
        LevyBase::FirmProfit => &[Action::Produce, Action::Sell],
        LevyBase::Inheritance => &[],
    }
}

/// Two conditions plainly exclusive of each other (one is the other negated).
fn disjoint(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let (a, b) = (norm(a), norm(b));
    let neg = |x: &str, y: &str| x == format!("!{y}") || x == format!("!({y})");
    neg(&a, &b) || neg(&b, &a)
}

/// A constant expression's value.
fn constant(e: &str) -> Option<f32> { super::validate::constant(e) }

fn sanctions_of(c: &Clause) -> Vec<(&Sanction, bool)> {
    match c {
        Clause::Conduct(x) => vec![(&x.sanction, false)],
        Clause::Price(x) => vec![(&x.sanction, false)],
        Clause::Plan(x) => vec![(&x.sanction, false)],
        Clause::Assessment(x) => vec![(&x.sanction, false)],
        Clause::Event(e) => e.effects.iter().filter_map(|x| match x { Effect::Punish { sanction, .. } => Some((sanction, true)), _ => None }).collect(),
        _ => Vec::new(),
    }
}

/// Does a sanction go beyond a fine of `max` (or could its fine exceed it)?
fn beyond(s: &Sanction, max: Option<f32>) -> bool {
    let more = s.jail_days > 0.0 || s.exile || s.execute || s.sterilize || s.confiscate;
    let fine = if s.fine.trim().is_empty() { Some(0.0) } else { constant(&s.fine) };
    more || match (fine, max) { (Some(f), Some(m)) => f > m + 1e-6, (None, _) => true, (Some(f), None) => f > 0.0 }
}

/// Could a levy's rate on this base exceed a cap? Sampled over the town's people (or firms) at several sizes of base.
fn exceeds_cap(w: &World, l: &Levy, cap: &str) -> bool {
    if let (Some(r), Some(m)) = (constant(&l.rate), constant(cap)) { return r > m + 1e-6; }
    let amounts = [1.0, 10.0, 100.0, 1000.0, 10000.0];
    let firm_base = matches!(l.base, LevyBase::Sale | LevyBase::Payroll | LevyBase::Nuisance | LevyBase::FirmProfit);
    if firm_base {
        for f in w.firms.iter().filter(|f| f.open).take(200) {
            for a in amounts {
                let rate = fiscal::firm_levy_rate(w, l, f.id, a).unwrap_or(0.0);
                let m = firm_num_with(w, cap, f.id, &[("amount", a)], f32::INFINITY);
                if rate > m + 1e-6 { return true; }
            }
        }
        return false;
    }
    let people: Vec<PersonId> = w.persons.iter().filter(|p| p.present).map(|p| p.id).collect();
    let step = (people.len() / 200).max(1);
    for p in people.iter().step_by(step).copied().chain(std::iter::once(NOBODY)) {
        for a in amounts {
            let rate = if p == NOBODY { constant(&l.rate).unwrap_or(0.0) } else { fiscal::levy_rate(w, l, p, a).unwrap_or(0.0) };
            let m = if p == NOBODY { constant(cap).unwrap_or(f32::INFINITY) } else { person_num(w, cap, p, &[("amount", a)], f32::INFINITY) };
            if rate > m + 1e-6 { return true; }
        }
    }
    false
}

/// The franchises a clause sets: (where in the clause, franchise expression, roll).
fn franchises(c: &Clause) -> Vec<(String, &str, &str)> {
    let mut v = Vec::new();
    fn el(s: &Selection) -> Option<&str> { match s { Selection::Election { franchise, .. } => Some(franchise.as_str()), _ => None } }
    match c {
        Clause::Office(o) => { if let Some(f) = el(&o.selection) { v.push(("the election to it".to_string(), f, "true")); } }
        Clause::Body(b) => {
            if b.groups.is_empty() {
                if let Some(f) = el(&b.selection) { v.push(("the election to it".to_string(), f, "true")); }
            } else {
                for (i, g) in b.groups.iter().enumerate() { if let Some(f) = el(&g.selection) { v.push((format!("seat group {}", i + 1), f, g.roll.as_str())); } }
            }
        }
        Clause::Procedure(p) => {
            for (i, s) in p.steps.iter().enumerate() { if let Step::Referendum { franchise, .. } = s { v.push((format!("the referendum at step {}", i + 1), franchise.as_str(), "true")); } }
        }
        _ => {}
    }
    v
}

/// Why each clause of a statute offends, with a reason in words.
pub(crate) fn offences(w: &World, s: &Statute) -> Vec<(Offends, String)> {
    let mut out = Vec::new();
    let jur = resolve_jur(w, s);
    // Competence.
    let comps = competences(w);
    for (i, c) in s.clauses.iter().enumerate() {
        if let Err(belongs) = competence(w, &comps, jur, c) {
            let to = belongs.map(|j| format!("; it belongs to {}", jur_name(w, j))).unwrap_or_default();
            out.push((Offends { ground: Ground::Competence { belongs_to: belongs }, clause_ix: i }, format!("{} may not legislate on this matter ({}){to}", jur_name(w, jur), c.kind().replace('_', " "))));
        }
    }
    // Rights in force here (and any this statute itself declares).
    let ix = idx(w);
    let mut rights: Vec<(StatuteId, usize, RightDef, String)> = Vec::new();
    for r in &ix.rights {
        if !within(w, jur, r.jur) { continue; }
        if let Some(Clause::Right(d)) = r.get(w) { rights.push((r.statute, r.clause as usize, d.clone(), title_of(w, r.statute))); }
    }
    for (i, c) in s.clauses.iter().enumerate() { if let Clause::Right(d) = c { if !rights.iter().any(|(sid, ci, _, _)| *sid == s.id && *ci == i) { rights.push((s.id, i, d.clone(), s.title.clone())); } } }
    if rights.is_empty() { return out; }
    let court = w.polity.jurisdictions.get(jur.ix()).map(|j| j.court.mode.name()).unwrap_or("summary");
    for (i, c) in s.clauses.iter().enumerate() {
        if matches!(c, Clause::Right(_) | Clause::Competence(_)) { continue; }
        for (sid, ci, right, title) in &rights {
            let ground = || Ground::Right { statute: *sid, clause: *ci, name: right.name.clone() };
            let named = format!("the right \"{}\" (declared in \"{title}\")", right.name);
            let why: Option<String> = match &right.protects {
                Protection::Conduct { action, when, .. } => match c {
                    Clause::Conduct(x) if x.mode == Mode::Forbid && x.action == *action && !disjoint(&x.when, when) => Some(format!("it forbids {} protected by {named}", action.name().replace('_', " "))),
                    Clause::Levy(x) if burdened_by(x.base).contains(action) => Some(format!("its {} levy burdens {} protected by {named}", x.base.name().replace('_', " "), action.name().replace('_', " "))),
                    _ => None,
                },
                Protection::Equal { by } => {
                    let read: Vec<String> = exprs_of(c).iter().flat_map(|e| names_read(e)).collect();
                    by.iter().find(|b| read.contains(&b.trim().to_lowercase())).map(|b| format!("its conditions turn on \"{b}\", a distinction {named} forbids"))
                }
                Protection::Process { court: need, max_fine } => {
                    let cap = constant(max_fine);
                    sanctions_of(c).into_iter().find(|(sx, no_trial)| beyond(sx, cap) && (*no_trial || !court.eq_ignore_ascii_case(need.trim()))).map(|(_, no_trial)| {
                        if no_trial { format!("it punishes without trial beyond what {named} allows") } else { format!("it punishes beyond a fine of {} without a {} court, contrary to {named}", max_fine.trim(), need.trim()) }
                    })
                }
                Protection::Property { compensation } => {
                    let paid = match c {
                        Clause::Property(p) => Some(p.compensation),
                        Clause::Event(e) => e.effects.iter().filter_map(|x| match x { Effect::MoveProperty { compensation, .. } => Some(*compensation), _ => None }).reduce(f32::min),
                        _ => None,
                    };
                    paid.filter(|p| *p + 1e-6 < *compensation).map(|p| format!("it takes property paying {}% of its value where {named} requires {}%", (p * 100.0).round(), (compensation * 100.0).round()))
                }
                Protection::LevyCap { base, max_rate } => match c {
                    Clause::Levy(x) if x.base.name().eq_ignore_ascii_case(base.trim()) || serde_json::from_value::<LevyBase>(serde_json::Value::String(base.trim().to_lowercase())).ok() == Some(x.base) => {
                        exceeds_cap(w, x, max_rate).then(|| format!("its rate can exceed {} on {}, the cap {named} sets", max_rate.trim(), base.trim()))
                    }
                    _ => None,
                },
                Protection::Franchise { who } => franchises(c).into_iter().find(|(_, f, roll)| {
                    w.persons.iter().any(|p| p.present && person_truth(w, who, p.id) && !(person_truth(w, f, p.id) && person_truth(w, roll, p.id)))
                }).map(|(where_, _, _)| format!("{where_} denies the vote to some whom {named} protects")),
            };
            if let Some(why) = why { out.push((Offends { ground: ground(), clause_ix: i }, why)); }
        }
    }
    out
}

/// See `law::offends`.
pub fn offends(w: &World, s: &Statute) -> Vec<Offends> { offences(w, s).into_iter().map(|(o, _)| o).collect() }
