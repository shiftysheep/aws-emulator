// SPDX-License-Identifier: CC0-1.0

//! A stack update that restates an AWS Certificate Manager resource's declaration reaches
//! ACM: a property that service publishes a call to write on a resource that already exists
//! is applied to that resource IN PLACE, and a property fixed when the resource is made
//! REPLACES it — either way the stack reaches `UPDATE_COMPLETE`.
//!
//! The rule under test: **a changed declaration of a resource the stack already has is
//! carried out through the owning service's own API — the call that writes the property where
//! that service publishes one, a create of a new resource where the property is one its
//! create alone carries — so the deployment completes and the configuration the template now
//! declares is the one that service reports. `UPDATE_ROLLBACK_COMPLETE` is for an update whose
//! call actually failed.** Two crates have to agree for that to hold (CloudFormation decides
//! and makes the call; ACM serves it), so the suite lives here rather than in either crate.
//!
//! It is also the other half of `AWS::CertificateManager::AcmeExternalAccountBinding` being a
//! type a template may declare at all: the second test here deploys one, reads it back through
//! ACM's own `DescribeAcmeExternalAccountBinding`, and checks that a near miss of the type
//! name is still refused at submit time.
//!
//! The rows differ along what the rule generalises over: which of the three types the change
//! is to, whether the changed property is one ACM writes on a live resource (an endpoint's
//! `Contact`, a certificate's transparency-logging preference, either resource's tags) or one
//! only its create carries (a certificate's subject alternative names, an endpoint's
//! `CertificateTags`, a binding's role), the Region the stack deploys in, and whether the
//! resource under test is the one the template's other resources hang off.
//!
//! Every expected value is computed here from what the row declares, never read back out of
//! the answer being checked — except the identifiers ACM mints, which are that service's to
//! decide: what is checked about one is whether the update KEPT it or minted another, and that
//! ACM's own read resolves the one the stack reports.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery form encoder, the XML element readers and the keyed-list pairing this crate
// writes ONCE (`tests/all/query_wire.rs`): "Nothing new should write another one — call this
// module."
use super::query_wire::{opt_element, physical_ids_of};
// ...and the router these two services are mounted on, the `Authorization` header that routes a
// request, and the two wires they are reached over, which this crate writes ONCE as well
// (`tests/all/cloudformation_acm_acme_estate.rs`): every copy of a caller carries another copy
// of the router's whole dispatch future into the one test binary this crate links.
use super::cloudformation_acm_acme_estate::{acm, build_router, cloudformation};

/// How long the suite goes on polling for an outcome that is already due, and how often: a
/// stack settles on its own clock, so the wait is for the CONDITION rather than for a span.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const POLLS: usize = 200;

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The Region the certificate rows deploy in, which is the Region [`PRIVATE_CA`] names.
const CERTIFICATE_REGION: &str = "us-west-2";

/// The private certificate authority the certificate rows ask to issue their certificate.
///
/// A PRIVATE certificate is issued by ACM as the request is served, while a public one waits
/// on proof of domain control nothing here can produce — so this is what lets a row's stack
/// reach `CREATE_COMPLETE` and be updated. The ARN is never resolved: ACM records the CA the
/// request named.
const PRIVATE_CA: &str = "arn:aws:acm-pca:us-west-2:000000000000:certificate-authority/\
                          11111111-2222-3333-4444-555555555555";

/// The IAM role an external account binding authorizes, and another one a row re-points it
/// at. Each ARN satisfies `RoleArn`'s modelled `@pattern`
/// (`^arn:aws[a-z-]*:iam::[0-9]{12}:role/.+$`); no role has to exist for ACM to bind one — a
/// `RoleArn` its IAM store holds nothing for may belong to an account the emulator was never
/// told about, which shows nothing about the role.
const ROLE: &str = "arn:aws:iam::000000000000:role/acme-enrolment";
const OTHER_ROLE: &str = "arn:aws:iam::000000000000:role/acme-enrolment-standby";

/// One ACM read that addresses a resource by `member`, as `(status, body)`.
async fn acm_read(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    member: &str,
    identity: &str,
) -> (u16, Value) {
    acm(router, region, operation, &json!({ member: identity })).await
}

/// Poll the stack until it reports `wanted`, or answer the last status it reported.
///
/// The wait is for the CONDITION: a stack settles on its own clock, so this looks again until
/// it holds or a generous deadline passes rather than sleeping a fixed span.
async fn wait_for_stack_status(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
    wanted: &str,
) -> (String, String) {
    for _ in 0..POLLS {
        let (status, body) =
            cloudformation(router, region, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "DescribeStacks {stack:?}: expected HTTP 200, got {status} with body {body}"
        );
        let reported = opt_element(&body, "StackStatus").unwrap_or_default();
        if reported == wanted || reported.ends_with("_FAILED") || reported.contains("ROLLBACK") {
            return (reported, body);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    let (_, body) =
        cloudformation(router, region, "DescribeStacks", &[("StackName", stack)]).await;
    (
        opt_element(&body, "StackStatus").unwrap_or_default(),
        body,
    )
}

/// The physical resource id the stack reports for `logical_id`.
async fn physical_id(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
    logical_id: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        region,
        "DescribeStackResources",
        &[("StackName", stack)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeStackResources {stack:?}: expected HTTP 200, got {status} with body {body}"
    );
    physical_ids_of(&body)
        .get(logical_id)
        .cloned()
        .unwrap_or_else(|| panic!("no physical id for {logical_id:?} in {body}"))
}

/// The value one answer carries at `path`, walked member by member.
fn at<'a>(answer: &'a Value, path: &[&str]) -> &'a Value {
    let mut current = answer;
    for step in path {
        current = &current[*step];
    }
    current
}

/// The tags one ACM listing reports, as the key-to-value map a client reads them as: ACM
/// answers a resource's tags as the `[{Key, Value}]` list a template's own `Tags` property is
/// written as.
fn acm_tags(answer: &Value) -> BTreeMap<String, String> {
    answer["Tags"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .filter_map(|tag| {
            Some((
                tag["Key"].as_str()?.to_string(),
                tag["Value"].as_str().unwrap_or_default().to_string(),
            ))
        })
        .collect()
}

/// A `Tags` property as a template writes one.
fn tag_list(tags: &[(&str, &str)]) -> Value {
    Value::Array(
        tags.iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect(),
    )
}

/// A stack declaring ONE private ACM certificate, from the names it covers and the tags it
/// carries.
///
/// PRIVATE, because that is the certificate ACM issues as the request is served: a public one
/// waits on proof of domain control nothing here can produce, so a stack declaring one never
/// finishes creating and has no completed revision to update. (It is also why no row states a
/// `CertificateTransparencyLoggingPreference`: that option configures ACM's own public
/// issuance, and ACM refuses it on a request naming a private CA.)
fn certificate_stack(names: &[&str], tags: &[(&str, &str)]) -> String {
    let mut properties = json!({
        "DomainName": names[0],
        "KeyAlgorithm": "RSA_2048",
        "CertificateAuthorityArn": PRIVATE_CA,
    });
    if names.len() > 1 {
        properties["SubjectAlternativeNames"] = json!(names[1..]);
    }
    if !tags.is_empty() {
        properties["Tags"] = tag_list(tags);
    }
    json!({
        "Resources": {
            "Certificate": {
                "Type": "AWS::CertificateManager::Certificate",
                "Properties": properties,
            }
        }
    })
    .to_string()
}

/// A stack declaring ONE ACME endpoint, from the contact requirement it states, the tags it
/// stamps issued certificates with and the tags it carries itself.
fn endpoint_stack(
    contact: &str,
    certificate_tags: &[(&str, &str)],
    tags: &[(&str, &str)],
) -> String {
    let mut properties = json!({
        "AuthorizationBehavior": "PRE_APPROVED",
        "Contact": contact,
        "CertificateAuthority": { "PublicCertificateAuthority": {} },
    });
    if !certificate_tags.is_empty() {
        properties["CertificateTags"] = tag_list(certificate_tags);
    }
    if !tags.is_empty() {
        properties["Tags"] = tag_list(tags);
    }
    json!({
        "Resources": {
            "Endpoint": {
                "Type": "AWS::CertificateManager::AcmeEndpoint",
                "Properties": properties,
            }
        }
    })
    .to_string()
}

/// A stack declaring an ACME endpoint and ONE external account binding under it, from the
/// role the binding authorizes and the tags it carries. The endpoint's own declaration never
/// varies, so what a row changes is the binding alone.
fn binding_stack(role: &str, tags: &[(&str, &str)]) -> String {
    let mut properties = json!({
        "AcmeEndpointArn": { "Fn::GetAtt": ["Endpoint", "AcmeEndpointArn"] },
        "RoleArn": role,
    });
    if !tags.is_empty() {
        properties["Tags"] = tag_list(tags);
    }
    json!({
        "Resources": {
            "Endpoint": {
                "Type": "AWS::CertificateManager::AcmeEndpoint",
                "Properties": {
                    "AuthorizationBehavior": "PRE_APPROVED",
                    "Contact": "REQUIRED",
                    "CertificateAuthority": { "PublicCertificateAuthority": {} },
                }
            },
            "Binding": {
                "Type": "AWS::CertificateManager::AcmeExternalAccountBinding",
                "Properties": properties,
            }
        }
    })
    .to_string()
}

/// One ACM read a row judges its resource by: the operation that addresses it, the member it
/// is addressed by, the path into that answer, and the value the template now declares there.
type Reported = (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static str,
);

/// The tag listing a row judges its resource's tag set by: the operation that addresses it,
/// the member it is addressed by, and exactly the set the template now declares.
type TagListing = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// One row of the table: two revisions of a stack, and what the rule says the resource the
/// second one restates must then be.
struct Row {
    case: &'static str,
    /// The Region the row deploys in.
    region: &'static str,
    /// The resource whose declaration the second revision changes.
    logical_id: &'static str,
    /// The two revisions, as the template body each deploys.
    first: fn() -> String,
    second: fn() -> String,
    /// Whether the resource KEEPS the identity ACM minted for it: it does where ACM
    /// publishes a call that writes the changed property on the resource that exists, and it
    /// does not where that property is one only its create carries.
    keeps_identity: bool,
    /// What ACM must then report about the resource.
    reported: &'static [Reported],
    /// The tags ACM must then report for it.
    tags: Option<TagListing>,
}

const DESCRIBE_CERTIFICATE: &str = "DescribeCertificate";
const DESCRIBE_ENDPOINT: &str = "DescribeAcmeEndpoint";
const DESCRIBE_BINDING: &str = "DescribeAcmeExternalAccountBinding";
const CERTIFICATE_ARN: &str = "CertificateArn";
const ENDPOINT_ARN: &str = "AcmeEndpointArn";
const BINDING_ARN: &str = "AcmeExternalAccountBindingArn";

const ROWS: &[Row] = &[
    Row {
        case: "a certificate's tags alone, which ACM writes on the certificate it holds",
        region: CERTIFICATE_REGION,
        logical_id: "Certificate",
        first: || {
            certificate_stack(
                &["one.acme-widgets.test"],
                &[("Owner", "platform"), ("Tier", "staging")],
            )
        },
        second: || {
            certificate_stack(
                &["one.acme-widgets.test"],
                &[("Tier", "prod"), ("Fleet", "blue")],
            )
        },
        keeps_identity: true,
        reported: &[(
            DESCRIBE_CERTIFICATE,
            CERTIFICATE_ARN,
            &["Certificate", "DomainName"],
            "one.acme-widgets.test",
        )],
        tags: Some((
            "ListTagsForCertificate",
            CERTIFICATE_ARN,
            &[("Tier", "prod"), ("Fleet", "blue")],
        )),
    },
    Row {
        case: "a certificate's subject alternative names, which only RequestCertificate carries",
        region: CERTIFICATE_REGION,
        logical_id: "Certificate",
        first: || certificate_stack(&["three.acme-widgets.test"], &[]),
        second: || {
            certificate_stack(&["three.acme-widgets.test", "alt.acme-widgets.test"], &[])
        },
        keeps_identity: false,
        reported: &[(
            DESCRIBE_CERTIFICATE,
            CERTIFICATE_ARN,
            &["Certificate", "DomainName"],
            "three.acme-widgets.test",
        )],
        tags: None,
    },
    Row {
        case: "a certificate's domain name, which only RequestCertificate carries",
        region: CERTIFICATE_REGION,
        logical_id: "Certificate",
        first: || certificate_stack(&["four.acme-widgets.test"], &[]),
        second: || certificate_stack(&["moved.acme-widgets.test"], &[]),
        keeps_identity: false,
        reported: &[(
            DESCRIBE_CERTIFICATE,
            CERTIFICATE_ARN,
            &["Certificate", "DomainName"],
            "moved.acme-widgets.test",
        )],
        tags: None,
    },
    Row {
        case: "an ACME endpoint's Contact, which UpdateAcmeEndpoint writes",
        region: "eu-west-1",
        logical_id: "Endpoint",
        first: || endpoint_stack("REQUIRED", &[], &[]),
        second: || endpoint_stack("NOT_REQUIRED", &[], &[]),
        keeps_identity: true,
        reported: &[(
            DESCRIBE_ENDPOINT,
            ENDPOINT_ARN,
            &["AcmeEndpoint", "Contact"],
            "NOT_REQUIRED",
        )],
        tags: None,
    },
    Row {
        case: "an ACME endpoint's tags alone, which ACM writes on the endpoint it holds",
        region: "eu-west-1",
        logical_id: "Endpoint",
        first: || endpoint_stack("REQUIRED", &[], &[("Owner", "platform")]),
        second: || {
            endpoint_stack(
                "REQUIRED",
                &[],
                &[("Owner", "networking"), ("Fleet", "green")],
            )
        },
        keeps_identity: true,
        reported: &[(
            DESCRIBE_ENDPOINT,
            ENDPOINT_ARN,
            &["AcmeEndpoint", "Contact"],
            "REQUIRED",
        )],
        tags: Some((
            "ListTagsForResource",
            "ResourceArn",
            &[("Owner", "networking"), ("Fleet", "green")],
        )),
    },
    Row {
        case: "an ACME endpoint's CertificateTags, which only CreateAcmeEndpoint carries",
        region: "eu-west-1",
        logical_id: "Endpoint",
        first: || endpoint_stack("REQUIRED", &[("Issued", "byStack")], &[]),
        second: || endpoint_stack("REQUIRED", &[("Issued", "byPipeline")], &[]),
        keeps_identity: false,
        reported: &[(
            DESCRIBE_ENDPOINT,
            ENDPOINT_ARN,
            &["AcmeEndpoint", "Contact"],
            "REQUIRED",
        )],
        tags: None,
    },
    Row {
        case: "a binding's tags alone, which ACM writes on the binding it holds",
        region: "ap-southeast-2",
        logical_id: "Binding",
        first: || binding_stack(ROLE, &[("Owner", "platform")]),
        second: || binding_stack(ROLE, &[("Owner", "security"), ("Fleet", "amber")]),
        keeps_identity: true,
        reported: &[(
            DESCRIBE_BINDING,
            BINDING_ARN,
            &["ExternalAccountBinding", "RoleArn"],
            ROLE,
        )],
        tags: Some((
            "ListTagsForResource",
            "ResourceArn",
            &[("Owner", "security"), ("Fleet", "amber")],
        )),
    },
    Row {
        case: "a binding's role, which only CreateAcmeExternalAccountBinding carries",
        region: "ap-southeast-2",
        logical_id: "Binding",
        first: || binding_stack(ROLE, &[]),
        second: || binding_stack(OTHER_ROLE, &[]),
        keeps_identity: false,
        reported: &[(
            DESCRIBE_BINDING,
            BINDING_ARN,
            &["ExternalAccountBinding", "RoleArn"],
            OTHER_ROLE,
        )],
        tags: None,
    },
];

/// Every row: the stack's second revision reaches `UPDATE_COMPLETE`, the resource under test
/// keeps or is given the identity the rule says, and ACM reports the configuration the
/// template now declares for whichever resource the stack publishes.
#[tokio::test]
async fn a_changed_acm_declaration_is_carried_out_and_the_stack_completes() {
    let router = build_router();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let region = row.region;
        let stack = format!("acm-update-stack-{index}");

        let (status, body) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[("StackName", &stack), ("TemplateBody", &(row.first)())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );
        let (settled, described) =
            wait_for_stack_status(&router, region, &stack, "CREATE_COMPLETE").await;
        assert_eq!(
            settled, "CREATE_COMPLETE",
            "case {case:?}: expected the stack to reach CREATE_COMPLETE, it settled at \
             {settled:?} with body {described}"
        );
        let before = physical_id(&router, region, &stack, row.logical_id).await;

        let (status, body) = cloudformation(
            &router,
            region,
            "UpdateStack",
            &[("StackName", &stack), ("TemplateBody", &(row.second)())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with body {body}"
        );
        let (settled, described) =
            wait_for_stack_status(&router, region, &stack, "UPDATE_COMPLETE").await;
        assert_eq!(
            settled, "UPDATE_COMPLETE",
            "case {case:?}: expected the update to reach UPDATE_COMPLETE, it settled at \
             {settled:?} with body {described}"
        );

        let after = physical_id(&router, region, &stack, row.logical_id).await;
        if row.keeps_identity {
            assert_eq!(
                after, before,
                "case {case:?}: expected the resource to keep the identity ACM minted, it \
                 moved from {before:?} to {after:?}"
            );
        } else {
            assert_ne!(
                after, before,
                "case {case:?}: expected the resource to be replaced, it still reports \
                 {after:?}"
            );
        }

        for (operation, member, path, expected) in row.reported {
            let (status, answer) = acm_read(&router, region, operation, member, &after).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from {operation} on the identity the stack \
                 reports ({after}), got {status} with body {answer}"
            );
            assert_eq!(
                at(&answer, path).as_str(),
                Some(*expected),
                "case {case:?}: expected {path:?} to be {expected:?}, got {answer}"
            );
        }

        if let Some((operation, member, expected)) = row.tags {
            let (status, answer) = acm_read(&router, region, operation, member, &after).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from {operation}, got {status} with body \
                 {answer}"
            );
            let wanted: BTreeMap<String, String> = expected
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect();
            assert_eq!(
                acm_tags(&answer),
                wanted,
                "case {case:?}: expected exactly the tags the template now declares, got \
                 {answer}"
            );
        }
    }
}

/// A template declaring `AWS::CertificateManager::AcmeExternalAccountBinding` deploys, the
/// identifier the stack hands back is the ARN ACM minted, ACM's own read resolves it to the
/// binding the template configured, and deleting the stack deletes it there — while a near
/// miss of the type name is still refused at submit time.
#[tokio::test]
async fn a_stack_provisions_the_external_account_binding_its_template_declares() {
    let router = build_router();
    let region = "us-east-1";
    let stack = "acme-binding-stack";

    let (status, body) = cloudformation(
        &router,
        region,
        "CreateStack",
        &[
            ("StackName", stack),
            ("TemplateBody", &binding_stack(ROLE, &[("Owner", "platform")])),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let (settled, described) =
        wait_for_stack_status(&router, region, stack, "CREATE_COMPLETE").await;
    assert_eq!(
        settled, "CREATE_COMPLETE",
        "expected the stack to reach CREATE_COMPLETE, it settled at {settled:?} with body \
         {described}"
    );

    let endpoint_arn = physical_id(&router, region, stack, "Endpoint").await;
    let binding_arn = physical_id(&router, region, stack, "Binding").await;
    // `AcmeExternalAccountBindingArn`'s modelled `@pattern` is the endpoint's own ARN with
    // `/acme-external-account-binding/<id>` beneath it, and its modelled length is 1..200.
    let prefix = format!("{endpoint_arn}/acme-external-account-binding/");
    let id = binding_arn.strip_prefix(&prefix).unwrap_or_else(|| {
        panic!("expected a binding ARN under {prefix:?}, got {binding_arn:?}")
    });
    assert!(
        binding_arn.len() <= 200
            && !id.is_empty()
            && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
        "expected a well-formed AcmeExternalAccountBindingArn, got {binding_arn:?}"
    );
    assert!(
        endpoint_arn.starts_with(&format!("arn:aws:acm:{region}:{ACCOUNT}:acme-endpoint/")),
        "expected the endpoint ARN to be one ACM minted in {region}, got {endpoint_arn:?}"
    );

    // ACM itself resolves that ARN to the binding the template configured.
    let (status, answer) = acm_read(&router, region, DESCRIBE_BINDING, BINDING_ARN, &binding_arn)
        .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from {DESCRIBE_BINDING} on the ARN the stack reported, got {status} \
         with body {answer}"
    );
    let binding = &answer["ExternalAccountBinding"];
    assert_eq!(
        binding[BINDING_ARN].as_str(),
        Some(binding_arn.as_str()),
        "expected the binding to report its own ARN, got {answer}"
    );
    assert_eq!(
        binding["AcmeEndpointArn"].as_str(),
        Some(endpoint_arn.as_str()),
        "expected the binding to sit under the endpoint the template declared, got {answer}"
    );
    assert_eq!(
        binding["RoleArn"].as_str(),
        Some(ROLE),
        "expected the binding to authorize the declared role, got {answer}"
    );

    // The tags the template declared reached ACM through its own tagging surface. The three
    // `aws:cloudformation:*` tags CloudFormation records are NOT among them: ACM refuses a
    // reserved tag key to any caller, so they are left off rather than sent to be refused.
    let (status, tags) =
        acm_read(&router, region, "ListTagsForResource", "ResourceArn", &binding_arn).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from ListTagsForResource, got {status} with body {tags}"
    );
    assert_eq!(
        acm_tags(&tags),
        [("Owner".to_string(), "platform".to_string())]
            .into_iter()
            .collect::<BTreeMap<String, String>>(),
        "expected exactly the tags the template declared, got {tags}"
    );

    // Deleting the stack deletes the binding ACM holds for it.
    let (status, body) =
        cloudformation(&router, region, "DeleteStack", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from DeleteStack, got {status} with body {body}"
    );
    let (status, gone) =
        acm_read(&router, region, DESCRIBE_BINDING, BINDING_ARN, &binding_arn).await;
    assert_eq!(
        status, 400,
        "expected the binding to be gone once the stack deleted it, got {status} with body \
         {gone}"
    );
    assert_eq!(
        gone["__type"]
            .as_str()
            .unwrap_or_default()
            .split('#')
            .next_back(),
        Some("ResourceNotFoundException"),
        "expected ResourceNotFoundException for the deleted binding, got {gone}"
    );
}

/// The binding type is one a template may declare, where a type CloudFormation publishes no
/// resource type for is still refused at submit time — the other half of the catalogue rule:
/// adding a type must not weaken the refusal that keeps a template real CloudFormation
/// rejects from deploying here.
#[tokio::test]
async fn the_binding_type_is_recognised_and_a_neighbouring_misspelling_is_not() {
    let router = build_router();
    let region = "us-east-1";
    let declared = |resource_type: &str| {
        json!({
            "Resources": {
                "Binding": {
                    "Type": resource_type,
                    "Properties": {
                        "AcmeEndpointArn": format!(
                            "arn:aws:acm:{region}:{ACCOUNT}:acme-endpoint/absent"
                        ),
                        "RoleArn": ROLE,
                    }
                }
            }
        })
        .to_string()
    };

    // (case, the type the template declares, whether CreateStack must accept it)
    let rows: &[(&str, &str, bool)] = &[
        (
            "the published type",
            "AWS::CertificateManager::AcmeExternalAccountBinding",
            true,
        ),
        (
            "a misspelling of the published type",
            "AWS::CertificateManager::AcmeExternalAccountBindings",
            false,
        ),
        (
            "the type under a namespace that publishes no resource types",
            "AWS::Acme::ExternalAccountBinding",
            false,
        ),
    ];

    for (index, (case, resource_type, accepted)) in rows.iter().enumerate() {
        let stack = format!("acme-binding-type-stack-{index}");
        let (status, body) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[
                ("StackName", &stack),
                ("TemplateBody", &declared(resource_type)),
            ],
        )
        .await;
        if *accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected {resource_type} to be accepted, got {status} with body \
                 {body}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected {resource_type} to be refused, got {status} with body {body}"
        );
        assert_eq!(
            opt_element(&body, "Code").as_deref(),
            Some("ValidationError"),
            "case {case:?}: expected the ValidationError code, got {body}"
        );
        let message = opt_element(&body, "Message").unwrap_or_default();
        assert!(
            message.contains("Unrecognized resource types") && message.contains(resource_type),
            "case {case:?}: expected the unrecognised-type refusal naming {resource_type}, got \
             {message:?}"
        );
    }
}
