//! Enforcement and corruption: who notices an offence, who reports it, which
//! enforcer acts on it, who judges it and what is done about it - and who
//! pays whom to decide otherwise. Each link is a person deciding by their own
//! lights (see `crate::decide`), so a law is only as strong as the
//! willingness of the people asked to uphold it.
//!
//! STATUS: contract and skeleton. Bodies marked REAL already work; bodies
//! marked STUB do the least that is safe (nothing is detected, nobody is
//! punished). v1's implementation is in `sim/legacy/enforce/` and carries
//! over nearly whole: `units` (now squads, backed by agency firms),
//! `instruments`, `detect`, `chain`, `court`, `punish`, `money`.
//!
//! What this module owns
//! ---------------------
//!  * `Polity::squads` and `Polity::instruments` (`apply_unit`, `apply_instrument`, `disband`);
//!  * `Person::{convictions, jailed_until, sterile}`, `Person::legal`; `World::enforce`.
//!
//! How the pieces meet
//! -------------------
//!  * **A watch is an agency.** Its people are the staff of an agency firm (`public::found_agency` made it;
//!    `economy` hires and pays them their hourly wage like anyone). What is particular to a watch is here:
//!    where each is posted and when (`post_for`, which `life` obeys with `Activity::Patrol`), and the extras of
//!    their pay scheme - fine shares, bounties, quota penalties - settled each morning through
//!    `law::pay_income` from the jurisdiction's treasury.
//!  * **Seeing.** Who can see an act: those at the same place in the same slot (`World::people_at`; out of doors
//!    everyone there, in a home only the household and its guests), and the chance is scaled by
//!    `public::effect_at(.., Watch)` and `Capability::Watching`. Paper offences surface through clerks and
//!    registers, scaled by `Capability::Records`.
//!  * **Offences come from `law`** (`law::attempt`, `law::duty_outcome`, `law::price_breach`, audits) and from
//!    `economy` for a firm's conduct. They call `detection_chance` to learn what the offender expects, and
//!    `report_offence` when the thing is done.
//!  * **Punishment** moves coin only through `law::treasury_collect` (fines) and `law::pay_income` (shares,
//!    rewards); jail is `jail` here plus `life::hold`; exile and execution are `demography::depart` / `die`;
//!    confiscation of goods is `economy::take_stock`, of land `housing::convey`. `law::emit(Conviction)`.
//!  * **Any official discretion can be bought.** `offer_bribe` is the one door: wherever a person in an office or
//!    an agency decides something another stands to gain or lose by - an arrest, a verdict, a permit, a licence,
//!    an assessment, an inspection, a contract, a vote - the module where that decision is made calls it before
//!    the official decides. Anti-corruption law is ordinary law: a ban on `Action::Bribe` (which `offer_bribe`
//!    puts to `law::attempt` for the payer), and instruments (inspectors) that raise the chance of being found out.
//!
//! Cost: `on_slot` must be bounded by cases pending and posts changing, never by population.
use crate::polity::{Instrument, Squad};
use crate::statute::*;
use crate::types::*;
use serde::{Deserialize, Serialize};

/// What enforcement did in one day.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Tally {
    /// Offences handed to `report_offence`.
    pub offences: u32,
    /// Offences someone told the watch about.
    pub reports: u32,
    pub punished: u32,
    pub acquitted: u32,
    /// Bribes that changed hands, for whatever favour.
    pub bribes: u32,
    /// Times an enforcer or clerk saw an offence and let it pass.
    pub ignored: u32,
    /// Charges brought against people who had done nothing.
    pub false_charges: u32,
    pub searches: u32,
    pub checks: u32,
    /// Coins taken in fines and forfeits.
    pub fines: f32,
    /// Things taken without paying, whether or not any rule forbade it (told to us through `note_theft`).
    pub thefts: u32,
}

/// A commander's order to a squad: stand here until further notice.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Directive {
    pub squad: SquadId,
    pub place: PlaceId,
    /// Absolute slot at which the order lapses.
    pub until: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EnforceState {
    /// Where offences were lately reported or stopped: (place, slot).
    pub hot: Vec<(PlaceId, u32)>,
    pub directed: Vec<Directive>,
    pub prisoners: Vec<PersonId>,
    pub today: Tally,
    pub yesterday: Tally,
}

/// Per-person state: for enforcers, their tally toward quotas and so on. Extend freely.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LegalState {
    /// Convictions this enforcer has brought since the week began.
    pub cases_week: u32,
    /// Bounties and fine shares earned and not yet paid (settled each morning).
    pub bonus_due: f32,
    pub bribes_taken: u32,
    /// Charges they brought against people who had done nothing.
    pub false_charges: u32,
    /// Times a superior caught them looking away.
    pub reprimands: u32,
    /// Where they are posted for this stretch of their shift, and until when.
    pub post: Option<PlaceId>,
    pub post_until: u32,
    /// Slot at which their present spell in jail began.
    pub jailed_since: Option<u32>,
    /// The statute they were last charged under, and the day.
    pub last_charge: Option<(StatuteId, i32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trail {
    /// Done in the open: seen by whoever is there.
    Seen,
    /// Done behind closed doors: seen only by those present inside, found by searches.
    Private,
    /// Leaves no witness but a hole in the books: found by clerks and registers.
    Paper,
}

/// An offence that has just been committed.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Offence {
    pub offender: PersonId,
    pub statute: StatuteId,
    pub clause: usize,
    pub place: PlaceId,
    pub trail: Trail,
    /// What the offender gained, in coins.
    pub gain: f32,
    /// Value of goods or property involved (for confiscation and fines that depend on it).
    pub stake: f32,
    /// What they did, in words for a diary or a charge sheet ("selling above the ceiling", "being out after curfew").
    pub what: String,
    /// The sanction the clause prescribes, with the fine already evaluated.
    pub sanction: Sanction,
    pub fine: f32,
    /// Someone directly harmed (the robbed stallholder), who has their own reasons to report.
    pub victim: Option<PersonId>,
    /// For paper offences: how plainly the books show it, as a multiple of the ordinary chance that a clerk
    /// notices (1 = ordinary). Whoever asks `detection_chance` about such an offence scales the answer by the same number.
    #[serde(default = "one")]
    pub exposure: f32,
}
fn one() -> f32 { 1.0 }

/// How an offer to someone in office came out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bribe {
    /// The gainer did not think it worth offering (or would not, or could not pay).
    NotOffered,
    /// Offered and turned down. (The official may now also have a ban on bribery to report.)
    Refused,
    /// Taken: so many coins changed hands, and the official decides the gainer's way.
    Taken(f32),
}
impl Bribe {
    pub fn bought(self) -> bool { matches!(self, Bribe::Taken(_)) }
}

// ------------------------------------------------------------ the chain

/// The chance, as the would-be offender sees it, that doing this here and now leads to punishment: built from the
/// same parts as the real chain (enforcers on duty where the act happens, people around who would report it,
/// watchposts, checkpoints, registers and clerks for paper offences, what the place is served by, the court's
/// readiness to convict), with the dice replaced by their odds (`decide::*_propensity`). STUB: 0.
pub fn detection_chance(_w: &World, _offender: PersonId, _sid: StatuteId, _place: PlaceId, _trail: Trail) -> f32 { 0.0 }

/// An offence has happened. Run the chain: who was present and saw it; whether any of them reports
/// (`decide::would_report`, with informer rewards); whether an enforcer whose writ runs there acts
/// (`decide::would_enforce`, with the squad's incentives and supervision); whether a bribe changes hands
/// (`offer_bribe`); then the court of the jurisdiction (summary, judge, jury or bench: `decide::would_convict`);
/// then `punish`. Returns true if the offender was stopped in the act (so the act itself did not go ahead).
/// STUB: counts it; nobody sees.
pub fn report_offence(w: &mut World, off: Offence) -> bool {
    w.enforce.today.offences += 1;
    if let Some(s) = w.statute_mut(off.statute) { s.stats.offences += 1; s.stats.today_offences += 1; }
    false
}

/// Carry out a sanction on a person under a statute: fine (to the jurisdiction's treasury, less shares and
/// rewards; on the whole household if `collective`), jail, confiscation, exile, execution, status changes,
/// sterilisation. Writes diaries, adds to `Felt::punished`, touches the kin and friends of the punished, counts
/// it, `law::emit(Conviction)`. `by` is the enforcer who brought the case, if any. Also the door for
/// `statute::Effect::Punish`. STUB: nothing is done.
pub fn punish(_w: &mut World, _p: PersonId, _sid: StatuteId, _sanction: &Sanction, _fine: f32, _reason: &str, _by: Option<PersonId>) {}

/// Lock a person up for so many days: they are marched to the lock-up of the jurisdiction (a hall of the landmark
/// watch-house type that it owns; failing one, they are held where they stand) and kept there (`life::hold`,
/// `Activity::Jailed`). Their engagements are theirs to lose by absence, not ended here. REAL.
pub fn jail(w: &mut World, p: PersonId, days: f32, jur: JurId) {
    if p.ix() >= w.persons.len() || !w.persons[p.ix()].present || days <= 0.0 { return; }
    let until = w.slot + ((days * SLOTS_PER_DAY as f32).round() as u32).max(1);
    let lockup = lockup_of(w, jur);
    if let Some(place) = lockup { w.set_loc(p, place); }
    let slot = w.slot;
    let per = &mut w.persons[p.ix()];
    per.jailed_until = Some(per.jailed_until.map_or(until, |u| u.max(until)));
    if per.legal.jailed_since.is_none() { per.legal.jailed_since = Some(slot); }
    let until = per.jailed_until.unwrap_or(until);
    if !w.enforce.prisoners.contains(&p) { w.enforce.prisoners.push(p); }
    let doing = lockup.map(|pl| format!("Locked in {}", w.place(pl).name)).unwrap_or_else(|| "Held under guard".to_string());
    crate::life::hold(w, p, Activity::Jailed, until, &doing);
}
/// The lock-up a jurisdiction uses: a standing building of the landmark watch-house type owned by it or by a
/// jurisdiction above it. Walks the state's own holdings only.
fn lockup_of(w: &World, jur: JurId) -> Option<PlaceId> {
    let kind = w.codex.landmarks.watch_house;
    w.polity.chain(jur).into_iter().find_map(|j| w.polity.jurisdictions.get(j.ix())?.holdings.buildings.iter().filter_map(|b| w.buildings.get(b.ix())).find(|b| b.standing && b.kind == kind).map(|b| b.place))
}

/// Free a prisoner (end of sentence, pardon, jailbreak): they choose for themselves again from the next slot. REAL.
pub fn release(w: &mut World, p: PersonId, why: &str) {
    let Some(per) = w.persons.get_mut(p.ix()) else { return };
    if per.jailed_until.is_none() { return; }
    per.jailed_until = None;
    per.legal.jailed_since = None;
    w.enforce.prisoners.retain(|x| *x != p);
    w.note(p, "law", format!("Released: {why}."));
    crate::life::interrupt(w, p);
}

/// Something was taken without being paid for. Counted whether or not a statute forbids it. REAL.
pub fn note_theft(w: &mut World) { w.enforce.today.thefts += 1; }

// ------------------------------------------------------------ buying officials

/// Someone stands to gain `stake` coins if `official` decides their way (lets an offence pass, grants a permit,
/// scores an assessment kindly, lets a contract, finds for them, votes as asked). Would they offer, and would the
/// official take? Both decide by `decide.rs`: the payer by `decide::would_bribe` and `decide::bribe_offer`
/// (after `law::attempt(Bribe)` if bribery is banned - a ban they may break like any other); the official by
/// `decide::would_take_bribe` (the sum, the chance inspectors or a superior find out, what that would cost
/// them, how bound they feel by the rule `sid` they would be bending). If taken, the coin moves from the payer's
/// household to the official's (`World::transfer`: it is not income anyone declares), the day's tally and the
/// statute's `bribes` count it, and both remember. The caller then decides the matter the payer's way.
/// STUB: nobody offers.
pub fn offer_bribe(_w: &mut World, _payer: PersonId, _official: PersonId, _stake: f32, _sid: Option<StatuteId>, _what: &str) -> Bribe { Bribe::NotOffered }

/// The chance that an official who bends a rule in `jur` is found out by inspectors or by whoever commands
/// them: what `offer_bribe` and the enforcers' own choices reckon with. STUB: 0.
pub fn supervision(_w: &World, _official: PersonId, _jur: JurId) -> f32 { 0.0 }

// ------------------------------------------------------------ institutions

/// Create or replace (by name) an enforcement unit of `jur`, backed by the agency firm `firm` (from
/// `public::found_agency` with `AgencyDef::from_unit`). Called by `law::enact`. REAL (the record).
pub fn apply_unit(w: &mut World, jur: JurId, def: &UnitDef, firm: FirmId, source: Option<StatuteId>) -> SquadId {
    if let Some(s) = w.polity.squads.iter_mut().find(|s| !s.disbanded && s.jur == jur && s.def.name.eq_ignore_ascii_case(def.name.trim())) {
        s.def = def.clone();
        s.firm = firm;
        return s.id;
    }
    let id = SquadId(w.polity.squads.len() as u32);
    w.polity.squads.push(Squad { id, jur, def: def.clone(), firm, disbanded: false, created_by: source });
    id
}

/// Switch an instrument of detection on or off in `jur` (replacing one of the same kind and label). Inspectors
/// are an agency with an `inspect` task: `law::enact` founds it. REAL (the record).
pub fn apply_instrument(w: &mut World, jur: JurId, def: &InstrumentDef, source: Option<StatuteId>) {
    let same = |a: &InstrumentDef| std::mem::discriminant(&a.kind) == std::mem::discriminant(&def.kind) && a.label == def.label;
    w.polity.instruments.retain(|i| !(i.jur == jur && same(&i.def)));
    if def.on { w.polity.instruments.push(Instrument { jur, def: def.clone(), created_by: source }); }
}

/// Disband a squad by name (its agency is dissolved by `public::dissolve_agency`, which the caller also calls).
/// True if one was found. REAL.
pub fn disband(w: &mut World, name: &str) -> bool {
    let Some(id) = w.polity.squad_by_name(name) else { return false };
    w.polity.squads[id.ix()].disbanded = true;
    w.enforce.directed.retain(|d| d.squad != id);
    true
}

/// A commander's order: the named squad keeps this post for so many days. The caller checks that whoever gives
/// the order holds command (`Power::Command` in the squad's jurisdiction). False if there is no such squad or place. REAL.
pub fn direct(w: &mut World, squad: &str, place: PlaceId, days: f32) -> bool {
    let Some(id) = w.polity.squad_by_name(squad) else { return false };
    if place.ix() >= w.places.len() { return false; }
    let until = w.slot + (days.max(0.0) * SLOTS_PER_DAY as f32) as u32;
    w.enforce.directed.retain(|d| d.squad != id);
    w.enforce.directed.push(Directive { squad: id, place, until });
    true
}

// ------------------------------------------------------------ who the enforcers are

/// The squad a person serves in, if any (through their engagements: bounded by those). REAL.
pub fn squad_of(w: &World, p: PersonId) -> Option<SquadId> {
    w.get_person(p)?.jobs.iter().find_map(|e| w.polity.squad_of_firm(e.firm).map(|s| s.id))
}
/// May this person be taken on by this watch? (`UnitDef::eligibility`; `economy::qualifies` asks.) STUB: yes.
pub fn eligible_for(_w: &World, _firm: FirmId, _p: PersonId) -> bool { true }
/// All enforcers on the payroll of `jur` and its descendants. Bounded by squads and their staff. REAL.
pub fn enforcers_of(w: &World, jur: JurId) -> Vec<PersonId> {
    let mut out: Vec<PersonId> = w.polity.squads.iter().filter(|s| !s.disbanded && w.polity.within(s.jur, jur)).filter_map(|s| w.firms.get(s.firm.ix())).flat_map(|f| f.staff.iter().copied()).collect();
    out.sort_unstable();
    out.dedup();
    out
}
/// Those who keep the registers and audit the taxes of `jur`: staff of agencies of `jur` or a jurisdiction above
/// it with a `clerk` task. REAL.
pub fn clerks_of(w: &World, jur: JurId) -> Vec<PersonId> { staff_with(w, jur, |t| matches!(t, Task::Clerk)) }
/// Those who watch the enforcers and officials of `jur`. REAL.
pub fn inspectors_of(w: &World, jur: JurId) -> Vec<PersonId> { staff_with(w, jur, |t| matches!(t, Task::Inspect)) }
fn staff_with(w: &World, jur: JurId, f: impl Fn(&Task) -> bool + Copy) -> Vec<PersonId> {
    let mut out: Vec<PersonId> = w.polity.agencies.iter().filter(|a| !a.dissolved && w.polity.within(jur, a.jur) && a.def.has_task(f)).filter_map(|a| w.firms.get(a.firm.ix())).flat_map(|x| x.staff.iter().copied()).collect();
    out.sort_unstable();
    out.dedup();
    out
}
/// Enforcers of squads whose writ runs at `place` and who are standing there on duty now. STUB: none.
pub fn on_duty_at(_w: &World, _place: PlaceId) -> Vec<PersonId> { Vec::new() }
/// Where an enforcer on shift should be standing now (their squad's posting for this hour), if on shift.
/// `life` walks them there with `Activity::Patrol`. STUB: nowhere.
pub fn post_for(_w: &mut World, _enforcer: PersonId) -> Option<PlaceId> { None }
/// The armed force an enforcer brings to a confrontation: arms (`UnitDef::armed`, `Capability::Arms`), and
/// whatever is on them (`Person::might`). What risings are weighed against. REAL in outline.
pub fn force_of(w: &World, enforcer: PersonId) -> f32 {
    let Some(per) = w.get_person(enforcer) else { return 0.0 };
    let armed = squad_of(w, enforcer).map(|s| w.polity.squads[s.ix()].def.armed).unwrap_or(false);
    (if armed { 2.0 + 0.5 * w.codex.level(crate::codex::Capability::Arms) as f32 } else { 1.0 }) * per.might(w.slot)
}
/// The register (if one is kept) in which an offence against this clause would show. STUB: none.
pub fn register_of(_w: &World, _sid: StatuteId, _clause: usize) -> Option<Register> { None }
/// The chance a hole in the books of `jur` is noticed in a week: clerks, the register, `Capability::Records`. STUB: 0.
pub fn paper_chance(_w: &World, _jur: JurId, _register: Option<Register>) -> f32 { 0.0 }

// ------------------------------------------------------------ time

/// Morning: yesterday's tally is set aside; squads' pay extras are settled; quotas; home searches; releases due
/// are left to the wheel (a prisoner's `until` is their release). STUB: turns the tally over.
pub fn start_of_day(w: &mut World) {
    w.enforce.yesterday = std::mem::take(&mut w.enforce.today);
    let slot = w.slot;
    w.enforce.directed.retain(|d| d.until > slot);
}
/// Every slot: reports waiting to be acted on; checkpoints and watchposts as people pass (driven by arrivals, not
/// by scanning). STUB.
pub fn on_slot(_w: &mut World) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    #[test]
    fn squads_and_instruments_are_kept_by_name() {
        let (mut w, t) = tiny_world();
        let def: UnitDef = serde_json::from_str(r#"{"name": "Night Watch", "staff": 2, "commander": "Sovereign"}"#).unwrap();
        let id = apply_unit(&mut w, TOWN, &def, t.agency, None);
        assert_eq!(apply_unit(&mut w, TOWN, &UnitDef { staff: 5, ..def.clone() }, t.agency, None), id);
        assert_eq!(w.polity.squads[id.ix()].def.staff, 5);
        assert_eq!(squad_of(&w, t.official), Some(id));
        assert_eq!(enforcers_of(&w, TOWN), w.firm(t.agency).staff.clone());
        assert!(force_of(&w, t.official) > force_of(&w, t.idle));
        assert!(direct(&mut w, "night watch", t.hall_place, 2.0) && !direct(&mut w, "no such", t.hall_place, 2.0));
        assert!(disband(&mut w, "Night Watch") && !disband(&mut w, "Night Watch"));
        assert!(enforcers_of(&w, TOWN).is_empty());
        let inst: InstrumentDef = serde_json::from_str(r#"{"kind": "registry", "of": "trade"}"#).unwrap();
        apply_instrument(&mut w, TOWN, &inst, None);
        apply_instrument(&mut w, TOWN, &inst, None);
        assert_eq!(w.polity.instruments.len(), 1);
        apply_instrument(&mut w, TOWN, &InstrumentDef { on: false, ..inst }, None);
        assert!(w.polity.instruments.is_empty());
    }

    #[test]
    fn jail_holds_and_release_frees() {
        let (mut w, t) = tiny_world();
        jail(&mut w, t.idle, 2.0, TOWN);
        let until = w.person(t.idle).jailed_until.unwrap();
        assert_eq!(until, w.slot + 2 * SLOTS_PER_DAY);
        assert_eq!(w.person(t.idle).activity, Activity::Jailed);
        assert_eq!(w.person(t.idle).until, until);
        assert_eq!(w.person(t.idle).loc, t.watch_place);
        release(&mut w, t.idle, "pardoned");
        assert!(w.person(t.idle).jailed_until.is_none() && w.enforce.prisoners.is_empty());
        assert_eq!(w.person(t.idle).until, w.slot + 1);
        assert!(check(&w).is_empty(), "{:?}", check(&w));
    }
}
