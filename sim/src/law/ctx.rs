//! Scopes and jurisdiction helpers shared by the rest of the law module.
use super::*;
use crate::expr::{eval_bool, eval_num, Scope, Value};
use crate::scope::{PersonScope, TownScope};

/// A person id that names nobody: scopes answer Null for their person variables. Used where a transaction has no
/// one person behind it (a firm without a manager), so that its act and town variables can still be read.
pub(crate) const NOBODY: PersonId = PersonId(u32::MAX);

// ------------------------------------------------------------------ scopes

/// A scope with a few extra named values laid over it (`amount`, `price`, `good`...).
pub(crate) struct Overlay<'a> {
    pub base: &'a dyn Scope,
    pub vars: &'a [(&'a str, Value)],
}
impl Scope for Overlay<'_> {
    fn get(&self, path: &[String]) -> Value {
        if path.len() == 1 {
            if let Some((_, v)) = self.vars.iter().find(|(k, _)| *k == path[0]) { return v.clone(); }
        }
        self.base.get(path)
    }
    fn call(&self, name: &str, args: &[Value]) -> Option<Value> { self.base.call(name, args) }
}

/// A scope in which `has("status")` is answered as if the person did (or did not) hold one particular status.
/// Used to ask what a status would be worth.
pub(crate) struct WithHas<'a> {
    pub base: &'a dyn Scope,
    pub status: &'a str,
    pub value: bool,
}
impl Scope for WithHas<'_> {
    fn get(&self, path: &[String]) -> Value { self.base.get(path) }
    fn call(&self, name: &str, args: &[Value]) -> Option<Value> {
        if name == "has" && args.first().map(|a| a.as_str().eq_ignore_ascii_case(self.status)).unwrap_or(false) { return Some(Value::Bool(self.value)); }
        self.base.call(name, args)
    }
}

/// A person, with the subject of the triggering event visible as `subject.*`.
pub(crate) struct WithSubject<'a> {
    pub w: &'a World,
    pub pid: PersonId,
    pub subject: Option<PersonId>,
}
impl Scope for WithSubject<'_> {
    fn get(&self, path: &[String]) -> Value {
        if path[0] == "subject" { return TownScope { w: self.w, subject: self.subject }.get(path); }
        PersonScope::new(self.w, self.pid).get(path)
    }
    fn call(&self, name: &str, args: &[Value]) -> Option<Value> { PersonScope::new(self.w, self.pid).call(name, args) }
}

/// An empty or literally-true expression: the rule singles nobody out.
pub(crate) fn is_everyone(e: &str) -> bool {
    let t = e.trim();
    t.is_empty() || t.eq_ignore_ascii_case("true") || t == "1"
}

/// Truth of a condition; an empty condition holds.
pub(crate) fn truth(e: &str, sc: &dyn Scope) -> bool { is_everyone(e) || eval_bool(e, sc, false) }
pub(crate) fn number(e: &str, sc: &dyn Scope, default: f32) -> f32 { eval_num(e, sc, default) }

/// Does a person-scope condition hold for `p`?
pub(crate) fn person_truth(w: &World, e: &str, p: PersonId) -> bool { is_everyone(e) || eval_bool(e, &PersonScope::new(w, p), false) }
/// A person-scope condition with `subject.*` available.
pub(crate) fn subject_truth(w: &World, e: &str, p: PersonId, subject: Option<PersonId>) -> bool { is_everyone(e) || eval_bool(e, &WithSubject { w, pid: p, subject }, false) }
pub(crate) fn subject_num(w: &World, e: &str, p: PersonId, subject: Option<PersonId>, default: f32) -> f32 { eval_num(e, &WithSubject { w, pid: p, subject }, default) }
/// A person-scope number with extra named numbers (`amount`, `price`).
pub(crate) fn person_num(w: &World, e: &str, p: PersonId, extra: &[(&str, f32)], default: f32) -> f32 { eval_num(e, &PersonScope { w, pid: p, extra }, default) }
pub(crate) fn person_truth_with(w: &World, e: &str, p: PersonId, extra: &[(&str, f32)]) -> bool { is_everyone(e) || eval_bool(e, &PersonScope { w, pid: p, extra }, false) }
pub(crate) fn firm_truth_with(w: &World, e: &str, f: FirmId, extra: &[(&str, f32)]) -> bool { is_everyone(e) || eval_bool(e, &crate::scope::FirmScope { w, firm: f, extra }, false) }
pub(crate) fn firm_num_with(w: &World, e: &str, f: FirmId, extra: &[(&str, f32)], default: f32) -> f32 { eval_num(e, &crate::scope::FirmScope { w, firm: f, extra }, default) }
pub(crate) fn act_truth(w: &World, e: &str, p: PersonId, act: &Act) -> bool { is_everyone(e) || crate::scope::act_bool(w, e, p, act, false) }

// ----------------------------------------------------------- jurisdictions

/// Is `inner` the same as, or inside, `outer`? (Like `Polity::within`, without allocating, and safe on bad ids.)
pub(crate) fn within(w: &World, inner: JurId, outer: JurId) -> bool {
    let js = &w.polity.jurisdictions;
    let mut cur = Some(inner);
    let mut hops = 0;
    while let Some(j) = cur {
        if j == outer { return true; }
        hops += 1;
        if hops > 16 { break; }
        cur = js.get(j.ix()).and_then(|x| x.parent);
    }
    false
}

/// Does a statute of `jur` bind acts done at `place`?
pub(crate) fn binds_at(w: &World, jur: JurId, place: PlaceId) -> bool {
    match w.places.get(place.ix()) {
        Some(pl) => within(w, pl.jur, jur),
        None => jur == w.polity.town,
    }
}

/// Is this person among those `jur`'s duties, levies, transfers and statuses reach? (See `law::subject_to`.)
pub(crate) fn subject(w: &World, p: PersonId, jur: JurId) -> bool { super::subject_to(w, p, jur) }

/// The jurisdiction a statute (possibly still a draft) belongs to.
pub(crate) fn resolve_jur(w: &World, s: &Statute) -> JurId {
    let name = s.jurisdiction.trim();
    if !name.is_empty() {
        if let Some(j) = w.polity.jur_by_name(name) { return j; }
    }
    // No name: keep a jurisdiction set in code (a district body's own bill), if it is a real, live one.
    if name.is_empty() && s.jur != JurId::default() && w.polity.jurisdictions.get(s.jur.ix()).is_some_and(|j| !j.dissolved) { return s.jur; }
    w.polity.town
}

pub(crate) fn jur_name(w: &World, jur: JurId) -> String {
    let n = w.polity.jur_name(jur);
    if n.is_empty() { if w.town_name.is_empty() { "the town".to_string() } else { w.town_name.clone() } } else { n.to_string() }
}

/// Present people subject to `jur`, in id order. Walks everyone: for the morning's business.
pub(crate) fn residents(w: &World, jur: JurId) -> Vec<PersonId> {
    let root = jur == w.polity.town;
    w.persons.iter().filter(|p| p.present && (root || subject(w, p.id, jur))).map(|p| p.id).collect()
}

/// Who receives money meant for `p`: themselves if adult, else whoever answers for their household.
pub(crate) fn payee_for(w: &World, p: PersonId) -> PersonId {
    if w.is_adult(p) { p } else { w.head_of(w.person(p).household).unwrap_or(p) }
}

/// Is this actor the player (in their own right, or as the townsperson they are living as)?
pub(crate) fn is_player(w: &World, a: crate::polity::Actor) -> bool {
    use crate::polity::Actor;
    match a {
        Actor::Player => true,
        Actor::Person(p) => w.polity.player.possessing == Some(p),
    }
}

/// Where a firm does business: its first site's place (or the town's heart).
pub(crate) fn firm_place(w: &World, f: FirmId) -> PlaceId {
    w.firms.get(f.ix()).and_then(|f| f.sites.first()).and_then(|b| w.buildings.get(b.ix())).map(|b| b.place).unwrap_or(w.map.heart)
}

/// Who answers for a firm in law: its manager, failing that whoever answers for its principal owner.
pub(crate) fn firm_person(w: &World, f: FirmId) -> Option<PersonId> {
    let firm = w.firms.get(f.ix())?;
    firm.manager.filter(|m| w.persons.get(m.ix()).is_some_and(|p| p.present)).or_else(|| w.answerable(firm.principal()))
}

/// A real, positive amount (false for zero, negatives and NaN).
pub(crate) fn positive(x: f32) -> bool { x > 0.0 }

/// Coins rendered for prose: whole numbers plainly, fractions to one or two places.
pub(crate) fn coins(x: f32) -> String {
    if (x - x.round()).abs() < 0.05 { format!("{}", x.round() as i64) } else if x.abs() >= 1.0 { format!("{x:.1}") } else { format!("{x:.2}") }
}

/// A rule runs on its period at the start of a day: daily, on the first day of the week, or on the first day of the year.
pub(crate) fn period_due(w: &World, period: Period) -> bool {
    match period {
        Period::Once => false,
        Period::Day => true,
        Period::Week => w.weekday() == 0,
        Period::Year => w.day().rem_euclid(DAYS_PER_YEAR as i32) == 0,
    }
}
pub(crate) fn period_days(period: Period) -> f32 {
    match period { Period::Once => DAYS_PER_YEAR as f32, Period::Day => 1.0, Period::Week => DAYS_PER_WEEK as f32, Period::Year => DAYS_PER_YEAR as f32 }
}

/// A clause's statute title, for diaries and the chronicle.
pub(crate) fn title_of(w: &World, sid: StatuteId) -> String { w.statute(sid).map(|s| s.title.clone()).unwrap_or_default() }
