// SPDX-License-Identifier: CC0-1.0

//! WHERE the Amazon S3 object an `AWS::AppSync::*` declaration references is read from, end to
//! end over the awsQuery wire.
//!
//! RULE under test: **the read a resource provider makes of a declared `…S3Location` is
//! addressed at, and signed for, the endpoint of the REGION the stack operation is running in,
//! so the bucket a client created in that Region serves it and the resource is created from the
//! bytes that object holds — in every Region, not only the one an unspecified location
//! constraint stands for. What fails such a read is the OBJECT: a key the bucket holds nothing
//! under is answered by the object store's own absence (HTTP 404 `NoSuchKey`, "The specified key
//! does not exist."), which the provider reports as its nested diagnosis of the document it was
//! materialising, never a statement about the call's authorization header.**
//!
//! Why it matters: a reference is how real templates ship resolver, function and handler code
//! (`aws cloudformation package` and the CDK emit it, never the inline text). A provider whose
//! read is addressed at one fixed Region's endpoint while signing for the stack's is refused for
//! its authorization header rather than served — Amazon S3 holds the Region a credential scope
//! names against the endpoint the request reached and against the Region the addressed bucket
//! was created in — so no AppSync function, resolver or channel namespace could take its code
//! from Amazon S3 outside that one Region, and a client could not tell a missing object from a
//! mis-signed call, because both would answer the same reason.
//!
//! The rows differ along what the rule generalises over: the REGION the stack is deployed in and
//! the bucket created in — the Region these suites deploy in, where a bucket carries no
//! `CreateBucketConfiguration$LocationConstraint` at all ("buckets in Region us-east-1 have a
//! LocationConstraint of null"), and two Regions where that constraint is stated, one of them the
//! one a client reaches from another continent — and, across the two tests, along WHICH type
//! states the reference and which property's text the object holds (`AWS::AppSync::
//! FunctionConfiguration`'s `CodeS3Location` beside its `Code`, and an
//! `AWS::AppSync::ChannelNamespace`'s beside its `CodeHandlers`).
//!
//! Every expected value is either the text this suite staged in Amazon S3, a value the
//! declaration states, or the wording Amazon S3 publishes — never read back out of the answer
//! being checked. The AppSync half of each assertion is read from AWS AppSync itself, over that
//! service's own `restJson1` wire, in the Region the stack deployed in.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call_in, failed_resource_reason, member, quoted_and_class, reported_failures, router,
    settled_stack, settled_stack_status, AMBIENT_ACCESS_KEY_ID, REGION,
};
use crate::stack_lifecycle::output_value;
use crate::stack_resource_provisioning::{created_in, s3_in};

/// The statuses a deployment settles in, and the one a resource its provider could not create
/// records.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";
const CREATE_FAILED: &str = "CREATE_FAILED";

/// The Regions the rows deploy in: the one every other suite of this target works in, where a
/// created bucket states no location constraint, and two that state their own.
const REGIONS: [&str; 3] = [REGION, "us-west-2", "ap-southeast-2"];

/// The `HandlerErrorCode` class a provider reports a failure of its OWN read under — a value of
/// the CloudFormation model's own `HandlerErrorCode` enum: the plugin has no mapping for the
/// exception the read raised, so the class is the one for a service that failed rather than for
/// a refused request.
const GENERAL_SERVICE_EXCEPTION: &str = "GeneralServiceException";

/// The SDK's own name for Amazon S3, as the exception an S3 client raises states it.
const S3_SERVICE: &str = "S3";

/// What Amazon S3 publishes for a key a bucket holds nothing under, spelled out here rather than
/// taken from the emulator's own constants so the suite pins the wording and not the
/// implementation. Source: Amazon S3's "Error responses" list — `NoSuchKey`, "The specified key
/// does not exist.", HTTP 404.
const NO_SUCH_KEY_SENTENCE: &str = "The specified key does not exist.";
const ABSENT_STATUS: u16 = 404;

/// The sentence Amazon S3 answers a request whose credential scope names another Region than the
/// endpoint it reached — the refusal this rule is about NOT earning. Only its fixed opening is
/// named, because the two Regions in it are values of the call.
/// Source: Amazon S3's `AuthorizationHeaderMalformed`.
const MALFORMED_HEADER_OPENING: &str = "The authorization header is malformed";

/// The APPSYNC_JS runtime a function defined by `code` names. Source: `AppSyncRuntime`'s own
/// members (`smithy_query(query="shape",shape="AppSyncRuntime")`).
const APPSYNC_JS: (&str, &str) = ("APPSYNC_JS", "1.0.0");

/// The documents this suite stages in Amazon S3, each the text of the property whose reference
/// addresses it.
const FUNCTION_CODE: &str = "export function request(ctx) { return {}; }\n\
                             export function response(ctx) { return 'from-the-object'; }\n";
const EVENT_HANDLERS: &str = "export function onPublish(ctx) { return ctx.events; }\n\
                              export function onSubscribe(ctx) {}\n";

/// The keys those documents are staged under, and the key no row ever stages.
const FUNCTION_CODE_KEY: &str = "appsync/function.js";
const EVENT_HANDLERS_KEY: &str = "appsync/handlers.js";
const UNSTAGED_KEY: &str = "appsync/never-staged.js";

/// The schema the GraphQL API carries, stated INLINE so what a row varies is where the CODE comes
/// from.
const SCHEMA_DOCUMENT: &str = "type Query { s3CodeTest: String }\nschema { query: Query }\n";

/// The logical ids the templates declare, and the namespace name.
const FUNCTION_RESOURCE: &str = "Func";
const NAMESPACE: &str = "default";

/// One AWS AppSync READ over the `restJson1` wire its model declares, on the URI that operation's
/// own `@http` binding names, addressed at and signed for `region` — the Region the resources
/// under test were deployed in.
///
/// The target's other AppSync caller ([`crate::appsync_event_and_merged_api_resources::appsync`])
/// reads in the one Region its suites deploy in; this suite is about the Region a call is
/// addressed in, so its reader takes one.
async fn appsync_in(router: &MultiServiceRouter, region: &str, uri: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://appsync.{region}.amazonaws.com{uri}"))
        .header("host", format!("appsync.{region}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={AMBIENT_ACCESS_KEY_ID}/20260101/{region}/appsync/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed AWS AppSync request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = match raw.is_empty() {
        true => Value::Null,
        false => serde_json::from_slice(&raw).unwrap_or(Value::Null),
    };
    (status, parsed)
}

/// Create `bucket` in `region` and stage every `(key, document)` in it, as a client stages the
/// code its template references before it submits the stack: at THAT Region's endpoint, since
/// Amazon S3 serves a bucket only where it was created.
async fn stage(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    bucket: &str,
    objects: &[(&str, &str)],
) {
    let created = s3_in(
        router,
        region,
        AMBIENT_ACCESS_KEY_ID,
        "PUT",
        &format!("/{bucket}"),
        created_in(region).as_bytes(),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected Amazon S3 to create {bucket:?} in {region}, got HTTP {} with {}",
        created.status, created.body
    );
    for (key, document) in objects {
        let staged = s3_in(
            router,
            region,
            AMBIENT_ACCESS_KEY_ID,
            "PUT",
            &format!("/{bucket}/{key}"),
            document.as_bytes(),
        )
        .await;
        assert_eq!(
            staged.status, 200,
            "case {case:?}: expected Amazon S3 to hold {key:?} in {bucket:?}, got HTTP {} with {}",
            staged.status, staged.body
        );
    }
}

/// The deployment every positive row submits: a GraphQL API whose pipeline FUNCTION takes its
/// code from a staged object, and an Event API whose CHANNEL NAMESPACE takes its handlers from
/// another — so one stack covers both types that publish a `CodeS3Location`, each paired with
/// the property whose text the object holds.
fn served_template(stack: &str, bucket: &str) -> String {
    json!({
        "Resources": {
            "Api": {
                "Type": "AWS::AppSync::GraphQLApi",
                "Properties": { "Name": format!("{stack}-api"), "AuthenticationType": "API_KEY" },
            },
            "Schema": {
                "Type": "AWS::AppSync::GraphQLSchema",
                "Properties": {
                    "ApiId": { "Fn::GetAtt": ["Api", "ApiId"] },
                    "Definition": SCHEMA_DOCUMENT,
                },
            },
            "NoneDataSource": {
                "Type": "AWS::AppSync::DataSource",
                "Properties": {
                    "ApiId": { "Fn::GetAtt": ["Api", "ApiId"] },
                    "Name": "NoneDS",
                    "Type": "NONE",
                },
            },
            "Func": {
                "Type": "AWS::AppSync::FunctionConfiguration",
                "DependsOn": ["Schema", "NoneDataSource"],
                "Properties": {
                    "ApiId": { "Fn::GetAtt": ["Api", "ApiId"] },
                    "Name": "S3Function",
                    "DataSourceName": { "Fn::GetAtt": ["NoneDataSource", "Name"] },
                    "Runtime": { "Name": APPSYNC_JS.0, "RuntimeVersion": APPSYNC_JS.1 },
                    "CodeS3Location": format!("s3://{bucket}/{FUNCTION_CODE_KEY}"),
                },
            },
            "EvtApi": {
                "Type": "AWS::AppSync::Api",
                "Properties": {
                    "Name": format!("{stack}-events"),
                    "EventConfig": {
                        "AuthProviders": [{ "AuthType": "API_KEY" }],
                        "ConnectionAuthModes": [{ "AuthType": "API_KEY" }],
                        "DefaultPublishAuthModes": [{ "AuthType": "API_KEY" }],
                        "DefaultSubscribeAuthModes": [{ "AuthType": "API_KEY" }],
                    },
                },
            },
            "Namespace": {
                "Type": "AWS::AppSync::ChannelNamespace",
                "Properties": {
                    "ApiId": { "Fn::GetAtt": ["EvtApi", "ApiId"] },
                    "Name": NAMESPACE,
                    "CodeS3Location": format!("s3://{bucket}/{EVENT_HANDLERS_KEY}"),
                },
            },
        },
        "Outputs": {
            "ApiId": { "Value": { "Fn::GetAtt": ["Api", "ApiId"] } },
            "FunctionId": { "Value": { "Fn::GetAtt": [FUNCTION_RESOURCE, "FunctionId"] } },

            "EventApiId": { "Value": { "Fn::GetAtt": ["EvtApi", "ApiId"] } },
        },
    })
    .to_string()
}

/// The deployment every negative row submits: the same GraphQL API and function, whose
/// `CodeS3Location` names a key the bucket holds nothing under.
fn unstaged_template(stack: &str, bucket: &str) -> String {
    json!({
        "Resources": {
            "Api": {
                "Type": "AWS::AppSync::GraphQLApi",
                "Properties": { "Name": format!("{stack}-api"), "AuthenticationType": "API_KEY" },
            },
            "Schema": {
                "Type": "AWS::AppSync::GraphQLSchema",
                "Properties": {
                    "ApiId": { "Fn::GetAtt": ["Api", "ApiId"] },
                    "Definition": SCHEMA_DOCUMENT,
                },
            },
            "NoneDataSource": {
                "Type": "AWS::AppSync::DataSource",
                "Properties": {
                    "ApiId": { "Fn::GetAtt": ["Api", "ApiId"] },
                    "Name": "NoneDS",
                    "Type": "NONE",
                },
            },
            "Func": {
                "Type": "AWS::AppSync::FunctionConfiguration",
                "DependsOn": ["Schema", "NoneDataSource"],
                "Properties": {
                    "ApiId": { "Fn::GetAtt": ["Api", "ApiId"] },
                    "Name": "S3Function",
                    "DataSourceName": { "Fn::GetAtt": ["NoneDataSource", "Name"] },
                    "Runtime": { "Name": APPSYNC_JS.0, "RuntimeVersion": APPSYNC_JS.1 },
                    "CodeS3Location": format!("s3://{bucket}/{UNSTAGED_KEY}"),
                },
            },
        },
        "Outputs": {
            "ApiId": { "Value": { "Fn::GetAtt": ["Api", "ApiId"] } },
        },
    })
    .to_string()
}

/// Submit one stack in `region` and assert the service took it.
async fn deploy(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    stack: &str,
    template: &str,
) {
    let (code, created) = call_in(
        router,
        region,
        "CreateStack",
        &[
            member("StackName", stack),
            member("TemplateBody", template),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {created}"
    );
}

/// One output of a settled stack, or a panic naming the case.
fn output(case: &str, described: &str, key: &str) -> String {
    output_value(described, key)
        .unwrap_or_else(|| panic!("case {case:?}: expected the output {key:?}, got {described}"))
}

/// Every Region's deployment reads its code out of the bucket in THAT Region and creates the
/// resource from it: the function AppSync holds carries the staged module byte for byte, and so
/// does the channel namespace whose handlers were staged beside it.
#[tokio::test]
async fn a_code_location_is_read_in_the_region_the_stack_deploys_in() {
    for region in REGIONS {
        let case = region;
        let router = router();
        let stack = format!("appsync-code-s3-{region}");
        let bucket = format!("appsync-code-s3-{region}");

        stage(
            &router,
            case,
            region,
            &bucket,
            &[
                (FUNCTION_CODE_KEY, FUNCTION_CODE),
                (EVENT_HANDLERS_KEY, EVENT_HANDLERS),
            ],
        )
        .await;
        deploy(
            &router,
            case,
            region,
            &stack,
            &served_template(&stack, &bucket),
        )
        .await;

        let settled = settled_stack_status(case, &router, region, &stack).await;
        assert_eq!(
            settled,
            CREATE_COMPLETE,
            "case {case:?}: expected the stack to deploy from the objects Amazon S3 serves in \
             {region}, got {settled:?}; the failures it reported: {:?}",
            reported_failures(&router, region, &stack).await
        );
        let described = settled_stack(case, &router, region, &stack).await;
        let api_id = output(case, &described, "ApiId");
        let function_id = output(case, &described, "FunctionId");
        let event_api_id = output(case, &described, "EventApiId");

        // The FUNCTION carries the code the object in that Region's bucket held.
        let (status, read) = appsync_in(
            &router,
            region,
            &format!("/v1/apis/{api_id}/functions/{function_id}"),
        )
        .await;
        assert_eq!(
            (status, read["functionConfiguration"]["code"].as_str()),
            (200, Some(FUNCTION_CODE)),
            "case {case:?}: expected the function's code to be the staged object, got {status} \
             {read}"
        );

        // ...and so does the channel NAMESPACE, whose reference holds the text of another
        // property entirely.
        let (status, read) = appsync_in(
            &router,
            region,
            &format!("/v2/apis/{event_api_id}/channelNamespaces/{NAMESPACE}"),
        )
        .await;
        assert_eq!(
            (status, read["channelNamespace"]["codeHandlers"].as_str()),
            (200, Some(EVENT_HANDLERS)),
            "case {case:?}: expected the namespace's handlers to be the staged object, got \
             {status} {read}"
        );
    }
}

/// And in every Region, a reference to a key the bucket holds nothing under fails that resource
/// with the object store's own absence — not with anything about the call's authorization header
/// — and rolls the stack back.
#[tokio::test]
async fn an_unstaged_code_location_fails_with_the_objects_own_absence() {
    for region in REGIONS {
        let case = region;
        let router = router();
        let stack = format!("appsync-code-s3-absent-{region}");
        let bucket = format!("appsync-code-s3-absent-{region}");

        // The bucket is there, in the Region the stack deploys in; the key is not.
        stage(&router, case, region, &bucket, &[]).await;
        deploy(
            &router,
            case,
            region,
            &stack,
            &unstaged_template(&stack, &bucket),
        )
        .await;

        let reason = failed_resource_reason(
            case,
            &router,
            region,
            &stack,
            FUNCTION_RESOURCE,
            CREATE_FAILED,
        )
        .await;
        let (quoted, class) = quoted_and_class(case, &reason);
        assert_eq!(
            class, GENERAL_SERVICE_EXCEPTION,
            "case {case:?}: expected the class a provider reports its own failed read under, got \
             {class:?} in {reason:?}"
        );
        assert!(
            !quoted.contains(MALFORMED_HEADER_OPENING),
            "case {case:?}: expected the read of an absent key to be answered about the OBJECT, \
             got {quoted:?}"
        );
        let reported = nested_read_failure(case, &quoted, "Code", "CodeS3Location");
        let sentence = s3_exception_sentence(case, &reported, ABSENT_STATUS);
        assert_eq!(
            sentence, NO_SUCH_KEY_SENTENCE,
            "case {case:?}: expected Amazon S3's own sentence for an absent key, got {reported:?}"
        );

        let settled = settled_stack_status(case, &router, region, &stack).await;
        assert_eq!(
            settled, ROLLBACK_COMPLETE,
            "case {case:?}: expected the failed read to roll the stack back, got {settled:?}"
        );
    }
}

/// What the read reported, taken out of the provider's NESTED diagnosis: the document it was
/// materialising, and inside it the reference it was reading.
fn nested_read_failure(case: &str, quoted: &str, document: &str, reference: &str) -> String {
    let opens = format!(
        "Error occurred during operation 'Error reading {document} from S3.Error occurred during \
         operation 'Error reading {reference} from S3. Error message: "
    );
    quoted
        .strip_prefix(&opens)
        .and_then(|rest| rest.strip_suffix("'.'."))
        .map(str::to_string)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the read of {reference:?} nested in the materialising of \
                 {document:?}, got {quoted:?}"
            )
        })
}

/// The SENTENCE an Amazon S3 client's exception carries, holding what follows it to the
/// diagnostic that SDK words for the refused call: the name it gives the service and the status
/// the service answered.
fn s3_exception_sentence(case: &str, reported: &str, status: u16) -> String {
    const DIAGNOSTIC: &str = " (Service: ";
    let (sentence, diagnostic) = reported.rsplit_once(DIAGNOSTIC).unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected the SDK's diagnostic after Amazon S3's own sentence, got \
             {reported:?}"
        )
    });
    let opens = format!("{S3_SERVICE}, Status Code: {status}, ");
    assert!(
        diagnostic.starts_with(&opens),
        "case {case:?}: expected the diagnostic to open with {opens:?}, got {diagnostic:?}"
    );
    sentence.to_string()
}
