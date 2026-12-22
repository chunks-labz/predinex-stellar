export const DEFAULT_MIN_POINT_WIDTH_PX = 24;

export function boundHistoryForViewport<T>(
  points: readonly T[],
  viewportWidth: number,
  minPointWidthPx: number = DEFAULT_MIN_POINT_WIDTH_PX,
): T[] {
  const widthPerPoint =
    Number.isFinite(minPointWidthPx) && minPointWidthPx > 0
      ? minPointWidthPx
      : DEFAULT_MIN_POINT_WIDTH_PX;

  if (!Number.isFinite(viewportWidth) || viewportWidth <= 0) return [...points];

  const capacity = Math.max(1, Math.floor(viewportWidth / widthPerPoint));
  if (points.length <= capacity) return [...points];

  return points.slice(points.length - capacity);
}
