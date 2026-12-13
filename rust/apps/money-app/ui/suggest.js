// Money 2026 — módulo de sugestão de preenchimento (histórico de descrições).
//
// Constrói um índice das descrições já lançadas (transações/títulos),
// ranqueado por frequência e recência. Ao digitar, a UI oferece as
// descrições anteriores; ao escolher uma, o lançamento herda categoria,
// conta e tipo daquele lançamento (ex.: "PIX ENVIADO POR FULANO" já vem
// com a categoria usada antes).
//
// Puro e testável: também funciona em Node (`require("./suggest.js")`).
(function (root, factory) {
  const api = factory();
  if (typeof module !== "undefined" && module.exports) {
    module.exports = api;
  }
  root.MoneySuggest = api;
})(typeof self !== "undefined" ? self : this, function () {
  "use strict";

  function normalize(text) {
    return String(text ?? "").trim().toUpperCase().replace(/\s+/g, " ");
  }

  // items: [{description, category_id, account_id, transfer_account_id,
  //          amount, type(title), date, doc_issued}]
  // Devolve entradas ranqueadas (mais usadas e recentes primeiro), guardando
  // os vínculos do lançamento mais recente de cada descrição.
  function buildIndex(items) {
    const byDescription = new Map();
    for (const item of items || []) {
      const key = normalize(item.description);
      if (!key) continue;
      const date = String(item.date || item.due_date || "");
      const existing = byDescription.get(key);
      if (!existing) {
        byDescription.set(key, {
          description: key,
          count: 1,
          lastDate: date,
          category_id: item.category_id ?? null,
          account_id: item.account_id ?? null,
          transfer_account_id: item.transfer_account_id ?? null,
          amount: item.amount ?? null,
          title_type: item.type ?? null,
          doc_issued: Boolean(item.doc_issued),
        });
      } else {
        existing.count += 1;
        if (date >= existing.lastDate) {
          existing.lastDate = date;
          existing.category_id = item.category_id ?? existing.category_id;
          existing.account_id = item.account_id ?? existing.account_id;
          existing.transfer_account_id =
            item.transfer_account_id ?? existing.transfer_account_id;
          existing.amount = item.amount ?? existing.amount;
          existing.title_type = item.type ?? existing.title_type;
          existing.doc_issued = Boolean(item.doc_issued);
        }
      }
    }
    return [...byDescription.values()].sort((a, b) => {
      if (b.count !== a.count) return b.count - a.count;
      return String(b.lastDate).localeCompare(String(a.lastDate));
    });
  }

  // Sugestões para o texto digitado (contém, case-insensitive), no ranking do índice.
  function suggestionsFor(text, index, limit = 8) {
    const query = normalize(text);
    const entries = Array.isArray(index) ? index : [];
    if (!query) return entries.slice(0, limit);
    return entries.filter((e) => e.description.includes(query)).slice(0, limit);
  }

  // Correspondência exata (descrição já conhecida) ou null.
  function matchFor(text, index) {
    const query = normalize(text);
    if (!query || !Array.isArray(index)) return null;
    return index.find((e) => e.description === query) || null;
  }

  return { normalize, buildIndex, suggestionsFor, matchFor };
});
