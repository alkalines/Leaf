#!/usr/bin/env bash
# Prepares the WSL2 node environment for Leaf: toolchain, Docker, Postgres,
# Incus, the Wings fork and its dev config. Idempotent; safe to re-run.
#
#   wsl -d Ubuntu -- bash scripts/setup-wsl.sh
#
# Details and the reasons behind each step: docs/agents/environment.md
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
export PATH="/usr/local/go/bin:$HOME/.cargo/bin:$HOME/.bun/bin:$PATH"

GO_VERSION="1.27.4"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

log() { printf '\n=== %s\n' "$1"; }

log "apt packages"
sudo apt-get update -qq
sudo apt-get install -y -qq --no-install-recommends \
  just mold protobuf-compiler clang \
  docker.io docker-compose-v2 containerd \
  postgresql postgresql-contrib \
  incus incus-client qemu-system-x86 qemu-utils \
  qemu-system-modules-spice ovmf dnsmasq-base dnsmasq \
  sqlite3 make gcc g++ pkg-config libssl-dev libclang-dev \
  curl ca-certificates git unzip jq iptables uidmap slirp4netns fuse3 \
  xz-utils build-essential rsync

# Incus runs its own dnsmasq per network; the system unit only fights it.
sudo systemctl disable --now dnsmasq 2>/dev/null || true

log "go ${GO_VERSION}"
if ! /usr/local/go/bin/go version 2>/dev/null | grep -q "go${GO_VERSION}"; then
  curl -fsSL "https://go.dev/dl/go${GO_VERSION}.linux-amd64.tar.gz" -o /tmp/go.tar.gz
  sudo rm -rf /usr/local/go
  sudo tar -C /usr/local -xzf /tmp/go.tar.gz
  rm -f /tmp/go.tar.gz
fi
/usr/local/go/bin/go version

log "bun"
if ! command -v bun >/dev/null 2>&1 && [ ! -x "$HOME/.bun/bin/bun" ]; then
  curl -fsSL https://bun.sh/install | bash >/dev/null 2>&1
fi
"$HOME/.bun/bin/bun" --version

log "rust nightly with cranelift"
if ! command -v rustup >/dev/null 2>&1 && [ ! -x "$HOME/.cargo/bin/rustup" ]; then
  curl -fsSL https://sh.rustup.rs -o /tmp/rustup.sh
  RUSTUP_INIT_SKIP_PATH_CHECK=yes sh /tmp/rustup.sh -y --default-toolchain nightly >/dev/null
  rm -f /tmp/rustup.sh
fi
rustup toolchain install nightly --component rustc-codegen-cranelift,rust-src,rustfmt,clippy 2>&1 | tail -2
rustup run nightly rustc --version

log "services"
sudo systemctl enable --now docker.socket docker containerd postgresql 2>&1 | tail -2
sudo usermod -aG docker "$USER" 2>/dev/null || true

log "incus"
sudo systemctl enable --now incus.socket incus 2>&1 | tail -2
sleep 3
if ! sudo incus storage list --format csv 2>/dev/null | grep -q .; then
  sudo incus storage create leaf dir
fi
if ! sudo incus network list --format csv 2>/dev/null | cut -d, -f1 | grep -qx incusbr0; then
  sudo incus network create incusbr0 ipv4.address=10.210.0.1/24 ipv4.nat=true ipv6.address=none
fi
sudo incus profile device add default root disk path=/ pool=leaf 2>/dev/null || true
sudo incus profile device add default eth0 nic network=incusbr0 name=eth0 2>/dev/null || true
sudo incus storage list --format csv | cut -d, -f1,2
sudo incus network list --format csv | cut -d, -f1,2,4

log "wings build"
WINGS_SRC="$REPO_ROOT/node/wings"
WINGS_DST="$HOME/src/wings"
if [ -d "$WINGS_SRC" ]; then
  mkdir -p "$HOME/src"
  rsync -a --delete --exclude '.git' "$WINGS_SRC"/ "$WINGS_DST"/
  ( cd "$WINGS_DST" && go build -o build/wings ./wings.go )
  ls -lh "$WINGS_DST/build/wings"
else
  echo "skip: node/wings submodule is not checked out"
fi

log "wings config"
sudo mkdir -p /var/lib/pelican/volumes /var/lib/pelican/archives /var/lib/pelican/backups /etc/pelican /var/log/pelican
sudo chown -R "$USER":"$USER" /var/lib/pelican /var/log/pelican
if [ ! -f /etc/pelican/config.yml ]; then
  sudo tee /etc/pelican/config.yml >/dev/null << 'CONFIG'
app_name: leaf
uuid: 00000000-0000-0000-0000-000000000001
token_id: leaf-dev-node
token: leaf-dev-token

remote: http://127.0.0.1:8081
remote_query:
  timeout: 10
  boot_servers_per_page: 50

api:
  host: 127.0.0.1
  port: 8080
  ssl:
    enabled: false
    cert: ""
    key: ""

system:
  root_directory: /var/lib/pelican
  log_directory: /var/log/pelican
  data: /var/lib/pelican/volumes
  archive_directory: /var/lib/pelican/archives
  backup_directory: /var/lib/pelican/backups
  tmp_directory: /tmp/pelican
  username: root
  timezone: America/Sao_Paulo
  user:
    uid: 0
    gid: 0
  disk_check_interval: 0
  check_permissions_on_boot: false
  enable_log_rotate: false
  crash_detection:
    enabled: false
  sftp:
    bind_address: 127.0.0.1
    bind_port: 2022

docker:
  network:
    name: leaf-wings0
    network_mode: leaf-wings0
    interface: 172.18.0.1
    ispn: false
    driver: bridge
  registries: {}
  tmpfs_size: 100

allowed_mounts: []
allowed_origins: []
CONFIG
  sudo chown "$USER":"$USER" /etc/pelican/config.yml
  sudo chmod 600 /etc/pelican/config.yml
fi
ls -l /etc/pelican/config.yml

log "postgres role and database"
sudo -u postgres psql -tAc "SELECT 1 FROM pg_roles WHERE rolname='leaf'" | grep -q 1 \
  || sudo -u postgres psql -c "CREATE ROLE leaf LOGIN PASSWORD 'leaf'"
sudo -u postgres psql -tAc "SELECT 1 FROM pg_database WHERE datname='leaf'" | grep -q 1 \
  || sudo -u postgres createdb -O leaf leaf

log "done"
echo "next: just dev-up (the panel stack runs in Docker on the Windows side), then ./wings with the shim here"
