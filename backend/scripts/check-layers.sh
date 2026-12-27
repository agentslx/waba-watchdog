#!/usr/bin/env bash
# Fails if domain code depends on infra, web, AWS or outer-layer code.
#
# Domain code = backend/features/*/src/domain/** (and `src/domain.rs`) and
# backend/shared/entities/**.
# Infra module crates are all named `infra-<module>` (Rust: `infra_<module>`),
# so any `infra_` path in domain code is a violation, whatever the import style.
# Also rejected:
# - web/runtime/AWS crates;
# - I/O and wall-clock time: `std::{env,fs,net,io,process,thread}`,
#   `SystemTime`, `Instant`, `UNIX_EPOCH` (time comes in as `now: i64`);
# - other feature crates (names read from `features/*/Cargo.toml`), any layer;
# - in features, any `crate::` path that is not `crate::domain` (allow-list:
#   `crate::Infra`, `crate::app`, `crate::data`, `crate::dev_seed`, ... all
#   fail), also when reached through `super::` past the `domain` module.
# Each file is read whole, so multi-line `use` groups are checked too
# (`use crate::{\n    data::X,\n};`). `//` comments are ignored.
#
# `shared/entities/Cargo.toml` must not declare infra/web/AWS crates in any
# dependency table, also not renamed (`db = { package = "infra-db" }`).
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
  [ -d features ] && find features \( -path '*/src/domain/*' -o -path '*/src/domain.rs' \) -name '*.rs'
  [ -d shared/entities ] && find shared/entities -name '*.rs'
  true
)

# Feature crate names (Rust form), `|`-separated, for the "no other feature" rule.
feature_crates=$(
  for m in features/*/Cargo.toml; do
    [ -f "$m" ] || continue
    awk -F'"' '/^\[package\]/ { p = 1; next } /^\[/ { p = 0 } p && /^[[:space:]]*name[[:space:]]*=/ { print $2; exit }' "$m"
  done | tr '-' '_' | paste -sd'|' -
)

if [ -n "$domain_files" ]; then
  # shellcheck disable=SC2086
  if hits=$(FEATURE_CRATES="$feature_crates" perl -0777 -ne '
      my $src = $_;
      $src =~ s{//[^\n]*}{}g;                       # drop line and doc comments
      my $file = $ARGV;
      my @hits;
      my $hit = sub {
        my ($pos, $what) = @_;
        my $line = 1 + (substr($src, 0, $pos) =~ tr/\n//);
        $what =~ s/\s+/ /g;
        push @hits, "$file:$line: $what";
      };

      # Banned crates, I/O and wall-clock time.
      my $io = qr/(?:env|fs|net|io|process|thread)\b/;
      my $re = qr/
          \binfra_\w+
        | \b(?:axum|lambda_http|lambda_runtime|tokio|tower|tower_http|hyper|reqwest|aws_\w+)\s*::
        | \bstd\s*::\s*(?:$io|\{[^;]*?[{,\s]$io)
        | \b(?:SystemTime|Instant|UNIX_EPOCH)\b
      /x;
      while ($src =~ /$re/g) { $hit->($-[0], $&) }

      # Other feature crates (a path that starts with the crate name).
      my @features = grep { length } split /\|/, ($ENV{FEATURE_CRATES} // "");
      my ($own) = $file =~ m{^features/[^/]+/} ? do {
        my ($dir) = $file =~ m{^features/([^/]+)/}; ($dir =~ tr/-/_/r)
      } : ("");
      for my $f (@features) {
        next if $f eq $own;
        while ($src =~ /(?<![:\w])\Q$f\E\s*::/g) { $hit->($-[0], $&) }
      }

      # Features: allow-list of `crate::` paths (only `crate::domain`), also
      # through `super::` chains that climb past the domain module.
      if ($file =~ m{^features/[^/]+/src/(.+)\.rs$}) {
        my @module = split m{/}, $1;
        pop @module if $module[-1] eq "mod";        # foo/mod.rs is module foo
        my $first_seg = sub {
          # Top-level names right after `::` (one name, or each item of a group).
          my ($pos) = @_;
          my $rest = substr($src, $pos);
          if ($rest =~ /^\s*(\w+)/) { return ($1) }
          return () unless $rest =~ /^\s*\{/;
          my ($depth, $item, @names) = (0, "", ());
          for my $c (split //, $rest) {
            if ($c eq "{") { $depth++; next if $depth == 1 }
            if ($c eq "}") { $depth--; last if $depth == 0 }
            if ($depth == 1 && $c eq ",") { push @names, $item; $item = ""; next }
            $item .= $c;
          }
          push @names, $item;
          return map { /^\s*(\w+)/ ? ($1) : () } @names;
        };
        while ($src =~ /\b(crate|super)((?:\s*::\s*super)*)\s*::/g) {
          my ($start, $end, $kind, $chain) = ($-[0], $+[0], $1, $2);
          my $climb = ($kind eq "super" ? 1 : 0) + (() = $chain =~ /super/g);
          my $at_root = $kind eq "crate" || $climb >= @module;
          next unless $at_root;
          for my $seg ($first_seg->($end)) {
            next if $seg eq "domain" || $seg eq "self";
            $hit->($start, substr($src, $start, $end - $start) . $seg);
          }
        }
      }
      print "$_\n" for @hits;
    ' $domain_files) && [ -n "$hits" ]; then
    echo "Layer violation: domain code must not depend on infra or outer layers:"
    echo "$hits"
    status=1
  fi
fi

# Shared entities must not declare infra/web/AWS deps (so they cannot leak them),
# in any dependency table: [dependencies], [dev-dependencies],
# [target.'..'.dependencies], or `[dependencies.<crate>]` headers; also not
# under another name (`package = "infra-db"`).
manifest=shared/entities/Cargo.toml
if [ -f "$manifest" ]; then
  if hits=$(awk '
      BEGIN { banned = "(infra[-_][a-z0-9_-]+|axum|lambda[-_](http|runtime)|tokio|tower|tower[-_]http|hyper|reqwest|aws[-_][a-z0-9_-]+)" }
      /^[[:space:]]*\[/ {
        header = $0
        in_deps = (header ~ /dependencies/)
        if (header ~ /dependencies\.(infra[-_]|axum|lambda[-_]|tokio|tower|hyper|reqwest|aws[-_])/) print FILENAME ":" NR ": " $0
        next
      }
      in_deps && $0 ~ ("^[[:space:]]*\"?" banned "\"?[[:space:]]*(\\.|=)") {
        print FILENAME ":" NR ": " $0
        next
      }
      in_deps && $0 ~ ("package[[:space:]]*=[[:space:]]*\"" banned "\"") {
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
