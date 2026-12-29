# Clash Verge Web

A unified, single-port Web edition inspired by **Clash Verge Rev**, built with **Rust (`axum` + `rquickjs` + `rust-embed`)** and **React + Vite + Tailwind**, managing a dedicated **Mihomo** core directly under `systemd`.

## Key Features

- **Single-port zero-config access**: Web UI, management API, and Mihomo REST/WebSocket reverse proxy all served from one port (default `:18088`). Mihomo's external controller binds only to `127.0.0.1:19097`.
- **Full Clash Verge Rev workflow**:
  - **Profiles**: Remote subscriptions, Local YAML configs, and **Collections** (merge multiple subscriptions + manual self-built nodes into shared proxy groups).
  - **Enhancements (5-piece kit)** at both global and per-profile scope: `Merge` (YAML deep-merge), `Script` (QuickJS sandbox running `function main(config, profileName)`), `Rules`, `Proxies`, and `Groups` (`prepend` / `append` / `delete`).
  - **Subscription cards**: Remaining traffic & expiry (`Subscription-Userinfo`), last/next update time, configurable auto-update interval (minutes), manual refresh, optional proxy (`self_proxy` / custom proxy), and atomic `mihomo -t` pre-validation so failed refreshes never break the running config.
  - **Manual node pool**: Manage self-built nodes (VLESS / Trojan / VMess / SS / Hysteria2 / etc.) and reference them directly from Collections.
  - **One-click Clash Verge Rev import**: Import a Clash Verge Rev backup `.zip` or local `profiles.yaml` + `profiles/` directory.
- **Persistent auth**: Username + password (Argon2id) with disk-persisted 30-day `HttpOnly` sessions across restarts.
- **Full monitoring & control**: Overview, Proxies (with latency testing & provider refresh), Connections (live WS), Rules & rule-providers, Logs (live WS), Settings (ports, DNS, TUN, core version/update/rollback, account/sessions, full backup/restore, theme & i18n).

## Coexistence Ports (Default)

| Service | Default |
| :--- | :--- |
| Web UI & API | `:18088` |
| Mixed Proxy | `:17890` |
| Socks5 Proxy | `:17898` (optional) |
| HTTP Proxy | `:17899` (optional) |
| Redir Proxy | `:17895` (optional) |
| Mihomo Controller | `127.0.0.1:19097` (internal only) |

## Build & Deploy

```bash
./deploy/deploy.sh xiesibo@192.168.3.224
```

## Acknowledgements / 致谢

This project is an independent, unofficial Web management console inspired by and built upon the work of the open-source community:

- **[Clash Verge Rev](https://github.com/clash-verge-rev/clash-verge-rev)** (GPL-3.0) — Reference for product design, profile management workflow, enhancement kit (`Merge` / `Script` / `Rules` / `Proxies` / `Groups`), and visual rules editor concepts.
- **[Mihomo](https://github.com/MetaCubeX/mihomo)** (GPL-3.0) — The underlying proxy core used to execute rules and forward traffic.
- **[meta-rules-dat](https://github.com/MetaCubeX/meta-rules-dat)** — Built-in rule-provider presets (`mrs` format) and GeoIP/GeoSite data files.
- Open-source libraries powering this project: [axum](https://github.com/tokio-rs/axum), [rquickjs](https://github.com/DelSkayn/rquickjs), [rusqlite](https://github.com/rusqlite/rusqlite), [React](https://react.dev/), [Vite](https://vite.dev/), [Tailwind CSS](https://tailwindcss.com/), and [lucide-react](https://lucide.dev/).

> **Disclaimer**: This project is not affiliated with, endorsed by, or maintained by the Clash Verge Rev or MetaCubeX teams.

## License / 开源协议

This project is licensed under the **[GNU General Public License v3.0 (GPL-3.0)](https://www.gnu.org/licenses/gpl-3.0.html)**, consistent with the upstream open-source projects it references and integrates:

- `clash-verge-rev/clash-verge-rev`: GPL-3.0
- `MetaCubeX/mihomo`: GPL-3.0

You may use, modify, and redistribute this project under the terms of the GPL-3.0 license. Any derivative works must also be distributed under GPL-3.0 with appropriate attribution and license notices.
