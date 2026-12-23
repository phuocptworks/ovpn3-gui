// Separate LogWindow Controller (900x600, min 640x420 — K-22, K-23, K-24, U-25)
// ACL-scoped strictly to get_logs, export_logs_text, clear_logs + event listeners.

import {
  normalizeLang,
  t,
  formatLogCode,
  formatLocalTime,
} from "./i18n.js";
import {
  ipc,
  listenEvent,
  loadWindowPrefs,
  persistWindowPrefs,
  resolveEffectiveTheme,
} from "./ipc.js";
import {
  setText,
  setVisible,
  patchKeyedList,
  createDialogController,
} from "./dom.js";

// ── Pure Redaction & Export Formatting (K-22, K-23) ──────────────────────

const SAFE_ALIAS_RE = /^VPN\s+\d+$/i;
const IPV4_RE = /\b(?:\d{1,3}\.){3}\d{1,3}(?::\d+)?\b/g;
const IPV6_RE = /\b(?:[0-9a-f]{1,4}:){2,7}[0-9a-f]{1,4}\b/gi;
const TUN_RE = /\btun\d+\b/gi;
const HOST_RE = /\b[a-z0-9](?:[a-z0-9-]*[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]*[a-z0-9])?)+(?::\d+)?\b/gi;
const EMAIL_OR_USER_RE = /\b(?:user|account|profile|tài khoản)\s*[:=]\s*[^\s,;]+|\b[\w.+-]+@[\w.-]+\.[a-z]{2,}\b/gi;

/**
 * Redact sensitive strings (profile names, accounts, tunN, hosts/servers, IPs).
 */
export function redactSensitiveText(text, lang = "vi") {
  if (!text) return "";
  const mask = t(lang, "logRedactedTag");
  return String(text)
    .replace(EMAIL_OR_USER_RE, mask)
    .replace(IPV4_RE, mask)
    .replace(IPV6_RE, mask)
    .replace(TUN_RE, mask)
    .replace(HOST_RE, mask);
}

/**
 * Resolve display/export alias respecting redaction switch (default ON).
 * When redacted=true, any non-anonymous alias (profile name, server, tunN, account)
 * is mapped deterministically to an anonymous "VPN N" alias so no sensitive identifier leaks!
 */
export function resolveLogAlias(entry, { redacted = true, anonMap = new Map(), lang = "vi" } = {}) {
  const raw = String(entry?.alias || "").trim();
  if (!redacted) {
    return raw || "—";
  }
  if (SAFE_ALIAS_RE.test(raw)) {
    return raw;
  }
  const key = entry?.session_id || raw || `seq:${entry?.sequence ?? 0}`;
  if (!anonMap.has(key)) {
    anonMap.set(key, `VPN ${anonMap.size + 1}`);
  }
  const candidate = anonMap.get(key);
  return redactSensitiveText(candidate, lang);
}

/**
 * Format a single LogEntryDto into its exact single-line text representation.
 * Used for BOTH Copy Preview AND Clipboard output -> guarantees preview === clipboard (K-23)!
 */
export function formatLogExportLine(entry, { redacted = true, lang = "vi", anonMap = new Map() } = {}) {
  const time = formatLocalTime(entry?.timestamp_ms);
  const alias = resolveLogAlias(entry, { redacted, anonMap, lang });
  const msg = formatLogCode(entry?.code, lang);
  const safeMsg = redacted ? redactSensitiveText(msg, lang) : msg;
  const line = `${time}  [${alias}]  ${safeMsg}`;
  return redacted ? redactSensitiveText(line, lang) : line;
}

/**
 * Build the exact export/preview text for selected sequences within filtered entries.
 * Preserves chronological order (newest last).
 */
export function buildLogExportText(entries, selectedSeqs, { redacted = true, lang = "vi" } = {}) {
  if (!selectedSeqs || selectedSeqs.size === 0) return "";
  const anonMap = new Map();
  // Seed anonMap deterministically across all entries first
  for (const e of entries || []) {
    resolveLogAlias(e, { redacted, anonMap, lang });
  }
  const lines = [];
  for (const entry of entries || []) {
    if (selectedSeqs.has(entry.sequence)) {
      lines.push(formatLogExportLine(entry, { redacted, lang, anonMap }));
    }
  }
  return lines.join("\n");
}

/**
 * Scoped Clear Confirmation message explicitly naming 1 session vs all sessions (K-23).
 */
export function getClearConfirmMessage(sessionId, sessionLabel, lang = "vi") {
  if (sessionId) {
    return t(lang, "logClearScopeOne", { session: sessionLabel || sessionId });
  }
  return t(lang, "logClearScopeAll");
}

// ── Multi-Select Model (Click / Ctrl+Click / Shift+Click / Right-Click / Scoped Ctrl+A) ──

export class LogSelectionModel {
  constructor() {
    this.selected = new Set();
    this.anchorSeq = null;
  }

  clear() {
    this.selected.clear();
    this.anchorSeq = null;
  }

  pruneToVisible(visibleSeqs) {
    const allowed = new Set(visibleSeqs);
    for (const seq of Array.from(this.selected)) {
      if (!allowed.has(seq)) this.selected.delete(seq);
    }
    if (this.anchorSeq !== null && !allowed.has(this.anchorSeq)) {
      this.anchorSeq = null;
    }
  }

  handleClick(seq, visibleSeqs, { ctrlKey = false, metaKey = false, shiftKey = false } = {}) {
    if (shiftKey && this.anchorSeq !== null) {
      const start = visibleSeqs.indexOf(this.anchorSeq);
      const end = visibleSeqs.indexOf(seq);
      if (start >= 0 && end >= 0) {
        const lo = Math.min(start, end);
        const hi = Math.max(start, end);
        if (!ctrlKey && !metaKey) this.selected.clear();
        for (let i = lo; i <= hi; i++) {
          this.selected.add(visibleSeqs[i]);
        }
        return;
      }
    }

    if (ctrlKey || metaKey) {
      if (this.selected.has(seq)) this.selected.delete(seq);
      else this.selected.add(seq);
      this.anchorSeq = seq;
      return;
    }

    this.selected.clear();
    this.selected.add(seq);
    this.anchorSeq = seq;
  }

  /**
   * Right-click NEVER clears or mutates existing selection (K-23 / F15).
   * Preserves selection identically on selected rows, unselected rows, and empty areas.
   */
  handleContextMenu(seq = null) {
    void seq;
  }

  /**
   * Scoped Ctrl+A selects ONLY currently filtered visible rows (K-23).
   */
  selectAllFiltered(visibleSeqs) {
    this.selected.clear();
    for (const seq of visibleSeqs) {
      this.selected.add(seq);
    }
    this.anchorSeq = visibleSeqs.length > 0 ? visibleSeqs[0] : null;
  }
}

// ── LogWindow Controller ─────────────────────────────────────────────────

export function createLogWindowController(rootDoc = document) {
  const $ = (id) => rootDoc.getElementById(id);

  const prefs = loadWindowPrefs();
  const state = {
    entries: [], // full loaded list, newest last
    selectedSessionId: "", // "" means all sessions (null over IPC)
    redacted: true, // ON by default (K-23)
    previewVisible: false,
    selection: new LogSelectionModel(),
    lastSeenSequence: 0,
    unreadCount: 0,
    theme: prefs.theme,
    systemTheme: prefs.systemTheme,
    language: normalizeLang(prefs.language),
    isComposing: false,
    toastTimer: null,
  };

  rootDoc.addEventListener("compositionstart", () => {
    state.isComposing = true;
  });
  rootDoc.addEventListener("compositionend", () => {
    state.isComposing = false;
  });

  const clearDialog = createDialogController($("dialog-log-clear"), {
    getIsComposing: () => state.isComposing,
  });

  function applyThemeAndLang() {
    const effective = resolveEffectiveTheme(state.theme, state.systemTheme);
    const lang = normalizeLang(state.language);
    if (rootDoc.documentElement) {
      rootDoc.documentElement.dataset.theme = effective;
      rootDoc.documentElement.lang = lang;
    }
    rootDoc.title = t(lang, "logWindowTitle");

    setText($("log-window-title"), t(lang, "logWindowTitle"));
    setText($("opt-all-sessions"), t(lang, "allSessions"));
    setText($("log-redact-label"), t(lang, "redactSensitive"));
    setText(
      $("btn-log-preview-label"),
      t(lang, state.previewVisible ? "hidePreviewBtn" : "previewBtn")
    );
    setText($("btn-log-copy-label"), t(lang, "copyBtn"));
    setText($("btn-log-clear-label"), t(lang, "clearLogsBtn"));
    setText($("log-preview-title"), t(lang, "logPreviewTitle"));
    setText($("ctx-select-all"), t(lang, "logCtxSelectAll"));
    setText($("ctx-toggle-preview"), t(lang, "logCtxPreview"));
    setText($("clear-modal-title"), t(lang, "logClearTitle"));
    setText($("btn-clear-cancel"), t(lang, "cancel"));
    setText($("btn-clear-confirm"), t(lang, "clearLogsBtn"));

    $("log-session-filter")?.setAttribute("aria-label", t(lang, "aria.logFilter"));
    $("log-list")?.setAttribute("aria-label", t(lang, "aria.logList"));
    $("btn-clear-close")?.setAttribute("aria-label", t(lang, "aria.close"));
  }

  function getFilteredEntries() {
    if (!state.selectedSessionId) return state.entries;
    return state.entries.filter((e) => e.session_id === state.selectedSessionId);
  }

  function isAtBottom() {
    const list = $("log-list");
    if (!list) return true;
    return list.scrollHeight - list.scrollTop - list.clientHeight <= 24;
  }

  function scrollToBottom() {
    const list = $("log-list");
    if (!list) return;
    list.scrollTop = list.scrollHeight;
    updateSeenSequence();
  }

  function updateSeenSequence() {
    const filtered = getFilteredEntries();
    const last = filtered[filtered.length - 1];
    state.lastSeenSequence = last ? last.sequence : 0;
    state.unreadCount = 0;
    renderUnreadPill();
  }

  function renderUnreadPill() {
    const pill = $("btn-log-unread");
    if (!pill) return;
    setVisible(pill, state.unreadCount > 0);
    if (state.unreadCount > 0) {
      setText(pill, t(state.language, "logUnreadPill", { count: state.unreadCount }));
    }
  }

  function renderSessionFilterOptions() {
    const select = $("log-session-filter");
    if (!select) return;

    const anonMap = new Map();
    const sessions = new Map();
    for (const entry of state.entries) {
      const alias = resolveLogAlias(entry, {
        redacted: state.redacted,
        anonMap,
        lang: state.language,
      });
      if (entry.session_id && !sessions.has(entry.session_id)) {
        sessions.set(entry.session_id, alias);
      }
    }

    const currentVal = state.selectedSessionId;
    const desiredValues = ["", ...sessions.keys()];
    const existingOpts = Array.from(select.options);

    // Keep first "all sessions" option intact and patch dynamic session options
    while (select.options.length > 1) {
      select.remove(1);
    }
    for (const [id, label] of sessions.entries()) {
      const opt = rootDoc.createElement("option");
      opt.value = id;
      opt.textContent = label;
      select.appendChild(opt);
    }

    if (desiredValues.includes(currentVal)) {
      select.value = currentVal;
    } else {
      state.selectedSessionId = "";
      select.value = "";
    }
    void existingOpts;
  }

  function getSelectedSessionLabel() {
    const select = $("log-session-filter");
    if (!select || !state.selectedSessionId) return "";
    const opt = Array.from(select.options).find((o) => o.value === state.selectedSessionId);
    return opt?.textContent || state.selectedSessionId;
  }

  function getCurrentExportText() {
    const filtered = getFilteredEntries();
    return buildLogExportText(filtered, state.selection.selected, {
      redacted: state.redacted,
      lang: state.language,
    });
  }

  function renderSelectionAndPreview() {
    const filtered = getFilteredEntries();
    const selectedCount = state.selection.selected.size;
    const copyBtn = $("btn-log-copy");
    if (copyBtn) {
      copyBtn.disabled = selectedCount === 0;
    }

    setText(
      $("log-status-summary"),
      t(state.language, "logStatusSummary", {
        total: filtered.length,
        selected: selectedCount,
      })
    );

    const panel = $("log-preview-panel");
    setVisible(panel, state.previewVisible);
    $("btn-log-preview")?.setAttribute("aria-expanded", state.previewVisible ? "true" : "false");
    setText(
      $("btn-log-preview-label"),
      t(state.language, state.previewVisible ? "hidePreviewBtn" : "previewBtn")
    );

    if (state.previewVisible) {
      setText(
        $("log-preview-count"),
        t(state.language, "logPreviewCount", { count: selectedCount })
      );
      setText($("log-preview-text"), getCurrentExportText());
    }
  }

  function renderRows({ stickToBottom = false } = {}) {
    const list = $("log-list");
    if (!list) return;

    const wasAtBottom = stickToBottom || isAtBottom();
    const prevScrollTop = list.scrollTop;

    renderSessionFilterOptions();
    const filtered = getFilteredEntries();
    const visibleSeqs = filtered.map((e) => e.sequence);
    state.selection.pruneToVisible(visibleSeqs);

    const anonMap = new Map();
    for (const e of state.entries) {
      resolveLogAlias(e, { redacted: state.redacted, anonMap, lang: state.language });
    }

    if (filtered.length === 0) {
      list.innerHTML = `<div class="log-empty">${t(state.language, "logEmpty")}</div>`;
    } else {
      const emptyNode = list.querySelector(".log-empty");
      if (emptyNode) emptyNode.remove();

      patchKeyedList(
        list,
        filtered,
        (e) => e.sequence,
        (entry) => createLogRowEl(entry.sequence),
        (el, entry) => updateLogRowEl(el, entry, anonMap)
      );
    }

    if (wasAtBottom) {
      list.scrollTop = list.scrollHeight;
      updateSeenSequence();
    } else {
      list.scrollTop = prevScrollTop;
      const unread = filtered.filter((e) => e.sequence > state.lastSeenSequence).length;
      state.unreadCount = unread;
      renderUnreadPill();
    }

    renderSelectionAndPreview();
  }

  function createLogRowEl(seq) {
    const row = rootDoc.createElement("div");
    row.className = "log-row";
    row.setAttribute("role", "option");
    row.innerHTML = `
      <span class="log-time num js-time"></span>
      <span class="log-alias js-alias"></span>
      <span class="log-msg-cell">
        <span class="log-dot js-dot" aria-hidden="true"></span>
        <span class="log-msg js-msg"></span>
      </span>
    `;
    row.addEventListener("click", (e) => {
      hideContextMenu();
      const visibleSeqs = getFilteredEntries().map((x) => x.sequence);
      state.selection.handleClick(Number(row.dataset.key), visibleSeqs, {
        ctrlKey: e.ctrlKey,
        metaKey: e.metaKey,
        shiftKey: e.shiftKey,
      });
      syncRowSelectedClasses();
      renderSelectionAndPreview();
    });
    row.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      e.stopPropagation();
      // Right-click NEVER modifies existing selection (K-23 / F15)
      state.selection.handleContextMenu(Number(row.dataset.key));
      syncRowSelectedClasses();
      renderSelectionAndPreview();
      openContextMenu(e.clientX, e.clientY);
    });
    void seq;
    return row;
  }

  function updateLogRowEl(el, entry, anonMap) {
    setText(el.querySelector(".js-time"), formatLocalTime(entry.timestamp_ms));
    const alias = resolveLogAlias(entry, {
      redacted: state.redacted,
      anonMap,
      lang: state.language,
    });
    setText(el.querySelector(".js-alias"), alias);

    const dot = el.querySelector(".js-dot");
    dot.className = `log-dot js-dot code-${entry.code || "unknown"}`;

    const msg = formatLogCode(entry.code, state.language);
    setText(el.querySelector(".js-msg"), state.redacted ? redactSensitiveText(msg, state.language) : msg);

    const isSel = state.selection.selected.has(entry.sequence);
    el.classList.toggle("is-selected", isSel);
    el.setAttribute("aria-selected", isSel ? "true" : "false");
  }

  function syncRowSelectedClasses() {
    const list = $("log-list");
    if (!list) return;
    for (const el of Array.from(list.children)) {
      if (!el.classList.contains("log-row")) continue;
      const isSel = state.selection.selected.has(Number(el.dataset.key));
      el.classList.toggle("is-selected", isSel);
      el.setAttribute("aria-selected", isSel ? "true" : "false");
    }
  }

  // ── Context Menu ───────────────────────────────────────────────────────
  function openContextMenu(clientX, clientY) {
    const menu = $("log-context-menu");
    if (!menu) return;
    const count = state.selection.selected.size;
    const copyItem = $("ctx-copy");
    if (copyItem) {
      setText(copyItem, t(state.language, "logCtxCopy", { count }));
      copyItem.disabled = count === 0;
    }
    setVisible(menu, true);
    const w = menu.offsetWidth || 200;
    const h = menu.offsetHeight || 110;
    const maxX = Math.max(8, (window.innerWidth || 900) - w - 8);
    const maxY = Math.max(8, (window.innerHeight || 600) - h - 8);
    menu.style.left = `${Math.min(clientX, maxX)}px`;
    menu.style.top = `${Math.min(clientY, maxY)}px`;
  }

  function hideContextMenu() {
    setVisible($("log-context-menu"), false);
  }

  // ── Copy (exact match with preview — K-23) ─────────────────────────────
  function showToast(msg) {
    setText($("log-toast"), msg);
    if (state.toastTimer) clearTimeout(state.toastTimer);
    state.toastTimer = setTimeout(() => setText($("log-toast"), ""), 2600);
  }

  async function writeClipboard(text) {
    if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return;
    }
    const ta = rootDoc.createElement("textarea");
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    rootDoc.body.appendChild(ta);
    ta.select();
    const ok = rootDoc.execCommand("copy");
    ta.remove();
    if (!ok) throw new Error("copy_failed");
  }

  async function handleCopySelected() {
    if (state.selection.selected.size === 0) return;
    const text = getCurrentExportText();
    try {
      await writeClipboard(text);
      showToast(t(state.language, "logCopiedToast", { count: state.selection.selected.size }));
    } catch {
      showToast(t(state.language, "logCopyFailedToast"));
    }
  }

  // ── Load & Event Handlers ──────────────────────────────────────────────
  async function loadLogs() {
    try {
      const resp = await ipc.getLogs({ sessionId: null, redacted: state.redacted });
      state.entries = Array.isArray(resp?.entries) ? resp.entries : [];
      renderRows({ stickToBottom: true });
    } catch {
      state.entries = [];
      renderRows({ stickToBottom: true });
    }
  }

  function wireListeners() {
    $("log-session-filter")?.addEventListener("change", (e) => {
      state.selectedSessionId = e.target.value;
      renderRows({ stickToBottom: true });
    });

    $("log-redact-switch")?.addEventListener("change", (e) => {
      state.redacted = Boolean(e.target.checked);
      loadLogs();
    });

    $("btn-log-preview")?.addEventListener("click", () => {
      state.previewVisible = !state.previewVisible;
      renderSelectionAndPreview();
    });

    $("btn-log-copy")?.addEventListener("click", () => {
      handleCopySelected();
    });

    $("btn-log-clear")?.addEventListener("click", (e) => {
      const msg = getClearConfirmMessage(
        state.selectedSessionId || null,
        getSelectedSessionLabel(),
        state.language
      );
      setText($("clear-modal-desc"), msg);
      clearDialog.open(e.currentTarget);
    });

    $("btn-clear-close")?.addEventListener("click", () => clearDialog.close());
    $("btn-clear-cancel")?.addEventListener("click", () => clearDialog.close());
    $("btn-clear-confirm")?.addEventListener("click", async () => {
      try {
        await ipc.clearLogs({ sessionId: state.selectedSessionId || null });
        clearDialog.close();
      } catch {
        clearDialog.close();
      }
    });

    $("btn-log-unread")?.addEventListener("click", () => {
      scrollToBottom();
    });

    $("log-list")?.addEventListener("scroll", () => {
      if (isAtBottom()) {
        updateSeenSequence();
      }
    });

    $("log-list")?.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      state.selection.handleContextMenu(null);
      syncRowSelectedClasses();
      renderSelectionAndPreview();
      openContextMenu(e.clientX, e.clientY);
    });

    // Context menu actions
    $("ctx-copy")?.addEventListener("click", () => {
      hideContextMenu();
      handleCopySelected();
    });
    $("ctx-select-all")?.addEventListener("click", () => {
      hideContextMenu();
      state.selection.selectAllFiltered(getFilteredEntries().map((e) => e.sequence));
      syncRowSelectedClasses();
      renderSelectionAndPreview();
    });
    $("ctx-toggle-preview")?.addEventListener("click", () => {
      hideContextMenu();
      state.previewVisible = !state.previewVisible;
      renderSelectionAndPreview();
    });

    rootDoc.addEventListener("click", (e) => {
      const menu = $("log-context-menu");
      if (menu && !menu.contains(e.target)) {
        hideContextMenu();
      }
    });

    // Scoped Ctrl+A & Ctrl+C & Esc
    rootDoc.addEventListener("keydown", (e) => {
      if (state.isComposing || e.isComposing) return;
      if (e.key === "Escape") {
        hideContextMenu();
        return;
      }
      if ((e.ctrlKey || e.metaKey) && !e.altKey) {
        const k = e.key.toLowerCase();
        if (k === "a" && !clearDialog.isOpen()) {
          e.preventDefault();
          state.selection.selectAllFiltered(getFilteredEntries().map((x) => x.sequence));
          syncRowSelectedClasses();
          renderSelectionAndPreview();
        } else if (k === "c" && !clearDialog.isOpen() && state.selection.selected.size > 0) {
          const activeTag = rootDoc.activeElement?.tagName;
          if (activeTag !== "INPUT" && activeTag !== "TEXTAREA") {
            e.preventDefault();
            handleCopySelected();
          }
        }
      }
    });

    // Cross-window storage sync for system_theme updates
    if (typeof window !== "undefined") {
      window.addEventListener("storage", () => {
        const latest = loadWindowPrefs();
        state.theme = latest.theme;
        state.systemTheme = latest.systemTheme;
        state.language = normalizeLang(latest.language);
        applyThemeAndLang();
        renderRows({ stickToBottom: false });
      });
    }
  }

  async function init() {
    applyThemeAndLang();
    wireListeners();

    await listenEvent("log_appended", (entry) => {
      if (!entry) return;
      if (!state.entries.some((e) => e.sequence === entry.sequence)) {
        state.entries.push(entry);
        // Cap in-memory buffer defensively at 1000 global entries (U-25)
        if (state.entries.length > 1000) {
          state.entries.splice(0, state.entries.length - 1000);
        }
      }
      renderRows({ stickToBottom: false });
    });

    await listenEvent("log_cleared", (payload) => {
      const sid = payload?.session_id ?? null;
      if (sid === null) {
        state.entries = [];
      } else {
        state.entries = state.entries.filter((e) => e.session_id !== sid);
      }
      state.selection.clear();
      renderRows({ stickToBottom: true });
    });

    await listenEvent("theme_or_lang_changed", (settings) => {
      if (!settings) return;
      const latest = loadWindowPrefs();
      state.theme = settings.theme || state.theme;
      state.language = normalizeLang(settings.language || state.language);
      state.systemTheme = latest.systemTheme;
      persistWindowPrefs({
        theme: state.theme,
        language: state.language,
        systemTheme: state.systemTheme,
      });
      applyThemeAndLang();
      renderRows({ stickToBottom: false });
    });

    await loadLogs();
  }

  return {
    state,
    init,
    loadLogs,
    renderRows,
    getCurrentExportText,
  };
}

// Auto-boot in browser LogWindow only
if (typeof window !== "undefined" && typeof document !== "undefined" && document.getElementById("log-list")) {
  const controller = createLogWindowController(document);
  controller.init();
}
