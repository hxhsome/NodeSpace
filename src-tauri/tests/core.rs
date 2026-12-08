use nodescope_core::{collector, model::*, ssh, storage::Store};

fn config() -> NodeConfig {
    NodeConfig {
        id: "fixture".into(),
        name: "研发 & GPU (测试!)".into(),
        host: "127.0.0.1".into(),
        port: 22,
        username: "operator".into(),
        identity_file: None,
        ssh_alias: false,
        accelerator: "auto".into(),
        platform: "linux".into(),
    }
}

#[test]
fn parses_nvidia_metrics_and_process_ownership() {
    let sample =
        collector::parse_output(include_str!("fixtures/linux-nvidia.txt"), &config()).unwrap();
    assert_eq!(sample.cpu_percent, Some(12.5));
    assert_eq!(sample.devices.len(), 2);
    assert!(sample.devices[0].idle(80.0));
    assert!(!sample.devices[1].idle(80.0));
    assert_eq!(sample.devices[1].process_count, Some(1));
    assert_eq!(sample.processes[0].name, "python, worker");
    assert_eq!(sample.processes[0].user, "research");
}

#[test]
fn incomplete_readings_do_not_become_idle() {
    let text = include_str!("fixtures/linux-nvidia.txt")
        .replace("@@NVIDIA_PROCESSES_OK", "@@UNKNOWN")
        .replace("0, 100, 24576", "[N/A], 100, 24576");
    let sample = collector::parse_output(&text, &config()).unwrap();
    assert_eq!(sample.devices[0].utilization, None);
    assert_eq!(sample.devices[0].process_count, None);
    assert!(!sample.devices[0].idle(80.0));
    assert!(collector::parse_output("@@SYSTEM\ncpu=20", &config()).is_err());
}

#[test]
fn parses_ascend_chip_memory_health_and_processes() {
    let (devices, processes) = collector::parse_ascend(include_str!("fixtures/ascend.txt"));
    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0].index, "0.0");
    assert_eq!(devices[0].memory_total_mb, Some(65536.0));
    assert!(devices[0].idle(80.0));
    assert_eq!(devices[1].index, "1.0");
    assert_eq!(devices[1].memory_used_mb, Some(3790.0));
    assert_eq!(devices[1].healthy, Some(false));
    assert!(!devices[1].idle(80.0));
    assert_eq!(processes[0].device_index, "1.0");
    let (devices, _) = collector::parse_ascend(
        include_str!("fixtures/ascend.txt")
            .split("| NPU     Chip     PID")
            .next()
            .unwrap(),
    );
    assert_eq!(devices[0].process_count, None);
    assert!(!devices[0].idle(80.0));
}

#[test]
fn accepts_windows_json_and_null_network_values() {
    let text = "@@SYSTEM_JSON\n{\"os\":\"Windows 11\",\"cpu\":5,\"memory_total\":16384,\"memory_used\":1024,\"network_rx\":null}\n@@NVIDIA\n@@END\n";
    let sample = collector::parse_output(text, &config()).unwrap();
    assert_eq!(sample.os, "Windows 11");
    assert_eq!(sample.network_rx_bps, None);
    assert_eq!(sample.memory_used_mb, Some(1024.0));
}

#[test]
fn disallows_option_injection_and_invalid_identity_paths() {
    let mut config = config();
    config.host = "-oProxyCommand=evil".into();
    assert!(config.validate().is_err());
    config.host = "example.org;touch /tmp/evil".into();
    assert!(config.validate().is_err());
    config.host = "example.org".into();
    config.username = "-oBad".into();
    assert!(config.validate().is_err());
    config.username = "operator".into();
    config.identity_file = Some("C:\\研发 & 项目 (!)/key".into());
    assert!(config.validate().is_ok());
    config.identity_file = Some("key\nProxyCommand evil".into());
    assert!(config.validate().is_err());
    assert!(ssh::classify_error(
        "REMOTE HOST IDENTIFICATION HAS CHANGED! Host key verification failed"
    )
    .contains("指纹不匹配"));
}

#[test]
fn sqlite_preserves_samples_deduplicates_alerts_and_keeps_ack_separate() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("monitor.sqlite");
    let mut store = Store::open(&path).unwrap();
    let config = config();
    store.save_node(&config).unwrap();
    let mut sample =
        collector::parse_output(include_str!("fixtures/linux-nvidia.txt"), &config).unwrap();
    store.record(&config.id, Ok(sample.clone())).unwrap();
    assert_eq!(store.alerts().unwrap().len(), 1);
    store.record(&config.id, Err("连接超时".into())).unwrap();
    store.record(&config.id, Err("连接超时".into())).unwrap();
    let alerts = store.alerts().unwrap();
    assert_eq!(alerts.len(), 2);
    let offline = alerts.iter().find(|alert| alert.kind == "offline").unwrap();
    store.acknowledge(offline.id).unwrap();
    assert!(store
        .alerts()
        .unwrap()
        .iter()
        .find(|alert| alert.id == offline.id)
        .unwrap()
        .resolved_at
        .is_none());
    let saved = store.nodes().unwrap();
    assert_eq!(saved[0].status, "offline");
    assert_eq!(
        saved[0].sample.as_ref().unwrap().devices[1].temperature,
        Some(81.0)
    );
    for device in &mut sample.devices {
        device.temperature = None;
    }
    store.record(&config.id, Ok(sample.clone())).unwrap();
    assert!(store
        .alerts()
        .unwrap()
        .iter()
        .find(|alert| alert.kind == "temperature")
        .unwrap()
        .resolved_at
        .is_none());
    for device in &mut sample.devices {
        device.temperature = Some(40.0);
    }
    store.record(&config.id, Ok(sample)).unwrap();
    assert!(store
        .alerts()
        .unwrap()
        .iter()
        .all(|alert| alert.resolved_at.is_some()));
    drop(store);
    let reopened = Store::open(&path).unwrap();
    assert!(!reopened.history(&config.id, 24).unwrap().is_empty());
    assert_eq!(reopened.nodes().unwrap()[0].config.name, config.name);
    reopened.remove_node(&config.id).unwrap();
    assert!(reopened.nodes().unwrap().is_empty());
    assert!(reopened.alerts().unwrap().is_empty());
}

#[test]
fn discards_in_flight_results_after_connection_changes() {
    let directory = tempfile::tempdir().unwrap();
    let mut store = Store::open(&directory.path().join("monitor.sqlite")).unwrap();
    let original = config();
    store.save_node(&original).unwrap();
    let sample =
        collector::parse_output(include_str!("fixtures/linux-nvidia.txt"), &original).unwrap();
    let mut updated = original.clone();
    updated.host = "192.0.2.80".into();
    store.save_node(&updated).unwrap();
    store.record_for_config(&original, Ok(sample)).unwrap();
    assert!(store.nodes().unwrap()[0].sample.is_none());
    assert!(store.alerts().unwrap().is_empty());
}
