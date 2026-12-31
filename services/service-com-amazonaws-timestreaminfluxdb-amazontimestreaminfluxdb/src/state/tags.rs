// SPDX-License-Identifier: CC0-1.0

//! The tag slice of this service's state: how an ARN resolves to a stored record, and
//! the tag set that record carries.
//!
//! Tags are NOT a collection of their own — every taggable record already owns its
//! `tags` map (a create request's `tags` land there), so the three tagging operations
//! read and write the resource's own record and a deleted resource takes its tags with
//! it. What they share, and what lives here, is the resolution step: an `Arn` names one
//! resource of one kind, and only a record this account and Region actually holds is
//! taggable.
//!
//! Resolution is in two steps, and the two are different claims about the request: a
//! string that is no ADDRESS of this service ([`parse_resource_arn`]) names nothing it
//! could hold, so it is refused as request validation, while an address this endpoint
//! holds no record for is reported as the resource that is not there.

use std::collections::BTreeMap;

use crate::scaffolded::Scaffolded;

use super::{
    ComAmazonawsTimestreaminfluxdbAmazontimestreaminfluxdbState, ARN_NAMESPACE,
    RESOURCE_TYPE_DB_CLUSTER, RESOURCE_TYPE_DB_INSTANCE, RESOURCE_TYPE_DB_PARAMETER_GROUP,
};

/// The `resourceType` this service reports on `ResourceNotFoundException` for a DB
/// backup.
///
/// Like [`super::RESOURCE_TYPE_DB_PARAMETER_GROUP`], the member is modelled as a plain
/// `String` rather than as the `ResourceType` enum, so a backup's resource type is
/// reportable even though that enum lists only the two compute resources.
pub const RESOURCE_TYPE_DB_BACKUP: &str = "DB_BACKUP";

/// How many tags one resource holds.
///
/// The bound is the modelled maximum of the tag map a resource reports —
/// `ListTagsForResource`'s `tags` targets `ResponseTagMap`, `@length max 200`
/// (`smithy_query(query="shape", shape="ResponseTagMap")`) — so a resource that held
/// more could not be read back inside its own model. It is also what stops repeated
/// merges growing a record's tag map without end.
pub const MAX_TAGS_PER_RESOURCE: usize = 200;

/// The kinds of resource this service's `Arn` addresses, one per resource-type segment
/// the modelled `Arn` pattern allows:
/// `(db\-instance|db\-cluster|db\-parameter\-group|db\-backup)`
/// (`smithy_query(query="shape", shape="Arn")`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaggableResourceKind {
    DbInstance,
    DbCluster,
    DbParameterGroup,
    DbBackup,
}

impl TaggableResourceKind {
    /// The resource-type segment an ARN of this kind carries.
    pub fn arn_segment(self) -> &'static str {
        match self {
            Self::DbInstance => "db-instance",
            Self::DbCluster => "db-cluster",
            Self::DbParameterGroup => "db-parameter-group",
            Self::DbBackup => "db-backup",
        }
    }

    /// The kind an ARN's resource-type segment names, or `None` for a segment this
    /// service has no resource for.
    pub fn from_arn_segment(segment: &str) -> Option<Self> {
        [
            Self::DbInstance,
            Self::DbCluster,
            Self::DbParameterGroup,
            Self::DbBackup,
        ]
        .into_iter()
        .find(|kind| kind.arn_segment() == segment)
    }

    /// The `resourceType` a refusal about a resource of this kind reports.
    pub fn resource_type(self) -> &'static str {
        match self {
            Self::DbInstance => RESOURCE_TYPE_DB_INSTANCE,
            Self::DbCluster => RESOURCE_TYPE_DB_CLUSTER,
            Self::DbParameterGroup => RESOURCE_TYPE_DB_PARAMETER_GROUP,
            Self::DbBackup => RESOURCE_TYPE_DB_BACKUP,
        }
    }
}

/// The AWS partitions an ARN's partition segment can name, as the ARN format reference
/// publishes them (`arn:<partition>:…` — the standard Regions plus the China, GovCloud and
/// the isolated partitions). The modelled `Arn` pattern allows `aws[a-z\-]*` there, which
/// is every one of these and much besides, so the SET is what says whether a partition is
/// one AWS has.
const AWS_PARTITIONS: &[&str] = &[
    "aws",
    "aws-cn",
    "aws-us-gov",
    "aws-iso",
    "aws-iso-b",
    "aws-iso-e",
    "aws-iso-f",
];

/// How many digits an AWS account id has.
const ACCOUNT_ID_DIGITS: usize = 12;

/// How many hyphen-separated tokens the shortest AWS Region code has: a geography, an area
/// and an ordinal (`us-east-1`).
const REGION_CODE_TOKENS: usize = 3;

/// Whether `region` is spelled as an AWS Region code: hyphen-separated tokens of lowercase
/// letters and digits, the last of them the Region's ordinal in digits — `us-east-1`,
/// `ap-southeast-4`, `us-gov-west-1`, `eu-isoe-west-1`. The modelled `Arn` pattern allows
/// `[a-z0-9\-]+` there, which is any run of those characters, so this is what says whether
/// the run names a Region at all.
fn names_a_region(region: &str) -> bool {
    let tokens: Vec<&str> = region.split('-').collect();
    if tokens.len() < REGION_CODE_TOKENS {
        return false;
    }
    let Some((ordinal, named)) = tokens.split_last() else {
        return false;
    };
    !ordinal.is_empty()
        && ordinal.bytes().all(|byte| byte.is_ascii_digit())
        && named.iter().all(|token| {
            !token.is_empty() && token.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
}

/// The kind of resource an ARN names and the id after its `/`, or `None` when the string
/// is no ADDRESS of this service: each of the six colon-separated segments of
/// `arn:<partition>:timestream-influxdb:<region>:<account>:<type>/<id>` must be of the kind
/// that segment holds — an AWS partition, this service's own namespace, a Region code, an
/// account id, and one of the four resource types — because a string that is not of that
/// form names nothing this service could ever have minted.
///
/// WHICH account and WHICH Region are not asked here: an ARN of another account or of a
/// Region this endpoint does not serve is a well-formed address that this endpoint holds
/// no resource for, which is a lookup miss and not a malformed value.
pub fn parse_resource_arn(arn: &str) -> Option<(TaggableResourceKind, &str)> {
    let mut segments = arn.splitn(6, ':');
    (segments.next()? == "arn").then_some(())?;
    AWS_PARTITIONS.contains(&segments.next()?).then_some(())?;
    (segments.next()? == ARN_NAMESPACE).then_some(())?;
    names_a_region(segments.next()?).then_some(())?;
    let account = segments.next()?;
    (account.len() == ACCOUNT_ID_DIGITS && account.bytes().all(|byte| byte.is_ascii_digit()))
        .then_some(())?;
    let (segment, id) = segments.next()?.split_once('/')?;
    Some((TaggableResourceKind::from_arn_segment(segment)?, id))
}

/// The refusal a merge that would take a resource past [`MAX_TAGS_PER_RESOURCE`] tags
/// gets; `requested` is how many tags the resource would end up carrying.
///
/// The fixed text is how this service words a quota refusal — the modelled
/// `ServiceQuotaExceededException` is documented "The request exceeds the service quota"
/// — followed by which resource and which bound, taken from the request and the stored
/// record.
pub fn tag_quota_exceeded_message(resource_arn: &str, requested: usize) -> String {
    format!(
        "The request exceeds the service quota for your account: {resource_arn} would hold \
         {requested} tags, more than the maximum of {MAX_TAGS_PER_RESOURCE} tags per resource."
    )
}

impl ComAmazonawsTimestreaminfluxdbAmazontimestreaminfluxdbState {
    /// The tag set an ARN-ADDRESSED operation's `resourceArn` resolves to, or the refusal
    /// that ARN earns — the ONE place the two halves of that resolution are joined, so the
    /// three operations that address a resource by ARN cannot answer either half
    /// differently.
    ///
    /// A string that is no address of this service at all is refused as request validation
    /// ([`Scaffolded::invalid_resource_arn`]) BEFORE any record is read, because there is
    /// no resource it could name. An address this endpoint holds no record for is the
    /// ARN-addressed not-found ([`Scaffolded::arn_resource_not_found`]), which reports the
    /// ARN asked about.
    ///
    /// Generic over the operation's own modelled error enum because neither refusal is one
    /// of them: both travel through the error channel's own variants, so a handler lifts
    /// one with `?` alone.
    pub fn tagged_resource<E>(
        &self,
        resource_arn: &str,
    ) -> Result<&BTreeMap<String, String>, Scaffolded<E>> {
        let (kind, _) = parse_resource_arn(resource_arn)
            .ok_or_else(Scaffolded::invalid_resource_arn)?;
        self.resource_tags(resource_arn).ok_or_else(|| {
            Scaffolded::arn_resource_not_found(resource_arn, kind.resource_type())
        })
    }

    /// Mutable form of [`Self::tagged_resource`]: the tag set an ARN-addressed request that
    /// CHANGES it resolves to, and the same two refusals — a resource that is gone is gone
    /// for a writer too.
    pub fn tagged_resource_mut<E>(
        &mut self,
        resource_arn: &str,
    ) -> Result<&mut BTreeMap<String, String>, Scaffolded<E>> {
        let (kind, _) = parse_resource_arn(resource_arn)
            .ok_or_else(Scaffolded::invalid_resource_arn)?;
        self.resource_tags_mut(resource_arn).ok_or_else(|| {
            Scaffolded::arn_resource_not_found(resource_arn, kind.resource_type())
        })
    }

    /// The stored tag set of the resource `resource_arn` names, or `None` when this
    /// account and Region holds no such resource.
    ///
    /// Resolution is by the record's OWN `arn`: the ARN's resource-type segment picks the
    /// collection, its id segment the record, and the record's stored ARN must then equal
    /// the one asked for — which is what makes the partition, Region and account segments
    /// count, so an id that exists in one Region is not addressable through another's ARN.
    pub fn resource_tags(&self, resource_arn: &str) -> Option<&BTreeMap<String, String>> {
        let (kind, id) = parse_resource_arn(resource_arn)?;
        match kind {
            TaggableResourceKind::DbInstance => self
                .db_instances
                .get(id)
                .filter(|record| record.arn == resource_arn)
                .map(|record| &record.tags),
            TaggableResourceKind::DbCluster => self
                .db_clusters
                .get(id)
                .filter(|record| record.arn == resource_arn)
                .map(|record| &record.tags),
            TaggableResourceKind::DbParameterGroup => self
                .db_parameter_groups
                .get(id)
                .filter(|record| record.arn == resource_arn)
                .map(|record| &record.tags),
            // A DB backup carries the tags its create attached, in its own record like
            // every other family here, so a backup ARN resolves to that record's tag set.
            TaggableResourceKind::DbBackup => self
                .db_backups
                .get(id)
                .filter(|record| record.arn == resource_arn)
                .map(|record| &record.tags),
        }
    }

    /// The stored tag set of the resource `resource_arn` names, writable, or `None` when
    /// this account and Region holds no such resource. Resolves exactly as
    /// [`Self::resource_tags`] does.
    pub fn resource_tags_mut(
        &mut self,
        resource_arn: &str,
    ) -> Option<&mut BTreeMap<String, String>> {
        let (kind, id) = parse_resource_arn(resource_arn)?;
        match kind {
            TaggableResourceKind::DbInstance => self
                .db_instances
                .get_mut(id)
                .filter(|record| record.arn == resource_arn)
                .map(|record| &mut record.tags),
            TaggableResourceKind::DbCluster => self
                .db_clusters
                .get_mut(id)
                .filter(|record| record.arn == resource_arn)
                .map(|record| &mut record.tags),
            TaggableResourceKind::DbParameterGroup => self
                .db_parameter_groups
                .get_mut(id)
                .filter(|record| record.arn == resource_arn)
                .map(|record| &mut record.tags),
            TaggableResourceKind::DbBackup => self
                .db_backups
                .get_mut(id)
                .filter(|record| record.arn == resource_arn)
                .map(|record| &mut record.tags),
        }
    }
}
