-- Rollback of 20261229110000_instant_own_domains.sql. Refuses to run while a project uses an own
-- domain or waits for one: the version before this one can only serve free addresses.
do $$
begin
  if exists (select 1 from public.instant_projects where domain is null and deleted_at is null)
    or exists (select 1 from public.instant_domains where status in ('remove','waiting','issuing','active')) then
    raise exception 'Projects with their own domain exist: keep this schema (the previous portal version works on it).';
  end if;
end $$;
drop function if exists public.instant_domain_relation(uuid, text);
drop table if exists public.instant_domains;
drop index if exists public.instant_projects_domain_live_idx;
update public.instant_projects set domain = slug || '.deleted' where domain is null or (deleted_at is not null and domain not like '%.kmerhosting.com');
alter table public.instant_projects alter column domain set not null;
alter table public.instant_projects add constraint instant_projects_domain_key unique (domain);
