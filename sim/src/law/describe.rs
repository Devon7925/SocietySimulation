//! Statutes back into plain English: one sentence per clause saying what
//! will mechanically happen. Expressions are shown verbatim in [brackets].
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
        None => format!("the fraction [{}]", e.trim()),
    }
}
/// An amount of coins for prose.
fn amount(e: &str) -> String {
    match constant(e) {
        Some(v) if (v - 1.0).abs() < 1e-6 => "1 coin".to_string(),
        Some(v) => format!("{} coins", coins(v)),
        None => format!("[{}] coins", e.trim()),
    }
}
fn every(p: Period) -> &'static str { match p { Period::Once => "once, when this takes effect", Period::Day => "every day", Period::Week => "every week", Period::Year => "every year" } }
fn clock(hour: f32) -> String {
    let slots = (hour.clamp(0.0, 23.75) * SLOTS_PER_HOUR as f32).round() as u32;
    format!("{:02}:{:02}", slots / SLOTS_PER_HOUR, (slots % SLOTS_PER_HOUR) * SLOT_MINUTES)
}
fn plural(n: u32, one: &str, many: &str) -> String { if n == 1 { format!("1 {one}") } else { format!("{n} {many}") } }

fn sanction(s: &Sanction) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !s.fine.trim().is_empty() && constant(&s.fine) != Some(0.0) {
        parts.push(format!("a fine of {}{}", amount(&s.fine), if s.collective { " charged to the offender's whole household" } else { "" }));
    }
    if s.jail_days > 0.0 { parts.push(format!("{} in jail", if s.jail_days == 1.0 { "1 day".to_string() } else { format!("{} days", coins(s.jail_days)) })); }
    if s.confiscate { parts.push("confiscation of the goods or property involved".into()); }
    if s.sterilize { parts.push("being barred from having children".into()); }
    if !s.add_status.trim().is_empty() { parts.push(format!("being given the status \"{}\"", s.add_status.trim())); }
    if !s.remove_status.trim().is_empty() { parts.push(format!("losing the status \"{}\"", s.remove_status.trim())); }
    if s.exile { parts.push("exile from the town".into()); }
    if s.execute { parts.push("death".into()); }
    if parts.is_empty() { "none is set, so only conscience stands behind it".to_string() } else { parts.join(", ") }
}

fn act_phrase(a: Action) -> &'static str {
    match a {
        Action::Buy => "buy", Action::Sell => "sell", Action::Produce => "produce goods", Action::Consume => "consume", Action::Work => "work", Action::Employ => "employ someone",
        Action::BeOutside => "be out of doors", Action::Visit => "go to a place", Action::Protest => "protest", Action::OwnProperty => "own or acquire property",
        Action::Emigrate => "leave the town for good", Action::Immigrate => "settle in the town", Action::HaveChild => "have a child", Action::Marry => "marry",
        Action::Steal => "steal", Action::Forage => "forage in the wild", Action::Bribe => "offer a bribe", Action::StandForOffice => "stand for office", Action::Petition => "sign or raise a petition",
        Action::AttendSchool => "attend school", Action::HoldJob => "hold a job", Action::PublicLabor => "do public labour", Action::Attend => "attend", Action::Vote => "vote", Action::Inform => "inform",
    }
}

fn conduct(c: &Conduct, place: &str) -> String {
    let when = if is_everyone(&c.when) { String::new() } else { format!(" whenever [{}]", c.when.trim()) };
    match c.mode {
        Mode::Forbid => format!("Forbids {} to {}{when}{place}. Those who do it anyway risk being seen, reported and brought to court. Penalty: {}.", who(&c.who), act_phrase(c.action), sanction(&c.sanction)),
        Mode::Require => {
            let duty = match c.action {
                Action::AttendSchool => "attend school (for a child, whoever heads their household answers for it)".to_string(),
                Action::HoldJob => "hold a job".to_string(),
                Action::PublicLabor => format!("give {} hours a week of unpaid labour on public works", coins(c.hours_per_week)),
                Action::Attend => format!("be at the {}", if c.place.is_empty() { "appointed place" } else { c.place.as_str() }),
                Action::Vote => "vote whenever a ballot is open to them".to_string(),
                Action::Inform => "report the offences they witness".to_string(),
                other => act_phrase(other).to_string(),
            };
            format!("Requires {} to {duty}{when}{place}. Penalty for failing: {}.", who(&c.who), sanction(&c.sanction))
        }
    }
}

fn levy(l: &Levy, jur: &str, ward: bool) -> String {
    let evasion = format!("Anyone caught hiding it pays the tax plus {} times as much again{}.", coins(l.evasion_fine_multiple), if l.evasion_jail_days > 0.0 { format!(" and spends {} days in jail", coins(l.evasion_jail_days)) } else { String::new() });
    let good = l.good.map(|g| g.name()).unwrap_or("any good");
    let residents = if ward { format!(" living in {jur}") } else { String::new() };
    match l.base {
        LevyBase::Income | LevyBase::Wage | LevyBase::Profit | LevyBase::RentIncome => {
            let what = match l.base { LevyBase::Income => "all income from wages, profit and rent", LevyBase::Wage => "wages", LevyBase::Profit => "business profit", _ => "rent received" };
            format!("Takes {} of {what} from {}{residents}, withheld each time it is paid, into the treasury of {jur}. People may hide income; hidden amounts are audited weekly. {evasion}", share(&l.rate), who(&l.who))
        }
        LevyBase::Wealth => format!("Each week takes {} of net worth (household money plus property, per adult) from each adult{}{residents}, into the treasury of {jur}. {evasion}", share(&l.rate), among(&l.who)),
        LevyBase::Property => format!("Each week takes {} of the value of the buildings in {jur} that a household owns{}, into the treasury of {jur}. {evasion}", share(&l.rate), if is_everyone(&l.who) { String::new() } else { format!(", where its head is among {}", those(&l.who)) }),
        LevyBase::Head => format!("Each week charges {} for each person{}{residents}, paid by their household into the treasury of {jur}. {evasion}", amount(&l.rate), among(&l.who)),
        LevyBase::Sale => format!("Takes {} of every sale of {good} made in {jur} from the seller{}, into the treasury of {jur}. Sellers may keep sales off the books; these are audited weekly. {evasion}", share(&l.rate), if is_everyone(&l.who) { String::new() } else { format!(" (where the seller's manager is among {})", those(&l.who)) }),
        LevyBase::Import => format!("Charges a duty of {} on {good} bought from the travelling trader{}, into the treasury of {jur}.", share(&l.rate), if is_everyone(&l.who) { String::new() } else { format!(" whenever [{}]", l.who.trim()) }),
        LevyBase::Export => format!("Charges a duty of {} on {good} sold to the travelling trader{}, into the treasury of {jur}.", share(&l.rate), if is_everyone(&l.who) { String::new() } else { format!(" whenever [{}]", l.who.trim()) }),
        LevyBase::Inheritance => format!("Takes {} of the estate of anyone who dies{}{residents}, into the treasury of {jur}, before the heirs receive it.", share(&l.rate), among(&l.who)),
    }
}

fn priced(t: Priced) -> &'static str {
    match t {
        Priced::Food => "the price of a unit of food", Priced::Wood => "the price of a unit of wood", Priced::Wares => "the price of a unit of wares", Priced::Ale => "the price of a unit of ale",
        Priced::Healthcare => "the price of a visit to the clinic", Priced::Education => "the price of a day of school for one child", Priced::Rent => "the rent of a home for a day", Priced::Wage => "a day's wage",
    }
}
fn capital(s: &str) -> String {
    let mut ch = s.chars();
    match ch.next() { Some(c) => c.to_uppercase().collect::<String>() + ch.as_str(), None => String::new() }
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

fn party(p: &Party) -> String {
    match p {
        Party::Treasury => "the treasury".to_string(),
        Party::Subject => "the subject".to_string(),
        Party::People(s) if s.pick == Pick::Subject => "the subject".to_string(),
        Party::People(s) if s.pick == Pick::All => if is_everyone(&s.filter) { "every person".to_string() } else { format!("each of those for whom [{}]", s.filter.trim()) },
        Party::People(s) if s.n <= 1 => selector(s),
        Party::People(s) => format!("each of {}", selector(s)),
        Party::Holder { office } => format!("the holder of the office of {office}"),
    }
}

fn recipient(w: &World, r: &Recipient, jur: &str) -> String {
    match r {
        Recipient::State => format!("the state ({jur})"),
        Recipient::Person { id } => w.persons.get(id.ix()).map(|p| format!("the household of {}", p.full_name())).unwrap_or_else(|| format!("person {} (who does not exist)", id.0)),
        Recipient::Occupants => "its occupants (the workers of a business, as a co-operative; the household living in a home)".to_string(),
        Recipient::Auction => "the richest household able to bid, which pays the treasury up to 110% of its value".to_string(),
        Recipient::Landless => "households that own nothing (the occupants first, then workers of the business, then the poorest)".to_string(),
        Recipient::People(s) => format!("the households of {}, one property each in turn", selector(s)),
    }
}

fn property(w: &World, select: &str, to: &Recipient, compensation: f32, jur: &str) -> String {
    let comp = if compensation <= 0.0 { "with no compensation".to_string() } else { format!("with {}% of its value paid to a private owner from the treasury (as far as the treasury can pay)", (compensation * 100.0).round() as i64) };
    format!("every building in {jur} for which [{}] passes to {}, {comp}. An owner who loses by it may refuse; it is then taken only if an enforcer is willing to take it", select.trim(), recipient(w, to, jur))
}

fn effect(w: &World, e: &Effect, jur: &str) -> String {
    match e {
        Effect::Pay { from, to, amount: a } => {
            let basis = if matches!(from, Party::Treasury) { "reckoned on each payee; paid pro rata if the treasury is short" } else { "reckoned on each payer, who pays what they can" };
            format!("a payment of {} from {} to {} ({basis})", amount(a), party(from), party(to))
        }
        Effect::SetStatus { whom, status, on } => format!("the status \"{}\" is {} {}", status.trim(), if *on { "given to" } else { "taken from" }, selector(whom)),
        Effect::Punish { whom, sanction: s, reason } => format!("punishment without trial of {}{}: {}", selector(whom), if reason.trim().is_empty() { String::new() } else { format!(" for \"{}\"", reason.trim()) }, sanction(s)),
        Effect::MoveProperty { select, to, compensation } => property(w, select, to, *compensation, jur),
        Effect::Seat { office, whom } => format!("{} (the first, if several) is installed in the office of {office}", selector(whom)),
        Effect::SwapHomes { a, b } => format!("the household of {} and the household of {} (the first of each, if several) exchange homes; a home its household owned changes owner with it", selector(a), selector(b)),
        Effect::Give { whom, good, quantity } => {
            let q = match constant(quantity) { Some(v) => coins(v), None => format!("[{}]", quantity.trim()) };
            format!("the treasury buys {q} of {} at market for {} (as much as the market and the treasury can supply)", good.name(), selector(whom))
        }
    }
}

fn event_name(e: EventKind) -> &'static str {
    match e {
        EventKind::Birth => "a child is born (the child is the subject)",
        EventKind::Death => "someone dies (the dead person is the subject)",
        EventKind::Marriage => "someone marries (each spouse in turn is the subject)",
        EventKind::ComingOfAge => "someone turns 16 (they are the subject)",
        EventKind::Conviction => "someone is convicted (they are the subject)",
        EventKind::Hire => "someone is hired (they are the subject)",
        EventKind::Immigration => "someone settles in the town (they are the subject)",
        EventKind::Election => "someone wins an election (they are the subject)",
        EventKind::Enactment => "a statute is enacted (its sponsor, if a townsperson, is the subject)",
    }
}

fn selection(s: &Selection) -> String {
    match s {
        Selection::Fixed => "not refilled automatically".to_string(),
        Selection::Election { method, franchise, weight, candidacy } => {
            let m = match method { VoteMethod::Plurality => "most first choices wins", VoteMethod::Runoff => "top two face a second round unless one has a majority", VoteMethod::Ranked => "instant runoff over ranked ballots", VoteMethod::Approval => "most approvals wins", VoteMethod::Borda => "points by rank", VoteMethod::Proportional => "seats in proportion to votes" };
            let wt = if constant(weight) == Some(1.0) { "one vote each".to_string() } else { format!("each ballot counting [{}]", weight.trim()) };
            format!("by election ({m}); voters are {}, {wt}; candidates must satisfy [{}]", those(franchise), candidacy.trim())
        }
        Selection::Lottery { pool } => format!("by lot from {}", those(pool)),
        Selection::Heredity => "by heredity (the eldest living child of the last holder, failing that their nearest kin)".to_string(),
        Selection::Appointment { appointer } => format!("by appointment of the {appointer}"),
        Selection::Merit { score } => format!("by merit (the highest [{}] among the eligible)", score.trim()),
        Selection::Cooptation => "by co-optation (the sitting members, or the outgoing holder, choose)".to_string(),
        Selection::Auction => "by sale to the highest bidder, the proceeds going to the treasury".to_string(),
        Selection::Force => "by force (whoever commands the strongest armed following holds it)".to_string(),
    }
}

fn term(days: u32) -> String { if days == 0 { "for life".to_string() } else { format!("for terms of {days} days") } }

fn power(p: &Power) -> &'static str {
    match p { Power::Decree => "decree (enact and repeal statutes alone)", Power::Command => "command (direct enforcement units)", Power::Pardon => "pardon (release prisoners)", Power::Judge => "judge (decide cases)" }
}

fn procedure(p: &ProcedureDef, jur: &str) -> String {
    let what = if p.constitutional { "offices, bodies and procedures are changed" } else { "ordinary statutes are made" };
    if p.proposers.is_empty() && p.steps.is_empty() { return format!("Sets how {what} in {jur}: nobody may propose, so it has no lawmaking of its own (only a holder of the decree power, or a higher jurisdiction, can legislate)."); }
    let proposers: Vec<String> = p.proposers.iter().map(|x| match x {
        Proposer::Office { name } => format!("the {name}"),
        Proposer::Body { name } => format!("any member of the {name}"),
        Proposer::Initiative { franchise, signatures } => format!("anyone among {} who gathers the signatures of {}% of them", those(franchise), (signatures * 100.0).round() as i64),
    }).collect();
    let steps: Vec<String> = p.steps.iter().map(|x| match x {
        Step::Assent { office } => format!("the assent of the {office}"),
        Step::Body { name, threshold } => format!("a vote of the {name} with more than {}% in favour", (threshold * 100.0).round() as i64),
        Step::Referendum { franchise, weight, threshold, turnout } => format!("a referendum of {}{} with more than {}% in favour{}", those(franchise), if constant(weight) == Some(1.0) { String::new() } else { format!(" (each ballot counting [{}])", weight.trim()) }, (threshold * 100.0).round() as i64, if *turnout > 0.0 { format!(" and at least {}% turning out", (turnout * 100.0).round() as i64) } else { String::new() }),
    }).collect();
    let veto = match &p.veto {
        None => String::new(),
        Some(v) if v.override_body.trim().is_empty() => format!(" The {} may veto, and the veto is final.", v.office),
        Some(v) => format!(" The {} may veto; the {} can override with more than {}% of its votes.", v.office, v.override_body, (v.override_threshold * 100.0).round() as i64),
    };
    format!("Sets how {what} in {jur}: a bill may be proposed by {}; it then {}.{veto}", proposers.join(", or by "), if steps.is_empty() { "becomes law at once".to_string() } else { format!("needs, in order, {}", steps.join("; then ")) })
}

fn field(f: Field) -> &'static str {
    match f {
        Field::Agronomy => "agronomy (farm output)", Field::Forestry => "forestry (lumberyard output)", Field::Craft => "craft (workshop and brewery output)", Field::Medicine => "medicine (recovery and mortality)",
        Field::Pedagogy => "pedagogy (what a day of school teaches)", Field::Building => "building (cheaper construction)", Field::Administration => "administration (how well clerks audit and registers work)",
        Field::Surveillance => "surveillance (how much watchers notice)", Field::Arms => "arms (the force of an armed enforcer)", Field::Commerce => "commerce (better terms from the travelling trader)",
    }
}

fn clause(w: &World, c: &Clause, jur: &str, ward: bool) -> String {
    let here = if ward { format!(" (in {jur} only)") } else { String::new() };
    match c {
        Clause::Conduct(c) => conduct(c, &here),
        Clause::Levy(l) => levy(l, jur, ward),
        Clause::Transfer(t) => format!("Pays {} {} from the treasury of {jur} to {}{}; a child's payment goes to the head of their household. If the treasury is short everyone is paid in proportion and the shortfall is recorded.", amount(&t.amount), every(t.period), who(&t.who), if ward { format!(" living in {jur}") } else { String::new() }),
        Clause::Subsidy(x) => match x.target {
            Priced::Wage => format!("The treasury of {jur} pays employers {} of the wage of each worker among {}{}, as far as it has the coins.", share(&x.fraction), those(&x.who), if ward { format!(" living in {jur}") } else { String::new() }),
            t => format!("The treasury of {jur} pays {} of {} for {}{}, as far as it has the coins.", share(&x.fraction), priced(t), who(&x.who), if ward { format!(" living in {jur}") } else { String::new() }),
        },
        Clause::Price(p) => {
            let party = match p.target { Priced::Wage => "worker", Priced::Rent => "tenant", _ => "buyer" };
            let bound = match (p.min.trim().is_empty(), p.max.trim().is_empty()) {
                (false, false) => format!("must be at least {} and at most {}", amount(&p.min), amount(&p.max)),
                (false, true) => format!("must be at least {}", amount(&p.min)),
                (true, false) => format!("must be at most {}", amount(&p.max)),
                (true, true) => "has no limit (this rule does nothing)".to_string(),
            };
            format!("{} {bound}{}{here}. Sellers, landlords and employers may break the limit off the books. Penalty: {}.", capital(priced(p.target)), if is_everyone(&p.who) { String::new() } else { format!(" where the {party} is among {}", those(&p.who)) }, sanction(&p.sanction))
        }
        Clause::Status(r) => {
            let gains: Vec<String> = r.gain.iter().map(|g| match g {
                StatusGain::Auto { when } => format!("automatically, each morning, by {}", who(when)),
                StatusGain::Purchase { fee, who: e } => format!("by purchase for {} paid to the treasury, open to adults among {} (each buys it only if it is worth the fee to them)", amount(fee), those(e)),
                StatusGain::Appoint { by_office, count } => format!("by appointment of the {by_office} ({}; a townsperson in that seat favours those they care for, the player chooses for themselves)", if *count == 0 { "no fixed number".to_string() } else { format!("at most {count} holders at a time") }),
                StatusGain::Lottery { pool, count, period } => format!("by lot: {count} drawn from {}, {}", those(pool), if *period == Period::Once { "once, when this takes effect".to_string() } else { format!("when this takes effect and again {}, each draw replacing the last", every(*period)) }),
                StatusGain::Rank { score, top, pool, period } => format!("by rank: the {top} highest by [{}] among {}, {}", score.trim(), those(pool), if *period == Period::Once { "once, when this takes effect".to_string() } else { format!("when this takes effect and again {}, each ranking replacing the last", every(*period)) }),
                StatusGain::Birth => "at birth, by a child with a parent who holds it".to_string(),
            }).collect();
            let losses: Vec<String> = r.lose.iter().map(|l| match l {
                StatusLoss::When { when } => format!("when [{}]", when.trim()),
                StatusLoss::AfterDays { days } => format!("{days} days after it was gained"),
            }).collect();
            format!("Creates the legal status \"{}\"{}{}. It is gained {}. It is lost {}.", r.name, if r.description.trim().is_empty() { String::new() } else { format!(" ({})", r.description.trim()) }, if ward { format!(" for those living in {jur}") } else { String::new() },
                if gains.is_empty() { "only when a sanction or an event rule gives it".to_string() } else { gains.join("; or ") },
                if losses.is_empty() { "never, unless a sanction, an event rule or the repeal of this statute removes it".to_string() } else { losses.join("; or ") })
        }
        Clause::Event(e) => {
            let trigger = match &e.trigger {
                Trigger::Schedule { period: Period::Once, .. } => "Once, when this takes effect".to_string(),
                Trigger::Schedule { period: Period::Day, hour, .. } => format!("Every day at {}", clock(*hour)),
                Trigger::Schedule { period: Period::Week, weekday, hour } => format!("Every {} at {}", WEEKDAYS[(*weekday % 7) as usize], clock(*hour)),
                Trigger::Schedule { period: Period::Year, hour, .. } => format!("On the first day of each year at {}", clock(*hour)),
                Trigger::Event { event } => format!("Whenever {}{}", event_name(*event), if ward { format!(", if they live in {jur}") } else { String::new() }),
            };
            let cond = if is_everyone(&e.condition) { String::new() } else { format!(", if [{}]", e.condition.trim()) };
            let effects: Vec<String> = e.effects.iter().map(|x| effect(w, x, jur)).collect();
            format!("{trigger}{cond}: {}.{}", effects.join("; then "), if ward { format!(" People are chosen from those living in {jur}.") } else { String::new() })
        }
        Clause::Property(p) => format!("When this takes effect, {}.", property(w, &p.select, &p.to, p.compensation, jur)),
        Clause::Office(o) => {
            let powers = if o.powers.is_empty() { "no powers of its own".to_string() } else { o.powers.iter().map(power).collect::<Vec<_>>().join(", ") };
            let holder = match o.holder.trim() {
                "" => "the first holder is chosen by the rule above".to_string(),
                "player" => "the player holds it first".to_string(),
                "keep" => "whoever holds it now stays".to_string(),
                id => id.parse::<usize>().ok().and_then(|i| w.persons.get(i)).map(|p| format!("{} holds it first", p.full_name())).unwrap_or_else(|| format!("person {id} holds it first")),
            };
            format!("Creates or replaces the office of {} in {jur}, with {powers}. It is filled {}. It is held {}, pays {} coins a day from the treasury, and is open to {}; {holder}.", o.name, selection(&o.selection), term(o.term_days), coins(o.salary), those(&o.eligibility))
        }
        Clause::Body(b) => format!("Creates or replaces the body called the {} in {jur}, with {}. Members are chosen, {}, {}. They sit {}, are paid {} coins a day each, and must be among {}.", b.name, plural(b.seats, "seat", "seats"), if b.by_ward { "one for each ward" } else { "from the whole town" }, selection(&b.selection), term(b.term_days), coins(b.salary), those(&b.eligibility)),
        Clause::Procedure(p) => procedure(p, jur),
        Clause::Unit(u) => {
            let mut pay = format!("{} coins a day", coins(u.wage));
            if u.fine_share > 0.0 { pay.push_str(&format!(", plus {}% of each fine they bring in", (u.fine_share * 100.0).round() as i64)); }
            if u.bounty > 0.0 { pay.push_str(&format!(", plus {} coins for each conviction", coins(u.bounty))); }
            if u.quota_per_week > 0.0 { pay.push_str(&format!(", less {} coins for each conviction short of {} a week", coins(u.quota_penalty), coins(u.quota_per_week))); }
            let shift = match u.shift { Shift::Split => "split between day and evening", Shift::Day => "by day", Shift::Evening => "in the evening", Shift::Night => "by night" };
            let mandate = if u.mandate.is_empty() { format!("all the statutes of {jur}") } else { format!("only {}", u.mandate.iter().map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(", ")) };
            let commander = if u.commander.trim().is_empty() { "They answer to nobody and uphold the statutes as each sees fit".to_string() } else { format!("They are commanded by the {}", u.commander) };
            format!("Creates or replaces the enforcement unit \"{}\" in {jur}: {} {} enforcers hired from {}, each paid from the treasury {pay}. They patrol the places for which [{}], {shift}, and enforce {mandate}. {commander}.", u.name, u.staff, if u.armed { "armed" } else { "unarmed" }, those(&u.eligibility), u.posts.trim())
        }
        Clause::Instrument(i) => {
            let on = i.on;
            match &i.kind {
                InstrumentKind::InformerReward { share: sh, flat } => if on { format!("Whoever reports an offence in {jur} that ends in conviction is paid {}% of the fine plus {} coins.", (sh * 100.0).round() as i64, coins(*flat)) } else { format!("Ends the reward for informers in {jur}.") },
                InstrumentKind::Checkpoint { places } => if on { format!("Enforcers stop and check everyone passing through the places in {jur} for which [{}].", places.trim()) } else { format!("Removes the checkpoints at the places in {jur} for which [{}].", places.trim()) },
                InstrumentKind::Registry { of } => {
                    let name = match of { Register::Births => "births", Register::Property => "property", Register::Income => "income", Register::Trade => "trade", Register::Residence => "residence" };
                    if on { format!("The clerks of {jur} keep a register of {name}; offences that leave a trace in it are far likelier to surface (it needs clerks to keep it).") } else { format!("The register of {name} in {jur} is closed.") }
                }
                InstrumentKind::Search { who: e, per_week } => if on { format!("The homes of {} in {jur} are searched about {} a week.", those(e), if (*per_week - 1.0).abs() < 1e-6 { "once".to_string() } else { format!("{} times", coins(*per_week)) }) } else { format!("Ends the searches of the homes of {} in {jur}.", those(e)) },
                InstrumentKind::Watchpost { places } => if on { format!("A fixed post watches, day and night, the places in {jur} for which [{}].", places.trim()) } else { format!("Removes the watchposts at the places in {jur} for which [{}].", places.trim()) },
                InstrumentKind::Inspectors { count, wage } => if on { format!("{jur} employs {} at {} coins a day to watch the enforcers themselves.", plural(*count, "inspector", "inspectors"), coins(*wage)) } else { format!("Dismisses the inspectors of {jur}.") },
            }
        }
        Clause::Court(d) => match d {
            CourtDef::Summary => format!("In {jur}, the enforcer who makes an arrest decides guilt and applies the penalty on the spot."),
            CourtDef::Judge { office } => format!("In {jur}, the holder of the office of {office} hears each case and convicts unless they reject the statute strongly enough."),
            CourtDef::Jury { size, pool } => format!("In {jur}, each case is decided by a jury of {size} drawn by lot from {}, who vote by their own view of the statute.", those(pool)),
        },
        Clause::Assessment(a) => {
            let clerks = w.firms.iter().any(|f| f.kind == FirmKind::Office && f.open && !f.workers.is_empty());
            format!("{}{}", crate::assess::describe(w, a), if clerks { "" } else { " The town employs no clerks at present, so nobody will be examined until it does." })
        }
        Clause::Clerks { count, wage } => format!("{jur} employs {} at {} coins a day to audit taxes and keep its registers.", plural(*count, "clerk", "clerks"), coins(*wage)),
        Clause::Abolish { name } => format!("Abolishes the office, body or enforcement unit called \"{name}\"; whoever holds or serves in it loses the place."),
        Clause::Research { field: f, per_day } => format!("Spends up to {} coins a day from the treasury of {jur} on scholars working at {}. Progress is uncertain.", coins(*per_day), field(*f)),
        Clause::PublicWorks(p) => {
            let project = match p.project { Project::Amenities => "public amenities that make the town pleasanter", Project::Housing => "building houses owned by the state", Project::None => "no particular project" };
            format!("{jur} offers {} at {} coins a day to {}, working on {project}.", plural(p.jobs, "public job", "public jobs"), coins(p.wage), those(&p.who))
        }
        Clause::Mint { amount: a, period } => format!("Strikes {} new coins into the treasury of {jur} {}. This creates money.", coins(*a), every(*period)),
        Clause::Repeal { statutes } => {
            let names: Vec<String> = statutes.iter().map(|id| match w.statute(*id) { Some(t) => format!("\"{}\" (statute {})", t.title, id.0), None => format!("statute {} (which does not exist)", id.0) }).collect();
            format!("Repeals {}.", if names.is_empty() { "nothing".to_string() } else { names.join(", ") })
        }
        Clause::Declaration { text, rename_town } => {
            let mut out = String::new();
            if !text.trim().is_empty() { out.push_str(&format!("Declares: \"{}\" This is symbolic and changes nothing by itself.", text.trim())); }
            if !rename_town.trim().is_empty() {
                if !out.is_empty() { out.push(' '); }
                out.push_str(&format!("Renames the town to {}.", rename_town.trim()));
            }
            if out.is_empty() { out.push_str("Declares nothing."); }
            out
        }
    }
}

/// One plain-English line per clause, saying exactly what it does mechanically.
pub fn describe(w: &World, s: &Statute) -> Vec<String> {
    let jur = resolve_jur(w, s);
    let ward = jur != w.polity.town;
    let name = if ward { jur_name(w, jur).to_string() } else if w.town_name.trim().is_empty() { "the town".to_string() } else { w.town_name.clone() };
    s.clauses.iter().map(|c| clause(w, c, &name, ward)).collect()
}
