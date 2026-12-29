# 文档索引（Clash Verge Web）

本目录记录 **`clash-verge-web`**（当前版本 `v0.3.2`）的工程结构、系统架构、API 契约、构建发布规范以及后续迭代参考资料。所有文档均已完成脱敏处理，仅使用占位符（如 `<LAN_IP>`、`<user>@<host>`、`<INSTANCE_ID>`、`<SUBSCRIPTION_NAME>`）。

## 文档导航

| 文档 | 内容说明 | 适用场景 |
| :--- | :--- | :--- |
| [architecture.md](./architecture.md) | 总体拓扑、单端口同源代理、配置编译管线、多内核与多实例运行时、多端口分流机制、SQLite WAL 遥测、`mimalloc` 内存基线 | 理解核心设计原则、评估改动影响面 |
| [project-structure.md](./project-structure.md) | 仓库目录树、Rust 后端模块职责矩阵、React 前端模块职责矩阵、运行时数据目录布局 | 快速定位代码与持久化文件 |
| [api-reference.md](./api-reference.md) | 全部 REST / WebSocket 接口清单、鉴权模型、`?instance=<id>` 多实例路由语义 | 前后端联调、自动化脚本、新增接口 |
| [development-and-release.md](./development-and-release.md) | 本地开发、锁文件规范、GitHub Actions 构建发布、原子部署与回滚、历史踩坑清单（含 `sing-box v1.14` 兼容要点） | 开发构建、发版部署、故障排查 |
| [roadmap.md](./roadmap.md) | 版本演进记录（`v0.1.0` → `v0.3.2`）与后续迭代建议（安全、功能、工程化） | 规划下一阶段需求 |

## 核心设计原则速览

1. **单端口零配置访问**：Web UI（`rust-embed` 内嵌）、管理 API 与内核控制器 REST/WS 反代统一暴露在 `:18088`，内核控制器仅监听 `127.0.0.1`。
2. **双引擎一等公民**：同一套订阅/聚合池/手动节点/自定义策略组/规则/多端口绑定，可编译为 **Mihomo YAML** 或 **`sing-box` JSON**（启用 `experimental.clash_api`），复用全部前端页面。
3. **无内存堆积的持久化遥测**：历史流量与日志全部直写 SQLite WAL（`telemetry.db`），按 `instance_id` 分区，内存中仅保留极小的实时快照（top-12 排行与当前速率）。
4. **原子校验与安全回滚**：订阅刷新、覆写保存、实例配置变更均先经过内核预校验（`mihomo -t` / `sing-box check -c`），失败绝不破坏运行中的配置。
5. **低资源常驻**：Rust 主进程使用 `mimalloc` 全局分配器（`v0.3.2` 稳态 PSS 约 `33.5 MB`，匿名堆约 `22.5 MB`）。
