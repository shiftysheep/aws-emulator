// SPDX-License-Identifier: CC0-1.0

//! DECIDING one rule of an Automated Reasoning policy under the values a check's claims
//! assign.
//!
//! One file per concern of this service's store: a rule's text is READ in
//! [`super::policy_logic`], which also enumerates the worlds a rule admits for the scenarios a
//! build publishes, the prose a test carries is read as the values its claims assign in
//! [`super::policy_translation`], and what a run of a test REACHED is
//! [`super::policy_check`]. Here is the step between them: one rule, held against values that
//! assign SOME of the policy's concepts and leave the rest open.
//!
//! That is what makes this a different question from the enumeration beside it, which decides
//! a rule in a world where every concept of it holds a value. Two properties follow, and a
//! verdict about content is built on them:
//!
//! * A statement is decided THREE-VALUED: [`Truth::True`] and [`Truth::False`] are answered
//!   only where every value the claims leave open would decide it the same way, and
//!   [`Truth::Unknown`] everywhere else. So a rule is contradicted only when the claims really
//!   do contradict it.
//! * A statement this decision does not cover — an operator it does not define, an operator
//!   applied to operands it does not take, a comparison between values of different kinds —
//!   decides NOTHING rather than something guessed at. The rule carrying it is left
//!   undetermined.
//!
//! The quantities a rule compares are decided here and not in the enumeration: a rule over an
//! `int` or `real` concept states a condition over infinitely many worlds, which no
//! enumeration walks, while the claims a check decides it under fix that concept's value, so
//! the comparison is one this side can settle.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use super::policy_logic::{collect_atoms, Term};

/// A value one concept of a policy holds under a check's claims: what the content assigned to
/// it, and what a rule compares against.
///
/// The three kinds are the ones a policy's variables are typed over: the boolean and numeric
/// primitives ([`super::AUTOMATED_REASONING_POLICY_BUILT_IN_VARIABLE_TYPES`]) and the values of
/// a custom enum type, which `AutomatedReasoningPolicyDefinitionType` declares by NAME
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinitionType")`).
#[derive(Debug, Clone, PartialEq)]
pub enum ClaimValue {
    /// A `bool` concept: true or false.
    Boolean(bool),
    /// An `int` or `real` concept, held as the number it is.
    Number(f64),
    /// A value of a custom type, as that type declares it.
    Text(String),
}

impl ClaimValue {
    /// This value as a rule's own logic spells it: the boolean literals the language carries,
    /// a number without a trailing zero it was not written with, and a type value by the name
    /// its type declares.
    #[must_use]
    pub fn render(&self) -> String {
        match self {
            Self::Boolean(true) => "true".to_string(),
            Self::Boolean(false) => "false".to_string(),
            Self::Number(number) => {
                if number.fract() == 0.0 && number.abs() < 1e15 {
                    format!("{}", *number as i64)
                } else {
                    format!("{number}")
                }
            }
            Self::Text(text) => text.clone(),
        }
    }
}

/// What a statement is decided as under the values the claims assign: three-valued, because
/// the claims assign SOME of the policy's concepts and leave the rest open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Truth {
    /// The statement holds under every value the claims leave open.
    True,
    /// It fails under every value the claims leave open.
    False,
    /// The values the claims leave open decide it, so the claims do not.
    Unknown,
}

impl Truth {
    /// `True` or `False` for a decided statement.
    fn of(decided: bool) -> Self {
        if decided {
            Self::True
        } else {
            Self::False
        }
    }

    /// The negation of this truth: an open statement stays open.
    fn negated(self) -> Self {
        match self {
            Self::True => Self::False,
            Self::False => Self::True,
            Self::Unknown => Self::Unknown,
        }
    }
}

/// What a statement is decided against: the values the claims assign, and the concepts the
/// policy DECLARES.
///
/// The declared concepts are carried because a name a rule carries is one of two things: a
/// concept of the policy, which is open until the claims assign it, or a value of one of the
/// policy's types, which denotes itself whoever compares against it. Without the declaration
/// the two cannot be told apart, and a comparison between two open concepts would be decided as
/// one between two literals.
#[derive(Debug, Clone, Copy)]
pub struct DecisionContext<'a> {
    /// The value each concept the claims assign holds.
    pub values: &'a BTreeMap<String, ClaimValue>,
    /// The names the policy declares as its variables.
    pub concepts: &'a BTreeSet<String>,
}

/// Every NAME `term` carries, so what a rule speaks about can be held against what the claims
/// assign.
#[must_use]
pub fn named_concepts(term: &Term) -> BTreeSet<String> {
    let mut words: Vec<&str> = Vec::new();
    collect_atoms(term, &mut words);
    words.into_iter().map(ToString::to_string).collect()
}

/// What `term` is decided as under `context`, spending `steps`.
///
/// Deciding a statement visits each of its own statements once and each pair a comparison of it
/// states once, and SPENDS one step for each, so what the budget bounds is the whole of one
/// decision whatever the statement's shape. The budget is the caller's, and the caller spends
/// ONE of them over everything it decides — every rule of a policy and every test of a page it
/// answers — so the work one request buys is bounded by a number stated where that request
/// begins ([`super::policy_check::CHECK_STEPS_PER_REQUEST`]) rather than by the shape of what
/// it reads.
///
/// A decision that spends the budget answers [`Truth::Unknown`], exactly as a statement the
/// claims leave open does: nothing is decided on work that was not done.
#[must_use]
pub fn decide(term: &Term, context: &DecisionContext, steps: &mut u32) -> Truth {
    decide_within(term, context, steps)
}

/// Whether `term` FIRES under `context`: its condition is met by the values assigned, and what
/// it then requires holds.
///
/// A rule that holds because its condition was never met constrains nothing about these
/// values — a policy saying what follows for a suite says nothing about a standard room — so
/// it is not a rule the values were decided BY. This is what tells a rule that justifies a
/// verdict from one that merely is not broken by it, which is what
/// `AutomatedReasoningCheckValidFinding$supportingRules` reports: "the automated reasoning
/// policy rules that support why this result is considered valid"
/// (`smithy_query(query="shape",shape="AutomatedReasoningCheckValidFinding")`).
///
/// An implication fires where its premises hold and its consequent does; a conditional where
/// the branch its condition selects does; a conjunction where every conjunct does and a
/// disjunction where one does; and every other statement where it simply holds. Spends `steps`
/// like [`decide`], and for the same reason.
#[must_use]
pub fn fires(term: &Term, context: &DecisionContext, steps: &mut u32) -> bool {
    fires_within(term, context, steps)
}

/// [`fires`], spending `steps`.
fn fires_within(term: &Term, context: &DecisionContext, steps: &mut u32) -> bool {
    if *steps == 0 {
        return false;
    }
    *steps -= 1;
    let Term::Group(terms) = term else {
        return decide_within(term, context, steps) == Truth::True;
    };
    let Some(Term::Atom(operator)) = terms.first() else {
        return false;
    };
    let operands = &terms[1..];
    match operator.to_lowercase().as_str() {
        "=>" | "implies" if operands.len() >= 2 => {
            let Some((consequent, premises)) = operands.split_last() else {
                return false;
            };
            premises
                .iter()
                .all(|premise| decide_within(premise, context, steps) == Truth::True)
                && fires_within(consequent, context, steps)
        }
        "ite" | "if" if operands.len() == 3 || operands.len() == 2 => {
            match decide_within(&operands[0], context, steps) {
                Truth::True => fires_within(&operands[1], context, steps),
                Truth::False => operands
                    .get(2)
                    .is_some_and(|otherwise| fires_within(otherwise, context, steps)),
                Truth::Unknown => false,
            }
        }
        "and" if !operands.is_empty() => operands
            .iter()
            .all(|operand| fires_within(operand, context, steps)),
        "or" if !operands.is_empty() => operands
            .iter()
            .any(|operand| fires_within(operand, context, steps)),
        _ => decide_within(term, context, steps) == Truth::True,
    }
}

/// [`decide`], spending `steps`.
fn decide_within(term: &Term, context: &DecisionContext, steps: &mut u32) -> Truth {
    if *steps == 0 {
        return Truth::Unknown;
    }
    *steps -= 1;
    match term {
        Term::Atom(word) => match context.values.get(word.as_str()) {
            Some(ClaimValue::Boolean(held)) => Truth::of(*held),
            // A concept of another type is no statement on its own, and an unassigned one is
            // a concept the claims leave open.
            Some(_) => Truth::Unknown,
            None => match word.to_lowercase().as_str() {
                "true" => Truth::True,
                "false" => Truth::False,
                _ => Truth::Unknown,
            },
        },
        Term::Group(terms) => decide_group(terms, context, steps),
    }
}

/// What a group is decided as: its first term names the operator and the rest are its
/// operands.
///
/// Every operand is decided ONCE: a statement is never re-expanded into an equivalent form
/// that would visit one of its own operands twice, so deciding a statement costs one visit per
/// statement it is made of whatever its shape.
fn decide_group(terms: &[Term], context: &DecisionContext, steps: &mut u32) -> Truth {
    let Some(Term::Atom(operator)) = terms.first() else {
        return Truth::Unknown;
    };
    let operands = &terms[1..];
    match operator.to_lowercase().as_str() {
        "not" if operands.len() == 1 => decide_within(&operands[0], context, steps).negated(),
        "and" if !operands.is_empty() => all_of(operands, context, steps),
        "or" if !operands.is_empty() => any_of(operands, context, steps),
        "=>" | "implies" if operands.len() >= 2 => {
            let Some((consequent, premises)) = operands.split_last() else {
                return Truth::Unknown;
            };
            // `a => b` holds wherever a premise fails or the consequent holds, which is the
            // disjunction it is — read off ONE decision of each side.
            let premises = all_of(premises, context, steps).negated();
            let consequent = decide_within(consequent, context, steps);
            match (premises, consequent) {
                (Truth::True, _) | (_, Truth::True) => Truth::True,
                (Truth::False, Truth::False) => Truth::False,
                _ => Truth::Unknown,
            }
        }
        "iff" | "<=>" if operands.len() >= 2 => {
            let decided: Vec<Truth> = operands
                .iter()
                .map(|operand| decide_within(operand, context, steps))
                .collect();
            if decided.contains(&Truth::Unknown) {
                return Truth::Unknown;
            }
            Truth::of(
                decided.iter().all(|truth| *truth == Truth::True)
                    || decided.iter().all(|truth| *truth == Truth::False),
            )
        }
        "xor" if operands.len() >= 2 => {
            let decided: Vec<Truth> = operands
                .iter()
                .map(|operand| decide_within(operand, context, steps))
                .collect();
            if decided.contains(&Truth::Unknown) {
                return Truth::Unknown;
            }
            Truth::of(decided.iter().filter(|truth| **truth == Truth::True).count() % 2 == 1)
        }
        "ite" | "if" if operands.len() == 3 || operands.len() == 2 => {
            // A conditional holds where the branch its condition SELECTS holds. The condition
            // is decided once and the branch it selects is the only one decided with it; where
            // the condition itself is open, the statement holds only where both branches
            // agree, since either could be the one taken.
            let otherwise = operands.get(2);
            match decide_within(&operands[0], context, steps) {
                Truth::True => decide_within(&operands[1], context, steps),
                // Nothing is required of a conditional whose condition fails, so one with no
                // other branch holds.
                Truth::False => otherwise.map_or(Truth::True, |otherwise| {
                    decide_within(otherwise, context, steps)
                }),
                Truth::Unknown => {
                    let taken = decide_within(&operands[1], context, steps);
                    match otherwise {
                        Some(otherwise) => {
                            let other = decide_within(otherwise, context, steps);
                            if taken == other {
                                taken
                            } else {
                                Truth::Unknown
                            }
                        }
                        None if taken == Truth::True => Truth::True,
                        None => Truth::Unknown,
                    }
                }
            }
        }
        "=" if operands.len() >= 2 => compared(Comparison::Equal, operands, context, steps),
        "distinct" | "!=" | "<>" if operands.len() >= 2 => {
            compared(Comparison::Distinct, operands, context, steps)
        }
        "<" if operands.len() == 2 => compared(Comparison::Less, operands, context, steps),
        "<=" if operands.len() == 2 => {
            compared(Comparison::LessOrEqual, operands, context, steps)
        }
        ">" if operands.len() == 2 => compared(Comparison::Greater, operands, context, steps),
        ">=" if operands.len() == 2 => {
            compared(Comparison::GreaterOrEqual, operands, context, steps)
        }
        // An operator this decision does not define, or one applied to operands it does not
        // take, states nothing these claims decide.
        _ => Truth::Unknown,
    }
}

/// A conjunction's truth: false where one conjunct fails, true where every one holds, and
/// open while an open conjunct could still decide it.
fn all_of(operands: &[Term], context: &DecisionContext, steps: &mut u32) -> Truth {
    let mut decided = Truth::True;
    for operand in operands {
        match decide_within(operand, context, steps) {
            Truth::False => return Truth::False,
            Truth::Unknown => decided = Truth::Unknown,
            Truth::True => {}
        }
    }
    decided
}

/// A disjunction's truth: the dual of [`all_of`].
fn any_of(operands: &[Term], context: &DecisionContext, steps: &mut u32) -> Truth {
    let mut decided = Truth::False;
    for operand in operands {
        match decide_within(operand, context, steps) {
            Truth::True => return Truth::True,
            Truth::Unknown => decided = Truth::Unknown,
            Truth::False => {}
        }
    }
    decided
}

/// Which comparison a group states over its operands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Comparison {
    /// `=`
    Equal,
    /// `distinct`, `!=`
    Distinct,
    /// `<`
    Less,
    /// `<=`
    LessOrEqual,
    /// `>`
    Greater,
    /// `>=`
    GreaterOrEqual,
}

/// What a comparison of `operands` is decided as: open where one operand is a concept the
/// claims leave open, and otherwise what the values compare as.
///
/// Each operand read and each PAIR compared spends one step, so a comparison written over many
/// operands — a distinctness over them all states a pair for every two of them — costs the
/// caller's budget rather than the caller's patience, and one whose pairs outrun that budget is
/// left open like any other statement nothing decided.
fn compared(
    comparison: Comparison,
    operands: &[Term],
    context: &DecisionContext,
    steps: &mut u32,
) -> Truth {
    if !spend(steps, operands.len()) {
        return Truth::Unknown;
    }
    let Some(values) = operands
        .iter()
        .map(|operand| value_of(operand, context))
        .collect::<Option<Vec<ClaimValue>>>()
    else {
        return Truth::Unknown;
    };
    match comparison {
        // An equality holds where every operand denotes the one value, and a distinctness
        // where no two of them do — both over however many operands they are written with.
        Comparison::Equal => all_pairs(values.windows(2).map(|pair| {
            ordered(&pair[0], &pair[1]).map(|ordering| ordering == Ordering::Equal)
        })),
        Comparison::Distinct => {
            let mut decided = Truth::True;
            for (at, left) in values.iter().enumerate() {
                for right in &values[at + 1..] {
                    if !spend(steps, 1) {
                        return Truth::Unknown;
                    }
                    match ordered(left, right).map(|ordering| ordering != Ordering::Equal) {
                        Some(false) => return Truth::False,
                        None => decided = Truth::Unknown,
                        Some(true) => {}
                    }
                }
            }
            decided
        }
        // An ordering comparison orders QUANTITIES: between values of any other kind it
        // orders nothing a policy states.
        Comparison::Less
        | Comparison::LessOrEqual
        | Comparison::Greater
        | Comparison::GreaterOrEqual => {
            let (ClaimValue::Number(left), ClaimValue::Number(right)) = (&values[0], &values[1])
            else {
                return Truth::Unknown;
            };
            let Some(ordering) = left.partial_cmp(right) else {
                return Truth::Unknown;
            };
            Truth::of(match comparison {
                Comparison::Less => ordering == Ordering::Less,
                Comparison::LessOrEqual => ordering != Ordering::Greater,
                Comparison::Greater => ordering == Ordering::Greater,
                _ => ordering != Ordering::Less,
            })
        }
    }
}

/// Spend `cost` of `steps`, or report that the budget does not cover it — in which case what
/// was to be done with it is left undecided rather than done anyway.
fn spend(steps: &mut u32, cost: usize) -> bool {
    let cost = u32::try_from(cost).unwrap_or(u32::MAX);
    match steps.checked_sub(cost) {
        Some(left) => {
            *steps = left;
            true
        }
        None => {
            *steps = 0;
            false
        }
    }
}

/// The truth of a comparison stated over several pairs: open where one pair compares values of
/// kinds nothing compares, false where one pair fails, and true where every one holds.
fn all_pairs(pairs: impl Iterator<Item = Option<bool>>) -> Truth {
    let mut decided = Truth::True;
    for pair in pairs {
        match pair {
            Some(false) => return Truth::False,
            None => decided = Truth::Unknown,
            Some(true) => {}
        }
    }
    decided
}

/// How two values compare, or `None` where they are of different kinds — which states nothing
/// about either.
fn ordered(left: &ClaimValue, right: &ClaimValue) -> Option<Ordering> {
    match (left, right) {
        (ClaimValue::Number(left), ClaimValue::Number(right)) => left.partial_cmp(right),
        (ClaimValue::Text(left), ClaimValue::Text(right)) => Some(left.cmp(right)),
        (ClaimValue::Boolean(left), ClaimValue::Boolean(right)) => Some(left.cmp(right)),
        _ => None,
    }
}

/// The value an operand of a comparison holds, or `None` where the claims leave it open.
///
/// A name the claims assign holds that value; `true` and `false` are the truth literals; a
/// numeric literal is the quantity it spells; a name the policy DECLARES as a concept and the
/// claims do not assign is open; and every other name denotes itself, because a value of a
/// custom type is named in a rule exactly as its type states it.
fn value_of(term: &Term, context: &DecisionContext) -> Option<ClaimValue> {
    let Term::Atom(word) = term else {
        return None;
    };
    if let Some(value) = context.values.get(word.as_str()) {
        return Some(value.clone());
    }
    match word.to_lowercase().as_str() {
        "true" => Some(ClaimValue::Boolean(true)),
        "false" => Some(ClaimValue::Boolean(false)),
        _ => {
            if let Ok(number) = word.parse::<f64>() {
                return Some(ClaimValue::Number(number));
            }
            (!context.concepts.contains(word.as_str()))
                .then(|| ClaimValue::Text(word.clone()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::policy_logic::{read_expression, MAX_EXPRESSION_DEPTH};
    use super::*;

    /// The values a row decides its expression under.
    fn values(assigned: &[(&str, ClaimValue)]) -> BTreeMap<String, ClaimValue> {
        assigned
            .iter()
            .map(|(name, value)| ((*name).to_string(), value.clone()))
            .collect()
    }

    /// The budget a row of these tables decides under: what one REQUEST is given
    /// ([`super::super::policy_check::CHECK_STEPS_PER_REQUEST`]), since each row stands for one
    /// rule of one such request.
    fn budget() -> u32 {
        super::super::policy_check::CHECK_STEPS_PER_REQUEST
    }

    /// The concepts the policy the rows are read against declares.
    fn concepts() -> BTreeSet<String> {
        ["nightsBooked", "breakfastIncluded", "roomGrade", "a", "b", "c"]
            .into_iter()
            .map(ToString::to_string)
            .collect()
    }

    /// One row of the rule below: a case, the rule's expression, the values the claims assign,
    /// and what the rule is decided as under them.
    type DecisionRow = (
        &'static str,
        &'static str,
        Vec<(&'static str, ClaimValue)>,
        Truth,
    );

    /// RULE: a rule's expression is DECIDED under the values a check's claims assign — true or
    /// false only where every value they leave open decides it the same way, and open
    /// everywhere else.
    #[test]
    fn a_rule_is_decided_under_the_values_the_claims_assign() {
        let rows: Vec<DecisionRow> = vec![
            (
                "a concept the claims hold",
                "(= breakfastIncluded true)",
                vec![("breakfastIncluded", ClaimValue::Boolean(true))],
                Truth::True,
            ),
            (
                "a concept the claims deny",
                "(not breakfastIncluded)",
                vec![("breakfastIncluded", ClaimValue::Boolean(false))],
                Truth::True,
            ),
            (
                "a concept the claims leave open",
                "(not breakfastIncluded)",
                vec![],
                Truth::Unknown,
            ),
            (
                "an implication whose antecedent and consequent both hold",
                "(=> (>= nightsBooked 7) breakfastIncluded)",
                vec![
                    ("nightsBooked", ClaimValue::Number(10.0)),
                    ("breakfastIncluded", ClaimValue::Boolean(true)),
                ],
                Truth::True,
            ),
            (
                "an implication the claims contradict",
                "(=> (>= nightsBooked 7) breakfastIncluded)",
                vec![
                    ("nightsBooked", ClaimValue::Number(10.0)),
                    ("breakfastIncluded", ClaimValue::Boolean(false)),
                ],
                Truth::False,
            ),
            (
                "an implication whose antecedent fails, so it holds however the rest falls",
                "(=> (>= nightsBooked 7) breakfastIncluded)",
                vec![("nightsBooked", ClaimValue::Number(3.0))],
                Truth::True,
            ),
            (
                "an implication whose consequent is left open",
                "(=> (>= nightsBooked 7) breakfastIncluded)",
                vec![("nightsBooked", ClaimValue::Number(10.0))],
                Truth::Unknown,
            ),
            (
                "an implication of several premises",
                "(=> (>= nightsBooked 7) (= roomGrade suite) breakfastIncluded)",
                vec![
                    ("nightsBooked", ClaimValue::Number(10.0)),
                    ("roomGrade", ClaimValue::Text("suite".to_string())),
                    ("breakfastIncluded", ClaimValue::Boolean(false)),
                ],
                Truth::False,
            ),
            (
                "a conditional whose other branch is the one taken",
                "(ite breakfastIncluded (>= nightsBooked 7) (< nightsBooked 7))",
                vec![
                    ("breakfastIncluded", ClaimValue::Boolean(false)),
                    ("nightsBooked", ClaimValue::Number(10.0)),
                ],
                Truth::False,
            ),
            (
                "a conditional whose condition is open and whose branches agree",
                "(ite breakfastIncluded (>= nightsBooked 7) (> nightsBooked 2))",
                vec![("nightsBooked", ClaimValue::Number(10.0))],
                Truth::True,
            ),
            (
                "a value of a custom type, named as the type declares it",
                "(=> (= roomGrade suite) breakfastIncluded)",
                vec![
                    ("roomGrade", ClaimValue::Text("suite".to_string())),
                    ("breakfastIncluded", ClaimValue::Boolean(false)),
                ],
                Truth::False,
            ),
            (
                "a value of a custom type the claims state as another value",
                "(=> (= roomGrade suite) breakfastIncluded)",
                vec![
                    ("roomGrade", ClaimValue::Text("standard".to_string())),
                    ("breakfastIncluded", ClaimValue::Boolean(false)),
                ],
                Truth::True,
            ),
            (
                "a comparison of two concepts the claims leave open",
                "(= breakfastIncluded roomGrade)",
                vec![],
                Truth::Unknown,
            ),
            (
                "a conjunction one conjunct of which fails",
                "(and breakfastIncluded (>= nightsBooked 7))",
                vec![("breakfastIncluded", ClaimValue::Boolean(false))],
                Truth::False,
            ),
            (
                "a disjunction one disjunct of which holds",
                "(or breakfastIncluded (>= nightsBooked 7))",
                vec![("breakfastIncluded", ClaimValue::Boolean(true))],
                Truth::True,
            ),
            (
                "an equivalence both sides of which the claims decide",
                "(iff breakfastIncluded (>= nightsBooked 7))",
                vec![
                    ("breakfastIncluded", ClaimValue::Boolean(true)),
                    ("nightsBooked", ClaimValue::Number(3.0)),
                ],
                Truth::False,
            ),
            (
                "an exclusive disjunction the claims decide",
                "(xor breakfastIncluded (>= nightsBooked 7))",
                vec![
                    ("breakfastIncluded", ClaimValue::Boolean(true)),
                    ("nightsBooked", ClaimValue::Number(3.0)),
                ],
                Truth::True,
            ),
            (
                "a distinctness the claims decide",
                "(distinct roomGrade suite)",
                vec![("roomGrade", ClaimValue::Text("standard".to_string()))],
                Truth::True,
            ),
            (
                "a comparison at its boundary",
                "(>= nightsBooked 7)",
                vec![("nightsBooked", ClaimValue::Number(7.0))],
                Truth::True,
            ),
            (
                "a comparison one past that boundary",
                "(>= nightsBooked 7)",
                vec![("nightsBooked", ClaimValue::Number(6.0))],
                Truth::False,
            ),
            (
                "a fractional quantity against a whole bound",
                "(< nightsBooked 7)",
                vec![("nightsBooked", ClaimValue::Number(6.5))],
                Truth::True,
            ),
            (
                "an ordering between values that are no quantities",
                "(< roomGrade suite)",
                vec![("roomGrade", ClaimValue::Text("standard".to_string()))],
                Truth::Unknown,
            ),
            (
                "a quoted value a type declares under a name of several words",
                "(= roomGrade \"junior suite\")",
                vec![("roomGrade", ClaimValue::Text("junior suite".to_string()))],
                Truth::True,
            ),
            (
                "an operator this decision does not define",
                "(mod nightsBooked 7)",
                vec![("nightsBooked", ClaimValue::Number(7.0))],
                Truth::Unknown,
            ),
        ];

        let concepts = concepts();
        for (case, expression, assigned, expected) in rows {
            let read = read_expression(expression)
                .unwrap_or_else(|| panic!("case {case:?}: {expression:?} must be readable"));
            let assigned = values(&assigned);
            let decided = decide(
                &read,
                &DecisionContext {
                    values: &assigned,
                    concepts: &concepts,
                },
                &mut budget(),
            );
            assert_eq!(
                decided, expected,
                "case {case:?}: {expression:?} under {assigned:?} must be decided as \
                 {expected:?}, got {decided:?}"
            );
        }
    }

    /// One row of the firing rule below: a case, the rule, the values the claims assign, and
    /// whether the rule fires under them.
    type FiringRow = (
        &'static str,
        &'static str,
        Vec<(&'static str, ClaimValue)>,
        bool,
    );

    /// RULE: a rule FIRES where the claims meet its condition and what it then requires holds,
    /// so a rule that holds only because its condition was never met fires on nothing.
    #[test]
    fn a_rule_fires_only_where_the_claims_meet_its_condition() {
        // (case, the rule, the values assigned, whether the rule fires)
        let rows: Vec<FiringRow> = vec![
            (
                "an implication whose antecedent the claims meet",
                "(=> (>= nightsBooked 7) breakfastIncluded)",
                vec![
                    ("nightsBooked", ClaimValue::Number(10.0)),
                    ("breakfastIncluded", ClaimValue::Boolean(true)),
                ],
                true,
            ),
            (
                "an implication whose antecedent the claims fail",
                "(=> (>= nightsBooked 7) breakfastIncluded)",
                vec![("nightsBooked", ClaimValue::Number(3.0))],
                false,
            ),
            (
                "an implication whose antecedent the claims leave open",
                "(=> (= roomGrade suite) breakfastIncluded)",
                vec![("breakfastIncluded", ClaimValue::Boolean(true))],
                false,
            ),
            (
                "a conditional whose condition selects a branch that holds",
                "(ite breakfastIncluded (>= nightsBooked 7) (< nightsBooked 7))",
                vec![
                    ("breakfastIncluded", ClaimValue::Boolean(true)),
                    ("nightsBooked", ClaimValue::Number(10.0)),
                ],
                true,
            ),
            (
                "a bare constraint the claims satisfy",
                "(>= nightsBooked 7)",
                vec![("nightsBooked", ClaimValue::Number(10.0))],
                true,
            ),
        ];
        let concepts = concepts();
        for (case, expression, assigned, expected) in rows {
            let read = read_expression(expression)
                .unwrap_or_else(|| panic!("case {case:?}: {expression:?} must be readable"));
            let assigned = values(&assigned);
            let fired = fires(
                &read,
                &DecisionContext {
                    values: &assigned,
                    concepts: &concepts,
                },
                &mut budget(),
            );
            assert_eq!(
                fired, expected,
                "case {case:?}: {expression:?} under {assigned:?} must fire {expected}, got \
                 {fired}"
            );
        }
    }

    /// RULE: deciding a statement visits each statement it is made of once, so a rule whose
    /// conditionals nest as deeply as the reading admits is decided in one pass rather than in
    /// one per combination of its branches.
    ///
    /// The test reaching its assertion at all is the property: a decision that re-expanded a
    /// condition would not return.
    #[test]
    fn a_deeply_nested_conditional_is_decided_in_one_pass() {
        // `(ite (ite (… (ite a b c) …) b c) b c)`, nested in the CONDITION position, which is
        // the shape that multiplies if a condition is decided twice.
        let levels = MAX_EXPRESSION_DEPTH - 4;
        let mut text = "a".to_string();
        for _ in 0..levels {
            text = format!("(ite {text} b c)");
        }
        let read = read_expression(&text)
            .unwrap_or_else(|| panic!("a conditional within the bound must be read: {text:?}"));
        let assigned = values(&[
            ("a", ClaimValue::Boolean(true)),
            ("b", ClaimValue::Boolean(true)),
        ]);
        let concepts = concepts();
        let context = DecisionContext {
            values: &assigned,
            concepts: &concepts,
        };
        let decided = decide(&read, &context, &mut budget());
        assert_eq!(
            decided,
            Truth::True,
            "the branch every level selects holds, so the statement does, got {decided:?} over \
             {levels} levels"
        );
        assert!(
            fires(&read, &context, &mut budget()),
            "the condition every level states is met, so the rule fires over {levels} levels"
        );
    }

    /// RULE: the caller's budget bounds the WHOLE of a decision, including a comparison written
    /// over many operands — a distinctness states a pair for every two of them, so a rule
    /// written to state hundreds of them is left undecided once the budget is spent rather than
    /// compared pair by pair.
    #[test]
    fn a_comparison_over_many_operands_is_bounded_by_the_budget() {
        let operands = 200;
        let text = format!(
            "(distinct {})",
            (0..operands)
                .map(|at| format!("value{at}"))
                .collect::<Vec<String>>()
                .join(" ")
        );
        let read = read_expression(&text).expect("the expression is readable");
        let assigned: BTreeMap<String, ClaimValue> = BTreeMap::new();
        let concepts = concepts();
        let context = DecisionContext {
            values: &assigned,
            concepts: &concepts,
        };
        // A budget smaller than the pairs the rule states: the decision stops at it and is
        // open, and the budget is spent rather than overrun.
        let mut steps: u32 = 1_000;
        let decided = decide(&read, &context, &mut steps);
        assert_eq!(
            decided,
            Truth::Unknown,
            "a comparison whose pairs outrun the budget decides nothing, got {decided:?}"
        );
        assert_eq!(
            steps, 0,
            "the decision spends the budget it was given, got {steps} left"
        );
        // The same rule under a budget that covers its pairs IS decided: the bound is a bound
        // on the work, not a refusal of the form.
        let mut whole = budget();
        let decided = decide(&read, &context, &mut whole);
        assert_eq!(
            decided,
            Truth::True,
            "every operand denotes a different value, so the distinctness holds, got {decided:?}"
        );
    }

    /// RULE: the names a rule carries are what it speaks ABOUT, which is how a rule that
    /// justifies a claim is told from one that holds whatever the claims say.
    #[test]
    fn a_rule_reports_the_names_it_speaks_about() {
        let read = read_expression("(=> (>= nightsBooked 7) breakfastIncluded)")
            .expect("the expression is readable");
        let named = named_concepts(&read);
        assert!(
            named.contains("nightsBooked") && named.contains("breakfastIncluded"),
            "the rule speaks about both of its concepts, got {named:?}"
        );
    }
}
