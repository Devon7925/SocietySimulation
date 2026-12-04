//! Counting votes. Everything here is a pure function over weighted ballots (`gov::Ballot`), so each voting
//! method can be tested on its own and behaves the same whoever is voting.
//!
//! Candidates are numbered `0..n` within one election; lists likewise. A ballot's `ranking` is its candidates
//! in order of preference (anyone left off ranks below everyone listed); for approval voting it is the set of
//! those approved. A ballot's `list` is the list it chose, for a list vote.
//!
//! Ties are broken by `lot`: a priority per candidate (or list) drawn before the count, lower winning (an empty
//! or short `lot` falls back to the lower number).
use super::Ballot;
use crate::statute::{Formula, VoteMethod};

fn lot_of(lot: &[u32], c: usize) -> u32 { lot.get(c).copied().unwrap_or(c as u32) }

/// The one still in the running with the highest score (ties by lot).
pub fn best(scores: &[f32], alive: &[bool], lot: &[u32]) -> Option<usize> {
    let mut top: Option<usize> = None;
    for c in 0..scores.len() {
        if !alive.get(c).copied().unwrap_or(false) { continue; }
        top = match top {
            None => Some(c),
            Some(t) => if scores[c] > scores[t] || (scores[c] == scores[t] && lot_of(lot, c) < lot_of(lot, t)) { Some(c) } else { Some(t) },
        };
    }
    top
}
/// The one still in the running with the lowest score (ties: the worse lot goes).
pub fn worst(scores: &[f32], alive: &[bool], lot: &[u32]) -> Option<usize> {
    let mut low: Option<usize> = None;
    for c in 0..scores.len() {
        if !alive.get(c).copied().unwrap_or(false) { continue; }
        low = match low {
            None => Some(c),
            Some(t) => if scores[c] < scores[t] || (scores[c] == scores[t] && lot_of(lot, c) > lot_of(lot, t)) { Some(c) } else { Some(t) },
        };
    }
    low
}
/// The `k` highest scorers among those with any score at all, best first.
pub fn top(scores: &[f32], k: usize, lot: &[u32]) -> Vec<usize> {
    let mut alive: Vec<bool> = scores.iter().map(|s| *s > 0.0).collect();
    let mut out = Vec::new();
    while out.len() < k {
        let Some(c) = best(scores, &alive, lot) else { break };
        alive[c] = false;
        out.push(c);
    }
    out
}

fn first_alive(b: &Ballot, alive: &[bool]) -> Option<usize> { b.ranking.iter().map(|c| *c as usize).find(|c| alive.get(*c).copied().unwrap_or(false)) }
fn position(b: &Ballot, c: usize) -> Option<usize> { b.ranking.iter().position(|x| *x as usize == c) }

/// First choices among those still in the running.
pub fn plurality_scores(ballots: &[Ballot], n: usize, alive: &[bool]) -> Vec<f32> {
    let mut s = vec![0.0; n];
    for b in ballots { if let Some(c) = first_alive(b, alive) { s[c] += b.weight; } }
    s
}
/// Block voting: each ballot is a vote for each of its first `votes_each` choices.
pub fn block_scores(ballots: &[Ballot], n: usize, votes_each: usize) -> Vec<f32> {
    let mut s = vec![0.0; n];
    for b in ballots {
        let mut seen = 0;
        for c in b.ranking.iter().map(|c| *c as usize) {
            if seen >= votes_each { break; }
            if c < n { s[c] += b.weight; seen += 1; }
        }
    }
    s
}
/// One point from each ballot for each candidate it approves.
pub fn approval_scores(ballots: &[Ballot], n: usize) -> Vec<f32> {
    let mut s = vec![0.0; n];
    for b in ballots {
        for (i, c) in b.ranking.iter().map(|c| *c as usize).enumerate() {
            // A candidate named twice is approved once.
            if c < n && !b.ranking[..i].contains(&(c as u16)) { s[c] += b.weight; }
        }
    }
    s
}
/// With m candidates in the running a first place is worth m-1 points, a second m-2, and so on; candidates a
/// ballot leaves off get nothing from it.
pub fn borda_scores(ballots: &[Ballot], n: usize, alive: &[bool]) -> Vec<f32> {
    let m = alive.iter().filter(|a| **a).count();
    let mut s = vec![0.0; n];
    for b in ballots {
        let mut place = 0usize;
        for c in b.ranking.iter().map(|c| *c as usize) {
            if c >= n || !alive[c] { continue; }
            s[c] += b.weight * m.saturating_sub(1 + place) as f32;
            place += 1;
        }
    }
    s
}
fn total_cast(ballots: &[Ballot], alive: &[bool]) -> f32 { ballots.iter().filter(|b| first_alive(b, alive).is_some()).map(|b| b.weight).sum() }

/// Ballots preferring `a` to `b`, and `b` to `a`.
pub fn head_to_head(ballots: &[Ballot], a: usize, b: usize) -> (f32, f32) {
    let (mut fa, mut fb) = (0.0, 0.0);
    for x in ballots {
        match (position(x, a), position(x, b)) {
            (Some(i), Some(j)) => if i < j { fa += x.weight } else { fb += x.weight },
            (Some(_), None) => fa += x.weight,
            (None, Some(_)) => fb += x.weight,
            (None, None) => {}
        }
    }
    (fa, fb)
}

/// What the first round of a two-round election yields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstRound {
    /// Someone has more than half of the votes cast.
    Winner(usize),
    /// Nobody has; these two go to a second round (leader first).
    SecondRound(usize, usize),
}
pub fn runoff_first_round(ballots: &[Ballot], n: usize, alive: &[bool], lot: &[u32]) -> Option<FirstRound> {
    let s = plurality_scores(ballots, n, alive);
    let total = total_cast(ballots, alive);
    if total <= 0.0 { return None; }
    let a = best(&s, alive, lot)?;
    if s[a] > total / 2.0 { return Some(FirstRound::Winner(a)); }
    let mut rest = alive.to_vec();
    rest[a] = false;
    // A second place nobody voted for is no second place.
    match best(&s, &rest, lot).filter(|b| s[*b] > 0.0) {
        Some(b) => Some(FirstRound::SecondRound(a, b)),
        None => Some(FirstRound::Winner(a)),
    }
}
/// The second round between two, counted from the same rankings (or from a second poll's ballots).
pub fn second_round(ballots: &[Ballot], a: usize, b: usize, lot: &[u32]) -> Option<usize> {
    let (fa, fb) = head_to_head(ballots, a, b);
    if fa + fb <= 0.0 { return None; }
    Some(if fa > fb || (fa == fb && lot_of(lot, a) < lot_of(lot, b)) { a } else { b })
}

/// Strike the weakest and move their ballots on, until someone has a majority of the ballots still counting.
pub fn instant_runoff(ballots: &[Ballot], n: usize, alive: &[bool], lot: &[u32]) -> Option<usize> {
    let mut alive = alive.to_vec();
    // Bounded by n: one candidate struck a round.
    loop {
        let s = plurality_scores(ballots, n, &alive);
        let total = total_cast(ballots, &alive);
        if total <= 0.0 { return None; }
        let top = best(&s, &alive, lot)?;
        if s[top] > total / 2.0 || alive.iter().filter(|a| **a).count() <= 1 { return Some(top); }
        let out = worst(&s, &alive, lot)?;
        alive[out] = false;
    }
}

/// The single transferable vote: the Droop quota (a candidate is elected on reaching votes / (seats + 1), rounded
/// down, plus one),
/// surpluses passed on at a fraction of their value (Gregory), the weakest struck when nobody reaches the quota,
/// and the last seats to whoever is left when there are no more of them than seats. Returns the elected in the
/// order elected.
pub fn stv(ballots: &[Ballot], n: usize, seats: usize, lot: &[u32]) -> Vec<usize> {
    let mut value: Vec<f32> = ballots.iter().map(|b| b.weight.max(0.0)).collect();
    let mut hopeful = vec![true; n];
    let mut elected: Vec<usize> = Vec::new();
    let total: f32 = ballots.iter().zip(&value).filter(|(b, _)| first_alive(b, &hopeful).is_some()).map(|(_, v)| *v).sum();
    if total <= 0.0 || seats == 0 { return elected; }
    let quota = (total / (seats as f32 + 1.0) + 1e-4).floor() + 1.0;
    // Bounded by n: each round elects or strikes one.
    while elected.len() < seats {
        let mut s = vec![0.0f32; n];
        let mut at: Vec<Option<usize>> = Vec::with_capacity(ballots.len());
        for (b, v) in ballots.iter().zip(&value) {
            let c = first_alive(b, &hopeful);
            if let Some(c) = c { s[c] += *v; }
            at.push(c);
        }
        let left = hopeful.iter().filter(|h| **h).count();
        if left == 0 { break; }
        let Some(lead) = best(&s, &hopeful, lot) else { break };
        if s[lead] >= quota - 1e-4 {
            let surplus = s[lead] - quota;
            let factor = surplus / s[lead];
            for (i, c) in at.iter().enumerate() { if *c == Some(lead) { value[i] *= factor; } }
            hopeful[lead] = false;
            elected.push(lead);
        } else if left <= seats - elected.len() {
            // As many left as seats to fill: they are all elected, strongest first (those with nothing at all too:
            // a seat filled is better than a seat empty, and they did stand).
            while let Some(c) = best(&s, &hopeful, lot) { hopeful[c] = false; elected.push(c); }
        } else {
            let Some(out) = worst(&s, &hopeful, lot) else { break };
            hopeful[out] = false;
        }
    }
    elected
}

/// Those elected to `seats` places among `n` candidates by a candidate (not list) method, best first. Plurality
/// with several seats is block voting; ranked with several seats is the single transferable vote; runoff with
/// one seat is two rounds counted from the rankings (see `runoff_first_round` for a second poll), with several,
/// the two-round count repeated seat by seat. A list method given here counts each candidate as a list of one,
/// by first choices. Nobody is elected on no votes at all, except as `stv` says.
pub fn count(method: &VoteMethod, ballots: &[Ballot], n: usize, seats: usize, lot: &[u32]) -> Vec<usize> {
    if n == 0 || seats == 0 || ballots.iter().all(|b| b.weight <= 0.0) { return Vec::new(); }
    let all = vec![true; n];
    match method {
        VoteMethod::Plurality => top(&block_scores(ballots, n, seats), seats, lot),
        VoteMethod::Approval => top(&approval_scores(ballots, n), seats, lot),
        VoteMethod::Borda => top(&borda_scores(ballots, n, &all), seats, lot),
        VoteMethod::Proportional { .. } => top(&plurality_scores(ballots, n, &all), seats, lot),
        VoteMethod::Ranked => if seats == 1 { instant_runoff(ballots, n, &all, lot).into_iter().collect() } else { stv(ballots, n, seats, lot) },
        VoteMethod::Runoff => {
            let mut alive = all;
            let mut out = Vec::new();
            while out.len() < seats {
                let w = match runoff_first_round(ballots, n, &alive, lot) {
                    Some(FirstRound::Winner(a)) => Some(a),
                    Some(FirstRound::SecondRound(a, b)) => second_round(ballots, a, b, lot),
                    None => None,
                };
                let Some(c) = w else { break };
                alive[c] = false;
                out.push(c);
            }
            out
        }
    }
}

// ------------------------------------------------------------ lists

/// Votes for each list (`Ballot::list`).
pub fn list_votes(ballots: &[Ballot], n_lists: usize) -> Vec<f32> {
    let mut v = vec![0.0; n_lists];
    for b in ballots { if let Some(l) = b.list { if (l as usize) < n_lists { v[l as usize] += b.weight; } } }
    v
}

/// Seats for each list by the largest-remainder rule with the Hare quota. `caps[i]` is the most seats list i can
/// take (missing: no limit); seats a list cannot fill pass to the next largest remainder.
pub fn largest_remainder(votes: &[f32], seats: u32, caps: &[u32], lot: &[u32]) -> Vec<u32> {
    let n = votes.len();
    let cap = |i: usize| caps.get(i).copied().unwrap_or(u32::MAX);
    let total: f32 = votes.iter().map(|v| v.max(0.0)).sum();
    let mut out = vec![0u32; n];
    if total <= 0.0 || seats == 0 { return out; }
    let quota = total / seats as f32;
    let mut rem = vec![0.0f32; n];
    for i in 0..n {
        let q = votes[i].max(0.0) / quota;
        // Guard against 2.9999 where 3 is meant.
        let whole = (q + 1e-4).floor();
        out[i] = (whole as u32).min(cap(i));
        rem[i] = if out[i] < cap(i) { (q - whole).max(0.0) } else { -1.0 };
    }
    let mut given: u32 = out.iter().sum();
    // Bounded by seats.
    while given < seats {
        let open: Vec<bool> = (0..n).map(|i| out[i] < cap(i) && votes[i] > 0.0).collect();
        let Some(i) = best(&rem, &open, lot) else { break };
        out[i] += 1;
        rem[i] -= 1.0;
        given += 1;
    }
    // Quotas can overshoot by rounding only through the guard above; never give more than there are.
    while out.iter().sum::<u32>() > seats {
        let Some(i) = (0..n).filter(|i| out[*i] > 0).min_by(|a, b| rem[*a].partial_cmp(&rem[*b]).unwrap_or(std::cmp::Ordering::Equal)) else { break };
        out[i] -= 1;
    }
    out
}

/// Seats for each list by highest averages: D'Hondt (divisors 1, 2, 3...) or Sainte-Laguë (1, 3, 5...).
pub fn highest_averages(votes: &[f32], seats: u32, sainte_lague: bool, caps: &[u32], lot: &[u32]) -> Vec<u32> {
    let n = votes.len();
    let cap = |i: usize| caps.get(i).copied().unwrap_or(u32::MAX);
    let mut out = vec![0u32; n];
    // Bounded by seats.
    for _ in 0..seats {
        let q: Vec<f32> = (0..n).map(|i| votes[i].max(0.0) / if sainte_lague { 2.0 * out[i] as f32 + 1.0 } else { out[i] as f32 + 1.0 }).collect();
        let open: Vec<bool> = (0..n).map(|i| out[i] < cap(i) && votes[i] > 0.0).collect();
        let Some(i) = best(&q, &open, lot) else { break };
        out[i] += 1;
    }
    out
}

/// Seats for each list by a formula.
pub fn by_formula(formula: Formula, votes: &[f32], seats: u32, caps: &[u32], lot: &[u32]) -> Vec<u32> {
    match formula {
        Formula::Dhondt => highest_averages(votes, seats, false, caps, lot),
        Formula::SainteLague => highest_averages(votes, seats, true, caps, lot),
        Formula::LargestRemainder => largest_remainder(votes, seats, caps, lot),
    }
}

/// The rules of a list vote, as `VoteMethod::Proportional` gives them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListRules {
    pub formula: Formula,
    pub threshold: f32,
    pub waiver_seats: u32,
    pub open: bool,
    pub overhang: bool,
}
impl ListRules {
    pub fn of(m: &VoteMethod) -> Option<ListRules> {
        match *m { VoteMethod::Proportional { formula, threshold, waiver_seats, open, overhang } => Some(ListRules { formula, threshold, waiver_seats, open, overhang }), _ => None }
    }
}

/// Which lists clear the bar: at least `threshold` of the list vote, or (with a waiver) at least `waiver_seats`
/// seats won in the body's other groups.
pub fn qualified(votes: &[f32], won: &[u32], rules: &ListRules) -> Vec<bool> {
    let total: f32 = votes.iter().map(|v| v.max(0.0)).sum();
    (0..votes.len()).map(|i| {
        let share = if total > 0.0 { votes[i].max(0.0) / total } else { 0.0 };
        share >= rules.threshold - 1e-6 || (rules.waiver_seats > 0 && won.get(i).copied().unwrap_or(0) >= rules.waiver_seats)
    }).collect()
}

/// A plain list vote for `seats`: the lists that clear the bar share the seats by the formula. `caps[i]` is how
/// many candidates list i has.
pub fn proportional(votes: &[f32], seats: u32, rules: &ListRules, caps: &[u32], lot: &[u32]) -> Vec<u32> {
    let ok = qualified(votes, &[], rules);
    let v: Vec<f32> = votes.iter().zip(&ok).map(|(v, ok)| if *ok { *v } else { 0.0 }).collect();
    by_formula(rules.formula, &v, seats, caps, lot)
}

/// What the list seats of a mixed-member body come to.
#[derive(Clone, Debug, PartialEq)]
pub struct Topped {
    /// Seats each list is entitled to in the whole body (or, overhanging, the seats it won elsewhere).
    pub entitled: Vec<u32>,
    /// Seats to be filled from each list: entitlement less what it won elsewhere.
    pub list_seats: Vec<u32>,
    /// Seats the body grows by because lists won more elsewhere than their share entitles them to.
    pub overhang: u32,
}

/// Top a body up to its list vote (the compensatory seats of a mixed-member system). `votes[i]` is list i's
/// vote; `won[i]` the seats its people won in the body's other groups; `unlisted` the seats won there by people
/// on no list in this vote; `body` the body's seats in all (before any overhang); `caps[i]` how many more of its
/// candidates list i could seat. Seats won elsewhere by lists that do not clear the bar, and unlisted seats, are
/// taken off first; the rest are shared among the lists that clear it. A list that won more elsewhere than its
/// share keeps them: with overhang the body grows by so many; without, the others share what is left.
pub fn top_up(votes: &[f32], won: &[u32], unlisted: u32, body: u32, rules: &ListRules, caps: &[u32], lot: &[u32]) -> Topped {
    let n = votes.len();
    let won_of = |i: usize| won.get(i).copied().unwrap_or(0);
    let ok = qualified(votes, won, rules);
    let mut fixed = vec![false; n];
    let lost_elsewhere: u32 = (0..n).filter(|i| !ok[*i]).map(won_of).sum();
    let base = body.saturating_sub(unlisted + lost_elsewhere);
    let mut entitled = vec![0u32; n];
    // Bounded by n: each round fixes at least one more list or ends.
    for _ in 0..=n {
        let fixed_seats: u32 = (0..n).filter(|i| fixed[*i]).map(won_of).sum();
        let v: Vec<f32> = (0..n).map(|i| if ok[i] && !fixed[i] { votes[i] } else { 0.0 }).collect();
        let c: Vec<u32> = (0..n).map(|i| won_of(i).saturating_add(caps.get(i).copied().unwrap_or(u32::MAX - won_of(i)))).collect();
        let share = by_formula(rules.formula, &v, base.saturating_sub(fixed_seats), &c, lot);
        for i in 0..n { entitled[i] = if fixed[i] { won_of(i) } else if ok[i] { share[i] } else { 0 }; }
        let over: Vec<usize> = (0..n).filter(|i| ok[*i] && !fixed[*i] && won_of(*i) > entitled[*i]).collect();
        if over.is_empty() || rules.overhang { break; }
        for i in over { fixed[i] = true; }
    }
    let mut overhang = 0;
    let mut list_seats = vec![0u32; n];
    for i in 0..n {
        if !ok[i] { continue; }
        if won_of(i) > entitled[i] { overhang += won_of(i) - entitled[i]; entitled[i] = won_of(i); }
        list_seats[i] = entitled[i] - won_of(i);
    }
    Topped { entitled, list_seats, overhang }
}

/// The order in which a list's candidates take its seats: the party's order (closed), or by personal votes - each
/// ballot for the list counting for the first of its candidates it ranks - with the party's order breaking ties
/// (open). `members` are candidate numbers in the party's order.
pub fn list_order(ballots: &[Ballot], list: u16, members: &[u16], open: bool) -> Vec<u16> {
    if !open { return members.to_vec(); }
    let mut personal = vec![0.0f32; members.len()];
    for b in ballots.iter().filter(|b| b.list == Some(list)) {
        if let Some(i) = b.ranking.iter().find_map(|c| members.iter().position(|m| m == c)) { personal[i] += b.weight; }
    }
    let mut ix: Vec<usize> = (0..members.len()).collect();
    ix.sort_by(|a, b| personal[*b].partial_cmp(&personal[*a]).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(b)));
    ix.into_iter().map(|i| members[i]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::PersonId;

    fn b(weight: f32, ranking: &[u16]) -> Ballot { Ballot { voter: PersonId(0), ranking: ranking.to_vec(), list: None, weight } }
    fn l(weight: f32, list: u16) -> Ballot { Ballot { voter: PersonId(0), ranking: Vec::new(), list: Some(list), weight } }

    /// The capital-city example: plurality, the two-round runoff and the instant runoff each pick a different city.
    fn tennessee() -> Vec<Ballot> {
        // 0 Memphis, 1 Nashville, 2 Chattanooga, 3 Knoxville
        vec![b(42.0, &[0, 1, 2, 3]), b(26.0, &[1, 2, 3, 0]), b(15.0, &[2, 3, 1, 0]), b(17.0, &[3, 2, 1, 0])]
    }
    /// The same voters approving their top two.
    fn tennessee_approval() -> Vec<Ballot> { tennessee().into_iter().map(|x| Ballot { ranking: x.ranking[..2].to_vec(), ..x }).collect() }

    #[test]
    fn methods_disagree_on_the_classic_case() {
        let t = tennessee();
        let one = |m: VoteMethod, bs: &[Ballot]| count(&m, bs, 4, 1, &[]);
        assert_eq!(one(VoteMethod::Plurality, &t), vec![0]);
        assert_eq!(one(VoteMethod::Runoff, &t), vec![1]);
        assert_eq!(one(VoteMethod::Ranked, &t), vec![3]);
        assert_eq!(one(VoteMethod::Borda, &t), vec![1]);
        assert_eq!(one(VoteMethod::Approval, &tennessee_approval()), vec![1]);
        assert_eq!(runoff_first_round(&t, 4, &[true; 4], &[]), Some(FirstRound::SecondRound(0, 1)));
        assert_eq!(head_to_head(&t, 0, 1), (42.0, 58.0));
        assert_eq!(plurality_scores(&t, 4, &[true; 4]), vec![42.0, 26.0, 15.0, 17.0]);
        assert_eq!(borda_scores(&t, 4, &[true; 4]), vec![126.0, 194.0, 173.0, 107.0]);
        assert_eq!(approval_scores(&tennessee_approval(), 4), vec![42.0, 68.0, 58.0, 32.0]);
    }

    #[test]
    fn block_voting_gives_a_majority_every_seat() {
        // 60 back 0 and 1; 40 back 2 and 3. Block voting seats both of the majority's; STV shares them.
        let bs = vec![b(60.0, &[0, 1, 2, 3]), b(40.0, &[2, 3, 0, 1])];
        assert_eq!(count(&VoteMethod::Plurality, &bs, 4, 2, &[]), vec![0, 1]);
        let mut s = count(&VoteMethod::Ranked, &bs, 4, 2, &[]);
        s.sort();
        assert_eq!(s, vec![0, 2]);
        assert_eq!(block_scores(&bs, 4, 2), vec![60.0, 60.0, 40.0, 40.0]);
    }

    #[test]
    fn ties_go_by_lot_and_nothing_cast_elects_nobody() {
        let bs = vec![b(1.0, &[0, 1]), b(1.0, &[1, 0])];
        for m in [VoteMethod::Plurality, VoteMethod::Runoff, VoteMethod::Ranked, VoteMethod::Approval, VoteMethod::Borda] {
            assert_eq!(count(&m, &bs, 2, 1, &[]), vec![0], "{m:?}");
            assert_eq!(count(&m, &bs, 2, 1, &[5, 2]), vec![1], "{m:?}");
            assert!(count(&m, &[], 3, 1, &[]).is_empty());
            assert!(count(&m, &[b(1.0, &[])], 3, 1, &[]).is_empty(), "{m:?}");
        }
    }

    #[test]
    fn instant_runoff_moves_ballots_on() {
        let bs = vec![b(40.0, &[0]), b(35.0, &[1, 2]), b(25.0, &[2, 1])];
        assert_eq!(count(&VoteMethod::Plurality, &bs, 3, 1, &[]), vec![0]);
        assert_eq!(count(&VoteMethod::Ranked, &bs, 3, 1, &[]), vec![1]);
        // Ballots that name nobody left stop counting.
        let bs = vec![b(40.0, &[0]), b(35.0, &[1]), b(25.0, &[2])];
        assert_eq!(count(&VoteMethod::Ranked, &bs, 3, 1, &[]), vec![0]);
    }

    /// A textbook STV count: three seats, a surplus passed on at a fraction of its value, the weakest struck.
    #[test]
    fn the_single_transferable_vote() {
        // 0 Oranges, 1 Pears, 2 Chocolate, 3 Strawberries, 4 Hamburgers.
        let bs = vec![b(4.0, &[0]), b(2.0, &[1, 0]), b(8.0, &[2, 3]), b(4.0, &[2, 4]), b(1.0, &[3]), b(1.0, &[4])];
        // 20 votes, 3 seats: quota 6. Chocolate (12) is elected; its surplus of 6 passes at half value - 8 ballots
        // to Strawberries (4 + 1), 4 to Hamburgers (2 + 1). Nobody else reaches 6: Pears (2) is struck, its ballots go
        // to Oranges (6), elected. Then Hamburgers (3) is struck and Strawberries (5) takes the last seat.
        assert_eq!(stv(&bs, 5, 3, &[]), vec![2, 0, 3]);
        // Plain block voting would have handed the lot to the chocolate camp's choices.
        assert_eq!(count(&VoteMethod::Plurality, &bs, 5, 3, &[]), vec![2, 3, 0]);
        // One seat is the instant runoff.
        assert_eq!(count(&VoteMethod::Ranked, &bs, 5, 1, &[]), vec![2]);
        // More seats than willing candidates: those left fill them.
        assert_eq!(stv(&bs, 5, 9, &[]).len(), 5);
    }

    #[test]
    fn approval_and_borda_part_ways_with_plurality() {
        let rank = vec![b(45.0, &[0, 2, 1]), b(30.0, &[1, 2, 0]), b(25.0, &[2, 1, 0])];
        let appr: Vec<Ballot> = rank.iter().map(|x| Ballot { ranking: x.ranking[..2].to_vec(), ..x.clone() }).collect();
        assert_eq!(count(&VoteMethod::Plurality, &rank, 3, 1, &[]), vec![0]);
        assert_eq!(count(&VoteMethod::Approval, &appr, 3, 1, &[]), vec![2]);
        assert_eq!(count(&VoteMethod::Borda, &rank, 3, 1, &[]), vec![2]);
        assert_eq!(count(&VoteMethod::Approval, &appr, 3, 2, &[]), vec![2, 1]);
    }

    #[test]
    fn the_formulas_on_the_textbook_case() {
        let votes = [47_000.0, 16_000.0, 15_800.0, 12_000.0, 6_100.0, 3_100.0];
        assert_eq!(largest_remainder(&votes, 10, &[], &[]), vec![5, 2, 1, 1, 1, 0]);
        assert_eq!(highest_averages(&votes, 10, false, &[], &[]), vec![5, 2, 2, 1, 0, 0]);
        assert_eq!(highest_averages(&votes, 10, true, &[], &[]), vec![4, 2, 2, 1, 1, 0]);
        // A short list passes its seats on.
        assert_eq!(largest_remainder(&[60.0, 25.0, 15.0], 5, &[2, 9, 9], &[]), vec![2, 2, 1]);
        assert_eq!(highest_averages(&[60.0, 40.0], 5, false, &[1, 1], &[]), vec![1, 1]);
        // Ties by lot.
        assert_eq!(largest_remainder(&[10.0, 10.0], 3, &[], &[4, 1]), vec![1, 2]);
    }

    #[test]
    fn thresholds_and_open_lists() {
        let rules = ListRules { formula: Formula::Dhondt, threshold: 0.1, waiver_seats: 0, open: false, overhang: false };
        // The small list falls below the bar and its seats go to the others.
        assert_eq!(proportional(&[55.0, 37.0, 8.0], 10, &rules, &[], &[]), vec![6, 4, 0]);
        assert_eq!(proportional(&[55.0, 37.0, 8.0], 10, &ListRules { threshold: 0.0, ..rules }, &[], &[]), vec![6, 4, 0]);
        assert_eq!(proportional(&[55.0, 37.0, 8.0], 10, &ListRules { threshold: 0.0, formula: Formula::SainteLague, ..rules }, &[], &[]), vec![5, 4, 1]);
        // Open lists: personal votes reorder the list.
        let bs = vec![Ballot { voter: PersonId(0), ranking: vec![2], list: Some(0), weight: 3.0 }, Ballot { voter: PersonId(1), ranking: vec![1], list: Some(0), weight: 1.0 }, l(5.0, 0)];
        assert_eq!(list_order(&bs, 0, &[1, 2, 3], false), vec![1, 2, 3]);
        assert_eq!(list_order(&bs, 0, &[1, 2, 3], true), vec![2, 1, 3]);
        assert_eq!(list_votes(&bs, 2), vec![9.0, 0.0]);
    }

    /// A mixed-member house of 10: 5 district seats, 5 list seats, Sainte-Laguë, a 5% threshold waived by one
    /// district seat, overhang kept.
    #[test]
    fn mixed_member_top_up_with_overhang() {
        let rules = ListRules { formula: Formula::SainteLague, threshold: 0.05, waiver_seats: 1, open: false, overhang: true };
        // Party vote: A 50, B 30, C 16, D 4 (below the bar). Districts: A 2, B 0, C 3 (more than its share), D 0.
        let votes = [50.0, 30.0, 16.0, 4.0];
        let t = top_up(&votes, &[2, 0, 3, 0], 0, 10, &rules, &[], &[]);
        // Shared by Sainte-Laguë among A, B, C: 5, 3, 2. C won 3 districts: it keeps them (overhang 1).
        assert_eq!(t.entitled, vec![5, 3, 3, 0]);
        assert_eq!(t.list_seats, vec![3, 3, 0, 0]);
        assert_eq!(t.overhang, 1);
        assert_eq!(t.list_seats.iter().sum::<u32>(), 5 + t.overhang);
        // Without overhang the house stays at 10: C keeps its 3, A and B share the other 7.
        let t = top_up(&votes, &[2, 0, 3, 0], 0, 10, &ListRules { overhang: false, ..rules }, &[], &[]);
        assert_eq!(t.overhang, 0);
        assert_eq!(t.entitled.iter().sum::<u32>(), 10);
        assert_eq!(t.entitled, vec![4, 3, 3, 0]);
        assert_eq!(t.list_seats, vec![2, 3, 0, 0]);
        // A district seat waives the threshold: D (4%) with one district seat shares in the list vote.
        let t = top_up(&votes, &[2, 0, 2, 1], 0, 10, &rules, &[], &[]);
        assert!(t.entitled[3] >= 1);
        assert_eq!(t.entitled.iter().sum::<u32>(), 10 + t.overhang);
        // An independent's district seat comes off the top.
        let t = top_up(&[50.0, 50.0], &[1, 1], 1, 10, &rules, &[], &[]);
        assert_eq!(t.entitled, vec![5, 4]);
        // A list with too few names leaves its seats to the others.
        let t = top_up(&[50.0, 50.0], &[0, 0], 0, 10, &rules, &[2, 99], &[]);
        assert_eq!(t.list_seats, vec![2, 8]);
    }
}
