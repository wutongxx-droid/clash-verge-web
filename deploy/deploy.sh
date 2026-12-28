#!/usr/bin/env bash
set -euo pipefail

TARGET="${1:-xiesibo@192.168.3.224}"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REMOTE_BUILD="/tmp/clash-verge-web-build"
REMOTE_APP="/opt/clash-verge-web"

echo "=== 1. Build React frontend locally ==="
cd "${REPO_ROOT}/web"
pnpm build

echo "=== 2. Sync source + built web/dist to ${TARGET} ==="
ssh -o BatchMode=yes "${TARGET}" "mkdir -p ${REMOTE_BUILD}/web ${REMOTE_APP}/bin ${REMOTE_APP}/data ${REMOTE_APP}/deploy"
tar -C "${REPO_ROOT}" \
  --exclude='./target' \
  --exclude='./web/node_modules' \
  --exclude='./.git' \
  --exclude='./data' \
  -czf - Cargo.toml src web/dist deploy \
  | ssh -o BatchMode=yes "${TARGET}" "tar -C ${REMOTE_BUILD} -xzf -"

echo "=== 3. Compile Rust release binary on ${TARGET} ==="
ssh -o BatchMode=yes "${TARGET}" "cd ${REMOTE_BUILD} && env HTTP_PROXY=http://192.168.3.224:7890 HTTPS_PROXY=http://192.168.3.224:7890 ~/.cargo/bin/cargo build --release"

echo "=== 4. Install binary + systemd --user unit ==="
ssh -o BatchMode=yes "${TARGET}" "bash -s" <<'REMOTE'
set -euo pipefail
mkdir -p ~/.config/systemd/user
cp /tmp/clash-verge-web-build/target/release/clash-verge-web /opt/clash-verge-web/bin/clash-verge-web.new
mv /opt/clash-verge-web/bin/clash-verge-web.new /opt/clash-verge-web/bin/clash-verge-web
chmod 755 /opt/clash-verge-web/bin/clash-verge-web
cp /tmp/clash-verge-web-build/deploy/*.service /opt/clash-verge-web/deploy/
cp /tmp/clash-verge-web-build/deploy/clash-verge-web.service ~/.config/systemd/user/clash-verge-web.service
systemctl --user daemon-reload
systemctl --user enable --now clash-verge-web.service
systemctl --user restart clash-verge-web.service
sleep 2
systemctl --user status clash-verge-web.service --no-pager -l
REMOTE

echo "=== Done! ==="
