'use client';
import { createScopedLogger } from '@/app/lib/logger';
const log = createScopedLogger('PoolDetailPage');

import Link from "next/link";
import { use, useEffect, useState, useCallback, useRef } from "react";
import { useWallet } from '@/components/WalletAdapterProvider';
import { useVisibilityAwarePolling } from '../../lib/hooks/useVisibilityAwarePolling';
import { predinexReadApi } from "../../lib/adapters/predinex-read-api";
import type { Pool } from "../../lib/adapters/types";
import type { PoolExtendedMetadata } from "../../lib/soroban-read-api";
import Navbar from '@/components/Navbar';
import CountdownTimer from '@/components/CountdownTimer';
import { secondsUntil } from "../../lib/countdown-utils";
import { formatPayout, formatTokenUnits, stroopsToUnits } from "../../lib/formatting";
import OddsChart from '@/components/OddsChart';
import ClaimWinningsButton from "../../../components/ClaimWinningsButton";
import PoolExportButton from "../../../components/PoolExportButton";
import StakeForm from "../../components/StakeForm";
import { AlertCircle, RefreshCw, Users, TrendingUp, Clock, Wallet, ExternalLink, Printer } from "lucide-react";
import { TruncatedAddress } from "../../../components/TruncatedAddress";
import { sanitizeDisplayText } from '@/lib/sanitize';

function LoadingSkeleton() {
    return (
        <div className="min-h-screen bg-background text-foreground">
            <Navbar />
            <div className="pt-32 pb-20 max-w-3xl mx-auto px-4 sm:px-6">
                <div className="glass p-8 rounded-2xl border border-border animate-pulse">
                    <div className="h-6 bg-muted rounded w-24 mb-6" />
                    <div className="h-8 bg-muted rounded w-3/4 mb-3" />
                    <div className="h-4 bg-muted rounded w-full mb-8" />
                    <div className="grid grid-cols-3 gap-4 mb-8">
                        <div className="h-24 bg-muted rounded-lg" />
                        <div className="h-24 bg-muted rounded-lg" />
                        <div className="h-24 bg-muted rounded-lg" />
                    </div>
                    <div className="h-4 bg-muted rounded w-1/4 mb-2" />
                    <div className="h-4 bg-muted rounded-full w-full mb-8" />
                </div>
            </div>
        </div>
    );
}

export default function PoolDetail({ params }: { params: Promise<{ id: string }> }) {
    const { id } = use(params);
    const poolId = parseInt(id);

    const { address: stxAddress } = useWallet();

    const [pool, setPool] = useState<Pool | null>(null);
        const [isLoading, setIsLoading] = useState(true);
    const [error, setError] = useState<string | null>(null);
    const [userBet, setUserBet] = useState<{ amountA: number; amountB: number } | null>(null);
    const [extMetadata, setExtMetadata] = useState<PoolExtendedMetadata | null>(null);

    const mountedRef = useRef(true);

    const fetchPool = useCallback(async () => {
        try {
            const data = await predinexReadApi.getPool(poolId);
            if (mountedRef.current) {
                setPool(data);
                setError(null);
            }
            return data;
        } catch (e) {
            throw e;
        }
    }, [poolId]);

    const fetchUserBet = useCallback(async () => {
        if (!stxAddress) {
            if (mountedRef.current) setUserBet(null);
            return;
        }
        try {
            const bet = await predinexReadApi.getUserBet(poolId, stxAddress);
            if (mountedRef.current) setUserBet(bet);
        } catch {
            if (mountedRef.current) setUserBet(null);
        }
    }, [poolId, stxAddress]);

    useEffect(() => {
        mountedRef.current = true;
        return () => {
            mountedRef.current = false;
        };
    }, []);

    useEffect(() => {
        let cancelled = false;
        const load = async () => {
            setIsLoading(true);
            setError(null);
            try {
                await fetchPool();
                if (!cancelled) setIsLoading(false);
            } catch (e) {
                if (!cancelled) {
                    setError(e instanceof Error ? e.message : 'Failed to load pool');
                    setIsLoading(false);
                }
            }
        };
        load();
        return () => { cancelled = true; };
    }, [fetchPool]);

    // #721 — Fetch extended metadata once on mount (best-effort).
    useEffect(() => {
        predinexReadApi.getPoolExtMetadata(poolId)
            .then(meta => { if (meta) setExtMetadata(meta); })
            .catch(() => {});
    }, [poolId]);

    useEffect(() => {
        fetchUserBet();
    }, [fetchUserBet]);

    // #1538 — manual retry for the failed-to-load state below, so a transient
    // RPC hiccup does not leave the user stuck on an error screen.
    const handleRetry = useCallback(async () => {
        setIsLoading(true);
        setError(null);
        try {
            await fetchPool();
        } catch (e) {
            if (mountedRef.current) {
                setError(e instanceof Error ? e.message : 'Failed to load pool');
            }
        } finally {
            if (mountedRef.current) setIsLoading(false);
        }
    }, [fetchPool]);


    // Auto-refresh every 10 seconds and announce updates to screen readers.
    // Paused while the tab is hidden; resumes with an immediate poll on return.
    const autoRefresh = useCallback(async () => {
        try {
            await fetchPool();
            await fetchUserBet();
            const liveRegion = document.getElementById('live-pool-update');
            if (liveRegion) {
                liveRegion.textContent = 'Pool updated';
            }
        } catch (e) {
            log.error('Auto-refresh failed:', e);
        }
    }, [fetchPool, fetchUserBet]);

    useVisibilityAwarePolling(autoRefresh, 10_000, { immediate: false });

    // Loading skeleton.
    if (isLoading) return <LoadingSkeleton />;

    // Error state (no pool data).
    // #1538 — a fetch failure is not proof that the pool does not exist, so it
    // must not claim "Pool Not Found"; that drives users away from a market
    // that is still live. The true not-found branch (below) keeps that copy.
    if (error && !pool) {
        return (
            <main className="min-h-screen bg-background text-foreground">
                <Navbar />
                <div className="pt-32 flex flex-col items-center justify-center min-h-[50vh] px-4">
                    <AlertCircle className="w-12 h-12 text-red-500 mb-4" />
                    <h2 className="text-xl font-semibold text-red-500 mb-2">Couldn&apos;t load this pool</h2>
                    <p className="text-muted-foreground text-center max-w-md mb-6">{error}</p>
                    <div className="flex flex-wrap items-center justify-center gap-3">
                        <button
                            type="button"
                            onClick={() => {
                                void handleRetry();
                            }}
                            className="inline-flex items-center gap-2 px-4 py-2 bg-primary text-primary-foreground rounded-lg hover:bg-primary/90 transition-colors"
                        >
                            <RefreshCw className="w-4 h-4" aria-hidden="true" />
                            Retry
                        </button>
                        <Link
                            href="/markets"
                            className="px-4 py-2 border border-border rounded-lg hover:bg-muted/50 transition-colors"
                        >
                            Back to Markets
                        </Link>
                    </div>
                </div>
            </main>
        );
    }

    // Pool not found state.
    if (!pool) {
        return (
            <main className="min-h-screen bg-background text-foreground">
                <Navbar />
                <div className="pt-32 flex flex-col items-center justify-center min-h-[50vh] px-4">
                    <AlertCircle className="w-12 h-12 text-yellow-500 mb-4" />
                    <h2 className="text-xl font-semibold mb-2">Pool Not Found</h2>
                    <p className="text-muted-foreground text-center max-w-md mb-6">
                        Pool #{poolId} does not exist on-chain.
                    </p>
                    <Link
                        href="/markets"
                        className="px-4 py-2 bg-primary text-primary-foreground rounded-lg hover:bg-primary/90"
                    >
                        Back to Markets
                    </Link>
                </div>
            </main>
        );
    }

    const totalVolume = pool.totalA + pool.totalB;
    const oddsAValue = totalVolume > 0 ? (pool.totalA / totalVolume) * 100 : 50;
    const oddsBValue = totalVolume > 0 ? (pool.totalB / totalVolume) * 100 : 50;

    const userHasPosition = userBet && (userBet.amountA > 0 || userBet.amountB > 0);
    const userWonBet = pool.settled && userBet &&
        ((pool.winningOutcome === 0 && userBet.amountA > 0) ||
         (pool.winningOutcome === 1 && userBet.amountB > 0));

    return (
        <main className="min-h-screen bg-background text-foreground">
            <Navbar />

            <div className="pt-32 pb-20 max-w-3xl mx-auto px-4 sm:px-6">
                <div className="glass p-8 rounded-2xl border border-border">
                    {/* Auto-refresh indicator */}
                    <div className="flex items-center gap-2 text-xs text-muted-foreground mb-4">
                        <RefreshCw className="w-3 h-3" />
                        Updates every 10s &middot; Pool #{poolId}
                    </div>

                    {/* Live region for price/volume updates - announces on query, not every tick.
                        #1538 — `hidden` (display:none) removes an element from the accessibility
                        tree, so the announcement never reached screen readers. */}
                    <div role="status" aria-live="polite" aria-atomic="true" className="sr-only">
                        <span>Live pool update</span>
                        <span id="live-pool-update" />
                    </div>

                    {/* Header */}
                    <div className="flex justify-between items-start mb-6">
                        <div>
                            <h1 className="text-3xl font-bold">{pool.title}</h1>
                            <p className="text-muted-foreground mt-1">{sanitizeDisplayText(pool.description)}</p>
                        </div>
                        <div className="flex items-center gap-2 flex-shrink-0">
                            <span className={`px-3 py-1 rounded-full text-xs font-medium whitespace-nowrap ${
                                pool.status === 'deprecated' ? 'bg-amber-500/10 text-amber-500'
                                    : pool.settled ? 'bg-zinc-800 text-zinc-400'
                                    : pool.status === 'expired' ? 'bg-yellow-500/10 text-yellow-500'
                                    : pool.status === 'frozen' ? 'bg-blue-500/10 text-blue-500'
                                    : pool.status === 'disputed' ? 'bg-orange-500/10 text-orange-500'
                                    : 'bg-green-500/10 text-green-500'
                            }`}>
                                {pool.status === 'deprecated' ? 'Deprecated'
                                    : pool.settled ? 'Settled'
                                    : pool.status === 'expired' ? 'Expired'
                                    : pool.status === 'frozen' ? 'Frozen'
                                    : pool.status === 'disputed' ? 'Disputed'
                                    : 'Active'}
                            </span>
                            {/* #722 — Export pool data */}
                            <PoolExportButton
                                pool={pool}
                                poolId={poolId}
                                isCreator={stxAddress === pool.creator}
                                walletAddress={stxAddress}
                            />
                        </div>
                    </div>

                    {/* Stats */}
                    <div className="grid grid-cols-3 gap-4 mb-8">
                        <div className="bg-muted/50 p-4 rounded-lg text-center">
                            <TrendingUp className="w-5 h-5 mx-auto mb-2 text-primary" />
                            <p className="text-sm text-muted-foreground">Total Volume</p>
                            <p className="font-bold">{formatTokenUnits(stroopsToUnits(totalVolume))}</p>
                        </div>
                        <div className="bg-muted/50 p-4 rounded-lg text-center">
                            <Users className="w-5 h-5 mx-auto mb-2 text-accent" />
                            <p className="text-sm text-muted-foreground">Creator</p>
                            <p className="font-mono text-xs truncate">
                                <TruncatedAddress address={pool.creator} />
                            </p>
                        </div>
                        <div className="bg-muted/50 p-4 rounded-lg text-center">
                            <Clock className="w-5 h-5 mx-auto mb-2 text-yellow-500" />
                            <p className="text-sm text-muted-foreground">Expires</p>
                            <CountdownTimer
                                className="font-bold justify-center"
                                secondsRemaining={secondsUntil(pool.expiry)}
                                settled={pool.settled}
                                announce
                            />
                        </div>
                    </div>

                    {/* Odds display — only meaningful while the pool is active */}
                    {pool.status === 'active' && !pool.settled && (
                    <OddsChart
                        title="Current Odds"
                        outcomeA={pool.outcomeA}
                        outcomeB={pool.outcomeB}
                        oddsA={oddsAValue}
                        oddsB={oddsBValue}
                    />
                    )}

                    {/* Pool Details */}
                    <div className="bg-muted/30 p-4 rounded-xl mb-8">
                        <h3 className="text-sm font-semibold flex items-center gap-2 mb-3">
                            <Wallet className="w-4 h-4" />
                            Pool Details
                        </h3>
                        <div className="grid grid-cols-2 gap-3 text-sm">
                            <div>
                                <span className="text-muted-foreground">Outcome A</span>
                                <p className="font-medium">{pool.outcomeA}</p>
                            </div>
                            <div>
                                <span className="text-muted-foreground">Outcome B</span>
                                <p className="font-medium">{pool.outcomeB}</p>
                            </div>
                            <div>
                                <span className="text-muted-foreground">Total A Bets</span>
                                <p className="font-medium">{formatTokenUnits(stroopsToUnits(pool.totalA))}</p>
                            </div>
                            <div>
                                <span className="text-muted-foreground">Total B Bets</span>
                                <p className="font-medium">{formatTokenUnits(stroopsToUnits(pool.totalB))}</p>
                            </div>
                            <div>
                                <span className="text-muted-foreground">Participants</span>
                                <p className="font-medium">{pool.participant_count ?? 'N/A'}</p>
                            </div>
                        </div>
                    </div>

                    {/* #721 — Extended metadata */}
                    {extMetadata && (extMetadata.resolutionCriteria || extMetadata.externalLinks || extMetadata.coverImage) && (
                        <div className="bg-muted/30 p-4 rounded-xl mb-8 space-y-4">
                            {extMetadata.coverImage && (
                                <img
                                    src={extMetadata.coverImage}
                                    alt="Pool cover"
                                    className="w-full h-40 object-cover rounded-lg"
                                />
                            )}
                            {extMetadata.resolutionCriteria && (
                                <div>
                                    <h3 className="text-sm font-semibold mb-1">Resolution Criteria</h3>
                                    <p className="text-sm text-muted-foreground whitespace-pre-wrap">{extMetadata.resolutionCriteria}</p>
                                </div>
                            )}
                            {extMetadata.externalLinks && (
                                <div>
                                    <h3 className="text-sm font-semibold mb-1">Reference Links</h3>
                                    <div className="flex flex-wrap gap-2">
                                        {extMetadata.externalLinks.split('|').map((url, i) => {
                                            const trimmed = url.trim();
                                            return trimmed ? (
                                                <a
                                                    key={i}
                                                    href={trimmed}
                                                    target="_blank"
                                                    rel="noopener noreferrer"
                                                    className="flex items-center gap-1 text-xs text-primary hover:underline"
                                                >
                                                    <ExternalLink className="w-3 h-3" />
                                                    {trimmed.replace(/^https?:\/\//, '').split('/')[0]}
                                                </a>
                                            ) : null;
                                        })}
                                    </div>
                                </div>
                            )}
                        </div>
                    )}

                    {/* Stake capacity / stake form (issue #1885) */}
                    <div className="mb-8 p-4 bg-muted/20 border border-border rounded-xl">
                        <h3 className="text-lg font-semibold mb-3">Stake</h3>
                        <StakeForm
                            poolId={poolId}
                            totalStaked={totalVolume}
                            maxStake={pool.maxStake}
                            remainingCapacity={pool.remainingStakeCapacity}
                            disabled={pool.settled || pool.status === 'frozen' || pool.status === 'expired'}
                        />
                    </div>

                    {/* User bet position */}
                    {userHasPosition && (
                        <div className="mb-8 p-4 bg-primary/10 border border-primary/20 rounded-xl print:border-black print:bg-white" id="bet-receipt">
                            <div className="flex justify-between items-center mb-3">
                                <h3 className="text-lg font-semibold flex items-center gap-2">
                                    <Wallet className="w-4 h-4" />
                                    Your Position
                                </h3>
                                {/* #722 — Printable bet receipt */}
                                <button
                                    type="button"
                                    onClick={() => window.print()}
                                    className="flex items-center gap-1 text-xs text-muted-foreground hover:text-foreground transition-colors print:hidden"
                                    aria-label="Print bet receipt"
                                >
                                    <Printer className="w-3 h-3" />
                                    Print receipt
                                </button>
                            </div>
                            <div className="grid grid-cols-2 gap-4">
                                <div className={`p-3 rounded-lg ${userBet!.amountA > 0 ? 'bg-green-500/10 border border-green-500/20' : 'bg-muted/50'}`}>
                                    <p className="text-sm text-muted-foreground">{pool.outcomeA}</p>
                                    <p className="text-xl font-bold">{formatPayout(stroopsToUnits(userBet!.amountA))}</p>
                                </div>
                                <div className={`p-3 rounded-lg ${userBet!.amountB > 0 ? 'bg-red-500/10 border border-red-500/20' : 'bg-muted/50'}`}>
                                    <p className="text-sm text-muted-foreground">{pool.outcomeB}</p>
                                    <p className="text-xl font-bold">{formatPayout(stroopsToUnits(userBet!.amountB))}</p>
                                </div>
                            </div>
                            <div className="mt-3 pt-3 border-t border-primary/20 flex justify-between items-center">
                                <span className="text-sm text-muted-foreground">Total Staked</span>
                                <span className="font-bold">{formatPayout(stroopsToUnits(userBet!.amountA + userBet!.amountB))}</span>
                            </div>
                            {pool.status !== 'deprecated' && pool.settled && userWonBet && (
                                <div className="mt-2 text-sm text-green-400">
                                    Winner: {pool.winningOutcome === 0 ? pool.outcomeA : pool.outcomeB}
                                </div>
                            )}
                        </div>
                    )}

                    {/* Claim availability */}
                    {pool.status !== 'deprecated' && pool.settled && (
                        <div className="mt-6">
                            <div className="bg-muted/30 p-4 rounded-xl mb-4">
                                <h3 className="text-sm font-semibold mb-2">Claim Status</h3>
                                {pool.winningOutcome !== undefined ? (
                                    <p className="text-sm">
                                        Winning outcome: <strong>{pool.winningOutcome === 0 ? pool.outcomeA : pool.outcomeB}</strong>
                                    </p>
                                ) : (
                                    <p className="text-sm text-muted-foreground">Pool is settled but no winning outcome recorded.</p>
                                )}
                            </div>
                            {userWonBet && (
                                <ClaimWinningsButton
                                    poolId={poolId}
                                    isSettled={pool.settled}
                                    userHasWinnings={true}
                                    userAddress={stxAddress}
                                    onClaimSuccess={() => {
                                        fetchPool();
                                        fetchUserBet();
                                    }}
                                />
                            )}
                        </div>
                    )}

                    {/* Status banners for non-active / non-settled pools */}
                    {pool.status === 'deprecated' && (
                        <div role="status" className="mt-6 p-4 bg-amber-500/10 border border-amber-500/20 rounded-xl">
                            <p className="text-sm text-amber-400">
                                This market is deprecated. It was voided, cancelled or archived and is no longer accepting bets.
                            </p>
                        </div>
                    )}
                    {pool.status === 'expired' && !pool.settled && (
                        <div className="mt-6 p-4 bg-yellow-500/10 border border-yellow-500/20 rounded-xl">
                            <p className="text-sm text-yellow-400">
                                This pool has expired and is awaiting settlement.
                            </p>
                        </div>
                    )}
                    {pool.status === 'frozen' && !pool.settled && (
                        <div className="mt-6 p-4 bg-blue-500/10 border border-blue-500/20 rounded-xl">
                            <p className="text-sm text-blue-400">
                                This pool is frozen and not accepting new bets.
                            </p>
                        </div>
                    )}
                    {pool.status === 'disputed' && !pool.settled && (
                        <div className="mt-6 p-4 bg-orange-500/10 border border-orange-500/20 rounded-xl">
                            <p className="text-sm text-orange-400">
                                This pool is under dispute. Settlement is paused pending resolution.
                            </p>
                        </div>
                    )}
                    {pool.status !== 'deprecated' && pool.settled && (
                        <div className="mt-6 p-4 bg-muted/30 border border-border rounded-xl">
                            <p className="text-sm text-muted-foreground">
                                This pool has been settled. {pool.winningOutcome !== undefined && pool.winningOutcome !== null
                                    ? `Winning outcome: ${pool.winningOutcome === 0 ? pool.outcomeA : pool.outcomeB}.`
                                    : ''}
                            </p>
                        </div>
                    )}
                </div>
            </div>
        </main>
    );
}
