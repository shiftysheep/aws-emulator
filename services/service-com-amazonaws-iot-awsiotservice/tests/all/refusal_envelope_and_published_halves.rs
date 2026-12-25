// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the three halves of this service's constraint refusal that
//! are read off the MEMBER and the constraint CLASS rather than off the operation or the
//! request: which ENVELOPE opens the message, which `@pattern` EXPRESSION a clause quotes,
//! and whether a clause states the value that was rejected.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name — so what is asserted is what an AWS SDK client
//! would see, not an internal function's return value.
//!
//! The rules under test, none of them keyed to one operation or one submitted value:
//!
//! * the envelope carries the error count — `1 validation error detected: ` — for every
//!   member and class but one: the id a command of the commands plane is addressed by,
//!   outside either end of its `@length`, is stated under `Validation error detected: ` with
//!   no count at all. It is the MEMBER and the CLASS that carry that decision, so it holds on
//!   every operation addressing a command and not on the plane: the SAME member outside its
//!   `@pattern`, and a sibling member of the same plane outside its own bound, keep the count;
//! * the expression a clause quotes is the one this service publishes for the member's SHAPE:
//!   the model's text without the whole-value anchors wrapped around it, except for the
//!   expressions it publishes as the model declares them — the software package catalog's
//!   names and the parameter name a command listing filters on — which keep both anchors;
//! * whether a clause states the rejected value is the class's own decision, with the
//!   exceptions read off the member: a string outside its `@length` or its `@pattern` states
//!   the text the request sent, a numeric member outside its `@range` names the bound alone
//!   except at the member a listing's row count is asked for through, and a value outside an
//!   enumerated set is quoted except at the members whose sets this service advertises alone.
//!
//! The rows span what the rules generalise over rather than one recorded request: four
//! operations addressing a command by the same member and two more members of that same
//! plane, three published expressions across four shapes, both ends of a `@range` bound at
//! two widths and under both names this model gives a listing's row count, members bound to
//! the URI path, to the query string and to the body, and several rejected values per member.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::ops::types::shared_types::{
    DOMAIN_CONFIGURATION_STATUS_VALUES, LOG_TARGET_TYPE_VALUES, SORT_ORDER_VALUES,
};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every call below is signed for. No refusal here is regional, so no assertion
/// depends on it.
const REGION: &str = "ap-south-1";

/// The error shape the software-package and commands planes model for an invalid request, as
/// the wire names it.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The error shape the classic IoT surface refuses an invalid request with, as this service
/// names it on the wire: the shape name qualified with its API doc namespace.
const QUALIFIED_INVALID_REQUEST: &str =
    "InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/";

/// `CommandId`'s declared maximum (`smithy_query(query="shape",shape="CommandId")`:
/// `length 1..64, pattern ^[a-zA-Z0-9_-]+$`).
const MAX_COMMAND_ID: usize = 64;

/// `DisplayName`'s declared maximum, the sibling member `UpdateCommand` carries
/// (`smithy_query(query="operation",operation="UpdateCommand")`: `length 0..64`).
const MAX_DISPLAY_NAME: usize = 64;

/// `CommandParameterName`'s declared maximum
/// (`smithy_query(query="shape",shape="CommandParameterName")`: `length 1..192`,
/// `pattern ^[.$a-zA-Z0-9_-]+$`).
const MAX_COMMAND_PARAMETER_NAME: usize = 192;

/// `PackageName`'s declared maximum (`smithy_query(query="shape",shape="PackageName")`:
/// `length 1..128, pattern ^[a-zA-Z0-9-_.]+$`).
const MAX_PACKAGE_NAME: usize = 128;

/// The expression `com.amazonaws.iot#CommandId` carries, as this service publishes it: the
/// model's own text without the whole-value anchors it wraps the expression in.
const COMMAND_ID_EXPRESSION: &str = "[a-zA-Z0-9_-]+";

/// The expression the software package catalog's `com.amazonaws.iot#PackageName` and
/// `com.amazonaws.iot#VersionName` carry, as this service publishes it: the model's own text,
/// both anchors kept (`smithy_query(query="shape",shape="PackageName,VersionName")`).
const PACKAGE_CATALOG_NAME_EXPRESSION: &str = "^[a-zA-Z0-9-_.]+$";

/// The expression `com.amazonaws.iot#CommandParameterName` carries, as this service publishes
/// it: the model's own text, both anchors kept.
const COMMAND_PARAMETER_NAME_EXPRESSION: &str = "^[.$a-zA-Z0-9_-]+$";

/// Both bounds of `com.amazonaws.iot#PageSize`, the row count of the classic surface's
/// paginated readers (`smithy_query(query="shape",shape="PageSize")`: `range 1..250`).
const MIN_PAGE_SIZE: i64 = 1;
const MAX_PAGE_SIZE: i64 = 250;

/// Both bounds of `com.amazonaws.iot#RegistryMaxResults`, the thing registry's own row count
/// (`smithy_query(query="shape",shape="RegistryMaxResults"`): `range 1..250`).
const MIN_REGISTRY_MAX_RESULTS: i64 = 1;
const MAX_REGISTRY_MAX_RESULTS: i64 = 250;

/// `com.amazonaws.iot#CommandMaxResults`' maximum — a SECOND bound width, so no row's
/// expectation can be read off one number
/// (`smithy_query(query="shape",shape="CommandMaxResults")`: `range 1..100`).
const MAX_COMMAND_MAX_RESULTS: i64 = 100;

/// A character none of the three expressions above admits, so a value carrying it is refused
/// by whichever of them its member declares — and one no URI or query string has to encode.
const OUTSIDE_EVERY_EXPRESSION: char = '~';

/// A SigV4 `Authorization` header whose credential scope names the `iot` signing name and
/// [`REGION`]: the scope is how the router picks the claiming service. The signature itself is
/// never checked here — the harness turns request authentication off, exactly as an
/// unauthenticated emulator runs.
fn signed_for_iot() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    /// The `x-amzn-errortype` header, verbatim — including any namespace the shape name is
    /// qualified with.
    error_code: Option<String>,
    body: Value,
}

impl Reply {
    /// The `message` the error body carries, or the empty string when it carries none.
    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it, reached the
/// way the production router reaches it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://iot.{REGION}.amazonaws.com{path}"))
            .header("authorization", signed_for_iot())
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_code,
            body,
        }
    }
}

/// One request the model's constraints refuse: what it is, how it is addressed, the error
/// shape the wire must name and the WHOLE message the body must carry, envelope included.
struct Refused {
    case: String,
    method: &'static str,
    path: String,
    body: Option<Value>,
    error_code: &'static str,
    message: String,
}

/// The envelope every refusal of this service opens with but the one below: the framework's
/// own, counting the clauses it states.
fn counted(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The envelope the one member and class stated without the error count opens with.
fn uncounted(clause: &str) -> String {
    format!("Validation error detected: {clause}")
}

/// The clause for a string past a `@length` maximum, stated with the text the request sent.
fn past_the_maximum(value: &str, member: &str, maximum: usize) -> String {
    format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Member must have length \
         less than or equal to {maximum}"
    )
}

/// The clause for a string outside a `@pattern`, stated with the text the request sent and
/// the expression this service publishes for that member's shape.
fn outside_the_expression(value: &str, member: &str, expression: &str) -> String {
    format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Member must satisfy \
         regular expression pattern: {expression}"
    )
}

/// The clause for a numeric member outside a `@range` bound, stated WITH the number that
/// broke it.
fn numeric_outside(member: &str, asked_for: i64, bound: i64, end: &str) -> String {
    format!(
        "Value '{asked_for}' at '{member}' failed to satisfy constraint: Member must have \
         value {end} than or equal to {bound}"
    )
}

/// The same clause stated with NO value at all.
fn numeric_outside_withheld(member: &str, bound: i64, end: &str) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Member must have value {end} than \
         or equal to {bound}"
    )
}

/// The four operations that address a command by `commandId`, with the method and the body
/// each takes (`smithy_query(query="operation",operation="CreateCommand,GetCommand,UpdateCommand,DeleteCommand")`).
fn command_operations() -> [(&'static str, &'static str, Option<Value>); 4] {
    [
        ("CreateCommand", "PUT", Some(json!({}))),
        ("GetCommand", "GET", None),
        ("UpdateCommand", "PATCH", Some(json!({}))),
        ("DeleteCommand", "DELETE", None),
    ]
}

/// Every row of the envelope and expression table.
fn refused_requests() -> Vec<Refused> {
    let mut rows = Vec::new();

    // THE UNCOUNTED ENVELOPE: a command id past `CommandId`'s maximum, on each of the four
    // operations that address a command by it, at three lengths past that maximum.
    for (operation, method, body) in command_operations() {
        for length in [MAX_COMMAND_ID + 1, 90, 200] {
            let command_id = "c".repeat(length);
            rows.push(Refused {
                case: format!("{operation} under an id of {length} characters"),
                method,
                path: format!("/commands/{command_id}"),
                body: body.clone(),
                error_code: VALIDATION_EXCEPTION,
                message: uncounted(&past_the_maximum(&command_id, "commandId", MAX_COMMAND_ID)),
            });
        }
        // THE COUNTED ENVELOPE at the very same member: outside its `@pattern`, where the
        // expression is published without the anchors the model wraps it in.
        let command_id = format!("probe{OUTSIDE_EVERY_EXPRESSION}command");
        rows.push(Refused {
            case: format!("{operation} under an id outside its expression"),
            method,
            path: format!("/commands/{command_id}"),
            body: body.clone(),
            error_code: VALIDATION_EXCEPTION,
            message: counted(&outside_the_expression(
                &command_id,
                "commandId",
                COMMAND_ID_EXPRESSION,
            )),
        });
    }

    // THE COUNTED ENVELOPE at two other members of the SAME plane, so the row above is about
    // the member and not about the plane: the display name a command update carries in its
    // BODY, and the parameter name a command listing filters on in its QUERY string.
    let display_name = "d".repeat(MAX_DISPLAY_NAME + 1);
    rows.push(Refused {
        case: "UpdateCommand with a displayName past its maximum".to_string(),
        method: "PATCH",
        path: "/commands/probe-command".to_string(),
        body: Some(json!({ "displayName": display_name })),
        error_code: VALIDATION_EXCEPTION,
        message: counted(&past_the_maximum(
            &display_name,
            "displayName",
            MAX_DISPLAY_NAME,
        )),
    });
    let parameter_name = "p".repeat(MAX_COMMAND_PARAMETER_NAME + 1);
    rows.push(Refused {
        case: "ListCommands filtered on a parameter name past its maximum".to_string(),
        method: "GET",
        path: format!("/commands?commandParameterName={parameter_name}"),
        body: None,
        error_code: VALIDATION_EXCEPTION,
        message: counted(&past_the_maximum(
            &parameter_name,
            "commandParameterName",
            MAX_COMMAND_PARAMETER_NAME,
        )),
    });

    // THE EXPRESSIONS PUBLISHED AS THE MODEL DECLARES THEM: the parameter name a command
    // listing filters on, and the two names the software package catalog addresses a package
    // and a version by — each quoted with both anchors.
    let parameter_name = format!("probe{OUTSIDE_EVERY_EXPRESSION}level");
    rows.push(Refused {
        case: "ListCommands filtered on a parameter name outside its expression".to_string(),
        method: "GET",
        path: format!("/commands?commandParameterName={parameter_name}"),
        body: None,
        error_code: VALIDATION_EXCEPTION,
        message: counted(&outside_the_expression(
            &parameter_name,
            "commandParameterName",
            COMMAND_PARAMETER_NAME_EXPRESSION,
        )),
    });
    let package_name = format!("probe{OUTSIDE_EVERY_EXPRESSION}package");
    rows.push(Refused {
        case: "DeletePackageVersion under a package name outside its expression".to_string(),
        method: "DELETE",
        path: format!("/packages/{package_name}/versions/1.0.0"),
        body: None,
        error_code: VALIDATION_EXCEPTION,
        message: counted(&outside_the_expression(
            &package_name,
            "packageName",
            PACKAGE_CATALOG_NAME_EXPRESSION,
        )),
    });
    let version_name = format!("probe{OUTSIDE_EVERY_EXPRESSION}version");
    rows.push(Refused {
        case: "DeletePackageVersion under a version name outside its expression".to_string(),
        method: "DELETE",
        path: format!("/packages/probe-package/versions/{version_name}"),
        body: None,
        error_code: VALIDATION_EXCEPTION,
        message: counted(&outside_the_expression(
            &version_name,
            "versionName",
            PACKAGE_CATALOG_NAME_EXPRESSION,
        )),
    });
    let package_name = "p".repeat(MAX_PACKAGE_NAME + 1);
    rows.push(Refused {
        case: "GetPackage under a name past its maximum".to_string(),
        method: "GET",
        path: format!("/packages/{package_name}"),
        body: None,
        error_code: VALIDATION_EXCEPTION,
        message: counted(&past_the_maximum(
            &package_name,
            "packageName",
            MAX_PACKAGE_NAME,
        )),
    });

    // THE NUMERIC HALF: the two names this model gives a listing's row count, at either end
    // of two bound widths. `maxResults` is stated with the number that was asked for and
    // `pageSize` names the bound alone, so the decision is the MEMBER's.
    for (operation, path, asked_for, bound, end) in [
        (
            "ListThings",
            "/things",
            MAX_REGISTRY_MAX_RESULTS + 1,
            MAX_REGISTRY_MAX_RESULTS,
            "less",
        ),
        (
            "ListThings",
            "/things",
            MIN_REGISTRY_MAX_RESULTS - 1,
            MIN_REGISTRY_MAX_RESULTS,
            "greater",
        ),
        (
            "ListCommands",
            "/commands",
            MAX_COMMAND_MAX_RESULTS + 1,
            MAX_COMMAND_MAX_RESULTS,
            "less",
        ),
    ] {
        rows.push(Refused {
            case: format!("{operation} asking for maxResults={asked_for}"),
            method: "GET",
            path: format!("{path}?maxResults={asked_for}"),
            body: None,
            error_code: if operation == "ListCommands" {
                VALIDATION_EXCEPTION
            } else {
                QUALIFIED_INVALID_REQUEST
            },
            message: counted(&numeric_outside("maxResults", asked_for, bound, end)),
        });
    }
    for (operation, method, path, body) in [
        (
            "ListAttachedPolicies",
            "POST",
            "/attached-policies/probe-thing",
            Some(json!({})),
        ),
        ("ListPolicies", "GET", "/policies", None),
        ("ListRoleAliases", "GET", "/role-aliases", None),
    ] {
        for (asked_for, bound, end) in [
            (MAX_PAGE_SIZE + 1, MAX_PAGE_SIZE, "less"),
            (MIN_PAGE_SIZE - 1, MIN_PAGE_SIZE, "greater"),
        ] {
            rows.push(Refused {
                case: format!("{operation} asking for pageSize={asked_for}"),
                method,
                path: format!("{path}?pageSize={asked_for}"),
                body: body.clone(),
                error_code: QUALIFIED_INVALID_REQUEST,
                message: counted(&numeric_outside_withheld("pageSize", bound, end)),
            });
        }
    }

    rows
}

/// RULE: a constraint refusal of this service opens with the counted envelope for every
/// member and class but the id a command is addressed by outside its `@length`, which opens
/// with the uncounted one; it quotes the expression this service publishes for the member's
/// own shape; and each clause states the value the request sent or the requirement alone by
/// its class — on every operation that carries such a member and whatever the request sent.
#[tokio::test]
async fn a_refusal_states_the_envelope_expression_and_value_half_of_its_member() {
    for case in refused_requests() {
        // A fresh emulator per row: a constraint refusal is decided by the REQUEST, so it
        // must not depend on what another row left behind.
        let emulator = Emulator::new();
        let reply = emulator
            .call(case.method, &case.path, case.body.as_ref())
            .await;
        assert_eq!(
            reply.status, 400,
            "case {:?}: expected status 400, got {} {:?}",
            case.case, reply.status, reply.body
        );
        assert_eq!(
            reply.error_code.as_deref(),
            Some(case.error_code),
            "case {:?}: expected x-amzn-errortype {:?}, got {:?}",
            case.case,
            case.error_code,
            reply.error_code
        );
        assert_eq!(
            reply.message(),
            case.message,
            "case {:?}: expected message {:?}, got {:?}",
            case.case,
            case.message,
            reply.message()
        );
    }
}

/// One request refused for a value outside an enumerated set: what it is, how it is
/// addressed, the error shape the wire must name, the member the clause is stated at, the set
/// that member's type declares, whether the clause states the rejected value, and the value
/// the request sent.
struct EnumRefused {
    case: &'static str,
    method: &'static str,
    path: &'static str,
    body: Option<Value>,
    error_code: &'static str,
    member: &'static str,
    declared: &'static [&'static str],
    states_the_value: bool,
    submitted: &'static str,
}

/// RULE: a clause about a value outside an ENUMERATED set states the set the member's type
/// declares, and states the rejected value for every member but the ones whose sets this
/// service advertises alone — the status a domain-configuration update proposes among them.
///
/// The rows differ along what that rule generalises over: the member, the type it targets and
/// the value the request sent. Each set is this crate's own declaration of that type
/// (`crate::ops::types::shared_types`), so a model revision moves the rows with it.
#[tokio::test]
async fn an_enumerated_clause_withholds_the_value_only_for_the_advertised_sets() {
    let rows = [
        EnumRefused {
            // The member this service advertises the set alone for: the status an update
            // moves a domain configuration TO (`DomainConfigurationStatus`, ENABLED and
            // DISABLED, `smithy_query(query="shape",shape="DomainConfigurationStatus")`).
            case: "UpdateDomainConfiguration moving a configuration to an unmodelled status",
            method: "PUT",
            path: "/domainConfigurations/probe-domain",
            body: Some(json!({ "domainConfigurationStatus": "PAUSED" })),
            error_code: QUALIFIED_INVALID_REQUEST,
            member: "domainConfigurationStatus",
            declared: DOMAIN_CONFIGURATION_STATUS_VALUES,
            states_the_value: false,
            submitted: "PAUSED",
        },
        EnumRefused {
            // Another enumerated member of the classic surface, bound to the query string,
            // which keeps the value: the type a logging target is addressed by.
            case: "DeleteV2LoggingLevel for an unmodelled target type",
            method: "DELETE",
            path: "/v2LoggingLevel?targetType=NOT_A_REAL_TYPE&targetName=probe",
            body: None,
            error_code: QUALIFIED_INVALID_REQUEST,
            member: "targetType",
            declared: LOG_TARGET_TYPE_VALUES,
            states_the_value: true,
            submitted: "NOT_A_REAL_TYPE",
        },
        EnumRefused {
            // And one on the commands plane, so the decision is not the plane's either.
            case: "ListCommands sorted in an unmodelled order",
            method: "GET",
            path: "/commands?sortOrder=SIDEWAYS",
            body: None,
            error_code: VALIDATION_EXCEPTION,
            member: "sortOrder",
            declared: SORT_ORDER_VALUES,
            states_the_value: true,
            submitted: "SIDEWAYS",
        },
    ];

    for EnumRefused {
        case,
        method,
        path,
        body,
        error_code,
        member,
        declared,
        states_the_value,
        submitted,
    } in rows
    {
        let emulator = Emulator::new();
        let reply = emulator.call(method, path, body.as_ref()).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected status 400, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_code.as_deref(),
            Some(error_code),
            "case {case:?}: expected x-amzn-errortype {error_code:?}, got {:?}",
            reply.error_code
        );
        let value_half = if states_the_value {
            format!("Value '{submitted}' ")
        } else {
            "Value ".to_string()
        };
        let opening = format!(
            "1 validation error detected: {value_half}at '{member}' failed to satisfy \
             constraint: Member must satisfy enum value set: ["
        );
        assert!(
            reply.message().starts_with(&opening),
            "case {case:?}: expected the message to open {opening:?}, got {:?}",
            reply.message()
        );
        // The ORDER the set is listed in is pinned by the suite that drives it
        // (`tests/all/client_error_response_wording.rs`); what this row states is that the
        // set is the TYPE's own, whole and with nothing else in it.
        let stated_set = reply
            .message()
            .rsplit_once('[')
            .and_then(|(_, tail)| tail.strip_suffix(']').map(str::to_string))
            .unwrap_or_else(|| panic!("case {case:?}: expected a bracketed value set, got {:?}", reply.message()));
        let mut stated: Vec<&str> = stated_set.split(", ").collect();
        stated.sort_unstable();
        let mut expected: Vec<&str> = declared.to_vec();
        expected.sort_unstable();
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the type's own value set {expected:?}, got {stated:?}"
        );
    }
}
