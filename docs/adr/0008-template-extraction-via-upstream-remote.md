# Generic SaaS foundation is extracted into a template repo

The generic foundation (shared modules, workspace, billing, admin shell, frontend shared/app/admin/landing shells, legal pages, analytics + consent, Pulumi, edge Worker, CI, docs and rules) is built in this repo first, then copied into a separate `saas-template` repo with product code removed. This repo then tracks the template as an `upstream` git remote so later template fixes can be merged in. Building in-product first keeps the foundation shaped by a real use case instead of guesses.

## Addendum (2026-12-27): how the extraction was done

The template repo was created from the product at one commit with product code removed (ingest, Meta webhooks, Observations, Recipient Hash, product nav and pages, product glossary terms, product ADRs, tickets) and neutral identifiers (`saas-template`, `SaaS Template`, `saas_template_*` cookies). The Plan catalog keeps its structure with example dimensions (projects, integrations, metered usage, AI credits). `scripts/init-project.sh` renames the identifiers for a new product. The original product, which has no shared history with the template, recorded the template once with `git merge -s ours --allow-unrelated-histories upstream/main` (a baseline that takes none of its files), so later template commits merge into it as normal diffs. Flow: `docs/runbooks/template-upstream.md`.
