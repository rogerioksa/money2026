import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Brand } from "../components/Brand";
import { Button, IconButton } from "../components/Button";
import { Icon } from "../components/Icon";
import { CommandPalette } from "./CommandPalette";
import { ThemeControl } from "./ThemeControl";
import {
  getNavigationGroups,
  getNavigationItems,
  type Page,
} from "./navigation";
import type { SearchRecord } from "../services/search";
import { KeyboardShortcuts } from "./KeyboardShortcuts";
import { ShortcutCustomizer } from "./ShortcutCustomizer";
import { NewActionContext, type NewActionRegistry } from "./ShortcutsContext";
import {
  bindingToAria,
  matchesBinding,
  SHORTCUT_ACTIONS,
  useShortcutBindings,
} from "./shortcuts";
import { useProfile } from "./AuthGate";

function isTypingTarget(target: EventTarget | null) {
  const el = target as HTMLElement | null;
  if (!el) return false;
  const tag = el.tagName?.toLowerCase();
  if (tag === "input" || tag === "textarea" || tag === "select") return true;
  if (el.isContentEditable) return true;
  return false;
}

/** Salva o formulário ativo (diálogo aberto ou formulário da tela atual). */
function submitActiveForm() {
  const dialog = document.querySelector<HTMLDialogElement>("dialog[open]");
  const scope: ParentNode =
    dialog ?? document.querySelector<HTMLElement>("main#content") ?? document;
  const forms = Array.from(scope.querySelectorAll<HTMLFormElement>("form"));
  if (forms.length === 0) return false;
  const target =
    forms.find((form) => form.contains(document.activeElement)) ?? forms[0];
  if (typeof target.requestSubmit === "function") target.requestSubmit();
  else
    target.dispatchEvent(
      new Event("submit", { bubbles: true, cancelable: true }),
    );
  return true;
}

/** Telas que possuem ação própria de "novo item" (registrada pela página). */
const PAGES_WITH_OWN_NEW = new Set<Page>([
  "transactions",
  "accounts",
  "categories",
  "cards",
  "budgets",
  "recurrences",
  "goals",
]);

export function AppShell({
  page,
  onNavigate,
  children,
  onOpenRecord,
  onNewTransaction,
}: {
  page: Page;
  onNavigate: (page: Page) => void;
  children: ReactNode;
  onOpenRecord?: (record: SearchRecord) => void;
  onNewTransaction?: () => void;
}) {
  const profile = useProfile();
  const kind = profile.active?.kind;
  const groups = getNavigationGroups(kind);
  const items = getNavigationItems(kind);
  const bindings = useShortcutBindings();
  const [collapsed, setCollapsed] = useState(
    () => window.matchMedia?.("(max-width: 900px)").matches ?? false,
  );
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [shortcutsView, setShortcutsView] = useState<
    "closed" | "list" | "customize"
  >("closed");
  const newHandlers = useRef(new Map<symbol, () => void>());
  const newRegistry = useMemo<NewActionRegistry>(
    () => ({
      register: (handler) => {
        const id = Symbol("new-action");
        newHandlers.current.set(id, handler);
        return () => {
          newHandlers.current.delete(id);
        };
      },
    }),
    [],
  );
  useEffect(() => {
    const media = window.matchMedia?.("(max-width: 900px)");
    const resize = () => setCollapsed(media?.matches ?? false);
    media?.addEventListener("change", resize);
    return () => media?.removeEventListener("change", resize);
  }, []);
  const navigate = (target: Page) => {
    setPaletteOpen(false);
    if (window.matchMedia?.("(max-width: 700px)").matches) setCollapsed(true);
    onNavigate(target);
  };
  useEffect(() => {
    const invokeNew = () => {
      const handlers = [...newHandlers.current.values()];
      if (handlers.length === 0) return false;
      handlers[handlers.length - 1]();
      return true;
    };
    const keydown = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;
      const typing = isTypingTarget(event.target);
      const dialogOpen = Boolean(document.querySelector("dialog[open]"));
      if (!event.repeat) {
        if (!dialogOpen && matchesBinding(event, bindings["command-palette"])) {
          event.preventDefault();
          setPaletteOpen(true);
          return;
        }
        if (matchesBinding(event, bindings["save"])) {
          event.preventDefault();
          submitActiveForm();
          return;
        }
        if (matchesBinding(event, bindings["shortcut-help"])) {
          event.preventDefault();
          setShortcutsView((view) => (view === "closed" ? "list" : "closed"));
          return;
        }
        if (matchesBinding(event, bindings["new"])) {
          if (!dialogOpen) {
            event.preventDefault();
            if (page !== "transactions" && invokeNew()) return;
            if (page === "transactions" || !PAGES_WITH_OWN_NEW.has(page)) {
              onNewTransaction?.();
            }
          }
          return;
        }
      }
      if (typing || event.repeat) return;
      for (const action of SHORTCUT_ACTIONS) {
        if (!action.page) continue;
        if (!items.some((item) => item.id === action.page)) continue;
        if (matchesBinding(event, bindings[action.id])) {
          event.preventDefault();
          navigate(action.page);
          return;
        }
      }
    };
    window.addEventListener("keydown", keydown);
    return () => window.removeEventListener("keydown", keydown);
  }, [bindings, kind, onNewTransaction, page]);
  const paletteKeys = bindings["command-palette"] ?? "";
  const helpKeys = bindings["shortcut-help"] ?? "";
  return (
    <NewActionContext.Provider value={newRegistry}>
      <div className="app-shell" data-collapsed={collapsed}>
        <a className="skip-link" href="#content">
          Ir para o conteúdo
        </a>
        <aside className="sidebar" aria-label="Barra lateral">
          <div className="sidebar-brand" aria-label="Money26">
            <Brand />
            <small className="brand-slogan">Seu bolso agradece.</small>
          </div>
          <nav
            id="sidebar-navigation"
            className="sidebar-navigation"
            aria-label="Navegação principal"
          >
            {groups.map((group) => (
              <section
                className="navigation-group"
                key={group.label}
                aria-label={group.label}
              >
                <h2 className="navigation-group-title">{group.label}</h2>
                {group.items.map((item) => (
                  <Button
                    variant="quiet"
                    className="navigation-item"
                    key={item.id}
                    aria-label={item.label}
                    title={collapsed ? item.label : undefined}
                    aria-current={page === item.id ? "page" : undefined}
                    onClick={() => navigate(item.id)}
                  >
                    <Icon name={item.id} />
                    <span className="navigation-label">{item.label}</span>
                  </Button>
                ))}
              </section>
            ))}
          </nav>
          <div className="sidebar-bottom">
            <IconButton
              variant="quiet"
              label={collapsed ? "Expandir navegação" : "Recolher navegação"}
              aria-expanded={!collapsed}
              aria-controls="sidebar-navigation"
              onClick={() => setCollapsed((value) => !value)}
            >
              <Icon name="menu" />
            </IconButton>
            <span className="sidebar-caption">Seu bolso agradece.</span>
          </div>
        </aside>
        <div className="workspace">
          <header className="workspace-toolbar">
            <Button
              variant="quiet"
              aria-keyshortcuts={bindingToAria(paletteKeys)}
              onClick={() => {
                if (!document.querySelector("dialog[open]"))
                  setPaletteOpen(true);
              }}
            >
              <Icon name="search" />
              Ir para… <kbd>{paletteKeys || "—"}</kbd>
            </Button>
            <Button
              variant="quiet"
              aria-keyshortcuts={bindingToAria(helpKeys)}
              title="Atalhos de teclado (F1)"
              onClick={() =>
                setShortcutsView((view) =>
                  view === "closed" ? "list" : "closed",
                )
              }
            >
              <Icon name="about" />
              Atalhos <kbd>{helpKeys || "—"}</kbd>
            </Button>
            <div className="toolbar-spacer" />
            <label
              className="profile-switcher"
              title="Trocar perfil (contexto de dados)"
            >
              <span className="profile-switcher-label">Perfil</span>
              <select
                aria-label="Perfil ativo"
                value={profile.active?.id ?? ""}
                onChange={(e) => void profile.activate(Number(e.target.value))}
                disabled={profile.profiles.length === 0}
              >
                {profile.profiles.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name} ({p.kind === "business" ? "Empresa" : "Pessoal"})
                  </option>
                ))}
              </select>
            </label>
            <ThemeControl />
          </header>
          {children}
        </div>
        {paletteOpen && (
          <CommandPalette
            onOpen={
              onOpenRecord
                ? (record) => {
                    setPaletteOpen(false);
                    onOpenRecord(record);
                  }
                : undefined
            }
            onNavigate={navigate}
            onClose={() => setPaletteOpen(false)}
          />
        )}
        {shortcutsView === "list" && (
          <KeyboardShortcuts
            onClose={() => setShortcutsView("closed")}
            onCustomize={() => setShortcutsView("customize")}
          />
        )}
        {shortcutsView === "customize" && (
          <ShortcutCustomizer onClose={() => setShortcutsView("closed")} />
        )}
      </div>
    </NewActionContext.Provider>
  );
}
