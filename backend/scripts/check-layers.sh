#!/usr/bin/env bash
# Fails if domain code depends on infra, web, AWS or outer-layer code.
#
# Domain code = backend/features/*/src/domain/** and backend/shared/entities/**.
# Infra module crates are all named `infra-<module>` (Rust: `infra_<module>`),
# so any `infra_` path in domain code is a violation, whatever the import style.
# Also rejected: web/runtime/AWS crates, direct env/fs/net I/O, and reaching
# into the feature's own `data` / `presentation` / `config` modules.
set -euo pipefail

cd "$(dirname "$0")/.."

forbidden='\binfra_[a-z0-9_]+|\b(axum|lambda_http|lambda_runtime|tokio|tower|tower_http|hyper|reqwest|aws_[a-z0-9_]+)::|\bstd::(env|fs|net)\b|\b(crate|super)(::super)*::(\{[^}]*\b)?(data|presentation|config)\b'

status=0

domain_dirs=$(find features -type d -path '*/src/domain' 2>/dev/null; echo shared/entities)
# shellcheck disable=SC2086
if hits=$(grep -rnE --include='*.rs' "$forbidden" $domain_dirs); then
  echo "Layer violation: domain code must not depend on infra or outer layers:"
  echo "$hits"
  status=1
fi

# Shared entities must not declare infra/web deps either (so they cannot leak them).
if hits=$(grep -nE '^\s*(infra-[a-z0-9-]+|axum|lambda_http|lambda_runtime|tokio|tower|tower-http|hyper|reqwest|aws-[a-z0-9-]+)\b' shared/entities/Cargo.toml); then
  echo "Layer violation: shared/entities/Cargo.toml depends on infra:"
  echo "$hits"
  status=1
fi

if [ "$status" -eq 0 ]; then
  echo "Layer check passed."
fi
exit "$status"
