# Template upstream (saas-template)

The generic foundation lives in the `saas-template` repo (ADR-0008). Products track it as the git remote `upstream` and merge its fixes like any other branch.

## Where it is

- Local: `/Users/hainv8196/Dropbox/PersonalProjects/saas-template` (branch `main`).
- Remote `upstream` in product repos. Until the template has a hosted repo it points at the local path; after it is published, repoint it: `git remote set-url upstream <saas-template repo URL>`.

## One-time baseline (product that existed before the template)

WABA Watchdog was built first and the template was extracted from it, so the two histories are unrelated. Record the template once without taking any of its files:

```sh
git remote add upstream /Users/hainv8196/Dropbox/PersonalProjects/saas-template
git fetch upstream
git merge -s ours --allow-unrelated-histories upstream/main -m "Merge saas-template upstream (baseline, ours)"
```

`-s ours` keeps the product tree unchanged; the merge only makes the template's `main` an ancestor. Done in this repo on 2026-12-27.

## Pull template fixes

```sh
git fetch upstream
git log --oneline HEAD..upstream/main        # what is new in the template
git switch -c template-update
git merge upstream/main
make lint test fe-lint fe-test               # plus the suites the change touches
```

- Only template commits made after the baseline come in, as normal diffs.
- The template uses neutral identifiers (`saas-template`, `SaaS Template`, `saas_template_*` cookies, `@saas-template/*` packages, example Plan limits `projects`/`integrations`). When a fix brings such a name into a file, change it to ours (`waba-watchdog`, `WABA Watchdog`, `waba_*`, `@waba/*`, `wabas`/`phone_numbers`) before committing. Do not run the template's `scripts/init-project.sh` here: our identifiers differ in more than the slug (cookie prefix `waba_`, npm scope `@waba`).
- Conflicts: keep our product-specific content (copy, Plan catalog, product features), take the template's generic fix. The `resolving-merge-conflicts` skill helps.

## Send a fix to the template

Generic fixes (shared modules, auth, workspace, billing, admin, shells, edge, deployment, CI, rules) belong in the template first:

1. Make the fix in the template repo on a branch, with neutral names; run its checks (`make lint test fe-lint fe-test ...`); merge to `main`.
2. In each product: "Pull template fixes" above.

A fix made in the product first can be ported by hand (or `git format-patch` + `git am` with the paths and names adjusted) into the template.
