//! Firms, work and money owed.
//!
//! A firm is whoever runs some lines of recipes at some sites with some
//! staff: a one-person stall, a works with thirty hands, a landlord's office,
//! a lender, an agency of the state. There are no firm kinds beyond who owns
//! it. What a firm makes is its `lines`; what it charges and pays are its own
//! `price` and `wage` lists, which it sets itself and learns by trying.
//!
//! Work is a set of [`Engagement`]s between a person and firms, each with its
//! own hours and wage, plus [`Gig`]s posted for a day. Money owed is a
//! [`Loan`]; money kept with a bank is a deposit on the [`Bank`]'s book.
//!
//! All of this is `economy`'s to change. Other modules read it freely.
use crate::codex::{GoodId, RecipeId, SkillId};
use crate::space::{BuildingId, Holdings, Owner, PlaceId};
use crate::types::{id_type, JurId, PersonId, DAYS_PER_WEEK, SLOTS_PER_DAY, SLOTS_PER_HOUR};
use serde::{Deserialize, Serialize};

id_type!(FirmId);
id_type!(LoanId);
id_type!(GigId);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "jur")]
pub enum FirmKind {
    /// Owned by whoever holds its shares; profit is theirs.
    Private,
    /// Owned by those who work in it, in equal parts, for as long as they do.
    Coop,
    /// Owned by a jurisdiction and run to a mandate (`polity::Agency`): the watch, the clerks, a granary, a state bank.
    Agency(JurId),
}
impl FirmKind {
    /// As statutes name it: "private", "coop", "agency".
    pub fn name(self) -> &'static str { match self { FirmKind::Private => "private", FirmKind::Coop => "coop", FirmKind::Agency(_) => "agency" } }
    pub fn jur(self) -> Option<JurId> { match self { FirmKind::Agency(j) => Some(j), _ => None } }
}

/// One recipe run at one site.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub recipe: RecipeId,
    pub site: BuildingId,
    /// Stations of the site given over to it (each takes one pair of hands at a time and its set of tools).
    pub stations: u16,
}

/// A firm that takes deposits. A deposit is a claim on the till, not coin: the
/// coin itself sits in `Firm::cash` or is lent out. A bank that cannot meet a
/// withdrawal fails, and its depositors lose what it cannot pay.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Bank {
    /// What each depositor is owed. The truth of the matter; `Household::deposits` mirrors it.
    pub deposits: Vec<(Owner, f32)>,
    /// Daily rates it currently offers: paid on deposits, charged on new loans.
    pub pays: f32,
    pub charges: f32,
}
impl Bank {
    pub fn owed(&self) -> f32 { self.deposits.iter().map(|(_, v)| *v).sum() }
    pub fn deposit_of(&self, o: Owner) -> f32 { self.deposits.iter().find(|(d, _)| *d == o).map(|(_, v)| *v).unwrap_or(0.0) }
}

/// Money lent. A claim on the borrower, not coin. Anyone may lend.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Loan {
    pub id: LoanId,
    pub lender: Owner,
    pub borrower: Owner,
    /// Still owed.
    pub principal: f32,
    /// Interest per day on what is owed.
    pub rate: f32,
    /// What falls due each week (interest and something off the principal).
    pub weekly_due: f32,
    /// A building pledged: the lender may take it if payments are missed.
    pub secured_on: Option<BuildingId>,
    pub since: i32,
    /// Weekly payments missed in a row.
    pub missed: u8,
    /// Repaid, written off or foreclosed: nothing more is owed.
    #[serde(default)]
    pub closed: bool,
    // economy:
    /// Interest run up since the last payment and not yet paid.
    #[serde(default)]
    pub accrued: f32,
}

/// The hours of an engagement. Slots of the day run 0..96; a stint that runs
/// past midnight belongs to the day it began on. `days` is a weekday mask
/// (bit 0 = the first day of the week).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "terms")]
pub enum Terms {
    /// Until either side ends it.
    Standing { days: u8, from: u8, slots: u8 },
    /// For a season's work: lapses of itself after `until_day`.
    Seasonal { until_day: i32, days: u8, from: u8, slots: u8 },
    /// One day's work, agreed for that day only.
    Casual { day: i32, from: u8, slots: u8 },
}
impl Terms {
    /// Every weekday.
    pub const ALL_DAYS: u8 = 0x7f;
    /// (first slot of the day, slots long).
    pub fn hours(&self) -> (u8, u8) { match *self { Terms::Standing { from, slots, .. } | Terms::Seasonal { from, slots, .. } | Terms::Casual { from, slots, .. } => (from, slots) } }
    /// Does a stint begin on `day`?
    pub fn works_on(&self, day: i32) -> bool {
        let wd = day.rem_euclid(DAYS_PER_WEEK as i32) as u8;
        match *self {
            Terms::Standing { days, .. } => days & (1 << wd) != 0,
            Terms::Seasonal { until_day, days, .. } => day <= until_day && days & (1 << wd) != 0,
            Terms::Casual { day: d, .. } => d == day,
        }
    }
    /// If the stint covers slot-of-day `sod` of `day`, how many slots of it are left (counting this one).
    pub fn stint_at(&self, day: i32, sod: u32) -> Option<u32> {
        let (from, slots) = self.hours();
        let (from, end) = (from as u32, from as u32 + slots as u32);
        if self.works_on(day) && sod >= from && sod < end { return Some(end - sod); }
        // The tail of a stint begun yesterday and running past midnight.
        if end > SLOTS_PER_DAY && self.works_on(day - 1) && sod + SLOTS_PER_DAY < end { return Some(end - SLOTS_PER_DAY - sod); }
        None
    }
    /// Hours it comes to in a week (a casual day counts as its own hours once).
    pub fn hours_per_week(&self) -> f32 {
        let (_, slots) = self.hours();
        let days = match *self { Terms::Standing { days, .. } | Terms::Seasonal { days, .. } => (days & Self::ALL_DAYS).count_ones(), Terms::Casual { .. } => 1 };
        days as f32 * slots as f32 / SLOTS_PER_HOUR as f32
    }
    /// Has it run its course by `day`?
    pub fn lapsed(&self, day: i32) -> bool { match *self { Terms::Standing { .. } => false, Terms::Seasonal { until_day, .. } => day > until_day, Terms::Casual { day: d, .. } => day > d } }
    /// Would holding both mean being in two places at once? Checked over the fortnight from `today`, which is as
    /// far as any pattern of weekdays, a season's end or a casual day can differ.
    pub fn clashes(&self, other: &Terms, today: i32) -> bool {
        // Bounded: 14 days x the slots of the shorter stint, stepping by quarter-hours.
        for day in today..today + 2 * DAYS_PER_WEEK as i32 {
            if !self.works_on(day) { continue; }
            let (from, slots) = self.hours();
            for k in 0..slots as u32 {
                let s = from as u32 + k;
                let (d, sod) = if s >= SLOTS_PER_DAY { (day + 1, s - SLOTS_PER_DAY) } else { (day, s) };
                if other.stint_at(d, sod).is_some() { return true; }
            }
        }
        false
    }
}

/// One of the things a person is bound to do for pay: so many hours on such
/// days for this firm in this craft at this wage. A person may hold several
/// whose hours do not clash. An owner's own place in their firm is an
/// engagement too (`owner`, usually at wage 0: they live on the profit).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Engagement {
    pub firm: FirmId,
    pub skill: SkillId,
    pub terms: Terms,
    /// Coins per hour worked.
    pub wage: f32,
    pub since: i32,
    pub owner: bool,
}

/// A piece of work posted for one day by a firm or a household - hauling,
/// harvest, building, minding, mending - for whoever takes it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gig {
    pub id: GigId,
    pub poster: Owner,
    pub place: PlaceId,
    pub skill: SkillId,
    pub day: i32,
    pub from: u8,
    pub slots: u8,
    /// Coins for the whole of it.
    pub pay: f32,
    pub taker: Option<PersonId>,
}

/// A firm's books for one day, in coins (and units where said).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Ledger {
    pub revenue: f32,
    pub wages: f32,
    pub input_cost: f32,
    pub rent: f32,
    pub interest: f32,
    pub upkeep: f32,
    pub tax: f32,
    pub subsidy: f32,
    /// Coins received from its jurisdiction (agencies) or paid out to its owners.
    pub grant: f32,
    pub dividends: f32,
    /// Units sold and made, all goods together.
    pub sold: f32,
    pub produced: f32,
}
impl Ledger {
    pub fn profit(&self) -> f32 { self.revenue + self.subsidy - self.wages - self.input_cost - self.rent - self.interest - self.upkeep - self.tax }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Firm {
    pub id: FirmId,
    pub name: String,
    pub kind: FirmKind,
    /// Who owns it, in shares summing to 1 (empty for a co-op, whose staff own it, and for an agency).
    pub shares: Vec<(Owner, f32)>,
    pub manager: Option<PersonId>,
    /// Everyone engaged by it, owners included. Mirrors `Person::jobs`.
    pub staff: Vec<PersonId>,
    /// Buildings it has premises in (owned, or with units leased). Mirrors `Building::firms`.
    pub sites: Vec<BuildingId>,
    pub lines: Vec<Line>,
    /// Stocks of each good, indexed by `GoodId` (always `codex.n_goods()` long): inputs, tools and output together.
    pub stock: Vec<f32>,
    /// The till. May not go below zero: what a firm cannot pay it owes (`FirmExt`), borrows, or defaults on.
    pub cash: f32,
    /// What it asks for each thing it sells, and offers an hour for each craft it engages.
    pub price: Vec<(GoodId, f32)>,
    pub wage: Vec<(SkillId, f32)>,
    /// Hands it is looking for, by craft.
    pub wanted: Vec<(SkillId, u16)>,
    #[serde(default)]
    pub loans: Vec<LoanId>,
    /// Some when it takes deposits.
    #[serde(default)]
    pub bank: Option<Bank>,
    /// Land and buildings it owns. Kept true by `World::set_parcel_owner` / `set_building_owner`.
    #[serde(default)]
    pub holdings: Holdings,
    /// False once it has shut for good (the record stays).
    pub open: bool,
    pub founded_day: i32,
    pub today: Ledger,
    pub yesterday: Ledger,
    /// Units of each good sold so far today, and yesterday (what `stats` reckons market shares from).
    #[serde(default)]
    pub sold_today: Vec<(GoodId, f32)>,
    #[serde(default)]
    pub sold_yesterday: Vec<(GoodId, f32)>,
    /// Smoothed daily profit.
    pub avg_profit: f32,
    #[serde(default)]
    pub ext: crate::economy::FirmExt,
}
impl Firm {
    pub fn new(id: FirmId, name: &str, kind: FirmKind, n_goods: usize, day: i32) -> Firm {
        Firm {
            id, name: name.to_string(), kind, shares: Vec::new(), manager: None, staff: Vec::new(), sites: Vec::new(), lines: Vec::new(), stock: vec![0.0; n_goods], cash: 0.0,
            price: Vec::new(), wage: Vec::new(), wanted: Vec::new(), loans: Vec::new(), bank: None, holdings: Holdings::default(), open: true, founded_day: day,
            today: Ledger::default(), yesterday: Ledger::default(), sold_today: Vec::new(), sold_yesterday: Vec::new(), avg_profit: 0.0, ext: Default::default(),
        }
    }
    pub fn has(&self, g: GoodId) -> f32 { self.stock.get(g.ix()).copied().unwrap_or(0.0) }
    /// What it asks for a good, if it sells it.
    pub fn price_of(&self, g: GoodId) -> Option<f32> { self.price.iter().find(|(k, _)| *k == g).map(|(_, v)| *v) }
    pub fn set_price(&mut self, g: GoodId, p: f32) { match self.price.iter_mut().find(|(k, _)| *k == g) { Some(e) => e.1 = p, None => self.price.push((g, p)) } }
    /// What it offers an hour in a craft, if it engages any.
    pub fn wage_of(&self, s: SkillId) -> Option<f32> { self.wage.iter().find(|(k, _)| *k == s).map(|(_, v)| *v) }
    pub fn set_wage(&mut self, s: SkillId, v: f32) { match self.wage.iter_mut().find(|(k, _)| *k == s) { Some(e) => e.1 = v, None => self.wage.push((s, v)) } }
    pub fn wants(&self, s: SkillId) -> u16 { self.wanted.iter().find(|(k, _)| *k == s).map(|(_, n)| *n).unwrap_or(0) }
    pub fn is_agency(&self) -> bool { matches!(self.kind, FirmKind::Agency(_)) }
    pub fn is_bank(&self) -> bool { self.bank.is_some() }
    pub fn runs(&self, r: RecipeId) -> bool { self.lines.iter().any(|l| l.recipe == r) }
    /// The share of it an owner holds (0..=1).
    pub fn share_of(&self, o: Owner) -> f32 { self.shares.iter().find(|(k, _)| *k == o).map(|(_, v)| *v).unwrap_or(0.0) }
    /// Whoever holds the largest share.
    pub fn principal(&self) -> Owner {
        match self.kind {
            FirmKind::Agency(j) => Owner::State(j),
            _ => self.shares.iter().max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal)).map(|(o, _)| *o).unwrap_or(Owner::None),
        }
    }
    pub fn sold_yesterday_of(&self, g: GoodId) -> f32 { self.sold_yesterday.iter().find(|(k, _)| *k == g).map(|(_, v)| *v).unwrap_or(0.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY_SHIFT: Terms = Terms::Standing { days: 0b0011111, from: 32, slots: 32 }; // 08:00-16:00, first five days
    const EVENINGS: Terms = Terms::Standing { days: 0b0000101, from: 68, slots: 12 }; // 17:00-20:00, days 0 and 2
    const NIGHTS: Terms = Terms::Standing { days: 0b1000000, from: 88, slots: 24 }; // 22:00-04:00 from day 6

    #[test]
    fn stints_cover_their_hours() {
        assert_eq!(DAY_SHIFT.stint_at(0, 32), Some(32));
        assert_eq!(DAY_SHIFT.stint_at(0, 63), Some(1));
        assert_eq!(DAY_SHIFT.stint_at(0, 64), None);
        assert_eq!(DAY_SHIFT.stint_at(5, 40), None); // not that weekday
        assert_eq!(DAY_SHIFT.stint_at(7, 40), Some(24)); // the week comes round
        assert!((DAY_SHIFT.hours_per_week() - 40.0).abs() < 1e-6);
    }

    #[test]
    fn a_night_stint_runs_past_midnight() {
        assert_eq!(NIGHTS.stint_at(6, 90), Some(22));
        assert_eq!(NIGHTS.stint_at(7, 0), Some(16)); // day 7 is weekday 0: the tail of day 6's stint
        assert_eq!(NIGHTS.stint_at(7, 16), None);
        assert_eq!(NIGHTS.stint_at(8, 4), None);
    }

    #[test]
    fn clashes_are_found_and_only_those() {
        assert!(!DAY_SHIFT.clashes(&EVENINGS, 0));
        assert!(DAY_SHIFT.clashes(&Terms::Standing { days: 0b0000010, from: 60, slots: 8 }, 0));
        assert!(!DAY_SHIFT.clashes(&NIGHTS, 0)); // nights begin on day 6, the tail falls before the day shift on day 0
        assert!(Terms::Standing { days: 0b0000001, from: 8, slots: 8 }.clashes(&NIGHTS, 0)); // 02:00 on day 0 meets the tail
        let casual = Terms::Casual { day: 3, from: 40, slots: 8 };
        assert!(casual.clashes(&DAY_SHIFT, 0) && DAY_SHIFT.clashes(&casual, 0));
        assert!(!casual.clashes(&EVENINGS, 0));
        assert!(casual.lapsed(4) && !casual.lapsed(3));
        let season = Terms::Seasonal { until_day: 9, days: Terms::ALL_DAYS, from: 20, slots: 8 };
        assert!(season.works_on(9) && !season.works_on(10) && season.lapsed(10));
    }
}
