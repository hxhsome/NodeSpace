pub mod collector;
pub mod model;
pub mod ssh;
pub mod storage;

use model::*;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};

pub struct Backend {
    store: Mutex<storage::Store>,
    pub ssh: ssh::Ssh,
    directory: PathBuf,
    refresh_lock: Mutex<()>,
    paused: AtomicBool,
}
impl Backend {
    pub fn open(directory: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
        let store = storage::Store::open(&directory.join("nodescope.sqlite"))?;
        let ssh = ssh::Ssh::new(&directory)?;
        Ok(Self {
            store: Mutex::new(store),
            ssh,
            directory,
            refresh_lock: Mutex::new(()),
            paused: AtomicBool::new(false),
        })
    }
    pub fn dashboard(&self) -> Result<Dashboard, String> {
        let store = self.store.lock().map_err(|_| "数据库不可用")?;
        Ok(Dashboard {
            nodes: store.nodes()?,
            alerts: store.alerts()?,
            settings: store.settings()?,
            storage_path: self.directory.to_string_lossy().into(),
        })
    }
    pub fn save(&self, mut config: NodeConfig) -> Result<NodeConfig, String> {
        if config.id.is_empty() {
            config.id = ssh::new_id();
        }
        config.name = config.name.trim().into();
        config.host = config.host.trim().into();
        config.username = config.username.trim().into();
        self.store
            .lock()
            .map_err(|_| "数据库不可用")?
            .save_node(&config)?;
        Ok(config)
    }
    pub fn remove(&self, id: &str) -> Result<(), String> {
        self.store
            .lock()
            .map_err(|_| "数据库不可用")?
            .remove_node(id)
    }
    pub fn history(&self, id: &str, hours: u32) -> Result<Vec<Sample>, String> {
        self.store
            .lock()
            .map_err(|_| "数据库不可用")?
            .history(id, hours)
    }
    pub fn settings(&self, settings: &Settings) -> Result<(), String> {
        self.store
            .lock()
            .map_err(|_| "数据库不可用")?
            .save_settings(settings)
    }
    pub fn acknowledge(&self, id: i64) -> Result<(), String> {
        self.store
            .lock()
            .map_err(|_| "数据库不可用")?
            .acknowledge(id)
    }
    pub fn pause(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }
    pub fn start_sampler(self: &Arc<Self>) {
        let backend = Arc::clone(self);
        thread::spawn(move || loop {
            if !backend.paused.load(Ordering::Relaxed) {
                let _ = backend.refresh(None);
            }
            let mut elapsed = 0;
            loop {
                thread::sleep(Duration::from_secs(1));
                elapsed += 1;
                let interval = backend
                    .dashboard()
                    .map(|dashboard| dashboard.settings.interval)
                    .unwrap_or(20);
                if elapsed >= interval {
                    break;
                }
            }
        });
    }
    pub fn refresh(self: &Arc<Self>, ids: Option<Vec<String>>) -> Result<Dashboard, String> {
        let _guard = self
            .refresh_lock
            .try_lock()
            .map_err(|_| "上一轮采样尚未结束")?;
        let nodes: Vec<NodeConfig> = self
            .dashboard()?
            .nodes
            .into_iter()
            .filter(|node| {
                ids.as_ref()
                    .is_none_or(|selected| selected.contains(&node.config.id))
            })
            .map(|node| node.config)
            .collect();
        for chunk in nodes.chunks(3) {
            let results = thread::scope(|scope| {
                let jobs: Vec<_> = chunk
                    .iter()
                    .map(|config| {
                        let backend = Arc::clone(self);
                        scope.spawn(move || {
                            let sample = backend.ssh.collect(config);
                            (config.clone(), sample)
                        })
                    })
                    .collect();
                jobs.into_iter()
                    .map(|job| job.join().map_err(|_| "采集任务失败".to_string()))
                    .collect::<Result<Vec<_>, _>>()
            })?;
            let mut store = self.store.lock().map_err(|_| "数据库不可用")?;
            for (config, result) in results {
                store.record_for_config(&config, result)?;
            }
        }
        self.dashboard()
    }
}
