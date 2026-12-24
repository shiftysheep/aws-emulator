// SPDX-License-Identifier: CC0-1.0

//! The one modelled `@range` MAXIMUM this service declares and does not APPLY: the number of
//! hops a graph query's relation pattern asks to be traversed.
//!
//! # The rule
//!
//! `RelationPattern` carries `maxPathLength`, "the number of hops to query", with a modelled
//! `@range` of 1..5 (`smithy_query(query="shape", shape="RelationPattern")`). This API is
//! recorded SERVING a graph query that asks for MORE hops than that maximum — answered 200
//! with the traversal's own entities rather than refused — so the maximum is not applied to
//! the value a request states: it is the deepest walk the service RUNS. A query asking to be
//! taken further is taken as far as the service goes
//! ([`crate::state::MAX_GRAPH_PATH_LENGTH`]), which for any graph shallower than that is the
//! same answer a query naming the maximum itself is given.
//!
//! Nothing else is relaxed. The member's modelled MINIMUM still refuses a value below it —
//! a walk of no hops asks for no traversal — in the counted envelope stating the value every
//! other broken bound of this service's body takes ([`super::ranged_body_members`]); the page
//! size's own `@range`, which the request line carries, is untouched; and every other member
//! of the match keeps every clause it had.
//!
//! # WHY a seam in front of the walk
//!
//! The framework's centralized walk is deserialize -> validate -> handle, and the validate
//! step enforces every constraint the model declares before a handler runs, so no handler can
//! serve a request a modelled bound has already refused, and
//! `smithy_server_runtime::Service::override_refusal` can only reword such a refusal. What
//! this module does is put the deepest walk the service runs INTO the body that walk reads
//! ([`at_the_deepest_walk`]), and hand the rewritten request to the framework's own sequence —
//! which then validates, and refuses, exactly what it would have for a request stating that
//! depth itself.
//!
//! Nothing else of the request changes: the path, the method, the headers and every other
//! member travel on, and the handler, every other constraint and the modelled status stay the
//! framework's. A depth the bound ADMITS is never touched — the body reaches the walk as it
//! arrived — so this seam is reached only by a request the framework would otherwise refuse.
//! Dropping the bound from the generated input schema instead would not do: `skip_validation`
//! on a member drops every constraint of the member named, so it would drop the minimum this
//! service DOES apply.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, Operation, OperationContext, Service};
use ::std::marker::PhantomData;

/// The member of a graph query that carries its match clauses, as the wire spells it, then
/// the clause that states the relation to follow and the member of it this seam rewrites.
const MATCH_MEMBER: &str = "match";
const RELATION_PATTERN_MEMBER: &str = "relationPattern";
const MAX_PATH_LENGTH_MEMBER: &str = "maxPathLength";

/// `req` with every traversal depth above the deepest walk this service runs replaced by that
/// depth, or `None` when there is nothing to replace or the request cannot be rebuilt.
///
/// `None` covers a body that is no JSON object, one whose match clauses state no depth or
/// state one the modelled bound admits, and a request whose body cannot be replayed — each of
/// which is served exactly as it arrived, which for the last is the walk's own refusal of the
/// value the member carries.
fn at_the_deepest_walk(req: &RtRequest) -> Option<RtRequest> {
    let rewritten = body_at_the_deepest_walk(req.body().bytes()?)?;
    let Some(mut served) = req.try_clone() else {
        // Visible to an operator: this is the one path where the rule above is not applied,
        // so it is traced rather than passing silently as a refusal.
        ::tracing::warn!(
            "a graph query's traversal depth was left as the caller sent it: the request \
             cannot be rebuilt"
        );
        return None;
    };
    // A length the client advertised is corrected, so nothing downstream frames the rewritten
    // body by the length of the one that arrived.
    if served.headers().get("content-length").is_some() {
        let length = rewritten.len().to_string();
        let _ = served.headers_mut().try_insert("content-length", length);
    }
    *served.body_mut() = SdkBody::from(rewritten);
    Some(served)
}

/// `body` with every `maxPathLength` above the deepest walk this service runs replaced by
/// that depth, or `None` when it states none above it — so a request the bound admits is
/// never rebuilt.
///
/// Read at the position the model puts it at: inside one clause of the `match` list, under
/// the relation pattern. A depth the member's modelled type cannot hold, or one below the
/// minimum, is left exactly as it arrived and stays the walk's own refusal.
fn body_at_the_deepest_walk(body: &[u8]) -> Option<String> {
    let deepest = i64::try_from(crate::state::MAX_GRAPH_PATH_LENGTH).ok()?;
    let mut object = match ::serde_json::from_slice::<::serde_json::Value>(body).ok()? {
        ::serde_json::Value::Object(object) => object,
        _ => return None,
    };
    let clauses = object.get_mut(MATCH_MEMBER)?.as_array_mut()?;
    let mut rewritten = false;
    for clause in clauses.iter_mut() {
        let Some(relation) = clause
            .as_object_mut()
            .and_then(|clause| clause.get_mut(RELATION_PATTERN_MEMBER))
            .and_then(::serde_json::Value::as_object_mut)
        else {
            continue;
        };
        let asked = relation
            .get(MAX_PATH_LENGTH_MEMBER)
            .and_then(::serde_json::Value::as_i64);
        if asked.is_some_and(|hops| hops > deepest) {
            relation.insert(MAX_PATH_LENGTH_MEMBER.to_string(), deepest.into());
            rewritten = true;
        }
    }
    rewritten.then(|| ::serde_json::Value::Object(object).to_string())
}

/// Serves `O` at the deepest walk this service runs, and hands every other request on exactly
/// as it arrived.
///
/// Generic over the OPERATION, not over this service: the request is handed on to the front
/// that states a broken bound of a body member ([`super::ranged_body_members`]), which reads
/// the schema to validate against and the key to resolve off `O`'s own `impl Operation`, so
/// this seam cannot serve a different operation than the walk behind it.
pub(crate) struct ServedAtTheDeepestWalk<O>(pub(crate) PhantomData<O>);

impl<O: Operation> ErasedOperation for ServedAtTheDeepestWalk<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let rewritten = at_the_deepest_walk(req);
            let walked = rewritten.as_ref().unwrap_or(req);
            let stating_broken_bounds =
                super::ranged_body_members::RangedBodyMembers::<O>(PhantomData);
            stating_broken_bounds.run(svc, walked, ctx).await
        })
    }
}

#[cfg(test)]
mod tests {
    //! What this module puts into a body, over a SET of depths and clause shapes. The rule is
    //! driven through real requests in `tests/all/graph_query.rs`.

    use super::*;

    /// RULE: a traversal depth above the deepest walk this service runs is replaced by that
    /// depth and NOTHING else is, so what the handler reads is the same query taken as far as
    /// the service goes.
    ///
    /// The rows span the class: one hop above the maximum, far above it, the maximum itself,
    /// each depth the bound admits, a depth below the minimum, a depth the member's type
    /// cannot hold, a clause stating none, a relation pattern that is no object, a match
    /// carrying no relation clause, a body carrying no match, and a body that is no JSON
    /// object. SOURCE for the bound: `smithy_query(query="shape", shape="RelationPattern")`
    /// reports `maxPathLength` `@range` min 1, max 5.
    #[test]
    fn only_a_depth_above_the_deepest_walk_is_rewritten() {
        // (case, the body as the caller sent it, the body the walk is given)
        let rows: [(&str, &str, Option<&str>); 11] = [
            (
                "one hop above the modelled maximum",
                r#"{"match":[{"entityPattern":{"identifier":"a"}},{"relationPattern":{"relationDirection":"IN","maxPathLength":6}}]}"#,
                Some(
                    r#"{"match":[{"entityPattern":{"identifier":"a"}},{"relationPattern":{"relationDirection":"IN","maxPathLength":5}}]}"#,
                ),
            ),
            (
                "far above the modelled maximum",
                r#"{"match":[{"relationPattern":{"maxPathLength":1000}}]}"#,
                Some(r#"{"match":[{"relationPattern":{"maxPathLength":5}}]}"#),
            ),
            (
                "at the modelled maximum",
                r#"{"match":[{"relationPattern":{"maxPathLength":5}}]}"#,
                None,
            ),
            (
                "in the middle of the modelled range",
                r#"{"match":[{"relationPattern":{"maxPathLength":3}}]}"#,
                None,
            ),
            (
                "at the modelled minimum",
                r#"{"match":[{"relationPattern":{"maxPathLength":1}}]}"#,
                None,
            ),
            (
                "below the modelled minimum",
                r#"{"match":[{"relationPattern":{"maxPathLength":0}}]}"#,
                None,
            ),
            (
                "a depth the member's type cannot hold",
                r#"{"match":[{"relationPattern":{"maxPathLength":"six"}}]}"#,
                None,
            ),
            (
                "a relation pattern stating no depth",
                r#"{"match":[{"relationPattern":{"relationDirection":"OUT"}}]}"#,
                None,
            ),
            (
                "a relation pattern that is no object",
                r#"{"match":[{"relationPattern":"IN"}]}"#,
                None,
            ),
            ("a match carrying no relation clause", r#"{"match":[]}"#, None),
            ("a body that is no JSON object", r#"["a"]"#, None),
        ];
        for (case, sent, expected) in rows {
            let rewritten = body_at_the_deepest_walk(sent.as_bytes());
            match expected {
                Some(expected) => assert_eq!(
                    rewritten.as_deref(),
                    Some(expected),
                    "case {case:?}: expected the walk to be given {expected}, got {rewritten:?}"
                ),
                None => assert_eq!(
                    rewritten, None,
                    "case {case:?}: expected the body to travel as it arrived, got {rewritten:?}"
                ),
            }
        }

        // A body carrying no match at all travels as it arrived too.
        let without = body_at_the_deepest_walk(br#"{"maxResults":1}"#);
        assert_eq!(
            without, None,
            "case \"a body carrying no match\": expected the body to travel as it arrived, \
             got {without:?}"
        );
    }
}
