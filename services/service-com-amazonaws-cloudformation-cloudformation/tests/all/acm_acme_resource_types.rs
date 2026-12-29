// SPDX-License-Identifier: CC0-1.0

//! The AWS Certificate Manager ACME estate a CloudFormation stack deploys: the DOMAIN
//! VALIDATION type, the endpoint a declaration NAMES, and the address a stack publishes for an
//! endpoint.
//!
//! RULE 1: **a resource type CloudFormation publishes is declared in a template and deployed
//! through the OWNING service's own API**, so an `AWS::CertificateManager::AcmeDomainValidation`
//! is created by `CreateAcmeDomainValidation`, the stack's physical resource id is the ARN that
//! service minted, `DescribeAcmeDomainValidation` resolves it to the validation the template
//! configured, and deleting the stack deletes it there.
//!
//! RULE 2: **a property no call of the owning service carries for a resource that already
//! exists is create-only**, so a revision restating one plans `Replacement` `True` with that
//! property's target at `RequiresRecreation` `Always`; a property whose change recreates the
//! resource only under a CONDITION plans `Conditional` / `Conditionally`; and a property that
//! reaches the resource in place plans `False` / `Never`. For this type the endpoint it
//! authorizes and the domain it validates are the create-only pair, and the prevalidation
//! configuration `UpdateAcmeDomainValidation` writes carries the conditional value (the Route 53
//! hosted zone the prevalidation record was published into).
//!
//! RULE 3: **a resource whose declaration STATES the identifier its owning service knows it by
//! is held to the PRE-DEPLOYMENT EXISTENCE CHECK**: a deployment that would create a second
//! resource under an identifier that service already holds one for is refused before anything is
//! created — the stack ends `ROLLBACK_COMPLETE`, its events carry one `NAME_CONFLICT_VALIDATION`
//! result at the resource's own path, and the owning service holds no second resource.
//!
//! RULE 4: **an attribute whose value the OWNING service computes for the resource is published
//! from that service's own read of it, never from a declared property of the same name**, so
//! `Fn::GetAtt … EndpointUrl` is the URL Certificate Manager serves the endpoint at — the same
//! one `DescribeAcmeEndpoint` and `ListAcmeEndpoints` report to that caller — whatever URL the
//! template put in `Properties.EndpointUrl`.
//!
//! Two services have to agree for any of it to hold — CloudFormation plans and deploys, and
//! Certificate Manager is the only side that can say which resource exists and what it carries —
//! so this suite mounts both on ONE engine, exactly as `core/router/src/lib.rs` mounts them and
//! as [`crate::translate_resource_provisioning`] mounts the service that owns its declared types.
//!
//! The rows span what each rule generalises over: which prevalidation a validation declares,
//! which property a revision edits, how the endpoint a declaration names came to exist, and
//! which URL a template states beside which endpoint the client itself reached.
//!
//! Nothing here sleeps for a span the emulator owes: every wait polls for the CONDITION it is
//! waiting on ([`crate::harness::settled_stack`] and the change-set poll below), under a
//! deadline generous enough that a loaded host cannot decide a row.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call_in, member, settled_stack, xml_blocks, xml_text, xml_texts, REGION, SETTLE_DEADLINE,
    SETTLE_POLL_INTERVAL,
};

/// Certificate Manager's signing name and the `X-Amz-Target` prefix its model declares, which
/// is what routes a call to it and names the operation.
const ACM: &str = "acm";
const ACM_TARGET_PREFIX: &str = "CertificateManager";

/// The logical ids the templates below declare their resources under.
const VALIDATION: &str = "Validation";
const ENDPOINT: &str = "Endpoint";

/// The statuses a stack operation settles in, as the wire spells them.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The validation an identifier already in use fails, and the status and failure mode its
/// result carries (`OperationEvent$ValidationName`, `$ValidationStatus`,
/// `$ValidationFailureMode`).
const NAME_CONFLICT_VALIDATION: &str = "NAME_CONFLICT_VALIDATION";
const VALIDATION_FAILED: &str = "FAILED";
const VALIDATION_FAILURE_MODE: &str = "FAIL";

/// The endpoint a client that reached THIS emulator wrote as its `Host`, for the rows that are
/// about the address such a caller is published.
const EMULATOR_ENDPOINT: &str = "127.0.0.1:9297";

/// CloudFormation, which plans and deploys, and Certificate Manager, which OWNS the declared
/// types — on ONE engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_acm_certificatemanager::EmulatedService::new(engine),
    );
    router
}

/// One Certificate Manager call over the `awsJson1_1` wire its model declares, as a client that
/// reached `host`.
///
/// The HOST matters to what that service publishes: an address it serves a resource at is minted
/// for the caller being answered, so a client that reached this emulator is told an address of
/// this emulator and one that resolves AWS's own hostnames the service's own published host.
async fn acm_at(
    router: &MultiServiceRouter,
    host: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{ACM_TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{ACM}/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed Certificate Manager request");
    let response = Box::pin(router.dispatch(request)).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(&response.into_body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// [`acm_at`] for a client that resolves AWS's own hostnames.
async fn acm(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    acm_at(
        router,
        &format!("{ACM}.{REGION}.amazonaws.com"),
        operation,
        body,
    )
    .await
}

/// `CreateStack` as a client that reached `host` — which is the client the addresses the stack
/// publishes are minted for ([`acm_at`] records why).
async fn create_stack_at(
    router: &MultiServiceRouter,
    host: &str,
    name: &str,
    template: &str,
) -> (u16, String) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", host)
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/cloudformation/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(
            ::url::form_urlencoded::Serializer::new(String::new())
                .append_pair("Action", "CreateStack")
                .append_pair("Version", "2010-05-15")
                .append_pair("StackName", name)
                .append_pair("TemplateBody", template)
                .finish(),
        ))
        .expect("a well-formed CloudFormation request");
    let response = Box::pin(router.dispatch(request)).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, body)
}

/// Deploy `template` as `stack`, from a client that reached `host`, and answer the settled
/// `DescribeStacks` body.
async fn deployed_at(
    router: &MultiServiceRouter,
    case: &str,
    host: &str,
    stack: &str,
    template: &str,
) -> String {
    let (status, body) = create_stack_at(router, host, stack, template).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must answer 200, got {status} {body}"
    );
    settled_stack(case, router, REGION, stack).await
}

/// [`deployed_at`] for a client that resolves AWS's own hostnames.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
) -> String {
    deployed_at(
        router,
        case,
        &format!("cloudformation.{REGION}.amazonaws.com"),
        stack,
        template,
    )
    .await
}

/// The `StackStatus` of a settled `DescribeStacks` body.
fn stack_status(settled: &str) -> String {
    xml_text(settled, "StackStatus").unwrap_or_default()
}

/// A settled answer's `Outputs`, as the key/value map a client reads it as.
fn outputs_of(settled: &str) -> BTreeMap<String, String> {
    xml_texts(settled, "OutputKey")
        .into_iter()
        .zip(xml_texts(settled, "OutputValue"))
        .collect()
}

/// The physical resource id the stack publishes for `logical_id`, read off
/// `DescribeStackResources` so a rolled-back stack with no resource left is the empty string
/// rather than a refusal.
async fn physical_id(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> String {
    let (status, body) = call_in(
        router,
        REGION,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeStackResources must answer 200, got {status} {body}"
    );
    xml_blocks(&body, "member")
        .into_iter()
        .find(|reported| xml_text(reported, "LogicalResourceId").as_deref() == Some(logical_id))
        .and_then(|reported| xml_text(&reported, "PhysicalResourceId"))
        .unwrap_or_default()
}

/// Create one ACME endpoint through Certificate Manager's own API and answer its ARN.
async fn create_endpoint(router: &MultiServiceRouter, case: &str) -> String {
    let (status, answer) = acm(
        router,
        "CreateAcmeEndpoint",
        &json!({
            "AuthorizationBehavior": "PRE_APPROVED",
            "CertificateAuthority": { "PublicCertificateAuthority": {} },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateAcmeEndpoint must answer 200, got {status} {answer}"
    );
    answer["AcmeEndpointArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no AcmeEndpointArn in {answer}"))
        .to_string()
}

/// How many endpoints Certificate Manager holds.
async fn endpoints_held(router: &MultiServiceRouter, case: &str) -> usize {
    let (status, listed) = acm(router, "ListAcmeEndpoints", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListAcmeEndpoints must answer 200, got {status} {listed}"
    );
    listed["AcmeEndpoints"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

/// The Route 53 hosted zone ids the rows state, each of the form `HostedZoneId`'s `@pattern`
/// requires (`^Z[A-Z0-9]+$`).
const ZONE: &str = "Z1D633PJN98FT9";
const OTHER_ZONE: &str = "Z2FDTNDATAQYW2";

/// The domain names the rows validate, each of the form `DomainName`'s `@pattern` requires.
const DOMAIN: &str = "service.example.com";
const OTHER_DOMAIN: &str = "other.example.com";

/// The prevalidation configuration a declaration states: a DNS prevalidation in `zone`, with the
/// domain scope `scope` where the row states one.
fn prevalidation(zone: &str, scope: Option<Value>) -> Value {
    let mut dns = json!({ "HostedZoneId": zone });
    if let Some(scope) = scope {
        dns["DomainScope"] = scope;
    }
    json!({ "DnsPrevalidation": dns })
}

/// A template declaring one `AWS::CertificateManager::AcmeDomainValidation` under `endpoint`,
/// for `domain`, with `prevalidation` and the tag set the row states.
fn validation_template(
    endpoint: &str,
    domain: &str,
    prevalidation: Value,
    tags: Option<Value>,
) -> String {
    let mut properties = json!({
        "AcmeEndpointArn": endpoint,
        "DomainName": domain,
        "PrevalidationOptions": prevalidation,
    });
    if let Some(tags) = tags {
        properties["Tags"] = tags;
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": { VALIDATION: {
            "Type": "AWS::CertificateManager::AcmeDomainValidation",
            "Properties": properties,
        } },
        "Outputs": {
            "ValidationArn": {
                "Value": { "Fn::GetAtt": [VALIDATION, "AcmeDomainValidationArn"] },
            },
        },
    })
    .to_string()
}

/// A template declaring one `AWS::CertificateManager::AcmeEndpoint`, naming `endpoint` where the
/// row states one and stating `url` as its `EndpointUrl` where it states one.
fn endpoint_template(endpoint: Option<&str>, url: Option<&str>) -> String {
    let mut properties = json!({
        "AuthorizationBehavior": "PRE_APPROVED",
        "CertificateAuthority": { "PublicCertificateAuthority": {} },
    });
    if let Some(endpoint) = endpoint {
        properties["AcmeEndpointArn"] = json!(endpoint);
    }
    if let Some(url) = url {
        properties["EndpointUrl"] = json!(url);
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": { ENDPOINT: {
            "Type": "AWS::CertificateManager::AcmeEndpoint",
            "Properties": properties,
        } },
        "Outputs": {
            "EndpointUrl": { "Value": { "Fn::GetAtt": [ENDPOINT, "EndpointUrl"] } },
            "EndpointArn": { "Value": { "Fn::GetAtt": [ENDPOINT, "AcmeEndpointArn"] } },
        },
    })
    .to_string()
}

/// One row of the deployment table: which prevalidation the declaration states, which domain it
/// validates and whether it carries tags.
struct Deployment {
    case: &'static str,
    domain: &'static str,
    zone: &'static str,
    scope: Option<fn() -> Value>,
    tags: Option<fn() -> Value>,
}

/// RULE 1: every row's template deploys, the stack's physical id is the ARN Certificate Manager
/// minted, that service resolves it to the validation the template configured, and deleting the
/// stack deletes it there.
#[tokio::test]
async fn a_stack_deploys_the_acm_acme_domain_validation_its_template_declares() {
    let rows = [
        Deployment {
            case: "a DNS prevalidation with a hosted zone and no scope",
            domain: DOMAIN,
            zone: ZONE,
            scope: None,
            tags: None,
        },
        Deployment {
            case: "a scoped prevalidation of another domain, tagged",
            domain: OTHER_DOMAIN,
            zone: OTHER_ZONE,
            scope: Some(|| {
                json!({ "ExactDomain": "ENABLED", "Subdomains": "DISABLED",
                        "Wildcards": "DISABLED" })
            }),
            tags: Some(|| json!([{ "Key": "Owner", "Value": "platform" }])),
        },
    ];

    let router = emulator();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let endpoint = create_endpoint(&router, case).await;
        let stack = format!("acme-validation-{index}");
        let template = validation_template(
            &endpoint,
            row.domain,
            prevalidation(row.zone, row.scope.map(|scope| scope())),
            row.tags.map(|tags| tags()),
        );

        let settled = deployed(&router, case, &stack, &template).await;
        assert_eq!(
            stack_status(&settled),
            CREATE_COMPLETE,
            "case {case:?}: expected the stack to reach {CREATE_COMPLETE}, got {settled}"
        );

        // The identity the stack publishes is the one Certificate Manager minted — an ARN under
        // the endpoint's own — and both the resource and the output report it.
        let arn = physical_id(&router, case, &stack, VALIDATION).await;
        let expected_prefix = format!("{endpoint}/acme-domain-validation/");
        assert!(
            arn.starts_with(&expected_prefix),
            "case {case:?}: expected a validation ARN under {endpoint:?}, got {arn:?}"
        );
        assert_eq!(
            outputs_of(&settled).get("ValidationArn"),
            Some(&arn),
            "case {case:?}: expected the output to carry {arn:?}, got {settled}"
        );

        // ...and that service resolves it to the validation the template configured.
        let (status, answer) = acm(
            &router,
            "DescribeAcmeDomainValidation",
            &json!({ "AcmeDomainValidationArn": arn }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeAcmeDomainValidation must answer 200, got {status} {answer}"
        );
        let validation = &answer["AcmeDomainValidation"];
        assert_eq!(
            validation["AcmeEndpointArn"].as_str(),
            Some(endpoint.as_str()),
            "case {case:?}: expected the declared endpoint, got {answer}"
        );
        assert_eq!(
            validation["DomainName"].as_str(),
            Some(row.domain),
            "case {case:?}: expected the declared domain {:?}, got {answer}",
            row.domain
        );
        assert_eq!(
            validation["PrevalidationDetails"]["DnsPrevalidation"]["HostedZoneId"].as_str(),
            Some(row.zone),
            "case {case:?}: expected the declared hosted zone {:?}, got {answer}",
            row.zone
        );

        // Deleting the stack deletes it in the service that owns it. A deleted stack is read
        // back by its own id — "for deleted stacks, you must specify the unique stack ID".
        let stack_id = xml_text(&settled, "StackId")
            .unwrap_or_else(|| panic!("case {case:?}: no StackId in {settled}"));
        let (status, body) = call_in(
            &router,
            REGION,
            "DeleteStack",
            &[member("StackName", &stack)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteStack must answer 200, got {status} {body}"
        );
        let settled = settled_stack(case, &router, REGION, &stack_id).await;
        assert_eq!(
            stack_status(&settled),
            "DELETE_COMPLETE",
            "case {case:?}: expected the stack to reach DELETE_COMPLETE, got {settled}"
        );
        let (status, answer) = acm(
            &router,
            "DescribeAcmeDomainValidation",
            &json!({ "AcmeDomainValidationArn": arn }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the deleted validation to be gone, got {status} {answer}"
        );
    }
}

/// Plan `revision` over `stack` as an UPDATE change set and answer the described plan, once its
/// creation has settled.
async fn planned(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    change_set: &str,
    revision: &str,
) -> String {
    let (status, body) = call_in(
        router,
        REGION,
        "CreateChangeSet",
        &[
            member("StackName", stack),
            member("ChangeSetName", change_set),
            member("ChangeSetType", "UPDATE"),
            member("TemplateBody", revision),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateChangeSet must answer 200, got {status} {body}"
    );
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = call_in(
            router,
            REGION,
            "DescribeChangeSet",
            &[
                member("ChangeSetName", change_set),
                member("StackName", stack),
            ],
        )
        .await;
        let reported = xml_text(&body, "Status").unwrap_or_default();
        if status == 200 && (reported == CREATE_COMPLETE || reported == "FAILED") {
            assert_eq!(
                reported, CREATE_COMPLETE,
                "case {case:?}: the plan must be offered for execution, got {body}"
            );
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the plan to settle, last saw {status} {reported:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// One planned change as `DescribeChangeSet` reports it, flattened to what a client reviewing a
/// plan reads: the replacement verdict and the `(Target.Name, Target.RequiresRecreation)` pairs
/// of its `Properties` details.
fn planned_change(described: &str) -> (String, Vec<(String, String)>) {
    let change = xml_blocks(described, "ResourceChange")
        .into_iter()
        .next()
        .unwrap_or_default();
    let replacement = xml_text(&change, "Replacement").unwrap_or_default();
    let targets = xml_blocks(&change, "Details")
        .first()
        .map(|details| {
            xml_blocks(details, "member")
                .into_iter()
                .filter_map(|detail| {
                    if xml_text(&detail, "Attribute").as_deref() != Some("Properties") {
                        return None;
                    }
                    Some((xml_text(&detail, "Name")?, xml_text(&detail, "RequiresRecreation")?))
                })
                .collect()
        })
        .unwrap_or_default();
    (replacement, targets)
}

/// One row of the replacement table: the edit a revision makes, and the verdict the plan must
/// carry for it.
struct Planned {
    case: &'static str,
    /// The revision's template, given the endpoint the stack was created against and a second
    /// endpoint it may move to.
    revision: fn(&str, &str) -> String,
    replacement: &'static str,
    targets: &'static [(&'static str, &'static str)],
}

/// RULE 2: each row's plan carries the replacement verdict the type's own classification fixes.
#[tokio::test]
async fn a_revision_of_a_declared_domain_validation_plans_what_the_type_fixes() {
    let rows = [
        Planned {
            case: "another ACME endpoint: create-only, no call moves a validation",
            revision: |_endpoint, other| {
                validation_template(other, DOMAIN, prevalidation(ZONE, None), None)
            },
            replacement: "True",
            targets: &[("AcmeEndpointArn", "Always")],
        },
        Planned {
            case: "another domain name: create-only for the same reason",
            revision: |endpoint, _other| {
                validation_template(endpoint, OTHER_DOMAIN, prevalidation(ZONE, None), None)
            },
            replacement: "True",
            targets: &[("DomainName", "Always")],
        },
        Planned {
            case: "another hosted zone: the conditional value inside the prevalidation",
            revision: |endpoint, _other| {
                validation_template(endpoint, DOMAIN, prevalidation(OTHER_ZONE, None), None)
            },
            replacement: "Conditional",
            targets: &[("PrevalidationOptions", "Conditionally")],
        },
        Planned {
            case: "a domain scope beside the same hosted zone: the same property",
            revision: |endpoint, _other| {
                validation_template(
                    endpoint,
                    DOMAIN,
                    prevalidation(
                        ZONE,
                        Some(json!({ "ExactDomain": "ENABLED", "Subdomains": "ENABLED" })),
                    ),
                    None,
                )
            },
            replacement: "Conditional",
            targets: &[("PrevalidationOptions", "Conditionally")],
        },
        Planned {
            case: "the tag set alone, which that service's tagging calls apply in place",
            revision: |endpoint, _other| {
                validation_template(
                    endpoint,
                    DOMAIN,
                    prevalidation(ZONE, None),
                    Some(json!([{ "Key": "Owner", "Value": "platform" }])),
                )
            },
            replacement: "False",
            targets: &[("Tags", "Never")],
        },
    ];

    let router = emulator();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        // One endpoint per row, so no row's base stack asks Certificate Manager to validate a
        // domain another row's endpoint already validates (one endpoint authorizes one domain
        // through one validation), and a second one for the row that moves the validation.
        let endpoint = create_endpoint(&router, case).await;
        let other = create_endpoint(&router, case).await;
        let stack = format!("acme-validation-plan-{index}");
        let base = validation_template(&endpoint, DOMAIN, prevalidation(ZONE, None), None);
        let settled = deployed(&router, case, &stack, &base).await;
        assert_eq!(
            stack_status(&settled),
            CREATE_COMPLETE,
            "case {case:?}: the stack the plan is for must be created, got {settled}"
        );

        let revision = (row.revision)(&endpoint, &other);
        let described = planned(&router, case, &stack, &format!("plan-{index}"), &revision).await;
        let (replacement, targets) = planned_change(&described);
        assert_eq!(
            replacement, row.replacement,
            "case {case:?}: expected Replacement {:?}, got {replacement:?} in {described}",
            row.replacement
        );
        let expected: Vec<(String, String)> = row
            .targets
            .iter()
            .map(|(name, recreation)| ((*name).to_string(), (*recreation).to_string()))
            .collect();
        assert_eq!(
            targets, expected,
            "case {case:?}: expected the property targets {expected:?}, got {targets:?} in \
             {described}"
        );
    }
}

/// How the endpoint a declaration names came to exist, which is what the existence-check table
/// spans.
enum Existing {
    /// Another stack of this Region manages it.
    AnotherStack,
    /// A client created it through Certificate Manager's own API.
    AClient,
    /// Nothing holds it: the ARN is well formed and names no endpoint.
    Nothing,
}

/// RULE 3: a declaration naming an endpoint that already exists is refused before anything is
/// created, and one naming an identifier nothing holds deploys under the identity that service
/// mints.
#[tokio::test]
async fn a_stack_naming_an_acme_endpoint_that_exists_is_refused_before_anything_is_created() {
    let rows = [
        (
            "an endpoint another stack of this Region manages",
            Existing::AnotherStack,
        ),
        (
            "an endpoint a client created through that service",
            Existing::AClient,
        ),
        ("an identifier no endpoint answers to", Existing::Nothing),
    ];

    let router = emulator();
    for (index, (case, existing)) in rows.iter().enumerate() {
        let named = match existing {
            Existing::AnotherStack => {
                let owner = format!("acme-endpoint-owner-{index}");
                let settled =
                    deployed(&router, case, &owner, &endpoint_template(None, None)).await;
                assert_eq!(
                    stack_status(&settled),
                    CREATE_COMPLETE,
                    "case {case:?}: the stack that owns the endpoint must be created, got \
                     {settled}"
                );
                physical_id(&router, case, &owner, ENDPOINT).await
            }
            Existing::AClient => create_endpoint(&router, case).await,
            Existing::Nothing => format!(
                "arn:aws:acm:{REGION}:000000000000:acme-endpoint/\
                 11111111-2222-3333-4444-555555555555"
            ),
        };
        let held = endpoints_held(&router, case).await;

        let stack = format!("acme-endpoint-named-{index}");
        let settled = deployed(
            &router,
            case,
            &stack,
            &endpoint_template(Some(&named), None),
        )
        .await;

        if matches!(existing, Existing::Nothing) {
            // Nothing holds the identifier, so there is no collision to report: the endpoint is
            // created under the identity Certificate Manager mints, which is not the value the
            // declaration stated — no member of `CreateAcmeEndpoint` carries one.
            assert_eq!(
                stack_status(&settled),
                CREATE_COMPLETE,
                "case {case:?}: expected the stack to deploy, got {settled}"
            );
            let created = physical_id(&router, case, &stack, ENDPOINT).await;
            assert_ne!(
                created, named,
                "case {case:?}: expected the identity that service minted, got the declared one"
            );
            assert_eq!(
                endpoints_held(&router, case).await,
                held + 1,
                "case {case:?}: expected exactly one endpoint to be created"
            );
            continue;
        }

        assert_eq!(
            stack_status(&settled),
            ROLLBACK_COMPLETE,
            "case {case:?}: expected the stack to end {ROLLBACK_COMPLETE}, got {settled}"
        );
        assert_eq!(
            endpoints_held(&router, case).await,
            held,
            "case {case:?}: expected no second endpoint to be created"
        );

        // The operation's events carry the name-conflict validation result, at the path the
        // resource is declared at, with the already-exists sentence over the declared
        // identifier.
        let (status, events) = call_in(
            &router,
            REGION,
            "DescribeEvents",
            &[member("StackName", &stack)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeEvents must answer 200, got {status} {events}"
        );
        let conflict = xml_blocks(&events, "member")
            .into_iter()
            .find(|event| {
                xml_text(event, "ValidationName").as_deref() == Some(NAME_CONFLICT_VALIDATION)
            })
            .unwrap_or_else(|| {
                panic!("case {case:?}: no {NAME_CONFLICT_VALIDATION} event in {events}")
            });
        let reported = |member: &str| xml_text(&conflict, member).unwrap_or_default();
        assert_eq!(
            (
                reported("LogicalResourceId"),
                reported("ValidationStatus"),
                reported("ValidationFailureMode"),
                reported("ValidationPath"),
                reported("ValidationStatusReason"),
            ),
            (
                ENDPOINT.to_string(),
                VALIDATION_FAILED.to_string(),
                VALIDATION_FAILURE_MODE.to_string(),
                format!("/Resources/{ENDPOINT}"),
                format!(
                    "Resource of type 'AWS::CertificateManager::AcmeEndpoint' with identifier \
                     '{named}' already exists."
                ),
            ),
            "case {case:?}: unexpected validation result in {events}"
        );
    }
}

/// The `EndpointUrl` Certificate Manager reports for `arn` to a client that reached `host`,
/// through the read `operation` names.
async fn published_url(
    router: &MultiServiceRouter,
    case: &str,
    host: &str,
    operation: &str,
    arn: &str,
) -> String {
    let addressed = operation == "DescribeAcmeEndpoint";
    let body = if addressed {
        json!({ "AcmeEndpointArn": arn })
    } else {
        json!({})
    };
    let (status, answer) = acm_at(router, host, operation, &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must answer 200, got {status} {answer}"
    );
    if addressed {
        return answer["AcmeEndpoint"]["EndpointUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no EndpointUrl in {answer}"))
            .to_string();
    }
    answer["AcmeEndpoints"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .find(|summary| summary["AcmeEndpointArn"].as_str() == Some(arn))
        .and_then(|summary| summary["EndpointUrl"].as_str())
        .unwrap_or_else(|| panic!("case {case:?}: no summary for {arn} in {answer}"))
        .to_string()
}

/// RULE 4: the `EndpointUrl` a stack publishes is the address Certificate Manager serves the
/// endpoint at for the caller being answered, never the URL the template stated.
#[tokio::test]
async fn a_stack_publishes_the_endpoint_url_that_service_serves() {
    // (the case, the URL the template states, whether the client reached THIS emulator) — the
    // rows span the URL a declaration may carry, including none at all, and both kinds of
    // caller: one that reached this emulator's own endpoint and one that resolves AWS's own
    // hostnames, which that service publishes different addresses to.
    let rows = [
        (
            "a templated URL, a client on this emulator's endpoint",
            Some("https://acme.example.com/directory"),
            true,
        ),
        (
            "another templated URL, the same client",
            Some("https://acme.invalid/some/other/path"),
            true,
        ),
        (
            "a templated URL, a client that resolves AWS's own hostnames",
            Some("https://acme.example.com/directory"),
            false,
        ),
        (
            "no URL stated at all, a client on this emulator's endpoint",
            None,
            true,
        ),
    ];

    let router = emulator();
    for (index, (case, templated, reached_the_emulator)) in rows.iter().enumerate() {
        let (cloudformation_host, acm_host) = if *reached_the_emulator {
            (EMULATOR_ENDPOINT.to_string(), EMULATOR_ENDPOINT.to_string())
        } else {
            (
                format!("cloudformation.{REGION}.amazonaws.com"),
                format!("{ACM}.{REGION}.amazonaws.com"),
            )
        };
        let stack = format!("acme-endpoint-url-{index}");
        let settled = deployed_at(
            &router,
            case,
            &cloudformation_host,
            &stack,
            &endpoint_template(None, *templated),
        )
        .await;
        assert_eq!(
            stack_status(&settled),
            CREATE_COMPLETE,
            "case {case:?}: expected the stack to deploy, got {settled}"
        );

        let outputs = outputs_of(&settled);
        let published = outputs
            .get("EndpointUrl")
            .unwrap_or_else(|| panic!("case {case:?}: no EndpointUrl output in {settled}"))
            .clone();
        let arn = outputs
            .get("EndpointArn")
            .unwrap_or_else(|| panic!("case {case:?}: no EndpointArn output in {settled}"))
            .clone();

        if let Some(templated) = templated {
            assert_ne!(
                published, *templated,
                "case {case:?}: expected the address that service serves, got the templated URL"
            );
        }
        for operation in ["DescribeAcmeEndpoint", "ListAcmeEndpoints"] {
            let reported = published_url(&router, case, &acm_host, operation, &arn).await;
            assert_eq!(
                published, reported,
                "case {case:?}: expected the stack's output to be the URL {operation} reports \
                 to this caller, got {published:?} against {reported:?}"
            );
        }
    }
}
