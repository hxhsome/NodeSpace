use crate::{collector, model::*};
use base64::{engine::general_purpose, Engine};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    thread,
    time::{Duration, Instant},
};

static SEQUENCE: AtomicU64 = AtomicU64::new(1);
pub fn new_id() -> String {
    format!(
        "{}-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    )
}
pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default()
}
fn private_file(file: &fs::File) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|error| error.to_string())?;
    }
    #[cfg(not(unix))]
    let _ = file;
    Ok(())
}
fn executable(name: &str) -> PathBuf {
    #[cfg(windows)]
    {
        let system =
            PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()));
        let path = system
            .join("System32")
            .join("OpenSSH")
            .join(format!("{name}.exe"));
        if path.is_file() {
            return path;
        }
    }
    PathBuf::from(name)
}
fn hidden(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    #[cfg(not(windows))]
    let _ = command;
}
fn run(
    command: &mut Command,
    input: Option<Vec<u8>>,
    limit: Duration,
) -> Result<(bool, String, String), String> {
    hidden(command);
    command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    let mut child = command.spawn().map_err(|error| {
        format!("无法启动 OpenSSH 工具：{error}。请确认 ssh、ssh-keyscan 可用。")
    })?;
    let read = |mut pipe: Box<dyn Read + Send>| {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.by_ref().take(1_048_576).read_to_end(&mut bytes);
            let _ = std::io::copy(&mut pipe, &mut std::io::sink());
            String::from_utf8_lossy(&bytes).into_owned()
        })
    };
    let stdout = read(Box::new(child.stdout.take().ok_or("采集管道不可用")?));
    let stderr = read(Box::new(child.stderr.take().ok_or("采集管道不可用")?));
    let writer = child.stdin.take().zip(input).map(|(mut pipe, bytes)| {
        thread::spawn(move || {
            let _ = pipe.write_all(&bytes);
        })
    });
    let started = Instant::now();
    let result = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break Ok(status.success());
        }
        if started.elapsed() >= limit {
            let _ = child.kill();
            let _ = child.wait();
            break Err("SSH 采集超时（25 秒），请检查网络与远端命令".to_string());
        }
        thread::sleep(Duration::from_millis(30));
    };
    let success = result?;
    let drainage = Instant::now();
    while !stdout.is_finished()
        || !stderr.is_finished()
        || writer.as_ref().is_some_and(|writer| !writer.is_finished())
    {
        if drainage.elapsed() > Duration::from_secs(2) {
            return Err("SSH 管道未及时关闭，请检查跳板配置".into());
        }
        thread::sleep(Duration::from_millis(20));
    }
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    let output = stdout.join().unwrap_or_default();
    let errors = stderr.join().unwrap_or_default();
    Ok((success, output, errors))
}

#[derive(Clone)]
struct Pending {
    config: NodeConfig,
    keys: Vec<HostKey>,
    expires: i64,
}
pub struct Ssh {
    known_hosts: PathBuf,
    pending: Mutex<HashMap<String, Pending>>,
}
impl Ssh {
    pub fn new(directory: &Path) -> Result<Self, String> {
        let known_hosts = directory.join("known_hosts");
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&known_hosts)
            .map_err(|error| error.to_string())?;
        private_file(&file)?;
        Ok(Self {
            known_hosts,
            pending: Mutex::new(HashMap::new()),
        })
    }
    fn command(&self, config: &NodeConfig) -> Result<Command, String> {
        config.validate()?;
        let mut command = Command::new(executable("ssh"));
        for option in [
            "BatchMode=yes",
            "StrictHostKeyChecking=yes",
            "ConnectTimeout=8",
            "ConnectionAttempts=1",
            "ServerAliveInterval=5",
            "ServerAliveCountMax=2",
            "ForwardAgent=no",
            "ClearAllForwardings=yes",
            "PermitLocalCommand=no",
            "ControlMaster=no",
            "ControlPath=none",
            "LogLevel=ERROR",
        ] {
            command.args(["-o", option]);
        }
        let quote_path = |path: &Path| {
            format!(
                "\"{}\"",
                path.to_string_lossy()
                    .replace('\\', "/")
                    .replace('"', "\\\"")
            )
        };
        command.args([
            "-o",
            &format!(
                "UserKnownHostsFile={} {}",
                quote_path(&self.known_hosts),
                quote_path(&home().join(".ssh/known_hosts"))
            ),
        ]);
        if !config.ssh_alias {
            command.args(["-p", &config.port.to_string()]);
        }
        if !config.username.is_empty() {
            command.args(["-l", &config.username]);
        }
        if let Some(path) = &config.identity_file {
            if !path.is_empty() {
                let expanded = if let Some(suffix) = path.strip_prefix("~/") {
                    home().join(suffix)
                } else {
                    PathBuf::from(path)
                };
                if !expanded.is_file() {
                    return Err("私钥文件不存在，请选择本机有效的私钥路径".into());
                }
                command.arg("-i").arg(expanded);
            }
        }
        Ok(command)
    }
    pub fn collect(&self, config: &NodeConfig) -> Result<Sample, String> {
        let mut command = self.command(config)?;
        command.arg(&config.host);
        let input = if config.platform == "windows" {
            let script = format!(
                "$collectMode='{}'\n{}",
                config.accelerator,
                collector::WINDOWS_SCRIPT
            );
            let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
            command.arg(format!(
                "powershell.exe -NoProfile -NonInteractive -EncodedCommand {}",
                general_purpose::STANDARD.encode(bytes)
            ));
            None
        } else {
            command.arg("sh -s");
            Some(format!("mode={}\n{}", config.accelerator, collector::LINUX_SCRIPT).into_bytes())
        };
        let limit = if config.platform == "windows" { 60 } else { 25 };
        let (success, output, errors) = run(&mut command, input, Duration::from_secs(limit))?;
        if !success {
            return Err(classify_error(&errors));
        }
        collector::parse_output(&output, config)
    }
    fn scan(&self, config: &NodeConfig) -> Result<Vec<HostKey>, String> {
        let mut resolved_host = config.host.clone();
        let mut port = config.port;
        if config.ssh_alias {
            let mut command = self.command(config)?;
            command.arg("-G").arg(&config.host);
            let (success, output, _) = run(&mut command, None, Duration::from_secs(8))?;
            if !success {
                return Err("无法解析 SSH 别名".into());
            }
            let options: HashMap<&str, &str> = output
                .lines()
                .filter_map(|line| line.split_once(' '))
                .collect();
            if options
                .get("proxyjump")
                .is_some_and(|value| *value != "none")
                || options
                    .get("proxycommand")
                    .is_some_and(|value| *value != "none")
                || options
                    .get("hostkeyalias")
                    .is_some_and(|value| *value != "none")
            {
                return Err(
                    "此别名使用跳板机或 HostKeyAlias，请先在终端核验目标主机指纹，再测试连接"
                        .into(),
                );
            }
            resolved_host = options
                .get("hostname")
                .ok_or("SSH 别名缺少 HostName")?
                .to_string();
            port = options
                .get("port")
                .and_then(|value| value.parse().ok())
                .unwrap_or(22);
            let mut resolved = config.clone();
            resolved.host = resolved_host.clone();
            resolved.port = port;
            resolved.validate()?;
        }
        let mut command = Command::new(executable("ssh-keyscan"));
        command
            .args([
                "-T",
                "5",
                "-p",
                &port.to_string(),
                "-t",
                "ed25519,ecdsa,rsa",
            ])
            .arg(&resolved_host);
        let (_, output, _) = run(&mut command, None, Duration::from_secs(10))?;
        let keys: Vec<HostKey> = output
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() != 3 {
                    return None;
                }
                let decoded = general_purpose::STANDARD.decode(parts[2]).ok()?;
                let fingerprint = format!(
                    "SHA256:{}",
                    general_purpose::STANDARD_NO_PAD.encode(Sha256::digest(decoded))
                );
                Some(HostKey {
                    host: parts[0].into(),
                    key_type: parts[1].into(),
                    public_key: parts[2].into(),
                    fingerprint,
                })
            })
            .collect();
        if keys.is_empty() {
            Err("无法读取主机公钥，请检查 SSH 端口和网络；未添加任何信任记录".into())
        } else {
            Ok(keys)
        }
    }
    pub fn probe(&self, config: &NodeConfig) -> Result<ProbeResult, String> {
        match self.collect(config) {
            Ok(sample) => Ok(ProbeResult {
                status: "connected".into(),
                message: "SSH 连接及系统采集通过".into(),
                token: None,
                keys: vec![],
                sample: Some(sample),
            }),
            Err(error) if error.starts_with("HOST_UNKNOWN:") => {
                let keys = self.scan(config)?;
                let token = new_id();
                let mut pending = self.pending.lock().map_err(|_| "连接状态不可用")?;
                pending.retain(|_, entry| entry.expires > timestamp());
                pending.insert(
                    token.clone(),
                    Pending {
                        config: config.clone(),
                        keys: keys.clone(),
                        expires: timestamp() + 300,
                    },
                );
                Ok(ProbeResult {
                    status: "verify_host".into(),
                    message: "首次连接，请通过可信渠道核对各主机指纹".into(),
                    token: Some(token),
                    keys,
                    sample: None,
                })
            }
            Err(error) => Ok(ProbeResult {
                status: "failed".into(),
                message: error,
                token: None,
                keys: vec![],
                sample: None,
            }),
        }
    }
    pub fn trust(&self, token: &str) -> Result<ProbeResult, String> {
        let pending = self
            .pending
            .lock()
            .map_err(|_| "连接状态不可用")?
            .remove(token)
            .ok_or("指纹核验已过期，请重新测试连接")?;
        if pending.expires < timestamp() {
            return Err("指纹核验已过期，请重新测试连接".into());
        }
        let mut file = OpenOptions::new()
            .append(true)
            .open(&self.known_hosts)
            .map_err(|error| error.to_string())?;
        for key in pending.keys {
            writeln!(file, "{} {} {}", key.host, key.key_type, key.public_key)
                .map_err(|error| error.to_string())?;
        }
        file.sync_all().map_err(|error| error.to_string())?;
        self.probe(&pending.config)
    }
    pub fn aliases(&self) -> Result<Vec<String>, String> {
        let path = home().join(".ssh/config");
        if !path.exists() {
            return Ok(Vec::new());
        }
        let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
        let mut aliases = Vec::new();
        for line in text.lines() {
            let mut tokens = line.split('#').next().unwrap_or("").split_whitespace();
            if tokens
                .next()
                .is_some_and(|value| value.eq_ignore_ascii_case("host"))
            {
                aliases.extend(
                    tokens
                        .filter(|value| !value.contains(['*', '?', '!']) && !value.starts_with('-'))
                        .map(str::to_string),
                );
            }
        }
        aliases.sort();
        aliases.dedup();
        aliases.truncate(100);
        Ok(aliases)
    }
}
pub fn classify_error(errors: &str) -> String {
    if errors.contains("REMOTE HOST IDENTIFICATION HAS CHANGED") || errors.contains("Offending") {
        return "主机指纹不匹配，已停止连接。请先在终端核实主机身份".into();
    }
    if errors.contains("Host key verification failed")
        || errors.contains("No ") && errors.contains("host key is known")
    {
        return "HOST_UNKNOWN:主机尚未受信任".into();
    }
    if errors.contains("Permission denied") || errors.contains("no such identity") {
        return "SSH 密钥认证失败，请检查用户、私钥与 ssh-agent".into();
    }
    if errors.contains("timed out")
        || errors.contains("Connection refused")
        || errors.contains("No route")
    {
        return "SSH 连接失败，请检查网络、主机地址和端口".into();
    }
    if errors.contains("Could not resolve") {
        return "无法解析主机名，请检查地址或 SSH 别名".into();
    }
    if errors.contains("powershell") || errors.contains("sh:") {
        return "远端采集命令失败，请检查节点操作系统和 Shell".into();
    }
    "SSH 采集失败，请在终端使用相同连接配置检查权限与驱动".into()
}
