# Domain Docs

How the engineering skills should consume this repo's domain documentation when exploring the codebase.

## Before exploring, read these

This repo is **single-context**, and upstream keeps neither a `GLOSSARY.md` nor ADRs. Its vocabulary and decisions live in its own docs, so read those instead:

- **`CLAUDE.md`** (project rules) and the docs it points to: `ROADMAP.md`, `docs/gaps.md`, `docs/parity-checklist.md`, `docs/target-app-parity.md`.
- **The feature doc for the area you touch**, for example `docs/faces.md` for People and faces (face, unnamed face, suggestion, confirm, person), `docs/control-protocol.md`, `docs/background-tasks.md`.
- **`docs/agents/GLOSSARY.md`**: the fork's own glossary, for how the fork relates to upstream (divergence, converge, claims, check-in). It lives on the `agent-local` branch with these docs and never goes upstream. Add and sharpen terms there.
- **`GLOSSARY.md`** at the repo root and **`docs/adr/`**, should upstream ever add them.

If any of these files don't exist, **proceed silently**. Don't flag their absence. Don't add a root `GLOSSARY.md` or rename LightCraft's own concepts: that vocabulary is upstream's, kept in its docs. Record changed behaviour in the project's own docs, following its conventions.

## File structure

```
/
├── CLAUDE.md, ROADMAP.md
├── docs/            ← feature docs, parity tracker, gaps (the vocabulary source)
└── crates/, apps/
```

## Use the project's vocabulary

When your output names a domain concept (in an issue title, a refactor proposal, a hypothesis, a test name), use the term the project's docs and code already use. Don't drift to synonyms, and don't rename existing concepts.

If the concept you need has no existing term, that's a signal: either you're inventing language the project doesn't use (reconsider) or there's a real gap (name it plainly and say it is new).

## Flag conflicts with documented decisions

If your output contradicts a rule in `CLAUDE.md` or a decision recorded in a feature doc, surface it explicitly rather than silently overriding it.
