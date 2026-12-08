export interface NodeConfig {
  id: string;
  name: string;
  host: string;
  port: number;
  username: string;
  identityFile: string | null;
  sshAlias: boolean;
  accelerator: 'auto' | 'nvidia' | 'ascend' | 'cpu';
  platform: 'linux' | 'windows';
}
export interface Device {
  index: string;
  model: string;
  vendor: string;
  utilization: number | null;
  memoryUsedMb: number | null;
  memoryTotalMb: number | null;
  temperature: number | null;
  power: number | null;
  healthy: boolean | null;
  processCount: number | null;
}
export interface ComputeProcess { pid: string; name: string; user: string; deviceIndex: string; memoryMb: number | null }
export interface Sample {
  timestamp: number;
  os: string;
  cpuPercent: number | null;
  memoryUsedMb: number | null;
  memoryTotalMb: number | null;
  diskUsedGb: number | null;
  diskTotalGb: number | null;
  networkRxBps: number | null;
  networkTxBps: number | null;
  uptimeSeconds: number | null;
  devices: Device[];
  processes: ComputeProcess[];
  warnings: string[];
}
export interface NodeView { config: NodeConfig; status: string; error: string | null; lastAttempt: number | null; sample: Sample | null }
export interface Alert { id: number; nodeId: string; nodeName: string; kind: string; message: string; createdAt: number; resolvedAt: number | null; acknowledged: boolean }
export interface Settings { interval: number; temperature: number; theme: 'dark' | 'light'; notifications: boolean }
export interface Dashboard { nodes: NodeView[]; alerts: Alert[]; settings: Settings; storagePath: string }
export interface HostKey { host: string; keyType: string; publicKey: string; fingerprint: string }
export interface ProbeResult { status: 'connected' | 'verify_host' | 'failed'; message: string; token: string | null; keys: HostKey[]; sample: Sample | null }
export const defaultSettings: Settings = { interval: 20, temperature: 80, theme: 'dark', notifications: true };

export function nodeStatus(node: NodeView, settings: Settings, now = Date.now() / 1000) {
  if (node.status === 'offline') return 'offline';
  if (node.status === 'unknown') return 'unknown';
  if (!node.sample) return 'unknown';
  if (now - node.sample.timestamp > Math.max(60, settings.interval * 3)) return 'stale';
  return 'online';
}
export function isIdle(device: Device, node: NodeView, settings: Settings, now = Date.now() / 1000) {
  return nodeStatus(node, settings, now) === 'online'
    && device.utilization !== null && device.utilization < 5
    && device.memoryUsedMb !== null && device.memoryTotalMb !== null && device.memoryTotalMb > 0
    && device.memoryUsedMb <= Math.max(512, device.memoryTotalMb * .02)
    && device.processCount === 0 && device.healthy !== false
    && (device.vendor !== 'ascend' || device.healthy === true)
    && (device.temperature === null || device.temperature < settings.temperature);
}
export const idleCount = (node: NodeView, settings: Settings) => node.sample?.devices.filter(device => isIdle(device, node, settings)).length ?? 0;
export const percent = (used: number | null | undefined, total: number | null | undefined) => used !== null && used !== undefined && total && total > 0 ? used / total * 100 : null;
export const format = (value: number | null | undefined, suffix = '', decimals = 0) => value === null || value === undefined ? '—' : `${value.toFixed(decimals)}${suffix}`;
export const clock = (seconds: number | null | undefined) => seconds ? new Date(seconds * 1000).toLocaleTimeString('zh-CN', { hour12: false }) : '—';
export const dateTime = (seconds: number) => new Date(seconds * 1000).toLocaleString('zh-CN', { hour12: false });
