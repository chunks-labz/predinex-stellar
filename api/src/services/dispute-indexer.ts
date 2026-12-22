/**
 * DisputeIndexer — ingests on-chain `pool_disputed` and dispute-resolution
 * contract events into `DisputeStore` (#1861).
 *
 * Guarantees idempotency via `eventId`: re-indexing the same event is a no-op
 * and never creates duplicate history rows.
 */
import { logger } from '../lib/logger.js';
import { DisputeStore, type DisputeEvent, type PoolDisputeSummary } from './dispute-store.js';

export type ContractDisputeEventKind = 'pool_disputed' | 'dispute_resolved';

export interface ContractDisputeEvent {
  /** Stable unique event identifier (e.g. `<txHash>:<eventIndex>`). */
  eventId: string;
  type: ContractDisputeEventKind;
  poolId: number;
  /** Stellar address of disputer or resolver. */
  actor: string;
  /** Unix epoch seconds from ledger metadata. */
  timestamp: number;
  /** Optional disputed outcome index. */
  disputedOutcome?: number;
  /** Optional ledger sequence number for observability. */
  ledgerSequence?: number;
}

export interface DisputeIngestResult {
  ingested: boolean;
  summary: PoolDisputeSummary;
}

function validateDisputeEvent(event: ContractDisputeEvent): void {
  const errors: string[] = [];
  if (!event || typeof event.eventId !== 'string' || event.eventId.trim().length === 0) {
    errors.push('eventId must be a non-empty string');
  }
  if (event.type !== 'pool_disputed' && event.type !== 'dispute_resolved') {
    errors.push('type must be pool_disputed or dispute_resolved');
  }
  if (!Number.isInteger(event.poolId) || event.poolId < 0) {
    errors.push('poolId must be a non-negative integer');
  }
  if (typeof event.actor !== 'string' || event.actor.trim().length === 0) {
    errors.push('actor must be a non-empty string');
  }
  if (!Number.isFinite(event.timestamp) || event.timestamp < 0) {
    errors.push('timestamp must be a non-negative number');
  }
  if (errors.length > 0) {
    throw new TypeError(`Invalid dispute event: ${errors.join('; ')}`);
  }
}

export class DisputeIndexer {
  private readonly store: DisputeStore;

  constructor(store: DisputeStore = new DisputeStore()) {
    this.store = store;
  }

  getStore(): DisputeStore {
    return this.store;
  }

  process(event: ContractDisputeEvent): DisputeIngestResult {
    validateDisputeEvent(event);

    const record: DisputeEvent =
      event.type === 'pool_disputed'
        ? {
            eventId: event.eventId,
            poolId: event.poolId,
            status: 'disputed',
            actor: event.actor,
            disputedAt: event.timestamp,
          }
        : {
            eventId: event.eventId,
            poolId: event.poolId,
            status: 'resolved',
            actor: event.actor,
            disputedAt: event.timestamp,
            resolvedAt: event.timestamp,
          };

    const ingested = this.store.ingest(record);
    if (ingested) {
      logger.info('dispute_event_indexed', {
        eventId: event.eventId,
        poolId: event.poolId,
        type: event.type,
        ledgerSequence: event.ledgerSequence,
      });
    } else {
      logger.info('dispute_event_duplicate_skipped', {
        eventId: event.eventId,
        poolId: event.poolId,
      });
    }

    return {
      ingested,
      summary: this.store.getSummary(event.poolId),
    };
  }

  processBatch(events: readonly ContractDisputeEvent[]): DisputeIngestResult[] {
    return events.map((event) => this.process(event));
  }
}
