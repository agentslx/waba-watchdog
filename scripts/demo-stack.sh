#!/usr/bin/env bash
# Local demo stack: real email-code sign-in, all APIs, app, admin portal, landing.
#
#   scripts/demo-stack.sh start      build + start everything (default)
#   scripts/demo-stack.sh backend    rebuild + restart only the Rust APIs
#   scripts/demo-stack.sh stop       stop everything
#   scripts/demo-stack.sh status     show what answers
#
# Ports (override with env): app 3100, admin 5174, landing 4321, APIs 8082-8088.
# Data lives in DynamoDB Local (`make db`, :8000). Logs: .dev-logs/.
# Login codes are not emailed locally: `scripts/login-code.sh` prints the last one.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
LOG="$ROOT/.dev-logs"
APP_PORT="${APP_PORT:-3100}"
ADMIN_PORT="${ADMIN_PORT:-5174}"
LANDING_PORT="${LANDING_PORT:-4321}"
BIN="$ROOT/backend/target/debug"
APIS=(auth workspace billing admin spend templates alerts)
mkdir -p "$LOG"
cd "$ROOT"

# Local-only fake keys come from the Makefile (`export NAME ?= value` lines).
eval "$(grep -E '^export [A-Z_]+ \?= ' Makefile | sed -E 's/^export ([A-Z_]+) \?= (.*)$/export \1="\2"/')"
export DYNAMODB_ENDPOINT="${DYNAMODB_ENDPOINT:-http://localhost:8000}"
export AWS_ACCESS_KEY_ID="${AWS_ACCESS_KEY_ID:-local}" AWS_SECRET_ACCESS_KEY="${AWS_SECRET_ACCESS_KEY:-local}" AWS_REGION="${AWS_REGION:-us-east-1}"
ORIGINS="http://localhost:$APP_PORT,http://localhost:$ADMIN_PORT"
export DEV_CORS_ORIGINS="$ORIGINS" AUTH_ALLOWED_ORIGINS="$ORIGINS"
export AUTH_COOKIE_SAME_SITE=Lax
export AUTH_MODE=jwt

stop_backend() {
  for a in "${APIS[@]}"; do pkill -f "^$BIN/$a\$" 2>/dev/null || true; done
}

stop_frontend() {
  pkill -f "next dev -p $APP_PORT" 2>/dev/null || true
  pkill -f "vite --port $ADMIN_PORT" 2>/dev/null || true
  pkill -f "astro dev --port $LANDING_PORT" 2>/dev/null || true
}

start_backend() {
  (cd backend && cargo build -q $(printf -- '-p %s ' "${APIS[@]}"))
  stop_backend
  sleep 1
  for a in "${APIS[@]}"; do nohup "$BIN/$a" </dev/null >"$LOG/$a.log" 2>&1 & done
}

start_frontend() {
  stop_frontend
  (cd frontend && pnpm install --frozen-lockfile >/dev/null)
  (cd frontend/app && NEXT_PUBLIC_AUTH_MODE=email nohup pnpm exec next dev -p "$APP_PORT" >"$LOG/app.log" 2>&1 &) </dev/null >/dev/null 2>&1
  (cd frontend/admin && VITE_AUTH_MODE=email nohup pnpm exec vite --port "$ADMIN_PORT" --strictPort >"$LOG/admin-ui.log" 2>&1 &) </dev/null >/dev/null 2>&1
  (cd frontend/landing && nohup pnpm exec astro dev --port "$LANDING_PORT" >"$LOG/landing.log" 2>&1 &) </dev/null >/dev/null 2>&1
}

status() {
  for u in "http://localhost:$APP_PORT/en/" "http://localhost:$ADMIN_PORT/" "http://localhost:$LANDING_PORT/"; do
    printf '%-32s %s\n' "$u" "$(curl -s -o /dev/null -w '%{http_code}' "$u" || echo down)"
  done
  for a in "${APIS[@]}"; do
    printf '%-32s %s\n' "api $a" "$(pgrep -f "^$BIN/$a\$" >/dev/null && echo running || echo stopped)"
  done
}

case "${1:-start}" in
  start)
    # Start DynamoDB Local only if nothing answers yet (recreating it wipes local data).
    if ! curl -s -o /dev/null "$DYNAMODB_ENDPOINT"; then
      docker compose up -d dynamodb >/dev/null 2>&1 || echo "warn: could not start DynamoDB Local (is Docker running?)"
    fi
    start_backend
    start_frontend
    sleep 20
    status
    echo "App http://localhost:$APP_PORT/en/  Admin http://localhost:$ADMIN_PORT  Landing http://localhost:$LANDING_PORT"
    ;;
  backend) start_backend; sleep 3; status ;;
  stop) stop_backend; stop_frontend; echo stopped ;;
  status) status ;;
  *) echo "usage: $0 [start|backend|stop|status]"; exit 2 ;;
esac
