// SPDX-License-Identifier: CC0-1.0

//! What an EC2 request ANSWERS the IAM decision about it with, beside the action it names:
//! the tags it asks to attach, the tags the resource it addresses holds, the Region it was
//! made in — and the ROLE it hands to the service.
//!
//! THE RULES UNDER TEST, each decided by this service's one authorization gate:
//!
//! 1. A request is decided in the condition context of the global keys it answers: one
//!    `aws:RequestTag/<key>` per tag it asks to attach and one `aws:TagKeys` value per tag key
//!    it names ("the tag key-value pair that was passed in the request", AWS General Reference,
//!    *Global condition context keys*), one `aws:ResourceTag/<key>` per tag the resource the
//!    decision is taken ON holds, and `aws:RequestedRegion` for the Region the call was made
//!    in. So a grant written over any of them is decided against the values the request and the
//!    account's own state really carry, rather than left undecided and granting nothing. A
//!    request that asks to tag what it CREATES is decided on `ec2:CreateTags` for those
//!    resources too: "if tags are specified in the resource-creating action, users must also
//!    have permissions to use the `ec2:CreateTags` action" (Amazon EC2 User Guide, *Grant
//!    permission to tag resources during creation*).
//! 2. A request that hands an IAM instance profile to the service hands over the role that
//!    profile carries, so the caller must hold `iam:PassRole` on THAT role ("to pass a role
//!    and its permissions to an AWS service, a user must have permissions to pass the role to
//!    the service", IAM): without it the request is refused `UnauthorizedOperation` naming
//!    `iam:PassRole` and the role's ARN, and nothing is launched or attached.
//! 3. `DryRun` is answered on the authorization decision: "if you have the required
//!    permissions, the error response is `DryRunOperation`. Otherwise, it is
//!    `UnauthorizedOperation`" (the `DryRun` member's own documentation), so a probe the
//!    policies in force refuse answers the refusal rather than the probe's success.
//! 4. An attach of an instance profile this account's IAM records hold none of is refused HTTP
//!    400 `InvalidParameterValue` for that member, and the association the instance already
//!    holds is kept.
//! 5. The ARN a decision is taken against is the one the resource type's published template
//!    spells ("Resource types defined by Amazon EC2", IAM Service Authorization Reference), so
//!    a grant or a deny written over an image or a snapshot — whose templates leave the account
//!    section empty — is matched against the ARN AWS publishes for it.
//!
//! Every row drives the emulator over the wire EC2 speaks (`ec2Query`), with the roles, the
//! policies, the instance profiles and the session held by the IAM and STS services mounted on
//! the SAME engine, so the documents under test are the ones `iam:PutRolePolicy` stored and the
//! principal a refusal blames is the one `sts:AssumeRole` minted. No row is the specification:
//! each is one input along the rule.

use smithy_server_runtime::MultiServiceRouter;

use super::account_wide_read_authorization::{
    account, ec2_as, element, emulator, iam_call, session_of, ACCOUNT_KEY_ID, REGION,
};
use super::ec2_query::{elements, error_code, error_message, tag_specification, tagging};

/// EC2's error code for a caller the policies in force do not permit.
const UNAUTHORIZED_OPERATION: &str = "UnauthorizedOperation";

/// EC2's error code for a `DryRun` whose caller DOES hold what the request asks for, and the
/// sentence it carries.
const DRY_RUN_OPERATION: &str = "DryRunOperation";
const DRY_RUN_MESSAGE: &str = "Request would have succeeded, but DryRun flag is set.";

/// EC2's error code for a request naming a value it cannot use.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The IAM action the caller of a request that passes a role must hold.
const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// A Region that is not the one the rows are signed for, so a clause over the Region the call
/// was made in can be shown to be decided rather than assumed.
const ANOTHER_REGION: &str = "eu-central-1";

/// An image of the account a launch can name, read back over the wire rather than written here.
async fn image_id(router: &MultiServiceRouter) -> String {
    let (status, images) = ec2_as(router, ACCOUNT_KEY_ID, "DescribeImages", &[]).await;
    assert_eq!(
        status, 200,
        "the published images must be readable, got {status} {images}"
    );
    elements(&images, "imageId")
        .into_iter()
        .next()
        .expect("a fresh account publishes at least one image")
}

/// Launch one instance of the account, tagged `tags`, and answer its id.
async fn instance_with_tags(
    router: &MultiServiceRouter,
    case: &str,
    image: &str,
    tags: &[(&str, &str)],
) -> String {
    let mut params: Vec<(String, String)> = vec![
        ("ImageId".to_string(), image.to_string()),
        ("MinCount".to_string(), "1".to_string()),
        ("MaxCount".to_string(), "1".to_string()),
    ];
    params.extend(tag_specification("instance", tags));
    let borrowed: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let (status, launched) = ec2_as(router, ACCOUNT_KEY_ID, "RunInstances", &borrowed).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture instance must launch, got {status} {launched}"
    );
    element(case, &launched, "instanceId")
}

/// A VPC of the account, which the tagging rows address.
async fn vpc_id(router: &MultiServiceRouter, case: &str, cidr: &str) -> String {
    let (status, created) =
        ec2_as(router, ACCOUNT_KEY_ID, "CreateVpc", &[("CidrBlock", cidr)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture VPC must be created, got {status} {created}"
    );
    element(case, &created, "vpcId")
}

/// A one-statement document allowing `action` over every resource under `condition`, written as
/// the `Condition` element's own JSON.
fn allow_under(action: &str, condition: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Action\":\"{action}\",\"Resource\":\"*\",\"Condition\":{condition}}}]}}"
    )
}

/// The same for TWO actions under one clause: the action a request names and the tagging of what
/// it creates, which a tag-on-create is decided on together.
fn allow_two_under(action: &str, second: &str, condition: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Action\":[\"{action}\",\"{second}\"],\"Resource\":\"*\",\
         \"Condition\":{condition}}}]}}"
    )
}

/// One row of the tables below: the case, the session it is driven as, the operation it calls,
/// the parameters that call carries, and what it must answer.
type CallRow<'a> = (
    &'static str,
    &'a str,
    &'static str,
    Vec<(String, String)>,
    Expect,
);

/// What one row expects its call to answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// HTTP 200: the documents in force admit what the request carries.
    Served,
    /// HTTP 403 `UnauthorizedOperation`: nothing in force allows the request as it stands.
    Denied,
    /// HTTP 412 `DryRunOperation`: the caller holds the action, and the probe stops there.
    Probed,
}

/// Drive one call as the session `akid` speaks for and assert what it answered.
async fn assert_answer(
    router: &MultiServiceRouter,
    case: &str,
    akid: &str,
    action: &str,
    params: &[(&str, &str)],
    expect: Expect,
) -> String {
    let (status, body) = ec2_as(router, akid, action, params).await;
    match expect {
        Expect::Served => assert_eq!(
            status, 200,
            "case {case:?}: the call must be served, got {status} {body}"
        ),
        Expect::Denied => assert_eq!(
            (status, error_code(&body).as_str()),
            (403, UNAUTHORIZED_OPERATION),
            "case {case:?}: the call must be refused as unauthorized, got {status} {body}"
        ),
        Expect::Probed => assert_eq!(
            (status, error_code(&body).as_str(), error_message(&body).as_str()),
            (412, DRY_RUN_OPERATION, DRY_RUN_MESSAGE),
            "case {case:?}: the probe must answer its own verdict, got {status} {body}"
        ),
    }
    body
}

/// RULE 1: a grant conditioned on the tags a request asks to ATTACH is decided on those tags —
/// the values under `aws:RequestTag/<key>` and the keys under `aws:TagKeys` — so a request
/// carrying what the clause admits is served and one carrying anything else is refused.
///
/// The rows span what the rule generalises over: which key family the clause is written over
/// (one tag's value, the set of keys), the operation that carries the tags (a tagging call, a
/// create that tags what it makes), the number of tags, and a request carrying none at all.
#[tokio::test]
async fn a_grant_is_decided_on_the_tags_the_request_asks_to_attach() {
    let router = emulator();
    let case = "the VPC the tagging rows address";
    let vpc = vpc_id(&router, case, "10.41.0.0/16").await;

    // A grant admitting only the tag value the clause names.
    let (by_value, _) = session_of(
        &router,
        "a grant conditioned on one tag's value",
        "request-tag-by-value",
        &[(
            "inline",
            allow_under(
                "ec2:CreateTags",
                r#"{"StringEquals":{"aws:RequestTag/team":"blue"}}"#,
            ),
        )],
        &[],
    )
    .await;
    // A grant admitting only requests whose tag KEYS are the ones the clause names.
    let (by_keys, _) = session_of(
        &router,
        "a grant conditioned on the set of tag keys",
        "request-tag-by-keys",
        &[(
            "inline",
            allow_under(
                "ec2:CreateTags",
                r#"{"ForAllValues:StringEquals":{"aws:TagKeys":["team"]}}"#,
            ),
        )],
        &[],
    )
    .await;
    // The same clause over a create that tags what it makes, rather than over a tagging call:
    // a tag-on-create is decided on the creating action AND on the tagging of what it creates,
    // so the document carries both.
    let (on_create, _) = session_of(
        &router,
        "a grant over a create that tags what it makes",
        "request-tag-on-create",
        &[(
            "inline",
            allow_two_under(
                "ec2:RunInstances",
                "ec2:CreateTags",
                r#"{"StringEqualsIfExists":{"aws:RequestTag/team":"blue"}}"#,
            ),
        )],
        &[],
    )
    .await;
    // The same caller WITHOUT the permission to tag what it creates: the launch itself is
    // allowed over every resource.
    let (untagged_only, _) = session_of(
        &router,
        "a caller that may launch but may not tag what it makes",
        "request-tag-no-create-tags",
        &[(
            "inline",
            super::account_wide_read_authorization::statement("Allow", "ec2:RunInstances", "*"),
        )],
        &[],
    )
    .await;
    let image = image_id(&router).await;

    // (case, the session, the call, the parameters, what it must answer)
    let rows: Vec<CallRow<'_>> = vec![
        (
            "the tag value the clause admits",
            by_value.as_str(),
            "CreateTags",
            tagging(&vpc, &[("team", "blue")]),
            Expect::Served,
        ),
        (
            "another value under the same key",
            by_value.as_str(),
            "CreateTags",
            tagging(&vpc, &[("team", "red")]),
            Expect::Denied,
        ),
        (
            "the admitted value beside a key the clause says nothing about",
            by_value.as_str(),
            "CreateTags",
            tagging(&vpc, &[("team", "blue"), ("owner", "platform")]),
            Expect::Served,
        ),
        (
            "no tag at all, so the key carries no value to admit",
            by_value.as_str(),
            "CreateTags",
            vec![("ResourceId.1".to_string(), vpc.clone())],
            Expect::Denied,
        ),
        (
            "only the tag key the clause admits",
            by_keys.as_str(),
            "CreateTags",
            tagging(&vpc, &[("team", "red")]),
            Expect::Served,
        ),
        (
            "a second key outside the admitted set",
            by_keys.as_str(),
            "CreateTags",
            tagging(&vpc, &[("team", "red"), ("owner", "platform")]),
            Expect::Denied,
        ),
        (
            "a create tagging what it makes as the clause admits",
            on_create.as_str(),
            "RunInstances",
            tagged_launch(&image, &[("team", "blue")]),
            Expect::Served,
        ),
        (
            "the same create tagging it otherwise",
            on_create.as_str(),
            "RunInstances",
            tagged_launch(&image, &[("team", "red")]),
            Expect::Denied,
        ),
        (
            // "If tags are specified in the resource-creating action, users must also have
            // permissions to use the ec2:CreateTags action" (Amazon EC2 User Guide).
            "a create tagging what it makes by a caller that may not tag it",
            untagged_only.as_str(),
            "RunInstances",
            tagged_launch(&image, &[("team", "blue")]),
            Expect::Denied,
        ),
        (
            "the same create tagging nothing",
            untagged_only.as_str(),
            "RunInstances",
            tagged_launch(&image, &[]),
            Expect::Served,
        ),
    ];
    for (case, akid, action, params, expect) in rows {
        let borrowed: Vec<(&str, &str)> = params
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        assert_answer(&router, case, akid, action, &borrowed, expect).await;
    }
}

/// The fields of a launch of one instance tagged `tags` as it is made.
fn tagged_launch(image: &str, tags: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut params = vec![
        ("ImageId".to_string(), image.to_string()),
        ("MinCount".to_string(), "1".to_string()),
        ("MaxCount".to_string(), "1".to_string()),
    ];
    params.extend(tag_specification("instance", tags));
    params
}

/// RULE 1, for the two keys that are facts of the ACCOUNT's state and of the endpoint rather
/// than of the parameter list: a grant conditioned on the tags the addressed resource HOLDS is
/// decided on the tags that resource carries right now, and one conditioned on the Region the
/// call was made in is decided on the Region it was addressed to.
///
/// The rows span what those rules generalise over: the resource the decision is taken on (one
/// holding the admitted tag, one holding another value, one holding no tags), a tag written
/// AFTER the grant was stored, and the Region (the one the clause names, another).
#[tokio::test]
async fn a_grant_is_decided_on_the_resources_tags_and_the_region_called() {
    let router = emulator();
    let case = "the instances the resource-tag rows address";
    let image = image_id(&router).await;
    let admitted = instance_with_tags(&router, case, &image, &[("stage", "full")]).await;
    let other = instance_with_tags(&router, case, &image, &[("stage", "partial")]).await;
    let untagged = instance_with_tags(&router, case, &image, &[]).await;
    let tagged_later = instance_with_tags(&router, case, &image, &[]).await;

    let (by_resource_tag, _) = session_of(
        &router,
        "a grant conditioned on the addressed resource's tags",
        "resource-tag-scoped",
        &[(
            "inline",
            allow_under(
                "ec2:CreateTags",
                r#"{"StringEquals":{"aws:ResourceTag/stage":"full"}}"#,
            ),
        )],
        &[],
    )
    .await;

    // (case, the instance addressed, what the call must answer)
    let rows: &[(&str, &str, Expect)] = &[
        (
            "an instance holding the admitted tag",
            &admitted,
            Expect::Served,
        ),
        ("an instance holding another value", &other, Expect::Denied),
        (
            "an instance holding no tags at all",
            &untagged,
            Expect::Denied,
        ),
    ];
    for (case, instance, expect) in rows {
        let params = tagging(instance, &[("probe", "1")]);
        let borrowed: Vec<(&str, &str)> = params
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        assert_answer(
            &router,
            case,
            &by_resource_tag,
            "CreateTags",
            &borrowed,
            *expect,
        )
        .await;
    }

    // A tag written after the grant was stored decides the next request: the decision reads the
    // tags the resource carries at the instant of the call.
    let case = "an instance tagged after the grant was stored";
    let probe = tagging(&tagged_later, &[("probe", "1")]);
    let borrowed: Vec<(&str, &str)> = probe
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    assert_answer(
        &router,
        case,
        &by_resource_tag,
        "CreateTags",
        &borrowed,
        Expect::Denied,
    )
    .await;
    let (status, tagged) = ec2_as(
        &router,
        ACCOUNT_KEY_ID,
        "CreateTags",
        &[
            ("ResourceId.1", tagged_later.as_str()),
            ("Tag.1.Key", "stage"),
            ("Tag.1.Value", "full"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the tag must be written, got {status} {tagged}"
    );
    assert_answer(
        &router,
        case,
        &by_resource_tag,
        "CreateTags",
        &borrowed,
        Expect::Served,
    )
    .await;

    // The Region the call was made in, which every request answers.
    let (in_region, _) = session_of(
        &router,
        "a grant conditioned on the Region the call was made in",
        "requested-region-scoped",
        &[(
            "inline",
            allow_under(
                "ec2:DescribeVpcs",
                &format!("{{\"StringEquals\":{{\"aws:RequestedRegion\":\"{REGION}\"}}}}"),
            ),
        )],
        &[],
    )
    .await;
    assert_answer(
        &router,
        "the Region the clause names",
        &in_region,
        "DescribeVpcs",
        &[],
        Expect::Served,
    )
    .await;
    let (status, refused) = super::ec2_query::query_call_as(
        &router,
        ANOTHER_REGION,
        "ec2",
        super::ec2_query::API_VERSION,
        &in_region,
        "DescribeVpcs",
        &[],
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (403, UNAUTHORIZED_OPERATION),
        "case \"another Region\": the same read must be refused there, got {status} {refused}"
    );
}

/// RULE 3: a `DryRun` the policies in force refuse answers that refusal, not the probe's own
/// success — the flag asks whether the caller MAY perform the request.
///
/// The rows span what the rule generalises over: the operation probed (a launch request scoped
/// by the tags it asks for, a copy denied on the snapshot it would make), and the authorized
/// side of the same decision, which answers the probe.
#[tokio::test]
async fn a_dry_run_the_policies_refuse_answers_the_refusal() {
    let router = emulator();
    let image = image_id(&router).await;

    // A grant admitting a Spot request only where the tags it asks for carry the value the
    // clause names — a request carrying none satisfies it, there being nothing to compare. It
    // covers the tagging of what the request creates as well, which a tag-on-create is decided
    // on beside the creating action.
    let (tag_scoped, _) = session_of(
        &router,
        "a Spot grant conditioned on the tags the request asks for",
        "spot-tag-scoped",
        &[(
            "inline",
            allow_two_under(
                "ec2:RequestSpotInstances",
                "ec2:CreateTags",
                r#"{"StringEqualsIfExists":{"aws:RequestTag/team":"blue"}}"#,
            ),
        )],
        &[],
    )
    .await;
    // A caller allowed everything of this service EXCEPT the copy, on the snapshot resource the
    // copy would create — whose ARN carries an EMPTY account section, as that resource type's
    // published template spells it (`arn:${Partition}:ec2:${Region}::snapshot/${SnapshotId}`).
    let snapshots = format!("arn:aws:ec2:{REGION}::snapshot/*");
    let (copy_denied, _) = session_of(
        &router,
        "a caller denied the copy on the snapshot it would make",
        "copy-denied-on-snapshot",
        &[(
            "inline",
            format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[\
                 {{\"Effect\":\"Allow\",\"Action\":\"ec2:*\",\"Resource\":\"*\"}},\
                 {{\"Effect\":\"Deny\",\"Action\":\"ec2:CopyImage\",\
                 \"Resource\":\"{snapshots}\"}}]}}"
            ),
        )],
        &[],
    )
    .await;

    // (case, the session, the operation, the parameters, what the probe must answer)
    let rows: Vec<CallRow<'_>> = vec![
        (
            "a Spot dry run asking for a tag outside the clause",
            tag_scoped.as_str(),
            "RequestSpotInstances",
            vec![
                ("DryRun".to_string(), "true".to_string()),
                ("LaunchSpecification.ImageId".to_string(), image.clone()),
                (
                    "TagSpecification.1.ResourceType".to_string(),
                    "spot-instances-request".to_string(),
                ),
                ("TagSpecification.1.Tag.1.Key".to_string(), "team".to_string()),
                ("TagSpecification.1.Tag.1.Value".to_string(), "red".to_string()),
            ],
            Expect::Denied,
        ),
        (
            "the same dry run asking for the tag the clause admits",
            tag_scoped.as_str(),
            "RequestSpotInstances",
            vec![
                ("DryRun".to_string(), "true".to_string()),
                ("LaunchSpecification.ImageId".to_string(), image.clone()),
                (
                    "TagSpecification.1.ResourceType".to_string(),
                    "spot-instances-request".to_string(),
                ),
                ("TagSpecification.1.Tag.1.Key".to_string(), "team".to_string()),
                ("TagSpecification.1.Tag.1.Value".to_string(), "blue".to_string()),
            ],
            Expect::Probed,
        ),
        (
            "a copy dry run denied on the snapshot it would make",
            copy_denied.as_str(),
            "CopyImage",
            vec![
                ("DryRun".to_string(), "true".to_string()),
                ("Name".to_string(), "a-copy".to_string()),
                ("SourceImageId".to_string(), image.clone()),
                ("SourceRegion".to_string(), REGION.to_string()),
            ],
            Expect::Denied,
        ),
    ];
    for (case, akid, action, params, expect) in rows {
        let borrowed: Vec<(&str, &str)> = params
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        assert_answer(&router, case, akid, action, &borrowed, expect).await;
    }
}

/// Create the instance profile `profile` carrying a role of its own, and answer that role's ARN.
async fn profile_carrying_a_role(router: &MultiServiceRouter, case: &str, profile: &str) -> String {
    let role = format!("{profile}-role");
    let trust = "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
                 \"Principal\":{\"Service\":\"ec2.amazonaws.com\"},\
                 \"Action\":\"sts:AssumeRole\"}]}";
    let (status, created) = iam_call(
        router,
        "CreateRole",
        &[
            ("RoleName", role.as_str()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the instance's role must be created, got {status} {created}"
    );
    let role_arn = element(case, &created, "Arn");
    let (status, made) = iam_call(
        router,
        "CreateInstanceProfile",
        &[("InstanceProfileName", profile)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the instance profile must be created, got {status} {made}"
    );
    let (status, added) = iam_call(
        router,
        "AddRoleToInstanceProfile",
        &[("InstanceProfileName", profile), ("RoleName", role.as_str())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the role must be put in the profile, got {status} {added}"
    );
    role_arn
}

/// RULE 2: a request that hands an instance profile to the service is allowed only to a caller
/// that may pass the role behind it, and the refusal names `iam:PassRole` and that role.
///
/// The rows span what the rule generalises over: the operation passing the profile (a launch,
/// an attach to a running instance), the spelling of the profile (its name, its ARN), whether
/// the caller holds `iam:PassRole` on the role, and a request of the same caller that passes no
/// profile at all.
#[tokio::test]
async fn passing_an_instance_profile_needs_pass_role_on_its_role() {
    let router = emulator();
    let case = "the profile the launches pass";
    let image = image_id(&router).await;
    let profile = "launch-profile";
    let role_arn = profile_carrying_a_role(&router, case, profile).await;
    let profile_arn = format!("arn:aws:iam::{}:instance-profile/{profile}", account());

    // A caller allowed every action of this service and nothing of the identity service.
    let (no_pass_role, principal) = session_of(
        &router,
        "a caller that may launch but may pass no role",
        "launcher-without-pass-role",
        &[(
            "inline",
            super::account_wide_read_authorization::statement("Allow", "ec2:*", "*"),
        )],
        &[],
    )
    .await;
    // The same caller, plus the permission to pass exactly that role.
    let (with_pass_role, _) = session_of(
        &router,
        "a caller that may also pass the role",
        "launcher-with-pass-role",
        &[
            (
                "ec2",
                super::account_wide_read_authorization::statement("Allow", "ec2:*", "*"),
            ),
            (
                "pass",
                super::account_wide_read_authorization::statement(
                    "Allow",
                    PASS_ROLE_ACTION,
                    &role_arn,
                ),
            ),
        ],
        &[],
    )
    .await;

    // The launch that passes the profile is refused, and the refusal says what it was refused
    // for: the role it would have passed.
    let before = instance_ids(&router, case).await;
    let (status, refused) = ec2_as(
        &router,
        &no_pass_role,
        "RunInstances",
        &[
            ("ImageId", image.as_str()),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("IamInstanceProfile.Name", profile),
        ],
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (403, UNAUTHORIZED_OPERATION),
        "case \"a launch passing a role the caller may not pass\": expected the refusal, got \
         {status} {refused}"
    );
    let message = error_message(&refused);
    for named in [PASS_ROLE_ACTION, role_arn.as_str(), principal.as_str()] {
        assert!(
            message.contains(named),
            "case \"a launch passing a role the caller may not pass\": expected the refusal to \
             name {named:?}, got {message:?}"
        );
    }
    assert_eq!(
        instance_ids(&router, case).await,
        before,
        "case \"a launch passing a role the caller may not pass\": nothing may have been \
         launched"
    );

    // The same launch under a document that allows the role to be passed is served, and the
    // instance reads back running as that profile.
    let (status, launched) = ec2_as(
        &router,
        &with_pass_role,
        "RunInstances",
        &[
            ("ImageId", image.as_str()),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("IamInstanceProfile.Arn", profile_arn.as_str()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a launch by a caller that may pass the role\": expected the launch to be served, \
         got {status} {launched}"
    );
    let launched_id = element(
        "a launch by a caller that may pass the role",
        &launched,
        "instanceId",
    );
    let (status, described) = ec2_as(
        &router,
        ACCOUNT_KEY_ID,
        "DescribeInstances",
        &[("InstanceId.1", launched_id.as_str())],
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a launch by a caller that may pass the role\": the read back must be served, got \
         {status} {described}"
    );
    assert!(
        described.contains(&profile_arn),
        "case \"a launch by a caller that may pass the role\": expected the instance to run as \
         {profile_arn}, got {described}"
    );

    // A request of the same caller that passes NO profile is about the action alone.
    let (status, plain) = ec2_as(
        &router,
        &no_pass_role,
        "RunInstances",
        &[
            ("ImageId", image.as_str()),
            ("MinCount", "1"),
            ("MaxCount", "1"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a launch passing no role\": expected the launch to be served, got {status} {plain}"
    );
    let plain_id = element("a launch passing no role", &plain, "instanceId");

    // And the attach of a profile to a running instance is decided the same way, because it
    // passes the same role.
    let (status, refused) = ec2_as(
        &router,
        &no_pass_role,
        "AssociateIamInstanceProfile",
        &[
            ("InstanceId", plain_id.as_str()),
            ("IamInstanceProfile.Name", profile),
        ],
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (403, UNAUTHORIZED_OPERATION),
        "case \"an attach passing a role the caller may not pass\": expected the refusal, got \
         {status} {refused}"
    );
    let (status, associated) = ec2_as(
        &router,
        &with_pass_role,
        "AssociateIamInstanceProfile",
        &[
            ("InstanceId", plain_id.as_str()),
            ("IamInstanceProfile.Name", profile),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"an attach by a caller that may pass the role\": expected it to be served, got \
         {status} {associated}"
    );
}

/// Every instance id the account holds, read back over the wire.
async fn instance_ids(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, instances) = ec2_as(router, ACCOUNT_KEY_ID, "DescribeInstances", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the read back must be served, got {status} {instances}"
    );
    elements(&instances, "instanceId")
}

/// RULE 4: attaching an instance profile this account's IAM records hold none of is refused for
/// that member, and the association the instance already holds is kept.
///
/// The rows span what the rule generalises over: the call that attaches one (the first attach,
/// the replacement of an existing association) and the reference it carries (a name nothing
/// holds, the name of a profile the account really holds).
#[tokio::test]
async fn attaching_a_profile_the_account_does_not_hold_is_refused() {
    let router = emulator();
    let case = "the instance the attach rows address";
    let image = image_id(&router).await;
    let instance = instance_with_tags(&router, case, &image, &[]).await;
    let profile = "attach-profile";
    profile_carrying_a_role(&router, case, profile).await;
    let unheld = format!("{profile}-never");

    // The first attach of a profile nothing holds is refused, and the instance is left running
    // as no profile at all.
    let (status, refused) = ec2_as(
        &router,
        ACCOUNT_KEY_ID,
        "AssociateIamInstanceProfile",
        &[
            ("InstanceId", instance.as_str()),
            ("IamInstanceProfile.Name", unheld.as_str()),
        ],
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, INVALID_PARAMETER_VALUE),
        "case \"an attach naming a profile nothing holds\": expected the refusal, got {status} \
         {refused}"
    );
    let message = error_message(&refused);
    assert!(
        message.contains(&unheld) && message.contains("Invalid IAM Instance Profile name"),
        "case \"an attach naming a profile nothing holds\": expected the sentence to name the \
         value, got {message:?}"
    );
    assert!(
        associations(&router, case).await.is_empty(),
        "case \"an attach naming a profile nothing holds\": nothing may have been associated"
    );

    // The attach of a profile the account DOES hold is served …
    let (status, associated) = ec2_as(
        &router,
        ACCOUNT_KEY_ID,
        "AssociateIamInstanceProfile",
        &[
            ("InstanceId", instance.as_str()),
            ("IamInstanceProfile.Name", profile),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"an attach naming a profile the account holds\": expected it to be served, got \
         {status} {associated}"
    );
    let association_id = element(case, &associated, "associationId");
    let held = associations(&router, case).await;

    // … and a REPLACEMENT naming a profile nothing holds is refused the same way, leaving that
    // association exactly as it was.
    let (status, refused) = ec2_as(
        &router,
        ACCOUNT_KEY_ID,
        "ReplaceIamInstanceProfileAssociation",
        &[
            ("AssociationId", association_id.as_str()),
            ("IamInstanceProfile.Name", unheld.as_str()),
        ],
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, INVALID_PARAMETER_VALUE),
        "case \"a replacement naming a profile nothing holds\": expected the refusal, got \
         {status} {refused}"
    );
    assert_eq!(
        associations(&router, case).await,
        held,
        "case \"a replacement naming a profile nothing holds\": the association must be kept"
    );
}

/// The association ids the account holds, read back over the wire.
async fn associations(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, reported) = ec2_as(
        router,
        ACCOUNT_KEY_ID,
        "DescribeIamInstanceProfileAssociations",
        &[],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the associations must be readable, got {status} {reported}"
    );
    elements(&reported, "associationId")
}
