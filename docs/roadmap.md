# 版本演进与后续迭代路线图

## 1. 已发布版本记录

- **`v0.1.0`**：单端口统一 Web 控制台（`axum` + `rust-embed` + `React`）、Argon2id 持久化认证、同源 Mihomo REST/WS 反代、订阅/本地/聚合配置、5 件套覆写（含 `rquickjs`）、手动节点池、Clash Verge Rev 导入、可视化规则中心（预设 `mrs` 规则集 + 命中模拟）、SQLite WAL 遥测与日志、GitHub Actions 自动构建发布。
- **`v0.2.0`**：关键词/正则自定义与地区自动选择策略组（6 个地区预设、实时匹配预览、0 匹配自动跳过）。
- **`v0.3.0`**：多内核库（`mihomo` / `sing-box` 在线下载与上传）、`sing-box` 一等公民编译器（启用 `experimental.clash_api`）、多实例并发运行时与 `telemetry.db` 自动分区迁移、单内核多端口分流绑定（`strict` / `keep_direct` + 冲突预检）。
- **`v0.3.1`**：针对 `sing-box v1.14.12` 本地化缓存 `.srs` 规则集（修复启动死锁与弃用警告）并补全原生 `anytls` 节点转换。
- **`v0.3.2`**：全局分配器切换为 `mimalloc`（Rust 主进程 `Pss_Anon` 从 `49.0 MB` 降至 `22.5 MB`，**-54.1%**）。

---

## 2. 后续迭代建议（按优先级排序）

### P0 · 安全与稳健性
- **主代理端口访问控制与认证**：目前多端口绑定（`port_bindings`）已支持可选 `username`/`password`，但主 `mixed_port` 尚无认证开关与局域网 CIDR 白名单（如仅允许 `127.0.0.0/8` + `192.168.0.0/16`），建议补齐。
- **实例启动就绪探测（Readiness Probe）**：`start_instance_process` 目前固定等待 `600ms`；建议轮询 `127.0.0.1:<controller_port>/version`（超时 5s，进程提前退出即快速失败），避免刚启动时反代瞬时返回 `502`。
- **延迟健康检查与节点自动容灾**：针对偶发失效的 `url-test` 节点，提供可配置的更短探测间隔与面板一键触发「全部自动组重测」。

### P1 · `sing-box` 能力对齐
- **`rule-providers` 规则集编译**：目前 `singbox_compiler.rs` 已处理 `GEOSITE`/`GEOIP`，后续可扩展把 `RULE-SET` 映射到对应的远程/本地 `.srs` 或 Mihomo/sing-box 转换缓存。
- **DNS 分流增强**：支持按 CN / 海外区分 `sing-box` `dns.servers` 与 `dns.rules`，以及可选 fake-ip。
- **更多协议与策略组提示**：按需补全 `wireguard`、`ssh` 等少见协议；针对 `load-balance` / `fallback` 提供更细粒度策略提示或文档说明。

### P2 · 运维与工程化
- **多架构 CI 构建**：在 `.github/workflows/build.yml` 中增加 `linux-arm64` 构建矩阵，适配树莓派 / 软路由设备。
- **清理死代码与告警**：移除或标记 `src/config.rs` / `src/mihomo.rs` 中保留的旧单实例辅助函数（`active_config`、`core_status`、`stop_core`、`reload_or_restart_core`），保持 `cargo check` 零告警。
- **自动定期备份与 `telemetry.db` 压缩**：定期 `PRAGMA wal_checkpoint(TRUNCATE)` 或 `VACUUM`，控制磁盘体积。
- **实例级规则/配置预览页**：在 `InstancesPage` 直接预览某个 `sing-box` 实例编译出的脱敏 JSON 或 `mihomo` YAML，便于排障。
- **前端构建产物管理与测试**：将自动化 API 烟测（登录、多端口冲突预检、规则模拟、双引擎配置校验）纳入 CI。
