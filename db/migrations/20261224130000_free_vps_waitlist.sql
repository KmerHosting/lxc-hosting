-- Free VPS waitlist: same list as the other products. The portal (yts_app) only sees its own product.
alter table public.product_waitlist drop constraint product_waitlist_product_check;
alter table public.product_waitlist add constraint product_waitlist_product_check
  check (product in ('kvm-vps-hosting','database-hosting','ssl-certificates','bare-metal-server','free-vps'));
grant select, insert on public.product_waitlist to yts_app;
drop policy if exists yts_app_free_vps on public.product_waitlist;
create policy yts_app_free_vps on public.product_waitlist for all to yts_app using (product = 'free-vps') with check (product = 'free-vps');
