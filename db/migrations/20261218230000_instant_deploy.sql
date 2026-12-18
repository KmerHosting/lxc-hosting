-- Instant Deploy (Vercel-like free service): projects, deployments, attached databases, the private
-- upload bucket, and instant labels in the free-subdomain registry (so VPS free domains and
-- Instant Deploy slugs can never collide). Rollback: 20261218230000_instant_deploy.down.sql.

-- Free-subdomain registry: instant slugs use [a-z0-9] (VPS labels stay hex) and purpose 'instant'.
alter table public.yts_subdomain_labels drop constraint if exists yts_subdomain_labels_label_check;
alter table public.yts_subdomain_labels add constraint yts_subdomain_labels_label_check check (label ~ '^[0-9a-z]{4,12}$');
alter table public.yts_subdomain_labels drop constraint if exists yts_subdomain_labels_purpose_check;
alter table public.yts_subdomain_labels add constraint yts_subdomain_labels_purpose_check check (purpose = any (array['app','domain','instant']));

create table if not exists public.instant_projects (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null,
  name text not null check (char_length(name) between 1 and 64),
  slug text not null unique check (slug ~ '^[0-9a-z]{4,12}$'),
  host_id text not null references public.yts_hosts(id),
  domain text not null unique,
  source_type text not null check (source_type in ('zip','git')),
  git_url text,
  git_branch text,
  git_token_enc text,
  root_dir text not null default '',
  framework text,
  runtime text,
  build_cmd text,
  start_cmd text,
  output_dir text,
  port integer check (port between 1 and 65535),
  env jsonb not null default '{}'::jsonb,
  status text not null default 'queued' check (status in ('queued','building','live','failed','suspended','deleting')),
  status_reason text,
  error_code text,
  disk_bytes bigint not null default 0,
  container text,
  private_ipv4 text,
  runtime_state text not null default 'none' check (runtime_state in ('none','running','stopped')),
  suspended_by_admin boolean not null default false,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  deleted_at timestamptz
);
create index if not exists instant_projects_user_idx on public.instant_projects (user_id) where deleted_at is null;
create index if not exists instant_projects_status_idx on public.instant_projects (status) where deleted_at is null;

create table if not exists public.instant_deployments (
  id uuid primary key default gen_random_uuid(),
  project_id uuid not null references public.instant_projects(id) on delete cascade,
  user_id uuid not null,
  trigger text not null check (trigger in ('upload','git','redeploy')),
  source_object text,
  status text not null default 'queued' check (status in ('queued','building','live','failed','canceled')),
  error_code text,
  error_message text,
  fix_hint text,
  log_object text,
  log_text text,
  detected jsonb,
  created_at timestamptz not null default now(),
  started_at timestamptz,
  finished_at timestamptz
);
create index if not exists instant_deployments_project_idx on public.instant_deployments (project_id, created_at desc);
create index if not exists instant_deployments_queue_idx on public.instant_deployments (created_at) where status in ('queued','building');
create index if not exists instant_deployments_user_idx on public.instant_deployments (user_id, created_at desc);

create table if not exists public.instant_databases (
  id uuid primary key default gen_random_uuid(),
  project_id uuid not null references public.instant_projects(id) on delete cascade,
  engine text not null check (engine in ('postgres','mysql','mongodb','redis')),
  container text not null,
  private_ipv4 text,
  size_bytes bigint not null default 0,
  env_keys text[] not null default '{}',
  secret_enc text,
  status text not null default 'creating' check (status in ('creating','ready','failed','deleting')),
  status_reason text,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  unique (project_id, engine)
);
create index if not exists instant_databases_project_idx on public.instant_databases (project_id);

alter table public.instant_projects enable row level security;
alter table public.instant_deployments enable row level security;
alter table public.instant_databases enable row level security;

-- Owners read their own rows (never the encrypted columns: see the column grants below).
drop policy if exists instant_projects_own on public.instant_projects;
create policy instant_projects_own on public.instant_projects for select to authenticated using (auth.uid() = user_id and deleted_at is null);
drop policy if exists instant_deployments_own on public.instant_deployments;
create policy instant_deployments_own on public.instant_deployments for select to authenticated using (auth.uid() = user_id);
drop policy if exists instant_databases_own on public.instant_databases;
create policy instant_databases_own on public.instant_databases for select to authenticated
  using (exists (select 1 from public.instant_projects p where p.id = project_id and p.user_id = auth.uid()));

revoke all on public.instant_projects, public.instant_deployments, public.instant_databases from anon, authenticated;
grant select (id,user_id,name,slug,host_id,domain,source_type,git_url,git_branch,root_dir,framework,runtime,build_cmd,start_cmd,
  output_dir,port,status,status_reason,error_code,disk_bytes,runtime_state,created_at,updated_at,deleted_at)
  on public.instant_projects to authenticated;
grant select (id,project_id,user_id,trigger,status,error_code,error_message,fix_hint,detected,created_at,started_at,finished_at)
  on public.instant_deployments to authenticated;
grant select (id,project_id,engine,size_bytes,env_keys,status,created_at,updated_at) on public.instant_databases to authenticated;

-- The LXC portal (yts_app, no bypassrls) writes everything.
grant select, insert, update, delete on public.instant_projects, public.instant_deployments, public.instant_databases to yts_app;
drop policy if exists yts_app_access on public.instant_projects;
create policy yts_app_access on public.instant_projects for all to yts_app using (true) with check (true);
drop policy if exists yts_app_access on public.instant_deployments;
create policy yts_app_access on public.instant_deployments for all to yts_app using (true) with check (true);
drop policy if exists yts_app_access on public.instant_databases;
create policy yts_app_access on public.instant_databases for all to yts_app using (true) with check (true);

-- Private bucket for uploaded archives and build logs (deleted after the build; 500 MB max).
insert into storage.buckets (id, name, public, file_size_limit)
values ('instant-uploads', 'instant-uploads', false, 524288000)
on conflict (id) do update set public = false, file_size_limit = excluded.file_size_limit;
