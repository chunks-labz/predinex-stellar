import { describe, it, expect } from 'vitest';
import {
  escapeHtml,
  escapeMarketDescription,
  neutralizeCsvFormula,
  sanitizeDisplayText,
} from '@/lib/sanitize';
import { poolToCSV } from '@/app/lib/activity-export';

describe('sanitize and escape helpers', () => {
  it('escapes HTML special characters in user-provided descriptions', () => {
    const input = '<script>alert("xss")</script> & \'test\'';
    expect(escapeHtml(input)).toBe(
      '&lt;script&gt;alert(&quot;xss&quot;)&lt;/script&gt; &amp; &#39;test&#39;'
    );
    expect(escapeMarketDescription(input)).toBe(
      '&lt;script&gt;alert(&quot;xss&quot;)&lt;/script&gt; &amp; &#39;test&#39;'
    );
  });

  it('strips control and bidi override characters while keeping readable punctuation', () => {
    const raw = 'Will BTC > $100k & ETH < $5k?\u0000\u202E';
    expect(sanitizeDisplayText(raw)).toBe('Will BTC > $100k & ETH < $5k?');
    expect(sanitizeDisplayText(null)).toBe('');
    expect(sanitizeDisplayText(undefined)).toBe('');
  });

  it('neutralizes CSV formula payloads in exported market descriptions', () => {
    expect(neutralizeCsvFormula('=CMD("calc")')).toBe("'=CMD(\"calc\")");
    expect(neutralizeCsvFormula('+1+1')).toBe("'+1+1");
    expect(neutralizeCsvFormula('Normal description')).toBe('Normal description');

    const csv = poolToCSV({
      id: 1,
      title: 'Test Pool',
      description: '=HYPERLINK("http://evil.example","click")',
    });
    expect(csv).toContain("\"'=HYPERLINK(\"\"http://evil.example\"\",\"\"click\"\")\"");
  });
});
