-- Stand-ins for the Supabase platform objects the existing schema migrations reference.
do $$ begin
  if not exists (select 1 from pg_roles where rolname = 'anon') then create role anon nologin; end if;
  if not exists (select 1 from pg_roles where rolname = 'authenticated') then create role authenticated nologin; end if;
  if not exists (select 1 from pg_roles where rolname = 'service_role') then create role service_role nologin bypassrls; end if;
end $$;
create schema if not exists auth;
create schema if not exists extensions;
create extension if not exists pgcrypto;
create table if not exists auth.users(
  id uuid primary key default gen_random_uuid(), email text unique, encrypted_password text,
  raw_user_meta_data jsonb default '{}', raw_app_meta_data jsonb default '{}',
  email_confirmed_at timestamptz, created_at timestamptz default now(), updated_at timestamptz default now(),
  deleted_at timestamptz, banned_until timestamptz, aud text, role text, instance_id uuid, last_sign_in_at timestamptz, is_sso_user boolean default false);
create or replace function auth.uid() returns uuid language sql stable as
  $f$select coalesce(nullif(current_setting('request.jwt.claim.sub', true), ''), (nullif(current_setting('request.jwt.claims', true), '')::jsonb ->> 'sub'))::uuid$f$;
create publication supabase_realtime;
create function public.rls_auto_enable() returns void language sql as 'select 1';
create schema if not exists storage;
create table storage.buckets(id text primary key, name text, public boolean, file_size_limit bigint, allowed_mime_types text[]);
create table storage.objects(id uuid default gen_random_uuid(), bucket_id text, name text, owner uuid);
alter table storage.objects enable row level security;
create function storage.foldername(name text) returns text[] language sql immutable as 'select string_to_array(name, ''/'')';
