import React from 'react';
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import AdminBans from '@/app/admin/bans/page';
import { renderWithProviders } from '../helpers/renderWithProviders';

const ADMIN_ADDRESS = 'GA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJVSGZ';
const VALID_TARGET = 'GD5DJQBRKECZEZMTYX6V5EHFNMKZ5YGL4ZMYZ2E5XNHYASZQ4EIG4R2B';

vi.mock('@/components/Navbar', () => ({
  default: () => <nav data-testid="navbar" />,
}));

vi.mock('@/components/AdminGuard', () => ({
  default: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));

vi.mock('@/components/RouteErrorBoundary', () => ({
  default: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));

vi.mock('@/components/WalletAdapterProvider', () => ({
  useWallet: () => ({
    isConnected: true,
    address: ADMIN_ADDRESS,
  }),
}));

vi.mock('@/app/lib/adapters/predinex-read-api', () => ({
  predinexReadApi: {
    getFreezeAdmin: vi.fn(async () => ADMIN_ADDRESS),
    getAdmin: vi.fn(async () => ADMIN_ADDRESS),
  },
}));

describe('AdminBans wallet address validation', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  it('rejects empty and invalid wallet addresses before opening confirmation', async () => {
    const user = userEvent.setup();
    renderWithProviders(<AdminBans />);

    const input = await screen.findByLabelText(/stellar public key/i);
    const submitButton = screen.getByRole('button', { name: /restrict creator/i });

    await user.click(submitButton);
    expect(screen.getByRole('alert')).toHaveTextContent(/wallet address is required/i);
    expect(input).toHaveAttribute('aria-invalid', 'true');
    expect(screen.queryByText(/confirm creator ban/i)).not.toBeInTheDocument();

    await user.type(input, 'not-a-stellar-address');
    await user.click(submitButton);
    expect(screen.getByRole('alert')).toHaveTextContent(/invalid stellar wallet address format/i);
    expect(screen.queryByText(/confirm creator ban/i)).not.toBeInTheDocument();
  });

  it('opens confirmation when a valid wallet address is submitted', async () => {
    const user = userEvent.setup();
    renderWithProviders(<AdminBans />);

    const input = await screen.findByLabelText(/stellar public key/i);
    const submitButton = screen.getByRole('button', { name: /restrict creator/i });

    await user.type(input, `  ${VALID_TARGET}  `);
    await user.click(submitButton);

    await waitFor(() => {
      expect(screen.getByText(/confirm creator ban/i)).toBeInTheDocument();
    });
    expect(input).toHaveAttribute('aria-invalid', 'false');
  });
});
