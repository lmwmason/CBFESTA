import { useEffect, useState } from "react";
import { Sparkles } from "lucide-react";
import { api, supabase } from "../../lib/supabase/client";
import { useAuth } from "../auth/auth-context";
import "./game.css";

type Team = { id: number; name: string; kingdom_key: string | null };

/** 부스 운영자용: 신의 주목(+50점, 부스당 1시간 3회)과 붉은 실 팥찌 접수(+500점). */
export function BoothGamePage() {
  const { activeMembership } = useAuth();
  const festival = activeMembership?.festival_id;
  const [teams, setTeams] = useState<Team[]>([]);
  const [booths, setBooths] = useState<{ id: number; name: string }[]>([]);
  const [booth, setBooth] = useState(0);
  const [msg, setMsg] = useState("");
  useEffect(() => {
    if (!festival) return;
    void supabase.from("teams").select("id, name, kingdom_key").eq("festival_id", festival).then(({ data }) => setTeams((data ?? []).filter((t: Team) => t.kingdom_key)));
    void supabase.from("booths").select("id, name").eq("festival_id", festival).order("name").then(({ data }) => { setBooths(data ?? []); if (data?.[0]) setBooth(data[0].id); });
  }, [festival]);
  const run = async (fn: () => Promise<unknown>, ok: string) => { setMsg(""); try { await fn(); setMsg(ok); navigator.vibrate?.(30); } catch (e) { setMsg(e instanceof Error ? e.message : "처리하지 못했어요."); } };
  return (
    <main className="g-page">
      <header className="g-head"><h1>신의 주목</h1><p>놀라운 성과를 낸 왕국에 +50점을 줘요. 이 부스는 1시간에 3번까지 줄 수 있어요.</p></header>
      <label className="g-field">부스<select value={booth} onChange={(e) => setBooth(Number(e.target.value))}>{booths.map((b) => <option key={b.id} value={b.id}>{b.name}</option>)}</select></label>
      <div className="g-stack">{teams.map((t) => <button key={t.id} className="primary-action g-tall" onClick={() => void run(() => api("/game/spotlight", { booth_id: booth, team_id: t.id }), `${t.name}에 신의 주목 +50점`)}><Sparkles /> {t.name}</button>)}</div>
      <h2>붉은 실 팥찌 접수 (+500점)</h2>
      <div className="g-stack">{teams.map((t) => <button key={t.id} className="secondary-action g-tall" onClick={() => void run(() => api(`/game/admin/${festival}/egg`, { team_id: t.id }), `${t.name} 팥찌 +500점`)}>{t.name}</button>)}</div>
      {msg && <p className="g-banner" role="status">{msg}</p>}
    </main>
  );
}
