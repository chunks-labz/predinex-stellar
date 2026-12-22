import React from 'react';
import { describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import Tabs from '../../components/ui/Tabs';
import { Button } from '../../components/ui/Button';
import { ThemeToggle } from '../../components/ThemeToggle';
import SortControls from '../../components/SortControls';

vi.mock('../../app/context/ThemeContext', () => ({
  useTheme: () => ({ theme: 'dark', toggleTheme: vi.fn() }),
}));

const FOCUS_RING = 'focus-visible:ring-2';

describe('custom control focus states (#1789)', () => {
  it('gives custom tabs tab semantics and a visible focus ring', () => {
    render(
      <Tabs
        tabs={[
          { id: 'one', label: 'One' },
          { id: 'two', label: 'Two' },
        ]}
        activeTab="one"
        onChange={vi.fn()}
      />,
    );

    expect(screen.getByRole('tablist')).toBeInTheDocument();
    const tabs = screen.getAllByRole('tab');
    expect(tabs).toHaveLength(2);
    expect(tabs[0]).toHaveAttribute('aria-selected', 'true');
    expect(tabs[1]).toHaveAttribute('aria-selected', 'false');
    tabs.forEach((tab) => expect(tab).toHaveClass(FOCUS_RING));
  });

  it('uses focus-visible rings on shared buttons and the theme toggle', () => {
    const { unmount } = render(<Button variant="danger">Delete</Button>);
    expect(screen.getByRole('button', { name: 'Delete' })).toHaveClass(FOCUS_RING);
    unmount();

    render(<ThemeToggle />);
    expect(screen.getByRole('button', { name: /switch to light theme/i })).toHaveClass(FOCUS_RING);
  });

  it('keeps the sort trigger and listbox options keyboard-visible', async () => {
    render(<SortControls selectedSort="newest" onSortChange={vi.fn()} />);

    const trigger = screen.getByRole('button', { name: /sort by: newest first/i });
    expect(trigger).toHaveClass(FOCUS_RING);

    await userEvent.click(trigger);
    const options = screen.getAllByRole('option');
    expect(options.length).toBeGreaterThan(0);
    options.forEach((option) => expect(option).toHaveClass(FOCUS_RING));
  });
});
