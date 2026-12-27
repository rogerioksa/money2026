import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { FormEvent } from "react";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import { AppShell } from "./AppShell";
import {
  DEFAULT_BINDINGS,
  eventToBinding,
  getShortcutBinding,
  matchesBinding,
  resetShortcuts,
  setShortcutBinding,
  STORAGE_KEY,
} from "./shortcuts";
import { useRegisterNew } from "./ShortcutsContext";

beforeEach(() => {
  localStorage.clear();
  resetShortcuts();
  HTMLDialogElement.prototype.showModal = function () {
    this.setAttribute("open", "");
  };
  HTMLDialogElement.prototype.close = function () {
    this.removeAttribute("open");
  };
});
afterEach(cleanup);

describe("atalhos personalizáveis", () => {
  it("normaliza combinações e compara eventos de teclado", () => {
    expect(
      eventToBinding(
        new KeyboardEvent("keydown", {
          key: "n",
          ctrlKey: true,
          shiftKey: true,
        }),
      ),
    ).toBe("Ctrl+Shift+N");
    expect(
      eventToBinding(new KeyboardEvent("keydown", { key: "Escape" })),
    ).toBe("Esc");
    expect(
      eventToBinding(new KeyboardEvent("keydown", { key: "ArrowUp" })),
    ).toBe("Up");
    expect(
      eventToBinding(
        new KeyboardEvent("keydown", { key: "Control", ctrlKey: true }),
      ),
    ).toBeNull();
    expect(
      matchesBinding(
        new KeyboardEvent("keydown", { key: "n", ctrlKey: true }),
        "Ctrl+N",
      ),
    ).toBe(true);
    expect(
      matchesBinding(
        new KeyboardEvent("keydown", {
          key: "n",
          ctrlKey: true,
          shiftKey: true,
        }),
        "Ctrl+N",
      ),
    ).toBe(false);
    expect(
      matchesBinding(
        new KeyboardEvent("keydown", { key: "k", ctrlKey: true }),
        "Ctrl+K",
      ),
    ).toBe(true);
    expect(matchesBinding(new KeyboardEvent("keydown", { key: "k" }), "")).toBe(
      false,
    );
  });

  it("inclui Ctrl+N como padrão para novo item e Ctrl+K/F1 para busca/ajuda", () => {
    expect(DEFAULT_BINDINGS.new).toBe("Ctrl+N");
    expect(DEFAULT_BINDINGS.save).toBe("Ctrl+S");
    expect(DEFAULT_BINDINGS["command-palette"]).toBe("Ctrl+K");
    expect(DEFAULT_BINDINGS["shortcut-help"]).toBe("F1");
    expect(DEFAULT_BINDINGS["nav:transactions"]).toBe("Alt+2");
    expect(getShortcutBinding("new")).toBe("Ctrl+N");
  });

  it("persiste a personalização, rejeita conflitos e restaura padrões", () => {
    expect(setShortcutBinding("new", "Ctrl+Shift+P")).toBeNull();
    expect(getShortcutBinding("new")).toBe("Ctrl+Shift+P");
    expect(JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "{}").new).toBe(
      "Ctrl+Shift+P",
    );
    expect(setShortcutBinding("new", "Ctrl+K")).toBe(
      "Já usado por “Abrir busca e navegação”.",
    );
    expect(getShortcutBinding("new")).toBe("Ctrl+Shift+P");
    expect(setShortcutBinding("new", "")).toBeNull();
    expect(getShortcutBinding("new")).toBe("");
    resetShortcuts();
    expect(getShortcutBinding("new")).toBe("Ctrl+N");
  });

  it("Ctrl+N executa a ação da tela atual (registrada pela página) em vez de nova transação", () => {
    const pageNew = vi.fn();
    const onNewTransaction = vi.fn();
    function PageWithNew() {
      useRegisterNew(pageNew);
      return <p>Página de contas</p>;
    }
    render(
      <AppShell
        page="accounts"
        onNavigate={vi.fn()}
        onNewTransaction={onNewTransaction}
      >
        <PageWithNew />
      </AppShell>,
    );
    fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    expect(pageNew).toHaveBeenCalledTimes(1);
    expect(onNewTransaction).not.toHaveBeenCalled();
  });

  it("Ctrl+N abre nova transação em telas sem ação própria", () => {
    const onNewTransaction = vi.fn();
    render(
      <AppShell
        page="home"
        onNavigate={vi.fn()}
        onNewTransaction={onNewTransaction}
      >
        <main>Início</main>
      </AppShell>,
    );
    fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    expect(onNewTransaction).toHaveBeenCalledTimes(1);
  });

  it("Ctrl+S envia o formulário do diálogo aberto ou da tela atual", () => {
    const dialogSubmit = vi.fn((event: FormEvent<HTMLFormElement>) =>
      event.preventDefault(),
    );
    const screenSubmit = vi.fn((event: FormEvent<HTMLFormElement>) =>
      event.preventDefault(),
    );
    render(
      <AppShell page="home" onNavigate={vi.fn()}>
        <main id="content">
          <form onSubmit={screenSubmit}>
            <input aria-label="Campo da tela" />
          </form>
          <dialog open>
            <form onSubmit={dialogSubmit}>
              <input aria-label="Campo do diálogo" />
            </form>
          </dialog>
        </main>
      </AppShell>,
    );
    const dialogEvent = new KeyboardEvent("keydown", {
      key: "s",
      ctrlKey: true,
      bubbles: true,
      cancelable: true,
    });
    window.dispatchEvent(dialogEvent);
    expect(dialogEvent.defaultPrevented).toBe(true);
    expect(dialogSubmit).toHaveBeenCalledTimes(1);
    expect(screenSubmit).not.toHaveBeenCalled();
    document.querySelector("dialog")?.removeAttribute("open");
    fireEvent.keyDown(screen.getByLabelText("Campo da tela"), {
      key: "s",
      ctrlKey: true,
    });
    expect(screenSubmit).toHaveBeenCalledTimes(1);
  });

  it("respeita atalho personalizado para salvar e não dispara sem formulário", () => {
    const submit = vi.fn((event: FormEvent<HTMLFormElement>) =>
      event.preventDefault(),
    );
    render(
      <AppShell page="home" onNavigate={vi.fn()}>
        <main id="content">
          <form onSubmit={submit}>
            <button type="submit">Salvar</button>
          </form>
        </main>
      </AppShell>,
    );
    act(() => {
      setShortcutBinding("save", "Ctrl+Shift+S");
    });
    fireEvent.keyDown(window, { key: "s", ctrlKey: true });
    expect(submit).not.toHaveBeenCalled();
    fireEvent.keyDown(window, { key: "s", ctrlKey: true, shiftKey: true });
    expect(submit).toHaveBeenCalledTimes(1);
  });

  it("respeita atalho personalizado e desativado", () => {
    const onNewTransaction = vi.fn();
    render(
      <AppShell
        page="home"
        onNavigate={vi.fn()}
        onNewTransaction={onNewTransaction}
      >
        <main>Início</main>
      </AppShell>,
    );
    act(() => {
      setShortcutBinding("new", "Ctrl+Shift+P");
    });
    fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    expect(onNewTransaction).not.toHaveBeenCalled();
    fireEvent.keyDown(window, { key: "p", ctrlKey: true, shiftKey: true });
    expect(onNewTransaction).toHaveBeenCalledTimes(1);
    act(() => {
      setShortcutBinding("new", "");
    });
    fireEvent.keyDown(window, { key: "p", ctrlKey: true, shiftKey: true });
    expect(onNewTransaction).toHaveBeenCalledTimes(1);
  });

  it("abre o menu de personalização pela lista F1, captura combinação e restaura padrões", () => {
    const onNewTransaction = vi.fn();
    render(
      <AppShell
        page="home"
        onNavigate={vi.fn()}
        onNewTransaction={onNewTransaction}
      >
        <main>Início</main>
      </AppShell>,
    );
    fireEvent.keyDown(window, { key: "F1" });
    const listDialog = screen.getByRole("dialog");
    expect(within(listDialog).getByText(/Novo na tela atual/)).toBeTruthy();
    fireEvent.click(
      within(listDialog).getByRole("button", { name: "Personalizar atalhos" }),
    );
    const dialog = screen.getByRole("dialog", {
      name: "Personalizar atalhos",
    });
    fireEvent.click(
      within(dialog).getByRole("button", {
        name: "Alterar atalho de Novo na tela atual",
      }),
    );
    expect(
      within(dialog).getByText(/Pressione a combinação para/),
    ).toBeTruthy();
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    expect(
      within(dialog).getByText("Já usado por “Abrir busca e navegação”."),
    ).toBeTruthy();
    expect(getShortcutBinding("new")).toBe("Ctrl+N");
    fireEvent.keyDown(window, { key: "p", ctrlKey: true, shiftKey: true });
    expect(getShortcutBinding("new")).toBe("Ctrl+Shift+P");
    expect(
      within(dialog).getByText(
        "Atalho de “Novo na tela atual” definido como Ctrl+Shift+P.",
      ),
    ).toBeTruthy();
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Restaurar padrões" }),
    );
    expect(getShortcutBinding("new")).toBe("Ctrl+N");
    expect(
      within(dialog).getByText("Atalhos padrão restaurados."),
    ).toBeTruthy();
    fireEvent.click(within(dialog).getByRole("button", { name: "Fechar" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    expect(onNewTransaction).toHaveBeenCalledTimes(1);
  });

  it("permite desativar atalho pelo menu de personalização", () => {
    render(
      <AppShell page="home" onNavigate={vi.fn()}>
        <main>Início</main>
      </AppShell>,
    );
    fireEvent.click(screen.getByRole("button", { name: /Atalhos/ }));
    fireEvent.click(
      screen.getByRole("button", { name: "Personalizar atalhos" }),
    );
    fireEvent.click(
      screen.getByRole("button", {
        name: "Desativar atalho de Abrir busca e navegação",
      }),
    );
    expect(getShortcutBinding("command-palette")).toBe("");
    expect(
      screen.getByText("Atalho de “Abrir busca e navegação” desativado."),
    ).toBeTruthy();
  });
});
