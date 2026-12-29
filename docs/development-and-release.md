# 开发、构建、发布与踩坑指南

## 1. 本地开发与构建前置

- **前端**：Node.js 22+、`pnpm` 12+
  ```bash
  cd web
  pnpm install --frozen-lockfile
  pnpm build        # 执行 tsc -b && vite build，产物输出到 web/dist/
  ```
- **后端**：Rust `stable`（构建依赖 `gcc` / `make` / `pkg-config`，因为 `rquickjs-sys`、`libsqlite3-sys`、`libmimalloc-sys` 含 C 编译单元）
  ```bash
  cargo build --release --locked
  ```
  > 后端通过 `rust-embed` 在编译期将 `web/dist/` 嵌入二进制，因此**修改前端后必须先执行 `pnpm build` 再编译 Rust**。

## 2. CI/CD 与正式发版流程

GitHub Actions 工作流定义在 [`.github/workflows/build.yml`](../.github/workflows/build.yml)：
- 推送 `main` 或 PR：构建前端 + `cargo build --release --locked` + 上传 14 天 artifact。
- 推送 `v*` 标签（如 `v0.4.0`）：额外自动创建/发布正式 **GitHub Release**，附带双架构产物：
  - `clash-verge-web-linux-amd64.tar.gz` + `.sha256`
  - `clash-verge-web-linux-arm64.tar.gz` + `.sha256`（原生 `ubuntu-24.04-arm` 构建）

### 标准发版步骤
1. 若修改了 `Cargo.toml` 依赖或版本号，**必须同步更新 `Cargo.lock`**（否则 CI `--locked` 会失败）。
2. 执行 `cd web && pnpm build` 验证 TypeScript 与 Vite 零报错。
3. 提交并打 Annotated Tag：
   ```bash
   git add -A
   git commit -m "<type>: <summary> (vX.Y.Z)"
   git tag -a vX.Y.Z -m "vX.Y.Z: <release summary>"
   git push origin main vX.Y.Z
   ```
4. 等待 GitHub Actions Release 发布完成后，下载 `clash-verge-web-linux-amd64.tar.gz` 和 `.sha256`，校验 SHA256 一致后再部署。

### 服务器原子部署与回滚
```bash
# 校验 SHA256
sha256sum -c clash-verge-web-linux-amd64.tar.gz.sha256

# 解包并原子替换二进制
tar -xzf clash-verge-web-linux-amd64.tar.gz -C /tmp/cvw-pkg
install -m 755 /tmp/cvw-pkg/clash-verge-web /opt/clash-verge-web/bin/clash-verge-web.new
mv -f /opt/clash-verge-web/bin/clash-verge-web.new /opt/clash-verge-web/bin/clash-verge-web
systemctl --user restart clash-verge-web.service

# 存活与代理校验
curl -fsS http://127.0.0.1:18088/api/health
curl -s -o /dev/null -w "%{http_code}\n" -x http://127.0.0.1:17890 https://www.google.com/generate_204
```

> 建议部署前临时保留一份 `.bak` 备份，实测健康并验证业务流量后再清理（如 `v0.3.2` 已验证稳定并清理旧备份）。

---

## 3. 历史踩坑与避坑清单（`v0.1.0` → `v0.3.2`）

| 领域 | 问题现象 | 根因与解决方案 |
| :--- | :--- | :--- |
| **Axum 路由嵌套** | `/api/auth/login` 被中间件拦截返回 `401` | `Router::nest("/api", api)` 会剥离 `/api` 前缀；`require_auth` 需同时放行 `/auth/*` 与 `/api/auth/*`。 |
| **Secret 持久化** | 重启后控制器鉴权失败 | 早期给 `controller_secret` 加了 `#[serde(skip_serializing)]` 导致未落盘。修复：正常序列化到 `store.json`，仅在对外 JSON 构造函数中移除。 |
| **聚合订阅创建超时** | 新建 Collection 卡死/超时 | 创建时同步重拉了所有远程源。修复：创建时直接用本地已缓存 YAML 立即合成。 |
| **`pnpm` CI 失败** | `pnpm install --frozen-lockfile` 报错 | `web/pnpm-workspace.yaml` 曾有占位符；已显式配置 `esbuild: true`。 |
| **GitHub API 403** | 共享代理出口 IP 触发未认证限流 | 查询 Releases/Actions 时支持携带 `Authorization: Bearer <token>`（`kernels.rs` 支持读取 `GITHUB_TOKEN` 环境变量）；本地二进制上传始终可用。 |
| **代理 Push HTTP/2 断连** | `curl 16 Error in the HTTP2 framing layer` | 部分节点对长连接 HTTP/2 不稳定，可切换更稳的端口或使用 `-c http.version=HTTP/1.1` 重试。 |
| **`sing-box v1.12–v1.14` DNS & cache** | `unknown field "store_selected"` / 旧 DNS 格式弃用报错 | 必须使用 `{ "type": "udp", "tag": "local-dns", "server": "223.5.5.5" }` + `route.default_domain_resolver: "local-dns"`；`experimental.cache_file` 仅保留 `{ "enabled": true }`。 |
| **`sing-box` 远程 `.srs` 启动死锁** | 启动 15s 后 `context deadline exceeded` 退出 | 默认 HTTP 客户端会走实例自身的 `urltest` 出站，形成鸡生蛋死锁；且 `1.14` 弃用隐式默认客户端。修复：`localize_singbox_rulesets` 由后端预缓存 `.srs` 到 `data/singbox-rulesets/` 并以 `type: local` 注入。 |
| **Mihomo `keep_direct` 规则污染** | 注入 `IN-NAME` 规则影响主端口或被前方规则抢先匹配 | 改用 Mihomo 原生 `listeners[].rule` + `sub-rules:` 完全隔离；`strict` 直接用 `listeners[].proxy`。 |
| **内存排查口径差异** | Clash API 显示 `sing-box` `18 MB`，但进程 RSS 约 `98 MB` | Clash API `/memory` 只统计 Go heap in-use，不含二进制文件映射页；准确对比应看 `/proc/<pid>/smaps_rollup` 中的 `Pss_Anon` 与 `Pss_File`。 |
| **Rust 匿名堆碎片** | glibc 多 arena 下 `clash-verge-web` 主进程 RSS 达 `63.9 MB` | `v0.3.2` 切换 `mimalloc` 全局分配器后降至 `36.1 MB` RSS / `22.5 MB` `Pss_Anon`（下降约 44%–54%）。 |
| **外网端口扫描** | 进程日志出现未知 IP 访问 `azenv.net:80` | 若代理端口（如 `:17890`）暴露到公网或有路由器端口映射，易被扫描器滥用；建议仅内网访问或启用认证。 |

## 4. 新版 `sing-box` 升级自检脚本模板

升级 `sing-box` 内核前，建议先在测试目录验证编译器输出：
```bash
<sing-box-bin> version
<sing-box-bin> check -c /opt/clash-verge-web/data/instances/<INSTANCE_ID>/config.json
```
若出现 `unknown field` 或 `deprecated` 提示，同步更新 [src/singbox_compiler.rs](../src/singbox_compiler.rs)。
