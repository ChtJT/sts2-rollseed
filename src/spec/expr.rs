use super::{Kind, Rule, Run, drill};
use crate::map::selector::Outcome;
use serde_json::{Value, json};
use std::{
    cell::OnceCell,
    collections::{BTreeMap, BTreeSet},
    ops::Deref,
};

/// All scenarios of one seed share their map, explicit modifiers and path
/// criterion. Evaluate it lazily only once, including when collecting proof.
pub(super) struct RouteMemo {
    proof: bool,
    pub value: OnceCell<Result<Outcome, ()>>,
}
impl RouteMemo {
    pub fn new(proof: bool) -> Self {
        Self {
            proof,
            value: OnceCell::new(),
        }
    }
}
pub(super) struct Evaluation<'a>(pub &'a Run<'a>, pub &'a RouteMemo);
impl<'a> Deref for Evaluation<'a> {
    type Target = Run<'a>;
    fn deref(&self) -> &Self::Target {
        self.0
    }
}
impl Evaluation<'_> {
    fn path(&self, rule: &crate::map::selector::Criterion) -> Result<&Outcome, ()> {
        self.1
            .value
            .get_or_init(|| rule.evaluate(self.code(), self.party, self.1.proof))
            .as_ref()
            .map_err(|_| ())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Truth {
    Yes,
    No,
    Unknown,
}
impl From<bool> for Truth {
    fn from(v: bool) -> Self {
        if v { Self::Yes } else { Self::No }
    }
}
impl Truth {
    fn negate(self) -> Self {
        match self {
            Self::Yes => Self::No,
            Self::No => Self::Yes,
            Self::Unknown => Self::Unknown,
        }
    }
    fn at_least(items: impl Iterator<Item = Self>, k: usize) -> Self {
        let (mut known, mut unknown) = (0, 0);
        for t in items {
            match t {
                Self::Yes => known += 1,
                Self::Unknown => unknown += 1,
                Self::No => {}
            }
            if known >= k {
                return Self::Yes;
            }
        }
        if known + unknown >= k {
            Self::Unknown
        } else {
            Self::No
        }
    }
    fn all(items: impl Iterator<Item = Self>) -> Self {
        Self::at_least(items.map(Self::negate), 1).negate()
    }
}

#[derive(Debug)]
pub(super) struct Expr {
    pub path: String,
    pub form: Form,
}
#[derive(Debug)]
pub(super) enum Form {
    Classic(Rule),
    Route(std::sync::Arc<crate::map::selector::Criterion>),
    All(Vec<Expr>),
    Any(Vec<Expr>),
    Not(Box<Expr>),
    Seats {
        mask: u8,
        k: usize,
        parts: Vec<Expr>,
    },
    Cover {
        distinct: bool,
        parts: Vec<Expr>,
    },
    Advanced(Box<drill::Check>),
}

pub(super) fn leaf(kind: Kind, value: &str) -> Rule {
    Rule {
        kind,
        value: value.to_string(),
        who: 0,
        act: 1,
        from: 1,
        to: 1,
        tier: "Common".into(),
        min: 1,
        max_price: None,
        on_sale: false,
        children: vec![],
    }
}
pub(super) fn group(kind: Kind, children: Vec<Rule>) -> Rule {
    Rule {
        children,
        ..leaf(kind, "")
    }
}

#[derive(Default)]
pub(super) struct Evidence {
    pub certain: BTreeSet<String>,
    pub gated: Vec<Value>,
    pub witnesses: Vec<Value>,
    pub seats: BTreeMap<String, BTreeSet<usize>>,
    pub classic: Vec<Value>,
    pub alternatives: bool,
}

impl Evidence {
    fn record(&mut self, path: &str, seat: Option<usize>, v: &Rule, excluded: bool) {
        self.classic.push(json!({
            "path":path,"seat":seat.map(|i| i+1),"excluded":excluded,
            "rule":{"kind":v.kind,"value":v.value,"act":v.act,"from":v.from,"to":v.to,
                "tier":v.tier,"on_sale":v.on_sale,"max_price":v.max_price,"who":seat.map_or(0,|i| i+1)}
        }));
    }
}

fn seats(r: &Run<'_>, mask: u8) -> impl Iterator<Item = usize> {
    (0..r.party.players.len()).filter(move |i| mask == 0 || mask & (1 << i) != 0)
}

// For up to four players an occupancy bitset covers every assignment and
// avoids factorial backtracking. Unknown rows can establish possibility only.
fn cover(parts: &[Expr], r: &Evaluation<'_>, distinct: bool) -> Truth {
    if !distinct {
        return Truth::all(
            parts
                .iter()
                .map(|e| Truth::at_least(seats(r, 0).map(|i| e.eval(r, Some(i))), 1)),
        );
    }
    let mut yes = 1u32;
    let mut possible = 1u32;
    let n = r.party.players.len();
    for e in parts {
        let (mut sure, mut maybe) = (0, 0);
        for i in 0..n {
            let t = e.eval(r, Some(i));
            if t == Truth::No {
                continue;
            }
            let bit = 1 << i;
            for assigned in 0..(1 << n) {
                if assigned & bit != 0 {
                    continue;
                }
                if possible & (1 << assigned) != 0 {
                    maybe |= 1 << (assigned | bit);
                }
                if t == Truth::Yes && yes & (1 << assigned) != 0 {
                    sure |= 1 << (assigned | bit);
                }
            }
        }
        if maybe == 0 {
            return Truth::No;
        }
        (yes, possible) = (sure, maybe);
    }
    if yes != 0 { Truth::Yes } else { Truth::Unknown }
}

// Reconstruct one assignment only when explaining a match. With a maximum
// of four seats an ordered walk is cheap and handles non-greedy matchings.
fn assign(parts: &[Expr], r: &Evaluation<'_>, used: u8, out: &mut Vec<usize>) -> bool {
    let Some((first, rest)) = parts.split_first() else {
        return true;
    };
    for i in seats(r, 0) {
        if used & (1 << i) != 0 || first.eval(r, Some(i)) != Truth::Yes {
            continue;
        }
        out.push(i);
        if assign(rest, r, used | (1 << i), out) {
            return true;
        }
        out.pop();
    }
    false
}

impl Expr {
    pub fn new(path: &str, form: Form) -> Self {
        Self {
            path: path.to_owned(),
            form,
        }
    }
    pub fn eval(&self, r: &Evaluation<'_>, seat: Option<usize>) -> Truth {
        match &self.form {
            Form::Classic(v) => v.eval(r, seat).into(),
            Form::Route(rule) => r
                .path(rule)
                .map_or(Truth::Unknown, |p| (!matches!(p, Outcome::No)).into()),
            Form::All(v) => Truth::all(v.iter().map(|e| e.eval(r, seat))),
            Form::Any(v) => Truth::at_least(v.iter().map(|e| e.eval(r, seat)), 1),
            Form::Not(e) => e.eval(r, seat).negate(),
            Form::Seats { mask, k, parts } => Truth::at_least(
                seats(r, *mask).map(|i| Truth::all(parts.iter().map(|e| e.eval(r, Some(i))))),
                *k,
            ),
            Form::Cover { parts, distinct } => cover(parts, r, *distinct),
            Form::Advanced(v) => v.eval(r, seat),
        }
    }

    /// (necessary predicate, equivalent). A less restrictive test is safe
    /// under conjunction. Negating that test would drop valid candidates.
    pub fn project(&self) -> (Option<Rule>, bool) {
        match &self.form {
            Form::Classic(rule) => (Some(rule.clone()), true),
            Form::Route(_) => (None, false),
            Form::Advanced(c) => (c.anchor(), false),
            Form::Not(expr) => {
                let (v, exact) = expr.project();
                if exact {
                    (v.map(|x| group(Kind::Not, vec![x])), true)
                } else {
                    (None, false)
                }
            }
            Form::All(parts)
            | Form::Any(parts)
            | Form::Seats { parts, .. }
            | Form::Cover { parts, .. } => {
                let any = matches!(self.form, Form::Any(_));
                let mut exact = true;
                let mut rules = Vec::new();
                for part in parts {
                    let (r, complete) = part.project();
                    exact &= complete;
                    match r {
                        Some(r) => rules.push(r),
                        None if any => return (None, false),
                        None => {}
                    }
                }
                if rules.is_empty() {
                    return (None, false);
                }
                if let Form::Seats { mask, k, .. } = self.form {
                    // Named seats retain their identity on personal leaves.
                    if mask.count_ones() == 1 {
                        fn bind(rule: &mut Rule, who: i8) {
                            if rule.personal() {
                                rule.who = who;
                            }
                            for node in &mut rule.children {
                                bind(node, who)
                            }
                        }
                        for r in &mut rules {
                            bind(r, mask.trailing_zeros() as i8 + 1);
                        }
                    } else if k == 1
                        && mask == 0
                        && rules.len() == 1
                        && rules[0].personal()
                        && rules[0].who == 0
                    {
                        return (rules.pop(), exact);
                    } else {
                        let mut r = group(Kind::Players, rules);
                        r.min = k;
                        return (Some(r), exact && mask == 0);
                    }
                }
                if matches!(self.form, Form::Cover { .. }) {
                    return (None, false);
                }
                if rules.len() == 1 {
                    return (rules.pop(), exact);
                }
                (
                    Some(group(if any { Kind::Any } else { Kind::All }, rules)),
                    exact,
                )
            }
        }
    }

    pub fn trace(&self, r: &Evaluation<'_>, seat: Option<usize>, ev: &mut Evidence) {
        if self.eval(r, seat) != Truth::Yes {
            return;
        }
        match &self.form {
            Form::Any(parts) | Form::All(parts) => {
                ev.alternatives |= matches!(self.form, Form::Any(_));
                for item in parts {
                    item.trace(r, seat, ev);
                }
            }
            Form::Seats { mask, parts, .. } => {
                for i in seats(r, *mask) {
                    if parts.iter().all(|p| p.eval(r, Some(i)) == Truth::Yes) {
                        ev.seats.entry(self.path.clone()).or_default().insert(i + 1);
                        for part in parts {
                            part.trace(r, Some(i), ev);
                        }
                    }
                }
            }
            Form::Cover {
                parts,
                distinct: true,
            } => {
                let mut assigned = Vec::with_capacity(parts.len());
                let found = assign(parts, r, 0, &mut assigned);
                debug_assert!(found);
                for (part, i) in parts.iter().zip(assigned) {
                    ev.seats.entry(part.path.clone()).or_default().insert(i + 1);
                    part.trace(r, Some(i), ev);
                }
            }
            Form::Cover {
                parts,
                distinct: false,
            } => {
                for part in parts {
                    for i in seats(r, 0) {
                        if part.eval(r, Some(i)) == Truth::Yes {
                            ev.seats.entry(part.path.clone()).or_default().insert(i + 1);
                            part.trace(r, Some(i), ev);
                        }
                    }
                }
            }
            _ => {
                let requires = match &self.form {
                    Form::Route(rule) => {
                        if let Ok(Outcome::Verified(req)) = r.path(rule) {
                            ev.witnesses.push(
                                json!({"path":self.path,"seat":null,"result":rule.proof(req)}),
                            );
                        }
                        vec!["依次沿指定相邻节点行走。问号房实际类型不保证具体事件。".to_string()]
                    }
                    Form::Advanced(c) => {
                        if let Some(result) = c.witness(r, seat) {
                            ev.witnesses.push(
                                json!({"path":self.path,"seat":seat.map(|i|i+1),"result":result}),
                            );
                        }
                        c.requires(r, seat)
                    }
                    Form::Classic(v) => {
                        ev.record(&self.path, seat, v, false);
                        if v.kind == Kind::EventStatic {
                            drill::event_requirements(r, &v.value)
                        } else {
                            vec![]
                        }
                    }
                    Form::Not(expr) => {
                        match &expr.form {
                            Form::Classic(v) => ev.record(&self.path, seat, v, true),
                            Form::Not(inner) => inner.trace(r, seat, ev),
                            _ => {}
                        }
                        vec![]
                    }
                    _ => vec![],
                };
                if requires.is_empty() {
                    ev.certain.insert(self.path.clone());
                } else {
                    ev.certain.remove(&self.path);
                    ev.gated.push(
                        json!({"path":self.path,"seat":seat.map(|i|i+1),"requires":requires}),
                    );
                }
            }
        }
    }
}
