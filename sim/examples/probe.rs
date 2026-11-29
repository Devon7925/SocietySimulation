use society::statute::*;
use society::types::*;
use society::{engine, forecast, worldgen};
use society::forecast::Change;

fn stats(w: &World, f: &forecast::Forecast) -> (f32, f32, f32) {
    let ad = w.present_adults();
    let n = ad.len() as f32;
    let m = ad.iter().map(|p| f.of(*p)).sum::<f32>() / n;
    let sd = (ad.iter().map(|p| (f.of(*p) - m).powi(2)).sum::<f32>() / n).sqrt();
    let abs = ad.iter().map(|p| f.of(*p).abs()).sum::<f32>() / n;
    (m, sd, abs)
}

fn main() {
    let seed: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut w = worldgen::generate(seed);
    engine::run_days(&mut w, 20);
    let noop = Statute::draft("Nothing", vec![Clause::Declaration { text: "Nothing changes.".into(), rename_town: String::new() }]);
    let tithe = w.statutes.iter().find(|s| s.title == "The Tithe").map(|s| s.id).unwrap();
    for h in [14u32, 21, 42] {
        w.settings.forecast = ForecastMode::Fork { horizon_days: h, samples: 1 };
        let t = std::time::Instant::now();
        let f = forecast::forecast(&w, &Change::Enact(noop.clone()));
        let dt = t.elapsed().as_secs_f64() * 1000.0;
        let (m, sd, abs) = stats(&w, &f);
        println!("noop  h={h}: mean {m:+.4} sd {sd:.4} mean|d| {abs:.4} notes {:?} ({dt:.0} ms)", f.summary.notes);
        let f = forecast::forecast(&w, &Change::Repeal(tithe));
        let (m, sd, abs) = stats(&w, &f);
        println!("tithe h={h}: mean {m:+.4} sd {sd:.4} mean|d| {abs:.4} better {:.2} worse {:.2} notes {:?}", f.summary.share_better, f.summary.share_worse, f.summary.notes);
    }
}
