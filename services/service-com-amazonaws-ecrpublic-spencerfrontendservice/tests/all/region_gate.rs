// SPDX-License-Identifier: CC0-1.0

//! Which Region ECR Public performs which action in, driven end to end over the wire.
//!
//! The rule under test has three parts. First, AWS performs this API's actions where it
//! publishes a front door of it (`state::ENDPOINT_REGIONS`): a request whose SigV4 credential
//! scope names a Region publishing none never reached ECR Public there at all, so every
//! operation is answered with the service-common `UnsupportedCommandException` (HTTP 400)
//! naming the operation the caller invoked and the Region such a caller is directed to.
//! Second, the one action AWS performs at the PRIMARY front door alone
//! (`state::REGION_SCOPED_OPERATIONS`, `state::API_REGION`) — the registry-catalog write that
//! rebrands the account's single public registry for the whole gallery — is refused at the
//! other published front door too, while every other action, every leg of an image push
//! included, is served there. Third, that
//! refusal comes BEFORE the registry, the repository, the upload or anything else the request
//! names is resolved, so the body is the same whether or not what the request names exists,
//! and nothing is created, read or changed by a call so refused.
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
use sha2::{Digest, Sha256};
use smithy_server_runtime::MultiServiceRouter;

use crate::repository_image_lifecycle::{call_signed_for, ok, service, ARN_PREFIX, REGISTRY_ID};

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

/// The account-global write, the first action performed at the primary front door alone,
/// which the sibling catalog suites pin the Region of by name.
pub(crate) const REGION_SCOPED_OPERATION: &str = "PutRegistryCatalogData";

/// Every action this API performs at the PRIMARY front door alone, named here rather than
/// read back out of the service: the account-global registry-catalog write, which rebrands
/// the account's one public registry for the whole gallery rather than acting on anything
/// regional. Every other action — the repository lifecycle, the policy and catalog legs, the
/// authorization token, the reads, and every leg of an image push — is performed at either
/// front door this API publishes.
pub(crate) const PRIMARY_FRONT_DOOR_ONLY: &[&str] = &[REGION_SCOPED_OPERATION];

/// Whether `operation` is one of [`PRIMARY_FRONT_DOOR_ONLY`]. A Region name is compared
/// without ASCII case, and so is the action's own name.
pub(crate) fn only_at_the_primary_front_door(operation: &str) -> bool {
    PRIMARY_FRONT_DOOR_ONLY
        .iter()
        .any(|scoped| scoped.eq_ignore_ascii_case(operation))
}

/// Whether a caller signed for `region` is served `operation`, as the rule states it: this
/// API performs its actions where it publishes a front door, and the actions above at the
/// primary one alone.
pub(crate) fn served_in(region: &str, operation: &str) -> bool {
    serves_region(region)
        && (!only_at_the_primary_front_door(operation) || region.eq_ignore_ascii_case(API_REGION))
}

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
                only_at_the_primary_front_door(operation),
                "case {case:?}: exactly the actions performed at the primary front door alone \
                 are scoped to it, got scoped={scoped}"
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
    // refused, whether a part upload is refused — the two answer DIFFERENTLY at the other
    // published front door, which performs the push but not the account-global write)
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

    // The gate is asserted over two operations, because the rule answers them differently at
    // the other published front door: the account-global write, performed at the primary
    // front door alone, and the layer part upload, a leg of a push, which is performed at
    // either front door — both against a scope that names no Region at all, and against one
    // that names a Region publishing no front door, where both are refused.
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
        .filter(|region| !served_in(region, "UploadLayerPart"))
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
        // the two cannot drift apart — over every Region a caller can sign for, each row
        // landing on whichever answer the rule gives it there.
        for region in every_region_spelling() {
            let case = format!("{row}, signed for {region}");
            let (status, parsed) =
                call_signed_for(&router, operation, body.clone(), &region).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected a modelled refusal's 400, got {status} with \
                 {parsed}"
            );
            let wire_type = parsed["__type"].as_str().unwrap_or_default().to_string();
            if served_in(&region, operation) {
                assert!(
                    wire_type.ends_with("InvalidParameterException"),
                    "case {case:?}: expected InvalidParameterException, got {wire_type:?} \
                     with {parsed}"
                );
                continue;
            }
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

/// `len` deterministic bytes seeded by `seed`, so two parts of one layer differ and a push
/// that drops or reorders bytes cannot pass.
fn part_bytes(len: usize, seed: usize) -> Vec<u8> {
    (0..len)
        .map(|index| u8::try_from((index * 31 + seed * 7) % 256).unwrap_or_default())
        .collect()
}

/// The `sha256:<hex>` digest of a layer's bytes, the form the model's `LayerDigest`
/// declares (`smithy_query(query="shape", shape="LayerDigest")`).
fn layer_digest(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}

/// Every tier a repository of this registry can carry, as the model's `RepositoryType` enum
/// lists them (`smithy_query(query="shape", shape="RepositoryType")`): what a part upload
/// reports the part was accepted into.
const REPOSITORY_TYPES: &[&str] = &["FREE", "PREMIUM"];

/// One `UploadLayerPart` call signed for `region`.
async fn upload_part_from(
    router: &MultiServiceRouter,
    region: &str,
    repository: &str,
    upload_id: &str,
    first_byte: i64,
    last_byte: i64,
    bytes: &[u8],
) -> (u16, Value) {
    call_signed_for(
        router,
        "UploadLayerPart",
        json!({
            "repositoryName": repository,
            "uploadId": upload_id,
            "partFirstByte": first_byte,
            "partLastByte": last_byte,
            "layerPartBlob": aws_smithy_types::base64::encode(bytes),
        }),
        region,
    )
    .await
}

/// A call that must answer 200, signed for `region`.
async fn ok_from(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: Value,
    case: &str,
) -> Value {
    let (status, parsed) = call_signed_for(router, operation, body, region).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200 at a front door this API \
         publishes, got {status} with {parsed}"
    );
    parsed
}

#[tokio::test]
async fn every_leg_of_one_push_is_performed_at_the_front_door_that_performs_the_push() {
    let router = service();

    // How the layer arrives, which is what the push generalises over: the number of parts it
    // is fed in and how many bytes each carries. Every row is pushed on ONE credential scope
    // from open to completion, at every Region that performs the push and in
    // every letter case a Region name can arrive in — the append is performed wherever the
    // open and the close of the same upload are.
    let layouts: Vec<(&str, &[usize])> = vec![
        ("one part", &[11]),
        ("two consecutive parts", &[4, 7]),
        ("a single byte then a larger part", &[1, 64]),
        ("three parts of different sizes", &[2, 9, 33]),
    ];

    for (region_index, region) in served_region_spellings()
        .into_iter()
        .filter(|region| served_in(region, "UploadLayerPart"))
        .enumerate()
    {
        let region = region.as_str();
        for (layout_index, (layout, lengths)) in layouts.iter().enumerate() {
            let repository = format!("push-{region_index}-{layout_index}");
            let case = format!("{layout}, pushed from {region}");

            ok_from(
                &router,
                region,
                "CreateRepository",
                json!({"repositoryName": repository}),
                &case,
            )
            .await;
            let opened = ok_from(
                &router,
                region,
                "InitiateLayerUpload",
                json!({"repositoryName": repository}),
                &case,
            )
            .await;
            let upload_id = opened["uploadId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: an opened upload carries an uploadId, got {opened}")
                })
                .to_string();

            // Every part of the layer, appended on the same scope the upload was opened on:
            // each is accepted and reports the position of its own last byte beside the
            // registry, repository, tier and upload the request named.
            let mut layer: Vec<u8> = Vec::new();
            for (part_index, length) in lengths.iter().enumerate() {
                let bytes = part_bytes(*length, part_index + layout_index);
                let first_byte =
                    i64::try_from(layer.len()).expect("the ledger position fits in a long");
                let last_byte = first_byte
                    + i64::try_from(*length).expect("a part length fits in a long")
                    - 1;
                let case = format!("{case}, part {part_index}");
                let (status, parsed) = upload_part_from(
                    &router, region, &repository, &upload_id, first_byte, last_byte, &bytes,
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the part to be appended at the front door that \
                     opened the upload, got {status} with {parsed}"
                );
                layer.extend_from_slice(&bytes);
                assert_eq!(
                    parsed["lastByteReceived"].as_i64(),
                    Some(last_byte),
                    "case {case:?}: expected lastByteReceived {last_byte}, got {parsed}"
                );
                assert_eq!(
                    parsed["uploadId"].as_str(),
                    Some(upload_id.as_str()),
                    "case {case:?}: expected the upload the request named, got {parsed}"
                );
                assert_eq!(
                    parsed["repositoryName"].as_str(),
                    Some(repository.as_str()),
                    "case {case:?}: expected the repository the request named, got {parsed}"
                );
                assert_eq!(
                    parsed["registryId"].as_str(),
                    Some(REGISTRY_ID),
                    "case {case:?}: expected this registry's id, got {parsed}"
                );
                let tier = parsed["repositoryType"].as_str().unwrap_or_default();
                assert!(
                    REPOSITORY_TYPES.contains(&tier),
                    "case {case:?}: expected a modelled repositoryType, got {tier:?} in \
                     {parsed}"
                );
            }

            // The negative legs of the same push, on the same scope: each is answered by the
            // upload's OWN checks rather than by a Region refusal, which is only reachable
            // once the append is performed here at all.
            let received = i64::try_from(layer.len()).expect("the ledger position fits in a long");
            let gap_first_byte = received + 1;
            let gap = part_bytes(3, layout_index);
            let (status, parsed) = upload_part_from(
                &router,
                region,
                &repository,
                &upload_id,
                gap_first_byte,
                gap_first_byte + 2,
                &gap,
            )
            .await;
            let gap_case = format!("{case}, a part that leaves a gap");
            assert_eq!(
                status, 400,
                "case {gap_case:?}: expected the part-ordering refusal's 400, got {status} \
                 with {parsed}"
            );
            let wire_type = parsed["__type"].as_str().unwrap_or_default().to_string();
            assert!(
                wire_type.ends_with("InvalidLayerPartException"),
                "case {gap_case:?}: expected InvalidLayerPartException, got {wire_type:?} \
                 with {parsed}"
            );
            let expected = format!(
                "First byte of the layer part is {gap_first_byte} instead of {received}"
            );
            let message = parsed["message"].as_str().unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {gap_case:?}: expected {expected:?}, got {message:?}"
            );
            assert_eq!(
                parsed["lastValidByteReceived"].as_i64(),
                Some(received - 1),
                "case {gap_case:?}: expected the last byte the upload did receive, got \
                 {parsed}"
            );
            assert_eq!(
                parsed["uploadId"].as_str(),
                Some(upload_id.as_str()),
                "case {gap_case:?}: expected the upload the request named, got {parsed}"
            );

            let unknown_case = format!("{case}, an upload id this repository never had");
            let (status, parsed) = upload_part_from(
                &router, region, &repository, UPLOAD_ID, 0, 0, &part_bytes(1, 1),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {unknown_case:?}: expected the unknown-upload refusal's 400, got \
                 {status} with {parsed}"
            );
            let wire_type = parsed["__type"].as_str().unwrap_or_default().to_string();
            assert!(
                wire_type.ends_with("UploadNotFoundException"),
                "case {unknown_case:?}: expected UploadNotFoundException, got {wire_type:?} \
                 with {parsed}"
            );
            let expected = format!(
                "The upload with id '{UPLOAD_ID}' in the repository with name \
                 '{repository}' in registry with id '{REGISTRY_ID}' does not exist"
            );
            let message = parsed["message"].as_str().unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {unknown_case:?}: expected {expected:?}, got {message:?}"
            );

            // The upload holds exactly the bytes its parts carried and nothing the refused
            // calls asked for: the completion names the digest of those bytes, and the layer
            // is then reported AVAILABLE with their count — both read on the same scope.
            let digest = layer_digest(&layer);
            ok_from(
                &router,
                region,
                "CompleteLayerUpload",
                json!({
                    "repositoryName": repository,
                    "uploadId": upload_id,
                    "layerDigests": [digest.clone()],
                }),
                &case,
            )
            .await;
            let report = ok_from(
                &router,
                region,
                "BatchCheckLayerAvailability",
                json!({"repositoryName": repository, "layerDigests": [digest]}),
                &case,
            )
            .await;
            assert_eq!(
                report["layers"][0]["layerAvailability"].as_str(),
                Some("AVAILABLE"),
                "case {case:?}: expected the pushed layer to be AVAILABLE, got {report}"
            );
            assert_eq!(
                report["layers"][0]["layerSize"].as_i64(),
                Some(received),
                "case {case:?}: expected the layer's own byte count {received}, got {report}"
            );
        }
    }
}

/// A repository policy this registry stores, in the grammar `SetRepositoryPolicy` admits
/// (the same shape the policy suite drives): it grants and denies nothing the rows below
/// need, so what a row is about is the Region and never the policy.
const HELD_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Sid":"AllowPull","Effect":"Allow","Principal":"*","Action":"ecr-public:BatchGetImage"}]}"#;

/// A second well-formed policy, the one a refused write would put in [`HELD_POLICY`]'s
/// place.
const REPLACEMENT_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Sid":"AllowDescribe","Effect":"Allow","Principal":"*","Action":"ecr-public:DescribeImages"}]}"#;

/// The repository this registry really holds for the table below, and the handles the rows
/// address inside it.
struct Held {
    /// A repository of this registry, carrying a policy, a catalog record, a tag and an
    /// image.
    repository: String,
    /// The tag that repository's image carries.
    tag: String,
    /// A layer upload open in that repository, expecting the layer's first byte.
    upload_id: String,
}

/// Puts a repository, a policy, a catalog record, a tag, an image, an account-global
/// display name and an open layer upload into this registry, from the Region that performs
/// every one of those actions.
async fn hold_state(router: &MultiServiceRouter) -> Held {
    let repository = "gate-held".to_string();
    let tag = "held".to_string();
    ok(
        router,
        "CreateRepository",
        json!({"repositoryName": repository}),
        "the repository the rows address",
    )
    .await;
    ok(
        router,
        "SetRepositoryPolicy",
        json!({"repositoryName": repository, "policyText": HELD_POLICY}),
        "the policy the rows would replace",
    )
    .await;
    ok(
        router,
        "PutRepositoryCatalogData",
        json!({
            "repositoryName": repository,
            "catalogData": {"description": "the description the rows would replace"},
        }),
        "the catalog record the rows would replace",
    )
    .await;
    ok(
        router,
        REGION_SCOPED_OPERATION,
        json!({"displayName": "the display name the rows would replace"}),
        "the account-global record the rows would replace",
    )
    .await;
    ok(
        router,
        "TagResource",
        json!({
            "resourceArn": format!("{ARN_PREFIX}{repository}"),
            "tags": [{"Key": "held", "Value": "yes"}],
        }),
        "the tags the rows would change",
    )
    .await;
    ok(
        router,
        "PutImage",
        json!({
            "repositoryName": repository,
            "imageManifest": json!({"schemaVersion": 2, "name": "held"}).to_string(),
            "imageTag": tag,
        }),
        "the image the rows would delete",
    )
    .await;
    let opened = ok(
        router,
        "InitiateLayerUpload",
        json!({"repositoryName": repository}),
        "the upload the rows would append to",
    )
    .await;
    let upload_id = opened["uploadId"]
        .as_str()
        .unwrap_or_else(|| panic!("an opened upload carries an uploadId, got {opened}"))
        .to_string();
    Held {
        repository,
        tag,
        upload_id,
    }
}

/// Everything this registry reports about itself, read from the Region that performs every
/// read: the catalogue, the repository's images and tags, both of its per-repository
/// records, its tag set and the account-global catalog record.
///
/// A call refused for its Region changes none of it, so the same reads answer the same
/// values after the refusals as before them, whatever each refused write asked for.
async fn everything_reported(router: &MultiServiceRouter, held: &Held, case: &str) -> Vec<Value> {
    let repository = held.repository.as_str();
    let reads: Vec<(&str, Value)> = vec![
        ("DescribeRepositories", json!({})),
        ("DescribeImages", json!({"repositoryName": repository})),
        ("DescribeImageTags", json!({"repositoryName": repository})),
        ("GetRepositoryPolicy", json!({"repositoryName": repository})),
        (
            "GetRepositoryCatalogData",
            json!({"repositoryName": repository}),
        ),
        ("GetRegistryCatalogData", json!({})),
        (
            "ListTagsForResource",
            json!({"resourceArn": format!("{ARN_PREFIX}{repository}")}),
        ),
    ];
    let mut reported = Vec::new();
    for (reader, body) in reads {
        reported.push(ok(router, reader, body, &format!("{case}, read by {reader}")).await);
    }
    reported
}

#[tokio::test]
async fn a_refusal_for_the_region_leaves_every_write_it_carried_unperformed() {
    let router = service();
    let held = hold_state(&router).await;
    let before = everything_reported(&router, &held, "before the refusals").await;

    // Every WRITE this API performs, each addressing state this registry really holds, so
    // the row's own handler in a Region that performs the action would answer a success that
    // changes what a later reader sees: a repository created, deleted, re-policied,
    // un-policied, re-described, re-tagged, an image added or removed, the account-global
    // record rewritten, and all three legs of a layer push. The rows span that whole write
    // surface rather than the one operation the gate was first reported on, because the
    // admission is a fact of the Region and the action alone.
    //
    // (case, operation, a body whose every resource exists)
    let repository = held.repository.as_str();
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a repository this registry does not hold yet",
            "CreateRepository",
            json!({"repositoryName": "gate-unmade"}),
        ),
        (
            "the held repository, forced past its images",
            "DeleteRepository",
            json!({"repositoryName": repository, "force": true}),
        ),
        (
            "a policy over the one the repository carries",
            "SetRepositoryPolicy",
            json!({"repositoryName": repository, "policyText": REPLACEMENT_POLICY}),
        ),
        (
            "the policy the repository carries",
            "DeleteRepositoryPolicy",
            json!({"repositoryName": repository}),
        ),
        (
            "a catalog record over the one the repository carries",
            "PutRepositoryCatalogData",
            json!({
                "repositoryName": repository,
                "catalogData": {"description": "should not apply"},
            }),
        ),
        (
            "a display name over the account-global one",
            REGION_SCOPED_OPERATION,
            json!({"displayName": "should not apply"}),
        ),
        (
            "a tag over the one the repository carries",
            "TagResource",
            json!({
                "resourceArn": format!("{ARN_PREFIX}{repository}"),
                "tags": [{"Key": "held", "Value": "no"}],
            }),
        ),
        (
            "the tag key the repository carries",
            "UntagResource",
            json!({
                "resourceArn": format!("{ARN_PREFIX}{repository}"),
                "tagKeys": ["held"],
            }),
        ),
        (
            "an image the repository does not hold yet",
            "PutImage",
            json!({
                "repositoryName": repository,
                "imageManifest": json!({"schemaVersion": 2, "name": "unpushed"}).to_string(),
                "imageTag": "unpushed",
            }),
        ),
        (
            "the image the repository holds",
            "BatchDeleteImage",
            json!({"repositoryName": repository, "imageIds": [{"imageTag": held.tag}]}),
        ),
        (
            "a second upload in the held repository",
            "InitiateLayerUpload",
            json!({"repositoryName": repository}),
        ),
        (
            "the first byte the open upload expects",
            "UploadLayerPart",
            json!({
                "repositoryName": repository,
                "uploadId": held.upload_id,
                "partFirstByte": 0,
                "partLastByte": 0,
                "layerPartBlob": aws_smithy_types::base64::encode([7u8]),
            }),
        ),
        (
            "the completion of the open upload",
            "CompleteLayerUpload",
            json!({
                "repositoryName": repository,
                "uploadId": held.upload_id,
                "layerDigests": [a_layer_digest()],
            }),
        ),
    ];

    for (row, operation, body) in &rows {
        for region in every_region()
            .into_iter()
            .filter(|region| !served_in(region, operation))
        {
            let case = format!("{operation} with {row}, signed for {region}");
            let (status, parsed) =
                call_signed_for(&router, operation, body.clone(), region).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the modelled Region refusal's 400, got {status} \
                 with {parsed}"
            );
            let wire_type = parsed["__type"].as_str().unwrap_or_default().to_string();
            assert!(
                wire_type.ends_with("UnsupportedCommandException"),
                "case {case:?}: expected UnsupportedCommandException before this registry \
                 is resolved at all, got {wire_type:?} with {parsed}"
            );
            let expected = expected_refusal_message(operation, API_REGION);
            let message = parsed["message"].as_str().unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            // Nothing of this registry is in the refusal: a call refused for its Region was
            // never resolved against it, so the body names the action and the Region it is
            // performed in and nothing else.
            let rendered = parsed.to_string();
            for held_value in [repository, held.tag.as_str(), held.upload_id.as_str(), REGISTRY_ID]
            {
                assert!(
                    !rendered.contains(held_value),
                    "case {case:?}: a refused call reveals nothing of this registry, got \
                     {held_value:?} in {rendered}"
                );
            }
        }
    }

    // Every one of those writes was refused before it was performed: the same reads answer
    // exactly what they answered before them.
    let after = everything_reported(&router, &held, "after the refusals").await;
    assert_eq!(
        after, before,
        "case \"after the refusals\": a call refused for its Region writes nothing, got \
         {after:#?}"
    );

    // Including the upload the part rows addressed, which still expects the layer's first
    // byte — reported by that same part from the Region that performs the action.
    let accepted = ok(
        &router,
        "UploadLayerPart",
        json!({
            "repositoryName": repository,
            "uploadId": held.upload_id,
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

/// An image manifest in the form `PutImage` takes, naming `digest` as its one layer: the
/// manifest that refers to the layer the push's first three legs uploaded.
fn push_manifest(digest: &str, size: usize) -> String {
    json!({
        "schemaVersion": 2,
        "mediaType": "application/vnd.oci.image.manifest.v1+json",
        "layers": [{
            "mediaType": "application/vnd.oci.image.layer.v1.tar+gzip",
            "digest": digest,
            "size": size,
        }],
    })
    .to_string()
}

/// The four legs of ONE push against `repository` and `upload_id`, as (the operation, its
/// body): the open, the append, the close and the manifest that refers to the layers those
/// three uploaded.
fn push_legs(repository: &str, upload_id: &str, bytes: &[u8]) -> Vec<(&'static str, Value)> {
    let last_byte = i64::try_from(bytes.len()).expect("a part length fits in a long") - 1;
    vec![
        (
            "InitiateLayerUpload",
            json!({ "repositoryName": repository }),
        ),
        (
            "UploadLayerPart",
            json!({
                "repositoryName": repository,
                "uploadId": upload_id,
                "partFirstByte": 0,
                "partLastByte": last_byte,
                // awsJson1_1 carries a blob as base64 of its bytes.
                "layerPartBlob": aws_smithy_types::base64::encode(bytes),
            }),
        ),
        (
            "CompleteLayerUpload",
            json!({
                "repositoryName": repository,
                "uploadId": upload_id,
                "layerDigests": [layer_digest(bytes)],
            }),
        ),
        (
            "PutImage",
            json!({
                "repositoryName": repository,
                "imageManifest": push_manifest(&layer_digest(bytes), bytes.len()),
                "imageTag": "v1",
            }),
        ),
    ]
}

/// RULE: ECR Public performs the legs of an image PUSH — the open, the append, the close and
/// the manifest — at every Region where it publishes a front door of this API, so a caller
/// whose credential scope names a published Region is served every leg of its push, and each
/// leg's own modelled refusals, at the same front door that serves that caller's repository
/// lifecycle and reads; only a caller whose Region publishes no front door at all is answered
/// `UnsupportedCommandException`, naming the operation it invoked and the Region it is
/// directed to, before the registry, the repository or the upload it names is resolved.
///
/// The rows span every leg of the push, crossed with a repository and an upload that really
/// exist and ones that exist nowhere, over Regions from several partitions that publish no
/// front door, in every letter case a Region name can arrive in — and the control, which
/// keeps the rule from being satisfied by refusing the push everywhere, is one whole push
/// per spelling of each published Region, opened, fed, closed and published on that one
/// credential scope.
#[tokio::test]
async fn every_leg_of_a_push_is_performed_at_every_front_door_this_api_publishes() {
    let router = service();
    let repository = "push-region-held";
    let layer = part_bytes(9, 3);

    // The push a published front door is serving while the rows below are refused.
    ok(
        &router,
        "CreateRepository",
        json!({ "repositoryName": repository }),
        "the repository the rows address",
    )
    .await;
    let opened = ok(
        &router,
        "InitiateLayerUpload",
        json!({ "repositoryName": repository }),
        "the upload the rows address",
    )
    .await;
    let upload_id = opened["uploadId"]
        .as_str()
        .unwrap_or_else(|| panic!("an opened upload carries an uploadId, got {opened}"))
        .to_string();

    for front_door in UNSERVED_REGIONS {
        for region in region_spellings(front_door) {
            let region = region.as_str();
            // Each leg against what EXISTS and against what exists nowhere: the answer is the
            // same either way, because the Region decides before anything is resolved.
            for (subject, named_repository, named_upload) in [
                (
                    "the repository and upload this registry holds",
                    repository,
                    upload_id.as_str(),
                ),
                (
                    "a repository this registry does not hold",
                    "push-region-absent",
                    upload_id.as_str(),
                ),
                (
                    "an upload id this registry never minted",
                    repository,
                    UPLOAD_ID,
                ),
            ] {
                for (operation, body) in push_legs(named_repository, named_upload, &layer) {
                    let case = format!("{operation} on {subject}, signed for {region}");
                    let (status, parsed) =
                        call_signed_for(&router, operation, body, region).await;
                    assert_eq!(
                        status, 400,
                        "case {case:?}: expected the modelled Region refusal's 400, got \
                         {status} with {parsed}"
                    );
                    let wire_type = parsed["__type"].as_str().unwrap_or_default().to_string();
                    assert!(
                        wire_type.ends_with("UnsupportedCommandException"),
                        "case {case:?}: expected UnsupportedCommandException ahead of any \
                         registry answer, got {wire_type:?} with {parsed}"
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
    }

    // Nothing above appended to the upload or published an image: the push still completes
    // at the front door it was opened at.
    let last_byte = i64::try_from(layer.len()).expect("a part length fits in a long") - 1;
    let (status, appended) = upload_part_from(
        &router,
        API_REGION,
        repository,
        &upload_id,
        0,
        last_byte,
        &layer,
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the part the refused calls did not append\": expected the append at a \
         published front door to be served, got {status} with {appended}"
    );
    assert_eq!(
        appended["lastByteReceived"].as_i64(),
        Some(last_byte),
        "case \"the part the refused calls did not append\": expected the upload to hold \
         exactly this part's bytes, got {appended}"
    );
    let digest = layer_digest(&layer);
    ok(
        &router,
        "CompleteLayerUpload",
        json!({
            "repositoryName": repository,
            "uploadId": upload_id,
            "layerDigests": [digest],
        }),
        "the completion at the front door that performs it",
    )
    .await;
    let pushed = ok(
        &router,
        "PutImage",
        json!({
            "repositoryName": repository,
            "imageManifest": push_manifest(&digest, layer.len()),
            "imageTag": "v1",
        }),
        "the manifest at the front door that performs it",
    )
    .await;
    assert_eq!(
        pushed["image"]["registryId"].as_str(),
        Some(REGISTRY_ID),
        "case \"the manifest at the front door that performs it\": expected the pushed image \
         to name this registry, got {pushed}"
    );

    // The CONTROL, which keeps the rule from being satisfied by refusing the push
    // everywhere: ONE WHOLE PUSH on each spelling of each Region this API publishes a front
    // door in, opened, fed, closed and published on that one credential scope, with the
    // legs' own modelled refusals reachable there and the pushed image readable back.
    for (index, region) in served_region_spellings().into_iter().enumerate() {
        let region = region.as_str();
        let repository = format!("push-door-{index}");
        let bytes = part_bytes(7 + index, index);
        let case = format!("a push signed for {region}");

        ok_from(
            &router,
            region,
            "CreateRepository",
            json!({ "repositoryName": repository }),
            &case,
        )
        .await;

        // A part naming an upload this repository never had reaches the UPLOAD's own refusal
        // here, not a Region one.
        let unknown_case = format!("{case}, an upload id this repository never had");
        let (status, parsed) =
            upload_part_from(&router, region, &repository, UPLOAD_ID, 0, 0, &[7u8]).await;
        assert_eq!(
            status, 400,
            "case {unknown_case:?}: expected the unknown-upload refusal's 400, got {status} \
             with {parsed}"
        );
        let wire_type = parsed["__type"].as_str().unwrap_or_default().to_string();
        assert!(
            wire_type.ends_with("UploadNotFoundException"),
            "case {unknown_case:?}: expected UploadNotFoundException, got {wire_type:?} with \
             {parsed}"
        );

        // And a manifest that is not a JSON document at all reaches the model's document
        // refusal here, naming the member at fault.
        let manifest_case = format!("{case}, a manifest that is not JSON");
        let (status, parsed) = call_signed_for(
            &router,
            "PutImage",
            json!({
                "repositoryName": repository,
                "imageManifest": "{not-valid-json-at-all",
                "imageTag": "broken",
            }),
            region,
        )
        .await;
        assert_eq!(
            status, 400,
            "case {manifest_case:?}: expected the document refusal's 400, got {status} with \
             {parsed}"
        );
        let wire_type = parsed["__type"].as_str().unwrap_or_default().to_string();
        assert!(
            wire_type.ends_with("InvalidParameterException"),
            "case {manifest_case:?}: expected InvalidParameterException, got {wire_type:?} \
             with {parsed}"
        );
        let expected =
            "Invalid parameter at 'ImageManifest' failed to satisfy constraint: 'Invalid JSON \
             syntax'";
        let message = parsed["message"].as_str().unwrap_or_default();
        assert_eq!(
            message, expected,
            "case {manifest_case:?}: expected {expected:?}, got {message:?}"
        );

        // The push itself: the open answers an upload id of the modelled form and a part
        // size no smaller than the modelled floor.
        let opened = ok_from(
            &router,
            region,
            "InitiateLayerUpload",
            json!({ "repositoryName": repository }),
            &case,
        )
        .await;
        let upload_id = opened["uploadId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: an opened upload carries an uploadId, got {opened}"))
            .to_string();
        assert!(
            is_a_modelled_upload_id(&upload_id),
            "case {case:?}: expected an uploadId of the modelled form, got {upload_id:?}"
        );
        assert!(
            opened["partSize"].as_i64().is_none_or(|size| size >= 0),
            "case {case:?}: expected a partSize no smaller than the modelled floor, got \
             {opened}"
        );

        let last_byte = i64::try_from(bytes.len()).expect("a part length fits in a long") - 1;
        let (status, appended) =
            upload_part_from(&router, region, &repository, &upload_id, 0, last_byte, &bytes).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the append to be served at this front door, got {status} \
             with {appended}"
        );
        assert_eq!(
            appended["lastByteReceived"].as_i64(),
            Some(last_byte),
            "case {case:?}: expected lastByteReceived {last_byte}, got {appended}"
        );

        let digest = layer_digest(&bytes);
        let completed = ok_from(
            &router,
            region,
            "CompleteLayerUpload",
            json!({
                "repositoryName": repository,
                "uploadId": upload_id,
                "layerDigests": [digest.clone()],
            }),
            &case,
        )
        .await;
        assert_eq!(
            completed["layerDigest"].as_str(),
            Some(digest.as_str()),
            "case {case:?}: expected the completed layer's own digest, got {completed}"
        );

        let pushed = ok_from(
            &router,
            region,
            "PutImage",
            json!({
                "repositoryName": repository,
                "imageManifest": push_manifest(&digest, bytes.len()),
                "imageTag": "v1",
            }),
            &case,
        )
        .await;
        let manifest_digest = pushed["image"]["imageId"]["imageDigest"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a pushed image carries a digest, got {pushed}"))
            .to_string();

        // Read back through the registry's own reader, on the same credential scope: the
        // manifest this push published is in the repository it named.
        let described = ok_from(
            &router,
            region,
            "DescribeImages",
            json!({ "repositoryName": repository }),
            &case,
        )
        .await;
        assert_eq!(
            described["imageDetails"][0]["imageDigest"].as_str(),
            Some(manifest_digest.as_str()),
            "case {case:?}: expected the pushed manifest's digest, got {described}"
        );
        let tags: Vec<&str> = described["imageDetails"][0]["imageTags"]
            .as_array()
            .map(|tags| tags.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        assert!(
            tags.contains(&"v1"),
            "case {case:?}: expected the tag the push named, got {tags:?} in {described}"
        );
        let report = ok_from(
            &router,
            region,
            "BatchCheckLayerAvailability",
            json!({ "repositoryName": repository, "layerDigests": [digest] }),
            &case,
        )
        .await;
        assert_eq!(
            report["layers"][0]["layerAvailability"].as_str(),
            Some("AVAILABLE"),
            "case {case:?}: expected the pushed layer to be AVAILABLE, got {report}"
        );
    }
}

/// Whether `candidate` has the layout the model gives `UploadId`
/// (`^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$`,
/// `smithy_query(query="shape", shape="UploadId")`).
fn is_a_modelled_upload_id(candidate: &str) -> bool {
    /// How many hex digits each dash-separated group of an upload id holds.
    const GROUPS: &[usize] = &[8, 4, 4, 4, 12];

    let groups: Vec<&str> = candidate.split('-').collect();
    groups.len() == GROUPS.len()
        && groups
            .iter()
            .zip(GROUPS)
            .all(|(group, length)| {
                group.len() == *length && group.chars().all(|digit| digit.is_ascii_hexdigit())
            })
}
