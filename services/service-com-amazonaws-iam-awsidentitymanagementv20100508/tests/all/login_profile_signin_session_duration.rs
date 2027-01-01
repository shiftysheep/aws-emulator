// SPDX-License-Identifier: CC0-1.0

//! The sign-in session duration a READ of an IAM user's login profile reports, end to end over
//! the awsQuery wire.
//!
//! RULE: `LoginProfile$MaxSigninSessionDuration` reports "the maximum duration (in seconds) of
//! an Amazon Web Services Sign-In session that uses this login profile" — the duration that
//! APPLIES to the profile, so every read of one carries it: the value a call configured, and —
//! for a profile no call has configured one on, where "if no value is configured, the existing
//! sign-in session behavior applies" — the duration that behaviour is, which is the twelve-hour
//! console session an IAM user signing in with its password already has, inside the member's
//! own published range (`maxSigninSessionDurationType`, range 3600..7776000,
//! `smithy_query(query="operation", operation="CreateLoginProfile")`). Leaving the member out
//! would make it a three-valued answer a caller cannot read: it could not tell a profile
//! carrying no setting of its own from one whose setting was withheld. A ROLE's read follows
//! the same rule over its own default of one hour
//! (`tests/all/role_signin_session_duration.rs`), since the member reports the same fact about
//! either record.
//!
//! The setting itself is still what the account HOLDS, which is the other half of the rule:
//! `UpdateLoginProfile` sets it and `ResetMaxSigninSessionDuration` clears it, and a cleared
//! profile reads back at the duration that applies rather than keeping the last value a call
//! gave it. The CREATE's own answer restates what the REQUEST set, so a profile created without
//! the setting is answered with no member at all.
//!
//! The rows differ along what the rule generalises over: whether the create configured a
//! duration, which value it configured (the floor of the published range, values inside it, the
//! ceiling), and whether an update then replaced or cleared it.
//!
//! The awsQuery harness (`call`, `element`, `elements`, `router`) is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares.

use smithy_server_runtime::MultiServiceRouter;

use crate::user_lifecycle::{call, element, elements, router};

/// The console password every profile in this suite is created with. The account these rows
/// run against sets no password policy, so any admitted text serves; it is never reported back.
const PASSWORD: &str = "S3cret-login-duration";

/// The duration that applies to a login profile no call has configured one on: twelve hours,
/// the console sign-in session an IAM user gets without a setting of its own. Written out here
/// rather than read from the implementation's constant: what this suite pins is the duration
/// AWS reports, so a changed constant has to fail here rather than agree with itself.
const DEFAULT_SIGNIN_SESSION_SECONDS: &str = "43200";

/// The published bounds of `maxSigninSessionDurationType` (range 3600..7776000).
const PUBLISHED_RANGE: (i32, i32) = (3600, 7_776_000);

/// Create the user `name` and a login profile for it, configuring `duration` when the row names
/// one, and answer the create's own response.
async fn create_profile(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    duration: Option<i32>,
) -> String {
    let (status, body) = call(router, "CreateUser", &[("UserName", name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateUser must succeed, got {status}: {body}"
    );
    let spelled = duration.map(|seconds| seconds.to_string());
    let mut params: Vec<(&str, &str)> = vec![("UserName", name), ("Password", PASSWORD)];
    if let Some(spelled) = spelled.as_deref() {
        params.push(("MaxSigninSessionDuration", spelled));
    }
    let (status, body) = call(router, "CreateLoginProfile", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateLoginProfile must succeed, got {status}: {body}"
    );
    body
}

/// The `MaxSigninSessionDuration` `GetLoginProfile` reports for `name`, asserted to be the one
/// value the member carries.
async fn reported_duration(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, body) = call(router, "GetLoginProfile", &[("UserName", name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetLoginProfile must succeed, got {status}: {body}"
    );
    let reported = elements(&body, "MaxSigninSessionDuration");
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: every read of a login profile must carry the duration that applies to \
         it, got {reported:?}: {body}"
    );
    reported.into_iter().next().expect("one element")
}

/// RULE: a read of a login profile reports the duration that applies to it — the one a call
/// configured, and the default for a profile no call has configured one on.
#[tokio::test]
async fn every_read_of_a_login_profile_reports_the_signin_session_duration_that_applies() {
    // The rows: a profile created without the setting, and one created at each end of the
    // published range and inside it.
    let rows: [(&str, Option<i32>, String); 5] = [
        (
            "a profile created without the setting",
            None,
            DEFAULT_SIGNIN_SESSION_SECONDS.to_string(),
        ),
        (
            "a profile created at the published floor",
            Some(PUBLISHED_RANGE.0),
            PUBLISHED_RANGE.0.to_string(),
        ),
        (
            "a profile created just inside the floor",
            Some(PUBLISHED_RANGE.0 + 1),
            (PUBLISHED_RANGE.0 + 1).to_string(),
        ),
        (
            "a profile created inside the published range",
            Some(14_400),
            "14400".to_string(),
        ),
        (
            "a profile created at the published ceiling",
            Some(PUBLISHED_RANGE.1),
            PUBLISHED_RANGE.1.to_string(),
        ),
    ];

    for (case, configured, expected) in rows {
        // One account per row, so no row reads a profile another row created.
        let router = router();
        let name = "signin.duration-user";
        create_profile(&router, case, name, configured).await;
        let reported = reported_duration(&router, case, name).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the reported duration {expected:?}, got {reported:?}"
        );
    }
}

/// RULE, continued: the create's own answer restates what the REQUEST configured, so a create
/// that configured none answers with no member while the read of that same profile reports the
/// duration that applies to it.
#[tokio::test]
async fn a_create_answers_with_the_duration_the_request_configured() {
    let router = router();

    let created = create_profile(&router, "a create configuring none", "plain.user", None).await;
    let answered = elements(&created, "MaxSigninSessionDuration");
    assert!(
        answered.is_empty(),
        "a create that configured no duration must answer with no MaxSigninSessionDuration, got \
         {answered:?}"
    );
    let reported = reported_duration(&router, "a create configuring none", "plain.user").await;
    assert_eq!(
        reported, DEFAULT_SIGNIN_SESSION_SECONDS,
        "the read of that profile must report the duration that applies to it, got {reported:?}"
    );

    let created = create_profile(
        &router,
        "a create configuring a duration",
        "configured.user",
        Some(7200),
    )
    .await;
    assert_eq!(
        element(&created, "MaxSigninSessionDuration"),
        "7200",
        "a create that configured a duration must answer with it, got {:?}",
        element(&created, "MaxSigninSessionDuration")
    );
}

/// RULE, continued: an update replaces the profile's own duration and the reset clears it, after
/// which the read reports the duration that applies to a profile carrying none — not the value
/// the cleared setting held.
#[tokio::test]
async fn an_update_replaces_the_duration_and_a_reset_returns_the_profile_to_the_default() {
    // The rows: every starting point crossed with the value the update puts in force, so the
    // reset below is reached from a profile created with a setting and from one given one by
    // the update alone.
    let rows: [(&str, Option<i32>, i32); 3] = [
        ("set on a profile created without one", None, 7200),
        (
            "replaced on a profile created with one",
            Some(PUBLISHED_RANGE.0),
            86_400,
        ),
        (
            "raised to the published ceiling",
            Some(14_400),
            PUBLISHED_RANGE.1,
        ),
    ];

    for (case, created_with, set_to) in rows {
        let router = router();
        let name = "updated.signin-user";
        create_profile(&router, case, name, created_with).await;

        let spelled = set_to.to_string();
        let (status, body) = call(
            &router,
            "UpdateLoginProfile",
            &[
                ("UserName", name),
                ("MaxSigninSessionDuration", spelled.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateLoginProfile must succeed, got {status}: {body}"
        );
        let reported = reported_duration(&router, case, name).await;
        assert_eq!(
            reported, spelled,
            "case {case:?}: expected the duration the update put in force, got {reported:?}"
        );

        // Cleared: the setting returns "to its unset state, so that the existing sign-in
        // session behavior applies", which is the duration that applies to such a profile.
        let (status, body) = call(
            &router,
            "UpdateLoginProfile",
            &[("UserName", name), ("ResetMaxSigninSessionDuration", "true")],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the reset must succeed, got {status}: {body}"
        );
        let reported = reported_duration(&router, case, name).await;
        assert_eq!(
            reported, DEFAULT_SIGNIN_SESSION_SECONDS,
            "case {case:?}: a cleared setting must read back as the duration that applies, got \
             {reported:?}"
        );
    }
}
