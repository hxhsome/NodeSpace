import { useCallback, useEffect, useRef, useState } from 'react';
import type { FormEvent, ReactNode } from 'react';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { Activity, ArrowLeft, Bell, Check, ChevronRight, Cpu, FolderKey, HardDrive, LayoutGrid, LoaderCircle, Pause, Play, Plus, RefreshCw, Search, Server, Settings as SettingsIcon, ShieldCheck, SlidersHorizontal, Terminal, Trash2, TriangleAlert, X, Zap } from 'lucide-react';
import type { Dashboard, Device, NodeConfig, NodeView, ProbeResult, Sample, Settings } from './types';
import { clock, dateTime, defaultSettings, format, idleCount, isIdle, nodeStatus, percent } from './types';
import { demoHistory, makeDemo } from './demo';
import { HistoryChart } from './Chart';

const desktop = isTauri();
const initial: Dashboard = { nodes: [], alerts: [], settings: defaultSettings, storagePath: '' };
const blankConfig = (): NodeConfig => ({ id: '', name: '', host: '', port: 22, username: '', identityFile: null, sshAlias: false, accelerator: 'auto', platform: 'linux' });
type Page = 'overview' | 'idle' | 'detail' | 'alerts' | 'settings';
type Notice = { id: number; message: string; kind: string };
function Badge({ children, tone = '' }: { children: ReactNode; tone?: string }) { return <span className={`tag ${tone}`}>{children}</span>; }
function DeviceCard({ device, node, settings }: { device: Device; node: NodeView; settings: Settings }) {
  const status = nodeStatus(node, settings);
  const idle = isIdle(device, node, settings);
  const hot = device.temperature !== null && device.temperature >= settings.temperature;
  const unknown = device.utilization === null || device.memoryUsedMb === null || device.processCount === null;
  const label = status !== 'online' ? '历史采样' : hot ? '高温' : device.healthy === false ? '健康异常' : unknown ? '指标不完整' : idle ? '空闲' : device.utilization! < 5 ? '内存 / 进程占用' : '计算中';
  const tone = status !== 'online' ? '' : hot || device.healthy === false ? 'orange' : idle ? 'green' : '';
  return <div className="device">
    <div className="device-title"><span>{device.vendor === 'ascend' ? 'NPU' : 'GPU'} {device.index} · {device.model}</span><span className={`device-state ${tone}`}>{label}</span></div>
    <div className="device-value"><strong className={tone}>{format(device.utilization, '%')}</strong><span>{device.vendor === 'ascend' ? 'AI Core' : 'GPU'} 利用率</span></div>
    <div className="progress"><span className={hot ? 'hot' : idle ? '' : 'busy'} style={{ width: `${device.utilization ?? 0}%` }} /></div>
    <div className="device-memory"><span>{device.vendor === 'ascend' ? '设备内存' : '显存'}</span><span>{format(device.memoryUsedMb === null ? null : device.memoryUsedMb / 1024, '', 1)} / {format(device.memoryTotalMb === null ? null : device.memoryTotalMb / 1024, ' GB', 1)}</span></div>
    <div className="device-meta"><span>{format(device.temperature, '°C')} · {format(device.power, ' W', 1)}</span><span>{device.processCount === null ? '进程未知' : `${device.processCount} 个计算进程`}</span></div>
  </div>;
}
function Modal({ title, children, footer, close, busy = false }: { title: string; children: ReactNode; footer: ReactNode; close: () => void; busy?: boolean }) {
  const panel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    panel.current?.focus();
    const handler = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !busy) close();
      if (event.key === 'Tab') {
        const elements = Array.from(panel.current?.querySelectorAll<HTMLElement>('button:not(:disabled),input,select,[tabindex="0"]') ?? []);
        const first = elements[0]; const last = elements.at(-1);
        if (event.shiftKey && (document.activeElement === first || document.activeElement === panel.current)) { event.preventDefault(); last?.focus(); }
        else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first?.focus(); }
      }
    };
    document.addEventListener('keydown', handler);
    return () => { document.removeEventListener('keydown', handler); previous?.focus(); };
  }, [close, busy]);
  return <div className="overlay"><div className="dialog" role="dialog" aria-modal="true" aria-labelledby="modal-title" tabIndex={-1} ref={panel}><div className="dialog-head"><h2 id="modal-title">{title}</h2><button className="icon-button" aria-label="关闭弹窗" onClick={close} disabled={busy}><X size={18} /></button></div><div className="dialog-body">{children}</div><div className="dialog-foot">{footer}</div></div></div>;
}

export function App() {
  const [real, setReal] = useState<Dashboard>(initial);
  const [demoData, setDemoData] = useState<Dashboard>(makeDemo);
  const [demo, setDemo] = useState(!desktop);
  const [page, setPage] = useState<Page>('overview');
  const [filter, setFilter] = useState('all');
  const [query, setQuery] = useState('');
  const [selected, setSelected] = useState<string>('');
  const [hours, setHours] = useState(1);
  const [history, setHistory] = useState<Sample[]>([]);
  const [historyError, setHistoryError] = useState('');
  const [chartDevice, setChartDevice] = useState('');
  const [pauseStates, setPauseStates] = useState({ demo: false, real: false });
  const paused = demo ? pauseStates.demo : pauseStates.real;
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState(desktop);
  const [notices, setNotices] = useState<Notice[]>([]);
  const [editor, setEditor] = useState<NodeConfig | null>(null);
  const [probe, setProbe] = useState<ProbeResult | null>(null);
  const [testing, setTesting] = useState(false);
  const [validation, setValidation] = useState<Record<string, string>>({});
  const [aliases, setAliases] = useState<string[]>([]);
  const [remove, setRemove] = useState<NodeView | null>(null);
  const [alertFilter, setAlertFilter] = useState('all');
  const [inspector, setInspector] = useState(false);
  const [simulationNode, setSimulationNode] = useState('demo-1');
  const [simulation, setSimulation] = useState('normal');
  const [connectionSimulation, setConnectionSimulation] = useState('success');
  const working = useRef(false);
  const knownAlertIds = useRef(new Set<number>());
  const mounted = useRef(true);
  const epoch = useRef(0);
  const latest = useRef({ demo, paused });
  latest.current = { demo, paused };
  const data = demo ? demoData : real;
  const current = data.nodes.find(node => node.config.id === selected);
  const settings = data.settings;
  const notify = useCallback((message: string, kind = '') => {
    const id = Date.now() + Math.random();
    setNotices(items => [...items.slice(-3), { id, message, kind }]);
    setTimeout(() => { if (mounted.current) setNotices(items => items.filter(item => item.id !== id)); }, 5000);
  }, []);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  useEffect(() => {
    if (!desktop) return;
    let active = true;
    invoke<Dashboard>('dashboard').then(result => { if (active) { knownAlertIds.current = new Set(result.alerts.map(alert => alert.id)); setReal(result); setLoading(false); } }).catch(error => { if (active) { notify(String(error), 'error'); setLoading(false); } });
    return () => { active = false; };
  }, [notify]);
  const refresh = useCallback(async (automatic = false, ids: string[] | null = null) => {
    if (working.current) return;
    const version = epoch.current;
    working.current = true;
    if (!automatic) setBusy(true);
    try {
      if (latest.current.demo) {
        setDemoData(previous => ({ ...previous, nodes: previous.nodes.map(node => node.status === 'offline' || ids && !ids.includes(node.config.id) ? node : ({ ...node, lastAttempt: Math.floor(Date.now() / 1000), sample: node.sample ? { ...node.sample, timestamp: Math.floor(Date.now() / 1000) } : null })) }));
        if (!automatic) notify('演示采样已更新，离线节点保留上次数据。', 'ok');
      } else {
        const result = automatic ? await invoke<Dashboard>('dashboard') : await invoke<Dashboard>('refresh_nodes', { ids });
        const added = result.alerts.filter(alert => !knownAlertIds.current.has(alert.id) && !alert.resolvedAt);
        knownAlertIds.current = new Set(result.alerts.map(alert => alert.id));
        if (result.settings.notifications && added.length) notify(`${added.length} 条新告警：${added[0].nodeName} · ${added[0].message}`, 'warning');
        setReal(result);
        if (!automatic && version === epoch.current) notify(`已完成采样 · ${result.nodes.filter(node => node.status === 'offline').length} 台离线`, 'ok');
      }
    } catch (error) { if (!automatic || version === epoch.current) notify(String(error), 'error'); }
    finally { working.current = false; if (mounted.current && !automatic) setBusy(false); }
  }, [notify]);
  useEffect(() => {
    const timer = setInterval(() => { if ((!latest.current.demo || !latest.current.paused) && !editor) void refresh(true); }, demo ? settings.interval * 1000 : 3000);
    return () => clearInterval(timer);
  }, [settings.interval, refresh, editor, demo]);
  useEffect(() => {
    let active = true;
    setHistoryError(''); setHistory([]);
    if (page !== 'detail' || !current) return;
    if (demo) setHistory(demoHistory(current, hours));
    else invoke<Sample[]>('history', { id: current.config.id, hours }).then(result => { if (active) setHistory(result); }).catch(error => { if (active) setHistoryError(String(error)); });
    return () => { active = false; };
  }, [page, selected, hours, demo, current?.sample?.timestamp]);
  useEffect(() => { setChartDevice(current?.sample?.devices[0]?.index ?? ''); }, [selected, demo, current?.sample?.devices[0]?.index]);
  const choose = (node: NodeView) => { setSelected(node.config.id); setPage('detail'); setHours(1); setChartDevice(node.sample?.devices[0]?.index ?? ''); };
  const navigate = (next: Page) => { setPage(next); if (next === 'overview') { setFilter('all'); setQuery(''); } };
  const switchMode = () => { epoch.current++; setDemo(!demo); setSelected(''); setPage('overview'); setQuery(''); setFilter('all'); setInspector(false); };
  async function togglePause() {
    if (!demo) {
      try { await invoke('pause_sampling', { paused: !paused }); } catch (error) { notify(String(error), 'error'); return; }
    }
    setPauseStates(previous => ({ ...previous, [demo ? 'demo' : 'real']: !paused }));
  }
  async function updateSettings(value: Settings) {
    if (demo) setDemoData(previous => ({ ...previous, settings: value }));
    else try { await invoke('save_settings', { settings: value }); setReal(previous => ({ ...previous, settings: value })); } catch (error) { notify(String(error), 'error'); }
  }
  const visible = data.nodes.filter(node => {
    const matches = `${node.config.name} ${node.config.host} ${node.sample?.os} ${node.sample?.devices.map(device => device.model).join(' ')}`.toLowerCase().includes(query.toLowerCase());
    return matches && (page !== 'idle' || idleCount(node, settings) > 0) && (filter === 'all' || filter === 'offline' && nodeStatus(node, settings) !== 'online' || node.sample?.devices.some(device => device.vendor === filter));
  });
  const fresh = data.nodes.filter(node => nodeStatus(node, settings) === 'online');
  const cards = fresh.flatMap(node => node.sample?.devices ?? []);
  const knownCards = cards.filter(card => card.utilization !== null);
  const totalIdle = data.nodes.reduce((total, node) => total + idleCount(node, settings), 0);
  const activeAlerts = data.alerts.filter(alert => !alert.resolvedAt);
  const average = knownCards.length ? knownCards.reduce((sum, card) => sum + card.utilization!, 0) / knownCards.length : null;
  const title = page === 'detail' ? current?.config.name ?? '节点详情' : page === 'idle' ? '发现空闲算力' : page === 'alerts' ? '告警中心' : page === 'settings' ? '偏好设置' : '算力集群总览';

  function startEditor(config = blankConfig()) { setEditor(structuredClone(config)); setProbe(null); setValidation({}); setAliases([]); }
  const closeEditor = useCallback(() => { if (!testing) { setEditor(null); setProbe(null); } }, [testing]);
  function edit(field: keyof NodeConfig, value: string | number | boolean | null) { setEditor(previous => previous ? { ...previous, [field]: value } : null); setProbe(null); }
  function validate(config: NodeConfig) {
    const errors: Record<string, string> = {};
    if (!config.name.trim()) errors.name = '请输入节点名称';
    if (data.nodes.some(node => node.config.id !== config.id && node.config.name === config.name.trim())) errors.name = '节点名称已经存在';
    if (!config.host || config.host.startsWith('-') || !/^[a-zA-Z0-9.:_-]+$/.test(config.host)) errors.host = '请输入主机名、IP 或 SSH 别名';
    if (!Number.isInteger(config.port) || config.port < 1 || config.port > 65535) errors.port = '端口应为 1–65535';
    if (!config.sshAlias && !config.username) errors.username = '请输入登录用户名';
    setValidation(errors); return !Object.keys(errors).length;
  }
  async function testConnection(event?: FormEvent) {
    event?.preventDefault(); if (!editor || !validate(editor)) return;
    setTesting(true); setProbe(null);
    try {
      if (demo) {
        setProbe(connectionSimulation === 'success' ? { status: 'verify_host', message: '首次连接，请核对演示主机指纹。', token: 'demo', keys: [{ host: editor.host, keyType: 'ssh-ed25519', publicKey: '', fingerprint: 'SHA256:DemoFingerprintForPreviewOnly' }], sample: null } : { status: 'failed', message: connectionSimulation === 'mismatch' ? '主机指纹不匹配，已停止连接' : connectionSimulation === 'auth' ? 'SSH 密钥认证失败' : 'SSH 连接超时', token: null, keys: [], sample: null });
      } else setProbe(await invoke<ProbeResult>('test_connection', { config: editor }));
    } catch (error) { setProbe({ status: 'failed', message: String(error), token: null, keys: [], sample: null }); }
    finally { setTesting(false); }
  }
  async function trustHost() {
    if (!probe?.token) return;
    if (demo) { setProbe({ status: 'connected', message: '演示连接测试通过，指纹已核验。', token: null, keys: [], sample: null }); return; }
    setTesting(true);
    try { setProbe(await invoke<ProbeResult>('trust_host', { token: probe.token })); }
    catch (error) { setProbe({ status: 'failed', message: String(error), keys: [], token: null, sample: null }); }
    finally { setTesting(false); }
  }
  async function saveNode() {
    if (!editor || !validate(editor)) return;
    setTesting(true);
    try {
      if (demo) {
        const template = structuredClone(makeDemo().nodes[1]);
        const config = { ...editor, id: editor.id || `demo-${Date.now()}` };
        const node = { ...template, config };
        setDemoData(previous => ({ ...previous, nodes: previous.nodes.some(item => item.config.id === config.id) ? previous.nodes.map(item => item.config.id === config.id ? node : item) : [...previous.nodes, node] }));
        setSelected(config.id); setPage('detail');
      } else {
        const config = await invoke<NodeConfig>('save_node', { config: editor });
        setReal(await invoke<Dashboard>('dashboard'));
        setSelected(config.id); setPage('detail');
        void refresh(false, [config.id]);
      }
      setEditor(null); setProbe(null); notify('节点配置已保存', 'ok');
    } catch (error) { notify(String(error), 'error'); }
    finally { setTesting(false); }
  }
  async function loadAliases() {
    if (demo) { setAliases(['training-a100', 'inference-4090', 'atlas-npu']); return; }
    try { const result = await invoke<string[]>('ssh_aliases'); setAliases(result); if (!result.length) notify('主 SSH 配置中没有可导入的具体 Host；可手动填写别名。'); }
    catch (error) { notify(String(error), 'error'); }
  }
  const closeRemove = useCallback(() => setRemove(null), []);
  async function removeNode() {
    if (!remove) return;
    setTesting(true);
    try {
      if (demo) setDemoData(previous => ({ ...previous, nodes: previous.nodes.filter(node => node.config.id !== remove.config.id), alerts: previous.alerts.filter(alert => alert.nodeId !== remove.config.id) }));
      else { await invoke('remove_node', { id: remove.config.id }); setReal(await invoke<Dashboard>('dashboard')); }
      setRemove(null); setPage('overview'); notify('已移除本地节点及采样记录', 'ok');
    } catch (error) { notify(String(error), 'error'); }
    finally { setTesting(false); }
  }
  function simulate(value: string) {
    setSimulation(value);
    setDemoData(previous => {
      const changed = structuredClone(previous);
      const node = changed.nodes.find(item => item.config.id === simulationNode);
      if (!node?.sample) return previous;
      const original = makeDemo().nodes.find(item => item.config.id === simulationNode);
      if (value === 'normal' && original) Object.assign(node, original);
      else if (value === 'offline') { node.status = 'offline'; node.error = 'SSH 连接超时，保留最后采样'; }
      else { node.status = 'online'; node.error = null; node.sample.timestamp = Math.floor(Date.now() / 1000); node.sample.devices.forEach(card => {
        if (value === 'idle') Object.assign(card, { utilization: 0, memoryUsedMb: 100, processCount: 0, temperature: 32, healthy: true });
        if (value === 'busy') Object.assign(card, { utilization: 96, memoryUsedMb: (card.memoryTotalMb ?? 0) * .9, processCount: 1, temperature: 68 });
        if (value === 'unknown') card.utilization = null;
        if (value === 'hot') card.temperature = 92;
      }); }
      const kind = value === 'offline' ? 'offline' : value === 'hot' ? 'temperature' : null;
      if (kind && !changed.alerts.some(alert => alert.nodeId === node.config.id && alert.kind === kind && !alert.resolvedAt)) changed.alerts.unshift({ id: Date.now(), nodeId: node.config.id, nodeName: node.config.name, kind, message: kind === 'offline' ? 'SSH 连接中断' : '设备温度达到 92°C', createdAt: Math.floor(Date.now() / 1000), resolvedAt: null, acknowledged: false });
      if (value === 'normal' || value === 'idle' || value === 'busy') changed.alerts.forEach(alert => { if (alert.nodeId === node.config.id && !alert.resolvedAt) alert.resolvedAt = Math.floor(Date.now() / 1000); });
      return changed;
    });
  }
  async function acknowledge(id: number) {
    if (demo) setDemoData(previous => ({ ...previous, alerts: previous.alerts.map(alert => alert.id === id ? { ...alert, acknowledged: true } : alert) }));
    else try { await invoke('acknowledge_alert', { id }); setReal(await invoke<Dashboard>('dashboard')); } catch (error) { notify(String(error), 'error'); }
  }
  const metrics = (sample: Sample | null) => [
    { label: 'CPU 使用率', icon: Cpu, value: format(sample?.cpuPercent, '%'), note: '当前系统采样' },
    { label: '系统内存', icon: Server, value: format(sample?.memoryUsedMb == null ? null : sample.memoryUsedMb / 1024, ' GB', 1), note: `总容量 ${format(sample?.memoryTotalMb == null ? null : sample.memoryTotalMb / 1024, ' GB', 1)}` },
    { label: '系统盘使用', icon: HardDrive, value: format(sample?.diskUsedGb, ' GB', 1), note: `总容量 ${format(sample?.diskTotalGb, ' GB', 1)}` },
    { label: '网络速率 ↓ / ↑', icon: Activity, value: `${format(sample?.networkRxBps == null ? null : sample.networkRxBps / 1024 ** 2, '', 1)} / ${format(sample?.networkTxBps == null ? null : sample.networkTxBps / 1024 ** 2, '', 1)}`, note: 'MB/s · Linux 默认网卡 / Windows 物理网卡' },
  ];
  function renderNode(node: NodeView) {
    const status = nodeStatus(node, settings);
    const sample = node.sample;
    return <article className={`node-card ${status !== 'online' ? 'offline' : ''}`} key={node.config.id}>
      <div className="node-head"><span className={`status-dot ${status}`} /><div className="node-title"><button onClick={() => choose(node)}>{node.config.name}</button><small>{sample?.os || node.config.host}</small></div><Badge tone={status !== 'online' ? '' : idleCount(node, settings) ? 'ok' : 'info'}>{status === 'offline' ? '已离线' : status === 'stale' ? '采样过期' : status === 'unknown' ? '尚未采样' : `${idleCount(node, settings)} / ${sample?.devices.length} 空闲`}</Badge><button className="icon-button" onClick={() => choose(node)} aria-label={`查看 ${node.config.name}`}><ChevronRight size={16} /></button></div>
      {status !== 'online' && <div className="node-warning">{node.error || (sample ? '采样已过期；历史占用不计为空闲。' : '保存连接后点击刷新开始采样。')}</div>}
      <div className="devices">{sample?.devices.length ? sample.devices.map(card => <DeviceCard key={`${card.vendor}-${card.index}`} device={card} node={node} settings={settings} />) : <div className="unsupported"><Cpu size={26} /><span>{node.config.accelerator === 'cpu' ? '纯 CPU 节点' : sample ? '未获得加速器读数' : '等待首轮采样'}</span><small>{sample ? '系统资源可查看，未知读数不计为空闲' : '添加节点后测试连接与驱动'}</small></div>}</div>
      <div className="node-footer"><span>CPU <b>{format(sample?.cpuPercent, '%')}</b></span><span>内存 <b>{format(percent(sample?.memoryUsedMb, sample?.memoryTotalMb), '%')}</b></span><span>系统盘 <b>{format(sample?.diskUsedGb, ' GB')}</b></span><span>{status !== 'online' ? '上次 ' : ''}{clock(sample?.timestamp)}</span></div>
    </article>;
  }
  return <div className={`app ${settings.theme} ${inspector ? 'inspecting' : ''}`}>
    <aside className="sidebar"><div className="brand"><div className="brandmark"><Activity size={24} /></div><div><strong>NodeScope</strong><small>COMPUTE MONITOR</small></div></div><nav aria-label="主导航">{([{ key: 'overview', name: '集群总览', icon: LayoutGrid }, { key: 'idle', name: '空闲算力', icon: Zap }, { key: 'alerts', name: '告警中心', icon: Bell }] as const).map(item => <button key={item.key} className={page === item.key ? 'active' : ''} onClick={() => navigate(item.key)} title={item.name} aria-label={item.name}><item.icon size={18} /><span>{item.name}</span>{item.key === 'alerts' && activeAlerts.length > 0 && <em>{activeAlerts.length}</em>}</button>)}</nav><div className="side-title">我的节点 <span>{data.nodes.length}</span></div><div className="side-nodes">{data.nodes.map(node => <button className={`side-node ${page === 'detail' && selected === node.config.id ? 'active' : ''}`} key={node.config.id} onClick={() => choose(node)} title={node.config.name}><span className={`status-dot ${nodeStatus(node, settings)}`} /><div><span>{node.config.name}</span><small>{nodeStatus(node, settings) === 'online' ? `${node.sample?.devices.length ?? 0} 张设备 · CPU ${format(node.sample?.cpuPercent, '%')}` : nodeStatus(node, settings) === 'stale' ? '采样过期' : node.status === 'offline' ? '已离线' : '待采样'}</small></div></button>)}</div><div className="sidebar-bottom"><nav><button className={page === 'settings' ? 'active' : ''} onClick={() => navigate('settings')} title="偏好设置" aria-label="偏好设置"><SettingsIcon size={18} /><span>偏好设置</span></button></nav><small>macOS · Windows · Linux</small></div></aside>
    <main><header className="topbar"><div><div className="breadcrumb">WORKSPACE / {page.toUpperCase()}</div><h1>{title}</h1><p className="subtitle">{page === 'detail' && current ? `${current.config.host} · ${current.config.platform === 'windows' ? 'Windows' : 'Linux'} 节点` : page === 'settings' ? '采样、提醒与本地数据管理' : '每个节点、每张加速卡，一眼看清。'}</p></div><div className="spacer" /><button className={`mode ${demo ? 'demo' : ''}`} onClick={switchMode} disabled={!desktop || busy} title={!desktop ? '浏览器为演示预览；真实 SSH 请使用桌面版' : '切换演示与真实节点'}>{demo ? '演示模式' : '真实节点'}</button>{demo && <button className="btn ghost" onClick={() => setInspector(!inspector)}><SlidersHorizontal size={14} />模拟面板</button>}<button className="btn" onClick={() => void refresh()} disabled={busy || loading}><RefreshCw size={15} className={busy ? 'spin' : ''} />{busy ? '采样中' : '刷新'}</button><button className="btn primary" onClick={() => startEditor()} disabled={busy}><Plus size={16} />添加节点</button></header>
      {loading ? <div className="empty"><LoaderCircle className="spin" /><p>正在加载本地配置</p></div> : (page === 'overview' || page === 'idle') ? <>
        <section className="stats"><div className="stat"><div className="stat-label"><Server size={15} />有效采样节点</div><div className="stat-value">{fresh.length}<small>/ {data.nodes.length}</small></div><div className="stat-note">{data.nodes.filter(node => nodeStatus(node, settings) === 'offline').length} 台离线 · {data.nodes.filter(node => ['stale', 'unknown'].includes(nodeStatus(node, settings))).length} 台待更新</div></div><div className="stat"><div className="stat-label"><Zap size={15} />空闲加速卡</div><div className="stat-value green">{totalIdle}<small>/ {cards.length}</small></div><div className="stat-note">在线 · 健康 · 占用与进程完整</div></div><div className="stat"><div className="stat-label"><Activity size={15} />平均算力利用率</div><div className="stat-value">{format(average, '%')}</div><div className="stat-note">GPU / AI Core · 有效设备采样</div></div><div className="stat"><div className="stat-label"><Bell size={15} />未恢复告警</div><div className={`stat-value ${activeAlerts.length ? 'orange' : ''}`}>{String(activeAlerts.length).padStart(2, '0')}</div><div className="stat-note">节点连接、设备温度与健康</div></div></section>
        <div className="filters"><div className="segments">{[['all', '全部节点'], ['nvidia', 'NVIDIA GPU'], ['ascend', '昇腾 NPU'], ['offline', '离线 / 待更新']].map(([value, label]) => <button key={value} className={filter === value ? 'active' : ''} onClick={() => setFilter(value)}>{label}</button>)}</div><label className="search"><Search size={14} /><input value={query} onChange={event => setQuery(event.target.value)} placeholder="搜索节点、型号或地址" aria-label="搜索节点" /></label></div>
        <section className="fleet">{visible.length ? visible.map(renderNode) : <div className="empty"><Server size={32} /><p>{data.nodes.length ? '没有匹配的节点' : '添加你的第一台计算节点'}</p><small>{data.nodes.length ? '调整筛选条件，或等待有效采样。' : '支持 SSH 密钥、ssh-agent 和已有 SSH 别名。'}</small>{!data.nodes.length && <button className="btn primary" onClick={() => startEditor()}><Plus size={14} />添加监控节点</button>}</div>}</section>
      </> : page === 'detail' && current ? <div className="stack"><div className="detail-toolbar"><button className="btn small ghost" onClick={() => navigate('overview')}><ArrowLeft size={14} />返回集群总览</button><span className="spacer" /><button className="btn small" onClick={() => startEditor(current.config)} disabled={busy}><SettingsIcon size={14} />连接配置</button><button className="btn small danger" onClick={() => setRemove(current)} disabled={busy}><Trash2 size={14} />移除节点</button></div>
        {nodeStatus(current, settings) !== 'online' && <div className="callout warn">{current.error || '采样尚未更新。'} 以下读数若存在，为最后一次历史采样。</div>}
        {current.sample?.warnings.map(warning => <div key={warning} className="callout warn">{warning}</div>)}
        <section className="detail-metrics">{metrics(current.sample).map(metric => <div className="stat" key={metric.label}><div className="stat-label"><metric.icon size={15} />{metric.label}</div><div className="stat-value">{metric.value}</div><div className="stat-note">{metric.note}</div></div>)}</section>
        <section className="card"><div className="section-heading"><h2>加速设备</h2><Badge>{current.sample?.os || '等待采样'}</Badge><span className="spacer" /><Badge tone="ok">{idleCount(current, settings)} 张空闲</Badge></div><div className="detail-devices">{current.sample?.devices.length ? current.sample.devices.map(device => <DeviceCard key={`${device.vendor}-${device.index}`} device={device} node={current} settings={settings} />) : <div className="empty compact">未获得加速器读数</div>}</div></section>
        <section className="card"><div className="section-heading"><h2>资源历史</h2><div className="legend"><span><i />利用率</span><span><i className="memory" />设备内存</span></div><span className="spacer" /><select value={chartDevice} aria-label="历史设备" onChange={event => setChartDevice(event.target.value)}>{current.sample?.devices.map(device => <option key={device.index} value={device.index}>{device.vendor === 'ascend' ? 'NPU' : 'GPU'} {device.index}</option>)}</select><div className="segments">{[1, 6, 24, 168].map(value => <button key={value} className={hours === value ? 'active' : ''} onClick={() => setHours(value)}>{value === 168 ? '7 天' : `${value} 小时`}</button>)}</div></div>{historyError ? <div className="callout danger">{historyError}</div> : <HistoryChart samples={history} deviceIndex={chartDevice} hours={hours} interval={settings.interval} demo={demo} />}</section>
        <section className="card"><div className="section-heading"><h2>计算进程</h2><Badge>{nodeStatus(current, settings) === 'online' ? '当前采样' : '历史采样'}</Badge></div><div className="table-wrap"><table><thead><tr><th>进程</th><th>PID</th><th>使用者</th><th>设备</th><th>设备内存</th></tr></thead><tbody>{current.sample?.processes.length ? current.sample.processes.map((process, index) => <tr key={`${process.pid}-${index}`}><td className="mono" title={process.name}>{process.name}</td><td className="mono">{process.pid}</td><td>{process.user || '—'}</td><td>{process.deviceIndex}</td><td>{format(process.memoryMb === null ? null : process.memoryMb / 1024, ' GB', 1)}</td></tr>) : <tr><td colSpan={5} className="table-empty">{!current.sample?.devices.length || current.sample.devices.some(device => device.processCount === null) ? '进程指标暂不可用' : '未发现计算进程'}</td></tr>}</tbody></table></div></section>
      </div> : page === 'alerts' ? <><div className="filters"><div className="segments">{[['all', '全部告警'], ['active', '未恢复'], ['resolved', '已恢复']].map(([value, label]) => <button key={value} className={alertFilter === value ? 'active' : ''} onClick={() => setAlertFilter(value)}>{label}</button>)}</div><span className="subtitle">确认仅标记已查看，恢复由采样判断。</span></div><div className="stack">{data.alerts.filter(alert => alertFilter === 'all' || alertFilter === 'active' && !alert.resolvedAt || alertFilter === 'resolved' && alert.resolvedAt).map(alert => <article className="alert-row" key={alert.id}><div className="alert-icon"><TriangleAlert size={20} /></div><div className="alert-text"><h3>{alert.kind === 'offline' ? '节点连接中断' : alert.kind === 'health' ? '设备健康异常' : '设备温度过高'} <Badge tone={alert.resolvedAt ? 'ok' : 'warn'}>{alert.resolvedAt ? '已恢复' : '未恢复'}</Badge></h3><p>{alert.message}</p><small>{dateTime(alert.createdAt)} · {alert.nodeName}{alert.resolvedAt ? ` · 恢复于 ${clock(alert.resolvedAt)}` : ''}</small></div><button className="btn small" onClick={() => { const node = data.nodes.find(item => item.config.id === alert.nodeId); if (node) choose(node); }}>查看节点</button><button className="btn small" disabled={alert.acknowledged} onClick={() => void acknowledge(alert.id)}>{alert.acknowledged ? '已确认' : '确认已查看'}</button></article>)}{!data.alerts.some(alert => alertFilter === 'all' || alertFilter === 'active' && !alert.resolvedAt || alertFilter === 'resolved' && alert.resolvedAt) && <div className="empty"><ShieldCheck size={30} /><p>没有匹配的告警</p></div>}</div></> : page === 'settings' ? <div className="settings-wrap stack"><section className="card"><h2>采样与提醒</h2><div className="setting-row"><div><strong>自动刷新间隔</strong><p>最多 3 台并发，上一轮完成后才开始下一轮。</p></div><select aria-label="自动刷新间隔" value={settings.interval} onChange={event => void updateSettings({ ...settings, interval: Number(event.target.value) })}>{[5, 10, 20, 30, 60].map(value => <option key={value} value={value}>{value} 秒</option>)}</select></div><div className="setting-row"><div><strong>设备高温阈值</strong><p>真实采样更新后触发或恢复告警。</p></div><select aria-label="高温阈值" value={settings.temperature} onChange={event => void updateSettings({ ...settings, temperature: Number(event.target.value) })}>{[70, 80, 90].map(value => <option key={value} value={value}>{value} °C</option>)}</select></div><div className="setting-row"><div><strong>新告警提示</strong><p>采集发现新告警时在窗口内显示提示。</p></div><button className={`toggle ${settings.notifications ? 'on' : ''}`} aria-label="新告警提示" aria-pressed={settings.notifications} onClick={() => void updateSettings({ ...settings, notifications: !settings.notifications })}><span /></button></div></section><section className="card"><h2>外观与本地数据</h2><div className="setting-row"><div><strong>界面主题</strong><p>桌面三平台共用一套布局。</p></div><select aria-label="界面主题" value={settings.theme} onChange={event => void updateSettings({ ...settings, theme: event.target.value as Settings['theme'] })}><option value="dark">深色</option><option value="light">浅色</option></select></div><div className="setting-row"><div><strong>数据保存位置</strong><p className="mono storage-path">{data.storagePath || '正在加载'}</p><p>配置与历史存 SQLite；仅保存私钥路径，不保存私钥内容。</p></div></div><div className="setting-row"><div><strong>应用运行</strong><p>关闭桌面窗口后进入托盘；退出通过托盘菜单。</p><p>采样依赖应用运行；休眠或退出期间停止采集。</p></div><Badge tone="info">v0.1.0</Badge></div></section><div className="callout">SSH 自动沿用系统已有配置和主机信任记录。首次连接需核验主机指纹；新信任记录保存在 NodeScope 自己的 known_hosts。SSH 别名可使用 ProxyJump，但跳板后的主机需要先在终端核验。</div></div> : <div className="empty">请从侧栏选择节点。</div>}
      <footer><span className="status-dot" /><span>{paused ? '自动采样已暂停' : `每 ${settings.interval} 秒刷新`}</span><span>·</span><span>{demo ? '模拟数据 / 未连接真实服务器' : 'SSH 只读采集 / 本机 SQLite'}</span><span className="spacer" /><button className="btn small ghost" onClick={() => void togglePause()}>{paused ? <Play size={13} /> : <Pause size={13} />}{paused ? '恢复采样' : '暂停采样'}</button></footer>
    </main>
    {demo && inspector && <aside className="inspector"><div className="section-heading"><h2>模拟面板</h2><span className="spacer" /><button className="icon-button" aria-label="关闭模拟面板" onClick={() => setInspector(false)}><X size={17} /></button></div><p>仅修改演示场景，与真实节点配置隔离。</p><label>目标节点<select value={simulationNode} onChange={event => { setSimulationNode(event.target.value); setSimulation('normal'); }}>{demoData.nodes.map(node => <option key={node.config.id} value={node.config.id}>{node.config.name}</option>)}</select></label><label>节点状态<select value={simulation} onChange={event => simulate(event.target.value)}>{[['normal', '正常采样'], ['idle', '全部空闲'], ['busy', '训练满载'], ['hot', '设备高温'], ['offline', '连接离线'], ['unknown', '指标未知']].map(([value, name]) => <option key={value} value={value}>{name}</option>)}</select></label><label>新增连接结果<select value={connectionSimulation} onChange={event => setConnectionSimulation(event.target.value)}>{[['success', '连接成功'], ['timeout', 'SSH 超时'], ['auth', '认证失败'], ['mismatch', '指纹不匹配']].map(([value, name]) => <option key={value} value={value}>{name}</option>)}</select></label><button className="btn" onClick={() => { setDemoData(makeDemo()); setSimulation('normal'); setSimulationNode('demo-1'); setSelected(''); setPage('overview'); }}>重置演示场景</button></aside>}
    {editor && <Modal title={editor.id ? '编辑节点连接' : '添加监控节点'} close={closeEditor} busy={testing} footer={<><button className="btn" onClick={closeEditor} disabled={testing}>取消</button>{probe?.status === 'verify_host' ? <button className="btn primary" onClick={() => void trustHost()} disabled={testing}><ShieldCheck size={15} />指纹一致，继续</button> : <button className="btn" onClick={() => void testConnection()} disabled={testing}>{testing ? <LoaderCircle className="spin" size={15} /> : <Terminal size={15} />}测试连接</button>}<button className="btn primary" onClick={() => void saveNode()} disabled={testing || probe?.status === 'verify_host'}><Check size={15} />{testing ? '处理中' : '保存节点'}</button></>}>
      <div className="connection-info"><span><Server size={17} />{demo ? '演示连接 · 不发送真实请求' : '系统 OpenSSH · SSH 密钥登录'}</span><button className="btn small ghost" onClick={() => void loadAliases()} disabled={testing}><FolderKey size={14} />导入 SSH 别名</button></div>
      {aliases.length > 0 && <label className="field">选择 SSH 别名<select value="" onChange={event => { const value = event.target.value; if (value) { setEditor({ ...editor, host: value, name: editor.name || value, sshAlias: true, username: '', identityFile: null }); setProbe(null); } }}><option value="">请选择…</option>{aliases.map(alias => <option key={alias} value={alias}>{alias}</option>)}</select><small>导入主配置中的具体 Host；Include 内的别名可手动填写。</small></label>}
      <form onSubmit={event => void testConnection(event)}>
        <label className="field">节点名称<input aria-label="节点名称" aria-describedby={validation.name ? 'name-error' : undefined} value={editor.name} aria-invalid={!!validation.name} onChange={event => edit('name', event.target.value)} placeholder="例如：A100 · 训练节点" disabled={testing} />{validation.name && <small className="error" id="name-error">{validation.name}</small>}</label>
        <div className="form-grid"><label className="field">{editor.sshAlias ? 'SSH 别名' : '主机地址'}<input aria-label={editor.sshAlias ? 'SSH 别名' : '主机地址'} aria-describedby={validation.host ? 'host-error' : undefined} value={editor.host} aria-invalid={!!validation.host} onChange={event => edit('host', event.target.value)} placeholder="主机名或 IP" disabled={testing} />{validation.host && <small className="error" id="host-error">{validation.host}</small>}</label><label className="field">SSH 端口<input aria-label="SSH 端口" type="number" min="1" max="65535" value={editor.port} onChange={event => edit('port', Number(event.target.value))} disabled={testing || editor.sshAlias} />{validation.port && <small className="error">{validation.port}</small>}</label></div>
        <label className="check-field"><input type="checkbox" checked={editor.sshAlias} onChange={event => edit('sshAlias', event.target.checked)} disabled={testing} />使用已有 SSH 别名（沿用端口、密钥与跳板配置）</label>
        <label className="field">登录用户名{editor.sshAlias ? '（留空沿用 SSH 配置）' : ''}<input aria-label="登录用户名" value={editor.username} onChange={event => edit('username', event.target.value)} disabled={testing} autoComplete="off" />{validation.username && <small className="error">{validation.username}</small>}</label>
        <label className="field">本机私钥文件路径（可选）<input value={editor.identityFile ?? ''} onChange={event => edit('identityFile', event.target.value || null)} placeholder="留空使用 ssh-agent 或已有 SSH 配置" disabled={testing} autoComplete="off" /><small>输入路径；不读取或保存私钥正文。加密私钥请先通过 ssh-add 加入 agent。</small></label>
        <div className="form-grid equal"><label className="field">节点操作系统<select value={editor.platform} onChange={event => edit('platform', event.target.value)} disabled={testing}><option value="linux">Linux</option><option value="windows">Windows · PowerShell 5.1+</option></select></label><label className="field">加速设备<select value={editor.accelerator} onChange={event => edit('accelerator', event.target.value)} disabled={testing}><option value="auto">自动识别</option><option value="nvidia">NVIDIA GPU</option><option value="ascend">华为昇腾 NPU</option><option value="cpu">仅采集 CPU / 系统资源</option></select></label></div>
      </form>
      {testing && <div className="callout"><LoaderCircle size={15} className="spin" /> 正在连接及采集，最多等待约 25 秒。</div>}
      {probe && <div className={`callout ${probe.status === 'failed' ? 'danger' : probe.status === 'connected' ? 'ok' : 'warn'}`}><p>{probe.message}</p>{probe.status === 'verify_host' && <><p>请与管理员提供的指纹核对；此操作将记录以下主机公钥。</p>{probe.keys.map(key => <div className="fingerprint" key={key.fingerprint}><strong>{key.keyType} · {key.host}</strong><code>{key.fingerprint}</code></div>)}</>}{probe.sample && <small>已采集 {probe.sample.os} · {probe.sample.devices.length} 张设备</small>}</div>}
      <p className="field-note">可先保存配置稍后再采样。未受信任或采样失败的主机不会自动连接成功。</p>
    </Modal>}
    {remove && <Modal title="移除本地监控节点" close={closeRemove} busy={testing} footer={<><button className="btn" onClick={closeRemove} disabled={testing}>取消</button><button className="btn danger solid" onClick={() => void removeNode()} disabled={testing}>确认移除本地记录</button></>}><p>将移除「{remove.config.name}」的本地连接配置、历史采样与告警记录。</p><div className="callout danger">本地历史删除后无法恢复。远程服务器上的任务、文件及 SSH 配置不受影响。</div></Modal>}
    <div className="toast-wrap" role="status" aria-live="polite">{notices.map(notice => <div key={notice.id} className={`toast ${notice.kind}`}>{notice.message}<button aria-label="关闭提示" onClick={() => setNotices(items => items.filter(item => item.id !== notice.id))}><X size={13} /></button></div>)}</div>
  </div>;
}
