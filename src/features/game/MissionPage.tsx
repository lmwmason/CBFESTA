import { useEffect, useState, type FormEvent } from "react";
import { Link, Navigate, useLocation, useParams } from "react-router-dom";
import { ArrowLeft, QrCode, Users } from "lucide-react";
import { api, supabase } from "../../lib/supabase/client";
import { useAuth } from "../auth/auth-context";
import { Live } from "./Live";
import { useGameHome, type Mission } from "./api";
import "./game.css";

const SCAN_KINDS = ["scan", "party_scan"];
const LIVE_KINDS = ["relay", "timing", "pipe", "tablet", "similarity"];

export function MissionPage() {
  const { id } = useParams();
  const { user, loading } = useAuth();
  const { home, reload } = useGameHome();
  const justDone = (useLocation().state as { completed?: boolean } | null)?.completed;
  if (loading) return null;
  if (!user) return <Navigate to={`/login?next=${encodeURIComponent(`/game/missions/${id}`)}`} replace />;
  const m = home?.missions.find((x) => x.id === Number(id));
  if (!home) return <main className="g-page g-center"><p>불러오는 중…</p></main>;
  if (!m || m.status === "locked") return <main className="g-page g-center"><p>아직 열리지 않은 미션이에요.</p><Link className="primary-action" to="/game">돌아가기</Link></main>;
  const needGate = !SCAN_KINDS.includes(m.kind ?? "") && (m.scanned_slots?.length ?? 0) === 0;
  const need = m.required_players ?? 1;
  return (
    <main className="g-page">
      <Link to="/game" className="g-back"><ArrowLeft /> 게임 홈</Link>
      <header className="g-head"><small>테마 미션 {m.seq} · {m.points}점</small><h1>{m.title}</h1>{m.location && <p>📍 {m.location}</p>}</header>
      {justDone && <p className="g-banner">QR 인증 완료!</p>}
      {m.intro_text && <p className="g-story">{m.intro_text}</p>}
      {m.hint && m.status === "active" && <p className="g-muted">힌트: {m.hint}</p>}
      {need > 1 && m.status === "active" && <p className="g-party"><Users /> 동행 인증 {m.party ?? 0}/{need}명 — 팀원 모두 현장 QR을 스캔해야 해요.</p>}

      {m.status === "done" ? <section className="g-card g-ok-card"><h2>해결!</h2><p>{m.outro_text}</p></section> : (
        <>
          {needGate && <section className="g-card"><p>먼저 현장에 붙은 QR을 스캔해 미션을 시작하세요.</p></section>}
          {!needGate && m.kind === "code" && <Code m={m} onDone={reload} />}
          {!needGate && m.kind === "quiz" && <><Quiz m={m} onDone={reload} /><CatSighting /></>}
          {!needGate && m.kind === "equation" && <Equation m={m} onDone={reload} ready={(m.party ?? 0) >= need} />}
          {SCAN_KINDS.includes(m.kind ?? "") && <ScanProgress m={m} />}
          {LIVE_KINDS.includes(m.kind ?? "") && !needGate && <Live id={m.id} kind={m.kind ?? ""} onSolved={() => void reload()} />}
        </>
      )}
      {m.status === "active" && <Link className="g-fab" to="/check-in"><QrCode /> QR 스캔</Link>}
    </main>
  );
}

function ScanProgress({ m }: { m: Mission }) {
  const done = m.scanned_slots?.length ?? 0;
  const total = m.kind === "party_scan" ? (m.public_config?.bottles ?? 5) : (m.public_config?.slots ?? 1);
  return <section className="g-card"><h2>QR 찾기</h2><div className="g-dots">{Array.from({ length: total }, (_, i) => <i key={i} className={i < done ? "on" : ""} />)}</div><p>{done}/{total} 스캔했어요. 현장에서 QR을 찾아 스캔하세요.</p></section>;
}

/** 정답 입력형: A1 금고 비밀번호, B2 빗방울 문양 해독, B5 팥찌. 서버가 판정하고 오답 횟수에 따라 힌트를 준다. */
function Code({ m, onDone }: { m: Mission; onDone: () => Promise<void> }) {
  const [answer, setAnswer] = useState("");
  const [msg, setMsg] = useState("");
  const [busy, setBusy] = useState(false);
  const cfg = m.public_config ?? {};
  const submit = async (e: FormEvent) => {
    e.preventDefault(); setBusy(true); setMsg("");
    try {
      const r = await api<{ correct: boolean; attempts?: number; hint?: string | null }>(`/game/missions/${m.id}/answer`, { answer });
      if (r.correct) await onDone(); else setMsg(`아직 아니에요. (${r.attempts}번 시도)${r.hint ? ` 힌트: ${r.hint}` : ""}`);
    } catch (err) { setMsg(err instanceof Error ? err.message : "제출하지 못했어요."); }
    setBusy(false);
  };
  return (
    <form className="g-card g-stack" onSubmit={submit}>
      {Array.isArray(cfg.puzzle) && <ul className="g-puzzle">{cfg.puzzle.map((l: string) => <li key={l}>{l}</li>)}</ul>}
      {Array.isArray(cfg.targets) && <Runes cfg={cfg} />}
      <input value={answer} onChange={(e) => setAnswer(e.target.value)} placeholder="정답 입력" inputMode={cfg.digits ? "numeric" : "text"} maxLength={20} enterKeyHint="send" />
      {msg && <p className="g-error">{msg}</p>}
      <button className="primary-action g-sticky" disabled={busy || !answer.trim()}>제출</button>
    </form>
  );
}

/** B2: 빗방울 5개 = 1·2·4·8·16, 채워진 값의 합이 자모 순서 */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function Runes({ cfg }: { cfg: Record<string, any> }) {
  return (
    <div className="g-runes">
      <p>예시: <b>{cfg.example?.text}</b> = {cfg.example?.parts?.map((p: { jamo: string; pattern: string }) => <span key={p.jamo} className="g-rune">{p.jamo} {p.pattern}</span>)}</p>
      <p className="g-muted">자모 순서: {cfg.alphabet?.map((c: string, i: number) => `${i + 1}${c}`).join(" ")}</p>
      <div className="g-rune-row">{cfg.targets.map((t: string) => <span key={t} className="g-rune big">{t}</span>)}</div>
      <p>규칙을 찾아 네 문양을 해독하고, 두 글자 이름을 입력하세요.</p>
    </div>
  );
}

type Q = { image?: string; text?: string; options: string[] };
function Quiz({ m, onDone }: { m: Mission; onDone: () => Promise<void> }) {
  const [qs, setQs] = useState<Q[] | null>(null);
  const [picked, setPicked] = useState<number[]>([]);
  const [msg, setMsg] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => { void api<{ questions: Q[] }>(`/game/missions/${m.id}/quiz`).then((r) => setQs(r.questions ?? [])).catch((e) => setMsg(e.message)); }, [m.id]);
  if (!qs) return <section className="g-card"><p>{msg || "불러오는 중…"}</p></section>;
  if (qs.length === 0) return <section className="g-card"><p className="g-muted">퀴즈가 아직 준비되지 않았어요.</p></section>;
  const send = async () => {
    setBusy(true); setMsg("");
    try { const r = await api<{ correct: number; total: number; passed: boolean }>(`/game/missions/${m.id}/quiz`, { answers: picked }); if (r.passed) await onDone(); else { setMsg(`${r.total}문제 중 ${r.correct}개 맞혔어요. 다시 도전해 보세요!`); setPicked([]); } }
    catch (e) { setMsg(e instanceof Error ? e.message : "제출하지 못했어요."); }
    setBusy(false);
  };
  return (
    <section className="g-card g-stack">
      {qs.map((q, i) => (
        <fieldset key={i} className="g-q"><legend>{i + 1}. {q.text ?? "이 고양이의 이름은?"}</legend>
          {q.image && <img src={q.image} alt="" loading="lazy" decoding="async" />}
          <div className="g-two">{q.options.map((o, j) => <button type="button" key={j} className={`secondary-action ${picked[i] === j ? "g-picked" : ""}`} onClick={() => setPicked((p) => { const n = [...p]; n[i] = j; return n; })}>{o}</button>)}</div>
        </fieldset>
      ))}
      {msg && <p className="g-error">{msg}</p>}
      <button className="primary-action g-sticky" disabled={busy || picked.filter((v) => v !== undefined).length < qs.length} onClick={() => void send()}>제출</button>
    </section>
  );
}

type Sighting = { id: number; status: string };
const SIGHT_LABEL: Record<string, string> = { pending: "확인 중", approved: "+100점 지급", rejected: "반려" };
/** 기획서 C-3: 실제 고양이를 발견해 사진을 올리면 운영진 확인 뒤 +100점. */
function CatSighting() {
  const { user } = useAuth();
  const [list, setList] = useState<Sighting[]>([]);
  const [msg, setMsg] = useState("");
  const [busy, setBusy] = useState(false);
  const load = () => api<Sighting[]>("/game/cat-sighting").then(setList).catch(() => undefined);
  useEffect(() => { void load(); }, []);
  const pick = async (file: File | undefined) => {
    if (!file || !user) return;
    setBusy(true); setMsg("");
    try {
      const path = `${user.id}/${Date.now()}.${file.type === "image/png" ? "png" : file.type === "image/webp" ? "webp" : "jpg"}`;
      const up = await supabase.storage.from("cat-sightings").upload(path, file);
      if (up.error) throw new Error(up.error.message);
      await api("/game/cat-sighting", { image_url: supabase.storage.from("cat-sightings").getPublicUrl(path).data.publicUrl });
      setMsg("제보를 보냈어요. 운영진이 확인하면 +100점이 들어와요!"); await load();
    } catch (e) { setMsg(e instanceof Error ? e.message : "보내지 못했어요."); }
    setBusy(false);
  };
  return (
    <section className="g-card g-stack">
      <h2>고양이를 발견했나요? +100점</h2>
      <p className="g-muted">2m 이상 떨어져서 플래시 없이 찍어 주세요. 쫓거나 만지거나 먹이를 주지 마세요.</p>
      <label className="secondary-action g-file">{busy ? "올리는 중…" : "사진 올리기"}<input type="file" accept="image/*" capture="environment" hidden disabled={busy} onChange={(e) => { void pick(e.target.files?.[0]); e.target.value = ""; }} /></label>
      {msg && <p role="status">{msg}</p>}
      {list.slice(0, 5).map((x) => <p key={x.id} className="g-muted">제보 #{x.id} · {SIGHT_LABEL[x.status] ?? x.status}</p>)}
    </section>
  );
}

type Tok = { t: "Num" | "Pow"; v: number } | { t: "Op"; v: string } | { t: "LParen" } | { t: "RParen" };
const CARDS = [2, 3, 4, 5, 7, 9];
const OPS: [string, string][] = [["+", "+"], ["-", "−"], ["*", "×"], ["/", "÷"]];

/** A3: 카드 6장과 기호 5장을 한 번씩 써서 1000을 만든다. 거듭제곱은 숫자 카드를 지수 칸에 올린다. */
function Equation({ m, onDone, ready }: { m: Mission; onDone: () => Promise<void>; ready: boolean }) {
  const [toks, setToks] = useState<Tok[]>([]);
  const [pow, setPow] = useState(false);
  const [msg, setMsg] = useState("");
  const [busy, setBusy] = useState(false);
  const used = (v: number) => toks.some((t) => (t.t === "Num" || t.t === "Pow") && t.v === v);
  const opUsed = (o: string) => toks.some((t) => t.t === "Op" && t.v === o);
  const hasL = toks.some((t) => t.t === "LParen"), hasR = toks.some((t) => t.t === "RParen");
  const show = toks.map((t) => (t.t === "Num" ? String(t.v) : t.t === "Pow" ? `^${t.v}` : t.t === "Op" ? OPS.find((o) => o[0] === t.v)![1] : t.t === "LParen" ? "(" : ")")).join(" ");
  const send = async () => {
    setBusy(true); setMsg("");
    try { const r = await api<{ correct: boolean }>(`/game/missions/${m.id}/equation`, { tokens: toks }); if (r.correct) await onDone(); else setMsg("값이 1000이 아니에요. 다시 만들어 보세요."); }
    catch (e) { setMsg(e instanceof Error ? e.message : "제출하지 못했어요."); }
    setBusy(false);
  };
  if (!ready) return <section className="g-card"><p className="g-muted">동행 인원이 모두 QR을 스캔하면 식을 만들 수 있어요.</p></section>;
  return (
    <section className="g-card g-stack">
      <p>숫자 카드 {CARDS.join(", ")}와 기호 카드 + − × ÷ ( )를 모두 한 번씩 사용해 <b>1000</b>을 만드세요.</p>
      <output className="g-expr" aria-live="polite">{show || "카드를 눌러 식을 만드세요"}</output>
      <div className="g-cards">{CARDS.map((n) => <button key={n} type="button" disabled={used(n)} onClick={() => { setToks([...toks, { t: pow ? "Pow" : "Num", v: n }]); setPow(false); }}>{n}</button>)}</div>
      <div className="g-cards">
        {OPS.map(([o, label]) => <button key={o} type="button" disabled={opUsed(o)} onClick={() => setToks([...toks, { t: "Op", v: o }])}>{label}</button>)}
        <button type="button" disabled={hasL} onClick={() => setToks([...toks, { t: "LParen" }])}>(</button>
        <button type="button" disabled={hasR} onClick={() => setToks([...toks, { t: "RParen" }])}>)</button>
      </div>
      <div className="g-two"><button type="button" className={`secondary-action ${pow ? "g-picked" : ""}`} onClick={() => setPow(!pow)}>지수 칸에 올리기</button>
        <button type="button" className="secondary-action" onClick={() => { setToks(toks.slice(0, -1)); setPow(false); }}>한 칸 지우기</button></div>
      {msg && <p className="g-error">{msg}</p>}
      <button className="primary-action g-sticky" disabled={busy || toks.length === 0} onClick={() => void send()}>제출</button>
    </section>
  );
}
