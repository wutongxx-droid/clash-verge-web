# 系统架构设计

## 1. 总体拓扑与进程模型

`clash-verge-web` 采用单二进制（Rust `axum` + 内嵌 React SPA）托管多内核子进程的架构，由 `systemd --user`（或系统级 `systemd`）守护运行。

```mermaid
flowchart LR
    Browser["浏览器 / LAN 客户端"] -->|HTTP / WS :18088| Web["clash-verge-web (Rust + mimalloc)"]
    ClientA["代理客户端 A"] -->|Mixed :17890| Mihomo["mihomo 子进程 (default)"]
    ClientB["代理客户端 B (如专用地区)"] -->|Mixed/HTTP/SOCKS :17891| Mihomo
    ClientC["代理客户端 C"] -->|Mixed :17900| SingBox["sing-box 子进程 (inst-xxx)"]

    Web -->|REST / WS 127.0.0.1:19097| Mihomo
    Web -->|REST / WS 127.0.0.1:19098| SingBox
    Web -->|WAL 异步写入 / 只读查询| SQLite["data/telemetry.db (SQLite WAL)"]
    Web -->|读写| Store["data/store.json & data/profiles/"]
    Web -->|spawn / kill / validate| Kernels["kernels/<id>/"]
```

### 关键安全与隔离边界
- **管理控制台**：监听 `0.0.0.0:18088`（可配置），受 Argon2id 密码哈希 + 30 天磁盘持久化 `HttpOnly` Session Cookie 保护。
- **内核控制器**：所有实例的 `external-controller` **强制绑定 `127.0.0.1:<controller_port>`**，携带独立随机 `controller_secret`；外部无法直连内核控制器，必须经由后端 `/api/clash/*` 和 `/api/clash-ws/*` 同源鉴权反代。
- **敏感字段脱敏**：`store.json` 中持久化 `controller_secret`，但所有对外响应（`settings_public_json` / `instance_public_json`）均显式剥离该字段。

---

## 2. 配置编译与注入管线

无论是 `mihomo` 还是 `sing-box` 实例，均从同一套 Clash/Mihomo 语义的配置源出发，经过统一编译管线：

```mermaid
flowchart TD
    Base["基础配置 (Remote / Local / Collection 聚合)"] --> Enh["5 件套覆写 (全局 -> 订阅级)"]
    Enh -->|"Merge -> Rules -> Proxies -> Groups -> QuickJS Script"| Groups["自定义/地区策略组注入 (custom_groups)"]
    Groups --> RP["全局 rule-providers 注入"]
    RP --> Branch{"实例引擎类型?"}
    Branch -->|Mihomo| M1["注入实例端口 / DNS / TUN / 控制器"]
    M1 --> M2["注入 listeners (strict: proxy / keep_direct: sub-rules)"]
    M2 --> M3["mihomo -t 校验"]
    M3 --> M4["写入 config.yaml -> 热重载或重启"]

    Branch -->|sing-box| S1["compile_clash_to_singbox (协议/策略组/inbounds/route)"]
    S1 --> S2["localize_singbox_rulesets (缓存 .srs 为 type: local)"]
    S2 --> S3["sing-box check -c 校验"]
    S3 --> S4["写入 config.json -> 启动/重启"]
```

### 管线要点
1. **Collection 聚合模式**：
   - 将多个远程/本地订阅与手动节点池（`manual_nodes`）合并，可选来源前缀与正则包含/排除过滤。
   - 自动生成 `手动选择` / `自动选择` / `负载均衡` / `故障转移` 组及基础局域网/CN 直连规则。
2. **自定义/地区策略组（`custom_groups`）**：
   - 支持关键词或正则匹配节点名称、排除表达式、`url-test`/`fallback`/`load-balance`/`select`、`tolerance`、`lazy`。
   - **0 匹配自动跳过**，避免向内核注入空组导致校验失败。
3. **5 件套覆写（`EnhancementSet`）**：
   - `Rules` 支持 `prepend` / `append` / `delete`；`append` 智能插入到最终 `MATCH` 规则**之前**，防止规则失效。
   - `Script` 运行在 `rquickjs`（QuickJS）沙箱中，入口签名 `function main(config, profileName)`。
4. **`sing-box` 兼容性适配（实测 `v1.14.12`）**：
   - 支持协议：`shadowsocks`、`vmess`、`vless`（含 Reality / uTLS / WS / gRPC）、`trojan`、`hysteria2`、`tuic`、`anytls`、`socks`、`http`。
   - `fallback` / `load-balance` 自动映射为 `urltest` 并记录编译告警（`last_warnings`）。
   - 自动对空引用策略组做不动点清理（fixed-point pruning）。
   - 使用 modern DNS 格式 `{ "type": "udp", "tag": "local-dns", "server": "223.5.5.5" }` + `route.default_domain_resolver: "local-dns"`。
   - `GEOSITE` / `GEOIP` 引用的 `.srs` 规则集由 Rust 后端预下载缓存至 `data/singbox-rulesets/<tag>.srs`（直连 CDN 优先，失败回退本机代理），以 `type: local` 注入，避免 `sing-box` 启动时拉取外网规则集导致代理死锁超时，同时消除 `1.14` 弃用告警。

---

## 3. 多内核库与多实例运行时

### 内核库（`src/kernels.rs`）
- 统一存放于 `<install_root>/kernels/<kernel_id>/`。
- 启动时自动将既有 `settings.mihomo_bin` 注册为 `mihomo-default` 内核。
- 支持从 GitHub Releases（`MetaCubeX/mihomo` 与 `SagerNet/sing-box`）在线拉取安装（自动解包 `.tar.gz` / `.gz`），以及上传本地二进制并自动探测引擎类型与版本。
- 删除内核前校验是否有实例正在引用该 `kernel_id`，防止误删运行依赖。

### 多实例管理（`src/state.rs` + `src/mihomo.rs` + `src/profiles.rs`）
- 默认实例 `id = "default"` 与历史单实例数据完全向后兼容：目录仍为 `data/mihomo/`，配置变更时与 `store.settings` 双向同步。
- 附加实例位于 `data/instances/<instance_id>/`，拥有独立的：
  - 引擎类型（`mihomo` / `sing-box`）与内核版本
  - 绑定配置（`active_profile_id`）
  - 监听端口（`mixed` / 可选 `socks` / `http` / `redir` / `port_bindings`）
  - 控制器端口与独立密钥（`127.0.0.1:<controller_port>`）
  - 进程句柄与可中止的遥测采集协程组（`collector_handles`）
- **跨实例端口冲突预检（`check_port_conflicts`）**：同时检测 `settings.web_port`、所有其他实例已启用的端口、以及候选实例自身内部重复端口。
- **配置联动**：修改全局覆写、自定义策略组、手动节点、规则集或某个被多实例引用的订阅后，后端会自动重应用所有受影响的运行中实例。

---

## 4. 单内核多端口分流（`port_bindings`）

同一个实例可在主端口之外绑定多个附加端口，每个绑定支持：
- 协议：`mixed` / `http` / `socks`
- 目标：任意策略组名或单节点名（支持 `DIRECT`）
- 可选认证：`username` + `password`
- 两种路由模式：

| 模式 | 语义 | Mihomo 实现 | `sing-box` 实现 |
| :--- | :--- | :--- | :--- |
| `strict` | 该端口 100% 流量直达目标代理/节点（无规则干扰） | `listeners[].proxy = <target>` | `route.rules` 最前（`sniff`/`hijack-dns` 之后）插入 `inbound -> outbound` |
| `keep_direct` | 局域网与 CN 流量保留 `DIRECT`，其余走目标 | `listeners[].rule` 指向独立 **`sub-rules`**（主端口 `rules:` 零侵入） | `direct_rules` 之后、`other_rules` 之前插入 `inbound -> outbound` |

---

## 5. 遥测与日志持久化（SQLite WAL）

为避免长时间运行导致内存膨胀，系统**不在内存中缓存流量历史与日志队列**。

- **写入线程**：独立 OS 线程 `cvw-sqlite-writer` 通过 `mpsc::unbounded_channel` 串行写入 `data/telemetry.db`（`journal_mode=WAL`、`synchronous=NORMAL`）。
- **查询路径**：只读连接（`SQLITE_OPEN_READ_ONLY`）配合 `tokio::task::spawn_blocking`，读写互不阻塞。
- **多实例表结构**（所有表均按 `instance_id` 分区）：
  - `traffic_sec (instance_id, ts)` — 秒级，保留 15 分钟
  - `traffic_min (instance_id, ts)` — 分钟级（含 `samples` 计数），保留 24 小时
  - `traffic_daily (instance_id, date)` — 日级汇总，保留 30 天
  - `logs (id, instance_id, ts, level, payload)` — `info+` 保留 10,000 条/实例，`debug` 保留 1,000 条/实例
- **自动迁移**：启动时检测旧表是否缺少 `instance_id` 列，自动无损迁移并归属到 `'default'`。
- **内存快照**：每个实例仅在 `telemetry.live` Map 中保存当前速率、内存值、连接数、WebSocket 连接状态和 top-12 主机/节点/规则排行。

---

## 6. 内存分配与实测基线（`v0.3.2`）

`v0.3.2` 将 Rust 全局分配器由 glibc malloc 切换为 **`mimalloc`**（`#[global_allocator]`），显著降低了多线程 Tokio 运行时与大 YAML/JSON 编译后的 arena 内存碎片。

| 组件 | 指标 | 参考值（Linux x86_64） |
| :--- | :--- | :--- |
| `clash-verge-web`（glibc `v0.3.1`） | RSS / PSS / Pss_Anon | `63.9 MB` / `61.2 MB` / `49.0 MB` |
| `clash-verge-web`（`mimalloc` `v0.3.2`） | RSS / PSS / Pss_Anon | **`36.1 MB`** / **`33.5 MB`** / **`22.5 MB`**（匿名堆 **-54.1%**） |
| `mihomo` 实例（约 125 节点 + GeoSite CN） | PSS（Anon + File） | `~93.7 MB`（`55.7 MB` anon + `38.0 MB` file） |
| `sing-box v1.14.12` 实例（约 125 节点 + `.srs`） | PSS（Anon + File） | `~98.0 MB`（**`28.8 MB` anon** + `69.2 MB` file） |
| 三进程同时运行 systemd cgroup | `MemoryCurrent` | `~126 MB` |

> 说明：Clash API 的 `/memory` 接口对 Go 内核仅报告 Go heap in-use（不含二进制代码页映射），排查总内存请以 `/proc/<pid>/smaps_rollup` 的 `Pss` / `Pss_Anon` 与 cgroup `memory.stat` 为准。
