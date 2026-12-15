/** Price in fen → `￥12.5`. */
export function yuan(fen: number): string {
  return `￥${Number((fen / 100).toFixed(2))}`;
}

const SALE_TIME = /^(\d{4})-(\d{2})-(\d{2})[ T](\d{2}):(\d{2}):(\d{2})$/;

/** Validate the go-tab start time (`YYYY-MM-DD HH:MM:SS`, Beijing time); empty = start now. */
export function validateStartTime(s: string): string | null {
  const v = s.trim();
  if (!v) return null;
  const m = SALE_TIME.exec(v);
  if (!m) return "时间格式应为 YYYY-MM-DD HH:MM:SS";
  const [, y, mo, d, h, mi, se] = m.map(Number);
  const dt = new Date(Date.UTC(y!, mo! - 1, d!, h!, mi!, se!));
  if (dt.getUTCMonth() !== mo! - 1 || dt.getUTCDate() !== d! || h! > 23 || mi! > 59 || se! > 59)
    return "无效的日期时间";
  return null;
}

/** Current time in Beijing as `YYYY-MM-DD HH:MM:SS` (+offset seconds). */
export function beijingNow(offsetSec = 0, now = Date.now()): string {
  const d = new Date(now + offsetSec * 1000 + 8 * 3600_000);
  return d.toISOString().slice(0, 19).replace("T", " ");
}

/** Masks a phone number, keeping only the first 3 and last 2 digits visible. */
export function maskPhone(value: string): string {
  const v = value.trim();
  if (!v) return "";
  if (v.length <= 5) return "*".repeat(v.length);
  return `${v.slice(0, 3)}${"*".repeat(v.length - 5)}${v.slice(-2)}`;
}

export const STATUS_TEXT: Record<string, string> = {
  idle: "待开始",
  queued: "排队中",
  running: "运行中",
  success: "抢票成功",
  completed: "已结束",
  failed: "失败",
  stopped: "已停止",
};
