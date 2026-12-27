import { createContext, useContext, useEffect, useRef } from "react";

/**
 * Registro de ações de criação da tela atual ("novo item").
 * O AppShell fornece o registro; páginas registram seu botão "Novo" via hook.
 */
export type NewActionRegistry = {
  register: (handler: () => void) => () => void;
} | null;

export const NewActionContext = createContext<NewActionRegistry>(null);

/**
 * Registra a ação "novo" da página atual para o atalho global (padrão Ctrl+N).
 * Quando o componente não está dentro do AppShell (ex.: testes isolados), é no-op.
 */
export function useRegisterNew(handler: () => void, enabled = true) {
  const registry = useContext(NewActionContext);
  const handlerRef = useRef(handler);
  handlerRef.current = handler;
  useEffect(() => {
    if (!registry || !enabled) return;
    return registry.register(() => handlerRef.current());
  }, [registry, enabled]);
}
