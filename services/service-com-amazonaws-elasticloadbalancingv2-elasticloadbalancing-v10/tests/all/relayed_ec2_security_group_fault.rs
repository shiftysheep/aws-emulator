// SPDX-License-Identifier: CC0-1.0

//! The WHOLE fault a security-group read ran into, as this API relays it, driven end to end
//! over the wire with Amazon EC2 — which owns the groups — mounted beside this service.
//!
//! RULE: a load balancer's security groups are EC2's resources, so this service resolves what a
//! request names against EC2 before it places anything. When EC2 REFUSES that read because a
//! named value is not a security group id at all, the fault it answered is what reaches the
//! caller: the modelled `InvalidSecurityGroup` (HTTP 400) stating EC2's own sentence — which
//! names the value at fault — under the clause an SDK renders around a failed call, naming the
//! service that answered, its status, its error code and the id of that call. Neither half
//! alone is the message: the sentence without the clause is EC2's refusal passed off as this
//! service's own, and the clause without the sentence names nothing the caller sent.
//!
//! EC2's half of that rule is read here too, because the relayed sentence is only as good as
//! what EC2 answers, and EC2 answers one of two faults: a `GroupIds` value it cannot READ as an
//! id of that kind — outside its id ALPHABET, the prefix followed by lowercase hexadecimal
//! digits — names no group of ANY account, so `DescribeSecurityGroups` refuses it as malformed
//! (`InvalidGroupId.Malformed`) before the account's groups are read; a value inside that
//! alphabet is LOOKED UP whatever its width, so one the account holds no group under is
//! reported absent (`InvalidGroup.NotFound`). Either way the fault EC2 answered is the one the
//! caller is told, and this API's own class is the same for both, because it judges the FORM of
//! the id the request carried itself.
//!
//! The rows span both halves — no prefix, no suffix, a non-hexadecimal suffix and upper-case
//! digits on the unreadable side, and the alphabet at a width EC2 never prints (shorter than,
//! between and longer than the two it mints) on the looked-up one — and each is driven through
//! both operations that judge a load balancer's groups (`CreateLoadBalancer` and
//! `SetSecurityGroups`). The control keeps the other class apart: an id EC2 ISSUED and then
//! released is a group this load balancer cannot be GIVEN rather than a value that is no id, so
//! it stays this API's own `InvalidConfigurationRequest`.
//!
//! WHICH class each input earns, and the words of the configuration class, are
//! `all/create_load_balancer_security_group_refusals.rs` and
//! `all/security_group_refusal_wording.rs`; this suite is about the relayed clause those two
//! read past. The wire harness (`action`, `call`, `members`, `p`) comes from
//! `provisioning_loop`, the EC2 front door (`emulator_with_ec2`, `ec2`, `ec2_ok`, `reported`)
//! from `target_security_group_health_check`, and the seeded network from the refusal-class
//! suite, so none of them is restated here.

use smithy_server_runtime::MultiServiceRouter;

use crate::create_load_balancer_security_group_refusals::{seed_network, Network};
use crate::provisioning_loop::{action, call, first_text, members, p, Reply};
use crate::target_security_group_health_check::{ec2, ec2_ok, emulator_with_ec2, reported};
use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::INVALID_SECURITY_GROUPS;

/// The awsQuery codes of `InvalidSecurityGroupException` and
/// `InvalidConfigurationRequestException`, the two classes a named group falls in.
const INVALID_SECURITY_GROUP: &str = "InvalidSecurityGroup";
const INVALID_CONFIGURATION: &str = "InvalidConfigurationRequest";

/// The EC2 error code for a value that is not a security group id at all, and the one for an id
/// EC2 reads and looks up under which the account holds no group (EC2 API error codes).
const GROUP_ID_MALFORMED: &str = "InvalidGroupId.Malformed";
const GROUP_NOT_FOUND: &str = "InvalidGroup.NotFound";

/// How Amazon EC2 names itself in the fault clause an SDK renders around a call made to it.
const EC2_SERVICE_NAME: &str = "AmazonEC2";

/// The tail of that clause: there is no proxy in front of the call this emulator made.
const CLAUSE_TAIL: &str = "; Proxy: null)";

/// The values a row names a security group by that EC2 cannot READ as one of its ids. The rows
/// differ in HOW each value falls outside EC2's id alphabet.
const UNREADABLE_VALUES: &[(&str, &str)] = &[
    ("a value with no group prefix at all", "bogus"),
    ("a prefix with a non-hexadecimal suffix", "sg-bogus"),
    ("a prefix with no suffix", "sg-"),
    (
        "upper-case digits, which EC2's own ids never carry",
        "sg-0A1B2C3",
    ),
    ("a group NAME where an id belongs", "default"),
];

/// The values a row names a security group by that EC2 READS, and therefore LOOKS UP: its id
/// alphabet at a width EC2 never prints ids at, which carries no identifier to decode. The rows
/// differ in that width — shorter than, between and longer than the two widths EC2 mints.
const LOOKED_UP_VALUES: &[(&str, &str)] = &[
    ("a suffix one digit short of the short form", "sg-1234567"),
    ("a suffix between the two forms", "sg-0123456789abcdef"),
    ("a suffix one digit past the long form", "sg-0123456789abcdef01"),
];

/// The sentence EC2 words for a value that is not a security group id at all: the fixed
/// `Invalid id: ` and the value the request sent, quoted.
fn ec2_sentence(value: &str) -> String {
    format!("Invalid id: \"{value}\"")
}

/// The sentence EC2 words for an id it looked up and holds no group under.
fn ec2_absent_sentence(value: &str) -> String {
    format!("The security group '{value}' does not exist")
}

/// XML text as the serializer wrote it, with the five entities resolved: EC2's unreadable-id
/// sentence quotes the value, and a quote reaches the wire escaped.
///
/// `pub(crate)` because the sibling suites that read a refusal quoting a resource of the account
/// (`all/subnet_vpc_membership_over_ec2.rs`) read it the same way: one reader for the crate, so
/// no suite can drift on how the serializer's escaping is undone.
pub(crate) fn unescaped(xml_text: &str) -> String {
    xml_text
        .replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// The message of a refusal, with that escaping undone.
pub(crate) fn message(reply: &Reply) -> String {
    unescaped(&reply.text("Message").unwrap_or_default())
}

/// What the relayed fault reads BEFORE the id of the call that answered it, for the EC2 fault
/// `code` and `sentence` the read ran into.
fn relayed_opening(code: &str, sentence: &str) -> String {
    format!(
        "{sentence} (Service: {EC2_SERVICE_NAME}; Status Code: 400; Error Code: {code}; \
         Request ID: "
    )
}

/// The id of the relayed call named inside `text`, asserted to be a non-empty value the clause
/// carries exactly one of.
fn relayed_request_id(case: &str, code: &str, sentence: &str, text: &str) -> String {
    let opening = relayed_opening(code, sentence);
    assert!(
        text.starts_with(&opening) && text.ends_with(CLAUSE_TAIL),
        "case {case:?}: expected a message opening {opening:?} and ending {CLAUSE_TAIL:?}, \
         got {text:?}"
    );
    let request_id = text[opening.len()..text.len() - CLAUSE_TAIL.len()].to_string();
    assert!(
        !request_id.is_empty() && !request_id.contains(char::is_whitespace),
        "case {case:?}: expected the clause to name the id of the relayed call, got \
         {request_id:?}"
    );
    request_id
}

/// Ask for an internal Application Load Balancer across the seeded subnets, carrying `groups`.
async fn create(
    router: &MultiServiceRouter,
    name: &str,
    network: &Network,
    groups: &[String],
) -> Reply {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", name));
    form.push(p("Type", "application"));
    form.push(p("Scheme", "internal"));
    for (index, subnet) in network.subnets.iter().enumerate() {
        form.push(p(&format!("Subnets.member.{}", index + 1), subnet));
    }
    for (index, group) in groups.iter().enumerate() {
        form.push(p(&format!("SecurityGroups.member.{}", index + 1), group));
    }
    call(router, &form).await
}

/// Replace the groups of the load balancer `arn` names with `groups`.
async fn set_groups(router: &MultiServiceRouter, arn: &str, groups: &[String]) -> Reply {
    let mut form = action("SetSecurityGroups");
    form.push(p("LoadBalancerArn", arn));
    for (index, group) in groups.iter().enumerate() {
        form.push(p(&format!("SecurityGroups.member.{}", index + 1), group));
    }
    call(router, &form).await
}

/// One group of the seeded VPC that EC2 minted and then released, so its id is one of this
/// account's own naming no group now — the class the relayed fault does not swallow.
///
/// The VPC is read off the group the network was seeded with, through EC2's own report of it,
/// so the released group governs traffic in the very VPC the load balancer is placed in.
async fn released_group(router: &MultiServiceRouter, network: &Network) -> String {
    let described = ec2_ok(
        router,
        "setup",
        "DescribeSecurityGroups",
        &[p("GroupId.1", &network.own_group)],
    )
    .await;
    let vpc = reported("setup", &described, "vpcId");
    let created = ec2_ok(
        router,
        "setup",
        "CreateSecurityGroup",
        &[
            p("VpcId", &vpc),
            p("GroupName", "relayed-fault-released"),
            p("GroupDescription", "released before the control runs"),
        ],
    )
    .await;
    let group = reported("setup", &created, "groupId");
    ec2_ok(
        router,
        "setup",
        "DeleteSecurityGroup",
        &[p("GroupId", &group)],
    )
    .await;
    group
}

#[tokio::test]
async fn a_value_that_is_no_security_group_id_relays_the_fault_ec2_answered() {
    let router = emulator_with_ec2();
    let network = seed_network(&router).await;

    // The load balancer the `SetSecurityGroups` half of every row runs against, created with
    // the group of its own VPC.
    let held = create(
        &router,
        "relay-set-groups",
        &network,
        std::slice::from_ref(&network.own_group),
    )
    .await;
    assert_eq!(
        held.status, 200,
        "setup: the load balancer whose groups the rows replace must be created, got {} with {}",
        held.status, held.body
    );
    let arn = held
        .text("LoadBalancerArn")
        .expect("the created load balancer reports its ARN");

    // Every row, with the EC2 fault the read of its value runs into: unreadable values earn the
    // malformed refusal, and the ones EC2 reads earn the absent-group one. This API's own class
    // is the same for both, because it judges the id's FORM itself before stating what EC2
    // answered.
    let mut rows: Vec<(&str, &str, &str, String)> = Vec::new();
    for (case, value) in UNREADABLE_VALUES {
        rows.push((case, value, GROUP_ID_MALFORMED, ec2_sentence(value)));
    }
    for (case, value) in LOOKED_UP_VALUES {
        rows.push((case, value, GROUP_NOT_FOUND, ec2_absent_sentence(value)));
    }

    let mut request_ids: Vec<String> = Vec::new();
    for (case, value, ec2_code, ec2_message) in &rows {
        let (case, value) = (*case, *value);

        // EC2's own answer about the value: the fault its reading of the id earns, naming the
        // value, which is what the relayed clause below has to carry.
        let (status, body) = ec2(&router, "DescribeSecurityGroups", &[p("GroupId.1", value)]).await;
        assert_eq!(
            (
                status,
                unescaped(&first_text(&body, "Code").unwrap_or_default()),
                unescaped(&first_text(&body, "Message").unwrap_or_default()),
            ),
            (400, (*ec2_code).to_string(), ec2_message.clone()),
            "case {case:?}: expected EC2 to refuse the read 400 {ec2_code} {ec2_message:?}, \
             got {status} with {body}"
        );

        // The create: the modelled `InvalidSecurityGroup`, stating that fault whole.
        let name = format!("relay-create-{}", request_ids.len());
        let created = create(&router, &name, &network, &[value.to_string()]).await;
        assert_eq!(
            (created.status, created.error_code().as_str()),
            (400, INVALID_SECURITY_GROUP),
            "case {case:?}: expected 400 {INVALID_SECURITY_GROUP}, got {} with {}",
            created.status,
            created.body
        );
        request_ids.push(relayed_request_id(
            case,
            ec2_code,
            ec2_message,
            &message(&created),
        ));

        // A refused create places no load balancer.
        let mut read = action("DescribeLoadBalancers");
        read.push(p("Names.member.1", &name));
        let described = call(&router, &read).await;
        assert_eq!(
            (described.status, described.error_code().as_str()),
            (400, "LoadBalancerNotFound"),
            "case {case:?}: a refused create must store no load balancer, got {}",
            described.body
        );

        // And the replacement, which judges the groups by the same rule: one good id beside the
        // value is refused for the value, so a row also covers a request whose other group is
        // usable.
        let replaced = set_groups(
            &router,
            &arn,
            &[network.own_group.clone(), value.to_string()],
        )
        .await;
        assert_eq!(
            (replaced.status, replaced.error_code().as_str()),
            (400, INVALID_SECURITY_GROUP),
            "case {case:?}: expected the replacement refused 400 {INVALID_SECURITY_GROUP}, \
             got {} with {}",
            replaced.status,
            replaced.body
        );
        request_ids.push(relayed_request_id(
            case,
            ec2_code,
            ec2_message,
            &message(&replaced),
        ));

        // A refused replacement replaces nothing.
        let mut read = action("DescribeLoadBalancers");
        read.push(p("LoadBalancerArns.member.1", &arn));
        let described = call(&router, &read).await;
        assert_eq!(
            (described.status, members(&described.body, "SecurityGroups")),
            (200, vec![network.own_group.clone()]),
            "case {case:?}: expected the stored group to be untouched, got {}",
            described.body
        );
    }

    // Every relayed clause names the id of ITS OWN call: the request id is minted per call,
    // never a stored or derived value, so no two of the refusals above share one.
    let mut unique = request_ids.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(
        unique.len(),
        request_ids.len(),
        "expected each relayed fault to name the id of its own call, got {request_ids:?}"
    );

    // The control: an id EC2 ISSUED and then released is a group this load balancer cannot be
    // GIVEN rather than a value that is no group id, so it stays this API's own class and states
    // this API's own sentence — none of the relayed clause.
    let released = released_group(&router, &network).await;
    let answer = create(
        &router,
        "relay-control-released",
        &network,
        std::slice::from_ref(&released),
    )
    .await;
    assert_eq!(
        (
            answer.status,
            answer.error_code(),
            message(&answer)
        ),
        (
            400,
            INVALID_CONFIGURATION.to_string(),
            INVALID_SECURITY_GROUPS.to_string()
        ),
        "case \"an id EC2 issued and then released\": expected 400 {INVALID_CONFIGURATION} \
         {INVALID_SECURITY_GROUPS:?}, got {}",
        answer.body
    );

    // And the group of the load balancer's own VPC is served, so the rule above refuses values
    // rather than security groups.
    let served = set_groups(&router, &arn, std::slice::from_ref(&network.own_group)).await;
    assert_eq!(
        served.status, 200,
        "case \"replacing with the group of the load balancer's own VPC\": expected 200, got {}",
        served.body
    );
}
