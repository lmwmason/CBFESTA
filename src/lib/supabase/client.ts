// Drop-in replacement for the supabase-js client, backed by the CBFESTA Rust API.
// It implements only the calls this app makes (query builder, rpc, functions.invoke, auth, storage, realtime channels),
// so screens keep their existing code. shortcut: nested embed fields are untyped (any); tighten per call site if a typo ever slips through.
/* eslint-disable @typescript-eslint/no-explicit-any, @typescript-eslint/no-unused-vars */
import type { Database } from "./database.types";

type Tables = Database["public"]["Tables"];
type Fns = Database["public"]["Functions"];
// Known columns keep their generated types; fields added by embeds (e.g. booths(name)) are allowed as any.
type Row<T extends keyof Tables> = Tables[T]["Row"] & Record<string, any>;

const API = (import.meta.env.VITE_API_URL ?? "").replace(/\/$/, "");
const TOKEN_KEY = "cbfesta.token";

export const isSupabaseConfigured = true;

export type User = { id: string; email: string; user_metadata: Record<string, any>; app_metadata?: Record<string, any> };
export type Session = { access_token: string; user: User };
type Err = { message: string; code?: string };
// Discriminated like supabase-js so `if (error) throw error` narrows `data` to non-null afterwards.
type Result<D = any> = { data: D; error: null; count?: number | null } | { data: null; error: Err; count?: number | null };

const token = () => localStorage.getItem(TOKEN_KEY);

async function call(path: string, init: { method?: string; body?: unknown; raw?: BodyInit; headers?: Record<string, string> } = {}): Promise<{ ok: boolean; status: number; json: any }> {
  const headers: Record<string, string> = { ...(init.headers ?? {}) };
  const t = token();
  if (t) headers.Authorization = `Bearer ${t}`;
  if (init.body !== undefined) headers["Content-Type"] = "application/json";
  // Retry once on network failure only (flaky school Wi-Fi); an HTTP error is never retried so writes are not repeated.
  for (let attempt = 0; ; attempt++) {
    try {
      const res = await fetch(`${API}/api${path}`, { method: init.method ?? (init.body !== undefined || init.raw ? "POST" : "GET"), headers, body: init.raw ?? (init.body !== undefined ? JSON.stringify(init.body) : undefined) });
      const json = await res.json().catch(() => null);
      if (res.status === 401 && t) { localStorage.removeItem(TOKEN_KEY); emit("SIGNED_OUT"); }
      return { ok: res.ok, status: res.status, json };
    } catch {
      if (attempt >= 1 || init.method === "POST" || init.body !== undefined) return { ok: false, status: 0, json: { error: "네트워크 연결을 확인해 주세요." } };
    }
  }
}

const fail = (r: { json: any; status: number }): Result<any> => ({ data: r.json, error: { message: r.json?.error ?? "요청에 실패했습니다.", code: String(r.status) } });

// ---- auth -------------------------------------------------------------
type Listener = (event: string, session: Session | null) => void;
const listeners = new Set<Listener>();
let meCache: { at: number; value: any } | null = null;

async function me(force = false) {
  if (!token()) return null;
  if (!force && meCache && Date.now() - meCache.at < 5000) return meCache.value;
  const r = await call("/me");
  if (!r.ok) return null;
  meCache = { at: Date.now(), value: r.json };
  return r.json;
}
const toSession = (m: any): Session => ({ access_token: token() ?? "", user: { id: m.id, email: m.email, user_metadata: m.user_metadata ?? {} } });
function emit(event: string) { meCache = null; void me().then((m) => listeners.forEach((l) => l(event, m ? toSession(m) : null))); if (!token()) listeners.forEach((l) => l(event, null)); }

/** Profile, memberships and roles in a single request (the old client needed three). */
export const fetchMe = () => me(true);

const auth = {
  async getSession() { const m = await me(); return { data: { session: m ? toSession(m) : null }, error: null }; },
  async getUser() { const m = await me(); return { data: { user: m ? toSession(m).user : null }, error: null }; },
  onAuthStateChange(cb: Listener) { listeners.add(cb); return { data: { subscription: { unsubscribe: () => { listeners.delete(cb); } } } }; },
  async signInWithPassword({ email, password }: { email: string; password: string }) {
    const r = await call("/auth/login", { body: { id: email.split("@")[0], password } });
    if (!r.ok) return { data: null, error: { message: r.json?.error ?? "로그인에 실패했습니다." } };
    localStorage.setItem(TOKEN_KEY, r.json.token);
    emit("SIGNED_IN");
    return { data: {}, error: null };
  },
  async signOut() { localStorage.removeItem(TOKEN_KEY); emit("SIGNED_OUT"); return { error: null }; },
  async updateUser(p: { password?: string; data?: Record<string, any> }) {
    const r = await call("/me", { method: "PATCH", body: { password: p.password, name: p.data?.full_name, avatarUrl: p.data?.avatar_url } });
    meCache = null;
    return r.ok ? { data: {}, error: null } : { data: null, error: { message: r.json?.error ?? "저장하지 못했습니다." } };
  },
  async signInWithOtp(_args?: unknown) { return { data: null, error: { message: "이메일 로그인은 지원하지 않습니다." } }; },
};

// ---- functions.invoke (old Edge Functions) ------------------------------
const functions = {
  async invoke(name: string, { body }: { body: any }): Promise<Result> {
    let r;
    if (name === "register") r = await call("/auth/register", { body });
    else if (name === "qr" && body.action === "redeem") r = await call("/qr/redeem", { body: { code: body.code } });
    else if (name === "qr" && body.action === "create") r = await call("/qr/create", { body });
    else if (name === "operations" && body.action === "join-queue") r = await call("/queue/join", { body });
    else return { data: null, error: { message: "지원하지 않는 요청입니다." } };
    return r.ok ? { data: r.json, error: null } : fail(r);
  },
};

// ---- rpc ----------------------------------------------------------------
const RPC: Record<string, { path: string; map: (a: any) => any; wrap?: boolean; get?: boolean }> = {
  lookup_student_by_number: { path: "/rpc/lookup-student", map: (a) => ({ studentNumber: a.target_student_number }), wrap: true },
  assign_unassigned_students_to_teams: { path: "/rpc/assign-teams", map: (a) => ({ festivalId: a.target_festival_id, desiredTeamSize: a.desired_team_size ?? null }), wrap: true },
  update_team_branding: { path: "/rpc/team-branding", map: (a) => ({ teamId: a.target_team_id, name: a.new_name, primaryColor: a.new_primary_color, logoUrl: a.new_logo_url ?? null }) },
  purchase_booth_ad: { path: "/rpc/purchase-ad", map: (a) => ({ boothId: a.target_booth_id, minutes: a.minutes, imageUrl: a.image_url ?? null }) },
  get_personal_leaderboard: { path: "/rpc/personal-leaderboard", map: (a) => a.target_festival_id, get: true },
};

async function rpc<F extends keyof Fns>(name: F, args: Fns[F]["Args"]): Promise<Result<Fns[F]["Returns"]>> {
  const def = RPC[name as string];
  if (!def) return { data: null, error: { message: `지원하지 않는 함수입니다: ${name}` } };
  const r = def.get ? await call(`${def.path}/${def.map(args)}`) : await call(def.path, { body: def.map(args) });
  if (!r.ok) return fail(r);
  // The SQL functions returned single-row tables as arrays; keep that shape for callers.
  return { data: def.wrap ? (r.json == null ? [] : [r.json]) : r.json, error: null };
}

// ---- query builder ------------------------------------------------------
type Cond = { col: string; op: string; val?: unknown };
type Embed = { as: string; table: string; fk: string; columns: string[] };

function splitTop(s: string) {
  const out: string[] = []; let depth = 0; let cur = "";
  for (const ch of s) { if (ch === "(") depth++; if (ch === ")") depth--; if (ch === "," && depth === 0) { out.push(cur.trim()); cur = ""; } else cur += ch; }
  if (cur.trim()) out.push(cur.trim());
  return out;
}

class Query<R, D = R[]> implements PromiseLike<Result<D>> {
  private op = "select"; private cols: string[] = []; private embeds: Embed[] = [];
  private where: Cond[] = []; private orConds: Cond[] = []; private orderBy: [string, string][] = [];
  private lim?: number; private count = false; private values: any; private conflict: string[] = []; private mode: "many" | "single" | "maybe" = "many";
  constructor(private table: string) {}

  select(columns = "*", opts?: { count?: string; head?: boolean }) {
    for (const part of splitTop(columns)) {
      const m = part.match(/^([a-z_]+)\((.*)\)$/s);
      if (m) this.embeds.push({ as: m[1], table: m[1], fk: `${m[1].replace(/s$/, "")}_id`, columns: splitTop(m[2]).map((c) => c.trim()) });
      else this.cols.push(part);
    }
    if (opts?.count && opts.head) this.count = true;
    return this;
  }
  insert(values: any) { this.op = "insert"; this.values = values; return this; }
  upsert(values: any, opts?: { onConflict?: string }) { this.op = "insert"; this.values = values; this.conflict = (opts?.onConflict ?? "").split(",").filter(Boolean); return this; }
  update(values: any) { this.op = "update"; this.values = values; return this; }
  delete() { this.op = "delete"; return this; }
  eq(col: string, val: unknown) { this.where.push({ col, op: "eq", val }); return this; }
  neq(col: string, val: unknown) { this.where.push({ col, op: "neq", val }); return this; }
  gt(col: string, val: unknown) { this.where.push({ col, op: "gt", val }); return this; }
  gte(col: string, val: unknown) { this.where.push({ col, op: "gte", val }); return this; }
  lt(col: string, val: unknown) { this.where.push({ col, op: "lt", val }); return this; }
  lte(col: string, val: unknown) { this.where.push({ col, op: "lte", val }); return this; }
  in(col: string, val: unknown[]) { this.where.push({ col, op: "in", val }); return this; }
  is(col: string, val: null) { this.where.push({ col, op: val === null ? "isnull" : "eq", val }); return this; }
  or(expr: string) {
    for (const part of splitTop(expr)) {
      const [col, op, ...rest] = part.split(".");
      const val = rest.join(".");
      this.orConds.push(op === "is" ? { col, op: "isnull" } : { col, op, val });
    }
    return this;
  }
  order(col: string, opts?: { ascending?: boolean }) { this.orderBy.push([col, opts?.ascending === false ? "desc" : "asc"]); return this; }
  limit(n: number) { this.lim = n; return this; }
  single() { this.mode = "single"; return this as unknown as Query<R, R>; }
  maybeSingle() { this.mode = "maybe"; return this as unknown as Query<R, R | null>; }

  private async run(): Promise<Result<D>> {
    const base = { table: this.table, op: this.op, select: this.cols, where: this.where, or: this.orConds, order: this.orderBy, limit: this.lim, count: this.count, on_conflict: this.conflict, embed: this.embeds };
    const rows = Array.isArray(this.values) ? this.values : [this.values];
    const out: any[] = [];
    for (const values of this.op === "insert" || this.op === "update" ? rows : [undefined]) {
      const r = await call("/db", { body: { ...base, values } });
      if (!r.ok) return fail(r) as Result<D>;
      if (this.count) return { data: null as D, error: null, count: r.json.data };
      out.push(...(Array.isArray(r.json.data) ? r.json.data : [r.json.data]));
    }
    if (this.mode === "many") return { data: out as D, error: null };
    if (out.length === 1) return { data: out[0] as D, error: null };
    if (this.mode === "maybe" && out.length === 0) return { data: null as D, error: null };
    return { data: null, error: { message: "JSON object requested, multiple (or no) rows returned", code: "PGRST116" } };
  }
  then<A = Result<D>, B = never>(ok?: ((v: Result<D>) => A | PromiseLike<A>) | null, bad?: ((e: unknown) => B | PromiseLike<B>) | null) { return this.run().then(ok, bad); }
}

// ---- realtime over SSE ----------------------------------------------------
type Channel = { regs: { table: string; cb: () => void }[]; source?: EventSource; scope: { festival?: string; booth?: string }; on: (...a: any[]) => Channel; subscribe: () => Channel };

function channel(): Channel {
  const ch: Channel = {
    regs: [], scope: {},
    on(_kind: string, opts: { table: string; filter?: string }, cb: () => void) {
      ch.regs.push({ table: opts.table, cb });
      const m = opts.filter?.match(/^(festival_id|booth_id)=eq\.(\d+)$/);
      if (m) ch.scope[m[1] === "festival_id" ? "festival" : "booth"] = m[2];
      return ch;
    },
    subscribe() {
      const qs = new URLSearchParams(ch.scope as Record<string, string>).toString();
      const src = new EventSource(`${API}/api/events?${qs}`);
      let timer: ReturnType<typeof setTimeout> | undefined;
      const fire = (tables: string[] | null) => { clearTimeout(timer); timer = setTimeout(() => ch.regs.filter((r) => !tables || tables.includes(r.table)).forEach((r) => r.cb()), 300); };
      src.addEventListener("change", (e) => fire([(e as MessageEvent).data]));
      src.addEventListener("resync", () => fire(null));
      // After a dropped connection pings may have been missed, so refetch everything once it is back.
      let dropped = false; src.onerror = () => { dropped = true; }; src.onopen = () => { if (dropped) { dropped = false; fire(null); } };
      ch.source = src;
      return ch;
    },
  };
  return ch;
}

// ---- storage ---------------------------------------------------------------
const storage = {
  from: (bucket: string) => ({
    async upload(path: string, file: File, _opts?: unknown) {
      const r = await call(`/upload?bucket=${encodeURIComponent(bucket)}&path=${encodeURIComponent(path)}`, { raw: file, headers: { "Content-Type": file.type } });
      return r.ok ? { data: { path }, error: null } : { data: null, error: { message: r.json?.error ?? "업로드하지 못했습니다." } };
    },
    getPublicUrl: (path: string) => ({ data: { publicUrl: `${API}/files/${bucket}/${path}` } }),
  }),
};

export const supabase = {
  from: <T extends keyof Tables>(table: T) => new Query<Row<T>>(table),
  rpc,
  auth,
  functions,
  storage,
  channel: (_name: string) => channel(),
  removeChannel: (ch: Channel) => { ch.source?.close(); return Promise.resolve("ok"); },
};

/** Direct API access for features that are not table/RPC shaped (the game). Throws with the server's message. */
export async function api<T = any>(path: string, body?: unknown, method?: string): Promise<T> {
  const r = await call(path, { body, method });
  if (!r.ok) throw new Error(r.json?.error ?? "요청에 실패했어요. 잠시 후 다시 시도해 주세요.");
  return r.json as T;
}
