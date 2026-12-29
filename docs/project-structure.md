# 工程结构说明

## 1. 仓库目录树

```text
clash-verge-web/
├── Cargo.toml                  # Rust 依赖与 release profile (opt-level=3, lto=thin, strip=true)
├── Cargo.lock                  # 依赖锁文件（CI 使用 --locked）
├── LICENSE                     # GPL-3.0
├── README.md                   # 项目简介、致谢与协议
├── .github/workflows/
│   └── build.yml               # GitHub Actions: 构建前端+后端、打包 tar.gz+sha256、Tag 发 Release
├── deploy/
│   ├── clash-verge-web.service         # systemd --user 单元模板
│   ├── clash-verge-web-system.service  # system 级 systemd 单元模板
│   └── deploy.sh                       # 自动化部署脚本
├── docs/                       # 项目架构与开发文档（本目录）
├── src/                        # Rust 后端（axum + tokio + rquickjs + rusqlite + mimalloc）
│   ├── main.rs                 # 入口、mimalloc 全局分配器、启动引导与优雅停机
│   ├── config.rs               # 全部持久化数据结构与 DataPaths 路径助手
│   ├── state.rs                # AppState（Store / Auth / 实例进程表 / 采集协程句柄 / 遥测句柄）
│   ├── auth.rs                 # Argon2id 密码哈希、持久化 Session Cookie、鉴权中间件
│   ├── kernels.rs              # 内核库：版本探测、引擎识别、GitHub Release 拉取、上传与校验
│   ├── mihomo.rs               # 多实例子进程生命周期（start/stop/restart/reload/status）
│   ├── profiles.rs             # 订阅/聚合/增强、多端口 listeners 注入、端口冲突检查、自动更新调度
│   ├── rules_engine.rs         # 规则解析、智能 append 插入、rule-providers/custom_groups 预设与模拟器
│   ├── singbox_compiler.rs     # Clash YAML -> sing-box JSON 编译器与本地 .srs 规则集缓存
│   ├── js_engine.rs            # QuickJS 沙箱（执行 Script 覆写）
│   ├── backup.rs               # 全量备份导出/导入、Clash Verge Rev zip/目录导入
│   ├── proxy_api.rs            # 同源内核控制器 REST & WebSocket 反代（支持 ?instance=<id>）
│   ├── telemetry.rs            # SQLite WAL 写入线程、多实例表迁移、查询与 WS 采集协程
│   └── routes.rs               # 全部 HTTP 路由注册、Handler 与 rust-embed SPA 托管
└── web/                        # React 18 + TypeScript + Vite 6 + Tailwind v4 前端
    ├── package.json
    ├── pnpm-lock.yaml
    ├── pnpm-workspace.yaml
    ├── vite.config.ts
    ├── tsconfig.json
    └── src/
        ├── main.tsx            # React 挂载入口
        ├── index.css           # Tailwind 样式入口
        ├── App.tsx             # 登录态、全局实例选择（localStorage）、页面路由
        ├── api.ts              # 统一 API 封装、withInst 多实例参数注入、clashWsUrl 与格式化助手
        ├── types.ts            # 前后端对齐的 TypeScript 类型定义
        ├── i18n.ts             # 中英文界面文案
        ├── components/
        │   ├── Layout.tsx      # 侧边栏导航、移动端抽屉、当前实例切换器、主题切换
        │   ├── LoginPage.tsx   # 登录页
        │   ├── Modal.tsx       # 通用模态框
        │   ├── CodeEditor.tsx  # YAML / JS 代码编辑器组件
        │   └── CustomGroupsTab.tsx  # 关键词/正则自定义策略组管理与实时匹配预览
        └── pages/
            ├── OverviewPage.tsx     # 首页总览、多时间窗流量图、今日/日汇总、Top 排行
            ├── ProxiesPage.tsx      # 策略组与节点选择、延迟测速、Provider 刷新
            ├── ProfilesPage.tsx     # 订阅/本地/聚合配置、手动节点池、自定义策略组标签页
            ├── InstancesPage.tsx    # 多实例管理、多端口绑定编辑器、内核库（在线下载/上传）
            ├── ConnectionsPage.tsx  # 活跃连接（WS）、筛选排序与断开操作
            ├── RulesPage.tsx        # 规则中心（来源标注、可视化编辑、拖拽、预设规则集、命中模拟）
            ├── LogsPage.tsx         # 实时/历史日志（SQLite + WS、正则高亮、暂停缓冲、导出）
            └── SettingsPage.tsx     # 端口/DNS/TUN、默认内核更新/回滚、账号会话、备份与导入
```

## 2. 关键后端模块职责说明

| 模块 | 修改高频场景 | 注意事项 |
| :--- | :--- | :--- |
| `src/config.rs` | 新增配置项或持久化字段 | 结构体均带 `#[serde(default)]` 以兼容旧 `store.json` 升级 |
| `src/kernels.rs` | 支持新内核或新架构 asset 匹配 | `GITHUB_TOKEN` 环境变量可选注入，缓解共享出口 IP 403 限流 |
| `src/singbox_compiler.rs` | 新增协议转换、`sing-box` 新版本适配 | 修改后务必用目标版本 `sing-box check -c` 实测校验 |
| `src/profiles.rs` | 改规则合成、聚合逻辑、多端口注入、调度器 | `default` 实例与 `store.settings` / `store.active_profile_id` 需保持同步 |
| `src/telemetry.rs` | 改保留周期、聚合粒度、新增指标表 | 所有表读写需带 `instance_id`，禁止将大量历史队列放回内存 |
| `src/routes.rs` | 新增 API 或调整错误码 | 所有敏感字段（如 `controller_secret`）不得通过 JSON 响应暴露 |

## 3. 运行时数据目录布局（服务器）

默认根目录为 `/opt/clash-verge-web/`（数据目录可通过环境变量 `CVW_DATA_DIR` 覆盖）：

```text
/opt/clash-verge-web/
├── bin/
│   ├── clash-verge-web          # 主程序（含前端静态资源）
│   └── mihomo                   # 历史默认引导内核路径
├── kernels/
│   ├── mihomo-default/
│   │   └── mihomo
│   └── sing-box-<id>/
│       └── sing-box
└── data/
    ├── store.json               # 主配置（settings / profiles / custom_groups / rule_providers / kernels / instances）
    ├── auth.json                # 用户名、Argon2id 哈希与持久化会话列表
    ├── initial_credentials.txt  # 首次启动生成的初始凭证（权限 600）
    ├── telemetry.db             # SQLite WAL（+ .db-wal / .db-shm）
    ├── profiles/                # <profile_id>.yaml 原始配置
    ├── enhancements/            # <profile_id>.{merge,rules,proxies,groups}.yaml 与 .script.js
    ├── singbox-rulesets/        # 本地缓存的 sing-box .srs 二进制规则集
    ├── mihomo/                  # default 实例工作目录（config.yaml / Geo assets / mihomo-process.log）
    └── instances/
        └── <instance_id>/       # 附加实例独立目录（config.yaml 或 config.json / 进程日志）
```
