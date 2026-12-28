// SPDX-License-Identifier: CC0-1.0

//! The FORM of every identifier this service ISSUES for a resource it mints, read back through
//! the responses that report it.
//!
//! # The rule under test
//!
//! Route 53 issues the identifiers of its hosted zones, its reusable delegation sets and its
//! changes in one form: a single letter naming the KIND, followed by THIRTEEN characters of the
//! uppercase-alphanumeric alphabet — fourteen characters in all. That is the form of every such
//! id the API's own documentation reports (`Z1PA6795UKMFR9` for the hosted zone a create
//! announces in its `Location`, `C2682N5HXP0BZ4` for a change, `N1PA6795SAMPLE` for a reusable
//! delegation set) and of every REAL Route 53 hosted zone this tree carries as reference data
//! (`::service_common::elb_hosted_zones::ELB_HOSTED_ZONES`, the load balancing service's
//! published zones: `Z268VQBMOI5EKX`, `Z3DQVH9N71FHZ0`, `ZS929ML54UICD`), none of them longer
//! than fourteen characters.
//!
//! An id is reported in several places at once — the payload member that carries it (behind the
//! `/hostedzone/`, `/delegationset/` or `/change/` spelling a response hands back), and the URL
//! a create announces in its `Location` header, whose last segments ARE that id — and they
//! report the SAME issued value, so a client that reads the id out of either addresses the same
//! resource.
//!
//! The rows span what the rule generalises over: the KIND of resource (three of them, minted by
//! three different handlers and reported through three different members), the operation that
//! issues the id (a create of a top-level resource, a create of a delegation set, and a change
//! submitted against an existing zone — the kinds the issue that drove this suite did not cite
//! included), and whether the id is read off a payload member or off the announced URL.

use crate::hosted_zone_records::{
    call, change_batch_body, change_element, create_zone_body, router, RecordRow, Reply, ENDPOINT,
};

/// The characters an issued id carries after its single-letter kind prefix.
const ISSUED_ID_BODY_LEN: usize = 13;

/// The whole length of an issued id, prefix included.
const ISSUED_ID_LEN: usize = ISSUED_ID_BODY_LEN + 1;

/// The bare id behind the `prefix_path` spelling a response reports it with
/// (`/hostedzone/Z…` -> `Z…`), asserted to BE that spelling.
fn bare(case: &str, reported: &str, prefix_path: &str) -> String {
    reported
        .strip_prefix(prefix_path)
        .unwrap_or_else(|| {
            panic!("case {case:?}: an id is reported behind {prefix_path:?}, got {reported:?}")
        })
        .to_string()
}

/// Assert `id` is an identifier of the form this service ISSUES: the kind's letter `prefix`
/// followed by [`ISSUED_ID_BODY_LEN`] uppercase letters or digits.
fn assert_issued_form(case: &str, prefix: char, id: &str) {
    assert_eq!(
        id.chars().next(),
        Some(prefix),
        "case {case:?}: an issued id names its kind with {prefix:?}, got {id:?}"
    );
    assert_eq!(
        id.chars().count(),
        ISSUED_ID_LEN,
        "case {case:?}: an issued id is {ISSUED_ID_LEN} characters ({prefix:?} plus \
         {ISSUED_ID_BODY_LEN}), got {id:?} of {}",
        id.chars().count()
    );
    assert!(
        id.chars()
            .skip(1)
            .all(|character| character.is_ascii_uppercase() || character.is_ascii_digit()),
        "case {case:?}: an issued id carries uppercase letters and digits only, got {id:?}"
    );
}

/// The `Location` a create announced, or a panic naming the case: the member is `@required`.
fn announced(case: &str, reply: &Reply) -> String {
    reply
        .location
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: a create must announce a Location, got body {}", reply.body))
}

/// Assert the URL a create announced addresses `expected_path`, so the id a client reads out of
/// the announced URL is the same issued id the payload reports.
fn assert_announces(case: &str, reply: &Reply, expected_path: &str) {
    let announced = announced(case, reply);
    let expected = format!("https://{ENDPOINT}{expected_path}");
    assert_eq!(
        announced, expected,
        "case {case:?}: expected the announced URL {expected:?}, got {announced:?}"
    );
}

/// RULE: every identifier this service issues — a hosted zone's, a reusable delegation set's and
/// a change's — is the kind's single letter followed by thirteen uppercase letters or digits,
/// and the URL a create announces addresses the resource by that same issued id.
#[tokio::test]
async fn an_issued_identifier_carries_the_form_route_53_issues() {
    let router = router();

    // 1. A hosted zone, whose id the create reports in its payload AND in the URL it announces.
    let case = "the hosted zone a create mints";
    let created = call(
        &router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body("issued-ids.example.com", "issued-ids-1", ""),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: creating the hosted zone must be served, got {} with body {}",
        created.status, created.body
    );
    let reported = created
        .first("HostedZone/Id")
        .unwrap_or_else(|| panic!("case {case:?}: the reply must carry HostedZone/Id, got body {}", created.body))
        .to_string();
    let zone_id = bare(case, &reported, "/hostedzone/");
    assert_issued_form(case, 'Z', &zone_id);
    assert_announces(case, &created, &format!("/2013-04-01/hostedzone/{zone_id}"));

    // The change the same create submits: a second KIND, reported by the same response.
    let case = "the change a zone create submits";
    let reported = created
        .first("ChangeInfo/Id")
        .unwrap_or_else(|| panic!("case {case:?}: the reply must carry ChangeInfo/Id, got body {}", created.body))
        .to_string();
    assert_issued_form(case, 'C', &bare(case, &reported, "/change/"));

    // 2. A second zone: the ids are issued per resource, so two creates name two zones.
    let case = "a second hosted zone";
    let second = call(
        &router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body("issued-ids-two.example.com", "issued-ids-2", ""),
    )
    .await;
    assert_eq!(
        second.status, 201,
        "case {case:?}: creating the second hosted zone must be served, got {} with body {}",
        second.status, second.body
    );
    let other_id = bare(
        case,
        second
            .first("HostedZone/Id")
            .unwrap_or_else(|| panic!("case {case:?}: the reply must carry HostedZone/Id, got body {}", second.body)),
        "/hostedzone/",
    );
    assert_issued_form(case, 'Z', &other_id);
    assert_ne!(
        other_id, zone_id,
        "case {case:?}: each zone is issued its own id, got {other_id:?} twice"
    );

    // 3. A reusable delegation set: a third kind, minted by another handler and announced at its
    //    own path.
    let case = "the reusable delegation set a create mints";
    let set = call(
        &router,
        "POST",
        "/2013-04-01/delegationset",
        "<CreateReusableDelegationSetRequest \
         xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
         <CallerReference>issued-ids-set</CallerReference>\
         </CreateReusableDelegationSetRequest>",
    )
    .await;
    assert_eq!(
        set.status, 201,
        "case {case:?}: creating the delegation set must be served, got {} with body {}",
        set.status, set.body
    );
    let set_id = bare(
        case,
        set.first("DelegationSet/Id")
            .unwrap_or_else(|| panic!("case {case:?}: the reply must carry DelegationSet/Id, got body {}", set.body)),
        "/delegationset/",
    );
    assert_issued_form(case, 'N', &set_id);
    assert_announces(case, &set, &format!("/2013-04-01/delegationset/{set_id}"));

    // 4. A change submitted against an existing zone: the kind a create does not mint, issued by
    //    the operation a client polls afterwards.
    let case = "the change a record-set batch submits";
    let changed = call(
        &router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset/"),
        &change_batch_body(
            &change_element(
                "CREATE",
                &RecordRow {
                    name: "issued.issued-ids.example.com",
                    rr_type: "A",
                    ttl: 300,
                    values: &["192.0.2.10"],
                },
            ),
            None,
        ),
    )
    .await;
    assert_eq!(
        changed.status, 200,
        "case {case:?}: the change must be served, got {} with body {}",
        changed.status, changed.body
    );
    let reported = changed
        .first("ChangeInfo/Id")
        .unwrap_or_else(|| panic!("case {case:?}: the reply must carry ChangeInfo/Id, got body {}", changed.body))
        .to_string();
    assert_issued_form(case, 'C', &bare(case, &reported, "/change/"));
}
