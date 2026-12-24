// SPDX-License-Identifier: CC0-1.0

//! How this service STATES a request it refused before any handler ran: the error code
//! it names and the message it words, driven end to end over the awsQuery wire.
//!
//! One rule per assertion, each over a SET of inputs rather than the one a report cited:
//!
//! 1. every structural refusal of this query API carries ONE error code,
//!    `ValidationError` (HTTP 400), whichever layer found the fault — a member the
//!    request left out is found while READING it, a bad value while WALKING the one that
//!    was read, and a client branches on one code for both;
//! 2. the clause of an ABSENT member states the position and the requirement and no
//!    value, because the member held none: `Value at '<path>' failed to satisfy
//!    constraint: Member must not be null`;
//! 3. the clause of a value outside an ENUM's admitted set states the position and the
//!    admitted set and no value, with the set listed in the order the front layer's own
//!    hash table of those values is walked in
//!    (`service_common::validation_message::in_hashed_enum_order`, this tree's one home for
//!    that order), whatever order the model declares them in;
//! 4. the clause of a value outside a declared LENGTH states the position and the bound it
//!    crossed and no value, whichever bound it is and however large the value — so a
//!    refusal never reproduces the caller's own payload;
//! 5. the clause of a value outside a declared `@pattern` states the position and the
//!    expression with the whole-value anchors dropped, and no value;
//! 6. a constraint one of a LIST's own ELEMENTS broke is stated once at the LIST member —
//!    no element position, no `member` step and no value — carrying the element shape's
//!    WHOLE declared constraint set nested inside `Member must satisfy constraint: [ … ]`,
//!    so two offending elements of one list are ONE validation error;
//! 7. every other constraint class keeps the value it submitted — a NUMERIC bound, whose
//!    requirement states a limit and not what arrived (pinned on the renderer itself in
//!    `service::validation`, beside the `maxResults` refusal
//!    `ses_custom_verification_email_template_listing.rs` drives over the wire).
//!
//! Each row's expected clause is cited from the model
//! (`smithy_query(query="operation",operation=…)` for which member is `@required` and
//! `query="shape"` for an enum's declared value set or an element shape's bounds), and the
//! rows differ along what the rules generalise over: the operation, the member, the
//! member's position in the input, which enum the member targets, how many values that
//! enum declares, and which value the request offends with.

use crate::harness::{call, element, emulator, field, xml_text, Field};

/// The one code every structural refusal of this API carries (rule 1).
const VALIDATION_ERROR: &str = "ValidationError";

/// `com.amazonaws.ses#IdentityType`, declared `EmailAddress, Domain`
/// (`smithy_query(query="shape",shape="IdentityType")`), as this service STATES it in a
/// refusal: the shared listing over those two values, which here reverses the declaration
/// order.
const IDENTITY_TYPE_LISTED: &str = "Domain, EmailAddress";

/// `com.amazonaws.ses#TlsPolicy` (`DeliveryOptions$TlsPolicy`), declared
/// `Require, Optional` (`query="shape",shape="TlsPolicy"`), stated reversed.
const TLS_POLICY_LISTED: &str = "Optional, Require";

/// `com.amazonaws.ses#InvocationType` (`LambdaAction$InvocationType`), declared
/// `Event, RequestResponse` (`query="shape",shape="InvocationType"`), stated with the
/// request-response value first — the row that tells the shared listing apart from a
/// sorted one.
const INVOCATION_TYPE_LISTED: &str = "RequestResponse, Event";

/// `com.amazonaws.ses#BehaviorOnMXFailure`, declared `UseDefaultValue, RejectMessage`
/// (`query="shape",shape="BehaviorOnMXFailure"`), stated reversed.
const BEHAVIOR_ON_MX_FAILURE_LISTED: &str = "RejectMessage, UseDefaultValue";

/// `com.amazonaws.ses#ReceiptFilterPolicy` (`ReceiptIpFilter$Policy`), declared
/// `Block, Allow` (`query="shape",shape="ReceiptFilterPolicy"`), stated reversed.
const RECEIPT_FILTER_POLICY_LISTED: &str = "Allow, Block";

/// `com.amazonaws.ses#ConfigurationSetAttribute`, the element of
/// `ConfigurationSetAttributeList`, declared
/// `eventDestinations, trackingOptions, deliveryOptions, reputationOptions`
/// (`query="shape",shape="ConfigurationSetAttribute"`), stated in neither that order nor
/// the sorted one — a four-valued
/// enum reached through a LIST member, so neither its arity nor its position is what the
/// order depends on.
const CONFIGURATION_SET_ATTRIBUTE_LISTED: &str =
    "reputationOptions, trackingOptions, deliveryOptions, eventDestinations";

/// `com.amazonaws.ses#DimensionValueSource`
/// (`CloudWatchDimensionConfiguration$DimensionValueSource`), declared
/// `messageTag, emailHeader, linkTag` (`query="shape",shape="DimensionValueSource"`),
/// stated reversed.
const DIMENSION_VALUE_SOURCE_LISTED: &str = "linkTag, emailHeader, messageTag";

/// `com.amazonaws.ses#NotificationType`, declared `Bounce, Complaint, Delivery`
/// (`query="shape",shape="NotificationType"`). The shared listing of those three values IS
/// their declared order, so this row pins that the rule leaves such a set alone rather than
/// permuting it.
const NOTIFICATION_TYPE_LISTED: &str = "Bounce, Complaint, Delivery";

/// `com.amazonaws.ses#IAMRoleARN`'s expression (`S3Action$IamRoleArn`) as a clause states
/// it (rule 5): the model's text (`query="shape",shape="IAMRoleARN"`) with the leading `^`
/// and trailing `$` dropped.
const IAM_ROLE_ARN_PATTERN_STATED: &str =
    r"arn:[\w-]+:iam::[0-9]+:role(\u002F)([\u0021-\u007E]+\u002F)?([\w+=,.@-]+)";

/// The set a clause nests at `PolicyNames` (rule 6): `PolicyNameList`'s element is
/// `PolicyName`, `@length` 1..64 (`query="shape",shape="PolicyNameList"`), the maximum
/// stated first.
const POLICY_NAME_ELEMENT_SET: &str =
    "Member must satisfy constraint: [Member must have length less than or equal to 64, \
     Member must have length greater than or equal to 1]";

/// Every value set above, as the enum's declared values beside the listing this suite
/// expects — so each expectation is checked against the one shared derivation and not only
/// against what the wire happened to answer.
const DECLARED_AND_LISTED: [(&[&str], &str); 8] = [
    (&["EmailAddress", "Domain"], IDENTITY_TYPE_LISTED),
    (&["Require", "Optional"], TLS_POLICY_LISTED),
    (&["Event", "RequestResponse"], INVOCATION_TYPE_LISTED),
    (
        &["UseDefaultValue", "RejectMessage"],
        BEHAVIOR_ON_MX_FAILURE_LISTED,
    ),
    (&["Block", "Allow"], RECEIPT_FILTER_POLICY_LISTED),
    (
        &[
            "eventDestinations",
            "trackingOptions",
            "deliveryOptions",
            "reputationOptions",
        ],
        CONFIGURATION_SET_ATTRIBUTE_LISTED,
    ),
    (
        &["messageTag", "emailHeader", "linkTag"],
        DIMENSION_VALUE_SOURCE_LISTED,
    ),
    (
        &["Bounce", "Complaint", "Delivery"],
        NOTIFICATION_TYPE_LISTED,
    ),
];

/// The whole envelope one clause is stated in.
fn one_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The clause an ABSENT member is stated with (rule 2).
fn absent_clause(member_path: &str) -> String {
    format!("Value at '{member_path}' failed to satisfy constraint: Member must not be null")
}

/// The clause a value outside an enum's set is stated with (rule 3).
fn enum_clause(member_path: &str, listed: &str) -> String {
    format!(
        "Value at '{member_path}' failed to satisfy constraint: Member must satisfy enum \
         value set: [{listed}]"
    )
}

/// The clause a value outside a declared LENGTH or `@pattern` is stated with (rules 4
/// and 5), and the one a list member's nested set is stated with (rule 6) — one spelling,
/// because the position and the requirement are all any of them carries.
fn bounded_clause(member_path: &str, requirement: &str) -> String {
    format!("Value at '{member_path}' failed to satisfy constraint: {requirement}")
}

/// One row: a request whose single fault is structural, and the whole message it is
/// refused with.
struct Row {
    case: &'static str,
    action: &'static str,
    params: Vec<Field>,
    message: String,
}

/// Drive every row and assert the code, the status and the whole message.
async fn assert_rows(rows: Vec<Row>) {
    let router = emulator();
    for row in rows {
        let case = row.case;
        let (status, body) = call(&router, row.action, &row.params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        let code = element(&body, "Code").unwrap_or_default();
        assert_eq!(
            code, VALIDATION_ERROR,
            "case {case:?}: expected the {VALIDATION_ERROR} code, got {code:?} in {body}"
        );
        let stated = element(&body, "Message").map(|raw| xml_text(&raw)).unwrap_or_default();
        assert_eq!(
            stated, row.message,
            "case {case:?}: expected {:?}, got {stated:?}",
            row.message
        );
    }
}

/// A `SendEmail` body with everything but the `Destination` the model requires
/// (`smithy_query(query="operation",operation="SendEmail")`: `Destination`, `Message` and
/// `Source` are each `@required`).
fn send_email_without_destination() -> Vec<Field> {
    vec![
        field("Source", "sender@example.com"),
        field("Message.Subject.Data", "hi"),
        field("Message.Body.Text.Data", "body"),
    ]
}

/// A `CreateReceiptRule` body whose one `S3Action` names `role_arn`
/// (`query="operation",operation="CreateReceiptRule"`: `RuleSetName` and `Rule` are
/// `@required`, and `query="shape",shape="S3Action"` makes `BucketName` one too).
fn receipt_rule_with_role_arn(role_arn: &str) -> Vec<Field> {
    vec![
        field("RuleSetName", "guarded-rules"),
        field("Rule.Name", "store-incoming-mail"),
        field("Rule.Actions.member.1.S3Action.BucketName", "inbox-bucket"),
        field("Rule.Actions.member.1.S3Action.IamRoleArn", role_arn),
    ]
}

#[tokio::test]
async fn an_absent_required_member_is_refused_with_the_position_and_no_value() {
    assert_rows(vec![
        Row {
            case: "SendEmail with no Destination",
            action: "SendEmail",
            params: send_email_without_destination(),
            message: one_error(&absent_clause("destination")),
        },
        Row {
            case: "VerifyEmailIdentity with no EmailAddress",
            action: "VerifyEmailIdentity",
            params: Vec::new(),
            message: one_error(&absent_clause("emailAddress")),
        },
        Row {
            case: "DeleteIdentity with no Identity",
            action: "DeleteIdentity",
            params: Vec::new(),
            message: one_error(&absent_clause("identity")),
        },
        Row {
            case: "GetIdentityVerificationAttributes with no Identities list",
            action: "GetIdentityVerificationAttributes",
            params: Vec::new(),
            message: one_error(&absent_clause("identities")),
        },
        Row {
            case: "PutIdentityPolicy with no PolicyName, the member between two present ones",
            action: "PutIdentityPolicy",
            params: vec![
                field("Identity", "example.com"),
                field("Policy", "{\"Version\":\"2012-10-17\"}"),
            ],
            message: one_error(&absent_clause("policyName")),
        },
        Row {
            case: "SetIdentityNotificationTopic with no NotificationType",
            action: "SetIdentityNotificationTopic",
            params: vec![field("Identity", "example.com")],
            message: one_error(&absent_clause("notificationType")),
        },
    ])
    .await;
}

/// Each listing this suite expects is what the shared derivation makes of that enum's
/// DECLARED values, so a row below states the rule rather than one recorded listing.
#[test]
fn every_expected_listing_is_the_shared_one_over_the_declared_values() {
    for (declared, listed) in DECLARED_AND_LISTED {
        let derived = service_common::validation_message::hashed_enum_order(declared).join(", ");
        assert_eq!(
            derived, listed,
            "case {declared:?}: expected {listed:?}, got {derived:?}"
        );
    }
}

#[tokio::test]
async fn a_value_outside_an_enum_is_refused_with_the_listed_set_and_no_value() {
    assert_rows(vec![
        Row {
            case: "ListIdentities IdentityType outside its two-valued set",
            action: "ListIdentities",
            params: vec![field("IdentityType", "Bogus")],
            message: one_error(&enum_clause("identityType", IDENTITY_TYPE_LISTED)),
        },
        Row {
            case: "ListIdentities IdentityType in the wrong case, which is still outside the set",
            action: "ListIdentities",
            params: vec![field("IdentityType", "emailaddress")],
            message: one_error(&enum_clause("identityType", IDENTITY_TYPE_LISTED)),
        },
        Row {
            case: "ListIdentities IdentityType offending with a value of ANOTHER enum",
            action: "ListIdentities",
            params: vec![field("IdentityType", "Bounce")],
            message: one_error(&enum_clause("identityType", IDENTITY_TYPE_LISTED)),
        },
        Row {
            case: "SetIdentityNotificationTopic NotificationType, a three-valued enum whose \
                   stated order is its declared one",
            action: "SetIdentityNotificationTopic",
            params: vec![
                field("Identity", "example.com"),
                field("NotificationType", "Bogus"),
            ],
            message: one_error(&enum_clause("notificationType", NOTIFICATION_TYPE_LISTED)),
        },
        Row {
            case: "SetIdentityHeadersInNotificationsEnabled NotificationType, the same enum \
                   reached through another operation",
            action: "SetIdentityHeadersInNotificationsEnabled",
            params: vec![
                field("Identity", "example.com"),
                field("NotificationType", "delivery"),
                field("Enabled", "true"),
            ],
            message: one_error(&enum_clause("notificationType", NOTIFICATION_TYPE_LISTED)),
        },
        Row {
            case: "PutConfigurationSetDeliveryOptions TlsPolicy, a nested member whose enum is \
                   declared in the reverse of the stated order",
            action: "PutConfigurationSetDeliveryOptions",
            params: vec![
                field("ConfigurationSetName", "guarded-set"),
                field("DeliveryOptions.TlsPolicy", "NotAPolicy"),
            ],
            message: one_error(&enum_clause("deliveryOptions.tlsPolicy", TLS_POLICY_LISTED)),
        },
        Row {
            case: "PutConfigurationSetDeliveryOptions TlsPolicy in the wrong case, which is \
                   still outside the set",
            action: "PutConfigurationSetDeliveryOptions",
            params: vec![
                field("ConfigurationSetName", "guarded-set"),
                field("DeliveryOptions.TlsPolicy", "require"),
            ],
            message: one_error(&enum_clause("deliveryOptions.tlsPolicy", TLS_POLICY_LISTED)),
        },
        Row {
            case: "SetIdentityMailFromDomain BehaviorOnMXFailure, another two-valued enum \
                   declared in the reverse of the stated order",
            action: "SetIdentityMailFromDomain",
            params: vec![
                field("Identity", "example.com"),
                field("MailFromDomain", "mail.example.com"),
                field("BehaviorOnMXFailure", "Bogus"),
            ],
            message: one_error(&enum_clause(
                "behaviorOnMXFailure",
                BEHAVIOR_ON_MX_FAILURE_LISTED,
            )),
        },
        Row {
            case: "CreateReceiptFilter Policy, an enum two structures deep",
            action: "CreateReceiptFilter",
            params: vec![
                field("Filter.Name", "block-a-host"),
                field("Filter.IpFilter.Cidr", "10.0.0.1/32"),
                field("Filter.IpFilter.Policy", "Deny"),
            ],
            message: one_error(&enum_clause(
                "filter.ipFilter.policy",
                RECEIPT_FILTER_POLICY_LISTED,
            )),
        },
        Row {
            case: "CreateReceiptRule LambdaAction InvocationType, an enum two structures and \
                   a list deep",
            action: "CreateReceiptRule",
            params: vec![
                field("RuleSetName", "inbound-set"),
                field("Rule.Name", "hand-to-a-function"),
                field(
                    "Rule.Actions.member.1.LambdaAction.FunctionArn",
                    "arn:aws:lambda:us-east-1:123456789012:function:inbound",
                ),
                field(
                    "Rule.Actions.member.1.LambdaAction.InvocationType",
                    "Synchronous",
                ),
            ],
            message: one_error(&enum_clause(
                "rule.actions.1.member.lambdaAction.invocationType",
                INVOCATION_TYPE_LISTED,
            )),
        },
        Row {
            case: "UpdateConfigurationSetEventDestination DimensionValueSource, an enum \
                   nested in a structure inside a list, which keeps the indexed path",
            action: "UpdateConfigurationSetEventDestination",
            params: vec![
                field("ConfigurationSetName", "guarded-set"),
                field("EventDestination.Name", "to-cloudwatch"),
                field("EventDestination.Enabled", "true"),
                field("EventDestination.MatchingEventTypes.member.1", "send"),
                field(
                    "EventDestination.CloudWatchDestination.DimensionConfigurations.member.1.\
                     DimensionName",
                    "campaign",
                ),
                field(
                    "EventDestination.CloudWatchDestination.DimensionConfigurations.member.1.\
                     DimensionValueSource",
                    "notASource",
                ),
                field(
                    "EventDestination.CloudWatchDestination.DimensionConfigurations.member.1.\
                     DefaultDimensionValue",
                    "none",
                ),
            ],
            message: one_error(&enum_clause(
                "eventDestination.cloudWatchDestination.dimensionConfigurations.1.member.\
                 dimensionValueSource",
                DIMENSION_VALUE_SOURCE_LISTED,
            )),
        },
    ])
    .await;
}

#[tokio::test]
async fn a_length_refusal_states_the_bound_and_no_value() {
    // The bounded input members this model declares: `PolicyName` is `@length` 1..64 and
    // `Policy` `@length` 1.. (`smithy_query(query="operation",operation="PutIdentityPolicy"`
    // and `="DeleteIdentityPolicy"`), and `TemplateData` is `@length` 0..262144, carried by
    // `SendTemplatedEmail$TemplateData` and by `BulkEmailDestination$ReplacementTemplateData`
    // inside `SendBulkTemplatedEmail$Destinations`
    // (`query="operation",operation="SendTemplatedEmail,SendBulkTemplatedEmail"`). The rows
    // differ along which bound was crossed, which operation and member carried the value, how
    // deep in the input it sits, and how large the rejected value is — a quarter-megabyte
    // document included, which is the case a clause must not reproduce.
    let too_long = "p".repeat(65);
    let past_the_template_ceiling = format!("{{\"pad\":\"{}\"}}", "p".repeat(262_135));
    assert_eq!(
        past_the_template_ceiling.chars().count(),
        262_145,
        "the template-data row's value is one character past the modelled ceiling"
    );
    assert_rows(vec![
        Row {
            case: "DeleteIdentityPolicy PolicyName one character past its maximum",
            action: "DeleteIdentityPolicy",
            params: vec![
                field("Identity", "example.com"),
                field("PolicyName", too_long.clone()),
            ],
            message: one_error(&bounded_clause(
                "policyName",
                "Member must have length less than or equal to 64",
            )),
        },
        Row {
            case: "DeleteIdentityPolicy PolicyName one character short of its minimum",
            action: "DeleteIdentityPolicy",
            params: vec![field("Identity", "example.com"), field("PolicyName", "")],
            message: one_error(&bounded_clause(
                "policyName",
                "Member must have length greater than or equal to 1",
            )),
        },
        Row {
            case: "SendTemplatedEmail TemplateData, a quarter-megabyte document one character \
                   past its maximum",
            action: "SendTemplatedEmail",
            params: vec![
                field("Source", "sender@example.com"),
                field("Destination.ToAddresses.member.1", "to@example.com"),
                field("Template", "greeting"),
                field("TemplateData", past_the_template_ceiling.clone()),
            ],
            message: one_error(&bounded_clause(
                "templateData",
                "Member must have length less than or equal to 262144",
            )),
        },
        Row {
            case: "SendBulkTemplatedEmail ReplacementTemplateData, the same document on a \
                   member nested in a structure inside a list",
            action: "SendBulkTemplatedEmail",
            params: vec![
                field("Source", "sender@example.com"),
                field("Template", "greeting"),
                field("DefaultTemplateData", "{}"),
                field(
                    "Destinations.member.1.Destination.ToAddresses.member.1",
                    "to@example.com",
                ),
                field(
                    "Destinations.member.1.ReplacementTemplateData",
                    past_the_template_ceiling.clone(),
                ),
            ],
            message: one_error(&bounded_clause(
                "destinations.1.member.replacementTemplateData",
                "Member must have length less than or equal to 262144",
            )),
        },
        Row {
            case: "PutIdentityPolicy PolicyName one character past its maximum",
            action: "PutIdentityPolicy",
            params: vec![
                field("Identity", "example.com"),
                field("PolicyName", too_long.clone()),
                field("Policy", "{\"Version\":\"2012-10-17\"}"),
            ],
            message: one_error(&bounded_clause(
                "policyName",
                "Member must have length less than or equal to 64",
            )),
        },
        Row {
            case: "PutIdentityPolicy PolicyName one character short of its minimum",
            action: "PutIdentityPolicy",
            params: vec![
                field("Identity", "example.com"),
                field("PolicyName", ""),
                field("Policy", "{\"Version\":\"2012-10-17\"}"),
            ],
            message: one_error(&bounded_clause(
                "policyName",
                "Member must have length greater than or equal to 1",
            )),
        },
        Row {
            case: "PutIdentityPolicy Policy one character short of its minimum",
            action: "PutIdentityPolicy",
            params: vec![
                field("Identity", "example.com"),
                field("PolicyName", "allow-send"),
                field("Policy", ""),
            ],
            message: one_error(&bounded_clause(
                "policy",
                "Member must have length greater than or equal to 1",
            )),
        },
    ])
    .await;
}

#[tokio::test]
async fn a_pattern_refusal_states_the_published_expression_and_no_value() {
    // `S3Action$IamRoleArn` is the one `@pattern` this model declares on an input member
    // (`smithy_query(query="shape",shape="S3Action")`), reached through a structure inside
    // a list — which keeps the indexed path the walk reported.
    let requirement =
        format!("Member must satisfy regular expression pattern: {IAM_ROLE_ARN_PATTERN_STATED}");
    assert_rows(vec![
        Row {
            case: "CreateReceiptRule whose S3Action names an IAM USER",
            action: "CreateReceiptRule",
            params: receipt_rule_with_role_arn("arn:aws:iam::000000000000:user/mail-writer"),
            message: one_error(&bounded_clause(
                "rule.actions.1.member.s3Action.iamRoleArn",
                &requirement,
            )),
        },
        Row {
            case: "CreateReceiptRule whose S3Action names a role of ANOTHER service's namespace",
            action: "CreateReceiptRule",
            params: receipt_rule_with_role_arn("arn:aws:sts::000000000000:role/mail-writer"),
            message: one_error(&bounded_clause(
                "rule.actions.1.member.s3Action.iamRoleArn",
                &requirement,
            )),
        },
        Row {
            case: "CreateReceiptRule whose S3Action names an ARN with no role path separator",
            action: "CreateReceiptRule",
            params: receipt_rule_with_role_arn("arn:aws:iam::000000000000:role-mail-writer"),
            message: one_error(&bounded_clause(
                "rule.actions.1.member.s3Action.iamRoleArn",
                &requirement,
            )),
        },
    ])
    .await;
}

#[tokio::test]
async fn a_list_elements_constraint_is_stated_at_the_list_member() {
    let too_long = "p".repeat(65);
    assert_rows(vec![
        Row {
            case: "GetIdentityPolicies with a PolicyNames element past the element's maximum",
            action: "GetIdentityPolicies",
            params: vec![
                field("Identity", "example.com"),
                field("PolicyNames.member.1", too_long.clone()),
            ],
            message: one_error(&bounded_clause("policyNames", POLICY_NAME_ELEMENT_SET)),
        },
        Row {
            case: "GetIdentityPolicies with an EMPTY PolicyNames element, the other bound of \
                   the same set",
            action: "GetIdentityPolicies",
            params: vec![
                field("Identity", "example.com"),
                field("PolicyNames.member.1", ""),
            ],
            message: one_error(&bounded_clause("policyNames", POLICY_NAME_ELEMENT_SET)),
        },
        Row {
            case: "GetIdentityPolicies with the SECOND element offending, after a good one",
            action: "GetIdentityPolicies",
            params: vec![
                field("Identity", "example.com"),
                field("PolicyNames.member.1", "allow-send"),
                field("PolicyNames.member.2", too_long.clone()),
            ],
            message: one_error(&bounded_clause("policyNames", POLICY_NAME_ELEMENT_SET)),
        },
        Row {
            case: "GetIdentityPolicies with TWO offending elements, which is still one error",
            action: "GetIdentityPolicies",
            params: vec![
                field("Identity", "example.com"),
                field("PolicyNames.member.1", too_long.clone()),
                field("PolicyNames.member.2", ""),
            ],
            message: one_error(&bounded_clause("policyNames", POLICY_NAME_ELEMENT_SET)),
        },
        Row {
            case: "DescribeConfigurationSet with an attribute name outside the element's enum",
            action: "DescribeConfigurationSet",
            params: vec![
                field("ConfigurationSetName", "guarded-set"),
                field("ConfigurationSetAttributeNames.member.1", "deliveryoptions"),
            ],
            message: one_error(&bounded_clause(
                "configurationSetAttributeNames",
                &format!(
                    "Member must satisfy constraint: [Member must satisfy enum value set: \
                     [{CONFIGURATION_SET_ATTRIBUTE_LISTED}]]"
                ),
            )),
        },
        Row {
            case: "DescribeConfigurationSet with TWO attribute names outside that enum",
            action: "DescribeConfigurationSet",
            params: vec![
                field("ConfigurationSetName", "guarded-set"),
                field("ConfigurationSetAttributeNames.member.1", "deliveryoptions"),
                field("ConfigurationSetAttributeNames.member.2", "nothing"),
            ],
            message: one_error(&bounded_clause(
                "configurationSetAttributeNames",
                &format!(
                    "Member must satisfy constraint: [Member must satisfy enum value set: \
                     [{CONFIGURATION_SET_ATTRIBUTE_LISTED}]]"
                ),
            )),
        },
    ])
    .await;
}

#[tokio::test]
async fn a_name_on_its_published_bound_is_accepted() {
    // The bounds themselves are inside the constraint, so the refusal above is about the
    // values PAST them and not about the bound: a name of exactly 64 characters, and one
    // of exactly 1, reach the handler — at a scalar member and at a list's element alike.
    let router = emulator();
    for (case, policy_name) in [
        ("a PolicyName of exactly 64 characters", "p".repeat(64)),
        ("a PolicyName of exactly 1 character", "p".to_string()),
    ] {
        let (status, body) = call(
            &router,
            "PutIdentityPolicy",
            &[
                field("Identity", "example.com"),
                field("PolicyName", policy_name.clone()),
                field("Policy", "{\"Version\":\"2012-10-17\",\"Statement\":[]}"),
            ],
        )
        .await;
        let code = element(&body, "Code").unwrap_or_default();
        assert_ne!(
            code, VALIDATION_ERROR,
            "case {case:?}: a value ON the bound must reach the handler, got {status} with {body}"
        );
        let (status, body) = call(
            &router,
            "GetIdentityPolicies",
            &[
                field("Identity", "example.com"),
                field("PolicyNames.member.1", policy_name),
            ],
        )
        .await;
        let code = element(&body, "Code").unwrap_or_default();
        assert_ne!(
            code, VALIDATION_ERROR,
            "case {case:?} as a list element: a value ON the bound must reach the handler, got \
             {status} with {body}"
        );
    }
}
