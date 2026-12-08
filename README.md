# NodeScope

跨平台算力集群监控桌面应用，使用 Tauri 2、React、TypeScript 与 Rust。界面包含集群总览、空闲卡筛选、节点详情、资源历史、连接管理和告警中心。

## 运行

需要 Node.js 22、当前稳定版 Rust 和系统 OpenSSH。macOS 需要 Xcode Command Line Tools，Windows 需要 Visual Studio C++ Build Tools、WebView2 和 OpenSSH Client，Linux 需要 WebKitGTK 4.1 与托盘相关开发库。

```sh
npm ci
npm run desktop
```

仅查看浏览器演示：

```sh
npm run dev
```

打开终端打印的本机地址。浏览器只有演示模式，真实 SSH 采集使用桌面版。演示节点与真实配置分开保存；桌面切换演示不会改变真实节点或其后台采样。

## 添加真实节点

1. 使用“真实节点”模式，点击“添加节点”。
2. 填写主机地址、用户名、SSH 端口，选择 Linux 或 Windows。
3. 私钥路径可以留空，沿用系统 SSH 配置或 ssh-agent。加密私钥请先执行 `ssh-add`，应用不弹密码输入框。
4. 也可导入主 `~/.ssh/config` 文件中的具体 Host。Include 内的别名可手动填写，端口、IdentityFile 和 ProxyJump 仍由系统 OpenSSH 解析。
5. 点击“测试连接”。首次连接展示 `ssh-keyscan` 读到的各主机公钥指纹，请与管理员提供的可信指纹核对后继续。指纹不匹配时停止连接，不自动覆盖已有信任。
6. 保存后开始采样；也允许先保存未连接的配置，再手动测试或刷新。

首次核验的公钥写入应用自己的 `known_hosts`，不改写系统 SSH 配置。带 ProxyJump、ProxyCommand 或 HostKeyAlias 的别名，首次目标指纹请先在终端核验，应用不会绕过跳板机的指纹检查。

## 采集范围

| 节点 | 采集内容 | 要求 |
| --- | --- | --- |
| Linux 系统 | CPU 差分、可用内存、根文件系统容量、默认 IPv4 网卡速率、运行时长 | `/proc`、POSIX sh、awk、df；网络采集使用 ip |
| NVIDIA GPU | 利用率、显存、温度、功耗、计算 PID 与使用者 | `nvidia-smi` 和计算进程查询权限 |
| 华为昇腾 NPU | AI Core、设备内存/HBM、温度、功耗、健康状态、计算进程 | `npu-smi info`；兼容测试所覆盖的 310B/910B 文本表格 |
| Windows 系统与 NVIDIA | CPU、内存、系统盘、物理网卡速率、GPU 与计算进程 | Windows OpenSSH Server、Windows PowerShell 5.1+、CIM；网卡统计不可用时回退性能计数器；GPU 要求 nvidia-smi |
| TDA4VM 与其他加速器 | 系统资源可以监控，加速器指标尚待适配 | 暂不提供 C7x/MMA 利用率 |

不会安装远端 Agent，也不执行任务结束、进程终止或文件写入。Linux 通过 SSH 标准输入执行固定采集脚本，Windows 通过 UTF-16LE 编码的 PowerShell 脚本采集。所有动态连接参数以进程参数传递，主机名和用户名经过校验。

昇腾驱动输出可能不同，无法识别的字段保留为未知；MIG/vGPU、昇腾虚拟化、多芯片特殊输出尚需实际设备验证。Windows 计算进程显存可能被驱动标记为 N/A，此时显示未知。Linux 磁盘当前显示根文件系统，不汇总其他挂载盘。

## 状态与数据

- 空闲判定要求采样有效、利用率小于 5%、无计算进程，设备内存不超过 `max(512 MiB, 2% 总容量)`；昇腾还需明确报告健康。高温设备不计为空闲。此判定不代表调度器已预留资源。
- 进程查询失败或指标缺失时不判为空闲。离线保留最后一次采样，超过 `max(60 秒, 3 × 刷新间隔)` 的读数标为过期。
- Rust 后台采样最多 3 台并发，单次 SSH 采集最多约 25 秒。窗口关闭后继续后台采样，从托盘菜单重新打开或退出。
- 暂停只阻止新一轮自动采样，已开始的采样会完成；手动刷新仍可执行。休眠与应用退出期间不采样。
- 原始采样保留 7 天，历史曲线按时间桶抽取最多约 180 个最新样本，断连区间不补成零值或连线。
- 连接失败、高温、设备健康异常生成告警，恢复后保留记录 30 天。确认已查看与故障恢复独立；缺失温度不会被当作恢复。
- 目前提供窗口内的新告警提示，尚未接入操作系统通知和自动更新。
- SQLite 保存配置、采样与告警，配置仅含私钥路径，不保存私钥正文、密码、Token。

数据位于系统应用数据目录下的 `app.nodescope.desktop`，具体路径在“偏好设置”展示。移除节点需要二次确认，并删除其本地历史与告警，远端任务不受影响。

## 验证

```sh
npm run test
npm run build
cargo test --locked --no-default-features --manifest-path src-tauri/Cargo.toml
```

额外的隔离 SSH 测试需要本机 `sshd` 与 Python 3（仅测试使用）：

```sh
python3 scripts/ssh-smoke.py
```

测试临时生成 Ed25519 密钥，监听随机 localhost 端口，检查首次核验、受信任连接、SSH 采集、SQLite 持久化、主机换钥拒绝以及保留历史。测试涵盖中文、空格、`!`、`&` 和括号路径，结束后停止临时 SSH 服务并清理测试目录。

## 打包

```sh
npm run package
```

macOS 可限定输出：

```sh
npm run tauri -- build --bundles app,dmg
```

产物在 `src-tauri/target/release/bundle/`。macOS、Windows、Linux 应在各自系统构建；随附 GitHub Actions 三平台构建配置，仅上传工作流产物，不发布 Release。

当前 macOS 安装包为本地开发构建，未做 Developer ID 公证；Windows/Linux 工作流已配置，尚未在目标平台执行验证。此版本还需用真实 NVIDIA/昇腾/Windows 节点进一步验证驱动兼容性。
