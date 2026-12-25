// SPDX-License-Identifier: CC0-1.0

//! The REGION rules of a monitor's resource lists: the whole of what decides
//! whether the `localResources` / `remoteResources` a request would leave a
//! monitor holding name places this service can measure network flows between.
//!
//! A monitor measures flows from the hosts its agent runs on, which are in the
//! Region the monitor lives in, so the model states what a pair of such lists may
//! name
//! (`smithy_query(query="doc",shape="CreateMonitorInput",member="localResources")`
//! and `member="remoteResources"`):
//!
//! * every local resource belongs to the current Region
//!   ([`LOCAL_RESOURCES_IN_CURRENT_REGION`]);
//! * every remote resource belongs to ONE Region
//!   ([`REMOTE_RESOURCES_IN_ONE_REGION`]);
//! * a remote list naming an Amazon Web Services service names nothing outside the
//!   current Region beside it ([`REMOTE_SERVICE_RESOURCES_IN_CURRENT_REGION`]);
//! * a remote resource in another Region is named by its Region alone
//!   ([`REMOTE_OTHER_REGION_IS_REGION_TYPED`]).
//!
//! Which Region an entry belongs to is read off the entry's OWN `identifier`, in
//! the form the model fixes for its `type` ([`entry_region`]): a Region's name, an
//! Availability Zone's name, or the Region segment of a VPC, subnet or cluster
//! ARN. An identifier that states no Region (a bare resource id, the name of a
//! service) places the entry nowhere, so the rules above have nothing to refuse
//! about it.
//!
//! Both write paths of a monitor's two lists decide this here — the create on the
//! lists it would store and the update on the lists it would leave behind — so one
//! pair of lists is admissible through both of them or through neither, and a
//! monitor the create could not mint cannot be grown into either. It is the
//! monitor counterpart of the scope rule in [`cross_region_targets`], and like it
//! the Region a list is held against is the Region of the RECORD the write lands
//! in.

use super::*;

/// The entry `type` whose `identifier` IS a Region name ("For a Region, this
/// identifier is the Region name, for example, us-west-2":
/// `smithy_query(query="shape",shape="MonitorRemoteResource")`), declared by both
/// `MonitorLocalResourceType` and `MonitorRemoteResourceType`.
const REGION_RESOURCE_TYPE: &str = "AWS::Region";

/// The remote-only entry `type` that names an Amazon Web Services service rather
/// than a place ("For a service, this identifier is one of the following strings:
/// S3 or DynamoDB"), so such an entry belongs to no Region of its own.
const SERVICE_RESOURCE_TYPE: &str = "AWS::AWSService";

/// The entry `type` whose `identifier` is an Availability Zone name ("For an
/// Availability Zone, this identifier is the AZ name, for example, us-west-2b"),
/// which is a Region name followed by the zone's letter.
const AVAILABILITY_ZONE_RESOURCE_TYPE: &str = "AWS::AvailabilityZone";

/// What an Amazon Resource Name opens with: the first `:`-separated segment of
/// the identifier a VPC, subnet or EKS cluster entry carries ("this identifier is
/// the VPC Amazon Resource Name (ARN), subnet ARN or cluster ARN").
const ARN_PREFIX: &str = "arn";

/// How many `:`-separated segments an ARN has before its resource part, and so
/// the position its Region segment is read from: `arn`, the partition, the
/// service, the Region, the account.
const ARN_REGION_SEGMENT: usize = 3;

/// The rule a local list is held to, as the model's own sentence for it: "Be
/// aware that all local resources must belong to the current Region."
pub const LOCAL_RESOURCES_IN_CURRENT_REGION: &str =
    "All local resources must belong to the current Region";

/// The first rule a remote list is held to, as the model states it: "All remote
/// resources that you specify must all belong to a single Region."
pub const REMOTE_RESOURCES_IN_ONE_REGION: &str =
    "All remote resources that you specify must all belong to a single Region";

/// The second, as the model states it: "If you specify Amazon Web Services
/// services as remote resources, any other remote resources that you specify must
/// be in the current Region."
pub const REMOTE_SERVICE_RESOURCES_IN_CURRENT_REGION: &str =
    "If you specify Amazon Web Services services as remote resources, any other remote \
     resources that you specify must be in the current Region";

/// The third, as the model states it: "When you specify a remote resource for
/// another Region, you can only specify the Region resource type. You cannot
/// specify a subnet, VPC, or Availability Zone in another Region."
pub const REMOTE_OTHER_REGION_IS_REGION_TYPED: &str =
    "When you specify a remote resource for another Region, you can only specify the Region \
     resource type";

/// The Region a resource-list entry belongs to, when its own `identifier` states
/// one — `None` when the identifier places the entry nowhere.
///
/// Each entry `type` fixes the form of its `identifier` in the model, and three
/// of those forms carry a Region: a Region's own name, an Availability Zone name
/// (the Region's name and the zone's letter) and an ARN, whose fourth segment is
/// the Region. A service name carries none, and neither does a bare resource id —
/// a caller naming a VPC by its id rather than by its ARN has said nothing about
/// where that VPC is, so nothing about it can be refused.
pub fn entry_region<T: MonitorResource>(entry: &T) -> Option<&str> {
    match entry.resource_type() {
        REGION_RESOURCE_TYPE => Some(entry.identifier()),
        SERVICE_RESOURCE_TYPE => None,
        AVAILABILITY_ZONE_RESOURCE_TYPE => zone_region(entry.identifier()),
        _ => arn_region(entry.identifier()),
    }
}

/// The Region an Availability Zone name belongs to: the name without the zone's
/// trailing letter, and without a zone group's own suffix when it carries one
/// (`us-west-2b` → `us-west-2`, `us-west-2-lax-1a` → `us-west-2`).
///
/// A zone named any other way — an opaque zone ID such as `use1-az1`, which ends
/// in a digit — states no Region this comparison can read, so it is left alone.
fn zone_region(identifier: &str) -> Option<&str> {
    let zone = identifier.strip_suffix(|character: char| character.is_ascii_alphabetic())?;
    let region = parent_region(zone);
    region
        .ends_with(|character: char| character.is_ascii_digit())
        .then_some(region)
}

/// `zone` without the `-<location>-<index>` suffix a zone group of a Region adds
/// to that Region's name, when it carries one — the Region such a zone belongs
/// to. A zone of the Region itself carries no such suffix and is answered whole.
fn parent_region(zone: &str) -> &str {
    let mut segments = zone.rsplitn(3, '-');
    match (segments.next(), segments.next(), segments.next()) {
        (Some(index), Some(location), Some(region))
            if !index.is_empty()
                && index.chars().all(|character| character.is_ascii_digit())
                && !location.is_empty()
                && location
                    .chars()
                    .all(|character| character.is_ascii_alphabetic())
                && region.ends_with(|character: char| character.is_ascii_digit()) =>
        {
            region
        }
        _ => zone,
    }
}

/// The Region segment of an ARN, when `identifier` is one: `None` for anything
/// that is not an ARN with every segment before its resource part, and for an ARN
/// whose Region segment is empty (the form a global resource is named by).
fn arn_region(identifier: &str) -> Option<&str> {
    let mut segments = identifier.split(':');
    if segments.next()? != ARN_PREFIX {
        return None;
    }
    let region = segments.nth(ARN_REGION_SEGMENT - 1)?;
    // The account and the resource part follow the Region in every ARN, so a
    // value that stops before them is not one.
    segments.next()?;
    segments.next()?;
    (!region.is_empty()).then_some(region)
}

/// Whether this entry states a Region OTHER than `region`.
fn is_elsewhere<T: MonitorResource>(entry: &T, region: &str) -> bool {
    entry_region(entry).is_some_and(|named| named != region)
}

/// The Region rule the lists a request would leave a monitor holding break, as
/// the modelled 400 such a request is refused with — or `None` when the pair is
/// one this service can measure flows for.
///
/// `region` is the Region of the monitor the lists belong to: the Region its
/// create was made in, whose segment its ARN carries, so one pair of lists is
/// admissible through the create and through every later update alike. The lists
/// are the ones the request would STORE, which is why an update whose additions
/// and removals cancel out is refused nothing.
///
/// The message states the rule that failed and echoes nothing of the request:
/// which entry of a list named another Region is the caller's own input and the
/// rule is the same for every one of them, so the position of the offending entry
/// does not change the wording — the way the scope's own Region refusal is worded
/// ([`cross_region_targets`]).
pub fn cross_region_resources(
    local: &[MonitorLocalResource],
    remote: &[MonitorRemoteResource],
    region: &str,
) -> Option<ValidationException> {
    if local.iter().any(|entry| is_elsewhere(entry, region)) {
        return Some(list_refusal(
            "localResources",
            LOCAL_RESOURCES_IN_CURRENT_REGION,
            "local",
        ));
    }

    let regions_named: BTreeSet<&str> = remote.iter().filter_map(entry_region).collect();
    if regions_named.len() > 1 {
        return Some(remote_refusal(REMOTE_RESOURCES_IN_ONE_REGION));
    }

    let names_a_service = remote
        .iter()
        .any(|entry| entry.resource_type() == SERVICE_RESOURCE_TYPE);
    if names_a_service && remote.iter().any(|entry| is_elsewhere(entry, region)) {
        return Some(remote_refusal(REMOTE_SERVICE_RESOURCES_IN_CURRENT_REGION));
    }

    if remote.iter().any(|entry| {
        is_elsewhere(entry, region) && entry.resource_type() != REGION_RESOURCE_TYPE
    }) {
        return Some(remote_refusal(REMOTE_OTHER_REGION_IS_REGION_TYPED));
    }

    None
}

/// One of the remote list's three rules, worded for the member that carries it.
fn remote_refusal(sentence: &str) -> ValidationException {
    list_refusal("remoteResources", sentence, "remote")
}

/// The modelled 400 for a resource list whose entries name the wrong places: the
/// member the monitor holds them under, the rule that failed, and the kind of
/// entry it failed for, in the one sentence this service words an unacceptable
/// entry list with ([`cross_region_targets`]).
fn list_refusal(member: &str, sentence: &str, entry_kind: &str) -> ValidationException {
    ValidationException {
        message: Some(refusal_message(format!(
            "invalid input -> (invalid {member} -> ({sentence} -> (for the specified \
             {entry_kind} resource)))"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A local entry of `resource_type` identified by `identifier`.
    fn local(resource_type: &str, identifier: &str) -> MonitorLocalResource {
        MonitorLocalResource {
            r#type: resource_type.to_string(),
            identifier: identifier.to_string(),
        }
    }

    /// The remote entry of the same pair.
    fn remote(resource_type: &str, identifier: &str) -> MonitorRemoteResource {
        MonitorRemoteResource {
            r#type: resource_type.to_string(),
            identifier: identifier.to_string(),
        }
    }

    /// Every `type` the model declares, each with an identifier of the form the
    /// model fixes for it, and the Region that form states
    /// (`smithy_query(query="shape",shape="MonitorLocalResourceType,MonitorRemoteResourceType")`).
    #[test]
    fn an_entry_belongs_to_the_region_its_own_identifier_states() {
        let rows: Vec<(&str, &str, &str, Option<&str>)> = vec![
            ("a Region names itself", "AWS::Region", "eu-west-1", Some("eu-west-1")),
            (
                "an Availability Zone name carries its Region",
                "AWS::AvailabilityZone",
                "us-west-2b",
                Some("us-west-2"),
            ),
            (
                "a zone ID states no Region",
                "AWS::AvailabilityZone",
                "use1-az1",
                None,
            ),
            (
                "a zone of a Region's own zone group belongs to that Region",
                "AWS::AvailabilityZone",
                "us-west-2-lax-1a",
                Some("us-west-2"),
            ),
            (
                "a VPC ARN carries its Region segment",
                "AWS::EC2::VPC",
                "arn:aws:ec2:ap-south-1:000000000000:vpc/vpc-1",
                Some("ap-south-1"),
            ),
            (
                "a subnet ARN likewise",
                "AWS::EC2::Subnet",
                "arn:aws:ec2:sa-east-1:000000000000:subnet/subnet-1",
                Some("sa-east-1"),
            ),
            (
                "a cluster ARN likewise",
                "AWS::EKS::Cluster",
                "arn:aws-us-gov:eks:us-gov-west-1:000000000000:cluster/prod",
                Some("us-gov-west-1"),
            ),
            (
                "a bare resource id states no Region",
                "AWS::EC2::VPC",
                "vpc-0a1b2c3d",
                None,
            ),
            (
                "an ARN stopping before its account is not one",
                "AWS::EC2::VPC",
                "arn:aws:ec2:eu-west-3",
                None,
            ),
            (
                "an ARN of a global resource names no Region",
                "AWS::EC2::VPC",
                "arn:aws:ec2::000000000000:vpc/vpc-1",
                None,
            ),
            ("a service states no Region", "AWS::AWSService", "S3", None),
        ];

        for (case, resource_type, identifier, expected) in rows {
            let entry = remote(resource_type, identifier);
            let answer = entry_region(&entry);
            assert_eq!(
                answer, expected,
                "case {case:?}: expected {expected:?}, got {answer:?}"
            );
        }
    }

    /// One row of the pair-of-lists table: the case, the two lists and the rule
    /// the pair breaks, if any.
    type ListsRow = (
        &'static str,
        Vec<MonitorLocalResource>,
        Vec<MonitorRemoteResource>,
        Option<&'static str>,
    );

    /// The pair of lists, over the Region constraints the model states for them.
    #[test]
    fn a_pair_of_lists_is_held_to_the_region_rules_the_model_states() {
        let region = "us-west-2";
        let rows: Vec<ListsRow> = vec![
            (
                "an in-Region local list and no remote list",
                vec![local("AWS::Region", region)],
                vec![],
                None,
            ),
            (
                "a local resource in another Region",
                vec![local("AWS::Region", "eu-west-1")],
                vec![],
                Some(LOCAL_RESOURCES_IN_CURRENT_REGION),
            ),
            (
                "a local subnet ARN of another Region",
                vec![local(
                    "AWS::EC2::Subnet",
                    "arn:aws:ec2:eu-west-1:000000000000:subnet/subnet-1",
                )],
                vec![],
                Some(LOCAL_RESOURCES_IN_CURRENT_REGION),
            ),
            (
                "two remote Regions",
                vec![local("AWS::EC2::VPC", "vpc-1")],
                vec![
                    remote("AWS::Region", "us-east-1"),
                    remote("AWS::Region", "eu-central-1"),
                ],
                Some(REMOTE_RESOURCES_IN_ONE_REGION),
            ),
            (
                "a service beside another Region",
                vec![local("AWS::EC2::VPC", "vpc-1")],
                vec![
                    remote("AWS::AWSService", "S3"),
                    remote("AWS::Region", "us-east-1"),
                ],
                Some(REMOTE_SERVICE_RESOURCES_IN_CURRENT_REGION),
            ),
            (
                "another Region named by a VPC rather than by the Region",
                vec![local("AWS::EC2::VPC", "vpc-1")],
                vec![remote(
                    "AWS::EC2::VPC",
                    "arn:aws:ec2:us-east-1:000000000000:vpc/vpc-2",
                )],
                Some(REMOTE_OTHER_REGION_IS_REGION_TYPED),
            ),
            (
                "one other Region, named by the Region type alone",
                vec![local("AWS::EC2::VPC", "vpc-1")],
                vec![remote("AWS::Region", "us-east-1")],
                None,
            ),
            (
                "a service beside an in-Region zone",
                vec![local("AWS::AvailabilityZone", "us-west-2b")],
                vec![
                    remote("AWS::AWSService", "DynamoDB"),
                    remote("AWS::AvailabilityZone", "us-west-2a"),
                ],
                None,
            ),
        ];

        for (case, local_list, remote_list, expected) in rows {
            let answer = cross_region_resources(&local_list, &remote_list, region);
            let sentence = answer.as_ref().and_then(|refusal| refusal.message.clone());
            match expected {
                None => assert!(
                    answer.is_none(),
                    "case {case:?}: expected no refusal, got {sentence:?}"
                ),
                Some(rule) => {
                    let message = sentence.unwrap_or_default();
                    assert!(
                        message.contains(rule),
                        "case {case:?}: expected a refusal stating {rule:?}, got {message:?}"
                    );
                }
            }
        }
    }
}
