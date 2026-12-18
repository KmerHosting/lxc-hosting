-- Free VPS: the customer's optional reason when they cancel a pending request (max 500 characters).
alter table public.lxc_free_vps_requests
  add column if not exists cancel_reason text;

do $$
begin
  if not exists (select 1 from pg_constraint where conname = 'lxc_free_vps_requests_cancel_reason_len') then
    alter table public.lxc_free_vps_requests
      add constraint lxc_free_vps_requests_cancel_reason_len check (cancel_reason is null or char_length(cancel_reason) <= 500);
  end if;
end $$;
