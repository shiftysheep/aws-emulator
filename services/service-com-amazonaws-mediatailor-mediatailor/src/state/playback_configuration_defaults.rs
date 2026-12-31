// SPDX-License-Identifier: CC0-1.0

//! WHAT a playback configuration holds for each of its configuration containers — the
//! one statement of the value the SERVICE applies when the write that stored the
//! configuration named none.
//!
//! MediaTailor's playback configuration is not a bag of the members a caller happened to
//! send: each of its configuration containers describes a setting the ad-insertion
//! workflow applies on every session, so the configuration holds a value for each one
//! whether or not the write named it, and the service's own value is what it holds when
//! the write named none. Every projection of a stored configuration therefore reports
//! every container — the write's echo, the read, and the list item — and a client reading
//! one of them to learn the EFFECTIVE setting finds a value rather than nothing.
//!
//! Where each default comes from, in the model this crate ships
//! (`smithy_query(query="shape",shape="<Shape>",model_path="services/service-com-amazonaws-mediatailor-mediatailor/smithy-model/com-amazonaws-mediatailor-mediatailor.json")`):
//!
//! * a container whose own members are all optional and carry no documented value has no
//!   setting to default — it is held as the EMPTY container, which is what says the
//!   configuration has the setting and nothing is configured in it
//!   ([`CdnConfiguration`], [`Bumper`], [`LivePreRollConfiguration`]);
//! * `AvailSuppression$Mode` is documented "By default, ad suppression is off", so a
//!   configuration whose write named no mode suppresses nothing
//!   ([`DEFAULT_AVAIL_SUPPRESSION_MODE`]);
//! * `AdMarkerPassthrough$Enabled` carries the model's own `@default` of `false`
//!   ([`DEFAULT_AD_MARKER_PASSTHROUGH_ENABLED`]), and `ManifestProcessingRules` holds that
//!   rule whether or not the write named it;
//! * `ClientSideBeaconingConfiguration$ReportingMode` is documented "If you omit
//!   `BeaconingConfiguration` or `ClientSide` entirely, MediaTailor uses `INSIGHTS`"
//!   ([`DEFAULT_CLIENT_SIDE_REPORTING_MODE`]);
//! * `AdConditioningConfiguration$StreamingMediaFileConditioning` is `@required` of the
//!   container, so a configuration stored without the container holds the conditioning
//!   MediaTailor performs unless it is told the ads are preconditioned
//!   ([`DEFAULT_STREAMING_MEDIA_FILE_CONDITIONING`]).

use super::*;

/// `AvailSuppression$Mode` for a configuration whose write named no mode: "By default, ad
/// suppression is off and all ad breaks are filled with ads or slate."
pub const DEFAULT_AVAIL_SUPPRESSION_MODE: &str = "OFF";

/// `AdMarkerPassthrough$Enabled`'s modelled `@default`: the member's `default` is `false`,
/// so a configuration passes no origin ad markers through unless the write enables it.
pub const DEFAULT_AD_MARKER_PASSTHROUGH_ENABLED: bool = false;

/// `ClientSideBeaconingConfiguration$ReportingMode` for a configuration whose write named
/// no client-side beaconing: "If you omit `BeaconingConfiguration` or `ClientSide`
/// entirely, MediaTailor uses `INSIGHTS`."
pub const DEFAULT_CLIENT_SIDE_REPORTING_MODE: &str = "INSIGHTS";

/// `AdConditioningConfiguration$StreamingMediaFileConditioning` for a configuration whose
/// write named no ad conditioning: `TRANSCODE` "indicates that MediaTailor must transcode
/// the ads", `NONE` that "you have already transcoded the ads outside of MediaTailor" —
/// so the value that holds when nothing says the ads are preconditioned is the one that
/// conditions them.
pub const DEFAULT_STREAMING_MEDIA_FILE_CONDITIONING: &str = "TRANSCODE";

/// The CDN settings a configuration is STORED with: the write's own, or the container
/// with nothing configured in it — MediaTailor serves content and ad segments through its
/// own defaults until a rule name is given for either.
pub fn stored_cdn_configuration(requested: Option<CdnConfiguration>) -> CdnConfiguration {
    requested.unwrap_or_default()
}

/// The bumper settings a configuration is STORED with: the write's own, or the container
/// with neither clip configured.
pub fn stored_bumper(requested: Option<Bumper>) -> Bumper {
    requested.unwrap_or_default()
}

/// The pre-roll settings a configuration is STORED with: the write's own, or the
/// container with no pre-roll ad decision server and no duration configured.
pub fn stored_live_pre_roll_configuration(
    requested: Option<LivePreRollConfiguration>,
) -> LivePreRollConfiguration {
    requested.unwrap_or_default()
}

/// The avail-suppression settings a configuration is STORED with: the write's own, with
/// [`DEFAULT_AVAIL_SUPPRESSION_MODE`] for a configuration whose write named no mode —
/// including one that named the other members of the container and no mode.
pub fn stored_avail_suppression(requested: Option<AvailSuppression>) -> AvailSuppression {
    let mut stored = requested.unwrap_or_default();
    if stored.mode.is_none() {
        stored.mode = Some(DEFAULT_AVAIL_SUPPRESSION_MODE.to_string());
    }
    stored
}

/// The manifest-processing rules a configuration is STORED with: the write's own, with
/// the ad-marker passthrough rule at its modelled default for a configuration whose write
/// named no rule.
pub fn stored_manifest_processing_rules(
    requested: Option<ManifestProcessingRules>,
) -> ManifestProcessingRules {
    let mut stored = requested.unwrap_or_default();
    if stored.ad_marker_passthrough.is_none() {
        stored.ad_marker_passthrough = Some(AdMarkerPassthrough {
            enabled: DEFAULT_AD_MARKER_PASSTHROUGH_ENABLED,
        });
    }
    stored
}

/// The beaconing settings a configuration is STORED with: the write's own, with the
/// client-side reporting mode at [`DEFAULT_CLIENT_SIDE_REPORTING_MODE`] for a
/// configuration whose write omitted the container or the `ClientSide` object in it,
/// which is the case the member's own documentation names.
pub fn stored_beaconing_configuration(
    requested: Option<BeaconingConfiguration>,
) -> BeaconingConfiguration {
    let mut stored = requested.unwrap_or_default();
    let client_side = stored
        .client_side
        .get_or_insert_with(ClientSideBeaconingConfiguration::default);
    if client_side.reporting_mode.is_empty() {
        client_side.reporting_mode = DEFAULT_CLIENT_SIDE_REPORTING_MODE.to_string();
    }
    stored
}

/// The ad-conditioning settings a configuration is STORED with: the write's own, with
/// [`DEFAULT_STREAMING_MEDIA_FILE_CONDITIONING`] for a configuration whose write named no
/// conditioning.
pub fn stored_ad_conditioning_configuration(
    requested: Option<AdConditioningConfiguration>,
) -> AdConditioningConfiguration {
    let mut stored = requested.unwrap_or_default();
    if stored.streaming_media_file_conditioning.is_empty() {
        stored.streaming_media_file_conditioning =
            DEFAULT_STREAMING_MEDIA_FILE_CONDITIONING.to_string();
    }
    stored
}
