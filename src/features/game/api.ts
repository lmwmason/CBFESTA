/* eslint-disable react-hooks/set-state-in-effect, react-hooks/purity */
import { useCallback, useEffect, useState } from "react";
import { api, supabase } from "../../lib/supabase/client";

/* eslint-disable @typescript-eslint/no-explicit-any */
export type Mission = {
  id: number; seq: number; title: string; status: "locked" | "active" | "done";
  kind?: string; points?: number; required_players?: number; location?: string | null; hint?: string | null;
  intro_text?: string | null; outro_text?: string | null; public_config?: Record<string, any>;
  attempts?: number; scanned_slots?: number[]; party?: number;
};
export type RankedTeam = { id: number; name: string; key: string; score: number; color: string; logo_url: string | null };
export type Home = {
  game: boolean; festival_id: number; phase: "opening" | "free" | "dusk" | "final" | "ended"; final_deadline: string | null;
  easter_egg_active: boolean; dusk_done: boolean; ending: { gauge: number; endings: { team_id: number; ending: "A" | "B" | "C" | "D" }[]; bonuses: { team_id: number; points: number; reason: string }[] } | null;
  gauge: number; team: { id: number; key: string; captain: boolean; rank: number | null }; ranking: RankedTeam[]; my_points: number;
  missions: Mission[]; papers: { number: number; word: string }[]; dusk_joined: boolean; vanished: boolean;
  truth_unlocked: boolean; autonomy_met: boolean; final_choice: "rescue" | "solidarity" | null;
  votes: Record<string, number>; my_vote: string | null; records: number; sacrifices: number;
};

export const KINGDOM: Record<string, { name: string; planet: string }> = {
  A: { name: "혜성", planet: "행성 A · 너의 이름은" }, B: { name: "홍수", planet: "행성 B · 날씨의 아이" }, C: { name: "지진", planet: "행성 C · 스즈메의 문단속" },
};

/** The participant's game state. Refreshes on server pings and every 20s (the disaster gauge moves with time). */
export function useGameHome() {
  const [home, setHome] = useState<Home | null>(null);
  const [error, setError] = useState("");
  const load = useCallback(async () => {
    try { setHome(await api<Home>("/game/home")); setError(""); }
    catch (e) { setError(e instanceof Error ? e.message : "불러오지 못했어요."); }
  }, []);
  useEffect(() => {
    void load();
    const timer = setInterval(() => { if (!document.hidden) void load(); }, 20000);
    const onVisible = () => { if (!document.hidden) void load(); };
    document.addEventListener("visibilitychange", onVisible);
    return () => { clearInterval(timer); document.removeEventListener("visibilitychange", onVisible); };
  }, [load]);
  const festival = home?.festival_id;
  useEffect(() => {
    if (!festival) return;
    const ch = supabase.channel("game").on("postgres_changes", { table: "game_state", filter: `festival_id=eq.${festival}` }, () => void load())
      .on("postgres_changes", { table: "teams", filter: `festival_id=eq.${festival}` }, () => void load()).subscribe();
    return () => { void supabase.removeChannel(ch); };
  }, [festival, load]);
  return { home, error, reload: load };
}
