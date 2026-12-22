import React from 'react';
import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { ThemeProvider, useTheme } from '@/lib/theme';
import {
  ThemeProvider as ContextThemeProvider,
  useTheme as useContextTheme,
} from '@/app/context/ThemeContext';

function LibThemeConsumer() {
  const { theme, setTheme } = useTheme();
  return (
    <div>
      <span data-testid="lib-theme">{theme}</span>
      <button type="button" onClick={() => setTheme('dark')}>
        Set dark
      </button>
    </div>
  );
}

function ContextThemeConsumer() {
  const { theme, toggleTheme } = useContextTheme();
  return (
    <div>
      <span data-testid="ctx-theme">{theme}</span>
      <button type="button" onClick={toggleTheme}>
        Toggle
      </button>
    </div>
  );
}

describe('safe theme preference persistence', () => {
  beforeEach(() => {
    window.localStorage.clear();
    document.documentElement.classList.remove('dark');
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('ignores invalid stored values and persists valid preferences in lib/theme', async () => {
    window.localStorage.setItem('theme-preference', 'invalid-mode');
    const user = userEvent.setup();

    render(
      <ThemeProvider>
        <LibThemeConsumer />
      </ThemeProvider>
    );

    expect(screen.getByTestId('lib-theme')).toHaveTextContent('system');

    await user.click(screen.getByRole('button', { name: /set dark/i }));
    expect(screen.getByTestId('lib-theme')).toHaveTextContent('dark');
    expect(window.localStorage.getItem('theme-preference')).toBe('dark');
    expect(document.documentElement.classList.contains('dark')).toBe(true);
  });

  it('does not throw when localStorage read or write fails in lib/theme', async () => {
    vi.spyOn(window.localStorage, 'getItem').mockImplementation(() => {
      throw new DOMException('Blocked', 'SecurityError');
    });
    vi.spyOn(window.localStorage, 'setItem').mockImplementation(() => {
      throw new DOMException('Quota exceeded', 'QuotaExceededError');
    });
    const user = userEvent.setup();

    render(
      <ThemeProvider>
        <LibThemeConsumer />
      </ThemeProvider>
    );

    await user.click(screen.getByRole('button', { name: /set dark/i }));
    expect(screen.getByTestId('lib-theme')).toHaveTextContent('dark');
    expect(document.documentElement.classList.contains('dark')).toBe(true);
  });

  it('ignores invalid stored values and tolerates storage errors in ThemeContext', async () => {
    window.localStorage.setItem('theme', 'corrupted');
    const user = userEvent.setup();

    render(
      <ContextThemeProvider>
        <ContextThemeConsumer />
      </ContextThemeProvider>
    );

    await waitFor(() => {
      expect(screen.getByTestId('ctx-theme')).toHaveTextContent('light');
    });

    vi.spyOn(window.localStorage, 'setItem').mockImplementation(() => {
      throw new DOMException('Blocked', 'SecurityError');
    });

    await user.click(screen.getByRole('button', { name: /toggle/i }));
    expect(screen.getByTestId('ctx-theme')).toHaveTextContent('dark');
    expect(document.documentElement.classList.contains('dark')).toBe(true);
  });
});
