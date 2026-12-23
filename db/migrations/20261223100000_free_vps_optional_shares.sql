-- Free VPS: sharing is optional. A request can have no screenshot, and the number of shares is
-- kept after the screenshots are deleted. Apply before deploying the portal release that uses it.
alter table public.lxc_free_vps_requests
  alter column screenshot_path drop not null,
  add column if not exists share_count smallint;

update public.lxc_free_vps_requests
   set share_count = num_nonnulls(screenshot_path, screenshot_path_2, screenshot_path_3)
 where share_count is null;
