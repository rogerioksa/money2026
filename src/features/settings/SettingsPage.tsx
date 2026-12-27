import { useEffect, useRef, useState, type FormEvent } from "react";
import {
  checkForUpdate,
  installUpdate,
  type UpdateState,
} from "../../services/updater";
import { useSettings } from "../../app/SettingsContext";
import { useProfile } from "../../app/AuthGate";
import { authChangePassword, createProfile } from "../../services/auth";
import { resetShortcuts } from "../../app/shortcuts";
import { ShortcutCustomizer } from "../../app/ShortcutCustomizer";
import type { Settings } from "../../domain/settings";
export function SettingsPage() {
  const { settings, save } = useSettings();
  const profile = useProfile();
  const [draft, setDraft] = useState(settings),
    [busy, setBusy] = useState(false),
    [error, setError] = useState(""),
    [notice, setNotice] = useState(""),
    [confirmed, setConfirmed] = useState(false);
  const [profileName, setProfileName] = useState("");
  const [profileKind, setProfileKind] = useState<"personal" | "business">(
    "business",
  );
  const [currentPassword, setCurrentPassword] = useState("");
  const [nextPassword, setNextPassword] = useState("");
  const [update, setUpdate] = useState<UpdateState>({ status: "idle" });
  const [customizingShortcuts, setCustomizingShortcuts] = useState(false);
  const pending = useRef(false);
  useEffect(() => {
    // A troca global de tema não descarta as outras preferências em edição.
    setDraft((current) => ({ ...current, theme: settings.theme }));
  }, [settings.theme]);

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (pending.current) return;
    pending.current = true;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await save(draft, confirmed);
      setConfirmed(false);
      setNotice("Configurações salvas.");
    } catch (e) {
      setError(String(e instanceof Error ? e.message : e));
    } finally {
      pending.current = false;
      setBusy(false);
    }
  }

  async function handleCreateProfile(e: FormEvent) {
    e.preventDefault();
    if (busy || !profileName.trim()) return;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await createProfile({ name: profileName.trim(), kind: profileKind });
      setProfileName("");
      await profile.refresh();
      setNotice("Perfil criado.");
    } catch (e) {
      setError(String(e instanceof Error ? e.message : e));
    } finally {
      setBusy(false);
    }
  }

  async function handleChangePassword(e: FormEvent) {
    e.preventDefault();
    if (busy) return;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await authChangePassword(currentPassword, nextPassword);
      setCurrentPassword("");
      setNextPassword("");
      setNotice("Senha alterada.");
    } catch (e) {
      setError(String(e instanceof Error ? e.message : e));
    } finally {
      setBusy(false);
    }
  }

  async function handleCheckUpdate() {
    setUpdate({ status: "checking" });
    setError("");
    setNotice("");
    const result = await checkForUpdate();
    setUpdate(result);
    if (result.status === "up-to-date")
      setNotice("Você já está na versão mais recente.");
  }

  async function handleInstallUpdate() {
    setError("");
    setNotice("");
    const version = update.status === "available" ? update.version : "";
    setUpdate({ status: "installing", version });
    const result = await installUpdate();
    if (result.status !== "installing") setUpdate(result);
  }

  return (
    <section aria-label="Configurações da aplicação">
      <p className="intro">
        Preferências salvas neste computador e aplicadas a todas as telas.
      </p>
      <form className="settings-form" onSubmit={submit}>
        {error && (
          <p className="form-error" role="alert">
            {error}
          </p>
        )}
        {notice && <p role="status">{notice}</p>}
        <fieldset disabled={busy} className="settings-groups">
          <fieldset>
            <legend>Moeda e região</legend>
            <label htmlFor="setting-currency">Moeda</label>
            <select
              id="setting-currency"
              value={draft.currency}
              onChange={(e) => {
                setDraft({
                  ...draft,
                  currency: e.target.value as Settings["currency"],
                });
                setConfirmed(false);
              }}
            >
              <option value="BRL">Real brasileiro (BRL)</option>
              <option value="USD">Dólar americano (USD)</option>
              <option value="EUR">Euro (EUR)</option>
              <option value="GBP">Libra esterlina (GBP)</option>
            </select>
            <p className="field-help">
              Uma única moeda para todos os valores, com duas casas decimais.
              Alterar a moeda não converte saldos, transações ou orçamentos.
            </p>
            {draft.currency !== settings.currency && (
              <label className="currency-confirm">
                <input
                  type="checkbox"
                  required
                  checked={confirmed}
                  onChange={(e) => setConfirmed(e.target.checked)}
                />
                Confirmo que os valores existentes serão interpretados na nova
                moeda, sem conversão.
              </label>
            )}
            <label htmlFor="setting-locale">Formato regional</label>
            <select
              id="setting-locale"
              value={draft.locale}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  locale: e.target.value as Settings["locale"],
                })
              }
            >
              <option value="pt-BR">Português (Brasil) — 1.234,56</option>
              <option value="en-US">Inglês (Estados Unidos) — 1,234.56</option>
              <option value="de-DE">Alemão (Alemanha) — 1.234,56</option>
            </select>
            <p className="field-help">
              Altera números e nomes dos meses. A interface permanece em
              português.
            </p>
            <label htmlFor="setting-date">Formato de data</label>
            <select
              id="setting-date"
              value={draft.dateFormat}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  dateFormat: e.target.value as Settings["dateFormat"],
                })
              }
            >
              <option>dd/MM/yyyy</option>
              <option>MM/dd/yyyy</option>
              <option>yyyy-MM-dd</option>
            </select>
            <p className="field-help">
              Nos campos de calendário, o formato visual segue o sistema
              operacional.
            </p>
          </fieldset>
          <div className="settings-secondary">
            <fieldset>
              <legend>Período financeiro</legend>
              <label htmlFor="setting-start">Início do mês financeiro</label>
              <input
                id="setting-start"
                type="number"
                required
                min={1}
                max={28}
                step={1}
                value={draft.financialMonthStart}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    financialMonthStart: Number(e.target.value),
                  })
                }
              />
              <p className="field-help">
                O período começa nesse dia do mês selecionado e termina antes do
                mesmo dia do mês seguinte. Alterar recalcula Dashboard e
                utilização dos orçamentos; não altera datas ou valores.
              </p>
            </fieldset>
            <fieldset>
              <legend>Aparência</legend>
              <label htmlFor="setting-theme">Tema</label>
              <select
                id="setting-theme"
                value={draft.theme}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    theme: e.target.value as Settings["theme"],
                  })
                }
              >
                <option value="light">Claro</option>
                <option value="dark">Escuro</option>
                <option value="system">Sistema</option>
              </select>
            </fieldset>
          </div>
          <button className="action primary" type="submit">
            {busy ? "Salvando…" : "Salvar configurações"}
          </button>
        </fieldset>
      </form>

      <div className="settings-groups" style={{ marginTop: 24 }}>
        <fieldset>
          <legend>Perfil ativo</legend>
          <p className="field-help">
            Os perfis separam os contextos de uso (Pessoal/Empresa). O perfil
            ativo define o contexto atual.
          </p>
          <div className="storage-gate-actions">
            {profile.profiles.map((p) => (
              <button
                key={p.id}
                type="button"
                className={"action" + (p.active ? " primary" : "")}
                disabled={busy || p.active}
                onClick={() => void profile.activate(p.id)}
              >
                {p.active ? "Ativo: " : "Ativar "}
                {p.name} ({p.kind === "business" ? "Empresa" : "Pessoal"})
              </button>
            ))}
          </div>
          <form className="storage-gate-actions" onSubmit={handleCreateProfile}>
            <label htmlFor="profile-name">Novo perfil</label>
            <input
              id="profile-name"
              value={profileName}
              onChange={(e) => setProfileName(e.target.value)}
              placeholder="Ex.: Empresa"
            />
            <label htmlFor="profile-kind">Tipo</label>
            <select
              id="profile-kind"
              value={profileKind}
              onChange={(e) =>
                setProfileKind(e.target.value as "personal" | "business")
              }
            >
              <option value="personal">Pessoal</option>
              <option value="business">Empresa</option>
            </select>
            <button
              className="action"
              type="submit"
              disabled={busy || !profileName.trim()}
            >
              Criar perfil
            </button>
          </form>
        </fieldset>

        <fieldset>
          <legend>Segurança local</legend>
          <form
            className="storage-gate-actions"
            onSubmit={handleChangePassword}
          >
            <label htmlFor="current-password">Senha atual</label>
            <input
              id="current-password"
              type="password"
              value={currentPassword}
              onChange={(e) => setCurrentPassword(e.target.value)}
            />
            <label htmlFor="next-password">Nova senha</label>
            <input
              id="next-password"
              type="password"
              value={nextPassword}
              onChange={(e) => setNextPassword(e.target.value)}
              minLength={4}
            />
            <button
              className="action"
              type="submit"
              disabled={busy || !currentPassword || !nextPassword}
            >
              Alterar senha
            </button>
          </form>
          <div className="storage-gate-actions">
            <button
              className="action"
              type="button"
              onClick={() => void profile.logout()}
              disabled={busy}
            >
              Bloquear / sair
            </button>
          </div>
        </fieldset>

        <fieldset>
          <legend>Atalhos de teclado</legend>
          <p className="field-help">
            Personalize os atalhos globais e de navegação. Os padrões usam
            Ctrl+N para novo item da tela (nova transação, conta, categoria
            etc.), Ctrl+S para salvar o formulário aberto ou as preferências,
            Ctrl+K para busca e navegação e F1 para a lista de atalhos.
          </p>
          <div className="storage-gate-actions">
            <button
              className="action primary"
              type="button"
              onClick={() => setCustomizingShortcuts(true)}
              disabled={busy}
            >
              Personalizar atalhos
            </button>
            <button
              className="action"
              type="button"
              onClick={() => {
                resetShortcuts();
                setError("");
                setNotice("Atalhos padrão restaurados.");
              }}
              disabled={busy}
            >
              Restaurar atalhos padrão
            </button>
          </div>
        </fieldset>

        <fieldset>
          <legend>Atualizações</legend>
          <p className="field-help">
            Verifica no GitHub se existe uma versão mais recente do Money26.
          </p>
          <div className="storage-gate-actions">
            <button
              className="action"
              type="button"
              onClick={() => void handleCheckUpdate()}
              disabled={
                update.status === "checking" || update.status === "installing"
              }
            >
              {update.status === "checking"
                ? "Verificando..."
                : "Verificar atualização"}
            </button>
            {update.status === "available" && (
              <button
                className="action primary"
                type="button"
                onClick={() => void handleInstallUpdate()}
              >
                Baixar e instalar v{update.version}
              </button>
            )}
          </div>
          {update.status === "available" && (
            <p role="status">
              Nova versão disponível: <strong>v{update.version}</strong>.{" "}
              {update.body ? update.body : ""}
            </p>
          )}
          {update.status === "installing" && (
            <p role="status">
              Baixando e instalando atualização... O app será reiniciado.
            </p>
          )}
          {update.status === "error" && (
            <p className="form-error" role="alert">
              Não foi possível verificar atualização: {update.message}
            </p>
          )}
        </fieldset>
      </div>
      {customizingShortcuts && (
        <ShortcutCustomizer onClose={() => setCustomizingShortcuts(false)} />
      )}
    </section>
  );
}
