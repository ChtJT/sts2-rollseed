# 本机 GPU 预筛

塔镜默认使用 CPU。选择本机程序后，命令行把能够提前排除的条件交给该程序。CPU 按原顺序验证每个返回的候选，按完整规则生成结果。网页、公共服务和 MCP 均不能指定可执行文件。独立程序拥有启动者的本机权限，请只运行可信源码构建的程序。主程序按路径直接启动子进程，不拼接 shell 命令。[Rust 进程接口](https://doc.rust-lang.org/std/process/struct.Command.html)

## 第一次运行

目前已在 Linux 上核对 CPU 参考程序，并使用 CUDA 13.2 编译了 CUDA 示例，验证了无设备时的回退。Metal 示例尚未在 macOS 上编译，两种后端均待实卡验证。

先从项目根目录执行 `cargo build --release --locked`。选择下面一种后端。命令中的 `--verify-gpu` 会在 CPU 上逐位重算设备预筛，适合首次使用或修改代码后验证。确认结果后可去掉该选项。小查询或命中率很高的查询可能用 CPU 更快。

**Apple Metal**　使用安装了 Xcode 命令行工具且支持 64 位整数运算的 Mac。构建脚本把共享计算代码嵌入程序，启动时通过 Metal 编译。系统提供设备、命令队列和缓冲区，见 [Apple 计算示例](https://developer.apple.com/documentation/metal/performing-calculations-on-a-gpu)。

```sh
sh gpu/metal/build.sh
./target/release/spirelens search examples/rare.json --gpu-worker ./gpu/metal/spirelens-metal --verify-gpu
python3 scripts/check-worker.py ./target/release/spirelens ./gpu/metal/spirelens-metal
```

**NVIDIA CUDA**　使用与显卡、驱动和主机编译器兼容的 CUDA Toolkit。参阅 [CUDA 安装说明](https://docs.nvidia.com/cuda/cuda-installation-guide-linux/index.html)和 [nvcc 参数](https://docs.nvidia.com/cuda/cuda-compiler-driver-nvcc/index.html)。下面的 `sm_75` 是示例编译目标，可替换为设备对应架构。Windows 使用开发者命令提示符，编译输出路径加 `.exe`，并替换对应命令里的程序名。

```sh
nvcc -std=c++17 -O3 -arch=sm_75 gpu/cuda/main.cu -o gpu/cuda/spirelens-cuda
./target/release/spirelens search examples/rare.json --gpu-worker ./gpu/cuda/spirelens-cuda --verify-gpu
python3 scripts/check-worker.py ./target/release/spirelens ./gpu/cuda/spirelens-cuda
```

**无 GPU 的协议验证**　参考程序在 CPU 上运行与设备相同的筛选逻辑，可验证位图、进位、故障恢复及 Rust 侧复核。`--faults` 使用临时 POSIX 测试程序，仅对参考程序运行。

```sh
c++ -std=c++17 -O3 gpu/reference.cpp -o gpu/reference
python3 scripts/check-worker.py ./target/release/spirelens ./gpu/reference --faults
```

[四人示例](../examples/rare.json)默认从 12 个零开始，前 1,000 万颗无命中，断点应为 `00000007GEHN`。将 `start` 改为 `000142NHK000`、`budget` 改为 `1000000` 可核对已知命中 `000142NHL27R` 和下一颗 `000142NHL27S`。

## 能加速什么

- 首版对 v0.113.1 和 v0.115.0 的确定首抽、第一幕区域、首店遗物、前 3 家普通商店遗物第 3 栏提取必要条件。某些事件或遭遇能确定第一幕区域。已指定领取的开局选项也可能提供必要条件。
- 开局里的正面选项、卡牌奖励、战斗、价格、事件顺序和动态前提仍由原模型解释。只有满足完整树的种子才会返回。不会按原始位置剪掉事件候选。不得把任意备选或排除条件强制加入设备判定。
- 进程仅接收数字化的预筛参数和哈希前缀。不会把 HTTP 请求头、账号、原始筛选 JSON 或存档发给它。能读取本机文件的第三方可执行文件仍然需要使用者信任。

## 协议 1

单个搜索进程启动一个本地子进程，复用到搜索结束。输入输出均为小端二进制。标准输入每条请求恰好 256 字节，即 32 个无符号 64 位整数。完整响应发出并刷新后，才读取下一帧。标准输出禁止横幅、日志和额外字节。标准错误不进入协议。进程收到 EOF 应退出，宿主结束时也会回收进程。

| 字下标 | 含义 |
| --- | --- |
| 0 | 魔数 `0x31464c53`，前四字节 `SLF1` |
| 1 | 请求序号，范围为 u32。0 用于启动自检，正式序号从 1 递增 |
| 2 | XXH64 消费前 8 个 ASCII 字符后的中间值 |
| 3 | 后 4 位的起始下标，取值 0 至 1,336,335 |
| 4 | 待测颗数 N，1 至 1,048,576。下标加 N 不超过 34⁴ |
| 5、6 | 首抽数 D 和遗物抽取数 S。1 ≤ D + S ≤ 8 |
| 7 | `up_front` 流名的 XXH64 |
| 8–31 | 先 D 组首抽再 S 组遗物条件，每组 3 个字。剩余字填 0 |

所有组均须满足。整数操作按模 2⁶⁴ 回绕。

1. 扫描序号为 `i` 的种子使用后缀下标 `job[3] + i`。字母表为 `0123456789ABCDEFGHJKLMNPQRSTUVWXYZ`。按 34² 分拆两对字符，用 [worker.hpp](../gpu/worker.hpp) 的两张小表与前缀合成最终哈希 `h`。跨过前缀边界时宿主另发一帧。
2. 首抽三元组为 `(shift, lo, size)`。计算 `x = roll(mix(h + shift))`，保留无符号 `x - lo < size` 的位置。`shift` 已含席位和 SplitMix64 步长。边界用整数上取整生成，不能用浮点比例代替。
3. 遗物三元组为 `(draw, n | slots << 8 | rounded << 11, mask)`。按 `draw` 非降序排列。用 `h + job[7]` 初始化父随机流，其第 `draw` 个输出作为子洗牌的种子，编号从 0 开始。同一编号复用相同输出。`n` 为 2–64，`slots` 的低三位指明可命中的第 1、2、3 次抽取，`mask` 是允许通过的原始物品下标集合。v0.115.0 设置 `rounded=1`，先取随机字的高 53 位，再按 binary64 乘法舍入后取整。其他版本继续使用高位整数乘积。旧版参考程序会拒绝未知位，遇到这种情况请重新构建本目录中的程序。按 Fisher–Yates 尾部交换还原原始下标。排除物品也可触发保守放行，宿主会复核。完整整数运算见[共享过滤函数](../gpu/filter.h)。
4. 回应头为 4 个 u32，依次是 `0x314d4c53`（`SLM1`）、原请求序号、N、状态码。0 表示成功，随后是 `ceil(N/32)` 个 u32。第 `i / 32` 个字的第 `i % 32` 个低位为 1 表示保留。末字多余位必须为 0。错误返回非零状态码并退出。

## 出错处理

每次启动都用 4,099 颗已知样本核对首抽与遗物抽取。自检超时为 15 秒，之后每批 5 秒。普通模式遇到不支持的条件、启动失败、协议错误、超时或进程退出，会在标准错误提示后从当前批次起点改用 CPU 重算。错误响应不会推进断点。

严格模式在无法启用设备或任何候选位不一致时以非零状态退出。已确认的进度可用于续搜。普通模式可以排除设备多报的种子，**无法凭候选复核发现格式正确的漏报**。需要核对完整性时始终保留 `--verify-gpu`。脚本使用 CPU 参考程序验证 68 组查询，含 2 组「第一幕区域与连通路线」组合。外部程序只接收支持的预筛条件，连通性与问号落点仍由 CPU 核对。实际设备需要另行测试，不能用参考程序耗时推断显卡速度。
