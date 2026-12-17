# 条件与查询接口

程序启动后，可访问本机的 `GET /api/catalog` 获取版本、可用线程数、角色池、遗物池、地图和中文名称。两个 POST 接口使用 `Content-Type: application/json` 和 `X-SpireLens: 1`。命令行读取相同请求体。

桌面模式的 `service` 为 null。多人服务模式下该对象列出 `threads`、`capacity`、`max_results` 和 `max_budget`。共享服务不读取游戏安装目录，建议每个请求显式填写版本。详见[服务配置](serve.md)。

## 版本选择

使用 `GET /api/catalog?version=0.113.1` 读取对应数据。返回值包括 `version`、`branch`、`build`、支持的 `versions`、服务所在电脑的 `detected` 信息及 `data`。未传参数时，优先使用已安装并匹配的版本，否则提供默认主线。显式请求未知版本返回 400。

用 `detailed_rewards` 判断能否查询扭蛋内容、具体药水和金币。首店能力取决于 `data.merchant`，其中 `types` 为角色卡牌类型，`solo` 和 `multi` 为单人及多人的无色卡池，`excluded` 是不会在前两栏出现的遗物。药水池按角色和稀有度列在 `data.roster[角色名].potions`。目录中的短名称在 `names`，请求使用 ID。

查询和分析都在 `party.version` 指定规则，允许 `"0.111.1"`、`"0.113.1"` 和 `"0.115.0"`。每个请求独立。历史 JSON 请求省略此字段时始终沿用 v0.111.1，建议新请求显式填写版本。命令行也可用 `spirelens inspect -` 或 `spirelens search -` 从标准输入读取 JSON。

## 先确定队伍

`POST /api/inspect` 读取 [单种示例](../examples/inspect.json)。种子码为 1–12 位英文字母或数字，忽略两端空白，自动大写并将 O 和 I 归一为 0 和 1。返回 `version`、`seed`、三幕 `acts`、共享宝箱 `chests` 和按席位排序的 `players`。

`party.players` 按大厅顺序填 1–4 个角色，允许重复。三个版本都支持 Ironclad、Silent、Defect、Regent、Necrobinder。两套 Beta 额外支持 Fool。`ascension` 为 0–10。`picks` 可省略，填写时必须与人数等长，例如 `["arcane_scroll",""]` 表示 P1 必须有且领取奥术卷轴，P2 不额外推进奖励流。开局领取是全局前提，不能被条件树中的排除操作反转。

仅 v0.113.1 提供可选的 `party.card_unlocks`。按席位填写 0–3，表示已依次解锁的角色卡牌组数，省略时全员为 3。每组的三张卡列在 `data.card_unlocks[角色名]` 中，影响该席普通战和首店的角色卡牌。其他遗物、事件、角色和地图仍按全解锁计算。双人愚者的请求可以这样写。

```json
{
  "seed": "V1131TEST2",
  "party": {
    "version": "0.113.1",
    "players": ["Fool", "Fool"],
    "ascension": 1,
    "card_unlocks": [3, 1]
  }
}
```

仅 v0.113.1 接受 `party.shop_after`，表示第一幕首家普通商店之前连续经历的普通战场数。取值 0–3，默认 1。0 用于检查开局状态，不能据此推断地图可直接进店。这个参数只影响首店快照。

## 解读每个席位的预测

- `offer` 为开局三个选项，`pick` 为指定领取的选项。`bags` 为初始个人遗物袋，`Shop` 已按商店第三栏的访问顺序排列。
- `fights` 依次给出前三场连续普通战的三张 `cards` 和布尔值 `potion`。v0.113.1 还有 `gold`、有掉落时的 `potion_id` 以及转经轮触发时的第二组 `extra_cards`。两组各自去重，组间可以重复。
- v0.113.1 的 `capsule` 预览开局扭蛋内的遗物。无扭蛋时为空数组。只有在 `picks` 中指定领取 `large_capsule` 或 `small_capsule` 才计入开启后的效果。
- v0.113.1 的 `merchant` 给出进店时机 `after`、删牌费 `removal` 和按栏位排列的 `cards`、`relics`、`potions`。每项为 `{"id":"TrueGrit","cost":25,"sale":true}` 这样的对象，价格已包含店内打折。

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

每行是一个进度对象，包含规则版本 `version`、起点 `start`、下一个未报告种子 `next`、累计扫描数 `scanned`、命中数 `found`、毫秒数 `milliseconds`、本批新增结果 `results` 和结束标记 `done`。结果对象的结构与单种查询相同。停止时断开请求，续搜将最后收到的 `next` 用作新起点。保持版本、队伍、解锁、领取和条件一致即可避免混入其他查询。多线程与单线程按相同的种子顺序返回结果。

桌面模式同时处理一个批量搜索，忙时返回 HTTP 409。多人服务模式统一调度 CPU，`workers` 需为 0 或省略，`budget` 和 `limit` 不能超过服务限制。达到服务并发上限时返回 HTTP 429。连接在 `done: true` 前关闭时，应从最后成功收到的断点恢复。

## 组合语义

组的 `children` 是非空数组。最多 100 个节点，根节点深度为 0，最大深度 10。

- `all` 要求全部成立，`any` 要求至少一项成立，`not` 反转唯一的子节点。
- `players` 以每个席位分别计算全部子节点，要求至少 `min` 人符合。只能含个人条件，不可嵌套另一层人数分组。组内个人条件的 `who` 设为 0 或省略。
- 个人条件的 `who` 省略或为 0 表示任一人，-1 表示全员，1–4 表示指定席位。全队条件省略 `who`。
- `act` 为 1–3。`from` 和 `to` 由 1 开始且包含两端。三个参数均默认 1。区间中的任意一项匹配即成立。目标 `value` 为目录中的 ID，区分大小写。

| kind | 查询对象 | 附加参数 |
| --- | --- | --- |
| opening | 涅奥候选 | 按单人或多人选择 ID |
| capsule | 开局扭蛋中的遗物 | 仅 v0.113.1，查内容不要求领取 |
| card | 普通战卡牌 | from、to 为第 1–3 场，包含额外卡牌组 |
| potion | 普通战药水 | 第 1–3 场，value 为 yes 或 no，v0.113.1 也可用药水 ID |
| gold | 单场金币数 | 仅 v0.113.1，第 1–3 场。value 为十进制字符串，如 "12"。进阶 0–2 为 10–20，进阶 3 起为 7–15 |
| shopcard | 首店卡牌 | 仅 v0.113.1，第 1–2 栏攻击、3–4 技能、5 能力、6 罕见无色、7 稀有无色 |
| shoprelic | 首店遗物 | 仅 v0.113.1，第 1–3 栏，第三栏为商店专属池 |
| shoppotion | 首店药水 | 仅 v0.113.1，第 1–3 栏 |
| shop | 商店第 3 个遗物位 | from、to 为访问序号 1–26 |
| relic | 初始个人遗物袋 | tier 为 Common、Uncommon、Rare，范围上限依次为 26、32、38 |
| map | 第一幕区域 | Overgrowth 或 Underdocks |
| boss | 首领 | act，第三幕双首领任一匹配即可 |
| ancient | 先古之民身份 | act |
| event | 事件队列 | act，主线上限依次为 30、27、24，两个 Beta 为 31、28、27，具体区域可能较短 |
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

## 两个可复现的组合

**首店折扣**　[merchant.json](../examples/merchant.json) 要求同一席位能在首店看到最高 25 金的打折坚毅、最高 260 金的铲子和最高 50 金的虚弱药水。三种首店条件都可以加 `max_price`，范围 1–999，包含上限。只有 `shopcard` 可以加 `on_sale: true`，且只可能命中第 1–5 栏。查询所有栏位时要显式填写 `to`。旧条件 `shop` 的范围是商店访问序号，与首店商品栏位无关。

**开局扭蛋**　[capsule.json](../examples/capsule.json) 使用单人愚者、进阶 3、种子 `C0100000006V`。指定领取巨大扭蛋后开出小邮箱和转经轮。第一场获得 12 金币，额外卡牌组含「哇 战锤」，第三场掉落瓶中精灵。拿掉 `picks` 仍可预览扭蛋，但战斗奖励按未领计算。
