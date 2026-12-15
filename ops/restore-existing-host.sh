#!/usr/bin/env bash
set -Eeuo pipefail

# Rehydrates managed LXD containers recorded in Supabase when a host is replaced.
: "${PGHOST:?PGHOST is required}"
: "${PGPORT:?PGPORT is required}"
: "${PGDATABASE:?PGDATABASE is required}"
: "${PGUSER:?PGUSER is required}"
: "${PGPASSWORD:?PGPASSWORD is required}"
: "${YTS_RESTORE_FROM_HOST:?YTS_RESTORE_FROM_HOST is required}"
: "${YTS_RESTORE_SSH_KEY:?YTS_RESTORE_SSH_KEY is required}"
: "${YTS_HOST_ID:?YTS_HOST_ID is required}"
: "${SERVER_IPV4:?SERVER_IPV4 is required}"

LXD_PROJECT="${LXD_PROJECT:-lxc-vps-hosting}"
RESTORE_SOURCE_HOST_ID="${YTS_RESTORE_SOURCE_HOST_ID:-$YTS_HOST_ID}"
RESTORE_SOURCE_USER="${YTS_RESTORE_SOURCE_USER:-root}"
RESTORE_SOURCE_PORT="${YTS_RESTORE_SOURCE_PORT:-22}"
RESTORE_SOURCE_PROJECT="${YTS_RESTORE_SOURCE_PROJECT:-}"
SSH_OPTS=(-i "$YTS_RESTORE_SSH_KEY" -p "$RESTORE_SOURCE_PORT" -o BatchMode=yes -o StrictHostKeyChecking=accept-new)

die() { printf 'restore-existing-host: %s\n' "$*" >&2; exit 1; }
sql() { psql -v ON_ERROR_STOP=1 -AtF $'\t' -h "$PGHOST" -p "$PGPORT" -U "$PGUSER" -d "$PGDATABASE" -c "$1"; }

[[ "$(id -u)" -eq 0 ]] || die "run as root"
[[ -r "$YTS_RESTORE_SSH_KEY" ]] || die "restore SSH key is not readable: $YTS_RESTORE_SSH_KEY"
command -v lxc >/dev/null || die "lxc is not installed"
command -v psql >/dev/null || die "psql is not installed"

ssh_cmd=(ssh "${SSH_OPTS[@]}" "${RESTORE_SOURCE_USER}@${YTS_RESTORE_FROM_HOST}")
if [[ -z "$RESTORE_SOURCE_PROJECT" ]]; then
  if "${ssh_cmd[@]}" "lxc project show '$LXD_PROJECT' --project default" >/dev/null 2>&1; then
    RESTORE_SOURCE_PROJECT="$LXD_PROJECT"
  elif "${ssh_cmd[@]}" "lxc project show 'yourtinyserver.com' --project default" >/dev/null 2>&1; then
    RESTORE_SOURCE_PROJECT="yourtinyserver.com"
  else
    die "source LXD project is unavailable"
  fi
fi
"${ssh_cmd[@]}" "lxc project show '$RESTORE_SOURCE_PROJECT' --project default" >/dev/null \
  || die "source LXD project is unavailable"

while IFS=$'\t' read -r instance_id order_id lxd_name instance_status _ssh_port private_ipv4; do
  [[ -n "$instance_id" ]] || continue

  if lxc info "$lxd_name" --project "$LXD_PROJECT" >/dev/null 2>&1; then
    printf 'restore-existing-host: %s already exists, skipping import\n' "$lxd_name"
  else
    printf 'restore-existing-host: importing %s\n' "$lxd_name"
    "${ssh_cmd[@]}" "lxc export '$lxd_name' - --project '$RESTORE_SOURCE_PROJECT'" \
      | lxc import - --project "$LXD_PROJECT"
  fi

  if [[ -n "$private_ipv4" ]]; then
    lxc config device override "$lxd_name" eth0 ipv4.address="$private_ipv4" --project "$LXD_PROJECT" >/dev/null 2>&1 || true
  fi
  if [[ "$instance_status" == "running" || "$instance_status" == "frozen" ]]; then
    lxc start "$lxd_name" --project "$LXD_PROJECT" >/dev/null 2>&1 || true
  else
    lxc stop "$lxd_name" --project "$LXD_PROJECT" --force >/dev/null 2>&1 || true
  fi

  # Reattach only after the container is present on the new host.
  sql "begin;
    update public.yts_instances
       set ssh_host='${SERVER_IPV4}', status=case when '${instance_status}'='frozen' then 'frozen' when '${instance_status}'='stopped' then 'stopped' else 'running' end, updated_at=now()
     where id='${instance_id}' and lxd_name='${lxd_name}';
    update public.yts_allocations
       set host_id='${YTS_HOST_ID}', status='active', released_at=null, updated_at=now()
     where instance_id='${instance_id}' and order_id='${order_id}';
    update public.yts_orders set host_id='${YTS_HOST_ID}', updated_at=now()
     where id='${order_id}' and status in ('paid','active');
    commit;"
done < <(sql "select i.id,coalesce(i.order_id::text,''),i.lxd_name,i.status,coalesce(i.ssh_port,0),coalesce(a.private_ipv4::text,'')
              from public.yts_instances i
              join public.yts_orders o on o.id=i.order_id
              left join public.yts_allocations a on a.instance_id=i.id and a.status in ('active','reserved')
             where i.status <> 'deleted' and o.host_id='${RESTORE_SOURCE_HOST_ID}'
             order by i.created_at")

printf 'restore-existing-host: completed for host %s (%s)\n' "$YTS_HOST_ID" "$SERVER_IPV4"
