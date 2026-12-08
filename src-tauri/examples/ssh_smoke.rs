use nodescope_core::{model::NodeConfig, Backend};
use std::{path::PathBuf, sync::Arc};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let directory = PathBuf::from(&args[1]);
    let backend = Arc::new(Backend::open(directory).unwrap());
    let config = NodeConfig {
        id: "ssh-smoke".into(),
        name: "隔离 SSH 测试节点".into(),
        host: "127.0.0.1".into(),
        port: args[2].parse().unwrap(),
        username: args[3].clone(),
        identity_file: Some(args[4].clone()),
        ssh_alias: false,
        accelerator: "nvidia".into(),
        platform: "linux".into(),
    };
    let probe = backend.ssh.probe(&config).unwrap();
    match args[5].as_str() {
        "initial" => {
            assert_eq!(probe.status, "verify_host", "{}", probe.message);
            assert!(!probe.keys.is_empty());
            let verified = backend.ssh.trust(probe.token.as_deref().unwrap()).unwrap();
            assert_eq!(verified.status, "connected", "{}", verified.message);
            backend.save(config).unwrap();
            let dashboard = backend.refresh(None).unwrap();
            assert_eq!(dashboard.nodes[0].status, "online");
            assert_eq!(dashboard.nodes[0].sample.as_ref().unwrap().devices.len(), 2);
            assert!(!backend.history("ssh-smoke", 1).unwrap().is_empty());
        }
        "known" => {
            assert_eq!(probe.status, "connected", "{}", probe.message);
        }
        "mismatch" => {
            assert_eq!(probe.status, "failed");
            assert!(probe.message.contains("指纹不匹配"), "{}", probe.message);
            let dashboard = backend.refresh(None).unwrap();
            assert_eq!(dashboard.nodes[0].status, "offline");
            assert!(dashboard.nodes[0].sample.is_some());
        }
        _ => panic!("Unknown test phase"),
    }
    println!("SSH smoke phase {}: passed", args[5]);
}
