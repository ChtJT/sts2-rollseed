//! Compile schema 2 once. Only proven necessary legacy predicates reach
//! the vector filter. The complete expression runs on each survivor.
use crate::{
    catalog::{Party, Version},
    engine::Run,
    query::{Kind, Rule},
};
use serde::Deserialize;
use serde_json::{Value, json};

mod compile;
mod drill;
mod expr;
mod forecast;
use expr::{Evaluation, Expr, Form, RouteMemo, Truth};

type Result<T> = std::result::Result<T, String>;
type Id = &'static str;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    schema: u8,
    party: Party,
    #[serde(default)]
    scenarios: Vec<Scenario>,
    root: Value,
    rank: Option<Rank>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scenario {
    picks: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rank {
    by: String,
    tiebreak: String,
}

#[derive(Debug)]
struct Bonus {
    expr: Expr,
    weight: u16,
}

#[derive(Debug)]
pub struct Program {
    raw: Value,
    parties: Vec<Party>,
    must: Option<Expr>,
    bonus: Vec<Bonus>,
    exact: bool,
    route: Option<std::sync::Arc<crate::map::selector::Criterion>>,
}

#[derive(Debug)]
pub struct Match {
    pub index: usize,
    pub score: u16,
    pub explain: Value,
}

/// A true predicate in all supported versions. Used for bonus-only queries
/// and for disjunctions without a common legacy necessary condition.
fn any_map() -> Rule {
    expr::group(
        Kind::Any,
        ["Overgrowth", "Underdocks"]
            .into_iter()
            .map(|m| expr::leaf(Kind::Map, m))
            .collect(),
    )
}

impl Program {
    pub fn compile(raw: Value) -> Result<(Party, Rule, Self)> {
        if serde_json::to_vec(&raw).map_err(|e| e.to_string())?.len() > 65536 {
            return Err("spec 不能超过 64 KiB。".into());
        }
        let spec: Spec =
            serde_json::from_value(raw.clone()).map_err(|e| format!("spec 格式无效。{e}"))?;
        if spec.schema != 2
            || spec
                .rank
                .as_ref()
                .is_some_and(|r| r.by != "bonus" || r.tiebreak != "seed")
        {
            return Err("仅支持 schema 2 与加分降序、种子升序。".into());
        }
        if raw["party"].get("version").is_none()
            || !spec.party.picks.is_empty()
            || spec.scenarios.len() > 4
        {
            return Err("请在 party 指定版本，在 scenarios 填写最多四套领取方案。".into());
        }
        let mut parties = Vec::new();
        for scene in spec.scenarios {
            if scene.picks.len() != spec.party.players.len()
                || parties.iter().any(|p: &Party| p.picks == scene.picks)
            {
                return Err("每套方案应按席位填写领取项，方案不可重复。".into());
            }
            parties.push(Party {
                picks: scene.picks,
                ..spec.party.clone()
            });
        }
        if parties.is_empty() {
            parties.push(spec.party);
        }
        for team in &parties {
            team.check()?;
        }
        let mut compiler = compile::Compiler::new(&parties);
        let must = compiler.root(spec.root)?;
        let bonus = compiler.bonus;
        let route = compiler.route;
        let mut party = parties[0].clone();
        let (filter, exact) = if parties.len() > 1 {
            // A later scenario can match even when the first pick isn't
            // offered or the first party could never receive a rare card.
            party.picks.clear();
            (any_map(), false)
        } else {
            let (projection, exact) = must.as_ref().map_or((None, true), Expr::project);
            (projection.unwrap_or_else(any_map), exact)
        };
        filter.validate(&party)?;
        Ok((
            party,
            filter,
            Self {
                raw,
                parties,
                must,
                bonus,
                exact,
                route,
            },
        ))
    }

    pub fn raw(&self) -> &Value {
        &self.raw
    }
    pub(crate) fn needs_evaluation(&self) -> bool {
        !self.exact
    }
    pub fn has_route(&self) -> bool {
        self.route.is_some()
    }
    pub fn route_error(&self) -> Option<&'static str> {
        self.route
            .as_ref()
            .is_some_and(|c| c.exhausted())
            .then_some(crate::map::selector::TOO_COMPLEX)
    }
    pub fn ranked(&self) -> bool {
        !self.bonus.is_empty()
    }
    pub fn party(&self, i: usize) -> &Party {
        &self.parties[i]
    }

    fn qualified(&self, r: &Evaluation<'_>) -> bool {
        r.can_pick()
            && self
                .must
                .as_ref()
                .is_none_or(|e| e.eval(r, None) == Truth::Yes)
    }

    /// Called only after the proven projection passed.
    pub(crate) fn matches(&self, run: &Run<'_>) -> bool {
        if self.exact {
            return true;
        }
        let memo = RouteMemo::new(false);
        if self.parties.len() == 1 {
            return self.qualified(&Evaluation(run, &memo));
        }
        self.parties
            .iter()
            .any(|p| self.qualified(&Evaluation(&Run::new(run.code(), p), &memo)))
    }

    // The scanner verified mandatory predicates for this seed already. With
    // one scenario and no bonuses there is no additional choice to compute.
    pub(crate) fn confirmed(&self, code: &str, compact: bool) -> Match {
        if compact && self.parties.len() == 1 && self.bonus.is_empty() {
            return Match {
                index: 0,
                score: 0,
                explain: json!({"hits":[],"unknown":[]}),
            };
        }
        self.best(code, !compact)
            .expect("projection checked before rendering")
    }

    /// Choose the highest-scoring qualifying scenario. Keep the earlier one
    /// on ties, so a compact result and its later inspection always agree.
    pub fn best(&self, code: &str, verbose: bool) -> Option<Match> {
        let mut best: Option<Match> = None;
        let memo = RouteMemo::new(verbose);
        for (index, party) in self.parties.iter().enumerate() {
            let state = Run::new(code, party);
            let run = Evaluation(&state, &memo);
            if !self.qualified(&run) {
                continue;
            }
            let mut score = 0;
            let mut hits = Vec::new();
            let mut unknown = Vec::new();
            let mut details = expr::Evidence::default();
            if verbose && let Some(expr) = &self.must {
                expr.trace(&run, None, &mut details);
            }
            for (i, item) in self.bonus.iter().enumerate() {
                match item.expr.eval(&run, None) {
                    Truth::Yes => {
                        score += item.weight;
                        hits.push(i);
                        if verbose {
                            item.expr.trace(&run, None, &mut details);
                        }
                    }
                    Truth::Unknown => unknown.push(i),
                    Truth::No => {}
                }
            }
            if best.as_ref().is_some_and(|b| b.score >= score) {
                continue;
            }
            let explain = if verbose {
                let paths = |ids: &Vec<usize>| {
                    ids.iter()
                        .map(|&i| &self.bonus[i].expr.path)
                        .collect::<Vec<_>>()
                };
                json!({"score":score,"bonusHits":paths(&hits),"unknown":paths(&unknown),
                    "classic":details.classic,"alternatives":details.alternatives,
                    "certain":details.certain,"gated":details.gated,"seats":details.seats,"witnesses":details.witnesses})
            } else {
                json!({"hits":hits,"unknown":unknown})
            };
            best = Some(Match {
                index,
                score,
                explain,
            });
        }
        best
    }
}

impl Match {
    pub(crate) fn route(&self) -> Option<crate::map::RouteRequest> {
        let proof = self.explain["witnesses"]
            .as_array()?
            .iter()
            .find(|e| e["result"]["kind"] == "path")?;
        serde_json::from_value(proof["result"]["request"].clone()).ok()
    }
    pub(crate) fn annotate(self, item: &mut Value, compact: bool) {
        item["scenario"] = json!(self.index + 1);
        item["score"] = json!(self.score);
        item[if compact { "bonus" } else { "explain" }] = self.explain;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::{Request, Scan};

    #[test]
    fn branch_budget_is_unknown_even_under_not_and_keeps_checkpoint() {
        let mut raw: Value =
            serde_json::from_str(include_str!("../../examples/phase-c.json")).unwrap();
        let leaf = raw["spec"]["root"]["children"][0].take();
        raw["spec"]["root"] = json!({"op":"not","children":[leaf]});
        raw["limit"] = json!(200);
        raw["compact"] = json!(true);
        let q: Request = serde_json::from_value(raw).unwrap();
        let mut scan = Scan::new(q, false).unwrap();
        let mut frame = scan.initial();
        while frame.found == 0 {
            frame = scan.advance(false).unwrap_or(frame);
        }
        assert!(!frame.done);
        let prog = scan.request().spec.as_ref().unwrap();
        let rule = prog.route.as_ref().unwrap();
        let party = prog.party(0);
        let run = Run::new(&frame.next, party);
        let memo = RouteMemo::new(false);
        memo.value
            .set(rule.find_with_limit(&frame.next, party, false, 1))
            .unwrap();
        assert_eq!(
            prog.must
                .as_ref()
                .unwrap()
                .eval(&Evaluation(&run, &memo), None),
            Truth::Unknown
        );
        let last = scan.advance(true).unwrap();
        assert!(last.done && last.error.is_some());
        assert_eq!(last.stop_reason, Some("route_limit"));
        assert_eq!(
            (last.next, last.scanned, last.found),
            (frame.next, frame.scanned, frame.found)
        );
        assert!(last.results.is_empty());
    }
}
