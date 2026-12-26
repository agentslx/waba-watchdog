# 19 — Extract the saas-template repo

Spec: `.scratch/waba-watchdog-mvp/spec.md`

**What to build:** The generic foundation is copied into a separate saas-template repo with all product code removed and a rename/init script; this repo adds it as an upstream remote so template fixes can be merged later (ADR-0008).

**Blocked by:** 05, 10, 11, 12, 15, 18, 43, 44

**Status:** ready-for-agent

- [ ] Template keeps: shared modules (except meta-graph), workspace, billing, admin, frontend shared/app/admin/landing shells, legal pages, analytics, edge Worker, Pulumi, CI, docs and rules
- [ ] Product code removed: ingest, templates, spend, alerts, meta-graph, Rate Card
- [ ] Init script renames project identifiers; template README explains usage
- [ ] Template builds, tests and deploys on its own
- [ ] This repo has the template as `upstream`; a test merge works
