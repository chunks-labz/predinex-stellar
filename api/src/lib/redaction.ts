const SENSITIVE_KEY = /(secret|token|authorization|api[-_]?key|signature|password|private[-_]?key|seed|mnemonic)/i;

function isStellarSecret(value: string): boolean {
  return /^S[A-Z2-7]{55}$/.test(value);
}

function redactString(value: string): string {
  if (isStellarSecret(value)) return '[REDACTED_SECRET]';
  if (/^Bearer\s+.+/i.test(value)) return 'Bearer [REDACTED]';
  return value;
}

export function redactSensitive<T>(value: T): T {
  if (typeof value === 'string') return redactString(value) as T;
  if (Array.isArray(value)) return value.map((item) => redactSensitive(item)) as T;
  if (value && typeof value === 'object') {
    const out: Record<string, unknown> = {};
    for (const [key, inner] of Object.entries(value as Record<string, unknown>)) {
      if (SENSITIVE_KEY.test(key)) {
        out[key] = typeof inner === 'string' ? '[REDACTED]' : inner == null ? inner : '[REDACTED]';
      } else {
        out[key] = redactSensitive(inner);
      }
    }
    return out as T;
  }
  return value;
}
