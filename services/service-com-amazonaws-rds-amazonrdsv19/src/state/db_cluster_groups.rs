// SPDX-License-Identifier: CC0-1.0

//! The DB CLUSTER GROUP a set of Aurora DB clusters is backed up, restored and upgraded
//! together as: the record this store keeps of one, the projection every operation that
//! reports one answers with, and the sentences its faults are worded as.
//!
//! "A DB cluster group is a set of Aurora DB clusters that Amazon RDS backs up, restores, and
//! upgrades together" — so it is a resource of its own, with its own identifier, status,
//! backup settings and optional routing endpoint, rather than a field of any one cluster's
//! record. It is held here beside the clusters that become its members
//! ([`ComAmazonawsRdsAmazonrdsv19State::db_cluster_groups`]), which is also what bounds it:
//! [`DB_CLUSTER_GROUP_QUOTA_PER_REGION`] records per Region, each carrying at most
//! [`MAX_TAGS_PER_RESOURCE`] tags and at most [`MAX_SUBNETS_PER_DB_SUBNET_GROUP`] routing
//! subnets and [`MAX_ROUTING_ENDPOINT_PARAMETERS`] routing parameters.

use super::*;

/// How many DB cluster groups one Region of this emulator holds.
///
/// `DBClusterGroupQuotaExceededFault` is "the request would result in you exceeding the
/// allowed number of DB cluster groups", so the allowance exists; AWS publishes no number
/// for it, and this one is the per-Region cap this store keeps the family under — of the
/// same order as the DB cluster allowance a group's members are drawn from.
pub const DB_CLUSTER_GROUP_QUOTA_PER_REGION: usize = 40;

/// `DBClusterGroup$Status` while Amazon RDS is creating the group: "`creating` - Amazon RDS
/// is creating the DB cluster group".
pub const DB_CLUSTER_GROUP_STATUS_CREATING: &str = "creating";

/// `DBClusterGroup$Status` once it is usable: "`available` - The DB cluster group is ready to
/// use".
pub const DB_CLUSTER_GROUP_STATUS_AVAILABLE: &str = "available";

/// `DBClusterGroup$Status` while a change is being applied: "`modifying` - Amazon RDS is
/// applying a change to the DB cluster group".
pub const DB_CLUSTER_GROUP_STATUS_MODIFYING: &str = "modifying";

/// `DBClusterGroup$Status` while it is being deleted: "`deleting` - Amazon RDS is deleting the
/// DB cluster group".
pub const DB_CLUSTER_GROUP_STATUS_DELETING: &str = "deleting";

/// `RoutingEndpointConfigurationInfo$Status` while the routing endpoint is being created:
/// "`creating` - Amazon RDS is creating the routing endpoint".
pub const ROUTING_ENDPOINT_STATUS_CREATING: &str = "creating";

/// `RoutingEndpointConfigurationInfo$Status` once it is usable: "`available` - The routing
/// endpoint is ready to use".
pub const ROUTING_ENDPOINT_STATUS_AVAILABLE: &str = "available";

/// `CreateDBClusterGroupMessage$BackupRetentionPeriod`: "Default: 1".
pub const DEFAULT_DB_CLUSTER_GROUP_BACKUP_RETENTION_PERIOD: i32 = 1;

/// The range that member holds a retention period to: "Constraints: Must be a value from 1 to
/// 35." A DB cluster group always keeps automated backups, so — unlike a DB instance, whose
/// own member admits `0` to turn them off — its floor is one day.
pub const DB_CLUSTER_GROUP_BACKUP_RETENTION_RANGE: ::std::ops::RangeInclusive<i32> = 1..=35;

/// The fewest subnets a routing endpoint can be placed in.
///
/// `RoutingEndpointConfiguration$VpcSubnetIds` publishes "specify subnets in at least two
/// Availability Zones of the same VPC": a routing endpoint has to answer in more than one
/// zone, and a subnet lies in exactly one, so a set naming fewer than two subnets names a
/// placement no routing endpoint can have, whichever subnets they are.
pub const MIN_ROUTING_ENDPOINT_SUBNETS: usize = 2;

/// The most routing parameters one routing endpoint carries, as
/// `RoutingEndpointConfigurationParameterMap`'s own `@length(max: 100)` states it.
pub const MAX_ROUTING_ENDPOINT_PARAMETERS: usize = 100;

/// The ARN resource type a DB cluster group carries:
/// `arn:aws:rds:<region>:<account>:cluster-group:<DBClusterGroupResourceId>`.
///
/// Amazon RDS writes each resource type as the hyphenated form of the resource's own name
/// (`cluster` for a DB cluster, `global-cluster` for a global database, `shard-group` for a DB
/// shard group — [`TAGGABLE_ARN_RESOURCE_TYPES`]), so the DB cluster group's is `cluster-group`.
pub const DB_CLUSTER_GROUP_ARN_RESOURCE_TYPE: &str = "cluster-group";

/// `arn:aws:rds:<region>:<account>:cluster-group:<resource_id>` — the ARN form
/// `DBClusterGroup$DBClusterGroupArn` reports, over the account this emulator presents.
///
/// The resource segment is the group's IMMUTABLE resource id
/// ([`mint_db_cluster_group_resource_id`]) rather than the identifier its caller chose — the
/// form the recorded envelope carries, and the one the automated backup of a DB cluster is
/// named by too ([`cluster_automated_backup_arn`]): the ARN of a group therefore survives
/// whatever happens to the name, and no two groups of one Region can ever share one.
pub fn db_cluster_group_arn(region: &str, resource_id: &str) -> String {
    emulator_server::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("{DB_CLUSTER_GROUP_ARN_RESOURCE_TYPE}:{resource_id}"),
    )
}

/// The immutable resource id reported as `DBClusterGroupResourceId`: "the Amazon Web Services
/// Region-unique, immutable identifier for the DB cluster group", written `clustergroup-`
/// followed by an opaque, fixed-width token minted once per group and never reused.
///
/// The model states no pattern for the member, so the form is the one the RECORDED
/// DB-cluster-group envelope carries: the LOWERCASE HEXADECIMAL token of the width below, the
/// same alphabet a global database's id is written in
/// ([`mint_global_cluster_resource_id`]) rather than the digits-and-uppercase base32 of a DB
/// instance's or a DB cluster's ([`mint_db_cluster_resource_id`]). Replaying that envelope
/// against this member accepts this form and refuses the base32 one, which is why the two
/// differ.
pub fn mint_db_cluster_group_resource_id(mint: u64) -> String {
    format!(
        "clustergroup-{}",
        minted_hex_token(
            "db-cluster-group",
            mint,
            DB_CLUSTER_GROUP_RESOURCE_ID_TOKEN_LEN
        )
    )
}

/// How many characters the token of a DB cluster group's resource id carries after its
/// `clustergroup-` prefix, in the lowercase hexadecimal alphabet
/// [`mint_db_cluster_group_resource_id`] writes it in.
pub const DB_CLUSTER_GROUP_RESOURCE_ID_TOKEN_LEN: usize = 32;

/// The key a DB cluster group is stored and looked up under within its Region.
///
/// `DBClusterGroupIdentifier` "is stored as a lowercase string", so one fold serves the write
/// and every later read: a create and a describe that spell the identifier differently address
/// the one record.
pub fn db_cluster_group_key(identifier: &str) -> String {
    identifier.to_ascii_lowercase()
}

/// The message a `DBClusterGroupAlreadyExistsFault` carries.
///
/// This family words an already-exists refusal as a sentence ABOUT the resource the request
/// named: the resource type, the requested identifier unquoted, then "already exists" with no
/// terminal period — the shape a global database's own collision carries
/// ([`global_cluster_already_exists_message`]). The identifier is the only variable part, and
/// it is the one the request carried.
pub fn db_cluster_group_already_exists_message(identifier: &str) -> String {
    format!("DB cluster group {identifier} already exists")
}

/// The message a `DBClusterGroupNotFoundFault` carries: "the specified DB cluster group wasn't
/// found. Verify that the DB cluster group identifier is correct."
///
/// Worded as the not-found sentences of this front door's other resource families are — the
/// resource type, the value the request named, "not found" — so `named` is echoed as the
/// request spelled it rather than in the folded spelling the record is keyed under.
pub fn db_cluster_group_not_found_message(named: &str) -> String {
    format!("DBClusterGroup {named} not found.")
}

/// The message a `DBClusterGroupQuotaExceededFault` carries: the fault itself states "the
/// request would result in you exceeding the allowed number of DB cluster groups", and the
/// sentence names the allowance that was reached and the Region it was reached in, both read
/// off this store rather than the request.
pub fn db_cluster_group_quota_message(region: &str) -> String {
    format!(
        "Cannot create more than {DB_CLUSTER_GROUP_QUOTA_PER_REGION} DB cluster groups in \
         {region}"
    )
}

/// What a delete of a DB cluster group that still holds member DB clusters is refused with.
///
/// `DeleteDBClusterGroup`: "remove all DB clusters from the DB cluster group with
/// RemoveDBClusterFromDBClusterGroup before you delete it" — so a delete that would leave
/// members behind is refused with the modelled state fault. Worded as this model words the
/// same refusal for a DB cluster that still holds DB instances
/// ([`CLUSTER_STILL_HAS_MEMBERS_MESSAGE`]): what cannot be deleted, then the precondition
/// that blocks it, naming neither the group nor its members, so no member ARN is disclosed.
pub const DB_CLUSTER_GROUP_STILL_HAS_MEMBERS_MESSAGE: &str =
    "DB cluster group can't be deleted. It still contains member DB clusters.";

/// What a request that needs a DB cluster group a delete has already taken is refused with:
/// the `status` the group now reports, which is the fact the refusal rests on.
///
/// A delete "can't be canceled or reverted after it begins", so a second one inside the
/// window is the modelled `InvalidDBClusterGroupStateFault` rather than a second
/// acknowledgement — worded as this service words the same refusal for a DB cluster.
pub fn db_cluster_group_already_deleting_message(identifier: &str, status: &str) -> String {
    format!("DB cluster group {identifier} is already being deleted (status {status})")
}

/// The most `TagSpecifications` entries one request may carry.
///
/// The member publishes no bound of its own and every specification is STORED, so the list is
/// bounded before anything is stored, the way this service bounds every other stored request
/// list. One entry per resource type a create can tag is all a request has any use for, and
/// `TagSpecification$ResourceType`'s own published value list is shorter than this.
pub const MAX_TAG_SPECIFICATIONS_PER_REQUEST: usize = 10;

/// Refuse an `Engine` no DB cluster group can run.
///
/// The accepted values are the model's own enum for this member
/// (`DBClusterGroupEngine`, surfaced as
/// [`crate::ops::types::D_B_CLUSTER_GROUP_ENGINE_VALUES`] — the same pair
/// `CreateDBClusterGroupMessage$Engine` documents: "Valid Values: aurora-mysql ...
/// aurora-postgresql"), so this list cannot drift from the model. Compared EXACTLY, the way
/// every other engine list of this service is: an engine is one of the values its API
/// publishes, and the same name in another case is not one of them.
///
/// The caller answers this with `InvalidParameterValue`: a value outside the ones its own
/// member publishes is exactly what that Query API common error reports.
pub fn check_db_cluster_group_engine(engine: &str) -> Result<(), String> {
    if crate::ops::types::D_B_CLUSTER_GROUP_ENGINE_VALUES.contains(&engine) {
        return Ok(());
    }
    Err(format!(
        "Invalid value {engine} for Engine: a DB cluster group's member DB clusters run one of \
         {}",
        crate::ops::types::D_B_CLUSTER_GROUP_ENGINE_VALUES.join(", ")
    ))
}

/// What a request that asks for routing without the admin user the routing endpoint connects
/// to the member DB clusters as is refused with.
///
/// `EnableRouting`: "When you enable routing, you must specify VpcSubnetIds in
/// RoutingEndpointConfiguration, and you must specify AdminUsername and AdminUserPassword" —
/// and both `AdminUsername` and `AdminUserPassword` add "An admin user is required when you
/// enable routing". `member` is the one the request left out.
pub fn routing_requires_message(member: &str) -> String {
    format!("{member} is required when you enable routing for a DB cluster group")
}

/// What a request naming one half of the admin user without the other is refused with.
///
/// `AdminUsername`: "If you specify AdminUsername, you must also specify AdminUserPassword",
/// and `AdminUserPassword` states the converse. `named` is the member the request carried and
/// `missing` the one it has to carry with it.
pub fn admin_user_pair_message(named: &str, missing: &str) -> String {
    format!("{missing} must be specified together with {named}")
}

/// What a `VpcSubnetIds` set holding fewer than [`MIN_ROUTING_ENDPOINT_SUBNETS`] subnets is
/// refused with: the documented placement rule, with the count the request named.
///
/// A count is a statement about the request's own parameters — no identifier is resolved and
/// none is at fault — so the caller answers it with `InvalidParameterCombination`.
pub fn too_few_routing_subnets_message(named: usize) -> String {
    format!(
        "A routing endpoint needs subnets in at least {MIN_ROUTING_ENDPOINT_SUBNETS} \
         Availability Zones of one VPC but found only {named} subnets"
    )
}

/// What a `VpcSubnetIds` set whose subnets lie in fewer than
/// [`MIN_ROUTING_ENDPOINT_SUBNETS`] Availability Zones is refused with: the same documented
/// rule, naming the zones the set does cover.
///
/// The zones come from the owner of subnets' own records ([`subnet_zones`]), never from the
/// identifiers themselves, so the refusal and a later `ec2:DescribeSubnets` cannot disagree.
pub fn too_few_routing_zones_message<'zones>(
    covered: impl IntoIterator<Item = &'zones str>,
) -> String {
    let zones: Vec<&str> = covered.into_iter().collect();
    format!(
        "A routing endpoint needs subnets in at least {MIN_ROUTING_ENDPOINT_SUBNETS} \
         Availability Zones of one VPC but its subnets are in: [{}]",
        zones.join(", ")
    )
}

/// The routing endpoint a DB cluster group was created with: the placement and settings the
/// request named, which is what `RoutingEndpointConfigurationInfo` reports.
///
/// A group created without `EnableRouting` holds none — "this element is returned only when
/// routing is enabled" — so the record below holds an `Option` of this.
#[derive(Debug, Clone)]
pub struct RoutingEndpointRecord {
    /// `VpcSubnetIds`: "the IDs of the subnets in which the routing endpoint is created",
    /// as the request named them.
    pub vpc_subnet_ids: Vec<String>,
    /// `VpcSecurityGroupIds`: the groups the endpoint is associated with — the ones the
    /// request named, or "the default security group for the VPC" when it named none, read
    /// off the service that owns security groups ([`default_vpc_security_group`]).
    pub vpc_security_group_ids: Vec<String>,
    /// `NetworkType`: the address families the endpoint answers on. "Default: `IPV4`".
    pub network_type: String,
    /// `VpcId`: the VPC its subnets belong to, as the owner of subnets reports it — `None`
    /// where that hop established no single VPC, in which case nothing is reported for it
    /// rather than a VPC of this service's choosing.
    pub vpc_id: Option<String>,
    /// `Parameters`: "the routing parameters to set, as name-value pairs", exactly the ones
    /// the request set. Nothing is invented for the parameters it did not: this service
    /// publishes no catalogue of routing parameter defaults to read them from.
    pub parameters: ::std::collections::BTreeMap<String, String>,
    /// The server-assigned DNS label the endpoint's two host names carry
    /// ([`Self::endpoint_host`]), minted once with the group.
    pub endpoint_label: String,
    /// `Status`, which moves with the group's own: `creating` until the transition this
    /// service owes comes due, `available` after it.
    pub status: String,
}

impl RoutingEndpointRecord {
    /// One of the endpoint's published host names, composed the way every endpoint name of
    /// this service is ([`cluster_endpoint_host`]): the group's identifier, the role label
    /// with this endpoint's server-assigned label behind it, the Region and the endpoint
    /// domain of the control plane that owns the group's engine.
    ///
    /// A NAME rather than an address of this process, for the reason
    /// [`super::cluster_endpoint_names`] gives: this emulator answers no routing plane for a
    /// DB cluster group, so what the endpoint publishes is the name AWS publishes for it.
    fn endpoint_host(&self, identifier: &str, role: &str, region: &str, engine: &str) -> String {
        cluster_endpoint_host(
            identifier,
            role,
            &self.endpoint_label,
            region,
            &cluster_endpoint_suffix(endpoint_domain(engine)),
        )
    }

    /// Project the stored routing endpoint onto the modelled
    /// `RoutingEndpointConfigurationInfo`.
    fn to_wire(&self, identifier: &str, region: &str, engine: &str, port: i32)
        -> RoutingEndpointConfigurationInfo
    {
        RoutingEndpointConfigurationInfo {
            vpc_subnet_ids: Some(self.vpc_subnet_ids.clone()),
            vpc_security_group_ids: Some(self.vpc_security_group_ids.clone()),
            network_type: Some(self.network_type.clone()),
            status: Some(self.status.clone()),
            // "The DNS address of the router endpoint" and "the DNS address of the reader
            // router endpoint": the two names differ in their role label and in nothing else,
            // as a DB cluster's own pair does.
            endpoint: Some(self.endpoint_host(identifier, CLUSTER_WRITER_LABEL, region, engine)),
            reader_endpoint: Some(self.endpoint_host(
                identifier,
                CLUSTER_READER_LABEL,
                region,
                engine,
            )),
            // "The port on which the routing endpoint accepts connections": the port the
            // group's engine is dialled on ([`default_port`]), which is the port its member
            // DB clusters answer on too.
            port: Some(port),
            vpc_id: self.vpc_id.clone(),
            parameters: Some(
                self.parameters
                    .iter()
                    .map(|(name, value)| (name.clone(), value.clone()))
                    .collect(),
            ),
        }
    }
}

/// A stored DB cluster group: the record `CreateDBClusterGroup` writes and
/// `DescribeDBClusterGroups` reports.
#[derive(Debug, Clone)]
pub struct DbClusterGroupRecord {
    /// The caller's `DBClusterGroupIdentifier`, folded to lower case — "this parameter is
    /// stored as a lowercase string" — which is also this record's key within its Region.
    pub identifier: String,
    /// The Region the group was created in, which its ARN names.
    pub region: String,
    /// `DBClusterGroupResourceId`: the immutable, server-minted id
    /// ([`mint_db_cluster_group_resource_id`]).
    pub resource_id: String,
    /// `Status` ([`DB_CLUSTER_GROUP_STATUS_CREATING`] and the rest).
    pub status: String,
    /// `Engine`: "the database engine used by the DB cluster group. All member DB clusters
    /// must use this engine."
    pub engine: String,
    /// `PreferredMaintenanceWindow`, stored with its day names folded
    /// ([`stored_maintenance_window`]).
    pub preferred_maintenance_window: String,
    /// `PreferredBackupWindow`.
    pub preferred_backup_window: String,
    /// `BackupRetentionPeriod`.
    pub backup_retention_period: i32,
    /// `CopyTagsToSnapshot`: "the default is not to copy them".
    pub copy_tags_to_snapshot: bool,
    /// `DeletionProtection`: "by default, deletion protection isn't enabled".
    pub deletion_protection: bool,
    /// `AdminUsername`: "the name of the admin user that the routing endpoint uses to connect
    /// to the member DB clusters". The PASSWORD is `@sensitive` and no member reports it, so
    /// it is never stored.
    pub admin_username: Option<String>,
    /// `RoutingEnabled`, and with it whether [`Self::routing_endpoint`] holds anything.
    pub routing_enabled: bool,
    /// The routing endpoint this group publishes, for a group routing was enabled for.
    pub routing_endpoint: Option<RoutingEndpointRecord>,
    /// `DBClusterGroupCreateTime`: "the time when the DB cluster group was created".
    pub create_time: ::aws_smithy_types::DateTime,
    /// The ARNs of the member DB clusters, in the order they joined:
    /// `AddDBClusterToDBClusterGroup` is what adds one, so a group this create has just made
    /// has none.
    pub member_cluster_arns: Vec<String>,
    /// `TagList`: the tags `CreateDBClusterGroup$Tags` assigned to the group.
    pub tags: Vec<Tag>,
    /// The tags `CreateDBClusterGroup$TagSpecifications` assigned to "resources associated
    /// with the DB cluster group", by the resource type each specification names.
    ///
    /// `TagSpecification$ResourceType` is "the type of resource to tag on creation", written
    /// as the ARN resource type of that associated resource — the values it publishes are
    /// exactly the resource-type segments this model's ARNs carry (`auto-backup` for a DB
    /// instance's automated backup, `cluster-auto-backup` for a DB cluster's) — so the
    /// associated resources of a DB cluster group are keyed here by theirs
    /// ([`CLUSTER_GROUP_AUTOMATED_BACKUP_RESOURCE`]). One map rather than one field per
    /// associated resource, so a specification for a resource kind this service does not hold
    /// yet is kept as the request wrote it rather than silently dropped, and each report reads
    /// its OWN key ([`Self::associated_resource_tags_of`]).
    ///
    /// Bounded by [`MAX_TAG_SPECIFICATIONS_PER_REQUEST`] entries, each of at most
    /// [`MAX_TAGS_PER_RESOURCE`] tags.
    pub associated_resource_tags: ::std::collections::BTreeMap<String, Vec<Tag>>,
    /// The status this record owes the clock, and when; see [`PendingStatus`].
    pub pending_status: Option<PendingStatus>,
}

impl DbClusterGroupRecord {
    /// `arn:aws:rds:<region>:<account>:cluster-group:<DBClusterGroupResourceId>`.
    pub fn arn(&self) -> String {
        db_cluster_group_arn(&self.region, &self.resource_id)
    }

    /// Whether the group is in the one status another request can be taken in.
    pub fn is_available(&self) -> bool {
        self.status == DB_CLUSTER_GROUP_STATUS_AVAILABLE
    }

    /// The tags the create assigned to the ASSOCIATED resource whose ARN resource type is
    /// `resource_type`, or none where the request named no specification for it; see
    /// [`Self::associated_resource_tags`].
    pub fn associated_resource_tags_of(&self, resource_type: &str) -> Vec<Tag> {
        self.associated_resource_tags
            .get(resource_type)
            .cloned()
            .unwrap_or_default()
    }

    /// Whether a delete of this group has already been accepted: its status is `deleting`,
    /// and a delete "can't be canceled or reverted after it begins".
    pub fn is_deleting(&self) -> bool {
        self.status == DB_CLUSTER_GROUP_STATUS_DELETING
    }

    /// Accept a delete: the group reports `deleting` from now on, and the clock owes its
    /// removal from the store [`STATUS_TRANSITION_DELAY`] from now, after which every read of
    /// the identifier is a `DBClusterGroupNotFoundFault`. Nothing sleeps: the due instant is
    /// stored and materialised by
    /// [`ComAmazonawsRdsAmazonrdsv19State::settle_due_transitions`], exactly as
    /// [`DbClusterRecord::begin_deletion`] does for a DB cluster.
    pub fn begin_deletion(&mut self) {
        self.status = DB_CLUSTER_GROUP_STATUS_DELETING.to_string();
        self.pending_status = Some(PendingStatus::removal_in_a_moment());
    }

    /// Apply a change whose due instant has passed. Returns whether the record is now gone,
    /// exactly as [`GlobalClusterRecord::settle`] does.
    ///
    /// The routing endpoint reaches `available` WITH the group: it is created by the same
    /// call, so the clock owes both at the one instant rather than one per read.
    pub(super) fn settle(&mut self, now: Instant) -> bool {
        let due = self
            .pending_status
            .as_ref()
            .is_some_and(|pending| now >= pending.due_at);
        if !due {
            return false;
        }
        match self.pending_status.take().map(|pending| pending.change) {
            Some(PendingChange::Status(status)) => {
                if status == DB_CLUSTER_GROUP_STATUS_AVAILABLE {
                    if let Some(routing) = self.routing_endpoint.as_mut() {
                        routing.status = ROUTING_ENDPOINT_STATUS_AVAILABLE.to_string();
                    }
                }
                self.status = status;
            }
            Some(PendingChange::Removal) => return true,
            // Unreachable: the change was there a line ago, under this one `&mut self`.
            // Answered as "nothing was due" rather than with a panic in a request path.
            None => {}
        }
        false
    }

    /// Project the stored record onto the modelled `DBClusterGroup` output shape — the ONE
    /// projection every operation that reports a DB cluster group answers with, so a create
    /// and a read cannot disagree about what it publishes.
    pub fn to_wire(&self) -> DBClusterGroup {
        DBClusterGroup {
            db_cluster_group_identifier: Some(self.identifier.clone()),
            db_cluster_group_resource_id: Some(self.resource_id.clone()),
            db_cluster_group_arn: Some(self.arn()),
            status: Some(self.status.clone()),
            engine: Some(self.engine.clone()),
            // "The lowest engine version among the member DB clusters of the DB cluster
            // group" and "the highest": read off the members, so a group holding none
            // reports neither rather than an invented version.
            min_engine_version: None,
            max_engine_version: None,
            // "Changes to the DB cluster group that are pending": nothing is being applied to
            // a group no modify has been made to, and only an engine-version upgrade stages a
            // value here.
            pending_modified_values: None,
            preferred_maintenance_window: Some(self.preferred_maintenance_window.clone()),
            copy_tags_to_snapshot: Some(self.copy_tags_to_snapshot),
            preferred_backup_window: Some(self.preferred_backup_window.clone()),
            backup_retention_period: Some(self.backup_retention_period),
            // "The earliest time to which the DB cluster group can be restored with
            // point-in-time restore" and the latest: a restorable point exists only once the
            // group's members have been backed up, and a group holding no member has none.
            earliest_restorable_time: None,
            latest_restorable_time: None,
            db_cluster_group_create_time: Some(self.create_time),
            deletion_protection: Some(self.deletion_protection),
            routing_enabled: Some(self.routing_enabled),
            // "This element is returned only when routing is enabled."
            routing_endpoint_configuration_info: self.routing_endpoint.as_ref().map(|routing| {
                routing.to_wire(
                    &self.identifier,
                    &self.region,
                    &self.engine,
                    default_port(&self.engine),
                )
            }),
            tag_list: Some(self.tags.clone()),
            db_cluster_group_members: Some(
                self.member_cluster_arns
                    .iter()
                    .map(|arn| DBClusterGroupMember {
                        db_cluster_arn: Some(arn.clone()),
                    })
                    .collect(),
            ),
            admin_username: self.admin_username.clone(),
        }
    }
}

impl ComAmazonawsRdsAmazonrdsv19State {
    /// Every DB cluster group stored in `region`, in key order — the order
    /// `DescribeDBClusterGroups` reports and pages them in.
    pub fn db_cluster_groups_in(&self, region: &str) -> Vec<&DbClusterGroupRecord> {
        range_in(&self.db_cluster_groups, region)
    }

    /// The DB cluster group `named` names in `region`, resolved as every member that names
    /// one resolves it: by identifier or by ARN, and case-insensitively, since the identifier
    /// "is stored as a lowercase string".
    pub fn resolve_db_cluster_group(
        &self,
        region: &str,
        named: &str,
    ) -> Option<&DbClusterGroupRecord> {
        self.db_cluster_groups.get(&(
            region.to_string(),
            db_cluster_group_key(arn_resource_name_of(named)),
        ))
    }

    /// Materialise the transitions the DB cluster groups of `region` owe at `now`, and drop
    /// the records whose pending change was their removal.
    ///
    /// `pub(super)` because it is one step of [`Self::settle_due_transitions`], which is the
    /// one place a handler settles a Region's clock from.
    pub(super) fn settle_db_cluster_groups(&mut self, region: &str, now: Instant) {
        let mut gone: Vec<RegionalKey> = Vec::new();
        for (key, group) in self
            .db_cluster_groups
            .range_mut((region.to_string(), String::new())..)
        {
            if key.0 != region {
                break;
            }
            if group.settle(now) {
                gone.push(key.clone());
            }
        }
        for key in gone {
            self.db_cluster_groups.remove(&key);
        }
    }
}
