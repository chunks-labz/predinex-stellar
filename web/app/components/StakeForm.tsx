'use client';

import { useMemo, useState } from 'react';
import { TOKEN_SYMBOL, stroopsToUnits, unitsToStroops } from '../lib/formatting';

interface StakeFormProps {
  poolId: number;
  totalStaked: number; // stroops
  maxStake?: number | string | null;
  remainingCapacity?: number | string | null;
  disabled?: boolean;
  onSubmit?: (amountStroops: number) => Promise<void> | void;
}

function toStroops(v: number | string | null | undefined): number | null {
  if (v === null || v === undefined || v === '') return null;
  const n = typeof v === 'string' ? Number(v) : v;
  if (!Number.isFinite(n) || n <= 0) return null;
  return n;
}

export default function StakeForm({
  poolId,
  totalStaked,
  maxStake,
  remainingCapacity,
  disabled,
  onSubmit,
}: StakeFormProps) {
  const [amount, setAmount] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  const capStroops = toStroops(maxStake);
  const remainingStroops = useMemo(() => {
    const explicit = toStroops(remainingCapacity);
    if (explicit !== null) return explicit;
    if (capStroops === null) return null;
    return Math.max(capStroops - (Number.isFinite(totalStaked) ? totalStaked : 0), 0);
  }, [remainingCapacity, capStroops, totalStaked]);

  const isFull = remainingStroops !== null && remainingStroops <= 0;
  const enteredStroops = useMemo(() => {
    const n = Number(amount);
    if (!amount || !Number.isFinite(n) || n <= 0) return 0;
    return unitsToStroops(n);
  }, [amount]);

  const overCap = remainingStroops !== null && enteredStroops > remainingStroops;

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    if (disabled || isFull) return;
    const n = Number(amount);
    if (!Number.isFinite(n) || n <= 0) {
      setError('Enter a stake amount greater than 0.');
      return;
    }
    const stroops = unitsToStroops(n);
    if (remainingStroops !== null && stroops > remainingStroops) {
      setError(`Amount exceeds remaining capacity (${stroopsToUnits(remainingStroops).toFixed(2)} ${TOKEN_SYMBOL}).`);
      return;
    }
    try {
      setSubmitting(true);
      await onSubmit?.(stroops);
      setAmount('');
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Stake failed.');
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <form onSubmit={handleSubmit} className="space-y-3" aria-label={`Stake form for pool ${poolId}`}>
      <div className="flex items-center justify-between text-sm">
        <span className="text-muted-foreground">Pool capacity</span>
        {capStroops === null ? (
          <span className="font-medium">No cap</span>
        ) : (
          <span className="font-medium">
            {stroopsToUnits(remainingStroops ?? 0).toFixed(2)} / {stroopsToUnits(capStroops).toFixed(2)} {TOKEN_SYMBOL} remaining
          </span>
        )}
      </div>

      {isFull ? (
        <div className="rounded-lg border border-amber-500/30 bg-amber-500/10 p-3 text-sm text-amber-200">
          Pool is full. Stake cap reached.
        </div>
      ) : null}

      <label className="block text-sm">
        <span className="mb-1 block text-muted-foreground">Stake amount ({TOKEN_SYMBOL})</span>
        <input
          type="number"
          min="0"
          step="any"
          value={amount}
          onChange={(e) => setAmount(e.target.value)}
          disabled={disabled || isFull || submitting}
          className="w-full rounded-lg border border-border bg-background px-3 py-2"
          placeholder={remainingStroops !== null ? `Up to ${stroopsToUnits(remainingStroops).toFixed(2)}` : 'Enter amount'}
        />
      </label>

      {overCap ? (
        <p className="text-sm text-red-400" role="alert">
          Amount exceeds remaining capacity. Max remaining: {stroopsToUnits(remainingStroops ?? 0).toFixed(2)} {TOKEN_SYMBOL}.
        </p>
      ) : null}
      {error ? <p className="text-sm text-red-400" role="alert">{error}</p> : null}

      <button
        type="submit"
        disabled={disabled || isFull || submitting || overCap || enteredStroops <= 0}
        className="rounded-lg bg-primary px-4 py-2 text-primary-foreground disabled:cursor-not-allowed disabled:opacity-50"
      >
        {isFull ? 'Cap reached' : submitting ? 'Staking...' : 'Stake'}
      </button>
    </form>
  );
}
