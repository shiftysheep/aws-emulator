// SPDX-License-Identifier: CC0-1.0

//! The ORDER a refusal of this service lists an enumerated type's admissible values in,
//! end to end over the wire.
//!
//! Every case drives the real wire path — an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the `restJson1` protocol and the boundary constraint
//! validation both run — and asserts the whole `message` of the 400, not just its status.
//!
//! The rule under test: a value outside an enumerated type is refused with the one message
//! AWS words for that class,
//!
//! ```text
//! 1 validation error detected: Value '<value>' at '<member path>' failed to satisfy
//! constraint: Member must satisfy enum value set: [<v1>, <v2>, …]
//! ```
//!
//! whose bracketed set lists the type's values in the order the front door's own table of
//! them is walked — ascending bucket of each value's string hash — and NOT in the order the
//! model declares the type's members in. The order is a property of the enumerated TYPE, so
//! one type is listed alike whatever member, operation, binding or depth carried the value.
//!
//! The rows differ along everything the rule generalises over: how many values the type
//! admits (two, three, four), whether that order differs from the model's declaration order
//! at all, which operation carried the value, and which binding it arrived in — a body
//! member, a query parameter, a member nested inside a union, and a member inside a list
//! element.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_amplifygen3_omega::EmulatedService;

/// The region every request below signs for.
const REGION: &str = "us-east-1";

/// A well-formed `BranchArn`, so a case about an enum member carries no second violation.
const BRANCH_ARN: &str = "arn:aws:amplifygen3:us-east-1:000000000000:app/demo\
                          /environment/production/branch/main";

/// A well-formed `AliasArn`, for the same reason.
const ALIAS_ARN: &str = "arn:aws:amplifygen3:us-east-1:000000000000:app/demo\
                         /environment/production/alias/main";

/// A well-formed `EnvironmentRoleArn`, for the same reason.
const ENVIRONMENT_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/amplify-demo";

/// An emulator holding only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: std::sync::Arc<engine::InMemoryEngine> =
        std::sync::Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// What a dispatched request answered: its status, its `restJson1` error shape name and its
/// body.
struct Reply {
    status: u16,
    error_code: String,
    body: Value,
}

impl Reply {
    /// The refusal's `message` member.
    fn message(&self) -> String {
        self.body
            .get("message")
            .or_else(|| self.body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// Send one request through the router, exactly as the server front door does.
async fn send(router: &MultiServiceRouter, method: &str, path: &str, body: Option<&Value>) -> Reply {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://amplifygen3.{REGION}.amazonaws.com{path}"))
        // An unverifiable placeholder signature: this suite tests the refusal wording, not
        // SigV4.
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/amplifygen3/\
                 aws4_request, SignedHeaders=host, Signature=00"
            ),
        );
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let response = router
        .dispatch(request.body(payload).expect("a well-formed request"))
        .await;
    let status = response.status().as_u16();
    let error_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string();
    let raw = response.into_body();
    let body = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| json!({"raw": String::from_utf8_lossy(&raw)}))
    };
    Reply {
        status,
        error_code,
        body,
    }
}

/// `value` as a query-string parameter carries it: RFC 3986 percent-encoding over everything
/// but the unreserved set, which is what an AWS SDK applies to a `@httpQuery` member.
fn percent_encoded(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC)
        .to_string()
}

/// The whole message AWS words for ONE value outside an enumerated type.
fn expected_message(value: &str, at: &str, value_set: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{at}' failed to satisfy constraint: \
         Member must satisfy enum value set: [{value_set}]"
    )
}

/// One case: a request carrying exactly one value outside its member's enumerated type.
struct Case {
    /// What the case is, for an assertion to name.
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The value the request carried in the offending member.
    value: &'static str,
    /// The member path the refusal names.
    at: &'static str,
    /// The value set the refusal states, in the order it states it.
    value_set: &'static str,
}

/// Every enumerated type, binding and depth this suite drives.
///
/// The declared halves come from the model
/// (`smithy_query(query="shape", shape="EnvironmentRolePermissionMode,PlanTier,
/// AccessControlScope,DnsManagementType,ApiKeyStatus,PublishableKeyAction,
/// RedirectStatusCode,EnvironmentVariableType")`); each `value_set` below is the order THIS
/// SERVICE states that type in, which leaves two of these eight where the model puts them
/// and moves six.
fn cases() -> Vec<Case> {
    vec![
        Case {
            // Declared `SCOPED, FULL`.
            case: "UpdateEnvironment: a permission mode in a body member",
            method: "PATCH",
            path: "/apps/demo/environments/production".to_string(),
            body: Some(json!({"EnvironmentRolePermissionMode": "PARTIAL"})),
            value: "PARTIAL",
            at: "environmentRolePermissionMode",
            value_set: "FULL, SCOPED",
        },
        Case {
            // The SAME type on another operation: the order belongs to the type.
            case: "CreateEnvironment: the same permission mode on a create",
            method: "POST",
            path: "/apps/demo/environments".to_string(),
            body: Some(json!({
                "EnvironmentName": "production",
                "EnvironmentRoleArn": ENVIRONMENT_ROLE_ARN,
                "EnvironmentRolePermissionMode": "READ_ONLY",
            })),
            value: "READ_ONLY",
            at: "environmentRolePermissionMode",
            value_set: "FULL, SCOPED",
        },
        Case {
            // Declared `BASIC, PRO`.
            case: "ListPlanViolations: a plan tier in a query parameter",
            method: "GET",
            path: "/violations?targetPlan=FREE".to_string(),
            body: None,
            value: "FREE",
            at: "targetPlan",
            value_set: "PRO, BASIC",
        },
        Case {
            // Declared `ALL_DEPLOYMENTS, NON_ACTIVE_DEPLOYMENTS`.
            case: "EnableAccessControl: a scope in a body member",
            method: "POST",
            path: "/apps/demo/environments/production/access-control".to_string(),
            body: Some(json!({"Scope": "SOME_DEPLOYMENTS"})),
            value: "SOME_DEPLOYMENTS",
            at: "scope",
            value_set: "NON_ACTIVE_DEPLOYMENTS, ALL_DEPLOYMENTS",
        },
        Case {
            // Three values, declared `ROUTE_53, MANUAL, NS_DELEGATION`.
            case: "CreateDomainAssociation: a three-value type in a body member",
            method: "POST",
            path: "/apps/demo/domains".to_string(),
            body: Some(json!({
                "DomainName": "example.com",
                "Routing": {"alias": {"AliasArn": ALIAS_ARN}},
                "DnsManagementType": "SELF_MANAGED",
            })),
            value: "SELF_MANAGED",
            at: "dnsManagementType",
            value_set: "NS_DELEGATION, MANUAL, ROUTE_53",
        },
        Case {
            // Four values, declared `HTTP_301, HTTP_302, HTTP_307, HTTP_308`, reached
            // inside a union.
            case: "UpdateDomainAssociation: a four-value type nested in a union",
            method: "PATCH",
            path: "/apps/demo/domains/example.com".to_string(),
            body: Some(json!({
                "Routing": {"redirect": {
                    "TargetUrl": "https://example.com/",
                    "StatusCode": "HTTP_303",
                }},
            })),
            value: "HTTP_303",
            at: "routing.redirect.statusCode",
            value_set: "HTTP_307, HTTP_308, HTTP_301, HTTP_302",
        },
        Case {
            // Declared `PLAINTEXT, SENSITIVE`, reached inside a list element.
            case: "PutEnvironmentVariables: a type inside a list element",
            method: "PUT",
            path: "/apps/demo/environments/production/environment-variables".to_string(),
            body: Some(json!({
                "EnvironmentVariables": [{
                    "Key": "THEME",
                    "Value": "dark",
                    "Type": "SECRET",
                }],
            })),
            value: "SECRET",
            at: "environmentVariables.1.member.type",
            value_set: "SENSITIVE, PLAINTEXT",
        },
        Case {
            // Declared `ACTIVE, INACTIVE` — a type the table happens to walk in the order
            // the model declares it, so the rule is not a reversal of that order.
            case: "ListApiKeys: a status in a query parameter, listed as declared",
            method: "GET",
            path: format!(
                "/branches/api-keys?branchArn={}&status=PENDING",
                percent_encoded(BRANCH_ARN)
            ),
            body: None,
            value: "PENDING",
            at: "status",
            value_set: "ACTIVE, INACTIVE",
        },
        Case {
            // Declared `REUSE, CREATE_NEW` — the second type the table walks as declared.
            case: "CreateDeployment: a key action in a body member, listed as declared",
            method: "POST",
            path: "/apps/demo/environments/production/deployments".to_string(),
            body: Some(json!({"PublishableKeyAction": "ROTATE"})),
            value: "ROTATE",
            at: "publishableKeyAction",
            value_set: "REUSE, CREATE_NEW",
        },
    ]
}

/// RULE: a value outside an enumerated type is refused with HTTP 400 `ValidationException`
/// whose message lists that type's values in the order this service's table of them is
/// walked.
#[tokio::test]
async fn an_enum_refusal_lists_the_value_set_in_the_order_the_table_is_walked() {
    let router = emulator();
    for Case {
        case,
        method,
        path,
        body,
        value,
        at,
        value_set,
    } in cases()
    {
        let reply = send(&router, method, &path, body.as_ref()).await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected HTTP 400 ValidationException, got {} {:?} {:?}",
            reply.status,
            reply.error_code,
            reply.body
        );
        let actual = reply.message();
        assert_eq!(
            actual,
            expected_message(value, at, value_set),
            "case {case:?}: expected the value set listed {value_set:?}, got {actual:?}"
        );
    }
}

/// RULE, stated as what the listing may NOT be: no clause above states its type in the order
/// the MODEL declares its members, where the two differ — which is the divergence this suite
/// exists for.
#[tokio::test]
async fn no_enum_clause_states_the_models_declaration_order_where_the_two_differ() {
    // (case, the order the model declares), for every type above whose stated order differs
    // from it. Source: the model, as `cases` cites it.
    let declared: [(&str, &str); 6] = [
        ("UpdateEnvironment", "SCOPED, FULL"),
        ("CreateEnvironment", "SCOPED, FULL"),
        ("ListPlanViolations", "BASIC, PRO"),
        ("EnableAccessControl", "ALL_DEPLOYMENTS, NON_ACTIVE_DEPLOYMENTS"),
        ("CreateDomainAssociation", "ROUTE_53, MANUAL, NS_DELEGATION"),
        ("PutEnvironmentVariables", "PLAINTEXT, SENSITIVE"),
    ];
    let router = emulator();
    for (operation, model_order) in declared {
        let Case {
            case,
            method,
            path,
            body,
            ..
        } = cases()
            .into_iter()
            .find(|case| case.case.starts_with(operation))
            .unwrap_or_else(|| panic!("{operation} has a row above"));
        let message = send(&router, method, &path, body.as_ref()).await.message();
        assert!(
            !message.contains(&format!("enum value set: [{model_order}]")),
            "case {case:?}: expected the model's order {model_order:?} not to be stated, \
             got {message:?}"
        );
    }
}

/// RULE: only the ORDER of the listing is this service's — a value the type DOES admit
/// passes validation, so whatever answers it is never a `ValidationException`.
#[tokio::test]
async fn a_value_the_type_admits_is_not_refused() {
    let router = emulator();
    // One row per binding the rows above drive an admitted value through: a query
    // parameter, two body members and a member nested in a union.
    let admitted: [(&str, &str, &str, Option<Value>); 4] = [
        (
            "a plan tier the type admits",
            "GET",
            "/violations?targetPlan=PRO",
            None,
        ),
        (
            "a permission mode the type admits",
            "PATCH",
            "/apps/demo/environments/production",
            Some(json!({"EnvironmentRolePermissionMode": "FULL"})),
        ),
        (
            "a scope the type admits",
            "POST",
            "/apps/demo/environments/production/access-control",
            Some(json!({"Scope": "NON_ACTIVE_DEPLOYMENTS"})),
        ),
        (
            "a redirect status code the type admits",
            "PATCH",
            "/apps/demo/domains/example.com",
            Some(json!({
                "Routing": {"redirect": {
                    "TargetUrl": "https://example.com/",
                    "StatusCode": "HTTP_308",
                }},
            })),
        ),
    ];
    for (case, method, path, body) in admitted {
        let reply = send(&router, method, path, body.as_ref()).await;
        assert_ne!(
            reply.error_code, "ValidationException",
            "case {case:?}: expected no constraint refusal, got {} {:?}",
            reply.status,
            reply.message()
        );
    }
}
