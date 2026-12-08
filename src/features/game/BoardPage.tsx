import { useEffect, useState } from "react";
import { useParams } from "react-router-dom";
import { api, supabase } from "../../lib/supabase/client";
import { KINGDOM, type RankedTeam } from "./api";
import "./game.css";

type Board = {
  game: boolean; phase: "opening" | "free" | "dusk" | "final" | "ended"; final_deadline: string | null; easter_egg_active: boolean; gauge: number;
  ending: { endings: { team_id: number; ending: "A" | "B" | "C" | "D" }[] } | null; teams: RankedTeam[];
  events: { id: number; kind: string; body: string; at: string }[];
};

const ENDING_TEXT = { A: "구원", B: "자립 생존", C: "공존", D: "소멸" } as const;

/** 3층 전광판. 로그인 없이 TV/프로젝터에서 열어 둔다. 끊겨도 마지막 화면을 유지하고 계속 재시도한다. */
export function BoardPage() {
  const { festival = "" } = useParams();
  const [board, setBoard] = useState<Board | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const [stale, setStale] = useState(false);
  useEffect(() => {
    let alive = true;
    const load = () => api<Board>(`/game/board/${festival}`).then((b) => { if (alive) { setBoard(b); setStale(false); } }).catch(() => alive && setStale(true));
    void load();
    const poll = setInterval(load, 2000);
    const tick = setInterval(() => setNow(Date.now()), 1000);
    const ch = supabase.channel("board").on("postgres_changes", { table: "game_events", filter: `festival_id=eq.${festival}` }, load).subscribe();
    return () => { alive = false; clearInterval(poll); clearInterval(tick); void supabase.removeChannel(ch); };
  }, [festival]);
  if (!board) return <main className="g-board g-center"><h1>사름제</h1></main>;
  if (!board.game) return <main className="g-board g-center"><h1>사름제</h1><p>곧 시작합니다</p></main>;
  const max = Math.max(1, ...board.teams.map((t) => t.score));
  const left = board.final_deadline ? Math.max(0, Math.floor((new Date(board.final_deadline).getTime() - now) / 1000)) : null;
  const tone = board.gauge >= 80 ? "danger" : board.gauge >= 50 ? "warn" : "ok";
  return (
    <main className="g-board">
      <header><h1>사름제</h1><span className="g-chip">{{ opening: "오프닝", free: "자유 진행", dusk: "황혼의 시간", final: "신 앞의 맹세", ended: "엔딩" }[board.phase]}</span>{stale && <span className="g-chip g-chip-dim">재연결 중…</span>}</header>
      {board.easter_egg_active && <p className="g-banner big">붉은 실은 세 행성을 잇는다.</p>}
      {board.phase === "final" && left !== null && <p className="g-countdown">최종 선택 마감까지 {String(Math.floor(left / 60)).padStart(2, "0")}:{String(left % 60).padStart(2, "0")}</p>}
      <section className="g-board-bars">
        {board.teams.map((t, i) => {
          const end = board.ending?.endings.find((e) => e.team_id === t.id)?.ending;
          return (
            <div key={t.id} className="g-board-row">
              <span className="g-pos">{i + 1}</span>
              <div><b>{t.name}</b><small>{KINGDOM[t.key]?.planet}</small></div>
              <div className="g-bar tall"><i style={{ width: `${(t.score / max) * 100}%`, background: t.color }} /></div>
              <b className="g-score-num">{t.score.toLocaleString()}</b>
              {end && <span className={`g-end g-end-${end}`}>{ENDING_TEXT[end]}</span>}
            </div>
          );
        })}
      </section>
      <section className="g-board-gauge"><div className="g-row"><b>재난 게이지</b><span className={`g-tone ${tone}`}>{board.gauge.toFixed(1)}%</span></div><div className="g-bar tall"><i className={tone} style={{ width: `${board.gauge}%` }} /></div></section>
      <ul className="g-ticker" aria-live="polite">{board.events.slice(0, 6).map((e) => <li key={e.id} className={e.kind}>{e.body}</li>)}</ul>
    </main>
  );
}
