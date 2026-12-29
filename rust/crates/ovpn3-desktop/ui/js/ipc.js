// Clean IPC adapter over window.__TAURI__ (ipc-contract.md — 29 commands + 7 events)
// Injectable mock adapter enables pure ESM `node --test` verification without Tauri runtime.

let customAdapter = null;

export function setIpcAdapter(adapter) {
  customAdapter = adapter;
}

function getRuntime() {
  if (customAdapter) return customAdapter;
  const tauri = typeof window !== "undefined" ? window.__TAURI__ : null;
  if (tauri?.core?.invoke && tauri?.event?.listen) {
    return {
      invoke: (cmd, args) => tauri.core.invoke(cmd, args),
      listen: (event, handler) => tauri.event.listen(event, handler),
    };
  }
  return {
    async invoke() {
      throw { code: "Unavailable", details: [] };
    },
    async listen() {
      return () => {};
    },
  };
}

export function normalizeApiError(err) {
  if (err && typeof err === "object" && typeof err.code === "string") {
    return {
      code: err.code,
      details: Array.isArray(err.details) ? err.details : [],
    };
  }
  if (typeof err === "string") {
    try {
      const parsed = JSON.parse(err);
      if (parsed && typeof parsed.code === "string") {
        return {
          code: parsed.code,
          details: Array.isArray(parsed.details) ? parsed.details : [],
        };
      }
    } catch {
      // Fall through to Unknown
    }
  }
  return { code: "Unknown", details: [] };
}

export async function invokeCmd(command, args = {}) {
  try {
    return await getRuntime().invoke(command, args);
  } catch (err) {
    throw normalizeApiError(err);
  }
}

export async function listenEvent(eventName, handler) {
  return getRuntime().listen(eventName, (event) => {
    handler(event?.payload);
  });
}

// ── 26 Main Window Commands (exact camelCase argument keys per ipc-contract.md) ──

export const ipc = {
  saveCredentials: (configPath, username, password) => invokeCmd("save_credentials", { configPath, username, password }),
  getSnapshot: () => invokeCmd("get_snapshot", {}),
  refreshSnapshot: () => invokeCmd("refresh_snapshot", {}),
  getTelemetryWindows: () => invokeCmd("get_telemetry_windows", {}),
  connectProfile: (configPath) => invokeCmd("connect_profile", { configPath }),
  disconnectSession: (sessionId) => invokeCmd("disconnect_session", { sessionId }),
  cancelAttempt: (configPath) => invokeCmd("cancel_attempt", { configPath }),
  submitAuth: ({ sessionId, round, fields, remember }) =>
    invokeCmd("submit_auth", { sessionId, round, fields, remember }),
  useSavedCredential: (sessionPath, round, remember) => {
    if (sessionPath && typeof sessionPath === "object") {
      return invokeCmd("use_saved_credential", {
        sessionPath: sessionPath.sessionPath,
        round: sessionPath.round,
        remember: Boolean(sessionPath.remember),
      });
    }
    return invokeCmd("use_saved_credential", {
      sessionPath,
      round,
      remember: Boolean(remember),
    });
  },
  openWebAuth: (handle) => invokeCmd("open_web_auth", { handle }),
  retryKeyringSave: (profileName) => invokeCmd("retry_keyring_save", { profileName }),
  useCredentialsOnce: (profileName) => invokeCmd("use_credentials_once", { profileName }),
  forgetCredentials: (profileName) => invokeCmd("forget_credentials", { profileName }),
  previewOvpnFile: (path) => invokeCmd("preview_ovpn_file", { path }),
  importProfile: ({ name, path, sites = [] }) => invokeCmd("import_profile", { name, path, sites }),
  getProfileSites: (configPath) => invokeCmd("get_profile_sites", { configPath }),
  evaluateSites: ({ managed = [], fixed = [], paste = "", merge = null, exclude = null }) => invokeCmd("evaluate_sites", { managed, fixed, paste, merge, exclude }),
  saveProfileSites: (configPath, sites) => invokeCmd("save_profile_sites", { configPath, sites }),
  reconnectProfile: (configPath) => invokeCmd("reconnect_profile", { configPath }),
  deleteProfile: (configPath) => invokeCmd("delete_profile", { configPath }),
  toggleFavorite: (profileName) => invokeCmd("toggle_favorite", { profileName }),
  saveSettings: (settings) => invokeCmd("save_settings", { settings }),
  setAutostart: (enabled) => invokeCmd("set_autostart", { enabled }),
  openExternalHttps: (url) => invokeCmd("open_external_https", { url }),
  setListBrowseMode: (enabled) => invokeCmd("set_list_browse_mode", { enabled }),
  confirmQuitDecision: (confirmed) => invokeCmd("confirm_quit_decision", { confirmed }),
  windowSetVisibleState: (visible) => invokeCmd("window_set_visible_state", { visible }),
  resizeMainHeight: (height) => invokeCmd("resize_main_height", { height }),
  openLogWindow: () => invokeCmd("open_log_window", {}),
  pickOvpnFile: () => invokeCmd("pick_ovpn_file", {}),

  // ── 3 LogWindow Commands ──
  getLogs: ({ sessionId = null, redacted = true } = {}) =>
    invokeCmd("get_logs", { sessionId, redacted }),
  exportLogsText: ({ sessionId = null, sequences = [], redacted = true } = {}) =>
    invokeCmd("export_logs_text", { sessionId, sequences, redacted }),
  clearLogs: ({ sessionId = null } = {}) => invokeCmd("clear_logs", { sessionId }),
};

// Shared localStorage theme/lang bridge between main & logs windows (same webview data_directory)
const PREF_KEY = "ovpn3_ui_prefs_v1";

export function persistWindowPrefs({ theme, language, systemTheme }) {
  try {
    if (typeof localStorage === "undefined") return;
    const prev = loadWindowPrefs();
    localStorage.setItem(
      PREF_KEY,
      JSON.stringify({
        theme: theme ?? prev.theme ?? "system",
        language: language ?? prev.language ?? "vi",
        systemTheme: systemTheme ?? prev.systemTheme ?? "dark",
      })
    );
  } catch {
    // Ignore storage unavailability
  }
}

export function loadWindowPrefs() {
  try {
    if (typeof localStorage === "undefined") {
      return { theme: "system", language: "vi", systemTheme: "dark" };
    }
    const raw = localStorage.getItem(PREF_KEY);
    if (!raw) return { theme: "system", language: "vi", systemTheme: "dark" };
    const parsed = JSON.parse(raw);
    return {
      theme: ["system", "dark", "light"].includes(parsed.theme) ? parsed.theme : "system",
      language: parsed.language === "en" ? "en" : "vi",
      systemTheme: parsed.systemTheme === "light" ? "light" : "dark",
    };
  } catch {
    return { theme: "system", language: "vi", systemTheme: "dark" };
  }
}

export function resolveEffectiveTheme(themeSetting, systemTheme = "dark") {
  if (themeSetting === "light") return "light";
  if (themeSetting === "dark") return "dark";
  return systemTheme === "light" ? "light" : "dark";
}
