// SPDX-License-Identifier: CC0-1.0

//! The campaign assets this service stores, and every projection a read reports one
//! through.
//!
//! An asset is "a marketing asset resource within a campaign", and
//! `BatchCreateCampaignAsset` is "the only path by which an asset comes into existence":
//! it instantiates one of the campaign template's blueprints, and a campaign holds at
//! most one asset per blueprint. So an asset record is the blueprint it was instantiated
//! from plus what the partner has since written into that blueprint's slots — nothing is
//! copied out of the catalog into the store, because the catalog is a constant
//! ([`catalog`]) and a blueprint of it is already the pinned, immutable schema
//! `SourceAssetTemplateIdentifier` documents ("an asset's editable field schema is copied
//! from this blueprint at creation and pinned").
//!
//! Assets live under the campaign ([`CampaignRecord::assets`]) rather than in a map of
//! their own, because `CampaignResource` says so: "Campaign assets, their activation
//! tasks and export tasks are not separate resource types. Each lives under a campaign",
//! so an asset reached through another campaign resolves to not-found and an asset is
//! dropped with the campaign that holds it. One asset per blueprint is also what bounds
//! the store: however many calls are made, a campaign holds no more assets than its bound
//! template has blueprints, which is why the create models no quota refusal.
//!
//! What a read of an asset reports about the CAMPAIGN's own settings is deliberately not
//! here: `CampaignAsset$ActivationIssues` carries "what must be fixed on this asset",
//! while "problems with the campaign's own settings ... are reported on
//! `Campaign.ActivationIssues`, not here".

use std::collections::BTreeMap;
use std::time::SystemTime;

use super::*;
use crate::ops::types::{
    ActivationIssue, CampaignAsset, CampaignAssetFieldValue, TemplateFieldValue,
};

/// `CampaignAssetState` of a live asset — a member of
/// [`crate::ops::types::CAMPAIGN_ASSET_STATE_VALUES`]. A campaign is `ACTIVE` while any
/// of its assets is.
pub const CAMPAIGN_ASSET_STATE_ACTIVE: &str = "ACTIVE";

/// `CampaignAssetState` of an asset that is not live — the other member of that enum,
/// and the state a newly instantiated asset carries: `State` "answers exactly one
/// question — is the asset live", and nothing has been handed to a delivery platform for
/// an asset this call has just created.
pub const CAMPAIGN_ASSET_STATE_INACTIVE: &str = "INACTIVE";

/// The `ResourceType` an error about a campaign asset reports — the asset's own shape
/// name in this service's model (`CampaignAsset`), which is how every other resource type
/// this service reports is named.
pub const CAMPAIGN_ASSET_RESOURCE_TYPE: &str = "CampaignAsset";

/// The id prefix of a campaign asset (`ast-` + 13 characters of `[0-9a-z]`, from
/// `CampaignAssetId`'s `@pattern`).
const CAMPAIGN_ASSET_ID_PREFIX: &str = "ast";

/// `ActivationIssue$Code` for a required slot of the asset that carries no value — a
/// member of [`crate::ops::types::CAMPAIGN_ASSET_STATE_REASON_VALUES`], which is "the one
/// per-asset reason vocabulary".
const ASSET_REASON_REQUIRED_FIELD_MISSING: &str = "REQUIRED_FIELD_MISSING";

/// `BatchCreateCampaignAssetError$Code` for an entry naming a blueprint the campaign's
/// bound template does not carry, as that member documents it: "ResourceNotFoundException
/// when the blueprint is not on the campaign's bound template".
pub const ENTRY_ERROR_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// `ConflictException$Reason` for a stop that has to wait for the campaign to complete,
/// as `DeactivateCampaignAsset` names it (`ASSET_NOT_DEACTIVATABLE`) — one of the
/// `SCREAMING_SNAKE_CASE` tokens `ConflictException$Reason` carries.
const CONFLICT_REASON_ASSET_NOT_DEACTIVATABLE: &str = "ASSET_NOT_DEACTIVATABLE";

/// The `CampaignAssetTemplateType`s whose activation ARMS something that happens later —
/// an email's scheduled send, a social post that has not published yet — rather than
/// publishing an artifact other assets and already-sent emails link to. Members of
/// [`crate::ops::types::CAMPAIGN_ASSET_TEMPLATE_TYPE_VALUES`], which is the same
/// vocabulary an asset's `Category` carries.
const WITHDRAWABLE_ASSET_TYPES: &[&str] = &["EMAIL", "SOCIAL_POST"];

/// Whether stopping this asset has to wait for its campaign to complete.
///
/// An asset whose activation published an artifact — a document, a banner, a landing page
/// — is "refused with `ASSET_NOT_DEACTIVATABLE` until the campaign has completed", because
/// its URL has to keep working for everything that linked to it and the partner fixes one
/// in place instead; only once the campaign can activate nothing again is the removal
/// allowed, and then it is permanent. Every other kind arms a later send, which is
/// withdrawn at any point in the run window.
pub fn stop_awaits_campaign_completion(record: &CampaignAssetRecord) -> bool {
    !WITHDRAWABLE_ASSET_TYPES.contains(&record.blueprint.asset_type)
}

/// A stored campaign asset: which blueprint it was instantiated from, whether it is live,
/// and the partner's own copy for each editable slot of that blueprint.
#[derive(Debug, Clone)]
pub struct CampaignAssetRecord {
    /// The minted `CampaignAssetId`, which an activation issue of the campaign names in
    /// `AffectedAssetIds`.
    pub id: String,
    /// The blueprint this asset was instantiated from, pinned at creation. A blueprint of
    /// the catalog is immutable, so holding it is holding the snapshot
    /// `SourceAssetTemplateIdentifier` describes: the asset's category, display name and
    /// field schema are read off it and cannot drift.
    pub blueprint: &'static AssetTemplateSeed,
    /// `CampaignAssetState`, one of
    /// [`crate::ops::types::CAMPAIGN_ASSET_STATE_VALUES`].
    pub state: String,
    /// The partner's current value per pinned field id, as written through
    /// `UpdateCampaignAsset`. Empty at instantiation — "the value is absent while the
    /// field is unfilled" — and never holding a field the blueprint does not carry.
    pub field_values: BTreeMap<String, String>,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
}

impl CampaignAssetRecord {
    /// `SourceAssetTemplateId`: "the asset template this asset was created from", which
    /// is the id of the blueprint pinned on the record.
    pub fn source_asset_template_id(&self) -> &'static str {
        self.blueprint.id
    }

    /// Whether this asset draws on the `CampaignSetting` `setting` — whether any of its
    /// pinned fields shows that setting, which is what makes an unset campaign setting an
    /// activation issue of the CAMPAIGN naming this asset.
    pub fn draws_on(&self, setting: &str) -> bool {
        self.blueprint
            .fields
            .iter()
            .filter_map(|field| field.campaign_setting)
            .any(|shown| shown == setting)
    }
}

impl CampaignRecord {
    /// The asset `asset_id` names, or `None` when this campaign holds none under that id
    /// — which is also the answer for an asset of ANOTHER campaign, because assets live
    /// under the campaign they belong to.
    pub fn asset(&self, asset_id: &str) -> Option<&CampaignAssetRecord> {
        self.assets.iter().find(|asset| asset.id == asset_id)
    }

    /// The asset this campaign already holds for the blueprint `blueprint_id`, or `None`
    /// when it holds none: "a campaign holds at most one asset per blueprint", so this is
    /// what makes a repeat of an entry report the asset that is already present rather
    /// than instantiate a second one.
    pub fn asset_of_blueprint(&self, blueprint_id: &str) -> Option<&CampaignAssetRecord> {
        self.assets
            .iter()
            .find(|asset| asset.source_asset_template_id() == blueprint_id)
    }
}

impl ComAmazonawsPartnercentralmarketingAwspartnerdemandgeneratorState {
    /// Mint a fresh, unused `CampaignAssetId`: `ast-` followed by 13 characters of
    /// `[0-9a-z]`, which is what that shape's `@pattern` admits.
    ///
    /// Drawn through the one minting rule this store states for an id, and re-drawn rather
    /// than ever handing back an id an asset of any campaign already carries.
    pub fn mint_campaign_asset_id(&mut self) -> String {
        loop {
            let id = self.draw_id(CAMPAIGN_ASSET_ID_PREFIX);
            let taken = self.campaigns.values().any(|campaigns| {
                campaigns
                    .values()
                    .any(|campaign| campaign.asset(&id).is_some())
            });
            if !taken {
                return id;
            }
        }
    }
}

/// The asset blueprints the campaign's bound template carries, in the template's own
/// display order, or none when the catalog no longer carries that template.
pub fn campaign_blueprints(record: &CampaignRecord) -> &'static [AssetTemplateSeed] {
    catalog()
        .iter()
        .find(|template| template.id == record.template_id)
        .map_or(&[], |template| template.asset_templates)
}

/// The blueprint of the campaign's bound template that `identifier` names, or `None` when
/// that template carries none under that id — which is the one per-entry failure
/// `BatchCreateCampaignAssetError$Code` documents.
pub fn campaign_blueprint(
    record: &CampaignRecord,
    identifier: &str,
) -> Option<&'static AssetTemplateSeed> {
    campaign_blueprints(record)
        .iter()
        .find(|blueprint| blueprint.id == identifier)
}

/// One asset as it stands the instant it is instantiated from `blueprint`: not live, and
/// with every editable slot unfilled.
pub fn instantiate_asset(
    id: String,
    blueprint: &'static AssetTemplateSeed,
    now: SystemTime,
) -> CampaignAssetRecord {
    CampaignAssetRecord {
        id,
        blueprint,
        state: CAMPAIGN_ASSET_STATE_INACTIVE.to_string(),
        field_values: BTreeMap::new(),
        created_at: now,
        updated_at: now,
    }
}

/// The stored asset as the wire `CampaignAsset` shape, member for member, with
/// `FieldValues` and `ActivationIssues` derived from the record for this reading.
///
/// The members this emulator reports nothing for each say why below: each is a fact about
/// a hand-over to a delivery platform, a composed artifact or a file AWS serves, and this
/// slice holds none of those.
pub fn campaign_asset_shape(
    campaign: &CampaignRecord,
    record: &CampaignAssetRecord,
) -> CampaignAsset {
    CampaignAsset {
        id: record.id.clone(),
        campaign_id: campaign.id.clone(),
        // `CampaignAssetCategory` and `CampaignAssetTemplateType` carry the same values,
        // so an asset's category is its blueprint's own type.
        category: record.blueprint.asset_type.to_string(),
        name: record.blueprint.label.to_string(),
        // "DOCUMENT only": the catalog carries no document blueprint, so no asset of this
        // emulator has a link label.
        link_label: None,
        state: record.state.clone(),
        // "Absent before the first activation": nothing has been handed to a delivery
        // platform for this asset, so there is no hand-over outcome and no delivery event
        // to report.
        last_activation_status: None,
        delivery_status: None,
        delivery_status_reason: None,
        source_asset_template_id: Some(record.source_asset_template_id().to_string()),
        // "SOCIAL_POST only: the platform the post goes to, set from its template": the
        // catalog's blueprints name no platform.
        social_platform: None,
        // "Concrete file format of the finished artifact": no artifact has been composed.
        file_format: None,
        // "Absent until chosen" with `UpdateCampaignAsset`, and with it the send time it
        // governs.
        send_mode: None,
        scheduled_send_at: None,
        field_values: asset_field_values(record),
        // Withheld: a layout preview is a file AWS serves from its own CDN, and this
        // emulator serves no bytes for one (see the template catalog's header).
        layout_previews: None,
        // "Absent for a single-layout asset": every blueprint of the catalog offers one
        // layout.
        layout: None,
        activation_issues: asset_activation_issues(record),
        // "The live public address this asset's activation produced" — this asset has not
        // been activated, so there is no address.
        public_url: None,
        created_at: Some(timestamp(record.created_at)),
        updated_at: Some(timestamp(record.updated_at)),
    }
}

/// The asset's pinned template fields, each paired with the partner's current value, or
/// `None` for an asset "whose blueprint offers none".
///
/// The schema is the blueprint's own field schema — the SAME projection
/// `GetCampaignTemplate` reports it through, so a client reading the form on the template
/// and the form on the asset cannot be told two different things about one slot.
fn asset_field_values(record: &CampaignAssetRecord) -> Option<Vec<CampaignAssetFieldValue>> {
    let fields = record.blueprint.fields;
    (!fields.is_empty()).then(|| {
        fields
            .iter()
            .map(|seed| CampaignAssetFieldValue {
                field: field_shape(seed),
                // A field that shows a campaign setting carries no value on the asset:
                // "read it from the named member of `GetCampaign`'s `Campaign`" — and the
                // store holds a value only for a slot the partner has written.
                value: record
                    .field_values
                    .get(seed.field_id)
                    .map(|value| TemplateFieldValue::Text(value.clone())),
            })
            .collect()
    })
}

/// What must be fixed on this asset before it can be activated: one issue per required
/// slot of its blueprint that carries no value, naming the slot to fix.
///
/// Empty when the asset is ready. A slot that shows a campaign setting is NOT counted
/// here — the partner cannot write it on the asset, and a campaign that has not set it
/// reports that as an activation issue of the campaign.
pub fn asset_activation_issues(record: &CampaignAssetRecord) -> Vec<ActivationIssue> {
    record
        .blueprint
        .fields
        .iter()
        .filter(|seed| seed.required && seed.campaign_setting.is_none())
        .filter(|seed| !record.field_values.contains_key(seed.field_id))
        .map(|seed| ActivationIssue {
            code: ASSET_REASON_REQUIRED_FIELD_MISSING.to_string(),
            // "Most issues name the field to fix in `FieldId`."
            field_id: Some(seed.field_id.to_string()),
            // Neither a campaign setting nor a partner-profile value is at fault: this is
            // an asset-level issue, and `AffectedAssetIds` names "the assets this
            // CAMPAIGN-level issue blocks".
            campaign_setting: None,
            partner_profile_field: None,
            affected_asset_ids: None,
            message: format!(
                "Set {} with UpdateCampaignAsset before activating this asset.",
                seed.label
            ),
        })
        .collect()
}

/// `ResourceNotFoundException` for a `CampaignAssetIdentifier` that names no asset of the
/// campaign the request named — one of another campaign, one of the other catalog, one
/// that was deleted, and one that was never minted.
///
/// The identifier is echoed from the request, which is all that varies.
pub fn campaign_asset_not_found(identifier: &str) -> crate::ops::types::ResourceNotFoundException {
    crate::ops::types::ResourceNotFoundException {
        message: format!("Campaign asset {identifier} does not exist."),
        resource_id: Some(identifier.to_string()),
        resource_type: Some(CAMPAIGN_ASSET_RESOURCE_TYPE.to_string()),
    }
}

/// `ConflictException` for a stop of an asset whose activation published something other
/// assets and already-sent emails link to, while its campaign can still activate it again.
///
/// The campaign is named beside the asset, because the campaign completing is what lifts
/// the refusal, and the partner's way through until then is to update the asset and
/// activate it again, which keeps its URL.
pub fn asset_not_deactivatable(
    asset_id: &str,
    campaign_id: &str,
) -> crate::ops::types::ConflictException {
    crate::ops::types::ConflictException {
        message: format!(
            "Campaign asset {asset_id} cannot be deactivated until campaign {campaign_id} has \
             completed. Update it and activate it again to change what it published."
        ),
        resource_id: Some(asset_id.to_string()),
        resource_type: Some(CAMPAIGN_ASSET_RESOURCE_TYPE.to_string()),
        reason: Some(CONFLICT_REASON_ASSET_NOT_DEACTIVATABLE.to_string()),
    }
}

/// The per-entry failure `BatchCreateCampaignAsset` reports for an entry naming a
/// blueprint the campaign's bound template does not carry.
///
/// A whole-request error is not thrown for it: "per-entry failures ride in the response's
/// `Errors` list with a 200".
pub fn entry_blueprint_not_found(
    identifier: &str,
    template_id: &str,
) -> crate::ops::types::BatchCreateCampaignAssetError2 {
    crate::ops::types::BatchCreateCampaignAssetError2 {
        source_asset_template_id: identifier.to_string(),
        code: ENTRY_ERROR_RESOURCE_NOT_FOUND.to_string(),
        message: format!(
            "Asset template {identifier} is not on campaign template {template_id}."
        ),
    }
}
