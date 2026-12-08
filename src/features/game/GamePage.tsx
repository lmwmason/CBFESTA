import { useState, type FormEvent } from "react";
import { Link, Navigate } from "react-router-dom";
import { ArrowRight, Check, Lock, QrCode, ScrollText } from "lucide-react";
import { api } from "../../lib/supabase/client";
import { useAuth } from "../auth/auth-context";
import { CountUp } from "./CountUp";
import { KINGDOM, useGameHome, type Home } from "./api";
import "./game.css";

const PHASE: Record<Home["phase"], string> = { opening: "오프닝 준비 중", free: "자유 진행", dusk: "황혼의 시간", final: "신 앞의 맹세", ended: "엔딩" };

export function GamePage() {
  const { user, loading } = useAuth();
  const { home, error, reload } = useGameHome();
  if (loading) return null;
  if (!user) return <Navigate to="/login?next=%2Fgame" replace />;
  if (error && !home) return <main className="g-page g-center"><p className="g-error">{error}</p><button className="secondary-action" onClick={() => void reload()}>다시 시도</button></main>;
  if (!home) return <main className="g-page g-center"><p>불러오는 중…</p></main>;
  if (!home.game) return <main className="g-page g-center"><h1>사름제</h1><p>아직 게임이 시작되지 않았어요.</p></main>;
  const k = KINGDOM[home.team.key] ?? { name: "왕국", planet: "" };
  const mine = home.ranking.find((t) => t.id === home.team.id);
  return (
    <main className="g-page">
      <header className="g-head" style={{ ["--kc" as string]: mine?.color ?? "#f52a9a" }}>
        <small>{k.planet}</small>
        <h1>{mine?.name ?? k.name} 왕국</h1>
        <div className="g-chips"><span className="g-chip">{PHASE[home.phase]}</span>{home.vanished && <span className="g-chip g-chip-dim">사라진 자</span>}</div>
      </header>

      {home.easter_egg_active && <p className="g-banner">붉은 실은 세 행성을 잇는다.</p>}
      <NextStep home={home} />
      {home.phase === "ended" && <Ending home={home} />}
      {home.phase === "dusk" && <Dusk home={home} reload={reload} />}
      {home.phase === "final" && <Final home={home} reload={reload} />}
      {home.truth_unlocked && home.phase !== "ended" && <Condition home={home} reload={reload} />}
      <Gauge value={home.gauge} />
      <section className="g-card g-score">
        <div><small>총애 포인트</small><b><CountUp value={mine?.score ?? 0} /></b></div>
        <div><small>왕국 순위</small><b>{home.team.rank ?? "-"}위</b></div>
        <div><small>내 기여</small><b><CountUp value={home.my_points} /></b></div>
      </section>
      <Ranking home={home} />

      <section className="g-card">
        <h2>테마 미션</h2>
        <ul className="g-missions">
          {home.missions.map((m) => (
            <li key={m.id} className={`g-mission ${m.status}`}>
              {m.status === "locked" ? <span className="g-mission-body"><Lock /><b>{m.seq}. ???</b></span> : (
                <Link className="g-mission-body" to={`/game/missions/${m.id}`}>
                  {m.status === "done" ? <Check /> : <b className="g-seq">{m.seq}</b>}
                  <span><b>{m.title}</b><small>{m.location}</small></span>
                  <em>{m.points}점</em>
                </Link>
              )}
            </li>
          ))}
        </ul>
      </section>
      <Clues home={home} />
      <Guide />
    </main>
  );
}

export function Gauge({ value }: { value: number }) {
  const tone = value >= 80 ? "danger" : value >= 50 ? "warn" : "ok";
  return (
    <section className="g-card" aria-label="재난 게이지">
      <div className="g-row"><b>재난 게이지</b><span className={`g-tone ${tone}`}><CountUp value={value} decimals={1} />%</span></div>
      <div className="g-bar" role="progressbar" aria-valuenow={Math.round(value)} aria-valuemin={0} aria-valuemax={100}><i className={tone} style={{ width: `${value}%` }} /></div>
      <small>시간이 지나면 오르고, 부스에 참여할 때마다 내려가요. 100%가 되면 모두 소멸해요.</small>
    </section>
  );
}

function Ranking({ home }: { home: Home }) {
  const max = Math.max(1, ...home.ranking.map((t) => t.score));
  return (
    <section className="g-card">
      <h2>신의 총애</h2>
      {home.ranking.map((t, i) => (
        <div key={t.id} className={`g-rank ${t.id === home.team.id ? "me" : ""}`}>
          <span className="g-pos">{i + 1}</span><span className="g-name">{t.name}</span>
          <div className="g-bar slim"><i style={{ width: `${(t.score / max) * 100}%`, background: t.color }} /></div>
          <b>{t.score.toLocaleString()}</b>
        </div>
      ))}
    </section>
  );
}

function Clues({ home }: { home: Home }) {
  const done = home.missions.filter((m) => m.status === "done");
  return (
    <section className="g-card">
      <h2><ScrollText /> 받은 단서</h2>
      {done.length === 0 && <p className="g-muted">미션을 해결하면 단서가 모여요.</p>}
      {done.map((m) => <p key={m.id} className="g-clue"><b>{m.seq}.</b> {m.outro_text}</p>)}
      {home.papers.length > 0 && (
        <div className="g-papers"><small>황혼의 종이로 찾은 단어</small>
          <p>{home.papers.map((p) => <span key={p.number}><sup>{p.number}</sup>{p.word}</span>)}</p></div>
      )}
    </section>
  );
}

function Dusk({ home, reload }: { home: Home; reload: () => Promise<void> }) {
  const [msg, setMsg] = useState("");
  const join = async () => { setMsg(""); try { await api("/game/dusk/join", {}); await reload(); } catch (e) { setMsg(e instanceof Error ? e.message : "참가하지 못했어요."); } };
  return (
    <section className="g-card g-dusk">
      <h2>황혼의 시간</h2>
      <p>사름터와 청운터를 포함한 1층 주변에 숨겨진 종이 8장을 찾으세요. 왕국당 선착순 5명만 참가할 수 있어요.</p>
      {home.dusk_joined ? <p className="g-ok">참가자로 선발됐어요. 종이의 QR을 스캔하세요!</p> : <button className="primary-action" onClick={() => void join()}>황혼 참가</button>}
      {msg && <p className="g-error">{msg}</p>}
    </section>
  );
}

/** 국가장만 제출한다. 다른 왕국에는 공개되지 않는다. */
function Final({ home, reload }: { home: Home; reload: () => Promise<void> }) {
  const [msg, setMsg] = useState("");
  const send = async (choice: "rescue" | "solidarity") => { setMsg(""); try { await api("/game/final/choice", { choice }); await reload(); } catch (e) { setMsg(e instanceof Error ? e.message : "제출하지 못했어요."); } };
  const label = { rescue: "구원 요청", solidarity: "연대" } as const;
  const deadline = home.final_deadline ? new Date(home.final_deadline).toLocaleTimeString("ko-KR", { hour: "2-digit", minute: "2-digit" }) : null;
  return (
    <section className="g-card g-final">
      <h2>신 앞의 맹세</h2>
      {deadline && <p>마감 {deadline}까지 비공개로 제출해요. 마감 전에는 바꿀 수 있어요.</p>}
      {home.team.captain ? (
        <div className="g-two">
          {(["rescue", "solidarity"] as const).map((c) => <button key={c} className={`secondary-action ${home.final_choice === c ? "g-picked" : ""}`} onClick={() => void send(c)}>{label[c]}</button>)}
        </div>
      ) : <p className="g-muted">국가장이 최종 선택을 제출해요.</p>}
      {home.final_choice && <p className="g-ok">현재 선택: {label[home.final_choice]}</p>}
      {msg && <p className="g-error">{msg}</p>}
    </section>
  );
}

/** 왕국별 자립 조건 (행성 A 기록 · B 제단 · C 투표). 테마 미션 5를 해결해야 열린다. */
function Condition({ home, reload }: { home: Home; reload: () => Promise<void> }) {
  const [text, setText] = useState("");
  const [msg, setMsg] = useState("");
  const run = async (fn: () => Promise<unknown>, ok = "") => { setMsg(""); try { await fn(); setMsg(ok); await reload(); } catch (e) { setMsg(e instanceof Error ? e.message : "처리하지 못했어요."); } };
  const key = home.team.key;
  const submitRecord = (e: FormEvent) => { e.preventDefault(); void run(() => api("/game/record", { body: text }), "기록을 남겼어요.").then(() => setText("")); };
  const selfWon = (home.votes.self ?? 0) * 2 > Object.values(home.votes).reduce((a, b) => a + b, 0) && (home.votes.self ?? 0) > 0;
  return (
    <section className="g-card">
      <h2>자립 조건 {home.autonomy_met && <span className="g-chip">충족</span>}</h2>
      {key === "A" && (
        <form onSubmit={submitRecord} className="g-stack">
          <p>천 년 후의 사람들에게 남기는 한 줄 기록을 10개 이상 남기면 자립 조건을 채워요. ({home.records}/10)</p>
          <input value={text} onChange={(e) => setText(e.target.value)} maxLength={200} placeholder="한 줄 기록" />
          <button className="primary-action" disabled={!text.trim()}>기록 남기기</button>
        </form>
      )}
      {key === "B" && <p>2-2 교실 제단의 QR을 스캔해 팥찌를 바치세요. 3명 이상이면 자립 조건 충족, 5명 이상이면 +300점이에요. (현재 {home.sacrifices}명)</p>}
      {key === "C" && (
        <div className="g-stack">
          <p>누가 요석이 될지 왕국원 과반수로 정해요. (자기 선택: {home.my_vote ? (home.my_vote === "self" ? "내가 요석" : "소타가 요석") : "미선택"})</p>
          <div className="g-two">
            <button className={`secondary-action ${home.my_vote === "self" ? "g-picked" : ""}`} onClick={() => void run(() => api("/game/vote", { choice: "self" }))}>내가 요석 ({home.votes.self ?? 0})</button>
            <button className={`secondary-action ${home.my_vote === "sota" ? "g-picked" : ""}`} onClick={() => void run(() => api("/game/vote", { choice: "sota" }))}>소타가 요석 ({home.votes.sota ?? 0})</button>
          </div>
          {selfWon && !home.autonomy_met && <button className="primary-action" onClick={() => void run(() => api("/game/volunteer", {}), "요석이 되었어요.")}>내가 요석이 될게요</button>}
        </div>
      )}
      {msg && <p className="g-muted">{msg}</p>}
    </section>
  );
}

function Ending({ home }: { home: Home }) {
  const mine = home.ending?.endings.find((e) => e.team_id === home.team.id)?.ending;
  const text = { A: "신에게 선택받아 구원받았어요.", B: "신의 선택 없이도 스스로 재난을 이겨내고 살아남았어요.", C: "세 행성이 붉은 실로 다시 이어지고, 모두 살아남았어요.", D: "아무도 살아남지 못했어요." } as const;
  return (
    <section className="g-card g-ending">
      <h2>엔딩 {mine}</h2>
      <p className="g-big">{mine ? text[mine] : "결과를 불러오지 못했어요."}</p>
      {home.ending?.endings.length ? <p className="g-muted">모든 왕국의 결말은 시청각실 발표에서 확인하세요.</p> : null}
    </section>
  );
}

/** The one thing to do next, in plain words, so nobody has to work out the screen. */
function NextStep({ home }: { home: Home }) {
  const next = home.missions.find((m) => m.status === "active");
  let title = "", body = "", to = "", cta = "";
  if (home.phase === "opening") { title = "곧 시작해요"; body = "오프닝이 끝나면 미션이 열려요. 안내 방송을 기다려 주세요."; }
  else if (home.phase === "ended") { title = "모든 게임이 끝났어요"; body = "아래에서 우리 왕국의 결말을 확인하세요."; }
  else if (home.phase === "final") { title = "최종 선택 시간"; body = home.team.captain ? "국가장은 아래에서 구원 요청 또는 연대를 골라 제출하세요." : "국가장이 왕국의 최종 선택을 제출해요. 의견을 모아 전해 주세요."; }
  else if (home.phase === "dusk") { title = "황혼의 시간"; body = home.dusk_joined ? "숨겨진 종이의 QR을 찾아 스캔하고 단어를 맞혀요." : "아래 '황혼 참가'를 눌러 선발되면 종이를 찾을 수 있어요."; }
  else if (next) { title = `다음 미션 ${next.seq}. ${next.title}`; body = next.location ? `📍 ${next.location}에서 시작해요.` : "미션 화면에서 자세히 확인하세요."; to = `/game/missions/${next.id}`; cta = "미션 보기"; }
  else { title = "열린 미션을 모두 마쳤어요"; body = "부스를 돌며 체크인하면 점수가 쌓이고 재난 게이지가 내려가요."; to = "/booths"; cta = "부스 둘러보기"; }
  return (
    <section className="g-next">
      <small>지금 할 일</small><h2>{title}</h2><p>{body}</p>
      {to && <Link className="primary-action" to={to}>{cta} <ArrowRight /></Link>}
      <Link className="g-next-scan" to="/check-in"><QrCode /> QR 스캔 (부스 체크인·미션 공용)</Link>
    </section>
  );
}

function Guide() {
  return (
    <details className="g-card g-guide">
      <summary>사름제는 어떻게 하나요?</summary>
      <ol>
        <li><b>왕국</b>: 우리 반이 아니라 3개 왕국(혜성·홍수·지진) 중 하나로 겨뤄요.</li>
        <li><b>총애 포인트</b>: 부스에서 체크인하면 +10점(부스마다 1번), 테마 미션을 풀면 큰 점수가 들어와요.</li>
        <li><b>QR 스캔</b>: 아래 가운데 QR 버튼 하나로 부스 체크인과 미션 QR을 모두 읽어요.</li>
        <li><b>재난 게이지</b>: 시간이 지나면 오르고, 부스에 참여하면 내려가요. 100%가 되면 모두 소멸해요.</li>
        <li><b>미션</b>: 순서대로 열려요. 여럿이 함께 해야 하는 미션은 팀원이 각자 QR을 스캔해요.</li>
      </ol>
    </details>
  );
}
