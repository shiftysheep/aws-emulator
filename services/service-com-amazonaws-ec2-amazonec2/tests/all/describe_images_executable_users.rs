// SPDX-License-Identifier: CC0-1.0

//! What `DescribeImages`' `ExecutableUsers` scopes the report to, driven over the wire the
//! service actually speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body
//! carries `Action=…`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: "Scopes the images by users with explicit launch permissions. […] If
//! you specify `self` or your own Amazon Web Services account ID, AMIs shared with your account
//! are returned. […] If you specify `all`, all public AMIs are returned"
//! (`DescribeImagesRequest$ExecutableUsers`). The scope selects the images that carry an
//! EXPLICIT launch permission for the account it names — the grants `ModifyImageAttribute`
//! records — and the owner's own implicit permission is not one of them: an image the caller
//! owns and has granted nothing on is NOT reported under that scope, however visible it is to
//! the same caller without it. It appears once a grant for that account exists and disappears
//! again once the grant is removed, which is what a caller enumerating what it may launch, or
//! auditing which AMIs are shared with it, reads.
//!
//! The rows span what the rule generalises over rather than one recorded describe: which term
//! the scope names (`self`, the caller's own account id, another account's id, `all`), whether
//! the image carries a grant for that account, whether it is public, and the contrast of the
//! same image reported with no scope at all — so no assertion can pass by reporting nothing.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements};

/// The Region every call of this suite is signed for.
const REGION: &str = "eu-west-1";

/// An account that is not the one this emulator serves, so a grant to it is a share with
/// somebody else.
const PARTNER_ACCOUNT: &str = "111122223333";

/// One form field.
fn p(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// One call that must be served, as its body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The AMI ids `DescribeImages` reports for the `ExecutableBy` term `term` — the wire spelling
/// of `ExecutableUsers`.
async fn executable_by(router: &MultiServiceRouter, case: &str, term: &str) -> Vec<String> {
    let body = ok(
        router,
        case,
        "DescribeImages",
        &[p("ExecutableBy.1", term)],
    )
    .await;
    elements(&body, "imageId")
}

/// The AMI ids `DescribeImages` reports for the images the account OWNS, with no scope on the
/// launch permissions at all.
async fn owned_by_self(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let body = ok(router, case, "DescribeImages", &[p("Owner.1", "self")]).await;
    elements(&body, "imageId")
}

/// One AMI of the account, registered over the wire so its id is the one the service MINTED.
async fn register(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let body = ok(
        router,
        case,
        "RegisterImage",
        &[
            p("Name", name),
            p("RootDeviceName", "/dev/xvda"),
            p("BlockDeviceMapping.1.DeviceName", "/dev/xvda"),
            p("BlockDeviceMapping.1.Ebs.VolumeSize", "8"),
        ],
    )
    .await;
    element(&body, "imageId")
        .unwrap_or_else(|| panic!("case {case:?}: the register must mint an AMI: {body}"))
}

/// Apply `params` to the AMI `image_id` through `ModifyImageAttribute`.
async fn modify(router: &MultiServiceRouter, case: &str, image_id: &str, params: &[(&str, &str)]) {
    let mut body = vec![p("ImageId", image_id)];
    body.extend(params.iter().map(|(name, value)| p(name, value)));
    ok(router, case, "ModifyImageAttribute", &body).await;
}

/// RULE: an own AMI is scoped out of `ExecutableUsers` until an explicit launch permission for
/// the named account exists, and scoped out again once it is removed — while the same AMI is
/// reported all along to a describe that scopes on its OWNER instead.
#[tokio::test]
async fn executable_users_follows_the_explicit_launch_permissions() {
    let (router, _engine) = super::ec2_query::emulator();
    let account = ::engine::emulator_account_id();
    let case = "an own AMI nothing has been granted on";
    let image_id = register(&router, case, "executable-users-probe").await;

    // The image IS the account's own and IS visible to it: every row below is about the
    // SCOPE, not about an image the caller cannot see.
    assert!(
        owned_by_self(&router, case).await.contains(&image_id),
        "case {case:?}: the registered AMI must be reported as the account's own"
    );

    /// One row: the term the scope names, and whether the AMI under test must be reported.
    struct Row {
        case: &'static str,
        term: String,
        reported: bool,
    }

    // Before any grant: neither the caller's own two spellings nor anyone else's selects it,
    // and it is not public.
    let before = vec![
        Row {
            case: "self, before any launch permission exists",
            term: "self".to_string(),
            reported: false,
        },
        Row {
            case: "the caller's own account id, before any launch permission exists",
            term: account.to_string(),
            reported: false,
        },
        Row {
            case: "another account, before any launch permission exists",
            term: PARTNER_ACCOUNT.to_string(),
            reported: false,
        },
        Row {
            case: "all, while the image is private",
            term: "all".to_string(),
            reported: false,
        },
    ];
    for row in &before {
        let listed = executable_by(&router, row.case, &row.term).await;
        assert_eq!(
            listed.contains(&image_id),
            row.reported,
            "case {:?}: expected {image_id} reported == {}, got {listed:?}",
            row.case,
            row.reported
        );
    }

    // A launch permission for the CALLER's own account: both spellings of that account now
    // select the image, and nothing else changed.
    modify(
        &router,
        "the grant to the caller's own account",
        &image_id,
        &[("LaunchPermission.Add.1.UserId", account)],
    )
    .await;
    for (case, term, reported) in [
        ("self, after the grant to the caller's own account", "self", true),
        (
            "the caller's own account id, after that grant",
            account,
            true,
        ),
        (
            "another account, after a grant that does not name it",
            PARTNER_ACCOUNT,
            false,
        ),
        ("all, after a grant that is not the public one", "all", false),
    ] {
        let listed = executable_by(&router, case, term).await;
        assert_eq!(
            listed.contains(&image_id),
            reported,
            "case {case:?}: expected {image_id} reported == {reported}, got {listed:?}"
        );
    }

    // Removing it takes the image back out of the scope: the report follows the stored grant
    // and nothing else.
    modify(
        &router,
        "the revoke of that grant",
        &image_id,
        &[("LaunchPermission.Remove.1.UserId", account)],
    )
    .await;
    let listed = executable_by(&router, "self, after the revoke", "self").await;
    assert!(
        !listed.contains(&image_id),
        "case 'self, after the revoke': {image_id} must be scoped out again, got {listed:?}"
    );
    assert!(
        owned_by_self(&router, "after the revoke").await.contains(&image_id),
        "case 'after the revoke': the AMI is still the account's own"
    );

    // The other two terms, each over the grant that is theirs: a share with another account,
    // and the public group.
    modify(
        &router,
        "the grant to another account",
        &image_id,
        &[("LaunchPermission.Add.1.UserId", PARTNER_ACCOUNT)],
    )
    .await;
    let listed = executable_by(&router, "another account, after its grant", PARTNER_ACCOUNT).await;
    assert!(
        listed.contains(&image_id),
        "case 'another account, after its grant': expected {image_id}, got {listed:?}"
    );
    let listed = executable_by(&router, "self, after another account's grant", "self").await;
    assert!(
        !listed.contains(&image_id),
        "case 'self, after another account's grant': a grant to somebody else is not one for \
         the caller, got {listed:?}"
    );

    modify(
        &router,
        "the public grant",
        &image_id,
        &[("LaunchPermission.Add.1.Group", "all")],
    )
    .await;
    let listed = executable_by(&router, "all, once the image is public", "all").await;
    assert!(
        listed.contains(&image_id),
        "case 'all, once the image is public': expected {image_id}, got {listed:?}"
    );
}

/// The images a FRESH account can see that are not its own — the catalog this emulator
/// publishes — are not reported under `self` either: the scope is about grants held by the
/// caller, so a public AMI nothing shared with it by name is outside it.
#[tokio::test]
async fn the_published_catalog_is_not_executable_by_self() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "a fresh account";
    let published = ok(&router, case, "DescribeImages", &[p("Owner.1", "amazon")]).await;
    let catalog = elements(&published, "imageId");
    assert!(
        !catalog.is_empty(),
        "case {case:?}: the emulator must publish a catalog to scope out: {published}"
    );
    let listed = executable_by(&router, case, "self").await;
    assert!(
        listed.is_empty(),
        "case {case:?}: ExecutableUsers=['self'] must report no image before any grant exists, \
         got {listed:?}"
    );
    // Those same images ARE reported under the term that selects public AMIs, so the row above
    // is about the SCOPE and not about a catalog the caller cannot see.
    let public = executable_by(&router, case, "all").await;
    assert!(
        catalog.iter().any(|image_id| public.contains(image_id)),
        "case {case:?}: ExecutableUsers=['all'] must report the public catalog, got {public:?}"
    );
}
