"use strict";

// Money 2026 — SPA (hash-routes). Gráficos em <canvas> puro (roda offline).

const app = document.getElementById("app");

let cache = { accounts: [], categories: [], profiles: [], profileId: null };

// ---------- utilitários ----------

function fmtMinor(minor) {
  const neg = minor < 0;
  const abs = Math.abs(minor);
  const reaisInt = Math.trunc(abs / 100);
  const cents = abs % 100;
  const intStr = String(reaisInt).replace(/\B(?=(\d{3})+(?!\d))/g, ".");
  const centsStr = String(cents).padStart(2, "0");
  return (neg ? "-" : "") + "R$ " + intStr + "," + centsStr;
}

function parseBRL(text) {
  const cleaned = String(text || "").trim().replace(/R\$\s?/, "").replace(/\u00a0/g, "");
  if (cleaned === "" || cleaned === "-") return null;
  // Normaliza separadores pt-BR: 1.234,56 -> 1234.56
  const normalized = cleaned.includes(",")
    ? cleaned.replace(/\./g, "").replace(",", ".")
    : cleaned.replace(/\./g, "");
  const parts = normalized.split(".");
  if (parts.length > 2) return null;
  const intPart = parts[0];
  if (intPart === "" || intPart === "-") return null;
  const decPart = parts[1] || "";
  if (decPart.length > 2) return null; // sem arredondamento silencioso
  const sign = intPart.startsWith("-") ? -1 : 1;
  const intAbs = intPart.replace("-", "");
  if (!/^\d+$/.test(intAbs)) return null;
  if (decPart && !/^\d+$/.test(decPart)) return null;
  const decPadded = (decPart + "00").slice(0, 2);
  const total = (parseInt(intAbs || "0", 10) * 100 + parseInt(decPadded, 10)) * sign;
  if (!Number.isFinite(total)) return null;
  return total;
}

function fmtDate(iso) {
  if (!iso) return "";
  const [y, m, d] = iso.split("-");
  return `${d}/${m}/${y}`;
}

function fmtBytes(bytes) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1).replace(".", ",")} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1).replace(".", ",")} MB`;
}

function fmtDateTime(iso) {
  return iso ? iso.replace("T", " ").slice(0, 16) : "";
}

async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const area = document.createElement("textarea");
    area.value = text;
    document.body.appendChild(area);
    area.select();
    document.execCommand("copy");
    area.remove();
  }
  toast("Caminho copiado!");
}

function todayISO() {
  const d = new Date();
  const pad = (n) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

function esc(text) {
  const div = document.createElement("div");
  div.textContent = text == null ? "" : String(text);
  return div.innerHTML;
}

let descriptionIndex = null;
let descriptionIndexPromise = null;

function invalidateDescriptionIndex() {
  descriptionIndex = null;
  descriptionIndexPromise = null;
}

async function api(url, options = {}) {
  const res = await fetch(url, {
    headers: { "Content-Type": "application/json" },
    ...options,
  });
  if (res.status === 401 && !url.startsWith("/api/auth")) {
    window.location.href = "/login";
    throw new Error("Sessão expirada");
  }
  const body = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(body.error || `HTTP ${res.status}`);
  if (options.method && options.method !== "GET"
      && /^\/api\/(transactions|titles|import|maintenance)\b/.test(url)) {
    invalidateDescriptionIndex();
  }
  return body;
}

// Índice completo (JSON) de descrições do extrato + títulos, carregado uma vez.
async function loadDescriptionIndex() {
  if (descriptionIndex) return descriptionIndex;
  if (!descriptionIndexPromise) {
    descriptionIndexPromise = (async () => {
      const [txns, titles] = await Promise.all([
        api("/api/transactions/descriptions?limit=0"),
        api("/api/titles/descriptions?limit=0").catch(() => []),
      ]);
      const merged = new Map();
      for (const row of [...txns, ...titles]) {
        const current = merged.get(row.description);
        if (current) current.count += row.count;
        else merged.set(row.description, {
          description: row.description,
          count: row.count,
        });
      }
      descriptionIndex = Array.from(merged.values());
      return descriptionIndex;
    })().finally(() => { descriptionIndexPromise = null; });
  }
  return descriptionIndexPromise;
}

function filterDescriptions(items, query, limit = 20) {
  const needle = (query || "").trim().toUpperCase();
  let rows = items;
  if (needle) {
    rows = items.filter((row) => row.description.toUpperCase().includes(needle));
    rows.sort((a, b) => {
      const aPrefix = a.description.toUpperCase().startsWith(needle) ? 0 : 1;
      const bPrefix = b.description.toUpperCase().startsWith(needle) ? 0 : 1;
      if (aPrefix !== bPrefix) return aPrefix - bPrefix;
      return b.count - a.count || a.description.localeCompare(b.description);
    });
  } else {
    rows = items.slice().sort(
      (a, b) => b.count - a.count || a.description.localeCompare(b.description)
    );
  }
  return rows.slice(0, limit);
}

function renderDescriptionOptions(datalist, rows) {
  if (!datalist) return;
  datalist.textContent = "";
  for (const row of rows || []) {
    const option = document.createElement("option");
    option.value = row.description;
    if (row.count > 1) option.label = `${row.count} usos`;
    datalist.appendChild(option);
  }
}

// Autocomplete local sobre o índice completo de descrições.
function wireDescriptionAutocomplete(input, datalistId) {
  if (!input) return;
  const datalist = document.getElementById(datalistId);
  if (!datalist) return;
  let timer = null;
  const load = async (query) => {
    try {
      const items = await loadDescriptionIndex();
      renderDescriptionOptions(datalist, filterDescriptions(items, query));
    } catch (e) {}
  };
  input.setAttribute("list", datalistId);
  input.addEventListener("input", () => {
    clearTimeout(timer);
    timer = setTimeout(() => load(input.value), 200);
  });
  input.addEventListener("focus", () => load(input.value));
}

async function refreshCache() {
  const [accounts, categories, profiles, status, costCenters] = await Promise.all([
    api("/api/accounts"),
    api("/api/categories"),
    api("/api/profiles"),
    api("/api/auth/status"),
    api("/api/cost-centers").catch(() => []),
  ]);
  cache = {
    accounts,
    categories,
    profiles,
    profileId: status.profile_id,
    costCenters,
  };
  renderProfileSelect();
  updateNavForProfile();
}

function profileName(id) {
  const p = cache.profiles.find((x) => x.id === id);
  return p ? p.name : "?";
}

function currentProfile() {
  return cache.profiles.find((x) => x.id === cache.profileId) || null;
}

function accountName(id) {
  const a = cache.accounts.find((x) => x.id === id);
  return a ? a.name : "?";
}

const ACCOUNT_TYPE_LABELS = {
  bank: "Banco",
  credit: "Cartão de crédito",
  cash: "Dinheiro",
  asset: "Ativo",
  investment: "Investimento",
  savings: "Poupança",
  wallet: "Carteira digital",
  loan: "Empréstimo",
};

function accountTypeLabel(type) {
  return ACCOUNT_TYPE_LABELS[type] || type;
}

function categoryName(id) {
  const c = cache.categories.find((x) => x.id === id);
  return c ? c.name : "?";
}

const THEME_KEY = "money99-theme";
const THEME_OPTIONS = [
  { value: "forest", label: "Floresta" },
  { value: "midnight", label: "Midnight" },
  { value: "sunset", label: "Sunset" },
  { value: "deep-ocean", label: "Deep Ocean" },
];

function applyTheme(theme = "forest") {
  const safeTheme = THEME_OPTIONS.some((item) => item.value === theme) ? theme : "forest";
  document.body.dataset.theme = safeTheme;
  localStorage.setItem(THEME_KEY, safeTheme);
}

function initTheme() {
  const saved = localStorage.getItem(THEME_KEY) || "forest";
  applyTheme(saved);
}

function updateNavForProfile() {
  const profile = currentProfile();
  const isBusiness = Boolean(profile && profile.kind === "business");
  document.querySelectorAll('#main-nav a[href="#/mei"], #main-nav a[href="#/business"]').forEach((el) => {
    el.style.display = isBusiness ? "" : "none";
  });
}

function renderProfileSelect() {
  const sel = document.getElementById("profile-select");
  if (!sel) return;
  sel.innerHTML = cache.profiles.map((p) =>
    `<option value="${p.id}" ${p.id === cache.profileId ? "selected" : ""}>${esc(p.name)}</option>`
  ).join("");
}

async function switchProfile(profileId) {
  await api("/api/auth/profile", {
    method: "PUT",
    body: JSON.stringify({ profile_id: Number(profileId) }),
  });
  cache.profileId = Number(profileId);
  invalidateDescriptionIndex();
  await refreshCache();
  navigate();
}

function wireProfileSelect() {
  const sel = document.getElementById("profile-select");
  if (!sel || sel._wired) return;
  sel._wired = true;
  sel.addEventListener("change", (ev) => switchProfile(ev.target.value));
}

function selectOptions(items, selectedId) {
  return items.map((i) =>
    `<option value="${i.id}" ${i.id === selectedId ? "selected" : ""}>${esc(i.name)}</option>`
  ).join("");
}

function syncGridColumns(root = document) {
  root.querySelectorAll("table.grid").forEach((table) => {
    const row = table.querySelector("thead tr, tbody tr");
    const columns = row ? row.children.length : 0;
    if (columns > 0) {
      table.style.setProperty("--grid-columns", String(columns));
    }
  });
}

// ---------- componentes ----------

// Abre relatórios dentro do app (overlay com iframe), sem navegador externo.
function openReport(path) {
  let overlay = document.getElementById("report-overlay");
  if (!overlay) {
    overlay = document.createElement("div");
    overlay.id = "report-overlay";
    overlay.className = "report-overlay";
    overlay.innerHTML = `
      <div class="report-overlay-bar">
        <strong>Relatório</strong>
        <span class="report-overlay-spacer"></span>
        <button type="button" data-action="print">Salvar como PDF / Imprimir</button>
        <button type="button" class="btn-link" data-action="close">Fechar</button>
      </div>
      <iframe class="report-overlay-frame" title="Relatório"></iframe>`;
    document.body.appendChild(overlay);
    overlay.querySelector('[data-action="close"]').addEventListener("click", closeReport);
    overlay.querySelector('[data-action="print"]').addEventListener("click", () => {
      const frame = overlay.querySelector("iframe");
      try {
        frame.contentWindow.focus();
        frame.contentWindow.print();
      } catch (err) {
        toast("Use o botão de imprimir do relatório", true);
      }
    });
  }
  overlay.hidden = false;
  overlay.querySelector("iframe").src = path;
}

function closeReport() {
  const overlay = document.getElementById("report-overlay");
  if (!overlay) return;
  overlay.hidden = true;
  overlay.querySelector("iframe").src = "about:blank";
}

function toast(message, isError = false, action = null) {
  let el = document.getElementById("toast");
  if (!el) {
    el = document.createElement("div");
    el.id = "toast";
    document.body.appendChild(el);
  }
  el.innerHTML = "";
  const span = document.createElement("span");
  span.textContent = message;
  el.appendChild(span);
  if (action && action.label && typeof action.onClick === "function") {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "toast-action";
    btn.textContent = action.label;
    btn.addEventListener("click", () => {
      clearTimeout(el._timer);
      el.style.display = "none";
      action.onClick();
    });
    el.appendChild(btn);
  }
  el.className = isError ? "toast toast-error" : "toast";
  el.style.display = "block";
  clearTimeout(el._timer);
  el._timer = setTimeout(() => { el.style.display = "none"; }, action ? 5000 : 3000);
}

function shouldUppercaseField(el) {
  if (!el || !(el instanceof HTMLElement)) return false;
  if (el.matches('input[type="password"], input[type="hidden"], input[type="date"], input[type="file"], input[type="number"], input[type="checkbox"], input[type="radio"]')) return false;
  if (el.matches("select")) return false;
  if (el.dataset.keepCase === "true") return false;
  const name = (el.getAttribute("name") || el.getAttribute("data-field") || el.id || "").toLowerCase();
  if (name.includes("password") || name.includes("senha")) return false;
  return el.matches('input:not([type]), input[type="text"], input[type="search"], input[type="email"], input[type="tel"], textarea');
}

function shouldSpellcheckField(el) {
  if (!el || !shouldUppercaseField(el)) return false;
  if (el.dataset.spellcheck === "false") return false;
  const name = (el.getAttribute("name") || el.getAttribute("data-field") || el.id || "").toLowerCase();
  if (["cnpj", "document", "phone", "email", "amount", "annual_limit", "credit_limit", "confirm"].some((k) => name.includes(k))) return false;
  return true;
}

function applyTextFieldEnhancements(root = document) {
  const fields = root.querySelectorAll('input:not([type]), input[type="text"], input[type="search"], input[type="email"], input[type="tel"], textarea');
  fields.forEach((el) => {
    const uppercase = shouldUppercaseField(el);
    if (uppercase) {
      // Exibição já é maiúscula via CSS; normaliza o valor sem quebrar o corretor ao digitar.
      if (el.value) el.value = el.value.toUpperCase();
      if (!el._uppercaseWired) {
        el._uppercaseWired = true;
        el.addEventListener("blur", () => {
          if (el.value) el.value = el.value.toUpperCase();
        });
        el.form?.addEventListener("submit", () => {
          if (el.value) el.value = el.value.toUpperCase();
        });
      }
    }
    if (uppercase && shouldSpellcheckField(el)) {
      // O corretor nativo do WebView2 fica desligado; o sublinhado e as
      // sugestoes vem do Hunspell/WASM embarcado (js/spellcheck.js).
      el.setAttribute("spellcheck", "false");
      el.setAttribute("lang", "pt-BR");
      el.setAttribute("autocorrect", "off");
      window.MoneySpell?.enhance(el);
    } else if (el.matches('input, textarea')) {
      el.setAttribute("spellcheck", "false");
      if (el.getAttribute("name") !== "password") el.setAttribute("autocorrect", "off");
      window.MoneySpell?.detach(el);
    }
  });
  window.MoneySpell?.prune();
}

function focusFirstInput(root = document) {
  applyTextFieldEnhancements(root);
  const field = root.querySelector(
    'input:not([type="hidden"]):not([disabled]), select:not([disabled]), textarea:not([disabled])',
  );
  if (field) {
    requestAnimationFrame(() => {
      try {
        field.focus({ preventScroll: true });
      } catch (e) {
        field.focus();
      }
    });
  }
}

function confirmAction(message) {
  return window.confirm(message);
}

function setSubmitState(form, isBusy, label = "Salvar") {
  const submit = form.querySelector('button[type="submit"]');
  if (!submit) return;
  submit.disabled = isBusy;
  submit.dataset.defaultLabel = submit.dataset.defaultLabel || submit.textContent;
  submit.textContent = isBusy ? `${label}...` : submit.dataset.defaultLabel;
}

function applyScreenShortcut(ev) {
  const active = ev.target instanceof HTMLElement ? ev.target : null;
  const isTextField = active && (active.matches("input, select, textarea") || active.isContentEditable);

  if (isTextField) {
    return;
  }

  const key = (ev.key || "").toLowerCase();
  const route = (location.hash || "#/painel").split("?")[0];

  if (key === "n") {
    ev.preventDefault();
    if (route === "#/contas") {
      document.querySelector('#account-form [name="name"]')?.focus();
      return;
    }
    if (route === "#/extrato") {
      document.querySelector('#entry-form [name="date"]')?.focus();
      return;
    }
    if (route === "#/config") {
      document.querySelector('#profile-form [name="name"]')?.focus();
    }
    return;
  }

  if (key === "e" && route === "#/extrato") {
    ev.preventDefault();
    const firstEdit = document.querySelector('tr[data-id] [data-action="edit"]');
    if (firstEdit) {
      firstEdit.click();
    }
  }
}

document.addEventListener("keydown", (ev) => {
  const active = ev.target instanceof HTMLElement ? ev.target : null;
  const form = active ? active.closest("form") : null;

  if ((ev.ctrlKey || ev.metaKey) && (ev.key === "Enter" || ev.key === "NumpadEnter")) {
    if (form) {
      ev.preventDefault();
      if (typeof form.requestSubmit === "function") {
        form.requestSubmit();
      } else {
        form.querySelector('button[type="submit"]')?.click();
      }
      return;
    }
    const saveButton = active ? active.closest("[data-action='save']") : null;
    if (saveButton) {
      ev.preventDefault();
      saveButton.click();
    }
    return;
  }

  if (ev.key === "Escape") {
    const overlay = document.getElementById("report-overlay");
    if (overlay && !overlay.hidden) {
      ev.preventDefault();
      closeReport();
      return;
    }
    const cancelButton = active ? active.closest("[data-action='cancel']") : null;
    if (cancelButton) {
      ev.preventDefault();
      cancelButton.click();
      return;
    }
    const editingRow = active ? active.closest("tr.editing") : null;
    if (editingRow) {
      const cancel = editingRow.querySelector('[data-action="cancel"]');
      if (cancel) {
        ev.preventDefault();
        cancel.click();
      }
    }
    return;
  }

  applyScreenShortcut(ev);
});

// ---------- movimentação: etapas em abas ----------

const MOVIMENTACAO_TABS = [
  { key: "contas", href: "#/contas", label: "Conta", hint: "cadastre e veja saldos" },
  { key: "extrato", href: "#/extrato", label: "Extrato", hint: "lance e categorize" },
  { key: "importar", href: "#/importar", label: "Importar", hint: "traga do banco" },
];

function movimentacaoTabs(active) {
  const items = MOVIMENTACAO_TABS.map((step, index) => {
    const isActive = step.key === active;
    return `
      <a class="flow-tab ${isActive ? "active" : ""}" href="${step.href}"
         ${isActive ? 'aria-current="page"' : ""}>
        <span class="flow-step">${index + 1}</span>
        <span class="flow-tab-text">${step.label}<small>${step.hint}</small></span>
      </a>`;
  }).join("");
  return `
    <nav class="flow-tabs" aria-label="Etapas de movimentação">
      <span class="flow-title">Movimentação</span>
      ${items}
    </nav>`;
}

// ---------- vista: contas ----------

async function viewAccounts() {
  const accounts = cache.accounts;
  const rows = accounts
    .map(
      (a) => `
      <tr data-id="${a.id}">
        <td data-field="name">${esc(a.name)}</td>
        <td data-field="type">${esc(accountTypeLabel(a.type))}</td>
        <td class="num ${a.balance < 0 ? "neg" : ""}">${fmtMinor(a.balance)}</td>
        <td class="num ${a.future < 0 ? "neg" : a.future > 0 ? "pos" : "muted"}"
            title="Lançamentos futuros">${a.future ? fmtMinor(a.future) : "—"}</td>
        <td class="num">${a.credit_limit > 0 ? fmtMinor(a.credit_limit) : "—"}</td>
        <td class="cell-actions">
          ${a.type === "credit" ? '<button class="btn-link" data-action="card-invoices">Faturas</button>' : ""}
          <button class="btn-link" data-action="edit">Editar</button>
          <button class="btn-link danger" data-action="delete">Excluir</button>
        </td>
      </tr>`,
    )
    .join("");

  app.innerHTML = `
    ${movimentacaoTabs("contas")}
    <h2>Contas</h2>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Nome</th><th>Tipo</th><th class="num">Saldo</th>
          <th class="num" title="Lançamentos futuros">Futuros</th>
          <th class="num">Limite</th><th></th></tr></thead>
        <tbody>${rows || '<tr><td colspan="6" class="placeholder">Nenhuma conta. Crie a primeira abaixo.</td></tr>'}</tbody>
      </table>
    </div>
    <h3>Nova conta</h3>
    <form id="account-form" class="form-row form-flex">
      <label>Nome <input name="name" required maxlength="120"></label>
      <label>Tipo
        <select name="type">
          <option value="bank">Banco</option>
          <option value="credit">Cartão de crédito</option>
          <option value="cash">Dinheiro</option>
          <option value="asset">Ativo</option>
          <option value="investment">Investimento</option>
          <option value="savings">Poupança</option>
          <option value="wallet">Carteira digital</option>
          <option value="loan">Empréstimo</option>
        </select>
      </label>
      <label>Limite de crédito <input name="credit_limit" value="0,00" class="num"></label>
      <label>Fechamento (dia) <input name="closing_day" type="number" min="1" max="31" class="num" placeholder="cartão"></label>
      <label>Vencimento (dia) <input name="due_day" type="number" min="1" max="31" class="num" placeholder="cartão"></label>
      <label>Taxa do empréstimo (% a.m.) <input name="loan_monthly_rate" value="0" class="num"></label>
      <label>Parcela mínima <input name="loan_min_payment" value="0,00" class="num"></label>
      <button type="submit">Criar</button>
    </form>`;

  focusFirstInput(document.getElementById("account-form"));

  document.getElementById("account-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const form = ev.target;
    const limit = parseBRL(form.credit_limit.value) ?? 0;
    setSubmitState(form, true, "Criando");
    try {
      await api("/api/accounts", {
        method: "POST",
        body: JSON.stringify({
          name: form.name.value,
          type: form.type.value,
          credit_limit: limit,
          closing_day: form.closing_day.value ? Number(form.closing_day.value) : null,
          due_day: form.due_day.value ? Number(form.due_day.value) : null,
          loan_monthly_rate: (form.loan_monthly_rate.value || "0").replace(",", "."),
          loan_min_payment: parseBRL(form.loan_min_payment.value) ?? 0,
        }),
      });
      await refreshCache();
      viewAccounts();
      toast("Conta criada!");
    } catch (err) {
      toast(err.message, true);
    } finally {
      setSubmitState(form, false, "Criando");
      focusFirstInput(document.getElementById("account-form"));
    }
  });

  app.querySelectorAll("tr[data-id]").forEach((tr) => {
    const id = Number(tr.dataset.id);
    const cardBtn = tr.querySelector('[data-action="card-invoices"]');
    if (cardBtn) {
      cardBtn.addEventListener("click", () => {
        location.hash = `#/cartao?conta=${id}`;
      });
    }
    tr.querySelector('[data-action="edit"]').addEventListener("click", () => {
      startInlineAccountEdit(tr, cache.accounts.find((x) => x.id === id));
    });
    tr.querySelector('[data-action="delete"]').addEventListener("click", () => {
      startInlineAccountDelete(tr, id);
    });
  });
}

async function viewCardInvoices() {
  const params = new URLSearchParams(location.hash.split("?")[1] || "");
  const creditAccounts = cache.accounts.filter((a) => a.type === "credit");
  const accountId = Number(params.get("conta")) || (creditAccounts[0] && creditAccounts[0].id) || 0;
  const account = creditAccounts.find((a) => a.id === accountId) || null;
  const invoices = accountId
    ? await api(`/api/card-invoices?account_id=${accountId}`).catch(() => [])
    : [];
  const bankAccounts = cache.accounts.filter((a) => a.id !== accountId);
  const statusLabels = { open: "Aberta", closed: "Fechada", paid: "Paga" };
  const rows = (invoices || []).map((inv) => `
    <tr data-card-invoice-id="${inv.id}">
      <td>${fmtDate(inv.period_start)} – ${fmtDate(inv.period_end)}</td>
      <td>${fmtDate(inv.due_date)}${inv.overdue ? ' <span class="badge overdue">vencida</span>' : ""}</td>
      <td class="num">${fmtMinor(inv.total_amount)}</td>
      <td class="num">${fmtMinor(inv.paid_amount)}</td>
      <td class="num">${fmtMinor(inv.remaining_amount)}</td>
      <td>${statusLabels[inv.status] || esc(inv.status)}</td>
      <td class="cell-actions">
        ${inv.remaining_amount > 0 ? '<button class="btn-link" data-action="pay-invoice">Pagar fatura</button>' : ""}
      </td>
    </tr>`).join("");

  app.innerHTML = `
    ${movimentacaoTabs("contas")}
    <h2>Cartão de crédito</h2>
    ${creditAccounts.length ? "" : '<p class="placeholder">Nenhum cartão cadastrado — crie a conta do tipo "Cartão de crédito" em Contas e defina fechamento/vencimento.</p>'}
    ${creditAccounts.length ? `
    <form id="card-account-form" class="form-row form-flex">
      <label>Cartão <select name="account_id">
        ${creditAccounts.map((a) => `<option value="${a.id}" ${a.id === accountId ? "selected" : ""}>${esc(a.name)}</option>`).join("")}
      </select></label>
      <button type="submit">Ver faturas</button>
    </form>
    <p class="section-caption">Limite comprometido (parcelas em aberto):
      <b>${fmtMinor(account?.card_committed || 0)}</b>
      ${account && account.closing_day ? `· fecha dia ${account.closing_day} · vence dia ${account.due_day || "—"}` : "· defina fechamento/vencimento editando a conta"}</p>

    <h3>Nova compra</h3>
    <form id="card-purchase-form" class="form-row form-flex">
      <label>Descrição <input name="description" required maxlength="240"></label>
      <label>Data <input type="date" name="date" value="${todayISO()}" required></label>
      <label>Valor total <input name="amount" class="num" required></label>
      <label>Parcelas <input type="number" name="installments" min="1" max="60" value="1" class="num"></label>
      <label>Categoria <select name="category_id">${categorySelectHtml(null)}</select></label>
      <button type="submit">Lançar compra</button>
    </form>

    <label>Pagar faturas com
      <select id="card-pay-bank">
        ${bankAccounts.map((a) => `<option value="${a.id}">${esc(a.name)}</option>`).join("")}
      </select>
    </label>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Ciclo</th><th>Vencimento</th><th class="num">Total</th>
          <th class="num">Pago</th><th class="num">Saldo</th><th>Status</th><th></th></tr></thead>
        <tbody>${rows || '<tr><td colspan="7" class="placeholder">Sem faturas para este cartão.</td></tr>'}</tbody>
      </table>
    </div>` : ""}`;

  if (!creditAccounts.length) return;
  wireCategorySelect(document.querySelector('#card-purchase-form [name="category_id"]'));
  document.getElementById("card-account-form").addEventListener("submit", (ev) => {
    ev.preventDefault();
    location.hash = `#/cartao?conta=${ev.target.account_id.value}`;
  });
  document.getElementById("card-purchase-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    const amount = parseBRL(f.amount.value);
    if (amount === null || amount <= 0) { toast("Valor inválido", true); return; }
    try {
      await api("/api/card-invoices/purchases", {
        method: "POST",
        body: JSON.stringify({
          account_id: accountId,
          date: f.date.value,
          description: f.description.value,
          amount_cents: amount,
          installments: Number(f.installments.value || 1),
          category_id: f.category_id.value ? Number(f.category_id.value) : null,
        }),
      });
      toast("Compra lançada nas faturas!");
      navigate();
    } catch (err) { toast(err.message, true); }
  });
  app.querySelectorAll("tr[data-card-invoice-id]").forEach((tr) => {
    const btn = tr.querySelector('[data-action="pay-invoice"]');
    if (!btn) return;
    btn.addEventListener("click", async () => {
      const bankId = document.getElementById("card-pay-bank")?.value;
      if (!bankId) { toast("Escolha a conta de origem do pagamento.", true); return; }
      if (!confirmAction("Pagar esta fatura integralmente da conta escolhida?")) return;
      btn.disabled = true;
      try {
        await api(`/api/card-invoices/${tr.dataset.cardInvoiceId}/pay`, {
          method: "POST",
          body: JSON.stringify({ bank_account_id: Number(bankId) }),
        });
        toast("Fatura paga!");
        navigate();
      } catch (err) {
        toast(err.message, true);
        btn.disabled = false;
      }
    });
  });
}

// ---------- vista: extrato ----------

function categorySelectHtml(selectedId, allowEmpty = true) {
  const byParent = new Map();
  (cache.categories || []).forEach((c) => {
    const key = c.parent_id || 0;
    if (!byParent.has(key)) byParent.set(key, []);
    byParent.get(key).push(c);
  });
  const renderLevel = (parentId, depth) => {
    const items = (byParent.get(parentId) || [])
      .slice()
      .sort((a, b) => a.name.localeCompare(b.name, "pt-BR"));
    return items.map((c) => `
      <option value="${c.id}" ${c.id === selectedId ? "selected" : ""}>${"— ".repeat(depth)}${esc(c.name)}</option>` + renderLevel(c.id, depth + 1)).join("");
  };
  return `
    ${allowEmpty ? `<option value="" ${selectedId == null ? "selected" : ""}>— sem categoria —</option>` : ""}
    ${renderLevel(0, 0)}
    <option value="__new__">+ Nova categoria…</option>`;
}

function costCenterSelectHtml(selectedId, allowEmpty = true) {
  return `
    ${allowEmpty ? `<option value="" ${selectedId == null ? "selected" : ""}>— nenhum —</option>` : ""}
    ${(cache.costCenters || []).map((c) =>
      `<option value="${c.id}" ${c.id === selectedId ? "selected" : ""}>${esc(c.name)}</option>`
    ).join("")}
    <option value="__new__">+ Novo centro de custo…</option>`;
}

async function viewTransactions() {
  const params = new URLSearchParams(location.hash.split("?")[1] || "");
  const accountId = Number(params.get("conta")) || 0;
  const filters = {
    account_id: accountId || undefined,
    start: params.get("inicio") || "",
    end: params.get("fim") || "",
    search: params.get("busca") || "",
    view: ["corrente", "futura", "todas"].includes(params.get("visao")) ? params.get("visao") : "corrente",
  };

  const query = new URLSearchParams();
  if (filters.account_id) query.set("account_id", filters.account_id);
  if (filters.start) query.set("start", filters.start);
  if (filters.end) query.set("end", filters.end);
  const [fetchedTxns, allTitles, reconciliation, reconcileSessions, scheduledItems] = await Promise.all([
    api(`/api/transactions?${query}`),
    api("/api/titles").catch(() => []),
    accountId ? api(`/api/accounts/${accountId}/reconciliation`) : Promise.resolve(null),
    accountId ? api(`/api/reconcile/sessions?account_id=${accountId}`).catch(() => []) : Promise.resolve([]),
    api("/api/scheduled").catch(() => []),
  ]);
  // Busca rápida por descrição (sem acento/caixa), aplicada a transações e títulos previstos.
  const normalizeText = (s) =>
    (s || "").normalize("NFD").replace(/[\u0300-\u036f]/g, "").toUpperCase();
  const searchNeedle = normalizeText(filters.search).trim();
  const matchesSearch = (description) =>
    !searchNeedle || normalizeText(description).includes(searchNeedle);
  const txns = fetchedTxns.filter((t) => matchesSearch(t.description));
  const selectedTxnIds = new Set();
  const business = currentProfile()?.kind === "business";
  const today = todayISO();

  const remainingOf = (title) =>
    Math.max(0, title.amount - Math.max(0, title.paid_amount || 0));
  const titleMovement = (title) =>
    title.type === "receivable" ? remainingOf(title) : -remainingOf(title);
  const titleById = new Map(allTitles.map((title) => [title.id, title]));
  const openTitles = allTitles.filter((title) => {
    if (title.status !== "open" && title.status !== "partial") return false;
    if (remainingOf(title) <= 0) return false;
    if (accountId && title.account_id != null && title.account_id !== accountId) {
      return false;
    }
    if (filters.start && title.due_date < filters.start) return false;
    if (filters.end && title.due_date > filters.end) return false;
    if (!matchesSearch(title.description)) return false;
    return true;
  });

  const catLabel = (t) => {
    if (t.transfer_account_id != null) {
      return `Transferência → ${esc(accountName(t.transfer_account_id))}`;
    }
    if (t.splits.length) return t.splits.map((s) => esc(categoryName(s.category_id))).join(", ");
    return t.category_id != null
      ? esc(categoryName(t.category_id))
      : '<span class="uncategorized">— sem categoria</span>';
  };

  const signedMovement = (t) => {
    if (accountId) {
      if (t.account_id === accountId) return t.amount;
      if (t.transfer_account_id === accountId) return -t.amount;
      return 0;
    }
    return t.transfer_account_id != null ? 0 : t.amount;
  };

  const dailyStats = new Map();
  for (const t of txns) {
    const current = dailyStats.get(t.date) || { movement: 0, count: 0 };
    current.movement += signedMovement(t);
    current.count += 1;
    dailyStats.set(t.date, current);
  }

  const dailyClosing = new Map();
  if (accountId && txns.length) {
    const dateKeys = Array.from(dailyStats.keys()).sort();
    const firstDate = dateKeys[0];
    const prevDateObj = new Date(`${firstDate}T00:00:00`);
    prevDateObj.setDate(prevDateObj.getDate() - 1);
    const prevDate = prevDateObj.toISOString().slice(0, 10);
    const base = await api(`/api/accounts/${accountId}/balance?as_of=${encodeURIComponent(prevDate)}`);
    let running = base.balance;
    for (const day of dateKeys) {
      running += dailyStats.get(day).movement;
      dailyClosing.set(day, running);
    }
  }

  const firstInstallment = {};
  for (const item of allTitles) {
    if (!item.recurrence_id) continue;
    const current = firstInstallment[item.recurrence_id];
    if (current === undefined || item.installment_no < current) {
      firstInstallment[item.recurrence_id] = item.installment_no;
    }
  }

  const txnRowHtml = (t) => {
    const linked = t.title_id != null ? titleById.get(t.title_id) : null;
    const linkedBadge = t.title_id != null
      ? `<span class="badge title-link" title="Título baixado por esta transação">Título: ${esc(linked ? linked.description : `#${t.title_id}`)}</span>`
      : "";
    return `
      <tr data-id="${t.id}">
        <td class="cell-select"><input type="checkbox" data-action="select" value="${t.id}" ${selectedTxnIds.has(t.id) ? "checked" : ""}></td>
        <td class="cell-date">${fmtDate(t.date)}${t.date > today ? ' <span class="badge future">futuro</span>' : ""}</td>
        <td class="cell-desc">${esc(t.description)} ${linkedBadge}</td>
        <td class="cell-account">${esc(accountName(t.account_id))}</td>
        <td class="cell-cat">${catLabel(t)}</td>
        ${business ? `<td class="cell-doc">${t.doc_issued ? "sim" : "—"}</td>` : ""}
        <td class="num cell-amount ${t.amount < 0 ? "neg" : "pos"}">${fmtMinor(t.amount)}</td>
        <td class="cell-recon">${t.title_id != null
          ? '<span class="badge">título</span>'
          : `<input type="checkbox" data-action="reconcile" ${t.reconciled ? "checked" : ""}>`}</td>
        <td class="cell-actions">
          <button class="btn-link" data-action="edit">Editar</button>
          ${t.title_id != null
            ? '<button class="btn-link" data-action="unsettle">Desvincular</button>'
            : '<button class="btn-link" data-action="link-title">Baixar título</button>'}
          <button class="btn-link danger" data-action="delete">Excluir</button>
        </td>
      </tr>`;
  };

  const titleRowHtml = (title) => {
    const direction = title.type === "receivable" ? "pos" : "neg";
    const kind = title.type === "receivable" ? "A receber" : "A pagar";
    const recurrence = title.recurrence_id
      ? `<span class="badge" title="${esc(recurrenceTitle(title))}">${esc(recurrenceLabel(title))}</span>`
      : "";
    const partial = title.status === "partial"
      ? ` <span class="muted">(${fmtMinor(title.paid_amount)} de ${fmtMinor(title.amount)})</span>`
      : "";
    const titleBadge = title.due_date < today
      ? '<span class="badge overdue">vencido</span>'
      : title.due_date === today
        ? '<span class="badge">hoje</span>'
        : '<span class="badge future">previsto</span>';
    const seriesAction = title.recurrence_id
      && title.installment_no === firstInstallment[title.recurrence_id]
      ? '<button class="btn-link danger" data-title-action="delete-series">Excluir série</button>'
      : "";
    return `
      <tr class="title-row" data-title-id="${title.id}" data-state="${esc(title.status)}">
        <td class="cell-select"><input type="checkbox" data-title-select="${title.id}" title="Selecionar para edição em lote"></td>
        <td class="cell-date">${fmtDate(title.due_date)} ${titleBadge}</td>
        <td class="cell-desc"><span class="title-kind ${direction}">${kind}</span> ${esc(title.description)} ${recurrence}${partial}</td>
        <td class="cell-account">${title.account_id != null ? esc(accountName(title.account_id)) : "—"}</td>
        <td class="cell-cat">${title.category_id != null
          ? esc(categoryName(title.category_id))
          : '<span class="uncategorized">— sem categoria</span>'}</td>
        ${business ? '<td class="cell-doc">—</td>' : ""}
        <td class="num cell-amount ${direction}">${fmtMinor(titleMovement(title))}</td>
        <td class="cell-recon"><span class="badge">a conciliar</span></td>
        <td class="cell-actions">
          <button class="btn-link" data-title-action="pay">${title.type === "receivable" ? "Receber" : "Pagar"}</button>
          <button class="btn-link" data-title-action="edit">Editar</button>
          ${seriesAction}
          <button class="btn-link danger" data-title-action="delete">Excluir</button>
        </td>
      </tr>`;
  };

  const groupedByDate = new Map();
  for (const t of txns) {
    if (!groupedByDate.has(t.date)) groupedByDate.set(t.date, []);
    groupedByDate.get(t.date).push(t);
  }
  const titlesByDate = new Map();
  for (const title of openTitles) {
    if (!titlesByDate.has(title.due_date)) titlesByDate.set(title.due_date, []);
    titlesByDate.get(title.due_date).push(title);
  }

  const currentGroups = [];
  const futureGroups = [];
  const dateKeys = Array.from(new Set([
    ...groupedByDate.keys(),
    ...titlesByDate.keys(),
  ])).sort((a, b) => b.localeCompare(a));

  for (const dateKey of dateKeys) {
    const dayTxns = groupedByDate.get(dateKey) || [];
    const dayTitles = titlesByDate.get(dateKey) || [];
    const stats = dailyStats.get(dateKey) || { movement: 0, count: 0 };
    const dayBalance = dailyClosing.get(dateKey);
    const titleSum = dayTitles.reduce((sum, title) => sum + titleMovement(title), 0);
    const hasTxns = dayTxns.length > 0;
    const dayValue = hasTxns ? (dayBalance ?? stats.movement) : titleSum;
    const dayClass = dayValue < 0 ? "neg" : dayValue > 0 ? "pos" : "muted";
    const dayLabel = hasTxns
      ? (accountId
        ? `Saldo do dia: <b>${fmtMinor(dayBalance ?? 0)}</b>`
        : `Movimento do dia: <b>${fmtMinor(stats.movement)}</b>`)
      : dateKey < today
        ? `Vencido no dia: <b>${fmtMinor(titleSum)}</b>`
        : dateKey === today
          ? `Vence hoje: <b>${fmtMinor(titleSum)}</b>`
          : `Previsão do dia: <b>${fmtMinor(titleSum)}</b>`;
    const titleCountWord = dateKey > today ? "previsto(s)" : dateKey < today ? "vencido(s)" : "vence(m) hoje";
    const countLabel = [
      stats.count ? `${stats.count} lançamento(s)` : "",
      dayTitles.length ? `${dayTitles.length} ${titleCountWord}` : "",
    ].filter(Boolean).join(" · ");

    const dayRows = dayTxns.map(txnRowHtml).join("")
      + dayTitles.map(titleRowHtml).join("");

    const dayCardHtml = `
      <div class="txn-day-card">
        <div class="txn-day-card-header">
          <span class="txn-day-date">${fmtDate(dateKey)}</span>
          <span class="txn-day-total ${dayClass}">${dayLabel}</span>
          <span class="txn-day-count">${countLabel}</span>
        </div>
        <table class="grid txn-table">
          <thead><tr>
            <th><input type="checkbox" data-action="select-all" title="Selecionar todos"></th>
            <th>Data</th><th>Descrição</th><th>Conta</th><th>Categoria</th>
            ${business ? "<th>NF</th>" : ""}
            <th class="num">Valor</th><th>Conc.</th><th></th>
          </tr></thead>
          <tbody>${dayRows}</tbody>
        </table>
      </div>`;
    if (dateKey <= today) currentGroups.push(dayCardHtml);
    else futureGroups.push(dayCardHtml);
  }
  // Corrente (até hoje) x futura (depois de hoje): totais por seção.
  const currentMovementTotal = txns
    .filter((t) => t.date <= today)
    .reduce((sum, t) => sum + signedMovement(t), 0);
  const futureMovementTotal = txns
    .filter((t) => t.date > today)
    .reduce((sum, t) => sum + signedMovement(t), 0);
  const currentTitles = openTitles.filter((t) => t.due_date <= today);
  const futureTitles = openTitles.filter((t) => t.due_date > today);
  const currentTitlesTotal = currentTitles.reduce((sum, t) => sum + titleMovement(t), 0);
  const futureTitlesTotal = futureTitles.reduce((sum, t) => sum + titleMovement(t), 0);
  const currentCount = txns.filter((t) => t.date <= today).length + currentTitles.length;
  const futureCount = txns.filter((t) => t.date > today).length + futureTitles.length;
  const txnSectionHtml = (title, groups, total, hintParts) => (groups.length ? `
    <section class="txn-section">
      <div class="txn-section-head">
        <h3>${title}</h3>
        <span class="txn-section-total ${total < 0 ? "neg" : total > 0 ? "pos" : "muted"}">${fmtMinor(total)}</span>
        <span class="muted">${hintParts.filter(Boolean).join(" · ")}</span>
      </div>
      <div class="txn-day-list">${groups.join("")}</div>
    </section>` : "");
  const sectionParts = [];
  if (filters.view !== "futura") {
    sectionParts.push(txnSectionHtml(
      "Movimentação corrente",
      currentGroups,
      currentMovementTotal,
      [
        `${currentCount} item(ns)`,
        currentTitles.length
          ? `${currentTitles.length} título(s) vencendo/vencido(s) em aberto: ${fmtMinor(currentTitlesTotal)}`
          : "",
      ],
    ));
  }
  if (filters.view !== "corrente") {
    sectionParts.push(txnSectionHtml(
      "Movimentação futura",
      futureGroups,
      futureMovementTotal + futureTitlesTotal,
      [
        `${futureCount} item(ns)`,
        futureTitles.length ? `${futureTitles.length} previsto(s): ${fmtMinor(futureTitlesTotal)}` : "",
      ],
    ));
  }
  const rows = sectionParts.join("") || `<div class="placeholder">${
    searchNeedle
      ? `Nenhum lançamento encontrado para “${esc(filters.search)}”.`
      : filters.view === "futura"
        ? "Nenhuma movimentação futura."
        : filters.view === "corrente"
          ? "Nenhuma movimentação corrente."
          : "Sem transações."
  }</div>`;

  const openSession = (reconcileSessions || []).find((s) => s.status === "open") || null;
  const lastClosedSession = (reconcileSessions || []).find((s) => s.status === "closed") || null;
  const SCHEDULE_FREQ_LABELS = {
    weekly: "Semanal", biweekly: "Quinzenal", monthly: "Mensal",
    bimonthly: "Bimestral", quarterly: "Trimestral", semiannual: "Semestral", annual: "Anual",
  };
  const scheduledRowsHtml = (scheduledItems || []).map((s) => `
    <tr data-scheduled-id="${s.id}">
      <td>${esc(s.description || "—")}</td>
      <td>${fmtDate(s.next_date)}</td>
      <td>${esc(SCHEDULE_FREQ_LABELS[s.frequency] || s.frequency)}</td>
      <td class="num ${s.amount < 0 ? "neg" : "pos"}">${fmtMinor(s.amount)}</td>
      <td>${s.generate_as === "title" ? "Título" : "Lançamento"}</td>
      <td class="num">${s.generated_count}${s.total_count ? `/${s.total_count}` : ""}</td>
      <td>${s.active ? "Ativa" : "Pausada"}</td>
      <td class="cell-actions">
        <button class="btn-link" data-action="toggle-scheduled">${s.active ? "Pausar" : "Retomar"}</button>
        <button class="btn-link danger" data-action="delete-scheduled">Excluir</button>
      </td>
    </tr>`).join("");
  const scheduledSection = `
    <details class="inline-form">
      <summary>Transações agendadas (${(scheduledItems || []).length})</summary>
      <div class="table-wrap">
        <table class="grid">
          <thead><tr><th>Descrição</th><th>Próxima</th><th>Frequência</th>
            <th class="num">Valor</th><th>Gera</th><th class="num">Geradas</th><th>Status</th><th></th></tr></thead>
          <tbody>${scheduledRowsHtml || '<tr><td colspan="8" class="placeholder">Nenhuma recorrência agendada.</td></tr>'}</tbody>
        </table>
      </div>
      <form id="scheduled-form" class="form-row form-flex">
        <label>Descrição <input name="description" required maxlength="240"></label>
        <label>Conta <select name="account_id" required>
          <option value="">— escolher —</option>
          ${selectOptions(cache.accounts, accountId)}
        </select></label>
        <label>Categoria <select name="category_id">${categorySelectHtml(null)}</select></label>
        <label>Valor (saída com "-") <input name="amount" class="num" required placeholder="-50,00"></label>
        <label>Próxima data <input type="date" name="next_date" value="${todayISO()}" required></label>
        <label>Frequência <select name="frequency">
          ${Object.entries(SCHEDULE_FREQ_LABELS).map(([v, l]) => `<option value="${v}" ${v === "monthly" ? "selected" : ""}>${l}</option>`).join("")}
        </select></label>
        <label>Gerar como
          <select name="generate_as">
            <option value="transaction">Lançamento</option>
            <option value="title">Título a pagar/receber</option>
          </select>
        </label>
        <label>Repetições (0 = sem fim) <input type="number" name="total_count" min="0" value="0" class="num"></label>
        <label>Até <input type="date" name="end_date"></label>
        <button type="submit">Agendar</button>
        <button type="button" class="btn-link" id="scheduled-run-btn">Gerar devidas agora</button>
      </form>
    </details>`;

  const reconBanner = reconciliation ? `
    <div class="recon-panel">
      <span>Saldo: <b>${fmtMinor(reconciliation.balance)}</b></span>
      <span>Conciliado: <b>${fmtMinor(reconciliation.reconciled_total)}</b></span>
      <span>Pendentes: <b>${reconciliation.pending_count}</b>
        (${fmtMinor(reconciliation.pending_total)})</span>
      <span class="${reconciliation.difference === 0 ? "pos" : "neg"}">
        Diferença: <b>${fmtMinor(reconciliation.difference)}</b></span>
      <div class="recon-actions">
        <button type="button" class="btn-link" id="reconcile-visible-btn">Conciliar visíveis</button>
        <button type="button" class="btn-link" id="unreconcile-visible-btn">Desfazer visíveis</button>
        <button type="button" class="btn-link" id="reconcile-suggest-btn">Sugerir pares</button>
      </div>
      <div id="reconcile-suggestions"></div>
      <form id="recon-adjust-form" class="recon-adjust-form">
        <label>Data
          <input type="date" name="date" value="${todayISO()}" required>
        </label>
        <label>Ajuste
          <input name="amount" class="num" placeholder="0,00" required>
        </label>
        <label>Descrição
          <input name="description" maxlength="240" value="Ajuste de conciliação">
        </label>
        <button type="button" class="btn-link" id="recon-fill-diff-btn">Usar diferença atual</button>
        <button type="submit">Lançar ajuste</button>
      </form>
      ${openSession ? `
      <div class="recon-session">
        <span>Conciliação aberta: extrato de <b>${fmtDate(openSession.statement_date)}</b>
          = <b>${fmtMinor(openSession.statement_balance)}</b> ·
          conciliado até a data: <b>${fmtMinor(openSession.reconciled_total_up_to)}</b> ·
          diferença: <b class="${openSession.difference === 0 ? "pos" : "neg"}">${fmtMinor(openSession.difference)}</b> ·
          pendentes até a data: <b>${openSession.pending_count_up_to}</b></span>
        <button type="button" class="btn-link" id="reconcile-session-upto-btn">Conciliar até a data</button>
        <button type="button" class="btn-link" id="reconcile-session-close-btn" ${openSession.pending_count_up_to ? "disabled" : ""}>Fechar conciliação</button>
      </div>` : `
      <form id="reconcile-session-form" class="recon-adjust-form">
        <label>Data do extrato <input type="date" name="statement_date" value="${todayISO()}" required></label>
        <label>Saldo do extrato <input name="statement_balance" class="num" required></label>
        <button type="submit">Iniciar conciliação</button>
      </form>`}
      ${lastClosedSession ? `
      <div class="recon-session">
        <span>Última fechada: ${fmtDate(lastClosedSession.statement_date)} = ${fmtMinor(lastClosedSession.statement_balance)}</span>
        <button type="button" class="btn-link" id="reconcile-session-reopen-btn" data-session-id="${lastClosedSession.id}">Reabrir</button>
      </div>` : ""}
    </div>` : "";

  const currentTxns = txns.filter((t) => t.date <= today);
  const futureTxns = txns.filter((t) => t.date > today);
  const movementTotal = currentTxns.reduce((sum, t) => sum + signedMovement(t), 0);
  const finalBalance = accountId
    ? (reconciliation?.balance || 0)
    : cache.accounts.reduce((sum, a) => sum + (a.balance || 0), 0);

  app.innerHTML = `
    ${movimentacaoTabs("extrato")}
    <h2>Extrato</h2>
    <form id="filter-form" class="form-row form-flex">
      <label>Conta
        <select name="account_id">
          <option value="">Todas</option>
          ${selectOptions(cache.accounts, accountId)}
        </select>
      </label>
      <label>Busca <input type="text" name="search" id="txn-search" value="${esc(filters.search)}" placeholder="descrição…" maxlength="120" list="txn-search-options"></label>
      <label>Movimentações
        <select name="view" id="txn-view" title="Correntes: até hoje. Futuras: data posterior a hoje.">
          <option value="corrente" ${filters.view === "corrente" ? "selected" : ""}>Correntes</option>
          <option value="futura" ${filters.view === "futura" ? "selected" : ""}>Somente futuras</option>
          <option value="todas" ${filters.view === "todas" ? "selected" : ""}>Todas</option>
        </select>
      </label>
      <label>De <input type="date" name="start" value="${esc(filters.start)}"></label>
      <label>Até <input type="date" name="end" value="${esc(filters.end)}"></label>
      <button type="submit">Filtrar</button>
    </form>
    <datalist id="txn-search-options"></datalist>
    ${reconBanner}
    ${scheduledSection}
    <div class="txn-scroll">
      ${rows}
    </div>
    <div class="txn-footer">
      <div class="txn-balance">
        ${accountId ? "Saldo até hoje" : "Total filtrado até hoje"}: <b>${fmtMinor(finalBalance)}</b>
        <span class="txn-balance-detail">
          movimentos até hoje ${fmtMinor(movementTotal)}
        </span>
      </div>
      <form id="entry-form" class="form-row form-flex txn-form-new">
        <label title="Movimentação do extrato ou título a pagar/receber">Lançamento
          <select name="entry_kind">
            <option value="transaction">Movimentação</option>
            <option value="payable">Título a pagar</option>
            <option value="receivable">Título a receber</option>
          </select>
        </label>
        <label id="entry-date-label" title="Data do lançamento"><span data-label-text>Data</span>
          <input type="date" name="date" value="${todayISO()}" required>
        </label>
        <label title="Descrição livre do lançamento ou título">Descrição <input name="description" maxlength="240" list="entry-description-options"></label>
        <label id="entry-account-label" title="Conta de origem/destino"><span data-label-text>Conta</span>
          <select name="account_id" required>
            <option value="">— sem conta —</option>
            ${selectOptions(cache.accounts, accountId || (cache.accounts[0] && cache.accounts[0].id))}
          </select>
        </label>
        <label title="Categoria da despesa/receita (vazio = pendente de categorização)">Categoria <select name="category_id">${categorySelectHtml(null)}</select></label>
        <label title="Centro de custo para relatórios">Centro de custo
          <select name="cost_center_id">${costCenterSelectHtml(null)}</select>
        </label>
        <label id="entry-amount-label" title="Movimentação: negativo para saída; título: valor positivo"><span data-label-text>Valor (saída com "-")</span>
          <input name="amount" placeholder="-50,00" class="num" required>
        </label>
        <label data-title-only hidden>Recorrência
          <select name="recurrence_kind">
            <option value="">Não repetir</option>
            <option value="consortium">Consórcio</option>
            <option value="financing">Financiamento</option>
            <option value="subscription">Assinatura / mensalidade</option>
            <option value="rent">Aluguel</option>
            <option value="other">Outro pagamento recorrente</option>
          </select>
        </label>
        <label data-title-only hidden id="entry-recurrence-interval-label">Repetir a cada
          <select name="recurrence_interval">
            <option value="monthly">Mês</option>
            <option value="weekly">Semana</option>
            <option value="biweekly">Quinzena</option>
            <option value="bimonthly">Bimestre</option>
            <option value="quarterly">Trimestre</option>
            <option value="semiannual">Semestre</option>
            <option value="annual">Ano</option>
          </select>
        </label>
        <label data-title-only hidden id="entry-recurrence-count-label">Número de parcelas
          <input type="number" name="installments" min="2" max="600" value="12">
        </label>
        ${business ? '<label class="check" data-txn-only title="Documento fiscal emitido (venda para PJ)"><input type="checkbox" name="doc_issued"> NF emitida</label>' : ""}
        <p class="title-recurrence-hint section-caption" id="entry-recurrence-hint" data-title-only hidden>
          Ex.: consórcio em 120 parcelas mensais. Cada parcela vira um título com seu próprio vencimento.
        </p>
        <p class="title-recurrence-hint section-caption" id="entry-batch-hint" hidden></p>
        <button type="submit">Lançar</button>
      </form>
      <datalist id="entry-description-options"></datalist>
    </div>`;

  const applyTxnFilters = () => {
    const form = document.getElementById("filter-form");
    const p = new URLSearchParams();
    if (form.account_id.value) p.set("conta", form.account_id.value);
    if (form.search.value.trim()) p.set("busca", form.search.value.trim());
    const viewSel = form.querySelector('[name="view"]');
    if (viewSel && viewSel.value && viewSel.value !== "corrente") p.set("visao", viewSel.value);
    if (form.start.value) p.set("inicio", form.start.value);
    if (form.end.value) p.set("fim", form.end.value);
    const next = `#/extrato?${p}`;
    if (next !== location.hash) location.hash = next;
  };

  document.getElementById("filter-form").addEventListener("submit", (ev) => {
    ev.preventDefault();
    applyTxnFilters();
  });

  // O select de visão aplica na hora, sem precisar clicar em Filtrar.
  const viewSelect = document.getElementById("txn-view");
  if (viewSelect) {
    viewSelect.addEventListener("change", applyTxnFilters);
  }

  // Busca: autofill com as descrições já lançadas; aplica ao Filtrar/Enter
  // (sem busca instantânea conforme a digitação).
  const searchInput = document.getElementById("txn-search");
  if (searchInput) {
    wireDescriptionAutocomplete(searchInput, "txn-search-options");
  }

  const reconcileVisibleBtn = document.getElementById("reconcile-visible-btn");
  const unreconcileVisibleBtn = document.getElementById("unreconcile-visible-btn");
  const setMassButtonsBusy = (isBusy) => {
    if (reconcileVisibleBtn) reconcileVisibleBtn.disabled = isBusy;
    if (unreconcileVisibleBtn) unreconcileVisibleBtn.disabled = isBusy;
  };

  const reconcileVisible = async (targetValue) => {
    const targets = txns.filter((t) => t.reconciled !== targetValue);
    if (!targets.length) {
      toast(targetValue ? "Todos os lançamentos visíveis já estão conciliados." : "Nenhum lançamento visível está conciliado.");
      return;
    }
    const actionLabel = targetValue ? "conciliar" : "desfazer a conciliação de";
    if (!confirmAction(`Deseja ${actionLabel} ${targets.length} lançamento(s) visível(is)?`)) {
      return;
    }
    setMassButtonsBusy(true);
    try {
      for (const t of targets) {
        await api(`/api/transactions/${t.id}/reconcile`, {
          method: "POST",
          body: JSON.stringify({ reconciled: targetValue }),
        });
      }
      toast(targetValue
        ? `${targets.length} lançamento(s) conciliado(s).`
        : `${targets.length} lançamento(s) marcado(s) como pendente(s).`);
      navigate();
    } catch (err) {
      toast(err.message, true);
      navigate();
    } finally {
      setMassButtonsBusy(false);
    }
  };

  if (reconcileVisibleBtn) {
    reconcileVisibleBtn.addEventListener("click", () => reconcileVisible(true));
  }
  if (unreconcileVisibleBtn) {
    unreconcileVisibleBtn.addEventListener("click", () => reconcileVisible(false));
  }

  // Sugestões de pares (mesmo valor, datas próximas) para revisão em lote.
  const suggestBtn = document.getElementById("reconcile-suggest-btn");
  const suggestionsBox = document.getElementById("reconcile-suggestions");
  if (suggestBtn && suggestionsBox && accountId) {
    suggestBtn.addEventListener("click", async () => {
      suggestBtn.disabled = true;
      try {
        const groups = await api(`/api/reconcile/suggestions?account_id=${accountId}`);
        if (!groups.length) {
          suggestionsBox.innerHTML =
            '<span class="muted">Nenhum par sugerido (mesmo valor em até 3 dias).</span>';
          return;
        }
        suggestionsBox.innerHTML = groups.map((group, idx) => `
          <div class="recon-suggestion">
            <span>${group.transactions.length} lançamento(s) de
              <b>${fmtMinor(group.amount)}</b>:
              ${group.transactions.map((t) =>
                `${fmtDate(t.date)} ${esc(t.description || "—")}`).join("; ")}</span>
            <button type="button" class="btn-link" data-suggest-group="${idx}">Conciliar grupo</button>
          </div>`).join("");
        suggestionsBox.querySelectorAll("[data-suggest-group]").forEach((btn) => {
          btn.addEventListener("click", async () => {
            const group = groups[Number(btn.dataset.suggestGroup)];
            if (!confirmAction(
              `Conciliar os ${group.transactions.length} lançamento(s) deste grupo?`
            )) return;
            btn.disabled = true;
            try {
              for (const t of group.transactions) {
                await api(`/api/transactions/${t.id}/reconcile`, {
                  method: "POST",
                  body: JSON.stringify({ reconciled: true }),
                });
              }
              toast("Grupo conciliado!");
              navigate();
            } catch (err) {
              toast(err.message, true);
              btn.disabled = false;
            }
          });
        });
      } catch (err) {
        toast(err.message, true);
      } finally {
        suggestBtn.disabled = false;
      }
    });
  }

  // Conciliação formal (sessão com saldo/data do extrato)
  const sessionForm = document.getElementById("reconcile-session-form");
  if (sessionForm && accountId) {
    sessionForm.addEventListener("submit", async (ev) => {
      ev.preventDefault();
      const balance = parseBRL(sessionForm.statement_balance.value);
      if (balance === null) { toast("Saldo do extrato inválido", true); return; }
      try {
        await api("/api/reconcile/sessions", {
          method: "POST",
          body: JSON.stringify({
            account_id: accountId,
            statement_date: sessionForm.statement_date.value,
            statement_balance: balance,
          }),
        });
        toast("Conciliação iniciada!");
        navigate();
      } catch (err) { toast(err.message, true); }
    });
  }
  const sessionUpToBtn = document.getElementById("reconcile-session-upto-btn");
  if (sessionUpToBtn && openSession) {
    sessionUpToBtn.addEventListener("click", async () => {
      try {
        await api(`/api/reconcile/sessions/${openSession.id}/reconcile`, {
          method: "POST", body: JSON.stringify({}),
        });
        toast("Lançamentos até a data conciliados!");
        navigate();
      } catch (err) { toast(err.message, true); }
    });
  }
  const sessionCloseBtn = document.getElementById("reconcile-session-close-btn");
  if (sessionCloseBtn && openSession) {
    sessionCloseBtn.addEventListener("click", async () => {
      if (!confirmAction("Fechar esta conciliação? Os lançamentos do período ficam travados.")) return;
      try {
        await api(`/api/reconcile/sessions/${openSession.id}/close`, { method: "POST" });
        toast("Conciliação fechada!");
        navigate();
      } catch (err) { toast(err.message, true); }
    });
  }
  const sessionReopenBtn = document.getElementById("reconcile-session-reopen-btn");
  if (sessionReopenBtn) {
    sessionReopenBtn.addEventListener("click", async () => {
      try {
        await api(`/api/reconcile/sessions/${sessionReopenBtn.dataset.sessionId}/reopen`, { method: "POST" });
        toast("Conciliação reaberta.");
        navigate();
      } catch (err) { toast(err.message, true); }
    });
  }

  // Transações agendadas (criar, pausar/retomar, excluir, gerar devidas)
  const scheduledForm = document.getElementById("scheduled-form");
  if (scheduledForm) {
    wireCategorySelect(scheduledForm.querySelector('[name="category_id"]'));
  }
  if (scheduledForm) {
    scheduledForm.addEventListener("submit", async (ev) => {
      ev.preventDefault();
      const f = scheduledForm;
      const amount = parseBRL(f.amount.value);
      if (amount === null || amount === 0) { toast("Valor inválido", true); return; }
      try {
        await api("/api/scheduled", {
          method: "POST",
          body: JSON.stringify({
            account_id: Number(f.account_id.value),
            category_id: f.category_id.value ? Number(f.category_id.value) : null,
            description: f.description.value,
            amount,
            next_date: f.next_date.value,
            frequency: f.frequency.value,
            generate_as: f.generate_as.value,
            total_count: Number(f.total_count.value || 0),
            end_date: f.end_date.value || "",
          }),
        });
        toast("Recorrência agendada!");
        navigate();
      } catch (err) { toast(err.message, true); }
    });
  }
  const scheduledRunBtn = document.getElementById("scheduled-run-btn");
  if (scheduledRunBtn) {
    scheduledRunBtn.addEventListener("click", async () => {
      try {
        const res = await api("/api/scheduled/run", { method: "POST", body: JSON.stringify({}) });
        toast(`Gerados: ${res.created_transactions} lançamento(s), ${res.created_titles} título(s).`);
        navigate();
      } catch (err) { toast(err.message, true); }
    });
  }
  app.querySelectorAll("tr[data-scheduled-id]").forEach((tr) => {
    const item = (scheduledItems || []).find((s) => s.id === Number(tr.dataset.scheduledId));
    if (!item) return;
    tr.querySelector('[data-action="toggle-scheduled"]')?.addEventListener("click", async () => {
      try {
        await api(`/api/scheduled/${item.id}`, {
          method: "PUT", body: JSON.stringify({ active: !item.active }),
        });
        navigate();
      } catch (err) { toast(err.message, true); }
    });
    tr.querySelector('[data-action="delete-scheduled"]')?.addEventListener("click", async () => {
      if (!confirmAction("Excluir esta recorrência agendada? Os lançamentos já gerados são mantidos.")) return;
      try {
        await api(`/api/scheduled/${item.id}`, { method: "DELETE" });
        navigate();
      } catch (err) { toast(err.message, true); }
    });
  });

  const reconAdjustForm = document.getElementById("recon-adjust-form");
  if (reconAdjustForm && accountId) {
    const fillDiffBtn = document.getElementById("recon-fill-diff-btn");
    const amountInput = reconAdjustForm.querySelector('[name="amount"]');
    const toAmountInput = (minor) => {
      const abs = Math.abs(minor);
      const integer = Math.floor(abs / 100);
      const cents = String(abs % 100).padStart(2, "0");
      const sign = minor < 0 ? "-" : "";
      return `${sign}${integer},${cents}`;
    };

    if (fillDiffBtn && amountInput) {
      fillDiffBtn.addEventListener("click", () => {
        const diff = reconciliation?.difference || 0;
        if (diff === 0) {
          toast("Diferença já está zerada.");
          return;
        }
        // Ajuste padrão sugerido para compensar a diferença atual.
        amountInput.value = toAmountInput(-diff);
        amountInput.focus();
      });
    }

    reconAdjustForm.addEventListener("submit", async (ev) => {
      ev.preventDefault();
      const form = ev.target;
      const amount = parseBRL(form.amount.value);
      if (amount === null || amount === 0) {
        toast("Informe um valor de ajuste diferente de zero.", true);
        return;
      }
      setSubmitState(form, true, "Lançando");
      try {
        await api("/api/transactions", {
          method: "POST",
          body: JSON.stringify({
            date: form.date.value,
            description: form.description.value || "Ajuste de conciliação",
            account_id: accountId,
            amount,
            category_id: null,
            notes: "Ajuste manual para conciliação com extrato bancário.",
          }),
        });
        await refreshCache();
        navigate();
        toast("Ajuste lançado no extrato.");
      } catch (err) {
        toast(err.message, true);
      } finally {
        setSubmitState(form, false, "Lançando");
      }
    });
  }

  const entryForm = document.getElementById("entry-form");
  const entryKind = entryForm.querySelector('[name="entry_kind"]');
  const entryDateLabel = document.getElementById("entry-date-label");
  const entryAccountLabel = document.getElementById("entry-account-label");
  const entryAccount = entryForm.querySelector('[name="account_id"]');
  const entryDesc = entryForm.querySelector('[name="description"]');
  const recurrenceKind = entryForm.querySelector('[name="recurrence_kind"]');
  const recurrenceIntervalLabel = document.getElementById("entry-recurrence-interval-label");
  const recurrenceCountLabel = document.getElementById("entry-recurrence-count-label");
  const recurrenceHint = document.getElementById("entry-recurrence-hint");
  const entrySubmit = entryForm.querySelector('button[type="submit"]');
  const entryBatchHint = document.getElementById("entry-batch-hint");
  const DRAFT_KEY = "money99:txn-draft";
  let editingTitleId = null;
  const selectedTitleIds = new Set();
  let batchSnapshot = null;
  let lastBatchKey = "";

  const isTitleMode = () => entryKind.value !== "transaction";

  const syncRecurrenceFields = () => {
    const active = isTitleMode() && !!recurrenceKind.value
      && editingTitleId === null && !batchSnapshot;
    recurrenceIntervalLabel.hidden = !active;
    recurrenceCountLabel.hidden = !active;
    recurrenceHint.hidden = !active;
  };

  const syncEntryMode = () => {
    const titleMode = isTitleMode();
    entryDateLabel.querySelector("[data-label-text]").textContent = titleMode ? "Vencimento" : "Data";
    entryDateLabel.title = titleMode ? "Vencimento do título" : "Data do lançamento";
    entryAccountLabel.querySelector("[data-label-text]").textContent = titleMode ? "Conta (opcional)" : "Conta";
    entryAccountLabel.title = titleMode
      ? "Conta padrão do título (opcional)"
      : "Conta de origem/destino";
    entryForm.querySelector("#entry-amount-label [data-label-text]").textContent = titleMode
      ? "Valor"
      : 'Valor (saída com "-")';
    entryForm.querySelector('[name="amount"]').placeholder = titleMode ? "0,00" : "-50,00";
    entryAccount.required = !titleMode;
    entryDesc.required = titleMode;
    if (batchSnapshot) {
      entryDesc.required = false;
      entryForm.amount.required = false;
    }
    entryKind.disabled = !!batchSnapshot;
    if (entryBatchHint) entryBatchHint.hidden = !batchSnapshot;
    entryForm.querySelectorAll("[data-title-only]").forEach((el) => { el.hidden = !titleMode; });
    entryForm.querySelectorAll("[data-txn-only]").forEach((el) => { el.hidden = titleMode; });
    if (!titleMode) {
      editingTitleId = null;
      recurrenceKind.value = "";
    }
    syncRecurrenceFields();
    const label = batchSnapshot
      ? `Aplicar em lote (${selectedTitleIds.size})`
      : editingTitleId !== null ? "Salvar alterações" : titleMode ? "Salvar título" : "Lançar";
    entrySubmit.textContent = label;
    entrySubmit.dataset.defaultLabel = label;
  };

  const startTitleEdit = (title) => {
    if (!title) return;
    selectedTitleIds.clear();
    batchSnapshot = null;
    lastBatchKey = "";
    app.querySelectorAll("[data-title-select]").forEach((box) => { box.checked = false; });
    const batchCountEl = document.getElementById("title-batch-count");
    if (batchCountEl) batchCountEl.textContent = "Nenhum título selecionado";
    const batchClearBtn = document.getElementById("title-batch-clear");
    if (batchClearBtn) batchClearBtn.disabled = true;
    editingTitleId = title.id;
    entryKind.value = title.type;
    entryDesc.value = title.description || "";
    entryForm.category_id.value = title.category_id ? String(title.category_id) : "";
    entryForm.cost_center_id.value = title.cost_center_id ? String(title.cost_center_id) : "";
    entryForm.date.value = title.due_date || "";
    entryForm.amount.value = fmtMinor(title.amount);
    entryAccount.value = title.account_id ? String(title.account_id) : "";
    recurrenceKind.value = "";
    syncEntryMode();
    entryForm.scrollIntoView({ behavior: "smooth", block: "center" });
    entryDesc.focus();
  };

  // Ao selecionar títulos, os dados comuns a todos aparecem no formulário
  // Lançamento para edição em lote (envio compara com o snapshot abaixo).
  const BATCH_MIXED = "__mixed__";
  const uniformValue = (values) =>
    values.every((v) => v === values[0]) ? values[0] : BATCH_MIXED;
  const syncTitleBatchForm = () => {
    const selected = openTitles.filter((t) => selectedTitleIds.has(t.id));
    if (!selected.length) {
      if (batchSnapshot) {
        batchSnapshot = null;
        editingTitleId = null;
        entryKind.value = "transaction";
        entryDesc.value = "";
        entryForm.category_id.value = "";
        entryForm.cost_center_id.value = "";
        entryAccount.value = cache.accounts[0] ? String(cache.accounts[0].id) : "";
        entryForm.amount.value = "";
        entryForm.date.value = todayISO();
        recurrenceKind.value = "";
        if (entryForm.doc_issued) entryForm.doc_issued.checked = false;
        syncEntryMode();
      }
      lastBatchKey = "";
      return;
    }
    const batchKey = [...selectedTitleIds].sort((a, b) => a - b).join(",");
    if (batchKey === lastBatchKey && batchSnapshot) return;
    lastBatchKey = batchKey;

    editingTitleId = null;
    const typeU = uniformValue(selected.map((t) => t.type));
    if (typeU !== BATCH_MIXED) entryKind.value = typeU;
    const descU = uniformValue(selected.map((t) => t.description));
    const catU = uniformValue(selected.map((t) => t.category_id));
    const ccU = uniformValue(selected.map((t) => t.cost_center_id));
    const acctU = uniformValue(selected.map((t) => t.account_id));
    const amtU = uniformValue(selected.map((t) => t.amount));
    batchSnapshot = {
      baseDueDate: selected.map((t) => t.due_date).sort()[0],
      description: descU,
      category_id: catU,
      cost_center_id: ccU,
      account_id: acctU,
      amount: amtU,
    };
    entryDesc.value = descU === BATCH_MIXED ? "" : descU;
    entryForm.category_id.value = catU === BATCH_MIXED || catU == null ? "" : String(catU);
    entryForm.cost_center_id.value = ccU === BATCH_MIXED || ccU == null ? "" : String(ccU);
    entryAccount.value = acctU === BATCH_MIXED || acctU == null ? "" : String(acctU);
    entryForm.amount.value = amtU === BATCH_MIXED ? "" : fmtMinor(amtU);
    entryForm.date.value = batchSnapshot.baseDueDate;
    recurrenceKind.value = "";
    if (entryBatchHint) {
      entryBatchHint.textContent =
        `Edição em lote: ${selected.length} título(s) selecionado(s). ` +
        "O Lançamento mostra os valores comuns a todos (vazio = valores diferentes entre eles); " +
        "altere os campos desejados e clique em Aplicar em lote. " +
        "O vencimento inicial é o do título mais próximo — mudar a data desloca todos pelo mesmo número de dias.";
    }
    syncEntryMode();
  };

  wireCategorySelect(entryForm.querySelector('[name="category_id"]'));
  wireCostCenterSelect(entryForm.querySelector('[name="cost_center_id"]'));
  wireDescriptionAutocomplete(entryDesc, "entry-description-options");
  focusFirstInput(entryForm);

  entryKind.addEventListener("change", syncEntryMode);
  recurrenceKind.addEventListener("change", syncRecurrenceFields);
  syncEntryMode();

  entryForm.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const amount = parseBRL(entryForm.amount.value);

    if (batchSnapshot && selectedTitleIds.size) {
      const snap = batchSnapshot;
      const changes = {};
      const curDesc = entryDesc.value.trim();
      if (curDesc && (snap.description === BATCH_MIXED || curDesc !== snap.description)) {
        changes.description = curDesc;
      }
      const diffSelect = (snapshotValue, currentValue) => {
        if (currentValue === "__new__") return undefined;
        if (snapshotValue === BATCH_MIXED) {
          return currentValue ? Number(currentValue) : undefined;
        }
        const snapStr = snapshotValue == null ? "" : String(snapshotValue);
        return currentValue !== snapStr
          ? (currentValue ? Number(currentValue) : null)
          : undefined;
      };
      const catChange = diffSelect(snap.category_id, entryForm.category_id.value);
      if (catChange !== undefined) changes.category_id = catChange;
      const ccChange = diffSelect(snap.cost_center_id, entryForm.cost_center_id.value);
      if (ccChange !== undefined) changes.cost_center_id = ccChange;
      const acctChange = diffSelect(snap.account_id, entryAccount.value);
      if (acctChange !== undefined) changes.account_id = acctChange;
      if (amount !== null && amount > 0
        && (snap.amount === BATCH_MIXED || amount !== snap.amount)) {
        changes.amount = amount;
      }
      const curDate = entryForm.date.value;
      if (curDate && snap.baseDueDate && curDate !== snap.baseDueDate) {
        const toDay = (iso) => Math.round(new Date(`${iso}T00:00:00Z`).getTime() / 86400000);
        const shiftDays = toDay(curDate) - toDay(snap.baseDueDate);
        if (shiftDays) changes.due_date_shift_days = shiftDays;
      }
      if (!Object.keys(changes).length) {
        toast("Altere ao menos um campo do Lançamento para aplicar em lote.", true);
        return;
      }
      if (!confirmAction(
        `Aplicar as alterações a ${selectedTitleIds.size} título(s) selecionado(s)?`
      )) return;
      setSubmitState(entryForm, true, "Aplicando");
      try {
        const res = await api("/api/titles/batch-edit", {
          method: "POST",
          body: JSON.stringify({ ids: [...selectedTitleIds], changes }),
        });
        selectedTitleIds.clear();
        batchSnapshot = null;
        lastBatchKey = "";
        await refreshCache();
        await navigate();
        toast(`${res.updated} título(s) atualizado(s) em lote!`);
      } catch (err) {
        toast(err.message, true);
      } finally {
        setSubmitState(entryForm, false, "Aplicando");
      }
      return;
    }

    if (isTitleMode()) {
      if (!entryDesc.value.trim()) { toast("Informe a descrição do título", true); return; }
      if (amount === null || amount <= 0) { toast("Valor inválido", true); return; }
      const payload = {
        type: entryKind.value,
        description: entryForm.description.value,
        category_id: entryForm.category_id.value ? Number(entryForm.category_id.value) : null,
        cost_center_id: entryForm.cost_center_id.value ? Number(entryForm.cost_center_id.value) : null,
        due_date: entryForm.date.value,
        amount,
        account_id: entryAccount.value ? Number(entryAccount.value) : null,
      };
      if (editingTitleId !== null) {
        try {
          await api(`/api/titles/${editingTitleId}`, {
            method: "PUT",
            body: JSON.stringify(payload),
          });
          await navigate();
          toast("Título atualizado!");
        } catch (err) { toast(err.message, true); }
        return;
      }
      const kind = recurrenceKind.value;
      try {
        if (kind) {
          const installments = Number(entryForm.installments.value);
          if (!Number.isInteger(installments) || installments < 2) {
            toast("Informe pelo menos 2 parcelas", true);
            return;
          }
          await api("/api/titles/series", {
            method: "POST",
            body: JSON.stringify({
              ...payload,
              recurrence_kind: kind,
              interval: entryForm.recurrence_interval.value,
              installments,
            }),
          });
          await navigate();
          toast(`${installments} parcelas criadas!`);
        } else {
          await api("/api/titles", {
            method: "POST",
            body: JSON.stringify(payload),
          });
          await navigate();
          toast("Título salvo!");
        }
      } catch (err) { toast(err.message, true); }
      return;
    }

    if (amount === null) { toast("Valor inválido", true); return; }
    setSubmitState(entryForm, true, "Lançando");
    try {
      await api("/api/transactions", {
        method: "POST",
        body: JSON.stringify({
          date: entryForm.date.value,
          description: entryForm.description.value,
          account_id: Number(entryAccount.value),
          category_id: entryForm.category_id.value ? Number(entryForm.category_id.value) : null,
          cost_center_id: entryForm.cost_center_id.value ? Number(entryForm.cost_center_id.value) : null,
          amount,
          doc_issued: business ? entryForm.doc_issued.checked : false,
        }),
      });
      await refreshCache();
      navigate();
      try { localStorage.removeItem(DRAFT_KEY); } catch (e) {}
      toast("Lançado!");
    } catch (err) {
      toast(err.message, true);
    } finally {
      setSubmitState(entryForm, false, "Lançando");
      focusFirstInput(entryForm);
    }
  });

  // Autosave de rascunho do lançamento (títulos não entram no rascunho)
  const saveDraft = () => {
    if (isTitleMode() || batchSnapshot) return;
    try {
      localStorage.setItem(DRAFT_KEY, JSON.stringify({
        entry_kind: entryKind.value,
        date: entryForm.date.value,
        description: entryForm.description.value,
        account_id: entryAccount.value,
        category_id: entryForm.category_id.value,
        cost_center_id: entryForm.cost_center_id.value,
        amount: entryForm.amount.value,
        doc_issued: business && entryForm.doc_issued ? entryForm.doc_issued.checked : false,
      }));
    } catch (e) {}
  };
  entryForm.addEventListener("input", saveDraft);
  entryForm.addEventListener("change", saveDraft);

  // Auto-vinculo de categoria/centro de custo pela descricao
  if (entryDesc) {
    let suggestTimer = null;
    entryDesc.addEventListener("input", () => {
      clearTimeout(suggestTimer);
      suggestTimer = setTimeout(async () => {
        const desc = entryDesc.value.trim();
        if (!desc) return;
        const catSel = entryForm.querySelector('[name="category_id"]');
        const ccSel = entryForm.querySelector('[name="cost_center_id"]');
        const url = isTitleMode()
          ? `/api/titles/suggest-link?description=${encodeURIComponent(desc)}`
          : `/api/transactions/suggest-link?description=${encodeURIComponent(desc)}`;
        try {
          const res = await api(url);
          if (res && res.category_id && catSel && !catSel.value) {
            catSel.value = res.category_id;
            catSel.title = "Preenchido automaticamente pelo histórico";
          }
          if (res && res.cost_center_id && ccSel && !ccSel.value) {
            ccSel.value = res.cost_center_id;
            ccSel.title = "Preenchido automaticamente pelo histórico";
          }
        } catch (e) {}
      }, 400);
    });
  }
  try {
    const raw = localStorage.getItem(DRAFT_KEY);
    if (raw) {
      const d = JSON.parse(raw);
      if (d.entry_kind === "payable" || d.entry_kind === "receivable") {
        entryKind.value = d.entry_kind;
        syncEntryMode();
      }
      if (d.date) entryForm.date.value = d.date;
      if (d.description) entryForm.description.value = d.description;
      if (d.account_id !== undefined) entryAccount.value = d.account_id;
      if (d.category_id !== undefined && d.category_id !== null && d.category_id !== "")
        entryForm.category_id.value = d.category_id;
      if (d.cost_center_id !== undefined && d.cost_center_id !== null && d.cost_center_id !== "")
        entryForm.cost_center_id.value = d.cost_center_id;
      if (d.amount) entryForm.amount.value = d.amount;
      if (business && entryForm.doc_issued && d.doc_issued) entryForm.doc_issued.checked = !!d.doc_issued;
    }
  } catch (e) {}

  const updateBulkState = () => {
    const count = selectedTxnIds.size;
    const deleteBtn = document.getElementById("bulk-delete-btn");
    const recBtn = document.getElementById("bulk-reconcile-btn");
    const unrecBtn = document.getElementById("bulk-unreconcile-btn");
    const catBtn = document.getElementById("bulk-category-btn");
    if (deleteBtn) deleteBtn.disabled = count === 0;
    if (recBtn) recBtn.disabled = count === 0;
    if (unrecBtn) unrecBtn.disabled = count === 0;
    if (catBtn) catBtn.disabled = count === 0;
  };

  app.querySelectorAll('input[data-action="select"]').forEach((cb) => {
    cb.addEventListener("change", () => {
      const id = Number(cb.value);
      if (cb.checked) selectedTxnIds.add(id); else selectedTxnIds.delete(id);
      updateBulkState();
    });
  });

  app.querySelectorAll('input[data-action="select-all"]').forEach((cb) => {
    cb.addEventListener("change", () => {
      const dayCard = cb.closest(".txn-day-card");
      const ids = dayCard
        ? Array.from(dayCard.querySelectorAll('input[data-action="select"]')).map((x) => Number(x.value))
        : txns.map((t) => t.id);
      ids.forEach((id) => {
        if (cb.checked) selectedTxnIds.add(id); else selectedTxnIds.delete(id);
      });
      dayCard?.querySelectorAll('input[data-action="select"]').forEach((x) => { x.checked = cb.checked; });
      updateBulkState();
    });
  });

  const bulkDeleteBtn = document.getElementById("bulk-delete-btn");
  if (bulkDeleteBtn) {
    bulkDeleteBtn.addEventListener("click", async () => {
      if (!selectedTxnIds.size) return;
      if (!window.confirm(`Excluir ${selectedTxnIds.size} transação(ões)?`)) return;
      const scrollY = window.scrollY;
      try {
        for (const id of selectedTxnIds) {
          await api(`/api/transactions/${id}`, { method: "DELETE" });
        }
        await refreshCache();
        await navigate();
        window.scrollTo(0, scrollY);
        toast("Transações excluídas");
      } catch (err) { toast(err.message, true); }
    });
  }

  const bulkRecBtn = document.getElementById("bulk-reconcile-btn");
  if (bulkRecBtn) {
    bulkRecBtn.addEventListener("click", async () => {
      if (!selectedTxnIds.size) return;
      const scrollY = window.scrollY;
      try {
        for (const id of selectedTxnIds) {
          await api(`/api/transactions/${id}/reconcile`, { method: "POST", body: JSON.stringify({ reconciled: true }) });
        }
        await refreshCache();
        await navigate();
        window.scrollTo(0, scrollY);
        toast("Transações conciliadas");
      } catch (err) { toast(err.message, true); }
    });
  }

  const bulkUnrecBtn = document.getElementById("bulk-unreconcile-btn");
  if (bulkUnrecBtn) {
    bulkUnrecBtn.addEventListener("click", async () => {
      if (!selectedTxnIds.size) return;
      const scrollY = window.scrollY;
      try {
        for (const id of selectedTxnIds) {
          await api(`/api/transactions/${id}/reconcile`, { method: "POST", body: JSON.stringify({ reconciled: false }) });
        }
        await refreshCache();
        await navigate();
        window.scrollTo(0, scrollY);
        toast("Transações desconciliadas");
      } catch (err) { toast(err.message, true); }
    });
  }

  const bulkCatBtn = document.getElementById("bulk-category-btn");
  if (bulkCatBtn) {
    bulkCatBtn.addEventListener("click", async () => {
      if (!selectedTxnIds.size) return;
      const catId = document.getElementById("bulk-category").value;
      if (catId === "__keep__") {
        toast("Escolha a categoria em lote (ou “— sem categoria —”) antes de aplicar.", true);
        return;
      }
      const categoryId = catId ? Number(catId) : null;
      const scrollY = window.scrollY;
      try {
        for (const id of selectedTxnIds) {
          const txn = txns.find((t) => t.id === id);
          if (!txn || txn.transfer_account_id != null || (txn.splits && txn.splits.length)) continue;
          await api(`/api/transactions/${id}`, {
            method: "PUT",
            body: JSON.stringify({
              date: txn.date,
              description: txn.description,
              account_id: txn.account_id,
              amount: txn.amount,
              category_id: categoryId,
              reconciled: txn.reconciled,
              doc_issued: txn.doc_issued,
              cost_center_id: txn.cost_center_id,
              transfer_account_id: txn.transfer_account_id,
              splits: txn.splits,
              notes: txn.notes,
            }),
          });
        }
        await refreshCache();
        await navigate();
        window.scrollTo(0, scrollY);
        toast("Categoria aplicada");
      } catch (err) { toast(err.message, true); }
    });
  }

  app.querySelectorAll("tr[data-id]").forEach((tr) => {
    const id = Number(tr.dataset.id);
    const txn = txns.find((t) => t.id === id);
    tr.querySelector('[data-action="edit"]').addEventListener("click", () => {
      startInlineEdit(tr, txn);
    });
    tr.querySelector('[data-action="delete"]').addEventListener("click", () => {
      startInlineTxnDelete(tr, id);
    });
    const reconcileBox = tr.querySelector('[data-action="reconcile"]');
    if (reconcileBox) {
      reconcileBox.addEventListener("change", async (ev) => {
        try {
          await api(`/api/transactions/${id}/reconcile`, {
            method: "POST",
            body: JSON.stringify({ reconciled: ev.target.checked }),
          });
          toast("Conciliação atualizada");
        } catch (err) {
          ev.target.checked = !ev.target.checked;
          toast(err.message, true);
        }
      });
    }
    const linkBtn = tr.querySelector('[data-action="link-title"]');
    if (linkBtn) {
      linkBtn.addEventListener("click", () => {
        startInlineTitleLink(tr, txn);
      });
    }
    const unsettleBtn = tr.querySelector('[data-action="unsettle"]');
    if (unsettleBtn) {
      unsettleBtn.addEventListener("click", async () => {
        if (!confirmAction("Desvincular esta transação do título? O título voltará a ficar em aberto.")) {
          return;
        }
        try {
          await api(`/api/transactions/${id}/unsettle`, { method: "POST" });
          await navigate();
          toast("Título reaberto.");
        } catch (err) { toast(err.message, true); }
      });
    }
  });

  app.querySelectorAll("tr[data-title-id]").forEach((tr) => {
    const id = Number(tr.dataset.titleId);
    const title = allTitles.find((t) => t.id === id);
    if (!title) return;
    const payBtn = tr.querySelector('[data-title-action="pay"]');
    if (payBtn) {
      payBtn.addEventListener("click", async () => {
        const remaining = remainingOf(title);
        const isReceivable = title.type === "receivable";
        const input = window.prompt(
          isReceivable ? "Valor a receber (centavos):" : "Valor a pagar (centavos):",
          String(remaining)
        );
        if (input === null) return;
        const amount = parseBRL(input);
        if (amount === null || amount <= 0) { toast("Valor inválido", true); return; }
        try {
          await api(`/api/titles/${id}/pay`, {
            method: "POST",
            body: JSON.stringify({ paid_date: todayISO(), amount }),
          });
          await navigate();
          toast(isReceivable ? "Recebimento registrado!" : "Pagamento registrado!");
        } catch (err) { toast(err.message, true); }
      });
    }
    const editBtn = tr.querySelector('[data-title-action="edit"]');
    if (editBtn) {
      editBtn.addEventListener("click", () => startTitleEdit(title));
    }
    const seriesBtn = tr.querySelector('[data-title-action="delete-series"]');
    if (seriesBtn) {
      seriesBtn.addEventListener("click", async () => {
        if (!window.confirm("Excluir as parcelas em aberto desta série? As parcelas já pagas ou parciais serão mantidas.")) return;
        try {
          const res = await api(`/api/titles/series/${encodeURIComponent(title.recurrence_id)}`, { method: "DELETE" });
          await navigate();
          toast(`${res.deleted} parcela(s) excluída(s)` + (res.kept ? `; ${res.kept} mantida(s)` : ""));
        } catch (err) { toast(err.message, true); }
      });
    }
    const deleteBtn = tr.querySelector('[data-title-action="delete"]');
    if (deleteBtn) {
      deleteBtn.addEventListener("click", async () => {
        if (!window.confirm("Excluir título?")) return;
        try {
          await api(`/api/titles/${id}`, { method: "DELETE" });
          await navigate();
          toast("Título excluído");
        } catch (err) { toast(err.message, true); }
      });
    }
  });

  // Seleção de parcelas/títulos a vencer: os dados comuns vão para o
  // formulário Lançamento (syncTitleBatchForm) para edição em lote.
  const batchCountEl = document.getElementById("title-batch-count");
  const batchClearBtn = document.getElementById("title-batch-clear");
  const syncTitleBatchBar = () => {
    const count = selectedTitleIds.size;
    if (batchCountEl) {
      batchCountEl.textContent = count
        ? `${count} título(s) selecionado(s)`
        : "Nenhum título selecionado";
    }
    if (batchClearBtn) batchClearBtn.disabled = count === 0;
  };
  app.querySelectorAll("[data-title-select]").forEach((box) => {
    box.addEventListener("change", () => {
      const titleId = Number(box.dataset.titleSelect);
      if (box.checked) selectedTitleIds.add(titleId);
      else selectedTitleIds.delete(titleId);
      syncTitleBatchBar();
      syncTitleBatchForm();
      if (selectedTitleIds.size) {
        entryForm.scrollIntoView({ behavior: "smooth", block: "center" });
      }
    });
  });
  const batchSourceSel = document.getElementById("title-batch-source");
  const batchSelectCategoryBtn = document.getElementById("title-batch-select-category");
  if (batchSourceSel && batchSelectCategoryBtn) {
    batchSourceSel.addEventListener("change", () => {
      batchSelectCategoryBtn.disabled = !batchSourceSel.value;
    });
    batchSelectCategoryBtn.addEventListener("click", () => {
      const wanted = batchSourceSel.value === "__none__"
        ? null : Number(batchSourceSel.value);
      let added = 0;
      for (const title of openTitles) {
        if (title.category_id === wanted) {
          if (!selectedTitleIds.has(title.id)) added += 1;
          selectedTitleIds.add(title.id);
        }
      }
      app.querySelectorAll("[data-title-select]").forEach((box) => {
        box.checked = selectedTitleIds.has(Number(box.dataset.titleSelect));
      });
      syncTitleBatchBar();
      syncTitleBatchForm();
      toast(added
        ? `${added} parcela(s) a vencer da categoria selecionada(s) — edite no Lançamento abaixo.`
        : "Nenhuma parcela a vencer dessa categoria na lista.");
      if (selectedTitleIds.size) {
        entryForm.scrollIntoView({ behavior: "smooth", block: "center" });
      }
    });
  }
  if (batchClearBtn) {
    batchClearBtn.addEventListener("click", () => {
      selectedTitleIds.clear();
      app.querySelectorAll("[data-title-select]").forEach((box) => { box.checked = false; });
      syncTitleBatchBar();
      syncTitleBatchForm();
    });
  }
}

function startInlineTxnDelete(tr, id) {
  const business = currentProfile()?.kind === "business";
  tr.classList.add("editing");
  tr.innerHTML = `
    <td colspan="${business ? 6 : 5}" class="placeholder">Excluir esta transação?</td>
    ${business ? '<td class="cell-doc"></td>' : ""}
    <td class="cell-recon"></td>
    <td class="cell-actions">
      <button class="btn-link danger" data-action="confirm">Excluir</button>
      <button class="btn-link" data-action="cancel">Cancelar</button>
    </td>`;
  tr.querySelector('[data-action="cancel"]').addEventListener("click", () => {
    const scrollY = window.scrollY;
    navigate().then(() => window.scrollTo(0, scrollY));
  });
  tr.querySelector('[data-action="confirm"]').addEventListener("click", async () => {
    if (!confirmAction("Excluir esta transação? Esta ação não pode ser desfeita.")) {
      const scrollY = window.scrollY;
      navigate().then(() => window.scrollTo(0, scrollY));
      return;
    }
    const txn = (txns || []).find((t) => t.id === id);
    const scrollY = window.scrollY;
    try {
      await api(`/api/transactions/${id}`, { method: "DELETE" });
      await refreshCache();
      await navigate();
      window.scrollTo(0, scrollY);
      const undo = txn && !txn.title_id
        ? () => {
            api("/api/transactions", {
              method: "POST",
              body: JSON.stringify({
                date: txn.date,
                description: txn.description,
                account_id: txn.account_id,
                category_id: txn.category_id,
                cost_center_id: txn.cost_center_id,
                amount: txn.amount,
                reconciled: false,
                doc_issued: txn.doc_issued,
                transfer_account_id: txn.transfer_account_id,
                splits: txn.splits,
              }),
            })
              .then(() => refreshCache())
              .then(() => navigate())
              .then(() => toast("Transação restaurada"))
              .catch((err) => toast(err.message, true));
          }
        : null;
      toast("Transação excluída", false, undo ? { label: "Desfazer", onClick: undo } : null);
    } catch (err) {
      toast(err.message, true);
      const s = window.scrollY;
      navigate().then(() => window.scrollTo(0, s));
    }
  });
}

function startInlineTitleLink(tr, txn) {
  if (!txn) return;
  const business = currentProfile()?.kind === "business";
  const params = new URLSearchParams({
    amount: String(txn.amount),
    date: txn.date,
  });
  if (txn.account_id != null) params.set("account_id", String(txn.account_id));
  api(`/api/titles/candidates?${params}`)
    .then((candidates) => {
      if (!candidates.length) {
        toast("Nenhum título em aberto compatível com esta transação.", true);
        return;
      }
      const options = candidates.map((title) => {
        const direction = title.type === "receivable" ? "A receber" : "A pagar";
        return `<option value="${title.id}">${esc(fmtDate(title.due_date))} · ${esc(title.description)} · ${direction} · restante ${fmtMinor(title.remaining)}</option>`;
      }).join("");
      tr.classList.add("editing");
      tr.innerHTML = `
        <td colspan="${business ? 8 : 7}">
          <div class="title-link-inline">
            <span>Baixar título com esta transação:</span>
            <select data-field="title_id">${options}</select>
            <button class="btn-link" data-action="confirm">Confirmar baixa</button>
            <button class="btn-link" data-action="cancel">Cancelar</button>
          </div>
        </td>`;
      tr.querySelector('[data-action="cancel"]').addEventListener("click", () => {
        const scrollY = window.scrollY;
        navigate().then(() => window.scrollTo(0, scrollY));
      });
      tr.querySelector('[data-action="confirm"]').addEventListener("click", async () => {
        const titleId = Number(tr.querySelector('[data-field="title_id"]').value);
        if (!titleId) return;
        try {
          await api(`/api/transactions/${txn.id}/settle`, {
            method: "POST",
            body: JSON.stringify({ title_id: titleId }),
          });
          await refreshCache();
          await navigate();
          toast("Título baixado com a transação.");
        } catch (err) { toast(err.message, true); }
      });
    })
    .catch((err) => toast(err.message, true));
}

function startInlineEdit(tr, txn) {
  if (!txn) {
    navigate();
    return;
  }
  const editableCat = txn.transfer_account_id == null && txn.splits.length === 0;
  const business = currentProfile()?.kind === "business";
  tr.classList.add("editing");
  tr.innerHTML = `
    <td class="cell-date"><input type="date" data-field="date" value="${esc(txn.date)}"></td>
    <td class="cell-desc"><input data-field="description" maxlength="240" list="entry-description-options" value="${esc(txn.description)}"></td>
    <td class="cell-account">
      <select data-field="account_id">${selectOptions(cache.accounts, txn.account_id)}</select>
    </td>
    <td class="cell-cat">
      ${editableCat
        ? `<select data-field="category_id">${categorySelectHtml(txn.category_id)}</select>`
        : `<span class="placeholder">${esc(transferOrSplitLabel(txn))}</span>`}
    </td>
    ${business ? `<td class="cell-doc"><input type="checkbox" data-field="doc_issued" title="NF emitida" ${txn.doc_issued ? "checked" : ""}></td>` : ""}
    <td class="num cell-amount"><input data-field="amount" class="num" value="${fmtMinor(txn.amount)}"></td>
    <td class="cell-recon"><input type="checkbox" data-field="reconciled" ${txn.reconciled ? "checked" : ""}></td>
    <td class="cell-actions">
      <button class="btn-link" data-action="save" title="Ctrl+Enter salva · Esc cancela">Salvar</button>
      <button class="btn-link" data-action="cancel" title="Esc cancela">Cancelar</button>
    </td>`;

  const catSelect = tr.querySelector('[data-field="category_id"]');
  wireDescriptionAutocomplete(
    tr.querySelector('[data-field="description"]'),
    "entry-description-options"
  );
  focusFirstInput(tr);
  if (catSelect) wireCategorySelect(catSelect);

  tr.querySelector('[data-action="cancel"]').addEventListener("click", () => {
    const scrollY = window.scrollY;
    navigate().then(() => window.scrollTo(0, scrollY));
  });
  tr.querySelector('[data-action="save"]').addEventListener("click", async () => {
    const amount = parseBRL(tr.querySelector('[data-field="amount"]').value);
    if (amount === null) { toast("Valor inválido", true); return; }
    const payload = {
      date: tr.querySelector('[data-field="date"]').value,
      description: tr.querySelector('[data-field="description"]').value,
      account_id: Number(tr.querySelector('[data-field="account_id"]').value),
      amount,
      reconciled: tr.querySelector('[data-field="reconciled"]').checked,
      transfer_account_id: txn.transfer_account_id,
      splits: txn.splits,
      notes: txn.notes,
      doc_issued: business
        ? tr.querySelector('[data-field="doc_issued"]').checked
        : txn.doc_issued,
      category_id: editableCat && catSelect && catSelect.value
        ? Number(catSelect.value) : null,
      cost_center_id: txn.cost_center_id,
    };
    const scrollY = window.scrollY;
    try {
      await api(`/api/transactions/${txn.id}`, { method: "PUT", body: JSON.stringify(payload) });
      await refreshCache();
      await navigate();
      window.scrollTo(0, scrollY);
      const row = document.querySelector(`tr[data-id="${txn.id}"]`);
      row?.querySelector('[data-action="edit"]')?.focus();
      toast("Salvo!");
    } catch (err) { toast(err.message, true); }
  });
}

function startInlineAccountEdit(tr, a) {
  if (!a) return;
  tr.classList.add("editing");
  const typeOptions = Object.entries(ACCOUNT_TYPE_LABELS)
    .map(([value, label]) => `<option value="${value}" ${value === a.type ? "selected" : ""}>${label}</option>`)
    .join("");
  tr.innerHTML = `
    <td><input data-field="name" value="${esc(a.name)}" maxlength="120"></td>
    <td><select data-field="type">${typeOptions}</select></td>
    <td class="num ${a.balance < 0 ? "neg" : ""}">${fmtMinor(a.balance)}</td>
    <td class="num ${a.future < 0 ? "neg" : a.future > 0 ? "pos" : "muted"}">${a.future ? fmtMinor(a.future) : "—"}</td>
    <td class="num"><input data-field="credit_limit" class="num" value="${fmtMinor(a.credit_limit)}"></td>
    <td class="cell-actions">
      <button class="btn-link" data-action="save" title="Ctrl+Enter salva · Esc cancela">Salvar</button>
      <button class="btn-link" data-action="cancel" title="Esc cancela">Cancelar</button>
    </td>`;
  focusFirstInput(tr);
  tr.querySelector('[data-action="cancel"]').addEventListener("click", () => viewAccounts());
  tr.querySelector('[data-action="save"]').addEventListener("click", async () => {
    const name = tr.querySelector('[data-field="name"]').value.trim();
    if (!name) {
      toast("Nome obrigatório", true);
      return;
    }
    const limit = parseBRL(tr.querySelector('[data-field="credit_limit"]').value) ?? 0;
    try {
      await api(`/api/accounts/${a.id}`, {
        method: "PUT",
        body: JSON.stringify({
          name,
          type: tr.querySelector('[data-field="type"]').value,
          active: a.active,
          credit_limit: limit,
        }),
      });
      await refreshCache();
      viewAccounts();
      toast("Salvo!");
    } catch (err) {
      toast(err.message, true);
    }
  });
}

function startInlineAccountDelete(tr, id) {
  tr.classList.add("editing");
  tr.innerHTML = `
    <td colspan="5" class="placeholder">Excluir esta conta?</td>
    <td class="cell-actions">
      <button class="btn-link danger" data-action="confirm">Excluir</button>
      <button class="btn-link" data-action="cancel">Cancelar</button>
    </td>`;
  tr.querySelector('[data-action="cancel"]').addEventListener("click", () => viewAccounts());
  tr.querySelector('[data-action="confirm"]').addEventListener("click", async () => {
    if (!confirmAction("Excluir esta conta? Isso também exige que ela não tenha transações vinculadas.")) {
      viewAccounts();
      return;
    }
    try {
      await api(`/api/accounts/${id}`, { method: "DELETE" });
      await refreshCache();
      viewAccounts();
      toast("Conta excluída");
    } catch (err) {
      toast(err.message, true);
      viewAccounts();
    }
  });
}

function transferOrSplitLabel(txn) {
  if (txn.transfer_account_id != null) {
    return `Transferência → ${accountName(txn.transfer_account_id)}`;
  }
  return txn.splits.map((s) => categoryName(s.category_id)).join(", ");
}

// Ao escolher "+ Nova categoria…", edita inline sem popup.
function wireCategorySelect(select) {
  if (!select) return;
  select.addEventListener("change", async () => {
    if (select.value !== "__new__") return;
    const tr = select.closest("tr");
    if (tr && tr.classList.contains("category-inline")) return;
    const container = document.createElement("div");
    container.className = "category-inline";
    container.innerHTML = `
      <div class="form-row form-flex category-inline-row">
        <label>Nova categoria <input name="cat-name" maxlength="120"></label>
        <label>Tipo
          <select name="cat-kind">
            <option value="expense">Despesa</option>
            <option value="income">Receita</option>
          </select>
        </label>
        <label>Categoria pai
          <select name="cat-parent">
            <option value="">— sem pai (principal) —</option>
            ${(cache.categories || []).map((c) => `<option value="${c.id}">${esc(c.name)} (${c.kind === "income" ? "receita" : "despesa"})</option>`).join("")}
          </select>
        </label>
        <button type="button" data-action="save">Criar</button>
        <button type="button" data-action="cancel" class="btn-link">Cancelar</button>
      </div>`;
    select.parentElement.appendChild(container);
    select.value = "";
    container.querySelector('[data-action="cancel"]').addEventListener("click", () => {
      container.remove();
    });
    container.querySelector('[data-action="save"]').addEventListener("click", async () => {
      const name = container.querySelector('[name="cat-name"]').value.trim();
      if (!name) {
        toast("Nome obrigatório", true);
        return;
      }
      try {
        const created = await api("/api/categories", {
          method: "POST",
          body: JSON.stringify({
            name,
            kind: container.querySelector('[name="cat-kind"]').value,
            parent_id: container.querySelector('[name="cat-parent"]').value
              ? Number(container.querySelector('[name="cat-parent"]').value) : null,
          }),
        });
        await refreshCache();
        select.innerHTML = categorySelectHtml(created.id);
        select.value = String(created.id);
        container.remove();
        toast("Categoria criada!");
      } catch (err) {
        toast(err.message, true);
      }
    });
  });
}

// Ao escolher "+ Novo centro de custo…", cria inline sem popup.
function wireCostCenterSelect(select) {
  if (!select) return;
  select.addEventListener("change", async () => {
    if (select.value !== "__new__") return;
    const tr = select.closest("tr");
    if (tr && tr.classList.contains("cost-center-inline")) return;
    const container = document.createElement("div");
    container.className = "category-inline cost-center-inline";
    container.innerHTML = `
      <div class="form-row form-flex category-inline-row">
        <label>Novo centro de custo <input name="cc-name" maxlength="120"></label>
        <button type="button" data-action="save">Criar</button>
        <button type="button" data-action="cancel" class="btn-link">Cancelar</button>
      </div>`;
    select.parentElement.appendChild(container);
    select.value = "";
    container.querySelector('[data-action="cancel"]').addEventListener("click", () => {
      container.remove();
    });
    container.querySelector('[data-action="save"]').addEventListener("click", async () => {
      const name = container.querySelector('[name="cc-name"]').value.trim();
      if (!name) {
        toast("Nome obrigatório", true);
        return;
      }
      try {
        const created = await api("/api/cost-centers", {
          method: "POST",
          body: JSON.stringify({ name }),
        });
        await refreshCache();
        select.innerHTML = costCenterSelectHtml(created.id);
        select.value = String(created.id);
        container.remove();
        toast("Centro de custo criado!");
      } catch (err) {
        toast(err.message, true);
      }
    });
  });
}

// ---------- vista: painel (dashboard) ----------

function dashCard(label, value, tone = "", hint = "") {
  return `
    <div class="card">
      <span class="card-label">${esc(label)}</span>
      <span class="card-value ${tone}">${value}</span>
      ${hint ? `<span class="card-hint">${esc(hint)}</span>` : ""}
    </div>`;
}

function dashChangeHint(pct) {
  if (pct === null || pct === undefined) return "sem base de comparação";
  return `${pct >= 0 ? "+" : ""}${pct}% vs. mês anterior`;
}

function renderSuggestions(suggestions) {
  const levels = {
    danger: { className: "suggestion-danger", label: "Prioridade" },
    warning: { className: "suggestion-warning", label: "Atenção" },
    info: { className: "suggestion-info", label: "Dica" },
  };
  if (!suggestions || !suggestions.length) {
    return `
      <ul class="suggestions">
        <li class="suggestion suggestion-success">
          <div class="suggestion-head">
            <span class="suggestion-badge">Tudo certo</span>
            <b>Nenhum ponto de atenção neste mês</b>
          </div>
          <p class="suggestion-detail">
            Continue registrando os lançamentos para manter os indicadores confiáveis.
          </p>
        </li>
      </ul>`;
  }
  const items = suggestions.map((s) => {
    const level = levels[s.level] || levels.info;
    const href = typeof s.href === "string" && s.href.startsWith("#/") ? s.href : "";
    return `
      <li class="suggestion ${level.className}">
        <div class="suggestion-head">
          <span class="suggestion-badge">${level.label}</span>
          <b>${esc(s.title)}</b>
        </div>
        <p class="suggestion-detail">${esc(s.detail)}</p>
        ${href && s.action
          ? `<a class="btn-link suggestion-action" href="${esc(href)}">${esc(s.action)}</a>`
          : ""}
      </li>`;
  }).join("");
  return `<ul class="suggestions">${items}</ul>`;
}

function purposeTodaySlots(cycle) {
  return new Set((cycle && cycle.checkins && cycle.checkins[todayISO()]) || []);
}

function renderPurposeCard(cycle) {
  if (!cycle) {
    return `
      <div class="card purpose-card">
        <span class="card-label">Propósito 90 dias</span>
        <span class="card-value purpose-empty">Defina seu propósito</span>
        <span class="card-hint">Escreva, leia em voz alta e acompanhe 90 dias de constância.</span>
        <a class="btn-link" href="#/proposito">Começar agora</a>
      </div>`;
  }
  const slots = purposeTodaySlots(cycle);
  const status = cycle.completed
    ? "Ciclo concluído"
    : `Dia ${cycle.day}/${cycle.cycle_days} · ${cycle.days_left} restante(s)`;
  const buttons = cycle.completed ? "" : cycle.slots.map((slot) => `
    <button type="button" class="btn-link purpose-toggle ${slots.has(slot) ? "done" : ""}"
      data-purpose-slot="${slot}">
      ${slots.has(slot) ? "✓" : "○"} ${slot === "morning" ? "Manhã" : "Noite"}
    </button>`).join("");
  return `
    <div class="card purpose-card">
      <span class="card-label">Propósito 90 dias · ${esc(status)}</span>
      <span class="card-value purpose-text">${esc(cycle.text)}</span>
      <span class="card-hint">Sequência: ${cycle.streak} dia(s) · ${cycle.complete_days}/${cycle.cycle_days} dias completos</span>
      <div class="purpose-quick">${buttons}<a class="btn-link" href="#/proposito">Ver ciclo</a></div>
    </div>`;
}

async function togglePurposeCheckin(slot, has) {
  const today = todayISO();
  if (has) {
    await api(`/api/purpose/checkin?date=${today}&slot=${slot}`, { method: "DELETE" });
  } else {
    await api("/api/purpose/checkin", {
      method: "POST",
      body: JSON.stringify({ date: today, slot }),
    });
  }
}

function wirePurposeCard(cycle) {
  if (!cycle) return;
  const slots = purposeTodaySlots(cycle);
  app.querySelectorAll("[data-purpose-slot]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const slot = btn.dataset.purposeSlot;
      const wasDone = slots.has(slot);
      try {
        await togglePurposeCheckin(slot, wasDone);
        toast(wasDone ? "Check-in desfeito" : "Check-in registrado!");
        navigate();
      } catch (err) { toast(err.message, true); }
    });
  });
}

async function viewDashboard() {
  const params = new URLSearchParams(location.hash.split("?")[1] || "");
  const now = new Date();
  const year = Number(params.get("ano")) || now.getFullYear();
  const month = Number(params.get("mes")) || now.getMonth() + 1;
  const monthNames = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
  const monthLabel = `${monthNames[month - 1]}/${year}`;

  const [data, purposeData] = await Promise.all([
    api(`/api/reports/dashboard?year=${year}&month=${month}`),
    api("/api/purpose").catch(() => ({ cycle: null })),
  ]);

  const flow = data.flow;
  const titles = data.titles;
  const future = data.future;
  const credit = data.credit;
  const purposeCycle = purposeData.cycle;
  const creditPct = credit.used_pct || 0;

  const resultHint = flow.result >= 0 ? "Sobrou no mês" : "Faltou no mês";
  const savingsHint = flow.savings_rate == null
    ? "Sem receitas no mês"
    : "Parte das receitas que sobrou";
  const payableHint = titles.payable_count
    ? `${titles.payable_count} em aberto${titles.overdue_count ? ` · ${titles.overdue_count} vencido(s)` : ""}`
    : "Nenhum em aberto";
  const receivableHint = titles.receivable_count
    ? `${titles.receivable_count} em aberto`
    : "Nenhum em aberto";
  const futureHint = future.count
    ? `${future.count} agendado(s) · não entram no saldo`
    : "Nenhum agendado";
  const creditUsedHint = credit.limit_total > 0
    ? `${creditPct}% de ${fmtMinor(credit.limit_total)}`
    : "Sem limite cadastrado";

  app.innerHTML = `
    <h2>Painel</h2>
    <p class="section-caption">Quanto entrou, quanto saiu e o que precisa de atenção — em uma olhada.</p>
    <form id="dash-nav" class="form-row form-flex">
      <label>Ano <input type="number" name="year" value="${year}" min="2000" max="2200"></label>
      <label>Mês
        <select name="month">
          ${monthNames.map((m, i) => `<option value="${i + 1}" ${i + 1 === month ? "selected" : ""}>${m}</option>`).join("")}
        </select>
      </label>
      <button type="submit">Ver</button>
    </form>

    <h3>Resumo de ${monthLabel}</h3>
    <div class="cards">
      ${dashCard("Receitas", fmtMinor(flow.income), "pos", `Entrou no mês · ${dashChangeHint(flow.income_change)}`)}
      ${dashCard("Despesas", fmtMinor(flow.expense), "neg", `Saiu no mês · ${dashChangeHint(flow.expense_change)}`)}
      ${dashCard("Resultado", fmtMinor(flow.result), flow.result < 0 ? "neg" : "pos", resultHint)}
      ${dashCard("Taxa de poupança", flow.savings_rate == null ? "—" : `${flow.savings_rate}%`, flow.savings_rate != null && flow.savings_rate < 0 ? "neg" : "pos", savingsHint)}
    </div>

    <h3>Posição hoje</h3>
    <div class="cards">
      ${dashCard("Saldo em contas", fmtMinor(data.assets_total), data.assets_total < 0 ? "neg" : "pos", "Disponível até hoje")}
      ${dashCard("Patrimônio líquido", fmtMinor(data.net_worth), data.net_worth < 0 ? "neg" : "pos", "Contas menos crédito usado")}
      ${dashCard("Títulos a pagar", fmtMinor(titles.payable_open), titles.payable_count ? "neg" : "", payableHint)}
      ${dashCard("Títulos a receber", fmtMinor(titles.receivable_open), titles.receivable_open > 0 ? "pos" : "", receivableHint)}
      ${dashCard("Lançamentos futuros", fmtMinor(future.net), future.net < 0 ? "neg" : future.net > 0 ? "pos" : "", futureHint)}
      ${dashCard("Crédito usado", fmtMinor(credit.used_total), credit.used_total > 0 ? "neg" : "", creditUsedHint)}
    </div>

    <div class="report-grid">
      <section>
        <h3>Precisa de atenção</h3>
        <p class="section-caption">Prioridades do mês com atalho para resolver.</p>
        ${renderSuggestions(data.suggestions.slice(0, 5))}
      </section>
      <section>
        <h3>Propósito 90 dias</h3>
        <div class="cards">${renderPurposeCard(purposeCycle)}</div>
      </section>
    </div>`;

  document.getElementById("dash-nav").addEventListener("submit", (ev) => {
    ev.preventDefault();
    const f = ev.target;
    location.hash = `#/painel?ano=${f.year.value}&mes=${f.month.value}`;
  });

  wirePurposeCard(purposeCycle);
}

// ---------- vista: relatórios ----------

function drawPie(canvas, data) {
  const ctx = canvas.getContext("2d");
  const total = data.reduce((s, d) => s + d.total, 0);
  if (!total) return;
  const colors = ["#1f5c3a", "#3a7d5c", "#6ba888", "#a02020", "#c05a3a",
    "#d4a24a", "#5a6b8c", "#8c6b8c", "#4a8c8c", "#7d7d3a", "#8c5a5a", "#5a8c5a"];
  const cx = canvas.width / 2, cy = canvas.height / 2, r = Math.min(cx, cy) - 10;
  let angle = -Math.PI / 2;
  data.forEach((d, i) => {
    const slice = (d.total / total) * 2 * Math.PI;
    ctx.beginPath();
    ctx.moveTo(cx, cy);
    ctx.arc(cx, cy, r, angle, angle + slice);
    ctx.closePath();
    ctx.fillStyle = colors[i % colors.length];
    ctx.fill();
    angle += slice;
  });
}

function drawBars(canvas, data) {
  const ctx = canvas.getContext("2d");
  if (!data.length) return;
  const max = Math.max(...data.map((d) => d.total)) || 1;
  const w = canvas.width / data.length;
  data.forEach((d, i) => {
    const h = (d.total / max) * (canvas.height - 20);
    ctx.fillStyle = "#1f5c3a";
    ctx.fillRect(i * w + 5, canvas.height - h, w - 10, h);
  });
}

async function viewReports() {
  const params = new URLSearchParams(location.hash.split("?")[1] || "");
  const year = Number(params.get("ano")) || new Date().getFullYear();
  const start = `${year}-01-01`;
  const end = `${year}-12-31`;

  const [spending, worth, flow, forecast, dre, byCc, byAccount, budgets, aging, monthlyBudgets, incomeBudgets, alertRules] = await Promise.all([
    api(`/api/reports/spending?start=${start}&end=${end}`),
    api("/api/reports/net-worth"),
    api(`/api/reports/cash-flow?start=${start}&end=${end}`),
    api("/api/reports/forecast?months=12"),
    api(`/api/reports/income-statement?start=${start}&end=${end}`),
    api(`/api/reports/by-cost-center?start=${start}&end=${end}`),
    api(`/api/reports/by-account?start=${start}&end=${end}`).catch(() => []),
    api(`/api/budgets?year=${year}`).catch(() => []),
    api("/api/reports/aging").catch(() => null),
    api(`/api/budgets?year=${year}&month=${new Date().getMonth() + 1}`).catch(() => []),
    api(`/api/budgets?year=${year}&kind=income`).catch(() => []),
    api("/api/alerts").catch(() => []),
  ]);

  const spendRows = spending.map((r) => `
    <tr><td>${esc(r.category)}</td><td class="num">${fmtMinor(r.total)}</td></tr>`).join("");
  const worthRows = worth.accounts.map((a) => `
    <tr><td>${esc(a.name)}</td><td class="num ${a.balance < 0 ? "neg" : ""}">${fmtMinor(a.balance)}</td></tr>`).join("");
  const flowRows = flow.map((f) => `
    <tr>
      <td>${esc(f.month)}</td>
      <td class="num pos">${fmtMinor(f.inflow)}</td>
      <td class="num neg">${fmtMinor(f.outflow)}</td>
      <td class="num ${f.net < 0 ? "neg" : "pos"}">${fmtMinor(f.net)}</td>
    </tr>`).join("");
  const forecastRows = forecast.map((f) => `
    <tr>
      <td>${esc(f.month)}</td>
      <td class="num pos">${fmtMinor(f.inflow)}</td>
      <td class="num neg">${fmtMinor(f.outflow)}</td>
      <td class="num ${f.net < 0 ? "neg" : "pos"}">${fmtMinor(f.net)}</td>
      <td class="num">${fmtMinor(f.projected_balance)}</td>
    </tr>`).join("");
  const dreRevenueRows = (dre.revenues || []).map((r) => `
    <tr><td>${esc(r.category)}</td><td class="num pos">${fmtMinor(r.total)}</td></tr>`).join("");
  const dreExpenseRows = (dre.expenses || []).map((r) => `
    <tr><td>${esc(r.category)}</td><td class="num neg">${fmtMinor(r.total)}</td></tr>`).join("");
  const ccRows = byCc.map((r) => `
    <tr><td>${esc(r.cost_center)}</td><td class="num ${r.total < 0 ? "neg" : "pos"}">${fmtMinor(r.total)}</td></tr>`).join("");
  const accountRowsReport = byAccount.map((r) => `
    <tr><td>${esc(r.account)}</td><td class="num ${r.total < 0 ? "neg" : "pos"}">${fmtMinor(r.total)}</td></tr>`).join("");
  const budgetRows = budgets.map((r) => `
    <tr>
      <td>${esc(r.category)}</td>
      <td class="num">${fmtMinor(r.annual_planned)}</td>
      <td class="num">${fmtMinor(r.annual_actual)}</td>
      <td class="num ${r.annual_remaining < 0 ? "neg" : "pos"}">${fmtMinor(r.annual_remaining)}</td>
    </tr>`).join("");
  const budgetPlannedTotal = budgets.reduce((s, r) => s + (r.annual_planned || 0), 0);
  const budgetActualTotal = budgets.reduce((s, r) => s + (r.annual_actual || 0), 0);
  const budgetRemainingTotal = budgetPlannedTotal - budgetActualTotal;
  const monthlyBudgetRows = (monthlyBudgets || []).map((r) => `
    <tr>
      <td>${esc(r.category)}</td>
      <td class="num">${fmtMinor(r.planned)}</td>
      <td class="num">${fmtMinor(r.actual)}</td>
      <td class="num ${r.remaining < 0 ? "neg" : "pos"}">${fmtMinor(r.remaining)}</td>
    </tr>`).join("");
  const incomeBudgetRows = (incomeBudgets || []).map((r) => `
    <tr>
      <td>${esc(r.category)}</td>
      <td class="num">${fmtMinor(r.annual_planned)}</td>
      <td class="num">${fmtMinor(r.annual_actual)}</td>
      <td class="num ${r.annual_remaining < 0 ? "neg" : "pos"}">${fmtMinor(r.annual_remaining)}</td>
    </tr>`).join("");
  const ALERT_RULE_LABELS = {
    percent_budget: "Gasto ≥ limiar % do orçamento",
    min_balance: "Saldo abaixo do mínimo",
    overdue_titles: "Títulos vencidos",
    duplicate_charge: "Possível cobrança duplicada",
  };
  const alertRuleRows = (alertRules || []).map((rule) => `
    <tr data-rule-id="${rule.id}">
      <td>${esc(ALERT_RULE_LABELS[rule.type] || rule.type)}</td>
      <td>${rule.scope_type === "category"
        ? esc(cache.categories.find((c) => c.id === rule.scope_id)?.name || "—")
        : rule.scope_type === "account"
          ? esc(cache.accounts.find((a) => a.id === rule.scope_id)?.name || "—")
          : "Geral"}</td>
      <td class="num">${rule.type === "percent_budget"
        ? `${rule.threshold_pct}%`
        : rule.type === "min_balance" ? fmtMinor(rule.min_balance_cents || 0) : "—"}</td>
      <td class="cell-actions">
        <button class="btn-link danger" data-action="delete-rule">Excluir</button>
      </td>
    </tr>`).join("");
  const agingBuckets = [
    ["current", "A vencer"],
    ["overdue_1_30", "Vencido 1–30 dias"],
    ["overdue_31_60", "Vencido 31–60 dias"],
    ["overdue_61_90", "Vencido 61–90 dias"],
    ["overdue_90_plus", "Vencido há mais de 90 dias"],
    ["total", "Total em aberto"],
  ];
  const agingRows = agingBuckets.map(([key, label]) => {
    const rec = aging?.receivable?.[key] || { amount: 0, count: 0 };
    const pay = aging?.payable?.[key] || { amount: 0, count: 0 };
    const totalRow = key === "total";
    return `
    <tr${totalRow ? ' class="total-row"' : ""}>
      <td>${label}</td>
      <td class="num pos">${fmtMinor(rec.amount)}</td>
      <td class="num">${rec.count}</td>
      <td class="num neg">${fmtMinor(pay.amount)}</td>
      <td class="num">${pay.count}</td>
    </tr>`;
  }).join("");
  const expenseCats = cache.categories.filter((c) => c.kind === "expense");

  app.innerHTML = `
    <h2>Relatórios — ${year}</h2>
    <form id="rep-nav" class="form-row form-flex">
      <label>Ano <input type="number" name="year" value="${year}" min="2000" max="2200"></label>
      <button type="submit">Ver</button>
      <button type="button" id="rep-pdf">Gerar PDF</button>
      <a class="btn-link" href="/api/reports/export-irpf.csv?year=${year}" download>Exportar IRPF (CSV)</a>
      <a class="btn-link" href="/api/reports/export.txf?year=${year}" download>Exportar TXF</a>
    </form>

    <div class="report-grid">
      <section>
        <h3>Gastos por categoria</h3>
        <div class="table-wrap">
          <table class="grid">
            <thead><tr><th>Categoria</th><th class="num">Total</th></tr></thead>
            <tbody>${spendRows || '<tr><td colspan="2" class="placeholder">Sem gastos no período — categorize lançamentos para aparecer aqui.</td></tr>'}</tbody>
          </table>
        </div>
      </section>
      <section>
        <h3>Distribuição</h3>
        <canvas id="pie" width="260" height="260"></canvas>
      </section>
    </div>

    <h3>Patrimônio líquido: <span class="${worth.total < 0 ? "neg" : "pos"}">${fmtMinor(worth.total)}</span></h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Conta</th><th class="num">Saldo</th></tr></thead>
        <tbody>${worthRows || '<tr><td colspan="2" class="placeholder">Sem contas ainda — cadastre a primeira em "Contas".</td></tr>'}</tbody>
      </table>
    </div>

    <h3>Fluxo de caixa</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Mês</th><th class="num">Entradas</th><th class="num">Saídas</th>
          <th class="num">Saldo</th></tr></thead>
        <tbody>${flowRows || '<tr><td colspan="4" class="placeholder">Sem movimentos.</td></tr>'}</tbody>
      </table>
    </div>

    <h3 id="relatorio-orcamento">Orçamento do ano</h3>
    <p class="section-caption">Planejado x realizado por categoria. O fluxo de caixa acima mostra
      as entradas e saídas que alimentam o realizado.</p>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Categoria</th><th class="num">Planejado</th><th class="num">Realizado</th>
          <th class="num">Saldo</th></tr></thead>
        <tbody>${budgetRows || '<tr><td colspan="4" class="placeholder">Sem orçamento anual. Defina os valores abaixo.</td></tr>'}</tbody>
        <tfoot><tr>
          <td><b>Total</b></td>
          <td class="num"><b>${fmtMinor(budgetPlannedTotal)}</b></td>
          <td class="num"><b>${fmtMinor(budgetActualTotal)}</b></td>
          <td class="num ${budgetRemainingTotal < 0 ? "neg" : "pos"}"><b>${fmtMinor(budgetRemainingTotal)}</b></td>
        </tr></tfoot>
      </table>
    </div>
    <details class="inline-form">
      <summary>Definir orçamento (mensal e/ou anual)</summary>
      <form id="report-budget-form" class="form-row form-flex">
        <label>Categoria <select name="category_id">${categorySelectHtml(null)}</select></label>
        <label>Mês
          <select name="month">
            ${["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"].map((m, i) => `<option value="${i + 1}" ${i + 1 === new Date().getMonth() + 1 ? "selected" : ""}>${m}</option>`).join("")}
          </select>
        </label>
        <label>Valor mensal <input name="planned" class="num" placeholder="(manter)"></label>
        <label>Valor anual <input name="annual_planned" class="num" placeholder="(manter)"></label>
        <button type="submit">Salvar orçamento</button>
      </form>
    </details>

    <h3>Orçamento do mês (realizado)</h3>
    <p class="section-caption">Planejado mensal registrado por categoria (sem ele, vale a cota mensal do anual).</p>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Categoria</th><th class="num">Planejado</th><th class="num">Realizado</th>
          <th class="num">Saldo</th></tr></thead>
        <tbody>${monthlyBudgetRows || '<tr><td colspan="4" class="placeholder">Sem orçamento para este mês.</td></tr>'}</tbody>
      </table>
    </div>

    <h3>Orçamento de receitas do ano</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Categoria</th><th class="num">Planejado</th><th class="num">Realizado</th>
          <th class="num">Saldo</th></tr></thead>
        <tbody>${incomeBudgetRows || '<tr><td colspan="4" class="placeholder">Sem orçamento de receitas.</td></tr>'}</tbody>
      </table>
    </div>

    <h3>Alertas configuráveis</h3>
    <p class="section-caption">Regras próprias avaliadas no painel ("Precisa de atenção"), além dos alertas automáticos.</p>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Tipo</th><th>Escopo</th><th class="num">Limiar</th><th></th></tr></thead>
        <tbody>${alertRuleRows || '<tr><td colspan="4" class="placeholder">Nenhuma regra configurada.</td></tr>'}</tbody>
      </table>
    </div>
    <form id="alert-rule-form" class="form-row form-flex">
      <label>Tipo
        <select name="type">
          <option value="percent_budget">Gasto ≥ % do orçamento (categoria)</option>
          <option value="min_balance">Saldo abaixo do mínimo (conta)</option>
          <option value="overdue_titles">Títulos vencidos</option>
          <option value="duplicate_charge">Possível cobrança duplicada</option>
        </select>
      </label>
      <label>Categoria <select name="category_id">
        <option value="">— nenhuma —</option>
        ${(cache.categories || []).map((c) => `<option value="${c.id}">${esc(c.name)}</option>`).join("")}
      </select></label>
      <label>Conta <select name="account_id">
        <option value="">— nenhuma —</option>
        ${selectOptions(cache.accounts)}
      </select></label>
      <label>Limiar (%) <input name="threshold_pct" type="number" min="1" max="1000" value="80" class="num"></label>
      <label>Saldo mínimo <input name="min_balance" value="0,00" class="num"></label>
      <button type="submit">Adicionar regra</button>
    </form>

    <h3>Projeção de fluxo de caixa (12 meses)</h3>
    <p class="section-caption">Inclui transações futuras e o saldo em aberto dos
      títulos com vencimento em cada mês.</p>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Mês</th><th class="num">Entradas</th><th class="num">Saídas</th>
          <th class="num">Saldo do mês</th><th class="num">Saldo projetado</th></tr></thead>
        <tbody>${forecastRows || '<tr><td colspan="5" class="placeholder">Sem projeção.</td></tr>'}</tbody>
      </table>
    </div>

    <h3>Envelhecimento de recebíveis e pagáveis</h3>
    <p class="section-caption">Saldo em aberto por faixa de vencimento
      (referência: ${aging?.as_of ? fmtDate(aging.as_of) : "hoje"}).</p>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Faixa</th><th class="num">A receber</th><th class="num">Qtd.</th>
          <th class="num">A pagar</th><th class="num">Qtd.</th></tr></thead>
        <tbody>${agingRows || '<tr><td colspan="5" class="placeholder">Sem títulos em aberto.</td></tr>'}</tbody>
      </table>
    </div>

    <h3>DRE simplificado — ${year}</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Receitas</th><th class="num">Total</th></tr></thead>
        <tbody>${dreRevenueRows || '<tr><td colspan="2" class="placeholder">Sem receitas.</td></tr>'}</tbody>
        <tfoot><tr><td>Total receitas</td><td class="num pos">${fmtMinor(dre.revenue_total)}</td></tr></tfoot>
      </table>
    </div>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Despesas</th><th class="num">Total</th></tr></thead>
        <tbody>${dreExpenseRows || '<tr><td colspan="2" class="placeholder">Sem despesas.</td></tr>'}</tbody>
        <tfoot><tr><td>Total despesas</td><td class="num neg">${fmtMinor(dre.expense_total)}</td></tr></tfoot>
      </table>
    </div>
    <p><b>Resultado: <span class="${dre.result < 0 ? "neg" : "pos"}">${fmtMinor(dre.result)}</span></b></p>

    <h3>Totais por centro de custo — ${year}</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Centro de custo</th><th class="num">Total</th></tr></thead>
        <tbody>${ccRows || '<tr><td colspan="2" class="placeholder">Sem centros de custo ainda — crie em "Centros de custo".</td></tr>'}</tbody>
      </table>
    </div>

    <h3>Totais por conta — ${year}</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Conta</th><th class="num">Total</th></tr></thead>
        <tbody>${accountRowsReport || '<tr><td colspan="2" class="placeholder">Sem contas ainda — cadastre a primeira em "Contas".</td></tr>'}</tbody>
      </table>
    </div>

    <h3>Planejador de longo prazo (Lifetime/FIRE)</h3>
    <p class="section-caption">Projeta seu patrimônio em valores de hoje cruzando idade,
      renda, inflação (IPCA), retorno real esperado e metas. Simulação — não altera lançamentos.</p>
    <form id="lifetime-form" class="form-row form-flex">
      <label>Idade atual <input name="current_age" type="number" min="1" max="110" value="35" class="num" required></label>
      <label>Aposentadoria aos <input name="retirement_age" type="number" min="1" max="110" value="65" class="num" required></label>
      <label>Renda mensal <input name="monthly_income" class="num" required></label>
      <label>Gasto mensal <input name="monthly_expense" class="num" required></label>
      <label>Patrimônio atual <input name="current_wealth" class="num" placeholder="(usar patrimônio líquido)"></label>
      <label>Inflação (% a.a.) <input name="inflation_pct" value="4,5" class="num"></label>
      <label>Retorno real (% a.a.) <input name="real_return_pct" value="6" class="num"></label>
      <label>Cresc. real da renda (% a.a.) <input name="income_growth_pct" value="0" class="num"></label>
      <button type="submit">Projetar</button>
    </form>
    <div id="lifetime-goals"></div>
    <button type="button" class="btn-link" id="lifetime-add-goal">Adicionar meta</button>
    <div id="lifetime-result"></div>

    <h3>Carnê-Leão mensal (estimativa IRPF)</h3>
    <form id="carna-form" class="form-row form-flex">
      <label>Ano <input name="year" type="number" value="${year}" class="num"></label>
      <label>Renda mensal tributável <input name="income" class="num" required></label>
      <label>Deduções (previdência etc.) <input name="deductions" value="0,00" class="num"></label>
      <button type="submit">Simular imposto</button>
    </form>
    <div id="carna-result"></div>

    <h3>Simulador de dívidas</h3>
    <p class="section-caption">Compare SAC × Price para um financiamento e simule a
      quitação acelerada (avalanche: maior taxa primeiro; bola de neve: menor saldo primeiro).</p>
    <form id="debt-compare-form" class="form-row form-flex">
      <label>Principal <input name="principal" class="num" required></label>
      <label>Taxa (% a.m.) <input name="monthly_rate_pct" value="1,00" class="num" required></label>
      <label>Meses <input type="number" name="months" min="1" max="600" value="12" class="num"></label>
      <button type="submit">Comparar SAC × Price</button>
    </form>
    <div id="debt-compare-result"></div>
    <div id="debt-rows"></div>
    <div class="form-row form-flex">
      <button type="button" class="btn-link" id="debt-add-row">Adicionar dívida</button>
      <label>Aporte extra/mês <input id="debt-extra" value="0,00" class="num"></label>
      <label>Estratégia
        <select id="debt-strategy">
          <option value="avalanche">Avalanche (maior taxa)</option>
          <option value="snowball">Bola de neve (menor saldo)</option>
        </select>
      </label>
      <button type="button" class="btn-link" id="debt-simulate">Simular quitação</button>
    </div>
    <div id="debt-payoff-result"></div>

    <canvas id="bars" width="800" height="180"></canvas>`;

  document.getElementById("rep-nav").addEventListener("submit", (ev) => {
    ev.preventDefault();
    location.hash = `#/relatorios?ano=${ev.target.year.value}`;
  });

  document.getElementById("rep-pdf").addEventListener("click", () => {
    openReport(`/reports/print?year=${year}`);
  });

  // Simulador de dívidas (SAC/Price + avalanche/bola de neve)
  const debtRowsBox = document.getElementById("debt-rows");
  if (debtRowsBox) {
    const addDebtRow = () => {
      const row = document.createElement("div");
      row.className = "form-row form-flex debt-row";
      row.innerHTML = `
        <label>Nome <input name="name" maxlength="120"></label>
        <label>Saldo <input name="balance" class="num"></label>
        <label>Taxa (% a.m.) <input name="rate" value="1,00" class="num"></label>
        <label>Parcela mínima <input name="min_payment" class="num"></label>
        <button type="button" class="btn-link danger" data-remove-debt>Remover</button>`;
      debtRowsBox.appendChild(row);
      row.querySelector("[data-remove-debt]").addEventListener("click", () => row.remove());
    };
    addDebtRow();
    addDebtRow();
    document.getElementById("debt-add-row").addEventListener("click", addDebtRow);

    document.getElementById("debt-compare-form").addEventListener("submit", async (ev) => {
      ev.preventDefault();
      const f = ev.target;
      const out = document.getElementById("debt-compare-result");
      try {
        const res = await api("/api/debt/simulate", {
          method: "POST",
          body: JSON.stringify({
            mode: "compare",
            principal_cents: parseBRL(f.principal.value) ?? 0,
            monthly_rate_pct: (f.monthly_rate_pct.value || "0").replace(",", "."),
            months: Number(f.months.value || 0),
          }),
        });
        const rowHtml = (label, s) => `
          <tr><td>${label}</td><td class="num">${fmtMinor(s.first_payment)}</td>
            <td class="num">${fmtMinor(s.last_payment)}</td>
            <td class="num neg">${fmtMinor(s.total_interest)}</td>
            <td class="num">${fmtMinor(s.total_paid)}</td></tr>`;
        out.innerHTML = `
          <div class="table-wrap"><table class="grid">
            <thead><tr><th>Sistema</th><th class="num">1ª parcela</th><th class="num">Última</th>
              <th class="num">Juros totais</th><th class="num">Total pago</th></tr></thead>
            <tbody>${rowHtml("SAC", res.sac)}${rowHtml("Price", res.price)}</tbody>
          </table></div>`;
      } catch (err) { toast(err.message, true); }
    });

    document.getElementById("debt-simulate").addEventListener("click", async () => {
      const debts = [...debtRowsBox.querySelectorAll(".debt-row")].map((row) => ({
        name: row.querySelector('[name="name"]').value.trim(),
        balance_cents: parseBRL(row.querySelector('[name="balance"]').value) ?? 0,
        monthly_rate_pct: (row.querySelector('[name="rate"]').value || "0").replace(",", "."),
        min_payment_cents: parseBRL(row.querySelector('[name="min_payment"]').value) ?? 0,
      })).filter((d) => d.name && d.balance_cents > 0);
      const out = document.getElementById("debt-payoff-result");
      if (!debts.length) { toast("Informe ao menos uma dívida com saldo.", true); return; }
      try {
        const res = await api("/api/debt/simulate", {
          method: "POST",
          body: JSON.stringify({
            mode: "payoff",
            debts,
            extra_monthly_cents: parseBRL(document.getElementById("debt-extra").value) ?? 0,
            strategy: document.getElementById("debt-strategy").value,
          }),
        });
        out.innerHTML = `
          <p><b>${res.months} mês(es)</b> até quitar · juros totais
            <b>${fmtMinor(res.total_interest)}</b> · economia vs. só o mínimo:
            <b class="pos">${fmtMinor(res.interest_saved)}</b> e
            <b>${res.months_saved} mês(es)</b> a menos.</p>
          <ul>${res.debts.map((d) =>
            `<li>${esc(d.name)}: quitada no mês ${d.payoff_month || "—"} (juros ${fmtMinor(d.interest)})</li>`).join("")}</ul>`;
      } catch (err) { toast(err.message, true); }
    });
  }

  // Planejador de longo prazo (Lifetime/FIRE)
  const lifetimeGoalsBox = document.getElementById("lifetime-goals");
  if (lifetimeGoalsBox) {
    const addGoalRow = () => {
      const row = document.createElement("div");
      row.className = "form-row form-flex lifetime-goal-row";
      row.innerHTML = `
        <label>Meta <input name="name" maxlength="120" placeholder="Ex.: casa própria"></label>
        <label>Valor (hoje) <input name="target" class="num"></label>
        <label>Ano <input name="target_year" type="number" class="num"></label>
        <button type="button" class="btn-link danger" data-remove-goal>Remover</button>`;
      lifetimeGoalsBox.appendChild(row);
      row.querySelector("[data-remove-goal]").addEventListener("click", () => row.remove());
    };
    addGoalRow();
    document.getElementById("lifetime-add-goal")?.addEventListener("click", addGoalRow);
    document.getElementById("lifetime-form")?.addEventListener("submit", async (ev) => {
      ev.preventDefault();
      const f = ev.target;
      const goals = [...lifetimeGoalsBox.querySelectorAll(".lifetime-goal-row")].map((row) => ({
        name: row.querySelector('[name="name"]').value.trim(),
        target_cents: parseBRL(row.querySelector('[name="target"]').value) ?? 0,
        target_year: Number(row.querySelector('[name="target_year"]').value || 0),
      })).filter((g) => g.name && g.target_cents > 0 && g.target_year > 0);
      const out = document.getElementById("lifetime-result");
      try {
        const res = await api("/api/lifetime/projection", {
          method: "POST",
          body: JSON.stringify({
            current_age: Number(f.current_age.value),
            retirement_age: Number(f.retirement_age.value),
            monthly_income_cents: parseBRL(f.monthly_income.value) ?? 0,
            monthly_expense_cents: parseBRL(f.monthly_expense.value) ?? 0,
            current_wealth_cents: f.current_wealth.value.trim()
              ? (parseBRL(f.current_wealth.value) ?? 0) : null,
            inflation_pct: (f.inflation_pct.value || "0").replace(",", "."),
            real_return_pct: (f.real_return_pct.value || "0").replace(",", "."),
            income_growth_pct: (f.income_growth_pct.value || "0").replace(",", "."),
            goals,
          }),
        });
        const goalLines = (res.goals || []).map((g) =>
          `<li>${esc(g.name)} (${fmtMinor(g.target_cents)} em ${g.target_year}): ${
            g.reached ? `<b class="pos">atingível em ${g.year_reached} (aos ${g.age_reached} anos)</b>` : '<b class="neg">não atingível no horizonte</b>'}</li>`).join("");
        const rows = (res.rows || []).map((r) => `
          <tr><td>${r.age}</td><td>${r.year}</td>
            <td class="num">${fmtMinor(r.wealth_real_cents)}</td>
            <td class="num">${fmtMinor(r.wealth_nominal_cents)}</td>
            <td class="num ${r.surplus_real_cents < 0 ? "neg" : "pos"}">${fmtMinor(r.surplus_real_cents)}</td></tr>`).join("");
        out.innerHTML = `
          <p>Patrimônio real aos ${res.retirement_age} anos:
            <b>${fmtMinor(res.wealth_at_retirement_real_cents)}</b>
            ${res.retirement_coverage_years !== null && res.retirement_coverage_years !== undefined
              ? `· cobre <b>${String(res.retirement_coverage_years).replace(".", ",")} ano(s)</b> de gastos`
              : ""}</p>
          ${goalLines ? `<ul>${goalLines}</ul>` : ""}
          <div class="table-wrap"><table class="grid">
            <thead><tr><th>Idade</th><th>Ano</th><th class="num">Patrimônio (hoje)</th>
              <th class="num">Patrimônio (nominal)</th><th class="num">Superávit/ano</th></tr></thead>
            <tbody>${rows}</tbody></table></div>`;
      } catch (err) { toast(err.message, true); }
    });
  }

  // Carnê-Leão mensal estimado
  document.getElementById("carna-form")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    const out = document.getElementById("carna-result");
    try {
      const res = await api("/api/tax/carna-leao/simulate", {
        method: "POST",
        body: JSON.stringify({
          year: Number(f.year.value || 0),
          monthly_income_cents: parseBRL(f.income.value) ?? 0,
          deductions_cents: parseBRL(f.deductions.value) ?? 0,
        }),
      });
      out.innerHTML = `<p>Imposto estimado: <b>${fmtMinor(res.tax_cents)}</b>
        (alíquota ${String(res.rate_pct).replace(".", ",")}%${
          res.estimated ? `, tabela de ${res.table_year} — estimativa para este ano` : ""
        }).</p>`;
    } catch (err) { toast(err.message, true); }
  });

  wireCategorySelect(document.querySelector('#report-budget-form [name="category_id"]'));
  document.getElementById("report-budget-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    const payload = {
      year,
      month: Number(f.month.value),
      category_id: Number(f.category_id.value),
    };
    if (f.planned.value.trim()) {
      const planned = parseBRL(f.planned.value);
      if (planned === null || planned < 0) { toast("Valor mensal inválido", true); return; }
      payload.planned = planned;
    }
    if (f.annual_planned.value.trim()) {
      const annualPlanned = parseBRL(f.annual_planned.value);
      if (annualPlanned === null || annualPlanned < 0) { toast("Valor anual inválido", true); return; }
      payload.annual_planned = annualPlanned;
    }
    if (payload.planned === undefined && payload.annual_planned === undefined) {
      toast("Informe o valor mensal e/ou anual.", true);
      return;
    }
    try {
      await api("/api/budgets", { method: "PUT", body: JSON.stringify(payload) });
      toast("Orçamento salvo!");
      navigate();
    } catch (err) { toast(err.message, true); }
  });

  document.getElementById("alert-rule-form")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    const type = f.type.value;
    const payload = { type, scope_type: "global", scope_id: null, active: true };
    if (type === "percent_budget") {
      if (!f.category_id.value) { toast("Escolha a categoria da regra.", true); return; }
      payload.scope_type = "category";
      payload.scope_id = Number(f.category_id.value);
      payload.threshold_pct = Number(f.threshold_pct.value || 80);
    } else if (type === "min_balance") {
      if (!f.account_id.value) { toast("Escolha a conta da regra.", true); return; }
      payload.scope_type = "account";
      payload.scope_id = Number(f.account_id.value);
      payload.min_balance_cents = moneyOrZero(f.min_balance.value);
    }
    try {
      await api("/api/alerts", { method: "POST", body: JSON.stringify(payload) });
      toast("Regra de alerta criada!");
      navigate();
    } catch (err) { toast(err.message, true); }
  });
  app.querySelectorAll("tr[data-rule-id]").forEach((tr) => {
    tr.querySelector('[data-action="delete-rule"]')?.addEventListener("click", async () => {
      if (!confirmAction("Excluir esta regra de alerta?")) return;
      try {
        await api(`/api/alerts/${tr.dataset.ruleId}`, { method: "DELETE" });
        navigate();
      } catch (err) { toast(err.message, true); }
    });
  });

  if (params.get("secao") === "orcamento") {
    const target = document.getElementById("relatorio-orcamento");
    if (target) target.scrollIntoView({ behavior: "smooth", block: "start" });
  }

  drawPie(document.getElementById("pie"), spending);
  drawBars(document.getElementById("bars"), spending);
}

// ---------- vista: CAR/CAP ----------

const RECURRENCE_KIND_LABELS = {
  consortium: "Consórcio",
  financing: "Financiamento",
  subscription: "Assinatura",
  rent: "Aluguel",
  other: "Recorrente",
};

const RECURRENCE_INTERVAL_LABELS = {
  weekly: "semana",
  biweekly: "quinzena",
  monthly: "mês",
  bimonthly: "bimestre",
  quarterly: "trimestre",
  semiannual: "semestre",
  annual: "ano",
};

const TITLE_STATUS_LABELS = {
  open: "Em aberto",
  paid: "Pago",
  partial: "Parcial",
  cancelled: "Cancelado",
};

function recurrenceLabel(title) {
  if (!title.recurrence_id) return "—";
  const kind = RECURRENCE_KIND_LABELS[title.recurrence_kind] || "Recorrente";
  return `${kind} · ${title.installment_no}/${title.installment_total}`;
}

function recurrenceTitle(title) {
  if (!title.recurrence_id) return "";
  const kind = RECURRENCE_KIND_LABELS[title.recurrence_kind] || "Recorrente";
  const interval = RECURRENCE_INTERVAL_LABELS[title.recurrence_interval] || "";
  return interval ? `${kind} · a cada ${interval}` : kind;
}

// ---------- vista: importar ----------

async function viewImport() {
  app.innerHTML = `
    ${movimentacaoTabs("importar")}
    <h2>Importar extrato (QIF / OFX / texto colado)</h2>
    <p class="placeholder">Categorias e centros de custo são vinculados automaticamente pelo histórico da descrição; ajuste no Extrato se necessário.</p>
    <form id="import-form" class="form-row form-flex import-form-layout">
      <label>Conta <select name="account_id" required>${selectOptions(cache.accounts)}</select></label>
      <label>Arquivo <input type="file" name="file" accept=".qif,.ofx,.qfx,.txt,.csv"></label>
      <button type="submit">Pré-visualizar</button>
    </form>
    <div class="import-paste-box">
      <label for="import-paste">Ou cole o extrato aqui</label>
      <div class="import-paste-actions">
        <button type="button" class="btn-link" id="paste-clipboard-btn">Colar do clipboard</button>
        <button type="button" class="btn-link" id="clear-import-paste-btn">Limpar</button>
      </div>
      <textarea id="import-paste" rows="12" data-spellcheck="false" placeholder="Cole a movimentação do banco aqui, por exemplo:\n22/10/2026 Pix enviado-R$ 49,42 R$ 800,62 Caixa Economica Feder"></textarea>
    </div>
    <div id="preview"></div>`;

  const importPasteField = document.getElementById("import-paste");
  document.getElementById("clear-import-paste-btn").addEventListener("click", () => {
    importPasteField.value = "";
    const fileInput = document.querySelector('#import-form input[name="file"]');
    if (fileInput) fileInput.value = "";
    importPasteField.focus();
  });

  document.getElementById("paste-clipboard-btn").addEventListener("click", async () => {
    try {
      const text = await navigator.clipboard.readText();
      if (!text.trim()) {
        toast("Clipboard vazio.", true);
        return;
      }
      importPasteField.value = text;
      importPasteField.focus();
      toast("Texto colado do clipboard.");
    } catch (err) {
      toast("Não foi possível ler o clipboard neste ambiente.", true);
    }
  });

  document.getElementById("import-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const form = ev.target;
    const file = form.file.files[0];
    const pasted = importPasteField.value.trim();
    if (!file && !pasted) {
      toast("Selecione um arquivo ou cole o texto do extrato.", true);
      return;
    }

    let content = pasted.toUpperCase();
    let filename = "extrato-colado.txt";

    try {
      // Texto colado tem prioridade: evita que um arquivo selecionado
      // anteriormente "sequestre" a pré-visualização ao colar um extrato.
      if (file && !pasted) {
        // Leitura compatível com webviews antigos (EdgeHTML/IE), que podem
        // não implementar File.prototype.text(); FileReader é amplamente suportado.
        const fileText = await new Promise((resolve, reject) => {
          const reader = new FileReader();
          reader.onload = () => resolve(String(reader.result == null ? "" : reader.result));
          reader.onerror = () => reject(reader.error || new Error("Falha ao ler o arquivo"));
          reader.readAsText(file);
        });
        content = fileText.toUpperCase();
        filename = file.name;
      }
      const preview = await api("/api/import/preview", {
        method: "POST",
        body: JSON.stringify({ content, filename, account_id: Number(form.account_id.value) || null }),
      });
      renderImportPreview(preview.transactions, Number(form.account_id.value), preview.skipped || 0);
    } catch (err) { toast(err.message, true); }
  });
}

function renderImportPreview(transactions, accountId, skipped = 0) {
  const container = document.getElementById("preview");
  if (!transactions.length) {
    container.innerHTML = "<p class=\"muted\">Nenhuma transação válida foi encontrada para importar.</p>";
    return;
  }
  const total = transactions.reduce((sum, t) => sum + Math.abs(t.amount), 0);
  const accountName = cache.accounts.find((acc) => Number(acc.id) === Number(accountId))?.name || "Conta";
  const rows = transactions.map((t) => `
    <tr>
      <td>${fmtDate(t.date)}</td>
      <td>${esc(t.description)}</td>
      <td class="num ${t.amount < 0 ? "neg" : "pos"}">${fmtMinor(t.amount)}</td>
    </tr>`).join("");

  container.innerHTML = `
    <div class="preview-summary">
      <h3>${transactions.length} lançamento(s) encontrado(s)</h3>
      <div class="preview-meta">
        <span>Total movimentado: <strong>${fmtMinor(total)}</strong></span>
        <span>Conta destino: <strong>${esc(accountName)}</strong></span>
      </div>
      <p class="muted">Revise os itens abaixo antes de confirmar a importação. Descrições já conhecidas recebem categoria e centro de custo automaticamente; ajuste no Extrato se necessário.</p>
      ${skipped ? `<p class="muted">${skipped} lançamento(s) já existente(s) foram ignorados.</p>` : ""}
    </div>
    <table class="grid">
      <thead><tr><th>Data</th><th>Descrição</th><th class="num">Valor</th></tr></thead>
      <tbody>${rows}</tbody>
    </table>
    <p><button id="import-confirm">Confirmar importação</button></p>`;

  const confirmBtn = document.getElementById("import-confirm");
  confirmBtn.addEventListener("click", async () => {
    const summary = `Confirmar importação de ${transactions.length} transação(ões) no valor total de ${fmtMinor(total)} na conta ${accountName}?\n\nDescrições já conhecidas serão categorizadas automaticamente. Essa ação não pode ser revertida pela interface.`;
    if (!window.confirm(summary)) {
      return;
    }
    if (confirmBtn.disabled) return;
    confirmBtn.disabled = true;
    confirmBtn.textContent = "Importando...";
    try {
      const result = await api("/api/import/commit", {
        method: "POST",
        body: JSON.stringify({ account_id: accountId, transactions }),
      });
      toast(`Importados: ${result.imported}, ignorados (duplicados): ${result.skipped}`);
      await refreshCache();
      location.hash = "#/extrato";
    } catch (err) {
      toast(err.message, true);
    } finally {
      confirmBtn.disabled = false;
      confirmBtn.textContent = "Confirmar importação";
    }
  });
}

// ---------- vista: investimentos (B3) ----------

const INVESTMENT_CLASS_LABELS = {
  stock: "Ação", fii: "FII", etf: "ETF", bdr: "BDR",
  treasury: "Tesouro Direto", cdb: "CDB", lci: "LCI", lca: "LCA",
};
const INVESTMENT_EVENT_LABELS = {
  buy: "Compra", sell: "Venda", dividend: "Dividendo", jcp: "JCP", split: "Desdobramento",
};

async function viewInvestments() {
  const [summary, assets] = await Promise.all([
    api("/api/investments/summary").catch(() => null),
    api("/api/investments/assets").catch(() => []),
  ]);
  const totals = summary?.totals || {};
  const fmtOrDash = (v) => (v === null || v === undefined ? "—" : fmtMinor(v));
  const assetRows = (summary?.assets || []).map((a) => `
    <tr data-asset-id="${a.asset_id}">
      <td><button class="btn-link" data-action="select-asset">${esc(a.ticker)}</button></td>
      <td>${esc(INVESTMENT_CLASS_LABELS[a.asset_class] || a.asset_class)}</td>
      <td class="num">${esc(a.qty)}</td>
      <td class="num">${esc(a.avg_cost_cents)} (centavos/un.)</td>
      <td class="num">${fmtOrDash(a.current_price_cents)}</td>
      <td class="num">${fmtOrDash(a.market_value_cents)}${a.accrual_unavailable ? ' <span class="muted">(sem accrual)</span>' : ""}</td>
      <td class="num ${(a.unrealized_gain_cents ?? 0) < 0 ? "neg" : "pos"}">${fmtOrDash(a.unrealized_gain_cents)}</td>
      <td class="num">${fmtMinor(a.realized_gain_cents || 0)}</td>
      <td class="num">${fmtMinor(a.income_cents || 0)}</td>
    </tr>`).join("");
  const allocationRows = Object.entries(summary?.allocation_by_class || {}).map(([klass, b]) => `
    <tr><td>${esc(INVESTMENT_CLASS_LABELS[klass] || klass)}</td>
      <td class="num">${fmtMinor(b.market_value_cents)}</td>
      <td class="num">${String(b.pct).replace(".", ",")}%</td></tr>`).join("");

  app.innerHTML = `
    <h2>Investimentos</h2>
    <div class="cards">
      <div class="card"><span class="card-label">Valor de mercado</span>
        <span class="card-value">${fmtMinor(totals.market_value_cents || 0)}</span>
        <span class="card-hint">ativos com cotação/accrual apurado</span></div>
      <div class="card"><span class="card-label">Custo das posições</span>
        <span class="card-value">${fmtMinor(totals.cost_basis_cents || 0)}</span></div>
      <div class="card"><span class="card-label">Ganho não realizado</span>
        <span class="card-value ${(totals.unrealized_gain_cents || 0) < 0 ? "neg" : "pos"}">${fmtMinor(totals.unrealized_gain_cents || 0)}</span></div>
      <div class="card"><span class="card-label">Realizado + dividendos/JCP</span>
        <span class="card-value pos">${fmtMinor((totals.realized_gain_cents || 0) + (totals.income_cents || 0))}</span>
        <span class="card-hint">realizado ${fmtMinor(totals.realized_gain_cents || 0)} · renda ${fmtMinor(totals.income_cents || 0)}</span></div>
    </div>

    <h3>Ativos</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Ticker</th><th>Classe</th><th class="num">Qtd.</th>
          <th class="num">Preço médio</th><th class="num">Cotação</th>
          <th class="num">Valor de mercado</th><th class="num">Não realizado</th>
          <th class="num">Realizado</th><th class="num">Renda</th></tr></thead>
        <tbody>${assetRows || '<tr><td colspan="9" class="placeholder">Nenhum ativo. Cadastre o primeiro abaixo.</td></tr>'}</tbody>
      </table>
    </div>

    <h3>Alocação por classe</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Classe</th><th class="num">Valor de mercado</th><th class="num">%</th></tr></thead>
        <tbody>${allocationRows || '<tr><td colspan="3" class="placeholder">Sem valores apurados.</td></tr>'}</tbody>
      </table>
    </div>

    <h3>Novo ativo</h3>
    <form id="asset-form" class="form-row form-flex">
      <label>Ticker <input name="ticker" required maxlength="24"></label>
      <label>Nome <input name="name" maxlength="160"></label>
      <label>Classe
        <select name="asset_class">
          ${Object.entries(INVESTMENT_CLASS_LABELS).map(([v, l]) => `<option value="${v}">${l}</option>`).join("")}
        </select>
      </label>
      <label>Indexador (renda fixa)
        <select name="indexator">
          <option value="prefixado">Prefixado (% a.a.)</option>
          <option value="cdi">CDI (% do CDI)</option>
          <option value="ipca">IPCA+ (% a.a.)</option>
        </select>
      </label>
      <label>Taxa contratada <input name="contracted_rate" value="0" class="num"></label>
      <label>Cotação atual <input name="current_price_cents" class="num" placeholder="0,00"></label>
      <button type="submit">Cadastrar ativo</button>
    </form>

    <h3>Eventos do ativo <span id="events-asset-label" class="muted"></span></h3>
    <form id="event-form" class="form-row form-flex">
      <label>Ativo <select name="asset_id" required>
        <option value="">— escolher —</option>
        ${(assets || []).map((a) => `<option value="${a.id}">${esc(a.ticker)}</option>`).join("")}
      </select></label>
      <label>Tipo
        <select name="type">
          ${Object.entries(INVESTMENT_EVENT_LABELS).map(([v, l]) => `<option value="${v}">${l}</option>`).join("")}
        </select>
      </label>
      <label>Data <input type="date" name="date" value="${todayISO()}" required></label>
      <label>Quantidade/fator <input name="qty" value="1" class="num"></label>
      <label>Preço unitário <input name="unit_price" value="0,00" class="num"></label>
      <label>Valor recebido (dividendo/JCP) <input name="amount" value="0,00" class="num"></label>
      <label>ID externo <input name="external_id" maxlength="120"></label>
      <button type="submit">Lançar evento</button>
    </form>
    <div id="asset-events"></div>

    <h3>Importar posição/eventos (CSV ou XLSX da B3)</h3>
    <form id="investment-import-form" class="form-row form-flex">
      <label>Arquivo <input type="file" name="file" accept=".csv,.xlsx"></label>
      <button type="submit">Importar (idempotente)</button>
    </form>
    <p id="investment-import-result" class="muted"></p>`;

  const eventsBox = document.getElementById("asset-events");
  const eventsLabel = document.getElementById("events-asset-label");
  const renderEvents = async (assetId) => {
    if (!assetId) {
      if (eventsLabel) eventsLabel.textContent = "";
      if (eventsBox) eventsBox.innerHTML = '<span class="muted">Selecione um ativo na tabela.</span>';
      return;
    }
    const asset = (assets || []).find((a) => a.id === Number(assetId));
    if (eventsLabel) eventsLabel.textContent = asset ? `— ${asset.ticker}` : "";
    const events = await api(`/api/investments/assets/${assetId}/events`).catch(() => []);
    const rows = (events || []).map((e) => `
      <tr data-event-id="${e.id}">
        <td>${fmtDate(e.date)}</td><td>${esc(INVESTMENT_EVENT_LABELS[e.type] || e.type)}</td>
        <td class="num">${esc(e.qty)}</td><td class="num">${fmtMinor(e.unit_price_cents || 0)}</td>
        <td class="num">${fmtMinor(e.amount_cents || 0)}</td>
        <td class="cell-actions"><button class="btn-link danger" data-action="delete-event">Excluir</button></td>
      </tr>`).join("");
    eventsBox.innerHTML = rows ? `
      <div class="table-wrap"><table class="grid">
        <thead><tr><th>Data</th><th>Tipo</th><th class="num">Qtd.</th><th class="num">Preço</th><th class="num">Valor</th><th></th></tr></thead>
        <tbody>${rows}</tbody></table></div>` : '<span class="muted">Sem eventos para este ativo.</span>';
    eventsBox.querySelectorAll("tr[data-event-id]").forEach((tr) => {
      tr.querySelector('[data-action="delete-event"]').addEventListener("click", async () => {
        if (!confirmAction("Excluir este evento? Os ganhos serão recalculados.")) return;
        try {
          await api(`/api/investments/events/${tr.dataset.eventId}`, { method: "DELETE" });
          navigate();
        } catch (err) { toast(err.message, true); }
      });
    });
  };
  app.querySelectorAll('form select[name="asset_id"]').forEach((sel) => {
    sel.addEventListener("change", () => renderEvents(sel.value));
  });
  app.querySelectorAll("[data-action='select-asset']").forEach((btn) => {
    btn.addEventListener("click", () => {
      const assetId = btn.closest("tr")?.dataset.assetId;
      const sel = document.querySelector('#event-form [name="asset_id"]');
      if (sel) sel.value = assetId;
      renderEvents(assetId);
    });
  });
  renderEvents(document.querySelector('#event-form [name="asset_id"]')?.value || "");

  document.getElementById("asset-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    try {
      await api("/api/investments/assets", {
        method: "POST",
        body: JSON.stringify({
          ticker: f.ticker.value,
          name: f.name.value,
          asset_class: f.asset_class.value,
          indexator: f.indexator.value,
          contracted_rate: (f.contracted_rate.value || "0").replace(",", "."),
          current_price_cents: f.current_price_cents.value.trim()
            ? (parseBRL(f.current_price_cents.value) ?? 0) : null,
        }),
      });
      toast("Ativo cadastrado!");
      navigate();
    } catch (err) { toast(err.message, true); }
  });

  document.getElementById("event-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    try {
      const res = await api("/api/investments/events", {
        method: "POST",
        body: JSON.stringify({
          asset_id: Number(f.asset_id.value),
          date: f.date.value,
          type: f.type.value,
          qty: f.qty.value || "0",
          unit_price_cents: moneyOrZero(f.unit_price.value),
          amount_cents: moneyOrZero(f.amount.value),
          external_id: f.external_id.value.trim(),
        }),
      });
      toast(res && res.id ? "Evento lançado!" : "Evento já existia (duplicado ignorado).");
      navigate();
    } catch (err) { toast(err.message, true); }
  });

  document.getElementById("investment-import-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const file = ev.target.file.files[0];
    const result = document.getElementById("investment-import-result");
    if (!file) { toast("Escolha um arquivo CSV ou XLSX.", true); return; }
    try {
      let content;
      if (file.name.toLowerCase().endsWith(".xlsx")) {
        const dataUrl = await new Promise((resolve, reject) => {
          const reader = new FileReader();
          reader.onload = () => resolve(String(reader.result || ""));
          reader.onerror = () => reject(new Error("Falha ao ler o arquivo"));
          reader.readAsDataURL(file);
        });
        content = dataUrl.split(",")[1] || "";
      } else {
        content = await new Promise((resolve, reject) => {
          const reader = new FileReader();
          reader.onload = () => resolve(String(reader.result || ""));
          reader.onerror = () => reject(new Error("Falha ao ler o arquivo"));
          reader.readAsText(file);
        });
      }
      const res = await api("/api/investments/import", {
        method: "POST",
        body: JSON.stringify({ content, filename: file.name }),
      });
      if (result) {
        result.textContent =
          `Importados: ${res.imported}; duplicados ignorados: ${res.skipped_duplicates}; ` +
          `inválidos: ${res.skipped_invalid.length}` +
          (res.created_assets?.length ? `; ativos criados: ${res.created_assets.join(", ")}` : "");
      }
      toast("Importação concluída!");
      setTimeout(() => navigate(), 600);
    } catch (err) { toast(err.message, true); }
  });
}

// ---------- vista: business (hub + contatos/catálogo/faturas) ----------

const BUSINESS_TABS = [
  { key: "faturas", href: "#/faturas", label: "Faturas", hint: "emitir e cobrar" },
  { key: "contatos", href: "#/contatos", label: "Contatos", hint: "clientes e fornecedores" },
  { key: "catalogo", href: "#/catalogo", label: "Catálogo", hint: "produtos e serviços" },
  { key: "hub", href: "#/business", label: "Horas", hint: "apontamentos" },
];

function businessTabs(active) {
  const items = BUSINESS_TABS.map((step) => {
    const isActive = step.key === active;
    return `
      <a class="flow-tab ${isActive ? "active" : ""}" href="${step.href}"
         ${isActive ? 'aria-current="page"' : ""}>
        <span class="flow-tab-text">${step.label}<small>${step.hint}</small></span>
      </a>`;
  }).join("");
  return `
    <nav class="flow-tabs" aria-label="Business">
      <span class="flow-title">Business</span>
      ${items}
    </nav>`;
}

function ensureBusinessView() {
  const profile = currentProfile();
  if (profile && profile.kind === "business") return true;
  app.innerHTML = `
    <h2>Business</h2>
    <p class="placeholder">O perfil atual não é empresarial. Crie ou selecione um
      perfil empresarial em <a href="#/config">Config</a> para usar os recursos do negócio.</p>`;
  return false;
}

const moneyOrZero = (value) => parseBRL(value) ?? 0;
const qtyNumber = (value) => {
  const n = parseFloat(String(value ?? "").replace(/\./g, "").replace(",", "."));
  return Number.isFinite(n) ? n : 0;
};
const INVOICE_STATUS_LABELS = {
  draft: "Rascunho", open: "Em aberto", partial: "Parcial",
  paid: "Paga", cancelled: "Cancelada",
};

async function viewBusiness() {
  if (!ensureBusinessView()) return;
  const [catalog, entries, invoices] = await Promise.all([
    api("/api/catalog").catch(() => []),
    api("/api/time-entries?unbilled=1").catch(() => []),
    api("/api/invoices").catch(() => []),
  ]);
  const favs = await api("/api/favorecidos").catch(() => []);
  const favName = (id) => (favs || []).find((f) => f.id === id)?.name || "—";
  const lowStock = (catalog || []).filter((i) => i.low_stock);
  const overdueInvoices = (invoices || []).filter(
    (i) => (i.status === "open" || i.status === "partial") && i.due_date < todayISO()
  );
  const lowRows = lowStock.map((i) => `
    <tr><td>${esc(i.name)}</td>
      <td class="num">${esc(i.stock_qty)} ${esc(i.unit)}</td>
      <td class="num">${esc(i.min_stock)}</td></tr>`).join("");
  const entryRows = (entries || []).map((e) => `
    <tr data-entry-id="${e.id}">
      <td>${fmtDate(e.work_date)}</td>
      <td>${esc(e.description)}</td>
      <td>${esc(favName(e.favorecido_id))}</td>
      <td class="num">${esc(e.hours)}h</td>
      <td class="num">${fmtMinor(e.amount)}</td>
      <td class="cell-actions">
        <button class="btn-link danger" data-action="delete-entry">Excluir</button>
      </td>
    </tr>`).join("");
  const unbilledTotal = (entries || []).reduce((s, e) => s + (e.amount || 0), 0);

  app.innerHTML = `
    ${businessTabs("hub")}
    <h2>Business</h2>
    <div class="cards">
      <div class="card"><span class="card-label">Faturas em aberto vencidas</span>
        <span class="card-value ${overdueInvoices.length ? "neg" : ""}">${overdueInvoices.length}</span>
        <span class="card-hint"><a class="btn-link" href="#/faturas">Ver faturas</a></span></div>
      <div class="card"><span class="card-label">Horas não faturadas</span>
        <span class="card-value">${fmtMinor(unbilledTotal)}</span>
        <span class="card-hint">${(entries || []).length} apontamento(s) aguardando cobrança</span></div>
      <div class="card"><span class="card-label">Itens em estoque baixo</span>
        <span class="card-value ${lowStock.length ? "neg" : ""}">${lowStock.length}</span>
        <span class="card-hint"><a class="btn-link" href="#/catalogo">Ver catálogo</a></span></div>
    </div>

    <h3>Apontar horas</h3>
    <form id="time-entry-form" class="form-row form-flex">
      <label>Cliente <select name="favorecido_id">
        <option value="">— nenhum —</option>
        ${selectOptions(favs)}
      </select></label>
      <label>Projeto/descrição <input name="description" required maxlength="240"></label>
      <label>Data <input type="date" name="work_date" value="${todayISO()}" required></label>
      <label>Horas <input name="hours" value="1" class="num" required></label>
      <label>Valor/hora <input name="hourly_rate" value="0,00" class="num"></label>
      <button type="submit">Apontar</button>
    </form>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Data</th><th>Projeto</th><th>Cliente</th><th class="num">Horas</th>
          <th class="num">Valor</th><th></th></tr></thead>
        <tbody>${entryRows || '<tr><td colspan="6" class="placeholder">Nenhuma hora não faturada.</td></tr>'}</tbody>
      </table>
    </div>

    <h3>Estoque baixo</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Item</th><th class="num">Estoque</th><th class="num">Mínimo</th></tr></thead>
        <tbody>${lowRows || '<tr><td colspan="3" class="placeholder">Nenhum item abaixo do mínimo.</td></tr>'}</tbody>
      </table>
    </div>

    <h3>Capturar boleto (linha digitável)</h3>
    <form id="boleto-form" class="form-row form-flex">
      <label>Linha digitável <input name="line" required maxlength="60" size="47"></label>
      <label>Descrição <input name="description" maxlength="240" placeholder="(do boleto)"></label>
      <label>Conta <select name="account_id">
        <option value="">— sem conta —</option>
        ${selectOptions(cache.accounts)}
      </select></label>
      <button type="submit">Capturar boleto</button>
    </form>
    <p id="boleto-result" class="muted"></p>`;

  document.getElementById("time-entry-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    try {
      await api("/api/time-entries", {
        method: "POST",
        body: JSON.stringify({
          favorecido_id: f.favorecido_id.value ? Number(f.favorecido_id.value) : null,
          description: f.description.value,
          work_date: f.work_date.value,
          hours: f.hours.value,
          hourly_rate: moneyOrZero(f.hourly_rate.value),
        }),
      });
      toast("Hora apontada!");
      navigate();
    } catch (err) { toast(err.message, true); }
  });
  document.getElementById("boleto-form")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    try {
      const res = await api("/api/titles/boleto", {
        method: "POST",
        body: JSON.stringify({
          line: f.line.value,
          description: f.description.value,
          account_id: f.account_id.value ? Number(f.account_id.value) : null,
        }),
      });
      const result = document.getElementById("boleto-result");
      if (result) {
        result.textContent =
          `Boleto capturado: ${fmtMinor(res.amount)} com vencimento em ${fmtDate(res.due_date)} — título criado no Extrato.`;
      }
      toast("Boleto capturado como título a pagar!");
    } catch (err) { toast(err.message, true); }
  });

  app.querySelectorAll("tr[data-entry-id]").forEach((tr) => {
    tr.querySelector('[data-action="delete-entry"]').addEventListener("click", async () => {
      if (!confirmAction("Excluir este apontamento de horas?")) return;
      try {
        await api(`/api/time-entries/${tr.dataset.entryId}`, { method: "DELETE" });
        navigate();
      } catch (err) { toast(err.message, true); }
    });
  });
}

async function viewContacts() {
  if (!ensureBusinessView()) return;
  const favs = await api("/api/favorecidos").catch(() => []);
  const kindLabels = { customer: "Cliente", supplier: "Fornecedor", both: "Cliente/fornecedor" };
  const rows = (favs || []).map((f) => `
    <tr data-id="${f.id}">
      <td>${esc(f.name)}</td>
      <td>${kindLabels[f.kind] || esc(f.kind)}</td>
      <td>${esc(f.document || "—")}</td>
      <td>${esc(f.phone || "—")}${f.email ? `<br><span class="muted">${esc(f.email)}</span>` : ""}</td>
      <td class="num">${f.payment_terms_days ? `${f.payment_terms_days} dia(s)` : "—"}</td>
      <td class="num">${f.credit_limit ? fmtMinor(f.credit_limit) : "—"}</td>
      <td class="cell-actions">
        <button class="btn-link" data-action="statement">Demonstrativo</button>
        <button class="btn-link" data-action="edit">Editar</button>
        <button class="btn-link danger" data-action="delete">Excluir</button>
      </td>
    </tr>`).join("");

  app.innerHTML = `
    ${businessTabs("contatos")}
    <h2>Contatos</h2>
    <p class="section-caption">Clientes e fornecedores do negócio. O demonstrativo
      mostra títulos e faturas em aberto; o prazo vira sugestão de vencimento em faturas novas.</p>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Nome</th><th>Tipo</th><th>Documento</th><th>Contato</th>
          <th class="num">Prazo</th><th class="num">Limite de crédito</th><th></th></tr></thead>
        <tbody>${rows || '<tr><td colspan="7" class="placeholder">Nenhum contato. Cadastre o primeiro abaixo.</td></tr>'}</tbody>
      </table>
    </div>
    <h3 id="fav-form-title">Novo contato</h3>
    <form id="fav-form" class="form-row form-flex">
      <label>Nome <input name="name" required maxlength="160"></label>
      <label>Tipo
        <select name="kind">
          <option value="customer">Cliente</option>
          <option value="supplier">Fornecedor</option>
          <option value="both">Cliente/fornecedor</option>
        </select>
      </label>
      <label>Documento <input name="document" maxlength="20"></label>
      <label>Telefone <input name="phone" maxlength="40"></label>
      <label>E-mail <input name="email" type="email" maxlength="160"></label>
      <label>Prazo (dias) <input name="payment_terms_days" type="number" min="0" value="0" class="num"></label>
      <label>Limite de crédito <input name="credit_limit" value="0,00" class="num"></label>
      <label>Observações <input name="notes" maxlength="240"></label>
      <button type="submit">Salvar contato</button>
      <button type="button" class="btn-link" id="fav-cancel-edit" hidden>Cancelar edição</button>
    </form>`;

  let editingFavId = null;
  const form = document.getElementById("fav-form");
  const formTitle = document.getElementById("fav-form-title");
  const cancelEditBtn = document.getElementById("fav-cancel-edit");
  form.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const payload = {
      name: form.name.value,
      kind: form.kind.value,
      document: form.document.value,
      phone: form.phone.value,
      email: form.email.value,
      notes: form.notes.value,
      payment_terms_days: Number(form.payment_terms_days.value || 0),
      credit_limit: moneyOrZero(form.credit_limit.value),
    };
    try {
      if (editingFavId !== null) {
        await api(`/api/favorecidos/${editingFavId}`, { method: "PUT", body: JSON.stringify(payload) });
        toast("Contato atualizado!");
      } else {
        await api("/api/favorecidos", { method: "POST", body: JSON.stringify(payload) });
        toast("Contato criado!");
      }
      navigate();
    } catch (err) { toast(err.message, true); }
  });
  cancelEditBtn.addEventListener("click", () => navigate());
  app.querySelectorAll("tr[data-id]").forEach((tr) => {
    const fav = (favs || []).find((f) => f.id === Number(tr.dataset.id));
    if (!fav) return;
    tr.querySelector('[data-action="statement"]').addEventListener("click", () => {
      openReport(`/reports/customer-statement?favorecido_id=${fav.id}`);
    });
    tr.querySelector('[data-action="edit"]').addEventListener("click", () => {
      editingFavId = fav.id;
      form.name.value = fav.name || "";
      form.kind.value = fav.kind || "customer";
      form.document.value = fav.document || "";
      form.phone.value = fav.phone || "";
      form.email.value = fav.email || "";
      form.notes.value = fav.notes || "";
      form.payment_terms_days.value = fav.payment_terms_days || 0;
      form.credit_limit.value = fmtMinor(fav.credit_limit || 0);
      formTitle.textContent = "Editar contato";
      cancelEditBtn.hidden = false;
      form.name.focus();
    });
    tr.querySelector('[data-action="delete"]').addEventListener("click", async () => {
      if (!confirmAction(`Excluir ${fav.name}?`)) return;
      try {
        await api(`/api/favorecidos/${fav.id}`, { method: "DELETE" });
        toast("Contato excluído.");
        navigate();
      } catch (err) { toast(err.message, true); }
    });
  });
}

async function viewCatalog() {
  if (!ensureBusinessView()) return;
  const items = await api("/api/catalog").catch(() => []);
  const rows = (items || []).map((i) => `
    <tr data-id="${i.id}"${i.low_stock ? ' class="low-stock-row"' : ""}>
      <td>${esc(i.name)}</td>
      <td>${i.kind === "service" ? "Serviço" : "Produto"}</td>
      <td class="num">${fmtMinor(i.unit_price)}</td>
      <td class="num">${i.kind === "product" ? `${esc(i.stock_qty)} ${esc(i.unit)}` : "—"}</td>
      <td class="num">${i.kind === "product" ? esc(i.min_stock) : "—"}</td>
      <td>${esc(i.tax_code || "—")}</td>
      <td class="cell-actions">
        <button class="btn-link" data-action="edit">Editar</button>
        <button class="btn-link danger" data-action="delete">Excluir</button>
      </td>
    </tr>`).join("");

  app.innerHTML = `
    ${businessTabs("catalogo")}
    <h2>Catálogo</h2>
    <p class="section-caption">Produtos e serviços para montar faturas. O estoque
      baixa automaticamente ao emitir uma fatura com produto.</p>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Nome</th><th>Tipo</th><th class="num">Preço</th>
          <th class="num">Estoque</th><th class="num">Mínimo</th><th>Imposto</th><th></th></tr></thead>
        <tbody>${rows || '<tr><td colspan="7" class="placeholder">Nenhum item. Cadastre o primeiro abaixo.</td></tr>'}</tbody>
      </table>
    </div>
    <h3 id="catalog-form-title">Novo item</h3>
    <form id="catalog-form" class="form-row form-flex">
      <label>Nome <input name="name" required maxlength="160"></label>
      <label>Tipo
        <select name="kind">
          <option value="product">Produto</option>
          <option value="service">Serviço</option>
        </select>
      </label>
      <label>Preço <input name="unit_price" value="0,00" class="num"></label>
      <label>Unidade <input name="unit" value="UN" maxlength="20"></label>
      <label>Estoque <input name="stock_qty" value="0" class="num"></label>
      <label>Estoque mínimo <input name="min_stock" value="0" class="num"></label>
      <label>Incidência de imposto <input name="tax_code" maxlength="60" placeholder="ex.: CST 010"></label>
      <label>Descrição <input name="description" maxlength="240"></label>
      <button type="submit">Salvar item</button>
      <button type="button" class="btn-link" id="catalog-cancel-edit" hidden>Cancelar edição</button>
    </form>`;

  let editingId = null;
  const form = document.getElementById("catalog-form");
  const formTitle = document.getElementById("catalog-form-title");
  const cancelEditBtn = document.getElementById("catalog-cancel-edit");
  form.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const payload = {
      name: form.name.value,
      kind: form.kind.value,
      unit_price: moneyOrZero(form.unit_price.value),
      unit: form.unit.value || "UN",
      stock_qty: form.stock_qty.value || "0",
      min_stock: form.min_stock.value || "0",
      tax_code: form.tax_code.value,
      description: form.description.value,
    };
    try {
      if (editingId !== null) {
        await api(`/api/catalog/${editingId}`, { method: "PUT", body: JSON.stringify(payload) });
        toast("Item atualizado!");
      } else {
        await api("/api/catalog", { method: "POST", body: JSON.stringify(payload) });
        toast("Item criado!");
      }
      navigate();
    } catch (err) { toast(err.message, true); }
  });
  cancelEditBtn.addEventListener("click", () => navigate());
  app.querySelectorAll("tr[data-id]").forEach((tr) => {
    const item = (items || []).find((i) => i.id === Number(tr.dataset.id));
    if (!item) return;
    tr.querySelector('[data-action="edit"]').addEventListener("click", () => {
      editingId = item.id;
      form.name.value = item.name || "";
      form.kind.value = item.kind || "product";
      form.unit_price.value = fmtMinor(item.unit_price || 0);
      form.unit.value = item.unit || "UN";
      form.stock_qty.value = item.stock_qty || "0";
      form.min_stock.value = item.min_stock || "0";
      form.tax_code.value = item.tax_code || "";
      form.description.value = item.description || "";
      formTitle.textContent = "Editar item";
      cancelEditBtn.hidden = false;
      form.name.focus();
    });
    tr.querySelector('[data-action="delete"]').addEventListener("click", async () => {
      if (!confirmAction(`Excluir ${item.name}?`)) return;
      try {
        await api(`/api/catalog/${item.id}`, { method: "DELETE" });
        toast("Item excluído.");
        navigate();
      } catch (err) { toast(err.message, true); }
    });
  });
}

async function viewInvoices() {
  if (!ensureBusinessView()) return;
  const [invoices, favs, catalog, entries] = await Promise.all([
    api("/api/invoices").catch(() => []),
    api("/api/favorecidos").catch(() => []),
    api("/api/catalog?active_only=1").catch(() => []),
    api("/api/time-entries?unbilled=1").catch(() => []),
  ]);
  const favById = new Map((favs || []).map((f) => [f.id, f]));
  const rows = (invoices || []).map((inv) => `
    <tr data-invoice-id="${inv.id}">
      <td>#${inv.id}</td>
      <td>${esc(favById.get(inv.favorecido_id)?.name || "—")}</td>
      <td>${fmtDate(inv.issue_date)}</td>
      <td>${fmtDate(inv.due_date)}</td>
      <td class="num">${fmtMinor(inv.total_amount)}</td>
      <td>${INVOICE_STATUS_LABELS[inv.status] || esc(inv.status)}
        ${inv.pix_status ? `<br><span class="muted pix-status">Pix ${esc(inv.pix_status)}</span>` : ""}
        ${inv.nfse_protocol ? `<br><span class="muted">NFS-e ${esc(inv.nfse_protocol)}</span>` : ""}</td>
      <td class="cell-actions">
        ${inv.status === "draft" ? '<button class="btn-link" data-action="emit">Emitir</button>' : ""}
        ${(inv.status === "open" || inv.status === "partial") ? '<button class="btn-link" data-action="pix-charge">Cobrar Pix</button>' : ""}
        ${(inv.status === "open" || inv.status === "partial" || inv.status === "paid") && !inv.nfse_protocol ? '<button class="btn-link" data-action="nfse">NFS-e</button>' : ""}
        <button class="btn-link" data-action="print">Imprimir</button>
        ${(inv.status === "draft" || inv.status === "open") ? '<button class="btn-link danger" data-action="cancel">Cancelar</button>' : ""}
        ${inv.status === "draft" ? '<button class="btn-link danger" data-action="delete">Excluir</button>' : ""}
      </td>
    </tr>`).join("");

  const itemSpecs = [];
  const renderItems = () => {
    const box = document.getElementById("invoice-items");
    if (!box) return;
    let total = 0;
    box.innerHTML = itemSpecs.map((spec, idx) => {
      const qty = qtyNumber(spec.qty);
      const line = Math.round(qty * (spec.unit_price || 0));
      total += line;
      return `
        <div class="recon-suggestion">
          <span>${esc(spec.label)} — ${esc(spec.qty)} × ${fmtMinor(spec.unit_price || 0)} = <b>${fmtMinor(line)}</b></span>
          <button type="button" class="btn-link danger" data-remove-item="${idx}">Remover</button>
        </div>`;
    }).join("") || '<span class="muted">Nenhum item adicionado.</span>';
    const totalEl = document.getElementById("invoice-items-total");
    if (totalEl) totalEl.textContent = fmtMinor(total);
    box.querySelectorAll("[data-remove-item]").forEach((btn) => {
      btn.addEventListener("click", () => {
        itemSpecs.splice(Number(btn.dataset.removeItem), 1);
        renderItems();
      });
    });
  };

  app.innerHTML = `
    ${businessTabs("faturas")}
    <h2>Faturas</h2>
    <p class="section-caption">Monte a fatura, salve como rascunho e emita para gerar
      o título a receber. A baixa acontece no Extrato (Pagar/Receber ou conciliação).</p>

    <form id="invoice-form" class="form-row form-flex">
      <label>Cliente <select name="favorecido_id" required>
        <option value="">— escolher —</option>
        ${selectOptions(favs || [])}
      </select></label>
      <label>Emissão <input type="date" name="issue_date" value="${todayISO()}" required></label>
      <label>Vencimento <input type="date" name="due_date" value="${todayISO()}" required></label>
      <label>Conta <select name="account_id">
        <option value="">— sem conta —</option>
        ${selectOptions(cache.accounts)}
      </select></label>
      <label>Categoria <select name="category_id">${categorySelectHtml(null)}</select></label>
      <label>Chave Pix <input name="pix_key" maxlength="120" placeholder="e-mail, CPF/CNPJ ou telefone"></label>
      <label>Desconto <input name="discount_amount" value="0,00" class="num"></label>
      <label>Observações <input name="notes" maxlength="240"></label>
    </form>

    <div class="form-row form-flex">
      <label>Do catálogo <select id="invoice-catalog-item">
        <option value="">— escolher —</option>
        ${(catalog || []).map((i) => `<option value="${i.id}">${esc(i.name)} — ${fmtMinor(i.unit_price)}</option>`).join("")}
      </select></label>
      <label>Qtd. <input id="invoice-catalog-qty" value="1" class="num"></label>
      <button type="button" class="btn-link" id="invoice-add-catalog">Adicionar item</button>
      <label>Avulso: descrição <input id="invoice-custom-desc" maxlength="240"></label>
      <label>Qtd. <input id="invoice-custom-qty" value="1" class="num"></label>
      <label>Valor <input id="invoice-custom-price" value="0,00" class="num"></label>
      <label>Imposto <input id="invoice-custom-tax" maxlength="60"></label>
      <button type="button" class="btn-link" id="invoice-add-custom">Adicionar avulso</button>
      <label>Hora não faturada <select id="invoice-time-entry">
        <option value="">— escolher —</option>
        ${(entries || []).map((e) => `<option value="${e.id}">${esc(e.description)} — ${esc(e.hours)}h × ${fmtMinor(e.hourly_rate)}</option>`).join("")}
      </select></label>
      <button type="button" class="btn-link" id="invoice-add-time">Adicionar hora</button>
    </div>
    <div id="invoice-items"></div>
    <p>Subtotal dos itens: <b id="invoice-items-total">R$ 0,00</b></p>
    <button type="button" class="btn-link" id="invoice-save">Salvar rascunho da fatura</button>

    <h3>Faturas</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Nº</th><th>Cliente</th><th>Emissão</th><th>Vencimento</th>
          <th class="num">Total</th><th>Status</th><th></th></tr></thead>
        <tbody>${rows || '<tr><td colspan="7" class="placeholder">Nenhuma fatura ainda.</td></tr>'}</tbody>
      </table>
    </div>`;

  wireCategorySelect(document.querySelector('#invoice-form [name="category_id"]'));
  renderItems();

  document.getElementById("invoice-add-catalog").addEventListener("click", () => {
    const sel = document.getElementById("invoice-catalog-item");
    const item = (catalog || []).find((i) => i.id === Number(sel.value));
    if (!item) { toast("Escolha um item do catálogo.", true); return; }
    itemSpecs.push({
      label: item.name, qty: document.getElementById("invoice-catalog-qty").value || "1",
      unit_price: item.unit_price, spec: { catalog_item_id: item.id, qty: document.getElementById("invoice-catalog-qty").value || "1" },
    });
    renderItems();
  });
  document.getElementById("invoice-add-custom").addEventListener("click", () => {
    const desc = document.getElementById("invoice-custom-desc").value.trim();
    if (!desc) { toast("Descreva o item avulso.", true); return; }
    const qty = document.getElementById("invoice-custom-qty").value || "1";
    const price = moneyOrZero(document.getElementById("invoice-custom-price").value);
    itemSpecs.push({
      label: desc, qty, unit_price: price,
      spec: { description: desc, qty, unit_price: price, tax_code: document.getElementById("invoice-custom-tax").value },
    });
    renderItems();
  });
  document.getElementById("invoice-add-time").addEventListener("click", () => {
    const sel = document.getElementById("invoice-time-entry");
    const entry = (entries || []).find((e) => e.id === Number(sel.value));
    if (!entry) { toast("Escolha um apontamento não faturado.", true); return; }
    itemSpecs.push({
      label: entry.description, qty: entry.hours, unit_price: entry.hourly_rate,
      spec: { time_entry_id: entry.id },
    });
    renderItems();
  });

  document.getElementById("invoice-save").addEventListener("click", async () => {
    const form = document.getElementById("invoice-form");
    if (!itemSpecs.length) { toast("Adicione pelo menos um item.", true); return; }
    try {
      await api("/api/invoices", {
        method: "POST",
        body: JSON.stringify({
          favorecido_id: form.favorecido_id.value ? Number(form.favorecido_id.value) : null,
          issue_date: form.issue_date.value,
          due_date: form.due_date.value,
          account_id: form.account_id.value ? Number(form.account_id.value) : null,
          category_id: form.category_id.value ? Number(form.category_id.value) : null,
          pix_key: form.pix_key.value,
          discount_amount: moneyOrZero(form.discount_amount.value),
          notes: form.notes.value,
          items: itemSpecs.map((s) => s.spec),
        }),
      });
      toast("Rascunho de fatura salvo!");
      navigate();
    } catch (err) { toast(err.message, true); }
  });

  app.querySelectorAll("tr[data-invoice-id]").forEach((tr) => {
    const id = Number(tr.dataset.invoiceId);
    const printBtn = tr.querySelector('[data-action="print"]');
    if (printBtn) printBtn.addEventListener("click", () => openReport(`/reports/invoice?id=${id}`));
    const emitBtn = tr.querySelector('[data-action="emit"]');
    if (emitBtn) emitBtn.addEventListener("click", async () => {
      if (!confirmAction(`Emitir a fatura #${id}? Será gerado o título a receber.`)) return;
      try {
        await api(`/api/invoices/${id}/emit`, { method: "POST" });
        toast("Fatura emitida — título criado no Extrato!");
        navigate();
      } catch (err) { toast(err.message, true); }
    });
    const pixBtn = tr.querySelector('[data-action="pix-charge"]');
    if (pixBtn) pixBtn.addEventListener("click", async () => {
      try {
        const charge = await api(`/api/platform/invoices/${id}/pix-charge`, { method: "POST" });
        if (charge.copia_cola) copyText(charge.copia_cola);
        toast(`Cobrança Pix ${charge.pix_txid} criada — copia e cola copiado!`);
        navigate();
      } catch (err) { toast(err.message, true); }
    });
    const nfseBtn = tr.querySelector('[data-action="nfse"]');
    if (nfseBtn) nfseBtn.addEventListener("click", async () => {
      if (!confirmAction(`Emitir a NFS-e da fatura #${id}?`)) return;
      try {
        const result = await api(`/api/platform/invoices/${id}/nfse`, {
          method: "POST",
          body: JSON.stringify({}),
        });
        toast(`NFS-e emitida: ${result.nfse_protocol}`);
        navigate();
      } catch (err) { toast(err.message, true); }
    });
    const cancelBtn = tr.querySelector('[data-action="cancel"]');
    if (cancelBtn) cancelBtn.addEventListener("click", async () => {
      if (!confirmAction(`Cancelar a fatura #${id}?`)) return;
      try {
        await api(`/api/invoices/${id}/cancel`, { method: "POST" });
        toast("Fatura cancelada.");
        navigate();
      } catch (err) { toast(err.message, true); }
    });
    const deleteBtn = tr.querySelector('[data-action="delete"]');
    if (deleteBtn) deleteBtn.addEventListener("click", async () => {
      if (!confirmAction(`Excluir o rascunho da fatura #${id}?`)) return;
      try {
        await api(`/api/invoices/${id}`, { method: "DELETE" });
        toast("Rascunho excluído.");
        navigate();
      } catch (err) { toast(err.message, true); }
    });
  });
}

// ---------- vista: MEI ----------

async function viewMei() {
  const params = new URLSearchParams(location.hash.split("?")[1] || "");
  const now = new Date();
  const year = Number(params.get("ano")) || now.getFullYear();
  const month = Number(params.get("mes"))
    || (year === now.getFullYear() ? now.getMonth() + 1 : 1);
  const profile = currentProfile();

  if (!profile || profile.kind !== "business") {
    app.innerHTML = `
      <h2>MEI</h2>
      <p class="placeholder">O perfil atual não é empresarial. Crie ou selecione um
        perfil empresarial em <a href="#/config">Config</a> para usar os relatórios do MEI.</p>`;
    return;
  }

  const [report, caderno, das] = await Promise.all([
    api(`/api/mei/report?year=${year}`),
    api(`/api/mei/caderno?year=${year}&month=${month}`),
    api(`/api/tax/das-mei?year=${year}`).catch(() => null),
  ]);
  const monthNames = ["janeiro", "fevereiro", "março", "abril", "maio", "junho",
    "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];
  const shortMonths = ["jan", "fev", "mar", "abr", "mai", "jun",
    "jul", "ago", "set", "out", "nov", "dez"];
  const monthOptions = monthNames.map((name, idx) =>
    `<option value="${idx + 1}" ${idx + 1 === month ? "selected" : ""}>${name}</option>`
  ).join("");

  const annualRows = report.months.map((m) => `
    <tr>
      <td>${shortMonths[m.month - 1]}/${year}</td>
      <td class="num pos">${fmtMinor(m.revenue)}</td>
      <td class="num neg">${fmtMinor(m.expense)}</td>
      <td class="num ${m.result < 0 ? "neg" : "pos"}">${fmtMinor(m.result)}</td>
    </tr>`).join("");

  const cashRows = report.months.map((m) => `
    <tr>
      <td>${shortMonths[m.month - 1]}/${year}</td>
      <td class="num pos">${fmtMinor(m.inflow)}</td>
      <td class="num neg">${fmtMinor(m.outflow)}</td>
      <td class="num ${m.net < 0 ? "neg" : "pos"}">${fmtMinor(m.net)}</td>
      <td class="num ${m.cumulative < 0 ? "neg" : "pos"}">${fmtMinor(m.cumulative)}</td>
    </tr>`).join("");

  const lineRows = caderno.lines.map((line) => `
    <tr class="${line.total ? "total-row" : ""}">
      <td>${line.number}</td>
      <td>${esc(line.label)}</td>
      <td class="num">${fmtMinor(line.amount)}</td>
    </tr>`).join("");

  const saleRows = caderno.sales.map((sale) => `
    <tr>
      <td>${fmtDate(sale.date)}</td>
      <td>${esc(sale.description || "—")}${sale.doc_issued ? ' <span class="badge">NF</span>' : ""}</td>
      <td class="num pos">${fmtMinor(sale.amount)}</td>
    </tr>`).join("");

  const expenseRows = caderno.expenses.map((expense) => `
    <tr>
      <td>${fmtDate(expense.date)}</td>
      <td>${esc(expense.description || "—")}</td>
      <td class="num neg">${fmtMinor(expense.amount)}</td>
    </tr>`).join("");

  const activeDays = caderno.daily.filter((day) => day.sales || day.expenses);
  const dailyRows = activeDays.map((day) => `
    <tr>
      <td>${String(day.day).padStart(2, "0")}</td>
      <td class="num pos">${fmtMinor(day.sales)}</td>
      <td class="num neg">${fmtMinor(day.expenses)}</td>
    </tr>`).join("");

  const pct = Math.min(100, report.limit_used_pct);
  app.innerHTML = `
    <h2>MEI — ${esc(profile.name)} — ${esc(caderno.month_name)}/${year}</h2>
    <div class="cards">
      <div class="card"><span class="card-label">Faturamento do mês</span>
        <span class="card-value pos">${fmtMinor(caderno.sales_total)}</span></div>
      <div class="card"><span class="card-label">Despesas do mês</span>
        <span class="card-value neg">${fmtMinor(caderno.expenses_total)}</span></div>
      <div class="card"><span class="card-label">Lucro do mês</span>
        <span class="card-value ${caderno.profit < 0 ? "neg" : "pos"}">${fmtMinor(caderno.profit)}</span></div>
      <div class="card"><span class="card-label">Limite anual</span>
        <span class="card-value">${fmtMinor(report.annual_limit)}</span></div>
    </div>

    <form id="mei-nav" class="form-row form-flex">
      <label>Ano <input type="number" name="year" value="${year}" min="2000" max="2200"></label>
      <label>Mês <select name="month">${monthOptions}</select></label>
      <button type="submit">Ver</button>
      <button type="button" id="mei-pdf">Gerar PDF do mês</button>
      <button type="button" id="mei-pdf-year">Gerar PDF do ano</button>
      <a class="btn-link" href="/api/mei/export.csv?year=${year}" download>Exportar CSV do ano</a>
    </form>

    <h3>Relatório Mensal das Receitas Brutas</h3>
    <p class="placeholder">Atividades: <b>${esc(caderno.activity_label || caderno.activity)}</b>
      — altere no perfil em <a href="#/config">Config</a>.</p>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Nº</th><th>Receita bruta mensal</th>
          <th class="num">Valor (R$)</th></tr></thead>
        <tbody>${lineRows}</tbody>
      </table>
    </div>

    <h3>Vendas do mês</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Data</th><th>Descrição</th><th class="num">Valor</th></tr></thead>
        <tbody>${saleRows || '<tr><td colspan="3" class="placeholder">Sem vendas no mês.</td></tr>'}</tbody>
        <tfoot><tr><td colspan="2"><b>Total de vendas</b></td>
          <td class="num pos"><b>${fmtMinor(caderno.sales_total)}</b></td></tr></tfoot>
      </table>
    </div>

    <h3>Despesas do mês</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Data</th><th>Descrição</th><th class="num">Valor</th></tr></thead>
        <tbody>${expenseRows || '<tr><td colspan="3" class="placeholder">Sem despesas no mês.</td></tr>'}</tbody>
        <tfoot><tr><td colspan="2"><b>Total de despesas</b></td>
          <td class="num neg"><b>${fmtMinor(caderno.expenses_total)}</b></td></tr></tfoot>
      </table>
    </div>

    <h3>Resumo mensal</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Dia</th><th class="num">Vendas</th>
          <th class="num">Despesas</th></tr></thead>
        <tbody>${dailyRows || '<tr><td colspan="3" class="placeholder">Sem movimento no mês.</td></tr>'}</tbody>
        <tfoot><tr><td><b>Total do mês</b></td>
          <td class="num pos"><b>${fmtMinor(caderno.sales_total)}</b></td>
          <td class="num neg"><b>${fmtMinor(caderno.expenses_total)}</b></td></tr></tfoot>
      </table>
    </div>

    <h3>Cálculo do lucro do mês</h3>
    <div class="table-wrap">
      <table class="grid">
        <tbody>
          <tr><td>Total de vendas do mês</td><td class="num pos">${fmtMinor(caderno.sales_total)}</td></tr>
          <tr><td>Total de despesas do mês</td><td class="num neg">${fmtMinor(caderno.expenses_total)}</td></tr>
          <tr class="total-row"><td><b>Lucro do mês</b></td>
            <td class="num ${caderno.profit < 0 ? "neg" : "pos"}"><b>${fmtMinor(caderno.profit)}</b></td></tr>
        </tbody>
      </table>
    </div>

    ${das ? `<p>DAS-MEI estimado: <b>${fmtMinor(das.monthly_total_cents)}/mês</b>
      (${fmtMinor(das.annual_estimate_cents)}/ano) — INSS ${fmtMinor(das.components_cents.inss || 0)}
      ${das.components_cents.icms ? `+ ICMS ${fmtMinor(das.components_cents.icms)}` : ""}
      ${das.components_cents.iss ? `+ ISS ${fmtMinor(das.components_cents.iss)}` : ""}
      ${das.estimated ? `· tabela de ${das.table_year} (estimativa para ${year})` : ""}.
      Valor oficial no PGMEI.</p>` : ""}

    <h3>Uso do limite anual do MEI</h3>
    <div class="bar credit-bar">
      <div class="bar-fill ${report.limit_exceeded ? "over" : ""}" style="width:${pct}%"></div>
    </div>
    <p class="placeholder">${report.limit_used_pct}% utilizado — disponível: ${fmtMinor(report.limit_remaining)}</p>
    ${report.limit_exceeded ? '<p class="error">Faturamento ultrapassou o limite anual do MEI.</p>' : ""}

    <h3>Faturamento mensal do ano</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Mês</th><th class="num">Receitas</th>
          <th class="num">Despesas</th><th class="num">Resultado</th></tr></thead>
        <tbody>${annualRows}</tbody>
        <tfoot><tr>
          <td><b>Total</b></td>
          <td class="num pos"><b>${fmtMinor(report.revenue_total)}</b></td>
          <td class="num neg"><b>${fmtMinor(report.expense_total)}</b></td>
          <td class="num ${report.result_total < 0 ? "neg" : "pos"}"><b>${fmtMinor(report.result_total)}</b></td>
        </tr></tfoot>
      </table>
    </div>

    <h3>Fluxo de caixa do ano</h3>
    <p class="section-caption">Entradas e saídas de todas as transações do perfil, exceto
      transferências. Inclui lançamentos ainda sem categoria.</p>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Mês</th><th class="num">Entradas</th>
          <th class="num">Saídas</th><th class="num">Fluxo líquido</th>
          <th class="num">Acumulado</th></tr></thead>
        <tbody>${cashRows}</tbody>
        <tfoot><tr>
          <td><b>Total</b></td>
          <td class="num pos"><b>${fmtMinor(report.inflow_total)}</b></td>
          <td class="num neg"><b>${fmtMinor(report.outflow_total)}</b></td>
          <td class="num ${report.net_total < 0 ? "neg" : "pos"}"><b>${fmtMinor(report.net_total)}</b></td>
          <td class="num ${report.net_total < 0 ? "neg" : "pos"}"><b>${fmtMinor(report.net_total)}</b></td>
        </tr></tfoot>
      </table>
    </div>`;

  document.getElementById("mei-nav").addEventListener("submit", (ev) => {
    ev.preventDefault();
    location.hash = `#/mei?ano=${ev.target.year.value}&mes=${ev.target.month.value}`;
  });
  document.getElementById("mei-pdf").addEventListener("click", () => {
    openReport(`/reports/mei?year=${year}&month=${month}`);
  });
  document.getElementById("mei-pdf-year").addEventListener("click", () => {
    openReport(`/reports/mei?year=${year}`);
  });
}

// ---------- vista: configurações ----------

async function viewSettings() {
  const expenseCats = cache.categories.length;
  const maintenance = await api("/api/maintenance/backups");
  const platform = await api("/api/platform/status").catch(() => null);
  const connections = await api("/api/platform/open-finance/connections").catch(() => []);
  const accountById = new Map((cache.accounts || []).map((a) => [a.id, a]));
  const connectionRows = (connections || []).map((c) => `
    <tr data-connection-id="${c.id}">
      <td>${esc(c.provider)}</td>
      <td>${esc(c.external_account_id || "—")}</td>
      <td>${esc(accountById.get(c.account_id)?.name || `#${c.account_id}`)}</td>
      <td>${c.status === "active" ? '<b class="pos">ativa</b>' : esc(c.status)}</td>
      <td class="cell-actions">
        ${c.status === "active" ? '<button class="btn-link" data-action="sync">Sincronizar</button>' : ""}
        ${c.status === "active" ? '<button class="btn-link danger" data-action="revoke">Revogar</button>' : ""}
      </td>
    </tr>`).join("");
  const backupRows = maintenance.backups.map((b) => `
    <tr data-backup="${esc(b.name)}">
      <td>${esc(b.name)}</td>
      <td>${fmtDateTime(b.created_at)}</td>
      <td class="num">${fmtBytes(b.size)}</td>
      <td class="path-cell" title="${esc(b.path)}">${esc(b.path)}</td>
      <td class="backup-actions">
        <button class="btn-link" data-action="restore-backup">Restaurar</button>
        <button class="btn-link" data-action="copy-backup">Copiar caminho</button>
      </td>
    </tr>`).join("");
  const profileRows = cache.profiles.map((p) => `
    <tr data-id="${p.id}">
      <td>${esc(p.name)}</td>
      <td>${p.kind === "business" ? "Empresarial (MEI)" : "Pessoal"}</td>
      <td>${esc(p.cnpj || "—")}</td>
      <td>${p.kind === "business" && p.annual_limit ? fmtMinor(p.annual_limit) : "—"}</td>
      <td>${p.id === cache.profileId ? '<b class="pos">ativo</b>' : `<button class="btn-link" data-action="activate">Ativar</button>`}</td>
      <td>
        <button class="btn-link" data-action="edit">Editar</button>
        <button class="btn-link danger" data-action="delete">Excluir</button>
      </td>
    </tr>`).join("");

  app.innerHTML = `
    <h2>Configurações</h2>

    <h3>Alterar senha</h3>
    <form id="pwd-form" class="form-row form-flex">
      <label>Senha atual <input type="password" name="current_password" required></label>
      <label>Nova senha <input type="password" name="new_password" required minlength="4"></label>
      <button type="submit">Alterar senha</button>
    </form>

    <h3>Visual</h3>
    <p class="section-caption">Escolha um tema para conforto visual em uso prolongado.</p>
    <form id="theme-form" class="form-row form-flex">
      <label>Tema
        <select name="theme" id="theme-select">
          ${THEME_OPTIONS.map((option) => `<option value="${option.value}" ${document.body.dataset.theme === option.value ? "selected" : ""}>${option.label}</option>`).join("")}
        </select>
      </label>
      <button type="submit">Aplicar tema</button>
    </form>
    <p class="theme-preview">As alterações de tema são aplicadas imediatamente.</p>

    <h3>Perfis (pessoal x empresarial/MEI)</h3>
    <p class="section-caption">Perfis separam os dados financeiros. Use empresarial para relatórios do MEI.</p>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Nome</th><th>Tipo</th><th>CNPJ</th>
          <th class="num">Limite anual</th><th></th><th></th></tr></thead>
        <tbody>${profileRows}</tbody>
      </table>
    </div>

    <h3 id="profile-form-title">Novo perfil</h3>
    <p id="profile-form-hint" class="profile-form-hint">Preencha os campos para criar um perfil.</p>
    <form id="profile-form" class="form-row form-flex">
      <label>Nome <input name="name" required maxlength="120"></label>
      <label>Tipo
        <select name="kind">
          <option value="personal">Pessoal</option>
          <option value="business">Empresarial (MEI)</option>
        </select>
      </label>
      <label>Atividades MEI
        <select name="activity" id="profile-activity" multiple size="3">
          <option value="comercio">Comércio</option>
          <option value="industria">Indústria</option>
          <option value="servicos" selected>Serviços</option>
        </select>
      </label>
      <label>CNPJ
        <span class="field-with-button">
          <input name="cnpj" id="profile-cnpj" maxlength="20" placeholder="só MEI">
          <button type="button" data-action="lookup-cnpj" title="Buscar dados na Receita">Buscar</button>
        </span>
      </label>
      <div id="cnpj-cnae-info" class="muted" style="grid-column: 1 / -1;"></div>
      <label>Razão social <input name="legal_name" id="profile-legal" maxlength="200"></label>
      <label>Nome fantasia <input name="trade_name" id="profile-trade" maxlength="200"></label>
      <label>Abertura <input type="date" name="opened_on" id="profile-opened"></label>
      <label>Limite anual <input name="annual_limit" class="num" value="81.000,00"></label>
      <button type="submit">Criar perfil</button>
      <button type="button" data-action="cancel-profile-edit" class="btn-link" hidden>Cancelar edição</button>
    </form>

    <h3>Plataforma e integrações (Open Finance, Pix, DDA, NFS-e)</h3>
    <p class="section-caption">Provedores reais são configurados por variáveis de ambiente no
      servidor (${esc(platform?.open_finance_provider || "mock")} /
      ${esc(platform?.pix_provider || "mock")} /
      ${esc(platform?.nfse_provider || "mock")}); sem credenciais, o modo simulado permite
      homologar o fluxo localmente. Tokens ficam cifrados e nunca são exibidos.</p>

    <h4>Open Finance</h4>
    <form id="of-form" class="form-row form-flex">
      <label>Conta <select name="account_id" required>
        <option value="">— escolher —</option>
        ${selectOptions(cache.accounts || [])}
      </select></label>
      <label>Provedor
        <select name="provider">
          <option value="mock">Simulado (mock)</option>
          <option value="http">Agregador HTTP</option>
        </select>
      </label>
      <label>ID da conta no provedor <input name="external_account_id" maxlength="120"></label>
      <label>Token de acesso <input type="password" name="access_token" maxlength="500" autocomplete="off"></label>
      <button type="submit">Conectar</button>
    </form>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Provedor</th><th>Conta externa</th><th>Conta local</th><th>Status</th><th></th></tr></thead>
        <tbody>${connectionRows || '<tr><td colspan="5" class="placeholder">Nenhuma conexão Open Finance.</td></tr>'}</tbody>
      </table>
    </div>

    <h4>DDA — importar boletos em lote</h4>
    <p class="section-caption">Cole uma linha digitável por linha; duplicados são ignorados.</p>
    <form id="dda-form" class="form-row form-flex">
      <label>Conta (opcional) <select name="account_id">
        <option value="">— sem conta —</option>
        ${selectOptions(cache.accounts || [])}
      </select></label>
      <label>Linhas digitáveis <textarea name="text" rows="3" cols="60" placeholder="uma linha digitável por linha"></textarea></label>
      <button type="submit">Importar boletos</button>
    </form>

    <h4>Privacidade (LGPD)</h4>
    <p class="section-caption">Exporte uma cópia dos dados deste perfil ou apague todos os dados dele.
      A exclusão mantém o perfil vazio (com as categorias padrão) e não afeta outros perfis.</p>
    <div class="form-row form-flex">
      <a class="btn-link" href="/api/platform/lgpd/export" download>Exportar meus dados (JSON)</a>
    </div>
    <form id="lgpd-delete-form" class="form-row form-flex">
      <label>Digite APAGAR <input name="confirm" placeholder="APAGAR" required></label>
      <button type="submit" class="btn-danger">Apagar dados do perfil</button>
    </form>

    <h3>Banco de dados</h3>
    <p class="section-caption">Backups e restaurações para segurança dos seus dados.</p>
    <p class="muted">Arquivo: <code>${esc(maintenance.database)}</code></p>
    <div class="form-row form-flex">
      <button type="button" id="backup-btn">Fazer backup agora</button>
    </div>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Backup</th><th>Data</th><th class="num">Tamanho</th>
          <th>Caminho</th><th></th></tr></thead>
        <tbody>${backupRows || '<tr><td colspan="5" class="placeholder">Nenhum backup ainda.</td></tr>'}</tbody>
      </table>
    </div>

    <section class="maintenance-danger">
      <h4>Restaurar backup</h4>
      <p class="muted">Substitui o banco atual por um backup selecionado.</p>
      <form id="restore-form" class="form-row form-flex">
        <label>Arquivo <input type="file" name="file" accept=".sqlite,.sqlite3,.db" required></label>
        <label>Digite RESTAURAR <input name="confirm" placeholder="RESTAURAR" required></label>
        <button type="submit">Restaurar arquivo</button>
      </form>

      <h4 class="danger-title">Resetar banco de dados</h4>
      <p class="muted">Apaga contas, categorias, transações, orçamentos, perfis e login.
        Um backup automático é criado antes.</p>
      <form id="reset-form" class="form-row form-flex">
        <label>Digite APAGAR <input name="confirm" placeholder="APAGAR" required></label>
        <button type="submit" class="btn-danger">Resetar banco</button>
      </form>
    </section>`;

  document.getElementById("pwd-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    try {
      await api("/api/auth/change-password", {
        method: "POST",
        body: JSON.stringify({
          current_password: f.current_password.value,
          new_password: f.new_password.value,
        }),
      });
      f.reset();
      toast("Senha alterada!");
    } catch (err) { toast(err.message, true); }
  });

  document.getElementById("theme-form").addEventListener("submit", (ev) => {
    ev.preventDefault();
    const theme = document.getElementById("theme-select").value;
    applyTheme(theme);
    toast("Tema aplicado!");
  });

  const profileForm = document.getElementById("profile-form");
  const profileFormTitle = document.getElementById("profile-form-title");
  const profileFormHint = document.getElementById("profile-form-hint");
  const profileKindField = profileForm.querySelector('[name="kind"]');
  const profileSubmitBtn = profileForm.querySelector('button[type="submit"]');
  const profileCancelEditBtn = profileForm.querySelector('[data-action="cancel-profile-edit"]');
  const annualLimitField = profileForm.querySelector('[name="annual_limit"]');
  let editingProfile = null;

  const toggleAnnualLimitField = (kind) => {
    const isBusiness = kind === "business";
    annualLimitField.disabled = !isBusiness;
    annualLimitField.closest("label").style.display = isBusiness ? "" : "none";
    if (!isBusiness) {
      annualLimitField.value = "0,00";
    } else if (!annualLimitField.value || annualLimitField.value === "0,00") {
      annualLimitField.value = "81.000,00";
    }
  };
  const setProfileCreateMode = () => {
    editingProfile = null;
    profileFormTitle.textContent = "Novo perfil";
    profileFormHint.textContent = "Preencha os campos para criar um perfil.";
    profileSubmitBtn.textContent = "Criar perfil";
    profileCancelEditBtn.hidden = true;
    profileForm.reset();
    toggleAnnualLimitField(profileKindField.value);
  };
  const setProfileEditMode = (profile) => {
    if (!profile) return;
    editingProfile = profile;
    profileFormTitle.textContent = `Editar perfil: ${profile.name}`;
    profileFormHint.textContent = "Revise os campos e salve para atualizar o perfil.";
    profileSubmitBtn.textContent = "Salvar alterações";
    profileCancelEditBtn.hidden = false;
    profileForm.name.value = profile.name || "";
    profileForm.kind.value = profile.kind || "personal";
    const selectedActivities = Array.isArray(profile.activities)
    ? profile.activities
    : String(profile.activity || "servicos").split(",");
  Array.from(profileForm.activity.options).forEach((opt) => {
    opt.selected = selectedActivities.map(String).includes(opt.value);
  });
    profileForm.cnpj.value = profile.cnpj || "";
    const cnaeInfo = document.getElementById("cnpj-cnae-info");
    if (cnaeInfo) cnaeInfo.innerHTML = "";
    const cnpjDigits = String(profile.cnpj || "").replace(/\\D/g, "");
    if (cnpjDigits.length === 14) {
      api(`/api/cnpj/${cnpjDigits}`).then((data) => {
        const info = document.getElementById("cnpj-cnae-info");
        if (!info) return;
        const primary = data.cnae ? `${data.cnae} — ${data.cnae_description || ""}` : "—";
        const secondary = (data.secondary_cnaes || []).map((item) => `${item.codigo} — ${item.descricao || ""}`).join("; ") || "nenhum";
        const check = data.activity_check || {};
        const status = !check.ok
          ? "Verificação indisponível"
          : (check.all_allowed ? "Apto ao MEI (Anexo XI)" : `Não apto: ${(check.disallowed_cnaes || []).join(", ")}`);
        info.innerHTML = `CNAE principal: ${esc(primary)}<br>CNAEs secundários: ${esc(secondary)}<br>Status MEI: ${esc(status)}`;
      }).catch(() => {});
    }
    profileForm.legal_name.value = profile.legal_name || "";
    profileForm.trade_name.value = profile.trade_name || "";
    profileForm.opened_on.value = profile.opened_on || "";
    profileForm.annual_limit.value = fmtMinor(profile.annual_limit || 8100000);
    toggleAnnualLimitField(profileForm.kind.value);
    profileForm.querySelector('[name="name"]')?.focus();
  };

  profileKindField.addEventListener("change", (ev) => {
    toggleAnnualLimitField(ev.target.value);
  });
  toggleAnnualLimitField(profileKindField.value);

  profileCancelEditBtn.addEventListener("click", () => {
    setProfileCreateMode();
  });

  profileForm.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    const isEditing = Boolean(editingProfile);
    const profileId = editingProfile?.id;
    const method = isEditing ? "PUT" : "POST";
    const endpoint = isEditing ? `/api/profiles/${profileId}` : "/api/profiles";
    try {
      await api(endpoint, {
        method,
        body: JSON.stringify({
          name: f.name.value,
          kind: f.kind.value,
          cnpj: f.cnpj.value,
          legal_name: f.legal_name.value,
          trade_name: f.trade_name.value,
          opened_on: f.opened_on.value,
          annual_limit: f.kind.value === "business" ? (parseBRL(f.annual_limit.value) ?? 8100000) : 0,
          activities: Array.from(f.activity.selectedOptions).map((opt) => opt.value),
          active: isEditing ? editingProfile.active : true,
        }),
      });
      await refreshCache();
      viewSettings();
      toast(isEditing ? "Perfil atualizado!" : "Perfil criado!");
    } catch (err) { toast(err.message, true); }
  });

  document.querySelector('#profile-form [data-action="lookup-cnpj"]').addEventListener("click", () => {
    lookupCnpj(document.getElementById("profile-cnpj").value, (data) => {
      const fill = (id, value) => {
        if (value) document.getElementById(id).value = value;
      };
      fill("profile-legal", data.legal_name);
      fill("profile-trade", data.trade_name);
      fill("profile-opened", data.opened_on);
      const info = document.getElementById("cnpj-cnae-info");
      if (info) {
        const primary = data.cnae ? `${data.cnae} — ${data.cnae_description || ""}` : "—";
        const secondary = (data.secondary_cnaes || []).map((item) => `${item.codigo} — ${item.descricao || ""}`).join("; ") || "nenhum";
        const check = data.activity_check || {};
        const status = !check.ok
          ? "Verificação indisponível"
          : (check.all_allowed ? "Apto ao MEI (Anexo XI)" : `Não apto: ${(check.disallowed_cnaes || []).join(", ")}`);
        info.innerHTML = `CNAE principal: ${esc(primary)}<br>CNAEs secundários: ${esc(secondary)}<br>Status MEI: ${esc(status)}`;
      }
      if (data.activity) {
        const select = document.getElementById("profile-activity");
        Array.from(select.options).forEach((opt) => {
          opt.selected = opt.value === String(data.activity);
        });
      }
    });
  });

  app.querySelectorAll("tr[data-id]").forEach((tr) => {
    const id = Number(tr.dataset.id);
    const profile = cache.profiles.find((p) => p.id === id);
    const activate = tr.querySelector('[data-action="activate"]');
    if (activate) activate.addEventListener("click", () => switchProfile(id));
    tr.querySelector('[data-action="edit"]').addEventListener("click", () => {
      setProfileEditMode(profile);
    });
    tr.querySelector('[data-action="delete"]').addEventListener("click", () => {
      startInlineProfileDelete(tr, profile, id);
    });
  });

  document.getElementById("backup-btn").addEventListener("click", async () => {
    try {
      await api("/api/maintenance/backup", { method: "POST" });
      await viewSettings();
      toast("Backup criado!");
    } catch (err) { toast(err.message, true); }
  });

  app.querySelectorAll("tr[data-backup]").forEach((tr) => {
    const backup = maintenance.backups.find((b) => b.name === tr.dataset.backup);
    tr.querySelector('[data-action="copy-backup"]').addEventListener("click", () => {
      copyText(backup.path);
    });
    tr.querySelector('[data-action="restore-backup"]').addEventListener("click", () => {
      startBackupRestore(tr, backup);
    });
  });

  document.getElementById("restore-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    if (!f.file.files[0]) return;
    const data = new FormData();
    data.append("file", f.file.files[0]);
    data.append("confirm", f.confirm.value);
    try {
      const res = await fetch("/api/maintenance/restore", { method: "POST", body: data });
      const body = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(body.error || `HTTP ${res.status}`);
      window.location.href = "/login";
    } catch (err) { toast(err.message, true); }
  });

  document.getElementById("reset-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    try {
      await api("/api/maintenance/reset", {
        method: "POST",
        body: JSON.stringify({ confirm: f.confirm.value }),
      });
      window.location.href = "/login";
    } catch (err) { toast(err.message, true); }
  });

  document.getElementById("of-form")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    try {
      const created = await api("/api/platform/open-finance/connections", {
        method: "POST",
        body: JSON.stringify({
          account_id: Number(f.account_id.value),
          provider: f.provider.value,
          external_account_id: f.external_account_id.value.trim(),
          access_token: f.access_token.value.trim(),
        }),
      });
      toast(`Conexão Open Finance #${created.id} criada!`);
      await viewSettings();
    } catch (err) { toast(err.message, true); }
  });

  app.querySelectorAll("tr[data-connection-id]").forEach((tr) => {
    const cid = Number(tr.dataset.connectionId);
    const syncBtn = tr.querySelector('[data-action="sync"]');
    if (syncBtn) syncBtn.addEventListener("click", async () => {
      try {
        const result = await api(`/api/platform/open-finance/connections/${cid}/sync`, {
          method: "POST",
          body: JSON.stringify({}),
        });
        toast(`Sync: ${result.imported} importado(s), ${result.skipped_duplicates} duplicado(s) ignorado(s).`);
        await viewSettings();
      } catch (err) { toast(err.message, true); }
    });
    const revokeBtn = tr.querySelector('[data-action="revoke"]');
    if (revokeBtn) revokeBtn.addEventListener("click", async () => {
      if (!confirmAction("Revogar esta conexão Open Finance? Os tokens serão apagados.")) return;
      try {
        await api(`/api/platform/open-finance/connections/${cid}`, { method: "DELETE" });
        toast("Conexão revogada.");
        await viewSettings();
      } catch (err) { toast(err.message, true); }
    });
  });

  document.getElementById("dda-form")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    const lines = f.text.value.split("\n").map((s) => s.trim()).filter(Boolean);
    if (!lines.length) { toast("Cole ao menos uma linha digitável.", true); return; }
    try {
      const result = await api("/api/platform/dda/import", {
        method: "POST",
        body: JSON.stringify({
          lines,
          account_id: f.account_id.value ? Number(f.account_id.value) : null,
        }),
      });
      const invalidNote = result.invalid?.length ? ` ${result.invalid.length} inválida(s).` : "";
      toast(`${result.created} boleto(s) criado(s), ${result.skipped_duplicates} duplicado(s) ignorado(s).${invalidNote}`);
      f.reset();
    } catch (err) { toast(err.message, true); }
  });

  document.getElementById("lgpd-delete-form")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    if (!confirmAction("Apagar TODOS os dados deste perfil? Esta ação não pode ser desfeita.")) return;
    try {
      await api("/api/platform/lgpd/delete-profile-data", {
        method: "POST",
        body: JSON.stringify({ confirm: f.confirm.value }),
      });
      toast("Dados do perfil apagados.");
      await refreshCache();
      await viewSettings();
    } catch (err) { toast(err.message, true); }
  });
}

function startBackupRestore(tr, backup) {
  const cell = tr.querySelector(".backup-actions");
  cell.innerHTML = `
    <span class="muted">Substituir o banco atual?</span>
    <button class="btn-link danger" data-action="confirm-restore">Confirmar</button>
    <button class="btn-link" data-action="cancel-restore">Cancelar</button>`;
  cell.querySelector('[data-action="cancel-restore"]').addEventListener("click", () => {
    viewSettings();
  });
  cell.querySelector('[data-action="confirm-restore"]').addEventListener("click", async () => {
    try {
      await api(`/api/maintenance/backups/${encodeURIComponent(backup.name)}/restore`, {
        method: "POST",
        body: JSON.stringify({ confirm: "RESTAURAR" }),
      });
      window.location.href = "/login";
    } catch (err) { toast(err.message, true); }
  });
}

async function lookupCnpj(cnpj, apply) {
  const digits = String(cnpj || "").replace(/\D/g, "");
  if (digits.length !== 14) {
    toast("CNPJ deve ter 14 dígitos", true);
    return;
  }
  try {
    const data = await api(`/api/cnpj/${digits}`);
    apply(data);
    if (data.activity_check) {
      if (data.activity_check.all_allowed === false && Array.isArray(data.activity_check.disallowed_cnaes) && data.activity_check.disallowed_cnaes.length) {
        toast(`Atenção: CNAE(s) não permitidos ao MEI (Anexo XI): ${data.activity_check.disallowed_cnaes.join(", ")}`, true);
      } else if (data.activity_check.ok) {
        toast("Dados do CNPJ carregados (atividades permitidas ao MEI)");
      }
    } else {
      toast("Dados do CNPJ carregados");
    }
  } catch (err) {
    toast(err.message, true);
  }
}

function startInlineProfileDelete(tr, profile, id) {
  if (!profile) return;
  tr.classList.add("editing");
  tr.innerHTML = `
    <td colspan="5" class="placeholder">Excluir o perfil "${esc(profile.name)}"?</td>
    <td class="cell-actions">
      <button class="btn-link danger" data-action="confirm">Excluir</button>
      <button class="btn-link" data-action="cancel">Cancelar</button>
    </td>`;
  tr.querySelector('[data-action="cancel"]').addEventListener("click", () => viewSettings());
  tr.querySelector('[data-action="confirm"]').addEventListener("click", async () => {
    if (!confirmAction(`Excluir o perfil "${profile.name}"? Isso remove o perfil e os dados vinculados.`)) {
      viewSettings();
      return;
    }
    try {
      await api(`/api/profiles/${id}`, { method: "DELETE" });
      await refreshCache();
      viewSettings();
      toast("Perfil excluído");
    } catch (err) {
      toast(err.message, true);
      viewSettings();
    }
  });
}

// ---------- vista: propósito 90 dias ----------

function purposeCalendar(cycle) {
  const start = new Date(`${cycle.start_date}T00:00:00`);
  const today = todayISO();
  const cells = [];
  for (let i = 0; i < cycle.cycle_days; i += 1) {
    const d = new Date(start);
    d.setDate(start.getDate() + i);
    const iso = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
    const slots = (cycle.checkins && cycle.checkins[iso]) || [];
    const classes = ["purpose-day"];
    if (slots.length >= 2) classes.push("complete");
    else if (slots.length) classes.push("partial");
    if (iso === today) classes.push("today");
    if (iso > today) classes.push("future");
    const label = slots.length
      ? slots.map((s) => (s === "morning" ? "manhã" : "noite")).join(" e ")
      : "sem leitura";
    cells.push(
      `<span class="${classes.join(" ")}" title="${esc(`${fmtDate(iso)} — ${label}`)}">${i + 1}</span>`
    );
  }
  return `<div class="purpose-calendar" role="list">${cells.join("")}</div>`;
}

function purposeEditForm(cycle) {
  return `
    <form id="purpose-edit-form" class="form-row purpose-form">
      <label>Meu propósito
        <textarea name="text" rows="3" maxlength="500" required>${esc(cycle.text)}</textarea>
      </label>
      <label>Por que isso importa para mim
        <textarea name="reason" rows="3" maxlength="500">${esc(cycle.reason)}</textarea>
      </label>
      <div class="form-actions"><button type="submit">Salvar propósito</button></div>
    </form>`;
}

async function viewPurpose() {
  const data = await api("/api/purpose");
  const cycle = data.cycle;

  if (!cycle) {
    app.innerHTML = `
      <h2>Propósito 90 dias</h2>
      <p class="section-caption">Escreva seu propósito definido e leia em voz alta duas vezes por dia — manhã e noite — por 90 dias. A constância faz o resto.</p>
      <form id="purpose-form" class="form-row purpose-form">
        <label>Meu propósito (o que eu quero alcançar)
          <textarea name="text" rows="3" maxlength="500" required placeholder="Ex.: construir minha reserva de emergência e viver com tranquilidade."></textarea>
        </label>
        <label>Por que isso importa para mim
          <textarea name="reason" rows="3" maxlength="500" placeholder="Ex.: quero segurança para minha família e liberdade para escolher."></textarea>
        </label>
        <div class="form-actions"><button type="submit">Começar meus 90 dias</button></div>
      </form>`;
    document.getElementById("purpose-form").addEventListener("submit", async (ev) => {
      ev.preventDefault();
      const f = ev.target;
      try {
        await api("/api/purpose", {
          method: "PUT",
          body: JSON.stringify({ text: f.text.value, reason: f.reason.value }),
        });
        toast("Propósito salvo. Comece hoje!");
        navigate();
      } catch (err) { toast(err.message, true); }
    });
    return;
  }

  const today = todayISO();
  const slots = purposeTodaySlots(cycle);
  const progress = Math.min(100, Math.round((cycle.day / cycle.cycle_days) * 100));
  const status = cycle.completed
    ? "Ciclo concluído"
    : cycle.day < 1
      ? "Ciclo começa em breve"
      : cycle.day >= cycle.cycle_days
        ? "Último dia do ciclo"
        : `Dia ${cycle.day} de ${cycle.cycle_days}`;
  const checkinButtons = cycle.slots.map((slot) => `
    <button type="button" class="purpose-checkin-btn ${slots.has(slot) ? "done" : ""}"
      data-slot="${slot}" ${cycle.completed ? "disabled" : ""}>
      ${slots.has(slot) ? "✓" : "○"} ${slot === "morning" ? "Li pela manhã" : "Li à noite"}
    </button>`).join("");

  app.innerHTML = `
    <h2>Propósito 90 dias</h2>
    <section class="purpose-hero">
      <div class="purpose-hero-head">
        <span class="purpose-status">${esc(status)}</span>
        <span class="purpose-streak">Sequência: ${cycle.streak} dia(s)</span>
      </div>
      <blockquote class="purpose-statement">${esc(cycle.text)}</blockquote>
      ${cycle.reason ? `<p class="purpose-reason">${esc(cycle.reason)}</p>` : ""}
      <div class="bar purpose-bar"><div class="bar-fill" style="width:${progress}%"></div></div>
      <p class="placeholder">${cycle.complete_days} dia(s) completo(s) · ${cycle.total_checkins} leitura(s) · ${cycle.days_left} dia(s) restante(s) · ${fmtDate(cycle.start_date)} a ${fmtDate(cycle.end_date)}</p>
      <div class="purpose-checkin">${checkinButtons}</div>
      <p class="section-caption">Leia em voz alta, com emoção, como se já tivesse alcançado. Marque aqui as duas leituras de hoje.</p>
    </section>

    <h3>Calendário de 90 dias</h3>
    <div class="purpose-legend">
      <span><i class="complete"></i> Completo</span>
      <span><i class="partial"></i> Parcial</span>
      <span><i></i> Pendente</span>
      <span><i class="today"></i> Hoje</span>
    </div>
    ${purposeCalendar(cycle)}

    <h3>Editar propósito</h3>
    ${purposeEditForm(cycle)}
    <div class="purpose-actions">
      <button type="button" class="btn-danger" id="purpose-restart">Reiniciar ciclo</button>
    </div>`;

  app.querySelectorAll(".purpose-checkin-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const slot = btn.dataset.slot;
      const wasDone = slots.has(slot);
      try {
        await togglePurposeCheckin(slot, wasDone);
        toast(wasDone ? "Check-in desfeito" : "Check-in registrado!");
        navigate();
      } catch (err) { toast(err.message, true); }
    });
  });

  document.getElementById("purpose-edit-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    try {
      await api("/api/purpose", {
        method: "PUT",
        body: JSON.stringify({ text: f.text.value, reason: f.reason.value }),
      });
      toast("Propósito atualizado!");
      navigate();
    } catch (err) { toast(err.message, true); }
  });

  document.getElementById("purpose-restart").addEventListener("click", async () => {
    if (!confirmAction("Reiniciar o ciclo hoje? O progresso e os check-ins atuais serão apagados.")) return;
    try {
      await api("/api/purpose/restart", { method: "POST" });
      toast("Novo ciclo iniciado!");
      navigate();
    } catch (err) { toast(err.message, true); }
  });
}

// ---------- rotas ----------

const routes = {
  "#/painel": viewDashboard,
  "#/proposito": viewPurpose,
  "#/contas": viewAccounts,
  "#/extrato": viewTransactions,
  "#/relatorios": viewReports,
  "#/mei": viewMei,
  "#/importar": viewImport,
  "#/config": viewSettings,
  "#/business": viewBusiness,
  "#/contatos": viewContacts,
  "#/catalogo": viewCatalog,
  "#/faturas": viewInvoices,
  "#/cartao": viewCardInvoices,
  "#/investimentos": viewInvestments,
};

// Conta, Extrato e Importar são etapas dentro do menu Movimentação.
const NAV_ALIASES = {
  "#/contas": "#/movimentacao",
  "#/extrato": "#/movimentacao",
  "#/importar": "#/movimentacao",
  "#/contatos": "#/business",
  "#/catalogo": "#/business",
  "#/faturas": "#/business",
  "#/cartao": "#/movimentacao",
};

function updateNavActive(base) {
  const target = NAV_ALIASES[base] || base;
  document.querySelectorAll("#main-nav a").forEach((link) => {
    const href = link.getAttribute("href") || "";
    link.classList.toggle("active", href === target);
  });
}

async function navigate() {
  const hash = location.hash || "#/painel";
  const base = hash.split("?")[0];
  const legacyRedirects = {
    "#/movimentacao": "#/extrato",
    "#/carcap": "#/extrato",
    "#/orcamento": "#/relatorios?secao=orcamento",
    "#/centros": "#/extrato",
    "#/favorecidos": "#/contatos",
  };
  if (legacyRedirects[base]) {
    location.replace(legacyRedirects[base]);
    return;
  }
  const handler = routes[base];
  if (!handler) {
    app.innerHTML = `<p class="placeholder">Em construção: <b>${esc(base)}</b></p>`;
    return;
  }
  try {
    await refreshCache();
    wireProfileSelect();
    updateNavActive(base);
    await handler();
    syncGridColumns(document);
    requestAnimationFrame(() => focusFirstInput(app));
  } catch (err) {
    app.innerHTML = `<p class="error">Erro: ${esc(err.message)}</p>`;
  }
}

window.addEventListener("hashchange", navigate);

const logoutBtn = document.getElementById("logout-btn");
if (logoutBtn) {
  logoutBtn.addEventListener("click", async () => {
    try { await api("/api/auth/logout", { method: "POST" }); } catch (err) { /* ignore */ }
    window.location.href = "/login";
  });
}

initTheme();
navigate();
