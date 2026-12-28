// SPDX-License-Identifier: CC0-1.0

//! The FORMAL LOGIC of an Automated Reasoning policy's rules: reading one rule's expression,
//! deciding it under an assignment of the concepts the policy declares, and enumerating the
//! assignments of those concepts that SATISFY it.
//!
//! One file per concern of this service's store: what a build DOES with those assignments —
//! the test scenarios it publishes — lives in [`super::policy_scenarios`], what a CHECK of a
//! test's content does with one rule — deciding it under the values that content states, which
//! assigns some of the policy's concepts and leaves the rest open — lives in
//! [`super::policy_decision`], and the question "is this definition a policy at all" is
//! answered where the definition itself is validated
//! ([`super::automated_reasoning_policies`]). Here is only the logic: a rule's `expression` is
//! "the formal logic expression of the rule"
//! (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinitionRule")`), so a rule
//! denotes a CONDITION over the policy's variables, and that condition is what decides which
//! worlds the policy admits.
//!
//! The expression is read as the S-expression it is written as, with the maintained reader in
//! `lexpr` rather than with a parser written here, and then decided over the connectives of
//! propositional logic. An expression this fragment does not cover — arithmetic over an `int`
//! or `real` variable, a quantifier, an operator nothing here defines — is reported as
//! UNREADABLE rather than guessed at: a condition nothing decided is a condition no caller may
//! be told anything about. The READING is shared with [`super::policy_decision`], which covers
//! a wider fragment of the same language ([`Term`], [`read_expression`]), so one text is read
//! one way whichever question is put to it.

use std::collections::BTreeMap;

/// What a variable of a policy definition RANGES OVER, which is what makes the worlds a rule
/// admits enumerable at all.
///
/// A variable's `type` is "the data type of the variable. Valid types include bool, int, real,
/// enum, and custom types that you can provide"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinitionVariable")`), and the
/// custom types are enum-based — "types are enum-based and provide additional context beyond
/// predefined variable types"
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinitionType")`). So a
/// variable either ranges over a FINITE set of values this service can walk (the two truth
/// values, or the values a custom type states) or over the numbers, which no enumeration
/// walks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogicDomain {
    /// A `bool` variable: the two truth values.
    Boolean,
    /// A variable of a custom enum type: the values that type states, in the order it states
    /// them.
    Values(Vec<String>),
    /// A variable that ranges over the NUMBERS — an `int` or a `real`, or an `enum` whose
    /// values the definition does not state — so the worlds it takes part in are not a set
    /// anything here walks.
    Unbounded,
}

impl LogicDomain {
    /// Whether this is a range an enumeration can WALK: a truth value, or a type stating at
    /// least one value. A type stating none fixes nothing, so a rule naming a variable of it
    /// states a condition over no world at all.
    #[must_use]
    fn is_walkable(&self) -> bool {
        match self {
            Self::Boolean => true,
            Self::Values(values) => !values.is_empty(),
            Self::Unbounded => false,
        }
    }
}

/// One concept a rule's expression may state a condition about: the variable's name, as the
/// definition declares it, and what it ranges over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogicVariable {
    /// The variable's name, matched in a rule's expression exactly as the definition spells
    /// it.
    pub name: String,
    /// What the variable ranges over.
    pub domain: LogicDomain,
}

/// A value one variable takes in one world: a truth value, or one of the values of the enum
/// type the variable is declared with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogicValue {
    /// A truth value.
    Boolean(bool),
    /// A value of a custom enum type, as that type spells it.
    Value(String),
}

impl LogicValue {
    /// The value as a rule's own expression spells it: a truth value as `true` or `false`, a
    /// type's value as that value's name.
    #[must_use]
    pub fn rendered(&self) -> &str {
        match self {
            Self::Boolean(true) => "true",
            Self::Boolean(false) => "false",
            Self::Value(value) => value.as_str(),
        }
    }
}

/// One WORLD a rule admits: a value for each variable the rule states a condition about, in
/// the order the rule itself first names them.
pub type LogicAssignment = Vec<(String, LogicValue)>;

/// One term of a rule's expression: a name, a literal, or an operator applied to terms.
///
/// Shared with [`super::policy_decision`]: both the enumeration here and the decision there
/// are put to the same text, so the text is READ once, one way.
#[derive(Debug, Clone)]
pub enum Term {
    /// A bare word: a variable's name, a type value's name, a numeric literal, or a truth
    /// literal.
    Atom(String),
    /// A parenthesised group: its first term is the operator and the rest are its operands.
    Group(Vec<Term>),
}

/// The assignments of the variables `expression` names that SATISFY it, in the order this
/// service enumerates them, or `None` where the expression is not one this fragment reads.
///
/// The enumeration is the whole of the derivation, so both halves of it are stated here:
///
/// * WHICH assignments are in it — every assignment of the variables the rule names, out of
///   the values each of them ranges over, under which the rule's condition holds. A rule
///   naming no variable of `variables`, or one naming a variable that ranges over the numbers,
///   admits no enumeration: the first states a condition about nothing the policy declares and
///   the second over infinitely many worlds, and neither is answered with a guess.
/// * In WHICH ORDER. The assignments are walked as an odometer whose digits are the variables
///   the rule names, the FIRST-named one turning fastest, and each variable's values are
///   ordered with the value that satisfies the rule's own use of it first: a variable the rule
///   only ever names under a negation — the antecedent of an implication, say — is tried
///   `false` first and every other one `true` first, which is the phase a decision procedure
///   picks for it. A variable of an enum type is walked in the order its type states its
///   values. The order decides only WHICH SCENARIO IS REPORTED FIRST, never which worlds are
///   in the set.
///
/// `budget` bounds the walk, and is shared by every rule of one build: a rule over n concepts
/// admits up to 2^n worlds, so each world EXAMINED spends one of it and a space larger than
/// what is left is enumerated only as far as the budget reaches. The budget bounds the product
/// of the rules and their worlds rather than either of them on its own.
#[must_use]
pub fn satisfying_assignments(
    expression: &str,
    variables: &[LogicVariable],
    budget: &mut usize,
) -> Option<Vec<LogicAssignment>> {
    let term = read_expression(expression)?;
    let named = named_variables(&term, variables)?;
    if named.is_empty() {
        return Some(Vec::new());
    }
    let mut phases: BTreeMap<&str, bool> = BTreeMap::new();
    mark_phases(&term, true, &mut phases);
    // Each digit of the odometer: one variable, with its values in the order they are tried.
    let digits: Vec<(&str, Vec<LogicValue>)> = named
        .iter()
        .map(|variable| (variable.name.as_str(), tried_values(variable, &phases)))
        .collect();
    let mut space: usize = 1;
    for (_, values) in &digits {
        space = space.saturating_mul(values.len());
    }
    let mut satisfying: Vec<LogicAssignment> = Vec::new();
    for index in 0..space {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let assignment = assignment_at(index, &digits);
        let world: BTreeMap<&str, &LogicValue> = assignment
            .iter()
            .map(|(name, value)| (name.as_str(), value))
            .collect();
        // One unreadable operand makes the whole rule unreadable, whatever the assignment: the
        // defect is in the expression rather than in the world it is decided under.
        match decide(&term, &world)? {
            LogicValue::Boolean(true) => satisfying.push(assignment),
            LogicValue::Boolean(false) => {}
            // A rule has to denote a condition: an expression that evaluates to a VALUE states
            // nothing that could hold or fail in a world.
            LogicValue::Value(_) => return None,
        }
    }
    Some(satisfying)
}

/// The variables of `variables` that `term` NAMES, in the order the term first names each of
/// them, or `None` where it names one whose range no enumeration walks.
///
/// The order is the rule's own: a scenario states the rule's condition, so the concepts it
/// names are the rule's concepts in the order the rule states them, whatever order the
/// definition happens to declare them in. A rule naming a variable with no walkable range
/// states a condition over worlds no enumeration reaches, so it is left unread whole rather
/// than decided over the remainder of its concepts.
fn named_variables<'a>(
    term: &Term,
    variables: &'a [LogicVariable],
) -> Option<Vec<&'a LogicVariable>> {
    let mut words: Vec<&str> = Vec::new();
    collect_atoms(term, &mut words);
    let mut named: Vec<&LogicVariable> = Vec::new();
    for word in words {
        if let Some(variable) = variables
            .iter()
            .find(|variable| variable.name == word)
            .filter(|variable| !named.iter().any(|seen| seen.name == variable.name))
        {
            if !variable.domain.is_walkable() {
                return None;
            }
            named.push(variable);
        }
    }
    Some(named)
}

/// Every bare word of `term`, in the order the term states them.
pub fn collect_atoms<'a>(term: &'a Term, words: &mut Vec<&'a str>) {
    match term {
        Term::Atom(word) => words.push(word.as_str()),
        Term::Group(terms) => {
            // The first term of a group is the operator, which names no concept.
            for operand in terms.iter().skip(1) {
                collect_atoms(operand, words);
            }
        }
    }
}

/// Record, for each name `term` states, whether it is ever stated POSITIVELY — outside any
/// negation — under the polarity `positive` this term is read at.
///
/// A name stated only negatively is one the rule is satisfied by the ABSENCE of, so `false` is
/// the value that satisfies the rule's own use of it; every other name is tried `true` first.
/// This decides only the order the worlds are walked in.
fn mark_phases<'a>(term: &'a Term, positive: bool, phases: &mut BTreeMap<&'a str, bool>) {
    match term {
        Term::Atom(word) => {
            let positive = phases.get(word.as_str()).is_some_and(|seen| *seen) || positive;
            phases.insert(word.as_str(), positive);
        }
        Term::Group(terms) => {
            let Some(Term::Atom(operator)) = terms.first() else {
                return;
            };
            let operands = &terms[1..];
            match operator.to_lowercase().as_str() {
                // A negation turns its operand's polarity over.
                "not" => {
                    for operand in operands {
                        mark_phases(operand, !positive, phases);
                    }
                }
                // Everything the premise of an implication states is stated negatively: the
                // implication holds where the premise does not.
                "=>" | "implies" => {
                    if let Some((consequent, premises)) = operands.split_last() {
                        for premise in premises {
                            mark_phases(premise, !positive, phases);
                        }
                        mark_phases(consequent, positive, phases);
                    }
                }
                // An equivalence, an equality and a conditional state their operands both ways
                // round, so neither phase of them satisfies the rule by itself: those names are
                // tried `true` first, as every name not stated only negatively is.
                "=" | "iff" | "<=>" | "xor" | "distinct" | "ite" | "if" => {
                    for operand in operands {
                        mark_phases(operand, true, phases);
                    }
                }
                _ => {
                    for operand in operands {
                        mark_phases(operand, positive, phases);
                    }
                }
            }
        }
    }
}

/// The values of `variable`, in the order they are tried: the truth value that satisfies the
/// rule's own use of the variable first, or the values of its enum type in the order the type
/// states them.
fn tried_values(variable: &LogicVariable, phases: &BTreeMap<&str, bool>) -> Vec<LogicValue> {
    match &variable.domain {
        LogicDomain::Boolean => {
            if phases
                .get(variable.name.as_str())
                .is_some_and(|positive| *positive)
            {
                vec![LogicValue::Boolean(true), LogicValue::Boolean(false)]
            } else {
                vec![LogicValue::Boolean(false), LogicValue::Boolean(true)]
            }
        }
        LogicDomain::Values(values) => values
            .iter()
            .map(|value| LogicValue::Value(value.clone()))
            .collect(),
        // Never walked: a rule naming a variable of a range this is not walkable is not read at
        // all ([`named_variables`]).
        LogicDomain::Unbounded => Vec::new(),
    }
}

/// The `index`th assignment of the odometer `digits`, its first digit turning fastest.
fn assignment_at(index: usize, digits: &[(&str, Vec<LogicValue>)]) -> LogicAssignment {
    let mut remaining = index;
    let mut assignment: LogicAssignment = Vec::with_capacity(digits.len());
    for (name, values) in digits {
        let at = remaining % values.len();
        remaining /= values.len();
        assignment.push(((*name).to_string(), values[at].clone()));
    }
    assignment
}

/// What `term` denotes in the world `world`, or `None` where the term is not one this fragment
/// reads.
fn decide(term: &Term, world: &BTreeMap<&str, &LogicValue>) -> Option<LogicValue> {
    match term {
        Term::Atom(word) => {
            if let Some(value) = world.get(word.as_str()) {
                return Some((*value).clone());
            }
            match word.to_lowercase().as_str() {
                "true" => Some(LogicValue::Boolean(true)),
                "false" => Some(LogicValue::Boolean(false)),
                // Every other word denotes itself: a value of an enum type is named in a rule
                // exactly as its type states it.
                _ => Some(LogicValue::Value(word.clone())),
            }
        }
        Term::Group(terms) => {
            let Some(Term::Atom(operator)) = terms.first() else {
                return None;
            };
            let operands: Vec<LogicValue> = terms[1..]
                .iter()
                .map(|operand| decide(operand, world))
                .collect::<Option<Vec<LogicValue>>>()?;
            apply(&operator.to_lowercase(), &operands)
        }
    }
}

/// What `operator` denotes over `operands`, or `None` where it is not an operator of this
/// fragment or is applied to operands it does not take.
///
/// The connectives of propositional logic, each over the arity it is written with, and the
/// equality that compares a variable against a value of its type. Arithmetic over an `int` or
/// `real` variable, a quantifier and an operator nothing here defines are all left unread: the
/// condition a rule states is then one nothing decided.
fn apply(operator: &str, operands: &[LogicValue]) -> Option<LogicValue> {
    match operator {
        "and" if operands.len() >= 2 => Some(LogicValue::Boolean(
            truths(operands)?.into_iter().all(|truth| truth),
        )),
        "or" if operands.len() >= 2 => Some(LogicValue::Boolean(
            truths(operands)?.into_iter().any(|truth| truth),
        )),
        "not" if operands.len() == 1 => Some(LogicValue::Boolean(!truths(operands)?[0])),
        "=>" | "implies" if operands.len() >= 2 => {
            let truths = truths(operands)?;
            let (consequent, premises) = truths.split_last()?;
            Some(LogicValue::Boolean(
                !premises.iter().all(|premise| *premise) || *consequent,
            ))
        }
        "iff" | "<=>" if operands.len() >= 2 => {
            let truths = truths(operands)?;
            Some(LogicValue::Boolean(
                truths.iter().all(|truth| *truth) || !truths.iter().any(|truth| *truth),
            ))
        }
        "xor" if operands.len() >= 2 => Some(LogicValue::Boolean(
            truths(operands)?.into_iter().filter(|truth| *truth).count() % 2 == 1,
        )),
        // An equality holds where every operand denotes the one value, whether those values are
        // truth values or values of an enum type.
        "=" if operands.len() >= 2 => Some(LogicValue::Boolean(
            operands.windows(2).all(|pair| pair[0] == pair[1]),
        )),
        "distinct" if operands.len() >= 2 => Some(LogicValue::Boolean(
            (0..operands.len())
                .all(|at| operands[at + 1..].iter().all(|other| operands[at] != *other)),
        )),
        // A conditional denotes whichever branch its condition selects, so it reads in a rule
        // wherever a value of that branch's kind does.
        "ite" | "if" if operands.len() == 3 => {
            let LogicValue::Boolean(condition) = &operands[0] else {
                return None;
            };
            Some(operands[if *condition { 1 } else { 2 }].clone())
        }
        _ => None,
    }
}

/// `operands` as truth values, or `None` where one of them denotes a value rather than a truth:
/// a connective takes conditions, so one applied to a value states nothing.
fn truths(operands: &[LogicValue]) -> Option<Vec<bool>> {
    operands
        .iter()
        .map(|operand| match operand {
            LogicValue::Boolean(truth) => Some(*truth),
            LogicValue::Value(_) => None,
        })
        .collect()
}

/// `expression` read as ONE term, or `None` where it is not a single S-expression this service
/// reads.
///
/// The reading itself is `lexpr`'s: a rule's expression is written as an S-expression, so it is
/// read with the maintained reader for that form. What is checked here is only that the text is
/// ONE group — a text carrying something beside one expression states more than one condition,
/// or no condition at all, and either way is not a rule this service reasons over — and that it
/// is no longer than a rule's expression may be ([`MAX_EXPRESSION_CHARS`]) and nested no deeper
/// than [`MAX_EXPRESSION_DEPTH`], so neither the reading nor the decision walks a structure a
/// caller can make arbitrarily large or deep.
pub fn read_expression(expression: &str) -> Option<Term> {
    let text = expression.trim();
    if text.chars().count() > MAX_EXPRESSION_CHARS {
        return None;
    }
    if one_group_depth(text)? > MAX_EXPRESSION_DEPTH {
        return None;
    }
    term_of(&lexpr::from_str(text).ok()?)
}

/// The longest text that is a rule's expression at all: `@length(max: 2048)` on
/// `AutomatedReasoningPolicyDefinitionRuleExpression`
/// (`smithy_query(query="shape",shape="AutomatedReasoningPolicyDefinitionRule")`), so a longer
/// text is not one this service reads whatever it states.
const MAX_EXPRESSION_CHARS: usize = 2048;

/// The deepest nesting a rule's expression may carry and still be read: a condition stated
/// deeper than this is one this service does not reason over, which keeps the depth of both the
/// reading and the decision bounded whatever text a caller writes.
pub const MAX_EXPRESSION_DEPTH: usize = 64;

/// How deep `text` nests, where it is ONE parenthesised group: it opens with `(`, and the `)`
/// that closes that group is its last character. `None` where it is not.
fn one_group_depth(text: &str) -> Option<usize> {
    if !text.starts_with('(') {
        return None;
    }
    let mut depth: usize = 0;
    let mut deepest: usize = 0;
    for (at, character) in text.char_indices() {
        match character {
            '(' => {
                depth += 1;
                deepest = deepest.max(depth);
            }
            ')' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return (at + character.len_utf8() == text.len()).then_some(deepest);
                }
            }
            _ => {}
        }
    }
    None
}

/// One parsed S-expression as a [`Term`], or `None` for a datum this fragment does not read —
/// an improper list, the empty list.
///
/// A NUMBER and a quoted STRING are read as the atoms they are written as: the connectives
/// above decide nothing about either (a connective applied to one states nothing, and an
/// equality against one holds only where the same literal stands on both sides), while the
/// decision in [`super::policy_decision`] compares them as the quantities and the type values
/// they are. So the reading covers the text a rule may carry and each question decides the part
/// of it that it can.
fn term_of(value: &lexpr::Value) -> Option<Term> {
    match value {
        lexpr::Value::Symbol(word) => Some(Term::Atom(word.to_string())),
        lexpr::Value::Bool(truth) => Some(Term::Atom(truth.to_string())),
        lexpr::Value::Number(number) => Some(Term::Atom(number.to_string())),
        lexpr::Value::String(text) => Some(Term::Atom(text.to_string())),
        lexpr::Value::Cons(cons) => {
            let (items, tail) = cons.clone().into_vec();
            if !tail.is_null() {
                return None;
            }
            let terms: Vec<Term> = items
                .iter()
                .map(term_of)
                .collect::<Option<Vec<Term>>>()?;
            (!terms.is_empty()).then_some(Term::Group(terms))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `bool` variable named `name`.
    fn boolean(name: &str) -> LogicVariable {
        LogicVariable {
            name: name.to_string(),
            domain: LogicDomain::Boolean,
        }
    }

    /// The assignments as `<name>=<value>` rows, so a case names the worlds it expected.
    fn rendered(assignments: &[LogicAssignment]) -> Vec<String> {
        assignments
            .iter()
            .map(|assignment| {
                assignment
                    .iter()
                    .map(|(name, value)| format!("{name}={}", value.rendered()))
                    .collect::<Vec<String>>()
                    .join(",")
            })
            .collect()
    }

    #[test]
    fn the_satisfying_worlds_of_each_connective_are_enumerated() {
        // Each row: the rule's expression, the variables it is read over, and every world it
        // admits in the order they are walked. The rows span the connectives of the fragment
        // and the arities they are written with.
        let rows: Vec<(&str, Vec<LogicVariable>, Vec<&str>)> = vec![
            (
                "(=> isOverdue lateFeeCharged)",
                vec![boolean("isOverdue"), boolean("lateFeeCharged")],
                vec![
                    "isOverdue=false,lateFeeCharged=true",
                    "isOverdue=true,lateFeeCharged=true",
                    "isOverdue=false,lateFeeCharged=false",
                ],
            ),
            (
                "(and hasHelmet mayRide)",
                vec![boolean("hasHelmet"), boolean("mayRide")],
                vec!["hasHelmet=true,mayRide=true"],
            ),
            (
                "(or hasHelmet mayRide)",
                vec![boolean("hasHelmet"), boolean("mayRide")],
                vec![
                    "hasHelmet=true,mayRide=true",
                    "hasHelmet=false,mayRide=true",
                    "hasHelmet=true,mayRide=false",
                ],
            ),
            (
                "(not refundAllowed)",
                vec![boolean("refundAllowed")],
                vec!["refundAllowed=false"],
            ),
            (
                "(= isOverdue lateFeeCharged)",
                vec![boolean("isOverdue"), boolean("lateFeeCharged")],
                vec![
                    "isOverdue=true,lateFeeCharged=true",
                    "isOverdue=false,lateFeeCharged=false",
                ],
            ),
            (
                "(xor isOverdue lateFeeCharged)",
                vec![boolean("isOverdue"), boolean("lateFeeCharged")],
                vec![
                    "isOverdue=false,lateFeeCharged=true",
                    "isOverdue=true,lateFeeCharged=false",
                ],
            ),
            (
                "(=> (and isOverdue (not waived)) lateFeeCharged)",
                vec![
                    boolean("isOverdue"),
                    boolean("waived"),
                    boolean("lateFeeCharged"),
                ],
                vec![
                    "isOverdue=false,waived=true,lateFeeCharged=true",
                    "isOverdue=true,waived=true,lateFeeCharged=true",
                    "isOverdue=false,waived=false,lateFeeCharged=true",
                    "isOverdue=true,waived=false,lateFeeCharged=true",
                    "isOverdue=false,waived=true,lateFeeCharged=false",
                    "isOverdue=true,waived=true,lateFeeCharged=false",
                    "isOverdue=false,waived=false,lateFeeCharged=false",
                ],
            ),
            (
                // An enum variable is walked over the values its type states, in that order.
                "(= shipping express)",
                vec![LogicVariable {
                    name: "shipping".to_string(),
                    domain: LogicDomain::Values(vec![
                        "standard".to_string(),
                        "express".to_string(),
                        "overnight".to_string(),
                    ]),
                }],
                vec!["shipping=express"],
            ),
            (
                "(not (= shipping express))",
                vec![LogicVariable {
                    name: "shipping".to_string(),
                    domain: LogicDomain::Values(vec![
                        "standard".to_string(),
                        "express".to_string(),
                        "overnight".to_string(),
                    ]),
                }],
                vec!["shipping=standard", "shipping=overnight"],
            ),
        ];
        for (expression, variables, expected) in rows {
            let assignments = satisfying_assignments(expression, &variables, &mut 1024);
            let assignments = assignments.unwrap_or_else(|| {
                panic!("case {expression:?}: the expression must be read as formal logic")
            });
            assert_eq!(
                rendered(&assignments),
                expected,
                "case {expression:?}: the worlds the rule admits must be enumerated in order, \
                 got {:?}",
                rendered(&assignments)
            );
        }
    }

    #[test]
    fn an_expression_outside_the_fragment_is_not_read() {
        // Each row: a text that is not one condition over the policy's concepts, and why — the
        // operators outside the fragment, and input that is malformed, truncated, nested past
        // what is read, or longer than any rule may be.
        let deep = format!(
            "{}isOverdue{}",
            "(not ".repeat(MAX_EXPRESSION_DEPTH + 1),
            ")".repeat(MAX_EXPRESSION_DEPTH + 1)
        );
        let oversized = format!("(or {})", "isOverdue ".repeat(10_000));
        let rows: Vec<(&str, &str)> = vec![
            ("days_since_receipt <= 30", "not an S-expression at all"),
            ("(< days_since_receipt 30)", "arithmetic over the numbers"),
            ("(forall x (=> isOverdue x))", "a quantifier"),
            ("(=> isOverdue lateFeeCharged) (or isOverdue)", "two groups"),
            ("(=> isOverdue)", "an implication of one operand"),
            ("()", "a group holding nothing"),
            ("isOverdue", "a bare name"),
            ("(=> isOverdue lateFeeCharged", "a group that never closes"),
            ("(=> isOverdue lateFeeCharged))", "a group closing twice"),
            (")(", "a group closing before it opens"),
            ("", "nothing at all"),
            (&deep, "nested deeper than this service reads"),
            (&oversized, "longer than a rule's expression may be"),
            (
                "(or isOverdue (= days_since_receipt 30))",
                "a variable that ranges over the numbers",
            ),
            (
                "(= shipping express)",
                "a variable of a type stating no value",
            ),
        ];
        let variables = vec![
            boolean("isOverdue"),
            boolean("lateFeeCharged"),
            LogicVariable {
                name: "days_since_receipt".to_string(),
                domain: LogicDomain::Unbounded,
            },
            LogicVariable {
                name: "shipping".to_string(),
                domain: LogicDomain::Values(Vec::new()),
            },
        ];
        for (expression, why) in rows {
            assert!(
                satisfying_assignments(expression, &variables, &mut 1024).is_none(),
                "case {expression:?} ({why}): an expression this service cannot decide must be \
                 reported as unread, got {:?}",
                satisfying_assignments(expression, &variables, &mut 1024)
            );
        }
    }

    #[test]
    fn a_rule_about_nothing_the_policy_declares_admits_no_world() {
        let assignments =
            satisfying_assignments("(=> raining wet)", &[boolean("isOverdue")], &mut 1024);
        assert_eq!(
            assignments,
            Some(Vec::new()),
            "a rule naming no variable of the policy admits no world, got {assignments:?}"
        );
    }

    #[test]
    fn the_walk_is_bounded() {
        // Six variables span 64 worlds; a budget below that stops the walk there, so a rule over
        // many concepts costs a bounded number of decisions rather than exponentially many — and
        // the budget is spent rather than reset, so the rules of one build share it.
        let variables: Vec<LogicVariable> = (0..6)
            .map(|index| boolean(&format!("concept_{index}")))
            .collect();
        let expression = "(or concept_0 concept_1 concept_2 concept_3 concept_4 concept_5)";
        let mut budget: usize = 8;
        let bounded = satisfying_assignments(expression, &variables, &mut budget)
            .expect("the expression is formal logic");
        assert!(
            bounded.len() <= 8,
            "the walk must examine at most the worlds it is bounded by, got {} worlds",
            bounded.len()
        );
        assert_eq!(
            budget, 0,
            "the walk must spend the budget it examined worlds out of, got {budget} left"
        );
        assert_eq!(
            satisfying_assignments(expression, &variables, &mut budget),
            Some(Vec::new()),
            "a spent budget must leave the next rule nothing to walk"
        );
        let whole = satisfying_assignments(expression, &variables, &mut 1024)
            .expect("the expression is formal logic");
        assert_eq!(
            whole.len(),
            63,
            "every world but the one setting no concept satisfies the disjunction, got {}",
            whole.len()
        );
    }
}
