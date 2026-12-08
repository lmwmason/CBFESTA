-- Live team state for the co-op mini-games (word relay, timing device, pipes). One row per mission per team.
create table if not exists public.mission_sessions (
  mission_id bigint not null references public.missions(id) on delete cascade,
  team_id bigint not null references public.teams(id) on delete cascade,
  state jsonb not null default '{}',
  updated_at timestamptz not null default now(),
  primary key (mission_id, team_id)
);
