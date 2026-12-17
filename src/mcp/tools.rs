use super::{
    catalogue::{self, Lookup},
    guide::Guide,
};
use crate::{
    catalog::{Party, RELEASES},
    query::Rule,
    search::{DetailedInspection, Request, Scan},
};
use serde::Deserialize;
use serde_json::{Value, json};

const MAX_RESULTS: usize = 10;
const MAX_BUDGET: usize = 10_000_000;
const CPU_MS: usize = 5_000;
const WALL_MS: usize = 20_000;

fn party_schema() -> Value {
    let versions = RELEASES.iter().map(|r| r.version).collect::<Vec<_>>();
    json!({
        "type":"object","required":["version","players"],"additionalProperties":false,
        "description":"传实际游戏版本和席位顺序。允许重复角色。未填的卡牌解锁按全解锁计算。",
        "properties":{
            "version":{"type":"string","enum":versions},
            "players":{"type":"array","minItems":1,"maxItems":4,"items":{"type":"string"}},
            "ascension":{"type":"integer","minimum":0,"maximum":10,"default":0},
            "card_unlocks":{"description":"按席位填写角色的卡牌解锁组数。","type":"array","maxItems":4,"items":{"type":"integer","minimum":0,"maximum":3}},
            "picks":{"description":"按席位填写实际领取的开局 ID。空串表示未指定。","type":"array","maxItems":4,"items":{"type":"string"}},
            "shop_after":{"description":"首店前连续普通战场次。","type":"integer","minimum":0,"maximum":3,"default":1}
        }
    })
}

fn rule_schema(kinds: &[Value]) -> Value {
    let mut all = kinds.to_vec();
    all.extend(["all", "any", "not", "players"].map(Value::from));
    json!({
        "type":"object","required":["kind"],"additionalProperties":false,
        "description":"条件树，最多 100 项、10 层。all 全部，any 任一，not 排除一个子项，players 至少 min 人各自满足所有未绑定的个人子项。叶子用目录的 value，位置从 1 起，默认只查第 1 个。第 1 幕首店库存用 shopcard、shoprelic、shoppotion，跨店遗物第三栏用 shop。eventstatic 为有效候选，event 为原始队列。",
        "properties":{
            "kind":{"type":"string","enum":all},
            "value":{"type":"string","description":"目录 ID，金币用数字字符串。"},
            "who":{"type":"integer","minimum":-1,"maximum":4,"default":0,"description":"0 任一，-1 全员，1–4 指定席位。全队条件省略。"},
            "act":{"type":"integer","minimum":1,"maximum":3,"default":1},
            "min":{"type":"integer","minimum":1,"maximum":4,"default":1},
            "tier":{"type":"string","enum":["Common","Uncommon","Rare"],"default":"Common","description":"仅遗物袋 relic 需要。"},
            "from":{"type":"integer","minimum":1,"default":1},
            "to":{"type":"integer","minimum":1,"default":1},
            "on_sale":{"type":"boolean","description":"仅首店卡牌。"},
            "max_price":{"type":"integer","minimum":1,"maximum":999},
            "children":{"type":"array","maxItems":99,"description":"每个子项递归使用本条件结构。","items":{"type":"object","required":["kind"]}}
        }
    })
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({"name":name,"description":description,
        "inputSchema":{"type":"object","additionalProperties":false,"properties":properties,"required":required},
        "annotations":{"readOnlyHint":true,"openWorldHint":false,"destructiveHint":false}})
}

pub(super) fn list() -> Value {
    let mut kinds = Vec::new();
    for release in RELEASES {
        for k in catalogue::kinds(release.version) {
            let value = json!(k);
            if !kinds.contains(&value) {
                kinds.push(value);
            }
        }
    }
    let seed = json!({"type":"string","description":"游戏种子，1–12 位英文字母或数字。"});
    let party = party_schema();
    let rule = rule_schema(&kinds);
    let spec = json!({"type":"object","required":["schema","party","root"],"additionalProperties":false,
        "description":"条件格式 2。与顶层 party、filter 互斥。开局领取放在 scenarios，每套按席位排列。下钻与路线限 0.115.0。root 可填 card 为 path 的全队条件，floor 用 basis 为 total 或 act、from 与 to 指定楼层，counts 用 elite 或 shop 等房型设置 min 与 max。unknown.resolve 可填 Event、Monster、Treasure 或 Shop。order 是沿途房型顺序。整棵树至多一张 path 卡。",
        "properties":{"schema":{"const":2},"party":party,"root":{"type":"object"},
            "scenarios":{"type":"array","maxItems":4,"items":{"type":"object","required":["picks"]}},
            "rank":{"type":"object"}}});
    let catalog = tool(
        "sts2_catalog",
        "查询本地规则版本、角色或指定条件可用的目标及中文名。省略 party 时按 0.115.0 单人铁甲战士计算。省略 kind 列出版本和支持的类型。",
        json!({"party":party,"kind":{"type":"string","enum":kinds},"effects":{"type":"string","maxLength":32,"description":"0.115.0 下钻池名，branches 列事件分支。省略 kind 查询可用池名。"},
            "act":{"type":"integer","minimum":1,"maximum":3},
            "who":{"type":"integer","minimum":-1,"maximum":4},
            "tier":{"type":"string","enum":["Common","Uncommon","Rare"]},
            "query":{"type":"string","maxLength":80,"description":"中文名或 ID 片段。"},
            "offset":{"type":"integer","minimum":0},
            "limit":{"type":"integer","minimum":1,"maximum":100,"default":30}
        }),
        &[],
    );
    let mut inspect = tool(
        "sts2_inspect",
        "分析单颗种子的开局、战斗、遗物、宝箱、三幕和可用的首店库存。0.115.0 传 route 可回放从先古出发的地图路线。events 是原始队列，核对触发条件请用 sts2_route_guide。",
        json!({"party":party,"spec":spec,"seed":seed,"details":{"type":"boolean"},
            "route":{"type":"object","additionalProperties":false,"description":"仅 v0.115.0。每幕从列 3 起，列号为 0–6。空对象只请求三张地图和首个可走节点。",
            "properties":{"path":{"type":"array","maxItems":3,"items":{"type":"string","pattern":"^3[0-6]{0,17}$"}},
            "golden":{"type":"boolean"},"juzu_from":{"type":["integer","null"],"minimum":1,"maximum":51}}}}),
        &["seed"],
    );
    let mut search = tool(
        "sts2_search",
        "按条件搜种，返回紧凑命中和下一颗 next。单次最多 5 秒 CPU、20 秒墙钟。延续同一查询时把 next 传给 start。省略 start 将随机起扫。命中后用相同的 spec 或 party、filter 和种子码生成路线。",
        json!({"party":party,"filter":rule,"spec":spec,
            "start":{"type":"string","description":"12 位起始种子或空串。"},
            "limit":{"type":"integer","minimum":1,"maximum":MAX_RESULTS,"default":5},
            "budget":{"type":"integer","minimum":1,"maximum":MAX_BUDGET,"default":100000}
        }),
        &[],
    );
    let mut route = tool(
        "sts2_route_guide",
        "根据实际命中生成中文攻略，列出席位、场次、货架、事件顺序及前置要求。传入原 filter 或 spec 获得约束。命中 path 条件时附各幕列号，事件候选队列无法确定具体房间。",
        json!({"party":party,"spec":spec,"seed":seed,"filter":rule}),
        &["seed"],
    );
    for item in [&mut inspect, &mut route] {
        item["inputSchema"]["oneOf"] =
            json!([{"required":["party"]},{"required":["spec"],"not":{"required":["filter"]}}]);
    }
    search["inputSchema"]["oneOf"] = json!([{"required":["party","filter"],"not":{"required":["spec"]}},
        {"required":["spec"],"not":{"anyOf":[{"required":["party"]},{"required":["filter"]}]}}]);
    json!({"tools":[catalog,inspect,search,route]})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    party: Option<Party>,
    filter: Option<Rule>,
    spec: Option<Value>,
    #[serde(default)]
    start: String,
    #[serde(default = "limit")]
    limit: usize,
    #[serde(default = "budget")]
    budget: usize,
}
fn limit() -> usize {
    5
}
fn budget() -> usize {
    100_000
}

pub(super) enum Job {
    Immediate(Value),
    Search(Box<Scan>),
}

pub(super) const NAMES: [&str; 4] = [
    "sts2_catalog",
    "sts2_inspect",
    "sts2_search",
    "sts2_route_guide",
];

pub(super) fn prepare(name: &str, args: Value) -> Result<Job, String> {
    if (name != "sts2_catalog" || args.get("party").is_some())
        && args
            .get("party")
            .or_else(|| args.get("spec")?.get("party"))
            .is_none_or(|p| p.get("version").is_none())
    {
        return Err("请在 party 中明确指定 version 和 players，避免误用其他版本的规则。".into());
    }
    // Deserialize only the documented shape. No worker path, file or URL
    // from tool input is ever passed to a system operation.
    fn parse<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, String> {
        serde_json::from_value(v).map_err(|e| {
            format!(
                "参数无效。{}",
                e.to_string().chars().take(240).collect::<String>()
            )
        })
    }
    let result = match name {
        "sts2_catalog" => parse::<Lookup>(args)?.run()?,
        "sts2_inspect" => parse::<DetailedInspection>(args)?.inspect()?,
        "sts2_route_guide" => parse::<Guide>(args)?.run()?,
        "sts2_search" => {
            let q = parse::<Search>(args)?;
            if !(1..=MAX_RESULTS).contains(&q.limit) || !(1..=MAX_BUDGET).contains(&q.budget) {
                return Err("每次 MCP 搜索可返回 1–10 颗，扫描上限为 1–10,000,000。".into());
            }
            let (party, filter, spec) = match (q.party, q.filter, q.spec) {
                (Some(p), Some(f), None) => (p, f, None),
                (None, None, Some(raw)) => {
                    let (p, f, s) = crate::spec::Program::compile(raw)?;
                    (p, f, Some(Box::new(s)))
                }
                _ => return Err("请传入 spec 或 party 与 filter。".into()),
            };
            let request = Request {
                party,
                filter,
                spec,
                start: q.start,
                limit: q.limit,
                budget: q.budget,
                compact: true,
                workers: 1,
                fresh: true,
            };
            let scan = Scan::new(request, false)?.with_time_limits(CPU_MS, WALL_MS);
            return Ok(Job::Search(Box::new(scan)));
        }
        _ => return Err("未知工具。".into()),
    };
    Ok(Job::Immediate(result))
}
