// SPDX-License-Identifier: CC0-1.0

//! Whether `CreateExtensionAssociation`'s `ResourceIdentifier` is an ARN AT ALL, which is
//! settled on the input before any resource the request names is looked up.
//!
//! The rule under test, one level more general than any single request: a member the model
//! documents as the ARN of a resource
//! (`smithy_query(query="doc",shape="CreateExtensionAssociationRequest",member="ResourceIdentifier")`
//! — "The ARN of an application, configuration profile, or environment") carries an ARN, and
//! a submitted value that is not one addresses no resource to resolve, so it is refused as
//! malformed INPUT — `BadRequestException`, HTTP 400, with the sentence naming the member —
//! and refused before either end of the association is resolved, rather than reported as some
//! resource being missing.
//!
//! The table spans what the rule generalises over: how the value misses being an ARN (no
//! `arn` prefix, too few fields, an empty partition, vendor or resource field, no colons at
//! all) and its LENGTH, at both ends of what `Identifier` admits (`len 1..2048`), including a
//! value that does name a real application by id or name. Each row is sent twice — once with
//! an extension that exists, once with an `ExtensionIdentifier` nothing answers to — because
//! the ordering is part of the rule: the shape refusal stands either way. The positive
//! control is the other side of the ordering: a well-formed ARN gets past the shape check, so
//! it is answered by the lookups (404 for one that addresses nothing, 201 for one that
//! resolves).

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::appconfig_workflow::{account, create_application, router, Answer};
use crate::extension_associations::{associate, authored_without_parameter, get_association};
use crate::resource_tags::arn;

/// The Region this emulator mints its ARNs in, as every suite here spells it.
const REGION: &str = "us-east-1";

/// The member name the refusal names, as the model spells it.
const MEMBER: &str = "ResourceIdentifier";

/// The error code of a refusal, without its namespace.
fn code(answer: &Answer) -> String {
    answer
        .error_code()
        .split('#')
        .next_back()
        .unwrap_or_default()
        .to_string()
}

/// Ask for an association of the one AWS-authored extension that declares no parameter, so
/// the request carries nothing but the two identifiers.
async fn associate_resource(
    router: &MultiServiceRouter,
    extension: &str,
    identifier: &str,
) -> Answer {
    associate(
        router,
        &json!({
            "ExtensionIdentifier": extension,
            "ResourceIdentifier": identifier,
        }),
    )
    .await
}

#[tokio::test]
async fn a_resource_identifier_that_is_no_arn_is_refused_as_bad_input() {
    let router = router();
    let name = "arn-shape-app";
    let application = create_application(&router, name).await;
    let account = account();

    // `Identifier` admits 1..2048 characters, so both ends of that range are submitted as
    // values that are no ARN.
    let shortest = "x".to_string();
    let longest = "a".repeat(2048);

    let rows: Vec<(String, String)> = vec![
        (
            // A real application, addressed the way every other "ID or name" member of this
            // service admits — which this member does not.
            "an application's own id".to_string(),
            application.clone(),
        ),
        ("an application's own name".to_string(), name.to_string()),
        (
            "one character, the member's shortest value".to_string(),
            shortest,
        ),
        (
            "2048 characters, the member's longest value".to_string(),
            longest,
        ),
        (
            "an ARN without its `arn` prefix".to_string(),
            format!("aws:appconfig:{REGION}:{account}:application/{application}"),
        ),
        (
            "five fields where an ARN has six".to_string(),
            format!("arn:aws:appconfig:{REGION}:{account}"),
        ),
        (
            "an empty resource field".to_string(),
            format!("arn:aws:appconfig:{REGION}:{account}:"),
        ),
        (
            "an empty vendor field".to_string(),
            format!("arn:aws::{REGION}:{account}:application/{application}"),
        ),
        (
            "an empty partition field".to_string(),
            format!("arn::appconfig:{REGION}:{account}:application/{application}"),
        ),
        (
            "a console URL rather than an ARN".to_string(),
            "https://console.aws.amazon.com/appconfig/applications".to_string(),
        ),
        (
            "an ARN spelled with the fields of a path".to_string(),
            format!("arn/aws/appconfig/{REGION}/{account}/application/{application}"),
        ),
    ];

    // The sentence has no variable part at all: nothing about the request or this service's
    // state is reported, because nothing was looked up.
    let wanted = format!("Supplied {MEMBER} is not a valid ARN.");

    // The extension end, which the rule says is resolved only AFTER the shape of this member
    // is settled: one that exists, and one nothing answers to.
    let extensions = [
        ("an extension that exists", authored_without_parameter()),
        ("an extension nobody created", "no-such-extension"),
    ];

    for (row, identifier) in &rows {
        for (end, extension) in &extensions {
            let case = format!("{row} with {end}");
            let answer = associate_resource(&router, extension, identifier).await;
            assert_eq!(
                answer.status,
                400,
                "case {case:?}: expected 400, got {} / {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            assert_eq!(
                code(&answer),
                "BadRequestException",
                "case {case:?}: expected BadRequestException, got {}",
                answer.error_code()
            );
            assert_eq!(
                answer.string("Message").as_deref(),
                Some(wanted.as_str()),
                "case {case:?}: expected message {wanted:?}, got {:?}",
                answer.string("Message")
            );
        }
    }

    // The positive control: a well-formed ARN gets PAST the shape check, so the lookups
    // answer it — not found for one that addresses nothing …
    let absent = arn("application/zz00zz0");
    let answer = associate_resource(&router, authored_without_parameter(), &absent).await;
    assert_eq!(
        answer.status,
        404,
        "a well-formed ARN addressing nothing expected 404, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    assert_eq!(
        code(&answer),
        "ResourceNotFoundException",
        "a well-formed ARN addressing nothing expected ResourceNotFoundException, got {}",
        answer.error_code()
    );

    // … and the stored association for one that resolves, read back through the reader.
    let resolving = arn(&format!("application/{application}"));
    let answer = associate_resource(&router, authored_without_parameter(), &resolving).await;
    assert_eq!(
        answer.status,
        201,
        "a well-formed ARN that resolves expected 201, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    let id = answer
        .string("Id")
        .expect("the create answered no Id for a resolving ARN");
    let read = get_association(&router, &id).await;
    assert_eq!(
        read.status,
        200,
        "GetExtensionAssociation expected 200, got {} / {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
    assert_eq!(
        read.string("ResourceArn").as_deref(),
        Some(resolving.as_str()),
        "expected the bound resource {resolving:?}, got {:?}",
        read.string("ResourceArn")
    );
}
