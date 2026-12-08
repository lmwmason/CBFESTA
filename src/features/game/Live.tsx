/* eslint-disable react-hooks/set-state-in-effect, react-hooks/purity */
/* eslint-disable @typescript-eslint/no-explicit-any */
import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import { api } from "../../lib/supabase/client";

type Play = Record<string, any>;

/** Polls the team's live mini-game state. The server is the referee; this only draws it. */
function usePlay(id: number, every: number, onSolved: () => void) {
  const [state, setState] = useState<Play | null>(null);
  const [fetchedAt, setFetchedAt] = useState(0);
  const [error, setError] = useState("");
  const load = useCallback(async () => {
    try { const s = await api<Play>(`/game/missions/${id}/play`); setState(s); setFetchedAt(Date.now()); setError(""); if (s.done) onSolved(); }
    catch (e) { setError(e instanceof Error ? e.message : "불러오지 못했어요."); }
  }, [id, onSolved]);
  useEffect(() => {
    void load();
    const t = setInterval(() => { if (!document.hidden) void load(); }, every);
    return () => clearInterval(t);
  }, [load, every]);
  const act = useCallback(async (body: Record<string, unknown>) => {
    const r = await api<Play>(`/game/missions/${id}/play`, body);
    if (r.solved) onSolved(); else void load();
    return r;
  }, [id, load, onSolved]);
  return { state, fetchedAt, error, act, load };
}

function Waiting({ s }: { s: Play }) {
  return <section className="g-card g-party-wait"><h2>친구를 기다리고 있어요</h2><div className="g-dots">{Array.from({ length: s.need }, (_, i) => <i key={i} className={i < s.party ? "on" : ""} />)}</div><p>{s.party}/{s.need}명이 QR을 스캔했어요. 팀원 모두 같은 QR을 스캔하면 시작해요.</p></section>;
}

export function Live({ id, kind, onSolved }: { id: number; kind: string; onSolved: () => void }) {
  const every = kind === "pipe" || kind === "relay" ? 1500 : 4000;
  const { state, fetchedAt, error, act } = usePlay(id, every, onSolved);
  if (!state) return <section className="g-card"><p className="g-muted">{error || "불러오는 중…"}</p></section>;
  if (state.party < state.need) return <Waiting s={state} />;
  if (kind === "relay") return <Relay s={state} fetchedAt={fetchedAt} act={act} />;
  if (kind === "timing") return <Timing s={state} fetchedAt={fetchedAt} act={act} />;
  if (kind === "tablet") return <Tablet s={state} act={act} />;
  if (kind === "pipe") return <Pipe s={state} act={act} />;
  if (kind === "similarity") return <Similarity act={act} />;
  return null;
}

type Act = (b: Record<string, unknown>) => Promise<Play>;

function Relay({ s, fetchedAt, act }: { s: Play; fetchedAt: number; act: Act }) {
  const [word, setWord] = useState("");
  const [msg, setMsg] = useState("");
  const [busy, setBusy] = useState(false);
  const [, tick] = useState(0);
  useEffect(() => { const t = setInterval(() => tick((n) => n + 1), 250); return () => clearInterval(t); }, []);
  const left = Math.max(0, s.ms_left - (Date.now() - fetchedAt));
  const last = [...s.word].pop();
  const send = async (e: FormEvent) => {
    e.preventDefault(); setBusy(true); setMsg("");
    try { const r = await act({ action: "say", word }); setWord(""); if (!r.ok) setMsg(r.reset ? `${r.reason} 실수가 쌓여 처음부터 다시 시작해요.` : r.reason); }
    catch (err) { setMsg(err instanceof Error ? err.message : "보내지 못했어요."); }
    setBusy(false);
  };
  return (
    <form className="g-card g-stack" onSubmit={send}>
      <div className="g-relay-word"><small>이 단어를 이어 주세요</small><b>{s.word.slice(0, -1)}<em>{last}</em></b></div>
      <div className="g-bar tall"><i className={left < 8000 ? "danger" : "ok"} style={{ width: `${(left / 30000) * 100}%`, transition: "width .25s linear" }} /></div>
      <div className="g-row"><span>{s.streak}/{s.goal} 연속 성공</span><span aria-label="남은 기회">{"❤️".repeat(s.max_mistakes - s.mistakes)}{"🤍".repeat(s.mistakes)}</span></div>
      {s.my_turn ? <>
        <input value={word} onChange={(e) => setWord(e.target.value)} placeholder={`'${last}'(으)로 시작하는 네 글자`} maxLength={4} enterKeyHint="send" autoComplete="off" />
        {msg && <p className="g-error" role="alert">{msg}</p>}
        <button className="primary-action g-sticky" disabled={busy || word.length !== 4}>보내기</button>
      </> : <p className="g-ok">내가 방금 이었어요. 다른 친구가 이어 줄 차례예요.</p>}
    </form>
  );
}

function Timing({ s, fetchedAt, act }: { s: Play; fetchedAt: number; act: Act }) {
  const [pos, setPos] = useState(0);
  const [msg, setMsg] = useState("");
  const raf = useRef(0);
  const skew = useRef(0); // server clock minus client clock
  useEffect(() => { skew.current = s.server_now - fetchedAt; }, [s.server_now, fetchedAt]);
  useEffect(() => {
    const loop = () => {
      const elapsed = s.elapsed + (Date.now() - fetchedAt);
      const ph = (((elapsed % s.period) + s.period) % s.period) / s.period;
      setPos(ph < 0.5 ? ph * 2 : 2 - ph * 2);
      raf.current = requestAnimationFrame(loop);
    };
    raf.current = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(raf.current);
  }, [s.elapsed, s.period, fetchedAt]);
  const press = async () => {
    navigator.vibrate?.(20);
    try { const r = await act({ action: "press", at: Date.now() + skew.current }); setMsg(r.ok ? (r.solved ? "" : "좋아요! 다음 단계예요.") : "아깝게 빗나갔어요. 다시!"); }
    catch (e) { setMsg(e instanceof Error ? e.message : "처리하지 못했어요."); }
  };
  return (
    <section className="g-card g-stack">
      <div className="g-row"><b>천년 장치</b><span>{s.stage + 1}/{s.stages} 단계</span></div>
      <div className="g-timing" role="img" aria-label="움직이는 표시가 초록 구간에 오면 멈추세요">
        <i className="zone" style={{ left: `${s.lo * 100}%`, width: `${(s.hi - s.lo) * 100}%` }} />
        <i className="marker" style={{ left: `${pos * 100}%` }} />
      </div>
      <p>표시가 <b>초록 구간</b>에 있을 때 눌러요. 단계마다 더 빨라져요.</p>
      {msg && <p className="g-banner">{msg}</p>}
      <button className="primary-action g-sticky g-stop" onPointerDown={() => void press()}>멈춰!</button>
    </section>
  );
}

function Tablet({ s, act }: { s: Play; act: Act }) {
  const pieces: number[][] = s.pieces;
  const [board, setBoard] = useState<(number | null)[]>(Array(9).fill(null));
  const [pick, setPick] = useState<number | null>(null);
  const [msg, setMsg] = useState("");
  const tray = pieces.map((_, i) => i).filter((i) => !board.includes(i));
  const put = (cell: number) => {
    setMsg("");
    if (pick === null) { if (board[cell] !== null) setBoard(board.map((b, i) => (i === cell ? null : b))); return; }
    const n = [...board]; n[cell] = pick; setBoard(n); setPick(null);
  };
  const submit = async () => { try { const r = await act({ action: "submit", placement: board }); if (!r.ok) setMsg("아직 맞지 않아요. 맞닿는 두 숫자의 합이 모두 10이어야 해요."); } catch (e) { setMsg(e instanceof Error ? e.message : "제출하지 못했어요."); } };
  const Piece = ({ i, small }: { i: number; small?: boolean }) => <span className={`g-piece ${small ? "small" : ""}`}><b className="t">{pieces[i][0]}</b><b className="r">{pieces[i][1]}</b><b className="b">{pieces[i][2]}</b><b className="l">{pieces[i][3]}</b></span>;
  return (
    <section className="g-card g-stack">
      <p>조각을 3×3 판에 놓아요. <b>맞닿는 두 숫자의 합이 모두 10</b>이면 맞는 자리예요. 조각은 돌릴 수 없어요.</p>
      <div className="g-tablet">{board.map((p, i) => <button key={i} type="button" className={p === null ? "empty" : ""} onClick={() => put(i)} aria-label={`${i + 1}번 칸`}>{p !== null && <Piece i={p} />}</button>)}</div>
      <div className="g-tray">{tray.map((i) => <button key={i} type="button" className={pick === i ? "g-picked" : ""} onClick={() => setPick(pick === i ? null : i)}><Piece i={i} small /></button>)}</div>
      {msg && <p className="g-error" role="alert">{msg}</p>}
      <button className="primary-action g-sticky" disabled={board.includes(null)} onClick={() => void submit()}>확인하기</button>
    </section>
  );
}

const DIRS = ["N", "E", "S", "W"] as const;
function sides(t: number[]) { const [corner, rot] = t; if (corner) { const s = [false, false, false, false]; s[rot % 4] = true; s[(rot + 1) % 4] = true; return s; } return rot % 2 === 0 ? [false, true, false, true] : [true, false, true, false]; }

function Pipe({ s, act }: { s: Play; act: Act }) {
  const [tiles, setTiles] = useState<number[][][]>(s.tiles);
  const [err, setErr] = useState("");
  useEffect(() => setTiles(s.tiles), [s.tiles]);
  const rotate = async (r: number, c: number) => {
    if (c !== s.my_col) return;
    navigator.vibrate?.(10);
    setTiles((t) => t.map((row, ri) => row.map((x, ci) => (ri === r && ci === c ? [x[0], (x[1] + 1) % 4] : x))));
    try { await act({ action: "rotate", row: r, col: c }); } catch (e) { setErr(e instanceof Error ? e.message : "돌리지 못했어요."); }
  };
  return (
    <section className="g-card g-stack">
      <p>왼쪽 물줄기가 오른쪽 배수구까지 이어지게 해요. <b>내 담당 열</b>(파란 테두리)의 파이프만 돌릴 수 있어요. 친구와 이야기하며 맞춰 보세요!</p>
      <div className="g-pipes" style={{ ["--n" as string]: 5 }}>
        <span className="g-source" style={{ gridRow: s.start + 1 }}>💧</span>
        {tiles.map((row, r) => row.map((t, c) => (
          <button key={`${r}-${c}`} type="button" className={c === s.my_col ? "mine" : ""} style={{ gridRow: r + 1, gridColumn: c + 2 }} onClick={() => void rotate(r, c)} aria-label={`${r + 1}행 ${c + 1}열 파이프`} disabled={c !== s.my_col}>
            <svg viewBox="0 0 40 40" aria-hidden>{sides(t).map((open, d) => open && <line key={d} x1="20" y1="20" x2={d === 1 ? 40 : d === 3 ? 0 : 20} y2={d === 0 ? 0 : d === 2 ? 40 : 20} />)}</svg>
          </button>
        )))}
      </div>
      {err && <p className="g-error" role="alert">{err}</p>}
      <small className="g-muted">내 열: {s.my_col + 1}번째 · 방향 {DIRS.join("")}</small>
    </section>
  );
}

function Similarity({ act }: { act: Act }) {
  const [word, setWord] = useState("");
  const [list, setList] = useState<{ word: string; score: number; known: boolean }[]>([]);
  const [msg, setMsg] = useState("");
  const send = async (e: FormEvent) => {
    e.preventDefault();
    try { const r = await act({ action: "guess", word }); setList((l) => [{ word: r.word, score: r.score, known: r.known }, ...l.filter((x) => x.word !== r.word)].sort((a, b) => b.score - a.score)); setWord(""); setMsg(""); }
    catch (err) { setMsg(err instanceof Error ? err.message : "보내지 못했어요."); }
  };
  return (
    <form className="g-card g-stack" onSubmit={send}>
      <p>숨겨진 단어를 맞혀 보세요. 단어를 넣으면 정답과 <b>얼마나 가까운지</b> 알려줘요.</p>
      <input value={word} onChange={(e) => setWord(e.target.value)} placeholder="단어 입력" maxLength={12} enterKeyHint="send" autoComplete="off" />
      {msg && <p className="g-error" role="alert">{msg}</p>}
      <ul className="g-guesses">{list.map((g) => <li key={g.word}><span>{g.word}</span><div className="g-bar slim"><i style={{ width: `${g.score}%` }} /></div><b>{g.score}{g.known ? "" : "?"}</b></li>)}</ul>
      <button className="primary-action g-sticky" disabled={!word.trim()}>확인</button>
    </form>
  );
}
