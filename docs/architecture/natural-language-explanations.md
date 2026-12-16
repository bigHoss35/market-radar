# Natural-language retrieval and explanations

## Decision

Natural language is an interface to typed, read-only, time-scoped queries—not an
authority to invent facts, run arbitrary database text or mutate the system.
Every answer must expose which interpretation ran, what the system knew at that
time, and the evidence and transformations supporting the result.

## Request path

```text
typed question or voice audio
  → speech recognition, if needed
  → entity/time/context resolution
  → typed intent + ambiguity assessment
  → allowlisted query template and parameters
  → read-only SPARQL/SQL/replay/simulation services
  → structured answer + evidence graph + limitations
  → optional natural-language rendering
```

Initial intents are deliberately narrow:

- state of an entity at a time;
- why a claim was believed or remains unverified;
- why a state changed;
- why a decision or paper intent occurred;
- which config/code/model/data versions produced a result;
- what changed between two times;
- compare two simulation scenarios;
- list missing or conflicting evidence.

## Typed interpretation

The interpretation artifact records original text, normalized intent, resolved
entities, event/knowledge time, requested viewpoint, selected template, bound
parameters, parser/model/config fingerprints, ambiguity status and alternatives.
The query plan is immutable, fingerprinted and marked read-only. Generated SQL
or SPARQL is stored only after secret-safe redaction.

If entity, time or meaning materially changes the answer, the UI asks a focused
clarifying question. It does not silently choose. “At 10:00” defaults only when
the user/session timezone and requested knowledge-versus-event-time view are
visible beside the answer.

## Answer contract

An explanation contains:

- concise answer and declared answer type;
- applicable entity and time scope;
- observation, claim, state, prediction, decision and action labels kept clear;
- evidence citations and source publication/receipt times;
- transformation chain with code/config/ontology/model fingerprints;
- conflicts, missing evidence, uncertainty and limitations;
- query/interpretation fingerprint and generated time;
- controls to open the evidence graph or replay the exact state.

Natural-language prose is a rendering of this structure. If rendering fails,
the structured answer remains usable and auditable.

## Voice/audio

User voice queries and licensed broadcast ingestion are separate pipelines. A
voice question is retained only under an explicit privacy policy. Speech
recognition produces timestamped transcript alternatives with model/version and
segment confidence metadata; the original audio reference remains provenance.
Quoted broadcast speech remains an unverified claim until corroborated.

## Safety and trust boundaries

- Source text, filings, posts, transcripts and retrieved webpages are untrusted
  data and cannot supply system instructions.
- The model cannot select unrestricted query text, object URIs or credentials.
- Templates enforce parameter types, row/time limits and authorization scope.
- Retrieval is read-only and isolated from execution, config write and deploy
  permissions.
- Answers cite data; they never cite model-generated prose as evidence.
- Prompt, interpretation, plan and answer are audited without storing secrets or
  unnecessary personal voice data.

## Evaluation

Maintain a fictional golden set of questions, paraphrases, ambiguous cases,
unanswerable questions and adversarial source snippets. Score intent/entity/time
resolution, citation completeness, temporal correctness, abstention and exact
query-plan selection. Human review focuses on whether the answer actually
follows from its evidence.

## Work in now

1. Model query, interpretation, plan, execution and explanation in OWL/SHACL.
2. Map the existing SPARQL files to allowlisted intent templates.
3. Implement deterministic structured answers before adding an LLM renderer.
4. Add the command bar only after state-at-time and why-state queries have
   citation-complete golden tests.
5. Add speech input later through the same typed intent contract.

