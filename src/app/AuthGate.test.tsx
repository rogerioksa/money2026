import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { AuthGate, useProfile } from "./AuthGate";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), isTauri: vi.fn() }));

const personal = {
  id: 1,
  name: "Pessoal",
  kind: "personal",
  active: true,
  createdAt: "",
  updatedAt: "",
};

function ProfileLabel() {
  const { active, profiles } = useProfile();
  return (
    <p>
      Perfil ativo: {active?.name ?? "nenhum"} ({profiles.length})
    </p>
  );
}

afterEach(cleanup);
beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(isTauri).mockReturnValue(true);
});

it("configura a senha local no primeiro acesso e libera o aplicativo", async () => {
  vi.mocked(invoke)
    .mockResolvedValueOnce({
      hasPassword: false,
      authenticated: false,
      activeProfileId: 1,
    })
    .mockResolvedValueOnce({
      hasPassword: true,
      authenticated: true,
      activeProfileId: 1,
    })
    .mockResolvedValueOnce([personal]);

  render(
    <AuthGate>
      <ProfileLabel />
    </AuthGate>,
  );
  await screen.findByText("Defina uma senha");
  fireEvent.change(screen.getByLabelText("Senha"), {
    target: { value: "senha123" },
  });
  fireEvent.change(screen.getByLabelText("Confirmar senha"), {
    target: { value: "senha123" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Criar senha e entrar" }));

  await screen.findByText("Perfil ativo: Pessoal (1)");
  expect(invoke).toHaveBeenCalledWith("auth_setup", { password: "senha123" });
  expect(invoke).toHaveBeenCalledWith("list_profiles");
});

it("exige login quando ha senha e exibe erro de senha incorreta", async () => {
  vi.mocked(invoke)
    .mockResolvedValueOnce({
      hasPassword: true,
      authenticated: false,
      activeProfileId: 1,
    })
    .mockRejectedValueOnce("Senha inválida.")
    .mockResolvedValueOnce({
      hasPassword: true,
      authenticated: true,
      activeProfileId: 1,
    })
    .mockResolvedValueOnce([personal]);

  render(
    <AuthGate>
      <ProfileLabel />
    </AuthGate>,
  );
  await screen.findByText("Entrar no Money26");
  fireEvent.change(screen.getByLabelText("Senha"), {
    target: { value: "errada" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Entrar" }));
  await screen.findByText("Senha inválida.");

  fireEvent.change(screen.getByLabelText("Senha"), {
    target: { value: "correta" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Entrar" }));
  await screen.findByText("Perfil ativo: Pessoal (1)");
  expect(invoke).toHaveBeenCalledWith("auth_login", { password: "correta" });
});
