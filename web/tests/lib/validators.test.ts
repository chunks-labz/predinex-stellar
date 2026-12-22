import { describe, it, expect } from 'vitest';
import {
  validateContractId,
  validatePoolDescription,
  validatePoolTitle,
  validateOutcome,
  validateDuration,
  validateStellarAddress,
  validateWalletAddress,
  validateStellarContractAddress,
  validateOutcomesList,
  MAX_TITLE_LENGTH,
  MAX_DESCRIPTION_LENGTH,
  MAX_OUTCOME_LENGTH,
  MIN_POOL_DURATION_SECS,
  MAX_POOL_DURATION_SECS,
  MAX_OUTCOME_COUNT,
  clampBetAmount,
} from '../../app/lib/validators';
import {
  validateSlippage,
  MIN_SLIPPAGE_PERCENT,
  MAX_SLIPPAGE_PERCENT,
  DEFAULT_SLIPPAGE_PERCENT,
} from '../../lib/validators';

describe('validateContractId', () => {
  it('accepts a valid contract identifier', () => {
    const result = validateContractId(
      'SP2PABAF9FTAJYNFZH93XQ79SXMJTNFYS8Y8XHGV.predinex-pool',
      'mainnet'
    );
    expect(result.valid).toBe(true);
    expect(result.error).toBeUndefined();
  });

  it('does not enforce network-specific prefixes when no network is given', () => {
    const result = validateContractId('SP2PABAF9FTAJYNFZH93XQ79SXMJTNFYS8Y8XHGV.predinex-pool');
    expect(result.valid).toBe(true);
  });

  it('rejects bare Stellar contract addresses without a <address>.<name> structure', () => {
    const result = validateContractId(
      'CA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJUWDA',
      'mainnet'
    );
    expect(result.valid).toBe(false);
    expect(result.error).toBe('Contract identifier must be in <address>.<name> format');
  });

  it('rejects account public keys', () => {
    const result = validateContractId('GA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJVSGZ');
    expect(result.valid).toBe(false);
    expect(result.error).toBe('Contract identifier must be in <address>.<name> format');
  });

  it('rejects invalid Stellar contract address prefixes', () => {
    const result = validateContractId(
      'CA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJUWDA.escrow',
      'testnet'
    );
    expect(result.valid).toBe(false);
    expect(result.error).toBe('Invalid Stacks contract address format');
  });
});

describe('validateStellarAddress', () => {
  describe('valid addresses', () => {
    it('accepts a valid G-prefixed public key', () => {
      const result = validateStellarAddress('GA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJVSGZ');
      expect(result.valid).toBe(true);
      expect(result.error).toBeUndefined();
    });

    it('accepts a valid C-prefixed contract address', () => {
      const result = validateStellarAddress('CA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJUWDA');
      expect(result.valid).toBe(true);
      expect(result.error).toBeUndefined();
    });

    it('accepts another valid G-prefixed address', () => {
      const result = validateStellarAddress('GD5DJQBRKECZEZMTYX6V5EHFNMKZ5YGL4ZMYZ2E5XNHYASZQ4EIG4R2B');
      expect(result.valid).toBe(true);
      expect(result.error).toBeUndefined();
    });
  });

  describe('missing or empty input', () => {
    it('rejects an empty string', () => {
      const result = validateStellarAddress('');
      expect(result.valid).toBe(false);
      expect(result.error).toMatch(/required/i);
    });

    it('accepts addresses with surrounding whitespace by trimming', () => {
      const result = validateStellarAddress('  GA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJVSGZ  ');
      expect(result.valid).toBe(true);
    });

    it('rejects a whitespace-only string', () => {
      const result = validateStellarAddress('   ');
      expect(result.valid).toBe(false);
      expect(result.error).toMatch(/required/i);
    });

    it('rejects a null input', () => {
      const result = validateStellarAddress(null as never);
      expect(result.valid).toBe(false);
      expect(result.error).toMatch(/required/i);
    });

    it('rejects an undefined input', () => {
      const result = validateStellarAddress(undefined as never);
      expect(result.valid).toBe(false);
      expect(result.error).toMatch(/required/i);
    });
  });

  describe('invalid formats', () => {
    it('rejects addresses with wrong prefix', () => {
      const result = validateStellarAddress('SA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJVSGZ');
      expect(result.valid).toBe(false);
      expect(result.error).toMatch(/invalid.*format/i);
    });

    it('rejects addresses that are too short', () => {
      const result = validateStellarAddress('GA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJ');
      expect(result.valid).toBe(false);
      expect(result.error).toMatch(/invalid.*format/i);
    });

    it('rejects addresses that are too long', () => {
      const result = validateStellarAddress('GA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJVSGZZ');
      expect(result.valid).toBe(false);
      expect(result.error).toMatch(/invalid.*format/i);
    });

    it('rejects addresses with invalid characters', () => {
      const result = validateStellarAddress('GA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJVSG0');
      expect(result.valid).toBe(false);
      expect(result.error).toMatch(/invalid.*format/i);
    });

    it('rejects lowercase addresses', () => {
      const result = validateStellarAddress('ga7qynf7sowq3glr2bgmzehxavirza4kvwltjjfc7mgxua74p7ujvsgz');
      expect(result.valid).toBe(false);
      expect(result.error).toMatch(/invalid.*format/i);
    });
  });
});

describe('validateWalletAddress', () => {
  it('accepts a valid G-prefixed wallet address', () => {
    const result = validateWalletAddress('GA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJVSGZ');
    expect(result.valid).toBe(true);
    expect(result.error).toBeUndefined();
  });

  it('trims surrounding whitespace on valid wallet addresses', () => {
    const result = validateWalletAddress('  GA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJVSGZ  ');
    expect(result.valid).toBe(true);
  });

  it('rejects empty or whitespace-only input', () => {
    expect(validateWalletAddress('')).toEqual({ valid: false, error: 'Wallet address is required' });
    expect(validateWalletAddress('   ')).toEqual({ valid: false, error: 'Wallet address is required' });
  });

  it('rejects contract C-prefixed addresses and malformed values', () => {
    expect(validateWalletAddress('CA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJUWDA').valid).toBe(false);
    expect(validateWalletAddress('GSHORT').valid).toBe(false);
  });
});

describe('validateStellarContractAddress', () => {
  describe('valid contract addresses', () => {
    it('accepts a valid C-prefixed contract address', () => {
      const result = validateStellarContractAddress('CA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJUWDA');
      expect(result.valid).toBe(true);
      expect(result.error).toBeUndefined();
    });

    it('accepts another valid C-prefixed contract address', () => {
      const result = validateStellarContractAddress('CCV2F3HHPJ5KQWZIQYBXLF3D5XDY4D5MHKXZ4FFLFKSKNIOGOHYRFTMP');
      expect(result.valid).toBe(true);
      expect(result.error).toBeUndefined();
    });
  });

  describe('missing or empty input', () => {
    it('rejects an empty string', () => {
      const result = validateStellarContractAddress('');
      expect(result.valid).toBe(false);
      expect(result.error).toMatch(/required/i);
    });

    it('rejects a whitespace-only string', () => {
      const result = validateStellarContractAddress('   ');
      expect(result.valid).toBe(false);
      expect(result.error).toMatch(/required/i);
    });
  });

  describe('invalid contract addresses', () => {
    it('rejects G-prefixed public keys', () => {
      const result = validateStellarContractAddress('GA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJVSGZ');
      expect(result.valid).toBe(false);
      expect(result.error).toMatch(/invalid.*contract.*address/i);
    });

    it('rejects addresses that are too short', () => {
      const result = validateStellarContractAddress('CA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJ');
      expect(result.valid).toBe(false);
      expect(result.error).toMatch(/invalid.*contract.*address/i);
    });

    it('rejects addresses with wrong prefix', () => {
      const result = validateStellarContractAddress('BA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJVSGZ');
      expect(result.valid).toBe(false);
      expect(result.error).toMatch(/invalid.*contract.*address/i);
    });

    it('rejects addresses with invalid characters', () => {
      const result = validateStellarContractAddress('CA7QYNF7SOWQ3GLR2BGMZEHXAVIRZA4KVWLTJJFC7MGXUA74P7UJVSG0');
      expect(result.valid).toBe(false);
      expect(result.error).toMatch(/invalid.*contract.*address/i);
    });
  });
});

describe('validateDuration (issue #151)', () => {
  it('exposes the contract minimum as 300 seconds', () => {
    expect(MIN_POOL_DURATION_SECS).toBe(300);
  });

  it('rejects 0 with a "greater than 0" error', () => {
    const result = validateDuration(0);
    expect(result.valid).toBe(false);
    expect(result.error).toMatch(/greater than 0/i);
  });

  it('rejects a negative duration', () => {
    const result = validateDuration(-1);
    expect(result.valid).toBe(false);
  });

  it('rejects a duration just below the contract minimum', () => {
    const result = validateDuration(MIN_POOL_DURATION_SECS - 1);
    expect(result.valid).toBe(false);
    expect(result.error).toMatch(/at least 300 seconds/i);
  });

  it('accepts a duration exactly at the contract minimum', () => {
    const result = validateDuration(MIN_POOL_DURATION_SECS);
    expect(result.valid).toBe(true);
    expect(result.error).toBeUndefined();
  });

  it('accepts a typical duration well above the minimum', () => {
    const result = validateDuration(3600);
    expect(result.valid).toBe(true);
  });

  it('rejects a duration above the soft upper bound', () => {
    const result = validateDuration(MAX_POOL_DURATION_SECS + 1);
    expect(result.valid).toBe(false);
    expect(result.error).toMatch(/less than/i);
  });

  it('accepts a duration exactly at the upper bound', () => {
    const result = validateDuration(MAX_POOL_DURATION_SECS);
    expect(result.valid).toBe(true);
  });
});

describe('metadata length validation (issue #154)', () => {
  it('rejects title above contract max length', () => {
    const result = validatePoolTitle('T'.repeat(MAX_TITLE_LENGTH + 1));
    expect(result.valid).toBe(false);
    expect(result.error).toMatch(/100.*fewer/i);
  });

  it('rejects description above contract max length', () => {
    const result = validatePoolDescription('D'.repeat(MAX_DESCRIPTION_LENGTH + 1));
    expect(result.valid).toBe(false);
    expect(result.error).toMatch(/1000.*fewer/i);
  });

  it('rejects outcome above contract max length', () => {
    const result = validateOutcome('A'.repeat(MAX_OUTCOME_LENGTH + 1));
    expect(result.valid).toBe(false);
    expect(result.error).toMatch(/50.*fewer/i);
  });
});

describe('validateOutcomesList (issue #1001)', () => {
  it('rejects fewer than two outcomes', () => {
    const result = validateOutcomesList(['Yes']);
    expect(result.valid).toBe(false);
  });

  it('accepts a two-outcome pool', () => {
    const result = validateOutcomesList(['Yes', 'No']);
    expect(result.valid).toBe(true);
  });

  it('accepts a 20-outcome pool (contract maximum)', () => {
    const outcomes = Array.from({ length: MAX_OUTCOME_COUNT }, (_, i) => `Option ${i + 1}`);
    const result = validateOutcomesList(outcomes);
    expect(result.valid).toBe(true);
  });

  it('rejects more than 20 outcomes', () => {
    const outcomes = Array.from({ length: MAX_OUTCOME_COUNT + 1 }, (_, i) => `Option ${i + 1}`);
    const result = validateOutcomesList(outcomes);
    expect(result.valid).toBe(false);
    expect(result.error).toMatch(/at most 20/i);
  });

  it('rejects duplicate outcomes', () => {
    const result = validateOutcomesList(['Yes', 'yes']);
    expect(result.valid).toBe(false);
    expect(result.error).toMatch(/unique/i);
  });

  it('rejects an invalid outcome label', () => {
    const result = validateOutcomesList(['Yes', 'x']);
    expect(result.valid).toBe(false);
  });
});

describe('clampBetAmount', () => {
  it('returns the requested amount when it is within every limit', () => {
    expect(clampBetAmount(2, { minBet: 0.1, maxBet: 5, balance: 100 })).toBe(2);
  });

  it('raises an amount below the pool minimum up to the minimum', () => {
    // A quick-select button picking 10% of a 20 XLM wallet on a pool with a
    // 5 XLM minimum used to produce 2 XLM, which failed validation.
    expect(clampBetAmount(2, { minBet: 5, maxBet: 50, balance: 20 })).toBe(5);
  });

  it('lowers an amount above the pool maximum down to the maximum', () => {
    expect(clampBetAmount(20, { minBet: 0.1, maxBet: 5, balance: 100 })).toBe(5);
  });

  it('never exceeds the wallet balance', () => {
    expect(clampBetAmount(50, { minBet: 0.1, maxBet: 100, balance: 12.5 })).toBe(12.5);
  });

  it('returns null when the balance is below the pool minimum', () => {
    expect(clampBetAmount(1, { minBet: 5, maxBet: 50, balance: 2 })).toBeNull();
  });

  it('returns null for a non-positive or non-finite amount', () => {
    expect(clampBetAmount(0, { minBet: 0.1, balance: 10 })).toBeNull();
    expect(clampBetAmount(-3, { minBet: 0.1, balance: 10 })).toBeNull();
    expect(clampBetAmount(Number.NaN, { minBet: 0.1, balance: 10 })).toBeNull();
  });

  it('treats missing limits as unbounded', () => {
    expect(clampBetAmount(7.5, {})).toBe(7.5);
  });

  it('rounds down to two decimals so the amount never exceeds the cap', () => {
    expect(clampBetAmount(1.239, { minBet: 0.1, maxBet: 1.1, balance: 100 })).toBe(1.1);
    expect(clampBetAmount(0.129, { minBet: 0.1, balance: 100 })).toBe(0.12);
  });
});

describe('validateSlippage (issue #1660)', () => {
  it('exports the documented range and default', () => {
    expect(MIN_SLIPPAGE_PERCENT).toBe(0.01);
    expect(MAX_SLIPPAGE_PERCENT).toBe(5);
    expect(DEFAULT_SLIPPAGE_PERCENT).toBe(0.5);
  });

  it.each([
    ['', false, /required/i],
    ['   ', false, /required/i],
    [-1, false, /greater than 0/i],
    [0, false, /greater than 0/i],
    [0.005, false, /at least 0\.01%/i],
    [0.01, true, undefined],
    [0.5, true, undefined],
    [5, true, undefined],
    [5.01, false, /5% or less/i],
    [Number.NaN, false, /must be a number/i],
    [Number.POSITIVE_INFINITY, false, /must be a number/i],
  ] as Array<[string | number, boolean, RegExp | undefined]>)(
    'validates slippage %s',
    (value, valid, errorMatch) => {
      const result = validateSlippage(value);
      expect(result.valid).toBe(valid);
      if (errorMatch) {
        expect(result.error).toMatch(errorMatch);
      } else {
        expect(result.error).toBeUndefined();
      }
    }
  );
});
