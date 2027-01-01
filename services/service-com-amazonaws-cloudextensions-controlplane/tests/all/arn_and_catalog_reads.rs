// SPDX-License-Identifier: CC0-1.0

//! The two reads this service resolves by a value it INTERPRETS itself, over the wire:
//! `ListTagsForResource`, which addresses its resource by an ARN this service minted, and
//! `GetExtension`, which addresses a release out of the catalog this service publishes.
//!
//! The rule both follow: where an operation resolves its target from a value this service
//! interprets, the RESOLUTION decides the answer — a value that names no such resource is
//! not found, whatever its spelling, rather than a refusal of the value's shape. Only what
//! the resolver can decide about the value ITSELF is a refusal of the input: an ARN whose
//! vendor field names another service, and one the tagging layer cannot parse at all, can
//! name no resource of this service however the account changes.
//!
//! The reads themselves are asserted too, because a not-found that is right for every value
//! is also right for every value a resource DOES carry.
//!
//! The CLASS each tagging refusal carries is that layer's own and not one this model declares
//! (`::service_common::tagging_refusal`: `NotFoundException` for an ARN it resolved to
//! nothing, `BadRequestException` for a value it refused on sight), which is the authority
//! followed here: the recorded `x-amzn-errortype` of the over-long-ARN step diverged while
//! this service answered its own `ResourceNotFoundException` and stopped diverging under the
//! layer's class, and the same surface is recorded answering those classes for every other
//! service that layer fronts.

use serde_json::{json, Value};

use crate::harness::{
    call, create_entry, create_profile, emulator, error_code, error_message, id_of, tag_map,
    uri_label, ACCOUNT, CACHE_EXTENSION, REGION, SECRETS_EXTENSION,
};

/// The sentence the resource-tagging layer in front of this service answers for an ARN it
/// resolved to no resource.
const TAG_NOT_FOUND: &str = "Resource was not found";

/// The sentence it answers for a `resourceArn` it could not parse as an ARN at all.
const TAG_BAD_SYNTAX: &str = "Invalid input resource arn: bad syntax";

/// The sentence it answers for an ARN whose vendor field names another service.
const TAG_FOREIGN_VENDOR: &str = "Invalid input resource arn: expected vendor cloudextensions";

/// The sentence it answers for an ARN of this vendor that does not satisfy the ARN grammar
/// the model declares (`Arn`, len 20..1011 over this service's own production): the layer
/// read the value as an ARN, and no resource of this service can be named that way.
const TAG_INVALID_ARN: &str = "Invalid input resource arn";

/// The class every one of those refusals of the value carries.
const TAG_BAD_REQUEST: &str = "BadRequestException";

/// The class the layer's not-found carries, which is the layer's own and not one this model
/// declares.
const TAG_NOT_FOUND_CLASS: &str = "NotFoundException";

/// The ARN of the profile `id` in the region the harness signs for.
fn profile_arn(id: &str) -> String {
    format!("arn:aws:cloudextensions:{REGION}:{ACCOUNT}:profiles/{id}")
}

/// A `ListTagsForResource` of `resource_arn`, which the URI carries as one percent-encoded
/// label.
async fn list_tags(
    router: &smithy_server_runtime::MultiServiceRouter,
    resource_arn: &str,
) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/tags/{}", uri_label(resource_arn)),
        None,
    )
    .await
}

/// The tags a profile and an entry were created with are the tags their ARNs report, and an
/// ARN naming a resource that carries none reports the member empty rather than leaving it
/// out.
#[tokio::test]
async fn an_arn_reports_the_tags_the_resource_it_names_carries() {
    let router = emulator();
    let (status, tagged) = call(
        &router,
        "POST",
        "/profiles",
        Some(&json!({
            "name": "tagged-profile",
            "tags": tag_map(&[("env", "prod"), ("owner", "platform")]),
        })),
    )
    .await;
    assert_eq!(status, 201, "create a tagged profile: got {tagged}");
    let profile_id = id_of(&tagged);
    let (created, entry) = create_entry(
        &router,
        &profile_id,
        SECRETS_EXTENSION,
        json!({ "tags": tag_map(&[("tier", "gold")]) }),
    )
    .await;
    assert_eq!(created, 201, "create a tagged entry: got {entry}");
    let untagged = create_profile(&router, "plain-profile").await;

    // (case, the ARN to read, the tags it reports)
    let rows = [
        (
            "the profile's own ARN",
            tagged["arn"].as_str().unwrap_or_default().to_string(),
            json!({ "env": "prod", "owner": "platform" }),
        ),
        (
            "the entry's ARN, which names its profile as well as itself",
            entry["arn"].as_str().unwrap_or_default().to_string(),
            json!({ "tier": "gold" }),
        ),
        (
            "a profile created with no tags at all",
            untagged["arn"].as_str().unwrap_or_default().to_string(),
            json!({}),
        ),
    ];
    for (case, arn, expected) in rows {
        assert!(!arn.is_empty(), "case {case:?}: the create reported no ARN");
        let (status, listed) = list_tags(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {listed}"
        );
        assert_eq!(listed["tags"], expected, "case {case:?}: got {listed}");
    }
}

/// One `resourceArn` the tagging surface will not report on, and how it is refused.
struct ArnCase {
    case: &'static str,
    resource_arn: String,
    status: u16,
    class: &'static str,
    message: &'static str,
}

/// RULE: the resolution decides the answer. A `resourceArn` that satisfies the ARN grammar
/// the model declares and resolves to no resource is the layer's not-found, while a value
/// the layer refuses from its text alone — an ARN of ANOTHER vendor, one outside that
/// grammar, and a value that is no ARN at all — is a refusal of the input itself.
///
/// The rows span what the rule generalises over: the resource class an ARN names, the
/// partition and account fields, a value past the modelled length and one below it, a value
/// that is no ARN, and an ARN of this vendor naming a resource that is simply absent.
#[tokio::test]
async fn an_arn_that_names_no_resource_is_the_layers_not_found() {
    let router = emulator();
    let profile = create_profile(&router, "arn-rules").await;
    let profile_id = id_of(&profile);

    let rows = [
        ArnCase {
            // Past the modelled `@length`, so no resource of this service can be named this
            // way: the value is an input defect and nothing is looked up for it.
            case: "an ARN of this vendor far past the length the model declares",
            resource_arn: format!(
                "arn:aws:cloudextensions:{REGION}:{ACCOUNT}:profiles/{}",
                "a".repeat(1100)
            ),
            status: 400,
            class: TAG_BAD_REQUEST,
            message: TAG_INVALID_ARN,
        },
        ArnCase {
            // Inside the length, and outside the production: the resource field of an ARN of
            // this service names its collection in lowercase.
            case: "an ARN of this vendor outside the production the model declares",
            resource_arn: format!(
                "arn:aws:cloudextensions:{REGION}:{ACCOUNT}:Profiles/{profile_id}"
            ),
            status: 400,
            class: TAG_BAD_REQUEST,
            message: TAG_INVALID_ARN,
        },
        ArnCase {
            case: "an ARN of this vendor naming a profile this account does not hold",
            resource_arn: profile_arn("aaaaaaaaaaaa0000bbbb"),
            status: 404,
            class: TAG_NOT_FOUND_CLASS,
            message: TAG_NOT_FOUND,
        },
        ArnCase {
            case: "an ARN of this vendor naming an entry the profile does not hold",
            resource_arn: format!(
                "arn:aws:cloudextensions:{REGION}:{ACCOUNT}:profiles/{profile_id}/entries/absent"
            ),
            status: 404,
            class: TAG_NOT_FOUND_CLASS,
            message: TAG_NOT_FOUND,
        },
        ArnCase {
            case: "the profile's ARN in another Region, where no such profile lives",
            resource_arn: format!(
                "arn:aws:cloudextensions:eu-central-1:{ACCOUNT}:profiles/{profile_id}"
            ),
            status: 404,
            class: TAG_NOT_FOUND_CLASS,
            message: TAG_NOT_FOUND,
        },
        ArnCase {
            case: "the profile's ARN in another account",
            resource_arn: format!(
                "arn:aws:cloudextensions:{REGION}:000000000001:profiles/{profile_id}"
            ),
            status: 404,
            class: TAG_NOT_FOUND_CLASS,
            message: TAG_NOT_FOUND,
        },
        ArnCase {
            case: "an ARN of this vendor naming a resource class it has no tags for",
            resource_arn: format!("arn:aws:cloudextensions::aws:extensions/{SECRETS_EXTENSION}"),
            status: 404,
            class: TAG_NOT_FOUND_CLASS,
            message: TAG_NOT_FOUND,
        },
        ArnCase {
            case: "another vendor's resource",
            resource_arn: "arn:aws:s3:::some-bucket".to_string(),
            status: 400,
            class: TAG_BAD_REQUEST,
            message: TAG_FOREIGN_VENDOR,
        },
        ArnCase {
            case: "another partition's other vendor",
            resource_arn: "arn:aws-cn:lambda:cn-north-1:000000000000:function:f".to_string(),
            status: 400,
            class: TAG_BAD_REQUEST,
            message: TAG_FOREIGN_VENDOR,
        },
        ArnCase {
            case: "a value shorter than any ARN, which is no ARN at all",
            resource_arn: "profiles/abc".to_string(),
            status: 400,
            class: TAG_BAD_REQUEST,
            message: TAG_BAD_SYNTAX,
        },
        ArnCase {
            case: "an ARN missing its resource field",
            resource_arn: format!("arn:aws:cloudextensions:{REGION}:{ACCOUNT}"),
            status: 400,
            class: TAG_BAD_REQUEST,
            message: TAG_BAD_SYNTAX,
        },
    ];

    for ArnCase {
        case,
        resource_arn,
        status: expected,
        class,
        message,
    } in rows
    {
        let (status, refused) = list_tags(&router, &resource_arn).await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected {expected}, got {status} {refused}"
        );
        assert_eq!(error_code(&refused), class, "case {case:?}: got {refused}");
        assert_eq!(
            error_message(&refused),
            message,
            "case {case:?}: got {refused}"
        );
        // Those refusals are fixed text: neither echoes any part of the value it refused.
        assert!(
            !refused.to_string().contains(&resource_arn),
            "case {case:?}: the refusal echoes the ARN it was handed, got {refused}"
        );
    }

    // The ARN that DOES name the profile still reports its tags, so the rows above refuse
    // the values and not the surface.
    let (status, listed) = list_tags(&router, &profile_arn(&profile_id)).await;
    assert_eq!(status, 200, "the profile's own ARN: got {listed}");
}

/// One `GetExtension` request and what the catalog answers it with.
struct CatalogCase {
    case: &'static str,
    uri: String,
    status: u16,
    /// The version the read reports, for a request the catalog serves.
    version: Option<&'static str>,
}

/// RULE: the catalog's lookup decides the answer. An identifier the published set does not
/// hold names no extension whatever its spelling, so it is `ResourceNotFoundException` and
/// not a refusal of the identifier's shape — while a release the catalog DOES publish is
/// answered from the catalog record.
///
/// The rows span the spellings an identifier may take (one the catalog holds, one it does
/// not, one outside the identifier's production, one past its length, one below it), the
/// default release and a named one, and a version the extension never published.
#[tokio::test]
async fn an_extension_the_catalog_does_not_publish_is_not_found() {
    let router = emulator();
    let rows = [
        CatalogCase {
            case: "the latest release of a published extension",
            uri: format!("/extensions/{}", uri_label(SECRETS_EXTENSION)),
            status: 200,
            version: Some("2.0.0"),
        },
        CatalogCase {
            case: "a specific release of it",
            uri: format!("/extensions/{}?version=1.2.0", uri_label(SECRETS_EXTENSION)),
            status: 200,
            version: Some("1.2.0"),
        },
        CatalogCase {
            case: "an extension published in one version only",
            uri: format!("/extensions/{}", uri_label(CACHE_EXTENSION)),
            status: 200,
            version: Some("0.9.0"),
        },
        CatalogCase {
            case: "an identifier the catalog does not publish",
            uri: "/extensions/vendor:absent".to_string(),
            status: 404,
            version: None,
        },
        CatalogCase {
            case: "an identifier outside the identifier production",
            uri: "/extensions/NotAnExtensionId".to_string(),
            status: 404,
            version: None,
        },
        CatalogCase {
            case: "an identifier with no namespace at all",
            uri: "/extensions/secretsmanager".to_string(),
            status: 404,
            version: None,
        },
        CatalogCase {
            case: "an identifier shorter than the shortest the model admits",
            uri: "/extensions/a".to_string(),
            status: 404,
            version: None,
        },
        CatalogCase {
            case: "an identifier past the length the model admits",
            uri: format!("/extensions/{}", "a".repeat(60)),
            status: 404,
            version: None,
        },
        CatalogCase {
            case: "a version the extension never published",
            uri: format!("/extensions/{}?version=9.9.9", uri_label(SECRETS_EXTENSION)),
            status: 404,
            version: None,
        },
    ];

    for CatalogCase {
        case,
        uri,
        status: expected,
        version,
    } in rows
    {
        let (status, answer) = call(&router, "GET", &uri, None).await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected {expected}, got {status} {answer}"
        );
        match version {
            Some(version) => {
                assert_eq!(answer["version"], json!(version), "case {case:?}: got {answer}");
                assert_eq!(
                    answer["displayName"].as_str().map(str::is_empty),
                    Some(false),
                    "case {case:?}: the read reports the catalog's display name, got {answer}"
                );
            }
            None => {
                assert_eq!(
                    error_code(&answer),
                    "ResourceNotFoundException",
                    "case {case:?}: got {answer}"
                );
                assert_eq!(
                    error_message(&answer),
                    "Resource cannot be found",
                    "case {case:?}: got {answer}"
                );
                assert_eq!(
                    answer["resourceType"],
                    json!("Extension"),
                    "case {case:?}: got {answer}"
                );
                assert!(
                    answer["identifier"].as_str().is_some(),
                    "case {case:?}: the refusal echoes the identifier looked up, got {answer}"
                );
            }
        }
    }
}

/// A catalog read reports the release the catalog holds, member for member, so the read and
/// the listing of the same release cannot disagree.
#[tokio::test]
async fn a_catalog_read_reports_the_release_the_catalog_holds() {
    let router = emulator();
    let (status, read) = call(
        &router,
        "GET",
        &format!("/extensions/{}", uri_label(SECRETS_EXTENSION)),
        None,
    )
    .await;
    assert_eq!(status, 200, "read the extension: got {read}");
    assert_eq!(read["id"], json!(SECRETS_EXTENSION), "got {read}");
    let arn = read["arn"].as_str().unwrap_or_default();
    assert!(
        arn.ends_with(&format!(":extensions/{SECRETS_EXTENSION}")),
        "the ARN names the extension as the resource it is, got {read}"
    );
    assert!(
        arn.starts_with("arn:aws:cloudextensions::"),
        "the ARN carries no Region: the catalog is one published set for the partition, got \
         {read}"
    );

    let (status, listed) = call(&router, "GET", "/extensions", None).await;
    assert_eq!(status, 200, "list the catalog: got {listed}");
    let summary = listed["items"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item["id"] == json!(SECRETS_EXTENSION))
        })
        .unwrap_or_else(|| panic!("the catalog lists {SECRETS_EXTENSION}: {listed}"))
        .clone();
    for member in ["id", "displayName", "arn", "version", "releasedAt"] {
        assert_eq!(
            read[member], summary[member],
            "member {member:?}: the read and the listing report one release alike, got \
             {read} and {summary}"
        );
    }
}
