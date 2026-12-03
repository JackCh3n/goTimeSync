# gotimesync (Rust)

将 `bench/rust-time-server/main.rs` 重构为独立 Cargo 项目，包名 `gotimesync`，二进制名 `goTimeSync`。唯一第三方依赖是 `socket2`；HTTP、NTP、时间格式和参数解析均使用标准库。

## 构建与测试

```bat
cd rust
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

产物：`rust/target/release/goTimeSync.exe`。CI 可通过编译期环境变量覆盖版本号（未设置时回退 Cargo 包版本）：

```bat
set GOTIMESYNC_VERSION=1.23
cargo build --release
```

## 运行（Go 兼容示例）

```bat
goTimeSync server -server-addr :8080 -server-ntp-port 123 -server-tcp-buffer 65536 -server-udp-buffer 1048576
goTimeSync server -server-addr=127.0.0.1:18080 -server-ntp-port=18123 -server-ntp-serve=false
goTimeSync server -server-ntp=false -interval 60 -timeout 5
goTimeSync version
goTimeSync --help
curl http://127.0.0.1:8080/time
curl http://127.0.0.1:8080/health
```

参数同时支持单横线和双横线、空格和等号形式：

| 参数 | 默认值 | 含义 |
| --- | --- | --- |
| `-server-addr` | `:8080` | HTTP 监听地址 |
| `-server-ntp-port` | `123` | NTP UDP 端口，也可传 `127.0.0.1:123` / `[::1]:123` |
| `-server-tcp-buffer` | `0` | TCP 接收/发送缓冲字节数，0 为系统默认 |
| `-server-udp-buffer` | `0` | UDP 接收/发送缓冲字节数，0 为系统默认 |
| `-server-ntp` | `true` | 是否启动 Go 客户端后台自校准 |
| `-server-ntp-serve` | `true` | 是否监听 UDP NTP 服务 |
| `-ntp-server` | `pool.ntp.org:123` | 自校准 NTP 源 |
| `-interval` | `3600` | 客户端自校准间隔（秒） |
| `-timeout` | `5` | 客户端请求超时（秒） |
| `-min-offset` / `-max-offset` | `0` | 客户端偏移保护阈值（毫秒） |

## 主入口与 Go 客户端协作

`server`、`version`、`--help` 由 Rust 处理。`run`、`once`、`install`、`uninstall`、`status`、`doctor`、`service` 原样转发给**同目录**的 `goTimeSync-client`（Windows 为 `goTimeSync-client.exe`），透传退出码；不是从当前工作目录查找。

启用自校准时，Rust 启动客户端子进程：

```text
goTimeSync-client run -source ntp -ntp-server <源> -interval <秒> -timeout <秒> -min-offset <毫秒> -max-offset <毫秒>
```

客户端缺失或启动失败仅告警，不影响 Rust 服务。Rust 进程退出时强制终止并回收子进程。将 Rust 主程序替换到根目录时，需把 Go 客户端构建为上述名称并放在同目录。

## 与 Go/实验版本的行为对照

- HTTP `/time` 返回 `{"time":"...RFC3339Nano...","unix":秒,"unixMs":毫秒}\n`；`/health` 返回 `ok`。
- HTTP/1.1 默认 keep-alive，HTTP/1.0 需显式 `Connection: keep-alive`；支持同一连接流水线、GET 以外方法 405、未知路径 404。
- 单行限制 8 KiB、请求头总限制 32 KiB、请求体限制 1 MiB；请求体读入固定栈缓冲后丢弃，拒绝 chunked。读写超时各 10 秒。
- NTP 仅响应长度 48 且 mode=3 的请求；响应 mode=4、stratum=2、回显 Originate，单个 UDP 读循环复用 2048/48 字节缓冲。
- 时间与 NTP 缓冲区在连接/线程生命周期内复用，时间格式直接写入 `Vec<u8>`，热路径不为每个请求分配 body/header 字符串。
- socket 缓冲在监听/接收前设置；失败仅告警。NTP 绑定失败降级为仅 HTTP（与 Go 一致），HTTP 绑定失败为致命错误。
- 相比实验文件，默认端口改为 Go 的 8080/123，并加入 Go 客户端转发和可选自校准。

## 重构版实测

以下为 2026-12-03 使用同一个 Go 原始 HTTP/NTP 压测器得到的参考数据。

### Windows 同机、同客户端

| 场景 | Go 服务 | Rust 重构版 |
|---|---:|---:|
| HTTP 100 连接 × 1 流水线 | 120k QPS | 148k QPS |
| HTTP 25 连接 × 20 流水线 | 224k QPS | 345k QPS |
| HTTP 10 连接 × 200 流水线 | 242k QPS | 314k QPS |
| NTP 100 并发 | 77k QPS | 87k QPS |
| NTP 500 并发 | 60k QPS | 68k QPS |

### CentOS 7 虚拟机，2 核服务端 + 2 核客户端

| 场景 | Go 服务 | Rust 重构版 |
|---|---:|---:|
| HTTP 10 连接 × 200 流水线 | 13.9k QPS | 122.7k QPS |
| NTP 100 并发 | 30.1k QPS | 34.8k QPS |
| NTP 500 并发 | 30.2k QPS，520 次超时 | 34.3k QPS，0 次超时 |

### Windows 客户端 → CentOS 7 虚拟机 4 核服务端

| 场景 | Go 服务 | Rust 重构版 |
|---|---:|---:|
| HTTP 100 连接 × 1 流水线 | 14.6k QPS | 33.6k QPS |
| HTTP 25 连接 × 20 流水线 | 17.5k QPS | 130.7k QPS |
| HTTP 10 连接 × 200 流水线 | 17.8k QPS | 247.2k QPS |
| NTP 100 并发 | 15.0k QPS | 15.2k QPS |
| NTP 500 并发 | 14.3k QPS，0 次超时 | 27.3k QPS，0 次超时 |

Rust 重构版 HTTP 热路径保持连接级缓冲复用；NTP 保持单 UDP 读循环。测试期间 Linux 应用了 `scripts/tune_linux.sh` 的运行时参数，Go 与 Rust 使用相同配置。

## 已知边界

- 仅实现 Go 的 server 兼容子集；run/once/安装/服务/配置/hook 等客户端能力依赖 Go 客户端。
- 不实现 TLS、HTTP/2、chunked 请求体、NTP 鉴权/NTS 或 ntpd 守护进程功能。
- NTP 服务是只读时间源，不维护时钟状态、不校时、不实现参考时钟/闰秒表；NTP 纪元按 32 位回绕语义处理。
- 无优雅停机协议：正常函数退出会回收子进程，强制结束进程由操作系统清理；子进程采用强制终止而非 Go 的平滑信号处理。
- 每条 HTTP 连接一个线程，NTP 一个线程；适合内网低频时间服务，不承诺无限并发或与 Go 相同的 QPS。
- 集成测试使用临时回环端口，极少数并行运行时存在端口竞争；失败可重跑。
