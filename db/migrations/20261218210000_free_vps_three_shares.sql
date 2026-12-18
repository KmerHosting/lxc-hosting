-- Free VPS: a third share (the $1 VPS link) and the customer's country (stats only).
alter table public.lxc_free_vps_requests
  add column if not exists screenshot_path_3 text,
  add column if not exists user_country text;
