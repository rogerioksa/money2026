import { useSyncExternalStore } from "react";
import { getNavigationItems, type Page } from "./navigation";

export type ShortcutAction = {
  id: string;
  label: string;
  description?: string;
  group: "Geral" | "Navegação";
  defaultKeys: string;
  /** Página de navegação associada (quando o atalho leva a uma página). */
  page?: Page;
};

export const STORAGE_KEY = "money26.shortcuts.v1";

const MODIFIERS = ["Ctrl", "Alt", "Shift", "Meta"] as const;
type Modifier = (typeof MODIFIERS)[number];

const KEY_ALIASES: Record<string, string> = {
  Escape: "Esc",
  Esc: "Esc",
  " ": "Space",
  Spacebar: "Space",
  Space: "Space",
  ArrowUp: "Up",
  ArrowDown: "Down",
  ArrowLeft: "Left",
  ArrowRight: "Right",
  Up: "Up",
  Down: "Down",
  Left: "Left",
  Right: "Right",
  Enter: "Enter",
  Tab: "Tab",
  Backspace: "Backspace",
  Delete: "Delete",
  Del: "Delete",
  Insert: "Insert",
  Home: "Home",
  End: "End",
  PageUp: "PageUp",
  PageDown: "PageDown",
};

const globalActions: ShortcutAction[] = [
  {
    id: "command-palette",
    label: "Abrir busca e navegação",
    group: "Geral",
    defaultKeys: "Ctrl+K",
  },
  {
    id: "new",
    label: "Novo na tela atual",
    description:
      "Nova transação, conta, categoria, cartão, orçamento, meta ou recorrência conforme a tela.",
    group: "Geral",
    defaultKeys: "Ctrl+N",
  },
  {
    id: "save",
    label: "Salvar formulário ou tela atual",
    description:
      "Confirma o formulário aberto ou salva as preferências da tela atual.",
    group: "Geral",
    defaultKeys: "Ctrl+S",
  },
  {
    id: "shortcut-help",
    label: "Mostrar ou ocultar atalhos de teclado",
    group: "Geral",
    defaultKeys: "F1",
  },
];

const navigationActions: ShortcutAction[] = getNavigationItems("business").map(
  (item) => ({
    id: `nav:${item.id}`,
    label: `Ir para ${item.label}`,
    description: item.title,
    group: "Navegação",
    defaultKeys: item.shortcut ?? "",
    page: item.id,
  }),
);

export const SHORTCUT_ACTIONS: ShortcutAction[] = [
  ...globalActions,
  ...navigationActions,
];

export type ShortcutBindings = Record<string, string>;

export const DEFAULT_BINDINGS: ShortcutBindings = Object.fromEntries(
  SHORTCUT_ACTIONS.map((action) => [
    action.id,
    normalizeBinding(action.defaultKeys) ?? "",
  ]),
);

/** Atalhos fixos do sistema (não editáveis) exibidos na lista de ajuda. */
export const FIXED_SHORTCUTS: Array<{ keys: string; description: string }> = [
  { keys: "Esc", description: "Fechar diálogo/painel" },
  { keys: "Tab / Shift+Tab", description: "Mover foco entre campos e botões" },
  { keys: "Enter", description: "Ativar botão / confirmar formulário" },
  { keys: "Setas ↑ ↓", description: "Navegar na lista de comandos" },
];

function canonicalKey(raw: string): string | null {
  if (!raw) return null;
  if (KEY_ALIASES[raw]) return KEY_ALIASES[raw];
  if (/^F([1-9]|1[0-2])$/.test(raw)) return raw;
  if (raw.length === 1) return raw.toUpperCase();
  return null;
}

function isModifier(key: string): key is Modifier {
  return (MODIFIERS as readonly string[]).includes(key);
}

/** Normaliza uma combinação para o formato canônico exibido (ex.: Ctrl+Shift+N). */
export function normalizeBinding(
  value: string | null | undefined,
): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  if (!trimmed) return "";
  const parts = trimmed.split("+").map((part) => part.trim());
  if (parts.length === 0) return null;
  const rawKey = parts.pop();
  if (!rawKey) return null;
  const key = canonicalKey(rawKey);
  if (!key) return null;
  if (isModifier(key)) return null;
  const modifiers: Modifier[] = [];
  for (const part of parts) {
    const modifier = MODIFIERS.find(
      (candidate) => candidate.toLowerCase() === part.toLowerCase(),
    );
    if (!modifier || modifiers.includes(modifier)) return null;
    modifiers.push(modifier);
  }
  return [...modifiers, key].join("+");
}

function keyFromEvent(event: KeyboardEvent): string | null {
  if (isModifier(event.key)) return null;
  if (event.key === "Unidentified") return null;
  return canonicalKey(event.key);
}

/** Converte um KeyboardEvent em combinação canônica, ou null para modificadores isolados. */
export function eventToBinding(event: KeyboardEvent): string | null {
  const key = keyFromEvent(event);
  if (!key) return null;
  const modifiers: Modifier[] = [];
  if (event.ctrlKey) modifiers.push("Ctrl");
  if (event.altKey) modifiers.push("Alt");
  if (event.shiftKey) modifiers.push("Shift");
  if (event.metaKey) modifiers.push("Meta");
  return [...modifiers, key].join("+");
}

export function matchesBinding(
  event: KeyboardEvent,
  binding: string | null | undefined,
): boolean {
  const normalized = normalizeBinding(binding);
  if (!normalized) return false;
  const parts = normalized.split("+");
  const key = parts.pop();
  if (!key) return false;
  const modifiers = new Set(parts);
  if (modifiers.has("Ctrl") !== event.ctrlKey) return false;
  if (modifiers.has("Alt") !== event.altKey) return false;
  if (modifiers.has("Shift") !== event.shiftKey) return false;
  if (modifiers.has("Meta") !== event.metaKey) return false;
  return keyFromEvent(event) === key;
}

/** Converte a combinação para o formato de `aria-keyshortcuts`. */
export function bindingToAria(
  binding: string | null | undefined,
): string | undefined {
  const normalized = normalizeBinding(binding);
  if (!normalized) return undefined;
  const parts = normalized.split("+");
  const key = parts.pop()!;
  const map: Record<string, string> = {
    Ctrl: "Control",
    Esc: "Escape",
    Up: "ArrowUp",
    Down: "ArrowDown",
    Left: "ArrowLeft",
    Right: "ArrowRight",
  };
  return [...parts.map((part) => map[part] ?? part), key.toLowerCase()].join(
    "+",
  );
}

function readStorage(): ShortcutBindings {
  const next = { ...DEFAULT_BINDINGS };
  try {
    if (typeof localStorage === "undefined") return next;
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return next;
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return next;
    for (const action of SHORTCUT_ACTIONS) {
      const value = (parsed as Record<string, unknown>)[action.id];
      if (typeof value !== "string") continue;
      const normalized = normalizeBinding(value);
      if (normalized !== null) next[action.id] = normalized;
    }
  } catch {
    // Armazenamento indisponível ou JSON inválido: usa os padrões.
  }
  return next;
}

let bindings: ShortcutBindings = readStorage();
const listeners = new Set<() => void>();

function persist(next: ShortcutBindings) {
  try {
    if (typeof localStorage !== "undefined")
      localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
  } catch {
    // Sem armazenamento local: mantém em memória durante a sessão.
  }
}

function emit() {
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function getSnapshot() {
  return bindings;
}

export function getShortcutBinding(actionId: string): string {
  return bindings[actionId] ?? DEFAULT_BINDINGS[actionId] ?? "";
}

/** Retorna mensagem de conflito se a combinação já estiver em uso por outra ação. */
export function findShortcutConflict(
  actionId: string,
  keys: string,
  current: ShortcutBindings = bindings,
): string | null {
  const normalized = normalizeBinding(keys);
  if (normalized === null) return "Combinação de teclas inválida.";
  if (!normalized) return null;
  const other = SHORTCUT_ACTIONS.find(
    (action) =>
      action.id !== actionId &&
      (normalizeBinding(current[action.id]) ?? "") === normalized,
  );
  return other ? `Já usado por “${other.label}”.` : null;
}

/**
 * Salva um atalho. Retorna null em sucesso ou a mensagem de erro (ex.: conflito).
 */
export function setShortcutBinding(
  actionId: string,
  keys: string,
): string | null {
  if (!SHORTCUT_ACTIONS.some((action) => action.id === actionId))
    return "Atalho desconhecido.";
  const normalized = normalizeBinding(keys);
  if (normalized === null) return "Combinação de teclas inválida.";
  if (normalized) {
    const conflict = findShortcutConflict(actionId, normalized);
    if (conflict) return conflict;
  }
  if ((bindings[actionId] ?? "") === normalized) return null;
  bindings = { ...bindings, [actionId]: normalized };
  persist(bindings);
  emit();
  return null;
}

export function resetShortcuts() {
  bindings = { ...DEFAULT_BINDINGS };
  persist(bindings);
  emit();
}

export function useShortcutBindings(): ShortcutBindings {
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}
