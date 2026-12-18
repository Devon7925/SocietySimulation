//! Agreements: promises between people to hand over goods or do work, now or later, on terms; and the memory of
//! how promises went, which is all that holds anyone to one.
//!
//! One kind of thing serves every use: someone (`by`) owes someone else (`to`) so much of a good (`good`, `qty`) on
//! a day (`due`). What the other side gave for it - food lent, a stint of work done, a roof over their heads - was
//! handed over when the agreement was made. A food loan is food now for food (any food: as much sustenance as
//! was promised) at the start of the next season (`lend_while_worth`); work for goods is a stint of another house's
//! making or gathering for what its head will hand over when it is done (`help_offer`, `helped`); a roof is a
//! household taken in for board a week (`would_host`, `seek_host`, `roofs_morning`). Each side agrees only where it
//! raises its own expected net present utility, by its own value function (`npu`) and its own beliefs. Nothing fixes
//! a term, a rate or a norm: the one who asks offers what the other would just take.
//!
//! When something falls due, the one who owes it keeps it, keeps it in part, or breaks it, whichever is worth more
//! to them (`settle`). Breaking costs nothing by any rule. The cost is what others make of it: the one wronged
//! remembers (`Memory`), and those close to them hear of it when they next keep company (`gossip`), each taking
//! what they hear as far as they are close to the teller. What someone remembers of another sets how far they
//! trust them (`trust`: promises kept against promises broken - whether, and on what terms, they will deal with
//! them) and how they regard them (`regard_by`: gifts given against promises broken - doing what one owes earns
//! trust, not admiration). How a person stands in the eyes of those they are close to (`circle`: their regard and
//! their trust) is in their value function, and their regard is part of their esteem (`life::wellbeing`), so the
//! futures price keeping a promise, being trusted and the standing a gift brings. Nobody counts on a promise
//! beyond what keeping it would be worth to the one who made it (`would_keep`). A person of whom nothing is
//! known is expected to do as promises and deeds in the futures went (`prior`, `prior_good`).
use crate::npu::{self, Holding, Larder, Outlook};
use crate::types::*;
use serde::{Deserialize, Serialize};

/// What an agreement was for (the promise itself is always goods owed).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Kind {
    /// Food lent, to be given back.
    #[default]
    Loan,
    /// A stint of work done for another house, for goods.
    Work,
    /// A household taken in under another's roof, for board.
    Roof,
}
pub const KINDS: [Kind; 3] = [Kind::Loan, Kind::Work, Kind::Roof];
impl Kind {
    pub fn name(self) -> &'static str { match self { Kind::Loan => "food lent", Kind::Work => "work for goods", Kind::Roof => "a roof for board" } }
}

/// A promise still to be kept: `by` owes `to` `qty` of `good` on day `due`.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Agreement {
    pub id: u32,
    pub kind: Kind,
    pub made: i32,
    pub by: PersonId,
    pub to: PersonId,
    pub due: i32,
    pub good: GoodId,
    pub qty: f32,
}

/// Agreements of a kind, as they went: made, fallen due, kept (in part, by the share handed over) and broken (by
/// the share not), and lapsed (one side gone before it fell due).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Tally { pub made: f32, pub due: f32, pub kept: f32, pub broken: f32, pub lapsed: f32 }

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AgreeState {
    pub open: Vec<Agreement>,
    pub next: u32,
    /// By kind (`KINDS`).
    pub tally: [Tally; 3],
    /// In a future only: promises fallen due there, and kept (in part, by the share), and gifts given (occasions),
    /// for `npu` to read.
    pub fut_kept: f64,
    pub fut_due: f64,
    pub fut_gave: f64,
    /// Promises broken (in the world itself, for reports; not saved).
    #[serde(skip)]
    pub breaks: Vec<Break>,
}

/// A promise broken (wholly or in part): who broke it, who was wronged, and how the wronged one's trust in them and
/// how they stand in their circle went with it.
#[derive(Clone, Copy, Debug)]
pub struct Break { pub day: i32, pub kind: Kind, pub who: PersonId, pub wronged: PersonId, pub share: f32, pub trust: (f32, f32), pub regard: (f32, f32) }

/// What one person remembers of another: promises kept and broken (by the share), and gifts given (occasions), as
/// they saw it themselves and as they heard it.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Record { pub who: PersonId, pub own: [f32; 3], pub heard: [f32; 3] }
const KEPT: usize = 0;
const BROKE: usize = 1;
const GAVE: usize = 2;
impl Record {
    fn sum(&self, k: usize) -> f32 { self.own[k] + self.heard[k] }
}

/// What a person remembers of others (by whom, in order), and how they stand in their own circle (`circle`: how
/// they are regarded and trusted there, kept as it changes).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory { pub of: Vec<Record>, pub regard: f32, pub trusted: f32 }
impl Memory {
    pub fn find(&self, p: PersonId) -> Option<&Record> { self.of.binary_search_by_key(&p, |r| r.who).ok().map(|i| &self.of[i]) }
    fn entry(&mut self, p: PersonId) -> &mut Record {
        let i = match self.of.binary_search_by_key(&p, |r| r.who) { Ok(i) => i, Err(i) => { self.of.insert(i, Record { who: p, ..Default::default() }); i } };
        &mut self.of[i]
    }
}

// ------------------------------------------------------------ memory, trust and standing

/// What anyone expects of a promise they know nothing more of: the share kept of those the futures have seen fall
/// due (by the rule of succession, a half before any).
pub fn prior(w: &World) -> f32 { let (k, n, _) = w.expect.promises; ((k + 1.0) / (n + 2.0)) as f32 }

/// What anyone expects of a deed of someone they know nothing more of: of the futures' gifts and promises broken,
/// the share that were gifts (by the rule of succession).
pub fn prior_good(w: &World) -> f32 { let (k, n, g) = w.expect.promises; ((g + 1.0) / (g + (n - k).max(0.0) + 2.0)) as f32 }

/// How far `o` expects `p` to keep a promise: what they remember of `p`'s promises, kept and broken, and `more`
/// (kept, broken) besides, beside one promise as promises go (`prior`).
fn trust_with(w: &World, o: PersonId, p: PersonId, more: (f32, f32)) -> f32 {
    let pi = prior(w);
    let (k, b) = w.get_person(o).and_then(|x| x.memory.find(p)).map(|r| (r.sum(KEPT), r.sum(BROKE))).unwrap_or((0.0, 0.0));
    (k + more.0 + pi) / (k + more.0 + b + more.1 + 1.0)
}
pub fn trust(w: &World, o: PersonId, p: PersonId) -> f32 { trust_with(w, o, p, (0.0, 0.0)) }

/// How `o` regards `p`, -1..1: the good they remember of them (gifts given) against the bad (promises broken), and
/// `more` (given, broken) besides, beside one deed as deeds go (`prior_good`).
fn regard_with(w: &World, o: PersonId, p: PersonId, more: (f32, f32)) -> f32 {
    let pi = prior_good(w);
    let (good, bad) = w.get_person(o).and_then(|x| x.memory.find(p)).map(|r| (r.sum(GAVE), r.sum(BROKE))).unwrap_or((0.0, 0.0));
    let (good, bad) = (good + more.0, bad + more.1);
    2.0 * (good + pi) / (good + bad + 1.0) - 1.0
}
pub fn regard_by(w: &World, o: PersonId, p: PersonId) -> f32 { regard_with(w, o, p, (0.0, 0.0)) }

/// How a person stands in the eyes of those they are close to: each one's regard of them and trust in them, weighed
/// by how close they hold that one. With nobody close, as anyone is of whom nothing is known.
pub fn circle(w: &World, p: PersonId) -> (f32, f32) {
    let Some(per) = w.get_person(p) else { return (0.0, 0.0) };
    let (mut r, mut t, mut n) = (0.0, 0.0, 0.0);
    for f in &per.friends { if f.affinity > 0.0 { r += f.affinity * regard_by(w, f.id, p); t += f.affinity * trust(w, f.id, p); n += f.affinity; } }
    if n > 0.0 { (r / n, t / n) } else { (2.0 * prior_good(w) - 1.0, prior(w)) }
}

/// What `to` coming to know of `by` - `more`: promises kept, broken, gifts given - would do to how `by` stands in
/// their circle (regard, trust), and what that is worth to `by`: `to` sees it, and each other one `by` holds close
/// hears of it from `to` as far as they hold `to` close (`gossip`).
fn standing_worth(w: &World, by: PersonId, to: PersonId, more: [f32; 3]) -> f32 { standing_worths(w, by, to, [more])[0] }

/// `standing_worth` for each of several things `to` might come to know, at once.
fn standing_worths<const N: usize>(w: &World, by: PersonId, to: PersonId, more: [[f32; 3]; N]) -> [f32; N] {
    let mut out = [0.0; N];
    let Some(per) = w.get_person(by) else { return out };
    let n: f32 = per.friends.iter().map(|f| f.affinity.max(0.0)).sum();
    if n <= 0.0 { return out; }
    let (mut dr, mut dt) = ([0.0f32; N], [0.0f32; N]);
    for f in per.friends.iter().filter(|f| f.affinity > 0.0) {
        let s = if f.id == to { 1.0 } else { w.get_person(f.id).map_or(0.0, |o| o.affinity(to)) };
        if s <= 0.0 { continue; }
        let (r0, t0) = (regard_by(w, f.id, by), trust(w, f.id, by));
        for j in 0..N {
            dr[j] += f.affinity / n * (regard_with(w, f.id, by, (s * more[j][GAVE], s * more[j][BROKE])) - r0);
            dt[j] += f.affinity / n * (trust_with(w, f.id, by, (s * more[j][KEPT], s * more[j][BROKE])) - t0);
        }
    }
    for j in 0..N { out[j] = npu::standing_worth(w, by, dr[j], dt[j]); }
    out
}

/// What a promise owed to `to` is worth to `by` in standing, kept and broken (`kept_worth`).
fn kept_and_broken(w: &World, by: PersonId, to: PersonId) -> (f32, f32) {
    let [k, b] = standing_worths(w, by, to, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]);
    (k, b)
}

/// What a promise owed to `to`, kept by the share `kept` (the rest broken), is worth to `by` in standing.
fn kept_worth(w: &World, by: PersonId, to: PersonId, kept: f32) -> f32 { standing_worth(w, by, to, [kept, 1.0 - kept, 0.0]) }

/// What `to` seeing `by` give them something is worth to `by` in standing.
pub fn gift_standing(w: &World, by: PersonId, to: PersonId) -> f32 { standing_worth(w, by, to, [0.0, 0.0, 1.0]) }

/// `o` sees `p` keep `kept`, break `broke` (shares of a promise) and give `gave` (occasions).
pub fn note(w: &mut World, o: PersonId, p: PersonId, kept: f32, broke: f32, gave: f32) {
    if o == p || o.ix() >= w.persons.len() || p.ix() >= w.persons.len() { return; }
    let r = w.persons[o.ix()].memory.entry(p);
    r.own[KEPT] += kept;
    r.own[BROKE] += broke;
    r.own[GAVE] += gave;
    refresh(w, p);
}

/// `giver` gave `to` something: `to` remembers it (and a future counts it, for `prior_good`).
pub fn gave(w: &mut World, giver: PersonId, to: PersonId) {
    if w.is_fork() { w.agree.fut_gave += 1.0; }
    note(w, to, giver, 0.0, 0.0, 1.0);
}

fn refresh(w: &mut World, p: PersonId) { let (r, t) = circle(w, p); let m = &mut w.persons[p.ix()].memory; m.regard = r; m.trusted = t; }

/// Each night: how everyone stands in their circle, afresh (closeness and what promises go for move it too).
pub fn nightly(w: &mut World) {
    for i in 0..w.persons.len() { if w.persons[i].present { refresh(w, PersonId(i as u32)); } }
}

/// Two people keeping company tell each other what they have seen of others: each takes what the other saw as far
/// as they hold the teller close (no further than what was seen; what was itself only heard is not passed on).
pub fn gossip(w: &mut World, a: PersonId, b: PersonId) {
    for (teller, hearer) in [(a, b), (b, a)] {
        if w.persons[teller.ix()].memory.of.is_empty() { continue; }
        let close = w.persons[hearer.ix()].affinity(teller);
        if close <= 0.0 { continue; }
        let told: Vec<Record> = w.persons[teller.ix()].memory.of.iter().filter(|r| r.who != hearer && r.own.iter().any(|x| *x > 0.0)).copied().collect();
        let mut moved: Vec<PersonId> = Vec::new();
        for t in told {
            let h = w.persons[hearer.ix()].memory.entry(t.who);
            let mut m = false;
            for k in 0..3 { let x = close * t.own[k]; if x > h.heard[k] { h.heard[k] = x; m = true; } }
            if m { moved.push(t.who); }
        }
        for p in moved { refresh(w, p); }
    }
}

// ------------------------------------------------------------ what a promise is worth

/// The day a food loan falls due: the start of the next season (what a year brings in, it brings in by its
/// seasons).
pub fn next_season(w: &World) -> i32 {
    let (today, y) = (w.day(), DAYS_PER_YEAR as i32);
    let doy = today.rem_euclid(y);
    w.codex.seasons.iter().map(|s| { let ahead = (s.start as i32 - doy).rem_euclid(y); today + if ahead == 0 { y } else { ahead } }).min().unwrap_or(today + y)
}

/// `by` comes to owe `to` `qty` of a good more on `due`: added to what they already owe them of it then, else a new
/// promise.
fn owe(w: &mut World, kind: Kind, by: PersonId, to: PersonId, due: i32, good: GoodId, qty: f32) -> u32 {
    let id = match w.agree.open.iter_mut().find(|o| o.kind == kind && o.by == by && o.to == to && o.good == good && o.due == due) {
        Some(o) => { o.qty += qty; o.id }
        None => make(w, kind, by, to, due, good, qty),
    };
    id
}

/// What owing `qty` of `good` to `to` on the outlook's day is expected to cost `by` now (positive): keeping it (the
/// goods, less the standing it keeps) or breaking it (the standing lost), whichever they would do.
fn owing_cost(w: &World, by: PersonId, to: PersonId, o: &Outlook, disc: f32, l: &Larder, good: GoodId, qty: f32) -> f32 {
    if qty <= 0.0 { return 0.0; }
    let (keep, broken) = keep_or_break(w, by, to, o, disc, l, good, qty);
    keep.min(broken)
}

/// What keeping and what breaking such a promise would cost `by`, as it looks now (`owing_cost`).
fn keep_or_break(w: &World, by: PersonId, to: PersonId, o: &Outlook, disc: f32, l: &Larder, good: GoodId, qty: f32) -> (f32, f32) {
    let (k, b) = kept_and_broken(w, by, to);
    let keep = -npu::worth_on(w, o, l, good, -qty) - disc * k;
    let broken = -disc * b;
    (keep, broken)
}

/// Would `by` keep such a promise, as it looks now? A promise is believed only as far as keeping it would be worth
/// the promiser's while; beyond that, nobody counts on it, whatever is said.
fn would_keep(w: &World, by: PersonId, to: PersonId, o: &Outlook, disc: f32, l: &Larder, good: GoodId, qty: f32) -> bool {
    let (keep, broken) = keep_or_break(w, by, to, o, disc, l, good, qty);
    keep <= broken
}

/// How much `giver` feels what a gift does for `to`: their weight on how those they are close to fare, how close
/// `to` is and how the rest fare (`life::empathy_slope`), on `to`'s own wellbeing (which leaves out their own
/// empathy). Nothing for one of their own house.
pub fn feel(w: &World, giver: PersonId, to: PersonId) -> f32 {
    let (Some(a), Some(b)) = (w.get_person(giver), w.get_person(to)) else { return 0.0 };
    if a.household == b.household { return 0.0; }
    let slope = crate::life::empathy_slope(w, a, to);
    if slope <= 0.0 { return 0.0; }
    let (wa, wb) = (npu::weights(&a.prefs), npu::weights(&b.prefs));
    let v = wa[Pref::Empathy as usize] * slope / (1.0 - wb[Pref::Empathy as usize]).max(1e-6);
    if v.is_finite() { v } else { 0.0 }
}

fn make(w: &mut World, kind: Kind, by: PersonId, to: PersonId, due: i32, good: GoodId, qty: f32) -> u32 {
    let id = w.agree.next;
    w.agree.next += 1;
    let made = w.day();
    w.agree.open.push(Agreement { id, kind, made, by, to, due, good, qty });
    w.agree.tally[kind as usize].made += 1.0;
    id
}

/// Goods handed from one house to another, for the reports (`LifeState::gifts`): why, as `Moved`.
fn moved(w: &mut World, from: HouseholdId, into: HouseholdId, g: GoodId, q: f32, why: crate::life::Moved) {
    if let Some(log) = w.life.gifts.as_mut() { log.push((from, into, g, q, why)); }
}

// ------------------------------------------------------------ food lent

/// At a door asked for food, after whatever was worth giving: the host lends while lending is worth it to both. The
/// one asking offers, for each helping the host's house could spare, as little back at the next season's start as
/// the host would take - what makes the loan worth the host's while, given how far they trust the one asking and
/// how they feel for them - and takes the helping that leaves them best off, if any is worth their while. The host
/// counts on nothing that repaying would not be worth the one asking's while, as it looks now (`would_keep`). All
/// one owes another of one good on one day is one promise. What was lent.
pub fn lend_while_worth(w: &mut World, lender: PersonId, to: PersonId) -> f32 {
    let Some(mut ln) = lending(w, lender, to) else { return 0.0 };
    let (from, into) = (w.persons[lender.ix()].household, w.persons[to.ix()].household);
    let (mut lent, mut had) = (0.0, 0.0);
    for _ in 0..256 {
        let Some((net, g, q, r)) = best_loan(w, lender, to, &ln, &crate::life::helpings(w, lender), had) else { break };
        if net <= 0.0 { break; }
        let took = crate::economy::take_stock(w, from, g, q);
        if took <= 0.0 { break; }
        crate::economy::give_stock(w, into, g, took);
        had += took * npu::sust_pts(w, into, g);
        moved(w, from, into, g, took, crate::life::Moved::Lent);
        owe(w, Kind::Loan, to, lender, ln.due, g, r * took / q);
        match ln.owed.iter_mut().find(|x| x.0 == g) { Some(x) => x.1 += r * took / q, None => ln.owed.push((g, r * took / q)) }
        lent += took;
    }
    lent
}

/// What borrowing from `lender` would be worth to `to` now, the best of the lender's `helpings` (nothing if none is
/// worth it, or `to` cannot promise: a child).
pub fn loan_worth(w: &World, lender: PersonId, to: PersonId, helpings: &[(GoodId, f32, f32)]) -> f32 {
    lending(w, lender, to).and_then(|ln| best_loan(w, lender, to, &ln, helpings, 0.0)).map(|x| x.0.max(0.0)).unwrap_or(0.0)
}

/// As much as owing `lender` anything could do for `to` beyond what they would get: the most that keeping or
/// breaking a promise to them could do for how `to` stands, by the day a loan would fall due (nothing for a child,
/// who cannot promise). What borrowing is worth to `to` is no more than the helping and this (`best_loan`).
pub fn loan_slack(w: &World, lender: PersonId, to: PersonId) -> f32 {
    if !w.is_adult(to) || !w.is_adult(lender) { return 0.0; }
    let disc = npu::delta(w, to).powi((next_season(w) - w.day()).max(0));
    let (k, b) = kept_and_broken(w, to, lender);
    (disc * k).max(disc * b).max(0.0)
}

/// The day a loan would fall due; how the lender and the borrower look to it (outlook, and the borrower's discount
/// to it); how far the lender trusts the borrower and feels for them.
/// What keeping and breaking a promise to the lender would do to the borrower's standing (`kept_worth`), and what
/// the borrower already owes the lender on that day, by good.
struct Lending { due: i32, ol: Outlook, ot: Outlook, disc: f32, pi: f32, fl: f32, kept: f32, broken: f32, owed: Vec<(GoodId, f32)> }

fn lending(w: &World, lender: PersonId, to: PersonId) -> Option<Lending> {
    let (a, b) = (w.get_person(lender)?, w.get_person(to)?);
    if a.household == b.household || !w.is_adult(to) || !w.is_adult(lender) { return None; }
    let due = next_season(w);
    let disc = npu::delta(w, to).powi((due - w.day()).max(0));
    let owed = w.agree.open.iter().filter(|o| o.kind == Kind::Loan && o.by == to && o.to == lender && o.due == due).map(|o| (o.good, o.qty)).collect();
    let (kept, broken) = kept_and_broken(w, to, lender);
    Some(Lending { due, ol: npu::outlook(w, lender, due), ot: npu::outlook(w, to, due), disc, pi: trust(w, lender, to), fl: feel(w, lender, to),
        kept, broken, owed })
}

/// The loan `to` would best take of `lender` now, `had` points of sustenance already handed them in this hand: for
/// each helping the lender's house could spare, as little back as makes it worth the lender's while (what the
/// helping costs their house, against what they expect back - as far as they trust `to` - and what they feel of
/// `to`'s gain and of what paying it back costs them), if `to` would pay back all they would then owe the lender of
/// it; and what that loan is worth to `to` (the helping, less what paying it back costs them). (net worth to `to`,
/// good, quantity, owed for it).
fn best_loan(w: &World, lender: PersonId, to: PersonId, ln: &Lending, helpings: &[(GoodId, f32, f32)], had: f32) -> Option<(f32, GoodId, f32, f32)> {
    let (from, into) = (w.persons[lender.ix()].household, w.persons[to.ix()].household);
    let (lf, lt) = (npu::larder(w, from), npu::larder(w, into));
    let mut best: Option<(f32, GoodId, f32, f32)> = None;
    for &(g, q, cost) in helpings {
        let gain = npu::gift_worth(w, to, &lt, g, q, had);
        let base = ln.fl * gain - cost;
        // (Where giving it would be worth their while, they would give it: `life::errands`.)
        if base >= 0.0 { continue; }
        let back = ln.pi * npu::worth_on(w, &ln.ol, &lf, g, q) / q;
        let theirs = -npu::worth_on(w, &ln.ot, &lt, g, -q) / q;
        let per = back - ln.fl * theirs;
        if per <= 0.0 { continue; }
        let r = -base / per;
        let owed: f32 = ln.owed.iter().filter(|x| x.0 == g).map(|x| x.1).sum();
        // What owing `x` would cost `to` (as in `owing_cost`), and whether they would pay it.
        let cost_of = |x: f32| if x <= 0.0 { (0.0, true) } else {
            let (keep, broken) = (-npu::worth_on(w, &ln.ot, &lt, g, -x) - ln.disc * ln.kept, -ln.disc * ln.broken);
            (keep.min(broken), keep <= broken)
        };
        let (after, kept) = cost_of(owed + r);
        if !r.is_finite() || !kept { continue; }
        let e = after - cost_of(owed).0;
        let net = gain - e;
        if net.is_finite() && best.is_none_or(|x| net > x.0) { best = Some((net, g, q, r)); }
    }
    best
}

// ------------------------------------------------------------ keeping a promise

/// Each morning, every promise fallen due is kept, kept in part or broken by the one who owes it, whichever is worth
/// more to them: what handing it over costs their house and does for the other (as they feel for them), and how they
/// would stand after. One whose either side is gone lapses. Then the roofs shared for board are looked at again.
pub fn start_of_day(w: &mut World) {
    let today = w.day();
    let due: Vec<Agreement> = w.agree.open.iter().filter(|a| a.due <= today).copied().collect();
    w.agree.open.retain(|a| a.due > today);
    for a in due { settle(w, a); }
    roofs_morning(w);
}

/// One promise falls due (see `start_of_day`). What was handed over, as a share of what was owed.
fn settle(w: &mut World, a: Agreement) -> f32 {
    let here = |w: &World, p: PersonId| w.get_person(p).is_some_and(|x| x.present && x.alive);
    if !here(w, a.by) || !here(w, a.to) || a.qty <= 0.0 { w.agree.tally[a.kind as usize].lapsed += 1.0; return 0.0; }
    let (from, into) = (w.persons[a.by.ix()].household, w.persons[a.to.ix()].household);
    let (lf, lt) = (npu::larder(w, from), npu::larder(w, into));
    let (basket, s) = if from == into { (Vec::new(), 1.0) } else { what_can_be_handed(w, &a, &lf) };
    let fl = feel(w, a.by, a.to);
    let value = |b: &[(GoodId, f32)], s: f32| {
        let mut had = 0.0;
        let mut v = kept_worth(w, a.by, a.to, s);
        for (g, q) in b { v += npu::worth_in(w, a.by, &lf, Holding::Good(*g), -q) + fl * npu::gift_worth(w, a.to, &lt, *g, *q, had); had += q * npu::sust_pts(w, into, *g); }
        v
    };
    let s = if s > 0.0 && value(&basket, s) >= value(&[], 0.0) { s } else { 0.0 };
    let before = (trust(w, a.to, a.by), w.persons[a.by.ix()].memory.regard);
    if s > 0.0 {
        for (g, q) in basket {
            let took = crate::economy::take_stock(w, from, g, q);
            crate::economy::give_stock(w, into, g, took);
            moved(w, from, into, g, took, match a.kind { Kind::Loan => crate::life::Moved::Repaid, Kind::Work => crate::life::Moved::Paid, Kind::Roof => crate::life::Moved::Board });
        }
    }
    note(w, a.to, a.by, s, 1.0 - s, 0.0);
    let t = &mut w.agree.tally[a.kind as usize];
    t.due += 1.0;
    t.kept += s;
    t.broken += 1.0 - s;
    if w.is_fork() { w.agree.fut_kept += s as f64; w.agree.fut_due += 1.0; }
    else if s < 1.0 {
        let after = (trust(w, a.to, a.by), w.persons[a.by.ix()].memory.regard);
        w.agree.breaks.push(Break { day: w.day(), kind: a.kind, who: a.by, wronged: a.to, share: 1.0 - s, trust: (before.0, after.0), regard: (before.1, after.1) });
        let line = format!("{} did not keep their word to us ({}).", w.persons[a.by.ix()].full_name(), a.kind.name());
        w.note(a.to, "deals", line);
    }
    s
}

/// What the one who owes could hand over of a promise, and the share of it that would be: the good itself, as much
/// as their house holds; for food lent, any food, as much sustenance (as the lender's house eats it) as was lent,
/// what costs the house least for what it gives first.
fn what_can_be_handed(w: &World, a: &Agreement, lf: &Larder) -> (Vec<(GoodId, f32)>, f32) {
    let (from, into) = (w.persons[a.by.ix()].household, w.persons[a.to.ix()].household);
    let hh = &w.households[from.ix()];
    if a.kind != Kind::Loan {
        let q = hh.has(a.good).min(a.qty).max(0.0);
        return (vec![(a.good, q)], q / a.qty);
    }
    let owed = a.qty * npu::sust_pts(w, into, a.good);
    if owed <= 0.0 { return (Vec::new(), 0.0); }
    let mut foods: Vec<(GoodId, f32, f32)> = (0..hh.stock.len()).map(|g| GoodId(g as u16)).filter_map(|g| {
        let (held, pts) = (hh.has(g), npu::sust_pts(w, into, g));
        if held <= 0.0 || pts <= 0.0 { return None; }
        let unit = npu::use_qty(w, g);
        Some((g, pts, npu::cost_in(w, a.by, lf, Holding::Good(g), unit) / (unit * pts)))
    }).collect();
    foods.sort_by(|x, y| x.2.total_cmp(&y.2));
    let (mut left, mut out) = (owed, Vec::new());
    for (g, pts, _) in foods {
        if left <= 0.0 { break; }
        let q = hh.has(g).min(left / pts);
        out.push((g, q));
        left -= q * pts;
    }
    (out, ((owed - left.max(0.0)) / owed).clamp(0.0, 1.0))
}

// ------------------------------------------------------------ work for goods

/// What a house could have done by another's hands: the stint its own house settled on (`life::tend`), worked by
/// someone else for goods its head would hand over when it is done.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Help { pub hh: HouseholdId, pub boss: PersonId, pub recipe: RecipeId, pub parcel: Option<ParcelId>, pub place: PlaceId, pub good: GoodId, pub slots: u32, pub pay: GoodId, pub qty: f32, pub worth: f32 }

/// The best stint `p` could work for a house of someone they are close to, of at most `most` slots: that house's own
/// settled stint, at `p`'s pace; what the stint is worth to its head (what it makes, less what it uses up of their
/// larder); and, of each food that house holds, as much as its head would hand over for it - what leaves them no
/// worse off, as they expect to keep the promise or break it - the one worth most to `p` as far as they trust the
/// head and feel for them. Its worth to `p` a slot of their time, the walk there and back included. Bounded by
/// their friends and the foods of a house.
pub fn help_offer(w: &World, p: PersonId, mine: &Larder, walk: impl Fn(PlaceId) -> u32, most: u32) -> Option<Help> {
    let per = w.get_person(p)?;
    let mut best: Option<Help> = None;
    let mut seen: Vec<HouseholdId> = Vec::new();
    for f in per.friends.iter().take(16) {
        let Some(o) = w.get_person(f.id).filter(|o| o.present && o.household != per.household) else { continue };
        let hh = o.household;
        if seen.contains(&hh) { continue; }
        seen.push(hh);
        let Some(t) = w.life.hh.get(hh.ix()).and_then(|m| m.tend) else { continue };
        let Some(boss) = w.head_of(hh) else { continue };
        let r = w.codex.recipe(t.recipe);
        let Some(&(_, out)) = r.outputs.iter().find(|(g, _)| *g == t.good) else { continue };
        let (begun, made, upto) = crate::economy::produce::home_rate_for(w, p, hh, r, t.parcel, t.place);
        if begun <= 1e-6 || made * out <= 1e-6 { continue; }
        let slots = most.min((upto / begun).floor().min(u32::MAX as f32 / 2.0) as u32);
        if slots < 1 { continue; }
        let batches = begun * slots as f32;
        let lb = npu::larder(w, hh);
        if r.inputs.iter().any(|(g, q)| w.households[hh.ix()].has(*g) < batches * q * w.codex.thrift(r.id, *g)) { continue; }
        let mut gain = npu::worth_in(w, boss, &lb, Holding::Good(t.good), batches * made * out);
        for (g, q) in &r.inputs { gain -= npu::cost_in(w, boss, &lb, Holding::Good(*g), batches * q * w.codex.thrift(r.id, *g)); }
        if gain <= 0.0 { continue; }
        let pi = trust(w, p, boss);
        let fl = feel(w, p, boss);
        let (kept, broken) = kept_and_broken(w, boss, p);
        let broken = -broken;
        for (g, q, cost) in crate::life::helpings(w, boss) {
            if cost <= 0.0 { continue; }
            let held = w.households[hh.ix()].has(g);
            // The most they would promise and `p` count on: as much as keeping it costs them no more than the stint
            // is worth, nor than breaking it would.
            let qty = ((kept + gain.min(broken)) * q / cost).min(held);
            if qty <= 0.0 { continue; }
            let owe = npu::cost_in(w, boss, &lb, Holding::Good(g), qty) - kept;
            let worth = pi * npu::worth_in(w, p, mine, Holding::Good(g), qty) + fl * (gain - owe.min(broken));
            let rate = worth / (slots + 2 * walk(t.place)) as f32;
            if rate > 0.0 && best.is_none_or(|b| rate > b.worth) {
                best = Some(Help { hh, boss, recipe: t.recipe, parcel: t.parcel, place: t.place, good: t.good, slots, pay: g, qty, worth: rate });
            }
        }
    }
    best
}

/// Setting out to work a stint for another house: the agreement is made (the head promises the pay for when it is
/// done). Its id.
pub fn hire(w: &mut World, p: PersonId, h: &Help) -> u32 {
    let due = w.day();
    owe(w, Kind::Work, h.boss, p, due, h.pay, h.qty)
}

/// A stint worked for another house is over: what it made goes to that house (from that house's larder, on the
/// ground it settled on), and the pay falls due at once, in proportion to the stint done.
pub fn helped(w: &mut World, p: PersonId, id: u32, recipe: RecipeId, parcel: Option<ParcelId>, place: PlaceId, done: u32, planned: u32) {
    let Some(i) = w.agree.open.iter().position(|a| a.id == id) else { return };
    let mut a = w.agree.open.remove(i);
    let hh = w.persons[a.by.ix()].household;
    if done > 0 { crate::life::tend::made(w, p, hh, recipe, parcel, place, done); }
    a.qty *= (done as f32 / planned.max(1) as f32).min(1.0);
    settle(w, a);
}

// ------------------------------------------------------------ a roof for board

/// The good a household would pay board in: the food it holds most of, in days of eating.
fn board_good(w: &World, h: HouseholdId) -> Option<GoodId> {
    let hh = w.households.get(h.ix())?;
    (0..hh.stock.len()).map(|g| GoodId(g as u16)).filter(|g| hh.has(*g) > 0.0 && npu::sust_pts(w, h, *g) > 0.0)
        .max_by(|a, b| (hh.has(*a) * npu::sust_pts(w, h, *a)).total_cmp(&(hh.has(*b) * npu::sust_pts(w, h, *b))))
}

/// What a roof of home quality `q` adds to a person's wellbeing a day against none, weighed by their own
/// preferences (`life::roof_slope`).
pub fn roof_flow(w: &World, m: PersonId, q: f32) -> f32 {
    let wt = npu::weights(&w.persons[m.ix()].prefs);
    let g = crate::life::roof_slope(w, m, q);
    let v: f32 = (0..N_PARTS).map(|j| wt[j] * g[j]).sum();
    if v.is_finite() { v } else { 0.0 }
}

/// The home quality of the host's dwelling with `more` people besides those under it now.
fn host_quality(w: &World, host: HouseholdId, more: usize) -> Option<(f32, f32)> {
    let Housing::Unit { unit } = w.households.get(host.ix())?.housing else { return None };
    let u = &w.units[unit.ix()];
    let b = &w.buildings[u.building.ix()];
    if !b.standing { return Some((0.0, 0.0)); }
    let now = crate::housing::people_under(w, host);
    let q = |n: usize| crate::housing::quality_of(u.quality, b.condition, n as f32 / crate::codex::gen::planner::HOUSEHOLD);
    Some((q(now), q(now + more)))
}

/// What having `guest` under its roof does for the host's head a week, without board: the guests' roof against none
/// and the crowding of the house's own, each as the head cares for them (`decide::regard`).
fn hosting_week(w: &World, host: HouseholdId, guest: HouseholdId) -> Option<f32> {
    let (hh, gh) = (w.households.get(host.ix())?, w.households.get(guest.ix())?);
    let head = w.head_of(host)?;
    if gh.members.is_empty() { return None; }
    let staying = matches!(gh.housing, Housing::Guest { host: x, .. } if x == host);
    let n = gh.members.iter().filter(|m| w.persons[m.ix()].present).count();
    let (qb, qa) = if staying { let (now, _) = host_quality(w, host, 0)?; (host_quality_less(w, host, n)?, now) } else { host_quality(w, host, n)? };
    let present = |m: &&PersonId| w.persons[m.ix()].present;
    let own: f32 = hh.members.iter().filter(present).map(|m| crate::decide::regard(w, head, *m) * (roof_flow(w, *m, qa) - roof_flow(w, *m, qb))).sum();
    let theirs: f32 = gh.members.iter().filter(present).map(|m| crate::decide::regard(w, head, *m) * roof_flow(w, *m, qa)).sum();
    let v = DAYS_PER_WEEK as f32 * (own + theirs);
    v.is_finite().then_some(v)
}

fn host_quality_less(w: &World, host: HouseholdId, less: usize) -> Option<f32> {
    let Housing::Unit { unit } = w.households.get(host.ix())?.housing else { return None };
    let u = &w.units[unit.ix()];
    let b = &w.buildings[u.building.ix()];
    if !b.standing { return Some(0.0); }
    let now = crate::housing::people_under(w, host).saturating_sub(less);
    Some(crate::housing::quality_of(u.quality, b.condition, now as f32 / crate::codex::gen::planner::HOUSEHOLD))
}

/// Would `host` have `guest` under its roof, and for how much board a week, in points of sustenance (0: as guests,
/// for nothing)? Where having them is a gain to the host's head, for nothing; where a loss, for board in the food
/// the guests hold most of that makes it up, as far as the head trusts the guests' head to pay it; where no board
/// could, not at all.
pub fn would_host(w: &World, host: HouseholdId, guest: HouseholdId) -> Option<f32> {
    if host == guest { return None; }
    let net = hosting_week(w, host, guest)?;
    if net >= 0.0 { return Some(0.0); }
    let (head, theirs) = (w.head_of(host)?, w.head_of(guest)?);
    let g = board_good(w, guest)?;
    let pts = npu::sust_pts(w, host, g);
    if pts <= 0.0 { return None; }
    let o = npu::outlook(w, head, w.day() + DAYS_PER_WEEK as i32);
    let unit = npu::use_qty(w, g);
    let per_pt = trust(w, head, theirs) * npu::worth_on(w, &o, &npu::larder(w, host), g, unit) / (unit * pts);
    let board = (per_pt > 0.0).then(|| -net / per_pt).filter(|b| b.is_finite())?;
    // The host counts on board only as far as paying it would be worth the guests' while.
    let go = npu::outlook(w, theirs, w.day() + DAYS_PER_WEEK as i32);
    let disc = npu::delta(w, theirs).powi(DAYS_PER_WEEK as i32);
    would_keep(w, theirs, head, &go, disc, &npu::larder(w, guest), g, board / pts).then_some(board)
}

/// What staying under `host`'s roof for `board` points a week is worth to the guests' head a week: each of them
/// under that roof against none, as the head cares for them, less what owing the board costs them.
fn guest_week(w: &World, guest: HouseholdId, host: HouseholdId, board: f32) -> Option<(f32, Option<(GoodId, f32)>)> {
    let gh = w.households.get(guest.ix())?;
    let (head, landlord) = (w.head_of(guest)?, w.head_of(host)?);
    let staying = matches!(gh.housing, Housing::Guest { host: x, .. } if x == host);
    let n = gh.members.iter().filter(|m| w.persons[m.ix()].present).count();
    let q = if staying { host_quality(w, host, 0)?.0 } else { host_quality(w, host, n)?.1 };
    let gain: f32 = DAYS_PER_WEEK as f32 * gh.members.iter().filter(|m| w.persons[m.ix()].present).map(|m| crate::decide::regard(w, head, *m) * roof_flow(w, *m, q)).sum::<f32>();
    if board <= 0.0 { return Some((gain, None)); }
    let g = board_good(w, guest)?;
    let qty = board / npu::sust_pts(w, host, g).max(1e-6);
    let due = w.day() + DAYS_PER_WEEK as i32;
    let o = npu::outlook(w, head, due);
    let disc = npu::delta(w, head).powi(DAYS_PER_WEEK as i32);
    let owe = owing_cost(w, head, landlord, &o, disc, &npu::larder(w, guest), g, qty);
    Some((gain - owe, Some((g, qty))))
}

/// A household without a roof asks those it knows - its members' kin and friends - and goes to whichever would have
/// it whose roof is worth most to it over the board asked, if any is worth anything; board is promised a week at a
/// time. True if taken in. Bounded by its members' kin and friends.
pub fn seek_host(w: &mut World, h: HouseholdId) -> bool {
    let mut hosts: Vec<HouseholdId> = Vec::new();
    for &m in &w.households[h.ix()].members {
        let p = &w.persons[m.ix()];
        let kin = [p.mother, p.father, p.spouse].into_iter().flatten().chain(p.children.iter().copied());
        for o in kin.chain(p.friends.iter().map(|f| f.id)) {
            let Some(x) = w.persons.get(o.ix()).filter(|x| x.present) else { continue };
            if x.household != h && !hosts.contains(&x.household) { hosts.push(x.household); }
        }
    }
    // Nobody is taken in under a roof in a jurisdiction one of them is banished from.
    let banished = |w: &World, u: UnitId| w.members(h).iter().filter_map(|m| w.persons[m.ix()].legal.banished).any(|j| w.polity.within(w.jur_of_place(w.unit_place(u)), j));
    hosts.retain(|x| matches!(w.households[x.ix()].housing, Housing::Unit { unit } if !banished(w, unit)));
    let best = hosts.into_iter().filter_map(|x| { let b = would_host(w, x, h)?; let (g, terms) = guest_week(w, h, x, b)?; (g > 0.0).then_some((x, terms, g)) }).max_by(|a, b| a.2.total_cmp(&b.2));
    let Some((host, terms, _)) = best else { return false };
    if !crate::housing::take_in(w, host, h) { return false; }
    w.housing.tally.guests_taken += 1;
    let (Some(head), Some(lord)) = (w.head_of(h), w.head_of(host)) else { return true };
    match terms {
        Some((g, qty)) => { let due = w.day() + DAYS_PER_WEEK as i32; owe(w, Kind::Roof, head, lord, due, g, qty); }
        None => gave(w, lord, head),
    }
    if !w.is_fork() {
        let line = format!("We are staying with the household of {}.", w.persons[lord.ix()].name);
        for m in w.members(h) { w.note(m, "home", line.clone()); }
    }
    true
}

/// Each morning, every household staying with another: the hosts keep them while they would still have them, and
/// they stay while staying is worth it to them; where nothing is owed for the coming week and board is wanted, it is
/// promised afresh (as the host now trusts them) or they go.
fn roofs_morning(w: &mut World) {
    for h in 0..w.households.len() {
        let guest = HouseholdId(h as u32);
        let Housing::Guest { host, .. } = w.households[h].housing else { continue };
        let (Some(head), Some(lord)) = (w.head_of(guest), w.head_of(host)) else { crate::housing::sleep_rough(w, guest); continue };
        let owing = w.agree.open.iter().any(|a| a.kind == Kind::Roof && a.by == head && a.to == lord);
        let Some(board) = would_host(w, host, guest) else { crate::housing::sleep_rough(w, guest); continue };
        if owing { continue; }
        match guest_week(w, guest, host, board) {
            Some((g, Some((good, qty)))) if g > 0.0 => { let due = w.day() + DAYS_PER_WEEK as i32; owe(w, Kind::Roof, head, lord, due, good, qty); }
            Some((g, None)) if g > 0.0 => {}
            _ => crate::housing::sleep_rough(w, guest),
        }
    }
}
