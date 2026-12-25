import { invoke, isTauri } from "@tauri-apps/api/core";

export interface AuthStatus {
  hasPassword: boolean;
  authenticated: boolean;
  activeProfileId: number | null;
}

export interface Profile {
  id: number;
  name: string;
  kind: "personal" | "business";
  active: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface ProfileInput {
  name: string;
  kind: "personal" | "business";
}

function ensureDesktop() {
  if (!isTauri())
    throw new Error("Abra a aplicação desktop para acessar os dados locais.");
}

export async function authStatus(): Promise<AuthStatus> {
  ensureDesktop();
  return invoke("auth_status");
}
export async function authSetup(password: string): Promise<AuthStatus> {
  ensureDesktop();
  return invoke("auth_setup", { password });
}
export async function authLogin(password: string): Promise<AuthStatus> {
  ensureDesktop();
  return invoke("auth_login", { password });
}
export async function authLogout(): Promise<AuthStatus> {
  ensureDesktop();
  return invoke("auth_logout");
}
export async function authChangePassword(
  current: string,
  next: string,
): Promise<AuthStatus> {
  ensureDesktop();
  return invoke("auth_change_password", { current, next });
}
export async function listProfiles(): Promise<Profile[]> {
  ensureDesktop();
  return invoke("list_profiles");
}
export async function createProfile(input: ProfileInput): Promise<Profile> {
  ensureDesktop();
  return invoke("create_profile", { input });
}
export async function updateProfile(
  id: number,
  input: ProfileInput,
): Promise<Profile> {
  ensureDesktop();
  return invoke("update_profile", { id, input });
}
export async function setActiveProfile(id: number): Promise<Profile> {
  ensureDesktop();
  return invoke("set_active_profile", { id });
}
