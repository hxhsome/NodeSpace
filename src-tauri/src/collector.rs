use crate::model::*;
use std::collections::HashMap;

pub const LINUX_SCRIPT: &str = r#"export LC_ALL=C
export PATH="$PATH:/usr/local/Ascend/driver/tools:/usr/local/nvidia/bin"
printf '@@SYSTEM\n'
os=$(sed -n 's/^PRETTY_NAME=//p' /etc/os-release 2>/dev/null | tr -d '"')
printf 'os=%s\n' "$os"
awk '{print "uptime=" $1}' /proc/uptime
awk '/^MemTotal:/{total=$2}/^MemAvailable:/{available=$2;seen=1}END{if(total>0&&seen)printf "memory_total=%.2f\nmemory_used=%.2f\n",total/1024,(total-available)/1024}' /proc/meminfo
df -Pk / 2>/dev/null | awk 'NR==2{printf "disk_total=%.3f\ndisk_used=%.3f\n",$2/1048576,$3/1048576}'
interface=$(ip -4 route show default 2>/dev/null | awk 'NR==1{for(field=1;field<=NF;field++)if($field=="dev"){print $(field+1);exit}}')
cpu_before=$(awk '/^cpu /{idle=$5+$6;total=0;for(field=2;field<=9;field++)total+=$field;printf "%.0f %.0f",total,idle}' /proc/stat)
network_before=$(awk -v interface="$interface" -F '[: ]+' '$2==interface&&interface!=""{print $3,$11}' /proc/net/dev)
sleep 1
cpu_after=$(awk '/^cpu /{idle=$5+$6;total=0;for(field=2;field<=9;field++)total+=$field;printf "%.0f %.0f",total,idle}' /proc/stat)
printf '%s %s\n' "$cpu_before" "$cpu_after" | awk '{total=$3-$1;idle=$4-$2;if(total>0)printf "cpu=%.2f\n",(total-idle)*100/total}'
network_after=$(awk -v interface="$interface" -F '[: ]+' '$2==interface&&interface!=""{print $3,$11}' /proc/net/dev)
printf '%s %s\n' "$network_before" "$network_after" | awk 'NF==4&&$3>=$1&&$4>=$2{printf "network_rx=%.0f\nnetwork_tx=%.0f\n",$3-$1,$4-$2}'
printf '@@NVIDIA\n'
if { [ "${mode:-auto}" = auto ] || [ "$mode" = nvidia ]; } && command -v nvidia-smi >/dev/null 2>&1; then
 nvidia-smi --query-gpu=index,uuid,name,utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw --format=csv,noheader,nounits 2>/dev/null
 printf '@@NVIDIA_PROCESSES\n'
 if nvidia-smi --query-compute-apps=gpu_uuid,pid,process_name,used_gpu_memory --format=csv,noheader,nounits 2>/dev/null; then printf '@@NVIDIA_PROCESSES_OK\n'; fi
fi
printf '@@ASCEND\n'
if { [ "${mode:-auto}" = auto ] || [ "$mode" = ascend ]; } && command -v npu-smi >/dev/null 2>&1; then npu-smi info 2>/dev/null; fi
printf '@@USERS\n'
ps -eo pid=,user= 2>/dev/null | head -n 10000
printf '@@END\n'
"#;

pub const WINDOWS_SCRIPT: &str = r#"$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
[Console]::OutputEncoding=New-Object System.Text.UTF8Encoding
$OutputEncoding=[Console]::OutputEncoding
$operating=Get-CimInstance Win32_OperatingSystem
$processors=Get-CimInstance Win32_Processor
$disk=Get-CimInstance Win32_LogicalDisk -Filter "DeviceID='$($operating.SystemDrive)'"
$rx=$null;$tx=$null
$statisticsValid=$false
try {
 $interfaces=@(Get-NetAdapter -Physical | Where-Object Status -eq 'Up' | Select-Object -ExpandProperty Name)
 if($interfaces.Count -gt 0) {
  $before=@(Get-NetAdapterStatistics -Name $interfaces)
  Start-Sleep -Seconds 1
  $after=@(Get-NetAdapterStatistics -Name $interfaces)
  if($before.Count -gt 0 -and $after.Count -gt 0) {
   $rx=[double](($after | Measure-Object ReceivedBytes -Sum).Sum-($before | Measure-Object ReceivedBytes -Sum).Sum)
   $tx=[double](($after | Measure-Object SentBytes -Sum).Sum-($before | Measure-Object SentBytes -Sum).Sum)
   $statisticsValid=$true
  }
 }
} catch {}
if(!$statisticsValid -and $interfaces.Count -gt 0) {
 try {
  $descriptions=@(Get-NetAdapter -Physical | Where-Object Status -eq 'Up' | ForEach-Object { $_.InterfaceDescription.ToLowerInvariant() })
  $rates=@{}
  foreach($path in @('\Network Interface(*)\Bytes Received/sec','\Network Interface(*)\Bytes Sent/sec')) {
   $total=0.0
   foreach($sample in @((Get-Counter $path -ErrorAction SilentlyContinue).CounterSamples)) {
    $instance=$sample.InstanceName.ToLowerInvariant()
    foreach($description in $descriptions) {
     if($instance.StartsWith($description)) { $total += [double]$sample.CookedValue; break }
    }
   }
   $rates[$path]=$total
  }
  $rx=$rates['\Network Interface(*)\Bytes Received/sec']
  $tx=$rates['\Network Interface(*)\Bytes Sent/sec']
 } catch {}
}
Write-Output '@@SYSTEM_JSON'
@{os=$operating.Caption;cpu=($processors|Measure-Object LoadPercentage -Average).Average;memory_total=[double]$operating.TotalVisibleMemorySize/1024;memory_used=[double]($operating.TotalVisibleMemorySize-$operating.FreePhysicalMemory)/1024;disk_total=[double]$disk.Size/1GB;disk_used=[double]($disk.Size-$disk.FreeSpace)/1GB;uptime=((Get-Date)-$operating.LastBootUpTime).TotalSeconds;network_rx=$rx;network_tx=$tx}|ConvertTo-Json -Compress
Write-Output '@@NVIDIA'
if($collectMode -in @('auto','nvidia') -and (Get-Command nvidia-smi -ErrorAction SilentlyContinue)) {
 & nvidia-smi --query-gpu=index,uuid,name,utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw --format=csv,noheader,nounits
 Write-Output '@@NVIDIA_PROCESSES'
 & nvidia-smi --query-compute-apps=gpu_uuid,pid,process_name,used_gpu_memory --format=csv,noheader,nounits
 if($LASTEXITCODE -eq 0){Write-Output '@@NVIDIA_PROCESSES_OK'}
}
Write-Output '@@END'
"#;

pub fn number(value: &str) -> Option<f64> {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value >= 0.0)
}

fn fields(line: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut value = String::new();
    let mut quoted = false;
    let mut characters = line.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '"' {
            if quoted && characters.peek() == Some(&'"') {
                value.push('"');
                characters.next();
            } else {
                quoted = !quoted;
            }
        } else if character == ',' && !quoted {
            result.push(value.trim().to_string());
            value.clear();
        } else {
            value.push(character);
        }
    }
    result.push(value.trim().to_string());
    result
}

fn usage(value: &str) -> (Option<f64>, Option<f64>) {
    let Some((before, after)) = value.split_once('/') else {
        return (None, None);
    };
    (
        before.split_whitespace().last().and_then(number),
        after.split_whitespace().next().and_then(number),
    )
}

pub fn parse_ascend(text: &str) -> (Vec<Device>, Vec<ComputeProcess>) {
    let mut devices = Vec::new();
    let mut processes = Vec::new();
    let mut current: Option<(String, String, Option<bool>, Option<f64>, Option<f64>)> = None;
    let mut process_section = false;
    for line in text.lines() {
        if line.contains("Process") && (line.contains("PID") || line.contains("process id")) {
            process_section = true;
            continue;
        }
        let cells: Vec<&str> = line
            .trim()
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        if cells.is_empty() {
            continue;
        }
        let first: Vec<&str> = cells[0].split_whitespace().collect();
        if process_section {
            let tokens: Vec<&str> = line.trim().trim_matches('|').split_whitespace().collect();
            if tokens.len() >= 5
                && tokens[0].parse::<u32>().is_ok()
                && tokens[1].parse::<u32>().is_ok()
                && tokens[2].parse::<u32>().is_ok()
            {
                processes.push(ComputeProcess {
                    device_index: format!("{}.{}", tokens[0], tokens[1]),
                    pid: tokens[2].into(),
                    name: tokens[3..tokens.len() - 1].join(" "),
                    user: String::new(),
                    memory_mb: tokens.last().and_then(|value| number(value)),
                });
            }
            continue;
        }
        if first.len() == 2
            && first[0].parse::<u32>().is_ok()
            && ["310", "910", "950"]
                .iter()
                .any(|prefix| first[1].starts_with(prefix))
            && cells.len() >= 3
        {
            let metrics: Vec<&str> = cells[2].split_whitespace().collect();
            current = Some((
                first[0].into(),
                format!("Ascend {}", first[1]),
                Some(cells[1].eq_ignore_ascii_case("OK")),
                metrics.first().and_then(|value| number(value)),
                metrics.get(1).and_then(|value| number(value)),
            ));
        } else if first.len() >= 2
            && first[0].parse::<u32>().is_ok()
            && first[1].parse::<u32>().is_ok()
            && cells.len() >= 3
        {
            if let Some((npu, model, healthy, power, temperature)) = &current {
                let (used, total) = usage(cells[2]);
                let (used, total) = if total.is_some_and(|value| value > 0.0) {
                    (used, total)
                } else {
                    cells
                        .get(3)
                        .map(|value| usage(value))
                        .unwrap_or((used, total))
                };
                devices.push(Device {
                    index: format!("{}.{}", npu, first[0]),
                    model: model.clone(),
                    vendor: "ascend".into(),
                    utilization: cells[2]
                        .split_whitespace()
                        .next()
                        .and_then(number)
                        .filter(|value| *value <= 100.0),
                    memory_used_mb: used,
                    memory_total_mb: total,
                    temperature: *temperature,
                    power: *power,
                    healthy: *healthy,
                    process_count: None,
                });
            }
        }
    }
    if process_section {
        for device in &mut devices {
            device.process_count = Some(
                processes
                    .iter()
                    .filter(|process| process.device_index == device.index)
                    .count(),
            );
        }
    }
    (devices, processes)
}

pub fn parse_output(text: &str, config: &NodeConfig) -> Result<Sample, String> {
    if !text.contains("@@SYSTEM") || !text.contains("@@END") {
        return Err("采集输出不完整，请检查节点 Shell 和采集命令权限".into());
    }
    let mut sections: HashMap<String, String> = HashMap::new();
    let mut section = String::new();
    for line in text.lines() {
        if let Some(name) = line.trim().strip_prefix("@@") {
            section = name.to_string();
            sections.entry(section.clone()).or_default();
        } else {
            sections
                .entry(section.clone())
                .or_default()
                .push_str(&format!("{line}\n"));
        }
    }
    let system: HashMap<String, serde_json::Value> = if let Some(json) = sections.get("SYSTEM_JSON")
    {
        serde_json::from_str(json).map_err(|_| "PowerShell 采集输出无法解析".to_string())?
    } else {
        sections
            .get("SYSTEM")
            .unwrap_or(&String::new())
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(key, value)| {
                (
                    key.into(),
                    number(value)
                        .map(serde_json::Value::from)
                        .unwrap_or_else(|| serde_json::Value::String(value.into())),
                )
            })
            .collect()
    };
    let metric = |key: &str| {
        system
            .get(key)
            .and_then(|value| value.as_f64())
            .filter(|value| value.is_finite() && *value >= 0.0)
    };
    let mut sample = Sample {
        timestamp: timestamp(),
        os: system
            .get("os")
            .and_then(|value| value.as_str())
            .unwrap_or("Unknown")
            .into(),
        cpu_percent: metric("cpu").filter(|value| *value <= 100.0),
        memory_used_mb: metric("memory_used"),
        memory_total_mb: metric("memory_total"),
        disk_used_gb: metric("disk_used"),
        disk_total_gb: metric("disk_total"),
        uptime_seconds: metric("uptime"),
        network_rx_bps: metric("network_rx"),
        network_tx_bps: metric("network_tx"),
        ..Sample::default()
    };
    if sample.cpu_percent.is_none() && sample.memory_total_mb.is_none() {
        return Err("无法读取系统资源，请检查节点操作系统与权限".into());
    }
    let mut uuid_map = HashMap::new();
    if ["auto", "nvidia"].contains(&config.accelerator.as_str()) {
        for line in sections.get("NVIDIA").unwrap_or(&String::new()).lines() {
            let values = fields(line);
            if values.len() < 8 || values[0].parse::<u32>().is_err() {
                continue;
            }
            uuid_map.insert(values[1].clone(), values[0].clone());
            sample.devices.push(Device {
                index: values[0].clone(),
                model: values[2].clone(),
                vendor: "nvidia".into(),
                utilization: number(&values[3]).filter(|value| *value <= 100.0),
                memory_used_mb: number(&values[4]),
                memory_total_mb: number(&values[5]),
                temperature: number(&values[6]),
                power: number(&values[7]),
                healthy: Some(true),
                process_count: None,
            });
        }
        for line in sections
            .get("NVIDIA_PROCESSES")
            .unwrap_or(&String::new())
            .lines()
        {
            let values = fields(line);
            if values.len() >= 4 {
                if let Some(index) = uuid_map.get(&values[0]) {
                    sample.processes.push(ComputeProcess {
                        pid: values[1].clone(),
                        name: values[2].clone(),
                        user: String::new(),
                        device_index: index.clone(),
                        memory_mb: number(&values[3]),
                    });
                }
            }
        }
        if sections.contains_key("NVIDIA_PROCESSES_OK") {
            for device in &mut sample.devices {
                device.process_count = Some(
                    sample
                        .processes
                        .iter()
                        .filter(|process| process.device_index == device.index)
                        .count(),
                );
            }
        }
    }
    if ["auto", "ascend"].contains(&config.accelerator.as_str()) {
        let (devices, processes) = parse_ascend(sections.get("ASCEND").unwrap_or(&String::new()));
        sample.devices.extend(devices);
        sample.processes.extend(processes);
    }
    let users: HashMap<String, String> = sections
        .get("USERS")
        .unwrap_or(&String::new())
        .lines()
        .filter_map(|line| {
            let mut values = line.split_whitespace();
            Some((values.next()?.into(), values.next()?.into()))
        })
        .collect();
    for process in &mut sample.processes {
        process.user = users.get(&process.pid).cloned().unwrap_or_default();
    }
    if sample.devices.is_empty() && config.accelerator != "cpu" {
        sample.warnings.push(
            "未获得加速器读数：检查驱动、nvidia-smi / npu-smi 路径与权限；其他厂商设备尚待适配。"
                .into(),
        );
    }
    if sample
        .devices
        .iter()
        .any(|device| device.process_count.is_none())
    {
        sample
            .warnings
            .push("部分设备进程信息未知，不计为空闲。".into());
    }
    if sample.network_rx_bps.is_none() {
        sample
            .warnings
            .push("网络速率暂不可用，未将缺失读数视为零。".into());
    }
    Ok(sample)
}
