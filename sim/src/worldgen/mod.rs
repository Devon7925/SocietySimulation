//! Founding the town: terrain, parcels, districts, and the founding itself -
//! buildings, firms and households - from `Codex::founding`.
//!
//! STATUS: contract and skeleton. `generate` returns the tiny hand-built
//! world of `testkit` (re-seeded) until this module is written, so that the
//! API, the runner and the engine have a world to run. v1's worldgen
//! (`sim/legacy/worldgen/`) laid out one fixed village; little of it carries
//! over beyond the founding charter.
//!
//! What `found` must deliver
//! -------------------------
//! A complete, ready-to-run `World`, deterministic in (codex, seed, settings), on which `testkit::check`
//! finds nothing wrong. In the order things depend on each other:
//!
//!  1. **The polity.** The town jurisdiction (the root: `gov::create_jurisdiction(name, None)`) with a treasury;
//!     the office "Sovereign" held by `Actor::Player` with every power and `Selection::Fixed`; ordinary and
//!     amending procedures of proposer Sovereign, step Assent Sovereign. Districts are made in step 3.
//!  2. **The map** (`Map::blank` then filled): about 130 tiles square per thousand people
//!     (`Settings::population`); height and water; ground kinds (`space::ground`); a road net grown outward from
//!     the first crossing (`Map::lay_road`; quality falls away from the centre); gates where roads leave the
//!     map; `Map::centre` and `Map::heart` (an open square at the crossing, a `PlaceKind::Square` place or a
//!     building of the landmark square type). No two seeds lay out alike.
//!  3. **Districts and parcels.** Districts that follow how the town grew, each a child of the town
//!     (`gov::create_jurisdiction`), each with a `PlaceKind::Street` place registered in `Map::streets`.
//!     Parcels (`World::add_parcel`) fronting the roads, each in one district, each with its `door` on the road;
//!     resources laid as deposits by each `ResourceDef`'s abundance, patchiness and liking for ground, with
//!     `PlaceKind::Wilds` places (and unowned parcels) where a resource lies beyond the built town.
//!  4. **The founding plan.** `Codex::founding` gives stations of each recipe per thousand people: scale it to the
//!     population, put up the buildings those recipes are done in (`World::add_building`) on parcels that hold
//!     the resource a recipe draws on, found a firm for each (`economy::found_firm`, `take_site`, `add_line`),
//!     owned by founding households (some by one owner, some several sites under one firm - do not impose a
//!     pattern the planner did not), stocked with a few days' inputs and tools, with coin in the till. Dwellings
//!     of the landmark house type (and whatever other dwelling and lodging types are known) for everyone; the
//!     landmark hall, watch-house, market, store and school where the charter's institutions need them, owned by
//!     the town. There is no fixed list of public buildings.
//!  5. **People.** Households (families with children, couples, singles, elders; `demography::new_household`,
//!     `new_person`, kin tied, a taste per household with variation) housed: most owning their dwelling
//!     (`housing::move_in(.., None)`), some leasing from households that own several (`move_in(.., Some(rent))`),
//!     a few lodging or guests. Engaged at the firms (`economy::engage`) in the crafts the recipes ask for, with
//!     mastery to match (`Person::skills`), standing terms at the culture's working hours, wages near
//!     `Codex::base_wage` scaled by craft; owners engaged as owners. Leave some adults without engagements.
//!     Friendships among neighbours and workmates. Preferences drawn independently: no correlation with wealth
//!     or work is imposed. Purses and larders with some weeks' living.
//!  6. **The charter.** Founding statutes through `law::enact(w, s, "founding charter")`: a common peace (theft
//!     forbidden), a levy that covers what the founding agencies cost, a watch and clerks (`Clause::Unit`,
//!     `Clause::Clerks` - which `law::enact` founds as agencies). The founding's "known" techs are already in
//!     the codex (`Codex::known`).
//!  7. **Finish.** `World::reindex()`, `law::rezone(w, None)`, `public::rebuild_reach(w)`, `stats::refresh(w)`.
//!     The clock stands at `FOUNDING_SLOT` on day 0 with everyone at home.
use crate::types::*;

/// Generate a world from a seed: this world's codex (`codex::gen::generate(seed, settings.gen)`), then the town
/// founded on it. Deterministic in the seed and settings.
pub fn generate(seed: u64, settings: &Settings) -> World {
    let codex = crate::codex::gen::generate(seed, settings.gen);
    found(codex, seed, settings)
}

/// Found a town on a given codex. See the module comment for what it must deliver.
///
/// STUB: ignores the codex it is handed and returns `testkit`'s tiny hand-built world (its own tiny codex, a dozen
/// people), with the seed and settings set.
pub fn found(_codex: Codex, seed: u64, settings: &Settings) -> World {
    let (mut w, _) = crate::testkit::tiny_world();
    w.seed = seed;
    w.luck = seed;
    w.rng = crate::rng::Rng::new(seed);
    w.settings = settings.clone();
    w
}

/// The town grows at its edge: carve a new parcel beside the outermost road nearest `near` (extending the road
/// if need be), in the district it falls in, owned by the town, unzoned until `law::rezone` is called for it.
/// Called by `housing` when land inside is dear and nothing is free. None if the map has no room. STUB: none.
pub fn subdivide(_w: &mut World, _near: (i32, i32), _size: (i32, i32)) -> Option<ParcelId> { None }
