// SPDX-License-Identifier: CC0-1.0

//! Which Region ECR Public performs which action in, driven end to end over the wire.
//!
//! The rule under test has three parts. First, AWS performs this API's actions where it
//! publishes a front door of it (`state::ENDPOINT_REGIONS`): a request whose SigV4 credential
//! scope names a Region publishing none never reached ECR Public there at all, so every
//! operation is answered with the service-common `UnsupportedCommandException` (HTTP 400)
//! naming the operation the caller invoked and the Region such a caller is directed to.
//! Second, the account-global control action — the registry-catalog write that rebrands the
//! account's single public registry for the whole gallery
//! (`state::REGION_SCOPED_OPERATIONS`) — is performed at the PRIMARY front door alone
//! (`state::API_REGION`), so a caller that reached this API at its other published front door
//! is refused that one action while every other action is served there. Third, that refusal
//! comes BEFORE the registry, the repository, the upload or anything else the request names is
//! resolved, so the body is the same whether or not what the request names exists, and nothing
//! is created, read or changed by a call so refused.
//!
//! `UnsupportedCommandException` ("The action isn't supported in this Region", client,
//! httpError 400) is declared service-wide rather than per operation —
//! `smithy_query(query="digest")` reports it under `common_errors`, so the model allows any
//! of the 23 operations to be refused for a Region and fixes which Region performs which
//! action nowhere; what the service does is what this suite pins.
//!
//! The tables below span the class the rule generalises over: EVERY implemented operation
//! (a registry read and write, a repository create, read and delete, both policy legs, both
//! catalog legs, the tag read, the push, and all three layer-upload legs) crossed with both
//! Regions this API publishes a front door in and Regions from several further partitions
//! that publish none, each in three letter cases; and, for the precedence half, a part upload
//! whose own checks would answer three different ways in a Region that performs it.

use serde_json::{json, Value};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::{
    performed_only_in_the_api_region, performs_in_region, serves_region, unsupported_for_region,
    API_REGION, ENDPOINT_REGIONS,
};

use crate::repository_image_lifecycle::{call_signed_for, ok, service, ARN_PREFIX};

/// Regions no ECR Public endpoint is published in, one per shape an AWS Region name takes
/// (another `us-` Region, Europe, Asia Pacific, and the China and GovCloud partitions).
pub(crate) const UNSERVED_REGIONS: &[&str] = &[
    "us-east-2",
    "eu-west-1",
    "ap-southeast-2",
    "cn-north-1",
    "us-gov-west-1",
];

/// One Region name in the three letter cases it can arrive in: a Region name is
/// case-insensitive, so all of them name the same Region.
pub(crate) fn region_spellings(region: &str) -> Vec<String> {
    let mut capitalized = region.to_string();
    capitalized[..1].make_ascii_uppercase();
    vec![region.to_string(), region.to_uppercase(), capitalized]
}

/// Every Region a caller can sign for in these tables: the Regions ECR Public publishes a
/// front door in, plus Regions that publish none.
pub(crate) fn every_region() -> Vec<&'static str> {
    ENDPOINT_REGIONS
        .iter()
        .copied()
        .chain(UNSERVED_REGIONS.iter().copied())
        .collect()
}

/// The same set in every letter case a Region name can arrive in.
pub(crate) fn every_region_spelling() -> Vec<String> {
    every_region().into_iter().flat_map(region_spellings).collect()
}

/// Every Region that performs NONE of this API's actions, in every letter case: the Regions
/// this API publishes no front door in, which a caller never reached it at.
pub(crate) fn refused_region_spellings() -> Vec<String> {
    every_region()
        .into_iter()
        .filter(|region| !serves_region(region))
        .flat_map(region_spellings)
        .collect()
}

/// Every Region this API publishes a front door in, in every letter case: the Regions whose
/// callers are served its actions.
pub(crate) fn served_region_spellings() -> Vec<String> {
    every_region()
        .into_iter()
        .filter(|region| serves_region(region))
        .flat_map(region_spellings)
        .collect()
}

/// The account-global write, the one action performed at the primary front door alone, which
/// the sibling catalog suites pin the Region of by name.
pub(crate) const REGION_SCOPED_OPERATION: &str = "PutRegistryCatalogData";

/// The refusal message a call signed for a Region that does not perform it is answered
/// with: fixed wording whose variable parts are the operation the caller invoked and the
/// Region this instance performs that call in.
pub(crate) fn expected_refusal_message(operation: &str, serving_region: &str) -> String {
    format!("{operation} command is only supported in {serving_region}.")
}

/// An `uploadId` with the layout the model gives `UploadId`
/// (`^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$`) that
/// this registry never minted.
const UPLOAD_ID: &str = "0123abcd-4567-89ef-0123-456789abcdef";

/// A `sha256:<hex>` digest in the form the model's `LayerDigest` declares.
fn a_layer_digest() -> String {
    format!("sha256:{}", "1".repeat(64))
}

/// The `displayName` the account-singleton catalog reports, or `None` when it carries none.
fn stored_display_name(body: &Value) -> Option<String> {
    body["registryCatalogData"]["displayName"]
        .as_str()
        .map(ToString::to_string)
}

/// Every IMPLEMENTED operation, with a request body that satisfies its modelled
/// constraints, so the boundary validator passes it and the handler's own answer is what
/// comes back. The repository and upload the bodies name exist nowhere: each operation's own
/// checks are what must answer wherever the action is performed, never a Region refusal.
fn operations() -> Vec<(&'static str, Value)> {
    vec![
        (
            "BatchCheckLayerAvailability",
            json!({"repositoryName": "gate-probe", "layerDigests": [a_layer_digest()]}),
        ),
        (
            "BatchDeleteImage",
            json!({"repositoryName": "gate-probe", "imageIds": [{"imageTag": "v1"}]}),
        ),
        (
            "CompleteLayerUpload",
            json!({
                "repositoryName": "gate-probe",
                "uploadId": UPLOAD_ID,
                "layerDigests": [a_layer_digest()],
            }),
        ),
        ("CreateRepository", json!({"repositoryName": "gate-created"})),
        ("DeleteRepository", json!({"repositoryName": "gate-probe"})),
        (
            "DeleteRepositoryPolicy",
            json!({"repositoryName": "gate-probe"}),
        ),
        ("DescribeImages", json!({"repositoryName": "gate-probe"})),
        ("DescribeImageTags", json!({"repositoryName": "gate-probe"})),
        ("DescribeRegistries", json!({})),
        ("DescribeRepositories", json!({})),
        ("GetAuthorizationToken", json!({})),
        ("GetRegistryCatalogData", json!({})),
        (
            "GetRepositoryCatalogData",
            json!({"repositoryName": "gate-probe"}),
        ),
        (
            "GetRepositoryPolicy",
            json!({"repositoryName": "gate-probe"}),
        ),
        (
            "InitiateLayerUpload",
            json!({"repositoryName": "gate-probe"}),
        ),
        (
            "ListTagsForResource",
            json!({"resourceArn": format!("{ARN_PREFIX}gate-probe")}),
        ),
        (
            "PutImage",
            json!({"repositoryName": "gate-probe", "imageManifest": "{\"schemaVersion\":2}"}),
        ),
        (
            REGION_SCOPED_OPERATION,
            json!({"displayName": "written from this endpoint"}),
        ),
        (
            "PutRepositoryCatalogData",
            json!({"repositoryName": "gate-probe", "catalogData": {"description": "d"}}),
        ),
        (
            "SetRepositoryPolicy",
            json!({"repositoryName": "gate-probe", "policyText": "{}"}),
        ),
        (
            "UploadLayerPart",
            json!({
                "repositoryName": "gate-probe",
                "uploadId": UPLOAD_ID,
                "partFirstByte": 0,
                "partLastByte": 0,
                // awsJson1_1 carries a blob as base64 of its bytes.
                "layerPartBlob": aws_smithy_types::base64::encode([7u8]),
            }),
        ),
    ]
}

#[tokio::test]
async fn every_operation_is_served_from_every_region_that_performs_it() {
    let router = service();

    // "Served" is the claim under test, not "succeeds": a body naming a repository that
    // does not exist is refused by the operation's own checks, which is a DIFFERENT error
    // from the Region one. Every Region this API publishes a front door in is driven here,
    // in every letter case, because a Region name is compared without ASCII case — and the
    // one action performed at the primary front door alone is driven from there.
    for region in served_region_spellings() {
        let region = region.as_str();
        for (operation, body) in operations() {
            if !performs_in_region(region, operation) {
                continue;
            }
            let case = format!("{operation} signed for {region}");
            let (status, parsed) = call_signed_for(&router, operation, body, region).await;
            let wire_type = parsed["__type"].as_str().unwrap_or_default().to_string();
            assert!(
                !wire_type.contains("UnsupportedCommandException"),
                "case {case:?}: a Region that performs this action refuses none of it, got \
                 {status} with {parsed}"
            );
            assert!(
                status == 200 || status == 400,
                "case {case:?}: expected the operation's own answer (200 or a modelled \
                 400), got {status} with {parsed}"
            );
        }
    }
}

#[tokio::test]
async fn every_operation_is_refused_for_every_region_that_publishes_no_front_door() {
    let router = service();

    // Every implemented operation, from every Region this API publishes no front door in,
    // in every letter case: each one is refused with the service-common Region error naming
    // ITSELF and the Region a caller is directed to.
    //
    // The bodies name a repository and an upload that exist nowhere, which is the point: an
    // operation that consulted its own state first would answer the repository- or
    // upload-level refusal instead, and a client would read "create the repository" where
    // AWS says "you are calling the wrong Region".
    for region in refused_region_spellings() {
        let region = region.as_str();
        for (operation, body) in operations() {
            let case = format!("{operation} signed for {region}");
            let (status, parsed) = call_signed_for(&router, operation, body, region).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the modelled Region refusal's 400, got {status} \
                 with {parsed}"
            );
            let wire_type = parsed["__type"].as_str().unwrap_or_default().to_string();
            assert!(
                wire_type.ends_with("UnsupportedCommandException"),
                "case {case:?}: expected UnsupportedCommandException, got {wire_type:?} \
                 with {parsed}"
            );
            let expected = expected_refusal_message(operation, API_REGION);
            let message = parsed["message"].as_str().unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    // Nothing the refused calls asked for happened: the create they carried made no
    // repository, read back from the Region that performs every action.
    let listed = ok(
        &router,
        "DescribeRepositories",
        json!({}),
        "after the refusals",
    )
    .await;
    let names: Vec<String> = listed["repositories"]
        .as_array()
        .map(|repositories| {
            repositories
                .iter()
                .map(|repository| {
                    repository["repositoryName"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default();
    assert!(
        names.is_empty(),
        "case \"after the refusals\": a call refused for its Region creates nothing, got \
         {names:?}"
    );
}

#[tokio::test]
async fn the_account_global_write_is_refused_at_the_other_front_door_and_changes_nothing() {
    let router = service();

    // The value a refused write must leave in place, written at the front door that
    // performs the action.
    let control = "the name the refused writes must not replace";
    ok(
        &router,
        REGION_SCOPED_OPERATION,
        json!({"displayName": control}),
        "the control write",
    )
    .await;

    // Every Region this API publishes a front door in that is NOT the primary one, in every
    // letter case: the account-global write is refused there while every other action is
    // served, and the stored name survives the refusal.
    for region in served_region_spellings()
        .into_iter()
        .filter(|region| !region.eq_ignore_ascii_case(API_REGION))
    {
        let region = region.as_str();
        let case = format!("{REGION_SCOPED_OPERATION} signed for {region}");
        let (status, parsed) = call_signed_for(
            &router,
            REGION_SCOPED_OPERATION,
            json!({"displayName": format!("should not apply from {region}")}),
            region,
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the modelled Region refusal's 400, got {status} with \
             {parsed}"
        );
        let wire_type = parsed["__type"].as_str().unwrap_or_default().to_string();
        assert!(
            wire_type.ends_with("UnsupportedCommandException"),
            "case {case:?}: expected UnsupportedCommandException, got {wire_type:?} with \
             {parsed}"
        );
        let expected = expected_refusal_message(REGION_SCOPED_OPERATION, API_REGION);
        let message = parsed["message"].as_str().unwrap_or_default();
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );

        // The companion read IS performed at this front door, which is what separates this
        // refusal from one of the Region as a whole — and it reports the control value, so
        // the refused write was pre-mutation.
        let (status, read) =
            call_signed_for(&router, "GetRegistryCatalogData", json!({}), region).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the companion read is performed at this front door, got \
             {status} with {read}"
        );
        assert_eq!(
            stored_display_name(&read).as_deref(),
            Some(control),
            "case {case:?}: a refused write must leave the stored name alone, got {read}"
        );
    }
}

#[tokio::test]
async fn the_decision_function_follows_the_front_doors_and_the_scoped_action() {
    // The decision function the Region admission calls, over every Region a caller can sign
    // for, in every letter case, crossed with the account-global control action and with
    // actions performed at either front door.
    for reached_as in every_region_spelling() {
        let reached_as = reached_as.as_str();
        let published = ENDPOINT_REGIONS
            .iter()
            .any(|region| region.eq_ignore_ascii_case(reached_as));
        let primary = reached_as.eq_ignore_ascii_case(API_REGION);
        let case = format!("signed for {reached_as}");

        let served = serves_region(reached_as);
        assert_eq!(
            served, published,
            "case {case:?}: expected served={published}, got {served}"
        );

        // The refusal's wording is built from the operation the caller named and the
        // Region that performs it — so it is asserted over several operation names as
        // well as every Region.
        for operation in [
            REGION_SCOPED_OPERATION,
            "GetRegistryCatalogData",
            "CreateRepository",
            "UploadLayerPart",
            "GetAuthorizationToken",
        ] {
            let case = format!("{case}, calling {operation}");
            let scoped = performed_only_in_the_api_region(operation);
            assert_eq!(
                scoped,
                operation == REGION_SCOPED_OPERATION,
                "case {case:?}: only the account-global write is performed at the primary \
                 front door alone, got scoped={scoped}"
            );
            let performed = published && (!scoped || primary);
            let performs = performs_in_region(reached_as, operation);
            assert_eq!(
                performs, performed,
                "case {case:?}: expected performed={performed}, got {performs}"
            );
            let refusal = unsupported_for_region(reached_as, operation);
            assert_eq!(
                refusal.is_none(),
                performed,
                "case {case:?}: expected refused={}, got {refusal:?}",
                !performed
            );
            if let Some(refusal) = refusal {
                let expected = expected_refusal_message(operation, API_REGION);
                assert_eq!(
                    refusal.message.as_deref(),
                    Some(expected.as_str()),
                    "case {case:?}: expected {expected:?}, got {:?}",
                    refusal.message
                );
            }
        }
    }
}

#[tokio::test]
async fn a_request_that_names_no_region_has_nothing_to_be_refused_for() {
    // The Region a call carries lives in its SigV4 credential scope and nowhere else, so
    // the rule is stated over that header. This service speaks awsJson1_1, whose requests
    // route by the scope's service field (`emulator_server::resolve_route_key`), so a
    // request carrying no scope never reaches a handler over the wire — the rule is
    // asserted here against the check the Region admission calls.
    //
    // (case, the `Authorization` header to send, whether the account-global write is
    // refused, whether a part upload is refused)
    let rows: Vec<(&str, Option<&str>, bool, bool)> = vec![
        ("no Authorization header at all", None, false, false),
        (
            "a credential scope for the primary front door of this API",
            Some(
                "AWS4-HMAC-SHA256 Credential=AKID/20260101/us-east-1/ecr-public/aws4_request, \
                 SignedHeaders=host, Signature=00",
            ),
            false,
            false,
        ),
        (
            "a credential scope for the other front door this API publishes",
            Some(
                "AWS4-HMAC-SHA256 Credential=AKID/20260101/us-west-2/ecr-public/aws4_request, \
                 SignedHeaders=host, Signature=00",
            ),
            true,
            false,
        ),
        (
            "a credential scope for a Region this API publishes no front door in",
            Some(
                "AWS4-HMAC-SHA256 Credential=AKID/20260101/eu-central-1/ecr-public/aws4_request, \
                 SignedHeaders=host, Signature=00",
            ),
            true,
            true,
        ),
        (
            "an Authorization header that is not SigV4",
            Some("Basic dXNlcjpwYXNz"),
            false,
            false,
        ),
        (
            "a SigV4 header whose credential scope has too few fields",
            Some("AWS4-HMAC-SHA256 Credential=AKID/20260101/eu-central-1, Signature=00"),
            false,
            false,
        ),
    ];

    // The gate is asserted over two operations, because the rule splits them: the
    // account-global write, performed at the primary front door alone, and a layer-part
    // upload, performed at either.
    for (case, authorization, write_refused, upload_refused) in rows {
        let mut builder = http::Request::builder().method("POST").uri("/");
        if let Some(authorization) = authorization {
            builder = builder.header("authorization", authorization);
        }
        let parts = builder
            .body(())
            .expect("a well-formed request")
            .into_parts()
            .0;
        for (operation, refused) in [
            (REGION_SCOPED_OPERATION, write_refused),
            ("UploadLayerPart", upload_refused),
        ] {
            let case = format!("{case}, calling {operation}");
            let refusal = service_com_amazonaws_ecrpublic_spencerfrontendservice::state::unsupported_in_region(
                &parts,
                operation,
            );
            assert_eq!(
                refusal.is_some(),
                refused,
                "case {case:?}: a request that names no Region has nothing to be refused \
                 for, and one naming a Region that does not perform the action is refused, \
                 got {refusal:?}"
            );
            if let Some(refusal) = refusal {
                let expected = expected_refusal_message(operation, API_REGION);
                assert_eq!(
                    refusal.message.as_deref(),
                    Some(expected.as_str()),
                    "case {case:?}: expected {expected:?}, got {:?}",
                    refusal.message
                );
            }
        }
    }
}

#[tokio::test]
async fn a_repository_created_at_either_front_door_belongs_to_the_one_registry() {
    let router = service();
    let case = "repositories created from every spelling of every Region that performs the create";

    // A repository create is performed at either front door this API publishes, and a Region
    // name is case-insensitive, so every spelling of either Region creates a repository in
    // the single registry this emulator serves.
    let mut expected_names: Vec<String> = Vec::new();
    for (index, region) in served_region_spellings().into_iter().enumerate() {
        let name = format!("made-in-spelling-{index}");
        let (status, created) = call_signed_for(
            &router,
            "CreateRepository",
            json!({"repositoryName": name}),
            &region,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a create signed for {region} is served, got {status} with {created}"
        );
        expected_names.push(name);
    }
    expected_names.sort();

    let listed = ok(&router, "DescribeRepositories", json!({}), case).await;
    let mut names: Vec<String> = listed["repositories"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a repositories array, got {listed}"))
        .iter()
        .map(|repository| {
            repository["repositoryName"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    names.sort();
    assert_eq!(
        names, expected_names,
        "case {case:?}: every repository created at either front door exists, got {names:?}"
    );
}

#[tokio::test]
async fn a_refusal_for_the_region_precedes_the_registry_and_repository_answers() {
    let router = service();
    let repository = "gate-probe";
    ok(
        &router,
        "CreateRepository",
        json!({"repositoryName": repository}),
        "a repository to upload into",
    )
    .await;
    let opened = ok(
        &router,
        "InitiateLayerUpload",
        json!({"repositoryName": repository}),
        "an upload to append parts to",
    )
    .await;
    let upload_id = opened["uploadId"]
        .as_str()
        .unwrap_or_else(|| panic!("an opened upload carries an uploadId, got {opened}"))
        .to_string();

    // What a part upload is answered from an unpublished Region, whatever the registry
    // holds: the rows differ along exactly what the handler's own checks would answer in a
    // Region that performs the action — an accepted part, a repository this registry does
    // not hold, and a registry alias no registry owns. All three are refused for the Region
    // instead, so the body never reveals whether the repository or the registry is there.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a part that would be accepted",
            json!({
                "repositoryName": repository,
                "uploadId": upload_id,
                "partFirstByte": 0,
                "partLastByte": 0,
                "layerPartBlob": aws_smithy_types::base64::encode([7u8]),
            }),
        ),
        (
            "a repository this registry does not hold",
            json!({
                "repositoryName": "gate-absent",
                "uploadId": upload_id,
                "partFirstByte": 0,
                "partLastByte": 0,
                "layerPartBlob": aws_smithy_types::base64::encode([7u8]),
            }),
        ),
        (
            "a registry alias no registry owns",
            json!({
                "registryId": "zz9unowned",
                "repositoryName": repository,
                "uploadId": upload_id,
                "partFirstByte": 0,
                "partLastByte": 0,
                "layerPartBlob": aws_smithy_types::base64::encode([7u8]),
            }),
        ),
    ];

    for region in every_region()
        .into_iter()
        .filter(|region| !serves_region(region))
    {
        for (row, body) in &rows {
            let case = format!("{row}, signed for {region}");
            let (status, parsed) =
                call_signed_for(&router, "UploadLayerPart", body.clone(), region).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the modelled Region refusal's 400, got {status} \
                 with {parsed}"
            );
            let wire_type = parsed["__type"].as_str().unwrap_or_default().to_string();
            assert!(
                wire_type.ends_with("UnsupportedCommandException"),
                "case {case:?}: expected UnsupportedCommandException before any registry or \
                 repository answer, got {wire_type:?} with {parsed}"
            );
            let expected = expected_refusal_message("UploadLayerPart", API_REGION);
            let message = parsed["message"].as_str().unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    // None of those calls appended anything: the upload still expects the layer's first
    // byte, which is what the same part, from a Region that performs the action, reports.
    let accepted = ok(
        &router,
        "UploadLayerPart",
        json!({
            "repositoryName": repository,
            "uploadId": upload_id,
            "partFirstByte": 0,
            "partLastByte": 0,
            "layerPartBlob": aws_smithy_types::base64::encode([7u8]),
        }),
        "the part the refused calls did not append",
    )
    .await;
    assert_eq!(
        accepted["lastByteReceived"],
        json!(0),
        "case \"the part the refused calls did not append\": the upload held no bytes \
         before it, got {accepted}"
    );
}

#[tokio::test]
async fn a_refusal_for_the_region_precedes_the_model_s_own_input_validation() {
    let router = service();
    // A layer-upload request addresses an upload INSIDE the repository it names, which is
    // resolved before the upload id's own form is stated, so the repository those rows name
    // exists here: what each row is about is the constraint, not the repository.
    ok(
        &router,
        "CreateRepository",
        json!({"repositoryName": "gate-probe"}),
        "a repository the upload rows address",
    )
    .await;

    // A request that BOTH names a Region that does not perform the action and carries a
    // value the model refuses: the Region refusal is what AWS answers, because the action
    // is not performed there at all and the parameters of a call that is not performed are
    // never read. The rows span the kinds of modelled refusal a request can carry — a
    // `@pattern`, a `@length` bound, a `@range` bound and an absent required member — over
    // several operations, so the rule is not pinned to one member or one constraint.
    //
    // (case, operation, a body the model refuses)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "an uploadId outside its modelled pattern",
            "UploadLayerPart",
            json!({
                "repositoryName": "gate-probe",
                "uploadId": "not-an-upload-id",
                "partFirstByte": 0,
                "partLastByte": 0,
                "layerPartBlob": aws_smithy_types::base64::encode([7u8]),
            }),
        ),
        (
            "an uploadId outside its modelled pattern on the completion",
            "CompleteLayerUpload",
            json!({
                "repositoryName": "gate-probe",
                "uploadId": "not-an-upload-id",
                "layerDigests": [a_layer_digest()],
            }),
        ),
        (
            "a repositoryName outside the naming grammar",
            "CreateRepository",
            json!({"repositoryName": "Invalid_Name!!probe"}),
        ),
        (
            "a repositoryName under the modelled length floor",
            "DescribeImages",
            json!({"repositoryName": "a"}),
        ),
        (
            "a maxResults outside the modelled range",
            "DescribeRepositories",
            json!({"maxResults": 0}),
        ),
        (
            "an absent required member",
            "GetRepositoryPolicy",
            json!({}),
        ),
    ];

    for (row, operation, body) in &rows {
        // From a Region that performs the action, the modelled refusal is what answers:
        // that is the contrast the rule is about, and it is asserted in the same table so
        // the two cannot drift apart — at every front door this API publishes, since each
        // performs these actions.
        for region in served_region_spellings() {
            let case = format!("{row}, signed for {region}");
            let (status, parsed) =
                call_signed_for(&router, operation, body.clone(), &region).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the modelled refusal's 400, got {status} with \
                 {parsed}"
            );
            let wire_type = parsed["__type"].as_str().unwrap_or_default().to_string();
            assert!(
                wire_type.ends_with("InvalidParameterException"),
                "case {case:?}: expected InvalidParameterException, got {wire_type:?} with \
                 {parsed}"
            );
        }

        for region in refused_region_spellings() {
            let case = format!("{row}, signed for {region}");
            let (status, parsed) =
                call_signed_for(&router, operation, body.clone(), &region).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the modelled Region refusal's 400, got {status} \
                 with {parsed}"
            );
            let wire_type = parsed["__type"].as_str().unwrap_or_default().to_string();
            assert!(
                wire_type.ends_with("UnsupportedCommandException"),
                "case {case:?}: expected UnsupportedCommandException ahead of the model's \
                 own validation, got {wire_type:?} with {parsed}"
            );
            let expected = expected_refusal_message(operation, API_REGION);
            let message = parsed["message"].as_str().unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}
