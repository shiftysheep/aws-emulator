// SPDX-License-Identifier: CC0-1.0

//! What a stack does with an `AWS::AppSync::Resolver` declared on a FIELD, against the schema
//! the same estate installs — end to end over the awsQuery and `restJson1` wires.
//!
//! RULE: a resolver is attached to one field of one type of the schema the API SERVES, so a
//! declaration naming a field the active schema does not declare is one the owning service
//! refuses — the resource fails with that service's own refusal, the stack rolls back, and
//! nothing of the resolver lands — while a deployment that installs the schema declaring that
//! field and the resolver on it in the SAME operation completes, because the resolver's
//! declaration depends on the schema and is created against the one the deployment installed.
//!
//! The two tests differ along what the rule generalises over: whether the field the resolver
//! names is one the schema in force declares, and whether the deployment that adds the resolver
//! also widens the schema. Every expected value is what the template declares or what AWS
//! AppSync itself reports for the resource, never read out of the answer being checked.
//!
//! It lives in this crate rather than in the router's own test target because the harness here
//! mounts AWS AppSync beside CloudFormation on one engine, exactly as the router does, and the
//! router's single target links every service crate and has to stay inside its link budget.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::appsync_event_and_merged_api_resources::appsync;
use crate::harness::{call, member, router, xml_blocks, xml_text, xml_texts};

/// How long one `DescribeStacks` poll waits before the next, and how many are made.
///
/// A stack's own transitions and the schema creation AppSync carries out asynchronously are
/// owed on their clocks, so the suite waits for the STATUS rather than for a span, with a
/// deadline generous enough for a loaded host.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// See [`POLL_INTERVAL`].
const POLLS: usize = 600;

/// The stack each case deploys under.
const STACK: &str = "appsync-resolver-field";

/// The type the resolvers of this suite are attached to.
const TYPE_NAME: &str = "Query";

/// The one field the first generation's schema declares, and the field the updates add a
/// resolver for: one the schema never declares, and one a wider schema does.
const DECLARED_FIELD: &str = "echo";
const ABSENT_FIELD: &str = "ghost";

/// The schema the stack installs, and the one that declares [`ABSENT_FIELD`] as well.
fn schema(fields: &[&str]) -> String {
    format!(
        "type Echo {{ msg: String }} type {TYPE_NAME} {{ {} }} schema {{ query: {TYPE_NAME} }}",
        fields
            .iter()
            .map(|field| format!("{field}(msg: String): Echo"))
            .collect::<Vec<String>>()
            .join(" ")
    )
}

/// The APPSYNC_JS definition every resolver of this suite carries.
const RESOLVER_CODE: &str =
    "export function request(ctx) { return {payload: {msg: ctx.args.msg}}; } \
     export function response(ctx) { return ctx.result; }";

/// Call one CloudFormation operation over its awsQuery wire, as the pairs a case states them.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let members: Vec<(String, String)> = members
        .iter()
        .map(|(key, value)| member(key, value))
        .collect();
    call(router, action, &members).await
}

/// The template one generation of the estate declares: the API, its schema, a local data
/// source, a resolver on `DECLARED_FIELD` and — where `extra_field` names one — a second
/// resolver on that field, each declared `DependsOn` the schema.
fn template(fields: &[&str], extra_field: Option<&str>) -> String {
    let definition = schema(fields).replace('"', "\\\"");
    let code = RESOLVER_CODE.replace('"', "\\\"");
    let resolver = |logical: &str, field: &str| {
        format!(
            concat!(
                r#""{logical}":{{"Type":"AWS::AppSync::Resolver","#,
                r#""DependsOn":["Schema","Source"],"Properties":{{"#,
                r#""ApiId":{{"Fn::GetAtt":["Api","ApiId"]}},"#,
                r#""TypeName":"{type_name}","FieldName":"{field}","Kind":"UNIT","#,
                r#""DataSourceName":{{"Fn::GetAtt":["Source","Name"]}},"Code":"{code}","#,
                r#""Runtime":{{"Name":"APPSYNC_JS","RuntimeVersion":"1.0.0"}}}}}},"#,
            ),
            logical = logical,
            type_name = TYPE_NAME,
            field = field,
            code = code,
        )
    };
    let mut resources = String::new();
    resources.push_str(
        r#""Api":{"Type":"AWS::AppSync::GraphQLApi","Properties":{"Name":"resolver-field-api","AuthenticationType":"API_KEY"}},"#,
    );
    resources.push_str(&format!(
        r#""Schema":{{"Type":"AWS::AppSync::GraphQLSchema","Properties":{{"ApiId":{{"Fn::GetAtt":["Api","ApiId"]}},"Definition":"{definition}"}}}},"#
    ));
    resources.push_str(
        r#""Source":{"Type":"AWS::AppSync::DataSource","Properties":{"ApiId":{"Fn::GetAtt":["Api","ApiId"]},"Name":"LocalSource","Type":"NONE"}},"#,
    );
    resources.push_str(&resolver("Echoes", DECLARED_FIELD));
    if let Some(field) = extra_field {
        resources.push_str(&resolver("Extra", field));
    }
    resources.push_str(
        r#""Key":{"Type":"AWS::AppSync::ApiKey","Properties":{"ApiId":{"Fn::GetAtt":["Api","ApiId"]}}}"#,
    );
    format!(
        r#"{{"Resources":{{{resources}}},"Outputs":{{"ApiIdOut":{{"Value":{{"Fn::GetAtt":["Api","ApiId"]}}}}}}}}"#
    )
}

/// Wait for the stack to report one of `terminal`, looking again until it does or the deadline
/// passes, and answer the status it reached with the answer that reported it.
async fn wait_for_terminal_status(
    router: &MultiServiceRouter,
    case: &str,
    terminal: &[&str],
) -> (String, String) {
    let mut body = String::new();
    for _ in 0..POLLS {
        let (status, reported) =
            cloudformation(router, "DescribeStacks", &[("StackName", STACK)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStacks expected HTTP 200, got {status} with {reported}"
        );
        body = reported;
        let reached = xml_text(&body, "StackStatus").unwrap_or_default();
        if terminal.contains(&reached.as_str()) {
            return (reached, body);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: the stack never reached one of {terminal:?}; last answer was {body}");
}

/// The logical ids of the resources the stack's own events report as FAILED, and the reasons it
/// reported for them.
async fn failed_resources(router: &MultiServiceRouter, case: &str) -> (Vec<String>, Vec<String>) {
    let (status, body) =
        cloudformation(router, "DescribeStackEvents", &[("StackName", STACK)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeStackEvents expected HTTP 200, got {status} with {body}"
    );
    let mut failed: Vec<String> = Vec::new();
    for event in xml_blocks(&body, "member") {
        let reported = xml_text(&event, "ResourceStatus").unwrap_or_default();
        if !reported.ends_with("_FAILED") {
            continue;
        }
        let logical = xml_text(&event, "LogicalResourceId").unwrap_or_default();
        if !logical.is_empty() && !failed.contains(&logical) {
            failed.push(logical);
        }
    }
    (failed, xml_texts(&body, "ResourceStatusReason"))
}

/// The stack's outputs keyed by `OutputKey`: the answer carries one `OutputValue` per key, so
/// the two parallel lists zip.
fn outputs_of(described: &str) -> BTreeMap<String, String> {
    xml_texts(described, "OutputKey")
        .into_iter()
        .zip(xml_texts(described, "OutputValue"))
        .collect()
}

/// Deploy the first generation: the schema declaring one field and a resolver on it.
async fn created_api(router: &MultiServiceRouter, case: &str) -> String {
    let (status, created) = cloudformation(
        router,
        "CreateStack",
        &[
            ("StackName", STACK),
            ("TemplateBody", &template(&[DECLARED_FIELD], None)),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack expected HTTP 200, got {status} with {created}"
    );
    let (reached, body) = wait_for_terminal_status(
        router,
        case,
        &["CREATE_COMPLETE", "CREATE_FAILED", "ROLLBACK_COMPLETE"],
    )
    .await;
    assert_eq!(
        reached, "CREATE_COMPLETE",
        "case {case:?}: expected the estate to be created, got {reached:?} with {body}"
    );
    let outputs = outputs_of(&body);
    outputs
        .get("ApiIdOut")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected the API id as an output, got {outputs:?}"))
}

/// Send one `UpdateStack` for `fields`/`extra_field` and answer the terminal status it reached.
async fn updated(
    router: &MultiServiceRouter,
    case: &str,
    fields: &[&str],
    extra_field: Option<&str>,
) -> String {
    let (status, accepted) = cloudformation(
        router,
        "UpdateStack",
        &[
            ("StackName", STACK),
            ("TemplateBody", &template(fields, extra_field)),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateStack expected HTTP 200, got {status} with {accepted}"
    );
    let (reached, _) = wait_for_terminal_status(
        router,
        case,
        &[
            "UPDATE_COMPLETE",
            "UPDATE_ROLLBACK_COMPLETE",
            "UPDATE_ROLLBACK_FAILED",
            "UPDATE_FAILED",
        ],
    )
    .await;
    reached
}

/// Read the resolver on `field` back through `GetResolver`.
async fn get_resolver(router: &MultiServiceRouter, api_id: &str, field: &str) -> (u16, Value) {
    appsync(
        router,
        &format!("/v1/apis/{api_id}/types/{TYPE_NAME}/resolvers/{field}"),
    )
    .await
}

/// Rule 1: a declared resolver on a field the active schema does not declare fails its own
/// resource and rolls the stack back, and the resolver never lands.
#[tokio::test]
async fn a_resolver_on_a_field_the_schema_does_not_declare_rolls_the_stack_back() {
    let case = "a resolver added on a field the schema never declares";
    let router = router();
    let api_id = created_api(&router, case).await;

    let reached = updated(&router, case, &[DECLARED_FIELD], Some(ABSENT_FIELD)).await;
    assert_eq!(
        reached, "UPDATE_ROLLBACK_COMPLETE",
        "case {case:?}: expected the update to roll back, got {reached:?}"
    );
    let (failed, reasons) = failed_resources(&router, case).await;
    assert_eq!(
        failed,
        vec!["Extra".to_string()],
        "case {case:?}: expected exactly the declared resolver to fail, got {failed:?}"
    );
    // The reason the stack reports is AppSync's own refusal of that create, which names the
    // field and the type the declaration asked for.
    let refused = format!("No field named {ABSENT_FIELD} found on type {TYPE_NAME}");
    assert!(
        reasons.iter().any(|reason| reason.contains(&refused)),
        "case {case:?}: expected a reason stating {refused:?}, got {reasons:?}"
    );
    // Nothing of the refused resolver landed…
    let (status, read) = get_resolver(&router, &api_id, ABSENT_FIELD).await;
    assert_eq!(
        (status, read["__type"].as_str()),
        (404, Some("NotFoundException")),
        "case {case:?}: expected no resolver on {ABSENT_FIELD:?}, got {status} with {read}"
    );
    // … and the generation the stack served before the update still serves.
    let (status, read) = get_resolver(&router, &api_id, DECLARED_FIELD).await;
    assert_eq!(
        (status, read["resolver"]["fieldName"].as_str()),
        (200, Some(DECLARED_FIELD)),
        "case {case:?}: expected the declared field to keep its resolver, got {status} with \
         {read}"
    );
}

/// Rule 2: an update that widens the schema AND adds a resolver on the field that widening
/// declares completes — the dependent resolver is created against the installed schema.
#[tokio::test]
async fn a_resolver_declared_on_a_field_the_same_update_adds_is_created() {
    let case = "a resolver added together with the schema that declares its field";
    let router = router();
    let api_id = created_api(&router, case).await;

    let reached = updated(
        &router,
        case,
        &[DECLARED_FIELD, ABSENT_FIELD],
        Some(ABSENT_FIELD),
    )
    .await;
    assert_eq!(
        reached, "UPDATE_COMPLETE",
        "case {case:?}: expected the update to complete, got {reached:?} with the events {:?}",
        failed_resources(&router, case).await
    );
    // Both fields carry the resolver the template declares for them, which is AppSync's own
    // report rather than anything the stack says about itself.
    for field in [DECLARED_FIELD, ABSENT_FIELD] {
        let (status, read) = get_resolver(&router, &api_id, field).await;
        assert_eq!(
            (status, read["resolver"]["fieldName"].as_str()),
            (200, Some(field)),
            "case {case:?}: expected a resolver on {field:?}, got {status} with {read}"
        );
    }
    // And the API's own schema declares both, so neither resolver is bound to a field no query
    // can select.
    let (status, listed) = appsync(&router, &format!("/v1/apis/{api_id}/types?format=SDL")).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListTypes expected HTTP 200, got {status} with {listed}"
    );
    let declared = listed["types"]
        .as_array()
        .map(|types| {
            types
                .iter()
                .filter_map(|declared| declared["definition"].as_str())
                .collect::<Vec<&str>>()
                .join("\n")
        })
        .unwrap_or_default();
    for field in [DECLARED_FIELD, ABSENT_FIELD] {
        assert!(
            declared.contains(field),
            "case {case:?}: expected the installed schema to declare {field:?}, got {declared:?}"
        );
    }
    // The stack's own record of the estate names no failed resource at all.
    let (failed, _) = failed_resources(&router, case).await;
    assert!(
        failed.is_empty(),
        "case {case:?}: expected no failed resource, got {failed:?}"
    );
    // The stack still publishes the API it created, which is what every read above addressed.
    let (status, described) =
        cloudformation(&router, "DescribeStacks", &[("StackName", STACK)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeStacks expected HTTP 200, got {status} with {described}"
    );
    assert_eq!(
        xml_text(&described, "StackName").unwrap_or_default(),
        STACK,
        "case {case:?}: expected the stack to still be reported, got {described}"
    );
}
