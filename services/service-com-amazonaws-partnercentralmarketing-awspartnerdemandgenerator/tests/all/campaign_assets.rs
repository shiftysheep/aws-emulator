// SPDX-License-Identifier: CC0-1.0

//! A campaign's assets, over this service's own `rpcv2Cbor` wire.
//!
//! Every assertion here goes through `MultiServiceRouter::dispatch`, so it exercises the
//! same path a real SDK client takes: routing, deserialization, boundary constraint
//! validation, the handler, and error rendering.
//!
//! The rules under test, each over a SET of inputs rather than one request:
//!
//! * `BatchCreateCampaignAsset` instantiates each entry's blueprint of the campaign's OWN
//!   bound template as an asset of that campaign, minting an `Id` of the modelled form,
//!   and reports every asset that exists as a result in `Successful`;
//! * an entry naming a blueprint that template does not carry is a PER-ENTRY failure —
//!   `ResourceNotFoundException` in `Errors` with a 200 — and the other entries still
//!   take effect;
//! * a campaign holds at most one asset per blueprint, so a repeat of an entry reports
//!   the asset already present and instantiates no second one;
//! * `GetCampaignAsset` rebuilds the asset from the stored record — its category, display
//!   name, pinned field schema and the activation issues derived from that record — and
//!   is authorized on the campaign;
//! * a whole-request failure (a campaign that does not exist, a repeated entry
//!   identifier, a campaign whose run window has closed) writes nothing;
//! * the campaign's own `ActivationIssues` follow its assets: a campaign setting an asset
//!   draws on and the campaign has not set is reported against that asset.
//!
//! The catalog is the fixture for which blueprints a campaign has and what each one
//! offers: every expectation is read off `state::catalog()` rather than restated here, so
//! a row cannot quietly describe a template the emulator does not serve.

use std::collections::BTreeSet;

use service_com_amazonaws_partnercentralmarketing_awspartnerdemandgenerator::ops::types::{
    BatchCreateCampaignAssetEntry, BatchCreateCampaignAssetInput, BatchCreateCampaignAssetOutput,
    CampaignAsset, GetCampaignAssetInput, GetCampaignAssetOutput,
    BATCH_CREATE_CAMPAIGN_ASSET_INPUT_SCHEMA, GET_CAMPAIGN_ASSET_INPUT_SCHEMA,
};
use service_com_amazonaws_partnercentralmarketing_awspartnerdemandgenerator::state;

use super::campaign_lifecycle::{
    assert_envelope, assert_refusal, close_run_window, create_input, created_id, effective_templates,
    expected_arn, read_campaign, Answer, Emulator, CATALOG, OTHER_CATALOG,
};

/// An identifier of the modelled `Identifier` form that no blueprint of any template
/// carries, for the entries that must fail per entry rather than refuse the request.
const UNKNOWN_BLUEPRINT: &str = "no-such-asset-template";

/// A second one, so a request can be shown to report one failure per failing entry.
const OTHER_UNKNOWN_BLUEPRINT: &str = "another-missing-asset-template";

/// A `CampaignId` of the modelled form that nothing minted.
const UNMINTED_CAMPAIGN_ID: &str = "camp-0000000000001";

/// `CampaignAssetState` of an asset that is not live, which is what a newly instantiated
/// asset carries (`smithy_query(query="shape",shape="CampaignAssetState")`: `ACTIVE` or
/// `INACTIVE`, answering "is the asset live").
const INACTIVE: &str = "INACTIVE";

/// `ActivationIssue$Code` for a required slot of the asset that carries no value — a
/// member of `CampaignAssetStateReason`.
const REQUIRED_FIELD_MISSING: &str = "REQUIRED_FIELD_MISSING";

/// `BatchCreateCampaignAssetError$Code` for an entry naming a blueprint the campaign's
/// bound template does not carry, as that member documents
/// (`smithy_query(query="doc",shape="BatchCreateCampaignAssetError",member="Code")`).
const ENTRY_NOT_FOUND: &str = "ResourceNotFoundException";

/// Whether `id` has the modelled `CampaignAssetId` form, `^ast-[0-9a-z]{13}$`
/// (`smithy_query(query="shape",shape="CampaignAssetId")`).
fn is_campaign_asset_id(id: &str) -> bool {
    id.strip_prefix("ast-").is_some_and(|suffix| {
        suffix.chars().count() == 13
            && suffix
                .chars()
                .all(|character| character.is_ascii_digit() || character.is_ascii_lowercase())
    })
}

/// `BatchCreateCampaignAsset` for one campaign, with one entry per named blueprint.
pub(crate) async fn batch_create(
    emulator: &Emulator,
    catalog: &str,
    identifier: &str,
    sources: &[String],
) -> Answer {
    emulator
        .call(
            "BatchCreateCampaignAsset",
            BATCH_CREATE_CAMPAIGN_ASSET_INPUT_SCHEMA,
            &BatchCreateCampaignAssetInput {
                catalog: catalog.to_string(),
                campaign_identifier: identifier.to_string(),
                entries: sources
                    .iter()
                    .map(|source| BatchCreateCampaignAssetEntry {
                        source_asset_template_identifier: source.clone(),
                    })
                    .collect(),
            },
        )
        .await
}

/// `GetCampaignAsset` for one asset of one campaign.
async fn get_asset(
    emulator: &Emulator,
    catalog: &str,
    identifier: &str,
    asset_id: &str,
) -> Answer {
    emulator
        .call(
            "GetCampaignAsset",
            GET_CAMPAIGN_ASSET_INPUT_SCHEMA,
            &GetCampaignAssetInput {
                catalog: catalog.to_string(),
                campaign_identifier: identifier.to_string(),
                campaign_asset_identifier: asset_id.to_string(),
            },
        )
        .await
}

/// The asset a read reports, failing the case when the read is refused.
pub(crate) async fn read_asset(
    emulator: &Emulator,
    case: &str,
    campaign_id: &str,
    asset_id: &str,
) -> CampaignAsset {
    let answered = get_asset(emulator, CATALOG, campaign_id, asset_id).await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: GetCampaignAsset({asset_id}) expected 200, got {} with body {}",
        answered.status,
        answered.render()
    );
    answered.output::<GetCampaignAssetOutput>(case).asset
}

/// The ids of the assets the STORE holds for one campaign, in the order they were
/// instantiated — what a call persisted, read beside what it reported.
fn stored_asset_ids(emulator: &Emulator, campaign_id: &str) -> Vec<String> {
    let store =
        state::service_state(&*emulator.engine).expect("the service's store is mounted here");
    let guard = store.lock();
    guard
        .campaign(CATALOG, campaign_id)
        .map(|campaign| {
            campaign
                .assets
                .iter()
                .map(|asset| asset.id.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// One row of the instantiation table: which template the campaign is created from, which
/// of that template's blueprints the request names (by position, so the row cannot name a
/// blueprint the catalog does not carry), and which identifiers it names that no blueprint
/// carries.
struct InstantiationCase {
    case: &'static str,
    /// Which effective template of the catalog, by position.
    template: usize,
    blueprints: &'static [usize],
    unknown: &'static [&'static str],
}

#[tokio::test]
async fn assets_are_instantiated_from_the_campaigns_own_blueprints() {
    // The rows differ along what the rule generalises over: which template the campaign
    // is bound to (so which blueprints it has, of which categories, with which fields),
    // how many of them one request names, the ORDER it names them in, and how many
    // entries name no blueprint of that template at all.
    let cases = [
        InstantiationCase {
            case: "one blueprint of the template",
            template: 0,
            blueprints: &[0],
            unknown: &[],
        },
        InstantiationCase {
            case: "every blueprint, in the template's own order",
            template: 1,
            blueprints: &[0, 1],
            unknown: &[],
        },
        InstantiationCase {
            case: "every blueprint, named in reverse",
            template: 2,
            blueprints: &[1, 0],
            unknown: &[],
        },
        InstantiationCase {
            case: "a blueprint beside one the template does not carry",
            template: 3,
            blueprints: &[0],
            unknown: &[UNKNOWN_BLUEPRINT],
        },
        InstantiationCase {
            case: "only identifiers no blueprint carries",
            template: 4,
            blueprints: &[],
            unknown: &[UNKNOWN_BLUEPRINT, OTHER_UNKNOWN_BLUEPRINT],
        },
        InstantiationCase {
            case: "the last template, with a failing entry between two good ones",
            template: 5,
            blueprints: &[0, 1],
            unknown: &[UNKNOWN_BLUEPRINT],
        },
    ];

    let emulator = Emulator::new();
    let templates = effective_templates();
    for row in cases {
        let case = row.case;
        let template = *templates
            .get(row.template)
            .unwrap_or_else(|| panic!("case {case:?}: the catalog has no template {}", row.template));
        let named: Vec<&'static state::AssetTemplateSeed> = row
            .blueprints
            .iter()
            .map(|position| {
                template.asset_templates.get(*position).unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: template {} carries no blueprint {position}",
                        template.id
                    )
                })
            })
            .collect();
        let mut sources: Vec<String> = named
            .iter()
            .map(|blueprint| blueprint.id.to_string())
            .collect();
        sources.extend(row.unknown.iter().map(|unknown| (*unknown).to_string()));

        let campaign_id = created_id(&emulator, case, &create_input(case, template.id)).await;
        assert!(
            read_campaign(&emulator, case, &campaign_id)
                .await
                .activation_issues
                .is_empty(),
            "case {case:?}: a campaign with no assets reports no activation issue"
        );

        let answered = batch_create(&emulator, CATALOG, &campaign_id, &sources).await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: expected 200, got {} with body {}",
            answered.status,
            answered.render()
        );
        assert_envelope(case, &answered);
        let output = answered.output::<BatchCreateCampaignAssetOutput>(case);
        let successful = output.successful.clone().unwrap_or_default();
        assert_eq!(
            successful.len(),
            named.len(),
            "case {case:?}: expected one result per blueprint of the template, got {:?}",
            output.successful
        );

        // Every failing entry rides in `Errors` with a 200, keyed by its own identifier.
        let failed: Vec<(&str, &str)> = output
            .errors
            .iter()
            .map(|error| (error.source_asset_template_id.as_str(), error.code.as_str()))
            .collect();
        let expected_failures: Vec<(&str, &str)> = row
            .unknown
            .iter()
            .map(|unknown| (*unknown, ENTRY_NOT_FOUND))
            .collect();
        assert_eq!(
            failed, expected_failures,
            "case {case:?}: expected one not-found entry per identifier no blueprint carries, \
             got {:?}",
            output.errors
        );
        for error in &output.errors {
            assert_eq!(
                error.message,
                format!(
                    "Asset template {} is not on campaign template {}.",
                    error.source_asset_template_id, template.id
                ),
                "case {case:?}: the entry failure names the blueprint and the bound template, \
                 got {:?}",
                error.message
            );
        }

        let mut created: Vec<String> = Vec::new();
        for blueprint in &named {
            let result = successful
                .iter()
                .find(|result| result.source_asset_template_id == blueprint.id)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: no result for blueprint {}, got {successful:?}",
                        blueprint.id
                    )
                });
            assert!(
                is_campaign_asset_id(&result.id),
                "case {case:?}: expected a CampaignAssetId of the modelled form, got {:?}",
                result.id
            );
            assert!(
                result.layout.is_none(),
                "case {case:?}: a single-layout blueprint reports no layout choice, got {:?}",
                result.layout
            );
            created.push(result.id.clone());

            // The asset is read back through the operation that reports one.
            let asset = read_asset(&emulator, case, &campaign_id, &result.id).await;
            assert_eq!(
                (
                    asset.id.as_str(),
                    asset.campaign_id.as_str(),
                    asset.category.as_str(),
                    asset.name.as_str(),
                    asset.state.as_str(),
                    asset.source_asset_template_id.as_deref(),
                ),
                (
                    result.id.as_str(),
                    campaign_id.as_str(),
                    blueprint.asset_type,
                    blueprint.label,
                    INACTIVE,
                    Some(blueprint.id),
                ),
                "case {case:?}: the asset must report the blueprint it was instantiated from, \
                 got {asset:?}"
            );
            assert!(
                asset.created_at.is_some() && asset.updated_at.is_some(),
                "case {case:?}: a stored asset reports when it was created and last changed, \
                 got {asset:?}"
            );

            // The pinned field schema: every slot the blueprint offers, in its own order,
            // each with no value, because nothing has been written into the asset yet.
            let field_values = asset
                .field_values
                .clone()
                .unwrap_or_else(|| panic!("case {case:?}: expected the pinned fields, got none"));
            let reported: Vec<&str> = field_values
                .iter()
                .map(|value| value.field.field_id.as_str())
                .collect();
            let pinned: Vec<&str> = blueprint
                .fields
                .iter()
                .map(|field| field.field_id)
                .collect();
            assert_eq!(
                reported, pinned,
                "case {case:?}: the asset pins its blueprint's own fields, got {reported:?}"
            );
            assert!(
                field_values.iter().all(|value| value.value.is_none()),
                "case {case:?}: an unfilled slot carries no value, got {field_values:?}"
            );

            // The issues are derived from the record: one per required slot that carries
            // no value, and none for a slot the partner sets on the CAMPAIGN instead.
            let blocked: Vec<&str> = asset
                .activation_issues
                .iter()
                .map(|issue| issue.field_id.as_deref().unwrap_or_default())
                .collect();
            let expected_blocked: Vec<&str> = blueprint
                .fields
                .iter()
                .filter(|field| field.required && field.campaign_setting.is_none())
                .map(|field| field.field_id)
                .collect();
            assert_eq!(
                blocked, expected_blocked,
                "case {case:?}: expected an issue per unfilled required slot, got {:?}",
                asset.activation_issues
            );
            assert!(
                asset
                    .activation_issues
                    .iter()
                    .all(|issue| issue.code == REQUIRED_FIELD_MISSING
                        && issue.campaign_setting.is_none()),
                "case {case:?}: an asset-level issue names no campaign setting, got {:?}",
                asset.activation_issues
            );
        }

        assert_eq!(
            created.iter().collect::<BTreeSet<_>>().len(),
            created.len(),
            "case {case:?}: each asset is minted its own id, got {created:?}"
        );
        assert_eq!(
            stored_asset_ids(&emulator, &campaign_id),
            created,
            "case {case:?}: the store holds exactly the assets the call reported"
        );

        // The campaign's own issues follow its assets: a setting one of them draws on and
        // the campaign has not set is reported against that asset.
        let campaign = read_campaign(&emulator, case, &campaign_id).await;
        for (blueprint, asset_id) in named.iter().zip(&created) {
            for setting in blueprint
                .fields
                .iter()
                .filter_map(|field| field.campaign_setting)
            {
                let issue = campaign
                    .activation_issues
                    .iter()
                    .find(|issue| issue.campaign_setting.as_deref() == Some(setting))
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: expected a campaign issue for {setting}, got {:?}",
                            campaign.activation_issues
                        )
                    });
                assert!(
                    issue
                        .affected_asset_ids
                        .as_ref()
                        .is_some_and(|affected| affected.contains(asset_id)),
                    "case {case:?}: the issue for {setting} must name the asset it blocks, \
                     got {issue:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_repeated_blueprint_reports_the_asset_already_present() {
    let emulator = Emulator::new();
    // The rows differ along which of the campaign's blueprints the first call named and
    // which the second one does: a blueprint already instantiated is reported again with
    // the same id, and one named for the first time is instantiated beside it.
    for (case, template_position, first, second) in [
        ("the same single blueprint twice", 0usize, vec![0usize], vec![0usize]),
        ("one blueprint, then both", 1, vec![0], vec![0, 1]),
        ("both blueprints, then both again", 2, vec![0, 1], vec![1, 0]),
    ] {
        let templates = effective_templates();
        let template = templates[template_position];
        let sources = |positions: &[usize]| -> Vec<String> {
            positions
                .iter()
                .map(|position| template.asset_templates[*position].id.to_string())
                .collect()
        };
        let campaign_id = created_id(&emulator, case, &create_input(case, template.id)).await;

        let first_answer = batch_create(&emulator, CATALOG, &campaign_id, &sources(&first)).await;
        assert_eq!(
            first_answer.status,
            200,
            "case {case:?}: the first call expected 200, got {}",
            first_answer.render()
        );
        let first_output = first_answer.output::<BatchCreateCampaignAssetOutput>(case);
        let minted: Vec<(String, String)> = first_output
            .successful
            .unwrap_or_default()
            .into_iter()
            .map(|result| (result.source_asset_template_id, result.id))
            .collect();

        let repeated = batch_create(&emulator, CATALOG, &campaign_id, &sources(&second)).await;
        assert_eq!(
            repeated.status,
            200,
            "case {case:?}: the repeat expected 200, got {}",
            repeated.render()
        );
        let repeated_output = repeated.output::<BatchCreateCampaignAssetOutput>(case);
        let reported = repeated_output.successful.unwrap_or_default();
        assert_eq!(
            reported.len(),
            second.len(),
            "case {case:?}: every entry of the repeat reports the asset that exists, got \
             {reported:?}"
        );
        for (source, id) in &minted {
            if let Some(again) = reported
                .iter()
                .find(|result| &result.source_asset_template_id == source)
            {
                assert_eq!(
                    &again.id, id,
                    "case {case:?}: the blueprint {source} must report the asset already present"
                );
            }
        }
        assert!(
            repeated_output.errors.is_empty(),
            "case {case:?}: an entry naming a blueprint of the template does not fail, got {:?}",
            repeated_output.errors
        );

        // At most one asset per blueprint: the store holds one per DISTINCT blueprint
        // named across both calls, however often it was named.
        let distinct: BTreeSet<usize> = first.iter().chain(second.iter()).copied().collect();
        assert_eq!(
            stored_asset_ids(&emulator, &campaign_id).len(),
            distinct.len(),
            "case {case:?}: expected one asset per blueprint named, got {:?}",
            stored_asset_ids(&emulator, &campaign_id)
        );
    }
}

#[tokio::test]
async fn a_whole_request_failure_writes_nothing() {
    let emulator = Emulator::new();
    let template = effective_templates()[0];
    let blueprint = template.asset_templates[0].id.to_string();
    let campaign_id = created_id(&emulator, "a campaign to refuse against", &create_input("refusals", template.id))
        .await;

    // The identifiers that name no campaign of this catalog: one of a form this service
    // mints but never minted, the campaign's own id in the other catalog, its ARN read in
    // the other catalog, and an id this store no longer holds.
    let deleted = created_id(&emulator, "a campaign to delete", &create_input("deleted", template.id)).await;
    assert_eq!(
        emulator.delete(CATALOG, &deleted).await.status,
        200,
        "the campaign is deleted before it is named"
    );
    for (case, catalog, identifier) in [
        ("an id nothing minted", CATALOG, UNMINTED_CAMPAIGN_ID.to_string()),
        ("a campaign of the other catalog", OTHER_CATALOG, campaign_id.clone()),
        (
            "an ARN read in the other catalog",
            CATALOG,
            expected_arn(OTHER_CATALOG, &campaign_id),
        ),
        ("a campaign that was deleted", CATALOG, deleted.clone()),
    ] {
        let refused = batch_create(
            &emulator,
            catalog,
            &identifier,
            std::slice::from_ref(&blueprint),
        )
        .await;
        assert_refusal(
            case,
            &refused,
            404,
            "ResourceNotFoundException",
            &format!("Campaign {identifier} does not exist."),
        );
    }

    // "MUST be unique across the request's entries": a repeat inside ONE request is
    // refused, because a campaign holds at most one asset per blueprint.
    let repeated = batch_create(
        &emulator,
        CATALOG,
        &campaign_id,
        &[blueprint.clone(), blueprint.clone()],
    )
    .await;
    assert_refusal(
        "one identifier named twice in one request",
        &repeated,
        400,
        "ValidationException",
        &format!(
            "SourceAssetTemplateIdentifier {blueprint} is named by more than one entry; a \
             campaign holds at most one asset per asset template."
        ),
    );
    assert!(
        stored_asset_ids(&emulator, &campaign_id).is_empty(),
        "a refused request instantiates nothing"
    );

    // A campaign whose run window has closed is completed and cannot be changed.
    let closed_on = close_run_window(&emulator, &campaign_id);
    let refused = batch_create(
        &emulator,
        CATALOG,
        &campaign_id,
        std::slice::from_ref(&blueprint),
    )
    .await;
    assert_refusal(
        "a campaign whose window has closed",
        &refused,
        409,
        "ConflictException",
        &format!(
            "Campaign {campaign_id} completed after its EndOn of {closed_on} and cannot be \
             changed."
        ),
    );
    assert!(
        stored_asset_ids(&emulator, &campaign_id).is_empty(),
        "a refused request instantiates nothing"
    );
}

#[tokio::test]
async fn a_read_of_an_asset_is_authorized_on_its_campaign() {
    let emulator = Emulator::new();
    let template = effective_templates()[0];
    let blueprint = template.asset_templates[0].id.to_string();
    let owner = created_id(&emulator, "the owning campaign", &create_input("owner", template.id)).await;
    let other = created_id(&emulator, "another campaign", &create_input("other", template.id)).await;
    let created = batch_create(&emulator, CATALOG, &owner, &[blueprint])
        .await
        .output::<BatchCreateCampaignAssetOutput>("the owning campaign")
        .successful
        .unwrap_or_default();
    let asset_id = created
        .first()
        .map(|result| result.id.clone())
        .expect("one asset was instantiated");

    // An asset lives UNDER a campaign, so every way of naming it from somewhere else
    // answers that it does not exist.
    for (case, catalog, identifier) in [
        ("another campaign of the same catalog", CATALOG, other.clone()),
        ("the owning campaign in the other catalog", OTHER_CATALOG, owner.clone()),
        ("a campaign nothing minted", CATALOG, UNMINTED_CAMPAIGN_ID.to_string()),
    ] {
        let answered = get_asset(&emulator, catalog, &identifier, &asset_id).await;
        assert_eq!(
            answered.status,
            404,
            "case {case:?}: expected 404, got {} with body {}",
            answered.status,
            answered.render()
        );
    }

    // A well-formed asset id nothing minted is absent on a campaign that does exist.
    assert_refusal(
        "an asset id nothing minted",
        &get_asset(&emulator, CATALOG, &owner, "ast-0000000000001").await,
        404,
        "ResourceNotFoundException",
        "Campaign asset ast-0000000000001 does not exist.",
    );

    // And the asset goes with its campaign: "its tags are removed with it", and so are the
    // assets that live under it.
    assert_eq!(
        emulator.delete(CATALOG, &owner).await.status,
        200,
        "the owning campaign is deleted"
    );
    let answered = get_asset(&emulator, CATALOG, &owner, &asset_id).await;
    assert_eq!(
        answered.status,
        404,
        "an asset of a deleted campaign is gone with it, got {} with body {}",
        answered.status,
        answered.render()
    );
}
