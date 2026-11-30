# Society Simulation

A town of about ninety people with an economy and a government. You write laws in plain English; a clerk (a language model) turns each into a statute the simulation can run; the townspeople - each with their own preferences - obey, evade, inform, enforce, vote, legislate and, sometimes, revolt. You can follow any one of them through their day.

> **Second version under way.** The simulation core is being rebuilt for a town of thousands on a generated world (see [docs/DESIGN.md](docs/DESIGN.md)). `sim/` now holds the new core and the contracts of its modules; the first version's modules are under `sim/legacy/` for reference. Until the browser client is rebuilt against the new interface, `web/` and `server/` do not run against it; `npm test` and `npm run sim -- <seed> <days> <population> <print-every>` do.

## Running it

You need Node 20+ and a Rust toolchain with the `wasm32-unknown-unknown` target (`rustup target add wasm32-unknown-unknown`).

```
npm install
npm run build        # compiles the simulation to web/pkg/society.wasm
ANTHROPIC_API_KEY=... npm start
```

Then open http://localhost:5173.

Without an API key the game still runs; you can write statutes by hand in the editor (with worked examples) instead of asking the clerk. Environment variables: `PORT`, `SOCIETY_MODEL` (default `claude-opus-5-5`), `SOCIETY_EFFORT` (default `medium`).

Other commands:

```
npm test                       # the simulation's tests and the server's
npm run sim -- 1 120 10        # headless: seed 1, 120 days, a line every 10 days
```

## How it works

- **People.** Each person has sixteen base preferences - how much they care about comfort, leisure, wealth, family, community, autonomy, fairness, security, continuity and esteem, and how they go about things (risk, patience, conformity, diligence, temperance, sociability). Nothing else about what anyone wants is specified. Wanting a job, a drink, an office, a law or a revolt is derived by asking what serves those.
- **Foresight.** To judge something they have not lived through, people use a forecast: the world is copied, the change applied, both copies run forward a few weeks, and each person's wellbeing compared. Each reads the forecast imperfectly. How this works is a setting you can change.
- **Law.** A statute is data: bans and duties, taxes and payments, price rules, legal statuses, recurring events, offices and voting systems, enforcement units and surveillance, research budgets, official assessments. The player's laws and the townspeople's own laws are the same kind of thing and go through the same procedure. The state can see only what is on the record, never what someone privately wants.
- **Enforcement.** A law is only as strong as the people asked to uphold it. A witness decides whether to report, an enforcer whether to act, a judge or jury whether to convict - each by their own lights.
- **Government.** A new town lives a year under its founding charter before you take it in hand, so people have a life they are used to and judge your laws against it. You begin as Sovereign. Offices can be made elective, hereditary, drawn by lot, sold, or seized; councils can be created; wards can be ruled differently. You can lose your power by law or by uprising, and then choose to live as one townsperson with only that person's rights.
- **No scripted outcomes.** Nothing in the simulation says what a policy leads to. Whatever happens, happens because individuals did what suited them.

The simulation core is Rust compiled to WebAssembly and runs in your browser; the Node server only serves the page and relays the clerk's conversation, so it holds the API key and nothing else. See [docs/DESIGN.md](docs/DESIGN.md) for the architecture.

## Layout

- `sim/` - the simulation (Rust). `sim/src/api.rs` is the JSON command interface the browser uses.
- `web/` - the browser client (plain JavaScript modules, no build step).
- `server/` - static file server and the clerk endpoint.
- `docs/DESIGN.md` - design and the contracts between modules.
