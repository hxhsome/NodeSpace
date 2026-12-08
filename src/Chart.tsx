import type { Device, Sample } from './types';
import { clock, percent } from './types';

interface Props { samples: Sample[]; deviceIndex: string; hours: number; interval: number; demo: boolean }
export function HistoryChart({ samples, deviceIndex, hours, interval, demo }: Props) {
  const finish = Date.now() / 1000;
  const start = finish - hours * 3600;
  function segments(metric: (card: Device) => number | null) {
    const lines: string[][] = [];
    let previous = 0;
    for (const sample of samples) {
      const device = sample.devices.find(card => card.index === deviceIndex);
      const value = device ? metric(device) : null;
      if (value === null || !Number.isFinite(value)) { previous = 0; continue; }
      if (!previous || sample.timestamp - previous > (demo ? hours * 3600 / 80 : Math.max(interval * 3, 60))) lines.push([]);
      const x = Math.max(0, Math.min(800, (sample.timestamp - start) / (finish - start) * 800));
      lines[lines.length - 1].push(`${x.toFixed(1)},${(175 - Math.max(0, Math.min(100, value)) * 1.55).toFixed(1)}`);
      previous = sample.timestamp;
    }
    return lines;
  }
  if (!samples.length || !deviceIndex) return <div className="empty compact"><p>尚无设备历史数据</p><small>真实采样开始后绘制曲线，采集记录保留 7 天。</small></div>;
  return <>
    <svg className="chart" viewBox="0 0 840 200" role="img" aria-label="设备利用率及内存占用历史曲线">
      {[0, 25, 50, 75, 100].map(value => <g key={value}><path d={`M35 ${175 - value * 1.55}H835`} stroke="var(--border)" strokeDasharray="3 5" /><text x="0" y={179 - value * 1.55} fontSize="9" fill="var(--muted)">{value}%</text></g>)}
      <g transform="translate(35 0)">
        {segments(card => card.utilization).map((line, index) => <polyline key={`compute-${index}`} points={line.join(' ')} fill="none" stroke="var(--primary)" strokeWidth="2.2" />)}
        {segments(card => percent(card.memoryUsedMb, card.memoryTotalMb)).map((line, index) => <polyline key={`memory-${index}`} points={line.join(' ')} fill="none" stroke="var(--success)" strokeWidth="1.6" />)}
      </g>
    </svg>
    <div className="chart-labels"><span>{clock(start)}</span><span>{demo ? '演示趋势' : `${samples.length} 个采样点 · 缺失区间不连线`}</span><span>{clock(finish)}</span></div>
  </>;
}
