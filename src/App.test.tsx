import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { App } from './App';
import { defaultSettings } from './types';
import type { Dashboard, NodeConfig, ProbeResult } from './types';

const mocks = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ isTauri: () => true, invoke: mocks.invoke }));
let stored: Dashboard;
beforeEach(() => {
  stored = { nodes: [], alerts: [], settings: { ...defaultSettings }, storagePath: '/local/test-data' };
  mocks.invoke.mockReset();
  mocks.invoke.mockImplementation(async (command: string, args: Record<string, unknown>) => {
    if (command === 'dashboard') return structuredClone(stored);
    if (command === 'history') return [];
    if (command === 'save_node') {
      const config = { ...(args.config as NodeConfig), id: 'real-node' };
      stored.nodes = [{ config, status: 'unknown', sample: null, error: null, lastAttempt: null }];
      return config;
    }
    if (command === 'refresh_nodes') return stored;
    if (command === 'save_settings') { stored.settings = args.settings as Dashboard['settings']; return; }
    if (command === 'pause_sampling') return;
    throw new Error(`Unexpected command ${command}`);
  });
});
afterEach(cleanup);
const click = (name: string) => fireEvent.click(screen.getByRole('button', { name }));
async function open() { render(<App />); await screen.findByText('添加你的第一台计算节点'); }
function fillConnection() {
  fireEvent.change(screen.getByLabelText('节点名称'), { target: { value: '研发 & GPU (测试!)' } });
  fireEvent.change(screen.getByLabelText('主机地址'), { target: { value: '192.0.2.31' } });
  fireEvent.change(screen.getByLabelText('登录用户名'), { target: { value: 'operator' } });
}

describe('desktop flows', () => {
  it('validates inputs before issuing a connection request', async () => {
    await open(); click('添加节点'); click('测试连接');
    expect(screen.getByText('请输入节点名称')).toBeTruthy();
    expect(mocks.invoke.mock.calls.some(([command]) => command === 'test_connection')).toBe(false);
    fillConnection();
    fireEvent.change(screen.getByLabelText('主机地址'), { target: { value: '-oProxyCommand=invalid' } });
    click('测试连接');
    expect(screen.getByText('请输入主机名、IP 或 SSH 别名')).toBeTruthy();
    expect(mocks.invoke.mock.calls.some(([command]) => command === 'test_connection')).toBe(false);
  });

  it('requires explicit first-host confirmation and allows retry after failure', async () => {
    const existing = mocks.invoke.getMockImplementation()!;
    mocks.invoke.mockImplementation(async (command: string, args: Record<string, unknown>) => {
      if (command === 'test_connection') return { status: 'verify_host', message: '首次连接', token: 'test-token', keys: [{ host: '192.0.2.31', keyType: 'ssh-ed25519', publicKey: 'demo', fingerprint: 'SHA256:test-fingerprint' }], sample: null } satisfies ProbeResult;
      if (command === 'trust_host') return { status: 'failed', message: 'SSH 密钥认证失败', token: null, keys: [], sample: null } satisfies ProbeResult;
      return existing(command, args);
    });
    await open(); click('添加节点'); fillConnection(); click('测试连接');
    await screen.findByText('SHA256:test-fingerprint');
    expect((screen.getByRole('button', { name: '保存节点' }) as HTMLButtonElement).disabled).toBe(true);
    expect(mocks.invoke.mock.calls.some(([command]) => command === 'trust_host')).toBe(false);
    click('指纹一致，继续');
    await screen.findByText('SSH 密钥认证失败');
    expect((screen.getByRole('button', { name: '测试连接' }) as HTMLButtonElement).disabled).toBe(false);
    click('测试连接'); await screen.findByText('SHA256:test-fingerprint');
  });

  it('persists node configuration and triggers a real sample', async () => {
    await open(); click('添加节点'); fillConnection(); click('保存节点');
    await waitFor(() => expect(mocks.invoke.mock.calls.some(([command]) => command === 'save_node')).toBe(true));
    await screen.findByRole('heading', { name: '研发 & GPU (测试!)' });
    await waitFor(() => expect(mocks.invoke.mock.calls.some(([command, args]) => command === 'refresh_nodes' && args.ids[0] === 'real-node')).toBe(true));
    expect(stored.nodes[0].config.host).toBe('192.0.2.31');
  });

  it('keeps demo additions isolated from persisted nodes', async () => {
    await open(); click('真实节点'); click('添加节点'); fillConnection(); click('测试连接');
    await screen.findByText('SHA256:DemoFingerprintForPreviewOnly');
    click('指纹一致，继续'); click('保存节点');
    await screen.findByRole('heading', { name: '研发 & GPU (测试!)' });
    expect(mocks.invoke.mock.calls.some(([command]) => ['save_node', 'test_connection', 'trust_host'].includes(command))).toBe(false);
    click('演示模式');
    await screen.findByText('添加你的第一台计算节点');
    expect(stored.nodes).toHaveLength(0);
  });

  it('excludes hot devices from idle search', async () => {
    await open(); click('真实节点'); click('模拟面板');
    fireEvent.change(screen.getByLabelText('节点状态'), { target: { value: 'hot' } });
    click('关闭模拟面板'); click('空闲算力');
    const main = within(screen.getByRole('main'));
    expect(main.queryByRole('button', { name: 'A100 · 训练集群' })).toBeNull();
    expect(main.getByRole('button', { name: 'RTX 4090 · 推理服务' })).toBeTruthy();
  });

  it('saves preferences and sends pause requests to the native sampler', async () => {
    await open(); click('偏好设置');
    fireEvent.change(screen.getByLabelText('界面主题'), { target: { value: 'light' } });
    await waitFor(() => expect(stored.settings.theme).toBe('light'));
    click('暂停采样');
    await screen.findByRole('button', { name: '恢复采样' });
    expect(mocks.invoke).toHaveBeenCalledWith('pause_sampling', { paused: true });
  });

  it('does not disable the toolbar while background sampling runs', async () => {
    vi.useFakeTimers();
    try {
      const existing = mocks.invoke.getMockImplementation()!;
      render(<App />);
      await vi.advanceTimersByTimeAsync(100);
      let pendingPolls = 0;
      mocks.invoke.mockImplementation(async (command: string, args: Record<string, unknown>) => {
        if (command === 'dashboard' && pendingPolls++ > 0) {
          await new Promise<void>(resolve => setTimeout(resolve, 2000));
          return stored;
        }
        return existing(command, args);
      });
      await vi.advanceTimersByTimeAsync(3200);
      expect(pendingPolls).toBeGreaterThan(0);
      for (const name of ['刷新', '添加节点', '真实节点']) {
        expect((screen.getByRole('button', { name }) as HTMLButtonElement).disabled).toBe(false);
      }
      expect(screen.queryByText('采样中')).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });
});
