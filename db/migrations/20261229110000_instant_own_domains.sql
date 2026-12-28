-- Instant Deploy: the customer's own domain instead of a free KmerHosting address.
-- Additive: projects online on a free address keep it, and the portal version before this one keeps
-- working on this schema. Rollback: 20261229110000_instant_own_domains.down.sql.

-- A project has no address until its domain is verified. An address is unique among the projects
-- that exist: a deleted project no longer keeps its domain.
alter table public.instant_projects alter column domain drop not null;
alter table public.instant_projects drop constraint if exists instant_projects_domain_key;
create unique index if not exists instant_projects_domain_live_idx on public.instant_projects (lower(domain)) where deleted_at is null;

-- One row per domain a customer asked for on a project. See server/src/instant/domains.rs.
create table if not exists public.instant_domains (
  id uuid primary key default gen_random_uuid(),
  project_id uuid not null references public.instant_projects(id) on delete cascade,
  user_id uuid not null,
  host_id text not null references public.yts_hosts(id),
  domain text not null check (domain = lower(domain) and char_length(domain) between 4 and 253),
  -- remove: the record was there before the request, it must first disappear; waiting: for the A
  -- record; issuing: verified, certificate on its way; active: serves the project. The others are over.
  status text not null check (status in ('remove','waiting','issuing','active','expired','conflict','failed','released')),
  reason text,
  found text[] not null default '{}',
  certificate_name text,
  attempts integer not null default 0,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  expires_at timestamptz not null default now() + interval '48 hours',
  checked_at timestamptz,
  next_check_at timestamptz not null default now(),
  verified_at timestamptz,
  activated_at timestamptz,
  -- Since when an active domain has no A record at all.
  absent_since timestamptz
);
-- Waiting proves nothing, so several accounts may wait for one name; only one can hold it.
create unique index if not exists instant_domains_held_idx on public.instant_domains (domain) where status in ('issuing','active');
create unique index if not exists instant_domains_open_idx on public.instant_domains (project_id) where status in ('remove','waiting','issuing');
create unique index if not exists instant_domains_active_idx on public.instant_domains (project_id) where status = 'active';
create index if not exists instant_domains_project_idx on public.instant_domains (project_id, created_at desc);
create index if not exists instant_domains_name_idx on public.instant_domains (domain) where status in ('remove','waiting','issuing','active');
create index if not exists instant_domains_due_idx on public.instant_domains (next_check_at) where status in ('remove','waiting','issuing','active');

alter table public.instant_domains enable row level security;
revoke all on public.instant_domains from anon, authenticated;
grant select, insert, update, delete on public.instant_domains to yts_app, service_role;
drop policy if exists yts_app_access on public.instant_domains;
create policy yts_app_access on public.instant_domains for all to yts_app using (true) with check (true);

-- What KmerHosting already knows about a name, for the account that asks for it:
--   used   a VPS or an app serves it; other  it (or its parent domain) belongs to another account;
--   own    it (or its parent domain) belongs to this account; none  nothing.
-- The portal's role cannot read the registrar tables, hence security definer.
create or replace function public.instant_domain_relation(p_user uuid, p_domain text)
returns text
language sql
stable
security definer
set search_path = public, pg_temp
as $$
  with asked as (select lower(p_domain) as name),
  known as (
    select d.user_id, lower(d.domain_name) as name from domain_domains d where d.status = 'active' and d.registrar_environment = 'production'
    union all
    select d.user_id, lower(d.domain_name) from dashboard_legacy_domains d where d.status = 'active'
    union all
    select v.user_id, lower(v.domain) from yts_instance_domains v where v.status = 'active' and not coalesce(v.generated, false)
  ),
  related as (select k.user_id from known k, asked a where a.name = k.name or right(a.name, length(k.name) + 1) = '.' || k.name)
  select case
    when exists (select 1 from yts_instance_domains v, asked a where lower(v.domain) = a.name and v.status <> 'failed')
      or exists (select 1 from yts_instance_apps p, asked a where lower(p.domain) = a.name or lower(p.pending_domain) = a.name) then 'used'
    when exists (select 1 from related where user_id = p_user) then 'own'
    when exists (select 1 from related) then 'other'
    else 'none'
  end;
$$;
revoke all on function public.instant_domain_relation(uuid, text) from public, anon, authenticated;
grant execute on function public.instant_domain_relation(uuid, text) to yts_app, service_role;
