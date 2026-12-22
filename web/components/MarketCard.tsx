'use client';

import Link from 'next/link';
import { Clock, TrendingUp, Users, CheckCircle, XCircle, Star, Snowflake, AlertTriangle, Trophy, Archive } from 'lucide-react';
import { ProcessedMarket } from '@/app/lib/market-types';
import { formatOdds, formatTokenAmount } from '@/app/lib/formatting';
import { formatDisplayAddress } from '@/app/lib/address-display';
import { usePoolFavorites, POOL_FAVORITES_MAX } from '@/app/lib/hooks/usePoolFavorites';
import { usePoolComparison, POOL_COMPARISON_MAX } from '@/app/lib/hooks/usePoolComparison';
import CountdownTimer from '@/components/CountdownTimer';
import SettlementStatusBadge from '@/components/SettlementStatusBadge';
import { formatMarketDeadline } from '@/app/lib/formatting';
import { sanitizeDisplayText } from '@/lib/sanitize';

interface MarketCardProps {
  market: ProcessedMarket;
}

export default function MarketCard({ market }: MarketCardProps) {
  const favorites = usePoolFavorites();
  const favorite = favorites.isFavorite(market.poolId);
  const favoriteDisabled = !favorite && favorites.atCapacity;
  const compare = usePoolComparison();
  const isCompared = compare.isSelected(market.poolId);
  const compareDisabled = !isCompared && compare.atCapacity;

  const getStatusColor = (status: ProcessedMarket['status']) => {
    switch (status) {
      case 'active':
        return 'bg-green-500/10 text-green-500';
      case 'settled':
        return 'bg-blue-500/10 text-blue-500';
      case 'expired':
        return 'bg-red-500/10 text-red-500';
      case 'frozen':
        return 'bg-cyan-500/10 text-cyan-500';
      case 'disputed':
        return 'bg-orange-500/10 text-orange-500';
      case 'deprecated':
        return 'bg-amber-500/10 text-amber-500';
      default:
        return 'bg-gray-500/10 text-gray-500';
    }
  };

  const getStatusIcon = (status: ProcessedMarket['status']) => {
    switch (status) {
      case 'active':
        return <Clock className="w-3 h-3" />;
      case 'settled':
        return <CheckCircle className="w-3 h-3" />;
      case 'expired':
        return <XCircle className="w-3 h-3" />;
      case 'frozen':
        return <Snowflake className="w-3 h-3" />;
      case 'disputed':
        return <AlertTriangle className="w-3 h-3" />;
      case 'deprecated':
        return <Archive className="w-3 h-3" />;
      default:
        return null;
    }
  };

  const getStatusText = (status: ProcessedMarket['status']) => {
    switch (status) {
      case 'active':
        return 'Active';
      case 'settled':
        return 'Settled';
      case 'expired':
        return 'Expired';
      case 'frozen':
        return 'Frozen';
      case 'disputed':
        return 'Disputed';
      case 'deprecated':
        return 'Deprecated';
      default:
        return 'Unknown';
    }
  };

  return (
    <Link href={`/markets/${market.poolId}`} aria-label={`View market: ${market.title}`} className="block h-full min-w-0">
      <div className="glass p-4 sm:p-6 rounded-xl hover:border-primary/50 transition-all duration-200 cursor-pointer group h-full flex flex-col justify-between hover:shadow-lg hover:shadow-primary/10 overflow-x-hidden min-w-0">
        {/* Header */}
        <div className="min-w-0">
          <div className="flex justify-between items-start mb-4">
            <span className="text-xs font-mono text-muted-foreground truncate">
              #POOL-{market.poolId}
            </span>
            <div className="flex items-center gap-2">
              <span
                className={`px-2 py-1 rounded text-xs font-medium flex items-center gap-1 shrink-0 ${getStatusColor(market.status)}`}
                aria-label={`Status: ${getStatusText(market.status)}`}
              >
                {getStatusIcon(market.status)}
                {getStatusText(market.status)}
              </span>
              {(market.status === 'settled' || market.status === 'disputed') && (
                <SettlementStatusBadge
                  status={market.status}
                  payoutStatus={market.settlementStatus}
                />
              )}

              <button
                type="button"
                aria-label={favorite ? `Unfavorite pool #${market.poolId}` : `Favorite pool #${market.poolId}`}
                aria-pressed={favorite}
                aria-disabled={favoriteDisabled || undefined}
                title={
                  favorite
                    ? 'Remove bookmark'
                    : favoriteDisabled
                      ? `You can bookmark at most ${POOL_FAVORITES_MAX} pools`
                      : 'Bookmark pool'
                }
                onClick={(e) => {
                  e.preventDefault();
                  e.stopPropagation();
                  if (favoriteDisabled) return;
                  favorites.toggleFavorite(market.poolId);
                }}
                className={`h-11 w-11 flex items-center justify-center rounded-lg border transition-colors shrink-0 ${FOCUS_RING_CLASSES} ${
                  favorite
                    ? 'bg-yellow-400/10 border-yellow-400/30 text-yellow-400 hover:bg-yellow-400/15'
                    : favoriteDisabled
                      ? 'bg-muted/20 border-border/40 text-muted-foreground/50 cursor-not-allowed'
                      : 'bg-muted/30 border-border/50 text-muted-foreground hover:text-foreground hover:bg-muted/50'
                }`}
              >
                {/* Outline star = not bookmarked; a crossed-out star read as "can't bookmark". */}
                <Star
                  className="w-5 h-5"
                  fill={favorite ? 'currentColor' : 'none'}
                  strokeWidth={2}
                  aria-hidden="true"
                />
              </button>
            </div>
          </div>

          {/* Compare selection */}
          <label
            className={`flex items-center gap-2 mb-3 min-h-[44px] text-xs ${
              compareDisabled ? 'text-muted-foreground/60 cursor-not-allowed' : 'text-muted-foreground cursor-pointer'
            }`}
            onClick={(e) => e.stopPropagation()}
            title={compareDisabled ? `You can compare at most ${POOL_COMPARISON_MAX} pools` : undefined}
          >
            <input
              type="checkbox"
              checked={isCompared}
              disabled={compareDisabled}
              onChange={() => compare.toggle(market.poolId)}
              onClick={(e) => {
                e.stopPropagation();
              }}
              aria-label={
                isCompared
                  ? `Remove pool #${market.poolId} from comparison`
                  : `Add pool #${market.poolId} to comparison`
              }
              className={`h-6 w-6 rounded border-border/70 text-primary cursor-pointer shrink-0 ${FOCUS_RING_CLASSES}`}
            />
            <span className="truncate">
              {isCompared
                ? 'In comparison'
                : compareDisabled
                  ? `Compare full (${POOL_COMPARISON_MAX})`
                  : 'Add to compare'}
            </span>
          </label>

          {/* Title and Description */}
          {market.coverImage && (
            <img
              src={market.coverImage}
              alt=""
              aria-hidden="true"
              className="w-full h-28 object-cover rounded-lg mb-3"
            />
          )}
          <h3 className="text-lg sm:text-xl font-bold mb-2 group-hover:text-primary transition-colors line-clamp-2 break-words">
            {market.title}
          </h3>
          <p className="text-sm text-muted-foreground mb-4 sm:mb-6 line-clamp-3">
            {sanitizeDisplayText(market.description)}
          </p>
        </div>

        {/* Market Info */}
        <div className="space-y-4 shrink-0">
          {market.status === 'deprecated' && (
            <div role="status" className="flex items-center gap-2 px-3 py-2 bg-amber-500/10 border border-amber-500/20 rounded-lg">
              <Archive className="w-4 h-4 text-amber-400 shrink-0" aria-hidden="true" />
              <span className="text-xs font-medium text-amber-400">
                Deprecated — no longer accepting bets
              </span>
            </div>
          )}

          {/* Dispute banner */}
          {market.status === 'disputed' && (
            <div className="flex items-center gap-2 px-3 py-2 bg-orange-500/10 border border-orange-500/20 rounded-lg">
              <AlertTriangle className="w-4 h-4 text-orange-400 shrink-0" aria-hidden="true" />
              <span className="text-xs font-medium text-orange-300">
                Under dispute — actions paused
              </span>
            </div>
          )}

          {/* Resolution outcome banner — issue 1629 */}
          {market.status === 'settled' && market.winningOutcome !== undefined && market.winningOutcome !== null && (
            <div className="flex items-center gap-2 px-3 py-2 bg-green-500/10 border border-green-500/20 rounded-lg">
              <Trophy className="w-4 h-4 text-green-400 shrink-0" aria-hidden="true" />
              <span className="text-xs font-medium text-green-400">
                Resolved: <span className="font-bold">{market.winningOutcome === 0 ? market.outcomeA : market.outcomeB}</span>
              </span>
            </div>
          )}

          {/* Outcomes */}
          <div className="space-y-2">
            <div className="flex justify-between items-center text-sm p-3 bg-muted/30 rounded-lg min-w-0">
              <div className="flex items-center gap-2 truncate min-w-0">
                <span className="font-medium text-green-400 truncate">{market.outcomeA}</span>
                <span className="text-xs text-muted-foreground shrink-0">({formatOdds(market.oddsA)})</span>
              </div>
              <span className="text-muted-foreground text-xs shrink-0 px-2" aria-hidden="true">vs</span>
              <div className="flex items-center gap-2 truncate min-w-0 justify-end">
                <span className="text-xs text-muted-foreground shrink-0">({formatOdds(market.oddsB)})</span>
                <span className="font-medium text-red-400 truncate">{market.outcomeB}</span>
              </div>
            </div>

            {/* Odds visualization bar */}
            <div
              className="w-full h-2 bg-muted/30 rounded-full overflow-hidden"
              role="progressbar"
              aria-label={`Market odds: ${market.outcomeA} ${formatOdds(market.oddsA)}, ${market.outcomeB} ${formatOdds(market.oddsB)}`}
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={market.oddsA}
              aria-valuetext={`${market.outcomeA}: ${formatOdds(market.oddsA)}; ${market.outcomeB}: ${formatOdds(market.oddsB)}`}
            >
              <div className="h-full flex">
                <div
                  className="bg-green-400 transition-all duration-300"
                  style={{ width: `${market.oddsA}%` }}
                />
                <div
                  className="bg-red-400 transition-all duration-300"
                  style={{ width: `${market.oddsB}%` }}
                />
              </div>
            </div>
          </div>

          {/* Stats */}
          <div className="flex justify-between items-center text-sm">
            <div className="flex items-center gap-1 text-muted-foreground truncate min-w-0">
              <TrendingUp className="w-4 h-4 shrink-0" aria-hidden="true" />
              <span className="truncate">{formatTokenAmount(BigInt(Math.round(market.totalVolume)))}</span>
            </div>
            <div className="flex items-center gap-1 text-muted-foreground shrink-0">
              <CountdownTimer
                secondsRemaining={
                  market.timeRemaining ?? (market.status === 'active' ? null : 0)
                }
                settled={market.status === 'settled' || market.status === 'deprecated'}
                showIcon
              />
            </div>
          </div>

          <div className="text-xs text-muted-foreground border-t border-muted/20 pt-2">
            <span className="font-medium">Deadline:</span>{' '}
            <time dateTime={
              Number.isFinite(market.expiry) && market.expiry > 0
                ? new Date(market.expiry * 1000).toISOString()
                : undefined
            }>
              {formatMarketDeadline(market.expiry)}
            </time>
          </div>

          {/* Creator info */}
          <div className="flex items-center gap-1 text-xs text-muted-foreground pt-2 border-t border-muted/20 truncate">
            <Users className="w-3 h-3 shrink-0" aria-hidden="true" />
            <span className="truncate">Created by {formatDisplayAddress(market.creator)}</span>
          </div>
        </div>
      </div>
    </Link>
  );
}
