// SPDX-License-Identifier: CC0-1.0

//! The resources an environment's configuration POINTS AT in other services, resolved
//! against the services that own them before the configuration is stored.
//!
//! Four members of an environment's configuration are references to resources Amazon MWAA
//! does not own: `ExecutionRoleArn` is "the Amazon Resource Name (ARN) of the execution role
//! in IAM that allows MWAA to access Amazon Web Services resources in your environment",
//! `SourceBucketArn` is "the ARN of the Amazon S3 bucket where your DAG code and supporting
//! files are stored", and `NetworkConfiguration.SubnetIds` / `.SecurityGroupIds` are the
//! subnets and security group IDs of the account's VPC. Each member's modelled `@pattern`
//! settles only the SHAPE of such a value — whether the resource it names exists, and whether
//! it can be used the way the configuration asks, is the OWNING service's to answer — so the
//! question is put to that service before an environment is left pointing at it:
//!
//! * the execution role is resolved against this account's IAM through the tree's one
//!   reading of a caller-supplied role
//!   ([`service_common::iam_role::held_role_is_unassumable_by_every`]): a role IAM HOLDS
//!   whose trust policy admits none of the service principals MWAA assumes it under
//!   ([`EXECUTION_ROLE_SERVICE_PRINCIPALS`]) is one this service could never run the
//!   environment as;
//! * the DAG location — `SourceBucketArn` together with `DagS3Path` — is resolved as the
//!   location the environment's execution role has to READ: Amazon S3 is asked with
//!   `GetBucketLocation` which Region the bucket is in ("the bucket must be in the same
//!   Region as the environment"), and the permissions in force on that role over that
//!   location are asked of the services that hold them ([`service_common::s3_object_authorization`]).
//!   A store that answers it holds no such bucket and documents that withhold the read are
//!   the SAME fault to a caller — the location cannot be read as that role — so they are
//!   worded alike ([`unreadable_dag_location_message`]);
//! * the subnets are resolved against Amazon EC2 with `DescribeSubnets` and the security
//!   groups with `DescribeSecurityGroups`, each selected by an id filter, so an identifier
//!   the account has no resource for is an absent row rather than a failure of the whole
//!   read. A subnet is EC2's resource, and the tree's one answer to "which subnets does this
//!   account have" is EC2's own ([`service_common::network`]).
//!
//! Every call is made over the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]), which dispatches to a service
//! registered in THIS process: no socket is opened, no name is resolved, and the only Region
//! text that reaches an endpoint authority is a Region label
//! ([`service_common::arn::region_label`]).
//!
//! Nothing is refused on evidence this emulator does not have. This service keeps only the
//! identifiers a request carried — it reports no VPC, no bucket Region and no role of its
//! own read off those answers — so it GATES on what the owning service said and refuses
//! nothing on silence: an emulator with no IAM, no Amazon S3 or no Amazon EC2 mounted, a hop
//! that did not complete, an answer that could not be read, and a role this account's IAM
//! holds nothing under (an execution role is routinely provisioned out of band) all leave
//! the request served, which is the reading this project's own contract for a resolved
//! reference states ([`service_common::network`]).
//!
//! The question is stated ONCE here for every operation that stores a configuration, so
//! `CreateEnvironment` and `UpdateEnvironment` resolve the references the same way, with the
//! same grounds and the same refusals. A refused request writes nothing, so the environment
//! is left exactly as it was.

use ::smithy_server_runtime::OperationContext;

/// The service principals an Amazon MWAA execution role's trust policy names: the ones the
/// documented execution-role trust policy of an environment admits
/// (`airflow-env.amazonaws.com` for the environment's own components, and the service's own
/// principal over its ARN namespace [`crate::state::ARN_SERVICE`]).
///
/// A role is unusable only when its trust policy admits NEITHER: each of them names this
/// same service, so a document naming either one is a role MWAA can assume.
pub const EXECUTION_ROLE_SERVICE_PRINCIPALS: [&str; 2] =
    ["airflow-env.amazonaws.com", "airflow.amazonaws.com"];

/// The error code Amazon S3 answers a read of a bucket it does not hold with, and the ONE
/// answer a source bucket is refused on.
///
/// Matched exactly, because it is what tells S3's own answer apart from a failure to ask it:
/// a deployment with no object store mounted answers the read with something that carries no
/// such code, and that establishes nothing about the bucket.
const NO_SUCH_BUCKET_CODE: &str = "NoSuchBucket";

/// The Region a bucket whose location constraint is absent is in: "Buckets in Region
/// us-east-1 have a LocationConstraint of null"
/// (`GetBucketLocationOutput$LocationConstraint`).
const UNCONSTRAINED_BUCKET_REGION: &str = "us-east-1";

/// The Amazon S3 action reading a DAG location performs: an environment loads "your DAG code
/// and supporting files" out of the objects the location holds (`SourceBucketArn`), so the
/// read asked about is the read of those objects.
const DAG_READ_ACTION: &str = "s3:GetObject";

/// The `DescribeSecurityGroups` filter that selects groups BY ID (`group-id`, listed by that
/// operation's own `Filters` documentation).
///
/// A filter rather than `GroupIds`, so an identifier the account has no group for is an
/// absent row in an answer rather than a failure of the whole read: every identifier the
/// request named is still resolved against what EC2 does hold.
const GROUP_ID_FILTER: &str = "group-id";

/// The `DescribeSubnets` filter that selects subnets BY ID (`subnet-id`, listed by that
/// operation's own `Filters` documentation), read for the same reason [`GROUP_ID_FILTER`] is:
/// an identifier the account has no subnet for is an absent row in an answer rather than a
/// failure of the whole read.
const SUBNET_ID_FILTER: &str = "subnet-id";

/// The members of a configuration that name a resource of another service, exactly as ONE
/// request carried them.
///
/// `None` is "this request says nothing about that member": an update that names no
/// execution role leaves the one the environment already runs as, and nothing is resolved
/// for it. A create fills every member it stores.
#[derive(Debug, Default, Clone, Copy)]
pub struct RequestedDependencies<'a> {
    /// `ExecutionRoleArn`, the IAM role the environment runs as.
    pub execution_role_arn: Option<&'a str>,
    /// `NetworkConfiguration.SubnetIds`, the EC2 subnets the environment's network interfaces
    /// are placed in.
    pub subnet_ids: Option<&'a [String]>,
    /// `NetworkConfiguration.SecurityGroupIds`, the EC2 security groups that guard the
    /// environment's network interfaces.
    pub security_group_ids: Option<&'a [String]>,
    /// The Amazon S3 location the environment loads its DAG code from, when this request
    /// points the environment at one.
    pub dag_location: Option<DagLocation<'a>>,
}

/// The Amazon S3 location an environment loads its DAG code from, and the role that has to
/// read it: `SourceBucketArn` and `DagS3Path`, as the request would leave them, read as the
/// execution role the environment would then run as.
///
/// The three travel together because the question put to the owning services is one question:
/// whether THAT role can read THAT location. `execution_role_arn` is `None` when the request
/// establishes no role for it, which asks nothing of the role's permissions.
#[derive(Debug, Default, Clone, Copy)]
pub struct DagLocation<'a> {
    /// `SourceBucketArn`, the bucket the location is in.
    pub source_bucket_arn: &'a str,
    /// `DagS3Path`, "the relative path to the DAGs folder on your Amazon S3 bucket".
    pub dag_s3_path: &'a str,
    /// `ExecutionRoleArn`, the role the location is read as.
    pub execution_role_arn: Option<&'a str>,
}

/// The sentence the request is refused with when a reference it carries is one the owning
/// service answered is unusable, or `None` when every reference it carries resolves — which
/// includes every case where no owning service answered at all (see the module docs).
///
/// The references are resolved in the order the input shapes declare them, so one call
/// reports one fault, deterministically.
///
/// Called with NO store guard held: each of these is a call into another service of this
/// same emulator.
pub async fn unmet_dependency(
    ctx: &OperationContext<'_>,
    region: &str,
    requested: RequestedDependencies<'_>,
) -> Option<String> {
    if let Some(role_arn) = requested.execution_role_arn {
        if ::service_common::iam_role::held_role_is_unassumable_by_every(
            ctx,
            region,
            role_arn,
            &EXECUTION_ROLE_SERVICE_PRINCIPALS,
        )
        .await
        {
            return Some(unassumable_execution_role_message(role_arn));
        }
    }
    if let Some(subnet_ids) = requested.subnet_ids {
        if unverifiable_subnets(ctx, region, subnet_ids).await {
            return Some(UNVERIFIABLE_SUBNET_IDS_MESSAGE.to_string());
        }
    }
    if let Some(group_ids) = requested.security_group_ids {
        if let Some(absent) = absent_security_group(ctx, region, group_ids).await {
            return Some(absent_security_group_message(&absent));
        }
    }
    if let Some(location) = requested.dag_location {
        if let Some(refusal) = dag_location_refusal(ctx, region, location).await {
            return Some(refusal);
        }
    }
    None
}

/// What the services that own the DAG location answered about it, as the sentence this service
/// refuses the request with — or `None` when the location resolves, and whenever nothing was
/// established about it.
///
/// TWO answers refuse, and they are one fault to a caller: a store that holds no bucket of
/// that name, and documents in force that withhold the read of the location from the
/// environment's execution role. Neither can be read as that role, so both are worded as
/// [`unreadable_dag_location_message`] words it; a bucket the store holds in ANOTHER Region is
/// a different fault, and keeps its own sentence.
async fn dag_location_refusal(
    ctx: &OperationContext<'_>,
    region: &str,
    location: DagLocation<'_>,
) -> Option<String> {
    use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

    let bucket_arn = location.source_bucket_arn;
    // An `S3BucketArn` carries the bucket name as its whole resource field
    // (`^arn:aws(-[a-z]+)?:s3:::[a-z0-9.\-]+$`), read through the tree's one ARN parse. A
    // value that is no such ARN is the boundary validator's to refuse, not this reading's.
    let bucket = ::service_common::arn::parse_of(bucket_arn, "s3")?.resource;
    if bucket.is_empty() {
        return None;
    }
    // Caller-supplied Region text reaches the endpoint authority of the hop below, so it
    // travels only as a Region label; a request that carries none asks nothing.
    let region = ::service_common::arn::region_label(region)?;
    let answer = ::service_common::s3_client::s3_client(ctx.callback(), region)
        .get_bucket_location()
        .bucket(bucket.to_string())
        .send()
        .await;
    match answer {
        Ok(reported) => {
            let bucket_region = reported
                .location_constraint()
                .map(|constraint| constraint.as_str())
                .filter(|constraint| !constraint.is_empty())
                .unwrap_or(UNCONSTRAINED_BUCKET_REGION);
            if bucket_region != region {
                return Some(cross_region_source_bucket_message(
                    bucket_arn,
                    bucket_region,
                    region,
                ));
            }
            // The store holds the bucket here, so what is left to settle is whether the
            // environment's execution role may read the location in it.
            withheld_dag_read(ctx, region, location, bucket)
                .await
                .then(|| unreadable_dag_location_message(bucket, location.dag_s3_path))
        }
        // The store itself says it holds no such bucket, so there is no location for the
        // role to read: the refusal is grounded in its answer.
        Err(error) if error.code() == Some(NO_SUCH_BUCKET_CODE) => Some(
            unreadable_dag_location_message(bucket, location.dag_s3_path),
        ),
        // Anything else is this emulator failing to ASK rather than Amazon S3 reporting a
        // bucket it does not hold, so it grounds no refusal — and it is worth a warning,
        // because a deployment with no object store to ask is one where this gate does not
        // run. The caller's own value is rendered in its escaped `Debug` form, so a value
        // carrying a newline cannot forge a log line.
        Err(error) => {
            ::tracing::warn!(
                bucket = ?bucket,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "an environment's source bucket could not be resolved against Amazon S3"
            );
            None
        }
    }
}

/// Whether the permissions in force ANSWER that the environment's execution role cannot read
/// the objects the DAG location holds.
///
/// Two documents are in force on that read — the role's own identity-based policies and the
/// bucket's own policy — and within one account they are weighed TOGETHER, which is the
/// reading this tree states once ([`service_common::s3_object_authorization::call_decision`]).
/// A statement that says NO is an answer whoever carries it. A read no document allows is an
/// answer about the ROLE only where that role states identity-based policies at all: a role
/// carrying none is the routine state of one provisioned out of band, so its empty policy set
/// is no evidence about what the environment may read
/// ([`service_common::iam_role::role_states_permissions`]).
///
/// `false` — refuse nothing — for a location nothing answered about: a request that
/// establishes no execution role for it, a role this account's IAM holds nothing under, an
/// answer this emulator could not read, and a deployment with no IAM mounted to ask.
async fn withheld_dag_read(
    ctx: &OperationContext<'_>,
    region: &str,
    location: DagLocation<'_>,
    bucket: &str,
) -> bool {
    let Some(role_arn) = location.execution_role_arn else {
        return false;
    };
    let objects = dag_object_arn(location.source_bucket_arn, location.dag_s3_path);
    let document = ::service_common::s3_object_authorization::bucket_policy_document(
        ctx.callback(),
        region,
        bucket,
    )
    .await;
    let decision = ::service_common::s3_object_authorization::call_decision(
        ctx.callback(),
        region,
        role_arn,
        // The call carries no further spelling of the principal: this resolution asks what
        // the documents say about the role itself, and no session has been minted for it.
        &[],
        document.as_deref(),
        DAG_READ_ACTION,
        &objects,
    )
    .await;
    match decision {
        Some(::service_common::iam_authorization::Decision::Denied) => true,
        Some(::service_common::iam_authorization::Decision::NotStated) => {
            ::service_common::iam_role::role_states_permissions(ctx, region, role_arn).await
        }
        _ => false,
    }
}

/// The ARN of the objects a DAG location holds: every object under the DAG folder, which is
/// what loading an environment's DAG code reads.
///
/// Built from the bucket ARN the REQUEST carried, so the partition is the caller's own, and
/// from `DagS3Path` as a folder prefix — a path that names no folder (the empty string its
/// `@length(0, 1024)` admits) puts the DAG code at the root of the bucket.
fn dag_object_arn(bucket_arn: &str, dag_s3_path: &str) -> String {
    let folder = dag_s3_path.trim_matches('/');
    if folder.is_empty() {
        format!("{bucket_arn}/*")
    } else {
        format!("{bucket_arn}/{folder}/*")
    }
}

/// Whether Amazon EC2 reports NO subnet for one of `subnet_ids` — `false` when EC2 reports a
/// subnet for every identifier the request listed, and whenever EC2 answered nothing at all.
///
/// A subnet is EC2's resource, so this asks EC2 and reads its answer, keeping nothing of the
/// subnet: this service reports no VPC and no Availability Zone of its own, so it GATES on
/// existence and refuses nothing on silence — the reading the tree's contract states for a
/// gating service ([`service_common::network`]).
async fn unverifiable_subnets(
    ctx: &OperationContext<'_>,
    region: &str,
    subnet_ids: &[String],
) -> bool {
    if subnet_ids.is_empty() {
        return false;
    }
    // `SubnetList` is `@length(2, 2)`, so the selection one request asks about is bounded by
    // the boundary validator rather than by what the caller sends.
    let filter = ::aws_sdk_ec2::types::Filter::builder()
        .name(SUBNET_ID_FILTER)
        .set_values(Some(subnet_ids.to_vec()))
        .build();
    let Some(client) = ec2_client(ctx, region) else {
        return false;
    };
    let answer = client.describe_subnets().filters(filter).send().await;
    match answer {
        Ok(reported) => {
            let held: Vec<&str> = reported
                .subnets()
                .iter()
                .filter_map(::aws_sdk_ec2::types::Subnet::subnet_id)
                .collect();
            subnet_ids
                .iter()
                .any(|subnet_id| !held.contains(&subnet_id.as_str()))
        }
        // No answer, so nothing about the account's subnets was established — see
        // [`dag_location_refusal`] for why that refuses nothing.
        Err(error) => {
            ::tracing::warn!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the subnets a request named could not be resolved against Amazon EC2"
            );
            false
        }
    }
}

/// The first identifier of `group_ids` Amazon EC2 reports NO security group for, in the
/// order the request listed them — or `None` when EC2 reports one for every identifier, and
/// whenever EC2 answered nothing at all.
async fn absent_security_group(
    ctx: &OperationContext<'_>,
    region: &str,
    group_ids: &[String],
) -> Option<String> {
    if group_ids.is_empty() {
        return None;
    }
    // `SecurityGroupList` is `@length(1, 5)`, so the selection one request asks about is
    // bounded by the boundary validator rather than by what the caller sends.
    let filter = ::aws_sdk_ec2::types::Filter::builder()
        .name(GROUP_ID_FILTER)
        .set_values(Some(group_ids.to_vec()))
        .build();
    let answer = ec2_client(ctx, region)?
        .describe_security_groups()
        .filters(filter)
        .send()
        .await;
    match answer {
        Ok(reported) => {
            let held: Vec<&str> = reported
                .security_groups()
                .iter()
                .filter_map(::aws_sdk_ec2::types::SecurityGroup::group_id)
                .collect();
            group_ids
                .iter()
                .find(|group_id| !held.contains(&group_id.as_str()))
                .cloned()
        }
        // No answer, so nothing about the account's security groups was established — see
        // [`dag_location_refusal`] for why that refuses nothing.
        Err(error) => {
            ::tracing::warn!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the security groups a request named could not be resolved against Amazon EC2"
            );
            None
        }
    }
}

/// An Amazon EC2 client over the in-process callback into this same emulator, or `None` when
/// the request carries no Region label to address it in.
///
/// The callback is the framework's seam for calling another emulated service: it dispatches
/// in process, so the endpoint URL below is addressing for that transport rather than a host
/// anything connects to — which is also why there is nothing to retry, time out, watch for a
/// stalled stream or cache an identity for.
fn ec2_client(ctx: &OperationContext<'_>, region: &str) -> Option<::aws_sdk_ec2::Client> {
    let region = ::service_common::arn::region_label(region)?;
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_ec2::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://ec2.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled())
        .build();
    Some(::aws_sdk_ec2::Client::from_conf(config))
}

/// How this service words a configuration naming an execution role it cannot run an
/// environment as: the member at fault and the value the REQUEST carried.
#[must_use]
pub fn unassumable_execution_role_message(role_arn: &str) -> String {
    format!("ExecutionRoleArn {role_arn} is not an IAM role Amazon MWAA can assume.")
}

/// How this service words a configuration whose DAG location cannot be read as the
/// environment's execution role: the location itself, as `<bucket>/<DagS3Path>`.
///
/// The whole sentence but the location is fixed text, and it reports on the ROLE's access
/// rather than on the bucket's existence, because that is the one question asked of the
/// location — a bucket no store holds and a location no document opens to the role are both
/// locations the environment could not load its DAG code from. `bucket` is the bucket NAME the
/// request's `SourceBucketArn` carries and `dag_s3_path` its own `DagS3Path`, so the location
/// is named the way an object store addresses it.
#[must_use]
pub fn unreadable_dag_location_message(bucket: &str, dag_s3_path: &str) -> String {
    format!("Provided role does not have sufficient permissions for s3 location {bucket}/{dag_s3_path}")
}

/// How this service words a configuration naming a DAG source bucket Amazon S3 holds in
/// ANOTHER Region than the environment's: the member at fault, the value the request
/// carried, the Region S3 reported for the bucket and the Region the environment lives in.
#[must_use]
pub fn cross_region_source_bucket_message(
    bucket_arn: &str,
    bucket_region: &str,
    environment_region: &str,
) -> String {
    format!(
        "SourceBucketArn {bucket_arn} names an Amazon S3 bucket in {bucket_region}. The \
         bucket must be in the same Region as the environment, {environment_region}."
    )
}

/// How this service words a configuration whose subnets Amazon EC2 reports none of.
///
/// The whole sentence is fixed text: it names neither the member nor any identifier the
/// request carried, and states both halves of why a subnet may not resolve — that the
/// identifiers may be wrong, and that the caller may not be allowed to read them.
pub const UNVERIFIABLE_SUBNET_IDS_MESSAGE: &str =
    "Provided subnet IDs could not be verified. Please check if the subnet IDs are correct \
     and you have the required permissions to read their details.";

/// How this service words a configuration naming a security group Amazon EC2 has none of.
#[must_use]
pub fn absent_security_group_message(group_id: &str) -> String {
    format!(
        "NetworkConfiguration.SecurityGroupIds names the security group {group_id}, which \
         does not exist."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: each refusal names the member at fault and the value the REQUEST carried, so a
    /// caller sees which reference of its configuration could not be resolved.
    ///
    /// The rows differ along which member is at fault and which form its value takes — a role
    /// under a path, a group id, and a bucket in another Region.
    #[test]
    fn every_refusal_names_the_member_at_fault_and_the_value_the_request_carried() {
        let rows: &[(&str, String, &str, &str)] = &[
            (
                "a role of this account",
                unassumable_execution_role_message("arn:aws:iam::000000000000:role/mwaa"),
                "ExecutionRoleArn",
                "arn:aws:iam::000000000000:role/mwaa",
            ),
            (
                "a role under a path",
                unassumable_execution_role_message(
                    "arn:aws:iam::000000000000:role/service-role/mwaa",
                ),
                "ExecutionRoleArn",
                "arn:aws:iam::000000000000:role/service-role/mwaa",
            ),
            (
                "a bucket in another Region",
                cross_region_source_bucket_message(
                    "arn:aws:s3:::dags",
                    "eu-west-1",
                    "us-east-1",
                ),
                "SourceBucketArn",
                "eu-west-1",
            ),
            (
                "a security group id",
                absent_security_group_message("sg-0a1b2c3d"),
                "NetworkConfiguration.SecurityGroupIds",
                "sg-0a1b2c3d",
            ),
        ];
        for (case, message, member, value) in rows {
            assert!(
                message.contains(member),
                "case {case:?}: expected the refusal to name {member:?}, got {message:?}"
            );
            assert!(
                message.contains(value),
                "case {case:?}: expected the refusal to carry {value:?}, got {message:?}"
            );
        }
    }

    /// RULE: a DAG location the environment's execution role cannot read is refused with the
    /// sentence that reports on the role's access, carrying the location as
    /// `<bucket>/<DagS3Path>` — the bucket NAME the request's `SourceBucketArn` carries and
    /// the request's own `DagS3Path`, with nothing else interpolated.
    ///
    /// The rows differ along the form the location takes: the usual folder, a nested folder,
    /// a folder written with a trailing slash, a bucket name carrying a dot, and the empty
    /// path `DagS3Path`'s `@length(0, 1024)` admits.
    #[test]
    fn an_unreadable_dag_location_is_refused_by_the_location_it_names() {
        // (case, bucket, DagS3Path)
        let rows = [
            ("the usual DAGs folder", "mwaa-dags", "dags"),
            ("a nested folder", "mwaa-dags", "airflow/dags"),
            ("a folder written with a trailing slash", "mwaa-dags", "dags/"),
            ("a bucket name carrying a dot", "dags.example", "dags"),
            ("the empty path, which is the bucket root", "mwaa-dags", ""),
        ];
        for (case, bucket, path) in rows {
            let message = unreadable_dag_location_message(bucket, path);
            let expected = format!(
                "Provided role does not have sufficient permissions for s3 location \
                 {bucket}/{path}"
            );
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// RULE: the read asked of the permissions in force is the read of the objects the DAG
    /// folder holds, addressed under the partition of the bucket ARN the REQUEST carried.
    ///
    /// The rows differ along the form the path takes (a folder, a nested folder, one written
    /// with either slash, the empty path) and along the partition of the bucket ARN.
    #[test]
    fn the_read_asked_about_addresses_every_object_under_the_dag_folder() {
        // (case, SourceBucketArn, DagS3Path, the ARN the read is asked about)
        let rows = [
            (
                "a folder",
                "arn:aws:s3:::mwaa-dags",
                "dags",
                "arn:aws:s3:::mwaa-dags/dags/*",
            ),
            (
                "a nested folder",
                "arn:aws:s3:::mwaa-dags",
                "airflow/dags",
                "arn:aws:s3:::mwaa-dags/airflow/dags/*",
            ),
            (
                "a folder written with a trailing slash",
                "arn:aws:s3:::mwaa-dags",
                "dags/",
                "arn:aws:s3:::mwaa-dags/dags/*",
            ),
            (
                "a folder written with a leading slash",
                "arn:aws:s3:::mwaa-dags",
                "/dags",
                "arn:aws:s3:::mwaa-dags/dags/*",
            ),
            (
                "the empty path, which is the bucket root",
                "arn:aws:s3:::mwaa-dags",
                "",
                "arn:aws:s3:::mwaa-dags/*",
            ),
            (
                "another partition",
                "arn:aws-cn:s3:::mwaa-dags",
                "dags",
                "arn:aws-cn:s3:::mwaa-dags/dags/*",
            ),
        ];
        for (case, bucket_arn, path, expected) in rows {
            let asked = dag_object_arn(bucket_arn, path);
            assert_eq!(
                asked, expected,
                "case {case:?}: expected the read of {expected:?}, got {asked:?}"
            );
        }
    }
}
