// Main Window Controller — Design C (Hero / List / Auth / Manage / Detail / Import / Settings / Help / AppPanel / Modals)
// Non-destructive targeted DOM patching (U-06, K-18), IME-safe <dialog> (U-07), secret hygiene (K-31, U-12).

import {
  SOURCE_REPO_URL,
  normalizeLang,
  t,
  formatNotice,
  formatApiError,
  formatRate,
  formatBytes,
  formatUptime,
} from "./i18n.js";
import {
  ipc,
  listenEvent,
  persistWindowPrefs,
  resolveEffectiveTheme,
} from "./ipc.js";
import {
  HeroChartController,
  SparklineThrottler,
  buildSparklinePathD,
  prefersReducedMotion,
} from "./chart.js";
import {
  matchesSearchQuery,
  setText,
  setVisible,
  patchKeyedList,
  createDialogController,
  OtpInputState,
  ImportDraftModel,
} from "./dom.js";

// SVG snippets using currentColor so icons adapt identically in Dark and Light themes
const ICON_STAR_OUTLINE =
  '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m12 2 3.1 6.4 7 1-5.1 5 1.2 7-6.2-3.3-6.2 3.3 1.2-7-5.1-5 7-1Z"/></svg>';
const ICON_STAR_FILLED =
  '<svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m12 2 3.1 6.4 7 1-5.1 5 1.2 7-6.2-3.3-6.2 3.3 1.2-7-5.1-5 7-1Z"/></svg>';
const ICON_CHEVRON_RIGHT =
  '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m9 6 6 6-6 6"/></svg>';

/**
 * Pure helper matching ovpn3-core/src/model.rs ViewState::layout_count() predicate (F09).
 */
export function isLayoutActiveSession(session) {
  if (!session) return false;
  const phase = session.phase;
  if (
    phase === "paused" ||
    phase === "ended" ||
    phase === "done" ||
    phase === "failed" ||
    phase === "auth_failed" ||
    phase === "ready"
  ) {
    return false;
  }
  if (phase === "connected" || phase === "reconnecting") {
    return true;
  }
  if (phase === "connecting" || phase === "waiting") {
    return !session.is_external;
  }
  return false;
}

/** Sau chừng này mà vẫn "đang kết nối" thì gợi ý cách xử lý thay vì để người dùng chờ mãi. */
export const SLOW_CONNECT_MS = 15_000;

/** Số VPN đã lên thật; phiên đang kết nối hoặc chờ xác thực không được tính là hoạt động. */
export function countUpSessions(snapshot) {
  return (snapshot?.sessions || []).filter((s) => s.phase === "connected" || s.phase === "reconnecting").length;
}

/** Khóa i18n cho phiên chưa lên khi chưa có VPN nào hoạt động, null nếu không có. */
export function pendingStatusKey(snapshot) {
  const pending = snapshot?.sessions || [];
  if (pending.some((s) => s.phase === "waiting")) return "statusWaiting";
  if (pending.some((s) => s.phase === "connecting")) return "statusConnecting";
  return null;
}

/** Khóa i18n cho trạng thái thật của một phiên; phiên chưa lên không bao giờ được ghi là "Đã kết nối". */
export function sessionStatusKey(session) {
  return {
    connected: "statusConnected",
    reconnecting: "statusReconnecting",
    connecting: "statusConnecting",
    resuming: "statusConnecting",
    waiting: "statusWaiting",
    disconnecting: "statusDisconnecting",
    paused: "statusPaused",
    failed: "statusFailed",
    auth_failed: "statusFailed",
    done: "statusDisconnected",
    ended: "statusDisconnected",
  }[session?.phase] || "statusUnknown";
}

/** Path thắng trước; tên chỉ dùng khi còn đúng một profile khớp. */
export function resolveSessionProfile(session, profiles = []) {
  if (!session) return null;
  const exact = profiles.find((p) => p.path === session.config_path);
  if (exact) return exact;
  const matches = profiles.filter((p) => session.config_name && p.name === session.config_name);
  return matches.length === 1 ? matches[0] : null;
}

/** Các màn được phép tự chuyển sang form xác thực; màn có dữ liệu đang nhập dở thì không. */
const AUTH_REJECTED_CODES = ["auth_rejected", "auth_rejected_otp", "auth_rejected_otp_twice"];
const AUTH_AUTO_OPEN_SUBVIEWS = [null, "manage", "detail"];

/**
 * Unified Hero session selector (F09): picks first session matching layout_count predicate,
 * falling back to sessions[0] only if none match.
 */
export function selectHeroSession(snapshot) {
  const sessions = Array.isArray(snapshot?.sessions) ? snapshot.sessions : [];
  return sessions.find(isLayoutActiveSession) || sessions[0] || null;
}

/**
 * Finds a sessionless Unknown connection attempt blocking a profile (M4-03).
 */
export function findUnknownAttempt(snapshot, configPath) {
  if (!configPath || !Array.isArray(snapshot?.attempts)) return null;
  return (
    snapshot.attempts.find(
      (a) => a && a.config_path === configPath && !a.session_id && a.phase === "unknown"
    ) || null
  );
}

/**
 * Pure helper to determine active layout and disambiguate duplicate profile names.
 */
export function resolvePrimaryLayout(snapshot) {
  if (!snapshot) return "list";
  const hero = selectHeroSession(snapshot);
  if (
    snapshot.recommended_layout === "hero" &&
    !snapshot.list_browse_mode &&
    Boolean(hero)
  ) {
    return "hero";
  }
  return "list";
}

export function isAuthRejectedError(errorCode) {
  return errorCode === "auth_rejected" || errorCode === "AuthRejected";
}

export function formatProfileLastError(profile, lang) {
  if (
    profile?.last_error_code === "auth_rejected_otp" ||
    profile?.last_error_code === "auth_rejected_otp_twice"
  ) {
    return t(lang, "profileErrorAuthRejectedOtp");
  }
  if (profile?.last_error_code === "auth_rejected") {
    return t(lang, "profileErrorAuthRejected");
  }
  if (profile?.last_error_code === "connection_dropped") return t(lang, "profileConnectionDropped");
  if (["compression_blocked", "compression_locked"].includes(profile?.last_error_code)) {
    return t(lang, "profileErrorCompressionBlocked");
  }
  if (profile?.last_error_code === "connect_failed") {
    return t(lang, "profileErrorConnectFailed");
  }
  return "";
}

/**
 * Slot-aware OTP submit payload builder (M4-01 / F01).
 * Sends ONLY the exact pending challenge slot name when prompt.slots is populated;
 * falls back to legacy 3-key object ONLY for fixtures with empty slots.
 */
export function buildOtpSubmitFields(prompt, code) {
  const slots = Array.isArray(prompt?.slots) ? prompt.slots : [];
  if (slots.length > 0) {
    const challengeSlot =
      slots.find((s) =>
        ["ChallengeStatic", "ChallengeDynamic", "AuthPending"].includes(s.purpose)
      ) || slots[0];
    if (challengeSlot?.name) {
      return { [challengeSlot.name]: code };
    }
  }
  return {
    dynamic_challenge: code,
    static_challenge: code,
    response: code,
  };
}

/**
 * Slot-aware Login submit payload builder (M4-01 / F01).
 * Sends ONLY pending VpnCredentials slot names when prompt.slots is populated.
 */
export function buildLoginSubmitFields(prompt, { username = "", password = "" } = {}) {
  const slots = Array.isArray(prompt?.slots) ? prompt.slots : [];
  const vpnSlots = slots.filter((s) => s.purpose === "VpnCredentials");
  if (vpnSlots.length > 0) {
    const fields = {};
    for (const slot of vpnSlots) {
      fields[slot.name] = slot.secret || !slot.echo ? password : username;
    }
    return fields;
  }
  return { username, password };
}

/**
 * Initialize per-session login draft preserving existing profile.remember from config.json (P1-3).
 */
export function initLoginDraft(prompt, profile) {
  return {
    username: prompt?.username || profile?.username || "",
    remember: Boolean(profile?.remember),
    lastErrorKey: null,
  };
}

/**
 * Distinguish legacy fixture keyring-locked modal prompts from live keyring_locked_read prompts (F04).
 */
export function isLegacyKeyringModalPrompt(prompt) {
  if (!prompt || prompt.keyring_locked_read) return false;
  return prompt.step === "keyring_locked" || Boolean(prompt.keyring_locked_profile);
}

/**
 * Resolve K-13 Keyring Locked modal target from snapshot.pending_keyring_save (live)
 * or legacy fixture keyring_locked_profile (when !keyring_locked_read).
 */
export function resolveKeyringSaveModalTarget(snapshot) {
  if (!snapshot) return null;
  if (snapshot.pending_keyring_save) {
    const profileName = resolveKeyringProfileName(snapshot, snapshot.pending_keyring_save);
    const prof = (snapshot.profiles || []).find(
      (p) => p.name === profileName || p.path === snapshot.pending_keyring_save
    );
    return {
      key: `pending_save:${profileName}`,
      profileName,
      username: prof?.username || "",
      source: "pending_save",
    };
  }
  const legacy = (snapshot.auth_prompts || []).find(isLegacyKeyringModalPrompt);
  if (legacy && legacy.keyring_locked_profile) {
    return {
      key: `keyring:${legacy.session_id}:${legacy.round}`,
      profileName: resolveKeyringProfileName(snapshot, legacy.keyring_locked_profile),
      username: legacy.username || "",
      source: "legacy_prompt",
    };
  }
  return null;
}

/**
 * Open Web Auth URL using opaque web_auth_handle when available (F08),
 * falling back to openExternalHttps only for legacy fixtures without handle.
 */
export function openPromptWebAuth(prompt) {
  if (prompt?.web_auth_handle) {
    return ipc.openWebAuth(prompt.web_auth_handle);
  }
  const url = buildValidatedWebUrl(prompt);
  if (url) {
    return ipc.openExternalHttps(url);
  }
  return Promise.resolve();
}

export function resolveTypedAuthHeadingKey(slots) {
  const list = Array.isArray(slots) ? slots : [];
  const purposes = list.map((s) => String(s?.purpose || "").toLowerCase());
  if (purposes.some((p) => p.includes("privatekey") || p.includes("private_key"))) {
    return "typedPrivateKeyHeading";
  }
  if (purposes.some((p) => p.includes("proxy"))) {
    return "typedProxyHeading";
  }
  if (purposes.some((p) => p.includes("pkcs11"))) {
    return "typedPkcs11Heading";
  }
  return "typedAuthHeading";
}

export function buildDuplicateNameMap(profiles) {
  const counts = new Map();
  for (const p of profiles || []) {
    counts.set(p.name, (counts.get(p.name) || 0) + 1);
  }
  return counts;
}

export function sortProfilesForDisplay(profiles) {
  return [...(profiles || [])].sort((a, b) => {
    if (Boolean(a.favorite) !== Boolean(b.favorite)) {
      return a.favorite ? -1 : 1;
    }
    const cmp = a.name.localeCompare(b.name, undefined, { sensitivity: "base" });
    if (cmp !== 0) return cmp;
    return String(a.path || "").localeCompare(String(b.path || ""));
  });
}

export function resolveKeyringProfileName(snapshot, rawProfileRef) {
  if (!rawProfileRef) return "";
  const match = (snapshot?.profiles || []).find(
    (p) => p.path === rawProfileRef || p.id === rawProfileRef || p.name === rawProfileRef
  );
  return match ? match.name : rawProfileRef;
}

export function buildValidatedWebUrl(prompt) {
  if (!prompt?.web_host) return "";
  const host = String(prompt.web_host).trim();
  if (!host) return "";
  const port = prompt.web_port;
  const portSuffix = port && port !== 443 ? `:${port}` : "";
  return `https://${host}${portSuffix}`;
}

/**
 * Main UI State Controller — separated so unit tests can exercise transitions
 * (telemetry_tick non-destructive patching, modal preservation, filter switch, import draft reset).
 */
export function createAppController(rootDoc = document) {
  const $ = (id) => rootDoc.getElementById(id);

  const state = {
    snapshot: null,
    telemetryBySession: new Map(), // sessionId -> SessionTelemetryDto
    subview: null, // null (primary hero|list) | "auth" | "manage" | "detail" | "import" | "settings" | "help"
    prevSubview: null,
    sites: null,
    sitesOpening: false,
    reconnectingSites: false,
    lastPrimaryLayout: null,
    detailProfilePath: null,
    activeAuthSessionId: null,
    dismissedPromptKeys: new Set(),
    dismissedAuthProfiles: new Set(),
    dismissedNotices: new Set(),
    transientError: null,
    listSearchQuery: "",
    manageSearchQuery: "",
    isComposing: false,
    pendingDisconnects: new Set(),
    connectingSince: new Map(),
    slowConnectKey: "",
    pendingConnects: new Set(),
    inFlightAuthKey: null,
    // Non-secret per-session login drafts (NEVER stores passwords or OTPs — U-12)
    loginDrafts: new Map(), // sessionId -> { username, remember }
    otpState: new OtpInputState(),
    importDraft: new ImportDraftModel(),
    pendingDeletePath: null,
    pendingForgetProfileName: null,
    activeKeyringTarget: null,
    activeOtpPrompt: null,
    otpChangePasswordBusy: false,
    // Mỗi profile giữ riêng lượt đang kiểm tra, chờ bấm thử lại hoặc chờ phiên mới.
    authWatches: new Map(),
    promptRounds: new Map(),
    otpEditWaitMs: 10_000,
    unlisteners: [],
    uptimeTimer: null,
    autostartPending: false,
  };

  const heroChart = $("hero-chart-canvas") ? new HeroChartController($("hero-chart-canvas")) : null;
  const sparklineThrottler = new SparklineThrottler(250);

  // Reduced-motion flag on <html>
  if (rootDoc.documentElement && prefersReducedMotion()) {
    rootDoc.documentElement.dataset.reducedMotion = "true";
  }

  // Track IME composition state globally (U-07)
  rootDoc.addEventListener("compositionstart", () => {
    state.isComposing = true;
  });
  rootDoc.addEventListener("compositionend", () => {
    state.isComposing = false;
  });

  // ── Secret Hygiene (K-31, U-12) ────────────────────────────────────────
  function clearSecretInputs() {
    const editPassword = $("edit-password");
    if (editPassword) {
      editPassword.value = "";
      editPassword.type = "password";
    }
    if ($("btn-edit-eye")) {
      $("btn-edit-eye").setAttribute("aria-pressed", "false");
      $("btn-edit-eye").setAttribute("aria-label", t(getLang(), "aria.showPassword"));
    }
    setVisible($("edit-eye-open"), true);
    setVisible($("edit-eye-off"), false);
    updateEditSave();
    const pw = $("auth-password");
    if (pw) {
      pw.value = "";
      pw.type = "password";
    }
    const toggleBtn = $("btn-toggle-password");
    if (toggleBtn) {
      toggleBtn.setAttribute("aria-pressed", "false");
      toggleBtn.setAttribute("aria-label", t(getLang(), "aria.showPassword"));
    }
    setVisible($("icon-eye-open"), true);
    setVisible($("icon-eye-off"), false);

    state.otpState.clearSecrets();
    const boxes = $("otp-boxes")?.querySelectorAll(".otp-box") || [];
    for (const box of boxes) {
      box.value = "";
    }
    const flexInput = $("otp-flex-input");
    if (flexInput) {
      flexInput.value = "";
    }
    const typedInputs = $("auth-typed-fields")?.querySelectorAll("input") || [];
    for (const inp of typedInputs) {
      if (inp.type === "password" || inp.dataset?.secret === "1") {
        inp.value = "";
      }
    }
  }

  function applyReadonlyButton(el, disabled, lang = getLang()) {
    if (!el) return;
    const ro = Boolean(state.snapshot?.readonly);
    el.disabled = Boolean(disabled);
    if (ro) {
      el.title = t(lang, "readonlyTooltip");
    } else if (el.title) {
      el.title = "";
    }
  }

  function getLang() {
    return normalizeLang(state.snapshot?.settings?.language || "vi");
  }

  function applyThemeAndLang() {
    const settings = state.snapshot?.settings || {
      theme: "system",
      language: "vi",
      minimize_to_tray: true,
      favorites: [],
    };
    const systemTheme = state.snapshot?.system_theme || "dark";
    const effective = resolveEffectiveTheme(settings.theme, systemTheme);
    const lang = normalizeLang(settings.language);

    if (rootDoc.documentElement) {
      rootDoc.documentElement.dataset.theme = effective;
      rootDoc.documentElement.lang = lang;
    }
    rootDoc.title = t(lang, "appName");

    persistWindowPrefs({
      theme: settings.theme,
      language: lang,
      systemTheme,
    });

    applyStaticTranslations(lang);
    heroChart?.invalidateTheme();
  }

  // ── Dialog Controllers (IME-safe Esc + Focus restoration — U-07) ───────
  const dialogs = {
    appPanel: createDialogController($("dialog-app-panel"), {
      getIsComposing: () => state.isComposing,
    }),
    otp: createDialogController($("dialog-otp"), {
      getIsComposing: () => state.isComposing,
      onCancel: () => {
        dismissOtp();
        return false;
      },
      onClose: () => {
        const binding = otpClosedBindings.shift();
        // Sự kiện close cũ không được xóa binding vừa mở của VPN khác.
        if (binding && state.otpState.binding === binding && !dialogs.otp.isOpen()) resetOtpForm();
      },
    }),
    keyring: createDialogController($("dialog-keyring"), {
      getIsComposing: () => state.isComposing,
      onClose: () => {
        if (state.activeKeyringTarget) {
          state.dismissedPromptKeys.add(state.activeKeyringTarget.key);
        }
        state.activeKeyringTarget = null;
      },
    }),
    del: createDialogController($("dialog-delete"), {
      getIsComposing: () => state.isComposing,
      onClose: () => {
        state.pendingDeletePath = null;
      },
    }),
    forget: createDialogController($("dialog-forget"), {
      getIsComposing: () => state.isComposing,
      onClose: () => {
        state.pendingForgetProfileName = null;
      },
    }),
    quit: createDialogController($("dialog-quit"), {
      getIsComposing: () => state.isComposing,
    }),
  };

  // Close AppPanel when clicking backdrop outside it
  $("dialog-app-panel")?.addEventListener("click", (e) => {
    if (e.target === $("dialog-app-panel")) {
      dialogs.appPanel.close();
    }
  });

  // ── Static Translations ────────────────────────────────────────────────
  function applyStaticTranslations(lang) {
    setText($("foot-manage-label"), t(lang, "manageProfiles"));
    setText($("foot-logs-label"), t(lang, "logs"));
    setText($("legend-down-label"), t(lang, "downLabel"));
    setText($("legend-up-label"), t(lang, "upLabel"));
    setText($("hero-down-title"), `↓ ${t(lang, "downLabel")}`);
    setText($("hero-up-title"), `↑ ${t(lang, "upLabel")}`);
    setText($("hero-server-dt"), t(lang, "serverLabel"));
    setText($("hero-proto-dt"), t(lang, "protocolLabel"));
    setText($("btn-connect-more"), t(lang, "connectMoreVpn"));
    setText($("back-hero-label"), t(lang, "backToHero"));
    setText($("empty-title"), t(lang, "emptyTitle"));
    setText($("empty-desc"), t(lang, "emptyDesc"));
    setText($("dropzone-title"), t(lang, "dropzoneTitle"));
    setText($("dropzone-sub"), t(lang, "dropzoneSub"));
    setText($("btn-empty-pick-label"), t(lang, "pickOvpnFile"));
    setText($("list-search-empty"), t(lang, "searchEmpty"));

    // Search placeholders & ARIA labels (K-40)
    const listSearch = $("list-search-input");
    if (listSearch) {
      listSearch.placeholder = t(lang, "searchPlaceholder");
      listSearch.setAttribute("aria-label", t(lang, "aria.searchProfiles"));
    }
    const manageSearch = $("manage-search-input");
    if (manageSearch) {
      manageSearch.placeholder = t(lang, "searchManagePlaceholder", {
        count: state.snapshot?.profiles?.length || 0,
      });
      manageSearch.setAttribute("aria-label", t(lang, "aria.searchProfiles"));
    }

    $("btn-app-menu")?.setAttribute("aria-label", t(lang, "aria.appMenu"));
    $("list-search-clear")?.setAttribute("aria-label", t(lang, "aria.clearSearch"));
    $("manage-search-clear")?.setAttribute("aria-label", t(lang, "aria.clearSearch"));
    $("hero-chart-canvas")?.setAttribute("aria-label", t(lang, "aria.heroChart"));

    for (const backId of [
      "btn-auth-back",
      "btn-manage-back",
      "btn-detail-back",
      "btn-sites-back",
      "btn-edit-back",
      "btn-import-back",
      "btn-settings-back",
      "btn-help-back",
    ]) {
      $(backId)?.setAttribute("aria-label", t(lang, "aria.back"));
    }
    for (const closeId of [
      "btn-otp-close",
      "btn-keyring-close",
      "btn-delete-close",
      "btn-forget-close",
      "btn-quit-close",
    ]) {
      $(closeId)?.setAttribute("aria-label", t(lang, "aria.close"));
    }

    // Auth
    setText($("auth-username-label"), t(lang, "usernameLabel"));
    setText($("auth-password-label"), t(lang, "passwordLabel"));
    setText($("auth-remember-label"), t(lang, "rememberKeyring"));
    setText($("auth-keyring-locked-text"), t(lang, "keyringLockedReadWarn"));
    setText($("btn-auth-keyring-once"), t(lang, "keyringUseOnce"));
    setText($("btn-auth-use-saved"), t(lang, "useSavedPasswordBtn"));
    setText($("btn-auth-cancel"), t(lang, "cancel"));
    setText($("auth-typed-note"), t(lang, "typedAuthNote"));
    setText($("btn-auth-typed-cancel"), t(lang, "cancel"));
    setText($("btn-auth-typed-submit"), t(lang, "continueBtn"));
    setText($("auth-web-desc"), t(lang, "webAuthDesc"));
    setText($("btn-auth-web-cancel"), t(lang, "cancel"));
    setText($("btn-auth-web-open"), t(lang, "webAuthOpenBtn"));

    // Manage & Detail
    setText($("manage-heading"), t(lang, "manageProfiles"));
    setText($("btn-manage-add-label"), t(lang, "addShort"));
    setText($("btn-manage-refresh-label"), t(lang, "refreshShort"));
    setText($("manage-empty"), t(lang, "searchEmpty"));
    setText($("detail-heading"), t(lang, "profileDetailTitle"));
    setText($("detail-server-dt"), t(lang, "serverLabel"));
    setText($("detail-proto-dt"), t(lang, "protocolLabel"));
    setText($("detail-cred-dt"), t(lang, "credentialsLabel"));
    setText($("btn-detail-forget"), t(lang, "forgetAction"));
    setText($("btn-detail-delete-label"), t(lang, "deleteProfile"));

    // Import
    setText($("import-heading"), t(lang, "importHeading"));
    setText($("import-file-sub"), t(lang, "importFileSub"));
    setText($("import-name-label"), t(lang, "importNameLabel"));
    setText($("import-server-dt"), t(lang, "serverLabel"));
    setText($("import-proto-dt"), t(lang, "protocolLabel"));
    setText($("import-auth-dt"), t(lang, "authLabel"));
    setText($("import-favorite-label"), t(lang, "importFavoriteLabel"));
    setText($("btn-import-cancel"), t(lang, "cancel"));
    setText($("btn-import-submit"), t(lang, "addProfile"));

    // Settings (EXACTLY 4 OPTIONS — K-09)
    setText($("settings-heading"), t(lang, "settings"));
    setText($("settings-group-ui"), t(lang, "settingsGroupUi"));
    setText($("settings-group-bg"), t(lang, "settingsGroupBg"));
    setText($("setting-theme-label"), t(lang, "settingTheme"));
    setText($("opt-theme-system"), t(lang, "themeSystem"));
    setText($("opt-theme-dark"), t(lang, "themeDark"));
    setText($("opt-theme-light"), t(lang, "themeLight"));
    setText($("setting-lang-label"), t(lang, "settingLanguage"));
    setText($("setting-autostart-label"), t(lang, "settingAutostart"));
    setText($("setting-tray-label"), t(lang, "settingMinimizeToTray"));
    setText($("btn-settings-help-label"), t(lang, "helpAndAbout"));

    // Help & About
    setText($("help-heading"), t(lang, "helpAndAbout"));
    setText($("help-subtitle"), t(lang, "appSubtitle"));
    setText($("help-item1-title"), t(lang, "helpItem1Title"));
    setText($("help-item1-desc"), t(lang, "helpItem1Desc"));
    setText($("help-item2-title"), t(lang, "helpItem2Title"));
    setText($("help-item2-desc"), t(lang, "helpItem2Desc"));
    setText($("help-item3-title"), t(lang, "helpItem3Title"));
    setText($("help-item3-desc"), t(lang, "helpItem3Desc"));
    setText($("help-source-label"), t(lang, "sourceCode"));

    // AppPanel Menu
    setText($("menu-add-label"), t(lang, "addProfile"));
    setText($("menu-manage-label"), t(lang, "manageProfiles"));
    setText($("menu-refresh-label"), t(lang, "refreshList"));
    setText($("menu-logs-label"), t(lang, "logsFull"));
    setText($("menu-settings-label"), t(lang, "settings"));
    setText($("menu-help-label"), t(lang, "helpAndAbout"));
    setText($("menu-quit-label"), t(lang, "quitApp"));

    // Modals
    setText($("otp-title"), t(lang, "otpTitle"));
    setText($("otp-once-note"), t(lang, "otpOnceNote"));
    setText($("btn-otp-edit-password"), t(lang, "otpChangeSavedPassword"));
    setText($("btn-otp-cancel"), t(lang, "cancel"));
    setText($("btn-otp-confirm"), t(lang, "confirm"));
    const otpBoxes = $("otp-boxes")?.querySelectorAll(".otp-box") || [];
    otpBoxes.forEach((box, idx) =>
      box.setAttribute("aria-label", t(lang, "aria.otpDigit", { index: idx + 1 }))
    );
    $("otp-flex-input")?.setAttribute("aria-label", t(lang, "aria.otpFreeInput"));
    updateOtpModeUi();

    setText($("keyring-title"), t(lang, "keyringTitle"));
    setText($("keyring-warn-text"), t(lang, "keyringWarnText"));
    setText($("keyring-explain"), t(lang, "keyringExplain"));
    setText($("btn-keyring-retry"), t(lang, "keyringRetry"));
    setText($("btn-keyring-once"), t(lang, "keyringUseOnce"));

    setText($("delete-title"), t(lang, "deleteModalTitle"));
    setText($("delete-desc"), t(lang, "deleteModalDesc"));
    setText($("delete-file-note"), t(lang, "deleteModalFileNote"));
    setText($("btn-delete-cancel"), t(lang, "cancel"));
    setText($("btn-delete-confirm"), t(lang, "deleteProfile"));

    setText($("forget-title"), t(lang, "forgetModalTitle"));
    setText($("forget-desc"), t(lang, "forgetModalDesc"));
    setText($("forget-note"), t(lang, "forgetModalNote"));
    setText($("btn-forget-cancel"), t(lang, "cancel"));
    setText($("btn-forget-confirm"), t(lang, "forgetConfirmBtn"));

    setText($("quit-title"), t(lang, "quitModalTitle"));
    setText($("quit-desc"), t(lang, "quitModalDesc"));
    setText($("btn-quit-stay"), t(lang, "stayBtn"));
    setText($("btn-quit-confirm"), t(lang, "quitApp"));
  }

  // ── Banners (App Notices & Errors) ─────────────────────────────────────
  function showError(err) {
    state.transientError = err;
    renderBanners();
  }

  function renderBanners() {
    const container = $("banners");
    if (!container) return;
    const lang = getLang();
    const items = [];

    if (state.snapshot?.readonly) {
      items.push({
        key: "readonly",
        kind: "info",
        text: t(lang, "error.ReadOnly"),
        dismissible: false,
      });
    }

    if (state.snapshot?.freshness === "unverified") {
      items.push({
        key: "freshness:unverified",
        kind: "warn",
        text: t(lang, "freshnessUnverifiedBanner"),
        dismissible: false,
      });
    }

    for (const notice of state.snapshot?.compression_notices || []) {
      const key = `compression:${notice.profile_path}`;
      if (!state.dismissedNotices.has(key)) items.push({
        key, kind: "info", dismissible: true, notice: key,
        text: t(lang, "compressionAllowed", { name: notice.profile_name }),
      });
    }
    for (const notice of state.snapshot?.app_notices || []) {
      if (state.dismissedNotices.has(notice)) continue;
      const msg = formatNotice(notice, lang);
      if (msg) {
        items.push({ key: `notice:${notice}`, kind: "warn", text: msg, dismissible: true, notice });
      }
    }

    for (let i = 0; i < (state.snapshot?.errors || []).length; i++) {
      const err = state.snapshot.errors[i];
      items.push({
        key: `snaperr:${i}:${err.code}`,
        kind: "error",
        text: formatApiError(err, lang),
        dismissible: false,
      });
    }

    if (state.transientError) {
      items.push({
        key: `transient:${state.transientError.code || "err"}`,
        kind: "error",
        text: formatApiError(state.transientError, lang),
        dismissible: true,
        isTransient: true,
      });
    }

    patchKeyedList(
      container,
      items,
      (item) => item.key,
      (item) => {
        const div = rootDoc.createElement("div");
        div.className = `callout callout-${item.kind}`;
        div.setAttribute("role", item.kind === "error" ? "alert" : "status");
        const body = rootDoc.createElement("div");
        body.className = "callout-body";
        div.appendChild(body);
        if (item.dismissible) {
          const btn = rootDoc.createElement("button");
          btn.type = "button";
          btn.className = "btn callout-dismiss";
          btn.textContent = "×";
          btn.addEventListener("click", () => {
            if (item.isTransient) {
              state.transientError = null;
            } else if (item.notice) {
              state.dismissedNotices.add(item.notice);
            }
            renderBanners();
          });
          div.appendChild(btn);
        }
        return div;
      },
      (el, item) => {
        el.className = `callout callout-${item.kind}`;
        setText(el.querySelector(".callout-body"), item.text);
        const btn = el.querySelector(".callout-dismiss");
        if (btn) btn.setAttribute("aria-label", t(lang, "aria.dismissNotice"));
      }
    );
  }

  // ── Top Bar Status Pill ────────────────────────────────────────────────
  function renderTopBar() {
    const snap = state.snapshot;
    const lang = getLang();
    const pill = $("top-status-pill");
    const dot = $("top-status-dot");
    const label = $("top-status-text");
    if (!pill || !dot || !label) return;

    pill.classList.remove("is-on", "is-warn", "is-readonly");
    dot.classList.remove("dot-on", "dot-warn");

    if (snap?.readonly) {
      pill.classList.add("is-readonly");
      setText(label, t(lang, "readonlyBadge"));
      return;
    }

    const sessions = snap?.sessions || [];
    const activeCount = countUpSessions(snap);
    const pendingKey = pendingStatusKey(snap);

    if (activeCount > 0) {
      if (!sessions.some((s) => s.phase === "connected")) {
        pill.classList.add("is-warn");
        dot.classList.add("dot-warn");
      } else {
        pill.classList.add("is-on");
        dot.classList.add("dot-on");
      }
      setText(label, t(lang, "statusActiveShort", { count: activeCount }));
    } else if (pendingKey) {
      pill.classList.add("is-warn");
      dot.classList.add("dot-warn");
      setText(label, t(lang, pendingKey));
    } else {
      setText(label, t(lang, "statusDisconnected"));
    }
  }

  // ── Primary View Resolution & Non-Destructive Switching ────────────────
  function setActiveViewPanel(viewId, animateLayoutSwitch = false) {
    const allIds = [
      "view-hero",
      "view-list",
      "view-auth",
      "view-manage",
      "view-detail",
      "view-sites",
      "view-edit-credentials",
      "view-import",
      "view-settings",
      "view-help",
    ];
    for (const id of allIds) {
      const el = $(id);
      if (!el) continue;
      const show = id === viewId;
      const wasHidden = el.classList.contains("hidden");
      setVisible(el, show);
      if (show && animateLayoutSwitch && wasHidden && !prefersReducedMotion()) {
        el.classList.remove("layout-enter");
        void el.offsetWidth; // trigger CSS reflow once on actual layout switch
        el.classList.add("layout-enter");
      } else if (!show) {
        el.classList.remove("layout-enter");
      }
    }

    const isPrimary = viewId === "view-hero" || viewId === "view-list";
    setVisible($("main-footbar"), isPrimary);

    if (viewId === "view-hero") {
      heroChart?.resume();
    } else {
      heroChart?.pause();
    }
  }

  // ── HERO Rendering ─────────────────────────────────────────────────────
  function findProfileForSession(session) {
    return resolveSessionProfile(session, state.snapshot?.profiles || []);
  }

  function renderHero() {
    const snap = state.snapshot;
    const lang = getLang();
    const session = selectHeroSession(snap);
    if (!session) return;

    const profile = findProfileForSession(session);
    const displayName = session.config_name || profile?.name || "—";

    const head = $("hero-status-head");
    const statusLabel = $("hero-status-label");
    head?.classList.remove("is-on", "is-warn");

    if (session.phase === "connected") {
      head?.classList.add("is-on");
      setText(statusLabel, t(lang, "statusConnected"));
    } else if (session.phase === "reconnecting") {
      head?.classList.add("is-warn");
      setText(statusLabel, t(lang, "statusReconnecting"));
    } else if (session.phase === "connecting" || session.phase === "resuming") {
      head?.classList.add("is-warn");
      setText(statusLabel, t(lang, "statusConnecting"));
    } else if (session.phase === "waiting") {
      head?.classList.add("is-warn");
      setText(statusLabel, t(lang, "statusWaiting"));
    } else if (session.phase === "disconnecting") {
      head?.classList.add("is-warn");
      setText(statusLabel, t(lang, "statusDisconnecting"));
    } else if (session.phase === "paused") {
      head?.classList.add("is-warn");
      setText(statusLabel, t(lang, "statusPaused"));
    } else if (session.phase === "failed" || session.phase === "auth_failed") {
      head?.classList.add("is-warn");
      setText(statusLabel, t(lang, "statusFailed"));
    } else if (session.phase === "done" || session.phase === "ended") {
      setText(statusLabel, t(lang, "statusDisconnected"));
    } else {
      head?.classList.add("is-warn");
      setText(statusLabel, t(lang, "statusUnknown"));
    }

    setText($("hero-profile-name"), displayName);

    const unverifiedEl = $("hero-access-unverified");
    if (unverifiedEl) {
      setVisible(unverifiedEl, Boolean(session.access_unverified));
      if (session.access_unverified) {
        setText(unverifiedEl, t(lang, "accessUnverifiedBadge"));
      }
    }

    const devEl = $("hero-device");
    if (devEl) {
      setText(devEl, session.device_name || "—");
      devEl.classList.toggle("is-warn", session.phase !== "connected");
    }
    setText($("hero-uptime"), formatUptime(session.session_created));

    // 2-line reconnect notice (K-21)
    const isReconnecting = session.phase === "reconnecting";
    const slowHint = slowConnectHint(session, snap, lang);
    setVisible($("hero-reconnect-notice"), isReconnecting || Boolean(slowHint));
    if (slowHint) {
      setText($("hero-reconnect-line1"), t(lang, "slowConnectTitle"));
      setText($("hero-reconnect-line2"), slowHint);
    }
    if (isReconnecting) {
      setText($("hero-reconnect-line1"), t(lang, "reconnectLine1", { name: displayName }));
      setText($("hero-reconnect-line2"), t(lang, "reconnectLine2"));
    }

    // Metadata rows: Server & Protocol (K-21 — missing -> "—", NO compression row!)
    const server = session.connected_to || profile?.server || "—";
    const proto = profile?.protocol ? profile.protocol.toUpperCase() : "—";
    setText($("hero-server-dd"), server);
    setText($("hero-proto-dd"), proto);

    // Fenced Disconnect/Cancel button (K-34)
    const btn = $("btn-hero-disconnect");
    if (btn) {
      const attempt = (snap.attempts || []).find(
        (a) => a.session_id === session.session_id || a.config_path === session.config_path
      );
      const isDisconnecting =
        session.phase === "disconnecting" || state.pendingDisconnects.has(session.session_id);

      if (isDisconnecting) {
        setText(btn, t(lang, "disconnecting"));
        applyReadonlyButton(btn, true, lang);
      } else if (attempt && ["connecting", "waiting"].includes(session.phase)) {
        setText(btn, t(lang, "cancel"));
        applyReadonlyButton(btn, Boolean(snap.readonly), lang);
        btn.dataset.action = "cancel";
        btn.dataset.target = attempt.config_path;
      } else {
        setText(btn, t(lang, "disconnect"));
        applyReadonlyButton(
          btn,
          Boolean(snap.readonly || !session.can_stop || session.access_unverified),
          lang
        );
        btn.dataset.action = "disconnect";
        btn.dataset.target = session.session_id;
      }
    }

    applyReadonlyButton($("btn-connect-more"), Boolean(snap.readonly), lang);

    patchHeroTelemetry(session);
  }

  function patchHeroTelemetry(session) {
    if (!session) return;
    const lang = getLang();
    const telem = state.telemetryBySession.get(session.session_id);
    const downBps = telem?.down_bps ?? session.down_bps;
    const upBps = telem?.up_bps ?? session.up_bps;
    const rxBytes = telem?.rx_bytes ?? session.rx_bytes;
    const txBytes = telem?.tx_bytes ?? session.tx_bytes;

    setText($("hero-down-rate"), formatRate(downBps, lang));
    setText($("hero-up-rate"), formatRate(upBps, lang));
    setText($("hero-rx-total"), t(lang, "totalPrefix", { value: formatBytes(rxBytes, lang) }));
    setText($("hero-tx-total"), t(lang, "totalPrefix", { value: formatBytes(txBytes, lang) }));
    setText($("hero-uptime"), formatUptime(session.session_created));

    const points = telem?.points || [];
    if (heroChart) {
      heroChart.setPoints(points);
      const { peakBps } = heroChart.drawNow();
      setText(
        $("hero-chart-scale"),
        peakBps > 0 ? t(lang, "chartScalePeak", { value: formatRate(peakBps, lang) }) : "—"
      );
    }
  }

  // ── LIST Rendering (0 or >=2 sessions, or browse mode) ─────────────────
  function renderList() {
    const snap = state.snapshot;
    const lang = getLang();
    const sessions = snap?.sessions || [];
    const profiles = snap?.profiles || [];

    // Back-to-Hero pill when layout_count === 1 && list_browse_mode
    setVisible($("back-hero-bar"), snap.layout_count === 1 && Boolean(snap.list_browse_mode));

    // Status heading (P2-5: phải luôn khớp với nhãn góc trên, không dùng || sessions.length)
    const head = $("list-status-head");
    const statusLabel = $("list-status-label");
    head?.classList.remove("is-on", "is-warn");
    const upCount = countUpSessions(snap);
    const pendingKey = pendingStatusKey(snap);
    if (upCount > 0) {
      const anyConnected = sessions.some((s) => s.phase === "connected");
      head?.classList.add(anyConnected ? "is-on" : "is-warn");
      setText(statusLabel, t(lang, "statusActiveCount", { count: upCount }));
    } else if (pendingKey) {
      head?.classList.add("is-warn");
      setText(statusLabel, t(lang, pendingKey));
    } else {
      setText(statusLabel, t(lang, "statusDisconnected"));
    }

    // Active sessions cards (flush-left, NO decorative icon gap — K-08)
    const activeWrap = $("list-active-sessions");
    setVisible(activeWrap, sessions.length > 0);
    if (activeWrap && sessions.length > 0) {
      patchKeyedList(
        activeWrap,
        sessions,
        (s) => s.session_id,
        createSessionCardEl,
        (el, s) => updateSessionCardEl(el, s, snap, lang)
      );
    }

    // Empty onboarding vs Profile list (P2-8: lần đọc đầu tiên lỗi Unavailable không hiện trạng thái trống)
    const hasProfiles = profiles.length > 0;
    const initialLoadFailed =
      !hasProfiles &&
      snap.freshness === "unverified" &&
      (snap.errors || []).some((e) => e.code === "Unavailable");
    setVisible($("list-empty-state"), !hasProfiles && !initialLoadFailed);
    setVisible($("list-profiles-block"), hasProfiles);

    if (!hasProfiles) {
      applyReadonlyButton($("btn-empty-pick"), Boolean(snap.readonly), lang);
      return;
    }

    setText(
      $("list-section-title"),
      sessions.length > 0 ? t(lang, "connectMoreTitle") : t(lang, "vpnListTitle")
    );

    renderFilteredProfileRows();
  }

  function createSessionCardEl() {
    const card = rootDoc.createElement("div");
    card.className = "session-card";
    card.innerHTML = `
      <div class="session-card-top">
        <div class="session-card-info">
          <div class="session-card-name">
            <span class="dot" aria-hidden="true"></span>
            <span class="js-name"></span>
            <span class="unverified-badge hidden js-unverified"></span>
          </div>
          <div class="session-subline">
            <span class="session-dev js-dev"></span>
            <span class="session-sep" aria-hidden="true">·</span>
            <span class="num js-uptime"></span>
          </div>
        </div>
        <button type="button" class="btn btn-outline js-action"></button>
      </div>
      <div class="session-card-metrics">
        <div class="speed-pair num">
          <span class="speed-down js-down">↓ —</span>
          <span class="speed-up js-up">↑ —</span>
        </div>
        <div class="sparkline-wrap">
          <svg class="sparkline-svg" viewBox="0 0 116 28" preserveAspectRatio="none" role="img">
            <path class="js-spark-up" fill="none" stroke="var(--chart-up)" stroke-width="1.4" stroke-dasharray="4 3" stroke-linecap="round" stroke-linejoin="round" d=""></path>
            <path class="js-spark-down" fill="none" stroke="var(--chart-down)" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d=""></path>
          </svg>
        </div>
      </div>
      <div class="session-hint hidden js-slow" role="status"></div>
    `;
    const btn = card.querySelector(".js-action");
    btn.addEventListener("click", () => {
      const action = btn.dataset.action;
      const target = btn.dataset.target;
      if (action === "disconnect") {
        handleDisconnect(target);
      } else if (action === "cancel") {
        handleCancelAttempt(target);
      } else if (action === "auth") {
        openAuthForSession(target);
      }
    });
    return card;
  }

  function updateSessionCardEl(el, session, snap, lang) {
    const profile = findProfileForSession(session);
    const name = session.config_name || profile?.name || "—";
    setText(el.querySelector(".js-name"), name);

    const dot = el.querySelector(".dot");
    dot.classList.remove("dot-on", "dot-warn", "dot-danger");
    if (session.phase === "connected") dot.classList.add("dot-on");
    else if (["reconnecting", "connecting", "waiting", "disconnecting"].includes(session.phase)) {
      dot.classList.add("dot-warn");
    }

    const unvEl = el.querySelector(".js-unverified");
    setVisible(unvEl, Boolean(session.access_unverified));
    if (session.access_unverified) setText(unvEl, t(lang, "accessUnverifiedBadge"));

    const devEl = el.querySelector(".js-dev");
    const isConnected = session.phase === "connected";
    devEl.classList.toggle("is-warn", !isConnected);
    if (session.device_name && isConnected) {
      setText(devEl, session.device_name);
    } else if (session.phase === "reconnecting") {
      setText(devEl, t(lang, "statusReconnecting"));
    } else if (session.phase === "connecting" || session.phase === "resuming") {
      setText(devEl, t(lang, "statusConnecting"));
    } else if (session.phase === "waiting") {
      setText(devEl, t(lang, "statusWaiting"));
    } else if (session.phase === "disconnecting") {
      setText(devEl, t(lang, "statusDisconnecting"));
    } else if (session.phase === "paused") {
      setText(devEl, t(lang, "statusPaused"));
    } else if (session.phase === "failed" || session.phase === "auth_failed") {
      setText(devEl, t(lang, "statusFailed"));
    } else if (session.phase === "done" || session.phase === "ended") {
      setText(devEl, t(lang, "statusDisconnected"));
    } else {
      setText(devEl, session.device_name || t(lang, "statusUnknown"));
    }

    setText(el.querySelector(".js-uptime"), formatUptime(session.session_created));

    // Phiên chưa lên thì chưa có lưu lượng; hiện "↓ — ↑ —" chỉ gây nhiễu.
    setVisible(el.querySelector(".session-card-metrics"), !["connecting", "waiting"].includes(session.phase));
    const slowHint = slowConnectHint(session, snap, lang);
    setVisible(el.querySelector(".js-slow"), Boolean(slowHint));
    if (slowHint) setText(el.querySelector(".js-slow"), `${t(lang, "slowConnectTitle")}. ${slowHint}`);

    const svgEl = el.querySelector(".sparkline-svg");
    svgEl?.setAttribute("aria-label", t(lang, "aria.sparkline"));

    // Action button (fenced disconnect / cancel / reopen pending auth)
    const btn = el.querySelector(".js-action");
    const attempt = (snap.attempts || []).find(
      (a) => a.session_id === session.session_id || a.config_path === session.config_path
    );
    const pendingPrompt = (snap.auth_prompts || []).find(
      (p) => p.session_id === session.session_id
    );
    const isDisconnecting =
      session.phase === "disconnecting" || state.pendingDisconnects.has(session.session_id);

    if (isDisconnecting) {
      setText(btn, t(lang, "disconnecting"));
      applyReadonlyButton(btn, true, lang);
      btn.dataset.action = "";
    } else if (pendingPrompt && session.phase === "waiting") {
      setText(btn, t(lang, "authenticate"));
      applyReadonlyButton(btn, Boolean(snap.readonly), lang);
      btn.dataset.action = "auth";
      btn.dataset.target = session.session_id;
    } else if (attempt && ["connecting", "waiting"].includes(session.phase)) {
      setText(btn, t(lang, "cancel"));
      applyReadonlyButton(btn, Boolean(snap.readonly), lang);
      btn.dataset.action = "cancel";
      btn.dataset.target = attempt.config_path;
    } else {
      setText(btn, t(lang, "disconnect"));
      applyReadonlyButton(
        btn,
        Boolean(snap.readonly || !session.can_stop || session.access_unverified),
        lang
      );
      btn.dataset.action = "disconnect";
      btn.dataset.target = session.session_id;
    }

    patchSessionCardTelemetry(el, session, true);
  }

  function patchSessionCardTelemetry(el, session, forceSparkline = false) {
    const lang = getLang();
    const telem = state.telemetryBySession.get(session.session_id);
    const downBps = telem?.down_bps ?? session.down_bps;
    const upBps = telem?.up_bps ?? session.up_bps;

    setText(el.querySelector(".js-down"), `↓ ${formatRate(downBps, lang)}`);
    setText(el.querySelector(".js-up"), `↑ ${formatRate(upBps, lang)}`);
    setText(el.querySelector(".js-uptime"), formatUptime(session.session_created));

    // Inline SVG sparkline throttled to 2-5 FPS (K-20)
    if (sparklineThrottler.shouldUpdate(session.session_id, Date.now(), forceSparkline)) {
      const points = telem?.points || [];
      const downPath = el.querySelector(".js-spark-down");
      const upPath = el.querySelector(".js-spark-up");
      if (downPath) downPath.setAttribute("d", buildSparklinePathD(points, "down_bps", 116, 28));
      if (upPath) upPath.setAttribute("d", buildSparklinePathD(points, "up_bps", 116, 28));
    }
  }

  function renderFilteredProfileRows() {
    const snap = state.snapshot;
    const lang = getLang();
    if (!snap) return;

    const query = state.listSearchQuery;
    setVisible($("list-search-clear"), query.length > 0);

    const activePaths = new Set(
      (snap.sessions || []).map((s) => resolveSessionProfile(s, snap.profiles)?.path).filter(Boolean)
    );
    const dupMap = buildDuplicateNameMap(snap.profiles);

    // Show available profiles (non-active first, or when searching match all available)
    const available = sortProfilesForDisplay(snap.profiles).filter(
      (p) => !activePaths.has(p.path)
    );
    const filtered = available.filter((p) => {
      if (!query) return true;
      const haystack = `${p.name} ${p.server || ""} ${p.protocol || ""}`;
      return matchesSearchQuery(haystack, query);
    });

    const countEl = $("list-search-count");
    setVisible(countEl, query.length > 0 && filtered.length > 0);
    if (query.length > 0 && filtered.length > 0) {
      setText(countEl, t(lang, "searchMatchCount", { count: filtered.length }));
    }

    const rowsEl = $("list-profiles-rows");
    patchKeyedList(
      rowsEl,
      filtered,
      (p) => p.path,
      createListProfileRowEl,
      (el, p) => updateListProfileRowEl(el, p, dupMap, snap, lang)
    );

    setVisible($("list-search-empty"), filtered.length === 0 && available.length > 0);
  }

  function formatProfileSubmeta(profile, dupMap, lang) {
    const dupTail =
      (dupMap.get(profile.name) || 0) > 1 && profile.path
        ? profile.path.split("/").slice(-1)[0]
        : "";
    const lastError = formatProfileLastError(profile, lang);
    const warning = !profile.usable
      ? t(lang, "profileUnusable")
      : profile.saved_suspect
        ? t(lang, "profileSuspect")
        : lastError;
    if (warning) {
      return dupTail ? `${warning} · #${dupTail}` : warning;
    }
    const parts = [];
    if (profile.server) parts.push(profile.server);
    if (profile.protocol) parts.push(profile.protocol.toUpperCase());
    if (dupTail) parts.push(`#${dupTail}`);
    if (profile.can_auto_fill || profile.saved) {
      parts.push(t(lang, "profileSaved"));
    }
    return parts.join(" · ") || "—";
  }

  function createListProfileRowEl() {
    // Flush-left profile row: NO decorative profile-type icon, NO leading icon gap (K-08)
    const row = rootDoc.createElement("div");
    row.className = "profile-row";
    row.innerHTML = `
      <button type="button" class="profile-info-btn js-open-detail">
        <span class="profile-name-line">
          <span class="profile-name js-name"></span>
        </span>
        <span class="profile-meta js-meta"></span>
      </button>
      <div class="profile-row-actions">
        <button type="button" class="btn star-btn js-star"></button>
        <button type="button" class="btn btn-connect js-connect"></button>
      </div>
    `;
    row.querySelector(".js-open-detail").addEventListener("click", () => {
      openProfileDetail(row.dataset.key, null);
    });
    row.querySelector(".js-star").addEventListener("click", () => {
      const name = row.dataset.profileName;
      if (name) handleToggleFavorite(name);
    });
    row.querySelector(".js-connect").addEventListener("click", (e) => {
      if (e.currentTarget?.dataset?.action === "dismiss-unknown") {
        handleCancelAttempt(row.dataset.key);
      } else {
        handleConnect(row.dataset.key);
      }
    });
    return row;
  }

  function updateListProfileRowEl(el, profile, dupMap, snap, lang) {
    el.dataset.profileName = profile.name;
    setText(el.querySelector(".js-name"), profile.name);
    const unknownAttempt = findUnknownAttempt(snap, profile.path);
    const baseMeta = formatProfileSubmeta(profile, dupMap, lang);
    const metaEl = el.querySelector(".js-meta");
    metaEl.classList.toggle(
      "is-warn",
      Boolean(profile.usable && (profile.saved_suspect || formatProfileLastError(profile, lang)))
    );
    setText(
      metaEl,
      unknownAttempt ? `${baseMeta} · ${t(lang, "attemptUnknownHint")}` : baseMeta
    );

    const starBtn = el.querySelector(".js-star");
    starBtn.classList.toggle("is-fav", Boolean(profile.favorite));
    const expectedSvg = profile.favorite ? ICON_STAR_FILLED : ICON_STAR_OUTLINE;
    if (starBtn.dataset.icon !== (profile.favorite ? "1" : "0")) {
      starBtn.innerHTML = expectedSvg;
      starBtn.dataset.icon = profile.favorite ? "1" : "0";
    }
    starBtn.setAttribute(
      "aria-label",
      t(lang, profile.favorite ? "aria.starRemove" : "aria.starAdd")
    );
    applyReadonlyButton(starBtn, Boolean(snap.readonly), lang);

    const connBtn = el.querySelector(".js-connect");
    const isPending = state.pendingConnects.has(profile.path);
    if (unknownAttempt) {
      connBtn.dataset.action = "dismiss-unknown";
      setText(connBtn, t(lang, "dismiss"));
      applyReadonlyButton(connBtn, Boolean(snap.readonly), lang);
    } else {
      connBtn.dataset.action = "connect";
      setText(connBtn, isPending ? t(lang, "statusConnecting") : t(lang, "connect"));
      applyReadonlyButton(connBtn, Boolean(snap.readonly || !profile.usable || isPending), lang);
    }
  }

  // ── Manage Profiles & Detail Views ─────────────────────────────────────
  function renderManage() {
    const snap = state.snapshot;
    const lang = getLang();
    if (!snap) return;

    const query = state.manageSearchQuery;
    setVisible($("manage-search-clear"), query.length > 0);
    const dupMap = buildDuplicateNameMap(snap.profiles);

    const sorted = sortProfilesForDisplay(snap.profiles);
    const filtered = sorted.filter((p) => {
      if (!query) return true;
      return matchesSearchQuery(`${p.name} ${p.server || ""} ${p.protocol || ""}`, query);
    });

    const sessionByPath = new Map();
    for (const s of snap.sessions || []) {
      const path = findProfileForSession(s)?.path;
      if (path) sessionByPath.set(path, s);
    }

    patchKeyedList(
      $("manage-profiles-rows"),
      filtered,
      (p) => p.path,
      createManageProfileRowEl,
      (el, p) => updateManageProfileRowEl(el, p, sessionByPath.get(p.path), dupMap, snap, lang)
    );

    setVisible($("manage-empty"), filtered.length === 0);
    const favCount = snap.profiles.filter((p) => p.favorite).length;
    setText(
      $("manage-summary"),
      t(lang, "manageSummary", { favs: favCount, active: countUpSessions(snap) })
    );
    applyReadonlyButton($("btn-manage-add"), Boolean(snap.readonly), lang);
  }

  function createManageProfileRowEl() {
    const row = rootDoc.createElement("div");
    row.className = "profile-row";
    row.innerHTML = `
      <button type="button" class="profile-info-btn js-open-detail">
        <span class="profile-name-line">
          <span class="dot hidden js-dot" aria-hidden="true"></span>
          <span class="profile-name js-name"></span>
        </span>
        <span class="profile-meta js-meta"></span>
      </button>
      <div class="profile-row-actions">
        <button type="button" class="btn star-btn js-star"></button>
        <button type="button" class="btn btn-icon js-chevron"></button>
      </div>
    `;
    const open = () => openProfileDetail(row.dataset.key, "manage");
    row.querySelector(".js-open-detail").addEventListener("click", open);
    row.querySelector(".js-chevron").addEventListener("click", open);
    row.querySelector(".js-chevron").innerHTML = ICON_CHEVRON_RIGHT;
    row.querySelector(".js-star").addEventListener("click", () => {
      if (row.dataset.profileName) handleToggleFavorite(row.dataset.profileName);
    });
    return row;
  }

  function updateManageProfileRowEl(el, profile, activeSession, dupMap, snap, lang) {
    el.dataset.profileName = profile.name;
    setText(el.querySelector(".js-name"), profile.name);

    const dot = el.querySelector(".js-dot");
    const meta = el.querySelector(".js-meta");
    if (activeSession) {
      setVisible(dot, true);
      dot.classList.toggle("dot-on", activeSession.phase === "connected");
      dot.classList.toggle("dot-warn", activeSession.phase !== "connected");
      const isUp = activeSession.phase === "connected";
      meta.classList.toggle("is-active", isUp);
      meta.classList.toggle("is-warn", !isUp);
      setText(
        meta,
        isUp && activeSession.device_name
          ? t(lang, "activeViaDevice", { device: activeSession.device_name })
          : t(lang, sessionStatusKey(activeSession))
      );
    } else {
      setVisible(dot, false);
      meta.classList.remove("is-active");
      meta.classList.toggle(
        "is-warn",
        Boolean(profile.usable && (profile.saved_suspect || formatProfileLastError(profile, lang)))
      );
      setText(meta, formatProfileSubmeta(profile, dupMap, lang));
    }

    const starBtn = el.querySelector(".js-star");
    starBtn.classList.toggle("is-fav", Boolean(profile.favorite));
    if (starBtn.dataset.icon !== (profile.favorite ? "1" : "0")) {
      starBtn.innerHTML = profile.favorite ? ICON_STAR_FILLED : ICON_STAR_OUTLINE;
      starBtn.dataset.icon = profile.favorite ? "1" : "0";
    }
    starBtn.setAttribute(
      "aria-label",
      t(lang, profile.favorite ? "aria.starRemove" : "aria.starAdd")
    );
    applyReadonlyButton(starBtn, Boolean(snap.readonly), lang);

    el.querySelector(".js-chevron").setAttribute("aria-label", profile.name);
  }

  function openProfileDetail(configPath, backTarget) {
    state.detailProfilePath = configPath;
    state.prevSubview = backTarget;
    state.subview = "detail";
    render();
  }

  /** Lượt xác thực đang chờ người dùng của phiên này, null nếu không có hoặc phiên đang được ngắt. */
  function findPendingPrompt(snap, session) {
    if (session?.phase !== "waiting" || state.pendingDisconnects.has(session.session_id)) return null;
    return (snap?.auth_prompts || []).find((p) => p.session_id === session.session_id) || null;
  }

  function renderDetail() {
    const snap = state.snapshot;
    const lang = getLang();
    const profile = (snap?.profiles || []).find((p) => p.path === state.detailProfilePath);
    if (!profile) {
      state.subview = state.prevSubview === "manage" ? "manage" : null;
      render();
      return;
    }

    const activeSession = (snap.sessions || []).find((s) => findProfileForSession(s)?.path === profile.path);
    const unknownAttempt = !activeSession ? findUnknownAttempt(snap, profile.path) : null;
    const detailWarnText = !activeSession && !unknownAttempt
      ? (profile.saved_suspect ? t(lang, "profileSuspect") : formatProfileLastError(profile, lang))
      : "";
    setText($("detail-name"), profile.name);
    const detailStatusEl = $("detail-status");
    detailStatusEl?.classList.toggle(
      "is-warn",
      Boolean(detailWarnText || (activeSession && activeSession.phase !== "connected"))
    );
    setText(
      detailStatusEl,
      activeSession
        ? activeSession.phase === "connected" && activeSession.device_name
          ? t(lang, "activeViaDevice", { device: activeSession.device_name })
          : t(lang, sessionStatusKey(activeSession))
        : unknownAttempt
          ? t(lang, "attemptUnknownHint")
          : detailWarnText || t(lang, "statusDisconnected")
    );
    const compressionDetail = $("detail-compression");
    const detailKey = { compression_blocked: "profileCompressionDetail", compression_locked: "profileCompressionLocked", connect_failed: "profileConnectFailedDetail", connection_dropped: "profileConnectionDroppedDetail" }[profile.last_error_code];
    setText(compressionDetail, detailWarnText && detailKey ? t(lang, detailKey) : "");
    setText($("detail-password-unsaved"), detailWarnText && profile.password_not_saved ? t(lang, "passwordNotSaved") : "");
    setText($("detail-server-dd"), profile.server || "—");
    setText($("detail-proto-dd"), profile.protocol ? profile.protocol.toUpperCase() : "—");

    const credState = profile.saved_suspect
      ? t(lang, "profileSuspect")
      : profile.can_auto_fill
        ? t(lang, "profileSaved")
        : profile.saved
          ? t(lang, "profileSavedConfirm")
          : t(lang, "profileNotSaved");
    setText($("detail-cred-state"), credState);
    setText($("detail-sites-dt"), t(lang, "sitesTitle"));
    setText($("detail-sites-count"), profile.site_count ? t(lang, "sitesCount", { count: profile.site_count }) : t(lang, "sitesNone"));
    setText($("btn-detail-sites"), t(lang, profile.site_count ? "sitesEdit" : "sitesAdd"));
    applyReadonlyButton($("btn-detail-sites"), Boolean(snap.readonly || credentialsBusy(profile) || state.sitesOpening), lang);
    setVisible($("detail-sites-notice"), Boolean(activeSession?.sites_pending));
    setText($("detail-sites-notice-text"), t(lang, "sitesSaved"));
    setText($("btn-sites-reconnect"), t(lang, "sitesReconnect"));
    applyReadonlyButton($("btn-sites-reconnect"), Boolean(snap.readonly || state.reconnectingSites || activeSession?.phase !== "connected" || !activeSession?.can_stop || activeSession?.access_unverified), lang);
    setVisible($("detail-sites-dns"), Boolean(activeSession?.sites_no_dns));
    setText($("detail-sites-dns-text"), t(lang, "sitesNoDns"));


    const editBtn = $("btn-detail-edit");
    setVisible(editBtn, Boolean(profile.saved || ["user_password", "login"].includes(profile.auth_kind)));
    setText(editBtn, t(lang, profile.saved ? "editCredentials" : "addCredentials"));
    if (editBtn) editBtn.disabled = Boolean(snap.readonly || credentialsBusy(profile));
    const forgetBtn = $("btn-detail-forget");
    setVisible(forgetBtn, Boolean(profile.saved || profile.saved_suspect));
    applyReadonlyButton(forgetBtn, Boolean(snap.readonly), lang);

    const starBtn = $("btn-detail-star");
    if (starBtn) {
      starBtn.classList.toggle("is-fav", Boolean(profile.favorite));
      starBtn.innerHTML = profile.favorite ? ICON_STAR_FILLED : ICON_STAR_OUTLINE;
      starBtn.setAttribute(
        "aria-label",
        t(lang, profile.favorite ? "aria.starRemove" : "aria.starAdd")
      );
      applyReadonlyButton(starBtn, Boolean(snap.readonly), lang);
    }

    applyReadonlyButton($("btn-detail-delete"), Boolean(snap.readonly), lang);

    const actionBtn = $("btn-detail-action");
    if (actionBtn) {
      if (activeSession && findPendingPrompt(snap, activeSession)) {
        setText(actionBtn, t(lang, "authenticate"));
        actionBtn.className = "btn btn-primary btn-full";
        applyReadonlyButton(actionBtn, Boolean(snap.readonly), lang);
      } else if (activeSession) {
        const isDisc =
          activeSession.phase === "disconnecting" ||
          state.pendingDisconnects.has(activeSession.session_id);
        setText(actionBtn, isDisc ? t(lang, "disconnecting") : t(lang, "disconnect"));
        actionBtn.className = "btn btn-outline btn-full";
        applyReadonlyButton(
          actionBtn,
          Boolean(snap.readonly || isDisc || !activeSession.can_stop || activeSession.access_unverified),
          lang
        );
      } else if (unknownAttempt) {
        setText(actionBtn, t(lang, "dismiss"));
        actionBtn.className = "btn btn-outline btn-full";
        applyReadonlyButton(actionBtn, Boolean(snap.readonly), lang);
      } else {
        setText(actionBtn, t(lang, "connect"));
        actionBtn.className = "btn btn-primary btn-full";
        applyReadonlyButton(actionBtn, Boolean(snap.readonly || !profile.usable), lang);
      }
    }
  }

  // ── Import Draft View (K-14) ───────────────────────────────────────────
  function renderImport() {
    const lang = getLang();
    const d = state.importDraft;
    if (!d.active) {
      state.subview = null;
      render();
      return;
    }
    setText($("import-filename"), d.filename || "—");
    setText($("import-server-dd"), d.server);
    setText($("import-proto-dd"), d.protocol);
    const authText = d.authUserPass
      ? d.staticChallenge
        ? t(lang, "importAuthUserPassOtp")
        : t(lang, "importAuthUserPass")
      : t(lang, "importAuthCert");
    setText($("import-auth-dd"), authText);
    const siteCount = d.sites.length + d.fixedSites.length;
    setText($("import-sites-dt"), t(lang, "sitesTitle"));
    setText($("import-sites-count"), siteCount ? t(lang, "sitesCount", { count: siteCount }) : t(lang, "sitesOptional"));
    setText($("btn-import-sites"), t(lang, siteCount ? "sitesEdit" : "sitesAdd"));
    applyReadonlyButton($("btn-import-sites"), Boolean(state.snapshot?.readonly || state.sitesOpening), lang);

    const nameInput = $("import-name-input");
    if (nameInput && rootDoc.activeElement !== nameInput && nameInput.value !== d.name) {
      nameInput.value = d.name;
    }
    const favCheck = $("import-favorite");
    if (favCheck) favCheck.checked = Boolean(d.favorite);

    const errBox = $("import-error-callout");
    setVisible(errBox, Boolean(d.error));
    if (d.error) {
      setText(
        $("import-error-text"),
        typeof d.error === "string" ? d.error : formatApiError(d.error, lang)
      );
    }
    applyReadonlyButton($("btn-import-submit"), Boolean(state.snapshot?.readonly), lang);
  }

  function cancelImportDraft() {
    state.importDraft.reset();
    const nameInput = $("import-name-input");
    if (nameInput) nameInput.value = "";
    const favCheck = $("import-favorite");
    if (favCheck) favCheck.checked = false;
    state.subview = state.prevSubview === "manage" ? "manage" : null;
    render();
  }

  // Danh sách nháp độc lập; mọi chuẩn hóa/gộp do Rust quyết định.
  async function openSites(origin) {
    if (state.snapshot?.readonly || state.sitesOpening) return;
    const profile = (state.snapshot?.profiles || []).find((p) => p.path === state.detailProfilePath);
    if (origin === "detail" && (!profile || credentialsBusy(profile))) return;
    state.sitesOpening = true;
    const path = origin === "detail" ? profile.path : null;
    try {
      const initial = origin === "detail" ? await ipc.getProfileSites(path) : null;
      const managed = initial ? initial.rows.filter((r) => !r.existing).map((r) => r.ascii) : [...state.importDraft.sites];
      const fixed = initial ? initial.rows.filter((r) => r.existing).map((r) => r.ascii) : [...state.importDraft.fixedSites];
      const list = await ipc.evaluateSites({ managed, fixed, exclude: path });
      if (state.subview !== origin) return;
      state.sites = { origin, path, name: origin === "detail" ? profile.name : state.importDraft.name, list, query: "", busy: false, error: null };
      state.subview = "sites";
      if ($("sites-input")) $("sites-input").value = "";
      if ($("sites-search")) $("sites-search").value = "";
      render();
      if ($("sites-scroll")) $("sites-scroll").scrollTop = 0;
      $("sites-input")?.focus();
    } catch (err) { showError(err); }
    finally { state.sitesOpening = false; render(); }
  }
  function siteParts(d) {
    return {
      managed: d.list.rows.filter((r) => !r.existing).map((r) => r.ascii),
      fixed: d.list.rows.filter((r) => r.existing).map((r) => r.ascii),
      exclude: d.path,
    };
  }
  async function changeSites({ paste = "", remove = null, merge = null } = {}) {
    const d = state.sites;
    if (!d || d.busy) return;
    const parts = siteParts(d);
    let firstAdded = null;
    if (remove !== null) parts.managed = d.list.rows.filter((r, i) => !r.existing && i !== remove).map((r) => r.ascii);
    d.busy = true;
    d.error = null;
    renderSites();
    try {
      const list = await ipc.evaluateSites({ ...parts, paste, merge });
      if (state.sites !== d) return;
      // So sánh identity từ Rust; JS không chuẩn hóa hoặc chọn dữ liệu để ghi.
      if (paste && list.added) {
        const previous = new Set(parts.managed);
        firstAdded = list.rows.find((r) => !r.existing && !previous.has(r.ascii))?.ascii;
      }
      d.list = list;
      if (paste && $("sites-input")) $("sites-input").value = "";
    } catch (err) { d.error = err; }
    finally {
      d.busy = false;
      if (state.sites === d) {
        renderSites();
        if (firstAdded) {
          const index = d.list.rows.findIndex((r) => !r.existing && r.ascii === firstAdded);
          const row = Array.from($("sites-list")?.children || []).find((el) => Number(el.dataset.index) === index);
          const scroll = $("sites-scroll");
          // Chỉ cuộn vùng danh sách, không kéo theo màn cha hay ô nhập.
          if (row && scroll) {
            const bounds = scroll.getBoundingClientRect();
            const item = row.getBoundingClientRect();
            if (item.top < bounds.top) scroll.scrollTop += item.top - bounds.top;
            else if (item.bottom > bounds.bottom) scroll.scrollTop += item.bottom - bounds.bottom;
          }
        }
      }
    }
  }
  function createSiteRow() {
    const el = rootDoc.createElement("div"); el.className = "site-row"; el.setAttribute("role", "listitem");
    el.innerHTML = '<div class="site-main"><div class="site-name"></div><div class="site-note"></div></div><button type="button" class="btn btn-icon"><svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" aria-hidden="true"><path d="m6 6 12 12M18 6 6 18"/></svg></button>';
    el.querySelector("button")?.addEventListener("click", () => changeSites({ remove: Number(el.dataset.index) }));
    return el;
  }
  function renderSites() {
    const d = state.sites; if (!d) return;
    const scroll = $("sites-scroll");
    const scrollTop = scroll?.scrollTop || 0;
    const lang = getLang();
    for (const [id, key] of [["sites-heading", "sitesTitle"], ["sites-description", "sitesDescription"], ["btn-sites-add", "sitesAdd"], ["btn-sites-cancel", "cancel"], ["btn-sites-save", d.origin === "import" ? "sitesDone" : "saveCredentialsLabel"]]) setText($(id), t(lang, key));
    $("view-sites")?.setAttribute("aria-label", t(lang, "sitesTitle"));
    $("btn-sites-back")?.setAttribute("aria-label", t(lang, "aria.back"));
    setText($("sites-profile-name"), d.name);
    if ($("sites-input")) { $("sites-input").placeholder = t(lang, "sitesInput"); $("sites-input").setAttribute("aria-label", t(lang, "sitesInput")); }
    if ($("sites-search")) { $("sites-search").placeholder = t(lang, "sitesSearch"); $("sites-search").setAttribute("aria-label", t(lang, "sitesSearchAria")); }
    const rows = d.list.rows || [];
    const invalid = rows.filter((r) => r.error).length;
    const count = rows.length - invalid;
    let countText = t(lang, "sitesCount", { count });
    if (invalid) countText += " · " + t(lang, "sitesInvalidCount", { count: invalid });
    const changes = [];
    if (d.list.added) changes.push(t(lang, "sitesAdded", { count: d.list.added }));
    if (d.list.duplicates) changes.push(t(lang, "sitesDuplicates", { count: d.list.duplicates }));
    if (changes.length) countText += " · " + changes.join(", ");
    setText($("sites-count"), countText);
    setVisible($("sites-count"), rows.length > 0);
    setVisible($("sites-search-wrap"), rows.length >= 8);
    const filtered = rows.map((r, index) => ({ ...r, index })).filter((r) => rows.length < 8 || matchesSearchQuery(r.display, d.query));
    patchKeyedList($("sites-list"), filtered, (r) => `${r.existing}:${r.ascii}:${r.index}`, createSiteRow, (el, r) => {
      el.dataset.index = String(r.index);
      const note = r.error ? t(lang, `sitesError.${r.error}`) : r.existing ? t(lang, "sitesExisting") : r.overlaps?.map((profile) => t(lang, "sitesOverlap", { profile })).join(" ") || "";
      setText(el.querySelector(".site-name"), r.display);
      el.querySelector(".site-name")?.setAttribute("title", r.display);
      setText(el.querySelector(".site-note"), note);
      const noteEl = el.querySelector(".site-note");
      if (noteEl) noteEl.className = `site-note${r.error ? " err" : r.existing ? " existing" : ""}`;
      el.classList.toggle("has-note", Boolean(note));
      const remove = el.querySelector("button"); setVisible(remove, !r.existing);
      if (remove) { remove.disabled = d.busy; remove.setAttribute("aria-label", t(lang, "sitesRemove", { site: r.display })); }
    });
    setVisible($("sites-list"), filtered.length > 0);
    setVisible($("sites-empty"), filtered.length === 0);
    setText($("sites-empty"), t(lang, rows.length ? "sitesNoMatch" : "sitesEmpty"));
    // Gợi ý vẫn là sibling của role=list, chỉ chuyển cha khi qua ngưỡng tìm kiếm.
    const mergeEl = $("sites-merge");
    const mergeParent = rows.length >= 8 ? scroll : $("sites-stack");
    let restoreMergeFocus = null;
    if (mergeEl && mergeParent && mergeEl.parentNode !== mergeParent) {
      const focused = rootDoc.activeElement;
      if (focused === $("btn-sites-merge")) restoreMergeFocus = focused;
      mergeParent.insertBefore(mergeEl, rows.length >= 8 ? $("sites-list") : $("sites-error"));
    }
    const hint = !invalid ? d.list.merges?.[0] : null;
    setVisible($("sites-merge"), Boolean(hint));
    if (hint) {
      setText($("sites-merge-text"), t(lang, "sitesMergeHint", { count: hint.count, parent: hint.display }));
      setText($("btn-sites-merge"), t(lang, "sitesMerge", { parent: hint.display }));
    }
    setVisible($("sites-error"), Boolean(d.error));
    if (d.error) setText($("sites-error-text"), formatApiError(d.error, lang));
    for (const id of ["btn-sites-add", "btn-sites-merge", "btn-sites-cancel", "btn-sites-back"]) if ($(id)) $(id).disabled = d.busy;
    if ($("sites-input")) $("sites-input").disabled = d.busy;
    if ($("btn-sites-save")) $("btn-sites-save").disabled = Boolean(d.busy || invalid || state.snapshot?.readonly || $("sites-input")?.value.trim());
    if (restoreMergeFocus) restoreMergeFocus.focus({ preventScroll: true });
    if (scroll) scroll.scrollTop = scrollTop;
  }
  async function saveSites() {
    const d = state.sites;
    if (!d || d.busy || d.list.rows.some((r) => r.error) || state.snapshot?.readonly || $("sites-input")?.value.trim()) return;
    const sites = siteParts(d).managed;
    if (d.origin === "import") {
      state.importDraft.sites = sites;
      navigateBack();
      return;
    }
    d.busy = true; d.error = null; renderSites();
    try {
      const newPath = await ipc.saveProfileSites(d.path, sites);
      state.detailProfilePath = newPath;
      await handleRefreshSnapshot();
      d.busy = false;
      if (state.sites === d) navigateBack();
    } catch (err) { d.error = err; }
    finally { d.busy = false; if (state.sites === d) renderSites(); }
  }
  async function reconnectSites() {
    if (state.reconnectingSites || state.snapshot?.readonly) return;
    state.dismissedAuthProfiles.delete(state.detailProfilePath);
    state.reconnectingSites = true; render();
    try { await ipc.reconnectProfile(state.detailProfilePath); }
    catch (err) { showError(err); }
    finally { state.reconnectingSites = false; render(); }
  }

  // ── Settings View (EXACTLY 4 OPTIONS — K-09) ───────────────────────────
  function renderSettings() {
    const snap = state.snapshot;
    if (!snap) return;
    const themeSel = $("setting-theme");
    const langSel = $("setting-lang");
    const autoSw = $("setting-autostart");
    const traySw = $("setting-tray");

    if (themeSel && themeSel.value !== snap.settings.theme) {
      themeSel.value = snap.settings.theme;
    }
    if (langSel && langSel.value !== snap.settings.language) {
      langSel.value = snap.settings.language;
    }
    if (autoSw && !state.autostartPending) {
      autoSw.checked = Boolean(snap.autostart_enabled);
    }
    if (traySw) {
      traySw.checked = Boolean(snap.settings.minimize_to_tray);
    }

    const ro = Boolean(snap.readonly);
    const lang = getLang();
    applyReadonlyButton(themeSel, ro, lang);
    applyReadonlyButton(langSel, ro, lang);
    applyReadonlyButton(autoSw, ro || state.autostartPending, lang);
    applyReadonlyButton(traySw, ro, lang);
  }

  function renderGlobalReadonlyControls() {
    const snap = state.snapshot;
    if (!snap) return;
    const ro = Boolean(snap.readonly);
    const lang = getLang();
    applyReadonlyButton($("menu-add-profile"), ro, lang);
    applyReadonlyButton($("btn-otp-confirm"), ro, lang);
    applyReadonlyButton($("btn-keyring-retry"), ro, lang);
    applyReadonlyButton($("btn-keyring-once"), ro, lang);
    applyReadonlyButton($("btn-delete-confirm"), ro, lang);
    applyReadonlyButton($("btn-forget-confirm"), ro, lang);
  }

  // ── Chờ kết quả xác thực ngay trong form đang mở ───────────────────────
  function setOtpError(msg) {
    setText($("otp-error-msg"), msg);
    setVisible($("otp-error-callout"), Boolean(msg));
    $("otp-boxes")?.classList.toggle("is-error", Boolean(msg));
    $("otp-flex-wrap")?.querySelector(".input-wrap")?.classList.toggle("is-error", Boolean(msg));
  }

  const otpClosedBindings = [];

  function watchForSession(sessionId) {
    if (!sessionId) return null;
    return [...state.authWatches.values()].find(
      (w) => w.sessionId === sessionId || w.nextSessionId === sessionId
    );
  }

  function otpWatch() {
    return watchForSession(state.otpState.binding?.sessionId);
  }

  function loginWatch() {
    return watchForSession(state.activeAuthSessionId);
  }

  function beginAuthWatch(step, prompt) {
    const session = (state.snapshot?.sessions || []).find((s) => s.session_id === prompt?.session_id);
    const profile = findProfileForSession(session);
    if (!profile || state.authWatches.has(profile.path)) return null;
    const watch = {
      step, sessionId: prompt.session_id, round: prompt.round, configPath: profile.path,
      phase: "checking", canceled: false,
      attemptId: (state.snapshot?.attempts || []).find((a) => a.config_path === profile.path)?.attempt_id,
      safeRestart: step === "otp"
        ? prompt.slots?.some((s) => s.purpose === "ChallengeStatic") === true
        : profile.can_auto_fill === false,
    };
    state.authWatches.set(profile.path, watch);
    return watch;
  }

  function stopAuthWatch(watch) {
    if (!watch) return;
    watch.canceled = true;
    if (state.authWatches.get(watch.configPath) === watch) state.authWatches.delete(watch.configPath);
  }

  function cancelAuthWatch(watch) {
    if (!watch) return;
    const restarting = watch.phase === "restarting";
    state.dismissedAuthProfiles.add(watch.configPath);
    stopAuthWatch(watch);
    if (restarting) handleCancelAttempt(watch.configPath);
    else if ((state.snapshot?.sessions || []).some((s) => s.session_id === watch.sessionId)) {
      handleDisconnect(watch.sessionId);
    } else handleCancelAttempt(watch.configPath);
  }

  function resetOtpForm() {
    state.otpState.reset();
    syncOtpDomFromState();
    state.activeOtpPrompt = null;
    state.otpCancelError = null;
    setOtpError("");
  }

  function closeOtp() {
    const binding = state.otpState.binding;
    if (binding) state.dismissedPromptKeys.add(`otp:${binding.sessionId}:${binding.round}`);
    if (dialogs.otp.isOpen()) {
      otpClosedBindings.push(binding);
      dialogs.otp.close();
    }
    resetOtpForm();
  }

  function dismissOtp() {
    const watch = otpWatch();
    // Đánh dấu dismiss trước disconnect/render và trước sự kiện close bất đồng bộ.
    closeOtp();
    cancelAuthWatch(watch);
    render();
  }

  function syncOtpBusyUi() {
    const watch = otpWatch();
    const busy = Boolean(watch);
    const retry = watch?.phase === "retry";
    for (const box of $("otp-boxes")?.querySelectorAll(".otp-box") || []) box.disabled = busy;
    if ($("otp-flex-input")) $("otp-flex-input").disabled = busy;
    if ($("btn-otp-mode-switch")) $("btn-otp-mode-switch").disabled = busy;
    setText($("btn-otp-confirm"), t(getLang(), retry ? "retry" : busy ? "authChecking" : "confirm"));
    applyReadonlyButton($("btn-otp-confirm"), (busy && !retry) || Boolean(state.snapshot?.readonly)
      || (retry && state.snapshot?.freshness === "unverified"));
    if (busy) {
      setOtpError(retry || watch.errorCode ? t(getLang(), "authRejectedOtpHint") : "");
      setVisible($("btn-otp-edit-password"), false);
    }
  }

  function finishAuthWatch(watch, next) {
    state.authWatches.delete(watch.configPath);
    state.dismissedPromptKeys.add(`${watch.step}:${watch.sessionId}:${watch.round}`);
    if (next && watch.step === "login") state.activeAuthSessionId = next.session_id;
    if (next?.step === "otp" && state.otpState.binding?.sessionId === watch.sessionId) {
      state.activeOtpPrompt = next;
    }
  }

  function updateAuthWatches() {
    const snap = state.snapshot;
    if (snap.freshness === "unverified") return;
    for (const watch of state.authWatches.values()) {
      const sessions = (snap.sessions || []).filter((s) => findProfileForSession(s)?.path === watch.configPath);
      const attempts = (snap.attempts || []).filter((a) => a.config_path === watch.configPath);
      if (watch.phase === "restarting") {
        const attempt = attempts.find((a) => watch.restartAttemptId !== undefined
          ? a.attempt_id === watch.restartAttemptId
          : a.attempt_id !== watch.attemptId && !watch.previousAttemptIds.has(a.attempt_id));
        if (attempt) {
          watch.restartAttemptId = attempt.attempt_id;
          if (attempt.session_id && !watch.previousSessionIds.has(attempt.session_id)) {
            watch.nextSessionId = attempt.session_id;
          }
        }
      }
      const targetId = watch.nextSessionId || watch.sessionId;
      const next = (snap.auth_prompts || []).find((p) =>
        sessions.some((s) => s.session_id === p.session_id) &&
        (watch.nextSessionId ? p.session_id === watch.nextSessionId
          : watch.phase !== "restarting" && p.session_id === watch.sessionId && p.round > watch.round)
      );
      if (next) {
        finishAuthWatch(watch, next);
        continue;
      }
      const own = sessions.find((s) => s.session_id === targetId);
      if (own?.phase === "connected") {
        finishAuthWatch(watch);
        continue;
      }
      if (watch.phase === "restarting") {
        const settled = sessions.some((s) => !s.is_external && !watch.previousSessionIds.has(s.session_id)
          && ["connected", "auth_failed", "failed", "done", "ended"].includes(s.phase));
        // Không tạo được phiên mới: lý do đổi khỏi nhóm từ chối, không còn gì để chờ.
        const lastError = (snap.profiles || []).find((p) => p.path === watch.configPath)?.last_error_code;
        const createFailed = !own && Boolean(lastError) && !AUTH_REJECTED_CODES.includes(lastError);
        if (settled || createFailed || (!own && watch.nextSessionId)
            || (watch.restartAttemptId !== undefined && !attempts.some((a) => a.attempt_id === watch.restartAttemptId))) {
          finishAuthWatch(watch);
        }
        continue;
      }
      if (watch.phase === "retry" || own) continue;
      const profile = (snap.profiles || []).find((p) => p.path === watch.configPath);
      if (!AUTH_REJECTED_CODES.includes(profile?.last_error_code)) {
        finishAuthWatch(watch);
        continue;
      }
      watch.errorCode = profile.last_error_code;
      watch.phase = "retry";
      if (watch.safeRestart) Promise.resolve().then(() => restartAfterRejection(watch, true));
    }
  }

  async function restartAfterRejection(watch, automatic = false) {
    const snap = state.snapshot;
    // Kiểm lại ngay sát IPC: snapshot/readonly/hủy có thể đổi sau khi xếp microtask.
    if (watch.canceled || state.authWatches.get(watch.configPath) !== watch
        || watch.phase !== "retry" || snap.readonly || snap.freshness === "unverified"
        || state.pendingConnects.has(watch.configPath)
        || (automatic && watch.step === "login" && !(snap.profiles || []).some(
          (p) => p.path === watch.configPath && p.can_auto_fill === false))) return;
    watch.phase = "restarting";
    watch.previousSessionIds = new Set((snap.sessions || []).map((s) => s.session_id));
    watch.previousSessionIds.add(watch.sessionId);
    watch.previousAttemptIds = new Set((snap.attempts || []).map((a) => a.attempt_id));
    state.pendingConnects.add(watch.configPath);
    try {
      await ipc.connectProfile(watch.configPath);
      if (watch.canceled) {
        await handleCancelAttempt(watch.configPath);
        return;
      }
      try {
        const latest = await ipc.getSnapshot();
        if (latest && !watch.canceled) applySnapshot(latest);
      } catch (err) {
        if (!watch.canceled) showError(err);
      }
    } catch (err) {
      if (!watch.canceled && state.authWatches.get(watch.configPath) === watch) {
        finishAuthWatch(watch);
        showError(err);
      }
    } finally {
      state.pendingConnects.delete(watch.configPath);
      render();
    }
  }

  // ── Auth Prompts & Modals Sync (K-11..K-13, K-26, K-30, P-10) ──────────
  function syncAuthPromptsFromSnapshot() {
    const snap = state.snapshot;
    if (!snap) return;
    const lang = getLang();
    const prompts = (snap.auth_prompts || []).filter((p) => {
      const session = (snap.sessions || []).find((s) => s.session_id === p.session_id);
      return !state.dismissedAuthProfiles.has(findProfileForSession(session)?.path);
    });
    updateAuthWatches();
    if (snap.freshness === "unverified") { syncOtpBusyUi(); return; }
    syncOtpBusyUi();

    // 1. Keyring Locked Save modal (K-13): driven by snapshot.pending_keyring_save (post-CONNECTED)
    //    or legacy fixture keyring_locked_profile when !keyring_locked_read.
    //    NEVER triggered by live keyring_locked_read (which stays non-blocking on login form).
    const keyringTarget = resolveKeyringSaveModalTarget(snap);
    if (keyringTarget && !state.dismissedPromptKeys.has(keyringTarget.key)) {
      const sameKeyring =
        state.activeKeyringTarget && state.activeKeyringTarget.key === keyringTarget.key;
      state.activeKeyringTarget = keyringTarget;
      setText($("keyring-profile-name"), keyringTarget.profileName);
      setText($("keyring-username"), keyringTarget.username || "");
      if (!sameKeyring || !dialogs.keyring.isOpen()) {
        dialogs.keyring.open();
      }
    } else if (dialogs.keyring.isOpen()) {
      dialogs.keyring.close();
    }

    // 2. OTP modal (bound to (session_id, round); NEVER filter out keyring_locked_read!)
    const otpCandidates = prompts.filter(
      (p) =>
        p.step === "otp" &&
        !isLegacyKeyringModalPrompt(p) &&
        !state.dismissedPromptKeys.has(`otp:${p.session_id}:${p.round}`) &&
        !watchForSession(p.session_id)
    );
    const otpPrompt = otpCandidates.find((p) => p.session_id === state.otpState.binding?.sessionId)
      || otpCandidates.find((p) => p === state.activeOtpPrompt) || otpCandidates[0];
    if (otpWatch()) {
      // Giữ popup mở tới khi có kết quả.
    } else if (otpPrompt) {
      const binding = state.otpState.binding;
      const sameBinding =
        binding &&
        binding.sessionId === otpPrompt.session_id &&
        binding.round === otpPrompt.round;
      state.activeOtpPrompt = otpPrompt;
      if (!sameBinding) {
        state.otpState.reset({ sessionId: otpPrompt.session_id, round: otpPrompt.round });
        syncOtpDomFromState();
        state.otpCancelError = null;
        setOtpError("");
        if (dialogs.otp.isOpen()) focusOtpInput();
      }
      if (otpPrompt.error_code && !state.otpCancelError) {
        const otpErr =
          otpPrompt.error_code === "auth_rejected_otp" ||
          otpPrompt.error_code === "auth_rejected_otp_twice" ||
          isAuthRejectedError(otpPrompt.error_code)
            ? t(lang, "authRejectedOtpHint")
            : formatApiError({ code: otpPrompt.error_code, details: [] }, lang);
        setOtpError(otpErr);
      }
      const session = snap.sessions.find((s) => s.session_id === otpPrompt.session_id);
      const profile = findProfileForSession(session);
      setText($("otp-profile-name"), session?.config_name || profile?.name || "—");
      setText($("otp-username"), otpPrompt.username || profile?.username || "");
      const changePwBtn = $("btn-otp-edit-password");
      const showChangePw =
        otpPrompt.error_code === "auth_rejected_otp" && Boolean(profile?.saved);
      setVisible(changePwBtn, showChangePw);
      applyReadonlyButton(changePwBtn, Boolean(snap.readonly || state.otpChangePasswordBusy), lang);
      if (!dialogs.otp.isOpen()) {
        dialogs.otp.open();
        focusOtpInput();
      }
    } else if (dialogs.otp.isOpen()) {
      closeOtp();
    }

    // 3. Login, Typed, or Web Auth subview (NEVER filter out keyring_locked_read!)
    const inlinePrompt = prompts.find(
      (p) =>
        (p.step === "login" || p.step === "web" || p.step === "typed") &&
        !isLegacyKeyringModalPrompt(p) &&
        !state.dismissedPromptKeys.has(`${p.step}:${p.session_id}:${p.round}`)
    );
    if (inlinePrompt && !dialogs.otp.isOpen() && !loginWatch() && AUTH_AUTO_OPEN_SUBVIEWS.includes(state.subview)) {
      state.activeAuthSessionId = inlinePrompt.session_id;
      state.subview = "auth";
    } else if (state.subview === "auth") {
      const stillActive = prompts.find(
        (p) =>
          p.session_id === state.activeAuthSessionId &&
          (p.step === "login" || p.step === "web" || p.step === "typed") &&
          !isLegacyKeyringModalPrompt(p)
      );
      if (!stillActive && !loginWatch()) {
        clearSecretInputs();
        state.activeAuthSessionId = null;
        state.subview = null;
      }
    }
  }

  function openAuthForSession(sessionId) {
    const prompt = (state.snapshot?.auth_prompts || []).find((p) => p.session_id === sessionId);
    if (!prompt) return;
    const session = (state.snapshot?.sessions || []).find((s) => s.session_id === sessionId);
    state.dismissedAuthProfiles.delete(findProfileForSession(session)?.path);
    state.dismissedPromptKeys.delete(`${prompt.step}:${prompt.session_id}:${prompt.round}`);
    if (isLegacyKeyringModalPrompt(prompt)) {
      state.dismissedPromptKeys.delete(`keyring:${prompt.session_id}:${prompt.round}`);
      syncAuthPromptsFromSnapshot();
      return;
    }
    if (prompt.step === "otp") {
      syncAuthPromptsFromSnapshot();
      return;
    }
    state.activeAuthSessionId = prompt.session_id;
    state.subview = "auth";
    render();
  }

  const incompleteAuthKeys = new Set();
  const incompleteKey = (prompt) => `${prompt.step}:${prompt.session_id}:${prompt.round}`;
  function clearIncompleteAuth() {
    const prompt = state.snapshot?.auth_prompts?.find((p) => p.session_id === state.activeAuthSessionId);
    if (!prompt || !incompleteAuthKeys.delete(incompleteKey(prompt))) return;
    setVisible($("auth-error-callout"), false);
    setVisible($("auth-typed-error-callout"), false);
  }

  function createTypedFieldEl(slot) {
    const wrap = rootDoc.createElement("div");
    wrap.className = "field";
    const label = rootDoc.createElement("label");
    label.className = "js-typed-label";
    const inputWrap = rootDoc.createElement("div");
    inputWrap.className = "input-wrap";
    const input = rootDoc.createElement("input");
    const isSecret = Boolean(slot.secret || !slot.echo);
    input.type = isSecret ? "password" : "text";
    input.addEventListener("input", clearIncompleteAuth);
    input.autocomplete = "off";
    input.spellcheck = false;
    input.dataset.slotName = slot.name;
    input.dataset.secret = isSecret ? "1" : "0";
    inputWrap.appendChild(input);
    wrap.appendChild(label);
    wrap.appendChild(inputWrap);
    return wrap;
  }

  function updateTypedFieldEl(el, slot) {
    const label = el.querySelector?.(".js-typed-label");
    if (label) setText(label, slot.label || slot.name);
    const input = el.querySelector?.("input");
    if (input) {
      const isSecret = Boolean(slot.secret || !slot.echo);
      input.type = isSecret ? "password" : "text";
      input.dataset.slotName = slot.name;
      input.dataset.secret = isSecret ? "1" : "0";
    }
  }

  function renderAuthView() {
    const snap = state.snapshot;
    const lang = getLang();
    const watch = loginWatch();
    const checking = Boolean(watch);
    for (const id of ["auth-username", "auth-password", "auth-remember"]) {
      if ($(id)) $(id).disabled = checking;
    }
    if (checking) {
      const retry = watch.phase === "retry";
      setVisible($("auth-error-callout"), Boolean(watch.errorCode));
      if (watch.errorCode) setText($("auth-error-text"), t(lang, "authRejectedHint"));
      $("auth-password-wrap")?.classList.toggle("is-error", Boolean(watch.errorCode));
      setText($("btn-auth-submit"), t(lang, retry ? "retry" : "authChecking"));
      applyReadonlyButton($("btn-auth-submit"), !retry || Boolean(snap.readonly) || snap.freshness === "unverified", lang);
      if (watch.errorCode === "auth_rejected") setVisible($("btn-auth-use-saved"), false);
      applyReadonlyButton($("btn-auth-use-saved"), true, lang);
      return;
    }
    const prompt = (snap?.auth_prompts || []).find(
      (p) =>
        p.session_id === state.activeAuthSessionId &&
        (p.step === "login" || p.step === "web" || p.step === "typed") &&
        !isLegacyKeyringModalPrompt(p)
    );
    if (!prompt) {
      state.subview = null;
      render();
      return;
    }

    const session = (snap.sessions || []).find((s) => s.session_id === prompt.session_id);
    const profile = findProfileForSession(session);
    const displayName = session?.config_name || profile?.name || "—";
    const subLine = [
      session?.connected_to || profile?.server,
      profile?.protocol ? profile.protocol.toUpperCase() : null,
    ]
      .filter(Boolean)
      .join(" · ");

    if (prompt.step === "web") {
      setText($("auth-heading"), t(lang, "webAuthHeading"));
      setVisible($("auth-login-form"), false);
      setVisible($("auth-typed-form"), false);
      setVisible($("auth-web-panel"), true);
      setText($("auth-web-profile-name"), displayName);
      setText($("auth-web-url"), buildValidatedWebUrl(prompt) || "—");
      applyReadonlyButton($("btn-auth-web-open"), Boolean(snap.readonly), lang);
      return;
    }

    if (prompt.step === "typed") {
      const slots = Array.isArray(prompt.slots) ? prompt.slots : [];
      setText($("auth-heading"), t(lang, resolveTypedAuthHeadingKey(slots)));
      setVisible($("auth-login-form"), false);
      setVisible($("auth-web-panel"), false);
      setVisible($("auth-typed-form"), true);
      setText($("auth-typed-profile-name"), displayName);
      setText($("auth-typed-profile-sub"), subLine);
      setText(
        $("auth-typed-note"),
        slots.length > 0 ? t(lang, "typedAuthNote") : t(lang, "typedAuthUnsupported")
      );

      const incomplete = incompleteAuthKeys.has(incompleteKey(prompt));
      const hasTypedErr = incomplete || Boolean(prompt.error_code);
      setVisible($("auth-typed-error-callout"), hasTypedErr);
      if (hasTypedErr) {
        const msg = incomplete ? t(lang, "authFillFields") : isAuthRejectedError(prompt.error_code)
          ? t(lang, "authRejectedHint")
          : formatApiError({ code: prompt.error_code, details: [] }, lang);
        setText($("auth-typed-error-text"), msg);
      }

      patchKeyedList(
        $("auth-typed-fields"),
        slots,
        (s) => `${prompt.session_id}:${prompt.round}:${s.name}`,
        createTypedFieldEl,
        updateTypedFieldEl
      );

      applyReadonlyButton(
        $("btn-auth-typed-submit"),
        Boolean(snap.readonly || slots.length === 0),
        lang
      );
      return;
    }

    // Unified Login View (K-11, P1-2, P1-3)
    setText($("auth-heading"), t(lang, "loginHeading"));
    setVisible($("auth-login-form"), true);
    setVisible($("auth-typed-form"), false);
    setVisible($("auth-web-panel"), false);
    setText($("auth-profile-name"), displayName);
    setText($("auth-profile-sub"), subLine);

    // Non-blocking Keyring locked read warning inside login form (F04 / P1-2)
    const lockedRead = Boolean(prompt.keyring_locked_read);
    setVisible($("auth-keyring-locked-callout"), lockedRead);
    if (lockedRead) {
      setText($("auth-keyring-locked-text"), t(lang, "keyringLockedReadWarn"));
      applyReadonlyButton($("btn-auth-keyring-once"), Boolean(snap.readonly), lang);
    }

    // Unbound saved credential secondary button (P-04 / P1-3)
    const canUseSaved = Boolean(prompt.can_use_saved_unbound);
    setVisible($("btn-auth-use-saved"), canUseSaved);
    if (canUseSaved) {
      applyReadonlyButton($("btn-auth-use-saved"), Boolean(snap.readonly), lang);
    }

    // Show only pending VpnCredentials fields when slots are provided (F01)
    const vpnSlots = (Array.isArray(prompt.slots) ? prompt.slots : []).filter(
      (s) => s.purpose === "VpnCredentials"
    );
    const showUsername =
      vpnSlots.length === 0 || vpnSlots.some((s) => !s.secret && s.echo);
    const showPassword =
      vpnSlots.length === 0 || vpnSlots.some((s) => s.secret || !s.echo);
    setVisible($("auth-username-field"), showUsername);
    setVisible($("auth-password-field"), showPassword);

    // Per-session_id isolated form state — preserves profile.remember from config.json (P1-3)
    let draft = state.loginDrafts.get(prompt.session_id);
    if (!draft) {
      draft = initLoginDraft(prompt, profile);
      state.loginDrafts.set(prompt.session_id, draft);
    }

    const userEl = $("auth-username");
    const pwEl = $("auth-password");
    const remEl = $("auth-remember");
    const formEl = $("auth-login-form");

    // Only write to username input if switching session or not currently editing/composing
    const switchedSession = formEl?.dataset.sessionId !== prompt.session_id;
    if (switchedSession) {
      if (formEl) formEl.dataset.sessionId = prompt.session_id;
      if (userEl) userEl.value = draft.username;
      if (pwEl) {
        pwEl.value = "";
        pwEl.type = "password";
      }
      if (remEl) remEl.checked = Boolean(draft.remember);
    } else if (userEl && rootDoc.activeElement !== userEl && !state.isComposing) {
      if (userEl.value !== draft.username) userEl.value = draft.username;
    }

    // Handle live auth_rejected / auth_rejected_otp / auth_rejected_otp_twice / AuthRejected / saved_suspect
    const isOtpRejectedTwice = prompt.error_code === "auth_rejected_otp_twice";
    const isOtpRejected = prompt.error_code === "auth_rejected_otp";
    const isRejected = isAuthRejectedError(prompt.error_code);
    const isSuspect = Boolean(profile?.saved_suspect);
    const hasAuthErr =
      isOtpRejectedTwice || isOtpRejected || isRejected || isSuspect || Boolean(prompt.error_code);
    const errKey = `${prompt.session_id}:${prompt.round}:${prompt.error_code || ""}:${isSuspect}`;

    if (hasAuthErr && draft.lastErrorKey !== errKey) {
      draft.lastErrorKey = errKey;
      // Preserve username, clear and hide password!
      if (pwEl) {
        pwEl.value = "";
        pwEl.type = "password";
      }
      setVisible($("icon-eye-open"), true);
      setVisible($("icon-eye-off"), false);
      $("btn-toggle-password")?.setAttribute("aria-pressed", "false");
    }

    const incomplete = incompleteAuthKeys.has(incompleteKey(prompt));
    setVisible($("auth-error-callout"), hasAuthErr || incomplete);
    $("auth-password-wrap")?.classList.toggle("is-error", hasAuthErr);
    if (hasAuthErr || incomplete) {
      const msg = incomplete ? t(lang, "authFillFields") : canUseSaved && (isOtpRejectedTwice || (isSuspect && !isOtpRejected && !isRejected))
        ? t(lang, "savedPasswordRetryHint")
        : isOtpRejectedTwice
        ? t(lang, "savedPasswordRejectedTwice")
        : isOtpRejected
          ? t(lang, "authRejectedOtpHint")
          : isSuspect
            ? isRejected
              ? t(lang, "savedPasswordRejected")
              : t(lang, "savedPasswordNeededAgain")
            : isRejected
              ? t(lang, "authRejectedHint")
              : formatApiError({ code: prompt.error_code, details: [] }, lang);
      setText($("auth-error-text"), msg);
    }

    setText($("btn-auth-submit"), hasAuthErr ? t(lang, "retry") : t(lang, "continueBtn"));
    applyReadonlyButton($("btn-auth-submit"), Boolean(snap.readonly), lang);
  }

  // ── OTP Modal DOM Sync (K-12, P-10) ────────────────────────────────────
  function updateOtpModeUi() {
    const lang = getLang();
    const isFlex = state.otpState.mode === "flex";
    setVisible($("otp-boxes"), !isFlex);
    setVisible($("otp-flex-wrap"), isFlex);
    setText($("otp-prompt-desc"), t(lang, isFlex ? "otpFlexDesc" : "otpPromptDesc"));
    setText(
      $("btn-otp-mode-switch"),
      t(lang, isFlex ? "otpSwitchToBoxes" : "otpSwitchToFlex")
    );
  }

  function syncOtpDomFromState() {
    updateOtpModeUi();
    const boxes = $("otp-boxes")?.querySelectorAll(".otp-box") || [];
    boxes.forEach((box, idx) => {
      const val = state.otpState.boxes[idx] || "";
      if (box.value !== val) box.value = val;
    });
    const flexInput = $("otp-flex-input");
    if (flexInput && flexInput.value !== state.otpState.flexValue) {
      flexInput.value = state.otpState.flexValue;
    }
  }

  function focusOtpInput(boxIndex = 0) {
    if (state.otpState.mode === "flex") {
      $("otp-flex-input")?.focus();
    } else {
      const boxes = $("otp-boxes")?.querySelectorAll(".otp-box") || [];
      boxes[Math.max(0, Math.min(5, boxIndex))]?.focus();
    }
  }

  // ── Main Render Pipeline ───────────────────────────────────────────────
  function render() {
    if (state.subview !== "editCredentials" && $("edit-password")?.value) clearSecretInputs();
    if (!state.snapshot) return;
    applyThemeAndLang();
    renderTopBar();
    renderBanners();
    renderGlobalReadonlyControls();
    syncAuthPromptsFromSnapshot();

    if (state.subview === "sites") {
      setActiveViewPanel("view-sites", false);
      renderSites();
      return;
    }
    if (state.subview === "auth") {
      setActiveViewPanel("view-auth", false);
      renderAuthView();
      return;
    }
    if (state.subview === "manage") {
      setActiveViewPanel("view-manage", false);
      renderManage();
      return;
    }
    if (state.subview === "editCredentials") {
      if (!(state.snapshot?.profiles || []).some(p => p.path === state.detailProfilePath)) {
        clearSecretInputs();
        state.subview = "manage";
      } else {
        setActiveViewPanel("view-edit-credentials", false);
        updateEditSave();
        return;
      }
    }
    if (state.subview === "detail") {
      setActiveViewPanel("view-detail", false);
      renderDetail();
      return;
    }
    if (state.subview === "import") {
      setActiveViewPanel("view-import", false);
      renderImport();
      return;
    }
    if (state.subview === "settings") {
      setActiveViewPanel("view-settings", false);
      renderSettings();
      return;
    }
    if (state.subview === "help") {
      setActiveViewPanel("view-help", false);
      return;
    }

    const layout = resolvePrimaryLayout(state.snapshot);
    const switched = state.lastPrimaryLayout !== null && state.lastPrimaryLayout !== layout;
    state.lastPrimaryLayout = layout;

    if (layout === "hero") {
      setActiveViewPanel("view-hero", switched);
      renderHero();
    } else {
      setActiveViewPanel("view-list", switched);
      renderList();
    }
  }

  // ── Targeted Telemetry Tick Patching (NEVER rebuilds inputs/modals — U-06) ──
  function applyTelemetryTick(tick) {
    if (!tick || !Array.isArray(tick.sessions)) return;
    for (const s of tick.sessions) {
      state.telemetryBySession.set(s.session_id, s);
    }

    if (!state.snapshot || state.subview !== null) return;

    const layout = resolvePrimaryLayout(state.snapshot);
    if (layout === "hero") {
      const session = selectHeroSession(state.snapshot);
      if (session) patchHeroTelemetry(session);
    } else {
      const activeWrap = $("list-active-sessions");
      if (!activeWrap) return;
      for (const session of state.snapshot.sessions || []) {
        const card = Array.from(activeWrap.children).find(
          (el) => el.dataset?.key === session.session_id
        );
        if (card) patchSessionCardTelemetry(card, session, false);
      }
    }
  }

  function sameServerProfile(session, snap) {
    const profiles = snap?.profiles || [];
    const profile = resolveSessionProfile(session, profiles);
    if (!profile?.server) return null;
    for (const other of snap.sessions || []) {
      if (!["connected", "reconnecting"].includes(other.phase) || !other.config_path || other.config_path === profile.path) continue;
      const candidate = resolveSessionProfile(other, profiles);
      if (candidate?.path !== profile.path && candidate?.server && candidate.server.toLowerCase() === profile.server.toLowerCase()) return candidate;
    }
    return null;
  }

  function isSlowConnect(session) {
    const since = state.connectingSince.get(session.session_id);
    return session.phase === "connecting" && since !== undefined && Date.now() - since >= (sameServerProfile(session, state.snapshot) ? 5_000 : SLOW_CONNECT_MS);
  }

  function slowConnectHint(session, snap, lang) {
    if (!isSlowConnect(session)) return null;
    const other = sameServerProfile(session, snap);
    if (other) return t(lang, "slowConnectSameServer", { name: other.name });
    // DNS hoặc route của VPN đang bật có thể che mất máy chủ của VPN thứ hai.
    return t(lang, countUpSessions(snap) > 0 ? "slowConnectOtherVpn" : "slowConnectHint");
  }

  function slowSessionsKey() {
    return (state.snapshot?.sessions || []).filter(isSlowConnect).map((s) => s.session_id).join("|");
  }

  /** Chỉ vẽ lại khi có phiên vừa vượt ngưỡng, không vẽ mỗi giây. */
  function refreshSlowConnect() {
    const key = slowSessionsKey();
    if (key === state.slowConnectKey) return;
    state.slowConnectKey = key;
    if (state.subview === null) render();
  }

  function trackConnecting(sessions) {
    const live = new Set();
    for (const s of sessions) {
      if (s.phase === "connecting" && !state.connectingSince.has(s.session_id)) {
        state.connectingSince.set(s.session_id, Date.now());
      }
      if (["connecting", "reconnecting"].includes(s.phase)) live.add(s.session_id);
    }
    for (const id of Array.from(state.connectingSince.keys())) {
      if (!live.has(id)) state.connectingSince.delete(id);
    }
  }

  function applySnapshot(snapshot) {
    if (snapshot.freshness === "unverified") {
      snapshot = { ...snapshot, auth_prompts: state.snapshot?.auth_prompts || [] };
    } else {
      snapshot = { ...snapshot, auth_prompts: (snapshot.auth_prompts || []).flatMap((p) => {
        const previous = state.promptRounds.get(p.session_id);
        if (previous !== undefined && p.round < previous) {
          return (state.snapshot?.auth_prompts || []).filter((old) => old.session_id === p.session_id && old.round === previous);
        }
        state.promptRounds.set(p.session_id, p.round);
        return [p];
      }) };
    }
    const activeKeys = new Set((snapshot.auth_prompts || []).map(incompleteKey));
    for (const key of incompleteAuthKeys) { if (!activeKeys.has(key)) incompleteAuthKeys.delete(key); }
    state.snapshot = snapshot;
    trackConnecting(snapshot.sessions || []);
    state.slowConnectKey = slowSessionsKey();
    // Clear pending flags for sessions/profiles that have transitioned
    const activeIds = new Set((snapshot.sessions || []).map((s) => s.session_id));
    for (const id of Array.from(state.pendingDisconnects)) {
      if (!activeIds.has(id)) state.pendingDisconnects.delete(id);
    }
    const activeConfigPaths = new Set(
      (snapshot.sessions || []).map((s) => resolveSessionProfile(s, snapshot.profiles || [])?.path).filter(Boolean)
    );
    for (const path of Array.from(state.pendingConnects)) {
      if (activeConfigPaths.has(path)) state.pendingConnects.delete(path);
    }
    render();
  }

  // ── Action Handlers ────────────────────────────────────────────────────
  async function handleConnect(configPath) {
    if (!configPath || state.pendingConnects.has(configPath)) return;
    state.dismissedAuthProfiles.delete(configPath);
    state.pendingConnects.add(configPath);
    render();
    try {
      await ipc.connectProfile(configPath);
    } catch (err) {
      showError(err);
    } finally {
      state.pendingConnects.delete(configPath);
      render();
    }
  }

  async function handleDisconnect(sessionId) {
    // Fenced single-flight disconnect (K-34)
    if (!sessionId || state.pendingDisconnects.has(sessionId)) return;
    state.pendingDisconnects.add(sessionId);
    render();
    try {
      await ipc.disconnectSession(sessionId);
    } catch (err) {
      state.pendingDisconnects.delete(sessionId);
      showError(err);
      render();
    }
  }

  async function handleCancelAttempt(configPath) {
    if (!configPath) return;
    try {
      await ipc.cancelAttempt(configPath);
    } catch (err) {
      showError(err);
    }
  }

  async function handleToggleFavorite(profileName) {
    try {
      await ipc.toggleFavorite(profileName);
    } catch (err) {
      showError(err);
    }
  }

  async function handlePickAndPreviewOvpn(returnToSubview = null) {
    try {
      const path = await ipc.pickOvpnFile();
      if (!path) return;
      await handlePreviewOvpnPath(path, returnToSubview);
    } catch (err) {
      showError(err);
    }
  }

  async function handlePreviewOvpnPath(path, returnToSubview = null) {
    if (!path) return;
    try {
      const preview = await ipc.previewOvpnFile(path);
      state.importDraft.loadPreview(path, preview);
      state.prevSubview = returnToSubview;
      state.subview = "import";
      render();
      $("import-name-input")?.focus();
    } catch (err) {
      // Invalid / ExternalFileRefs file must NOT disturb running sessions or existing list (K-14)
      showError(err);
    }
  }

  async function handleImportSubmit(event) {
    event.preventDefault();
    if (!state.importDraft.active || !state.importDraft.path) return;
    const lang = getLang();
    const name = ($("import-name-input")?.value || "").trim();
    state.importDraft.name = name;
    state.importDraft.favorite = Boolean($("import-favorite")?.checked);

    if (!name) {
      state.importDraft.error = t(lang, "importNameRequired");
      renderImport();
      $("import-name-input")?.focus();
      return;
    }

    const draftPath = state.importDraft.path;
    const favorite = state.importDraft.favorite;
    const stillImporting = () => state.subview === "import" && state.importDraft.active
      && state.importDraft.path === draftPath;
    try {
      await ipc.importProfile({ name, path: draftPath, sites: state.importDraft.sites });
      if (favorite) {
        try {
          await ipc.toggleFavorite(name);
        } catch {
          // Non-fatal if favorite toggle fails after import
        }
      }
      if (stillImporting()) {
        state.importDraft.reset();
        state.subview = state.prevSubview === "manage" ? "manage" : null;
        render();
      }
      await handleRefreshSnapshot();
    } catch (err) {
      if (stillImporting()) {
        state.importDraft.error = err;
        renderImport();
      } else {
        await handleRefreshSnapshot();
      }
    }
  }

  async function handleLoginSubmit(event) {
    event.preventDefault();
    const existing = loginWatch();
    if (existing) {
      if (existing.phase === "retry") await restartAfterRejection(existing);
      return;
    }
    const prompt = (state.snapshot?.auth_prompts || []).find(
      (p) => p.session_id === state.activeAuthSessionId && p.step === "login"
    );
    if (!prompt) return;

    const flightKey = `${prompt.session_id}:${prompt.round}`;
    if (state.inFlightAuthKey === flightKey) return; // Enter submits at most once (K-11)
    state.inFlightAuthKey = flightKey;
    clearIncompleteAuth();

    const username = ($("auth-username")?.value || "").trim();
    const password = $("auth-password")?.value || "";
    const remember = Boolean($("auth-remember")?.checked);

    state.loginDrafts.set(prompt.session_id, {
      username,
      remember,
      lastErrorKey: null,
    });

    const fields = buildLoginSubmitFields(prompt, { username, password });

    const empty = Object.entries(fields).find(([, value]) => value === "");
    if (empty) {
      const field = $(empty[0] === "username" ? "auth-username" : "auth-password");
      incompleteAuthKeys.add(incompleteKey(prompt));
      setText($("auth-error-text"), t(getLang(), "authFillFields"));
      setVisible($("auth-error-callout"), true);
      field?.focus();
      state.inFlightAuthKey = null; return;
    }
    // Clear password input immediately before awaiting IPC (U-12)
    clearSecretInputs();
    const watch = beginAuthWatch("login", prompt);
    if (!watch) { state.inFlightAuthKey = null; return; }
    render();

    try {
      await ipc.submitAuth({
        sessionId: prompt.session_id,
        round: prompt.round,
        fields,
        remember,
      });
    } catch (err) {
      if (watch?.canceled) return;
      stopAuthWatch(watch);
      render();
      showError(err);
    } finally {
      state.inFlightAuthKey = null;
    }
  }

  async function handleUseSavedCredential() {
    const prompt = (state.snapshot?.auth_prompts || []).find(
      (p) => p.session_id === state.activeAuthSessionId && p.step === "login"
    );
    if (!prompt || !prompt.can_use_saved_unbound || loginWatch()) return;

    const flightKey = `saved:${prompt.session_id}:${prompt.round}`;
    if (state.inFlightAuthKey === flightKey) return;
    state.inFlightAuthKey = flightKey;
    clearIncompleteAuth();

    const draft = state.loginDrafts.get(prompt.session_id);
    const remEl = $("auth-remember");
    const remember = remEl ? Boolean(remEl.checked) : Boolean(draft?.remember);

    clearSecretInputs();
    const watch = beginAuthWatch("login", prompt);
    if (!watch) { state.inFlightAuthKey = null; return; }
    render();
    try {
      await ipc.useSavedCredential(prompt.session_id, prompt.round, remember);
    } catch (err) {
      if (watch?.canceled) return;
      stopAuthWatch(watch);
      render();
      showError(err);
    } finally {
      state.inFlightAuthKey = null;
    }
  }

  async function handleTypedSubmit(event) {
    event.preventDefault();
    const prompt = (state.snapshot?.auth_prompts || []).find(
      (p) => p.session_id === state.activeAuthSessionId && p.step === "typed"
    );
    if (!prompt) return;
    const slots = Array.isArray(prompt.slots) ? prompt.slots : [];
    if (slots.length === 0) return;

    const flightKey = `typed:${prompt.session_id}:${prompt.round}`;
    if (state.inFlightAuthKey === flightKey) return;
    state.inFlightAuthKey = flightKey;
    clearIncompleteAuth();

    const fields = {};
    const inputs = Array.from($("auth-typed-fields")?.querySelectorAll("input") || []);
    for (const slot of slots) {
      const inp = inputs.find((i) => i.dataset?.slotName === slot.name);
      fields[slot.name] = inp ? inp.value : "";
    }

    const empty = inputs.find((input) => !input.value);
    if (empty) {
      incompleteAuthKeys.add(incompleteKey(prompt));
      setText($("auth-typed-error-text"), t(getLang(), "authFillFields"));
      setVisible($("auth-typed-error-callout"), true);
      empty.focus();
      state.inFlightAuthKey = null;
      return;
    }
    clearSecretInputs();

    try {
      await ipc.submitAuth({
        sessionId: prompt.session_id,
        round: prompt.round,
        fields,
        remember: false,
      });
    } catch (err) {
      showError(err);
    } finally {
      state.inFlightAuthKey = null;
    }
  }

  async function handleOtpSubmit(event) {
    state.otpCancelError = null;
    event.preventDefault();
    const existing = otpWatch();
    if (existing) {
      if (existing.phase === "retry") await restartAfterRejection(existing);
      return;
    }
    const lang = getLang();
    if (!state.otpState.canSubmit()) {
      setOtpError(t(lang, "otpIncompleteHint"));
      if (state.otpState.mode === "boxes") {
        const firstEmpty = state.otpState.boxes.findIndex((c) => !c);
        focusOtpInput(firstEmpty >= 0 ? firstEmpty : 0);
      } else {
        focusOtpInput(0);
      }
      return;
    }

    const binding = state.otpState.binding;
    if (!binding) return;
    const flightKey = `otp:${binding.sessionId}:${binding.round}`;
    if (state.inFlightAuthKey === flightKey) return;
    state.inFlightAuthKey = flightKey;
    clearIncompleteAuth();

    const prompt =
      (state.snapshot?.auth_prompts || []).find(
        (p) => p.session_id === binding.sessionId && p.round === binding.round && p.step === "otp"
      ) || state.activeOtpPrompt;

    // Preserves leading zeros verbatim without truncation (K-12, P-10)
    const code = state.otpState.getValue();
    const fields = buildOtpSubmitFields(prompt, code);
    clearSecretInputs();
    setOtpError("");
    const watch = beginAuthWatch("otp", prompt);
    if (!watch) { state.inFlightAuthKey = null; return; }
    syncOtpBusyUi();

    try {
      await ipc.submitAuth({
        sessionId: binding.sessionId,
        round: binding.round,
        fields,
        remember: false,
      });
      if (!otpWatch()) render();
    } catch (err) {
      if (watch?.canceled) return;
      stopAuthWatch(watch);
      render();
      if (dialogs.otp.isOpen()) {
        state.otpCancelError = err;
        setOtpError(formatApiError(err, getLang()));
        focusOtpInput();
      } else {
        showError(err);
      }
    } finally {
      state.inFlightAuthKey = null;
    }
  }

  async function handleOtpChangeSavedPassword() {
    if (state.otpChangePasswordBusy || state.snapshot?.readonly) return;
    const prompt = state.activeOtpPrompt;
    const session = (state.snapshot?.sessions || []).find(
      (s) => s.session_id === prompt?.session_id
    );
    const profile = findProfileForSession(session);
    const configPath = session?.config_path || profile?.path;
    if (!configPath || !profile?.saved) return;

    const startSessionId = prompt.session_id;
    const startSubview = state.subview;
    const userMovedOn = () =>
      state.subview !== startSubview ||
      (dialogs.otp.isOpen() &&
        state.activeOtpPrompt &&
        state.activeOtpPrompt.session_id !== startSessionId);

    state.otpChangePasswordBusy = true;
    applyReadonlyButton($("btn-otp-edit-password"), true, getLang());
    try {
      await ipc.cancelAttempt(configPath);
      const deadline = Date.now() + state.otpEditWaitMs;
      let latest = await ipc.getSnapshot();
      if (latest) applySnapshot(latest);
      while (Date.now() < deadline) {
        if (userMovedOn()) return;
        const current = (state.snapshot?.profiles || []).find((p) => p.path === configPath);
        if (!current || !credentialsBusy(current)) break;
        await new Promise((resolve) => setTimeout(resolve, 50));
        if (userMovedOn()) return;
        latest = await ipc.getSnapshot();
        if (latest) applySnapshot(latest);
      }
      if (userMovedOn()) return;
      const readyProfile = (state.snapshot?.profiles || []).find((p) => p.path === configPath);
      if (readyProfile && !credentialsBusy(readyProfile)) {
        if (dialogs.otp.isOpen()) closeOtp();
        state.detailProfilePath = configPath;
        state.prevSubview = null;
        openEditCredentials();
      } else {
        if (dialogs.otp.isOpen()) closeOtp();
        showError({ code: "Unavailable", details: [] });
      }
    } catch (err) {
      state.otpCancelError = err;
      setOtpError(formatApiError(err, getLang()));
    } finally {
      state.otpChangePasswordBusy = false;
      applyReadonlyButton($("btn-otp-edit-password"), Boolean(state.snapshot?.readonly), getLang());
    }
  }

  async function handleSaveSettingsPatch(patch) {
    if (!state.snapshot) return;
    setVisible($("settings-error-callout"), false);
    const next = {
      ...state.snapshot.settings,
      ...patch,
    };
    try {
      await ipc.saveSettings(next);
    } catch (err) {
      showError(err);
      renderSettings();
    }
  }

  async function handleToggleAutostart(enabled) {
    const sw = $("setting-autostart");
    state.autostartPending = true;
    setVisible($("settings-error-callout"), false);
    if (sw) sw.disabled = true;
    try {
      await ipc.setAutostart(enabled);
    } catch (err) {
      // Roll back toggle and display error callout (U-24, K-09)
      if (sw) sw.checked = !enabled;
      setVisible($("settings-error-callout"), true);
      setText($("settings-error-text"), `${t(getLang(), "autostartFailed")} (${formatApiError(err, getLang())})`);
    } finally {
      state.autostartPending = false;
      if (sw) sw.disabled = Boolean(state.snapshot?.readonly);
    }
  }

  async function handleRefreshSnapshot(forceDaemon = false) {
    try {
      const snap = forceDaemon ? await ipc.refreshSnapshot() : await ipc.getSnapshot();
      applySnapshot(snap);
      const tick = await ipc.getTelemetryWindows();
      applyTelemetryTick(tick);
    } catch (err) {
      showError(err);
    }
  }

  let editSaving = false;
  let editGeneration = 0;
  let editOriginalUsername = "";
  function credentialsBusy(profile) {
    const snap = state.snapshot;
    return (
      (snap?.attempts || []).some((a) => a.config_path === profile.path) ||
      (snap?.sessions || []).some((s) =>
        findProfileForSession(s)?.path === profile.path &&
        ["connecting", "waiting", "reconnecting"].includes(s.phase)
      ) ||
      snap?.pending_keyring_save === profile.name
    );
  }
  function updateEditSave() {
    const button = $("btn-edit-save");
    const profile = (state.snapshot?.profiles || []).find(
      (p) => p.path === state.detailProfilePath
    );
    if (button) {
      button.disabled = Boolean(
        editSaving || !profile || credentialsBusy(profile) || state.snapshot?.readonly ||
        !$("edit-username")?.value.trim() ||
        (!$("edit-password")?.value &&
          (!profile.saved || $("edit-username")?.value.trim() === editOriginalUsername))
      );
    }
  }
  function openEditCredentials() {
    const profile = (state.snapshot?.profiles || []).find(p => p.path === state.detailProfilePath);
    if (!profile || credentialsBusy(profile) || state.snapshot.readonly) return;
    clearSecretInputs();
    editGeneration += 1;
    editOriginalUsername = profile.username || "";
    $("edit-username").value = editOriginalUsername;
    $("edit-password").placeholder = profile.saved ? t(getLang(), "keepPassword") : "";
    for (const [id, key] of Object.entries({
      "edit-heading": "editCredentialsTitle",
      "edit-username-label": "usernameLabel",
      "edit-password-label": "passwordLabel",
      "btn-edit-cancel": "cancel",
      "btn-edit-save": "saveCredentialsLabel",
    })) {
      setText($(id), t(getLang(), key));
    }
    setText($("edit-profile-name"), profile.name);
    setText($("edit-server"), [profile.server, profile.protocol?.toUpperCase()].filter(Boolean).join(" · ") || "—");
    setVisible($("edit-error"), false);
    state.subview = "editCredentials";
    render();
    $(editOriginalUsername ? "edit-password" : "edit-username").focus();
  }
  function navigateBack() {
    if (dialogs.otp.isOpen() && otpWatch()) { dismissOtp(); return; }
    if (state.subview === "sites") {
      if (state.sites?.busy) return;
      state.subview = state.sites?.origin || null;
      state.sites = null;
      if ($("sites-input")) $("sites-input").value = "";
      render();
      return;
    }
    if (state.subview === "editCredentials") {
      clearSecretInputs();
      state.subview = "detail";
      render();
      return;
    }
    if (state.subview === "import") {
      cancelImportDraft();
      return;
    }
    if (state.subview === "auth") {
      const watch = loginWatch();
      const prompt = (state.snapshot?.auth_prompts || []).find(
        (p) => p.session_id === state.activeAuthSessionId
      );
      if (prompt) {
        state.dismissedPromptKeys.add(`${prompt.step}:${prompt.session_id}:${prompt.round}`);
      }
      if (watch) state.dismissedPromptKeys.add(`${watch.step}:${watch.sessionId}:${watch.round}`);
      clearSecretInputs();
      state.subview = null;
      state.activeAuthSessionId = null;
      cancelAuthWatch(watch);
      render();
      return;
    }
    if (state.subview === "detail" && state.prevSubview === "manage") {
      state.subview = "manage";
      render();
      return;
    }
    if (state.subview === "help" && state.prevSubview === "settings") {
      state.subview = "settings";
      render();
      return;
    }
    state.subview = null;
    state.prevSubview = null;
    render();
  }

  // ── Wire DOM Event Listeners ───────────────────────────────────────────
  function wireListeners() {
    $("btn-detail-sites")?.addEventListener("click", () => openSites("detail"));
    $("btn-import-sites")?.addEventListener("click", () => openSites("import"));
    $("btn-sites-back")?.addEventListener("click", navigateBack);
    $("btn-sites-cancel")?.addEventListener("click", navigateBack);
    $("btn-sites-add")?.addEventListener("click", () => changeSites({ paste: $("sites-input")?.value || "" }));
    $("sites-input")?.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.isComposing && !state.isComposing) { e.preventDefault(); changeSites({ paste: e.currentTarget.value }); } });
    $("sites-input")?.addEventListener("input", renderSites);
    $("sites-input")?.addEventListener("paste", (e) => { const paste = e.clipboardData?.getData("text"); if (paste) { e.preventDefault(); changeSites({ paste }); } });
    $("sites-search")?.addEventListener("input", (e) => {
      if (!state.sites) return;
      state.sites.query = e.currentTarget.value;
      renderSites();
      if ($("sites-scroll")) $("sites-scroll").scrollTop = 0;
    });
    $("btn-sites-merge")?.addEventListener("click", () => changeSites({ merge: state.sites?.list.merges?.[0]?.parent }));
    $("btn-sites-save")?.addEventListener("click", saveSites);
    $("btn-sites-reconnect")?.addEventListener("click", reconnectSites);
    // Top bar AppPanel menu
    $("btn-app-menu")?.addEventListener("click", (e) => {
      dialogs.appPanel.open(e.currentTarget);
    });

    // Footer buttons
    $("btn-foot-manage")?.addEventListener("click", () => {
      state.prevSubview = null;
      state.subview = "manage";
      render();
    });
    $("btn-foot-logs")?.addEventListener("click", () => {
      ipc.openLogWindow().catch(showError);
    });

    // AppPanel items
    $("menu-add-profile")?.addEventListener("click", () => {
      dialogs.appPanel.close();
      handlePickAndPreviewOvpn(state.subview);
    });
    $("menu-manage")?.addEventListener("click", () => {
      dialogs.appPanel.close();
      state.prevSubview = null;
      state.subview = "manage";
      render();
    });
    $("menu-refresh")?.addEventListener("click", () => {
      dialogs.appPanel.close();
      handleRefreshSnapshot(true);
    });
    $("menu-logs")?.addEventListener("click", () => {
      dialogs.appPanel.close();
      ipc.openLogWindow().catch(showError);
    });
    $("menu-settings")?.addEventListener("click", () => {
      dialogs.appPanel.close();
      state.prevSubview = null;
      state.subview = "settings";
      render();
    });
    $("menu-help")?.addEventListener("click", () => {
      dialogs.appPanel.close();
      state.prevSubview = null;
      state.subview = "help";
      render();
    });
    $("menu-quit")?.addEventListener("click", () => {
      dialogs.appPanel.close();
      const pendingAttempts = state.snapshot?.attempts || [];
      if (pendingAttempts.length > 0) {
        dialogs.quit.open();
      } else {
        ipc.confirmQuitDecision(true).catch(showError);
      }
    });

    // Hero buttons
    $("btn-hero-disconnect")?.addEventListener("click", (e) => {
      const { action, target } = e.currentTarget.dataset;
      if (action === "cancel") handleCancelAttempt(target);
      else if (action === "disconnect") handleDisconnect(target);
    });
    $("btn-connect-more")?.addEventListener("click", () => {
      ipc.setListBrowseMode(true).catch(showError);
    });

    // List buttons & search
    $("btn-back-hero")?.addEventListener("click", () => {
      ipc.setListBrowseMode(false).catch(showError);
    });
    $("btn-empty-pick")?.addEventListener("click", () => {
      handlePickAndPreviewOvpn(null);
    });

    $("list-search-input")?.addEventListener("input", (e) => {
      state.listSearchQuery = e.target.value;
      renderFilteredProfileRows();
    });
    $("list-search-clear")?.addEventListener("click", () => {
      state.listSearchQuery = "";
      const input = $("list-search-input");
      if (input) {
        input.value = "";
        input.focus();
      }
      renderFilteredProfileRows();
    });

    // Manage search & buttons
    $("manage-search-input")?.addEventListener("input", (e) => {
      state.manageSearchQuery = e.target.value;
      renderManage();
    });
    $("manage-search-clear")?.addEventListener("click", () => {
      state.manageSearchQuery = "";
      const input = $("manage-search-input");
      if (input) {
        input.value = "";
        input.focus();
      }
      renderManage();
    });
    $("btn-manage-add")?.addEventListener("click", () => {
      handlePickAndPreviewOvpn("manage");
    });
    $("btn-manage-refresh")?.addEventListener("click", () => {
      handleRefreshSnapshot(true);
    });

    // Back buttons (all focusable & respond to Esc — K-40)
    for (const id of [
      "btn-auth-back",
      "btn-manage-back",
      "btn-detail-back",
      "btn-edit-back",
      "btn-import-back",
      "btn-settings-back",
      "btn-help-back",
    ]) {
      $(id)?.addEventListener("click", navigateBack);
    }

    // Detail buttons
    $("btn-detail-edit")?.addEventListener("click", openEditCredentials);
    for (const id of ["btn-edit-cancel"]) {
      $(id)?.addEventListener("click", navigateBack);
    }
    for (const id of ["edit-username", "edit-password"]) {
      $(id)?.addEventListener("input", updateEditSave);
    }
    $("btn-edit-eye")?.addEventListener("click", () => {
      const input = $("edit-password");
      input.type = input.type === "password" ? "text" : "password";
      $("btn-edit-eye").setAttribute("aria-pressed", String(input.type === "text"));
      $("btn-edit-eye").setAttribute("aria-label", t(getLang(), input.type === "text" ? "aria.hidePassword" : "aria.showPassword"));
      setVisible($("edit-eye-open"), input.type === "password");
      setVisible($("edit-eye-off"), input.type === "text");
    });
    $("edit-credentials-form")?.addEventListener("submit", async e => {
      e.preventDefault();
      updateEditSave();
      if ($("btn-edit-save").disabled || state.isComposing) return;
      editSaving = true;
      updateEditSave();
      const path = state.detailProfilePath;
      const generation = editGeneration;
      const stillEditing = () => state.subview === "editCredentials"
        && state.detailProfilePath === path && editGeneration === generation;
      try {
        await ipc.saveCredentials(path, $("edit-username").value.trim(), $("edit-password").value || null);
        if (stillEditing()) {
          clearSecretInputs();
          state.subview = "detail";
        }
        applySnapshot(await ipc.getSnapshot());
      } catch (error) {
        if (stillEditing()) {
          setText($("edit-error-text"), formatApiError(error, getLang()));
          setVisible($("edit-error"), true);
        } else {
          try {
            applySnapshot(await ipc.getSnapshot());
          } catch { /* Snapshot giữ trạng thái hiện có nếu chưa đọc lại được. */ }
        }
      } finally {
        editSaving = false;
        updateEditSave();
      }
    });
    $("btn-detail-star")?.addEventListener("click", () => {
      const p = (state.snapshot?.profiles || []).find((x) => x.path === state.detailProfilePath);
      if (p) handleToggleFavorite(p.name);
    });
    $("btn-detail-forget")?.addEventListener("click", (e) => {
      const p = (state.snapshot?.profiles || []).find((x) => x.path === state.detailProfilePath);
      if (!p) return;
      state.pendingForgetProfileName = p.name;
      setText($("forget-profile-name"), p.name);
      setText($("forget-username"), p.username || "");
      dialogs.forget.open(e.currentTarget);
    });
    $("btn-detail-delete")?.addEventListener("click", (e) => {
      const p = (state.snapshot?.profiles || []).find((x) => x.path === state.detailProfilePath);
      if (!p) return;
      state.pendingDeletePath = p.path;
      setText($("delete-profile-name"), p.name);
      setText($("delete-profile-server"), p.server || "");
      dialogs.del.open(e.currentTarget);
    });
    $("btn-detail-action")?.addEventListener("click", () => {
      const p = (state.snapshot?.profiles || []).find((x) => x.path === state.detailProfilePath);
      if (!p) return;
      const active = (state.snapshot?.sessions || []).find((s) => findProfileForSession(s)?.path === p.path);
      if (active && findPendingPrompt(state.snapshot, active)) openAuthForSession(active.session_id);
      else if (active) handleDisconnect(active.session_id);
      else if (findUnknownAttempt(state.snapshot, p.path)) handleCancelAttempt(p.path);
      else handleConnect(p.path);
    });

    // Auth Login, Typed, & Web Auth
    $("auth-login-form")?.addEventListener("submit", handleLoginSubmit);
    $("auth-typed-form")?.addEventListener("submit", handleTypedSubmit);
    $("btn-auth-use-saved")?.addEventListener("click", handleUseSavedCredential);
    $("btn-auth-keyring-once")?.addEventListener("click", async () => {
      const prompt = (state.snapshot?.auth_prompts || []).find(
        (p) => p.session_id === state.activeAuthSessionId && p.step === "login"
      );
      const session = (state.snapshot?.sessions || []).find(
        (s) => s.session_id === state.activeAuthSessionId
      );
      const profile = findProfileForSession(session);
      const name = resolveKeyringProfileName(
        state.snapshot,
        prompt?.keyring_locked_profile || session?.config_name || profile?.name
      );
      if (!name) return;
      try {
        await ipc.useCredentialsOnce(name);
      } catch (err) {
        showError(err);
      }
    });
    $("auth-password")?.addEventListener("input", clearIncompleteAuth);
    $("auth-username")?.addEventListener("input", (e) => {
      clearIncompleteAuth();
      if (!state.activeAuthSessionId) return;
      const prev = state.loginDrafts.get(state.activeAuthSessionId) || {
        username: "",
        remember: false,
        lastErrorKey: null,
      };
      prev.username = e.target.value;
      state.loginDrafts.set(state.activeAuthSessionId, prev);
    });
    $("auth-remember")?.addEventListener("change", (e) => {
      if (!state.activeAuthSessionId) return;
      const prev = state.loginDrafts.get(state.activeAuthSessionId) || {
        username: "",
        remember: false,
        lastErrorKey: null,
      };
      prev.remember = Boolean(e.target.checked);
      state.loginDrafts.set(state.activeAuthSessionId, prev);
    });
    $("btn-toggle-password")?.addEventListener("click", (e) => {
      const pw = $("auth-password");
      if (!pw) return;
      const show = pw.type === "password";
      pw.type = show ? "text" : "password";
      e.currentTarget.setAttribute("aria-pressed", show ? "true" : "false");
      e.currentTarget.setAttribute(
        "aria-label",
        t(getLang(), show ? "aria.hidePassword" : "aria.showPassword")
      );
      setVisible($("icon-eye-open"), !show);
      setVisible($("icon-eye-off"), show);
    });
    const cancelActiveAuth = () => {
      const prompt = (state.snapshot?.auth_prompts || []).find(
        (p) => p.session_id === state.activeAuthSessionId
      );
      const session = (state.snapshot?.sessions || []).find(
        (s) => s.session_id === state.activeAuthSessionId
      );
      if (loginWatch()) {
        navigateBack();
        return;
      }
      clearSecretInputs();
      if (session?.config_path) {
        const attempt = (state.snapshot?.attempts || []).find((a) => a.config_path === session.config_path);
        if (prompt) state.dismissedPromptKeys.add(`${prompt.step}:${prompt.session_id}:${prompt.round}`);
        state.subview = null;
        if (attempt) handleCancelAttempt(attempt.config_path);
      }
      state.subview = null;
      render();
    };
    $("btn-auth-cancel")?.addEventListener("click", cancelActiveAuth);
    $("btn-auth-typed-cancel")?.addEventListener("click", cancelActiveAuth);
    $("btn-auth-web-cancel")?.addEventListener("click", navigateBack);
    $("btn-auth-web-open")?.addEventListener("click", () => {
      const prompt = (state.snapshot?.auth_prompts || []).find(
        (p) => p.session_id === state.activeAuthSessionId && p.step === "web"
      );
      if (prompt) openPromptWebAuth(prompt).catch(showError);
    });

    // OTP Modal 6-box & auto-expand flex behavior (K-12, P-10)
    const otpBoxes = Array.from($("otp-boxes")?.querySelectorAll(".otp-box") || []);
    otpBoxes.forEach((box, idx) => {
      box.addEventListener("input", (e) => {
        state.otpCancelError = null;
        setOtpError("");
        const val = e.target.value;
        if (val.length > 1) {
          const res = state.otpState.handlePaste(val, idx);
          syncOtpDomFromState();
          if (res.switchedToFlex) focusOtpInput(0);
          else focusOtpInput(res.nextFocusIndex);
          return;
        }
        state.otpState.setBoxChar(idx, val);
        if (val.length === 1 && idx < 5) {
          otpBoxes[idx + 1]?.focus();
        }
      });

      box.addEventListener("paste", (e) => {
        e.preventDefault();
        state.otpCancelError = null;
        setOtpError("");
        const text = e.clipboardData?.getData("text") || "";
        const res = state.otpState.handlePaste(text, idx);
        syncOtpDomFromState();
        if (res.switchedToFlex) focusOtpInput(0);
        else focusOtpInput(res.nextFocusIndex);
      });

      box.addEventListener("keydown", (e) => {
        if (e.key === "Backspace" && !box.value && idx > 0) {
          state.otpState.setBoxChar(idx - 1, "");
          otpBoxes[idx - 1].value = "";
          otpBoxes[idx - 1].focus();
        } else if (e.key === "ArrowLeft" && idx > 0) {
          otpBoxes[idx - 1].focus();
        } else if (e.key === "ArrowRight" && idx < 5) {
          otpBoxes[idx + 1].focus();
        }
      });
    });

    $("otp-flex-input")?.addEventListener("input", (e) => {
      state.otpCancelError = null;
      setOtpError("");
      state.otpState.setFlexValue(e.target.value);
    });
    $("btn-otp-mode-switch")?.addEventListener("click", () => {
      state.otpCancelError = null;
      setOtpError("");
      if (state.otpState.mode === "boxes") state.otpState.switchToFlex();
      else state.otpState.switchToBoxes();
      syncOtpDomFromState();
      focusOtpInput(0);
    });
    $("otp-form")?.addEventListener("submit", handleOtpSubmit);
    $("btn-otp-edit-password")?.addEventListener("click", handleOtpChangeSavedPassword);
    $("btn-otp-close")?.addEventListener("click", dismissOtp);
    $("btn-otp-cancel")?.addEventListener("click", dismissOtp);

    // Keyring Locked Modal (K-13: post-CONNECTED pending_keyring_save + legacy fixture)
    $("btn-keyring-close")?.addEventListener("click", () => dialogs.keyring.close());
    $("btn-keyring-retry")?.addEventListener("click", async () => {
      const name = state.activeKeyringTarget?.profileName;
      if (!name) return;
      try {
        await ipc.retryKeyringSave(name);
        dialogs.keyring.close();
      } catch (err) {
        showError(err);
      }
    });
    $("btn-keyring-once")?.addEventListener("click", async () => {
      const name = state.activeKeyringTarget?.profileName;
      if (!name) return;
      try {
        await ipc.useCredentialsOnce(name);
        dialogs.keyring.close();
      } catch (err) {
        showError(err);
      }
    });

    // Delete & Forget & Quit Modals
    $("btn-delete-close")?.addEventListener("click", () => dialogs.del.close());
    $("btn-delete-cancel")?.addEventListener("click", () => dialogs.del.close());
    $("btn-delete-confirm")?.addEventListener("click", async () => {
      const path = state.pendingDeletePath;
      if (!path) return;
      try {
        await ipc.deleteProfile(path);
        if (state.pendingDeletePath !== path || !dialogs.del.isOpen()) {
          await handleRefreshSnapshot();
          return;
        }
        dialogs.del.close();
        state.subview = state.prevSubview === "manage" ? "manage" : null;
        render();
      } catch (err) {
        if (state.pendingDeletePath !== path || !dialogs.del.isOpen()) {
          await handleRefreshSnapshot();
          return;
        }
        dialogs.del.close();
        showError(err);
      }
    });

    $("btn-forget-close")?.addEventListener("click", () => dialogs.forget.close());
    $("btn-forget-cancel")?.addEventListener("click", () => dialogs.forget.close());
    $("btn-forget-confirm")?.addEventListener("click", async () => {
      const name = state.pendingForgetProfileName;
      if (!name) return;
      try {
        await ipc.forgetCredentials(name);
        if (state.pendingForgetProfileName !== name || !dialogs.forget.isOpen()) {
          await handleRefreshSnapshot();
          return;
        }
        dialogs.forget.close();
      } catch (err) {
        if (state.pendingForgetProfileName !== name || !dialogs.forget.isOpen()) {
          await handleRefreshSnapshot();
          return;
        }
        dialogs.forget.close();
        showError(err);
      }
    });

    $("btn-quit-close")?.addEventListener("click", () => {
      dialogs.quit.close();
      ipc.confirmQuitDecision(false).catch(() => {});
    });
    $("btn-quit-stay")?.addEventListener("click", () => {
      dialogs.quit.close();
      ipc.confirmQuitDecision(false).catch(() => {});
    });
    $("btn-quit-confirm")?.addEventListener("click", () => {
      dialogs.quit.close();
      ipc.confirmQuitDecision(true).catch(showError);
    });

    // Import form (K-14)
    $("import-name-input")?.addEventListener("input", (e) => { state.importDraft.name = e.currentTarget.value; });
    $("import-favorite")?.addEventListener("change", (e) => { state.importDraft.favorite = e.currentTarget.checked; });
    $("import-form")?.addEventListener("submit", handleImportSubmit);
    $("btn-import-cancel")?.addEventListener("click", cancelImportDraft);

    // Settings (EXACTLY 4 OPTIONS — K-09)
    $("setting-theme")?.addEventListener("change", (e) => {
      handleSaveSettingsPatch({ theme: e.target.value });
    });
    $("setting-lang")?.addEventListener("change", (e) => {
      handleSaveSettingsPatch({ language: e.target.value });
    });
    $("setting-autostart")?.addEventListener("change", (e) => {
      handleToggleAutostart(Boolean(e.target.checked));
    });
    $("setting-tray")?.addEventListener("change", (e) => {
      handleSaveSettingsPatch({ minimize_to_tray: Boolean(e.target.checked) });
    });
    $("btn-settings-help")?.addEventListener("click", () => {
      state.prevSubview = "settings";
      state.subview = "help";
      render();
    });

    // Help "Mã nguồn" external HTTPS button (K-15)
    $("btn-help-source")?.addEventListener("click", () => {
      ipc.openExternalHttps(SOURCE_REPO_URL).catch(showError);
    });

    // HTML5 Drag & Drop visual cue for .ovpn
    const shell = $("app-shell");
    const dropzone = $("empty-dropzone");
    if (shell) {
      shell.addEventListener("dragover", (e) => {
        e.preventDefault();
        dropzone?.classList.add("is-dragover");
      });
      shell.addEventListener("dragleave", () => {
        dropzone?.classList.remove("is-dragover");
      });
      shell.addEventListener("drop", (e) => {
        e.preventDefault();
        dropzone?.classList.remove("is-dragover");
        if (state.snapshot?.readonly) return;
        const file = e.dataTransfer?.files?.[0];
        if (file?.path && file.path.toLowerCase().endsWith(".ovpn")) {
          handlePreviewOvpnPath(file.path, state.subview);
        }
      });
    }

    // Keyboard shortcuts & Esc Back navigation (K-40)
    rootDoc.addEventListener("keydown", (e) => {
      if (state.isComposing || e.isComposing) return;
      const anyModalOpen = Object.values(dialogs).some((d) => d.isOpen());
      if (e.key === "Escape" && !anyModalOpen && state.subview !== null) {
        e.preventDefault();
        navigateBack();
        return;
      }
      if ((e.ctrlKey || e.metaKey) && !e.altKey) {
        const k = e.key.toLowerCase();
        if (k === "i" && !anyModalOpen && !state.snapshot?.readonly) {
          e.preventDefault();
          handlePickAndPreviewOvpn(state.subview);
        } else if (k === "r" && !anyModalOpen) {
          e.preventDefault();
          handleRefreshSnapshot(true);
        } else if (k === "q") {
          e.preventDefault();
          if ((state.snapshot?.attempts || []).length > 0) {
            dialogs.quit.open();
          } else {
            ipc.confirmQuitDecision(true).catch(showError);
          }
        }
      }
    });

    // Visibility changes: pause chart, notify backend, clear secret inputs on hide (K-20, K-31)
    rootDoc.addEventListener("visibilitychange", () => {
      const visible = !rootDoc.hidden;
      ipc.windowSetVisibleState(visible).catch(() => {});
      if (!visible) {
        clearSecretInputs();
        heroChart?.pause();
      } else if (state.subview === null && resolvePrimaryLayout(state.snapshot) === "hero") {
        heroChart?.resume();
      }
    });
  }

  // ── Bootstrap & Event Subscriptions ────────────────────────────────────
  async function init() {
    wireListeners();

    state.unlisteners.push(
      await listenEvent("state_changed", (payload) => {
        if (payload) applySnapshot(payload);
      }),
      await listenEvent("telemetry_tick", (payload) => {
        if (payload) applyTelemetryTick(payload);
      }),
      await listenEvent("theme_or_lang_changed", (settings) => {
        if (settings && state.snapshot) {
          state.snapshot = { ...state.snapshot, settings };
          applyThemeAndLang();
          renderSettings();
        }
      }),
      await listenEvent("clear_secret_inputs", () => {
        clearSecretInputs();
      }),
      await listenEvent("quit_confirm_requested", () => {
        dialogs.quit.open();
      }),
      // Tauri native file drop for .ovpn
      await listenEvent("tauri://drag-drop", (payload) => {
        if (state.snapshot?.readonly) return;
        const paths = payload?.paths || (Array.isArray(payload) ? payload : []);
        const ovpn = paths.find((p) => typeof p === "string" && p.toLowerCase().endsWith(".ovpn"));
        if (ovpn) handlePreviewOvpnPath(ovpn, state.subview);
      })
    );

    // 1-second live uptime tick (only updates textContent, never tears down DOM)
    state.uptimeTimer = setInterval(() => {
      if (rootDoc.hidden || !state.snapshot) return;
      refreshSlowConnect();
      if (state.subview === null && resolvePrimaryLayout(state.snapshot) === "hero") {
        const s = selectHeroSession(state.snapshot);
        if (s) setText($("hero-uptime"), formatUptime(s.session_created));
      } else if (state.subview === null) {
        const wrap = $("list-active-sessions");
        if (!wrap) return;
        for (const s of state.snapshot.sessions || []) {
          const card = Array.from(wrap.children).find((el) => el.dataset?.key === s.session_id);
          if (card) setText(card.querySelector(".js-uptime"), formatUptime(s.session_created));
        }
      }
    }, 1000);

    await handleRefreshSnapshot();
  }

  return {
    state,
    dialogs,
    init,
    wireListeners,
    applySnapshot,
    applyTelemetryTick,
    clearSecretInputs,
    cancelImportDraft,
    openSites,
    changeSites,
    saveSites,
    reconnectSites,
    handlePreviewOvpnPath,
    handleLoginSubmit,
    handleUseSavedCredential,
    handleTypedSubmit,
    handleOtpSubmit,
    navigateBack,
    refreshSlowConnect,
    render,
  };
}

// Auto-boot in browser context only
if (typeof window !== "undefined" && typeof document !== "undefined" && document.getElementById("app-shell")) {
  const controller = createAppController(document);
  controller.init();
}
