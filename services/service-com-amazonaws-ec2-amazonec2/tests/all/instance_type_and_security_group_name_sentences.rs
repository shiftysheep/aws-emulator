// SPDX-License-Identifier: CC0-1.0

//! The SENTENCES EC2 refuses three families of parameter with, driven over the wire the
//! service actually speaks — `ec2Query`, through the crate's shared [`super::ec2_query`]
//! harness.
//!
//! The rule under test: an error's status, code and MESSAGE are part of the contract, so a
//! refusal states the rule it enforces in the words EC2 states it in — the fixed text exactly,
//! with only the parts EC2 interpolates taken from the request, and nothing else (no member
//! path the class does not name, no entry number of the emulator's own, no value EC2 does not
//! quote).
//!
//! The three families, each asserted over a table whose rows differ along what the family
//! generalises over:
//!
//! 1. An INSTANCE TYPE NAME in an AMI's instance type specification that is not a name: EC2
//!    answers `InvalidParameter` and one sentence per rule the name broke — the character set in
//!    one, two wildcards in a row in another — with no part of the request in either, while a
//!    name inside the form is served. The rules about the LIST rather than about one name (its
//!    published entry count and the uniqueness clause) carry the same code and their own
//!    sentences. The rows span both lists, every published character class, several characters
//!    outside the set, the positions two wildcards can meet in, the published count either side
//!    of its bound, and a name repeated within one list and across the two.
//! 2. A SECURITY GROUP RULE that states no protocol: EC2 classes that as the protocol's VALUE
//!    being wrong rather than as a parameter the request left out, quoting the protocol the
//!    request stated — the word for an absent member where it stated none. The rows span the
//!    operations that read a rule's protocol, both spellings of a rule on the authorize, the
//!    entry position inside the list, and an absent member against an empty one.
//! 3. A SECURITY GROUP NAME carrying a character outside the set its member publishes: EC2
//!    answers one sentence stating the whole valid-name rule, echoing no part of the value. The
//!    rows span the characters outside the set, where in the name they sit, and a name using
//!    every class the set publishes, which is served.
//!
//! Every sentence is spelled out here as a literal rather than read from `ec2::state`: a suite
//! that imported the service's own constant would pass by agreeing with itself.

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for. Nothing in these refusals is Region-scoped; the
/// Region only selects the ec2Query envelope.
const REGION: &str = "us-east-1";

/// EC2's code for a request member whose value the operation cannot take.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// EC2's code for the parameter refusals it words over the rule rather than over the value.
const INVALID_PARAMETER: &str = "InvalidParameter";

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// Assert that `action` refused `params` with HTTP 400, `code` and exactly `message`.
async fn assert_refusal(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[Param],
    code: &str,
    message: &str,
) {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from {action}, got {status} with body {body}"
    );
    let answered_code = error_code(&body);
    assert_eq!(
        answered_code, code,
        "case {case:?}: expected the code {code:?} from {action}, got {answered_code:?} in {body}"
    );
    let answered = error_message(&body);
    assert_eq!(
        answered, message,
        "case {case:?}: expected the message {message:?} from {action}, got {answered:?}"
    );
}

// ---------------------------------------------------------------------------
// Family 1: an instance type name that is not a name
// ---------------------------------------------------------------------------

/// EC2's sentence for an instance type name carrying a character outside the set its member
/// publishes. Entirely fixed text: it states the set and names neither the value nor the member.
const INSTANCE_TYPE_CHARACTERS: &str = "The instance type name isn't valid. Names can contain \
                                        only alphanumeric characters ( A-Za-z0-9 ), underscores \
                                        ( _ ), periods ( . ), asterisks ( * ), and hyphens \
                                        ( - ).";

/// EC2's sentence for an instance type name carrying two wildcards in a row — fixed text as
/// well: "consecutive wildcard characters (`**`) are not allowed"
/// (`InstanceTypeSpecificationRequest$SupportedInstanceTypes`).
const INSTANCE_TYPE_WILDCARDS: &str =
    "The instance type name isn't valid. Consecutive wildcards ( * ) are not allowed.";

/// EC2's sentence for a specification LIST given more entries than the member admits: "maximum
/// 100 entries" (`InstanceTypeSpecificationRequest$SupportedInstanceTypes`).
const INSTANCE_TYPE_LIST_LIMIT: &str = "The number of instance types exceeds the maximum limit. \
                                        You can specify up to 100 instance types in a single \
                                        request.";

/// EC2's sentence for a name the request already sent, which the member's uniqueness clause
/// forbids: "entries must be unique within each list and across both lists".
const DUPLICATE_INSTANCE_TYPE: &str =
    "The instance type name isn't valid. Duplicate instance type names are not allowed.";

/// Which list of a specification an entry is sent in, by the wire name the list carries.
const INSTANCE_TYPE_LISTS: [&str; 2] = ["SupportedInstanceType", "UnsupportedInstanceType"];

/// The request parameters one specification is sent as: the specification's member, the list's
/// wire name and the entry's position counting from 1.
fn one_entry(list: &str, entry: &str) -> Vec<Param> {
    vec![param(
        &format!("InstanceTypeSpecification.{list}.1"),
        entry,
    )]
}

/// The same, for a whole list of entries numbered from 1.
fn entries(list: &str, entries: &[String]) -> Vec<Param> {
    entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            param(
                &format!("InstanceTypeSpecification.{list}.{}", index + 1),
                entry,
            )
        })
        .collect()
}

/// An AMI of the calling account this store holds, by the id it minted for it — the image the
/// served rows write their specification onto, so a served entry is read back rather than
/// stopped at a missing image.
fn seed_image(engine: &engine::InMemoryEngine, name: &str) -> String {
    engine.state::<Ec2State>().lock().insert_image(ImageSpec {
        name: name.to_string(),
        description: "An image of the calling account".to_string(),
        ..ImageSpec::default()
    })
}

/// FAMILY 1: every way an instance type specification entry is not an instance type NAME is
/// EC2's own `InvalidParameter` over the sentence that states the rule the entry broke, in both
/// lists — and a name inside the form is served.
///
/// The refused rows span the two rules a name's FORM carries: characters outside the published
/// set (a space, each of several punctuation marks the set leaves out, and a letter beyond
/// ASCII) and two wildcards meeting at the start, in the middle, at the end and three in a row.
/// The served rows span every class the set publishes — letters, digits, the underscore, the
/// period, the hyphen and the wildcard — including a bare wildcard and an upper-cased name.
#[tokio::test]
async fn an_instance_type_name_outside_its_form_states_the_rule_it_broke() {
    let (router, engine) = super::ec2_query::emulator();

    // (the entry, the sentence EC2 answers — `None` where the entry is a name)
    let rows: [(&str, Option<&str>); 17] = [
        ("t3 nano", Some(INSTANCE_TYPE_CHARACTERS)),
        ("t3/micro", Some(INSTANCE_TYPE_CHARACTERS)),
        ("t3+micro", Some(INSTANCE_TYPE_CHARACTERS)),
        ("t3,micro", Some(INSTANCE_TYPE_CHARACTERS)),
        ("t3.?icro", Some(INSTANCE_TYPE_CHARACTERS)),
        ("t3:micro", Some(INSTANCE_TYPE_CHARACTERS)),
        ("große", Some(INSTANCE_TYPE_CHARACTERS)),
        ("**", Some(INSTANCE_TYPE_WILDCARDS)),
        ("t3.**", Some(INSTANCE_TYPE_WILDCARDS)),
        ("**t3", Some(INSTANCE_TYPE_WILDCARDS)),
        ("t3**nano", Some(INSTANCE_TYPE_WILDCARDS)),
        ("***", Some(INSTANCE_TYPE_WILDCARDS)),
        ("t3.nano", None),
        ("t3.*", None),
        ("*", None),
        ("M5_LARGE-2.x", None),
        ("c5*.metal", None),
    ];

    for (index, (entry, refusal)) in rows.iter().enumerate() {
        for list in INSTANCE_TYPE_LISTS {
            let case = format!("the entry {entry:?} in {list}");
            let image_id = seed_image(&engine, &format!("name-form-{index}-{list}"));
            let mut params = vec![param("ImageId", &image_id)];
            params.extend(one_entry(list, entry));
            match refusal {
                Some(message) => {
                    assert_refusal(
                        &case,
                        &router,
                        "ReplaceImageInstanceTypeSpecification",
                        &params,
                        INVALID_PARAMETER,
                        message,
                    )
                    .await;
                }
                None => {
                    let body = ok(
                        &case,
                        &router,
                        "ReplaceImageInstanceTypeSpecification",
                        &params,
                    )
                    .await;
                    assert_eq!(
                        element(&body, "returnValue").as_deref(),
                        Some("true"),
                        "case {case:?}: expected the name to be set, got {body}"
                    );
                }
            }
        }
    }
}

/// FAMILY 1, the rules about the LIST rather than about one name: a list given more entries
/// than the member admits, and a name the request already sent, are refused under the same
/// `InvalidParameter` with the sentence EC2 states each rule in — and the published count is
/// served.
///
/// The rows span the published bound (the limit itself served, one past it refused), both
/// lists, and the two ways a name repeats: twice within one list and once in each of the two,
/// which the member forbids alike ("entries must be unique within each list and across both
/// lists").
#[tokio::test]
async fn the_list_rules_of_a_specification_state_the_rule_they_broke() {
    let (router, engine) = super::ec2_query::emulator();

    // The published maximum, read from the member's documented limit ("maximum 100 entries").
    const LIMIT: usize = 100;
    // Distinct, well-formed names, so nothing but the COUNT is at fault.
    let names: Vec<String> = (0..=LIMIT).map(|index| format!("t3.n{index}")).collect();

    for list in INSTANCE_TYPE_LISTS {
        // Exactly the limit is served.
        let case = format!("{LIMIT} entries in {list}");
        let image_id = seed_image(&engine, &format!("list-limit-{list}"));
        let mut params = vec![param("ImageId", &image_id)];
        params.extend(entries(list, &names[..LIMIT]));
        ok(&case, &router, "ReplaceImageInstanceTypeSpecification", &params).await;

        // One past it is refused.
        let case = format!("{} entries in {list}", LIMIT + 1);
        let image_id = seed_image(&engine, &format!("list-past-limit-{list}"));
        let mut params = vec![param("ImageId", &image_id)];
        params.extend(entries(list, &names));
        assert_refusal(
            &case,
            &router,
            "ReplaceImageInstanceTypeSpecification",
            &params,
            INVALID_PARAMETER,
            INSTANCE_TYPE_LIST_LIMIT,
        )
        .await;

        // The same name twice in this one list.
        let case = format!("one name twice in {list}");
        let image_id = seed_image(&engine, &format!("list-repeat-{list}"));
        let mut params = vec![param("ImageId", &image_id)];
        params.extend(entries(
            list,
            &["t3.micro".to_string(), "t3.micro".to_string()],
        ));
        assert_refusal(
            &case,
            &router,
            "ReplaceImageInstanceTypeSpecification",
            &params,
            INVALID_PARAMETER,
            DUPLICATE_INSTANCE_TYPE,
        )
        .await;
    }

    // The same name once in each list, which the member forbids as well.
    let image_id = seed_image(&engine, "list-repeat-across");
    let mut params = vec![param("ImageId", &image_id)];
    params.extend(entries(INSTANCE_TYPE_LISTS[0], &["t3.*".to_string()]));
    params.extend(entries(INSTANCE_TYPE_LISTS[1], &["t3.*".to_string()]));
    assert_refusal(
        "one name in each of the two lists",
        &router,
        "ReplaceImageInstanceTypeSpecification",
        &params,
        INVALID_PARAMETER,
        DUPLICATE_INSTANCE_TYPE,
    )
    .await;
}

// ---------------------------------------------------------------------------
// Family 2: a security group rule that states no protocol
// ---------------------------------------------------------------------------
/// EC2's sentence for a security group rule with no protocol, around the protocol the request
/// stated: fixed text with one variable part, and no member path or entry number in it.
fn unspecified_protocol(stated: &str) -> String {
    format!(
        "Invalid value '{stated}' for protocol. VPC security group rules must specify protocols \
         explicitly."
    )
}

/// How a refusal quotes a protocol the request stated nothing for — a member it left out and one
/// it sent empty alike.
const ABSENT: &str = "null";

/// A security group of the account's default VPC, by its minted id.
async fn create_group(case: &str, router: &MultiServiceRouter, group_name: &str) -> String {
    let body = ok(
        case,
        router,
        "CreateSecurityGroup",
        &[
            param("GroupName", group_name),
            param("GroupDescription", "a group whose rules are authorized"),
        ],
    )
    .await;
    element(&body, "groupId").unwrap_or_else(|| panic!("case {case:?}: no <groupId> in {body}"))
}

/// FAMILY 2: a rule that states no protocol is refused for the protocol's VALUE, quoting what
/// the request stated — and a rule that states one is served.
///
/// The rows span the two authorizing operations, the two spellings a rule arrives in (the
/// `IpPermissions` list and the flat members that describe one rule), the entry POSITION inside
/// the list — a second entry earns the same sentence, so no entry number of ours appears in it
/// — and the two ways a protocol can be unstated: a member the request left out and one it sent
/// empty, both quoted as the word for a member that states nothing. A token that does carry
/// characters is a protocol the request stated, so one naming no protocol is the
/// unknown-protocol refusal instead.
#[tokio::test]
async fn a_security_group_rule_with_no_protocol_is_refused_for_the_protocol() {
    let (router, _engine) = super::ec2_query::emulator();

    for action in [
        "AuthorizeSecurityGroupIngress",
        "AuthorizeSecurityGroupEgress",
    ] {
        // An address range is the source of an inbound rule and the destination of an outbound
        // one, carried in the same member of the same permission either way.
        let peer = "IpPermissions.1.IpRanges.1.CidrIp";
        let group_id = create_group(action, &router, &format!("no-protocol-{action}")).await;

        // The member left out of the only entry the request carries.
        assert_refusal(
            &format!("{action} with no ipProtocol at all"),
            &router,
            action,
            &[
                param("GroupId", &group_id),
                param(peer, "10.0.0.0/8"),
            ],
            INVALID_PARAMETER_VALUE,
            &unspecified_protocol(ABSENT),
        )
        .await;

        // The member sent EMPTY, which states no protocol either and is quoted the same way.
        assert_refusal(
            &format!("{action} with an empty ipProtocol"),
            &router,
            action,
            &[
                param("GroupId", &group_id),
                param("IpPermissions.1.IpProtocol", ""),
                param(peer, "10.0.0.0/8"),
            ],
            INVALID_PARAMETER_VALUE,
            &unspecified_protocol(ABSENT),
        )
        .await;

        // A token carrying CHARACTERS states a protocol, so one that names none — surrounding
        // whitespace included — is the unknown-protocol refusal rather than this one.
        for token in [" tcp", "  "] {
            assert_refusal(
                &format!("{action} with the protocol token {token:?}"),
                &router,
                action,
                &[
                    param("GroupId", &group_id),
                    param("IpPermissions.1.IpProtocol", token),
                    param(peer, "10.0.0.0/8"),
                ],
                INVALID_PARAMETER_VALUE,
                &format!("Invalid value '{token}' for IP protocol. Unknown protocol."),
            )
            .await;
        }

        // A SECOND entry with no protocol, behind one that is sound: the same sentence, with no
        // entry number of ours in it.
        assert_refusal(
            &format!("{action} whose second permission states no protocol"),
            &router,
            action,
            &[
                param("GroupId", &group_id),
                param("IpPermissions.1.IpProtocol", "tcp"),
                param("IpPermissions.1.FromPort", "443"),
                param("IpPermissions.1.ToPort", "443"),
                param("IpPermissions.1.IpRanges.1.CidrIp", "10.0.0.0/8"),
                param("IpPermissions.2.IpRanges.1.CidrIp", "10.1.0.0/16"),
            ],
            INVALID_PARAMETER_VALUE,
            &unspecified_protocol(ABSENT),
        )
        .await;

        // The FLAT spelling of one rule, which describes the same rule and earns the same
        // sentence. Only the inbound operation takes it: "an outbound rule is described by
        // `IpPermissions` only" (`AuthorizeSecurityGroupEgress`), which refuses those members
        // for being that operation's rather than for the protocol.
        if action.ends_with("Ingress") {
            assert_refusal(
                &format!("{action} describing one rule in the flat members"),
                &router,
                action,
                &[param("GroupId", &group_id), param("CidrIp", "10.2.0.0/16")],
                INVALID_PARAMETER_VALUE,
                &unspecified_protocol(ABSENT),
            )
            .await;
        }

        // A rule that DOES state its protocol is served, so the refusals above are about the
        // protocol rather than about the rest of the request.
        ok(
            &format!("{action} with a protocol"),
            &router,
            action,
            &[
                param("GroupId", &group_id),
                param("IpPermissions.1.IpProtocol", "udp"),
                param("IpPermissions.1.FromPort", "53"),
                param("IpPermissions.1.ToPort", "53"),
                param("IpPermissions.1.IpRanges.1.CidrIp", "10.3.0.0/16"),
            ],
        )
        .await;
    }
}

/// FAMILY 2, the modifying surface: `ModifySecurityGroupRules` reads a rule's protocol through
/// the same screen, so an update that states none earns the same sentence — the member path the
/// update arrived under (`securityGroupRules.<n>.securityGroupRule`) appearing in it nowhere.
#[tokio::test]
async fn a_modification_that_states_no_protocol_is_refused_for_the_protocol() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "a modification stating no protocol";
    let group_id = create_group(case, &router, "modified-without-a-protocol").await;

    let authorized = ok(
        case,
        &router,
        "AuthorizeSecurityGroupIngress",
        &[
            param("GroupId", &group_id),
            param("IpPermissions.1.IpProtocol", "tcp"),
            param("IpPermissions.1.FromPort", "80"),
            param("IpPermissions.1.ToPort", "80"),
            param("IpPermissions.1.IpRanges.1.CidrIp", "10.0.0.0/8"),
        ],
    )
    .await;
    let rule_id = element(&authorized, "securityGroupRuleId")
        .unwrap_or_else(|| panic!("case {case:?}: no <securityGroupRuleId> in {authorized}"));

    for (label, stated) in [("no ipProtocol at all", None), ("an empty ipProtocol", Some(""))] {
        let mut params = vec![
            param("GroupId", &group_id),
            param("SecurityGroupRule.1.SecurityGroupRuleId", &rule_id),
            param(
                "SecurityGroupRule.1.SecurityGroupRule.CidrIpv4",
                "10.0.0.0/8",
            ),
        ];
        if let Some(stated) = stated {
            params.push(param(
                "SecurityGroupRule.1.SecurityGroupRule.IpProtocol",
                stated,
            ));
        }
        assert_refusal(
            &format!("a modification with {label}"),
            &router,
            "ModifySecurityGroupRules",
            &params,
            INVALID_PARAMETER_VALUE,
            &unspecified_protocol(ABSENT),
        )
        .await;
    }
}

// ---------------------------------------------------------------------------
// Family 3: a security group NAME outside the set its member publishes
// ---------------------------------------------------------------------------

/// EC2's sentence for a security group NAME outside the set its member publishes: fixed text
/// stating the whole rule, with no part of the value in it.
const INVALID_GROUP_NAME: &str = "Invalid security group name. Valid names are non-empty \
                                  strings less than 256 characters from the following set:  \
                                  a-zA-Z0-9. _-:/()#,@[]+=&;{}!$*";

/// A value using every class the published set names: letters, digits, the space and each
/// punctuation mark the member documents ("Valid characters: a-z, A-Z, 0-9, spaces, and
/// ._-:/()#,@[]+=&;{}!$*" — `CreateSecurityGroupRequest$GroupName`).
const WHOLE_SET: &str = "aZ09 the set._-:/()#,@[]+=&;{}!$*";

/// FAMILY 3: a security group NAME carrying a character the set its member publishes does not
/// name is refused with the one sentence that states the whole valid-name rule — and a name
/// drawn from every class of that set is served.
///
/// The rows span the characters outside the set (a relational sign of either direction, a quote
/// of either kind, a percent sign, a pipe, a caret and a tilde) and the POSITION the character
/// sits in. A character beyond ASCII is refused by the screen this API holds every parameter's
/// text to, ahead of this rule, and the DESCRIPTION is refused by that screen's wording as well
/// — both of which [`super::create_security_group_bounded_names`] drives.
#[tokio::test]
async fn a_security_group_name_outside_the_published_set_states_the_rule() {
    let (router, _engine) = super::ec2_query::emulator();

    // Characters the published set leaves out, each sent inside an otherwise sound name.
    let outside: [&str; 8] = ["<", ">", "\"", "'", "%", "|", "^", "~"];

    for mark in outside {
        // The same character at the front, in the middle and at the end: the sentence states the
        // rule, so it does not depend on where the name broke it.
        for value in [format!("a{mark}b"), format!("{mark}ab"), format!("ab{mark}")] {
            assert_refusal(
                &format!("the name {value:?}"),
                &router,
                "CreateSecurityGroup",
                &[
                    param("GroupName", &value),
                    param("GroupDescription", "a group of this name"),
                ],
                INVALID_PARAMETER_VALUE,
                INVALID_GROUP_NAME,
            )
            .await;
        }
    }

    // A name drawn from the whole published set is served.
    let body = ok(
        "a name using the whole published set",
        &router,
        "CreateSecurityGroup",
        &[
            param("GroupName", WHOLE_SET),
            param("GroupDescription", "the group of every published character"),
        ],
    )
    .await;
    assert!(
        element(&body, "groupId").is_some(),
        "a name using the whole published set must be created, got {body}"
    );
}
