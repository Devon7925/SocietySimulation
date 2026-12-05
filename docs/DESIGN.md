# Design (second version)

A town of a few thousand people on a world that is generated, not written: its goods, crafts, buildings, pastimes, discoveries and dangers differ from seed to seed. The player writes laws in plain English; a drafting model compiles them into statutes; the townspeople respond. The player can follow any individual through their day.

The first version (`docs/DESIGN-v1.md`, code under `sim/legacy/`) was a village of ninety with four goods and fixed trades. Its institutions - statutes, offices, procedure, enforcement, forecasting, unrest - carry over. Its economy, map, daily life and research are replaced by the general forms described here. Read v1 for the mechanics that carry over (wellbeing parts, opinions, the enforcement chain, bills, risings); this document overrides it wherever they differ.

## Principles

1. **One source of desire.** Each person has sixteen base preferences (`types::Pref`) and a taste (`codex::Taste`). Nothing else about what a person wants is specified. Wanting a job, a second job, a meal, a house, an office, a law or a revolt is derived by asking what serves their wellbeing.
2. **No scripted outcomes.** No rule says what a policy or a market structure results in. Monopoly pricing, shortages under a ceiling, free-riding on a common wall, a bank run: if they happen it is because each firm, shopper, lender and neighbour did what suited them. When you find yourself writing a rule about what something *results in*, replace it with a rule about what an individual *does*.
3. **Nothing particular is in the code.** The code knows *kinds* (a good, a recipe, a practice, a building type, an effect, a hazard) and the eight material wants every person has (`codex::Want`). It never names a particular good, trade, building, pastime, weekday or technology. Those live in the `Codex`, generated from the seed. No `match` on a specific good; no constant that is "the price of food". If a mechanic needs to find something (the hall where the council meets), it asks the codex (`Codex::landmarks`) or searches by property ("a practice that yields Sustenance").
4. **Law is data.** A statute is a list of clauses with expressions. The player's laws and the townspeople's are the same kind of thing through the same procedure. Statutes name codex things by their generated names; validation resolves and checks them.
5. **The state sees only records.** Expressions read what is on record about a person, a firm, a parcel or a transaction (`scope.rs`), never preferences or tastes, except through an official assessment.
6. **Every link in enforcement and administration is a person** who decides by `decide.rs` whether to do their part - and who can be paid not to.
7. **The player is not special.**
8. **Deterministic and forkable.** `World` is plain data: `Clone` and serde. All randomness goes through `World::rng` (restarted each slot from seed and slot, as v1's forecast fix does). Same seed, same commands: same history, on any machine, whatever threads the host uses.
9. **Cost grows with people, not with people squared.** Nothing per slot may loop over all people, all pairs, or all parcels. People are woken when their activity ends (a time wheel), wants are advanced lazily, markets are per firm, searches are over short remembered lists. Target: 30 microseconds per person per simulated day on one core in release (60 ms a day for 2,000 people), measured, reported, and defended.

## Layout

```
sim/src/
  codex/        the generated world: types (mod.rs), generator (gen/)
  types.rs      people, households, World
  space.rs      map, parcels, buildings, units, places
  firm.rs       firms, engagements, gigs, loans
  statute.rs    the law format            polity.rs   institutions
  expr.rs scope.rs decide.rs forecast.rs engine.rs stats.rs api.rs rng.rs testkit.rs
  worldgen/     terrain, parcels, districts, the founding (buildings, firms, households) from Codex::founding
  economy/      production, stocks, selling and buying, prices and wages, hiring and gigs, the outside traders, lending
  housing/      tenure, letting and selling, lodging and sleeping rough, building and decay, zoning as it binds
  public/       agencies, works and their upkeep, hazards, common subscriptions
  life/         the planner over practices, wants, doses, wellbeing, opinions, voice
  law/          validate, describe, enact, conduct, fiscal, statuses, events, zoning and districts as law, manual
  enforce/      witnesses, enforcers, courts, punishment, bribes
  gov/          selection, procedure, townspeople's bills, unrest
  demography/   birth, death, marriage, households, migration
  research/     scholars, progress, discovery; private research
sim/legacy/     the v1 modules, not compiled: reference for porting (`legacy/core/` holds v1's types, statute, polity, scope, decide)
sim/tests/      whole-town tests through the public interface
web/ server/    browser client (simulation in workers) and the clerk endpoint
```

Each module's `mod.rs` holds its public contract; other modules call only those functions. A module's own state lives in its struct on `World` (`w.econ`, `w.housing`, ...) and in the per-person / per-household / per-firm extension structs it owns. The doc comment at the head of each `mod.rs` says what the module owns and how it meets the others; a function marked STUB there is still to be written, one marked REAL is bookkeeping the rest already stands on. Official assessments (v1's `assess.rs`) belong to `law`.

### Doors

A few things are shared by every module and have exactly one way in. Nothing else may write the fields behind them.

* **Where a person is**: `World::set_loc` (keeps `World::here`, who is at each place, true). **When they next act**: `World::wake_at` (keeps the time wheel true). Other modules move and stop people through `life::go`, `life::hold`, `life::interrupt`.
* **Who owns land and buildings**: `World::set_parcel_owner` / `set_building_owner` (keep each owner's `Holdings` true); sales go through `housing::convey`.
* **Coin**: `World::transfer` between purses (a household's, a firm's till, a treasury); `World::mint` / `World::sink` for the only places coin enters or leaves (the traders, the gates, the mint, loss), tallied in `World::flows`, so that `coin() == founding coin + flows.net()` always. All income reaches a person through `law::pay_income(payer, person, gross, kind)`; all treasury movements through `law::treasury_pay` / `treasury_collect`.
* **Work**: engagements through `economy::engage` / `leave_engagement`; labour reaches a firm by one call when a stint ends (`economy::work_done`), never slot by slot.
* **The books that are kept twice** (jobs and staff, sites and premises, deposits, guests, holdings, party rolls) are checked by `testkit::check`, which every module's tests should end on and worldgen's founding must pass.

## Time

15-minute slots, 96 a day, 7-day weeks, a 28-day year, as v1. The year is divided into the codex's seasons (two to five). Rest days, weekday names and usual hours are the culture's (`Codex::culture`), not constants. Adult at 16, elder at 60. A new world's clock stands at 06:00 on day 0.

## The codex

See `sim/src/codex/mod.rs`, which is the contract; read all of it. In brief:

* **Wants** (fixed): sustenance, rest, company, diversion, health, comfort, standing, safety. Each person carries a level 0..100 for each (100 = sated); levels fall at the want's rate and are raised by practices.
* **Goods**: raw, material, consumable, durable, tool, service. Services are never stocked. Each has bulk, perishability, a place in flavour space, perhaps effects, perhaps a price in the outside world.
* **Recipes**: inputs, tools, hours by skill, joint outputs, overhead, season multipliers, a site resource, a nuisance, a tech gate. What firms do.
* **Practices**: what people do with their own time - goods and slots in, wants out. Meals, sleep, pastimes, rites, lessons, cures. Two practices answering the same want are substitutes; one practice needing two goods makes them complements; nearness in flavour space makes substitutes closer.
* **Building types**: dwellings (one unit or many), lodgings let by the night, works, worked ground, venues, stores, halls, infrastructure that serves everyone in reach.
* **Effects**: the world's stranger properties, as hooks the code knows how to apply (less sleep, a shifted disposition, sharper watchers, truthful courts, better yields nearby...). A codex decides which exist, carried by what.
* **Hazards**: blight, sickness, ruin, inundation, incursion, derangement - each with its seasons, and each blunted mainly by things that protect everyone at once.
* **Fields and techs**: a generated graph. A tech grants recipes, practices, building types, yields, thrift, capability levels, shields. Its true cost and (in part) its grants are hidden; the town works from guesses that sharpen with progress.
* **Capabilities**: twelve fixed dials that non-goods mechanics read (storeys, reckoning, records, word, carriage, storage, healing, teaching, arms, watching, raising, works).
* **Culture and outside**: the calendar, the tongue names are made from, usual hours; who comes to trade, how often, with how much room in their holds.
* **The founding plan**: the generator proves the world liveable - every want answerable through known recipes from local resources or trade, with labour to spare - and records the mix of stations a town needs (`Codex::founding`), base prices and the base wage. Worldgen builds the founding town from it.

## Space (`space.rs`)

```rust
ParcelId, BuildingId, UnitId, PlaceId            // u32 ids, never reused
struct Map { w, h, height: Vec<i8>, ground: Vec<u8>, parcel_at: Vec<u32>, road: Vec<u8> /* 0 none, else quality 1..=255 */,
             streets: Vec<(JurId, PlaceId)>, gates, centre, heart: PlaceId /* the open place at the first crossing */ }
struct Parcel { id, rect, jur: JurId /* its district */, owner: Owner, resources: Vec<Deposit{res, amount, cap}>,
                building: Option<BuildingId>, door: (i32,i32), land_value: f32, zone: ZoneRules /* cache, law's */, ext: housing::ParcelExt }
struct Building { id, kind: BuildingTypeId, parcel, place: PlaceId, name, rect, storeys: u8, condition: f32 /* 0..1 */,
                  owner: Owner, units: Vec<UnitId>, built_day, value: f32, firms: Vec<FirmId> /* with premises here */, standing: bool }
struct Unit { id, building, kind: UnitKind /* Dwelling, Room, Station, Stall, Office */, tenure: Tenure, ask: f32, quality: f32 }
enum Tenure { Vacant, Held /* used by the building's owner */, Lease { tenant: Owner, rent: f32 /* per day */, since: i32, arrears: f32 }, Nightly }
struct Place { id, kind: PlaceKind /* Building(BuildingId), Square, Green, Street, Gate, Wilds */, name, pos: (i32,i32), rect, jur, public: bool, outdoor: bool }
enum Owner { None, Household(HouseholdId), Firm(FirmId), State(JurId) }
struct Holdings { parcels, buildings }           // on every household, firm and jurisdiction: what it owns
```

(Enum variants with data are written with named fields in the code - `Housing::Unit { unit }`, `Tenure::Lease { .. }` - so that they serialise with a tag.) A building's units follow its class: dwellings, rooms, stations (works, worked ground, venues), stalls (stores), offices (halls); works that serve by standing there have none. A square or green may be a plain place or a building of the codex's landmark square / green type; either way it is `outdoor`.

* The map is as large as the town needs (about 130 tiles square per thousand people) and is generated: terrain height and water, where each resource lies, a road net grown outward from the first crossing, districts that follow how the town grew. No two seeds lay out alike. There is no fixed list of public buildings: the founding puts up what the codex's founding plan and the charter's institutions need.
* People are *at* places. A building is one place however many units it has. Outdoor places: squares and greens, one street place per district, gates, and the wilds where each resource is gathered.
* Travel time is O(1) (`World::travel_slots`): straight-line distance times a detour factor, over pace (walking, the season's going, the road quality along the way sampled at the ends and middle, any `Pace` effect). No travel matrix. The client finds a path on the tiles for the animation. While walking, a person is at the street place of the district they are bound for.
* Any owner may own any number of parcels and buildings. Ownership is of the parcel and of the building on it (normally the same owner); units are let singly.
* Districts are jurisdictions (`polity`), a tree under the town. A parcel is in exactly one lowest-level district; redistricting reassigns parcels. Local law is a statute of a district; where someone lives, works or stands decides which local laws reach them, as v1.
* The town grows: vacant parcels are built on, the edge is subdivided when land inside is dear, buildings decay without upkeep and fall.

## People and households (`types.rs`)

As v1 (preferences, genes, wellbeing, felt, trust, opinions, wishes, kin, friends, statuses, scores), with:

```rust
Person { ..., taste: Taste, wants: [f32; N_WANT], wants_at: u32 /* slot they were last brought up to date */,
         skills: Vec<(SkillId, f32)> /* 0..1 mastery; common labour implicit at 1 */, jobs: Vec<Engagement>,
         doses: Vec<Dose{ effect: Effect, until: u32 }>, activity: Activity, ... }
enum Activity { Idle, Travel, Sleep, Practice(PracticeId), Work(u8 /* index into jobs */), Gig(u32), Shop, Seek /* work or lodging */,
                Patrol, Attend, Vote, Protest, Rebel, Campaign, Corvee, Jailed, Crime, Leaving }
Household { ..., money: f32, stock: Vec<f32> /* per good, dense */, housing: Housing, deposits: Vec<(FirmId, f32)>, loans: Vec<LoanId>,
            holdings: Holdings, firms: Vec<FirmId> /* it holds shares in */, econ: /* economy's: known sellers... */, home: /* housing's: guests... */ }
enum Housing { Unit(UnitId) /* owned or leased: see the unit's tenure */, Guest { host: HouseholdId, since: i32 }, Nightly(UnitId), Rough }
```

* **Housing is a state, not a fact.** A household may own its dwelling, lease it, lodge by the night, stay as guests of kin or friends for as long as the hosts will have them (their regard, their crowding, how long it has been), or sleep rough. Each has its consequences for rest, comfort, safety and health through the same practices and wants as everything else. Households move when it suits them - to be near work, to a district whose rules they prefer, to something they can afford.
* **Work is a set of engagements**, not a job.
* **Nobody knows the town's mind.** A statute's approval (`Statute::stats.approval`, the mean adult opinion) is a statistic for the player and forecasts, never an input to anyone's decision. Where a person needs a sense of what the town thinks (how bound they feel to a rule, the esteem it costs to inform, a judge's sense of the statute's backing, an offender's guess at a jury, a drafter's memory of what was tried), they read their own model of it (`decide::perceived_approval`): what the people they deal with think - household, kin, friends by affinity, those they work beside - with their own view as a prior that weighs most when they know few people. It is kept per person (`life::Mind::sense`) and refreshed every few nights. The same holds for the town's other books: how far a rule is broken (`stats.flout_rate`) is read by nobody; a person takes it to be broken as far as the adults they deal with have lately broken it, with what those people tell of and what they have seen or suffered themselves, their own conduct the prior (`decide::perceived_flout`, from `Mind::witnessed`). How others fare (wellbeing's community part) is how their friends, workmates and neighbours under their roof fare, and how lawless the town feels (its security part) is what happened in their district, to them, before their eyes and in the tales of those they deal with (`Mind::fellows`) - never the town's mean or its offences per head.
* **Trust comes from efficacy, not from taking part.** It rises when something a person did - a ballot, a vote or assent in a body, a signature, a bill drafted, a protest or a rising, a vote that seated those who then made the law - helped bring about a change in the law they think good, in proportion to how good (`gov::Civic::acts`, settled by `life` when a statute is enacted or repealed). Working for a change that disappoints, or against one that comes anyway, costs a little. How a law was made counts only through these acts.

```rust
Engagement { firm: FirmId, skill: SkillId, terms: Terms, wage: f32 /* per hour */, since: i32, owner: bool }
enum Terms { Standing { days: u8 /* weekday mask */, from: u8 /* slot of day */, slots: u8 }, Seasonal { until_day: i32, days: u8, from: u8, slots: u8 }, Casual { day: i32, from: u8, slots: u8 } }
Gig { id, poster: Owner, place: PlaceId, skill: SkillId, day: i32, from: u8, slots: u8, pay: f32, taker: Option<PersonId> }
```

  A person may hold several engagements whose hours do not clash, take seasonal work when a recipe's season makes a firm want hands, pick up gigs posted for the day by firms and households (hauling, harvest, building, minding, mending), work for themselves, or any mix. How much to work is their own trade of coin against time by their preferences. Nobody is "a farmer": they are someone whose engagements at present are these.
* **Wants are lazy.** `Person::wants` holds each want as it stood at slot `wants_at`; they fall at fixed rates per want (`life::WANT_FALL`, scaled by doses) and are written forward only when the person is woken (`life::catch_up`) or something feeds or harms them. Anyone else reads `life::want_now`.
* **The time wheel** (`World::wheel`): a person is filed under the slot their activity ends; each slot the engine takes that slot's people and no others (`Wheel::schedule`, `take_due`). Stale entries are harmless: the engine skips anyone whose `until` is still ahead.
* **Skills** are learned by doing and by lessons (`life::learn`); pay and productivity follow mastery. Wages are coins per hour everywhere: engagements, statutes, `Stats::median_wage`.
* **Small decisions and large ones**, as v1: the planner handles the next hour by cheap arithmetic over wants; large decisions (take or leave an engagement, move house, buy property, found a firm, borrow, have a child, emigrate, stand for office) compare wellbeing with and without, by the same parts-and-weights arithmetic for everyone.

## Firms and money (`firm.rs`, `economy/`)

```rust
Firm { id, name, kind: FirmKind /* Private, Coop, Agency(JurId) */, shares: Vec<(Owner, f32)>, manager: Option<PersonId>, staff: Vec<PersonId>,
       sites: Vec<BuildingId>, lines: Vec<Line{ recipe, site: BuildingId, stations: u16 }>, stock: Vec<f32>, cash: f32,
       price: Vec<(GoodId, f32)>, wage: Vec<(SkillId, f32)>, wanted: Vec<(SkillId, u16)>, loans, bank: Option<Bank>, holdings, open,
       today / yesterday: Ledger, sold_today / sold_yesterday: Vec<(GoodId, f32)>, ext: economy::FirmExt }
Bank { deposits: Vec<(Owner, f32)>, pays: f32, charges: f32 /* daily rates it currently offers */ }
Loan { id, lender: Owner, borrower: Owner, principal, rate /* per day */, weekly_due, secured_on: Option<BuildingId>, since, missed: u8 }
```

* A firm is whoever runs some lines of recipes at some sites with some staff: a one-person stall, a works with thirty hands, a landlord's office, a lender, an agency of the state. There are no firm kinds beyond who owns it.
* **Every firm sets its own prices and wages** and learns by trying: it nudges a price or a wage, watches what profit (or, for an agency, its mandate) does, and keeps what worked. Nothing tells a sole seller to charge more or a sole employer to pay less; they find it out, and so does a newcomer who finds the margin worth entering for. Concentration, mark-ups and wage-setting power are outcomes to be measured (`stats`), never inputs.
* **Buying is local and remembered.** A household knows a few sellers of each thing it uses and tries another now and then; it chooses by price, distance, and how the variant sits with its taste. Firms buy inputs the same way from other firms, from stores, or from the outside traders when they are in.
* **The outside** buys and sells tradeable goods at its own prices when its traders call, limited by what they can carry. Coin leaves and enters the town only there, at the gates with migrants, and at the mint.
* **Coin is conserved.** It sits in household purses, firm tills and treasuries. A deposit is a claim on a bank's till, not coin; a loan is a claim on the borrower. A bank that cannot meet withdrawals fails and its depositors lose what it cannot pay. Anyone may lend; a bank is a firm that takes deposits.
* **Entry and exit** as v1's enterprise module, generalised: anyone with the means may take up any known recipe where the building and zoning allow, when by their own reckoning it betters their life; firms that cannot pay their way shut and their premises come on the market.

## Housing and land (`housing/`)

Letting and selling of units, buildings and parcels at asking prices their owners adjust; search by households; guests and their hosts; the nightly trade; sleeping rough; arrears and eviction; building by whoever finds it worth the cost (a household for itself, a builder to sell or let) subject to zoning and to the storeys the town knows how to raise; upkeep and decay; land values. Property income is income like any other.

## Public things (`public/`)

* **Agencies** are firms owned by a jurisdiction, created by statute with a mandate (`Clause::Agency`): keep up these works, run these recipes at this price rule (free, at cost, a set price, or as a firm would), build these buildings, buy and hold these stocks, hand out these goods to these people, lend. The watch, the clerks, schools, a granary, a state bank and a planned industry are all agencies. Their staff are engaged and paid like anyone; unpaid, they leave.
* **Works** are `Infra` buildings: they serve everyone in reach while kept up, whoever paid. They decay.
* **Hazards** strike by the codex's seasons and chances; what blunts them is mostly works, stocks and capabilities.
* **Subscriptions**: households and firms may also pay toward a work of their own accord. Each decides by what the work is worth to *them* and, as far as they care for neighbours, to others - so private provision of a common thing falls short by however much the town free-rides. Nothing in the code says it must.
* This is why a tax base matters, and it differs by world: what a treasury is *for* depends on which hazards, works and capabilities the codex holds.

## Law (`statute.rs`, `law/`)

v1's clauses carry over, with codex things named by string and resolved at validation. Added or widened:

* `Zone { name, where: parcel-expr, allow: [building classes or types], forbid: [...], max_storeys, max_units, min_lot, nuisance_max }` - binds building and change of use.
* `Districts { under: jurisdiction, scheme }` where scheme is `Assign { rules: [(parcel-expr, district name)] }`, `Equal { count, by: "people" | "adults" | "land" }` (compact districts of equal measure), or `Drawn { count, favour: person-expr }` (drawn to give those matching `favour` a majority in as many districts as can be). Creates, merges and redraws districts; bodies elected by district follow the new lines at their next election.
* `Agency { name, tasks, budget, staff, wage, head: office }` generalising v1's `Unit`, `Clerks`, `PublicWorks` and the academy.
* `Plan { for: firm-expr, good, quota, price, sanction }` - a production order binding the firms it names, with what they must sell at; with `Agency` (operate, distribute) and `Property` (take into state hands) this is how a planned economy is written.
* `Levy` bases: income, wages, profit, rent, interest, wealth, land value, building value, sales (of what, by expr), imports and exports, payroll, inheritance, a head tax, tolls at a place, vacancy, nuisance. Rates are expressions, so any schedule can be written.
* `Conduct` actions cover every kind of act a person or firm takes: produce (by recipe or good), sell, buy, consume, practise (by practice), build, let, lodge, lend, borrow, hire, work (hours, age), enter or dwell (by district or place), own (by kind and count, or by share of a market), bribe, plus v1's.
* `Price` targets: any good, wage by skill, rent, interest.
* Scope gains firm and parcel scopes and transaction variables (`good`, `recipe`, `practice`, `building`, `district`, `share_of_market`, `units_owned`, ...).
* The manual given to the clerk is generated per world: the fixed grammar plus this world's glossary.
* Units in statutes: wages are coins per hour (0 where a wage may be left out means the going wage); salaries, stipends, budgets and rents are coins per day; interest is a rate per day. A price or subsidy `target` is a good's name or one of the words `wage` (with an optional `skill`), `rent`, `interest`.
* An enforcement unit is an agency with an `enforce` task: `Clause::Unit` is kept as the plain way to write a watch and becomes one (`AgencyDef::from_unit`); the record enforcement keeps of it is `polity::Squad`.
* **Levels and rights.** `Competence { of, matters, exclusive }` says what a level of government may legislate about (a statute outside its level's competence is void; with no competence clause in force anywhere, any level may legislate on anything). `Right { name, protects }` in a constitutional statute says what no statute may do: burden a protected conduct, turn on a protected distinction, punish beyond a fine without a court of a given kind, take without compensation, tax a base above a cap, deny the vote. A court whose `CourtDef` has `review` may strike a statute or a clause that offends. What offends is mechanical (`law::offends`); whether anyone sues (`decide::would_challenge`, `gov::bring_challenge`) and whether judges strike (`decide::would_strike`, `gov::hear_challenge`) are people's decisions.

## Enforcement and corruption (`enforce/`)

As v1, with places generalised and one widening: **any official discretion can be bought**. A permit, a licence, an assessment, an inspection, a contract let by an agency, a verdict, a vote in a body: wherever a person in an office decides something that another stands to gain or lose by, the gainer may offer and the official may take, each by `decide.rs` (the gain, the chance of being found out, what being found out costs, how bound they feel by the rule). Anti-corruption law is ordinary law: a ban on the act, and instruments that raise the chance of detection.

## Government (`gov/`)

As v1 (selection, procedure, bills, townspeople's lawmaking by search and forecast, unrest), with: bodies elected by district following redistricting; townspeople's bills drawn from the wider clause space (the search enumerates over this world's goods, levy bases, works and hazards, never a fixed list); members may be lobbied.

The format can write out mixed and separated systems (the tests in `statute.rs` write a mixed-member house and a separated-powers frame):

* **A body is made of seat groups** (`BodyDef::groups`; a plain body is one group). Each group has its own selection, constituency (at large, each district, named districts, or apportioned among districts by measure and reckoned again every so often), roll (who votes for these seats), perhaps staggered classes, and may be compensatory: filled last so the whole body matches its list vote. A voter casts one ballot per group they are on the roll for.
* **Voting methods**: plurality (block voting when several seats), runoff, ranked (the single transferable vote when several seats), approval, Borda, and list voting with its rules (formula, threshold, waiver by seats won elsewhere, open lists, overhang).
* **Parties** are standing associations (`Polity::parties`) with members, a leader and a list order - and no creed: what a party stands for is whatever serves those in it.
* **Selection** adds appointment with a body's consent and indirect election through a college (a body's members, or electors returned by districts). Offices and bodies have term limits, and **removal** as a procedure of steps (one body vote is confidence; two bodies is impeachment and trial; a referendum is recall). An office may dissolve named bodies; a decree power may be confined to named matters; `Power::Appoint` names holders where a selection says so.
* **Procedure** adds ratification by districts as a step, and vetoes that several bodies must each vote to override.
* **Procedures by matter** (`ProcedureDef::matters`, kept in `Jurisdiction::by_matter`): a procedure for bills touching named clause kinds (money bills, taxes for a referendum). A bill follows the first such procedure that matches any of its clauses, else the general one; one with no steps removes it. A **chamber step** (`Step::Chamber`) is a body's vote that must also carry among the voting members of each bloc (a concurrent majority: each community's veto), and whose rejection named bodies may overrule in turn (an upper house the lower may overrule).
* **Emergency and temporary law**: `Clause::Suspend` holds statutes out of force (status `Suspended`) for some days or while the suspending statute stands; `Clause::Lapse` makes a statute repeal itself after some days, and the offices and bodies it created go with it.
* **Succession and parliamentary terms**: a hereditary office may name a regent (`OfficeDef::regent`: "kin", or an office) who holds it for a child heir until they come of age (an outgoing holder is never their own heir's regent); an office may serve with a body (`OfficeDef::serves_with`): filled afresh whenever that body is returned whole, as a prime minister by each new parliament.
* **Parties as organisations** (`gov/politics/parties.rs`): `Clause::Party` makes a party by law (or charters one of that name): whom it `admits`, an office whose holder leads it, a body (its organ) whose members order its list and choose its nominees; repeal dissolves it. `Clause::Parties` is the law of parties: registration by members and age, banned names, `only` lawful ones (a one-party state names one), `stand: parties` (only registered parties' nominees stand, as many each as there are seats) and `vet` (a party whose organ passes every candidate by how alike they think). People still join and leave by `party_worth` (refused where a party does not admit them); a party whose members think apart splits behind a dissenting leader, and a small one whose members would rather be in a near, well-regarded larger one merges into it. A party's candidates run on one platform: the proposal of the member highest on its list. Seats, candidates and the people roster carry party labels in the API.
* **Investiture and coalitions** (`gov/coalition.rs`): `Selection::Investiture { body, majority, attempts, fallback, posts }`. When the body is returned, its blocs (parties, and members alone) form a government: the leader of the largest untried bloc invites the blocs nearest in mind until it holds a majority; each weighs its share of the posts by seats against nearness (`decide::coalition_worth`); the body votes (`decide::investiture_vote`) by an absolute, simple or negative majority. The posts named are shared by highest averages and filled from the bloc each fell to; the coalition's programme (the views its members share on laws in force) is recorded. When every attempt fails: a caretaker (with another round a week later), a fresh election, or whoever had the most ayes.
* **Monetary policy** (`public/monetary.rs`): a `Task::Policy` on a lending agency gives its head a mandate - price stability (a target rise in a basket weighted by what sells), employment (a target rate), or a peg (a good's price) - and the bounds of a lending rate and of coin to issue or withdraw a week. Weekly, the governor reads the gap the bank can observe through their own temper (`decide::monetary_stance`), moves the rate within the bounds (the agency lends at it, pays half of it on deposits and charges it on overdrafts) and issues or withdraws coin through `World::mint`/`sink`; insulation is by tenure and removal rules as for any office.

### Coverage of real systems

The game must be able to write any current government. The checklist, with the feature that expresses each and the test in `tests/charters.rs` (or another named test) that writes and runs it:

| System | Verdict | How |
|---|---|---|
| Absolute monarchy, hereditary succession | yes | `Selection::Heredity`, powers decree/appoint/pardon/command/judge, `Abolish` the Sovereign (`an_absolute_monarchy_passes_to_a_child_heir_under_a_regent`) |
| Regency | yes (added) | `OfficeDef::regent` |
| Constitutional monarchy, parliamentary government | yes | monarch's `Step::Assent`; PM by `Appointment{appointer: Parliament}` with `serves_with` (added), `removal` by a body vote (confidence), `may_dissolve` (`a_parliament_chooses_its_prime_minister_and_can_dismiss_them`) |
| Coalition formation | yes (added) | `Selection::Investiture`: blocs bargain over posts by seats and nearness, investiture by absolute/simple/negative majority, caretaker, dissolution or plurality fallback (`a_parliament_forms_a_coalition_and_invests_its_chancellor`, `a_hung_parliament_falls_back_as_its_charter_says`) |
| Presidential | yes | elected office, `VetoDef` with overrides, impeachment as a two-body removal, `term_limit` (`gov_institutions::a_presidential_frame_works_through_its_steps`) |
| Semi-presidential | yes | elected president, PM by `Appointment{consent}`, assembly removal (`a_semi_presidential_frame_names_a_prime_minister_with_consent`) |
| Federal, reserved powers, judicial review | yes | `Competence{exclusive}` for "districts of", district jurisdictions with their own bodies and procedures, `each_district` senate, `Court{review}`, `Step::Districts` (`a_federation_reserves_powers_to_its_states`) |
| One-party state | yes (added) | a cadre `Status` granted by a co-opted politburo, `candidacy: has("cadre")`, indirect secretary (`a_one_party_state_admits_only_its_cadres`); a ruling party made by law (`Clause::Party`) as one of `Polity::parties`, led by an office, its organ nominating and vetting, others banned or unregistered (`Clause::Parties`) (`the_law_makes_a_ruling_party_and_only_its_nominees_stand`, `small_parties_do_not_register_and_the_ruling_party_vets`); parties split, merge and run on one platform (`parties_split_and_merge`, `a_party_runs_on_one_platform`, `the_api_shows_parties`) |
| Theocracy, guardian council | yes | clerical `Status`, council as a procedure step, approved-candidate status as candidacy (`a_guardian_council_vets_laws_and_candidates`); vetting only some matters by a procedure by matter |
| Junta, emergency rule, suspension of rights | yes (added) | `Selection::Force`, decree, `Clause::Suspend` of a rights statute, `Clause::Lapse` (`a_junta_suspends_rights_for_an_emergency`) |
| Direct democracy | yes | `Proposer::Initiative`, `Step::Referendum`, recall by initiative and referendum; mandatory referendum by matter (added) (`taxes_go_to_the_people_and_other_laws_do_not`) |
| Consociational power-sharing | yes (added) | communal statuses, reserved groups on their own rolls, offices by community, mutual veto by chamber blocs (`each_community_holds_a_veto`) |
| Local self-government, appointed governors | yes | statutes and bodies in district jurisdictions; appointers found up the chain (`districts_govern_themselves_under_appointed_governors`) |
| Districting | yes | `Scheme::Drawn` packs and cracks a party's supporters: at a fixed vote share, lines drawn for and against a party part by two to four seats of seven in each town tried (`gov_institutions::redrawn_lines_change_who_is_returned`) |
| Electoral systems | yes | plurality by district (FPTP), runoff, ranked (IRV/STV), list PR with threshold, reserved seats on a roll, indirect (`every_electoral_system_fills_its_seats`); MMP (`gov_institutions::a_mixed_member_house_matches_the_party_vote`) |
| Franchise by age, property, citizenship, residence, sex | yes | `franchise` expressions over `age`, `owns_home`, `has(..)`, `immigrant`, `days_housed`, `sex` (`the_franchise_is_whatever_the_law_says`) |
| Bicameralism with differing powers | yes (added) | money bills by matter to the lower house alone; `Step::Chamber{overrides}` (`the_lower_house_overrules_the_upper`) |
| Independent central bank | partly | a bank-and-lend `Agency` headed by a long-term governor with consent and a removal supermajority, `Reserve`, `Mint` by period (`an_independent_central_bank`); discretionary policy by `Task::Policy`: the governor sets the lending rate and issues or withdraws coin within a mandate of prices, employment or a peg (`central_banks_set_their_rates_by_their_mandates`) |
| Civil service by merit or patronage | yes | `Assessment` and `Selection::Merit`, agency `eligibility` by score or by an appointed status (`the_civil_service_by_merit_and_by_patronage`) |

## Research (`research/`)

Scholars (people engaged by an agency or a firm in a field's craft) add progress to the tech the funder points them at, using its materials. On completion the tech becomes known: grants apply (`Codex::known`, `capability`, `yield_of`). What a tech will cost and do is uncertain until done. A firm's own research gives it the recipe alone for a time before it becomes common knowledge - unless the law says otherwise.

## Engine

`engine::step(w)` advances one slot:

0. The random stream is begun afresh from `World::luck` and the slot's number (`Rng::for_slot`); a forecast due now and still unanswered is computed.
1. At a day's first slot: stats, demography, law (statuses, levies due, assessments), enforcement's morning, public (agencies' day, hazards, what reaches each place), research, economy's morning (plans, postings), housing's morning, life's daily resets. Gov's morning (not in forks) comes a slot later (`engine::GOV_MORNING_SLOT`), so that the day's first step is not also its longest.
2. People whose activity ends this slot (the time wheel, `w.wheel`), in id order, are brought up to date (`life::catch_up`: wants, doses) and choose what next (`life::next`). Nobody else is touched.
3. Law (scheduled event rules), economy, enforcement and gov do their per-slot work (bounded by events, not by population).
4. At a day's last slot: research (scholars' hours), economy's close (wages, ledgers, price and wage learning), housing's (rents, decay), public's, law's (flout rates), life's (wellbeing, opinions), gov's, stats.
5. The slot advances; forecasts requested during the step are settled.

### Forecasts

As v1 (fork, change, run both, compare), with two changes for scale:

* **Jobs with deadlines.** A forecast is requested (`forecast::request(w, change, due_slot) -> JobId`) and its result is read at `due_slot` (a legislator commissions one in the morning and has it by the next morning; the player's is due a few slots on). A job is always forecast from the town *as it stood at the end of the slot it was requested in*, wherever and whenever the computing is done: that is what keeps runs deterministic. With no host helping, it is computed inline at the end of that step. With a host (`forecast::set_hosted`), a snapshot of that moment is kept with the world (and saved with it); the host computes on other threads from its own copy (`forecast::compute`) and hands the result in (`forecast::deliver`); any job not delivered by its due slot is computed inline then, from the snapshot. A result cannot be read before its due slot however early it arrived. Townspeople share a daily budget of jobs (`forecast::try_request`).
* **Forks do not foresee the real dice.** Both futures of a forecast carry a `luck` of the forecast's own, and share it.
* **Variants stay open** (`ForecastMode`): full fork, experience only, blend, and a `Sampled { share }` mode in which only a share of households are compared (all are simulated).

## API and client

* The simulation runs in a Web Worker. Forecast jobs run in a pool of further workers, each a second instance of the same wasm module whose memory is overwritten with a copy of the main instance's between steps (no serialising).
* `static` gives the codex, the map (tiles, parcels, buildings with type, rect, storeys and style) and districts; `frame {view: [x, y, w, h]}` gives clock, headline stats, and the people at places in the viewport as one flat array of eight numbers a person (id, place, activity code, flags, and a walk in progress as from, to, depart, arrive); other views are per panel on demand (`api.rs` lists the commands).
* The client draws everything from the codex's seeds (glyphs, building styles): there is no art for particular things. It shows the codex to the player - goods and how they are made, the tech graph with its uncertainty, markets and who holds them, land and zoning, districts.

## Conventions

* Rust 2021, serde only. No panics on bad input from the API or statutes. No `unsafe`.
* Never index with an id that came from outside without checking.
* No particular codex thing in code or tests' assertions: tests generate a codex (or use `testkit`'s tiny hand-made one) and find what they need by property.
* Every loop in a per-slot path must be bounded by events or by a constant. Say in a comment what bounds it.
* Unit tests beside the code; whole-town tests in `sim/tests/`.
* Comments say what a thing is for in the town's terms, in the plain style of the existing code.

### Working on one module while the others are being written

* Each module's `mod.rs` head comment and its functions' doc comments are its contract. A function marked STUB has a neutral body until its owner writes it; call it as if it worked, and test your own logic with drivers of your own (a test that plays the part of the neighbouring module).
* You own your module's directory. In another module's directory, change nothing; if its contract is wrong or lacks something you need, say so in your report with the exact signature you want.
* The shared files (`types.rs`, `space.rs`, `firm.rs`, `statute.rs`, `polity.rs`, `scope.rs`, `decide.rs`, `engine.rs`, `stats.rs`, `api.rs`, `testkit.rs`, `codex/mod.rs`) may only be *added to*: new fields at the end of a struct under a `// <module>:` comment with `#[serde(default)]`, new helper functions, new enum variants at the end. Never rename, remove or reorder. List every such addition in your report.
* Books kept in two places are kept by the `World` methods that own them (`set_loc`, `wake_at`, `transfer`/`mint`/`sink`, `set_parcel_owner`, ...). Module tests end on `testkit::check(&w)`.
* `cargo run --release --bin codex -- <seed>` prints a generated world. Founding means `codex.has(x.tech)` (many founding recipes carry a known tech), a station is one pair of hands for eight hours, a service recipe has one output whose quantity is customers per batch, kit is one per household.
