/**
 * Centralized logging utility
 * Provides consistent logging across the application
 */

export enum LogLevel {
  DEBUG = 'DEBUG',
  INFO = 'INFO',
  WARN = 'WARN',
  ERROR = 'ERROR',
}

export interface RequestCorrelationMetadata {
  correlationId: string;
  requestId?: string;
}

interface LogEntry {
  timestamp: string;
  level: LogLevel;
  message: string;
  context?: string;
  correlationId?: string;
  requestId?: string;
  data?: unknown;
}

type CorrelationProvider = () => RequestCorrelationMetadata | undefined;

const GLOBAL_CORRELATION_KEY = '__predinexWebCorrelationProvider';

export function registerCorrelationProvider(provider: CorrelationProvider): void {
  (globalThis as Record<string, unknown>)[GLOBAL_CORRELATION_KEY] = provider;
}

function activeCorrelation(): RequestCorrelationMetadata | undefined {
  const provider = (globalThis as Record<string, unknown>)[GLOBAL_CORRELATION_KEY];
  return typeof provider === 'function' ? (provider as CorrelationProvider)() : undefined;
}

class Logger {
  private isDevelopment = process.env.NODE_ENV === 'development';
  private logs: LogEntry[] = [];
  private maxLogs = 1000;

  /**
   * Log debug message
   */
  debug(message: string, context?: string, data?: unknown): void {
    this.log(LogLevel.DEBUG, message, context, data);
  }

  info(message: string, context?: string, data?: unknown): void {
    this.log(LogLevel.INFO, message, context, data);
  }

  warn(message: string, context?: string, data?: unknown): void {
    this.log(LogLevel.WARN, message, context, data);
  }

  error(message: string, context?: string, data?: unknown): void {
    this.log(LogLevel.ERROR, message, context, data);
  }

  private log(level: LogLevel, message: string, context?: string, data?: unknown): void {
    const correlation = activeCorrelation();
    const entry: LogEntry = {
      timestamp: new Date().toISOString(),
      level,
      message,
      context,
      ...(correlation
        ? {
            correlationId: correlation.correlationId,
            ...(correlation.requestId ? { requestId: correlation.requestId } : {}),
          }
        : {}),
      data,
    };

    this.logs.push(entry);

    // Keep logs array size manageable
    if (this.logs.length > this.maxLogs) {
      this.logs = this.logs.slice(-this.maxLogs);
    }

    // Console output in development or correlated server logs
    if (this.isDevelopment || correlation) {
      const corrPrefix = correlation ? `[correlationId=${correlation.correlationId}] ` : '';
      const prefix = context ? `[${context}]` : '';
      const logFn = this.getConsoleFn(level);
      logFn(`${corrPrefix}${prefix} ${message}`.trim(), data);
    }
  }

  /**
   * Get appropriate console function for log level
   */
  private getConsoleFn(level: LogLevel): typeof console.log {
    switch (level) {
      case LogLevel.DEBUG:
        return console.debug;
      case LogLevel.INFO:
        return console.info;
      case LogLevel.WARN:
        return console.warn;
      case LogLevel.ERROR:
        return console.error;
      default:
        return console.log;
    }
  }

  /**
   * Get all logs
   */
  getLogs(): LogEntry[] {
    return [...this.logs];
  }

  /**
   * Get logs by level
   */
  getLogsByLevel(level: LogLevel): LogEntry[] {
    return this.logs.filter(log => log.level === level);
  }

  /**
   * Get logs by context
   */
  getLogsByContext(context: string): LogEntry[] {
    return this.logs.filter(log => log.context === context);
  }

  /**
   * Clear all logs
   */
  clearLogs(): void {
    this.logs = [];
  }

  /**
   * Export logs as JSON
   */
  exportLogs(): string {
    return JSON.stringify(this.logs, null, 2);
  }

  /**
   * Export logs as CSV
   */
  exportLogsAsCSV(): string {
    const headers = ['Timestamp', 'Level', 'Message', 'Context', 'Data'];
    const rows = this.logs.map(log => [
      log.timestamp,
      log.level,
      log.message,
      log.context || '',
      JSON.stringify(log.data || ''),
    ]);

    const csv = [
      headers.join(','),
      ...rows.map(row => row.map(cell => `"${cell}"`).join(',')),
    ].join('\n');

    return csv;
  }
}

// Export singleton instance
export const logger = new Logger();

/**
 * Create a scoped logger for a specific context
 */
export function createScopedLogger(context: string) {
  return {
    debug: (message: string, data?: unknown) => logger.debug(message, context, data),
    info: (message: string, data?: unknown) => logger.info(message, context, data),
    warn: (message: string, data?: unknown) => logger.warn(message, context, data),
    error: (message: string, data?: unknown) => logger.error(message, context, data),
  };
}
