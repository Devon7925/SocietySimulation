//! What goes wrong on this world, in which seasons, and what blunts it.
//! Each hazard gets at least one answer that protects everyone at once: a
//! standing work, a discovery, or a stock held against it.
use super::*;
use K::*;

fn round2(x: f32) -> f32 {
    (x * 100.0).round() / 100.0
}

pub(crate) fn build(g: &mut Gen) {
    use HazardKind::*;
    let mut kinds = vec![Blight, Sickness, Ruin, Inundation, Incursion];
    if g.strange >= 0.15 && g.rng.chance((g.strange + 0.25).min(1.0)) {
        kinds.push(Derangement);
        if g.strange > 0.8 {
            // The strangest worlds are sure of their strange weather.
            kinds.swap(0, 5);
        }
    }
    let n = 2 + g.weighted(&[0.3, 0.4, 0.22, 0.08]);
    let keep = if g.strange > 0.8 && kinds.len() == 6 { 1 } else { 0 };
    g.rng.shuffle(&mut kinds[keep..]);
    kinds.truncate(n);
    let n_seasons = g.c.seasons.len();
    for kind in kinds {
        let id = HazardId(g.c.hazards.len() as u16);
        let name = g.nm.fresh(&mut g.rng);
        // Seasons it comes in: one or two bad ones, the rest nearly safe.
        // Chance a day in its bad season: between them a town's hazards strike most years. (Drawn as a chance in a
        // twenty-eighth of the year, spread over its days.)
        let per_day = (crate::types::DAYS_PER_YEAR as f32 / 28.0).recip() * match kind {
            Blight => g.rng.range(0.015, 0.05),
            Sickness => g.rng.range(0.01, 0.03),
            Ruin => g.rng.range(0.008, 0.02),
            Inundation => g.rng.range(0.015, 0.05),
            Incursion => g.rng.range(0.008, 0.02),
            Derangement => g.rng.range(0.012, 0.04),
        };
        let worst = match kind {
            // Sickness with the cold, fire with the heat, flood with the bad going; the rest as it falls.
            Sickness => (0..n_seasons).min_by(|a, b| g.c.seasons[*a].harshness.total_cmp(&g.c.seasons[*b].harshness)).unwrap_or(0),
            Ruin if g.rng.chance(0.6) => (0..n_seasons).max_by(|a, b| g.c.seasons[*a].harshness.total_cmp(&g.c.seasons[*b].harshness)).unwrap_or(0),
            Inundation => (0..n_seasons).min_by(|a, b| g.c.seasons[*a].going.total_cmp(&g.c.seasons[*b].going)).unwrap_or(0),
            _ => g.rng.index(n_seasons),
        };
        let spread = g.rng.chance(0.4);
        let chance: Vec<f32> = (0..n_seasons)
            .map(|s| {
                let near = s == worst || (spread && (s + 1) % n_seasons == worst);
                let c = if near { per_day } else { per_day * g.rng.range(0.0, 0.15) };
                (c * 1e6).round() / 1e6
            })
            .collect();
        let mut h = HazardDef { id, name, gloss: String::new(), kind, chance, severity: 0.0, days: 1, strikes: Vec::new(), below: 0.0, deranges: Vec::new() };
        let (works, cause): (&[&str], &[&str]) = match kind {
            Blight => {
                let mut living: Vec<usize> = (0..g.res_kind.len()).filter(|r| matches!(g.res_kind[*r], ResKind::Soil | ResKind::Stand | ResKind::Run | ResKind::Water)).collect();
                g.rng.shuffle(&mut living);
                living.truncate(g.rng.int(1, 3) as usize);
                living.sort();
                h.strikes = living.into_iter().map(|r| ResourceId(r as u16)).collect();
                h.severity = g.rng.range(0.3, 0.7);
                h.days = g.rng.int(5, 14) as u8;
                (&["ring of smoke-towers", "line of blessing-posts", "hedge of bitter herbs", "watch of scare-fires"], &["a grey rot", "a creeping mould", "a swarm of borers", "a wilting wind", "a murrain"])
            }
            Sickness => {
                h.severity = g.rng.range(0.12, 0.4);
                h.days = g.rng.int(6, 14) as u8;
                (&["sick-house set apart", "great cistern of clean water", "burning-ground for the foul"], &["a coughing fever", "a sweating sickness", "a spotted fever", "a wasting flux"])
            }
            Ruin => {
                h.severity = g.rng.range(0.06, 0.25);
                h.days = g.rng.int(1, 3) as u8;
                (&["fire-pond and bell", "watch-tower with its buckets", "ring of fire-breaks"], &["fire running from roof to roof", "a beam-eating worm", "a shaking of the ground", "a rot of the walls"])
            }
            Inundation => {
                h.below = round2(g.rng.range(-0.35, 0.15));
                h.severity = g.rng.range(0.3, 0.7);
                h.days = g.rng.int(2, 8) as u8;
                (&["dyke", "flood-channel", "line of spill-banks"], &["a flood over the low ground", "a tide of mud", "a drowning fog that lies in the hollows", "a creeping mire"])
            }
            Incursion => {
                h.severity = g.rng.range(0.1, 0.4);
                h.days = g.rng.int(1, 3) as u8;
                (&["palisade and gate", "town wall", "ditch and thorn-bank", "ring of watch-posts"], &["raiders out of the uplands", "a migration of great beasts", "night-thieves from the wilds", "a host of hungry wanderers"])
            }
            Derangement => {
                h.severity = g.rng.range(0.3, 0.9);
                h.days = g.rng.int(2, 7) as u8;
                let days = h.days as f32;
                let mut menu = vec![
                    Effect::WantRate { want: Want::Rest, factor: round2(g.rng.range(1.4, 2.2)), days },
                    Effect::Vigour { factor: round2(g.rng.range(0.6, 0.9)), days },
                    Effect::Disposition { pref: g.rng.index(16) as u8, shift: round2(g.rng.range(0.1, 0.3) * if g.rng.chance(0.5) { 1.0 } else { -1.0 }), days, heritable: false },
                    Effect::WantRate { want: Want::Company, factor: round2(g.rng.range(1.5, 2.5)), days },
                    Effect::Foresight { factor: round2(g.rng.range(1.5, 3.0)), days },
                    Effect::Aptitude { factor: round2(g.rng.range(0.5, 0.8)), days },
                ];
                g.rng.shuffle(&mut menu);
                menu.truncate(g.rng.int(1, 2) as usize);
                h.deranges = menu;
                (&["ring of ward-stones", "still-bell on its tower", "wind-wall", "line of spirit-poles"], &["a wind that robs the town of sleep", "a season of bad dreams", "a humming in the air that sets tempers on edge", "a fog that dulls the wits", "a falling of bright dust that turns heads"])
            }
        };
        h.severity = round2(h.severity);
        h.gloss = cause[g.rng.index(cause.len())].to_string();
        g.c.hazards.push(h);

        // What blunts it.
        let mut answers = 0;
        if g.rng.chance(0.85) {
            let factor = round2(g.rng.range(0.3, 0.6));
            let reach = if matches!(kind, Blight) || g.rng.chance(0.3) { g.rng.int(18, 40) as u16 } else { 0 };
            let founding = g.rng.chance(0.6);
            let hours = g.rng.range(3000.0, 11000.0) * if reach > 0 { 0.4 } else { 1.0 };
            let noun = works[g.rng.index(works.len())];
            let b = buildings::infra(g, noun, vec![Effect::Shield { hazard: id, factor }], reach, founding, hours);
            g.bshield[b.ix()] = true;
            buildings::materials(g, b);
            answers += 1;
        }
        if g.rng.chance(0.5) {
            g.shield_techs.push((id, round2(g.rng.range(0.6, 0.85))));
            answers += 1;
        }
        if answers == 0 || g.rng.chance(0.35) {
            // A stock held against it: something the town can lay in.
            let forms: &[K] = match kind {
                Blight => &[Preserve, Salt, Staple],
                Sickness => &[Remedy, Soap],
                Ruin => &[Water, Block, Binder],
                Inundation => &[Timber, Rope, Block],
                Incursion => &[Weapon],
                Derangement => &[Charm, Incense, Draught, Brew],
            };
            let c: Vec<GoodId> = g.goods_of(forms).into_iter().filter(|x| g.c.goods[x.ix()].effects.is_empty()).collect();
            if let Some(x) = g.rng.pick(&c).copied() {
                let factor = round2(g.rng.range(0.7, 0.9));
                g.c.goods[x.ix()].effects.push(Effect::Shield { hazard: id, factor });
                answers += 1;
            }
        }
        if answers == 0 {
            g.shield_techs.push((id, round2(g.rng.range(0.5, 0.75))));
        }
    }
}
