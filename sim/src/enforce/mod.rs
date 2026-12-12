//! Enforcement and corruption: who notices an offence, who reports it, which
//! enforcer acts on it, who judges it and what is done about it - and who
//! pays whom to decide otherwise. Each link is a person deciding by their own
//! lights (see `crate::decide`), so a law is only as strong as the
//! willingness of the people asked to uphold it.
//!
//! STATUS: written. v1's module (`sim/legacy/enforce/`) is ported and generalised to the new space, the
//! world's magic and buying any official. Layout:
//!  * `units`       - squads: who serves, who is on duty where, postings, pay by results, oversight, force;
//!  * `instruments` - informer rewards, checkpoints, registers, searches, watch-posts, inspectors; the cache;
//!  * `detect`      - who could see an act and how likely they are to notice; what an offender expects;
//!    the paper trail; how disorderly a district is;
//!  * `chain`       - the real chain: witnesses, reports, the enforcer's choice, false charges;
//!  * `court`       - summary judgment, judges, juries drawn from the district, benches; process rights;
//!  * `punish`      - carrying out sanctions against persons, households and firms; jail; pardons;
//!  * `bribe`       - the one door through which any official discretion is bought.
//!
//! What this module owns
//! ---------------------
//!  * `Polity::squads` and `Polity::instruments` (`apply_unit`, `apply_instrument`, `disband`);
//!  * `Person::{convictions, jailed_until, sterile}`, `Person::legal`; `World::enforce`.
//!
//! How the pieces meet
//! -------------------
//!  * **A watch is an agency.** Its people are the staff of an agency firm (`public::found_agency` made it;
//!    `economy` hires and pays them their hourly wage like anyone, on the terms `shift_terms` gives). What is
//!    particular to a watch is here: where each is posted and when (`post_for`, which `life` obeys with
//!    `Activity::Patrol` while `World::shift_at` has them at the squad's engagement), and the extras of their pay
//!    scheme - fine shares, bounties, quota penalties - settled each morning through `law::pay_income` from the
//!    jurisdiction's treasury. Off shift they are townspeople like any other and may hold other engagements.
//!  * **Seeing.** Who can see an act: those at the same place (`World::people_at`), and for an act out of doors
//!    those passing in the district's street; in a home, those inside and the household. Each notices with a
//!    chance that falls in a crowd and at night out of doors, rises for a watchman on duty, for a known offender,
//!    for a victim who keeps up their safety practices and owns what guards a house, and is multiplied by
//!    `public::effect_at(.., Watch)` and by any `Effect::Watch` the offender's or the victim's household holds (a
//!    charm that hides its wearer). `Capability::Watching` sharpens watchmen, watch-posts, checks and searches.
//!    Paper offences surface through clerks and registers, scaled by `Capability::Records`; `Capability::Word`
//!    speeds a report to the watch. Witnesses are bounded by constants (`detect::MAX_SEEN`, `MAX_PASSING`).
//!  * **Offences come from `law`** (`law::attempt`, `law::duty_outcome`, `law::price_breach`, audits) and from
//!    `economy` for a firm's conduct (`report_firm_offence`). They call `detection_chance` to learn what the
//!    offender expects, and `report_offence` when the thing is done. `chance_seen` is the plainer question
//!    ("would anyone see me here, now?") for acts no statute forbids, and `disorder_at` / `disorder_of` is the
//!    measure of local crime that `life`'s security part and `housing`'s choice of district read.
//!  * **A wrong found out later.** A theft nobody told of at the time waits to be found by the one wronged (or
//!    their household) when they next come to where it was done (`chain::discover`). They go to the watch or not as
//!    any witness decides (`decide::would_report_unknown`: their loss counted, the unknown thief cared for as a
//!    stranger); the watch then asks those who saw it and those who may have marked the offender about
//!    (`detect::seen_near`). Nobody names them: the inquiry comes to nothing. A thief reckons with this route too
//!    (`detection_chance_wronging`).
//!  * **A court that cannot sit** (its judge's office unfilled, its bench empty) acquits nobody: the charge waits on
//!    the docket (`chain::sit`, hourly), the accused held meanwhile only where more than a fine could follow and no
//!    right forbids it, and then for a week at most; days held count against the sentence.
//!  * **Punishment** moves coin only through `law::treasury_collect` (fines) and `law::pay_income` (shares,
//!    rewards); jail is `jail` here plus `life::hold`; exile and execution are `demography::banish` / `die`
//!    (the banished stay in the world, at its edge);
//!    confiscation of goods is `economy::take_stock` / `take_firm_stock`, of land `housing::convey`; a firm whose
//!    sentence is exile loses its premises in that jurisdiction, one whose sentence is death is wound up
//!    (`economy::close_firm`). `law::emit(Conviction)`. A `Right` with `Protection::Process` caps what a court
//!    of the wrong kind may give at a fine.
//!  * **Any official discretion can be bought.** `offer_bribe` is the one door: wherever a person in an office or
//!    an agency decides something another stands to gain or lose by - an arrest, a verdict, a permit, a licence,
//!    an assessment, an inspection, a contract, a vote - the module where that decision is made calls it before
//!    the official decides. Anti-corruption law is ordinary law: a ban on `Action::Bribe` (which `offer_bribe`
//!    puts to `law::attempt` for the payer) or on `Action::TakeBribe` (put to `law::attempt` for an official
//!    minded to take), and inspectors (agencies with an `inspect` task) who raise the chance
//!    of being found out (`supervision`).
//!
//! Cost: `on_slot` is bounded by cases pending, prisoners due, checkpoints manned and (once an hour) the
//! number of enforcers - never by population. See `tests` and `sim/tests/enforce.rs` for the measurements.
use crate::polity::{Instrument, Squad};
use crate::statute::*;
use crate::types::*;
use serde::{Deserialize, Serialize};

mod bribe;
mod chain;
mod court;
mod detect;
mod instruments;
mod punish;
#[cfg(test)]
mod tests;
mod units;

pub use chain::{Case, Docketed, Loss};
pub use instruments::Cache;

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
    // enforce (v2):
    /// Offences someone (a townsperson, a watchman, a post) noticed.
    pub noticed: u32,
    /// Offenders stopped in the act.
    pub stopped: u32,
    /// Bribes offered, and offered and refused.
    pub offered: u32,
    pub refused: u32,
    /// Officials found out in taking a bribe, a false charge or looking away.
    pub exposed: u32,
    /// Charges put off because the court could not sit.
    pub adjourned: u32,
    /// Losses found by those who bore them (whether or not they went to the watch).
    pub discovered: u32,
    /// Losses reported whose offender the watch could not find out.
    pub unsolved: u32,
}

/// A commander's order to a squad: stand here until further notice.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Directive {
    pub squad: SquadId,
    pub place: PlaceId,
    /// Absolute slot at which the order lapses.
    pub until: u32,
}

/// What is known of order in one district (indexed by `JurId`). Counted as things happen; smoothed nightly.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Local {
    /// Today: offences done here, those noticed by anyone, wrongs with a victim (thefts and the like, forbidden or not), punishments.
    pub offences: u32,
    pub noticed: u32,
    pub thefts: u32,
    pub punished: u32,
    /// Households living here, as of this morning.
    pub residents: u32,
    /// Noticed offences and wrongs per resident household per day, smoothed over about a week.
    pub rate: f32,
    /// Watchmen on duty here at the last hourly count.
    pub watch: u16,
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
    // enforce (v2):
    /// Reports waiting for an enforcer to act on them (each carries the slot it reaches the watch).
    pub pending: Vec<Case>,
    /// Offences nobody acted on that may still come to light: what was done behind closed doors lately (searches)
    /// and goods carried today (checkpoints). Capped.
    pub latent: Vec<Case>,
    /// Look-up tables over the statute book, the instruments and the places (see `instruments::Cache`).
    pub cache: Cache,
    /// By district (`JurId`): see `Local`.
    pub local: Vec<Local>,
    /// Watchmen standing at each place at the last hourly count (by `PlaceId`): what postings spread over.
    pub cover: Vec<u8>,
    /// The earliest slot at which a prisoner is due out (0 = none held).
    pub next_release: u32,
    /// Whose turn it is to sit on a bench, by body.
    pub bench_turn: Vec<(BodyId, u32)>,
    /// The day whose tally `today` holds (`turn_over`).
    pub turned: Option<i32>,
    /// Charges waiting for a court that cannot sit yet (`chain::sit`).
    pub docket: Vec<chain::Docketed>,
    /// Wrongs done behind their victims' backs that nobody told of, waiting to be found (`chain::discover`).
    pub losses: Vec<chain::Loss>,
    /// A bribe is being negotiated: no other is opened inside it. Never true between calls.
    #[serde(skip)]
    pub bribing: bool,
    /// How deep the chain has called itself (a bribe reported, a duty to inform): bounded.
    #[serde(skip)]
    pub depth: u8,
    // integration:
    /// The law is weighing a bribe's offer (`bribe::negotiate`): a breach it reports is held back, not put to the
    /// chain; the negotiation pursues the offer once, when it knows what came of it. Never true between calls.
    #[serde(skip)]
    pub holding_offer: bool,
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
    // enforce (v2):
    /// The checkpoint they were last checked at, and the day.
    pub checked: Option<(PlaceId, i32)>,
    /// The last day on which being stopped by the watch went in their diary.
    pub stopped_day: Option<i32>,
    /// Bribes they have offered, and times they were found out in office.
    pub bribes_offered: u32,
    pub exposed: u32,
    /// The jurisdiction they have been banished from (`demography::banish`): they may neither dwell nor go
    /// anywhere within it but its gates.
    pub banished: Option<JurId>,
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
/// same parts as the real chain (enforcers on duty where the act happens, people around who would notice and report
/// it, watch-posts, checkpoints, searches, registers and clerks for paper offences, what the place is served by,
/// the court's readiness to convict), with the dice replaced by their odds (`decide::*_propensity`). Bounded:
/// at most `detect::MAX_SEEN + detect::MAX_PASSING` witnesses and a handful of enforcers are asked. REAL.
pub fn detection_chance(w: &World, offender: PersonId, sid: StatuteId, place: PlaceId, trail: Trail) -> f32 { detect::detection_chance(w, offender, sid, place, trail, None) }
/// As `detection_chance`, for a wrong done to someone (`wronged`: who, and what they would lose): also the chance
/// that they find it out afterwards, go to the watch, and that someone the watch asks can name the offender - the
/// route by which a theft nobody saw comes home to its thief (`chain::discover`). REAL.
pub fn detection_chance_wronging(w: &World, offender: PersonId, sid: StatuteId, place: PlaceId, trail: Trail, wronged: Option<(PersonId, f32)>) -> f32 { detect::detection_chance(w, offender, sid, place, trail, wronged) }

/// The chance that anyone at all notices an act here and now, whatever they would then do about it: the plain
/// question for an act no statute forbids (a theft where theft is no crime, a quiet word in a corner). `victim`
/// is whoever it is done to, if anyone (their precautions count). Bounded like `detection_chance`. REAL.
pub fn chance_seen(w: &World, offender: PersonId, place: PlaceId, trail: Trail, victim: Option<PersonId>) -> f32 { detect::chance_seen(w, offender, place, trail, victim) }

/// An offence has happened. Run the chain: who was present and noticed it; whether a watchman on duty there acts
/// (`decide::would_enforce`, with the squad's incentives and supervision) and so stops it; otherwise whether any
/// who noticed report it (`decide::would_report`, with informer rewards; the victim first), the report reaching
/// the watch as fast as word travels; whether a bribe changes hands (`offer_bribe`); then the court of the
/// jurisdiction (summary, judge, jury or bench: `decide::would_convict`); then `punish`. Returns true if the
/// offender was stopped in the act (so the act itself did not go ahead). REAL.
pub fn report_offence(w: &mut World, off: Offence) -> bool {
    if w.enforce.holding_offer { return false; }
    chain::report_offence(w, off, None)
}

/// As `report_offence`, for something a firm did (a plan's quota missed, a price rule or a zone broken, a
/// nuisance): `off.offender` is whoever the statute's `who` makes answer for it (the manager, an owner), and the
/// sanction falls on the firm where it can - the fine on its till first, confiscation on its stock and premises,
/// exile as the loss of its premises in the jurisdiction, death as its winding up - and on the person for the rest
/// (jail, marks of status). REAL.
pub fn report_firm_offence(w: &mut World, firm: FirmId, off: Offence) -> bool { chain::report_offence(w, off, Some(firm)) }

/// Carry out a sanction on a person under a statute: fine (to the jurisdiction's treasury, less shares and
/// rewards; on the whole household if `collective`), jail, confiscation, exile, execution, status changes,
/// sterilisation. Writes diaries, adds to `Felt::punished`, touches the kin and friends of the punished, counts
/// it, `law::emit(Conviction)`. `by` is the enforcer who brought the case, if any. Also the door for
/// `statute::Effect::Punish`: punishment with no court, so a `Process` right caps it at a fine. REAL.
pub fn punish(w: &mut World, p: PersonId, sid: StatuteId, sanction: &Sanction, fine: f32, reason: &str, by: Option<PersonId>) {
    instruments::refresh(w, false);
    let jur = w.statute(sid).map(|s| s.jur).unwrap_or(w.polity.town);
    let (sanction, fine) = court::within_rights(w, jur, &CourtMode::Summary, sanction, fine);
    punish::carry_out(w, p, sid, &sanction, fine, reason, by, 0.0, false, None);
}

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
    per.legal.post = None;
    let until = per.jailed_until.unwrap_or(until);
    if !w.enforce.prisoners.contains(&p) { w.enforce.prisoners.push(p); }
    if w.enforce.next_release == 0 || until < w.enforce.next_release { w.enforce.next_release = until; }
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

/// Someone holding the power of pardon in the jurisdiction (`Power::Pardon`) frees a prisoner and cancels the rest
/// of the sentence. False if they hold no such power there or the person is not held. REAL.
pub fn pardon(w: &mut World, by: crate::polity::Actor, p: PersonId, jur: JurId) -> bool { punish::pardon(w, by, p, jur) }

/// Something was taken without being paid for. Counted whether or not a statute forbids it. REAL.
pub fn note_theft(w: &mut World) { w.enforce.today.thefts += 1; }

/// As `note_theft`, saying where and from whom: the district's disorder counts it, and the victim feels it
/// (`Felt::victimized`). For thefts no statute forbids (a forbidden one comes through `report_offence`, which
/// counts it itself). REAL.
pub fn note_theft_at(w: &mut World, place: PlaceId, victim: Option<PersonId>, value: f32) { detect::note_theft_at(w, place, victim, value) }

/// How disorderly the district around a place is, 0 (calm) .. 1 (lawless): offences noticed and thefts per
/// household living there, smoothed over about a week. What `life`'s security part and `housing`'s choice of
/// where to live read. O(1). REAL.
pub fn disorder_at(w: &World, place: PlaceId) -> f32 { detect::disorder_of(w, w.jur_of_place(place)) }
/// As `disorder_at`, for a district. REAL.
pub fn disorder_of(w: &World, jur: JurId) -> f32 { detect::disorder_of(w, jur) }
/// Watchmen on duty in a district at the last hourly count: what someone deciding where to live or walk can see. O(1). REAL.
pub fn watch_in(w: &World, jur: JurId) -> u32 { w.enforce.local.get(jur.ix()).map(|l| l.watch as u32).unwrap_or(0) }

// ------------------------------------------------------------ buying officials

/// Someone stands to gain `stake` coins if `official` decides their way (lets an offence pass, grants a permit,
/// scores an assessment kindly, lets a contract, finds for them, votes as asked). Would they offer, and would the
/// official take? Both decide by `decide.rs`: the payer by `decide::would_bribe` and `decide::bribe_offer`
/// (after `law::attempt(Bribe)` if bribery is banned - a ban they may break like any other); the official by
/// `decide::would_take_bribe` (the sum, the chance inspectors or a superior find out, what that would cost
/// them, how bound they feel by the rule `sid` they would be bending). If taken, the coin moves from the payer's
/// household to the official's (`World::transfer`: it is not income anyone declares), the day's tally and the
/// statute's `bribes` count it, and both remember. The caller then decides the matter the payer's way.
/// Afterwards the exchange may be found out like any other act: inspectors (an official found out is dismissed
/// from the state's service and forfeits the sum) and, where a statute bans bribery, the payer's offence goes
/// through the chain. REAL.
pub fn offer_bribe(w: &mut World, payer: PersonId, official: PersonId, stake: f32, sid: Option<StatuteId>, what: &str) -> Bribe { bribe::offer(w, payer, official, stake, sid, what) }

/// The chance that an official who bends a rule in `jur` is found out by inspectors or by whoever commands
/// them: what `offer_bribe` and the enforcers' own choices reckon with. REAL.
pub fn supervision(w: &World, official: PersonId, jur: JurId) -> f32 { units::supervision(w, official, jur) }

// ------------------------------------------------------------ institutions

/// Create or replace (by name) an enforcement unit of `jur`, backed by the agency firm `firm` (from
/// `public::found_agency` with `AgencyDef::from_unit`). Called by `law::enact`. REAL (the record).
pub fn apply_unit(w: &mut World, jur: JurId, def: &UnitDef, firm: FirmId, source: Option<StatuteId>) -> SquadId {
    w.enforce.cache.sig = 0;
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
    w.enforce.cache.sig = 0;
}

/// Disband a squad by name (its agency is dissolved by `public::dissolve_agency`, which the caller also calls).
/// True if one was found. REAL.
pub fn disband(w: &mut World, name: &str) -> bool {
    let Some(id) = w.polity.squad_by_name(name) else { return false };
    w.polity.squads[id.ix()].disbanded = true;
    w.enforce.directed.retain(|d| d.squad != id);
    w.enforce.cache.sig = 0;
    true
}

/// A commander's order: the named squad keeps this post for so many days. The caller checks that whoever gives
/// the order holds command (`Power::Command` in the squad's jurisdiction). False if there is no such squad or place. REAL.
pub fn direct(w: &mut World, squad: &str, place: PlaceId, days: f32) -> bool {
    let Some(id) = w.polity.squad_by_name(squad) else { return false };
    if place.ix() >= w.places.len() { return false; }
    let until = w.slot + (days.clamp(0.0, 365.0) * SLOTS_PER_DAY as f32) as u32;
    w.enforce.directed.retain(|d| d.squad != id);
    w.enforce.directed.push(Directive { squad: id, place, until });
    // Those on shift take up the new post at their next posting.
    if let Some(f) = w.firms.get(w.polity.squads[id.ix()].firm.ix()) {
        for e in f.staff.clone() { if let Some(p) = w.persons.get_mut(e.ix()) { p.legal.post_until = 0; } }
    }
    true
}

// ------------------------------------------------------------ who the enforcers are

/// The squad a person serves in, if any (through their engagements: bounded by those). REAL.
pub fn squad_of(w: &World, p: PersonId) -> Option<SquadId> {
    w.get_person(p)?.jobs.iter().find_map(|e| w.polity.squad_of_firm(e.firm).map(|s| s.id))
}
/// May this person be taken on by this watch? (`UnitDef::eligibility`, person scope; `economy::qualifies` asks.)
/// True for a firm that is no watch. REAL.
pub fn eligible_for(w: &World, firm: FirmId, p: PersonId) -> bool {
    if p.ix() >= w.persons.len() { return false; }
    match w.polity.squad_of_firm(firm) { Some(s) => crate::scope::person_bool(w, &s.def.eligibility, p, true), None => true }
}
/// The terms a watch offers the next hand it takes on, by its shift rule (`UnitDef::shift`): day, evening or night
/// stints of eight hours, a split watch alternating day and evening between its people, each resting one day in
/// seven in turn so the squad is never all at home. `economy` engages a watch's hands on these. None for a firm
/// that is no watch. REAL.
pub fn shift_terms(w: &World, firm: FirmId) -> Option<Terms> { units::shift_terms(w, firm) }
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
    let mut out: Vec<PersonId> = w.polity.agencies.iter().filter(|a| !a.dissolved && w.polity.within(jur, a.jur) && a.def.has_task(f)).filter_map(|a| w.firms.get(a.firm.ix())).flat_map(|x| x.staff.iter().copied()).filter(|p| w.persons.get(p.ix()).is_some_and(|q| q.present && q.jailed_until.is_none())).collect();
    out.sort_unstable();
    out.dedup();
    out
}
/// Enforcers of squads whose writ runs at `place` and who are standing there on duty now. Bounded by those at the place. REAL.
pub fn on_duty_at(w: &World, place: PlaceId) -> Vec<PersonId> { units::on_duty_at(w, place) }
/// Where an enforcer on shift should be standing now (their squad's posting for this stretch), if on shift: the
/// squad's posts (`UnitDef::posts`, place scope; the public places of its jurisdiction if none are named), weighed
/// by the crowd there, offences lately reported there, the district's disorder, checkpoints to man and a
/// commander's orders, and spread so that the squad does not bunch. `life` walks them there with
/// `Activity::Patrol` until `Person::legal.post_until` or the shift's end. REAL.
pub fn post_for(w: &mut World, enforcer: PersonId) -> Option<PlaceId> { units::post_for(w, enforcer) }
/// The armed force an enforcer brings to a confrontation: arms (`UnitDef::armed`, `Capability::Arms`), what their
/// household or their squad's armoury holds that counts in a fight (goods with `Effect::Might`), and whatever is
/// on them (`Person::might`). What risings are weighed against; anyone else counts at their bare might. REAL.
pub fn force_of(w: &World, enforcer: PersonId) -> f32 { units::force_of(w, enforcer) }
/// The register (if one is kept) in which an offence against this clause would show. REAL.
pub fn register_of(w: &World, sid: StatuteId, clause: usize) -> Option<Register> { detect::register_of(w, sid, clause) }
/// The chance a hole in the books of `jur` is noticed in a week: clerks for the people they have to cover, the
/// register if one of that kind is kept, `Capability::Records`. REAL.
pub fn paper_chance(w: &World, jur: JurId, register: Option<Register>) -> f32 { detect::paper_chance(w, jur, register) }

// ------------------------------------------------------------ time

/// The day's tally begins: yesterday's is set aside. First thing in the day, before anything the morning does can
/// be counted (the law's weekly audits find offences before `start_of_day` runs), so that each day's tally holds
/// all of that day and `stats::count_day` reads it whole. Once a day: `start_of_day` calls it too, and it does
/// nothing if the day's tally has already begun.
pub fn turn_over(w: &mut World) {
    let day = w.day();
    if w.enforce.turned == Some(day) { return; }
    w.enforce.turned = Some(day);
    w.enforce.yesterday = std::mem::take(&mut w.enforce.today);
}

/// Morning: yesterday's tally is set aside (if `turn_over` has not already); the look-up tables are refreshed; prisoners are fed and those due go
/// free; squads' pay extras are settled (quotas weekly); those no longer eligible are let go; homes are searched;
/// what can no longer be found is forgotten; districts' disorder is reckoned. May walk households once.
pub fn start_of_day(w: &mut World) {
    turn_over(w);
    let slot = w.slot;
    w.enforce.directed.retain(|d| d.until > slot);
    instruments::refresh(w, true);
    detect::morning(w);
    punish::morning(w);
    units::morning(w);
    chain::forget(w);
    instruments::run_searches(w);
}
/// Every slot: prisoners due out; reports waiting to be acted on; checkpoints manned (people at those places,
/// bounded); once an hour where the watch stands and what that does for those around them; every two hours,
/// in squads paid by results, whether anyone is charged for nothing. Bounded by events and enforcers.
pub fn on_slot(w: &mut World) {
    instruments::refresh(w, false);
    if w.enforce.next_release != 0 && w.slot >= w.enforce.next_release { punish::releases(w); }
    if !w.enforce.losses.is_empty() { chain::discover(w); }
    if !w.enforce.pending.is_empty() { chain::resolve_pending(w); }
    if !w.enforce.docket.is_empty() && w.slot.is_multiple_of(SLOTS_PER_HOUR) { chain::sit(w); }
    if w.polity.squads.iter().all(|s| s.disbanded) { return; }
    if w.enforce.cache.any_checkpoint { instruments::man_checkpoints(w); }
    if w.slot.is_multiple_of(SLOTS_PER_HOUR) { units::hourly(w); }
    if w.enforce.cache.by_results && w.slot % 8 == 5 { chain::consider_charges(w); }
}
