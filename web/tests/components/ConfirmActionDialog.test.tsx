import React from 'react';
import { describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import ConfirmActionDialog from '../../components/ConfirmActionDialog';

describe('ConfirmActionDialog', () => {
  const props = {
    isOpen: true,
    title: 'Confirm liquidity withdrawal',
    description: 'Withdraw 25 LP shares from pool #7?',
    confirmLabel: 'Withdraw liquidity',
    cancelLabel: 'Keep position',
  };

  it('renders nothing when closed', () => {
    const { container } = render(
      <ConfirmActionDialog {...props} isOpen={false} onConfirm={vi.fn()} onCancel={vi.fn()} />,
    );
    expect(container).toBeEmptyDOMElement();
  });

  it('describes the irreversible action before it is confirmed', () => {
    render(<ConfirmActionDialog {...props} onConfirm={vi.fn()} onCancel={vi.fn()} />);

    const dialog = screen.getByRole('dialog');
    expect(dialog).toHaveAccessibleName('Confirm liquidity withdrawal');
    expect(dialog).toHaveAccessibleDescription(/Withdraw 25 LP shares from pool #7/);
    expect(screen.getByText(/irreversible/i)).toBeInTheDocument();
  });

  it('confirms only when the explicit confirm button is pressed', async () => {
    const onConfirm = vi.fn();
    const onCancel = vi.fn();
    render(<ConfirmActionDialog {...props} onConfirm={onConfirm} onCancel={onCancel} />);

    await userEvent.click(screen.getByRole('button', { name: 'Keep position' }));
    expect(onCancel).toHaveBeenCalledTimes(1);
    expect(onConfirm).not.toHaveBeenCalled();

    await userEvent.click(screen.getByRole('button', { name: 'Withdraw liquidity' }));
    expect(onConfirm).toHaveBeenCalledTimes(1);
  });

  it('dismisses on Escape', async () => {
    const onCancel = vi.fn();
    render(<ConfirmActionDialog {...props} onConfirm={vi.fn()} onCancel={onCancel} />);

    await userEvent.keyboard('{Escape}');
    expect(onCancel).toHaveBeenCalledTimes(1);
  });
});
