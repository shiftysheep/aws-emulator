// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHEN an identity source records the approval portal of its IAM
//! Identity Center instance.
//!
//! The rule under test: the approval portal a source reports belongs to the IAM Identity
//! Center instance the source names (`IamIdentityCenterForGet$ApprovalPortalUrl`: "URL for
//! the approval portal associated with the IAM Identity Center instance"), so it is
//! recorded when that association is established — which is what LEAVING `CREATING` does,
//! whichever transition takes the source out of it — and is therefore absent only while a
//! source is still `CREATING`. A source that leaves `CREATING` because its activation came
//! due and a source that leaves it because a deletion started inside its activation window
//! both report their instance's portal from that instant on, on every later read.
//!
//! The table spans the class the rule generalises over: WHICH transition takes the source
//! out of `CREATING` (the activation the clock owes, and the start of a deletion inside the
//! activation window), the status the source is then in (`ACTIVE`, `DELETING`), and the
//! instance the portal is derived from — the `ins-`/`ssoins-` forms of its id, the dots and
//! letter case its `[a-zA-Z0-9-.]` class allows, its partition (the China partition
//! included, whose hostnames end in `amazonaws.com.cn`) and its Region.
//!
//! The end-to-end test below walks the whole path the in-use rule keeps a record on: a
//! source deleted inside its activation window, then named by a stored approval team's
//! approvers, stays `DELETING` for good — and a record this service keeps reporting is one
//! that reports its instance's portal like every other source that has left `CREATING`.
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the routes, the URI labels and the HTTP status
//! are all exercised.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_team_lifecycle::{error_code, text, Harness};
use crate::identity_source_deletion::{create_source, delete_source, stored};
use crate::identity_source_detail::get_source;
use crate::identity_source_in_use_by_pending_update::{
    approver_member, wait_until_removal_is_due, CLOCK_DEADLINE, POLL_INTERVAL, POLICY_ARN,
};

/// How far a due instant is pushed to hold a clock-owed transition open for the rest of a
/// row, so what the row arranges really happens before that transition and the row does
/// not race the clock. Only the DUE INSTANT is moved, the way
/// `identity_source_removal_in_use.rs` moves a scheduled removal's.
const HOLD: Duration = Duration::from_secs(3600);

/// `ApprovalPortalUrl` is modelled `String` with `length(max: 1000)`.
const MAX_APPROVAL_PORTAL_URL: usize = 1000;

/// One instance a created source names, and the DNS suffix of the partition its ARN names.
struct InstanceCase {
    case: &'static str,
    /// An ARN satisfying `IdcInstanceArn`'s modelled pattern
    /// `^arn:.+:sso:::instance/(?:sso)?ins-[a-zA-Z0-9-.]{16}$`.
    instance_arn: &'static str,
    /// `IamIdentityCenter$Region`: the INSTANCE's region, which need not be the region the
    /// request is signed for.
    instance_region: &'static str,
    dns_suffix: &'static str,
}

/// The instances the table runs over: rows differ along the `ins-`/`ssoins-` forms of the
/// instance id, the dots and letter case its character class allows, the partition the ARN
/// names and the instance's Region.
fn instance_cases() -> Vec<InstanceCase> {
    vec![
        InstanceCase {
            case: "ins- form, the caller's own region",
            instance_arn: "arn:aws:sso:::instance/ins-1234567890abcdef",
            instance_region: "us-west-2",
            dns_suffix: "amazonaws.com",
        },
        InstanceCase {
            case: "ssoins- form, mixed case and dots in the id",
            instance_arn: "arn:aws:sso:::instance/ssoins-Ab.cD-0123456789",
            instance_region: "eu-west-1",
            dns_suffix: "amazonaws.com",
        },
        InstanceCase {
            case: "another partition",
            instance_arn: "arn:aws-us-gov:sso:::instance/ins-fedcba0987654321",
            instance_region: "us-gov-west-1",
            dns_suffix: "amazonaws.com",
        },
        InstanceCase {
            // Every hostname in the China partition ends in `amazonaws.com.cn`.
            case: "the China partition",
            instance_arn: "arn:aws-cn:sso:::instance/ssoins-0123456789abcdef",
            instance_region: "cn-north-1",
            dns_suffix: "amazonaws.com.cn",
        },
    ]
}

/// How a row's source LEAVES `CREATING`.
#[derive(Clone, Copy, Debug)]
enum Exit {
    /// The activation the clock owes comes due, so the source becomes `ACTIVE`.
    Activation,
    /// `DeleteIdentitySource` is accepted while the source is still `CREATING`, so the
    /// source becomes `DELETING` and the activation is superseded.
    DeleteWhileCreating,
}

impl Exit {
    /// The status the source is in once this transition has taken it out of `CREATING`.
    fn status(self) -> &'static str {
        match self {
            Self::Activation => state::IdentitySourceStatus::Active.as_wire(),
            Self::DeleteWhileCreating => state::IdentitySourceStatus::Deleting.as_wire(),
        }
    }
}

/// The `CreateIdentitySource` body naming one row's instance.
fn create_body(case: &InstanceCase) -> Value {
    json!({
        "IdentitySourceParameters": {
            "IamIdentityCenter": {
                "InstanceArn": case.instance_arn,
                "Region": case.instance_region,
            }
        }
    })
}

/// Create one identity source for a row's instance and answer the ARN this service minted.
async fn create_for(harness: &Harness, case: &InstanceCase) -> String {
    let (status, created) = harness
        .call("POST", "/identity-sources", Some(create_body(case)))
        .await;
    assert_eq!(
        status, 200,
        "case {:?}: CreateIdentitySource must answer 200, got {status} with {created:?}",
        case.case
    );
    text(&created, "IdentitySourceArn")
}

/// The portal URL a row must report: the instance's id as ONE hostname label (lowercased,
/// with the dots its id may carry turned into hyphens), this service's regional hostname
/// for the instance's Region, and the DNS suffix of the partition its ARN names.
fn expected_portal(case: &InstanceCase) -> String {
    let label = case
        .instance_arn
        .rsplit_once('/')
        .expect("an instance ARN names its instance after `instance/`")
        .1
        .to_ascii_lowercase()
        .replace('.', "-");
    format!(
        "https://{label}.mpa.{}.{}",
        case.instance_region, case.dns_suffix
    )
}

/// `IdentitySourceParameters.IamIdentityCenter.ApprovalPortalUrl` of a read or of a listed
/// entry, or `None` when the member is absent.
fn reported_portal(body: &Value) -> Option<String> {
    body["IdentitySourceParameters"]["IamIdentityCenter"]
        .get("ApprovalPortalUrl")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The entry `ListIdentitySources` carries for `arn`, or `None` when the page omits it.
async fn listed_entry(harness: &Harness, arn: &str) -> Option<Value> {
    let (status, page) = harness.call("POST", "/identity-sources/?List", None).await;
    assert_eq!(status, 200, "ListIdentitySources returned {page:?}");
    page.get("IdentitySources")
        .and_then(Value::as_array)
        .and_then(|sources| {
            sources
                .iter()
                .find(|source| text(source, "IdentitySourceArn") == arn)
                .cloned()
        })
}

/// The portal recorded on the stored record, read straight out of the store.
fn stored_portal(harness: &Harness, arn: &str) -> Option<String> {
    let store = state::service_state(&*harness.engine).expect("the service store");
    let guard = store.lock();
    guard
        .identity_source(arn)
        .expect("a stored identity source")
        .approval_portal_url
        .clone()
}

fn with_stored_source(harness: &Harness, arn: &str, edit: impl FnOnce(&mut state::IdentitySource)) {
    let store = state::service_state(&*harness.engine).expect("the service store");
    let mut guard = store.lock();
    let source = guard
        .identity_source_mut(arn)
        .expect("a stored identity source to arrange");
    edit(source);
}

/// Hold the source in `CREATING` for the rest of a row, so what the row does next really
/// happens while its activation is owed and not yet due.
fn hold_in_creating(harness: &Harness, arn: &str) {
    with_stored_source(harness, arn, |source| {
        source.activation_due = Some(SystemTime::now() + HOLD);
    });
}

/// Pull that same instant into the past, so the owed activation is due on the next call.
fn make_activation_due(harness: &Harness, arn: &str) {
    with_stored_source(harness, arn, |source| {
        source.activation_due = Some(SystemTime::now() - Duration::from_secs(1));
    });
}

/// Look again until `GetIdentitySource` reports the source in `status`, and answer that
/// read.
///
/// The CONDITION is what this waits for, never a span of time: a clock-owed transition is
/// materialised by the next call, so how fast the host runs decides only how many times
/// this looks.
async fn wait_until_status(harness: &Harness, case: &str, arn: &str, status: &str) -> Value {
    let deadline = Instant::now() + CLOCK_DEADLINE;
    loop {
        let (code, read) = get_source(harness, arn).await;
        assert_eq!(
            code, 200,
            "case {case:?}: GetIdentitySource for {arn} returned {code} with {read:?}"
        );
        if text(&read, "Status") == status {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the identity source {arn} is still not {status}: {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Assert `read` reports the portal the rule fixes for a row's instance, and that the
/// stored record carries the same URL.
fn assert_reports_portal(harness: &Harness, case: &InstanceCase, label: &str, read: &Value) {
    let expected = expected_portal(case);
    let reported = reported_portal(read).unwrap_or_else(|| {
        panic!("case {label:?}: a source that has left CREATING must report an ApprovalPortalUrl, got {read:?}")
    });
    assert_eq!(
        reported, expected,
        "case {label:?}: expected the portal {expected:?}, got {reported:?}"
    );
    assert!(
        reported.len() <= MAX_APPROVAL_PORTAL_URL,
        "case {label:?}: ApprovalPortalUrl is length(max: {MAX_APPROVAL_PORTAL_URL}), got {} \
         characters: {reported:?}",
        reported.len()
    );
    // Only the China partition ITSELF takes the China DNS suffix.
    assert_eq!(
        reported.ends_with(".amazonaws.com.cn"),
        case.dns_suffix == "amazonaws.com.cn",
        "case {label:?}: the partition the instance ARN names is {:?}, yet the portal is \
         {reported:?}",
        case.instance_arn
    );
    // The portal is recorded on the stored source, so what the read reports is the store's
    // own rather than a value computed for this request.
    let stored = stored_portal(harness, text(read, "IdentitySourceArn").as_str());
    assert_eq!(
        stored.as_deref(),
        Some(expected.as_str()),
        "case {label:?}: expected the stored portal {expected:?}, got {stored:?}"
    );
}

/// The rule over the whole table: while a source is `CREATING` it reports no portal, and
/// from the instant it LEAVES `CREATING` — by the activation the clock owes or by a
/// deletion started inside the activation window — both readers report the portal of its
/// instance.
#[tokio::test]
async fn a_source_records_its_instances_portal_when_it_leaves_creating() {
    for case in instance_cases() {
        for exit in [Exit::Activation, Exit::DeleteWhileCreating] {
            let label = format!("{} / {exit:?}", case.case);
            // Creating an identity source is restricted to the organization's management
            // account, so the table runs as it; that gate is tested in
            // `authorization_gate.rs`.
            let harness = Harness::new();
            let arn = create_for(&harness, &case).await;

            // The activation is held open, so the source is certainly still `CREATING`
            // when the row's transition is the one that takes it out of that status.
            hold_in_creating(&harness, &arn);
            let (status, read) = get_source(&harness, &arn).await;
            assert_eq!(
                status, 200,
                "case {label:?}: GetIdentitySource returned {status} with {read:?}"
            );
            assert_eq!(
                text(&read, "Status"),
                state::IdentitySourceStatus::Creating.as_wire(),
                "case {label:?}: the source must still be CREATING: {read:?}"
            );
            assert_eq!(
                reported_portal(&read),
                None,
                "case {label:?}: a source still being created has no portal yet: {read:?}"
            );
            assert_eq!(
                stored_portal(&harness, &arn),
                None,
                "case {label:?}: nothing records a portal while the source is CREATING"
            );

            match exit {
                Exit::Activation => make_activation_due(&harness, &arn),
                Exit::DeleteWhileCreating => {
                    let (status, body) = delete_source(&harness, &arn).await;
                    assert_eq!(
                        status, 200,
                        "case {label:?}: the delete returned {status} with {body:?}"
                    );
                }
            }

            // Whichever transition it was, the source is out of `CREATING` and reports the
            // portal of its instance — on the read, on the listing and on the record.
            let read = wait_until_status(&harness, &label, &arn, exit.status()).await;
            assert_reports_portal(&harness, &case, &label, &read);
            let entry = listed_entry(&harness, &arn)
                .await
                .unwrap_or_else(|| panic!("case {label:?}: the listing omits {arn}"));
            assert_eq!(
                text(&entry, "Status"),
                exit.status(),
                "case {label:?}: the listing reports {entry:?}"
            );
            assert_eq!(
                reported_portal(&entry),
                reported_portal(&read),
                "case {label:?}: the listing and the read disagree about the portal: \
                 {entry:?} vs {read:?}"
            );

            // Reading changes nothing a later caller sees: the same URL comes back.
            let (status, again) = get_source(&harness, &arn).await;
            assert_eq!(
                status, 200,
                "case {label:?}: the second read returned {status} with {again:?}"
            );
            assert_eq!(
                reported_portal(&again),
                reported_portal(&read),
                "case {label:?}: two reads of one source report two portals: {again:?}"
            );
        }
    }
}

/// The same rule on the path the in-use rule keeps a record on for good: a source deleted
/// inside its activation window, which a stored approval team's approvers then name, stays
/// `DELETING` once its removal comes due — and reports the portal of its instance on every
/// read, because it has left `CREATING`.
#[tokio::test]
async fn a_source_kept_deleting_by_the_in_use_rule_still_reports_its_portal() {
    let case = &instance_cases()[1];
    let label = case.case;
    let harness = Harness::new();
    let bystander = create_source(&harness, 1, 0).await;
    let target = create_for(&harness, case).await;

    // The delete is accepted while the source is still `CREATING` and while nothing names
    // it: it records `DELETING` and the instant the removal comes due.
    hold_in_creating(&harness, &target);
    let (status, body) = delete_source(&harness, &target).await;
    assert_eq!(
        status, 200,
        "case {label:?}: the delete returned {status} with {body:?}"
    );
    let deleting = state::IdentitySourceStatus::Deleting.as_wire();
    assert_eq!(
        stored(&harness, &target).map(|(status, _)| status),
        Some(deleting),
        "case {label:?}: the accepted delete did not record {deleting:?}"
    );

    // Inside the span the delete scheduled the removal over, a team is created whose
    // approvers authenticate through the source — the reference that keeps the record.
    let (status, created) = harness
        .create(&json!({
            "Name": "portal-held-removal-team",
            "Description": "a team created inside the deletion window",
            "ApprovalStrategy": { "MofN": { "MinApprovalsRequired": 1 } },
            "Approvers": [
                approver_member(0, &bystander),
                approver_member(1, &target),
            ],
            "Policies": [{ "PolicyArn": POLICY_ARN }],
        }))
        .await;
    assert_eq!(
        status, 200,
        "case {label:?}: creating the team returned {status} with {created:?}"
    );

    // Once that instant has PASSED the record is kept, because a stored team names it: the
    // source stays `DELETING`, and a later delete of it earns the in-use refusal.
    wait_until_removal_is_due(&harness, &target).await;
    let (status, read) = get_source(&harness, &target).await;
    assert_eq!(
        status, 200,
        "case {label:?}: GetIdentitySource returned {status} with {read:?}"
    );
    assert_eq!(
        text(&read, "Status"),
        deleting,
        "case {label:?}: the in-use source must still be reported {deleting:?}: {read:?}"
    );
    assert_reports_portal(&harness, case, label, &read);
    let entry = listed_entry(&harness, &target)
        .await
        .unwrap_or_else(|| panic!("case {label:?}: the listing omits the kept source"));
    assert_eq!(
        reported_portal(&entry),
        reported_portal(&read),
        "case {label:?}: the listing and the read disagree about the portal: {entry:?}"
    );

    let (status, refused) = delete_source(&harness, &target).await;
    assert_eq!(
        status, 409,
        "case {label:?}: expected HTTP 409 for the in-use source, got {status} with {refused:?}"
    );
    assert_eq!(
        error_code(&refused),
        "ConflictException",
        "case {label:?}: expected error code ConflictException, got {refused:?}"
    );

    // The refusal changed nothing either: the kept record still reports one portal.
    let (status, after) = get_source(&harness, &target).await;
    assert_eq!(
        status, 200,
        "case {label:?}: the read after the refusal returned {status} with {after:?}"
    );
    assert_eq!(
        reported_portal(&after),
        reported_portal(&read),
        "case {label:?}: the portal moved between reads: {after:?}"
    );
}
