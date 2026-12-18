const HTML_ENTITIES: Record<string, string> = {
  '&': '&amp;',
  '<': '&lt;',
  '>': '&gt;',
  '"': '&quot;',
  "'": '&#39;',
};

const UNSAFE_CONTROL_CHARS = /[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F\u202A-\u202E\u2066-\u2069]/g;
const CSV_FORMULA_PREFIX = /^[\t\r ]*[=+\-@]/;

/**
 * Strip unsafe control and bidirectional override characters from user-provided
 * text while keeping printable punctuation intact for React JSX rendering.
 */
export function sanitizeDisplayText(value: string | null | undefined): string {
  if (typeof value !== 'string') return '';
  return value.replace(UNSAFE_CONTROL_CHARS, '');
}

/**
 * Escape HTML special characters for safe interpolation into HTML markup or
 * attribute strings.
 */
export function escapeHtml(value: string | null | undefined): string {
  if (typeof value !== 'string') return '';
  return value.replace(/[&<>"']/g, (char) => HTML_ENTITIES[char]);
}

/**
 * Escape a user-provided market description for non-React HTML contexts by
 * stripping unsafe control characters and escaping HTML entities.
 */
export function escapeMarketDescription(value: string | null | undefined): string {
  return escapeHtml(sanitizeDisplayText(value));
}

/**
 * Neutralize potential spreadsheet formula injection in string CSV cells
 * without altering numeric values.
 */
export function neutralizeCsvFormula(value: string): string {
  const cleaned = sanitizeDisplayText(value);
  return CSV_FORMULA_PREFIX.test(cleaned) ? `'${cleaned}` : cleaned;
}
