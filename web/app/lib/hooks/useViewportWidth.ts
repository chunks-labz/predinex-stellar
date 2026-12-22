'use client';

import { useEffect, useState } from 'react';

export const FALLBACK_VIEWPORT_WIDTH_PX = 1024;

export function useViewportWidth(): number {
  const [width, setWidth] = useState(FALLBACK_VIEWPORT_WIDTH_PX);

  useEffect(() => {
    if (typeof window === 'undefined') return;

    const update = () => setWidth(window.innerWidth);
    update();
    window.addEventListener('resize', update);
    return () => window.removeEventListener('resize', update);
  }, []);

  return width;
}
