// Fritsch-Carlson Monotone-Cubic 2-Line Hero Canvas Chart (<=30 FPS, 168px)
// & Compact Inline SVG Sparklines (2-5 FPS) — K-19, K-20, U-04

const WINDOW_MS = 60_000;
const HERO_MAX_FPS_INTERVAL_MS = 34; // <= 30 FPS (~29.4 FPS cap)
const SPARKLINE_MIN_INTERVAL_MS = 250; // 2-5 FPS cap (max 4 FPS)

/**
 * Determine whether reduced motion should be active (K-20):
 * Defaults to reduced motion when matchMedia is unavailable or unknown.
 */
export function prefersReducedMotion() {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return true;
  }
  const mq = window.matchMedia("(prefers-reduced-motion: reduce)");
  if (!mq || mq.media === "not all") return true;
  if (mq.matches) return true;
  const noPref = window.matchMedia("(prefers-reduced-motion: no-preference)");
  if (!noPref || !noPref.matches) return true;
  return false;
}

/**
 * Split telemetry points into contiguous non-null segments (never fabricating zeros).
 * Each point is { ts_ms, down_bps, up_bps }.
 */
export function splitSeriesSegments(points, key) {
  const segments = [];
  let current = [];
  for (const pt of points || []) {
    const val = pt ? pt[key] : null;
    if (
      val !== null &&
      val !== undefined &&
      Number.isFinite(val) &&
      Number.isFinite(pt.ts_ms)
    ) {
      current.push({ x: pt.ts_ms, y: Math.max(0, val) });
    } else if (current.length > 0) {
      segments.push(current);
      current = [];
    }
  }
  if (current.length > 0) segments.push(current);
  return segments;
}

/**
 * Compute Fritsch-Carlson monotone-cubic Hermite tangents for sorted points [{x, y}].
 * Guarantees zero overshoot outside [min(y_i, y_{i+1}), max(y_i, y_{i+1})].
 */
export function computeFritschCarlsonTangents(pts) {
  const n = pts.length;
  if (n === 0) return [];
  if (n === 1) return [0];

  const dx = new Array(n - 1);
  const dy = new Array(n - 1);
  const secants = new Array(n - 1);

  for (let i = 0; i < n - 1; i++) {
    dx[i] = pts[i + 1].x - pts[i].x;
    dy[i] = pts[i + 1].y - pts[i].y;
    secants[i] = dx[i] > 0 ? dy[i] / dx[i] : 0;
  }

  const m = new Array(n).fill(0);
  m[0] = secants[0];
  m[n - 1] = secants[n - 2];

  for (let i = 1; i < n - 1; i++) {
    if (secants[i - 1] * secants[i] <= 0) {
      m[i] = 0;
    } else {
      const w1 = 2 * dx[i] + dx[i - 1];
      const w2 = dx[i] + 2 * dx[i - 1];
      m[i] = (w1 + w2) / (w1 / secants[i - 1] + w2 / secants[i]);
    }
  }

  // Fritsch-Carlson monotonicity clamp (alpha^2 + beta^2 <= 9)
  for (let i = 0; i < n - 1; i++) {
    const s = secants[i];
    if (s === 0) {
      m[i] = 0;
      m[i + 1] = 0;
      continue;
    }
    const alpha = m[i] / s;
    const beta = m[i + 1] / s;
    const normSq = alpha * alpha + beta * beta;
    if (normSq > 9) {
      const tau = 3 / Math.sqrt(normSq);
      m[i] = tau * alpha * s;
      m[i + 1] = tau * beta * s;
    }
  }

  return m;
}

/**
 * Convert a monotonic point segment [{x, y}] into cubic Bezier commands:
 * [{ p0, cp1, cp2, p1 }, ...]
 */
export function buildMonotoneCubicBeziers(pts) {
  if (!pts || pts.length < 2) return [];
  const tangents = computeFritschCarlsonTangents(pts);
  const curves = [];
  for (let i = 0; i < pts.length - 1; i++) {
    const p0 = pts[i];
    const p1 = pts[i + 1];
    const h = p1.x - p0.x;
    if (h <= 0) continue;
    curves.push({
      p0,
      cp1: { x: p0.x + h / 3, y: p0.y + (tangents[i] * h) / 3 },
      cp2: { x: p1.x - h / 3, y: p1.y - (tangents[i + 1] * h) / 3 },
      p1,
    });
  }
  return curves;
}

/**
 * Evaluate a single cubic Bezier curve at parameter u in [0, 1].
 */
export function evaluateCubicBezier(curve, u) {
  const t = Math.max(0, Math.min(1, u));
  const mt = 1 - t;
  const x =
    mt * mt * mt * curve.p0.x +
    3 * mt * mt * t * curve.cp1.x +
    3 * mt * t * t * curve.cp2.x +
    t * t * t * curve.p1.x;
  const y =
    mt * mt * mt * curve.p0.y +
    3 * mt * mt * t * curve.cp1.y +
    3 * mt * t * t * curve.cp2.y +
    t * t * t * curve.p1.y;
  return { x, y };
}

/**
 * Compute shared time window [tMin, tMax] and peak Y scale for 60s traffic window.
 */
export function computeChartBounds(points) {
  const validTs = [];
  let maxVal = 0;
  for (const pt of points || []) {
    if (Number.isFinite(pt?.ts_ms)) validTs.push(pt.ts_ms);
    if (Number.isFinite(pt?.down_bps) && pt.down_bps > maxVal) maxVal = pt.down_bps;
    if (Number.isFinite(pt?.up_bps) && pt.up_bps > maxVal) maxVal = pt.up_bps;
  }
  if (validTs.length === 0) {
    return { tMin: 0, tMax: WINDOW_MS, maxVal: 0, yMax: 1024 };
  }
  const tMax = Math.max(...validTs);
  const tMin = tMax - WINDOW_MS;
  const yMax = maxVal > 0 ? maxVal * 1.15 : 1024;
  return { tMin, tMax, maxVal, yMax };
}

function mapSegmentToCanvas(seg, bounds, padLeft, padRight, padTop, padBottom, width, height) {
  const plotW = Math.max(1, width - padLeft - padRight);
  const plotH = Math.max(1, height - padTop - padBottom);
  const tSpan = Math.max(1, bounds.tMax - bounds.tMin);
  return seg
    .filter((p) => p.x >= bounds.tMin - 2000 && p.x <= bounds.tMax + 1000)
    .map((p) => ({
      x: padLeft + ((p.x - bounds.tMin) / tSpan) * plotW,
      y: padTop + plotH - (Math.min(bounds.yMax, Math.max(0, p.y)) / bounds.yMax) * plotH,
    }));
}

function readChartPalette() {
  if (typeof document === "undefined" || typeof getComputedStyle !== "function") {
    return {
      down: "#36D6AA",
      up: "#64A8FF",
      downFillTop: "rgba(54, 214, 170, 0.24)",
      downFillBottom: "rgba(54, 214, 170, 0.0)",
      grid: "rgba(170, 185, 204, 0.14)",
    };
  }
  const style = getComputedStyle(document.documentElement);
  return {
    down: style.getPropertyValue("--chart-down").trim() || "#36D6AA",
    up: style.getPropertyValue("--chart-up").trim() || "#64A8FF",
    downFillTop:
      style.getPropertyValue("--chart-down-fill-top").trim() || "rgba(54, 214, 170, 0.24)",
    downFillBottom:
      style.getPropertyValue("--chart-down-fill-bottom").trim() || "rgba(54, 214, 170, 0.0)",
    grid: style.getPropertyValue("--chart-grid").trim() || "rgba(170, 185, 204, 0.14)",
  };
}

function traceSmoothSegment(ctx, mappedPts) {
  if (mappedPts.length === 0) return;
  if (mappedPts.length === 1) {
    ctx.moveTo(mappedPts[0].x, mappedPts[0].y);
    ctx.arc(mappedPts[0].x, mappedPts[0].y, 1.5, 0, Math.PI * 2);
    return;
  }
  const curves = buildMonotoneCubicBeziers(mappedPts);
  ctx.moveTo(mappedPts[0].x, mappedPts[0].y);
  for (const c of curves) {
    ctx.bezierCurveTo(c.cp1.x, c.cp1.y, c.cp2.x, c.cp2.y, c.p1.x, c.p1.y);
  }
}

export class HeroChartController {
  constructor(canvas) {
    this.canvas = canvas;
    this.points = [];
    this.rafId = null;
    this.lastPaintMs = 0;
    this.dirty = true;
    this.paused = false;
    this.reducedMotion = prefersReducedMotion();
    this._onVisibility = () => {
      if (document.hidden) {
        this.pause();
      } else {
        this.resume();
      }
    };
    if (typeof document !== "undefined") {
      document.addEventListener("visibilitychange", this._onVisibility);
    }
    if (typeof ResizeObserver === "function" && canvas?.parentElement) {
      this._resizeObserver = new ResizeObserver(() => {
        if (!this.paused) this.requestPaint();
      });
      this._resizeObserver.observe(canvas.parentElement);
    }
  }

  setPoints(points) {
    this.points = Array.isArray(points) ? points : [];
    this.dirty = true;
    this.requestPaint();
  }

  invalidateTheme() {
    this.dirty = true;
    this.requestPaint();
  }

  pause() {
    this.paused = true;
    if (this.rafId !== null && typeof cancelAnimationFrame === "function") {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
  }

  resume() {
    this.paused = false;
    this.dirty = true;
    this.requestPaint();
  }

  destroy() {
    this.pause();
    if (this._resizeObserver) {
      this._resizeObserver.disconnect();
      this._resizeObserver = null;
    }
    if (typeof document !== "undefined") {
      document.removeEventListener("visibilitychange", this._onVisibility);
    }
  }

  requestPaint() {
    if (this.paused || !this.canvas) return;
    if (typeof document !== "undefined" && document.hidden) return;
    if (this.rafId !== null) return;

    const schedule =
      typeof requestAnimationFrame === "function"
        ? requestAnimationFrame
        : (fn) => setTimeout(() => fn(performance.now()), HERO_MAX_FPS_INTERVAL_MS);

    this.rafId = schedule((now) => {
      this.rafId = null;
      if (this.paused) return;
      if (now - this.lastPaintMs < HERO_MAX_FPS_INTERVAL_MS) {
        if (this.dirty) this.requestPaint();
        return;
      }
      this.lastPaintMs = now;
      this.dirty = false;
      this.drawNow();
    });
  }

  drawNow() {
    const canvas = this.canvas;
    if (!canvas) return { peakBps: 0 };
    const rect = canvas.getBoundingClientRect();
    const width = Math.max(180, Math.round(rect.width || 360));
    const height = 168;
    const dpr = Math.min(3, Math.max(1, (typeof window !== "undefined" && window.devicePixelRatio) || 1));

    if (canvas.width !== Math.round(width * dpr) || canvas.height !== Math.round(height * dpr)) {
      canvas.width = Math.round(width * dpr);
      canvas.height = Math.round(height * dpr);
    }

    const ctx = canvas.getContext("2d");
    if (!ctx) return { peakBps: 0 };

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.clearRect(0, 0, width, height);

    const palette = readChartPalette();
    const padLeft = 4;
    const padRight = 4;
    const padTop = 10;
    const padBottom = 8;
    const baselineY = height - padBottom;
    const plotH = baselineY - padTop;

    // Subtle horizontal guide lines (3 levels)
    ctx.strokeStyle = palette.grid;
    ctx.lineWidth = 1;
    ctx.setLineDash([]);
    for (let i = 0; i <= 2; i++) {
      const y = Math.round(padTop + (plotH * i) / 2) + 0.5;
      ctx.beginPath();
      ctx.moveTo(padLeft, y);
      ctx.lineTo(width - padRight, y);
      ctx.stroke();
    }

    const bounds = computeChartBounds(this.points);
    const downSegs = splitSeriesSegments(this.points, "down_bps");
    const upSegs = splitSeriesSegments(this.points, "up_bps");

    // 1. Download subtle vertical gradient fill under each contiguous segment
    const fillGrad = ctx.createLinearGradient(0, padTop, 0, baselineY);
    fillGrad.addColorStop(0, palette.downFillTop);
    fillGrad.addColorStop(1, palette.downFillBottom);

    for (const seg of downSegs) {
      const mapped = mapSegmentToCanvas(seg, bounds, padLeft, padRight, padTop, padBottom, width, height);
      if (mapped.length < 2) continue;
      ctx.beginPath();
      traceSmoothSegment(ctx, mapped);
      ctx.lineTo(mapped[mapped.length - 1].x, baselineY);
      ctx.lineTo(mapped[0].x, baselineY);
      ctx.closePath();
      ctx.fillStyle = fillGrad;
      ctx.fill();
    }

    // 2. Upload dashed monotone-cubic line (#64A8FF dark / #1D6FD8 light)
    ctx.strokeStyle = palette.up;
    ctx.lineWidth = 1.8;
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.setLineDash([5, 4]);
    for (const seg of upSegs) {
      const mapped = mapSegmentToCanvas(seg, bounds, padLeft, padRight, padTop, padBottom, width, height);
      if (mapped.length === 0) continue;
      ctx.beginPath();
      traceSmoothSegment(ctx, mapped);
      ctx.stroke();
    }

    // 3. Download solid monotone-cubic line (#36D6AA dark / #0A875F light)
    ctx.strokeStyle = palette.down;
    ctx.lineWidth = 2.2;
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.setLineDash([]);
    for (const seg of downSegs) {
      const mapped = mapSegmentToCanvas(seg, bounds, padLeft, padRight, padTop, padBottom, width, height);
      if (mapped.length === 0) continue;
      ctx.beginPath();
      traceSmoothSegment(ctx, mapped);
      ctx.stroke();
    }

    ctx.restore();
    return { peakBps: bounds.maxVal };
  }
}

/**
 * Build SVG path `d` attribute for a list of segments using monotone-cubic Bezier curves.
 * Produces separate `M ... C ...` subpaths per contiguous segment (gap breaks on null).
 */
export function buildSparklinePathD(points, key, width = 116, height = 28) {
  const bounds = computeChartBounds(points);
  const segs = splitSeriesSegments(points, key);
  const parts = [];
  const fmt = (n) => n.toFixed(1);

  for (const seg of segs) {
    const mapped = mapSegmentToCanvas(seg, bounds, 2, 2, 3, 3, width, height);
    if (mapped.length === 0) continue;
    if (mapped.length === 1) {
      parts.push(`M ${fmt(mapped[0].x)} ${fmt(mapped[0].y)} l 0.1 0`);
      continue;
    }
    const curves = buildMonotoneCubicBeziers(mapped);
    parts.push(`M ${fmt(mapped[0].x)} ${fmt(mapped[0].y)}`);
    for (const c of curves) {
      parts.push(
        `C ${fmt(c.cp1.x)} ${fmt(c.cp1.y)}, ${fmt(c.cp2.x)} ${fmt(c.cp2.y)}, ${fmt(c.p1.x)} ${fmt(c.p1.y)}`
      );
    }
  }
  return parts.join(" ");
}

/**
 * Throttled inline SVG sparkline updater (2-5 FPS per K-20).
 */
export class SparklineThrottler {
  constructor(minIntervalMs = SPARKLINE_MIN_INTERVAL_MS) {
    this.minIntervalMs = minIntervalMs;
    this.lastPaintBySession = new Map();
  }

  shouldUpdate(sessionId, nowMs = Date.now(), force = false) {
    if (force) {
      this.lastPaintBySession.set(sessionId, nowMs);
      return true;
    }
    const prev = this.lastPaintBySession.get(sessionId) || 0;
    if (nowMs - prev >= this.minIntervalMs) {
      this.lastPaintBySession.set(sessionId, nowMs);
      return true;
    }
    return false;
  }

  clear(sessionId) {
    this.lastPaintBySession.delete(sessionId);
  }
}
