// SPDX-License-Identifier: CC0-1.0

//! The EXPRESSIONS a pipelined query carries: what a `filter` (Logs Insights QL) or `where`
//! (PPL) command selects records by, what a `stats` command aggregates over, and what a
//! `sort` command orders by.
//!
//! An expression is TOKENIZED and PARSED into a tree once per stage and then evaluated once
//! per record, so the query string is read once however many events the query reads, and a
//! regular expression it carries is compiled once rather than per event.
//!
//! What the grammar covers is what the query languages' own expressions are written with:
//! the boolean operators (`and`, `or`, `not`, and their `&&`/`||`/`!` spellings), the six
//! comparisons, membership (`in [..]`), the text matches (`like`, `not like`, `=~`), the four
//! arithmetic operators and the remainder, bracketed grouping, and calls — the aggregate
//! functions a `stats` command names and the scalar functions an expression may use
//! ([`SCALAR_FUNCTIONS`]).
//!
//! The JSON a `jsonParse` reads is read by `serde_json` and by nothing else here: what this
//! module adds is a REWRITE of the two relaxations the service is recorded admitting, a
//! single-quoted string and a comma after the last member ([`relaxed_json`]), and no admit or
//! refuse decision of its own. A JSON5 reader cannot stand in for it: JSON5 admits those two
//! and a good deal besides — an unquoted key among them — which the recording shows this
//! service refusing, so it would answer a value where the service answers none.
//!
//! WHAT BOUNDS IT: the query string is `@length(0..10000)` (`QueryString`), the parse is a
//! single pass over its tokens with no backtracking, the tree it builds is bounded in DEPTH
//! by [`super::MAX_EXPRESSION_DEPTH`] and in NODE COUNT by [`super::MAX_EXPRESSION_NODES`] —
//! both, because a flat chain of same-precedence operators grows a tree without nesting one,
//! and that tree is walked recursively per record and dropped recursively at the end of the
//! stage. Every evaluation spends a step of the run's [`super::Budget`], so the stages, the
//! records and the nodes cannot multiply out past it, and a regular expression inside the
//! query is compiled once under an explicit size limit ([`MAX_COMPILED_REGEX_BYTES`]).

use super::{Budget, Record};

/// The scalar functions an expression calls, and what each one computes over one record.
mod scalar;

pub use scalar::SCALAR_FUNCTIONS;

/// One value an expression evaluates to.
///
/// A record's fields are text, so text is what most expressions produce; a comparison or an
/// arithmetic operator reads a NUMBER out of that text where one is written there
/// ([`number_of`]), which is how `filter duration > 500` compares a parsed field against a
/// number.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A field the record does not carry, or a function with nothing to answer.
    Null,
    /// Text.
    Text(String),
    /// A number.
    Number(f64),
    /// A truth value, which is what a comparison answers.
    Bool(bool),
}

impl Value {
    /// This value as the text a result field would carry.
    ///
    /// A TRUTH VALUE is written as the one or the zero it is: a result field is text
    /// (`ResultField$value`), and the number a predicate of the query language answers is how
    /// a row carries one.
    pub fn rendered(&self) -> String {
        match self {
            Self::Null => String::new(),
            Self::Text(text) => text.clone(),
            Self::Number(number) => render_number(*number),
            Self::Bool(flag) => render_number(f64::from(u8::from(*flag))),
        }
    }

    /// The number this value is, if it is one: a number, text that is written as one, or a
    /// TRUTH VALUE, which is the one or the zero it renders as ([`Self::rendered`]).
    ///
    /// A predicate of the query language answers a number, so what it answers is computed with
    /// wherever a number is: `sum(ispresent(field))` totals the ones and zeros of the group the
    /// way a row carries them, and an arithmetic operator over a predicate reads the same value.
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Number(number) => Some(*number),
            Self::Text(text) => number_of(text),
            Self::Bool(flag) => Some(f64::from(u8::from(*flag))),
            Self::Null => None,
        }
    }

    /// Whether this value selects a record: a truth value is itself, a number is true when it
    /// is not zero, text is true when it is not empty, and a missing field is false.
    pub fn truthy(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Text(text) => !text.is_empty(),
            Self::Number(number) => *number != 0.0,
            Self::Bool(flag) => *flag,
        }
    }
}

/// How a number is rendered into a result field: as an integer when it is one, so a count or
/// a sum of whole numbers reads as a whole number rather than as a float.
pub fn render_number(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        format!("{:.0}", number)
    } else {
        format!("{number}")
    }
}

/// The number `text` is written as, if it is written as one.
pub fn number_of(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed.parse::<f64>().ok().filter(|number: &f64| number.is_finite())
}

/// SEVERAL of a group's values as the ONE value a result field carries: the values in the order
/// they are given, written out one after another.
///
/// A result field is a string (`ResultField$value`), so an aggregate that answers a COLLECTION of
/// the group's values answers it as those values written out — each as the text the record carried
/// it as, which is what every value of a result is, separated by the comma and blank that
/// separate the members of a list. A collection holding nothing is no value at all, so a group
/// that supplied none reports no cell for it, the rule every other aggregate over nothing follows.
fn rendered_values<'a>(values: impl Iterator<Item = &'a str>) -> Value {
    let collected: Vec<&str> = values.collect();
    if collected.is_empty() {
        return Value::Null;
    }
    Value::Text(collected.join(COLLECTED_VALUE_SEPARATOR))
}

/// What stands between two values of a collection a result field carries ([`rendered_values`]).
const COLLECTED_VALUE_SEPARATOR: &str = ", ";

/// How large a compiled expression a query string's regular expression may build. THE
/// EMULATOR'S OWN BOUND, the same one the query compiler holds a `parse` pattern to.
const MAX_COMPILED_REGEX_BYTES: usize = 1 << 20;

/// A parsed expression.
#[derive(Debug, Clone)]
pub enum Expr {
    /// The value of one field of the record.
    Field(String),
    /// A literal written in the query string.
    Literal(Value),
    /// A regular-expression literal, compiled once when the stage was parsed.
    Pattern(::regex::Regex),
    /// One operand under a prefix operator.
    Unary {
        /// The operator.
        op: UnaryOp,
        /// What it applies to.
        expr: Box<Expr>,
    },
    /// Two operands under an infix operator.
    Binary {
        /// The operator.
        op: BinaryOp,
        /// Its left operand.
        left: Box<Expr>,
        /// Its right operand.
        right: Box<Expr>,
    },
    /// Membership in a list written in the query string.
    In {
        /// What is looked for.
        expr: Box<Expr>,
        /// Where it is looked for.
        list: Vec<Expr>,
        /// Whether the test is `not in`.
        negated: bool,
    },
    /// A call: an aggregate function of a `stats` command, or a scalar function.
    Call {
        /// The function's name, lowercased.
        name: String,
        /// Its arguments, in the order written.
        args: Vec<Expr>,
        /// Whether it was written `f(*)`, which is how `count` counts records.
        wildcard: bool,
    },
}

/// A prefix operator of the grammar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    /// `not`, `!`.
    Not,
    /// Arithmetic negation.
    Negate,
}

/// An infix operator of the grammar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    /// `and`, `&&`.
    And,
    /// `or`, `||`.
    Or,
    /// `=`, `==`.
    Equal,
    /// `!=`, `<>`.
    NotEqual,
    /// `<`.
    Less,
    /// `<=`.
    LessOrEqual,
    /// `>`.
    Greater,
    /// `>=`.
    GreaterOrEqual,
    /// `like`.
    Like,
    /// `not like`.
    NotLike,
    /// `=~`, which matches a regular expression.
    Matches,
    /// `+`.
    Add,
    /// `-`.
    Subtract,
    /// `*`.
    Multiply,
    /// `/`.
    Divide,
    /// `%`.
    Modulo,
}

/// The function that reads the JSON text of its one argument as a STRUCTURE: "jsonParse —
/// parses a JSON string into an addressable structure". Lowercased, the way a call's name is
/// matched.
///
/// What it evaluates to is that structure written back as JSON, which is what makes it a value
/// a record can carry; the members INSIDE it are reached by the paths the stage that defines a
/// field from such a call puts on the record ([`super::pipeline`]).
pub const JSON_PARSE: &str = "jsonparse";

/// The function that writes its one argument back as JSON TEXT — the reading [`JSON_PARSE`]
/// does, undone. Lowercased, the way a call's name is matched.
///
/// A record's fields are text, so the structure a parse produced is carried as the JSON that
/// structure is ([`super::discovery::rendered_json`]); this writes any value as the JSON it
/// stands for, which is how a query shows what a parse made of a field.
pub const JSON_STRINGIFY: &str = "jsonstringify";

/// The function that replaces every match of a REGULAR EXPRESSION in its first argument, as
/// opposed to the literal text `replace` looks for. Lowercased, the way a call's name is
/// matched.
pub const REGEX_REPLACE: &str = "regexreplace";

/// Which argument of a [`REGEX_REPLACE`] call carries the pattern: the one between the subject
/// it is matched in and the text every match is replaced by.
pub const REGEX_REPLACE_PATTERN_OPERAND: usize = 1;

/// The functions that group records into spans of time rather than computing a value, which
/// a `stats` command's `by` clause names and the caller of this module reads
/// ([`super::pipeline`]).
pub const GROUPING_FUNCTIONS: [&str; 2] = ["bin", "span"];

/// What a SPAN call names: the timestamp field it is taken over, and the period it buckets by.
///
/// A span is written with its period alone (`bin(5m)`) or with the field it is taken over and
/// then the period (`span(@timestamp, 1m)`), so the PERIOD is whichever argument is written as
/// one ([`period`]) and the field is whichever one names a field — the event's own instant for a
/// call that names none. `None` for a call no argument of which is a period, which names no span
/// to bucket by.
///
/// ONE reading serves the `stats` command that groups by a span and an expression that computes
/// one over a single record, so the two cannot read the same call differently.
pub fn span_arguments(args: &[Expr]) -> Option<(String, Period)> {
    let span = args
        .iter()
        .filter_map(|argument| match argument {
            Expr::Literal(value) => period(&value.rendered()),
            Expr::Field(field) => period(field),
            _ => None,
        })
        .next_back()?;
    let field = args
        .iter()
        .find_map(|argument| match argument {
            Expr::Field(field) if period(field).is_none() => Some(field.clone()),
            _ => None,
        })
        .unwrap_or_else(|| super::FIELD_TIMESTAMP.to_string());
    Some((field, span))
}

/// The bucket of `span` that `record` falls in, read off its `field`: the start of that bucket,
/// in epoch milliseconds ([`Period::floor`]).
///
/// `None` for a record whose field is absent or carries text that is no instant — such a record
/// has no instant to bucket, so it falls in no span rather than in the one the epoch stands at —
/// and for a period that buckets nothing.
pub fn span_bucket(record: &Record, field: &str, span: Period) -> Option<i64> {
    let instant = record.get(field).and_then(super::parse_timestamp)?;
    span.floor(instant)
}

/// Whether `name` is a function this service can run: a scalar function, an aggregate or a
/// grouping function.
///
/// A call to anything else is refused where it is PARSED, so a query naming a function of the
/// language this service has not implemented is reported as the `Failed` status of an
/// execution that produced nothing — never as a result computed without it.
fn is_known_function(name: &str) -> bool {
    let lowercased = name.to_lowercase();
    SCALAR_FUNCTIONS.contains(&lowercased.as_str())
        || GROUPING_FUNCTIONS.contains(&lowercased.as_str())
        || AggregateFunction::parse(&lowercased).is_some()
}

/// Parse `text` as one expression, or say why it is not one.
pub fn parse(text: &str) -> Result<Expr, String> {
    let tokens = tokenize(text)?;
    let mut parser = Parser {
        tokens,
        at: 0,
        nodes: 0,
    };
    let expression = parser.expression(0)?;
    if parser.at < parser.tokens.len() {
        return Err(format!(
            "the expression carries {} after its end",
            parser.tokens[parser.at].text()
        ));
    }
    Ok(expression)
}

/// Evaluate `expression` against `record`, spending `budget` as it goes.
///
/// A run that is over budget evaluates to nothing: every expression of every later record
/// answers [`Value::Null`], and the caller reports the run as the failure the budget records
/// ([`Budget::reason`]) rather than reporting rows it stopped computing half way through.
pub fn evaluate(expression: &Expr, record: &Record, budget: &Budget) -> Value {
    if !budget.step() {
        return Value::Null;
    }
    match expression {
        Expr::Field(name) => record
            .get(name)
            .map_or(Value::Null, |value| Value::Text(value.to_string())),
        Expr::Literal(value) => value.clone(),
        // A regular expression standing on its own is text; it is a MATCH only as the right
        // operand of one of the match operators, which read it as the pattern it is.
        Expr::Pattern(pattern) => Value::Text(pattern.as_str().to_string()),
        Expr::Unary { op, expr } => {
            let value = evaluate(expr, record, budget);
            match op {
                UnaryOp::Not => Value::Bool(!value.truthy()),
                UnaryOp::Negate => value.number().map_or(Value::Null, |number| {
                    Value::Number(-number)
                }),
            }
        }
        Expr::Binary { op, left, right } => binary(*op, left, right, record, budget),
        Expr::In {
            expr,
            list,
            negated,
        } => {
            let value = evaluate(expr, record, budget);
            let found = list.iter().any(|item| {
                compare(&value, &evaluate(item, record, budget)) == Some(std::cmp::Ordering::Equal)
            });
            Value::Bool(found != *negated)
        }
        Expr::Call {
            name,
            args,
            wildcard,
        } => scalar::call(name, args, *wildcard, record, budget),
    }
}

/// Evaluate one infix operator. `and` and `or` are evaluated lazily, so the right operand of
/// a decided boolean is never evaluated.
fn binary(op: BinaryOp, left: &Expr, right: &Expr, record: &Record, budget: &Budget) -> Value {
    match op {
        BinaryOp::And => {
            if !evaluate(left, record, budget).truthy() {
                return Value::Bool(false);
            }
            Value::Bool(evaluate(right, record, budget).truthy())
        }
        BinaryOp::Or => {
            if evaluate(left, record, budget).truthy() {
                return Value::Bool(true);
            }
            Value::Bool(evaluate(right, record, budget).truthy())
        }
        BinaryOp::Like | BinaryOp::NotLike | BinaryOp::Matches => {
            let subject = evaluate(left, record, budget).rendered();
            let matched = match right {
                // `like /re/` and `=~ /re/` match the expression; `like "text"` is the
                // substring test that command documents.
                Expr::Pattern(pattern) => pattern.is_match(&subject),
                other => subject.contains(evaluate(other, record, budget).rendered().as_str()),
            };
            Value::Bool(matched != matches!(op, BinaryOp::NotLike))
        }
        BinaryOp::Equal
        | BinaryOp::NotEqual
        | BinaryOp::Less
        | BinaryOp::LessOrEqual
        | BinaryOp::Greater
        | BinaryOp::GreaterOrEqual => {
            let ordering = compare(
                &evaluate(left, record, budget),
                &evaluate(right, record, budget),
            );
            let Some(ordering) = ordering else {
                // Nothing to compare — a field the record does not carry — so the comparison
                // selects nothing, except as an inequality, which two incomparable values
                // satisfy.
                return Value::Bool(matches!(op, BinaryOp::NotEqual));
            };
            use std::cmp::Ordering;
            Value::Bool(match op {
                BinaryOp::Equal => ordering == Ordering::Equal,
                BinaryOp::NotEqual => ordering != Ordering::Equal,
                BinaryOp::Less => ordering == Ordering::Less,
                BinaryOp::LessOrEqual => ordering != Ordering::Greater,
                BinaryOp::Greater => ordering == Ordering::Greater,
                _ => ordering != Ordering::Less,
            })
        }
        BinaryOp::Add
        | BinaryOp::Subtract
        | BinaryOp::Multiply
        | BinaryOp::Divide
        | BinaryOp::Modulo => {
            let (Some(left), Some(right)) = (
                evaluate(left, record, budget).number(),
                evaluate(right, record, budget).number(),
            ) else {
                return Value::Null;
            };
            let result = match op {
                BinaryOp::Add => left + right,
                BinaryOp::Subtract => left - right,
                BinaryOp::Multiply => left * right,
                BinaryOp::Divide => {
                    if right == 0.0 {
                        return Value::Null;
                    }
                    left / right
                }
                _ => {
                    if right == 0.0 {
                        return Value::Null;
                    }
                    left % right
                }
            };
            if result.is_finite() {
                Value::Number(result)
            } else {
                Value::Null
            }
        }
    }
}

/// Order two values, as a TOTAL order over everything a record can carry.
///
/// Two values written as numbers are ordered as numbers; everything else is ordered as text.
/// A value written as a number and one that is not are ordered by that distinction FIRST —
/// every number before every piece of text — because ordering them by their text instead
/// would make the order depend on the pair rather than on the values: `9` before `10` as
/// numbers, `"10"` before `"1a"` as text and `"1a"` before `"9"` as text is a cycle, and a
/// comparison that cycles is not an order a sort may be driven by.
///
/// A missing value compares with nothing, which is what makes a comparison against an absent
/// field select no record; a SORT orders those first ([`total_ordering`]).
pub fn compare(left: &Value, right: &Value) -> Option<std::cmp::Ordering> {
    if matches!(left, Value::Null) || matches!(right, Value::Null) {
        return None;
    }
    match (left.number(), right.number()) {
        (Some(left), Some(right)) => Some(left.total_cmp(&right)),
        // The number-before-text tag, then the text itself.
        (left_number, right_number) => Some(
            left_number
                .is_none()
                .cmp(&right_number.is_none())
                .then_with(|| left.rendered().cmp(&right.rendered())),
        ),
    }
}

/// The order a SORT drives: the NATURAL order over the values a record carries
/// ([`natural_ordering`]), with a value the record does NOT carry ordered BEFORE every value it
/// does — an absent value is the least of them, so an ascending sort opens with the records
/// carrying nothing for the key and a descending one closes with them.
///
/// Both query surfaces order by this one rule, so a sort of a pipeline and a SQL `ORDER BY`
/// place the same rows in the same order, and the comparison a sort is driven by is total —
/// reflexive, antisymmetric and transitive — over everything a caller's data can hold.
pub fn total_ordering(left: &Value, right: &Value) -> std::cmp::Ordering {
    match (matches!(left, Value::Null), matches!(right, Value::Null)) {
        (true, true) => std::cmp::Ordering::Equal,
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        (false, false) => natural_ordering(left, right),
    }
}

/// The NATURAL ORDER two values stand in — the order a reader reads values in, which is the
/// order this service's sorts are driven by ([`total_ordering`]):
///
/// * two values written as NUMBERS are ordered as numbers, so a sort of a numeric column is
///   numeric however the numbers are written;
/// * everything else is ordered as TEXT read in runs ([`natural_text`]), with a value written
///   as a number standing after every value that is not one.
///
/// It is a total order — the two classes are ordered within themselves and against each other
/// — which is what a sort may be driven by.
pub fn natural_ordering(left: &Value, right: &Value) -> std::cmp::Ordering {
    match (left.number(), right.number()) {
        (Some(left), Some(right)) => left.total_cmp(&right),
        // The text-before-number tag, then the text read in runs.
        (left_number, right_number) => right_number
            .is_none()
            .cmp(&left_number.is_none())
            .then_with(|| natural_text(&left.rendered(), &right.rendered())),
    }
}

/// The order the SELECTIONS BY SORT ORDER are taken under — the value a group "sorts first"
/// under and the one it "sorts last" under ([`AggregateFunction::SortsFirst`]): the natural
/// order ([`natural_ordering`]) read WITHOUT CASE, so `banana` stands before `Cherry` and
/// `alpha` before `Beta` rather than being placed by which letters happen to be capitals.
///
/// Two values differing only in case stand in the order their own text does, so the order
/// stays total: the case-folded comparison decides, and the values' own renderings break its
/// ties.
pub fn case_insensitive_ordering(left: &Value, right: &Value) -> std::cmp::Ordering {
    natural_ordering(&case_folded(left), &case_folded(right))
        .then_with(|| natural_ordering(left, right))
}

/// `value` with its text read without case, for a comparison that ignores it
/// ([`case_insensitive_ordering`]). A value that is no text is the value it already is: a
/// number and a truth value carry no case to fold.
fn case_folded(value: &Value) -> Value {
    match value {
        Value::Text(text) => Value::Text(text.to_lowercase()),
        other => other.clone(),
    }
}

/// Two renderings ordered the way a reader reads them rather than the way their code points
/// happen to fall: each is walked as alternating RUNS of digits and of everything else, and
///
/// * two runs of digits are ordered by the NUMBER each writes, so `item2` stands before
///   `item10` — which is the whole point of a natural order;
/// * every other pair of runs is ordered by the TEXT the two runs are written with, read
///   WITHOUT CASE, so a run of digits and a run of anything else stand in the order their own
///   characters do (`*%04` before `0#`, `2345_` before `@`) and `alpha` before `Beta`;
/// * a value whose runs are a prefix of the other's stands before it;
/// * two renderings that read alike under all of that are ordered by their own text, so the
///   order stays total over values differing only in case or in leading zeros.
///
/// The walk is over text each value already holds, so it is bounded by the values' own length
/// ([`super::MAX_VALUE_BYTES`]), and it allocates nothing: the caseless comparison is made
/// character by character ([`caseless_text`]).
fn natural_text(left: &str, right: &str) -> std::cmp::Ordering {
    natural_runs(left, right).then_with(|| left.cmp(right))
}

/// The two renderings compared RUN BY RUN, which is the order [`natural_text`] reads first.
fn natural_runs(left: &str, right: &str) -> std::cmp::Ordering {
    let (mut left, mut right) = (runs(left), runs(right));
    loop {
        match (left.next(), right.next()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(left), Some(right)) => {
                let ordering = match (left, right) {
                    (Run::Digits(left), Run::Digits(right)) => whole_numbers(left, right),
                    (left, right) => caseless_text(left.text(), right.text()),
                };
                if ordering != std::cmp::Ordering::Equal {
                    return ordering;
                }
            }
        }
    }
}

/// Two pieces of text ordered by their characters read WITHOUT CASE, which is how the runs of
/// a rendering are ordered against one another ([`natural_text`]).
///
/// The comparison walks both texts a character at a time with each character lowercased as it
/// is read, so nothing is copied: the values compared here are whole field values, and a sort
/// compares them on the order of `n·log2(n)` times.
fn caseless_text(left: &str, right: &str) -> std::cmp::Ordering {
    let mut left = left.chars().flat_map(char::to_lowercase);
    let mut right = right.chars().flat_map(char::to_lowercase);
    loop {
        match (left.next(), right.next()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(left), Some(right)) => {
                if left != right {
                    return left.cmp(&right);
                }
            }
        }
    }
}

/// One run of a rendering, as [`natural_text`] walks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run<'a> {
    /// A run of decimal digits, which stands for the number it writes.
    Digits(&'a str),
    /// A run of anything else, which stands for its own text.
    Text(&'a str),
}

impl<'a> Run<'a> {
    /// The text this run is written with, whichever kind it is.
    fn text(self) -> &'a str {
        match self {
            Self::Digits(text) | Self::Text(text) => text,
        }
    }
}

/// The runs of `text`: its longest alternating pieces of digits and of everything else, in
/// order.
fn runs(text: &str) -> impl Iterator<Item = Run<'_>> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let digits = rest.starts_with(|character: char| character.is_ascii_digit());
        let end = rest
            .find(|character: char| character.is_ascii_digit() != digits)
            .unwrap_or(rest.len());
        if end == 0 {
            return None;
        }
        let (run, tail) = rest.split_at(end);
        rest = tail;
        Some(if digits { Run::Digits(run) } else { Run::Text(run) })
    })
}

/// Two runs of digits ordered by the whole number each writes, however long they are and
/// however many zeros one of them opens with: the digits that MATTER are the ones after the
/// leading zeros, so the longer run of those is the larger number and two runs of the same
/// length are ordered digit by digit.
fn whole_numbers(left: &str, right: &str) -> std::cmp::Ordering {
    let (left, right) = (left.trim_start_matches('0'), right.trim_start_matches('0'));
    left.len().cmp(&right.len()).then_with(|| left.cmp(right))
}

/// The PERIOD a bucketing of time is written with: a number and a unit, as a `bin` command
/// writes one (`bin(30s)`, `bin(5m)`, `bin(1w)`) and as the period of a date truncation is
/// written (`datefloor(@timestamp, 1mo)`).
///
/// A period is read ONCE for every bucketing of time this service runs, so a `bin` grouping, a
/// `span` grouping and a `datefloor` written with the same period cannot bucket an instant
/// differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    /// A span of a FIXED number of milliseconds, which every instant divides evenly: the units
    /// below a week count a span that is the same length wherever in the calendar it falls.
    Fixed(i64),
    /// A whole number of CALENDAR periods, whose length depends on where in the calendar they
    /// fall: a week, a month, a quarter and a year each START at a place the calendar fixes, so
    /// an instant is bucketed by the period it falls IN rather than by a multiple of a span.
    Calendar {
        /// Which calendar period it counts.
        unit: CalendarUnit,
        /// How many of them one bucket spans.
        count: i64,
    },
}

/// One period of the calendar a bucketing may be written in, each beginning where the calendar
/// begins it: a week on its Sunday, a month on its first day, a quarter on the first day of its
/// first month and a year on the first of January, all in UTC — the zone every instant of a
/// result is stated in ([`super::format_timestamp`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarUnit {
    /// A week, which begins on Sunday.
    Week,
    /// A calendar month.
    Month,
    /// A quarter of the year: three calendar months, counted from January.
    Quarter,
    /// A calendar year.
    Year,
}

impl CalendarUnit {
    /// How many calendar MONTHS this unit spans — `None` for the week, which is no whole number
    /// of months and is counted in days instead.
    fn months(self) -> Option<i64> {
        match self {
            Self::Week => None,
            Self::Month => Some(1),
            Self::Quarter => Some(3),
            Self::Year => Some(12),
        }
    }
}

impl Period {
    /// The start of the bucket `instant` falls in, in epoch milliseconds: the whole multiple of
    /// a fixed span at or below it, and for a calendar period the START of the calendar period
    /// it falls in — so a week-wide bucketing answers the Sunday of that instant's week, a
    /// month-wide one the first of its month, and so on.
    ///
    /// `None` for an instant no calendar date covers and for arithmetic that would leave the
    /// range an instant is counted in.
    pub fn floor(&self, instant: i64) -> Option<i64> {
        match *self {
            Self::Fixed(span) => instant.checked_sub(instant.checked_rem_euclid(span)?),
            Self::Calendar { unit, count } => match unit.months() {
                // A week is a whole number of DAYS from the Sunday it opens on, which the
                // calendar names ([`week_number`]), so the buckets of a multi-week period are
                // counted from the Sunday that opened the week the epoch itself fell in.
                None => {
                    let week = week_number(instant)?;
                    start_of_week(week.div_euclid(count).checked_mul(count)?)
                }
                // A month, a quarter and a year are whole numbers of months, so all three floor
                // by flooring the month the instant falls in to a multiple of the period.
                Some(months) => {
                    let step = count.checked_mul(months)?;
                    let at = month_number(instant)?;
                    start_of_month(at.div_euclid(step).checked_mul(step)?)
                }
            },
        }
    }

    /// The start of the bucket AFTER the one `instant` falls in — what a rounding up answers,
    /// an instant standing on a bucket's start included.
    pub fn next(&self, instant: i64) -> Option<i64> {
        match *self {
            Self::Fixed(span) => self.floor(instant)?.checked_add(span),
            Self::Calendar { unit, count } => match unit.months() {
                None => start_of_week(
                    week_number(self.floor(instant)?)?.checked_add(count)?,
                ),
                Some(months) => start_of_month(
                    month_number(self.floor(instant)?)?.checked_add(count.checked_mul(months)?)?,
                ),
            },
        }
    }
}

/// How many whole weeks `instant` stands past the Sunday that opened the week the epoch fell in,
/// counted from zero — the number a week-wide bucketing floors. `None` for an instant no calendar
/// date covers.
fn week_number(instant: i64) -> Option<i64> {
    let date = ::chrono::DateTime::<::chrono::Utc>::from_timestamp_millis(instant)?.date_naive();
    // The Sunday the week opens on, which is where the calendar begins it.
    let sunday = date.checked_sub_days(::chrono::Days::new(u64::from(
        ::chrono::Datelike::weekday(&date).num_days_from_sunday(),
    )))?;
    Some(sunday.signed_duration_since(epoch_week_start()).num_weeks())
}

/// The instant the week numbered `weeks` ([`week_number`]) begins at, in epoch milliseconds: its
/// Sunday at midnight UTC.
fn start_of_week(weeks: i64) -> Option<i64> {
    let days = weeks.checked_mul(DAYS_PER_WEEK)?;
    let date = if days < 0 {
        epoch_week_start().checked_sub_days(::chrono::Days::new(days.unsigned_abs()))?
    } else {
        epoch_week_start().checked_add_days(::chrono::Days::new(days.unsigned_abs()))?
    };
    Some(
        date.and_hms_opt(0, 0, 0)?
            .and_utc()
            .timestamp_millis(),
    )
}

/// The Sunday that opened the week the epoch fell in: 1 January 1970 was a Thursday, so that week
/// opened four days earlier. It is the date week numbers are counted from, and what makes a
/// week-wide bucket begin on a Sunday.
fn epoch_week_start() -> ::chrono::NaiveDate {
    ::chrono::NaiveDate::from_ymd_opt(1969, 12, 28).unwrap_or_default()
}

/// The days one week holds.
const DAYS_PER_WEEK: i64 = 7;

/// How many whole months `instant` stands past the start of the year zero, counted from zero —
/// the number a month-wide bucketing floors. `None` for an instant no calendar date covers.
fn month_number(instant: i64) -> Option<i64> {
    let date = ::chrono::DateTime::<::chrono::Utc>::from_timestamp_millis(instant)?.date_naive();
    i64::from(::chrono::Datelike::year(&date))
        .checked_mul(12)?
        .checked_add(i64::from(::chrono::Datelike::month0(&date)))
}

/// The instant the month numbered `months` ([`month_number`]) begins at, in epoch
/// milliseconds: its first day at midnight UTC.
fn start_of_month(months: i64) -> Option<i64> {
    let year = i32::try_from(months.div_euclid(12)).ok()?;
    let month = u32::try_from(months.rem_euclid(12)).ok()?.checked_add(1)?;
    Some(
        ::chrono::NaiveDate::from_ymd_opt(year, month, 1)?
            .and_hms_opt(0, 0, 0)?
            .and_utc()
            .timestamp_millis(),
    )
}

/// The period `text` is written as — a number and the unit that number counts — or `None` for
/// text that writes none.
///
/// The units are the ones the query language writes a period in: milliseconds, seconds,
/// minutes, hours and days, each a FIXED span, and weeks, months, quarters and years, each a
/// period of the CALENDAR. A number with no unit at all counts minutes, the unit a bucketing is
/// written in by default.
pub fn period(text: &str) -> Option<Period> {
    let trimmed = text.trim();
    let digits: String = trimmed
        .chars()
        .take_while(|character| character.is_ascii_digit() || *character == '.')
        .collect();
    let unit = trimmed[digits.len()..].trim().to_lowercase();
    let count = digits.parse::<f64>().ok()?;
    let calendar = match unit.as_str() {
        "w" | "wk" | "wks" | "week" | "weeks" => Some(CalendarUnit::Week),
        "mo" | "mon" | "mos" | "month" | "months" => Some(CalendarUnit::Month),
        "q" | "qtr" | "qtrs" | "quarter" | "quarters" => Some(CalendarUnit::Quarter),
        "y" | "yr" | "yrs" | "year" | "years" => Some(CalendarUnit::Year),
        _ => None,
    };
    if let Some(unit) = calendar {
        // A calendar period spans a WHOLE number of its own periods: half a month is no period
        // of the calendar, and a count past what one may be is none either
        // ([`MAX_CALENDAR_COUNT`]).
        if count.fract() != 0.0 || count < 1.0 || count > MAX_CALENDAR_COUNT as f64 {
            return None;
        }
        return Some(Period::Calendar {
            unit,
            count: count as i64,
        });
    }
    let millis = match unit.as_str() {
        "ms" => 1.0,
        "s" | "sec" | "secs" | "second" | "seconds" => 1_000.0,
        // No unit at all is a span in MINUTES, the unit a bin is written in by default.
        "" | "m" | "min" | "mins" | "minute" | "minutes" => 60_000.0,
        "h" | "hr" | "hrs" | "hour" | "hours" => 3_600_000.0,
        "d" | "day" | "days" => 86_400_000.0,
        _ => return None,
    };
    let span = count * millis;
    // A span is a whole number of milliseconds: one below a millisecond is no span of time,
    // and one past what a span may be is no duration either — a converting cast would
    // SATURATE such a number into a width that looks legitimate ([`MAX_SPAN_MS`]).
    (span >= 1.0 && span <= MAX_SPAN_MS as f64).then_some(Period::Fixed(span as i64))
}

/// THE EMULATOR'S OWN CEILING on how many calendar periods one bucket may span: a period past
/// this counts more years than the range an instant is counted in covers, so what it rules out
/// is a number that is no period rather than one a caller meant.
const MAX_CALENDAR_COUNT: i64 = 1_200;

/// The span of time a duration written in a FIXED unit is, in milliseconds — `None` for a
/// period of the calendar, whose length depends on where in the calendar it falls
/// ([`Period::Calendar`]), and for text that writes no period at all.
pub fn duration_ms(text: &str) -> Option<i64> {
    match period(text)? {
        Period::Fixed(span) => Some(span),
        Period::Calendar { .. } => None,
    }
}

/// THE EMULATOR'S OWN CEILING on the span of time a grouping or a date truncation may be
/// written with: a hundred years of milliseconds, beyond any window a query reads — so what it
/// rules out is a number that is no duration rather than a period a caller meant.
pub const MAX_SPAN_MS: i64 = 100 * 365 * 86_400_000;

/// Whether `expression` answers a STRUCTURE — a call to the function that parses a field's
/// JSON text — so the stage that defines a field from it makes the structure's members
/// addressable rather than storing one opaque value ([`super::pipeline`]).
pub fn parses_a_structure(expression: &Expr) -> bool {
    matches!(expression, Expr::Call { name, .. } if name.eq_ignore_ascii_case(JSON_PARSE))
}

/// The JSON structure `text` holds, or `None` when it is no JSON at all.
///
/// A bare scalar is JSON too (`"1"` parses as the number one), so what makes a value a
/// STRUCTURE is being an object or a list: a scalar has no member to address, so the text that
/// writes one holds no structure at all.
pub fn parsed_structure(text: &str) -> Option<::serde_json::Value> {
    match parsed_json(text) {
        Some(value @ (::serde_json::Value::Object(_) | ::serde_json::Value::Array(_))) => Some(value),
        _ => None,
    }
}

/// The JSON value `text` holds, and `None` for text that writes none.
///
/// Every value is read by `serde_json` — nothing here parses JSON. Text strict JSON does not
/// write is handed to it a second time with the two RELAXATIONS this service is recorded
/// admitting written out of it ([`relaxed_json`]): recorded, a document whose strings are
/// written between single quotes, and one carrying a comma after its last member, both parse
/// and their members are addressable, while text that departs from JSON in any other way — a
/// key written with no quotes at all, a document nothing closes — holds no value. A JSON5
/// reader admits those two and a good deal else (an unquoted key among them), so it would
/// answer a value where this service is recorded answering none.
fn parsed_json(text: &str) -> Option<::serde_json::Value> {
    if let Ok(value) = ::serde_json::from_str::<::serde_json::Value>(text) {
        return Some(value);
    }
    let written_strictly = relaxed_json(text)?;
    ::serde_json::from_str::<::serde_json::Value>(&written_strictly).ok()
}

/// `text` with the two relaxations [`parsed_json`] admits written the way strict JSON writes
/// them — a single-quoted string between the double quotes a JSON string is written with, and
/// no comma where one stands before a closing bracket — and `None` for text carrying neither,
/// which is already the JSON it is or no JSON at all.
///
/// Only those two things change: a double-quoted string passes through exactly as it stands,
/// escapes and all, so a comma or a quote INSIDE a string is part of that string rather than
/// punctuation of the document. A single-quoted string is written out as the JSON string it is:
/// `\'` stands for the quote itself (which a JSON string needs no escape for), an escape the
/// text already carries is kept, and a bare double quote is given the escape JSON writes it
/// with. A single-quoted string nothing closes is no string at all, and the text holds no JSON.
///
/// WHAT BOUNDS IT: this is a REWRITE, not a parse — it reads no structure, admits nothing and
/// refuses nothing, leaving every one of those decisions to `serde_json` ([`parsed_json`]). It
/// is ONE left-to-right pass over the text, with no recursion and so no depth of the caller's
/// choosing, and it writes at most two characters for every one it reads, over text that is a
/// value of one record — bounded by [`super::MAX_VALUE_BYTES`] where a stage computed it and by
/// the scan's own bounds where an event carried it.
fn relaxed_json(text: &str) -> Option<String> {
    let characters: Vec<char> = text.chars().collect();
    let mut written = String::new();
    let mut relaxed = false;
    let mut index = 0usize;
    while index < characters.len() {
        let character = characters[index];
        index += 1;
        match character {
            '"' => {
                written.push(character);
                while index < characters.len() {
                    let inside = characters[index];
                    index += 1;
                    written.push(inside);
                    if inside == '\\' {
                        written.push(*characters.get(index)?);
                        index += 1;
                        continue;
                    }
                    if inside == '"' {
                        break;
                    }
                }
            }
            '\'' => {
                relaxed = true;
                // The string is written out AS A JSON STRING as it is read, between the double
                // quotes JSON writes one with: an escape the text already carries is kept as the
                // escape it is, the quote the string escapes needs none inside a JSON string,
                // and a bare double quote is given the escape JSON writes it with.
                let mut written_as_json = String::from('"');
                let mut closed = false;
                while index < characters.len() {
                    let inside = characters[index];
                    index += 1;
                    if inside == '\\' {
                        match *characters.get(index)? {
                            '\'' => written_as_json.push('\''),
                            escaped => {
                                written_as_json.push('\\');
                                written_as_json.push(escaped);
                            }
                        }
                        index += 1;
                        continue;
                    }
                    if inside == '\'' {
                        closed = true;
                        break;
                    }
                    if inside == '"' {
                        written_as_json.push('\\');
                    }
                    written_as_json.push(inside);
                }
                if !closed {
                    return None;
                }
                written_as_json.push('"');
                written.push_str(&written_as_json);
            }
            // A comma standing before a closing bracket separates the last member from
            // nothing, so strict JSON writes no comma there at all — as long as a member really
            // stands before it, which is what makes it a trailing comma rather than a comma
            // written where no member was ([`follows_a_member`]).
            ','
                if closes_the_container(&characters[index..]) && follows_a_member(&written) =>
            {
                relaxed = true;
            }
            other => written.push(other),
        }
    }
    relaxed.then_some(written)
}

/// Whether the first thing `rest` writes, past any blanks, CLOSES the container a comma was just
/// read inside — which is what makes that comma a trailing one.
fn closes_the_container(rest: &[char]) -> bool {
    rest.iter()
        .find(|character| !character.is_whitespace())
        .is_some_and(|character| matches!(character, '}' | ']'))
}

/// Whether a member stands BEFORE the comma just read, which is the other half of what makes it
/// a trailing comma: a comma written where no member stands — straight after the opening bracket
/// or after another comma — writes no document strict JSON writes with one comma fewer, so the
/// text holds no JSON at all.
fn follows_a_member(written: &str) -> bool {
    written
        .trim_end()
        .chars()
        .next_back()
        .is_some_and(|character| !matches!(character, '{' | '[' | ','))
}

/// What one aggregate function computes over the values of a group.
///
/// The set is the one both query-language surfaces aggregate with: a `stats` command's
/// functions and a SQL `SELECT`'s, which name the same computations — the aggregations that
/// compute a value out of the group's values, and the SELECTIONS that pick one of those values
/// out of the group ([`Self::Earliest`] and the three beside it).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AggregateFunction {
    /// How many values the group holds — which, over a record's own presence, is how many
    /// records it holds.
    Count,
    /// How many DISTINCT values the group holds.
    CountDistinct,
    /// Their total.
    Sum,
    /// Their mean.
    Average,
    /// The least of them.
    Minimum,
    /// The greatest.
    Maximum,
    /// The value standing at a RANK among the group's values, which is what the percentile
    /// aggregate of the query language computes (`pct(fieldName, value)`): the rank is the
    /// PERCENT the call's second argument names, so the function carries it. A call that names
    /// no rank is read as the one [`DEFAULT_PERCENTILE_RANK`] stands for.
    Percentile(f64),
    /// How far the group's numbers spread around their mean, as the MEAN SQUARED distance from
    /// it — the spread of the values the group HOLDS, which is what a whole group of values has
    /// rather than a sample drawn from something larger ([`Accumulator::population_variance`]).
    Variance,
    /// The same spread as a distance rather than a squared one: the square root of
    /// [`Self::Variance`] over the same values.
    StandardDeviation,
    /// The value the group's EARLIEST log event carries: "returns the value of fieldName from
    /// the log event that has the earliest timestamp", so the value is picked by EVENT TIME
    /// rather than by the order the events were read in.
    Earliest,
    /// The same by the LATEST timestamp.
    Latest,
    /// The value of the group that SORTS FIRST — the least under the natural order over the
    /// group's values read WITHOUT CASE ([`case_insensitive_ordering`]) — so the value a
    /// reader reading the group's values in order would come to first is the value this
    /// answers, whichever of them are written in capitals.
    SortsFirst,
    /// The value that sorts LAST under that same order.
    SortsLast,
    /// The DISTINCT values the group holds, all of them, as the one value a result field carries
    /// ([`rendered_values`]).
    Values,
    /// The values the records carry MOST OFTEN under a field, each with how many carry it: a
    /// ranking GROUPS the records by that field rather than computing a value over a group, so
    /// the command that folds them reads the call as that grouping and keeps the `k` groups the
    /// most records fall in ([`super::pipeline`]). `k` is the count the call names
    /// ([`DEFAULT_TOP_RANKED_VALUES`] for a call that names none).
    TopRanked(usize),
}

/// The rank a percentile aggregate carries when it is named without one: the MIDDLE of the
/// group's values. A call that names its own rank — every `pct(fieldName, value)` does —
/// replaces it with that one ([`AggregateFunction::at_rank`]).
pub const DEFAULT_PERCENTILE_RANK: f64 = 50.0;

/// How many of the values a RANKING answers when the call names no count
/// ([`AggregateFunction::TopRanked`]).
pub const DEFAULT_TOP_RANKED_VALUES: usize = 10;

impl AggregateFunction {
    /// The aggregate `name` names, lowercased, or `None` when it names none.
    ///
    /// The name alone decides WHICH computation; an argument of the call that is part of the
    /// computation rather than of what it is computed over — a percentile's rank — is read
    /// where the call's arguments are read, and replaces the default this answers.
    pub fn parse(name: &str) -> Option<Self> {
        match name.to_lowercase().as_str() {
            "count" => Some(Self::Count),
            "count_distinct" | "countdistinct" | "distinct_count" | "dc" => {
                Some(Self::CountDistinct)
            }
            "sum" => Some(Self::Sum),
            "avg" | "average" | "mean" => Some(Self::Average),
            "min" => Some(Self::Minimum),
            "max" => Some(Self::Maximum),
            "pct" | "percentile" => Some(Self::Percentile(DEFAULT_PERCENTILE_RANK)),
            "variance" => Some(Self::Variance),
            "stddev" => Some(Self::StandardDeviation),
            // The non-aggregation `stats` functions, which SELECT one of the group's values
            // instead of computing a new one.
            "earliest" => Some(Self::Earliest),
            "latest" => Some(Self::Latest),
            "sortsfirst" => Some(Self::SortsFirst),
            "sortslast" => Some(Self::SortsLast),
            // The two aggregates that answer a LIST of the group's values rather than one
            // figure computed over them.
            "values" => Some(Self::Values),
            "topk" => Some(Self::TopRanked(DEFAULT_TOP_RANKED_VALUES)),
            _ => None,
        }
    }

    /// The same aggregate computed at `rank` instead, for a percentile whose call names one.
    /// Every other aggregate carries no rank and is answered as it is.
    pub fn at_rank(self, rank: f64) -> Self {
        match self {
            Self::Percentile(_) => Self::Percentile(rank),
            other => other,
        }
    }

    /// Whether this aggregate's value is the one standing at a rank among the group's values,
    /// so a caller reading a call's arguments knows a rank is part of the call.
    pub fn is_percentile(self) -> bool {
        matches!(self, Self::Percentile(_))
    }

    /// Whether this aggregate RANKS the values the records carry under a field, which the
    /// command that folds them reads as a grouping by that field rather than as an aggregate
    /// over a group.
    pub fn is_top_ranked(self) -> bool {
        matches!(self, Self::TopRanked(_))
    }
}

/// What one aggregate has taken in so far, folded record by record.
///
/// An aggregate is accumulated INCREMENTALLY — count, sum, mean, spread, least and greatest
/// each need a fixed amount of state per group — so a group costs the same whether it holds
/// one record or every record of the scan. Only `count_distinct` and a percentile have to
/// remember values, which is bounded by [`MAX_DISTINCT_VALUES`] and [`MAX_RANKED_VALUES`] and
/// charged to the run's budget.
///
/// A value a record does not carry contributes to nothing — counting a field counts the
/// records that HAVE it — so a missing value is left out of every function, and a function
/// with nothing to compute over answers nothing.
#[derive(Debug, Default, Clone)]
pub struct Accumulator {
    /// How many values were taken in.
    count: u64,
    /// Their total, over those that are numbers.
    sum: f64,
    /// The total of their SQUARES, over those same values: with the total and how many there
    /// were, this is what a spread around the mean is computed from without remembering the
    /// values themselves.
    sum_of_squares: f64,
    /// How many of them were numbers, so a mean over none answers nothing.
    numbers: u64,
    /// The least value seen, as a value rather than a number, so a minimum over text is the
    /// text that sorts first.
    least: Option<Value>,
    /// The greatest, on the same terms.
    greatest: Option<Value>,
    /// The distinct values seen, for a `count_distinct` and for the aggregate that answers the
    /// group's distinct values themselves.
    distinct: std::collections::BTreeSet<String>,
    /// The value the EARLIEST log event seen carried, with that event's own instant — what a
    /// selection by event time answers, held as one pair because an earliest is the value of
    /// one event rather than a value computed from many.
    earliest: Option<(i64, Value)>,
    /// The same for the LATEST event seen.
    latest: Option<(i64, Value)>,
    /// The value that sorts FIRST among those seen, under the caseless natural order
    /// ([`case_insensitive_ordering`]) — which is not the order [`Self::least`] is held under,
    /// so it is held separately.
    sorts_first: Option<Value>,
    /// The value that sorts LAST under that same order.
    sorts_last: Option<Value>,
    /// The group's numbers IN ORDER, for a percentile: the value standing at a rank is the one
    /// at that position of the ordered values, so they are kept ordered as they arrive.
    ranked: Vec<f64>,
}

/// THE EMULATOR'S OWN CEILING on how many DISTINCT values one `count_distinct` remembers: one
/// of the two aggregates whose state grows with the values it sees, so it needs a ceiling of
/// its own.
pub const MAX_DISTINCT_VALUES: usize = 100_000;

/// THE EMULATOR'S OWN CEILING on how many values one percentile remembers, on the same terms:
/// the value standing at a rank is found among the values themselves, so they are held — and
/// held to this many.
pub const MAX_RANKED_VALUES: usize = 100_000;

impl Accumulator {
    /// Take one value into this aggregate, spending the run's budget for anything it has to
    /// remember. `false` once the run is over budget.
    ///
    /// `at` is the instant of the log event the value came from, in epoch milliseconds
    /// ([`super::event_instant`]) — `None` for a record that carries no instant, which no
    /// selection by event time can place. It decides nothing for any other aggregate.
    pub fn add(
        &mut self,
        function: AggregateFunction,
        value: &Value,
        at: Option<i64>,
        budget: &Budget,
    ) -> bool {
        if matches!(value, Value::Null) {
            return !budget.exhausted();
        }
        self.count = self.count.saturating_add(1);
        if let Some(number) = value.number() {
            self.sum += number;
            self.sum_of_squares += number * number;
            self.numbers = self.numbers.saturating_add(1);
            // The values a percentile is read out of are kept ORDERED as they arrive, so the
            // value standing at a rank is read without ordering the group again.
            if function.is_percentile() && self.ranked.len() < MAX_RANKED_VALUES {
                if !budget.store(std::mem::size_of::<f64>()) {
                    return false;
                }
                let at = self.ranked.partition_point(|held| *held < number);
                self.ranked.insert(at, number);
            }
        }
        if self
            .least
            .as_ref()
            .is_none_or(|least| compare(value, least) == Some(std::cmp::Ordering::Less))
        {
            self.least = Some(value.clone());
        }
        if self
            .greatest
            .as_ref()
            .is_none_or(|greatest| compare(value, greatest) == Some(std::cmp::Ordering::Greater))
        {
            self.greatest = Some(value.clone());
        }
        if matches!(
            function,
            AggregateFunction::CountDistinct | AggregateFunction::Values
        ) && self.distinct.len() < MAX_DISTINCT_VALUES
        {
            let rendered = value.rendered();
            if !budget.store(rendered.len()) {
                return false;
            }
            self.distinct.insert(rendered);
        }
        // A selection by EVENT TIME holds the value of the event standing at each end of the
        // group's time range. A record the query carries no instant for cannot be placed in
        // that range, so it is left out of the selection the way a record carrying no value is
        // left out of every function. Two events at one instant are ordered by neither, so the
        // first of them seen is the one held.
        if matches!(
            function,
            AggregateFunction::Earliest | AggregateFunction::Latest
        ) {
            if let Some(at) = at {
                if self.earliest.as_ref().is_none_or(|(held, _)| at < *held) {
                    self.earliest = Some((at, value.clone()));
                }
                if self.latest.as_ref().is_none_or(|(held, _)| at > *held) {
                    self.latest = Some((at, value.clone()));
                }
            }
        }
        // A selection by SORT ORDER holds the value standing at each end of the group's values
        // in the caseless natural order, which is the order that selection is defined in terms
        // of ([`case_insensitive_ordering`]).
        if matches!(
            function,
            AggregateFunction::SortsFirst | AggregateFunction::SortsLast
        ) {
            if self.sorts_first.as_ref().is_none_or(|held| {
                case_insensitive_ordering(value, held) == std::cmp::Ordering::Less
            }) {
                self.sorts_first = Some(value.clone());
            }
            if self.sorts_last.as_ref().is_none_or(|held| {
                case_insensitive_ordering(value, held) == std::cmp::Ordering::Greater
            }) {
                self.sorts_last = Some(value.clone());
            }
        }
        !budget.exhausted()
    }

    /// What this aggregate answers for its group, or `None` when the group SUPPLIED IT NOTHING:
    /// no record of the group carried a value for what it reads, or what it computes is not
    /// defined over the values it was given.
    ///
    /// A row reports no cell at all for such an aggregate — a group that supplied no value is
    /// not a group whose value is empty, and a reader telling "no data for this group" from "a
    /// value that is zero or empty" reads exactly that absence.
    pub fn answered(&self, function: AggregateFunction) -> Option<Value> {
        if self.count == 0 {
            return None;
        }
        match self.answer(function) {
            Value::Null => None,
            value => Some(value),
        }
    }

    /// What this aggregate answers for its group.
    pub fn answer(&self, function: AggregateFunction) -> Value {
        match function {
            AggregateFunction::Count => Value::Number(self.count as f64),
            AggregateFunction::CountDistinct => Value::Number(self.distinct.len() as f64),
            AggregateFunction::Sum => Value::Number(self.sum),
            AggregateFunction::Average => {
                if self.numbers == 0 {
                    return Value::Null;
                }
                Value::Number(self.sum / self.numbers as f64)
            }
            AggregateFunction::Minimum => self.least.clone().unwrap_or(Value::Null),
            AggregateFunction::Maximum => self.greatest.clone().unwrap_or(Value::Null),
            AggregateFunction::Percentile(rank) => self.at_rank(rank),
            AggregateFunction::Variance => self
                .population_variance()
                .map_or(Value::Null, Value::Number),
            // A standard deviation is the variance as a distance rather than a squared one, so
            // the two are computed from the SAME spread and cannot disagree about it.
            AggregateFunction::StandardDeviation => self
                .population_variance()
                .map_or(Value::Null, |variance| Value::Number(variance.sqrt())),
            // The two selections by event time answer the value the event at that end of the
            // group's time range carried; the two sort selections answer the values standing
            // at each end of the group's values in the natural order.
            AggregateFunction::Earliest => self
                .earliest
                .as_ref()
                .map_or(Value::Null, |(_, value)| value.clone()),
            AggregateFunction::Latest => self
                .latest
                .as_ref()
                .map_or(Value::Null, |(_, value)| value.clone()),
            AggregateFunction::SortsFirst => self.sorts_first.clone().unwrap_or(Value::Null),
            AggregateFunction::SortsLast => self.sorts_last.clone().unwrap_or(Value::Null),
            // The aggregate that COLLECTS the group's values answers all of them, written out
            // one after another, which is how one result field — a string — carries several
            // values.
            AggregateFunction::Values => rendered_values(self.distinct.iter().map(String::as_str)),
            // A ranking is read as a GROUPING before a group is ever folded for it
            // ([`AggregateFunction::TopRanked`]), so nothing accumulates one.
            AggregateFunction::TopRanked(_) => Value::Null,
        }
    }

    /// The spread of the group's numbers around their own mean: the mean of their SQUARED
    /// distances from it, which is the spread a whole group of values has rather than the one
    /// estimated from a sample drawn out of something larger (the group IS the population here
    /// — the events the query read). `None` for a group holding no number, which has no mean to
    /// spread around.
    ///
    /// It is computed from the total and the total of the squares, so it costs the same whatever
    /// the group holds; rounding can leave that difference a shade below zero for values that
    /// are all the same, and a spread is never negative.
    fn population_variance(&self) -> Option<f64> {
        if self.numbers == 0 {
            return None;
        }
        let count = self.numbers as f64;
        let mean = self.sum / count;
        Some((self.sum_of_squares / count - mean * mean).max(0.0))
    }

    /// The value standing at `rank` percent among the group's ordered numbers, by NEAREST
    /// RANK: the value at the first position that covers that share of them, which is position
    /// `ceil(rank / 100 × count)` of the order, counted from one. A group whose values are no
    /// numbers has no value at any rank.
    fn at_rank(&self, rank: f64) -> Value {
        if self.ranked.is_empty() {
            return Value::Null;
        }
        let share = rank.clamp(0.0, 100.0) / 100.0;
        let position = (share * self.ranked.len() as f64).ceil() as usize;
        let at = position.max(1) - 1;
        self.ranked
            .get(at.min(self.ranked.len() - 1))
            .map_or(Value::Null, |number| Value::Number(*number))
    }
}

/// One token of an expression.
#[derive(Debug, Clone, PartialEq)]
enum Token {
    /// A name: a field, a function or a keyword.
    Word(String),
    /// A number written in the query string.
    Number(f64),
    /// A quoted string.
    Text(String),
    /// A regular-expression literal, without its slashes.
    Pattern(String),
    /// An operator or a piece of punctuation.
    Symbol(String),
}

impl Token {
    /// This token as the query string wrote it, for a message that names where a parse
    /// stopped.
    fn text(&self) -> String {
        match self {
            Self::Word(word) => word.clone(),
            Self::Number(number) => render_number(*number),
            Self::Text(text) => format!("\"{text}\""),
            Self::Pattern(pattern) => format!("/{pattern}/"),
            Self::Symbol(symbol) => symbol.clone(),
        }
    }

    /// The symbol this token is, if it is one.
    fn symbol(&self) -> Option<&str> {
        match self {
            Self::Symbol(symbol) => Some(symbol.as_str()),
            _ => None,
        }
    }

    /// The keyword this token is, lowercased, if it is a word.
    fn keyword(&self) -> Option<String> {
        match self {
            Self::Word(word) => Some(word.to_lowercase()),
            _ => None,
        }
    }
}

/// The operators of the grammar that are written as symbols, longest first so a two-character
/// operator is never read as two one-character ones.
const SYMBOLS: [&str; 17] = [
    "<=", ">=", "!=", "<>", "==", "=~", "&&", "||", "=", "<", ">", "+", "-", "*", "/", "%", "!",
];

/// Split `text` into the tokens of one expression.
fn tokenize(text: &str) -> Result<Vec<Token>, String> {
    let characters: Vec<char> = text.chars().collect();
    let mut tokens: Vec<Token> = Vec::new();
    let mut index = 0usize;
    // Where the NAME token read last ended, so a name written against it is read as part of
    // the same dotted path rather than as a name of its own ([`continue_path`]).
    let mut name_ends_at: Option<usize> = None;
    while index < characters.len() {
        let character = characters[index];
        if character.is_whitespace() {
            index += 1;
            continue;
        }
        // A `/` opens a regular-expression literal where a VALUE is expected, and is division
        // where one has just been read: the same rule a query compiler reads `filter @message
        // like /a|b/` by.
        if character == '/' && expects_value(&tokens) {
            let (pattern, next) = scan_until(&characters, index + 1, '/');
            tokens.push(Token::Pattern(pattern));
            index = next;
            continue;
        }
        if character == '"' || character == '\'' {
            let (literal, next) = scan_until(&characters, index + 1, character);
            tokens.push(Token::Text(literal));
            index = next;
            continue;
        }
        // A back-quoted identifier is a FIELD whose name the quoting lets carry anything,
        // which is how PPL writes a field name with a dot or a dash in it — and how a member
        // of a structure whose key is no bare name is reached inside a path.
        if character == '`' {
            let (name, next) = scan_until(&characters, index + 1, '`');
            if !continue_path(&mut tokens, &name, name_ends_at == Some(index)) {
                tokens.push(Token::Word(name));
            }
            name_ends_at = Some(next);
            index = next;
            continue;
        }
        if character.is_ascii_digit() {
            let (token, next) = scan_number(&characters, index);
            tokens.push(token);
            index = next;
            continue;
        }
        if is_word_character(character) {
            let name: String = characters[index..]
                .iter()
                .take_while(|character| is_word_character(**character))
                .collect();
            let against_the_last_name = name_ends_at == Some(index);
            index += name.chars().count();
            if !continue_path(&mut tokens, &name, against_the_last_name) {
                tokens.push(Token::Word(name));
            }
            name_ends_at = Some(index);
            continue;
        }
        if let Some(symbol) = SYMBOLS.iter().find(|symbol| {
            characters[index..]
                .iter()
                .take(symbol.chars().count())
                .copied()
                .eq(symbol.chars())
        }) {
            tokens.push(Token::Symbol((*symbol).to_string()));
            index += symbol.chars().count();
            continue;
        }
        if matches!(character, '(' | ')' | '[' | ']' | ',') {
            // A list element INSIDE A PATH is addressed by its index in brackets
            // (`doc.lines[1].sku`), which names the field that element was flattened under.
            // The brackets stand against the path with nothing between them and hold a whole
            // number; a bracket opening a LIST — the one an `in` test carries — follows a
            // keyword or an operator instead, so it is the punctuation it is.
            if character == '[' && name_ends_at == Some(index) {
                if let Some((element, next)) = bracketed_index(&characters, index) {
                    if continue_path(&mut tokens, &format!(".{element}"), true) {
                        name_ends_at = Some(next);
                        index = next;
                        continue;
                    }
                }
            }
            tokens.push(Token::Symbol(character.to_string()));
            index += 1;
            continue;
        }
        return Err(format!("the expression carries {character}, which is not part of one"));
    }
    Ok(tokens)
}

/// Append `name` to the dotted PATH the last token holds, when that is what it continues: the
/// two names stand against each other in the query string (`adjacent`) and one of them carries
/// the dot that joins them — the path ends in one, or the name opens with one. `true` when the
/// name was appended, so the caller pushes no token of its own.
///
/// This is what reaches a member of a structure whose key is no bare name: ``o.`odd name` ``
/// and ``o.`odd name`.deeper`` are one field each, named by the whole path.
fn continue_path(tokens: &mut [Token], name: &str, adjacent: bool) -> bool {
    if !adjacent {
        return false;
    }
    let Some(Token::Word(path)) = tokens.last_mut() else {
        return false;
    };
    // A keyword is an operator of the grammar rather than a path, so nothing continues one.
    if KEYWORDS.contains(&path.to_lowercase().as_str()) {
        return false;
    }
    if !path.ends_with('.') && !name.starts_with('.') {
        return false;
    }
    path.push_str(name);
    true
}

/// The whole number the brackets opening at `open` hold, and the index just past the closing
/// bracket — `None` for brackets holding anything else, which open a list rather than name the
/// element of one.
fn bracketed_index(characters: &[char], open: usize) -> Option<(String, usize)> {
    let digits: String = characters[open + 1..]
        .iter()
        .take_while(|character| character.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return None;
    }
    let close = open + 1 + digits.chars().count();
    (characters.get(close) == Some(&']')).then_some((digits, close + 1))
}

/// Whether a VALUE is what comes next, which is how a `/` is told apart from division: at the
/// start of an expression, and after an operator, a keyword, an opening bracket or a comma.
fn expects_value(tokens: &[Token]) -> bool {
    match tokens.last() {
        None => true,
        Some(Token::Symbol(symbol)) => !matches!(symbol.as_str(), ")" | "]"),
        Some(Token::Word(word)) => KEYWORDS.contains(&word.to_lowercase().as_str()),
        _ => false,
    }
}

/// The words of the grammar that are OPERATORS rather than field names, so what follows one
/// is a value.
const KEYWORDS: [&str; 6] = ["and", "or", "not", "like", "in", "by"];

/// Whether `character` can be part of a field name or a keyword: a field may be a
/// `@`-prefixed generated field and may carry the dots of a flattened JSON path.
fn is_word_character(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '@' | '_' | '.' | '$' | '#' | ':')
}

/// Scan the text that runs from `from` to the next `delimiter`, answering it and the index
/// just past the delimiter. An escaped delimiter is part of the text. Text that nothing
/// closes runs to the end, which is where the stage carrying it is judged.
fn scan_until(characters: &[char], from: usize, delimiter: char) -> (String, usize) {
    let mut text = String::new();
    let mut index = from;
    while index < characters.len() {
        let character = characters[index];
        if character == '\\' {
            if let Some(escaped) = characters.get(index + 1) {
                // The escape is kept for a regular expression, whose own syntax uses it, and
                // dropped for a quoted string, where it only escapes the delimiter.
                if delimiter == '/' {
                    text.push(character);
                }
                text.push(*escaped);
                index += 2;
                continue;
            }
        }
        if character == delimiter {
            return (text, index + 1);
        }
        text.push(character);
        index += 1;
    }
    (text, characters.len())
}

/// Scan the number that opens at `index`, answering it and the index just past it.
///
/// A number followed immediately by letters is a DURATION — `5m`, `1h`, the form a `bin`
/// command's width is written in — so it is read as the text it is written as rather than as
/// a number and a field name.
fn scan_number(characters: &[char], index: usize) -> (Token, usize) {
    let digits: String = characters[index..]
        .iter()
        .take_while(|character| character.is_ascii_digit() || **character == '.')
        .collect();
    let mut next = index + digits.chars().count();
    let unit: String = characters[next.min(characters.len())..]
        .iter()
        .take_while(|character| character.is_ascii_alphabetic())
        .collect();
    if !unit.is_empty() {
        next += unit.chars().count();
        return (Token::Text(format!("{digits}{unit}")), next);
    }
    (
        digits
            .parse::<f64>()
            .map_or_else(|_| Token::Text(digits.clone()), Token::Number),
        next,
    )
}

/// A recursive-descent parser over one expression's tokens.
struct Parser {
    tokens: Vec<Token>,
    at: usize,
    /// How many nodes the tree has been given so far, counted against
    /// [`super::MAX_EXPRESSION_NODES`]: a flat chain of operators adds a node per operator
    /// without nesting one, so the COUNT is bounded as well as the depth.
    nodes: usize,
}

impl Parser {
    /// Take one node of the expression's budget, or say the expression is larger than this
    /// service evaluates.
    fn node(&mut self) -> Result<(), String> {
        self.nodes = self.nodes.saturating_add(1);
        if self.nodes > super::MAX_EXPRESSION_NODES {
            return Err(format!(
                "the expression holds more than {} parts",
                super::MAX_EXPRESSION_NODES
            ));
        }
        Ok(())
    }
    /// Parse one expression, operators binding as [`precedence`] says.
    fn expression(&mut self, depth: usize) -> Result<Expr, String> {
        if depth > super::MAX_EXPRESSION_DEPTH {
            return Err("the expression nests deeper than this service evaluates".to_string());
        }
        self.binary_expression(0, depth)
    }

    /// Parse an expression whose operators bind at least as tightly as `least`.
    fn binary_expression(&mut self, least: u8, depth: usize) -> Result<Expr, String> {
        let mut left = self.unary(depth + 1)?;
        while let Some((operator, binding, consumed)) = self.peek_operator() {
            if binding < least {
                break;
            }
            self.at += consumed;
            self.node()?;
            left = match operator {
                // `in` carries a LIST rather than one operand, so its right-hand side is
                // parsed on its own.
                Operator::Membership { negated } => self.membership(left, negated, depth + 1)?,
                Operator::Infix(op) => Expr::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(self.binary_expression(binding + 1, depth + 1)?),
                },
            };
        }
        Ok(left)
    }

    /// The operator at the cursor: which one it is, how tightly it binds, and how many
    /// tokens it spans.
    fn peek_operator(&self) -> Option<(Operator, u8, usize)> {
        let token = self.tokens.get(self.at)?;
        if let Some(symbol) = token.symbol() {
            let op = match symbol {
                "&&" => BinaryOp::And,
                "||" => BinaryOp::Or,
                "=" | "==" => BinaryOp::Equal,
                "!=" | "<>" => BinaryOp::NotEqual,
                "<" => BinaryOp::Less,
                "<=" => BinaryOp::LessOrEqual,
                ">" => BinaryOp::Greater,
                ">=" => BinaryOp::GreaterOrEqual,
                "=~" => BinaryOp::Matches,
                "+" => BinaryOp::Add,
                "-" => BinaryOp::Subtract,
                "*" => BinaryOp::Multiply,
                "/" => BinaryOp::Divide,
                "%" => BinaryOp::Modulo,
                _ => return None,
            };
            return Some((Operator::Infix(op), precedence(op), 1));
        }
        match token.keyword()?.as_str() {
            "and" => Some((
                Operator::Infix(BinaryOp::And),
                precedence(BinaryOp::And),
                1,
            )),
            "or" => Some((Operator::Infix(BinaryOp::Or), precedence(BinaryOp::Or), 1)),
            "like" => Some((
                Operator::Infix(BinaryOp::Like),
                precedence(BinaryOp::Like),
                1,
            )),
            "in" => Some((
                Operator::Membership { negated: false },
                precedence(BinaryOp::Equal),
                1,
            )),
            "not" => {
                // `not like` and `not in` are the negated forms of the two operators; a bare
                // `not` is the prefix operator and is no infix operator at all.
                match self.tokens.get(self.at + 1).and_then(Token::keyword)?.as_str() {
                    "like" => Some((
                        Operator::Infix(BinaryOp::NotLike),
                        precedence(BinaryOp::Like),
                        2,
                    )),
                    "in" => Some((
                        Operator::Membership { negated: true },
                        precedence(BinaryOp::Equal),
                        2,
                    )),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Parse the list of an `in` / `not in` test, the operator having been consumed.
    fn membership(&mut self, left: Expr, negated: bool, depth: usize) -> Result<Expr, String> {
        let bracketed = self.tokens.get(self.at).and_then(Token::symbol) == Some("[");
        if bracketed {
            self.at += 1;
        }
        let mut list: Vec<Expr> = Vec::new();
        loop {
            if self.tokens.get(self.at).and_then(Token::symbol) == Some("]") {
                self.at += 1;
                break;
            }
            if self.at >= self.tokens.len() {
                if bracketed {
                    return Err("the in list is not closed".to_string());
                }
                break;
            }
            list.push(self.binary_expression(precedence(BinaryOp::Equal) + 1, depth + 1)?);
            if self.tokens.get(self.at).and_then(Token::symbol) == Some(",") {
                self.at += 1;
                continue;
            }
            if !bracketed {
                break;
            }
        }
        Ok(Expr::In {
            expr: Box::new(left),
            list,
            negated,
        })
    }

    /// Parse one operand, with any prefix operators it carries.
    fn unary(&mut self, depth: usize) -> Result<Expr, String> {
        if depth > super::MAX_EXPRESSION_DEPTH {
            return Err("the expression nests deeper than this service evaluates".to_string());
        }
        let token = self
            .tokens
            .get(self.at)
            .ok_or_else(|| "the expression ends where a value was required".to_string())?
            .clone();
        if token.symbol() == Some("!") || token.keyword().as_deref() == Some("not") {
            self.at += 1;
            self.node()?;
            return Ok(Expr::Unary {
                op: UnaryOp::Not,
                expr: Box::new(self.unary(depth + 1)?),
            });
        }
        if token.symbol() == Some("-") {
            self.at += 1;
            self.node()?;
            return Ok(Expr::Unary {
                op: UnaryOp::Negate,
                expr: Box::new(self.unary(depth + 1)?),
            });
        }
        self.primary(depth + 1)
    }

    /// Parse one primary: a bracketed expression, a literal, a call or a field.
    fn primary(&mut self, depth: usize) -> Result<Expr, String> {
        let token = self
            .tokens
            .get(self.at)
            .ok_or_else(|| "the expression ends where a value was required".to_string())?
            .clone();
        self.at += 1;
        self.node()?;
        match token {
            Token::Symbol(symbol) if symbol == "(" => {
                let inner = self.expression(depth + 1)?;
                if self.tokens.get(self.at).and_then(Token::symbol) != Some(")") {
                    return Err("a bracketed expression is not closed".to_string());
                }
                self.at += 1;
                Ok(inner)
            }
            Token::Number(number) => Ok(Expr::Literal(Value::Number(number))),
            Token::Text(text) => Ok(Expr::Literal(Value::Text(text))),
            Token::Pattern(pattern) => Ok(Expr::Pattern(compile_pattern(&pattern)?)),
            Token::Word(word) => {
                if self.tokens.get(self.at).and_then(Token::symbol) == Some("(") {
                    self.at += 1;
                    return self.call(&word, depth + 1);
                }
                match word.to_lowercase().as_str() {
                    "true" => Ok(Expr::Literal(Value::Bool(true))),
                    "false" => Ok(Expr::Literal(Value::Bool(false))),
                    "null" => Ok(Expr::Literal(Value::Null)),
                    _ => Ok(Expr::Field(word)),
                }
            }
            Token::Symbol(symbol) => Err(format!(
                "the expression carries {symbol} where a value was required"
            )),
        }
    }

    /// Parse a call's arguments, the opening bracket having been consumed.
    fn call(&mut self, name: &str, depth: usize) -> Result<Expr, String> {
        if !is_known_function(name) {
            return Err(format!(
                "the function {name} has no execution in this service"
            ));
        }
        let mut args: Vec<Expr> = Vec::new();
        let mut wildcard = false;
        loop {
            match self.tokens.get(self.at).and_then(Token::symbol) {
                Some(")") => {
                    self.at += 1;
                    break;
                }
                Some(",") => {
                    self.at += 1;
                    continue;
                }
                // `count(*)` counts the records of the group rather than the values of a
                // field, which is the one place a `*` stands for an argument.
                Some("*") if args.is_empty() => {
                    self.at += 1;
                    wildcard = true;
                    continue;
                }
                _ => {}
            }
            if self.at >= self.tokens.len() {
                return Err(format!("the call to {name} is not closed"));
            }
            args.push(self.expression(depth + 1)?);
        }
        let name = name.to_lowercase();
        // A pattern the query wrote as a LITERAL is compiled where the stage is parsed, the way
        // every other regular expression of a query string is — once, rather than once per
        // record the stage reads.
        let args = if name == REGEX_REPLACE {
            compiled_pattern_operand(args)
        } else {
            args
        };
        Ok(Expr::Call {
            name,
            args,
            wildcard,
        })
    }
}

/// `args` with the pattern operand of a regular-expression replacement compiled, where that
/// operand is a literal the query wrote.
///
/// An operand the query reads OUT OF A RECORD is the caller's data rather than part of the
/// query, so it is compiled where it is matched; a literal that is no regular expression is
/// left as the text it is, and a call matching with it computes nothing
/// ([`scalar::call`]).
fn compiled_pattern_operand(mut args: Vec<Expr>) -> Vec<Expr> {
    let compiled = match args.get(REGEX_REPLACE_PATTERN_OPERAND) {
        Some(Expr::Literal(Value::Text(pattern))) => compile_pattern(pattern).ok(),
        _ => None,
    };
    if let Some(compiled) = compiled {
        args[REGEX_REPLACE_PATTERN_OPERAND] = Expr::Pattern(compiled);
    }
    args
}

/// What a parser read at an operator position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Operator {
    /// One of the infix operators, taking one operand on each side.
    Infix(BinaryOp),
    /// `in` or `not in`, whose right-hand side is a list.
    Membership {
        /// Whether the test is `not in`.
        negated: bool,
    },
}

/// How tightly one operator binds: `or` loosest, then `and`, then the comparisons and
/// matches, then addition, then multiplication — the precedence an expression language gives
/// them.
fn precedence(op: BinaryOp) -> u8 {
    match op {
        BinaryOp::Or => 1,
        BinaryOp::And => 2,
        BinaryOp::Equal
        | BinaryOp::NotEqual
        | BinaryOp::Less
        | BinaryOp::LessOrEqual
        | BinaryOp::Greater
        | BinaryOp::GreaterOrEqual
        | BinaryOp::Like
        | BinaryOp::NotLike
        | BinaryOp::Matches => 3,
        BinaryOp::Add | BinaryOp::Subtract => 4,
        BinaryOp::Multiply | BinaryOp::Divide | BinaryOp::Modulo => 5,
    }
}

/// Compile one regular-expression literal of a query string, under the size bound this
/// service holds a caller's expression to.
pub fn compile_pattern(pattern: &str) -> Result<::regex::Regex, String> {
    ::regex::RegexBuilder::new(pattern)
        .size_limit(MAX_COMPILED_REGEX_BYTES)
        .build()
        .map_err(|error| format!("the regular expression /{pattern}/ is not valid: {error}"))
}

#[cfg(test)]
mod tests {
    use super::{parsed_structure, period, total_ordering, CalendarUnit, Period, Value};

    /// The order a sort places a mixed set of keys in, ascending.
    ///
    /// Source: the collation the CloudWatch Logs Insights `sort` command documents — symbols,
    /// then the chunks that open with digits, ordered by the NUMBER each opens with, then the
    /// remaining symbols and the letters read without case, then the values that are numbers
    /// outright, ordered as numbers.
    const DOCUMENTED_ORDER: [&str; 16] = [
        "!:",
        "#",
        "*%04",
        "0#",
        "5A",
        "111A",
        "2345_",
        "@",
        "@_",
        "A",
        "A9876fghj",
        "a12345hfh",
        "0",
        "1",
        "2",
        "3",
    ];

    /// RULE: the order a sort is driven by places each pair of values the way the documented
    /// collation does, so sorting a shuffled set of them answers that order.
    #[test]
    fn a_sort_orders_values_by_the_documented_collation() {
        // Every pair of the documented order, which is what being an ORDER means: a value
        // standing earlier in it is less than every value standing later.
        for (first, left) in DOCUMENTED_ORDER.iter().enumerate() {
            for right in DOCUMENTED_ORDER.iter().skip(first + 1) {
                let ordering = total_ordering(
                    &Value::Text((*left).to_string()),
                    &Value::Text((*right).to_string()),
                );
                assert_eq!(
                    ordering,
                    std::cmp::Ordering::Less,
                    "case {left:?} before {right:?}: expected Less, got {ordering:?}"
                );
            }
        }
        // Sorting the set in any order answers the documented one, and the comparison is
        // antisymmetric, so the reverse of a descending sort is the same sequence.
        let mut shuffled: Vec<Value> = DOCUMENTED_ORDER
            .iter()
            .rev()
            .map(|value| Value::Text((*value).to_string()))
            .collect();
        shuffled.sort_by(total_ordering);
        let sorted: Vec<String> = shuffled.iter().map(Value::rendered).collect();
        assert_eq!(
            sorted,
            DOCUMENTED_ORDER
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<String>>(),
            "case \"the whole set\": expected the documented order, got {sorted:?}"
        );
    }

    /// RULE: a period is a number and the unit it counts — the units below a week counting a
    /// FIXED span and the four calendar units counting periods of the calendar — and text that
    /// is no number and unit is no period.
    #[test]
    fn a_period_is_read_as_its_number_and_the_unit_it_counts() {
        // (case, the text, the period it is written as)
        let cases: [(&str, &str, Option<Period>); 14] = [
            ("milliseconds", "500ms", Some(Period::Fixed(500))),
            ("seconds", "30s", Some(Period::Fixed(30_000))),
            ("no unit at all, which counts minutes", "5", Some(Period::Fixed(300_000))),
            ("minutes", "5m", Some(Period::Fixed(300_000))),
            ("hours", "2h", Some(Period::Fixed(7_200_000))),
            ("days", "1d", Some(Period::Fixed(86_400_000))),
            (
                "weeks",
                "1w",
                Some(Period::Calendar {
                    unit: CalendarUnit::Week,
                    count: 1,
                }),
            ),
            (
                "months",
                "1mo",
                Some(Period::Calendar {
                    unit: CalendarUnit::Month,
                    count: 1,
                }),
            ),
            (
                "quarters",
                "1q",
                Some(Period::Calendar {
                    unit: CalendarUnit::Quarter,
                    count: 1,
                }),
            ),
            (
                "years",
                "1y",
                Some(Period::Calendar {
                    unit: CalendarUnit::Year,
                    count: 1,
                }),
            ),
            (
                "several of a calendar unit",
                "2w",
                Some(Period::Calendar {
                    unit: CalendarUnit::Week,
                    count: 2,
                }),
            ),
            ("a fraction of a calendar unit, which is no period", "1.5mo", None),
            ("a unit the language does not write", "1x", None),
            ("text that is no period at all", "soon", None),
        ];
        for (case, text, expected) in cases {
            let read = period(text);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: a calendar period buckets an instant by the period it falls IN, so its floor is that
    /// period's own start and its ceiling the start of the next.
    #[test]
    fn a_calendar_period_floors_to_the_start_of_the_period_an_instant_falls_in() {
        // 2026-02-10T04:05:06.007Z, a Tuesday in the first quarter.
        let instant = 1_770_696_306_007;
        // (case, the period, the start of the bucket it falls in, the start of the next)
        let cases: [(&str, &str, &str, &str); 6] = [
            ("a day, which is a fixed span", "1d", "2026-02-10 00:00:00.000", "2026-02-11 00:00:00.000"),
            ("a week, which opens on a Sunday", "1w", "2026-02-08 00:00:00.000", "2026-02-15 00:00:00.000"),
            ("a month", "1mo", "2026-02-01 00:00:00.000", "2026-03-01 00:00:00.000"),
            ("a quarter", "1q", "2026-01-01 00:00:00.000", "2026-04-01 00:00:00.000"),
            ("a year", "1y", "2026-01-01 00:00:00.000", "2027-01-01 00:00:00.000"),
            (
                "several months, counted from the start of the year",
                "2mo",
                "2026-01-01 00:00:00.000",
                "2026-03-01 00:00:00.000",
            ),
        ];
        for (case, text, floor, next) in cases {
            let read = period(text).unwrap_or_else(|| panic!("case {case:?}: {text} is a period"));
            let floored = read.floor(instant).map(super::super::format_timestamp);
            let ceiled = read.next(instant).map(super::super::format_timestamp);
            assert_eq!(
                floored.as_deref(),
                Some(floor),
                "case {case:?}: expected the bucket {floor:?}, got {floored:?}"
            );
            assert_eq!(
                ceiled.as_deref(),
                Some(next),
                "case {case:?}: expected the next bucket {next:?}, got {ceiled:?}"
            );
        }
    }

    /// RULE: the text of a field holds a structure when it writes one as JSON — with the two
    /// relaxations this service admits — and holds none when it departs from JSON in any other
    /// way, however long or deeply nested the text is.
    #[test]
    fn a_structure_is_read_from_json_and_from_the_two_relaxations_of_it() {
        // (case, the text, the structure it holds — `None` where it holds none)
        let cases: Vec<(&str, String, Option<String>)> = vec![
            (
                "an object",
                r#"{"k":"v"}"#.to_string(),
                Some(r#"{"k":"v"}"#.to_string()),
            ),
            ("a list", "[1,2]".to_string(), Some("[1,2]".to_string())),
            (
                "blanks around a document",
                "  {\"k\":\"v\"} ".to_string(),
                Some(r#"{"k":"v"}"#.to_string()),
            ),
            (
                "single-quoted strings",
                "{'k':'v'}".to_string(),
                Some(r#"{"k":"v"}"#.to_string()),
            ),
            (
                "a comma after the last member",
                r#"{"k":"v",}"#.to_string(),
                Some(r#"{"k":"v"}"#.to_string()),
            ),
            (
                "a comma after the last element",
                "[1,2,]".to_string(),
                Some("[1,2]".to_string()),
            ),
            (
                "both relaxations at once, nested",
                "{'outer':{'inner':[1,2,],},}".to_string(),
                Some(r#"{"outer":{"inner":[1,2]}}"#.to_string()),
            ),
            (
                "a quote the single-quoted string escapes",
                r#"{'k':'it\'s'}"#.to_string(),
                Some(r#"{"k":"it's"}"#.to_string()),
            ),
            (
                "a double quote inside a single-quoted string",
                "{'k':'say \"hi\"'}".to_string(),
                Some(r#"{"k":"say \"hi\""}"#.to_string()),
            ),
            (
                "a double quote the single-quoted string already escapes",
                r#"{'k':'a\"b'}"#.to_string(),
                Some(r#"{"k":"a\"b"}"#.to_string()),
            ),
            (
                "an escaped backslash before a quote",
                r#"{'k':'a\\'}"#.to_string(),
                Some(r#"{"k":"a\\"}"#.to_string()),
            ),
            (
                "a comma inside a string, which closes nothing",
                r#"{"k":"a,b"}"#.to_string(),
                Some(r#"{"k":"a,b"}"#.to_string()),
            ),
            // A key written with no quotes at all is no relaxation this service admits, and
            // neither is a document nothing closes — text that departs from JSON otherwise
            // holds no structure.
            ("an unquoted key", r#"{k:"v"}"#.to_string(), None),
            ("a truncated document", r#"{"k":"v""#.to_string(), None),
            (
                "a single-quoted string nothing closes",
                "{'k':'v}".to_string(),
                None,
            ),
            ("text that is no JSON", "plain words".to_string(), None),
            ("a bare scalar, which has no member", "42".to_string(), None),
            ("the empty text", String::new(), None),
            (
                "a comma where no member follows and none stood before",
                "{,}".to_string(),
                None,
            ),
            // Long and deep text: the reading is one pass with no recursion of its own, so
            // what bounds these is what `serde_json` admits — a long document is the document
            // it writes, and one nested deeper than that reader admits holds no structure.
            (
                "a long list carrying a comma after its last element",
                format!("[{}1,]", "1,".repeat(2_000)),
                Some(format!("[{}1]", "1,".repeat(2_000))),
            ),
            (
                "nesting deeper than a reader admits",
                format!("{}{}", "[".repeat(2_000), "]".repeat(2_000)),
                None,
            ),
        ];
        for (case, text, expected) in cases {
            let held = parsed_structure(&text).map(|structure| structure.to_string());
            assert_eq!(
                held.as_deref(),
                expected.as_deref(),
                "case {case:?}: expected {expected:?}, got {held:?}"
            );
        }
    }
}
