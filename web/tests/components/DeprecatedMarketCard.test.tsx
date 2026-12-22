import React from 'react';
import { describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import MarketCard from '../../components/MarketCard';
import type { ProcessedMarket } from '../../app/lib/market-types';

vi.mock('@/components/WalletAdapterProvider', () => ({
  useWallet: vi.fn(() => ({ isConnected: false, address: null, connect: vi.fn(), disconnect: vi.fn() })),
  WalletAdapterProvider: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));

vi.mock('next/link', () => ({
  default: ({ href, children, ...props }: React.AnchorHTMLAttributes<HTMLAnchorElement> & { href: string }) => (
    <a href={href} {...props}>{children}</a>
  ),
}));

vi.mock('../../app/lib/hooks/usePoolFavorites', () => ({
  usePoolFavorites: () => ({ isFavorite: () => false, toggleFavorite: vi.fn(), atCapacity: false }),
  POOL_FAVORITES_MAX: 10,
}));

vi.mock('../../app/lib/hooks/usePoolComparison', () => ({
  usePoolComparison: () => ({ isSelected: () => false, toggle: vi.fn(), atCapacity: false }),
  POOL_COMPARISON_MAX: 3,
}));

vi.mock('../../components/CountdownTimer', () => ({
  default: () => <span>Betting closed</span>,
}));

const deprecatedMarket: ProcessedMarket = {
  poolId: 42,
  title: 'Voided market',
  description: 'This market was cancelled by its creator.',
  outcomeA: 'Yes',
  outcomeB: 'No',
  oddsA: 50,
  oddsB: 50,
  totalVolume: 1_000_000,
  status: 'deprecated',
  deprecated: true,
  winningOutcome: null,
  timeRemaining: null,
  createdAt: 1_700_000_000,
  settledAt: null,
  creator: 'GABC',
  expiry: 1_800_000_000,
};

describe('MarketCard — deprecated market', () => {
  it('shows an explicit deprecated status instead of Settled', () => {
    render(<MarketCard market={deprecatedMarket} />);

    expect(screen.getByLabelText('Status: Deprecated')).toBeInTheDocument();
    expect(screen.getByText(/Deprecated — no longer accepting bets/)).toBeInTheDocument();
    expect(screen.queryByText('Settled')).not.toBeInTheDocument();
  });
});
