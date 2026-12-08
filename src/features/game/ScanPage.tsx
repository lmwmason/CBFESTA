import { useEffect, useState, type FormEvent } from "react";
import { Link, Navigate, useNavigate, useParams } from "react-router-dom";
import { LoaderCircle } from "lucide-react";
import { api } from "../../lib/supabase/client";
import { useAuth } from "../auth/auth-context";
import "./game.css";

type ScanResult =
  | { type: "mission"; mission_id: number; completed: boolean; already?: boolean }
  | { type: "decoy"; message: string }
  | { type: "altar" }
  | { type: "dusk"; number: number; foreign_text: string; language: string; claimed: boolean };

/** Landing page for every printed game QR: /q/<token>. */
export function ScanPage() {
  const { token = "" } = useParams();
  const { user, loading } = useAuth();
  const navigate = useNavigate();
  const [result, setResult] = useState<ScanResult | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    if (!user) return;
    let alive = true;
    api<ScanResult>("/game/scan", { token })
      .then((r) => { if (!alive) return; if (r.type === "mission") navigate(`/game/missions/${r.mission_id}`, { replace: true, state: { completed: r.completed && !r.already } }); else setResult(r); })
      .catch((e) => alive && setError(e instanceof Error ? e.message : "QR을 읽지 못했어요."));
    return () => { alive = false; };
  }, [user, token, navigate]);
  if (loading) return <Busy />;
  if (!user) return <Navigate to={`/login?next=${encodeURIComponent(`/q/${token}`)}`} replace />;
  return (
    <main className="g-page g-center">
      {error && <><h1>앗!</h1><p className="g-error">{error}</p><Link className="primary-action" to="/game">게임으로 돌아가기</Link></>}
      {!error && !result && <Busy />}
      {result?.type === "decoy" && <><h1>🐱</h1><p className="g-big">{result.message}</p><Link className="primary-action" to="/game">계속하기</Link></>}
      {result?.type === "altar" && <Altar token={token} />}
      {result?.type === "dusk" && <Paper info={result} token={token} />}
    </main>
  );
}

function Busy() { return <main className="g-page g-center"><LoaderCircle className="spin" /></main>; }

function Altar({ token }: { token: string }) {
  const [state, setState] = useState<{ done?: boolean; error?: string; count?: number }>({});
  const [busy, setBusy] = useState(false);
  const offer = async () => {
    setBusy(true);
    try { const r = await api<{ count: number }>("/game/sacrifice", { token }); setState({ done: true, count: r.count }); }
    catch (e) { setState({ error: e instanceof Error ? e.message : "처리하지 못했어요." }); }
    setBusy(false);
  };
  if (state.done) return <><h1>✨</h1><p className="g-big">팥찌를 바쳤어요.</p><p>지금까지 {state.count}명이 팥찌를 바쳤어요.</p><Link className="primary-action" to="/game">돌아가기</Link></>;
  return (
    <>
      <h1>제단</h1>
      <p className="g-big">팥찌를 바치면 끝나지 않는 비가 멈춰요.</p>
      <p className="g-warn">바친 사람은 '사라진 자'가 되어, 이후 부스 참여 점수가 왕국에 쌓이지 않아요.</p>
      {state.error && <p className="g-error">{state.error}</p>}
      <button className="primary-action g-danger" disabled={busy} onClick={() => void offer()}>팥찌를 바칠게요</button>
      <Link className="secondary-action" to="/game">아니요, 돌아갈게요</Link>
    </>
  );
}

function Paper({ info, token }: { info: Extract<ScanResult, { type: "dusk" }>; token: string }) {
  const [answer, setAnswer] = useState("");
  const [msg, setMsg] = useState("");
  const [won, setWon] = useState(false);
  const [busy, setBusy] = useState(false);
  const submit = async (e: FormEvent) => {
    e.preventDefault(); setBusy(true); setMsg("");
    try { const r = await api<{ correct: boolean }>("/game/dusk/answer", { token, answer }); if (r.correct) setWon(true); else setMsg("아쉽지만 달라요. 소리 나는 대로 다시 읽어 보세요."); }
    catch (err) { setMsg(err instanceof Error ? err.message : "제출하지 못했어요."); }
    setBusy(false);
  };
  if (won) return <><h1>🎉</h1><p className="g-big">종이 {info.number}번을 우리 왕국이 가져갔어요!</p><Link className="primary-action" to="/game">돌아가기</Link></>;
  return (
    <form onSubmit={submit} className="g-stack">
      <small>황혼의 종이 ① ~ ⑧ 중 {info.number}번 · {info.language}</small>
      <p className="g-paper" lang="und">{info.foreign_text}</p>
      <p>소리 나는 대로 읽어, 원래의 <b>한국어 단어</b>를 입력하세요.</p>
      {info.claimed ? <p className="g-warn">이미 다른 왕국이 가져간 종이예요.</p> : <input value={answer} onChange={(e) => setAnswer(e.target.value)} placeholder="한국어 단어" maxLength={20} autoFocus enterKeyHint="send" />}
      {msg && <p className="g-error">{msg}</p>}
      {!info.claimed && <button className="primary-action" disabled={busy || !answer.trim()}>제출</button>}
      <Link className="secondary-action" to="/game">돌아가기</Link>
    </form>
  );
}
