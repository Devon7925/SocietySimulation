//! Checking a draft. Every message says where the problem is and what would
//! fix it, in words a drafter (a person or the drafting model) can act on.
//! Names of things of this world are resolved here; one that names nothing is
//! refused with the nearest real names offered in its place.
use super::ctx::{is_everyone, resolve_jur};
use super::index::PlaceSpec;
use super::*;
use crate::codex::{BuildingClass, Capability, ALL_BUILDING_CLASSES, ALL_CAPABILITIES};
use crate::expr::{self, Ast, EmptyScope, Value};
use crate::scope::{self, ScopeKind};

/// The value of an expression that uses no variables, if it is one.
pub(crate) fn constant(src: &str) -> Option<f32> {
    if src.trim().is_empty() || expr::check(src, &[], &[]).is_err() { return None; }
    let v = expr::eval_num(src, &EmptyScope, f32::NAN);
    v.is_finite().then_some(v)
}

/// The most clauses one statute may hold.
pub(crate) const MAX_CLAUSES: usize = 32;

// ------------------------------------------------------------------ scopes

/// Which variables an expression may use.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Sc {
    /// The town and the moment; with `subject.*` when an event befalls someone.
    Town { subject: bool },
    Person,
    /// A person, with the subject of the triggering event as `subject.*`.
    PersonSubject,
    Firm,
    Parcel,
    Act,
    Place,
    District,
    /// A person plus `price` (price rules).
    Priced,
    /// A person plus `amount` and the schedule functions (levies on people).
    LevyPerson,
    /// A firm plus `amount` and the schedule functions (levies on firms).
    LevyFirm,
    /// The town plus `amount`, `good` and the schedule functions (levies at the border).
    LevyBorder,
    /// A firm plus `amount` (a plan's sanction).
    FirmAmount,
}

impl Sc {
    pub(crate) fn vars(self) -> (Vec<&'static str>, Vec<&'static str>) {
        let (mut v, mut f) = match self {
            Sc::Town { .. } => scope::vars_for(ScopeKind::Town),
            Sc::Person | Sc::PersonSubject | Sc::Priced | Sc::LevyPerson => scope::vars_for(ScopeKind::Person),
            Sc::Firm | Sc::LevyFirm | Sc::FirmAmount => scope::vars_for(ScopeKind::Firm),
            Sc::Parcel => scope::vars_for(ScopeKind::Parcel),
            Sc::Act => scope::vars_for(ScopeKind::Act),
            Sc::Place => scope::vars_for(ScopeKind::Place),
            Sc::District => scope::vars_for(ScopeKind::District),
            Sc::LevyBorder => scope::vars_for(ScopeKind::Town),
        };
        match self {
            Sc::Town { subject: false } => { v.retain(|x| *x != "subject"); f = scope::TOWN_FUNCS.to_vec(); }
            Sc::PersonSubject => v.push("subject"),
            Sc::Priced => v.push("price"),
            Sc::LevyPerson | Sc::LevyFirm | Sc::FirmAmount => { v.push("amount"); }
            Sc::LevyBorder => { v.retain(|x| *x != "subject"); f = scope::TOWN_FUNCS.to_vec(); v.extend(["amount", "good"]); }
            _ => {}
        }
        if matches!(self, Sc::LevyPerson | Sc::LevyFirm | Sc::LevyBorder) { f.extend(fiscal::LEVY_FUNCS); }
        v.sort_unstable();
        v.dedup();
        (v, f)
    }
    fn name(self) -> &'static str {
        match self {
            Sc::Town { subject: false } => "TOWN scope (the town and the moment only)",
            Sc::Town { subject: true } => "TOWN scope plus subject.<person variable>",
            Sc::Person => "PERSON scope",
            Sc::PersonSubject => "PERSON scope plus subject.<person variable>",
            Sc::Firm => "FIRM scope",
            Sc::Parcel => "PARCEL scope",
            Sc::Act => "ACT scope",
            Sc::Place => "PLACE scope",
            Sc::District => "DISTRICT scope",
            Sc::Priced => "PERSON scope plus price",
            Sc::LevyPerson => "PERSON scope plus amount (the base being taxed) and marginal()/effective()",
            Sc::LevyFirm => "FIRM scope plus amount (the base being taxed) and marginal()/effective()",
            Sc::LevyBorder => "TOWN scope plus amount and good, and marginal()/effective()",
            Sc::FirmAmount => "FIRM scope plus amount (the shortfall)",
        }
    }
}

// ------------------------------------------------------------------ names

/// Edit distance between two names, ignoring case.
fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.to_lowercase().chars().collect();
    let b: Vec<char> = b.to_lowercase().chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// The nearest names to `name` among `cands`, as a phrase: `did you mean "a", "b" or "c"?`.
pub(crate) fn suggest<'a>(name: &str, cands: impl Iterator<Item = &'a str>) -> String {
    let n = name.trim().to_lowercase();
    let mut scored: Vec<(usize, &str)> = cands.filter(|c| !c.is_empty()).map(|c| {
        let cl = c.to_lowercase();
        let d = distance(&n, &cl);
        // A name that contains or is contained by what was written is near whatever the spelling.
        let d = if !n.is_empty() && (cl.contains(&n) || n.contains(&cl)) { d.min(1) } else { d };
        (d, c)
    }).collect();
    scored.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(b.1)));
    scored.dedup_by(|a, b| a.1.eq_ignore_ascii_case(b.1));
    let picks: Vec<String> = scored.iter().take(3).map(|(_, c)| format!("\"{c}\"")).collect();
    match picks.len() {
        0 => "there is nothing of that kind here".to_string(),
        1 => format!("did you mean {}?", picks[0]),
        _ => format!("did you mean {} or {}?", picks[..picks.len() - 1].join(", "), picks[picks.len() - 1]),
    }
}

fn has_name(list: &[String], name: &str) -> bool { list.iter().any(|x| x.eq_ignore_ascii_case(name.trim())) }

fn status_name_ok(name: &str) -> bool {
    let mut ch = name.chars();
    matches!(ch.next(), Some(c) if c.is_ascii_lowercase()) && name.len() <= 32 && ch.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

const HOUSING_WORDS: [&str; 5] = ["owned", "leased", "guest", "nightly", "rough"];
const PLACE_KINDS: [&str; 6] = ["building", "square", "green", "street", "gate", "wilds"];
const COURT_MODES: [&str; 4] = ["summary", "judge", "jury", "bench"];

struct Check<'a> {
    w: &'a World,
    s: &'a Statute,
    errs: Vec<String>,
    /// Where we are: "clauses[2] (levy)".
    at: String,
    /// Names known in the world or defined by this statute.
    statuses: Vec<String>,
    assessments: Vec<String>,
    offices: Vec<String>,
    bodies: Vec<String>,
    districts: Vec<String>,
    /// Offices, bodies, watches, agencies and parties that can be abolished.
    institutions: Vec<String>,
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

    // ---- names of things of this world

    fn good(&mut self, field: &str, name: &str) -> Option<GoodId> {
        let c = &self.w.codex;
        match c.good_named(name) {
            Some(g) => Some(g),
            None => { let s = suggest(name, c.goods.iter().map(|g| g.name.as_str())); self.bad(format!("{field}: \"{name}\" is not a good of this world; {s}")); None }
        }
    }
    fn recipe(&mut self, field: &str, name: &str) {
        let c = &self.w.codex;
        if c.recipe_named(name).is_none() { let s = suggest(name, c.recipes.iter().map(|g| g.name.as_str())); self.bad(format!("{field}: \"{name}\" is not a way of making anything here (a recipe); {s}")); }
    }
    fn practice(&mut self, field: &str, name: &str) {
        let c = &self.w.codex;
        if c.practice_named(name).is_none() { let s = suggest(name, c.practices.iter().map(|g| g.name.as_str())); self.bad(format!("{field}: \"{name}\" is not a practice of this world; {s}")); }
    }
    fn craft(&mut self, field: &str, name: &str) {
        let c = &self.w.codex;
        if c.skill_named(name).is_none() { let s = suggest(name, c.skills.iter().flat_map(|g| [g.name.as_str(), g.role.as_str()])); self.bad(format!("{field}: \"{name}\" is not a craft (or one who follows it) here; {s}")); }
    }
    fn role(&mut self, field: &str, name: &str) {
        let c = &self.w.codex;
        if name.eq_ignore_ascii_case("none") || c.skills.iter().any(|s| s.role.eq_ignore_ascii_case(name.trim()) || s.name.eq_ignore_ascii_case(name.trim())) { return; }
        let s = suggest(name, c.skills.iter().map(|g| g.role.as_str()));
        self.bad(format!("{field}: \"{name}\" is not what anyone here is called by their work (`job` is a role such as those the manual lists, or \"none\"); {s}"));
    }
    fn building_or_class(&mut self, field: &str, name: &str) {
        let c = &self.w.codex;
        if name.eq_ignore_ascii_case("none") || c.building_named(name).is_some() || BuildingClass::from_name(name).is_some() { return; }
        let s = suggest(name, c.buildings.iter().map(|b| b.name.as_str()).chain(ALL_BUILDING_CLASSES.iter().map(|k| k.name())));
        self.bad(format!("{field}: \"{name}\" is neither a building type nor a class of building here; {s}"));
    }
    fn building_type(&mut self, field: &str, name: &str) {
        let c = &self.w.codex;
        if name.eq_ignore_ascii_case("none") || c.building_named(name).is_some() { return; }
        let s = suggest(name, c.buildings.iter().map(|b| b.name.as_str()));
        let hint = if BuildingClass::from_name(name).is_some() { " (that is a class of building; compare it with building_class instead)" } else { "" };
        self.bad(format!("{field}: \"{name}\" is not a building type of this world{hint}; {s}"));
    }
    fn class(&mut self, field: &str, name: &str) {
        if name.eq_ignore_ascii_case("none") || BuildingClass::from_name(name).is_some() { return; }
        let s = suggest(name, ALL_BUILDING_CLASSES.iter().map(|k| k.name()));
        let hint = if self.w.codex.building_named(name).is_some() { " (that is a building type; compare it with building instead)" } else { "" };
        self.bad(format!("{field}: \"{name}\" is not a class of building{hint}; {s}"));
    }
    fn district(&mut self, field: &str, name: &str) {
        if has_name(&self.districts, name) { return; }
        let s = suggest(name, self.districts.iter().map(|d| d.as_str()));
        self.bad(format!("{field}: there is no district called \"{name}\"; {s}"));
    }
    fn office(&mut self, field: &str, name: &str) {
        if name.trim().is_empty() { self.bad(format!("{field} is empty; name an office")); return; }
        if has_name(&self.offices, name) { return; }
        let hint = if has_name(&self.bodies, name) { " (that is a body, not an office)" } else { "" };
        let s = suggest(name, self.offices.iter().map(|d| d.as_str()));
        self.bad(format!("{field}: there is no office called \"{name}\"{hint}; {s} Create it with an office clause in this statute or use an existing one"));
    }
    fn body(&mut self, field: &str, name: &str) {
        if name.trim().is_empty() { self.bad(format!("{field} is empty; name a body")); return; }
        if has_name(&self.bodies, name) { return; }
        let hint = if has_name(&self.offices, name) { " (that is an office, not a body)" } else { "" };
        let s = suggest(name, self.bodies.iter().map(|d| d.as_str()));
        self.bad(format!("{field}: there is no body called \"{name}\"{hint}; {s} Create it with a body clause in this statute or use an existing one"));
    }
    fn office_or_body(&mut self, field: &str, name: &str) {
        if name.trim().is_empty() { self.bad(format!("{field} is empty; name an office or a body")); return; }
        if has_name(&self.offices, name) || has_name(&self.bodies, name) { return; }
        let s = suggest(name, self.offices.iter().chain(self.bodies.iter()).map(|d| d.as_str()));
        self.bad(format!("{field}: there is no office or body called \"{name}\"; {s}"));
    }
    fn jurisdiction(&mut self, field: &str, name: &str) {
        if name.trim().is_empty() || self.w.polity.jur_by_name(name).is_some() || has_name(&self.districts, name) { return; }
        let mut all: Vec<&str> = self.w.polity.jurisdictions.iter().filter(|j| !j.dissolved).map(|j| j.name.as_str()).collect();
        all.extend(self.districts.iter().map(|d| d.as_str()));
        let s = suggest(name, all.into_iter());
        self.bad(format!("{field}: there is no jurisdiction called \"{name}\" (\"\" is the whole town); {s}"));
    }
    fn place_spec(&mut self, field: &str, spec: &str) {
        let p = PlaceSpec::parse(self.w, spec);
        if !p.exists(self.w) {
            let w = self.w;
            let s = suggest(spec, PLACE_KINDS.iter().copied().chain(w.codex.buildings.iter().map(|b| b.name.as_str())).chain(w.places.iter().map(|p| p.name.as_str())));
            self.bad(format!("{field}: \"{spec}\" is not a kind of place, a building type, a class of building or the name of a place here; {s}"));
        }
    }

    // ---- expressions

    /// An expression: it must parse, use only the variables its place allows, and name only things that exist.
    fn expr(&mut self, field: &str, src: &str, sc: Sc, required: bool) {
        if src.trim().is_empty() {
            if required { self.bad(format!("{field} is empty; write an expression (use \"true\" for everyone / always)")); }
            return;
        }
        let (vars, funcs) = sc.vars();
        if let Err(e) = expr::check(src, &vars, &funcs) {
            let mut hint = format!("; {field} is read in {}", sc.name());
            if let Some(rest) = e.strip_prefix("unknown variable(s) ") {
                let names: Vec<&str> = rest.split(" in \"").next().unwrap_or("").split(", ").collect();
                if names.iter().any(|n| ALL_PREFS.iter().any(|p| p.name() == *n)) { hint.push_str(". The law cannot see what people want: preferences are not on record. Use a proxy that is (age, wealth, job, convictions, a status), or an assessment's score(\"name\")"); }
                else if sc != Sc::Act && names.iter().any(|n| scope::ACT_VARS.contains(n)) { hint.push_str(". Variables about the act (good, price, place, hours_today...) exist only in a conduct clause's `when` and a levy's `what`"); }
                else if names.iter().any(|n| *n == "amount") { hint.push_str(". `amount` exists only in a levy's rate and who (the base being taxed)"); }
                else {
                    let near = suggest(names.first().copied().unwrap_or(""), vars.iter().copied());
                    hint.push_str(&format!("; {near}"));
                }
            }
            self.bad(format!("{field}: {e}{hint}"));
            return;
        }
        let Ok(ast) = expr::parse(src) else { return };
        let mut found: Vec<(String, String)> = Vec::new();
        literals(&ast, &mut found);
        for (what, arg) in found {
            let f = format!("{field}: {what}(\"{arg}\")");
            match what.as_str() {
                "has" => if !has_name(&self.statuses, &arg) {
                    let known = if self.statuses.is_empty() { "none yet".to_string() } else { suggest(&arg, self.statuses.iter().map(|x| x.as_str())) };
                    self.bad(format!("{f} names a status that does not exist ({known}); define it with a status clause in this statute"));
                },
                "holds" => self.office(&f, &arg),
                "member" | "party_seats_share" | "seats_in" => self.body(&f, &arg),
                "score" | "tested" => if !has_name(&self.assessments, &arg) {
                    let known = if self.assessments.is_empty() { "none yet".to_string() } else { suggest(&arg, self.assessments.iter().map(|x| x.as_str())) };
                    self.bad(format!("{f} names an assessment that does not exist ({known}); establish it with an assessment clause first"));
                },
                "skill" | "works_as" | "engages" | "var:skill" => { self.craft(&f, &arg); }
                "price" | "makes" | "sells" | "stock" | "share_of_market" | "var:good" => { self.good(&f, &arg); }
                "runs" | "var:recipe" => self.recipe(&f, &arg),
                "var:practice" => self.practice(&f, &arg),
                "var:job" => self.role(&f, &arg),
                "capability" => if Capability::from_name(&arg).is_none() { let s = suggest(&arg, ALL_CAPABILITIES.iter().map(|c| c.name())); self.bad(format!("{f} is not a capability; {s}")); },
                "known" => if self.w.codex.tech_named(&arg).is_none() { let s = suggest(&arg, self.w.codex.techs.iter().map(|t| t.name.as_str())); self.bad(format!("{f} is not a discovery of this world; {s}")); },
                "resource" => if self.w.codex.resource_named(&arg).is_none() { let s = suggest(&arg, self.w.codex.resources.iter().map(|t| t.name.as_str())); self.bad(format!("{f} is not a resource of this world; {s}")); },
                "near" | "var:building" | "var:type" | "var:place_type" => if what == "near" { self.building_or_class(&f, &arg) } else { self.building_type(&f, &arg) },
                "var:building_class" | "var:place_class" | "var:class" => self.class(&f, &arg),
                "var:district" | "var:place_district" | "var:ward" | "var:place_ward" => self.district(&f, &arg),
                "var:housing" => if !HOUSING_WORDS.contains(&arg.to_lowercase().as_str()) { self.bad(format!("{f}: housing is one of {}", HOUSING_WORDS.join(", "))); },
                "var:season" => if self.w.codex.season_named(&arg).is_none() { let s = suggest(&arg, self.w.codex.seasons.iter().map(|x| x.name.as_str())); self.bad(format!("{f} is not a season here; {s}")); },
                "var:weekday_name" => if !self.w.codex.culture.weekdays.iter().any(|d| d.eq_ignore_ascii_case(&arg)) { let s = suggest(&arg, self.w.codex.culture.weekdays.iter().map(|x| x.as_str())); self.bad(format!("{f} is not a day of the week here; {s}")); },
                "var:good_class" => if !["raw", "material", "consumable", "durable", "tool", "service"].contains(&arg.to_lowercase().as_str()) { self.bad(format!("{f}: good_class is one of raw, material, consumable, durable, tool, service")); },
                "var:place" | "var:kind_of_place" => if !PLACE_KINDS.contains(&arg.to_lowercase().as_str()) { self.bad(format!("{f}: place is the kind of place, one of {} (compare place_type with a building type, or place_name with a place's name)", PLACE_KINDS.join(", "))); },
                "var:action" => if Action::from_name(&arg).is_none() { let s = suggest(&arg, ALL_ACTIONS.iter().map(|a| a.name())); self.bad(format!("{f} is not an action; {s}")); },
                _ => {}
            }
        }
    }

    /// A constant expression must fall in a range (others are checked when evaluated).
    fn const_range(&mut self, field: &str, src: &str, lo: f32, hi: f32, hint: &str) {
        if let Some(v) = constant(src) { if v < lo || v > hi { self.bad(format!("{field} is {v}, outside {lo}..{hi}{hint}")); } }
    }

    fn sanction(&mut self, field: &str, s: &Sanction, sc: Sc) {
        self.expr(&format!("{field}.fine"), &s.fine, sc, false);
        self.const_range(&format!("{field}.fine"), &s.fine, 0.0, 100_000.0, " coins");
        self.range(&format!("{field}.jail_days"), s.jail_days, 0.0, 10.0 * DAYS_PER_YEAR as f32, &format!(" (a year is {DAYS_PER_YEAR} days)"));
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
        let sc = if subject { Sc::PersonSubject } else { Sc::Person };
        self.expr(&format!("{field}.filter"), &sel.filter, sc, false);
        if matches!(sel.pick, Pick::Top | Pick::Bottom) { self.expr(&format!("{field}.by"), &sel.by, sc, true); }
        if sel.pick != Pick::All && (sel.n == 0 || sel.n > 500) { self.bad(format!("{field}.n must be between 1 and 500 (got {})", sel.n)); }
    }

    fn purse(&mut self, field: &str, p: &Purse, subject: bool) {
        match p {
            Purse::Treasury => {}
            Purse::Subject => { if !subject { self.bad(format!("{field} is \"subject\", but a rule on a schedule has no subject; use an event trigger or {{\"party\":\"people\", ...}}")); } }
            Purse::People(sel) => self.selector(field, sel, subject),
            Purse::Holder { office } => self.office(&format!("{field}.office"), office),
        }
    }

    fn recipient(&mut self, field: &str, r: &Recipient, subject: bool) {
        match r {
            Recipient::Person { id } => { if !self.w.persons.get(id.ix()).is_some_and(|p| p.present) { self.bad(format!("{field}.id {} is not a person living in the town", id.0)); } }
            Recipient::People(sel) => self.selector(field, sel, subject),
            Recipient::State | Recipient::Occupants | Recipient::Auction | Recipient::Landless => {}
        }
    }

    fn method(&mut self, field: &str, m: &VoteMethod, seats: u32, may_list: bool) {
        if let VoteMethod::Proportional { threshold, .. } = m {
            if !may_list { self.bad(format!("{field}: list voting (proportional) fills several seats and cannot fill a single office; use plurality, runoff, ranked, approval or borda")); }
            else if seats < 2 { self.bad(format!("{field}: list voting needs at least two seats to share out")); }
            self.range(&format!("{field}.threshold"), *threshold, 0.0, 0.5, " (a share of the list vote)");
        }
    }

    fn selection(&mut self, field: &str, sel: &Selection, own: &str, seats: u32, may_list: bool) {
        match sel {
            Selection::Election { method, franchise, weight, candidacy } => {
                self.method(&format!("{field}.method"), method, seats, may_list);
                self.expr(&format!("{field}.franchise"), franchise, Sc::Person, true);
                self.expr(&format!("{field}.weight"), weight, Sc::Person, true);
                self.const_range(&format!("{field}.weight"), weight, 0.0, 1_000_000.0, "");
                self.expr(&format!("{field}.candidacy"), candidacy, Sc::Person, true);
            }
            Selection::Lottery { pool } => self.expr(&format!("{field}.pool"), pool, Sc::Person, true),
            Selection::Appointment { appointer, consent } => {
                if appointer.trim().eq_ignore_ascii_case(own.trim()) { self.bad(format!("{field}.appointer cannot be \"{own}\" itself; use by \"cooptation\" if it should choose its own successors")); }
                else { self.office_or_body(&format!("{field}.appointer"), appointer); }
                if let Some((body, share)) = consent {
                    self.body(&format!("{field}.consent"), body);
                    if !(*share > 0.0 && *share < 1.0) { self.bad(format!("{field}.consent share must be more than 0 and less than 1 (got {share})")); }
                }
            }
            Selection::Merit { score } => self.expr(&format!("{field}.score"), score, Sc::Person, true),
            Selection::Indirect { college } => match college {
                College::Body { name } => self.body(&format!("{field}.college.name"), name),
                College::Districts { under, electors, method, .. } => {
                    self.jurisdiction(&format!("{field}.college.under"), under);
                    self.expr(&format!("{field}.college.electors"), electors, Sc::District, true);
                    self.method(&format!("{field}.college.method"), method, 1, false);
                    let parent = if under.trim().is_empty() { Some(resolve_jur(self.w, self.s)) } else { self.w.polity.jur_by_name(under) };
                    if parent.is_some_and(|p| self.w.polity.children(p).is_empty()) { self.bad(format!("{field}.college: {} has no districts to return electors", super::ctx::jur_name(self.w, parent.unwrap_or_default()))); }
                }
            },
            Selection::Investiture { body, attempts, posts, .. } => {
                if may_list { self.bad(format!("{field}: investiture fills an office (a prime minister, a chancellor), not the seats of a body")); }
                self.body(&format!("{field}.body"), body);
                if *attempts == 0 || *attempts > 10 { self.bad(format!("{field}.attempts must be between 1 and 10 (got {attempts}): how many formateurs may try before the fallback")); }
                for p in posts {
                    if p.trim().eq_ignore_ascii_case(own.trim()) { self.bad(format!("{field}.posts names \"{own}\" itself; list the other offices the coalition shares out")); }
                    else { self.office(&format!("{field}.posts"), p); }
                }
            }
            Selection::Fixed | Selection::Heredity | Selection::Cooptation | Selection::Auction | Selection::Force => {}
        }
    }

    fn steps(&mut self, field: &str, steps: &[Step]) {
        for (i, st) in steps.iter().enumerate() {
            let f = format!("{field}[{i}]");
            match st {
                Step::Assent { office } => self.office(&format!("{f}.office"), office),
                Step::Body { name, threshold } => {
                    self.body(&format!("{f}.name"), name);
                    if !(*threshold >= 0.0 && *threshold < 1.0) { self.bad(format!("{f}.threshold must be at least 0 and less than 1: it passes with MORE than this share of votes cast (got {threshold})")); }
                }
                Step::Referendum { franchise, weight, threshold, turnout } => {
                    self.expr(&format!("{f}.franchise"), franchise, Sc::Person, true);
                    self.expr(&format!("{f}.weight"), weight, Sc::Person, true);
                    if !(*threshold >= 0.0 && *threshold < 1.0) { self.bad(format!("{f}.threshold must be at least 0 and less than 1: it passes with MORE than this share of votes cast (got {threshold})")); }
                    self.range(&format!("{f}.turnout"), *turnout, 0.0, 1.0, "");
                }
                Step::Chamber { name, threshold, blocs, overrides } => {
                    self.body(&format!("{f}.name"), name);
                    if !(*threshold >= 0.0 && *threshold < 1.0) { self.bad(format!("{f}.threshold must be at least 0 and less than 1: it passes with MORE than this share of votes cast (got {threshold})")); }
                    for (j, e) in blocs.iter().enumerate() { self.expr(&format!("{f}.blocs[{j}]"), e, Sc::Person, true); }
                    for (b, share) in overrides {
                        self.body(&format!("{f}.overrides"), b);
                        if !(*share > 0.0 && *share < 1.0) { self.bad(format!("{f}.overrides: the share {b} needs to overrule must be more than 0 and less than 1 (got {share})")); }
                    }
                }
                Step::Districts { under, share, by } => {
                    self.jurisdiction(&format!("{f}.under"), under);
                    if !(*share > 0.0 && *share <= 1.0) { self.bad(format!("{f}.share is the share of districts that must say yes: more than 0, at most 1 (got {share})")); }
                    // Each district's own body is looked for when the question is put: it need not exist yet.
                    if let Ratify::Body { name } = by { if name.trim().is_empty() { self.bad(format!("{f}.by.name is empty; name the body each district answers by")); } }
                }
            }
        }
    }

    fn proposers(&mut self, field: &str, list: &[Proposer]) {
        for (i, pr) in list.iter().enumerate() {
            let f = format!("{field}[{i}]");
            match pr {
                Proposer::Office { name } => self.office(&format!("{f}.name"), name),
                Proposer::Body { name } => self.body(&format!("{f}.name"), name),
                Proposer::Initiative { franchise, signatures } => {
                    self.expr(&format!("{f}.franchise"), franchise, Sc::Person, true);
                    if !(*signatures > 0.0 && *signatures <= 1.0) { self.bad(format!("{f}.signatures is the share of the franchise who must sign: more than 0, at most 1 (got {signatures})")); }
                }
            }
        }
    }

    fn matter(&mut self, field: &str, m: &Matter) {
        let k = m.clause.trim().to_lowercase();
        if k != "any" && !CLAUSE_KINDS.contains(&k.as_str()) { let s = suggest(&k, CLAUSE_KINDS.iter().copied().chain(std::iter::once("any"))); self.bad(format!("{field}.clause \"{}\" is not a kind of clause; {s}", m.clause)); return; }
        let about = m.about.trim();
        if about.is_empty() { return; }
        match k.as_str() {
            "conduct" => if Action::from_name(about).is_none() { let s = suggest(about, ALL_ACTIONS.iter().map(|a| a.name())); self.bad(format!("{field}.about \"{about}\" is not an action; {s}")); },
            "levy" => if !ALL_LEVY_BASES.iter().any(|b| b.name().eq_ignore_ascii_case(about)) && self.w.codex.good_named(about).is_none() { let s = suggest(about, ALL_LEVY_BASES.iter().map(|b| b.name())); self.bad(format!("{field}.about \"{about}\" is not a levy base (or a good); {s}")); },
            "price" | "subsidy" => if resolve_priced(&self.w.codex, about, "").is_none() { let s = suggest(about, self.w.codex.goods.iter().map(|g| g.name.as_str()).chain(["wage", "rent", "interest"])); self.bad(format!("{field}.about \"{about}\" is not a good or one of wage, rent, interest; {s}")); },
            "plan" => { self.good(&format!("{field}.about"), about); }
            _ => self.bad(format!("{field}.about narrows only conduct (an action), levy (a base), price, subsidy and plan (a good) matters")),
        }
    }

    fn priced(&mut self, field: &str, target: &str, skill: &str) {
        if resolve_priced(&self.w.codex, target, skill).is_some() {
            if !skill.trim().is_empty() && !matches!(target.trim().to_lowercase().as_str(), "wage" | "wages") { self.bad(format!("{field}: skill is only for a wage target; remove it")); }
            return;
        }
        if matches!(target.trim().to_lowercase().as_str(), "wage" | "wages") { self.craft(&format!("{field}.skill"), skill); return; }
        let s = suggest(target, self.w.codex.goods.iter().map(|g| g.name.as_str()).chain(["wage", "rent", "interest"]));
        self.bad(format!("{field}: target \"{target}\" is not a good of this world nor one of wage, rent, interest; {s}"));
    }

    // ---- clauses

    fn conduct(&mut self, c: &Conduct) {
        let a = c.action;
        if c.mode == Mode::Require && !a.may_be_required() {
            self.bad(format!("mode \"require\" cannot be used with action \"{}\": only attend_school, hold_job, public_labor, attend, vote, inform and practise (a named practice) can be required. To compel something else, forbid its opposite or use an event rule", a.name()));
        }
        if c.mode == Mode::Forbid && a.is_duty() {
            let instead = match a {
                Action::AttendSchool => "forbid \"visit\" with a condition on place_type",
                Action::HoldJob => "forbid \"work\" (or \"employ\" with worker.* conditions)",
                Action::Attend => "forbid \"visit\" with a condition on place",
                Action::Vote => "narrow the franchise of the election or referendum",
                Action::PublicLabor => "repeal the rule that requires it",
                _ => "there is no way to forbid it; put it in unmodeled",
            };
            self.bad(format!("action \"{}\" can only be required (mode \"require\"), not forbidden; to keep people from it, {instead}", a.name()));
        }
        if c.mode == Mode::Require && a == Action::Practise && super::conduct::practice_of(self.w, c).is_none() {
            self.bad("a required practise must name its practice in `when` (practice == \"name\")");
        }
        self.expr("who", &c.who, Sc::Person, false);
        self.expr("when", &c.when, Sc::Act, false);
        if a == Action::Attend && c.mode == Mode::Require {
            if c.place.trim().is_empty() { self.bad("place must say where they are to attend: a place's name, a building type, a class of building or a kind of place (\"square\")"); }
            else { self.place_spec("place", &c.place); }
        } else if !c.place.trim().is_empty() {
            self.bad("place is only for a required \"attend\"; to limit a rule to a kind of place put place == \"...\" or place_type == \"...\" in `when`");
        }
        if a == Action::PublicLabor && c.mode == Mode::Require {
            if !(c.hours_per_week > 0.0 && c.hours_per_week <= 60.0) { self.bad(format!("hours_per_week must be more than 0 and at most 60 for public_labor (got {})", c.hours_per_week)); }
        } else if c.hours_per_week != 0.0 {
            self.bad("hours_per_week is only for a required \"public_labor\"; to cap working hours forbid \"work\" when hours_today >= N");
        }
        self.sanction("sanction", &c.sanction, Sc::Act);
    }

    fn levy(&mut self, l: &Levy) {
        let sc = match l.base {
            LevyBase::Sale | LevyBase::Payroll | LevyBase::Nuisance | LevyBase::FirmProfit => Sc::LevyFirm,
            LevyBase::Import | LevyBase::Export => Sc::LevyBorder,
            _ => Sc::LevyPerson,
        };
        self.expr("rate", &l.rate, sc, true);
        self.expr("who", &l.who, sc, false);
        match l.base {
            LevyBase::Head => self.const_range("rate", &l.rate, 0.0, 1000.0, "; for a head tax the rate is coins per person per week"),
            LevyBase::Toll => self.const_range("rate", &l.rate, 0.0, 1000.0, "; for a toll the rate is coins each time someone enters"),
            LevyBase::Vacancy => self.const_range("rate", &l.rate, 0.0, 1000.0, "; for a vacancy charge the rate is coins per empty dwelling per week"),
            LevyBase::Nuisance => self.const_range("rate", &l.rate, 0.0, 1000.0, "; for a nuisance charge the rate is coins per unit of nuisance"),
            LevyBase::Import => self.const_range("rate", &l.rate, 0.0, 5.0, "; the rate is a fraction of the value (0.5 = 50%)"),
            _ => self.const_range("rate", &l.rate, 0.0, 1.0, "; the rate is a fraction of the base: write 0.15 (or 15%) for fifteen per cent"),
        }
        let border = matches!(l.base, LevyBase::Import | LevyBase::Export);
        if !l.good.trim().is_empty() {
            if border || l.base == LevyBase::Sale { self.good("good", &l.good); } else { self.bad("good only applies to sale, import and export levies; remove it"); }
        }
        if !is_everyone(&l.what) {
            if border || matches!(l.base, LevyBase::Sale | LevyBase::Toll) { self.expr("what", &l.what, Sc::Act, false); } else { self.bad("what only applies to sale, import, export and toll levies; put conditions on the taxpayer in `who`"); }
        }
        if l.base == LevyBase::Toll {
            if l.place.trim().is_empty() { self.bad("a toll needs a place: a place's name, a building type, a class of building or a kind of place (\"gate\")"); } else { self.place_spec("place", &l.place); }
        } else if !l.place.trim().is_empty() { self.bad("place only applies to a toll; remove it"); }
        self.range("evasion_fine_multiple", l.evasion_fine_multiple, 0.0, 20.0, "");
        self.range("evasion_jail_days", l.evasion_jail_days, 0.0, 60.0, "");
    }

    fn status(&mut self, r: &StatusRule) {
        if !status_name_ok(&r.name) { self.bad(format!("name \"{}\" is not valid: use a short snake_case name (lower-case letters, digits, underscores; at most 32 characters) such as \"licensed_trader\"", r.name)); }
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
                let days = &self.w.codex.culture.weekdays;
                if *weekday > 6 { self.bad(format!("trigger.weekday must be 0..6 ({}); got {weekday}", days.iter().enumerate().map(|(i, d)| format!("{i} = {d}")).collect::<Vec<_>>().join(", "))); }
                if !(*hour >= 0.0 && *hour < 24.0) { self.bad(format!("trigger.hour must be at least 0 and less than 24 (got {hour})")); }
                false
            }
            Trigger::Event { event } => !matches!(event, EventKind::Discovery | EventKind::Calamity),
        };
        self.expr("condition", &e.condition, Sc::Town { subject }, false);
        if e.effects.is_empty() { self.bad("effects is empty; an event rule must do something"); }
        if e.effects.len() > 12 { self.bad("at most 12 effects per event rule"); }
        let person = if subject { Sc::PersonSubject } else { Sc::Person };
        for (i, eff) in e.effects.iter().enumerate() {
            let f = format!("effects[{i}]");
            match eff {
                Effect::Pay { from, to, amount } => {
                    self.purse(&format!("{f}.from"), from, subject);
                    self.purse(&format!("{f}.to"), to, subject);
                    if matches!((from, to), (Purse::Treasury, Purse::Treasury)) { self.bad(format!("{f}: from and to are both the treasury; one side must be people")); }
                    if matches!((from, to), (Purse::Subject, Purse::Subject)) { self.bad(format!("{f}: from and to are both the subject")); }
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
                Effect::MoveProperty { what, select, to, compensation } => {
                    self.expr(&format!("{f}.select"), select, if *what == Holding::Firm { Sc::Firm } else { Sc::Parcel }, true);
                    self.recipient(&format!("{f}.to"), to, subject);
                    self.range(&format!("{f}.compensation"), *compensation, 0.0, 2.0, " (a fraction of the value)");
                }
                Effect::Seat { office, whom } => {
                    self.office(&format!("{f}.office"), office);
                    self.selector(&format!("{f}.whom"), whom, subject);
                }
                Effect::SwapHomes { a, b } => {
                    self.selector(&format!("{f}.a"), a, subject);
                    self.selector(&format!("{f}.b"), b, subject);
                }
                Effect::Give { whom, good, quantity } => {
                    self.selector(&format!("{f}.whom"), whom, subject);
                    if let Some(g) = self.good(&format!("{f}.good"), good) {
                        if self.w.codex.goods[g.ix()].class == crate::codex::GoodClass::Service { self.bad(format!("{f}.good \"{good}\" is a service, which cannot be stocked and handed out; subsidise it instead")); }
                    }
                    self.expr(&format!("{f}.quantity"), quantity, person, true);
                    self.const_range(&format!("{f}.quantity"), quantity, 0.0, 10_000.0, " units");
                }
            }
        }
    }

    fn body_def(&mut self, b: &BodyDef) {
        self.name("name", &b.name);
        if self.w.polity.offices.iter().any(|o| !o.abolished && o.def.name.eq_ignore_ascii_case(b.name.trim())) { self.bad(format!("name \"{}\" is already the name of an office; choose another", b.name)); }
        let total = b.total_seats();
        if total == 0 || total > 200 { self.bad(format!("a body needs between 1 and 200 seats in all (got {total}); give `seats`, or `groups` with seats")); }
        if b.term_days > 100 * DAYS_PER_YEAR { self.bad(format!("term_days must be at most {} (0 = for life; a year is {DAYS_PER_YEAR} days)", 100 * DAYS_PER_YEAR)); }
        self.range("salary", b.salary, 0.0, 1000.0, " coins a day per member");
        self.expr("eligibility", &b.eligibility, Sc::Person, true);
        if b.groups.is_empty() {
            self.selection("selection", &b.selection, &b.name, b.seats, true);
            if b.by_district && self.w.polity.children(resolve_jur(self.w, self.s)).is_empty() { self.bad("by_district: this jurisdiction has no districts to return members"); }
        }
        let mut list_groups = 0;
        for (i, g) in b.groups.iter().enumerate() {
            let f = format!("groups[{i}]");
            if g.seats == 0 && !matches!(g.constituency, Constituency::EachDistrict { .. }) { self.bad(format!("{f}.seats must be at least 1")); }
            self.selection(&format!("{f}.selection"), &g.selection, &b.name, g.seats.max(2), true);
            self.expr(&format!("{f}.roll"), &g.roll, Sc::Person, false);
            let list = matches!(&g.selection, Selection::Election { method, .. } if method.is_list());
            if list { list_groups += 1; }
            if g.compensatory && !list { self.bad(format!("{f}: a compensatory group tops the body up to its list vote, so its selection must be an election with method proportional")); }
            if g.classes > 10 { self.bad(format!("{f}.classes must be at most 10 (got {})", g.classes)); }
            match &g.constituency {
                Constituency::AtLarge => {}
                Constituency::EachDistrict { under, seats_each } => {
                    self.jurisdiction(&format!("{f}.constituency.under"), under);
                    if *seats_each == 0 || *seats_each > 20 { self.bad(format!("{f}.constituency.seats_each must be between 1 and 20")); }
                }
                Constituency::Named { districts } => { for d in districts { self.district(&format!("{f}.constituency.districts"), d); } }
                Constituency::Apportioned { under, by, .. } => {
                    self.jurisdiction(&format!("{f}.constituency.under"), under);
                    if !["people", "adults", "land"].contains(&by.trim().to_lowercase().as_str()) { self.expr(&format!("{f}.constituency.by"), by, Sc::Person, true); }
                }
            }
        }
        if b.groups.iter().filter(|g| g.compensatory).count() > 1 { self.bad("only one seat group may be compensatory"); }
        let _ = list_groups;
        self.steps("removal", &b.removal);
        self.proposers("removal_by", &b.removal_by);
        if !b.removal.is_empty() && b.removal_by.is_empty() { self.bad("removal has steps but removal_by names nobody who may set it going"); }
    }

    fn office_def(&mut self, o: &OfficeDef) {
        let w = self.w;
        self.name("name", &o.name);
        if w.polity.bodies.iter().any(|b| !b.abolished && b.def.name.eq_ignore_ascii_case(o.name.trim())) { self.bad(format!("name \"{}\" is already the name of a body; choose another", o.name)); }
        self.selection("selection", &o.selection, &o.name, 1, false);
        if o.term_days > 100 * DAYS_PER_YEAR { self.bad(format!("term_days must be at most {} (0 = for life; a year is {DAYS_PER_YEAR} days)", 100 * DAYS_PER_YEAR)); }
        self.range("salary", o.salary, 0.0, 1000.0, " coins a day");
        self.expr("eligibility", &o.eligibility, Sc::Person, true);
        let h = o.holder.trim();
        if !(h.is_empty() || h == "player" || h == "keep") {
            match h.parse::<u32>() {
                Ok(id) if w.persons.get(id as usize).is_some_and(|p| p.present) => {}
                _ => self.bad(format!("holder must be \"player\", \"keep\", \"\" (fill by the selection rule) or the id of a person living in the town as a string (got \"{h}\")")),
            }
        }
        self.steps("removal", &o.removal);
        self.proposers("removal_by", &o.removal_by);
        if !o.removal.is_empty() && o.removal_by.is_empty() { self.bad("removal has steps but removal_by names nobody who may set it going"); }
        for b in &o.may_dissolve { self.body("may_dissolve", b); }
        for (i, m) in o.decree_matters.iter().enumerate() { self.matter(&format!("decree_matters[{i}]"), m); }
        let regent = o.regent.trim();
        if !regent.is_empty() {
            if o.selection != Selection::Heredity { self.bad("regent applies only to a hereditary office (selection by heredity); remove it or make the office hereditary"); }
            if !regent.eq_ignore_ascii_case("kin") { self.office("regent", regent); }
        }
        if !o.serves_with.trim().is_empty() { self.body("serves_with", &o.serves_with); }
        if !o.decree_matters.is_empty() && !o.powers.contains(&Power::Decree) { self.bad("decree_matters confines a decree power the office does not have; add \"decree\" to powers or remove it"); }
    }

    fn agency(&mut self, a: &AgencyDef) {
        self.name("name", &a.name);
        if a.staff > 200 { self.bad(format!("staff must be at most 200 (got {})", a.staff)); }
        self.range("budget", a.budget, 0.0, 100_000.0, " coins a day");
        self.range("wage", a.wage, 0.0, 1000.0, " coins an hour (0 = the going wage)");
        if !a.head.trim().is_empty() { self.office("head", &a.head); }
        self.expr("eligibility", &a.eligibility, Sc::Person, true);
        if a.tasks.is_empty() { self.bad("tasks is empty; an agency must be charged with something"); }
        let w = self.w;
        for (i, t) in a.tasks.iter().enumerate() {
            let f = format!("tasks[{i}]");
            match t {
                Task::Upkeep { works } => { for x in works { self.building_type(&format!("{f}.works"), x); } }
                Task::Operate { recipes, pricing } => {
                    if recipes.is_empty() { self.bad(format!("{f}.recipes is empty; name the recipes it runs")); }
                    for r in recipes { self.recipe(&format!("{f}.recipes"), r); }
                    if let Pricing::Set { price } = pricing { self.expr(&format!("{f}.pricing.price"), price, Sc::Person, true); }
                }
                Task::Build { building, count, where_ } => {
                    if !building.trim().is_empty() { self.building_type(&format!("{f}.building"), building); }
                    if *count == 0 || *count > 100 { self.bad(format!("{f}.count must be between 1 and 100")); }
                    self.expr(&format!("{f}.where"), where_, Sc::Parcel, false);
                }
                Task::Stock { good, target, max_price } => {
                    if let Some(g) = self.good(&format!("{f}.good"), good) { if w.codex.goods[g.ix()].class == crate::codex::GoodClass::Service { self.bad(format!("{f}.good \"{good}\" is a service and cannot be stocked")); } }
                    self.range(&format!("{f}.target"), *target, 0.0, 1_000_000.0, " units");
                    self.expr(&format!("{f}.max_price"), max_price, Sc::Town { subject: false }, false);
                }
                Task::Distribute { good, quantity, who } => {
                    self.good(&format!("{f}.good"), good);
                    self.expr(&format!("{f}.quantity"), quantity, Sc::Person, true);
                    self.expr(&format!("{f}.who"), who, Sc::Person, false);
                }
                Task::Policy { mandate, rate_min, rate_max, issue } => {
                    if a.head.trim().is_empty() { self.bad(format!("{f}: monetary policy is decided by the agency's head (its governor); name the office in head")); }
                    if !a.tasks.iter().any(|t| matches!(t, Task::Lend { .. })) { self.bad(format!("{f}: the rate it sets is the rate it lends at; give the agency a lend task too")); }
                    self.range(&format!("{f}.rate_min"), *rate_min, 0.0, 0.05, " a day");
                    self.range(&format!("{f}.rate_max"), *rate_max, 0.0, 0.05, " a day");
                    if rate_max < rate_min { self.bad(format!("{f}.rate_max must be at least rate_min (got {rate_max} < {rate_min})")); }
                    self.range(&format!("{f}.issue"), *issue, 0.0, 100_000.0, " coins a week");
                    match mandate {
                        Mandate::Prices { target } => self.range(&format!("{f}.mandate.target"), *target, -0.5, 1.0, " (a yearly rise of prices: 0.02 = 2%)"),
                        Mandate::Employment { target } => self.range(&format!("{f}.mandate.target"), *target, 0.0, 0.5, " (the share of working-age adults out of work)"),
                        Mandate::Peg { good, price } => {
                            self.good(&format!("{f}.mandate.good"), good);
                            if !(*price > 0.0 && *price <= 1_000_000.0) { self.bad(format!("{f}.mandate.price must be more than 0 (got {price})")); }
                        }
                    }
                }
                Task::Lend { rate, who, limit } => {
                    self.range(&format!("{f}.rate"), *rate, 0.0, 0.2, " a day");
                    self.expr(&format!("{f}.who"), who, Sc::Person, false);
                    self.expr(&format!("{f}.limit"), limit, Sc::Person, false);
                }
                Task::Bank { pays } => self.range(&format!("{f}.pays"), *pays, 0.0, 0.2, " a day"),
                Task::Enforce { fine_share, bounty, quota_per_week, quota_penalty, posts, mandate, .. } => {
                    self.range(&format!("{f}.fine_share"), *fine_share, 0.0, 1.0, "");
                    self.range(&format!("{f}.bounty"), *bounty, 0.0, 1000.0, " coins per conviction");
                    self.range(&format!("{f}.quota_per_week"), *quota_per_week, 0.0, 100.0, "");
                    self.range(&format!("{f}.quota_penalty"), *quota_penalty, 0.0, 1000.0, " coins");
                    self.expr(&format!("{f}.posts"), posts, Sc::Place, true);
                    self.mandate(&format!("{f}.mandate"), mandate);
                }
                Task::Clerk | Task::Inspect => {}
                Task::Research { subject } => self.study(&format!("{f}.subject"), subject),
            }
        }
    }

    fn study(&mut self, field: &str, subject: &str) {
        let c = &self.w.codex;
        if c.field_named(subject).is_none() && c.tech_named(subject).is_none() {
            let s = suggest(subject, c.fields.iter().map(|x| x.name.as_str()).chain(c.techs.iter().map(|t| t.name.as_str())));
            self.bad(format!("{field}: \"{subject}\" is neither a field of study nor a discovery of this world; {s}"));
        }
    }

    fn mandate(&mut self, field: &str, titles: &[String]) {
        for t in titles {
            let known = t.eq_ignore_ascii_case(&self.s.title) || self.w.statutes.iter().any(|s| s.is_active() && s.title.eq_ignore_ascii_case(t));
            if !known { let s = suggest(t, self.w.statutes.iter().filter(|s| s.is_active()).map(|s| s.title.as_str())); self.bad(format!("{field} names \"{t}\", but no statute in force has that title ({s}); use exact titles, or leave it empty for all statutes")); }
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
                self.priced("target", &s.target, &s.skill);
                self.expr("fraction", &s.fraction, Sc::Person, true);
                self.const_range("fraction", &s.fraction, 0.0, 1.0, "; it is the share of the price the treasury pays (1 = free to the buyer)");
                self.expr("who", &s.who, Sc::Person, false);
            }
            Clause::Price(p) => {
                self.priced("target", &p.target, &p.skill);
                if p.min.trim().is_empty() && p.max.trim().is_empty() { self.bad("a price rule needs a min or a max (leave the other as \"\")"); }
                self.expr("min", &p.min, Sc::Priced, false);
                self.expr("max", &p.max, Sc::Priced, false);
                self.const_range("min", &p.min, 0.0, 100_000.0, " coins");
                self.const_range("max", &p.max, 0.0, 100_000.0, " coins");
                if let (Some(lo), Some(hi)) = (constant(&p.min), constant(&p.max)) { if lo > hi { self.bad(format!("min ({lo}) is above max ({hi})")); } }
                self.expr("who", &p.who, Sc::Priced, false);
                self.sanction("sanction", &p.sanction, Sc::Priced);
            }
            Clause::Status(r) => self.status(r),
            Clause::Event(e) => self.event(e),
            Clause::Property(p) => {
                self.expr("select", &p.select, if p.what == Holding::Firm { Sc::Firm } else { Sc::Parcel }, true);
                self.recipient("to", &p.to, false);
                self.range("compensation", p.compensation, 0.0, 2.0, " (a fraction of the value: 0 = seizure, 1 = purchase at full value)");
            }
            Clause::Office(o) => self.office_def(o),
            Clause::Body(b) => self.body_def(b),
            Clause::Procedure(p) => {
                if p.proposers.is_empty() && !p.steps.is_empty() { self.bad("there are steps but no proposers, so no bill could ever be introduced; name who may propose (leave both empty to have no legislature here)"); }
                self.proposers("proposers", &p.proposers);
                self.steps("steps", &p.steps);
                for (i, m) in p.matters.iter().enumerate() { self.matter(&format!("matters[{i}]"), m); }
                if let Some(v) = &p.veto {
                    self.office("veto.office", &v.office);
                    for (b, share) in v.required() {
                        self.body("veto.overrides", &b);
                        if !(share > 0.0 && share < 1.0) { self.bad(format!("veto: the share {b} needs to override must be more than 0 and less than 1 (got {share})")); }
                    }
                }
            }
            Clause::Unit(u) => {
                self.name("name", &u.name);
                if u.staff > 60 { self.bad(format!("staff must be at most 60 (got {})", u.staff)); }
                self.range("wage", u.wage, 0.0, 1000.0, " coins an hour (0 = the going wage)");
                self.range("fine_share", u.fine_share, 0.0, 1.0, "");
                self.range("bounty", u.bounty, 0.0, 1000.0, " coins per conviction");
                self.range("quota_per_week", u.quota_per_week, 0.0, 100.0, "");
                self.range("quota_penalty", u.quota_penalty, 0.0, 1000.0, " coins");
                self.expr("posts", &u.posts, Sc::Place, true);
                self.expr("eligibility", &u.eligibility, Sc::Person, true);
                if !u.commander.trim().is_empty() { self.office("commander", &u.commander); }
                self.mandate("mandate", &u.mandate);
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
                    self.range("wage", *wage, 0.0, 1000.0, " coins an hour (0 = the going wage)");
                }
            },
            Clause::Court(d) => {
                match &d.mode {
                    CourtMode::Summary => {}
                    CourtMode::Judge { office } => {
                        self.office("office", office);
                        let here = self.s.clauses.iter().find_map(|c| match c { Clause::Office(o) if o.name.eq_ignore_ascii_case(office.trim()) => Some(o.powers.contains(&Power::Judge)), _ => None });
                        let standing = w.polity.offices.iter().find(|o| !o.abolished && o.def.name.eq_ignore_ascii_case(office.trim())).map(|o| o.def.powers.contains(&Power::Judge));
                        if here.or(standing) == Some(false) { self.bad(format!("office \"{office}\" does not have the \"judge\" power; add it to the office's powers")); }
                    }
                    CourtMode::Jury { size, pool } => {
                        if *size == 0 || *size > 25 { self.bad(format!("size must be between 1 and 25 (got {size})")); }
                        self.expr("pool", pool, Sc::Person, true);
                    }
                    CourtMode::Bench { body } => self.body("body", body),
                }
                if d.seats > 50 { self.bad("seats must be at most 50 (0 = all the bench)"); }
            }
            Clause::Assessment(a) => {
                if !status_name_ok(&a.name) { self.bad(format!("name \"{}\" must be a short snake_case word (letters, digits, underscores), since it is used as score(\"name\")", a.name)); }
                self.expr("who", &a.who, Sc::Person, false);
                self.range("cost", a.cost, 0.0, 50.0, " coins per examination");
                self.sanction("sanction", &a.sanction, Sc::Person);
            }
            Clause::Clerks { count, wage } => {
                if *count == 0 || *count > 40 { self.bad(format!("count must be between 1 and 40 (got {count})")); }
                self.range("wage", *wage, 0.0, 1000.0, " coins an hour (0 = the going wage)");
            }
            Clause::Abolish { name } => {
                if !has_name(&self.institutions, name) { let s = suggest(name, self.institutions.iter().map(|x| x.as_str())); self.bad(format!("there is no office, body, watch, agency or party called \"{name}\" to abolish; {s}")); }
            }
            Clause::Research { field, per_day } => {
                self.study("field", field);
                if !(*per_day > 0.0 && *per_day <= 10_000.0) { self.bad(format!("per_day must be more than 0 and at most 10000 coins (got {per_day})")); }
            }
            Clause::PublicWorks(p) => {
                if p.jobs == 0 || p.jobs > 100 { self.bad(format!("jobs must be between 1 and 100 (got {})", p.jobs)); }
                self.range("wage", p.wage, 0.0, 1000.0, " coins an hour (0 = the going wage)");
                self.expr("who", &p.who, Sc::Person, true);
            }
            Clause::Mint { amount, .. } => { if !(*amount > 0.0 && *amount <= 1_000_000.0) { self.bad(format!("amount must be more than 0 and at most 1000000 coins (got {amount})")); } }
            Clause::Suspend { statutes, days } => {
                if statutes.is_empty() { self.bad("statutes is empty; list the ids of the statutes to suspend"); }
                if *days > 2800 { self.bad(format!("days must be at most 2800 (0 = while this statute stands; got {days})")); }
                for id in statutes {
                    if self.s.id.0 != 0 && *id == self.s.id { self.bad("a statute cannot suspend itself"); continue; }
                    match w.statute(*id) {
                        Some(t) if t.is_active() || t.status == StatuteStatus::Suspended => {}
                        Some(t) => self.bad(format!("statute {} (\"{}\") is not in force", id.0, t.title)),
                        None => {
                            let live: Vec<String> = w.statutes.iter().filter(|s| s.is_active()).map(|s| format!("{} \"{}\"", s.id.0, s.title)).collect();
                            self.bad(format!("there is no statute with id {}; statutes in force: {}", id.0, if live.is_empty() { "none".to_string() } else { live.join(", ") }));
                        }
                    }
                }
            }
            Clause::Party(p) => {
                self.name("name", &p.name);
                if !p.admits.trim().is_empty() { self.expr("admits", &p.admits, Sc::Person, true); }
                if !p.leader.trim().is_empty() { self.office("leader", &p.leader); }
                if !p.organ.trim().is_empty() { self.body("organ", &p.organ); }
            }
            Clause::Parties(l) => {
                if l.min_members > 10_000 { self.bad(format!("min_members must be at most 10000 (got {})", l.min_members)); }
                if l.min_days > 2800 { self.bad(format!("min_days must be at most 2800 (got {})", l.min_days)); }
                for n in l.ban.iter().chain(l.only.iter()) { if n.trim().is_empty() { self.bad("a party named in ban or only has no name"); } }
                if let Some(n) = l.ban.iter().find(|b| l.only.iter().any(|o| o.eq_ignore_ascii_case(b.trim()))) { self.bad(format!("\"{n}\" is both banned and the only party allowed")); }
                if !l.vet.trim().is_empty() && w.polity.party_by_name(&l.vet).is_none() && !self.s.clauses.iter().any(|c| matches!(c, Clause::Party(p) if p.name.eq_ignore_ascii_case(l.vet.trim()))) {
                    let live: Vec<String> = w.polity.parties.iter().filter(|p| !p.dissolved).map(|p| format!("\"{}\"", p.name)).collect();
                    self.bad(format!("vet names no party: \"{}\" neither exists nor is made by this statute; parties now: {}", l.vet.trim(), if live.is_empty() { "none".to_string() } else { live.join(", ") }));
                }
            }
            Clause::Lapse { days } => { if *days == 0 || *days > 2800 { self.bad(format!("days must be between 1 and 2800: the days after enactment that it lapses (got {days})")); } }
            Clause::Repeal { statutes } => {
                if statutes.is_empty() { self.bad("statutes is empty; list the ids of the statutes to strike"); }
                for id in statutes {
                    if self.s.id.0 != 0 && *id == self.s.id { self.bad("a statute cannot repeal itself"); continue; }
                    match w.statute(*id) {
                        Some(t) if t.is_active() || t.status == StatuteStatus::Suspended => {}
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
            Clause::Zone(z) => {
                self.name("name", &z.name);
                self.expr("where", &z.where_, Sc::Parcel, true);
                for n in z.allow.iter().chain(z.forbid.iter()) { self.building_or_class("allow/forbid", n); }
                if let Some(s) = z.max_storeys { if s == 0 || s > 60 { self.bad(format!("max_storeys must be between 1 and 60 (got {s})")); } }
                if let Some(u) = z.max_units { if u == 0 { self.bad("max_units must be at least 1 (leave it out for no limit)"); } }
                if let Some(l) = z.min_lot { if l > 10_000 { self.bad(format!("min_lot is in tiles; {l} is more than any parcel")); } }
                if let Some(n) = z.nuisance_max { self.range("nuisance_max", n, 0.0, 10.0, " (see the nuisance each recipe makes in the glossary)"); }
                if z.allow.is_empty() && z.forbid.is_empty() && z.max_storeys.is_none() && z.max_units.is_none() && z.min_lot.is_none() && z.nuisance_max.is_none() { self.bad("the zone sets no rule: give allow, forbid, max_storeys, max_units, min_lot or nuisance_max"); }
            }
            Clause::Districts(d) => {
                self.jurisdiction("under", &d.under);
                let here = resolve_jur(w, self.s);
                if let Some(u) = if d.under.trim().is_empty() { Some(here) } else { w.polity.jur_by_name(&d.under) } {
                    if !super::ctx::within(w, u, here) { self.bad(format!("under: {} may redraw only the districts at or beneath it", super::ctx::jur_name(w, here))); }
                }
                match &d.scheme {
                    Scheme::Assign { rules } => {
                        if rules.is_empty() { self.bad("scheme.rules is empty; give [parcel expression, district name] pairs"); }
                        for (i, (e, name)) in rules.iter().enumerate() {
                            self.expr(&format!("scheme.rules[{i}][0]"), e, Sc::Parcel, true);
                            if name.trim().is_empty() { self.bad(format!("scheme.rules[{i}][1] is empty; name the district")); }
                            else if name.len() > 30 { self.bad(format!("scheme.rules[{i}][1] is too long (at most 30 characters)")); }
                        }
                    }
                    Scheme::Equal { count, .. } => { if *count == 0 || *count > 64 { self.bad(format!("scheme.count must be between 1 and 64 (got {count})")); } }
                    Scheme::Drawn { count, favour } => {
                        if *count < 2 || *count > 64 { self.bad(format!("scheme.count must be between 2 and 64 (got {count})")); }
                        self.expr("scheme.favour", favour, Sc::Person, true);
                    }
                }
            }
            Clause::Agency(a) => self.agency(a),
            Clause::Plan(p) => {
                self.expr("for", &p.for_, Sc::Firm, true);
                if let Some(g) = self.good("good", &p.good) {
                    if w.codex.recipes.iter().all(|r| !r.outputs.iter().any(|(o, _)| *o == g)) { self.bad(format!("good: nothing in this world makes \"{}\", so no firm could meet the plan", p.good)); }
                }
                self.expr("quota", &p.quota, Sc::Firm, true);
                self.const_range("quota", &p.quota, 0.0, 1_000_000.0, " units a week");
                self.expr("price", &p.price, Sc::Firm, false);
                self.sanction("sanction", &p.sanction, Sc::FirmAmount);
            }
            Clause::Competence(c) => {
                let here = resolve_jur(w, self.s);
                if !super::review::grantee_exists(w, &c.of) {
                    let mut all: Vec<String> = w.polity.jurisdictions.iter().filter(|j| !j.dissolved).map(|j| j.name.clone()).collect();
                    all.extend(w.polity.jurisdictions.iter().filter(|j| !j.dissolved && !w.polity.is_leaf(j.id)).map(|j| format!("districts of {}", j.name)));
                    let s = suggest(&c.of, all.iter().map(|x| x.as_str()));
                    self.bad(format!("of: \"{}\" names no jurisdiction (write \"\" for the town, a district's name, or \"districts of <name>\"); {s}", c.of));
                } else if super::review::grantees(w, &c.of).iter().any(|j| !super::ctx::within(w, *j, here)) {
                    self.bad(format!("of: {} may grant competences only to itself and the districts beneath it", super::ctx::jur_name(w, here)));
                }
                if c.matters.is_empty() { self.bad("matters is empty; list the kinds of clause it may legislate on"); }
                for (i, m) in c.matters.iter().enumerate() { self.matter(&format!("matters[{i}]"), m); }
            }
            Clause::Borrow(b) => {
                if !(b.limit > 0.0 && b.limit <= 10_000_000.0) { self.bad(format!("limit must be more than 0 and at most 10000000 coins (got {})", b.limit)); }
                if !(b.rate > 0.0 && b.rate <= 0.05) { self.bad(format!("rate is interest a day on what is owed, more than 0 and at most 0.05 (got {})", b.rate)); }
                if !(b.term_weeks >= 1.0 && b.term_weeks <= 520.0) { self.bad(format!("term_weeks must be from 1 to 520 (got {})", b.term_weeks)); }
                if b.lenders.is_empty() { self.bad("lenders is empty; name who may lend: residents, firms, banks, jurisdictions"); }
                if !(b.amount >= 0.0 && b.amount <= b.limit.max(0.0)) { self.bad(format!("amount must be from 0 to the limit (got {})", b.amount)); }
                if !b.on_shortfall && b.amount <= 0.0 { self.bad("nothing says when it borrows: set on_shortfall, or an amount to raise every period"); }
            }
            Clause::Reserve(r) => {
                self.expr("ratio", &r.ratio, Sc::Firm, true);
                self.const_range("ratio", &r.ratio, 0.0, 1.0, "; the ratio is a share of deposits: write 0.2 (or 20%) for a fifth");
                self.expr("who", &r.who, Sc::Firm, false);
            }
            Clause::Right(r) => {
                self.name("name", &r.name);
                match &r.protects {
                    Protection::Conduct { action, who, when } => {
                        if action.is_duty() { self.bad(format!("protects.action \"{}\" is a duty, not something a statute could forbid", action.name())); }
                        self.expr("protects.who", who, Sc::Person, false);
                        self.expr("protects.when", when, Sc::Act, false);
                    }
                    Protection::Equal { by } => {
                        if by.is_empty() { self.bad("protects.by is empty; name the person variables or statuses no statute may turn on"); }
                        let (vars, _) = Sc::Person.vars();
                        for b in by {
                            if !vars.contains(&b.trim()) && !has_name(&self.statuses, b) {
                                let s = suggest(b, vars.iter().copied().chain(self.statuses.iter().map(|x| x.as_str())));
                                self.bad(format!("protects.by: \"{b}\" is neither a person variable nor a status; {s}"));
                            }
                        }
                    }
                    Protection::Process { court, max_fine } => {
                        if !COURT_MODES.contains(&court.trim().to_lowercase().as_str()) { self.bad(format!("protects.court must be one of {} (got \"{court}\")", COURT_MODES.join(", "))); }
                        if constant(max_fine).is_none() { self.bad("protects.max_fine must be a number of coins"); }
                    }
                    Protection::Property { compensation } => self.range("protects.compensation", *compensation, 0.0, 2.0, " (a fraction of the value)"),
                    Protection::LevyCap { base, max_rate } => {
                        let ok = serde_json::from_value::<LevyBase>(serde_json::Value::String(base.trim().to_lowercase())).is_ok();
                        if !ok { let s = suggest(base, ALL_LEVY_BASES.iter().map(|b| b.name())); self.bad(format!("protects.base \"{base}\" is not a levy base; {s}")); }
                        self.expr("protects.max_rate", max_rate, Sc::LevyPerson, true);
                    }
                    Protection::Franchise { who } => self.expr("protects.who", who, Sc::Person, true),
                }
            }
        }
    }
}

/// String literals a draft compares with names of things, or passes to functions that take names:
/// (what kind - a function's name, or "var:<variable>" - and the literal).
fn literals(ast: &Ast, out: &mut Vec<(String, String)>) {
    match ast {
        Ast::Call(name, args) => {
            if let Some(Ast::Lit(Value::Str(s))) = args.first() { out.push((name.clone(), s.clone())); }
            args.iter().for_each(|a| literals(a, out));
        }
        Ast::Bin(op, l, r) => {
            if matches!(*op, "==" | "!=" | "in") {
                let pair = match (&**l, &**r) { (Ast::Var(p), other) | (other, Ast::Var(p)) => Some((p, other)), _ => None };
                if let Some((p, other)) = pair {
                    let var = p.last().cloned().unwrap_or_default();
                    let mut lits: Vec<String> = Vec::new();
                    match other {
                        Ast::Lit(Value::Str(s)) => lits.push(s.clone()),
                        Ast::List(items) => for x in items { if let Ast::Lit(Value::Str(s)) = x { lits.push(s.clone()); } },
                        _ => {}
                    }
                    // A firm's or a building's `kind` and `type` mean other things in other scopes: only the act's names are checked.
                    let checked = ["good", "practice", "recipe", "skill", "job", "building", "building_class", "place_class", "place_type", "district", "place_district", "ward", "place_ward", "housing", "season", "weekday_name", "good_class", "place", "action"];
                    if checked.contains(&var.as_str()) && !(p.len() > 1 && var == "place") { for s in lits { out.push((format!("var:{var}"), s)); } }
                }
            }
            literals(l, out);
            literals(r, out);
        }
        Ast::List(items) => items.iter().for_each(|a| literals(a, out)),
        Ast::Not(e) | Ast::Neg(e) => literals(e, out),
        Ast::Tern(c, a, b) => { literals(c, out); literals(a, out); literals(b, out); }
        Ast::Lit(_) | Ast::Var(_) => {}
    }
}

/// See `law::validate`.
pub fn validate(w: &World, s: &Statute) -> Vec<String> {
    let add = |list: &mut Vec<String>, name: &str| { let n = name.trim(); if !n.is_empty() && !has_name(list, n) { list.push(n.to_string()); } };
    let mut statuses = w.status_names.clone();
    let mut offices: Vec<String> = w.polity.offices.iter().filter(|o| !o.abolished).map(|o| o.def.name.clone()).collect();
    let mut bodies: Vec<String> = w.polity.bodies.iter().filter(|b| !b.abolished).map(|b| b.def.name.clone()).collect();
    let mut districts: Vec<String> = w.polity.jurisdictions.iter().filter(|j| !j.dissolved && j.parent.is_some()).map(|j| j.name.clone()).collect();
    let mut institutions: Vec<String> = offices.iter().chain(bodies.iter()).cloned().collect();
    institutions.extend(w.polity.squads.iter().filter(|x| !x.disbanded).map(|x| x.def.name.clone()));
    institutions.extend(w.polity.agencies.iter().filter(|x| !x.dissolved).map(|x| x.def.name.clone()));
    institutions.extend(w.polity.parties.iter().filter(|x| !x.dissolved).map(|x| x.name.clone()));
    for c in &s.clauses {
        match c {
            Clause::Status(r) => add(&mut statuses, &r.name),
            Clause::Office(o) => add(&mut offices, &o.name),
            Clause::Body(b) => add(&mut bodies, &b.name),
            Clause::Conduct(c) => add(&mut statuses, &c.sanction.add_status),
            Clause::Price(p) => add(&mut statuses, &p.sanction.add_status),
            Clause::Plan(p) => add(&mut statuses, &p.sanction.add_status),
            Clause::Districts(d) => if let Scheme::Assign { rules } = &d.scheme { for (_, n) in rules { add(&mut districts, n); } },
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
        if let Some(a) = super::enact::agency_of_clause(w, c, resolve_jur(w, s)) { add(&mut institutions, &a.name); }
    }
    for o in offices.iter().chain(bodies.iter()) { add(&mut institutions, o); }
    let n_statuses = statuses.len();
    let mut assessments = w.assessment_names.clone();
    for c in &s.clauses { if let Clause::Assessment(a) = c { add(&mut assessments, &a.name); } }
    let mut ck = Check { w, s, errs: Vec::new(), at: String::new(), statuses, assessments, offices, bodies, districts, institutions };

    if s.title.trim().is_empty() { ck.bad("title is empty; give the statute a short name"); }
    if s.title.len() > 80 { ck.bad("title is too long (at most 80 characters)"); }
    if !s.jurisdiction.trim().is_empty() && w.polity.jur_by_name(&s.jurisdiction).is_none() {
        let names: Vec<&str> = w.polity.jurisdictions.iter().filter(|j| !j.dissolved).map(|j| j.name.as_str()).collect();
        ck.bad(format!("jurisdiction: there is no district called \"{}\"; use \"\" for the whole town, or {}", s.jurisdiction, suggest(&s.jurisdiction, names.into_iter())));
    }
    if s.clauses.is_empty() { ck.bad("clauses is empty; a statute must do something (for a purely symbolic act use a declaration clause, and list what cannot be modelled under unmodeled)"); }
    if s.clauses.len() > MAX_CLAUSES { ck.bad(format!("at most {MAX_CLAUSES} clauses per statute (got {}); split it into several statutes", s.clauses.len())); }
    if n_statuses > 64 { ck.bad(format!("the town can keep at most 64 legal statuses; this statute would bring the number to {n_statuses}")); }
    let mut seen: Vec<String> = Vec::new();
    for c in &s.clauses {
        let key = match c {
            Clause::Status(r) => format!("status {}", r.name.to_ascii_lowercase()),
            Clause::Office(o) => format!("office {}", o.name.trim().to_ascii_lowercase()),
            Clause::Body(b) => format!("body {}", b.name.trim().to_ascii_lowercase()),
            Clause::Unit(u) => format!("unit {}", u.name.trim().to_ascii_lowercase()),
            Clause::Agency(a) => format!("agency {}", a.name.trim().to_ascii_lowercase()),
            Clause::Right(r) => format!("right {}", r.name.trim().to_ascii_lowercase()),
            Clause::Party(p) => format!("party {}", p.name.trim().to_ascii_lowercase()),
            _ => continue,
        };
        if seen.contains(&key) { ck.bad(format!("the {key} is defined twice in this statute; define it once")); }
        seen.push(key);
    }
    for (i, c) in s.clauses.iter().take(MAX_CLAUSES).enumerate() {
        ck.at = format!("clauses[{i}] ({})", c.kind());
        ck.clause(c);
    }
    // What no statute here may do.
    for (o, why) in super::review::offences(w, s) {
        ck.at = format!("clauses[{}] ({})", o.clause_ix, s.clauses.get(o.clause_ix).map(|c| c.kind()).unwrap_or("?"));
        let tail = match &o.ground {
            Ground::Right { .. } => ". It cannot be enacted while that right stands; amend the constitution first, or change the clause",
            Ground::Competence { .. } => ". Enact it at the level that is competent, or amend the constitution's division of competences first",
        };
        ck.bad(format!("{why}{tail}"));
    }
    ck.errs
}
