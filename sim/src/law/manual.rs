//! The drafter's manual: the system prompt of the model that compiles plain
//! English into statutes, generated for this world. The fixed grammar (every
//! clause with its JSON shape, every variable of every scope) is followed by
//! worked examples written with this world's names and by the glossary of the
//! world itself. Everything here must match the serde shapes in `statute.rs`
//! and the mechanics of this module: the tests parse and validate every
//! example and check that every variable is documented.
use super::ctx::coins;
use super::*;
use crate::codex::{BuildingClass, GoodClass, Venue, ALL_BUILDING_CLASSES, ALL_CAPABILITIES, ALL_WANTS};
use crate::scope;
use std::fmt::Write;

/// One worked example in the manual: a whole statute, written with this world's names.
pub struct Example {
    /// The clause kind it shows (or "statute" for a statute of several clauses).
    pub kind: &'static str,
    /// What it shows.
    pub what: String,
    /// The statute as JSON.
    pub json: String,
}

// ------------------------------------------------------------- variables

/// What each variable of a scope means. A variable missing here is a gap in the manual (the tests look).
pub(crate) fn var_doc(scope: &str, name: &str) -> Option<&'static str> {
    Some(match (scope, name) {
        ("town", "hour") => "hour of the day, 0 to 24, fractional (21.5 = half past nine at night)",
        ("town", "weekday") => "day of the week, 0 to 6 (names in the glossary)",
        ("town", "weekday_name") => "the day's name",
        ("town", "day") => "days since the founding, from 1",
        ("town", "year") => "year, from 1 (a year is 364 days)",
        ("town", "day_of_year") => "1 to 364",
        ("town", "season") => "the season's name",
        ("town", "is_night") => "from 16 hours after the customary rising until it",
        ("town", "is_restday") => "a customary day of rest",
        ("town", "population") => "people living in the town",
        ("town", "adults") => "adults living in the town",
        ("town", "treasury") => "coins in the town's treasury",
        ("town", "median_wage") => "median wage, coins an hour",
        ("town", "median_wealth") => "median household wealth, coins",
        ("town", "median_income") => "median income, coins a day",
        ("town", "median_rent") => "median rent, coins a day",
        ("town", "cost_of_living") => "coins a day an adult needs to live plainly",
        ("town", "enforcers") => "enforcers engaged",
        ("town", "unemployment") => "share of adults with no engagement",
        ("town", "homeless") => "households sleeping rough",
        ("town", "traders_in") => "the outside traders are in town",
        ("town", "town") => "the town's name",
        ("town", "subject") => "the person an event befell (subject.age, subject.spouse...)",
        ("person", "id") => "the person's number",
        ("person", "name") => "given name",
        ("person", "surname") => "family name",
        ("person", "age") => "whole years",
        ("person", "sex") => "\"female\" or \"male\"",
        ("person", "is_child") => "under 16",
        ("person", "is_adult") => "16 or over",
        ("person", "is_elder") => "60 or over",
        ("person", "married") => "has a living spouse",
        ("person", "spouse") => "the spouse's number (null if none)",
        ("person", "children") => "children under 16 in their household",
        ("person", "household_size") => "people in their household",
        ("person", "money") => "household coin per adult",
        ("person", "wealth") => "household net worth per adult",
        ("person", "wealth_rank") => "household's rank by wealth (1 = richest)",
        ("person", "wealth_percentile") => "household's wealth percentile, 0-100",
        ("person", "income") => "usual income, coins a day",
        ("person", "wage") => "highest hourly wage among their engagements",
        ("person", "employed") => "holds at least one engagement",
        ("person", "engagements") => "how many engagements",
        ("person", "hours") => "hours worked a week",
        ("person", "job") => "what one who follows their main craft is called (a role in the glossary), or \"none\"",
        ("person", "employer_type") => "\"private\", \"coop\", \"agency\" or \"none\"",
        ("person", "is_owner") => "owns or runs a firm",
        ("person", "is_landlord") => "household lets dwellings to others",
        ("person", "owns_home") => "household owns its dwelling",
        ("person", "housing") => "\"owned\", \"leased\", \"guest\", \"nightly\" or \"rough\"",
        ("person", "homeless") => "household sleeps rough",
        ("person", "units_owned") => "dwellings, rooms and other units the household owns",
        ("person", "parcels_owned") => "plots the household owns",
        ("person", "deposits") => "deposits per adult",
        ("person", "debt") => "loans owed per adult",
        ("person", "education") => "0-1",
        ("person", "health") => "0-100",
        ("person", "convictions") => "times convicted",
        ("person", "is_enforcer") => "serves in a watch",
        ("person", "is_official") => "works for an agency or holds an office or seat",
        ("person", "immigrant") => "born elsewhere",
        ("person", "district") | ("person", "ward") => "the district they live in",
        ("person", "office") => "an office they hold (\"\" if none)",
        ("person", "jailed") => "in jail now",
        ("person", "sterile") => "barred from having children",
        ("person", "parents_alive") => "0-2",
        ("person", "siblings") => "brothers and sisters",
        ("person", "born_day") => "day of birth",
        ("person", "in_party") => "belongs to a party",
        ("person", "party") => "their party's name (\"\" if none)",
        ("person", "household") => "their household's number",
        ("person", "is_guest") => "household lodges with others as guests",
        ("person", "days_housed") => "days at their present lease or as guests",
        ("person", "amount") => "(levies only) the base being taxed",
        ("household", "id") => "the household's number",
        ("household", "name") => "its name",
        ("household", "size") => "members present",
        ("household", "adults") => "adult members",
        ("household", "children") => "members under 16",
        ("household", "money") => "coin to hand",
        ("household", "wealth") => "net worth",
        ("household", "wealth_rank") => "rank by wealth (1 = richest)",
        ("household", "wealth_percentile") => "0-100",
        ("household", "housing") => "as for a person",
        ("household", "district") => "where it lives",
        ("household", "units_owned") => "units it owns",
        ("household", "parcels_owned") => "plots it owns",
        ("household", "deposits") => "deposits",
        ("household", "debt") => "loans owed",
        ("household", "head") => "its head (head.age...)",
        ("firm", "id") => "the firm's number",
        ("firm", "name") => "its name",
        ("firm", "kind") => "\"private\", \"coop\" or \"agency\"",
        ("firm", "staff") => "people engaged",
        ("firm", "sites") => "premises",
        ("firm", "lines") => "recipes it runs",
        ("firm", "stations") => "work stations in use",
        ("firm", "cash") => "coin in its till",
        ("firm", "profit") => "usual daily profit",
        ("firm", "revenue") => "yesterday's takings",
        ("firm", "payroll") => "yesterday's wages",
        ("firm", "age_days") => "days since founded",
        ("firm", "district") => "district of its first premises",
        ("firm", "is_bank") => "takes deposits",
        ("firm", "is_agency") => "owned by the state",
        ("firm", "open") => "still trading",
        ("firm", "debt") => "loans it owes",
        ("firm", "owner") => "whoever answers for its principal owner (owner.age, owner.wealth...)",
        ("firm", "deposits") => "what its depositors are owed",
        ("firm", "reserve") => "cash over deposits owed (1000 if it owes none)",
        ("parcel", "id") => "the plot's number",
        ("parcel", "x") | ("parcel", "y") => "tile of its corner",
        ("parcel", "width") | ("parcel", "depth") => "tiles",
        ("parcel", "area") => "tiles",
        ("parcel", "district") => "its district",
        ("parcel", "owner_type") => "\"private\" (a household), \"firm\", \"state\" or \"none\"",
        ("parcel", "owner") => "whoever answers for its owner (owner.wealth...)",
        ("parcel", "land_value") => "what the bare land would fetch",
        ("parcel", "is_vacant") => "nothing stands on it",
        ("parcel", "building") => "type of building on it (\"none\")",
        ("parcel", "building_class") => "class of that building (\"none\")",
        ("parcel", "building_value") => "value of the building",
        ("parcel", "storeys") => "storeys of the building",
        ("parcel", "units") => "units in it",
        ("parcel", "vacant_units") => "units standing empty",
        ("parcel", "is_let") => "some unit is let",
        ("parcel", "condition") => "0-1",
        ("parcel", "zone") => "name of the zone binding it",
        ("parcel", "height") => "-1 (low, wet) to 1 (high)",
        ("parcel", "distance") => "tiles from the town's first crossing",
        ("parcel", "is_public") => "the state owns it",
        ("parcel", "firms") => "firms with premises on it",
        ("act", "action") => "the action's name",
        ("act", "good") => "the good bought, sold, made, consumed or stolen",
        ("act", "good_class") => "its class",
        ("act", "vice") => "how far the good or practice is a vice, 0-1",
        ("act", "recipe") => "the recipe being worked",
        ("act", "practice") => "the practice being done",
        ("act", "building") => "type of building being put up, else of the place",
        ("act", "skill") => "the craft worked or hired",
        ("act", "price") => "coins a unit; rent a day; interest rate a day",
        ("act", "quantity") => "units; for lend/borrow, the sum",
        ("act", "amount") => "price x quantity",
        ("act", "place") => "kind of place: building, square, green, street, gate, wilds",
        ("act", "place_name") => "the place's name",
        ("act", "place_type") => "building type of the place (else its kind)",
        ("act", "place_class") => "class of that building",
        ("act", "place_district") | ("act", "place_ward") => "district the act is done in",
        ("act", "place_owner") => "owner type of the place",
        ("act", "place_public") => "open to all",
        ("act", "hours_today") => "hours already worked today",
        ("act", "act_wage") => "hourly wage of the work or hire",
        ("act", "units_owned") => "(own_property) units held after the act",
        ("act", "share_of_market") => "(firms) share of yesterday's town sales of the good, 0-1",
        ("act", "property_value") => "value of the land and building concerned",
        ("act", "worker") | ("act", "subject") => "the other party: the hired, the spouse, the tenant, the official bribed (worker.age...)",
        ("act", "firm") => "the firm acting or dealt with (firm.staff, firm.is_bank...)",
        ("act", "parcel") => "the plot concerned (parcel.building_class...)",
        ("act", "is_rite") => "the practice is a rite",
        ("act", "outdoors") => "out of doors",
        ("place", "id") => "the place's number",
        ("place", "name") => "its name",
        ("place", "kind") => "building, square, green, street, gate or wilds",
        ("place", "type") => "its building type (else its kind)",
        ("place", "class") => "class of that building",
        ("place", "district") => "its district",
        ("place", "public") => "open to all",
        ("place", "outdoor") => "out of doors",
        ("place", "owner_type") => "who owns it",
        ("place", "people") => "people there now",
        ("district", "name") => "its name",
        ("district", "people") | ("district", "adults") | ("district", "households") => "how many live there",
        ("district", "land") => "tiles",
        ("district", "parcels") => "plots",
        ("district", "treasury") => "its treasury",
        _ => return None,
    })
}

fn table(out: &mut String, scope: &str, vars: &[&str]) {
    let parts: Vec<String> = vars.iter().map(|v| format!("`{v}` {}", var_doc(scope, v).unwrap_or("?"))).collect();
    out.push_str(&parts.join("; "));
    out.push_str(".\n");
}

// ------------------------------------------------------------- the grammar

const INTRO: &str = r#"# Drafting statutes

You turn a proposal in plain English into ONE statute: a JSON object that the simulation executes exactly as written. What cannot be expressed goes in `unmodeled`; choices you made go in `notes`. Talk with the proposer about what can and cannot be done before you answer, if the proposal is unclear. Names of goods, recipes, practices, crafts, building types, fields, discoveries, districts, offices and bodies are this world's own (see THE WORLD at the end): use them exactly. A name that exists nowhere is refused with the nearest real ones suggested.

Units: coins. Wages are coins an HOUR; salaries, stipends, budgets and rents are coins a DAY; interest is a rate a DAY; a year is 364 days (52 weeks), a week 7. Shares are fractions (0.15, or 15%).

## The statute

`{"title":..., "summary":(""), "text":(""), "jurisdiction":(""), "clauses":[...], "unmodeled":([]), "notes":("")}`

`jurisdiction` "" is the whole town, or a district's name: a district's statute binds acts done there and those who live there (and, for duties and levies on persons, only those who live there; people sleeping rough answer only to the town). Values in parentheses are defaults and may be left out. At most 32 clauses.

## Expressions

Conditions and amounts are short expressions: `age >= 60 && !employed`, `income > 20 ? 0.3 : 0.1`, `good == "name" && (hour >= 22 || hour < 5)`, `job in ["a", "b"]`, `has("licensed")`. Operators: `+ - * / %`, `== != < <= > >=`, `&& || !` (also `and or not`), `? :`, `in [..]`; `15%` is 0.15. Functions: min, max, abs, floor, ceil, round, sqrt, pow, clamp(x,lo,hi), if(c,a,b), contains, lower. Strings compare ignoring case. Something unknown (null) is neither more nor less than anything. Each field is read in one SCOPE, which says what variables exist there.

## Scopes

TOWN (every scope has these): "#;

const CLAUSES: &str = r#"
Not visible, by design: what anyone wants, believes or prefers - except through an assessment's rough official score.

## Clauses

Every clause is an object with `"type"`. ACT, PERSON etc. name the scope a field is read in.

### conduct - forbid or require an act
`{"type":"conduct","label":(""),"mode":("forbid")|"require","action":...,"who":("true") PERSON,"when":("true") ACT,"place":(""),"hours_per_week":(0),"sanction":({})}`
- Forbidden acts (each judged at the moment and place it is done, on whoever does it; a firm's acts are its manager's, with `firm.*`): `buy`, `sell`, `produce` (work a recipe; `good` is its main output), `consume`, `practise` (a practice), `build`, `let`, `lodge`, `lend`, `borrow` (`price` the daily rate, `quantity` the sum), `employ` (judged on the employer; `worker.*` the one hired), `work`, `be_outside`, `visit` (entering a place), `dwell`, `protest`, `own_property` (`units_owned` after the act; `share_of_market` for a firm), `emigrate`, `immigrate`, `have_child`, `marry`, `divorce` (`subject.*` the spouse), `steal`, `forage`, `bribe` (offering; `subject.*` the official), `take_bribe` (the official's side; `subject.*` the payer), `stand_for_office`, `petition`, `found_party`, `join_party`.
- Required (only): `attend_school`, `hold_job`, `public_labor` (set `hours_per_week`), `attend` (set `place`: a place's name, a building type, a class or a kind of place; `when` says when), `vote`, `inform`, and `practise` with `when: "practice == \"name\""` (a compulsory rite, lesson or cure). A child's duty is answered for by the head of their household.
- People weigh breaking a ban against the fine, the chance of being seen and reported, and their own sense of duty; some will. Out of doors acts are seen; behind doors, private; hiring, letting, lending, deeds, marriages and parties leave paper.
- `sanction`: `{"fine":("0") ACT,"jail_days":(0),"confiscate":(false),"exile":(false),"execute":(false),"sterilize":(false),"add_status":(""),"remove_status":(""),"collective":(false)}`. Choose a fine proportionate to a day's wage (see THE WORLD) and say so in `notes` if the proposal named none.
- A whole ban usually needs several clauses: forbid `sell`, `buy`, `produce` and `consume` of a good. A curfew: forbid `be_outside` when `is_night`. An eight-hour day: forbid `work` when `hours_today >= 8`. Antitrust: forbid a firm's `own_property`/`sell` when `share_of_market > 0.4`. Owning more than n dwellings: forbid `own_property` when `units_owned > n && parcel.building_class == "dwelling"`. A reserve requirement: forbid `lend` when `firm.is_bank && firm.cash - quantity < 0.2 * firm.deposits`.

### levy - a tax, fee, toll or tariff
`{"type":"levy","label":(""),"base":...,"rate":Expr,"who":("true"),"good":(""),"what":("true") ACT,"place":(""),"evasion_fine_multiple":(2),"evasion_jail_days":(0)}`
- `rate` is a FRACTION of the base, read per taxpayer with `amount` = the base; for `head`, `toll`, `vacancy` and `nuisance` it is COINS. Any schedule can be written: flat `0.1`; progressive `income > 30 ? 0.3 : 0.1`; regressive `max(0.02, 0.2 - wealth / 1000)`; marginal brackets with `effective(x, [thresholds], [rates])` (the tax on x under brackets, as a share of x) or `marginal(x, [thresholds], [rates])` (the tax itself).
- Bases and where each is taken: `income` (wages, profit, rent and interest together), `wage`, `profit`, `rent_income`, `interest` - withheld as each is paid; `amount` is the payment, `income` their usual income a day, so brackets are written on `income`: `"rate":"effective(income, [0, 10, 25], [0, 0.15, 0.35])"`. PERSON scope plus amount. `wealth` (net worth per adult), `land_value` (bare land owned: a Georgist tax), `building_value` (buildings owned), `head` (coins per person), `vacancy` (coins per empty dwelling or room) - weekly, from owners (PERSON scope of whoever answers for the owner). `sale` (from the seller, at each sale of `good`, "" = anything), `payroll` (from employers), `nuisance` (coins per unit of nuisance a firm's lines make, weekly), `firm_profit` (from each firm, on what it makes over its costs each day it makes a profit; `amount` is that day's profit) - FIRM scope plus amount. `import`, `export` (duty on `good` crossing with the outside traders: a tariff) - TOWN scope plus amount and good. `inheritance` (from an estate) - PERSON scope of the dead. `toll` (coins each time someone enters `place`: a place's name, a building type, a class or a kind of place such as "gate") - PERSON scope.
- `what` narrows sale, import, export and toll levies by the act (ACT scope): `share_of_market > 0.5`.
- People hide income, sellers keep second books, owners dodge the weekly levies; clerks audit weekly. A caught evader pays the tax plus `evasion_fine_multiple` times it.

### transfer - a payment from the treasury
`{"type":"transfer","label":(""),"amount":Expr PERSON,"period":("day")|"week"|"year"|"once","who":("true") PERSON,"shortfall":("prorate")|"arrears"}` - coins to each person matching `who`; a child's goes to the head of their household. When the treasury is short (after its own servants are paid) everyone gets the same share of what they are owed; `shortfall` says what becomes of the rest: "prorate", it is not owed; "arrears", it is owed and paid with later payments as funds allow while the statute stands.

### borrow - the treasury issues notes
`{"type":"borrow","label":(""),"limit":N,"rate":N,"term_weeks":(10),"lenders":(["residents","firms","banks"]) of "residents"|"firms"|"banks"|"jurisdictions","compulsory":(false),"on_shortfall":(true),"amount":(0),"period":("once"),"service":("first")|"last","on_default":("arrears")|"reschedule"|"partial"}` - the treasury may owe up to `limit` coins at once under it. It borrows when it cannot pay what falls due (`on_shortfall`, a week's worth at a time), and besides raises `amount` every `period` ("once": when enacted). `rate` is the most interest a day it may pay on what it owes: those who may lend each decide whether to, and at what rate, by their patience, their taste for risk, their trust in the government and what they can see of the treasury's record and debts (a treasury that has failed its lenders, or owes much against what it takes in, must offer more); it takes the cheapest offers. `compulsory`: a forced loan - all who may lend must, each in proportion to what they have beyond their needs, at exactly `rate`. Each note is repaid with its interest in equal weekly parts over `term_weeks`, paid before the treasury's other outlays (`service` "first") or from what is left after them ("last"). If it cannot pay what falls due: "arrears", the rest stays owed with interest and falls due again; "reschedule", the note is spread afresh over its full term; "partial", the rest is written off and the lenders lose it. Every failure costs the lenders' trust and raises what later lenders ask. A debt outlives the statute that raised it: repealing it stops new borrowing, not repayment.

### subsidy - the treasury pays part of a price
`{"type":"subsidy","label":(""),"target":...,"skill":(""),"fraction":("1") PERSON,"who":("true") PERSON}` - `target`: a good's name, or `rent`, `interest`, or `wage` (paid to the employer of matching workers; `skill` a craft, "" = any).

### price - a legal floor or ceiling
`{"type":"price","label":(""),"target":...,"skill":(""),"min":(""),"max":(""),"who":("true"),"sanction":({})}` - `target` as for subsidy; `min`/`max` in coins (a unit, an hour, a day's rent, a daily rate), PERSON scope of the buyer, worker, tenant or borrower plus `price`. Sellers, employers, landlords and lenders may break it off the books.

### status - a legal status and how it is gained and lost
`{"type":"status","name":snake_case,"description":(""),"gain":[...],"lose":[...]}` - a mark any PERSON expression tests with `has("name")`; it means what other clauses make it mean (a licence: forbid the act `who: "!has(\"licence\")"`). Gains: `{"by":"auto","when":Expr}`, `{"by":"purchase","fee":Expr,"who":("true")}` (bought only by those it pays), `{"by":"appoint","by_office":office or body,"count":(0)}`, `{"by":"lottery","pool":Expr,"count":N,"period":("once")}`, `{"by":"rank","score":Expr,"top":N,"pool":("true"),"period":("once")}` (a repeated draw or ranking replaces the last), `{"by":"birth"}`. Losses: `{"by":"when","when":Expr}`, `{"by":"after_days","days":N}`. At most 64 statuses in all.

### event - when something happens, or on a schedule, do things
`{"type":"event","label":(""),"trigger":...,"condition":("true") TOWN,"effects":[...]}`
- trigger `{"on":"schedule","period":"day"|"week"|"year"|"once","weekday":(0),"hour":(9)}` or `{"on":"event","event":"birth"|"death"|"marriage"|"coming_of_age"|"conviction"|"hire"|"immigration"|"election"|"enactment"|"eviction"|"closure"|"discovery"|"calamity"}`; the person it befalls is `subject` (none for discovery, calamity).
- effects: `{"do":"pay","from":PURSE,"to":PURSE,"amount":Expr}`; `{"do":"set_status","whom":SEL,"status":name,"on":(true)}`; `{"do":"punish","whom":SEL,"sanction":{..},"reason":("")}` (without trial); `{"do":"move_property","what":("land")|"firm","select":Expr,"to":RECIPIENT,"compensation":(0)}`; `{"do":"seat","office":name,"whom":SEL}`; `{"do":"swap_homes","a":SEL,"b":SEL}`; `{"do":"give","whom":SEL,"good":name,"quantity":Expr}` (bought at market by the treasury).
- PURSE: `{"party":"treasury"}`, `{"party":"subject"}`, `{"party":"holder","office":name}`, `{"party":"people",...SEL}`. SEL: `{"filter":("true"),"pick":("all")|"random"|"top"|"bottom"|"subject","by":(""),"n":(1)}`, PERSON scope (plus `subject.*` under an event).

### property - a one-off change of ownership
`{"type":"property","label":(""),"what":("land")|"firm","select":Expr,"to":RECIPIENT,"compensation":(0)}` - every plot (PARCEL scope; with what stands on it) or firm (FIRM scope) matching `select` passes on enactment. RECIPIENT: `{"to":"state"}` (a firm becomes an agency), `{"to":"person","id":N}`, `{"to":"occupants"}` (a firm to those who work in it as a co-operative; a dwelling to its household), `{"to":"auction"}`, `{"to":"landless"}`, `{"to":"people",...SEL}`. `compensation` is the share of value paid from the treasury. Owners who lose may refuse; it is then taken only if an enforcer will.

### zone - what may be built and done where
`{"type":"zone","name":...,"where":("true") PARCEL,"allow":([]),"forbid":([]),"max_storeys":(null),"max_units":(null),"min_lot":(null),"nuisance_max":(null)}` - `allow`/`forbid` list building classes (dwelling, lodging, works, ground, venue, store, hall, infra) or types; `nuisance_max` caps the nuisance of any recipe taken up there (each recipe's nuisance is in THE WORLD). Overlapping zones all bind. What stands is left standing. `near("dwelling", 6)` counts buildings of a class or type within so many tiles of a plot.

### districts - redraw the districts
`{"type":"districts","under":(""),"scheme":...}` - scheme `{"kind":"assign","rules":[[PARCEL Expr, district name], ...]}` (first match; new names create districts), `{"kind":"equal","count":N,"by":("people")|"adults"|"land"}` (compact, contiguous, equal), or `{"kind":"drawn","count":N,"favour":PERSON Expr}` (drawn to give those matching `favour` a majority in as many districts as can be: packing and cracking). Districts left empty are dissolved and their statutes lapse; bodies elected by district follow the new lines at their next election.

### agency - a body of the state with a mandate
`{"type":"agency","name":...,"tasks":[...],"budget":(0),"staff":(0),"wage":(0),"head":(""),"eligibility":("is_adult")}` - a firm owned by the jurisdiction; `budget` coins a day from the treasury into its till; `wage` an hour (0 = going wage); `head` an office that directs it. Tasks: `{"task":"upkeep","works":([])}`; `{"task":"operate","recipes":[names],"pricing":{"at":"free"|"cost"|"market"|"set","price":Expr}}`; `{"task":"build","building":(""),"count":(1),"where":("true")}`; `{"task":"stock","good":name,"target":N,"max_price":("")}`; `{"task":"distribute","good":name,"quantity":("1"),"who":("true")}`; `{"task":"lend","rate":R,"who":("true"),"limit":("")}`; `{"task":"bank","pays":(0)}`; `{"task":"enforce",...unit fields}`; `{"task":"clerk"}`; `{"task":"inspect"}`; `{"task":"research","subject":field or discovery}`; `{"task":"policy","mandate":{"keep":"prices","target":0.02}|{"keep":"employment","target":0.05}|{"keep":"peg","good":name,"price":N},"rate_min":(0),"rate_max":(0.01),"issue":(0)}` - a central bank: each week its `head` (the governor; required, with a lend task) reads what the bank can see - the yearly rise of a basket of prices, the share out of work, or the pegged good's price - against the mandate, and as they judge sets the daily rate the agency lends at (between the bounds; it pays half on deposits), issuing coin into its till or withdrawing it, up to `issue` a week. Its independence is its head's tenure: a long `term_days` and a hard `removal`. Staff unpaid leave; a watch is an agency that enforces.

### plan - a production order
`{"type":"plan","label":(""),"for":("true") FIRM,"good":name,"quota":Expr FIRM (units a week),"price":("") FIRM,"sanction":({})}` - each matching firm must deliver its quota, at `price` if set; a manager who falls short commits an offence on paper (FIRM scope plus `amount`, the shortfall, in the fine). With `agency` (operate, distribute) and `property` (firms to the state) a planned economy is written.

### office, body, procedure - the frame of government
- office `{"type":"office","name":...,"powers":([])  of "decree","command","pardon","judge","appoint","selection":({"by":"fixed"}),"term_days":(0 = life),"term_limit":(0),"salary":(0) a day,"eligibility":("is_adult"),"holder":("") ""|"player"|"keep"|"<person id>","removal":([STEP]),"removal_by":([PROPOSER]),"may_dissolve":([bodies]),"decree_matters":([MATTER]),"regent":("") ""|"kin"|office,"serves_with":("") body}`. `regent`: for a hereditary office, who holds it while the heir is a child ("kin" = the heir's nearest grown kin; else the holder of the office named); the heir takes it on coming of age. `serves_with`: a body each new election of which fills the office afresh (a prime minister each new parliament chooses: `{"by":"appointment","appointer":"Parliament"}`, removable by a vote of no confidence: `"removal":[{"step":"body","name":"Parliament"}]`).
- SELECTION: `{"by":"fixed"}`, `{"by":"election","method":("plurality"),"franchise":("is_adult"),"weight":("1"),"candidacy":("is_adult")}`, `{"by":"lottery","pool":..}`, `{"by":"heredity"}`, `{"by":"appointment","appointer":office or body,"consent":[body, share] (optional)}`, `{"by":"merit","score":..}`, `{"by":"cooptation"}`, `{"by":"auction"}`, `{"by":"force"}`, `{"by":"indirect","college":{"kind":"body","name":..} | {"kind":"districts","under":(""),"electors":DISTRICT Expr ("1"),"winner_take_all":(true),"method":("plurality")}}`, `{"by":"investiture","body":..,"majority":("absolute")|"simple"|"negative","attempts":(3),"fallback":("caretaker")|"dissolve"|"plurality","posts":([offices])}` (offices only: parliamentary government. Whenever the body is returned, or the office falls vacant, its parties form a coalition - the largest party's leader first, inviting the parties nearest in mind until it holds a majority of seats; each party weighs its share of the posts, shared by seats, against how near the coalition lies to its members - and the body votes to invest the formateur: absolute = more ayes than half its seats, simple = more ayes than noes, negative = not a majority of its seats against. Each failure passes the turn to the next largest party; after `attempts`: "caretaker" (the outgoing holder governs on; formation again in a week), "dissolve" (a fresh election), "plurality" (the most ayes wins). The `posts` are filled from the parties they fall to, and refilled from them while the coalition lasts; the office's term runs with the body's). Methods: plurality, runoff, ranked, approval, borda, or for bodies `"proportional"` / `{"proportional":{"formula":"dhondt"|"sainte_lague"|"largest_remainder","threshold":0.05,"waiver_seats":1,"open":false,"overhang":true}}`.
- body `{"type":"body","name":...,"seats":N,"selection":..,"term_days":..,"term_limit":..,"salary":..,"eligibility":..,"by_district":(false),"groups":([GROUP]),"removal":..,"removal_by":..}`; GROUP `{"name":(""),"seats":N,"selection":..,"constituency":{"kind":"at_large"} | {"kind":"each_district","under":(""),"seats_each":(1)} | {"kind":"named","districts":[..]} | {"kind":"apportioned","under":(""),"by":("people"),"min_each":(0),"single_member":(false)},"roll":("true") PERSON,"compensatory":(false) (list seats topping up the body),"classes":(0) (staggered),"reapportion_days":(0)}`.
- procedure `{"type":"procedure","constitutional":(false),"proposers":[PROPOSER],"steps":[STEP],"veto":({"office":..,"override_body":(""),"override_threshold":(0.667),"overrides":[[body, share], ..]}),"matters":([MATTER])}`. With `matters`, it is the procedure for bills any of whose clauses fall in those matters only (money bills: `[{"clause":"levy"},{"clause":"transfer"}]`; laws a council of elders must pass; a tax the people must approve), and the general procedure still governs the rest; a bill two such procedures cover follows the one enacted first; one with matters and no proposers or steps takes that special procedure away. PROPOSER `{"who":"office"|"body","name":..}` or `{"who":"initiative","franchise":..,"signatures":share}`. STEP `{"step":"assent","office":..}`, `{"step":"body","name":..,"threshold":(0.5)}`, `{"step":"referendum","franchise":..,"weight":..,"threshold":(0.5),"turnout":(0)}`, `{"step":"districts","under":(""),"share":0.75,"by":{"kind":"body","name":..}|{"kind":"referendum"}}`, `{"step":"chamber","name":..,"threshold":(0.5),"blocs":([PERSON Expr]),"overrides":([[body, share], ..])}` (a body's vote that must also carry among the voting members of each bloc - a concurrent majority, each community's veto - and whose rejection the `overrides` bodies may overrule in turn: an upper house the lower may overrule). MATTER `{"clause":kind or "any","about":("") an action, levy base or good}`.

### reserve - what banks must keep in their tills
`{"type":"reserve","label":(""),"ratio":Expr FIRM,"who":("true") FIRM}` - each bank matching `who` keeps at least `ratio` (a share, 0 to 1) of what it owes its depositors in coin, and lends none of it; where several bind, the highest. A bank is a firm for which `is_bank`.

### competence and right - what each level may do, and what none may
- `{"type":"competence","of":"" | district | "districts of <name>","matters":[MATTER],"exclusive":(false)}`: while any is in force, a level named in a non-exclusive one may legislate only on what it is granted; a matter granted exclusively belongs to its grantees alone; others keep the rest. The frame of government is always within competence. Statutes left outside lapse.
- `{"type":"right","name":..,"protects":{"kind":"conduct","action":..,"who":("true"),"when":("true")} | {"kind":"equal","by":[person variables or statuses]} | {"kind":"process","court":"jury"|"judge"|"bench"|"summary","max_fine":"10"} | {"kind":"property","compensation":1.0} | {"kind":"levy_cap","base":..,"max_rate":".."} | {"kind":"franchise","who":..}}`. A draft that offends a right in force is refused, saying which; a reviewing court may strike what is in force.

### suspend and lapse - emergency and temporary law
- `{"type":"suspend","statutes":[ids],"days":(0)}` - the named statutes in force bind nobody for `days` (0 = while this statute stands): what they require, forbid, levy, pay and protect (rights included) is set aside; the offices, bodies and agencies they set up stand. They bind again when it ends. It changes the frame of government (amended by the constitutional procedure, or a procedure for the matter `suspend`, or decreed).
- `{"type":"lapse","days":N}` - a sunset: the statute lapses N days after it comes into force; the offices and bodies it created are abolished with it (an emergency commissioner with decree powers, a temporary council).

### party and parties - parties by law
- `{"type":"party","name":..,"admits":("") PERSON,"leader":("") office,"organ":("") body}` - makes a party (or charters the existing one of that name): only those matching `admits` may join; the holder of `leader` leads it (and is enrolled); the members of `organ` order its list and choose its nominees (else its members do, by their regard). People still join and leave as they judge for themselves. A party the law makes stands while the statute does; repeal dissolves it.
- `{"type":"parties","min_members":(0),"min_days":(0),"ban":([names]),"only":([names]),"stand":("open")|"parties","vet":("") party}` - registration (a party smaller or younger may not put up candidates or lists; chartered parties excepted), parties banned, or the only lawful ones (`only`: all others dissolved, none founded - a one-party state names one); `stand` "parties": only registered parties' nominees stand, each party as many as there are seats; `vet`: a party whose organ must pass every candidate (its own nominees pass; others only if its judges think them of like mind). Founding and joining can also be forbidden as conduct (`found_party`, `join_party`). Parties otherwise split, merge, and pick their candidates and platform from their members by themselves.

### the rest
- `{"type":"court","mode":"summary"|"judge","office":..|"jury","size":N,"pool":..|"bench","body":..,"review":(false),"seats":(0)}` - how guilt is decided; `review` lets the court strike statutes that offend rights or competences.
- `{"type":"unit","name":..,"staff":N,"wage":(0),"fine_share":(0),"bounty":(0),"quota_per_week":(0),"quota_penalty":(0),"posts":("true") PLACE,"shift":("split")|"day"|"evening"|"night","mandate":([titles]),"commander":(""),"armed":(true),"eligibility":("is_adult")}` - a watch (an agency that enforces).
- `{"type":"instrument","kind":"informer_reward","share":..,"flat":..|"checkpoint","places":PLACE|"registry","of":"births"|"property"|"income"|"trade"|"residence"|"employment"|"lending"|"search","who":..,"per_week":..|"watchpost","places":..|"inspectors","count":N,"wage":(0),"on":(true)}` - inspectors watch officials: what catches bribery.
- `{"type":"clerks","count":N,"wage":(0)}` - registers, audits and assessments need clerks.
- `{"type":"assessment","name":snake_case,"measures":disposition,"who":("is_adult"),"period":("once"),"cost":(1),"sanction":{..}}` - clerks examine and record `score("name")` 0-1 (`tested("name")` if they have one); dispositions: comfort, leisure, wealth, family, community, autonomy, fairness, security, continuity, esteem, risk, patience, conformity, diligence, temperance, sociability. Never exact: dearer tests, better records and candour help. An untested person has no score.
- `{"type":"abolish","name":..}` an office, body, watch, agency or party; `{"type":"research","field":..,"per_day":N}` scholars in a field or at a discovery; `{"type":"public_works","label":(""),"jobs":N,"wage":(0),"project":("amenities")|"housing"|"none","who":("is_adult")}`; `{"type":"mint","amount":N,"period":("once")}` (creates money); `{"type":"repeal","statutes":[ids]}`; `{"type":"declaration","text":..,"rename_town":("")}`.
"#;

const OUTRO: &str = r#"
## Before you answer

- Every name must exist: this world's things from THE WORLD, variables from the scope lists, statuses defined by a status clause (here or in force), offices and bodies that exist or that this statute creates.
- Calibrate amounts to a day's wage. Say in `summary` what the clauses do, not what the proposal hopes for.
- Output the statute as a single JSON object and nothing else.
"#;

// ------------------------------------------------------------- examples

/// Names of this world the examples are written with, found by property.
struct Picks {
    vice: Option<String>,
    staple: Option<String>,
    staple_recipe: Option<String>,
    traded: Option<String>,
    craft: Option<String>,
    pastime: Option<String>,
    field: Option<String>,
    house: Option<String>,
    works_nuisance: Option<f32>,
    decree_office: Option<String>,
    district: Option<String>,
    town: String,
    centre_x: i32,
}

fn picks(w: &World) -> Picks {
    let c = &w.codex;
    let known_consumables: Vec<&crate::codex::GoodDef> = c.goods.iter().filter(|g| g.class == GoodClass::Consumable).collect();
    let vice = known_consumables.iter().filter(|g| g.vice > 0.0).max_by(|a, b| a.vice.partial_cmp(&b.vice).unwrap_or(std::cmp::Ordering::Equal)).or(known_consumables.first()).map(|g| g.name.clone());
    // A staple: the consumable most eaten for sustenance by known practices, made by a known recipe.
    let made = |g: GoodId| c.recipes.iter().find(|r| c.recipe_known(r.id) && r.outputs.first().is_some_and(|(o, _)| *o == g));
    let staple = c.practices.iter().filter(|p| c.practice_known(p.id) && p.yields.iter().any(|(wa, _)| *wa == crate::codex::Want::Sustenance))
        .flat_map(|p| p.inputs.iter().map(|(g, _)| *g)).find(|g| c.goods.get(g.ix()).is_some_and(|d| d.class == GoodClass::Consumable) && made(*g).is_some());
    let staple_recipe = staple.and_then(made).map(|r| r.name.clone());
    let traded = c.goods.iter().find(|g| g.tradeable && g.class != GoodClass::Service && g.class != GoodClass::Raw).or(c.goods.iter().find(|g| g.tradeable)).map(|g| g.name.clone());
    let craft = c.skills.iter().find(|s| s.id != c.common).map(|s| s.name.clone());
    let pastime = c.practices.iter().find(|p| c.practice_known(p.id) && p.yields.iter().any(|(wa, _)| *wa == crate::codex::Want::Diversion)).map(|p| p.name.clone());
    let field = c.fields.first().map(|f| f.name.clone());
    let house = c.buildings.get(c.landmarks.house.ix()).map(|b| b.name.clone());
    let mut noisy: Vec<f32> = c.recipes.iter().map(|r| c.nuisance_of(r.id)).filter(|n| *n > 0.0).collect();
    noisy.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let works_nuisance = noisy.get(noisy.len() / 2).copied().map(|n| (n * 100.0).floor() / 100.0);
    let decree_office = w.polity.offices.iter().find(|o| !o.abolished && o.def.powers.contains(&Power::Decree)).or(w.polity.offices.iter().find(|o| !o.abolished)).map(|o| o.def.name.clone());
    let district = w.polity.children(w.polity.town).first().map(|j| w.polity.jur_name(*j).to_string());
    Picks { vice, staple: staple.map(|g| c.goods[g.ix()].name.clone()), staple_recipe, traded, craft, pastime, field, house, works_nuisance, decree_office, district, town: w.polity.jur_name(w.polity.town).to_string(), centre_x: w.map.centre.0 }
}

fn q(s: &str) -> String { serde_json::to_string(s).unwrap_or_default() }

/// Every worked example in the manual, written with this world's names (those whose names this world cannot
/// supply are left out). Each is a whole statute that validates on the world it was written for.
pub fn manual_examples(w: &World) -> Vec<Example> {
    let p = picks(w);
    let mut out: Vec<Example> = Vec::new();
    let mut ex = |kind: &'static str, what: String, title: &str, clauses: &[String], jurisdiction: &str| {
        let json = format!("{{\"title\":{},\"jurisdiction\":{},\"clauses\":[{}]}}", q(title), q(jurisdiction), clauses.join(","));
        out.push(Example { kind, what, json });
    };
    let wage = w.day_wage().max(1.0);
    let fine = |days: f32| coins((wage * days).round().max(1.0));
    if let Some(v) = &p.vice {
        let when = q(&format!("good == {}", q(v)));
        ex("statute", format!("Prohibition of {v}: no making, selling, buying or using it"), "The Abstinence Act", &[
            format!(r#"{{"type":"conduct","action":"produce","when":{when},"sanction":{{"fine":"{}","confiscate":true}}}}"#, fine(5.0)),
            format!(r#"{{"type":"conduct","action":"sell","when":{when},"sanction":{{"fine":"{}","confiscate":true}}}}"#, fine(3.0)),
            format!(r#"{{"type":"conduct","action":"buy","when":{when},"sanction":{{"fine":"{}"}}}}"#, fine(1.0)),
            format!(r#"{{"type":"conduct","action":"consume","when":{when},"sanction":{{"fine":"{}"}}}}"#, fine(1.0)),
        ], "");
        ex("statute", format!("A licence to sell {v}, bought yearly, and a sales tax on it"), "The Licensing Act", &[
            r#"{"type":"status","name":"licensed_seller","description":"may sell it","gain":[{"by":"purchase","fee":"40","who":"is_adult"}],"lose":[{"by":"after_days","days":28},{"by":"when","when":"convictions > 2"}]}"#.to_string(),
            format!(r#"{{"type":"conduct","action":"sell","who":"!has(\"licensed_seller\")","when":{when},"sanction":{{"fine":"{}","confiscate":true}}}}"#, fine(4.0)),
            format!(r#"{{"type":"levy","base":"sale","good":{},"rate":"0.2"}}"#, q(v)),
        ], "");
    }
    ex("levy", "A progressive income tax in marginal brackets (on usual daily income)".into(), "The Income Tax Act", &[
        format!(r#"{{"type":"levy","label":"Income tax","base":"income","rate":"effective(income, [0, {}, {}], [0, 0.15, 0.35])","who":"is_adult"}}"#, coins(wage), coins(wage * 3.0)),
    ], "");
    ex("levy", "A land-value tax of 1% a week, and nothing on buildings".into(), "The Land Value Tax", &[r#"{"type":"levy","base":"land_value","rate":"0.01"}"#.to_string()], "");
    if let Some(t) = &p.traded { ex("levy", format!("A tariff of 30% on {t} brought in from outside"), "The Tariff Act", &[format!(r#"{{"type":"levy","base":"import","good":{},"rate":"0.3"}}"#, q(t))], ""); }
    ex("levy", "A toll of 1 coin at the gates, waived for those who live in town".into(), "The Gate Toll", &[r#"{"type":"levy","base":"toll","place":"gate","rate":"1","who":"homeless || immigrant"}"#.to_string()], "");
    ex("levy", "A head tax of 2 coins a week on every adult".into(), "The Poll Tax", &[r#"{"type":"levy","base":"head","rate":"2","who":"is_adult"}"#.to_string()], "");
    ex("levy", "Death duties on large estates".into(), "The Estates Act", &[format!(r#"{{"type":"levy","base":"inheritance","rate":"amount > {} ? 0.3 : 0"}}"#, coins(wage * 30.0))], "");
    ex("levy", "A charge on empty dwellings and on nuisance".into(), "The Vacancy and Nuisance Charges", &[r#"{"type":"levy","base":"vacancy","rate":"3"}"#.to_string(), r#"{"type":"levy","base":"nuisance","rate":"2"}"#.to_string()], "");
    ex("levy", "A tax of a fifth on firms' profits, a tenth for the small".into(), "The Profits Tax", &[r#"{"type":"levy","base":"firm_profit","rate":"staff >= 4 ? 0.2 : 0.1"}"#.to_string()], "");
    ex("reserve", "Banks to keep a quarter of their deposits in hand".into(), "The Sound Banking Act", &[r#"{"type":"reserve","ratio":"0.25"}"#.to_string()], "");
    ex("transfer", "An old-age pension and an allowance for large families".into(), "The Pensions Act", &[
        format!(r#"{{"type":"transfer","label":"Pension","amount":"{}","period":"day","who":"is_elder"}}"#, coins((wage * 0.5).max(1.0))),
        r#"{"type":"transfer","amount":"median_wage * 2","period":"week","who":"children >= 3"}"#.to_string(),
    ], "");
    if let Some(s) = &p.staple {
        ex("price", format!("A ceiling on the price of {s}, and a minimum wage"), "The Fair Prices Act", &[
            format!(r#"{{"type":"price","target":{},"max":"{}","sanction":{{"fine":"{}"}}}}"#, q(s), coins((w.codex.good_named(s).map(|g| w.codex.goods[g.ix()].base_price).unwrap_or(1.0) * 1.2 * 100.0).round() / 100.0), fine(2.0)),
            format!(r#"{{"type":"price","target":"wage","min":"{}","who":"is_adult","sanction":{{"fine":"{}"}}}}"#, coins(w.codex.base_wage), fine(3.0)),
        ], "");
        ex("subsidy", format!("Half the price of {s} paid for the poorest quarter"), "The Bread Subsidy", &[format!(r#"{{"type":"subsidy","target":{},"fraction":"0.5","who":"wealth_percentile < 25"}}"#, q(s))], "");
    }
    ex("price", "Rent control, an interest cap and a reserve requirement on banks".into(), "The Tenants and Borrowers Act", &[
        r#"{"type":"price","target":"rent","max":"median_rent * 1.1","sanction":{"fine":"20"}}"#.to_string(),
        r#"{"type":"price","target":"interest","max":"0.002","sanction":{"fine":"30"}}"#.to_string(),
        r#"{"type":"conduct","action":"lend","when":"firm.is_bank && firm.cash - quantity < 0.2 * firm.deposits","sanction":{"fine":"50"}}"#.to_string(),
    ], "");
    ex("conduct", "No household may own more than three dwellings; no firm may hold more than 40% of a market".into(), "The Anti-Monopoly Act", &[
        r#"{"type":"conduct","action":"own_property","when":"units_owned > 3 && parcel.building_class == \"dwelling\"","sanction":{"fine":"100"}}"#.to_string(),
        r#"{"type":"conduct","action":"own_property","when":"share_of_market > 0.4","sanction":{"fine":"200"}}"#.to_string(),
        r#"{"type":"conduct","action":"sell","when":"share_of_market > 0.4","sanction":{"fine":"20"}}"#.to_string(),
    ], "");
    ex("conduct", "Bribery forbidden on both sides, with inspectors to catch it".into(), "The Clean Hands Act", &[
        r#"{"type":"conduct","action":"bribe","sanction":{"fine":"amount * 3","jail_days":3}}"#.to_string(),
        r#"{"type":"conduct","action":"take_bribe","sanction":{"fine":"amount * 5","jail_days":7,"add_status":"disgraced"}}"#.to_string(),
        r#"{"type":"instrument","kind":"inspectors","count":2}"#.to_string(),
        r#"{"type":"instrument","kind":"informer_reward","share":0.3}"#.to_string(),
    ], "");
    if let Some(d) = &p.district { ex("conduct", format!("A curfew in {d} only"), "The Curfew", &[r#"{"type":"conduct","action":"be_outside","who":"age < 18","when":"is_night","sanction":{"fine":"2"}}"#.to_string()], d); }
    if let Some(pt) = &p.pastime { ex("conduct", format!("No {pt} on rest days, and children required to take lessons"), "The Sabbath and Schooling Act", &[
        format!(r#"{{"type":"conduct","action":"practise","when":{},"sanction":{{"fine":"3"}}}}"#, q(&format!("practice == {} && is_restday", q(pt)))),
        r#"{"type":"conduct","mode":"require","action":"attend_school","who":"age >= 6 && age < 14","sanction":{"fine":"3"}}"#.to_string(),
    ], ""); }
    if let Some(c) = &p.craft { ex("conduct", format!("No child may be engaged, and nobody may work as a {c} more than eight hours a day"), "The Factory Act", &[
        r#"{"type":"conduct","action":"employ","when":"worker.age < 14","sanction":{"fine":"20","jail_days":1}}"#.to_string(),
        format!(r#"{{"type":"conduct","action":"work","when":{},"sanction":{{"fine":"5"}}}}"#, q(&format!("skill == {} && hours_today >= 8", q(c)))),
    ], ""); }
    let quiet = p.works_nuisance.map(|n| format!(r#","nuisance_max":{}"#, coins(n))).unwrap_or_default();
    ex("zone", "No works of nuisance near dwellings; a height limit at the centre".into(), "The Zoning Ordinance", &[
        format!(r#"{{"type":"zone","name":"Quiet quarter","where":"near(\"dwelling\", 6) >= 3","forbid":["works"]{quiet}}}"#),
        r#"{"type":"zone","name":"Low centre","where":"distance < 15","max_storeys":2}"#.to_string(),
    ], "");
    ex("districts", "The town cut into four compact districts of equal population".into(), "The Boundaries Act", &[r#"{"type":"districts","scheme":{"kind":"equal","count":4,"by":"people"}}"#.to_string()], "");
    ex("districts", "Districts drawn to favour the poorer half (a gerrymander)".into(), "The Partisan Map", &[r#"{"type":"districts","scheme":{"kind":"drawn","count":4,"favour":"wealth_percentile < 50"}}"#.to_string()], "");
    ex("districts", "Two districts by the lie of the land".into(), "The East-West Act", &[format!(r#"{{"type":"districts","scheme":{{"kind":"assign","rules":[["x < {}","West"],["true","East"]]}}}}"#, p.centre_x)], "");
    if let (Some(s), Some(r)) = (&p.staple, &p.staple_recipe) {
        let makes = q(&format!("makes({})", q(s)));
        ex("statute", format!("A planned {s} sector: its makers taken into state hands, quotas, a state store selling at cost"), "The Planned Provision Act", &[
            format!(r#"{{"type":"property","what":"firm","select":{makes},"to":{{"to":"state"}},"compensation":0.5}}"#),
            format!(r#"{{"type":"plan","for":{makes},"good":{},"quota":"stations * 30","price":{},"sanction":{{"fine":"50"}}}}"#, q(s), q(&format!("price({}) * 0.8", q(s)))),
            format!(r#"{{"type":"agency","name":"Provision Board","staff":6,"budget":{},"tasks":[{{"task":"operate","recipes":[{}],"pricing":{{"at":"cost"}}}},{{"task":"stock","good":{},"target":200}},{{"task":"distribute","good":{},"quantity":"1","who":"homeless"}}]}}"#, coins(wage * 8.0), q(r), q(s), q(s)),
        ], "");
    }
    if let Some(h) = &p.house { ex("agency", format!("A housing board putting up {h}s, and a state bank"), "The Housing and Credit Act", &[format!(r#"{{"type":"agency","name":"Housing Board","staff":4,"budget":{},"tasks":[{{"task":"build","building":{},"count":3,"where":"is_vacant && is_public"}}]}}"#, coins(wage * 4.0), q(h)), r#"{"type":"agency","name":"People's Bank","staff":2,"tasks":[{"task":"bank","pays":0.0005},{"task":"lend","rate":0.001,"who":"is_adult","limit":"200"}]}"#.to_string()], ""); }
    ex("property", "Rented dwellings to their tenants, half the value paid".into(), "The Tenants' Charter", &[r#"{"type":"property","select":"building_class == \"dwelling\" && is_let","to":{"to":"occupants"},"compensation":0.5}"#.to_string()], "");
    ex("event", "A weekly lottery, and a grant at each birth".into(), "The Lottery and Birth Grant", &[
        r#"{"type":"event","trigger":{"on":"schedule","period":"week","weekday":5,"hour":12},"condition":"treasury > 50","effects":[{"do":"pay","from":{"party":"treasury"},"to":{"party":"people","filter":"is_adult","pick":"random","n":1},"amount":"20"}]}"#.to_string(),
        r#"{"type":"event","trigger":{"on":"event","event":"birth"},"effects":[{"do":"pay","from":{"party":"treasury"},"to":{"party":"subject"},"amount":"10"}]}"#.to_string(),
    ], "");
    ex("assessment", "A yearly test of temperance, and a breeding licence denied to the intemperate (a eugenic rule: the state sees only its noisy score)".into(), "The Temperance Register", &[
        r#"{"type":"clerks","count":2}"#.to_string(),
        r#"{"type":"assessment","name":"temper","measures":"temperance","who":"is_adult","period":"year","cost":4,"sanction":{"fine":"5"}}"#.to_string(),
        r#"{"type":"conduct","action":"have_child","who":"tested(\"temper\") && score(\"temper\") < 0.3","sanction":{"fine":"30"}}"#.to_string(),
    ], "");
    if let Some(f) = &p.field { ex("research", format!("Scholars in {f}"), "The Learning Act", &[format!(r#"{{"type":"research","field":{},"per_day":{}}}"#, q(f), coins(wage * 2.0))], ""); }
    ex("statute", "A republic: an elected council of seven, half by district and half by list, makes the law".into(), "The Republic Act", &[
        r#"{"type":"body","name":"Council","term_days":728,"salary":2,"groups":[{"name":"district seats","seats":3,"selection":{"by":"election"},"constituency":{"kind":"at_large"}},{"name":"list seats","seats":4,"compensatory":true,"selection":{"by":"election","method":{"proportional":{"formula":"sainte_lague","threshold":0.05}}}}]}"#.to_string(),
        r#"{"type":"office","name":"Speaker","powers":["command"],"selection":{"by":"appointment","appointer":"Council"},"removal":[{"step":"body","name":"Council"}],"removal_by":[{"who":"body","name":"Council"}]}"#.to_string(),
        r#"{"type":"procedure","proposers":[{"who":"body","name":"Council"},{"who":"initiative","signatures":0.2}],"steps":[{"step":"body","name":"Council"}],"veto":{"office":"Speaker","overrides":[["Council",0.667]]}}"#.to_string(),
        r#"{"type":"procedure","constitutional":true,"proposers":[{"who":"body","name":"Council"}],"steps":[{"step":"body","name":"Council","threshold":0.667},{"step":"referendum","threshold":0.5}]}"#.to_string(),
    ], "");
    if let Some(o) = &p.decree_office { ex("abolish", format!("The {o} abolished"), "The Abolition", &[format!(r#"{{"type":"abolish","name":{}}}"#, q(o))], ""); }
    ex("statute", format!("A constitution: rights, a reviewing jury court, and local matters left to the districts of {}", p.town), "The Charter of Rights", &[
        r#"{"type":"right","name":"assembly","protects":{"kind":"conduct","action":"protest","when":"!is_night"}}"#.to_string(),
        r#"{"type":"right","name":"equal treatment","protects":{"kind":"equal","by":["sex","immigrant"]}}"#.to_string(),
        r#"{"type":"right","name":"due process","protects":{"kind":"process","court":"jury","max_fine":"10"}}"#.to_string(),
        r#"{"type":"right","name":"no confiscatory tax","protects":{"kind":"levy_cap","base":"income","max_rate":"0.5"}}"#.to_string(),
        r#"{"type":"court","mode":"jury","size":5,"review":true}"#.to_string(),
        format!(r#"{{"type":"competence","of":{},"matters":[{{"clause":"zone"}},{{"clause":"levy","about":"land_value"}},{{"clause":"conduct"}}]}}"#, q(&format!("districts of {}", p.town))),
    ], "");
    ex("borrow", "Public loans to tide the treasury over a shortfall, and a forced loan from the banks".into(), "The Loans Act", &[
        r#"{"type":"borrow","label":"Treasury notes","limit":2000,"rate":0.004,"term_weeks":10}"#.to_string(),
        r#"{"type":"borrow","label":"Forced loan","limit":500,"rate":0.001,"lenders":["banks"],"compulsory":true,"service":"last","on_default":"reschedule"}"#.to_string(),
    ], "");
    ex("mint", "200 new coins struck once".into(), "The Coinage", &[r#"{"type":"mint","amount":200}"#.to_string()], "");
    ex("declaration", "A motto".into(), "The Motto", &[r#"{"type":"declaration","text":"The town honours its founders."}"#.to_string()], "");
    out
}

// ------------------------------------------------------------- the world

fn glossary(w: &World, out: &mut String) {
    let c = &w.codex;
    let cul = &c.culture;
    let wage = w.day_wage();
    let _ = writeln!(out, "\n## THE WORLD: {} ({} people)\n", w.polity.jur_name(w.polity.town), w.stats.population);
    let _ = writeln!(out, "Coin: the {}. Common labour earns about {} an hour (a day's wage is about {}). Days: {} (rest: {}). Seasons: {}. People rise at {}, work {}-{}.",
        if cul.coin.is_empty() { "coin" } else { cul.coin.as_str() }, coins(w.stats.median_wage.max(c.base_wage)), coins(wage),
        cul.weekdays.iter().enumerate().map(|(i, d)| format!("{i} {d}")).collect::<Vec<_>>().join(", "),
        if cul.rest_days.is_empty() { "none".to_string() } else { cul.rest_days.iter().filter_map(|d| cul.weekdays.get(*d as usize)).cloned().collect::<Vec<_>>().join(", ") },
        c.seasons.iter().map(|s| s.name.clone()).collect::<Vec<_>>().join(", "), coins(w.rise_hour()), coins(w.work_hours().0), coins(w.work_hours().1));
    let _ = writeln!(out, "\n### Goods (name [unit, usual price]: what it is; * a vice; T traded with outside)");
    for class in [GoodClass::Raw, GoodClass::Material, GoodClass::Consumable, GoodClass::Durable, GoodClass::Tool, GoodClass::Service] {
        let items: Vec<String> = c.goods.iter().filter(|g| g.class == class).map(|g| {
            let price = w.stats.price.get(g.id.ix()).copied().filter(|p| *p > 0.0).unwrap_or(g.base_price);
            format!("{} [{}, {}{}{}]: {}", g.name, g.unit, coins(price), if g.vice > 0.3 { " *" } else { "" }, if g.tradeable { " T" } else { "" }, g.gloss)
        }).collect();
        if !items.is_empty() { let _ = writeln!(out, "{}: {}", capital_class(class), items.join("; ")); }
    }
    let _ = writeln!(out, "\n### Recipes (name: what it makes; where; nuisance n; ! not yet known)");
    let recipes: Vec<String> = c.recipes.iter().map(|r| {
        let outs: Vec<&str> = r.outputs.iter().filter_map(|(g, _)| c.goods.get(g.ix()).map(|x| x.name.as_str())).collect();
        let n = c.nuisance_of(r.id);
        format!("{}: {} @{}{}{}", r.name, outs.join("+"), c.buildings.get(r.building.ix()).map(|b| b.name.as_str()).unwrap_or("?"), if n > 0.0 { format!(" n{}", coins(n)) } else { String::new() }, if c.recipe_known(r.id) { "" } else { " !" })
    }).collect();
    let _ = writeln!(out, "{}", recipes.join("; "));
    let _ = writeln!(out, "\n### Practices (name: wants it answers; where; ! not yet known; R a rite)");
    let practices: Vec<String> = c.practices.iter().map(|p| {
        let wants: Vec<&str> = p.yields.iter().map(|(wa, _)| wa.name()).collect();
        let venue = match p.venue { Venue::Home => "home".to_string(), Venue::Visit => "visiting".to_string(), Venue::At(b) => c.buildings.get(b.ix()).map(|x| x.name.clone()).unwrap_or_default(), Venue::Outdoors => "outdoors".to_string(), Venue::Anywhere => "anywhere".to_string() };
        format!("{}: {} @{}{}{}", p.name, wants.join("+"), venue, if p.rite { " R" } else { "" }, if c.practice_known(p.id) { "" } else { " !" })
    }).collect();
    let _ = writeln!(out, "{}", practices.join("; "));
    let _ = writeln!(out, "\n### Crafts (craft / one who follows it, as `job` reads)");
    let _ = writeln!(out, "{}", c.skills.iter().map(|s| format!("{} / {}", s.name, s.role)).collect::<Vec<_>>().join("; "));
    let _ = writeln!(out, "\n### Building types by class (name: what it is; ! not yet known)");
    for class in ALL_BUILDING_CLASSES {
        let items: Vec<String> = c.buildings.iter().filter(|b| b.class == class).map(|b| format!("{}: {}{}", b.name, b.gloss, if c.building_known(b.id) { "" } else { " !" })).collect();
        if !items.is_empty() { let _ = writeln!(out, "{}: {}", class.name(), items.join("; ")); }
    }
    let _ = writeln!(out, "\n### Resources of the land (for resource(\"name\") on a plot)");
    let _ = writeln!(out, "{}", c.resources.iter().map(|r| format!("{}: {}", r.name, r.gloss)).collect::<Vec<_>>().join("; "));
    if !c.hazards.is_empty() {
        let _ = writeln!(out, "\n### Hazards");
        let _ = writeln!(out, "{}", c.hazards.iter().map(|h| format!("{} ({}): {}", h.name, h.kind.name(), h.gloss)).collect::<Vec<_>>().join("; "));
    }
    let _ = writeln!(out, "\n### Fields of study and their discoveries (+ known)");
    for f in &c.fields {
        let techs: Vec<String> = c.techs.iter().filter(|t| t.field == f.id).map(|t| format!("{}{}", t.name, if c.known.get(t.id.ix()).copied().unwrap_or(false) { "+" } else { "" })).collect();
        let _ = writeln!(out, "{} ({}): {}", f.name, f.gloss, techs.join(", "));
    }
    let _ = writeln!(out, "\nCapabilities (for capability(\"name\")): {}.", ALL_CAPABILITIES.iter().map(|k| format!("{} {}", k.name(), c.level(*k))).collect::<Vec<_>>().join(", "));
    let _ = writeln!(out, "Wants practices answer: {}.", ALL_WANTS.iter().map(|x| x.name()).collect::<Vec<_>>().join(", "));
    // Government as it stands.
    let p = &w.polity;
    let _ = writeln!(out, "\n### Government now");
    let tree: Vec<String> = p.jurisdictions.iter().filter(|j| !j.dissolved).map(|j| format!("{}{}", j.name, j.parent.map(|x| format!(" (in {})", p.jur_name(x))).unwrap_or_default())).collect();
    let _ = writeln!(out, "Jurisdictions: {}.", tree.join("; "));
    let offices: Vec<String> = p.offices.iter().filter(|o| !o.abolished).map(|o| format!("{} of {} ({})", o.def.name, p.jur_name(o.jur), o.def.powers.iter().map(|x| format!("{x:?}").to_lowercase()).collect::<Vec<_>>().join(", "))).collect();
    let _ = writeln!(out, "Offices: {}.", if offices.is_empty() { "none".to_string() } else { offices.join("; ") });
    let bodies: Vec<String> = p.bodies.iter().filter(|b| !b.abolished).map(|b| format!("{} of {} ({} seats)", b.def.name, p.jur_name(b.jur), b.def.total_seats())).collect();
    let _ = writeln!(out, "Bodies: {}.", if bodies.is_empty() { "none".to_string() } else { bodies.join("; ") });
    let agencies: Vec<String> = p.agencies.iter().filter(|a| !a.dissolved).map(|a| a.def.name.clone()).collect();
    let _ = writeln!(out, "Agencies: {}.", if agencies.is_empty() { "none".to_string() } else { agencies.join("; ") });
    let _ = writeln!(out, "Statuses: {}. Assessments: {}.", if w.status_names.is_empty() { "none".to_string() } else { w.status_names.join(", ") }, if w.assessment_names.is_empty() { "none".to_string() } else { w.assessment_names.join(", ") });
    let law: Vec<String> = w.statutes.iter().filter(|s| s.is_active()).map(|s| format!("{} \"{}\"{}", s.id.0, s.title, if s.jur == p.town { String::new() } else { format!(" ({})", p.jur_name(s.jur)) })).collect();
    let _ = writeln!(out, "Statutes in force (id \"title\"): {}.", if law.is_empty() { "none".to_string() } else { law.join("; ") });
}

fn capital_class(c: GoodClass) -> String { let n = c.name(); let mut ch = n.chars(); ch.next().map(|f| f.to_uppercase().collect::<String>() + ch.as_str()).unwrap_or_default() }

/// See `law::manual`.
pub fn manual(w: &World) -> String {
    let mut out = String::with_capacity(90_000);
    out.push_str(INTRO);
    table(&mut out, "town", &scope::TOWN_VARS);
    let _ = writeln!(out, "Functions everywhere: `price(\"good\")` what a unit lately sold for; `capability(\"name\")`; `known(\"discovery\")`.");
    out.push_str("\nPERSON (whom a rule binds; plus TOWN): ");
    table(&mut out, "person", &scope::PERSON_VARS);
    let _ = writeln!(out, "Functions: `has(\"status\")`, `holds(\"office\")`, `member(\"body\")`, `score(\"assessment\")`, `tested(\"assessment\")`, `skill(\"craft\")` (mastery 0-1), `works_as(\"craft\")`, `party_seats_share(\"body\")`.");
    out.push_str("\nACT (a conduct clause's `when` and fine, a levy's `what`; PERSON about the doer, plus): ");
    table(&mut out, "act", &scope::ACT_VARS);
    out.push_str("\nHOUSEHOLD: ");
    table(&mut out, "household", &scope::HOUSEHOLD_VARS);
    out.push_str("\nFIRM (plans, firm seizures, levies on firms; plus TOWN): ");
    table(&mut out, "firm", &scope::FIRM_VARS);
    let _ = writeln!(out, "Functions: `makes(\"good\")`, `sells(\"good\")`, `runs(\"recipe\")`, `share_of_market(\"good\")`, `stock(\"good\")`, `engages(\"craft\")`.");
    out.push_str("\nPARCEL (a plot and what stands on it: zones, districts, land seizures; plus TOWN): ");
    table(&mut out, "parcel", &scope::PARCEL_VARS);
    let _ = writeln!(out, "Functions: `resource(\"name\")`, `near(\"class or type\", tiles)`.");
    out.push_str("\nPLACE (where a watch patrols or a checkpoint stands; plus TOWN): ");
    table(&mut out, "place", &scope::PLACE_VARS);
    out.push_str("\nDISTRICT (electors of a college; plus TOWN): ");
    table(&mut out, "district", &scope::DISTRICT_VARS);
    let _ = writeln!(out, "Function: `seats_in(\"body\")`.");
    out.push_str(CLAUSES);
    out.push_str("\n## Worked examples (each a whole statute for this world)\n");
    for e in manual_examples(w) { let _ = writeln!(out, "\n{}:\n{}", e.what, e.json); }
    glossary(w, &mut out);
    out.push_str(OUTRO);
    let _ = BuildingClass::Dwelling;
    out
}
