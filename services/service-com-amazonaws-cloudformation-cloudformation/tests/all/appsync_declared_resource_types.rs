// SPDX-License-Identifier: CC0-1.0

//! The resource types a CloudFormation template may DECLARE: the `AWS::AppSync::*` types that
//! service publishes are accepted, and a type it publishes none for is still refused.
//!
//! The rule under test: **CloudFormation deploys only the resource types it knows — a template
//! declaring a type that is not one Amazon Web Services publishes is refused when the template
//! is submitted, HTTP 400 `ValidationError` with `Template format error: Unrecognized resource
//! types: [<types>]`, and nothing is created — so every type the resource reference DOES publish
//! for a service this emulator mounts has to be accepted instead.** The AppSync types an Event
//! API and a Merged API's link are declared with are the ones this suite pins, and an admitted
//! template really provisions what it declared: the stack reaches `CREATE_COMPLETE` and the
//! Event API is one AWS AppSync holds, under the name the template stated.
//!
//! The rows differ along what the rule generalises over: which AppSync types the template
//! declares (the Event API, its channel namespace, the source-API link), how many of them one
//! template declares at once, and — on the refusing side — a type under a namespace this
//! emulator serves that the reference publishes nothing for, and a misspelling of one it does.
//! What each resource of an admitted template then IS in AppSync is
//! `appsync_event_and_merged_api_resources.rs`, which deploys the whole estate.
//!
//! It lives in this crate rather than in the router's own test target because the harness here
//! mounts AWS AppSync beside CloudFormation on one engine, exactly as the router does, and the
//! router's single target links every service crate and has to stay inside its link budget.

use std::time::Duration;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::appsync_event_and_merged_api_resources::appsync;
use crate::harness::{call, member, router, xml_text};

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

/// What CloudFormation prefixes its refusal of a template declaring a type it does not know
/// with, as recorded.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// How long one `DescribeStacks` poll waits before the next, and how many are made: a stack's
/// status transitions are owed on its clock, so the suite waits for the STATUS rather than for a
/// span, with a deadline generous enough for a loaded host running every suite of the workspace
/// beside this one.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// See [`POLL_INTERVAL`].
const POLLS: usize = 4_800;

/// Every template that declares only types the resource reference publishes is ADMITTED: the
/// stack is created, so nothing about these types is refused at submit time.
#[tokio::test]
async fn a_template_declaring_the_appsync_types_is_admitted() {
    let router = router();
    // (case, stack name, template body).
    let rows: &[(&str, &str, &str)] = &[
        (
            "an Event API alone",
            "appsync-api-admitted",
            concat!(
                r#"{"Resources":{"Events":{"Type":"AWS::AppSync::Api","Properties":{"#,
                r#""Name":"admitted-events","EventConfig":{"#,
                r#""AuthProviders":[{"AuthType":"API_KEY"}],"#,
                r#""ConnectionAuthModes":[{"AuthType":"API_KEY"}],"#,
                r#""DefaultPublishAuthModes":[{"AuthType":"API_KEY"}],"#,
                r#""DefaultSubscribeAuthModes":[{"AuthType":"API_KEY"}]}}}}}"#,
            ),
        ),
        (
            "an Event API and a channel namespace of it",
            "appsync-namespace-admitted",
            concat!(
                r#"{"Resources":{"Events":{"Type":"AWS::AppSync::Api","Properties":{"#,
                r#""Name":"admitted-namespaces","EventConfig":{"#,
                r#""AuthProviders":[{"AuthType":"API_KEY"}],"#,
                r#""ConnectionAuthModes":[{"AuthType":"API_KEY"}],"#,
                r#""DefaultPublishAuthModes":[{"AuthType":"API_KEY"}],"#,
                r#""DefaultSubscribeAuthModes":[{"AuthType":"API_KEY"}]}}},"#,
                r#""Default":{"Type":"AWS::AppSync::ChannelNamespace","Properties":{"#,
                r#""ApiId":{"Fn::GetAtt":["Events","ApiId"]},"Name":"default"}}}}"#,
            ),
        ),
        (
            "a source API linked into a Merged API",
            "appsync-link-admitted",
            concat!(
                r#"{"Resources":{"#,
                r#""Source":{"Type":"AWS::AppSync::GraphQLApi","Properties":{"#,
                r#""Name":"admitted-source","AuthenticationType":"API_KEY"}},"#,
                r#""Merged":{"Type":"AWS::AppSync::GraphQLApi","Properties":{"#,
                r#""Name":"admitted-merged","AuthenticationType":"API_KEY","#,
                r#""ApiType":"MERGED"}},"#,
                r#""Link":{"Type":"AWS::AppSync::SourceApiAssociation","Properties":{"#,
                r#""MergedApiIdentifier":{"Fn::GetAtt":["Merged","ApiId"]},"#,
                r#""SourceApiIdentifier":{"Fn::GetAtt":["Source","ApiId"]}}}}}"#,
            ),
        ),
    ];
    for (case, stack, template) in rows {
        let (status, body) = cloudformation(
            &router,
            "CreateStack",
            &[("StackName", stack), ("TemplateBody", template)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the template to be admitted with HTTP 200, got {status} \
             with body {body}"
        );
        assert!(
            !body.contains(UNRECOGNIZED_PREFIX),
            "case {case:?}: expected no unrecognized-type refusal, got {body}"
        );
        assert!(
            xml_text(&body, "StackId").is_some_and(|id| id.contains(stack)),
            "case {case:?}: expected the created stack's id, got {body}"
        );
    }
}

/// ...and a type the reference publishes none of is still refused, naming it: the catalogue is a
/// list of the types CloudFormation knows, not a shape test over `AWS::<x>::<y>`.
#[tokio::test]
async fn a_template_declaring_an_unpublished_type_is_still_refused() {
    let router = router();
    // (case, stack name, the declared type) — a namespace that publishes no resource type at
    // all, and a misspelling of one of the types above.
    let rows: &[(&str, &str, &str)] = &[
        ("a namespace with no published types", "appsync-swf", "AWS::SWF::Domain"),
        (
            "a misspelled Event API type",
            "appsync-misspelled-api",
            "AWS::AppSync::EventApi",
        ),
        (
            "a misspelled channel namespace type",
            "appsync-misspelled-namespace",
            "AWS::AppSync::ChannelNameSpace",
        ),
    ];
    for (case, stack, resource_type) in rows {
        let template =
            format!(r#"{{"Resources":{{"R":{{"Type":"{resource_type}","Properties":{{}}}}}}}}"#);
        let (status, body) = cloudformation(
            &router,
            "CreateStack",
            &[("StackName", stack), ("TemplateBody", &template)],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            xml_text(&body, "Code").as_deref(),
            Some("ValidationError"),
            "case {case:?}: expected the ValidationError code, got {body}"
        );
        let message = xml_text(&body, "Message").unwrap_or_default();
        assert_eq!(
            message,
            format!("{UNRECOGNIZED_PREFIX}{resource_type}]"),
            "case {case:?}: expected the refusal to name the type it does not know, got {body}"
        );
    }
}

/// ...and an admitted template really PROVISIONS what it declared: the stack reaches
/// `CREATE_COMPLETE` and the Event API it declared is one AWS AppSync holds, under the name the
/// template stated.
#[tokio::test]
async fn an_admitted_event_api_template_creates_the_api_in_appsync() {
    let router = router();
    let case = "an Event API a stack declared";
    let stack = "appsync-api-provisioned";
    let name = "provisioned-events";
    let template = concat!(
        r#"{"Resources":{"Events":{"Type":"AWS::AppSync::Api","Properties":{"#,
        r#""Name":"provisioned-events","EventConfig":{"#,
        r#""AuthProviders":[{"AuthType":"API_KEY"}],"#,
        r#""ConnectionAuthModes":[{"AuthType":"API_KEY"}],"#,
        r#""DefaultPublishAuthModes":[{"AuthType":"API_KEY"}],"#,
        r#""DefaultSubscribeAuthModes":[{"AuthType":"API_KEY"}]}}}}}"#,
    );
    let (status, body) = cloudformation(
        &router,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
    );

    let mut described = String::new();
    let mut reported = String::new();
    for _ in 0..POLLS {
        let (status, body) =
            cloudformation(&router, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with body {body}"
        );
        reported = xml_text(&body, "StackStatus").unwrap_or_default();
        described = body;
        if reported == "CREATE_COMPLETE" {
            break;
        }
        assert!(
            !reported.ends_with("_FAILED") && !reported.starts_with("ROLLBACK"),
            "case {case:?}: expected the stack to be created, got {reported:?} with answer \
             {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    assert_eq!(
        reported, "CREATE_COMPLETE",
        "case {case:?}: expected the stack to be created, got {described}"
    );

    // The API the stack declared is one AppSync holds, read over that service's own wire.
    let (status, listed) = appsync(&router, "/v2/apis").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListApis, got {status} with body {listed}"
    );
    let holds = listed
        .get("apis")
        .and_then(Value::as_array)
        .is_some_and(|apis| {
            apis.iter()
                .any(|api| api.get("name").and_then(Value::as_str) == Some(name))
        });
    assert!(
        holds,
        "case {case:?}: expected AppSync to hold the API the stack declared ({name:?}), got \
         {listed}"
    );
}
