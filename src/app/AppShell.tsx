import { useEffect, useState, type ReactNode } from "react";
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
import { useProfile } from "./AuthGate";

function isTypingTarget(target: EventTarget | null) {
  const el = target as HTMLElement | null;
  if (!el) return false;
  const tag = el.tagName?.toLowerCase();
  if (tag === "input" || tag === "textarea" || tag === "select") return true;
  if (el.isContentEditable) return true;
  return false;
}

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
  const [collapsed, setCollapsed] = useState(
    () => window.matchMedia?.("(max-width: 900px)").matches ?? false,
  );
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  useEffect(() => {
    const media = window.matchMedia?.("(max-width: 900px)");
    const resize = () => setCollapsed(media?.matches ?? false);
    media?.addEventListener("change", resize);
    return () => media?.removeEventListener("change", resize);
  }, []);
  useEffect(() => {
    const keydown = (event: KeyboardEvent) => {
      const typing = isTypingTarget(event.target);
      if (
        event.ctrlKey &&
        !event.altKey &&
        !event.metaKey &&
        !event.shiftKey &&
        !event.repeat &&
        event.key.toLowerCase() === "k" &&
        !document.querySelector("dialog[open]")
      ) {
        event.preventDefault();
        setPaletteOpen(true);
        return;
      }
      if (
        event.key === "F1" &&
        !event.ctrlKey &&
        !event.altKey &&
        !event.metaKey
      ) {
        event.preventDefault();
        setShortcutsOpen((v) => !v);
        return;
      }
      if (typing || event.ctrlKey || event.metaKey || event.repeat) return;
      if (event.altKey && !event.shiftKey) {
        const key = event.key.toLowerCase();
        if (key === "n" && onNewTransaction) {
          event.preventDefault();
          onNewTransaction();
          return;
        }
        const digitMap: Record<string, string> = {
          "1": "home",
          "2": "transactions",
          "3": "accounts",
          "4": "cards",
          "5": "categories",
          "6": "budgets",
          "7": "recurrences",
          "8": "goals",
          "9": "reports",
          "0": "settings",
        };
        const target = digitMap[key] as Page | undefined;
        if (target && items.some((i) => i.id === target)) {
          event.preventDefault();
          navigate(target);
        }
      }
    };
    window.addEventListener("keydown", keydown);
    return () => window.removeEventListener("keydown", keydown);
  }, [onNewTransaction, kind]);
  const navigate = (target: Page) => {
    setPaletteOpen(false);
    if (window.matchMedia?.("(max-width: 700px)").matches) setCollapsed(true);
    onNavigate(target);
  };
  return (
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
            aria-keyshortcuts="Control+k"
            onClick={() => {
              if (!document.querySelector("dialog[open]")) setPaletteOpen(true);
            }}
          >
            <Icon name="search" />
            Ir para… <kbd>Ctrl+K</kbd>
          </Button>
          <Button
            variant="quiet"
            aria-keyshortcuts="F1"
            title="Atalhos de teclado (F1)"
            onClick={() => setShortcutsOpen((v) => !v)}
          >
            <Icon name="about" />
            Atalhos <kbd>F1</kbd>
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
      {shortcutsOpen && (
        <KeyboardShortcuts onClose={() => setShortcutsOpen(false)} />
      )}
    </div>
  );
}
