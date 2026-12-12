//! Statutes back into plain English: one sentence (or a few) per clause saying
//! what will mechanically happen in this town, with this world's names and
//! glosses. Expressions are shown verbatim in [brackets]; sums of money are
//! set beside a day's wage so their weight can be judged.
use super::ctx::{coins, is_everyone, jur_name, resolve_jur};
use super::validate::constant;
use super::*;

fn who(e: &str) -> String { if is_everyone(e) { "everyone".to_string() } else { format!("everyone for whom [{}]", e.trim()) } }
fn those(e: &str) -> String { if is_everyone(e) { "everyone".to_string() } else { format!("those for whom [{}]", e.trim()) } }
/// " among those for whom [...]", or nothing when the rule is for everyone.
fn among(e: &str) -> String { if is_everyone(e) { String::new() } else { format!(" among those for whom [{}]", e.trim()) } }

/// A fraction for prose: constants as a percentage, anything else verbatim.
fn share(e: &str) -> String {
    match constant(e) {
        Some(v) => { let pct = v * 100.0; if (pct - pct.round()).abs() < 0.05 { format!("{}%", pct.round() as i64) } else { format!("{pct:.1}%") } }
        None => format!("the share [{}]", e.trim()),
    }
}
fn every(p: Period) -> &'static str { match p { Period::Once => "once, when this takes effect", Period::Day => "every day", Period::Week => "every week", Period::Year => "every year" } }
fn clock(hour: f32) -> String {
    let slots = (hour.clamp(0.0, 23.75) * SLOTS_PER_HOUR as f32).round() as u32;
    format!("{:02}:{:02}", slots / SLOTS_PER_HOUR, (slots % SLOTS_PER_HOUR) * SLOT_MINUTES)
}
fn plural(n: u32, one: &str, many: &str) -> String { if n == 1 { format!("1 {one}") } else { format!("{n} {many}") } }
/// A daily rate as a percentage, to two places where it is small.
fn round_pct(x: f32) -> String { let v = x * 100.0; if v >= 10.0 { format!("{}", v.round()) } else { format!("{}", (v * 100.0).round() / 100.0) } }
fn pct(x: f32) -> String { format!("{}%", (x * 100.0).round() as i64) }
fn capital(s: &str) -> String { let mut ch = s.chars(); match ch.next() { Some(c) => c.to_uppercase().collect::<String>() + ch.as_str(), None => String::new() } }

struct Words<'a> {
    w: &'a World,
    /// The jurisdiction's name, and whether it is a district rather than the town.
    jur: String,
    local: bool,
    jid: JurId,
}

impl Words<'_> {
    /// Coins for prose, set beside a day's wage when that helps judge them.
    fn amount(&self, e: &str) -> String {
        match constant(e) {
            Some(v) if (v - 1.0).abs() < 1e-6 => "1 coin".to_string(),
            Some(v) => {
                let day = self.w.day_wage();
                let ctx = if day > 0.0 && v >= day * 0.4 { format!(" (about {} day{}' wages)", coins(v / day), if (v / day - 1.0).abs() < 0.05 { "" } else { "s" }) } else { String::new() };
                format!("{} coins{ctx}", coins(v))
            }
            None => format!("[{}] coins", e.trim()),
        }
    }
    fn good(&self, name: &str) -> String {
        match self.w.codex.good_named(name) {
            Some(g) => { let d = &self.w.codex.goods[g.ix()]; format!("{} ({})", d.name, d.gloss) }
            None => format!("\"{name}\" (which this world does not have)"),
        }
    }
    fn sanction(&self, s: &Sanction) -> String {
        let mut parts: Vec<String> = Vec::new();
        if !s.fine.trim().is_empty() && constant(&s.fine) != Some(0.0) { parts.push(format!("a fine of {}{}", self.amount(&s.fine), if s.collective { " charged to the offender's whole household" } else { "" })); }
        if s.jail_days > 0.0 { parts.push(format!("{} in jail", if s.jail_days == 1.0 { "1 day".to_string() } else { format!("{} days", coins(s.jail_days)) })); }
        if s.confiscate { parts.push("confiscation of the goods or property involved".into()); }
        if s.sterilize { parts.push("being barred from having children".into()); }
        if !s.add_status.trim().is_empty() { parts.push(format!("being given the status \"{}\"", s.add_status.trim())); }
        if !s.remove_status.trim().is_empty() { parts.push(format!("losing the status \"{}\"", s.remove_status.trim())); }
        if s.exile { parts.push("exile from the town".into()); }
        if s.execute { parts.push("death".into()); }
        if parts.is_empty() { "none is set, so only conscience stands behind it".to_string() } else { parts.join(", ") }
    }
    /// What a `when` pins an act to, in words (the good, practice, recipe or craft named), if it names one.
    fn pinned(&self, when: &str) -> String {
        let c = &self.w.codex;
        match super::index::key_of(self.w, when) {
            super::index::Key::Good(g) => format!(" {} ({})", c.goods[g.ix()].name, c.goods[g.ix()].gloss),
            super::index::Key::Practice(p) => format!(" \"{}\"", c.practices[p.ix()].name),
            super::index::Key::Recipe(r) => format!(" by the recipe \"{}\"", c.recipes[r.ix()].name),
            super::index::Key::Skill(s) => format!(" as a {}", c.skills[s.ix()].role),
            super::index::Key::Any => String::new(),
        }
    }
    fn here(&self) -> String { if self.local { format!(" (in {} only)", self.jur) } else { String::new() } }
    fn residents(&self) -> String { if self.local { format!(" living in {}", self.jur) } else { String::new() } }
}

fn act_phrase(a: Action) -> &'static str {
    match a {
        Action::Buy => "buy", Action::Sell => "sell", Action::Produce => "make", Action::Consume => "consume", Action::Practise => "practise", Action::Build => "build",
        Action::Let => "let a dwelling or room", Action::Lodge => "take a room by the night or lodge as a guest", Action::Lend => "lend money", Action::Borrow => "borrow money",
        Action::Work => "work", Action::Employ => "employ someone", Action::BeOutside => "be out of doors", Action::Visit => "go to a place", Action::Dwell => "make their home somewhere",
        Action::Protest => "protest", Action::OwnProperty => "come to own land, a building or a firm", Action::Emigrate => "leave the town for good (which nobody living does: a ban on it binds no one)", Action::Immigrate => "settle in the town",
        Action::HaveChild => "have a child", Action::Marry => "marry", Action::Divorce => "divorce", Action::Steal => "steal", Action::Forage => "forage on land they do not own", Action::Bribe => "offer a bribe to anyone in office",
        Action::TakeBribe => "take a bribe", Action::StandForOffice => "stand for office", Action::Petition => "sign or raise a petition", Action::FoundParty => "found a party", Action::JoinParty => "join a party",
        Action::AttendSchool => "take lessons", Action::HoldJob => "hold at least one engagement", Action::PublicLabor => "do public labour", Action::Attend => "attend", Action::Vote => "vote", Action::Inform => "inform",
    }
}

fn conduct(d: &Words, c: &Conduct) -> String {
    let when = if is_everyone(&c.when) { String::new() } else { format!(" whenever [{}]", c.when.trim()) };
    let what = d.pinned(&c.when);
    match c.mode {
        Mode::Forbid => {
            let lawless = match c.action {
                Action::Bribe | Action::TakeBribe => " A bribe offered and taken is found out mainly by inspectors and informers.",
                Action::OwnProperty => " It is judged each time property is acquired.",
                _ => "",
            };
            format!("Forbids {} to {}{what}{when}{}. Those who do it anyway risk being seen, reported and brought to court.{lawless} Penalty: {}.", who(&c.who), act_phrase(c.action), d.here(), d.sanction(&c.sanction))
        }
        Mode::Require => {
            let duty = match c.action {
                Action::AttendSchool => "take lessons (for a child, whoever heads their household answers for it)".to_string(),
                Action::HoldJob => "hold at least one engagement".to_string(),
                Action::PublicLabor => format!("give {} hours a week of unpaid labour on public works", coins(c.hours_per_week)),
                Action::Attend => format!("be at {}", if c.place.is_empty() { "the appointed place".to_string() } else { format!("the {}", c.place.trim()) }),
                Action::Vote => "cast a ballot whenever one is theirs to cast".to_string(),
                Action::Inform => "report the offences they witness".to_string(),
                Action::Practise => format!("practise{what}"),
                other => act_phrase(other).to_string(),
            };
            format!("Requires {}{} to {duty}{when}. Penalty for failing: {}.", who(&c.who), d.residents(), d.sanction(&c.sanction))
        }
    }
}

fn levy(d: &Words, l: &Levy) -> String {
    let w = d.w;
    let evasion = format!("Anyone caught hiding it pays the tax plus {} times as much again{}.", coins(l.evasion_fine_multiple), if l.evasion_jail_days > 0.0 { format!(" and spends {} days in jail", coins(l.evasion_jail_days)) } else { String::new() });
    let good = if l.good.trim().is_empty() { "anything".to_string() } else { d.good(&l.good) };
    let what = if is_everyone(&l.what) { String::new() } else { format!(" whenever [{}]", l.what.trim()) };
    let jur = &d.jur;
    let res = d.residents();
    let firms = |x: &str| if is_everyone(x) { String::new() } else { format!(" (firms for which [{}])", x.trim()) };
    match l.base {
        LevyBase::Income | LevyBase::Wage | LevyBase::Profit | LevyBase::RentIncome | LevyBase::Interest => {
            let base = match l.base { LevyBase::Income => "all income from wages, profit, rent and interest", LevyBase::Wage => "wages", LevyBase::Profit => "profit paid out to owners", LevyBase::RentIncome => "rent received", _ => "interest received" };
            format!("Takes {} of {base} from {}{res}, withheld each time it is paid, into the treasury of {jur}. People may hide such income; hidden amounts are audited weekly. {evasion}", share(&l.rate), who(&l.who))
        }
        LevyBase::Wealth => format!("Each week takes {} of net worth (a household's money, deposits, goods and property, per adult) from each adult{}{res}, into the treasury of {jur}. {evasion}", share(&l.rate), among(&l.who)),
        LevyBase::LandValue => format!("Each week takes {} of the value of the bare land in {jur} that each household or firm owns{}, into the treasury of {jur}; what stands on the land is not taxed. {evasion}", share(&l.rate), if is_everyone(&l.who) { String::new() } else { format!(" (where whoever answers for the owner is among {})", those(&l.who)) }),
        LevyBase::BuildingValue => format!("Each week takes {} of the value of the buildings in {jur} that each household or firm owns{}, into the treasury of {jur}. {evasion}", share(&l.rate), if is_everyone(&l.who) { String::new() } else { format!(" (where whoever answers for the owner is among {})", those(&l.who)) }),
        LevyBase::Head => format!("Each week charges {} for each person{}{res}, paid by their household into the treasury of {jur}. {evasion}", d.amount(&l.rate), among(&l.who)),
        LevyBase::Sale => format!("Takes {} of every sale of {good} made in {jur}{what} from the seller{}, into the treasury of {jur}. Sellers may keep sales off the books; these are audited weekly. {evasion}", share(&l.rate), firms(&l.who)),
        LevyBase::Import => format!("Charges a duty of {} of the value on {good} bought in from the outside traders{what}{}, into the treasury of {jur}; the importer pays it.", share(&l.rate), if is_everyone(&l.who) { String::new() } else { format!(" when [{}]", l.who.trim()) }),
        LevyBase::Export => format!("Charges a duty of {} of the value on {good} sold out to the outside traders{what}{}, into the treasury of {jur}; the exporter pays it.", share(&l.rate), if is_everyone(&l.who) { String::new() } else { format!(" when [{}]", l.who.trim()) }),
        LevyBase::Payroll => format!("Takes {} of the wages each employer working in {jur} pays{}, from the employer, into the treasury of {jur}. {evasion}", share(&l.rate), firms(&l.who)),
        LevyBase::Inheritance => format!("Takes {} of the estate of anyone who dies{}{res}, into the treasury of {jur}, before the heirs receive it.", share(&l.rate), among(&l.who)),
        LevyBase::Toll => {
            let spec = super::index::PlaceSpec::parse(w, &l.place);
            let n = w.places.iter().filter(|p| spec.matches(w, p.id) && super::ctx::binds_at(w, d.jid, p.id)).count();
            let place = match spec { super::index::PlaceSpec::Type(t) => format!("any {} ({})", w.codex.buildings[t.ix()].name, w.codex.buildings[t.ix()].gloss), _ => format!("the {}", l.place.trim()) };
            format!("Charges {} to {} each time they enter {place} in {jur}{what} ({} such place{} at present), into the treasury of {jur}. Those who will not pay may slip past and risk being caught. {evasion}", d.amount(&l.rate), who(&l.who), n, if n == 1 { "" } else { "s" })
        }
        LevyBase::Vacancy => format!("Each week charges the owner {} for each dwelling or room in {jur} standing empty{}, into the treasury of {jur}. {evasion}", d.amount(&l.rate), if is_everyone(&l.who) { String::new() } else { format!(" (where whoever answers for the owner is among {})", those(&l.who)) }),
        LevyBase::Nuisance => format!("Each week charges each firm in {jur}{} {} for each unit of nuisance its lines make (a recipe's nuisance per station worked a day), into the treasury of {jur}. {evasion}", firms(&l.who), d.amount(&l.rate)),
        LevyBase::FirmProfit => format!("Takes {} of what each firm working in {jur}{} makes over its costs, each day it makes a profit, from the firm, into the treasury of {jur}. {evasion}", share(&l.rate), firms(&l.who)),
    }
}

fn priced(d: &Words, target: &str, skill: &str) -> String {
    match resolve_priced(&d.w.codex, target, skill) {
        Some(Priced::Good(g)) => { let x = &d.w.codex.goods[g.ix()]; format!("the price of a {} of {} ({})", x.unit, x.name, x.gloss) }
        Some(Priced::Wage(Some(s))) => format!("the hourly wage of a {}", d.w.codex.skills[s.ix()].role),
        Some(Priced::Wage(None)) => "an hour's wage".to_string(),
        Some(Priced::Rent) => "the rent of a dwelling or room for a day".to_string(),
        Some(Priced::Interest) => "the daily rate of interest on a loan".to_string(),
        None => format!("\"{target}\" (which names nothing here)"),
    }
}

fn selector(s: &Selector) -> String {
    let n = s.n.max(1);
    match s.pick {
        Pick::Subject => "the subject".to_string(),
        Pick::All => who(&s.filter),
        Pick::Random if n == 1 => format!("one person chosen at random from {}", those(&s.filter)),
        Pick::Random => format!("{n} people chosen at random from {}", those(&s.filter)),
        Pick::Top if n == 1 => format!("the one highest by [{}] among {}", s.by.trim(), those(&s.filter)),
        Pick::Top => format!("the {n} highest by [{}] among {}", s.by.trim(), those(&s.filter)),
        Pick::Bottom if n == 1 => format!("the one lowest by [{}] among {}", s.by.trim(), those(&s.filter)),
        Pick::Bottom => format!("the {n} lowest by [{}] among {}", s.by.trim(), those(&s.filter)),
    }
}

fn purse(p: &Purse) -> String {
    match p {
        Purse::Treasury => "the treasury".to_string(),
        Purse::Subject => "the subject".to_string(),
        Purse::People(s) if s.pick == Pick::Subject => "the subject".to_string(),
        Purse::People(s) if s.pick == Pick::All => if is_everyone(&s.filter) { "every person".to_string() } else { format!("each of those for whom [{}]", s.filter.trim()) },
        Purse::People(s) if s.n <= 1 => selector(s),
        Purse::People(s) => format!("each of {}", selector(s)),
        Purse::Holder { office } => format!("the holder of the office of {office}"),
    }
}

fn recipient(w: &World, r: &Recipient, jur: &str) -> String {
    match r {
        Recipient::State => format!("the state ({jur})"),
        Recipient::Person { id } => w.persons.get(id.ix()).map(|p| format!("the household of {}", p.full_name())).unwrap_or_else(|| format!("person {} (who does not exist)", id.0)),
        Recipient::Occupants => "its occupants (those who work in a firm, as a co-operative; the household living in a dwelling)".to_string(),
        Recipient::Auction => "the richest household able to bid, which pays the treasury up to 110% of its value".to_string(),
        Recipient::Landless => "households that own no land (the occupants first, then those who work there, then the poorest)".to_string(),
        Recipient::People(s) => format!("the households of {}, one each in turn", selector(s)),
    }
}

fn property(d: &Words, what: Holding, select: &str, to: &Recipient, compensation: f32) -> String {
    let w = d.w;
    let jur = &d.jur;
    let comp = if compensation <= 0.0 { "with no compensation".to_string() } else { format!("with {} of its value paid to the former owners from the treasury (as far as the treasury can pay)", pct(compensation)) };
    let (things, n) = match what {
        Holding::Land => ("plot of land (with what stands on it)", w.parcels.iter().filter(|p| super::ctx::within(w, p.jur, d.jid) && crate::scope::parcel_bool(w, select, p.id, false)).count()),
        Holding::Firm => ("firm", w.firms.iter().filter(|f| f.open && super::ctx::binds_at(w, d.jid, super::ctx::firm_place(w, f.id)) && crate::scope::firm_bool(w, select, f.id, false)).count()),
    };
    let state = if what == Holding::Firm && matches!(to, Recipient::State) { " A firm taken by the state becomes an agency of it." } else { "" };
    format!("every {things} in {jur} for which [{}] ({n} at present) passes to {}, {comp}. An owner who loses by it may refuse; it is then taken only if an enforcer is willing to take it.{state}", select.trim(), recipient(w, to, jur))
}

fn effect(d: &Words, e: &Effect) -> String {
    match e {
        Effect::Pay { from, to, amount: a } => {
            let basis = if matches!(from, Purse::Treasury) { "reckoned on each payee; paid pro rata if the treasury is short" } else { "reckoned on each payer, who pays what they can" };
            format!("a payment of {} from {} to {} ({basis})", d.amount(a), purse(from), purse(to))
        }
        Effect::SetStatus { whom, status, on } => format!("the status \"{}\" is {} {}", status.trim(), if *on { "given to" } else { "taken from" }, selector(whom)),
        Effect::Punish { whom, sanction: s, reason } => format!("punishment without trial of {}{}: {}", selector(whom), if reason.trim().is_empty() { String::new() } else { format!(" for \"{}\"", reason.trim()) }, d.sanction(s)),
        Effect::MoveProperty { what, select, to, compensation } => property(d, *what, select, to, *compensation),
        Effect::Seat { office, whom } => format!("{} (the first, if several) is installed in the office of {office}", selector(whom)),
        Effect::SwapHomes { a, b } => format!("the household of {} and the household of {} (the first of each) exchange homes; a home its household owned changes owner with it", selector(a), selector(b)),
        Effect::Give { whom, good, quantity } => {
            let q = match constant(quantity) { Some(v) => coins(v), None => format!("[{}]", quantity.trim()) };
            format!("the treasury buys {q} of {} at market for each of {} (as much as the market and the treasury can supply)", d.good(good), selector(whom))
        }
    }
}

fn event_name(e: EventKind) -> &'static str {
    match e {
        EventKind::Birth => "a child is born (the child is the subject)",
        EventKind::Death => "someone dies (the dead person is the subject)",
        EventKind::Marriage => "someone marries (each spouse in turn is the subject)",
        EventKind::ComingOfAge => "someone comes of age (they are the subject)",
        EventKind::Conviction => "someone is convicted (they are the subject)",
        EventKind::Hire => "someone is taken on (they are the subject)",
        EventKind::Immigration => "someone settles in the town (they are the subject)",
        EventKind::Election => "someone wins an election (they are the subject)",
        EventKind::Enactment => "a statute is enacted (its sponsor, if a townsperson, is the subject)",
        EventKind::Eviction => "a household is put out of its home (its head is the subject)",
        EventKind::Closure => "a firm shuts for good (its manager or principal owner is the subject)",
        EventKind::Discovery => "something is discovered",
        EventKind::Calamity => "a hazard strikes",
    }
}

fn method(m: &VoteMethod) -> String {
    match m {
        VoteMethod::Plurality => "most first choices wins (block voting where several seats are filled)".into(),
        VoteMethod::Runoff => "the top two face a second round unless one has a majority".into(),
        VoteMethod::Ranked => "ranked ballots (instant runoff; the single transferable vote where several seats are filled)".into(),
        VoteMethod::Approval => "most approvals wins".into(),
        VoteMethod::Borda => "points by rank".into(),
        VoteMethod::Proportional { formula, threshold, waiver_seats, open, overhang } => {
            let f = match formula { Formula::Dhondt => "D'Hondt", Formula::SainteLague => "Sainte-Lague", Formula::LargestRemainder => "largest remainders" };
            let mut s = format!("seats in proportion to each list's votes ({f}");
            if *threshold > 0.0 { s.push_str(&format!("; a list needs {} of the list vote", pct(*threshold))); if *waiver_seats > 0 { s.push_str(&format!(" or {} seat{} won elsewhere", waiver_seats, if *waiver_seats == 1 { "" } else { "s" })); } }
            if *open { s.push_str("; voters may reorder a list"); }
            if *overhang { s.push_str("; seats won beyond a list's share are kept and the body grows"); }
            s.push(')');
            s
        }
    }
}

fn selection(s: &Selection) -> String {
    match s {
        Selection::Fixed => "not refilled automatically".to_string(),
        Selection::Election { method: m, franchise, weight, candidacy } => {
            let wt = if constant(weight) == Some(1.0) { "one vote each".to_string() } else { format!("each ballot counting [{}]", weight.trim()) };
            format!("by election, {}; voters are {}, {wt}; candidates must satisfy [{}]", method(m), those(franchise), candidacy.trim())
        }
        Selection::Lottery { pool } => format!("by lot from {}", those(pool)),
        Selection::Heredity => "by heredity (the eldest living child of the last holder, failing that their nearest kin)".to_string(),
        Selection::Appointment { appointer, consent } => format!("by appointment of the {appointer}{}", consent.as_ref().map(|(b, s)| format!(", standing only if the {b} consents by more than {}", pct(*s))).unwrap_or_default()),
        Selection::Merit { score } => format!("by merit (the highest [{}] among the eligible)", score.trim()),
        Selection::Cooptation => "by co-optation (the sitting members, or the outgoing holder, choose)".to_string(),
        Selection::Auction => "by sale to the highest bidder, the proceeds going to the treasury".to_string(),
        Selection::Force => "by force (whoever commands the strongest armed following holds it)".to_string(),
        Selection::Investiture { body, majority, attempts, fallback, posts } => format!("by investiture: whenever the {body} is returned (or the office falls vacant) the parties in it form a coalition - the largest party's leader trying first, inviting the parties nearest in mind and sharing the posts by seats - and the {body} invests the formateur {}; {} attempt{} are allowed, after which {}{}",
            match majority { Majority::Absolute => "by an absolute majority (more ayes than half its seats)", Majority::Simple => "by a simple majority (more ayes than noes)", Majority::Negative => "unless a majority of its seats votes against" },
            attempts, if *attempts == 1 { "" } else { "s" },
            match fallback { Fallback::Caretaker => "the outgoing holder (or whoever came nearest) governs as caretaker and formation begins again a week later".to_string(), Fallback::Dissolve => format!("the {body} is dissolved and a fresh election held"), Fallback::Plurality => "whoever had the most ayes is invested".to_string() },
            if posts.is_empty() { String::new() } else { format!("; the coalition shares out the posts of {}", posts.join(", ")) }),
        Selection::Indirect { college } => match college {
            College::Body { name } => format!("by the members of the {name}"),
            College::Districts { under, electors, winner_take_all, method: m } => format!("through a college of electors returned by the districts{} - [{}] each - chosen by their people ({}), {}", if under.trim().is_empty() { String::new() } else { format!(" of {}", under.trim()) }, electors.trim(), method(m), if *winner_take_all { "each district's electors all going to its winner" } else { "each district's electors shared by its vote" }),
        },
    }
}

fn term(days: u32) -> String { if days == 0 { "for life".to_string() } else { format!("for terms of {days} days") } }

fn power(p: &Power) -> &'static str {
    match p {
        Power::Decree => "decree (enact and repeal statutes alone)", Power::Command => "command (direct the watch and the agencies that name it)", Power::Pardon => "pardon (release prisoners)",
        Power::Judge => "judge (decide cases)", Power::Appoint => "appoint (name holders where a selection says it appoints)",
    }
}

fn steps(steps: &[Step]) -> Vec<String> {
    steps.iter().map(|x| match x {
        Step::Assent { office } => format!("the assent of the {office}"),
        Step::Body { name, threshold } => format!("a vote of the {name} with more than {} in favour", pct(*threshold)),
        Step::Chamber { name, threshold, blocs, overrides } => format!("a vote of the {name} with more than {} in favour{}{}", pct(*threshold),
            if blocs.is_empty() { String::new() } else { format!(", and as much among the voting members of each of these blocs: {}", blocs.iter().map(|e| format!("[{}]", e.trim())).collect::<Vec<_>>().join(", ")) },
            if overrides.is_empty() { String::new() } else { format!(" - unless, if it rejects, {} overrule it", overrides.iter().map(|(b, s)| format!("the {b} with more than {}", pct(*s))).collect::<Vec<_>>().join(" and then ")) }),
        Step::Referendum { franchise, weight, threshold, turnout } => format!("a referendum of {}{} with more than {} in favour{}", those(franchise), if constant(weight) == Some(1.0) { String::new() } else { format!(" (each ballot counting [{}])", weight.trim()) }, pct(*threshold), if *turnout > 0.0 { format!(" and at least {} turning out", pct(*turnout)) } else { String::new() }),
        Step::Districts { under, share, by } => format!("the assent of at least {} of the districts{} - each by {}", pct(*share), if under.trim().is_empty() { String::new() } else { format!(" of {}", under.trim()) }, match by { Ratify::Body { name } => format!("its own body called the {name}"), Ratify::Referendum => "a vote of its people".to_string() }),
    }).collect()
}

fn proposers(list: &[Proposer]) -> Vec<String> {
    list.iter().map(|x| match x {
        Proposer::Office { name } => format!("the {name}"),
        Proposer::Body { name } => format!("any member of the {name}"),
        Proposer::Initiative { franchise, signatures } => format!("anyone among {} who gathers the signatures of {} of them", those(franchise), pct(*signatures)),
    }).collect()
}

fn removal(r: &[Step], by: &[Proposer]) -> String {
    if r.is_empty() { return String::new(); }
    format!(" It can be ended early if {} set it going and it passes {}.", proposers(by).join(" or "), steps(r).join("; then "))
}

fn matters(list: &[Matter]) -> String {
    list.iter().map(|m| if m.about.trim().is_empty() { format!("{} clauses", m.clause.trim()) } else { format!("{} clauses on {}", m.clause.trim(), m.about.trim()) }).collect::<Vec<_>>().join(", ")
}

fn procedure(p: &ProcedureDef, jur: &str) -> String {
    let what = match (p.constitutional, p.matters.is_empty()) {
        (true, true) => "the constitution (offices, bodies, procedures, competences and rights) is changed".to_string(),
        (false, true) => "ordinary statutes are made".to_string(),
        (true, false) => format!("constitutional bills touching {} are made (other bills follow the general procedure)", matters(&p.matters)),
        (false, false) => format!("bills touching {} are made (other bills follow the general procedure)", matters(&p.matters)),
    };
    if p.proposers.is_empty() && p.steps.is_empty() {
        if !p.matters.is_empty() { return format!("Ends any special procedure for {} in {jur}: such bills follow the general procedure.", matters(&p.matters)); }
        return format!("Sets how {what} in {jur}: nobody may propose, so it has no lawmaking of its own (only a holder of the decree power, or a higher jurisdiction, can legislate).");
    }
    let st = steps(&p.steps);
    let veto = match &p.veto {
        None => String::new(),
        Some(v) => {
            let req = v.required();
            if req.is_empty() { format!(" The {} may veto, and the veto is final.", v.office) } else { format!(" The {} may veto; it is overridden only if {}.", v.office, req.iter().map(|(b, s)| format!("the {b} votes more than {} to override", pct(*s))).collect::<Vec<_>>().join(" and ")) }
        }
    };
    format!("Sets how {what} in {jur}: a bill may be proposed by {}; it then {}.{veto}", proposers(&p.proposers).join(", or by "), if st.is_empty() { "becomes law at once".to_string() } else { format!("needs, in order, {}", st.join("; then ")) })
}

fn constituency(c: &Constituency, seats: u32, w: &World, jid: JurId) -> String {
    match c {
        Constituency::AtLarge => format!("{} returned by the whole jurisdiction", plural(seats, "seat", "seats")),
        Constituency::EachDistrict { under, seats_each } => {
            let parent = if under.trim().is_empty() { Some(jid) } else { w.polity.jur_by_name(under) };
            let n = parent.map(|p| w.polity.children(p).len()).unwrap_or(0);
            format!("{} from each district{} ({} district{} now)", plural(*seats_each, "seat", "seats"), if under.trim().is_empty() { String::new() } else { format!(" of {}", under.trim()) }, n, if n == 1 { "" } else { "s" })
        }
        Constituency::Named { districts } => format!("{} returned by {} together", plural(seats, "seat", "seats"), districts.join(", ")),
        Constituency::Apportioned { under, by, min_each, single_member } => format!("{} shared among the districts{} by {} (at least {} each){}", plural(seats, "seat", "seats"), if under.trim().is_empty() { String::new() } else { format!(" of {}", under.trim()) }, by.trim(), min_each, if *single_member { ", each returned one seat at a time from sub-districts" } else { "" }),
    }
}

fn agency(d: &Words, a: &AgencyDef) -> String {
    let w = d.w;
    let tasks: Vec<String> = a.tasks.iter().map(|t| match t {
        Task::Upkeep { works } => if works.is_empty() { format!("keeping up the public works of {}", d.jur) } else { format!("keeping up the {}", works.join(", ")) },
        Task::Operate { recipes, pricing } => {
            let p = match pricing { Pricing::Free => "giving what they yield away".to_string(), Pricing::Cost => "selling what they yield at cost".to_string(), Pricing::Set { price } => format!("selling what they yield at {}", d.amount(price)), Pricing::Market => "selling what they yield as a firm would".to_string() };
            let names: Vec<String> = recipes.iter().map(|r| match w.codex.recipe_named(r) { Some(id) => { let rc = &w.codex.recipes[id.ix()]; format!("{} (making {})", rc.name, rc.outputs.iter().map(|(g, _)| w.codex.goods[g.ix()].name.clone()).collect::<Vec<_>>().join(" and ")) } None => format!("\"{r}\"") }).collect();
            format!("running {} and {p}", names.join(", "))
        }
        Task::Build { building, count, where_ } => format!("putting up {} {} on public or bought land{}", count, if building.trim().is_empty() { w.codex.buildings.get(w.codex.landmarks.house.ix()).map(|b| b.name.clone()).unwrap_or_else(|| "dwellings".into()) } else { building.trim().to_string() }, if is_everyone(where_) { String::new() } else { format!(" where [{}]", where_.trim()) }),
        Task::Stock { good, target, max_price } => format!("buying and holding up to {} of {}{}", coins(*target), d.good(good), if max_price.trim().is_empty() { String::new() } else { format!(" at no more than [{}] a unit", max_price.trim()) }),
        Task::Distribute { good, quantity, who: x } => format!("handing out [{}] of {} a day to {}", quantity.trim(), d.good(good), who(x)),
        Task::Lend { rate, who: x, limit } => format!("lending at {}% a day to {}{}", coins(rate * 100.0), who(x), if limit.trim().is_empty() { String::new() } else { format!(", up to [{}] each", limit.trim()) }),
        Task::Bank { pays } => format!("taking deposits at {}% a day", coins(pays * 100.0)),
        Task::Enforce { posts, mandate, armed, .. } => format!("enforcing {} as {} watch posted where [{}]", if mandate.is_empty() { format!("the statutes of {}", d.jur) } else { mandate.iter().map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(", ") }, if *armed { "an armed" } else { "an unarmed" }, posts.trim()),
        Task::Clerk => "keeping the registers, auditing the taxes and conducting the assessments".to_string(),
        Task::Inspect => "watching the enforcers and officials themselves".to_string(),
        Task::Research { subject } => format!("study in {}", subject.trim()),
        Task::Policy { mandate, rate_min, rate_max, issue } => format!("monetary policy: each week its head reads {} and sets the rate it lends at between {}% and {}% a day (paying half of it on deposits){}",
            match mandate { Mandate::Prices { target } => format!("the yearly rise of prices against a mandate of {}%", coins(target * 100.0)), Mandate::Employment { target } => format!("the share out of work against a mandate of {}%", coins(target * 100.0)), Mandate::Peg { good, price } => format!("the price of {} against a peg of {} coins", d.good(good), coins(*price)) },
            coins(rate_min * 100.0), coins(rate_max * 100.0), if *issue > 0.0 { format!(", issuing coin into its till or withdrawing it, up to {} coins a week", coins(*issue)) } else { String::new() }),
    }).collect();
    let wage = if a.wage > 0.0 { format!("{} coins an hour", coins(a.wage)) } else { "the going wage".to_string() };
    let budget = if a.budget > 0.0 { format!("up to {} coins a day from the treasury of {}", coins(a.budget), d.jur) } else { "no grant: it lives on what it earns".to_string() };
    let head = if a.head.trim().is_empty() { "Nobody directs it; it follows its mandate as its manager sees fit.".to_string() } else { format!("It answers to the {}.", a.head.trim()) };
    format!("Founds (or gives a new mandate to) the agency \"{}\" of {}: a firm owned by the state, charged with {}. It may engage {} at {} from {}, and has {}. {head}", a.name.trim(), d.jur, tasks.join("; "), plural(a.staff, "hand", "hands"), wage, those(&a.eligibility), budget)
}

fn clause(d: &Words, c: &Clause) -> String {
    let w = d.w;
    let jur = d.jur.as_str();
    match c {
        Clause::Conduct(c) => conduct(d, c),
        Clause::Levy(l) => levy(d, l),
        Clause::Transfer(t) => format!("Pays {} {} from the treasury of {jur} to {}{}; a child's payment goes to the head of their household. {}", d.amount(&t.amount), every(t.period), who(&t.who), d.residents(), match t.shortfall {
            Shortfall::Arrears if t.period != Period::Once => "If the treasury cannot pay everyone in full (after its own servants), everyone is paid the same share of what they are owed, and the rest is owed to them as arrears, paid with later payments as funds allow for as long as this stands.",
            _ => "If the treasury cannot pay everyone in full (after its own servants), everyone is paid the same share of what they are owed, and the rest is not owed.",
        }),
        Clause::Subsidy(x) => match resolve_priced(&w.codex, &x.target, &x.skill) {
            Some(Priced::Wage(_)) => format!("The treasury of {jur} pays employers {} of {} for each worker among {}{}, as far as it has the coins.", share(&x.fraction), priced(d, &x.target, &x.skill), those(&x.who), d.residents()),
            _ => format!("The treasury of {jur} pays {} of {} for {}{}, as far as it has the coins.", share(&x.fraction), priced(d, &x.target, &x.skill), who(&x.who), d.residents()),
        },
        Clause::Price(p) => {
            let party = match resolve_priced(&w.codex, &p.target, &p.skill) { Some(Priced::Wage(_)) => "worker", Some(Priced::Rent) => "tenant", Some(Priced::Interest) => "borrower", _ => "buyer" };
            let bound = match (p.min.trim().is_empty(), p.max.trim().is_empty()) {
                (false, false) => format!("must be at least {} and at most {}", d.amount(&p.min), d.amount(&p.max)),
                (false, true) => format!("must be at least {}", d.amount(&p.min)),
                (true, false) => format!("must be at most {}", d.amount(&p.max)),
                (true, true) => "has no limit (this rule does nothing)".to_string(),
            };
            let breakers = match party { "worker" => "Employers", "tenant" => "Landlords", "borrower" => "Lenders", _ => "Sellers" };
            format!("{} {bound}{}{}. {breakers} may break the limit off the books and risk the penalty: {}.", capital(&priced(d, &p.target, &p.skill)), if is_everyone(&p.who) { String::new() } else { format!(" where the {party} is among {}", those(&p.who)) }, d.here(), d.sanction(&p.sanction))
        }
        Clause::Status(r) => {
            let gains: Vec<String> = r.gain.iter().map(|g| match g {
                StatusGain::Auto { when } => format!("automatically, each morning, by {}", who(when)),
                StatusGain::Purchase { fee, who: e } => format!("by purchase for {} paid to the treasury, open to adults among {} (each buys it only if it is worth the fee to them)", d.amount(fee), those(e)),
                StatusGain::Appoint { by_office, count } => format!("by appointment of the {by_office} ({}; a townsperson in that seat favours those they care for, the player chooses for themselves)", if *count == 0 { "no fixed number".to_string() } else { format!("at most {count} holders at a time") }),
                StatusGain::Lottery { pool, count, period } => format!("by lot: {count} drawn from {}, {}", those(pool), if *period == Period::Once { "once, when this takes effect".to_string() } else { format!("when this takes effect and again {}, each draw replacing the last", every(*period)) }),
                StatusGain::Rank { score, top, pool, period } => format!("by rank: the {top} highest by [{}] among {}, {}", score.trim(), those(pool), if *period == Period::Once { "once, when this takes effect".to_string() } else { format!("when this takes effect and again {}, each ranking replacing the last", every(*period)) }),
                StatusGain::Birth => "at birth, by a child with a parent who holds it".to_string(),
            }).collect();
            let losses: Vec<String> = r.lose.iter().map(|l| match l { StatusLoss::When { when } => format!("when [{}]", when.trim()), StatusLoss::AfterDays { days } => format!("{days} days after it was gained") }).collect();
            format!("Creates the legal status \"{}\"{}{}. It is gained {}. It is lost {}.", r.name, if r.description.trim().is_empty() { String::new() } else { format!(" ({})", r.description.trim()) }, if d.local { format!(" for those living in {jur}") } else { String::new() },
                if gains.is_empty() { "only when a sanction or an event rule gives it".to_string() } else { gains.join("; or ") },
                if losses.is_empty() { "never, unless a sanction, an event rule or the repeal of this statute removes it".to_string() } else { losses.join("; or ") })
        }
        Clause::Event(e) => {
            let days = &w.codex.culture.weekdays;
            let trigger = match &e.trigger {
                Trigger::Schedule { period: Period::Once, .. } => "Once, when this takes effect".to_string(),
                Trigger::Schedule { period: Period::Day, hour, .. } => format!("Every day at {}", clock(*hour)),
                Trigger::Schedule { period: Period::Week, weekday, hour } => format!("Every {} at {}", days.get((*weekday % 7) as usize).cloned().unwrap_or_else(|| format!("day {}", weekday % 7)), clock(*hour)),
                Trigger::Schedule { period: Period::Year, hour, .. } => format!("On the first day of each year at {}", clock(*hour)),
                Trigger::Event { event } => format!("Whenever {}{}", event_name(*event), if d.local { format!(", if they live in {jur}") } else { String::new() }),
            };
            let cond = if is_everyone(&e.condition) { String::new() } else { format!(", if [{}]", e.condition.trim()) };
            let effects: Vec<String> = e.effects.iter().map(|x| effect(d, x)).collect();
            format!("{trigger}{cond}: {}.{}", effects.join("; then "), if d.local { format!(" People are chosen from those living in {jur}.") } else { String::new() })
        }
        Clause::Property(p) => format!("When this takes effect, {}", property(d, p.what, &p.select, &p.to, p.compensation)),
        Clause::Office(o) => {
            let powers = if o.powers.is_empty() { "no powers of its own".to_string() } else { o.powers.iter().map(power).collect::<Vec<_>>().join(", ") };
            let holder = match o.holder.trim() {
                "" => "the first holder is chosen by the rule above".to_string(),
                "player" => "the player holds it first".to_string(),
                "keep" => "whoever holds it now stays".to_string(),
                id => id.parse::<usize>().ok().and_then(|i| w.persons.get(i)).map(|p| format!("{} holds it first", p.full_name())).unwrap_or_else(|| format!("person {id} holds it first")),
            };
            let limit = if o.term_limit > 0 { format!(", at most {} term{} for any one person", o.term_limit, if o.term_limit == 1 { "" } else { "s" }) } else { String::new() };
            let dissolve = if o.may_dissolve.is_empty() { String::new() } else { format!(" It may send the {} to an early election.", o.may_dissolve.join(" and the ")) };
            let decree = if o.decree_matters.is_empty() || !o.powers.contains(&Power::Decree) { String::new() } else { format!(" Its decrees may touch only {}.", o.decree_matters.iter().map(|m| if m.about.trim().is_empty() { m.clause.clone() } else { format!("{} on {}", m.clause, m.about) }).collect::<Vec<_>>().join(", ")) };
            let regent = match o.regent.trim() { "" => String::new(), r if r.eq_ignore_ascii_case("kin") => " While the heir is a child, their nearest grown kin holds it as regent until they come of age.".to_string(), r => format!(" While the heir is a child, the {r} holds it as regent until they come of age.") };
            let with = if o.serves_with.trim().is_empty() { String::new() } else { format!(" Its term runs with the {}'s: each time the {} is returned whole at an election, the office is filled afresh.", o.serves_with.trim(), o.serves_with.trim()) };
            format!("Creates or replaces the office of {} in {jur}, with {powers}. It is filled {}. It is held {}{limit}, pays {} coins a day from the treasury, and is open to {}; {holder}.{}{dissolve}{decree}{regent}{with}", o.name, selection(&o.selection), term(o.term_days), coins(o.salary), those(&o.eligibility), removal(&o.removal, &o.removal_by))
        }
        Clause::Body(b) => {
            let groups = b.seat_groups();
            let parts: Vec<String> = groups.iter().map(|g| {
                let roll = if is_everyone(&g.roll) { String::new() } else { format!(", voted for by those on the roll [{}]", g.roll.trim()) };
                let classes = if g.classes > 1 { format!(", in {} classes elected in turn", g.classes) } else { String::new() };
                let comp = if g.compensatory { ", filled last so that the whole body matches this list vote" } else { "" };
                format!("{}{} {}{roll}{classes}{comp}", if g.name.trim().is_empty() { String::new() } else { format!("{}: ", g.name.trim()) }, constituency(&g.constituency, g.seats, w, d.jid), selection(&g.selection))
            }).collect();
            let limit = if b.term_limit > 0 { format!(", at most {} term{} each", b.term_limit, if b.term_limit == 1 { "" } else { "s" }) } else { String::new() };
            format!("Creates or replaces the body called the {} in {jur}, of {} seats: {}. Members sit {}{limit}, are paid {} coins a day each, and must be among {}. Bodies elected by district follow the district lines in force at each election.{}", b.name, b.total_seats(), parts.join("; "), term(b.term_days), coins(b.salary), those(&b.eligibility), removal(&b.removal, &b.removal_by))
        }
        Clause::Procedure(p) => procedure(p, jur),
        Clause::Unit(u) => {
            let mut pay = if u.wage > 0.0 { format!("{} coins an hour", coins(u.wage)) } else { "the going wage".to_string() };
            if u.fine_share > 0.0 { pay.push_str(&format!(", plus {} of each fine they bring in", pct(u.fine_share))); }
            if u.bounty > 0.0 { pay.push_str(&format!(", plus {} coins for each conviction", coins(u.bounty))); }
            if u.quota_per_week > 0.0 { pay.push_str(&format!(", less {} coins for each conviction short of {} a week", coins(u.quota_penalty), coins(u.quota_per_week))); }
            let shift = match u.shift { Shift::Split => "split between day and evening", Shift::Day => "by day", Shift::Evening => "in the evening", Shift::Night => "by night" };
            let mandate = if u.mandate.is_empty() { format!("all the statutes of {jur}") } else { format!("only {}", u.mandate.iter().map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(", ")) };
            let commander = if u.commander.trim().is_empty() { "They answer to nobody and uphold the statutes as each sees fit".to_string() } else { format!("They are commanded by the {}", u.commander) };
            format!("Creates or replaces the watch \"{}\" of {jur} (an agency that enforces): {} {} enforcers engaged from {}, each paid {pay}. They patrol the places for which [{}], {shift}, and enforce {mandate}. {commander}.", u.name, u.staff, if u.armed { "armed" } else { "unarmed" }, those(&u.eligibility), u.posts.trim())
        }
        Clause::Instrument(i) => {
            let on = i.on;
            match &i.kind {
                InstrumentKind::InformerReward { share: sh, flat } => if on { format!("Whoever reports an offence in {jur} that ends in conviction is paid {} of the fine plus {} coins.", pct(*sh), coins(*flat)) } else { format!("Ends the reward for informers in {jur}.") },
                InstrumentKind::Checkpoint { places } => if on { format!("Enforcers stop and check everyone passing through the places in {jur} for which [{}].", places.trim()) } else { format!("Removes the checkpoints at the places in {jur} for which [{}].", places.trim()) },
                InstrumentKind::Registry { of } => {
                    let name = match of { Register::Births => "births", Register::Property => "property", Register::Income => "income", Register::Trade => "trade", Register::Residence => "residence", Register::Employment => "employment", Register::Lending => "loans and deposits" };
                    if on { format!("The clerks of {jur} keep a register of {name}; offences that leave a trace in it are far likelier to surface (it needs clerks to keep it).") } else { format!("The register of {name} in {jur} is closed.") }
                }
                InstrumentKind::Search { who: e, per_week } => if on { format!("The homes of {} in {jur} are searched about {} a week.", those(e), if (*per_week - 1.0).abs() < 1e-6 { "once".to_string() } else { format!("{} times", coins(*per_week)) }) } else { format!("Ends the searches of the homes of {} in {jur}.", those(e)) },
                InstrumentKind::Watchpost { places } => if on { format!("A fixed post watches, day and night, the places in {jur} for which [{}].", places.trim()) } else { format!("Removes the watchposts at the places in {jur} for which [{}].", places.trim()) },
                InstrumentKind::Inspectors { count, wage } => if on { format!("{jur} engages {} (an agency with an inspecting task) at {} to watch the enforcers and officials themselves; bribes offered and taken are likelier to come to light.", plural(*count, "inspector", "inspectors"), if *wage > 0.0 { format!("{} coins an hour", coins(*wage)) } else { "the going wage".to_string() }) } else { format!("Dismisses the inspectors of {jur}.") },
            }
        }
        Clause::Court(c) => {
            let how = match &c.mode {
                CourtMode::Summary => "the enforcer who makes an arrest decides guilt and applies the penalty on the spot".to_string(),
                CourtMode::Judge { office } => format!("the holder of the office of {office} hears each case and convicts unless they reject the statute strongly enough"),
                CourtMode::Jury { size, pool } => format!("each case is decided by a jury of {size} drawn by lot from {}, who vote by their own view of the statute", those(pool)),
                CourtMode::Bench { body } => format!("the members of the {body} sit as judges ({} on each case)", if c.seats == 0 { "all of them".to_string() } else { c.seats.to_string() }),
            };
            let review = if c.review { " The court may hear a challenge to a statute and strike it, or a clause of it, if it offends a right or exceeds its level's competence - if someone brings the challenge and the judges choose to strike." } else { "" };
            format!("In {jur}, {how}.{review}")
        }
        Clause::Assessment(a) => super::assess::describe(w, a, d.jid),
        Clause::Clerks { count, wage } => format!("{jur} engages {} (an agency with a clerking task) at {} to keep its registers, audit its taxes and conduct its assessments.", plural(*count, "clerk", "clerks"), if *wage > 0.0 { format!("{} coins an hour", coins(*wage)) } else { "the going wage".to_string() }),
        Clause::Abolish { name } => format!("Abolishes whatever office, body, watch, agency or party is called \"{}\"; whoever holds, sits or serves in it loses the place.", name.trim()),
        Clause::Research { field: f, per_day } => {
            let what = match (w.codex.field_named(f), w.codex.tech_named(f)) { (Some(x), _) => format!("the field of {} ({})", w.codex.fields[x.ix()].name, w.codex.fields[x.ix()].gloss), (None, Some(t)) => format!("the discovery {} ({})", w.codex.techs[t.ix()].name, w.codex.techs[t.ix()].gloss), _ => format!("\"{f}\"") };
            format!("Founds an agency of scholars for {what}, granted up to {} coins a day from the treasury of {jur}. Progress is uncertain.", coins(*per_day))
        }
        Clause::PublicWorks(p) => {
            let project = match p.project { Project::Amenities => "keeping up the public works", Project::Housing => "putting up dwellings owned by the state", Project::None => "no particular project" };
            format!("{jur} founds an agency offering {} at {} to {}, working on {project}.", plural(p.jobs, "public job", "public jobs"), if p.wage > 0.0 { format!("{} coins an hour", coins(p.wage)) } else { "the going wage".to_string() }, those(&p.who))
        }
        Clause::Mint { amount: a, period } => format!("Strikes {} new coins into the treasury of {jur} {}. This creates money.", coins(*a), every(*period)),
        Clause::Repeal { statutes } => {
            let names: Vec<String> = statutes.iter().map(|id| match w.statute(*id) { Some(t) => format!("\"{}\" (statute {})", t.title, id.0), None => format!("statute {} (which does not exist)", id.0) }).collect();
            format!("Repeals {}.", if names.is_empty() { "nothing".to_string() } else { names.join(", ") })
        }
        Clause::Suspend { statutes, days } => {
            let names: Vec<String> = statutes.iter().map(|id| match w.statute(*id) { Some(t) => format!("\"{}\" (statute {})", t.title, id.0), None => format!("statute {} (which does not exist)", id.0) }).collect();
            let span = if *days > 0 { format!("for {} days", days) } else { "while this statute stands".to_string() };
            format!("Suspends {} {span}: what they require, forbid, levy, pay and protect binds nobody meanwhile, while the offices, bodies and agencies they set up stand. They bind again when the suspension ends.", if names.is_empty() { "nothing".to_string() } else { names.join(", ") })
        }
        Clause::Party(p) => format!("Makes the party \"{}\" (or, if it exists, gives it this charter){}{}{}. A party the law makes stands while this statute does, though nobody has joined it.", p.name.trim(),
            if p.admits.trim().is_empty() { String::new() } else { format!("; it admits only {}", those(&p.admits)) },
            if p.leader.trim().is_empty() { String::new() } else { format!("; the {} leads it", p.leader.trim()) },
            if p.organ.trim().is_empty() { String::new() } else { format!("; its organ, the {}, orders its list and chooses its nominees", p.organ.trim()) }),
        Clause::Parties(l) => {
            let mut bits: Vec<String> = Vec::new();
            if l.min_members > 0 || l.min_days > 0 { bits.push(format!("a party must have at least {} member{} and be {} day{} old to put up candidates or lists (parties chartered by law excepted)", l.min_members, if l.min_members == 1 { "" } else { "s" }, l.min_days, if l.min_days == 1 { "" } else { "s" })); }
            if !l.ban.is_empty() { bits.push(format!("the {} {} dissolved and forbidden", l.ban.join(", "), if l.ban.len() == 1 { "is" } else { "are" })); }
            if !l.only.is_empty() { bits.push(format!("only the {} may exist: every other party is dissolved and none may be founded", l.only.join(", "))); }
            if l.stand == PartyStanding::Parties { bits.push("only the nominees of registered parties may stand for elected seats, each party putting up as many as there are seats".to_string()); }
            if !l.vet.trim().is_empty() { bits.push(format!("every candidate must be approved by the {} (its organ, or its leading members): its own nominees pass, others only if they think as it does", l.vet.trim())); }
            if bits.is_empty() { "Lays down the law of parties: nothing beyond what stands.".to_string() } else { format!("The law of parties: {}.", bits.join("; ")) }
        }
        Clause::Lapse { days } => format!("This statute lapses {days} days after it comes into force: it is struck from the book, and the offices and bodies it created are abolished."),
        Clause::Declaration { text, rename_town } => {
            let mut out = String::new();
            if !text.trim().is_empty() { out.push_str(&format!("Declares: \"{}\" This is symbolic and changes nothing by itself.", text.trim())); }
            if !rename_town.trim().is_empty() { if !out.is_empty() { out.push(' '); } out.push_str(&format!("Renames the town to {}.", rename_town.trim())); }
            if out.is_empty() { out.push_str("Declares nothing."); }
            out
        }
        Clause::Zone(z) => {
            let n = w.parcels.iter().filter(|p| super::ctx::within(w, p.jur, d.jid) && crate::scope::parcel_bool(w, &z.where_, p.id, false)).count();
            let mut rules: Vec<String> = Vec::new();
            if !z.allow.is_empty() { rules.push(format!("only {} may be built", z.allow.join(", "))); }
            if !z.forbid.is_empty() { rules.push(format!("no {} may be built", z.forbid.join(", "))); }
            if let Some(s) = z.max_storeys { rules.push(format!("nothing taller than {}", plural(s, "storey", "storeys"))); }
            if let Some(u) = z.max_units { rules.push(format!("no building of more than {}", plural(u, "unit", "units"))); }
            if let Some(l) = z.min_lot { rules.push(format!("no building on a plot smaller than {l} tiles")); }
            if let Some(m) = z.nuisance_max {
                let barred: Vec<&str> = w.codex.recipes.iter().filter(|r| w.codex.nuisance_of(r.id) > m).map(|r| r.name.as_str()).take(6).collect();
                rules.push(format!("no work making more nuisance than {}{}", coins(m), if barred.is_empty() { " (no recipe of this world makes that much)".to_string() } else { format!(" (which bars, among others, {})", barred.join(", ")) }));
            }
            format!("Zones the land in {jur} for which [{}] ({n} plot{} at present) as \"{}\": {}. What already stands is left standing; building and changes of use must keep to it, unless whoever administers it is paid to look away.", z.where_.trim(), if n == 1 { "" } else { "s" }, z.name.trim(), if rules.is_empty() { "no rule at all".to_string() } else { rules.join("; ") })
        }
        Clause::Districts(dd) => {
            let under = if dd.under.trim().is_empty() { jur.to_string() } else { dd.under.trim().to_string() };
            let how = match &dd.scheme {
                Scheme::Assign { rules } => format!("each plot goes to the district of the first rule it matches - {} - and plots matching none stay where they are", rules.iter().map(|(e, n)| format!("[{}] to {}", e.trim(), n.trim())).collect::<Vec<_>>().join("; ")),
                Scheme::Equal { count, by } => format!("into {} compact, contiguous districts of equal {}", count, match by { Measure::People => "population", Measure::Adults => "numbers of adults", Measure::Land => "land" }),
                Scheme::Drawn { count, favour } => format!("into {} contiguous districts of near-equal population, drawn - by packing their opponents together and spreading their own strength thin - to give those for whom [{}] a majority of the adults in as many districts as can be", count, favour.trim()),
            };
            format!("Redraws the districts of {under}: {how}. Districts keep their names, treasuries and statutes where the new lines overlap them most; a district left with no land is dissolved and its statutes lapse. Bodies elected by district follow the new lines at their next election.")
        }
        Clause::Agency(a) => agency(d, a),
        Clause::Plan(p) => {
            let n = w.firms.iter().filter(|f| f.open && super::ctx::binds_at(w, d.jid, super::ctx::firm_place(w, f.id)) && crate::scope::firm_bool(w, &p.for_, f.id, false)).count();
            let price = if p.price.trim().is_empty() { "at whatever price it sets".to_string() } else { format!("at {}", d.amount(&p.price)) };
            format!("Orders each firm in {jur} for which [{}] ({n} at present) to deliver [{}] of {} a week, {price}. A manager who falls short has committed an offence that the books will show. Penalty: {}.", p.for_.trim(), p.quota.trim(), d.good(&p.good), d.sanction(&p.sanction))
        }
        Clause::Competence(c) => {
            let to = if c.of.trim().is_empty() { "the town".to_string() } else { c.of.trim().to_string() };
            let matters: Vec<String> = c.matters.iter().map(|m| if m.about.trim().is_empty() { format!("{} clauses", m.clause.trim()) } else { format!("{} clauses on {}", m.clause.trim(), m.about.trim()) }).collect();
            let effect = if c.exclusive { "and no other level may legislate on them" } else { "and, being named, it may legislate on nothing else (save the frame of government)" };
            format!("Gives {to} competence over {}, {effect}. Statutes in force that fall outside their level's competence lapse.", matters.join(", "))
        }
        Clause::Right(r) => {
            let what = match &r.protects {
                Protection::Conduct { action, who: x, when } => format!("no statute may forbid or burden {} to {}{}", if is_everyone(x) { "anyone".to_string() } else { those(x) }, act_phrase(*action), if is_everyone(when) { String::new() } else { format!(" when [{}]", when.trim()) }),
                Protection::Equal { by } => format!("no statute's conditions may turn on {}", by.join(", ")),
                Protection::Process { court, max_fine } => format!("no punishment beyond a fine of {} may be imposed except by a {} court", d.amount(max_fine), court.trim()),
                Protection::Property { compensation } => format!("nothing may be taken without {} of its value being paid", pct(*compensation)),
                Protection::LevyCap { base, max_rate } => format!("no levy on {} may exceed {}", base.trim(), share(max_rate)),
                Protection::Franchise { who: x } => format!("{} may not be denied the vote", those(x)),
            };
            format!("Declares the right \"{}\" in {jur} and beneath it: {what}. Statutes that offend it are refused, and a court that may review can strike those already in force.", r.name.trim())
        }
        Clause::Borrow(b) => {
            let who: Vec<&str> = b.lenders.iter().map(|l| match l { Lender::Residents => "households living here", Lender::Firms => "businesses", Lender::Banks => "banks", Lender::Jurisdictions => "other treasuries" }).collect();
            let from = if who.is_empty() { "nobody".to_string() } else { who.join(", ") };
            let ask = if b.compulsory {
                format!("A forced loan: {from} must lend, each in proportion to what they have beyond their needs, at {}% a day", round_pct(b.rate))
            } else {
                format!("It takes the cheapest offers of {from} who choose to lend, at no more than {}% a day", round_pct(b.rate))
            };
            let when = match (b.on_shortfall, b.amount > 0.0) {
                (true, true) => format!("when it cannot pay what falls due, and besides {} {}", coins(b.amount), every(b.period)),
                (true, false) => "when it cannot pay what falls due (a week's worth at a time)".to_string(),
                (false, true) => format!("{} {}", coins(b.amount), every(b.period)),
                (false, false) => "never (nothing says when)".to_string(),
            };
            let order = match b.service { DebtService::First => "before its other outlays", DebtService::Last => "from what is left after its other outlays" };
            let default = match b.on_default {
                DebtDefault::Arrears => "what it cannot pay stays owed, with interest, and falls due again with the next payment",
                DebtDefault::Reschedule => "the rest of the note is spread afresh over its full term",
                DebtDefault::Partial => "what it cannot pay is written off, and the lenders lose it",
            };
            format!("The treasury of {jur} may borrow up to {} owed at once, {when}. {ask}; each note is repaid with its interest in equal weekly parts over {} weeks, {order}. If it cannot pay what falls due, {default}.", coins(b.limit), b.term_weeks)
        }
        Clause::Reserve(r) => {
            let n = w.econ.banks.iter().filter(|b| w.firms.get(b.ix()).is_some_and(|f| f.open) && super::ctx::binds_at(w, d.jid, super::ctx::firm_place(w, **b)) && crate::scope::firm_bool(w, &r.who, **b, false)).count();
            format!("Requires each bank working in {jur}{} ({n} at present) to keep in its till at least {} of what it owes its depositors, lending none of it.", if is_everyone(&r.who) { String::new() } else { format!(" for which [{}]", r.who.trim()) }, share(&r.ratio))
        }
    }
}

/// See `law::describe`.
pub fn describe(w: &World, s: &Statute) -> Vec<String> {
    let jid = resolve_jur(w, s);
    let local = jid != w.polity.town;
    let d = Words { w, jur: jur_name(w, jid), local, jid };
    s.clauses.iter().enumerate().map(|(i, c)| {
        let line = clause(&d, c);
        if s.struck.contains(&(i as u32)) { format!("(Struck down by a court; binds nobody.) {line}") } else { line }
    }).collect()
}
