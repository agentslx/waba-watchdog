#!/usr/bin/env bash
# Fails if domain code depends on infra, web, AWS or outer-layer code.
#
# Domain code = backend/features/*/src/domain/** and backend/shared/entities/**.
# Infra module crates are all named `infra-<module>` (Rust: `infra_<module>`),
# so any `infra_` path in domain code is a violation, whatever the import style.
# Also rejected: web/runtime/AWS crates, direct env/fs/net I/O, and reaching
# into the feature's composition root or outer layers (`crate::Infra`,
# `crate::app`, `crate::{data,presentation,config}`, also via `super::`).
# Each file is read whole, so multi-line `use` groups are checked too
# (`use crate::{\n    data::X,\n};`). `//` comments are ignored.
#
# `shared/entities/Cargo.toml` must not declare infra/web/AWS crates in any
# dependency table.
#
# `--self-test`: runs the check on `scripts/check-layers-fixtures/`; every
# `bad-*` fixture must fail and every `good-*` fixture must pass.
#
# `LAYER_ROOT=<dir>`: check that tree instead of `backend/` (self-test).
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"

if [ "${1:-}" = "--self-test" ]; then
  failed=0
  for fixture in "$here"/check-layers-fixtures/*/; do
    name=$(basename "$fixture")
    # A bad fixture counts as rejected only with a reported violation (not a crash).
    if out=$(LAYER_ROOT="$fixture" "$0" 2>&1); then
      result=pass
    elif grep -q '^Layer violation' <<<"$out"; then
      result=fail
    else
      result=crash
    fi
    case "$name" in
      bad-*) [ "$result" = fail ] || { echo "self-test: $name was not rejected"; failed=1; } ;;
      good-*) [ "$result" = pass ] || { echo "self-test: $name was rejected"; failed=1; } ;;
    esac
  done
  [ "$failed" -eq 0 ] && echo "Layer check self-test passed."
  exit "$failed"
fi

cd "${LAYER_ROOT:-$here/..}"

status=0

domain_files=$(
  [ -d features ] && find features -path '*/src/domain/*' -name '*.rs'
  [ -d shared/entities ] && find shared/entities -name '*.rs'
  true
)

if [ -n "$domain_files" ]; then
  # shellcheck disable=SC2086
  if hits=$(perl -0777 -ne '
      my $src = $_;
      $src =~ s{//[^\n]*}{}g;                       # drop line and doc comments
      my $seg = qr/(?:data|presentation|config|Infra|app)\b/;
      my $re = qr/
          \binfra_\w+
        | \b(?:axum|lambda_http|lambda_runtime|tokio|tower|tower_http|hyper|reqwest|aws_\w+)\s*::
        | \bstd\s*::\s*(?:(?:env|fs|net)\b|\{[^;]*?[{,\s](?:env|fs|net)\b)
        | \b(?:crate|super)(?:\s*::\s*super)*\s*::\s*(?:$seg|\{(?:[^;]*?[{,])?\s*$seg)
      /x;
      while ($src =~ /$re/g) {
        my $line = 1 + (substr($src, 0, $-[0]) =~ tr/\n//);
        (my $hit = $&) =~ s/\s+/ /g;
        print "$ARGV:$line: $hit\n";
      }
    ' $domain_files) && [ -n "$hits" ]; then
    echo "Layer violation: domain code must not depend on infra or outer layers:"
    echo "$hits"
    status=1
  fi
fi

# Shared entities must not declare infra/web/AWS deps (so they cannot leak them),
# in any dependency table: [dependencies], [dev-dependencies],
# [target.'..'.dependencies], or `[dependencies.<crate>]` headers.
manifest=shared/entities/Cargo.toml
if [ -f "$manifest" ]; then
  if hits=$(awk '
      /^[[:space:]]*\[/ {
        header = $0
        in_deps = (header ~ /dependencies/)
        if (header ~ /dependencies\.(infra[-_]|axum|lambda[-_]|tokio|tower|hyper|reqwest|aws[-_])/) print FILENAME ":" NR ": " $0
        next
      }
      in_deps && /^[[:space:]]*"?(infra[-_][a-z0-9_-]+|axum|lambda[-_](http|runtime)|tokio|tower|tower[-_]http|hyper|reqwest|aws[-_][a-z0-9_-]+)"?[[:space:]]*(\.|=)/ {
        print FILENAME ":" NR ": " $0
      }
    ' "$manifest") && [ -n "$hits" ]; then
    echo "Layer violation: $manifest depends on infra/web/AWS:"
    echo "$hits"
    status=1
  fi
fi

if [ "$status" -eq 0 ]; then
  echo "Layer check passed."
fi
exit "$status"
