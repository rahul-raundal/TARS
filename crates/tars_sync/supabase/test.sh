#!/usr/bin/env bash
# Runs setup.sql and test.sql in a throwaway Postgres. Needs Docker.
set -euo pipefail
cd "$(dirname "$0")"
name="tars-sync-test-$$"
docker run -d --rm --pull never --name "$name" -e POSTGRES_PASSWORD=test postgres:17-alpine > /dev/null
trap 'docker stop "$name" > /dev/null' EXIT
db() { docker exec -i "$name" psql -h 127.0.0.1 -U postgres -qAt -v ON_ERROR_STOP=1 "$@"; }
until docker exec "$name" pg_isready -q -h 127.0.0.1; do sleep 0.5; done

# The roles of Supabase, and the automatic grants that older projects have.
db <<'SQL'
create role anon;
create role authenticated;
create role service_role bypassrls;
grant usage on schema public to anon, authenticated, service_role;
alter default privileges in schema public grant all on tables to anon, authenticated, service_role;
alter default privileges in schema public grant execute on functions to anon, authenticated, service_role;
SQL
db < setup.sql
db < setup.sql 2> /dev/null # It must be safe to run again.
db < test.sql

# Two computers send at the same moment. One must wait, and then be refused.
push() {
    echo "set role service_role; begin;
    select public.tars_push('00000000-0000-0000-0000-000000000001', gen_random_uuid(), 1, 1206,
      gen_random_uuid(), '[{\"name\":\"race\",\"data\":\"AQID\"}]') ->> 'result';
    select pg_sleep(1); commit;" | db
}
both=$( (push & push & wait) | grep -v '^$' | sort | tr '\n' ' ')
[ "$both" = "behind saved " ] || { echo "two at once: $both" >&2; exit 1; }
echo "two at once: one saved, one refused"
