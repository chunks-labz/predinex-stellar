import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import StakeForm from '../../app/components/StakeForm';

describe('StakeForm (#1885/#1888)', () => {
  it('shows remaining capacity and max stake', () => {
    render(<StakeForm poolId={1} totalStaked={100_000_000} maxStake={500_000_000} remainingCapacity={400_000_000} />);
    expect(screen.getByText(/40\.00 \/ 50\.00 .*remaining/i)).toBeInTheDocument();
  });

  it('blocks over-cap input with actionable messaging', async () => {
    const onSubmit = vi.fn();
    render(<StakeForm poolId={1} totalStaked={100_000_000} maxStake={150_000_000} remainingCapacity={50_000_000} onSubmit={onSubmit} />);
    const input = screen.getByLabelText(/stake amount/i);
    fireEvent.change(input, { target: { value: '10' } }); // 10 * 1e7 stroops = 100_000_000 > 50_000_000
    expect(screen.getByRole('alert')).toHaveTextContent(/exceeds remaining capacity/i);
    const button = screen.getByRole('button', { name: /stake/i });
    expect(button).toBeDisabled();
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it('shows cap-reached state for full pools', () => {
    render(<StakeForm poolId={2} totalStaked={500_000_000} maxStake={500_000_000} remainingCapacity={0} />);
    expect(screen.getByText(/Pool is full\. Stake cap reached\./i)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /cap reached/i })).toBeDisabled();
  });

  it('behaves as before for no-cap pools', () => {
    const onSubmit = vi.fn();
    render(<StakeForm poolId={3} totalStaked={100_000_000} maxStake={null} remainingCapacity={null} onSubmit={onSubmit} />);
    expect(screen.getByText(/No cap/i)).toBeInTheDocument();
    const button = screen.getByRole('button', { name: /^stake$/i });
    expect(button).toBeDisabled(); // no amount yet
    const input = screen.getByLabelText(/stake amount/i);
    fireEvent.change(input, { target: { value: '5' } });
    expect(screen.getByRole('button', { name: /^stake$/i })).not.toBeDisabled();
  });
});
