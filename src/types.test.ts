import { describe, expect, it } from 'vitest';
import { makeDemo } from './demo';
import { defaultSettings, isIdle, nodeStatus } from './types';

describe('resource availability', () => {
  it('excludes stale, offline and incomplete readings', () => {
    const node = makeDemo().nodes[0];
    const card = node.sample!.devices[2];
    expect(isIdle(card, node, defaultSettings)).toBe(true);
    expect(isIdle({ ...card, utilization: null }, node, defaultSettings)).toBe(false);
    expect(isIdle({ ...card, processCount: null }, node, defaultSettings)).toBe(false);
    expect(isIdle(card, { ...node, status: 'offline' }, defaultSettings)).toBe(false);
    expect(isIdle(card, node, defaultSettings, node.sample!.timestamp + 61)).toBe(false);
    expect(nodeStatus({ ...node, sample: null }, defaultSettings)).toBe('unknown');
  });
  it('does not treat low utilization or reserved memory alone as idle', () => {
    const node = makeDemo().nodes[3];
    expect(isIdle(node.sample!.devices[0], node, defaultSettings)).toBe(false);
    const card = { ...node.sample!.devices[0], memoryUsedMb: 100 };
    expect(isIdle(card, node, defaultSettings)).toBe(true);
    expect(isIdle({ ...card, healthy: null }, node, defaultSettings)).toBe(false);
    expect(isIdle({ ...card, temperature: 90 }, node, defaultSettings)).toBe(false);
    expect(isIdle({ ...card, processCount: 1 }, node, defaultSettings)).toBe(false);
  });
});
