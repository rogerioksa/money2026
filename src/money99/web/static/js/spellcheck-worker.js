/*
 * Corretor ortografico pt-BR offline.
 *
 * Carrega o Hunspell compilado para WebAssembly e o dicionario VERO
 * (pt_BR.aff/pt_BR.dic) embarcados no aplicativo. Roda em um Web Worker para
 * nao bloquear a interface enquanto o dicionario e inicializado ou enquanto as
 * sugestoes sao calculadas.
 */
"use strict";

importScripts("../vendor/hunspell/hunspell.js");

// O script do Hunspell-asm expoe no escopo global uma fabrica que cria o
// modulo Emscripten (com FS, ccall, _malloc etc.).
const moduleFactory = self.Module;
const CHECK_CACHE_LIMIT = 4000;
const SUGGEST_CACHE_LIMIT = 600;

const checkCache = new Map();
const suggestCache = new Map();

let moduleReady = null;
let hunspell = null;
let initError = null;

function remember(cache, key, value, limit) {
  if (cache.size >= limit) {
    const first = cache.keys().next();
    if (!first.done) cache.delete(first.value);
  }
  cache.set(key, value);
  return value;
}

function loadModule() {
  if (!moduleFactory) {
    return Promise.reject(new Error("Hunspell indisponível"));
  }
  try {
    const mod =
      typeof moduleFactory === "function" ? moduleFactory({}) : moduleFactory;
    if (mod && typeof mod.then === "function") {
      // O modulo do Emscripten e "thenable" e devolve a si mesmo. Resolver a
      // promise diretamente com ele entraria em recursao; por isso o embrulho.
      return new Promise((resolve) => mod.then(() => resolve({ mod })));
    }
    return Promise.resolve({ mod });
  } catch (err) {
    return Promise.reject(err);
  }
}

async function fetchBytes(url) {
  const response = await fetch(url);
  if (!response.ok) {
    throw new Error(`Falha ao carregar ${url} (HTTP ${response.status})`);
  }
  return new Uint8Array(await response.arrayBuffer());
}

async function initHunspell() {
  const { mod } = await loadModule();
  const [aff, dic] = await Promise.all([
    fetchBytes("../dict/pt_BR.aff"),
    fetchBytes("../dict/pt_BR.dic"),
  ]);

  const dir = "/money99";
  try {
    mod.FS.mkdir(dir);
  } catch (err) {
    // EEXIST: o worker foi reiniciado no mesmo modulo virtual.
    if (!err || err.errno !== 20) throw err;
  }
  mod.FS.writeFile(`${dir}/pt_BR.aff`, aff);
  mod.FS.writeFile(`${dir}/pt_BR.dic`, dic);

  // ccall nao e exportado nesta build; cwrap cria os atalhos necessarios.
  const wrap = mod.cwrap;
  const create = wrap("Hunspell_create", "number", ["string", "string"]);
  const ptr = create(`${dir}/pt_BR.aff`, `${dir}/pt_BR.dic`);
  if (!ptr) {
    throw new Error("Não foi possível carregar o dicionário pt-BR");
  }
  return {
    mod,
    ptr,
    spell: wrap("Hunspell_spell", "number", ["number", "string"]),
    suggest: wrap("Hunspell_suggest", "number", ["number", "number", "string"]),
    freeList: wrap("Hunspell_free_list", null, ["number", "number", "number"]),
    add: wrap("Hunspell_add", "number", ["number", "string"]),
  };
}

function spell(word) {
  return !!hunspell.spell(hunspell.ptr, word);
}

function suggest(word) {
  const { mod, ptr } = hunspell;
  const listPtr = mod._malloc(4);
  try {
    const count = hunspell.suggest(ptr, listPtr, word);
    if (count <= 0) return [];
    const listValuePtr = mod.getValue(listPtr, "*");
    const out = [];
    for (let i = 0; i < count; i += 1) {
      const strPtr = mod.getValue(listValuePtr + i * 4, "*");
      if (strPtr) out.push(mod.UTF8ToString(strPtr));
    }
    hunspell.freeList(ptr, listPtr, count);
    return out;
  } finally {
    mod._free(listPtr);
  }
}

function addWord(word) {
  hunspell.add(hunspell.ptr, word);
}

async function handleCheck(message) {
  const words = Array.isArray(message.words) ? message.words : [];
  const misspelled = [];
  for (const raw of words) {
    const word = String(raw || "");
    if (!word) continue;
    let ok = checkCache.get(word);
    if (ok === undefined) {
      ok = remember(checkCache, word, spell(word), CHECK_CACHE_LIMIT);
    }
    if (!ok) misspelled.push(word);
  }
  return { type: "checked", id: message.id, misspelled };
}

async function handleSuggest(message) {
  const word = String(message.word || "");
  if (!word) {
    return { type: "suggestions", id: message.id, word, suggestions: [] };
  }
  let suggestions = suggestCache.get(word);
  if (!suggestions) {
    suggestions = remember(suggestCache, word, suggest(word), SUGGEST_CACHE_LIMIT);
  }
  return { type: "suggestions", id: message.id, word, suggestions };
}

async function boot() {
  try {
    moduleReady = initHunspell();
    hunspell = await moduleReady;
    self.postMessage({ type: "ready" });
  } catch (err) {
    initError = err;
    self.postMessage({ type: "error", message: err && err.message ? err.message : String(err) });
  }
}

boot();

self.onmessage = async (event) => {
  const message = event.data || {};
  if (!message || typeof message.type !== "string") return;
  if (message.type === "init") return;

  try {
    if (moduleReady) await moduleReady;
    if (initError || !hunspell) {
      throw initError || new Error("Corretor ortográfico indisponível");
    }
    if (message.type === "check") {
      self.postMessage(await handleCheck(message));
    } else if (message.type === "suggest") {
      self.postMessage(await handleSuggest(message));
    } else if (message.type === "add") {
      const word = String(message.word || "").trim();
      if (word) {
        addWord(word);
        remember(checkCache, word, true, CHECK_CACHE_LIMIT);
        suggestCache.delete(word);
      }
      self.postMessage({ type: "added", id: message.id, word });
    }
  } catch (err) {
    self.postMessage({
      type: "error",
      id: message.id,
      message: err && err.message ? err.message : String(err),
    });
  }
};
