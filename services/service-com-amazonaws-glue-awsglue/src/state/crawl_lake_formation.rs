// SPDX-License-Identifier: CC0-1.0

//! The CREDENTIALS a crawl reads its Amazon S3 targets with, and what Lake Formation has to
//! grant for a crawler to be written to use its own.
//!
//! # The rule this module implements
//!
//! `LakeFormationConfiguration$UseLakeFormationCredentials` "specifies whether to use Lake
//! Formation credentials for the crawler instead of the IAM role credentials"
//! (`smithy_query(query="shape",shape="LakeFormationConfiguration")`). Such a crawl does not
//! reach its data with the crawler's own role credentials: Lake Formation VENDS the credentials
//! for the registered location, and it vends them to a principal it grants
//! `DATA_LOCATION_ACCESS` on that location. So:
//!
//! * a crawler WRITTEN to use them has to hold that grant on each Amazon S3 location it
//!   targets, and a write that would leave it without one is refused — the crawler would be in
//!   a configuration whose crawl could reach nothing ([`crawl_data_location_refusal`]);
//! * the crawl of such a crawler is then authorized by THAT grant rather than by the role's own
//!   object-store permissions, which is what the crawl's read authorization leaves out of the
//!   decision ([`super::CrawlReadAuthorization::reading_with_vended_credentials`]).
//!
//! # What a refusal has to be grounded in
//!
//! Only what Lake Formation ANSWERED refuses: an emulator with no Lake Formation mounted beside
//! this service, or one that could not answer which locations the role holds, governs nothing
//! that could be refused ([`super::lake_formation::role_data_location_access`] answers `None`
//! there), exactly as a metadata read refuses nothing on an answer it did not get.
//!
//! The work one write costs is bounded on the one factor a caller grows: how many DISTINCT
//! locations a request may have decided about ([`MAX_CHECKED_DATA_LOCATIONS`]).

use super::*;

/// How many DISTINCT Amazon S3 locations one crawler write resolves the data-location grant of.
///
/// CHOSEN, not an AWS quota: `CrawlerTargets$S3Targets` carries no modelled length, so the
/// number of decisions one request can ask for is bounded here — the way
/// [`super::MAX_CHECKED_EVENT_QUEUES`] bounds the event queues of the same targets. A request
/// naming more locations than this is refused for its size rather than resolved.
pub const MAX_CHECKED_DATA_LOCATIONS: usize = 10;

/// Whether `configuration` tells the crawl to read with Lake Formation's own credentials.
///
/// `UseLakeFormationCredentials` is a nullable boolean, so a crawler that carries no
/// configuration, or one carrying it without that member, reads as its role — which is the
/// default the member is "instead of".
#[must_use]
pub fn crawl_uses_lake_formation_credentials(
    configuration: Option<&LakeFormationConfiguration>,
) -> bool {
    configuration.is_some_and(|configuration| {
        configuration.use_lake_formation_credentials == Some(true)
    })
}

/// Every DISTINCT Amazon S3 location the crawl of `targets` would read, in order: the `Path` of
/// each S3 target that names one.
///
/// DEDUPLICATED, for [`crawl_event_queues`]'s reason: the same path named by two targets is one
/// location to decide about.
#[must_use]
pub fn crawl_data_locations(targets: &CrawlerTargets) -> Vec<String> {
    let mut paths: Vec<String> = targets
        .s3_targets
        .iter()
        .flatten()
        .filter_map(|target| target.path.as_deref())
        .filter(|path| !path.trim().is_empty())
        .map(str::to_string)
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

/// The refusal a crawler written to read with Lake Formation's credentials draws when Lake
/// Formation grants its `role` no `DATA_LOCATION_ACCESS` over one of the locations `targets`
/// names, or `None` when every location it names is covered.
///
/// `None` too when Lake Formation said nothing at all, and for a crawler that does not use
/// those credentials: a crawl reading as its role is decided by the role's own documents
/// ([`super::CrawlReadAuthorization`]) and not by Lake Formation.
///
/// The sentence names the location the grant is missing on, because a crawler names several and
/// is refused for one of them
/// ([`super::messages::insufficient_lake_formation_data_location`]).
///
/// Call this with no guard on this service's store held: Lake Formation reads this same Data
/// Catalog to resolve the resources its grants name.
pub async fn crawl_data_location_refusal(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    catalog_id: &str,
    role: &str,
    targets: &CrawlerTargets,
) -> Option<String> {
    let locations = crawl_data_locations(targets);
    if locations.is_empty() {
        return None;
    }
    if locations.len() > MAX_CHECKED_DATA_LOCATIONS {
        return Some(messages::too_many_crawl_data_locations(locations.len()));
    }
    let role_arn = glue_role_reference(role).arn;
    // Boxed: the decision's own state machine is large, and holding it inside a handler's would
    // put another copy of it in every binary that links this crate.
    let access = Box::pin(lake_formation::role_data_location_access(
        ctx, region, catalog_id, &role_arn,
    ))
    .await?;
    locations
        .into_iter()
        .find(|location| !access.covers(location))
        .map(|location| messages::insufficient_lake_formation_data_location(&location))
}
