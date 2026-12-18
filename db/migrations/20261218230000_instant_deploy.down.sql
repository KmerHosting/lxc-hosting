-- Rollback of 20261218230000_instant_deploy.sql (delete the bucket objects first in Storage).
drop table if exists public.instant_databases;
drop table if exists public.instant_deployments;
drop table if exists public.instant_projects;
delete from public.yts_subdomain_labels where purpose = 'instant' or label !~ '^[0-9a-f]{4,12}$';
alter table public.yts_subdomain_labels drop constraint if exists yts_subdomain_labels_label_check;
alter table public.yts_subdomain_labels add constraint yts_subdomain_labels_label_check check (label ~ '^[0-9a-f]{4,12}$');
alter table public.yts_subdomain_labels drop constraint if exists yts_subdomain_labels_purpose_check;
alter table public.yts_subdomain_labels add constraint yts_subdomain_labels_purpose_check check (purpose = any (array['app','domain']));
-- Then delete the bucket in Storage (dashboard or DELETE /storage/v1/bucket/instant-uploads): direct deletes on storage.buckets are blocked.
