# 《杀戮尖塔 2》单人及多人条件筛种调研

2026-12-17 · GitHub 公开仓库静态调研。下文的版本号是各项目声明覆盖的版本。初次调研之后的独立实现与游戏实测见[验证记录](docs/verification.md)。范围暂取原版 1–4 人，允许重复角色。

## 最终选型

本项目采用独立的 Rust 引擎和原生网页界面。下面列出的项目用于了解公开机制、功能边界和对照测试。产品仓库从空历史开始，未引入其他筛种器的代码或运行时。实际支持范围见 [使用说明](README.md) 和 [验证记录](docs/verification.md)。

| 项目 | 已有能力 | 适用范围与限制 |
| --- | --- | --- |
| [AlejandroGA-GHUB / StS2-Multiplayer-Seed-Finder](https://github.com/AlejandroGA-GHUB/StS2-Multiplayer-Seed-Finder/blob/82f9166b6a25a4e5bfd5dc3cb109136e1d6b4169/README.md) | 1–4 人，独立 .NET 核心、CLI、本地网页、可选 GPU。开局、先古、首领、事件队列、前 3 战出牌、商店第 3 个遗物位、宝箱等 | 声明主线 0.111.1 和测试版 0.115.0。[MIT](https://github.com/AlejandroGA-GHUB/StS2-Multiplayer-Seed-Finder/blob/82f9166b6a25a4e5bfd5dc3cb109136e1d6b4169/LICENSE)。适合 macOS 上先试 Web 和 CPU。不能把第 3 栏扩展解释成全店库存 |
| [FalseOcean / rollthespire2](https://github.com/FalseOcean/rollthespire2/blob/d457f60dd31adbb1f415e1673fb29e4cfce2eec6/README.md) | 游戏内 1–4 人，个人与共享条件、读取大厅、条件预设、命中后分析。区分全解锁和兼容环境 | README 声明 Windows 下自动区分上述两版。MPL-2.0。适合参考中文交互和操作前提，作者在[多人说明](https://github.com/FalseOcean/rollthespire2/blob/d457f60dd31adbb1f415e1673fb29e4cfce2eec6/Texts/zh/Encyclopedia/multiplayer.md)中列出未覆盖的变牌情形 |
| [SlimoonLee / STS2SeedSearch](https://github.com/SlimoonLee/STS2SeedSearch/blob/d5d20cb0dc3c41f81030cfd08d3c4e8fa1571295/README.md) | 单人路线搜索、条件配置、战斗奖励追踪、断点续搜 | 0.111.0，单人全解锁，[MIT](https://github.com/SlimoonLee/STS2SeedSearch/blob/d5d20cb0dc3c41f81030cfd08d3c4e8fa1571295/LICENSE)。遇到未建模的商店或事件选择会限制后续精确预测 |
| [BenChao1998 / Sts2SeedRoller](https://github.com/BenChao1998/Sts2SeedRoller/blob/a2bbeb77b7f9a4eee01c840f2599321247db62dd/README.md) | 中文离线开局、商店、先古筛选和路线概率 | README 默认 0.103.2，标明 UNLICENSED。仅作功能参考，概率结果单列 |
| [SlimoonLee / SeedOracle](https://github.com/SlimoonLee/SeedOracle/blob/ca447975ee442141b2e08205f57d0b061b7309a9/README.md) | 对当前对局的地图节点作前瞻，区分确定项和路线相关项 | 可借鉴结果标注，功能重心是局内预测 |
| [YingkeSu / sts](https://github.com/YingkeSu/sts) | 条件下钻到遗物开出的牌、药水及其他遗物，禁用无效组合 | 可参考嵌套选择器，未据此确认多人预测能力 |

检索使用 sts2 seed、slay the spire 2 seed、杀戮尖塔2 种子、多人筛种等关键词。排除同名分支和以历史复盘为主的工具，例如 [Eason727-1 / sts2-seed](https://github.com/Eason727-1/sts2-seed/blob/f6146a4a91c2c2d1db6f718a68b40e0a24bfcb87/README.md) 主要浏览已有记录。代码许可和游戏素材的使用范围分开处理。

## 多人为什么必须整局计算

1. **固定大厅顺序。** [NeowGenerator](https://github.com/AlejandroGA-GHUB/StS2-Multiplayer-Seed-Finder/blob/82f9166b6a25a4e5bfd5dc3cb109136e1d6b4169/src/Sts2.SeedFinder.Core/Neow/NeowGenerator.cs#L25-L52) 在开局随机种子里加上从零开始的席位索引和 Neow 哈希。即使两人都玩铁甲战士，也要保留 P1、P2 两份结果。RT2 的 [OrderedPartyAuthority](https://github.com/FalseOcean/rollthespire2/blob/d457f60dd31adbb1f415e1673fb29e4cfce2eec6/Core/Authority/OrderedPartyAuthority.cs#L17-L35) 也逐席校验上下文。
2. **保留每人的解锁进度。** [RunGenerator](https://github.com/AlejandroGA-GHUB/StS2-Multiplayer-Seed-Finder/blob/82f9166b6a25a4e5bfd5dc3cb109136e1d6b4169/src/Sts2.SeedFinder.Core/Acts/RunGenerator.cs#L488-L575) 先处理共享遗物袋，再按席位处理个人袋。候选池大小会改变共享随机流消耗，影响后续全队结果。即使只筛 P1，也要传完整队伍。全解锁可作为显式选项。
3. **区分席位和操作顺序。** [RT2 多人说明](https://github.com/FalseOcean/rollthespire2/blob/d457f60dd31adbb1f415e1673fb29e4cfce2eec6/Texts/zh/Encyclopedia/multiplayer.md) 说明部分变牌使用共用 Niche 随机流。大厅顺序固定时，交换领取顺序仍可能改变结果。首版建议只保证领取前的候选，涉及未模拟操作的条件应明确提示。
4. **分开记录版本与输入。** [GameRules](https://github.com/AlejandroGA-GHUB/StS2-Multiplayer-Seed-Finder/blob/82f9166b6a25a4e5bfd5dc3cb109136e1d6b4169/src/Sts2.SeedFinder.Core/GameRules.cs) 将版本数据和抽取规则绑定。分享时保存种子、游戏构建、进阶、按顺序排列的角色、解锁假设、修改器、指定操作与条件。识别不了版本时提示未验证。

## 条件查询设计

[现有条件类型](https://github.com/AlejandroGA-GHUB/StS2-Multiplayer-Seed-Finder/blob/82f9166b6a25a4e5bfd5dc3cb109136e1d6b4169/src/Sts2.SeedFinder.Core/SeedSearcher.cs#L327-L409) 和 [Web 解析逻辑](https://github.com/AlejandroGA-GHUB/StS2-Multiplayer-Seed-Finder/blob/82f9166b6a25a4e5bfd5dc3cb109136e1d6b4169/src/Sts2.SeedFinder.Web/Api.cs#L562-L618) 已支持逐条指定开局目标、席位和全队条件。下例按上游 CLI 参数组合，用于试验，未实际运行。

```sh
sts2seed --players 2 --characters ironclad,silent \
  --relic silken_tress:all --relic golden_pearl:p2 --act1 underdocks
```

含义是固定 P1 铁甲战士、P2 静默猎手，第一幕为 Underdocks，两人都能看到 Silken Tress，且 P2 同时能看到 Golden Pearl。两件都出现在候选中，不代表 P2 能同时领取两件。

### 建议新增的组合能力

| 想查什么 | 判断方式 |
| --- | --- |
| 全队条件和每个人的条件都成立 | 对同一 seed 和大厅执行 AND |
| P1 看到 A 或 B，同时排除 C | 对 P1 的同一候选列表应用 (A OR B) AND NOT C |
| 任意一人同时满足 A 和 B | 先对每人算 A AND B，再检查有没有人满足 |
| 有人满足 A，也有人满足 B | 两次独立检查，允许同一人，也允许不同人 |
| 至少两人满足 A | 统计匹配席位数，重复角色照常计数 |
| 前十层经过商店再打两个精英 | 需要一条连通且顺序正确的可行路径，输出节点序列 |

**反例**　P1 只有 A，P2 只有 B。此时“分别有人满足”应命中，“同一个人满足两项”应失败。若两条岔路分别有商店与精英且无法相接，同一路线条件也应失败。

### 搜索和验证

- **查询前**检查人数、席位、池中可用性和互斥条件。参考上游[开局冲突判断](https://github.com/AlejandroGA-GHUB/StS2-Multiplayer-Seed-Finder/blob/82f9166b6a25a4e5bfd5dc3cb109136e1d6b4169/src/Sts2.SeedFinder.Core/SeedSearcher.cs#L1770-L1805)。要求同一人在普通开局同时看到三个不同正面选项时，直接解释冲突。
- **执行时**优先跑低成本、淘汰率高的必要条件，再模拟整局和路线。OR 的某个分支失败不能淘汰整颗种子。未模拟的项目保留“未知”，取反后仍为未知，禁止当成确定命中。
- **输出时**展示每条条件的匹配对象、候选、席位、前提和路线。事件排在队列前几名与第几个问号必出是两个问题，见 [RT2 共享条件](https://github.com/FalseOcean/rollthespire2/blob/d457f60dd31adbb1f415e1673fb29e4cfce2eec6/Texts/zh/Encyclopedia/multiplayer_shared.md)。宝箱出现遗物与投票后归属也要分开。
- **复核时**先用小范围穷举和优化搜索比较完整命中集合，再用[上游验证工具](https://github.com/AlejandroGA-GHUB/StS2-Multiplayer-Seed-Finder/blob/82f9166b6a25a4e5bfd5dc3cb109136e1d6b4169/docs/VERIFICATION.md)核对真实游戏与历史。统计可核验项、跳过项和差异，不能用跳过样本计算准确率。

### 可复现的验证起点

| 样本 | 用途 |
| --- | --- |
| [CX79FHSKHB1L](https://github.com/AlejandroGA-GHUB/StS2-Multiplayer-Seed-Finder/blob/82f9166b6a25a4e5bfd5dc3cb109136e1d6b4169/docs/UI_EXAMPLES.md) | 上游截图描述为铁甲、静默、静默，Overgrowth，三席均有 Silken Tress。缺完整构建及解锁信息，仅作线索 |
| [R93J1P8CQA34](https://github.com/FalseOcean/rollthespire2/blob/d457f60dd31adbb1f415e1673fb29e4cfce2eec6/Texts/zh/Encyclopedia/multiplayer_shared.md) | RT2 记录为 0.111.0、全解锁、双铁甲、进阶 10。按原文操作复查共享事件，不能跨版本直接断言 |
| 新录制的 1、2、3、4 人局 | 每种人数保存实际开局截图和完整配置，另测交换席位、重复角色、混合解锁。对照实际结果逐项比较，不预设交换后必然不同 |

**早期规划**先做原版指定构建下的 1–4 人开局、第一幕地图类型和首领组合查询，支持随机搜索与输入已知种子复查，返回逐条件解释。第二步再扩展领取后的早期出牌、商店和同一路线约束。多人变牌与自定义修改器按有验证样本的范围逐项开放。
