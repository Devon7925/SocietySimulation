//! What expressions in statutes can see.
//!
//! One scope for each kind of thing a clause can be about, each a superset
//! of the town scope:
//!  * town     - the town and the moment (conditions of event rules), plus `subject.*`;
//!  * person   - "who": a person, their household and their record;
//!  * household - a household as a whole;
//!  * firm     - a firm and its books (levies on firms, plans, seizures of firms);
//!  * parcel   - a piece of land and what stands on it (zones, districts, seizures of land);
//!  * act      - "when": a person doing something somewhere (person scope plus the act, its place, its firm and parcel);
//!  * place    - somewhere people can be (where a watch patrols, where a checkpoint stands);
//!  * district - a district as a whole (how many electors it has).
//!
//! The variables of each are listed as data (`*_VARS`, `*_FUNCS`): validation
//! checks expressions against them (`vars_for`), and the drafter's manual is
//! generated from them. Things of this world appear as their names: `good ==
//! "..."`, `job == "..."`, `price("...")`. Comparison of strings ignores case.
//!
//! Deliberately absent: a person's preferences, genes and taste. The state
//! can only see what is on the record - age, kin, wealth, work, schooling,
//! convictions, legal statuses, party - never what someone privately wants.
//!
//! Cost. A variable is computed when it is read, from the person, their
//! household and what it holds (`Holdings`), never by walking the town. The
//! exceptions say so (the district scope counts households).
use crate::codex::Want;
use crate::expr::{eval_bool, eval_num, Scope, Value};
use crate::polity::Actor;
use crate::statute::{Act, Wish};
use crate::types::*;

pub const TOWN_VARS: [&str; 22] = [
    "hour", "weekday", "weekday_name", "day", "year", "day_of_year", "season", "is_night", "is_restday", "population", "adults", "treasury", "median_wage", "median_wealth",
    "median_income", "median_rent", "cost_of_living", "enforcers", "unemployment", "homeless", "traders_in", "town",
];
/// Callable in every scope: `price("good")` (what a unit lately sold for), `capability("name")` (the town's level), `known("tech")`.
pub const TOWN_FUNCS: [&str; 3] = ["price", "capability", "known"];
pub const PERSON_VARS: [&str; 51] = [
    "id", "name", "surname", "age", "sex", "is_child", "is_adult", "is_elder", "married", "spouse", "children", "household_size", "money", "wealth", "wealth_rank",
    "wealth_percentile", "income", "wage", "employed", "engagements", "hours", "job", "employer_type", "is_owner", "is_landlord", "owns_home", "housing", "homeless",
    "units_owned", "parcels_owned", "deposits", "debt", "education", "health", "convictions", "is_enforcer", "is_official", "immigrant", "district", "ward", "office", "jailed",
    "sterile", "parents_alive", "siblings", "born_day", "in_party", "party", "household", "is_guest", "days_housed",
];
/// `has("status")`, `holds("office")`, `member("body")`, `score("assessment")`, `tested("assessment")`,
/// `skill("craft")` (mastery 0..1), `works_as("craft")`, `party_seats_share("body")` (share of that body's seats held by their party).
pub const PERSON_FUNCS: [&str; 8] = ["has", "holds", "member", "score", "tested", "skill", "works_as", "party_seats_share"];
pub const HOUSEHOLD_VARS: [&str; 16] = ["id", "name", "size", "adults", "children", "money", "wealth", "wealth_rank", "wealth_percentile", "housing", "district", "units_owned", "parcels_owned", "deposits", "debt", "head"];
pub const FIRM_VARS: [&str; 20] = ["id", "name", "kind", "staff", "sites", "lines", "stations", "cash", "profit", "revenue", "payroll", "age_days", "district", "is_bank", "is_agency", "open", "debt", "owner",
    // law: what a bank owes its depositors, and its till over that (1000 when it owes nothing): for reserve requirements.
    "deposits", "reserve"];
/// `makes("good")`, `sells("good")`, `runs("recipe")`, `share_of_market("good")` (0..1 of yesterday's sales), `stock("good")`, `engages("craft")` (how many).
pub const FIRM_FUNCS: [&str; 6] = ["makes", "sells", "runs", "share_of_market", "stock", "engages"];
pub const PARCEL_VARS: [&str; 24] = [
    "id", "x", "y", "width", "depth", "area", "district", "owner_type", "owner", "land_value", "is_vacant", "building", "building_class", "building_value", "storeys", "units",
    "vacant_units", "is_let", "condition", "zone", "height", "distance", "is_public", "firms",
];
/// `resource("name")`: how much of a resource lies in the parcel. `near("class or type", tiles)` (law): how many
/// standing buildings of that class ("dwelling") or type lie within so many tiles of it (default 8), not counting its own.
pub const PARCEL_FUNCS: [&str; 2] = ["resource", "near"];
pub const ACT_VARS: [&str; 30] = [
    "action", "good", "good_class", "vice", "recipe", "practice", "building", "skill", "price", "quantity", "amount", "place", "place_name", "place_type", "place_class", "place_district",
    "place_ward", "place_owner", "place_public", "hours_today", "act_wage", "units_owned", "share_of_market", "property_value", "worker", "subject", "firm", "parcel", "is_rite", "outdoors",
];
pub const PLACE_VARS: [&str; 10] = ["id", "name", "kind", "type", "class", "district", "public", "outdoor", "owner_type", "people"];
pub const DISTRICT_VARS: [&str; 7] = ["name", "people", "adults", "households", "land", "parcels", "treasury"];
/// `seats_in("body")`: seats of that body this district returns, as last apportioned.
pub const DISTRICT_FUNCS: [&str; 1] = ["seats_in"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeKind { Town, Person, Household, Firm, Parcel, Act, Place, District }

/// Every variable and function an expression in a scope of this kind may use: what `expr::check` should be given.
pub fn vars_for(kind: ScopeKind) -> (Vec<&'static str>, Vec<&'static str>) {
    let mut vars: Vec<&'static str> = TOWN_VARS.to_vec();
    let mut funcs: Vec<&'static str> = TOWN_FUNCS.to_vec();
    match kind {
        ScopeKind::Town => { vars.push("subject"); funcs.extend(PERSON_FUNCS); }
        ScopeKind::Person => { vars.extend(PERSON_VARS); vars.push("amount"); funcs.extend(PERSON_FUNCS); }
        ScopeKind::Household => vars.extend(HOUSEHOLD_VARS),
        ScopeKind::Firm => { vars.extend(FIRM_VARS); funcs.extend(FIRM_FUNCS); }
        ScopeKind::Parcel => { vars.extend(PARCEL_VARS); funcs.extend(PARCEL_FUNCS); }
        ScopeKind::Act => { vars.extend(PERSON_VARS); vars.extend(ACT_VARS); funcs.extend(PERSON_FUNCS); }
        ScopeKind::Place => vars.extend(PLACE_VARS),
        ScopeKind::District => { vars.extend(DISTRICT_VARS); funcs.extend(DISTRICT_FUNCS); }
    }
    vars.sort_unstable();
    vars.dedup();
    (vars, funcs)
}

fn arg0(args: &[Value]) -> &str { args.first().map(|v| v.as_str()).unwrap_or("") }

// ------------------------------------------------------------------- town

fn town_var(w: &World, name: &str) -> Option<Value> {
    Some(match name {
        "hour" => w.hour().into(),
        "weekday" => w.weekday().into(),
        "weekday_name" => w.weekday_name().into(),
        "day" => (w.day() + 1).into(),
        "year" => (w.year() + 1).into(),
        "day_of_year" => (w.day_of_year() + 1).into(),
        "season" => w.season_def().map(|s| Value::from(s.name.as_str())).unwrap_or(Value::Null),
        "is_night" => w.is_night().into(),
        "is_restday" => w.is_rest_day().into(),
        "population" => w.stats.population.into(),
        "adults" => w.stats.adults.into(),
        "treasury" => w.polity.jurisdictions.get(w.polity.town.ix()).map(|j| j.treasury).unwrap_or(0.0).into(),
        "median_wage" => w.stats.median_wage.into(),
        "median_wealth" => w.stats.median_wealth.into(),
        "median_income" => w.stats.median_income.into(),
        "median_rent" => w.stats.median_rent.into(),
        "cost_of_living" => w.stats.cost_of_living.into(),
        "enforcers" => w.stats.enforcers.into(),
        "unemployment" => w.stats.unemployment.into(),
        "homeless" => w.stats.housing.rough.into(),
        "traders_in" => crate::economy::traders_in(w).into(),
        "town" => w.town_name.as_str().into(),
        _ => return None,
    })
}

fn town_call(w: &World, name: &str, args: &[Value]) -> Option<Value> {
    let arg = arg0(args);
    match name {
        "price" => Some(w.codex.good_named(arg).map(|g| Value::from(crate::economy::market_price(w, g))).unwrap_or(Value::Null)),
        "capability" => Some(crate::codex::Capability::from_name(arg).map(|c| Value::from(w.codex.level(c) as u32)).unwrap_or(Value::Null)),
        "known" => Some(w.codex.tech_named(arg).map(|t| w.codex.known.get(t.ix()).copied().unwrap_or(false)).unwrap_or(false).into()),
        _ => None,
    }
}

// ----------------------------------------------------------------- person

fn housing_word(w: &World, h: &Household) -> &'static str {
    match h.housing {
        Housing::Unit { unit } => match w.units.get(unit.ix()).map(|u| u.tenure) { Some(Tenure::Lease { .. }) => "leased", _ => "owned" },
        Housing::Guest { .. } => "guest",
        Housing::Nightly { .. } => "nightly",
        Housing::Rough => "rough",
    }
}
/// What a household owes on loans (walks its own loans only).
fn debt_of(w: &World, loans: &[LoanId], who: Owner) -> f32 {
    loans.iter().filter_map(|l| w.loans.get(l.ix())).filter(|l| !l.closed && l.borrower == who).map(|l| l.principal).sum()
}

fn person_var(w: &World, pid: PersonId, name: &str) -> Option<Value> {
    let p = w.persons.get(pid.ix())?;
    let h = w.households.get(p.household.ix())?;
    let day = w.day();
    let age = p.age_on(day);
    let me = Owner::Household(h.id);
    let per_adult = |x: f32| x / w.adults_of(h.id).len().max(1) as f32;
    Some(match name {
        "id" => p.id.0.into(),
        "name" => p.name.as_str().into(),
        "surname" => p.surname.as_str().into(),
        "age" => (age.floor()).into(),
        "sex" => (if p.sex == Sex::Female { "female" } else { "male" }).into(),
        "is_child" => (age < ADULT_AGE).into(),
        "is_adult" => (age >= ADULT_AGE).into(),
        "is_elder" => (age >= ELDER_AGE).into(),
        "married" => p.spouse.is_some().into(),
        "spouse" => p.spouse.map(|s| Value::from(s.0)).unwrap_or(Value::Null),
        "children" => p.children.iter().filter(|c| w.persons.get(c.ix()).is_some_and(|c| c.present && c.household == p.household && c.age_on(day) < ADULT_AGE)).count().into(),
        "household" => h.id.0.into(),
        "household_size" => w.members(h.id).len().into(),
        "money" => per_adult(h.money).into(),
        "wealth" => per_adult(h.wealth).into(),
        "wealth_rank" => h.wealth_rank.into(),
        "wealth_percentile" => h.wealth_pct.into(),
        "deposits" => per_adult(h.deposited()).into(),
        "debt" => per_adult(debt_of(w, &h.loans, me)).into(),
        "income" => p.income.avg.into(),
        "wage" => p.jobs.iter().filter(|e| !e.owner).map(|e| e.wage).fold(0.0f32, f32::max).into(),
        "employed" => (!p.jobs.is_empty()).into(),
        "engagements" => p.jobs.len().into(),
        "hours" => p.hours_per_week().into(),
        "job" => p.main_job().map(|e| w.codex.role_of(e.skill)).unwrap_or("none").into(),
        "employer_type" => p.main_job().and_then(|e| w.firms.get(e.firm.ix())).map(|f| f.kind.name()).unwrap_or("none").into(),
        "is_owner" => (p.jobs.iter().any(|e| e.owner) || !h.firms.is_empty()).into(),
        "is_landlord" => crate::housing::is_landlord(w, me).into(),
        "owns_home" => (housing_word(w, h) == "owned").into(),
        "housing" => housing_word(w, h).into(),
        "homeless" => (h.housing == Housing::Rough).into(),
        "is_guest" => matches!(h.housing, Housing::Guest { .. }).into(),
        "days_housed" => match h.housing {
            Housing::Unit { unit } => match w.units.get(unit.ix()).map(|u| u.tenure) { Some(Tenure::Lease { since, .. }) => (day - since).into(), _ => Value::Null },
            Housing::Guest { since, .. } => (day - since).into(),
            _ => 0.into(),
        },
        "units_owned" => crate::housing::units_owned(w, me).into(),
        "parcels_owned" => h.holdings.parcels.len().into(),
        "education" => p.education.into(),
        "health" => crate::life::want_now(w, pid, Want::Health).into(),
        "convictions" => p.convictions.into(),
        "is_enforcer" => crate::enforce::squad_of(w, pid).is_some().into(),
        "is_official" => (p.jobs.iter().any(|e| w.firms.get(e.firm.ix()).is_some_and(|f| f.is_agency())) || w.polity.holds_any(Actor::Person(pid))).into(),
        "immigrant" => p.immigrant.into(),
        "district" | "ward" => w.home_jur_of(h.id).map(|j| w.polity.jur_name(j)).unwrap_or("").into(),
        "office" => w.polity.offices_of(Actor::Person(pid)).first().map(|o| w.polity.office(*o).def.name.as_str()).unwrap_or("").into(),
        "jailed" => p.jailed_until.is_some().into(),
        "sterile" => p.sterile.into(),
        "parents_alive" => [p.mother, p.father].iter().flatten().filter(|m| w.persons.get(m.ix()).is_some_and(|m| m.alive)).count().into(),
        "siblings" => p.mother.and_then(|m| w.persons.get(m.ix())).map(|m| m.children.len().saturating_sub(1)).unwrap_or(0).into(),
        "born_day" => p.birth_day.into(),
        "in_party" => p.civic.party.is_some().into(),
        "party" => p.civic.party.and_then(|id| w.polity.party(id)).map(|x| x.name.as_str()).unwrap_or("").into(),
        _ => return None,
    })
}

fn person_call(w: &World, pid: PersonId, name: &str, args: &[Value]) -> Option<Value> {
    let arg = arg0(args);
    let p = w.persons.get(pid.ix())?;
    let me = Actor::Person(pid);
    match name {
        "has" => Some(w.status_ix(arg).map(|i| p.has_status(i)).unwrap_or(false).into()),
        "holds" => Some(w.polity.offices.iter().any(|o| !o.abolished && o.holder == Some(me) && o.def.name.eq_ignore_ascii_case(arg)).into()),
        "member" => Some(w.polity.bodies.iter().any(|b| !b.abolished && b.has_member(me) && b.def.name.eq_ignore_ascii_case(arg)).into()),
        // An untested person has no score: `score("x") < 0.3` is false for them, as is `score("x") > 0.3`.
        "score" => Some(w.assessment_names.iter().position(|n| n.eq_ignore_ascii_case(arg)).and_then(|i| p.score(i)).map(Value::from).unwrap_or(Value::Null)),
        "tested" => Some(w.assessment_names.iter().position(|n| n.eq_ignore_ascii_case(arg)).and_then(|i| p.score(i)).is_some().into()),
        "skill" => Some(w.codex.skill_named(arg).map(|s| Value::from(w.skill_of(pid, s))).unwrap_or(Value::Null)),
        "works_as" => Some(w.codex.skill_named(arg).map(|s| p.jobs.iter().any(|e| e.skill == s)).unwrap_or(false).into()),
        "party_seats_share" => Some(match (p.civic.party, w.polity.bodies.iter().find(|b| !b.abolished && b.def.name.eq_ignore_ascii_case(arg))) { (Some(party), Some(b)) => b.share_of(party).into(), _ => 0.0f32.into() }),
        _ => town_call(w, name, args),
    }
}

/// A person, the town and the moment.
pub struct PersonScope<'a> {
    pub w: &'a World,
    pub pid: PersonId,
    /// Optional extra numbers by name (e.g. `amount` for a tax base).
    pub extra: &'a [(&'a str, f32)],
}
impl<'a> PersonScope<'a> {
    pub fn new(w: &'a World, pid: PersonId) -> Self { PersonScope { w, pid, extra: &[] } }
}
impl Scope for PersonScope<'_> {
    fn get(&self, path: &[String]) -> Value {
        let n = path[0].as_str();
        if path.len() == 1 {
            if let Some((_, v)) = self.extra.iter().find(|(k, _)| *k == n) { return (*v).into(); }
            return person_var(self.w, self.pid, n).or_else(|| town_var(self.w, n)).unwrap_or(Value::Null);
        }
        Value::Null
    }
    fn call(&self, name: &str, args: &[Value]) -> Option<Value> { person_call(self.w, self.pid, name, args) }
}

// -------------------------------------------------------------- household

fn household_var(w: &World, hid: HouseholdId, path: &[String]) -> Option<Value> {
    let h = w.households.get(hid.ix())?;
    let me = Owner::Household(hid);
    let n = path[0].as_str();
    if n == "head" {
        let head = w.head_of(hid)?;
        return Some(match path.get(1) { Some(f) => person_var(w, head, f).unwrap_or(Value::Null), None => head.0.into() });
    }
    if path.len() > 1 { return None; }
    let day = w.day();
    Some(match n {
        "id" => hid.0.into(),
        "name" => h.name.as_str().into(),
        "size" => w.members(hid).len().into(),
        "adults" => w.adults_of(hid).len().into(),
        "children" => h.members.iter().filter(|m| w.persons.get(m.ix()).is_some_and(|p| p.present && p.age_on(day) < ADULT_AGE)).count().into(),
        "money" => h.money.into(),
        "wealth" => h.wealth.into(),
        "wealth_rank" => h.wealth_rank.into(),
        "wealth_percentile" => h.wealth_pct.into(),
        "housing" => housing_word(w, h).into(),
        "district" => w.home_jur_of(hid).map(|j| w.polity.jur_name(j)).unwrap_or("").into(),
        "units_owned" => crate::housing::units_owned(w, me).into(),
        "parcels_owned" => h.holdings.parcels.len().into(),
        "deposits" => h.deposited().into(),
        "debt" => debt_of(w, &h.loans, me).into(),
        _ => return None,
    })
}

/// A household as a whole. `head.*` reads its head as a person.
pub struct HouseholdScope<'a> {
    pub w: &'a World,
    pub household: HouseholdId,
}
impl Scope for HouseholdScope<'_> {
    fn get(&self, path: &[String]) -> Value { household_var(self.w, self.household, path).or_else(|| if path.len() == 1 { town_var(self.w, &path[0]) } else { None }).unwrap_or(Value::Null) }
    fn call(&self, name: &str, args: &[Value]) -> Option<Value> { town_call(self.w, name, args) }
}

// ------------------------------------------------------------------- firm

/// What an owner looks like to the law: the person who answers for it, read as a person (`owner.age`), or bare, their id.
fn owner_path(w: &World, o: Owner, rest: &[String]) -> Value {
    match (w.answerable(o), rest.first()) {
        (Some(p), Some(field)) => person_var(w, p, field).unwrap_or(Value::Null),
        (Some(p), None) => p.0.into(),
        _ => Value::Null,
    }
}

fn firm_var(w: &World, fid: FirmId, path: &[String]) -> Option<Value> {
    let f = w.firms.get(fid.ix())?;
    let n = path[0].as_str();
    if n == "owner" { return Some(owner_path(w, f.principal(), &path[1..])); }
    if path.len() > 1 { return None; }
    Some(match n {
        "id" => fid.0.into(),
        "name" => f.name.as_str().into(),
        "kind" => f.kind.name().into(),
        "staff" => f.staff.len().into(),
        "sites" => f.sites.len().into(),
        "lines" => f.lines.len().into(),
        "stations" => f.lines.iter().map(|l| l.stations as u32).sum::<u32>().into(),
        "cash" => f.cash.into(),
        "profit" => f.avg_profit.into(),
        "revenue" => f.yesterday.revenue.into(),
        "payroll" => f.yesterday.wages.into(),
        "age_days" => (w.day() - f.founded_day).into(),
        "district" => f.sites.first().and_then(|b| w.buildings.get(b.ix())).map(|b| w.polity.jur_name(w.jur_of_place(b.place))).unwrap_or("").into(),
        "is_bank" => f.is_bank().into(),
        "is_agency" => f.is_agency().into(),
        "open" => f.open.into(),
        "debt" => debt_of(w, &f.loans, Owner::Firm(fid)).into(),
        "deposits" => f.bank.as_ref().map(|b| b.owed()).unwrap_or(0.0).into(),
        "reserve" => { let owed = f.bank.as_ref().map(|b| b.owed()).unwrap_or(0.0); (if owed > 1e-3 { f.cash / owed } else { 1000.0 }).into() }
        _ => return None,
    })
}

fn firm_call(w: &World, fid: FirmId, name: &str, args: &[Value]) -> Option<Value> {
    let arg = arg0(args);
    let f = w.firms.get(fid.ix())?;
    // (The good is looked up only for the calls that name one.)
    let good = if matches!(name, "makes" | "sells" | "share_of_market" | "stock") { w.codex.good_named(arg) } else { None };
    match name {
        "makes" => Some(good.map(|g| f.lines.iter().any(|l| w.codex.recipes.get(l.recipe.ix()).is_some_and(|r| r.outputs.iter().any(|(o, _)| *o == g)))).unwrap_or(false).into()),
        "sells" => Some(good.map(|g| f.price_of(g).is_some()).unwrap_or(false).into()),
        "runs" => Some(w.codex.recipe_named(arg).map(|r| f.runs(r)).unwrap_or(false).into()),
        "share_of_market" => Some(good.map(|g| crate::economy::share_of_market(w, fid, g)).unwrap_or(0.0).into()),
        "stock" => Some(good.map(|g| f.has(g)).unwrap_or(0.0).into()),
        "engages" => Some(w.codex.skill_named(arg).map(|s| f.staff.iter().filter(|p| w.persons.get(p.ix()).is_some_and(|x| x.jobs.iter().any(|e| e.firm == fid && e.skill == s))).count()).unwrap_or(0).into()),
        _ => town_call(w, name, args),
    }
}

/// A firm and its books. `owner.*` reads whoever answers for its principal owner, as a person.
pub struct FirmScope<'a> {
    pub w: &'a World,
    pub firm: FirmId,
    pub extra: &'a [(&'a str, f32)],
}
impl Scope for FirmScope<'_> {
    fn get(&self, path: &[String]) -> Value {
        if path.len() == 1 { if let Some((_, v)) = self.extra.iter().find(|(k, _)| *k == path[0].as_str()) { return (*v).into(); } }
        firm_var(self.w, self.firm, path).or_else(|| if path.len() == 1 { town_var(self.w, &path[0]) } else { None }).unwrap_or(Value::Null)
    }
    fn call(&self, name: &str, args: &[Value]) -> Option<Value> { firm_call(self.w, self.firm, name, args) }
}

// ----------------------------------------------------------------- parcel

fn parcel_var(w: &World, id: ParcelId, path: &[String]) -> Option<Value> {
    let pc = w.parcels.get(id.ix())?;
    let n = path[0].as_str();
    if n == "owner" { return Some(owner_path(w, pc.owner, &path[1..])); }
    if path.len() > 1 { return None; }
    let b = pc.building.and_then(|b| w.buildings.get(b.ix()));
    let t = b.and_then(|b| w.codex.buildings.get(b.kind.ix()));
    Some(match n {
        "id" => id.0.into(),
        "x" => pc.rect.x.into(),
        "y" => pc.rect.y.into(),
        "width" => pc.rect.w.into(),
        "depth" => pc.rect.h.into(),
        "area" => pc.rect.area().into(),
        "district" => w.polity.jur_name(pc.jur).into(),
        "owner_type" => pc.owner.kind_name().into(),
        "is_public" => matches!(pc.owner, Owner::State(_)).into(),
        "land_value" => pc.land_value.into(),
        "is_vacant" => b.is_none().into(),
        "building" => t.map(|t| t.name.as_str()).unwrap_or("none").into(),
        "building_class" => t.map(|t| t.class.name()).unwrap_or("none").into(),
        "building_value" => b.map(|b| b.value).unwrap_or(0.0).into(),
        "storeys" => b.map(|b| b.storeys as u32).unwrap_or(0).into(),
        "units" => b.map(|b| b.units.len()).unwrap_or(0).into(),
        "vacant_units" => b.map(|b| b.units.iter().filter(|u| w.units[u.ix()].tenure == Tenure::Vacant).count()).unwrap_or(0).into(),
        "is_let" => b.map(|b| b.units.iter().any(|u| matches!(w.units[u.ix()].tenure, Tenure::Lease { .. } | Tenure::Nightly))).unwrap_or(false).into(),
        "condition" => b.map(|b| b.condition).unwrap_or(0.0).into(),
        "firms" => b.map(|b| b.firms.len()).unwrap_or(0).into(),
        "zone" => pc.zone.zone.as_str().into(),
        "height" => { let c = pc.rect.centre(); w.map.height_at(c.0, c.1).into() }
        "distance" => { let c = pc.rect.centre(); (((c.0 - w.map.centre.0).pow(2) + (c.1 - w.map.centre.1).pow(2)) as f32).sqrt().into() }
        _ => return None,
    })
}
fn parcel_call(w: &World, id: ParcelId, name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "resource" => Some(w.codex.resource_named(arg0(args)).and_then(|r| w.parcels.get(id.ix()).map(|p| p.deposit(r))).unwrap_or(0.0).into()),
        "near" => Some(near(w, id, arg0(args), args.get(1).map(|v| v.num() as f32).filter(|r| *r > 0.0).unwrap_or(8.0)).into()),
        _ => town_call(w, name, args),
    }
}

/// How many standing buildings of a class or type (by name) stand within `radius` tiles (centre to centre) of a
/// parcel, its own building not counted. Walks the buildings: for zoning and seizures at enactment, not per slot.
pub fn near(w: &World, parcel: ParcelId, what: &str, radius: f32) -> u32 {
    let Some(pc) = w.parcels.get(parcel.ix()) else { return 0 };
    let class = crate::codex::BuildingClass::from_name(what);
    let kind = w.codex.building_named(what);
    if class.is_none() && kind.is_none() { return 0; }
    let c = pc.rect.centre();
    let r2 = radius * radius;
    w.buildings.iter().filter(|b| b.standing && Some(b.id) != pc.building).filter(|b| {
        let t = w.codex.buildings.get(b.kind.ix());
        Some(b.kind) == kind || t.is_some_and(|t| Some(t.class) == class)
    }).filter(|b| { let d = b.rect.centre(); let (dx, dy) = ((d.0 - c.0) as f32, (d.1 - c.1) as f32); dx * dx + dy * dy <= r2 }).count() as u32
}

/// A piece of land and what stands on it. `owner.*` reads whoever answers for its owner, as a person.
pub struct ParcelScope<'a> {
    pub w: &'a World,
    pub parcel: ParcelId,
}
impl Scope for ParcelScope<'_> {
    fn get(&self, path: &[String]) -> Value { parcel_var(self.w, self.parcel, path).or_else(|| if path.len() == 1 { town_var(self.w, &path[0]) } else { None }).unwrap_or(Value::Null) }
    fn call(&self, name: &str, args: &[Value]) -> Option<Value> { parcel_call(self.w, self.parcel, name, args) }
}

// -------------------------------------------------------------------- act

/// What the place of an act (or a remembered act) looks like.
fn place_part(w: &World, place: PlaceId, n: &str) -> Option<Value> {
    let pl = w.places.get(place.ix())?;
    let b = w.place_building(place).and_then(|b| w.buildings.get(b.ix()));
    let t = b.and_then(|b| w.codex.buildings.get(b.kind.ix()));
    Some(match n {
        "place" => pl.kind.name().into(),
        "place_name" => pl.name.as_str().into(),
        "place_type" => t.map(|t| t.name.as_str()).unwrap_or(pl.kind.name()).into(),
        "place_class" => t.map(|t| t.class.name()).unwrap_or("none").into(),
        "place_owner" => b.map(|b| b.owner.kind_name()).unwrap_or("none").into(),
        "place_public" => pl.public.into(),
        "outdoors" => pl.outdoor.into(),
        _ => return None,
    })
}
/// The parts of an act that name things of the world, shared by acts and remembered acts.
fn named_part(w: &World, n: &str, good: Option<GoodId>, recipe: Option<RecipeId>, practice: Option<PracticeId>, building: Option<BuildingTypeId>, skill: Option<SkillId>) -> Option<Value> {
    let c = &w.codex;
    let or_null = |v: Option<&str>| v.map(Value::from).unwrap_or(Value::Null);
    Some(match n {
        "good" => or_null(good.and_then(|g| c.goods.get(g.ix())).map(|g| g.name.as_str())),
        "good_class" => or_null(good.and_then(|g| c.goods.get(g.ix())).map(|g| g.class.name())),
        "vice" => good.and_then(|g| c.goods.get(g.ix())).map(|g| g.vice).or(practice.and_then(|p| c.practices.get(p.ix())).map(|p| p.vice)).unwrap_or(0.0).into(),
        "recipe" => or_null(recipe.and_then(|r| c.recipes.get(r.ix())).map(|r| r.name.as_str())),
        "practice" => or_null(practice.and_then(|p| c.practices.get(p.ix())).map(|p| p.name.as_str())),
        "is_rite" => practice.and_then(|p| c.practices.get(p.ix())).map(|p| p.rite).unwrap_or(false).into(),
        "building" => or_null(building.and_then(|b| c.buildings.get(b.ix())).map(|b| b.name.as_str())),
        "skill" => or_null(skill.and_then(|s| c.skills.get(s.ix())).map(|s| s.name.as_str())),
        _ => return None,
    })
}

/// A person doing something somewhere. Everything in person scope, plus the act: what, of what, where, with
/// whom, and - where the act has them - `firm.*` (firm scope), `parcel.*` (parcel scope), `worker.*` / `subject.*`
/// (the other party, as a person).
pub struct ActScope<'a> {
    pub w: &'a World,
    pub pid: PersonId,
    pub act: &'a Act,
}
impl Scope for ActScope<'_> {
    fn get(&self, path: &[String]) -> Value {
        let (w, act) = (self.w, self.act);
        let n = path[0].as_str();
        if path.len() >= 2 {
            return match n {
                "worker" | "subject" => act.other.and_then(|o| person_var(w, o, &path[1])),
                "firm" => act.firm.and_then(|f| firm_var(w, f, &path[1..])),
                "parcel" => act.parcel.and_then(|p| parcel_var(w, p, &path[1..])),
                _ => None,
            }.unwrap_or(Value::Null);
        }
        // The building type an act names is the one being put up; failing that, the type of the place it is done at.
        let building = act.building_type.or_else(|| w.place_type(act.place));
        if let Some(v) = named_part(w, n, act.good, act.recipe, act.practice, building, act.skill) { return v; }
        if let Some(v) = place_part(w, act.place, n) { return v; }
        match n {
            "action" => act.action.name().into(),
            "price" => act.price.into(),
            "quantity" => act.quantity.into(),
            "amount" => (act.price * act.quantity).into(),
            "place_district" | "place_ward" => w.polity.jur_name(w.jur_of_place(act.place)).into(),
            "hours_today" => act.hours_today.into(),
            "act_wage" => act.wage.into(),
            "units_owned" => act.units_owned.into(),
            "share_of_market" => act.share_of_market.into(),
            "property_value" => {
                let land = act.parcel.and_then(|p| w.parcels.get(p.ix())).map(|p| p.land_value).unwrap_or(0.0);
                let b = act.building.or_else(|| act.parcel.and_then(|p| w.parcels.get(p.ix())).and_then(|p| p.building));
                (land + b.and_then(|b| w.buildings.get(b.ix())).map(|b| b.value).unwrap_or(0.0)).into()
            }
            "firm" => act.firm.map(|f| Value::from(f.0)).unwrap_or(Value::Null),
            "parcel" => act.parcel.map(|p| Value::from(p.0)).unwrap_or(Value::Null),
            "worker" | "subject" => act.other.map(|p| Value::from(p.0)).unwrap_or(Value::Null),
            _ => person_var(w, self.pid, n).or_else(|| town_var(w, n)).unwrap_or(Value::Null),
        }
    }
    fn call(&self, name: &str, args: &[Value]) -> Option<Value> { person_call(self.w, self.pid, name, args) }
}

/// A remembered act replayed against a (possibly hypothetical) rule: the
/// person as they are now, the act as it was then (its hour and weekday, not the present ones).
pub struct WishScope<'a> {
    pub w: &'a World,
    pub pid: PersonId,
    pub wish: &'a Wish,
}
impl Scope for WishScope<'_> {
    fn get(&self, path: &[String]) -> Value {
        if path.len() > 1 { return Value::Null; }
        let (w, x) = (self.w, self.wish);
        let n = path[0].as_str();
        if let Some(v) = named_part(w, n, x.good, x.recipe, x.practice, x.building_type.or_else(|| w.place_type(x.place)), x.skill) { return v; }
        if let Some(v) = place_part(w, x.place, n) { return v; }
        match n {
            "action" => x.action.name().into(),
            "price" => x.price.into(),
            "quantity" => x.quantity.into(),
            "amount" => (x.price * x.quantity).into(),
            "place_district" | "place_ward" => w.polity.jur_name(x.jur).into(),
            "hours_today" => x.hours_today.into(),
            "act_wage" => x.wage.into(),
            "hour" => x.hour.into(),
            "weekday" => x.weekday.into(),
            "is_night" => w.is_night_at(x.hour).into(),
            "is_restday" => w.is_rest_weekday(x.weekday).into(),
            n => person_var(w, self.pid, n).or_else(|| town_var(w, n)).unwrap_or(Value::Null),
        }
    }
    fn call(&self, name: &str, args: &[Value]) -> Option<Value> { person_call(self.w, self.pid, name, args) }
}

// ------------------------------------------------------------------ place

/// Somewhere people can be: where a watch patrols, where a checkpoint stands, where a toll is taken.
pub struct PlaceScope<'a> {
    pub w: &'a World,
    pub place: PlaceId,
}
impl Scope for PlaceScope<'_> {
    fn get(&self, path: &[String]) -> Value {
        if path.len() > 1 { return Value::Null; }
        let w = self.w;
        let Some(pl) = w.places.get(self.place.ix()) else { return Value::Null };
        let n = path[0].as_str();
        match n {
            "id" => pl.id.0.into(),
            "name" => pl.name.as_str().into(),
            "kind" => pl.kind.name().into(),
            "type" => place_part(w, self.place, "place_type").unwrap_or(Value::Null),
            "class" => place_part(w, self.place, "place_class").unwrap_or(Value::Null),
            "district" => w.polity.jur_name(pl.jur).into(),
            "public" => pl.public.into(),
            "outdoor" => pl.outdoor.into(),
            "owner_type" => place_part(w, self.place, "place_owner").unwrap_or(Value::Null),
            "people" => w.people_at(self.place).len().into(),
            _ => town_var(w, n).unwrap_or(Value::Null),
        }
    }
    fn call(&self, name: &str, args: &[Value]) -> Option<Value> { town_call(self.w, name, args) }
}

// --------------------------------------------------------------- district

/// A district as a whole: for reckoning how many electors or seats it is due. `people`, `adults` and `households`
/// count those living at or under it by walking the town's households once: for apportionment day, not for
/// anything asked often.
pub struct DistrictScope<'a> {
    pub w: &'a World,
    pub jur: JurId,
}
impl DistrictScope<'_> {
    fn count(&self, what: &str) -> usize {
        let (w, day) = (self.w, self.w.day());
        w.households.iter().filter(|h| w.home_jur_of(h.id).is_some_and(|j| w.polity.within(j, self.jur))).map(|h| match what {
            "households" => usize::from(h.members.iter().any(|m| w.persons[m.ix()].present)),
            "adults" => h.members.iter().filter(|m| { let p = &w.persons[m.ix()]; p.present && p.age_on(day) >= ADULT_AGE }).count(),
            _ => h.members.iter().filter(|m| w.persons[m.ix()].present).count(),
        }).sum()
    }
}
impl Scope for DistrictScope<'_> {
    fn get(&self, path: &[String]) -> Value {
        if path.len() > 1 { return Value::Null; }
        let w = self.w;
        let n = path[0].as_str();
        match n {
            "name" => w.polity.jur_name(self.jur).into(),
            "people" | "adults" | "households" => self.count(n).into(),
            "parcels" => w.parcels.iter().filter(|p| w.polity.within(p.jur, self.jur)).count().into(),
            "land" => w.parcels.iter().filter(|p| w.polity.within(p.jur, self.jur)).map(|p| p.rect.area()).sum::<i32>().into(),
            "treasury" => w.polity.jurisdictions.get(self.jur.ix()).map(|j| j.treasury).unwrap_or(0.0).into(),
            _ => town_var(w, n).unwrap_or(Value::Null),
        }
    }
    fn call(&self, name: &str, args: &[Value]) -> Option<Value> {
        match name {
            "seats_in" => Some(w_body(self.w, arg0(args)).map(|b| b.seats_in(self.jur)).unwrap_or(0).into()),
            _ => town_call(self.w, name, args),
        }
    }
}
fn w_body<'a>(w: &'a World, name: &str) -> Option<&'a crate::polity::Body> { w.polity.bodies.iter().find(|b| !b.abolished && b.def.name.eq_ignore_ascii_case(name.trim())) }

// ------------------------------------------------------------------- town

/// The town and the moment only (conditions of event rules), plus an optional subject person as `subject.*`.
pub struct TownScope<'a> {
    pub w: &'a World,
    pub subject: Option<PersonId>,
}
impl Scope for TownScope<'_> {
    fn get(&self, path: &[String]) -> Value {
        if path.len() == 2 && path[0] == "subject" {
            return self.subject.and_then(|s| person_var(self.w, s, &path[1])).unwrap_or(Value::Null);
        }
        if path.len() > 1 { return Value::Null; }
        if path[0] == "subject" { return self.subject.map(|s| Value::from(s.0)).unwrap_or(Value::Null); }
        town_var(self.w, &path[0]).unwrap_or(Value::Null)
    }
    fn call(&self, name: &str, args: &[Value]) -> Option<Value> { match self.subject { Some(s) => person_call(self.w, s, name, args), None => town_call(self.w, name, args) } }
}

// ------------------------------------------------------------- evaluators

pub fn person_bool(w: &World, e: &str, pid: PersonId, default: bool) -> bool { eval_bool(e, &PersonScope::new(w, pid), default) }
pub fn person_num(w: &World, e: &str, pid: PersonId, default: f32) -> f32 { eval_num(e, &PersonScope::new(w, pid), default) }
pub fn person_num_with(w: &World, e: &str, pid: PersonId, extra: &[(&str, f32)], default: f32) -> f32 { eval_num(e, &PersonScope { w, pid, extra }, default) }
pub fn household_bool(w: &World, e: &str, household: HouseholdId, default: bool) -> bool { eval_bool(e, &HouseholdScope { w, household }, default) }
pub fn firm_bool(w: &World, e: &str, firm: FirmId, default: bool) -> bool { eval_bool(e, &FirmScope { w, firm, extra: &[] }, default) }
pub fn firm_num(w: &World, e: &str, firm: FirmId, default: f32) -> f32 { eval_num(e, &FirmScope { w, firm, extra: &[] }, default) }
pub fn firm_num_with(w: &World, e: &str, firm: FirmId, extra: &[(&str, f32)], default: f32) -> f32 { eval_num(e, &FirmScope { w, firm, extra }, default) }
pub fn parcel_bool(w: &World, e: &str, parcel: ParcelId, default: bool) -> bool { eval_bool(e, &ParcelScope { w, parcel }, default) }
pub fn parcel_num(w: &World, e: &str, parcel: ParcelId, default: f32) -> f32 { eval_num(e, &ParcelScope { w, parcel }, default) }
pub fn act_bool(w: &World, e: &str, pid: PersonId, act: &Act, default: bool) -> bool { eval_bool(e, &ActScope { w, pid, act }, default) }
pub fn act_num(w: &World, e: &str, pid: PersonId, act: &Act, default: f32) -> f32 { eval_num(e, &ActScope { w, pid, act }, default) }
pub fn wish_bool(w: &World, e: &str, pid: PersonId, wish: &Wish, default: bool) -> bool { eval_bool(e, &WishScope { w, pid, wish }, default) }
pub fn place_bool(w: &World, e: &str, place: PlaceId, default: bool) -> bool { eval_bool(e, &PlaceScope { w, place }, default) }
pub fn district_num(w: &World, e: &str, jur: JurId, default: f32) -> f32 { eval_num(e, &DistrictScope { w, jur }, default) }
pub fn town_bool(w: &World, e: &str, subject: Option<PersonId>, default: bool) -> bool { eval_bool(e, &TownScope { w, subject }, default) }
pub fn town_num(w: &World, e: &str, subject: Option<PersonId>, default: f32) -> f32 { eval_num(e, &TownScope { w, subject }, default) }

/// People matching a person-scope filter among those present. Walks everyone: for a statute's morning business
/// or an event rule firing, never per slot.
pub fn select_people(w: &World, filter: &str) -> Vec<PersonId> {
    w.persons.iter().filter(|p| p.present && person_bool(w, filter, p.id, false)).map(|p| p.id).collect()
}
/// Parcels matching a parcel-scope expression. Walks all parcels: for enactment and redistricting only.
pub fn select_parcels(w: &World, filter: &str) -> Vec<ParcelId> {
    w.parcels.iter().filter(|p| parcel_bool(w, filter, p.id, false)).map(|p| p.id).collect()
}
/// Open firms matching a firm-scope expression. Walks all firms: for the day's routines only.
pub fn select_firms(w: &World, filter: &str) -> Vec<FirmId> {
    w.firms.iter().filter(|f| f.open && firm_bool(w, filter, f.id, false)).map(|f| f.id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::statute::Action;
    use crate::testkit::*;

    #[test]
    fn every_listed_variable_has_a_value_or_null_and_none_is_misspelt() {
        let (w, t) = tiny_world();
        // Each list is what `get` answers to: a listed name that fell through to Null everywhere would be a misprint.
        for v in TOWN_VARS { assert!(town_var(&w, v).is_some(), "town: {v}"); }
        for v in PERSON_VARS { assert!(person_var(&w, t.owner, v).is_some(), "person: {v}"); }
        for v in HOUSEHOLD_VARS { assert!(household_var(&w, w.person(t.owner).household, &[v.to_string()]).is_some(), "household: {v}"); }
        for v in FIRM_VARS { assert!(firm_var(&w, t.works, &[v.to_string()]).is_some(), "firm: {v}"); }
        let built = w.building(w.firm(t.works).sites[0]).parcel;
        for v in PARCEL_VARS { assert!(parcel_var(&w, built, &[v.to_string()]).is_some(), "parcel: {v}"); }
        for kind in [ScopeKind::Town, ScopeKind::Person, ScopeKind::Household, ScopeKind::Firm, ScopeKind::Parcel, ScopeKind::Act, ScopeKind::Place, ScopeKind::District] {
            let (vars, funcs) = vars_for(kind);
            assert!(vars.contains(&"hour") && funcs.contains(&"price"));
            assert!(crate::expr::check("hour >= 22 || price(\"x\") > 3", &vars, &funcs).is_ok());
            assert!(crate::expr::check("prefs > 0.5", &vars, &funcs).is_err()); // what people want is not on record
        }
        let (vars, funcs) = vars_for(ScopeKind::Act);
        assert!(crate::expr::check("good == \"x\" && worker.age < 14 && firm.staff > 3 && parcel.district == \"North\" && has(\"licensed\")", &vars, &funcs).is_ok());
    }

    #[test]
    fn people_are_seen_as_their_record_shows() {
        let (w, t) = tiny_world();
        assert!(person_bool(&w, "is_adult && is_owner && is_landlord && owns_home && housing == \"owned\" && units_owned >= 2 && married", t.owner, false));
        assert!(person_bool(&w, "housing == \"leased\" && !owns_home && !is_landlord && employed && wage > 0", t.tenant, false));
        assert!(person_bool(&w, "engagements == 2 && hours > 0", t.two_jobs, false));
        assert!(person_bool(&w, "!employed && job == \"none\" && is_guest && housing == \"guest\" && !homeless", t.idle, false));
        assert!(person_bool(&w, "is_child && children == 0 && parents_alive == 2 && siblings == 1", t.child, false));
        assert!(person_bool(&w, "is_official && employer_type == \"agency\"", t.official, false));
        assert!(person_bool(&w, "district == \"North\"", t.owner, false) && !person_bool(&w, "district == \"North\"", t.tenant, true));
        assert!(person_bool(&w, "children == 2 && household_size == 4", t.owner, false));
        assert_eq!(person_num_with(&w, "amount * 0.1", t.owner, &[("amount", 50.0)], 0.0), 5.0);
        // The craft someone works in is named as this world names it.
        let job = w.person(t.tenant).main_job().unwrap();
        let (role, craft) = (w.codex.role_of(job.skill).to_string(), w.codex.skill(job.skill).name.clone());
        assert!(person_bool(&w, &format!("job == \"{role}\" && works_as(\"{craft}\") && skill(\"{craft}\") > 0"), t.tenant, false));
        assert!(!person_bool(&w, "score(\"temper\") < 0.5 || tested(\"temper\")", t.owner, true));
        assert!(person_bool(&w, "holds(\"Sovereign\") == false && !in_party && party == \"\" && party_seats_share(\"Moot\") == 0", t.owner, false));
        assert!(select_people(&w, "is_adult").len() == w.present_adults().len());
    }

    #[test]
    fn firms_parcels_places_and_districts_are_seen() {
        let (w, t) = tiny_world();
        let line = w.firm(t.works).lines[0];
        let made = w.codex.recipe(line.recipe).outputs[0].0;
        let (good, recipe) = (w.codex.good(made).name.clone(), w.codex.recipe(line.recipe).name.clone());
        assert!(firm_bool(&w, &format!("kind == \"private\" && staff >= 2 && makes(\"{good}\") && runs(\"{recipe}\") && owner.is_adult && !is_bank"), t.works, false));
        assert!(firm_bool(&w, "is_bank && kind == \"private\"", t.bank, false));
        assert!(firm_bool(&w, "is_agency && kind == \"agency\"", t.agency, false));
        assert_eq!(select_firms(&w, "is_agency"), vec![t.agency]);
        let built = w.building(line.site).parcel;
        let class = w.codex.building(w.building(line.site).kind).class.name();
        assert!(parcel_bool(&w, &format!("!is_vacant && building_class == \"{class}\" && owner_type == \"private\" && owner.surname != \"\" && units >= 1 && area > 0"), built, false));
        assert!(parcel_bool(&w, "is_vacant && building == \"none\" && units == 0", t.vacant_parcel, false));
        assert!(select_parcels(&w, "district == \"South\"").len() >= 2);
        assert!(place_bool(&w, "kind == \"building\" && class == \"hall\" && public && district == \"North\" && owner_type == \"state\"", t.hall_place, false));
        assert!(place_bool(&w, "kind == \"street\" && outdoor", w.street_of(NORTH), false));
        let north = district_num(&w, "people", NORTH, 0.0);
        let south = district_num(&w, "people", SOUTH, 0.0);
        assert!(north > 0.0 && south > 0.0 && north + south == w.present().len() as f32);
        assert_eq!(district_num(&w, "people", TOWN, 0.0), north + south);
        assert_eq!(district_num(&w, "seats_in(\"Moot\")", NORTH, -1.0), 0.0);
        assert!(district_num(&w, "land", NORTH, 0.0) > 0.0);
    }

    #[test]
    fn acts_carry_what_they_are_of_and_where() {
        let (mut w, t) = tiny_world();
        let g = a_consumable(&w);
        let name = w.codex.good(g).name.clone();
        let venue = w.building(w.firm(t.venue).sites[0]).place;
        let act = Act::new(Action::Buy, venue, 3.0).good(g, 2.0, 3.0).firm(t.venue).other(t.child);
        assert!(act_bool(&w, &format!("action == \"buy\" && good == \"{name}\" && good_class == \"consumable\" && amount == 6 && place == \"building\" && place_class == \"venue\""), t.tenant, &act, false));
        assert!(act_bool(&w, "firm.staff >= 1 && worker.is_child && subject.age < 16 && place_district == \"South\" && is_adult && !outdoors", t.tenant, &act, false));
        assert!(!act_bool(&w, "good == \"nothing of the kind\"", t.tenant, &act, true));
        let p = a_practice_for(&w, Want::Diversion);
        let pname = w.codex.practice(p).name.clone();
        let act = Act::new(Action::Practise, w.map.heart, 1.0).practice(p);
        assert!(act_bool(&w, &format!("practice == \"{pname}\" && outdoors && !is_rite"), t.tenant, &act, false));
        // A remembered act keeps its own hour, whatever the hour is now.
        let wish = Wish::of(&w, &Act::new(Action::BeOutside, w.map.heart, 1.0));
        w.slot += 17 * SLOTS_PER_HOUR;
        assert!(wish_bool(&w, "!is_night && hour == 6 && action == \"be_outside\" && place == \"square\"", t.tenant, &wish, false));
        assert!(town_bool(&w, "subject.is_adult && population > 0 && is_night", Some(t.tenant), false));
        assert!(town_num(&w, &format!("price(\"{name}\")"), None, 0.0) > 0.0);
        assert!(town_bool(&w, "capability(\"storeys\") >= 0 && !known(\"nothing\")", None, false));
    }
}
