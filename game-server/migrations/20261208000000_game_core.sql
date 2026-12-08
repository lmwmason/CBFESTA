-- 사름제 game layer. Plain Postgres: permissions are enforced by the Rust API, not RLS.
alter table public.teams add column if not exists kingdom_key text check (kingdom_key in ('A','B','C'));
create unique index if not exists teams_kingdom_key_uidx on public.teams(festival_id, kingdom_key) where kingdom_key is not null;

alter table public.score_events drop constraint if exists score_events_source_check;
alter table public.score_events add constraint score_events_source_check check (source in
  ('mission','admin_adjustment','bonus','penalty','booth_visit','spotlight','sub_mission','theme_mission','dusk','easter_egg','ending','sacrifice'));
alter table public.score_events add column if not exists subject_user uuid references auth.users(id) on delete set null;

create table if not exists public.game_state (
  festival_id bigint primary key references public.festivals(id) on delete cascade,
  phase text not null default 'opening' check (phase in ('opening','free','dusk','final','ended')),
  started_at timestamptz,
  dusk_done boolean not null default false,
  final_deadline timestamptz,
  gauge_offset double precision not null default 0,
  gauge_per_hour double precision not null default 20,
  gauge_per_visit double precision not null default 0.05,
  easter_egg_active boolean not null default false,
  ending jsonb,
  updated_at timestamptz not null default now()
);

create table if not exists public.game_events (
  id bigint generated always as identity primary key,
  festival_id bigint not null references public.festivals(id) on delete cascade,
  team_id bigint references public.teams(id) on delete cascade,
  kind text not null,
  body text not null,
  created_at timestamptz not null default now()
);
create index if not exists game_events_festival_idx on public.game_events(festival_id, id desc);

create table if not exists public.kingdom_state (
  team_id bigint primary key references public.teams(id) on delete cascade,
  truth_unlocked boolean not null default false,
  autonomy_met boolean not null default false,
  final_choice text check (final_choice in ('rescue','solidarity')),
  final_submitted_at timestamptz
);

create table if not exists public.missions (
  id bigint generated always as identity primary key,
  festival_id bigint not null references public.festivals(id) on delete cascade,
  kingdom_key text not null check (kingdom_key in ('A','B','C')),
  seq integer not null check (seq between 1 and 5),
  title text not null,
  kind text not null,
  points integer not null,
  required_players integer not null default 1,
  location text, hint text, intro_text text, outro_text text,
  public_config jsonb not null default '{}'::jsonb,
  secret_config jsonb not null default '{}'::jsonb,
  unique (festival_id, kingdom_key, seq)
);

create table if not exists public.mission_progress (
  mission_id bigint not null references public.missions(id) on delete cascade,
  team_id bigint not null references public.teams(id) on delete cascade,
  status text not null default 'active' check (status in ('active','done')),
  attempts integer not null default 0,
  state jsonb not null default '{}'::jsonb,
  completed_at timestamptz,
  primary key (mission_id, team_id)
);

create table if not exists public.mission_checkins (
  mission_id bigint not null references public.missions(id) on delete cascade,
  team_id bigint not null references public.teams(id) on delete cascade,
  user_id uuid not null references auth.users(id) on delete cascade,
  slot integer not null,
  created_at timestamptz not null default now(),
  primary key (mission_id, user_id, slot)
);

create table if not exists public.game_qr (
  id bigint generated always as identity primary key,
  festival_id bigint not null references public.festivals(id) on delete cascade,
  kind text not null check (kind in ('mission','decoy','dusk','altar')),
  mission_id bigint references public.missions(id) on delete cascade,
  slot integer not null default 0,
  label text not null,
  meta jsonb not null default '{}'::jsonb,
  token text not null unique
);

create table if not exists public.vanished_users (
  festival_id bigint not null references public.festivals(id) on delete cascade,
  user_id uuid not null references auth.users(id) on delete cascade,
  reason text not null check (reason in ('sacrifice','yoseok')),
  created_at timestamptz not null default now(),
  primary key (festival_id, user_id)
);

create table if not exists public.dusk_entries (
  festival_id bigint not null references public.festivals(id) on delete cascade,
  team_id bigint not null references public.teams(id) on delete cascade,
  user_id uuid not null references auth.users(id) on delete cascade,
  joined_at timestamptz not null default now(),
  primary key (festival_id, user_id)
);

create table if not exists public.dusk_papers (
  festival_id bigint not null references public.festivals(id) on delete cascade,
  number integer not null check (number between 1 and 8),
  foreign_text text not null,
  language text not null,
  answer_ko text not null,
  claimed_by_team bigint references public.teams(id) on delete set null,
  claimed_at timestamptz,
  primary key (festival_id, number)
);

create table if not exists public.kingdom_records (
  id bigint generated always as identity primary key,
  team_id bigint not null references public.teams(id) on delete cascade,
  user_id uuid not null references auth.users(id) on delete cascade,
  body text not null check (char_length(body) between 1 and 200),
  created_at timestamptz not null default now()
);

create table if not exists public.kingdom_votes (
  team_id bigint not null references public.teams(id) on delete cascade,
  user_id uuid not null references auth.users(id) on delete cascade,
  choice text not null check (choice in ('self','sota')),
  primary key (team_id, user_id)
);
