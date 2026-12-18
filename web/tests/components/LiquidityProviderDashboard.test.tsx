import React from 'react';
import { describe, expect, it, vi, beforeEach } from 'vitest';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import LiquidityProviderDashboard from '../../components/LiquidityProviderDashboard';
import { useWallet } from '@/components/WalletAdapterProvider';
import { predinexReadApi } from '../../app/lib/adapters/predinex-read-api';
import { predinexContract } from '../../app/lib/adapters/predinex-contract';

vi.mock('@/components/WalletAdapterProvider', () => ({
  useWallet: vi.fn(),
  WalletAdapterProvider: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}));

vi.mock('../../app/lib/adapters/predinex-read-api', () => ({
  predinexReadApi: {
    getLpPosition: vi.fn(),
    getPendingLpRewards: vi.fn(),
    getLpStake: vi.fn(),
    getPool: vi.fn(),
  },
}));

vi.mock('../../app/lib/adapters/predinex-contract', () => ({
  predinexContract: {
    depositLiquiditySoroban: vi.fn(),
    withdrawLiquiditySoroban: vi.fn(),
    stakeLpSoroban: vi.fn(),
    claimLpRewardsSoroban: vi.fn(),
  },
}));

const mockUseWallet = vi.mocked(useWallet);
const mockWithdraw = vi.mocked(predinexContract.withdrawLiquiditySoroban);
const mockStake = vi.mocked(predinexContract.stakeLpSoroban);

describe('LiquidityProviderDashboard — irreversible actions', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockUseWallet.mockReturnValue({
      isConnected: true,
      isLoading: false,
      address: 'GTESTADDRESS',
      connect: vi.fn(),
      disconnect: vi.fn(),
    } as unknown as ReturnType<typeof useWallet>);
    vi.mocked(predinexReadApi.getLpPosition).mockResolvedValue({ shares: 100, rewardDebt: 0 });
    vi.mocked(predinexReadApi.getPendingLpRewards).mockResolvedValue(0);
    vi.mocked(predinexReadApi.getLpStake).mockResolvedValue({ shares: 0, lockUntil: 0 });
    vi.mocked(predinexReadApi.getPool).mockResolvedValue({
      id: 7,
      title: 'Test pool',
      description: 'Test pool for LP actions',
      creator: 'GTESTCREATOR',
      outcomeA: 'Yes',
      outcomeB: 'No',
      totalA: 100,
      totalB: 100,
      settled: false,
      winningOutcome: undefined,
      expiry: 1_800_000_000,
      status: 'active',
      participant_count: 4,
    });
    mockWithdraw.mockResolvedValue({ txHash: 'tx-withdraw' });
    mockStake.mockResolvedValue({ txHash: 'tx-stake' });
  });

  it('asks for confirmation before withdrawing liquidity', async () => {
    render(<LiquidityProviderDashboard poolId={7} />);
    await screen.findByText('LP Position Summary');

    await userEvent.click(screen.getByRole('tab', { name: 'Withdraw' }));
    await userEvent.type(screen.getByLabelText('LP Shares to Withdraw'), '25');
    await userEvent.click(screen.getByRole('button', { name: 'Withdraw' }));

    const dialog = await screen.findByRole('dialog', { name: /confirm liquidity withdrawal/i });
    expect(dialog).toHaveTextContent('Withdraw 25 LP shares from pool #7');
    expect(mockWithdraw).not.toHaveBeenCalled();

    await userEvent.click(screen.getByRole('button', { name: 'Withdraw liquidity' }));
    await waitFor(() => expect(mockWithdraw).toHaveBeenCalledTimes(1));
    expect(mockWithdraw.mock.calls[0][0]).toMatchObject({ poolId: 7, shares: 25 });
  });

  it('does not withdraw when the confirmation is cancelled', async () => {
    render(<LiquidityProviderDashboard poolId={7} />);
    await screen.findByText('LP Position Summary');

    await userEvent.click(screen.getByRole('tab', { name: 'Withdraw' }));
    await userEvent.type(screen.getByLabelText('LP Shares to Withdraw'), '25');
    await userEvent.click(screen.getByRole('button', { name: 'Withdraw' }));
    await screen.findByRole('dialog', { name: /confirm liquidity withdrawal/i });

    await userEvent.click(screen.getByRole('button', { name: 'Keep position' }));
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(mockWithdraw).not.toHaveBeenCalled();
  });

  it('asks for confirmation before locking shares', async () => {
    render(<LiquidityProviderDashboard poolId={7} />);
    await screen.findByText('LP Position Summary');

    await userEvent.click(screen.getByRole('tab', { name: 'Stake' }));
    await userEvent.type(screen.getByLabelText('Shares to Stake'), '10');
    await userEvent.click(screen.getByRole('button', { name: 'Stake & Lock' }));

    const dialog = await screen.findByRole('dialog', { name: /confirm share lock/i });
    expect(dialog).toHaveTextContent('Lock 10 LP shares for 30 days');
    expect(mockStake).not.toHaveBeenCalled();

    await userEvent.click(screen.getByRole('button', { name: 'Lock shares' }));
    await waitFor(() => expect(mockStake).toHaveBeenCalledTimes(1));
  });
});
