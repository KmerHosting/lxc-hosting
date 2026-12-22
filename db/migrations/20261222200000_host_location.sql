-- Where each LXC host is. Adding a host in another country only needs these three values: the order
-- pages, the dashboard and new invoices follow. Rollback: 20261222200000_host_location.down.sql.
alter table public.yts_hosts
  add column if not exists country_code text check (country_code ~ '^[A-Z]{2}$'),
  add column if not exists continent_code text check (continent_code in ('AF','AS','EU','NA','OC','SA')),
  add column if not exists location text check (char_length(location) between 1 and 80);

comment on column public.yts_hosts.location is 'English place name printed on invoices and receipts, e.g. France, Europe';

update public.yts_hosts set country_code='FR', continent_code='EU', location='France, Europe'
 where id in ('host77','kmerhosting-server-1') and location is null;

-- New invoices and receipts keep the place their server had when they were issued, so a later move
-- never changes them. Documents issued before this migration have no serverLocation.
create or replace function public.yts_set_document_location() returns trigger
language plpgsql set search_path = public, pg_temp as $$
declare v_location text;
begin
  if new.order_id is null or new.metadata ? 'serverLocation' then return new; end if;
  select h.location into v_location
    from public.yts_orders o
    left join public.yts_instances i on i.order_id = o.id
    join public.yts_hosts h on h.id = coalesce(i.host_id, o.host_id)
   where o.id = new.order_id
   limit 1;
  if v_location is not null then
    new.metadata := coalesce(new.metadata, '{}'::jsonb) || jsonb_build_object('serverLocation', v_location);
  end if;
  return new;
end $$;

revoke all on function public.yts_set_document_location() from public, anon, authenticated;

drop trigger if exists yts_set_document_location on public.yts_billing_documents;
create trigger yts_set_document_location before insert on public.yts_billing_documents
  for each row when (new.kind in ('invoice','receipt')) execute function public.yts_set_document_location();
