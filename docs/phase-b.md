# 按领取方案和事件分支筛种

此功能针对游戏 v0.115.0。先确认程序的 `GET /api/catalog?version=0.115.0` 返回 `spec_schema: 2` 和非空 `effects`。网页可在时间轴或逻辑视图中编辑同一套条件。历史版本仍可用[基础查询](query.md)。

## 先核对一颗种子

运行 `spirelens search examples/phase-b.json`。示例指定单人铁甲战士、进阶 0，要求涅奥骨骰直接开出 `LOST_COFFER`，并附带 `SHAME`。第一套方案未指定领取，第二套领取骨骰，加分项是实际领取骨骰。

预期首个命中为 `R93J1P8CQA34`，`scenario` 为 2，`score` 为 5。展开「怎么走」检查实际选项和领取前提，再复制路线。预览一件遗物的内容不会自动把它记入后续战斗。

## 请求与结果

- `POST /api/search` 与命令行 `search` 接受 `spec` 和搜索参数 `start`、`budget`、`limit`、`workers`、`compact`、`fresh`。`spec` 包含 `schema: 2`、有序的 `party`、可选 `scenarios`、`root` 和可选 `rank`。请勿同时传入顶层 `party` 或 `filter`。
- `POST /api/inspect` 或 `spirelens inspect -` 接受 `{"seed":"…","spec":{…}}`。`matched` 表示该种子是否满足必选条件。若只想展开各项默认结果，用 `{"seed":"…","party":{…},"details":true}`。未指定的变牌目标按默认原牌预览。网页分享码还会核对所有可编辑字段，建议从网页导出完整的标准格式。
- `party` 必须有版本及按座次排列的角色。将每种领取方案放在 `scenarios` 数组里，每项形如 `{"picks":["","neows_bones"]}`。最多四套，不得重复。空字符串表示未指定。各席都能领取且整组必选条件成立时才采用这一套。多个可行方案中优先选总分最高的，同分选较早的。`scenario` 从 1 开始。
- 单张卡的 `who.mode` 可用 `any`、`all`、`seat`、`same`、`atLeast` 或 `cover`。`cover` 加 `distinct: true` 要求所有必选目标各占一个席位，整个任一组再占一个。团队排除项不占位。开局子项始终在同一席位复核。
- 服务模式的新版查询固定返回简略结果。`bonus.hits` 与 `bonus.unknown` 是按条件树顺序从 0 开始的加分项索引。详情中的 `explain` 含命中路径、实际席位、基础条件的分配 `classic`、分支结果 `witnesses`、前提 `gated` 和未定项 `unknown`。路径从根 `1` 开始，`1.2` 表示根的第二个子节点。
- 加分只影响已取回的候选顺序。按分数降序、种子升序排序，结束帧的 `ranking` 汇总本请求的排序。`next` 按已扫描区间前进，不能用最高分或最低分种子续扫。首帧可能含 `bottlenecks`，每条 `without` 表示忽略该条件后粗估的期望搜索量。稀有度与耗时都是估计值。
- `spec` 最多 64 KiB、100 个节点、100 项查找目标、10 层嵌套。服务端的预算、时间片、同时请求数与取消机制同样生效。`fresh: true` 跳过复用，带 `start` 的扫描始终从显式断点开始。

## 开局

`neow` 选定一件开局遗物即可指定其 `children`。`take: true` 要求领取方案中该席确实选择了它。骨骰区分直接开出的两件遗物、随附诅咒和结算后留下的诅咒。额外的扭蛋、选牌组、药水和变牌应作为骨骰的子项并指定 `parent`。物品 ID 和各字段的选择范围见 `effects.choices`。目标使用 `all`、`any`、`none` 三组。

| 子项 | 核对内容 |
| --- | --- |
| `neowBones` | `slots.direct`、`attachedCurse`、`finalCurses` |
| `capsule` | `slots.relics`，小型一件或巨大两件 |
| `cardGroup` | `slots.contains` 在同一组选牌中出现，`group` 可选 `any`、1 或可用的第 2 组 |
| `transform` | `pairs` 按顺序给出 `src` 与目标集合 `dst`。同种原牌可使用职业占位符 `STRIKE_*` 或 `DEFEND_*` |
| `cardGain`、`potionGain` | `slots.cards` 或 `slots.potions` 匹配直接加入的牌或获得的药水 |

骨骰的两件遗物按展示顺序结算。查看 `players[].effects.opening` 中的步骤和流消耗可辨别奖励、变牌及非战斗生成的差异。实际操作中的额外抽取会改变后续奖励。预览的随机产物不代表已完成选择或购买。

## 第二、三幕先古

`ancient` 使用 `act`、`slots.identity`、`slots.offer`、`slots.detail` 查询身份、三选一和附属内容。`position.from` 与 `to` 以 1–3 限定栏位。按默认可用池预览，`excluded` 可按实际牌组排除当前先古的特定候选。门槛只影响对应选项。更换牌组、遗物和已解锁内容后需重新核对。

瓦库的 `DISTINGUISHED_CAPE` 在第二栏。选择它时可用 `ancientEffect` 子项的 `slots.curses` 查询两个不同的诅咒。`g` 是选择时该席非战斗生成流已经消耗的总步数，范围 0–1024。省略时只计入已指定的开局消耗。沿途若又获得药水或触发其他非战斗生成，需要修正该值。

## 事件

`eventOrder` 的 `rel` 可用 `before` 或 `immediately` 比较 `a` 与 `b`。`basis` 默认 `effective`，也可设为 `raw`。`rel: "effectiveK"` 按 `a` 和从 1 开始的 `k` 查有效顺位。只在同一幕内比较。动态进房门槛和问号房实际类型仍可能改变触发次序。

`eventOutcome` 用 `event` 和 `branch` 指定第一幕的一条分支。`effects.branches` 给出可用组合、目标栏与数量。`fixed` 是固定结果，`E` 使用独立事件随机流。`stateful` 依赖未提供的路线状态，只能作为加分项或加分组合的一部分。未知项不计分，取反仍未知。

| 独立事件分支 | 如何复现 |
| --- | --- |
| `AromaOfChaos.LET_GO`、`WhisperingHollow.HUG` | 核对所选原牌，后者先消耗展示抽取 |
| `MorphicGrove.GROUP` | 两张原牌按选择顺序传入 `sources`，抽签由全队共享，执行时会失去全部金币 |
| `TrashHeap.DIVE_IN`、`TrashHeap.GRAB` | 分开核对分支与结果，预览不消耗后续战斗的随机数 |

变牌从原牌所属池抽取并排除原牌，`colorless` 表示无色卡解锁进度 0–5。原牌、解锁、事件选项和进房前提都要与实际游玩一致。事件候选、问号房实际类型和最终触发哪件事件需要分别判断。

遇到事件的时机还与地图有关。选择游戏 v0.115.0 时可以同时要求一条[连通路线](routes.md)，例如总层 8 需要一个开出事件的问号。命中队列和房型后仍要确认进房前提。

## 验证

`tests/phase_b.rs` 将独立判定与单线程、多线程实际搜索对比。`tests/phase-b.cjs` 在共享协议和 Rust 之间逐条往返。`tests/phase-b-ui.cjs` 在浏览器里覆盖领取、分数、断点、复制和手机布局。`scripts/check-cache.py` 验证修改分数、调整方案顺序、切换简略和详细响应时缓存不会串用。版本和样本边界见[验证记录](verification.md)。
