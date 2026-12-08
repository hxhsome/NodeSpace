use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NodeConfig {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub identity_file: Option<String>,
    pub ssh_alias: bool,
    pub accelerator: String,
    pub platform: String,
}

impl NodeConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() || self.name.len() > 160 {
            return Err("节点名称不能为空，且不能超过 160 字节".into());
        }
        if self.id.len() > 100
            || self.host.is_empty()
            || self.host.len() > 253
            || self.host.starts_with('-')
            || !self
                .host
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || ".:_-".contains(character))
        {
            return Err("主机地址或 SSH 别名格式无效".into());
        }
        if self.port == 0 {
            return Err("SSH 端口应为 1–65535".into());
        }
        if !self.ssh_alias && self.username.is_empty() {
            return Err("请输入登录用户名".into());
        }
        if self.username.starts_with('-')
            || !self
                .username
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "._-\\".contains(character))
        {
            return Err("登录用户名格式无效".into());
        }
        if let Some(path) = &self.identity_file {
            if path.contains(['\n', '\r', '\0']) || path.len() > 4096 {
                return Err("私钥文件路径格式无效".into());
            }
        }
        if !["auto", "nvidia", "ascend", "cpu"].contains(&self.accelerator.as_str()) {
            return Err("设备类型无效".into());
        }
        if !["linux", "windows"].contains(&self.platform.as_str()) {
            return Err("节点操作系统无效".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub index: String,
    pub model: String,
    pub vendor: String,
    pub utilization: Option<f64>,
    pub memory_used_mb: Option<f64>,
    pub memory_total_mb: Option<f64>,
    pub temperature: Option<f64>,
    pub power: Option<f64>,
    pub healthy: Option<bool>,
    pub process_count: Option<usize>,
}

impl Device {
    pub fn idle(&self, threshold: f64) -> bool {
        if self.vendor == "ascend" && self.healthy != Some(true) {
            return false;
        }
        matches!((self.utilization, self.memory_used_mb, self.memory_total_mb, self.process_count),
            (Some(utilization), Some(used), Some(total), Some(0))
            if utilization < 5.0 && total > 0.0 && used <= (total * 0.02).max(512.0))
            && self.healthy != Some(false)
            && self
                .temperature
                .is_none_or(|temperature| temperature < threshold)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputeProcess {
    pub pid: String,
    pub name: String,
    pub user: String,
    pub device_index: String,
    pub memory_mb: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    pub timestamp: i64,
    pub os: String,
    pub cpu_percent: Option<f64>,
    pub memory_used_mb: Option<f64>,
    pub memory_total_mb: Option<f64>,
    pub disk_used_gb: Option<f64>,
    pub disk_total_gb: Option<f64>,
    pub network_rx_bps: Option<f64>,
    pub network_tx_bps: Option<f64>,
    pub uptime_seconds: Option<f64>,
    pub devices: Vec<Device>,
    pub processes: Vec<ComputeProcess>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeView {
    pub config: NodeConfig,
    pub status: String,
    pub error: Option<String>,
    pub last_attempt: Option<i64>,
    pub sample: Option<Sample>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Alert {
    pub id: i64,
    pub node_id: String,
    pub node_name: String,
    pub kind: String,
    pub message: String,
    pub created_at: i64,
    pub resolved_at: Option<i64>,
    pub acknowledged: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub interval: u64,
    pub temperature: f64,
    pub theme: String,
    pub notifications: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            interval: 20,
            temperature: 80.0,
            theme: "dark".into(),
            notifications: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostKey {
    pub host: String,
    pub key_type: String,
    pub public_key: String,
    pub fingerprint: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub status: String,
    pub message: String,
    pub token: Option<String>,
    pub keys: Vec<HostKey>,
    pub sample: Option<Sample>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dashboard {
    pub nodes: Vec<NodeView>,
    pub alerts: Vec<Alert>,
    pub settings: Settings,
    pub storage_path: String,
}
