-- Reverts 20261218120000_multi_host_free_vps.sql. Run only with the previous server release
-- installed (it reads none of these columns). Screenshots in the bucket are not deleted.
drop table if exists public.lxc_free_vps_requests;
drop index if exists public.yts_instances_host_id;
alter table public.yts_instances drop column if exists host_id;
drop index if exists public.yts_hosts_one_default;
alter table public.yts_hosts drop constraint if exists yts_hosts_status_check;
alter table public.yts_hosts
  drop column if exists sort_order,
  drop column if exists is_default,
  drop column if exists status,
  drop column if exists ssh_target,
  drop column if exists public_ipv6,
  drop column if exists free_domain,
  drop column if exists nginx_sites_dir;
-- Remove the host77 row by hand once no allocation references it:
--   delete from public.yts_hosts where id='host77';
-- The bucket free-vps-proofs is kept (empty it in the dashboard first if it must go).
