# Net present utility: design of the NPC decision rebuild

Branch `worktree-agent-a15673915cfe6b5e0`. Phase 1 code: `sim/src/npu/mod.rs` (the core), the household family
ported in `sim/src/life/{plan,menu,errands,tend}.rs`, wellbeing changes in `sim/src/life/wellbeing.rs`, keyed luck
in `sim/src/rng.rs` + `sim/src/engine.rs`. Results and the honest list of what does not work yet are at the end
(section 11).

---------------------------------------------------------------------------------------------------------------

## 1. The NPU core

### 1.1 Utility
A person's utility on a day is their wellbeing: the parts (comfort, leisure, wealth, family, community, autonomy,
fairness, security, continuity, esteem today; see 1.6 for the agreed revisions), each about -1..1, weighed by their
own sampled preferences (`npu::weights`, the same normalisation `life::reweigh` uses). Nothing else has worth of its
own: not coin, not goods, not want points, not a roof, not jail days. Those are worth exactly the difference they
make to the parts the person goes on to live, discounted.

Discount: one mapping, `delta = patience^(1/DAYS_PER_YEAR)` per day: *patience is the weight a day a year ahead
carries against today* (`npu::delta`). Guards clamp patience to [1e-4, 1-1e-6]; they never bind for sampled prefs.

### 1.2 Money has no utility (the wealth part)
The old `wealth` part valued the household's coin and property against two months of living: a hardcoded money
valuation. Under the settled model (1.6) there is no wealth part at all: money and property are worth only what
they do for the other parts, and relative standing is esteem's. Phase 1 sets the part to a constant 0 (its slot and
`Pref::Wealth` stay until the preferences are laid out afresh in Phase 2; a constant part only rescales everyone's
total, which changes no choice). Esteem still reads the household's wealth rank at 0.25 until esteem is rebuilt on
what the people around you regard.
(An intermediate Phase-1 version used the rank `(wealth_pct-50)/50` as the wealth part; it was nominal-neutral, but
the user's settled model removes the part, so it went.)

What more coin is worth to anyone is therefore only what it buys them in the futures. Nothing in utility or in the
features the estimates are read on is in coin units, so the valuation is nominal-neutral by construction; the
nominal-neutrality test checks the whole town (section 11 for its status: the unported families still hold coin
constants).

### 1.3 What things are worth: futures and probes (`npu::look`)
Every `cadence_days` (setting), at the day's first slot, the world is forked (`forecast::fork_of`) into pairs of
futures with common luck: a control and a probed copy. Common random numbers are made real by **keyed luck**
(`Rng::keyed(luck, slot, key)`): the engine reseeds the world's stream per phase and per woken person, so a
perturbation to one household does not reshuffle every other draw in town. Mortality already had fixed draws per
person.

In the probed copy a share of households (`probe_share`) get one probe each, at a random slot of the first day:
- **want points** for one member (`want_share` of probes): `probe_size` x a day's fall of the want;
- **coin** (`coin_share` of holding probes): `probe_size` x members x a day of the household's own spending;
- **a good** (the rest): `probe_size` x members x the least of it one use takes (`use_qty`, a codex fact).
Both copies run `horizon_days` under exactly the decision policy the real town uses (no forks inside forks: a fork
reads the estimates as they stood). For each probed person, the discounted day-by-day difference in each part,
probed minus control, is measured (`LifeState::day_parts`, recorded nightly), less the average difference of the
unprobed (the probes' spill on the town). What is still different at the horizon - want levels, the household's
coin and goods - is valued at the current estimates (bootstrapped terminal value). Death in one copy counts the rest
of their days at the worst against the mean they were living.

Holdings at the horizon (coin and goods) are valued as what they would fetch at the control future's prices that
day, at what coin is worth to the person; a good nobody sells is valued as itself. This makes a swap at the going price
(food bought for coin, ground bought for coin) neither gain nor loss. It was forced by measurement: valuing each
good's difference at its own noisy estimate let trade-timing noise (a probed household buying a day earlier)
feed back between the coin and food estimates with a gain above one, and the estimates exploded (1e0 to 1e13 in
ten days in the first run); and a lumpy purchase (a plot bought for hundreds of coins) can swamp a probe of a few
coins. Including ground, walls, shares and loans at `stats::wealth_of` values made it worse (firm cash differing
between futures entered every owner's terminal value), so it was taken out again, and the fit was made robust
instead: a median (least-absolute-deviations) regression rather than least squares (`solve`). Using relative prices here is not a separate valuation of money: any good
could serve as the unit of account (Phase 2: the good prices are posted in), and the marginal values themselves
still come only from probes.

**Cold start, without seeds** (user instruction: no prior, floor or default value of money, no special-casing of
the currency). Before anything is measured, a want point is worth only what it does today (the part slope; parts
are linear in want levels) and every holding - coin included - is worth nothing. The warm-up runs
`Foresight::warmup` looks before day 1 from the founding state: in the first look's futures nobody values holdings,
so the probes show want points mattering; in the next, food is used and so measured worth something; then coin
buys food and is measured worth something. If coin comes out worth zero in the first days, that is what the futures
showed (section 11 reports it and its effect on feeding).

**Coin is fitted per real unit**: a coin probe's worth is fitted per day of the household's own spending per head,
and read per coin by dividing by it. Without this (an early version fitted per coin on real-terms features), a
tenfold rescale left a coin worth what it was, i.e. ten times more in real terms; the unit test
`a_tenfold_purse_is_valued_as_it_was` pins this.

The holding probed is special in the terminal value: how much of it is still held at the horizon (`keep`, the
discounted share left, at most `delta^H`) is not valued at the old estimate, which would make the estimate chase
itself slowly (a contraction of only `delta^H` per look, and an amplification of noise by `1/(1-keep)`), but left to
the fit: per unit, `m(x) = y + keep * m(x')`; the drift `m(x') - m(x)` along the person's own path is taken at the
estimates, so `(1 - keep) * m(x) = y` and the fit is a plain weighted least squares with rows weighed by `1 - keep`
(`Acc::add`). This replaced a first plain-TD version (prior decayed too slowly: coin's value stayed at its seed for
days) and an LSTD version (exploded: near-singular, indefinite normal matrix when `keep` is near 1).

### 1.4 The estimates (`npu::Fit`, `mv`, `worth`, `cost`, `want_worth`)
Per kind (each want, coin, each good) and per part: a linear fit on three real-terms features of the person's state,
over the last `window` looks:
- wants: `[1, L, L^2]`, L the want's level (0..1);
- coin: `[1, sat(days of own spending the purse holds), sustenance level]`;
- a good: `[1, sat(uses per member the house holds), sat(days of spending in the purse)]`.
`sat(x) = x/(1+x)`. Nothing in the features is in coin: coin enters only as days of the household's own spending
(both nominal), so the estimates are nominal-neutral. The fit is read only within the range of states it was fitted
on (no extrapolation); `mv` is the pref-weighted marginal value, never below 0 (free disposal). `worth(holding, q)`
integrates mv over q (Simpson), `cost` is giving up, `want_worth` the same for points.

**Coin is not special**: it is one holding among the goods, probed and valued by the same code path. A payment is
valued as giving up that holding (`cost(Holding::Coin, price*q)`), never converted through a "value of money".

**Expected prices** are recorded from the futures (`ExpectState::price`) for the record; decisions read each
household's own beliefs (section 6).

### 1.5 The decision API
Every decision is: choose the option maximising immediate utility + discounted expected change in future value,
read as `sum of worth(gains) - sum of cost(what is given up)`, per slot of time where options take time. Phase 1:
- `npu::mv(w, p, kind, extra)` / `mv_parts` - marginal value (total / per part);
- `npu::worth(w, p, holding, q)`, `npu::cost(...)`, `npu::want_worth(w, p, want, points)`;
- `npu::free_slot(w, p)` - what a free hour of one's own is worth (the leisure part's free-time term, from
  `wellbeing::free_slope`), charged to work-like options;
- `npu::delta(w, p)`, `npu::weights(prefs)`; `npu::Belief` (per household).
`decide.rs` keeps its old functions for the families not yet ported (and a temporary bridge, `legacy_worth`, that
reads the old planner units as the coin they stood for and values it with `npu::worth`, for seeking work or a roof
when not rough, and theft's conscience and shame). Phase 2 deletes `decide.rs` as it stands.

### 1.6 The settled wellbeing model (Phase 2; the core already takes any number of parts)
The core is written against `N_PARTS`/`N_WANT` and stores fits as flat vectors whose length is checked on load, so
changing the part list or the needs is a change of `wellbeing::parts`, the `Pref`/`Want` lists and the codex, not
of the estimator (probes, fits and `mv` loop over whatever parts and wants exist).

Parts, each weighted by a sampled per-person preference:
1. **Comfort**: from the needs - food, rest, health, warmth/comfort, a roof, and felt safety (moved here from the
   old security part). The weights within it vary by person and culture, sampled like prefs (today they are
   hand-set: .28 food, .2 rest, .24 health, .16 comfort, .12 roof).
2. **Leisure**: company, diversion, time of one's own.
3. **Empathy** (was "Others"; the merged family and community parts): feeling how the people you are close to are
   doing. A closeness-weighted **sum with diminishing returns**, not an average: `E = g( sum_j c_ij * u_j )` with
   `u_j` person j's own wellbeing (-1..1), `c_ij` the closeness of j to i, and `g` concave and odd-symmetric about 0
   (e.g. `g(x) = x / (1 + |x|)` scaled into -1..1). Gaining a close person who is doing well (friend, spouse, child)
   raises it; one doing badly lowers it; each further person adds less. Closeness from the actual relationship:
   kinship (parent/child, spouse, siblings), living together, friendship affinity, working together, neighbours;
   the town at large at a small weight through the same closeness. A sampled per-person kin-versus-others
   preference (or per-relationship weights drawn from it) keeps family-minded and community-minded people. Strong
   care for one's own young children comes from the sampled distribution on average, not a rule.
   *What this does to households and children*: under an average, a new friend, spouse or child added nothing (or
   lowered it if they fared below the mean); under a sum, forming a household or having a child adds a close person
   - worth it when they are expected to do well, and costly when they would fare badly (a child going hungry
   lowers the parents' Empathy daily). So the futures value marriage and children through how those people's lives
   go, plus what they do for one (company, intimacy, help, old-age support), against what they cost in holdings and
   time. Diminishing returns stop the "more people = always better" corner.
   Preferences (user decision; added to `Pref` in Phase 1 as `Children`, `Closeness`, `Bond`, sampled per person
   like the rest, from a stream of their own so founded towns are otherwise unchanged; read from Phase 2):
   - **Children** (wish for children): to have and raise children of one's own; each additional child worth less.
     It sits alongside the intimacy need and alongside caring for children through Empathy once they exist, and is
     why fertility does not collapse to near zero once a world has contraception.
   - **Closeness** (closeness weighting): how steeply Empathy favours those close over those less close - from only
     the closest few mattering, to everyone one knows counting nearly equally, down to the town at large.
   - **Bond** (initial closeness to one's own children): how close a newborn starts out to each parent. After that
     closeness evolves through the relationship like any other (time together, care given, how they treat each
     other), so estrangement and lasting bonds both arise.
   These replace every fixed kin weight (e.g. the 0.6 for kin outside the household in `wellbeing::parts`, the kin
   ties in `kin_with_food`, `decide::gift`'s kin terms); kinship's other effects come through closeness and these
   preferences, not separate constants.
4. **Autonomy**.
5. **Continuity**: attachment to custom and habit, and the discomfort of upheaval; real, varying by person.
6. **Esteem**: what the people around you actually regard - others' regard and the culture's honours. Relative
   standing lives here. No fixed values for office, owning a business, having a job or being unemployed.
7. **Curiosity**: learning, novelty, understanding.
8. **Meaning**: feeling one's life matters - contributing, belonging to something.

Removed: **Fairness** (disadvantageous inequality is relative standing, in esteem; advantageous inequality is care
for others; being singled out by a rule shows as esteem and autonomy); **Security** (theft, punishment and disorder
count through their consequences in the futures; felt fear is the safety need inside comfort); **Wealth** (1.2).
Prefs removed: Wealth, Fairness, Security (and Family/Community as separate part weights, replaced by Empathy plus
the kin-vs-others preference). Decision prefs stay: risk, patience, conformity, diligence (the felt cost of work),
temperance (restraint with vices), sociability. The arbitrary offsets in autonomy/continuity go where not needed.

Needs: the existing eight wants (sustenance, rest, company, diversion, health, comfort, standing, safety), with
curiosity and meaning served by generated practices (teaching, stories, rites, sacred places...), plus a new need,
**intimacy** (closeness and sex with a partner), served by generated practices, wearing and refilling like the
others. Children follow from sex as a biological world fact (fertility by age and health) unless the world has
contraception as a generated practice or technology that people choose by NPU. There is a sampled wish for
children (the `Children` preference, above); once born they are cared for through Empathy, and their usefulness and old-age support come from the
futures. Courtship and marriage become NPU choices and agreements. No faith part: rites and traditions are worth
what they give (company, community, continuity, comfort, meaning); religions arise and spread on that basis.
Everything that read `Pref::Family` directly (births, exile in `sanction_cost`, lessons, `decide::gift`) becomes NPU.

Mistaken causal beliefs (a rite brings rain) would arise if beliefs about what a practice does were learned from
one's own correlated experience and gossip (section 6) rather than read from the codex. No machinery now; noted as
the route.

### 1.7 Proposed population criterion for the gate (for the user; the gate is unchanged)
"Population within +-25%" does not fit towns meant to grow from bands. Proposal: over the run,
(a) **no collapse**: population never falls below 75% of its founding level, and the last year is not below the
first by more than that;
(b) **deaths not from want**: hunger (and exposure) deaths at most 1% a year, as now - growth must not come with
starvation;
(c) **plausible growth for the technology**: annual growth between -2% and the most the world's biology allows
(births by fertility facts minus deaths at the age schedule), and no faster than the food supply measured in the
run grows (fed share stays >= 90%);
(d) **no runaway**: population stays under the land's carrying capacity for the technology in use (a world fact
the codex/land generator can state), so a town cannot "pass" by exploding past what its land feeds.

---------------------------------------------------------------------------------------------------------------

## 2. Money as a good (Phase 2)

User decision: *"Ordinary good, issued by law: the engine has no money concept; trades are swaps of goods. The
default starting charter issues a token and levies taxes and fines in it, and the player can abolish, debase or
replace it. People can also barter, or come to use another good as money if the futures show it buys things.
Inflation, debasement and commodity money can all arise."* With R6 (section 5) the town starts with no charter and
no token: currency arises (or not) by choice and law.

Engine:
- `Household::money`, `Firm::cash`, treasury become stock of a good. `World::transfer/mint/sink` become generic
  per-good movements (`move_goods(from, to, good, q)`, `make`, `destroy`) keeping the Door accounting per good.
- Sellers post prices in one or a few goods, chosen by NPU (the goods their buyers hold that are worth most to the
  seller per unit of what they give up). A buyer pays in any good the offer accepts. No n-way barter search: offers
  are posted, buyers pick.
- A token is a codex good with no practice use, created by law (issuance statute names it). Its value to anyone is
  measured exactly like any good: what holding it lets them do in the futures. So inflation, debasement, a
  commodity money (grain, salt) arising, and a token becoming worthless all come out of the same estimator.
- Founding hands out nothing (R6). A town that later abolishes its currency must work by barter well enough to feed
  people: a test alongside the zero-capital one.
- Statutes' amounts are denominated in a currency named by law: schema field `currency: GoodId` on fines, taxes,
  fees, wages-in-law, interest caps; `law/validate.rs` checks it is a good; `law/describe.rs` names it; the clerk in
  `server/drafter.js` asks/defaults to the current legal tender; `web/` shows prices in the goods quoted.
- Banks and a central bank keep accounts in a designated currency good (but see section 3: they become agreements).

Phase-1 compliance: the valuation core already treats coin as one holding (`Holding::Coin` sits beside
`Holding::Good`), so turning coin into a codex good is a change of indices, not of method.

---------------------------------------------------------------------------------------------------------------

## 3. Agreements for all (Phase 2)

User decision: one court-enforced promise replaces banks, deposits, loans, jobs and leases.

Primitive `Agreement { parties, obligations: Vec<Obligation>, pledges, transferable, made_day, court }`,
`Obligation { from, to, what: Goods(good, q) | Labour(hours, place, skill) | Use(property, terms), when: schedule }`.
Transferable claims are notes. Breach goes to the existing enforcement and courts (`enforce`, `law`); remedy is
seizure of pledged property or damages.

Decisions, all NPU through the futures:
- **offer/accept**: a party values the agreement as the worth of what they receive minus the cost of what they give
  over its schedule, discounted, times the believed reliability of the counterparty (their belief, section 6),
  plus/minus what breach would bring them (seizure, sanctions valued by the futures - jail days, lost standing).
  Posted offers (a firm's opening, a landlord's vacancy, a lender's terms) make matching cheap.
- **keep/break**: at each due date, keep if worth(keeping) > worth(breaking, with the sanction's measured cost).
- Jobs = labour-for-goods agreements; leases = use-for-goods; deposits = a promise to return goods on demand;
  loans = goods now for more later, with pledges. Firms (section 4.1) are partnership agreements.
- Laws regulate agreements by content (interest caps, reserve rules on whoever holds others' goods, labour hours,
  minimum pay); agencies are state parties to agreements (taxes are obligations imposed by statute).

Removed: `Firm::bank`, `economy/bank.rs`, `Household::deposits`, `loans`, `World::loans`, `Person::jobs` special
`Engagement` type (becomes a view of labour agreements), `Housing::Unit` tenancy (a view of use agreements).
Effort/risk: large. Every economic module touches it; tests that set up jobs/leases/loans directly need restating
(same meaning, new constructor) and must be listed. Estimate 3-5x the size of Phase 1.

---------------------------------------------------------------------------------------------------------------

## 4. Further structure (Phase 2)

### 4.1 Firms as agreements
A firm is a partnership agreement among people pooling goods and labour. Form, split, merge, dissolve by NPU of the
partners (each values their share of the firm's expected output in the futures against outside options). Pricing,
production, stock, inputs, entry, expansion, land and closing maximise the owners' NPU: profit in goods, valued by
each owner's measured marginal value of those goods, with expected prices from beliefs. Probes include a firm's
extra stock of each good it holds (cash among them).

Lessons from the consolidation round (coordinator), and how NPU answers each without throttles:
- *A firm's forward profit projection kept zombies alive* (fed .795 -> .703). Under NPU nobody reads a firm's
  self-estimate: a worker staying unpaid or an owner topping up values that choice by what the futures realise for
  *them* (the paired-fork difference in their own parts and holdings), so a failing firm's promise is worth what it
  delivers in the futures, which is little.
- *Stock holding by rule* raised food prices (firms holding 5.8 days of inputs) and let rich houses hoard. The
  marginal rule: hold one more unit while its measured worth exceeds what it costs - for a household, the coin it
  takes at what coin is worth to them; for a firm, the owners' value of the goods given up. What stops hoarding is
  real: a unit beyond what is used before it spoils is measured worth ~0 in the futures (spoilage and wear are in
  them), coin tied up is valued at its own measured worth, and buying more raises the price others face (the
  futures carry that). Phase-1 caveat: fits are read clamped to the range of states seen, so a state far beyond
  any probe (a very rich purse) reads the edge value; probes must cover the rich tail (probe allocation by holding
  quantile is a Phase-2 refinement).
- *Deleting business-start gates* made everyone found the same firm in a week (fed .53, firms x5). NPU entry is
  valued in the futures, which contain the other entrants: a founder's probe ("found this firm") is run in a future
  where others decide too, so a crowded gap shows low realised value. Entry decisions also need to be staggered by
  information, not by throttles: each founder decides on their own beliefs of the gap (section 6), which differ.

### 4.2 Households by choice
Who lives together and pools is an NPU choice (join, leave, marry, take in kin); biology stays world facts. The
household becomes the people currently pooling (an agreement of the simplest kind).

### 4.3 No scripted outside world (user decisions)
Removed entirely: the scripted outside traders (`economy/trade.rs`, `Codex::outside`, `outside_price`, the traders'
timetable and holds). For this rebuild there is **one core group** of hunter-gatherer bands on its land and no
other group is simulated: the group lives on what its own land provides, and anything that needs a resource absent
from its land is simply not available. Liveability is a world fact of that land. The gate measures the core group.

Later (design only, nothing built now): the world will hold several groups on a larger land with resources unevenly
spread, interacting only by their members' NPU choices (trade, travel, raid, intermarry, merge, split, migrate)
with individual beliefs about other groups; trade routes, merchants and foreign currencies would arise. To keep that
open, Phase 2 makes no assumption that there is exactly one group: people, land and polity are not hard-wired to
one town (`World::polity.town`, `w.map.heart`, `home_jur_of(..).unwrap_or(w.polity.town)`, the founding charter
are the current single-town assumptions to generalise), and a group carries a fidelity flag (`Full | Coarse`) as the
seam where distant or unwatched groups could later run on a lower-fidelity surrogate with the same state and edges.

---------------------------------------------------------------------------------------------------------------

## 5. Founding: anarchic hunter-gatherer bands (Phase 2)

User decision: *"towns start as anarchic hunter gatherer groups on the land, and can balance this as a reasonably
fed baseline and have them build from there."*
- At founding: people in bands on the land; no firms, no charter, no currency token, no buildings beyond what the
  bands make (shelters by their own hands, `housing::works_for` route generalised).
- The land holds wild food and materials - gather, hunt, fish - as renewable, seasonal, depletable stocks (world
  facts: parcel resources with regrowth, season curves, carrying capacity). `tend` already works land by recipes
  with sites; wild sources are recipes on unowned land with no tools or simple ones.
- The reasonably fed baseline on wild sources is what we balance (world facts of the land and codex), and the gate's
  bar applies to these towns.
- Everything else is built by NPU choices: settling, farming (recipes needing tools/seed, land claims as
  agreements), crafts, trade, agreements, households, eventually law and currency.
- The codex generator produces wild sources and a technology path from them to the rest of its technologies;
  liveability is guaranteed as a fact of the land, not by designing an economy.
- The reference town becomes a hand-built land and codex founded the same way.
- The polity can start empty. No assumption about the player's office is built into founding.

### 5.1 The player as a guiding spirit
User decision: the player is not a person in the world. They propose rules or ideas (English, compiled by the
clerk); each person (or band, or later an institution) adopts or follows by NPU through their own beliefs and the
futures (the existing forecast machinery runs the proposal's world forward). Influence is each person's belief of
how the player's past proposals turned out for them and theirs: individual, information-limited, spread by gossip.
Once institutions exist, a proposal can go through them like any bill if members take it up. The player cannot be
overthrown; losing means being ignored.

Code that assumes the player holds an office (to change in Phase 2): `worldgen/charter.rs` (founding charter, the
player as Sovereign), `worldgen/mod.rs`, `worldgen/town.rs`, `polity.rs` (`holder: "player"`, offices),
`gov/mod.rs`, `gov/politics/unrest.rs` (turning out the player; loss condition), `law/validate.rs`,
`law/manual.rs`, `law/describe.rs`, `statute.rs`, `scope.rs`, `public/mod.rs`, `api.rs` (player actions as an
office holder), `health.rs`, `testkit.rs`, `life/standin.rs`, `enforce/tests.rs`, `bin/run.rs`; the client
(`web/`) and server (`server/`, including `drafter.js`).

---------------------------------------------------------------------------------------------------------------

## 6. Individual beliefs

Requirement: each person's expectations (prices, wages, availability, reliability, the chance of being caught...)
come from what they could know.

Choice (cheapest that is genuinely individual): **the futures measure relationships; people apply them to their
own beliefs.** The fitted marginal values are functions of the person's *own* real-terms state (their wants, their
household's holdings, how long their purse lasts at their own spending): every input is something the person
knows about themselves. What they need about the world beyond - prices, who sells, wages, odds - is a per-person
(Phase 1: per-household) belief state updated only from their own dealings and, in Phase 2, from what they hear
(`decide::circle`/`heard` gossip, with the source's reliability). Learning the fits per person from their own
experience alone would be the purer alternative but is far too noisy at any affordable sample size; the shared fits
are best read as the culture's common knowledge of "what a few days' food in the house does for you".

Phase 1: `npu::Belief` on each household: the last price seen or paid per good (and the day). Updated when the
household looks into buying (the seller's posted price, `plan::choose`) and at the counter (`errands::shop_at`).
Read by: making for sale (`tend`), what theft would bring. Buying itself reads the posted price of a seller they
know (an observation). No household decision reads `stats.price`/`market_price` any more.
Phase 2: beliefs of wages, availability (stock-outs seen), reliability of counterparties (agreements kept or broken,
heard), the chance of being caught (crimes seen or heard punished), the player's influence; gossip spreads them.

---------------------------------------------------------------------------------------------------------------

## 7. Cost and the seams for lower fidelity
Per the user, clear and correct first; level-of-detail later. Seams left:
- **The futures**: `npu::look` is the one place futures are run; a cheaper surrogate (a reduced-form town model
  fitted on the full one) can stand in behind the same `Fit` tables.
- **Unwatched parts of town / large populations**: `Foresight::probe_share` and the per-household probe plan; the
  regression already pools across people by state, so sampling fewer households scales cost down linearly.
- **Per-decision cost** is a table look-up (`mv` = 3 features x parts), already amortised.
Measured cost: section 11.

---------------------------------------------------------------------------------------------------------------

## 8. Settings (the only new numbers)
`Settings::foresight` (`npu::Foresight`): `futures` (pairs per look), `horizon_days`, `cadence_days`,
`probe_share`, `want_share`, `coin_share`, `probe_size`, `window`, `warmup`, `stint_slots` (how long a divisible
task runs before the person chooses again), `reweigh_slots` (how often a household looks again into what to buy or
make). Defaults chosen by measured cost (section 11).

---------------------------------------------------------------------------------------------------------------

## 9. Phase 2 plan: order of work and risks
1. **Estimator hardening** (needs to come first): variance of coin/goods estimates; more futures per look or longer
   windows where noisy; per-firm probes. Risk: medium-high - see section 11, the estimates are noisy.
2. **Wellbeing revisions** (1.6): merged care part, curiosity, meaning, sampled within-part weights, esteem/
   fairness on real holdings. Risk: low-medium (balance).
3. **Money as a good** (2): engine change, per-good transfers, posted prices in goods, statute currency. Risk:
   medium; touches every module but mechanically.
4. **Agreements** (3): jobs, leases, loans, deposits, firms as agreements; remove bank.rs. Risk: high, largest.
5. **Remaining decision families** on NPU: work, firms (4.1), money/lending/gifts, housing, law (sanctions valued
   by futures: jail-day probes, death in futures), politics (vote/protest/rebel as NPU of the policy futures),
   family/households (4.2). Delete `decide.rs`'s weights. Risk: high (gate).
6. **Founding as bands** (5) + codex generator wild sources and tech path; reference land hand-built; player as
   guiding spirit (5.1) including server/web. Risk: high (balance of the fed baseline is new work).
7. **Beliefs and gossip** (6) for wages, availability, reliability, odds.
8. Gate on all town kinds; held-out seeds 35-37 then fresh 38+.
The gate (>=90% fed after y1 etc.) is at risk through steps 3-6; order chosen so each step lands on a working
estimator.

---------------------------------------------------------------------------------------------------------------

## 10. Numbers still in decision code after Phase 1
Household family (ported): kept, with reason - `LEAST_HELPING` (0.3: the least part of a helping that is sat down
to: a fact of eating, as `acts` applies it), the culture's own night (`in_bed_hours`, kept as custom: no going out
in one's night), the minder staying with small children (a constraint), `SHOP_SLOTS` (the activity's length), age
gates (children 6/10/12/14: world facts of who may do what), `menu::PER_WANT` and the shortlist's weekly redraw
(compute bounds), `CROP_SHARE` (a land agreement's terms: Phase 2 agreements), `menu::stale`'s hunger trigger (35,
when to redraw the shortlist: compute), work hours window and elders' age in `work_option` (work family: Phase 2),
the `legacy_worth` bridge (seek work, nightly/guest roof, theft) with its old constants.
Everything else in the household family (COIN_UNITS, IDLE_RATE, urgency/custom multipliers, near_meal, SATED,
repetition penalty, the daily jitter, the child-walk halving, plenty, 0.5 larder cost, `dearness`/`cushion` in
shopping, `provision_worth`, `fresh_days`, `made_worth`, `worth_making`, `HOLD_DAYS`, `EAT_FIRST`, `DEPTH`, the
food-days targets 2/2.5/4, kit-saving 1.5x/40 sittings, price cap 1.3x, shop cost x0.15, rest>=88 gates, nap caps)
is gone.

Added in Phase 2 Step A, with reasons:
- **The want curve** t(x) = 1 - 2(1 - x/100)^2 (`wellbeing::lvl`). Why this shape: it is the simplest concave term
  that is -1 empty and 1 full with a slope that falls evenly to zero at a full want (satiation: a full stomach takes
  no more), so a point counts twice as much at half met as near full. It is a modelling choice, not data. An
  isoelastic term with the elasticity of marginal utility measured for income (eta = 1.26, Layard, Mayraz & Nickell
  2008) was tried in its place (Step A continued, below) and fed people worse: with the empty want counted as one
  point in 101 it is 28x steeper at 0 than at 13, so people ate one handful whenever sustenance touched 0 and let it
  sit near empty. Should it vary by person: yes in principle (people differ in how hard deprivation bites, and the
  terms within comfort and leisure already vary by person, `Within`); there is no data to draw a per-person
  curvature from that I could cite, so it is one population shape for now.
- **Biology of conception** (`demography::family`, `demography::body`): fecundability 0.2 a cycle (Bongaarts &
  Potter 1983; Wood 1994), cycle 29.5 days, gestation 0.75 years. The fixed 2.5-year amenorrhoea is gone (step A,
  section 14): she does not ovulate while feeding by the breast alone (six months) or while in negative energy
  balance, and milk costs her food, so spacing follows food. World facts, not decision weights.
- **Death's utility** (`npu::life_worth`): what being alive is worth is now the futures' measured utility a day
  (`ExpectState::fare`) against death's, discounted by patience and survival. Death's own utility cannot be
  measured: no future shows what not existing is like to the person. It stays defined as every part at its floor
  (-1), the bottom of the scale the parts are built on. The alternative zero point (death = neutral, 0) would make
  anyone faring below the middle of every scale prefer death and value food's survival at nothing or less, which
  is not what people do; I know of no data that fixes the zero, so this is a definition, not a measurement.
  **What a death does to others through their Empathy** is not added to the dying person's own life worth: by the
  wellbeing design, a person's Empathy part reads others' *own* wellbeing (not their Empathy), so another's grief
  is not in the dying person's utility; adding it would put into their valuation something their preferences do
  not hold. It enters where it belongs: in each survivor's own Empathy part (they lose the term for the dead), and
  so in any decision those survivors make about keeping the person alive (gifts of food through `gift_worth`).
  Measuring it directly would take probes that kill a sampled person in a fork; not done.
- **Forager return rates and daily need** (`codex::bands::forage_kcal_an_hour`, `KCAL_A_DAY`): world facts from
  data, below.
- **`reconsiders`**: a standing choice of whom one lives with is looked at again every `Foresight::cadence_days`
  (a compute setting reused), replacing the old daily chances (RECONSIDER 0.02, LEAVE_URGE 0.05, PROPOSAL_CHANCE
  0.05).
- Founding draws (worldgen, not decision code): founding spouses' fondness uniform on 0..1.

Left over from the old town economy (Step A round 5, item 4; for the agreements step): yearly rates turned into
daily ones by `DAYS_PER_YEAR`, which made them 13x smaller when the year went from 28 days to 364. Kept as they
are for now:
- `housing/tenancy.rs:41` rent = worth x (owner's rate + upkeep) a year;
- `worldgen/town.rs:669` founding rent (0.14 + upkeep) / DAYS_PER_YEAR;
- `housing/works.rs:484` a builder's rent less cost x upkeep / DAYS_PER_YEAR;
- `housing/mod.rs:480, 487` upkeep and wear a day;
- `housing/land.rs:58` walls (0.08 + upkeep) / DAYS_PER_YEAR;
- the planner's house upkeep a day (/ DAYS_PER_YEAR), and its tile stock of 2 and 6 years;
- `public/harness.rs:279` keep = full x upkeep + full / 20;
- hazards a day = (DAYS_PER_YEAR / 28)^-1;
- stipend and levy, and interest, a year.
Tests these move: `a_dominant_landlord_finds_out_what_it_can_charge`, `private_provision_falls_short_as_the_town_free_rides`,
`a_stipend_its_levy_cannot_pay_for_is_reckoned_at_what_will_be_paid` (15.6).

---------------------------------------------------------------------------------------------------------------

## 11. Results (Phase 1)

**Verdict: the core is built and deterministic, but the estimator does not yet produce usable values, and the ported
household family starves on it. Phase 1 fails the gate badly. The cause is diagnosed (11.5) and a fix proposed
(11.6) before porting anything else.**

### 11.1 Gate (release, 600 people, 280 days = 10 years)
Full six-luck gate was not affordable at this cost and with these results (a 16-run subset was started and stopped
after year 1 at fed 0.31-0.49); the reduced gate below is seeds 1, 4, 7, luck 1, both binaries on the same runs.

| | main (f02a392) | NPU phase 1 |
|---|---|---|
| fed y1 | 0.926 | 0.404 |
| fed y3+ | 0.919 | 0.210 |
| hunger deaths (3 towns x 10 y) | 8 | 238 (~1.3%/yr) |
| people at the end (from ~1810) | 2059 | 1362 (seed 7: 235) |
| staple p/be y1 / y3+ | 1.03 / 1.37 | 1.62 / 11.06 |
| reference town (seed 2, luck 1) fed y1 / y3+ | 0.963 / 0.958 | 0.782 / 0.229 (hunger 55, p/be 5.07) |
| bare shut, fed y2-3 (seeds 1,4,7) | 0.853 | 0.175 |
| bare broke, fed y2-3 | 0.552 | 0.119 |

Per year (seed 1): household coin falls 418k -> 52k over ten years while firms' coin rises 84k -> 240k; wages go
4.5 -> 32; food p/be 1.8 -> 12.6. Idle share and firm counts are like main's. Households pay what is asked because
coin is valued at about nothing (11.3); purses drain into firms; prices and wages inflate; then households cannot buy.

Diagnostic (not committed): reading every want at its exact immediate value (`part_slope`) instead of the fitted
one gives fed y3+ 0.233. That is no better, so the noise in the want fits is not the cause. The values of stores
(coin and goods) are.

### 11.2 Cost
- Reduced gate wall time: 217 s for three 10-year 600-person towns in parallel, against 15 s on main: **about 14x**
  (roughly 22 s per simulated town-year against 1.5 s).
- `run npu` (quick profile, 600 people): warm-up of 4 looks 6.5 s; ordinary days 260 ms; look days 1.7-2.7 s
  (one paired future of 3 days, every 2 days).
- Per-decision cost is dominated by `errands::shopping`, which halves down a purse over every wanted good, three
  `mv` reads per `worth`. Caching `use_qty` per look halved it. No other optimisation was done.

### 11.3 Estimator diagnostics (`run npu 1 600 10 5 10`; median over adults, rows over the 12-look window)
- Coin, per coin: 0 on days 1-5 (the median fit is clamped at nothing). Probe rows: the pref-weighted worth per
  real unit has a median of -2 to -25, with an interquartile spread of +-150 to +-1000. Mean row weight (1 - share
  kept) is 0.13-0.24: probed households keep most of the coin over a 3-day horizon.
- Sustenance, per point: median 3e-3, interquartile spread +-0.2 to +-3.7. The read value swings between 0 and 0.37
  from look to look.
- Staple goods: their values are mostly 0, with occasional values of hundreds, from 13 to 43 rows each.

### 11.4 Inflation check (minting)
All purses were multiplied by 10 on day 5. Coin's median value per coin was 0 before the mint and 1.2-4.4 after.
**This is not the expected fall.** The value before the mint sat at the zero fixed point (11.5), so the check is
uninformative in the wrong direction. The valuation layer itself is nominal-neutral: the unit test
`a_tenfold_purse_is_valued_as_it_was` (x10 purse, spending and beliefs give x1/10 per coin and identical goods
values) passes. The town-wide x10 season test is **not built**, because the town does not run stably enough for a
behavioural comparison to mean anything.

### 11.5 Why it fails
1. **Stores are not identified over a short horizon.** A founded household holds hundreds of days of coin.
   One-half-day more is not spent within 3 days, so its realised difference there is pure noise, and almost all of
   its value lies at the terminal. The terminal is valued at the current estimate. With no seed, that estimate
   starts at 0 and the regression `(1 - keep) m = y` stays at zero: a self-consistent zero fixed point. The same
   holds for food in the larder. This is not a tuning problem: a TD bootstrap cannot find the value of something
   that is mostly kept, unless something anchors what it is eventually used for.
2. **Utility differences between paired futures are dominated by divergence.** Common random numbers keyed by
   phase and person keep the two copies alike at first. But one household's different choices change shared stock,
   queues and prices, and each person's daily parts then differ by much more than the probe's signal (spreads
   100-1000x the medians).
3. **Clamping noisy fits at zero turns noise into "worthless".** That is what is fatal for coin. Households buy at
   any price, purses drain into firms, and firms' (still old-rule) pricing then inflates.

### 11.6 Proposed fix (for the coordinator's decision before Phase 2)
Keep every value built from prefs and measured in futures, but measure **quantities**, not utility differences,
wherever a quantity carries the value:
- **Envelope / Euler valuation of stores.** A unit held is worth the best use it will be put to, discounted to when.
  - A good: the want points it yields when eaten or used, at the want's value from prefs, via `part_slope` and the
    measured persistence. The best way of using it comes from the known practices.
  - Coin: what it buys at the prices the futures show, valued the same way. Nothing is seeded. If nothing can be
    bought, coin is worth nothing.
  - The futures measure the drawdown rate (how long holdings of a kind last, by state), the prices, and the
    availability. These are direct observations, with much better signal-to-noise than utility differences.
  - Inflation then arises naturally: more coin chasing the same goods raises measured prices, so a coin buys less
    want-utility.
- **Paired-probe utility differences** are kept for what has no direct use: jail days, a roof, a job, family. They
  use antithetic pairs (+x, -x) and larger probes (a compute setting). The fit is not clamped at zero; only the read
  is.
- Cost stays amortised. The quantities come from the same futures.

### 11.7 Tests
Full suite (`cargo test --profile quick --no-fail-fast -- --test-threads=3`): lib 154 pass; integration suites all
pass except the 7 tests in 11.8. New npu tests pass:
`looks_ahead_alike_and_carries_on_after_a_save`, `the_futures_leave_estimates_for_wants_and_coin` (300 people,
4 days) and `a_tenfold_purse_is_valued_as_it_was`.

### 11.8 Failing existing tests (none changed or loosened)
- `life::a_town_lives_its_days_soundly` (hungry town 0.118) and `life::a_founded_town_of_ordinary_means_stays_mostly_fed`
  (0.485 fed): the starvation in 11.1. These are real failures, not old mechanics.
- `life::people_sleep_at_night_and_night_workers_by_day`: day workers are asleep in the day. Sleep is now weighed by
  `want_worth(Rest)` against other uses of the hour, and the fitted Rest value is noisy (11.3). Old rules (rest>=88
  gates, the in-bed factor) are gone. Real failure of the port.
- `life::traces_read_as_a_day`: asserts the trace says "urgency". The urgency multiplier is gone by design: **an old
  mechanic encoded in a test**.
- `life::practices_happen_where_they_say`: index out of bounds at tests/life.rs:200. The test sizes per-person arrays
  on day 1 and indexes by people born later the same day. The changed course of the town put a birth into that day:
  **the test is fragile to births**, not wrong behaviour.
- `charters::the_civil_service_by_merit_and_by_patronage`: agencies not staffed within 20 days. Job taking still runs
  on the old `legacy_worth` bridge (seek), but a day's hire is valued by `worth(Coin)`, which is about nothing.
  Consequence of 11.5.
- `enforce::deterrence_is_local_and_a_watch_is_missed`: no punishments under a watch. Theft is weighed by
  `worth(Coin)` against the scruple and shame bridge; with coin at about nothing, the counts change. Consequence of
  11.5.
- Fixed rather than listed: `api::a_session_through_the_json_door`. A person working a bare plot stands at the
  street with no travel and was invisible to `api::people_in`, which is a real gap in the frame (old code could hit
  it too). `people_in` now shows them when the street is in view; the test is unchanged.

### 11.9 Line counts (before -> after)
| module | before | after |
|---|---|---|
| life/plan.rs | 704 | 625 |
| life/menu.rs | 237 | 210 |
| life/errands.rs | 916 | 808 |
| life/tend.rs | 250 | 170 |
| household family total | 2107 | 1813 |
| decide.rs | 891 | 876 (only the household helpers gone; its weights go in Phase 2) |
| life/wellbeing.rs | 351 | 393 (slopes for the estimator) |
| npu/mod.rs (new core) | 0 | 651 |
| npu/tests.rs | 0 | 66 |
The decision code is net +384 lines after Phase 1: the core is added, and the shrink comes when decide.rs and the
other families' rules go in Phase 2.

## 12. Phase 2, Step A (partial, commit 9923fe3)

### Founding
- `codex::bands::wild`: the generated codex keeps only forager ways known: site recipes with no inputs (tools
  optional: bare hands work at HOME_BARE), one handwork step from gathered goods, practices whose inputs and kit
  are forager goods, ground buildings and a shelter (generated if none). Everything else goes behind generated
  "step from the land" technologies; `reckon` recomputes capability. Generation retries until some known
  sustenance practice can be fed from gathered goods (`forager_fed`).
- `worldgen::bands::found`: bands of 30 (Marlowe 2005: median forager band ~30), land sized for the population at
  about a third of capacity (Birdsell 1953 / Hayden 1975: foragers at a fifth to a third of capacity), camps
  spread over dry ground, a shelter per household, an 8x8 grid of open country with renewable seasonal deposits.
  No coin, stock, firms, leases or statutes.

### Valuation (replaces the phase-1 regression of discounted utility)
- A want point: flow (its weighed part slope at the level, while it lasts, by measured persistence) plus the
  continuation: the measured effect at the horizon of a point of want i on every want j (an 8x8 matrix from the
  paired probes; each entry shrunk by positive-part James-Stein against its own standard error), solved as
  V = a + d^H M V per person each morning.
- A good: its uses (practices, recipes, kit), from the person's own points at the want levels their futures show
  (`expect.level`), each use with the rate the house would put units to it (codex need, scaled to the measured
  drawdown). A unit at the margin is worth the best use, reached once what is held ahead of it has gone to that
  use; kit and what goes into kit are one-offs. Inputs to a use are charged at min(worth at margin, replacement
  cost by any known recipe at the person's measured time worth).
- Time: the worth a slot of what they chose to do in the futures (`expect.slot`), measured per person.
- Coin: max over believed prices of mv(good)/price; zero in bands (no prices seen). Neutrality test passes.
- Wellbeing want terms are concave: t(x) = 1 - 2(1 - x/100)^2.
- Sleep and long practices count the health they mend (`acts::mend_gain`).

### Gate (120 people, 10 years, 1 luck, release)
| run | fed y1 | fed y3+ | hunger | exposure | pop end | born | carry |
|---|---|---|---|---|---|---|---|
| seed 1 | 0.25 | 0.83 (0.92-0.94 in y7-10) | 6 | 18 | 87 | 6 | 467 |
| seed 4 | 0.03 | 0.60 | 10 | 27 | 70 | 0 | 219 |
| seed 5 | 0.63 | 0.63 | 3 | 14 | 86 | 2 | 966 |
| seed 7 | 0.25 | 0.63 | 5 | 14 | 52 | 2 | 280 |
| reference | 0.34 | 0.13 | 20 | 13 | 83 | 8 | 184 |
Cost: 20 s per 120-person 10-year run (about 6x main's per-person cost; looks are most of it).

### Why it does not pass yet
1. Births almost stop: `demography::family::child_worth` is still the old rule (wealth, hardship, crowding
   weights); with no coin and poor comfort it is negative. Every run shrinks. A5 (wish for children, intimacy,
   conception from sex unless contraception is chosen) is the fix and is not built.
2. Rest and comfort sit at 0 for most adults; health falls; "exposure" deaths. In the sim's physics rest only
   feeds wellbeing and sleep's mending, so the measured worth of sleep is low and gathering wins the night.
3. Raw food is 7.5 sustenance per unit against a need of 100 a day; bare-handed gathering gives 10-20 points an
   hour. Bands live once they make a pot (boiling gives 4x) and their tools: seed 1 reaches 0.92-0.94 by year 7.
   The codex's labour figures were made for a trading town.
4. Valuation still mixes average and marginal: the time price is the mean chosen rate, which undervalues the
   marginal hour when one activity (gathering) pays far more than the rest.
5. Not built: the 8-part wellbeing model, Empathy, intimacy and the closeness prefs in use, households by choice,
   food sharing within the band (children depend on their own household's adults), the hand-built reference land.

## 13. Phase 2, Step A continued (the commit after 9923fe3)

### Built (items 1-8 of the coordinator's list)
1. **Eight-part wellbeing** (`life::wellbeing::parts_with`): Comfort (sustenance, rest, health, comfort want, roof,
   safety, weighed within by the person's own `Within::comfort`, a flat Dirichlet draw), Leisure (company,
   diversion, intimacy, hours of one's own, by `Within::leisure`), Empathy (`E = s/(1+|s|)`, `s = sum_j c_ij^k u_j`,
   `k` the odds of `Pref::Closeness`, `u_j` j's own wellbeing), Autonomy, Continuity, Esteem (standing want and
   wealth rank, honours), Curiosity (what they learned today), Meaning (rites kept, and the wish for children:
   `(1-c)(2 sat(rites)-1) + c(2 sat(n)-1)`, `c = Pref::Children`, `n` living children, each adding less). `Pref` is
   8 part weights + 6 decision prefs + Children, Closeness, Bond. Old names `Family/Community/Fairness/Security/
   Wealth` remain only as aliases for the families not yet ported (law, politics, economy).
   **Intimacy** is a ninth want (falls 20 a day: two or three times a week, Westoff 1974), answered by "lying
   together" (generator and reference), done at home with one's spouse there and free.
   **Conception** (`demography::lay_together`): when lying together ends, her chance that day is
   `fert(age) * (1 - (1-0.2)^(cycles in a day))` (fecundability, Bongaarts & Potter 1983; Wood 1994), none while her
   youngest is under 3.25 years (gestation folded in, as a child is born the day it is conceived; lactational
   amenorrhoea from !Kung birth spacing, Howell 1979; Konner & Worthman 1980). No codex has contraception yet, so
   the choice is whether to lie together: its worth carries `chance * child_worth` (`plan::score_practice`).
   `child_worth` (NPU, per parent): the Meaning gain from one child more and the Empathy gain from one person more
   (as close as `Pref::Bond`, faring as the house's young fare), held as long as they look ahead, against the
   household's measured per-head drawdown of every good over a childhood at its marginal worth to them, plus the
   law's birth payments at coin's worth. The old `child_worth` and its CONCEPTION/KEEN/LONE/FAMILY_JOY/CHILD_FADE/
   MINDING/KEEP_SHARE/HARDSHIP/PUT_BY weights are deleted. **Bond**: parent and child start as close as the parent's
   `Pref::Bond` (at birth, and for founding kin); founding spouses' fondness is a uniform draw.
2. **Food sharing** (`life::errands::gift_worth`, `best_gift`, `give_option`, `ask`, `give`): giving a helping of
   good g to j is worth `w_i[Empathy] * empathy_slope_i(j) * worth_j(g, q) / (1 - w_j[Empathy]) - cost_i(g, q)`.
   A host asked at the door gives helping by helping while that is positive; an adult may also carry food to
   anyone on their friend list (kin included through Bond) when it beats their other uses of the time. No quota,
   no chance of refusal, no 25% spare, no cap of 3.
3. **Households by choice** (`demography::family`): marrying is worth the intimacy a partner brings (wellbeing's
   slope in intimacy between the levels the paired and the unpaired measurably keep, held while they look ahead)
   plus what pooling both houses' holdings does to one's share (`holdings_worth`, at marginal worths). Both must
   gain; the courting threshold (0.4 affinity) and the daily proposal chance are gone (the dearest mutual friend
   is asked). Divorce: the same worth below zero. Leaving home: the share of goods and coin taken against the
   per-head share kept, less the rent of a home on offer at coin's worth. Splits and joins now move goods as well
   as coin (`kin::move_goods`).
4. **Time at the margin** (`plan::best_two`, `npu::chose`): futures record the rate of the best option passed over
   at each choice; `expect.slot` is its time-weighted mean, the opportunity cost of a slot.
5. **Exposure / rest and comfort at 0**: diagnosis below. Changes made: the worth of a point now includes the body's
   hazard (`demography::hazard_slope`) times the worth of being alive against dead (`npu::life_worth`: utility as
   they fare against -1 on every part, discounted by patience and survival); a measured continuation below zero
   counts as zero (free disposal: a point more cannot leave them worse off after the horizon); and the planner's
   weekly shortlist ranks each want's practices by what they give of that want (lying together, mostly intimacy,
   had pushed the night's sleep off the Rest list).
6. **Forager return rates** (`codex::bands::forage_rates`, `forage_kcal_an_hour`, `KCAL_A_DAY`): every known
   gathering recipe of a wild food is given the labour that makes a household's pace, with its tools, at its best
   season, win the kilocalories per hour foragers are recorded winning for that kind of food. Sources: Kelly 2013
   (The Lifeways of Hunter-Gatherers, 2nd ed., table 3-3, compiled from Simms 1987, O'Connell & Hawkes 1981,
   Hawkes, Hill & O'Connell 1982, Hurtado & Hill 1990 and others): roots and tubers 1,000-6,000 kcal/h (1,500
   taken), seeds and grains 100-1,700 (600), fruits and nuts 600-4,700 (1,500), honey and sap 1,000-3,300 (2,000);
   fungi, absent from the compilations, as greens (500). Need: 2,250 kcal a day (Hadza total energy expenditure
   1,900-2,600, Pontzer et al. 2012; Kelly 2013 ch. 4), so a sustenance point is 2,250/90 = 25 kcal and a raw
   handful (7.5 points) 190 kcal. Caveats: the ranges are as I recall Kelly's table, and the middle values were
   chosen by me, not computed; they should be checked against the table before being relied on. Beast and fish
   are not set (not eaten as gathered). Untuned since. Effect: seeds and fungi got slower than the generator had
   them, roots faster; off-season multipliers (codex seasons, e.g. [2.85, 0.15, 0.11, 0.11]) leave most of the
   year near nothing, so bands must store.
7. **Reference land** (`codex::reference::land`, used by `health --town reference`): the reference codex with a raw
   tull practice, hand-laid seasons (tull 1.4/0.6, osk 1.8/0.2), the forager ways (`bands::wild`) and the same
   data-set rates (tull as roots, osk as seeds). `reference()` itself is unchanged for the old tests.
8. **Reduced gate proposal** for step work: `run health 280 120 <1 4 5 7> --lucks 1` plus `--town reference` seed
   2, three processes at a time: about 2 minutes wall in release (16-32 s a run). Verdict per run as the full gate.
   The full gate (600 people, seeds 1,4,5,7,8,9,10,12,14-34, 6 lucks, reference, bare towns; fresh seeds 38+ last)
   stays for the final check.

### Gate (reduced, release, 120 people, 10 years, 1 luck): does not pass
| run | fed y1 | fed y3+ | hunger | exposure | pop end (of ~120) | born | carry |
|---|---|---|---|---|---|---|---|
| seed 1 | 0.27 | 0.30 | 22 | 18 | 72 | 0 | 190 |
| seed 4 | 0.04 | 0.33 | 22 | 19 | 69 | 0 | 343 |
| seed 5 | 0.50 | 0.49 | 5 | 26 | 49 | 1 | 106 |
| seed 7 | 0.31 | 0.22 | 10 | 4 | 17 | 1 | 377 |
| reference | 0.61 | 0.29 | 14 | 2 | 95 | 16 | 105 |
Worse than 9923fe3 (fed y3+ 0.83/0.60/0.63/0.63/0.13). Cost 16-32 s a run (was 20 s).

### Diagnosis
1. **Food is cheap in utility against everything else.** With the quadratic want term and comfort one of eight
   parts (sustenance one of six terms within it), keeping fed is worth ~0.04 utility a day at most; a sustenance
   point lasts under a day, so it is worth 1e-3, while points of slow-falling wants (health 2/day, safety 4,
   standing 6) last weeks and are worth 2e-3..1e-2. Per slot, eating raw food (net of the food's stored worth)
   scores below company, standing, a wash, or making goods whose chains end in health. Example (seed 1, day 20):
   wechohod is worth 0.7-1.9 a unit as soap-stuff (loa: a wash gives 3 health, health falls 2 a day) against 0.017
   eaten at sustenance 0; people starve beside full larders, or gather and stockpile (a couple held 570 units)
   while their health is at 1.
2. **The sim's body makes hunger mild.** Unfed, health only stops being mended (falls 2 a day: 20+ days from 85 to
   40, i.e. over a real year); the death hazard rises at most x1.5 for hunger and x1.3 for cold. So the futures
   correctly measure little harm from going hungry or cold, and the NPU follows. The new survival term is right
   but small because the hazard is small. Real starvation kills in about two months (4-5 sim days). These are
   world facts outside the decision code; the coordinator should decide whether the biology is to be set from
   data as the return rates were.
3. **Rest worth was 0.** The measured continuation of a rest point was negative (probed people slept less and did
   other things), which clamped the point's worth to 0; rest sat at 0 and people tended at night. Now floored at
   zero; rest is valued at its flow but still loses to the slow wants.
4. **Births ~0 in generated towns.** Few founding women are 17-44, married and without a child under 3.25; and
   marriage rarely happens: pooling holdings is zero-sum, so one side loses, while married couples measurably keep
   almost no more intimacy than singles (2.6 vs 1.9) because the partner is seldom free at home in the evening
   (they are gathering or making), so a partner's measured worth is about nothing. The reference town (more
   adults in prime ages) had 16 births.
5. **Seasons.** With rates set at the best season, the generated seasonal multipliers leave three seasons near
   nothing; carrying capacity at founding is 105-377 for 120 people.
6. Tried and reverted: an isoelastic want term (eta 1.26) instead of the quadratic: worse (seed 1 y3+ 0.24 vs
   0.63, seed 4 0.14 vs 0.29 at 5 years) - see section 10.

### What I would decide next (for the coordinator, not done)
- Whether the body's facts (hunger's harm to health and hazard, cold's) are set from physiology data.
- Whether the within-comfort weights should be drawn around data on how people trade food against other goods,
  rather than a flat Dirichlet.
- A partner's company in the evening as an agreement (household time), not the chance of both being idle.

### Tests after Step A continued (release, `--test-threads=3`): 215 passed, 92 failed
Full list: `npu/stepA3_failed.txt` (log `npu/stepA3_tests.txt`). No test was changed or deleted. A crash I had
introduced (the want-name list in `codex::gen::effects::phrase` lacked intimacy, so 23 tests panicked, among them
`a_save_carries_on_as_the_town_would_have`) is fixed; the save/load test passes again. Against the Step A list
(9923fe3) one test now passes (`parties_split_and_merge`) and 17 newly fail, for these reasons:
- `marriage_forms_households`: it looks for a pair whose `marriage_gain` is positive both ways; marriage is now
  worth only the measured intimacy a partner brings plus pooling (zero-sum), which is near nothing (diagnosis 4),
  so no pair is found. Encodes the old courtship worth.
- `a_eugenic_statute_shifts_a_trait_over_generations`, `a_decent_town_holds_its_own_over_decades`: no or few
  births (diagnosis 4) and the town shrinks (800 -> 334 in the decent town); these are gate failures, not
  mechanics.
- `testkit::tests::the_tiny_codex_holds_what_it_says`: asserts every want has a known practice; the tiny test
  codex has none for the new Intimacy want. Fixture lacks a practice, the test is sound.
- `life::sense::tests::how_others_fare...`: "how others fare" now reads the 8-part wellbeing (Empathy excluded
  from `own`), so the value it compares moved (-0.375 vs 0.23).
- The ten `enforce::tests::*` and `corruption_moves_with_pay_oversight_and_disposition`: the old enforcement,
  reporting and detection rules in `decide.rs` (not yet ported) still read prefs as independent 0..1 draws
  (`0.5 + prefs[Wealth]`, `prefs[Fairness]`, `prefs[Security]`...). Those names are now aliases of the eight part
  weights, which sum to 1 (about 0.125 each), so watchmen's and clerks' propensities fall below their bars and
  detection, fines and convictions vanish. Fixed by porting the law family (Step B), not by touching the tests.
- `the_banished_stay_in_the_world_and_never_set_foot_in_the_town`: the banished person ends up housed in the town
  within five days. Not confirmed; most likely courtship (now the dearest mutual friend every day, no threshold) or
  a household join takes them into a housed household, since neither checks banishment.

## 14. Step A, third round: the body from physiology, comfort weights from data, measured survival

### 1. The body (`demography::body`, new; replaces `HUNGER` 0.5, `EXPOSURE` 0.3 and the fed-dependent mending)
The body's slow processes run on the year's clock, like ageing: a world day stands for 365.25/28 = 13 real days
(the same reading conception already used), while wants fall by the lived day.
- **Energy and wasting.** Each morning the body compares what was absorbed (sustenance eaten, less what still
  sits in the day's level) with what it needed (the plain rate hunger returned at). A day of full need missed costs
  `13 x need per kg (by age) / 7,000` of body mass: 7,000 kcal a kg of mixed tissue (Hall 2008, *Int J Obesity*
  32: S41); need per kg by age 82 (0-2 y), 76 (5), 62 (10), 50 (15), 40 (adult) kcal a day (FAO/WHO/UNU 2004,
  *Human energy requirements*). An adult fully unfed loses about 7% a world day.
- **Death from wasting.** Hazard ratio by wasting, log-linear between the bands of weight-for-height z (a band is
  about a tenth of median weight): 1.52 (z -1..-2), 3.4 (-2..-3), 11.6 (below -3) against z above -1 (Olofin et
  al. 2013, *PLoS ONE* 8: e64636, pooled cohorts of under-fives; applied at all ages for want of adult cohorts on
  one scale). A body that has lost 40% cannot live (BMI about 12-13 against about 21: Henry 1990, *Eur J Clin Nutr*
  44: 329; Collins 1995, *Nature Medicine* 1: 810; hunger strikers dying after 45-75 days, Leiter & Marliss 1982,
  *JAMA* 248: 2306). So an adult fully unfed dies in about 5-6 world days (65-75 real), a child in about 3.
- **Stunting.** While growing, wasting slows growth in proportion to how far the body is from the limit, against
  WHO median heights (2006 standards, 2007 reference); what is not grown is not made up. Height-for-age z is the
  shortfall over the 4% coefficient of variation of height; hazard ratios 1.23, 2.28, 5.48 for z -1..-2, -2..-3,
  below -3 under five years (Olofin et al. 2013).
- **Making up.** A body with a deficit is hungrier, up to twice plain need (therapeutic refeeding of 150-220 kcal
  per kg a day against about 100: WHO 1999, *Management of severe malnutrition*), until the deficit is made good.
- **Mending.** Sleep mends health in proportion to how nourished the body is (what wasting has left of it), not to
  whether today's meals were eaten. Health still falls at the codex's own rate; hunger's harm now comes through
  wasting.
- **Cold.** Hazard ratio `1 + coldness x excess`, coldness the season's `-harshness` (0..1; the codex scale has no
  units, and -1 is read as a severe winter). Housed: excess winter mortality from 0.28 in poor housing to 0.10 in
  sound (Healy 2003, *J Epidemiol Community Health* 57: 784; Portugal against Finland and Germany), by the home's
  quality. Without shelter: the homeless' all-cause SMR less one (7.9 men, 11.9 women; Aldridge et al. 2018,
  *Lancet* 391: 241), an upper bound, as it holds every cause and season. Wet is not modelled: the world has no rain.
  Fire, clothing and furnishings (the Comfort want) act on wellbeing, not on the hazard: I found no data to place
  them on it.
- **Causes.** A death is put down to hunger, cold or illness where that ratio more than doubled the hazard (more
  likely than not the cause), the largest; otherwise old age or fever as before.
- **Mothers.** A pregnancy costs 280 kcal a day (mean of 85, 285, 475 by trimester) and milk 505 kcal a day at full
  feeding (FAO/WHO/UNU 2004), falling from six months to nothing at weaning at 29 months (Sellen 2001, *J Nutr* 131:
  2707). Both raise her hunger and, unmet, waste her. She does not ovulate while carrying, while feeding by the
  breast alone (the first six months: Kennedy, Rivera & McNeilly 1989, *Contraception* 39: 477, the Bellagio
  consensus), or while her last energy balance was negative (Ellison 2003, *Am J Hum Biol* 15: 342; Valeggia &
  Ellison 2004, *J Biosoc Sci* 36: 573; 2009, *Am J Hum Biol* 21: 559). Konner & Worthman 1980 (*Science* 207: 788)
  tie !Kung spacing to nursing frequency; here nursing acts through its energy cost, which is the mechanism
  Valeggia & Ellison found decisive among the Toba. Spacing therefore lengthens when food is short.
- Caveats: the sim's children need as many sustenance points as adults (want falls are not scaled by age), so a
  child's wasting per point missed uses its own per-kg need but its points are an adult's; milk adds to the mother
  while the infant also eats from the larder (a double count of up to 22 points a day for her). Values given from
  memory of the sources and not re-read this round: the per-kg needs, the Olofin ratios, Healy's two extremes,
  Sellen's mean, the pregnancy costs.

### 2. Comfort's weights from data (`types::Within`, `COMFORT_MEANS`, `COMFORT_SPREAD`)
Read as Cobb-Douglas shares of a poor household's full day (earnings and hours): food two thirds of spending (56-78%
among the extremely poor in 13 countries: Banerjee & Duflo 2007, *J Econ Perspect* 21(1): 141; a search confirmed
only that about a third goes to other things), health about 5%, fuel, light and clothing about 10%, housing about
5% of about eight hours' earnings, and sleep about 6.4 hours (5.7-7.1 among Hadza, San and Tsimane: Yetish et al.
2015, *Current Biology* 25: 2862). In hours: food 5.2, rest 6.4, health 0.4, warmth 0.8, roof 0.4. **The data pin
down ratios only**, and only among these five: safety has no expenditure or time share, so it keeps the flat mean
(1/6) and the five share the remaining 5/6 in their ratios: food 0.328, rest 0.404, health 0.025, warmth 0.051,
roof 0.025, safety 0.167. The eight-hour working day, the non-food splits and the health share are my recollection
and assumption, not checked this round. Spread: a Dirichlet of concentration 18, which gives the food share the
SD of about 0.11 seen between poor households (Deaton 1997, *The Analysis of Household Surveys*; recalled, not
re-read). The want curve is concave, not Cobb-Douglas, so the reading is approximate. Leisure's weights are still a
flat Dirichlet (no data used).

### 3. The continuation floor removed, and why rest's continuation was negative
The floor (`cont.max(0.0)`) is gone. Cause: what a point leaves was measured at one instant, the horizon's last
slot. Rest (and other wants restored in blocks) swings with the day's round, and a probed person often slept at a
different hour, so at that instant the probe was as often caught before its night's sleep as the control was
after it: a phase difference, not a lasting effect. The carry is now the mean difference over the horizon's last
day, hourly. Measured rest persistence went from -0.02..-0.08 to +0.03..+0.07 (seed 1, first 16 days).

### 4. Life's worth, and survival, measured
- `life_worth`: the futures' measured utility a day (`ExpectState::fare`, mean of `Wellbeing::total` over the
  control's days) against death's, discounted by patience and survival. Death's anchor and others' Empathy: see
  section 10.
- **Survival is now measured, not derived from the hazard's slope.** `hazard_slope` is deleted. Each probe also
  sums the probed person's daily hazard over the horizon in both futures; the difference per point is the deaths a
  point averts (`ExpectState::survive`), by state and by band of wasting (the Olofin bands), and a point's flow
  is its part slopes plus that times life's worth. The **body's reserve** is carried as a state alongside the
  wants (probed by giving back or taking away reserve; `reserve`, `from_reserve`), so that what a meal does to the
  body after the horizon enters the continuation. Probes go to the most wasted member of each probed house, so the
  bands are seen while there are wasting bodies to see.

### 5-8.
5. Birth spacing from lactation and energy balance: above (section 14.1, mothers).
6. **Forager return rates not verified.** The network here does not reach the sources (collections.lib.utah.edu and
   gurven.anth.ucsb.edu fail to resolve; they would have to be allowed in the session's network settings). What a
   search showed: Kelly's table is Table 3-4 (p. 54, "Postencounter return rates of various food resources") of the
   2nd edition, not 3-3 as section 13 says. Two outside data points sit below the values used: Mikea ovy tubers
   656 net kcal/h (vs 1,500 used for roots), Ache palm starch 850-1,200 kcal/h (Hawkes et al. 2010 reply to Gurven
   & Hill). **All five return rates (roots 1,500, seeds 600, fruit 1,500, sap 2,000, fungi 500) are unverified.**
   Left as they were (not tuned).
7. **Partner time**: each person keeps a belief, by hour, of whether their partner is home and free when they are
   home themselves (`Mind::partner_home`, Laplace's rule over the last `window` sightings). A Partner practice at
   home is valued at that belief when the partner is not there yet (and at certainty when they are); done without
   the partner, it gives nothing. So each chooses to be home in the evening when the expected time together is
   worth it to them. No household agreement.
8. **Banishment**: marrying no longer moves a banished spouse into a home they are barred from (the other moves,
   or, both barred, they live apart). Courtship itself was already lawful; `leaving_home` and guests go through
   `housing::seek`, which already checks banishment.

### Reduced gate (release, 120 people, 10 years, 1 luck)
After items 1 and 2 (body and comfort weights; valuation unchanged), g5:
| run | fed y1 | fed y3+ | hunger | exposure | pop end | born |
|---|---|---|---|---|---|---|
| seed 1 | 0.51 | 0.93 | 71 | 2 | 38 | 7 |
| seed 4 | 0.14 | 0.50 | 120 | 0 | 2 | 1 |
| seed 5 | 0.38 | 0.88 | 57 | 16 | 26 | 0 |
| seed 7 | 0.24 | 0.00 | 118 | 0 | 0 | 0 |
| reference | 0.73 | 0.89 | 101 | 6 | 24 | 21 |

After items 3-8, g6b (the final code; g6, before the reckoning fix below, was much the same: seed 1 fed y3+ 0.97,
pop 30; seed 4 0.53, 6; seed 5 0.68, 28; seed 7 0.44, 0; reference 0.71, 20):
| run | fed y1 | fed y3+ | hunger | exposure | pop end | born |
|---|---|---|---|---|---|---|
| seed 1 | 0.52 | 0.98 | 68 | 0 | 47 | 12 |
| seed 4 | 0.03 | 0.69 | 121 | 0 | 1 | 0 |
| seed 5 | 0.61 | 0.68 | 46 | 18 | 30 | 4 |
| seed 7 | 0.37 | 0.49 | 112 | 0 | 3 | 1 |
| reference | 0.60 | 0.72 | 103 | 6 | 27 | 27 |

Every run fails on deaths and population. Cost per run 3-37 s (the shrunken towns run faster; not comparable). A
look costs about the same as before (180-320 ms at 120 people): the extra hourly samples of the probed are small.

**Reckoning fix (after g6).** The first version of the body's reckoning brought everyone's wants up to date each
morning and read what was absorbed as "eaten less the rise in the level". That broke two things: the engine's rule
that nobody is brought up to date by others (`only_those_whose_time_has_come_are_woken`), and test harnesses that
keep wants up by setting the level (the body saw no eating and wasted them: `deaths_by_age_in_a_decade`), and it
was slow (11.6 us a person-day against the 2 us `demography_is_cheap` allows). Now the body counts what it drew
that the stomach could not meet (`Body::unmet`, written as wants are brought up to date in the ordinary way, read
without writing), and a new appetite is taken up at the person's next bringing up to date. g5 (items 1-2) ran with
the first version.

### Diagnosis
1. **Hunger now kills on a realistic schedule and the towns start hungry.** Founding towns are fed 0.07-0.65 in the
   first year; at about 7% of body mass a world day unfed, the first year kills 40-95% (seed 1: 73 of 120, almost
   all in year 1). Before, hunger's harm was mild and the same underfeeding cost little.
2. **People still do not value food as their survival requires, because survival in the wasting bands is not
   measured in time.** In the first two weeks only the well-fed band has probes of sustenance; the averted deaths
   a point there are about 5e-6, worth about 2.5e-4 at a life's worth of about 50, against 3-4e-3 for a point of
   diversion at 0. Wasting bodies are rare at a look, wasting is fast, and the dying are gone before their band
   is measured; the per-band estimates for bands 1-3 stayed at nothing or were measured from a handful of probes.
   Food's measured worth at sustenance 0 stays about 1-2e-3 while people waste.
3. **After the die-off the survivors are well fed** (seed 1: fed 0.94-0.99 in years 2-10, the best yet; reference
   0.81-0.89 in years 5-7), so the valuation works where people are not wasting; what fails is getting through the
   first months, and the reference's lean year 9 (a run of short seasons).
4. **Births stay low** (0-18) with towns this small and mothers often short.
5. What I would decide next (not done): condition the measured values on the household's food state (larder days
   against need, a real-terms state as the brief allows), so that a house with nothing put by values a meal by
   what its own futures show, not the town's average; and start the probes before founding (warm-up looks on the
   founded town already exist; they see only the well-fed band, because the town has not yet gone hungry).

### Tests after this round (release, `--test-threads=3`): 212 passed, 95 failed
Full list `npu/stepA5_failed.txt` (log `npu/stepA5_tests.txt`); none changed or deleted. Against section 13's list:
now passing `the_banished_stay_in_the_world_and_never_set_foot_in_the_town` (item 8). Newly failing, four, all
from the body now making hunger deadly on its own schedule where a harness feeds by setting levels:
- `demography_is_cheap` (median 11 us a person-day against 2 us; mean 0.44 us): the harness's decent town keeps
  wants at 72 each morning, less than a day's need (90-100 points), so its people waste and the town of 2,000
  shrinks to a few hundred; on the small late days the fixed cost per day is spread over few people. The cost per
  person-day overall (0.44 us) is within the bar.
- `deaths_by_age_in_a_decade`: the same harness; the under-40s (children waste twice as fast per point missed)
  now die faster than the 40-59s (1.68 vs 1.44 % a year), against the asserted rise with age.
- `research_costs_little_per_person_day`: the town shrinks to 18 people, so the cost per person-day rises.
- `a_bank_lends_then_a_loss_brings_a_run`: nobody puts coin by in the synthetic town's first 21 days (the bank is
  shut); not traced further, most likely the same shrinking under the synthetic harness's feeding.
These encode the old body, in which a level kept below a day's need did no lasting harm. The save/load and engine
tests pass (`a_save_carries_on_as_the_town_would_have`, `only_those_whose_time_has_come_are_woken`).

## 15. Step A, round 4: a real year, deep want, a founding that is fed

### 15.1 The year: 364 days
`DAYS_PER_YEAR = 364`: 52 weeks of 7, four seasons of 91 where a codex has four. Chosen over 365 because the week
and the year then keep step: weekly things (rest days, weekly transfers on weekday 0, the weekly pull of
upbringing) and yearly ones (`Period::Year` on `day % 364 == 0`, assessments, the yearly price rise) fall on the
same weekday every year, and seasons divide the year evenly (2 x 182, 4 x 91). Nothing in the sim needs 365: there
is no astronomy or leap day, and the missing day (0.3%) is far below the uncertainty of every rate it touches.

**Converted by meaning** (each was a per-year, per-season or 28-day quantity):
| where | was | now | reading |
|---|---|---|---|
| `types::DAYS_PER_YEAR` | 28 | 364 | ageing, birthdays, gestation 0.75 y = 273 d, weaning, stunting, all `*_YEARS` follow |
| `body::real_days()` (the 13x reading) | 365.25/28 | deleted | a day's deficit is a day's deficit; `waste_a_day` = need per kg / 7000 kcal |
| `family::conception_chance` | 1-(0.8)^(13/29.5) a day | 1-(0.8)^(1/29.5) | fecundability per cycle, a day's share; `YEAR_DAYS` deleted |
| `death` BACKGROUND / INFANT / SENESCENCE_AT_60 | 0.00012 / 0.0012 / 0.003 a day | 0.00336 / 0.0336 / 0.084 a year over 364 | the yearly hazards they were written for (8.4%/yr at 60) |
| `death` banished share | a "month's living" = 28 days | `DAYS_PER_YEAR/12` = 30 days | a month |
| codex seasons (`gen::culture`) | 2-5 seasons over 28 days, min 4, steps of 1 | over 364, min 52 (a seventh), steps of 13 (a 28th) | same draws, same shapes |
| reference / testkit seasons | 14 + 14 | 182 + 182 | half a year each; testkit "second season" jump 14 -> 182 days |
| codex hazard chance a day (`gen::hazards`) | 0.008-0.05 | the same / 13 (rounded to 1e-6, was 1e-4) | "between them a town's hazards strike most years"; testkit greyrot 0.02 -> 0.0015 |
| codex `/ 28.0` year means (`planner` x5, `goods` x2, `validate` x2, `worldgen::plan`) | 28 | `DAYS_PER_YEAR` | season-weighted year means; `kept_season`/`kept_store` profiles over 364 days; house upkeep a day |
| `planner::tile_stock` | 2 (6) x 28 days of draw | 2 (6) x 364 | "two years' working" |
| `upbringing` HOME/PEER/SCHOOL/TABLE pulls | 0.012 / 0.006 / 0.008 / 0.01 a week | 0.048 / 0.024 / 0.032 / 0.04 a year over 52 weeks | the same drift over a childhood |
| `migration::ARRIVALS_PER_HUNDRED` | 0.04 a day | 1.12 a year over 364 | arrivals a year per hundred |
| `law::validate` jail / term limits | 280 / 2800 days | 10 / 100 years in days | the bounds' meaning; messages say "a year is 364 days" |
| `law::manual` | "a year is 28 days", day_of_year 1-28, council example term 56 | 364, 1-364, 728 | text and the two-year example |
| comments | "years are short" (`housing::value`), "a season for the impatient" (`in_coins`) | fixed | |

Already written in years or days and left as they are: everything through `DAYS_PER_YEAR` (in_coins horizon half a
year to two, labour `ahead`, housing horizon 1-6 years, rents and upkeep a year, RESERVE_YEARS, ACT_DAYS, HELD_DAYS,
PRIOR_DAYS, Council term a quarter = 91 days, the yearly price rise, land sales window 4 years), and the
day-named constants (PATIENCE_DAYS, DOCKET_DAYS, HORIZON 56, COVER_DAYS, TERM_WEEKS, REMAND_DAYS, wellbeing's
SMOOTH a week and BASELINE about a month, want falls a day). The forecast horizon and the discount are in real days
already: `Foresight::horizon_days` 3, `cadence_days` 2, and `delta = patience^(1/364)`, patience being the weight on
a year ahead.

**Could not place with certainty** (left as they were; each needs a decision):
- `ILLNESS_RATE` 0.004 a day: kept a day's chance (about 1.5 bouts a year in the prime), reading sickness as running by
  the day. If it was meant as a yearly rate it should fall 13x.
- Codex season profiles (recipe multipliers, harshness, going): per-day multipliers, unchanged, but drawn for a
  28-day year. With seasons 13x longer a lean season now lasts 91-182 days: see 15.3, the main finding.
- `codex::bands::forage_rates` calibrates Kelly's in-season return rates at each recipe's *peak* season; with
  profiles as steep as 0.11-0.14 off-peak, mean returns are a third of Kelly's.
- Codex `upkeep` is a share a year, so rents and upkeep a day fall 13x against build costs that are real hours (260-520
  for a house). Probably right (real rents are 5-15% of value a year), but every housing calibration moves.
- Day constants that may have meant "a year" when written: `manage` loss_days >= 28 and founded > 28 before closing,
  `book::price_trial`'s 28-day cycle, `gov::select` rejected 28 days, `unrest` noted 28 days, `health` new-firm 28 days.
  Read as days.
- Statute JSON in tests (term_days 28/56/84/112/168, reapportion 280): test data, untouched.

**Cost.** 120 people: 91 s a year while the town holds its people (quick profile; 49 s for a year in which half die).
600 people: 101 s for 91 days, about 400 s a year, so a 10-year 600-person run is now about an hour (was 15-20 s for
280 days). The cost per day is unchanged; there are 13x as many days.

**Reduced gate** (`npu/gate.sh <prefix> <binary> [days]`): seeds 1, 4, 5, 7 and the reference town (seed 2), 120
people, 3 years (1,092 days), one luck, three processes: 2.5-3 min when towns die off, about 8 min if all hold their
people. Year 1 is founding; y3 is the first "y3+" year. The full 10-year gate is for the end; at 600 people x 156 runs
it is about 150 CPU-hours and needs fewer seeds or cheaper foresight.

### 15.2 Gate after item 1 (`npu/r4a_*`), 120 people, 3 years
| run | fed y1 | y2 | y3 | hunger deaths (3 y) | pop end (of ~120) | born |
|---|---|---|---|---|---|---|
| seed 1 | 0.476 | 0.630 | 0.791 | 78 | 29 | 3 |
| seed 4 | 0.277 | 0.443 | 0.482 | 98 | 14 | 0 |
| seed 5 | 0.495 | 0.559 | 0.489 | 23 | 62 | 3 |
| seed 7 | 0.150 | 0.405 | 0.482 | 109 | 2 | 0 |
| ref | 0.701 | 0.505 | 0.171 | 86 | 35 | 7 |

### 15.3 Item 3 first: why bands lose most people in year 1
Checked land, season of founding, stores, knowledge and choices, seed by seed.

**Stores at founding: none.** `worldgen::bands` gave households nothing, while towns get `planner::kept_store` (what
a town that has lived by its seasons has put by on that day). A band is not arriving; it has lived there for years.
Fixed: each household now holds, of the food it mostly lives by (`bands::living`: the known gathering with the most
points an hour at the rate a kept store allows all year, `kept_season`), the `kept_store` for the founding day of
the year, sized to its people's need at that rate, and the tools that way of gathering takes (the bare-hands rate is
half). On seed 1 this takes fed in the first two weeks from about 0.5 to 0.95 (larders 82 days of the town's
drain); on seed 5 the main food is barely seasonal, so the store is a day.

**Land and season: the binding limit on seeds 1, 4 and 7.** The best tooled return of any known wild food in each
season, and the hours an adult must gather to feed themselves and 0.8 of a dependant (180 points a day), before
walking:
| seed | best points an hour by season | hours an adult a day |
|---|---|---|
| 1 | 34, 4.5, 16, 64 | 5.3, **40**, 11, 2.8 |
| 4 | 69, 13, 66, 13 | 2.6, **14**, 2.7, **14** |
| 5 | 90, 62 | 2.0, 2.9 |
| 7 | 20, 91, 28, 16 | 9.1, 2.0, 6.3, **11** |
On seed 1, seasons 1-2 (182 days) offer at best 4.5-16 points an hour, and the foods abundant in the good seasons
mostly rot at 3% a night (munmor, wechohod); the one that keeps (hidoan, 0%) yields 14 an hour at its peak, so a
half-year store for 120 people would take about 27 hours a day of every adult in season 0. No choice feeds this
band through the lean half-year at this density. With the stores, seed 1's larders held 40-50 days of the drain
through day 110 and were gone by day 180; fed fell from 0.95 to 0.55 by day 141. The land was laid at SLACK = 3
times the *mean* year's capacity, while Birdsell and Hayden's point (quoted in `bands`) is that foragers are held
down by the lean stretches; and the profiles were drawn for 7-day lean seasons. This is the world, not the
decisions. Before the year was lengthened the same lean stretch was 14 days that the 13x body read as 182.

**Choices: the binding limit on seed 5.** Two seasons, 2-3 hours a day enough all year. Yet fed at day 13 was
0.17, and after the first week people ate on average 1.006x the plain drain (101.5 points a person a day, all as
"a handful of raw vigult") while larders held 10-40 days of the town's drain; fed stayed 0.3-0.6 and the mean
sustenance level 20-35. The deficit of the first weeks is never made up: the body's refeeding appetite raises the
draw toward 2x, and the planner eats only 1x. That is the eating decision (how many handfuls, against other uses
of the slots), with ample food and time.

### 15.4 Item 2: deep want weighs beyond its share
Comfort was a weighted mean of six terms on the want curve `lvl`; empty food cost a third of comfort, comfort is
about an eighth of wellbeing, so a starving person lost about 4% of the range of wellbeing and rest could offset it.

**Evidence** (search results; the paper hosts pubmed, istat.it, ncbi did not resolve from here, so no full text was
read):
- Frongillo, Nguyen, Smith & Coleman-Jensen 2017 (J. Nutr. 147:680; Gallup World Poll 2014, 138 countries, FIES
  scale): food insecurity is associated with lower life evaluation and daily experience beyond other living
  conditions, and *more strongly than any other explanatory variable* including income; within every income class.
- Rosell (ICAS VII 2016, Gallup World Poll): food insecurity lowers 0-10 life evaluation by as much as a 3.3x
  (10^0.52) difference in income.
- FROM MEMORY: the within-country gradient of life evaluation is about 0.3-0.4 ladder points per natural log of
  income (Deaton 2008; Stevenson & Wolfers 2008). So Rosell's 3.3x is about 0.4-0.5 points, 4-5% of the range,
  for the average food-insecure respondent (most of them mild or moderate, over a year).
- Swami et al. 2022 (PLOS ONE, experience sampling, 64 adults, 9,142 reports): hunger goes with lower pleasure and
  more anger and irritability; the press release puts hunger at 37/34/38% of the variance in irritability, anger
  and pleasure (paper not opened).
- FROM MEMORY, for applying it beyond food: sleep quality is among the strongest correlates of daily affect in
  day-reconstruction studies (Kahneman et al. 2004); people without shelter report far lower life satisfaction
  (Biswas-Diener & Diener 2006). Health and safety are combined the same way without separate evidence.

**What was tried** (one year, 120 people, with the founding stores; fed y1 / hunger deaths / people at year end):
| form | seed 1 | seed 4 | seed 7 |
|---|---|---|---|
| linear mean (old) | 0.438 / 84 / 27 | 0.334 / 93 / 23 | 0.119 / 105 / 6 |
| power mean of shortfalls, p = 2 | 0.391 / 93 / 21 | | |
| p = 3 | 0.307 / 91 / 22 | | |
| p = 4 | 0.254 / 94 / 15 | 0.191 / 113 / 5 | 0.139 / 79 / 7 |
| **additive deep term, q = 4 (chosen)** | 0.415 / 78 / 34 | 0.342 / 114 / 2 | 0.075 / 105 / 5 |
A power mean (CES over shortfalls) makes the deepest shortfall dominate, but it also silences the others: with rest
at 0, a point of food at level 53 measured worth 0 on day 1 (seed 7), and people fed monotonically worse as p rose.

**Chosen** (`wellbeing::comfort_part_with`, `DEEP_POWER = 4`): comfort = 1 - 2 sum_k [w_k s_k + (1 - w_k) s_k^4],
s_k the shortfall of need k on `lvl` (0 met, 1 wholly unmet), w_k the person's data-drawn share. A need nearly met
costs about its share, as before; a need wholly unmet takes comfort to -1 whatever the others and whatever its
share; each need's marginal worth is its own (no cross-suppression); comfort is no longer clamped at -1, so two
needs wholly unmet go below it. Strength: moderate hunger (level 30) costs about 5% of the range of wellbeing,
severe (level 10) about 7%, empty 12.5% (linear: 2%, 3%, 4%), matching the 4-5% Gallup figure for the average
food-insecure respondent with severe want above it. q = 3 or 5 would fit the evidence about as well; the evidence
fixes the size, not the exact curve. Applied to all six comfort terms (food, rest, health, warmth, roof, safety).

### 15.5 Gate after items 2 + 3 (`npu/r4d_*`), 120 people, 3 years
| run | fed y1 | y2 | y3 | hunger deaths (3 y) | pop end | born | vs 15.2 |
|---|---|---|---|---|---|---|---|
| seed 1 | 0.415 | 0.485 | 0.261 | 91 | 15 | 0 | worse |
| seed 4 | 0.342 | - | - | 116 | 0 | 0 | worse (all dead in y2) |
| seed 5 | 0.605 | 0.676 | 0.521 | 28 | 60 | 1 | better y1-y2 |
| seed 7 | 0.075 | 0.119 | 0.194 | 105 | 4 | 0 | worse y1 |
| ref | 0.780 | 0.725 | 0.669 | 75 | 48 | 7 | better |
Step A does not pass: no run is at 90% fed, hunger deaths are tens of percent a year. Mean wellbeing is now about
-0.9 (comfort below -1 for the starving).

**Diagnosis.** (1) On seeds 1, 4 and 7 the land in its lean seasons cannot feed the founding band by any choice: a
lean stretch of 91-182 days in which the best wild food returns 4-16 points an hour, foods that rot at 3% a night,
and land laid for the mean year. The cure belongs to the world, not the decisions: lay the land (or the founding
numbers) by the leanest stretch with what keeps, as the foragers' record says, and/or calibrate the forage returns
on in-season means rather than peaks, and/or redraw the season profiles for a real year. (2) Where the land is
generous (seed 5) people eat only the plain drain with larders full, so the early deficit is never made up: the
eating decision does not answer the body's refeeding appetite. (3) The reference town improved (0.67 in y3 against
0.17) with the deep-want term and its stores. Not patched further, as asked.

### 15.6 Tests after this round (release, `--test-threads=3`): 209 passed, 98 failed
Full list `npu/stepA6_failed.txt` (also `npu/stepA_current_failed.txt`; log `npu/stepA6_tests.txt`); none changed
or deleted. Against 14's list: now passing `a_bank_lends_then_a_loss_brings_a_run` and
`research_costs_little_per_person_day` (bodies waste 13x slower, so the harness towns keep their people). Newly
failing, five:
- `testkit::tests::the_calendar_is_the_cultures`: asserts the 28-day calendar (day 20 in the second season, day 30 =
  year 1 day 2). Encodes the old year length.
- `a_dominant_landlord_finds_out_what_it_can_charge`: rents a day are a yearly return over 364 days, now about 1% of a
  day's wage, with two-thirds of dwellings empty; a landlord holding 90% does not come to charge more (0.40 vs 0.41).
  From the yearly rent and upkeep conversion (15.1, "could not place").
- `private_provision_falls_short_as_the_town_free_rides`: works' upkeep a day fell 13x, so they are worth 15.6x their
  upkeep and 11 subscribers pay all of it. Same cause.
- `a_stipend_its_levy_cannot_pay_for_is_reckoned_at_what_will_be_paid`: with a million coins minted, 43% of a 100-a-day
  stipend is still expected unpaid. A treasury reckoning over a span in years (`RESERVE_YEARS x DAYS_PER_YEAR` or
  similar) now 13x longer; not traced.
- `parties_split_and_merge`: the Little League merges into the Broad League, not the Great League (both of its mind).
  Not traced; most likely the year's slower ageing, upbringing and hazards moving the run.

### 15.7 Line counts (98a888a -> this round)
wellbeing 403 -> 419 (deep-want form and its evidence), bands 201 -> 240 (founding stores), body 210 -> 203, death
305 -> 306, family 462 -> 460; decide 876, npu 720, plan 656 unchanged. 20 files, +129 -74 (most of it the sweep).

---------------------------------------------------------------------------------------------------------------

## 16. Step A, round 5: land for the leanest stretch, the seasonal round known, appetite from the body, the pleasure of eating

**Verdict: Step A does not pass.** No generated seed reaches 90% fed in any year. Hunger deaths are now low on
seeds 5 and 7, a few a year. The reference town reached 0.93 and then 0.95 in years 2 and 3 before the eating
pleasure was added, and fell back to 0.76 after. Diagnosis in 16.6. Not patched past that point, as asked.

### 16.1 Item 1: the land feeds bands through the leanest stretch (worldgen and codex)
- **Ways of getting food** (`codex::bands::Way`): a gather recipe, then up to two steps of handwork, the second
  only if its output keeps better, then the best known way of eating it. Each way has a rate in points an hour,
  `points x per / (a/m + b)`, by season. A way's in-season rate is its availability-weighted mean, not its peak.
- **Season strength by food kind** (`codex::gen::goods::food_season`):
  - roots and tubers vary little: 0.05-0.2 (Marlowe & Berbesque 2009, tubers as the fallback food);
  - game: 0.1-0.35;
  - fish: 0.15-0.5;
  - grain, fruit and sap vary strongly: 0.7-1.1;
  - leaves and fungi: 0.5-0.9.
  These are relative ranges read from Kelly's and Binford's accounts of how strongly forager food supply varies by
  season. Non-food resources keep their old ranges.
- **Game and fish** are added to generated codices where missing: game on open ground, else on stands, else on
  soil. Rates are calibrated as in-season averages:
  - game: 830 kcal/h (Ache long-run hunting, Hill et al. 1987);
  - fish: 1,000 kcal/h (Meriam shellfishing about 1,500; Ache fishing over 2,000; Smith/Bird).
  The diet's animal share then comes out of the round's choices, not a fixed figure.
- **Forager keeping:** "a roast of X" for flesh and fish, and a preserved form (dried or smoked, Testart 1982) of
  the fastest-rotting founding food. These are generated alien content.
- **The round** (`codex::bands::round`), per head:
  - Each day uses the best way's fresh rate.
  - Short days draw on store. Spare hours put food by, choosing by `rate x (1 - perish)^days ahead`.
  - The least store is reckoned backward around the year.
  - `least_hours` bisects the hours per head.
  - A codex is accepted only if `least_hours / WORKING_SHARE <= FORAGING_HOURS`: 4 hours a day per adult (Kelly
    table 1-1; Marlowe 2010; Lee 1979), with 0.65 of a band working (Lee 1968/1979). Generation retries otherwise.
- **The land is sized by Liebig's minimum** (`worldgen::bands::tiles_a_head`): the maximum, over resources and
  seasons, of the round's mean daily draw per head over the resource's sustainable yield.
- **Founding:**
  - stores are the round's store on the founding day;
  - tools and kit are those of the ways used;
  - each adult's mastery comes from years of practice.
- **Moving camp is not modelled; future work.**
- **The reference codex was not extended.** It is the hand-built town codex, and its bands are fed fresh at 2.78
  h per worker, so no game, fish or keeping were added to it.
- Least hours per worker (`run forage`), before -> after the season and kind changes: s1 6.50 -> 2.33, s4 5.72 ->
  2.67, s5 2.23 -> 2.76, s7 4.07 -> 2.34, ref 2.78. Every gate seed now has a weakly seasonal root, so the round
  needs no store. Generated worlds changed entirely, because the codex RNG stream changed.

**Gate after item 1 (`npu/r5a_*`, 120 people, 3 years, 1 luck), fed y1/y2/y3 (hunger deaths):**

| run | fed y1/y2/y3 | hunger deaths |
|---|---|---|
| ref | .638/.584/.872 | 97/5/0 |
| s1 | .366/.532/.443 | 29/1/3 |
| s4 | .736/.667/.628 | 23/6/2 |
| s5 | .697/.853/.772 | 14/4/5 |
| s7 | .860/.910/.898 | 4/1/0 |

### 16.2 Item 2: the seasonal round known, and stores valued by it
- **Beliefs about each food's availability by day of year** (`Belief::season`): per recipe and per season, a
  (mean, days) pair.
  - The prior is the codex season at a year's worth of experience: the remembered experience of past years.
  - Updates come from realised output (`produce::home`), like any belief.
- **The ladder** (`npu::Ladder`) values what a household holds. Each unit held goes to the day of the year ahead
  it saves most on:
  - On the day itself, the unit is worth its use, `v`.
  - On a later day `t`, it is worth `min(v f^t, cheapest(t) keep^t)`. Here `cheapest(t)` is the least cost of
    winning one by then, at the believed season multiplier, kept from whenever it is won: `cheapest(t) =
    min(cheapest(t-1)/keep, cost(t) d^t)`.
  - The `Lean` requirement adds the units the house cannot win in time. It comes from the round run on the
    house's own beliefs, with its own present adults' hours, and those units are valued at `v f^ahead`.
  - The units are sorted best first, read a week per step, and discounted by patience (`delta`).
  - There is no fixed number of days to store.
- **Hours in `cost(t)`.** Three variants were tested, all with hyperphagia overflow (seed 7, year 1 fed):

  | hours priced at | units decay while held (`keep^t`) | fed |
  |---|---|---|
  | a free slot's leisure | yes | 0.38 |
  | a free slot's leisure | no | 0.36 |
  | `slot_worth` (the futures' measured value of an hour) | yes | 0.75 |
  | `slot_worth` | no | 0.85 |

  A free slot prices a later day's hours as though they were unlimited, so stores looked worth little and people
  under-gathered. The committed form prices hours at `slot_worth` and keeps the decay. Dropping the decay fed
  more, but only because it overvalues perishables.

### 16.3 Item 3: appetite follows the body
- `life::room` is the body's deficit in points.
- Sustenance eaten past fullness goes to the body (`body::add_reserve`) and is counted as eaten.
- `want_worth` values the part beyond fullness at `npu::reserve_worth`, the reserve's measured worth from the
  continuation solve.
- The refeeding appetite (faster hunger, up to 2x, WHO 1999) stays.
- Levels stay within 0..100, so the testkit's invariant holds. A first design that raised the sustenance ceiling
  broke that invariant (a test) and was dropped.

**Gate after items 2 and 3 (`npu/r5g_*`, the committed valuation, before the eating pleasure):**

| run | fed y1/y2/y3 | hunger deaths | pop end |
|---|---|---|---|
| ref | .671/.929/.954 | 96/3/0 | 34 |
| s1 | .495/.494/.443 | 16/4/3 | 86 |
| s4 | .644/.597/.617 | 25/3/1 | 60 |
| s5 | .813/.813/.896 | 14/8/0 | 87 |
| s7 | .751/.748/.766 | 8/2/6 | 102 |

Two earlier forms, kept for the record:
- r5b (sustenance ceiling, no decay): ref .752/.813/.956, s1 .439/.518/.521, s4 .721/.717/.575,
  s5 .794/.850/.883, s7 .879/.858/.868.
- r5f (free-slot hours): ref .494/.848/.903, s1 .100/.070/.096, s4 .464/.499/.463, s5 .667/.729/.693,
  s7 .384/.415/.435.

**Seed 7, one year (`calib 7 120 370 30 --show round`, r5g). Hours spent gathering per adult per day in each
season, and stores entering the next season:**

| season (days) | gathering h/adult/day | larder entering the next season |
|---|---|---|
| dwisknukith (0-78, the cold) | 6.29 | 15.0 days' need |
| todeskukith (78-156) | 3.48 | 51.4 |
| todukith (156-247) | 5.51 | 11.1 |
| dulithukith (247-364, leanest for the root, x0.90) | 6.18 | 8.9 (entering the cold again) |

The round needs 2.34 h per worker, and the land is hardly drawn down (0.94 or more left). People gather two to
three times what the round needs, and hold one to eight weeks' food.

On the reference town, gathering runs 7.5-12 h per adult per day at 36 points an hour. The food land (brenloam)
is exhausted by day 300, so the frost starves in year 1: larder 40 days' need entering the frost, 0.8 entering
the long light.

### 16.4 The pleasure of eating (the user's addition)
- **Where it sits: the leisure part.** It is a pleasure, not a need met. Comfort's terms are needs whose shortfall
  hurts, and eating past need relieves no need.
  - Each person's share of leisure that is eating's pleasure is `Within::relish`. Its mean is 0.2, one term
    beside the four others: the day reconstruction method ranks eating with socialising and relaxing among the
    day's most enjoyed activities (Kahneman et al. 2004), and no measure puts it above or below them.
  - Its spread across people follows the Adult Eating Behaviour Questionnaire's Enjoyment of Food scale: mean
    4.00, SD 0.74 on a 1-5 scale, a CV of about a quarter (Hunot et al. 2016).
- **A helping's pleasure** (`life::relish`):
  - it is counted in customary servings, times the person's taste for the way of eating (favoured food);
  - the k-th serving of the same food today pleases 1/k as much, integrated over the helping, so pleasure falls
    within a meal as well as across the day. This is sensory-specific satiety: offered four fillings rather than
    one, people ate a third more (Rolls et al. 1981). 1/k is the plainest falling form, not a fitted curve.
  - Cooked food's greater pleasure (Wobber, Hare & Wrangham 2008) is already in the codex's yields for hot and
    dressed meals. It is not added again here.
- **The day's term** is `2 sat(servings relished) - 1`, the same bend as learning's.
- **The decision:** the planner adds `npu::relish_worth`, a day of leisure weighed by preferences, to every eating
  option. So people with a relish for food eat past fullness when food is at hand and its cost (the ladder)
  allows.
- **Weight above normal:**
  - Food eaten past fullness, beyond the body's deficit, is laid on as mass at 7,000 kcal/kg (`Body::wasted < 0`).
  - The hazard of excess weight, relative to BMI 22.5-25 among never-smokers, is 1.07 at BMI 25-27.5, 1.20 at
    27.5-30, 1.45 at 30-35 and 1.94 at 35-40 (Global BMI Mortality Collaboration 2016). It is log-linear between
    band middles, with BMI 21 as well fed.
  - The futures measure a fifth body band, above BMI 25, so the reserve's worth there is measured. It may now be
    negative, and is no longer floored at 0.
  - The refeeding appetite applies only to a deficit.

**Gate with the eating pleasure (`npu/r5h_*`), against r5g:**

| run | fed y1/y2/y3 | hunger deaths | pop end | vs r5g |
|---|---|---|---|---|
| ref | .719/.761/.764 | 67/10/10 | 46 | y1 better, y2-y3 worse |
| s1 | .557/.609/.508 | 16/7/4 | 83 | better |
| s4 | .607/.546/.564 | 25/5/4 | 53 | worse |
| s5 | .830/.870/.867 | 14/3/0 | 91 | better y1-y2 |
| s7 | .841/.769/.781 | 2/5/6 | 101 | better |

Bodies, two years (`npu/r5i_calib*`, the BODIES lines):
- **Seed 7:** 1-3% wasted (a tenth of mass or more lost) throughout. 20-25% are above BMI 25, and the mean mass
  is 25% above well fed by day 728. People overeat in plenty, as the user anticipated, but for foragers this is
  more than the record shows: Hadza BMI is about 20.
- **Reference:** feast and famine. 23% are above BMI 25 entering the frost, and 65% are wasted at the year's end
  as the land runs out.

### 16.5 Cost
Reduced gate, 120 people, 3 years, seconds per run, from the quick profile, 3 in parallel:

| run | ref | s1 | s4 | s5 | s7 |
|---|---|---|---|---|---|
| r5a | 71 | 210 | 145 | 243 | 254 |
| r5g | 299 | 587 | 277 | 713 | 434 |
| r5h | 193 | 336 | 166 | 507 | 391 |

r5g ran beside a test build, so its times are inflated. The year-long ladders, rebuilt each morning for each
person and good, add about 1.5x over r5a. A 120-person band costs about 0.2-0.5 s a simulated year per person.

**Proposed full gate (3 years, same thresholds):** 120 people, 12 generated seeds (1, 4, 5, 7, 8, 9, 10, 12, 14,
15, 16, 17) at 2 lucks, the reference at 2 lucks, and bare shut and broke on seeds 1, 4 and 7. That is 32 runs at
about 350 s each, 3 in parallel, about 65 minutes. At 600 people, as before, each run is about five times longer,
over 5 hours in all, which is not affordable per round. Held-out 35-37 stay held out; 38+ are for the final check.

### 16.6 Diagnosis: why Step A still fails
1. **Seed 7 has no supply problem left.** The land is barely touched, larders hold weeks of food, and bodies are
   97% well. On seed 7 (r5i, year 1, `--show unfed`), 16% of people are unfed a day:
   - 98% have food in the larder;
   - 55% ate three or more times that day;
   - 66% have quickened hunger, from sickness or the refeeding appetite.

   The eating decision does not keep pace with a quickened draw. The remaining hard rules in `life/plan.rs` and
   `life/menu.rs` bind: snack thresholds 45/20, a 2-hour spacing, a repetition cap of 6, the shortlist redrawn
   only below 35, and famished at 25. These are the next things to port; they are not decisions by NPU yet.
2. **The reference town runs out of land.** People eat by wasteful ways: raw handfuls at 6.5-6.8 points a unit
   against 28-85 for the cooked form. Draws are then several times what the land's sizing assumed, and its food
   land is stripped in year 1. The eating choice needs the same port. The land sizing is right for the best way;
   the people do not use it.
3. **Over-gathering.** People gather 2-5x the round's hours on generated seeds. Part of this is the ladder valuing
   stores above their measured use. It is costly in time, not in food.
4. **Overeating** (16.4) is real but large for foragers. Its brake is the measured worth of the reserve above BMI
   25, which the futures see only through the slow hazard ratios, plus the falling pleasure. There is no other
   brake, deliberately.

### 16.7 Lines (67f4694 -> this round)
- codex/bands 255 -> 534 (ways, the round, test);
- gen/goods 793 -> 869;
- gen/mod 591 -> 593;
- gen/practices 578 -> 584;
- worldgen/bands 242 -> 278;
- npu 720 -> 895 (beliefs by season, ladders, lean, worths, relish);
- produce 233 -> 241;
- life/mod 889 -> 934;
- tend 170 -> 177;
- wellbeing 419 -> 433;
- body 203 -> 210;
- types 1580 -> 1598;
- run.rs 1948 -> 2013 (diagnostics);
- plan 656 -> 657;
- decide 876 unchanged.

All told: 15 files, +835 -96.
Decision code grew this round. The growth is world-building (codex and worldgen) and valuation (npu). No hard
rule was removed this round.

### 16.8 Tests after this round (release, `--test-threads=3`): 213 passed, 95 failed
The full list is in `npu/stepA7_failed.txt`, also copied to `npu/stepA_current_failed.txt`. The log is
`npu/stepA7_tests.txt`. No test was changed or deleted.

The new test, `codex::bands::tests::a_generated_world_feeds_its_bands_through_the_year`, passes. It checks that
for generated seeds 1-8 the round is fed within ordinary hours.

Against 15.6, four tests now pass:
- `a_dominant_landlord_finds_out_what_it_can_charge`;
- `private_provision_falls_short_as_the_town_free_rides`;
- `a_council_drafts_and_the_cost_is_small`;
- `a_drafters_bill_serves_them_by_forecast`.

The first two moved with the changed bands and land. I did not trace why the drafting tests now pass.

One test newly fails:
- `people_in_one_street_have_different_days_and_each_a_routine` (tests/life.rs:62). It expects at least 8
  practices over 4 days from each of two neighbours. One neighbour now has 6. Most likely the days are now taken
  up by meals and gathering, with eating's pleasure added and more gathering. I have not traced it. It encodes a
  variety of day that eating by NPU now does not produce in this town.

## 17. Step A, round 6: eating by worth, then every old rule deleted in one sweep

Commits on the worktree branch: 02df413 (eating, body, gathering, stores), then the sweep commit, then 7ae2aaa (the night from sleep need and chronotype; ages from facts).

### 17.1 What the sweep deleted
- decide.rs: 876 → 346 lines, about 200 of them the old unit tests, unchanged.
  - Deleted: `cushion`, `legacy_worth`, `gift`, `scruple`, `venture_surplus`, `tool_bid`, `CROP_SHARE`, `roof_work`, `grants_leave`, `parting_price`, `MIN_GRIEVANCE`, every weight constant, and `would_break`'s conscience/fear weights.
  - Kept as measured facts:
    - `daily_scale`: the person's measured average income;
    - `opinion` / `circle` / `heard` / `blend` / `perceived_approval` / `perceived_flout`: hearsay counted, not weighed by hand;
    - `regard`: the person's own Family and Community prefs times affinity. OWN_VIEW, WORKMATE and KIN_AWAY are gone.
  - Inert stubs, kept so callers and old tests compile; nobody acts on them:
    - `would_break` and the report/enforce/convict/frame/bribe/challenge/strike functions: false;
    - `sanction_cost`: the fine;
    - `venture_value` / `would_venture`, `lending_value`, `coalition_worth`, `grievance`, `monetary_stance`: 0 or none;
    - `Protest::goes`: false;
    - `dearness`: 1, kept only so the old tests build.
- Systems made inert until their step brings them back:
  - firms: no daily management, input buying, exports, till, enterprise weekly or bank weekly;
  - markets and trade morning;
  - banks: lenders cleared;
  - forced loans only;
  - quitting after unpaid days;
  - immigration;
  - housing market, rent setting, eviction and paid building. Only households sleeping rough raise a dwelling, valued on NPU. Mending is valued on NPU.
  - enforcement: detect, units, searches, discover, resolve, sit, checkpoints, charges;
  - gov: select, procedure, review, politics day and night;
  - public monetary and subscribe;
  - research except private holdings;
  - children's lessons;
  - theft;
  - kin coin gifts.
- Rebuilt on NPU this round:
  - eating, cooking and stocking, already NPU in earlier rounds and now without thresholds;
  - asking kin for food: `best_gift` valued by worth to the asker;
  - who minds the children: the member whose time is worth least, from `npu::slot_worth`;
  - the night: rise = the light's hour + the person's chronotype; bed = rise − sleep need for their age;
  - raising and mending a roof: the roof's flow worth, summed over members by their own weights and discount, against the hours;
  - the household's home on offer: every dwelling considered;
  - coins in demography: worth ÷ measured marginal value of coin.
  - Courtship, marriage and leaving a household were already NPU, from round 2.
- Dead code: 115 items, 2,341 lines, found by the compiler.
- Diff 02df413..sweep: 38 files, +312/−3,927. All of src went from 63,375 to 59,787 lines; f02a392 had 60,818.

### 17.2 Item 1: eating by worth
- Deleted:
  - the snack thresholds at 45 and 20, the 2-hour gap, the cap of 6 repeats;
  - the shortlist redraw below 35;
  - "famished" at 25;
  - `LEAST_HELPING`;
  - the sustenance block in the menu;
  - the POCKET constants.
- In every slot, eating (`errands::bite`) competes with the slot's other uses at `npu::slot_worth`.
- Cooking competes as a practice valued at its yields (hunger relief, health and relish) minus the inputs' measured per-use worth.
- **Why the reference town ate raw:** the gathered good's per-use worth is set by its best use. A raw handful at 6.5 versus cooked at 28–85 looks like a loss, but the cooked forms use about 4× the units (e.g. zhivul from zhi: out 0.675 against inputs 0.943). By measured worth, cooking that good *loses* value. So raw eating is the valuation's answer, not a bug. The real problem is that the per-use ladder makes raw units nearly free (see 17.5).

### 17.3 Item 2: appetite and activity energy
- `RESTRAINT = 0.031` per unit of fat above normal: appetite and the pleasure of eating fall as fat rises. It is symmetric with the catch-up appetite. Sources: Roberts et al. 1990 and 1994 overfeeding studies; Cabanac 1971 (alliesthesia).
- Relish is multiplied by `body.drive()`.
- Energy is spent per activity at FAO/WHO/UNU 2004 PAR values: sleep 1.0, ease 1.5, handwork 2.1, trade 2.5, walk 3.2, field 4.1.
- `PAL_MEASURED = 2.0`, after Pontzer et al. 2012, Hadza: used only as a check, not as a target.
- **Result: forager BMI does not land at 20–22.**
  - Seed 4 at day 260: 79% have BMI over 25 in plenty.
  - Seed 1: wasting.
- Restraint at 0.031 is too weak against relish when food is plentiful and nearly free (17.5).

### 17.4 Items 3–4: over-gathering, and feast then famine
- Seed 1 (420-day calib):
  - gathering 9–14.6 h a day per adult;
  - larders at 100 to about 900 days' need;
  - they eat 69–84 of 100;
  - fed about 0.2–0.5;
  - land 0.89–0.99, so it is not depleted;
  - 77 dead by day 420.
- Seed 4: feast, then fat, then spoilage of 94 a day, then famine.
- **Cause.** Stores are valued against the futures' expected (hungry) level on every future day, with a flat discount down the ladder: the 5,021st unit is still worth 4.78e-3. So:
  - a gathering stint is worth 3.85e-2 a slot, while a doze is worth 1.5e-3;
  - people gather all waking hours;
  - they ration eating, because each unit "belongs" to a future hungry day the futures themselves produced.
  - This is a self-confirming rationing equilibrium: the futures run the same policy, so they are hungry, so stores look precious.
  - Leisure is worth very little a slot, so nothing competes with gathering.
- **Fix needed, not made this round** ("don't patch past that point"): value the n-th unit of a store by the day it would be eaten. Units beyond what the household can eat before it spoils, and beyond the leanest stretch, should take their worth from that day's expected level, discounted by `delta^days`, not from the hungry average. Also break the fixed point: the futures should value stores by the counterfactual probe (a unit more, a unit less) rather than by the average level.
- Feast then famine (item 4) is the same mechanism in the other direction. When the futures are fed, stores lose worth and relish wins. Belief-based store valuation does not hold up across the season, because the ladder is not dated.

### 17.5 Gates (reduced: 120 people, 1,092 days, 1 luck)

| run | r5h y1 / y3 / hunger / pop | r6a (item 1) y1 / y3 / hunger / pop | r6e (all + sweep) y1 / y2 / y3 / hunger / pop |
|---|---|---|---|
| ref (seed 2) | .719 / .764 / 87 / 46 | .787 / .638 / 68 / 60 | .750 / .807 / .721 / 42 / 76 |
| s1 | .557 / .508 / 27 / 83 | .277 / .401 / 79 / 27 | .500 / .559 / .360 / 86 / 26 |
| s4 | .607 / .564 / 34 / 53 | .661 / .639 / 62 / 53 | .668 / .546 / .584 / 99 / 11 |
| s5 | .830 / .867 / 17 / 91 | .676 / .792 / 61 / 50 | .753 / .830 / .827 / 46 / 67 |
| s7 | .841 / .781 / 13 / 101 | .635 / .735 / 34 / 81 | .849 / .911 / .917 / 7 / 110 |

- The gate fails. Only s7 clears 90% fed in years 2–3.
- Against r5h:
  - better on ref hunger and population, and on s7;
  - worse on s1 and s4, where population collapses to 26 and 11.
- Births in generated towns are near 0 and were already near 0 before the sweep.
- The full gate was not run, as instructed.
- Cost per 120-person 3-year run: 220–550 s. r5h took 166–507 s.

### 17.6 Numbers left in decision code
Full list with line numbers: `npu/numbers_r6.txt`. Classes:
- **Facts:**
  - `ALONE_AGE` 12: the custom age at which a child goes about alone;
  - `SMALL_CHILD_AGE` 6;
  - `SLEEP_NEED` table (Hirshkowitz et al. 2015);
  - `CHRONOTYPE_SD` 1 h (Roenneberg et al. 2007);
  - PAR values;
  - `RESTRAINT`;
  - `FECUNDABILITY` 0.2;
  - `HANDS_RAISE` 0.5: the share of builder-hours raised by own hands before moving in;
  - shelter physics 0.4+0.6c and crowding/4;
  - rest quality 0.6, 0.85, 0.5, 1.2;
  - Simpson's rule 4/6;
  - `KIT_HELD` 0.5;
  - the activity-quality curves in acts.rs (company and amenity: 0.35, 0.65, 0.9, 1.3, 0.55+0.9q). These make experienced utility, not decisions, but they are hand-set.
- **Durations of an act:** SHOP 2, ASK 2, Seek 3–4, Idle 4, Patrol 4, Protest 8 (inert), `CHUNK` 20, `GIG_SLOTS` 32, `MIN_STINT`.
- **Bounds and guards:** `take(8/16/32)`, `Few` 6, `PER_WANT` 2, menu `+4` capacity, `CREW` 6, wards 6, recent 8, the 4·year Lean guard, depth < 4, every 1e-k.
- **Memory decays:** custom ×0.9, habit +0.15 to a cap of 1.5, custom cap 3, recent 3 days. These are habit formation, hand-set.
- **Cadence:** weekly menu redraw (7).
- **Foresight settings:** futures, horizon, cadence, probe share and size, window, warmup, stint slots.
- **Still hand-set rules, not yet gone (honest list):**
  - `seek.rs` `would_host` (66–73), whole: `GUEST_BOTHER`, `UNDER_ANOTHERS_ROOF`, weariness 1+days/14, a 0.02 day-wage margin, board = burden × 1.3 with a floor of 0.1 day-wage, and lodgers refused past 2 per 4 beds. This is the hosting rule. The sweep missed it, and it should become an NPU choice in the housing step.
  - `errands.rs:445/463/495`: theft catch 0.6, take 0.3, fear 8+12·share. Unreachable now that theft is inert.
  - `acts.rs:49/60/97`: act values for law (wage×8, price×4, day-wage×0.1). These are the size of acts the law sees, not decisions.
  - `acts.rs:213`: −6 safety for sleeping rough.
  - `plan.rs:385–416`: voting and protest hours, inert.
  - `works.rs:376/415`: subdivision needs 3 parcels; occupancy clamp 0.2.
  - `errands.rs:607`: affinity > 0.1 to visit a carer.
  - (`life/mod.rs` `WANT_FALL` is the test fixture's codex rates. Generated worlds use `Codex::want_fall`, so it is a world fact, not a decision.)

### 17.7 Build, save/load, API and tests
- Native build: passes.
- Wasm build: passes.
- Server tests: 7 of 10 pass. The 3 failures are the "mayor", "republic" and "assembly" founding constitutions. Each abolishes "Sovereign", and a band world has no offices, so there is nothing to abolish. Band founding has caused this since 9923fe3; the sweep did not.
- Save/load: the sweep broke `a_save_carries_on_as_the_town_would_have`.
  - Cause: `acts::finish` read `life.index.facts` (a serde-skipped cache) to choose the PAR for sleep. Right after a load the cache is empty, so sleep was counted as ease.
  - Fixed in a86eaa6: `finish` calls `index::ensure` first.
  - Now passing: `town` tests 3/3, and `npu::tests::looks_ahead_alike_and_carries_on_after_a_save`.
- Full suite: 134 failing tests (`npu/stepA_current_failed.txt`). Round 5 had 95.
  - 41 are new. 40 test systems that are now inert; they are grouped by the step that brings each back in `npu/stepA8_new_failures_by_step.txt`.
  - The other new one, `decide::tests::a_day_of_coin_is_everything_that_comes_in`, encodes the old `daily_scale`.
  - 2 old failures now pass.

## 18. Step A, round 7: stores dated by use, food that adds up, births, the missed numbers

Commits: c402985 (items 1–4) and c002135 (death label), on a86eaa6.

### 18.1 Item 1: stores valued by when each unit is eaten (npu/mod.rs `valuations`)
- **The loop.** The ladder priced a store unit for day t at the cost of winning it again on day t, and it charged those hours at `slot_worth`. But `slot_worth` is the futures' measure of what an hour of work wins, and work's worth is the store's worth. So the store was worth what it cost to win, and winning was worth what the store was worth, with nothing to settle it.
  - Seed 1, person 3, day 30: an hour charged at 4.6e-2, against 3.7e-3 for an hour of their own leisure.
- **Fix:** later days' hours are charged at what they give the person in themselves, their leisure (`free_slot`).
  - Inputs are charged the same way down the chain (`later`): each input costs the lesser of its worth held now and what winning it again later takes. Without this, fuel was hoarded in place of food: 192 waigun, about 500 days' worth, in a starving household.
  - The lean stretch, when a day's hours cannot win the day's need, keeps its own term at the use's worth, discounted to that day.
- **Steps of one day's use, not a week's.** With cheap re-winning, a week's mean hid today's value: at zero food held, the first unit read 0.015 against 0.26.
- **Food past fullness:** `want_worth` now counts it only as far as `life::room` allows, which is also what the act delivers. Before, a person at sustenance 99 rated a raw handful at 0.506 a slot.
- **The probes:** the worth of a point remains the probe-measured flow plus continuation. No goods probes were added (see 18.6).
- **Re-measured, 240-day calibrations:**

| run | gathering h/adult/day | larder, days' need | ate (of 100) | spoiled | over BMI 25 | hunger deaths |
|---|---|---|---|---|---|---|
| s1 r6e (420 d) | 9–14.6 | 35–108 | 82–84 | 72–84 | 4–6% | 77 |
| s1 r7a (item 1, hours only) | 5.4 / 5.1 | 7.6 / 1.9 | 58 / 63 | 3 / 10 | 0% | 59 |
| s1 r7b (+ daily steps, input chains) | 5.3 / 4.9 | 0.9 / 2.4 | 47 / 45 | 4 / 4 | 7–10% | 79 |
| s1 r7f (all four items) | 4.2 / 3.9 | 4.2 / 7.9 | 56 / 44 | 4 / 8 | 40–47% | 32 |
| s4 r6e (day 260) | 7–10 | — | 34 | 94 | 79% | — |
| s4 r7b | 5.3 / 6.2 | 5.5 / 1.4 | 58 / 39 | 4 / 5 | 8–37% | 23 |
| s4 r7f | 5.8 / 6.3 | 16.2 / 7.2 | 51 / 41 | 16 / 11 | 18–33% | 30 |

- Over-gathering in hours is gone: 3–6 h, against 8–14.6. Eating did not follow (18.5).

### 18.2 Item 2: food that adds up (codex/bands.rs `digest`, run before `forage_rates`)
- **The generator set eating yields per practice type, as fixed fractions of a meal:**
  - pot 0.85;
  - raw handful 0.2;
  - roast 0.5;
  - ration 0.8;
  - loaf and bowl 1.
- **Recipes moved units with no energy accounting.** Cooking gave 4.25× per unit. In the reference town, 6 osk (39 points raw) baked into 15 loaves of 34 (510 points), and tull stewed into 2.6× its boiled food. On seed 1, preserving more than doubled the food.
- **Now:**
  - Raw food = cooked ÷ the measured gain.
  - Starchy roots gain 0.97/0.50. About 3% of freshly cooked potato starch escapes the small intestine (Englyst & Cummings 1987). Raw potato starch is resistant (type 2), about half of it in measured varieties.
  - Seeds and grains gain 1, since their A-type starch is digested raw too, if slowly. Fruit, sap and fungi gain 1, as nothing measured shows a gain.
  - Protein: raw egg 51% against cooked 91% (Evenepoel et al. 1998). No generated raw-flesh practice exists, so this is unused and has no constant.
  - Anything made from food holds the food that went in, shared over its outputs.
  - Meals keep their size; a meal takes as many units as hold it.
- **Effects:**
  - Seed 1 rudor: raw 7.5 → 16.5 a unit, boiled stays 32.
  - Seed 1 chaholtome: 30 → 12.1 a unit.
  - Reference: oskloaf → 2.6 a unit, stew → 12.9.
- **Feasibility.** The generated seeds barely move (least hours a worker: s4 2.67 → 2.77, s7 2.34 → 2.51). The reference land loses bread's free calories: 2.78 → **4.44** h a worker, against an ordinary 4.
  - Bands are now founded, and their lean stretch believed, at `band_hours`: the larger of the ordinary hours and the land's least hours. Without that, an infeasible round asked for a founding store of about 5,000 days' need.
- **Scope:** applied in `generate()` and `reference::land()`, to what the foragers know. Town-era foods the bands don't know keep the generator's old yields until their step.

### 18.3 Item 3: births
`calib --show births`, seed 5, days 30–240, a day's mean over the 30 days before each reading:

| | women 17–44 | with partner | "in balance" | carrying or nursing | ovulating | lain |
|---|---|---|---|---|---|---|
| r7e (old test) | 18–23 | 13–19 | 1.3–12.2 | 1–3.5 | 1.3–11.2 | 8–9.5 |

- **The binding link:** ovulation required intake ≥ plain need. Under restraint a woman carrying fat eats below plain need, so she failed it, while a third of bodies were overweight. Courtship, couples, lying together, fecundability (0.2 a cycle) and wasting were not binding.
- **Fix:** ovulation by energy availability. Luteinising-hormone pulsatility is unaffected down to 30 kcal/kg lean mass a day and disrupted below it, against 45 in balance ([Loucks & Thuma 2003](https://pubmed.ncbi.nlm.nih.gov/12519869/)). It is read here as intake over the body's plain need ≥ 30/45, an approximation that ignores the split of activity energy.
- **Result:**
  - Ovulating: 5–11 a day.
  - Births in 240 days: s1 9, s4 9, ref 11.
  - Gate births over 3 years: 14 / 15 / 12 / 5 / 5, against 2 / 4 / 4 / 1 / 1 in r7d.

### 18.4 Item 4: numbers the sweep missed
- **Hosting** (housing/seek.rs): `would_host` is now the host head's NPU.
  - Each person under the roof counts by the head's regard (`decide::regard`) times their own roof flow (`life::roof_slope` weighed by their preferences). That covers the guests' roof against none and the crowding of the host's own household.
  - Positive: taken in for nothing.
  - Negative: board = −net ÷ the head's measured marginal value of coin (`npu::mv`).
  - Coin worthless to the head, or net exactly zero: not taken.
  - Roofless households ask their kin's and friends' households (`seek_host`) and take the best positive offer. Guests are re-weighed each morning (`guests_morning`).
  - Deleted: `GUEST_BOTHER`, the use of `UNDER_ANOTHERS_ROOF`, weariness 1+days/14, the 0.02 day-wage margin, board ×1.3 with a 0.1 day-wage floor, and 2 lodgers per 4 beds.
- **Habit (`Mind::habit`):** written, never read. Deleted.
- **Custom (`Mind::custom`):** ×0.9 a day, +0.5 a rite, capped at 3, and its +0.15 continuity term. Deleted. Rites still count in the meaning part through `felt.rites`.
- **Recent (`Mind::recent`):** kept for today only. It is only read to count today's meals.
- **Company curves:** deleted (household 0.35/0.9+0.1n/1.3; friends 0.35 and 0.4+0.1n; crowd 0.35+0.65n/6 and the crush). Company is now presence: those it is kept with are there (1) or not (0).
- **Amenity curve:** deleted ((0.55+0.9q)·√amenity clamped to 0.3–1.6). Rest at home is scaled by the place's amenity, a world effect. The home's own quality counts in the comfort part's roof.
- **Sleeping rough outdoors:** −6 safety and −0.5 health deleted. Exposure deaths come through the cold hazard, and the roof through comfort.
- **Weekly menu redraw:** removed. The shortlist is redrawn when what it was drawn from changes: the season, the practices the person knows and is of age for (`menu::drawn_from`), their home, or the household's kit stamp.
- **Death label:** a food-hazard death of a body carrying a surplus is "overweight", not "hunger". The overweight hazard is extrapolated past BMI 40. The same gate rerun (r7g) has identical dynamics and moves 13 of 418 hunger deaths.

### 18.5 Gates (reduced: 120 people, 1,092 days, 1 luck)
Each cell gives fed in years 1/2/3, then hunger deaths, end population and births.

| run | r6e | r7d (item 1 + energy accounting) | r7f (all four) | r7g (r7f + death label) |
|---|---|---|---|---|
| ref | .750/.807/.721, 42, 76, — | .590/.757/.655, 114, 6, 2 | .615/.802/.529, 128, 4, 14 | same, 128, 4, 14 |
| s1 | .500/.559/.360, 86, 26, 2 | .780/.738/.675, 82, 33, 4 | .767/.779/.768, 94, 33, 15 | same, 87 |
| s4 | .668/.546/.584, 99, 11, — | .718/.783/.770, 57, 57, 4 | .757/.842/.871, 57, 69, 12 | same, 54 |
| s5 | .753/.830/.827, 46, 67, — | .759/.839/.772, 65, 44, 1 | .764/.833/.782, 76, 44, 5 | same, 73 |
| s7 | .849/.911/.917, 7, 110, — | .746/.759/.746, 53, 62, 1 | .778/.770/.723, 76, 45, 5 | same, 76 |

- The gate fails. No seed clears 90% fed.
- Better than r6e: s1 and s4 (s4 from 11 to 69 survivors).
- Worse: ref, s5 and s7.
- Cost per run: 230–572 s, against 220–550 s in r6e.
- **Bisecting seed 7** (200-day calibrations, hunger deaths): r6e 0, r7a 0, r7b 1, r7d 14, r7f 14. The deaths came with the energy accounting (r7d), not with the store fix.

### 18.6 Diagnosis: why people with food go unfed
The unfed breakdown (`health --show unfed`, year 1) shows the unfed as shares:

| | share unfed | ate 3+ times | toiled 8 h+ | larder had food | sick | child |
|---|---|---|---|---|---|---|
| ref | 0.39 | 0.44 | 0.46 | 0.53 | 0.81 | 0.46 |
| s1 | 0.23 | 0.34 | 0.50 | 0.22 | 0.64 | 0.28 |

Samples (`why`) show three mechanisms:
1. **Goods valued at the futures' average level, not at the level the person will be at.**
   - A starving 14-year-old (seed 7, day 150, every want at 0) has a use-value of zero for every good. The futures show this person's household full, so each practice's session, valued at that expected level, is worth less than its time.
   - The household meanwhile holds 10,807 hivil.
   - The store fix removed the hungry-futures loop, and this is its mirror image: average levels mislead in both directions. The fix is the paired probe the brief describes: give a household a unit of the good and measure the difference. This round did not build that.
2. **The planner compares options by worth per slot and doesn't charge for delay.**
   - A starving adult (seed 4, day 40) takes a 16-slot gathering stint at 0.173 a slot over eating a handful at 0.070, because the stint feeds the household's day.
   - Eat-then-gather beats gather-then-eat, but per-slot rates can't see the order. The fix is to value a sequence, or charge an option for the time it delays the others.
3. **Eating raw is faster per slot.** A raw handful is 1 slot; a boiled pot is 3 slots plus fuel. With food cheap and time dear, people eat raw, which takes about 2× the units of food for roots. The choice is legitimate; it raises the gathering needed.

**The reference town** now needs 4.44 h a worker, without bread's free calories, and collapses (pop 4). People there eat 47–59 of a need of 90 while larders enter the frost holding 56–62 days' need and 66 points a person a day spoil. That is the same mechanisms 1 and 2.

**Obesity:** 18–47% of people are over BMI 25 on the generated seeds (79% on s4 in r6e). That is not the 20–22 of foragers. The room cap removed eating past fullness, so the surplus comes from elsewhere, and I haven't traced it.

### 18.7 Line counts and numbers
- Line counts, a86eaa6 → c002135:
  - decide 346 → 346;
  - npu 985 → 1002;
  - plan 669 → 668;
  - menu 178 → 184;
  - errands 645;
  - acts 434 → 425;
  - life/mod 940 → 939;
  - body 247 → 261;
  - housing 1805 → 1863 (hosting by NPU);
  - codex/bands 534 → 611 (energy accounting, a world fact);
  - all of src 59,789 → 59,976.
- The numbers file is refreshed: 88 lines across the decision modules, body.rs and bands.rs.

### 18.x Test status (round 7)
Full suite on c002135: 137 failing (round 6: 135). Fixed: a_founded_town_of_ordinary_means_stays_mostly_fed,
a_save_carries_on_as_the_town_would_have. New: guests_are_kept_as_long_as_the_hosts_will_have_them (old hosting
rule), people_sleep_at_night_and_night_workers_by_day, a_drafters_bill_serves_them_by_forecast, and
the_banished_stay_in_the_world_and_never_set_foot_in_the_town (a bug in the new seek_host, fixed in 4ae9805).
Net after the fix: 136. Save/load (a_save_carries_on..., npu looks_ahead_alike...) and engine determinism pass.
Wasm builds; server tests 7/10, the same 3 constitution failures as round 6 (no offices since band founding).
Details: npu/stepA9_new_failures.txt.

## 19. Round 8: paired goods probes, whole-day choice, overweight, sleep

**Goods probes.** A third fork `gpr` shares the control's luck. In it, each sampled household (probe_share)
gets probe_size x day_use of one sampled good at a random slot of day one. The value is the paired difference:
the members' discounted hourly utility, plus the terminal state valued by the end-of-horizon worths, plus the
hazard difference times life worth, plus the household's goods and coin differences valued at the end. It is
learned per (good, held band), where band = floor(log2(1 + held/day_use)). Reads pool across a good's bands by
empirical Bayes: m * tau2 / (tau2 + noise). The futures-average analytic value is the prior, and probes add to it.
Finding: the cells are pure noise (se ~ mean, |m| up to 4e4 a unit against priors of 0.01..5). The cause is the
world RNG, a single sequential stream: once the probed household's act differs, every later draw in the
fork shifts, so the pair is no longer paired. Empirical Bayes shrinks almost every cell to zero, so the prior
is used everywhere. Raw James-Stein per cell let false positives through and towns collapsed (r8b). The fix
is keyed randomness (a draw keyed by person, day and purpose), which changes every random call site.
The round-7 "test case" person (63, seed 7) was dead at the day examined. Alive (days 126-128), they tended hivil
day and night beside ~13,000 units because the house's lean store was 206,632,256 points (a round that never
settled under the 4*year cap). Lean stores now go only to houses that a feasible round carries through.

**Whole-day choice.** Each option is a Cand {value, slots, delay}. Score = value/slots minus the waiting it
imposes on other wants: the sum, over want classes, of the top delay charge among positive options, less the
option's own class. Delay = sum of point-flow losses (want decay x worth of a point, plus survival hazard x life
worth / horizon) per slot, plus value x slot_discount. That is Smith's weighted-shortest-processing-time rule,
taken from the same utility. Tried first: the semi-MDP V - rho*d. It starved sleep, because rest's worth did not
count its effect on later output (fed 0.65 against 0.79). Raw versus cooked (seed 1, day 40, person 9): boiled
rudor is worth 3.64e-3 a slot over 4 slots and raw rudor 3.37e-3 a slot over 2, so boiled ranks above raw.

**Overweight.** The cause is the energy accounting. Whole helpings were credited past fullness into the body's reserve
(18-21 points a person a day past fullness against 52-62 eaten), and the over-group already had negative balance, so
restraint worked. Fix: a portion ends at appetite (satiety cascade). Laid-on fell to 0.1. But the fat was the town's
only seasonal store, since larders stay small, and towns now starve in the lean season (bisect: portions are the main cause).

**Sleep.** Sleep was sized by need alone. A tired worker who went to bed early woke in the small hours. Now, if waking
would fall in the person's own night before their rising hour, they sleep until that hour (two-process model).
The test passes.

## 20. Round 9: keyed randomness, the probes tested and removed, the lean store, the scoring

**Keyed randomness (15a78d6).** Every draw outside worldgen is now keyed by who, the day or slot, and a purpose
name: `Rng::event(luck, slot, key("purpose"), &who)`, with `World::dice` / `World::with_dice` for call sites that
used the world stream. `Who` is implemented for every id type (id | type-name bits), pairs, triples, `Owner` and
`SeatRef`. Sites: engine phase/wake/slot, hazards (where, gate, catch, fatal, ruin, raid, derange), research hunch,
court (jury, hear), chain (notice, unseen, books, desk, reporter, act), bribe found-out, watch posts, firm ground
sampling, rents/build sampling, unrest battle, review jury, gov lot/volunteers/fill, law select/lottery/exam,
api possess, mortality (per person), conception, theft seen, births (keyed by mother). Worldgen stays on the
sequential stream, so generated towns are unchanged. Streams are not saved (tag is `serde(skip)`); every keyed
stream is rebuilt from (luck, slot, purpose, who), so save/load is unaffected.

**Pairing verified directly.** `forecast::pair_trace` (`run pair`) traces every draw in two forks that differ only
by 2 units of one good in one house, stream by stream. Seeds 1 and 4, day 30, 4 days: 0 streams drew apart -
for the house given, for other houses, and others - on every day. State divergence: seed 1, other houses with
different holdings 0, 0, 1, 6 of 59 and other people with different wants or doings 0, 0, 3, 18 of 120 on days
0-3 (through the market and shared ground, as it should); seed 4, none in 4 days. **Correction to round 8:** draws
were already mostly keyed by phase and person, so the round-8 claim that the RNG decorrelated the pairs was wrong.

**The probes still gave no signal; deleted.** With pairing exact, 30-day probe ratio estimators (sum v / sum q):
se/|R| seed 1 silaid 0.31, oju 0.14, chaholtome 0.45, hidoan 0.48, gil 2.5, litsun 4.4, len >1; seed 4
abaplur 0.06, most others ~1. sd(v) per probe is 1-6 utility units. The decomposition shows why: the members'
realised utility term has sd 0.22, the terminal valuation of other goods sd 3.3. A unit more of one good changes
the probed house's own production path (one house ends +24 len, +23 rudor), and those holdings are valued at the
end by worths that disagree by orders of magnitude between goods (waigun 2.4 a unit, chaholtome 0.008). So the
noise is the house's own divergent path valued by the terminal, not the luck; bootstrapping probed values into
the terminal would also amplify any bias by 1/(1-delta^H). The goods probes, held bands and their fork are
removed (npu 1102 -> 951 lines). Goods are valued by the futures' analytic prior (`prior_mv`, `prior_worth`).
Cost fell from 9,000-25,000 us a person-day (round 8, 3 runs in parallel) to 5,600-7,500.

**Item 2: why larders do not carry towns through the lean season.** Evidence (seed 5, 400 days; lean season
days 208-364): larders hold 0.8 days of need entering it; fed falls to 0.58-0.66; in the lean stretch people
gather 115 points a person a day (above the 100 need) but eat 78 and lose 16 to spoilage; adults work 5.7 h a
day, above the 4 of FORAGING_HOURS. Causes, in order of weight:
1. The round-8 lean-store change. The round at FORAGING_HOURS is infeasible on every house of seed 5, so the
   round-8 rule gave **no** lean store at all ("lean: store 0 points"). Fix: where no store settles, the round
   now puts by the most its spare hours can win, kept as it keeps, drawn on the short days (two passes round the
   year from an empty larder). The `need*N*4` cap goes with it. With it, larders enter the lean season at 9.7
   days (seed 7), 9.4 (seed 1), 2.7 (seed 5).
2. Under-eating, universal: 73-78 points eaten a day against 100 need on every seed, lean season or not. `why`
   traces: starving people choose to gather or craft over eating (seed 5, person 50, sustenance 0: tending
   5.65e-2 a slot against a roast at 2.79e-2); a toddler's eating scores negative because the use value of the
   food at the expected level exceeds its gain at the current level; on the comfort curve (DEEP_POWER 4) a
   sustenance point is worth little between levels ~20 and 80, so eating competes poorly with production there.
3. Spoilage: 16 of 115 points a day in the lean stretch.
4. Preservation never chosen where none is known: in seed 7 only raw ways of eating hivil exist (won 97,631,
   used 101,229 by day 78; everything gathered is eaten raw).
Store valuation itself (units for later days valued at the leisure cost of winning them again) works as intended
once the round gives a store. Fed still falls in the lean stretch even with 2.6+ days of larder, which points at
cause 2, the next thing to fix: the use-value-at-expected-level against gain-at-current-level comparison
undervalues eating now when levels are low.

**Scoring.** Tried, 365-day calibrations (mean fed over the year, by month):
| variant | s1 | s4 | s5 | s7 |
|---|---|---|---|---|
| r9c round-8 delay charge, no lean store, no cleanups | - | - | - | 0.742 |
| r9e Smith's rule, futures slot-worth margin, + lean store | 0.815 | - | lean 0.54-0.68 | 0.55-0.91 |
| r9k knapsack margin + Smith order | 0.51-0.77, 34 deaths | - | 0.37-0.83, 43 deaths | 0.35-0.87 |
| r9r8 round-8 delay charge + lean store + cleanups | 0.837 (26 d) | 0.838 (9 d) | 0.762 (26 d) | 0.781 (6 d) |
| r9q pure worth per slot + lean store + cleanups | 0.826 (25 d) | 0.871 (4 d) | 0.722 (25 d) | 0.824 (5 d) |
The Smith variants starve long acts on a rolling horizon: a gathering trip whose waiting costs little is put off
behind one short urgent act after another. The round-8 delay charge and the plain ratio tie (0.805 against
0.811 mean); the plain ratio is kept as the simpler one, and `Cand::delay`, `npu::point_flow` and
`npu::slot_discount` are deleted.

**Hand-set numbers.**
- `plain_sleep` 0.6/0.85/0.5/1.2: derived. Sleep without a practice rests as the codex's best night at home (times
  the home's quality) or in the open; the bed for mending is the home's quality, or open/home. The `min(1.2)`
  caps go.
- `q_household` fallback 0.35: deleted; company is reckoned where they are when they have no home.
- Tool wear `/8`: `codex::gen::planner::STATION_HOURS` (the codex's working day of a station).
- Crowding `/4`: `codex::gen::planner::HOUSEHOLD` (the household the codex builds dwellings for).
- `need*N*4`: deleted (see item 2).
- `FORAGING_HOURS`: already sourced (Kelly 2013, Marlowe 2010, Lee 1979).
- Not touched (not decision code): `housing::quality_of` 0.4/0.6 (condition's effect on a dwelling) and the
  skill-learning `/8.0` in produce/economy (a working day's learning).
- Semi-Markov leftovers: none found.

**Reduced gate, final (r9f = c4a0c11; 120 people, 1092 days).** fed by year 1/2/3, hunger deaths over 3 years, end pop:
| run | r9f fed y1/y2/y3 | hunger | pop | r9c (keyed rng only) y1/y2/y3, hunger, pop |
|---|---|---|---|---|
| ref (seed 2) | .669/.578/.642 | 132 | 8 | .562/.778/.718, 105, 30 |
| s1 | .864/.842/.833 | 54 | 82 | .816/.744/.679, 76, 62 |
| s4 | .902/.832/.866 | 8 | 128 | .873/.807/.767, 14, 115 |
| s5 | .764/.837/.864 | 45 | 71 | .754/.745/.804, 50, 69 |
| s7 | .816/.833/.865 | 3 | 116 | .845/.840/.853, 5, 112 |
The generated towns are better on every seed at year 3 and in deaths; none passes the 90% bar. The reference town
is worse and collapses. Its failure is the frost: entering it larders hold 39.9 days' need of a ~180-day frost; in
the long light before it a person gathers 229 points a day, eats 77 and loses 89 to spoilage (mostly raw tull,
perish 0.03/day, eaten raw: 44 of 77 points); in the frost adults gather 8.8 h a day for 127 points and eat 71
against 90 need. Osk (perish 0.005) is the keeper but is not what gets put by. r9c shows the same frost collapse
(fed 0.28-0.48 days 210-365), so it is not new this round, but deaths are higher. Not fixed this round.
Cost: 5,300-7,100 us a person-day (calib us/pd, 2-3 runs in parallel), against 9,000-25,000 in round 8.
Tests: 135 failing, none new against round 7's list; the sleep and banished tests now pass. Save/load and
determinism pass. Wasm builds; server tests 7/10 as before.

## 21. Round 10: one learned value function per person

Commit 0dfeb3f on the worktree branch (from c4a0c11).

**The design as built.**
- Each choice scores the wellbeing it gives over the act, weighed by the person's own preferences, plus the
  discounted value of the state it leaves (`want_worth`, `worth`, `cost`, `mv`). Those are differences or slopes of
  one value function, V. Nothing else holds worth of its own.
- V for each part of wellbeing is linear in the features of where a person stands:
  - each want, by the two terms wellbeing itself takes it in (`life::want_terms`: the `lvl` curve, and the
    deep-shortfall term `DEEP_POWER`);
  - the body's reserve (days of need lost or laid on, bent into 0..1);
  - whether they are a child, and the share of their household that is;
  - the household's food, as `fed_days`: the days its people would be fed eating at need, the food that spoils
    soonest eaten first while the rest keeps as it keeps (ln(1+p·a)/p days for a food that loses share p a
    day). It is taken on a log scale of days, with a year at 1;
  - the household's stores of each other want, as days of need met, on the same scale;
  - each kit or tool good, as the log of the uses held;
  - the constant and the food term, each also multiplied by one harmonic of the year (`Foresight::harmonics`).
- A person's V is the parts' values weighed by their preferences, at their own discount. The values are fitted at
  three discounts spanning the town's patience (`Foresight::patience_grid`) and read between them, by interpolating
  in ln(1-δ).
- Each good counts by the best way the house can use it with what it holds (`Way`):
  - used as it is (the chief input of a practice done at home or anywhere), its kit held and some of each other
    input held;
  - or, for food only, first made at home into something that is eaten. Recipes chain (osk into oskloaf: 85
    points a unit instead of 6.5 raw).
  - Each unit is valued by one use: the best of the house's ways for it, not the sum over the wants it could serve.
- **Fitting.**
  - The method is least-squares temporal differences over one-day futures (`horizon_days` 1, `cadence_days` 1).
    Before the first day, the town imagines a year: 365 one-day windows along one forked run (`warmup` 365).
  - As each future begins, half the households get or lose a random amount of one good, and half the people have
    one want set at random (`explore`).
  - These moves are the instruments for the features they move. That is instrumental-variables TD: for each moved
    feature, its equation uses only the variation chance made, not the houses that happen to hold more.
  - The ridge is chosen by GCV on the plain system and scaled for each instrument by how much it has seen.
  - Sign constraints: V never falls with a want met (the lvl coefficient ≥ 0, the deep coefficient ≤ 0) or with a
    holding more (reserve, food, stores and kit ≥ 0). The fit is solved with the offending coefficients held at
    zero until none offend. A seasonal food term is scaled so it stays ≥ 0 on every day.
- **Retired:**
  - the per-slot worth table, the futures-average values, the lean-store planner (`Lean`/`leans`), the ladders,
    `valuations`, `point_at`, `life_worth`, `continuation`, `worths`, `use_values`, `chose`, `expected_level`,
    `prior_mv`/`prior_worth`, the carry/persistence measurement, the food-horizon features, `knots`/ramps, and
    `expected_price`;
  - the call that recorded the fork's choices (`plan.rs`).
- **Settings:** `horizon_days` 3→1, `cadence_days` 2→1, `warmup` 182→365 looks; `knots` removed.

**What was tried on the way, and why it went.**
1. **Ramps per want and per food.** The fits came out non-monotone (sustenance slope negative above a third
   full), with many collinear coefficients of ±100s cancelling each other.
   - Replaced by wellbeing's own two terms per want, one log-days term for food, and the sign constraints.
2. **Food valued at its raw yield.** Osk raw is 6.5 points; baked it is 85. Larders held tull, and the reference
   town starved in the frost (calib fed22 0.64 at day 240).
   - Fixed by chaining through recipes. The reference town then stored 900 units by day 160 and stayed fed at
     ≥0.95 through the frost.
3. **Best ways known to the codex, rather than what the house can do.** Mubim was valued at a cooked yield the
   house had no fuel or kit for, so eating it raw looked wasteful. Seed 4 was 13% fed.
   - Fixed with house-feasible ways.
4. **Chains for every want, and each unit counted toward every want.** A raw food that can be brewed into a
   company drink was worth more as a store of company than as a meal. Starving people holding 20 units did not eat
   (seed 4: 0.45 fed; v12, IV with full chains: seed 1 y1 0.61 with 32 hunger deaths, seed 5 y1 0.62).
   - Fixed with one use per unit (the best way) and food-only chains. The food-only chain is a judgment call; the
     doc comment on `want_points` records the reason.
5. **Plain LSTD (v10).** Better, but the store coefficients were confounded: households that hold more of
   something are different households.
   - IV (v11, committed) made the reference town and seeds 1 and 4 much better, and seeds 5 and 7 in year 1
     worse (table below).

**The four tests (each passes; `cargo test --release --lib` names):**
1. `life::tests::a_starving_adult_with_food_at_hand_eats_before_gathering`. The reference town, day 2: an adult
   at home with sustenance emptied and 20 tull and 5 wend added.
   - Best option: a raw tull, 0.70 a slot. Next: boiled tull 0.30, tales 0.11, gathering 0.019.
2. `life::tests::a_toddlers_meal_scores_positive`. The same setting with a child aged 1–6.
   - Best meal: raw tull worth 0.40. Boiled tull: 0.50 over 3 slots.
3. `npu::tests::the_town_stores_what_keeps_and_enough_of_it_for_the_lean_season`. The reference town from day 1.
   - At the frost's start, houses hold 22,628 osk and 11,049 tull.
   - FedBook fed share (≥0.9 of need over 7 days, read at 22:00) averages 0.964 through the frost.
4. `npu::tests::food_is_worth_more_to_an_empty_larder_and_before_the_lean_season`. The reference town, a month
   in, an adult of median patience.
   - A unit of osk is worth 6.9e-2 to an empty larder and 1.2e-4 to a year's.
   - With a month in store, the same fitted function gives 2.2e-3 a week before the frost and 1.5e-3 a week into
     the long light. "After the harvest" is read as "as the plenty begins": in this codex the harvest season ends
     exactly where the lean season starts.
   - **Not shown by the test:** at day 1, straight after the imagined year, the food coefficient is 0 for six of
     eight adults sampled (all the patient ones; 0.6–0.7 for the impatient). The imagined year's fit gives food
     stores no value at the founding. The town's own looks make it positive within days to weeks (37 by day 30).
     The test is set a month in for this reason.

**Reduced gate (3 years, 120 people, 1 luck; fed is FedBook's, the gate's bar).**
Each cell is fed y1/y2/y3, hunger deaths (y1/y2/y3), pop0→max at y3.

| town | round 9 (r9f) | v10 plain LSTD | **v11 IV (committed)** |
|---|---|---|---|
| s1 | .864/.842/.833 (12/20/22) 98 | **.886/.926/.928 PASS** | **.971/.987/.922 PASS** (0/0/0) 125 |
| s4 | .902/.832/.866 (0/3/5) 132 | .778/.877/.900 (2/6/0) 108 | .955/.958/.899 (0/1/0) 114 — y3 short by 0.001 |
| s5 | .764/.837/.864 (22/15/8) 81 | .922/.906/.849 (0/0/0) 113 | .670/.737/.774 (0/2/1) 113 |
| s7 | .816/.833/.865 (1/2/0) 117 | **.952/.991/.986 PASS** | .493/.910/.991 (7/2/0) 109 |
| ref | .669/.578/.642 (50/55/27) 8 | .882/.958/.903 (6/1/3) 113 | .951/.992/.962 (0/0/2) 130 — fails on 2 hunger deaths in y3 (>1%) |

- Round 9 passed 0 of 5; v10 passes 2 (s1, s7); v11 passes 1 (s1) and misses s4 and ref by a hair.
- v11 is the better system on the reference town (it grows, 121→130) and on s1 and s4. It is worse than v10 on
  s5 and on s7's first year.
- The full gate was not run: the reduced gate does not pass.

**Cost.**
- Quick profile, 3 runs in parallel.
- 3-year gate runs take 226–373 s, against 787–967 s in round 9 (about 3× faster).
- Reference town: the warm-up is 105 s for 121 people (an imagined year of one-day windows, about 2.4 ms per
  person-day). After it, a day takes 249 ms on average for about 125 people, a one-day fork included: about 2.0 ms
  per person-day.
- Over a whole first year, warm-up included: 2.6–4.6 ms per person-day (round 9: 5.6–7.5).
- Evaluating V is a lookup on each person's coefficients for the day plus the house's larder (one pass over its
  goods). The cost now is the forks, not the decisions: the fit itself (Jacobi eigen and 30 small solves) is a
  few ms a look.

**Diagnosis: what does not work.**
1. **Slow features are hard for TD.**
   - A store's coefficient is (effect within the window) / (1 − δ·persistence). Both terms are small, so it is
     noisy, and a confound in it is amplified.
   - IV removes the confound but keeps the noise. The sign constraints then bias truly-zero store and kit
     coefficients upward: negatives are cut, positives are kept. This is the likeliest cause of the remaining
     hoarding: v11 households in the reference town hold 2,400 osk by day 90, years of food.
   - Seed 5's and seed 7's bad first years look like the same thing in other towns: non-food goods valued as
     stores, and food stores valued at nothing at the founding.
2. **The imagined year does not teach the founders that food stores matter.** The food coefficient is 0 for
   patient people at day 1 (see test 4).
   - Its policy starts from zero values and improves only as it goes; its fit is the average over that path.
3. **Want slopes are small.** Several lvl coefficients are held at 0 by the constraint, and the deep-shortfall
   term carries most of the sustenance value.
   - Eating is still chosen when hungry (tests 1 and 2), but the margin over other acts is thin at middling
     hunger.
4. **The food-only chain is a judgment call**, not derived; the chain through every want failed as described above.
5. **Lines.**
   - npu/mod.rs went from 951 to 1,191 lines. The patchwork went, but the fitting machinery came in: the ways, the
     IV sums, the active set, GCV and Jacobi.
   - life/mod.rs +55 lines (the two new tests); npu/tests.rs +66 (two tests); wellbeing.rs +4.
   - plan, menu, errands and tend are unchanged in size; run.rs is −21.
   - The decision code did not shrink this round.
6. **Every world now imagines a year before its first step.** That is about 1 minute for 120 people in release
   (quick profile 105 s). The test suite is much slower for it (numbers in numbers_r10.txt).

**Tests, builds, API.**
- The suite run (release, 3 threads) gave 174 ok and 136 failed (round 9: 135 failed).
- Two failures are new:
  - `the_futures_leave_persistence_and_drawdown` reads the retired `carry` persistence;
  - `a_draught_that_halves_the_need_for_sleep_shortens_it`: dosed sleep is 0.87 of plain, where the test asks
    under 0.85. Sleep now follows the learned value of rest, which is flat.
- Not finished: research_costs_little_per_person_day and
  a_firm_holds_its_find_and_a_statute_can_shorten_the_hold were stopped unfinished.
- tests/town.rs passes 3 of 3, a_save_carries_on_as_the_town_would_have included.
- The whole suite no longer fits in 2 hours because of the warm-up.
- The wasm build is clean, and the server tests are 7 of 10 as before. Determinism and save/load:
  `looks_ahead_alike_and_carries_on_after_a_save` and `a_tenfold_purse_is_valued_as_it_was` pass.

## 22. Round 11: what the estimator changes showed, and a cheaper warm-up

Work from 0dfeb3f. **The committed value function is still round 10's.** Every estimator change tried this round
made the 2-luck reduced gate worse on average. The commit holds only exact changes (same output, less time) and
test 4 restored to day 1.

**Gate method.** The reduced gate was rerun with 2 lucks per town (seeds 1, 4, 5, 7 and reference 2; 120 people;
3 years), giving 30 town-years per variant. Round 10's estimator was rerun the same way as the baseline. Its spread
between lucks is large: s1 y3 is .922 against .876, and ref y1 is .951 against .882. A one-luck difference
smaller than about 0.05 a year is noise.

| variant | what it changes | mean fed | min | hunger deaths | gate passes | lowest pop |
|---|---|---|---|---|---|---|
| **g10v11 (kept)** | round 10 as committed | **.869** | .479 | **53** | 2/10 | 95 |
| g11a | paired control/probe futures, 1-day | .797 | .417 | 274 | 1/10 | 53 |
| g11c | paired probes, 7-day | .518 | 0 | 997 | 0/10 | 0 |
| g11A | 14-day windows (multi-day returns), daily in the warm-up | .851 | 0 | 299 | 2/10 | 0 |
| g11A3 | as A, probe share 1/14 | .787 | .408 | 314 | 3/10 | 27 |
| g11Bp | round 10 without the "never falls" sign constraint | .504 | 0 | 757 | 1/10 | 0 |
| g11C | round 10 with every recipe chain, all wants (item 3) | stopped: y1 .61/.45 (s1), .74/.64 (s4), .62/.53 (s5) | | | | |
| g11W2 | round 10 with two imagined years (`warmup` 730) | .840 | .506 | 164 | **4/10** | 60 |

Per town, fed by year (luck 1 & luck 2):
- g10v11: s1 .97/.99/.92 & .95/1.0/.88; s4 .96/.96/.90 & .91/.93/.90; s5 .67/.74/.77 & .68/.75/.76;
  s7 .49/.91/.99 & .48/.87/1.0; ref .95/.99/.96 & .88/.94/.96.
- g11W2: s1 .56/1.0/.99 & .51/.98/.98 (44 and 57 hunger deaths in y1, so population fails);
  s4 .69/.84/.87 & .81/.89/.90; s5 .68/.70/.71 & .81/.75/.67; s7 .65/.98/.98 & .66/.97/.99 PASS ×2;
  ref .93/.93/.91 & .96/.94/.98 PASS ×2.

**Item 1: store values without noise or bias.**
- **Multi-day returns (A, A3).** Fourteen-day windows let a store's effect show up inside the window rather than be
  extrapolated through 1/(1−δ·persistence). Seeds 5 and 7 improved a lot (s7 .85–.87 in y1; s5 .93/.92–.96).
  But s1's first year fell to .61/.58, and one reference luck collapsed to 0. Each window is a single noisy draw of
  14 days of one household, and longer windows mean fewer of them per year. Lowering the probe share (A3) helped
  s7 and the reference town and broke s5 (.41–.58).
- **Paired control/probe futures (a, c).** These measure a store's effect directly, as a difference between
  futures with common luck. One-day pairs lost to round 10; seven-day pairs collapsed towns. The difference
  between two seven-day futures of a 120-person town is dominated by divergence after the first changed choice,
  not by the probe.
- **The "never falls" constraint.** Removing it (Bp) collapsed towns: mean .504, 757 hunger deaths. The
  unconstrained fit gives negative want and store slopes in places, and people then act on them (not eating, giving
  food away). So the constraint is load-bearing as things stand. It does bias noisy zero coefficients upward,
  which is the hoarding below. I did not find a replacement that is neither biased nor collapses. A one-sided
  prior that shrinks toward 0 rather than clamping is the natural next thing to try. I have not run it.
- **A structural alternative** valued stores through V's want slopes: a store's worth is the want it will cover on
  the days it covers them, using the measured town level by day and the measured carry. It never reached a stable
  fit.
  - Bootstrapping the store offset from the previous θ gave a feedback gain above 1, and the fit exploded.
  - Folding the store covers into the want features for each discount stabilised it. But the want coefficients
  then collapsed toward 0 when food was plentiful, and the lean season starved.
- **Hoarding is not gone.** On the reference town (luck 2), the sampled median house holds 2,412 osk by day 90
  (884 by day 15, 1,520 by day 30), the same as round 10. With two imagined years (W2) it holds 262.

**Item 2: founders know the yearly round.**
- Test 4 is back at `reference_town(1)`, and the "(A month in…)" sentence is gone. **It passes at day 1**, but
  only barely: a unit of osk is worth 1.6e-4 to an empty larder and 2.8e-7 to a year's. With a month in store it is
  worth 8.8e-6 a week before the frost and 5.5e-6 a week into the long light. Those are about 1/400 of what the
  same test showed a month in (6.9e-2). So the test's orderings hold, but patient founders still value stores at
  nearly nothing. The substance of item 2 is not fixed.
- **Two imagined years (W2)** is the "elders' knowledge" version. The imagined town lives a second year acting on
  what its first year taught, and the fit's memory (`memory_days`, one year) weighs the second year most.
  - At day 1, an empty larder's osk is worth 0.88 a unit and a year's 1.6e-3. That is the right size, and three
    orders of magnitude above v11.
  - The learned slopes come out positive where v11 pins them at 0. For the median adult of the reference town at
    day 90, the lvl/deep coefficients are:

    | want | v11 | W2 |
    |---|---|---|
    | sustenance | 0.01/−0.76 | 0.06/−0.00 |
    | rest | 0.00/−0.06 | 0.11/−0.01 |
    | standing | 0.01/−0.17 | 0.04/−0.22 |

    The food coefficient is 8.7 in W2 against 37.4 in v11.
  - Hoarding falls about 9× (262 osk against 2,412).
  - But W2 **fails tests 3 and 4.** At the frost the town holds 34 osk and 19,496 tull: the food that rots, not
    the one that keeps. A month's store is worth 2.7e-2 a week before the frost and 3.0e-2 after the harvest, the
    wrong way round.
  - Its first year in generated towns is worse (s1 .56/.51 with about 50 hunger deaths each; s4 .69/.81). It passes
    the gate on 4 of 10 runs against 2, because the gate does not judge year 1's fed share, but it kills three
    times as many people.
  - Not committed. It is the most promising lead: the slopes it learns are the ones items 3 and 4 need.

**Item 3: food through every use.**
- Valuing each unit by its best use among all uses, recipes included (C), brought back the brew-over-meal pattern
  in year 1 (above). As the brief predicted, the cause is V's want slopes: with v11 most lvl coefficients are held
  at 0, so company's small positive slope beats sustenance's 0 slope above the deep range.
- Fixing the slopes by removing the constraint collapses towns (Bp). So item 3 cannot be done until the slopes are
  fixed some other way. W2's slopes are the first that look right, and C on top of W2 has not been run.
- The food-only chain stays, as a recorded judgement.

**Item 4: rest.**
- V's rest part has lvl coefficient 0.00 (pinned by the constraint) and a deep coefficient of −0.06 for the median
  reference adult. Rest's marginal value is therefore nearly flat: 2.0e-3 a point at level 26, 2.9e-3 at 0, and
  close to nothing above the deep range.
- Sleep then ends when the deep term stops biting, whatever the need rate. This is why a draught that halves the
  need for sleep shortens it only to 0.87 of plain: the test asks for under 0.85.
- It is the same fault as items 1 and 3: the unconstrained one-day fit gives rest a negative lvl slope, and the
  clamp holds it at 0. A likely reason, not verified: a day starting rested is a day the person stays up and does
  more, and the one-day window cannot see the night that restores it.
- W2 gives rest a lvl slope of 0.11. Not tested against the sleep test.

**Item 5 (robustness):** done. Every number above is 2 lucks.

**Item 6: test-suite time. Exact changes only (identical output, checked on `run npu 2 120 30 --town reference`).**
- **The imagined year is computed once per world per process** (`npu::imagine_year`). It reads the world and
  writes only `expect`, so a world founded alike gets what was imagined for it before. The memo key is a hash of
  the serialised world (with seed and population). Threads asking for the same world wait on a `OnceLock` while one
  thread imagines it. Up to 32 worlds are kept. Tests found the same town many times over (life.rs founds town(3, 400) in
  five tests; the npu and life lib tests found the reference town at day 1 in several), so most warm-ups become lookups. The four
  npu/life tests together now take 106 s; before, each test imagined its own year.
- **Larder computed once per decision.** `Larder` (the house's fed days and store days) is worked out once and
  passed down: `worth_in`, `cost_in`, `mv_in`, `coin_mv`, `good_worth_in`, and `features`. Before, it was
  recomputed for every good and every option. Gift options compute the giver's helpings lazily, after the walk
  and empathy checks.
- **Need rates cached each morning** (`Value::need`).
- Warm-up of the 120-person reference town: 106 s (round 10, measured beside another run) and 54 s now (alone).
  The remaining profile is the sim itself, about 95% of the warm-up. That is errands and gift options, the refit,
  `roof_worth`, and `want_worth`.
- **Suite time** (release, 3 threads, `--lib --tests`): **78 min** end to end, every test finishing. Round 10's
  run exceeded 2 hours, and two research tests had to be stopped unfinished.

  | target | round 10 | now |
  |---|---|---|
  | lib unit tests | 535 s | 329 s |
  | life.rs | 2,700 s | 1,229 s |
  | charters.rs | 239 s | 173 s |
  | gov_institutions.rs | 244 s | 179 s |
  | town.rs | 362 s | 217 s |
  | research.rs | unfinished | 2,447 s |

  - **Not under an hour.** research.rs is the long pole. It founds six distinct generated towns
    (`a_firm_holds_its_find…`) and one of 2,000 people (`research_costs_little_per_person_day`), and each imagines
    its own year. Everything else together takes about 38 min.
  - Getting further needs the imagined year itself to be cheaper, for example run on a sample of the town. That
    changes behaviour, and I did not do it in this round.
- Results: 137 failed. That is round 10's 136 plus `a_firm_holds_its_find_and_a_statute_can_shorten_the_hold`,
  which round 10 never finished and round 9 also failed: no town had a find in time.
  `research_costs_little_per_person_day` now finishes and passes. No other changes.
- `the_futures_leave_persistence_and_drawdown` (retired carry) and `a_draught_that_halves_the_need_for_sleep_shortens_it`
  (flat rest, above) still fail.
- The wasm build is clean. The server tests are 7 of 10, as before.

**Lines.** npu/mod.rs went from 1,191 to 1,258 lines (+67: `Larder`, `mv_in`/`cost_in`, the memo; the debug hook
went). life/errands.rs went from 647 to 658, demography/family.rs from 458 to 459, and npu/tests.rs from 134 to 133.
The decision code did not shrink: no old machinery became removable this round, because no estimator change
landed.

## 23. Round 12: two imagined years, osk against tull, a one-sided prior, every recipe chain

Work from 1eab06f. **The defaults are unchanged from round 11 (one imagined year, sign clamp, food-only chains).**
No step left the reduced gate better on both fed share and deaths, so none is committed as the default. The
commit adds `npu::food_report`, a diagnostic printed weekly by `run npu`. For the median adult's house it gives the
days the larder would feed it, the food coefficient, and for each food: sustenance a unit by the house's best way,
the share lost a day, the days held, and what one unit more and one less are worth. The variants are saved as
patches in the scratchpad (`npu/r12/`).

**Reduced gate, 2 lucks (30 town-years); year 1 listed apart, since the gate does not judge it.**

| variant | mean fed | min | hunger deaths | passes | lowest pop | year 1 fed (mean/min) | year 1 hunger deaths |
|---|---|---|---|---|---|---|---|
| round 11 default (one imagined year) | .869 | .479 | 53 | 2/10 | 95 | .794 / .479 | 20 |
| W2: two imagined years | .840 | .506 | 164 | 4/10 | 60 | .726 / .506 | 109 |
| W2 + one-sided prior (stopped after s1, s4) | — | .061 | 265 by y1 alone | 0/4 | 2 | .330 / .061 | 265 |
| W2 + every recipe chain | .799 | .075 | 256 | 4/10 | 0 | .796 / .384 | 20 |

Fed by town, year by year (luck 1 & luck 2):
- **W2 + every recipe chain:**
  - s1 .81/.99/.97 & .87/.93/.99, PASS ×2, no hunger deaths at all (W2 alone lost about 50 a luck in year 1);
  - s4 .38/.52/.63 & .71/.67/.08, collapses;
  - s5 .66/.57/.72 & .68/.74/.55;
  - s7 .95/.99/.97 & .95/.98/1.0, PASS ×2;
  - ref .97/.93/.95 & .97/.93/.92, fails on 3–4 hunger deaths a year.
- **W2 + one-sided prior:**
  - s1 .06/0/0 (died out) & .17/.73/.88;
  - s4 .63/.80/.74 & .46/.65/.32.

**Step 2: why two imagined years stock tull, not osk.**
- **Per-unit values in the weeks before the frost** (reference town, median adult's house):

  | day | W2 osk | W2 tull | v11 osk | v11 tull |
  |---|---|---|---|---|
  | 126 | 6.2e-4 (holds 0) | 1.2e-3 (holds 353) | 1.6e-3 (holds 2,073) | 2.7e-3 (holds 443) |
  | 140 | 4.5e-4 | 8.1e-4 | 3.8e-4 | 9.5e-4 |
  | 154 | 3.5e-4 | 6.3e-4 | 3.2e-4 | 9.1e-4 |
  | 168 | 6.0e-4 | 1.1e-3 | 2.8e-4 | 8.3e-4 |
  | 182 (frost) | 8.0e-4 (holds 12) | 1.3e-3 (holds 475) | 2.4e-4 (holds 1,011) | 7.1e-4 (holds 123) |

- **Per point of sustenance**, osk is valued above tull in both: a unit of osk is 6.5 points and a unit of tull is
  28 (bands' `digest` keeps food through recipes: an oskloaf is 2.6). At day 154, osk is 5.4e-5 a point against
  2.3e-5 under W2 (2.4×), and 4.9e-5 against 3.2e-5 under v11. So **the value function does credit osk for keeping**.
  The difference between the two is in how much the store is worth at all, and in what gathering pays.
- **The food coefficient falls before the frost under W2:**
  - 23.5 at day 35, 15 at day 63, 8.5 at day 91, 4.5 at day 119, 2.5 at days 140–154;
  - it rises again after the frost begins (10.6 at day 196).
  - So the seasonal term is in the wrong phase. A store's worth is lowest just before the lean season.
  - I have not found why the TD fit puts it there. What follows explains why the town that results does not
    starve.
- **What the codex makes worth doing:**
  - **Long light:**
    - Tilling osk wins 1.13 units an hour × 1.8 = 13.2 points an hour.
    - Lifting tull wins 0.92 × 1.4 units an hour, which boiled (with its wend) is about 28 points an hour.
  - **Frost:**
    - Lifting tull still wins 0.92 × 0.6 units an hour: about 13.7 points an hour boiled.
    - Osk stored from the long light and eaten in the frost keeps 0.995^t of itself: 0.64 after 90 days, 0.43
      after 170. That is 8.4 and 5.6 points for each hour it took.
    - Tull lifted late in the long light and kept: 0.97^t, so about 20 points an hour after 10 days and 11 after 30.
  - So by labour, the town does better to keep tull into the early frost and lift tull through the rest of it
    than to lay osk by. This is what W2's town does. It goes through the frost holding 130–330 tull a house with
    nothing else, and it passes the gate on the reference town both lucks (fed .93/.93/.91 and .96/.94/.98).
  - Round 10's v11 met test 3's "osk > tull at the frost" by laying by 22,628 osk. Those are the same stores that
    round 11 called hoarding: 2,412 osk in the median house by day 90.
- **Conclusion.** In this codex, at its labour rates and spoilage, laying osk by is not what maximises expected
  utility unless the frost's other costs (working out in it) outweigh about 40% more food an hour. Test 3's first
  assertion (`osk > tull` at the frost) encodes the old rule ("lay by the food that keeps"). **I did not make test
  3 pass and did not change it.** It fails under W2 (at the frost: osk 34, tull 19,496) and passes under the
  default only through the hoarding. This is for the user.
  - The wrong-phase seasonal food coefficient is a separate fault, and it is not fixed. Under it, the town values
    any store least just before the lean season.

**Step 3: one-sided shrinkage instead of the clamp.**
- **Built:** a coefficient that comes out the wrong sign gets a further ridge penalty, μ times the plain one. μ is
  chosen as the ridge is, by GCV, between μ→0 (the plain fit) and μ→∞ (the clamp). The degrees of freedom are
  tr((C+P)⁻¹C) and the residual uses the plain sums. No tuned number.
- **Result:** GCV chooses a small μ. The fit is close to unconstrained, and **the slopes go wrong**. For the median
  reference adult (day 30 / 60 / 90):
  - rest lvl −0.47 / −0.14 / −0.07;
  - health lvl −0.77 / −0.47 / −0.40;
  - standing −0.48 / −0.26 / −0.26;
  - the sustenance deep term comes out +0.09 / +0.05 / +0.05 (it should be ≤ 0);
  - store coefficients: standing −16.8, fencloak kit −12.
- Towns collapse as they did unclamped: seed 1 luck 1 died out (year 1 fed .06), and seed 4 fell to .32. I stopped
  the gate after s1 and s4.
- The warm-up also took 203 s, against about 110 s with the clamp, for the 120-person reference town.
- **Reading:** the data, one-day TD targets, prefer the wrong signs. The sign is structural knowledge: a want more
  met never lowers wellbeing now. The futures cannot outweigh it with this estimator, so the clamp (μ = ∞) stays.

**Step 4: every recipe chain, all wants, on top of W2.**
- Year 1 is much better: mean fed .796, 20 hunger deaths, against W2's .726 and 109. Seed 1 has no hunger deaths
  at all, and seed 7 passes both lucks.
- But **seed 4 collapses and seed 5 starves** in years 2–3. This is the brew-over-meal pattern. Seed 4's median
  adult (days 30, 120, 210, 300):
  - sustenance lvl/deep 0.00/−0.02, 0.02/−0.23, 0.24/−0.29, 0.21/−0.15;
  - **food coefficient 5.6, 1.0, 1.7, 15.5**;
  - **diversion store 7.6, 9.6, 6.8, 6.2; company store 0.07, 6.5, 25.8, 8.7; health store 0.12, 16.0, 24.7, 24.5;
    comfort store 0.6, 3.7, 26.9, 32.4**.
  - Under W2 alone, the same town's food coefficient is 3.8, 14.6, 58.6, 18.1.
- **The cause is the larder's features, not the want slopes.**
  - `larder` counts every unit of a food toward the store of every want any of its ways serves: sustenance, and
    through brewing, diversion and company.
  - With chains through all wants, a food's holdings move the diversion, company, health and comfort store
    features as much as the food feature. The fit then gives the value of holding food to whichever of those
    collinear features it picks. Here that is the other stores (6–32), not food (1–15).
  - `good_worth_in` then values each unit by its one best way. Brewing reads the large diversion or company store
    coefficient, so a unit kept for the brew outranks a meal.
- **The fix this points to:** count each unit toward one use in the features too, the same best way the valuation
  uses. That makes the larder depend on the person's coefficients, a fixed point. Not built this round.

**Cost.**
- Two imagined years double the warm-up: about 110 s against 54 s for the 120-person reference town, and 2× for
  every test world (the round-11 memo still applies).
- The one-sided prior adds about another 90 s.

**What is committed:** `npu::food_report` and its weekly line in `run npu`, and this section. No behaviour change.
The test suite was not rerun: the change adds a report function and one print in the binary.

## 24. Round 13: test 3 restated, one use per unit, the food term on the days it is eaten

Work from d12a9aa. **What is committed:**
1. Test 3 restated.
2. Each larder unit counted toward one use.
3. The food term valued on the days the food would be eaten. This is what fixes the phase.
4. The planner's larder worked out once per decision.
The defaults stay at one imagined year and food-only chains. No variant beat them on both fed share and deaths.

**Test 3, restated.** It is now `the_town_goes_into_the_lean_season_with_food_enough_and_stays_fed`; the
coordinator's restatement. It checks two things:
- **Food enough at the frost.** The town's food, in any form, must cover the frost's need. That is what its larders
  and its firms hold, plus what its land holds and regains over the frost, at the frost's yields, by the most filling
  known recipe (`reach` in npu/tests.rs).
- **Fed through the frost.** At least nine in ten are fed, unchanged from before.
- The "osk > tull" check is gone. Test 4's order check stays: the codex makes a store worth more before the frost,
  since it replaces frost work at about half the long light's yield an hour (§23).
- At the defaults, the town holds 0.48 of the frost's need and its land can give 13.6 times it. 0.999 are fed
  through the frost. It passes.

**1. One use per unit in the larder features.**
- `larder` counts each good toward one use: the one the household's head values most by the day's coefficients
  (the last fit's), as `good_worth_in` picks. That is the fixed point taken a day apart. Before any values exist, a
  good counts toward every use, as before. A good with a single use has nothing to choose.
- **Under every recipe chain, this makes the attribution confirm itself.**
  - Reference town, W2 + every chain: tull's best use by the coefficients is the salve. A unit is 6 salves × 7
    health, against a health fall of 2 a day, so about 21 days of health store, against 0.31 days of food.
  - So the larder reads **0 days fed while holding 146 days of tull**.
  - The health store's coefficient then learns what the tull holding predicts, and the choice is confirmed. Whichever
    store a holding is attributed to learns its worth.
  - Store coefficients, median adult, days 30/60/90/120:
    - food 4.4 / 2.4 / 2.6 / 4.7;
    - company 3.5 / 0.9 / 1.7 / 1.5;
    - diversion 4.5 / 1.5 / 1.5 / 2.7;
    - health 1.9 / 1.2 / 1.3 / 2.2;
    - comfort 0.8 / 0.2 / 0.9 / 2.2.
  - Seed 4 shows the same, with health and comfort stores reaching 54 and 24 while food falls to 0.3.
- **With food-only chains it does no harm** (the gate below, defaults + fixes).
- **What would break the self-confirmation:** attribute a holding to its uses by what the futures show is done
  with it (the windows already count each good's use), not by the coefficients. Not built.

**2. Why the seasonal food term was in the wrong phase, and the fix.**
- **Can one harmonic represent the seasons?** Yes, as far as the phase goes: a single sinusoid can peak anywhere.
  Three harmonics (`harmonics` 3) gave no better phase (food coefficient lowest around days 100 and 210–240).
- **Are the windows dominated by the harvest?** No. In the warm-up a one-day window opens every day of the year.
  The memory weighs the last imagined year most, but evenly across its seasons.
- **The cause is the feature, not the fit.**
  - The food term was days_level(fed days) × the year's harmonics on today. That says a store is worth more or
    less according to today's season.
  - TD then learns the season's value as the scarcity of the next few days. People are hungriest late in the frost
    and least so at its start (larders full), so the term peaked late in the frost and was least just before it.
  - What a month's store is worth depends on the season of the days it will be eaten.
- **Fix.** The food term's harmonics are taken on the days the food would be eaten.
  - Each day t of the larder's cover is taken in the harmonics of today + t, weighed 1/(1+t) as the log scale of days
    weighs it. The first term is days_level itself.
  - It is summed along the log of the days at no fewer than `Foresight::season_nodes` (24) points a year. This is a
    new compute setting.
  - A change in the larder integrates only the change.
  - The day's coefficients keep the food term's harmonics unfolded, with the day of the year (`Shape::day_len`,
    `food_h`, `doy`). Valuation uses `food_gain`.
- **Result.** A day's food is now valued most when eaten:
  - founding with two imagined years: around days 205–265, the frost;
  - one imagined year: days 258–271. Later in the year the town's own looks move it toward the frost's end (days
    330–20).
- **Test 4 at day 1 now passes with margin.**

  | | defaults | W2 |
  |---|---|---|
  | empty larder | 0.198 a unit | 0.037 |
  | a year's larder | 4.9e-4 | 3.0e-4 |
  | a month's store, a week before the frost | 8.1e-3 | 5.2e-3 |
  | a month's store, a week into the long light | 3.0e-3 | 8.4e-4 |

  Round 11 gave 1.6e-4 for the empty larder and 8.8e-6 against 5.5e-6 for the month's store.

**3. Reduced gate, 2 lucks, with both fixes (year 1 apart).**

| variant | mean fed | min | hunger deaths | passes | lowest pop | year 1 fed (mean/min) | year 1 hunger deaths |
|---|---|---|---|---|---|---|---|
| defaults before the fixes (round 11) | .869 | .479 | 53 | 2/10 | 95 | .794 / .479 | 20 |
| **defaults + fixes** | .864 | .415 | 57 | 3/10 | 98 | .779 / .415 | 32 |
| W2 + fixes | .853 | .572 | 126 | 3/10 | 70 | **.850 / .653** | 22 |
| W2 + every chain + fixes | .660 | 0 | 608 | 4/10 | 0 | .661 / .488 | 133 |

Fed by town, year by year (luck 1 & luck 2):
- **Defaults + fixes:**
  - s1 .57/.76/.97 & .76/.89/.91; s4 .87/.93/.98 & .85/.85/.89; s5 .42/.77/.87 & .46/.82/.88;
  - s7 .97/.89/.99 & .96/.89/.98; ref .97/.99/.94 & .96/.98/.97.
  - The reference town passes both lucks with no hunger deaths.
- **W2 + fixes:**
  - s1 .72/1.0/.92 & .86/.98/.86; s4 .83/.82/.81 & .78/.76/.85; s5 .72/.63/.57 & .65/.65/.63 (76 hunger deaths);
  - s7 .97/.99/.96 & .98/.99/.97; ref .99/.95/.96 & .99/.88/.93.
- **W2 + every chain + fixes:**
  - the reference town collapses (.55/.59/.48, about 100 hunger deaths a luck) for the reason under 1;
  - s5 dies out in one luck.

**What these show:**
- Defaults + fixes is within noise of the defaults (fed −.005, deaths +4).
- W2 + fixes has the best year 1 by far: .850 against .794, min .653 against .479, the same deaths. But more deaths
  after it, mostly seed 5, 76 of 126.
- None beats the defaults on both fed share and deaths, so **the default stays one imagined year**.
- The fixes stay, as within noise on the gate and right on the tests. Hoarding is not gone: at the defaults the town
  holds 31,218 osk at the frost (W2: 16,269).
- The full gate was not run: the reduced gate does not pass.

**Cost.** The one-use larder and the food term made the warm-up 1.7× slower (85 s against 49 s, one year, 120
people). Working the planner's larder out once per decision (`Ctx::larder`) brought it back to 59 s.

**Tests and builds.**
- Full suite (release, 3 threads): **56 min**.
- 137 failed, the same set as round 11. The restated test 3 passes under its new name.
- tests/town.rs passes 3 of 3 (determinism and save/load). `looks_ahead_alike_and_carries_on_after_a_save` and
  `a_tenfold_purse_is_valued_as_it_was` pass.
- Under two imagined years, the four key tests (1–4, test 3 restated) all pass.
- The wasm build is clean, and the server tests are 7/10 as before.

**Lines.**

| file | before | after |
|---|---|---|
| npu/mod.rs | 1,275 | 1,351 |
| npu/tests.rs | 133 | 168 (the `reach` helper) |
| life/plan.rs | 735 | 738 |
| life/tend.rs | 172 | 173 |

## 25. Round 14: holdings shared among their uses as the futures use them; the bands' health bar

Work from c3d9de3, with ef7f33f (the forager health data and the band bar) merged. **What is committed:**
1. A household's holdings of a good are shared among its uses by what the futures' houses were seen to do with it.
   The larder features and `good_worth_in` both use this. No coefficient enters it.
2. The gate reports grown bodies each year, and bands are judged by the user's health bar (`health::verdict_as`).
3. `run health … --show deaths` lists each hunger death and the house the dead person leaves.

The defaults stay at one imagined year and food-only chains. **This default beats round 10 on fed share and on
hunger deaths, in year 1 and after.** It is the default because it is simply the code now: nothing else changed.

### 1. Holdings attributed by observed use

- **What is counted.** Each `Way` now carries `via`: the practice it begins in (eaten or used as it is), or the
  recipe the good is first made into. In a future (`World::is_fork`), every draw from a house's stock for a use is
  noted by good and `via` (`npu::note_use`, in `life::acts` and `life` for practices, in `produce::home` for home
  recipes). Selling, giving and inheritance are not uses and are not counted.
- **How it is smoothed.** After each future, the units drawn are folded into `Value::seen_use` (`fold_uses`). Older
  futures count for less at the value function's own rate (`cadence_days / memory_days`, so about a year). This
  smooths across days, and pooling the town's houses smooths across households. The warm-up folds in each closed
  window in the same way. No new setting.
- **How it is used.** `uses_of(house, good)` shares what the house holds among the uses this house can make of the
  good (its kit and other inputs at hand), in proportion to `seen_use`. A good no house was seen to use counts toward
  every want it could serve, as before any values existed. `larder` adds each share to the food days or the stores
  it serves. `good_worth_in` values a change the same way, use by use. The coefficients never choose a use, so no
  attribution can confirm itself (the round-13 failure, §24).
- **What the reference town's houses were seen to do**, median adult, before the frost:
  - osk: 0.60–0.67 eaten raw, 0.33–0.40 baked;
  - tull: 0.07–0.14 eaten as it is, 0.86–0.93 cooked into tullpot, under 0.005 salve;
  - oskloaf: 0.53 eaten, 0.41 brewed into the festive drink (company, standing, safety), 0.06 the feast.
- **Under every recipe chain** (each recipe chain counting toward every want), the reference town's tull goes 0.96 to
  food, 0.02 to salve (health) and 0.02 eaten. Store coefficients, median adult, days 30/60/90/120/150:

  | | food | company | diversion | health | comfort | standing | safety |
  |---|---|---|---|---|---|---|---|
  | food-only chains | 34 / 50 / 43 / 45 / 30 | 1.8 / 1.9 / 1.8 / 3.3 / 2.5 | 1.6 / 3.9 / 2.6 / 2.4 / 1.4 | 0.4 / 1.2 / 0.9 / 0.7 / 0.5 | 2.8 / 4.8 / 3.9 / 3.1 / 2.4 | 0.1 / 0.3 / 0 / 0 / 0 | 0.3 / 0 / 0.1 / 0.1 / 0.2 |
  | every chain | 15 / 13 / 13 / 14 / 11 | 0.4 / 0.6 / 1.6 / 1.6 / 2.4 | 0 / 0.6 / 0.7 / 1.2 / 1.3 | 0.4 / 0.4 / 0.5 / 1.1 / 1.2 | 3.5 / 4.9 / 3.7 / 3.2 / 3.0 | 2.2 / 1.4 / 1.7 / 2.0 / 2.1 | 1.6 / 1.6 / 0 / 0 / 0 |

  Round 13's health store had reached 54 on seed 4; it now stays near 1.
- **Days fed against days of tull held**, the median adult's house in the reference town (food days / osk days /
  tull days):

  | day | 28 | 56 | 91 | 126 | 154 | 182 (frost) | 196 | 217 | 238 | 259 |
  |---|---|---|---|---|---|---|---|---|---|---|
  | food-only chains | 39/27/38 | 64/59/37 | 84/87/40 | 94/103/38 | 98/109/39 | 96/106/36 | 83/95/14 | 64/75/0 | 42/45/0 | 18/18/0 |
  | every chain | 34/33/10 | 52/45/35 | 79/81/39 | 94/102/45 | 100/112/50 | 104/117/55 | 91/107/17 | 70/85/0 | 41/47/0 | 27/24/12 |

  Round 13 (two imagined years, every chain) read 0 days fed while 146 days of tull were held. Tull now counts as
  food. (Fed days sum less than the two stores because tull spoils at 3% a day.)

### 2. What the town holds at the frost, and the clamp

- **Held.** Test 3 at the new default: osk 81,953 and tull 13,410 in larders at the frost. Round 13 held 31,218 osk.
  Measured as food, this is **0.46 of the frost's need** (round 13: 0.48), about 85 days for the town against a
  frost of 182 days. The land can give 13.4 times the need over the frost at the frost's yields. Through the frost,
  0.934 are fed (the test passes).
- **Why osk rather than tull.** The town holds the same food as before but more of it as osk: osk loses 0.5% a day
  and tull 3%. Osk yields 0.2 of its mean in the frost and must be laid by. Tull yields 0.6 and can be lifted through
  the frost. Counting tull as food (1 above) lets the larder show tull's real cover, and houses bridge about half the
  frost from store and win the rest from the land as they go.
- **This is not hoarding.** A house holding about 100 days of osk at the start of a 182-day frost holds less than
  the frost's need. The median house is down to 18 days by day 259 and fed 0.93 through it. Round 11's
  2,400-osk houses are gone.
- **The clamp.** I added, for one run (not committed), a fit with no sign clamp beside the clamped one: the first
  pass of the same solve. Reference town, median adult, days 30–180, food coefficient clamped against unclamped:
  34 / −32, 50 / −25, 43 / −41, 45 / +56, 30 / −4, 16 / +4.
  - Unclamped, the store terms split into large opposite-signed pairs: standing +141 to +205 against safety −117 to
    −188, at days 30, 60, 90 and 150, flipping at day 120. Oskloaf's festive-drink use feeds both stores at once,
    so the two are collinear.
  - Holding the wrong-signed ones at 0 moves what they carried onto food. **So, yes: the clamped food value sits
    above the unclamped one in 4 of 6 months, by 30–90.** But the unclamped fit is not a credible estimate either:
    it is unidentified along the standing–safety direction.
  - Since attribution no longer comes from the coefficients, this bias no longer confirms itself. A store is valued
    higher, but what it is a store *of* is fixed by observed use.

### 3. Seed 5's deaths after year 1 under two imagined years

Seed 5, luck 1, at the round-14 code: two imagined years gave fed .781/.621/.669 and 28 hunger deaths after year 1,
against .803/.783/.785 and 4 at the default. The hunger deaths logged (`--show deaths`) show who dies:
- **Who they are.** Of the 28, 12 are adults who lived alone, and 12 are one of the two grown people of a house with
  2–7 children (the house is left with one grown person and those children). The other 4 are children.
- **Their houses were not empty.** The larder held 0.5–12 days, and the rest of the house was near well-fed weight
  (mean 0.86–0.99 of well-fed mass). The grown person who died went without while the rest of the house ate.
- **The unfed are sick.** 0.91 of unfed person-days fall to the sick, against 0.44 of all person-days. Most of the
  unfed are idle (0.85).
- **Food is not valued less under two imagined years.** The median adult's food coefficient is higher in year 2
  (60–190, against 7–30 at the default). Births in year 1 are 9 against 4 across both lucks: no great difference.
- **What I can say.** The deaths are adults who live alone, or who provide for many children with one other adult,
  and who fall sick and are not fed by their house or their neighbours. Two imagined years make more of them. I did
  not pin down which decision differs (who in the house eats first, going out to work while sick, or neighbours'
  gifts), so **the cause is not fully found.** The same kinds of people die at the default, only fewer (2 living
  alone and 2 providers of 3–4 children, after year 1).

### 4. Gate report and the bands' health bar

- **Reported for every run** (`health::body_line`, printed under the year table):
  - hunger deaths against deaths of all causes;
  - adult BMI pooled and by season (mean and 10th percentile, BMI = 21 × the share of well-fed mass, as
    `demography::body` takes it);
  - the median adult's lean-season loss: the greatest fall within the year from their highest weight before it,
    weekly readings, adults present all year;
  - each adult's weight change across the year (mean, 10th and 90th percentiles);
  - the share of adult-weeks in which weight fell.
- **The bar** (docs/FORAGER-HEALTH.md, adopted by the user). A town founded as bands (no firm and no coin at the
  founding, which is every town the gate founds) is judged without the 90%-fed check. In its place, for every year
  after the first:
  - the median adult's lean-season loss is at most 6%;
  - mean adult BMI is 19–24, with the 10th percentile at least 17;
  - adult BMI, season by season, is no more than 2% below the year before's, on the mean (the forager data's
    "back within ±1–2% of the previous year at the same season");
  - over the years after the first, hunger deaths are at most 2% of all deaths.

  Everything else in the gate stands, including the hunger-and-exposure ≤1% check. Towns not founded as bands keep
  the fed bar. The SUMMARY line gives both verdicts (`fedpass`, `healthpass`).
- **What the bodies show.** Bodies barely move. Across the 30 town-years the median adult's lean-season loss is
  0–1% (at most 1.1%), and mean BMI stays at 20.7–21.0. A fed share of 0.8 costs the median adult almost no weight.
  So **the new bar is decided by hunger deaths**: with 2–14 deaths a year in a town of 120, one hunger death after
  year 1 fails it.

### 5. Reduced gate, 2 lucks (year 1 apart)

| variant | mean fed | min | hunger deaths | fed bar | health bar | lowest pop | year 1 fed (mean/min) | year 1 hunger deaths | years 2+: hunger / all deaths |
|---|---|---|---|---|---|---|---|---|---|
| round 10/11 defaults | .869 | .479 | 53 | 2/10 | — | 95 | .794 / .479 | 20 | — |
| round 13 defaults | .864 | .415 | 57 | 3/10 | — | 98 | .779 / .415 | 32 | — |
| **use-attributed (default)** | **.898** | **.773** | **24** | 2/10 | 2/10 | **105** | **.893 / .803** | 4 | 20 / 99 |
| + every chain | .889 | .535 | 121 | 3/10 | 3/10 | 67 | .816 / .535 | 105 | 16 / 90 |
| + two imagined years | .849 | .420 | 133 | 3/10 | 1/10 | 78 | .809 / .420 | 31 | 102 / 173 |
| + both | .889 | .548 | 63 | 4/10 | 3/10 | 75 | .882 / .741 | 3 | 60 / 143 |

Fed by town, year by year (luck 1 & luck 2), at the default:
- s1 .84/.90/.94 & .89/.83/.92; s4 .90/.94/.88 & .83/.90/.99; s5 .80/.78/.79 & .83/.78/.77;
- s7 .97/.89/.99 & .96/.89/.98; ref .98/.97/.98 & .93/.95/.97.

**What this shows:**
- The default is the best variant on fed share and hunger deaths, overall and in year 1, and its worst town-year is
  .773 against round 10's .479. It is the default.
- On the health bar alone, every chain and both variants pass 3 of 10 against the default's 2. That is one run,
  bought with year-1 famines the bar does not judge (every chain: seed 1 at .54 and .63 fed, 99 hunger deaths). I
  take the default as best on the health bar too, but on pass count alone it is behind by one run.
- **No variant passes the reduced gate on either bar**, so the full gate was not run. Seed 5 stays below 0.8 fed
  after year 1. Every failure on the health bar is hunger deaths after year 1 (1–5 a run).

### 6. Cost

Warm-up (reference town, one imagined year, 120 people): 54 s, against 59 s in round 13. The reduced gate took 1,342
CPU-seconds of wall time over its three streams against 1,223 (+10%; other runs shared the machine part of the time).
Two imagined years take 107–220 s to warm up.

### 7. Tests and builds

- Full suite (release, 3 threads): **54 min**. 137 failed, **the same set as rounds 11 and 13**. Nothing new fails
  and nothing was changed in a test.
- tests/town.rs passes 3 of 3, including `a_save_carries_on_as_the_town_would_have`.
  `looks_ahead_alike_and_carries_on_after_a_save` and `a_tenfold_purse_is_valued_as_it_was` pass.
- Key npu tests:
  - test 3 (restated) passes: 0.46 of the frost's need held, 13.4 times it from the land, 0.934 fed through the
    frost;
  - test 4 passes: a unit of osk is worth 0.159 to an empty larder and 8.8e-4 to a year's; with a month in store,
    1.58e-2 a week before the frost and 6.6e-3 a week into the long light;
  - `the_futures_leave_persistence_and_drawdown` fails ("only 0 wants measured"), as in rounds 11 and 13.
- tests/health.rs is `#[ignore]`d as before. Its `verdict` calls now judge bands by the health bar: this is the
  user's change to the gate, not a loosened test.
- The wasm build is clean, and the server tests are 7/10 as before.

### 8. Lines

| file | before | after | why |
|---|---|---|---|
| npu/mod.rs | 1,351 | 1,385 | `uses_of`, `note_use`, `fold_uses`, `via`; the coefficient-chosen use removed |
| health.rs | 567 | 672 | the body readings and the health bar (gate, not decision code) |
| bin/run.rs | 2,149 | 2,158 | both verdicts, the body table, `--show deaths` |
| life/acts.rs | 429 | 430 | noting a use |
| life/mod.rs, economy/produce.rs | 1,007, 243 | unchanged | noting a use, on the same line |

Decision code grows by 35 lines this round.

## 26. Round 15: why people with food in the house starved; meals end at fullness; the peril of wasting

Work from d8e0de7. **What is committed:**
1. A meal ends at fullness, not at one customary helping (`plan::portion`, `plan::helping`, `acts`).
2. The value function has a second body feature, the **peril**: how near death by want a person stands
   (`npu::peril_level`, `body::days_left`). The round-14 reserve feature stays beside it.
3. A fall in sustenance past the empty stomach is valued as drawn from the body (`npu::want_worth`).

No new number enters decision code. The peril's shape (one over one more than days left) is a basis function. Its
weight is fitted by the futures like every other coefficient.

### 1. Correction to round 14: the "sick" were hungry, not ill

The `sick` column of `--show unfed` counts `want_rate(Sustenance) > 1.05`. That is a raised appetite: the refeeding
drive of a wasted body times the need of hard work. It is not illness. Of the 23 hunger deaths traced below, the
dead had about 0 days of illness in their last 30 days. Their low health (H about 0–7) came from wasting, which slows
mending (`body::nourished`). Round 14 reported that 91% of unfed person-days in seed 5 fell on "sick" people. Read
that as 91% on people with a raised appetite.

### 2. Diagnosis: the last 30 days of each hunger death

The trace was a temporary `HEALTH_DYING` diagnostic, since removed. For each person it logged a daily line for their
last 30 days and a slot trace for their last 3. It also logged, for the wasting, the planner's own ranking of options
(`life::explain`). It ran on round-14 code: seeds 5, 1 and 4 at 2 lucks, plus the reference town at 2 lucks. It
caught 23 deaths. Every one reached the wasting limit (0.40).

| cause | deaths | what the trace shows |
|---|---|---|
| (a) food in the house, person not eating enough | 15 | larder 1.3–28 days; they ate 0.08–0.46 of their draw; others in the house ate 0.84–1.0 |
| – working adults | 11 | worked 46–64 slots a day (12–16 h); appetite 2.4–3.4× plain; eat value/cost 1.1–12.6, so the larder's price did not stop them |
| – small children, and a mother with 7 days' illness | 4 | aged 1.0, 3.1 and 8.2; house larder up to 27.6 days |
| (b) the whole house without food | 8 | larder 0; everyone in the house ate about a third; 7 of them in one reference-town house |
| gifts or asking, either cause | 0 of 23 | no gift received and none refused in 30 days. Every neighbour's best gift scored below zero (−3e-5 to −8e-2), even beside houses holding 10–50 days |

**Why (a) happened.** Slot traces show a starving adult in a house holding 88–140 oho. They ate roasts at dawn until
sustenance reached about 30, then committed to keeping watch (8 slots) and tending (about 50 slots). Sustenance then
sat at 0 for about 50 slots a day while appetite ran 2.7× plain, so the unmet draw wasted the body. They ate about
5 roasts (about 70 points) against about 133 drawn.

Two faults combined:
- **The sitting.** A sitting ate at most one helping (14 points, 2 slots) whatever the hunger. To meet a draw of 270
  points a day would have taken 19 sittings. Re-asked mid-task, the planner ranked a roast first (1.3–3.6e-2 a slot
  against 0.5–2.5e-2). But one helping refilled only a fraction of the deficit before the next long task began.
- **The value.** The round-14 reserve feature, `lv(days lost)`, is steepest by a well-fed body and flat by a
  starving one: 20 and 52 days lost look nearly the same. So a point of sustenance at 0 was worth only 5–7e-3 to the
  dying, against about 4e-2 for a point of health. The futures do see death, but a feature that cannot tell near
  death from moderately thin cannot carry it.

The self-fulfilling loop the coordinator asked about ("they expect to die, so food is worth little") is this flatness.
It is not low expected survival: the fitted reserve coefficient was positive throughout (6–9).

### 3. What was tried

Reduced gate: seeds 1, 4, 5, 7 and reference, 2 lucks each, 120 people, 1092 days. "Hunger y2+" counts hunger deaths
of all deaths after year 1. "Lean loss" is the largest median lean-season weight loss of any town in years 2+.

| variant | mean fed | min | hunger | y1 mean/min | y1 hunger | fed bar | health bar | hunger y2+ | lean loss | BMI p10 min | lowest pop |
|---|---|---|---|---|---|---|---|---|---|---|---|
| round 14 | .898 | .773 | 24 | .893/.803 | 4 | 2/10 | 2/10 | 20/99 | 1.1% | 20.4 | 105 |
| A: reserve as `days_level(days_left)` | .894 | .654 | 37 | .872/.664 | 9 | 4/10 | 3/10 | 28/107 | 2.0% | 19.1 | 99 |
| B: one reserve feature t/(1+t), t = days left + stomach | .805 | .356 | 17 | .742/.385 | 10 | 4/10 | 5/10 | 7/112 | 21.8% | 15.6 | 103 |
| C2: round 14 + each option charged for the state its time leaves | .889 | .587 | 103 | .813/.587 | 45 | 6/10 | 5/10 | 58/130 | 3.0% | 15.5 | 72 |
| D: reserve + peril + time charge | .877 | .529 | 9 | .866/.739 | 1 | 5/10 | 5/10 | 8/100 | 13.9% | 17.9 | 106 |
| P: reserve + peril | .875 | .502 | 8 | .875/.687 | 3 | 5/10 | 8/10 | 5/111 | 19.7% | 16.2 | 103 |
| M: round 14 + meals to fullness | .860 | .387 | 186 | .819/.387 | 79 | 3/10 | 2/10 | 107/172 | 16.8% | 15.8 | 36 |
| **Q: reserve + peril + meals to fullness (kept)** | **.949** | **.728** | **2** | **.930/.728** | **0** | **8/10** | **8/10** | **2/90** | 13.7% | 18.7 | 103 |
| G: Q + a gift valued by the recipient's body | .933 | .676 | 8 | .924/.739 | 0 | 7/10 | 9/10 | 8/124 | 32.1% | 15.1 | 100 |

What each variant showed:
- **The time charge (C2, D).** Each option was charged for the curvature of its wants' fall over its slots (a
  semi-Markov option's value). Under the round-14 reserve it made a healthy body's first day of loss cost about
  0.5 × the reserve coefficient. That priced long gathering trips out, and larders emptied (103 deaths). Removed.
- **Peril alone (P).** Deaths fell, but seed 5 traded deaths for thinness: lean loss 13–20% and fed .50–.55 in year 3.
  All the unfed there had a day or more of larder, and 81% of them ate three or more sittings. They still fell short of a 2.7× draw.
  That is the sitting fault.
- **Meals to fullness alone (M).** Seeds 4 and 5 starved: 151 deaths in seed 4, with 68 and 83 at its two lucks. I did
  not trace why. With the round-14 reserve alone nothing values staying away from the limit, and larger meals empty a
  larder faster.
- **Both (Q).** Both faults are addressed. Seed 5 went from .785 fed in year 3 to .99, with no hunger deaths.
- **The gift (G).** A gift was valued at the better of the recipient keeping it or eating it now (their body's reserve
  and peril). Seed 4 at luck 1 collapsed: 8 hunger deaths and 32% lean loss in year 3. Not kept.

### 4. Round 15 as committed (Q), per run

| town, luck | fed y1 / y2 / y3 | hunger deaths | health bar |
|---|---|---|---|
| seed 1, L1 | .993 / .973 / .991 | 0 | pass |
| seed 1, L2 | .986 / .962 / .983 | 0 | pass |
| seed 4, L1 | .728 / .795 / .869 | 1 (y3) | **fail**: lean loss 13.7% in y2; 1 of 10 deaths after y1 |
| seed 4, L2 | .794 / .880 / .899 | 0 | pass |
| seed 5, L1 | .949 / .956 / .996 | 0 | pass |
| seed 5, L2 | .969 / .979 / .993 | 0 | pass |
| seed 7, L1 | .958 / .996 / .982 | 0 | pass |
| seed 7, L2 | .970 / .991 / .985 | 0 | pass |
| reference, L1 | .988 / .987 / .970 | 1 (y2) | **fail**: 1 of 11 deaths after y1 |
| reference, L2 | .964 / .989 / .995 | 0 | pass |

**The two remaining hunger deaths.**
- **Reference, L1.** A girl of 8.5 in a house of four with an empty larder (cause b). The others in the house ate
  about half and were wasting 0.27–0.31. A neighbour held 10–14 days of larder. Every neighbour's best gift scored
  −1.5 to −2.8e-4, and no one asked or gave.
- **Seed 4, L1.** Seed 4 has a scarce first year: half the unfed had a bare larder at 13:00. In years 2–3, 93–95% of
  the unfed had a day or more of larder but worked 8 h or more. The traced run diverged, because the planner's
  explanation calls change its state, so this death was not traced.

**Worse than round 14.**
- Minimum fed is .728 against .773; year 1 minimum is .728 against .803. Both are seed 4 at luck 1.
- The largest lean loss is 13.7% against 1.1%, and BMI p10 minimum is 18.7 against 20.4. Both are seed 4 at luck 1,
  year 2.
- The lowest population is 103 against 105.
- The mean run takes 339 s against 260 s for round 14. I did not separate the cause: populations stay larger, and the
  runs shared the machine differently.

**Unsettled.**
- *The peril coefficient is unstable.* In P's monthly fits on seed 5 the reserve coefficient ran 0–16 and the peril
  coefficient −0.1 to −800. Behaviour is good on average, but a fit that swings by orders of magnitude is a weak
  basis. More futures of thin bodies, or a prior on the body terms, may be needed.
- *Gifts and asking never rescue a starving house.* In every trace, each neighbour scored the gift below zero. Valuing
  a gift by the recipient's body (G) did not help on balance. Cause (b) is left: the reference-town death.
- *Hunger deaths after year 1 fell from 20 to 2, not to zero.* That is about one per 1,600 person-years. The user's bar
  is at most about one per 2,000. Each town that has a death fails its own 2% test, because a 3-year, 120-person
  town has only about 10 deaths.

## 27. Round 16: food handed between houses; steadier learned values

Work from 86aa9ca. **What is committed:**
1. **A gift is valued by the recipient's own value function, eaten or kept** (`npu::gift_worth`). Food handed
   to a house holding none is worth to the recipient the better of two things. One is what it adds to their larder
   (`worth_in`, as before). The other is what eating it now does for their body (`eat_worth`: the sustenance it
   gives, with the reserve and the peril the value function puts on a wasting body). A house that still holds food
   eats from its own larder before it eats a gift, so there the gift is worth only what it adds to the larder.
   Each helping in the same hand is valued at the margin left by the ones before it (`had`), so the worth falls as
   the recipient is fed.
2. **People act on the fits averaged** (`Value::acted`, set in `npu::refit`). Each monthly look still fits the
   coefficients (`theta`) exactly as before. What people decide by is now the running average of those fits
   (Polyak–Ruppert averaging). Older fits count for less at the statistics' own forgetting rate,
   `1 − cadence/memory`. While warming up, the fit is used as it stands. The average restarts whenever the layout
   changes.
3. **A sharing report** (`health::share_day`, `share_line`; `LifeState::gifts`, not saved). For each year it
   gives: the helpings handed between houses and how many were asked for; the days of one person's need moved; and,
   on the day of each gift, how fed the giving and receiving houses were and how many days their larders held.

No new number enters decision code. The averaging rate is the one the statistics already forget at, derived from
two existing `Foresight` settings. No ability was missing: giving (`give_option`) and asking (`ask_option`) already
existed, and food could already move between houses.

### 1. The gift, term by term (round-15 code)

The giver weighs a gift as `feel × (worth to the recipient) − (cost to the giver's house)`, where
`feel = w_empathy(giver) × empathy_slope(giver→recipient) / (1 − w_empathy(recipient))`. The slope is
`aff^k / (1 + |s|)²`, where `s` is the closeness-weighted sum of how the giver's friends fare.

**Reference town, L1: the girl of 8.5 (person 97, house 29, empty larder).** Her best would-be giver was 119
(house 36, larder 10 days):

| term | value |
|---|---|
| giver's empathy weight | 0.050 |
| closeness 0.91, steepness k 0.62 → aff^k | 0.946 |
| friends' summed wellbeing s | −2.26 → slope 0.0889 |
| recipient's own empathy weight | 0.128 |
| **feel** | **5.07e-3** |
| recipient's worth, kept in the larder (one tull) | 2.6e-2 |
| recipient's worth, eaten now | 0.86, rising to 4.31 as death neared |
| giver's cost (one tull from 10 days' larder) | 3.7e-3 to 1.5e-2 |
| **v = feel × kept − cost** | **≈ −3.5e-3** |
| v with the eaten worth instead | +7e-4 to +5e-3 in her last days |

Other neighbours (house 30, 3.4 days' larder) had feel 5e-3 to 6e-3. In her own house, 95 had closeness 0.00 to
her and 96 had 0.07.

**Seed 4, L1: an adult of 40 (person 109, house 42, larder 2.5–4 days, cause (a) of §26: 48–66 slots of toil a day,
appetite about 3×).** Givers 45, 46 and 108 (aged 65, closeness 1.00) held 43–52 days of larder. Their feel was 3e-4
to 3.9e-3, because their friends' summed wellbeing was −6 to −8, which makes the slope 0.01–0.02. The recipient's
kept worth was 0.2–0.37 and the eaten worth 0.08–1.67. The giver's cost was 4–9e-2 even from 48 days of larder,
because seed 4's lean season makes stores dear. His housemate 111 had closeness 0.00 to him.

**For comparison, a parent feeding their own child** is not a gift: food in one house is one larder, and the
child's eating is the child's own choice against that larder (`plan::score_cand`). Parents carry no closeness to
their children in these traces, because kin closeness decays inside a house (0.98 a week in `tend_friendships`)
and these traces show it is not renewed by living together. That is why the house members above score
0.00–0.07.

**Why the sum was negative.**
1. **The recipient's gain was measured wrongly.** It was the gift's worth kept in the house larder, which is blind
   to a starving body. Eating now was worth 30–100 times as much.
2. **Feel is small.** The empathy part is bent as `s / (1 + |s|)`. Most people's own wellbeing is below zero, so
   the sum over friends is −2 to −8, and the slope falls by `(1 + |s|)²`: 10 to 80 times.
3. **Close kin are not close.** Closeness decays to about 0 within a house (see above).

**Why nobody asked.** `kin_with_food` offers asking only when the best giver would score the gift above zero. As
long as no one would give, no one asked. Asking is not broken; it mirrors giving.

**Correction to round 15.** Gifts did happen in general, just never to the dying. On round-15 code, seed 4 year 1
moved 26% of need between houses, with receivers holding more larder (20.5 days) than givers (9.6 days). The
reference town moved 0.15–1.1% of need, and seed 5 moved 0.39% in year 1, then none.

### 2. Why variant G made things worse

Round 15's G valued a gift as `max(kept, eaten now)` for any recipient. Tracing the gift log showed two faults.
- **The eaten worth did not fall per helping.** A gift goes into the larder, so the recipient's sustenance does
  not change as helpings are handed over. Every helping in a hand was scored as the first one, and
  `give_while_worth` handed up to 256 of them.
- **It applied to anyone momentarily hungry,** including members of well-stocked houses between meals.

The result was churn. Under the combined first try (G together with the other changes, g16a), 1.3 million
helpings moved in a year, 229–342% of need. Receivers held more larder than givers. Food went back and forth
between full houses and stopped moving with need. Fed fell to .732 and hunger deaths rose to 126.

Fixed G, as committed, has two parts. It values each helping at the margin (`had`), and it uses the eaten worth only
for a house with no food. Alone, without averaging (g16g), it gave 5 hunger deaths, 8/10, and moved up to 23% of
need in year 1. Receivers still held more larder than givers. It also lowered year-1 fed on seeds 4 and 5
(.761–.853), because the value function it reads still swung month to month. With averaging, both problems went
away (§27.7).

### 3. Variants tried and rejected

| variant | idea | result |
|---|---|---|
| empathy `s / (1 + Σ aff^k)` | a friend's hardship felt in full when others fare badly too | g16gb: 8 deaths, 7/10, min fed .577 |
| exploring thin bodies | a share `probe_share` of the futures' people start anywhere from well fed to the wasting limit, so the reserve and peril are learned from more than a handful | g16e: 213 deaths; seed 4 L1 population fell to 2 |
| shrinking toward the previous fit | the ridge pulls toward the old θ instead of zero (v1), with GCV on the residual (v2), or only in real looks (v3) | 100–233 deaths; year-1 collapses |
| averaging every fit, warm-up included (v1) | — | 40 deaths, 9/10 (seed 1's year 1) |
| **averaging only real looks (v2)** | — | **13 deaths, 9/10** |
| **v2 + fixed G** | — | **5 deaths, 10/10, 0 after year 1** |

The empathy rescaling was rejected on the evidence, even though the saturation it targets is real. Shrinkage toward
the previous fit fails because the first real looks after warm-up still need to move far. Pulling them back kept
people acting on warm-up values that underpriced stores.

### 4. Stability of the fits

`run npu <seed> 120 720` prints the median adult's coefficients as they act on them, every 30 days (24 fits). The
spread below is the median month-to-month change as a share of the median absolute value
(`scratchpad/npu/r16/stab.py`).

| coefficient | seed 5 before (range) | seed 5 after (range) | seed 4 before (range) | seed 4 after (range) |
|---|---|---|---|---|
| peril | 1.33 (−3379 to −6.9) | 0.32 (−578 to −42) | 2.49 (−639 to 0) | 0.08 (−367 to −148) |
| reserve | 0.64 (0 to 5.9) | 0.07 (0.89 to 4.64) | 0.51 (0 to 10.5) | 0.05 (0.40 to 2.39) |
| sustenance, linear | 1.33 | 0.00 | 1.00 | 0.00 |
| sustenance, deep | 0.84 | 0.09 | 0.76 | 0.06 |
| health | 0.38 | 0.06 | 0.65 | 0.05 |
| food in store | 0.29 (0 to 53) | 0.05 (5.3 to 29) | 0.39 (0.25 to 126) | 0.04 (4.4 to 80) |
| constant | 0.07 | 0.05 | 0.13 | 0.06 |

What is left of seed 5's peril range is a trend, not swings. Its peril coefficient sits near −40 to −150 in year 1
and climbs to −578 by day 720 as year-2 futures see more wasting. On seed 4 the peril is non-zero from the first
month. Under round 15 it stayed at 0 until the lean season of year 2.

### 5. Seed 4, L1

Round 15 saw the median adult lose 13.7% of body weight in the year-2 lean season. With averaging, the most any
year's median lost on seed 4 is 0.3% (0.1–0.3% in each year at both lucks), with BMI p10 21.0. This change fixes it.
The cause was the fit, not the land. Round 15's monthly fits put the peril at 0 and the stored-food coefficient as
low as 21 just before the lean season, so people neither stored nor ate against it. A month later they swung to
−639 and 126, too late. The average carries what earlier futures learned through the month when a fresh fit forgets
it.

Seed 4 still has its year-1 hunger death: one at L1 (none at L2) with fixed G, against 3 and 7 under averaging
alone. These are founding-year deaths, while the value function is still warming up.

### 6. Sharing volumes, as committed (g16gv)

| town, luck | year | helpings (asked) | % of need moved | givers ate / larder | receivers ate / larder |
|---|---|---|---|---|---|
| seed 1, L1 | 1 | 549 (134) | 0.40% | .99 / 10.6 d | .83 / 4.0 d |
| seed 1, L2 | 1 | 604 (87) | 0.46% | .99 / 7.9 d | .76 / 6.1 d |
| seed 1, L2 | 2 | 91 (91) | 0.07% | .99 / 21.6 d | 1.01 / 13.7 d |
| seed 4, L1 | 1 | 6 (0) | 0.00% | 1.00 / 13.4 d | .27 / 0.0 d |
| seed 4, L2 | 1 | 21 (0) | 0.02% | 1.00 / 13.6 d | .49 / 0.0 d |
| seeds 5, 7 | 1–3 | 0 | 0 | — | — |
| reference, L1 | 1 / 2 / 3 | 1363 / 1924 / 25 | 0.59 / 0.44 / 0.00% | .90–1.0 / 18–48 d | .73–1.0 / 13–31 d |
| reference, L2 | 1 | 75,229 (33,962) | 25.3% | .98 / 13.1 d | .99 / 18.3 d |
| reference, L2 | 2 / 3 | 2745 / 525 | 0.74 / 0.13% | 1.00 / 36–53 d | 1.00 / 21–35 d |

- **Gifts now reach the hungry.** On seed 4 and seed 1 the receiving houses ate .27–.83 of need on the day and held
  0–6 days, while givers ate .99–1.0 and held 8–14 days. No giver was stripped: in every row the givers' houses ate
  .90 or more.
- **The volume is small.** Where houses are fed, little moves. Real foragers share far more widely than this.
  Nothing here values the standing or the return a gift earns (Esteem, reciprocity). The futures would carry those
  only if the value function had a feature for them, and it has none.
- **Reference L2 year 1 is churn,** as in round 15's seed 4. It moved 25% of need, with receivers holding more
  larder (18.3 days) than givers (13.1). These gifts come from the kept-in-larder valuation between houses that
  both hold food, not from the new eaten valuation. Nobody went short by it, but it costs time and run time.

### 7. Numbers (reduced gate: seeds 1, 4, 5, 7 and the reference town, 2 lucks, 120 people, 3 years)

| variant | mean fed | min fed | hunger deaths | health bar | fed bar | year 1 fed (mean / min) | deaths after y1, hunger / all | largest lean loss | BMI p10 min | lowest pop | mean run time |
|---|---|---|---|---|---|---|---|---|---|---|---|
| round 15 (Q) | .949 | .728 | 2 | 8/10 | 8/10 | .930 / .728 | 2 / 90 | 13.7% | 18.7 | 103 | 339 s |
| averaging only (v2) | .981 | .867 | 13 | 9/10 | 9/10 | .971 / .867 | 3 / 68 | 0.1% | 21.0 | 106 | 340 s |
| **committed (v2 + G)** | **.979** | **.932** | **5** | **10/10** | **10/10** | **.967 / .932** | **0 / 68** | **0.1%** | **21.0** | **106** | **404 s** |

Per run, as committed (fed y1 / y2 / y3, hunger deaths):

| run | L1 | L2 |
|---|---|---|
| seed 1 | .962 / .999 / .997, 1 | .966 / .994 / .998, 3 |
| seed 4 | .957 / .953 / .964, 1 | .959 / .938 / .948, 0 |
| seed 5 | .935 / .956 / .998, 0 | .932 / .964 / .996, 0 |
| seed 7 | .998 / 1.000 / 1.000, 0 | .998 / 1.000 / 1.000, 0 |
| reference | .987 / 1.000 / 1.000, 0 | .978 / 1.000 / 1.000, 0 |

All 5 hunger deaths fall in year 1, and every run passes both bars. The target was 10/10 on the health bar with no
hunger deaths after year 1, and it is met on the reduced gate. It is not met on the full gate, where seed 9 fails
(§27.8).

### 8. The full gate

The reduced gate passed, so I ran the full gate once, as proposed in 16.5. Each run has 120 people, lasts 3 years,
and runs at 2 lucks:
- the 12 generated seeds (1, 4, 5, 7, 8, 9, 10, 12, 14, 15, 16, 17);
- the reference town;
- the bare shut and broke towns on seeds 1, 4 and 7.

For comparison, round 15 ran on the same eight added seeds, using the round-16 binary with every change off. Held-out
seeds 35–37 and fresh seeds 38+ were not run.

| | round 15 | round 16 |
|---|---|---|
| health bar (26 runs) | 19 / 26 | **24 / 26** |
| fed bar (26 runs) | 20 / 26 | 22 / 26 |
| hunger deaths, all years | 97 | 51 |
| hunger deaths after year 1 | 30 | 20, all on seed 9 |
| bare shut / broke, seeds 1, 4, 7 | — | 12 / 12; identical to the plain towns, since bands already hold no coin and no firm |

Per added seed (fed y1 / y3+, hunger deaths, final population; L1 then L2):

| seed | round 15 | round 16 |
|---|---|---|
| 8 | .965/.999, 0, 119 · .964/.998, 1, 118 (health fail) | .960/.996, 2, 113 · .975/.999, 1, 115 |
| 9 | .427/.460, 60, 53 · .455/.527, 31, 66 | **.692/.592, 18, 79 · .670/.502, 15, 78 (both fail)** |
| 10 | .900/.939, 1, 115 · .887/.982, 2, 115 | .944/.985, 1, 117 · .922/.987, 1, 114 |
| 12 | .995/1.0, 0, 127 · .986/1.0, 0, 127 | .996/1.0, 0, 125 · .974/1.0, 0, 121 |
| 14 | .986/1.0, 0, 113 · .996/1.0, 0, 118 | 1.0/1.0, 0, 114 · .999/1.0, 0, 117 |
| 15 | .997/1.0, 0, 111 · .997/.999, 0, 106 | .996/1.0, 0, 106 · .996/1.0, 0, 109 |
| 16 | .912/.989, 0, 109 · .936/.980, 0, 113 | .975/.996, 1, 108 · .964/.995, 2, 108 |
| 17 | .946/.777, 0, 114 · .967/.808, 0, 108 (both fail: lean loss up to 11.4%) | .939/.873, 0, 115 · .947/.891, 0, 111 (health pass, fed fail) |

**Seed 9 fails at both lucks.** It is much better than round 15: hunger deaths fall from 91 to 33 and the final
population rises from 53–66 to 78–79. Still, its median adult loses 28–30% of body weight in the year-2 lean season,
and the population falls below 90.
- The land is not the limit: it carries about 4,000 people a year (`carry 4021`).
- Its year has five seasons, and two of them, s2 and s3, are lean. Mean BMI falls from 21.0 to 16 in those seasons
  every year.
- It looks like seed 4's lean season in round 15, but longer. People do not store enough to carry them through two
  lean seasons.
- I did not trace it this round.

**Seed 17** fails only the fed bar: y3+ fed is .87–.89, with no hunger deaths and a lean loss of at most 4.2%. Bands
are judged by the health bar, which it passes.

**Run time:** 249–998 s a run. Seeds 12, 14 and 15 took 900–1000 s with three runs sharing the machine.

**Worse than averaging alone (v2):**
- Mean fed is .979 against .981.
- Year-1 fed on seeds 1 and 5 is .93–.97 against .99–1.0.

**Worse than round 15:**
- The mean run takes 404 s against 339 s (+19%), which I attribute mainly to reference L2's churn of 75 thousand
  helpings, each valued in full.
- Year-1 fed on seed 1 is .96 against .99.
- Seed 1 had 4 year-1 hunger deaths against none.

**Line counts this round:**

| module | before | after |
|---|---|---|
| `npu/mod.rs` | 1400 | 1438 |
| `life/errands.rs` | 658 | 662 |
| `life/wellbeing.rs` | 437 | 437 |

`npu/mod.rs` grows by 38: the averaged coefficients and the gift's eaten worth. Report code: `health.rs` +35,
`life/mod.rs` +4, `bin/run.rs` +2. Decision code grows by 42 lines this round.

**Unsettled.**
- *Kin closeness decays to nothing inside a house* (§27.9). Parents carry 0.00–0.07 closeness to their own children
  by year 3. A fix through time kept together was tried and not kept, because it lost ground in year 1.
- *The empathy part saturates.* With most people's own wellbeing below zero, `s / (1 + |s|)` makes one more
  friend's hardship nearly unfelt. The one alternative tried did worse. The fix may belong in how `own` wellbeing is
  centred, not in the bend.
- *Seed 9* (§27.8): a two-season lean, with 20 hunger deaths after year 1 across its two runs. Better than round 15,
  but failing.
- *Year-1 hunger deaths remain* (5 in 10 runs). They fall while the value function is warming up.
- *Larder-to-larder churn* (reference L2, year 1). It comes from the kept valuation between two stocked houses: each
  side values the same food differently, and both differences are measured. It is costly in run time but harms no one
  in these runs.
- *Sharing is thin* next to real foragers. Reciprocity and standing are not in the value function's features, so the
  futures cannot value them.

### 9. Closeness inside a house (asked for during the round; not kept)

**Why closeness decays inside a house.** Once a week, `life::tend_friendships` multiplies every tie by 0.98. Only
two things renew a tie:
- a visit to a friend at their home (`acts::end_practice`, 0.06 a visit, scaled by each side's sociability);
- `meet`, which adds acquaintance among others present at a place. It skips the person's own house on purpose.

Nothing done at home touches closeness. The codex has many practices kept "with those of the household who are
there" (`Company::Household`): meals, the evening with the household, tales, the fire. It also has the partner's
"lying together" (`Company::Partner`). None of these renews a tie. Food handed between houses doesn't either. Kinship
sets a tie only at the start:
- at birth, `demography::bond` sets parent and child to the parent's `Pref::Bond`;
- at founding, partners start at a random fondness;
- marriage sets no tie.

So the ties inside a house fade, while ties to kin in other houses, kept up by visits, stay high. A new report
(`health::close_week`, `close_line`) shows this. It reads mean closeness weekly over the reduced gate, as committed:

| tie | year 1 | year 2 | year 3 |
|---|---|---|---|
| parent → child, same house | 0.29–0.31 | 0.05–0.10 | 0.00–0.03 |
| partners | 0.25–0.34 | 0.06–0.12 | 0.01–0.05 |
| other housemates (not kin, not partners) | 0.00–0.10 | 0.00–0.16 | 0.00–0.09 |
| parent ↔ child in different houses | 0.58–0.96 | 0.41–0.97 | 0.31–0.81 |

**The fix tried.** The decay stays, balanced by what renews a tie, with no floor:
- time kept with the household in company renews the tie with each housemate present;
- time with one's partner renews that tie;
- food given or received when asked renews the tie between giver and receiver.

All three use the visit's rate and the same sociability scaling (`acts::befriend`). Two forms were tried:
- **C1:** each such sitting counts as a visit (0.06).
- **C2:** a household sitting counts in proportion to the company it gave, as a share of a full want (the practice's
  Company yield × the share done / 100). Partner time and food given count as a visit.

| | committed | C1 | C2 |
|---|---|---|---|
| parent → child, year 1 (year 3) | 0.30 (0.00–0.03) | 0.97–0.99 (0.98–1.00) | 0.68–0.96 (0.91–1.00) |
| partners, year 1 | 0.25–0.34 | 0.98–0.99 | 0.92–0.97 |
| other housemates, year 1 | 0.00–0.10 | 0.96–0.98 | 0.65–0.86 |
| mean fed / min | .979 / .932 | .968 / **.597** | .976 / .880 |
| hunger deaths (after year 1) | 5 (0) | 4 (1) | 9 (0) |
| health bar / fed bar | 10/10, 10/10 | 9/10, 9/10 | 10/10, 10/10 |
| year 1 fed, mean / min | .967 / .932 | .943 / .597 | .958 / .880 |

- **C1 saturates every tie in a house, unrelated housemates included, and seed 1 goes hungry.** Seed 1's year-1 fed
  falls to .597, .718, .950 and .864 at lucks 2, 3, 4 and 5, against .966–.989 as committed. The unfed in it had
  food at home: only 1% had a bare larder at 13:00, against 51% as committed. Yet 80% of them ate nothing that day.

  My reading is that each member of a close house counts the house's food at what it is worth to the others. The
  empathy part's fitted food coefficient carries the others' gain. No one's own utility gains from another member
  being fed, though, so each holds back. I did not prove this. C2 gives closeness nearly as high and does not show
  it.
- **C2 holds the health bar and has no hunger deaths after year 1, but loses ground in year 1.**
  - Seed 4's year-1 fed falls from .957/.959 to .880/.896, with 9 year-1 hunger deaths against 1. Mean fed is .976
    against .979.
  - Sharing changes. Seed 1 moves 2.4–2.9% of need between houses in year 1, against 0.4–0.5%, to receivers holding
    about 1 day of food. Receivers ate .75–.84 and givers .97–1.0.
  - The reference town's larder-to-larder churn is gone: 2,700–3,300 helpings in year 1 against 1,363 and 75,229.
  - On seed 4 L1, givers handed over 103 helpings from 2.4 days of larder and ate .87.

**Not kept.** By the round's rule a change stays only if fed is at least as good. Neither form meets it, so the
committed code has the report but not the fix. C2 is saved as a patch (`scratchpad/npu/r16/closeness_c2.patch`,
`life/acts.rs` and `life/errands.rs`) for the user to decide on. If it is wanted, seed 4's first year is what to look
at next. The 0.98 weekly decay and the 0.06 visit are world mechanics fixed by hand (§16's audit lists them). Neither
is derived from preferences. Only the steepness of caring (`Pref::Closeness`) and the start at birth (`Pref::Bond`)
are.

## 28. Round 17: closeness renewed at home; eating counts the hunger it spares

Work from d5cd91b. The user asked for the family closeness decay to be fixed, and §27.9's form C2 was adopted.
This round traced the year-1 losses that came with it and seed 9's second lean season. **What is committed:**

1. **Time at home renews ties** (`acts::end_practice`, form "C2a"). The weekly ×0.98 decay stays. Against it:
   - a practice kept with the household (`Company::Household`) brings each housemate present closer by the friend
     visit's amount (`KEPT`, the visit's 0.06 given a name), times the company the practice gave as a share of a
     full want (Company yield × share done / 100);
   - time with one's partner (`Company::Partner`) counts as a visit.

   Both are scaled by each side's sociability, as a visit is (`acts::befriend`). §27.9's C2 also renewed the tie
   when food was given or received between houses. That part is **dropped** (see §2 below).
2. **Eating counts the hunger it spares before the next meal** (`npu::spared`, used in `want_worth`). When food
   raises sustenance by `pts`, its worth now also counts the part of the fall until the person next eats that the
   meal keeps above zero. That part would otherwise have been drawn from the body's reserve. It is valued at the
   reserve and peril coefficients, as the body's own draw already is. The wait is how long it has been since the
   person last ate (their own `recent` practices). The fall rate is the codex's `want_fall` scaled by the person's
   own `want_rate`. No new number is involved.

Line counts: `life/acts.rs` +16 net (18 added, 2 removed), `npu/mod.rs` +17 net (18 added, 1 removed). No test
was changed.

### 1. The hold-back reading is refuted

§27.9 guessed that very close households hold back from their own food, each valuing it at its worth to the
others (the empathy part's fitted food coefficient). I measured this directly. For every person who was wasting
while their house held food, at 13:00, the diagnostic split the worth of eating one unit and the worth of keeping
it by wellbeing part.

| run | samples | empathy share of keep value (median / p90) | eat ÷ keep (median) | eat < keep |
|---|---|---|---|---|
| C1, seed 1 L2 (year-1 fed .597, reproduced) | 1168 | 4% / 7% | 1.78 | 1 in 3 |
| C2, seed 4 L1 | — | 9% | 2.4 | — |

The empathy part carries too little of the keep value to explain the losses. Most of the keep value is the
person's own: future sustenance, reserve and peril. **So the shared larder is not over-charged, and nothing in the
valuation was changed for it.** One person eating is still charged the house's own future need through the larder
features, which is the right charge: the others will eat from the same food.

### 2. Seed 4's first year under C2

**C2, L1: 7 hunger deaths.** All seven were children aged 2.8–9.2, in houses 42, 24 and 12. The larders in those
houses were bare (0–0.7 days) through the lean season. The adults in them were wasting too (weight .61–.88 of
normal), so these were not houses holding food back. Of the unfed at 13:00, 71% were in houses with bare larders.
Committed code (C0) shows the same pattern on that seed, but smaller: 5.2 unfed a day against 14.2.

Year-1 hunger deaths on seed 4 across five lucks:

| | L1 | L2 | L3 | L4 | L5 | year-1 fed |
|---|---|---|---|---|---|---|
| C0 (committed) | 1 | 0 | 2 | 2 | 3 | .940–.959 |
| C2 | 7 | 2 | 0 | 7 | 0 | .876–.944 |
| C2a (no gift ties), L1/L2/L4 | 3 | 5 | — | 5 | — | — |

With C2, the learned value coefficients over the first six months are 2–5 times C0's:

| coefficient | C2 | C0 |
|---|---|---|
| food | 12–32 | 4–9 |
| reserve | about 2 | 0.5–1.2 |
| peril | −290 to −400 | −150 to −290 |

The cause is that, once housemates are close, the empathy part carries their hunger. That makes the fit noisier
while it warms up. I could not prove the exact chain from that to more bare houses. The deaths are as variable as
the lucks: C2 ranges from 0 to 7.

**Why gift ties were dropped.** C2 + `spared` (variant F) and C2a + `spared` (variant E) differ only in whether a
gift renews the tie. F gave 15 hunger deaths in the reduced gate, E gave 5. My reading, not proven: a gift made the
receiving house closer to the giver, so the giver's empathy part carried the receiver's hunger, and the fits grew
noisier as they did with C2 above. Ten runs judge noisily, but the gap is threefold. Gifts still happen. They just do not, by themselves, make two houses closer.

### 3. Seed 9's second lean season

Seed 9 has two lean seasons out of five. Most ways of finding food yield a sixth of the plenty season's in
hengulu (days 73–172) and ehulu (172–232). Two ways, sele and shechar, still give 550–1200 kcal an hour. `forage 9`
says a worker needs 4.23 hours a day at least, against an ordinary 4.

A weekly trace of C2 on L1:
- **Year 1.** The town went into the lean seasons with 36 days of need stored. In the plenty season it had gathered
  only 4–8 slots (1–2 hours) per person-day. The larder fell to 2.6 days. A third of people had bare larders, and
  the 90th percentile of wasting reached 0.35.
- **Year 2.** The town went in with 43 days stored. Through both lean seasons the larder held 8–11 days, nobody's
  larder was bare, and gathering ran 20–23 slots per person-day. **Yet median adult wasting rose to 0.25.** The
  stores did not run out. People wasted with food in the house.

The 13:00 samples show why. Of 755 people wasting with food at home, 487 had empty stomachs (sustenance below 20).
At sustenance 0, eating beat keeping (0.21 against 0.085). By about 50, keeping beat eating (5.2e-2 against
8.7e-2). So people stopped eating at half-full. The body only regains weight past full: below full, the fall until
the next meal is drawn from the reserve. **The worth of eating did not count that draw.** It counted only the
sustenance level reached, and the reserve the meal itself gave once full.

`spared` adds the missing term. It is the part of the coming fall that the meal keeps off the body, valued as the
body's draw already is.

On seed 9 (full gate, two lucks) this cut hunger deaths from 18/15 (round 16) to 11/17, and raised population
from 79/78 to 94/86. Year-3+ fed went from .592/.502 to .648/.586. Seed 9 still fails.

### 4. The reduced gate

Seeds 1, 4, 5, 7 and the reference town, two lucks each, 120 people, three years:

| variant | mean fed | min fed | hunger deaths | after year 1 | health bar | year 1 mean / min / deaths |
|---|---|---|---|---|---|---|
| committed (C0) | .979 | .932 | 5 | 0 | 10/10 | .967 / .932 / 5 |
| C2 | .976 | .880 | 9 | 0 | 10/10 | .958 / .880 / 9 |
| **C2a + spared (E, committed now)** | .974 | .833 | **5** | **0** | **10/10** | .950 / .833 / 5 |
| C2 + spared (F) | .946 | .675 | 15 | 0 | 9/10 | .927 / .862 / 15 |

E was chosen by the round's rule. It holds 10/10 on the health bar and has no hunger deaths after year 1, with the
fewest year-1 deaths of the forms with closeness fixed. By the fed bar it holds 9/10: seed 5 L2 year 3 is .894.

Per run, E against C0 (year-1 fed / year-3+ fed, hunger deaths):

| | C0 | E |
|---|---|---|
| seed 1 | .962/.997 h1 · .966/.998 h3 | **.833**/.994 h2 · **.839**/.950 h0 |
| seed 4 | .957/.964 h1 · .959/.948 h0 | .929/.983 h1 · .934/.988 h2 |
| seed 5 | .935/.998 · .932/.996 | .987/1.000 · .986/**.894** |
| seed 7 | .998/1.000 · .998/1.000 | .998/1.000 · .998/1.000 |
| reference | .987/1.000 · .978/1.000 | .999/1.000 · .999/1.000 |

Seed 1's first year is the clearest loss, from .96 to .83. Seed 5's first year gains, as does the reference town.

**Closeness by tie, year 1 (year 3), the five gate towns:**

| tie | C0 | E |
|---|---|---|
| parent → child, same house | 0.29–0.31 (0.00–0.03) | 0.85–0.96 (0.92–1.00) |
| child → parent | 0.29–0.31 (0.00–0.03) | 0.86–0.97 (0.92–1.00) |
| partners | 0.25–0.34 (0.01–0.05) | 0.93–0.97 (0.88–0.98) |
| other housemates | 0.00–0.10 (0.00–0.09) | 0.71–0.88 (0.57–0.99) |
| parent ↔ child in other houses | 0.58–0.96 (0.31–0.82) | 0.67–0.96 (0.47–0.97) |

Over the full gate, year-3 parent → child closeness is 0.56–1.00 on every seed but seed 8 (0.39 and 0.22). I did not
trace why seed 8's ties fade.

**Food moved between houses (E), by year:**

| run | year 1 helpings (asked) | % of need moved | givers ate / larder | receivers ate / larder | later years |
|---|---|---|---|---|---|
| seed 1 L1 | 467 (235) | 0.35% | 1.00 / 2.4 d | 0.49 / 0.0 d | none |
| seed 1 L2 | 4,899 (329) | 3.68% | 0.77 / 5.1 d | 0.70 / 6.6 d | none |
| seed 4 L1 / L2 | 53 / 42 | 0.04% / 0.03% | 0.93 / 0.92 | 0.62 / 0.52 | none |
| seeds 5, 7 | 0 | — | — | — | none |
| reference L1 / L2 | 37 / 37 | 0.01% | 1.22 | 1.15 | year 2: 306 / 1,028 (0.10% / 0.33%), all fed 1.00 |
| seed 9 L1 / L2 | 1,152 / 334 | 0.64% / 0.01% | 0.95 / 1.00 | 0.60 / 0.99 | none |
| seed 36 L1 / L2 | 275 / 737 | 0.07% / 0.19% | 1.00 / 0.99 | 0.96 / 0.64 | L2 year 2: 265 |

Gifts go mostly in year 1, from fed houses to hungrier ones, and stop once the town is fed. Seed 1 L2 is the
exception: food moved between houses that both held some.

### 5. The full gate

All generated seeds, two lucks, 120 people, three years, judged by the health bar (the towns are bands). The
held-out seeds 35–37 were run for the first time. `--bare shut|broke` was not run: a band has no firms or coin, so
a bare town is the same town.

| seed | round 15 | round 16 | round 17 (E) | pass |
|---|---|---|---|---|
| 8 | .965/.999 h0 · .964/.998 h1 | .960/.996 h2 · .975/.999 h1 | 1.000/1.000 h0 · 1.000/1.000 h0, **pop 88** | 1/2 |
| 9 | .427/.460 h60 · .455/.527 h31 | .692/.592 h18 · .670/.502 h15 | .752/.648 h11 · .776/.586 h17 | 0/2 |
| 10 | .900/.939 h1 · .887/.982 h2 | .944/.985 h1 · .922/.987 h1 | .995/.993 h0 · .996/1.000 h0 | 2/2 |
| 12 | .995/1.000 · .986/1.000 | .996/1.000 · .974/1.000 | .999/1.000 · .998/1.000 | 2/2 |
| 14 | .986/1.000 · .996/1.000 | 1.000/1.000 · .999/1.000 | .999/1.000 · .999/1.000 | 2/2 |
| 15 | .997/1.000 · .997/.999 | .996/1.000 · .996/1.000 | .974/.998 · .987/1.000 | 2/2 |
| 16 | .912/.989 · .936/.980 | .975/.996 h1 · .964/.995 h2 | .966/.997 h0 · .970/.993 h1 | 2/2 |
| 17 | .946/.777 · .967/.808 | .939/.873 · .947/.891 | **.848**/.883 · .897/.855 | 1/2 |
| 35 (held out) | — | — | .502/.600 h108 · .503/.657 h103 | 0/2 |
| 36 (held out) | — | — | .987/1.000 · .975/1.000 | 2/2 |
| 37 (held out) | — | — | .996/1.000 · .977/1.000 | 2/2 |

Each cell is year-1 fed / year-3+ fed and hunger deaths, for L1 · L2. With the reduced gate, 26 of 32 runs pass: all 10 in the reduced
gate, 12 of 16 on seeds 8–17 (round 16: 14 of 16), and 4 of 6 held out. Year-1 fed rises
on seeds 8, 9, 10 and 12, and falls on 15 and 17.

- **Seed 35 collapses on committed code too.** Main (d5cd91b) gives year-1 fed .500/.505, 89/98 hunger deaths and
  population 27/18. The world is the harshest yet:
  - a 65-day season of plenty, then 91 days in which one food (vuthath, spoils at 6% a day) is plentiful;
  - then 208 days in which every way of finding food gives a fifth of plenty or less, except jelu (roast, 600–650
    kcal an hour, spoils at 9% a day). Jelu's keeping form, kuhuju, gives only 250–300 kcal an hour;
  - `forage 35` puts a worker's least hours at 5.72 a day, against an ordinary 4, and says the ordinary round does
    not feed the town.

  The first year loses 99 of 120 people (L1) to hunger by the lean season, under both codes. This is round 17's
  biggest failure, and it is not this round's change.
- **Seed 8 L2: 24 people died of a sickness (the keolot) in year 2.** It kills outright anyone whose health want
  falls to 0.5 or less from the dose it gives (`hazards::fall_sick`). No one went hungry: fed was 1.000. Round 16
  lost no one that year on the same seed and luck. Whether that is people's health tending under the new values
  or a different exposure, I did not trace.
- **Seed 17 L1 fails the health bar narrowly:** the median adult lost 6.6% of body weight in year 3's lean season,
  against a bar of 6%. There were no hunger deaths.

### 6. `food_is_worth_more_to_an_empty_larder_and_before_the_lean_season`

It **passes again** with this round's code, with no change to the test. In round 16 it failed: 3.2e-4 a week
before the frost against 7.7e-4 a week into the long light. That failure came from the warm-up fit, not from the
seasonal shape or the test's premise. A diagnostic run (`run npu 2 120 400 --town reference`) read the same person's
worth of a unit of osk, with a month in store, every 30 days:

| fit as of day | a week before the frost | a week into the long light | ratio |
|---|---|---|---|
| 1 (warm-up) | 2.33e-2 | 1.39e-2 | 1.7 |
| 31 | 1.60e-3 | 5.52e-4 | 2.9 |
| 91 | 1.41e-2 | 4.78e-3 | 2.9 |
| 181 | 1.14e-3 | 2.85e-4 | 4.0 |
| 271 | 1.16e-3 | 2.73e-4 | 4.2 |
| 391 | 5.14e-3 | 1.76e-3 | 2.9 |

Read by month, the worth climbs through the long light, peaks in its last month and falls through the frost. The
premise holds with gifts in place: a gift is valued at the recipient's margin, and it does not change what a house's
own stock is worth across the year. Round 16's reversal was a fit that had not settled (§27.8's warm-up noise). The
level moves by an order of magnitude from look to look while the ratio holds; that noise is the unsettled part.

### 7. Suite, save and wasm

Full suite (release, three threads): **175 passed, 137 failed**, against round 16's 174 and 138. No test fails that
passed in round 16. The one that recovered is the seasonal test above. `a_save_carries_on_as_the_town_would_have`
passes. The wasm build is clean, and the server tests give 7 pass and 3 fail, as before.

### 8. Not settled

- **Seed 35** collapses in year 1 under both codes (§5). It is the first harsh world among the held-out seeds, and
  the next thing to study.
- **Seed 9** still fails: 11 and 17 hunger deaths, year-3+ fed .59–.65, even with `spared`. The year-1 storing
  shortfall (36 days into a 160-day lean stretch) is unchanged.
- **Seed 1's first year falls to .83** (from .96 as committed) with closeness at home. In L2 it moves 3.7% of need
  between houses that both hold food.
- **Year-1 deaths are noisy across forms.** Variants E and F, which differ in one small mechanism, give 5 and 15
  deaths. Ten runs judge coarsely, and the year-1 fit is the noisiest part (the coefficients swing 2–5×).
- **Sharing stops after year 1** almost everywhere, including in towns with hungry years later (seed 9). Reciprocity
  and standing are still not features of the value function.
- The decay (×0.98 a week) and the visit (0.06) are still hand-set world mechanics (§16), now with a name (`KEPT`).

## 29. Round 18: one agreement, held by memory and reputation

Work from 4e254d3. The user chose how agreements are held: **memory and reputation**, with no courts or built-in
enforcement until laws create them. This round builds one general agreement and the memory that holds people to
it, and the three uses bands need: food lent to be given back, work for goods, and a roof shared for board. Firms,
money and law are not built. The old guest-and-board code in `housing` is deleted, not converted.

### 1. What is committed

`sim/src/agree.rs` (new) holds all of it.

1. **One agreement.** `Agreement { kind, by, to, due, good, qty }`: `by` owes `to` so much of a good on a day.
   Whatever the other side gave (food lent, a stint of work, a roof) was handed over when it was made. Kinds are
   only labels for reports (`Loan`, `Work`, `Roof`). Everything one person owes another of one good on one day is
   one promise (`owe` adds to an open one).
2. **Making one.** Each side agrees only if it raises its own expected NPU, by its own value function and beliefs.
   - *Food lent* (`lend_while_worth`, `best_loan`). Due at the start of the next season, a codex fact. The lender
     asks for the least return `r` that makes the loan worth their while: what the helping costs their house,
     against what they expect back (as far as they trust the borrower) and what they feel of the borrower's gain
     and of what paying back costs the borrower. A loan is made only if the borrower gains by it and **would keep**
     everything they would then owe the lender (keeping costs them no more than breaking, judged with their larder
     now). Any food repays a food loan, as much sustenance as the lender's house would get from what was owed,
     cheapest for the debtor first.
   - *Work for goods* (`help_offer`, `hire`, `helped`). Another house's head offers a stint of its gathering or
     cooking (the stint that house itself settled on) for food, handed over when the stint is done. The pay is as
     much of a food as the head would promise and the worker count on: keeping it costs the head no more than the
     stint is worth to them, nor more than breaking it would (the standing kept counted on both sides). The worker
     takes the offer worth most to them a slot, as far as they trust the head and feel for them.
   - *A roof for board* (`would_host`, `seek_host`, `roofs_morning`). A house sleeping rough asks to be taken in for
     board a week, in sustenance points, credible by the same rule; it is free where the host would take them in
     for nothing (then it is a gift).
3. **Keeping or breaking.** When a promise falls due (`settle`, each morning), the one who owes it hands over all,
   part or none of it, whichever is worth more to them: what handing it over costs their house and does for the
   other (as far as they feel for them), and how they would stand after. Breaking has no built-in penalty.
4. **Memory.** Each person keeps a `Record` of others: promises kept and broken (by the share) and gifts given,
   as seen (`own`) and as heard (`heard`). When two people keep company (`acts::befriend`), each hears what the
   other saw, taking it as far as they hold the teller close: `heard = max(heard, closeness × seen)`. What was
   only heard is not passed on.
5. **Trust and regard.** From a record:
   - trust = (kept + π) / (kept + broken + 1), with π the share of promises kept in the futures (rule of
     succession, `prior`);
   - regard = 2 (gifts + γ) / (gifts + broken + 1) − 1, with γ the share of gifts among gifts and breaks in the
     futures (`prior_good`).

   **Keeping a promise earns trust, not regard.** An earlier form let keeping raise regard; people then borrowed to
   farm esteem. A person's standing (`circle`) is the closeness-weighted mean of their friends' regard and trust of
   them. Regard enters esteem (`life::wellbeing`), so standing is a real utility part.
6. **The value function sees standing.** Two features are added to `npu`'s day features: the person's regard and
   trust in their circle. The futures move them by chance (an "explore standing" probe: a random friend remembers
   one more kept, broken or given) and fit their worth like any other feature. What keeping, breaking or giving is
   worth to someone (`standing_worth`) is the change in each friend's regard and trust of them, each friend
   weighted by closeness and seeing it as far as the wronged or helped person reaches them (gossip), valued at the
   person's own fitted coefficients. Nothing about standing is set by hand.
7. **Gifts carry standing.** The first helping of a gift brings the giver `gift_standing`; later helpings in the
   same hand do not (see §2, the gift loop).

The numbers in the new code are codex facts (season starts), the futures' own counts, and NaN guards.

### 2. What was tried and dropped

| run | design | pass | hunger deaths | town-year fed mean / min | year 1 fed mean / min, deaths | mean run |
|---|---|---|---|---|---|---|
| g17e | round 17 | 10/10 | 5 | .974 / .833 | .950 / .833, 5 | 327 s |
| g18a | B: debts as features | 6/10 | 20 | .973 / .916 | — | 464 s |
| g18b | A: standing only | 8/10 | 7 | .978 / .865 | .979 | 601 s |
| g18c | A + standing reached by gossip | **9/10** | **1** | .972 / .879 | **.980 / .947, 0** | 724 s |

(Reduced gate: seeds 1, 4, 5, 7 and the reference town, two lucks, three years, 120 people.)

- **First smoke: loan churn.** 31,000 loans, 851,000 helpings lent, 96% broken. Lenders believed promises the
  borrower would not keep. Fixed by the credibility check (2 above) and one promise per pair, good and day.
- **Most broken loans were "short":** the borrower did not hold the very good at due. Fixed by any-food repayment.
- **Variant B** gave the value function what a person owes and is owed (`owes`, `owed`, with debt probes), and
  valued a loan by those. The fitted coefficients swung by an order of magnitude from look to look (owes −4.8 to
  −31.8, owed +6.4 to +22.5 per year of need; trust 0.37 to 11.7). Loans were kept 0–12% of the time; the reference
  town lent 173% of its need in a year. 6/10 pass, 20 deaths. Dropped: what a promise owed is worth is already the
  goods it moves plus the standing it keeps, and the debts as features added noise without adding information.
- **The gift loop.** A tiny helping worth no sustenance earned standing again on every pass of the 256-pass gift
  loop, because the sustenance handed (`had`) stayed 0: 0.4–1 million gift hand-overs in the reference town, and
  seed 1 fell to .146 fed in one run. Fixed: standing comes with the first helping of a hand only.
- **Standing seen only by the wronged party** (g18b): seed 4 failed both lucks (y3+ fed .865, 3 and 4 deaths);
  loans broken 74% in year 1. Spreading the event to the breaker's friends as far as gossip would reach them
  (g18c) made a break cost what it costs in the circle, and the gate went from 8 to 9 passes.

### 3. Results on the reduced gate (g18c, the committed code)

**9 of 10 pass; 1 hunger death in 30 town-years; year 1 is better than round 17 (.980 against .950, no deaths
against 5).** The one failure is seed 4 L1: a sick 58.7-year-old in house 24 died of hunger on day 501. For weeks
that adult ate 0.1–0.25 of need while the house's children ate about 1.0. The larder was near empty and the house
owed 246 units, having borrowed. The same death happens without the gossip change (variant A), so it is not a
product of it. 84% of seed 4's unfed are sick people in houses with at least a day's larder: round 15's sick-eating
problem, not an agreements one. I have not fixed it.

**Agreements, summed over the 10 runs:**

| | made | fell due | kept | broken | lapsed |
|---|---|---|---|---|---|
| year 1, food lent | 34,640 | 33,800 | 23,246 | 10,554 (31%) | 787 |
| year 1, work for goods | 58,718 | 58,711 | 45,810 | 12,901 (22%) | 3 |
| year 1, roof for board | 1 | 1 | 1 | 0 | 0 |
| years 2–3, food lent | 22,077 | 21,793 | 8,307 | 13,486 (62%) | 330 |
| years 2–3, work for goods | 13,269 | 13,272 | 7,844 | 5,428 (41%) | 1 |
| years 2–3, roof for board | 34 | 34 | 32 | 2 (6%) | 0 |

**Breaking neither always nor never pays.** A third of loans are broken in year 1 and most in years 2–3; a fifth
to two-fifths of work pay is broken. Each break is a choice by the futures' prices, and the share moves with them.

**After a break** (mean over breaks):

| | breaks | wronged's trust in breaker | breaker's regard in circle, at once | 30 days on | known to |
|---|---|---|---|---|---|
| year 1 | 24,066 | .63 → .58 | +.71 → +.71 | +.64 | 75.7 people |
| years 2–3 | 18,954 | .55 → .53 | +.51 → +.51 | +.48 | 99.4 people |

One break moves the wronged party's trust by .02–.05 and the breaker's standing little at once. Over a month,
as word spreads, their regard falls by .03–.07.

**Standing at year end** (mean over runs; range across runs for the worths):

| year | regard mean / least | trusted | π (kept) | γ (good) | worth of regard | worth of trust |
|---|---|---|---|---|---|---|
| 1 | +.67 / −.22 | .64 | .61 | .79 | .50 (0.004–1.83) | .86 (0.08–2.65) |
| 2 | +.56 / −.34 | .61 | .58 | .72 | .33 (0.003–1.41) | .38 (0.02–1.18) |
| 3 | +.50 / −.40 | .60 | .57 | .66 | .17 (0.002–0.56) | .16 (0.01–0.51) |

Both worths are positive in every run and fall as the town learns that promises are often broken: the futures
find standing worth less where it buys less. They are noisy across runs (two orders of magnitude).

**Food moved between houses** (days of one person's need, summed over runs; "% of need" summed over run-years):

| why | year 1 | years 2–3 | from houses that ate / larder | to houses that ate / larder |
|---|---|---|---|---|
| gift | 16,654 (38%) | 4,462 (10%) | .93–1.00 / 18–20 d | .94–1.00 / 13–25 d |
| asked for | 3,246 (7.5%) | 667 (1.6%) | 1.00 / 34–46 d | .99 / 25 d |
| lent | 110,632 (254%) | 22,662 (52%) | 1.00 / 25–27 d | .99–1.00 / 23–68 d |
| paid for work | 182,601 (419%) | 15,926 (37%) | 1.00 / 42–53 d | 1.00 / 26–29 d |
| repaid | 32,374 (74%) | 9,075 (21%) | 1.00 / 21–32 d | 1.00 / 23–35 d |
| board | 0 | 12 | .98 / 30 d | .92 / 23 d |

Round 17 moved 197.5 days of need between houses in years 2–3, all gifts. Round 18 moves about 52,800, about 270
times as much, and gifts alone are 23 times round 17's. Givers, lenders, borrowers and receivers all ate about
their need on the days food moved; most of it moves between houses that both hold weeks of food. In seed 4, gifts
went mostly from well-stocked houses to well-stocked houses.

**Concern: work pay in year 1.** Pay for work is 419% of need summed over runs in year 1 (about 42% of need a
run), falling to about 2% a run-year later. In year 1 the boss's own gain in trust from paying is valued highly
(worth of trust .86), which inflates what they offer. As the worth of trust falls the pay falls. This is the
futures' price, not a rule, but it is high.

### 4. Cost

Mean run on the reduced gate went from 327 s (round 17) to 724 s (g18c), **2.2× slower**. Profiled by sampling:
the extra cost is valuing standing (`standing_worth`, a third of samples: each friend's regard and trust, for each
friend), and the planner pricing a loan from every kin and friend at every choice (`kin_with_food`).

Two exact speedups are committed; neither changes behaviour (bit-identical to g18c on seed 7 L1 over 400 days):
- `kin_with_food` bounds what each house could be worth (its best spare helping as a gift, plus the most a promise
  kept or broken could do for the borrower's standing, `loan_slack`) and looks at houses best-bound first, stopping
  when no bound can beat the best found;
- `standing_worths` values kept and broken in one pass over the friends.

Seed 7 L1, 400 days, three runs side by side: round 17 91 s, g18c code 208 s, committed code 186 s (2.0×).

### 5. Full gate

Seeds 7 (again, as a check of variance), 8, 9, 10, 12, 14–17 and the held-out 35–37; two lucks, three years, 120
people.

| seed | luck | r17 fed y1 / y3+ | r17 deaths | r17 pass | r18 fed y1 / y3+ | r18 deaths | r18 pass |
|---|---|---|---|---|---|---|---|
| 7 | 1 | 0.998 / 1.000 | 0 | 1 | 0.988 / 0.950 | 0 | 1 |
| 7 | 2 | 0.998 / 1.000 | 0 | 1 | 0.994 / 0.998 | 0 | 1 |
| 8 | 1 | 1.000 / 1.000 | 0 | 1 | 0.994 / 1.000 | 0 | 1 |
| 8 | 2 | 1.000 / 1.000 | 0 | 0 | 0.994 / 1.000 | 0 | 1 |
| 9 | 1 | 0.752 / 0.648 | 11 | 0 | 0.662 / 0.322 | 34 | 0 |
| 9 | 2 | 0.776 / 0.586 | 17 | 0 | 0.624 / 0.494 | 10 | 0 |
| 10 | 1 | 0.995 / 0.993 | 0 | 1 | 0.990 / 0.992 | 0 | 1 |
| 10 | 2 | 0.996 / 1.000 | 0 | 1 | 0.990 / 0.982 | 1 | 0 |
| 12 | 1 | 0.999 / 1.000 | 0 | 1 | 0.997 / 1.000 | 0 | 1 |
| 12 | 2 | 0.998 / 1.000 | 0 | 1 | 0.997 / 1.000 | 0 | 1 |
| 14 | 1 | 0.999 / 1.000 | 0 | 1 | 0.998 / 1.000 | 0 | 1 |
| 14 | 2 | 0.999 / 1.000 | 0 | 1 | 0.998 / 0.998 | 0 | 1 |
| 15 | 1 | 0.974 / 0.998 | 0 | 1 | 0.997 / 1.000 | 0 | 1 |
| 15 | 2 | 0.987 / 1.000 | 0 | 1 | 0.997 / 1.000 | 0 | 1 |
| 16 | 1 | 0.966 / 0.997 | 0 | 1 | 0.994 / 0.999 | 0 | 1 |
| 16 | 2 | 0.970 / 0.993 | 1 | 1 | 0.994 / 0.998 | 0 | 1 |
| 17 | 1 | 0.848 / 0.883 | 0 | 0 | 0.924 / 0.938 | 1 | 0 |
| 17 | 2 | 0.897 / 0.855 | 0 | 1 | 0.954 / 0.931 | 0 | 1 |
| 35 | 1 | 0.502 / 0.600 | 108 | 0 | 0.478 / 0.510 | 109 | 0 |
| 35 | 2 | 0.503 / 0.657 | 103 | 0 | 0.477 / 0.527 | 113 | 0 |
| 36 | 1 | 0.987 / 1.000 | 0 | 1 | 0.995 / 1.000 | 0 | 1 |
| 36 | 2 | 0.975 / 1.000 | 0 | 1 | 0.995 / 1.000 | 0 | 1 |
| 37 | 1 | 0.996 / 1.000 | 0 | 1 | 0.994 / 1.000 | 0 | 1 |
| 37 | 2 | 0.977 / 1.000 | 0 | 1 | 0.992 / 0.992 | 0 | 1 |

**18 of 24 pass, as in round 17**, but not the same 18: seed 8 L2 now passes (its population, cut by
sickness, ends at 98 instead of 88, inside the ±25% bar), seed 10 L2 now fails (one hunger death after year 1, a 98% fed town). Seed 17 is better fed in
both lucks (y3+ .93–.94 against .86–.88); L1 still fails, now on one hunger death. Year 1 is better fed on seeds
15, 16, 17, 36 and 37. Hunger deaths: 268 against 240.

**The harsh seeds are worse.** Seed 9: 34 and 10 deaths against 11 and 17; y3+ fed .32 and .49 against .65 and
.59, with the median adult losing a third of their weight in the lean season. Seed 35 collapses in year 1 under
both codes (109 and 113 deaths against 108 and 103). See §8.

Held-out seeds 36 and 37 pass in both lucks, better fed in year 1 than round 17 (.992–.995 against .975–.996).

Mean run time in the full gate 979 s against round 17's 418 s (2.3×; this gate ran beside a release build, so the
ratio is rough).

### 6. Suite, save and wasm

Full suite (release, three threads), no test changed. The run was cut off by a session restart in
`tests/research.rs`; research, town and worldgen were rerun on their own (results to follow in §30).
Of the test files that finished: **168 passed, 132 failed**. Against round 17 by name, one test newly fails and none
recover:

- `guests_live_in_their_hosts_house` (`tests/life.rs`). The stand-in town founds a household as guests. On the
  first morning `agree::roofs_morning` asks again whether the host will have them on board they would pay, and the
  answer is no, so they sleep rough; that evening `seek_host` finds them a host again after they have lain down
  elsewhere, so they sleep at the heart, not at the host's. The test encodes the old rule that a founded guest
  stays; the new rule re-decides it. Listed for the user; not changed.
- `guests_are_kept_as_long_as_the_hosts_will_have_them` (`tests/housing.rs`) failed in round 17 too; it now fails
  at line 156 instead of 150, since `would_host` returns board in points a week rather than a yes or no.

The slowest files ran 2–3 times longer than in round 17 (`tests/life.rs` 2,887 s against 1,023 s; the library's
own tests 1,031 s against 255 s, most of it `a_session_through_the_json_door`, which fails in both). The wasm build
is clean; the server tests give 7 pass and 3 fail, as before.

### 7. Other observations

- **Determinism.** Every run is deterministic, but a seed run alone (`HEALTH_LUCK=1`) and the same luck inside a
  two-luck run can differ: seed 7 L1 gave .996 and .998 year-1 fed. Seed 4 L1 matched. The imagined first year is
  shared between threads by a hash of the world (`imagine_year`); I did not trace whether that or something else
  is the cause, and did not check whether round 17 does the same.
- **Line counts** against 4e254d3: `agree.rs` +691 (new); `npu/mod.rs` +75; `life/errands.rs` +45;
  `life/mod.rs` +11; `life/tend.rs` +7; `types.rs` +7; `economy/produce.rs` +4; `engine.rs` +4; `life/acts.rs` +2;
  `life/plan.rs` +2; `life/wellbeing.rs` +1; `lib.rs` +1; `housing/seek.rs` −101; `housing/tenancy.rs` −11;
  `housing/value.rs` −10; `housing/mod.rs` −4. Reports: `health.rs` +74, `bin/run.rs` +4. The decision code grows
  by about 720 lines net: this round adds a mechanism and deletes only the old guest code.

### 8. Not settled

- **The bar is not met on the reduced gate**: 9 of 10, with one hunger death after year 1 (seed 4 L1, §3), a sick
  adult in an indebted house with a bare larder. It is round 15's sick-eating problem.
- **Seed 9 is worse.** Seed 9 L1 alone, two years, `--show unfed`, read in year 2:

  | | unfed a day (of people) | of the unfed: a day's food at home | sick | no meal today |
  |---|---|---|---|---|
  | round 17 | 34.6 of 106.7 | 84% | 87% | 50% |
  | round 18 | 61.1 of 103.3 | 84% | 93% | 60% |

  Nearly twice as many go unfed, and as before most of them have food at home and do not eat it. My reading, not
  tested: food held now has two more uses in the value function (lending it, and keeping one's word on what is
  owed at the next season's start), so keeping it is worth more against eating it through a long lean stretch.
  It needs the same trace that round 15 did for the sick.
- **Seed 35** collapses in year 1 under both codes.
- **Breaks are common after year 1** (62% of food loans, 41% of work pay). The futures price them as the choices
  people would make; the worth of standing falls as the town learns promises are often broken (§3), which is
  consistent, but whether it settles or keeps falling over a longer run is not measured.
- **Year-1 work pay is high** (§3) while the worth of trust is high.
- **Cost** is 2.0–2.3× round 17. The remaining extra cost is valuing standing for each friend of each friend.
- **Not built:** firms, money and law; agreements longer than a season; a borrower choosing the due day; any
  agreement between more than two people.
- Open from round 17 and not touched: seed 8's sickness deaths, the hand-set closeness decay and visit rates.

## 30. Round 19: deeds weighed by their worth, standing priced against what others would know anyway, the sick's reserve, agreements in any good

Work from 2598028. The round had three asks:

- find and fix the churn of goods between houses that both hold plenty;
- find why sick adults ate a tenth of their need beside well-fed children;
- make agreements, memory and standing general enough for richer economies.

**The bar is not met.** On the reduced gate 9 of 10 runs pass, with one hunger death after year 1 (seed 4 L2), the
same count as round 18. Years 2–3 are better fed (.987 against .969). Year 1 is worse (.942 against .980): the
reference town and seed 7 lose 7–15 points of fed in their first lean season.

### 1. Why goods churned between full houses

Round 18 moved, in year 1, about a quarter of a year's need as loans and two-fifths as work pay, per town, mostly
between houses holding weeks of food. All three causes found are in how standing was valued.

1. **Every deed counted the same.** A `Record` counted promises kept, promises broken and gifts by number.
   - A crumb promised and kept earned as much trust as a month's food.
   - A crumb given earned as much regard as a feast.
   - So many small deals paid in standing what one large deal did.
2. **Standing gained was counted afresh on every deal.**
   - The worth of a deed's standing (`standing_worth`) was a change, not a level, as it should be. It was the
     change in each of the doer's friends' regard and trust, each friend seeing the deed as far as they are close
     to the one it was done for.
   - But it was the change against what each friend had *seen* of the doer. Most of what friends know of someone
     they *hear* later, by gossip, whatever this deed does.
   - A traced case: person 62's own record of person 80 held 156 gifts. A friend close to 62 (0.96) held 0.005 of
     them. Every helping of 0.002 sustenance that 80 gave 62 was valued as fresh news to that friend: about ten
     times what the helping did for 62.
   - So the boss who paid highly for work, the lender and the giver each bought this phantom standing on every
     promise. In year 1 the futures priced standing high (worth of trust .86, up to 2.65), which made the pump large.
3. **The worker's side is valued correctly.**
   - What a stint does for the boss's house is what it makes less what it uses up, at the head's own margin
     (`help_offer`). The hired stint adds to the house's own work rather than replacing it (`tend::made` adds its
     output), so that is the right counterfactual.
   - The worker is the one who asks, so they offer the most the head would promise and keep, as a borrower offers
     the least a lender would take. The pay is the whole surplus, by the asker's rule, not by a fixed rule.
   - Part of round 18's large year-1 pay was real work: stints gathering food. In seed 7 L1, 9,867 stints in year 1
     under round 18 and 665 now (see §5).

Gifts between full houses were the same pump as (2): each hand added fresh regard among the giver's friends.

### 2. What changed in the valuations (`agree.rs`, `life/errands.rs`)

1. **Deeds weighed by their worth.**
   - A record now holds deeds in the utility of the one they were done for. `deed_value` is the gift worth of the
     goods to that person (`npu::gift_worth`), and nothing below zero.
   - Trust and regard keep their form, with the prior weighed in the same units:
     - trust = (kept + π·V) / (kept + broken + V)
     - regard = 2 (gifts + γ·V) / (gifts + broken + V) − 1
   - V (`agree::typical`) is a typical deed in the futures: the geometric mean of the worths of the deeds done
     there (`expect.deeds`, carried like the promise counts).
   - In a town where deeds are large, a small deed moves standing little, and the reverse. Nothing about its size
     is set by hand.
   - The arithmetic mean was tried first. A few large deeds put V near 2.6, so one break moved trust little and
     breaking became cheap.
   - The futures' standing probe notes one typical deed (`V`) rather than one count.
2. **Standing as a change against what others would come to know anyway** (`agree::Reach`).
   - For each of the doer's friends, the deed's effect is reckoned on what they would know of the doer through
     gossip in any case: `own + max(heard, s × (told + more))`.
     - `told` is what the one it was done for has seen of the doer.
     - `s` is how close the friend holds that person.
   - The one it was done for sees the deed directly.
   - A deed adds to standing only as far as it adds to what people would come to know.
   - In a 60-day seed-4 trace, gift hand-overs fell from about 30,000 to 36.
3. **One reckoning for every promise** (`Owing::cost`, replacing `owing_cost`, `keep_or_break` and `would_keep`).
   - Owing `qty` of a good costs the one who owes either of two things:
     - keeping it: the good handed over, less the standing kept;
     - breaking it: the standing lost.
   - They do whichever costs less. A promise is believed only as far as keeping it is worth their while.
   - Work pay and board are reckoned as if due now, in the good itself. Loans are reckoned as each side looks to
     the due day (`npu::outlook`).
4. **A hand of gifts earns standing once, for its whole worth.**
   - The loop counts what the hand has given so far, by its worth to the receiver (`given`).
   - It values the next helping's standing as the change from that.
   - Round 18 instead credited the first helping only, which was a rule.

No caps, quotas or need conditions were added to any trade.

### 3. The sick eat: the body's reserve as a share of what it can give

**Cause.** The value function's reserve feature was days of need lost, bent into 0..1 by d/(1+|d|).
- A day made up at 5 days' loss counted 1/36 of the first day.
- A wasting sick adult's own meal was therefore worth little against what the same food did for the children's
  first hunger.
- The sick ate 0.1–0.25 of need for weeks with food at home.

**Fix** (`npu::reserve_level`).
- The reserve is now measured as a share of all the body can give of itself before it cannot live: x = d/D.
  - D = `body::WASTED_LIMIT` / `body::waste_a_day(age)`, about 70 days for an adult and 34 for a small child: a
    body fact, not a weight.
- The level is linear in the loss: 0.5 (1 + x) below the full, so a day of loss made up counts alike however deep.
- Above the full it bends: 0.5 (1 + x/(1+x)).
- The level stays in 0..1. The nearness of death remains `peril_level`'s.

**Two other shapes were tried.**

| run | reserve shape | year 1 fed | hunger deaths |
|---|---|---|---|
| g19n (full reduced gate) | linear in days, unscaled | .925 mean, .667 min | 10 in year 1, 4 after |
| gate D (stopped after seeds 1, 4 and 5) | the old shape | .991–.998 | seed 4 L1 4, L2 3, both in year 2 |
| g19p (committed, full reduced gate) | scaled, as above | .942 mean, .837 min | 0 in year 1, 1 after |

- **Linear in days, unscaled (g19n).** The level reached −15 for the sick. Seed 5 L2 stopped stocking food:
  larders about 1 day, year-1 fed .667, 10 hunger deaths. The same seed is .998 under the old shape.
- **The old shape on x (single runs).** Seed 5 L2 1.000. Seed 4's early year 2 collapsed: .671 with 16 deaths in
  L1, .790 with 6 in L2.
- **The old shape with everything else from this round (gate D).** Year 1 is excellent, but seed 4 lost 4 (L1)
  and 3 (L2) to hunger in year 2, so both lucks fail.

**The sick in seed 4, `--show unfed`** (people unfed a day, and of them the share sick, and with at least a day's
food at home):

| | year 1 | year 2 | year 3 |
|---|---|---|---|
| round 18, L1 | 8.4 (sick .79, food .21) | 15.7 (.77, .63) | 15.1 (.84, .99) |
| now, L1 | 4.5 (.73, .41) | 8.8 (.88, .04) | 3.2 (.73, .36) |
| now, L2 | 4.7 (.73, .45) | 8.4 (.85, .24) | 7.8 (.92, .96) |

- The unfed are about halved.
- In seed 4 L2's year 3, 7.8 people a day still go unfed, 92% of them sick and 96% with food at home, and 60% of
  them ate nothing that day. **Sick eating is better but not fixed.**
- I did not trace that case. A sick person's need is drawn at their appetite (2–3× when wasting), so part of
  "unfed" is eating a normal day's food against a raised need. Part is eating nothing, which this fix does not
  explain.

### 4. Agreements in any good

**What assumed food, one good, two parties, houses or season starts, and what changed:**

| | round 18 | now |
|---|---|---|
| what can be lent or given (`errands::spare`) | inputs of practices that answer hunger | any good the house holds at one use of it or more (not a service) |
| loan repayment (`settle`, `basket`) | any food, by sustenance | anything the debtor's house holds, by its worth to the lender, cheapest to the debtor for its worth first |
| work pay | food the head's house holds | any good the head's house holds |
| board for a roof | sustenance points | the good of the guests' house worth most to the host's head (`board_good`), reckoned by its worth |
| memory | counts of deeds | deeds by their worth in utility (§2), so a tool lent and food lent weigh on one scale |
| a promise's worth (`Owing::cost`) | food-specific `owing_cost` | any good, as if due now or as each side looks to a day |
| kinds | labels | still labels, for reports only |
| due dates | the next season's start | the same (choosing was tried; §6) |
| `npu` due-day outlooks | one day | a list of days (`due_days`, `due_coefs`), ready for parties choosing among several |

**Not built:**
- **Several parties.** The plan is promises sharing a deal id, each leg valued by the party who owes it, made only
  if every party gains, kept or broken leg by leg, remembered leg by leg.
- **Firms as parties.** Standing attaches to persons. A firm's promise would be made by its head, or by a party
  type.
- **Money as an ordinary good.** Coin is `Holding::Coin`, not a codex good. `Owing::cost` and `basket` take goods.
  The valuations already take `Holding::Coin`, so the change is in those two functions.
- **Law-made enforcement.** It would enter as a further cost of breaking in `Owing::cost`, valued by the futures'
  measure of the sanction like any other.

**Run on richer codices** (one luck, 400 days, `--known all` founds the band knowing every technique of the
codex):

| town | year 1 fed | hunger deaths | made, by class (raw/material/consumable/durable/tool/service) | stints made |
|---|---|---|---|---|
| reference codex, all known | .958 | 0 | lent 1054/0/180/0/0/0; work 157/0/29/0/0/0 | raw 137, consumable 49 |
| generated seed 4, as founded | .963 | 0 | lent 777/0/295/639/0/0; work 871/0/47/244/0/0 | raw 1158, consumable 4 |
| generated seed 4, all known | .790 | 9 | lent 645/0/104/543/0/0; work 582/0/49/153/0/0 | raw 744, consumable 40 |

- **Durables are lent, given, repaid and paid for work** with no code for them: in generated seed 4, 4,309
  helpings of durables lent, 423 paid and 256 given in year 1.
- **No tool or craft good is ever made or traded,** in any town.
  - The cause is the planner, not agreements. Home production (`tend::weigh`) considers only goods that known
    practices use (inputs, kit, building stuff) or that the town's buyers want.
  - Nothing values a material by what it could be made into. A chain's middle goods are never made, so there is
    nothing to trade.
  - The fix is a derived value: a good is worth the best of what its recipes make of it, less their other inputs.
    It belongs to the planner, not to `agree`.
- **Knowing every technique cost seed 4 dearly** (.790 and 9 deaths against .963). I did not trace why.

**How the value function grows.**
- Features = 38 + the kit goods (a want's terms, the reserve, the peril, household make-up, the food and other
  stores, the two standing terms, and the seasonal harmonics).
- Measured: reference 40 (2 kits); generated seeds 61–69 (23–31 kits).
- It grows with the goods that serve as kit, not with all goods. Making every craft good a kit, or a derived
  value per good, would add one feature per good.
- The fit is a dense solve of dim² sums and an eigen-decomposition of dim³ per look. At 200 kit goods it would be
  about 30 times the work of today's 69.

**Per-decision cost.**
- Loans, gifts, work pay and board now loop over every good a house holds (`spare`, `basket`, `board_good`), each
  valued by the value function, for each friend considered.
- So per-decision cost grows as goods held × friends.
- In a sampled seed-4 run the time goes to `life::helpings` (`npu::good_worth_in` per good held), `Reach::of` and
  `best_loan`, under `plan::candidates`.

### 5. Results

**Reduced gate** (seeds 1, 4, 5, 7 and the reference town, two lucks, three years, 120 people):

| run | pass | hunger deaths after year 1 | year 1 fed mean / min (deaths) | years 2–3 fed mean / min | gate time |
|---|---|---|---|---|---|
| g18c, round 18 | 9/10 | 1 | .980 / .947 (0) | .969 / .879 | 3,699 s |
| g19n, reserve linear in days | 8/10 | 4 | .925 / .667 (10) | .986 / .927 | 4,584 s |
| **g19p, committed** | **9/10** | **1** | .942 / .837 (0) | **.987 / .927** | 5,335 s |

| seed, luck | round 18: y1 / y3+ fed, deaths, pass | now: y1 / y3+ fed, deaths, pass |
|---|---|---|
| 1 L1 | .982 / .990, 0, ✓ | 1.000 / 1.000, 0, ✓ |
| 1 L2 | .976 / .995, 0, ✓ | .999 / 1.000, 0, ✓ (population 92 of 121) |
| 4 L1 | .947 / .907, 1, ✗ | .963 / .973, 0, ✓ |
| 4 L2 | .955 / .879, 0, ✓ | .961 / .931, 1, ✗ |
| 5 L1 | .994 / .986, 0, ✓ | .956 / 1.000, 0, ✓ |
| 5 L2 | .988 / .999, 0, ✓ | .956 / 1.000, 0, ✓ |
| 7 L1 | .988 / .950, 0, ✓ | .837 / 1.000, 0, ✓ |
| 7 L2 | .994 / .998, 0, ✓ | .908 / 1.000, 0, ✓ |
| ref L1 | .991 / 1.000, 0, ✓ | .921 / 1.000, 0, ✓ |
| ref L2 | .989 / .990, 0, ✓ | .922 / .988, 0, ✓ |

- **Year 1.** Seed 7 L1 lost 15.6% of lean mass in its first lean season, with larders of about 2 days. Under
  round 18 its larders held 26–113 days.
- **Seed 1 L2's year 3.** 23 people died, none of hunger. Population ended at 92, inside the bar's ±25% only
  just. Births fell in seed 1 (5 and 7 a run against 18 and 24) and rose in the reference town (16 and 23 against 6
  and 11); not traced.

**Goods between houses** (summed over the 10 runs; "% of need" is summed over run-years; the from/to columns are
what the houses ate, as a share of need, and held, in days):

| why | round 18, year 1 | now, year 1 | round 18, years 2–3 | now, years 2–3 |
|---|---|---|---|---|
| gift | 38% (.93/18 d → .94/13 d) | 45% (.62/7 d → .61/6 d) | 10.5% (1.00/20 d → 1.00/25 d) | 2.5% (1.00/39 d → .98/26 d) |
| asked | 7.5% | 7.5% | 1.6% | 2.7% |
| lent | 254% (1.00/25 d → 1.00/68 d) | 167% (.97/15 d → .98/24 d) | 52% (1.00/27 d → .99/23 d) | 36% (1.00/23 d → .99/15 d) |
| paid for work | 419% (1.00/53 d → 1.00/29 d) | 195% (.84/20 d → .83/13 d) | 37% (1.00/42 d → 1.00/26 d) | 1.8% (1.00/48 d → .99/16 d) |
| repaid | 74% | 78% | 21% | 2.0% |

- Work pay and gifts between full houses have mostly gone.
- In year 1, gifts now pass between houses that are both short (they ate .6 of need). Each loses food to the
  other, which does no good.
- **Loans have not gone, and they are now mostly broken.**

**Agreements** (summed over runs):

| | made | broken |
|---|---|---|
| goods lent, year 1 | 9,009 (34,640) | 74% (31%) |
| goods lent, years 2–3 | 13,624 (22,077) | **98%** (62%) |
| work for goods, year 1 | 23,614 (58,718) | 35% (22%) |
| work for goods, years 2–3 | 2,152 (13,269) | 67% (41%) |

(Round 18 in brackets.) Trust in the town falls to .17 and mean regard to −.47 by year 3.

**Why loans are mostly broken.** At making, the borrower's check that they would keep values repayment in the good
itself, as each side looks to the due day. Its cost saturates at what the borrower holds of that good, while the
standing that keeping would bring grows with the promise. So a promise of 3–18 times the loan, sometimes several
hundred times, still looks worth keeping. Lenders price in their low trust (π .27–.31) by asking that much. At
settle the debt is paid by worth from everything the house holds, which costs 5–10 times more, so it is broken.
The loan is in effect a gift at a usurious rate nobody pays.

Two capacity checks were tried, so that nobody counts on more than the house could hand over:
- as if due now (variant h2): seed 4 year 1 .722 with 8 deaths;
- with the outlook and other debts (variant i): .711 with 23 deaths.

With loans checked, food stopped reaching the hungry. Empathy alone (`feel`) does not move enough food between
houses once the phantom standing is gone. Unsolved; see §7.

**Standing's worth is unstable.**
- The fitted worth of a unit of trust ranges 0.00–3.35 across runs in year 1 (mean 1.32), and regard 0.00–1.11.
- Across this round's variants the coefficients swung from 0.05 to 6.
- The probe is weak as an instrument: one friend notes one typical deed.

Full gate, run time and suite: §8.

### 6. What was tried and dropped

| variant | result |
|---|---|
| V as the arithmetic mean of deeds | V near 2.6; breaking became cheap |
| Parties choose the due day among season starts | 538% of need lent |
| Repayment net of other debts due that day (f) | 262% lent |
| Loans as if due now, with a capacity check (h2) | seed 4 y1 .722, 8 deaths |
| Outlook loans, capacity and other debts (i) | .711, 23 deaths; loans ran from poor to rich |
| Work pay by worth from the menu (j) | 35–87% of need paid; 272% lent on seed 1 |
| Wider standing probe (all friends note as much again as they knew) | everyone starved |
| Work pay and board repaid by worth from anything (m) | seed 1 .424, 48 deaths |
| Reserve linear in days, unscaled (g19n) | 8/10, 14 hunger deaths |
| Old reserve shape on the share of the body (single runs) | seed 4 y2 .671, 16 deaths |
| Old reserve shape with everything else (gate D, stopped) | seed 4 both lucks fail, 7 deaths in year 2 |

### 7. Not settled

- **The bar.** 9 of 10 pass, with one hunger death after year 1. Year 1 is worse in seed 7 and the reference town.
- **Loans** are mostly broken (98% after year 1). They act as gifts at a usurious rate nobody pays.
  - The credibility check does not mirror how a loan is settled.
  - Making it mirror settlement starves people, because nothing else moves enough food to the hungry.
  - The next step is probably to value giving more honestly: the empathy weights, and whether a house asks before
    it is empty. Then fix the loan check.
- **The sick** still go unfed in seed 4 L2's year 3 with food at home, after the reserve fix.
- **Standing's worth** is unstable between runs.
- **Run time is up** (about 1.4× round 18 on the reduced gate), not down. Lending and giving now loop over every
  good held. Hoisting the per-helping rebuilds out of the gift and loan loops gave identical results and no
  measurable speed-up.
- **Deep chains** never form (§4): a planner limit.
- **Births** moved a lot in seed 1 and the reference town (§5); not traced.

### 8. Full gate, suite, cost, lines

**Full gate** (12 seeds, two lucks, three years, 120 people), against round 18:

| seed | luck | round 18: y1 / y3+ fed, hunger deaths, pass | now |
|---|---|---|---|
| 7 | 1 | .988 / .950, 0, ✓ | .837 / 1.000, 0, ✓ |
| 7 | 2 | .994 / .998, 0, ✓ | .908 / 1.000, 0, ✓ |
| 8 | 1 | .994 / 1.000, 0, ✓ | 1.000 / 1.000, 0, ✓ |
| 8 | 2 | .994 / 1.000, 0, ✓ | 1.000 / 1.000, 0, ✗ (population 88 < 90, not hunger) |
| 9 | 1 | .662 / .322, 34, ✗ | .999 / .841, 3, ✗ |
| 9 | 2 | .624 / .494, 10, ✗ | .990 / .963, 0, ✗ (population 76) |
| 10 | 1 | .990 / .992, 0, ✓ | .999 / .992, 0, ✓ |
| 10 | 2 | .990 / .982, 1, ✗ | .999 / .988, 0, ✓ |
| 12 | 1, 2 | .997 / 1.000, 0, ✓ | .999 / 1.000, 0, ✓ |
| 14 | 1, 2 | .998 / .998–1.000, 0, ✓ | 1.000 / 1.000, 0, ✓ |
| 15 | 1, 2 | .997 / 1.000, 0, ✓ | .998 / 1.000, 0, ✓ |
| 16 | 1 | .994 / .999, 0, ✓ | .917 / .999, 0, ✓ |
| 16 | 2 | .994 / .998, 0, ✓ | .905 / 1.000, 0, ✓ |
| 17 | 1 | .924 / .938, 1, ✗ | .981 / .993, 0, ✓ |
| 17 | 2 | .954 / .931, 0, ✓ | .976 / .961, 0, ✓ |
| 35 | 1 | .478 / .510, 109, ✗ | .482 / .616, 77, ✗ |
| 35 | 2 | .477 / .527, 113, ✗ | .496 / .636, 73, ✗ |
| 36 | 1 | .995 / 1.000, 0, ✓ | 1.000 / .993, 0, ✓ |
| 36 | 2 | .995 / 1.000, 0, ✓ | .993 / .988, 0, ✓ |
| 37 | 1 | .994 / 1.000, 0, ✓ | .838 / 1.000, 0, ✓ |
| 37 | 2 | .992 / .992, 0, ✓ | .830 / 1.000, 2, ✓ |

**19 of 24 pass (round 18: 18). Hunger deaths 155 against 268.**
- Better: seed 17 passes in both lucks, seed 10 L2 passes, and seed 9 is far better fed (3 and 0 deaths against
  34 and 10). Seed 9 still fails: L1 on 3 deaths and the lean season, L2 on population (76, not hunger).
- Seed 35 still collapses in year 1 (73–77 deaths against 109–113).
- Worse: seed 8 L2 fails on population (88; its deaths are not hunger).
- Year 1 is worse in seeds 7, 16 and 37 (.83–.92 against .99). It is the same first-lean-season shortfall as in
  the reduced gate.

**Cost.**
- Full gate: 18,323 s of run time against 11,743 s (1.56×).
- Reduced gate: 1.44×.
- This round asked for run time to come down. It went up.

**Suite (2039b1e), cut short.**
- A session restart killed the suite during `tests/life.rs`. A rerun of the remaining files was stopped by me to
  free the machine for g19r.
- The files that finished were lib, budget, charters, codex, demography, economy, enforce, gov_institutions,
  health, housing and law, plus 10 of life's tests: 155 pass, 124 fail.
- Against round 18 by name, one test newly fails and none recover:
  `npu::tests::food_is_worth_more_to_an_empty_larder_and_before_the_lean_season`. That test found a real defect
  in the reserve shape, fixed in 78649c7 (§9).
- Not run: the rest of life, politics, public, research, town and worldgen.
- `tests/housing.rs` compiles only because `housing::would_host` keeps its numeric return (below).

**Wasm and server.** The wasm build is clean. The server tests give 7 pass and 3 fail, as before.

**API kept for the tests.**
- `housing::would_host` again returns the board a week as a number (now its worth to the host's head, nothing
  when free), as `tests/housing.rs` reads it.
- The terms themselves (which good, how much) are `agree::host_terms`.

**Lines against 2598028.**
- Decision code:
  - `agree.rs` 691 → 748;
  - `life/errands.rs` 707 → 697;
  - `npu/mod.rs` 1530 → 1553.
  - Net +70. The generalisation and the reach rule added more than the deleted debt reckonings saved.
- Reports: `health.rs` 812 → 848; `bin/run.rs` 2166 → 2170.


### 9. After the gate: the surplus side of the reserve

**What the gate showed.** The library test `npu::tests::food_is_worth_more_to_an_empty_larder_and_before_the_lean_season`
newly failed in the suite. With the committed reserve, a fresh reference town valued a unit of food at 0, both to
an empty larder and to a full one.

**What caused it.** I built the test with the reserve's shape switchable and ran it under four shapes:

| reserve shape | food, empty larder | food, a year's larder | the test |
|---|---|---|---|
| committed in 2039b1e (loss and surplus both as shares of the body's store) | 0 | 0 | fails |
| round 18's | 6.5e-2 | 2.1e-4 | passes |
| linear in days (g19n) | 5.0e-1 | 2.4e-4 | fails on the seasonal half |
| loss as a share; surplus in days, bending past a day | 2.7e-2 | 1.4e-4 | passes |

Counting the surplus as a share of a 70-day store made laying on fat nearly linear for weeks. The fit then gave
laying on the worth that food in the larder should have. That plausibly explains the year-1 shortfalls in seeds
7, 16, 37 and the reference town.

**What changed.** The reserve now counts a loss as a share of the body's store, linear in the loss, as before. It
counts a surplus in days of need, bending past a day, as in round 18 (`npu::reserve_level`).

The two halves have different slopes at the full: a day laid on counts about 70 times a day of loss made up, near
nothing. That is a kink, not a principle. I kept it because it is the shape that passed the test and the runs
below.

**Single runs, same luck as the gate, against the committed shape:**

| run | committed shape | this shape |
|---|---|---|
| seed 7 L1, 400 days | y1 .837, lean-season loss 15.6% | y1 1.000, no lean loss, larders 35–70 days |
| reference L1, 400 days | y1 .921 | y1 .990 |
| seed 4 L2, 3 years | .961 / .927 / .931, 1 hunger death, fails | .983 / .997 / .997, 0 deaths, passes |

Seed 4 L2 with `--show unfed`, unfed a day by year:

| | year 1 | year 2 | year 3 |
|---|---|---|---|
| this shape | 2.1 | 0.4 | 0.4 |
| committed shape | 4.7 | 8.4 | 7.8 |
| round 18 | 8.4 | 15.7 | 15.1 |

Of those still unfed, 86–96% are sick.

**Reduced gate on this shape (g19r, 78649c7): 10 of 10 pass, no hunger deaths at all.**

| run | pass | hunger deaths | year 1 fed mean / min | town-year fed mean / min | gate time |
|---|---|---|---|---|---|
| g18c, round 18 | 9/10 | 1 | .980 / .947 | .972 / .879 | 3,699 s |
| g19p, 2039b1e | 9/10 | 1 | .942 / .837 | .972 / .837 | 5,335 s |
| **g19r, 78649c7** | **10/10** | **0** | .978 / .908 | **.991 / .908** | 8,386 s |

Per run, year 1 / year 3+ fed:

| seed | L1 | L2 |
|---|---|---|
| 1 | .918 / 1.000 | .908 / 1.000 |
| 4 | .983 / .997 | .983 / .997 |
| 5 | .999 / 1.000 | .999 / 1.000 |
| 7 | 1.000 / 1.000 | 1.000 / 1.000 |
| ref | .990 / 1.000 | .997 / .976 |

- **Seed 1's year 1 is the weak spot** (.908 and .918 against .976 and .982 in round 18). Its unfed (about 10 a day)
  mostly ate no meal, with less than a day's food at home. Not traced.
- **Seed 4's sick:** 0.4–2.1 unfed a day, against round 18's 8–16. Of those still unfed, 85–96% are sick.
- **Run time is 2.3 times round 18's,** the slowest seed being seed 5 at 2,579 s. With fuller larders, every
  lending, giving and paying decision loops over more goods held.

**Goods between houses under g19r** (summed over runs, % of need summed over run-years; ate / larder from → to):

| why | round 18, year 1 | g19r, year 1 | round 18, years 2–3 | g19r, years 2–3 |
|---|---|---|---|---|
| gift | 38% (.93/18 d → .94/13 d) | 36% (.99/38 d → .99/41 d) | 10.5% | 2.3% |
| lent | 254% (1.00/25 d → 1.00/68 d) | 215% (1.01/14 d → 1.02/22 d) | 52% | 48% |
| paid for work | 419% | 215% | 37% | 2.6% |
| repaid | 74% | 61% | 21% | 4.1% |

Loans are broken 84% in year 1 and 96% after.

**What this says about the churn.**
- With larders full again, year-1 churn is largely back: gifts between full houses, loans, and work pay at half
  round 18's.
- The worth the futures put on regard in year 1 is very high and unstable (mean 3.6, range 0.015–22). That alone
  can drive giving between full houses.
- After year 1, work pay and gifts mostly go. Loans do not.
- So the reach fix (§2) removed one pump. The standing-worth estimate and the loan check (§5) are what remain.

**Not run on this shape:** the full gate and the suite. Those in §8 are for 2039b1e. There, the library test above
was the only new failure among the files that finished (lib, budget through law, part of life).
