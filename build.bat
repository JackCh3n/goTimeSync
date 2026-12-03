@echo off
chcp 936 >nul 2>nul
cd /d "%~dp0"

:: 版本号 = 1.00 + 0.01 * git 提交次数（每提交一次递增 0.01）
set COUNT=0
for /f %%c in ('git rev-list --count HEAD 2^>nul') do set COUNT=%%c
set /a VER_CENTS=100+COUNT
set VER=%VER_CENTS:~0,-2%.%VER_CENTS:~-2%

echo 构建 goTimeSync v%VER%  (基于 %COUNT% 次提交)
where cargo >nul 2>nul
if errorlevel 1 (
    echo [错误] 未找到 cargo，请先安装 Rust 工具链。
    pause
    exit /b 1
)
set GOTIMESYNC_VERSION=%VER%
cargo build --release --manifest-path "rust\Cargo.toml"
if errorlevel 1 (
    echo [错误] Rust 服务端编译失败。
    pause
    exit /b 1
)
copy /y "rust\target\release\goTimeSync.exe" "goTimeSync.exe" >nul

where go >nul 2>nul
if errorlevel 1 (
    echo [错误] 未找到 go，请先安装 Go 1.22 或更高版本。
    pause
    exit /b 1
)
go build -ldflags "-s -w -X main.Version=%VER%" -o goTimeSync-client.exe .
if errorlevel 1 (
    echo [错误] Go 客户端编译失败。
    pause
    exit /b 1
)
echo 完成: goTimeSync.exe + goTimeSync-client.exe  (v%VER%)
