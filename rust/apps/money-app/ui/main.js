// Money 2026 (Rust/Tauri) — casca no padrão Microsoft Money 99:
// barra de menus, navegação lateral por áreas, cadastros organizados
// (contas/categorias/perfis), extrato tipo registro e títulos CAR/CAP.
"use strict";

const invoke = window.__TAURI__?.core?.invoke;
const $ = (sel) => document.querySelector(sel);
const $$ = (sel) => [...document.querySelectorAll(sel)];

const state = {
  profiles: [],
  profileId: null,
  accounts: [],
  categories: [],
  transactions: [],
  titles: [],
  balances: new Map(),
  // Índices do módulo de sugestões (suggest.js) por histórico de descrições
  suggestions: [],
  titleSuggestions: [],
  // Itens da pré-visualização de importação aguardando confirmação
  pendingImport: [],
  // Pré-visualização da NF-e do fornecedor aguardando confirmação
  pendingNfe: null,
  pendingNfeContent: "",
  // Sessão de conciliação aberta no Extrato (resumo vindo do backend) ou null
  reconcileSession: null,
  // Business (MEI): favorecidos, catálogo, horas, faturas e itens em edição
  favorecidos: [],
  catalogItems: [],
  timeEntries: [],
  invoices: [],
  invoiceItems: [],
  quotes: [],
  quoteItems: [],
  // Cartões / investimentos / planejamento
  cardInvoices: [],
  cardFilter: "",
  payoffPoints: [],
  investmentAssets: [],
  portfolio: null,
  selectedAssetId: null,
  investmentEvents: [],
  budgetLines: [],
  planning: {
    year: new Date().getFullYear(),
    month: new Date().getMonth() + 1,
    kind: "expense",
  },
};

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function message(text, isError) {
  const bar = $("#message");
  bar.textContent = text;
  bar.style.color = isError ? "#a4262c" : "";
}

// Dinheiro em centavos (inteiros) nas bordas da UI.
function parseBRL(text) {
  const cleaned = String(text ?? "").trim().replace(/\s/g, "");
  if (!cleaned) return 0;
  const normalized = cleaned.includes(",")
    ? cleaned.replace(/\./g, "").replace(",", ".")
    : cleaned;
  if (!/^-?\d+(\.\d+)?$/.test(normalized)) return NaN;
  const negative = normalized.startsWith("-");
  const [intPart, fracPart = ""] = normalized.replace("-", "").split(".");
  const frac = (fracPart + "00").slice(0, 2);
  const cents = Number(intPart || "0") * 100 + Number(frac || "0");
  return negative ? -cents : cents;
}

function fmtInput(cents) {
  const negative = cents < 0;
  const abs = Math.abs(cents);
  return `${negative ? "-" : ""}${Math.floor(abs / 100)},${String(abs % 100).padStart(2, "0")}`;
}

function fmtBRL(cents) {
  const negative = cents < 0;
  const abs = Math.abs(cents);
  const intPart = String(Math.floor(abs / 100)).replace(/\B(?=(\d{3})+(?!\d))/g, ".");
  return `${negative ? "-" : ""}${intPart},${String(abs % 100).padStart(2, "0")}`;
}

// Exibição monetária (extrato bancário): saída com sinal (-R$), entrada sem sinal (R$).
// Ex.: -1500 -> "-R$ 15,00"; 3619 -> "R$ 36,19".
function fmtMoney(cents) {
  return cents < 0 ? `-R$ ${fmtBRL(-cents)}` : `R$ ${fmtBRL(cents)}`;
}

function fmtDateBR(iso) {
  if (!iso) return "—";
  const [y, m, d] = String(iso).split("-");
  return y && m && d ? `${d}/${m}/${y}` : String(iso);
}

function todayISO() {
  return new Date().toISOString().slice(0, 10);
}

function accountById(id) {
  return state.accounts.find((a) => a.id === Number(id));
}

function categoryById(id) {
  return state.categories.find((c) => c.id === Number(id));
}

function categoryDepth(cat) {
  let depth = 0;
  let current = cat;
  const seen = new Set();
  while (current?.parent_id && !seen.has(current.parent_id) && depth < 50) {
    seen.add(current.id);
    current = categoryById(current.parent_id);
    depth += 1;
  }
  return depth;
}

// Confirmação em duas etapas no próprio botão (sem prompt nativo).
function confirmStep(button, action) {
  if (button.dataset.armed !== "1") {
    button.dataset.armed = "1";
    button.dataset.label = button.textContent;
    button.textContent = "Confirmar?";
    button.classList.add("armed");
    setTimeout(() => {
      if (button.isConnected) resetArm(button);
    }, 4000);
    return;
  }
  resetArm(button);
  action();
}

function resetArm(button) {
  delete button.dataset.armed;
  if (button.dataset.label) button.textContent = button.dataset.label;
  button.classList.remove("armed");
}

// Todos os textos digitados ficam em CAIXA ALTA (valor e visual).
document.addEventListener("input", (ev) => {
  const target = ev.target;
  const isTextArea = target instanceof HTMLTextAreaElement;
  if (!(target instanceof HTMLInputElement) && !isTextArea) return;
  if (!isTextArea && ["date", "number", "checkbox", "hidden", "password"].includes(target.type)) return;
  // XML da NF-e é case-sensitive (tags como infNFe): não normalizar.
  if (target.closest?.('#nfe-import-form [name="content"]')) return;
  // Login: preservar a digitação exatamente como digitada.
  if (target.closest?.("#auth-form")) return;
  const upper = target.value.toUpperCase();
  if (upper !== target.value) {
    const start = target.selectionStart;
    const end = target.selectionEnd;
    target.value = upper;
    try {
      target.setSelectionRange(start, end);
    } catch {
      /* campo sem seleção (ex.: types especiais) */
    }
  }
});

async function call(name, args = {}) {
  return invoke(name, args);
}

/* ================= navegação ================= */

function showView(name) {
  $$(".view").forEach((v) => v.classList.toggle("is-active", v.dataset.viewPanel === name));
  $$(".nav-item[data-view]").forEach((b) => b.classList.toggle("active", b.dataset.view === name));
  document.querySelector(".content")?.scrollTo({ top: 0 });
  if (name === "config") loadBackups().catch(() => {});
  if (name === "mei") loadMei().catch(() => {});
  if (["faturas", "favorecidos", "catalogo", "horas", "importar-nfe", "orcamentos"].includes(name)) applyBusinessGate();
}

$$(".nav-item[data-view]").forEach((btn) => {
  btn.addEventListener("click", () => showView(btn.dataset.view));
});
$$("[data-goto]").forEach((btn) => {
  btn.addEventListener("click", () => showView(btn.dataset.goto));
});
// (sem item "Novo lançamento": o formulário já fica no rodapé do Extrato)

// Menu lateral recolhível (persistido entre aberturas)
const NAV_COLLAPSED_KEY = "money2026.navCollapsed";
function applyNavCollapsed(collapsed) {
  document.body.classList.toggle("nav-collapsed", collapsed);
  $("#nav-show")?.classList.toggle("hidden", !collapsed);
  try {
    localStorage.setItem(NAV_COLLAPSED_KEY, collapsed ? "1" : "0");
  } catch {
    /* armazenamento indisponível: apenas nesta sessão */
  }
}
$("#nav-toggle")?.addEventListener("click", () => applyNavCollapsed(true));
$("#profile-new-btn")?.addEventListener("click", () => showView("perfis"));
$("#nav-show")?.addEventListener("click", () => applyNavCollapsed(false));
try {
  applyNavCollapsed(localStorage.getItem(NAV_COLLAPSED_KEY) === "1");
} catch {
  /* sem localStorage: menu permanece visível */
}

/* ================= atalhos de teclado ================= */

// Alt+letra -> tela (mnemonicos em pt-BR; sem Ctrl para nao capturar AltGr).
const NAV_SHORTCUTS = {
  i: "inicio",
  e: "extrato",
  x: "importar",
  n: "importar-nfe",
  c: "contas",
  a: "categorias",
  r: "relatorios",
  m: "mei",
  f: "faturas",
  o: "orcamentos",
  l: "favorecidos",
  t: "catalogo",
  h: "horas",
  j: "cartoes",
  v: "investimentos",
  p: "planejamento",
  g: "config",
};

// Dica do atalho no tooltip de cada item do menu.
$$(".nav-item[data-view]").forEach((btn) => {
  const key = Object.keys(NAV_SHORTCUTS).find((k) => NAV_SHORTCUTS[k] === btn.dataset.view);
  if (key) btn.title = `${btn.textContent.trim()} (Alt+${key.toUpperCase()})`;
});

function toggleShortcutsHelp(force) {
  const help = $("#shortcuts-help");
  if (!help) return;
  const show = force ?? help.classList.contains("hidden");
  help.classList.toggle("hidden", !show);
  if (show) $("#shortcuts-close")?.focus();
}

$("#shortcuts-open")?.addEventListener("click", () => toggleShortcutsHelp(true));
$("#shortcuts-close")?.addEventListener("click", () => toggleShortcutsHelp(false));
$("#shortcuts-help")?.addEventListener("click", (ev) => {
  if (ev.target === ev.currentTarget) toggleShortcutsHelp(false);
});

function focusContextSearch() {
  const active = document.querySelector(".view.is-active")?.dataset.viewPanel;
  const searchByView = { faturas: "#invoice-search", orcamentos: "#quote-search" };
  const selector = searchByView[active];
  if (selector) {
    const input = $(selector);
    if (input) {
      input.focus();
      input.select?.();
      return;
    }
  }
  showView("extrato");
  setTimeout(() => document.querySelector('#txn-form [name="description"]')?.focus(), 0);
}

const PRIMARY_ACTION_BY_VIEW = {
  extrato: "#txn-save",
  importar: '#import-form button[type="submit"]',
  "importar-nfe": '#nfe-import-form button[type="submit"]',
  contas: "#account-save",
  categorias: "#category-save",
  perfis: "#profile-save",
  faturas: "#invoice-save",
  orcamentos: "#quote-save",
  favorecidos: "#favorecido-save",
  catalogo: "#catalog-save",
  horas: "#time-save",
  cartoes: '#card-purchase-form button[type="submit"]',
  investimentos: "#investment-asset-save",
  planejamento: '#budget-monthly-form button[type="submit"]',
};

function activatePrimaryAction() {
  const active = document.querySelector(".view.is-active")?.dataset.viewPanel;
  const selector = PRIMARY_ACTION_BY_VIEW[active];
  const target = selector ? document.querySelector(selector) : null;
  if (target) target.click();
}

document.addEventListener("keydown", (ev) => {
  const helpOpen = !$("#shortcuts-help")?.classList.contains("hidden");
  if (ev.key === "Escape") {
    if (helpOpen) {
      ev.preventDefault();
      toggleShortcutsHelp(false);
    }
    return;
  }
  if (ev.key === "F1") {
    ev.preventDefault();
    toggleShortcutsHelp();
    return;
  }
  const key = ev.key.toLowerCase();
  const toggleSidebar = () =>
    applyNavCollapsed(!document.body.classList.contains("nav-collapsed"));

  if (ev.ctrlKey && !ev.altKey && !ev.metaKey) {
    if (/^[1-9]$/.test(ev.key)) {
      const visible = $$(".nav-item[data-view]").filter(
        (b) => !b.classList.contains("hidden") && !b.disabled,
      );
      const target = visible[Number(ev.key) - 1];
      if (target) {
        ev.preventDefault();
        showView(target.dataset.view);
      }
      return;
    }
    if (key === "b") {
      ev.preventDefault();
      toggleSidebar();
    } else if (key === "n") {
      ev.preventDefault();
      resetTxnForm();
      showView("extrato");
      setTimeout(() => document.querySelector('#txn-form [name="description"]')?.focus(), 0);
    } else if (key === "k") {
      ev.preventDefault();
      focusContextSearch();
    } else if (key === "s") {
      ev.preventDefault();
      activatePrimaryAction();
    } else if (key === "/") {
      ev.preventDefault();
      toggleShortcutsHelp();
    }
    return;
  }

  if (ev.altKey && !ev.ctrlKey && !ev.metaKey && key.length === 1) {
    if (key === "b") {
      ev.preventDefault();
      toggleSidebar();
      return;
    }
    const view = NAV_SHORTCUTS[key];
    if (view) {
      ev.preventDefault();
      showView(view);
    }
    return;
  }

  // "?" fora de campos de texto tambem abre a ajuda.
  if (ev.key === "?") {
    const target = ev.target;
    const typing =
      target instanceof HTMLInputElement ||
      target instanceof HTMLTextAreaElement ||
      target instanceof HTMLSelectElement ||
      target?.isContentEditable;
    if (!typing) {
      ev.preventDefault();
      toggleShortcutsHelp(true);
    }
  }
});

/* ================= selects ================= */

function fillSelect(select, items, { emptyLabel = "", selected = null } = {}) {
  const current = selected ?? select.value;
  select.innerHTML = "";
  if (emptyLabel !== null) {
    const opt = el("option", "", emptyLabel);
    opt.value = "";
    select.appendChild(opt);
  }
  for (const item of items) {
    const opt = el("option", "", item.label);
    opt.value = item.value;
    select.appendChild(opt);
  }
  if (current && [...select.options].some((o) => o.value === String(current))) {
    select.value = String(current);
  }
}

function accountOptions(extraLabel) {
  const base = state.accounts.map((a) => ({ value: a.id, label: a.name }));
  return extraLabel === undefined ? base : [{ value: "", label: extraLabel }, ...base];
}

function categoryOptions({ withEmpty = true, kind = null, excludeId = null } = {}) {
  const items = state.categories
    .filter((c) => (!kind || c.kind === kind) && c.id !== excludeId)
    .map((c) => ({ value: c.id, label: `${"— ".repeat(categoryDepth(c))}${c.name}` }));
  return withEmpty ? [{ value: "", label: "— nenhuma —" }, ...items] : items;
}

/* ================= carregamento ================= */

async function loadProfiles() {
  state.profiles = await call("list_profiles");
  const select = $("#profile-select");
  select.innerHTML = "";
  for (const p of state.profiles) {
    const opt = el("option", "", `${p.name} (${p.kind === "business" ? "MEI" : "Pessoal"})`);
    opt.value = p.id;
    select.appendChild(opt);
  }
  if (!state.profileId && state.profiles.length) state.profileId = state.profiles[0].id;
  if (state.profileId) select.value = String(state.profileId);
}

async function loadAll() {
  if (!invoke) return;
  const pid = state.profileId;
  state.accounts = await call("list_accounts", { profileId: pid });
  state.categories = await call("list_categories", { profileId: pid });
  state.transactions = await call("list_transactions", { profileId: pid });
  state.titles = await call("list_titles", { profileId: pid });
  if (window.MoneySuggest) {
    state.suggestions = window.MoneySuggest.buildIndex(state.transactions);
    // (títulos entram na mesma grade do extrato; sugestões seguem o histórico de lançamentos)
    // (dropdowns renderizam sob demanda, no foco/digitação)
  }

  state.balances = new Map();
  await Promise.all(
    state.accounts.map(async (account) => {
      try {
        const balances = await call("account_balances", { accountId: account.id });
        state.balances.set(account.id, balances.balance);
      } catch {
        state.balances.set(account.id, account.initial_balance);
      }
    }),
  );

  fillAccountSelects();
  await loadBusinessLists();
  renderDashboard();
  renderAccounts();
  renderCategories();
  renderProfiles();
  renderRegister();
  renderReports();
  await loadCards();
  await loadInvestments();
  await loadPayoffChart();
  await loadBudgetReport();
}

function fillAccountSelects() {
  const txnAccount = document.querySelector('#txn-form [name="account_id"]');
  const txnPrev = txnAccount.value;
  fillSelect(txnAccount, accountOptions("— escolher —"), { selected: txnPrev });
  fillSelect(document.querySelector('#txn-form [name="transfer_account_id"]'), accountOptions("— escolher —"));
  fillSelect(document.querySelector('#import-form [name="account_id"]'), accountOptions("— escolher —"));
  fillSelect(document.querySelector('#nfe-import-form [name="account_id"]'), accountOptions("— sem conta —"));
  fillSelect(document.querySelector('#nfe-import-form [name="category_id"]'), categoryOptions());
  fillSelect(document.querySelector('#settle-form [name="account_id"]'), accountOptions("— escolher —"));
  fillSelect(
    document.querySelector('#txn-form [name="category_id"]'),
    categoryOptions(),
  );
  fillSelect(
    document.querySelector('#category-form [name="parent_id"]'),
    categoryOptions(),
  );
  const register = $("#register-account");
  const prev = register.value;
  fillSelect(register, [{ value: "", label: "Todas as contas" }, ...accountOptions()], { selected: prev });
}

/* ================= renderizações ================= */

function renderDashboard() {
  const totalBalance = state.accounts.reduce(
    (sum, a) => sum + (state.balances.get(a.id) ?? a.initial_balance),
    0,
  );
  const openTitles = state.titles.filter((t) => t.status === "open" || t.status === "partial");
  const remaining = (t) => Math.max(0, t.amount - (t.paid_amount || 0));
  const receivable = openTitles.filter((t) => t.type === "receivable").reduce((s, t) => s + remaining(t), 0);
  const payable = openTitles.filter((t) => t.type === "payable").reduce((s, t) => s + remaining(t), 0);
  const today = todayISO();
  const overdue = openTitles.filter((t) => t.due_date < today).length;

  $("#stat-balance").textContent = fmtMoney(totalBalance);
  $("#stat-accounts").textContent = String(state.accounts.length);
  $("#stat-receivable").textContent = fmtMoney(receivable);
  $("#stat-payable").textContent = fmtMoney(payable);
  $("#stat-overdue").textContent = String(overdue);

  const byDateThenId = (a, b) =>
    a.date < b.date ? -1 : a.date > b.date ? 1 : (a.id || 0) - (b.id || 0);

  // Últimos lançamentos: somente até hoje (futuros ficam na seção abaixo).
  const list = $("#recent-list");
  list.innerHTML = "";
  const recent = [...state.transactions]
    .filter((t) => t.date <= today)
    .sort(byDateThenId)
    .slice(-8)
    .reverse();
  if (!recent.length) list.appendChild(el("li", "", "Nenhum lançamento ainda."));
  for (const txn of recent) {
    const li = el("li");
    li.appendChild(el("span", "", `${fmtDateBR(txn.date)} · ${txn.description}`));
    const value = el("span", `num ${txn.amount < 0 ? "negative" : "positive"}`, fmtMoney(txn.amount));
    li.appendChild(value);
    list.appendChild(li);
  }

  // Lançamentos futuros: transações com data futura + títulos em aberto
  // com vencimento hoje ou depois, em ordem cronológica ascendente.
  const futureEntries = [];
  for (const txn of state.transactions) {
    if (txn.date > today) {
      futureEntries.push({
        date: txn.date,
        id: txn.id || 0,
        description: txn.description,
        amount: txn.amount,
        badge: "Lançamento futuro",
      });
    }
  }
  for (const title of openTitles) {
    if (title.due_date >= today) {
      const amount = remaining(title);
      futureEntries.push({
        date: title.due_date,
        id: title.id || 0,
        description: title.description,
        amount: title.type === "payable" ? -amount : amount,
        badge: title.type === "payable" ? "A pagar" : "A receber",
      });
    }
  }
  futureEntries.sort(byDateThenId);
  const futureStat = $("#stat-future");
  if (futureStat) futureStat.textContent = String(futureEntries.length);

  const futureList = $("#future-list");
  if (futureList) {
    futureList.innerHTML = "";
    if (!futureEntries.length) {
      futureList.appendChild(el("li", "", "Nenhum lançamento futuro agendado."));
    }
    const dayLabel = (iso) => {
      const diff = Math.round(
        (Date.parse(`${iso}T00:00:00Z`) - Date.parse(`${today}T00:00:00Z`)) / 86400000,
      );
      if (diff <= 0) return "hoje";
      if (diff === 1) return "amanhã";
      return `em ${diff} dias`;
    };
    for (const entry of futureEntries.slice(0, 10)) {
      const li = el("li");
      li.appendChild(
        el("span", "", `${fmtDateBR(entry.date)} · ${entry.description}`),
      );
      li.appendChild(el("span", "badge future-badge", entry.badge));
      li.appendChild(el("span", "muted", dayLabel(entry.date)));
      li.appendChild(
        el("span", `num ${entry.amount < 0 ? "negative" : "positive"}`, fmtMoney(entry.amount)),
      );
      futureList.appendChild(li);
    }
  }
}

function actionButtons(items) {
  const cell = el("td", "row-actions");
  for (const { label, danger, onClick } of items) {
    const btn = el("button", `btn-link${danger ? " danger" : ""}`, label);
    btn.type = "button";
    btn.addEventListener("click", () => onClick(btn));
    cell.appendChild(btn);
  }
  return cell;
}

function renderAccounts() {
  const body = $("#accounts-body");
  body.innerHTML = "";
  if (!state.accounts.length) {
    const tr = el("tr", "empty-row");
    tr.appendChild(el("td", "", "Nenhuma conta cadastrada neste perfil."));
    tr.firstChild.setAttribute("colspan", "7");
    body.appendChild(tr);
    return;
  }
  const typeLabels = {
    bank: "Banco", credit: "Cartão de crédito", cash: "Espécie", savings: "Poupança",
    wallet: "Carteira digital", investment: "Investimento", asset: "Bem", loan: "Empréstimo",
  };
  for (const account of state.accounts) {
    const tr = el("tr");
    tr.appendChild(el("td", "", account.name));
    tr.appendChild(el("td", "", typeLabels[account.type] || account.type));
    tr.appendChild(el("td", "num", fmtMoney(account.initial_balance)));
    tr.appendChild(el("td", "num", fmtMoney(state.balances.get(account.id) ?? account.initial_balance)));
    tr.appendChild(el("td", "num", account.credit_limit ? fmtMoney(account.credit_limit) : "—"));
    tr.appendChild(el("td", "", account.active ? "Ativa" : "Inativa"));
    tr.appendChild(actionButtons([
      { label: "Editar", onClick: () => editAccount(account) },
      {
        label: "Excluir", danger: true,
        onClick: async (btn) => confirmStep(btn, async () => {
          try {
            await call("delete_account", { accountId: account.id });
            message("Conta excluída.");
            await loadAll();
          } catch (err) { message(String(err), true); }
        }),
      },
    ]));
    body.appendChild(tr);
  }
}

function renderCategories() {
  const body = $("#categories-body");
  body.innerHTML = "";
  const ordered = [...state.categories].sort((a, b) => {
    if (a.kind !== b.kind) return a.kind === "income" ? 1 : -1;
    return a.name.localeCompare(b.name, "pt-BR");
  });
  for (const cat of ordered) {
    const tr = el("tr");
    const nameCell = el("td", "", `${"— ".repeat(categoryDepth(cat))}${cat.name}`);
    tr.appendChild(nameCell);
    tr.appendChild(el("td", "", cat.kind === "income" ? "Receita" : "Despesa"));
    tr.appendChild(actionButtons([
      { label: "Editar", onClick: () => editCategory(cat) },
      {
        label: "Excluir", danger: true,
        onClick: async (btn) => confirmStep(btn, async () => {
          try {
            await call("delete_category", { categoryId: cat.id });
            message("Categoria excluída.");
            await loadAll();
          } catch (err) { message(String(err), true); }
        }),
      },
    ]));
    body.appendChild(tr);
  }
  if (!ordered.length) {
    const tr = el("tr", "empty-row");
    const td = el("td", "", "Nenhuma categoria.");
    td.setAttribute("colspan", "3");
    tr.appendChild(td);
    body.appendChild(tr);
  }
}

function currentProfile() {
  return state.profiles.find((p) => p.id === state.profileId) || null;
}

function renderProfiles() {
  const body = $("#profiles-body");
  body.innerHTML = "";
  const activityLabels = { comercio: "Comércio", industria: "Indústria", servicos: "Serviços" };
  for (const profile of state.profiles) {
    const tr = el("tr");
    tr.appendChild(el("td", "", profile.name));
    tr.appendChild(el("td", "", profile.kind === "business" ? "Empresarial (MEI)" : "Pessoal"));
    tr.appendChild(el("td", "", profile.cnpj || "—"));
    const activities = String(profile.activity || "")
      .split(",")
      .map((a) => a.trim())
      .filter(Boolean)
      .map((a) => activityLabels[a] || a)
      .join(", ");
    tr.appendChild(el("td", "", profile.kind === "business" ? activities || "—" : "—"));
    tr.appendChild(el("td", "num", profile.kind === "business" && profile.annual_limit ? fmtMoney(profile.annual_limit) : "—"));
    tr.appendChild(el("td", "", profile.id === state.profileId ? "Ativo" : ""));
    const cell = el("td", "row-actions");
    const editBtn = el("button", "btn-link", "Editar");
    editBtn.type = "button";
    editBtn.addEventListener("click", () => editProfile(profile));
    cell.appendChild(editBtn);
    const deleteBtn = el("button", "btn-link danger", "Excluir");
    deleteBtn.type = "button";
    deleteBtn.addEventListener("click", () =>
      confirmStep(deleteBtn, async () => {
        try {
          await call("delete_profile", { profileId: profile.id });
          if (state.profileId === profile.id) state.profileId = null;
          await loadProfiles();
          if (!state.profiles.some((p) => p.id === state.profileId)) {
            state.profileId = state.profiles[0]?.id ?? null;
            $("#profile-select").value = state.profileId ? String(state.profileId) : "";
          }
          message(`Perfil “${profile.name}” removido.`);
          await loadAll();
        } catch (err) { message(String(err), true); }
      }),
    );
    cell.appendChild(deleteBtn);
    if (profile.id !== state.profileId) {
      const btn = el("button", "btn-link", "Ativar");
      btn.type = "button";
      btn.addEventListener("click", async () => {
        state.profileId = profile.id;
        $("#profile-select").value = String(profile.id);
        await loadAll();
        message(`Perfil “${profile.name}” ativado.`);
      });
      cell.appendChild(btn);
    }
    tr.appendChild(cell);
    body.appendChild(tr);
  }
}

function setProfileKindFields() {
  const kind = document.querySelector('#profile-form [name="kind"]')?.value;
  document.querySelector("#profile-form .field-business")?.classList.toggle("hidden", kind !== "business");
}

function resetProfileForm() {
  const f = $("#profile-form");
  if (!f) return;
  f.reset();
  f.id.value = "";
  $("#profile-form-title").textContent = "Novo perfil";
  const save = $("#profile-save");
  if (save) save.textContent = "Criar perfil e ativar";
  const cancel = $("#profile-cancel");
  if (cancel) cancel.hidden = true;
  const servicos = f.querySelector('[name="activities"][value="servicos"]');
  if (servicos) servicos.checked = true;
  setProfileKindFields();
}

function editProfile(profile) {
  const f = $("#profile-form");
  if (!f) return;
  f.id.value = profile.id;
  f.name.value = profile.name || "";
  f.kind.value = profile.kind;
  f.cnpj.value = profile.cnpj || "";
  f.legal_name.value = profile.legal_name || "";
  f.trade_name.value = profile.trade_name || "";
  f.opened_on.value = profile.opened_on || "";
  f.annual_limit.value = profile.annual_limit ? fmtInput(profile.annual_limit) : "81.000,00";
  const chosen = new Set(
    String(profile.activity || "servicos").split(",").map((a) => a.trim()).filter(Boolean),
  );
  f.querySelectorAll('[name="activities"]').forEach((box) => {
    box.checked = chosen.has(box.value);
  });
  $("#profile-form-title").textContent = `Editar perfil — ${profile.name}`;
  const save = $("#profile-save");
  if (save) save.textContent = "Salvar alterações";
  const cancel = $("#profile-cancel");
  if (cancel) cancel.hidden = false;
  setProfileKindFields();
  showView("perfis");
  f.name.focus();
}

function txnCategoryLabel(txn) {
  if (txn.transfer_account_id) {
    const dest = accountById(txn.transfer_account_id);
    return dest ? `Transferência para ${dest.name}` : "Transferência";
  }
  if (txn.splits?.length) {
    const first = categoryById(txn.splits[0].category_id);
    return first ? `${first.name}${txn.splits.length > 1 ? ` (+${txn.splits.length - 1})` : ""}` : "Splits";
  }
  const cat = txn.category_id ? categoryById(txn.category_id) : null;
  return cat ? cat.name : "— sem categoria";
}

function renderRegister() {
  const filterId = $("#register-account")?.value || "";
  const kindFilter = $("#register-filter")?.value || "all";
  const body = $("#register-body");
  body.innerHTML = "";

  const sessionOpen = state.reconcileSession?.status === "open";
  $("#reconcile-th")?.classList.toggle("hidden", !sessionOpen);
  const running = new Map(state.accounts.map((a) => [a.id, a.initial_balance || 0]));
  const balanceLabel = $("#register-balance");
  if (filterId) {
    const acc = accountById(filterId);
    balanceLabel.textContent = acc ? `Saldo: ${fmtMoney(state.balances.get(acc.id) ?? acc.initial_balance)}` : "";
  } else {
    balanceLabel.textContent = "";
  }

  const includeTxns = kindFilter !== "title";
  const includeTitles = kindFilter !== "txn";
  const txnRows = includeTxns
    ? state.transactions.filter(
        (t) => !filterId || t.account_id === Number(filterId) || t.transfer_account_id === Number(filterId),
      )
    : [];
  const titleRows = includeTitles
    ? state.titles.filter(
        (t) =>
          (t.status === "open" || t.status === "partial") &&
          (!filterId || t.account_id === Number(filterId)),
      )
    : [];
  const merged = [
    ...txnRows.map((data) => ({ sortDate: data.date, order: 0, id: data.id, kind: "txn", data })),
    ...titleRows.map((data) => ({ sortDate: data.due_date, order: 1, id: data.id, kind: "title", data })),
  ].sort(
    (a, b) =>
      a.sortDate.localeCompare(b.sortDate) || a.order - b.order || a.id - b.id,
  );

  if (!merged.length) {
    const tr = el("tr", "empty-row");
    const td = el(
      "td",
      "",
      kindFilter === "title"
        ? "Nenhum título agendado para esta conta."
        : "Nenhum lançamento para esta conta.",
    );
    td.setAttribute("colspan", sessionOpen ? "9" : "8");
    tr.appendChild(td);
    body.appendChild(tr);
    return;
  }

  const today = todayISO();
  for (const row of merged) {
    if (row.kind === "txn") {
      const txn = row.data;
      const isDest = filterId && txn.transfer_account_id === Number(filterId) && txn.account_id !== Number(filterId);
      const effectiveAccount = isDest ? txn.transfer_account_id : txn.account_id;
      const effectiveAmount = isDest ? -txn.amount : txn.amount;
      const newBalance = (running.get(effectiveAccount) ?? 0) + effectiveAmount;
      running.set(effectiveAccount, newBalance);

      const tr = el("tr");
      if (sessionOpen) {
        const checkCell = el("td", "col-ok");
        const checkbox = document.createElement("input");
        checkbox.type = "checkbox";
        checkbox.className = "reconcile-check";
        checkbox.value = txn.id;
        checkbox.checked = Boolean(txn.reconciled);
        checkbox.disabled = Boolean(txn.reconciled);
        checkCell.appendChild(checkbox);
        tr.appendChild(checkCell);
      }
      tr.appendChild(el("td", "col-date", fmtDateBR(txn.date)));
      const desc = el("td", "", isDest ? `Transf. de ${accountById(txn.account_id)?.name || "outra conta"}` : txn.description);
      tr.appendChild(desc);
      tr.appendChild(el("td", "", isDest ? "Transferência recebida" : txnCategoryLabel(txn)));
      tr.appendChild(el("td", "num negative", effectiveAmount < 0 ? fmtMoney(effectiveAmount) : ""));
      tr.appendChild(el("td", "num positive", effectiveAmount > 0 ? fmtMoney(effectiveAmount) : ""));
      tr.appendChild(el("td", "num", fmtMoney(newBalance)));
      tr.appendChild(el("td", "col-ok", txn.reconciled || txn.title_id ? "✓" : ""));
      tr.appendChild(actionButtons([
        ...(!sessionOpen && !txn.title_id
          ? [{
              label: txn.reconciled ? "Desconciliar" : "Conciliar",
              onClick: async () => {
                try {
                  await call("set_reconciled", { transactionId: txn.id, reconciled: !txn.reconciled });
                  message(txn.reconciled ? "Lançamento desconciliado." : "Lançamento conciliado.");
                  await loadAll();
                } catch (err) { message(String(err), true); }
              },
            }]
          : []),
        { label: "Editar", onClick: () => editTransaction(txn) },
        ...(txn.title_id
          ? [{
              label: "Desfazer baixa",
              onClick: async () => {
                try {
                  await call("unsettle_transaction", { transactionId: txn.id });
                  message("Baixa desfeita.");
                  await loadAll();
                } catch (err) { message(String(err), true); }
              },
            }]
          : []),
        {
          label: "Excluir", danger: true,
          onClick: async (btn) => confirmStep(btn, async () => {
            try {
              await call("delete_transaction", { transactionId: txn.id });
              message("Lançamento excluído.");
              await loadAll();
            } catch (err) { message(String(err), true); }
          }),
        },
      ]));
      body.appendChild(tr);
    } else {
      const title = row.data;
      const remaining = Math.max(0, title.amount - (title.paid_amount || 0));
      const isPayable = title.type === "payable";
      const overdue = (title.status === "open" || title.status === "partial") && title.due_date < today;
      const tr = el("tr", overdue ? "row-muted" : "");
      if (sessionOpen) tr.appendChild(el("td", "col-ok", ""));
      tr.appendChild(el("td", "col-date", fmtDateBR(title.due_date)));
      const desc = el("td", "", title.description);
      const badge = el(
        "span",
        `status-badge status-${title.status}`,
        `${isPayable ? "A pagar" : "A receber"} · ${statusLabel(title.status)}`,
      );
      desc.appendChild(document.createTextNode(" "));
      desc.appendChild(badge);
      tr.appendChild(desc);
      const cat = title.category_id ? categoryById(title.category_id) : null;
      tr.appendChild(el("td", "", cat ? cat.name : "— sem categoria"));
      tr.appendChild(el("td", "num negative", isPayable ? fmtMoney(-remaining) : ""));
      tr.appendChild(el("td", "num positive", !isPayable ? fmtMoney(remaining) : ""));
      tr.appendChild(el("td", "num", "—"));
      tr.appendChild(el("td", "col-ok", title.status === "partial" ? "◐" : ""));
      tr.appendChild(actionButtons([
        { label: "Baixar", onClick: () => openSettle(title) },
        { label: "Editar", onClick: () => editTitle(title) },
        {
          label: "Excluir", danger: true,
          onClick: async (btn) => confirmStep(btn, async () => {
            try {
              await call("delete_title", { titleId: title.id });
              message("Título excluído.");
              await loadAll();
            } catch (err) { message(String(err), true); }
          }),
        },
      ]));
      body.appendChild(tr);
    }
  }
}

function statusLabel(status) {
  return { open: "Aberto", partial: "Parcial", paid: "Pago", cancelled: "Cancelado" }[status] || status;
}

function renderReports() {
  const totals = new Map();
  for (const txn of state.transactions) {
    if (txn.transfer_account_id) continue;
    if (txn.splits?.length) {
      for (const split of txn.splits) {
        totals.set(split.category_id, (totals.get(split.category_id) || 0) + Math.abs(split.amount));
      }
    } else if (txn.category_id) {
      totals.set(txn.category_id, (totals.get(txn.category_id) || 0) + Math.abs(txn.amount));
    }
  }
  const body = $("#reports-body");
  body.innerHTML = "";
  const rows = [...totals.entries()]
    .map(([id, total]) => ({ cat: categoryById(id), total }))
    .filter((r) => r.cat)
    .sort((a, b) => b.total - a.total);
  for (const row of rows) {
    const tr = el("tr");
    tr.appendChild(el("td", "", row.cat.name));
    tr.appendChild(el("td", "", row.cat.kind === "income" ? "Receita" : "Despesa"));
    tr.appendChild(el("td", "num", fmtMoney(row.total)));
    body.appendChild(tr);
  }
  if (!rows.length) {
    const tr = el("tr", "empty-row");
    const td = el("td", "", "Sem dados no período.");
    td.setAttribute("colspan", "3");
    tr.appendChild(td);
    body.appendChild(tr);
  }

  const aging = $("#aging-list");
  aging.innerHTML = "";
  const today = new Date(todayISO() + "T00:00:00");
  const labels = ["A vencer", "Vencido 1–30 dias", "Vencido 31–60 dias", "Vencido 61–90 dias", "Vencido há mais de 90 dias"];
  const buckets = labels.map(() => ({ count: 0, total: 0 }));
  for (const title of state.titles) {
    if (title.status !== "open" && title.status !== "partial") continue;
    const due = new Date(title.due_date + "T00:00:00");
    const days = Math.floor((today - due) / 86400000);
    const idx = days <= 0 ? 0 : days <= 30 ? 1 : days <= 60 ? 2 : days <= 90 ? 3 : 4;
    buckets[idx].count += 1;
    buckets[idx].total += Math.max(0, title.amount - (title.paid_amount || 0));
  }
  labels.forEach((label, i) => {
    const li = el("li");
    li.appendChild(el("span", "", `${label}: ${buckets[i].count} título(s)`));
    li.appendChild(el("span", "num", fmtMoney(buckets[i].total)));
    aging.appendChild(li);
  });
}

$("#reports-pdf")?.addEventListener("click", async () => {
  try {
    const path = await call("export_reports_pdf", { profileId: state.profileId });
    message(`PDF gerado em ${path}.`);
  } catch (err) {
    message(String(err), true);
  }
});

/* ================= formulários: contas ================= */

function setAccountConditionalFields() {
  const type = document.querySelector('#account-form [name="type"]')?.value;
  document.querySelector("#account-form .field-credit")?.classList.toggle("hidden", type !== "credit" && type !== "bank");
  document.querySelector("#account-form .field-loan")?.classList.toggle("hidden", type !== "loan");
}

function resetAccountForm() {
  const f = $("#account-form");
  f.reset();
  f.id.value = "";
  document.querySelector('#account-form [name="active"]').checked = true;
  $("#account-form-title").textContent = "Nova conta";
  $("#account-save").textContent = "Salvar conta";
  $("#account-cancel").hidden = true;
  setAccountConditionalFields();
}

function editAccount(account) {
  const f = $("#account-form");
  f.id.value = account.id;
  f.name.value = account.name;
  f.type.value = account.type;
  f.initial_balance.value = fmtInput(account.initial_balance || 0);
  f.credit_limit.value = fmtInput(account.credit_limit || 0);
  f.closing_day.value = account.closing_day ?? "";
  f.due_day.value = account.due_day ?? "";
  f.loan_monthly_rate.value = account.loan_monthly_rate || "0";
  f.loan_min_payment.value = fmtInput(account.loan_min_payment || 0);
  f.active.checked = Boolean(account.active);
  $("#account-form-title").textContent = `Editar conta — ${account.name}`;
  $("#account-save").textContent = "Salvar alterações";
  $("#account-cancel").hidden = false;
  setAccountConditionalFields();
  showView("contas");
  f.name.focus();
}

/* ================= formulários: categorias ================= */

function fillCategoryParentOptions(excludeId = null) {
  const kind = document.querySelector('#category-form [name="kind"]')?.value || null;
  fillSelect(
    document.querySelector('#category-form [name="parent_id"]'),
    categoryOptions({ kind, excludeId }),
  );
}

function resetCategoryForm(excludeId = null) {
  const f = $("#category-form");
  f.reset();
  f.id.value = "";
  fillCategoryParentOptions(excludeId);
  $("#category-form-title").textContent = "Nova categoria";
  $("#category-save").textContent = "Salvar categoria";
  $("#category-cancel").hidden = true;
}

function editCategory(cat) {
  const f = $("#category-form");
  f.id.value = cat.id;
  f.name.value = cat.name;
  f.kind.value = cat.kind;
  fillCategoryParentOptions(cat.id);
  f.parent_id.value = cat.parent_id ? String(cat.parent_id) : "";
  $("#category-form-title").textContent = `Editar categoria — ${cat.name}`;
  $("#category-save").textContent = "Salvar alterações";
  $("#category-cancel").hidden = false;
  showView("categorias");
  f.name.focus();
}

/* ================= formulários: lançamentos ================= */

function setTxnConditionalFields() {
  const entryMode = document.querySelector('#txn-form [name="entry_mode"]')?.value || "txn";
  const kind = document.querySelector('#txn-form [name="kind"]')?.value;
  const isTransfer = entryMode === "txn" && kind === "transfer";
  document.querySelector("#txn-form .field-category")?.classList.toggle("hidden", isTransfer);
  document.querySelector("#txn-form .field-transfer")?.classList.toggle("hidden", !isTransfer);
}

// Modo único de registro: Lançamento | A pagar | A receber (título).
function setEntryMode(mode) {
  const f = $("#txn-form");
  if (!f) return;
  f.entry_mode.value = mode;
  const isTitle = mode !== "txn";
  document.querySelector("#txn-form .field-kind")?.classList.toggle("hidden", isTitle);
  document.querySelector("#txn-form .field-doc")?.classList.toggle("hidden", isTitle);
  const dateLbl = document.querySelector("#txn-form .fld-date");
  if (dateLbl) dateLbl.textContent = isTitle ? "Vencimento" : "Data";
  const notesLbl = document.querySelector("#txn-form .fld-notes");
  if (notesLbl) notesLbl.textContent = "Observações";
  const accLbl = document.querySelector("#txn-form .fld-account");
  if (accLbl) accLbl.textContent = isTitle ? "Conta (opcional)" : "Conta";
  f.account_id.required = !isTitle;
  const hint = $("#entry-mode-hint");
  if (hint) {
    hint.textContent =
      mode === "payable"
        ? "Título a pagar — aparece no registro como agendado"
        : mode === "receivable"
          ? "Título a receber — aparece no registro como agendado"
          : "Movimentação da conta";
  }
  if (!f.id.value) $("#txn-save").textContent = isTitle ? "Agendar título" : "Lançar";
  setTxnConditionalFields();
}

function resetTxnForm() {
  const f = $("#txn-form");
  f.reset();
  f.id.value = "";
  f.edit_kind.value = "txn";
  delete f.dataset.paidAmount;
  delete f.dataset.status;
  delete f.dataset.paidDate;
  delete f.dataset.favorecido;
  delete f.dataset.favorecidoId;
  delete f.dataset.splitsJson;
  f.date.value = todayISO();
  $("#txn-save").textContent = "Lançar";
  $("#txn-cancel").hidden = true;
  setEntryMode("txn");
  syncTxnAccountWithRegister();
}

function syncTxnAccountWithRegister() {
  const selected = $("#register-account")?.value;
  const accountSelect = document.querySelector('#txn-form [name="account_id"]');
  if (selected && accountSelect && [...accountSelect.options].some((o) => o.value === selected)) {
    accountSelect.value = selected;
  }
}

function editTransaction(txn) {
  const f = $("#txn-form");
  f.id.value = txn.id;
  f.edit_kind.value = "txn";
  delete f.dataset.paidAmount;
  delete f.dataset.status;
  delete f.dataset.paidDate;
  delete f.dataset.favorecido;
  delete f.dataset.favorecidoId;
  // Preserva splits ao editar (nao ha editor de splits neste formulario):
  // sem isto, salvar zeraria a divisao silenciosamente.
  f.dataset.splitsJson = txn.splits?.length ? JSON.stringify(txn.splits) : "";
  setEntryMode("txn");
  f.date.value = txn.date;
  f.account_id.value = String(txn.account_id);
  f.description.value = txn.description;
  f.amount.value = fmtInput(Math.abs(txn.amount));
  f.notes.value = txn.notes || "";
  f.doc_issued.checked = Boolean(txn.doc_issued);
  if (txn.transfer_account_id) {
    f.kind.value = "transfer";
    f.transfer_account_id.value = String(txn.transfer_account_id);
  } else {
    f.kind.value = txn.amount < 0 ? "expense" : "income";
    f.category_id.value = txn.category_id ? String(txn.category_id) : "";
  }
  $("#txn-save").textContent = "Salvar alterações";
  $("#txn-cancel").hidden = false;
  setTxnConditionalFields();
  showView("extrato");
  f.description.focus();
}

function editTitle(title) {
  const f = $("#txn-form");
  f.id.value = title.id;
  f.edit_kind.value = "title";
  // Guarda o título atual para preservar paid_amount/status na edição.
  f.dataset.paidAmount = String(title.paid_amount || 0);
  f.dataset.status = title.status;
  f.dataset.paidDate = title.paid_date || "";
  f.dataset.favorecido = title.favorecido || "";
  f.dataset.favorecidoId = title.favorecido_id ? String(title.favorecido_id) : "";
  setEntryMode(title.type);
  f.date.value = title.due_date;
  f.account_id.value = title.account_id ? String(title.account_id) : "";
  f.description.value = title.description;
  f.amount.value = fmtInput(title.amount);
  f.category_id.value = title.category_id ? String(title.category_id) : "";
  f.notes.value = title.notes || "";
  $("#txn-save").textContent = "Salvar alterações";
  $("#txn-cancel").hidden = false;
  showView("extrato");
  f.description.focus();
}

function openSettle(title) {
  const f = $("#settle-form");
  f.title_id.value = title.id;
  f.title_type.value = title.type;
  f.title_account_id.value = title.account_id ? String(title.account_id) : "";
  f.title_category_id.value = title.category_id ? String(title.category_id) : "";
  f.title_description.value = title.description;
  f.title_remaining.value = String(Math.max(0, title.amount - (title.paid_amount || 0)));
  $("#settle-label").textContent = `— ${title.description} (saldo ${fmtMoney(Math.max(0, title.amount - (title.paid_amount || 0)))})`;
  f.account_id.value = title.account_id ? String(title.account_id) : (state.accounts[0]?.id ? String(state.accounts[0].id) : "");
  f.paid_date.value = todayISO();
  f.amount.value = fmtInput(Math.max(0, title.amount - (title.paid_amount || 0)));
  f.classList.remove("hidden");
  f.amount.focus();
}

/* ================= sugestões de preenchimento ================= */

// Dropdown próprio de sugestões (mouse e teclado), sobre o campo de descrição.
function setupSuggestions(input, box, getEntries, onApply) {
  if (!input || !box || !window.MoneySuggest) return;
  let highlighted = -1;
  let current = [];

  const hide = () => {
    box.classList.add("hidden");
    highlighted = -1;
  };

  const render = () => {
    current = window.MoneySuggest.suggestionsFor(input.value, getEntries());
    box.innerHTML = "";
    if (!current.length) {
      hide();
      return;
    }
    highlighted = Math.min(highlighted, current.length - 1);
    current.forEach((entry, idx) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = `suggest-item${idx === highlighted ? " is-active" : ""}`;
      const main = document.createElement("span");
      main.textContent = entry.description;
      const meta = document.createElement("span");
      meta.className = "suggest-meta";
      const parts = [];
      const cat = entry.category_id ? categoryById(entry.category_id) : null;
      const account = entry.account_id ? accountById(entry.account_id) : null;
      if (cat) parts.push(cat.name);
      if (account) parts.push(account.name);
      if (entry.count > 1) parts.push(`${entry.count} usos`);
      meta.textContent = parts.join(" · ");
      btn.append(main, meta);
      btn.addEventListener("pointerdown", (ev) => {
        ev.preventDefault();
        pick(entry);
      });
      box.appendChild(btn);
    });
    box.classList.remove("hidden");
  };

  const pick = (entry) => {
    input.value = entry.description;
    hide();
    onApply(entry);
  };

  input.addEventListener("input", () => {
    highlighted = -1;
    render();
  });
  input.addEventListener("focus", render);
  input.addEventListener("blur", () => setTimeout(hide, 120));
  input.addEventListener("keydown", (ev) => {
    if (ev.key === "ArrowDown" && current.length) {
      ev.preventDefault();
      highlighted = (highlighted + 1) % current.length;
      render();
    } else if (ev.key === "ArrowUp" && current.length) {
      ev.preventDefault();
      highlighted = (highlighted - 1 + current.length) % current.length;
      render();
    } else if (ev.key === "Enter" && highlighted >= 0 && current[highlighted]) {
      ev.preventDefault();
      pick(current[highlighted]);
    } else if (ev.key === "Escape") {
      hide();
    }
  });
}

// Ao escolher uma descrição conhecida, vincula categoria/conta/tipo anteriores.
function applyTxnSuggestion(entry) {
  const f = $("#txn-form");
  if (!f || !entry) return;
  if (entry.account_id) f.account_id.value = String(entry.account_id);
  if (entry.transfer_account_id) {
    f.kind.value = "transfer";
    f.transfer_account_id.value = String(entry.transfer_account_id);
  } else {
    f.kind.value = entry.amount !== null && entry.amount < 0 ? "expense" : "income";
    if (entry.category_id) f.category_id.value = String(entry.category_id);
  }
  f.doc_issued.checked = Boolean(entry.doc_issued);
  setTxnConditionalFields();
}

/* ================= eventos ================= */

document.querySelector('#account-form [name="type"]')?.addEventListener("change", setAccountConditionalFields);
document.querySelector('#txn-form [name="kind"]')?.addEventListener("change", setTxnConditionalFields);
document.querySelector('#profile-form [name="kind"]')?.addEventListener("change", setProfileKindFields);
$("#profile-cancel")?.addEventListener("click", resetProfileForm);
$("#register-account")?.addEventListener("change", () => {
  renderRegister();
  syncTxnAccountWithRegister();
});
$("#profile-select")?.addEventListener("change", async (ev) => {
  state.profileId = ev.target.value ? Number(ev.target.value) : null;
  await loadAll();
  if (document.querySelector('[data-view-panel="mei"]')?.classList.contains("is-active")) {
    await loadMei();
  }
  message("Perfil alterado.");
});

$("#account-cancel")?.addEventListener("click", resetAccountForm);
$("#category-cancel")?.addEventListener("click", () => resetCategoryForm());
$("#txn-cancel")?.addEventListener("click", resetTxnForm);
document.querySelector('#txn-form [name="entry_mode"]')?.addEventListener("change", (ev) => {
  setEntryMode(ev.target.value);
});
$("#register-filter")?.addEventListener("change", renderRegister);
$("#settle-cancel")?.addEventListener("click", () => $("#settle-form")?.classList.add("hidden"));

$("#account-form")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const f = ev.target;
  const account = {
    name: f.name.value.trim(),
    type: f.type.value,
    initial_balance: parseBRL(f.initial_balance.value),
    active: f.active.checked,
    credit_limit: parseBRL(f.credit_limit.value),
    closing_day: f.closing_day.value ? Number(f.closing_day.value) : null,
    due_day: f.due_day.value ? Number(f.due_day.value) : null,
    loan_monthly_rate: (f.loan_monthly_rate.value || "0").replace(",", "."),
    loan_min_payment: parseBRL(f.loan_min_payment.value),
  };
  if (Object.values(account).some((v) => typeof v === "number" && Number.isNaN(v))) {
    message("Confira os valores numéricos da conta.", true);
    return;
  }
  try {
    if (f.id.value) {
      await call("update_account", { accountId: Number(f.id.value), account });
      message("Conta atualizada.");
    } else {
      await call("create_account", { profileId: state.profileId, account });
      message("Conta criada.");
    }
    resetAccountForm();
    await loadAll();
  } catch (err) { message(String(err), true); }
});

$("#category-form")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const f = ev.target;
  const category = {
    name: f.name.value.trim(),
    kind: f.kind.value,
    parent_id: f.parent_id.value ? Number(f.parent_id.value) : null,
  };
  try {
    if (f.id.value) {
      await call("update_category", { categoryId: Number(f.id.value), category });
      message("Categoria atualizada.");
    } else {
      await call("create_category", { profileId: state.profileId, category });
      message("Categoria criada.");
    }
    resetCategoryForm();
    await loadAll();
  } catch (err) { message(String(err), true); }
});

document
  .querySelector('#category-form [name="kind"]')
  ?.addEventListener("change", () => {
    const idVal = document.querySelector('#category-form [name="id"]')?.value;
    fillCategoryParentOptions(idVal ? Number(idVal) : null);
  });

$("#profile-form")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const f = ev.target;
  const isBusiness = f.kind.value === "business";
  const payload = {
    name: f.name.value.trim(),
    kind: f.kind.value,
    annual_limit: isBusiness ? parseBRL(f.annual_limit.value) || 8_100_000 : 0,
    cnpj: isBusiness ? f.cnpj.value.trim() : "",
    legal_name: isBusiness ? f.legal_name.value.trim() : "",
    trade_name: isBusiness ? f.trade_name.value.trim() : "",
    opened_on: isBusiness ? f.opened_on.value : "",
    activities: isBusiness
      ? [...f.querySelectorAll('[name="activities"]:checked')].map((box) => box.value)
      : [],
  };
  try {
    if (f.id.value) {
      const updated = await call("update_profile", { profileId: Number(f.id.value), profile: payload });
      await loadProfiles();
      message(`Perfil “${updated.name}” atualizado.`);
    } else {
      const created = await call("create_profile", { profile: payload });
      state.profileId = created.id;
      await loadProfiles(); // atualiza seletor e grade com o perfil novo
      $("#profile-select").value = String(created.id);
      message(`Perfil “${created.name}” criado e ativado.`);
    }
    resetProfileForm();
    await loadAll();
  } catch (err) { message(String(err), true); }
});

$("#txn-form")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const f = ev.target;
  const rawAmount = Math.abs(parseBRL(f.amount.value));
  if (!Number.isFinite(rawAmount) || rawAmount <= 0) {
    message("Informe um valor maior que zero.", true);
    return;
  }
  // Modo título (a pagar/a receber): mesmo formulário, destino é o título.
  if (f.entry_mode.value !== "txn") {
    const title = {
      type: f.entry_mode.value,
      description: f.description.value.trim(),
      amount: rawAmount,
      due_date: f.date.value,
      status: f.dataset.status || "open",
      account_id: f.account_id.value ? Number(f.account_id.value) : null,
      category_id: f.category_id.value ? Number(f.category_id.value) : null,
      cost_center_id: null,
      notes: f.notes.value,
      paid_date: f.dataset.paidDate || "",
      paid_amount: Number(f.dataset.paidAmount || 0),
      favorecido: f.dataset.favorecido || "",
      favorecido_id: f.dataset.favorecidoId ? Number(f.dataset.favorecidoId) : null,
      updated_at: "",
    };
    try {
      if (f.id.value && f.edit_kind.value === "title") {
        await call("update_title", { titleId: Number(f.id.value), title });
        message("Título atualizado.");
      } else {
        await call("create_title", { profileId: state.profileId, title });
        message("Título agendado no extrato.");
      }
      resetTxnForm();
      await loadAll();
    } catch (err) { message(String(err), true); }
    return;
  }
  const kind = f.kind.value;
  let preservedSplits = [];
  if (f.id.value && f.dataset.splitsJson) {
    try {
      preservedSplits = JSON.parse(f.dataset.splitsJson);
    } catch {
      preservedSplits = [];
    }
  }
  const transaction = {
    date: f.date.value,
    account_id: Number(f.account_id.value),
    amount: kind === "income" ? rawAmount : -rawAmount,
    description: f.description.value.trim(),
    category_id:
      kind !== "transfer" && !preservedSplits.length && f.category_id.value
        ? Number(f.category_id.value)
        : null,
    transfer_account_id: kind === "transfer" ? Number(f.transfer_account_id.value) : null,
    cost_center_id: null,
    splits: preservedSplits,
    notes: f.notes.value,
    reconciled: false,
    doc_issued: f.doc_issued.checked,
    external_id: "",
    updated_at: "",
  };
  if (kind === "transfer" && (!transaction.transfer_account_id || transaction.transfer_account_id === transaction.account_id)) {
    message("Escolha a conta de destino (diferente da origem).", true);
    return;
  }
  try {
    if (f.id.value) {
      await call("update_transaction", { transactionId: Number(f.id.value), transaction });
      message("Lançamento atualizado.");
    } else {
      await call("create_transaction", { profileId: state.profileId, transaction });
      message("Lançamento criado.");
    }
    resetTxnForm();
    await loadAll();
  } catch (err) { message(String(err), true); }
});

$("#settle-form")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const f = ev.target;
  const amount = Math.abs(parseBRL(f.amount.value));
  if (!Number.isFinite(amount) || amount <= 0) {
    message("Informe o valor pago.", true);
    return;
  }
  const isPayable = f.title_type.value === "payable";
  const remaining = Number(f.title_remaining.value || 0);
  if (remaining > 0 && amount > remaining) {
    message(`O valor pago não pode exceder o saldo do título (${fmtMoney(remaining)}).`, true);
    return;
  }
  try {
    const created = await call("create_transaction", {
      profileId: state.profileId,
      transaction: {
        date: f.paid_date.value,
        account_id: Number(f.account_id.value),
        amount: isPayable ? -amount : amount,
        description: f.title_description.value,
        category_id: f.title_category_id.value ? Number(f.title_category_id.value) : null,
        transfer_account_id: null,
        cost_center_id: null,
        splits: [],
        notes: "",
        reconciled: false,
        doc_issued: false,
        external_id: "",
        updated_at: "",
      },
    });
    await call("settle_title", { titleId: Number(f.title_id.value), transactionId: created.id });
    message("Baixa registrada.");
    f.classList.add("hidden");
    await loadAll();
  } catch (err) { message(String(err), true); }
});

/* ================= orcamentos (quote) ================= */

function resetQuoteForm() {
  const f = $("#quote-form");
  if (!f) return;
  f.reset();
  f.id.value = "";
  f.issue_date.value = todayISO();
  f.due_date.value = todayISO();
  f.discount_amount.value = "0,00";
  state.quoteItems = [];
  const pdvSearch = $("#quote-search");
  if (pdvSearch) pdvSearch.value = "";
  const pdvQty = $("#quote-pdv-qty");
  if (pdvQty) pdvQty.value = "1";
  $("#quote-form-title").textContent = "Novo orçamento";
  const save = $("#quote-save");
  if (save) save.textContent = "Salvar orçamento";
  const cancel = $("#quote-cancel");
  if (cancel) cancel.hidden = true;
  renderQuoteItems();
  renderQuotePdvGrid();
}

function editQuote(quote) {
  const f = $("#quote-form");
  f.id.value = quote.id;
  f.favorecido_id.value = quote.favorecido_id ? String(quote.favorecido_id) : "";
  f.issue_date.value = quote.issue_date || todayISO();
  f.due_date.value = quote.due_date || todayISO();
  f.account_id.value = quote.account_id ? String(quote.account_id) : "";
  f.category_id.value = quote.category_id ? String(quote.category_id) : "";
  f.pix_key.value = quote.pix_key || "";
  f.discount_amount.value = fmtInput(quote.discount_amount || 0);
  f.notes.value = quote.notes || "";
  state.quoteItems = cartItemsFromInvoice(quote);
  $("#quote-form-title").textContent = `Editar orçamento #${quote.id}`;
  const save = $("#quote-save");
  if (save) save.textContent = "Salvar alterações";
  const cancel = $("#quote-cancel");
  if (cancel) cancel.hidden = false;
  renderQuoteItems();
  showView("orcamentos");
}

$("#quote-cancel")?.addEventListener("click", resetQuoteForm);

$("#quote-add-catalog")?.addEventListener("click", () => {
  const sel = $("#quote-catalog-item");
  const item = state.catalogItems.find((i) => i.id === Number(sel?.value));
  if (!item) {
    message("Escolha um item do catálogo.", true);
    return;
  }
  addCatalogItemToCart(item, $("#quote-catalog-qty")?.value || "1", "quote");
});

$("#quote-add-custom")?.addEventListener("click", () => {
  const desc = $("#quote-custom-desc")?.value.trim() || "";
  if (!desc) {
    message("Descreva o item avulso.", true);
    return;
  }
  const qtyText = $("#quote-custom-qty")?.value || "1";
  const price = parseBRL($("#quote-custom-price")?.value || "0");
  state.quoteItems.push({
    label: desc,
    qtyText,
    unit_price: Number.isFinite(price) ? price : 0,
    spec: {
      description: desc,
      qty: qtyText,
      unit_price: Number.isFinite(price) ? price : 0,
      kind: "custom",
      tax_code: $("#quote-custom-tax")?.value.trim() || "",
    },
  });
  renderQuoteItems();
});

$("#quote-add-time")?.addEventListener("click", () => {
  const sel = $("#quote-time-entry");
  const entry = state.timeEntries.find((e) => e.id === Number(sel?.value));
  if (!entry) {
    message("Escolha um apontamento não faturado.", true);
    return;
  }
  state.quoteItems.push({
    label: entry.description,
    qtyText: formatQtyMilli(entry.hours_milli),
    unit_price: entry.hourly_rate,
    spec: { time_entry_id: entry.id },
  });
  renderQuoteItems();
});

$("#quote-search")?.addEventListener("input", () => renderPdvGrid("quote"));

$("#quote-qty-plus")?.addEventListener("click", () => stepPdvQty($("#quote-pdv-qty"), 1000));
$("#quote-qty-minus")?.addEventListener("click", () => stepPdvQty($("#quote-pdv-qty"), -1000));

document
  .querySelector('#quote-form [name="discount_amount"]')
  ?.addEventListener("input", () => renderCart("quote"));

$("#quote-save")?.addEventListener("click", async () => {
  const f = $("#quote-form");
  if (!f) return;
  if (!state.quoteItems.length && !f.id.value) {
    message("Adicione pelo menos um item.", true);
    return;
  }
  if (!f.favorecido_id.value) {
    message("Escolha o cliente.", true);
    return;
  }
  const discountAmount = parseBRL(f.discount_amount.value);
  if (!Number.isFinite(discountAmount) || discountAmount < 0) {
    message("Confira o desconto.", true);
    return;
  }
  const header = {
    favorecido_id: Number(f.favorecido_id.value),
    issue_date: f.issue_date.value,
    due_date: f.due_date.value,
    account_id: f.account_id.value ? Number(f.account_id.value) : null,
    category_id: f.category_id.value ? Number(f.category_id.value) : null,
    cost_center_id: null,
    notes: f.notes.value,
    pix_key: f.pix_key.value.trim(),
    discount_amount: discountAmount,
    doc_kind: "quote",
  };
  try {
    if (f.id.value) {
      await call("update_invoice_header", { invoiceId: Number(f.id.value), header });
      message("Orçamento atualizado (itens são mantidos).");
    } else {
      await call("create_invoice", {
        profileId: state.profileId,
        header,
        items: state.quoteItems.map((item) => item.spec),
      });
      message("Orçamento salvo — nenhum estoque foi baixado.");
    }
    resetQuoteForm();
    await loadAll();
    showView("orcamentos");
  } catch (err) {
    message(String(err), true);
  }
});

/* ================= importação de extratos ================= */

function renderImportPreview(transactions) {
  const body = $("#import-body");
  body.innerHTML = "";
  transactions.forEach((item, idx) => {
    const tr = el("tr", item.duplicate ? "row-muted" : "");
    tr.appendChild(el("td", "col-date", fmtDateBR(item.date)));
    tr.appendChild(el("td", "", item.description));
    tr.appendChild(el("td", `num ${item.amount < 0 ? "negative" : "positive"}`, fmtMoney(item.amount)));
    const catCell = el("td");
    const select = el("select", "import-cat");
    select.dataset.index = String(idx);
    select.disabled = item.duplicate;
    const blank = el("option", "", "— sem categoria —");
    blank.value = "";
    select.appendChild(blank);
    for (const cat of state.categories) {
      const opt = el("option", "", cat.name);
      opt.value = cat.id;
      select.appendChild(opt);
    }
    if (item.suggested_category_id) select.value = String(item.suggested_category_id);
    catCell.appendChild(select);
    tr.appendChild(catCell);
    const statusCell = el("td", "", item.duplicate ? "Já existe" : "Novo");
    statusCell.className = item.duplicate ? "duplicate-badge" : "new-badge";
    tr.appendChild(statusCell);
    body.appendChild(tr);
  });
}

function clearImportPreview(clearForm = false) {
  state.pendingImport = [];
  $("#import-preview")?.classList.add("hidden");
  const body = $("#import-body");
  if (body) body.innerHTML = "";
  const summary = $("#import-summary");
  if (summary) summary.textContent = "";
  if (clearForm) {
    // Remove o arquivo/texto do formulário para a próxima importação não
    // reutilizar o conteúdo anterior em cache (input file/text).
    // form.reset() não basta: restaura o valor inicial do HTML, mas o
    // texto digitado/colado foi definido direto em .value.
    const form = $("#import-form");
    if (form) {
      const accountId =
        document.querySelector('#import-form [name="account_id"]')?.value || "";
      form.reset();
      const account = document.querySelector('#import-form [name="account_id"]');
      if (account && accountId) account.value = accountId;
      const file = document.querySelector('#import-form [name="file"]');
      if (file) file.value = "";
      const content = document.querySelector('#import-form [name="content"]');
      if (content) content.value = "";
    }
  }
}

document.querySelector('#import-form [name="file"]')?.addEventListener("change", async (ev) => {
  const file = ev.target.files?.[0];
  if (!file) return;
  try {
    const text = await file.text();
    const textarea = document.querySelector('#import-form [name="content"]');
    if (textarea) textarea.value = text.toUpperCase();
    message(`Arquivo ${file.name} carregado (${text.length} caracteres).`);
  } catch (err) {
    message(`Não foi possível ler o arquivo: ${err}`, true);
  }
});

$("#import-form")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const f = ev.target;
  const file = f.file.files?.[0];
  let content = f.content.value;
  let filename = "extrato.txt";
  if (file) {
    content = await file.text();
    filename = file.name;
  }
  if (!content.trim()) {
    message("Envie um arquivo ou cole o texto do extrato.", true);
    return;
  }
  try {
    const preview = await call("preview_import", {
      profileId: state.profileId,
      accountId: f.account_id.value ? Number(f.account_id.value) : null,
      content,
      filename,
    });
    state.pendingImport = preview.transactions;
    $("#import-summary").textContent =
      `${preview.count} lançamento(s) no arquivo · ${preview.skipped_duplicates} já existente(s) serão ignorados.`;
    renderImportPreview(preview.transactions);
    $("#import-preview").classList.remove("hidden");
    message("Pré-visualização pronta — confira as categorias e importe.");
  } catch (err) {
    message(String(err), true);
  }
});

$("#import-cancel")?.addEventListener("click", () => {
  clearImportPreview(true);
  message("Pré-visualização limpa.");
});

$("#import-commit")?.addEventListener("click", async () => {
  const accountId = document.querySelector('#import-form [name="account_id"]')?.value;
  if (!accountId) {
    message("Escolha a conta de destino.", true);
    return;
  }
  const items = state.pendingImport
    .filter((item) => !item.duplicate)
    .map((item, idx) => {
      const select = document.querySelector(`.import-cat[data-index="${state.pendingImport.indexOf(item)}"]`);
      return {
        date: item.date,
        amount: item.amount,
        description: item.description,
        external_id: item.external_id || "",
        category_id: select?.value ? Number(select.value) : (item.suggested_category_id ?? null),
      };
    });
  if (!items.length) {
    message("Nada novo para importar.", true);
    clearImportPreview(true);
    return;
  }
  try {
    const result = await call("commit_import", {
      profileId: state.profileId,
      accountId: Number(accountId),
      items,
    });
    message(`Importação concluída: ${result.imported} importado(s), ${result.skipped} ignorado(s).`);
    clearImportPreview(true);
    await loadAll();
    showView("extrato");
  } catch (err) {
    message(String(err), true);
  }
});

/* ================= importação de NF-e do fornecedor ================= */

function clearNfePreview() {
  state.pendingNfe = null;
  state.pendingNfeContent = "";
  $("#nfe-preview")?.classList.add("hidden");
  const itemsBody = $("#nfe-items-body");
  if (itemsBody) itemsBody.innerHTML = "";
  const dupsBody = $("#nfe-dups-body");
  if (dupsBody) dupsBody.innerHTML = "";
  const warnings = $("#nfe-warnings");
  if (warnings) {
    warnings.innerHTML = "";
    warnings.classList.add("hidden");
  }
}

function renderNfePreview(preview) {
  const nfe = preview.nfe;
  const dupNote = preview.duplicate ? " · NF-e já importada (chave duplicada)" : "";
  $("#nfe-summary").textContent =
    `NF-e ${nfe.number}/${nfe.series} (mod. ${nfe.model || "55"}) · emissão ${fmtDateBR(nfe.emit_date)} · ` +
    `${nfe.emitter_name}${nfe.emitter_document ? ` (${nfe.emitter_document})` : ""} · total ${fmtMoney(nfe.total)}${dupNote}`;

  const warningsBox = $("#nfe-warnings");
  warningsBox.innerHTML = "";
  for (const warning of preview.warnings || []) {
    warningsBox.appendChild(el("li", "", warning));
  }
  warningsBox.classList.toggle("hidden", !(preview.warnings || []).length);

  const itemsBody = $("#nfe-items-body");
  itemsBody.innerHTML = "";
  for (const item of nfe.items) {
    const tr = el("tr");
    tr.appendChild(el("td", "", item.code || "—"));
    tr.appendChild(el("td", "", item.description));
    tr.appendChild(el("td", "", `${item.ncm || "—"} · ${item.cfop || "—"}`));
    tr.appendChild(el("td", "num", formatQtyMilli(item.qty_milli)));
    tr.appendChild(el("td", "num", fmtMoney(item.unit_price)));
    tr.appendChild(el("td", "num", fmtMoney(item.total)));
    itemsBody.appendChild(tr);
  }

  $("#nfe-totals").textContent =
    `Produtos ${fmtMoney(nfe.products_total)} · ICMS ${fmtMoney(nfe.icms_total)} · IPI ${fmtMoney(nfe.ipi_total)} · ` +
    `PIS ${fmtMoney(nfe.pis_total)} · COFINS ${fmtMoney(nfe.cofins_total)} · desconto ${fmtMoney(nfe.discount)} · frete ${fmtMoney(nfe.freight)}`;

  const dupsBody = $("#nfe-dups-body");
  dupsBody.innerHTML = "";
  if (nfe.duplicates?.length) {
    for (const dup of nfe.duplicates) {
      const tr = el("tr");
      tr.appendChild(el("td", "", dup.number || "—"));
      tr.appendChild(el("td", "col-date", fmtDateBR(dup.due_date)));
      tr.appendChild(el("td", "num", fmtMoney(dup.amount)));
      dupsBody.appendChild(tr);
    }
  } else {
    const tr = el("tr");
    tr.appendChild(el("td", "", "Título único (XML sem duplicatas)"));
    tr.appendChild(el("td", "col-date", fmtDateBR(nfe.emit_date)));
    tr.appendChild(el("td", "num", fmtMoney(nfe.total)));
    dupsBody.appendChild(tr);
  }

  const commitBtn = $("#nfe-commit");
  if (commitBtn) commitBtn.disabled = Boolean(preview.duplicate);
}

document.querySelector('#nfe-import-form [name="file"]')?.addEventListener("change", (ev) => {
  const file = ev.target.files?.[0];
  if (file) message(`Arquivo ${file.name} selecionado — clique em Pré-visualizar NF-e.`);
});

$("#nfe-import-form")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const f = ev.target;
  let content = f.content.value;
  const file = f.file.files?.[0];
  if (file) {
    try {
      content = await file.text();
    } catch (err) {
      message(`Não foi possível ler o arquivo: ${err}`, true);
      return;
    }
  }
  if (!content.trim()) {
    message("Envie o arquivo XML da NF-e ou cole o conteúdo do XML.", true);
    return;
  }
  try {
    const preview = await call("preview_nfe_import", {
      profileId: state.profileId,
      content,
    });
    state.pendingNfe = preview;
    state.pendingNfeContent = content;
    renderNfePreview(preview);
    $("#nfe-preview").classList.remove("hidden");
    message(
      preview.duplicate
        ? "Esta NF-e já foi importada (chave duplicada) — importação bloqueada."
        : "Pré-visualização da NF-e pronta — confira e importe.",
      preview.duplicate,
    );
  } catch (err) {
    message(String(err), true);
  }
});

$("#nfe-cancel")?.addEventListener("click", () => {
  clearNfePreview();
  message("Pré-visualização limpa.");
});

$("#nfe-commit")?.addEventListener("click", async () => {
  if (!state.pendingNfe || state.pendingNfe.duplicate) {
    message("Nada para importar — pré-visualize a NF-e primeiro.", true);
    return;
  }
  const f = $("#nfe-import-form");
  try {
    const result = await call("commit_nfe_import", {
      profileId: state.profileId,
      content: state.pendingNfeContent,
      accountId: f.account_id.value ? Number(f.account_id.value) : null,
      categoryId: f.category_id.value ? Number(f.category_id.value) : null,
      importItems: Boolean(f.import_items.checked),
    });
    message(
      `NF-e importada: ${result.favorecido_created ? "fornecedor cadastrado" : "fornecedor existente"}, ` +
        `${result.titles_created} título(s) a pagar (${fmtMoney(result.total_cents)}), ` +
        `${result.items_created} item(ns) criado(s) no catálogo e ${result.items_updated} atualizado(s).`,
    );
    clearNfePreview();
    await loadAll();
    showView("extrato");
  } catch (err) {
    message(String(err), true);
  }
});

/* ================= cartoes de credito ================= */

async function loadCards() {
  try {
    state.cardInvoices = await call("list_card_invoices", { profileId: state.profileId });
  } catch {
    state.cardInvoices = [];
  }
  fillCardSelects();
  renderCards();
}

function fillCardSelects() {
  const creditAccounts = state.accounts.filter((a) => a.type === "credit");
  fillSelect(
    document.querySelector("#card-filter"),
    [
      { value: "", label: "Todos os cartões" },
      ...creditAccounts.map((a) => ({ value: a.id, label: a.name })),
    ],
    { selected: state.cardFilter },
  );
  fillSelect(
    document.querySelector('#card-purchase-form [name="account_id"]'),
    creditAccounts.map((a) => ({
      value: a.id,
      label: a.credit_limit ? `${a.name} — limite ${fmtMoney(a.credit_limit)}` : a.name,
    })),
    { emptyLabel: "— escolher —" },
  );
  fillSelect(
    document.querySelector('#card-purchase-form [name="category_id"]'),
    categoryOptions({ kind: "expense" }),
  );
  const bankAccounts = state.accounts.filter((a) => a.type !== "credit");
  fillSelect(
    document.querySelector('#card-pay-form [name="bank_account_id"]'),
    bankAccounts.map((a) => ({ value: a.id, label: a.name })),
    { emptyLabel: "— escolher —" },
  );
}

const CARD_STATUS_LABELS = { open: "Aberta", closed: "Fechada", paid: "Paga" };

function renderCards() {
  const summariesBox = $("#card-summaries");
  const creditAccounts = state.accounts.filter((a) => a.type === "credit");
  if (summariesBox) {
    if (!creditAccounts.length) {
      summariesBox.textContent =
        "Nenhuma conta do tipo Cartão de crédito — crie uma em Contas (com limite, dia de fechamento e vencimento).";
    } else {
      summariesBox.textContent = creditAccounts
        .map((acc) => {
          const committed = state.cardInvoices
            .filter((inv) => inv.account_id === acc.id)
            .reduce((sum, inv) => sum + inv.remaining_amount, 0);
          const available = acc.credit_limit > 0 ? acc.credit_limit - committed : null;
          return `${acc.name}: comprometido ${fmtMoney(committed)}${
            available !== null ? ` · disponível ${fmtMoney(available)}` : ""
          }`;
        })
        .join("  |  ");
    }
  }

  const visibleInvoices = state.cardInvoices.filter(
    (inv) => !state.cardFilter || inv.account_id === Number(state.cardFilter),
  );
  const body = $("#card-invoices-body");
  if (!body) return;
  body.innerHTML = "";
  if (!visibleInvoices.length) {
    const tr = el("tr", "empty-row");
    const td = el(
      "td",
      "",
      state.cardInvoices.length
        ? "Nenhuma fatura para este cartão."
        : "Nenhuma fatura de cartão ainda — lance uma compra no cartão.",
    );
    td.setAttribute("colspan", "8");
    tr.appendChild(td);
    body.appendChild(tr);
  }
  for (const inv of visibleInvoices) {
    const tr = el("tr");
    tr.appendChild(el("td", "", inv.account_name));
    tr.appendChild(
      el("td", "col-date", `${fmtDateBR(inv.period_start)} → ${fmtDateBR(inv.period_end)}`),
    );
    tr.appendChild(el("td", "col-date", fmtDateBR(inv.due_date)));
    tr.appendChild(el("td", "num", fmtMoney(inv.total_amount)));
    tr.appendChild(el("td", "num", fmtMoney(inv.paid_amount)));
    tr.appendChild(el("td", "num", fmtMoney(inv.remaining_amount)));
    const statusText = `${CARD_STATUS_LABELS[inv.status] || inv.status}${inv.overdue ? " · vencida" : ""}`;
    tr.appendChild(el("td", inv.overdue ? "card-overdue" : "", statusText));
    tr.appendChild(
      actionButtons([{ label: "Detalhes", onClick: () => renderCardDetail(inv) }]),
    );
    body.appendChild(tr);
  }

  fillSelect(
    document.querySelector('#card-pay-form [name="invoice_id"]'),
    visibleInvoices
      .filter((inv) => inv.remaining_amount > 0)
      .map((inv) => ({
        value: inv.id,
        label: `#${inv.id} — ${inv.account_name} · vence ${fmtDateBR(inv.due_date)} · restante ${fmtMoney(inv.remaining_amount)}`,
      })),
    { emptyLabel: "— escolher —" },
  );
}

function renderCardDetail(inv) {
  const box = $("#card-invoice-detail");
  if (!box) return;
  $("#card-detail-title").textContent =
    `Fatura #${inv.id} — ${inv.account_name} · período ${fmtDateBR(inv.period_start)} a ${fmtDateBR(inv.period_end)} · vencimento ${fmtDateBR(inv.due_date)}`;
  const body = $("#card-titles-body");
  body.innerHTML = "";
  for (const title of inv.titles) {
    const tr = el("tr");
    tr.appendChild(el("td", "", title.description));
    tr.appendChild(
      el("td", "", title.installment_total > 1 ? `${title.installment_no}/${title.installment_total}` : "—"),
    );
    tr.appendChild(el("td", "col-date", fmtDateBR(title.due_date)));
    tr.appendChild(el("td", "num", fmtMoney(title.amount)));
    tr.appendChild(el("td", "num", fmtMoney(title.paid_amount)));
    tr.appendChild(el("td", "num", fmtMoney(title.remaining)));
    tr.appendChild(el("td", "", statusLabel(title.status)));
    body.appendChild(tr);
  }
  box.classList.remove("hidden");
}

$("#card-purchase-form")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const f = ev.target;
  const amountCents = parseBRL(f.amount.value);
  if (!Number.isFinite(amountCents) || amountCents <= 0) {
    message("Informe o valor da compra.", true);
    return;
  }
  try {
    await call("create_card_purchase", {
      profileId: state.profileId,
      purchase: {
        account_id: Number(f.account_id.value),
        date: f.date.value,
        description: f.description.value.trim(),
        amount_cents: amountCents,
        installments: Number(f.installments.value || 1),
        category_id: f.category_id.value ? Number(f.category_id.value) : null,
      },
    });
    message("Compra lançada no cartão — parcelas nas faturas correspondentes.");
    const accountId = f.account_id.value;
    f.reset();
    f.account_id.value = accountId;
    f.date.value = todayISO();
    f.installments.value = 1;
    await loadAll();
  } catch (err) {
    message(String(err), true);
  }
});

async function refreshCardPayTransactions() {
  const f = $("#card-pay-form");
  if (!f || f.source_mode.value !== "existing") return;
  const select = f.transaction_id;
  if (!f.bank_account_id.value) {
    fillSelect(select, [], { emptyLabel: "— escolha a conta primeiro —" });
    return;
  }
  try {
    const txns = await call("list_unlinked_transactions", {
      profileId: state.profileId,
      accountId: Number(f.bank_account_id.value),
    });
    fillSelect(
      select,
      txns.map((t) => ({
        value: t.id,
        label: `${fmtDateBR(t.date)} · ${t.description} · ${fmtMoney(t.amount)}`,
      })),
      { emptyLabel: "— escolher lançamento —" },
    );
  } catch {
    fillSelect(select, [], { emptyLabel: "— escolher lançamento —" });
  }
}

function syncCardPayMode() {
  const f = $("#card-pay-form");
  if (!f) return;
  const existing = f.source_mode.value === "existing";
  $("#card-pay-date-wrap")?.classList.toggle("hidden", existing);
  $("#card-pay-txn-wrap")?.classList.toggle("hidden", !existing);
  f.paid_date.required = !existing;
  f.paid_date.disabled = existing;
  f.transaction_id.required = existing;
  if (existing) refreshCardPayTransactions();
}

document
  .querySelector('#card-pay-form [name="source_mode"]')
  ?.addEventListener("change", syncCardPayMode);
document
  .querySelector('#card-pay-form [name="bank_account_id"]')
  ?.addEventListener("change", refreshCardPayTransactions);

$("#card-pay-form")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const f = ev.target;
  try {
    let summary;
    if (f.source_mode.value === "existing") {
      if (!f.transaction_id.value) {
        message("Escolha o lançamento já existente na conta.", true);
        return;
      }
      summary = await call("pay_card_invoice_with_transaction", {
        invoiceId: Number(f.invoice_id.value),
        transactionId: Number(f.transaction_id.value),
      });
      message(
        `Fatura #${summary.id} paga com o lançamento existente (${fmtMoney(summary.total_amount)} no total da fatura).`,
      );
    } else {
      summary = await call("pay_card_invoice", {
        invoiceId: Number(f.invoice_id.value),
        bankAccountId: Number(f.bank_account_id.value),
        paidDate: f.paid_date.value || null,
      });
      message(
        `Fatura #${summary.id} paga: ${fmtMoney(summary.total_amount)} baixado da conta de origem.`,
      );
    }
    await loadAll();
  } catch (err) {
    message(String(err), true);
  }
});

$("#card-filter")?.addEventListener("change", (ev) => {
  state.cardFilter = ev.target.value || "";
  renderCards();
});

/* ================= investimentos ================= */

const ASSET_CLASS_LABELS = {
  stock: "Ação",
  fii: "FII",
  etf: "ETF",
  bdr: "BDR",
  crypto: "Criptomoeda",
  option: "Opção",
  treasury: "Tesouro Direto",
  cdb: "CDB",
  lci: "LCI",
  lca: "LCA",
};

const EVENT_TYPE_LABELS = {
  buy: "Compra",
  sell: "Venda",
  dividend: "Dividendo",
  jcp: "JCP",
  split: "Desdobramento",
  expire: "Vencimento",
};

/* ================= gráfico de payoff das opções (Início) ================= */

let payoffHidden = new Set();

async function loadPayoffChart() {
  try {
    state.payoffPoints = await call("option_payoff_data", { profileId: state.profileId });
  } catch {
    state.payoffPoints = [];
  }
  renderPayoffChart();
}

function payoffAt(point, spotCents) {
  const intrinsic =
    point.option_type === "put"
      ? Math.max(point.strike_cents - spotCents, 0)
      : Math.max(spotCents - point.strike_cents, 0);
  return (intrinsic - point.avg_premium_cents) * (point.qty_milli / 1000);
}

function renderPayoffChart(hoverSpot = null) {
  const panel = $("#payoff-panel");
  const canvas = $("#payoff-chart");
  if (!panel || !canvas) return;
  const points = state.payoffPoints || [];
  if (!points.length) {
    panel.classList.add("hidden");
    return;
  }
  panel.classList.remove("hidden");
  const colors = ["#2f9e77", "#d6455b", "#3d7bd6", "#e8a13a", "#9b59d6", "#19b3b1", "#e06ba8", "#7ac74f"];
  const series = points.map((p, i) => ({
    ...p,
    color: colors[i % colors.length],
    spot: p.spot_cents ?? p.strike_cents,
  }));
  const visible = series.filter((s) => !payoffHidden.has(s.ticker));

  const legend = $("#payoff-legend");
  if (legend) {
    legend.innerHTML = "";
    for (const s of series) {
      const btn = el("button", `btn-link payoff-legend-item${payoffHidden.has(s.ticker) ? " danger" : ""}`, "");
      const dot = el("span", "", "● ");
      dot.style.color = s.color;
      btn.appendChild(dot);
      btn.appendChild(
        document.createTextNode(
          `${s.ticker} ${s.option_type.toUpperCase()} ${s.underlying} · strike ${fmtMoney(s.strike_cents)} · venc ${fmtDateBR(s.expiry_date)}${payoffHidden.has(s.ticker) ? " (oculto)" : ""}`,
        ),
      );
      btn.addEventListener("click", () => {
        if (payoffHidden.has(s.ticker)) payoffHidden.delete(s.ticker);
        else payoffHidden.add(s.ticker);
        renderPayoffChart();
      });
      legend.appendChild(btn);
    }
  }

  let minSpot = Infinity;
  let maxSpot = 0;
  for (const s of series) {
    minSpot = Math.min(minSpot, s.strike_cents * 0.5, s.spot * 0.7);
    maxSpot = Math.max(maxSpot, s.strike_cents * 1.5, s.spot * 1.3);
  }
  if (!Number.isFinite(minSpot) || maxSpot <= minSpot) {
    minSpot = 0;
    maxSpot = 10000;
  }
  const N = 120;
  let minY = 0;
  let maxY = 0;
  const sampled = visible.map((s) => {
    const pts = [];
    for (let i = 0; i <= N; i++) {
      const x = minSpot + ((maxSpot - minSpot) * i) / N;
      const y = payoffAt(s, x);
      pts.push([x, y]);
      if (y < minY) minY = y;
      if (y > maxY) maxY = y;
    }
    return { s, pts };
  });
  const pad = (maxY - minY) * 0.12 || 10000;
  minY -= pad;
  maxY += pad;

  const cssW = canvas.clientWidth || 800;
  const cssH = 260;
  const dpr = window.devicePixelRatio || 1;
  canvas.width = Math.round(cssW * dpr);
  canvas.height = Math.round(cssH * dpr);
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, cssW, cssH);
  const L = 76;
  const R = 14;
  const T = 14;
  const B = 30;
  const W = cssW - L - R;
  const H = cssH - T - B;
  const X = (v) => L + ((v - minSpot) / (maxSpot - minSpot)) * W;
  const Y = (v) => T + ((maxY - v) / (maxY - minY)) * H;
  ctx.font = "11px sans-serif";

  // Grade horizontal + zero em destaque.
  for (let i = 0; i <= 4; i++) {
    const val = minY + ((maxY - minY) * i) / 4;
    ctx.strokeStyle = val === 0 ? "rgba(140,160,140,0.9)" : "rgba(140,160,140,0.35)";
    ctx.lineWidth = val === 0 ? 1.4 : 1;
    ctx.beginPath();
    ctx.moveTo(L, Y(val));
    ctx.lineTo(L + W, Y(val));
    ctx.stroke();
    ctx.fillStyle = "#7d927d";
    ctx.fillText(fmtBRL(Math.round(val)), 6, Y(val) + 4);
  }
  // Strikes (tracejado).
  ctx.setLineDash([4, 4]);
  ctx.strokeStyle = "rgba(140,160,140,0.55)";
  for (const strike of [...new Set(visible.map((s) => s.strike_cents))]) {
    ctx.beginPath();
    ctx.moveTo(X(strike), T);
    ctx.lineTo(X(strike), T + H);
    ctx.stroke();
  }
  ctx.setLineDash([]);
  // Curvas.
  for (const { s, pts } of sampled) {
    ctx.strokeStyle = s.color;
    ctx.lineWidth = 2;
    ctx.beginPath();
    pts.forEach(([x, y], i) => {
      if (i === 0) ctx.moveTo(X(x), Y(y));
      else ctx.lineTo(X(x), Y(y));
    });
    ctx.stroke();
  }
  const drawDot = (x, y, color) => {
    ctx.fillStyle = color;
    ctx.beginPath();
    ctx.arc(X(x), Y(y), 3.5, 0, Math.PI * 2);
    ctx.fill();
  };
  for (const s of visible) drawDot(s.spot, payoffAt(s, s.spot), s.color);
  if (hoverSpot !== null && hoverSpot >= minSpot && hoverSpot <= maxSpot) {
    ctx.strokeStyle = "rgba(230,239,226,0.65)";
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(X(hoverSpot), T);
    ctx.lineTo(X(hoverSpot), T + H);
    ctx.stroke();
    for (const s of visible) drawDot(hoverSpot, payoffAt(s, hoverSpot), s.color);
  }
  ctx.fillStyle = "#7d927d";
  ctx.fillText(fmtBRL(Math.round(minSpot)), L, cssH - 8);
  const maxLabel = fmtBRL(Math.round(maxSpot));
  ctx.fillText(maxLabel, L + W - ctx.measureText(maxLabel).width, cssH - 8);

  canvas.onmousemove = (ev) => {
    const rect = canvas.getBoundingClientRect();
    const x = ev.clientX - rect.left;
    if (x < L || x > L + W) {
      const tip = $("#payoff-tooltip");
      if (tip) tip.textContent = "";
      return;
    }
    const spot = minSpot + ((x - L) / W) * (maxSpot - minSpot);
    renderPayoffChart(spot);
    const tip = $("#payoff-tooltip");
    if (tip) {
      tip.textContent =
        `${fmtMoney(Math.round(spot))} · ` +
        visible.map((s) => `${s.ticker}: ${fmtMoney(Math.round(payoffAt(s, spot)))}`).join(" · ");
    }
  };
  canvas.onmouseleave = () => {
    const tip = $("#payoff-tooltip");
    if (tip) tip.textContent = "";
    renderPayoffChart();
  };
}

async function loadInvestments() {
  try {
    state.portfolio = await call("investment_portfolio", { profileId: state.profileId });
  } catch {
    state.portfolio = null;
  }
  try {
    state.investmentAssets = await call("list_investment_assets", {
      profileId: state.profileId,
      activeOnly: false,
    });
  } catch {
    state.investmentAssets = [];
  }
  fillInvestmentSelects();
  renderInvestments();
  if (state.selectedAssetId) {
    await loadInvestmentEvents(state.selectedAssetId);
  }
}

function fillInvestmentSelects() {
  fillSelect(
    document.querySelector('#investment-event-form [name="asset_id"]'),
    state.investmentAssets.map((a) => ({
      value: a.id,
      label: `${a.ticker}${a.name ? ` — ${a.name}` : ""}`,
    })),
    { emptyLabel: "— escolher —" },
  );
}

function renderInvestments() {
  const portfolio = state.portfolio;
  const setText = (selector, value) => {
    const node = $(selector);
    if (node) node.textContent = value;
  };
  if (!portfolio || !portfolio.positions.length) {
    setText("#inv-total-cost", "—");
    setText("#inv-total-market", "—");
    setText("#inv-total-unrealized", "—");
    setText("#inv-total-gains", "—");
    const allocation = $("#investment-allocation");
    if (allocation) allocation.textContent = "";
  } else {
    setText("#inv-total-cost", fmtMoney(portfolio.total_cost_cents));
    setText("#inv-total-market", fmtMoney(portfolio.total_market_cents));
    setText("#inv-total-unrealized", fmtMoney(portfolio.total_unrealized_cents));
    setText(
      "#inv-total-gains",
      fmtMoney(portfolio.total_realized_cents + portfolio.total_income_cents),
    );
    const allocation = $("#investment-allocation");
    if (allocation) {
      const totalMarket = portfolio.total_market_cents;
      allocation.textContent = portfolio.allocation.length
        ? "Alocação (valor de mercado conhecido): " +
          portfolio.allocation
            .map((line) => {
              const pct =
                totalMarket > 0
                  ? ((line.market_value_cents * 100) / totalMarket).toFixed(1).replace(".", ",")
                  : "0,0";
              return `${ASSET_CLASS_LABELS[line.asset_class] || line.asset_class} ${fmtMoney(line.market_value_cents)} (${pct}%)`;
            })
            .join(" · ")
        : "";
    }
  }

  const body = $("#investment-positions-body");
  if (!body) return;
  body.innerHTML = "";
  const positions = portfolio?.positions || [];
  if (!positions.length) {
    const tr = el("tr", "empty-row");
    const td = el("td", "", "Nenhum ativo cadastrado.");
    td.setAttribute("colspan", "10");
    tr.appendChild(td);
    body.appendChild(tr);
    return;
  }
  for (const pos of positions) {
    const asset = state.investmentAssets.find((a) => a.id === pos.asset_id);
    const tr = el("tr");
    const tickerCell = el(
      "td",
      "",
      `${pos.ticker}${pos.name ? ` — ${pos.name}` : ""}`,
    );
    if (pos.option_type && pos.asset_class === "option") {
      const expired =
        pos.expiry_date && pos.expiry_date < todayISO() && pos.qty_milli > 0;
      tickerCell.appendChild(el("br"));
      tickerCell.appendChild(
        el(
          "span",
          "muted",
          `${pos.option_type.toUpperCase()} · ${pos.underlying_ticker} · strike ${fmtMoney(pos.strike_price_cents)} · venc ${fmtDateBR(pos.expiry_date)}${expired ? " · vencida" : ""}`,
        ),
      );
    }
    tr.appendChild(tickerCell);
    tr.appendChild(el("td", "", ASSET_CLASS_LABELS[pos.asset_class] || pos.asset_class));
    tr.appendChild(el("td", "num", formatQtyMilli(pos.qty_milli)));
    tr.appendChild(el("td", "num", fmtMoney(Math.round(pos.avg_cost_milli_cents / 1000))));
    tr.appendChild(el("td", "num", fmtMoney(pos.cost_basis_cents)));
    tr.appendChild(
      el(
        "td",
        "num",
        pos.market_value_cents === null
          ? "—"
          : `${fmtMoney(pos.market_value_cents)}${pos.market_is_cost ? " (custo)" : ""}`,
      ),
    );
    tr.appendChild(
      el("td", "num", pos.unrealized_gain_cents === null ? "—" : fmtMoney(pos.unrealized_gain_cents)),
    );
    tr.appendChild(el("td", "num", fmtMoney(pos.realized_gain_cents)));
    tr.appendChild(el("td", "num", fmtMoney(pos.income_cents)));
    const actions = [
      { label: "Eventos", onClick: () => loadInvestmentEvents(pos.asset_id) },
    ];
    if (asset) {
      actions.push({ label: "Editar", onClick: () => editInvestmentAsset(asset) });
      actions.push({
        label: "Excluir",
        danger: true,
        onClick: async (btn) =>
          confirmStep(btn, async () => {
            try {
              await call("delete_investment_asset", { assetId: asset.id });
              message("Ativo excluído.");
              if (state.selectedAssetId === asset.id) state.selectedAssetId = null;
              await loadInvestments();
            } catch (err) {
              message(String(err), true);
            }
          }),
      });
    }
    tr.appendChild(actionButtons(actions));
    body.appendChild(tr);
  }
}

function setInvestmentConditionalFields() {
  const cls = document.querySelector('#investment-asset-form [name="asset_class"]')?.value;
  document
    .querySelector("#investment-asset-form .field-option")
    ?.classList.toggle("hidden", cls !== "option");
}

document
  .querySelector('#investment-asset-form [name="asset_class"]')
  ?.addEventListener("change", setInvestmentConditionalFields);

function resetInvestmentAssetForm() {
  const f = $("#investment-asset-form");
  if (!f) return;
  f.reset();
  f.id.value = "";
  f.active.checked = true;
  f.contracted_rate.value = "0";
  $("#investment-asset-form-title").textContent = "Novo ativo";
  $("#investment-asset-save").textContent = "Salvar ativo";
  $("#investment-asset-cancel").hidden = true;
  setInvestmentConditionalFields();
}

function editInvestmentAsset(asset) {
  const f = $("#investment-asset-form");
  f.id.value = asset.id;
  f.ticker.value = asset.ticker;
  f.name.value = asset.name || "";
  f.asset_class.value = asset.asset_class;
  f.indexator.value = asset.indexator || "prefixado";
  f.contracted_rate.value = asset.contracted_rate || "0";
  f.current_price.value =
    asset.current_price_cents === null || asset.current_price_cents === undefined
      ? ""
      : fmtInput(asset.current_price_cents);
  f.active.checked = Boolean(asset.active);
  f.option_type.value = asset.option_type || "call";
  f.underlying_ticker.value = asset.underlying_ticker || "";
  f.strike_price.value = fmtInput(asset.strike_price_cents || 0);
  f.expiry_date.value = asset.expiry_date || "";
  setInvestmentConditionalFields();
  $("#investment-asset-form-title").textContent = `Editar ativo — ${asset.ticker}`;
  $("#investment-asset-save").textContent = "Salvar alterações";
  $("#investment-asset-cancel").hidden = false;
  showView("investimentos");
  f.ticker.focus();
}

$("#investment-asset-cancel")?.addEventListener("click", resetInvestmentAssetForm);

$("#investment-asset-form")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const f = ev.target;
  const payload = {
    ticker: f.ticker.value.trim(),
    name: f.name.value.trim(),
    asset_class: f.asset_class.value,
    indexator: f.indexator.value,
    contracted_rate: f.contracted_rate.value.trim() || "0",
    current_price_cents: f.current_price.value.trim() ? parseBRL(f.current_price.value) : null,
    option_type: f.option_type.value,
    underlying_ticker: f.underlying_ticker.value.trim(),
    strike_price_cents: parseBRL(f.strike_price.value) || 0,
    expiry_date: f.expiry_date.value || "",
    active: f.active.checked,
  };
  if (payload.current_price_cents !== null && !Number.isFinite(payload.current_price_cents)) {
    message("Confira a cotação atual.", true);
    return;
  }
  try {
    if (f.id.value) {
      await call("update_investment_asset", { assetId: Number(f.id.value), asset: payload });
      message("Ativo atualizado.");
    } else {
      await call("create_investment_asset", { profileId: state.profileId, asset: payload });
      message("Ativo cadastrado.");
    }
    resetInvestmentAssetForm();
    await loadInvestments();
  } catch (err) {
    message(String(err), true);
  }
});

async function loadInvestmentEvents(assetId) {
  state.selectedAssetId = assetId;
  try {
    state.investmentEvents = await call("list_investment_events", { assetId });
  } catch {
    state.investmentEvents = [];
  }
  const asset = state.investmentAssets.find((a) => a.id === assetId);
  const title = $("#investment-events-title");
  if (title) title.textContent = `Eventos — ${asset ? asset.ticker : "ativo"}`;
  renderInvestmentEvents();
}

function renderInvestmentEvents() {
  const body = $("#investment-events-body");
  if (!body) return;
  body.innerHTML = "";
  if (!state.investmentEvents.length) {
    const tr = el("tr", "empty-row");
    const td = el("td", "", "Sem eventos — selecione um ativo em Posições.");
    td.setAttribute("colspan", "7");
    tr.appendChild(td);
    body.appendChild(tr);
    return;
  }
  for (const event of state.investmentEvents) {
    const tr = el("tr");
    tr.appendChild(el("td", "col-date", fmtDateBR(event.date)));
    tr.appendChild(el("td", "", EVENT_TYPE_LABELS[event.type] || event.type));
    tr.appendChild(el("td", "num", formatQtyMilli(event.qty_milli)));
    tr.appendChild(el("td", "num", fmtMoney(event.unit_price_cents)));
    const value =
      event.type === "buy" || event.type === "sell"
        ? lineTotalCents(event.qty_milli, event.unit_price_cents)
        : event.amount_cents;
    tr.appendChild(el("td", "num", fmtMoney(value)));
    tr.appendChild(el("td", "", event.notes || "—"));
    tr.appendChild(
      actionButtons([
        {
          label: "Excluir",
          danger: true,
          onClick: async (btn) =>
            confirmStep(btn, async () => {
              try {
                await call("delete_investment_event", { eventId: event.id });
                message("Evento excluído.");
                await loadInvestments();
              } catch (err) {
                message(String(err), true);
              }
            }),
        },
      ]),
    );
    body.appendChild(tr);
  }
}

$("#inv-fetch-quotes")?.addEventListener("click", async (ev) => {
  const btn = ev.currentTarget;
  const status = $("#inv-fetch-status");
  btn.disabled = true;
  if (status) status.textContent = "Buscando cotações no Yahoo Finance…";
  try {
    const result = await call("fetch_investment_quotes", { profileId: state.profileId });
    const failedText = result.failed.length
      ? ` · falhas: ${result.failed.map((f) => `${f.ticker} (${f.error})`).join(", ")}`
      : "";
    message(`Cotações atualizadas: ${result.updated.length}${failedText}.`);
    if (status) status.textContent = `${result.updated.length} atualizada(s)${failedText}.`;
    await loadInvestments();
  } catch (err) {
    message(String(err), true);
  } finally {
    btn.disabled = false;
  }
});

$("#investment-event-form")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const f = ev.target;
  const qtyMilli = parseQtyMilli(f.qty.value || "0");
  if (!Number.isFinite(qtyMilli)) {
    message("Informe a quantidade do evento.", true);
    return;
  }
  const unitPriceCents = parseBRL(f.unit_price.value || "0");
  const amountCents = parseBRL(f.amount.value || "0");
  if (!Number.isFinite(unitPriceCents) || !Number.isFinite(amountCents)) {
    message("Confira preço unitário e valor recebido.", true);
    return;
  }
  const event = {
    asset_id: Number(f.asset_id.value),
    date: f.date.value,
    type: f.event_type.value,
    qty_milli: qtyMilli,
    unit_price_cents: unitPriceCents,
    amount_cents: amountCents,
    external_id: "",
    notes: f.notes.value.trim(),
  };
  try {
    const [, created] = await call("create_investment_event", {
      profileId: state.profileId,
      event,
    });
    message(created ? "Evento registrado." : "Evento já existia (duplicado ignorado).");
    state.selectedAssetId = event.asset_id;
    f.qty.value = "1";
    f.unit_price.value = "0,00";
    f.amount.value = "0,00";
    f.notes.value = "";
    await loadInvestments();
  } catch (err) {
    message(String(err), true);
  }
});

/* ================= planejamento ================= */

async function loadBudgetReport() {
  try {
    state.budgetLines = await call("budget_report", {
      profileId: state.profileId,
      year: state.planning.year,
      month: state.planning.month,
      kind: state.planning.kind,
    });
  } catch {
    state.budgetLines = [];
  }
  fillBudgetSelects();
  renderBudgetReport();
}

function fillBudgetSelects() {
  const kind = state.planning.kind;
  fillSelect(
    document.querySelector('#budget-monthly-form [name="category_id"]'),
    categoryOptions({ kind }),
  );
  fillSelect(
    document.querySelector('#budget-annual-form [name="category_id"]'),
    categoryOptions({ kind }),
  );
  const controls = $("#budget-controls");
  if (controls) {
    if (document.activeElement !== controls.year) controls.year.value = state.planning.year;
    if (document.activeElement !== controls.month) controls.month.value = String(state.planning.month);
    if (document.activeElement !== controls.kind) controls.kind.value = state.planning.kind;
  }
}

function renderBudgetReport() {
  const body = $("#budget-body");
  if (!body) return;
  body.innerHTML = "";
  const over = state.budgetLines.filter((l) => l.planned > 0 && l.actual > l.planned);
  const alerts = $("#budget-alerts");
  if (alerts) {
    alerts.textContent = over.length
      ? `Atenção: ${over.length} categoria(s) acima do planejado (${over.map((l) => l.name).join(", ")}).`
      : "";
  }
  if (!state.budgetLines.length) {
    const tr = el("tr", "empty-row");
    const td = el("td", "", "Sem lançamentos nem planejado neste mês — defina o planejado abaixo.");
    td.setAttribute("colspan", "7");
    tr.appendChild(td);
    body.appendChild(tr);
    return;
  }
  for (const line of state.budgetLines) {
    const tr = el("tr");
    tr.appendChild(el("td", "", line.name));
    tr.appendChild(el("td", "num", fmtMoney(line.planned)));
    tr.appendChild(el("td", "num", fmtMoney(line.actual)));
    tr.appendChild(el("td", `num ${line.remaining < 0 ? "negative" : ""}`, fmtMoney(line.remaining)));
    const barCell = el("td");
    const bar = el("div", "budget-bar");
    const fill = el("div", `budget-bar-fill ${line.actual > line.planned && line.planned > 0 ? "over" : ""}`);
    const pct = line.planned > 0 ? Math.min(100, Math.round((line.actual * 100) / line.planned)) : 0;
    fill.style.width = `${pct}%`;
    bar.appendChild(fill);
    barCell.appendChild(bar);
    barCell.appendChild(
      el("span", "muted", line.planned > 0 ? `${Math.round((line.actual * 100) / line.planned)}%` : "—"),
    );
    tr.appendChild(barCell);
    tr.appendChild(el("td", "num", fmtMoney(line.annual_planned)));
    tr.appendChild(el("td", "num", fmtMoney(line.annual_actual)));
    body.appendChild(tr);
  }
}

$("#budget-controls")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const f = ev.target;
  state.planning = {
    year: Number(f.year.value || new Date().getFullYear()),
    month: Number(f.month.value || 1),
    kind: f.kind.value,
  };
  await loadBudgetReport();
});

$("#budget-monthly-form")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const f = ev.target;
  const controls = $("#budget-controls");
  const year = Number(controls?.year?.value || state.planning.year);
  const month = Number(controls?.month?.value || state.planning.month);
  state.planning.year = year;
  state.planning.month = month;
  const plannedValue = parseBRL(f.planned.value);
  if (!Number.isFinite(plannedValue)) {
    message("Confira o valor planejado do mês.", true);
    return;
  }
  try {
    await call("set_budget", {
      profileId: state.profileId,
      year,
      month,
      categoryId: Number(f.category_id.value),
      planned: plannedValue,
    });
    message("Planejado do mês salvo.");
    f.planned.value = "";
    await loadBudgetReport();
  } catch (err) {
    message(String(err), true);
  }
});

$("#budget-annual-form")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const f = ev.target;
  const controls = $("#budget-controls");
  const year = Number(controls?.year?.value || state.planning.year);
  state.planning.year = year;
  const annualValue = parseBRL(f.annual_planned.value);
  if (!Number.isFinite(annualValue)) {
    message("Confira o valor planejado anual.", true);
    return;
  }
  try {
    await call("set_annual_budget", {
      profileId: state.profileId,
      year,
      categoryId: Number(f.category_id.value),
      annualPlanned: annualValue,
    });
    message("Planejado anual salvo.");
    f.annual_planned.value = "";
    await loadBudgetReport();
  } catch (err) {
    message(String(err), true);
  }
});

/* ================= configurações: backup e sobre ================= */

function fmtBytes(bytes) {
  if (!Number.isFinite(bytes) || bytes < 0) return "—";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1).replace(".", ",")} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1).replace(".", ",")} MB`;
}

/* ================= atualizações (GitHub) ================= */

let updateDownloadedBytes = 0;

async function refreshUpdateStatus(silent = false) {
  const info = await call("check_for_update");
  const current = $("#update-current");
  if (current) current.textContent = info.current_version;
  const status = $("#update-status");
  const installBtn = $("#update-install");
  if (info.available) {
    installBtn?.classList.remove("hidden");
    if (status) {
      status.textContent =
        `Nova versão ${info.version} disponível${info.date ? ` em ${String(info.date).slice(0, 10)}` : ""}` +
        ` — clique em Baixar e instalar.${info.notes ? ` Notas: ${info.notes}` : ""}`;
    }
    if (!silent) message(`Nova versão ${info.version} disponível.`);
  } else {
    installBtn?.classList.add("hidden");
    if (status) {
      status.textContent = info.error
        ? `Não foi possível verificar agora (${info.error}).`
        : "Você está na versão mais recente.";
    }
  }
  return info;
}

$("#update-check")?.addEventListener("click", async (ev) => {
  const btn = ev.currentTarget;
  btn.disabled = true;
  const status = $("#update-status");
  if (status) status.textContent = "Verificando no GitHub…";
  try {
    await refreshUpdateStatus(false);
  } catch (err) {
    message(String(err), true);
  } finally {
    btn.disabled = false;
  }
});

$("#update-install")?.addEventListener("click", (ev) => {
  const btn = ev.currentTarget;
  confirmStep(btn, async () => {
    const bar = $("#update-progress");
    const status = $("#update-status");
    if (bar) {
      bar.classList.remove("hidden");
      bar.value = 0;
    }
    updateDownloadedBytes = 0;
    if (status) status.textContent = "Baixando e instalando a atualização…";
    btn.disabled = true;
    try {
      await call("install_pending_update");
      // No Windows o instalador encerra o aplicativo ao concluir.
    } catch (err) {
      message(`Falha ao instalar a atualização: ${err}`, true);
      btn.disabled = false;
      bar?.classList.add("hidden");
    }
  });
});

window.__TAURI__?.event?.listen("update-progress", (event) => {
  const { chunk, total } = event.payload || {};
  updateDownloadedBytes += chunk || 0;
  const bar = $("#update-progress");
  if (bar && total) {
    bar.max = total;
    bar.value = Math.min(total, updateDownloadedBytes);
  }
});

async function loadBackups() {
  if (!invoke) return;
  const body = $("#backups-body");
  if (!body) return;
  let backups = [];
  try {
    backups = await call("list_backups");
  } catch (err) {
    message(String(err), true);
    return;
  }
  body.innerHTML = "";
  if (!backups.length) {
    const tr = el("tr", "empty-row");
    const td = el("td", "", "Nenhum backup ainda. Crie o primeiro backup acima.");
    td.setAttribute("colspan", "4");
    tr.appendChild(td);
    body.appendChild(tr);
    return;
  }
  for (const backup of backups) {
    const tr = el("tr");
    tr.appendChild(el("td", "", backup.name));
    tr.appendChild(el("td", "col-date", backup.created_at || "—"));
    tr.appendChild(el("td", "num", fmtBytes(backup.size_bytes)));
    tr.appendChild(actionButtons([
      {
        label: "Restaurar", danger: true,
        onClick: async (btn) => confirmStep(btn, async () => {
          try {
            const pre = await call("restore_backup", { name: backup.name });
            message(`Banco restaurado de ${backup.name}. Cópia pré-restauração: ${pre.name}`);
            await loadAll();
            await loadBackups();
          } catch (err) { message(String(err), true); }
        }),
      },
    ]));
    body.appendChild(tr);
  }
}

$("#password-form")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const f = ev.target;
  const currentPassword = f.current_password.value;
  const newPassword = f.new_password.value;
  const confirmPassword = f.confirm_password.value;
  if (newPassword !== confirmPassword) {
    message("A nova senha e a confirmação não conferem.", true);
    return;
  }
  if (newPassword.length < 6) {
    message("A nova senha precisa de ao menos 6 caracteres.", true);
    return;
  }
  try {
    await call("change_password", {
      currentPassword,
      newPassword,
    });
    f.reset();
    message("Senha alterada com sucesso. Use a nova senha no próximo login.");
  } catch (err) {
    message(String(err), true);
  }
});

$("#backup-create")?.addEventListener("click", async () => {
  try {
    const backup = await call("create_backup");
    message(`Backup criado: ${backup.name} (${fmtBytes(backup.size_bytes)}).`);
    await loadBackups();
  } catch (err) {
    message(String(err), true);
  }
});

/* ================= conciliação do extrato ================= */

function updateReconcileBar() {
  const bar = $("#reconcile-bar");
  const session = state.reconcileSession;
  const dateInput = document.querySelector('#reconcile-bar [name="statement_date"]');
  const balanceInput = document.querySelector('#reconcile-bar [name="statement_balance"]');
  const summary = $("#reconcile-summary");
  const isOpen = session?.status === "open";
  const isClosed = session?.status === "closed";
  $("#reconcile-start")?.classList.toggle("hidden", Boolean(session));
  $("#reconcile-mark-selected")?.classList.toggle("hidden", !isOpen);
  $("#reconcile-mark-all")?.classList.toggle("hidden", !isOpen);
  $("#reconcile-close")?.classList.toggle("hidden", !isOpen);
  $("#reconcile-reopen")?.classList.toggle("hidden", !isClosed);
  if (dateInput) dateInput.disabled = Boolean(session);
  if (balanceInput) balanceInput.disabled = Boolean(session);
  if (!summary) return;
  if (!session) {
    summary.textContent =
      "Selecione a conta do registro, informe a data e o saldo do extrato bancário e clique em Iniciar conciliação.";
    return;
  }
  const account = accountById(session.account_id);
  const expected = (account?.initial_balance || 0) + session.reconciled_total_up_to;
  const difference = session.statement_balance - expected;
  summary.textContent =
    `Sessão #${session.id} (${session.status === "closed" ? "fechada" : "aberta"}) · ` +
    `extrato de ${fmtDateBR(session.statement_date)} · saldo do extrato ${fmtMoney(session.statement_balance)} · ` +
    `conciliado até a data ${fmtMoney(session.reconciled_total_up_to)} · ` +
    `pendentes ${session.pending_count_up_to} (${fmtMoney(session.pending_total_up_to)}) · ` +
    `diferença ${fmtMoney(difference)}`;
  void bar;
}

$("#reconcile-toggle")?.addEventListener("click", () => {
  const bar = $("#reconcile-bar");
  if (!bar) return;
  if (state.reconcileSession) {
    state.reconcileSession = null;
    bar.classList.add("hidden");
    updateReconcileBar();
    renderRegister();
    message("Conciliação encerrada (sessão abandonada sem fechar).");
    return;
  }
  bar.classList.toggle("hidden");
  const dateInput = document.querySelector('#reconcile-bar [name="statement_date"]');
  if (dateInput && !dateInput.value) dateInput.value = todayISO();
  updateReconcileBar();
});

$("#reconcile-start")?.addEventListener("click", async () => {
  const accountId = $("#register-account")?.value;
  if (!accountId) {
    message("Selecione uma conta do registro antes de iniciar a conciliação.", true);
    return;
  }
  const dateInput = document.querySelector('#reconcile-bar [name="statement_date"]');
  const balanceInput = document.querySelector('#reconcile-bar [name="statement_balance"]');
  const balance = parseBRL(balanceInput?.value || "0");
  if (!dateInput?.value || !Number.isFinite(balance)) {
    message("Informe a data e o saldo do extrato.", true);
    return;
  }
  try {
    state.reconcileSession = await call("start_reconcile_session", {
      profileId: state.profileId,
      accountId: Number(accountId),
      statementDate: dateInput.value,
      statementBalance: balance,
    });
    updateReconcileBar();
    renderRegister();
    message("Conciliação iniciada — marque os lançamentos conferidos no extrato.");
  } catch (err) { message(String(err), true); }
});

async function applyReconcileUpTo(transactionIds) {
  if (!state.reconcileSession) return;
  try {
    state.reconcileSession = await call("reconcile_up_to", {
      sessionId: state.reconcileSession.id,
      transactionIds,
    });
    await loadAll();
    updateReconcileBar();
    renderRegister();
    const s = state.reconcileSession;
    message(`Conciliado até ${fmtDateBR(s.statement_date)}: pendentes ${s.pending_count_up_to}.`);
  } catch (err) { message(String(err), true); }
}

$("#reconcile-mark-selected")?.addEventListener("click", () => {
  const ids = $$(".reconcile-check:not(:disabled):checked").map((cb) => Number(cb.value));
  if (!ids.length) {
    message("Marque ao menos um lançamento pendente.", true);
    return;
  }
  applyReconcileUpTo(ids);
});
$("#reconcile-mark-all")?.addEventListener("click", () => applyReconcileUpTo(null));

$("#reconcile-close")?.addEventListener("click", async () => {
  if (!state.reconcileSession) return;
  try {
    state.reconcileSession = await call("close_reconcile_session", { sessionId: state.reconcileSession.id });
    await loadAll();
    updateReconcileBar();
    renderRegister();
    message("Conciliação fechada — lançamentos conciliados ficam travados para edição.");
  } catch (err) { message(String(err), true); }
});

$("#reconcile-reopen")?.addEventListener("click", async () => {
  if (!state.reconcileSession) return;
  try {
    state.reconcileSession = await call("reopen_reconcile_session", { sessionId: state.reconcileSession.id });
    await loadAll();
    updateReconcileBar();
    renderRegister();
    message("Conciliação reaberta.");
  } catch (err) { message(String(err), true); }
});

$("#reconcile-exit")?.addEventListener("click", () => {
  state.reconcileSession = null;
  $("#reconcile-bar")?.classList.add("hidden");
  updateReconcileBar();
  renderRegister();
});

/* ================= MEI (negócios) ================= */

const MEI_MONTH_NAMES = [
  "janeiro", "fevereiro", "março", "abril", "maio", "junho",
  "julho", "agosto", "setembro", "outubro", "novembro", "dezembro",
];

async function loadMei() {
  if (!invoke) return;
  const profile = currentProfile();
  const isBusiness = profile?.kind === "business";
  $("#mei-placeholder")?.classList.toggle("hidden", isBusiness);
  $("#mei-content")?.classList.toggle("hidden", !isBusiness);
  if (!isBusiness || !state.profileId) return;

  const form = $("#mei-form");
  const year = Number(form?.querySelector('[name="year"]')?.value || new Date().getFullYear());
  const month = Number(form?.querySelector('[name="month"]')?.value || new Date().getMonth() + 1);
  try {
    const [report, caderno, das] = await Promise.all([
      call("mei_report", { profileId: state.profileId, year }),
      call("mei_caderno", { profileId: state.profileId, year, month }),
      call("mei_das", { profileId: state.profileId, year }),
    ]);

    $("#mei-revenue").textContent = fmtMoney(report.revenue_total);
    $("#mei-limit").textContent = report.annual_limit ? fmtMoney(report.annual_limit) : "—";
    $("#mei-profit").textContent = fmtMoney(report.result_total);
    $("#mei-das").textContent = fmtMoney(das.monthly_total_cents);
    const pct = Math.max(0, Math.min(100, report.limit_used_pct || 0));
    const fill = $("#mei-limit-fill");
    if (fill) {
      fill.style.width = `${pct}%`;
      fill.classList.toggle("over", Boolean(report.limit_exceeded));
    }
    const limitNote = $("#mei-limit-note");
    if (limitNote) {
      const estimatedNote = das.estimated ? ` · tabela de ${das.table_year} (estimativa para ${year})` : "";
      limitNote.textContent = report.annual_limit
        ? `Uso do limite: ${report.limit_used_pct}% · restante ${fmtMoney(report.limit_remaining)} · ` +
          `DAS-MEI estimado ${fmtMoney(das.monthly_total_cents)}/mês (${fmtMoney(das.annual_estimate_cents)}/ano)${estimatedNote}.` +
          (report.limit_exceeded ? " Limite excedido!" : "")
        : `DAS-MEI estimado ${fmtMoney(das.monthly_total_cents)}/mês${estimatedNote}.`;
    }

    const monthsBody = $("#mei-months-body");
    monthsBody.innerHTML = "";
    for (const line of report.months) {
      const tr = el("tr");
      tr.appendChild(el("td", "", `${MEI_MONTH_NAMES[line.month - 1]} (${line.key})`));
      tr.appendChild(el("td", "num", fmtMoney(line.revenue)));
      tr.appendChild(el("td", "num", fmtMoney(line.expense)));
      tr.appendChild(el("td", `num ${line.result < 0 ? "negative" : "positive"}`, fmtMoney(line.result)));
      tr.appendChild(el("td", "num", fmtMoney(line.net)));
      monthsBody.appendChild(tr);
    }

    const title = $("#caderno-title");
    if (title) {
      title.textContent =
        `Caderno do MEI — ${caderno.month_name}/${caderno.year} · ${caderno.activity_label}`;
    }
    const period = $("#caderno-period");
    if (period) period.textContent = `Período: ${caderno.period_label}`;

    const cadernoBody = $("#caderno-body");
    cadernoBody.innerHTML = "";
    for (const line of caderno.lines) {
      const tr = el("tr", line.total ? "line-total" : "");
      tr.appendChild(el("td", "col-date", String(line.number)));
      tr.appendChild(el("td", "", line.label));
      tr.appendChild(el("td", "num", fmtMoney(line.amount)));
      cadernoBody.appendChild(tr);
    }

    const salesList = $("#caderno-sales");
    salesList.innerHTML = "";
    if (!caderno.sales.length) salesList.appendChild(el("li", "", "Nenhuma venda no mês."));
    for (const sale of caderno.sales) {
      const li = el("li");
      li.appendChild(el("span", "", `${fmtDateBR(sale.date)} · ${sale.description}${sale.doc_issued ? " (NF)" : ""}`));
      li.appendChild(el("span", "num positive", fmtMoney(sale.amount)));
      salesList.appendChild(li);
    }
    const expensesList = $("#caderno-expenses");
    expensesList.innerHTML = "";
    if (!caderno.expenses.length) expensesList.appendChild(el("li", "", "Nenhuma despesa no mês."));
    for (const expense of caderno.expenses) {
      const li = el("li");
      li.appendChild(el("span", "", `${fmtDateBR(expense.date)} · ${expense.description}`));
      li.appendChild(el("span", "num negative", fmtMoney(-expense.amount)));
      expensesList.appendChild(li);
    }
  } catch (err) {
    message(String(err), true);
  }
}

$("#mei-form")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  await loadMei();
});

$("#mei-export")?.addEventListener("click", async () => {
  if (!state.profileId) return;
  const year = Number(document.querySelector('#mei-form [name="year"]')?.value || new Date().getFullYear());
  try {
    const path = await call("save_mei_csv", { profileId: state.profileId, year });
    message(`CSV do MEI ${year} exportado para ${path}.`);
  } catch (err) { message(String(err), true); }
});

/* ================= consulta de CNPJ (perfil MEI) ================= */

function formatCnae(code) {
  const digits = String(code || "").replace(/\D/g, "").padStart(7, "0");
  return digits.length === 7 ? `${digits.slice(0, 4)}-${digits.slice(4, 5)}/${digits.slice(5)}` : code;
}

function inferActivityFromCnae(code) {
  const digits = String(code || "").replace(/\D/g, "");
  if (digits.length < 2) return null;
  const division = Number(digits.slice(0, 2));
  if (division >= 45 && division <= 47) return "comercio";
  if (division >= 10 && division <= 33) return "industria";
  return "servicos";
}

function normalizeOpenedOn(value) {
  const text = String(value || "").trim();
  const br = text.match(/^(\d{2})\/(\d{2})\/(\d{4})$/);
  if (br) return `${br[3]}-${br[2]}-${br[1]}`;
  return text.slice(0, 10);
}

$("#profile-cnpj-lookup")?.addEventListener("click", async (ev) => {
  const form = $("#profile-form");
  const info = $("#cnpj-cnae-info");
  const button = ev.currentTarget;
  const cnpj = form?.cnpj.value || "";
  const digits = cnpj.replace(/\D/g, "");
  if (digits.length !== 14) {
    message("CNPJ deve ter 14 dígitos.", true);
    return;
  }
  const original = button.textContent;
  button.disabled = true;
  button.textContent = "Buscando…";
  try {
    const result = await call("lookup_cnpj", { cnpj: digits });
    const data = result.data;
    form.cnpj.value = digits;
    form.legal_name.value = (data.legal_name || "").toUpperCase();
    if (!form.name.value.trim()) {
      form.name.value = (data.trade_name || data.legal_name || "").toUpperCase();
    }
    form.trade_name.value = (data.trade_name || "").toUpperCase();
    form.opened_on.value = normalizeOpenedOn(data.opened_on);

    const inferred = new Set();
    if (data.activity) inferred.add(data.activity);
    if (data.cnae) {
      const act = inferActivityFromCnae(data.cnae);
      if (act) inferred.add(act);
    }
    for (const sec of data.secondary_cnaes || []) {
      const act = inferActivityFromCnae(sec.codigo);
      if (act) inferred.add(act);
    }
    if (inferred.size) {
      form.querySelectorAll('[name="activities"]').forEach((box) => {
        box.checked = inferred.has(box.value);
      });
    }

    if (info) {
      info.innerHTML = "";
      info.classList.remove("hidden", "ok", "warn");
      const where = [data.city, data.state].filter(Boolean).join(" / ");
      info.appendChild(el("p", "", `Situação: ${data.status || "—"}${where ? ` · ${where}` : ""}`));
      info.appendChild(el("p", "",
        `CNAE principal: ${formatCnae(data.cnae)} — ${data.cnae_description || "sem descrição"}`));
      if (data.secondary_cnaes?.length) {
        const title = el("p", "", `CNAEs secundários (${data.secondary_cnaes.length}):`);
        info.appendChild(title);
        const ul = el("ul");
        for (const sec of data.secondary_cnaes) {
          ul.appendChild(el("li", "", `${formatCnae(sec.codigo)} — ${sec.descricao || "sem descrição"}`));
        }
        info.appendChild(ul);
      }
      const check = result.activity_check;
      if (!check?.ok) {
        info.classList.add("warn");
        info.appendChild(el("p", "duplicate-badge",
          `Verificação do Anexo XI indisponível${check?.error ? `: ${check.error}` : ""}. Confira as ocupações no Portal do Empreendedor.`));
      } else if (check.all_allowed) {
        info.classList.add("ok");
        info.appendChild(el("p", "new-badge",
          "Todos os CNAEs constam das ocupações permitidas ao MEI (Anexo XI da Resolução CGSN 140/2018)."));
      } else {
        info.classList.add("warn");
        const bad = (check.disallowed_cnaes || []).map(formatCnae).join(", ");
        info.appendChild(el("p", "duplicate-badge",
          `Atenção: CNAE(s) fora do Anexo XI: ${bad}. Atividade não permitida ao MEI pode causar desenquadramento do SIMEI a partir do mês subsequente à inclusão.`));
      }
    }
    message("Dados do CNPJ preenchidos — confirme e salve o perfil.");
  } catch (err) {
    message(String(err), true);
    if (info) {
      info.innerHTML = "";
      info.classList.remove("hidden", "ok");
      info.classList.add("warn");
      info.appendChild(el("p", "duplicate-badge", String(err)));
    }
  } finally {
    button.disabled = false;
    button.textContent = original;
  }
});

/* ================= negócio (MEI): favorecidos, catálogo, faturas e horas ================= */

function parseQtyMilli(text) {
  const cleaned = String(text ?? "").trim().replace(",", ".");
  if (!/^-?\d+(\.\d+)?$/.test(cleaned)) return NaN;
  const negative = cleaned.startsWith("-");
  const [intPart, fracPart = ""] = cleaned.replace("-", "").split(".");
  const frac = (fracPart + "000").slice(0, 3);
  let milli = Number(intPart || "0") * 1000 + Number(frac || "0");
  if (fracPart.length > 3 && Number(fracPart[3]) >= 5) milli += 1;
  return negative ? -milli : milli;
}

function formatQtyMilli(milli) {
  const negative = milli < 0;
  const abs = Math.abs(milli);
  const intPart = Math.floor(abs / 1000);
  const frac = String(abs % 1000).padStart(3, "0").replace(/0+$/, "");
  return `${negative ? "-" : ""}${intPart}${frac ? "." + frac : ""}`;
}

function lineTotalCents(qtyMilli, unitPrice) {
  return Math.round((qtyMilli * unitPrice) / 1000);
}

// Alíquota percentual ("18,00") -> pontos-base inteiros (1800); NaN se inválida.
function parsePercentBp(text) {
  const bp = parseBRL(text);
  return Number.isFinite(bp) && bp >= 0 && bp <= 10000 ? bp : NaN;
}

// Resumo fiscal do item para a lista do catálogo e o item da fatura.
function fiscalSummary(item) {
  const parts = [];
  if (item.kind === "service") {
    if (item.cnae_code) parts.push(`CNAE ${item.cnae_code}`);
    if (item.lc116_item) parts.push(`LC 116 ${item.lc116_item}`);
    if (item.service_code) parts.push(`Cód. mun. ${item.service_code}`);
    if (item.iss_rate_bp) parts.push(`ISS ${fmtInput(item.iss_rate_bp)}%`);
  } else {
    if (item.ncm) parts.push(`NCM ${item.ncm}`);
    if (item.cfop) parts.push(`CFOP ${item.cfop}`);
    if (item.tax_regime_code) parts.push(`CSOSN/CST ${item.tax_regime_code}`);
    if (item.icms_rate_bp) parts.push(`ICMS ${fmtInput(item.icms_rate_bp)}%`);
    if (item.c_class_trib) parts.push(`cClassTrib ${item.c_class_trib}`);
    if (item.cst_ibs_cbs) parts.push(`CST IBS/CBS ${item.cst_ibs_cbs}`);
    if (item.ibs_uf_rate_bp || item.ibs_mun_rate_bp) {
      parts.push(`IBS-UF ${fmtInput(item.ibs_uf_rate_bp || 0)}% · IBS-Mun ${fmtInput(item.ibs_mun_rate_bp || 0)}%`);
    }
    if (item.cbs_rate_bp) parts.push(`CBS ${fmtInput(item.cbs_rate_bp)}%`);
  }
  return parts.join(" · ") || item.tax_code || "—";
}

function applyBusinessGate() {
  const isBusiness = currentProfile()?.kind === "business";
  $$(".business-guard").forEach((guard) => guard.classList.toggle("hidden", isBusiness));
  $$(".business-body").forEach((body) => body.classList.toggle("hidden", !isBusiness));
  // Menus pertinentes ao perfil: MEI/Business só no perfil empresarial.
  $$(".business-only").forEach((item) => item.classList.toggle("hidden", !isBusiness));
}

async function loadBusinessLists() {
  const pid = state.profileId;
  const safe = async (name, args) => {
    try { return await call(name, args); } catch { return []; }
  };
  state.favorecidos = await safe("list_favorecidos", { profileId: pid, activeOnly: false });
  state.catalogItems = await safe("list_catalog_items", { profileId: pid, activeOnly: false });
  state.timeEntries = await safe("list_time_entries", { profileId: pid, unbilledOnly: false });
  state.invoices = await safe("list_invoices", { profileId: pid, docKind: "invoice" });
  state.quotes = await safe("list_invoices", { profileId: pid, docKind: "quote" });
  fillBusinessSelects();
  renderFavorecidos();
  renderCatalog();
  renderTimeEntries();
  renderInvoices();
  renderQuotes();
  renderInvoiceItems();
  renderQuoteItems();
  renderInvoicePdvGrid();
  renderQuotePdvGrid();
  applyBusinessGate();
}

function fillBusinessSelects() {
  fillSelect(
    document.querySelector('#invoice-form [name="favorecido_id"]'),
    state.favorecidos.map((f) => ({ value: f.id, label: f.name })),
    { emptyLabel: "— escolher —" },
  );
  fillSelect(
    document.querySelector('#invoice-form [name="account_id"]'),
    accountOptions("— sem conta —"),
  );
  fillSelect(
    document.querySelector('#invoice-form [name="category_id"]'),
    categoryOptions(),
  );
  fillSelect(
    document.querySelector("#invoice-catalog-item"),
    [
      { value: "", label: "— escolher —" },
      ...state.catalogItems
        .filter((i) => i.active)
        .map((i) => ({ value: i.id, label: `${i.name} — ${fmtMoney(i.unit_price)}` })),
    ],
  );
  fillSelect(
    document.querySelector("#invoice-time-entry"),
    [
      { value: "", label: "— escolher —" },
      ...state.timeEntries
        .filter((e) => !e.invoice_id)
        .map((e) => ({
          value: e.id,
          label: `${e.description} — ${formatQtyMilli(e.hours_milli)}h × ${fmtMoney(e.hourly_rate)}`,
        })),
    ],
  );
  fillSelect(
    document.querySelector('#time-form [name="favorecido_id"]'),
    [{ value: "", label: "— nenhum —" }, ...state.favorecidos.map((f) => ({ value: f.id, label: f.name }))],
  );
  fillSelect(
    document.querySelector('#quote-form [name="favorecido_id"]'),
    state.favorecidos.map((f) => ({ value: f.id, label: f.name })),
    { emptyLabel: "— escolher —" },
  );
  fillSelect(
    document.querySelector('#quote-form [name="account_id"]'),
    accountOptions("— sem conta —"),
  );
  fillSelect(
    document.querySelector('#quote-form [name="category_id"]'),
    categoryOptions(),
  );
  fillSelect(
    document.querySelector("#quote-catalog-item"),
    [
      { value: "", label: "— escolher —" },
      ...state.catalogItems
        .filter((i) => i.active)
        .map((i) => ({ value: i.id, label: `${i.name} — ${fmtMoney(i.unit_price)}` })),
    ],
  );
  fillSelect(
    document.querySelector("#quote-time-entry"),
    [
      { value: "", label: "— escolher —" },
      ...state.timeEntries
        .filter((e) => !e.invoice_id)
        .map((e) => ({
          value: e.id,
          label: `${e.description} — ${formatQtyMilli(e.hours_milli)}h × ${fmtMoney(e.hourly_rate)}`,
        })),
    ],
  );
}

function renderFavorecidos() {
  const body = $("#favorecidos-body");
  if (!body) return;
  body.innerHTML = "";
  const kindLabels = { customer: "Cliente", supplier: "Fornecedor", both: "Ambos" };
  if (!state.favorecidos.length) {
    const tr = el("tr", "empty-row");
    const td = el("td", "", "Nenhum favorecido cadastrado.");
    td.setAttribute("colspan", "5");
    tr.appendChild(td);
    body.appendChild(tr);
    return;
  }
  for (const fav of state.favorecidos) {
    const tr = el("tr");
    tr.appendChild(el("td", "", fav.name));
    tr.appendChild(el("td", "", kindLabels[fav.kind] || fav.kind));
    tr.appendChild(el("td", "", fav.document || "—"));
    tr.appendChild(el("td", "num", fav.credit_limit ? fmtMoney(fav.credit_limit) : "—"));
    tr.appendChild(actionButtons([
      { label: "Editar", onClick: () => editFavorecido(fav) },
      {
        label: "Excluir", danger: true,
        onClick: async (btn) => confirmStep(btn, async () => {
          try {
            await call("delete_favorecido", { favorecidoId: fav.id });
            message("Favorecido excluído.");
            await loadAll();
          } catch (err) { message(String(err), true); }
        }),
      },
      { label: "Demonstrativo", onClick: () => showStatement(fav) },
    ]));
    body.appendChild(tr);
  }
}

function renderCatalog() {
  const body = $("#catalog-body");
  if (!body) return;
  body.innerHTML = "";
  if (!state.catalogItems.length) {
    const tr = el("tr", "empty-row");
    const td = el("td", "", "Nenhum item no catálogo.");
    td.setAttribute("colspan", "7");
    tr.appendChild(td);
    body.appendChild(tr);
    return;
  }
  for (const item of state.catalogItems) {
    const tr = el("tr");
    tr.appendChild(el("td", "", item.name));
    tr.appendChild(el("td", "", item.kind === "product" ? "Produto" : "Serviço"));
    tr.appendChild(el("td", "num", fmtMoney(item.unit_price)));
    tr.appendChild(el("td", `num ${item.low_stock ? "negative" : ""}`, item.stock_qty));
    tr.appendChild(el("td", "num", item.min_stock));
    tr.appendChild(el("td", "", fiscalSummary(item)));
    tr.appendChild(actionButtons([
      { label: "Editar", onClick: () => editCatalogItem(item) },
      {
        label: "Excluir", danger: true,
        onClick: async (btn) => confirmStep(btn, async () => {
          try {
            await call("delete_catalog_item", { itemId: item.id });
            message("Item excluído.");
            await loadAll();
          } catch (err) { message(String(err), true); }
        }),
      },
    ]));
    body.appendChild(tr);
  }
}

function renderTimeEntries() {
  const body = $("#time-body");
  if (!body) return;
  body.innerHTML = "";
  if (!state.timeEntries.length) {
    const tr = el("tr", "empty-row");
    const td = el("td", "", "Nenhum apontamento de horas.");
    td.setAttribute("colspan", "8");
    tr.appendChild(td);
    body.appendChild(tr);
    return;
  }
  for (const entry of state.timeEntries) {
    const fav = entry.favorecido_id ? state.favorecidos.find((f) => f.id === entry.favorecido_id) : null;
    const tr = el("tr");
    tr.appendChild(el("td", "col-date", fmtDateBR(entry.work_date)));
    tr.appendChild(el("td", "", entry.description));
    tr.appendChild(el("td", "", fav ? fav.name : "—"));
    tr.appendChild(el("td", "num", formatQtyMilli(entry.hours_milli)));
    tr.appendChild(el("td", "num", fmtMoney(entry.hourly_rate)));
    tr.appendChild(el("td", "num", fmtMoney(lineTotalCents(entry.hours_milli, entry.hourly_rate))));
    tr.appendChild(el("td", "", entry.invoice_id ? "Sim" : "Não"));
    tr.appendChild(actionButtons([
      { label: "Editar", onClick: () => editTimeEntry(entry) },
      {
        label: "Excluir", danger: true,
        onClick: async (btn) => confirmStep(btn, async () => {
          try {
            await call("delete_time_entry", { entryId: entry.id });
            message("Apontamento excluído.");
            await loadAll();
          } catch (err) { message(String(err), true); }
        }),
      },
    ]));
    body.appendChild(tr);
  }
}

const INVOICE_STATUS_LABELS = {
  draft: "Rascunho", open: "Em aberto", partial: "Parcial", paid: "Paga", cancelled: "Cancelada",
};

function renderInvoices() {
  const body = $("#invoices-body");
  if (!body) return;
  body.innerHTML = "";
  if (!state.invoices.length) {
    const tr = el("tr", "empty-row");
    const td = el("td", "", "Nenhuma fatura ainda.");
    td.setAttribute("colspan", "7");
    tr.appendChild(td);
    body.appendChild(tr);
    return;
  }
  for (const inv of state.invoices) {
    const fav = inv.favorecido_id ? state.favorecidos.find((f) => f.id === inv.favorecido_id) : null;
    const tr = el("tr");
    tr.appendChild(el("td", "col-date", `#${inv.id}`));
    tr.appendChild(el("td", "", fav ? fav.name : "—"));
    tr.appendChild(el("td", "col-date", fmtDateBR(inv.issue_date)));
    tr.appendChild(el("td", "col-date", fmtDateBR(inv.due_date)));
    tr.appendChild(el("td", "num", fmtMoney(inv.total_amount)));
    tr.appendChild(el("td", "", INVOICE_STATUS_LABELS[inv.status] || inv.status));
    const actions = [];
    if (inv.status === "draft") {
      actions.push({ label: "Editar", onClick: () => editInvoice(inv) });
      actions.push({
        label: "Emitir",
        onClick: async () => {
          try {
            await call("emit_invoice", { invoiceId: inv.id });
            message("Fatura emitida — título criado no Extrato.");
            await loadAll();
          } catch (err) { message(String(err), true); }
        },
      });
      actions.push({
        label: "Excluir", danger: true,
        onClick: async (btn) => confirmStep(btn, async () => {
          try {
            await call("delete_invoice", { invoiceId: inv.id });
            message("Rascunho excluído.");
            await loadAll();
          } catch (err) { message(String(err), true); }
        }),
      });
    }
    if (inv.status === "open") {
      actions.push({
        label: "Cancelar", danger: true,
        onClick: async (btn) => confirmStep(btn, async () => {
          try {
            await call("cancel_invoice", { invoiceId: inv.id });
            message("Fatura cancelada.");
            await loadAll();
          } catch (err) { message(String(err), true); }
        }),
      });
    }
    if (inv.pix_key && (inv.status === "open" || inv.status === "partial")) {
      actions.push({ label: "Pix", onClick: () => copyInvoicePix(inv) });
    }
    tr.appendChild(actionButtons(actions));
    body.appendChild(tr);
  }
}

const QUOTE_STATUS_LABELS = { draft: "Pendente", cancelled: "Cancelado" };

function renderQuotes() {
  const body = $("#quotes-body");
  if (!body) return;
  body.innerHTML = "";
  if (!state.quotes.length) {
    const tr = el("tr", "empty-row");
    const td = el("td", "", "Nenhum orçamento ainda.");
    td.setAttribute("colspan", "7");
    tr.appendChild(td);
    body.appendChild(tr);
    return;
  }
  for (const quote of state.quotes) {
    const fav = quote.favorecido_id
      ? state.favorecidos.find((f) => f.id === quote.favorecido_id)
      : null;
    const tr = el("tr");
    tr.appendChild(el("td", "col-date", `#${quote.id}`));
    tr.appendChild(el("td", "", fav ? fav.name : "—"));
    tr.appendChild(el("td", "col-date", fmtDateBR(quote.issue_date)));
    tr.appendChild(el("td", "col-date", fmtDateBR(quote.due_date)));
    tr.appendChild(el("td", "num", fmtMoney(quote.total_amount)));
    tr.appendChild(el("td", "", QUOTE_STATUS_LABELS[quote.stored_status] || quote.status));
    const actions = [];
    if (quote.stored_status === "draft") {
      actions.push({ label: "Editar", onClick: () => editQuote(quote) });
      actions.push({
        label: "Aprovar e faturar",
        onClick: async (btn) =>
          confirmStep(btn, async () => {
            try {
              await call("approve_quote", { quoteId: quote.id });
              message(
                `Orçamento #${quote.id} aprovado — virou fatura emitida (estoque baixado, título criado).`,
              );
              await loadAll();
            } catch (err) {
              message(String(err), true);
            }
          }),
      });
      actions.push({
        label: "Cancelar",
        danger: true,
        onClick: async (btn) =>
          confirmStep(btn, async () => {
            try {
              await call("cancel_quote", { quoteId: quote.id });
              message(`Orçamento #${quote.id} cancelado.`);
              await loadAll();
            } catch (err) {
              message(String(err), true);
            }
          }),
      });
      actions.push({
        label: "Excluir",
        danger: true,
        onClick: async (btn) =>
          confirmStep(btn, async () => {
            try {
              await call("delete_invoice", { invoiceId: quote.id });
              message("Orçamento excluído.");
              await loadAll();
            } catch (err) {
              message(String(err), true);
            }
          }),
      });
    }
    tr.appendChild(actionButtons(actions));
    body.appendChild(tr);
  }
}

async function copyInvoicePix(inv) {
  try {
    const payload = await call("invoice_pix_payload", { invoiceId: inv.id });
    if (!payload) {
      message("Sem chave Pix ou fatura sem total.", true);
      return;
    }
    try {
      await navigator.clipboard.writeText(payload);
      message(`Pix da fatura #${inv.id} copiado (copia e cola).`);
    } catch {
      message(`Pix da fatura #${inv.id}: ${payload.slice(0, 60)}…`);
    }
  } catch (err) { message(String(err), true); }
}

async function showStatement(fav) {
  try {
    const statement = await call("customer_statement", {
      profileId: state.profileId,
      favorecidoId: fav.id,
    });
    $("#statement-title").textContent = `Demonstrativo — ${statement.favorecido.name}`;
    const t = statement.totals;
    $("#statement-summary").textContent =
      `A receber em aberto: ${fmtMoney(t.receivable_open)} · A pagar em aberto: ${fmtMoney(t.payable_open)} · ` +
      `Receber vencido: ${fmtMoney(t.overdue_receivable)} · Pagar vencido: ${fmtMoney(t.overdue_payable)} · ` +
      `Títulos abertos: ${t.open_count}`;
    const body = $("#statement-body");
    body.innerHTML = "";
    if (!statement.titles.length) {
      const tr = el("tr", "empty-row");
      const td = el("td", "", "Nenhum título em aberto para este favorecido.");
      td.setAttribute("colspan", "6");
      tr.appendChild(td);
      body.appendChild(tr);
    }
    for (const title of statement.titles) {
      const remaining = Math.max(0, title.amount - (title.paid_amount || 0));
      const tr = el("tr");
      tr.appendChild(el("td", "col-date", fmtDateBR(title.due_date)));
      tr.appendChild(el("td", "", title.description));
      tr.appendChild(el("td", "", title.type === "payable" ? "A pagar" : "A receber"));
      tr.appendChild(el("td", "num", fmtMoney(title.amount)));
      tr.appendChild(el("td", "num", fmtMoney(remaining)));
      tr.appendChild(el("td", "", statusLabel(title.status)));
      body.appendChild(tr);
    }
    $("#statement-box")?.classList.remove("hidden");
    $("#statement-box")?.scrollIntoView({ behavior: "smooth" });
  } catch (err) { message(String(err), true); }
}

/* ---------- formulários de negócio ---------- */

function resetFavorecidoForm() {
  const f = $("#favorecido-form");
  if (!f) return;
  f.reset();
  f.id.value = "";
  f.active.checked = true;
  $("#favorecido-form-title").textContent = "Novo favorecido";
  $("#favorecido-save").textContent = "Salvar favorecido";
  $("#favorecido-cancel").hidden = true;
}

function editFavorecido(fav) {
  const f = $("#favorecido-form");
  f.id.value = fav.id;
  f.name.value = fav.name;
  f.kind.value = fav.kind;
  f.document.value = fav.document || "";
  f.phone.value = fav.phone || "";
  f.email.value = fav.email || "";
  f.notes.value = fav.notes || "";
  f.payment_terms_days.value = fav.payment_terms_days || 0;
  f.credit_limit.value = fmtInput(fav.credit_limit || 0);
  f.active.checked = Boolean(fav.active);
  $("#favorecido-form-title").textContent = `Editar favorecido — ${fav.name}`;
  $("#favorecido-save").textContent = "Salvar alterações";
  $("#favorecido-cancel").hidden = false;
  showView("favorecidos");
  f.name.focus();
}

function resetCatalogForm() {
  const f = $("#catalog-form");
  if (!f) return;
  f.reset();
  f.id.value = "";
  f.unit.value = "UN";
  f.iss_exigibility.value = "1";
  f.tax_origin.value = "0";
  f.active.checked = true;
  $("#catalog-form-title").textContent = "Novo item";
  $("#catalog-save").textContent = "Salvar item";
  $("#catalog-cancel").hidden = true;
}

function editCatalogItem(item) {
  const f = $("#catalog-form");
  f.id.value = item.id;
  f.name.value = item.name;
  f.kind.value = item.kind;
  f.unit_price.value = fmtInput(item.unit_price || 0);
  f.unit.value = item.unit || "UN";
  f.description.value = item.description || "";
  f.tax_code.value = item.tax_code || "";
  f.cnae_code.value = item.cnae_code || "";
  f.service_code.value = item.service_code || "";
  f.lc116_item.value = item.lc116_item || "";
  f.nbs_code.value = item.nbs_code || "";
  f.iss_rate.value = fmtInput(item.iss_rate_bp || 0);
  f.iss_exigibility.value = item.iss_exigibility || "1";
  f.service_municipality_code.value = item.service_municipality_code || "";
  f.gtin.value = item.gtin || "";
  f.sku.value = item.sku || "";
  f.ncm.value = item.ncm || "";
  f.cest.value = item.cest || "";
  f.cfop.value = item.cfop || "";
  f.tax_regime_code.value = item.tax_regime_code || "";
  f.tax_origin.value = item.tax_origin || "0";
  f.icms_rate.value = fmtInput(item.icms_rate_bp || 0);
  f.ipi_rate.value = fmtInput(item.ipi_rate_bp || 0);
  f.pis_rate.value = fmtInput(item.pis_rate_bp || 0);
  f.pis_cst.value = item.pis_cst || "";
  f.cofins_rate.value = fmtInput(item.cofins_rate_bp || 0);
  f.cofins_cst.value = item.cofins_cst || "";
  f.c_class_trib.value = item.c_class_trib || "";
  f.ibs_rate.value = fmtInput(item.ibs_rate_bp || 0);
  f.cbs_rate.value = fmtInput(item.cbs_rate_bp || 0);
  f.cst_ibs_cbs.value = item.cst_ibs_cbs || "";
  f.ibs_uf_rate.value = fmtInput(item.ibs_uf_rate_bp || 0);
  f.ibs_mun_rate.value = fmtInput(item.ibs_mun_rate_bp || 0);
  f.ibs_cbs_bc_reduction_rate.value = fmtInput(item.ibs_cbs_bc_reduction_bp || 0);
  f.ibs_cbs_aliquot_reduction_rate.value = fmtInput(item.ibs_cbs_aliquot_reduction_bp || 0);
  f.ibs_cbs_presumed_credit_code.value = item.ibs_cbs_presumed_credit_code || "";
  f.ibs_cbs_presumed_credit_rate.value = fmtInput(item.ibs_cbs_presumed_credit_bp || 0);
  f.stock_qty.value = item.stock_qty;
  f.min_stock.value = item.min_stock;
  f.active.checked = Boolean(item.active);
  $("#catalog-form-title").textContent = `Editar item — ${item.name}`;
  $("#catalog-save").textContent = "Salvar alterações";
  $("#catalog-cancel").hidden = false;
  showView("catalogo");
  f.name.focus();
}

function resetTimeForm() {
  const f = $("#time-form");
  if (!f) return;
  f.reset();
  f.id.value = "";
  f.work_date.value = todayISO();
  f.hours.value = "1";
  $("#time-form-title").textContent = "Novo apontamento";
  $("#time-save").textContent = "Salvar apontamento";
  $("#time-cancel").hidden = true;
}

function editTimeEntry(entry) {
  const f = $("#time-form");
  f.id.value = entry.id;
  f.description.value = entry.description;
  f.work_date.value = entry.work_date;
  f.hours.value = formatQtyMilli(entry.hours_milli);
  f.hourly_rate.value = fmtInput(entry.hourly_rate || 0);
  f.favorecido_id.value = entry.favorecido_id ? String(entry.favorecido_id) : "";
  $("#time-form-title").textContent = `Editar apontamento — ${entry.description}`;
  $("#time-save").textContent = "Salvar alterações";
  $("#time-cancel").hidden = false;
  showView("horas");
  f.description.focus();
}

/* ---------- itens da fatura ---------- */

function cartArray(mode) {
  return mode === "quote" ? state.quoteItems : state.invoiceItems;
}

function cartEls(mode) {
  const prefix = mode === "quote" ? "#quote" : "#invoice";
  return {
    box: $(`${prefix}-items`),
    total: $(`${prefix}-items-total`),
    discountLabel: $(`${prefix}-discount-label`),
    grand: $(`${prefix}-grand-total`),
    discountInput: document.querySelector(
      `${mode === "quote" ? "#quote-form" : "#invoice-form"} [name="discount_amount"]`,
    ),
    search: $(`${prefix}-search`),
    pdvQty: $(`${prefix}-pdv-qty`),
    catalogSelect: $(`${prefix}-catalog-item`),
    grid: $(`${prefix}-pdv-grid`),
  };
}

function addCatalogItemToCart(item, qtyText, mode = "invoice") {
  cartArray(mode).push({
    label: item.name,
    qtyText,
    unit_price: item.unit_price,
    fiscal: fiscalSummary(item),
    spec: { catalog_item_id: item.id, qty: qtyText },
  });
  renderCart(mode);
}

/** Grade estilo PDV: produtos/serviços ativos do catálogo, clicáveis (fatura ou orçamento). */
function renderPdvGrid(mode) {
  const els = cartEls(mode);
  if (!els.grid) return;
  const term = (els.search?.value || "").trim().toUpperCase();
  els.grid.innerHTML = "";
  const active = state.catalogItems.filter((i) => i.active);
  const items = active.filter(
    (i) =>
      !term ||
      `${i.name} ${i.sku || ""} ${i.gtin || ""}`.toUpperCase().includes(term),
  );
  if (!items.length) {
    els.grid.appendChild(
      el(
        "span",
        "muted",
        active.length
          ? "Nenhum produto/serviço para a busca."
          : "Catálogo vazio — cadastre produtos e serviços na tela Catálogo.",
      ),
    );
    return;
  }
  for (const item of items) {
    const card = el("button", "pdv-card");
    card.type = "button";
    card.title = `${item.name} — ${fmtMoney(item.unit_price)}`;
    card.appendChild(el("span", "pdv-card-name", item.name));
    card.appendChild(el("span", "pdv-card-price", fmtMoney(item.unit_price)));
    const isProduct = item.kind === "product";
    const fiscal = fiscalSummary(item);
    const meta = isProduct
      ? `Estoque ${item.stock_qty}${item.low_stock ? " (baixo)" : ""}`
      : fiscal !== "—"
        ? fiscal
        : "Serviço";
    card.appendChild(
      el("span", `pdv-card-meta ${isProduct && item.low_stock ? "low-stock" : ""}`, meta),
    );
    card.addEventListener("click", () => {
      if (els.catalogSelect) els.catalogSelect.value = String(item.id);
      addCatalogItemToCart(item, els.pdvQty?.value || "1", mode);
    });
    els.grid.appendChild(card);
  }
}

function renderInvoicePdvGrid() {
  renderPdvGrid("invoice");
}

function renderQuotePdvGrid() {
  renderPdvGrid("quote");
}

function renderCart(mode) {
  const els = cartEls(mode);
  if (!els.box) return;
  const cart = cartArray(mode);
  let total = 0;
  els.box.innerHTML = "";
  cart.forEach((entry, idx) => {
    const qtyMilli = parseQtyMilli(entry.qtyText);
    const line = Number.isFinite(qtyMilli) ? lineTotalCents(qtyMilli, entry.unit_price) : 0;
    total += line;
    const row = el("div", "recon-row");
    const fiscalNote = entry.fiscal && entry.fiscal !== "—" ? ` [${entry.fiscal}]` : "";
    row.appendChild(el("span", "cart-name", `${entry.label}${fiscalNote}`));
    const qtyInput = document.createElement("input");
    qtyInput.type = "text";
    qtyInput.className = "invoice-item-qty";
    qtyInput.value = entry.qtyText;
    qtyInput.inputMode = "decimal";
    // Item de horas: quantidade vem do apontamento (não editável aqui).
    qtyInput.disabled = Boolean(entry.spec?.time_entry_id);
    qtyInput.title = qtyInput.disabled
      ? "Quantidade definida pelo apontamento de horas"
      : "Quantidade do item";
    qtyInput.addEventListener("change", () => {
      const value = qtyInput.value.trim() || "1";
      const parsed = parseQtyMilli(value);
      if (!Number.isFinite(parsed) || parsed <= 0) {
        message("Informe uma quantidade válida para o item.", true);
        renderCart(mode);
        return;
      }
      entry.qtyText = value;
      if (entry.spec && !entry.spec.time_entry_id) entry.spec.qty = value;
      renderCart(mode);
    });
    row.appendChild(qtyInput);
    row.appendChild(el("span", "", `× ${fmtMoney(entry.unit_price)} = ${fmtMoney(line)}`));
    const removeBtn = el("button", "btn-link danger", "Remover");
    removeBtn.type = "button";
    removeBtn.addEventListener("click", () => {
      cart.splice(idx, 1);
      renderCart(mode);
    });
    row.appendChild(removeBtn);
    els.box.appendChild(row);
  });
  if (!cart.length) {
    els.box.appendChild(
      el("span", "muted", "Nenhum item adicionado — clique em um produto/serviço na grade PDV."),
    );
  }
  const discountRaw = parseBRL(els.discountInput?.value || "0");
  const discount = Number.isFinite(discountRaw) && discountRaw > 0 ? discountRaw : 0;
  if (els.total) els.total.textContent = fmtMoney(total);
  if (els.discountLabel) els.discountLabel.textContent = fmtMoney(discount);
  if (els.grand) els.grand.textContent = fmtMoney(Math.max(0, total - discount));
}

function renderInvoiceItems() {
  renderCart("invoice");
}

function renderQuoteItems() {
  renderCart("quote");
}

/** Converte itens persistidos (fatura/orçamento) em itens editáveis do carrinho. */
function cartItemsFromInvoice(inv) {
  return inv.items.map((item) => ({
    label: item.description,
    qtyText: formatQtyMilli(item.qty_milli),
    unit_price: item.unit_price,
    fiscal: fiscalSummary(item),
    spec: {
      catalog_item_id: item.catalog_item_id ?? null,
      time_entry_id: item.time_entry_id ?? null,
      description: item.description,
      qty: formatQtyMilli(item.qty_milli),
      unit_price: item.unit_price,
      kind: item.kind,
      tax_code: item.tax_code || "",
      cnae_code: item.cnae_code || "",
      service_code: item.service_code || "",
      lc116_item: item.lc116_item || "",
      nbs_code: item.nbs_code || "",
      iss_rate_bp: item.iss_rate_bp || 0,
      iss_exigibility: item.iss_exigibility || "1",
      service_municipality_code: item.service_municipality_code || "",
      gtin: item.gtin || "",
      sku: item.sku || "",
      ncm: item.ncm || "",
      cest: item.cest || "",
      cfop: item.cfop || "",
      tax_regime_code: item.tax_regime_code || "",
      tax_origin: item.tax_origin || "0",
      icms_rate_bp: item.icms_rate_bp || 0,
      ipi_rate_bp: item.ipi_rate_bp || 0,
      pis_rate_bp: item.pis_rate_bp || 0,
      pis_cst: item.pis_cst || "",
      cofins_rate_bp: item.cofins_rate_bp || 0,
      cofins_cst: item.cofins_cst || "",
      c_class_trib: item.c_class_trib || "",
      ibs_rate_bp: item.ibs_rate_bp || 0,
      cbs_rate_bp: item.cbs_rate_bp || 0,
      cst_ibs_cbs: item.cst_ibs_cbs || "",
      ibs_uf_rate_bp: item.ibs_uf_rate_bp || 0,
      ibs_mun_rate_bp: item.ibs_mun_rate_bp || 0,
      ibs_cbs_bc_reduction_bp: item.ibs_cbs_bc_reduction_bp || 0,
      ibs_cbs_aliquot_reduction_bp: item.ibs_cbs_aliquot_reduction_bp || 0,
      ibs_cbs_presumed_credit_code: item.ibs_cbs_presumed_credit_code || "",
      ibs_cbs_presumed_credit_bp: item.ibs_cbs_presumed_credit_bp || 0,
    },
  }));
}

function resetInvoiceForm() {
  const f = $("#invoice-form");
  if (!f) return;
  f.reset();
  f.id.value = "";
  f.issue_date.value = todayISO();
  f.due_date.value = todayISO();
  f.discount_amount.value = "0,00";
  state.invoiceItems = [];
  const pdvSearch = $("#invoice-search");
  if (pdvSearch) pdvSearch.value = "";
  const pdvQty = $("#invoice-pdv-qty");
  if (pdvQty) pdvQty.value = "1";
  $("#invoice-form-title").textContent = "Nova fatura (rascunho)";
  const save = $("#invoice-save");
  if (save) save.textContent = "Salvar rascunho da fatura";
  const cancel = $("#invoice-cancel");
  if (cancel) cancel.hidden = true;
  renderInvoiceItems();
  renderInvoicePdvGrid();
}

function editInvoice(inv) {
  const f = $("#invoice-form");
  f.id.value = inv.id;
  f.favorecido_id.value = inv.favorecido_id ? String(inv.favorecido_id) : "";
  f.issue_date.value = inv.issue_date || todayISO();
  f.due_date.value = inv.due_date || todayISO();
  f.account_id.value = inv.account_id ? String(inv.account_id) : "";
  f.category_id.value = inv.category_id ? String(inv.category_id) : "";
  f.pix_key.value = inv.pix_key || "";
  f.discount_amount.value = fmtInput(inv.discount_amount || 0);
  f.notes.value = inv.notes || "";
  state.invoiceItems = cartItemsFromInvoice(inv);
  $("#invoice-form-title").textContent = `Editar fatura #${inv.id} (rascunho)`;
  const save = $("#invoice-save");
  if (save) save.textContent = "Salvar alterações";
  const cancel = $("#invoice-cancel");
  if (cancel) cancel.hidden = false;
  renderInvoiceItems();
  showView("faturas");
}

/* ---------- eventos de negócio ---------- */

$("#favorecido-cancel")?.addEventListener("click", resetFavorecidoForm);
$("#catalog-cancel")?.addEventListener("click", resetCatalogForm);
$("#time-cancel")?.addEventListener("click", resetTimeForm);
$("#invoice-cancel")?.addEventListener("click", resetInvoiceForm);

$("#favorecido-form")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const f = ev.target;
  const payload = {
    name: f.name.value.trim(),
    kind: f.kind.value,
    document: f.document.value.trim(),
    phone: f.phone.value.trim(),
    email: f.email.value.trim(),
    notes: f.notes.value,
    active: f.active.checked,
    payment_terms_days: Number(f.payment_terms_days.value || 0),
    credit_limit: parseBRL(f.credit_limit.value),
  };
  if (!Number.isFinite(payload.credit_limit)) {
    message("Confira o limite de crédito.", true);
    return;
  }
  try {
    if (f.id.value) {
      await call("update_favorecido", { favorecidoId: Number(f.id.value), favorecido: payload });
      message("Favorecido atualizado.");
    } else {
      await call("create_favorecido", { profileId: state.profileId, favorecido: payload });
      message("Favorecido criado.");
    }
    resetFavorecidoForm();
    await loadAll();
  } catch (err) { message(String(err), true); }
});

$("#catalog-form")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const f = ev.target;
  const payload = {
    name: f.name.value.trim(),
    kind: f.kind.value,
    unit_price: parseBRL(f.unit_price.value),
    unit: f.unit.value.trim() || "UN",
    description: f.description.value,
    tax_code: f.tax_code.value.trim(),
    // --- dados fiscais (NFS-e/NF-e) ---
    cnae_code: f.cnae_code.value.trim(),
    service_code: f.service_code.value.trim(),
    lc116_item: f.lc116_item.value.trim(),
    nbs_code: f.nbs_code.value.trim(),
    iss_rate_bp: parsePercentBp(f.iss_rate.value),
    iss_exigibility: f.iss_exigibility.value,
    service_municipality_code: f.service_municipality_code.value.trim(),
    gtin: f.gtin.value.trim(),
    sku: f.sku.value.trim(),
    ncm: f.ncm.value.trim(),
    cest: f.cest.value.trim(),
    cfop: f.cfop.value.trim(),
    tax_regime_code: f.tax_regime_code.value.trim(),
    tax_origin: f.tax_origin.value,
    icms_rate_bp: parsePercentBp(f.icms_rate.value),
    ipi_rate_bp: parsePercentBp(f.ipi_rate.value),
    pis_rate_bp: parsePercentBp(f.pis_rate.value),
    pis_cst: f.pis_cst.value.trim(),
    cofins_rate_bp: parsePercentBp(f.cofins_rate.value),
    cofins_cst: f.cofins_cst.value.trim(),
    c_class_trib: f.c_class_trib.value.trim(),
    ibs_rate_bp: parsePercentBp(f.ibs_rate.value),
    cbs_rate_bp: parsePercentBp(f.cbs_rate.value),
    cst_ibs_cbs: f.cst_ibs_cbs.value.trim(),
    ibs_uf_rate_bp: parsePercentBp(f.ibs_uf_rate.value),
    ibs_mun_rate_bp: parsePercentBp(f.ibs_mun_rate.value),
    ibs_cbs_bc_reduction_bp: parsePercentBp(f.ibs_cbs_bc_reduction_rate.value),
    ibs_cbs_aliquot_reduction_bp: parsePercentBp(f.ibs_cbs_aliquot_reduction_rate.value),
    ibs_cbs_presumed_credit_code: f.ibs_cbs_presumed_credit_code.value.trim(),
    ibs_cbs_presumed_credit_bp: parsePercentBp(f.ibs_cbs_presumed_credit_rate.value),
    stock_qty_milli: parseQtyMilli(f.stock_qty.value || "0"),
    min_stock_milli: parseQtyMilli(f.min_stock.value || "0"),
    active: f.active.checked,
  };
  if (!Number.isFinite(payload.stock_qty_milli) || !Number.isFinite(payload.min_stock_milli)) {
    message("Confira as quantidades de estoque.", true);
    return;
  }
  if (!Number.isFinite(payload.unit_price)) {
    message("Confira o preço unitário.", true);
    return;
  }
  const rateFields = ["iss_rate_bp", "icms_rate_bp", "ipi_rate_bp", "pis_rate_bp", "cofins_rate_bp", "ibs_rate_bp", "cbs_rate_bp", "ibs_uf_rate_bp", "ibs_mun_rate_bp", "ibs_cbs_bc_reduction_bp", "ibs_cbs_aliquot_reduction_bp", "ibs_cbs_presumed_credit_bp"];
  if (rateFields.some((key) => !Number.isFinite(payload[key]))) {
    message("Confira as alíquotas fiscais (percentual, ex.: 5,00).", true);
    return;
  }
  try {
    if (f.id.value) {
      await call("update_catalog_item", { itemId: Number(f.id.value), item: payload });
      message("Item atualizado.");
    } else {
      await call("create_catalog_item", { profileId: state.profileId, item: payload });
      message("Item criado.");
    }
    resetCatalogForm();
    await loadAll();
  } catch (err) { message(String(err), true); }
});

$("#time-form")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const f = ev.target;
  const payload = {
    description: f.description.value.trim(),
    work_date: f.work_date.value,
    hours_milli: parseQtyMilli(f.hours.value),
    hourly_rate: parseBRL(f.hourly_rate.value),
    favorecido_id: f.favorecido_id.value ? Number(f.favorecido_id.value) : null,
    cost_center_id: null,
    invoice_id: null,
  };
  if (!Number.isFinite(payload.hours_milli)) {
    message("Informe as horas trabalhadas.", true);
    return;
  }
  if (!Number.isFinite(payload.hourly_rate)) {
    message("Confira o valor-hora.", true);
    return;
  }
  try {
    if (f.id.value) {
      await call("update_time_entry", { entryId: Number(f.id.value), entry: payload });
      message("Apontamento atualizado.");
    } else {
      await call("create_time_entry", { profileId: state.profileId, entry: payload });
      message("Apontamento criado.");
    }
    resetTimeForm();
    await loadAll();
  } catch (err) { message(String(err), true); }
});

$("#invoice-add-catalog")?.addEventListener("click", () => {
  const sel = $("#invoice-catalog-item");
  const item = state.catalogItems.find((i) => i.id === Number(sel?.value));
  if (!item) {
    message("Escolha um item do catálogo.", true);
    return;
  }
  addCatalogItemToCart(item, $("#invoice-catalog-qty")?.value || "1");
});

$("#invoice-search")?.addEventListener("input", renderInvoicePdvGrid);

function stepPdvQty(input, deltaMilli) {
  if (!input) return;
  const current = parseQtyMilli(input.value || "1");
  const base = Number.isFinite(current) && current > 0 ? current : 1000;
  input.value = formatQtyMilli(Math.max(1000, base + deltaMilli));
}
$("#invoice-qty-plus")?.addEventListener("click", () => stepPdvQty($("#invoice-pdv-qty"), 1000));
$("#invoice-qty-minus")?.addEventListener("click", () => stepPdvQty($("#invoice-pdv-qty"), -1000));

document
  .querySelector('#invoice-form [name="discount_amount"]')
  ?.addEventListener("input", renderInvoiceItems);

$("#invoice-add-custom")?.addEventListener("click", () => {
  const desc = $("#invoice-custom-desc")?.value.trim() || "";
  if (!desc) {
    message("Descreva o item avulso.", true);
    return;
  }
  const qtyText = $("#invoice-custom-qty")?.value || "1";
  const price = parseBRL($("#invoice-custom-price")?.value || "0");
  state.invoiceItems.push({
    label: desc,
    qtyText,
    unit_price: Number.isFinite(price) ? price : 0,
    spec: {
      description: desc,
      qty: qtyText,
      unit_price: Number.isFinite(price) ? price : 0,
      kind: "custom",
      tax_code: $("#invoice-custom-tax")?.value.trim() || "",
    },
  });
  renderInvoiceItems();
});

$("#invoice-add-time")?.addEventListener("click", () => {
  const sel = $("#invoice-time-entry");
  const entry = state.timeEntries.find((e) => e.id === Number(sel?.value));
  if (!entry) {
    message("Escolha um apontamento não faturado.", true);
    return;
  }
  state.invoiceItems.push({
    label: entry.description,
    qtyText: formatQtyMilli(entry.hours_milli),
    unit_price: entry.hourly_rate,
    spec: { time_entry_id: entry.id },
  });
  renderInvoiceItems();
});

$("#invoice-save")?.addEventListener("click", async () => {
  const f = $("#invoice-form");
  if (!f) return;
  if (!state.invoiceItems.length && !f.id.value) {
    message("Adicione pelo menos um item.", true);
    return;
  }
  if (!f.favorecido_id.value) {
    message("Escolha o cliente.", true);
    return;
  }
  const discountAmount = parseBRL(f.discount_amount.value);
  if (!Number.isFinite(discountAmount) || discountAmount < 0) {
    message("Confira o desconto.", true);
    return;
  }
  const header = {
    favorecido_id: Number(f.favorecido_id.value),
    issue_date: f.issue_date.value,
    due_date: f.due_date.value,
    account_id: f.account_id.value ? Number(f.account_id.value) : null,
    category_id: f.category_id.value ? Number(f.category_id.value) : null,
    cost_center_id: null,
    notes: f.notes.value,
    pix_key: f.pix_key.value.trim(),
    discount_amount: discountAmount,
    doc_kind: "invoice",
  };
  try {
    if (f.id.value) {
      await call("update_invoice_header", { invoiceId: Number(f.id.value), header });
      message("Fatura atualizada (itens são mantidos do rascunho).");
    } else {
      await call("create_invoice", {
        profileId: state.profileId,
        header,
        items: state.invoiceItems.map((item) => item.spec),
      });
      message("Rascunho de fatura salvo!");
    }
    resetInvoiceForm();
    await loadAll();
    showView("faturas");
  } catch (err) { message(String(err), true); }
});

/* ================= boot ================= */

let authMode = "login";

function showAuthOverlay(registered, knownUsername = "") {
  authMode = registered ? "login" : "register";
  const overlay = $("#auth-overlay");
  if (!overlay) return;
  const title = $("#auth-title");
  if (title) title.textContent = registered ? "Entrar no Money 2026" : "Criar acesso inicial";
  const submit = $("#auth-submit");
  if (submit) submit.textContent = registered ? "Entrar" : "Criar usuário e entrar";
  $("#auth-confirm-row")?.classList.toggle("hidden", registered);
  $("#auth-username-row")?.classList.remove("hidden");
  const usernameReq = $("#auth-username");
  if (usernameReq) usernameReq.required = true;
  const pwLabel = $("#auth-password-label");
  if (pwLabel) pwLabel.textContent = "Senha";
  const cfLabel = $("#auth-confirm-label");
  if (cfLabel) cfLabel.textContent = "Confirmar senha";
  $("#auth-forgot")?.classList.toggle("hidden", !registered);
  $("#auth-back")?.classList.add("hidden");
  const confirm = $("#auth-confirm");
  if (confirm) confirm.required = !registered;
  const usernameInput = $("#auth-username");
  if (usernameInput && !usernameInput.value) usernameInput.value = knownUsername || "";
  const msg = $("#auth-message");
  if (msg) {
    msg.textContent = registered
      ? ""
      : "Primeiro acesso: defina o usuário local e a senha (mínimo de 6 caracteres).";
  }
  overlay.classList.remove("hidden");
  setTimeout(() => usernameInput?.focus(), 0);
}

$("#auth-form")?.addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const username = $("#auth-username")?.value.trim() || "";
  const password = $("#auth-password")?.value || "";
  const msg = $("#auth-message");
  const submit = $("#auth-submit");
  if (submit?.disabled) return;
  if (submit) {
    submit.disabled = true;
    submit.dataset.label = submit.textContent;
    submit.textContent = authMode === "register" ? "Criando acesso…" : "Verificando senha…";
  }
  if (msg) msg.textContent = "";
  try {
    if (authMode === "forgot") {
      const confirm = $("#auth-confirm")?.value || "";
      if (password !== confirm) {
        if (msg) msg.textContent = "As senhas não conferem.";
        return;
      }
      await call("reset_password", { password });
    } else if (authMode === "register") {
      const confirm = $("#auth-confirm")?.value || "";
      if (password !== confirm) {
        if (msg) msg.textContent = "As senhas não conferem.";
        return;
      }
      await call("register_user", { username, password });
    } else {
      await call("login_user", { username, password });
    }
    $("#auth-overlay")?.classList.add("hidden");
    const pw = $("#auth-password");
    if (pw) pw.value = "";
    const cf = $("#auth-confirm");
    if (cf) cf.value = "";
    await initAfterLogin();
  } catch (err) {
    if (msg) msg.textContent = String(err);
    const pw = $("#auth-password");
    if (pw) {
      pw.value = "";
      pw.focus();
    }
  } finally {
    if (submit) {
      submit.disabled = false;
      submit.textContent = submit.dataset.label || submit.textContent;
    }
  }
});

$("#auth-forgot")?.addEventListener("click", () => {
  authMode = "forgot";
  const title = $("#auth-title");
  if (title) title.textContent = "Redefinir senha";
  const submit = $("#auth-submit");
  if (submit) submit.textContent = "Redefinir e entrar";
  $("#auth-username-row")?.classList.add("hidden");
  const usernameInput = $("#auth-username");
  if (usernameInput) usernameInput.required = false;
  const pwLabel = $("#auth-password-label");
  if (pwLabel) pwLabel.textContent = "Nova senha";
  const cfLabel = $("#auth-confirm-label");
  if (cfLabel) cfLabel.textContent = "Confirmar nova senha";
  $("#auth-confirm-row")?.classList.remove("hidden");
  const confirm = $("#auth-confirm");
  if (confirm) confirm.required = true;
  $("#auth-forgot")?.classList.add("hidden");
  $("#auth-back")?.classList.remove("hidden");
  const msg = $("#auth-message");
  if (msg) {
    msg.textContent =
      "Redefinição local: quem tem acesso a este computador pode definir uma nova senha (o banco em si não é criptografado).";
  }
  $("#auth-password")?.focus();
});

$("#auth-back")?.addEventListener("click", async () => {
  try {
    const status = await call("auth_status");
    showAuthOverlay(status.registered, status.username || "");
  } catch {
    showAuthOverlay(true, "");
  }
});

$("#lock-btn")?.addEventListener("click", async () => {
  try {
    await call("lock_session");
  } catch {
    /* recarrega bloqueado de qualquer forma */
  }
  window.location.reload();
});

async function boot() {
  if (!invoke) {
    $("#auth-overlay")?.classList.add("hidden");
    $("#status").textContent = "rode pelo app Money 2026 (desktop/mobile)";
    message("Abra pelo aplicativo Money 2026 para usar os cadastros.", true);
    return;
  }
  try {
    const auth = await call("auth_status");
    if (!auth.unlocked) {
      showAuthOverlay(auth.registered, auth.username || "");
      return;
    }
    await initAfterLogin();
  } catch (err) {
    message(String(err), true);
  }
}

async function initAfterLogin() {
  try {
    const status = await call("app_status");
    $("#status").textContent = `núcleo v${status.core_version} · schema v${status.schema_version}`;
    $("#statusbar-db").textContent = status.database;
    updateReconcileBar();
    const aboutVersion = $("#about-version");
    if (aboutVersion) aboutVersion.textContent = `v${status.app_version}`;
    const aboutCore = $("#about-core");
    if (aboutCore) aboutCore.textContent = `v${status.core_version}`;
    const aboutSchema = $("#about-schema");
    if (aboutSchema) aboutSchema.textContent = `v${status.schema_version}`;
    const aboutDb = $("#about-db");
    if (aboutDb) aboutDb.textContent = status.database;
    const backupDbPath = $("#backup-db-path");
    if (backupDbPath) backupDbPath.textContent = status.database;
    const passwordUsername = $("#password-username");
    if (passwordUsername) {
      try {
        const auth = await call("auth_status");
        passwordUsername.textContent = auth.username || "—";
      } catch {
        passwordUsername.textContent = "—";
      }
    }
    const aboutPlatform = $("#about-platform");
    if (aboutPlatform) {
      aboutPlatform.textContent =
        navigator.userAgentData?.platform || navigator.platform || navigator.userAgent || "—";
    }

    await loadProfiles();
    if (!state.profiles.length) {
      await call("create_profile", { name: "Pessoal", kind: "personal", annualLimit: 0 });
      await loadProfiles();
    }
    const dateInput = document.querySelector('#txn-form [name="date"]');
    if (dateInput) dateInput.value = todayISO();
    setAccountConditionalFields();
    setTxnConditionalFields();
    await loadAll();
    resetAccountForm();
    resetCategoryForm();
    resetTxnForm();
    resetProfileForm();
    resetFavorecidoForm();
    resetCatalogForm();
    resetTimeForm();
    resetInvoiceForm();
    resetQuoteForm();
    resetInvestmentAssetForm();
    clearNfePreview();
    const meiYear = document.querySelector('#mei-form [name="year"]');
    if (meiYear) meiYear.value = String(new Date().getFullYear());
    const meiMonth = document.querySelector('#mei-form [name="month"]');
    if (meiMonth) meiMonth.value = String(new Date().getMonth() + 1);
    message("Pronto.");
    // Checagem silenciosa de atualizações no GitHub pouco após abrir.
    setTimeout(() => {
      refreshUpdateStatus(true).catch(() => {});
    }, 3000);
  } catch (err) {
    message(String(err), true);
  }
}

boot();
