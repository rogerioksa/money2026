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
  const [accounts, categories, profiles, status, favorecidos, costCenters] = await Promise.all([
    api("/api/accounts"),
    api("/api/categories"),
    api("/api/profiles"),
    api("/api/auth/status"),
    api("/api/favorecidos").catch(() => []),
    api("/api/cost-centers").catch(() => []),
  ]);
  cache = {
    accounts,
    categories,
    profiles,
    profileId: status.profile_id,
    favorecidos,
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
  document.querySelectorAll('#main-nav a[href="#/mei"]').forEach((el) => {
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
    requestAnimationFrame(() => field.focus());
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
      document.querySelector('#txn-form [name="date"]')?.focus();
      return;
    }
    if (route === "#/orcamento") {
      document.querySelector('#budget-form [name="category_id"]')?.focus();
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
          <button class="btn-link" data-action="edit">Editar</button>
          <button class="btn-link danger" data-action="delete">Excluir</button>
        </td>
      </tr>`,
    )
    .join("");

  app.innerHTML = `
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
        </select>
      </label>
      <label>Limite de crédito <input name="credit_limit" value="0,00" class="num"></label>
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
    tr.querySelector('[data-action="edit"]').addEventListener("click", () => {
      startInlineAccountEdit(tr, cache.accounts.find((x) => x.id === id));
    });
    tr.querySelector('[data-action="delete"]').addEventListener("click", () => {
      startInlineAccountDelete(tr, id);
    });
  });
}

// ---------- vista: extrato ----------

function categorySelectHtml(selectedId, allowEmpty = true) {
  return `
    ${allowEmpty ? `<option value="" ${selectedId == null ? "selected" : ""}>— sem categoria —</option>` : ""}
    ${cache.categories.map((c) =>
      `<option value="${c.id}" ${c.id === selectedId ? "selected" : ""}>${esc(c.name)}</option>`
    ).join("")}
    <option value="__new__">+ Nova categoria…</option>`;
}

async function viewTransactions() {
  const params = new URLSearchParams(location.hash.split("?")[1] || "");
  const accountId = Number(params.get("conta")) || 0;
  const filters = {
    account_id: accountId || undefined,
    start: params.get("inicio") || "",
    end: params.get("fim") || "",
  };

  const query = new URLSearchParams();
  if (filters.account_id) query.set("account_id", filters.account_id);
  if (filters.start) query.set("start", filters.start);
  if (filters.end) query.set("end", filters.end);
  const txns = await api(`/api/transactions?${query}`);
  const selectedTxnIds = new Set();
  const business = currentProfile()?.kind === "business";
  const today = todayISO();
  const reconciliation = accountId
    ? await api(`/api/accounts/${accountId}/reconciliation`)
    : null;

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

  const columnCount = business ? 8 : 7;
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

  const dayGroups = [];
  const groupedByDate = new Map();
  for (const t of txns) {
    if (!groupedByDate.has(t.date)) groupedByDate.set(t.date, []);
    groupedByDate.get(t.date).push(t);
  }

  for (const [dateKey, dayTxns] of [...groupedByDate.entries()].sort((a, b) => b[0].localeCompare(a[0]))) {
    const stats = dailyStats.get(dateKey) || { movement: 0, count: 0 };
    const dayBalance = dailyClosing.get(dateKey);
    const dayClass = (dayBalance ?? stats.movement) < 0 ? "neg" : (dayBalance ?? stats.movement) > 0 ? "pos" : "muted";
    const dayLabel = accountId
      ? `Saldo do dia: <b>${fmtMinor(dayBalance ?? 0)}</b>`
      : `Movimento do dia: <b>${fmtMinor(stats.movement)}</b>`;

    const dayRows = dayTxns.map((t) => `
      <tr data-id="${t.id}">
        <td class="cell-select"><input type="checkbox" data-action="select" value="${t.id}" ${selectedTxnIds.has(t.id) ? "checked" : ""}></td>
        <td class="cell-date">${fmtDate(t.date)}${t.date > today ? ' <span class="badge future">futuro</span>' : ""}</td>
        <td class="cell-desc">${esc(t.description)}</td>
        <td class="cell-account">${esc(accountName(t.account_id))}</td>
        <td class="cell-cat">${catLabel(t)}</td>
        ${business ? `<td class="cell-doc">${t.doc_issued ? "sim" : "—"}</td>` : ""}
        <td class="num cell-amount ${t.amount < 0 ? "neg" : "pos"}">${fmtMinor(t.amount)}</td>
        <td class="cell-recon"><input type="checkbox" data-action="reconcile" ${t.reconciled ? "checked" : ""}></td>
        <td class="cell-actions">
          <button class="btn-link" data-action="edit">Editar</button>
          <button class="btn-link danger" data-action="delete">Excluir</button>
        </td>
      </tr>`).join("");

    dayGroups.push(`
      <div class="txn-day-card">
        <div class="txn-day-card-header">
          <span class="txn-day-date">${fmtDate(dateKey)}</span>
          <span class="txn-day-total ${dayClass}">${dayLabel}</span>
          <span class="txn-day-count">${stats.count} lançamento(s)</span>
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
      </div>`);
  }

  const bulkBar = `
    <div class="form-row form-flex" style="margin:8px 0;">
      <button type="button" id="bulk-delete-btn" class="btn-link danger" disabled>Excluir selecionados</button>
      <button type="button" id="bulk-reconcile-btn" class="btn-link" disabled>Conciliar selecionados</button>
      <button type="button" id="bulk-unreconcile-btn" class="btn-link" disabled>Desconciliar selecionados</button>
      <label>Categoria em massa
        <select id="bulk-category">${categorySelectHtml(null)}</select>
      </label>
      <button type="button" id="bulk-category-btn" class="btn-link" disabled>Aplicar categoria</button>
    </div>`;
  const rows = dayGroups.length ? `${bulkBar}<div class="txn-day-list">${dayGroups.join("")}</div>` : '<div class="placeholder">Sem transações.</div>';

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
      </div>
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
    </div>` : "";

  const currentTxns = txns.filter((t) => t.date <= today);
  const futureTxns = txns.filter((t) => t.date > today);
  const movementTotal = currentTxns.reduce((sum, t) => sum + signedMovement(t), 0);
  const futureTotal = futureTxns.reduce((sum, t) => sum + signedMovement(t), 0);
  const finalBalance = accountId
    ? (reconciliation?.balance || 0)
    : cache.accounts.reduce((sum, a) => sum + (a.balance || 0), 0);

  app.innerHTML = `
    <h2>Extrato</h2>
    <form id="filter-form" class="form-row form-flex">
      <label>Conta
        <select name="account_id">
          <option value="">Todas</option>
          ${selectOptions(cache.accounts, accountId)}
        </select>
      </label>
      <label>De <input type="date" name="start" value="${esc(filters.start)}"></label>
      <label>Até <input type="date" name="end" value="${esc(filters.end)}"></label>
      <button type="submit">Filtrar</button>
    </form>
    ${reconBanner}
    <div class="txn-scroll">
      ${rows}
    </div>
    <div class="txn-footer">
      <div class="txn-balance">
        ${accountId ? "Saldo até hoje" : "Total filtrado até hoje"}: <b>${fmtMinor(finalBalance)}</b>
        <span class="txn-balance-detail">
          movimentos até hoje ${fmtMinor(movementTotal)}
        </span>
        ${futureTxns.length ? `<span class="txn-future">Lançamentos futuros:
          <b>${fmtMinor(futureTotal)}</b> (${futureTxns.length})</span>` : ""}
      </div>
      <form id="txn-form" class="form-row form-flex txn-form-new">
        <label title="Data do lançamento">Data <input type="date" name="date" value="${todayISO()}" required></label>
        <label title="Descrição livre (opcional)">Descrição <input name="description" maxlength="240" list="txn-description-options"></label>
        <label title="Conta de origem/destino">Conta <select name="account_id" required>${selectOptions(cache.accounts, accountId)}</select></label>
        <label title="Categoria da despesa/receita (vazio = pendente de categorização)">Categoria <select name="category_id">${categorySelectHtml(null)}</select></label>
        <label title="Centro de custo para relatórios">Centro de custo <select name="cost_center_id">${selectOptions(cache.costCenters || [])}</select></label>
        <label title="Negativo para saída, positivo para entrada">Valor (saída com "-") <input name="amount" placeholder="-50,00" class="num" required></label>
        ${business ? '<label class="check" title="Documento fiscal emitido (venda para PJ)"><input type="checkbox" name="doc_issued"> NF emitida</label>' : ""}
        <button type="submit">Lançar</button>
      </form>
      <datalist id="txn-description-options"></datalist>
    </div>`;

  document.getElementById("filter-form").addEventListener("submit", (ev) => {
    ev.preventDefault();
    const form = ev.target;
    const p = new URLSearchParams();
    if (form.account_id.value) p.set("conta", form.account_id.value);
    if (form.start.value) p.set("inicio", form.start.value);
    if (form.end.value) p.set("fim", form.end.value);
    location.hash = `#/extrato?${p}`;
  });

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

  wireCategorySelect(document.getElementById("txn-form").category_id);

  focusFirstInput(document.getElementById("txn-form"));

  document.getElementById("txn-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const form = ev.target;
    const amount = parseBRL(form.amount.value);
    if (amount === null) { toast("Valor inválido", true); return; }
    setSubmitState(form, true, "Lançando");
    try {
      await api("/api/transactions", {
        method: "POST",
        body: JSON.stringify({
          date: form.date.value,
          description: form.description.value,
          account_id: Number(form.account_id.value),
          category_id: form.category_id.value ? Number(form.category_id.value) : null,
          cost_center_id: form.cost_center_id.value ? Number(form.cost_center_id.value) : null,
          amount,
          doc_issued: business ? form.doc_issued.checked : false,
        }),
      });
      await refreshCache();
      navigate();
      try { localStorage.removeItem("money99:txn-draft"); } catch (e) {}
      toast("Lançado!");
    } catch (err) {
      toast(err.message, true);
    } finally {
      setSubmitState(form, false, "Lançando");
      focusFirstInput(document.getElementById("txn-form"));
    }
  });

  // Autosave de rascunho do lançamento
  const form = document.getElementById("txn-form");
  const DRAFT_KEY = "money99:txn-draft";
  const saveDraft = () => {
    try {
      localStorage.setItem(DRAFT_KEY, JSON.stringify({
        date: form.date.value,
        description: form.description.value,
        account_id: form.account_id.value,
        category_id: form.category_id.value,
        cost_center_id: form.cost_center_id.value,
        amount: form.amount.value,
        doc_issued: business && form.doc_issued ? form.doc_issued.checked : false,
      }));
    } catch (e) {}
  };
  form.addEventListener("input", saveDraft);

  // Auto-vinculo de categoria/centro de custo pela descricao
  const descInput = form.querySelector('[name="description"]');
  wireDescriptionAutocomplete(descInput, "txn-description-options");
  if (descInput) {
    let suggestTimer = null;
    descInput.addEventListener("input", () => {
      clearTimeout(suggestTimer);
      suggestTimer = setTimeout(async () => {
        const desc = descInput.value.trim();
        if (!desc) return;
        const catSel = form.querySelector('[name="category_id"]');
        const ccSel = form.querySelector('[name="cost_center_id"]');
        try {
          const res = await api(`/api/transactions/suggest-link?description=${encodeURIComponent(desc)}`);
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
      if (d.date) form.date.value = d.date;
      if (d.description) form.description.value = d.description;
      if (d.account_id) form.account_id.value = d.account_id;
      if (d.category_id !== undefined && d.category_id !== null && d.category_id !== "")
        form.category_id.value = d.category_id;
      if (d.cost_center_id !== undefined && d.cost_center_id !== null && d.cost_center_id !== "")
        form.cost_center_id.value = d.cost_center_id;
      if (d.amount) form.amount.value = d.amount;
      if (business && form.doc_issued && d.doc_issued) form.doc_issued.checked = !!d.doc_issued;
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
    tr.querySelector('[data-action="edit"]').addEventListener("click", () => {
      startInlineEdit(tr, txns.find((t) => t.id === id));
    });
    tr.querySelector('[data-action="delete"]').addEventListener("click", () => {
      startInlineTxnDelete(tr, id);
    });
    tr.querySelector('[data-action="reconcile"]').addEventListener("change", async (ev) => {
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
  });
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
      const undo = txn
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
    <td class="cell-desc"><input data-field="description" maxlength="240" list="txn-description-options" value="${esc(txn.description)}"></td>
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
    "txn-description-options"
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

// ---------- vista: orçamento ----------

async function viewBudget() {
  const params = new URLSearchParams(location.hash.split("?")[1] || "");
  const now = new Date();
  const year = Number(params.get("ano")) || now.getFullYear();
  const month = Number(params.get("mes")) || now.getMonth() + 1;

  const rows = await api(`/api/budgets?year=${year}&month=${month}`);
  const alerts = await api(`/api/budgets/alerts?year=${year}&month=${month}`).catch(() => ({ monthly: [], annual: [] }));
  const annualRows = await api(`/api/budgets?year=${year}`).catch(() => []);
  const accountRows = await api(`/api/budgets/accounts?year=${year}&month=${month}`).catch(() => []);
  const netWorth = await api("/api/reports/net-worth").catch(() => ({ total: 0 }));
  const forecast = await api("/api/reports/forecast?months=6").catch(() => []);
  const expenseCats = cache.categories.filter((c) => c.kind === "expense");

  const monthNames = ["jan", "fev", "mar", "abr", "mai", "jun",
    "jul", "ago", "set", "out", "nov", "dez"];

  const monthlyAlertIds = new Set((alerts.monthly || []).map((a) => a.category_id));
  const body = rows.map((r) => {
    const pct = r.planned > 0 ? Math.min(100, Math.trunc((r.actual * 100) / r.planned)) : 0;
    const over = r.planned > 0 && r.actual > r.planned;
    const status = monthlyAlertIds.has(r.category_id) ? "Estouro mensal" : (pct >= 80 ? "Atenção" : "OK");
    return `
      <tr data-cat="${r.category_id}">
        <td>${esc(r.category)}</td>
        <td class="num">${fmtMinor(r.annual_planned || 0)}</td>
        <td class="num">${fmtMinor(r.planned)}</td>
        <td class="num">${fmtMinor(r.actual)}</td>
        <td class="num ${r.remaining < 0 ? "neg" : "pos"}">${fmtMinor(r.remaining)}</td>
        <td class="bar-cell">
          <div class="bar"><div class="bar-fill ${over ? "over" : ""}" style="width:${pct}%"></div></div>
          <span class="muted">${esc(status)}</span>
        </td>
        <td class="cell-actions">
          <button class="btn-link" data-action="edit">Editar</button>
        </td>
      </tr>`;
  }).join("");

  app.innerHTML = `
    <h2>Orçamento — ${monthNames[month - 1]}/${year}</h2>
    <form id="budget-nav" class="form-row form-flex">
      <label>Ano <input type="number" name="year" value="${year}" min="2000" max="2200"></label>
      <label>Mês
        <select name="month">
          ${monthNames
            .map((m, i) => `<option value="${i + 1}" ${i + 1 === month ? "selected" : ""}>${m}</option>`)
            .join("")}
        </select>
      </label>
      <button type="submit">Ver</button>
    </form>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Categoria</th><th class="num">Anual</th><th class="num">Mensal</th><th class="num">Realizado</th>
          <th class="num">Saldo</th><th></th><th></th></tr></thead>
        <tbody>${body || '<tr><td colspan="7" class="placeholder">Sem orçamento ou gastos neste mês.</td></tr>'}</tbody>
      </table>
    </div>
    <h3>Definir orçamento anual</h3>
    <form id="budget-form" class="form-row form-flex">
      <label>Categoria <select name="category_id">${selectOptions(expenseCats)}</select></label>
      <label>Valor anual <input name="annual_planned" value="0,00" class="num"></label>
      <button type="submit">Salvar</button>
    </form>
    <h3>Visão anual por categoria</h3>
    <div id="annual-budget"></div>`;

  const annualBody = annualRows.map((r) => `
    <tr>
      <td>${esc(r.category)}</td>
      <td class="num">${fmtMinor(r.annual_planned)}</td>
      <td class="num">${fmtMinor(r.annual_actual)}</td>
      <td class="num ${r.annual_remaining < 0 ? "neg" : "pos"}">${fmtMinor(r.annual_remaining)}</td>
    </tr>`).join("");
  const annualContainer = document.getElementById("annual-budget");
  if (annualContainer) {
    annualContainer.innerHTML = `
      <div class="table-wrap">
        <table class="grid">
          <thead><tr><th>Categoria</th><th class="num">Planejado</th><th class="num">Realizado</th>
            <th class="num">Saldo</th></tr></thead>
          <tbody>${annualBody || '<tr><td colspan="4" class="placeholder">Sem orçamento anual.</td></tr>'}</tbody>
        </table>
      </div>`;
  }
  const accountBody = accountRows.map((r) => `
    <tr>
      <td>${esc(r.account)}</td>
      <td class="num">${fmtMinor(r.actual)}</td>
    </tr>`).join("");
  const accountContainer = document.createElement("div");
  accountContainer.innerHTML = `
    <h3>Gastos por conta (mês)</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Conta</th><th class="num">Realizado</th></tr></thead>
        <tbody>${accountBody || '<tr><td colspan="2" class="placeholder">Sem gastos no período — categorize lançamentos para aparecer aqui.</td></tr>'}</tbody>
      </table>
    </div>`;
  const annualContainerEl = document.getElementById("annual-budget");
  if (annualContainerEl && annualContainerEl.parentNode) {
    annualContainerEl.parentNode.insertBefore(accountContainer, annualContainerEl);
  }

  // Painel de decisão
  const monthlyExpenses = rows.reduce((s, r) => s + (r.actual || 0), 0);
  const avgExpense = monthlyExpenses > 0 ? monthlyExpenses : 1;
  const coverage = netWorth.total > 0 ? (netWorth.total / avgExpense).toFixed(1) : "0.0";
  const runway = coverage;
  const worstCase = forecast.map((f) => {
    const total = netWorth.total || 0;
    const diff = f.projected_balance - total;
    return { month: f.month, balance: total + Math.trunc((diff * 4) / 5) };
  });
  const cutSuggestions = rows
    .filter((r) => r.planned > 0 && r.actual > r.planned)
    .sort((a, b) => (b.actual - b.planned) - (a.actual - a.planned))
    .slice(0, 5);
  const cutHtml = cutSuggestions.length
    ? cutSuggestions.map((r) => `<li>${esc(r.category)} — excesso ${fmtMinor(r.actual - r.planned)}</li>`).join("")
    : "<li>Sem estouros no mês.</li>";
  const decisionContainer = document.createElement("div");
  decisionContainer.innerHTML = `
    <h3>Painel de decisão (corte de orçamento / reserva)</h3>
    <div class="report-grid">
      <section>
        <p><b>Cobertura de caixa:</b> ${coverage} meses de despesa</p>
        <p><b>Runway:</b> ${runway} meses</p>
        <p><b>Gasto do mês:</b> ${fmtMinor(monthlyExpenses)}</p>
        <p><b>Saldo atual:</b> ${fmtMinor(netWorth.total || 0)}</p>
      </section>
      <section>
        <p><b>Cenário base (6 meses):</b></p>
        <ul>${forecast.slice(0, 6).map((f) => `<li>${esc(f.month)}: ${fmtMinor(f.projected_balance)}</li>`).join("")}</ul>
        <p><b>Cenário conservador:</b></p>
        <ul>${worstCase.slice(0, 6).map((f) => `<li>${esc(f.month)}: ${fmtMinor(f.balance)}</li>`).join("")}</ul>
      </section>
    </div>
    <h4>Cortes sugeridos</h4>
    <ul>${cutHtml}</ul>`;
  const annualEl = document.getElementById("annual-budget");
  if (annualEl && annualEl.parentNode) {
    annualEl.parentNode.insertBefore(decisionContainer, annualEl);
  }

  if (alerts.monthly && alerts.monthly.length) {
    toast(`Orçamento: ${alerts.monthly.length} categoria(s) estouraram no mês.`, true);
  }

  document.getElementById("budget-nav").addEventListener("submit", (ev) => {
    ev.preventDefault();
    const f = ev.target;
    location.hash = `#/orcamento?ano=${f.year.value}&mes=${f.month.value}`;
  });

  focusFirstInput(document.getElementById("budget-form"));

  document.getElementById("budget-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    const annualPlanned = parseBRL(f.annual_planned.value);
    if (annualPlanned === null || annualPlanned < 0) { toast("Valor inválido", true); return; }
    try {
      await api("/api/budgets", {
        method: "PUT",
        body: JSON.stringify({
          year, category_id: Number(f.category_id.value), annual_planned: annualPlanned,
        }),
      });
      navigate();
      toast("Orçamento anual salvo!");
    } catch (err) { toast(err.message, true); }
  });

  app.querySelectorAll("tr[data-cat]").forEach((tr) => {
    const id = Number(tr.dataset.cat);
    tr.querySelector('[data-action="edit"]').addEventListener("click", () => {
      startInlineBudgetEdit(tr, rows.find((r) => r.category_id === id), year, month);
    });
  });
}

function startInlineBudgetEdit(tr, row, year, month) {
  if (!row) { navigate(); return; }
  tr.classList.add("editing");
  tr.innerHTML = `
    <td>${esc(row.category)}</td>
    <td class="num"><input data-field="annual_planned" class="num" value="${fmtMinor(row.annual_planned || 0)}"></td>
    <td class="num">${fmtMinor(row.planned)}</td>
    <td class="num">${fmtMinor(row.actual)}</td>
    <td class="num ${row.remaining < 0 ? "neg" : "pos"}">${fmtMinor(row.remaining)}</td>
    <td class="bar-cell"></td>
    <td class="cell-actions">
      <button class="btn-link" data-action="save" title="Ctrl+Enter salva · Esc cancela">Salvar</button>
      <button class="btn-link" data-action="cancel" title="Esc cancela">Cancelar</button>
    </td>`;
  focusFirstInput(tr);
  tr.querySelector('[data-action="cancel"]').addEventListener("click", () => navigate());
  tr.querySelector('[data-action="save"]').addEventListener("click", async () => {
    const annualPlanned = parseBRL(tr.querySelector('[data-field="annual_planned"]').value);
    if (annualPlanned === null || annualPlanned < 0) { toast("Valor inválido", true); return; }
    try {
      await api("/api/budgets", {
        method: "PUT",
        body: JSON.stringify({ year, category_id: row.category_id, annual_planned: annualPlanned }),
      });
      await navigate();
      toast("Orçamento anual salvo!");
    } catch (err) { toast(err.message, true); }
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
  const pad = (n) => String(n).padStart(2, "0");
  const start = `${year}-${pad(month)}-01`;
  const end = `${year}-${pad(month)}-31`;
  const monthLabel = `${monthNames[month - 1]}/${year}`;

  const [data, budgetAlerts, monthTxns, spending, forecast, purposeData] = await Promise.all([
    api(`/api/reports/dashboard?year=${year}&month=${month}`),
    api(`/api/budgets/alerts?year=${year}&month=${month}`).catch(() => ({ monthly: [], annual: [] })),
    api(`/api/transactions?start=${start}&end=${end}`).catch(() => []),
    api(`/api/reports/spending?start=${start}&end=${end}`).catch(() => []),
    api("/api/reports/forecast?months=3").catch(() => []),
    api("/api/purpose").catch(() => ({ cycle: null })),
  ]);

  const flow = data.flow;
  const titles = data.titles;
  const future = data.future;
  const credit = data.credit;
  const purposeCycle = purposeData.cycle;

  const accountRows = data.accounts.map((a) => `
    <tr>
      <td>${esc(a.name)}</td>
      <td>${esc(accountTypeLabel(a.type))}</td>
      <td class="num ${a.balance < 0 ? "neg" : ""}">${fmtMinor(a.balance)}</td>
      <td class="num ${a.future < 0 ? "neg" : a.future > 0 ? "pos" : "muted"}"
          title="Lançamentos futuros">${a.future ? fmtMinor(a.future) : "—"}</td>
      <td class="num">${a.credit_limit > 0 ? fmtMinor(a.credit_limit) : "—"}</td>
      <td class="num ${a.available < 0 ? "neg" : ""}">${fmtMinor(a.available)}</td>
    </tr>`).join("");

  const creditPct = credit.used_pct || 0;

  const recentTxns = [...monthTxns].sort((a, b) => (b.date || "").localeCompare(a.date || "")).slice(0, 8);
  const recentRows = recentTxns.map((t) => `
    <tr>
      <td>${fmtDate(t.date)}</td>
      <td>${esc(t.description || "—")}</td>
      <td class="num ${t.amount < 0 ? "neg" : "pos"}">${fmtMinor(t.amount)}</td>
    </tr>`).join("");

  const topCats = spending.slice(0, 5);
  const topRows = topCats.map((c) => `
    <tr><td>${esc(c.category)}</td><td class="num">${fmtMinor(c.total)}</td></tr>`).join("");

  const forecastRows = forecast.map((f) => `
    <tr><td>${esc(f.month)}</td><td class="num">${fmtMinor(f.projected_balance)}</td></tr>`).join("");

  const budgetAlertRows = (budgetAlerts.monthly || []).map((a) => `
    <li>${esc(a.category)} — realizado ${fmtMinor(a.actual)} de ${fmtMinor(a.planned)}</li>`).join("");

  const resultHint = (flow.prev_income || flow.prev_expense)
    ? `vs. ${fmtMinor(flow.prev_result)} no mês anterior`
    : "sem movimento no mês anterior";
  const savingsHint = flow.savings_rate == null
    ? "sem receitas no mês"
    : `${fmtMinor(flow.result)} ficaram no caixa`;
  const payableHint = titles.payable_count
    ? `${titles.payable_count} em aberto${titles.overdue_count ? ` · ${titles.overdue_count} vencido(s)` : ""}`
    : "nenhum em aberto";
  const receivableHint = titles.receivable_count
    ? `${titles.receivable_count} em aberto`
    : "nenhum em aberto";
  const futureHint = future.count
    ? `${future.count} lançamento(s) agendado(s)`
    : "nenhum agendado";
  const creditUsedHint = credit.limit_total > 0
    ? `${creditPct}% de ${fmtMinor(credit.limit_total)}`
    : "sem limite cadastrado";
  const increaseRows = (data.category_increases || []).slice(0, 5).map((row) => `
    <tr>
      <td>${esc(row.category)}</td>
      <td class="num">${fmtMinor(row.previous)}</td>
      <td class="num">${fmtMinor(row.current)}</td>
      <td class="num neg">+${row.change}%</td>
    </tr>`).join("");

  app.innerHTML = `
    <h2>Painel</h2>
    <form id="dash-nav" class="form-row form-flex">
      <label>Ano <input type="number" name="year" value="${year}" min="2000" max="2200"></label>
      <label>Mês
        <select name="month">
          ${monthNames.map((m, i) => `<option value="${i + 1}" ${i + 1 === month ? "selected" : ""}>${m}</option>`).join("")}
        </select>
      </label>
      <button type="submit">Ver</button>
    </form>

    <h3>Resumo do mês — ${monthLabel}</h3>
    <div class="cards">
      ${dashCard("Receitas do mês", fmtMinor(flow.income), "pos", dashChangeHint(flow.income_change))}
      ${dashCard("Despesas do mês", fmtMinor(flow.expense), "neg", dashChangeHint(flow.expense_change))}
      ${dashCard("Resultado do mês", fmtMinor(flow.result), flow.result < 0 ? "neg" : "pos", resultHint)}
      ${dashCard("Taxa de poupança", flow.savings_rate == null ? "—" : `${flow.savings_rate}%`, flow.savings_rate != null && flow.savings_rate < 0 ? "neg" : "pos", savingsHint)}
    </div>

    <h3>Posição atual</h3>
    <div class="cards">
      ${dashCard("Saldo em contas", fmtMinor(data.assets_total), data.assets_total < 0 ? "neg" : "pos", "disponível até hoje")}
      ${dashCard("Patrimônio líquido", fmtMinor(data.net_worth), data.net_worth < 0 ? "neg" : "pos", "saldo em contas menos crédito usado")}
      ${dashCard("Crédito utilizado", fmtMinor(credit.used_total), "neg", creditUsedHint)}
      ${dashCard("Crédito disponível", fmtMinor(credit.available_total), credit.available_total < 0 ? "neg" : "pos", "saldo + limite das contas")}
      ${dashCard("Títulos a pagar", fmtMinor(titles.payable_open), titles.payable_count ? "neg" : "", payableHint)}
      ${dashCard("Títulos a receber", fmtMinor(titles.receivable_open), titles.receivable_open > 0 ? "pos" : "", receivableHint)}
      ${dashCard("Lançamentos futuros", fmtMinor(future.net), future.net < 0 ? "neg" : future.net > 0 ? "pos" : "", futureHint)}
    </div>

    <h3>Propósito 90 dias</h3>
    <div class="cards">${renderPurposeCard(purposeCycle)}</div>

    <h3>Uso do limite de crédito</h3>
    ${credit.limit_total > 0
      ? `<div class="bar credit-bar"><div class="bar-fill ${creditPct >= 90 ? "over" : ""}" style="width:${Math.min(100, creditPct)}%"></div></div>
    <p class="placeholder">${creditPct}% do limite total utilizado (${fmtMinor(credit.used_total)} de ${fmtMinor(credit.limit_total)}).</p>`
      : '<p class="placeholder">Nenhuma conta com limite de crédito cadastrado.</p>'}

    <h3>Sugestões</h3>
    ${renderSuggestions(data.suggestions)}

    <div class="report-grid">
      <section>
        <h3>Alertas de orçamento (${monthLabel})</h3>
        ${budgetAlertRows ? `<ul>${budgetAlertRows}</ul>` : '<p class="placeholder">Sem estouros no mês.</p>'}
      </section>
      <section>
        <h3>Títulos vencidos/vencendo</h3>
        <p class="${titles.overdue_count ? "neg" : "placeholder"}">
          Vencidos: ${titles.overdue_count} — ${fmtMinor(titles.overdue_amount)}
        </p>
        <p class="placeholder">
          Vencendo em 7 dias: ${titles.upcoming_count} — ${fmtMinor(titles.upcoming_amount)}
        </p>
      </section>
    </div>

    <h3>Gastos em alta vs. mês anterior</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead>
          <tr>
            <th>Categoria</th>
            <th class="num">Mês anterior</th>
            <th class="num">Este mês</th>
            <th class="num">Variação</th>
          </tr>
        </thead>
        <tbody>${increaseRows || '<tr><td colspan="4" class="placeholder">Sem aumentos relevantes de gastos.</td></tr>'}</tbody>
      </table>
    </div>

    <h3>Top despesas do mês</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Categoria</th><th class="num">Total</th></tr></thead>
        <tbody>${topRows || '<tr><td colspan="2" class="placeholder">Sem despesas.</td></tr>'}</tbody>
      </table>
    </div>

    <h3>Últimas movimentações</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Data</th><th>Descrição</th><th class="num">Valor</th></tr></thead>
        <tbody>${recentRows || '<tr><td colspan="3" class="placeholder">Sem movimentos no período — ajuste os filtros ou lance uma transação.</td></tr>'}</tbody>
      </table>
    </div>

    <h3>Projeção de saldo (3 meses)</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Mês</th><th class="num">Saldo projetado</th></tr></thead>
        <tbody>${forecastRows || '<tr><td colspan="2" class="placeholder">Sem projeção.</td></tr>'}</tbody>
      </table>
    </div>

    <h3>Saldos das contas</h3>
    <table class="grid">
      <thead><tr><th>Conta</th><th>Tipo</th><th class="num">Saldo</th>
        <th class="num" title="Lançamentos futuros">Futuros</th>
        <th class="num">Limite</th><th class="num">Disponível</th></tr></thead>
      <tbody>${accountRows || '<tr><td colspan="6" class="placeholder">Sem contas ainda — cadastre a primeira em "Contas".</td></tr>'}</tbody>
    </table>`;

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

  const [spending, worth, flow, forecast, dre, byCc, delinquency, byAccount] = await Promise.all([
    api(`/api/reports/spending?start=${start}&end=${end}`),
    api("/api/reports/net-worth"),
    api(`/api/reports/cash-flow?start=${start}&end=${end}`),
    api("/api/reports/forecast?months=12"),
    api(`/api/reports/income-statement?start=${start}&end=${end}`),
    api(`/api/reports/by-cost-center?start=${start}&end=${end}`),
    api("/api/reports/delinquency").catch(() => []),
    api(`/api/reports/by-account?start=${start}&end=${end}`).catch(() => []),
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
  const delinquencyRows = delinquency.map((r) => `
    <tr><td>${esc(r.favorecido)}</td><td class="num">${r.count}</td><td class="num neg">${fmtMinor(r.total)}</td></tr>`).join("");
  const accountRowsReport = byAccount.map((r) => `
    <tr><td>${esc(r.account)}</td><td class="num ${r.total < 0 ? "neg" : "pos"}">${fmtMinor(r.total)}</td></tr>`).join("");

  app.innerHTML = `
    <h2>Relatórios — ${year}</h2>
    <form id="rep-nav" class="form-row form-flex">
      <label>Ano <input type="number" name="year" value="${year}" min="2000" max="2200"></label>
      <button type="submit">Ver</button>
      <button type="button" id="rep-pdf">Gerar PDF</button>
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

    <h3>Projeção de fluxo de caixa (12 meses)</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Mês</th><th class="num">Entradas</th><th class="num">Saídas</th>
          <th class="num">Saldo do mês</th><th class="num">Saldo projetado</th></tr></thead>
        <tbody>${forecastRows || '<tr><td colspan="5" class="placeholder">Sem projeção.</td></tr>'}</tbody>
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

    <h3>Inadimplência por favorecido</h3>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Favorecido</th><th class="num">Títulos</th><th class="num">Total vencido</th></tr></thead>
        <tbody>${delinquencyRows || '<tr><td colspan="3" class="placeholder">Sem inadimplência.</td></tr>'}</tbody>
      </table>
    </div>
    <canvas id="bars" width="800" height="180"></canvas>`;

  document.getElementById("rep-nav").addEventListener("submit", (ev) => {
    ev.preventDefault();
    location.hash = `#/relatorios?ano=${ev.target.year.value}`;
  });

  document.getElementById("rep-pdf").addEventListener("click", () => {
    openReport(`/reports/print?year=${year}`);
  });

  drawPie(document.getElementById("pie"), spending);
  drawBars(document.getElementById("bars"), spending);
}

// ---------- vista: centros de custo ----------
async function viewCostCenters() {
  const items = await api("/api/cost-centers");
  const rows = items.map((c) => `
    <tr data-id="${c.id}">
      <td>${esc(c.name)}</td>
      <td>${c.active ? "Ativo" : "Inativo"}</td>
      <td class="cell-actions">
        <button class="btn-link danger" data-action="delete">Excluir</button>
      </td>
    </tr>`).join("");

  app.innerHTML = `
    <h2>Centros de custo</h2>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Nome</th><th>Status</th><th></th></tr></thead>
        <tbody>${rows || '<tr><td colspan="3" class="placeholder">Sem centros de custo ainda — crie em "Centros de custo".</td></tr>'}</tbody>
      </table>
    </div>
    <h3>Novo centro de custo</h3>
    <form id="cc-form" class="form-row form-flex">
      <label>Nome <input name="name" required maxlength="120"></label>
      <button type="submit">Salvar</button>
    </form>`;

  document.getElementById("cc-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    try {
      await api("/api/cost-centers", {
        method: "POST",
        body: JSON.stringify({ name: f.name.value }),
      });
      navigate();
      toast("Centro de custo salvo!");
    } catch (err) { toast(err.message, true); }
  });

  app.querySelectorAll("tr[data-id]").forEach((tr) => {
    const id = Number(tr.dataset.id);
    tr.querySelector('[data-action="delete"]').addEventListener("click", async () => {
      if (!window.confirm("Excluir centro de custo?")) return;
      try {
        await api(`/api/cost-centers/${id}`, { method: "DELETE" });
        navigate();
        toast("Centro de custo excluído");
      } catch (err) { toast(err.message, true); }
    });
  });
}

// ---------- vista: favorecidos ----------
async function viewFavorecidos() {
  const items = await api("/api/favorecidos");
  const rows = items.map((f) => `
    <tr data-id="${f.id}">
      <td>${esc(f.name)}</td>
      <td>${esc(f.kind)}</td>
      <td>${esc(f.document || "—")}</td>
      <td>${esc(f.phone || "—")}</td>
      <td>${f.active ? "Ativo" : "Inativo"}</td>
      <td class="cell-actions">
        <button class="btn-link danger" data-action="delete">Excluir</button>
      </td>
    </tr>`).join("");

  app.innerHTML = `
    <h2>Favorecidos (clientes/fornecedores)</h2>
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Nome</th><th>Tipo</th><th>Documento</th><th>Telefone</th>
          <th>Status</th><th></th></tr></thead>
        <tbody>${rows || '<tr><td colspan="6" class="placeholder">Sem favorecidos ainda — cadastre clientes/fornecedores em "Favorecidos".</td></tr>'}</tbody>
      </table>
    </div>
    <h3>Novo favorecido</h3>
    <form id="fav-form" class="form-row form-flex">
      <label>Nome <input name="name" required maxlength="160"></label>
      <label>Tipo
        <select name="kind">
          <option value="supplier">Fornecedor</option>
          <option value="customer">Cliente</option>
          <option value="both">Ambos</option>
        </select>
      </label>
      <label>Documento <input name="document" maxlength="20"></label>
      <label>Telefone <input name="phone" maxlength="40"></label>
      <label>E-mail <input name="email" maxlength="160"></label>
      <button type="submit">Salvar</button>
    </form>`;

  document.getElementById("fav-form").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    try {
      await api("/api/favorecidos", {
        method: "POST",
        body: JSON.stringify({
          name: f.name.value,
          kind: f.kind.value,
          document: f.document.value,
          phone: f.phone.value,
          email: f.email.value,
        }),
      });
      navigate();
      toast("Favorecido salvo!");
    } catch (err) { toast(err.message, true); }
  });

  app.querySelectorAll("tr[data-id]").forEach((tr) => {
    const id = Number(tr.dataset.id);
    tr.querySelector('[data-action="delete"]').addEventListener("click", async () => {
      if (!window.confirm("Excluir favorecido?")) return;
      try {
        await api(`/api/favorecidos/${id}`, { method: "DELETE" });
        navigate();
        toast("Favorecido excluído");
      } catch (err) { toast(err.message, true); }
    });
  });
}

// ---------- vista: CAR/CAP ----------
async function viewTitles() {
  const typeFilter = "all";
  const statusFilter = "all";
  const alerts = await api("/api/titles/alerts").catch(() => ({ overdue: [], upcoming: [] }));
  const items = await api("/api/titles");
  const rows = items.map((t) => `
    <tr data-id="${t.id}">
      <td>${t.type === "receivable" ? "A receber" : "A pagar"}</td>
      <td>${esc(t.description)}</td>
      <td>${esc(t.favorecido || "—")}</td>
      <td>${fmtDate(t.due_date)}</td>
      <td class="num">${fmtMinor(t.amount)}</td>
      <td class="${t.status === "paid" ? "pos" : t.status === "cancelled" ? "muted" : (t.due_date < new Date().toISOString().slice(0,10) ? "neg" : "")}">${esc(t.status)}${t.status === "partial" ? ` (${fmtMinor(t.paid_amount)}/${fmtMinor(t.amount)})` : ""}</td>
      <td class="cell-actions">
        ${t.status === "open" ? '<button class="btn-link" data-action="pay">Pagar</button>' : ""}
        <button class="btn-link" data-action="edit">Editar</button>
        <button class="btn-link danger" data-action="delete">Excluir</button>
      </td>
    </tr>`).join("");

  app.innerHTML = `
    <h2>Contas a pagar e a receber</h2>
    ${alerts.overdue.length ? `<p class="error">Títulos vencidos: ${alerts.overdue.length}</p>` : ""}
    ${alerts.upcoming.length ? `<p class="placeholder">Vencendo em 7 dias: ${alerts.upcoming.length}</p>` : ""}
    <div class="table-wrap">
      <table class="grid">
        <thead><tr><th>Tipo</th><th>Descrição</th><th>Favorecido</th><th>Vencimento</th>
          <th class="num">Valor</th><th>Status</th><th></th></tr></thead>
        <tbody>${rows || '<tr><td colspan="7" class="placeholder">Sem títulos.</td></tr>'}</tbody>
      </table>
    </div>
    <h3>Novo título</h3>
    <form id="title-form" class="form-row form-flex">
      <label>Tipo
        <select name="type">
          <option value="payable">A pagar</option>
          <option value="receivable">A receber</option>
        </select>
      </label>
      <label>Descrição <input name="description" required maxlength="240" list="title-description-options"></label>
      <label>Favorecido
        <select name="favorecido_id">
          <option value="">(nenhum)</option>
          ${ (cache.favorecidos || []).map((f) => `<option value="${f.id}">${esc(f.name)}</option>`).join("") }
        </select>
      </label>
      <label>Categoria (opcional)
        <select name="category_id">
          <option value="">(nenhuma)</option>
          ${ (cache.categories || []).map((c) => `<option value="${c.id}">${esc(c.name)}</option>`).join("") }
        </select>
      </label>
      <label>Centro de custo (opcional)
        <select name="cost_center_id">
          <option value="">(nenhum)</option>
          ${ (cache.costCenters || []).map((c) => `<option value="${c.id}">${esc(c.name)}</option>`).join("") }
        </select>
      </label>
      <label>Vencimento <input type="date" name="due_date" required></label>
      <label>Valor <input name="amount" class="num" value="0,00" required></label>
      <label>Conta (opcional)
        <select name="account_id">${selectOptions(cache.accounts)}</select>
      </label>
      <button type="submit">Salvar</button>
    </form>
    <datalist id="title-description-options"></datalist>`;

  const titleForm = document.getElementById("title-form");
  const titleDesc = titleForm.querySelector('[name="description"]');
  wireDescriptionAutocomplete(titleDesc, "title-description-options");
  if (titleDesc) {
    let t = null;
    titleDesc.addEventListener("input", () => {
      clearTimeout(t);
      t = setTimeout(async () => {
        const desc = titleDesc.value.trim();
        if (!desc) return;
        const favSel = titleForm.querySelector('[name="favorecido_id"]');
        const catSel = titleForm.querySelector('[name="category_id"]');
        const ccSel = titleForm.querySelector('[name="cost_center_id"]');
        try {
          const res = await api(`/api/titles/suggest-link?description=${encodeURIComponent(desc)}`);
          if (res && res.favorecido_id && favSel && !favSel.value) favSel.value = res.favorecido_id;
          if (res && res.category_id && catSel && !catSel.value) catSel.value = res.category_id;
          if (res && res.cost_center_id && ccSel && !ccSel.value) ccSel.value = res.cost_center_id;
        } catch (e) {}
      }, 400);
    });
  }

  titleForm.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const f = ev.target;
    const amount = parseBRL(f.amount.value);
    if (amount === null || amount <= 0) { toast("Valor inválido", true); return; }
    try {
      await api("/api/titles", {
        method: "POST",
        body: JSON.stringify({
          type: f.type.value,
          description: f.description.value,
          favorecido_id: f.favorecido_id.value || null,
          category_id: f.category_id.value || null,
          cost_center_id: f.cost_center_id.value || null,
          due_date: f.due_date.value,
          amount,
          account_id: f.account_id.value || null,
        }),
      });
      navigate();
      toast("Título salvo!");
    } catch (err) { toast(err.message, true); }
  });

  app.querySelectorAll("tr[data-id]").forEach((tr) => {
    const id = Number(tr.dataset.id);
    const title = items.find((t) => t.id === id);
    const payBtn = tr.querySelector('[data-action="pay"]');
    if (payBtn) {
      payBtn.addEventListener("click", async () => {
        const remaining = title.amount - (title.paid_amount || 0);
        const input = window.prompt("Valor a pagar (centavos):", String(remaining));
        if (input === null) return;
        const amount = parseBRL(input);
        if (amount === null || amount <= 0) { toast("Valor inválido", true); return; }
        try {
          await api(`/api/titles/${id}/pay`, {
            method: "POST",
            body: JSON.stringify({ paid_date: new Date().toISOString().slice(0, 10), amount }),
          });
          navigate();
          toast("Pagamento registrado!");
        } catch (err) { toast(err.message, true); }
      });
    }
    tr.querySelector('[data-action="delete"]').addEventListener("click", async () => {
      if (!window.confirm("Excluir título?")) return;
      try {
        await api(`/api/titles/${id}`, { method: "DELETE" });
        navigate();
        toast("Título excluído");
      } catch (err) { toast(err.message, true); }
    });
  });
}

// ---------- vista: importar ----------

async function viewImport() {
  app.innerHTML = `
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

  const [report, caderno] = await Promise.all([
    api(`/api/mei/report?year=${year}`),
    api(`/api/mei/caderno?year=${year}&month=${month}`),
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
    </div>`;

  document.getElementById("mei-nav").addEventListener("submit", (ev) => {
    ev.preventDefault();
    location.hash = `#/mei?ano=${ev.target.year.value}&mes=${ev.target.month.value}`;
  });
  document.getElementById("mei-pdf").addEventListener("click", () => {
    openReport(`/reports/mei?year=${year}&month=${month}`);
  });
}

// ---------- vista: configurações ----------

async function viewSettings() {
  const expenseCats = cache.categories.length;
  const maintenance = await api("/api/maintenance/backups");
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
  "#/orcamento": viewBudget,
  "#/relatorios": viewReports,
  "#/mei": viewMei,
  "#/carcap": viewTitles,
  "#/favorecidos": viewFavorecidos,
  "#/centros": viewCostCenters,
  "#/importar": viewImport,
  "#/config": viewSettings,
};

async function navigate() {
  const hash = location.hash || "#/painel";
  const base = hash.split("?")[0];
  const handler = routes[base];
  if (!handler) {
    app.innerHTML = `<p class="placeholder">Em construção: <b>${esc(base)}</b></p>`;
    return;
  }
  try {
    await refreshCache();
    wireProfileSelect();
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
