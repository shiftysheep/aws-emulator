// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the NAME and DESCRIPTION a `CreateSecurityGroup` is allowed to carry,
//! driven over `ec2Query` (README.md / OPERATIONS.md "Wire protocol").
//!
//! Three rules are under test, all of them about the value the caller has to fix:
//!
//! 1. One security group name is RESERVED — the name every VPC's default group carries — and a
//!    create that names it is refused `InvalidParameterValue`, `Cannot use reserved security
//!    group name: <name>`, for being that name rather than for colliding with a group
//!    (`InvalidGroup.Duplicate`, which is what a name another group of the VPC holds earns).
//!    "Names are case-insensitive" (`CreateSecurityGroupRequest$GroupName`), so every spelling
//!    of it is the reserved name, while a name that merely CONTAINS it is a name of its own.
//! 2. "Up to 255 characters in length" (`$GroupName` and `$Description`): the bound itself is
//!    served and one character past it is refused `InvalidParameterValue`, `Value (<value>) for
//!    parameter <Parameter> is invalid. Length exceeds maximum of 255.`, naming the parameter
//!    the ec2Query wire carries the member under.
//! 3. A value carrying a character beyond ASCII is refused by the screen this API holds every
//!    parameter's text to, naming the parameter; a NAME carrying an ASCII character outside the
//!    set its member publishes is refused by that member's own validator, with the one sentence
//!    that states the whole valid-name rule and echoes no part of the value.
//! 4. "Can't start with sg-" (`$GroupName`): a name in the form of a security group ID is
//!    refused `InvalidParameterValue`, `Value (<name>) for parameter GroupName is invalid. Group
//!    names may not be in the format sg-*.`, while a name that merely carries that prefix
//!    elsewhere is a name of its own.
//!
//! The rows differ along what those generalise over: which member carries the value, how the
//! reserved name is spelled, whether a name contains it or is it, the length either side of the
//! published bound, which script the beyond-ASCII character comes from, and how much follows the
//! `sg-` prefix a name may not open with.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{elements, emulator, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// One `CreateSecurityGroup` carrying `params`, as its HTTP status and XML body.
async fn create(router: &MultiServiceRouter, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, "CreateSecurityGroup", params).await
}

/// The form fields of a create, naming the group and describing it.
fn named(group_name: &str, description: &str) -> Vec<Param> {
    vec![
        param("GroupName", group_name),
        param("GroupDescription", description),
    ]
}

/// Assert a refusal's status, code and whole message.
fn assert_refusal(case: &str, status: u16, body: &str, code: &str, message: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    let actual_code = error_code(body);
    assert_eq!(
        actual_code, code,
        "case {case:?}: expected the code {code:?}, got {actual_code:?} in {body}"
    );
    let actual_message = error_message(body);
    assert_eq!(
        actual_message, message,
        "case {case:?}: expected the message {message:?}, got {actual_message:?}"
    );
}

/// How many groups of the account's default VPC `DescribeSecurityGroups` reports under
/// `group_name` — what a refused create must not have added to.
async fn groups_named(case: &str, router: &MultiServiceRouter, group_name: &str) -> usize {
    let (status, body) = super::ec2_query::call(
        router,
        REGION,
        "DescribeSecurityGroups",
        &[param("GroupName.1", group_name)],
    )
    .await;
    if status == 400 {
        return 0;
    }
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeSecurityGroups, got {status} with body \
         {body}"
    );
    elements(&body, "groupId").len()
}

/// RULE 1: the reserved security group name is refused for BEING reserved, however it is
/// spelled, while a name that only contains it is a name of its own and is created.
#[tokio::test]
async fn the_reserved_group_name_is_refused_for_being_reserved() {
    let (router, _engine) = emulator();

    // (case, the name the create asks for, whether it is the reserved name)
    let rows: [(&str, &str, bool); 7] = [
        ("the reserved name itself", "default", true),
        ("the reserved name capitalised", "Default", true),
        ("the reserved name upper-cased", "DEFAULT", true),
        ("the reserved name in mixed case", "dEfAuLt", true),
        ("a name the reserved one is a prefix of", "default-tier", false),
        ("a name ending in the reserved one", "team-default", false),
        ("a name with the reserved one inside it", "my-default-sg", false),
    ];

    for (case, group_name, is_reserved) in rows {
        // What the account already holds under this name: the VPC's OWN default group for the
        // reserved one, nothing for a name of its own.
        let held = groups_named(case, &router, group_name).await;
        let (status, body) = create(&router, &named(group_name, "a group of this name")).await;
        if is_reserved {
            assert_refusal(
                case,
                status,
                &body,
                ec2::state::INVALID_PARAMETER_VALUE,
                &format!("Cannot use reserved security group name: {group_name}"),
            );
            let after = groups_named(case, &router, group_name).await;
            assert_eq!(
                after, held,
                "case {case:?}: the refused create must add no group named {group_name:?}, \
                 held {held} and now holds {after}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected the name {group_name:?} to be served, got {status} with \
             body {body}"
        );
        let after = groups_named(case, &router, group_name).await;
        assert_eq!(
            after,
            held + 1,
            "case {case:?}: expected the group {group_name:?} to be created, held {held} and \
             now holds {after}"
        );
    }
}

/// RULE 1, second half: a name ANOTHER group of the VPC holds is the duplicate refusal, so the
/// reserved-name refusal is about the name and not about the collision.
#[tokio::test]
async fn a_name_another_group_holds_is_the_duplicate_refusal() {
    let (router, _engine) = emulator();
    let case = "a name the VPC already holds";
    let (status, body) = create(&router, &named("payments", "the first group")).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the first create must succeed, got {status} with body {body}"
    );
    let (status, body) = create(&router, &named("Payments", "the second group")).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code,
        ec2::state::INVALID_GROUP_DUPLICATE,
        "case {case:?}: expected InvalidGroup.Duplicate, got {code:?} in {body}"
    );
}

/// RULE 4: "Can't start with sg-" (`CreateSecurityGroupRequest$GroupName`) — a name in the form
/// of a security group ID is refused `InvalidParameterValue` in this API's own parameter
/// template, naming the member as the API spells it and stating the FORM the name may not take:
/// `Value (<name>) for parameter GroupName is invalid. Group names may not be in the format
/// sg-*.` A name that merely carries that prefix elsewhere is a name of its own and is created.
///
/// The rows differ along what the rule generalises over: how much follows the prefix (nothing, a
/// word, a whole 17-hex-digit id suffix), and the near misses — the prefix without its hyphen,
/// the prefix in the middle of a name and at its end.
#[tokio::test]
async fn a_group_name_in_the_id_form_is_refused_naming_the_form() {
    let (router, _engine) = emulator();

    // (case, the name the create asks for, whether EC2 refuses it for its form)
    let rows: [(&str, &str, bool); 7] = [
        ("the id prefix alone", "sg-", true),
        ("the id prefix and a word", "sg-payments", true),
        (
            "the id prefix and a whole id suffix",
            "sg-0123456789abcdef0",
            true,
        ),
        ("the id prefix and a space", "sg- payments", true),
        ("the prefix without its hyphen", "sgpayments", false),
        ("the prefix inside the name", "my-sg-payments", false),
        ("the prefix at the end of the name", "payments-sg-", false),
    ];

    for (case, group_name, refused) in rows {
        let held = groups_named(case, &router, group_name).await;
        let (status, body) = create(&router, &named(group_name, "a group of this name")).await;
        if refused {
            assert_refusal(
                case,
                status,
                &body,
                ec2::state::INVALID_PARAMETER_VALUE,
                &format!(
                    "Value ({group_name}) for parameter GroupName is invalid. Group names may \
                     not be in the format sg-*."
                ),
            );
            let after = groups_named(case, &router, group_name).await;
            assert_eq!(
                after, held,
                "case {case:?}: the refused create must add no group named {group_name:?}, \
                 held {held} and now holds {after}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected the name {group_name:?} to be served, got {status} with \
             body {body}"
        );
        let after = groups_named(case, &router, group_name).await;
        assert_eq!(
            after,
            held + 1,
            "case {case:?}: expected the group {group_name:?} to be created, held {held} and \
             now holds {after}"
        );
    }
}

/// One row of the text table: the case, which member carries the value, the value itself, and
/// the sentence the refusal must carry — `None` where the value is served.
struct TextRow {
    case: &'static str,
    parameter: &'static str,
    value: String,
    refusal: Option<String>,
}

/// The published bound both members carry: "Up to 255 characters in length".
const MAX_CHARS: usize = 255;

/// The sentence EC2 answers a value past that bound.
fn length_refusal(parameter: &str, value: &str) -> String {
    format!("Value ({value}) for parameter {parameter} is invalid. Length exceeds maximum of {MAX_CHARS}.")
}

/// The sentence EC2 answers a NAME whose characters it does not take at all: the screen this API
/// holds every parameter's text to, which answers ahead of the member's own validator.
fn beyond_ascii_refusal(parameter: &str, value: &str) -> String {
    format!(
        "Value ({value}) for parameter {parameter} is invalid. Character sets beyond ASCII are \
         not supported."
    )
}

/// The sentence EC2 answers a NAME whose characters fall outside the set its member publishes:
/// that member's own validator states the whole valid-name rule, with no part of the value in
/// it.
fn invalid_name_refusal() -> String {
    "Invalid security group name. Valid names are non-empty strings less than 256 characters \
     from the following set:  a-zA-Z0-9. _-:/()#,@[]+=&;{}!$*"
        .to_string()
}

/// The sentence EC2 answers a DESCRIPTION whose characters fall outside the same set: the
/// parameter screen's own, naming the member and the alphabet.
fn invalid_description_refusal(value: &str) -> String {
    format!(
        "Value ({value}) for parameter groupDescription is invalid. Valid characters: a-z, A-Z, \
         0-9, spaces, and ._-:/()#,@[]+=&;{{}}!$*"
    )
}

/// RULES 2 and 3: each of the two members is held to the published length — the bound served,
/// one past it refused — and to the published character set, each refusal carrying the sentence
/// the screen that answered it words.
#[tokio::test]
async fn a_name_or_description_past_its_bounds_is_refused_naming_its_parameter() {
    let (router, _engine) = emulator();
    let at_bound = "n".repeat(MAX_CHARS);
    let past_bound = "n".repeat(MAX_CHARS + 1);

    let rows: Vec<TextRow> = vec![
        TextRow {
            case: "a name of exactly the published length",
            parameter: "GroupName",
            value: at_bound.clone(),
            refusal: None,
        },
        TextRow {
            case: "a name one character past the published length",
            parameter: "GroupName",
            value: past_bound.clone(),
            refusal: Some(length_refusal("GroupName", &past_bound)),
        },
        TextRow {
            case: "a description of exactly the published length",
            parameter: "GroupDescription",
            value: at_bound.clone(),
            refusal: None,
        },
        TextRow {
            case: "a description one character past the published length",
            parameter: "GroupDescription",
            value: past_bound.clone(),
            refusal: Some(length_refusal("GroupDescription", &past_bound)),
        },
        TextRow {
            case: "a name carrying a letter beyond ASCII",
            parameter: "GroupName",
            value: "clé-de-déploiement".to_string(),
            refusal: Some(beyond_ascii_refusal("GroupName", "clé-de-déploiement")),
        },
        TextRow {
            case: "a name carrying an ASCII character outside the set",
            parameter: "GroupName",
            value: "a<b".to_string(),
            refusal: Some(invalid_name_refusal()),
        },
        TextRow {
            case: "a description carrying a letter beyond ASCII",
            parameter: "GroupDescription",
            value: "grüppe für alles".to_string(),
            refusal: Some(beyond_ascii_refusal("GroupDescription", "grüppe für alles")),
        },
        TextRow {
            case: "a description carrying a character from another script",
            parameter: "GroupDescription",
            value: "安全グループ".to_string(),
            refusal: Some(beyond_ascii_refusal("GroupDescription", "安全グループ")),
        },
        TextRow {
            case: "a description carrying an ASCII character outside the set",
            parameter: "GroupDescription",
            value: "a<b".to_string(),
            refusal: Some(invalid_description_refusal("a<b")),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let TextRow {
            case,
            parameter,
            value,
            refusal,
        } = row;
        // Every row carries its own name, so a served row is never refused as a duplicate of
        // an earlier one; the row under test supplies the member it is about.
        let group_name = format!("bounded-{index}");
        let description = format!("the group of row {index}");
        let params = match *parameter {
            "GroupName" => named(value, &description),
            _ => named(&group_name, value),
        };
        let (status, body) = create(&router, &params).await;

        match refusal {
            Some(message) => {
                assert_refusal(
                    case,
                    status,
                    &body,
                    ec2::state::INVALID_PARAMETER_VALUE,
                    message,
                );
            }
            None => assert_eq!(
                status, 200,
                "case {case:?}: expected the value to be served, got {status} with body {body}"
            ),
        }
    }
}
