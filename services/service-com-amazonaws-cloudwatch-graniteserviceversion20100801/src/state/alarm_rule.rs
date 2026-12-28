// SPDX-License-Identifier: CC0-1.0

//! The `AlarmRule` expression language a composite alarm carries, and the parse that reads it.
//!
//! One concern in one file: the grammar's bounds ([`MAX_RULE_NESTING_DEPTH`],
//! [`MAX_RULE_NODES`]), the state functions a rule may test, the parsed rule ([`AlarmRule`])
//! and what it references, the refusal of a rule the grammar cannot read, and the recursive
//! descent parser itself. Evaluation of a parsed rule over the alarms this store holds is
//! [`super::evaluate_composite_alarms`]'s concern.

use super::*;

/// The deepest NESTING one `AlarmRule` may carry: the levels the parse descends through,
/// one per `(` and one per `NOT`.
///
/// The value is the EMULATOR's choice: CloudWatch's own documented rule examples group a
/// handful of levels (`(ALARM("a") OR ALARM("b")) AND NOT OK("c")` is two), so 32 is an
/// order of magnitude above any rule a caller writes, and at roughly four stack frames per
/// level it is three orders of magnitude inside a worker thread's ordinary stack.
pub(super) const MAX_RULE_NESTING_DEPTH: usize = 32;

/// The most functions and operators one `AlarmRule` may carry.
///
/// This is the general depth bound. `A OR B OR C …` parses without recursing, but builds a
/// tree as deep as the chain is long, and [`AlarmRule::evaluate`],
/// [`AlarmRule::references`] and the tree's own drop all descend with that depth — so the
/// node count is what bounds them, whatever shape the rule takes.
///
/// The value is the EMULATOR's choice, above the one quota CloudWatch publishes for a rule:
/// "The rule expression of a composite alarm can include as many as 100 underlying alarms",
/// which with its operators is a few hundred nodes.
pub(super) const MAX_RULE_NODES: usize = 1_024;

/// The three state functions a rule can carry. Each one's name is also the `StateValue` it
/// tests, which is why the parsed node keeps the name as the state.
pub(super) const RULE_STATE_FUNCTIONS: [&str; 3] = [
    ALARM_STATE_ALARM,
    ALARM_STATE_OK,
    ALARM_STATE_INSUFFICIENT_DATA,
];

/// The QUANTIFIER a rule can carry beside those functions, as the service's own diagnosis of an
/// unreadable rule names it ([`RULE_TERM_TOKENS`], which lists it among the tokens a term may
/// start with): `AT_LEAST(<count>, <state>, (<alarm>, <alarm>, …))` holds when at least `count`
/// of the alarms it lists are in that state.
pub(super) const AT_LEAST_FUNCTION: &str = "AT_LEAST";

/// One node of a parsed composite-alarm rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlarmRule {
    /// `TRUE` or `FALSE`.
    Literal(bool),
    /// `ALARM("x")`, `OK("x")` or `INSUFFICIENT_DATA("x")`: true when the alarm `reference`
    /// names is in `state`.
    InState {
        /// The alarm name or ARN the function names.
        reference: String,
        /// The `StateValue` the function tests for.
        state: String,
    },
    /// `NOT <rule>`.
    Not(Box<AlarmRule>),
    /// `<rule> AND <rule>`.
    And(Box<AlarmRule>, Box<AlarmRule>),
    /// `<rule> OR <rule>`.
    Or(Box<AlarmRule>, Box<AlarmRule>),
    /// `AT_LEAST(<count>, <state>, (<alarm>, <alarm>, …))`: true when at least `count` of
    /// `rules` are.
    AtLeast {
        /// How many of the rules have to hold.
        count: usize,
        /// The rules counted, one per alarm the quantifier lists, in that order.
        rules: Vec<AlarmRule>,
    },
}

impl AlarmRule {
    /// Evaluate this rule, reading each referenced alarm's current `StateValue` through
    /// `state_of`.
    ///
    /// An alarm the store does not hold is in no state, so every function over it is false:
    /// the rule still has an outcome, which is what lets a composite alarm keep evaluating
    /// when a child has been deleted.
    pub fn evaluate(&self, state_of: &impl Fn(&str) -> Option<String>) -> bool {
        match self {
            Self::Literal(value) => *value,
            Self::InState { reference, state } => {
                state_of(reference).as_deref() == Some(state.as_str())
            }
            Self::Not(inner) => !inner.evaluate(state_of),
            Self::And(left, right) => left.evaluate(state_of) && right.evaluate(state_of),
            Self::Or(left, right) => left.evaluate(state_of) || right.evaluate(state_of),
            Self::AtLeast { count, rules } => {
                rules.iter().filter(|rule| rule.evaluate(state_of)).count() >= *count
            }
        }
    }

    /// Every alarm reference this rule carries, in the order the rule names them, without
    /// repeats.
    pub fn references(&self) -> Vec<String> {
        let mut references = Vec::new();
        let mut seen = HashSet::new();
        self.collect_references(&mut references, &mut seen);
        references
    }

    /// How many nodes this rule carries — what evaluating it once costs.
    ///
    /// Bounded by the node count the parser accepted, which is what bounds this walk as it
    /// bounds [`Self::evaluate`] and [`Self::references`].
    pub fn node_count(&self) -> usize {
        match self {
            Self::Literal(_) | Self::InState { .. } => 1,
            Self::Not(inner) => 1 + inner.node_count(),
            Self::And(left, right) | Self::Or(left, right) => {
                1 + left.node_count() + right.node_count()
            }
            Self::AtLeast { rules, .. } => {
                1 + rules.iter().map(Self::node_count).sum::<usize>()
            }
        }
    }

    /// Collect this rule's references in order, using `seen` to skip repeats — a SET, so the
    /// walk costs one step per node rather than one scan of everything collected so far.
    pub(super) fn collect_references(&self, into: &mut Vec<String>, seen: &mut HashSet<String>) {
        match self {
            Self::Literal(_) => {}
            Self::InState { reference, .. } => {
                if seen.insert(reference.clone()) {
                    into.push(reference.clone());
                }
            }
            Self::Not(inner) => inner.collect_references(into, seen),
            Self::And(left, right) | Self::Or(left, right) => {
                left.collect_references(into, seen);
                right.collect_references(into, seen);
            }
            Self::AtLeast { rules, .. } => {
                for rule in rules {
                    rule.collect_references(into, seen);
                }
            }
        }
    }
}

/// The alarm NAME a rule reference names.
///
/// "You can use either alarm names or ARNs to reference the other alarms that are to be
/// evaluated." (`PutCompositeAlarmInput$AlarmRule`) — an alarm ARN's resource part is
/// `alarm:<name>` (see [`alarm_arn`]), so both forms resolve to the name the store keys on.
pub fn alarm_rule_reference_name(reference: &str) -> &str {
    if reference.starts_with("arn:") {
        if let Some((_, name)) = reference.rsplit_once(":alarm:") {
            return name;
        }
    }
    reference
}

/// The alarm names one rule references — its children — resolved from whatever form the rule
/// used, in the order the rule names them and without repeats.
pub fn alarm_rule_child_names(rule: &AlarmRule) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for reference in rule.references() {
        let name = alarm_rule_reference_name(&reference).to_string();
        if seen.insert(name.clone()) {
            names.push(name);
        }
    }
    names
}

/// A rule this parser cannot read, and why. The caller answers it as a refusal naming the
/// member, so the text is built from the request rather than fixed.
#[derive(Debug, Clone)]
pub struct AlarmRuleError {
    /// What was expected, and where in the rule.
    pub message: String,
}

/// The tokens a rule may carry where a TERM is expected, as CloudWatch lists them in the
/// diagnosis of a rule it could not parse: the open parenthesis and `NOT` that start a
/// grouped or negated term, the `AT_LEAST` quantifier, the two boolean literals, and the
/// three state functions. The list is the service's own, reproduced as it words it.
pub(super) const RULE_TERM_TOKENS: &str =
    "'(', 'NOT', AT_LEAST, TRUE or FALSE, ALARM, OK, or INSUFFICIENT_DATA";

/// How CloudWatch states a rule it will not evaluate because of how MUCH of the language it
/// carries, rather than because of a token in it ([`RuleParser::too_complex`]).
///
/// Wholly fixed text, carrying no bound and no position: the rule as a whole is what the service
/// answers about.
pub(super) const RULE_TOO_COMPLEX: &str = "Rule expression is too complex and cannot be supported";

/// How the diagnosis names the position where a rule simply STOPS: the end-of-input marker,
/// which is the token CloudWatch reports for a rule that ends before it is complete — a
/// missing closing parenthesis is the recorded case.
pub(super) const END_OF_RULE: &str = "<EOF>";

/// One diagnosis in the envelope CloudWatch carries an `AlarmRule` refusal in, so a client
/// that classifies a refusal by its message can tell a rule it could not parse from the two
/// other refusals the same operation answers with the same error code.
pub(super) fn alarm_rule_diagnosis(diagnosis: &str) -> String {
    format!("Error in AlarmRule [{diagnosis}]")
}

impl std::fmt::Display for AlarmRuleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// Parse a composite alarm's `AlarmRule`, within the three bounds this module states.
pub fn parse_alarm_rule(rule: &str) -> Result<AlarmRule, AlarmRuleError> {
    if rule.len() > MAX_ALARM_RULE_LEN {
        return Err(AlarmRuleError {
            message: format!(
                "AlarmRule must not be longer than {MAX_ALARM_RULE_LEN} characters"
            ),
        });
    }
    let mut parser = RuleParser {
        text: rule,
        at: 0,
        depth: 0,
        nodes: 0,
    };
    let parsed = parser.parse_or()?;
    parser.skip_spaces();
    if !parser.rest().is_empty() {
        return Err(parser.syntax_error());
    }
    Ok(parsed)
}

/// A recursive-descent parser over one rule's text, tracking the byte offset it has reached
/// so a refusal can say WHERE the rule stopped making sense.
pub(super) struct RuleParser<'a> {
    pub(super) text: &'a str,
    pub(super) at: usize,
    /// How many levels the parse has descended at this point, bounded by
    /// [`MAX_RULE_NESTING_DEPTH`].
    pub(super) depth: usize,
    /// How many nodes the parse has built, bounded by [`MAX_RULE_NODES`].
    pub(super) nodes: usize,
}

impl<'a> RuleParser<'a> {
    /// The text this parser has not consumed yet.
    pub(super) fn rest(&self) -> &'a str {
        self.text.get(self.at..).unwrap_or_default()
    }

    /// Advance past any whitespace.
    pub(super) fn skip_spaces(&mut self) {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start().len();
    }

    /// Consume `ch` when it is the next non-whitespace character.
    pub(super) fn take(&mut self, ch: char) -> bool {
        self.skip_spaces();
        if self.rest().starts_with(ch) {
            self.at += ch.len_utf8();
            true
        } else {
            false
        }
    }

    /// Consume `word` when the next non-whitespace text is that word — spelled exactly as the
    /// language spells it, and only as a whole word, so `OK` never matches the start of an
    /// alarm name.
    ///
    /// The spelling is EXACT because the rule language's tokens are the upper-case words the
    /// member's own documentation writes them as ("You can use operators (AND, OR and NOT)",
    /// `ALARM("<alarm-name>")`, `OK(…)`, `INSUFFICIENT_DATA(…)`, `TRUE`, `FALSE` —
    /// `smithy_query(query="doc",shape="PutCompositeAlarmInput",member="AlarmRule")`): a word
    /// in another case is no token of the language, and the rule carrying it is diagnosed at
    /// that word ([`Self::unsupported_term`]) rather than read as the function it resembles.
    pub(super) fn take_word(&mut self, word: &str) -> bool {
        self.skip_spaces();
        let rest = self.rest();
        let Some(head) = rest.get(..word.len()) else {
            return false;
        };
        if head != word {
            return false;
        }
        if rest[word.len()..].starts_with(|ch: char| ch.is_alphanumeric() || ch == '_') {
            return false;
        }
        self.at += word.len();
        true
    }

    /// The refusal of a rule this service will not evaluate because of how MUCH of the language
    /// it carries: the nesting it descends through, or the functions and operators it is built
    /// from.
    ///
    /// One diagnosis for both, in the envelope every `AlarmRule` refusal is carried in: a rule
    /// past either bound is one the service does not evaluate at all, which is what CloudWatch
    /// answers for a rule it finds too complex to support — so the sentence names neither bound
    /// nor a position, both being properties of the rule as a whole rather than of a token in it.
    pub(super) fn too_complex(&self) -> AlarmRuleError {
        AlarmRuleError {
            message: alarm_rule_diagnosis(RULE_TOO_COMPLEX),
        }
    }

    /// The refusal of a rule whose TEXT the parse could not continue through, in the envelope
    /// CloudWatch carries an `AlarmRule` refusal in.
    ///
    /// One diagnosis for every syntax failure: the offending TOKEN and WHERE in the rule it
    /// sits ([`Self::diagnosed_token`], [`Self::at_char`]) — which is what tells a client it
    /// mistyped the expression rather than referenced an alarm that does not exist. Both parts
    /// are read off the rule the caller submitted, and a rule that simply ENDS before it is
    /// complete is diagnosed at the end-of-input marker ([`END_OF_RULE`]), which is the token
    /// there is to name at that position.
    pub(super) fn syntax_error(&self) -> AlarmRuleError {
        AlarmRuleError {
            message: alarm_rule_diagnosis(&format!(
                "Unsupported token '{}' at char {}",
                self.diagnosed_token(),
                self.at_char()
            )),
        }
    }

    /// The offset the diagnosis states: the position the parse reached, in CHARACTERS from the
    /// start of the rule, which is the position a client counts to in the string it sent.
    fn at_char(&self) -> usize {
        self.text
            .get(..self.at)
            .unwrap_or_default()
            .chars()
            .count()
    }

    /// The token the diagnosis names at that position: the one the rule carries there
    /// ([`Self::token_here`]), or the end-of-input marker where the rule carries none because
    /// it has ended.
    fn diagnosed_token(&self) -> &'a str {
        let token = self.token_here();
        if token.is_empty() {
            END_OF_RULE
        } else {
            token
        }
    }

    /// The refusal for a token sitting where the rule can only carry a TERM.
    ///
    /// The same diagnosis every other syntax failure carries ([`Self::syntax_error`]), with the
    /// tokens that position admits added ([`RULE_TERM_TOKENS`]): this is the one position whose
    /// admissible set a recording of this service words, so it is the one whose diagnosis
    /// states a set — including where the rule has ENDED at that position, which names the
    /// end-of-input marker as the token there is to name and still owes a term.
    pub(super) fn unsupported_term(&self) -> AlarmRuleError {
        AlarmRuleError {
            message: alarm_rule_diagnosis(&format!(
                "Unsupported token '{}' at char {}, must be: {RULE_TERM_TOKENS}",
                self.diagnosed_token(),
                self.at_char()
            )),
        }
    }

    /// The token the rule carries at the position this parse reached: the whole WORD where the
    /// text continues with one (`AND`, a misspelled function), otherwise the single character
    /// there (a stray operator or bracket), and nothing at all at the end of the rule — where
    /// the rule simply stops before the term it owes.
    pub(super) fn token_here(&self) -> &'a str {
        let rest = self.rest();
        let Some(first) = rest.chars().next() else {
            return "";
        };
        if first.is_alphanumeric() || first == '_' {
            let end = rest
                .find(|ch: char| !(ch.is_alphanumeric() || ch == '_'))
                .unwrap_or(rest.len());
            &rest[..end]
        } else {
            &rest[..first.len_utf8()]
        }
    }

    /// Enter one more level of nesting, refusing a rule that nests past
    /// [`MAX_RULE_NESTING_DEPTH`]. Called at the only two sites the parse recurses from, so
    /// the recursion can never grow with the request past the bound.
    pub(super) fn descend(&mut self) -> Result<(), AlarmRuleError> {
        self.depth += 1;
        if self.depth > MAX_RULE_NESTING_DEPTH {
            return Err(self.too_complex());
        }
        Ok(())
    }

    /// Leave one level of nesting.
    pub(super) fn ascend(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    /// Account for one more node of the tree, refusing a rule carrying more than
    /// [`MAX_RULE_NODES`] of them — which is what bounds the DEPTH of every later walk of
    /// the tree.
    pub(super) fn node(&mut self, node: AlarmRule) -> Result<AlarmRule, AlarmRuleError> {
        self.nodes += 1;
        if self.nodes > MAX_RULE_NODES {
            return Err(self.too_complex());
        }
        Ok(node)
    }

    pub(super) fn parse_or(&mut self) -> Result<AlarmRule, AlarmRuleError> {
        let mut left = self.parse_and()?;
        while self.take_word("OR") {
            let right = self.parse_and()?;
            left = self.node(AlarmRule::Or(Box::new(left), Box::new(right)))?;
        }
        Ok(left)
    }

    pub(super) fn parse_and(&mut self) -> Result<AlarmRule, AlarmRuleError> {
        let mut left = self.parse_unary()?;
        while self.take_word("AND") {
            let right = self.parse_unary()?;
            left = self.node(AlarmRule::And(Box::new(left), Box::new(right)))?;
        }
        Ok(left)
    }

    pub(super) fn parse_unary(&mut self) -> Result<AlarmRule, AlarmRuleError> {
        if self.take_word("NOT") {
            self.descend()?;
            let inner = self.parse_unary()?;
            self.ascend();
            return self.node(AlarmRule::Not(Box::new(inner)));
        }
        self.parse_primary()
    }

    pub(super) fn parse_primary(&mut self) -> Result<AlarmRule, AlarmRuleError> {
        if self.take('(') {
            self.descend()?;
            let inner = self.parse_or()?;
            self.ascend();
            if !self.take(')') {
                return Err(self.syntax_error());
            }
            return Ok(inner);
        }
        if self.take_word("TRUE") {
            return self.node(AlarmRule::Literal(true));
        }
        if self.take_word("FALSE") {
            return self.node(AlarmRule::Literal(false));
        }
        for state in RULE_STATE_FUNCTIONS {
            if self.take_word(state) {
                let reference = self.parse_reference()?;
                return self.node(AlarmRule::InState {
                    reference,
                    state: state.to_string(),
                });
            }
        }
        if self.take_word(AT_LEAST_FUNCTION) {
            return self.parse_at_least();
        }
        // Nothing here starts a term, so the rule is diagnosed at the token sitting where one
        // was owed — or at the end-of-input marker when the rule has simply ended.
        Err(self.unsupported_term())
    }

    /// The quantifier's arguments, after its name has been consumed: `(<count>, <state>,
    /// (<alarm>, <alarm>, …))`.
    ///
    /// How many of the alarms have to be in one state, which state that is, and — as a group of
    /// its own — the alarms counted, each named the way every other reference of this language is,
    /// by name or by ARN and with or without double quotes. The parsed node is the quantifier over
    /// one `InState` test per alarm, so the alarms it lists are references of the rule that
    /// carries it and are evaluated by the same reading of an alarm's state as every other
    /// function.
    fn parse_at_least(&mut self) -> Result<AlarmRule, AlarmRuleError> {
        if !self.take('(') {
            return Err(self.syntax_error());
        }
        let count = self.parse_count()?;
        let state = self.parse_quantified_state()?;
        if !self.take('(') {
            return Err(self.syntax_error());
        }
        let mut rules = Vec::new();
        loop {
            let reference = self.parse_quantified_reference()?;
            rules.push(self.node(AlarmRule::InState {
                reference,
                state: state.to_string(),
            })?);
            if !self.take(',') {
                break;
            }
        }
        // The group of alarms closes first, then the quantifier itself.
        if !self.take(')') || !self.take(')') {
            return Err(self.syntax_error());
        }
        self.node(AlarmRule::AtLeast { count, rules })
    }

    /// The non-negative whole number the quantifier opens with, and the separator after it.
    fn parse_count(&mut self) -> Result<usize, AlarmRuleError> {
        self.skip_spaces();
        let rest = self.rest();
        let digits = rest
            .find(|character: char| !character.is_ascii_digit())
            .unwrap_or(rest.len());
        let Ok(count) = rest[..digits].parse::<usize>() else {
            return Err(self.unsupported_term());
        };
        self.at += digits;
        if !self.take(',') {
            return Err(self.syntax_error());
        }
        Ok(count)
    }

    /// The state the quantifier counts alarms in, and the separator after it: one of the same
    /// three states the state FUNCTIONS test for ([`RULE_STATE_FUNCTIONS`]), named here without a
    /// reference of its own because the alarms follow it.
    fn parse_quantified_state(&mut self) -> Result<&'static str, AlarmRuleError> {
        let Some(state) = RULE_STATE_FUNCTIONS
            .into_iter()
            .find(|state| self.take_word(state))
        else {
            return Err(self.unsupported_term());
        };
        if !self.take(',') {
            return Err(self.syntax_error());
        }
        Ok(state)
    }

    /// One alarm of the quantifier's list: a quoted name, or everything up to the separator that
    /// ends it — the same two forms a state function's reference takes, since "Alarm names
    /// specified in `AlarmRule` can be surrounded with double-quotes (\"), but do not have to be".
    fn parse_quantified_reference(&mut self) -> Result<String, AlarmRuleError> {
        self.skip_spaces();
        if self.take('"') {
            let rest = self.rest();
            let Some(end) = rest.find('"') else {
                return Err(self.syntax_error());
            };
            let name = rest[..end].to_string();
            self.at += end + 1;
            if name.is_empty() {
                return Err(self.syntax_error());
            }
            return Ok(name);
        }
        let rest = self.rest();
        let end = rest.find([',', ')']).unwrap_or(rest.len());
        let name = rest[..end].trim_end().to_string();
        if name.is_empty() {
            return Err(self.unsupported_term());
        }
        self.at += end;
        Ok(name)
    }

    /// The alarm a state function names: `("x")` or `(x)`, since a name "can be surrounded
    /// with double-quotes (\"), but do not have to be".
    pub(super) fn parse_reference(&mut self) -> Result<String, AlarmRuleError> {
        if !self.take('(') {
            return Err(self.syntax_error());
        }
        self.skip_spaces();
        let reference = if self.take('"') {
            let rest = self.rest();
            let Some(end) = rest.find('"') else {
                return Err(self.syntax_error());
            };
            let name = rest[..end].to_string();
            self.at += end + 1;
            name
        } else {
            let rest = self.rest();
            let Some(end) = rest.find(')') else {
                return Err(self.syntax_error());
            };
            let name = rest[..end].trim_end().to_string();
            self.at += end;
            name
        };
        if !self.take(')') {
            return Err(self.syntax_error());
        }
        if reference.is_empty() {
            return Err(self.syntax_error());
        }
        Ok(reference)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the quantifier holds exactly when AT LEAST its count of the rules it lists do, so
    /// the rows span every count from none to one past the number of rules listed, against a
    /// fixed set of states.
    #[test]
    fn the_quantifier_counts_the_rules_that_hold() {
        let rule = |count: usize| AlarmRule::AtLeast {
            count,
            rules: vec![
                AlarmRule::InState {
                    reference: "a".to_string(),
                    state: ALARM_STATE_ALARM.to_string(),
                },
                AlarmRule::InState {
                    reference: "b".to_string(),
                    state: ALARM_STATE_ALARM.to_string(),
                },
                AlarmRule::InState {
                    reference: "c".to_string(),
                    state: ALARM_STATE_ALARM.to_string(),
                },
            ],
        };
        // Two of the three alarms hold.
        let state_of = |name: &str| match name {
            "a" | "b" => Some(ALARM_STATE_ALARM.to_string()),
            "c" => Some(ALARM_STATE_OK.to_string()),
            _ => None,
        };
        for (count, expected) in [(0, true), (1, true), (2, true), (3, false), (4, false)] {
            let held = rule(count).evaluate(&state_of);
            assert_eq!(
                held, expected,
                "case {count}: two of three alarms hold, so AT_LEAST({count}, …) is {expected}, \
                 got {held}"
            );
        }
        // Every alarm it lists is a child of the rule, whatever the count, and the walk that
        // counts the tree's nodes counts the quantifier and the rules under it.
        assert_eq!(
            rule(2).references(),
            vec!["a".to_string(), "b".to_string(), "c".to_string()],
            "the quantifier's rules are references of the rule that carries it"
        );
        assert_eq!(
            rule(2).node_count(),
            4,
            "the quantifier counts as one node above the rules it lists"
        );
    }

    /// RULE: the quantifier is a TERM of the language, so it parses wherever one belongs and
    /// nests like any other.
    #[test]
    fn the_quantifier_parses_where_a_term_belongs() {
        for (case, rule) in [
            ("one alarm", "AT_LEAST(1, ALARM, (\"a\"))"),
            ("several alarms", "AT_LEAST(2, ALARM, (\"a\", \"b\", \"c\"))"),
            ("another state", "AT_LEAST(1, INSUFFICIENT_DATA, (\"a\", \"b\"))"),
            ("unquoted names", "AT_LEAST(1, OK, (a, b))"),
            (
                "an alarm named by its ARN",
                "AT_LEAST(1, ALARM, (arn:aws:cloudwatch:us-east-1:000000000000:alarm:a))",
            ),
            (
                "spaces around the arguments",
                "AT_LEAST( 2 , ALARM , ( \"a\" , \"b\" ) )",
            ),
            (
                "a quantifier inside a bigger rule",
                "NOT AT_LEAST(1, ALARM, (\"a\")) OR TRUE",
            ),
            (
                "a quantifier in a group",
                "(AT_LEAST(1, ALARM, (\"a\")) AND OK(\"b\"))",
            ),
        ] {
            assert!(
                parse_alarm_rule(rule).is_ok(),
                "case {case:?}: expected {rule:?} to parse, got {:?}",
                parse_alarm_rule(rule).err()
            );
        }
        // And a quantifier the language cannot read is diagnosed rather than accepted: a count
        // that is no whole number, a state that is no state, a missing separator, no group of
        // alarms, no alarm at all, and the name of the quantifier mis-cased.
        for (case, rule) in [
            ("a count that is no number", "AT_LEAST(two, ALARM, (\"a\"))"),
            ("a state that is no state", "AT_LEAST(1, BREACHING, (\"a\"))"),
            ("no separator after the count", "AT_LEAST(2 ALARM, (\"a\"))"),
            ("no group of alarms", "AT_LEAST(1, ALARM, \"a\")"),
            ("no alarm to count", "AT_LEAST(1, ALARM, ())"),
            ("the name in another case", "at_least(1, ALARM, (\"a\"))"),
        ] {
            assert!(
                parse_alarm_rule(rule).is_err(),
                "case {case:?}: expected {rule:?} to be refused, got {:?}",
                parse_alarm_rule(rule).ok()
            );
        }
        // The alarms it lists are the rule's references, whichever form named them.
        let parsed = parse_alarm_rule("AT_LEAST(2, ALARM, (\"a\", b))")
            .expect("the quantifier parses");
        assert_eq!(
            parsed.references(),
            vec!["a".to_string(), "b".to_string()],
            "expected both alarms as references, got {:?}",
            parsed.references()
        );
    }
}
