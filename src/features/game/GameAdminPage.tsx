/* eslint-disable react-hooks/set-state-in-effect, react-hooks/purity */
import { useCallback, useEffect, useState } from "react";
import QRCode from "qrcode";
import { api } from "../../lib/supabase/client";
import { useAuth } from "../auth/auth-context";
import { KINGDOM } from "./api";
import "./game.css";

type Overview = {
  missions: { id: number; key: string; seq: number; title: string; kind: string; ready: boolean }[];
  game: { phase: string; started_at: string | null; dusk_done: boolean; final_deadline: string | null; gauge_offset: number; easter_egg_active: boolean; ending: unknown } | null;
  gauge: number;
  teams: { id: number; name: string; key: string | null; score: number; truth: boolean; autonomy: boolean; final_choice: string | null; members: number; missions_done: number }[];
};
type QrRow = { id: number; kind: string; mission_id: number | null; slot: number; label: string; meta: Record<string, unknown>; token: string };

export function GameAdminPage() {
  const { activeMembership } = useAuth();
  const f = activeMembership?.festival_id;
  const [ov, setOv] = useState<Overview | null>(null);
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);
  const load = useCallback(async () => { if (f) setOv(await api<Overview>(`/game/admin/${f}/overview`)); }, [f]);
  useEffect(() => { void load().catch((e) => setMsg({ ok: false, text: e.message })); const t = setInterval(() => { if (!document.hidden) void load().catch(() => undefined); }, 10000); return () => clearInterval(t); }, [load]);
  const run = async (fn: () => Promise<unknown>, ok: string, confirmText?: string) => {
    if (confirmText && !window.confirm(confirmText)) return;
    try { await fn(); setMsg({ ok: true, text: ok }); await load(); } catch (e) { setMsg({ ok: false, text: e instanceof Error ? e.message : "실패했어요." }); }
  };
  const post = (path: string, body: unknown = {}) => api(`/game/admin/${f}/${path}`, body);
  if (!f) return null;
  if (!ov) return <main className="g-admin"><p>불러오는 중…</p></main>;
  const g = ov.game;
  return (
    <main className="g-admin">
      <h1>사름제 운영</h1>
      {ov.missions.filter((m) => !m.ready).map((m) => <p key={m.id} className="form-error" role="alert">⚠ {m.key}{m.seq} {m.title}: 문항이 비어 있어 학생이 통과할 수 없어요. 아래 '문구·정답·퀴즈 수정'에서 채워 주세요.</p>)}
      {msg && <p className={msg.ok ? "form-success" : "form-error"} role="status">{msg.text}</p>}

      <section className="g-card">
        <h2>1. 준비</h2>
        {!g && <p className="g-muted">아직 게임 데이터가 없어요. 기획서의 미션 15개와 황혼의 종이 8장을 불러옵니다.</p>}
        <button className="primary-action" onClick={() => void run(() => post("seed"), "기획서 기본 데이터를 불러왔어요.", g ? "미션 문구·정답을 기본값으로 덮어씁니다. 계속할까요?" : undefined)}>{g ? "기본 데이터 다시 불러오기" : "기본 데이터 불러오기"}</button>
        <h3>팀 → 왕국</h3>
        {ov.teams.map((t) => (
          <label key={t.id} className="g-field">{t.name} ({t.members}명)
            <select value={t.key ?? ""} onChange={(e) => void run(() => post("kingdoms", { assign: [{ team_id: t.id, key: e.target.value || null }] }), `${t.name} 왕국 배정을 바꿨어요.`)}>
              <option value="">배정 안 함</option>{["A", "B", "C"].map((k) => <option key={k} value={k}>{k} · {KINGDOM[k].name}</option>)}
            </select></label>
        ))}
      </section>

      {g && <>
        <section className="g-card">
          <h2>2. 진행</h2>
          <p>현재 단계: <b>{g.phase}</b> · 재난 게이지 {ov.gauge.toFixed(1)}%</p>
          <div className="g-two">
            <button className="secondary-action" onClick={() => void run(() => post("phase", { phase: "opening" }), "오프닝 단계")}>오프닝</button>
            <button className="secondary-action" onClick={() => void run(() => post("phase", { phase: "free" }), "자유 진행 시작", "자유 진행을 시작합니다. 재난 게이지 시계가 시작돼요.")}>자유 진행</button>
            <button className="secondary-action" disabled={g.dusk_done} onClick={() => void run(() => post("dusk/start"), "황혼의 시간을 시작했어요.", "황혼의 시간을 시작할까요? 전 왕국에 공지돼요.")}>황혼 시작</button>
            <button className="secondary-action" onClick={() => void run(() => post("dusk/end"), "황혼의 시간 종료, 순위 점수를 지급했어요.", "황혼의 시간을 종료하고 500/300/100점을 지급할까요?")}>황혼 종료</button>
          </div>
          <Deadline onOpen={(iso) => void run(() => post("final/open", { deadline: iso }), "최종 선택을 열었어요.")} />
          <button className="primary-action g-danger" onClick={() => void run(() => post("resolve"), "엔딩을 판정했어요.", "엔딩을 판정합니다. 되돌릴 수 없어요. 계속할까요?")}>엔딩 판정</button>
          <Num label="게이지 보정(%)" initial={g.gauge_offset} onSave={(v) => void run(() => post("gauge", { offset: v }), "게이지를 보정했어요.")} />
          <label className="g-check"><input type="checkbox" checked={g.easter_egg_active} onChange={(e) => void run(() => post("egg-active", { active: e.target.checked }), "이스터에그 표시를 바꿨어요.")} /> 이스터에그 문구 표시</label>
        </section>

        <section className="g-card">
          <h2>3. 왕국 현황</h2>
          <table className="g-table"><thead><tr><th>왕국</th><th>점수</th><th>미션</th><th>진실</th><th>자립</th><th>최종</th></tr></thead>
            <tbody>{ov.teams.filter((t) => t.key).map((t) => <tr key={t.id}><td>{t.key} {t.name}</td><td>{t.score.toLocaleString()}</td><td>{t.missions_done}/5</td><td>{t.truth ? "O" : "-"}</td><td>{t.autonomy ? "O" : "-"}</td><td>{t.final_choice ?? "-"}</td></tr>)}</tbody></table>
          <Adjust teams={ov.teams} onSubmit={(team_id, points, reason) => void run(() => post("adjust", { team_id, points, reason }), "점수를 조정했어요.")} />
          <Force ov={ov} onSubmit={(mission_id, team_id) => void run(() => post("force-complete", { mission_id, team_id }), "미션을 완료 처리했어요.", "이 미션을 강제로 완료 처리할까요? 점수가 지급돼요.")} />
        </section>
        <CatReview festival={f} />
        <QrManager festival={f} missions={ov.missions} />
        <ContentEditor festival={f} missions={ov.missions} />
      </>}
    </main>
  );
}

type Sight = { id: number; image_url: string; team: string; student: string; note: string };
function CatReview({ festival }: { festival: number }) {
  const [list, setList] = useState<Sight[]>([]);
  const [err, setErr] = useState("");
  const load = useCallback(() => api<Sight[]>(`/game/admin/${festival}/cat-sightings`).then(setList).catch((e) => setErr(e.message)), [festival]);
  useEffect(() => { void load(); const t = setInterval(() => { if (!document.hidden) void load(); }, 10000); return () => clearInterval(t); }, [load]);
  const decide = async (id: number, approve: boolean) => { try { await api(`/game/admin/${festival}/cat-sightings/${id}`, { approve }); } catch (e) { setErr(e instanceof Error ? e.message : "처리하지 못했어요."); } await load(); };
  return (
    <section className="g-card g-stack">
      <h2>고양이 목격 제보 ({list.length})</h2>
      {err && <p className="form-error">{err}</p>}
      {list.length === 0 && <p className="g-muted">확인할 제보가 없어요.</p>}
      {list.map((x) => (
        <div key={x.id} className="g-stack">
          <a href={x.image_url} target="_blank" rel="noreferrer"><img src={x.image_url} alt="제보 사진" loading="lazy" decoding="async" style={{ width: "100%", maxHeight: 280, objectFit: "cover", borderRadius: 12 }} /></a>
          <p>{x.team} · {x.student}</p>
          <div className="g-two"><button className="primary-action" onClick={() => void decide(x.id, true)}>승인 +100</button><button className="secondary-action" onClick={() => void decide(x.id, false)}>반려</button></div>
        </div>
      ))}
    </section>
  );
}

function Deadline({ onOpen }: { onOpen: (iso: string) => void }) {
  const [v, setV] = useState("");
  return <div className="g-inline"><label className="g-field">최종 선택 마감<input type="datetime-local" value={v} onChange={(e) => setV(e.target.value)} /></label><button className="secondary-action" disabled={!v} onClick={() => onOpen(new Date(v).toISOString())}>최종 선택 열기</button></div>;
}
function Num({ label, initial, onSave }: { label: string; initial: number; onSave: (v: number) => void }) {
  const [v, setV] = useState(String(initial));
  return <div className="g-inline"><label className="g-field">{label}<input inputMode="decimal" value={v} onChange={(e) => setV(e.target.value)} /></label><button className="secondary-action" disabled={Number.isNaN(Number(v))} onClick={() => onSave(Number(v))}>적용</button></div>;
}
function Adjust({ teams, onSubmit }: { teams: Overview["teams"]; onSubmit: (t: number, p: number, r: string) => void }) {
  const [t, setT] = useState(0); const [p, setP] = useState(""); const [r, setR] = useState("");
  return (
    <form className="g-inline" onSubmit={(e) => { e.preventDefault(); onSubmit(t || teams[0]?.id, Number(p), r); setP(""); setR(""); }}>
      <label className="g-field">점수 조정<select value={t} onChange={(e) => setT(Number(e.target.value))}>{teams.filter((x) => x.key).map((x) => <option key={x.id} value={x.id}>{x.name}</option>)}</select></label>
      <input inputMode="numeric" placeholder="±점수" value={p} onChange={(e) => setP(e.target.value)} aria-label="점수" />
      <input placeholder="사유" value={r} onChange={(e) => setR(e.target.value)} aria-label="사유" />
      <button className="secondary-action" disabled={!Number(p)}>적용</button>
    </form>
  );
}
function Force({ ov, onSubmit }: { ov: Overview; onSubmit: (m: number, t: number) => void }) {
  const [m, setM] = useState(0); const [t, setT] = useState(0);
  const teams = ov.teams.filter((x) => x.key);
  return (
    <div className="g-inline"><label className="g-field">미션 강제 완료
      <select value={m} onChange={(e) => setM(Number(e.target.value))}><option value={0}>미션 선택</option>{ov.missions.map((x) => <option key={x.id} value={x.id}>{x.key}-{x.seq} {x.title}</option>)}</select></label>
      <select value={t} onChange={(e) => setT(Number(e.target.value))} aria-label="팀"><option value={0}>팀 선택</option>{teams.map((x) => <option key={x.id} value={x.id}>{x.name}</option>)}</select>
      <button className="secondary-action" disabled={!m || !t} onClick={() => onSubmit(m, t)}>완료 처리</button></div>
  );
}

function QrManager({ festival, missions }: { festival: number; missions: Overview["missions"] }) {
  const [rows, setRows] = useState<(QrRow & { img: string })[]>([]);
  const [kind, setKind] = useState("mission"); const [mission, setMission] = useState(0); const [slot, setSlot] = useState("0"); const [label, setLabel] = useState(""); const [num, setNum] = useState("1");
  const [err, setErr] = useState("");
  const load = useCallback(async () => {
    const list = await api<QrRow[]>(`/game/admin/${festival}/qr`);
    setRows(await Promise.all(list.map(async (r) => ({ ...r, img: await QRCode.toDataURL(`${window.location.origin}/q/${r.token}`, { margin: 1, width: 320 }) }))));
  }, [festival]);
  useEffect(() => { void load().catch(() => undefined); }, [load]);
  const create = async () => {
    setErr("");
    try { await api(`/game/admin/${festival}/qr`, { kind, mission_id: kind === "mission" ? mission : null, slot: Number(slot), label: label || kind, meta: kind === "dusk" ? { number: Number(num) } : kind === "decoy" ? { message: "그건 아니야~" } : {} }); setLabel(""); await load(); }
    catch (e) { setErr(e instanceof Error ? e.message : "만들지 못했어요."); }
  };
  return (
    <section className="g-card">
      <h2>4. QR 만들기·인쇄</h2>
      <div className="g-inline g-noprint">
        <select value={kind} onChange={(e) => setKind(e.target.value)} aria-label="종류"><option value="mission">미션</option><option value="decoy">가짜(의자 등)</option><option value="dusk">황혼의 종이</option><option value="altar">제단</option></select>
        {kind === "mission" && <select value={mission} onChange={(e) => setMission(Number(e.target.value))} aria-label="미션"><option value={0}>미션 선택</option>{missions.map((x) => <option key={x.id} value={x.id}>{x.key}-{x.seq} {x.title}</option>)}</select>}
        {kind === "mission" && <input inputMode="numeric" value={slot} onChange={(e) => setSlot(e.target.value)} aria-label="슬롯" placeholder="슬롯" />}
        {kind === "dusk" && <input inputMode="numeric" value={num} onChange={(e) => setNum(e.target.value)} aria-label="종이 번호" placeholder="번호 1~8" />}
        <input value={label} onChange={(e) => setLabel(e.target.value)} placeholder="라벨 (예: A4 병 3번)" aria-label="라벨" />
        <button className="primary-action" disabled={kind === "mission" && !mission} onClick={() => void create()}>만들기</button>
        <button className="secondary-action" onClick={() => window.print()}>인쇄</button>
      </div>
      {err && <p className="form-error">{err}</p>}
      <div className="g-qr-grid">{rows.map((r) => <figure key={r.id}><img src={r.img} alt={r.label} /><figcaption><b>{r.label}</b><small>{r.kind}{r.kind === "mission" ? ` · 슬롯 ${r.slot}` : ""}</small></figcaption></figure>)}</div>
    </section>
  );
}

type MissionDoc = { title: string; location: string | null; hint: string | null; intro_text: string | null; outro_text: string | null; public_config: unknown; secret_config: unknown };
type Paper = { number: number; foreign_text: string; language: string; answer_ko: string };

/** 미션 문구·정답·퀴즈, 황혼의 종이 문구를 배포 없이 고친다. 퀴즈 문항은 public_config.questions / secret_config.answers. */
function ContentEditor({ festival, missions }: { festival: number; missions: Overview["missions"] }) {
  const [id, setId] = useState(0);
  const [doc, setDoc] = useState<MissionDoc | null>(null);
  const [pub, setPub] = useState(""); const [sec, setSec] = useState("");
  const [papers, setPapers] = useState<Paper[]>([]);
  const [msg, setMsg] = useState("");
  useEffect(() => { void api<Paper[]>(`/game/admin/${festival}/papers`).then(setPapers).catch(() => undefined); }, [festival]);
  const pick = async (v: number) => {
    setId(v); setMsg("");
    if (!v) { setDoc(null); return; }
    const d = await api<MissionDoc>(`/game/admin/${festival}/missions/${v}`);
    setDoc(d); setPub(JSON.stringify(d.public_config, null, 2)); setSec(JSON.stringify(d.secret_config, null, 2));
  };
  const save = async () => {
    if (!doc) return;
    try { await api(`/game/admin/${festival}/missions/${id}`, { ...doc, public_config: JSON.parse(pub), secret_config: JSON.parse(sec) }, "PUT"); setMsg("저장했어요."); }
    catch (e) { setMsg(e instanceof SyntaxError ? "JSON 형식이 올바르지 않아요." : e instanceof Error ? e.message : "저장하지 못했어요."); }
  };
  const savePaper = async (p: Paper) => { try { await api(`/game/admin/${festival}/papers/${p.number}`, p, "PUT"); setMsg(`종이 ${p.number}번을 저장했어요.`); } catch (e) { setMsg(e instanceof Error ? e.message : "저장하지 못했어요."); } };
  const set = (k: keyof MissionDoc) => (e: { target: { value: string } }) => doc && setDoc({ ...doc, [k]: e.target.value });
  return (
    <section className="g-card">
      <h2>5. 문구·정답·퀴즈 수정</h2>
      <select value={id} onChange={(e) => void pick(Number(e.target.value))} aria-label="미션"><option value={0}>미션 선택</option>{missions.map((x) => <option key={x.id} value={x.id}>{x.key}-{x.seq} {x.title}</option>)}</select>
      {doc && <div className="g-stack">
        <label className="g-field">제목<input value={doc.title} onChange={set("title")} /></label>
        <label className="g-field">장소<input value={doc.location ?? ""} onChange={set("location")} /></label>
        <label className="g-field">시작 힌트<input value={doc.hint ?? ""} onChange={set("hint")} /></label>
        <label className="g-field">시작 대사<textarea rows={3} value={doc.intro_text ?? ""} onChange={set("intro_text")} /></label>
        <label className="g-field">해결 후 대사(단서)<textarea rows={3} value={doc.outro_text ?? ""} onChange={set("outro_text")} /></label>
        <label className="g-field">공개 설정(JSON)<textarea rows={8} value={pub} onChange={(e) => setPub(e.target.value)} spellCheck={false} /></label>
        <label className="g-field">비공개 설정(JSON · 정답/힌트)<textarea rows={8} value={sec} onChange={(e) => setSec(e.target.value)} spellCheck={false} /></label>
        <button className="primary-action" onClick={() => void save()}>저장</button>
      </div>}
      <h3>황혼의 종이 8장</h3>
      {papers.map((p, i) => (
        <div key={p.number} className="g-inline">
          <b>{p.number}</b>
          <input value={p.foreign_text} aria-label="외국어 문구" onChange={(e) => setPapers(papers.map((x, j) => (j === i ? { ...x, foreign_text: e.target.value } : x)))} />
          <input value={p.language} aria-label="언어" onChange={(e) => setPapers(papers.map((x, j) => (j === i ? { ...x, language: e.target.value } : x)))} />
          <input value={p.answer_ko} aria-label="정답(한국어)" onChange={(e) => setPapers(papers.map((x, j) => (j === i ? { ...x, answer_ko: e.target.value } : x)))} />
          <button className="secondary-action" onClick={() => void savePaper(p)}>저장</button>
        </div>
      ))}
      {msg && <p className="g-muted" role="status">{msg}</p>}
    </section>
  );
}
