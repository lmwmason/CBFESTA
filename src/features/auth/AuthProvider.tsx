import {
  useCallback,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { fetchMe, isSupabaseConfigured, supabase, type Session } from "../../lib/supabase/client";
import { AuthContext, type AuthValue, type FestivalRole, type Membership } from "./auth-context";
const ACTIVE_FESTIVAL_KEY = "cbfesta.activeFestivalId";
const LOGIN_EMAIL_DOMAIN = "cbfesta.local";
function toLoginEmail(id: string) {
  return `${id.trim().toLowerCase()}@${LOGIN_EMAIL_DOMAIN}`;
}

export function AuthProvider({ children }: { children: ReactNode }) {
  const [session, setSession] = useState<Session | null>(null);
  const [memberships, setMemberships] = useState<Membership[]>([]);
  const [rolesByFestival, setRolesByFestival] = useState<Record<number, FestivalRole[]>>({});
  const [loading, setLoading] = useState(isSupabaseConfigured);
  const [activeFestivalId, setActiveFestivalId] = useState<number | null>(
    () => {
      const stored = localStorage.getItem(ACTIVE_FESTIVAL_KEY);
      return stored ? Number(stored) : null;
    },
  );

  const refreshMemberships = useCallback(async () => {
    // One request returns the profile, memberships and roles (profiles are kept in sync by a DB trigger).
    const me = await fetchMe();
    if (!me) {
      setMemberships([]);
      setRolesByFestival({});
      return;
    }
    const next = (me.memberships ?? []) as Membership[];
    setMemberships(next);
    setRolesByFestival(
      (me.roles ?? []).reduce((all: Record<number, FestivalRole[]>, item: { festival_id: number; role: string }) => {
        (all[item.festival_id] ??= []).push(item.role as FestivalRole);
        return all;
      }, {}),
    );
    if (next[0]) setActiveFestivalId((current) => current ?? next[0].festival_id);
  }, []);

  useEffect(() => {
    if (!supabase) return;
    void supabase.auth
      .getSession()
      .then(async ({ data }) => {
        setSession(data.session);
        if (data.session) await refreshMemberships();
      })
      .catch(() => {
        setSession(null);
        setMemberships([]);
      })
      .finally(() => setLoading(false));
    const { data: listener } = supabase.auth.onAuthStateChange(
      (_event, next) => {
        setSession(next);
        if (next) void refreshMemberships();
        else { setMemberships([]); setRolesByFestival({}); }
      },
    );
    return () => listener.subscription.unsubscribe();
  }, [refreshMemberships]);

  const setActiveFestival = (festivalId: number) => {
    localStorage.setItem(ACTIVE_FESTIVAL_KEY, String(festivalId));
    setActiveFestivalId(festivalId);
  };
  const signIn = useCallback(async (id: string, password: string) => {
    if (!supabase) throw new Error("Supabase 설정이 필요합니다.");
    const { error } = await supabase.auth.signInWithPassword({
      email: toLoginEmail(id),
      password,
    });
    if (error) throw error;
  }, []);
  const signUp = useCallback(
    async ({
      id,
      password,
      name,
      studentNumber,
      accountType,
    }: {
      id: string;
      password: string;
      name: string;
      studentNumber: string;
      accountType: "student" | "teacher";
    }) => {
      if (!supabase) throw new Error("Supabase 설정이 필요합니다.");
      const { data, error } = await supabase.functions.invoke("register", {
        body: { id, password, name, studentNumber, accountType },
      });
      if (error)
        throw new Error(
          (data as { error?: string } | null)?.error ?? error.message,
        );
      await signIn(id, password);
    },
    [signIn],
  );
  const updateAccount = useCallback(
    async ({
      name,
      password,
      avatarUrl,
    }: {
      name?: string;
      password?: string;
      avatarUrl?: string;
    }) => {
      if (!supabase) throw new Error("Supabase 설정이 필요합니다.");
      const payload: { password?: string; data?: Record<string, unknown> } = {};
      if (password) payload.password = password;
      if (name || avatarUrl) {
        payload.data = {
          ...(name ? { full_name: name } : {}),
          ...(avatarUrl ? { avatar_url: avatarUrl } : {}),
        };
      }
      if (!payload.password && !payload.data) return;
      const { error } = await supabase.auth.updateUser(payload);
      if (error) throw error;
      await refreshMemberships();
    },
    [refreshMemberships],
  );
  const signOut = async () => {
    if (!supabase) return;
    const { error } = await supabase.auth.signOut();
    if (error) throw error;
    setSession(null);
    setMemberships([]);
    setRolesByFestival({});
  };
  const activeMembership =
    memberships.find((item) => item.festival_id === activeFestivalId) ??
    memberships[0] ??
    null;
  const activeRoles = activeMembership ? rolesByFestival[activeMembership.festival_id] ?? [] : [];
  const value = useMemo<AuthValue>(
    () => ({
      configured: isSupabaseConfigured,
      loading,
      session,
      user: session?.user ?? null,
      memberships,
      activeMembership,
      activeRoles,
      setActiveFestival,
      signIn,
      signUp,
      signOut,
      refreshMemberships,
      updateAccount,
    }),
    [
      activeMembership,
      activeRoles,
      loading,
      memberships,
      session,
      refreshMemberships,
      signIn,
      signUp,
      updateAccount,
    ],
  );
  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
}
