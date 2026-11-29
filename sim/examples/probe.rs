// Scratch probe: what forecasts say about striking each statute in force, some way into a run under a council.
use society::forecast::Change;
use society::statute::*;
use society::types::*;
use society::{engine, forecast, law, worldgen};

fn stats(w: &World, f: &forecast::Forecast) -> (f32, f32) {
    let ad = w.present_adults();
    let n = ad.len() as f32;
    let m = ad.iter().map(|p| f.of(*p)).sum::<f32>() / n;
    let sd = (ad.iter().map(|p| (f.of(*p) - m).powi(2)).sum::<f32>() / n).sqrt();
    (m, sd)
}

fn main() {
    let args: Vec<u64> = std::env::args().skip(1).filter_map(|s| s.parse().ok()).collect();
    let seed = args.first().copied().unwrap_or(1);
    let days = args.get(1).copied().unwrap_or(20) as u32;
    let mut w = worldgen::generate(seed);
    let open = Selection::Election { method: VoteMethod::Plurality, franchise: "is_adult".into(), weight: "1".into(), candidacy: "is_adult".into() };
    let s = Statute::draft("The Council", vec![
        Clause::Body(BodyDef { name: "Council".into(), seats: 5, selection: open, term_days: 56, salary: 1.0, eligibility: "is_adult".into(), by_ward: false }),
        Clause::Procedure(ProcedureDef { constitutional: false, proposers: vec![Proposer::Body { name: "Council".into() }], steps: vec![Step::Body { name: "Council".into(), threshold: 0.5 }], veto: None }),
    ]);
    if std::env::args().any(|a| a == "elect") { law::enact(&mut w, s, "founding charter"); }
    engine::run_days(&mut w, days);
    println!("day {} pop {} well {:.3}", w.day(), w.stats.population, w.stats.mean_wellbeing);
    let ids: Vec<(StatuteId, String, f32)> = w.statutes.iter().filter(|s| s.is_active()).map(|s| (s.id, s.title.clone(), s.stats.approval)).collect();
    for h in [21u32, 28, 35] {
        w.settings.forecast = ForecastMode::Fork { horizon_days: h, samples: 1 };
        for (id, title, approval) in &ids {
            let f = forecast::forecast(&w, &Change::Repeal(*id));
            let (m, sd) = stats(&w, &f);
            println!("h={h} repeal \"{title}\" (approval {approval:+.2}): mean {m:+.4} sd {sd:.4} better {:.2} worse {:.2} {:?}", f.summary.share_better, f.summary.share_worse, f.summary.notes);
        }
    }
}
