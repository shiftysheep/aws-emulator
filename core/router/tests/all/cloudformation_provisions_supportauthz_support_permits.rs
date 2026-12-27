// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares an `AWS::SupportAuthZ::SupportPermit` deploys: the
//! permit is recorded in AWS Support Authorization's own control plane, the stack publishes the
//! ARN that service stores it under, and deleting the stack revokes the permit there rather than
//! leaving the support operator authorized.
//!
//! The rule under test: **a resource type AWS publishes is one a template may declare, and a
//! declaration of it is deployed by calling the service that OWNS the type — so what the stack
//! publishes is what that service answered, and what a stack delete takes away is the resource
//! that service holds, never a `Template format error: Unrecognized resource types` refusal of
//! the submission.** Two crates have to agree for that to hold (CloudFormation submits the
//! template and makes the call, AWS Support Authorization serves it), so the suite lives here: a
//! crate-local test can only ever see one side of it.
//!
//! The rows differ along what the rule generalises over: which ACTIONS the permit authorizes
//! (every action, a named set), which RESOURCES it authorizes them over (every resource in the
//! Region, a named set), whether it carries a time WINDOW and which bound that window states,
//! which optional members the declaration states (a description, the support case it was raised
//! for, the type's own `Tags`), which published return value each output reads (`Ref`,
//! `Fn::GetAtt Arn`, `PermitId`, `Status`, `CreatedAt`), the template spelling (JSON with
//! long-form intrinsics, YAML with the short-form tags) and how many permits one stack declares.
//!
//! Nothing here waits out a span: every wait is a look at the CONDITION, repeated until it holds
//! or a generous deadline passes.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{form_encode, opt_element, outputs_of};

/// The region every request here is signed for, and so the Region the stacks belong to.
const REGION: &str = "us-east-1";

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// How long a wait for a condition may run before the suite calls it a failure. What is waited
/// for is the CONDITION — the stack out of its `_IN_PROGRESS` statuses, the permits gone from
/// the owning service — and the deadline is only a safety net so a wait that will never be
/// satisfied still ends. It is far above every clock-owed span involved, so a loaded host cannot
/// decide the outcome, and nothing here is asserted about elapsed time.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);

/// How long to wait between two looks at a condition that is not satisfied yet.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The type every template below declares.
const SUPPORT_PERMIT: &str = "AWS::SupportAuthZ::SupportPermit";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for a type AWS publishes — so no row here
/// may ever see it.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The terminal stack status every row expects, and the status a permit is in force in
/// (`SupportPermitStatus`: `ACTIVE | INACTIVE | DELETING`).
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const PERMIT_ACTIVE: &str = "ACTIVE";

/// The error code AWS Support Authorization answers for a permit it does not hold, and the HTTP
/// status its model's `@httpError` gives that error.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The KMS key the permits below are signed under, in the form `SigningKeyInfo`'s own `kmsKey`
/// member publishes (`^[a-zA-Z0-9/:_-]{1,512}$`).
fn signing_key() -> String {
    format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/11111111-2222-3333-4444-555555555555")
}

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_supportauthz_supportauthz::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation action over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// `GET` one path of AWS Support Authorization's own restJson1 wire.
async fn supportauthz_get(router: &MultiServiceRouter, uri: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method("GET")
        .uri(uri)
        .header("host", format!("supportauthz.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("supportauthz"))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// `GetSupportPermit` for one identifier, which that operation takes as "its ARN or name". The
/// identifier is ONE `@httpLabel` segment, so every byte outside RFC 3986's unreserved set — an
/// ARN's own `:` and `/` among them — is escaped ([`form_encode`]), which is what addresses one
/// permit rather than a deeper path.
async fn get_support_permit(router: &MultiServiceRouter, identifier: &str) -> (u16, Value) {
    supportauthz_get(
        router,
        &format!("/support-permits/{}", form_encode(identifier)),
    )
    .await
}

/// `ListSupportPermits`: every permit the account holds, as that operation reports them.
async fn list_support_permits(router: &MultiServiceRouter) -> Vec<Value> {
    let (_, answered) = supportauthz_get(router, "/support-permits").await;
    answered
        .get("supportPermits")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// `ListTagsForResource` for one permit ARN.
async fn permit_tags(router: &MultiServiceRouter, arn: &str) -> BTreeMap<String, String> {
    let (_, answered) = supportauthz_get(router, &format!("/tags/{}", form_encode(arn))).await;
    answered
        .get("tags")
        .and_then(Value::as_object)
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| {
                    (key.clone(), value.as_str().unwrap_or_default().to_string())
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The stack's status once it is no longer `*_IN_PROGRESS`, with the `DescribeStacks` answer it
/// was read from: looked at again until it settles or [`TERMINAL_DEADLINE`] passes, so what the
/// suite waits for is the CONDITION rather than a span of the host's clock.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack: &str) -> (String, String) {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (status, described) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStacks({stack}) must answer 200, got {status} with body \
             {described}"
        );
        let reached = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reached.ends_with("_IN_PROGRESS") || Instant::now() >= deadline {
            return (reached, described);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create a stack and answer the `DescribeStacks` body once it has settled, asserting the
/// submission itself was admitted — the type being one a template may declare.
async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
) -> String {
    let (status, created) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", template)],
    )
    .await;
    assert!(
        !created.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected {SUPPORT_PERMIT} to be a type a template may declare, got \
         {created}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {created}"
    );
    let (reached, described) = settled_stack(router, case, stack).await;
    assert_eq!(
        reached, CREATE_COMPLETE,
        "case {case:?}: expected the create to complete, got {reached:?} with body {described}"
    );
    described
}

/// The ARN form a support permit is stored under
/// (`arn:aws:supportauthz:<region>:<account>:support-permit/<name>`).
fn permit_arn(name: &str) -> String {
    format!("arn:aws:supportauthz:{REGION}:{ACCOUNT}:support-permit/{name}")
}

/// The instant one reported permit carries, in epoch seconds, however that service's wire wrote
/// it: a JSON protocol carries a timestamp as epoch seconds unless the member's own format makes
/// it a date-time string, and either form denotes the same instant.
fn reported_instant(case: &str, permit: &Value) -> f64 {
    let reported = permit
        .get("createdAt")
        .unwrap_or_else(|| panic!("case {case:?}: no createdAt in the reported permit {permit}"));
    if let Some(seconds) = reported.as_f64() {
        return seconds;
    }
    let text = reported.as_str().unwrap_or_default();
    aws_smithy_types::DateTime::from_str(text, aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the reported createdAt {text:?} is no instant: {error}")
        })
        .as_secs_f64()
}

/// One instant in epoch MICROSECONDS, which is the precision a reader of a timestamp carried as
/// a number keeps: two renderings of one instant agree there, up to the one microsecond two
/// decompositions of an `f64` second can disagree by.
fn microseconds_of(seconds: f64) -> i64 {
    (seconds * 1_000_000.0).round() as i64
}

/// What one row expects of the permit its stack declares.
struct Declared {
    /// The `Name` the declaration states, which the permit is stored under.
    name: &'static str,
    /// The output key whose value is the permit's ARN, read through whichever intrinsic the row
    /// uses.
    arn_output: &'static str,
    /// The output keys reading the `PermitId`, `Status` and `CreatedAt` return values, where the
    /// row reads them.
    permit_id_output: Option<&'static str>,
    status_output: Option<&'static str>,
    created_at_output: Option<&'static str>,
    /// The `permit` document AWS Support Authorization must report for it, on that service's own
    /// wire.
    permit: Value,
    /// The description the declaration states, where it states one.
    description: Option<&'static str>,
    /// The support case the declaration states, where it states one.
    support_case: Option<&'static str>,
    /// The tags the declaration states, which the permit must carry beside the ones
    /// CloudFormation adds.
    tags: &'static [(&'static str, &'static str)],
}

/// One row: a template and the permits it declares.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: String,
    declared: Vec<Declared>,
}

fn rows() -> Vec<Row> {
    vec![
        // The issue's own stack: one permit over EVERY action and EVERY resource in the Region,
        // with every published return value read back, in JSON with long-form intrinsics.
        Row {
            case: "all actions over every resource in the Region, every return value read back",
            stack: "supportauthz-permit-round-trip",
            template: json!({
                "AWSTemplateFormatVersion": "2010-09-09",
                "Resources": {
                    "Permit": {
                        "Type": SUPPORT_PERMIT,
                        "Properties": {
                            "Name": "RoundTripPermit1",
                            "Description": "Authorize the operator for case triage",
                            "Permit": {
                                "Actions": {"AllActions": {}},
                                "Resources": {"AllResourcesInRegion": {}},
                            },
                            "SigningKeyInfo": {"KmsKey": signing_key()},
                        }
                    }
                },
                "Outputs": {
                    "PermitRef": {"Value": {"Ref": "Permit"}},
                    "PermitArn": {"Value": {"Fn::GetAtt": ["Permit", "Arn"]}},
                    "PermitId": {"Value": {"Fn::GetAtt": ["Permit", "PermitId"]}},
                    "PermitStatus": {"Value": {"Fn::GetAtt": ["Permit", "Status"]}},
                    "PermitCreatedAt": {"Value": {"Fn::GetAtt": ["Permit", "CreatedAt"]}},
                }
            })
            .to_string(),
            declared: vec![Declared {
                name: "RoundTripPermit1",
                arn_output: "PermitRef",
                permit_id_output: Some("PermitId"),
                status_output: Some("PermitStatus"),
                created_at_output: Some("PermitCreatedAt"),
                permit: json!({
                    "actions": {"allActions": {}},
                    "resources": {"allResourcesInRegion": {}},
                }),
                description: Some("Authorize the operator for case triage"),
                support_case: None,
                tags: &[],
            }],
        },
        // The YAML spelling with short-form intrinsics: a NAMED action set over a NAMED resource
        // set, a time window closing at a declared instant, the support case the permit was
        // raised for, and the type's own `Tags` — read back through `Fn::GetAtt Arn`.
        Row {
            case: "named actions over named resources, a window and tags, YAML spelling",
            stack: "supportauthz-permit-yaml",
            template: format!(
                "\
Resources:
  Permit:
    Type: {SUPPORT_PERMIT}
    Properties:
      Name: YamlPermit2
      Description: Read the object the case is about
      SupportCaseDisplayId: case-1234567890
      Permit:
        Actions:
          Actions:
            - s3:GetObject
            - kms:Sign
        Resources:
          Resources:
            - arn:aws:s3:::a-bucket/an-object
        Conditions:
          - AllowBefore: '2031-02-03T04:05:06Z'
      SigningKeyInfo:
        KmsKey: {}
      Tags:
        - Key: team
          Value: support
Outputs:
  PermitArn:
    Value: !GetAtt Permit.Arn
  PermitStatus:
    Value: !GetAtt Permit.Status
",
                signing_key()
            ),
            declared: vec![Declared {
                name: "YamlPermit2",
                arn_output: "PermitArn",
                permit_id_output: None,
                status_output: Some("PermitStatus"),
                created_at_output: None,
                permit: json!({
                    "actions": {"actions": ["s3:GetObject", "kms:Sign"]},
                    "resources": {"resources": ["arn:aws:s3:::a-bucket/an-object"]},
                    "conditions": [{"allowBefore": 1_927_857_906_i64}],
                }),
                description: Some("Read the object the case is about"),
                support_case: Some("case-1234567890"),
                tags: &[("team", "support")],
            }],
        },
        // Two permits in one stack, each publishing its OWN ARN: one opening its window at a
        // declared instant (`AllowAfter`, the other member of the same union), the other stating
        // neither description nor window at all.
        Row {
            case: "two permits in one stack, one with a window opening at an instant",
            stack: "supportauthz-permit-pair",
            template: json!({
                "Resources": {
                    "First": {
                        "Type": SUPPORT_PERMIT,
                        "Properties": {
                            "Name": "PairFirst3",
                            "Permit": {
                                "Actions": {"Actions": ["ec2:DescribeInstances"]},
                                "Resources": {"AllResourcesInRegion": {}},
                                "Conditions": [{"AllowAfter": "2030-06-01T00:00:00Z"}],
                            },
                            "SigningKeyInfo": {"KmsKey": signing_key()},
                        }
                    },
                    "Second": {
                        "Type": SUPPORT_PERMIT,
                        "Properties": {
                            "Name": "PairSecond4",
                            "Permit": {
                                "Actions": {"AllActions": {}},
                                "Resources": {
                                    "Resources": [
                                        "arn:aws:ec2:us-east-1:000000000000:instance/i-0abc"
                                    ]
                                },
                            },
                            "SigningKeyInfo": {"KmsKey": signing_key()},
                        }
                    }
                },
                "Outputs": {
                    "FirstArn": {"Value": {"Fn::GetAtt": ["First", "Arn"]}},
                    "FirstId": {"Value": {"Fn::GetAtt": ["First", "PermitId"]}},
                    "SecondArn": {"Value": {"Ref": "Second"}},
                }
            })
            .to_string(),
            declared: vec![
                Declared {
                    name: "PairFirst3",
                    arn_output: "FirstArn",
                    permit_id_output: Some("FirstId"),
                    status_output: None,
                    created_at_output: None,
                    permit: json!({
                        "actions": {"actions": ["ec2:DescribeInstances"]},
                        "resources": {"allResourcesInRegion": {}},
                        "conditions": [{"allowAfter": 1_906_502_400_i64}],
                    }),
                    description: None,
                    support_case: None,
                    tags: &[],
                },
                Declared {
                    name: "PairSecond4",
                    arn_output: "SecondArn",
                    permit_id_output: None,
                    status_output: None,
                    created_at_output: None,
                    permit: json!({
                        "actions": {"allActions": {}},
                        "resources": {
                            "resources": ["arn:aws:ec2:us-east-1:000000000000:instance/i-0abc"]
                        },
                    }),
                    description: None,
                    support_case: None,
                    tags: &[],
                },
            ],
        },
    ]
}

#[tokio::test]
async fn a_deployed_stack_publishes_the_support_permit_the_owning_service_holds() {
    for row in rows() {
        let router = build_router();
        let case = row.case;
        let described = create_and_settle(&router, case, row.stack, &row.template).await;
        let outputs: BTreeMap<String, String> = outputs_of(&described);

        for declared in &row.declared {
            let arn = outputs
                .get(declared.arn_output)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: no {} output in {described}",
                        declared.arn_output
                    )
                })
                .clone();
            // The ARN is the one AWS Support Authorization stores a permit of that name under,
            // which is a total function of the Region, the account and the declared name.
            assert_eq!(
                arn,
                permit_arn(declared.name),
                "case {case:?}: expected the published handle to be the permit's own ARN, got \
                 {arn:?}"
            );

            // The identifier the stack published is one the OWNING service resolves, and the
            // permit it resolves to is the one the template declared.
            let (status, permit) = get_support_permit(&router, &arn).await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetSupportPermit({arn}) must answer 200, got {status} with body \
                 {permit}"
            );
            assert_eq!(
                permit.get("name").and_then(Value::as_str),
                Some(declared.name),
                "case {case:?}: expected the permit to be stored under the declared name, got \
                 {permit}"
            );
            assert_eq!(
                permit.get("status").and_then(Value::as_str),
                Some(PERMIT_ACTIVE),
                "case {case:?}: expected the created permit to be in force, got {permit}"
            );
            assert_eq!(
                permit.get("permit"),
                Some(&declared.permit),
                "case {case:?}: expected the authorization the declaration asked for ({:?}), got \
                 {permit}",
                declared.permit
            );
            assert_eq!(
                permit
                    .get("signingKeyInfo")
                    .and_then(|info| info.get("kmsKey"))
                    .and_then(Value::as_str),
                Some(signing_key().as_str()),
                "case {case:?}: expected the declared signing key, got {permit}"
            );
            assert_eq!(
                permit.get("description").and_then(Value::as_str),
                declared.description,
                "case {case:?}: expected the declared description, got {permit}"
            );
            assert_eq!(
                permit.get("supportCaseDisplayId").and_then(Value::as_str),
                declared.support_case,
                "case {case:?}: expected the declared support case, got {permit}"
            );

            // The permit is one of the account's, which is the other read a client has of it.
            let listed = list_support_permits(&router).await;
            assert!(
                listed
                    .iter()
                    .any(|summary| summary.get("arn").and_then(Value::as_str) == Some(&arn)),
                "case {case:?}: expected ListSupportPermits to carry {arn:?}, got {listed:?}"
            );

            // The tags the declaration asked for are on the permit THAT service holds, beside
            // the ones CloudFormation records on every resource it creates.
            let held = permit_tags(&router, &arn).await;
            for (key, value) in declared.tags {
                assert_eq!(
                    held.get(*key).map(String::as_str),
                    Some(*value),
                    "case {case:?}: expected the declared tag {key}={value} on the permit, got \
                     {held:?}"
                );
            }
            assert!(
                held.contains_key("aws:cloudformation:logical-id"),
                "case {case:?}: expected CloudFormation's own logical-id tag on the permit, got \
                 {held:?}"
            );
            assert_eq!(
                held.get("aws:cloudformation:stack-name").map(String::as_str),
                Some(row.stack),
                "case {case:?}: expected CloudFormation's own stack-name tag on the permit, got \
                 {held:?}"
            );

            if let Some(key) = declared.permit_id_output {
                let published = outputs
                    .get(key)
                    .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {described}"));
                assert_eq!(
                    published, declared.name,
                    "case {case:?}: expected the published PermitId to be the identifier the ARN \
                     carries, got {published:?}"
                );
            }
            if let Some(key) = declared.status_output {
                let published = outputs
                    .get(key)
                    .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {described}"));
                assert_eq!(
                    published, PERMIT_ACTIVE,
                    "case {case:?}: expected the published Status to be the one that service \
                     reports, got {published:?}"
                );
            }
            if let Some(key) = declared.created_at_output {
                let published = outputs
                    .get(key)
                    .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {described}"));
                // The attribute is TEXT, and the text a `CreatedAt` carries is the ISO-8601
                // instant...
                let parsed = aws_smithy_types::DateTime::from_str(
                    published,
                    aws_smithy_types::date_time::Format::DateTime,
                )
                .unwrap_or_else(|error| {
                    panic!(
                        "case {case:?}: expected the published CreatedAt {published:?} to parse \
                         as an ISO-8601 instant, got {error}"
                    )
                });
                // ...of the very instant AWS Support Authorization reports for the permit.
                let reported = reported_instant(case, &permit);
                let drift = microseconds_of(parsed.as_secs_f64()) - microseconds_of(reported);
                assert!(
                    drift.abs() <= 1,
                    "case {case:?}: expected the published CreatedAt to be the instant that \
                     service reports ({reported}) to the microsecond, got {published:?} ({drift} \
                     microseconds apart) against {permit}"
                );
            }
        }
    }
}

#[tokio::test]
async fn deleting_the_stack_revokes_the_support_permits_it_created() {
    let router = build_router();
    let case = "two permits revoked with their stack";
    let stack = "supportauthz-permit-deleted";
    let template = json!({
        "Resources": {
            "First": {
                "Type": SUPPORT_PERMIT,
                "Properties": {
                    "Name": "DeletedFirst5",
                    "Permit": {
                        "Actions": {"AllActions": {}},
                        "Resources": {"AllResourcesInRegion": {}},
                    },
                    "SigningKeyInfo": {"KmsKey": signing_key()},
                }
            },
            "Second": {
                "Type": SUPPORT_PERMIT,
                "Properties": {
                    "Name": "DeletedSecond6",
                    "Permit": {
                        "Actions": {"Actions": ["s3:GetObject"]},
                        "Resources": {"Resources": ["arn:aws:s3:::a-bucket"]},
                    },
                    "SigningKeyInfo": {"KmsKey": signing_key()},
                }
            }
        },
        "Outputs": {
            "FirstArn": {"Value": {"Ref": "First"}},
            "SecondArn": {"Value": {"Ref": "Second"}},
        }
    })
    .to_string();

    let described = create_and_settle(&router, case, stack, &template).await;
    let outputs = outputs_of(&described);
    let arns: Vec<String> = ["FirstArn", "SecondArn"]
        .iter()
        .map(|key| {
            outputs
                .get(*key)
                .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {described}"))
                .clone()
        })
        .collect();
    for arn in &arns {
        let (status, permit) = get_support_permit(&router, arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the permit at {arn} to exist before the delete, got \
             {status} with body {permit}"
        );
    }

    let (status, deleted) = cloudformation(&router, "DeleteStack", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
    );
    // The deletion is a clock-owed transition, so the condition is looked at again until the
    // permits are gone or the deadline passes.
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let mut gone = true;
        for arn in &arns {
            let (status, _) = get_support_permit(&router, arn).await;
            gone &= status == NOT_FOUND_STATUS;
        }
        if gone || Instant::now() >= deadline {
            break;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    for arn in &arns {
        let (status, answered) = get_support_permit(&router, arn).await;
        assert_eq!(
            status, NOT_FOUND_STATUS,
            "case {case:?}: expected the permit at {arn} to be revoked with its stack, got \
             {status} with body {answered}"
        );
        assert!(
            serde_json::to_string(&answered)
                .unwrap_or_default()
                .contains(RESOURCE_NOT_FOUND),
            "case {case:?}: expected the modelled {RESOURCE_NOT_FOUND} for a revoked permit, got \
             {answered}"
        );
    }
    let listed = list_support_permits(&router).await;
    assert!(
        listed.is_empty(),
        "case {case:?}: expected the account to hold no permit once the stack is gone, got \
         {listed:?}"
    );
    // Nothing of this was a template-format refusal of the submission.
    let (_, events) = cloudformation(&router, "DescribeStackEvents", &[("StackName", stack)]).await;
    assert!(
        !events.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected no template-format error for a type AWS publishes, got {events}"
    );
}
