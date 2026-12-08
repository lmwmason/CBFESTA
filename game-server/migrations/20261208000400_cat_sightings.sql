-- 고양이 목격 제보 (기획서 C-3): 사진을 올리면 운영진이 확인하고 +100점.
alter table public.score_events drop constraint if exists score_events_source_check;
alter table public.score_events add constraint score_events_source_check check (source in
  ('mission','admin_adjustment','bonus','penalty','booth_visit','spotlight','sub_mission','theme_mission','dusk','easter_egg','ending','sacrifice','cat_sighting'));

create table if not exists public.cat_sightings (
  id bigint generated always as identity primary key,
  festival_id bigint not null references public.festivals(id) on delete cascade,
  team_id bigint not null references public.teams(id) on delete cascade,
  user_id uuid not null references auth.users(id) on delete cascade,
  image_url text not null,
  note text not null default '',
  status text not null default 'pending' check (status in ('pending','approved','rejected')),
  reviewed_by uuid references auth.users(id) on delete set null,
  created_at timestamptz not null default now()
);
create index if not exists cat_sightings_festival_idx on public.cat_sightings(festival_id, status, id desc);
create index if not exists cat_sightings_user_idx on public.cat_sightings(user_id, created_at desc);
