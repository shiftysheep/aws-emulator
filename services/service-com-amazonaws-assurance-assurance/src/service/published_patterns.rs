// SPDX-License-Identifier: CC0-1.0

//! The expression this service holds an ARN-typed member to, which its model publishes only a
//! placeholder for — applied before any handler of this service runs, and quoted by every
//! clause about such a member.
//!
//! # The rule
//!
//! A member's `@pattern` is a requirement about the REQUEST: a value outside it is refused as a
//! constraint violation — the `ValidationException` envelope naming the member and quoting the
//! expression — before any state this service holds is looked at. What a clause quotes is the
//! expression the SERVICE applies, which for most members is the one the model publishes.
//!
//! For a member whose shape is an ARN this model publishes an OPEN placeholder
//! ([`OPEN_ARN_EXPRESSION`]: anything at all after the `arn:` prefix,
//! `smithy_query(query="shape",shape="ResourceArn")`), while the validator in front of this
//! service holds such a value to the ARN grammar itself ([`PUBLISHED_ARN_EXPRESSION`]) — the
//! prefix followed by at least one character that is neither whitespace, nor the `#` an ARN
//! separates nothing with, nor one of the control and line-separator characters no ARN
//! carries. So the placeholder is both the wrong text for a clause to quote and a wider
//! requirement than the one a request is actually held to: a value carrying a space is refused
//! by that validator and admitted here.
//!
//! # Where the rule lives
//!
//! Both halves are read off ONE pair of constants here: [`published_expression`] gives the
//! clause its text (asked by [`super::stated_refusals`], which words every constraint refusal
//! of this service) and [`applied_class`] gives the walk its predicate. No member and no
//! operation is named in either — the class is keyed by the expression the MODEL declares, so
//! a model refresh needs no edit here — and the positions of an operation's input the class
//! reaches, the reading of the request, the bounds on that reading and the violation it
//! reports are all the tree's one home for this gap
//! (`service_common::unapplied_patterns::violations_outside_the_applied_class`).
//!
//! # Why it sits in a front rather than in the refusal seam
//!
//! [`smithy_server_runtime::Service::override_refusal`] is handed the violations ALONE — no
//! request and no operation — so a class cannot be applied there: it has to be applied to the
//! REQUEST, against the input schema of the operation the request named. [`PublishedClass`] is
//! that front, served from `EmulatedService::override_operation` for each operation whose input
//! carries a member declaring the placeholder, and it answers through the framework's own
//! refusal channel (`service_common::front_door::worded_rejection`), so a refusal taken here
//! carries the same status, the same code and the same envelope as one the boundary itself
//! took.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::service_common::unapplied_patterns::{
    stated_together, violations_outside_the_applied_class, AdmittedValues,
};
use ::service_common::validation::refusing_violations;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, Operation, OperationContext,
    ServerHttpProtocol, Service, Violation,
};

/// The expression this model publishes for an ARN-typed member: the `arn:` prefix and
/// anything at all after it (`smithy_query(query="shape",shape="ResourceArn")`).
const OPEN_ARN_EXPRESSION: &str = "^arn:.+$";

/// The expression the validator in front of this service holds such a member to, and the one
/// every clause about one quotes: the prefix, then at least one character
/// [`excluded_from_an_arn`] does not exclude.
pub(super) const PUBLISHED_ARN_EXPRESSION: &str =
    r"arn:[^\s#\u0000-\u001F\u007F-\u00A0\u2028\u2029]+";

/// Whether [`PUBLISHED_ARN_EXPRESSION`] excludes `character` from the part of an ARN after
/// the prefix, as the ranges that expression writes: the ASCII space and the control
/// characters its `\s` and its first range cover, the `#` an ARN separates nothing with, the
/// range from the delete character to the no-break space, and the two line separators.
fn excluded_from_an_arn(character: char) -> bool {
    matches!(
        character,
        ' ' | '#' | '\u{0}'..='\u{1F}' | '\u{7F}'..='\u{A0}' | '\u{2028}' | '\u{2029}'
    )
}

/// The text the clause about a member declaring `declared` quotes, where that is not the
/// published rendering of `declared` itself, and `None` for every expression this service
/// applies as the model publishes it.
///
/// The ONE entry is the open ARN placeholder: every other expression this model declares
/// states a grammar of its own, which the boundary's own walk applies and a clause quotes as
/// the model wrote it.
pub(super) fn published_expression(declared: &str) -> Option<&'static str> {
    (declared == OPEN_ARN_EXPRESSION).then_some(PUBLISHED_ARN_EXPRESSION)
}

/// Whether [`PUBLISHED_ARN_EXPRESSION`] admits `value` as the WHOLE of it: the prefix, then at
/// least one character [`excluded_from_an_arn`] does not exclude.
fn is_a_published_arn(value: &str) -> bool {
    value
        .strip_prefix("arn:")
        .is_some_and(|rest| !rest.is_empty() && !rest.chars().any(excluded_from_an_arn))
}

/// The class this service's validator applies to a member, keyed by the expression the MODEL
/// declares for that member, and `None` for an expression it applies as published.
fn applied_class(declared: &str) -> Option<AdmittedValues> {
    published_expression(declared).map(|_| is_a_published_arn as AdmittedValues)
}

/// Serves one operation behind the class above: a request carrying a value outside it is
/// refused before the operation runs, and every other request is handed to the generated walk.
///
/// NOT generic in the operation: what is the operation's own is the two READS of its request —
/// the walk's own violations and the values outside the applied class — which travel here as
/// function pointers taken when the front was built ([`Self::serving`]), so this front's body
/// is one copy rather than one per operation it stands in front of.
pub(crate) struct PublishedClass {
    /// The operation's key in the generated routing table, which a request this front states
    /// nothing about is delegated under.
    name: &'static str,
    /// The operation's own input schema, which places each violation's member when the two
    /// sets are stated together.
    input_schema: &'static Schema,
    /// Every modelled constraint the request breaks, as the shared collecting walk reports
    /// them (`service_common::validation::refusing_violations`).
    walked: fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>,
    /// Every value of the request outside the class this service applies to its member's
    /// declared expression, which that walk therefore never states.
    outside: fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>,
    /// The auth schemes the GENERATED operation of this key reports, read off the service's
    /// own routing table when this front was built and answered verbatim, so standing in front
    /// of an operation cannot change what authentication its requests are held to.
    auth_schemes: Option<&'static [&'static str]>,
}

impl PublishedClass {
    /// The front for `O` as the boxed operation a service's own table holds, keyed by
    /// [`Operation::NAME`] — the model-derived key the generated table is keyed by, so a
    /// fronted operation cannot be filed under a key the protocol never resolves.
    pub(crate) fn serving<O: Operation + 'static>(
        served: &dyn ErasedServiceDefinition,
    ) -> (&'static str, Box<dyn ErasedOperation>) {
        (
            O::NAME,
            Box::new(Self {
                name: O::NAME,
                input_schema: O::INPUT_SCHEMA,
                walked: walked_violations::<O>,
                outside: violations_outside::<O>,
                auth_schemes: served
                    .routing_table()
                    .get(O::NAME)
                    .and_then(ErasedOperation::auth_schemes),
            }) as Box<dyn ErasedOperation>,
        )
    }

    /// This front's answer to `req`, or `None` when it carries no value outside the applied
    /// class — in which case the operation behind it is served.
    ///
    /// The protocol is read, used and dropped inside this one function, so nothing borrowed
    /// from the service definition is held across the caller's await.
    fn refusal(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        // The protocol the service answers in — its own `override_protocol`, which states the
        // `__type` form every failure this service raises carries — so this front cannot read
        // a request with a different codec from the walk behind it.
        let protocol = svc
            .override_protocol()
            .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
        let outside = (self.outside)(protocol, req);
        if outside.is_empty() {
            return None;
        }
        // Stated TOGETHER with the ones the boundary's own walk found, so a request breaking a
        // constraint the model declares and one it merely generalises is ONE counted refusal
        // with a clause for each, its members in the order the input shape declares them.
        let violations = stated_together(self.input_schema, (self.walked)(protocol, req), outside);
        let chosen = super::stated_refusals::refused(&violations)?;
        Some(::service_common::front_door::worded_rejection(
            svc,
            req,
            violations,
            chosen,
        ))
    }
}

/// Every modelled constraint `req` breaks, for the operation `O` — the one read of this pair
/// that is about `O`'s own input type.
fn walked_violations<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    refusing_violations::<O>(protocol, req)
}

/// Every value of `req` outside the class this service applies to its member's declared
/// expression, for the operation `O`.
///
/// `&[]`: every member the class reaches is a member of an operation's own input shape, so no
/// nested body shape has to be named for the walk to reach it. The ECHO is what a clause
/// quoting the value would state, and every clause of this service states the member and the
/// requirement alone ([`super::stated_refusals`]), so only the violation is kept.
fn violations_outside<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    violations_outside_the_applied_class::<O>(protocol, req, applied_class, &[])
        .into_iter()
        .map(|(violation, _echo)| violation)
        .collect()
}

impl ErasedOperation for PublishedClass {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The decision is made before the future is built, so this layer compiles to a branch
        // rather than to one state machine per operation it stands in front of: a request it
        // admits is served by the future the operation behind it built.
        if let Some(response) = self.refusal(svc, req) {
            return ::service_common::served_future::answered(response);
        }
        // Nothing this front states: run the generated deserialize -> validate -> handle ->
        // serialize walk. Reached through the routing table rather than through
        // `override_operation`, which would route straight back here.
        match svc.definition().routing_table().get(self.name) {
            Some(operation) => operation.run(svc, req, ctx),
            // Unreachable in practice: this front is only reachable under the key the
            // generated table registered.
            None => {
                ::service_common::served_future::answered(svc.definition().routing_error_response(req))
            }
        }
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.auth_schemes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the clause about a member declaring the open ARN placeholder quotes the
    /// expression this service applies, and every other declared expression is left for the
    /// published rendering of the model's own text.
    #[test]
    fn only_the_open_arn_placeholder_is_quoted_as_another_expression() {
        // (case, the expression the model declares, the text a clause quotes instead)
        let rows: [(&str, &str, Option<&str>); 5] = [
            (
                "the open ARN placeholder",
                OPEN_ARN_EXPRESSION,
                Some(PUBLISHED_ARN_EXPRESSION),
            ),
            ("a counted class", "^[0-9]{12}$", None),
            ("a character class", "^[a-zA-Z0-9._-]+$", None),
            (
                "an ARN expression that states its own grammar",
                "^arn:aws[a-zA-Z-]*:iam::[0-9]{12}:role/.+$",
                None,
            ),
            ("no expression at all", "", None),
        ];
        for (case, declared, quoted) in rows {
            let actual = published_expression(declared);
            assert_eq!(
                actual, quoted,
                "case {case:?}: expected {quoted:?}, got {actual:?}"
            );
            assert_eq!(
                applied_class(declared).is_some(),
                quoted.is_some(),
                "case {case:?}: the class applied and the text quoted name the same members"
            );
        }
    }

    /// RULE: the class admits the `arn:` prefix followed by at least one character that is
    /// neither whitespace, nor `#`, nor a control or line-separator character.
    ///
    /// The rows span what the rule generalises over: which ARN partition and service the
    /// value names, where the offending character sits, and which of the excluded classes it
    /// comes from — including each published range's own boundary and one character past it.
    #[test]
    fn the_applied_class_admits_an_arn_and_nothing_else() {
        // (case, the value, whether the class admits it)
        let rows: [(&str, &str, bool); 16] = [
            ("a resource ARN", "arn:aws:assurance:eu-west-1:123456789012:environment/e-1", true),
            ("another partition", "arn:aws-cn:iam::123456789012:role/auditor", true),
            ("one character after the prefix", "arn:a", true),
            ("a tilde, the last printable ASCII before the C1 range", "arn:a~", true),
            ("the character past the C1 range", "arn:a\u{A1}", true),
            ("the character before the control range's close", "arn:a\u{21}", true),
            ("nothing after the prefix", "arn:", false),
            ("no prefix at all", "role/not-an-arn", false),
            ("the prefix in the middle of the value", "an arn:aws:iam::1:role/x", false),
            ("a space inside the resource", "arn:aws:iam::123456789012:role/an auditor", false),
            ("a tab", "arn:aws:iam::123456789012:role/\tauditor", false),
            ("a line feed", "arn:aws:iam::123456789012:role/auditor\n", false),
            ("a fragment separator", "arn:aws:iam::123456789012:role/auditor#1", false),
            ("a delete character, the C1 range's open", "arn:a\u{7F}", false),
            ("a no-break space, the C1 range's close", "arn:a\u{A0}", false),
            ("a paragraph separator", "arn:a\u{2029}", false),
        ];
        for (case, value, admitted) in rows {
            let actual = is_a_published_arn(value);
            assert_eq!(
                actual, admitted,
                "case {case:?}: expected the class to admit {admitted}, got {actual} for \
                 {value:?}"
            );
        }
    }
}
