#!/usr/bin/env bash
set -Eeuo pipefail

APP_DIR="${YTS_APP_DIR:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
MIGRATION="${1:-}"
# The migrations are in lxc/supabase/migrations of the private KmerHosting/kmerhosting-supabase;
# install.sh checks that folder out into .schema. Refresh it with: git -C .schema pull
SCHEMA_DIR="${YTS_SCHEMA_DIR:-$APP_DIR/.schema}"

[[ -f "$APP_DIR/.env" ]] || { echo "Missing $APP_DIR/.env" >&2; exit 1; }
env_value() {
  sed -n "s/^$1=//p" "$APP_DIR/.env" | tail -n 1
}
PGHOST="${PGHOST:-$(env_value PGHOST)}"
PGPORT="${PGPORT:-$(env_value PGPORT)}"
PGUSER="${PGUSER:-$(env_value PGUSER)}"
PGPASSWORD="${PGPASSWORD:-$(env_value PGPASSWORD)}"
PGDATABASE="${PGDATABASE:-$(env_value PGDATABASE)}"
PGSSLMODE="${PGSSLMODE:-$(env_value PGSSLMODE)}"
export PGPASSWORD PGSSLMODE="${PGSSLMODE:-require}"

apply_migration() {
  echo "Applying $(basename "$1")"
  psql --single-transaction -v ON_ERROR_STOP=1 -h "$PGHOST" -p "${PGPORT:-5432}" -U "$PGUSER" -d "${PGDATABASE:-postgres}" -f "$1"
}

if [[ -n "$MIGRATION" ]]; then
  [[ -f "$MIGRATION" ]] || { echo "Migration not found: $MIGRATION" >&2; exit 1; }
  apply_migration "$MIGRATION"
else
  for file in "$SCHEMA_DIR"/lxc/supabase/migrations/*.sql; do
    apply_migration "$file"
  done
fi
