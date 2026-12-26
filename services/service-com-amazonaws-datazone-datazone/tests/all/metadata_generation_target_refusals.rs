// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the two refusals `StartMetadataGenerationRun` answers about its
//! TARGET: a target entity another project owns, and one pinning an asset revision that does
//! not exist.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. A run is started from the project that OWNS the target entity, so a request naming any
//!    other project is refused 400 `ValidationException` with the service's own fixed
//!    sentence ([`METADATA_GENERATION_TARGET_OTHER_PROJECT_MESSAGE`]): the text states the
//!    relation that fails and interpolates nothing, so neither the entity addressed nor the
//!    project the request named appears in it, whichever project, asset and run types the
//!    request carries.
//! 2. A target pinning a revision the asset has no record of names no stored resource, so it
//!    is the ASSET's own not-found — 404 `ResourceNotFoundException` with the one text every
//!    handler that resolves an asset answers ([`ASSET_NOT_FOUND_MESSAGE`]) — rather than bad
//!    input. The same pin read through `GetAsset` answers the same status, code and text, so
//!    the two readers of a pinned revision cannot drift apart.
//!
//! Every assertion is made on the HTTP answer only, and no case reaches into a store.

use crate::harness::Emulator;
use crate::metadata_generation_runs::{asset, start};
use serde_json::{json, Value};
// The refusal wording as the service states it, so a drift between it and what goes on the
// wire fails here.
use service_com_amazonaws_datazone_datazone::state::{
    ASSET_NOT_FOUND_MESSAGE, METADATA_GENERATION_TARGET_OTHER_PROJECT_MESSAGE,
};

/// An asset type of the service that metadata generation supports, so a refusal here is
/// about the target rather than about the type (`crate::metadata_generation_runs` asserts
/// which types are supported).
const SUPPORTED_TYPES: [&str; 2] = [
    "amazon.datazone.GlueTableAssetType",
    "amazon.datazone.RedshiftTableAssetType",
];

/// The id and the revision of a created asset.
fn id_and_revision(created: &Value) -> (String, String) {
    let member = |name: &str| {
        created
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    (member("id"), member("revision"))
}

/// One cross-project start: which project the request names as the owner, and which run
/// types it asks for.
struct OtherProjectCase {
    label: &'static str,
    /// Whether the request names the domain's OTHER project or a third one — every project
    /// that is not the target's owner is the same case.
    third_project: bool,
    /// The run types the request asks for, as the `types` member carries them.
    types: Vec<&'static str>,
}

/// The rows differ along what the rule generalises over: which project the request names,
/// which supported asset type the target is (the caller of this table pairs each row with
/// one), and how many run types the request asks for.
fn other_project_cases() -> Vec<OtherProjectCase> {
    vec![
        OtherProjectCase {
            label: "another project of the domain, one run type",
            third_project: false,
            types: vec!["BUSINESS_NAMES"],
        },
        OtherProjectCase {
            label: "a third project of the domain, two run types",
            third_project: true,
            types: vec!["BUSINESS_NAMES", "BUSINESS_DESCRIPTIONS"],
        },
        OtherProjectCase {
            label: "another project of the domain, the glossary-association run type",
            third_project: false,
            types: vec!["BUSINESS_GLOSSARY_ASSOCIATIONS"],
        },
    ]
}

#[tokio::test]
async fn a_target_of_another_project_is_refused_with_the_services_fixed_sentence() {
    let dz = Emulator::new();
    let domain = dz.available_domain("metadata-generation-other-project").await;
    let owner = dz.project(&domain, "the owning project").await;
    let other = dz.project(&domain, "another project").await;
    let third = dz.project(&domain, "a third project").await;

    for (index, case) in other_project_cases().into_iter().enumerate() {
        let asset_type = SUPPORTED_TYPES[index % SUPPORTED_TYPES.len()];
        let created = asset(
            &dz,
            &domain,
            &owner,
            &format!("cross project asset {index}"),
            asset_type,
        )
        .await;
        let (asset_id, revision) = id_and_revision(&created);
        let named = if case.third_project { &third } else { &other };

        let answer = start(
            &dz,
            &domain,
            json!({
                "owningProjectIdentifier": named,
                "target": { "type": "ASSET", "identifier": asset_id, "revision": revision },
                "types": case.types,
            }),
        )
        .await;
        assert_eq!(
            (
                answer.status,
                answer.error_code.as_str(),
                answer.s("message")
            ),
            (
                400,
                "ValidationException",
                METADATA_GENERATION_TARGET_OTHER_PROJECT_MESSAGE.to_string()
            ),
            "case {:?} ({asset_type}): expected 400 ValidationException {:?}, got {} {:?}",
            case.label,
            METADATA_GENERATION_TARGET_OTHER_PROJECT_MESSAGE,
            answer.status,
            answer.body
        );
        // The sentence interpolates nothing, so nothing the request carried is in it.
        let message = answer.s("message");
        for echoed in [asset_id.as_str(), named.as_str(), owner.as_str()] {
            assert!(
                !message.contains(echoed),
                "case {:?}: the refusal must name nothing the request carried, but {:?} is \
                 in {message:?}",
                case.label,
                echoed
            );
        }
    }
}

/// One start pinning a revision that does not exist: how the target spells it, and the label
/// a failing assertion names it by.
struct PinnedRevisionCase {
    label: &'static str,
    /// The `revision` the target carries, built from the revision the stored asset is at.
    pinned: fn(&str) -> String,
}

/// The rows differ along what the rule generalises over: how a revision the asset has no
/// record of is spelled — one past the latest, one far past it, one that is not a canonical
/// decimal of a stored revision, and one that is no number at all (`revision` is a `Revision`
/// string, smithy_query shape="MetadataGenerationRunTarget" member="revision", so the service
/// compares it against the revisions it recorded rather than parsing it).
fn pinned_revision_cases() -> Vec<PinnedRevisionCase> {
    vec![
        PinnedRevisionCase {
            label: "the revision after the one the asset is at",
            pinned: |latest| {
                let next = latest.parse::<u32>().unwrap_or(1) + 1;
                next.to_string()
            },
        },
        PinnedRevisionCase {
            label: "a revision far past the one the asset is at",
            pinned: |_| "7".to_string(),
        },
        PinnedRevisionCase {
            label: "a stored revision spelled with a leading zero",
            pinned: |latest| format!("0{latest}"),
        },
        PinnedRevisionCase {
            label: "a revision that is no number at all",
            pinned: |_| "latest".to_string(),
        },
    ]
}

#[tokio::test]
async fn a_target_revision_the_asset_has_no_record_of_is_the_assets_own_not_found() {
    let dz = Emulator::new();
    let domain = dz.available_domain("metadata-generation-unminted").await;
    let project = dz.project(&domain, "the owning project").await;

    for (index, case) in pinned_revision_cases().into_iter().enumerate() {
        let asset_type = SUPPORTED_TYPES[index % SUPPORTED_TYPES.len()];
        let created = asset(
            &dz,
            &domain,
            &project,
            &format!("unminted revision asset {index}"),
            asset_type,
        )
        .await;
        let (asset_id, revision) = id_and_revision(&created);
        let pinned = (case.pinned)(&revision);

        let answer = start(
            &dz,
            &domain,
            json!({
                "owningProjectIdentifier": project,
                "target": { "type": "ASSET", "identifier": asset_id, "revision": pinned },
                "types": ["BUSINESS_NAMES"],
            }),
        )
        .await;
        assert_eq!(
            (
                answer.status,
                answer.error_code.as_str(),
                answer.s("message")
            ),
            (
                404,
                "ResourceNotFoundException",
                ASSET_NOT_FOUND_MESSAGE.to_string()
            ),
            "case {:?} (pinned {pinned:?}): expected 404 ResourceNotFoundException {:?}, got \
             {} {:?}",
            case.label,
            ASSET_NOT_FOUND_MESSAGE,
            answer.status,
            answer.body
        );

        // The same pin, read through `GetAsset`, is the same miss: one rule for a revision
        // the asset has no record of, whichever operation resolves it.
        let read = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/assets/{asset_id}?revision={pinned}"),
                None,
            )
            .await;
        assert_eq!(
            (read.status, read.error_code.as_str(), read.s("message")),
            (
                404,
                "ResourceNotFoundException",
                ASSET_NOT_FOUND_MESSAGE.to_string()
            ),
            "case {:?} (pinned {pinned:?}): the reader of the same pin answers the same miss, \
             got {} {:?}",
            case.label,
            read.status,
            read.body
        );

        // The revision the asset IS at still starts a run, so the refusals above are about
        // the pin and not about the target.
        let served = start(
            &dz,
            &domain,
            json!({
                "owningProjectIdentifier": project,
                "target": { "type": "ASSET", "identifier": asset_id, "revision": revision },
                "types": ["BUSINESS_NAMES"],
            }),
        )
        .await;
        assert_eq!(
            served.status, 200,
            "case {:?}: the stored revision still starts a run, got {} {:?}",
            case.label, served.status, served.body
        );
    }
}
