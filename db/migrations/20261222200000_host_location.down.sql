drop trigger if exists yts_set_document_location on public.yts_billing_documents;
drop function if exists public.yts_set_document_location();
alter table public.yts_hosts drop column if exists location, drop column if exists continent_code, drop column if exists country_code;
