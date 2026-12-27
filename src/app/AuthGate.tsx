import {
  createContext,
  useContext,
  useEffect,
  useState,
  type FormEvent,
  type ReactNode,
} from "react";
import { Brand } from "../components/Brand";
import {
  authLogin,
  authLogout,
  authSetup,
  authStatus,
  listProfiles,
  setActiveProfile,
  type AuthStatus,
  type Profile,
} from "../services/auth";

type ProfileCtx = {
  active: Profile | null;
  profiles: Profile[];
  refresh: () => Promise<void>;
  logout: () => Promise<void>;
  activate: (id: number) => Promise<void>;
};
const ProfileContext = createContext<ProfileCtx>({
  active: null,
  profiles: [],
  refresh: async () => {},
  logout: async () => {},
  activate: async () => {},
});
export function useProfile() {
  return useContext(ProfileContext);
}

export function AuthGate({ children }: { children: ReactNode }) {
  const [status, setStatus] = useState<AuthStatus | null>(null);
  const [profiles, setProfiles] = useState<Profile[]>([]);
  const [password, setPassword] = useState("");
  const [confirm, setConfirm] = useState("");
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState("");

  async function refresh(next?: AuthStatus) {
    const s = next ?? (await authStatus());
    setStatus(s);
    if (s.authenticated) setProfiles(await listProfiles());
    else setProfiles([]);
  }

  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const s = await authStatus();
        if (!active) return;
        setStatus(s);
        if (s.authenticated) setProfiles(await listProfiles());
      } catch (e) {
        if (active) setError(e instanceof Error ? e.message : String(e));
      } finally {
        if (active) setBusy(false);
      }
    })();
    return () => {
      active = false;
    };
  }, []);

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (busy || !status) return;
    setBusy(true);
    setError("");
    try {
      if (!status.hasPassword) {
        if (password !== confirm)
          throw new Error("A confirmação da senha não confere.");
        await refresh(await authSetup(password));
      } else {
        await refresh(await authLogin(password));
      }
      setPassword("");
      setConfirm("");
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }

  async function activate(id: number) {
    setBusy(true);
    setError("");
    try {
      await setActiveProfile(id);
      await refresh();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }

  async function logout() {
    setBusy(true);
    setError("");
    try {
      await refresh(await authLogout());
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }

  if (busy && !status) {
    return (
      <main className="storage-gate">
        <section className="card storage-gate-card" aria-busy="true">
          <header className="storage-gate-head">
            <Brand />
          </header>
          <h1>Verificando acesso</h1>
          <p className="storage-gate-intro">
            Preparando o acesso local seguro.
          </p>
        </section>
      </main>
    );
  }

  if (status && !status.authenticated) {
    const setup = !status.hasPassword;
    return (
      <main className="storage-gate">
        <section className="card storage-gate-card">
          <header className="storage-gate-head">
            <Brand />
            <span className="storage-gate-badge">Privacidade local</span>
          </header>
          <h1>{setup ? "Defina uma senha" : "Entrar no Money26"}</h1>
          <p className="storage-gate-intro">
            {setup
              ? "Crie uma senha local para proteger seus dados neste computador. A senha fica salva apenas como hash no banco local."
              : "Digite sua senha local para acessar seus dados."}
          </p>
          {error && (
            <p className="form-error" role="alert">
              {error}
            </p>
          )}
          <form className="storage-gate-actions" onSubmit={submit}>
            <label htmlFor="auth-password">Senha</label>
            <input
              id="auth-password"
              type="password"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              autoFocus
              autoComplete={setup ? "new-password" : "current-password"}
              minLength={4}
              required
            />
            {setup && (
              <>
                <label htmlFor="auth-confirm">Confirmar senha</label>
                <input
                  id="auth-confirm"
                  type="password"
                  value={confirm}
                  onChange={(e) => setConfirm(e.target.value)}
                  autoComplete="new-password"
                  minLength={4}
                  required
                />
              </>
            )}
            <button className="action primary" type="submit" disabled={busy}>
              {busy ? "Aguarde..." : setup ? "Criar senha e entrar" : "Entrar"}
            </button>
          </form>
        </section>
      </main>
    );
  }

  const active = profiles.find((p) => p.active) ?? null;
  return (
    <ProfileContext.Provider
      value={{ active, profiles, refresh: () => refresh(), logout, activate }}
    >
      <div key={active?.id ?? "no-profile"} style={{ display: "contents" }}>
        {children}
      </div>
    </ProfileContext.Provider>
  );
}
