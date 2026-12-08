-- Change pings for the SSE stream. Payload carries only table + scope ids, never row data.
create or replace function public.notify_change() returns trigger language plpgsql as $$
declare r jsonb := to_jsonb(coalesce(new, old));
begin
  perform pg_notify('changes', jsonb_build_object('t', tg_table_name, 'f', r -> 'festival_id', 'b', r -> 'booth_id')::text);
  return null;
end $$;

do $$ declare t text; begin
  foreach t in array array['teams','booths','announcements','queue_entries','inventory_items','game_state','game_events','programs'] loop
    execute format('drop trigger if exists notify_change on public.%I', t);
    execute format('create trigger notify_change after insert or update or delete on public.%I for each row execute function public.notify_change()', t);
  end loop;
end $$;
