// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `ReplaceImageInstanceTypeSpecification`, driven over the wire the
//! service actually speaks — `ec2Query`, through the crate's shared [`super::ec2_query`]
//! harness.
//!
//! The rule under test is that AN AMI'S INSTANCE TYPE SPECIFICATION IS ONE STORED MEMBER OF
//! THAT IMAGE: the call writes the entries the request names onto the AMI, where every later
//! read reports them as `Image$InstanceTypeSpecification`, a call that omits the
//! specification takes that member away again, and a launch from the image is weighed against
//! what the member holds — "when you launch an instance using RunInstances, Amazon EC2
//! validates the requested instance type against the AMI's instance type specification"
//! (`ReplaceImageInstanceTypeSpecification`). What a request may ask for is bounded by what
//! the member publishes (1-24 characters per entry, the pattern it states, no consecutive
//! wildcards, no entry repeated within a list or across the two), and only the AMI's owner may
//! set one at all.
//!
//! Each table row is a distinct input along what the rule generalises over — which list is
//! set, how many entries, whether they are literals or wildcard patterns, which published
//! bound, which refusal — so the one specification a recorded client happened to send is a row
//! rather than the specification.

use ec2::ops::types::ProductCode;
use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, INSTANCE_TYPE_ENTRY_PATTERN, ImageSpec,
    MAX_INSTANCE_TYPE_ENTRY_CHARS, MIN_INSTANCE_TYPE_ENTRY_CHARS,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message};
use super::wire::{child, document, set_items};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// An account that is not the one this emulator serves, so an image of its own is another
/// account's.
const PARTNER_ACCOUNT: &str = "111122223333";

/// A well-formed long-form AMI id this store holds no image under.
const UNKNOWN_IMAGE_ID: &str = "ami-0123456789abcdef0";

/// A value that is no AMI id at all.
const MALFORMED_IMAGE_ID: &str = "not-an-ami";

/// The HTTP status EC2 answers a `DryRun` request with: 412, carrying `DryRunOperation`.
const DRY_RUN_STATUS: u16 = 412;

/// How many entries one list of a specification may carry: "maximum 100 entries"
/// (`InstanceTypeSpecificationRequest$SupportedInstanceTypes`, whose `@length` bounds it too).
const MAX_ENTRIES: usize = 100;

/// One `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// The emulator and the engine behind it, so a suite can seed the AMIs its rows name.
fn emulator() -> (MultiServiceRouter, std::sync::Arc<engine::InMemoryEngine>) {
    super::ec2_query::emulator()
}

/// Write one image into the store the way a register operation would, and answer its id.
fn seed_image(engine: &engine::InMemoryEngine, spec: ImageSpec) -> String {
    engine.state::<Ec2State>().lock().insert_image(spec)
}

/// A private x86_64 AMI of the calling account, named `name`.
fn own_image(name: &str) -> ImageSpec {
    ImageSpec {
        name: name.to_string(),
        description: "An image of the calling account".to_string(),
        ..ImageSpec::default()
    }
}

/// The request parameters one specification is sent as: the specification's own member, the
/// list's wire name and the entry's position counting from 1 — the form an AWS SDK puts an
/// `InstanceTypeSpecification` on the ec2Query wire in.
fn specification(supported: &[&str], unsupported: &[&str]) -> Vec<(String, String)> {
    let mut params = Vec::new();
    for (index, entry) in supported.iter().enumerate() {
        params.push(p(
            &format!(
                "InstanceTypeSpecification.SupportedInstanceType.{}",
                index + 1
            ),
            *entry,
        ));
    }
    for (index, entry) in unsupported.iter().enumerate() {
        params.push(p(
            &format!(
                "InstanceTypeSpecification.UnsupportedInstanceType.{}",
                index + 1
            ),
            *entry,
        ));
    }
    params
}

/// One `ReplaceImageInstanceTypeSpecification` call, as its HTTP status and XML body.
async fn replace(
    router: &MultiServiceRouter,
    image_id: &str,
    extra: &[(String, String)],
) -> (u16, String) {
    let mut params = vec![p("ImageId", image_id)];
    params.extend_from_slice(extra);
    call(
        router,
        REGION,
        "ReplaceImageInstanceTypeSpecification",
        &params,
    )
    .await
}

/// Assert that a successful call answered `<returnValue>true</returnValue>` — the member this
/// operation's result carries (`ReplaceImageInstanceTypeSpecificationResult$ReturnValue`).
fn assert_returned_true(case: &str, status: u16, body: &str) {
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    assert_eq!(
        element(body, "returnValue").as_deref(),
        Some("true"),
        "case {case:?}: expected the request to report success, got {body}"
    );
}

/// The `instanceTypeSpecification` `DescribeImages` reports for one image as its two entry
/// lists, or `None` when the image carries no specification at all.
///
/// Read back through the describe, so what is asserted is what a later caller sees rather than
/// what this crate's state happens to hold.
async fn described_specification(
    router: &MultiServiceRouter,
    case: &str,
    image_id: &str,
) -> Option<(Vec<String>, Vec<String>)> {
    let (status, body) = call(
        router,
        REGION,
        "DescribeImages",
        &[p("ImageId.1", image_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeImages for {image_id} must succeed, got {status} with body \
         {body}"
    );
    let reported = elements(&body, "imageId");
    assert_eq!(
        reported,
        vec![image_id.to_string()],
        "case {case:?}: expected a report of exactly {image_id}, got {reported:?}"
    );
    let parsed = document(case, &body);
    let specification = parsed
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "instanceTypeSpecification")?;
    let entries = |name: &str| -> Vec<String> {
        set_items(specification, name)
            .into_iter()
            .filter_map(|item| child(item, "instanceType"))
            .map(|node| node.text().unwrap_or_default().to_string())
            .collect()
    };
    Some((
        entries("supportedInstanceTypeSet"),
        entries("unsupportedInstanceTypeSet"),
    ))
}

/// One `RunInstances` of a single instance from `image_id` as `instance_type`.
async fn launch(
    router: &MultiServiceRouter,
    image_id: &str,
    instance_type: &str,
) -> (u16, String) {
    call(
        router,
        REGION,
        "RunInstances",
        &[
            p("ImageId", image_id),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p("InstanceType", instance_type),
        ],
    )
    .await
}

/// How many instances the account holds, so a row can assert that a refused launch created
/// none.
async fn held_instances(router: &MultiServiceRouter, case: &str) -> usize {
    let (status, body) = call(router, REGION, "DescribeInstances", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstances must succeed, got {status} with body {body}"
    );
    elements(&body, "instanceId").len()
}

// ---------------------------------------------------------------------------
// The specification is stored, and every later read reports it
// ---------------------------------------------------------------------------

/// One row of the stored-specification table: what the request sets, and what every later read
/// of the image must then report.
#[derive(Debug, Clone)]
struct StoredCase {
    label: &'static str,
    supported: Vec<String>,
    unsupported: Vec<String>,
}

/// Setting a specification stores exactly the entries the request named, and `DescribeImages`
/// reports them for the image afterwards — twice, because reading changes nothing.
#[tokio::test]
async fn the_stored_specification_is_what_every_later_read_reports() {
    let (router, engine) = emulator();

    // The published maximum of entries, each inside the published length bound and unique
    // across both lists, so the row sits ON the bound rather than near it.
    let many: Vec<String> = (0..MAX_ENTRIES).map(|index| format!("m5.e{index:04}")).collect();

    // Rows: which list is set, how many entries, and whether they are literals or wildcard
    // patterns — plus each published length bound.
    let cases = [
        StoredCase {
            label: "one supported instance type",
            supported: vec!["t3.micro".to_string()],
            unsupported: Vec::new(),
        },
        StoredCase {
            label: "a supported wildcard pattern",
            supported: vec!["t3.*".to_string()],
            unsupported: Vec::new(),
        },
        StoredCase {
            label: "only unsupported instance types",
            supported: Vec::new(),
            unsupported: vec!["t2.nano".to_string(), "m1.*".to_string()],
        },
        StoredCase {
            label: "both lists together",
            supported: vec!["m5.*".to_string(), "c5.large".to_string()],
            unsupported: vec!["m5.24xlarge".to_string()],
        },
        StoredCase {
            label: "an entry of the fewest characters the member admits",
            supported: vec!["a".repeat(MIN_INSTANCE_TYPE_ENTRY_CHARS)],
            unsupported: Vec::new(),
        },
        StoredCase {
            label: "an entry of the most characters the member admits",
            supported: vec!["z".repeat(MAX_INSTANCE_TYPE_ENTRY_CHARS)],
            unsupported: Vec::new(),
        },
        StoredCase {
            label: "the published maximum number of entries",
            supported: many,
            unsupported: Vec::new(),
        },
    ];

    for (index, case) in cases.iter().enumerate() {
        let image_id = seed_image(&engine, own_image(&format!("specification-row-{index}")));
        let supported: Vec<&str> = case.supported.iter().map(String::as_str).collect();
        let unsupported: Vec<&str> = case.unsupported.iter().map(String::as_str).collect();

        let (status, body) = replace(
            &router,
            &image_id,
            &specification(&supported, &unsupported),
        )
        .await;
        assert_returned_true(case.label, status, &body);

        let reported = described_specification(&router, case.label, &image_id).await;
        assert_eq!(
            reported,
            Some((case.supported.clone(), case.unsupported.clone())),
            "case {:?}: the image must report the entries the request set, got {reported:?}",
            case.label
        );

        // Reading the image again reports the same specification: the describe is a read.
        let read_again = described_specification(&router, case.label, &image_id).await;
        assert_eq!(
            read_again, reported,
            "case {:?}: a second read must report the same specification, got {read_again:?}",
            case.label
        );
    }
}

/// A later call REPLACES the specification the image carried, a call that names none takes it
/// away, and no other image moves with it.
#[tokio::test]
async fn a_later_call_replaces_the_specification_and_omitting_it_removes_it() {
    let (router, engine) = emulator();
    let changed = seed_image(&engine, own_image("specification-replaced"));
    let untouched = seed_image(&engine, own_image("specification-untouched"));

    // Rows: the successive specifications one AMI is given, ending with the removal — each
    // expectation being what the image must report after that call.
    let rows: Vec<(&str, Vec<&str>, Vec<&str>)> = vec![
        ("the first specification", vec!["t3.*"], vec![]),
        ("a wider supported list", vec!["t3.*", "t4g.*"], vec!["t3.nano"]),
        ("only an unsupported list", vec![], vec!["m5.*"]),
        ("the specification removed", vec![], vec![]),
    ];

    for (case, supported, unsupported) in rows {
        let (status, body) = replace(&router, &changed, &specification(&supported, &unsupported)).await;
        assert_returned_true(case, status, &body);

        let expected = if supported.is_empty() && unsupported.is_empty() {
            None
        } else {
            Some((
                supported.iter().map(|entry| entry.to_string()).collect(),
                unsupported.iter().map(|entry| entry.to_string()).collect(),
            ))
        };
        let reported = described_specification(&router, case, &changed).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: the latest call fixes the specification, got {reported:?}"
        );
        let other = described_specification(&router, case, &untouched).await;
        assert_eq!(
            other, None,
            "case {case:?}: an image nothing was asked about keeps no specification, got \
             {other:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// What a request may ask for
// ---------------------------------------------------------------------------

/// An entry outside what the member publishes is refused and NOTHING is stored: the length
/// bounds, the pattern, the consecutive-wildcard clause and uniqueness within and across the
/// two lists.
#[tokio::test]
async fn an_entry_outside_what_the_member_publishes_is_refused_and_stores_nothing() {
    let (router, engine) = emulator();

    // An entry one character past the published maximum.
    let too_long = "y".repeat(MAX_INSTANCE_TYPE_ENTRY_CHARS + 1);

    // Rows: (which rule is broken, the supported entries, the unsupported entries, the code
    // EC2 answers) — each spanning a different way an entry can fall outside the member's
    // form. EC2 answers its own `InvalidParameter` for every way one of these NAMES is not a
    // name, whichever half of the form the entry missed and whichever side of dispatch
    // measured it: the LENGTH half in a sentence of its own at either end of the bound, the
    // characters in the sentence that states the set, two wildcards in a row in the sentence
    // that states that clause, and a name the request already sent in the sentence that states
    // the uniqueness clause.
    let rows: Vec<(&str, Vec<&str>, Vec<&str>, &str)> = vec![
        (
            "an entry past the published length",
            vec![too_long.as_str()],
            vec![],
            "InvalidParameter",
        ),
        (
            "an entry with no characters at all",
            vec![""],
            vec![],
            "InvalidParameter",
        ),
        (
            "an entry carrying a space",
            vec!["t3 micro"],
            vec![],
            "InvalidParameter",
        ),
        (
            "an entry carrying a character outside the pattern",
            vec!["t3/micro"],
            vec![],
            "InvalidParameter",
        ),
        (
            "an entry carrying a question mark",
            vec!["t3.?icro"],
            vec![],
            "InvalidParameter",
        ),
        (
            "consecutive wildcards",
            vec!["t3.**"],
            vec![],
            "InvalidParameter",
        ),
        (
            "consecutive wildcards in the unsupported list",
            vec![],
            vec!["**"],
            "InvalidParameter",
        ),
        (
            "an entry repeated within one list",
            vec!["t3.micro", "t3.micro"],
            vec![],
            "InvalidParameter",
        ),
        (
            "an entry repeated across both lists",
            vec!["t3.*"],
            vec!["t3.*"],
            "InvalidParameter",
        ),
    ];

    for (index, (case, supported, unsupported, expected_code)) in rows.iter().enumerate() {
        let image_id = seed_image(&engine, own_image(&format!("specification-refused-{index}")));
        let (status, body) = replace(&router, &image_id, &specification(supported, unsupported)).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, *expected_code),
            "case {case:?}: an entry outside the member's form must be refused, got {status} \
             with body {body}"
        );
        let reported = described_specification(&router, case, &image_id).await;
        assert_eq!(
            reported, None,
            "case {case:?}: a refused request must store no specification, got {reported:?}"
        );
    }
}

/// The refusal of an entry outside the published set STATES THE RULE and echoes no part of the
/// request: neither the entry at fault nor the member it arrived under, so the sentence is the
/// same whichever list carried whichever value.
///
/// The sentence itself is asserted character for character by
/// [`super::instance_type_and_security_group_name_sentences`]; this row is the invariant that
/// goes with it — nothing of the request is reflected back.
#[tokio::test]
async fn the_pattern_refusal_states_the_rule_without_echoing_the_entry() {
    let (router, engine) = emulator();
    let image_id = seed_image(&engine, own_image("specification-pattern-sentence"));

    let (status, body) = replace(&router, &image_id, &specification(&["t3+micro"], &[])).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "InvalidParameter"),
        "an entry outside the pattern must be refused, got {status} with body {body}"
    );
    let message = error_message(&body);
    assert!(
        message.starts_with("The instance type name isn't valid."),
        "the refusal must state that the name is not valid, got {message:?}"
    );
    assert!(
        !message.contains("t3+micro") && !message.contains("upportedInstanceTypes"),
        "the refusal must echo neither the entry nor the member, got {message:?}"
    );
    assert!(
        !message.contains(INSTANCE_TYPE_ENTRY_PATTERN),
        "the refusal states the set in words rather than as the pattern, got {message:?}"
    );
}

// ---------------------------------------------------------------------------
// Which AMIs this account may give a specification at all
// ---------------------------------------------------------------------------

/// An image id this account cannot change is refused with EC2's own code: a value that is no
/// AMI id is malformed, an id the account can see no image for does not exist, and an image it
/// can see but does not own is not one it is authorized for.
#[tokio::test]
async fn an_image_this_account_cannot_change_is_refused() {
    let (router, engine) = emulator();

    let partner_public = seed_image(
        &engine,
        ImageSpec {
            name: "partner-public-image".to_string(),
            public: true,
            owner_id: PARTNER_ACCOUNT.to_string(),
            ..ImageSpec::default()
        },
    );
    // A published Amazon AMI: an image every account can see and none of them owns.
    let published = engine
        .state::<Ec2State>()
        .lock()
        .images
        .values()
        .find(|image| image.image_owner_alias.as_deref() == Some("amazon"))
        .and_then(|image| image.image_id.clone())
        .expect("the store publishes Amazon's own images");

    // Rows: each unusable id, with the code EC2 answers for it.
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a value that is no AMI id",
            MALFORMED_IMAGE_ID.to_string(),
            "InvalidAMIID.Malformed",
        ),
        (
            "a well-formed id no image carries",
            UNKNOWN_IMAGE_ID.to_string(),
            "InvalidAMIID.NotFound",
        ),
        (
            "a public image of another account",
            partner_public.clone(),
            "AuthFailure",
        ),
        (
            "a published Amazon image",
            published.clone(),
            "AuthFailure",
        ),
    ];

    for (case, image_id, expected_code) in &rows {
        let (status, body) = replace(&router, image_id, &specification(&["t3.*"], &[])).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, *expected_code),
            "case {case:?}: expected {expected_code}, got {status} with body {body}"
        );
    }

    for (case, image_id) in [
        ("a public image of another account", &partner_public),
        ("a published Amazon image", &published),
    ] {
        let reported = described_specification(&router, case, image_id).await;
        assert_eq!(
            reported, None,
            "case {case:?}: a refused request must store no specification, got {reported:?}"
        );
    }
}

/// An AMI sold through Amazon Web Services Marketplace cannot carry a specification at all,
/// while REMOVING one from such an image is not a request to set anything and is served.
#[tokio::test]
async fn an_ami_listed_in_marketplace_cannot_be_given_a_specification() {
    let (router, engine) = emulator();
    let sold = seed_image(
        &engine,
        ImageSpec {
            product_codes: vec![ProductCode {
                product_code_id: Some("abcdefghijklmnopqrstuvwxy".to_string()),
                product_code_type: Some("marketplace".to_string()),
            }],
            ..own_image("specification-marketplace")
        },
    );

    let (status, body) = replace(&router, &sold, &specification(&["t3.*"], &[])).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "InvalidParameterValue"),
        "an AMI with Marketplace product codes must not take a specification, got {status} \
         with body {body}"
    );
    let reported = described_specification(&router, "a Marketplace AMI", &sold).await;
    assert_eq!(
        reported, None,
        "a refused request must store no specification, got {reported:?}"
    );

    // Removing a specification asks to SET nothing, so it is served.
    let (status, body) = replace(&router, &sold, &[]).await;
    assert_returned_true("removing nothing from a Marketplace AMI", status, &body);
}

/// A `DryRun` request is answered `DryRunOperation` and performs nothing: the member is exactly
/// as it was, whether it carried a specification or not.
#[tokio::test]
async fn a_dry_run_answers_dry_run_operation_and_changes_nothing() {
    let (router, engine) = emulator();
    let dry_run = [p("DryRun", "true")];

    let without = seed_image(&engine, own_image("specification-dry-run-absent"));
    let with = seed_image(&engine, own_image("specification-dry-run-present"));
    let (status, body) = replace(&router, &with, &specification(&["c5.*"], &["c5.metal"])).await;
    assert_returned_true("the specification a dry run must not disturb", status, &body);

    // Rows: the set of an image carrying none, and the removal from one that carries one —
    // the two changes a dry run must refuse to make.
    for (case, image_id, extra) in [
        (
            "setting a specification",
            &without,
            [specification(&["t3.*"], &[]), dry_run.to_vec()].concat(),
        ),
        ("removing a specification", &with, dry_run.to_vec()),
    ] {
        let (status, body) = replace(&router, image_id, &extra).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (DRY_RUN_STATUS, "DryRunOperation"),
            "case {case:?}: expected a dry-run refusal, got {status} with body {body}"
        );
    }

    assert_eq!(
        described_specification(&router, "the untouched image", &without).await,
        None,
        "a dry run must not give an image a specification"
    );
    assert_eq!(
        described_specification(&router, "the stored specification", &with).await,
        Some((vec!["c5.*".to_string()], vec!["c5.metal".to_string()])),
        "a dry run must not take a stored specification away"
    );
}

// ---------------------------------------------------------------------------
// What the specification decides: which instance types may be launched
// ---------------------------------------------------------------------------

/// One row of the launch table: the specification an AMI is given, the instance type a launch
/// then names, and whether that launch is served.
#[derive(Debug, Clone, Copy)]
struct LaunchCase {
    label: &'static str,
    supported: &'static [&'static str],
    unsupported: &'static [&'static str],
    instance_type: &'static str,
    served: bool,
}

/// A launch from the AMI is weighed against the specification the AMI carries, in the
/// evaluation the operation publishes: no specification admits everything, an unsupported
/// entry excludes, and a supported list restricts the launch to what it matches.
#[tokio::test]
async fn a_launch_is_weighed_against_the_specification_the_ami_carries() {
    let (router, engine) = emulator();

    // Rows: each arm of the published evaluation, with wildcard and literal entries on both
    // sides.
    let rows = [
        LaunchCase {
            label: "no specification at all",
            supported: &[],
            unsupported: &[],
            instance_type: "t3.micro",
            served: true,
        },
        LaunchCase {
            label: "a supported wildcard the type matches",
            supported: &["t3.*"],
            unsupported: &[],
            instance_type: "t3.micro",
            served: true,
        },
        LaunchCase {
            label: "a supported wildcard the type does not match",
            supported: &["t3.*"],
            unsupported: &[],
            instance_type: "m5.large",
            served: false,
        },
        LaunchCase {
            label: "a supported literal the type matches",
            supported: &["m5.large"],
            unsupported: &[],
            instance_type: "m5.large",
            served: true,
        },
        LaunchCase {
            label: "a supported literal of another size",
            supported: &["m5.large"],
            unsupported: &[],
            instance_type: "m5.xlarge",
            served: false,
        },
        LaunchCase {
            label: "only an unsupported wildcard the type matches",
            supported: &[],
            unsupported: &["t3.*"],
            instance_type: "t3.micro",
            served: false,
        },
        LaunchCase {
            label: "only an unsupported wildcard the type misses",
            supported: &[],
            unsupported: &["t3.*"],
            instance_type: "m5.large",
            served: true,
        },
        LaunchCase {
            label: "a supported wildcard with the type excluded",
            supported: &["m5.*"],
            unsupported: &["m5.large"],
            instance_type: "m5.large",
            served: false,
        },
        LaunchCase {
            label: "a supported wildcard with another size excluded",
            supported: &["m5.*"],
            unsupported: &["m5.24xlarge"],
            instance_type: "m5.large",
            served: true,
        },
    ];

    for (index, case) in rows.iter().enumerate() {
        let LaunchCase {
            label,
            supported,
            unsupported,
            instance_type,
            served,
        } = *case;
        let image_id = seed_image(&engine, own_image(&format!("specification-launch-{index}")));
        if !supported.is_empty() || !unsupported.is_empty() {
            let (status, body) =
                replace(&router, &image_id, &specification(supported, unsupported)).await;
            assert_returned_true(label, status, &body);
        }

        let before = held_instances(&router, label).await;
        let (status, body) = launch(&router, &image_id, instance_type).await;
        if served {
            assert_eq!(
                status, 200,
                "case {label:?}: a compatible instance type must be served, got {status} with \
                 body {body}"
            );
            assert_eq!(
                element(&body, "instanceType").as_deref(),
                Some(instance_type),
                "case {label:?}: the instance must report the type the launch named, got {body}"
            );
        } else {
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "InvalidParameterCombination"),
                "case {label:?}: an incompatible instance type must be refused, got {status} \
                 with body {body}"
            );
            let message = error_message(&body);
            assert!(
                message.contains(instance_type) && message.contains(image_id.as_str()),
                "case {label:?}: the refusal must name the type and the image, got {message:?}"
            );
            assert_eq!(
                held_instances(&router, label).await,
                before,
                "case {label:?}: a refused launch must create no instance"
            );
        }
    }
}
