// Non-destructive targeted DOM helpers, Vietnamese diacritic folding,
// IME-safe <dialog> lifecycle, and flexible 6-box -> free-text OTP controller.

/**
 * Vietnamese diacritic folding (K-10): NFD strip + đ/Đ -> d + lowercase.
 * "Hà Nội" -> "ha noi", "Đà Nẵng" -> "da nang".
 */
export function foldVietnamese(input) {
  if (!input) return "";
  return String(input)
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[đĐ]/g, "d")
    .toLowerCase()
    .trim();
}

export function matchesSearchQuery(text, query) {
  const foldedQuery = foldVietnamese(query);
  if (!foldedQuery) return true;
  return foldVietnamese(text).includes(foldedQuery);
}

/**
 * Targeted text update that avoids touching DOM when unchanged.
 */
export function setText(el, value) {
  if (!el) return;
  const str = value === null || value === undefined ? "" : String(value);
  if (el.textContent !== str) {
    el.textContent = str;
  }
}

export function setVisible(el, visible) {
  if (!el) return;
  el.classList.toggle("hidden", !visible);
}

/**
 * Non-destructive keyed DOM list patcher (U-06, K-18).
 * Reuses existing keyed elements in-place without tearing down active inputs or scroll position.
 */
export function patchKeyedList(container, items, getKey, createEl, updateEl) {
  if (!container) return;
  const existing = new Map();
  for (const child of Array.from(container.children)) {
    const key = child.dataset?.key;
    if (key !== undefined) {
      existing.set(key, child);
    }
  }

  const nextKeys = new Set();
  const orderedNodes = [];
  for (const item of items) {
    const key = String(getKey(item));
    nextKeys.add(key);
    let node = existing.get(key);
    if (!node) {
      node = createEl(item);
      node.dataset.key = key;
    }
    updateEl(node, item);
    orderedNodes.push(node);
  }

  // Remove stale nodes only
  for (const [key, node] of existing.entries()) {
    if (!nextKeys.has(key)) {
      node.remove();
    }
  }

  // Reorder minimally without detaching focused nodes unnecessarily
  for (let i = 0; i < orderedNodes.length; i++) {
    const target = orderedNodes[i];
    const currentAtIndex = container.children[i];
    if (currentAtIndex !== target) {
      container.insertBefore(target, currentAtIndex || null);
    }
  }
}

/**
 * IME-safe <dialog> cancel handler (U-07, K-40):
 * - Prevents Esc `cancel` while IME `isComposing` is active.
 * - Restores focus to opener element on close.
 * - Never sets `closedby`.
 */
export function shouldBlockDialogCancel(event, isComposingState) {
  return Boolean(isComposingState || event?.isComposing);
}

export function createDialogController(dialogEl, { getIsComposing, onCancel, onClose } = {}) {
  if (!dialogEl) {
    return { open() {}, close() {}, isOpen: () => false };
  }
  let opener = null;

  dialogEl.addEventListener("cancel", (event) => {
    if (shouldBlockDialogCancel(event, getIsComposing ? getIsComposing() : false)) {
      event.preventDefault();
      return;
    }
    if (onCancel) {
      const allow = onCancel(event);
      if (allow === false) {
        event.preventDefault();
      }
    }
  });

  dialogEl.addEventListener("close", () => {
    const target = opener;
    opener = null;
    if (onClose) onClose();
    if (target && typeof target.focus === "function" && target.isConnected) {
      target.focus();
    }
  });

  return {
    open(triggerEl) {
      if (!dialogEl.open) {
        opener = triggerEl || (typeof document !== "undefined" ? document.activeElement : null);
        dialogEl.showModal();
      }
    },
    close() {
      if (dialogEl.open) {
        dialogEl.close();
      }
    },
    isOpen() {
      return Boolean(dialogEl.open);
    },
  };
}

/**
 * Pure state machine for the Flexible OTP Modal (K-12, P-10):
 * - Default mode: "boxes" (6 segmented boxes).
 * - Preserves leading zeros verbatim ("001234").
 * - Pasting > 6 chars auto-expands to "flex" single free-text input WITHOUT truncating ("01234567").
 * - Confirm button stays bright, but `canSubmit()` is false until complete (6 chars in boxes mode, >=1 in flex mode).
 */
export class OtpInputState {
  constructor() {
    this.reset();
  }

  reset(binding = null) {
    this.binding = binding; // { sessionId, round }
    this.mode = "boxes"; // "boxes" | "flex"
    this.boxes = ["", "", "", "", "", ""];
    this.flexValue = "";
  }

  getValue() {
    if (this.mode === "flex") {
      return this.flexValue;
    }
    return this.boxes.join("");
  }

  canSubmit() {
    if (this.mode === "flex") {
      return this.flexValue.trim().length > 0;
    }
    return this.boxes.every((ch) => ch.length === 1);
  }

  setBoxChar(index, rawChar) {
    if (index < 0 || index >= 6) return;
    const str = String(rawChar || "").replace(/[\r\n]/g, "");
    if (str.length > 1) {
      this.handlePaste(str, index);
      return;
    }
    this.boxes[index] = str;
  }

  handlePaste(rawText, startIndex = 0) {
    const cleaned = String(rawText || "").replace(/[\r\n\t]/g, "").trim();
    if (!cleaned) return { switchedToFlex: false, nextFocusIndex: startIndex };

    if (cleaned.length > 6 || this.mode === "flex") {
      // Auto-expand to free-text mode without truncating and preserving leading zeros!
      this.mode = "flex";
      this.flexValue = cleaned;
      this.boxes = ["", "", "", "", "", ""];
      return { switchedToFlex: true, nextFocusIndex: -1 };
    }

    // Fill boxes from startIndex (or from 0 if full 6-char paste)
    const offset = cleaned.length === 6 ? 0 : Math.max(0, Math.min(5, startIndex));
    for (let i = 0; i < cleaned.length && offset + i < 6; i++) {
      this.boxes[offset + i] = cleaned[i];
    }
    const nextFocusIndex = Math.min(5, offset + cleaned.length);
    return { switchedToFlex: false, nextFocusIndex };
  }

  setFlexValue(rawText) {
    this.mode = "flex";
    this.flexValue = String(rawText || "").replace(/[\r\n]/g, "");
  }

  switchToFlex() {
    if (this.mode === "flex") return;
    this.flexValue = this.boxes.join("");
    this.boxes = ["", "", "", "", "", ""];
    this.mode = "flex";
  }

  switchToBoxes() {
    if (this.mode === "boxes") return;
    const chars = Array.from(this.flexValue).slice(0, 6);
    this.boxes = ["", "", "", "", "", ""];
    for (let i = 0; i < chars.length; i++) {
      this.boxes[i] = chars[i];
    }
    this.flexValue = "";
    this.mode = "boxes";
  }

  clearSecrets() {
    this.boxes = ["", "", "", "", "", ""];
    this.flexValue = "";
  }
}

/**
 * Isolated Import Draft model (K-14, T-M3-IMPORT-DRAFT-RESET).
 */
export class ImportDraftModel {
  constructor() {
    this.reset();
  }

  loadPreview(path, previewDto) {
    const remotes = Array.isArray(previewDto?.remotes) ? previewDto.remotes : [];
    let server = "—";
    let protocol = "—";
    if (remotes.length > 0) {
      const m = /^(.+?)(?:\s+\(([^)]+)\))?$/.exec(remotes[0]);
      if (m) {
        server = m[1] || "—";
        protocol = m[2] ? m[2].toUpperCase() : "—";
      } else {
        server = remotes[0];
      }
    }
    this.active = true;
    this.path = path;
    this.sites = [];
    this.fixedSites = Array.isArray(previewDto?.sites) ? previewDto.sites : [];
    this.filename = previewDto?.filename || path.split("/").pop() || "";
    this.name = previewDto?.suggested_name || "";
    this.remotes = remotes;
    this.server = server;
    this.protocol = protocol;
    this.authUserPass = Boolean(previewDto?.auth_user_pass);
    this.staticChallenge = Boolean(previewDto?.static_challenge);
    this.favorite = false;
    this.error = null;
  }

  reset() {
    this.active = false;
    this.sites = [];
    this.fixedSites = [];
    this.path = null;
    this.filename = "";
    this.name = "";
    this.remotes = [];
    this.server = "—";
    this.protocol = "—";
    this.authUserPass = false;
    this.staticChallenge = false;
    this.favorite = false;
    this.error = null;
  }
}
