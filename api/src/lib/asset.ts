/**
 * Shared Stellar asset identifier normalization helpers.
 */

export function normalizeAssetIdentifier(raw: unknown, fallback = ''): string {
  if (typeof raw !== 'string') {
    return fallback ? normalizeAssetIdentifier(fallback) : '';
  }

  const trimmed = raw.trim();
  if (!trimmed) {
    return fallback ? normalizeAssetIdentifier(fallback) : '';
  }

  const lower = trimmed.toLowerCase();
  if (lower === 'native' || lower === 'xlm:native') {
    return 'XLM';
  }

  if (trimmed.includes(':')) {
    const parts = trimmed.split(':').map((part) => part.trim());
    if (parts.length === 2 && parts[0] && parts[1]) {
      const code = parts[0].toUpperCase();
      const issuer = parts[1];
      if (code === 'XLM' && issuer.toLowerCase() === 'native') {
        return 'XLM';
      }
      return `${code}:${issuer.toUpperCase()}`;
    }
  }

  return trimmed.toUpperCase();
}

export function normalizeAssetPair(raw: unknown): string {
  if (typeof raw !== 'string') {
    return '';
  }
  const parts = raw.split('/');
  if (parts.length !== 2) {
    return normalizeAssetIdentifier(raw);
  }
  const base = normalizeAssetIdentifier(parts[0]);
  const quote = normalizeAssetIdentifier(parts[1]);
  return base && quote ? `${base}/${quote}` : normalizeAssetIdentifier(raw);
}
