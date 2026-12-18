-- The portal connects as yts_app. Applied in production on 2026-12-18 (the first migration missed it).
revoke all on public.lxc_free_vps_requests from anon, authenticated;
grant select, insert, update, delete on public.lxc_free_vps_requests to yts_app;
grant all on public.lxc_free_vps_requests to service_role;
do $$
begin
  if not exists (select 1 from pg_policies where schemaname='public' and tablename='lxc_free_vps_requests' and policyname='yts_app_access') then
    create policy yts_app_access on public.lxc_free_vps_requests for all to yts_app using (true) with check (true);
  end if;
end $$;
