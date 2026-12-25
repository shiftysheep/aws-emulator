// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for HOW this service classifies an address that names no MicroVM
//! image, version or build — the HTTP status, the modelled error shape and the sentence
//! each operation answers — driven over the same router the emulator boots.
//!
//! Three rules, each one level more general than the case that exposed it:
//!
//! * `UpdateMicrovmImage` carries the WHOLE configuration (PUT semantics) and resolves
//!   every reference in it before anything is written, so an `imageIdentifier` naming no
//!   image this account holds is a request it cannot accept — HTTP 400
//!   `ValidationException` carrying `MicroVM image not found: <identifier>` — rather than
//!   a resource a later caller might find (HTTP 404), whichever way the identifier fails
//!   to name one;
//! * a build READ takes its authorization verdict at the ACCOUNT's scope, like every
//!   other image-addressed read of this service: an identifier of the calling account's
//!   OWN image namespace is answered about the RECORDS — HTTP 404
//!   `ResourceNotFoundException` naming the whole address the request carried — and the
//!   authorization refusal (HTTP 403) is reserved for identifiers no policy of the
//!   account can name, so a missing resource is never reported as a permission problem;
//! * `RunMicrovm` pinned to an `imageVersion` it cannot resolve to a version record
//!   because this account holds no such image reports its OWN version-resolution failure
//!   — `No version found for MicroVmImage <identifier> and version <version>` — and not
//!   the sentence `GetMicrovmImageVersion` answers for an unresolvable address.
//!
//! Each test states its rule and exercises it over a SET of inputs; the values any one row
//! happens to carry are examples, not the specification. The expected sentences are
//! written out here rather than read from the crate, so the assertion is the recorded wire
//! text and not whatever the crate formats. The wire harness (`emulator`, `call`,
//! `poll_until`, …) is the one `microvm_lifecycle` owns, the settled image is
//! `image_version_deletion`'s, the build read is `image_build_read_path`'s and the image
//! read and delete are `microvm_image_and_instance_paths`'.

use serde_json::{json, Value};
use service_com_amazonaws_lambdamicrovms_lambdamicrovms::state::FIRST_IMAGE_VERSION;
use smithy_server_runtime::MultiServiceRouter;

use crate::image_build_read_path::{get_build, list_builds, page_build_ids};
use crate::image_version_deletion::image_with_versions;
use crate::microvm_image_and_instance_paths::{delete_image, get_image};
use crate::microvm_lifecycle::{
    as_uri_value, call_for_error_type, emulator, expected_image_arn, poll_until, run_microvm,
    ACCOUNT, REGION,
};

/// A build role ARN: `RoleArn`, pattern
/// `^arn:aws[a-z\-]*:iam::[0-9]{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`.
const BUILD_ROLE_ARN: &str = "arn:aws:iam::123456789012:role/microvm-absence";

/// `MicrovmImageIdentifier` is `@length(1..256)`
/// (`smithy_query(query="operation",operation="UpdateMicrovmImage")`), so a refusal has to
/// carry an identifier of up to that many characters back verbatim.
const MAX_IDENTIFIER_LENGTH: usize = 256;

/// `imageVersion` and `buildId` are both `NonBlankString @length(1..2048)` with pattern
/// `^[^\s]+$` (`smithy_query(query="operation",operation="GetMicrovmImageBuild")`), so a
/// refusal has to carry a label of up to that many characters back verbatim.
const MAX_LABEL_LENGTH: usize = 2048;

/// The locator this service's wire qualifies every error shape with (`error_type_locator_form`
/// owns that rule). Written out here so the expectation is the recorded wire value rather
/// than whatever the crate computes.
const LOCATOR: &str = ":http://internal.amazon.com/coral/com.amazonaws.lambda.microvms/";

/// The sentence a call that WRITES a MicroVM image answers for an `imageIdentifier` naming
/// no image this account holds: the fixed text `MicroVM image not found: ` and the
/// identifier the request carried.
fn absent_image_sentence(identifier: &str) -> String {
    format!("MicroVM image not found: {identifier}")
}

/// The sentence a build-addressed read answers for an address holding no build: the fixed
/// text `Build not found for MicroVMImageID: `, `, VersionID: ` and `, BuildID: `, with
/// the three path labels the request carried.
fn build_absence_sentence(identifier: &str, image_version: &str, build_id: &str) -> String {
    format!(
        "Build not found for MicroVMImageID: {identifier}, VersionID: {image_version}, \
         BuildID: {build_id}"
    )
}

/// The sentence `RunMicrovm` answers for an `imageVersion` it could not resolve to a
/// version record: the fixed text `No version found for MicroVmImage ` and ` and version `,
/// with the identifier the request carried and the version it asked for.
fn no_version_found_sentence(identifier: &str, image_version: &str) -> String {
    format!("No version found for MicroVmImage {identifier} and version {image_version}")
}

/// The sentence the version-addressed calls that resolve an image FIRST answer for a
/// version that image does not hold — the one `RunMicrovm` must NOT answer for an
/// unresolvable image.
fn version_absence_sentence(image_arn: &str, image_version: &str) -> String {
    format!("MicroVM image version not found: {image_arn}, version: {image_version}")
}

/// `PUT /2025-09-09/microvm-images/{imageIdentifier}` carrying the three members
/// `UpdateMicrovmImage` requires, with the `x-amzn-errortype` header of the answer beside
/// its status and body.
async fn update_image(
    router: &MultiServiceRouter,
    identifier: &str,
) -> (u16, String, Value) {
    call_for_error_type(
        router,
        REGION,
        "PUT",
        &format!("/2025-09-09/microvm-images/{}", as_uri_value(identifier)),
        Some(json!({
            "baseImageArn": format!("arn:aws:lambda:{REGION}:aws:microvm-image:al2023-1"),
            "buildRoleArn": BUILD_ROLE_ARN,
            "codeArtifact": {"uri": "s3://artifacts/app-next.zip"},
        })),
    )
    .await
}

/// The refusal a row must carry: the modelled status, the error shape in both the body and
/// the `x-amzn-errortype` header, and `expected` as the message.
fn assert_refusal(
    status: u16,
    error_type: &str,
    body: &Value,
    case: &str,
    expected_status: u16,
    expected_shape: &str,
    expected: &str,
) {
    assert_eq!(
        status, expected_status,
        "case {case}: expected {expected_status}, got {status} {body}"
    );
    assert_eq!(
        body["__type"].as_str(),
        Some(expected_shape),
        "case {case}: expected {expected_shape}, got {body}"
    );
    let qualified = format!("{expected_shape}{LOCATOR}");
    assert_eq!(
        error_type, qualified,
        "case {case}: expected x-amzn-errortype {qualified:?}, got {error_type:?}"
    );
    assert_eq!(
        body["message"].as_str(),
        Some(expected),
        "case {case}: expected {expected:?}, got {:?}",
        body["message"]
    );
}

/// An identifier of ANOTHER account's image namespace, at the published length bound of
/// `MicrovmImageIdentifier` — the longest value a refusal has to carry back verbatim.
fn longest_other_account_arn() -> String {
    let prefix = format!("arn:aws:lambda:{REGION}:210987654321:microvm-image:");
    let longest = format!(
        "{prefix}{}",
        "x".repeat(MAX_IDENTIFIER_LENGTH - prefix.len())
    );
    assert_eq!(
        longest.len(),
        MAX_IDENTIFIER_LENGTH,
        "the longest row must sit exactly on the published bound, got {}",
        longest.len()
    );
    longest
}

/// RULE: `UpdateMicrovmImage` resolves the whole configuration it carries before anything
/// is written, so an `imageIdentifier` that names no image this account holds is a request
/// it cannot accept — HTTP 400 `ValidationException`, the shape named in
/// `x-amzn-errortype`, carrying AWS's `MicroVM image not found: <identifier>` with the
/// identifier in the form the request spelled it — however the identifier fails to name
/// one, and a record the clock has removed included.
#[tokio::test]
async fn an_update_naming_no_image_of_this_account_is_a_bad_request() {
    let router = emulator();
    let case = "the unresolvable update targets";

    // An image this account DOES hold and one it created and then deleted, so the rows
    // below are refused for the identifier they name rather than for an empty store.
    let held_arn = image_with_versions(&router, case, "held", 1).await;
    let gone_arn = image_with_versions(&router, case, "gone", 1).await;
    let (status, deleted) = delete_image(&router, &gone_arn).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the delete expected 200, got {status} {deleted}"
    );
    // The removal is clock-owed: wait for the CONDITION — the record reported gone through
    // its own ARN — rather than for a span of time, so a loaded host only makes this look
    // again.
    poll_until(case, "the deleted image's record is gone", || async {
        get_image(&router, &gone_arn).await.0 == 404
    })
    .await;

    // Rows differ in HOW the identifier fails to name an image this account holds: a name
    // nothing was created under, another region's, another account's (at the published
    // length bound too), another partition's, another vendor's, and a record this account
    // created and the clock has since removed.
    let rows: Vec<(&str, String)> = vec![
        (
            "an own-account ARN nobody created",
            expected_image_arn("never-created"),
        ),
        (
            "another region's ARN for a held name",
            format!("arn:aws:lambda:eu-west-1:{ACCOUNT}:microvm-image:held"),
        ),
        (
            "another account's ARN for a held name",
            format!("arn:aws:lambda:{REGION}:210987654321:microvm-image:held"),
        ),
        (
            "another account's ARN at the identifier length bound",
            longest_other_account_arn(),
        ),
        (
            "another partition's ARN for a held name",
            format!("arn:aws-us-gov:lambda:{REGION}:{ACCOUNT}:microvm-image:held"),
        ),
        (
            "another vendor's ARN for a held name",
            format!("arn:aws:s3:{REGION}:{ACCOUNT}:microvm-image:held"),
        ),
        ("a record the clock has removed", gone_arn.clone()),
    ];

    for (row, identifier) in &rows {
        let (status, error_type, body) = update_image(&router, identifier).await;
        assert_refusal(
            status,
            &error_type,
            &body,
            &format!("{row} ({identifier})"),
            400,
            "ValidationException",
            &absent_image_sentence(identifier),
        );
    }

    // The positive control: the image this account DOES hold is re-configured through the
    // same path, so the rows above are refused by the resolution and not by a dead path.
    let (status, _, updated) = update_image(&router, &held_arn).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the held image is updatable, got {status} {updated}"
    );
}

/// RULE: a build READ decides access at the ACCOUNT's scope, so an identifier of the
/// calling account's own image namespace — whether nothing was ever created under it, it
/// names another region's record, or the clock has removed the record — is answered about
/// the RECORDS: HTTP 404 `ResourceNotFoundException` whose message is AWS's build-absence
/// sentence built from the three path labels the request carried, with no `resourceType`
/// or `resourceId` beside it. The authorization refusal stays for identifiers outside that
/// namespace, which no policy of the account can name.
#[tokio::test]
async fn a_build_read_of_an_own_namespace_address_is_answered_about_the_records() {
    let router = emulator();
    let case = "the addresses holding no build";

    let held_arn = image_with_versions(&router, case, "held", 1).await;
    let gone_arn = image_with_versions(&router, case, "gone", 1).await;
    let (status, deleted) = delete_image(&router, &gone_arn).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the delete expected 200, got {status} {deleted}"
    );
    poll_until(case, "the deleted image's record is gone", || async {
        get_image(&router, &gone_arn).await.0 == 404
    })
    .await;

    // Rows differ in HOW an identifier of this account's OWN namespace comes to hold no
    // build here.
    let own_namespace: Vec<(&str, String)> = vec![
        (
            "an own-account ARN nobody created",
            expected_image_arn("never-created"),
        ),
        (
            "another region's ARN for a held name",
            format!("arn:aws:lambda:eu-west-1:{ACCOUNT}:microvm-image:held"),
        ),
        ("a record the clock has removed", gone_arn.clone()),
    ];

    // And in the version and build labels the address carries: the form this service mints,
    // the bare labels a client may send, and one of each at the published length bound.
    let addresses: Vec<(&str, String, String)> = vec![
        (
            "the labels this service mints",
            FIRST_IMAGE_VERSION.to_string(),
            "build-0000000000000000".to_string(),
        ),
        (
            "bare labels of a client's own",
            "1".to_string(),
            "b1".to_string(),
        ),
        (
            "labels at the published length bound",
            // A run of zeros carries no value, so this label is still a generation this
            // service holds — a decimal run PAST that count is refused instead, which
            // `version_label_constraints` owns.
            "0".repeat(MAX_LABEL_LENGTH),
            "b".repeat(MAX_LABEL_LENGTH),
        ),
    ];

    for (row, identifier) in &own_namespace {
        for (labels, image_version, build_id) in &addresses {
            let (status, error_type, body) = call_for_error_type(
                &router,
                REGION,
                "GET",
                &format!(
                    "/2025-09-09/microvm-images/{}/versions/{}/builds/{}",
                    as_uri_value(identifier),
                    as_uri_value(image_version),
                    as_uri_value(build_id)
                ),
                None,
            )
            .await;
            let case = format!("{row} ({identifier}) with {labels}");
            assert_refusal(
                status,
                &error_type,
                &body,
                &case,
                404,
                "ResourceNotFoundException",
                &build_absence_sentence(identifier, image_version, build_id),
            );
            assert!(
                body.get("resourceType").is_none() && body.get("resourceId").is_none(),
                "case {case}: the message is the whole envelope, got {body}"
            );
        }
    }

    // The control at the other side of the verdict: an identifier OUTSIDE this account's
    // own image namespace is still the authorization refusal, so the rows above are
    // answered about the records and the verdict is not gone.
    let ungranted = longest_other_account_arn();
    let (status, body) = get_build(&router, &ungranted, FIRST_IMAGE_VERSION, "b1").await;
    assert_eq!(
        status, 403,
        "case {case:?}: an ungranted identifier is still denied, got {status} {body}"
    );
    assert_eq!(
        body["__type"].as_str(),
        Some("AccessDeniedException"),
        "case {case:?}: an ungranted identifier is still denied, got {body}"
    );

    // The positive control: a build the held image's version DOES hold is served through
    // the same path, so the rows above miss on the address and not on a dead read.
    let (status, listed) = list_builds(&router, &held_arn, FIRST_IMAGE_VERSION, "").await;
    assert_eq!(
        status, 200,
        "case {case:?}: listing the held builds got {status} {listed}"
    );
    let held_build = page_build_ids(&listed, case)
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the held version holds a build, got {listed}"));
    let (status, served) = get_build(&router, &held_arn, FIRST_IMAGE_VERSION, &held_build).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the held build is readable, got {status} {served}"
    );
}

/// RULE: a launch pinned to an `imageVersion` of an image this account holds no record of
/// resolves to no version record, and `RunMicrovm` reports that — HTTP 404
/// `ResourceNotFoundException` carrying AWS's `No version found for MicroVmImage
/// <identifier> and version <version>`, built from the identifier the request carried and
/// the version it asked for — whichever way the identifier fails to name an image and
/// whatever form the version label takes. The sentence is the launch's own: a version a
/// RESOLVED image does not hold keeps the version-addressed one.
#[tokio::test]
async fn a_launch_pinned_to_a_version_of_an_absent_image_names_the_version_it_could_not_resolve() {
    let router = emulator();
    let case = "the unresolvable launch addresses";

    let held_arn = image_with_versions(&router, case, "held", 1).await;

    // Rows differ in HOW the identifier fails to name an image this account holds.
    let identifiers: Vec<(&str, String)> = vec![
        (
            "an own-account ARN nobody created",
            expected_image_arn("never-created"),
        ),
        (
            "another region's ARN for a held name",
            format!("arn:aws:lambda:eu-west-1:{ACCOUNT}:microvm-image:held"),
        ),
        (
            "another account's ARN for a held name",
            format!("arn:aws:lambda:{REGION}:210987654321:microvm-image:held"),
        ),
    ];

    // And in the version label the launch is pinned to: the one this service mints, a bare
    // major, a generation nothing built, a label in no form this service mints, and one at
    // the published length bound.
    let versions: Vec<(&str, String)> = vec![
        ("the version this service mints", FIRST_IMAGE_VERSION.to_string()),
        ("a bare major", "1".to_string()),
        ("a generation nothing built", "9.9".to_string()),
        ("no version of this service at all", "latest".to_string()),
        (
            "a version at the published length bound",
            "9".repeat(MAX_LABEL_LENGTH),
        ),
    ];

    for (row, identifier) in &identifiers {
        for (version_form, image_version) in &versions {
            let (status, body) = run_microvm(
                &router,
                json!({"imageIdentifier": identifier, "imageVersion": image_version}),
            )
            .await;
            let case = format!("{row} ({identifier}) pinned to {version_form}");
            assert_eq!(
                status, 404,
                "case {case}: expected 404, got {status} {body}"
            );
            assert_eq!(
                body["__type"].as_str(),
                Some("ResourceNotFoundException"),
                "case {case}: expected ResourceNotFoundException, got {body}"
            );
            let expected = no_version_found_sentence(identifier, image_version);
            assert_eq!(
                body["message"].as_str(),
                Some(expected.as_str()),
                "case {case}: expected {expected:?}, got {:?}",
                body["message"]
            );
        }
    }

    // The other half of the address: a version a RESOLVED image does not hold is the
    // version-addressed sentence, so the launch's own sentence is reserved for the
    // resolution it really failed.
    for (version_form, image_version) in &versions {
        if image_version == FIRST_IMAGE_VERSION {
            continue;
        }
        let (status, body) = run_microvm(
            &router,
            json!({"imageIdentifier": held_arn, "imageVersion": image_version}),
        )
        .await;
        let case = format!("the held image pinned to {version_form}");
        assert_eq!(
            status, 404,
            "case {case}: expected 404, got {status} {body}"
        );
        let expected = version_absence_sentence(&held_arn, image_version);
        assert_eq!(
            body["message"].as_str(),
            Some(expected.as_str()),
            "case {case}: a version of a resolved image keeps the version-addressed \
             sentence, got {:?}",
            body["message"]
        );
    }

    // The positive control: the version the held image DOES hold launches through the same
    // path, so the rows above are refused by the resolution and not by a dead path.
    let (status, launched) = run_microvm(
        &router,
        json!({"imageIdentifier": held_arn, "imageVersion": FIRST_IMAGE_VERSION}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the held version launches, got {status} {launched}"
    );
}
