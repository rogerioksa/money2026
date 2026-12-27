import { useEffect, useMemo, useState } from "react";
import { Editor } from "../components/Editor";
import {
  eventToBinding,
  resetShortcuts,
  setShortcutBinding,
  SHORTCUT_ACTIONS,
  useShortcutBindings,
  type ShortcutAction,
} from "./shortcuts";

const GROUPS: Array<ShortcutAction["group"]> = ["Geral", "Navegação"];

export function ShortcutCustomizer({ onClose }: { onClose: () => void }) {
  const bindings = useShortcutBindings();
  const [capturing, setCapturing] = useState<string | null>(null);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const capturingAction = useMemo(
    () => SHORTCUT_ACTIONS.find((action) => action.id === capturing) ?? null,
    [capturing],
  );

  useEffect(() => {
    if (!capturing) return;
    const handler = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.key === "Escape") {
        setCapturing(null);
        setError("");
        setNotice("Alteração cancelada.");
        return;
      }
      if (["Control", "Alt", "Shift", "Meta"].includes(event.key)) return;
      const combination = eventToBinding(event);
      if (!combination) return;
      const failure = setShortcutBinding(capturing, combination);
      if (failure) {
        setError(failure);
        return;
      }
      const action = SHORTCUT_ACTIONS.find((item) => item.id === capturing);
      setError("");
      setNotice(
        `Atalho de “${action?.label ?? capturing}” definido como ${combination}.`,
      );
      setCapturing(null);
    };
    window.addEventListener("keydown", handler, true);
    return () => window.removeEventListener("keydown", handler, true);
  }, [capturing]);

  function disable(action: ShortcutAction) {
    const failure = setShortcutBinding(action.id, "");
    if (failure) {
      setError(failure);
      return;
    }
    setError("");
    setNotice(`Atalho de “${action.label}” desativado.`);
    setCapturing(null);
  }

  return (
    <Editor
      title="Personalizar atalhos"
      busy={false}
      error=""
      onClose={() => {
        setCapturing(null);
        onClose();
      }}
      dismissOnBackdrop
    >
      <p className="field-help">
        Escolha um atalho e pressione a nova combinação de teclas. Os padrões
        seguem os sistemas mais usados: Ctrl+N para novo item da tela, Ctrl+S
        para salvar, Ctrl+K para busca e F1 para a lista de atalhos. Pressione
        Esc para cancelar a captura.
      </p>
      {error && (
        <p className="form-error" role="alert">
          {error}
        </p>
      )}
      {notice && <p role="status">{notice}</p>}
      {capturingAction && (
        <p role="status" className="shortcut-capture-status">
          Pressione a combinação para “{capturingAction.label}” (Esc cancela).
        </p>
      )}
      <div className="shortcut-actions-bar">
        <button
          className="action"
          type="button"
          onClick={() => {
            resetShortcuts();
            setCapturing(null);
            setError("");
            setNotice("Atalhos padrão restaurados.");
          }}
        >
          Restaurar padrões
        </button>
      </div>
      {GROUPS.map((group) => (
        <fieldset key={group} className="shortcut-group">
          <legend>{group}</legend>
          <div
            className="shortcuts-list"
            role="list"
            aria-label={`Atalhos: ${group}`}
          >
            {SHORTCUT_ACTIONS.filter((action) => action.group === group).map(
              (action) => {
                const current = bindings[action.id] ?? "";
                const isCapturing = capturing === action.id;
                return (
                  <div
                    className="shortcuts-row shortcut-edit-row"
                    role="listitem"
                    key={action.id}
                  >
                    <div className="shortcut-keys">
                      <kbd>{current || "Sem atalho"}</kbd>
                    </div>
                    <div className="shortcut-meta">
                      <strong>{action.label}</strong>
                      {action.description && (
                        <small>{action.description}</small>
                      )}
                    </div>
                    <div className="shortcut-row-actions">
                      <button
                        className="action"
                        type="button"
                        aria-label={`Alterar atalho de ${action.label}`}
                        disabled={capturing !== null && !isCapturing}
                        onClick={() => {
                          setError("");
                          setNotice("");
                          setCapturing(isCapturing ? null : action.id);
                        }}
                      >
                        {isCapturing ? "Pressione…" : "Alterar"}
                      </button>
                      {current && (
                        <button
                          className="text-action"
                          type="button"
                          aria-label={`Desativar atalho de ${action.label}`}
                          disabled={capturing !== null && !isCapturing}
                          onClick={() => disable(action)}
                        >
                          Desativar
                        </button>
                      )}
                    </div>
                  </div>
                );
              },
            )}
          </div>
        </fieldset>
      ))}
    </Editor>
  );
}
