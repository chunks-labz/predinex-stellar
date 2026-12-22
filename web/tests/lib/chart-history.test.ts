import { describe, expect, it } from 'vitest';
import { boundHistoryForViewport } from '../../app/lib/chart-history';

const points = Array.from({ length: 90 }, (_, i) => i);

describe('boundHistoryForViewport', () => {
  it('keeps the whole history when it fits the viewport', () => {
    expect(boundHistoryForViewport(points.slice(0, 7), 1200)).toEqual([0, 1, 2, 3, 4, 5, 6]);
  });

  it('renders only the newest points that fit a narrow viewport', () => {
    const visible = boundHistoryForViewport(points, 240, 24);
    expect(visible).toHaveLength(10);
    expect(visible[0]).toBe(80);
    expect(visible[visible.length - 1]).toBe(89);
  });

  it('always keeps at least one point', () => {
    expect(boundHistoryForViewport(points, 8, 24)).toEqual([89]);
  });

  it('does not mutate the source history', () => {
    const source = [...points];
    boundHistoryForViewport(source, 240, 24);
    expect(source).toHaveLength(90);
    expect(source[0]).toBe(0);
  });

  it('falls back to the full history for an unknown viewport', () => {
    expect(boundHistoryForViewport(points, Number.NaN)).toEqual(points);
    expect(boundHistoryForViewport(points, 0)).toEqual(points);
  });
});
