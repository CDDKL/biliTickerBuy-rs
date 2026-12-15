/**
 * Computes how many leading tabs fit on a single row without wrapping.
 *
 * When all tabs fit, no space is reserved for an overflow trigger. Otherwise
 * room is reserved for the overflow trigger (plus the gap before it), and only
 * the leading tabs that still fit stay visible. Returns 0 when even the first
 * tab must move into the overflow menu.
 */
export function countVisibleTabs(
  tabWidths: readonly number[],
  availableWidth: number,
  overflowWidth: number,
  overflowGap = 0,
): number {
  if (tabWidths.length === 0) return 0;

  const totalWidth = tabWidths.reduce((sum, width) => sum + width, 0);
  if (totalWidth <= availableWidth) return tabWidths.length;

  let usedWidth = 0;
  let visibleCount = 0;
  for (const tabWidth of tabWidths) {
    const nextWidth = usedWidth + tabWidth;
    const requiredWidth = nextWidth + (visibleCount > 0 ? overflowGap : 0) + overflowWidth;
    if (requiredWidth > availableWidth) return visibleCount;
    usedWidth = nextWidth;
    visibleCount++;
  }
  return visibleCount;
}
