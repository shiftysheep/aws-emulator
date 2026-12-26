// SPDX-License-Identifier: CC0-1.0

//! The role a receipt rule's action names, end to end over the wire.
//!
//! Every call here goes through `MultiServiceRouter::dispatch`, so each one is a
//! real awsQuery request: form-urlencoded body in, XML out, one shared engine
//! behind all of them. Nothing is seeded into the store — the rule set is made with
//! `CreateReceiptRuleSet` and every stored rule is read back through
//! `DescribeReceiptRule` — so what is asserted is the RULE the operation follows
//! over a SET of inputs rather than one recorded request:
//!
//! * a receipt action's role member names the ONE authority Amazon SES acts under
//!   for that action, so the value has to name a role IAM itself could hold: a name
//!   within IAM's 64-character maximum, under a path in IAM's published path form.
//!   A value outside those bounds is a parameter fault of the REQUEST
//!   (`InvalidParameterValue`), decided from the request alone and before anything
//!   the action's destinations hold is read, and nothing is stored for it;
//! * a value inside them is stored whole and read back unchanged.
//!
//! The rows differ along what the rule generalises over: which action carries the
//! member (`S3Action`, `ConnectAction`), how long the role's name is (one
//! character, each published bound, one past it, and a name filling most of the
//! member's own 2048-character ceiling), whether the role sits under a path (none,
//! one segment, a path at the published bound and one past it), and — since the
//! reading belongs to the MEMBER rather than to one request shape — where in a rule's
//! action list the action carrying it sits and what other actions stand beside it.

use crate::harness::{call, element, emulator, error_envelope, field, Field};
use service_com_amazonaws_ses_simpleemailservice::state::MAX_IAM_ROLE_NAME;
use smithy_server_runtime::MultiServiceRouter;

/// The account every ARN below belongs to, which is the account this emulator
/// serves.
fn account() -> String {
    engine::EMULATOR_ACCOUNT_ID.to_string()
}

/// The longest PATH IAM holds an entity under, counting the delimiters a path is
/// written with: IAM publishes `pathType` as "either a forward slash (/) by itself
/// or a string that must begin and end with forward slashes", bounded at 512
/// characters.
const MAX_IAM_PATH: usize = 512;

/// The ARN of the role `path``name` of this account, written as IAM writes one.
///
/// `path` carries its own delimiters (`/` for a role at the account root), which is
/// how IAM reports a path.
fn role_arn(path: &str, name: &str) -> String {
    format!("arn:aws:iam::{}:role{path}{name}", account())
}

/// A path of exactly `characters` characters: the two delimiters and the segment
/// between them.
fn path_of(characters: usize) -> String {
    format!("/{}/", "p".repeat(characters - 2))
}

/// Which action of a receipt rule carries the role, and therefore which members the
/// request writes beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    /// `S3Action`, whose role is `IamRoleArn` beside the bucket it writes into.
    S3,
    /// `ConnectAction`, whose role is `IAMRoleARN` beside the instance it starts a
    /// contact in.
    Connect,
}

impl Action {
    /// The form fields one action of `role_arn` contributes to a request, written at
    /// the FIRST position of the rule's action list.
    fn fields(self, role_arn: &str) -> Vec<Field> {
        self.fields_at(1, role_arn)
    }

    /// The same fields, written at `position` of that list — the 1-based position an
    /// awsQuery request numbers a list member by.
    fn fields_at(self, position: usize, role_arn: &str) -> Vec<Field> {
        let at = |member: &str| match self {
            Self::S3 => format!("Rule.Actions.member.{position}.S3Action.{member}"),
            Self::Connect => format!("Rule.Actions.member.{position}.ConnectAction.{member}"),
        };
        match self {
            Self::S3 => vec![
                field(at("BucketName"), "inbound-mail"),
                field(at("ObjectKeyPrefix"), "inbound/"),
                field(at("IamRoleArn"), role_arn),
            ],
            Self::Connect => vec![
                field(
                    at("InstanceARN"),
                    format!(
                        "arn:aws:connect:us-east-1:{}:instance/\
                         11111111-2222-3333-4444-555555555555",
                        account()
                    ),
                ),
                field(at("IAMRoleARN"), role_arn),
            ],
        }
    }

    /// The element the stored action's role is reported in, which is the member the
    /// request carried it as.
    fn reported_member(self) -> &'static str {
        match self {
            Self::S3 => "IamRoleArn",
            Self::Connect => "IAMRoleARN",
        }
    }

    /// How Amazon SES words the refusal of this member's value: the `S3Action`'s
    /// sentence reproduces no part of the value, the `ConnectAction`'s names it.
    fn refusal(self, role_arn: &str) -> String {
        match self {
            Self::S3 => "Invalid role ARN".to_string(),
            Self::Connect => format!("Invalid Role ARN: {role_arn}"),
        }
    }
}

/// `CreateReceiptRule` placing a rule named `rule_name` in `rule_set_name`, whose
/// one action is `action` acting under `role_arn`.
async fn create_rule(
    router: &MultiServiceRouter,
    rule_set_name: &str,
    rule_name: &str,
    action: Action,
    role_arn: &str,
) -> (u16, String) {
    let mut params = vec![
        field("RuleSetName", rule_set_name),
        field("Rule.Name", rule_name),
    ];
    params.extend(action.fields(role_arn));
    call(router, "CreateReceiptRule", &params).await
}

/// The error code this query API answers a parameter it cannot act on with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The rule set every case below writes its rule into.
const RULE_SET: &str = "role-arn-rules";

/// An emulator holding that rule set, made through the operation that makes one.
async fn emulator_with_rule_set() -> MultiServiceRouter {
    let router = emulator();
    let (status, body) = call(
        &router,
        "CreateReceiptRuleSet",
        &[field("RuleSetName", RULE_SET)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case setup CreateReceiptRuleSet: expected 200, got {status} with {body}"
    );
    router
}

#[tokio::test]
async fn a_receipt_action_role_must_name_a_role_iam_could_hold() {
    let router = emulator_with_rule_set().await;
    // Every row's value satisfies the member's own modelled form (the `iam` vendor,
    // the `role` resource type and the role charset its `@pattern` states, inside
    // the 20..2048 characters its `@length` states), so what decides each row is
    // the reading under test rather than the boundary walk.
    let longest_name = "n".repeat(MAX_IAM_ROLE_NAME);
    let past_the_name = "n".repeat(MAX_IAM_ROLE_NAME + 1);
    let longest_path = path_of(MAX_IAM_PATH);
    let past_the_path = path_of(MAX_IAM_PATH + 1);
    // A name filling most of the member's own ceiling: inside `@length`, so the
    // boundary walk admits it, and far past any name IAM could hold.
    let name_filling_the_member = "n".repeat(1_900);
    let rows: Vec<(&str, Action, String, bool)> = vec![
        (
            "a one-character role name at the account root",
            Action::S3,
            role_arn("/", "r"),
            true,
        ),
        (
            "a role name at IAM's maximum",
            Action::S3,
            role_arn("/", &longest_name),
            true,
        ),
        (
            "a role name one character past IAM's maximum",
            Action::S3,
            role_arn("/", &past_the_name),
            false,
        ),
        (
            "a role under a one-segment path",
            Action::S3,
            role_arn("/service-role/", "Harvester"),
            true,
        ),
        (
            "a role under a path at IAM's maximum",
            Action::S3,
            role_arn(&longest_path, "Harvester"),
            true,
        ),
        (
            "a role under a path one character past IAM's maximum",
            Action::S3,
            role_arn(&past_the_path, "Harvester"),
            false,
        ),
        (
            "a role name filling most of the member's own ceiling",
            Action::S3,
            role_arn("/", &name_filling_the_member),
            false,
        ),
        (
            "the sibling action's role, inside IAM's form",
            Action::Connect,
            role_arn("/", "Contacts"),
            true,
        ),
        (
            "the sibling action's role, past IAM's name maximum",
            Action::Connect,
            role_arn("/", &past_the_name),
            false,
        ),
    ];

    for (index, (case, action, role, accepted)) in rows.iter().enumerate() {
        let rule_name = format!("rule-{index}");
        let (status, body) = create_rule(&router, RULE_SET, &rule_name, *action, role).await;
        if *accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} with {body}"
            );
            // The stored rule is what proves the value was taken: the reader reports
            // the role back exactly as the request wrote it.
            let (read_status, read_body) = call(
                &router,
                "DescribeReceiptRule",
                &[
                    field("RuleSetName", RULE_SET),
                    field("RuleName", &rule_name),
                ],
            )
            .await;
            assert_eq!(
                read_status, 200,
                "case {case:?}: expected the stored rule to be readable, got {read_status} \
                 with {read_body}"
            );
            assert_eq!(
                element(&read_body, action.reported_member()).as_deref(),
                Some(role.as_str()),
                "case {case:?}: expected the stored role {role:?}, got {read_body}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body}"
        );
        let (code, message) = error_envelope(&body);
        assert_eq!(
            (code.as_deref(), message.as_deref()),
            (
                Some(INVALID_PARAMETER_VALUE),
                Some(action.refusal(role).as_str())
            ),
            "case {case:?}: expected {INVALID_PARAMETER_VALUE} and {:?}, got {body}",
            action.refusal(role)
        );
        // A refused rule is a rule that was never stored.
        let (read_status, read_body) = call(
            &router,
            "DescribeReceiptRule",
            &[
                field("RuleSetName", RULE_SET),
                field("RuleName", &rule_name),
            ],
        )
        .await;
        assert_eq!(
            read_status, 400,
            "case {case:?}: expected the refused rule to be absent, got {read_status} with \
             {read_body}"
        );
    }
}

/// The member's own modelled bounds: `IAMRoleARN` is declared `@length` 20..2048
/// (`smithy_query(query="shape",shape="IAMRoleARN",model_path="services/\
/// service-com-amazonaws-ses-simpleemailservice/smithy-model/\
/// com-amazonaws-ses-simpleemailservice.json")`), which both role members of a receipt
/// action target.
const MIN_ROLE_ARN: usize = 20;
/// The other end of that bound.
const MAX_ROLE_ARN: usize = 2048;

/// The error code this query API answers a request its structural walk refused with.
const VALIDATION_ERROR: &str = "ValidationError";

/// `UpdateReceiptRule` replacing the rule named `rule_name` of `rule_set_name` with one whose
/// single action is `action` acting under `role_arn`.
async fn update_rule(
    router: &MultiServiceRouter,
    rule_set_name: &str,
    rule_name: &str,
    action: Action,
    role_arn: &str,
) -> (u16, String) {
    let mut params = vec![
        field("RuleSetName", rule_set_name),
        field("Rule.Name", rule_name),
    ];
    params.extend(action.fields(role_arn));
    call(router, "UpdateReceiptRule", &params).await
}

/// A role-member value of exactly `characters` characters: the opening of a role ARN of this
/// account, filled out with the role charset to the length asked for — and cut to it for a
/// length no role ARN could fit into.
fn role_value_of(characters: usize) -> String {
    let opening = format!("arn:aws:iam::{}:role/", account());
    match characters.checked_sub(opening.len()) {
        Some(name) => format!("{opening}{}", "n".repeat(name)),
        None => opening[..characters].to_string(),
    }
}

#[tokio::test]
async fn a_connect_actions_role_is_refused_by_what_it_names_not_by_the_members_bounds() {
    // RULE: Amazon SES does not hold a `ConnectAction`'s role to the `@length` and `@pattern`
    // its model declares — it reads the value itself and refuses one naming no role IAM could
    // hold with `InvalidParameterValue` and its own sentence for that member. So a value on
    // EITHER side of each published bound, and a value outside the expression, earn the same
    // answer; the rows differ along which bound the value breaks and how.
    let router = emulator_with_rule_set().await;
    let rows: Vec<(&str, String)> = vec![
        (
            "one character short of the member's minimum",
            role_value_of(MIN_ROLE_ARN - 1),
        ),
        ("at the member's minimum", role_value_of(MIN_ROLE_ARN)),
        ("at the member's maximum", role_value_of(MAX_ROLE_ARN)),
        (
            "one character past the member's maximum",
            role_value_of(MAX_ROLE_ARN + 1),
        ),
        (
            "inside the bounds but naming an IAM user",
            format!("arn:aws:iam::{}:user/mail-writer", account()),
        ),
        (
            "inside the bounds and no ARN at all",
            "a-role-named-in-plain-text".to_string(),
        ),
        (
            // The value is reported back inside an XML document, so a value carrying the
            // characters that document gives meaning to is read back as the value the
            // request sent rather than as markup.
            "inside the bounds, no ARN at all, and carrying the characters XML gives \
             meaning to",
            "a role named <\"it & that\"> in plain text".to_string(),
        ),
    ];

    for (index, (case, role)) in rows.iter().enumerate() {
        let rule_name = format!("connect-role-{index}");
        let (status, body) =
            create_rule(&router, RULE_SET, &rule_name, Action::Connect, role).await;
        let (code, message) = error_envelope(&body);
        assert_eq!(
            (status, code.as_deref(), message.as_deref()),
            (
                400,
                Some(INVALID_PARAMETER_VALUE),
                Some(Action::Connect.refusal(role).as_str())
            ),
            "case {case:?}: expected {INVALID_PARAMETER_VALUE} and {:?}, got {status} with \
             {body}",
            Action::Connect.refusal(role)
        );
        // A refused rule is a rule that was never stored.
        let (read_status, read_body) = call(
            &router,
            "DescribeReceiptRule",
            &[
                field("RuleSetName", RULE_SET),
                field("RuleName", &rule_name),
            ],
        )
        .await;
        assert_eq!(
            read_status, 400,
            "case {case:?}: expected the refused rule to be absent, got {read_status} with \
             {read_body}"
        );
    }
}

#[tokio::test]
async fn the_sibling_actions_role_keeps_the_structural_refusal_of_its_bounds() {
    // The rule reaches the `ConnectAction`'s member and no other: `S3Action$IamRoleArn` is
    // held to the same shape's `@length` and `@pattern` at the request layer, which is the
    // structural refusal this API words for every constrained member.
    let router = emulator_with_rule_set().await;
    let rows: Vec<(&str, String)> = vec![
        (
            "one character short of the member's minimum",
            role_value_of(MIN_ROLE_ARN - 1),
        ),
        (
            "one character past the member's maximum",
            role_value_of(MAX_ROLE_ARN + 1),
        ),
        (
            "inside the bounds but naming an IAM user",
            format!("arn:aws:iam::{}:user/mail-writer", account()),
        ),
    ];

    for (index, (case, role)) in rows.iter().enumerate() {
        let rule_name = format!("s3-role-{index}");
        let (status, body) = create_rule(&router, RULE_SET, &rule_name, Action::S3, role).await;
        let (code, _) = error_envelope(&body);
        assert_eq!(
            (status, code.as_deref()),
            (400, Some(VALIDATION_ERROR)),
            "case {case:?}: expected {VALIDATION_ERROR}, got {status} with {body}"
        );
    }
}

#[tokio::test]
async fn an_update_reads_a_connect_actions_role_the_same_way_a_create_does() {
    // The reading belongs to the MEMBER, so the other operation that stores a receipt rule
    // answers a value outside the member's bounds exactly as the create does — and leaves the
    // stored rule at its last-good state.
    let router = emulator_with_rule_set().await;
    let stored = role_arn("/", "Contacts");
    let rule_name = "updated-connect-rule";
    let (status, body) = create_rule(&router, RULE_SET, rule_name, Action::Connect, &stored).await;
    assert_eq!(
        status, 200,
        "case setup CreateReceiptRule: expected 200, got {status} with {body}"
    );

    let refused = role_value_of(MIN_ROLE_ARN - 1);
    let (status, body) = update_rule(&router, RULE_SET, rule_name, Action::Connect, &refused).await;
    let (code, message) = error_envelope(&body);
    assert_eq!(
        (status, code.as_deref(), message.as_deref()),
        (
            400,
            Some(INVALID_PARAMETER_VALUE),
            Some(Action::Connect.refusal(&refused).as_str())
        ),
        "case an update short of the member's minimum: got {status} with {body}"
    );

    let (read_status, read_body) = call(
        &router,
        "DescribeReceiptRule",
        &[
            field("RuleSetName", RULE_SET),
            field("RuleName", rule_name),
        ],
    )
    .await;
    assert_eq!(
        (
            read_status,
            element(&read_body, Action::Connect.reported_member()).as_deref()
        ),
        (200, Some(stored.as_str())),
        "case a refused update leaves the stored role: got {read_status} with {read_body}"
    );
}

/// What ONE action of a rule under test is, so a row states the rule's WHOLE action
/// list instead of one position of it.
///
/// The two actions that are not the one under test are the two that address nothing
/// outside this service — a `StopAction`, whose `Scope` is `@required` and whose only
/// documented value is `RuleSet`, and an `AddHeaderAction`, whose two `@required`
/// members take a header name and value
/// (`smithy_query(query="shape",shape="StopAction,AddHeaderAction")`) — so what decides
/// a row is the role beside them rather than anything a destination holds.
#[derive(Debug, Clone)]
enum Carried {
    /// A `StopAction` standing beside the action under test.
    Stop,
    /// An `AddHeaderAction` standing beside it.
    AddHeader,
    /// The action under test, acting under this role.
    Connect(String),
}

impl Carried {
    /// The form fields this action contributes at `position` of the rule's action
    /// list.
    fn fields(&self, position: usize) -> Vec<Field> {
        let at = |member: &str| format!("Rule.Actions.member.{position}.{member}");
        match self {
            Self::Connect(role_arn) => Action::Connect.fields_at(position, role_arn),
            Self::Stop => vec![field(at("StopAction.Scope"), "RuleSet")],
            Self::AddHeader => vec![
                field(at("AddHeaderAction.HeaderName"), "X-Scanned"),
                field(at("AddHeaderAction.HeaderValue"), "yes"),
            ],
        }
    }
}

/// `CreateReceiptRule` placing a rule named `rule_name` whose action list is `actions`,
/// each action written at its own 1-based position.
async fn create_rule_with_actions(
    router: &MultiServiceRouter,
    rule_name: &str,
    actions: &[Carried],
) -> (u16, String) {
    let mut params = vec![
        field("RuleSetName", RULE_SET),
        field("Rule.Name", rule_name),
    ];
    for (index, action) in actions.iter().enumerate() {
        params.extend(action.fields(index + 1));
    }
    call(router, "CreateReceiptRule", &params).await
}

#[tokio::test]
async fn a_connect_actions_role_is_read_wherever_the_action_sits_in_the_rule() {
    // RULE: the reading of a `ConnectAction`'s role belongs to the MEMBER, so it holds
    // at every position of a rule's action list and beside whatever other actions the
    // rule carries: a value naming no role IAM could hold is the request's own parameter
    // fault (`InvalidParameterValue`, SES's sentence naming that value) and nothing is
    // stored, while a value naming one is stored whole wherever it sits. The rows differ
    // along how long the action list is, which position carries the role, which other
    // actions stand beside it, and how the value breaks.
    let router = emulator_with_rule_set().await;
    let holds = role_arn("/", "Contacts");
    let also_holds = role_arn("/service-role/", "Contacts");
    let short = role_value_of(MIN_ROLE_ARN - 1);
    let at_the_minimum = role_value_of(MIN_ROLE_ARN);
    let past_the_maximum = role_value_of(MAX_ROLE_ARN + 1);
    let plain_text = "a-role-named-in-plain-text".to_string();
    // (case, the rule's action list, the value the refusal names — `None` when the rule
    // is stored)
    let rows: Vec<(&str, Vec<Carried>, Option<&String>)> = vec![
        (
            "the only action, one character short of the member's minimum",
            vec![Carried::Connect(short.clone())],
            Some(&short),
        ),
        (
            "the second of two actions, one character short of the member's minimum",
            vec![Carried::Stop, Carried::Connect(short.clone())],
            Some(&short),
        ),
        (
            "the second of two actions, at the member's minimum and naming no role",
            vec![Carried::AddHeader, Carried::Connect(at_the_minimum.clone())],
            Some(&at_the_minimum),
        ),
        (
            "the third of three actions, one character past the member's maximum",
            vec![
                Carried::Stop,
                Carried::AddHeader,
                Carried::Connect(past_the_maximum.clone()),
            ],
            Some(&past_the_maximum),
        ),
        (
            "the first of three actions, outside the member's expression",
            vec![
                Carried::Connect(plain_text.clone()),
                Carried::AddHeader,
                Carried::Stop,
            ],
            Some(&plain_text),
        ),
        (
            "two actions under roles, the later naming no role",
            vec![
                Carried::Connect(holds.clone()),
                Carried::Connect(plain_text.clone()),
            ],
            Some(&plain_text),
        ),
        (
            "two actions under roles, the earlier naming no role",
            vec![
                Carried::Connect(short.clone()),
                Carried::Connect(holds.clone()),
            ],
            Some(&short),
        ),
        (
            "the second of two actions, inside IAM's form",
            vec![Carried::AddHeader, Carried::Connect(holds.clone())],
            None,
        ),
        (
            "the last of three actions, inside IAM's form",
            vec![
                Carried::Stop,
                Carried::AddHeader,
                Carried::Connect(also_holds.clone()),
            ],
            None,
        ),
    ];

    for (index, (case, actions, refused)) in rows.iter().enumerate() {
        let rule_name = format!("carried-connect-{index}");
        let (status, body) = create_rule_with_actions(&router, &rule_name, actions).await;
        let (read_status, read_body) = call(
            &router,
            "DescribeReceiptRule",
            &[
                field("RuleSetName", RULE_SET),
                field("RuleName", &rule_name),
            ],
        )
        .await;
        let Some(refused) = refused else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} with {body}"
            );
            // The stored rule is what proves the value was taken, at the position the
            // request wrote it: the reader reports it back unchanged.
            let stored = actions.iter().find_map(|action| match action {
                Carried::Connect(role_arn) => Some(role_arn.clone()),
                Carried::Stop | Carried::AddHeader => None,
            });
            assert_eq!(
                (
                    read_status,
                    element(&read_body, Action::Connect.reported_member())
                ),
                (200, stored.clone()),
                "case {case:?}: expected the stored role {stored:?}, got {read_status} with \
                 {read_body}"
            );
            continue;
        };
        let (code, message) = error_envelope(&body);
        let expected = Action::Connect.refusal(refused);
        assert_eq!(
            (status, code.as_deref(), message.as_deref()),
            (400, Some(INVALID_PARAMETER_VALUE), Some(expected.as_str())),
            "case {case:?}: expected {INVALID_PARAMETER_VALUE} and {expected:?}, got {status} \
             with {body}"
        );
        // A refused rule is a rule that was never stored.
        assert_eq!(
            read_status, 400,
            "case {case:?}: expected the refused rule to be absent, got {read_status} with \
             {read_body}"
        );
    }
}

#[tokio::test]
async fn an_s3_action_role_is_read_before_the_bucket_it_writes_into() {
    // The destination's own reachability is a question for the service that owns the
    // bucket; the role is a question about the REQUEST, so a request carrying both
    // faults is refused for the role and says nothing about the bucket.
    let router = emulator_with_rule_set().await;
    let role = role_arn("/", &"n".repeat(MAX_IAM_ROLE_NAME + 1));
    let params = vec![
        field("RuleSetName", RULE_SET),
        field("Rule.Name", "blames-the-role"),
        field("Rule.Enabled", "true"),
        field("Rule.Actions.member.1.S3Action.BucketName", "   "),
        field("Rule.Actions.member.1.S3Action.IamRoleArn", &role),
    ];
    let (status, body) = call(&router, "CreateReceiptRule", &params).await;
    let (code, message) = error_envelope(&body);
    assert_eq!(
        (status, code.as_deref(), message.as_deref()),
        (400, Some(INVALID_PARAMETER_VALUE), Some("Invalid role ARN")),
        "case a bad role beside a bucket that names nothing: got {status} with {body}"
    );
}
