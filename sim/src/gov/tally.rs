//! Counting votes. Everything here is a pure function over weighted ballots,
//! so each voting method can be tested on its own and behaves the same
//! whoever is voting.
//!
//! Candidates are numbered `0..n`. Ties are broken by `lot`: a priority per
//! candidate drawn before the count, lower winning (an empty `lot` falls back
//! to the lower candidate number).
use crate::statute::VoteMethod;
use serde::{Deserialize, Serialize};

/// One voter's ballot.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ballot {
    /// How much the ballot counts.
    pub weight: f32,
    /// Candidate numbers, most preferred first. Anyone left off ranks below everyone listed.
    pub ranking: Vec<u16>,
    /// How many from the top of `ranking` the voter finds acceptable (approval voting).
    pub approved: u16,
}
impl Ballot {
    pub fn ranked(weight: f32, ranking: &[u16]) -> Ballot { Ballot { weight, ranking: ranking.to_vec(), approved: 1 } }
    pub fn approving(weight: f32, ranking: &[u16], approved: u16) -> Ballot { Ballot { weight, ranking: ranking.to_vec(), approved } }
    /// The highest-ranked candidate still in the running.
    pub fn first(&self, alive: &[bool]) -> Option<usize> {
        self.ranking.iter().map(|c| *c as usize).find(|c| alive.get(*c).copied().unwrap_or(false))
    }
    fn position(&self, c: usize) -> Option<usize> { self.ranking.iter().position(|x| *x as usize == c) }
}

fn lot_of(lot: &[u32], c: usize) -> u32 { lot.get(c).copied().unwrap_or(c as u32) }

/// The candidate still in the running with the highest score.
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
/// The candidate still in the running with the lowest score (ties: the worse lot goes).
fn worst(scores: &[f32], alive: &[bool], lot: &[u32]) -> Option<usize> {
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

/// First choices among those still in the running.
pub fn plurality_scores(ballots: &[Ballot], n: usize, alive: &[bool]) -> Vec<f32> {
    let mut s = vec![0.0; n];
    for b in ballots { if let Some(c) = b.first(alive) { s[c] += b.weight; } }
    s
}
/// One point per ballot that finds the candidate acceptable.
pub fn approval_scores(ballots: &[Ballot], n: usize, alive: &[bool]) -> Vec<f32> {
    let mut s = vec![0.0; n];
    for b in ballots {
        for c in b.ranking.iter().take(b.approved as usize).map(|c| *c as usize) {
            if c < n && alive[c] { s[c] += b.weight; }
        }
    }
    s
}
/// With m candidates in the running a first place is worth m-1 points, a
/// second m-2, and so on; candidates a ballot leaves off get nothing from it.
pub fn borda_scores(ballots: &[Ballot], n: usize, alive: &[bool]) -> Vec<f32> {
    let m = alive.iter().filter(|a| **a).count();
    let mut s = vec![0.0; n];
    for b in ballots {
        let mut place = 0usize;
        for c in b.ranking.iter().map(|c| *c as usize) {
            if c >= n || !alive[c] { continue; }
            s[c] += b.weight * (m.saturating_sub(1 + place)) as f32;
            place += 1;
        }
    }
    s
}
fn total_cast(ballots: &[Ballot], alive: &[bool]) -> f32 { ballots.iter().filter(|b| b.first(alive).is_some()).map(|b| b.weight).sum() }

/// Ballots preferring `a` to `b` and `b` to `a`.
pub fn head_to_head(ballots: &[Ballot], a: usize, b: usize) -> (f32, f32) {
    let (mut fa, mut fb) = (0.0, 0.0);
    for x in ballots {
        match (x.position(a), x.position(b)) {
            (Some(i), Some(j)) => if i < j { fa += x.weight } else { fb += x.weight },
            (Some(_), None) => fa += x.weight,
            (None, Some(_)) => fb += x.weight,
            (None, None) => {}
        }
    }
    (fa, fb)
}

/// What a first round of a two-round election yields.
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
    match best(&s, &rest, lot) {
        Some(b) => Some(FirstRound::SecondRound(a, b)),
        None => Some(FirstRound::Winner(a)),
    }
}

fn single(method: VoteMethod, ballots: &[Ballot], n: usize, alive: &[bool], lot: &[u32]) -> Option<usize> {
    if total_cast(ballots, alive) <= 0.0 { return None; }
    match method {
        VoteMethod::Plurality | VoteMethod::Proportional => best(&plurality_scores(ballots, n, alive), alive, lot),
        VoteMethod::Approval => best(&approval_scores(ballots, n, alive), alive, lot),
        VoteMethod::Borda => best(&borda_scores(ballots, n, alive), alive, lot),
        VoteMethod::Runoff => match runoff_first_round(ballots, n, alive, lot)? {
            FirstRound::Winner(a) => Some(a),
            FirstRound::SecondRound(a, b) => {
                let (fa, fb) = head_to_head(ballots, a, b);
                if fa > fb || (fa == fb && lot_of(lot, a) < lot_of(lot, b)) { Some(a) } else { Some(b) }
            }
        },
        VoteMethod::Ranked => {
            let mut alive = alive.to_vec();
            loop {
                let s = plurality_scores(ballots, n, &alive);
                let total = total_cast(ballots, &alive);
                let top = best(&s, &alive, lot)?;
                if total <= 0.0 || s[top] > total / 2.0 || alive.iter().filter(|a| **a).count() <= 1 { return Some(top); }
                let out = worst(&s, &alive, lot)?;
                alive[out] = false;
            }
        }
    }
}

/// Most first choices wins.
pub fn plurality(ballots: &[Ballot], n: usize, lot: &[u32]) -> Option<usize> { single(VoteMethod::Plurality, ballots, n, &vec![true; n], lot) }
/// Two rounds counted from the rankings: a majority of first choices wins,
/// otherwise the top two meet head to head.
pub fn runoff(ballots: &[Ballot], n: usize, lot: &[u32]) -> Option<usize> { single(VoteMethod::Runoff, ballots, n, &vec![true; n], lot) }
/// Strike the weakest candidate and move their ballots on, until someone has a majority.
pub fn instant_runoff(ballots: &[Ballot], n: usize, lot: &[u32]) -> Option<usize> { single(VoteMethod::Ranked, ballots, n, &vec![true; n], lot) }
/// Most approvals wins.
pub fn approval(ballots: &[Ballot], n: usize, lot: &[u32]) -> Option<usize> { single(VoteMethod::Approval, ballots, n, &vec![true; n], lot) }
/// Most points by rank wins.
pub fn borda(ballots: &[Ballot], n: usize, lot: &[u32]) -> Option<usize> { single(VoteMethod::Borda, ballots, n, &vec![true; n], lot) }

/// Fill `seats` places by a single-winner method applied again and again:
/// the winner is seated, struck from every ballot, and the count repeated.
/// (`Proportional` needs lists; see [`proportional`].)
pub fn winners(method: VoteMethod, ballots: &[Ballot], n: usize, seats: usize, lot: &[u32]) -> Vec<usize> {
    let mut alive = vec![true; n];
    let mut out = Vec::new();
    while out.len() < seats {
        match single(method, ballots, n, &alive, lot) {
            Some(c) => { alive[c] = false; out.push(c); }
            None => break,
        }
    }
    out
}

/// Seats for each list by the largest-remainder rule with the Hare quota.
/// `caps[i]` is the most seats list i can fill (its number of candidates);
/// seats a list cannot fill pass to the next largest remainder.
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
    while given < seats {
        let open: Vec<bool> = (0..n).map(|i| out[i] < cap(i)).collect();
        let Some(i) = best(&rem, &open, lot) else { break };
        out[i] += 1;
        rem[i] -= 1.0;
        given += 1;
    }
    out
}

/// Votes for each list: a ballot counts for the list of its first choice.
pub fn list_votes(ballots: &[Ballot], list_of: &[u16], n_lists: usize) -> Vec<f32> {
    let alive = vec![true; list_of.len()];
    let mut v = vec![0.0; n_lists];
    for b in ballots {
        if let Some(c) = b.first(&alive) {
            let l = list_of[c] as usize;
            if l < n_lists { v[l] += b.weight; }
        }
    }
    v
}

/// List-proportional election. `lists[i]` holds the candidates of list i in
/// the order they take seats. Returns those elected.
pub fn proportional(ballots: &[Ballot], lists: &[Vec<u16>], seats: u32, lot: &[u32]) -> Vec<usize> {
    let n = lists.iter().flat_map(|l| l.iter()).map(|c| *c as usize + 1).max().unwrap_or(0);
    let mut list_of = vec![u16::MAX; n];
    for (i, l) in lists.iter().enumerate() { for c in l { list_of[*c as usize] = i as u16; } }
    let votes = list_votes(ballots, &list_of, lists.len());
    let caps: Vec<u32> = lists.iter().map(|l| l.len() as u32).collect();
    // A tie between lists goes to the list whose leader drew the better lot.
    let list_lot: Vec<u32> = lists.iter().map(|l| l.first().map(|c| lot_of(lot, *c as usize)).unwrap_or(u32::MAX)).collect();
    let won = largest_remainder(&votes, seats, &caps, &list_lot);
    let mut out = Vec::new();
    for (i, l) in lists.iter().enumerate() { out.extend(l.iter().take(won[i] as usize).map(|c| *c as usize)); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The capital-city example: plurality, the two-round runoff and the
    /// instant runoff each pick a different city.
    fn tennessee() -> Vec<Ballot> {
        // 0 Memphis, 1 Nashville, 2 Chattanooga, 3 Knoxville
        vec![
            Ballot::approving(42.0, &[0, 1, 2, 3], 2),
            Ballot::approving(26.0, &[1, 2, 3, 0], 2),
            Ballot::approving(15.0, &[2, 3, 1, 0], 2),
            Ballot::approving(17.0, &[3, 2, 1, 0], 2),
        ]
    }

    #[test]
    fn methods_disagree_on_the_classic_case() {
        let b = tennessee();
        assert_eq!(plurality(&b, 4, &[]), Some(0));
        assert_eq!(runoff(&b, 4, &[]), Some(1));
        assert_eq!(instant_runoff(&b, 4, &[]), Some(3));
        assert_eq!(borda(&b, 4, &[]), Some(1));
        assert_eq!(approval(&b, 4, &[]), Some(1));
        assert_eq!(runoff_first_round(&b, 4, &[true; 4], &[]), Some(FirstRound::SecondRound(0, 1)));
        assert_eq!(head_to_head(&b, 0, 1), (42.0, 58.0));
    }

    #[test]
    fn scores_are_what_the_rules_say() {
        let b = tennessee();
        let all = [true; 4];
        assert_eq!(plurality_scores(&b, 4, &all), vec![42.0, 26.0, 15.0, 17.0]);
        assert_eq!(borda_scores(&b, 4, &all), vec![126.0, 194.0, 173.0, 107.0]);
        assert_eq!(approval_scores(&b, 4, &all), vec![42.0, 68.0, 58.0, 32.0]);
        // With Memphis struck, its ballots pass to Nashville.
        assert_eq!(plurality_scores(&b, 4, &[false, true, true, true]), vec![0.0, 68.0, 15.0, 17.0]);
    }

    #[test]
    fn plurality_majority_and_weights() {
        let b = vec![Ballot::ranked(1.0, &[0]), Ballot::ranked(1.0, &[0]), Ballot::ranked(5.0, &[1])];
        assert_eq!(plurality(&b, 2, &[]), Some(1));
        assert_eq!(runoff_first_round(&b, 2, &[true; 2], &[]), Some(FirstRound::Winner(1)));
        // The same ballots, one voice each.
        let b: Vec<Ballot> = b.into_iter().map(|x| Ballot { weight: 1.0, ..x }).collect();
        assert_eq!(plurality(&b, 2, &[]), Some(0));
    }

    #[test]
    fn ties_go_by_lot() {
        let b = vec![Ballot::ranked(1.0, &[0, 1]), Ballot::ranked(1.0, &[1, 0])];
        for f in [plurality, runoff, instant_runoff, approval, borda] {
            assert_eq!(f(&b, 2, &[]), Some(0));
            assert_eq!(f(&b, 2, &[5, 2]), Some(1));
            assert_eq!(f(&b, 2, &[1, 2]), Some(0));
        }
    }

    #[test]
    fn nothing_cast_elects_nobody() {
        for f in [plurality, runoff, instant_runoff, approval, borda] {
            assert_eq!(f(&[], 3, &[]), None);
            assert_eq!(f(&[Ballot::ranked(1.0, &[])], 3, &[]), None);
        }
        assert!(winners(VoteMethod::Plurality, &[], 3, 2, &[]).is_empty());
        assert!(proportional(&[], &[vec![0], vec![1]], 2, &[]).is_empty());
    }

    #[test]
    fn instant_runoff_moves_ballots_on() {
        // 0 leads on first choices but 1 and 2 share their supporters.
        let b = vec![Ballot::ranked(40.0, &[0]), Ballot::ranked(35.0, &[1, 2]), Ballot::ranked(25.0, &[2, 1])];
        assert_eq!(plurality(&b, 3, &[]), Some(0));
        assert_eq!(instant_runoff(&b, 3, &[]), Some(1));
        // Ballots that name nobody left stop counting: 0 then has a majority of what remains.
        let b = vec![Ballot::ranked(40.0, &[0]), Ballot::ranked(35.0, &[1]), Ballot::ranked(25.0, &[2])];
        assert_eq!(instant_runoff(&b, 3, &[]), Some(0));
    }

    #[test]
    fn approval_and_plurality_part_ways() {
        // A divisive front-runner against a broadly acceptable second choice.
        let b = vec![Ballot::approving(45.0, &[0, 2, 1], 2),Ballot::approving(30.0, &[1, 2, 0], 2), Ballot::approving(25.0, &[2, 1, 0], 2)];
        assert_eq!(plurality(&b, 3, &[]), Some(0));
        assert_eq!(approval(&b, 3, &[]), Some(2));
        assert_eq!(borda(&b, 3, &[]), Some(2));
    }

    #[test]
    fn borda_can_beat_a_majority_favourite() {
        // 51 put 0 first, but everyone ranks 1 first or second.
        let b = vec![Ballot::ranked(51.0, &[0, 1, 2]), Ballot::ranked(49.0, &[1, 2, 0])];
        assert_eq!(plurality(&b, 3, &[]), Some(0));
        assert_eq!(instant_runoff(&b, 3, &[]), Some(0));
        assert_eq!(borda(&b, 3, &[]), Some(1));
    }

    #[test]
    fn several_seats_one_after_another() {
        let b = tennessee();
        assert_eq!(winners(VoteMethod::Plurality, &b, 4, 2, &[]), vec![0, 1]);
        assert_eq!(winners(VoteMethod::Approval, &b, 4, 2, &[]), vec![1, 2]);
        assert_eq!(winners(VoteMethod::Borda, &b, 4, 3, &[]).len(), 3);
        // More seats than candidates: everyone with any support gets in, and no more.
        assert_eq!(winners(VoteMethod::Ranked, &b, 4, 9, &[]).len(), 4);
    }

    #[test]
    fn largest_remainder_textbook() {
        let votes = [47_000.0, 16_000.0, 15_800.0, 12_000.0, 6_100.0, 3_100.0];
        assert_eq!(largest_remainder(&votes, 10, &[], &[]), vec![5, 2, 1, 1, 1, 0]);
        // Exact quotas leave no remainders to fight over.
        assert_eq!(largest_remainder(&[30.0, 20.0, 10.0], 6, &[], &[]), vec![3, 2, 1]);
        // A tie for the last seat goes by lot.
        assert_eq!(largest_remainder(&[10.0, 10.0], 3, &[], &[]), vec![2, 1]);
        assert_eq!(largest_remainder(&[10.0, 10.0], 3, &[], &[4, 1]), vec![1, 2]);
        assert_eq!(largest_remainder(&[0.0, 0.0], 3, &[], &[]), vec![0, 0]);
    }

    #[test]
    fn a_short_list_passes_its_seats_on() {
        // List 0 wins three quotas but has two names.
        assert_eq!(largest_remainder(&[60.0, 25.0, 15.0], 5, &[2, 9, 9], &[]), vec![2, 2, 1]);
        // Nobody left to seat: the places stay empty.
        assert_eq!(largest_remainder(&[60.0, 40.0], 5, &[1, 1], &[]), vec![1, 1]);
    }

    #[test]
    fn proportional_fills_lists_in_order() {
        // Lists: {0, 2} and {1, 3}; a ballot counts for the list of its first choice.
        let lists = vec![vec![0u16, 2], vec![1u16, 3]];
        let b = vec![Ballot::ranked(50.0, &[0]), Ballot::ranked(20.0, &[2, 0]), Ballot::ranked(30.0, &[3, 1])];
        assert_eq!(list_votes(&b, &[0, 1, 0, 1], 2), vec![70.0, 30.0]);
        assert_eq!(proportional(&b, &lists, 3, &[]), vec![0, 2, 1]);
        assert_eq!(proportional(&b, &lists, 1, &[]), vec![0]);
        // Winner-take-all would have given the second list nothing.
        assert_eq!(winners(VoteMethod::Plurality, &b, 4, 2, &[]), vec![0, 3]);
    }
}
