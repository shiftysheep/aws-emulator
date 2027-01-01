// SPDX-License-Identifier: CC0-1.0

//! The SHAPE a command's operand has to have, beyond carrying one at all.
//!
//! A command the query never finished writing is judged where the operand was owed
//! ([`super::missing_operand_failure`]); this module judges the operands that ARE there and are
//! not the operand the command's grammar writes:
//!
//! * a comma-separated list of items has an item on each side of every comma, so a list with a
//!   comma and nothing after it — or nothing before it, or two commas running — is a list the
//!   compiler cannot read, and two operands standing SIDE BY SIDE with nothing between them are
//!   no item of such a list at all;
//! * a clause that names a field (`as <name>`) names one, so a command ending ON that keyword
//!   is a clause the query did not finish writing — and a command whose operand is a list of
//!   FIELD references writes no such clause anywhere, naming the fields it reads and defining
//!   none;
//! * a comparison compares two operands, so an expression ending ON its operator is an
//!   expression the query did not finish writing;
//! * a `filterIndex` comparison is answered from the index a log group keeps over the field it
//!   names, so it is written with one of the operators such an index answers;
//! * the log groups a `SOURCE` command selects by NAME PREFIX are bounded in number, and a
//!   selection naming one prefix past that bound is not a selection the service resolves;
//! * that command's log-group selector selects by the PROPERTIES it names a key for, so a key it
//!   does not define selects no log group at all.
//!
//! WHAT BOUNDS IT: one left-to-right pass over a command's arguments, which are part of a query
//! string the model constrains to `@length(0..10000)`.

use super::QueryCompileFailure;

/// The commands written with a comma-separated LIST, each spelled as [`super::COMMANDS`] spells
/// it.
///
/// Source: the CloudWatch Logs Insights query syntax `StartQuery` refers to, which writes each
/// of these over a list — the fields `fields` and `display` project, the fields a `dedup`
/// deduplicates by, the fields a `sort` orders by, and the aggregations a `stats` folds together
/// with the keys its `by` clause groups them by. Every item of such a list is part of what the
/// command acts on, so a list that names an EMPTY item names something the command cannot act
/// on.
const LIST_COMMANDS: [&str; 5] = [
    "display",
    super::FIELDS,
    super::DEDUP,
    super::SORT,
    super::STATS,
];

/// The commands whose operand is a list of FIELD REFERENCES and of nothing else, each spelled as
/// [`super::COMMANDS`] spells it.
///
/// Source: the CloudWatch Logs Insights query syntax `StartQuery` refers to, which writes `sort`
/// over "the fields to sort by" and `dedup` over the fields whose distinct combinations it keeps
/// the first record of. Each READS the records the stage before it produced and declares nothing,
/// so the clause that names the field a value is assigned to ([`super::AS`]) is no part of either
/// command's grammar.
const FIELD_LIST_COMMANDS: [&str; 2] = [super::DEDUP, super::SORT];

/// The failure a command written over a comma-separated LIST is refused with when two of its
/// operands stand side by side with nothing between them — `None` for a command written with no
/// such list and for every list whose items are separated as the grammar separates them.
///
/// The items of such a list are separated by its COMMAS, and inside one item the grammar reads an
/// operator or one of the keywords the command's own clauses open with
/// ([`super::functions::CLAUSE_WORDS`]) between two operands. Two operands with nothing but blank
/// space between them are therefore nothing the grammar writes: the parse reads the first of them
/// and stops at the second ([`super::stopped_at`]), which is the symbol the refusal names and
/// places.
///
/// What counts as ONE operand is [`items`]: a call's arguments are that call's own and are read by
/// the grammar of the call ([`super::functions`]), and a quoted field name is one reference
/// however much white space its name carries, so neither is two operands here. A quoted STRING is
/// text of the caller's own rather than an operand, so it is blanked before the scan
/// ([`super::functions::masked_literals`]), which keeps every offset. `query` is the whole query
/// the compiler read, which is the text that place is a place in.
pub(super) fn unseparated_item(
    query: &str,
    command: &str,
    arguments: &str,
    arguments_offset: usize,
) -> Option<QueryCompileFailure> {
    if !LIST_COMMANDS.contains(&command) {
        return None;
    }
    let masked = super::functions::masked_literals(command, arguments);
    let written = items(&masked);
    for pair in written.windows(2) {
        let [earlier, item] = pair else { continue };
        // An item the grammar separates from the next: one ending ON a separator or an operator,
        // and one the next opens with, each of which writes what stands between two operands.
        if ends_an_item(&earlier.text)
            || opens_after_an_item(&item.text)
            || is_clause_word(&earlier.text)
            || is_clause_word(&item.text)
        {
            continue;
        }
        return Some(super::stopped_at(
            query,
            format!("The {command} command separates the items of its list with commas."),
            arguments_offset + item.offset,
        ));
    }
    None
}

/// The operands of a command's list, each as the text it is written in and where it starts inside
/// the command's arguments.
///
/// An operand is a run of non-blank text, with two things it carries whole: the arguments a call
/// stands between its brackets, which may be written with blanks of their own
/// (`bin(5 m)`), and a quoted field name, which is one reference however much white space the name
/// carries (`o.\`odd key\``). That grouping is what separates this from the whitespace tokens the
/// rest of the module reads a command's words as ([`super::tokens`]), which splits both of those
/// into several words.
fn items(arguments: &str) -> Vec<Item> {
    let characters: Vec<char> = arguments.chars().collect();
    let mut found: Vec<Item> = Vec::new();
    let mut current = String::new();
    let mut offset = 0usize;
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    for (index, character) in characters.iter().copied().enumerate() {
        match quote {
            Some(open) => {
                current.push(character);
                if character == open {
                    quote = None;
                }
                continue;
            }
            None => {
                if character == '`' {
                    quote = Some('`');
                    if current.is_empty() {
                        offset = index;
                    }
                    current.push(character);
                    continue;
                }
            }
        }
        if character.is_whitespace() && depth == 0 {
            if !current.is_empty() {
                found.push(Item {
                    text: std::mem::take(&mut current),
                    offset,
                });
            }
            continue;
        }
        if matches!(character, '(' | '[') {
            depth = depth.saturating_add(1);
        } else if matches!(character, ')' | ']') {
            depth = depth.saturating_sub(1);
        }
        if current.is_empty() {
            offset = index;
        }
        current.push(character);
    }
    if !current.is_empty() {
        found.push(Item {
            text: current,
            offset,
        });
    }
    found
}

/// One operand of a command's list ([`items`]).
struct Item {
    text: String,
    offset: usize,
}

/// Whether `text` ends where the grammar writes something between two operands: a separator of the
/// list, or an operator the next operand is an operand OF. A closing bracket or quote ends the
/// operand itself, so neither of those stands between two.
fn ends_an_item(text: &str) -> bool {
    text.chars().next_back().is_some_and(is_between_operands)
}

/// The same for `text` opening with one, which is the other way a list writes the separator
/// between two of its items (`fields a ,b`).
fn opens_after_an_item(text: &str) -> bool {
    text.chars().next().is_some_and(is_between_operands)
}

/// Whether `character` is a character the query language writes BETWEEN two operands: the
/// separator of a list and the operators an expression joins operands with, as the query-syntax
/// documentation writes them. A character a NAME is written from ([`super::is_word_character`]) is
/// part of one operand, and so are the brackets and quotes that delimit one.
fn is_between_operands(character: char) -> bool {
    matches!(
        character,
        ',' | '=' | '!' | '<' | '>' | '~' | '+' | '-' | '*' | '/' | '%' | '|' | '&' | ':'
    )
}

/// Whether `word` is a KEYWORD of a command's own grammar rather than an operand of it, however
/// the query cased it ([`super::functions::CLAUSE_WORDS`]) and whatever separator it is written
/// against (`sort crew asc, rank desc` writes the order of one key against the separator opening
/// the next).
fn is_clause_word(word: &str) -> bool {
    let bare = word.trim_matches(is_between_operands);
    super::functions::CLAUSE_WORDS
        .iter()
        .any(|keyword| bare.eq_ignore_ascii_case(keyword))
}

/// The failure a command whose operand is a list of FIELD references is refused with when it
/// writes the clause that names a field a value is assigned to — `None` for every other command
/// and for one whose field list carries no such clause.
///
/// Those commands ([`FIELD_LIST_COMMANDS`]) read the fields they name and define none, so the
/// grammar reads no `as` clause there at all: the parse stops ON that keyword, the symbol the
/// refusal names and places ([`super::stopped_at`]). `query` is the whole query the compiler read,
/// which is the text that place is a place in.
pub(super) fn alias_in_a_field_list(
    query: &str,
    command: &str,
    arguments: &str,
    arguments_offset: usize,
) -> Option<QueryCompileFailure> {
    if !FIELD_LIST_COMMANDS.contains(&command) {
        return None;
    }
    let masked = super::functions::masked_literals(command, arguments);
    let keyword = super::tokens(&masked)
        .into_iter()
        .find(|token| token.text.eq_ignore_ascii_case(super::AS))?;
    Some(super::stopped_at(
        query,
        format!("The {command} command names the fields it reads and defines none."),
        arguments_offset + keyword.offset,
    ))
}

/// The failure a `filterIndex` command is refused with when its comparison is written with an
/// operator the field's index does not answer — `None` for a command comparing with one it does.
///
/// That command "filters on a field that is indexed" and is answered FROM that index, which holds
/// the records each VALUE of the field stands in: an index answers which records carry a value
/// ([`INDEX_FILTER_OPERATOR`]) and which carry one of a list of them
/// (`filterIndex <field> in [<value>, …]`), and no other comparison can be read off it. The grammar
/// therefore reads only those two where the comparison's operator stands, so any other operator is
/// a symbol the parse STOPS on: the failure carries no sentence of its own and the caller states it
/// as that symbol and where it sits, the way every syntax fault of this module is stated. The
/// modelled detail beside it carries the compiler's own account, which names the operator the query
/// wrote.
pub(super) fn index_filter_operator(
    arguments: &str,
    arguments_offset: usize,
) -> Option<QueryCompileFailure> {
    let characters: Vec<char> = super::functions::masked_literals(super::FILTER_INDEX, arguments)
        .chars()
        .collect();
    let mut index = 0usize;
    while index < characters.len() {
        if !COMPARISON_CHARACTERS.contains(&characters[index]) {
            index += 1;
            continue;
        }
        let operator: String = characters[index..]
            .iter()
            .take_while(|character| COMPARISON_CHARACTERS.contains(character))
            .collect();
        if operator == INDEX_FILTER_OPERATOR {
            index += operator.chars().count();
            continue;
        }
        return Some(QueryCompileFailure {
            message: unsupported_index_operator_message(&operator),
            refusal: None,
            start_char_offset: arguments_offset + index,
            end_char_offset: arguments_offset + index + operator.chars().count(),
        });
    }
    None
}

/// The one comparison operator a field index answers, as the query syntax writes it: whether the
/// field carries the value (`filterIndex <field> = <value>`), which is the question an index of
/// that field is an access path for. The membership test over a LIST of values
/// (`filterIndex <field> in [<value>, …]`) is the same question asked of several values and is
/// written as a word rather than as these characters.
const INDEX_FILTER_OPERATOR: &str = "=";

/// The compiler's own account of a `filterIndex` command written with an operator its field's
/// index does not answer, which the modelled `QueryCompileError` detail carries: the rule the
/// command broke, naming the operator the query wrote as its one variable part.
fn unsupported_index_operator_message(operator: &str) -> String {
    format!(
        "FilterIndex compilation Failed : FilterIndex operation does not support the {operator} \
         operator"
    )
}

/// The failure a command whose list carries an EMPTY item is refused with — `None` for a command
/// written with no such list and for every list whose items are all written.
///
/// The compiler reads the list item by item and stops where the item the separator opens was
/// owed, which is where it stops for any other operand a command still owes
/// ([`super::missing_operand_failure`]): at the symbol standing in its place — the separator
/// opening the next stage, or another separator of the list — or, where the query ended there,
/// at the end of the input. That is a SYNTAX fault, which the caller states as the symbol and
/// the place, the way every other symbol the compiler stops on is stated.
///
/// A comma inside a CALL separates that call's arguments rather than the command's items, and a
/// comma inside a quoted string is a character of the string, so neither opens an item.
pub(super) fn dangling_list_item(
    query: &str,
    command: &str,
    arguments: &str,
    arguments_offset: usize,
) -> Option<QueryCompileFailure> {
    if !LIST_COMMANDS.contains(&command) {
        return None;
    }
    let characters: Vec<char> = arguments.chars().collect();
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut index = 0usize;
    while index < characters.len() {
        let character = characters[index];
        match quote {
            Some(open) => {
                if character == open {
                    quote = None;
                }
            }
            None => match character {
                '\'' | '"' | '`' => quote = Some(character),
                '(' | '[' => depth = depth.saturating_add(1),
                ')' | ']' => depth = depth.saturating_sub(1),
                ',' if depth == 0 => {
                    let next = super::skip_blanks(&characters, index + 1);
                    let empty_after = characters
                        .get(next)
                        .is_none_or(|following| *following == ',');
                    // The item BEFORE the comma is read the same way: a list opening with a
                    // separator, like one closing with it, names an item the query never wrote.
                    let empty_before = characters[..index]
                        .iter()
                        .all(|before| before.is_whitespace());
                    if empty_after || empty_before {
                        return Some(super::missing_operand_failure(
                            query,
                            command,
                            arguments_offset + index + usize::from(empty_after),
                        ));
                    }
                }
                _ => {}
            },
        }
        index += 1;
    }
    None
}

/// The failure a command ending on a keyword that OPENS A CLAUSE is refused with — `None` for
/// every command whose clauses are all written out.
///
/// A clause keyword is written over what it names, so a command whose last word is one of them
/// owes that text: the compiler stops where it was owed ([`super::missing_operand_failure`]), the
/// same way it stops for any other operand a command still owes. The keywords are
/// [`CLAUSE_KEYWORDS`].
pub(super) fn dangling_alias(
    query: &str,
    command: &str,
    arguments: &str,
    arguments_offset: usize,
) -> Option<QueryCompileFailure> {
    let last = arguments.split_whitespace().next_back()?;
    if !CLAUSE_KEYWORDS
        .iter()
        .any(|keyword| last.eq_ignore_ascii_case(keyword))
    {
        return None;
    }
    Some(super::missing_operand_failure(
        query,
        command,
        arguments_offset + arguments.chars().count(),
    ))
}

/// The keywords a command opens a clause with, each written over the text that clause names:
/// the keyword that names the field a command's expression is assigned to (`as <name>`, as
/// [`super::AS`] spells it) and the one a `stats` command opens the keys it groups by with (`by
/// <key>, …`).
///
/// Source: the CloudWatch Logs Insights query syntax `StartQuery` refers to, which writes an
/// alias as `<expression> as <name>` and an aggregation's grouping as the aggregates "first and
/// the grouping follows a `by` clause" — so neither keyword is written on its own, and a command
/// ending on one is a clause the query did not finish writing.
const CLAUSE_KEYWORDS: [&str; 2] = [super::AS, super::functions::GROUPING_CLAUSE_KEYWORD];

/// The failure an expression that ends ON a comparison operator is refused with — `None` for an
/// expression whose comparisons are all written over two operands.
///
/// A comparison answers whether one value stands in a relation to ANOTHER, so an expression
/// whose last token is the operator itself is one the query did not finish writing: the operand
/// it owes is missing, which the compiler stops where it was owed for
/// ([`super::missing_operand_failure`]) — the same way it stops for a command whose whole
/// operand the query never wrote, so one expression that ends early and another that ends early
/// further along are placed alike.
///
/// `query` is the whole query the compiler read, which is the text the place is a place in.
pub(super) fn missing_comparison_operand(
    query: &str,
    command: &str,
    arguments: &str,
    arguments_offset: usize,
) -> Option<QueryCompileFailure> {
    let last = arguments.split_whitespace().next_back()?;
    let ends_on_an_operator = last
        .chars()
        .next_back()
        .is_some_and(|character| COMPARISON_CHARACTERS.contains(&character))
        || WORD_OPERATORS
            .iter()
            .any(|operator| last.eq_ignore_ascii_case(operator));
    if !ends_on_an_operator {
        return None;
    }
    Some(super::missing_operand_failure(
        query,
        command,
        arguments_offset + arguments.chars().count(),
    ))
}

/// The characters a comparison operator of the query language ENDS with: the equality and
/// ordering comparisons (`=`, `==`, `!=`, `<`, `<=`, `>`, `>=`) and the match operator written
/// as a sigil (`=~`), as the query-syntax documentation's list of comparison operators writes
/// them. An expression ending on one of these ends on its operator.
const COMPARISON_CHARACTERS: [char; 5] = ['=', '!', '<', '>', '~'];

/// The operators the query language writes as WORDS, lowercased: the match operator, the
/// membership test, and the connectives an expression joins two comparisons with. An expression
/// ending on one of these owes the operand that word takes.
const WORD_OPERATORS: [&str; 5] = ["like", "in", "and", "or", "not"];

/// The failure a `SOURCE` command selecting log groups by more name prefixes than one selection
/// may name is refused with — `None` for a command naming no more than that.
///
/// The prefixes are read where the selector writes them
/// ([`crate::state::insights::read_selector_keys`]), so the count is the count of what that
/// command selects by and not of commas in the text. Such a query PARSES — the selection is the
/// call it is written as — so the diagnostic is the COMPILE FAILURE of that command rather than
/// a symbol the parser stopped on, in the form this service states one in: what failed to
/// compile, then the rule it broke, with the bound it broke stated as the number the rule holds
/// the selection to ([`too_many_name_prefixes_message`]). The location is the clause at fault,
/// which is the whole command.
pub(super) fn too_many_name_prefixes(
    arguments: &str,
    clause: (usize, usize),
) -> Option<QueryCompileFailure> {
    if name_prefixes(arguments) <= MAX_NAME_PREFIXES {
        return None;
    }
    let rule = too_many_name_prefixes_message();
    let (start_char_offset, end_char_offset) = clause;
    Some(QueryCompileFailure {
        message: rule.clone(),
        refusal: Some(format!("{}{rule}", super::COMPILE_ERROR_PREFIX)),
        start_char_offset,
        end_char_offset,
    })
}

/// The text such a refusal states after the prefix every compile failure of this service opens
/// with: that the compilation failed, then the rule it broke — the bound stated as the number the
/// rule holds the selection to, over the SELECTOR KEY the selection names its prefixes under
/// (recorded: a sixth prefix is refused with this sentence).
fn too_many_name_prefixes_message() -> String {
    format!("Compilation Failed: Only up to {MAX_NAME_PREFIXES} namePrefixes are allowed")
}

/// How many NAME PREFIXES a `SOURCE` command's selector names.
///
/// The selector is a call (`logGroups(namePrefix: ["…", …])`), so the prefixes are the values
/// its name-prefix key was given; a command selecting log groups any other way names none.
fn name_prefixes(arguments: &str) -> usize {
    let Some(open) = arguments.find('(') else {
        return 0;
    };
    let Some(close) = arguments[open..].rfind(')').map(|at| open + at) else {
        return 0;
    };
    crate::state::insights::read_selector_keys(&arguments[open + 1..close])
        .into_iter()
        .filter(|(key, _)| crate::state::insights::selects_by_name_prefix(key))
        .map(|(_, values)| values.len())
        .sum()
}

/// How many log group name prefixes ONE selection may name.
///
/// Source: the `SOURCE` command's own documentation, which bounds the prefixes a selection names
/// (recorded: a sixth prefix is refused).
const MAX_NAME_PREFIXES: usize = 5;

/// The failure a `SOURCE` command whose log-group selector names a key that selector does not
/// define is refused with — `None` for a command selecting by the keys it defines, and for one
/// that writes no such selector at all.
///
/// The selector selects log groups by their PROPERTIES, each named by a key of its own
/// ([`SELECTOR_KEYS`]): those keys are the words that selector is written with, so a word that is
/// none of them is a word the parse cannot read. That selection is the SNIPPET a query selects
/// its own log groups through, which is read before the pipeline reading them is compiled, so the
/// fault is stated as a fault in that syntax ([`super::SNIPPET_SYNTAX_PREFIX`]) and names the
/// symbol the parse stopped on and where it sits ([`super::unexpected_symbol_at`]).
///
/// `query` is the whole query the compiler read, which is the text that place is a place in.
pub(super) fn unknown_selector_key(
    query: &str,
    arguments: &str,
    arguments_offset: usize,
) -> Option<QueryCompileFailure> {
    let (key, at) = undefined_key(arguments)?;
    let (start_char_offset, end_char_offset) = (
        arguments_offset + at,
        arguments_offset + at + key.chars().count(),
    );
    Some(QueryCompileFailure {
        message: format!("The log group selector has no {key} key."),
        refusal: Some(format!(
            "{}{}",
            super::SNIPPET_SYNTAX_PREFIX,
            super::unexpected_symbol_at(query, start_char_offset, end_char_offset)
        )),
        start_char_offset,
        end_char_offset,
    })
}

/// The first key a `SOURCE` command's log-group selector names that the selector does not define,
/// and where that key starts inside the command's arguments — `None` for a command whose keys it
/// all defines.
///
/// The keys are read where the selector writes them
/// ([`crate::state::insights::read_selector_keys`]), so the keys judged are the keys that select
/// and not every `name: value` pair in the text. The TAG FILTER's own list comes off the text
/// first ([`crate::state::insights::read_tag_filters`]): that list is written in a syntax of its
/// own — JSON objects naming a tag key and the values to match — so nothing inside it is a
/// selector key. Only the selector that selects log groups by their properties is read: a
/// `SOURCE` command naming its log groups directly writes no keys, and a selector of another
/// kind — a data source the query reads instead of a log group — is written with keys of its own.
fn undefined_key(arguments: &str) -> Option<(String, usize)> {
    let (arguments_without_filters, _) = crate::state::insights::read_tag_filters(arguments);
    let open = arguments_without_filters.find('(')?;
    if !crate::state::insights::names_log_groups_selector(&arguments_without_filters[..open]) {
        return None;
    }
    let close = arguments_without_filters[open..]
        .rfind(')')
        .map(|at| open + at)?;
    let inside = &arguments_without_filters[open + 1..close];
    let key = crate::state::insights::read_selector_keys(inside)
        .into_iter()
        .map(|(key, _)| key)
        .find(|key| !selects_log_groups(key))?;
    // Where the key stands, in CHARACTER offsets into the command's arguments AS WRITTEN, which
    // is what a reported place is counted in: the keys that are left are written in that text
    // exactly as they are read here, the filter's list having only been taken out from between
    // them.
    let at = arguments.find(key.as_str()).map_or(open + 1, |byte| {
        arguments[..byte].chars().count()
    });
    Some((key, at))
}

/// Whether `key` is one of the keys that selector selects log groups by, however the query cased
/// it and whether it names itself in the singular or the plural — the same reading the selectors
/// themselves are read by ([`crate::state::insights::read_group_selectors`]).
fn selects_log_groups(key: &str) -> bool {
    let written = crate::state::insights::trim_identifier(key).to_lowercase();
    SELECTOR_KEYS.iter().any(|defined| {
        written == *defined
            || written.strip_suffix('s') == Some(defined)
            || written.strip_suffix("es") == Some(defined)
    })
}

/// The keys the log-group selector of a `SOURCE` command selects log groups by, lowercased and in
/// the singular.
///
/// Source: `StartQuery`'s own documentation of that command — "The SOURCE command can select log
/// groups based on log group name prefix, account ID, and log class" and "In LogsQL, the SOURCE
/// command also supports filtering by log group tags" — together with the two keys that name a
/// log group outright, which is how a query names the groups this service resolves a selection
/// against ([`crate::state::insights::read_group_selectors`]). A key outside this set names no
/// property of a log group, so it selects none.
const SELECTOR_KEYS: [&str; 6] = [
    "loggroupname",
    "loggroupidentifier",
    "nameprefix",
    "accountidentifier",
    "logclass",
    "tag",
];

#[cfg(test)]
mod tests {
    use super::{dangling_list_item, missing_comparison_operand, name_prefixes};

    /// RULE: a query whose list carries an empty item does not compile, wherever in the pipeline
    /// the list stands.
    #[test]
    fn a_query_whose_list_carries_an_empty_item_does_not_compile() {
        // (case, the query)
        let cases: [(&str, &str); 4] = [
            ("one stage, the list ending in a separator", "fields @message,"),
            (
                "the list on a line of its own, as a console writes one",
                "fields @timestamp, @message\n| fields @message,",
            ),
            ("a separator before the next stage", "fields a, | sort b"),
            ("two separators running", "fields a,, b"),
        ];
        for (case, query) in cases {
            assert!(
                super::super::compile(query).is_err(),
                "case {case:?}: expected {query:?} not to compile"
            );
        }
    }


    /// RULE: a comma-separated list has an item on each side of every comma.
    #[test]
    fn a_list_with_an_empty_item_is_refused_at_the_separator() {
        // (case, the command, its arguments, whether the list has an empty item)
        let cases: [(&str, &str, &str, bool); 9] = [
            ("a list ending in a separator", "fields", " a,", true),
            ("a list ending in a separator and blanks", "fields", " a, ", true),
            ("two separators running", "fields", " a,, b", true),
            ("a list of one item", "fields", " a", false),
            ("a list of two items", "fields", " a, b", false),
            ("a call whose arguments carry a comma", "fields", " coalesce(a, b) as c", false),
            ("a quoted name carrying a comma", "fields", r#" "a,b""#, false),
            ("an ordering ending in a separator", "sort", " a,", true),
            ("a command written with no list", "limit", " 10", false),
        ];
        for (case, command, arguments, dangling) in cases {
            let query = format!("{command}{arguments}");
            let answered = dangling_list_item(&query, command, arguments, command.chars().count());
            assert_eq!(
                answered.is_some(),
                dangling,
                "case {case:?}: expected dangling={dangling}, got {answered:?}"
            );
        }
    }

    /// RULE: a comparison compares two operands, so an expression ending on its operator owes
    /// one.
    #[test]
    fn an_expression_ending_on_its_operator_is_refused() {
        // (case, the arguments, whether the operand is missing)
        let cases: [(&str, &str, bool); 8] = [
            ("an equality with no right operand", " a =", true),
            ("an equality written against its field", " a=", true),
            ("an ordering comparison with no right operand", " a >=", true),
            ("a match with no pattern", " @message like", true),
            ("a connective with nothing after it", " a = 1 and", true),
            ("a comparison with both operands", " a = 1", false),
            ("a match with its pattern", " @message like /ERROR/", false),
            ("a call", " ispresent(a)", false),
        ];
        for (case, arguments, missing) in cases {
            let query = format!("filter{arguments}");
            let answered = missing_comparison_operand(&query, "filter", arguments, 6);
            assert_eq!(
                answered.is_some(),
                missing,
                "case {case:?}: expected missing={missing}, got {answered:?}"
            );
        }
    }

    /// RULE: the prefixes counted are the ones the selector names.
    #[test]
    fn the_name_prefixes_counted_are_the_ones_the_selector_names() {
        // (case, the SOURCE command's arguments, how many prefixes it names)
        let cases: [(&str, &str, usize); 5] = [
            ("no selector at all", " 'one', 'two'", 0),
            ("one prefix", r#" logGroups(namePrefix: ["/a/"])"#, 1),
            (
                "five prefixes",
                r#" logGroups(namePrefix: ["/a/", "/b/", "/c/", "/d/", "/e/"])"#,
                5,
            ),
            (
                "six prefixes",
                r#" logGroups(namePrefix: ["/a/", "/b/", "/c/", "/d/", "/e/", "/f/"])"#,
                6,
            ),
            (
                "a selection by identifier, which names no prefix",
                r#" logGroups(logGroupIdentifier: ["/a/", "/b/"])"#,
                0,
            ),
        ];
        for (case, arguments, named) in cases {
            let counted = name_prefixes(arguments);
            assert_eq!(
                counted, named,
                "case {case:?}: expected {named} prefixes, got {counted}"
            );
        }
    }
}
