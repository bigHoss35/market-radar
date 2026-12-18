# Frontend architecture

## Decision

Use React with TypeScript and Vite for the v2 portfolio UI. Node.js is the build,
test and developer toolchain; it is not a second application backend. The Rust
service owns APIs, replay sessions and authorization. Start as a static client
application because the first demo is read-only and does not need server-side
rendering complexity.

## Product surfaces

- **Market now:** a minimal, continuously refreshed watch surface for quote,
  spread, market state, freshness, and feed coverage. Selecting one stock reveals
  company → security → listing identity and source timing one layer at a time.
- **Timeline and replay:** play, pause, step, rewind, speed, knowledge/event-time
  switch, checkpoint and current semantic state.
- **Evidence explorer:** observation/claim distinction, source receipts,
  corroboration/conflicts and lineage graph.
- **Entity/state view:** identifiers, state-machine definition, current and
  historical states, transition reasons.
- **Intake health:** connector status, freshness, gaps, quarantines, duplicates,
  late data and policy class.
- **Prediction registry:** target/horizon/as-of, model card, dataset lineage,
  evaluation and limitations.
- **Simulation lab:** scenario editor, explicit assumptions, baseline comparison,
  deterministic result and audit bundle.
- **Archive/audit:** manifests, integrity, replay/restore checks and findings.
- **Config studio:** ontology/SHACL-derived forms, diff, validation and impact;
  read-only in the public demo, with an explicitly enabled loopback-only local
  editor for development sessions.
- **Question bar:** constrained natural-language questions with interpretation,
  citations and “open in replay.”

## API and state contracts

- REST/JSON for entities, configs, manifests, query plans and snapshots.
- Server-Sent Events first for one-way replay progress and live intake health;
  WebSocket only if later bidirectional control proves necessary.
- The first dashboard polls bounded dashboard and replay endpoints every 1.5
  seconds, follows newly archived points at the live edge, and provides
  play/pause/step/scrub controls over the stored session. It falls back to an
  explicitly fictional browser preview. A connected feed will move to SSE
  after sequence recovery, backpressure, heartbeat, and browser-resume tests.
- Bulk day projections are immutable compressed assets keyed by fingerprints.
- Generate TypeScript types from a versioned API schema and contract-test them
  against Rust serialization.
- Keep server/domain state in query caches; keep only ephemeral view controls in
  local component state. URLs encode selected entity, scenario and time so a
  portfolio reviewer can share a reproducible view.

## Ontology-driven UI

SHACL owns validation constraints. Separate UI RDF metadata owns labels, groups,
widgets, ordering and help text. A supported subset generates forms; exceptional
visualizations remain hand-built components. The UI displays the active config,
ontology, shapes and projection fingerprints and can show a human-readable diff.

## Design and accessibility

Build a small component system around semantic badges for observation, claim,
prediction, decision and paper action. Use color plus text/icon, keyboard-complete
controls, visible focus, reduced-motion playback and accessible tables/graphs.
Lineage graphs always have a textual/tree alternative.

## Performance and failure behavior

- Virtualize long timelines and tables; aggregate graph views progressively.
- Load a day manifest and coarse index before detailed artifacts.
- Cancel stale queries during scrubbing and cache immutable fingerprinted assets.
- Show partial/stale/offline states explicitly; do not replace missing data with
  zero or hide connector gaps.
- Keep the live observation view separate from sealed replay and simulation.
  New feed messages update the dashboard but cannot mutate an in-progress
  evaluation's event tape.
- Set performance budgets for initial load, playback frame work and memory.

## Testing

Use TypeScript type checks, component/unit tests, accessibility checks and
Playwright browser tests. Golden E2E flows cover day replay, state explanation,
evidence traversal, scenario comparison, manifest verification and public-demo
read-only boundaries. Visual snapshots are reviewed, not blindly updated.

## Runtime config editing boundary

The local editor exposes seven credential-free policy families: source
arbitration, bounded runtime capacity, evidence state rules, semantic market
states, fictional strategy rules, paper-simulation limits, and
ingestion/storage. It never accepts a secret or enables a broker. The service
defaults to read-only and permits mutation only when `--allow-config-edits true`
is passed on a numeric loopback bind. Validation executes the candidate against
the fictional event tape; activation uses optimistic fingerprint comparison and
persists an immutable snapshot plus audit record. Hot families swap immediately.
Ingestion/storage changes are durable but explicitly wait for a controlled
restart.

This editor is a local development tool, not the production promotion model.
Remote changes will be proposed as versioned config, reviewed in Git, and
deployed through CI/GitOps with authenticated authorization and immutable audit.

## Work in now

1. Generate the presentation metadata and supported forms from RDF UI metadata
   and SHACL rather than maintaining the first JSON projection by hand.
2. Publish an explicit OpenAPI contract and generate shared client fixtures.
3. Add authenticated config proposal/promotion; keep the public demo read-only.
4. Add large-timeline virtualization and degraded-network browser tests.
5. Deploy the fictional static client and isolated read-only API.

## References

- React TypeScript guidance: <https://react.dev/learn/typescript>
- Vite production builds: <https://vite.dev/guide/build>
- Playwright test documentation: <https://playwright.dev/docs/intro>

