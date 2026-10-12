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

export const ID_TYPES: Record<number, string> = {
  0: "身份证",
  1: "护照",
  2: "港澳居民来往内地通行证",
  3: "台湾居民来往大陆通行证",
};

export const STATUS_TEXT: Record<string, string> = {
  running: "运行中",
  success: "抢票成功",
  completed: "已结束",
  failed: "失败",
  stopped: "已停止",
};
