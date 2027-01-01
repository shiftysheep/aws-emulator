// SPDX-License-Identifier: CC0-1.0

//! The Glue DATA QUALITY library a cluster's Spark runtime provides to a submitted program.
//!
//! "The Amazon EMR release … determines the version of the open-source application packages
//! installed on the cluster" (`RunJobFlow$ReleaseLabel` doc), and a release that installs Spark
//! installs that engine's own Python runtime — which, beside the `pyspark` package
//! ([`super::spark_runtime`]), carries the Glue Data Quality library a program evaluates a
//! ruleset through. So a `spark-submit` of a program that imports it finds it, exactly as one
//! importing `pyspark` finds that, and a cluster whose release bundles no Spark has no Spark
//! runtime to find either in.
//!
//! # What the library does, and what it does not
//!
//! Nothing here is synthesised. The library is ordinary Python, handed to the contained
//! interpreter as modules on the program's import path, and an evaluation it performs is
//! really performed:
//!
//! * the rules are read out of the ruleset's own DQDL text and DECIDED over the frame's own
//!   rows — a row count counts the rows the program computed, a completeness counts the rows
//!   in which the column holds a value, a uniqueness counts the values occurring once — and a
//!   rule whose truth those rows cannot decide raises, so the step FAILS carrying that error
//!   rather than reporting a verdict nothing computed;
//! * the result is PUBLISHED to AWS Glue through the SDK the runtime supplies the guest
//!   (`PublishDataQualityResultV2`), signed as the role the step runs as, so the `ResultId` it
//!   answers with is a result that service really holds and every Glue read of a data quality
//!   result resolves it. A role that may not reach the data quality runtime configuration
//!   publishes nothing: Glue refuses the call, the evaluation keeps the per-rule outcomes it
//!   computed and answers no `ResultId`, and the work goes on — so no Glue read lists a result
//!   for it.
//!
//! # Bounds and containment
//!
//! Neither is here: both are the interpreter's, in host code the program cannot reach — the
//! deadline, the step budget, the memory ceiling, the recursion limit and the output cap one
//! run of a step's application is given ([`super::spark_step_run`]), and the native-module
//! allow-list of the engine itself. What this module adds is how much of a ruleset's text one
//! reading walks, which is text the caller wrote.

use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::package::PackageModule;

/// WHERE an evaluation this library performs RAN, as the publish identifies it: "a map of
/// platform-specific identifiers, such as cluster, application, workgroup, or project IDs,
/// that identify where the data quality evaluation ran"
/// (`PublishDataQualityResultV2$Dimensions`).
///
/// For an evaluation performed by a step's application those identifiers are the cluster it
/// ran on and the step that submitted it; for one performed by another compute of this
/// workspace they are that compute's own, which is why this carries the identifiers rather
/// than naming any one platform's.
#[derive(Debug, Clone, Copy)]
pub struct DataQualitySite<'a> {
    /// Each identifier as `(dimension, value)`, in the order the publish carries them. An
    /// identifier whose value is empty is one the environment does not know, and is published
    /// as no dimension at all.
    pub identifiers: &'a [(&'a str, &'a str)],
}

/// The dimension the CLUSTER an evaluation ran on is identified under (`Cluster$Id`), and the
/// one the STEP whose application performed it is (`Step$Id`).
pub const CLUSTER_DIMENSION: &str = "cluster";
/// See [`CLUSTER_DIMENSION`].
pub const STEP_DIMENSION: &str = "step";

/// The modules the Glue Data Quality library is, as `(module path, source)` pairs — the form
/// every embedded-interpreter caller hands its modules over in.
///
/// `site` is what the publish of an evaluation identifies as where it ran, rendered into the
/// library's own environment module ([`environment_source`]) the way the Spark runtime renders
/// what the environment states about itself: the guest reads it off that module rather than
/// being handed it per call, because it is a fact of the environment and not of any one
/// evaluation.
#[must_use]
pub fn data_quality_modules(site: DataQualitySite<'_>) -> Vec<PackageModule> {
    [
        ("awsdataquality/__init__.py", PACKAGE_SOURCE.to_string()),
        ("awsdataquality/environment.py", environment_source(site)),
        ("awsdataquality/dqdl.py", DQDL_SOURCE.to_string()),
        ("awsdataquality/evaluation.py", EVALUATION_SOURCE.to_string()),
        ("awsdataquality/transforms.py", TRANSFORMS_SOURCE.to_string()),
    ]
    .into_iter()
    .map(|(path, source)| PackageModule {
        path: path.to_string(),
        source,
    })
    .collect()
}

/// `awsdataquality.environment`: the identifiers a publish of this environment's evaluations
/// carries.
///
/// Rendered through the JSON encoder, so a cluster or step id reaches the module as the string
/// literal it is whatever it holds; an identifier the environment does not know is left out
/// rather than published as an empty one.
fn environment_source(site: DataQualitySite<'_>) -> String {
    let mut rendered = String::from(ENVIRONMENT_SOURCE);
    rendered.push_str("DIMENSIONS = {\n");
    for (dimension, identifier) in site.identifiers {
        if identifier.is_empty() {
            continue;
        }
        rendered.push_str(&format!(
            "    {}: {},\n",
            ::serde_json::Value::String((*dimension).to_string()),
            ::serde_json::Value::String((*identifier).to_string())
        ));
    }
    rendered.push_str("}\n");
    rendered
}

/// The doc comment [`environment_source`] builds `awsdataquality/environment.py` from.
const ENVIRONMENT_SOURCE: &str = r#""""Where an evaluation this runtime performs runs, as its published result identifies it."""

# The platform-specific identifiers that identify WHERE a data quality evaluation ran, which
# is what a published result carries as its dimensions: the cluster the evaluation ran on and
# the step whose application performed it.
"#;

/// `awsdataquality`: the names a program imports from the library itself.
const PACKAGE_SOURCE: &str = r#"
"""The Glue Data Quality library, as this cluster's Spark runtime provides it."""

from awsdataquality.evaluation import (
    DataQualityEvaluation,
    EvaluateDataQuality,
    evaluate_data_quality,
)

__all__ = ["EvaluateDataQuality", "DataQualityEvaluation", "evaluate_data_quality"]
"#;

/// `awsdataquality.transforms`: the module the data quality TRANSFORM is imported from, which
/// is the name the library's transform is documented under.
const TRANSFORMS_SOURCE: &str = r#"
"""The data quality transform, under the module a transform is imported from."""

from awsdataquality.evaluation import EvaluateDataQuality

__all__ = ["EvaluateDataQuality"]
"#;

/// `awsdataquality.dqdl`: reading a ruleset's own text, and deciding one of its rules over the
/// rows of a dataset.
///
/// The rule types it reads are the ones the rows DECIDE, which are the same ones this
/// workspace's own evaluation of a ruleset over a table decides
/// (`service_com_amazonaws_glue_awsglue::state::evaluate_dqdl_rule`), so one rule means the
/// same thing whichever of the two evaluates it — and the metric a check measures is reported
/// under the same name. A rule of any other type is one this library cannot decide, and it
/// says so rather than claiming a pass or a fail nothing computed.
const DQDL_SOURCE: &str = r##"
"""Reading a DQDL ruleset, and deciding one of its rules over the rows of a dataset."""

# How many characters of ONE ruleset this reading walks, how many tokens it reads out of ONE
# rule, and how deep the brackets of a rule list may nest: all three are text the caller wrote,
# so what reading it costs is bounded here rather than by that text. The walk never recurses,
# so the nesting a caller writes costs no stack either.
MAX_CHARS_READ = 65536
MAX_RULE_TOKENS = 1000
MAX_NESTING = 32

# How a ruleset declares the rules it holds.
RULES_KEYWORD = "Rules"

# The namespace a metric of the whole dataset is reported under, the one a metric of a single
# column is reported under, and how long such a name may be: the key of the map that carries
# it is a name of at most this many characters, so a metric whose name would run past it is
# left unreported rather than reported under a name cut to fit.
DATASET_METRIC_PREFIX = "Dataset.*."
COLUMN_METRIC_PREFIX = "Column."
MAX_METRIC_NAME = 255

# The metrics the rule types below measure, each named after the metric it is a condition on.
METRIC_ROW_COUNT = "RowCount"
METRIC_COLUMN_COUNT = "ColumnCount"
METRIC_COMPLETENESS = "Completeness"
METRIC_UNIQUENESS = "Uniqueness"
METRIC_DISTINCT_VALUES_COUNT = "DistinctValuesCount"
METRIC_MINIMUM = "Minimum"
METRIC_MAXIMUM = "Maximum"


class UndecidableRule(Exception):
    """A rule whose truth the rows handed in cannot decide."""


class Dataset(object):
    """The rows one evaluation decides its rules over.

    `columns` are the columns the frame declares, in declaration order; `rows` holds one entry
    per row, carrying one cell per column — None for a cell holding no value, and the cell's
    own text otherwise, which is what a condition on the values is read against.
    """

    def __init__(self, columns, rows):
        self.columns = [str(column) for column in columns]
        self.rows = list(rows)

    def position(self, column):
        """Which cell of a row belongs to `column`, matched folded the way a frame's own
        column reference matches one, or None where the frame declares no such column."""
        wanted = str(column).strip().lower()
        for index, declared in enumerate(self.columns):
            if declared.strip().lower() == wanted:
                return index
        return None

    def declared(self, column):
        """The column's name as the FRAME declares it, which is the name its metric carries."""
        position = self.position(column)
        return None if position is None else self.columns[position]

    def cells(self, column):
        """The cells of one column, in row order, or None where there is no such column."""
        position = self.position(column)
        if position is None:
            return None
        held = []
        for row in self.rows:
            held.append(row[position] if position < len(row) else None)
        return held


def rules_of(ruleset):
    """The rules the DQDL text `ruleset` declares, each as its author wrote it.

    A ruleset declares its rules as one comma-separated list introduced by `Rules = [ ... ]`,
    so the rules are the entries of THAT list: a comma separating one rule from the next sits
    at the list's own level, while one inside a rule's own brackets or quoted text belongs to
    that rule. A comment runs from `#` to the end of its line and declares nothing. Text no
    rule list can be read out of declares no rule at all: no list, one left unterminated by a
    truncated text, one past the characters this reading walks, or one nested past its limit.
    """
    text = str(ruleset or "")[:MAX_CHARS_READ]
    opened = _rule_list_at(text)
    if opened is None:
        return []
    rules = []
    entry = []
    depth = 0
    quote = ""
    escaped = False
    in_comment = False
    index = opened
    while index < len(text):
        char = text[index]
        index += 1
        if in_comment:
            in_comment = char != "\n"
            continue
        if quote:
            entry.append(char)
            if escaped:
                escaped = False
            elif char == "\\":
                escaped = True
            elif char == quote:
                quote = ""
            continue
        if char in ('"', "'"):
            quote = char
            entry.append(char)
            continue
        if char == "#":
            in_comment = True
            continue
        if char in "[({":
            depth += 1
            if depth > MAX_NESTING:
                # Nested deeper than a rule's own operands are written: text this reading does
                # not follow, so it declares no rule rather than part of one.
                return []
            entry.append(char)
            continue
        if char in "])}":
            if depth == 0:
                # The list's own close ends the rules it declares.
                held = "".join(entry).strip()
                if held:
                    rules.append(held)
                return rules
            depth -= 1
            entry.append(char)
            continue
        if char == "," and depth == 0:
            held = "".join(entry).strip()
            if held:
                rules.append(held)
            entry = []
            continue
        entry.append(char)
    # A list left unterminated declares no rule: the text is not one this reading can read a
    # rule list out of.
    return []


def _rule_list_at(text):
    """Where the rule list OPENS in `text`: the index just past its `[`, or None for text
    that declares no rule list.

    The keyword opens a list only where it stands on its own, so a match a word character
    precedes is the tail of a longer word and opens nothing.
    """
    at = 0
    while True:
        found = text.find(RULES_KEYWORD, at)
        if found < 0:
            return None
        at = found + len(RULES_KEYWORD)
        before = text[found - 1] if found else ""
        if before and (before.isalnum() or before == "_"):
            continue
        rest = text[at:].lstrip()
        if not rest.startswith("="):
            continue
        after = rest[1:].lstrip()
        if not after.startswith("["):
            continue
        return len(text) - len(after) + 1


def decide(rule, dataset):
    """Whether `dataset` satisfies the DQDL rule `rule`, and the metric the check measured.

    Answers `(passed, metric)`, the metric being a `(name, value)` pair for a rule type that
    measures one over the data and None for one decided without measuring any — a statement
    about the SCHEMA, or a condition each row either satisfies or does not. Raises
    `UndecidableRule` for a rule these rows cannot decide.
    """
    tokens = _tokens(rule)
    if not tokens:
        raise UndecidableRule("the rule %r states nothing to decide" % (str(rule),))
    kind, rest = tokens[0], tokens[1:]
    if kind[0] != "word":
        raise UndecidableRule("the rule %r names no rule type" % (str(rule),))
    named = kind[1].lower()
    if named == "rowcount":
        count = float(len(dataset.rows))
        return (
            _numeric_condition(rest, rule).admits(count),
            _dataset_metric(METRIC_ROW_COUNT, count),
        )
    if named == "columncount":
        count = float(len(dataset.columns))
        return (
            _numeric_condition(rest, rule).admits(count),
            _dataset_metric(METRIC_COLUMN_COUNT, count),
        )
    if named == "columnexists":
        column, rest = _column_of(rest, rule)
        _nothing_further(rest, rule)
        # Decided off the frame's own SCHEMA, so this check measures nothing over the rows.
        return (dataset.position(column) is not None, None)
    if named in ("iscomplete", "isunique"):
        column, rest = _column_of(rest, rule)
        _nothing_further(rest, rule)
        cells = _cells_of(dataset, column, rule)
        metric = METRIC_COMPLETENESS if named == "iscomplete" else METRIC_UNIQUENESS
        measured = completeness(cells) if named == "iscomplete" else uniqueness(cells)
        return (measured >= 1.0, _column_metric(dataset, column, metric, measured))
    if named in ("completeness", "uniqueness", "distinctvaluescount"):
        column, rest = _column_of(rest, rule)
        cells = _cells_of(dataset, column, rule)
        if named == "completeness":
            metric, measured = METRIC_COMPLETENESS, completeness(cells)
        elif named == "uniqueness":
            metric, measured = METRIC_UNIQUENESS, uniqueness(cells)
        else:
            metric, measured = METRIC_DISTINCT_VALUES_COUNT, float(distinct_values(cells))
        return (
            _numeric_condition(rest, rule).admits(measured),
            _column_metric(dataset, column, metric, measured),
        )
    if named == "columnvalues":
        column, rest = _column_of(rest, rule)
        cells = _cells_of(dataset, column, rule)
        condition = _value_condition(rest, rule)
        # A condition bounding the column's values from one side is decided by the EXTREMUM on
        # that side, so that extremum is what checking such a rule measures over the rows.
        metric = None
        bounding = condition.bounding_extremum(cells)
        if bounding is not None:
            metric = _column_metric(dataset, column, bounding[0], bounding[1])
        return (all(condition.admits(cell) for cell in cells), metric)
    raise UndecidableRule(
        "this runtime decides no rule of the type %r, which %r states" % (kind[1], str(rule))
    )


def completeness(cells):
    """The fraction of rows in which the column holds a value. A column of no rows at all is
    complete: nothing is missing."""
    if not cells:
        return 1.0
    held = len([cell for cell in cells if cell is not None])
    return float(held) / float(len(cells))


def uniqueness(cells):
    """The fraction of the column's values occurring exactly once, over the values it really
    holds — a cell holding no value is no value of the column. A column holding none is
    unique."""
    held = [cell for cell in cells if cell is not None]
    if not held:
        return 1.0
    occurrences = {}
    for value in held:
        occurrences[value] = occurrences.get(value, 0) + 1
    once = len([count for count in occurrences.values() if count == 1])
    return float(once) / float(len(held))


def distinct_values(cells):
    """How many distinct values the column holds, a cell holding no value counting as none."""
    return len(set(cell for cell in cells if cell is not None))


def _cells_of(dataset, column, rule):
    cells = dataset.cells(column)
    if cells is None:
        raise UndecidableRule(
            "the dataset declares no column %r, which the rule %r is about"
            % (str(column), str(rule))
        )
    return cells


def _dataset_metric(metric, value):
    """A metric of the WHOLE dataset, under the name such a metric is reported by."""
    return _metric_named("%s%s" % (DATASET_METRIC_PREFIX, metric), value)


def _column_metric(dataset, column, metric, value):
    """A metric of ONE column, under the column's name as the frame declares it."""
    declared = dataset.declared(column)
    if declared is None:
        return None
    return _metric_named("%s%s.%s" % (COLUMN_METRIC_PREFIX, declared, metric), value)


def _metric_named(name, value):
    if not 1 <= len(name) <= MAX_METRIC_NAME:
        return None
    return (name, float(value))


def _column_of(tokens, rule):
    """The column a rule names — a rule addresses one by a quoted name — and the rest of its
    tokens."""
    if not tokens or tokens[0][0] != "text":
        raise UndecidableRule("the rule %r names no column" % (str(rule),))
    return (tokens[0][1], tokens[1:])


def _nothing_further(rest, rule):
    """A rule type whose whole statement is its column says nothing about text that follows
    it, and DQDL does put clauses there, so anything left over is a rule this reading cannot
    decide rather than one that failed."""
    if rest:
        raise UndecidableRule(
            "the rule %r states more than this runtime reads of its type" % (str(rule),)
        )


class _Numeric(object):
    """A condition on a NUMBER, as a rule states one after its metric."""

    def __init__(self, comparison=None, against=None, between=None, admitted=None):
        self.comparison = comparison
        self.against = against
        self.between = between
        self.admitted = admitted

    def admits(self, value):
        if self.between is not None:
            # `between <lower> and <upper>` admits the numbers strictly inside the pair: the
            # bounds themselves are what `>=` and `<=` are for.
            return self.between[0] < value < self.between[1]
        if self.admitted is not None:
            return value in self.admitted
        return _compares(value, self.comparison, self.against)


class _Values(object):
    """A condition on a column's VALUES, which a rule states over numbers or over text."""

    def __init__(self, numeric=None, admitted=None, matches=None, negated=False):
        self.numeric = numeric
        self.admitted = admitted
        self.matches = matches
        self.negated = negated

    def admits(self, cell):
        # A cell holding NO value satisfies no condition on the values: there is none to
        # satisfy it.
        if cell is None:
            return False
        if self.numeric is not None:
            number = _as_number(cell)
            return number is not None and self.numeric.admits(number)
        if self.admitted is not None:
            return (cell in self.admitted) != self.negated
        return (cell == self.matches) != self.negated

    def bounding_extremum(self, cells):
        """The extremum of `cells` this condition is decided by, under the name its metric is
        reported by — None for a condition no one value of the column decides, and for a
        column holding no number at all."""
        if self.numeric is None or self.numeric.comparison is None:
            return None
        if self.numeric.comparison in (">", ">="):
            metric = METRIC_MINIMUM
        elif self.numeric.comparison in ("<", "<="):
            metric = METRIC_MAXIMUM
        else:
            return None
        numbers = [_as_number(cell) for cell in cells if cell is not None]
        numbers = [number for number in numbers if number is not None]
        if not numbers:
            return None
        return (metric, min(numbers) if metric == METRIC_MINIMUM else max(numbers))


def _compares(value, comparison, against):
    if comparison in ("=", "=="):
        return value == against
    if comparison in ("!=", "<>"):
        return value != against
    if comparison == ">":
        return value > against
    if comparison == ">=":
        return value >= against
    if comparison == "<":
        return value < against
    if comparison == "<=":
        return value <= against
    return False


def _as_number(text):
    try:
        return float(str(text).strip())
    except (TypeError, ValueError):
        return None


def _number(token, rule):
    if token[0] not in ("word", "text"):
        raise UndecidableRule("the rule %r states no number to compare against" % (str(rule),))
    number = _as_number(token[1])
    if number is None:
        raise UndecidableRule("the rule %r compares against %r, which is no number" % (str(rule), token[1]))
    return number


def _numeric_condition(tokens, rule):
    """The condition `tokens` state on a number."""
    if not tokens:
        raise UndecidableRule("the rule %r states no condition" % (str(rule),))
    head, rest = tokens[0], tokens[1:]
    if head[0] == "operator":
        if len(rest) != 1:
            raise UndecidableRule("the rule %r states no one value to compare against" % (str(rule),))
        return _Numeric(comparison=head[1], against=_number(rest[0], rule))
    if head[0] == "word":
        keyword = head[1].lower()
        if keyword == "between":
            if len(rest) != 3 or rest[1][0] != "word" or rest[1][1].lower() != "and":
                raise UndecidableRule("the rule %r states no span to be inside" % (str(rule),))
            return _Numeric(between=(_number(rest[0], rule), _number(rest[2], rule)))
        if keyword == "in":
            return _Numeric(
                admitted=[_number(("word", entry), rule) for entry in _list_of(rest, rule)]
            )
    raise UndecidableRule(
        "this runtime reads no condition of the form the rule %r states" % (str(rule),)
    )


def _value_condition(tokens, rule):
    """The condition `tokens` state on a column's values."""
    if tokens and tokens[0][0] == "word" and tokens[0][1].lower() == "in":
        return _Values(admitted=_list_of(tokens[1:], rule))
    if tokens and tokens[0][0] == "word" and tokens[0][1].lower() == "not":
        rest = tokens[1:]
        if rest and rest[0][0] == "word" and rest[0][1].lower() == "in":
            return _Values(admitted=_list_of(rest[1:], rule), negated=True)
        raise UndecidableRule(
            "this runtime reads no condition of the form the rule %r states" % (str(rule),)
        )
    # A comparison against one TEXT value, which only equality and inequality are; anything
    # else is a condition on the value read as a number.
    if len(tokens) == 2 and tokens[0][0] == "operator" and tokens[1][0] == "text":
        if tokens[0][1] in ("=", "=="):
            return _Values(matches=tokens[1][1])
        if tokens[0][1] in ("!=", "<>"):
            return _Values(matches=tokens[1][1], negated=True)
        raise UndecidableRule(
            "the rule %r compares text with %r" % (str(rule), tokens[0][1])
        )
    return _Values(numeric=_numeric_condition(tokens, rule))


def _list_of(tokens, rule):
    """The values of a bracketed list, each as the text it was written as."""
    if not tokens or tokens[0][0] != "open":
        raise UndecidableRule("the rule %r opens no list of values" % (str(rule),))
    values = []
    expect_value = True
    for position, token in enumerate(tokens[1:]):
        if token[0] == "close":
            # The list's close must END the rule: a rule carries nothing after the values its
            # condition admits.
            if position + 2 != len(tokens):
                raise UndecidableRule(
                    "the rule %r states more than the values its condition admits" % (str(rule),)
                )
            return values
        if token[0] == "comma" and not expect_value:
            expect_value = True
            continue
        if token[0] in ("word", "text") and expect_value:
            values.append(token[1])
            expect_value = False
            continue
        raise UndecidableRule("the rule %r states no list of values" % (str(rule),))
    raise UndecidableRule("the rule %r leaves its list of values unclosed" % (str(rule),))


# The characters that punctuate a rule rather than belonging to a word of it.
_PUNCTUATION = "\"'[],=!<>"


def _tokens(rule):
    """One rule's text, as its tokens: an unquoted word, a quoted literal's content, a
    comparison operator, a bracket or a comma."""
    text = str(rule)
    tokens = []
    index = 0
    while index < len(text):
        char = text[index]
        index += 1
        if char.isspace():
            continue
        if char in ('"', "'"):
            literal = []
            terminated = False
            escaped = False
            while index < len(text):
                inside = text[index]
                index += 1
                if escaped:
                    literal.append(inside)
                    escaped = False
                elif inside == "\\":
                    escaped = True
                elif inside == char:
                    terminated = True
                    break
                else:
                    literal.append(inside)
            if not terminated:
                raise UndecidableRule(
                    "the rule %r leaves a quoted name unterminated" % (text,)
                )
            tokens.append(("text", "".join(literal)))
        elif char == "[":
            tokens.append(("open", char))
        elif char == "]":
            tokens.append(("close", char))
        elif char == ",":
            tokens.append(("comma", char))
        elif char in "=!<>":
            operator = char
            if index < len(text) and text[index] == "=":
                operator += "="
                index += 1
            elif char == "<" and index < len(text) and text[index] == ">":
                operator += ">"
                index += 1
            tokens.append(("operator", operator))
        else:
            word = [char]
            while index < len(text):
                following = text[index]
                if following.isspace() or following in _PUNCTUATION:
                    break
                word.append(following)
                index += 1
            tokens.append(("word", "".join(word)))
        if len(tokens) > MAX_RULE_TOKENS:
            raise UndecidableRule("the rule %r holds more tokens than one rule states" % (text,))
    return tokens
"##;

/// `awsdataquality.evaluation`: evaluating a ruleset over a frame and PUBLISHING what it came
/// to.
///
/// The transform's signature is the documented one (`frame`, `ruleset`, `publishing_options`,
/// `additional_options` and the transformation's own context and thresholds); the options a
/// caller names are read under whatever spelling it writes them in, because the same option is
/// written both the way the Glue transform names it and the way Python names one.
const EVALUATION_SOURCE: &str = r#"
"""Evaluating a ruleset over a frame, and publishing the result to AWS Glue."""

import time
import uuid

import boto3
from botocore.exceptions import ClientError

from awsdataquality import dqdl
from awsdataquality.environment import DIMENSIONS
from pyspark.sql import DataFrame, Row

# The error code AWS Glue refuses a publish with when the role the work runs as does not hold
# the data quality runtime configuration action. Such a run still evaluates its ruleset and
# still answers its own per-rule outcomes; what it does not get is a result registered in Glue
# Data Quality, so the evaluation reports no result id rather than failing the work.
PUBLISH_DENIED_CODE = "AccessDeniedException"

# `DataQualityRuleResult$Result` of a rule the rows satisfied, and of one they did not.
RULE_PASSED = "PASS"
RULE_FAILED = "FAIL"

# How the rule outcomes read on the frame the transform answers them as.
OUTCOME_PASSED = "Passed"
OUTCOME_FAILED = "Failed"

# The columns of that frame: the rule, how it came out, why it did not pass, and what checking
# it measured.
OUTCOME_COLUMNS = ["Rule", "Outcome", "FailureReason", "EvaluatedMetrics"]

# The options a caller states, each under the spellings one is written in: the member of
# `publishing_options` the Glue transform names it by, and the name a Python caller passes it
# as. A name is matched with its underscores removed and its case folded, so one option is the
# same option however it is spelled.
EVALUATION_CONTEXT_OPTIONS = (
    "dataqualityevaluationcontext",
    "evaluationcontext",
    "context",
)
RULESET_NAME_OPTIONS = ("dataqualityrulesetname", "rulesetname")
PUBLISHING_OPTIONS = (
    "enabledataqualityresultspublishing",
    "resultspublishing",
    "publishresults",
)
DIMENSIONS_OPTIONS = ("dimensions",)
DESCRIPTORS_OPTIONS = ("descriptors",)
TAGS_OPTIONS = ("tags",)


class DataQualityEvaluation(DataFrame):
    """The rule OUTCOMES of one evaluation, as the frame the transform answers them on — one
    row per rule, carrying the rule, how it came out, why it did not pass and what checking it
    measured.

    Beside those rows it carries what the evaluation came to: the per-rule answers as the
    publish records them, the score over them, the context it was published under and the id
    the publish minted. A caller reads one of those under the spelling it uses — the SDK's own
    (`ResultId`) or Python's (`result_id`) — while every other name is the column of the frame
    it names, which is what a frame answers.
    """

    # Those members, under the folded spelling each is read by.
    _MEMBERS = {
        "resultid": "result_id",
        "score": "score",
        "evaluationcontext": "evaluation_context",
        "rulesetname": "ruleset_name",
        "ruleresults": "rule_results",
    }

    def __init__(self, rule_results, score, evaluation_context, ruleset_name, result_id):
        DataFrame.__init__(self, _outcome_rows(rule_results), list(OUTCOME_COLUMNS), 1)
        self.rule_results = rule_results
        self.score = score
        self.evaluation_context = evaluation_context
        self.ruleset_name = ruleset_name
        self.result_id = result_id

    def toDF(self):
        """The outcomes as a frame, which is what this already is — the name a caller holding
        a wrapped frame reaches it through."""
        return self

    def to_df(self):
        return self.toDF()

    def __getattr__(self, name):
        held = self._MEMBERS.get(str(name).replace("_", "").lower())
        # A lookup of a member's OWN name reaches here only where that member is missing, so it
        # is left to the frame to answer rather than looked up again.
        if held is not None and held != str(name):
            return getattr(self, held)
        return DataFrame.__getattr__(self, name)

    def __repr__(self):
        return "DataQualityEvaluation(result_id=%r, score=%r, evaluation_context=%r)" % (
            self.result_id,
            self.score,
            self.evaluation_context,
        )


def _outcome_rows(rule_results):
    """One row per rule, as the frame above carries them."""
    rows = []
    for result in rule_results:
        rows.append(
            Row(
                **{
                    OUTCOME_COLUMNS[0]: result.get("Description") or result.get("Name"),
                    OUTCOME_COLUMNS[1]: (
                        OUTCOME_PASSED if result.get("Result") == RULE_PASSED else OUTCOME_FAILED
                    ),
                    OUTCOME_COLUMNS[2]: result.get("EvaluationMessage") or "",
                    OUTCOME_COLUMNS[3]: result.get("EvaluatedMetrics") or {},
                }
            )
        )
    return rows


class EvaluateDataQuality(object):
    """The data quality transform: it evaluates a ruleset over a frame and publishes what the
    evaluation came to."""

    @classmethod
    def apply(
        cls,
        frame=None,
        ruleset=None,
        publishing_options=None,
        additional_options=None,
        transformation_ctx="",
        info="",
        stageThreshold=0,
        totalThreshold=0,
        **options
    ):
        return evaluate_data_quality(
            frame=frame,
            ruleset=ruleset,
            publishing_options=publishing_options,
            additional_options=additional_options,
            transformation_ctx=transformation_ctx,
            **options
        )

    # The transform is also invoked as a row-wise processor, which is the same evaluation.
    processRows = apply
    process_rows = apply


def evaluate_data_quality(
    frame=None,
    ruleset=None,
    publishing_options=None,
    additional_options=None,
    transformation_ctx="",
    **options
):
    """Evaluate the DQDL `ruleset` over `frame`, publish the result, and answer what it came to.

    The rules are DECIDED over the frame's own rows, and the result is published to AWS Glue
    under the evaluation context the caller named — so the id this answers with is a result
    that service holds. A caller that asked for no publishing gets the evaluation without one.
    """
    dataset = _dataset_of(frame)
    stated = [dict(publishing_options or {}), dict(additional_options or {}), dict(options)]
    context = _named(stated, EVALUATION_CONTEXT_OPTIONS) or transformation_ctx
    if not context:
        raise ValueError(
            "a data quality evaluation names the context its result is published under; this "
            "one named none"
        )
    ruleset_name = _named(stated, RULESET_NAME_OPTIONS)
    started_on = time.time()
    rule_results = _rule_results(ruleset, dataset)
    completed_on = time.time()
    # "Represents the ratio of rules that passed to the total number of rules" — over the rules
    # the ruleset really declares, which is why text none can be read out of is refused above
    # rather than scored as a ruleset nothing evaluated.
    passed = len([result for result in rule_results if result["Result"] == RULE_PASSED])
    score = float(passed) / float(len(rule_results))
    result_id = None
    if _publishes(stated):
        result_id = _published(
            rule_results=rule_results,
            score=score,
            context=str(context),
            ruleset_name=ruleset_name,
            started_on=started_on,
            completed_on=completed_on,
            stated=stated,
        )
    return DataQualityEvaluation(
        rule_results=rule_results,
        score=score,
        evaluation_context=str(context),
        ruleset_name=ruleset_name,
        result_id=result_id,
    )


def _rule_results(ruleset, dataset):
    """The per-rule answers the evaluation produced: one per rule the ruleset declares, in the
    order it declares them.

    A ruleset no rule can be read out of — text declaring no rule list, one left unterminated,
    one past the characters the reading walks or one nested past its limit (`dqdl.rules_of`) —
    is refused rather than evaluated: publishing a score over no rule at all would report an
    evaluation nothing performed.
    """
    rules = dqdl.rules_of(ruleset)
    if not rules:
        raise ValueError(
            "a data quality evaluation is over a ruleset declaring at least one rule; this one "
            "declares none"
        )
    results = []
    for position, rule in enumerate(rules):
        passed, metric = dqdl.decide(rule, dataset)
        # A rule of a ruleset is named by where it stands in that list, since DQDL gives a rule
        # no name of its own, and its description is the rule as its author wrote it.
        result = {
            "Name": "Rule_%d" % (position + 1,),
            "Description": rule,
            "Result": RULE_PASSED if passed else RULE_FAILED,
        }
        if metric is not None:
            result["EvaluatedMetrics"] = {metric[0]: metric[1]}
            if not passed:
                # What the check measured, and that the rule's constraint does not admit it.
                result["EvaluationMessage"] = (
                    "Value: %r does not meet the constraint requirement!" % (metric[1],)
                )
        results.append(result)
    return results


def _published(rule_results, score, context, ruleset_name, started_on, completed_on, stated):
    """Publish the result to AWS Glue, and answer the id it minted for it.

    The call travels the SDK the runtime supplies the guest, signed as the role the work runs
    as, so the result is one that service really holds. The token is drawn per publish: one
    evaluation is one result, so no two of them are recorded as a retry of each other.

    A role that may not reach the data quality runtime configuration publishes nothing: Glue
    refuses the call, the evaluation keeps its own per-rule outcomes and answers no result id,
    and the work goes on. Every other refusal is the caller's to see, so it is raised.
    """
    request = {
        "ClientToken": uuid.uuid4().hex,
        "Dimensions": _dimensions(stated),
        "EvaluationContext": context,
        "Score": score,
        "RuleResults": rule_results,
        "ExecutionStartedOn": started_on,
        "ExecutionCompletedOn": completed_on,
    }
    if ruleset_name:
        request["RulesetName"] = str(ruleset_name)
    descriptors = _named(stated, DESCRIPTORS_OPTIONS)
    if descriptors:
        request["Descriptors"] = dict(descriptors)
    tags = _named(stated, TAGS_OPTIONS)
    if tags:
        request["Tags"] = dict(tags)
    try:
        published = boto3.client("glue").publish_data_quality_result_v2(**request)
    except ClientError as refused:
        if _publish_denied(refused):
            return None
        raise
    return published.get("ResultId")


def _publish_denied(error):
    """Whether `error` is Glue refusing the publish to a role that may not reach the data
    quality runtime configuration."""
    answered = getattr(error, "response", None) or {}
    return (answered.get("Error") or {}).get("Code") == PUBLISH_DENIED_CODE


def _dimensions(stated):
    """The identifiers that identify WHERE this evaluation ran: this environment's own
    (`awsdataquality.environment`), with whatever the caller stated over them."""
    dimensions = dict(DIMENSIONS)
    dimensions.update(dict(_named(stated, DIMENSIONS_OPTIONS) or {}))
    return dict((str(name), str(value)) for name, value in dimensions.items())


def _publishes(stated):
    """Whether the result is published: it is unless the caller asked for no publishing."""
    asked = _named(stated, PUBLISHING_OPTIONS)
    if asked is None:
        return True
    if isinstance(asked, bool):
        return asked
    return str(asked).strip().lower() not in ("false", "0", "no", "off")


def _named(sources, aliases):
    """What the caller stated for an option, under any of the spellings it is written in."""
    for source in sources:
        for name, value in source.items():
            if str(name).replace("_", "").lower() in aliases:
                return value
    return None


def _dataset_of(frame):
    """The rows the evaluation decides its rules over, read off the frame it was handed.

    A frame that is a wrapper around one answers the frame it wraps (`toDF`), which is how
    every frame this runtime can be handed resolves to the rows a rule is decided over.
    """
    if frame is None:
        raise ValueError("a data quality evaluation is over a frame; this one was given none")
    held = frame
    if not hasattr(held, "collect") and hasattr(held, "toDF"):
        held = held.toDF()
    if not hasattr(held, "collect") or not hasattr(held, "columns"):
        raise TypeError(
            "a data quality evaluation is over a frame; %r is none" % (type(frame).__name__,)
        )
    columns = [str(column) for column in held.columns]
    rows = []
    for row in held.collect():
        values = list(row)
        rows.append(
            [
                _cell(values[index]) if index < len(values) else None
                for index in range(len(columns))
            ]
        )
    return dqdl.Dataset(columns, rows)


def _cell(value):
    """One cell as a condition reads it: the value's own text, and None for a cell holding no
    value at all."""
    if value is None:
        return None
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, str):
        return value
    return str(value)
"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// Every module the library supplies is named once and carries source, and the environment
    /// module states the identifiers the publish of an evaluation carries — the cluster it ran
    /// on and the step that performed it — rendered as literals whatever they hold.
    #[test]
    fn the_library_names_each_module_once_and_states_where_an_evaluation_ran() {
        // (case, the identifiers the site carries, what its environment module must state)
        type Case = (&'static str, &'static [(&'static str, &'static str)], Vec<String>);
        let cases: [Case; 4] = [
            (
                "a step of a cluster",
                &[
                    (CLUSTER_DIMENSION, "j-1A2B3C4D5E6F"),
                    (STEP_DIMENSION, "s-0A1B2C3D4E5F"),
                ],
                vec![
                    "\"cluster\": \"j-1A2B3C4D5E6F\"".to_string(),
                    "\"step\": \"s-0A1B2C3D4E5F\"".to_string(),
                ],
            ),
            (
                "a site whose step is not known",
                &[(CLUSTER_DIMENSION, "j-ONLYCLUSTER"), (STEP_DIMENSION, "")],
                vec!["\"cluster\": \"j-ONLYCLUSTER\"".to_string()],
            ),
            (
                "an identifier carrying a quote",
                &[
                    (CLUSTER_DIMENSION, "j-\"quoted\""),
                    (STEP_DIMENSION, "s-plain"),
                ],
                vec!["\"cluster\": \"j-\\\"quoted\\\"\"".to_string()],
            ),
            (
                "a compute of another platform",
                &[("application", "00fabc123"), ("jobRun", "00fdef456")],
                vec![
                    "\"application\": \"00fabc123\"".to_string(),
                    "\"jobRun\": \"00fdef456\"".to_string(),
                ],
            ),
        ];
        for (case, identifiers, stated) in cases {
            let modules = data_quality_modules(DataQualitySite { identifiers });
            let mut paths: Vec<&str> = modules
                .iter()
                .map(|module| module.path.as_str())
                .collect();
            let listed = paths.len();
            paths.sort_unstable();
            paths.dedup();
            assert_eq!(
                paths.len(),
                listed,
                "case {case}: a module is supplied twice, got {paths:?}"
            );
            for module in &modules {
                assert!(
                    !module.source.trim().is_empty(),
                    "case {case}: {} carries no source",
                    module.path
                );
            }
            let environment = modules
                .iter()
                .find(|module| module.path == "awsdataquality/environment.py")
                .map(|module| module.source.clone())
                .unwrap_or_default();
            for held in stated {
                assert!(
                    environment.contains(&held),
                    "case {case}: expected the environment module to state {held:?}, got \
                     {environment:?}"
                );
            }
        }
    }

    /// A site whose step is not known states no step dimension at all, rather than one
    /// identifying the evaluation as having run on an empty step.
    #[test]
    fn an_unknown_identifier_is_left_out_rather_than_published_empty() {
        let rendered = environment_source(DataQualitySite {
            identifiers: &[(CLUSTER_DIMENSION, "j-KNOWN"), (STEP_DIMENSION, "")],
        });
        assert!(
            !rendered.contains("\"step\""),
            "expected no step dimension, got {rendered:?}"
        );
    }
}
