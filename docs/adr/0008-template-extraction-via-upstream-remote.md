# Generic SaaS foundation is extracted into a template repo

The generic foundation (shared modules, workspace, billing, admin shell, frontend shared/app/admin/landing shells, legal pages, analytics + consent, Pulumi, edge Worker, CI, docs and rules) is built in this repo first, then copied into a separate `saas-template` repo with product code removed. This repo then tracks the template as an `upstream` git remote so later template fixes can be merged in. Building in-product first keeps the foundation shaped by a real use case instead of guesses.
