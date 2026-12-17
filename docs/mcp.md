# 本机 MCP 接入

`spirelens mcp` 对本机客户端提供四个只读工具。它使用同一个 Rust 搜索引擎，不监听端口，不检测 Steam，不访问存档，也不调用 GPU 程序。客户端可能会把工具结果发送到它使用的模型，请按需选择要分享的参数。

## 启动

执行 `cargo build --locked --release`，找到 `target/release/spirelens`。在支持 stdio 的客户端中将可执行文件设为命令，仅传一个参数 `mcp`。下面使用常见的配置格式，请把命令改为实际绝对路径。Windows 使用 `spirelens.exe`，JSON 中的反斜杠要写成 `\\`。

```json
{
  "mcpServers": {
    "spirelens": {
      "command": "/path/to/spirelens",
      "args": ["mcp"]
    }
  }
}
```

启动后没有欢迎文字。可以先用客户端列出工具，或在项目根目录执行 `python3 scripts/check-mcp.py target/release/spirelens` 进行回归。运行塔镜本身无需 Python。

已安装 [MCP Python SDK](https://github.com/modelcontextprotocol/python-sdk) 2.x 的开发者可在测试命令末尾加 `--sdk`，用真实客户端分别验证自动协商和旧版握手。默认回归仅依赖 Python 标准库。

## 工具

| 名称 | 输入 | 用途 |
| --- | --- | --- |
| `sts2_catalog` | 可选 `party`、`kind`、`act`、`who`、`tier`、`query`、`limit`、`offset` | 查版本、角色、可选目标 ID 和前提。按中文名或 ID 片段过滤。默认每页 30 项，最多 100 项，下一页使用 `next_offset` |
| `sts2_inspect` | `party` 或 `spec`、`seed`，可选 `route` | 查一颗种子的完整预测，含各席奖励和三幕原始事件队列 |
| `sts2_search` | `party`、`filter`，可选 `start`、`limit`、`budget` | 按条件查种，返回紧凑结果。默认最多扫描 10 万颗，找到 5 颗即停 |
| `sts2_route_guide` | `party`、`seed`，可选原始 `filter` | 生成含条件的中文 `text` 和结构化 `steps`。提供原条件时 `matches` 表示是否满足整个条件树，省略时为 null |

查目录时省略队伍，默认采用 v0.115.0 单人铁甲战士。传入队伍时必须明确 `version` 和按顺序排列的 `players`。其他三个工具可以直接传队伍，也可以传内含队伍的 `spec`。`picks` 表示各席实际领取的开局选项，空串按未指定计算。完整用法见[条件与席位](query.md)。

`sts2_catalog` 可用 `effects` 指定要查的物品池，例如 `{"effects":"attachedCurse","query":"羞耻"}`。将[骨骰示例](../examples/phase-b.json)作为 `sts2_search` 的参数即可测试方案选择和计分。将其中的 `spec` 和 `seed` 交给 `sts2_inspect` 或 `sts2_route_guide` 可复算同一方案。不要同时传 `spec` 和顶层 `party` 或 `filter`。详见[结果查询](phase-b.md)。

当 `sts2_catalog` 返回 `route_maps: true` 时，用[连通路线示例](../examples/phase-c.json)调用 `sts2_search`，再将同一个 `spec` 和 `seed: "000000000002"` 传给 `sts2_route_guide`。核对 `steps` 中的 `kind: "path"`、各幕 `columns` 与逐格 `rooms`，或直接查看 `text`。`sts2_inspect` 的 `route` 参数可在不搜索时分析已走路线。详见[地图与回放](routes.md)。

### 示例

先调用 `sts2_catalog` 并传 `{"kind":"eventstatic","query":"无休"}`，得到 `UnrestSite`。然后把下面的参数传给 `sts2_search`。

```json
{
  "party": {"version":"0.115.0","players":["Ironclad","Silent","Silent"]},
  "start":"CX79FHSKHB1L",
  "limit":1,
  "budget":1,
  "filter":{"kind":"eventstatic","value":"UnrestSite","act":1,"from":4,"to":4}
}
```

取 `results[0].seed`，连同同一份 `party`、`filter` 调用 `sts2_route_guide`，无需传 `start`、`limit`、`budget`。这个例子里无休之处在有效第 4 位、原始第 6 位，要求全员当前生命不超过上限的 70%。前面的变形灵林谷要求全员至少 100 金。进房时不达标会跳过，实际问号房也可能是战斗或商店。其他示例见[首店价格](../examples/merchant.json)和[四人多条件](../examples/rare.json)。

首店步骤有足够数据时提供 `estimated_gold` 和 `shortfall`，分别表示按开局与普通战估计的金币和购买单件还差的金币。重叠的购买预算不能相加。按上面的三人阵容，在首战后预计有 114 金，259 金的铲子还差 145 金。详见[估算前提](spec-v2.md)。

## 预算与取消

- 仅允许原版 1–4 人。每个进程同时执行一次搜索，使用一条计算线程。连续扫描上限 1,000 万颗，每轮最多返回 10 颗。每个计算块结束时检查 5 秒 CPU 与 20 秒墙钟限制。先触及的限制会结束这一轮。
- 返回 `start`、`scanned`、`found`、`next`、`stop_reason` 与本轮 `results`。停止原因有 `limit`、`budget`、`cpu_slice`、`wall_slice`。继续时原样保留队伍和条件，将 `next` 填入下一轮的 `start`，自行扣除已扫描的数量和用时。省略起点会重新随机起扫。搜索本身不会排队或在进程退出后托管。
- 协议每行一条 UTF-8 JSON-RPC 消息，输入单行上限 64 KiB，包含换行。成功结果有 `structuredContent` 和同一份 JSON 文本。参数与规则错误会通过 `isError` 或 JSON-RPC 错误返回。
- 支持 [MCP stdio](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio)、[按请求声明版本和发现服务](https://modelcontextprotocol.io/specification/2026-07-28/server/discover)及[兼容旧版初始化握手](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle)。新协议在 `params._meta` 传 `io.modelcontextprotocol/protocolVersion`（`2026-07-28`）及 `io.modelcontextprotocol/clientCapabilities`。旧版使用 `initialize` 和 `notifications/initialized`。
- 如需进度，在请求 `_meta` 中提供 `progressToken`。向 `notifications/cancelled` 发送对应 `requestId` 即可[取消任务](https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/cancellation)。已取消的请求不会返回最终断点。关闭输入流也会停止尚未完成的搜索。
