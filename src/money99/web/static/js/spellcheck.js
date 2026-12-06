/*
 * Corretor ortografico pt-BR offline.
 *
 * Desenha o sublinhado ondulado sobre o proprio campo (camada fixa acima da
 * interface) e mostra as sugestoes do Hunspell/WASM em um popover. Todo o
 * processamento acontece no aplicativo: nenhum texto sai da maquina.
 *
 * API: window.MoneySpell.enhance(el), detach(el), prune(), refresh().
 */
(function () {
  "use strict";

  const script = document.currentScript;
  const scriptUrl = script && script.src ? script.src : window.location.href;
  const workerUrl = new URL("spellcheck-worker.js", scriptUrl).href;
  const STORAGE_KEY = "money99.spell.words";
  const CHECK_DELAY = 180;
  const MAX_SUGGESTIONS = 8;
  const WORD_RE = /[0-9A-Za-zÀ-ÖØ-öø-ÿ]+/g;

  const states = new Map();
  const pending = new Map();
  const ignored = new Set();
  const personal = loadPersonal();

  let sequence = 0;
  let workerPromise = null;
  let workerFailed = false;
  let layer = null;
  let popover = null;
  let popoverState = null;
  let observer = null;
  let framePending = false;

  // ---------- dicionario pessoal ----------

  function loadPersonal() {
    try {
      const raw = window.localStorage.getItem(STORAGE_KEY);
      const list = raw ? JSON.parse(raw) : [];
      return new Set(
        (Array.isArray(list) ? list : [])
          .filter((word) => typeof word === "string" && word.trim())
          .map((word) => word.trim().toUpperCase()),
      );
    } catch (err) {
      return new Set();
    }
  }

  function savePersonal() {
    try {
      window.localStorage.setItem(STORAGE_KEY, JSON.stringify([...personal].sort()));
    } catch (err) {
      // Sem localStorage (modo restrito): mantem apenas em memoria.
    }
  }

  function isKnown(word) {
    return personal.has(word.toUpperCase()) || ignored.has(word.toUpperCase());
  }

  // ---------- worker ----------

  function ensureWorker() {
    if (workerPromise) return workerPromise;
    workerPromise = new Promise((resolve, reject) => {
      let worker;
      try {
        worker = new Worker(workerUrl);
      } catch (err) {
        workerFailed = true;
        reject(err);
        return;
      }
      worker.onmessage = (event) => {
        const message = event.data || {};
        if (message.type === "ready") {
          resolve(worker);
          return;
        }
        if (message.type === "error" && !message.id) {
          fail(message.message || "Falha ao carregar o corretor ortográfico");
          reject(new Error(message.message || "Falha ao carregar o corretor ortográfico"));
          return;
        }
        const request = message.id ? pending.get(message.id) : null;
        if (!request) return;
        pending.delete(message.id);
        if (message.type === "error") {
          request.reject(new Error(message.message || "Falha no corretor ortográfico"));
        } else {
          request.resolve(message);
        }
      };
      worker.onerror = (event) => {
        const detail = (event && event.message) || "Falha ao carregar o corretor ortográfico";
        fail(detail);
        reject(new Error(detail));
      };
    });
    workerPromise.catch(() => {});
    return workerPromise;
  }

  function fail(message) {
    workerFailed = true;
    for (const request of pending.values()) {
      request.reject(new Error(message));
    }
    pending.clear();
    for (const state of [...states.values()]) {
      state.misspelled = new Set();
      render(state);
    }
  }

  function request(type, payload) {
    return ensureWorker().then(
      (worker) =>
        new Promise((resolve, reject) => {
          const id = ++sequence;
          pending.set(id, { resolve, reject });
          worker.postMessage(Object.assign({ id, type }, payload));
        }),
    );
  }

  // ---------- analise ----------

  function shouldCheckWord(word) {
    if (word.length < 3) return false;
    if (/[0-9]/.test(word)) return false;
    // Siglas curtas (PIX, TED, MEI...) nao entram no corretor.
    if (word.length <= 4 && word === word.toUpperCase() && word !== word.toLowerCase()) return false;
    return true;
  }

  function tokenize(text) {
    const tokens = [];
    WORD_RE.lastIndex = 0;
    let match;
    while ((match = WORD_RE.exec(text))) {
      tokens.push({
        word: match[0],
        start: match.index,
        end: match.index + match[0].length,
        check: shouldCheckWord(match[0]),
      });
    }
    return tokens;
  }

  async function checkWords(words) {
    const unique = [];
    const seen = new Set();
    for (const word of words) {
      if (!word || isKnown(word) || seen.has(word)) continue;
      seen.add(word);
      unique.push(word);
    }
    if (!unique.length) return new Set();
    const message = await request("check", { words: unique });
    return new Set((message && message.misspelled) || []);
  }

  function scheduleCheck(state, immediate) {
    if (workerFailed) return;
    clearTimeout(state.timer);
    state.timer = setTimeout(() => runCheck(state), immediate ? 0 : CHECK_DELAY);
  }

  async function runCheck(state) {
    const el = state.el;
    if (!el.isConnected) {
      detach(el);
      return;
    }
    if (workerFailed) return;
    const text = el.value || "";
    const version = ++state.version;
    const words = state.tokens.filter((token) => token.check).map((token) => token.word);
    let misspelled;
    try {
      misspelled = await checkWords(words);
    } catch (err) {
      return;
    }
    if (!el.isConnected || state.version !== version || (el.value || "") !== text) return;
    state.misspelled = misspelled;
    render(state);
  }

  // ---------- camada visual ----------

  function ensureLayer() {
    if (layer) return;
    layer = document.createElement("div");
    layer.className = "money-spell-layer";
    layer.setAttribute("aria-hidden", "true");
    document.body.appendChild(layer);

    const container = document.getElementById("app") || document.body;
    observer = new MutationObserver(() => {
      prune();
      refreshAll();
    });
    observer.observe(container, { childList: true, subtree: true });
  }

  function syncMirrorStyle(state) {
    const el = state.el;
    const view = el.ownerDocument.defaultView || window;
    const cs = view.getComputedStyle(el);
    const s = state.mirror.style;
    s.boxSizing = "border-box";
    s.margin = "0";
    s.border = "0";
    s.paddingTop = cs.paddingTop;
    s.paddingRight = cs.paddingRight;
    s.paddingBottom = cs.paddingBottom;
    s.paddingLeft = cs.paddingLeft;
    s.fontFamily = cs.fontFamily;
    s.fontSize = cs.fontSize;
    s.fontWeight = cs.fontWeight;
    s.fontStyle = cs.fontStyle;
    s.fontVariant = cs.fontVariant;
    s.letterSpacing = cs.letterSpacing;
    s.wordSpacing = cs.wordSpacing;
    s.lineHeight = cs.lineHeight;
    s.textAlign = cs.textAlign;
    s.textIndent = cs.textIndent;
    s.textTransform = cs.textTransform;
    const textarea = el.tagName === "TEXTAREA";
    s.whiteSpace = textarea ? "pre-wrap" : "pre";
    s.overflowWrap = textarea ? cs.overflowWrap || "break-word" : "normal";
    s.wordBreak = textarea ? cs.wordBreak || "normal" : "normal";
    state.inner.style.width = "100%";
  }

  function render(state) {
    const el = state.el;
    if (!el.isConnected) {
      detach(el);
      return;
    }
    if (popoverState && popoverState.state === state) closePopover();
    syncMirrorStyle(state);

    const text = el.value || "";
    state.tokens = tokenize(text);
    const fragment = document.createDocumentFragment();
    let cursor = 0;
    state.marks = [];
    for (const token of state.tokens) {
      if (token.start > cursor) {
        fragment.appendChild(document.createTextNode(text.slice(cursor, token.start)));
      }
      if (token.check && state.misspelled.has(token.word)) {
        const mark = document.createElement("span");
        mark.className = "money-spell-mark";
        mark.textContent = token.word;
        mark.dataset.start = String(token.start);
        mark.dataset.end = String(token.end);
        mark.dataset.word = token.word;
        state.marks.push(mark);
        fragment.appendChild(mark);
      } else {
        fragment.appendChild(document.createTextNode(token.word));
      }
      cursor = token.end;
    }
    if (cursor < text.length) {
      fragment.appendChild(document.createTextNode(text.slice(cursor)));
    }
    if (text.endsWith("\n")) {
      // Garante que a ultima quebra de linha ocupe espaco no espelho.
      fragment.appendChild(document.createTextNode("\u200b"));
    }

    state.inner.textContent = "";
    state.inner.appendChild(fragment);
    layout(state);
  }

  function layout(state) {
    const el = state.el;
    if (!el.isConnected) {
      detach(el);
      return;
    }
    if (popoverState && popoverState.state === state) closePopover();
    const view = el.ownerDocument.defaultView || window;
    const rect = el.getBoundingClientRect();
    const visible =
      rect.width > 0 &&
      rect.height > 0 &&
      view.getComputedStyle(el).visibility !== "hidden";
    const mirror = state.mirror;
    if (!visible) {
      mirror.style.display = "none";
      clearHits(state);
      return;
    }
    mirror.style.display = "";
    mirror.style.left = `${rect.left + el.clientLeft}px`;
    mirror.style.top = `${rect.top + el.clientTop}px`;
    mirror.style.width = `${el.clientWidth}px`;
    mirror.style.height = `${el.clientHeight}px`;
    state.inner.style.transform = `translate(${-el.scrollLeft}px, ${-el.scrollTop}px)`;
    positionHits(state);
  }

  function clearHits(state) {
    for (const hit of state.hits) hit.remove();
    state.hits = [];
  }

  function positionHits(state) {
    clearHits(state);
    if (!state.marks.length) return;
    const el = state.el;
    const field = el.getBoundingClientRect();
    const margin = 2;
    const leftEdge = field.left + el.clientLeft;
    const topEdge = field.top + el.clientTop;
    const rightEdge = leftEdge + el.clientWidth;
    const bottomEdge = topEdge + el.clientHeight;
    state.marks.forEach((mark) => {
      const rect = mark.getBoundingClientRect();
      const left = Math.max(rect.left - margin, leftEdge);
      const right = Math.min(rect.right + margin, rightEdge);
      // A zona clicável fica só sobre a linha ondulada, na base da palavra,
      // para não impedir o clique normal (posicionar o cursor/selecionar).
      const wordBottom = Math.min(rect.bottom, bottomEdge);
      const top = Math.max(Math.max(rect.top, topEdge), wordBottom - 7);
      const bottom = Math.min(wordBottom + margin, bottomEdge);
      if (right - left < 2 || bottom - top < 2) return;
      const hit = document.createElement("div");
      hit.className = "money-spell-hit";
      hit.style.left = `${left}px`;
      hit.style.top = `${top}px`;
      hit.style.width = `${right - left}px`;
      hit.style.height = `${bottom - top}px`;
      hit.title = "Sugestões de ortografia (clique para corrigir)";
      hit.addEventListener("mousedown", (event) => event.preventDefault());
      hit.addEventListener("click", (event) => {
        event.preventDefault();
        event.stopPropagation();
        openPopover(state, mark);
      });
      hit.addEventListener("contextmenu", (event) => {
        event.preventDefault();
        openPopover(state, mark);
      });
      layer.appendChild(hit);
      state.hits.push(hit);
    });
  }

  function refreshAll() {
    if (framePending) return;
    framePending = true;
    const view = window;
    view.requestAnimationFrame(() => {
      framePending = false;
      for (const state of [...states.values()]) {
        if (!state.el.isConnected) {
          detach(state.el);
        } else {
          layout(state);
        }
      }
    });
  }

  // ---------- popover ----------

  function ensurePopover() {
    if (popover) return popover;
    popover = document.createElement("div");
    popover.className = "money-spell-pop";
    popover.hidden = true;
    popover.setAttribute("role", "dialog");
    popover.setAttribute("aria-label", "Sugestões de ortografia");
    popover.addEventListener("keydown", onPopoverKeydown);
    document.body.appendChild(popover);
    document.addEventListener("pointerdown", onDocumentPointerDown, true);
    document.addEventListener("keydown", onDocumentKeydown, true);
    return popover;
  }

  function currentSelectionValid() {
    if (!popoverState) return false;
    const { state, start, end, word } = popoverState;
    const el = state.el;
    // O campo pode ter sido normalizado para MAIÚSCULAS ao perder o foco para
    // o popover; o trecho continua sendo o mesmo, então compara sem caixa.
    return el.isConnected && (el.value || "").slice(start, end).toUpperCase() === word.toUpperCase();
  }

  function isCurrent(state, start, end, word) {
    return (
      popoverState &&
      popoverState.state === state &&
      popoverState.start === start &&
      popoverState.end === end &&
      popoverState.word === word
    );
  }

  function openPopover(state, mark) {
    const el = state.el;
    if (!el.isConnected) return;
    ensurePopover();
    const word = mark.dataset.word || "";
    const start = Number(mark.dataset.start);
    const end = Number(mark.dataset.end);
    if (!word || !Number.isFinite(start) || !Number.isFinite(end)) return;
    const rect = mark.getBoundingClientRect();
    popoverState = { state, start, end, word };
    popover.textContent = "";

    const head = document.createElement("div");
    head.className = "money-spell-pop-head";
    head.textContent = word.toUpperCase();
    popover.appendChild(head);

    const list = document.createElement("div");
    list.className = "money-spell-sugg";
    const loading = document.createElement("p");
    loading.className = "money-spell-empty";
    loading.textContent = "Buscando sugestões...";
    list.appendChild(loading);
    popover.appendChild(list);

    const actions = document.createElement("div");
    actions.className = "money-spell-actions";
    const addButton = document.createElement("button");
    addButton.type = "button";
    addButton.className = "money-spell-action";
    addButton.textContent = "Adicionar ao dicionário";
    addButton.addEventListener("click", () => addToDictionary());
    actions.appendChild(addButton);
    popover.appendChild(actions);

    popover.hidden = false;
    positionPopover(rect);

    request("suggest", { word })
      .then((message) => {
        if (!isCurrent(state, start, end, word)) return;
        const suggestions = cleanSuggestions(message && message.suggestions, word);
        list.textContent = "";
        if (!suggestions.length) {
          const empty = document.createElement("p");
          empty.className = "money-spell-empty";
          empty.textContent = "Nenhuma sugestão encontrada";
          list.appendChild(empty);
        } else {
          for (const suggestion of suggestions) {
            const button = document.createElement("button");
            button.type = "button";
            button.className = "money-spell-sugg-item";
            button.textContent = suggestion;
            button.addEventListener("click", () => replaceWord(suggestion));
            list.appendChild(button);
          }
        }
        positionPopover(mark.getBoundingClientRect());
        const first = list.querySelector("button");
        if (first) first.focus();
      })
      .catch(() => {
        if (!isCurrent(state, start, end, word)) return;
        list.textContent = "";
        const empty = document.createElement("p");
        empty.className = "money-spell-empty";
        empty.textContent = "Corretor indisponível";
        list.appendChild(empty);
      });
  }

  function cleanSuggestions(list, word) {
    const target = word.toUpperCase();
    const result = [];
    const seen = new Set();
    for (const raw of Array.isArray(list) ? list : []) {
      const suggestion = String(raw || "").trim();
      if (!suggestion) continue;
      if (/\s/.test(suggestion)) continue;
      // Os campos assistidos exibem o texto em MAIÚSCULAS; devolve a sugestão
      // no mesmo formato para não parecer que o valor vai ficar minúsculo.
      const display = suggestion.toUpperCase();
      if (display.replace(/[-\u2010-\u2015]/g, "") === target) continue;
      if (seen.has(display)) continue;
      seen.add(display);
      result.push(display);
      if (result.length >= MAX_SUGGESTIONS) break;
    }
    return result;
  }

  function positionPopover(rect) {
    if (!popover) return;
    const margin = 8;
    const width = popover.offsetWidth;
    const height = popover.offsetHeight;
    let left = rect.left;
    let top = rect.bottom + 6;
    if (left + width > window.innerWidth - margin) {
      left = window.innerWidth - margin - width;
    }
    if (left < margin) left = margin;
    if (top + height > window.innerHeight - margin) {
      const above = rect.top - 6 - height;
      top = above >= margin ? above : Math.max(margin, window.innerHeight - margin - height);
    }
    popover.style.left = `${left}px`;
    popover.style.top = `${top}px`;
  }

  function closePopover(refocus) {
    if (!popover || !popoverState) return;
    const state = popoverState.state;
    popoverState = null;
    popover.hidden = true;
    popover.textContent = "";
    if (refocus && state.el.isConnected) state.el.focus();
  }

  function replaceWord(suggestion) {
    if (!currentSelectionValid()) {
      closePopover();
      return;
    }
    const { state, start, end } = popoverState;
    const el = state.el;
    const text = el.value || "";
    el.value = text.slice(0, start) + suggestion + text.slice(end);
    closePopover(false);
    el.focus();
    const caret = start + suggestion.length;
    try {
      el.setSelectionRange(caret, caret);
    } catch (err) {
      // input[type=email] etc. nao expoem setSelectionRange.
    }
    el.dispatchEvent(new Event("input", { bubbles: true }));
    scheduleCheck(state, true);
  }

  function addToDictionary() {
    if (!popoverState) return;
    const { state, word } = popoverState;
    personal.add(word.toUpperCase());
    savePersonal();
    request("add", { word }).catch(() => {});
    state.misspelled.delete(word);
    closePopover(true);
    render(state);
  }

  function onPopoverKeydown(event) {
    if (event.key === "Escape") {
      event.preventDefault();
      closePopover(true);
      return;
    }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    const items = [...popover.querySelectorAll("button")];
    if (!items.length) return;
    event.preventDefault();
    const index = items.indexOf(document.activeElement);
    const next =
      event.key === "ArrowDown"
        ? (index + 1) % items.length
        : (index - 1 + items.length) % items.length;
    items[next].focus();
  }

  function onDocumentPointerDown(event) {
    if (!popover || popover.hidden) return;
    const target = event.target;
    if (popover.contains(target)) return;
    if (target instanceof Element && target.closest(".money-spell-hit")) return;
    closePopover(false);
  }

  function onDocumentKeydown(event) {
    if (event.key !== "Escape" || !popover || popover.hidden) return;
    closePopover(true);
  }

  // ---------- ciclo de vida ----------

  function bind(state) {
    const el = state.el;
    state.listeners = {
      input: () => {
        render(state);
        scheduleCheck(state);
      },
      scroll: () => layout(state),
      focus: () => refreshAll(),
      blur: () => {
        // Ao sair do campo o app normaliza o valor para MAIÚSCULAS; refaz a
        // marcação com o texto novo. Com o popover aberto não mexe, senão o
        // clique na sugestão perderia o alvo.
        if (popoverState && popoverState.state === state) return;
        render(state);
        scheduleCheck(state, true);
      },
    };
    for (const [type, listener] of Object.entries(state.listeners)) {
      el.addEventListener(type, listener);
    }
  }

  function enhance(el) {
    if (!el || !(el instanceof HTMLElement)) return;
    if (el.tagName !== "INPUT" && el.tagName !== "TEXTAREA") return;
    if (el.disabled || el.readOnly) return;
    let state = states.get(el);
    if (!state) {
      ensureLayer();
      const mirror = document.createElement("div");
      mirror.className = "money-spell-mirror";
      const inner = document.createElement("div");
      inner.className = "money-spell-text";
      mirror.appendChild(inner);
      layer.appendChild(mirror);
      state = {
        el,
        mirror,
        inner,
        tokens: [],
        marks: [],
        hits: [],
        misspelled: new Set(),
        version: 0,
        timer: null,
        listeners: null,
      };
      states.set(el, state);
      bind(state);
      render(state);
    }
    scheduleCheck(state, true);
  }

  function detach(el) {
    const state = el ? states.get(el) : null;
    if (!state) return;
    clearTimeout(state.timer);
    for (const [type, listener] of Object.entries(state.listeners || {})) {
      el.removeEventListener(type, listener);
    }
    clearHits(state);
    state.mirror.remove();
    states.delete(el);
    if (popoverState && popoverState.state === state) closePopover(false);
  }

  function prune() {
    for (const el of [...states.keys()]) {
      if (!el.isConnected) detach(el);
    }
  }

  function refresh() {
    refreshAll();
  }

  window.addEventListener("scroll", refreshAll, true);
  window.addEventListener("resize", refreshAll);

  window.MoneySpell = {
    enhance,
    detach,
    prune,
    refresh,
  };
})();
