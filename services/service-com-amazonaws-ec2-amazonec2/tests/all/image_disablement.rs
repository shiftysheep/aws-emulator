// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `DisableImage` and `EnableImage`, driven over the wire the service
//! actually speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body carries
//! `Action=DisableImage`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test is that WHETHER AN AMI IS USABLE IS ONE STORED STATE OF THAT IMAGE, and
//! that losing it takes the image's sharing with it: disabling "sets the AMI state to
//! `disabled` and removes all launch permissions from the AMI … if an AMI was public or
//! previously shared, it is made private" (`DisableImage`), so afterwards a read reports the
//! image `disabled`, private and shared with nobody, a report that did not ask for disabled
//! images leaves it out, and a launch from it is refused — "a disabled AMI can't be used for
//! instance launches"; re-enabling "marks the AMI as `available`" and nothing else — the
//! accounts, organizations and Organizational Units that lost access "do not regain access
//! automatically" (`EnableImage`). Only the AMI's owner may do either.
//!
//! So the rows below span what the image was SHARED WITH when the call ran rather than one
//! image: the kind of grantee (an account, the `all` group that makes an image public, an
//! organization, an organizational unit), the count, an image shared with nobody at all, and
//! the call repeated. The recorded case — a disable, then an enable, of one freshly registered
//! AMI — is one row.
//!
//! Every change is proved by reading it back through `DescribeImages` (the `imageState` and
//! `isPublic` members, and whether a plain inventory reports the image at all) and through
//! `DescribeImageAttribute`'s launch permissions, so the writer and the readers of one fact are
//! checked against each other.
//!
//! The images are seeded through the store's own writer
//! (`ComAmazonawsEc2Amazonec2State::insert_image`, what a register operation calls) and the
//! grants are made through `ModifyImageAttribute`, the operation that owns them — the same way
//! the launch-permission suites beside this one set an image up.

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec, IMAGE_STATE_PENDING};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message, unescaped};

/// The Region every call here is signed for.
const REGION: &str = "eu-west-1";

/// The `ImageState` member an AMI its owner has disabled stands in
/// (`smithy_query(query="shape",shape="ImageState")`).
const DISABLED: &str = "disabled";

/// The `ImageState` member a usable AMI stands in.
const AVAILABLE: &str = "available";

/// The one attribute a launch-permission read asks for
/// (`smithy_query(query="shape",shape="ImageAttributeName")`).
const LAUNCH_PERMISSION: &str = "launchPermission";

/// An account that is not the one this emulator serves, so an image of its own is another
/// account's.
const PARTNER_ACCOUNT: &str = "210987654321";

/// An account a launch permission is granted to before the disable.
const GRANTEE_ACCOUNT: &str = "111122223333";

/// A second one, so a row can be shared with two accounts at once.
const OTHER_GRANTEE_ACCOUNT: &str = "444455556666";

/// "The Amazon Resource Name (ARN) of an organization" (`LaunchPermission$OrganizationArn`), in
/// the format AWS Organizations publishes.
const ORGANIZATION_ARN: &str = "arn:aws:organizations::123456789012:organization/o-a1b2c3d4e5";

/// "The Amazon Resource Name (ARN) of an organizational unit (OU)"
/// (`LaunchPermission$OrganizationalUnitArn`).
const ORGANIZATIONAL_UNIT_ARN: &str =
    "arn:aws:organizations::123456789012:ou/o-a1b2c3d4e5/ou-a1b2-f6g7h8i9";

/// A well-formed LONG-form AMI id, inside the shape EC2 issues ids in, that this store holds no
/// image under — an id the service reads and answers about the image it names.
const NEVER_ISSUED_IMAGE_ID: &str = "ami-0123456789abcdef0";

/// A LONG-form value OUTSIDE the shape EC2 issues ids in — the `ami-1234567890abcdef0` the shape
/// documentation examples reach for — which is no AMI id at all.
const UNISSUED_SHAPE_IMAGE_ID: &str = "ami-1234567890abcdef0";

/// A SHORT-form AMI id this store holds no image under: the retired form carries no identifier
/// to decode, so the service reads it as an AMI id and answers about the image it names.
const SHORT_FORM_IMAGE_ID: &str = "ami-12345678";

/// The all-zero placeholder a hand-written probe reaches for, which is no id EC2 ever issued.
const PLACEHOLDER_IMAGE_ID: &str = "ami-00000000000000000";

/// A value that is no AMI id at all.
const MALFORMED_IMAGE_ID: &str = "not-an-ami";

/// The HTTP status EC2 answers a `DryRun` request with: 412, carrying `DryRunOperation`.
const DRY_RUN_STATUS: u16 = 412;

/// The grantee members a launch-permission read reports, in the order the attribute reports
/// them (`smithy_query(query="shape",shape="LaunchPermission")`).
const GRANTEE_MEMBERS: [&str; 4] = [
    "group",
    "userId",
    "organizationArn",
    "organizationalUnitArn",
];

/// One `(key, value)` request parameter.
fn p(key: &str, value: &str) -> (String, String) {
    (key.to_string(), value.to_string())
}

/// One `DisableImage` call, as its HTTP status and XML body.
async fn disable(
    router: &MultiServiceRouter,
    image_id: &str,
    extra: &[(String, String)],
) -> (u16, String) {
    let mut body = vec![p("ImageId", image_id)];
    body.extend_from_slice(extra);
    call(router, REGION, "DisableImage", &body).await
}

/// One `EnableImage` call, as its HTTP status and XML body.
async fn enable(
    router: &MultiServiceRouter,
    image_id: &str,
    extra: &[(String, String)],
) -> (u16, String) {
    let mut body = vec![p("ImageId", image_id)];
    body.extend_from_slice(extra);
    call(router, REGION, "EnableImage", &body).await
}

/// Assert that a call answered `<return>true</return>` under HTTP 200.
fn assert_returned_true(case: &str, status: u16, body: &str) {
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    assert_eq!(
        element(body, "return").as_deref(),
        Some("true"),
        "case {case:?}: expected the request to report success, got {body}"
    );
}

/// One `ModifyImageAttribute` call — how a row gets the image into the state the call acts on.
async fn modify(router: &MultiServiceRouter, case: &str, image_id: &str, params: &[(String, String)]) {
    let mut body = vec![p("ImageId", image_id)];
    body.extend_from_slice(params);
    let (status, response) = call(router, REGION, "ModifyImageAttribute", &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the setup call {params:?} must succeed, got {status} with body {response}"
    );
}

/// Store one AMI of the calling account, PRIVATE and shared with nobody, and answer its id.
fn insert_own_image(engine: &engine::InMemoryEngine, name: &str) -> String {
    engine.state::<Ec2State>().lock().insert_image(ImageSpec {
        name: name.to_string(),
        description: "The account's own image".to_string(),
        ..ImageSpec::default()
    })
}

/// The body `DescribeImages` answers for ONE named image — an id a request NAMES is reported
/// whatever state it stands in, which is how a disabled image is read back at all.
async fn described(router: &MultiServiceRouter, case: &str, image_id: &str) -> String {
    let (status, body) = call(router, REGION, "DescribeImages", &[p("ImageId.1", image_id)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeImages for {image_id} must succeed, got {status} with body {body}"
    );
    body
}

/// The `imageState` and `isPublic` `DescribeImages` reports for one image.
async fn described_state_and_public(
    router: &MultiServiceRouter,
    case: &str,
    image_id: &str,
) -> (String, String) {
    let body = described(router, case, image_id).await;
    (
        element(&body, "imageState").unwrap_or_default(),
        element(&body, "isPublic").unwrap_or_default(),
    )
}

/// Every grantee the launch-permission read reports for `image_id`, as `(member, text)` pairs
/// grouped by grantee kind in the order the attribute reports them.
async fn reported_permissions(
    router: &MultiServiceRouter,
    case: &str,
    image_id: &str,
) -> Vec<(String, String)> {
    let (status, body) = call(
        router,
        REGION,
        "DescribeImageAttribute",
        &[p("ImageId", image_id), p("Attribute", LAUNCH_PERMISSION)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: reading the launch permissions back must succeed, got {status} with body \
         {body}"
    );
    GRANTEE_MEMBERS
        .iter()
        .flat_map(|member| {
            elements(&body, member)
                .into_iter()
                .map(move |text| ((*member).to_string(), text))
        })
        .collect()
}

/// The AMI ids a plain inventory reports — the set a disabled image is left out of — or, with
/// `include_disabled`, the one it is reported in.
async fn inventory(router: &MultiServiceRouter, case: &str, include_disabled: bool) -> Vec<String> {
    let params = if include_disabled {
        vec![p("IncludeDisabled", "true")]
    } else {
        Vec::new()
    };
    let (status, body) = call(router, REGION, "DescribeImages", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeImages must succeed, got {status} with body {body}"
    );
    elements(&body, "imageId")
}

/// `(member, text)` pairs owned, for comparing against what a read reported.
fn owned_pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(member, text)| ((*member).to_string(), (*text).to_string()))
        .collect()
}

/// One row of the disablement table: what the image was shared with before the call.
struct Row {
    /// What this row is a case of, named in every assertion of it.
    case: &'static str,
    /// The `ModifyImageAttribute` calls that put the image into the state the disable acts on.
    setup: Vec<Vec<(String, String)>>,
    /// The grantees the attribute must report BEFORE the disable, so each row proves it started
    /// from the state it claims to.
    before: Vec<(&'static str, &'static str)>,
    /// What `Image$Public` must report before it.
    public_before: &'static str,
    /// How many times the disable is called — more than once where the row is about idempotence.
    disables: usize,
}

/// The rows every disablement case is run over: what the image was shared with, spanning the
/// grantee kinds, the counts and the repeated call.
fn rows() -> Vec<Row> {
    let share_publicly = vec![
        p("Attribute", LAUNCH_PERMISSION),
        p("OperationType", "add"),
        p("UserGroup.1", "all"),
    ];
    vec![
        Row {
            case: "an image shared with nobody",
            setup: Vec::new(),
            before: Vec::new(),
            public_before: "false",
            disables: 1,
        },
        Row {
            case: "one account grant",
            setup: vec![vec![p("LaunchPermission.Add.1.UserId", GRANTEE_ACCOUNT)]],
            before: vec![("userId", GRANTEE_ACCOUNT)],
            public_before: "false",
            disables: 1,
        },
        Row {
            case: "two account grants",
            setup: vec![vec![
                p("LaunchPermission.Add.1.UserId", GRANTEE_ACCOUNT),
                p("LaunchPermission.Add.2.UserId", OTHER_GRANTEE_ACCOUNT),
            ]],
            before: vec![
                ("userId", GRANTEE_ACCOUNT),
                ("userId", OTHER_GRANTEE_ACCOUNT),
            ],
            public_before: "false",
            disables: 1,
        },
        Row {
            case: "a public image, which the all group is what makes it",
            setup: vec![share_publicly.clone()],
            before: vec![("group", "all")],
            public_before: "true",
            disables: 1,
        },
        Row {
            case: "the group beside an account, an organization and an organizational unit",
            setup: vec![
                share_publicly.clone(),
                vec![
                    p("LaunchPermission.Add.1.UserId", GRANTEE_ACCOUNT),
                    p("LaunchPermission.Add.2.OrganizationArn", ORGANIZATION_ARN),
                    p(
                        "LaunchPermission.Add.3.OrganizationalUnitArn",
                        ORGANIZATIONAL_UNIT_ARN,
                    ),
                ],
            ],
            before: vec![
                ("group", "all"),
                ("userId", GRANTEE_ACCOUNT),
                ("organizationArn", ORGANIZATION_ARN),
                ("organizationalUnitArn", ORGANIZATIONAL_UNIT_ARN),
            ],
            public_before: "true",
            disables: 1,
        },
        Row {
            case: "a disable repeated, which has nothing left to drop",
            setup: vec![
                share_publicly,
                vec![p("LaunchPermission.Add.1.UserId", GRANTEE_ACCOUNT)],
            ],
            before: vec![("group", "all"), ("userId", GRANTEE_ACCOUNT)],
            public_before: "true",
            disables: 2,
        },
    ]
}

/// Seed one row's image and bring it into the state its call acts on, answering its id.
async fn image_for(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    row: &Row,
    name: &str,
) -> String {
    let image_id = insert_own_image(engine, name);
    for setup in &row.setup {
        modify(router, row.case, &image_id, setup).await;
    }
    let reported = reported_permissions(router, row.case, &image_id).await;
    assert_eq!(
        reported,
        owned_pairs(&row.before),
        "case {:?}: the image must start from the grants the row names, got {reported:?}",
        row.case
    );
    let (state, public) = described_state_and_public(router, row.case, &image_id).await;
    assert_eq!(
        (state.as_str(), public.as_str()),
        (AVAILABLE, row.public_before),
        "case {:?}: the image must start available with isPublic {}, got {state:?}/{public:?}",
        row.case,
        row.public_before
    );
    image_id
}

// ---------------------------------------------------------------------------
// Disabling writes the state and drops every launch permission
// ---------------------------------------------------------------------------

/// Rule: the call leaves the AMI `disabled`, private and shared with nobody, whatever it was
/// shared with before — and a plain inventory stops reporting it while one that asks for
/// disabled images still does.
#[tokio::test]
async fn disabling_an_image_writes_the_state_and_drops_every_launch_permission() {
    let (router, engine) = super::ec2_query::emulator();

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        // Each row acts on its OWN image, so one row's disable cannot be read as another's.
        let image_id = image_for(&router, &engine, row, &format!("disable-image-{index}")).await;
        let listed_before = inventory(&router, case, false).await;
        assert!(
            listed_before.contains(&image_id),
            "case {case:?}: a plain inventory must report {image_id} before the disable, got \
             {listed_before:?}"
        );

        for attempt in 0..row.disables {
            let (status, body) = disable(&router, &image_id, &[]).await;
            assert_returned_true(&format!("{case} (call {attempt})"), status, &body);
        }

        let (state, public) = described_state_and_public(&router, case, &image_id).await;
        assert_eq!(
            state, DISABLED,
            "case {case:?}: expected the image to stand in {DISABLED}, got {state:?}"
        );
        assert_eq!(
            public, "false",
            "case {case:?}: a disabled image must be private, got isPublic {public:?}"
        );
        let remaining = reported_permissions(&router, case, &image_id).await;
        assert!(
            remaining.is_empty(),
            "case {case:?}: expected no launch permission to remain, got {remaining:?}"
        );

        let listed = inventory(&router, case, false).await;
        assert!(
            !listed.contains(&image_id),
            "case {case:?}: a plain inventory must leave the disabled {image_id} out, got \
             {listed:?}"
        );
        let listed_with_disabled = inventory(&router, case, true).await;
        assert!(
            listed_with_disabled.contains(&image_id),
            "case {case:?}: an inventory that asks for disabled images must report {image_id}, \
             got {listed_with_disabled:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Re-enabling gives the state back, and only the state
// ---------------------------------------------------------------------------

/// Rule: `EnableImage` marks the AMI `available` again — so a plain inventory reports it once
/// more — and gives back no access the disable took away, whatever the image had been shared
/// with. An AMI that is already available is left as it stands.
#[tokio::test]
async fn re_enabling_an_image_gives_back_the_state_but_not_the_grants() {
    let (router, engine) = super::ec2_query::emulator();

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let image_id = image_for(&router, &engine, row, &format!("enable-image-{index}")).await;
        let (status, body) = disable(&router, &image_id, &[]).await;
        assert_returned_true(case, status, &body);

        // Enabled as many times as the row disables, so the repeated row also covers an
        // `EnableImage` of an AMI that is already available.
        for attempt in 0..row.disables {
            let (status, body) = enable(&router, &image_id, &[]).await;
            assert_returned_true(&format!("{case} (call {attempt})"), status, &body);
        }

        let (state, public) = described_state_and_public(&router, case, &image_id).await;
        assert_eq!(
            state, AVAILABLE,
            "case {case:?}: expected the re-enabled image to stand in {AVAILABLE}, got {state:?}"
        );
        assert_eq!(
            public, "false",
            "case {case:?}: a re-enabled image regains no public access, got isPublic {public:?}"
        );
        let regained = reported_permissions(&router, case, &image_id).await;
        assert!(
            regained.is_empty(),
            "case {case:?}: no grantee regains access automatically, got {regained:?}"
        );
        let listed = inventory(&router, case, false).await;
        assert!(
            listed.contains(&image_id),
            "case {case:?}: a plain inventory must report the re-enabled {image_id}, got \
             {listed:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Which AMIs this account may change at all
// ---------------------------------------------------------------------------

/// Rule: `EnableImage` re-enables a DISABLED AMI, so an image standing in a state its own
/// lifecycle owes a move out of is refused for that state and left exactly where it is — nothing
/// carries a `pending` AMI to `available` early.
#[tokio::test]
async fn re_enabling_an_image_that_is_not_disabled_is_refused_for_its_state() {
    let (router, engine) = super::ec2_query::emulator();

    // An AMI the store holds as `pending`, the state a copy's image waits in until the clock
    // owes it `available` (`ImageState`'s `pending` member).
    let pending = engine.state::<Ec2State>().lock().insert_image(ImageSpec {
        name: "enable-image-pending".to_string(),
        description: "An image that is still being assembled".to_string(),
        state: IMAGE_STATE_PENDING.to_string(),
        ..ImageSpec::default()
    });

    let case = "an AMI that is still pending";
    let (status, body) = enable(&router, &pending, &[]).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "IncorrectState",
        "case {case:?}: expected IncorrectState, got {body}"
    );
    assert_eq!(
        unescaped(&error_message(&body)),
        format!("AMI '{pending}' is in the '{IMAGE_STATE_PENDING}' state."),
        "case {case:?}: expected the state sentence, got {body}"
    );
    let (state, _) = described_state_and_public(&router, case, &pending).await;
    assert_eq!(
        state, IMAGE_STATE_PENDING,
        "case {case:?}: a refused re-enable must leave the image where it stood, got {state:?}"
    );
}

/// Rule: only the AMI's owner may disable or re-enable it, so an id this account cannot change
/// is refused by BOTH ends with EC2's own code — a value that is no AMI id is malformed, an id
/// the account can see no image for does not exist, and an image it can see but does not own is
/// not one it is authorized for — and nothing moves.
#[tokio::test]
async fn an_image_this_account_cannot_change_is_refused_by_both_ends() {
    let (router, engine) = super::ec2_query::emulator();

    let partner_public = engine.state::<Ec2State>().lock().insert_image(ImageSpec {
        name: "partner-public-image".to_string(),
        public: true,
        owner_id: PARTNER_ACCOUNT.to_string(),
        ..ImageSpec::default()
    });
    // An AMI of this account that has been DEREGISTERED: an id this service really issued, which
    // is why it is read as an id and answered about the image that is no longer there.
    let deregistered = insert_own_image(&engine, "disable-image-deregistered");
    let (status, body) = call(
        &router,
        REGION,
        "DeregisterImage",
        &[p("ImageId", &deregistered)],
    )
    .await;
    assert_returned_true("an AMI this account deregistered", status, &body);

    // A published Amazon AMI: an image every account can see and none of them owns.
    let published = engine
        .state::<Ec2State>()
        .lock()
        .images
        .values()
        .find(|image| image.image_owner_alias.as_deref() == Some("amazon"))
        .and_then(|image| image.image_id.clone())
        .expect("the store publishes Amazon's own images");

    // Rows: each unusable id, with the code EC2 answers for it and the sentence that code
    // carries where the wording is fixed by the id the request sent.
    let cases: Vec<(&str, String, &str, Option<String>)> = vec![
        (
            "a value that is no AMI id",
            MALFORMED_IMAGE_ID.to_string(),
            "InvalidAMIID.Malformed",
            Some(format!("The image ID '{MALFORMED_IMAGE_ID}' is malformed")),
        ),
        (
            "a short-form id the account has no image under",
            SHORT_FORM_IMAGE_ID.to_string(),
            "InvalidAMIID.NotFound",
            Some(format!("Invalid ImageId: {SHORT_FORM_IMAGE_ID}")),
        ),
        (
            "the all-zero placeholder id",
            PLACEHOLDER_IMAGE_ID.to_string(),
            "InvalidAMIID.Malformed",
            Some(format!("The image ID '{PLACEHOLDER_IMAGE_ID}' is malformed")),
        ),
        (
            "a long-form value outside the shape EC2 issues ids in",
            UNISSUED_SHAPE_IMAGE_ID.to_string(),
            "InvalidAMIID.Malformed",
            Some(format!(
                "The image ID '{UNISSUED_SHAPE_IMAGE_ID}' is malformed"
            )),
        ),
        (
            "a long-form id the account has no image under",
            NEVER_ISSUED_IMAGE_ID.to_string(),
            "InvalidAMIID.NotFound",
            Some(format!("Invalid ImageId: {NEVER_ISSUED_IMAGE_ID}")),
        ),
        (
            "an AMI this account deregistered",
            deregistered.clone(),
            "InvalidAMIID.NotFound",
            Some(format!("Invalid ImageId: {deregistered}")),
        ),
        (
            "a public image of another account",
            partner_public.clone(),
            "AuthFailure",
            Some(format!("Not authorized for image:{partner_public}")),
        ),
        (
            "an image Amazon publishes",
            published.clone(),
            "AuthFailure",
            Some(format!("Not authorized for image:{published}")),
        ),
    ];

    for (case, image_id, expected_code, expected_message) in &cases {
        for operation in ["DisableImage", "EnableImage"] {
            let (status, body) = if operation == "DisableImage" {
                disable(&router, image_id, &[]).await
            } else {
                enable(&router, image_id, &[]).await
            };
            assert_eq!(
                status, 400,
                "case {case:?} on {operation}: expected HTTP 400, got {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                *expected_code,
                "case {case:?} on {operation}: expected the code {expected_code}, got {body}"
            );
            if let Some(expected) = expected_message {
                assert_eq!(
                    unescaped(&error_message(&body)),
                    *expected,
                    "case {case:?} on {operation}: expected the message {expected:?}, got {body}"
                );
            }
        }
    }

    // The images a refused call named are exactly as they were: available, and the partner's
    // one still public.
    for (case, image_id) in [
        ("a public image of another account", &partner_public),
        ("an image Amazon publishes", &published),
    ] {
        let (state, public) = described_state_and_public(&router, case, image_id).await;
        assert_eq!(
            (state.as_str(), public.as_str()),
            (AVAILABLE, "true"),
            "case {case:?}: a refused call must leave the image available and public, got \
             {state:?}/{public:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// A disabled AMI cannot be launched from
// ---------------------------------------------------------------------------

/// Rule: "a disabled AMI can't be used for instance launches" — a launch naming one is refused
/// as a resource that is no longer available, and the very same launch is served before the
/// disable and again once the AMI is re-enabled.
#[tokio::test]
async fn a_launch_from_a_disabled_image_is_refused_until_it_is_re_enabled() {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = insert_own_image(&engine, "disable-image-launch");
    let mut launch = vec![
        p("ImageId", &image_id),
        p("MinCount", "1"),
        p("MaxCount", "1"),
    ];
    launch.extend(
        super::ec2_query::launch_type_for_image(&router, REGION, "a launch", &image_id).await,
    );

    // Rows: the three states one AMI passes through, each with whether a launch from it runs.
    for (case, served) in [
        ("before the disable", true),
        ("while the AMI is disabled", false),
        ("after the AMI is re-enabled", true),
    ] {
        if case == "while the AMI is disabled" {
            let (status, body) = disable(&router, &image_id, &[]).await;
            assert_returned_true(case, status, &body);
        }
        if case == "after the AMI is re-enabled" {
            let (status, body) = enable(&router, &image_id, &[]).await;
            assert_returned_true(case, status, &body);
        }

        let (status, body) = call(&router, REGION, "RunInstances", &launch).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: a launch from a usable AMI must be served, got {status} with body \
                 {body}"
            );
            assert!(
                !elements(&body, "instanceId").is_empty(),
                "case {case:?}: a served launch mints an instance, got {body}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: a launch from a disabled AMI must be refused, got {status} with \
                 body {body}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidAMIID.Unavailable",
                "case {case:?}: expected InvalidAMIID.Unavailable, got {body}"
            );
            assert_eq!(
                unescaped(&error_message(&body)),
                format!("AMI '{image_id}' is disabled, and cannot be run"),
                "case {case:?}: expected the disabled-AMI sentence, got {body}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// A dry run asks the question and performs nothing
// ---------------------------------------------------------------------------

/// Rule: `DryRun` is answered `DryRunOperation` by both ends and changes nothing — the image
/// stands in the state it stood in, with the grants it held.
#[tokio::test]
async fn a_dry_run_answers_dry_run_operation_and_changes_nothing() {
    let (router, engine) = super::ec2_query::emulator();
    let dry_run = [p("DryRun", "true")];

    // Rows: both states a dry run can meet — an available, shared image and a disabled one.
    let available = insert_own_image(&engine, "disable-image-dry-run-available");
    modify(
        &router,
        "an available image",
        &available,
        &[p("LaunchPermission.Add.1.UserId", GRANTEE_ACCOUNT)],
    )
    .await;
    let disabled = insert_own_image(&engine, "disable-image-dry-run-disabled");
    let (status, body) = disable(&router, &disabled, &[]).await;
    assert_returned_true("a disabled image", status, &body);

    for (case, image_id, state, grants) in [
        (
            "an available image",
            &available,
            AVAILABLE,
            vec![("userId", GRANTEE_ACCOUNT)],
        ),
        ("a disabled image", &disabled, DISABLED, Vec::new()),
    ] {
        for operation in ["DisableImage", "EnableImage"] {
            let (status, body) = if operation == "DisableImage" {
                disable(&router, image_id, &dry_run).await
            } else {
                enable(&router, image_id, &dry_run).await
            };
            assert_eq!(
                status, DRY_RUN_STATUS,
                "case {case:?} on {operation}: expected HTTP {DRY_RUN_STATUS}, got {status} with \
                 body {body}"
            );
            assert_eq!(
                error_code(&body),
                "DryRunOperation",
                "case {case:?} on {operation}: expected DryRunOperation, got {body}"
            );
        }
        let (reported_state, _) = described_state_and_public(&router, case, image_id).await;
        assert_eq!(
            reported_state, state,
            "case {case:?}: a dry run must leave the state at {state}, got {reported_state:?}"
        );
        let reported = reported_permissions(&router, case, image_id).await;
        assert_eq!(
            reported,
            owned_pairs(&grants),
            "case {case:?}: a dry run must leave the launch permissions alone, got {reported:?}"
        );
    }
}
