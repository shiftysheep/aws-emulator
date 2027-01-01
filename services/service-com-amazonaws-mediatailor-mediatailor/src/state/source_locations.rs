// SPDX-License-Identifier: CC0-1.0

//! The source locations this service holds, and how a read of one reports it.
//!
//! A source location is "a container for sources" that "defines the host server
//! URL" the sources under it are fetched from
//! (`smithy_query(query="shape",shape="SourceLocation",model_path="services/service-com-amazonaws-mediatailor-mediatailor/smithy-model/com-amazonaws-mediatailor-mediatailor.json")`),
//! so it is a RESOURCE persisted under its `SourceLocationName` — the identifier
//! `POST /sourceLocation/{SourceLocationName}` creates it under and every other
//! source-location route addresses it by. This module owns the stored record and
//! the one rendering of it, so the create response, the read response and the
//! list item cannot drift apart.

use std::collections::BTreeSet;

use super::*;

/// The number of source locations this emulator will hold at once.
///
/// As with [`MAX_CHANNELS`] this figure is CHOSEN, not AWS's: its purpose is
/// that the store cannot grow without bound on request-chosen names, and that
/// the ceiling is reached through the service's modelled client error rather
/// than by exhausting memory. `DeleteSourceLocation` releases capacity.
pub const MAX_SOURCE_LOCATIONS: usize = 500;

/// The number of segment delivery configurations one source location carries.
///
/// `SegmentDeliveryConfigurations` is a caller-sized list and the model declares
/// no `length` constraint on it, so this figure is CHOSEN too: its purpose is
/// that one stored source location cannot grow without bound. It is far above
/// any real source location's set.
pub const MAX_SEGMENT_DELIVERY_CONFIGURATIONS: usize = 20;

/// How this service states that the source location a request addresses does not
/// exist.
///
/// Like the channel sentence ([`CHANNEL_NOT_FOUND_MESSAGE`]) and unlike the
/// playback-configuration one, this sentence has NO variable part: it states
/// that the source location the request named does not exist, and the caller
/// already knows which name it sent. Every source-location route that addresses
/// a stored source location by name answers a miss with it — the read, the
/// update, and the create of a source in a container that is not there — and it
/// is returned through [`crate::scaffolded::Scaffolded::not_found`], the
/// service's HTTP 404.
pub const SOURCE_LOCATION_NOT_FOUND_MESSAGE: &str = "The specified source-location doesn't exist.";

/// One persisted source location: the members the request carried, plus the
/// fields the service derives when it mints it (its ARN and its two instants).
///
/// `Tags` is deliberately NOT here: tags live once, in
/// [`ComAmazonawsMediatailorMediatailorState::tags_by_arn`], keyed by this
/// record's `arn`.
#[derive(Debug, Clone)]
pub struct SourceLocationRecord {
    pub name: String,
    pub arn: String,
    pub creation_time: ::aws_smithy_types::DateTime,
    pub last_modified_time: ::aws_smithy_types::DateTime,
    /// Required of every source location: it carries the `BaseUrl` of "the
    /// source location host server".
    pub http_configuration: HttpConfiguration,
    pub access_configuration: Option<AccessConfiguration>,
    pub default_segment_delivery_configuration: Option<DefaultSegmentDeliveryConfiguration>,
    /// The segment delivery configurations the request configured, and nothing
    /// for a source location configured with none: the member names the
    /// configurations the source location HAS, so a read reports exactly the set
    /// that was stored.
    pub segment_delivery_configurations: Option<Vec<SegmentDeliveryConfiguration>>,
}

/// Renders a stored source location into one of the wire shapes the model
/// declares for it.
///
/// `CreateSourceLocationResponse`, `DescribeSourceLocationResponse` and the
/// `SourceLocation` list item carry the same members, so each is the stored
/// record viewed through a different generated struct — one rendering for all of
/// them is what keeps the create response, the read response and the list item
/// from drifting apart. The list item declares three of those members REQUIRED,
/// so it is rendered beside the others rather than through the same struct
/// literal.
pub trait SourceLocationView: Sized {
    fn from_record(record: &SourceLocationRecord, tags: HashMap<String, String>) -> Self;
}

macro_rules! impl_source_location_view {
    ($($shape:ty),+ $(,)?) => {
        $(impl SourceLocationView for $shape {
            fn from_record(
                record: &SourceLocationRecord,
                tags: HashMap<String, String>,
            ) -> Self {
                Self {
                    source_location_name: Some(record.name.clone()),
                    arn: Some(record.arn.clone()),
                    creation_time: Some(record.creation_time),
                    last_modified_time: Some(record.last_modified_time),
                    http_configuration: Some(record.http_configuration.clone()),
                    access_configuration: record.access_configuration.clone(),
                    default_segment_delivery_configuration: record
                        .default_segment_delivery_configuration
                        .clone(),
                    segment_delivery_configurations: record
                        .segment_delivery_configurations
                        .clone(),
                    // Always present: the tag map, empty for an untagged source
                    // location.
                    tags: Some(tags),
                }
            }
        })+
    };
}

impl_source_location_view!(
    CreateSourceLocationOutput,
    DescribeSourceLocationOutput,
    // The update answers with the record it left behind: the shape declares the
    // create response's member set, so what a caller reads back from the update
    // is what the following read reports.
    UpdateSourceLocationOutput,
);

/// The list item, whose `Arn`, `HttpConfiguration` and `SourceLocationName` the
/// model declares REQUIRED — every stored source location has all three, so they
/// are rendered from the same record, unwrapped.
impl SourceLocationView for SourceLocation {
    fn from_record(record: &SourceLocationRecord, tags: HashMap<String, String>) -> Self {
        Self {
            source_location_name: record.name.clone(),
            arn: record.arn.clone(),
            creation_time: Some(record.creation_time),
            last_modified_time: Some(record.last_modified_time),
            http_configuration: record.http_configuration.clone(),
            access_configuration: record.access_configuration.clone(),
            default_segment_delivery_configuration: record
                .default_segment_delivery_configuration
                .clone(),
            segment_delivery_configurations: record.segment_delivery_configurations.clone(),
            tags: Some(tags),
        }
    }
}

impl ComAmazonawsMediatailorMediatailorState {
    /// Whether one more source location can be stored: the store holds at most
    /// [`MAX_SOURCE_LOCATIONS`] of them, and `DeleteSourceLocation` releases
    /// capacity.
    pub fn can_hold_source_location(&self) -> bool {
        self.source_locations.len() < MAX_SOURCE_LOCATIONS
    }
}

/// Why a `BaseUrl` that MediaTailor documents as carrying a protocol cannot be
/// stored, or `None` when it can.
///
/// `HttpConfiguration$BaseUrl` is "[t]he base URL for the source location host
/// server. This string must include the protocol, such as https://", and
/// `DefaultSegmentDeliveryConfiguration$BaseUrl` is "[t]he hostname of the
/// server that will be used to serve segments. This string must include the
/// protocol, such as https://" — so a value that names no protocol addresses no
/// host server. `SegmentDeliveryConfiguration$BaseUrl` is documented the other
/// way ("The URL can be absolute or relative"), so it is NOT held to this rule.
/// `member` names the member in the refusal, the way the boundary validator
/// names one.
pub fn base_url_violation(member: &str, base_url: &str) -> Option<String> {
    (!base_url.contains(PROTOCOL_SEPARATOR)).then(|| {
        format!("{member} must include the protocol, such as https://: {base_url}")
    })
}

/// What separates a URL's protocol from the rest of it, as the documented
/// example `https://` carries it.
const PROTOCOL_SEPARATOR: &str = "://";

/// Why the source location this request would store cannot be held, or `None`
/// when it can.
///
/// One stored source location must not be unbounded in the size a caller chooses
/// for it, so the caller-sized list is held to [`MAX_SEGMENT_DELIVERY_CONFIGURATIONS`];
/// the two members documented as carrying a protocol are held to that; and a
/// segment delivery configuration's `Name` is "[a] unique identifier used to
/// distinguish between multiple segment delivery configurations in a source
/// location", so two of them cannot share one. The caller words the refusal with
/// its own modelled error.
pub fn stored_source_location_violation(
    http_configuration: &HttpConfiguration,
    default_segment_delivery_configuration: Option<&DefaultSegmentDeliveryConfiguration>,
    segment_delivery_configurations: Option<&Vec<SegmentDeliveryConfiguration>>,
) -> Option<String> {
    if let Some(violation) = base_url_violation(
        "HttpConfiguration.BaseUrl",
        &http_configuration.base_url,
    ) {
        return Some(violation);
    }
    if let Some(base_url) = default_segment_delivery_configuration.and_then(|configuration| {
        configuration.base_url.as_deref()
    }) {
        if let Some(violation) =
            base_url_violation("DefaultSegmentDeliveryConfiguration.BaseUrl", base_url)
        {
            return Some(violation);
        }
    }
    let configurations = segment_delivery_configurations?;
    if configurations.len() > MAX_SEGMENT_DELIVERY_CONFIGURATIONS {
        return Some(format!(
            "a source location carries at most {MAX_SEGMENT_DELIVERY_CONFIGURATIONS} segment \
             delivery configurations, and this request carries {}",
            configurations.len()
        ));
    }
    let mut names: BTreeSet<&str> = BTreeSet::new();
    for configuration in configurations {
        let Some(name) = configuration.name.as_deref() else {
            continue;
        };
        if !names.insert(name) {
            return Some(format!(
                "each segment delivery configuration of a source location has its own Name, and \
                 {name} names more than one"
            ));
        }
    }
    None
}
