#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'EOF'
用法: sudo scripts/tune_linux.sh --apply [--persist]

仅应用运行时内核参数；--persist 会写入 /etc/sysctl.d/99-gotimesync.conf。
不会自动修改 ulimit；服务启动前请按需执行 ulimit -n 65535。
EOF
}

if [[ $# -eq 0 ]]; then
  usage
  exit 0
fi

apply=0
persist=0
for arg in "$@"; do
  case "$arg" in
    --apply) apply=1 ;;
    --persist) persist=1 ;;
    -h|--help) usage; exit 0 ;;
    *) usage; exit 2 ;;
  esac
done

if [[ "$apply" -ne 1 ]]; then
  usage
  exit 2
fi

if [[ ${EUID} -ne 0 ]]; then
  echo "请使用 root 或 sudo 运行" >&2
  exit 1
fi

settings=(
  "net.core.somaxconn=4096"
  "net.core.rmem_max=16777216"
  "net.core.wmem_max=16777216"
  "net.core.rmem_default=4194304"
  "net.core.wmem_default=4194304"
  "net.core.netdev_max_backlog=5000"
)

for item in "${settings[@]}"; do
  key=${item%%=*}
  value=${item#*=}
  current=$(sysctl -n "$key" 2>/dev/null || echo unknown)
  printf '%-32s %s -> %s\n' "$key" "$current" "$value"
  sysctl -w "$key=$value" >/dev/null
done

if [[ "$persist" -eq 1 ]]; then
  {
    echo "# goTimeSync / Rust time server network tuning"
    printf '%s\n' "${settings[@]}"
  } > /etc/sysctl.d/99-gotimesync.conf
  echo "已写入 /etc/sysctl.d/99-gotimesync.conf"
fi

echo "当前 ulimit -n: $(ulimit -n)"
echo "建议服务启动前设置: ulimit -n 65535"
