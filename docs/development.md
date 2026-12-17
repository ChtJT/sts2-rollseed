# 开发与打包

## 开发机

开发机只需 Rust、Cargo、Clippy、原生链接器和 Python 3.9+。在项目目录执行 `scripts/verify.sh`，Windows 使用 `scripts/verify.ps1`。验证脚本不要求安装游戏。若使用 rustup 且非交互 SSH 未加载 Cargo，可先运行 `export PATH="$HOME/.cargo/bin:$PATH"`。

开发机版本放在远端家目录的 sts2-seed 下。执行 `./scripts/remote-preview.sh SSH别名`，再打开脚本打印的地址。程序和计算均在远端，浏览器经本地回环端口访问，Ctrl+C 退出。第二个参数可以指定空闲端口。

源代码包括 src、web、data、tests、examples、docs、scripts、Cargo.toml 和 Cargo.lock。网页和数据使用 include_str! 嵌入，更新后需重新编译。不要同步 target、.tools、.local、个人存档或 .git。不要把 SSH 地址或用户信息写进发布文件。

## 原生构建

使用 `cargo build --release --locked` 构建当前平台版本，产物位于 target/release。运行 `python3 scripts/package.py macos-arm64` 打包当前 Apple 芯片版本。Intel Mac、Windows x64 和 Linux x64 的参数依次为 macos-x64、windows-x64 和 linux-x64。输出在 dist 下，附有 SHA256SUMS。

## 远端交叉编译

在 x86_64 Linux 开发机执行下列命令。交叉工具仅用于打包。运行普通测试不需要它们。

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin x86_64-pc-windows-gnullvm
scripts/verify.sh
scripts/cross-linux.sh
python3 scripts/package.py
(cd dist && sha256sum -c SHA256SUMS)
```

脚本默认读取 .tools 下解压的两套工具，也支持用 MINGW 和 ZIG 环境变量指定绝对路径。

| 工具 | 归档 SHA-256 |
| --- | --- |
| [LLVM-MinGW 20261215 UCRT Ubuntu x64](https://github.com/mstorsjo/llvm-mingw/releases/tag/20261215) | 7f4e94c4c3a22644d55d161c15c3c0cb4aae2373a83af87e460bb8c0af7058be |
| [Zig 0.14.1 Linux x64](https://ziglang.org/download/0.14.1/release-notes.html) | 24aeeec8af16c381934a6cd7d95c807a8cb2cf7df9fa40d359aa884195c4716c |

Windows 使用 UCRT 目标并静态链接 unwind。macOS 使用 Rust LLD 和 Zig 的 libSystem 链接声明，部署目标为 11.0。分发前仍应在原生平台测试，核对工具链和依赖声明，再按所选发布渠道签名。当前内部包没有 Windows 发行证书或 Apple 开发者签名、公证。
