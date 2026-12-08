use crate::model::*;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

pub struct Store {
    connection: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self, String> {
        let connection = Connection::open(path).map_err(|error| error.to_string())?;
        connection.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;
            CREATE TABLE IF NOT EXISTS nodes(id TEXT PRIMARY KEY, config TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'unknown', error TEXT, last_attempt INTEGER);
            CREATE TABLE IF NOT EXISTS samples(id INTEGER PRIMARY KEY, node_id TEXT NOT NULL REFERENCES nodes(id) ON DELETE CASCADE, timestamp INTEGER NOT NULL, payload TEXT NOT NULL);
            CREATE INDEX IF NOT EXISTS samples_lookup ON samples(node_id, timestamp);
            CREATE TABLE IF NOT EXISTS alerts(id INTEGER PRIMARY KEY, node_id TEXT NOT NULL REFERENCES nodes(id) ON DELETE CASCADE, kind TEXT NOT NULL, message TEXT NOT NULL, created_at INTEGER NOT NULL, resolved_at INTEGER, acknowledged INTEGER NOT NULL DEFAULT 0);
            CREATE UNIQUE INDEX IF NOT EXISTS active_alert ON alerts(node_id,kind) WHERE resolved_at IS NULL;
            CREATE TABLE IF NOT EXISTS preferences(key TEXT PRIMARY KEY, value TEXT NOT NULL);"
        ).map_err(|error| error.to_string())?;
        Ok(Self { connection })
    }

    pub fn settings(&self) -> Result<Settings, String> {
        let saved: Option<String> = self
            .connection
            .query_row(
                "SELECT value FROM preferences WHERE key='settings'",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| error.to_string())?;
        match saved {
            Some(value) => serde_json::from_str(&value).map_err(|error| error.to_string()),
            None => Ok(Settings::default()),
        }
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<(), String> {
        if ![5, 10, 20, 30, 60].contains(&settings.interval)
            || !(50.0..=110.0).contains(&settings.temperature)
            || !["dark", "light"].contains(&settings.theme.as_str())
        {
            return Err("设置参数无效".into());
        }
        self.connection.execute("INSERT INTO preferences(key,value) VALUES('settings',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [serde_json::to_string(settings).map_err(|error| error.to_string())?]).map_err(|error| error.to_string())?;
        Ok(())
    }

    pub fn nodes(&self) -> Result<Vec<NodeView>, String> {
        let mut statement = self.connection.prepare("SELECT config,status,error,last_attempt,(SELECT payload FROM samples WHERE node_id=nodes.id ORDER BY timestamp DESC,id DESC LIMIT 1) FROM nodes ORDER BY rowid").map_err(|error| error.to_string())?;
        let records = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<i64>>(3)?,
                    row.get::<_, Option<String>>(4)?,
                ))
            })
            .map_err(|error| error.to_string())?;
        records
            .map(|record| {
                let (config, status, error, last_attempt, payload) =
                    record.map_err(|error| error.to_string())?;
                Ok(NodeView {
                    config: serde_json::from_str(&config).map_err(|error| error.to_string())?,
                    status,
                    error,
                    last_attempt,
                    sample: payload
                        .map(|value| serde_json::from_str(&value))
                        .transpose()
                        .map_err(|error| error.to_string())?,
                })
            })
            .collect()
    }

    pub fn save_node(&self, config: &NodeConfig) -> Result<(), String> {
        config.validate()?;
        let existing = self.nodes()?;
        if existing.iter().any(|node| {
            node.config.id != config.id
                && (node.config.name == config.name
                    || node.config.host == config.host
                        && node.config.port == config.port
                        && node.config.username == config.username)
        }) {
            return Err("节点名称或连接已经存在".into());
        }
        let value = serde_json::to_string(config).map_err(|error| error.to_string())?;
        self.connection.execute("INSERT INTO nodes(id,config) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET config=excluded.config,status='unknown',error=NULL", params![config.id,value]).map_err(|error| error.to_string())?;
        Ok(())
    }

    pub fn remove_node(&self, id: &str) -> Result<(), String> {
        self.connection
            .execute("DELETE FROM nodes WHERE id=?1", [id])
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    fn raise(&self, node_id: &str, kind: &str, message: &str) -> Result<(), String> {
        self.connection.execute("INSERT INTO alerts(node_id,kind,message,created_at) VALUES(?1,?2,?3,?4) ON CONFLICT DO NOTHING",params![node_id,kind,message,timestamp()]).map_err(|error| error.to_string())?;
        Ok(())
    }

    fn resolve(&self, node_id: &str, kind: &str) -> Result<(), String> {
        self.connection.execute("UPDATE alerts SET resolved_at=?1 WHERE node_id=?2 AND kind=?3 AND resolved_at IS NULL",params![timestamp(),node_id,kind]).map_err(|error| error.to_string())?;
        Ok(())
    }

    pub fn record_for_config(
        &mut self,
        config: &NodeConfig,
        result: Result<Sample, String>,
    ) -> Result<(), String> {
        if self.nodes()?.iter().any(|node| node.config == *config) {
            self.record(&config.id, result)?;
        }
        Ok(())
    }

    pub fn record(&mut self, id: &str, result: Result<Sample, String>) -> Result<(), String> {
        let threshold = self.settings()?.temperature;
        let node_exists: bool = self
            .connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM nodes WHERE id=?1)",
                [id],
                |row| row.get(0),
            )
            .map_err(|error| error.to_string())?;
        if !node_exists {
            return Ok(());
        }
        self.connection
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(|error| error.to_string())?;
        let operation = (|| -> Result<(), String> {
            match result {
                Ok(sample) => {
                    self.connection
                        .execute(
                            "INSERT INTO samples(node_id,timestamp,payload) VALUES(?1,?2,?3)",
                            params![
                                id,
                                sample.timestamp,
                                serde_json::to_string(&sample).map_err(|error| error.to_string())?
                            ],
                        )
                        .map_err(|error| error.to_string())?;
                    self.connection.execute("UPDATE nodes SET status='online',error=NULL,last_attempt=?1 WHERE id=?2",params![timestamp(),id]).map_err(|error| error.to_string())?;
                    self.resolve(id, "offline")?;
                    let temperatures: Vec<f64> = sample
                        .devices
                        .iter()
                        .filter_map(|device| device.temperature)
                        .collect();
                    if temperatures.iter().any(|value| *value >= threshold) {
                        self.raise(
                            id,
                            "temperature",
                            &format!(
                                "设备温度达到 {:.0}°C，阈值 {:.0}°C",
                                temperatures.iter().copied().fold(0.0, f64::max),
                                threshold
                            ),
                        )?;
                    } else if !sample.devices.is_empty()
                        && temperatures.len() == sample.devices.len()
                    {
                        self.resolve(id, "temperature")?;
                    }
                    if sample
                        .devices
                        .iter()
                        .any(|device| device.healthy == Some(false))
                    {
                        self.raise(id, "health", "设备报告健康状态异常")?;
                    } else if !sample.devices.is_empty()
                        && sample
                            .devices
                            .iter()
                            .all(|device| device.healthy == Some(true))
                    {
                        self.resolve(id, "health")?;
                    }
                }
                Err(message) => {
                    self.connection.execute("UPDATE nodes SET status='offline',error=?1,last_attempt=?2 WHERE id=?3",params![message,timestamp(),id]).map_err(|error| error.to_string())?;
                    self.raise(id, "offline", &message)?;
                }
            }
            self.connection
                .execute(
                    "DELETE FROM samples WHERE timestamp<?1",
                    [timestamp() - 7 * 86400],
                )
                .map_err(|error| error.to_string())?;
            self.connection
                .execute(
                    "DELETE FROM alerts WHERE resolved_at IS NOT NULL AND resolved_at<?1",
                    [timestamp() - 30 * 86400],
                )
                .map_err(|error| error.to_string())?;
            Ok(())
        })();
        if operation.is_ok() {
            self.connection
                .execute_batch("COMMIT")
                .map_err(|error| error.to_string())?;
        } else {
            let _ = self.connection.execute_batch("ROLLBACK");
        }
        operation
    }

    pub fn history(&self, id: &str, hours: u32) -> Result<Vec<Sample>, String> {
        let bucket = (hours.clamp(1, 168) as i64 * 3600 / 180).max(1);
        let mut statement = self.connection.prepare("SELECT payload FROM samples WHERE id IN (SELECT MAX(id) FROM samples WHERE node_id=?1 AND timestamp>=?2 GROUP BY timestamp / ?3) ORDER BY timestamp,id").map_err(|error| error.to_string())?;
        let records = statement
            .query_map(
                params![id, timestamp() - hours.clamp(1, 168) as i64 * 3600, bucket],
                |row| row.get::<_, String>(0),
            )
            .map_err(|error| error.to_string())?;
        records
            .map(|record| {
                serde_json::from_str(&record.map_err(|error| error.to_string())?)
                    .map_err(|error| error.to_string())
            })
            .collect()
    }

    pub fn alerts(&self) -> Result<Vec<Alert>, String> {
        let mut statement = self.connection.prepare("SELECT alerts.id,alerts.node_id,nodes.config,kind,message,created_at,resolved_at,acknowledged FROM alerts JOIN nodes ON nodes.id=alerts.node_id ORDER BY created_at DESC,alerts.id DESC LIMIT 500").map_err(|error| error.to_string())?;
        let records = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, Option<i64>>(6)?,
                    row.get::<_, bool>(7)?,
                ))
            })
            .map_err(|error| error.to_string())?;
        records
            .map(|record| {
                let (id, node_id, config, kind, message, created_at, resolved_at, acknowledged) =
                    record.map_err(|error| error.to_string())?;
                let config: NodeConfig =
                    serde_json::from_str(&config).map_err(|error| error.to_string())?;
                Ok(Alert {
                    id,
                    node_id,
                    node_name: config.name,
                    kind,
                    message,
                    created_at,
                    resolved_at,
                    acknowledged,
                })
            })
            .collect()
    }

    pub fn acknowledge(&self, id: i64) -> Result<(), String> {
        self.connection
            .execute("UPDATE alerts SET acknowledged=1 WHERE id=?1", [id])
            .map_err(|error| error.to_string())?;
        Ok(())
    }
}
