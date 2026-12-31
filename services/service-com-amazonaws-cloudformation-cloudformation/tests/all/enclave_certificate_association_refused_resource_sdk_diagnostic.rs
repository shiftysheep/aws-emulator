// SPDX-License-Identifier: CC0-1.0

//! What an `AWS::EC2::EnclaveCertificateIamRoleAssociation` Amazon EC2 refused reports on its
//! `CREATE_FAILED` event, end to end over the awsQuery wire.
//!
//! RULE under test: **the diagnostic a resource provider appends to a refused call's message is
//! the one the SDK CLIENT THAT PROVIDER HOLDS words, not one its service's other providers word
//! — and the client this type's provider holds words `(Service: <service>, Status Code:
//! <status>, Request ID: <id>) (SDK Attempt Count: <n>)`, naming neither the error code nor a
//! proxy, whichever call of the association was refused and whatever that service answered it
//! with. The `HandlerErrorCode` beside it is the class the refusal falls in for the resource
//! THIS handler manages: the access itself, so a refusal naming the ACM certificate the
//! declaration merely REFERENCES is reported as `InvalidRequest` rather than as a resource that
//! vanished.**
//!
//! Why it matters: the failure reason of a rolled-back stack is how a client or a CI gate finds
//! out why a deployment failed, and the `HandlerErrorCode` is the machine-readable
//! classification it branches on — a reason carrying field names and separators the provider's
//! SDK never writes does not match reason-keyed tooling, and a missing-resource class tells
//! automation that something vanished where the declaration is what has to be repaired.
//!
//! The rows differ along what the rule generalises over: WHICH member of the declared pair the
//! refusal is about (the certificate, the role), the CLASS of refusal that service answers
//! about it (a certificate nobody issued, a value that is no ACM certificate ARN, a value that
//! is no IAM role ARN) and the form of the identifier in the ARN — the certificate id form
//! among them, since the recorded one is a uuid of one run.
//!
//! Amazon EC2 resolves the declared certificate against the service that OWNS it, so
//! Certificate Manager is mounted here beside EC2: with no certificate imported, a well-formed
//! certificate ARN is one that service really holds nothing under.

use std::sync::Arc;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    assert_sdk_diagnostic_with_attempts, create_stack, failed_resource_reason, quoted_and_class,
    REGION,
};

/// The SDK's own name for Amazon EC2, as the exception its SDK raises states it.
const EC2_SERVICE: &str = "Ec2";

/// The HTTP status Amazon EC2 answers a refused request with: `ec2Query` carries every
/// client-side refusal at 400.
const REFUSED_STATUS: u16 = 400;

/// The status a resource its provider could not create records.
const CREATE_FAILED: &str = "CREATE_FAILED";

/// The `HandlerErrorCode` class every row falls in: a refusal of the REQUEST the handler was
/// given, which is one of the model's own `HandlerErrorCode` values.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The fields the diagnostic of THIS provider's SDK does not carry — the two the legacy
/// rendering states — asserted as absent so the shape cannot drift back to it.
const FOREIGN_FIELDS: &[&str] = &["Error Code:", "Proxy:"];

/// The logical id every template below declares the association under.
const ACCESS: &str = "Access";

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// One refusal row: the pair a stack declares, and what the failed resource must report.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The `CertificateArn` the declaration states, `{region}` replaced by the Region the stack
    /// deploys in and `{account}` by the account — so a row states the ARN FORM rather than a
    /// value of one run.
    certificate_arn: &'static str,
    /// The `RoleArn` the declaration states, interpolated the same way.
    role_arn: &'static str,
    /// The whole of the sentence Amazon EC2 words that class of refusal with, which carries no
    /// part of the request.
    sentence: &'static str,
}

const ROWS: &[Row] = &[
    // The certificate half: an ARN of exactly the form ACM issues one under, naming a
    // certificate that service holds nothing under. The certificate is another service's
    // resource, which the declaration merely references.
    Row {
        case: "a well-formed certificate ARN naming no certificate",
        stack: "enclave-diag-unknown-certificate",
        certificate_arn: "arn:aws:acm:{region}:{account}:certificate/\
                          3f0d9c1a-8b47-4e62-9a05-71cd2e84b613",
        role_arn: "arn:aws:iam::{account}:role/enclave-app",
        sentence: "CertificateArnNotFound",
    },
    // The same refusal about a certificate id of another FORM: what is reported is about the
    // certificate not being there, not about one run's uuid.
    Row {
        case: "another certificate id form naming no certificate",
        stack: "enclave-diag-unknown-certificate-other-id",
        certificate_arn: "arn:aws:acm:{region}:{account}:certificate/enclave-certificate-1",
        role_arn: "arn:aws:iam::{account}:role/with/a/path/enclave-app",
        sentence: "CertificateArnNotFound",
    },
    // A different CLASS of refusal about the same member: a value that is no ACM certificate ARN
    // at all, which that service refuses on the VALUE without resolving anything.
    Row {
        case: "a CertificateArn that is no ACM certificate ARN",
        stack: "enclave-diag-malformed-certificate",
        certificate_arn: "arn:aws:acm:{region}:{account}:key/\
                          3f0d9c1a-8b47-4e62-9a05-71cd2e84b613",
        role_arn: "arn:aws:iam::{account}:role/enclave-app",
        sentence: "The request must contain a valid certificate arn",
    },
    // And the ROLE half of the pair: a value that is no IAM role ARN, which that service says so
    // about rather than about the certificate.
    Row {
        case: "a RoleArn that is no IAM role ARN",
        stack: "enclave-diag-malformed-role",
        certificate_arn: "arn:aws:acm:{region}:{account}:certificate/\
                          3f0d9c1a-8b47-4e62-9a05-71cd2e84b613",
        role_arn: "arn:aws:iam::{account}:user/enclave-app",
        sentence: "The request must contain a valid role arn",
    },
];

/// CloudFormation, which deploys, Amazon EC2, which OWNS the association and judges the pair,
/// and Certificate Manager, which holds the certificate EC2 resolves — on ONE engine, exactly as
/// `core/router/src/lib.rs` mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_acm_certificatemanager::EmulatedService::new(engine),
    );
    router
}

/// The pair one row declares, with the Region and the account read into it.
fn declared_pair(row: &Row) -> (String, String) {
    let fill = |form: &str| {
        form.replace("{region}", REGION)
            .replace("{account}", ACCOUNT)
    };
    (fill(row.certificate_arn), fill(row.role_arn))
}

/// Deploy one row's stack and answer the quoted provider message and the class its failed
/// resource reports.
async fn refusal_of(router: &MultiServiceRouter, row: &Row, stack: &str) -> (String, String) {
    let (certificate_arn, role_arn) = declared_pair(row);
    let template = json!({
        "Resources": {
            ACCESS: {
                "Type": "AWS::EC2::EnclaveCertificateIamRoleAssociation",
                "Properties": {
                    "CertificateArn": certificate_arn,
                    "RoleArn": role_arn,
                },
            }
        }
    })
    .to_string();
    let (status, created) = create_stack(router, stack, &template, &[]).await;
    assert_eq!(
        status, 200,
        "case {:?}: CreateStack must answer 200, got {status} {created}",
        row.case
    );
    let reason =
        failed_resource_reason(row.case, router, REGION, stack, ACCESS, CREATE_FAILED).await;
    quoted_and_class(row.case, &reason)
}

#[tokio::test]
async fn an_association_amazon_ec2_refused_reports_its_providers_own_sdk_diagnostic() {
    for row in ROWS {
        let router = emulator();
        let (quoted, class) = refusal_of(&router, row, row.stack).await;
        assert!(
            quoted.starts_with(row.sentence),
            "case {:?}: expected the owning service's own sentence {:?} ahead of the diagnostic, \
             got {quoted:?}",
            row.case,
            row.sentence
        );
        assert_sdk_diagnostic_with_attempts(row.case, &quoted, EC2_SERVICE, REFUSED_STATUS);
        for field in FOREIGN_FIELDS {
            assert!(
                !quoted.contains(field),
                "case {:?}: expected no {field:?} field in this provider's diagnostic, got \
                 {quoted:?}",
                row.case
            );
        }
        assert_eq!(
            class, INVALID_REQUEST,
            "case {:?}: expected the {INVALID_REQUEST} class for a refusal of the request the \
             handler was given, got {class:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn the_diagnostic_states_each_refused_calls_own_request_id() {
    // The id in the diagnostic identifies the CALL, so two deployments refused the same way
    // state two different ids: an id frozen into the wording would identify nothing.
    let row = &ROWS[0];
    let case = "two stacks declaring the same certificate nobody issued";
    let router = emulator();
    let mut ids = Vec::new();
    for stack in ["enclave-diag-ids-first", "enclave-diag-ids-second"] {
        let (quoted, _) = refusal_of(&router, row, stack).await;
        let opens = format!(" (Service: {EC2_SERVICE}, Status Code: {REFUSED_STATUS}, Request ID: ");
        let stated = quoted
            .rsplit_once(&opens)
            .and_then(|(_, tail)| tail.split_once(')'))
            .map(|(request_id, _)| request_id.to_string())
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the call's own id in the diagnostic, got {quoted:?}")
            });
        ids.push(stated);
    }
    assert_ne!(
        ids[0], ids[1],
        "case {case:?}: expected each refused call's own Request ID, got {ids:?}"
    );
}
