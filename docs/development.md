# 开发与打包

## 开发机

开发机只需 Rust、Cargo、Clippy、原生链接器和 Python 3.9+。在项目目录执行 `scripts/verify.sh`，Windows 使用 `scripts/verify.ps1`。验证脚本不要求安装游戏。若使用 rustup 且非交互 SSH 未加载 Cargo，可先运行 `export PATH="$HOME/.cargo/bin:$PATH"`。

在远端先完成 release 构建。执行 `./scripts/remote-preview.sh SSH别名`，再打开脚本打印的地址。程序和计算均在远端，浏览器经本地回环端口访问，Ctrl+C 退出。第二个参数指定端口，第三个选择 `desktop` 或 `serve`。第四个参数可指定项目目录，优先于环境变量 `SPIRELENS_REMOTE_DIR`，默认是远端用户家目录下的 `sts2-seed`。支持绝对路径或相对家目录的路径。示例用克隆仓库的默认目录名。

```sh
./scripts/remote-preview.sh devbox 52784 serve sts2-rollseed
```

若本机有 Python 3，脚本会尝试从 Steam 库读版本标记，在打印的预览地址片段中带上版本和构建号。复制完整地址即可按本机安装版本预览。文件路径、玩家信息和原始文件不会传给开发机。没有 Python 也能手动切换版本。

安装较新的 Node.js 后，验证脚本还会检查[条件分享示例](spec-v2.md)、历史记录、恢复和自动续搜逻辑。自动续搜用虚拟时间核对 10 分钟边界、限流退避、突然断线、断点回绕及取消。

在已有 Playwright 和 Chromium 的开发机上可运行以下两组浏览器回归。用 `PLAYWRIGHT_CORE` 指定 playwright-core 模块路径，`CHROMIUM` 指定浏览器路径。测试只连接临时回环服务，使用刚构建的 release 二进制。

```sh
node tests/service-ui.cjs
node tests/restore-ui.cjs
```

第一组包含时间轴、逻辑视图、分享码、扭蛋、骨骰、先古、事件顺序、路线复制、加分排序、375 像素宽度和同起点 v1 查询的逐项对照。可单独运行 `node tests/phase-b-ui.cjs target/release/spirelens` 核对分支结果。第二组覆盖半帧断开、刷新、关闭重开、多标签竞争、存储限额及版本不一致。压测和 CPU 对照见[开发机记录](cpu-v13.md)。

用 `node tests/phase-c-ui.cjs target/release/spirelens` 单独验证连通路线的模板、地图、复制、改线、手机显示和冷启动请求。用 `node tests/phase-c.cjs target/release/spirelens` 比较 Rust 与浏览器本地回放。服务进程会按 `src/assets.rs` 的依赖顺序把页面模块组合为两份静态资源，无需前端打包工具。新增文件时同时检查启动清单和 `scripts/smoke.py`。

浏览器测试使用 Node.js 22 或更新版本。附加实测向量的校验方法见[验证记录](verification.md)。

恢复记录存于[当前标签页](https://developer.mozilla.org/en-US/docs/Web/API/Window/sessionStorage)，最近 3 次搜索另存于同源的本地存储。单标签页记录限 1 MiB，最近搜索合计限 512 KiB。每次命中、页面隐藏、退出和停止时立即写入，其他进度每 2 秒写入一次。单条记录最多保留最近 200 个种子的精简预览。容量不足时依次只存种子码、只存断点和计数。浏览器拒绝写入时仍可搜索。

同一任务优先通过 [Web Locks](https://developer.mozilla.org/en-US/docs/Web/API/Web_Locks_API) 独占续搜。缺少该接口时使用本地心跳做尽力协调。共享存储也不可用时停用自动恢复。标签页之间传递的任务编号仅用于本机协调，不提交给搜索服务。可在打开时带上 `#norestore` 暂时禁用本页恢复，或把本地存储中的 `spirelens.flags` 设为 `{"restore":false}` 后刷新。

## 安装与历史核对

原生程序使用 `spirelens detect` 输出匹配结果和当前支持的版本列表。通过 `STS2_DIR` 可以显式指定包含 release_info.json 的游戏目录或 Mac 的应用包。通过 `STEAM_DIR` 可以指定 Steam 根目录。显式设置优先。自动检测只读 Steam 库列表、游戏清单和发行元数据。安装版本未知或标记冲突时，`detected.matched` 为 null。

如有其他验证工具，可用以下命令将指定目录中的 `lib/sts2.dll` 与本机安装的程序集比对。只有显式调用该脚本的检查选项才会读取 DLL 并在本机计算 SHA-256。脚本不会加载、复制或替换程序集。文件不同可能来自补丁、平台或构建差异，需独立核实，不能直接合并样本。

```sh
python3 scripts/preview-version.py --check-cli /path/to/verification-tool
```

有 Node.js 的开发者还可以直接核对单个历史文件，或运行无游戏的浏览器解析逻辑测试。

```sh
node tests/matches.cjs
node tests/history.cjs
node scripts/check-history.cjs ./target/release/spirelens /path/to/game.run
node scripts/check-history.cjs ./target/release/spirelens /path/to/game.run 3,1
```

最后一条命令仅适用于 v0.113.1 的双人示例。命令只通过子进程标准输入向本地塔镜传递查询参数，输出统计、差异和跳过项。发现差异或无可比字段时退出码为 1，无法解析或执行时为 2。历史记录不要加入仓库。无 Node.js 时可以使用同一套浏览器核对逻辑。

源代码包括 src、web、data、tests、examples、docs、gpu、deploy、scripts、Cargo.toml、Cargo.lock 和 README.md。网页和数据使用 include_str! 嵌入，更新后需重新编译。不要同步 target、.tools、.local、个人存档或 .git。不要把 SSH 地址或用户信息写进发布文件。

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

Windows 使用 UCRT 目标并静态链接 unwind。macOS 使用 Rust LLD 和 Zig 的 libSystem 链接声明，部署目标为 11.0。分发前仍应在原生平台测试，核对工具链和依赖声明，再按所选发布渠道签名。当前构建未做 Windows 发行签名或 Apple 签名、公证。

v0.2.0 的命令行和 HTTP 接口测试已在 Linux x64、Apple 芯片 Mac、Rosetta 下的 Mac x64 和 Wine 10 下的 Windows x64 程序上执行。每次检查安装标记、三套版本、1–4 人、36 个基本条件以及扭蛋和首店的组合查询。尚未在独立的 Intel Mac 或原生 Windows 桌面运行。浏览器测试使用 Chromium，覆盖版本切换、草稿、收藏、价格上限、续搜和窄屏视图。
