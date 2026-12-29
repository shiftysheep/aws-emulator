// SPDX-License-Identifier: CC0-1.0

//! WHICH class this service holds a member to for each modelled `@pattern` the framework's
//! boundary declares and does not apply as the model reads it — and nothing else about
//! applying one.
//!
//! # The rule
//!
//! A member's `@pattern` is a rule about the REQUEST: a value the expression does not admit
//! is refused in this service's constraint envelope, naming the member and quoting the
//! expression, before any state this service holds is looked at. The framework's constraint
//! walk cannot apply every expression a model declares as the model reads it — an expression
//! its engine will not compile is treated there as matching every value, and one it does
//! compile it may read more loosely than the model — so the values those expressions exclude
//! have to be found by a walk over the operation's own input.
//!
//! # Where that walk lives
//!
//! Not here. `service_common::unapplied_patterns` is the workspace's home for it, and
//! [`::service_common::unapplied_patterns::violations_outside_the_applied_class`] is the
//! entry point for the half this service needs: which positions of an operation's input
//! declare an expression is read off that operation's own INPUT SCHEMA, the values are taken
//! from the same built input the validating walk validates, each violation is reported at the
//! member path that walk reports a position at, and the clause quotes the member's DECLARED
//! expression. So no member of this service is named in a walk, and a model refresh that moves
//! an expression to another member needs no edit here.
//!
//! What stays with this service is the one choice that is the service's own: which VALUES the
//! class it holds a member to admits ([`admitted_values`]), keyed by the expression the model
//! declares for that member. The predicates themselves are `crate::state`'s, beside the
//! expression constants they belong to.
//!
//! # What this walk does NOT reach
//!
//! A map KEY: the validating walk captures a key as a path segment rather than as a leaf of
//! its own, so there is no position of its spelling for the shared walk to name. The one
//! modelled expression this service carries on a map key (`TagMap`'s `TagKey`) is therefore
//! still judged over the built input by the operation that accepts the map
//! (`crate::ops::tag_resource`, `crate::ops::create_email_contact`), which blames the map
//! MEMBER — see `crate::state::tag_map_key_violations`.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::service_common::unapplied_patterns::{violations_outside_the_applied_class, AdmittedValues};
use ::smithy_server_runtime::{Operation, ServerHttpProtocol, Violation};

/// Which values the class this service holds a member to admits, keyed by the expression the
/// MODEL declares for that member — `None` for an expression the framework's boundary applies
/// as the model reads it, which is every other expression this model declares (the
/// `EmailContactArn` grammar and the activation `Token` class among them).
///
/// Three expressions have an entry, each for a reason stated beside its predicate in
/// `crate::state`: `EmailContactName`'s character class and `TagKey`'s leading look-ahead are
/// expressions the boundary's engine will not compile at all, and `EmailContactAddress`'
/// expression is one it compiles and reads with a `.` looser than the ECMA-262 `.` the model
/// means. The class arrives as a PREDICATE over the value, so holding a caller's value to it
/// is a linear read of that value and no matching at all.
pub(crate) fn admitted_values(declared: &str) -> Option<AdmittedValues> {
    if declared == crate::state::EMAIL_CONTACT_NAME_PATTERN {
        return Some(crate::state::satisfies_email_contact_name_pattern as AdmittedValues);
    }
    if declared == crate::state::EMAIL_CONTACT_ADDRESS_PATTERN {
        return Some(crate::state::satisfies_email_contact_address_pattern as AdmittedValues);
    }
    if declared == crate::state::TAG_KEY_PATTERN {
        return Some(crate::state::satisfies_tag_key_pattern as AdmittedValues);
    }
    None
}

/// Every value of `req` outside the class [`admitted_values`] names for its member's declared
/// expression, for the operation `Op`.
///
/// `&[]`: every position this service's classes reach is a member of an operation's own input
/// shape, or an ELEMENT of one, so no nested body shape has to be named for the shared walk to
/// reach it. The ECHO each violation was collected with is dropped, because no clause of this
/// service states the value it refused (`super::validation`).
pub(crate) fn violations_outside<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    violations_outside_the_applied_class::<Op>(protocol, req, admitted_values, &[])
        .into_iter()
        .map(|(violation, _echo)| violation)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ::serde_json::{json, Value};
    use ::smithy_server_runtime::MultiServiceRouter;

    use super::*;

    /// One emulator with an empty store, mounted the way the router mounts this service.
    fn emulator() -> MultiServiceRouter {
        let engine = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(engine));
        router
    }

    /// Status and parsed body of one call signed for this service, through the production
    /// router — so what is asserted is what a signed SDK request observes.
    async fn call(
        router: &MultiServiceRouter,
        method: &str,
        uri: &str,
        body: Option<&Value>,
    ) -> (u16, Value) {
        let signing_name = crate::state::ARN_SERVICE;
        let mut builder = ::http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("{signing_name}.us-west-2.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDCONTACTS/20260101/us-west-2/\
                     {signing_name}/aws4_request, SignedHeaders=host, Signature=0000"
                ),
            );
        let payload = match body {
            Some(value) => {
                builder = builder.header("content-type", "application/json");
                ::bytes::Bytes::from(::serde_json::to_vec(value).expect("serialize the body"))
            }
            None => ::bytes::Bytes::new(),
        };
        let request = builder.body(payload).expect("a well-formed test request");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let parsed = if raw.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(&raw)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
        };
        (status, parsed)
    }

    /// Which member path a `fieldList` entry blames and the requirement it states.
    fn blamed(body: &Value) -> Vec<(String, String)> {
        body.get("fieldList")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("expected a fieldList, got {body:?}"))
            .iter()
            .map(|field| {
                (
                    field
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    field
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                )
            })
            .collect()
    }

    /// The requirement half a clause states for a member held to `published`, transcribed —
    /// so the case states the sentence independently of the code that renders it.
    fn pattern_requirement(published: &str) -> String {
        format!("Member must satisfy regular expression pattern: {published}")
    }

    /// `CreateEmailContact`'s modelled URI.
    const CREATE_URI: &str = "/2022-09-19/emailcontacts";

    /// The expression a refusal ADVERTISES for a member whose modelled `@pattern` is
    /// `EmailContactName`: the model writes it with neither anchor, so what this service
    /// publishes for it is that expression itself. Transcribed, so the case states the
    /// published expression independently of the code that renders it.
    const PUBLISHED_NAME_PATTERN: &str = r"[\w-.~]+";

    /// The same for `EmailContactAddress`, which the model writes with both anchors.
    const PUBLISHED_ADDRESS_PATTERN: &str = "(.+)@(.+)";

    /// The same for `TagKey`, also written with both anchors.
    const PUBLISHED_TAG_KEY_PATTERN: &str = r"(?!aws:).{1,128}";

    /// One declared expression and the class, if any, this service holds its member to.
    struct Declared {
        /// What the row is a case of, named in every assertion it drives.
        case: &'static str,
        /// The expression the MODEL declares for the member.
        expression: &'static str,
        /// A value the class admits and a value it refuses, or `None` for an expression the
        /// boundary applies as the model reads it, which has no class at all.
        class: Option<ClassSpan>,
    }

    /// One value the class admits and one it refuses — enough to tell two predicates apart.
    struct ClassSpan {
        admitted: &'static str,
        refused: &'static str,
    }

    /// RULE: the class a value is held to is keyed by the expression the MODEL declares for
    /// its member, and only the three expressions the boundary does not apply as the model
    /// reads them have one.
    ///
    /// The rows span what the rule generalises over: each of the three expressions that have a
    /// class, a declared expression of this model that has none (the ARN grammar, the
    /// activation `Token` class), an expression of another model's shape, and no expression at
    /// all. For each class the row also carries one value it admits and one it refuses, so an
    /// entry cannot be wired to the wrong predicate.
    #[test]
    fn only_the_expressions_the_boundary_leaves_unapplied_have_a_class() {
        let rows = [
            Declared {
                case: "the email-contact name class",
                expression: crate::state::EMAIL_CONTACT_NAME_PATTERN,
                class: Some(ClassSpan {
                    admitted: "on-call.primary~1",
                    refused: "on call",
                }),
            },
            Declared {
                case: "the email-contact address expression",
                expression: crate::state::EMAIL_CONTACT_ADDRESS_PATTERN,
                class: Some(ClassSpan {
                    admitted: "oncall@example.com",
                    refused: "oncall@example.com\r",
                }),
            },
            Declared {
                case: "the tag-key expression",
                expression: crate::state::TAG_KEY_PATTERN,
                class: Some(ClassSpan {
                    admitted: "owner",
                    refused: "aws:owner",
                }),
            },
            Declared {
                case: "the declared email-contact ARN grammar",
                expression:
                    "^arn:aws:notifications-contacts::[0-9]{12}:emailcontact/[a-z0-9]{27}$",
                class: None,
            },
            Declared {
                case: "the activation token class",
                expression: "^[a-z0-9]{7}$",
                class: None,
            },
            Declared {
                case: "an expression of another model",
                expression: "^[A-Za-z0-9._-]+$",
                class: None,
            },
            Declared {
                case: "no expression at all",
                expression: "",
                class: None,
            },
        ];
        for row in rows {
            let case = row.case;
            let applied = admitted_values(row.expression);
            assert_eq!(
                applied.is_some(),
                row.class.is_some(),
                "case {case:?}: expected a class to be {}, got {}",
                if row.class.is_some() {
                    "named"
                } else {
                    "absent"
                },
                if applied.is_some() { "named" } else { "absent" },
            );
            let (Some(admits), Some(span)) = (applied, row.class) else {
                continue;
            };
            assert!(
                admits(span.admitted),
                "case {case:?}: the class must admit {:?}, it did not",
                span.admitted
            );
            assert!(
                !admits(span.refused),
                "case {case:?}: the class must refuse {:?}, it did not",
                span.refused
            );
        }
    }

    /// RULE: a class is stated here for either of two reasons about the BOUNDARY's own
    /// reading of the declared expression, and which reason it is, is read off that engine
    /// rather than claimed in prose: it compiles none of the expression (so every value is
    /// admitted there), or it compiles the expression and reads it more LOOSELY than the model
    /// — in which case the class stated here only has to be narrower than that reading, and the
    /// two agree on every value the boundary's own reading already excludes.
    #[test]
    fn each_class_is_stated_for_the_reading_the_boundary_applies() {
        // (case, the declared expression, whether the boundary's engine compiles it at all)
        let rows = [
            (
                "the name class, whose character class the boundary's engine refuses",
                crate::state::EMAIL_CONTACT_NAME_PATTERN,
                false,
            ),
            (
                "the tag-key expression, whose look-ahead the boundary's engine refuses",
                crate::state::TAG_KEY_PATTERN,
                false,
            ),
            (
                "the address expression, which the boundary compiles and reads loosely",
                crate::state::EMAIL_CONTACT_ADDRESS_PATTERN,
                true,
            ),
        ];
        for (case, declared, compiled) in rows {
            let applied = ::service_common::unapplied_patterns::applied_at_the_boundary(declared);
            assert_eq!(
                applied, compiled,
                "case {case:?}: expected the boundary to {}apply {declared:?}, got {applied}",
                if compiled { "" } else { "not " },
            );
        }

        // The address expression is the "reads it loosely" reason, which only holds if that
        // walk APPLIES the expression: it refuses a value its own `.` excludes, and admits one
        // only the modelled ECMA-262 `.` excludes. Both halves are read off the framework's own
        // constraint walk over the built input, never asserted in prose.
        // (case, the address, whether the BOUNDARY's walk refuses it, whether the class does)
        let addresses = [
            (
                "a line feed, the one terminator both readings exclude",
                "oncall@example.com\n",
                true,
                true,
            ),
            (
                "no separator at all, which neither reading admits",
                "oncall.example.com",
                true,
                true,
            ),
            (
                "nothing before the separator",
                "@example.com",
                true,
                true,
            ),
            (
                "a carriage return, which only the modelled `.` excludes",
                "oncall@example.com\r",
                false,
                true,
            ),
            (
                "a line separator, which only the modelled `.` excludes",
                "oncall@exa\u{2028}mple.com",
                false,
                true,
            ),
            (
                "a paragraph separator, which only the modelled `.` excludes",
                "\u{2029}oncall@example.com",
                false,
                true,
            ),
            (
                "an address every reading admits",
                "oncall@example.com",
                false,
                false,
            ),
        ];
        let admits = admitted_values(crate::state::EMAIL_CONTACT_ADDRESS_PATTERN)
            .expect("the address expression carries a class");
        for (case, address, refused_by_the_boundary, refused_by_the_class) in addresses {
            let walked = walked_address_patterns(address);
            assert_eq!(
                walked, refused_by_the_boundary,
                "case {case:?}: expected the boundary's walk to {}refuse {address:?}, got \
                 {walked}",
                if refused_by_the_boundary { "" } else { "not " },
            );
            assert_eq!(
                !admits(address),
                refused_by_the_class,
                "case {case:?}: expected the class to {}refuse {address:?}",
                if refused_by_the_class { "" } else { "not " },
            );
        }
    }

    /// Whether the framework's own constraint walk states an `emailAddress` `@pattern` clause
    /// for a `CreateEmailContact` input carrying `address` — the walk every request of this
    /// service is read through, so what it admits here is what it admits on the wire.
    fn walked_address_patterns(address: &str) -> bool {
        let input = crate::ops::types::CreateEmailContactInput {
            name: "oncall".to_string(),
            email_address: address.to_string(),
            tags: None,
        };
        ::aws_smithy_schema_server::constraints::validate(
            &input,
            crate::ops::types::CREATE_EMAIL_CONTACT_INPUT_SCHEMA,
        )
        .into_iter()
        .any(|violation| {
            violation.path == "emailAddress"
                && violation.kind
                    == ::aws_smithy_schema_server::ViolationKind::Pattern(
                        crate::state::EMAIL_CONTACT_ADDRESS_PATTERN.to_string(),
                    )
        })
    }

    /// One request this walk refuses, and the clauses its one answer blames.
    struct Refused {
        /// What the row is a case of, named in every assertion it drives.
        case: &'static str,
        method: &'static str,
        uri: String,
        /// The request body, or `None` for an operation that carries none.
        body: Option<Value>,
        /// The member path each clause blames and the expression this service publishes for
        /// it, in the order the one answer states them.
        clauses: Vec<(&'static str, &'static str)>,
    }

    /// RULE: a value outside the class its member's declared expression is held to is refused
    /// before the handler runs, at the member path the validating walk reports that position
    /// at, with the member's declared expression quoted — whichever operation carried it and
    /// whichever position of the input it sits at.
    ///
    /// Both former homes of that finding are driven: a TOP-LEVEL member of
    /// `CreateEmailContact` (`name`, `emailAddress`) and an ELEMENT of `UntagResource`'s
    /// `tagKeys` list, whose path names the position the caller wrote the value at.
    #[tokio::test]
    async fn a_value_outside_the_applied_class_is_refused_at_its_declared_position() {
        let router = emulator();
        let unminted = crate::state::contact_arn(&"a".repeat(crate::state::CONTACT_ID_LEN))
            .replace('/', "%2F");
        let cases = vec![
            Refused {
                case: "a name carrying a character the class excludes",
                method: "POST",
                uri: CREATE_URI.to_string(),
                body: Some(json!({ "name": "on call", "emailAddress": "oncall@example.com" })),
                clauses: vec![("name", PUBLISHED_NAME_PATTERN)],
            },
            Refused {
                case: "a name carrying a letter outside the ASCII class the model means",
                method: "POST",
                uri: CREATE_URI.to_string(),
                body: Some(json!({ "name": "équipe", "emailAddress": "oncall@example.com" })),
                clauses: vec![("name", PUBLISHED_NAME_PATTERN)],
            },
            Refused {
                case: "an address carrying a line terminator the boundary's reading admits",
                method: "POST",
                uri: CREATE_URI.to_string(),
                body: Some(
                    json!({ "name": "oncall", "emailAddress": "oncall@exa\u{2028}mple.com" }),
                ),
                clauses: vec![("emailAddress", PUBLISHED_ADDRESS_PATTERN)],
            },
            Refused {
                case: "a name and an address both outside their classes, in one request",
                method: "POST",
                uri: CREATE_URI.to_string(),
                body: Some(
                    json!({ "name": "on call", "emailAddress": "oncall@example.com\r" }),
                ),
                clauses: vec![
                    ("name", PUBLISHED_NAME_PATTERN),
                    ("emailAddress", PUBLISHED_ADDRESS_PATTERN),
                ],
            },
            Refused {
                case: "a reserved key second among the tagKeys elements",
                method: "DELETE",
                uri: format!("/tags/{unminted}?tagKeys=team&tagKeys=aws%3Aowner"),
                body: None,
                clauses: vec![("tagKeys.2.member", PUBLISHED_TAG_KEY_PATTERN)],
            },
            Refused {
                case: "two tagKeys elements outside the class, at the positions written",
                method: "DELETE",
                uri: format!(
                    "/tags/{unminted}?tagKeys=aws%3Aowner&tagKeys=team&tagKeys=aws%3Acost"
                ),
                body: None,
                clauses: vec![
                    ("tagKeys.1.member", PUBLISHED_TAG_KEY_PATTERN),
                    ("tagKeys.3.member", PUBLISHED_TAG_KEY_PATTERN),
                ],
            },
        ];
        for row in cases {
            let case = row.case;
            let (status, answered) = call(&router, row.method, &row.uri, row.body.as_ref()).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} / {answered:?}"
            );
            let expected: Vec<(String, String)> = row
                .clauses
                .iter()
                .map(|(path, published)| ((*path).to_string(), pattern_requirement(published)))
                .collect();
            let actual = blamed(&answered);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            let message = answered
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default();
            for (path, published) in &row.clauses {
                let clause = format!(
                    "Value at '{path}' failed to satisfy constraint: {}",
                    pattern_requirement(published)
                );
                assert!(
                    message.contains(&clause),
                    "case {case:?}: expected the sentence to carry {clause:?}, got {message:?}"
                );
            }
        }
    }

    /// RULE: a value INSIDE every class is not refused by this walk at all — so the refusal
    /// above is the class deciding against the value and not the walk deciding against the
    /// member.
    #[tokio::test]
    async fn a_request_inside_every_applied_class_is_not_refused() {
        let router = emulator();
        let (status, answered) = call(
            &router,
            "POST",
            "/2022-09-19/emailcontacts",
            Some(&json!({
                "name": "on-call.primary~1",
                "emailAddress": "oncall@example.com",
                "tags": { "owner": "infra" }
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case \"every value inside its class\": expected 201, got {status} / {answered:?}"
        );
    }
}
