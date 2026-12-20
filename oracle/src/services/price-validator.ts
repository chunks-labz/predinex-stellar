export interface RateObservation {
  asset: string;
  rateBps: number;
  utilizationBps: number;
  timestamp: number;
}

export interface RateValidationPolicy {
  maxRateBps: number;
  maxDeltaBps: number;
  maxUtilizationJumpBps: number;
  maxStaleSecs: number;
  maxFutureSkewSecs?: number;
}

export interface RateValidationResult {
  valid: boolean;
  reasons: string[];
  rateDeltaBps: number;
  utilizationDeltaBps: number;
}

const DEFAULT_RATE_POLICY: Required<RateValidationPolicy> = {
  maxRateBps: 8_000,
  maxDeltaBps: 250,
  maxUtilizationJumpBps: 1_500,
  maxStaleSecs: 300,
  maxFutureSkewSecs: 0,
};

export class PriceValidator {
  private readonly policy: Required<RateValidationPolicy>;

  constructor(policy: Partial<RateValidationPolicy> = {}) {
    this.policy = {
      ...DEFAULT_RATE_POLICY,
      ...policy,
      maxFutureSkewSecs: policy.maxFutureSkewSecs ?? DEFAULT_RATE_POLICY.maxFutureSkewSecs,
    };
  }

  validateRateUpdate(
    previous: RateObservation,
    next: RateObservation,
    now: number
  ): RateValidationResult {
    const reasons: string[] = [];

    if (previous.asset !== next.asset) {
      reasons.push('asset mismatch');
    }

    if (!Number.isFinite(next.rateBps) || next.rateBps < 0 || next.rateBps > this.policy.maxRateBps) {
      reasons.push('rate outside allowed bounds');
    }

    if (!Number.isFinite(next.utilizationBps) || next.utilizationBps < 0 || next.utilizationBps > 10_000) {
      reasons.push('utilization outside allowed bounds');
    }

    const timestampsFinite =
      Number.isFinite(previous.timestamp) &&
      previous.timestamp > 0 &&
      Number.isFinite(next.timestamp) &&
      next.timestamp > 0 &&
      Number.isFinite(now) &&
      now > 0;

    if (!timestampsFinite) {
      reasons.push('invalid price feed timestamp');
    } else {
      if (next.timestamp < previous.timestamp) {
        reasons.push('rate timestamp moved backwards');
      }
      if (next.timestamp > now + this.policy.maxFutureSkewSecs) {
        reasons.push('rate observation timestamp is in the future');
      } else if (now - next.timestamp > this.policy.maxStaleSecs) {
        reasons.push('rate observation is stale');
      }
    }

    const rateDeltaBps = Math.abs(next.rateBps - previous.rateBps);
    if (rateDeltaBps > this.policy.maxDeltaBps) {
      reasons.push('rate delta exceeds manipulation threshold');
    }

    const utilizationDeltaBps = Math.abs(next.utilizationBps - previous.utilizationBps);
    if (utilizationDeltaBps > this.policy.maxUtilizationJumpBps) {
      reasons.push('utilization jump exceeds manipulation threshold');
    }

    return {
      valid: reasons.length === 0,
      reasons,
      rateDeltaBps,
      utilizationDeltaBps,
    };
  }
}
