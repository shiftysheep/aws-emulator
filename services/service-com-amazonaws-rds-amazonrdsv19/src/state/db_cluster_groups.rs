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

/// How many member DB clusters one DB cluster group of this emulator holds.
///
/// `DBClusterGroupMemberMembershipQuotaExceeded` has no number published for it either — the
/// fault states only that "the DB cluster group already has the maximum number of member DB
/// clusters" — and this is the per-group cap this store keeps a group's member list under. Of
/// the same order as the DB cluster allowance the members are drawn from
/// ([`DB_CLUSTER_GROUP_QUOTA_PER_REGION`]).
pub const MAX_MEMBER_CLUSTERS_PER_DB_CLUSTER_GROUP: usize = 16;

/// The range an upgrade wave is held to: `DBClusterGroupUpgradeWave` publishes "Constraints:
/// Must be a value from 1 to 10", on the member that ADDS a cluster to a group and on the
/// `ModifyDBCluster` member that moves it later alike.
pub const DB_CLUSTER_GROUP_UPGRADE_WAVE_RANGE: ::std::ops::RangeInclusive<i32> = 1..=10;

/// `AddDBClusterToDBClusterGroupMessage$DBClusterGroupUpgradeWave`: "Default: 1" — the wave a
/// cluster joins a group in where the request names none.
pub const DEFAULT_DB_CLUSTER_GROUP_UPGRADE_WAVE: i32 = 1;

/// `DBClusterGroup$Status` while Amazon RDS is creating the group: "`creating` - Amazon RDS
/// is creating the DB cluster group".
pub const DB_CLUSTER_GROUP_STATUS_CREATING: &str = "creating";

/// `DBClusterGroup$Status` once it is usable: "`available` - The DB cluster group is ready to
/// use".
pub const DB_CLUSTER_GROUP_STATUS_AVAILABLE: &str = "available";

/// `DBClusterGroup$Status` while a change is being applied: "`modifying` - Amazon RDS is
/// applying a change to the DB cluster group".
pub const DB_CLUSTER_GROUP_STATUS_MODIFYING: &str = "modifying";

/// `DBClusterGroup$Status` while an engine-version upgrade is being applied: "`upgrading` -
/// Amazon RDS is upgrading the DB cluster group".
pub const DB_CLUSTER_GROUP_STATUS_UPGRADING: &str = "upgrading";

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
/// The Aurora front door words this refusal as the state of affairs it found and the two ways
/// out of it, and the sentence has NO variable part: the identifier the request named is not in
/// it. So it is a constant rather than a `format!` over the request, the way this service holds
/// every refusal whose text interpolates nothing
/// ([`DB_CLUSTER_GROUP_STILL_HAS_MEMBERS_MESSAGE`]) — a caller that matches on the sentence
/// reads the same one from this emulator as from Amazon RDS.
pub const DB_CLUSTER_GROUP_ALREADY_EXISTS_MESSAGE: &str =
    "Aurora can't create the DB cluster group because a DB cluster group with the specified \
     identifier already exists. Specify a different DB cluster group identifier and try again, \
     or use the existing DB cluster group.";

/// The message a `DBClusterGroupNotFoundFault` carries, at every front door that answers it.
///
/// Aurora words the fault as what it could not find and what to check — the resource and the
/// Region it is looked for in — and the sentence has no variable part: it names neither the
/// identifier nor the resource id the request carried. One wording for every call that resolves
/// a DB cluster group, so the read, the modify and the delete cannot drift from one another.
pub const DB_CLUSTER_GROUP_NOT_FOUND_MESSAGE: &str =
    "Aurora can't find the specified cluster group. Verify that the resource exists and is \
     available in your Region.";

/// The message the `InvalidDBClusterGroupStateFault` of a delete blocked by the group's own
/// `DeletionProtection` carries.
///
/// "You can't delete the DB cluster group when deletion protection is enabled" — a SETTING the
/// request conflicts with rather than a state the group is passing through, and the way out is
/// to turn it off and call again. Aurora words it as one fixed sentence that names neither the
/// group nor the setting's new value, so nothing of the request or of this store is
/// interpolated; the DB cluster and DB instance deletes keep their own front doors' wording
/// ([`deletion_protection_refusal_message`]), because each delete answers the sentence ITS own
/// front door is recorded giving.
pub const DELETION_PROTECTED_CLUSTER_GROUP_MESSAGE: &str =
    "Aurora can't delete cluster group with deletion protection enabled.";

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

/// The message `ModifyDBClusterGroup` answers an `InvalidDBClusterGroupStateFault` with for a
/// group that is not in a state a modification can be applied in.
///
/// Worded as this front door words the same refusal for a DB cluster
/// ([`db_cluster_not_available_for_modification_message`]): it names the STATUS the group is
/// in, which is what tells a caller whether waiting will clear the refusal, and nothing else —
/// neither the identifier the request carried nor the change it asked for.
pub fn db_cluster_group_not_available_for_modification_message(status: &str) -> String {
    format!("DB cluster group isn't available for modification with status {status}.")
}

/// What a request that would put one more member in a full DB cluster group is refused with.
///
/// The statement the modelled fault itself carries, in the voice this front door words its
/// refusals in ([`DB_CLUSTER_GROUP_ALREADY_EXISTS_MESSAGE`] and the rest: what Aurora can't do,
/// then the state of affairs that blocks it), with the allowance this service holds a group to
/// in place of the number AWS publishes for none.
pub fn db_cluster_group_member_quota_message() -> String {
    format!(
        "Aurora can't add the DB cluster to the cluster group because the cluster group already \
         has the maximum number of member DB clusters. The member DB cluster quota is \
         {MAX_MEMBER_CLUSTERS_PER_DB_CLUSTER_GROUP}."
    )
}

/// What an add addressed to a DB cluster that is already a member of a DB cluster group is
/// refused with.
///
/// A DB cluster belongs to at most one group — its envelope reports ONE
/// `DBClusterGroupIdentifier` — so a second add names a membership this service cannot hold.
/// Like every other sentence this front door words a DB cluster group refusal with, it states
/// what Aurora can't do and the state of affairs that blocks it, and interpolates NOTHING: it
/// names neither the cluster nor the group, so a caller matching on the sentence reads one text
/// rather than one per identifier, and no identifier is disclosed.
pub const CLUSTER_ALREADY_IN_A_CLUSTER_GROUP_MESSAGE: &str =
    "Aurora can't add the DB cluster to the cluster group because the DB cluster is already a \
     member of a cluster group.";

/// What a remove addressed to a DB cluster the named group does not hold is refused with.
///
/// Membership is the GROUP's own member list, so a cluster that is not among its members has no
/// membership to end: the cluster is in no state this removal can be performed from, which is
/// the modelled `InvalidDBClusterStateFault` the operation declares rather than a complaint
/// about a parameter value — every identifier the request carried does name a resource.
///
/// Fixed text, interpolating NEITHER identifier: Amazon RDS states what it can't do, the state
/// of affairs that blocks it and what to check, so a caller matching the sentence reads one
/// text rather than one per identifier and no identifier is disclosed.
pub const CLUSTER_NOT_IN_A_CLUSTER_GROUP_MESSAGE: &str =
    "RDS can't remove the DB cluster from the cluster group because the DB cluster isn't a \
     member of the specified cluster group. Verify that the cluster group identifier is correct.";

/// What an add whose cluster runs another engine than the group is refused with: "the DB cluster
/// must use the same database engine as the DB cluster group". Fixed text, for the reason above.
pub const CLUSTER_ENGINE_DIFFERS_FROM_CLUSTER_GROUP_MESSAGE: &str =
    "Aurora can't add the DB cluster to the cluster group because the DB cluster doesn't use the \
     same database engine as the cluster group.";

/// What an add whose cluster retains fewer days of automated backups than the group is refused
/// with: the cluster's "backup retention period must be at least the backup retention period of
/// the DB cluster group". Fixed text, for the reason above.
pub const CLUSTER_BACKUP_RETENTION_BELOW_CLUSTER_GROUP_MESSAGE: &str =
    "Aurora can't add the DB cluster to the cluster group because the backup retention period of \
     the DB cluster is shorter than the backup retention period of the cluster group.";

/// What an add whose cluster would be maintained inside the group's backup window is refused
/// with: "the DB cluster's maintenance window can't overlap the backup window of the DB cluster
/// group". Fixed text, for the reason above.
pub const CLUSTER_WINDOW_OVERLAPS_CLUSTER_GROUP_BACKUP_WINDOW_MESSAGE: &str =
    "Aurora can't add the DB cluster to the cluster group because the maintenance window of the \
     DB cluster overlaps the backup window of the cluster group.";

/// What an add whose cluster runs a release BELOW the group's engine-version floor is refused
/// with ([`ComAmazonawsRdsAmazonrdsv19State::db_cluster_group_engine_version_floor`]).
///
/// A DB cluster group upgrades its member DB clusters in waves to one engine version, so a
/// candidate below the version its members already stand on is a member no wave of the group
/// could carry: the add is refused rather than recorded, and the group's member list is
/// unchanged.
///
/// The sentence names the release the CANDIDATE runs, the engine family as this front door
/// names that product ([`crate::ops::describe_db_engine_versions::engine_facts`], the same name
/// its version descriptions are built from) and the release it must reach — all three read from
/// the stored records — so a caller knows what to upgrade the cluster to.
pub fn cluster_below_cluster_group_minimum_version_message(
    engine: &str,
    cluster_engine_version: &str,
    group_engine_version: &str,
) -> String {
    let product = crate::ops::describe_db_engine_versions::engine_facts(engine)
        .map_or(engine, |facts| facts.product);
    format!(
        "Aurora can't add the DB cluster to the cluster group because engine version \
         {cluster_engine_version} isn't supported. Upgrade to engine version {product} version \
         {group_engine_version} or higher."
    )
}

/// What a delete of a DB cluster that is still a member of a DB cluster group is refused with.
///
/// A member leaves its group with `RemoveDBClusterFromDBClusterGroup` — after which "the DB
/// cluster continues to run as a standalone DB cluster" — before it can be deleted, so a delete
/// that would leave the group holding a cluster this store no longer has is refused. The
/// sentence names WHICH cluster and WHICH group block the delete and the call that ends the
/// membership, so a caller can clear the refusal from the text alone.
///
/// `resource_id` is the cluster's `DbClusterResourceId` — the "Region-unique, immutable
/// identifier for the DB cluster", which names it whatever it is currently called — and
/// `group_identifier` the identifier of the group that holds it, both read from the STORED
/// records rather than from the request.
pub fn cluster_is_a_cluster_group_member_message(
    resource_id: &str,
    group_identifier: &str,
) -> String {
    format!(
        "DB cluster {resource_id} is a member of DB cluster group {group_identifier}. Remove it \
         with RemoveDBClusterFromDBClusterGroup before deleting it."
    )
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

/// What a CREATE that names admin user credentials for a DB cluster group it is not enabling
/// routing for is refused with.
///
/// `AdminUsername` and `AdminUserPassword` are the credentials "the ROUTING endpoint uses to
/// connect to the member DB clusters", and `EnableRouting` is "default: false" — so credentials
/// on a group that gets no routing endpoint name a login nothing would ever use, and the request
/// is refused before a group exists rather than stored as a configuration the real service never
/// admits. Aurora words it as what it can't do, the state of affairs that blocks it and the two
/// ways out of it, interpolating NOTHING: neither the identifier nor the user name is in the
/// sentence, so a caller matching on it reads one text and no credential is echoed back.
pub const ADMIN_USER_NEEDS_ROUTING_ON_CREATE_MESSAGE: &str =
    "Aurora can't create the DB cluster group with admin user credentials because routing isn't \
     enabled. Enable routing for the new DB cluster group, or omit the admin user credentials.";

/// What a MODIFY that names admin user credentials while routing is not enabled for the group is
/// refused with: the same rule at the other front door that takes the pair, worded for the change
/// it refuses rather than for a group being created, and interpolating nothing for the reason
/// above.
pub const ADMIN_USER_NEEDS_ROUTING_ON_MODIFY_MESSAGE: &str =
    "Aurora can't modify the DB cluster group with admin user credentials because routing isn't \
     enabled. Enable routing for the DB cluster group, or omit the admin user credentials.";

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
    /// The engine version the GROUP runs: the LATEST release its engine publishes, which is the
    /// release Amazon RDS creates a DB cluster group at
    /// ([`crate::ops::describe_db_engine_versions::newest_published_version`]), and the version an
    /// applied `ModifyDBClusterGroup` upgrade moved it to.
    ///
    /// It is the floor a DB cluster has to reach to JOIN the group where the group holds no
    /// member to read a floor off yet
    /// ([`ComAmazonawsRdsAmazonrdsv19State::db_cluster_group_engine_version_floor`]): the group's
    /// members are upgraded in waves to one engine version, so a cluster below the version the
    /// group itself runs is one no wave of the group could carry.
    ///
    /// `None` for a group whose engine this service publishes no release for, which stands on no
    /// version at all.
    pub engine_version: Option<String>,
    /// `PreferredMaintenanceWindow`, stored in the form this front door reports it in: the
    /// window the request wrote, with its day abbreviations in the `Ddd` form the member
    /// publishes its valid days in ([`published_maintenance_window`]).
    ///
    /// The member is a plain String — "the weekly time range during which system maintenance
    /// can occur … Format: `ddd:hh24:mi-ddd:hh24:mi`" with "Valid Days: Mon, Tue, Wed, Thu,
    /// Fri, Sat, Sun" — and a DB cluster group's envelopes carry those abbreviations as the
    /// member publishes them, which is what lets a caller that diffs its desired configuration
    /// against the reported one find them equal. The DB instance and DB cluster front doors
    /// report their own windows folded ([`stored_maintenance_window`]), which is the form THOSE
    /// resources report.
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
    /// The member DB clusters, in the order they joined: `AddDBClusterToDBClusterGroup` is
    /// what adds one, so a group this create has just made has none. Bounded by
    /// [`MAX_MEMBER_CLUSTERS_PER_DB_CLUSTER_GROUP`].
    ///
    /// The membership is held HERE and nowhere else — a member DB cluster reports the group it
    /// belongs to by this list being read when the cluster is projected
    /// ([`ComAmazonawsRdsAmazonrdsv19State::cluster_group_membership_of`]), the way a cluster's
    /// own members are read off the DB instance records — so a cluster and its group cannot
    /// disagree about whether it is in the group.
    pub members: Vec<DbClusterGroupMemberRecord>,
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
    /// The engine-version upgrade a modify staged and the clock has not applied yet; see
    /// [`PendingClusterGroupUpgrade`].
    pub pending_engine_version: Option<PendingClusterGroupUpgrade>,
}

/// One member DB cluster of a DB cluster group: the cluster it is, and the UPGRADE WAVE it
/// holds in the group.
///
/// `DBClusterGroupUpgradeWave` is "the upgrade wave to assign to the DB cluster in the DB
/// cluster group … Amazon RDS upgrades its member DB clusters in waves, in ascending order of
/// wave number": the wave is a property of the MEMBERSHIP rather than of the cluster — a
/// cluster that belongs to no group has none, which is what its envelope reports by carrying
/// no wave at all — so it is held beside the ARN that names the member.
#[derive(Debug, Clone)]
pub struct DbClusterGroupMemberRecord {
    /// `DBClusterGroupMember$DBClusterArn`: "the Amazon Resource Name (ARN) for the DB
    /// cluster", which is how the group names a member rather than by an identifier a rename
    /// could move.
    pub cluster_arn: String,
    /// The member's upgrade wave, within [`DB_CLUSTER_GROUP_UPGRADE_WAVE_RANGE`]:
    /// [`DEFAULT_DB_CLUSTER_GROUP_UPGRADE_WAVE`] where the add named none, and whatever
    /// `ModifyDBCluster` moved it to later ("to change the wave later, use ModifyDBCluster").
    pub upgrade_wave: i32,
}

/// What a MEMBER DB cluster reports about the DB cluster group it belongs to: the group's
/// identifier and the member's own upgrade wave, both "returned only for a DB cluster that
/// belongs to a DB cluster group".
///
/// Read off the GROUP's record when the cluster is projected
/// ([`ComAmazonawsRdsAmazonrdsv19State::cluster_group_membership_of`]), never copied onto the
/// cluster: a copy would still name a group the remove took the cluster out of.
#[derive(Debug, Clone)]
pub struct ClusterGroupMembership {
    /// `DBCluster$DBClusterGroupIdentifier`: "the identifier of the DB cluster group that the
    /// DB cluster belongs to".
    pub group_identifier: String,
    /// `DBCluster$DBClusterGroupUpgradeWave`: "the upgrade wave of the DB cluster in its DB
    /// cluster group".
    pub upgrade_wave: i32,
}

/// An engine-version upgrade `ModifyDBClusterGroup` accepted and the clock has yet to apply.
///
/// `EngineVersion` is "the engine version to upgrade the member DB clusters of the DB cluster
/// group to. Until the upgrade is applied, the version is shown in the `PendingModifiedValues`
/// of the DB cluster group", and `ApplyImmediately` decides WHEN it is applied: "whether to
/// apply the engine version upgrade as soon as possible, regardless of the
/// `PreferredMaintenanceWindow` setting … If this parameter is disabled, the upgrade is applied
/// during the next maintenance window." So the version waits here with the instant it is owed
/// at, and the group reports it as pending until then.
#[derive(Debug, Clone)]
pub struct PendingClusterGroupUpgrade {
    /// The version the member DB clusters are upgraded to when the upgrade is applied.
    pub engine_version: String,
    /// The instant the upgrade is due where the request asked for it "as soon as possible", or
    /// `None` where it left the upgrade for the group's next maintenance window.
    pub due_at: Option<Instant>,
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

    /// The membership this group holds for the DB cluster whose ARN is `cluster_arn`, or
    /// `None` where that cluster is not one of its members.
    pub fn member(&self, cluster_arn: &str) -> Option<&DbClusterGroupMemberRecord> {
        self.members
            .iter()
            .find(|member| member.cluster_arn == cluster_arn)
    }

    /// The membership above, for a caller that is about to CHANGE the member's upgrade wave.
    pub fn member_mut(&mut self, cluster_arn: &str) -> Option<&mut DbClusterGroupMemberRecord> {
        self.members
            .iter_mut()
            .find(|member| member.cluster_arn == cluster_arn)
    }

    /// Whether the group already holds every member it can
    /// ([`MAX_MEMBER_CLUSTERS_PER_DB_CLUSTER_GROUP`]), which is the modelled
    /// `DBClusterGroupMemberQuotaExceededFault`.
    pub fn is_full(&self) -> bool {
        self.members.len() >= MAX_MEMBER_CLUSTERS_PER_DB_CLUSTER_GROUP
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

    /// Report `modifying` — "Amazon RDS is applying a change to the DB cluster group" — for the
    /// span a change the group has to be taken out of service for takes, after which the clock
    /// brings it back to `available`. The group's routing endpoint reaches its own `available`
    /// at that same instant ([`Self::settle`]), which is what a routing endpoint this change
    /// CREATED waits for.
    pub fn begin_modifying(&mut self) {
        self.status = DB_CLUSTER_GROUP_STATUS_MODIFYING.to_string();
        self.pending_status = Some(PendingStatus::in_a_moment(
            DB_CLUSTER_GROUP_STATUS_AVAILABLE,
        ));
    }

    /// Stage the engine-version upgrade a modify accepted: the group reports it in
    /// `PendingModifiedValues` until the clock applies it, and reports `upgrading` — "Amazon
    /// RDS is upgrading the DB cluster group" — for the span of an upgrade asked for as soon as
    /// possible. An upgrade left for the next maintenance window changes no status: nothing is
    /// being applied to the group yet.
    pub fn begin_engine_version_upgrade(&mut self, engine_version: String, immediately: bool) {
        let due_at = match immediately {
            true => {
                let pending = PendingStatus::in_a_moment(DB_CLUSTER_GROUP_STATUS_AVAILABLE);
                let due_at = pending.due_at;
                self.status = DB_CLUSTER_GROUP_STATUS_UPGRADING.to_string();
                self.pending_status = Some(pending);
                Some(due_at)
            }
            false => None,
        };
        self.pending_engine_version = Some(PendingClusterGroupUpgrade {
            engine_version,
            due_at,
        });
    }

    /// The engine version a staged upgrade is owed AT `now`, which is when `ApplyImmediately`
    /// asked for it or when the group's own maintenance window has come round for one that was
    /// left for it ([`change_is_due`]) — `None` while nothing is owed.
    ///
    /// Reporting it does not apply it: the caller that takes the version is what writes it onto
    /// the member DB clusters ([`ComAmazonawsRdsAmazonrdsv19State::settle_db_cluster_groups`]),
    /// because the members are records of their own.
    pub(super) fn due_engine_version_upgrade(&self, now: Instant) -> Option<String> {
        let upgrade = self.pending_engine_version.as_ref()?;
        change_is_due(
            upgrade.due_at,
            Some(self.preferred_maintenance_window.as_str()),
            now,
        )
        .then(|| upgrade.engine_version.clone())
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

    /// Whether the group reports POINT-IN-TIME RESTORE bounds.
    ///
    /// "The earliest time to which the DB cluster group can be restored with point-in-time
    /// restore" and the latest are bounds of a restore a caller could make NOW: a group that is
    /// still being created has no backup to restore from yet, and one whose delete has been
    /// accepted — a delete that "can't be canceled or reverted after it begins" — is on its way
    /// out and no longer restorable, so neither reports a bound. Every other status does: the
    /// group's automated backups cover it while a change is being applied just as they do while
    /// it is idle.
    fn reports_a_restorable_window(&self) -> bool {
        self.status != DB_CLUSTER_GROUP_STATUS_CREATING && !self.is_deleting()
    }

    /// Project the stored record onto the modelled `DBClusterGroup` output shape — the ONE
    /// projection every operation that reports a DB cluster group answers with, so a create
    /// and a read cannot disagree about what it publishes.
    pub fn to_wire(&self) -> DBClusterGroup {
        // "The earliest and latest time to which you can restore the DB cluster group": the
        // window its automated backups cover — `BackupRetentionPeriod` days back from the
        // instant they cover up to, and never before the group was created — read through the
        // one reading of a restore window this service has, which is also what the group's
        // automated backups report ([`Self::automated_backup_to_wire`]), so the two cannot
        // disagree about what a restore can target.
        let restorable = self.reports_a_restorable_window().then(|| {
            super::instance_automated_backups::restore_window(
                now_as_wire_timestamp(),
                self.create_time,
                self.backup_retention_period,
            )
        });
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
            // "Changes to the DB cluster group that are pending": the one change this shape
            // carries is the engine version an upgrade has been asked for and the clock has
            // not applied yet — "until the upgrade is applied, the version is shown in the
            // PendingModifiedValues of the DB cluster group" — so a group with nothing
            // outstanding reports none rather than an empty structure.
            pending_modified_values: self.pending_engine_version.as_ref().map(|upgrade| {
                DBClusterGroupPendingModifiedValues {
                    engine_version: Some(upgrade.engine_version.clone()),
                }
            }),
            preferred_maintenance_window: Some(self.preferred_maintenance_window.clone()),
            copy_tags_to_snapshot: Some(self.copy_tags_to_snapshot),
            preferred_backup_window: Some(self.preferred_backup_window.clone()),
            backup_retention_period: Some(self.backup_retention_period),
            // "The earliest time to which the DB cluster group can be restored with
            // point-in-time restore" and the latest: the bounds of the window above, reported
            // for every status that HAS one ([`Self::reports_a_restorable_window`]).
            earliest_restorable_time: restorable
                .as_ref()
                .and_then(|window| window.earliest_time),
            latest_restorable_time: restorable.as_ref().and_then(|window| window.latest_time),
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
                self.members
                    .iter()
                    .map(|member| DBClusterGroupMember {
                        db_cluster_arn: Some(member.cluster_arn.clone()),
                    })
                    .collect(),
            ),
            admin_username: self.admin_username.clone(),
        }
    }
}

impl ComAmazonawsRdsAmazonrdsv19State {
    /// The engine versions the MEMBER DB clusters of `group` are running, read off those
    /// clusters' own records — the versions `MinEngineVersion` ("the lowest engine version among
    /// the member DB clusters of the DB cluster group") and `MaxEngineVersion` are the bounds of,
    /// and the versions the group's engine-version floor is read from
    /// ([`Self::db_cluster_group_engine_version_floor`]).
    ///
    /// A member whose cluster this store no longer holds, and one whose record carries no
    /// version, contribute none: the group reports the versions its members RUN rather than a
    /// version nothing is running.
    pub fn db_cluster_group_member_engine_versions(
        &self,
        group: &DbClusterGroupRecord,
    ) -> Vec<String> {
        group
            .members
            .iter()
            .filter_map(|member| self.resolve_db_cluster(&group.region, &member.cluster_arn))
            .filter_map(|cluster| cluster.engine_version.clone())
            .collect()
    }

    /// `MinEngineVersion` and `MaxEngineVersion`: "the lowest engine version among the member DB
    /// clusters of the DB cluster group" and the highest, ordered by the release order the
    /// group's engine publishes
    /// ([`crate::ops::describe_db_engine_versions::published_version_rank`]).
    ///
    /// A group that holds no member reports neither, and so does one whose members all run
    /// releases this service publishes no order for: a bound is reported only where the versions
    /// it is read from can be ordered.
    pub fn db_cluster_group_engine_version_bounds(
        &self,
        group: &DbClusterGroupRecord,
    ) -> (Option<String>, Option<String>) {
        let mut ranked: Vec<(usize, String)> = self
            .db_cluster_group_member_engine_versions(group)
            .into_iter()
            .filter_map(|version| {
                crate::ops::describe_db_engine_versions::published_version_rank(
                    &group.engine,
                    &version,
                )
                .map(|rank| (rank, version))
            })
            .collect();
        ranked.sort_by_key(|(rank, _)| *rank);
        let lowest = ranked.first().map(|(_, version)| version.clone());
        let highest = ranked.last().map(|(_, version)| version.clone());
        (lowest, highest)
    }

    /// The engine version a DB cluster must be AT OR ABOVE to join `group`: the lowest version
    /// among its members, which is the version the group reports as its `MinEngineVersion`, and
    /// the version the GROUP itself runs ([`DbClusterGroupRecord::engine_version`]) while it
    /// holds no member to read one off.
    ///
    /// A DB cluster group upgrades its member DB clusters in waves to one engine version, so a
    /// candidate below the floor the group already stands on is a member that wave could not
    /// carry — which is what `AddDBClusterToDBClusterGroup` refuses
    /// ([`cluster_below_cluster_group_minimum_version_message`]).
    pub fn db_cluster_group_engine_version_floor(
        &self,
        group: &DbClusterGroupRecord,
    ) -> Option<String> {
        self.db_cluster_group_engine_version_bounds(group)
            .0
            .or_else(|| group.engine_version.clone())
    }

    /// Project a stored DB cluster group onto the modelled `DBClusterGroup` output shape, with
    /// the engine-version bounds read from the records of its MEMBER DB clusters
    /// ([`Self::db_cluster_group_engine_version_bounds`]).
    ///
    /// The ONE way an operation reports a DB cluster group, so a create, a read and a
    /// modification cannot disagree about what it publishes.
    pub fn db_cluster_group_to_wire(&self, group: &DbClusterGroupRecord) -> DBClusterGroup {
        let (min_engine_version, max_engine_version) =
            self.db_cluster_group_engine_version_bounds(group);
        DBClusterGroup {
            min_engine_version,
            max_engine_version,
            ..group.to_wire()
        }
    }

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

    /// The DB cluster group of `region` whose member list holds `cluster_arn`, or `None` for a
    /// cluster that belongs to none.
    ///
    /// The ONE question every caller asks about a cluster's membership — the add that refuses a
    /// second one, the remove and the delete that is blocked by it, and the projection that
    /// reports it — so none of them can read the membership differently.
    pub fn db_cluster_group_of_member(
        &self,
        region: &str,
        cluster_arn: &str,
    ) -> Option<&DbClusterGroupRecord> {
        self.db_cluster_groups_in(region)
            .into_iter()
            .find(|group| group.member(cluster_arn).is_some())
    }

    /// The KEY of the DB cluster group of `region` whose member list holds `cluster_arn`, for a
    /// caller that is about to change that membership.
    pub fn db_cluster_group_key_of_member(
        &self,
        region: &str,
        cluster_arn: &str,
    ) -> Option<RegionalKey> {
        let group = self.db_cluster_group_of_member(region, cluster_arn)?;
        Some((group.region.clone(), group.identifier.clone()))
    }

    /// What the cluster whose ARN is `cluster_arn` reports about the DB cluster group it
    /// belongs to ([`ClusterGroupMembership`]), and `None` for a cluster that belongs to none.
    pub fn cluster_group_membership_of(
        &self,
        region: &str,
        cluster_arn: &str,
    ) -> Option<ClusterGroupMembership> {
        let group = self.db_cluster_group_of_member(region, cluster_arn)?;
        let member = group.member(cluster_arn)?;
        Some(ClusterGroupMembership {
            group_identifier: group.identifier.clone(),
            upgrade_wave: member.upgrade_wave,
        })
    }

    /// Materialise the transitions the DB cluster groups of `region` owe at `now`, and drop
    /// the records whose pending change was their removal.
    ///
    /// `pub(super)` because it is one step of [`Self::settle_due_transitions`], which is the
    /// one place a handler settles a Region's clock from.
    pub(super) fn settle_db_cluster_groups(&mut self, region: &str, now: Instant) {
        let mut gone: Vec<RegionalKey> = Vec::new();
        // The engine-version upgrades this settle applies, each with the member DB clusters it
        // is owed to: collected here because those members are records of their own and the
        // range below borrows the group map mutably.
        let mut upgraded: Vec<(Vec<String>, String)> = Vec::new();
        for (key, group) in self
            .db_cluster_groups
            .range_mut((region.to_string(), String::new())..)
        {
            if key.0 != region {
                break;
            }
            // Read BEFORE the status settle, so an upgrade and the status it moves land
            // together: the group leaves `upgrading` at the same instant its members carry the
            // new version.
            if let Some(engine_version) = group.due_engine_version_upgrade(now) {
                group.pending_engine_version = None;
                // The GROUP runs the version it was upgraded to from now on, which is the floor
                // a DB cluster has to reach to join it while it holds no member
                // ([`DbClusterGroupRecord::engine_version`]).
                group.engine_version = Some(engine_version.clone());
                upgraded.push((
                    group
                        .members
                        .iter()
                        .map(|member| member.cluster_arn.clone())
                        .collect(),
                    engine_version,
                ));
            }
            if group.settle(now) {
                gone.push(key.clone());
            }
        }
        // "The engine version that the member DB clusters of the DB cluster group will be
        // upgraded to": the upgrade is applied to the MEMBERS, so each one carries the version
        // from now on and the group's report of its members' versions follows from theirs. The
        // members are addressed by the ARNs the group itself carries, over a map this Region's
        // own quotas bound.
        for (member_arns, engine_version) in upgraded {
            let members: Vec<RegionalKey> = self
                .db_clusters
                .iter()
                .filter(|(key, cluster)| key.0 == region && member_arns.contains(&cluster.arn()))
                .map(|(key, _)| key.clone())
                .collect();
            for key in members {
                if let Some(cluster) = self.db_clusters.get_mut(&key) {
                    cluster.engine_version = Some(engine_version.clone());
                }
            }
        }
        for key in gone {
            self.db_cluster_groups.remove(&key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seconds in one day — the unit `BackupRetentionPeriod` counts in: "the number of days for
    /// which automated backups of the DB cluster group are retained".
    const A_DAY: f64 = 24.0 * 60.0 * 60.0;

    /// How far apart two instants this projection derived may lie and still be read as the same
    /// one.
    ///
    /// The projection reads the clock once per call, so the bounds it answers are exact to well
    /// under a second; a whole minute of room keeps every assertion below independent of how
    /// fast or how loaded the host is, while still being far narrower than the day the closest
    /// two retention periods differ by.
    const SAME_INSTANT_SECONDS: f64 = 60.0;

    /// What the earliest point-in-time bound of one row is pinned to.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum EarliestBound {
        /// The group reports no bounds at all.
        None,
        /// The window reaches back to the moment the group was created, because its automated
        /// backups hold nothing older than the group itself.
        CreateTime,
        /// The window reaches `BackupRetentionPeriod` days back from the instant the backups
        /// cover up to, because the group is older than that.
        RetentionBack,
    }

    /// One row of the restorable-bounds table: a stored group, and what it reports for the
    /// point-in-time restore window.
    #[derive(Debug)]
    struct RestorableCase {
        case: &'static str,
        status: &'static str,
        /// How long ago the group was created, in the days its retention is counted in.
        created_days_ago: f64,
        backup_retention_period: i32,
        earliest: EarliestBound,
    }

    /// The rows: every status the group's own vocabulary holds, each published bound of
    /// `BackupRetentionPeriod` and its default, and a group younger as well as older than the
    /// period it retains.
    const RESTORABLE_CASES: &[RestorableCase] = &[
        RestorableCase {
            case: "available, retained a day, created long before that",
            status: DB_CLUSTER_GROUP_STATUS_AVAILABLE,
            created_days_ago: 100.0,
            // The published floor of `BackupRetentionPeriod`: "must be a value from 1 to 35".
            backup_retention_period: 1,
            earliest: EarliestBound::RetentionBack,
        },
        RestorableCase {
            case: "available, retained the published ceiling, created long before that",
            status: DB_CLUSTER_GROUP_STATUS_AVAILABLE,
            created_days_ago: 100.0,
            // The published ceiling of the same member.
            backup_retention_period: 35,
            earliest: EarliestBound::RetentionBack,
        },
        RestorableCase {
            case: "available, retained a week, created long before that",
            status: DB_CLUSTER_GROUP_STATUS_AVAILABLE,
            created_days_ago: 40.0,
            backup_retention_period: 7,
            earliest: EarliestBound::RetentionBack,
        },
        RestorableCase {
            case: "available, younger than the period it retains",
            status: DB_CLUSTER_GROUP_STATUS_AVAILABLE,
            created_days_ago: 0.5,
            backup_retention_period: 35,
            earliest: EarliestBound::CreateTime,
        },
        RestorableCase {
            case: "available, created moments ago with the default retention",
            status: DB_CLUSTER_GROUP_STATUS_AVAILABLE,
            created_days_ago: 0.0,
            backup_retention_period: DEFAULT_DB_CLUSTER_GROUP_BACKUP_RETENTION_PERIOD,
            earliest: EarliestBound::CreateTime,
        },
        RestorableCase {
            case: "a change being applied does not interrupt the backups",
            status: DB_CLUSTER_GROUP_STATUS_MODIFYING,
            created_days_ago: 100.0,
            backup_retention_period: 5,
            earliest: EarliestBound::RetentionBack,
        },
        RestorableCase {
            case: "an upgrade being applied does not interrupt them either",
            status: DB_CLUSTER_GROUP_STATUS_UPGRADING,
            created_days_ago: 10.0,
            backup_retention_period: 5,
            earliest: EarliestBound::RetentionBack,
        },
        RestorableCase {
            case: "a group still being created has no backup to restore from",
            status: DB_CLUSTER_GROUP_STATUS_CREATING,
            created_days_ago: 0.0,
            backup_retention_period: 5,
            earliest: EarliestBound::None,
        },
        RestorableCase {
            case: "a group on its way out is no longer restorable",
            status: DB_CLUSTER_GROUP_STATUS_DELETING,
            created_days_ago: 10.0,
            backup_retention_period: 5,
            earliest: EarliestBound::None,
        },
    ];

    /// RULE: a DB cluster group whose automated backups are in effect reports both
    /// point-in-time bounds, the window ending at the instant its backups cover up to and
    /// reaching `BackupRetentionPeriod` days back from it, never before the group itself
    /// existed; a group with no backup to restore from reports neither bound.
    #[test]
    fn the_restorable_bounds_follow_the_groups_retention_and_its_creation() {
        for row in RESTORABLE_CASES {
            let group = group_for_tests(row);
            let reported = group.to_wire();
            let (earliest, latest) = (
                reported.earliest_restorable_time,
                reported.latest_restorable_time,
            );
            if row.earliest == EarliestBound::None {
                assert!(
                    earliest.is_none() && latest.is_none(),
                    "case {:?}: expected no restore bounds, got {earliest:?}..{latest:?}",
                    row.case
                );
                continue;
            }
            let (Some(earliest), Some(latest)) = (earliest, latest) else {
                panic!(
                    "case {:?}: expected both restore bounds, got {earliest:?}..{latest:?}",
                    row.case
                );
            };
            let created = group.create_time.as_secs_f64();
            let (earliest, latest) = (earliest.as_secs_f64(), latest.as_secs_f64());
            assert!(
                earliest <= latest,
                "case {:?}: expected the window to run forwards, got {earliest}..{latest}",
                row.case
            );
            // The backups hold nothing from before the group existed, so neither bound can
            // name an instant before it was created.
            assert!(
                earliest >= created - SAME_INSTANT_SECONDS
                    && latest >= created - SAME_INSTANT_SECONDS,
                "case {:?}: expected both bounds at or after the create time {created}, got \
                 {earliest}..{latest}",
                row.case
            );
            match row.earliest {
                EarliestBound::None => unreachable!("answered above"),
                EarliestBound::CreateTime => assert!(
                    (earliest - created).abs() <= SAME_INSTANT_SECONDS,
                    "case {:?}: expected the window to begin at the create time {created}, got \
                     {earliest}",
                    row.case
                ),
                EarliestBound::RetentionBack => {
                    let retained = f64::from(row.backup_retention_period) * A_DAY;
                    let covered = latest - earliest;
                    assert!(
                        (covered - retained).abs() <= SAME_INSTANT_SECONDS,
                        "case {:?}: expected a window of {retained} seconds, got {covered}",
                        row.case
                    );
                    // ... and that window begins well after the group was created, which is
                    // what distinguishes it from the row above.
                    assert!(
                        earliest - created > SAME_INSTANT_SECONDS,
                        "case {:?}: expected the window to begin after the create time \
                         {created}, got {earliest}",
                        row.case
                    );
                }
            }
        }
    }

    /// RULE: the settings the projection reports are the ones the STORED record carries — it
    /// reads the record and composes nothing of its own, so a write that reached the record is
    /// what every later read answers with.
    #[test]
    fn the_projection_reports_the_settings_the_record_stores() {
        // The rows differ along every setting `ModifyDBClusterGroup` writes: both settings of
        // each boolean, the retention bounds, and a window named on different days and in
        // different cases.
        for (case, window, retention, copy_tags, protected) in [
            ("as created", "Sun:10:00-Sun:10:30", 2, false, false),
            ("modified", "Sun:09:00-Sun:09:30", 5, true, true),
            ("retention at the published floor", "MON:00:00-MON:00:30", 1, true, false),
            ("retention at the published ceiling", "sat:21:15-sun:00:45", 35, false, true),
        ] {
            let mut group = group_for_tests(&RESTORABLE_CASES[0]);
            group.preferred_maintenance_window = published_maintenance_window(window);
            group.backup_retention_period = retention;
            group.copy_tags_to_snapshot = copy_tags;
            group.deletion_protection = protected;
            let reported = group.to_wire();
            // The window is reported in the form the record stores, unchanged — the published
            // `Ddd` spelling of whatever case the request wrote.
            assert_eq!(
                reported.preferred_maintenance_window.as_deref(),
                Some(published_maintenance_window(window).as_str()),
                "case {case:?}: expected the stored window, got {:?}",
                reported.preferred_maintenance_window
            );
            for (member, expected, got) in [
                (
                    "BackupRetentionPeriod",
                    Some(retention).map(|value| value.to_string()),
                    reported.backup_retention_period.map(|value| value.to_string()),
                ),
                (
                    "CopyTagsToSnapshot",
                    Some(copy_tags.to_string()),
                    reported.copy_tags_to_snapshot.map(|value| value.to_string()),
                ),
                (
                    "DeletionProtection",
                    Some(protected.to_string()),
                    reported.deletion_protection.map(|value| value.to_string()),
                ),
            ] {
                assert_eq!(
                    got, expected,
                    "case {case:?}: expected {member} {expected:?}, got {got:?}"
                );
            }
        }
    }

    /// The stored DB cluster group one row stands for: created `created_days_ago` days before
    /// now, retaining the row's automated backups and reporting its status, with nothing
    /// pending and no routing endpoint — the shape every row of the table above differs from in
    /// those three fields alone.
    fn group_for_tests(row: &RestorableCase) -> DbClusterGroupRecord {
        DbClusterGroupRecord {
            identifier: "emu-cg-restore-bounds".to_string(),
            region: "us-west-2".to_string(),
            resource_id: mint_db_cluster_group_resource_id(1),
            status: row.status.to_string(),
            engine: "aurora-mysql".to_string(),
            engine_version: None,
            preferred_maintenance_window: published_maintenance_window(
                DEFAULT_PREFERRED_MAINTENANCE_WINDOW,
            ),
            preferred_backup_window: DEFAULT_PREFERRED_BACKUP_WINDOW.to_string(),
            backup_retention_period: row.backup_retention_period,
            copy_tags_to_snapshot: false,
            deletion_protection: false,
            admin_username: None,
            routing_enabled: false,
            routing_endpoint: None,
            create_time: ::aws_smithy_types::DateTime::from_secs_f64(
                now_as_wire_timestamp().as_secs_f64() - row.created_days_ago * A_DAY,
            ),
            members: Vec::new(),
            tags: Vec::new(),
            associated_resource_tags: ::std::collections::BTreeMap::new(),
            pending_status: None,
            pending_engine_version: None,
        }
    }
}
