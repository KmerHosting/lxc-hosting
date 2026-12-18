-- Multi-host LXC provisioning (#5) and Free VPS on manual approval (#6).
-- Applied by hand on the Supabase project (not by the server). Safe to run again.
-- Types checked against production: yts_hosts.id text, yts_orders.id / user ids uuid.

-- ---- Hosts ----
alter table public.yts_hosts
  add column if not exists sort_order int not null default 100,
  add column if not exists is_default boolean not null default false,
  add column if not exists status text not null default 'recommended',
  add column if not exists ssh_target text,            -- null = commands run locally (the portal's own host)
  add column if not exists public_ipv6 text,
  add column if not exists free_domain text,           -- e.g. host77.kmerhosting.com
  add column if not exists nginx_sites_dir text;       -- null = env YTS_NGINX_SITES_* as before

do $$
begin
  if not exists (select 1 from pg_constraint where conname = 'yts_hosts_status_check') then
    alter table public.yts_hosts add constraint yts_hosts_status_check
      check (status in ('recommended','high_demand','maintenance'));
  end if;
end $$;

create unique index if not exists yts_hosts_one_default on public.yts_hosts ((true)) where is_default;

-- ---- Instances: the host each server lives on ----
alter table public.yts_instances add column if not exists host_id text references public.yts_hosts(id);
update public.yts_instances set host_id = 'kmerhosting-server-1' where host_id is null;
alter table public.yts_instances alter column host_id set default 'kmerhosting-server-1';
create index if not exists yts_instances_host_id on public.yts_instances(host_id) where status <> 'deleted';

-- ---- Free VPS requests ----
create table if not exists public.lxc_free_vps_requests (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null,
  order_id uuid references public.yts_orders(id),
  host_id text not null references public.yts_hosts(id),
  distribution text not null,
  hostname text not null,
  ssh_public_key text,
  share_url text not null,
  share_note text,
  screenshot_path text not null,          -- object path in bucket free-vps-proofs
  status text not null default 'pending' check (status in ('pending','approved','rejected','cancelled')),
  reject_reason text check (reject_reason is null or char_length(reject_reason) <= 500),
  reviewed_by uuid,
  reviewed_at timestamptz,
  request_ip text,
  request_country text,
  provision_error text,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);
create unique index if not exists lxc_free_vps_requests_one_pending on public.lxc_free_vps_requests(user_id) where status = 'pending';
create index if not exists lxc_free_vps_requests_status on public.lxc_free_vps_requests(status, created_at desc);
create index if not exists lxc_free_vps_requests_user on public.lxc_free_vps_requests(user_id, created_at desc);
-- The approval worker's queue: approved and not yet turned into an order.
create index if not exists lxc_free_vps_requests_to_provision on public.lxc_free_vps_requests(reviewed_at) where status = 'approved' and order_id is null;

alter table public.lxc_free_vps_requests enable row level security;
do $$
begin
  if not exists (select 1 from pg_policies where schemaname = 'public' and tablename = 'lxc_free_vps_requests' and policyname = 'lxc_free_vps_requests_own') then
    create policy lxc_free_vps_requests_own on public.lxc_free_vps_requests for select using (auth.uid() = user_id);
  end if;
end $$;

-- ---- Private bucket for the share screenshots (5 MB, images only; admins read through signed URLs) ----
insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values ('free-vps-proofs', 'free-vps-proofs', false, 5242880, array['image/png','image/jpeg','image/webp'])
on conflict (id) do update set public = false, file_size_limit = excluded.file_size_limit, allowed_mime_types = excluded.allowed_mime_types;

-- After this migration (coordinator, by hand): insert the host77 row, then switch the default:
--   insert into public.yts_hosts (id,name,public_ipv4,enabled,max_vcpu,max_ram_mb,max_disk_gb,ssh_port_start,ssh_port_end,
--     ipv4_prefix,ipv4_host_start,ipv4_host_end,sort_order,is_default,status,ssh_target,public_ipv6,free_domain)
--   values ('host77','KmerHosting Server 2','77.216.160.185',true,<vcpu>,<ram_mb>,<disk_gb>,2202,2354,
--     '10.241.35.',102,254,1,false,'recommended','root@77.216.160.185','2a02:c207:2380:3546::1','host77.kmerhosting.com');
--   update public.yts_hosts set sort_order=2, status='high_demand', free_domain='host173.kmerhosting.com' where id='kmerhosting-server-1';
--   update public.yts_hosts set is_default=(id='host77');
