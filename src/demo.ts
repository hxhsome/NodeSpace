import type { Alert, Dashboard, Device, NodeConfig, NodeView, Sample } from './types';
import { defaultSettings } from './types';

const device = (index: string, model: string, vendor: string, utilization: number, used: number, total: number, temperature: number, processes = 0): Device => ({ index, model, vendor, utilization, memoryUsedMb: used * 1024, memoryTotalMb: total * 1024, temperature, power: utilization > 0 ? 210 : 28, healthy: true, processCount: processes });
const make = (id: string, name: string, accelerator: NodeConfig['accelerator'], devices: Device[], cpu: number, memory: number, os: string): NodeView => ({
  config: { id, name, host: `192.0.2.${21 + Number(id.slice(-1))}`, port: 22, username: 'operator', identityFile: null, sshAlias: false, accelerator, platform: os.startsWith('Windows') ? 'windows' : 'linux' },
  status: 'online', error: null, lastAttempt: Math.floor(Date.now() / 1000),
  sample: { timestamp: Math.floor(Date.now() / 1000), os, cpuPercent: cpu, memoryUsedMb: memory * 1024, memoryTotalMb: 128 * 1024, diskUsedGb: 184, diskTotalGb: 512, networkRxBps: 14 * 1024 ** 2, networkTxBps: 1.8 * 1024 ** 2, uptimeSeconds: 5 * 86400,
    devices, processes: devices.filter(card => card.processCount).map((card, index) => ({ pid: String(2480 + index), name: 'train_model.py', user: 'research', deviceIndex: card.index, memoryMb: card.memoryUsedMb })), warnings: [] },
});
export function makeDemo(): Dashboard {
  const nodes = [
    make('demo-1', 'A100 · 训练集群', 'nvidia', [device('0', 'A100 80GB', 'nvidia', 88, 62.4, 80, 67, 1), device('1', 'A100 80GB', 'nvidia', 76, 51.2, 80, 64, 1), device('2', 'A100 80GB', 'nvidia', 0, .2, 80, 32), device('3', 'A100 80GB', 'nvidia', 0, .2, 80, 31)], 43, 37, 'Ubuntu 22.04 · x86_64'),
    make('demo-2', 'RTX 4090 · 推理服务', 'nvidia', [device('0', 'RTX 4090', 'nvidia', 54, 18.3, 24, 58, 1), device('1', 'RTX 4090', 'nvidia', 0, .1, 24, 30)], 18, 24, 'Ubuntu 24.04 · x86_64'),
    make('demo-3', 'Atlas · 昇腾训练节点', 'ascend', [device('0.0', 'Ascend 910B', 'ascend', 68, 41.8, 64, 62, 1), device('1.0', 'Ascend 910B', 'ascend', 0, .4, 64, 35)], 27, 19, 'openEuler 22.03 · aarch64'),
    make('demo-4', 'Atlas 200 · 边缘推理', 'ascend', [device('0.0', 'Ascend 310B1', 'ascend', 0, 3.7, 11.3, 61)], 10, 9, 'Ubuntu 22.04 · aarch64'),
    make('demo-5', 'TDA4VM · C7x', 'auto', [], 4, 1, 'TI Edge AI · aarch64'),
    make('demo-6', 'RTX 3060 · 实验工作站', 'nvidia', [device('0', 'RTX 3060', 'nvidia', 38, 4.4, 12, 49, 1)], 12, 32, 'Windows 11 · x86_64'),
  ];
  nodes[4].sample!.warnings = ['C7x / MMA 指标待适配，当前仅展示系统资源。'];
  nodes[5].status = 'offline'; nodes[5].error = 'SSH 连接超时，保留最后一次采样'; nodes[5].sample!.timestamp -= 180;
  const alerts: Alert[] = [{ id: 1, nodeId: 'demo-6', nodeName: nodes[5].config.name, kind: 'offline', message: nodes[5].error, createdAt: Math.floor(Date.now() / 1000) - 180, resolvedAt: null, acknowledged: false }];
  return { nodes, alerts, settings: { ...defaultSettings }, storagePath: '演示数据仅保存在当前页面会话' };
}
export function demoHistory(node: NodeView, hours: number): Sample[] {
  if (!node.sample) return [];
  const now = Math.floor(Date.now() / 1000);
  return Array.from({ length: 90 }, (_, index) => ({ ...structuredClone(node.sample!), timestamp: now - hours * 3600 + index * hours * 3600 / 89, devices: node.sample!.devices.map(card => ({ ...card, utilization: card.utilization === null ? null : Math.max(0, Math.min(100, card.utilization + Math.sin(index * .63) * 13 + Math.cos(index * .27) * 8)) })) }));
}
