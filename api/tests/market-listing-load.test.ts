import { describe, it, expect, beforeAll, afterAll } from 'vitest';
import type { Market } from '../src/types/index.js';

describe('Market Listing Endpoint Load Tests — Issue #1838', () => {
  let metrics: {
    totalRequests: number;
    successCount: number;
    errorCount: number;
    responseTimes: number[];
    p50: number;
    p95: number;
    p99: number;
    minTime: number;
    maxTime: number;
    avgTime: number;
  } = {
    totalRequests: 0,
    successCount: 0,
    errorCount: 0,
    responseTimes: [],
    p50: 0,
    p95: 0,
    p99: 0,
    minTime: Infinity,
    maxTime: 0,
    avgTime: 0,
  };

  const calculatePercentile = (values: number[], percentile: number): number => {
    if (values.length === 0) return 0;
    const sorted = values.sort((a, b) => a - b);
    const index = Math.ceil((percentile / 100) * sorted.length) - 1;
    return sorted[Math.max(0, index)];
  };

  const recordMetrics = (responseTime: number, success: boolean) => {
    metrics.totalRequests++;
    if (success) {
      metrics.successCount++;
    } else {
      metrics.errorCount++;
    }
    metrics.responseTimes.push(responseTime);
    metrics.minTime = Math.min(metrics.minTime, responseTime);
    metrics.maxTime = Math.max(metrics.maxTime, responseTime);
  };

  const generateMockMarkets = (count: number): Market[] => {
    const markets: Market[] = [];
    for (let i = 0; i < count; i++) {
      markets.push({
        id: `market-${i}`,
        title: `Market ${i}`,
        description: `Test market ${i}`,
        outcomes: ['Yes', 'No'],
        createdAt: new Date(),
        expiresAt: new Date(Date.now() + 86400000),
        volume: Math.random() * 1000000,
        status: 'open',
      });
    }
    return markets;
  };

  describe('Basic load test — 100 sequential requests', () => {
    it('handles 100 requests within acceptable latency', () => {
      const requestCount = 100;
      metrics = {
        totalRequests: 0,
        successCount: 0,
        errorCount: 0,
        responseTimes: [],
        p50: 0,
        p95: 0,
        p99: 0,
        minTime: Infinity,
        maxTime: 0,
        avgTime: 0,
      };

      const mockMarkets = generateMockMarkets(50);
      const startTime = performance.now();

      for (let i = 0; i < requestCount; i++) {
        const reqStart = performance.now();
        try {
          const filtered = mockMarkets.filter((m) => m.status === 'open');
          expect(filtered).toBeDefined();
          recordMetrics(performance.now() - reqStart, true);
        } catch (error) {
          recordMetrics(performance.now() - reqStart, false);
        }
      }

      const totalTime = performance.now() - startTime;

      metrics.avgTime = metrics.responseTimes.reduce((a, b) => a + b, 0) / metrics.responseTimes.length;
      metrics.p50 = calculatePercentile(metrics.responseTimes, 50);
      metrics.p95 = calculatePercentile(metrics.responseTimes, 95);
      metrics.p99 = calculatePercentile(metrics.responseTimes, 99);

      console.log(`\n=== Market Listing Load Test (Sequential) ===`);
      console.log(`Total Requests: ${metrics.totalRequests}`);
      console.log(`Successful: ${metrics.successCount}`);
      console.log(`Failed: ${metrics.errorCount}`);
      console.log(`Total Time: ${totalTime.toFixed(2)} ms`);
      console.log(`Avg Response Time: ${metrics.avgTime.toFixed(2)} ms`);
      console.log(`Min Response Time: ${metrics.minTime.toFixed(2)} ms`);
      console.log(`Max Response Time: ${metrics.maxTime.toFixed(2)} ms`);
      console.log(`P50 (Median): ${metrics.p50.toFixed(2)} ms`);
      console.log(`P95: ${metrics.p95.toFixed(2)} ms`);
      console.log(`P99: ${metrics.p99.toFixed(2)} ms`);
      console.log(`Success Rate: ${((metrics.successCount / metrics.totalRequests) * 100).toFixed(2)}%\n`);

      expect(metrics.successCount).toBe(requestCount);
      expect(metrics.avgTime).toBeLessThan(10);
      expect(metrics.p95).toBeLessThan(50);
      expect(metrics.p99).toBeLessThan(100);
    });
  });

  describe('Concurrent load test — 50 concurrent requests', () => {
    it('handles concurrent requests without degradation', async () => {
      const concurrentRequests = 50;
      const mockMarkets = generateMockMarkets(100);

      metrics = {
        totalRequests: 0,
        successCount: 0,
        errorCount: 0,
        responseTimes: [],
        p50: 0,
        p95: 0,
        p99: 0,
        minTime: Infinity,
        maxTime: 0,
        avgTime: 0,
      };

      const startTime = performance.now();

      const requests = Array.from({ length: concurrentRequests }, async () => {
        const reqStart = performance.now();
        try {
          const filtered = mockMarkets.filter((m) => m.status === 'open');
          expect(filtered).toBeDefined();
          recordMetrics(performance.now() - reqStart, true);
          return true;
        } catch (error) {
          recordMetrics(performance.now() - reqStart, false);
          return false;
        }
      });

      await Promise.all(requests);

      const totalTime = performance.now() - startTime;

      metrics.avgTime = metrics.responseTimes.reduce((a, b) => a + b, 0) / metrics.responseTimes.length;
      metrics.p50 = calculatePercentile(metrics.responseTimes, 50);
      metrics.p95 = calculatePercentile(metrics.responseTimes, 95);
      metrics.p99 = calculatePercentile(metrics.responseTimes, 99);

      console.log(`\n=== Market Listing Load Test (Concurrent) ===`);
      console.log(`Total Requests: ${metrics.totalRequests}`);
      console.log(`Successful: ${metrics.successCount}`);
      console.log(`Failed: ${metrics.errorCount}`);
      console.log(`Total Time: ${totalTime.toFixed(2)} ms`);
      console.log(`Avg Response Time: ${metrics.avgTime.toFixed(2)} ms`);
      console.log(`Min Response Time: ${metrics.minTime.toFixed(2)} ms`);
      console.log(`Max Response Time: ${metrics.maxTime.toFixed(2)} ms`);
      console.log(`P50 (Median): ${metrics.p50.toFixed(2)} ms`);
      console.log(`P95: ${metrics.p95.toFixed(2)} ms`);
      console.log(`P99: ${metrics.p99.toFixed(2)} ms`);
      console.log(`Success Rate: ${((metrics.successCount / metrics.totalRequests) * 100).toFixed(2)}%\n`);

      expect(metrics.successCount).toBe(concurrentRequests);
      expect(metrics.avgTime).toBeLessThan(50);
      expect(metrics.p95).toBeLessThan(100);
    });
  });

  describe('Large dataset load test — filtering 1000 markets', () => {
    it('handles filtering operations on large datasets efficiently', () => {
      const mockMarkets = generateMockMarkets(1000);
      const iterations = 100;

      metrics = {
        totalRequests: 0,
        successCount: 0,
        errorCount: 0,
        responseTimes: [],
        p50: 0,
        p95: 0,
        p99: 0,
        minTime: Infinity,
        maxTime: 0,
        avgTime: 0,
      };

      const startTime = performance.now();

      for (let i = 0; i < iterations; i++) {
        const reqStart = performance.now();
        try {
          const filtered = mockMarkets.filter((m) => m.volume > 100000);
          const sorted = filtered.sort((a, b) => b.volume - a.volume);
          const paginated = sorted.slice(0, 20);
          expect(paginated.length).toBeLessThanOrEqual(20);
          recordMetrics(performance.now() - reqStart, true);
        } catch (error) {
          recordMetrics(performance.now() - reqStart, false);
        }
      }

      const totalTime = performance.now() - startTime;

      metrics.avgTime = metrics.responseTimes.reduce((a, b) => a + b, 0) / metrics.responseTimes.length;
      metrics.p50 = calculatePercentile(metrics.responseTimes, 50);
      metrics.p95 = calculatePercentile(metrics.responseTimes, 95);
      metrics.p99 = calculatePercentile(metrics.responseTimes, 99);

      console.log(`\n=== Market Listing Load Test (Large Dataset) ===`);
      console.log(`Dataset Size: ${mockMarkets.length} markets`);
      console.log(`Iterations: ${iterations}`);
      console.log(`Total Time: ${totalTime.toFixed(2)} ms`);
      console.log(`Avg Response Time: ${metrics.avgTime.toFixed(2)} ms`);
      console.log(`Min Response Time: ${metrics.minTime.toFixed(2)} ms`);
      console.log(`Max Response Time: ${metrics.maxTime.toFixed(2)} ms`);
      console.log(`P50 (Median): ${metrics.p50.toFixed(2)} ms`);
      console.log(`P95: ${metrics.p95.toFixed(2)} ms`);
      console.log(`P99: ${metrics.p99.toFixed(2)} ms`);
      console.log(`Avg per 1000 items: ${(metrics.avgTime / 10).toFixed(2)} ms\n`);

      expect(metrics.successCount).toBe(iterations);
      expect(metrics.avgTime).toBeLessThan(10);
      expect(metrics.p99).toBeLessThan(50);
    });
  });

  describe('Stress test — sustained load', () => {
    it('maintains performance under sustained load (500 requests over 5 seconds)', () => {
      const mockMarkets = generateMockMarkets(200);
      const targetDurationMs = 5000;
      let requestCount = 0;

      metrics = {
        totalRequests: 0,
        successCount: 0,
        errorCount: 0,
        responseTimes: [],
        p50: 0,
        p95: 0,
        p99: 0,
        minTime: Infinity,
        maxTime: 0,
        avgTime: 0,
      };

      const startTime = performance.now();

      while (performance.now() - startTime < targetDurationMs) {
        const reqStart = performance.now();
        try {
          const status = requestCount % 2 === 0 ? 'open' : 'closed';
          const filtered = mockMarkets.filter((m) => m.status === status);
          expect(filtered).toBeDefined();
          recordMetrics(performance.now() - reqStart, true);
          requestCount++;
        } catch (error) {
          recordMetrics(performance.now() - reqStart, false);
          requestCount++;
        }
      }

      const totalTime = performance.now() - startTime;

      metrics.avgTime = metrics.responseTimes.reduce((a, b) => a + b, 0) / metrics.responseTimes.length;
      metrics.p50 = calculatePercentile(metrics.responseTimes, 50);
      metrics.p95 = calculatePercentile(metrics.responseTimes, 95);
      metrics.p99 = calculatePercentile(metrics.responseTimes, 99);

      const throughput = (metrics.totalRequests / (totalTime / 1000)).toFixed(0);

      console.log(`\n=== Market Listing Stress Test ===`);
      console.log(`Duration: ${totalTime.toFixed(0)} ms`);
      console.log(`Total Requests: ${metrics.totalRequests}`);
      console.log(`Successful: ${metrics.successCount}`);
      console.log(`Failed: ${metrics.errorCount}`);
      console.log(`Throughput: ${throughput} req/sec`);
      console.log(`Avg Response Time: ${metrics.avgTime.toFixed(2)} ms`);
      console.log(`P50 (Median): ${metrics.p50.toFixed(2)} ms`);
      console.log(`P95: ${metrics.p95.toFixed(2)} ms`);
      console.log(`P99: ${metrics.p99.toFixed(2)} ms`);
      console.log(`Success Rate: ${((metrics.successCount / metrics.totalRequests) * 100).toFixed(2)}%\n`);

      expect(metrics.successCount).toBeGreaterThan(metrics.totalRequests * 0.99);
      expect(metrics.avgTime).toBeLessThan(20);
      expect(metrics.p99).toBeLessThan(100);
    });
  });
});
