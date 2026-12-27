import { Editor } from "../components/Editor";
import {
  FIXED_SHORTCUTS,
  SHORTCUT_ACTIONS,
  useShortcutBindings,
} from "./shortcuts";

export function KeyboardShortcuts({
  onClose,
  onCustomize,
}: {
  onClose: () => void;
  onCustomize?: () => void;
}) {
  const bindings = useShortcutBindings();
  const editable = SHORTCUT_ACTIONS.filter(
    (action) => (bindings[action.id] ?? "") !== "",
  ).map((action) => ({
    keys: bindings[action.id],
    description: action.description
      ? `${action.label} — ${action.description}`
      : action.label,
  }));
  const rows = [...editable, ...FIXED_SHORTCUTS];
  return (
    <Editor
      title="Atalhos de teclado"
      busy={false}
      error=""
      onClose={onClose}
      dismissOnBackdrop
    >
      <p className="field-help">
        Use estes atalhos para navegar e cadastrar sem mouse. Atalhos globais
        não funcionam enquanto um campo de texto está recebendo digitação, com
        exceção de Ctrl+N, Ctrl+K e F1.
      </p>
      {onCustomize && (
        <div className="shortcut-actions-bar">
          <button
            className="action primary"
            type="button"
            onClick={onCustomize}
          >
            Personalizar atalhos
          </button>
        </div>
      )}
      <div className="shortcuts-list" role="list" aria-label="Lista de atalhos">
        {rows.map((row) => (
          <div
            className="shortcuts-row"
            role="listitem"
            key={`${row.keys}-${row.description}`}
          >
            <kbd>{row.keys}</kbd>
            <span>{row.description}</span>
          </div>
        ))}
      </div>
    </Editor>
  );
}
