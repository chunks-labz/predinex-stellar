/**
 * Authentication and Role-Based Authorization Middleware.
 *
 * Provides both the `AuthValidator` helper (API-key -> role resolution and
 * HMAC payload signing) and Express middleware wrappers (`authMiddleware`,
 * `requireRole`, `requireAdmin`) so routes can enforce authentication.
 * Previously these helpers were exported from the package barrel but never
 * applied to any route (see #1196).
 */

import { createHmac, timingSafeEqual } from 'crypto';
import type { NextFunction, Request, Response } from 'express';
import { logger } from '../lib/logger.js';
import { getRequestCorrelationId } from './request-context.js';

export type UserRole = 'User' | 'ComplianceOfficer' | 'Assessor' | 'Admin';

export interface AuthContext {
  apiKey?: string;
  role: UserRole;
  subjectAddress?: string;
}

/**
 * Secrets that have been published in this repository. Anyone can compute a
 * valid signature with them, so they are rejected wherever they turn up
 * (issue #1301).
 */
const PUBLIC_DEFAULT_SECRETS: ReadonlySet<string> = new Set([
  'stellar-lend-production-secret-key-32b',
]);

export class AuthValidator {
  private adminKeys = new Set<string>();
  private officerKeys = new Set<string>();
  private assessorKeys = new Set<string>();
  private userKeys = new Map<string, string>();
  private secretKey: string;

  /**
   * There is deliberately no default: a missing secret must fail loudly rather
   * than silently fall back to a value that is known to everyone.
   */
  constructor(secretKey: string) {
    if (typeof secretKey !== 'string' || secretKey.trim().length === 0) {
      throw new Error('AuthValidator requires a non-empty HMAC secret');
    }
    if (PUBLIC_DEFAULT_SECRETS.has(secretKey)) {
      throw new Error(
        'AuthValidator refuses a publicly known default secret; generate a random AUTH_SECRET'
      );
    }
    this.secretKey = secretKey;
  }

  public registerKey(apiKey: string, role: UserRole): void {
    if (role === 'Admin') this.adminKeys.add(apiKey);
    if (role === 'ComplianceOfficer') this.officerKeys.add(apiKey);
    if (role === 'Assessor') this.assessorKeys.add(apiKey);
  }

  /** Register a user API key bound to exactly one Stellar account address. */
  public registerUserKey(apiKey: string, subjectAddress: string): void {
    const normalizedKey = apiKey.trim();
    if (!normalizedKey || !/^G[A-Z2-7]{55}$/.test(subjectAddress)) {
      throw new Error('User API keys require a non-empty key and a valid Stellar account address');
    }
    if (
      this.adminKeys.has(normalizedKey) ||
      this.officerKeys.has(normalizedKey) ||
      this.assessorKeys.has(normalizedKey) ||
      this.userKeys.has(normalizedKey)
    ) {
      throw new Error('API key is already registered');
    }
    this.userKeys.set(normalizedKey, subjectAddress);
  }

  /** True when `apiKey` was registered for any role (a verified identity). */
  public isRegisteredKey(apiKey: string): boolean {
    return (
      this.adminKeys.has(apiKey) ||
      this.officerKeys.has(apiKey) ||
      this.assessorKeys.has(apiKey) ||
      this.userKeys.has(apiKey)
    );
  }

  public authenticate(headers: Record<string, string | undefined>): AuthContext {
    const apiKey = headers['x-api-key'];
    if (!apiKey) {
      return { role: 'User' };
    }

    if (this.adminKeys.has(apiKey)) {
      return { apiKey, role: 'Admin' };
    }
    if (this.officerKeys.has(apiKey)) {
      return { apiKey, role: 'ComplianceOfficer' };
    }
    if (this.assessorKeys.has(apiKey)) {
      return { apiKey, role: 'Assessor' };
    }
    const subjectAddress = this.userKeys.get(apiKey);
    if (subjectAddress) {
      return { apiKey, role: 'User', subjectAddress };
    }

    return { apiKey, role: 'User' };
  }

  public verifySignature(payload: string, signature: string): boolean {
    if (!signature.startsWith('sha256=')) {
      return false;
    }
    const expected = 'sha256=' + createHmac('sha256', this.secretKey).update(payload).digest('hex');
    if (expected.length !== signature.length) {
      return false;
    }
    return timingSafeEqual(Buffer.from(expected), Buffer.from(signature));
  }

  public signPayload(payload: string): string {
    return 'sha256=' + createHmac('sha256', this.secretKey).update(payload).digest('hex');
  }
}

/**
 * Reads the HMAC secret from `AUTH_SECRET`. Throws when it is missing or blank
 * so a misconfigured deployment refuses to start instead of signing with a
 * guessable key (issue #1301).
 */
export function resolveAuthSecret(env: NodeJS.ProcessEnv = process.env): string {
  const secret = env.AUTH_SECRET;
  if (!secret || secret.trim().length === 0) {
    throw new Error(
      'AUTH_SECRET is not set. Set it to a long random value (for example `openssl rand -hex 32`); see api/.env.example.'
    );
  }
  return secret;
}

/**
 * Shared validator instance wired to Express middleware below.
 * API keys are loaded from the environment so operators can harden the API
 * without code changes:
 *   ADMIN_API_KEYS, OFFICER_API_KEYS, ASSESSOR_API_KEYS (comma-separated)
 *   AUTH_SECRET (required; there is no fallback)
 */
function loadKeysFromEnv(value: string | undefined): string[] {
  if (!value) return [];
  return value
    .split(',')
    .map((k) => k.trim())
    .filter((k) => k.length > 0);
}

export const sharedAuthValidator = new AuthValidator(resolveAuthSecret());

for (const key of loadKeysFromEnv(process.env.ADMIN_API_KEYS)) {
  sharedAuthValidator.registerKey(key, 'Admin');
}
for (const key of loadKeysFromEnv(process.env.OFFICER_API_KEYS)) {
  sharedAuthValidator.registerKey(key, 'ComplianceOfficer');
}
for (const key of loadKeysFromEnv(process.env.ASSESSOR_API_KEYS)) {
  sharedAuthValidator.registerKey(key, 'Assessor');
}
for (const entry of loadKeysFromEnv(process.env.USER_API_KEYS)) {
  const separator = entry.indexOf('=');
  if (separator <= 0 || separator === entry.length - 1) {
    throw new Error('USER_API_KEYS entries must use the format apiKey=STELLAR_ADDRESS');
  }
  sharedAuthValidator.registerUserKey(
    entry.slice(0, separator).trim(),
    entry.slice(separator + 1).trim()
  );
}

/**
 * Attach `req.auth` for every request. Never blocks — use `requireRole`
 * after it to enforce authorization on sensitive routes.
 * 
 * Security: Only accepts API keys from the x-api-key header. Query-string
 * keys are rejected to prevent leakage via logs, browser history, and
 * Referer headers (see #1293).
 */
export function authMiddleware(
  req: Request,
  _res: Response,
  next: NextFunction
): void {
  const apiKey = req.headers['x-api-key'] as string | undefined;
  const ctx = sharedAuthValidator.authenticate(
    apiKey ? { 'x-api-key': apiKey } : {}
  );
  (req as any).auth = ctx;
  next();
}

/**
 * Enforce that the caller holds one of the allowed roles.
 * Returns 401 when the role check fails.
 * 
 * Security: Always re-derives the auth context from the header rather than
 * trusting a pre-attached context. This prevents privilege escalation if
 * an earlier middleware attached a context with an elevated role (see #1293).
 */
export function requireRole(roles: UserRole[]) {
  return (req: Request, res: Response, next: NextFunction): void => {
    // Always re-authenticate from the header; never trust pre-attached context
    const apiKey = req.headers['x-api-key'] as string | undefined;
    const ctx = sharedAuthValidator.authenticate(
      apiKey ? { 'x-api-key': apiKey } : {}
    );
    (req as any).auth = ctx;
    
    if (!roles.includes(ctx.role)) {
      const correlationId = getRequestCorrelationId(res);
      logger.warn('auth_unauthorized', {
        requiredRoles: roles,
        actualRole: ctx.role,
      });
      res.status(401).json({
        success: false,
        error: {
          code: 'UNAUTHORIZED',
          message: `Requires one of roles: ${roles.join(', ')}`,
          ...(correlationId ? { correlationId } : {}),
        },
        timestamp: new Date().toISOString(),
      });
      return;
    }
    next();
  };
}

/** Shorthand for admin-only routes (emergency controls, etc). */
export const requireAdmin = requireRole(['Admin']);

/** Shorthand for compliance officer + admin routes. */
export const requireComplianceOfficer = requireRole([
  'Admin',
  'ComplianceOfficer',
]);
