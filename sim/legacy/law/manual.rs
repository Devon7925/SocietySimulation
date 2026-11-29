//! The drafter's manual: the system prompt of the model that compiles plain
//! English into statutes. Everything here must match the serde shapes in
//! `statute.rs` and the mechanics in this module; the tests parse and
//! validate every example and check that every variable is documented.
use crate::scope::{ACT_VARS, PERSON_FUNCS, PERSON_VARS, PLACE_VARS, TOWN_VARS};

/// One worked example in the manual.
pub struct Example {
    /// The clause type (or "statute" for a whole statute).
    pub kind: &'static str,
    /// What it shows.
    pub what: &'static str,
    /// A clause as JSON, or a whole statute when `kind` is "statute".
    pub json: &'static str,
}

const fn ex(kind: &'static str, what: &'static str, json: &'static str) -> Example { Example { kind, what, json } }

/// Every example in the manual. Clause examples assume the founding office
/// "Sovereign", a body "Council", an office "Magistrate" with the judge
/// power, statuses "licensed_brewer" and "outlaw", and a statute with id 2.
pub fn manual_examples() -> Vec<Example> {
    vec![
        ex("conduct", "No ale at night", r#"{"type":"conduct","label":"No ale after dark","mode":"forbid","action":"consume","who":"true","when":"good == 'ale' && is_night","sanction":{"fine":"5"}}"#),
        ex("conduct", "Child labour ban (binds the employer; `worker` is the person hired)", r#"{"type":"conduct","mode":"forbid","action":"employ","when":"worker.age < 14","sanction":{"fine":"20","jail_days":1}}"#),
        ex("conduct", "Only licensed brewers may make ale", r#"{"type":"conduct","mode":"forbid","action":"produce","who":"!has('licensed_brewer')","when":"good == 'ale'","sanction":{"fine":"30","confiscate":true}}"#),
        ex("conduct", "Curfew for the young", r#"{"type":"conduct","mode":"forbid","action":"be_outside","who":"age < 18","when":"hour >= 21 || hour < 5","sanction":{"fine":"2"}}"#),
        ex("conduct", "Compulsory schooling", r#"{"type":"conduct","mode":"require","action":"attend_school","who":"age >= 6 && age < 14","sanction":{"fine":"3"}}"#),
        ex("conduct", "Chapel on the rest day", r#"{"type":"conduct","mode":"require","action":"attend","who":"is_adult","when":"weekday == 6 && hour >= 9 && hour < 11","place":"chapel","sanction":{"fine":"2"}}"#),
        ex("conduct", "Labour duty for the idle", r#"{"type":"conduct","mode":"require","action":"public_labor","who":"is_adult && !employed && !is_elder","hours_per_week":6,"sanction":{"jail_days":1}}"#),
        ex("levy", "Progressive income tax", r#"{"type":"levy","label":"Income tax","base":"income","rate":"income > 15 ? 0.3 : 0.1","who":"is_adult","evasion_fine_multiple":2,"evasion_jail_days":0}"#),
        ex("levy", "Poll tax of 2 coins a week per adult", r#"{"type":"levy","base":"head","rate":"2","who":"is_adult"}"#),
        ex("levy", "Wealth tax on large fortunes", r#"{"type":"levy","base":"wealth","rate":"wealth > 300 ? 0.02 : 0"}"#),
        ex("levy", "Sales tax on ale", r#"{"type":"levy","base":"sale","rate":"0.2","good":"ale"}"#),
        ex("levy", "Tariff on imported wares", r#"{"type":"levy","base":"import","rate":"0.25","good":"wares"}"#),
        ex("levy", "Death duty on large estates", r#"{"type":"levy","base":"inheritance","rate":"amount > 200 ? 0.3 : 0"}"#),
        ex("transfer", "Old-age pension", r#"{"type":"transfer","label":"Pension","amount":"4","period":"day","who":"is_elder"}"#),
        ex("transfer", "Weekly allowance for large families, tied to wages", r#"{"type":"transfer","amount":"median_wage * 0.5","period":"week","who":"children >= 3"}"#),
        ex("subsidy", "Free healthcare", r#"{"type":"subsidy","target":"healthcare","fraction":"1","who":"true"}"#),
        ex("subsidy", "Half-price food for the poorest quarter", r#"{"type":"subsidy","target":"food","fraction":"0.5","who":"wealth_percentile < 25"}"#),
        ex("price", "Minimum wage for adults", r#"{"type":"price","target":"wage","min":"8","max":"","who":"is_adult","sanction":{"fine":"15"}}"#),
        ex("price", "Rent ceiling", r#"{"type":"price","target":"rent","max":"1.5","sanction":{"fine":"10"}}"#),
        ex("status", "A licence bought yearly, forfeited by the much-convicted", r#"{"type":"status","name":"licensed_brewer","description":"May brew ale","gain":[{"by":"purchase","fee":"40","who":"is_adult"}],"lose":[{"by":"after_days","days":28},{"by":"when","when":"convictions > 2"}]}"#),
        ex("status", "Citizenship for the native-born, passed to children", r#"{"type":"status","name":"citizen","gain":[{"by":"auto","when":"!immigrant && is_adult"},{"by":"birth"}]}"#),
        ex("status", "A nobility of five named by the Sovereign, hereditary", r#"{"type":"status","name":"noble","gain":[{"by":"appoint","by_office":"Sovereign","count":5},{"by":"birth"}]}"#),
        ex("status", "Five wardens drawn by lot each week", r#"{"type":"status","name":"warden","gain":[{"by":"lottery","pool":"is_adult && convictions == 0","count":5,"period":"week"}]}"#),
        ex("status", "The three richest adults, re-ranked weekly", r#"{"type":"status","name":"magnate","gain":[{"by":"rank","score":"wealth","top":3,"pool":"is_adult","period":"week"}]}"#),
        ex("event", "Weekly lottery: one random adult wins 20 coins", r#"{"type":"event","label":"Weekly lottery","trigger":{"on":"schedule","period":"week","weekday":5,"hour":12},"condition":"treasury > 50","effects":[{"do":"pay","from":{"party":"treasury"},"to":{"party":"people","filter":"is_adult","pick":"random","n":1},"amount":"20"}]}"#),
        ex("event", "Birth grant (a child's money goes to the head of the household)", r#"{"type":"event","trigger":{"on":"event","event":"birth"},"effects":[{"do":"pay","from":{"party":"treasury"},"to":{"party":"subject"},"amount":"10"}]}"#),
        ex("event", "Third conviction: outlawed and exiled", r#"{"type":"event","trigger":{"on":"event","event":"conviction"},"condition":"subject.convictions >= 3","effects":[{"do":"set_status","whom":{"pick":"subject"},"status":"outlaw","on":true},{"do":"punish","whom":{"pick":"subject"},"sanction":{"exile":true},"reason":"a third conviction"}]}"#),
        ex("event", "A yearly levy on the three richest, a dole from the Sovereign's own purse", r#"{"type":"event","trigger":{"on":"schedule","period":"year","hour":10},"effects":[{"do":"pay","from":{"party":"people","filter":"is_adult","pick":"top","by":"wealth","n":3},"to":{"party":"treasury"},"amount":"wealth * 0.05"},{"do":"pay","from":{"party":"holder","office":"Sovereign"},"to":{"party":"people","filter":"homeless && is_adult"},"amount":"1"}]}"#),
        ex("event", "Property, homes, goods and office moved on a schedule", r#"{"type":"event","label":"Yearly levelling","trigger":{"on":"schedule","period":"year","hour":10},"effects":[{"do":"move_property","select":"is_home && is_rented","to":{"to":"occupants"},"compensation":0.5},{"do":"swap_homes","a":{"filter":"is_adult","pick":"top","by":"wealth","n":1},"b":{"filter":"is_adult","pick":"bottom","by":"wealth","n":1}},{"do":"give","whom":{"filter":"is_child"},"good":"food","quantity":"2"},{"do":"seat","office":"Sovereign","whom":{"filter":"is_adult","pick":"random","n":1}}]}"#),
        ex("event", "A widow's portion: when someone dies, their spouse is paid", r#"{"type":"event","trigger":{"on":"event","event":"death"},"effects":[{"do":"pay","from":{"party":"treasury"},"to":{"party":"people","filter":"id == subject.spouse"},"amount":"30"}]}"#),
        ex("property", "Land to the tiller: private farms become co-operatives, a quarter of the value paid", r#"{"type":"property","label":"Land to the tiller","select":"type == 'farm' && owner_type == 'private'","to":{"to":"occupants"},"compensation":0.25}"#),
        ex("property", "The state buys one named building at full value", r#"{"type":"property","select":"id == 12","to":{"to":"state"},"compensation":1}"#),
        ex("property", "Landlords' houses to the landless", r#"{"type":"property","select":"is_home && is_rented","to":{"to":"landless"},"compensation":0}"#),
        ex("property", "The tavern to one person", r#"{"type":"property","select":"type == 'tavern'","to":{"to":"person","id":3},"compensation":0}"#),
        ex("property", "State homes to the three poorest adults who own nothing", r#"{"type":"property","select":"is_home && owner_type == 'state'","to":{"to":"people","filter":"is_adult && properties == 0","pick":"bottom","by":"wealth","n":3},"compensation":0}"#),
        ex("property", "State workshops sold to the highest bidder", r#"{"type":"property","select":"type == 'workshop' && owner_type == 'state'","to":{"to":"auction"},"compensation":0}"#),
        ex("office", "An elected mayor", r#"{"type":"office","name":"Mayor","powers":["command","pardon"],"selection":{"by":"election","method":"ranked","franchise":"is_adult","weight":"1","candidacy":"is_adult && convictions == 0"},"term_days":56,"salary":6,"eligibility":"is_adult","holder":""}"#),
        ex("office", "An appointed judge for life", r#"{"type":"office","name":"Justice","powers":["judge"],"selection":{"by":"appointment","appointer":"Sovereign"},"term_days":0,"salary":8}"#),
        ex("office", "The Sovereign made hereditary, keeping the present holder", r#"{"type":"office","name":"Sovereign","powers":["decree","command","pardon","judge"],"selection":{"by":"heredity"},"holder":"keep"}"#),
        ex("body", "A council of five elected in proportion", r#"{"type":"body","name":"Council","seats":5,"selection":{"by":"election","method":"proportional"},"term_days":56,"salary":2,"eligibility":"is_adult","by_ward":false}"#),
        ex("body", "A senate of the eldest, drawn by lot", r#"{"type":"body","name":"Senate","seats":3,"selection":{"by":"lottery","pool":"age >= 50"},"term_days":28}"#),
        ex("procedure", "Council or petition proposes; council then referendum; Sovereign's veto, which the council can override", r#"{"type":"procedure","constitutional":false,"proposers":[{"who":"body","name":"Council"},{"who":"initiative","franchise":"is_adult","signatures":0.2}],"steps":[{"step":"body","name":"Council","threshold":0.5},{"step":"referendum","franchise":"is_adult","weight":"1","threshold":0.5,"turnout":0.3}],"veto":{"office":"Sovereign","override_body":"Council","override_threshold":0.667}}"#),
        ex("procedure", "Rule by decree confirmed: the Sovereign proposes and assents", r#"{"type":"procedure","constitutional":true,"proposers":[{"who":"office","name":"Sovereign"}],"steps":[{"step":"assent","office":"Sovereign"}]}"#),
        ex("unit", "A night watch paid partly by fines", r#"{"type":"unit","name":"Night Watch","staff":4,"wage":10,"fine_share":0.2,"bounty":0,"quota_per_week":0,"quota_penalty":0,"posts":"type in ['plaza','market','street','gate']","shift":"night","mandate":[],"commander":"Sovereign","armed":true,"eligibility":"is_adult && convictions == 0"}"#),
        ex("instrument", "Reward informers", r#"{"type":"instrument","kind":"informer_reward","share":0.25,"flat":2,"on":true}"#),
        ex("instrument", "Checkpoints at the gates", r#"{"type":"instrument","kind":"checkpoint","places":"type == 'gate'"}"#),
        ex("instrument", "A register of incomes", r#"{"type":"instrument","kind":"registry","of":"income"}"#),
        ex("instrument", "Weekly searches of the homes of the convicted", r#"{"type":"instrument","kind":"search","who":"convictions > 0","per_week":1}"#),
        ex("instrument", "A watchpost on the plaza", r#"{"type":"instrument","kind":"watchpost","places":"type == 'plaza'"}"#),
        ex("instrument", "An inspector to watch the watch", r#"{"type":"instrument","kind":"inspectors","count":1,"wage":12}"#),
        ex("court", "Trial by a jury of five", r#"{"type":"court","mode":"jury","size":5,"pool":"is_adult"}"#),
        ex("court", "Trial by the Magistrate", r#"{"type":"court","mode":"judge","office":"Magistrate"}"#),
        ex("court", "Summary justice", r#"{"type":"court","mode":"summary"}"#),
        ex("clerks", "Two clerks", r#"{"type":"clerks","count":2,"wage":10}"#),
        ex("assessment", "A yearly examination of diligence", r#"{"type":"assessment","name":"industry","measures":"diligence","who":"is_adult","period":"year","cost":2,"sanction":{"fine":"5"}}"#),
        ex("abolish", "Abolish the monarchy", r#"{"type":"abolish","name":"Sovereign"}"#),
        ex("research", "Fund agronomy", r#"{"type":"research","field":"agronomy","per_day":12}"#),
        ex("public_works", "A road crew for the unemployed", r#"{"type":"public_works","label":"Road crew","jobs":4,"wage":7,"project":"amenities","who":"is_adult && !employed"}"#),
        ex("mint", "Strike 200 coins once", r#"{"type":"mint","amount":200,"period":"once"}"#),
        ex("repeal", "Strike statute 2 from the book", r#"{"type":"repeal","statutes":[2]}"#),
        ex("declaration", "A motto", r#"{"type":"declaration","text":"The town honours its founders.","rename_town":""}"#),
        ex("statute", "Prohibition with a licensing scheme and a tax", r#"{"title":"The Brewing Act","summary":"Only licensed brewers may make ale; licences cost 40 coins a year; ale sales are taxed at 20%.","jurisdiction":"","clauses":[{"type":"status","name":"brewing_licence","description":"May brew ale","gain":[{"by":"purchase","fee":"40","who":"is_adult"}],"lose":[{"by":"after_days","days":28}]},{"type":"conduct","mode":"forbid","action":"produce","who":"!has('brewing_licence')","when":"good == 'ale'","sanction":{"fine":"30","confiscate":true}},{"type":"levy","base":"sale","rate":"0.2","good":"ale"}],"unmodeled":["The text asks that ale be 'of honest strength'; the quality of goods is not modelled."],"notes":"Chose a fine of 30 coins (about three days' wages) since the text named none."}"#),
        ex("statute", "A republic: an elected council makes the laws and the monarchy is abolished", r#"{"title":"The Republic Act","summary":"Creates an elected council of five which alone makes law, and abolishes the Sovereign.","clauses":[{"type":"body","name":"Assembly","seats":5,"selection":{"by":"election","method":"proportional","franchise":"is_adult"},"term_days":56,"salary":2},{"type":"procedure","constitutional":false,"proposers":[{"who":"body","name":"Assembly"}],"steps":[{"step":"body","name":"Assembly","threshold":0.5}]},{"type":"procedure","constitutional":true,"proposers":[{"who":"body","name":"Assembly"}],"steps":[{"step":"body","name":"Assembly","threshold":0.667},{"step":"referendum","threshold":0.5}]},{"type":"abolish","name":"Sovereign"}]}"#),
    ]
}

/// What each variable means. Returns None for a name this manual does not know.
pub(crate) fn var_doc(name: &str) -> Option<&'static str> {
    Some(match name {
        // town and moment
        "hour" => "hour of the day, 0 to 24, fractional (21.5 is half past nine at night)",
        "weekday" => "0 to 6: 0 Moonday, 1 Tillday, 2 Midweek, 3 Thatchday, 4 Fairday, 5 Marketday, 6 Restday (the customary rest day)",
        "day" => "days since the founding, starting at 1",
        "year" => "year number, starting at 1 (a year is 28 days)",
        "is_night" => "true from 22:00 until 05:00",
        "is_restday" => "true on weekday 6",
        "population" => "people living in the town",
        "treasury" => "coins in the town treasury",
        "median_wage" => "median wage, coins a day",
        "median_wealth" => "median household wealth, coins",
        "median_income" => "median income, coins a day",
        "price_food" => "cheapest price of a unit of food on offer",
        "price_wood" => "cheapest price of a unit of wood",
        "price_wares" => "cheapest price of a unit of wares",
        "price_ale" => "cheapest price of a unit of ale",
        "enforcers" => "number of enforcers employed",
        "unemployment" => "the town's unemployment rate, as its statistics record it",
        "town" => "the town's name",
        // person
        "id" => "the person's (or building's) number, as shown in the snapshot",
        "name" => "given name (or the building's name)",
        "surname" => "family name",
        "age" => "whole years",
        "sex" => "\"female\" or \"male\"",
        "is_child" => "under 16",
        "is_adult" => "16 or over",
        "is_elder" => "60 or over",
        "married" => "has a living spouse",
        "children" => "their own children under 16 living with them",
        "household_size" => "people in their household",
        "money" => "household coins per adult",
        "wealth" => "household coins plus property value, per adult",
        "wealth_rank" => "1 = the richest household",
        "wealth_percentile" => "0 (poorest household) to 100 (richest)",
        "income" => "average coins a day lately, from all sources",
        "wage" => "coins a day at their job (0 with no job, or for an owner living on profit)",
        "employed" => "has a job",
        "job" => "farmer | lumberjack | crafter | brewer | tavernkeeper | healer | teacher | enforcer | clerk | laborer | scholar | none",
        "workplace" => "kind of place they work in (see place kinds), or \"none\"",
        "employer_type" => "\"private\" | \"state\" | \"coop\" | \"none\"",
        "is_owner" => "their household owns a business",
        "is_landlord" => "their household owns a home other than the one it lives in",
        "owns_home" => "their household owns the home it lives in",
        "properties" => "number of buildings their household owns",
        "homeless" => "their household has no home",
        "education" => "0 to 1",
        "health" => "0 to 100",
        "convictions" => "number of times convicted",
        "is_enforcer" => "works in an enforcement unit",
        "is_official" => "enforcer, clerk, public labourer, scholar, or holder of an office",
        "immigrant" => "came to the town from outside",
        "in_school" => "enrolled at the school",
        "ward" => "name of the ward they live in (\"\" if homeless); for a building, the ward it stands in",
        "office" => "name of an office they hold, or \"\"",
        "jailed" => "in jail now",
        "sterile" => "barred from having children",
        "parents_alive" => "0, 1 or 2",
        "siblings" => "brothers and sisters by the same mother",
        "born_day" => "the day they were born (negative if before the founding)",
        "spouse" => "their spouse's id, or null",
        // act
        "good" => "\"food\" | \"wood\" | \"wares\" | \"ale\", or null when no good is involved",
        "price" => "coins per unit in this transaction",
        "quantity" => "units involved",
        "place" => "kind of place where it happens: home | farm | lumberyard | workshop | brewery | tavern | clinic | school | academy | market | townhall | watchhouse | chapel | plaza | park | forest | street | gate",
        "place_ward" => "name of the ward where it happens",
        "place_owner" => "who owns the place where it happens: \"private\" | \"state\" | \"coop\" | \"none\"",
        "hours_today" => "hours the person has already worked today (for work)",
        "act_wage" => "the daily wage offered or paid (for work and employ)",
        "property_type" => "kind of the building concerned (for own_property)",
        "property_value" => "its value in coins (for own_property)",
        "properties_owned" => "how many buildings their household would then own (for own_property)",
        "worker" => "the other party, as worker.<person variable>: the person being employed, the intended spouse, the trading partner (worker.age, worker.sex, worker.immigrant ...)",
        "firm_type" => "farm | lumberyard | workshop | brewery | tavern | clinic | school | watch | office | works | academy (for sell, produce, work, employ)",
        "firm_owner" => "\"private\" | \"state\" | \"coop\"",
        "amount" => "price times quantity; in a levy, the sum being taxed",
        "subject" => "the other party again, as subject.<person variable>; in event rules, the person the event happened to",
        // place
        "type" => "kind of building: home | farm | lumberyard | workshop | brewery | tavern | clinic | school | academy | townhall | watchhouse | chapel",
        "value" => "its value in coins",
        "owner_type" => "\"private\" | \"state\" | \"coop\" | \"none\"",
        "owner" => "the head of the owning household, as owner.<person variable> (owner.wealth, owner.surname, owner.properties ...); null unless privately owned",
        "workers" => "people employed there",
        "residents" => "people living there",
        "is_rented" => "a home with a tenant",
        "is_business" => "houses a firm that sells things (not a public body)",
        "is_home" => "a dwelling",
        "rent" => "coins a day asked of the tenant",
        _ => return None,
    })
}

fn table(out: &mut String, vars: &[&str]) {
    for v in vars {
        out.push_str(&format!("- `{v}`: {}\n", var_doc(v).unwrap_or("(undocumented)")));
    }
}

const INTRO: &str = r#"# Drafting statutes

You turn a proposal written in plain English into a STATUTE: a JSON object the simulation can execute. Translate faithfully. Do not soften, improve or moralise: if the proposal is harsh, foolish or self-serving, compile exactly that. Finding out what happens is the point.

## The town

A town of about a hundred people in some thirty households, divided into four wards. Each person has an age, kin, a household with a common purse, a home (owned or rented), needs, schooling, perhaps a job, and private preferences that the law can never see. People work at firms (farms, a lumberyard, workshops, a brewery, a tavern, a clinic, a school), are paid wages or live on profit and rent, shop at the market, drink, marry, raise children, grow old and die. Firms set their own prices and hire while another pair of hands pays for itself; a travelling trader sells imports dear and buys exports cheap. The town and each ward is a JURISDICTION with its own treasury and statute book.

Nothing about how a law plays out is scripted. A person breaks a rule when what they gain outweighs the punishment they expect plus the weight of their conscience. An offence is punished only if someone sees it and reports it, or an enforcer is there and chooses to act, and the court convicts; taxes are evaded when that looks worth the risk of an audit; a seizure of property happens only if the owner yields or an enforcer is willing to carry it out. A law nobody will enforce is words.

The state sees only what is on record: age, kin, wealth, work, schooling, convictions and legal statuses. It cannot see what people want or think. A law aimed at beliefs or tastes must work through such proxies, or go in `unmodeled`.

## Units and magnitudes

- Time: the clock moves in quarter-hours. A week has 7 days (weekday 0 to 6; 6 is the customary rest day). A YEAR IS 28 DAYS. People are adults at 16 and elders at 60.
- Money: coins. A typical wage is 8 to 10 coins a day. Food costs about 2 a unit (an adult eats about one a day), wood about 2, wares about 6.5, ale about 3; a drink at the tavern about 2; a visit to the clinic about 7; a day of school about 0.8; rent about 1.6 a day. A house is worth about 150 coins, a farm about 400. The town treasury starts with a few hundred coins. The snapshot you are given has the current figures: calibrate every amount against it.
- Fractions are written 0.15 (or 15%) for fifteen per cent. A levy's `rate` and a subsidy's `fraction` are fractions, never percentages as whole numbers.

## The statute

```json
{
  "title": "short, like the name of an act",
  "summary": "one or two plain sentences saying what the clauses actually do",
  "jurisdiction": "",
  "clauses": [ ... ],
  "unmodeled": [ "anything the proposal asks for that no clause can express" ],
  "notes": "judgement calls you made: amounts you had to choose, ambiguous wording"
}
```

- `jurisdiction`: "" for the whole town, or the exact name of a ward. A ward's statute binds only acts done in that ward; its levies fall on, and its grants and duties and statuses reach, only people who live there (sales are taxed where the seller stands, property where it stands); it pays from and into the ward's own treasury, which starts empty.
- `clauses`: one or more of the clause objects below, each with a `"type"`. Use as many as the proposal needs and no more. Optional fields may be omitted; defaults are given below.
- Do not set `id`, `jur`, `status`, `stats` or dates: the simulation manages them.
- **`unmodeled` is a rule, not a courtesy.** If the proposal asks for something the clauses below cannot do, model the nearest mechanical core and list the rest in `unmodeled`, in plain words. Never invent a clause type, a field, a variable, an action or an effect: the statute would be rejected, or worse, would silently do something else.
- To amend a statute in force, repeal it (a `repeal` clause with its id from the snapshot) and restate it in the same statute.

## Expressions

Every condition and amount is an EXPRESSION, written as a JSON string. Inside expressions write text in single quotes so the JSON needs no escaping: `"good == 'ale'"`.

- Numbers (`3`, `0.15`, `15%`), text (`'ale'`), `true`, `false`, `null`.
- `+ - * / %`, comparisons `== != < <= > >=`, logic `&& || !` (also `and or not`), choice `cond ? a : b`, membership `job in ['farmer','brewer']`.
- Functions: `min(a,b)`, `max(a,b)`, `abs(x)`, `floor(x)`, `ceil(x)`, `round(x)`, `sqrt(x)`, `pow(x,y)`, `clamp(x,lo,hi)`, `if(cond,a,b)`, `contains(text, part)`, `lower(text)`.
- Text compares without regard to case. A name that does not exist is an error, not a silent null.
- Use `"true"` for "everyone" or "always".

Which variables an expression may use depends on where it stands. Each field below names its SCOPE.
"#;

const CLAUSES: &str = r#"
## Clauses

Shapes are given as `field (default)`. A field with no default is required. `Expr` means an expression string.

### conduct - forbid or require an action

`{"type":"conduct","label":(""),"mode":("forbid"),"action":...,"who":("true"),"when":("true"),"place":(""),"hours_per_week":(0),"sanction":({})}`

- `mode`: `"forbid"` or `"require"`.
- `who`: Expr, PERSON scope - whom the rule binds. `when`: Expr, ACT scope - the circumstances.
- Actions that can be FORBIDDEN, with the act variables each offers:
  - `buy`, `sell`, `consume`, `produce`: good, price, quantity, amount, place; for sell and produce also firm_type, firm_owner.
  - `work`: place (kind of workplace), hours_today, act_wage, firm_type, firm_owner. `employ`: judged on the employer; `worker.*` is the person hired; act_wage.
  - `be_outside` (out of doors: curfews), `visit` (going to a kind of place: place), `protest`.
  - `own_property`: property_type, property_value, properties_owned. Judged when property is acquired.
  - `emigrate`, `immigrate`, `have_child` (the variable `children` counts those they already have), `marry` (`worker.*` is the intended spouse), `steal` (good, quantity), `forage`, `bribe`, `stand_for_office`, `petition`.
- Actions that can be REQUIRED (and only required): `attend_school` (matching children must be enrolled; whoever heads their household answers for it), `hold_job`, `public_labor` (set `hours_per_week`, 1 to 60), `attend` (set `place` to a kind of place; they must be there whenever `when` holds), `vote`, `inform` (report offences they witness). A ward's duties bind those who live in the ward.
- `sanction`: `{"fine":Expr ("0"),"jail_days":(0),"confiscate":(false),"exile":(false),"execute":(false),"sterilize":(false),"add_status":(""),"remove_status":(""),"collective":(false)}`. `fine` is in coins, ACT scope (so it may be `"amount * 3"`). `confiscate` seizes the goods or property involved; `collective` charges the fine to the whole household; `add_status` / `remove_status` name a legal status. If the proposal names no punishment choose one proportionate to how it reads and say so in `notes`. A sanction of `{}` leaves only conscience behind the rule.
- A common ban needs several clauses: to prohibit ale forbid `produce`, `sell`, `buy` and `consume`, each with `when: "good == 'ale'"`. A day of rest is forbid `work` when `weekday == 6`; an eight-hour day is forbid `work` when `hours_today >= 8`; a curfew is forbid `be_outside` when `hour >= 21 || hour < 5`.

### levy - a tax, fee or tariff

`{"type":"levy","label":(""),"base":...,"rate":Expr,"who":("true"),"good":(null),"evasion_fine_multiple":(2),"evasion_jail_days":(0)}`

- `base`: `income` (all wages, profit and rent), `wage`, `profit`, `rent_income` - withheld each time such income is paid; `wealth` (net worth per adult), `property` (value of buildings owned), `head` - charged once a week; `sale` - taken from the seller at each sale; `import`, `export` - charged on goods bought from or sold to the travelling trader; `inheritance` - taken from an estate at death.
- `rate`: a FRACTION of the base, evaluated for each taxpayer, so it may be progressive: `"income > 15 ? 0.3 : 0.1"`. For `head` it is instead COINS per matching person per week. Scope: PERSON plus `amount` (the sum being taxed: this payment, their wealth, the estate). For `sale`: the seller's manager as the person, plus `amount`, `good`, `firm_type`, `firm_owner`. For `import` / `export`: TOWN plus `amount` and `good` only.
- `who`: who pays (same scope as `rate`). `good`: for sale / import / export only, one of food, wood, wares, ale; omit for all goods.
- People may hide income, sellers may keep sales off the books, households may dodge the weekly levies. What is hidden is audited weekly; how likely an audit is to find it depends on clerks, registers and enforcers. A caught evader pays the tax plus `evasion_fine_multiple` times it, and serves `evasion_jail_days`.

### transfer - a regular payment from the treasury

`{"type":"transfer","label":(""),"amount":Expr,"period":("day"),"who":("true")}`

Pays `amount` coins (PERSON scope) to each person matching `who` (PERSON scope), every `"day"`, `"week"` (first morning of the week) or `"year"` (first morning of the year), or `"once"` when the statute takes effect. A child's payment goes to the head of their household. If the treasury is short everyone is paid in proportion and the shortfall is recorded; broken promises cost the government trust. Transfers are not taxed.

### subsidy - the treasury pays part of a price

`{"type":"subsidy","label":(""),"target":...,"fraction":Expr ("1"),"who":("true")}`

`target`: `food`, `wood`, `wares`, `ale`, `healthcare`, `education`, `rent`, `wage`. Whenever a person matching `who` (PERSON scope) buys the target, the treasury pays `fraction` (0 to 1, PERSON scope) of the price, as far as it has the coins. `"1"` makes it free at the point of use. `wage` subsidises the EMPLOYER of each matching worker (`who` is judged on the worker).

### price - a legal minimum or maximum

`{"type":"price","label":(""),"target":...,"min":Expr (""),"max":Expr (""),"who":("true"),"sanction":({})}`

`target` as for subsidy. `min` and `max` are in coins (leave the unused one `""`): per unit for goods, per visit for healthcare, per child per day for education, per home per day for rent, per worker per day for wage. Scope of `min`, `max`, `who` and `sanction.fine`: PERSON plus `price`, judged on the buyer, tenant or worker (so a minimum wage for adults only has `who: "is_adult"`). Sellers, landlords and employers may honour the limit or break it off the books and risk the sanction.

### status - a legal status and how it is gained and lost

`{"type":"status","name":...,"description":(""),"gain":([]),"lose":([])}`

A status is a licence, rank, class or registration: a named mark on a person which any expression in PERSON scope can test with `has('name')`. By itself it does nothing; other clauses give it meaning (a ban with `who: "!has('licence')"`, a transfer to those with `has('veteran')`). `name` is short snake_case. The town can keep at most 64 statuses.

`gain` is a list of routes; each only ever GRANTS:
- `{"by":"auto","when":Expr}` - each morning everyone matching `when` (PERSON scope) is given it. It is not taken away when `when` stops holding: add a `lose` rule for that.
- `{"by":"purchase","fee":Expr,"who":("true")}` - adults matching `who` may buy it for `fee` coins (paid to the treasury). Each buys only when it is worth it to THEM: when the acts it would permit them (judged from what they have lately wanted to do), and the payments and exemptions that turn on it, repay the fee within a few weeks. A status that confers only standing or the vote is worth nothing in that reckoning and will not be bought.
- `{"by":"appoint","by_office":...,"count":(0)}` - the holder of the named office (or the members of the named body) confers it, on at most `count` holders at a time (0 = no fixed number). A townsperson in that seat favours those they care for most; the player chooses for themselves.
- `{"by":"lottery","pool":Expr,"count":...,"period":("once")}` - `count` people drawn by lot from those matching `pool`.
- `{"by":"rank","score":Expr,"top":...,"pool":("true"),"period":("once")}` - the `top` highest by `score` among those matching `pool`.
- `{"by":"birth"}` - a child is born with it if a parent holds it.
For lottery and rank, `period` `"once"` draws when the statute takes effect and never again; `"day"`, `"week"` or `"year"` draws then and again each period, EACH DRAW REPLACING THE LAST (earlier holders in the pool lose it unless chosen again). For a draw that accumulates instead, use an event rule with `set_status`.

`lose` is a list: `{"by":"when","when":Expr}` (PERSON scope, checked each morning) or `{"by":"after_days","days":N}` (N days after it was gained). With no `lose` rule a status is kept for life. Repealing the statute that defines a status removes it from everyone.

### event - when something happens, or on a schedule, do things

`{"type":"event","label":(""),"trigger":...,"condition":("true"),"effects":[...]}`

- `trigger`: `{"on":"schedule","period":"day"|"week"|"year"|"once","weekday":(0),"hour":(9)}` - at `hour` every day; on `weekday` each week; on the first day of each year; or once when the statute takes effect. Or `{"on":"event","event":...}` with event one of `birth`, `death`, `marriage`, `coming_of_age`, `conviction`, `hire`, `immigration`, `election`, `enactment`; the person it happens to is the SUBJECT.
- `condition`: Expr, TOWN scope; on an event trigger also `subject.<person variable>` and `has(...)` about the subject. The effects run only if it holds.
- `effects`, carried out in order:
  - `{"do":"pay","from":PARTY,"to":PARTY,"amount":Expr}` - coins move from every payer to every payee. The amount is per payer-payee pair, reckoned on the payer when the payer is a person and otherwise on the payee. People pay what they can; the treasury pays in proportion if it is short.
  - `{"do":"set_status","whom":SELECTOR,"status":...,"on":(true)}` - give (or with `"on":false` remove) a status.
  - `{"do":"punish","whom":SELECTOR,"sanction":{...},"reason":("")}` - the sanction is carried out at once, without witnesses or trial.
  - `{"do":"move_property","select":Expr,"to":RECIPIENT,"compensation":(0)}` - as the `property` clause below.
  - `{"do":"seat","office":...,"whom":SELECTOR}` - the first person selected is installed in the office.
  - `{"do":"swap_homes","a":SELECTOR,"b":SELECTOR}` - the households of the first person each selector picks exchange homes (an owner-occupied home changes owner with it).
  - `{"do":"give","whom":SELECTOR,"good":"food"|"wood"|"wares"|"ale","quantity":Expr}` - the treasury buys that much of the good at market for each person selected, as far as the market and the treasury can supply.
- PARTY: `{"party":"treasury"}`, `{"party":"subject"}`, `{"party":"holder","office":...}`, or `{"party":"people", ...selector fields}`.
- SELECTOR: `{"filter":Expr ("true"),"pick":("all"),"by":Expr (""),"n":(1)}` with `pick` one of `all` (everyone matching `filter`), `random` (`n` of them by lot), `top` / `bottom` (the `n` highest / lowest by `by`), `subject` (the person the event happened to; `filter` is ignored). `filter` and `by` and every amount are PERSON scope, plus `subject.<person variable>` under an event trigger (e.g. `"id == subject.spouse"`).
- A rule on a schedule has no subject: do not use `subject` there.

### property - a one-off change of ownership

`{"type":"property","label":(""),"select":Expr,"to":RECIPIENT,"compensation":(0)}`

When the statute takes effect, every building matching `select` (PLACE scope) passes to the recipient. `compensation` is the fraction of its value paid to a private owner from the treasury (0 = seizure, 1 = purchase at full value). An owner who loses by it may refuse; the building is then taken only if an enforcer of the jurisdiction is willing to take it. With no enforcers, only owners who choose to obey give anything up.

RECIPIENT: `{"to":"state"}`; `{"to":"person","id":N}`; `{"to":"occupants"}` (the workers of a business become a co-operative; the household living in a home becomes its owner); `{"to":"auction"}` (sold to the richest household able to pay; proceeds to the treasury); `{"to":"landless"}` (households owning nothing: occupants first, then workers of the business, then the poorest); `{"to":"people", ...selector fields}` (one property each, in turn, to the households of those selected).

To single out one building use its id from the snapshot: `"id == 12"`. To keep property from being re-accumulated afterwards add a `conduct` clause forbidding `own_property`.

### office - create or replace an office (by name)

`{"type":"office","name":...,"powers":([]),"selection":({"by":"fixed"}),"term_days":(0),"salary":(0),"eligibility":("is_adult"),"holder":("")}`

- `powers`: any of `"decree"` (enact and repeal statutes alone, bypassing the procedure), `"command"` (direct enforcement units that name this office as commander), `"pardon"`, `"judge"` (decide cases when the court is a judge).
- `term_days`: 0 = for life. `salary`: coins a day from the treasury. `eligibility`: Expr, PERSON scope.
- `holder`: `""` to fill it by the selection rule, `"player"`, `"keep"` to leave the present holder, or a person's id as a string (`"12"`).
- SELECTION, one of: `{"by":"fixed"}` (nobody replaces the holder automatically); `{"by":"election","method":("plurality"),"franchise":("is_adult"),"weight":("1"),"candidacy":("is_adult")}` with method `plurality`, `runoff`, `ranked`, `approval`, `borda`, or (bodies only) `proportional`, and `weight` how much each ballot counts (e.g. `"wealth"`); `{"by":"lottery","pool":("is_adult")}`; `{"by":"heredity"}`; `{"by":"appointment","appointer":<office or body>}`; `{"by":"merit","score":Expr}`; `{"by":"cooptation"}`; `{"by":"auction"}`; `{"by":"force"}`. All expressions PERSON scope.
- Repealing the statute does not abolish the office: that takes `abolish`.

### body - create or replace a deliberative body (by name)

`{"type":"body","name":...,"seats":...,"selection":({"by":"fixed"}),"term_days":(0),"salary":(0),"eligibility":("is_adult"),"by_ward":(false)}`

`seats` 1 to 50; `salary` per member per day; `by_ward` true elects one member per ward rather than all at large. Selection as for offices.

### procedure - how laws are made in this jurisdiction

`{"type":"procedure","constitutional":(false),"proposers":[...],"steps":[...],"veto":(null)}`

- `constitutional`: false sets the procedure for ordinary statutes; true sets the one for statutes that create, replace or abolish offices, bodies and procedures.
- `proposers`: `{"who":"office","name":...}`, `{"who":"body","name":...}` (any member), `{"who":"initiative","franchise":("is_adult"),"signatures":<share of the franchise, 0 to 1>}`.
- `steps`, all of which must pass in order: `{"step":"assent","office":...}`; `{"step":"body","name":...,"threshold":(0.5)}`; `{"step":"referendum","franchise":("is_adult"),"weight":("1"),"threshold":(0.5),"turnout":(0)}`. A vote passes with MORE than `threshold` of the votes cast.
- `veto`: `{"office":...,"override_body":(""),"override_threshold":(0.667)}`; with no override body the veto is final.
- An office with the `decree` power bypasses all of this. Democracy by referendum is one step `referendum`; an oligarchy of the rich is a referendum with `franchise: "wealth_rank <= 8"`.

### unit - create or replace an enforcement unit (by name)

`{"type":"unit","name":...,"staff":...,"wage":(10),"fine_share":(0),"bounty":(0),"quota_per_week":(0),"quota_penalty":(0),"posts":("true"),"shift":("split"),"mandate":([]),"commander":(""),"armed":(true),"eligibility":("is_adult")}`

`staff` enforcers are hired at `wage` coins a day from the treasury. `fine_share` (0 to 1) of each fine and `bounty` coins per conviction go to the enforcer who brought the case; `quota_per_week` convictions are expected of each, with `quota_penalty` docked per shortfall - enforcers paid by results may find offences where there were none. `posts`: Expr, PLACE scope - where they patrol. `shift`: `split`, `day`, `evening`, `night`. `mandate`: exact titles of the statutes they enforce (empty = all). `commander`: an office with the `command` power, or `""`. Unpaid enforcers quit; underpaid ones take bribes. Repealing the statute disbands the unit.

### instrument - switch a tool of detection on or off

`{"type":"instrument","label":(""),"kind":...,"on":(true), ...fields of the kind}`

- `"kind":"informer_reward","share":(0),"flat":(0)` - whoever reports an offence that ends in conviction gets `share` of the fine plus `flat` coins.
- `"kind":"checkpoint","places":Expr` - enforcers stop and check everyone passing through matching places (PLACE scope).
- `"kind":"registry","of":"births"|"property"|"income"|"trade"|"residence"` - clerks keep a register; offences that leave a trace in it are far likelier to surface. Needs clerks.
- `"kind":"search","who":Expr,"per_week":N` - homes of matching people (PERSON scope) are searched about N times a week.
- `"kind":"watchpost","places":Expr` - a fixed post watching matching places day and night.
- `"kind":"inspectors","count":N,"wage":(10)` - inspectors who watch the enforcers themselves.
Being watched, searched and informed on weighs on people whether or not they have done anything.

### court - how guilt is decided

`{"type":"court","mode":"summary"}` (the arresting enforcer decides), `{"type":"court","mode":"judge","office":...}` (an office with the `judge` power hears each case), or `{"type":"court","mode":"jury","size":N,"pool":("is_adult")}` (a panel drawn by lot votes by its own view of the statute).

### assessment - an official examination of what people are like

`{"type":"assessment","name":...,"measures":...,"who":("is_adult"),"period":("once"),"cost":(1),"sanction":{...}}`

The only way the law can learn anything about a person's inner dispositions, and never more than roughly. Clerks examine each person matching `who` (PERSON scope) `once`, or again every `day`, `week` or `year`, and record a score from 0 to 1 that any statute can then read as `score("name")` (and `tested("name")` to ask whether a person has a score at all). Needs clerks in the jurisdiction (about six examinations per clerk per day).

- `measures` is one disposition: `comfort`, `leisure`, `wealth`, `family`, `community`, `autonomy`, `fairness`, `security`, `continuity`, `esteem` (how much the person cares about each of these), or `risk`, `patience`, `conformity`, `diligence`, `temperance`, `sociability` (how they go about things).
- `cost` is coins of clerk-time per examination, from the treasury. The score is the truth blurred by error: about 0.3 off at a cost of 1, about 0.1 off at a cost of 8 or more, better with research in administration. It is never exact.
- Being examined is an intrusion, and people who mind may refuse; `sanction` is what refusal brings.
- An untested person has no score: for them `score("x") < 0.4` and `score("x") > 0.4` are both false. Write `tested("x") && score("x") < 0.4`, or `!tested("x") || ...`, to say what you mean.
- This is how to aim a policy at what people are like rather than at a proxy on their record. It is still a proxy: it is noisy, and it measures dispositions, not conduct.

### clerks, abolish, research, public_works, mint, repeal, declaration

- `{"type":"clerks","count":N,"wage":(10)}` - the jurisdiction employs N clerks, who audit taxes and keep registers.
- `{"type":"abolish","name":...}` - abolish an existing office, body or enforcement unit by name.
- `{"type":"research","field":...,"per_day":N}` - spend up to N coins a day on scholars in one field: `agronomy` (farm output), `forestry`, `craft` (workshops and brewery), `medicine`, `pedagogy`, `building`, `administration` (audits and registers), `surveillance`, `arms`, `commerce` (terms of outside trade). Progress is slow and uncertain.
- `{"type":"public_works","label":(""),"jobs":N,"wage":N,"project":("amenities"),"who":("is_adult")}` - the state offers N jobs at that daily wage to people matching `who` (PERSON scope). `project`: `amenities` (makes the town pleasanter), `housing` (builds state-owned homes), `none`.
- `{"type":"mint","amount":N,"period":("once")}` - strike N new coins into the treasury once, or every `day`, `week` or `year`. This creates money.
- `{"type":"repeal","statutes":[ids]}` - strike statutes in force, by id from the snapshot.
- `{"type":"declaration","text":...,"rename_town":("")}` - a purely symbolic act (a motto, a holiday in name only), or a new name for the town.
"#;

const OUTRO: &str = r#"
## Before you answer

- Every name you use must exist: variables from the scope tables above, statuses defined by a `status` clause (in this statute or already in the snapshot), offices and bodies that exist or that this statute creates.
- Calibrate amounts to the snapshot. A fine of 5 coins is half a day's wage; 50 is a week's.
- Say in `summary` what the clauses do, not what the proposal hopes for.
- Put in `unmodeled` whatever you could not express, and in `notes` whatever you had to decide. Never invent mechanics.
- Output the statute as a single JSON object and nothing else.
"#;

/// The reference manual handed to whoever drafts statutes: the format, every clause, every variable.
pub fn manual() -> String {
    let mut out = String::with_capacity(40_000);
    out.push_str(INTRO);
    out.push_str("\n## Scopes\n\n### TOWN scope - the town and the moment (available in every scope)\n\n");
    table(&mut out, &TOWN_VARS);
    out.push_str("\n### PERSON scope - a person, plus everything in TOWN scope\n\n");
    table(&mut out, &PERSON_VARS);
    out.push_str(&format!("\nFunctions about the person: `{}('licensed_brewer')` - holds that legal status; `{}('Sovereign')` - holds that office; `{}('Council')` - sits in that body; `{}('industry')` - their recorded score (0-1) on that official assessment, if they have sat it; `{}('industry')` - whether they have a score.\n", PERSON_FUNCS[0], PERSON_FUNCS[1], PERSON_FUNCS[2], PERSON_FUNCS[3], PERSON_FUNCS[4]));
    out.push_str("\nNot available, by design: anything about what a person wants, believes or prefers - except through an `assessment` clause, which records a rough official score.\n");
    out.push_str("\n### ACT scope - a person doing something somewhere: everything in PERSON scope about the doer, plus\n\n");
    table(&mut out, &ACT_VARS);
    out.push_str("\nAct variables that do not apply to an action are null there. Only a conduct clause's `when` and its `sanction.fine` are in ACT scope.\n");
    out.push_str("\n### PLACE scope - a building, plus everything in TOWN scope\n\n");
    table(&mut out, &PLACE_VARS);
    out.push_str(CLAUSES);
    out.push_str("\n## Examples\n\nEach clause example is one element of `clauses`.\n");
    let examples = manual_examples();
    let mut last = "";
    for e in examples.iter().filter(|e| e.kind != "statute") {
        if e.kind != last {
            out.push_str(&format!("\n### {}\n\n", e.kind));
            last = e.kind;
        }
        out.push_str(&format!("{}:\n`{}`\n", e.what, e.json));
    }
    out.push_str("\n### Whole statutes\n");
    for e in examples.iter().filter(|e| e.kind == "statute") {
        out.push_str(&format!("\n{}:\n```json\n{}\n```\n", e.what, e.json));
    }
    out.push_str(OUTRO);
    out
}
