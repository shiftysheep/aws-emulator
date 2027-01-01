// SPDX-License-Identifier: CC0-1.0

//! The SUBSTITUTION TABLES an expression resolves its names and values through.
//!
//! `ExpressionAttributeNames` and `ExpressionAttributeValues` are one concern of the
//! expression machinery beside it: what an `#alias` and a `:placeholder` stand for, which
//! keys those tables may carry, and the rule that every token a request defines must be one
//! an expression it sent actually reads. `super` re-exports them, so every caller still
//! names them `crate::state::…`.

use super::*;

/// The substitution tables an expression resolves its names and values through:
/// `ExpressionAttributeNames` and `ExpressionAttributeValues`, exactly as the request
/// sent them.
#[derive(Debug, Clone, Copy, Default)]
pub struct Substitutions<'a> {
    names: Option<&'a HashMap<String, String>>,
    values: Option<&'a HashMap<String, AttributeValue>>,
}

impl<'a> Substitutions<'a> {
    pub fn new(
        names: Option<&'a HashMap<String, String>>,
        values: Option<&'a HashMap<String, AttributeValue>>,
    ) -> Self {
        Self { names, values }
    }

    /// The attribute name an `#alias` stands for. An alias with no entry is the
    /// caller's mistake, not an empty name.
    pub fn name(&self, alias: &str) -> Result<String, RequestError> {
        self.names
            .and_then(|names| names.get(alias))
            .cloned()
            .ok_or_else(|| RequestError::Validation(undefined_name_clause(alias)))
    }

    /// The value a `:placeholder` stands for.
    pub fn value(&self, placeholder: &str) -> Result<AttributeValue, RequestError> {
        self.values
            .and_then(|values| values.get(placeholder))
            .cloned()
            .ok_or_else(|| RequestError::Validation(undefined_value_clause(placeholder)))
    }

    /// Hold the request's expressions and both substitution tables to each other: every
    /// token an expression DEREFERENCES must be one the tables define, and every token
    /// the tables define must be one an expression REFERENCES. The whole request is
    /// refused when either side has a token the other does not.
    ///
    /// Both members exist to be substituted INTO — they hold "substitution tokens for
    /// attribute names in an expression" and "values that can be substituted in an
    /// expression" (those members' docs) — so a token no expression names states
    /// nothing, and DynamoDB refuses the request rather than ignoring it. One entry
    /// point for every operation that takes expression members, so the rule does not
    /// drift between them.
    ///
    /// PRECEDENCE: a token the expression dereferences and no table defines is what the
    /// caller is told about FIRST, before any surplus entry, because it is the mistake
    /// that makes the expression unreadable — dropping a surplus entry would leave the
    /// request refused for the undefined token anyway. It is stated through the member
    /// that carried the expression, in the same words the parser that resolves the token
    /// for real states it in, so one request earns one sentence whichever check reaches
    /// it first.
    ///
    /// `expressions` pairs each expression member of the request with its value as it
    /// was sent; an expression this does not tokenize is left to the parser that reads
    /// it for real, which refuses it with the syntax error the member earns.
    pub fn check_all_referenced(
        &self,
        expressions: &[(&str, Option<&str>)],
    ) -> Result<(), RequestError> {
        self.check_tables_well_formed(expressions)?;
        self.check_tokens_referenced(expressions)
    }

    /// The same rules, where the reader of one of those members answers the UNDEFINED tokens
    /// of its own text itself.
    ///
    /// A member whose reader decides which of the defects its own text states is answered —
    /// the defects an operand can carry, read in the order the expression wrote them — has
    /// already reported an undefined token it writes FIRST, and is holding one it writes after
    /// a defect of its own behind that defect. So this pass collects the tokens such a member
    /// references, which is what the unused-entry rule needs, without reporting one the
    /// request does not define: doing so would answer a defect written LATER in place of the
    /// one the member's text states first.
    ///
    /// Every other member is held to the rule exactly as [`Substitutions::check_all_referenced`]
    /// holds it.
    pub fn check_all_referenced_outside(
        &self,
        expressions: &[(&str, Option<&str>)],
        answered_by_their_own_reader: &[&str],
    ) -> Result<(), RequestError> {
        self.check_tables_well_formed(expressions)?;
        self.check_tokens_referenced_outside(expressions, answered_by_their_own_reader)
    }

    /// The first half of that rule: what each substitution table the request SENT says
    /// about itself, read without looking at any expression's text — its keys are tokens
    /// an expression could write, the request carries an expression they could be
    /// substituted into, and the table defines something.
    ///
    /// Split from the second half because the two sit on either side of the bounds the
    /// request's VALUES are held to: a table that is not a substitution table at all is
    /// the defect whatever the request's values hold, while a value outside its documented
    /// limits is outside them whether or not an expression references the entry it sits
    /// under. The two writers that bound their values themselves call the halves in that
    /// order; every other caller asks for both at once
    /// ([`Substitutions::check_all_referenced`]).
    pub fn check_tables_well_formed(
        &self,
        expressions: &[(&str, Option<&str>)],
    ) -> Result<(), RequestError> {
        let enveloped = declares_enveloped_expression(expressions);
        self.check_table_keys(enveloped)?;
        self.check_an_expression_was_sent(expressions)?;
        self.check_tables_not_empty(enveloped)
    }

    /// The same rules over the expressions of ONE ELEMENT of a multi-item request.
    ///
    /// What each table SAYS is held to the same rules wherever the member sits: its keys
    /// are substitution tokens, it is not empty, and every token it defines is one the
    /// expressions beside it reference. What differs is the one rule that is about the ASK
    /// the members state together — that a table was sent with an expression to be
    /// substituted into at all ([`Substitutions::check_an_expression_was_sent`]): the
    /// tables of one `TransactItems` action sit beside the expression members of that
    /// action, which state only PART of what the element does (its condition), so an
    /// element that states no expression is admitted rather than refused for the
    /// expression it did not state or for the entries that expression would not have
    /// referenced.
    ///
    /// A `BatchGetItem` entry is such an element too: the members of one `RequestItems`
    /// entry are that table's own read — its projection, the legacy list that states the
    /// same ask and the names table that resolves the projection's aliases — and they are
    /// members of the ENTRY rather than of the call, so the entry is held to the element
    /// scope through [`Substitutions::check_all_referenced_in_element`] exactly as a
    /// transactional action's are.
    pub(crate) fn check_referenced_within_element(
        &self,
        expressions: &[(&str, Option<&str>)],
    ) -> Result<(), RequestError> {
        let enveloped = declares_enveloped_expression(expressions);
        self.check_table_keys(enveloped)?;
        self.check_tables_not_empty(enveloped)?;
        if !names_an_expression(expressions, |_| true) {
            return Ok(());
        }
        self.check_tokens_referenced(expressions)
    }

    /// Every token either side names must be one the other has: an `#alias` or
    /// `:placeholder` an expression dereferences defined by the table it reads, and an
    /// entry a table defines referenced by one of the expressions.
    ///
    /// The second half of [`Substitutions::check_all_referenced`], which the two writers
    /// that bound their values themselves ask for after those values are bounded.
    pub fn check_tokens_referenced(
        &self,
        expressions: &[(&str, Option<&str>)],
    ) -> Result<(), RequestError> {
        self.check_tokens_referenced_outside(expressions, &[])
    }

    /// That half, where the members in `answered_by_their_own_reader` report the undefined
    /// tokens of their own text themselves
    /// ([`Substitutions::check_all_referenced_outside`]): their tokens still count as
    /// REFERENCED, and one they do not define is left to that reader.
    fn check_tokens_referenced_outside(
        &self,
        expressions: &[(&str, Option<&str>)],
        answered_by_their_own_reader: &[&str],
    ) -> Result<(), RequestError> {
        let mut names: BTreeSet<String> = BTreeSet::new();
        let mut values: BTreeSet<String> = BTreeSet::new();
        for (member, expression) in expressions {
            let Some(expression) = expression else {
                continue;
            };
            let answered_elsewhere = answered_by_their_own_reader.contains(member);
            let Ok(tokens) = tokenize_expression(member, expression) else {
                // An expression this cannot read tells nothing about which tokens it
                // references, and the parser that reads it for real refuses it with the
                // syntax error the member earns — which is the refusal the caller gets.
                return Ok(());
            };
            for token in tokens {
                match token {
                    ExprToken::Alias(alias) => {
                        if !answered_elsewhere && self.name(&alias).is_err() {
                            return Err(undefined_name(member, &alias));
                        }
                        names.insert(alias);
                    }
                    ExprToken::Placeholder(placeholder) => {
                        if !answered_elsewhere && self.value(&placeholder).is_err() {
                            return Err(undefined_value(member, &placeholder));
                        }
                        values.insert(placeholder);
                    }
                    _ => {}
                }
            }
        }
        // The sentence follows the expression member this request states its intent
        // through, like every other refusal raised about its expressions.
        let enveloped = expressions.iter().any(|(member, expression)| {
            expression.is_some() && envelopes_expression_refusals(member)
        });
        check_referenced("ExpressionAttributeNames", self.names, &names, enveloped)?;
        check_referenced("ExpressionAttributeValues", self.values, &values, enveloped)
    }

    /// A substitution table sent with NO expression to substitute into is a different
    /// defect from one whose entries an expression does not reference, and AWS words the
    /// two differently.
    ///
    /// Both members exist to be substituted INTO — they hold "substitution tokens for
    /// attribute names in an expression" and "values that can be substituted in an
    /// expression" (those members' docs) — so a table the request has no expression for has
    /// nothing to be substituted into: the caller has to ADD the expression, which is what
    /// this sentence says, where the unused-entry sentence ([`check_referenced`]) says to
    /// DROP the entry. Collapsing the two onto the second one tells a caller that supplied
    /// no expression that its names are unused in expressions.
    ///
    /// WHICH expressions count differs per table: a `#alias` stands for an attribute NAME,
    /// which every expression member spells, while a `:placeholder` stands for a VALUE,
    /// which only a member that COMPARES one can substitute — a projection names
    /// attributes and compares nothing ([`substitutes_values`]).
    ///
    /// A table that DEFINES something is what this is about: an empty one offers no token to
    /// substitute anywhere, so it is refused for being empty
    /// ([`Substitutions::check_tables_not_empty`], asked after this) rather than for the
    /// expression it has nothing to go into. That is also why this runs FIRST: a request
    /// that offers real tokens and no expression for them is told about the expression,
    /// whichever of its other tables happens to be empty.
    ///
    /// The sentence is entirely fixed — it names neither the keys nor an expression member,
    /// because there is no expression member to name. WHETHER it carries the
    /// `<N> validation error(s) detected: ` envelope follows the same rule every other
    /// refusal about this request's expressions follows ([`envelopes_expression_refusals`]):
    /// the members a WRITE states its intent through carry it and the members a READ narrows
    /// its result with do not — read off the members the OPERATION declares, since none of
    /// them was sent. The NAMES table is reported first, which is the order the two tables
    /// are checked in throughout.
    ///
    /// This rule is the REQUEST's own and is not asked of one ELEMENT of a TRANSACTIONAL
    /// request, whose tables sit beside expression members stating only part of what that
    /// element does ([`Substitutions::check_referenced_within_element`]).
    ///
    /// `expressions` is therefore read in the scope the CALL states its asks in. For an
    /// operation whose expression members are its own, that is the request's own members. A
    /// batched read states its projection inside each `RequestItems` entry while the
    /// GENERATIONS of its parameters are read over the whole call — one entry's legacy list
    /// collides with another entry's `ProjectionExpression` — so there it is what the call
    /// states anywhere rather than what the entry carrying the table states.
    pub(crate) fn check_an_expression_was_sent(
        &self,
        expressions: &[(&str, Option<&str>)],
    ) -> Result<(), RequestError> {
        let enveloped = declares_enveloped_expression(expressions);
        if defines_a_token(self.names) && !names_an_expression(expressions, |_| true) {
            return Err(only_with_expressions(enveloped, "ExpressionAttributeNames"));
        }
        if defines_a_token(self.values) && !names_an_expression(expressions, substitutes_values) {
            return Err(only_with_expressions(enveloped, "ExpressionAttributeValues"));
        }
        Ok(())
    }

    /// Every KEY a substitution table defines must BE a substitution token.
    ///
    /// Each table is read by the SPELLING of its keys — `ExpressionAttributeNames` holds
    /// "one or more substitution tokens for attribute names in an expression" and its keys
    /// "must begin with a `#`", and `ExpressionAttributeValues` the same for values with a
    /// `:` — so a key spelled any other way is a token no expression can write, and it is
    /// refused as the invalid key of that member it is. That is its OWN defect: collapsing
    /// it onto the unused-entry sentence would tell a caller to drop an entry whose
    /// spelling is the mistake, and collapsing it onto the undefined-token sentence would
    /// point at the expression instead of at the table.
    ///
    /// Asked FIRST, before what the table could be substituted into
    /// ([`Substitutions::check_an_expression_was_sent`]) and before any expression is read:
    /// a key that is no token names nothing whichever expressions the request carried. The
    /// NAMES table is reported first, which is the order the two tables are checked in
    /// throughout.
    fn check_table_keys(&self, enveloped: bool) -> Result<(), RequestError> {
        check_substitution_keys(NAMES_MEMBER, self.names, NAME_TOKEN_PREFIX, enveloped)?;
        check_substitution_keys(VALUES_MEMBER, self.values, VALUE_TOKEN_PREFIX, enveloped)
    }

    /// The same check over the KEYS alone, for a reader whose tables are not always a
    /// request's: a statement's predicate is lowered onto one of these grammars through
    /// tables the renderer built, and an empty one of those says nothing about the request.
    ///
    /// `members` are the expression members that reader reads, which is what decides
    /// whether the refusal carries the validation envelope
    /// ([`envelopes_expression_refusals`]).
    pub fn check_keys_are_tokens(&self, members: &[&str]) -> Result<(), RequestError> {
        self.check_table_keys(members.iter().copied().any(envelopes_expression_refusals))
    }

    /// What each substitution table the request SENT says about itself, read before any
    /// expression's text is: its keys are substitution tokens, and it defines something.
    ///
    /// Both facts are the table's OWN — a key that is no token names nothing and an empty
    /// table offers no token at all, whichever expression stands beside it — so a reader
    /// that reads an expression before the request's tables are held to its expressions
    /// ([`Substitutions::check_all_referenced`]) settles them here, ahead of that read.
    /// Otherwise the caller is told about the expression the table has nothing to go into
    /// instead of about the table it sent.
    ///
    /// `members` are the expression members that reader reads, which is what decides
    /// whether the refusal carries the validation envelope
    /// ([`envelopes_expression_refusals`]).
    pub fn check_tables_as_sent(&self, members: &[&str]) -> Result<(), RequestError> {
        let enveloped = members.iter().copied().any(envelopes_expression_refusals);
        self.check_table_keys(enveloped)?;
        self.check_tables_define_something(enveloped)
    }

    /// A substitution table the request SENT must define something, and every name it
    /// defines must BE a name.
    ///
    /// Both members exist to be substituted into, so a table sent with no entries
    /// states nothing an expression could use: it is a member whose value breaks the
    /// rule for that member, which is what the validation envelope reports. A request
    /// that sends no table at all is a different thing and is not refused here —
    /// absence is how an expression that needs no substitution is spelled.
    ///
    /// An entry of the NAMES table whose value is empty names no attribute at all, so
    /// the token could resolve to nothing: the table carries an invalid value, and the
    /// refusal says which key it sits under.
    ///
    /// Both sentences carry the validation envelope exactly where every other refusal
    /// about this request's expressions does ([`envelopes_expression_refusals`]).
    fn check_tables_not_empty(&self, enveloped: bool) -> Result<(), RequestError> {
        self.check_tables_define_something(enveloped)?;
        // One stable order over a map, so the same request earns the same message.
        let mut empty: Vec<&str> = self
            .names
            .into_iter()
            .flatten()
            .filter(|(_, name)| name.is_empty())
            .map(|(alias, _)| alias.as_str())
            .collect();
        empty.sort_unstable();
        if let Some(alias) = empty.first() {
            return Err(expression_refusal(
                enveloped,
                format!(
                    "ExpressionAttributeNames contains invalid value: Empty attribute name for \
                     key {alias}"
                ),
            ));
        }
        Ok(())
    }

    /// The first half of that rule: a table sent with NO entries states nothing an
    /// expression could use, so it is refused for the member it arrived in.
    ///
    /// Split out because it is a fact of the table ALONE, which is what lets a reader that
    /// reads an expression early settle it first ([`Substitutions::check_tables_as_sent`]).
    fn check_tables_define_something(&self, enveloped: bool) -> Result<(), RequestError> {
        if self.names.is_some_and(HashMap::is_empty) {
            return Err(empty_substitution_table(enveloped, "ExpressionAttributeNames"));
        }
        if self.values.is_some_and(HashMap::is_empty) {
            return Err(empty_substitution_table(
                enveloped,
                "ExpressionAttributeValues",
            ));
        }
        Ok(())
    }
}
