# Template upstream

Products built from saas-template keep it as the git remote `upstream` and merge its fixes like any other branch (ADR-0008). Full commands: README "Start a product" and "Template updates".

## In the template repo

- Only generic code: no product names, no product features. Neutral identifiers: `saas-template`, `saas_template`, `SaaS Template`, `@saas-template/*`.
- Every change keeps all checks green (`make lint test test-dynamodb fe-lint fe-test fe-e2e edge-lint edge-test deploy-lint deploy-test`), all 6 locales (admin: en, vi).
- Commit to `main` in small, focused commits: products merge them as diffs, so a tidy commit is a tidy merge.

## In a product repo

```sh
git fetch upstream
git log --oneline HEAD..upstream/main   # what is new
git switch -c template-update
git merge upstream/main
scripts/init-project.sh <slug> "<Product Name>"   # products created with the script: renames new template identifiers
make lint test fe-lint fe-test
```

Products that existed before the template (no shared history) record it once with `git merge -s ours --allow-unrelated-histories upstream/main` (baseline, takes no files), then merge normally. If such a product uses identifiers the init script cannot produce (other cookie prefix or npm scope), rename by hand after the merge instead of running the script.
