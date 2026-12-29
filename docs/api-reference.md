# API 参考（v0.3.2）

所有接口挂载于同源 `/api` 下。除 `/api/health`、`/api/auth/status`、`/api/auth/login` 外，其余接口均需携带有效 Session Cookie（未认证返回 `401`）。

> **多实例参数约定**：标记「支持 `?instance=`」的接口均接收可选查询参数 `instance=<id>`，缺省为 `"default"`。反代到内核控制器前会自动剥离 `instance` 与前端传入的 `token` 参数。

## 1. 健康检查与认证

| 方法 | 路径 | 说明 |
| :--- | :--- | :--- |
| `GET` | `/api/health` | 存活检查，返回 `{ "ok": true, "app": "clash-verge-web" }` |
| `GET` | `/api/auth/status` | 当前登录态 `{ authenticated, username }` |
| `POST` | `/api/auth/login` | 登录 `{ username, password }`，成功下发 30 天 `HttpOnly` Cookie |
| `POST` | `/api/auth/logout` | 退出并注销当前 Session |
| `POST` | `/api/auth/password` | 修改用户名/密码 `{ current_password, new_username?, new_password }` |
| `GET` | `/api/auth/sessions` | 列出所有已持久化会话 |
| `DELETE` | `/api/auth/sessions/:id` | 吊销指定会话 |

## 2. 内核库（Kernel Library）

| 方法 | 路径 | 说明 |
| :--- | :--- | :--- |
| `GET` | `/api/kernels` | 列出已安装内核及占用实例 `used_by` |
| `GET` | `/api/kernels/releases?engine=mihomo\|sing-box` | 获取 GitHub Releases 可下载列表 |
| `POST` | `/api/kernels/download` | 下载并校验安装 `{ engine, name?, download_url }` |
| `POST` | `/api/kernels/upload` | `multipart/form-data` 上传二进制（字段：`file`, 可选 `engine`, `name`） |
| `DELETE` | `/api/kernels/:id` | 删除未被引用的内核 |

## 3. 多实例与多端口分流

| 方法 | 路径 | 说明 |
| :--- | :--- | :--- |
| `GET` | `/api/instances` | 列出所有实例配置、实时运行状态、`last_warnings`（已脱敏 `controller_secret`） |
| `POST` | `/api/instances` | 创建实例（含端口冲突检查；`auto_start=true` 时自动编译并启动） |
| `POST` | `/api/instances/check-ports` | 跨实例与 Web 端口冲突预检，返回 `{ ok, conflicts: string[] }` |
| `PUT` | `/api/instances/:id` | 更新实例与 `port_bindings`；运行中实例会自动校验并重应用 |
| `DELETE` | `/api/instances/:id` | 停止并删除实例及目录（禁止删除 `default`） |
| `POST` | `/api/instances/:id/start` | 编译并启动实例 |
| `POST` | `/api/instances/:id/stop` | 停止实例并中止其遥测采集协程 |
| `POST` | `/api/instances/:id/restart` | 停止并重新编译启动实例 |

`port_bindings` 元素结构：
```json
{
  "id": "sg-port-17891",
  "name": "专用端口备注",
  "enabled": true,
  "protocol": "mixed",
  "port": 17891,
  "target": "🇸🇬 新加坡自动",
  "mode": "keep_direct",
  "username": "",
  "password": ""
}
```
- `protocol`: `mixed` | `http` | `socks`
- `mode`: `keep_direct`（保留局域网/CN 直连） | `strict`（全部流量走目标）

## 4. 核心控制（兼容旧接口）

| 方法 | 路径 | 说明 |
| :--- | :--- | :--- |
| `GET` | `/api/core/status` | 支持 `?instance=`，返回 `CoreStatus` |
| `POST` | `/api/core/start` | 支持 `?instance=` |
| `POST` | `/api/core/stop` | 支持 `?instance=` |
| `POST` | `/api/core/restart` | 支持 `?instance=` |
| `GET` | `/api/core/check-update` | 检查默认 Mihomo 最新稳定版 |
| `POST` | `/api/core/update` | 在线更新默认 Mihomo `{ download_url }` |
| `POST` | `/api/core/rollback` | 回滚默认 Mihomo `.bak` |

## 5. 设置、订阅、增强与规则

| 分组 | 方法与路径 | 说明 |
| :--- | :--- | :--- |
| 设置 | `GET` / `PUT` `/api/settings` | 读写全局设置（同步至 `default` 实例；忽略外部覆盖 `web_port` 与 `controller_secret`） |
| 配置 | `GET` / `POST` `/api/profiles` | 列表与创建（`remote` / `local` / `collection`） |
| 配置 | `GET` / `PUT` / `DELETE` `/api/profiles/:id` | 详情、更新（联动受影响运行实例）、删除 |
| 配置 | `POST` `/api/profiles/:id/activate` | 设为主实例配置并重应用 |
| 配置 | `POST` `/api/profiles/:id/refresh` | 刷新远程订阅或重建聚合配置 |
| 配置 | `GET` `/api/profiles/:id/preview` | 预览合成后的 Mihomo YAML |
| 覆写 | `GET` / `PUT` `/api/profiles/:id/enhancements` | 订阅级 5 件套覆写（校验失败自动回滚） |
| 覆写 | `GET` / `PUT` `/api/enhancements/global` | 全局 5 件套覆写（校验失败自动回滚并重应用运行中实例） |
| 规则 | `GET` `/api/profiles/:id/rules-detail` | 返回带来源标注（`global_prepend` / `profile_prepend` / `base` / `profile_append` / `global_append` / `match`）的规则列表 |
| 规则 | `PUT` `/api/profiles/:id/match-group` | 快速修改兜底 `MATCH` 目标组 |
| 规则 | `POST` `/api/profiles/:id/apply-rule-template` | 应用规则模板（`minimal` / `daily_ai` / `inherit:<profile_id>`） |
| 规则 | `POST` `/api/profiles/:id/rules-test` | 规则命中模拟 `{ target, port?, process? }` |
| 规则集 | `GET` / `POST` `/api/rule-providers`、`PUT` / `DELETE` `/api/rule-providers/:id` | 全局 `rule-providers` 库 |
| 规则集 | `GET` / `POST` `/api/rule-providers/presets` | 内置 8 个 `mrs` 预设规则集 |
| 策略组 | `GET` / `POST` `/api/custom-groups`、`PUT` / `DELETE` `/api/custom-groups/:id` | 关键词/正则自定义策略组 |
| 策略组 | `GET` / `POST` `/api/custom-groups/presets`、`POST` `/api/custom-groups/preview` | 6 个地区预设与实时匹配预览 |
| 节点池 | `GET` / `POST` `/api/manual-nodes`、`PUT` / `DELETE` `/api/manual-nodes/:id` | 手动节点 CRUD（支持批量粘贴 YAML） |
| 备份 | `GET` `/api/backup/export`、`POST` `/api/backup/import` | 全量 zip 导出/导入 |
| 导入 | `POST` `/api/import/clash-verge-zip`、`POST` `/api/import/clash-verge-dir` | 从 Clash Verge Rev 迁移 |

## 6. 遥测、日志与同源控制器反代

| 方法 | 路径 | 说明 |
| :--- | :--- | :--- |
| `GET` | `/api/telemetry/traffic?window=1m\|5m\|15m\|1h\|6h\|24h&instance=` | 查询 SQLite 时序流量及峰值/均值 |
| `GET` | `/api/telemetry/summary?instance=` | 当前速率、今日汇总、30 天日统计、Top-12 排行、内存与连接数 |
| `GET` | `/api/logs/history?source=mihomo\|process&level=&q=&limit=&instance=` | 分页/筛选查询 SQLite 日志或进程启动日志 |
| `DELETE` | `/api/logs/clear?source=mihomo\|process&instance=` | 清空对应实例日志 |
| `GET` | `/api/logs/download?source=mihomo\|process&instance=` | 导出 `.log` 文件 |
| `ANY` | `/api/clash/*path?instance=` | 同源反代内核控制器 REST API（如 `/proxies`、`/version`、`/connections`、`/providers/rules`） |
| `WS` | `/api/clash-ws/*path?instance=` | 同源反代内核控制器 WebSocket（`traffic` / `connections` / `memory` / `logs`） |
