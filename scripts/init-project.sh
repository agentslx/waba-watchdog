#!/usr/bin/env bash
# Turn a fresh copy of saas-template into a product repo: renames the project
# identifiers across the repo.
#
#   scripts/init-project.sh <slug> "<Product Name>"
#   scripts/init-project.sh acme-notes "Acme Notes"
#
# <slug>: lowercase letters, digits and dashes (3-40 chars, starts with a
# letter). Used for the Pulumi project and resource names, the default
# DynamoDB table, the SSM prefix, Cloudflare Pages/Worker names, the token
# audience, npm package names (`@<slug>/...`), the HTTP user agent and the
# config folder `~/.config/<slug>/`.
#
# What is renamed (exact, case-sensitive):
#   saas-template   -> <slug>                 (also `@saas-template/` npm scope)
#   saas_template   -> <slug with _>          (cookie and storage key prefix)
#   saastemplate    -> <slug without dashes>  (fake fixture ids)
#   SaaS Template   -> <Product Name>         (UI, emails, TOTP issuer, docs)
#   SaaS%20Template -> <Product Name, URL-encoded>
#
# Not touched: README.md (template usage, rewrite it for the product),
# docs/adr/0008-*, docs/runbooks/template-upstream.md and this script (they talk
# about the template itself), .git, node_modules, target, build output.
#
# Safe to re-run with the same arguments, e.g. after merging template updates
# from `upstream` that bring new `saas-template` identifiers.
set -euo pipefail

usage() { echo "usage: $0 <slug> \"<Product Name>\"" >&2; exit 2; }
[ $# -eq 2 ] || usage
SLUG="$1"
NAME="$2"

if ! [[ "$SLUG" =~ ^[a-z][a-z0-9-]{1,38}[a-z0-9]$ ]] || [[ "$SLUG" == *--* ]]; then
  echo "error: slug must match ^[a-z][a-z0-9-]{1,38}[a-z0-9]\$ without '--' (got '$SLUG')" >&2
  exit 2
fi
if [ -z "$NAME" ] || [[ "$NAME" == *$'\n'* ]]; then
  echo "error: product name must be one non-empty line" >&2
  exit 2
fi

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

SNAKE="${SLUG//-/_}"
FLAT="${SLUG//-/}"
URLNAME="$(NAME="$NAME" perl -MURI::Escape -e 'print uri_escape($ENV{NAME})' 2>/dev/null ||
  NAME="$NAME" python3 -c 'import os, urllib.parse; print(urllib.parse.quote(os.environ["NAME"]), end="")')"

export SLUG SNAKE FLAT NAME URLNAME

changed=0
while IFS= read -r -d '' f; do
  case "$f" in
    ./README.md | ./docs/adr/0008-* | ./docs/runbooks/template-upstream.md | ./scripts/init-project.sh) continue ;;
  esac
  # Text files only, and only those that still carry a template identifier.
  grep -Iq . "$f" || continue
  grep -qE 'saas-template|saas_template|saastemplate|SaaS Template|SaaS%20Template' "$f" || continue
  perl -pi -e '
    s/SaaS%20Template/$ENV{URLNAME}/g;
    s/SaaS Template/$ENV{NAME}/g;
    s/saas-template/$ENV{SLUG}/g;
    s/saas_template/$ENV{SNAKE}/g;
    s/saastemplate/$ENV{FLAT}/g;
  ' "$f"
  changed=$((changed + 1))
done < <(find . \
  \( -name .git -o -name node_modules -o -name target -o -name dist -o -name out -o -name .next \
     -o -name .astro -o -name .pulumi-state -o -name .dev-logs -o -name test-results -o -name playwright-report \) -prune \
  -o -type f -print0)

# Longer or shorter names change line lengths: let rustfmt re-wrap the Rust code
# so `make lint` stays green.
if command -v cargo >/dev/null 2>&1; then
  (cd backend && cargo fmt --all) || echo "warn: cargo fmt failed; run 'make fmt'" >&2
else
  echo "warn: cargo not found; run 'make fmt' before 'make lint'" >&2
fi

echo "Renamed identifiers in $changed files: saas-template -> $SLUG, \"SaaS Template\" -> \"$NAME\"."
cat <<EOF

Next steps:
  1. Reinstall so lockfiles and links match: make fe-install edge-install deploy-install
  2. Check: make lint test fe-lint fe-test
  3. Rewrite README.md and the landing copy (frontend/shared/i18n/messages/landing/*.json)
     and legal placeholders (frontend/landing/src/lib/legal-config.ts) for $NAME.
  4. Commit. Keep the template as the \`upstream\` remote to pull fixes later
     (README "Template updates"): git fetch upstream && git merge upstream/main,
     then re-run this script with the same arguments and commit.
EOF
