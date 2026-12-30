import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  MESSAGES,
  ALLOWED_LOG_CODES,
  ERROR_CODES,
  APP_NOTICE_CODES,
  t,
  formatLogCode,
  formatNotice,
  formatApiError,
  formatRate,
  formatBytes,
  formatUptime,
} from "../js/i18n.js";
import {
  splitSeriesSegments,
  buildMonotoneCubicBeziers,
  evaluateCubicBezier,
  buildSparklinePathD,
} from "../js/chart.js";
import {
  foldVietnamese,
  matchesSearchQuery,
  patchKeyedList,
  shouldBlockDialogCancel,
  createDialogController,
  OtpInputState,
  ImportDraftModel,
} from "../js/dom.js";
import {
  redactSensitiveText,
  buildLogExportText,
  getClearConfirmMessage,
  LogSelectionModel,
} from "../js/logs.js";
import { setIpcAdapter, ipc } from "../js/ipc.js";
import {
  SLOW_CONNECT_MS,
  pendingStatusKey,
  isLayoutActiveSession,
  sessionStatusKey,
  selectHeroSession,
  findUnknownAttempt,
  resolvePrimaryLayout,
  resolveKeyringProfileName,
  resolveSessionProfile,
  buildValidatedWebUrl,
  buildOtpSubmitFields,
  buildLoginSubmitFields,
  initLoginDraft,
  resolveKeyringSaveModalTarget,
  openPromptWebAuth,
  createAppController,
} from "../js/app.js";

const FORBIDDEN_OLD_BRAND = ["ovpn3", "GUI"].join(" ");
const FORBIDDEN_SIM = ["SIMU", "LATOR"].join("");

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const UI_DIR = path.resolve(__dirname, "..");

// Rà lời gọi t(), hai nhánh điều kiện, bảng id → key và thuộc tính HTML.
function literalTranslationKeys(source) {
  const keys = new Set();
  const collect = (expression) => {
    // Chuỗi trong điều kiện (vd. input.type === "text") không phải khóa dịch.
    const conditional = expression.search(/\?(?![?.])/);
    if (conditional >= 0) expression = expression.slice(conditional + 1);
    for (const match of expression.matchAll(/(["'`])((?:\\.|(?!\1)[^\\])*)\1/g)) {
      if (!match[2].includes("${")) keys.add(match[2]);
    }
  };
  for (const match of source.matchAll(/\bt\(\s*(?:getLang\(\)|[\w.]+)\s*,\s*((?:"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`[^`]*`|\([^()]*\)|[^,()"'`])+)/g)) {
    collect(match[1]);
  }
  for (const match of source.matchAll(/for\s*\(const\s*\[id,\s*key\]\s*of\s*([\s\S]*?)\)\)?\s*(?:\{|setText)/g)) {
    const table = match[1];
    if (table.startsWith("Object.entries({")) {
      for (const entry of table.matchAll(/["'][^"']+["']\s*:\s*([^\n]+)/g)) collect(entry[1]);
    } else {
      for (const entry of table.matchAll(/\[\s*["'][^"']+["']\s*,\s*([^\]]+)\]/g)) collect(entry[1]);
    }
  }
  for (const match of source.matchAll(/\bdata-i18n(?:-[\w-]+)?\s*=\s*(["'])(.*?)\1/g)) keys.add(match[2]);
  return keys;
}

test("T-006: mọi khóa i18n literal trong app.js, logs.js và index.html có cả VI/EN", () => {
  for (const file of ["js/app.js", "js/logs.js", "index.html"]) {
    const source = fs.readFileSync(path.join(UI_DIR, file), "utf8");
    for (const key of literalTranslationKeys(source)) {
      for (const lang of ["vi", "en"]) {
        assert.ok(Object.hasOwn(MESSAGES[lang], key), `${file}: thiếu ${lang}.${key}`);
      }
    }
  }
});

test("T-006: bộ rà khóa dịch nhận lời gọi, nhánh điều kiện và bảng ánh xạ", () => {
  const source = `
    t(lang, "direct"); t(getLang(), 'getter'); t(state.language, flag ? "yes" : "no");
    t(getLang(), input.type === "text" ? "hide" : "show");
    for (const [id, key] of [["heading", "title"], ["save-btn", origin === "import" ? "done" : "save"]]) setText($(id), t(lang, key));
    for (const [id, key] of Object.entries({
      "cancel-btn": "cancel",
    })) { setText($(id), t(getLang(), key)); }
    <span data-i18n="htmlText" data-i18n-aria-label='htmlAria'></span>
  `;
  assert.deepEqual([...literalTranslationKeys(source)].sort(),
    ["direct", "getter", "yes", "no", "hide", "show", "title", "done", "save", "cancel", "htmlText", "htmlAria"].sort());
});

// ── T-M3-I18N-PARITY ────────────────────────────────────────────────────
test("T-M3-I18N-PARITY: 100% VI/EN key parity across UI, 6 log codes, 2 notices, 16 ErrorCodes, aria-labels", () => {
  const viKeys = Object.keys(MESSAGES.vi).sort();
  const enKeys = Object.keys(MESSAGES.en).sort();
  assert.deepEqual(viKeys, enKeys, "VI and EN catalogs must have identical key sets");

  for (const key of viKeys) {
    assert.ok(MESSAGES.vi[key].trim().length > 0, `Empty VI value for key: ${key}`);
    assert.ok(MESSAGES.en[key].trim().length > 0, `Empty EN value for key: ${key}`);
    assert.ok(!MESSAGES.vi[key].includes(FORBIDDEN_OLD_BRAND), `Forbidden brand string in VI.${key}`);
    assert.ok(!MESSAGES.en[key].includes(FORBIDDEN_OLD_BRAND), `Forbidden brand string in EN.${key}`);
    assert.ok(!MESSAGES.vi[key].includes(FORBIDDEN_SIM), `Forbidden simulator string in VI.${key}`);
    assert.ok(!MESSAGES.en[key].includes(FORBIDDEN_SIM), `Forbidden simulator string in EN.${key}`);
  }

  // All 6 allowlist log codes
  assert.equal(ALLOWED_LOG_CODES.length, 6);
  for (const code of ALLOWED_LOG_CODES) {
    assert.ok(MESSAGES.vi[`log.${code}`], `Missing VI log.${code}`);
    assert.ok(MESSAGES.en[`log.${code}`], `Missing EN log.${code}`);
    assert.equal(formatLogCode(code, "vi"), MESSAGES.vi[`log.${code}`]);
    assert.equal(formatLogCode(code, "en"), MESSAGES.en[`log.${code}`]);
  }
  // Unknown/raw log codes fall back strictly to allowlist `unknown`
  assert.equal(formatLogCode("RAW_DAEMON_DUMP", "vi"), MESSAGES.vi["log.unknown"]);

  // Both AppNoticeCodes
  assert.equal(APP_NOTICE_CODES.length, 2);
  for (const notice of APP_NOTICE_CODES) {
    assert.ok(formatNotice(notice, "vi").length > 0);
    assert.ok(formatNotice(notice, "en").length > 0);
  }

  // All 16 ErrorCodes (dto.rs)
  assert.equal(ERROR_CODES.length, 16);
  for (const code of ERROR_CODES) {
    assert.ok(MESSAGES.vi[`error.${code}`], `Missing VI error.${code}`);
    assert.ok(MESSAGES.en[`error.${code}`], `Missing EN error.${code}`);
    const formatted = formatApiError(
      { code, details: code === "ExternalFileRefs" ? ["ca", "tls-auth"] : [] },
      "vi"
    );
    assert.ok(formatted.length > 0);
    if (code === "ExternalFileRefs") {
      assert.ok(formatted.includes("ca, tls-auth"));
    }
  }

  // ARIA labels present in both languages
  const ariaKeys = viKeys.filter((k) => k.startsWith("aria."));
  assert.ok(ariaKeys.length >= 12, "Expected comprehensive ARIA label keys");
  assert.equal(t("vi", "appName"), "ovpn3-gui");
  assert.equal(t("en", "appName"), "ovpn3-gui");

  // Format helpers return "—" on missing data (K-21)
  assert.equal(formatRate(null, "vi"), "—");
  assert.equal(formatBytes(undefined, "en"), "—");
  assert.equal(formatUptime(null), "—");
});

const singularCases = [
  ["statusActiveCount", "{count} active VPNs", "{count} active VPN", "1 VPN đang hoạt động"],
  ["searchManagePlaceholder", "Search in {count} profiles...", "Search in {count} profile...", "Tìm trong 1 profile..."],
  ["searchMatchCount", "{count} matching profiles", "{count} matching profile", "1 profile phù hợp"],
  ["logPreviewCount", "{count} selected lines", "{count} selected line", "1 dòng đã chọn"],
  ["logCopiedToast", "Copied {count} entries.", "Copied {count} entry.", "Đã sao chép 1 mục."],
];
for (const [key, plural, singular, vietnamese] of singularCases) {
  for (const count of [0, 1, 2]) {
    test(`T-M5n: en.${key} count=${count}`, () => {
      assert.equal(t("en", key, { count }), (count === 1 ? singular : plural).replace("{count}", count));
    });
  }
  test(`T-M5n: vi.${key} giữ nguyên ở count=1`, () => {
    assert.equal(t("vi", key, { count: 1 }), vietnamese);
  });
}

for (const total of [0, 1, 2]) {
  for (const selected of [0, 1]) {
    test(`T-M5n-2: en.logStatusSummary total=${total} selected=${selected}`, () => {
      const noun = total === 1 ? "event" : "events";
      assert.equal(t("en", "logStatusSummary", { total, selected }), `${total} ${noun} · ${selected} selected`);
    });
  }
}
for (const selected of [0, 1]) {
  test(`T-M5n-2: vi.logStatusSummary total=1 selected=${selected}`, () => {
    assert.equal(t("vi", "logStatusSummary", { total: 1, selected }), `1 sự kiện · Đã chọn ${selected}`);
  });
}

test("T-M5n: list-status-label hiển thị tiếng Anh số ít với một VPN đã lên", () => {
  const { byId, ctrl } = createControllerHarness();
  ctrl.applySnapshot(baseSnapshot({
    settings: { language: "en" },
    layout_count: 1,
    recommended_layout: "list",
    list_browse_mode: true,
    sessions: [{ session_id: "/s/1", config_path: "/c/1", config_name: "A", phase: "connected", is_external: false, can_stop: true }],
  }));
  assert.equal(byId.get("list-status-label").textContent, "1 active VPN");
});

// ── T-M3-VI-FOLD ────────────────────────────────────────────────────────
test("T-M3-VI-FOLD: Vietnamese diacritic folding search matches Hà Nội / Đà Nẵng", () => {
  assert.equal(foldVietnamese("Hà Nội · Nội bộ"), "ha noi · noi bo");
  assert.equal(foldVietnamese("Đà Nẵng · Atlas"), "da nang · atlas");
  assert.equal(foldVietnamese("ĐĂNG NHẬP"), "dang nhap");

  assert.equal(matchesSearchQuery("Hà Nội · Nội bộ", "ha noi"), true);
  assert.equal(matchesSearchQuery("Đà Nẵng · Atlas", "da nang"), true);
  assert.equal(matchesSearchQuery("Sài Gòn · Studio", "sai gon"), true);
  assert.equal(matchesSearchQuery("Kế toán · ERP", "ke toan"), true);
  assert.equal(matchesSearchQuery("Phòng lab · Dev", "phong lab"), true);
  assert.equal(matchesSearchQuery("Hà Nội · Nội bộ", "da nang"), false);
});

// ── T-M3-CHART-MONOTONE ─────────────────────────────────────────────────
test("T-M3-CHART-MONOTONE: Fritsch-Carlson curve has zero overshoot, breaks on null gaps, never fabricates zeros", () => {
  // Sharp step data that causes overshoot in naive Catmull-Rom/natural splines
  const stepPoints = [
    { x: 0, y: 10 },
    { x: 1, y: 10 },
    { x: 2, y: 1000 },
    { x: 3, y: 1000 },
    { x: 4, y: 50 },
    { x: 5, y: 50 },
  ];
  const beziers = buildMonotoneCubicBeziers(stepPoints);
  assert.equal(beziers.length, stepPoints.length - 1);

  for (const curve of beziers) {
    const segMin = Math.min(curve.p0.y, curve.p1.y);
    const segMax = Math.max(curve.p0.y, curve.p1.y);
    for (let step = 0; step <= 40; step++) {
      const { y } = evaluateCubicBezier(curve, step / 40);
      assert.ok(
        y >= segMin - 1e-6 && y <= segMax + 1e-6,
        `Overshoot detected: y=${y} outside [${segMin}, ${segMax}]`
      );
    }
  }

  // Gap breaks on null without fabricating zeros
  const pointsWithGap = [
    { ts_ms: 1_700_000_000_000, down_bps: 500_000, up_bps: 60_000 },
    { ts_ms: 1_700_000_001_000, down_bps: 750_000, up_bps: 90_000 },
    { ts_ms: 1_700_000_002_000, down_bps: null, up_bps: null },
    { ts_ms: 1_700_000_003_000, down_bps: 620_000, up_bps: 70_000 },
    { ts_ms: 1_700_000_004_000, down_bps: 810_000, up_bps: 95_000 },
  ];
  const downSegments = splitSeriesSegments(pointsWithGap, "down_bps");
  assert.equal(downSegments.length, 2, "Null sample must split into 2 disconnected segments");
  assert.equal(downSegments[0].length, 2);
  assert.equal(downSegments[1].length, 2);
  for (const seg of downSegments) {
    for (const pt of seg) {
      assert.ok(pt.y > 0, "Must never fabricate zero values for null gaps");
    }
  }

  // Sparkline SVG path has two separate M move commands for the two segments
  const d = buildSparklinePathD(pointsWithGap, "down_bps", 116, 28);
  const moveCount = (d.match(/\bM\s/g) || []).length;
  assert.equal(moveCount, 2, "SVG path must break cleanly across null gap");
});

// ── T-M3-OTP-FLEX ───────────────────────────────────────────────────────
test("T-M3-OTP-FLEX: 6-box default, preserves leading zeros '001234', auto-expands on 8-char paste '01234567' without truncation", () => {
  const otp = new OtpInputState();
  otp.reset({ sessionId: "/fixture/session/2", round: 1 });

  assert.equal(otp.mode, "boxes");
  assert.equal(otp.canSubmit(), false);

  // Partial input cannot submit (K-12: button stays bright, does not submit)
  otp.setBoxChar(0, "0");
  otp.setBoxChar(1, "0");
  assert.equal(otp.canSubmit(), false);

  // Paste 6-char code with leading zeros
  const res6 = otp.handlePaste("001234", 0);
  assert.equal(res6.switchedToFlex, false);
  assert.equal(otp.mode, "boxes");
  assert.equal(otp.canSubmit(), true);
  assert.equal(otp.getValue(), "001234");

  // Paste 8-char code with leading zero -> auto-expands without truncation (P-10)
  const res8 = otp.handlePaste("01234567", 0);
  assert.equal(res8.switchedToFlex, true);
  assert.equal(otp.mode, "flex");
  assert.equal(otp.canSubmit(), true);
  assert.equal(otp.getValue(), "01234567");

  // Clear secrets wipes value
  otp.clearSecrets();
  assert.equal(otp.getValue(), "");
  assert.equal(otp.canSubmit(), false);
});

// ── T-M3-LOG-REDACT-SELECT ──────────────────────────────────────────────
test("T-M3-LOG-REDACT-SELECT: redaction hides profile/account/tun0/host/IP; preview == clipboard; Ctrl+A scoped; Clear scope text", () => {
  const rawSensitive = "profile=CorpVPN user=demo@example.test tun0 vpn1.example.test:1194 192.0.2.40";
  const redacted = redactSensitiveText(rawSensitive, "vi");
  assert.ok(!redacted.includes("CorpVPN"));
  assert.ok(!redacted.includes("demo@example.test"));
  assert.ok(!redacted.includes("tun0"));
  assert.ok(!redacted.includes("vpn1.example.test"));
  assert.ok(!redacted.includes("192.0.2.40"));
  assert.ok(redacted.includes("[đã ẩn]"));

  const entries = [
    {
      sequence: 1,
      timestamp_ms: 1700000001000,
      alias: "Hà Nội · tun0 · 198.51.100.5",
      code: "connected",
      session_id: "/s/1",
    },
    {
      sequence: 2,
      timestamp_ms: 1700000002000,
      alias: "Đà Nẵng · vpn2.example.test",
      code: "waiting",
      session_id: "/s/2",
    },
    {
      sequence: 3,
      timestamp_ms: 1700000003000,
      alias: "Hà Nội · tun0 · 198.51.100.5",
      code: "reconnecting",
      session_id: "/s/1",
    },
  ];

  // Selection behavior: Ctrl+Click, Shift+Click, Right-click preserves multi-select, Ctrl+A scoped
  const sel = new LogSelectionModel();
  const allSeqs = entries.map((e) => e.sequence);
  sel.handleClick(1, allSeqs, {});
  sel.handleClick(3, allSeqs, { shiftKey: true });
  assert.deepEqual([...sel.selected].sort(), [1, 2, 3]);

  // Right-click on already selected item keeps full selection intact
  sel.handleContextMenu(2);
  assert.deepEqual([...sel.selected].sort(), [1, 2, 3]);

  // Scoped Ctrl+A when filtered to session /s/1 selects ONLY [1, 3]
  const filteredS1 = entries.filter((e) => e.session_id === "/s/1");
  sel.selectAllFiltered(filteredS1.map((e) => e.sequence));
  assert.deepEqual([...sel.selected].sort(), [1, 3]);

  // Preview text == Clipboard export text & redacted hides sensitive data
  const previewText = buildLogExportText(filteredS1, sel.selected, { redacted: true, lang: "vi" });
  const clipboardText = buildLogExportText(filteredS1, sel.selected, { redacted: true, lang: "vi" });
  assert.equal(previewText, clipboardText);
  assert.ok(!previewText.includes("Hà Nội"));
  assert.ok(!previewText.includes("tun0"));
  assert.ok(!previewText.includes("198.51.100.5"));
  assert.ok(previewText.includes("[VPN 1]"));

  // Scoped Clear confirm text distinguishes 1 session vs all sessions
  const clearOneVi = getClearConfirmMessage("/s/1", "VPN 1", "vi");
  const clearAllVi = getClearConfirmMessage(null, "", "vi");
  assert.ok(clearOneVi.includes("VPN 1"));
  assert.notEqual(clearOneVi, clearAllVi);
  assert.ok(clearAllVi.includes("tất cả phiên"));

  const clearOneEn = getClearConfirmMessage("/s/1", "VPN 1", "en");
  const clearAllEn = getClearConfirmMessage(null, "", "en");
  assert.ok(clearOneEn.includes("VPN 1"));
  assert.ok(clearAllEn.toLowerCase().includes("every session"));
});

// ── T-M3-DOM-MODAL & T-M3-FILTER-SWITCH ─────────────────────────────────
function createMiniNode(tag = "div") {
  const listeners = new Map();
  const node = {
    tagName: tag.toUpperCase(),
    dataset: {},
    children: [],
    parentNode: null,
    textContent: "",
    open: false,
    isConnected: true,
    focused: false,
    classList: {
      set: new Set(),
      add(c) { this.set.add(c); },
      remove(c) { this.set.delete(c); },
      toggle(c, force) {
        if (force === undefined) {
          if (this.set.has(c)) this.set.delete(c);
          else this.set.add(c);
        } else if (force) this.set.add(c);
        else this.set.delete(c);
      },
      contains(c) { return this.set.has(c); },
    },
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, []);
      listeners.get(type).push(fn);
    },
    dispatchEvent(event) {
      for (const fn of listeners.get(event.type) || []) fn(event);
      return !event.defaultPrevented;
    },
    showModal() { this.open = true; },
    close() {
      if (this.open) {
        this.open = false;
        setTimeout(() => this.dispatchEvent({ type: "close", defaultPrevented: false, preventDefault() { this.defaultPrevented = true; } }), 0);
      }
    },
    focus() { this.focused = true; },
    remove() {
      if (this.parentNode) {
        this.parentNode.children = this.parentNode.children.filter((c) => c !== this);
        this.parentNode = null;
      }
    },
    insertBefore(child, ref) {
      if (child.parentNode) child.remove();
      child.parentNode = this;
      if (!ref) {
        this.children.push(child);
      } else {
        const idx = this.children.indexOf(ref);
        if (idx >= 0) this.children.splice(idx, 0, child);
        else this.children.push(child);
      }
    },
  };
  return node;
}

test("T-M3-DOM-MODAL: telemetry_tick updates metrics only and NEVER resets active input or open <dialog>", () => {
  const byId = new Map();
  const makeEl = (id, tag = "div") => {
    const el = createMiniNode(tag);
    el.id = id;
    el.value = "";
    el.setAttribute = () => {};
    el.querySelector = () => null;
    el.querySelectorAll = () => [];
    byId.set(id, el);
    return el;
  };
  for (const id of [
    "hero-down-rate",
    "hero-up-rate",
    "hero-rx-total",
    "hero-tx-total",
    "hero-uptime",
    "hero-profile-name",
    "hero-device",
    "hero-server-dd",
    "hero-proto-dd",
    "hero-status-head",
    "hero-status-label",
    "hero-reconnect-notice",
    "view-hero",
    "view-list",
    "main-footbar",
    "top-status-pill",
    "top-status-dot",
    "top-status-text",
    "banners",
  ]) {
    makeEl(id, "div");
  }
  const searchInput = makeEl("list-search-input", "input");
  searchInput.value = "ha noi";
  const otpDialog = makeEl("dialog-otp", "dialog");
  const mockDoc = {
    documentElement: { dataset: {}, lang: "vi" },
    title: "",
    activeElement: searchInput,
    hidden: false,
    getElementById: (id) => byId.get(id) || null,
    createElement: (tag) => createMiniNode(tag),
    addEventListener: () => {},
  };

  const ctrl = createAppController(mockDoc);
  ctrl.applySnapshot({
    profiles: [{ id: "/c/1", path: "/c/1", name: "Hà Nội", usable: true, favorite: true, saved: false, saved_suspect: false, username: "demo", server: "vpn1.test", protocol: "udp", auth_kind: "login" }],
    sessions: [{ session_id: "/s/1", config_path: "/c/1", config_name: "Hà Nội", phase: "connected", device_name: "tun0", connected_to: "vpn1.test", session_created: 1700000000, is_external: false, can_stop: true, rx_bytes: 1000, tx_bytes: 200, down_bps: 1024, up_bps: 512 }],
    attempts: [],
    layout_count: 1,
    recommended_layout: "hero",
    list_browse_mode: false,
    auth_prompts: [],
    errors: [],
    app_notices: [],
    settings: { theme: "dark", language: "vi", minimize_to_tray: true, favorites: [] },
    autostart_enabled: false,
    tray_available: true,
    system_theme: "dark",
    readonly: false,
  });

  // Open OTP dialog manually and simulate active typing in searchInput
  otpDialog.showModal();
  assert.equal(otpDialog.open, true);

  // Fire telemetry_tick -> metrics update, open dialog and active input remain intact
  ctrl.applyTelemetryTick({
    sessions: [
      {
        session_id: "/s/1",
        rx_bytes: 5_242_880,
        tx_bytes: 1_048_576,
        down_bps: 2_097_152,
        up_bps: 262_144,
        points: [{ ts_ms: 1700000001000, down_bps: 2_097_152, up_bps: 262_144 }],
      },
    ],
  });

  assert.equal(byId.get("hero-down-rate").textContent, "2,00 MB/s");
  assert.equal(byId.get("hero-up-rate").textContent, "256 KB/s");
  assert.equal(otpDialog.open, true, "telemetry_tick must NEVER close an open <dialog>");
  assert.equal(searchInput.value, "ha noi", "telemetry_tick must NEVER reset active input value");
});

test("T-M3-FILTER-SWITCH: patchKeyedList preserves node identity and active inputs across filter updates", () => {
  const container = createMiniNode("div");
  const createdCount = { n: 0 };

  const items1 = [
    { id: "/c/1", name: "Hà Nội" },
    { id: "/c/2", name: "Đà Nẵng" },
    { id: "/c/3", name: "Sài Gòn" },
  ];
  patchKeyedList(
    container,
    items1,
    (x) => x.id,
    () => {
      createdCount.n += 1;
      return createMiniNode("div");
    },
    (el, x) => { el.textContent = x.name; }
  );
  assert.equal(createdCount.n, 3);
  const originalSecondNode = container.children[1];
  originalSecondNode.focused = true;

  // Filter switch narrows to only Đà Nẵng -> reuses EXACT same DOM node without destroying it!
  patchKeyedList(
    container,
    [items1[1]],
    (x) => x.id,
    () => {
      createdCount.n += 1;
      return createMiniNode("div");
    },
    (el, x) => { el.textContent = x.name; }
  );
  assert.equal(container.children.length, 1);
  assert.equal(container.children[0], originalSecondNode, "Keyed DOM node must be reused in-place");
  assert.equal(originalSecondNode.focused, true);
  assert.equal(createdCount.n, 3, "Must not recreate existing keyed DOM node");
});

// ── T-M3-DIALOG-ESC-IME ─────────────────────────────────────────────────
test("T-M3-DIALOG-ESC-IME: <dialog> blocks Esc cancel while isComposing and restores focus to opener on close", async () => {
  const dialogEl = createMiniNode("dialog");
  const openerBtn = createMiniNode("button");
  let composing = true;

  const ctrl = createDialogController(dialogEl, {
    getIsComposing: () => composing,
  });

  ctrl.open(openerBtn);
  assert.equal(ctrl.isOpen(), true);
  assert.equal(shouldBlockDialogCancel({ isComposing: false }, true), true);
  assert.equal(shouldBlockDialogCancel({ isComposing: true }, false), true);
  assert.equal(shouldBlockDialogCancel({ isComposing: false }, false), false);

  // Fire cancel while IME composing -> MUST call preventDefault()
  const evComposing = {
    type: "cancel",
    isComposing: true,
    defaultPrevented: false,
    preventDefault() { this.defaultPrevented = true; },
  };
  dialogEl.dispatchEvent(evComposing);
  assert.equal(evComposing.defaultPrevented, true, "Esc cancel must be blocked during IME composition");
  assert.equal(ctrl.isOpen(), true);

  // After composition ends -> cancel allowed, close restores focus to opener
  composing = false;
  const evReady = {
    type: "cancel",
    isComposing: false,
    defaultPrevented: false,
    preventDefault() { this.defaultPrevented = true; },
  };
  dialogEl.dispatchEvent(evReady);
  assert.equal(evReady.defaultPrevented, false);

  ctrl.close();
  assert.equal(ctrl.isOpen(), false);
  await new Promise((r) => setTimeout(r, 0));
  assert.equal(openerBtn.focused, true, "Focus must return to dialog opener on close");
});

// ── T-M3-IMPORT-DRAFT-RESET ─────────────────────────────────────────────
test("T-M3-IMPORT-DRAFT-RESET: import draft parses preview metadata and resets completely on cancel", () => {
  const draft = new ImportDraftModel();
  assert.equal(draft.active, false);

  draft.loadPreview("/tmp/office.ovpn", {
    filename: "office.ovpn",
    suggested_name: "office",
    remotes: ["vpn.example.test:1194 (udp)"],
    auth_user_pass: true,
    static_challenge: true,
  });
  assert.equal(draft.active, true);
  assert.equal(draft.filename, "office.ovpn");
  assert.equal(draft.name, "office");
  assert.equal(draft.server, "vpn.example.test:1194");
  assert.equal(draft.protocol, "UDP");
  assert.equal(draft.authUserPass, true);
  assert.equal(draft.staticChallenge, true);
  draft.favorite = true;
  draft.error = { code: "DuplicateConfigName", details: [] };

  draft.reset();
  assert.equal(draft.active, false);
  assert.equal(draft.path, null);
  assert.equal(draft.filename, "");
  assert.equal(draft.name, "");
  assert.equal(draft.server, "—");
  assert.equal(draft.protocol, "—");
  assert.equal(draft.favorite, false);
  assert.equal(draft.error, null);
});

// ── T-M3-IPC-CONTRACT & DESIGN-C INVARIANTS ─────────────────────────────
test("T-M3-CONTRACT-INVARIANTS: exact camelCase IPC calls, 4 settings only, layout rules, zero forbidden strings", async () => {
  // Verify IPC camelCase argument mapping
  const calls = [];
  setIpcAdapter({
    async invoke(cmd, args) {
      calls.push({ cmd, args });
      return null;
    },
    async listen() {
      return () => {};
    },
  });

  await ipc.connectProfile("/fixture/config/1");
  await ipc.disconnectSession("/fixture/session/1");
  await ipc.cancelAttempt("/fixture/config/1");
  await ipc.submitAuth({ sessionId: "/fixture/session/1", round: 1, fields: { password: "x" }, remember: false });
  await ipc.setListBrowseMode(true);
  await ipc.getLogs({ sessionId: null, redacted: true });
  await ipc.exportLogsText({ sessionId: null, sequences: [1, 2], redacted: true });

  assert.deepEqual(calls[0], { cmd: "connect_profile", args: { configPath: "/fixture/config/1" } });
  assert.deepEqual(calls[1], { cmd: "disconnect_session", args: { sessionId: "/fixture/session/1" } });
  assert.deepEqual(calls[2], { cmd: "cancel_attempt", args: { configPath: "/fixture/config/1" } });
  assert.deepEqual(calls[3].cmd, "submit_auth");
  assert.deepEqual(Object.keys(calls[3].args).sort(), ["fields", "remember", "round", "sessionId"]);
  assert.deepEqual(calls[4], { cmd: "set_list_browse_mode", args: { enabled: true } });
  assert.deepEqual(calls[5], { cmd: "get_logs", args: { sessionId: null, redacted: true } });
  assert.deepEqual(calls[6], { cmd: "export_logs_text", args: { sessionId: null, sequences: [1, 2], redacted: true } });

  // Verify layout & helper rules
  assert.equal(resolvePrimaryLayout({ recommended_layout: "hero", list_browse_mode: false, sessions: [{}] }), "hero");
  assert.equal(resolvePrimaryLayout({ recommended_layout: "hero", list_browse_mode: true, sessions: [{}] }), "list");
  assert.equal(resolvePrimaryLayout({ recommended_layout: "list", list_browse_mode: false, sessions: [] }), "list");
  assert.equal(
    resolveKeyringProfileName({ profiles: [{ path: "/fixture/config/1", name: "Văn phòng 01" }] }, "/fixture/config/1"),
    "Văn phòng 01"
  );
  assert.equal(buildValidatedWebUrl({ web_host: "sso.example.test", web_port: 443 }), "https://sso.example.test");
  assert.equal(buildValidatedWebUrl({ web_host: "sso.example.test", web_port: 8443 }), "https://sso.example.test:8443");

  // Verify K-09: Settings view has EXACTLY 4 setting rows
  const indexHtml = fs.readFileSync(path.join(UI_DIR, "index.html"), "utf8");
  const settingsMatch = indexHtml.match(/<section[^>]*id="view-settings"[\s\S]*?<\/section>/);
  assert.ok(settingsMatch, "Settings view section must exist");
  const settingRows = settingsMatch[0].match(/class="setting-row"/g) || [];
  assert.equal(settingRows.length, 4, "Settings must contain EXACTLY 4 options (K-09)");
  assert.ok(!/auto_compat|allow_weak_compat|compression/i.test(settingsMatch[0]));
  assert.ok(!indexHtml.includes("closedby"), "<dialog> must never use closedby (U-07)");

  // Verify K-01: Zero occurrences of old brand or simulator string across all UI files
  const walk = (dir) => {
    const out = [];
    for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, ent.name);
      if (ent.isDirectory()) {
        if (ent.name === "fonts") continue;
        out.push(...walk(full));
      } else if (/\.(html|css|js|mjs|svg)$/i.test(ent.name)) {
        out.push(full);
      }
    }
    return out;
  };
  for (const file of walk(UI_DIR)) {
    const content = fs.readFileSync(file, "utf8");
    assert.ok(!content.includes(FORBIDDEN_OLD_BRAND), `Forbidden old brand found in ${file}`);
    assert.ok(!content.includes(FORBIDDEN_SIM), `Forbidden simulator string found in ${file}`);
  }
});

// ── Helper: Minimal DOM Harness for App Controller Tests ────────────────
function createControllerHarness(extraIds = []) {
  const byId = new Map();
  const enhanceNode = (node) => {
    node.value = "";
    node.checked = false;
    node.disabled = false;
    node.title = "";
    node.getBoundingClientRect = () => ({ top: 0, bottom: 0 });
    node.type = node.tagName === "INPUT" ? "text" : "";
    let _className = "";
    Object.defineProperty(node, "className", {
      get() {
        return Array.from(node.classList.set).join(" ");
      },
      set(v) {
        _className = String(v || "");
        node.classList.set.clear();
        for (const cls of _className.split(/\s+/).filter(Boolean)) {
          node.classList.set.add(cls);
        }
      },
    });
    let _innerHTML = "";
    Object.defineProperty(node, "innerHTML", {
      get() {
        return _innerHTML;
      },
      set(html) {
        _innerHTML = String(html || "");
        node.children = [];
        // Lightweight stub parser for class="... js-..." elements used in tests
        const tagRe = /<(div|span|button|svg|path|input|label)\b([^>]*)>/gi;
        let m;
        while ((m = tagRe.exec(_innerHTML)) !== null) {
          const child = enhanceNode(createMiniNode(m[1]));
          const clsMatch = /class="([^"]+)"/i.exec(m[2]);
          if (clsMatch) child.className = clsMatch[1];
          node.insertBefore(child, null);
        }
      },
    });
    node.attributes = new Map();
    node.setAttribute = (k, v) => { node.attributes.set(k, String(v)); };
    node.getAttribute = (k) => node.attributes.get(k) ?? null;
    node.appendChild = (ch) => { node.insertBefore(ch, null); return ch; };
    const matches = (n, sel) => {
      if (sel.startsWith(".")) return n.classList?.contains(sel.slice(1));
      return n.tagName === sel.toUpperCase();
    };
    node.querySelector = (sel) => {
      const walk = (r) => {
        for (const c of r.children || []) {
          if (matches(c, sel)) return c;
          const d = walk(c);
          if (d) return d;
        }
        return null;
      };
      return walk(node);
    };
    node.querySelectorAll = (sel) => {
      const out = [];
      const walk = (r) => {
        for (const c of r.children || []) {
          if (matches(c, sel)) out.push(c);
          walk(c);
        }
      };
      walk(node);
      return out;
    };
    return node;
  };

  const makeEl = (id, tag = "div") => {
    const el = enhanceNode(createMiniNode(tag));
    el.id = id;
    byId.set(id, el);
    return el;
  };

  const baseIds = [
    "banners",
    "top-status-pill",
    "top-status-dot",
    "top-status-text",
    "main-footbar",
    "menu-add-profile",
    "view-hero",
    "view-list",
    "view-auth",
    "view-manage",
    "view-detail",
    "view-import",
    "view-settings",
    "view-help",
    "hero-status-head",
    "hero-status-label",
    "hero-profile-name",
    "hero-access-unverified",
    "hero-device",
    "hero-uptime",
    "hero-reconnect-notice",
    "hero-reconnect-line1",
    "hero-reconnect-line2",
    "hero-server-dd",
    "hero-proto-dd",
    "hero-down-rate",
    "hero-up-rate",
    "hero-rx-total",
    "hero-tx-total",
    "btn-hero-disconnect",
    "btn-connect-more",
    "list-status-head",
    "list-status-label",
    "list-active-sessions",
    "list-empty-state",
    "list-profiles-block",
    "list-profiles-rows",
    "list-search-empty",
    "btn-empty-pick",
    "btn-manage-add",
    "auth-heading",
    "auth-login-form",
    "auth-typed-form",
    "auth-web-panel",
    "auth-profile-name",
    "auth-profile-sub",
    "auth-keyring-locked-callout",
    "auth-keyring-locked-text",
    "btn-auth-keyring-once",
    "auth-error-callout",
    "auth-error-text",
    "btn-auth-use-saved",
    "auth-username-field",
    "auth-password-field",
    "auth-password-wrap",
    "icon-eye-open",
    "icon-eye-off",
    "btn-toggle-password",
    "btn-auth-submit",
    "auth-typed-profile-name",
    "auth-typed-profile-sub",
    "auth-typed-note",
    "auth-typed-error-callout",
    "auth-typed-error-text",
    "auth-typed-fields",
    "btn-auth-typed-submit",
    "auth-web-profile-name",
    "auth-web-url",
    "btn-auth-web-open",
    "otp-profile-name",
    "otp-username",
    "otp-error-msg",
    "otp-error-callout",
    "btn-otp-close",
    "btn-auth-cancel",
    "btn-auth-back",
    "btn-otp-cancel",
    "btn-otp-confirm",
    "keyring-profile-name",
    "keyring-username",
    "btn-keyring-retry",
    "btn-keyring-once",
    "btn-delete-confirm",
    "btn-forget-confirm",
    "detail-name",
    "detail-status", "detail-compression", "detail-password-unsaved",
    "detail-server-dd",
    "detail-proto-dd",
    "detail-cred-state",
    "btn-detail-forget",
    "btn-detail-star",
    "btn-detail-delete",
    "btn-detail-action",
    "setting-theme",
    "setting-lang",
    "setting-autostart",
    "setting-tray",
  ];
  for (const id of [...baseIds, ...extraIds]) {
    const tag = id.includes("dialog-")
      ? "dialog"
      : ["auth-username", "auth-password", "auth-remember", "otp-flex-input", "setting-autostart", "setting-tray"].includes(id)
        ? "input"
        : ["setting-theme", "setting-lang"].includes(id)
          ? "select"
          : id.startsWith("btn-") || id.startsWith("menu-")
            ? "button"
            : "div";
    makeEl(id, tag);
  }
  for (const dlgId of ["dialog-app-panel", "dialog-otp", "dialog-keyring", "dialog-delete", "dialog-forget", "dialog-quit"]) {
    makeEl(dlgId, "dialog");
  }
  makeEl("auth-username", "input");
  makeEl("auth-password", "input");
  makeEl("auth-remember", "input");
  makeEl("otp-flex-input", "input");

  const docListeners = new Map();
  const mockDoc = {
    documentElement: { dataset: {}, lang: "vi" },
    title: "",
    activeElement: null,
    hidden: false,
    getElementById: (id) => byId.get(id) || null,
    createElement: (tag) => enhanceNode(createMiniNode(tag)),
    addEventListener: (type, fn) => {
      if (!docListeners.has(type)) docListeners.set(type, []);
      docListeners.get(type).push(fn);
    },
    dispatchEvent(event) { for (const fn of docListeners.get(event.type) || []) fn(event); },
  };

  const ctrl = createAppController(mockDoc);
  ctrl.wireListeners();
  return { byId, mockDoc, ctrl };
}

function baseSnapshot(overrides = {}) {
  return {
    freshness: "verified",
    verified_at_ms: 1700000000000,
    pending_keyring_save: null,
    profiles: [
      {
        id: "/c/1",
        path: "/c/1",
        name: "vpn-office",
        usable: true,
        favorite: true,
        remember: true,
        can_auto_fill: false,
        saved: true,
        saved_suspect: false,
        username: "phuoc",
        server: "vpn.corp.test",
        protocol: "udp",
        auth_kind: "login",
      },
    ],
    sessions: [],
    attempts: [],
    layout_count: 0,
    recommended_layout: "list",
    list_browse_mode: false,
    auth_prompts: [],
    errors: [],
    app_notices: [],
    settings: { theme: "dark", language: "vi", minimize_to_tray: true, favorites: ["/c/1"] },
    autostart_enabled: false,
    tray_available: true,
    system_theme: "dark",
    readonly: false,
    ...overrides,
  };
}

// ── T-M4B-HERO-SELECTOR (F09) ───────────────────────────────────────────
test("T-M4B-HERO-SELECTOR (F09): selectHeroSession picks Connected B over Paused A / External Waiting A and fixes non-connected label", () => {
  const pausedA = {
    session_id: "/s/paused-a",
    config_path: "/c/a",
    config_name: "Paused A",
    phase: "paused",
    device_name: "tun9",
    connected_to: "paused.test",
    session_created: 1700000000,
    access_unverified: false,
    is_external: false,
    can_stop: true,
    rx_bytes: 100,
    tx_bytes: 50,
    down_bps: 0,
    up_bps: 0,
  };
  const externalWaiting = {
    ...pausedA,
    session_id: "/s/ext-wait",
    config_name: "External Waiting",
    phase: "waiting",
    is_external: true,
  };
  const connectedB = {
    session_id: "/s/conn-b",
    config_path: "/c/1",
    config_name: "Connected B",
    phase: "connected",
    device_name: "tun0",
    connected_to: "vpn.corp.test",
    session_created: 1700000100,
    access_unverified: false,
    is_external: true,
    can_stop: true,
    rx_bytes: 2048,
    tx_bytes: 1024,
    down_bps: 4096,
    up_bps: 2048,
  };

  assert.equal(isLayoutActiveSession(pausedA), false);
  assert.equal(isLayoutActiveSession(externalWaiting), false);
  assert.equal(isLayoutActiveSession(connectedB), true);
  assert.equal(isLayoutActiveSession({ ...externalWaiting, is_external: false }), true);

  const snap = baseSnapshot({
    sessions: [pausedA, connectedB],
    layout_count: 1,
    recommended_layout: "hero",
  });
  assert.equal(selectHeroSession(snap)?.session_id, "/s/conn-b");
  assert.equal(
    selectHeroSession({ sessions: [externalWaiting, connectedB] })?.session_id,
    "/s/conn-b"
  );

  // Verify Hero DOM, action target, and telemetry tick all target Connected B
  const { byId, ctrl } = createControllerHarness();
  ctrl.applySnapshot(snap);
  assert.equal(byId.get("hero-profile-name").textContent, "Connected B");
  assert.equal(byId.get("hero-status-label").textContent, t("vi", "statusConnected"));
  assert.equal(byId.get("btn-hero-disconnect").dataset.target, "/s/conn-b");

  ctrl.applyTelemetryTick({
    sessions: [
      { session_id: "/s/paused-a", rx_bytes: 0, tx_bytes: 0, down_bps: 0, up_bps: 0, points: [] },
      { session_id: "/s/conn-b", rx_bytes: 8192, tx_bytes: 4096, down_bps: 1048576, up_bps: 524288, points: [] },
    ],
  });
  assert.equal(byId.get("hero-down-rate").textContent, "1,00 MB/s");

  // Unknown or paused phase must NEVER falsely display "Đã kết nối" / "Connected"
  ctrl.applySnapshot(
    baseSnapshot({
      sessions: [{ ...pausedA, phase: "paused" }],
      layout_count: 1,
      recommended_layout: "hero",
    })
  );
  assert.equal(byId.get("hero-status-label").textContent, t("vi", "statusPaused"));
  assert.notEqual(byId.get("hero-status-label").textContent, t("vi", "statusConnected"));

  ctrl.applySnapshot(
    baseSnapshot({
      sessions: [{ ...pausedA, phase: "mystery_phase" }],
      layout_count: 1,
      recommended_layout: "hero",
    })
  );
  assert.equal(byId.get("hero-status-label").textContent, t("vi", "statusUnknown"));
  assert.notEqual(byId.get("hero-status-label").textContent, t("vi", "statusConnected"));
});

// ── T-M4B-LOG-RIGHT-CLICK (F15) ─────────────────────────────────────────
test("T-M4B-LOG-RIGHT-CLICK (F15): handleContextMenu preserves selection on selected row, unselected row, and empty area", () => {
  const sel = new LogSelectionModel();
  const visible = [1, 2, 3, 4];

  // Select [1, 2]
  sel.handleClick(1, visible, {});
  sel.handleClick(2, visible, { ctrlKey: true });
  assert.deepEqual([...sel.selected].sort(), [1, 2]);

  // (a) Right-click selected row -> stays [1, 2]
  sel.handleContextMenu(2);
  assert.deepEqual([...sel.selected].sort(), [1, 2]);

  // (b) Right-click UNSELECTED row 3 -> MUST stay [1, 2]!
  sel.handleContextMenu(3);
  assert.deepEqual([...sel.selected].sort(), [1, 2]);

  // (c) Right-click empty area -> MUST stay [1, 2]!
  sel.handleContextMenu(null);
  assert.deepEqual([...sel.selected].sort(), [1, 2]);

  // (d) With empty selection, right-click does not mutate selection unexpectedly
  sel.clear();
  sel.handleContextMenu(3);
  assert.deepEqual([...sel.selected], []);
});

// ── T-M4B-SLOT-AUTH-OTP-TYPED (F01 / Opus P0-1) ─────────────────────────
test("T-M4B-SLOT-AUTH-OTP-TYPED (F01): slot-aware OTP, login, auth_rejected & typed non-VPN prompts", async () => {
  const calls = [];
  setIpcAdapter({
    async invoke(cmd, args) {
      calls.push({ cmd, args });
      return null;
    },
    async listen() {
      return () => {};
    },
  });

  // 1. Slot-aware OTP: sends ONLY exact slot name `static_challenge`, NOT 3 guessed keys
  const otpPrompt = {
    session_id: "/s/otp-1",
    round: 2,
    step: "otp",
    slots: [
      { name: "static_challenge", label: "Challenge", purpose: "ChallengeStatic", echo: false, secret: true },
    ],
    keyring_locked_read: false,
    can_use_saved_unbound: false,
    web_auth_handle: null,
    username: "phuoc",
    error_code: null,
    web_host: null,
    web_port: null,
    keyring_locked_profile: null,
  };
  assert.deepEqual(buildOtpSubmitFields(otpPrompt, "001234"), { static_challenge: "001234" });
  assert.deepEqual(Object.keys(buildOtpSubmitFields(otpPrompt, "001234")), ["static_challenge"]);

  // Legacy empty-slots fixture fallback still works
  assert.deepEqual(buildOtpSubmitFields({ step: "otp", slots: [] }, "001234"), {
    dynamic_challenge: "001234",
    static_challenge: "001234",
    response: "001234",
  });

  // End-to-end controller OTP submit uses exact slot name
  const { byId, ctrl } = createControllerHarness();
  ctrl.applySnapshot(
    baseSnapshot({
      sessions: [{ session_id: "/s/otp-1", config_path: "/c/1", config_name: "vpn-office", phase: "waiting", is_external: false, can_stop: true }],
      auth_prompts: [otpPrompt],
    })
  );
  ctrl.state.otpState.handlePaste("001234", 0);
  await ctrl.handleOtpSubmit({ preventDefault() {} });
  assert.equal(calls.length, 1);
  assert.equal(calls[0].cmd, "submit_auth");
  assert.deepEqual(calls[0].args, {
    sessionId: "/s/otp-1",
    round: 2,
    fields: { static_challenge: "001234" },
    remember: false,
  });

  // 2. Slot-aware Login: sends ONLY pending VpnCredentials slots (not static_challenge!)
  const mixedLoginPrompt = {
    session_id: "/s/login-1",
    round: 1,
    step: "login",
    slots: [
      { name: "username", label: "Username", purpose: "VpnCredentials", echo: true, secret: false },
      { name: "password", label: "Password", purpose: "VpnCredentials", echo: false, secret: true },
      { name: "static_challenge", label: "OTP", purpose: "ChallengeStatic", echo: false, secret: true },
    ],
    keyring_locked_read: false,
    can_use_saved_unbound: false,
    web_auth_handle: null,
    username: "phuoc",
    error_code: "auth_rejected",
    web_host: null,
    web_port: null,
    keyring_locked_profile: null,
  };
  assert.deepEqual(
    buildLoginSubmitFields(mixedLoginPrompt, { username: "phuoc", password: "pw" }),
    { username: "phuoc", password: "pw" }
  );

  ctrl.applySnapshot(
    baseSnapshot({
      sessions: [{ session_id: "/s/login-1", config_path: "/c/1", config_name: "vpn-office", phase: "waiting", is_external: false, can_stop: true }],
      auth_prompts: [mixedLoginPrompt],
    })
  );
  // Live auth_rejected error shows Retry, preserves username, clears password
  assert.equal(byId.get("auth-error-callout").classList.contains("hidden"), false);
  assert.equal(byId.get("auth-username").value, "phuoc");
  assert.equal(byId.get("auth-password").value, "");
  assert.equal(byId.get("btn-auth-submit").textContent, t("vi", "retry"));

  // 3. Typed non-VPN prompt (K-26): renders dynamic labeled password input, NO remember, submits exact slot name
  const typedPrompt = {
    session_id: "/s/typed-1",
    round: 1,
    step: "typed",
    slots: [
      { name: "key_password", label: "Private Key Password", purpose: "PrivateKeyPassphrase", echo: false, secret: true },
    ],
    keyring_locked_read: false,
    can_use_saved_unbound: false,
    web_auth_handle: null,
    username: null,
    error_code: null,
    web_host: null,
    web_port: null,
    keyring_locked_profile: null,
  };
  ctrl.state.subview = null;
  ctrl.applySnapshot(
    baseSnapshot({
      sessions: [{ session_id: "/s/typed-1", config_path: "/c/1", config_name: "vpn-office", phase: "waiting", is_external: false, can_stop: true }],
      auth_prompts: [typedPrompt],
    })
  );
  assert.equal(byId.get("auth-typed-form").classList.contains("hidden"), false);
  assert.equal(byId.get("auth-login-form").classList.contains("hidden"), true);
  assert.equal(byId.get("auth-heading").textContent, t("vi", "typedPrivateKeyHeading"));
  const typedInputs = byId.get("auth-typed-fields").querySelectorAll("input");
  assert.equal(typedInputs.length, 1);
  assert.equal(typedInputs[0].type, "password");
  assert.equal(typedInputs[0].dataset.slotName, "key_password");
  typedInputs[0].value = "pk-secret";
  await ctrl.handleTypedSubmit({ preventDefault() {} });
  assert.equal(calls[calls.length - 1].cmd, "submit_auth");
  assert.deepEqual(calls[calls.length - 1].args, {
    sessionId: "/s/typed-1",
    round: 1,
    fields: { key_password: "pk-secret" },
    remember: false,
  });
  // Secret input cleared immediately on submit
  assert.equal(typedInputs[0].value, "");
});

// ── T-M4B-CUTOVER-REMEMBER-UNBOUND (P1-3) ───────────────────────────────
test("T-M4B-CUTOVER-REMEMBER-UNBOUND (P1-3): preserves profile.remember and supports can_use_saved_unbound", async () => {
  const calls = [];
  setIpcAdapter({
    async invoke(cmd, args) {
      calls.push({ cmd, args });
      return null;
    },
    async listen() {
      return () => {};
    },
  });

  const draft = initLoginDraft({ username: "phuoc" }, { remember: true, username: "phuoc" });
  assert.equal(draft.remember, true);
  assert.equal(initLoginDraft({}, { remember: false }).remember, false);

  const { byId, ctrl } = createControllerHarness();
  ctrl.applySnapshot(
    baseSnapshot({
      sessions: [{ session_id: "/s/cutover-1", config_path: "/c/1", config_name: "vpn-office", phase: "waiting", is_external: false, can_stop: true }],
      auth_prompts: [
        {
          session_id: "/s/cutover-1",
          round: 3,
          step: "login",
          slots: [
            { name: "username", label: "Username", purpose: "VpnCredentials", echo: true, secret: false },
            { name: "password", label: "Password", purpose: "VpnCredentials", echo: false, secret: true },
          ],
          keyring_locked_read: false,
          can_use_saved_unbound: true,
          web_auth_handle: null,
          username: "phuoc",
          error_code: null,
          web_host: null,
          web_port: null,
          keyring_locked_profile: null,
        },
      ],
    })
  );

  // Checkbox preserves profile.remember === true from config.json
  assert.equal(byId.get("auth-remember").checked, true);
  // Secondary button visible and invokes use_saved_credential
  assert.equal(byId.get("btn-auth-use-saved").classList.contains("hidden"), false);
  await ctrl.handleUseSavedCredential();
  assert.equal(calls.length, 1);
  assert.deepEqual(calls[0], {
    cmd: "use_saved_credential",
    args: { sessionPath: "/s/cutover-1", round: 3, remember: true },
  });
});

// ── T-M4B-KEYRING-SEPARATION (P1-2 / F04) ───────────────────────────────
test("T-M4B-KEYRING-SEPARATION (P1-2 / F04): pending_keyring_save opens K-13 modal while keyring_locked_read never blocks login form", async () => {
  const calls = [];
  setIpcAdapter({
    async invoke(cmd, args) {
      calls.push({ cmd, args });
      return null;
    },
    async listen() {
      return () => {};
    },
  });

  // 1. Live keyring_locked_read: MUST NOT open K-13 modal; MUST open login form with warning callout
  const lockedReadSnap = baseSnapshot({
    pending_keyring_save: null,
    sessions: [{ session_id: "/s/locked-1", config_path: "/c/1", config_name: "vpn-office", phase: "waiting", is_external: false, can_stop: true }],
    auth_prompts: [
      {
        session_id: "/s/locked-1",
        round: 1,
        step: "login",
        slots: [
          { name: "username", label: "Username", purpose: "VpnCredentials", echo: true, secret: false },
          { name: "password", label: "Password", purpose: "VpnCredentials", echo: false, secret: true },
        ],
        keyring_locked_read: true,
        can_use_saved_unbound: false,
        web_auth_handle: null,
        username: "phuoc",
        error_code: null,
        web_host: null,
        web_port: null,
        keyring_locked_profile: "vpn-office",
      },
    ],
  });
  assert.equal(resolveKeyringSaveModalTarget(lockedReadSnap), null);

  const { byId, ctrl } = createControllerHarness();
  ctrl.applySnapshot(lockedReadSnap);
  assert.equal(byId.get("dialog-keyring").open, false, "keyring_locked_read must NOT open blocking K-13 modal");
  assert.equal(ctrl.state.subview, "auth", "keyring_locked_read must still open login form");
  assert.equal(byId.get("auth-login-form").classList.contains("hidden"), false);
  assert.equal(byId.get("auth-keyring-locked-callout").classList.contains("hidden"), false);

  // Clicking inline "Dùng một lần" invokes use_credentials_once
  byId.get("btn-auth-keyring-once").dispatchEvent({ type: "click" });
  await Promise.resolve();
  assert.deepEqual(calls[0], { cmd: "use_credentials_once", args: { profileName: "vpn-office" } });

  // 2. Post-CONNECTED pending_keyring_save: MUST open K-13 modal with Retry & Use Once
  const pendingSaveSnap = baseSnapshot({
    pending_keyring_save: "vpn-office",
    sessions: [{ session_id: "/s/locked-1", config_path: "/c/1", config_name: "vpn-office", phase: "connected", is_external: false, can_stop: true }],
    auth_prompts: [],
    layout_count: 1,
    recommended_layout: "hero",
  });
  const target = resolveKeyringSaveModalTarget(pendingSaveSnap);
  assert.equal(target?.profileName, "vpn-office");
  assert.equal(target?.source, "pending_save");

  ctrl.applySnapshot(pendingSaveSnap);
  assert.equal(byId.get("dialog-keyring").open, true, "pending_keyring_save MUST open K-13 modal");
  assert.equal(byId.get("keyring-profile-name").textContent, "vpn-office");

  byId.get("btn-keyring-retry").dispatchEvent({ type: "click" });
  await Promise.resolve();
  assert.deepEqual(calls[1], { cmd: "retry_keyring_save", args: { profileName: "vpn-office" } });
});

// ── T-M4B-WEB-AUTH-HANDLE (F08) ─────────────────────────────────────────
test("T-M4B-WEB-AUTH-HANDLE (F08): openWebAuth uses opaque web_auth_handle and falls back only when absent", async () => {
  const calls = [];
  setIpcAdapter({
    async invoke(cmd, args) {
      calls.push({ cmd, args });
      return null;
    },
    async listen() {
      return () => {};
    },
  });

  await openPromptWebAuth({
    step: "web",
    web_host: "sso.corp.test",
    web_port: 443,
    web_auth_handle: "opaque-handle-xyz",
  });
  assert.deepEqual(calls[0], {
    cmd: "open_web_auth",
    args: { handle: "opaque-handle-xyz" },
  });

  await openPromptWebAuth({
    step: "web",
    web_host: "sso.corp.test",
    web_port: 8443,
    web_auth_handle: null,
  });
  assert.deepEqual(calls[1], {
    cmd: "open_external_https",
    args: { url: "https://sso.corp.test:8443" },
  });
});

// ── T-M4B-READONLY-AND-FRESHNESS (F05, F06, Readonly Gating) ────────────
test("T-M4B-READONLY-AND-FRESHNESS: readonly disables mutation controls; unverified freshness & access_unverified badges render", () => {
  const { byId, ctrl } = createControllerHarness();
  ctrl.applySnapshot(
    baseSnapshot({
      readonly: true,
      freshness: "unverified",
      sessions: [
        {
          session_id: "/s/vpn-office",
          config_path: "/c/1",
          config_name: "vpn-office",
          phase: "connected",
          device_name: "tun0",
          connected_to: "vpn.corp.test",
          session_created: 1700000000,
          access_unverified: true,
          is_external: true,
          can_stop: true,
        },
      ],
      layout_count: 1,
      recommended_layout: "hero",
    })
  );

  // Readonly disables Hero disconnect, connect-more, AppPanel add, and modals
  assert.equal(byId.get("btn-hero-disconnect").disabled, true);
  assert.equal(byId.get("btn-connect-more").disabled, true);
  assert.equal(byId.get("menu-add-profile").disabled, true);
  assert.ok(byId.get("btn-hero-disconnect").title.length > 0);

  // Freshness unverified banner appears
  const bannerTexts = byId.get("banners").children.map((c) => c.querySelector(".callout-body")?.textContent);
  assert.ok(bannerTexts.includes(t("vi", "freshnessUnverifiedBanner")));

  // Session access_unverified badge appears on Hero
  assert.equal(byId.get("hero-access-unverified").classList.contains("hidden"), false);
  assert.equal(byId.get("hero-access-unverified").textContent, t("vi", "accessUnverifiedBadge"));

  // Settings controls are also disabled in readonly mode
  ctrl.state.subview = "settings";
  ctrl.render();
  assert.equal(byId.get("setting-theme").disabled, true);
  assert.equal(byId.get("setting-lang").disabled, true);
  assert.equal(byId.get("setting-autostart").disabled, true);
  assert.equal(byId.get("setting-tray").disabled, true);
});

// ── T-M4C-UNKNOWN-ATTEMPT-DISMISS (M4-03 P1) ────────────────────────────
test("T-M4C-UNKNOWN-ATTEMPT-DISMISS (M4-03): sessionless unknown attempt exposes Dismiss calling cancel_attempt", async () => {
  const calls = [];
  setIpcAdapter({
    async invoke(cmd, args) {
      calls.push({ cmd, args });
      return null;
    },
    async listen() {
      return () => {};
    },
  });

  const snap = baseSnapshot({
    attempts: [
      { attempt_id: 7, config_path: "/c/1", session_id: null, phase: "unknown" },
    ],
  });
  assert.ok(findUnknownAttempt(snap, "/c/1"));
  assert.equal(findUnknownAttempt(snap, "/c/2"), null);

  const { byId, ctrl } = createControllerHarness();
  ctrl.applySnapshot(snap);

  // List profile row swaps Connect -> Dismiss and appends unverified hint
  const row = byId.get("list-profiles-rows").children[0];
  assert.ok(row.querySelector(".js-meta").textContent.includes(t("vi", "attemptUnknownHint")));
  const rowBtn = row.querySelector(".js-connect");
  assert.equal(rowBtn.textContent, t("vi", "dismiss"));
  assert.equal(rowBtn.disabled, false);

  rowBtn.dispatchEvent({ type: "click", currentTarget: rowBtn });
  await Promise.resolve();
  assert.deepEqual(calls[0], {
    cmd: "cancel_attempt",
    args: { configPath: "/c/1" },
  });

  // Detail view also swaps Connect -> Dismiss and invokes cancel_attempt
  ctrl.state.subview = "detail";
  ctrl.state.detailProfilePath = "/c/1";
  ctrl.render();
  assert.equal(byId.get("detail-status").textContent, t("vi", "attemptUnknownHint"));
  const detailBtn = byId.get("btn-detail-action");
  assert.equal(detailBtn.textContent, t("vi", "dismiss"));
  detailBtn.dispatchEvent({ type: "click", currentTarget: detailBtn });
  await Promise.resolve();
  assert.deepEqual(calls[1], {
    cmd: "cancel_attempt",
    args: { configPath: "/c/1" },
  });
});

test("T-M5-COPY: nhãn ngắn và câu mô tả không vượt ngưỡng ở cả hai ngôn ngữ", () => {
  const labels = [
    "editCredentials", "addCredentials", "editCredentialsTitle", "keepPassword", "saveCredentialsLabel",
    "backToHero", "back", "connect", "disconnect", "connectMoreVpn", "addProfile", "refreshList", "logsFull",
    "manageProfiles", "helpAndAbout", "quitApp", "rememberKeyring", "useSavedPasswordBtn", "attemptUnknownHint",
    "accessUnverifiedBadge", "profileSaved", "profileSavedConfirm", "profileSuspect", "otpSwitchToFlex",
    "forgetConfirmBtn", "keyringRetry", "keyringUseOnce", "logCtxSelectAll", "logCtxPreview", "logPreviewTitle",
  ];
  for (const lang of ["vi", "en"]) {
    for (const key of labels) {
      assert.ok(MESSAGES[lang][key].length <= 26, `${lang}.${key} dài ${MESSAGES[lang][key].length} ký tự`);
    }
    for (const [key, value] of Object.entries(MESSAGES[lang])) {
      assert.ok(value.length <= 85, `${lang}.${key} dài ${value.length} ký tự`);
    }
  }
});

test("T-M5-SLOW-CONNECT: chỉ đếm VPN đã lên và gợi ý khi kết nối thứ hai kẹt quá 15 giây", () => {
  const session = (id, name, phase) => ({
    session_id: `/s/${id}`, config_path: `/c/${id}`, config_name: name, phase, is_external: false, can_stop: true,
  });
  const snap = baseSnapshot({
    layout_count: 2,
    recommended_layout: "list",
    sessions: [session(1, "A", "connected"), session(2, "B", "connecting")],
  });
  const { byId, ctrl } = createControllerHarness();
  ctrl.applySnapshot(snap);
  assert.equal(byId.get("top-status-text").textContent, t("vi", "statusActiveShort", { count: 1 }));
  assert.equal(byId.get("list-status-label").textContent, t("vi", "statusActiveCount", { count: 1 }));

  const hint = () => byId.get("list-active-sessions").children[1].querySelector(".js-slow");
  assert.equal(hint().classList.contains("hidden"), true);
  ctrl.state.connectingSince.set("/s/2", Date.now() - SLOW_CONNECT_MS);
  ctrl.refreshSlowConnect();
  assert.equal(hint().classList.contains("hidden"), false);
  assert.ok(hint().textContent.includes(t("vi", "slowConnectOtherVpn")));

  // Máy chủ trả lời và hỏi OTP: gợi ý biến mất, lần kết nối sau đếm lại từ đầu.
  ctrl.applySnapshot({ ...snap, sessions: [snap.sessions[0], session(2, "B", "waiting")] });
  assert.equal(hint().classList.contains("hidden"), true);
  assert.equal(ctrl.state.connectingSince.size, 0);

  // Chỉ có một phiên đang kết nối thì không được báo "đang hoạt động".
  ctrl.applySnapshot({ ...snap, layout_count: 1, recommended_layout: "hero", sessions: [session(2, "B", "connecting")] });
  assert.equal(byId.get("top-status-text").textContent, t("vi", "statusConnecting"));
  ctrl.state.connectingSince.set("/s/2", Date.now() - SLOW_CONNECT_MS);
  ctrl.refreshSlowConnect();
  assert.equal(byId.get("hero-reconnect-line2").textContent, t("vi", "slowConnectHint"));
});

test("T-M5b: sửa đăng nhập giữ bản nháp qua snapshot và xóa mật khẩu khi rời", async () => {
  const ids = ["btn-detail-edit", "view-edit-credentials", "edit-credentials-form", "edit-username", "edit-password", "edit-error", "edit-error-text", "btn-edit-save", "btn-edit-cancel", "btn-edit-back", "btn-edit-eye", "edit-heading", "edit-username-label", "edit-password-label", "edit-profile-name", "edit-server"];
  const { byId, ctrl, mockDoc } = createControllerHarness(ids);
  const snap = baseSnapshot();
  ctrl.applySnapshot(snap); ctrl.state.detailProfilePath = "/c/1"; ctrl.state.subview = "detail"; ctrl.render();
  assert.equal(byId.get("btn-detail-edit").textContent, "Sửa");
  byId.get("btn-detail-edit").dispatchEvent({type:"click"});
  assert.equal(ctrl.state.subview, "editCredentials");
  assert.equal(byId.get("edit-username").value, "phuoc");
  assert.equal(byId.get("edit-password").value, "");
  byId.get("edit-password").value = "m5-ui-secret";
  ctrl.applySnapshot(structuredClone(snap));
  assert.equal(byId.get("edit-password").value, "m5-ui-secret");
  const calls = [];
  setIpcAdapter({invoke: async (cmd,args) => { calls.push({cmd,args}); throw {code:"KeyringLocked",details:[]}; },listen:async()=>()=>{}});
  byId.get("edit-password").dispatchEvent({type:"input"});
  byId.get("edit-credentials-form").dispatchEvent({type:"submit",preventDefault(){}});
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(calls[0], {cmd:"save_credentials",args:{configPath:"/c/1",username:"phuoc",password:"m5-ui-secret"}});
  assert.equal(byId.get("edit-password").value, "m5-ui-secret");
  mockDoc.hidden = true;
  mockDoc.dispatchEvent({type:"visibilitychange"});
  assert.equal(byId.get("edit-password").value, "");
  byId.get("edit-password").value = "again";
  byId.get("btn-edit-back").dispatchEvent({type:"click"});
  assert.equal(ctrl.state.subview, "detail");
  assert.equal(byId.get("edit-password").value, "");
  ctrl.applySnapshot({...snap,sessions:[{config_path:"/c/1",phase:"connecting"}]});
  assert.equal(byId.get("btn-detail-edit").disabled,true);
  ctrl.applySnapshot({...snap,profiles:[{...snap.profiles[0],saved:false,auth_kind:"none"}]});
  assert.equal(byId.get("btn-detail-edit").classList.contains("hidden"),true);
  ctrl.applySnapshot({...snap,profiles:[{...snap.profiles[0],saved:false}]});
  assert.equal(byId.get("btn-detail-edit").textContent,"Nhập");
});

test("T-M5b: phản hồi trễ không chuyển màn hình hoặc ghi lỗi vào profile khác", async () => {
  for (const fail of [false, true]) {
    const ids = ["btn-detail-edit", "edit-credentials-form", "edit-username", "edit-password", "edit-error", "edit-error-text", "btn-edit-save", "edit-heading", "edit-username-label", "edit-password-label", "edit-profile-name", "edit-server"];
    const {byId, ctrl} = createControllerHarness(ids);
    const snap = baseSnapshot();
    ctrl.applySnapshot(snap);
    ctrl.state.detailProfilePath = "/c/1";
    ctrl.state.subview = "detail";
    ctrl.render();
    byId.get("btn-detail-edit").dispatchEvent({type:"click"});
    byId.get("edit-password").value = "new-secret";
    let settle;
    setIpcAdapter({invoke: (cmd) => cmd === "save_credentials" ? new Promise((resolve,reject) => { settle = () => fail ? reject({code:"KeyringLocked",details:[]}) : resolve(); }) : Promise.resolve(snap), listen:async()=>()=>{}});
    byId.get("edit-credentials-form").dispatchEvent({type:"submit",preventDefault(){}});
    ctrl.navigateBack();
    ctrl.state.detailProfilePath = "/c/2";
    ctrl.state.subview = "manage";
    settle();
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(ctrl.state.subview, "manage");
    assert.equal(ctrl.state.detailProfilePath, "/c/2");
    assert.equal(byId.get("edit-error-text").textContent, "");
  }
});

test("T-M5d: dòng profile và màn chi tiết hiện lý do lỗi màu cảnh báo kèm nút Kết nối sẵn sàng (VI/EN)", () => {
  const cases = [
    ["vi", "auth_rejected", "Sai tên đăng nhập hoặc mật khẩu", "Kết nối", "Đã lưu"],
    ["vi", "compression_locked", "Cài đặt nén chưa phù hợp", "Kết nối", "Đã lưu"],
    ["en", "compression_locked", "Compression setting mismatch", "Connect", "Saved"],
    ["vi", "compression_blocked", "Cài đặt nén chưa phù hợp", "Kết nối", "Đã lưu"],
    ["en", "compression_blocked", "Compression setting mismatch", "Connect", "Saved"],
    ["vi", "connect_failed", "Kết nối thất bại", "Kết nối", "Đã lưu"],
    ["en", "auth_rejected", "Incorrect username or password", "Connect", "Saved"],
    ["en", "connect_failed", "Connection failed", "Connect", "Saved"],
  ];
  for (const [lang, code, expectedError, expectedBtn, savedText] of cases) {
    const { byId, ctrl } = createControllerHarness();
    const snap = baseSnapshot({
      settings: { theme: "dark", language: lang, minimize_to_tray: true, favorites: ["/c/1"] },
      profiles: [
        {
          id: "/c/1",
          path: "/c/1",
          name: "vpn-office",
          usable: true,
          favorite: true,
          remember: true,
          can_auto_fill: true,
          saved: true,
          saved_suspect: false,
          last_error_code: code,
          username: "phuoc",
          server: "vpn.corp.test",
          protocol: "udp",
          auth_kind: "login",
        },
      ],
    });
    ctrl.applySnapshot(snap);
    const row = byId.get("list-profiles-rows").children[0];
    const meta = row.querySelector(".js-meta");
    assert.ok(meta.textContent.includes(expectedError), `${lang}/${code}: ${meta.textContent}`);
    assert.ok(!meta.textContent.includes(savedText), `${lang}/${code} phải thay chữ trạng thái đã lưu`);
    assert.equal(meta.classList.contains("is-warn"), true);
    const connBtn = row.querySelector(".js-connect");
    assert.equal(connBtn.textContent, expectedBtn);
    assert.equal(connBtn.disabled, false);

    ctrl.state.subview = "detail";
    ctrl.state.detailProfilePath = "/c/1";
    ctrl.render();
    assert.equal(byId.get("detail-status").textContent, expectedError);
    assert.equal(byId.get("detail-compression").textContent, code === "compression_blocked"
      ? (lang === "vi" ? "Bấm Kết nối để thử lại, app sẽ tự sửa." : "Press Connect to try again. The app will fix this.") : code === "compression_locked" ? (lang === "vi" ? "App không tự sửa được. Hỏi người quản trị VPN." : "The app cannot fix this. Ask your VPN administrator.") : code === "connect_failed" ? t(lang, "profileConnectFailedDetail") : "");
    assert.equal(byId.get("detail-status").classList.contains("is-warn"), true);
  }
});

test("Phiên biến mất: dòng profile, chi tiết và câu mật khẩu chưa lưu, VI/EN", () => {
  const profile = (code, unsaved) => ({
    id: "/c/1", path: "/c/1", name: "vpn-office", usable: true, favorite: true, remember: true,
    can_auto_fill: false, saved: false, saved_suspect: false, last_error_code: code,
    password_not_saved: unsaved, username: "phuoc", server: "vpn.corp.test", protocol: "udp", auth_kind: "login",
  });
  const cases = [
    ["vi", "connection_dropped", "VPN đã bị ngắt", "App không ngắt VPN này. Có thể do máy chủ, mạng hoặc công cụ khác.", "Mật khẩu vừa nhập chưa được lưu."],
    ["en", "connection_dropped", "VPN was disconnected", "The server, the network or another tool may have disconnected this VPN.", "The password you entered was not saved."],
    ["vi", "connect_failed", "Kết nối thất bại", "OpenVPN 3 không cho app biết lý do.", "Mật khẩu vừa nhập chưa được lưu."],
    ["en", "connect_failed", "Connection failed", "OpenVPN 3 did not tell the app why.", "The password you entered was not saved."],
  ];
  for (const [lang, code, row, detail, unsavedText] of cases) {
    for (const unsaved of [true, false]) {
      const { byId, ctrl } = createControllerHarness();
      const settings = { theme: "dark", language: lang, minimize_to_tray: true, favorites: ["/c/1"] };
      ctrl.applySnapshot(baseSnapshot({ settings, profiles: [profile(code, unsaved)] }));
      const meta = byId.get("list-profiles-rows").children[0].querySelector(".js-meta");
      assert.ok(meta.textContent.includes(row), `${lang}/${code}: ${meta.textContent}`);
      assert.equal(meta.classList.contains("is-warn"), true);
      ctrl.state.subview = "detail";
      ctrl.state.detailProfilePath = "/c/1";
      ctrl.render();
      assert.equal(byId.get("detail-status").textContent, row);
      assert.equal(byId.get("detail-compression").textContent, detail);
      assert.equal(byId.get("detail-password-unsaved").textContent, unsaved ? unsavedText : "");
      ctrl.applySnapshot(baseSnapshot({ settings, profiles: [profile(null, false)] }));
      assert.equal(byId.get("detail-compression").textContent, "");
      assert.equal(byId.get("detail-password-unsaved").textContent, "");
    }
  }
});

test("Đăng nhập trống: báo, đặt tiêu điểm vào ô trống đầu tiên và không gửi gì", async () => {
  for (const [lang, msg] of [["vi", "Nhập đủ các ô."], ["en", "Fill in every field."]]) {
    for (const [user, pass, target] of [["", "x", "auth-username"], ["bob", "", "auth-password"], ["", "", "auth-username"]]) {
      const sent = [];
      const { byId, ctrl } = createControllerHarness();
      setIpcAdapter({
        async invoke(cmd, args) { if (cmd === "submit_auth") sent.push(args); return null; },
        async listen() { return () => {}; },
      });
      ctrl.applySnapshot(baseSnapshot({
        settings: { theme: "dark", language: lang, minimize_to_tray: true, favorites: [] },
        sessions: [{ session_id: "/s/1", config_path: "/c/1", config_name: "vpn-office", phase: "waiting", is_external: false, can_stop: true }],
        auth_prompts: [{
          session_id: "/s/1", round: 1, step: "login", username: null, error_code: null,
          slots: [
            { name: "username", label: "Username", purpose: "VpnCredentials", echo: true, secret: false },
            { name: "password", label: "Password", purpose: "VpnCredentials", echo: false, secret: true },
          ],
        }],
      }));
      byId.get("auth-username").value = user;
      byId.get("auth-password").value = pass;
      let focused = null;
      for (const id of ["auth-username", "auth-password"]) byId.get(id).focus = () => { focused = id; };
      await ctrl.handleLoginSubmit({ preventDefault() {} });
      assert.equal(sent.length, 0);
      assert.equal(focused, target);
      assert.equal(byId.get("auth-error-text").textContent, msg);
      byId.get("auth-username").value = "bob";
      byId.get("auth-password").value = "x";
      await ctrl.handleLoginSubmit({ preventDefault() {} });
      assert.equal(sent.length, 1, "điền đủ rồi phải gửi được ngay");
    }
  }
});

test("T-M5e: đúng chuỗi VI/EN cho 5 trạng thái OTP/suspect và liên kết đổi mật khẩu trong OTP dialog", async () => {
  const expected = {
    vi: {
      otpReason: "Sai mật khẩu hoặc mã OTP.",
      otpRowReason: "Sai mật khẩu hoặc mã OTP",
      twice: "Đăng nhập bị từ chối 2 lần. Hãy nhập lại mật khẩu.",
      noOtpSuspect: "Mật khẩu đã lưu bị từ chối. Hãy nhập lại.",
      restartSuspect: "Cần nhập lại mật khẩu.",
      rowSuspect: "Cần nhập lại mật khẩu",
      link: "Đổi mật khẩu đã lưu",
      neverOtp: "Sai tên đăng nhập hoặc mật khẩu",
    },
    en: {
      otpReason: "Wrong password or OTP.",
      otpRowReason: "Wrong password or OTP",
      twice: "Sign-in was rejected twice. Enter your password again.",
      noOtpSuspect: "Saved password was rejected. Enter it again.",
      restartSuspect: "Enter your password again.",
      rowSuspect: "Password needed again",
      link: "Change saved password",
      neverOtp: "Incorrect username or password",
    },
  };
  const extraIds = [
    "btn-otp-edit-password",
    "view-edit-credentials",
    "edit-credentials-form",
    "edit-username",
    "edit-password",
    "edit-error",
    "edit-error-text",
    "btn-edit-save",
    "btn-edit-cancel",
    "btn-edit-back",
    "edit-heading",
    "edit-username-label",
    "edit-password-label",
    "edit-profile-name",
    "edit-server",
  ];

  for (const lang of ["vi", "en"]) {
    const exp = expected[lang];
    const { byId, ctrl } = createControllerHarness(extraIds);
    const mkSnap = (profileOverrides = {}, extra = {}) =>
      baseSnapshot({
        settings: { theme: "dark", language: lang, minimize_to_tray: true, favorites: ["/c/1"] },
        profiles: [
          {
            id: "/c/1",
            path: "/c/1",
            name: "vpn-office",
            usable: true,
            favorite: true,
            remember: true,
            can_auto_fill: true,
            saved: true,
            saved_suspect: false,
            last_error_code: null,
            username: "phuoc",
            server: "vpn.corp.test",
            protocol: "udp",
            auth_kind: "login",
            ...profileOverrides,
          },
        ],
        ...extra,
      });

    // 1. auth_rejected_otp, not suspect: profile row, detail, login form, OTP dialog
    ctrl.applySnapshot(mkSnap({ last_error_code: "auth_rejected_otp", saved_suspect: false }));
    const rowMeta = byId.get("list-profiles-rows").children[0].querySelector(".js-meta");
    assert.equal(rowMeta.textContent, exp.otpRowReason);
    assert.equal(rowMeta.classList.contains("is-warn"), true);
    ctrl.state.subview = "detail";
    ctrl.state.detailProfilePath = "/c/1";
    ctrl.render();
    assert.equal(byId.get("detail-status").textContent, exp.otpRowReason);
    assert.equal(byId.get("detail-status").classList.contains("is-warn"), true);

    // 5. suspect takes priority over last_error_code on profile row & detail
    ctrl.state.subview = null;
    ctrl.applySnapshot(mkSnap({ last_error_code: "auth_rejected_otp", saved_suspect: true }));
    const suspectRowMeta = byId.get("list-profiles-rows").children[0].querySelector(".js-meta");
    assert.ok(suspectRowMeta.textContent.includes(exp.rowSuspect));
    assert.ok(!suspectRowMeta.textContent.includes(exp.otpReason));
    assert.equal(suspectRowMeta.classList.contains("is-warn"), true);
    ctrl.state.subview = "detail";
    ctrl.state.detailProfilePath = "/c/1";
    ctrl.render();
    assert.equal(byId.get("detail-status").textContent, exp.rowSuspect);
    assert.equal(byId.get("detail-status").classList.contains("is-warn"), true);

    // 2/3/4. Login form messages for suspect + otp_twice, suspect + otp (typed), suspect + no-otp, suspect + restart, non-suspect + otp
    const loginCases = [
      [true, "auth_rejected_otp_twice", exp.twice],
      [true, "auth_rejected_otp", exp.otpReason],
      [true, "auth_rejected", exp.noOtpSuspect],
      [true, null, exp.restartSuspect],
      [false, "auth_rejected_otp", exp.otpReason],
    ];
    for (let i = 0; i < loginCases.length; i++) {
      const [suspect, code, msg] = loginCases[i];
      ctrl.state.subview = null;
      ctrl.applySnapshot(
        mkSnap(
          { saved_suspect: suspect },
          {
            sessions: [{ session_id: `/s/l-${i}`, config_path: "/c/1", config_name: "vpn-office", phase: "waiting", is_external: false, can_stop: true }],
            auth_prompts: [
              {
                session_id: `/s/l-${i}`,
                round: 1,
                step: "login",
                slots: [{ name: "password", label: "Password", purpose: "VpnCredentials", echo: false, secret: true }],
                username: "phuoc",
                error_code: code,
              },
            ],
          }
        )
      );
      assert.equal(byId.get("auth-error-text").textContent, msg);
    }

    // OTP dialog never says "Sai tên đăng nhập hoặc mật khẩu" even with auth_rejected
    ctrl.state.subview = null;
    ctrl.applySnapshot(
      mkSnap(
        { saved: true, saved_suspect: false },
        {
          sessions: [{ session_id: "/s/otp-never", config_path: "/c/1", config_name: "vpn-office", phase: "waiting", is_external: false, can_stop: true }],
          auth_prompts: [
            {
              session_id: "/s/otp-never",
              round: 1,
              step: "otp",
              slots: [{ name: "static_challenge", label: "OTP", purpose: "ChallengeStatic", echo: false, secret: true }],
              username: "phuoc",
              error_code: "auth_rejected",
            },
          ],
        }
      )
    );
    assert.equal(byId.get("otp-error-msg").textContent, exp.otpReason);
    assert.ok(!byId.get("otp-error-msg").textContent.includes(exp.neverOtp));
    assert.equal(byId.get("btn-otp-edit-password").classList.contains("hidden"), true);

    // OTP dialog with auth_rejected_otp + saved password shows link; cancel fail stays in dialog, cancel success opens edit
    const otpSnap = mkSnap(
      { saved: true, saved_suspect: false },
      {
        sessions: [{ session_id: "/s/otp-2", config_path: "/c/1", config_name: "vpn-office", phase: "waiting", is_external: false, can_stop: true }],
        attempts: [{ attempt_id: 1, config_path: "/c/1", session_id: "/s/otp-2", phase: "connecting" }],
        auth_prompts: [
          {
            session_id: "/s/otp-2",
            round: 2,
            step: "otp",
            slots: [{ name: "static_challenge", label: "OTP", purpose: "ChallengeStatic", echo: false, secret: true }],
            username: "phuoc",
            error_code: "auth_rejected_otp",
          },
        ],
      }
    );
    ctrl.applySnapshot(otpSnap);
    assert.equal(byId.get("dialog-otp").open, true);
    assert.equal(byId.get("otp-error-msg").textContent, exp.otpReason);
    assert.equal(byId.get("btn-otp-edit-password").classList.contains("hidden"), false);
    assert.equal(byId.get("btn-otp-edit-password").textContent, exp.link);

    // Failed cancel: stays in OTP dialog and shows error
    setIpcAdapter({
      async invoke(cmd) {
        if (cmd === "cancel_attempt") throw { code: "Unavailable", details: [] };
        return otpSnap;
      },
      async listen() { return () => {}; },
    });
    byId.get("btn-otp-edit-password").dispatchEvent({ type: "click" });
    await new Promise((r) => setImmediate(r));
    assert.equal(byId.get("dialog-otp").open, true);
    assert.equal(byId.get("otp-error-msg").textContent, formatApiError({ code: "Unavailable", details: [] }, lang));

    ctrl.applySnapshot(otpSnap);
    assert.equal(byId.get("otp-error-msg").textContent, formatApiError({ code: "Unavailable", details: [] }, lang));

    // Successful cancel: waits until not busy, closes dialog, opens editCredentials
    const idleSnap = mkSnap({ saved: true, saved_suspect: false });
    const calls = [];
    let snapPoll = 0;
    setIpcAdapter({
      async invoke(cmd, args) {
        calls.push({ cmd, args });
        if (cmd === "cancel_attempt") return null;
        if (cmd === "get_snapshot") {
          snapPoll += 1;
          return snapPoll === 1 ? otpSnap : idleSnap;
        }
        return null;
      },
      async listen() { return () => {}; },
    });
    byId.get("btn-otp-edit-password").dispatchEvent({ type: "click" });
    await new Promise((r) => setTimeout(r, 90));
    assert.deepEqual(calls[0], { cmd: "cancel_attempt", args: { configPath: "/c/1" } });
    assert.equal(byId.get("dialog-otp").open, false);
    assert.equal(ctrl.state.subview, "editCredentials");
    assert.equal(ctrl.state.detailProfilePath, "/c/1");
  }
});

test("T-M5d/M5e-ROW-META: dòng cảnh báo chỉ hiện lý do (+ #tail khi trùng tên), dòng bình thường giữ server · PROTOCOL · Đã lưu", () => {
  const { byId, ctrl } = createControllerHarness();
  ctrl.applySnapshot(
    baseSnapshot({
      settings: { theme: "dark", language: "vi", minimize_to_tray: true, favorites: [] },
      profiles: [
        {
          id: "/c/warn",
          path: "/c/warn",
          name: "Alpha",
          usable: true,
          favorite: false,
          remember: true,
          can_auto_fill: true,
          saved: true,
          saved_suspect: false,
          last_error_code: "auth_rejected_otp",
          username: "phuoc",
          server: "vpn1.example.test",
          protocol: "udp",
          auth_kind: "login",
        },
        {
          id: "/c/dup-a",
          path: "/c/dup-a",
          name: "Beta",
          usable: true,
          favorite: false,
          remember: true,
          can_auto_fill: false,
          saved: true,
          saved_suspect: true,
          last_error_code: null,
          username: "phuoc",
          server: "vpn2.example.test",
          protocol: "tcp",
          auth_kind: "login",
        },
        {
          id: "/c/dup-b",
          path: "/c/dup-b",
          name: "Beta",
          usable: true,
          favorite: false,
          remember: true,
          can_auto_fill: true,
          saved: true,
          saved_suspect: false,
          last_error_code: null,
          username: "phuoc",
          server: "vpn3.example.test",
          protocol: "udp",
          auth_kind: "login",
        },
      ],
    })
  );
  const rows = byId.get("list-profiles-rows").children;
  // Alpha: warned row -> only warning text, no server/protocol
  assert.equal(rows[0].querySelector(".js-meta").textContent, "Sai mật khẩu hoặc mã OTP");
  assert.equal(rows[0].querySelector(".js-meta").classList.contains("is-warn"), true);
  // Beta (/c/dup-a): duplicate-name warned row -> warning · #tail, no server/protocol
  assert.equal(rows[1].querySelector(".js-meta").textContent, "Cần nhập lại mật khẩu · #dup-a");
  assert.equal(rows[1].querySelector(".js-meta").classList.contains("is-warn"), true);
  // Beta (/c/dup-b): normal row -> server · PROTOCOL · #tail · Đã lưu
  assert.equal(rows[2].querySelector(".js-meta").textContent, "vpn3.example.test · UDP · #dup-b · Đã lưu");
  assert.equal(rows[2].querySelector(".js-meta").classList.contains("is-warn"), false);
});

test("T-M5f: P1-1 cancel lỗi giữ dialog qua snapshot, P2-4 timeout báo lỗi, P2-5 tiêu đề khớp topbar, P2-6 refresh_snapshot, P2-8 ẩn empty state khi Unavailable", async () => {
  const extraIds = ["btn-otp-edit-password", "menu-refresh", "btn-manage-refresh"];
  const { byId, ctrl, mockDoc } = createControllerHarness(extraIds);

  // P2-5: phiên ngoài ở auth_failed / paused / waiting không bao giờ hiện "1 VPN đang hoạt động"
  for (const phase of ["auth_failed", "failed", "paused", "disconnecting", "waiting"]) {
    ctrl.applySnapshot(
      baseSnapshot({
        sessions: [
          {
            session_id: `/s/ext-${phase}`,
            config_path: "/c/1",
            config_name: "vpn-office",
            phase,
            is_external: true,
            can_stop: true,
          },
        ],
        layout_count: 0,
        recommended_layout: "list",
      })
    );
    const expected = phase === "waiting" ? "statusWaiting" : "statusDisconnected";
    assert.equal(byId.get("list-status-label").textContent, t("vi", expected));
    assert.equal(byId.get("top-status-text").textContent, t("vi", expected));
  }

  // P2-8: lần đọc đầu lỗi Unavailable + 0 profile -> hiện banner lỗi, ẩn empty onboarding
  ctrl.applySnapshot(
    baseSnapshot({
      freshness: "unverified",
      profiles: [],
      errors: [{ code: "Unavailable", details: [] }],
    })
  );
  assert.equal(byId.get("list-empty-state").classList.contains("hidden"), true);
  const bannerTexts = byId
    .get("banners")
    .children.map((c) => c.querySelector(".callout-body")?.textContent);
  assert.ok(bannerTexts.includes(t("vi", "error.Unavailable")));

  // P2-6: Tải lại và Ctrl+R gọi refresh_snapshot
  const refreshCalls = [];
  const cleanSnap = baseSnapshot();
  setIpcAdapter({
    async invoke(cmd) {
      refreshCalls.push(cmd);
      if (cmd === "refresh_snapshot" || cmd === "get_snapshot") return cleanSnap;
      return { sessions: [] };
    },
    async listen() { return () => {}; },
  });
  ctrl.applySnapshot(cleanSnap);
  byId.get("menu-refresh").dispatchEvent({ type: "click" });
  await new Promise((r) => setImmediate(r));
  assert.equal(refreshCalls[0], "refresh_snapshot");
  mockDoc.dispatchEvent({ type: "keydown", key: "r", ctrlKey: true, preventDefault() {} });
  await new Promise((r) => setImmediate(r));
  assert.ok(refreshCalls.filter((c) => c === "refresh_snapshot").length >= 2);

  // P1-1: cancel lỗi từ OTP dialog vẫn giữ dialog mở + hiện lỗi sau khi nhận snapshot kế tiếp
  const otpSnap = baseSnapshot({
    sessions: [{ session_id: "/s/otp-fail", config_path: "/c/1", config_name: "vpn-office", phase: "waiting", is_external: false, can_stop: true }],
    attempts: [{ attempt_id: 1, config_path: "/c/1", session_id: "/s/otp-fail", phase: "connecting" }],
    auth_prompts: [
      {
        session_id: "/s/otp-fail",
        round: 1,
        step: "otp",
        slots: [{ name: "static_challenge", label: "OTP", purpose: "ChallengeStatic", echo: false, secret: true }],
        username: "phuoc",
        error_code: "auth_rejected_otp",
      },
    ],
  });
  ctrl.applySnapshot(otpSnap);
  setIpcAdapter({
    async invoke(cmd) {
      if (cmd === "cancel_attempt") throw { code: "Unavailable", details: [] };
      return otpSnap;
    },
    async listen() { return () => {}; },
  });
  byId.get("btn-otp-edit-password").dispatchEvent({ type: "click" });
  await new Promise((r) => setImmediate(r));
  assert.equal(byId.get("dialog-otp").open, true);
  // Nhận snapshot kế tiếp vẫn còn prompt -> hộp OTP không tự đóng
  ctrl.applySnapshot(structuredClone(otpSnap));
  assert.equal(byId.get("dialog-otp").open, true);

  // P2-4: hết thời gian chờ profile hết bận -> đóng hộp OTP và hiện banner lỗi tạm thời
  ctrl.state.otpEditWaitMs = 80;
  setIpcAdapter({
    async invoke(cmd) {
      if (cmd === "cancel_attempt") return null;
      if (cmd === "get_snapshot") return otpSnap;
      return null;
    },
    async listen() { return () => {}; },
  });
  byId.get("btn-otp-edit-password").dispatchEvent({ type: "click" });
  await new Promise((r) => setTimeout(r, 150));
  assert.equal(byId.get("dialog-otp").open, false);
  assert.equal(ctrl.state.transientError?.code, "Unavailable");
});

test("external waiting session explains authentication in heading", () => {
  assert.equal(pendingStatusKey({ sessions: [{phase: "waiting", is_external: true}] }), "statusWaiting");
});

test("T-M5k: cùng host gợi ý ở 5 giây, tên HTML là text, giữ ngưỡng 15 giây cho trường hợp khác", () => {
  for (const lang of ["vi", "en"]) {
    for (const host of ["VPN.EXAMPLE", "other.example", null]) {
      const { byId, ctrl } = createControllerHarness();
      const name = '<img src=x onerror="alert(1)">';
      const snap = baseSnapshot({
        settings: { language: lang }, layout_count: 2, recommended_layout: "list",
        profiles: [
          { path: "/c/1", name, server: host },
          { path: "/c/2", name: "B", server: "vpn.example" },
        ],
        sessions: [
          { session_id: "/s/1", config_path: "/c/1", config_name: name, phase: "connected" },
          { session_id: "/s/2", config_path: "/c/2", config_name: "B", phase: "connecting" },
        ],
      });
      ctrl.applySnapshot(snap);
      const hint = () => byId.get("list-active-sessions").children[1].querySelector(".js-slow");
      ctrl.state.connectingSince.set("/s/2", Date.now() - 4990);
      ctrl.refreshSlowConnect();
      assert.equal(hint().classList.contains("hidden"), true);
      ctrl.state.connectingSince.set("/s/2", Date.now() - 5000);
      ctrl.refreshSlowConnect();
      assert.equal(hint().classList.contains("hidden"), host !== "VPN.EXAMPLE");
      if (host === "VPN.EXAMPLE") {
        const expected = lang === "vi"
          ? `Trùng máy chủ với ${name} đang bật. Thử ngắt ${name} rồi kết nối lại.`
          : `Same server as ${name}, which is on. Try disconnecting ${name}, then connect again.`;
        assert.ok(hint().textContent.includes(expected));
        assert.equal(hint().children.length, 0);
        const card = byId.get("list-active-sessions").children[1];
        ctrl.state.connectingSince.set("/s/2", Date.now() - 6000);
        ctrl.refreshSlowConnect();
        assert.equal(byId.get("list-active-sessions").children[1], card);
      } else {
        ctrl.state.connectingSince.set("/s/2", Date.now() - 15000);
        ctrl.refreshSlowConnect();
        assert.ok(hint().textContent.includes(t(lang, "slowConnectOtherVpn")));
      }
    }
  }
});

test("Compression notice: info, theo profile, giữ qua refresh và đóng riêng (VI/EN)", () => {
  for (const lang of ["vi", "en"]) {
    const { byId, ctrl } = createControllerHarness();
    const name = '<b>VPN</b>';
    const first = { profile_path: "/c/1", profile_name: name };
    const second = { profile_path: "/c/2", profile_name: "B" };
    const snapshot = (notices) => baseSnapshot({ settings: {language: lang}, compression_notices: notices });
    for (let i = 0; i < 3; i++) ctrl.applySnapshot(snapshot([first]));
    const banners = () => byId.get("banners").children.filter(c => c.classList.contains("callout-info"));
    assert.equal(banners().length, 1);
    assert.equal(banners()[0].querySelector(".callout-body").textContent, lang === "vi"
      ? `Đã cho phép nhận dữ liệu nén từ máy chủ cho ${name}.`
      : `Allowed ${name} to receive compressed data from the server.`);
    banners()[0].querySelector(".callout-dismiss").dispatchEvent({type: "click"});
    ctrl.applySnapshot(snapshot([first, second]));
    assert.equal(banners().length, 1);
    assert.ok(banners()[0].querySelector(".callout-body").textContent.includes("B"));
  }
});

test("Snapshot giữ lỗi nhập thiếu: câu 'Nhập đủ các ô.' còn sau snapshot do VPN khác có lưu lượng", async () => {
  const mk = (rx) => baseSnapshot({
    settings: { theme: "dark", language: "vi", minimize_to_tray: true, favorites: [] },
    sessions: [
      { session_id: "/s/0", config_path: "/c/0", config_name: "vpn-khac", phase: "connected", is_external: false, can_stop: true, rx_bytes: rx },
      { session_id: "/s/1", config_path: "/c/1", config_name: "vpn-office", phase: "waiting", is_external: false, can_stop: true },
    ],
    auth_prompts: [{
      session_id: "/s/1", round: 1, step: "login", username: null, error_code: null,
      slots: [
        { name: "username", label: "Username", purpose: "VpnCredentials", echo: true, secret: false },
        { name: "password", label: "Password", purpose: "VpnCredentials", echo: false, secret: true },
      ],
    }],
  });
  const { byId, ctrl } = createControllerHarness();
  setIpcAdapter({ async invoke() { return null; }, async listen() { return () => {}; } });
  ctrl.applySnapshot(mk(100));
  byId.get("auth-username").value = "bob";
  byId.get("auth-password").value = "";
  await ctrl.handleLoginSubmit({ preventDefault() {} });
  assert.equal(byId.get("auth-error-callout").classList.contains("hidden"), false, "trước snapshot");
  ctrl.applySnapshot(mk(200));
  assert.equal(byId.get("auth-error-callout").classList.contains("hidden"), false, "sau snapshot kế tiếp");
});


test("Form typed giữ lỗi nhập thiếu qua snapshot, xóa khi nhập hoặc đổi round", async () => {
  const { byId, ctrl } = createControllerHarness();
  setIpcAdapter({ async invoke() { return null; }, async listen() { return () => {}; } });
  const snapshot = (round, rx) => baseSnapshot({
    sessions: [{ session_id: "/s/1", config_path: "/c/1", phase: "waiting", can_stop: true, rx_bytes: rx }],
    auth_prompts: [{ session_id: "/s/1", round, step: "typed", slots: [{ name: "response", label: "Response", purpose: "ChallengeDynamic", secret: true, echo: false }] }],
  });
  ctrl.applySnapshot(snapshot(1, 100));
  const input = byId.get("auth-typed-fields").querySelector("input");
  input.value = "";
  await ctrl.handleTypedSubmit({ preventDefault() {} });
  const error = byId.get("auth-typed-error-callout");
  assert.equal(error.classList.contains("hidden"), false);
  ctrl.applySnapshot(snapshot(1, 200));
  assert.equal(error.classList.contains("hidden"), false);
  input.value = "a";
  input.dispatchEvent({ type: "input", target: input });
  assert.equal(error.classList.contains("hidden"), true);
  input.value = "";
  await ctrl.handleTypedSubmit({ preventDefault() {} });
  ctrl.applySnapshot(snapshot(2, 300));
  assert.equal(error.classList.contains("hidden"), true);
});

for (const stylesheet of ["main.css", "logs.css"]) {
  test(`Switch: lớp trang trí trong ${stylesheet} không chặn click vào input`, () => {
    const css = fs.readFileSync(path.join(UI_DIR, "styles", stylesheet), "utf8");
    const track = css.match(/(?:^|\n)\.switch-track\s*\{([^}]+)\}/);
    assert.ok(track, "Phải có quy tắc .switch-track");
    assert.match(track[1], /(?:^|;)\s*pointer-events\s*:\s*none\s*(?:;|$)/,
      "Lớp trang trí phải nhường click cho input");
  });
}

// ── Phiên chờ passphrase khi người dùng đang ở Quản lý profile hoặc màn chi tiết ──
const waitingKeySnapshot = (lang = "vi", over = {}) => {
  const snap = baseSnapshot({
    sessions: [{ session_id: "/s/pk", config_path: "/c/1", config_name: "vpn-office", phase: "waiting", device_name: "", is_external: false, can_stop: true, ...over }],
    auth_prompts: [{
      session_id: "/s/pk", round: 1, step: "typed",
      slots: [{ name: "pk_passphrase", label: "Private key passphrase", purpose: "PrivateKeyPassphrase", echo: false, secret: true }],
    }],
  });
  snap.settings = { ...snap.settings, language: lang };
  return snap;
};

test("Chờ passphrase: form tự mở từ màn chính, Quản lý profile và chi tiết, không cướp màn đang nhập dở", () => {
  for (const [from, opens] of [[null, true], ["manage", true], ["detail", true], ["settings", false], ["import", false], ["editCredentials", false]]) {
    const { byId, ctrl } = createControllerHarness();
    ctrl.applySnapshot(baseSnapshot({ sessions: [], auth_prompts: [] }));
    ctrl.state.detailProfilePath = "/c/1";
    if (from === "import") ctrl.state.importDraft.active = true;
    ctrl.state.subview = from;
    ctrl.applySnapshot(waitingKeySnapshot());
    assert.equal(ctrl.state.subview === "auth", opens, `từ ${from}`);
    if (opens) {
      assert.equal(byId.get("auth-typed-form").classList.contains("hidden"), false);
      assert.equal(byId.get("auth-heading").textContent, t("vi", "typedPrivateKeyHeading"));
    }
  }
});

test("Chờ passphrase: đã quay lại thì không tự mở nữa, nhãn đúng và nút Xác thực mở lại form (VI/EN)", () => {
  for (const lang of ["vi", "en"]) {
    const { byId, ctrl } = createControllerHarness(["manage-profiles-rows", "manage-summary"]);
    ctrl.state.dismissedPromptKeys.add("typed:/s/pk:1");
    ctrl.state.subview = "manage";
    ctrl.applySnapshot(waitingKeySnapshot(lang));
    assert.equal(ctrl.state.subview, "manage");
    const meta = byId.get("manage-profiles-rows").children[0].querySelector(".js-meta");
    assert.equal(meta.textContent, t(lang, "statusWaiting"));
    assert.equal(meta.classList.contains("is-warn"), true);
    assert.equal(meta.classList.contains("is-active"), false);
    assert.ok(byId.get("manage-summary").textContent.includes(lang === "vi" ? "0 đang hoạt động" : "0 active"));

    ctrl.state.subview = "detail";
    ctrl.state.detailProfilePath = "/c/1";
    ctrl.render();
    assert.equal(byId.get("detail-status").textContent, t(lang, "statusWaiting"));
    assert.equal(byId.get("btn-detail-action").textContent, t(lang, "authenticate"));
    const btn = byId.get("btn-detail-action");
    btn.dispatchEvent({ type: "click", currentTarget: btn });
    assert.equal(ctrl.state.subview, "auth");
  }
});

test("Nhãn phiên: chỉ phase connected mới ghi đã kết nối", () => {
  assert.equal(sessionStatusKey({ phase: "connected" }), "statusConnected");
  for (const phase of ["reconnecting", "connecting", "resuming", "waiting", "disconnecting", "paused", "failed", "auth_failed", "done", "ended", "la", undefined]) {
    const key = sessionStatusKey({ phase });
    assert.notEqual(key, "statusConnected", String(phase));
    assert.ok(MESSAGES.vi[key] && MESSAGES.en[key], key);
  }
});

// Sites: Rust trả hàng chuẩn; mock chỉ cấp response, không có parser hay validator JS.
const SITE_IDS = ["view-sites", "sites-heading", "sites-description", "sites-profile-name", "sites-input", "sites-search", "sites-search-wrap", "sites-list", "sites-scroll", "sites-stack", "sites-empty", "sites-count", "sites-merge", "sites-merge-text", "sites-error", "sites-error-text", "btn-sites-add", "btn-sites-merge", "btn-sites-cancel", "btn-sites-save", "btn-sites-back", "btn-sites-reconnect", "detail-sites-dt", "detail-sites-count", "detail-sites-notice", "detail-sites-notice-text", "detail-sites-dns", "detail-sites-dns-text", "btn-detail-sites", "import-sites-dt", "import-sites-count", "btn-import-sites", "import-name-input", "import-favorite", "btn-import-cancel", "import-form"];
const siteRow = (ascii, extra = {}) => ({ ascii, display: ascii, existing: false, error: null, overlaps: [], ...extra });
const siteList = (rows = [], extra = {}) => ({ rows, added: 0, duplicates: 0, merges: [], ...extra });
const settleSites = () => new Promise(resolve => setImmediate(resolve));
function sitesHarness(initial = siteList(), language = "vi") {
  const h = createControllerHarness(SITE_IDS);
  // Cấu trúc cuộn như index.html; list chỉ chứa các listitem.
  const stack = h.byId.get("sites-stack");
  const scroll = h.byId.get("sites-scroll");
  stack.appendChild(scroll);
  scroll.appendChild(h.byId.get("sites-list"));
  scroll.appendChild(h.byId.get("sites-empty"));
  for (const id of ["sites-merge", "sites-error"]) stack.appendChild(h.byId.get(id));
  h.byId.get("sites-merge").appendChild(h.byId.get("btn-sites-merge"));
  scroll.scrollTop = 0;
  const snap = baseSnapshot(); snap.settings.language = language;
  h.ctrl.applySnapshot(snap);
  h.ctrl.state.detailProfilePath = "/c/1"; h.ctrl.state.subview = "detail"; h.ctrl.render();
  const calls = [];
  const responses = [];
  setIpcAdapter({ async invoke(cmd, args) {
    calls.push({cmd, args});
    if (cmd === "get_profile_sites") return initial;
    if (cmd === "evaluate_sites") return responses.length ? responses.shift() : initial;
    if (["get_snapshot", "refresh_snapshot"].includes(cmd)) return snap;
    return null;
  }, async listen() { return () => {}; } });
  return { ...h, snap, calls, responses };
}

test("T-006: danh sách chừa 12px bên phải cho overlay scrollbar, giữ nguyên đường kẻ", () => {
  const css = fs.readFileSync(path.join(UI_DIR, "styles/main.css"), "utf8");
  const row = css.match(/(?:^|\n)\.site-row\s*\{([^}]+)\}/);
  assert.ok(row, "Phải có quy tắc .site-row");
  assert.match(row[1], /(?:^|;)\s*padding-right\s*:\s*12px\s*(?:;|$)/,
    "Khoảng đệm đưa nút xóa ra khỏi thanh cuộn phủ mà không rút ngắn divider");
});

for (const [lang, label, cases] of [
  ["vi", "Lưu", ["1 trang", "1 trang · vừa thêm 1", "1 trang · bỏ 1 dòng trùng", "1 trang · vừa thêm 2, bỏ 3 dòng trùng"]],
  ["en", "Save", ["1 site", "1 site · added 1", "1 site · skipped 1 duplicate", "1 site · added 2, skipped 3 duplicates"]],
]) {
  test(`T-006: nút Lưu dùng bản dịch (${lang})`, async () => {
    const h = sitesHarness(siteList([siteRow("a.example.com")]), lang);
    await h.ctrl.openSites("detail");
    assert.equal(h.byId.get("btn-sites-save").textContent, label);
  });
  test(`T-006: thống kê bỏ số 0 (${lang})`, async () => {
    const h = sitesHarness(siteList([siteRow("a.example.com")]), lang);
    await h.ctrl.openSites("detail");
    for (const [i, [added, duplicates]] of [[0, 0], [1, 0], [0, 1], [2, 3]].entries()) {
      h.responses.push(siteList([siteRow("a.example.com")], { added, duplicates }));
      await h.ctrl.changeSites({ paste: "a.example.com" });
      assert.equal(h.byId.get("sites-count").textContent, cases[i]);
    }
  });
}

test("T-004: Import Xong chỉ ghi draft, Hủy/Back giữ origin và hủy Import bỏ mọi sites", async () => {
  const h = sitesHarness(siteList([siteRow("fixed.example.com", {existing: true})]));
  const {ctrl, byId, calls, responses} = h;
  ctrl.state.prevSubview = "manage";
  ctrl.state.importDraft.loadPreview("/tmp/test.ovpn", {suggested_name:"Original", sites:["fixed.example.com"]});
  ctrl.state.subview = "import"; ctrl.render();
  const input = byId.get("import-name-input"); input.value = "Đã sửa <profile>";
  input.dispatchEvent({type:"input",currentTarget:input});
  byId.get("import-favorite").checked = true;
  byId.get("import-favorite").dispatchEvent({type:"change",currentTarget:byId.get("import-favorite")});
  await ctrl.openSites("import");
  assert.equal(byId.get("btn-sites-save").textContent, "Xong");
  assert.equal(byId.get("sites-profile-name").textContent, "Đã sửa <profile>");
  responses.push(siteList([siteRow("fixed.example.com", {existing:true}), siteRow("xn--bcher-kva.de",{display:"bücher.de"})]));
  await ctrl.changeSites({paste:"https://bücher.de/a"}); await ctrl.saveSites();
  assert.equal(ctrl.state.subview,"import"); assert.equal(ctrl.state.prevSubview,"manage");
  assert.deepEqual(ctrl.state.importDraft.sites,["xn--bcher-kva.de"]);
  assert.equal(input.value,"Đã sửa <profile>"); assert.equal(byId.get("import-favorite").checked,true);
  assert.ok(!calls.some(c => ["import_profile","save_profile_sites","connect_profile"].includes(c.cmd)));
  responses.push(siteList([siteRow("xn--bcher-kva.de")])); await ctrl.openSites("import");
  responses.push(siteList([siteRow("discard.example.com")])); await ctrl.changeSites({paste:"discard.example.com"});
  byId.get("btn-sites-back").dispatchEvent({type:"click"});
  assert.deepEqual(ctrl.state.importDraft.sites,["xn--bcher-kva.de"]);
  ctrl.navigateBack();
  assert.equal(ctrl.state.subview,"manage");
  assert.deepEqual(ctrl.state.importDraft.sites,[]); assert.deepEqual(ctrl.state.importDraft.fixedSites,[]);
  assert.equal(ctrl.state.importDraft.active,false);
});

test("T-004: fixed trước, không xóa được; Unicode, tên VPN và lỗi dùng text", async () => {
  const unsafe = '<img src=x onerror="alert(1)">';
  const h = sitesHarness(siteList([siteRow("fixed.example.com",{existing:true}),siteRow("xn--bcher-kva.de",{display:"bücher.de",overlaps:[unsafe]})]));
  await h.ctrl.openSites("detail");
  const rows = h.byId.get("sites-list").children;
  assert.equal(rows.length,2);
  assert.equal(rows[0].querySelector(".site-note").textContent,t("vi","sitesExisting"));
  assert.equal(rows[0].querySelector("button").classList.contains("hidden"),true);
  assert.equal(rows[1].querySelector(".site-name").textContent,"bücher.de");
  assert.ok(rows[1].querySelector(".site-note").textContent.includes(unsafe));
  assert.equal(rows[1].querySelector(".site-note").innerHTML,"");
  assert.equal(h.byId.get("btn-sites-save").disabled,false,"Overlap vẫn cho lưu");
  h.responses.push(siteList([siteRow(unsafe,{error:"invalid"})]));
  await h.ctrl.changeSites({paste:unsafe});
  const row = h.byId.get("sites-list").children[0];
  assert.equal(row.querySelector(".site-name").textContent,unsafe);
  assert.equal(row.querySelector(".site-note").classList.contains("err"),true);
  assert.equal(h.byId.get("btn-sites-save").disabled,true);
  await h.ctrl.saveSites(); assert.ok(!h.calls.some(c => c.cmd === "save_profile_sites"));
});

test("T-004: tìm kiếm từ 8 hàng, số sau paste và merge chỉ gửi khi bấm", async () => {
  const seven = Array.from({length:7},(_,i)=>siteRow(`a${i}.example.com`));
  const hint = {parent:"example.com", display:"example.com", count:7};
  const h = sitesHarness(siteList(seven,{merges:[hint]})); await h.ctrl.openSites("detail");
  assert.equal(h.byId.get("sites-search-wrap").classList.contains("hidden"),true);
  assert.ok(h.calls.filter(c=>c.cmd === "evaluate_sites").every(c=>c.args.merge === null));
  h.responses.push(siteList([...seven,siteRow("only.example.net")],{added:1,duplicates:2,merges:[hint]}));
  const field = h.byId.get("sites-input");
  field.dispatchEvent({type:"paste", clipboardData:{getData:()=>"BULK from clipboard"}, preventDefault(){}});
  await settleSites();
  assert.equal(h.calls.at(-1).args.paste,"BULK from clipboard");
  assert.equal(h.byId.get("sites-search-wrap").classList.contains("hidden"),false);
  assert.equal(h.byId.get("sites-count").textContent,"8 trang · vừa thêm 1, bỏ 2 dòng trùng");
  const search = h.byId.get("sites-search"); search.value = "only";
  search.dispatchEvent({type:"input",currentTarget:search});
  assert.equal(h.byId.get("sites-list").children.length,1);
  assert.equal(h.byId.get("sites-list").children[0].querySelector(".site-name").textContent,"only.example.net");
  h.responses.push(siteList([siteRow("example.com"),siteRow("only.example.net")]));
  h.byId.get("btn-sites-merge").dispatchEvent({type:"click"}); await settleSites();
  assert.equal(h.calls.at(-1).args.merge,"example.com");
  assert.equal(h.byId.get("sites-search-wrap").classList.contains("hidden"),true);
});

test("T-004: Enter gửi nguyên input sang Rust, IME không thêm và aria có tên", async () => {
  const h = sitesHarness(); await h.ctrl.openSites("detail");
  const field = h.byId.get("sites-input"); field.value = "HTTPS://user@BÜCHER.de:443/a";
  const before = h.calls.length;
  field.dispatchEvent({type:"keydown", key:"Enter", isComposing:true, currentTarget:field, preventDefault(){}});
  assert.equal(h.calls.length,before);
  field.dispatchEvent({type:"keydown", key:"Enter", isComposing:false, currentTarget:field, preventDefault(){}});
  await settleSites();
  assert.equal(h.calls.at(-1).args.paste,"HTTPS://user@BÜCHER.de:443/a");
  assert.equal(field.value,"");
  assert.equal(field.getAttribute("aria-label"),t("vi","sitesInput"));
  assert.equal(h.byId.get("btn-sites-back").getAttribute("aria-label"),t("vi","aria.back"));
});

test("T-004: Lưu một IPC, chặn click lặp, không nối lại và cập nhật path Detail", async () => {
  const h = sitesHarness(siteList([siteRow("a.example.com")])); await h.ctrl.openSites("detail");
  let finish;
  setIpcAdapter({async invoke(cmd,args) {
    h.calls.push({cmd,args});
    if (cmd === "save_profile_sites") return new Promise(resolve=>{finish=resolve;});
    if (["get_snapshot", "refresh_snapshot"].includes(cmd)) return {...h.snap, profiles:[{...h.snap.profiles[0],path:"/c/new",site_count:1}]};
    return null;
  }});
  const saving = h.ctrl.saveSites(); await h.ctrl.saveSites();
  h.ctrl.navigateBack(); assert.equal(h.ctrl.state.subview,"sites");
  assert.equal(h.byId.get("btn-sites-save").disabled,true);
  finish("/c/new"); await saving;
  assert.equal(h.ctrl.state.detailProfilePath,"/c/new"); assert.equal(h.ctrl.state.subview,"detail");
  assert.equal(h.calls.filter(c=>c.cmd === "save_profile_sites").length,1);
  assert.ok(!h.calls.some(c=>["reconnect_profile","disconnect_session","connect_profile"].includes(c.cmd)));
});

test("T-004: reconnect một IPC, notice từ snapshot còn sau mở lại Detail", async () => {
  const h = sitesHarness();
  const snap = {...h.snap, sessions:[{session_id:"/s/old", config_path:"/c/gone", config_name:"vpn-office",phase:"connected",can_stop:true,sites_pending:true,sites_no_dns:true}]};
  h.ctrl.applySnapshot(snap); h.ctrl.state.subview="detail"; h.ctrl.render();
  assert.equal(h.byId.get("detail-sites-notice").classList.contains("hidden"),false);
  assert.equal(h.byId.get("detail-sites-dns-text").textContent,"VPN này không cấp DNS nên danh sách trang không có tác dụng.");
  let finish; setIpcAdapter({async invoke(cmd,args){h.calls.push({cmd,args}); return new Promise(resolve=>{finish=resolve;});}});
  const reconnecting = h.ctrl.reconnectSites(); await h.ctrl.reconnectSites(); finish(); await reconnecting;
  assert.deepEqual(h.calls,[{cmd:"reconnect_profile",args:{configPath:"/c/1"}}]);
  h.ctrl.state.subview=null; h.ctrl.render(); h.ctrl.state.subview="detail"; h.ctrl.render();
  assert.equal(h.byId.get("detail-sites-notice").classList.contains("hidden"),false);
});

test("T-004: auth không tự rời màn sites; readonly và unique-name mapping", async () => {
  const h = sitesHarness(); await h.ctrl.openSites("detail");
  const snap = {...h.snap, sessions:[{session_id:"/s/1",config_path:"/c/1",phase:"waiting"}], auth_prompts:[{session_id:"/s/1",round:1,step:"login",profile_path:"/c/1",slots:[]}]};
  h.ctrl.applySnapshot(snap); assert.equal(h.ctrl.state.subview,"sites");
  h.ctrl.applySnapshot({...snap,readonly:true});
  await h.ctrl.saveSites(); assert.ok(!h.calls.some(c=>c.cmd === "save_profile_sites"));
  const profile = h.snap.profiles[0]; const orphan = {config_path:"/c/gone",config_name:profile.name};
  assert.equal(resolveSessionProfile(orphan,[profile]),profile);
  const duplicate = {...profile,path:"/c/other"};
  assert.equal(resolveSessionProfile(orphan,[profile,duplicate]),null);
  assert.equal(resolveSessionProfile({...orphan,config_path:profile.path},[profile,duplicate]),profile);
});

test("T-004: VI/EN sites, số ít tiếng Anh và Done trong import", async () => {
  for (const [key, expected] of [["sitesCount","1 site"],["sitesInvalidCount","1 row needs fixing"],["sitesDuplicates","skipped 1 duplicate"],["sitesMergeHint","1 site shares example.com. Merging makes every site under this domain use the VPN."]]) {
    assert.equal(t("en",key,{count:1,parent:"example.com"}),expected);
  }
  for (const key of Object.keys(MESSAGES.vi).filter(k=>k.startsWith("sites"))) assert.ok(MESSAGES.en[key]);
  const h = sitesHarness(siteList(),"en");
  h.ctrl.state.importDraft.loadPreview("/tmp/a.ovpn",{suggested_name:"A"});
  h.ctrl.state.subview="import"; await h.ctrl.openSites("import");
  assert.equal(h.byId.get("btn-sites-save").textContent,"Done");
  assert.equal(h.byId.get("sites-heading").textContent,t("en","sitesTitle"));
});


const manySites = (count) => Array.from({ length: count }, (_, i) => siteRow(`site${i}.example.com`, { existing: i === 0 }));
const mergeHint = { parent: "example.com", display: "example.com", count: 6 };

for (const count of [7, 8]) {
  test(`T-008: gợi ý gộp ở đúng vùng khi có ${count} hàng`, async () => {
    const h = sitesHarness(siteList(manySites(count), { merges: [mergeHint] }));
    await h.ctrl.openSites("detail");
    const hint = h.byId.get("sites-merge");
    const scroll = h.byId.get("sites-scroll");
    const stack = h.byId.get("sites-stack");
    assert.equal(hint.parentNode, count >= 8 ? scroll : stack);
    const siblings = hint.parentNode.children;
    assert.ok(count >= 8
      ? siblings.indexOf(hint) < siblings.indexOf(h.byId.get("sites-list"))
      : siblings.indexOf(hint) > siblings.indexOf(scroll));
    assert.ok(!h.byId.get("sites-list").children.includes(hint));
    assert.ok(h.byId.get("sites-list").children.every(row => row.getAttribute("role") === "listitem"));
  });
}

test("T-008: mở lại và đổi tìm kiếm cuộn về đầu, render và xóa giữ vị trí", async () => {
  const rows = manySites(10);
  const h = sitesHarness(siteList(rows));
  const scroll = h.byId.get("sites-scroll");
  scroll.scrollTop = 140;
  await h.ctrl.openSites("detail");
  assert.equal(scroll.scrollTop, 0, "Lần mở đầu không giữ vị trí từ màn trước");
  scroll.scrollTop = 140;
  h.ctrl.render();
  assert.equal(scroll.scrollTop, 140);
  h.responses.push(siteList(rows.slice(0, -1)));
  await h.ctrl.changeSites({ remove: 9 });
  assert.equal(scroll.scrollTop, 140, "Xóa không tự nhảy lên đầu");
  const search = h.byId.get("sites-search");
  search.value = "site";
  search.dispatchEvent({ type: "input", currentTarget: search });
  assert.equal(scroll.scrollTop, 0);
  scroll.scrollTop = 90;
  search.value = "";
  search.dispatchEvent({ type: "input", currentTarget: search });
  assert.equal(scroll.scrollTop, 0, "Xóa bộ lọc cũng về đầu");
  scroll.scrollTop = 180;
  h.ctrl.navigateBack();
  await h.ctrl.openSites("detail");
  assert.equal(scroll.scrollTop, 0, "Mở lại thấy các hàng có sẵn đầu tiên");
  assert.equal(h.byId.get("sites-list").children[0].querySelector(".site-note").textContent, t("vi", "sitesExisting"));
});

test("T-008: chuyển 8 → 7 hàng giữ nút gộp, focus và click sau render", async () => {
  const h = sitesHarness(siteList(manySites(8), { merges: [mergeHint] }));
  await h.ctrl.openSites("detail");
  const button = h.byId.get("btn-sites-merge");
  button.focus = (options) => { h.mockDoc.activeElement = button; button.focusOptions = options; };
  button.focus();
  const stack = h.byId.get("sites-stack");
  const insert = stack.insertBefore.bind(stack);
  stack.insertBefore = (node, ref) => {
    if (node === h.byId.get("sites-merge")) h.mockDoc.activeElement = null;
    insert(node, ref);
  };
  h.responses.push(siteList(manySites(7), { merges: [mergeHint] }));
  await h.ctrl.changeSites({ remove: 7 });
  h.ctrl.render();
  assert.equal(h.mockDoc.activeElement, button);
  assert.deepEqual(button.focusOptions, { preventScroll: true });
  assert.equal(h.byId.get("sites-merge").parentNode, stack);
  h.responses.push(siteList([siteRow("example.com")]));
  button.dispatchEvent({ type: "click" });
  await settleSites();
  assert.equal(h.calls.at(-1).cmd, "evaluate_sites");
  assert.equal(h.calls.at(-1).args.merge, "example.com");
});

test("T-008: vùng cuộn bọc list và empty, không đổi role list", () => {
  const html = fs.readFileSync(path.join(UI_DIR, "index.html"), "utf8");
  assert.match(html, /id="sites-scroll">\s*<div class="sites-list" id="sites-list" role="list"><\/div>\s*<div class="sites-empty hidden" id="sites-empty"><\/div>\s*<\/div>/);
});


test("T-008: dán thêm cuộn tới hàng mới đầu tiên từ Rust, trùng hoặc bị lọc thì giữ nguyên", async () => {
  const rows = manySites(8);
  const h = sitesHarness(siteList(rows, { merges: [mergeHint] }));
  await h.ctrl.openSites("detail");
  const scroll = h.byId.get("sites-scroll");
  scroll.getBoundingClientRect = () => ({ top: 200, bottom: 400 });
  const create = h.mockDoc.createElement;
  h.mockDoc.createElement = (tag) => {
    const node = create(tag);
    node.getBoundingClientRect = () => ({ top: 500, bottom: 542 });
    return node;
  };
  scroll.scrollTop = 75;
  const added = [...rows, siteRow("new.example.com"), siteRow("next.example.com")];
  h.responses.push(siteList(added, { added: 2, duplicates: 1, merges: [mergeHint] }));
  await h.ctrl.changeSites({ paste: "HTTPS://NEW.EXAMPLE.COM/path next.example.com" });
  assert.equal(scroll.scrollTop, 217, "Chỉ cuộn đủ để thấy hàng đầu vừa thêm");
  scroll.scrollTop = 75;
  h.responses.push(siteList(added, { duplicates: 1 }));
  await h.ctrl.changeSites({ paste: "new.example.com" });
  assert.equal(scroll.scrollTop, 75);
  const search = h.byId.get("sites-search");
  search.value = "site0";
  search.dispatchEvent({ type: "input", currentTarget: search });
  scroll.scrollTop = 30;
  h.responses.push(siteList([...added, siteRow("hidden.example.com")], { added: 1 }));
  await h.ctrl.changeSites({ paste: "hidden.example.com" });
  assert.equal(scroll.scrollTop, 30, "Không xóa bộ lọc để tìm hàng bị ẩn");
});

// ── Kết quả xác thực hiện ngay trong form đang mở ───────────────────────
function authWatchHarness() {
  const calls = [];
  let latest = null;
  setIpcAdapter({
    async invoke(cmd, args) {
      calls.push({ cmd, args });
      return cmd === "get_snapshot" ? latest : null;
    },
    async listen() {
      return () => {};
    },
  });
  const { byId, mockDoc, ctrl } = createControllerHarness();
  const profile = { path: "/c/1", name: "vpn-office", usable: true, saved: true, can_auto_fill: false, remember: true, username: "phuoc", last_error_code: null };
  const session = (id, phase) => ({ session_id: id, config_path: "/c/1", config_name: "vpn-office", phase, is_external: false, can_stop: true });
  const otp = (id, extra = {}) => ({ session_id: id, round: 1, step: "otp", slots: [{ name: "static_challenge", label: "OTP", purpose: "ChallengeStatic", echo: true, secret: false }], error_code: null, ...extra });
  const login = (id, extra = {}) => ({ session_id: id, round: 0, step: "login", slots: [{ name: "username", label: "U", purpose: "VpnCredentials", echo: true, secret: false }, { name: "password", label: "P", purpose: "VpnCredentials", echo: false, secret: true }], error_code: null, can_use_saved_unbound: false, keyring_locked_read: false, username: "phuoc", ...extra });
  const snap = (sessions, prompts, extra = {}) =>
    baseSnapshot({ freshness: "verified", profiles: [{ ...profile, ...extra }], sessions, auth_prompts: prompts,
      attempts: sessions.filter((s) => ["waiting", "connecting"].includes(s.phase)).map((s) => ({
        attempt_id: [...s.session_id].reduce((id, c) => id * 31 + c.charCodeAt(0), 0),
        config_path: s.config_path, session_id: s.session_id, phase: "connecting",
      })),
    });
  const tick = () => new Promise((r) => setTimeout(r, 0));
  return { calls, byId, mockDoc, ctrl, session, otp, login, snap, tick, setLatest: (s) => { latest = s; } };
}
const hidden = (el) => el.classList.contains("hidden");
const connects = (calls) => calls.filter((c) => c.cmd === "connect_profile").length;

test("OTP rejected: popup stays open, reconnects once and shows the error inside", async () => {
  const h = authWatchHarness();
  h.ctrl.applySnapshot(h.snap([h.session("/s/1", "waiting")], [h.otp("/s/1")]));
  h.ctrl.state.otpState.handlePaste("111111", 0);
  await h.ctrl.handleOtpSubmit({ preventDefault() {} });
  h.ctrl.applySnapshot(h.snap([h.session("/s/1", "connecting")], []));
  assert.equal(h.byId.get("dialog-otp").open, true);
  assert.equal(h.byId.get("btn-otp-confirm").disabled, true);
  assert.equal(h.byId.get("btn-otp-confirm").textContent, t("vi", "authChecking"));

  const rejected = { last_error_code: "auth_rejected_otp" };
  h.ctrl.applySnapshot(h.snap([h.session("/s/1", "auth_failed")], [], rejected));
  assert.equal(connects(h.calls), 0, "chờ phiên cũ được dọn");
  h.setLatest(h.snap([h.session("/s/2", "waiting")], [h.otp("/s/2", { error_code: "auth_rejected_otp" })], rejected));
  h.ctrl.applySnapshot(h.snap([], [], rejected));
  h.ctrl.applySnapshot(h.snap([], [], rejected));
  assert.equal(h.byId.get("dialog-otp").open, true);
  await h.tick();
  assert.equal(connects(h.calls), 1);
  assert.equal(h.byId.get("dialog-otp").open, true);
  assert.equal(hidden(h.byId.get("otp-error-callout")), false);
  assert.equal(h.byId.get("otp-error-msg").textContent, t("vi", "authRejectedOtpHint"));
  assert.equal(h.byId.get("btn-otp-confirm").disabled, false);
  assert.equal(h.ctrl.state.otpState.binding.sessionId, "/s/2");
  assert.equal(h.ctrl.state.otpState.getValue(), "");
});

test("OTP accepted closes the popup; a non-auth failure closes it without reconnecting", async () => {
  for (const end of ["connected", "gone"]) {
    const h = authWatchHarness();
    h.ctrl.applySnapshot(h.snap([h.session("/s/1", "waiting")], [h.otp("/s/1")]));
    h.ctrl.state.otpState.handlePaste("111111", 0);
    await h.ctrl.handleOtpSubmit({ preventDefault() {} });
    h.ctrl.applySnapshot(end === "connected"
      ? h.snap([h.session("/s/1", "connected")], [])
      : h.snap([], [], { last_error_code: "connect_failed" }));
    await h.tick();
    assert.equal(h.byId.get("dialog-otp").open, false);
    assert.equal(connects(h.calls), 0);
  }
});

test("Cancel while checking stops the session and never reconnects", async () => {
  const h = authWatchHarness();
  h.ctrl.applySnapshot(h.snap([h.session("/s/1", "waiting")], [h.otp("/s/1")]));
  h.ctrl.state.otpState.handlePaste("111111", 0);
  await h.ctrl.handleOtpSubmit({ preventDefault() {} });
  h.ctrl.applySnapshot(h.snap([h.session("/s/1", "connecting")], []));
  h.byId.get("btn-otp-cancel").dispatchEvent({ type: "click" });
  await h.tick();
  assert.ok(h.calls.some((c) => c.cmd === "disconnect_session"));
  h.ctrl.applySnapshot(h.snap([], [], { last_error_code: "auth_rejected_otp" }));
  await h.tick();
  assert.equal(connects(h.calls), 0);
  assert.equal(h.byId.get("dialog-otp").open, false);
});

test("Second OTP rejection moves to login with the saved-password button", async () => {
  const h = authWatchHarness();
  h.ctrl.applySnapshot(h.snap([h.session("/s/1", "waiting")], [h.otp("/s/1")]));
  h.ctrl.state.otpState.handlePaste("111111", 0);
  await h.ctrl.handleOtpSubmit({ preventDefault() {} });
  const bad = { last_error_code: "auth_rejected_otp_twice", saved_suspect: true };
  h.setLatest(h.snap([h.session("/s/2", "waiting")], [h.login("/s/2", { error_code: "auth_rejected_otp_twice", can_use_saved_unbound: true })], bad));
  h.ctrl.applySnapshot(h.snap([], [], bad));
  await h.tick();
  assert.equal(h.byId.get("dialog-otp").open, false);
  assert.equal(h.ctrl.state.subview, "auth");
  assert.equal(hidden(h.byId.get("btn-auth-use-saved")), false);
  assert.equal(h.byId.get("auth-error-text").textContent, t("vi", "savedPasswordRetryHint"));

  await h.ctrl.handleUseSavedCredential();
  assert.ok(h.calls.some((c) => c.cmd === "use_saved_credential"));
  h.ctrl.applySnapshot(h.snap([h.session("/s/2", "waiting")], [h.otp("/s/2")], bad));
  assert.equal(h.byId.get("dialog-otp").open, true);
  assert.equal(h.ctrl.state.subview, null);
});

test("Wrong password: login form stays open and shows the error on the new session", async () => {
  const h = authWatchHarness();
  h.ctrl.applySnapshot(h.snap([h.session("/s/1", "waiting")], [h.login("/s/1")], { saved: false }));
  h.byId.get("auth-username").value = "phuoc";
  h.byId.get("auth-password").value = "wrong";
  await h.ctrl.handleLoginSubmit({ preventDefault() {} });
  h.ctrl.applySnapshot(h.snap([h.session("/s/1", "connecting")], [], { saved: false }));
  assert.equal(h.ctrl.state.subview, "auth");
  assert.equal(h.byId.get("btn-auth-submit").disabled, true);
  const bad = { saved: false, last_error_code: "auth_rejected" };
  h.setLatest(h.snap([h.session("/s/2", "waiting")], [h.login("/s/2", { error_code: "auth_rejected" })], bad));
  h.ctrl.applySnapshot(h.snap([], [], bad));
  assert.equal(h.ctrl.state.subview, "auth");
  await h.tick();
  assert.equal(connects(h.calls), 1);
  assert.equal(h.ctrl.state.activeAuthSessionId, "/s/2");
  assert.equal(h.byId.get("btn-auth-submit").disabled, false);
  assert.equal(h.byId.get("auth-error-text").textContent, t("vi", "authRejectedHint"));
});

// ── T-009: watch theo profile, restart có chủ đích và dialog close bất đồng bộ ──
function deferred() {
  let resolve;
  let reject;
  const promise = new Promise((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}
const submitEvent = () => ({ preventDefault() {} });
const rejectedOtp = { last_error_code: "auth_rejected_otp" };
function dismissWatch(h, step, route) {
  if (route === "back") h.ctrl.navigateBack();
  else if (route === "escape" && step === "otp") {
    const dialog = h.byId.get("dialog-otp");
    const event = { type: "cancel", defaultPrevented: false, preventDefault() { this.defaultPrevented = true; } };
    dialog.dispatchEvent(event);
    if (!event.defaultPrevented) dialog.close();
  } else if (route === "escape") {
    h.mockDoc.dispatchEvent({ type: "keydown", key: "Escape", preventDefault() {} });
  } else h.byId.get(`btn-${step === "otp" ? "otp" : "auth"}-${route}`).dispatchEvent({ type: "click" });
}
async function submitWatched(h, step, { purpose = "ChallengeStatic", round = 3, autofill = false } = {}) {
  const prompt = step === "otp"
    ? h.otp("/s/1", { round, slots: [{ name: "challenge", purpose, echo: true, secret: false }] })
    : h.login("/s/1", { round });
  h.ctrl.applySnapshot(h.snap([h.session("/s/1", "waiting")], [prompt], { can_auto_fill: autofill }));
  if (step === "otp") {
    h.ctrl.state.otpState.handlePaste("001234", 0);
    return h.ctrl.handleOtpSubmit(submitEvent());
  }
  h.byId.get("auth-username").value = "phuoc";
  h.byId.get("auth-password").value = "test-only-password";
  return h.ctrl.handleLoginSubmit(submitEvent());
}

for (const purpose of ["ChallengeDynamic", "AuthPending"]) {
  test(`T-009: ${purpose} có mật khẩu lưu không gửi credentials trước nút Thử lại`, async () => {
    const h = authWatchHarness();
    let credentialSends = 0;
    setIpcAdapter({ async invoke(cmd, args) {
      h.calls.push({ cmd, args });
      // Đường connect bình thường có thể tự điền và liên hệ máy chủ để lấy dynamic challenge.
      if (cmd === "connect_profile") credentialSends++;
      return null;
    } });
    await submitWatched(h, "otp", { purpose, autofill: true });
    h.ctrl.applySnapshot(h.snap([], [], { ...rejectedOtp, can_auto_fill: true }));
    await h.tick();
    assert.equal(credentialSends, 0);
    assert.equal(h.byId.get("btn-otp-confirm").textContent, t("vi", "retry"));
    assert.equal(h.byId.get("btn-otp-confirm").disabled, false);
    assert.equal(h.byId.get("otp-flex-input").disabled, true);
    assert.equal(hidden(h.byId.get("otp-error-callout")), false);
    assert.equal(h.ctrl.state.otpState.getValue(), "");
    await h.ctrl.handleOtpSubmit(submitEvent());
    assert.equal(credentialSends, 1);
    await h.ctrl.handleOtpSubmit(submitEvent());
    assert.equal(credentialSends, 1, "một click chỉ mở một phiên");
    assert.equal(h.calls.filter((c) => c.cmd === "submit_auth").length, 1);
  });
}

test("T-009: login có auto-fill giữ lỗi và đợi click; chỉ can_auto_fill=false mới tự restart", async () => {
  const h = authWatchHarness();
  await submitWatched(h, "login", { autofill: true });
  h.ctrl.applySnapshot(h.snap([], [], { last_error_code: "auth_rejected", can_auto_fill: true }));
  await h.tick();
  assert.equal(connects(h.calls), 0);
  assert.equal(h.ctrl.state.subview, "auth");
  assert.equal(h.byId.get("auth-password").disabled, true);
  assert.equal(h.byId.get("btn-auth-submit").disabled, false);
  assert.equal(h.byId.get("btn-auth-submit").textContent, t("vi", "retry"));
  assert.equal(hidden(h.byId.get("auth-error-callout")), false);
  await h.ctrl.handleLoginSubmit(submitEvent());
  await h.ctrl.handleLoginSubmit(submitEvent());
  assert.equal(connects(h.calls), 1);
});

for (const step of ["otp", "login"]) {
  const routes = step === "otp" ? ["cancel", "close", "escape", "back"] : ["cancel", "back", "escape"];
  for (const route of routes) {
    test(`T-009: ${step} ${route} hủy khi checking và khi connect đang chạy`, async () => {
      for (const restarting of [false, true]) {
        const h = authWatchHarness();
        await submitWatched(h, step);
        const gate = deferred();
        let entered = false;
        if (restarting) {
          setIpcAdapter({ async invoke(cmd, args) {
            h.calls.push({ cmd, args });
            if (cmd === "connect_profile") { entered = true; await gate.promise; }
            return null;
          } });
          h.ctrl.applySnapshot(h.snap([], [], step === "otp" ? rejectedOtp : { last_error_code: "auth_rejected", can_auto_fill: false }));
          await h.tick();
          assert.equal(entered, true);
        } else h.ctrl.applySnapshot(h.snap([h.session("/s/1", "connecting")], []));
        dismissWatch(h, step, route);
        await h.tick();
        assert.ok(h.calls.some((c) => c.cmd === (restarting ? "cancel_attempt" : "disconnect_session")));
        gate.resolve();
        await h.tick();
        h.ctrl.applySnapshot(h.snap([], [], rejectedOtp));
        await h.tick();
        assert.equal(connects(h.calls), restarting ? 1 : 0);
        assert.equal(h.byId.get("dialog-otp").open, false);
        assert.notEqual(h.ctrl.state.subview, "auth");
      }
    });
  }
}

test("T-009: close bất đồng bộ không mở lại prompt cũ hoặc xóa binding vừa mở", async () => {
  const h = authWatchHarness();
  await submitWatched(h, "otp");
  // Prompt cũ vẫn trong snapshot khi disconnect render đồng bộ.
  h.byId.get("btn-otp-cancel").dispatchEvent({ type: "click" });
  assert.equal(h.byId.get("dialog-otp").open, false);
  const newer = h.snap([{ ...h.session("/s/2", "waiting"), config_path: "/c/2" }], [h.otp("/s/2")]);
  newer.profiles.push({ ...newer.profiles[0], path: "/c/2", name: "vpn-two" });
  h.ctrl.applySnapshot(newer);
  const binding = h.ctrl.state.otpState.binding;
  assert.equal(binding.sessionId, "/s/2");
  await h.tick();
  assert.equal(h.byId.get("dialog-otp").open, true);
  assert.equal(h.ctrl.state.otpState.binding, binding);
  h.ctrl.state.otpState.handlePaste("001234", 0);
  await h.ctrl.handleOtpSubmit(submitEvent());
  assert.equal(h.calls.filter((c) => c.cmd === "submit_auth").length, 2);
});

test("T-009: watch login B sống qua OTP A và lỗi B theo sau popup A", async () => {
  const h = authWatchHarness();
  const profileB = { path: "/c/b", name: "vpn-b", usable: true, saved: false, can_auto_fill: false };
  const sessionB = (phase) => ({ ...h.session("/s/b", phase), config_path: "/c/b", config_name: "vpn-b" });
  const multi = (sessions, prompts, bad = false) => ({
    ...h.snap(sessions, prompts),
    profiles: [...h.snap([], []).profiles, { ...profileB, last_error_code: bad ? "auth_rejected" : null }],
  });
  h.ctrl.applySnapshot(multi([sessionB("waiting")], [h.login("/s/b")]));
  h.byId.get("auth-username").value = "user-b";
  h.byId.get("auth-password").value = "test-password-b";
  await h.ctrl.handleLoginSubmit(submitEvent());
  h.ctrl.applySnapshot(multi([sessionB("connecting"), h.session("/s/1", "waiting")], [h.otp("/s/1")]));
  h.ctrl.state.otpState.handlePaste("001234", 0);
  await h.ctrl.handleOtpSubmit(submitEvent());
  const nextB = { ...sessionB("waiting"), session_id: "/s/b2" };
  const ready = multi([h.session("/s/1", "connecting"), nextB], [h.login("/s/b2", { error_code: "auth_rejected" })], true);
  h.setLatest(ready);
  h.ctrl.applySnapshot(multi([h.session("/s/1", "connecting")], [], true));
  await h.tick();
  assert.equal(connects(h.calls), 1, "kết quả B không bị A ghi đè");
  assert.equal(h.calls.find((c) => c.cmd === "connect_profile").args.configPath, "/c/b");
  assert.equal(h.byId.get("dialog-otp").open, true);
  h.ctrl.applySnapshot(multi([h.session("/s/1", "connected"), nextB], ready.auth_prompts, true));
  await h.tick();
  assert.equal(h.byId.get("dialog-otp").open, false);
  assert.equal(h.ctrl.state.subview, "auth");
  assert.equal(h.ctrl.state.activeAuthSessionId, "/s/b2");
  assert.equal(hidden(h.byId.get("auth-error-callout")), false);
});

for (const freshness of ["verified", "unverified"]) {
  test(`T-009: round cũ ${freshness} không kết thúc watch hoặc bind lùi`, async () => {
    const h = authWatchHarness();
    await submitWatched(h, "otp", { round: 3 });
    h.ctrl.applySnapshot({ ...h.snap([h.session("/s/1", "waiting")], [h.otp("/s/1", { round: 1 })]), freshness });
    assert.equal(h.ctrl.state.otpState.binding.round, 3);
    assert.equal(h.byId.get("btn-otp-confirm").textContent, t("vi", "authChecking"));
    h.setLatest(h.snap([h.session("/s/2", "waiting")], [h.otp("/s/2", { error_code: "auth_rejected_otp" })], rejectedOtp));
    h.ctrl.applySnapshot(h.snap([], [], rejectedOtp));
    await h.tick();
    assert.equal(connects(h.calls), 1);
    assert.equal(h.ctrl.state.otpState.binding.sessionId, "/s/2");
  });
}

test("T-009: unverified round cao, connected và disappearance đều không kết thúc watch", async () => {
  for (const end of ["prompt", "connected", "gone"]) {
    const h = authWatchHarness();
    await submitWatched(h, "otp");
    h.ctrl.applySnapshot({ ...h.snap(end === "gone" ? [] : [h.session("/s/1", end === "connected" ? "connected" : "waiting")], end === "prompt" ? [h.otp("/s/1", { round: 4 })] : [], rejectedOtp), freshness: "unverified" });
    assert.equal(h.ctrl.state.otpState.binding.round, 3);
    assert.equal(h.byId.get("btn-otp-confirm").textContent, t("vi", "authChecking"));
    assert.equal(connects(h.calls), 0);
  }
});

for (const step of ["otp", "login"]) {
  test(`T-009: ${step} giữ watch qua connect và snapshot chưa có prompt`, async () => {
    const h = authWatchHarness();
    await submitWatched(h, step);
    const bad = step === "otp" ? rejectedOtp : { last_error_code: "auth_rejected", can_auto_fill: false };
    // Một snapshot ngay sau connect còn chưa thấy phiên mới.
    h.setLatest(h.snap([], [], bad));
    h.ctrl.applySnapshot(h.snap([], [], bad));
    await h.tick();
    assert.equal(step === "otp" ? h.byId.get("dialog-otp").open : h.ctrl.state.subview === "auth", true);
    assert.equal(h.byId.get(step === "otp" ? "btn-otp-confirm" : "btn-auth-submit").textContent, t("vi", "authChecking"));
    h.ctrl.applySnapshot(h.snap([h.session("/s/2", "connecting")], [], bad));
    await h.tick();
    assert.equal(step === "otp" ? h.byId.get("dialog-otp").open : h.ctrl.state.subview === "auth", true);
    const prompt = step === "otp" ? h.otp("/s/2", { error_code: "auth_rejected_otp" }) : h.login("/s/2", { error_code: "auth_rejected" });
    h.ctrl.applySnapshot(h.snap([h.session("/s/2", "waiting")], [prompt], bad));
    assert.equal(h.byId.get(step === "otp" ? "btn-otp-confirm" : "btn-auth-submit").disabled, false);
    assert.equal(connects(h.calls), 1);
  });
}

for (const guard of ["readonly", "unverified", "cancel"]) {
  test(`T-009: kiểm lại ${guard} sau microtask trước connect_profile`, async () => {
    const h = authWatchHarness();
    await submitWatched(h, "otp");
    h.ctrl.applySnapshot(h.snap([], [], rejectedOtp));
    if (guard === "cancel") h.byId.get("btn-otp-cancel").dispatchEvent({ type: "click" });
    else h.ctrl.applySnapshot({ ...h.snap([], [], rejectedOtp), readonly: guard === "readonly", freshness: guard === "unverified" ? "unverified" : "verified" });
    await h.tick();
    assert.equal(connects(h.calls), 0);
  });
}

test("T-009: hủy trong get_snapshot hoặc submit IPC không tự mở prompt tới trễ", async () => {
  for (const during of ["submit", "snapshot"]) {
    const h = authWatchHarness();
    const gate = deferred();
    if (during === "submit") {
      setIpcAdapter({ async invoke(cmd, args) {
        h.calls.push({ cmd, args });
        if (cmd === "submit_auth") await gate.promise;
        return null;
      } });
    }
    const submitted = submitWatched(h, "otp");
    if (during === "submit") await Promise.resolve();
    else {
      await submitted;
      setIpcAdapter({ async invoke(cmd, args) {
        h.calls.push({ cmd, args });
        if (cmd === "get_snapshot") return gate.promise;
        return null;
      } });
      h.ctrl.applySnapshot(h.snap([], [], rejectedOtp));
      await h.tick();
      assert.ok(h.calls.some((c) => c.cmd === "get_snapshot"));
    }
    dismissWatch(h, "otp", "close");
    const late = h.snap([h.session("/s/2", "waiting")], [h.otp("/s/2")], rejectedOtp);
    gate.resolve(late);
    await submitted;
    await h.tick();
    h.ctrl.applySnapshot(late);
    assert.equal(h.byId.get("dialog-otp").open, false);
  }
});

test("T-009: chỉ round cao hơn trong cùng session được nhận, session lạ phải đợi", async () => {
  const h = authWatchHarness();
  await submitWatched(h, "otp", { round: 3 });
  h.ctrl.applySnapshot(h.snap([h.session("/s/1", "connecting"), h.session("/s/foreign", "waiting")], [h.otp("/s/foreign", { round: 5 })]));
  assert.equal(h.ctrl.state.otpState.binding.sessionId, "/s/1");
  assert.equal(h.byId.get("btn-otp-confirm").disabled, true);
  h.ctrl.applySnapshot(h.snap([h.session("/s/1", "waiting")], [h.otp("/s/1", { round: 4 })]));
  assert.equal(h.ctrl.state.otpState.binding.round, 4);
  assert.equal(h.byId.get("btn-otp-confirm").disabled, false);
  assert.equal(connects(h.calls), 0);
});

test("T-009: restart giữ đúng phiên mới tới connected, failure hoặc disappearance", async () => {
  for (const end of ["connected", "failed", "gone"]) {
    const h = authWatchHarness();
    await submitWatched(h, "otp");
    h.setLatest(h.snap([h.session("/s/2", "connecting")], [], rejectedOtp));
    h.ctrl.applySnapshot(h.snap([], [], rejectedOtp));
    await h.tick();
    assert.equal(h.byId.get("dialog-otp").open, true);
    h.ctrl.applySnapshot(h.snap(end === "gone" ? [] : [h.session("/s/2", end)], [], { last_error_code: end === "connected" ? null : "connect_failed" }));
    await h.tick();
    assert.equal(h.byId.get("dialog-otp").open, false);
    assert.equal(connects(h.calls), 1);
  }
});

test("T-009: lỗi đọc snapshot sau connect không xóa watch", async () => {
  const h = authWatchHarness();
  await submitWatched(h, "otp");
  setIpcAdapter({ async invoke(cmd, args) {
    h.calls.push({ cmd, args });
    if (cmd === "get_snapshot") throw { code: "Unavailable", details: [] };
    return null;
  } });
  h.ctrl.applySnapshot(h.snap([], [], rejectedOtp));
  await h.tick();
  assert.equal(h.byId.get("dialog-otp").open, true);
  assert.equal(h.byId.get("btn-otp-confirm").textContent, t("vi", "authChecking"));
  h.ctrl.applySnapshot(h.snap([h.session("/s/2", "waiting")], [h.otp("/s/2", { error_code: "auth_rejected_otp" })], rejectedOtp));
  assert.equal(h.ctrl.state.otpState.binding.sessionId, "/s/2");
  assert.equal(connects(h.calls), 1);
});

test("T-009: restart chỉ nhận prompt của session thuộc attempt mới", async () => {
  const h = authWatchHarness();
  await submitWatched(h, "otp");
  h.ctrl.applySnapshot(h.snap([], [], rejectedOtp));
  await h.tick();
  const pending = h.snap([h.session("/s/foreign", "waiting")], [h.otp("/s/foreign")], rejectedOtp);
  pending.attempts = [{ attempt_id: 900, config_path: "/c/1", session_id: null, phase: "connecting" }];
  h.ctrl.applySnapshot(pending);
  assert.equal(h.ctrl.state.otpState.binding.sessionId, "/s/1");
  assert.equal(h.byId.get("btn-otp-confirm").disabled, true);
  const ready = h.snap([h.session("/s/2", "waiting"), ...pending.sessions], [h.otp("/s/foreign"), h.otp("/s/2")], rejectedOtp);
  ready.attempts = [{ ...pending.attempts[0], session_id: "/s/2" }];
  h.ctrl.applySnapshot(ready);
  assert.equal(h.ctrl.state.otpState.binding.sessionId, "/s/2");
  assert.equal(h.byId.get("btn-otp-confirm").disabled, false);
});

test("T-009: round cũ sau prompt mới không đóng popup hoặc xóa mã đang nhập", async () => {
  const h = authWatchHarness();
  await submitWatched(h, "otp", { round: 3 });
  h.ctrl.applySnapshot(h.snap([h.session("/s/1", "waiting")], [h.otp("/s/1", { round: 4 })]));
  h.ctrl.state.otpState.handlePaste("001234", 0);
  h.ctrl.applySnapshot(h.snap([h.session("/s/1", "waiting")], [h.otp("/s/1", { round: 1 })]));
  assert.equal(h.byId.get("dialog-otp").open, true);
  assert.equal(h.ctrl.state.otpState.binding.round, 4);
  assert.equal(h.ctrl.state.otpState.getValue(), "001234");
});

test("T-009: không tạo được phiên mới thì popup đóng, không chờ mãi", async () => {
  const h = authWatchHarness();
  h.ctrl.applySnapshot(h.snap([h.session("/s/1", "waiting")], [h.otp("/s/1")]));
  h.ctrl.state.otpState.handlePaste("111111", 0);
  await h.ctrl.handleOtpSubmit({ preventDefault() {} });
  h.setLatest(h.snap([], [], { last_error_code: "connect_failed" }));
  h.ctrl.applySnapshot(h.snap([], [], { last_error_code: "auth_rejected_otp" }));
  await h.tick();
  await h.tick();
  assert.equal(connects(h.calls), 1);
  assert.equal(h.byId.get("dialog-otp").open, false);
  assert.equal(h.ctrl.state.authWatches.size, 0);
});

test("T-009: kết nối lại từ Trang cần VPN mở được form sau lần hủy trước", async () => {
  const h = authWatchHarness();
  h.ctrl.applySnapshot(h.snap([], []));
  h.ctrl.state.dismissedAuthProfiles.add("/c/1");
  h.ctrl.state.detailProfilePath = "/c/1";
  await h.ctrl.reconnectSites();
  h.ctrl.applySnapshot(h.snap([h.session("/s/9", "waiting")], [h.otp("/s/9")]));
  assert.equal(h.byId.get("dialog-otp").open, true);
});
