import { Editor } from "../components/Editor";

export const SHORTCUTS: Array<{ keys: string; description: string }> = [
  { keys: "Ctrl+K", description: "Abrir busca e navegação" },
  { keys: "Alt+1", description: "Ir para Início" },
  { keys: "Alt+2", description: "Ir para Transações" },
  { keys: "Alt+3", description: "Ir para Contas" },
  { keys: "Alt+4", description: "Ir para Cartões" },
  { keys: "Alt+5", description: "Ir para Categorias" },
  { keys: "Alt+6", description: "Ir para Orçamento" },
  { keys: "Alt+7", description: "Ir para Recorrências" },
  { keys: "Alt+8", description: "Ir para Metas" },
  { keys: "Alt+9", description: "Ir para Relatórios" },
  { keys: "Alt+0", description: "Ir para Configurações" },
  { keys: "Alt+N", description: "Novo lançamento (Transações)" },
  { keys: "F1", description: "Mostrar/ocultar atalhos de teclado" },
  { keys: "Esc", description: "Fechar diálogo/painel" },
  { keys: "Tab / Shift+Tab", description: "Mover foco entre campos e botões" },
  { keys: "Enter", description: "Ativar botão / confirmar formulário" },
  { keys: "Setas ↑ ↓", description: "Navegar na lista de comandos" },
];

export function KeyboardShortcuts({ onClose }: { onClose: () => void }) {
  return (
    <Editor
      title="Atalhos de teclado"
      busy={false}
      error=""
      onClose={onClose}
      dismissOnBackdrop
    >
      <p className="field-help">
        Use estes atalhos para navegar e cadastrar sem mouse. Atalhos globais não
        funcionam enquanto um campo de texto está recebendo digitação.
      </p>
      <div className="shortcuts-list" role="list" aria-label="Lista de atalhos">
        {SHORTCUTS.map((s) => (
          <div className="shortcuts-row" role="listitem" key={s.keys}>
            <kbd>{s.keys}</kbd>
            <span>{s.description}</span>
          </div>
        ))}
      </div>
    </Editor>
  );
}
