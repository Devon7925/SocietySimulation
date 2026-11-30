//! Tests of the generator.
use super::*;

#[test]
fn one_world() {
    let c = generate(1, GenOptions::default());
    assert_eq!(validate(&c), Vec::<String>::new());
}

/// Not a test of anything: prints what the first draw for each seed looks like (run with `--nocapture`).
#[test]
#[ignore]
fn survey() {
    let opt = GenOptions::default();
    let (mut lo, mut hi, mut sum) = (f32::MAX, 0.0f32, 0.0f32);
    let mut bad = 0;
    let mut shares = [[f32::MAX, 0.0f32, 0.0]; N_WANT + 2];
    for seed in 1..=200u64 {
        let g = attempt_world(seed, 0, opt);
        let l = planner::liveability(&g.c);
        let v = validate(&g.c);
        if !l.problems.is_empty() || !v.is_empty() {
            bad += 1;
            println!("seed {seed}: {:?} {:?}", l.problems, v.iter().take(3).collect::<Vec<_>>());
        }
        if l.by_want[3] > 0.25 || l.imports > 0.1 || l.by_want[2] > 0.2 || l.by_want[0] < 0.3 {
            println!("seed {seed}: odd shares {:?} imports {:.2}", l.by_want.iter().map(|x| (x * 100.0).round()).collect::<Vec<_>>(), l.imports);
        }
        lo = lo.min(g.scale);
        hi = hi.max(g.scale);
        sum += g.scale;
        let mut row = l.by_want.to_vec();
        row.push(l.housing);
        row.push(l.imports);
        for (i, x) in row.iter().enumerate() {
            shares[i][0] = shares[i][0].min(*x);
            shares[i][1] = shares[i][1].max(*x);
            shares[i][2] += x / 200.0;
        }
    }
    println!("first draws failing: {bad}/200; scale {lo:.2}..{hi:.2} mean {:.2}", sum / 200.0);
    for (i, s) in shares.iter().enumerate() {
        let name = if i < N_WANT { ALL_WANTS[i].name() } else if i == N_WANT { "housing" } else { "imports" };
        println!("  {name}: {:.1}%..{:.1}% of subsistence labour, mean {:.1}%", s[0] * 100.0, s[1] * 100.0, s[2] * 100.0);
    }
}
