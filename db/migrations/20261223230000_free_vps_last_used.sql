-- Free VPS: free indefinitely. The traffic month rolls over by itself; a server not used for 30 days
-- becomes inactive (stopped, data kept), can be reactivated, and is deleted after 30 more days.
-- Every current server counts as used today. Apply before deploying the portal release that uses it.
alter table public.yts_instances
  add column if not exists last_used_at timestamptz not null default now();
