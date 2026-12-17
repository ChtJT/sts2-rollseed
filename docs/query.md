# 条件与查询接口

程序启动后，可访问本机的 `GET /api/catalog` 获取版本、可用线程数、角色池、遗物池、地图和中文名称。两个 POST 接口使用 `Content-Type: application/json` 和 `X-SpireLens: 1`。命令行读取相同请求体。

## 先确定队伍

`POST /api/inspect` 读取 [单种示例](../examples/inspect.json)。种子码为 1–12 位英文字母或数字，忽略两端空白，自动大写并将 O 和 I 归一为 0 和 1。返回 `seed`、三幕 `acts`、共享宝箱 `chests` 和按席位排序的 `players`。

`party.players` 按大厅顺序填 1–4 个角色，允许重复。可用值为 Ironclad、Silent、Defect、Regent、Necrobinder。`ascension` 为 0–10。`picks` 可省略，填写时必须与人数等长，例如 `["arcane_scroll",""]` 表示 P1 必须有且领取奥术卷轴，P2 不额外推进奖励流。开局领取是全局前提，不能被条件树中的排除操作反转。

## 批量筛选

`POST /api/search` 读取 [三人示例](../examples/party.json)或[单人示例](../examples/solo.json)。搜索使用以下字段。

| 参数 | 含义 |
| --- | --- |
| party | 上述队伍 |
| filter | 一个条件或条件组 |
| start | 12 位搜索起点，包含本身。留空时随机选择 |
| limit | 收集 1–200 条，默认 10 |
| budget | 扫描 1–100,000,000 颗种子，默认 100,000 |
| workers | 0 为自动，也可选择目录返回的线程数范围 |

每行是一个进度对象，包含起点 `start`、下一个未报告种子 `next`、累计扫描数 `scanned`、命中数 `found`、毫秒数 `milliseconds`、本批新增结果 `results` 和结束标记 `done`。结果对象的结构与单种查询相同。停止时断开请求，续搜将最后收到的 `next` 用作新起点。保持队伍、领取和条件一致即可避免混入其他查询。多线程与单线程按相同的种子顺序返回结果。同一服务同时处理一个批量搜索。

## 组合语义

组的 `children` 是非空数组。最多 100 个节点，根节点深度为 0，最大深度 10。

- `all` 要求全部成立，`any` 要求至少一项成立，`not` 反转唯一的子节点。
- `players` 以每个席位分别计算全部子节点，要求至少 `min` 人符合。只能含个人条件，不可嵌套另一层人数分组。组内个人条件的 `who` 设为 0 或省略。
- 个人条件的 `who` 省略或为 0 表示任一人，-1 表示全员，1–4 表示指定席位。全队条件省略 `who`。
- `act` 为 1–3。`from` 和 `to` 由 1 开始且包含两端。三个参数均默认 1。区间中的任意一项匹配即成立。目标 `value` 为目录中的 ID，区分大小写。

| kind | 查询对象 | 附加参数 |
| --- | --- | --- |
| opening | 涅奥候选 | 按单人或多人选择 ID |
| card | 普通战卡牌 | from、to 为第 1–3 场 |
| potion | 普通战药水 | 同上，value 为 yes 或 no |
| shop | 商店第 3 个遗物位 | from、to 为访问序号 1–26 |
| relic | 初始个人遗物袋 | tier 为 Common、Uncommon、Rare，范围上限依次为 26、32、38 |
| map | 第一幕区域 | Overgrowth 或 Underdocks |
| boss | 首领 | act，第三幕双首领任一匹配即可 |
| ancient | 先古之民身份 | act |
| event | 事件队列 | act，位置上限依次为 30、27、24，具体区域可能较短 |
| elite | 精英队列 | act，各幕 1–15 |
| enemy | 普通战队列 | act，单人上限 15、14、13，多人分别少 1 |
| chest | 标准宝箱候选 | act，全队共享 |

例如要求至少两人各自都能看到华美发束且首战有药水。

```json
{
  "kind": "players",
  "min": 2,
  "children": [
    {"kind":"opening","value":"silken_tress"},
    {"kind":"potion","value":"yes","from":1,"to":1}
  ]
}
```

若要求前三场都不掉药水，对前三场「有掉落」使用 `not`。直接筛选前三场的 `no` 只要求至少一场没有药水。
