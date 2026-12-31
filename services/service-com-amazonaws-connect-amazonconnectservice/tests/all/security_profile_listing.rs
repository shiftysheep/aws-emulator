// SPDX-License-Identifier: CC0-1.0

//! `ListSecurityProfiles` — the security profiles of one instance, driven over HTTP through
//! the same `MultiServiceRouter` the emulator serves with.
//!
//! RULE under test: a listing of an instance's security profiles reports the profiles that
//! instance really holds — the managed ones `CreateInstance` provisioned it with and every
//! profile a caller created in it — as summaries projected off the SAME stored records
//! `DescribeSecurityProfile` reports, one `MaxResults`-sized page at a time in identifier
//! order; an instance the account does not hold is refused with the service's modelled 404 and
//! a cursor this service never issued with its modelled 400.
//!
//! Each rule is asserted over a TABLE of inputs rather than over one recorded call. The rows
//! differ along what the rule generalises over:
//!
//! * which request minted the instance (every `DirectoryType` member, an alias and none, tags
//!   and none, more than one region), since the provisioned set is a property of a created
//!   instance rather than of one request's shape;
//! * every managed profile name a new instance is born with, not only the one the probe
//!   filtered for;
//! * how many profiles a caller added on top, and whether one of them has since been deleted;
//! * the page size: both published bounds of the member's own `@range`, sizes between them,
//!   a size past the population, and no size at all;
//! * each way a request can name an instance the store cannot serve a listing for, and each
//!   way a page cursor can name no position in the scan.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state as connect_state;

use super::harness::{
    connect_managed, looks_like_a_uuid, query, Answer, Connect, ABSENT_ID, RESOURCE_NOT_FOUND,
};

/// The modelled `@range` bounds of `com.amazonaws.connect#MaxResult1000`, the shape
/// `ListSecurityProfiles`'s `MaxResults` targets
/// (`smithy_query(query="operation",operation="ListSecurityProfiles")` -> `MaxResults` range
/// min 1 max 1000).
const MAX_RESULTS_MINIMUM: i32 = 1;
/// See [`MAX_RESULTS_MINIMUM`].
const MAX_RESULTS_MAXIMUM: i32 = 1000;

impl Connect {
    /// `ListSecurityProfiles`: `GET /security-profiles-summary/{InstanceId}`.
    async fn list_security_profiles(
        &self,
        instance_id: &str,
        max_results: Option<i32>,
        token: Option<&str>,
    ) -> Answer {
        self.send_answer(
            "GET",
            &format!(
                "/security-profiles-summary/{instance_id}{}",
                query(max_results, token, "", &[])
            ),
            None,
        )
        .await
    }
}

/// `CreateSecurityProfile` of `name`, handing back the identifier it minted.
async fn profile_named(connect: &Connect, instance_id: &str, name: &str) -> String {
    let created = connect
        .send_answer(
            "PUT",
            &format!("/security-profiles/{instance_id}"),
            Some(json!({ "SecurityProfileName": name })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "CreateSecurityProfile {name}: got {} {}",
        created.status, created.body
    );
    created.body["SecurityProfileId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateSecurityProfile answers a SecurityProfileId, got {}", created.body))
        .to_string()
}

/// `DescribeSecurityProfile`: the read a summary is checked against.
async fn read_profile(connect: &Connect, instance_id: &str, profile_id: &str) -> Answer {
    connect
        .send_answer(
            "GET",
            &format!("/security-profiles/{instance_id}/{profile_id}"),
            None,
        )
        .await
}

/// `DeleteSecurityProfile`.
async fn drop_profile(connect: &Connect, instance_id: &str, profile_id: &str) -> Answer {
    connect
        .send_answer(
            "DELETE",
            &format!("/security-profiles/{instance_id}/{profile_id}"),
            None,
        )
        .await
}

/// The summaries one served listing carries, keyed by `Name`.
fn summaries_by_name(answer: &Answer) -> BTreeMap<String, Value> {
    answer.body["SecurityProfileSummaryList"]
        .as_array()
        .unwrap_or_else(|| panic!("a SecurityProfileSummaryList, got {}", answer.body))
        .iter()
        .map(|entry| {
            (
                entry["Name"]
                    .as_str()
                    .unwrap_or_else(|| panic!("a summary carries a Name, got {entry}"))
                    .to_string(),
                entry.clone(),
            )
        })
        .collect()
}

/// Every `Id` a served listing carries, in the order the page listed them.
fn summary_ids(answer: &Answer) -> Vec<String> {
    answer.body["SecurityProfileSummaryList"]
        .as_array()
        .unwrap_or_else(|| panic!("a SecurityProfileSummaryList, got {}", answer.body))
        .iter()
        .map(|entry| {
            entry["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("a summary carries an Id, got {entry}"))
                .to_string()
        })
        .collect()
}

/// The `CreateInstance` requests the provisioned-set suite spans, each paired with the region
/// its call is signed for: the provisioned profiles are a property of a created instance, not
/// of one request's shape.
fn instance_requests() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "connect-managed, both channels, untagged",
            "us-east-1",
            connect_managed("profilesone"),
        ),
        (
            "saml, inbound only, one tag, another region",
            "eu-west-2",
            json!({
                "IdentityManagementType": "SAML",
                "InstanceAlias": "profilestwo",
                "InboundCallsEnabled": true,
                "OutboundCallsEnabled": false,
                "Tags": { "env": "prod" },
            }),
        ),
        (
            "existing directory, no alias, outbound only",
            "ap-northeast-1",
            json!({
                "IdentityManagementType": "EXISTING_DIRECTORY",
                "DirectoryId": "d-0123456789",
                "InboundCallsEnabled": false,
                "OutboundCallsEnabled": true,
            }),
        ),
    ]
}

/// RULE: a created instance already holds the security profiles AWS provisions it with, so a
/// listing reports that whole managed set — each one a stored profile of the instance with its
/// own minted id, the instance-scoped ARN built from it and the managed type — on an instance
/// nobody has created a profile in, and `DescribeSecurityProfile` reads each of them back.
#[tokio::test]
async fn a_new_instance_is_born_with_its_managed_security_profiles() {
    for (case, region, body) in instance_requests() {
        let connect = Connect::in_region(region);
        let (instance_id, instance_arn) = connect.create_instance(body).await;

        let listed = connect.list_security_profiles(&instance_id, None, None).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected HTTP 200, got {} {}",
            listed.status, listed.body
        );
        assert_eq!(
            listed.body["NextToken"],
            Value::Null,
            "case {case:?}: the whole provisioned set fits one default page, got {}",
            listed.body
        );

        let summaries = summaries_by_name(&listed);
        assert_eq!(
            summaries.len(),
            connect_state::DEFAULT_SECURITY_PROFILE_NAMES.len(),
            "case {case:?}: expected the {} provisioned profiles, got {}",
            connect_state::DEFAULT_SECURITY_PROFILE_NAMES.len(),
            listed.body
        );

        let mut seen: BTreeSet<String> = BTreeSet::new();
        for name in connect_state::DEFAULT_SECURITY_PROFILE_NAMES {
            let summary = summaries.get(name).unwrap_or_else(|| {
                panic!("case {case:?}: the provisioned profile {name:?} is missing from {}", listed.body)
            });
            let id = summary["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}/{name:?}: an Id, got {summary}"))
                .to_string();
            assert!(
                looks_like_a_uuid(&id),
                "case {case:?}/{name:?}: expected an identifier of the form this service mints, \
                 got {id:?}"
            );
            assert!(
                seen.insert(id.clone()),
                "case {case:?}/{name:?}: expected a fresh id, got the already-seen {id:?}"
            );
            assert_eq!(
                summary["Arn"],
                json!(format!(
                    "{instance_arn}/{}/{id}",
                    connect_state::SECURITY_PROFILE_SEGMENT
                )),
                "case {case:?}/{name:?}: a profile's ARN is its instance's ARN plus the \
                 security-profile segment and its own id, got {summary}"
            );
            assert_eq!(
                summary["Type"],
                json!(connect_state::SECURITY_PROFILE_TYPE_AWS_MANAGED),
                "case {case:?}/{name:?}: a provisioned profile is AWS managed, got {summary}"
            );
            assert_eq!(
                summary["LastModifiedRegion"],
                json!(region),
                "case {case:?}/{name:?}: LastModifiedRegion, got {summary}"
            );
            assert!(
                summary["LastModifiedTime"].is_number(),
                "case {case:?}/{name:?}: expected a LastModifiedTime, got {summary}"
            );

            // The summary is a projection of a STORED profile, so the read of that same
            // identifier answers for it and agrees with the summary member for member.
            let read = read_profile(&connect, &instance_id, &id).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}/{name:?}: expected the summary's id to read back, got {} {}",
                read.status, read.body
            );
            let profile = &read.body["SecurityProfile"];
            for (member, summary_member) in [
                ("Id", "Id"),
                ("Arn", "Arn"),
                ("SecurityProfileName", "Name"),
                ("Type", "Type"),
            ] {
                assert_eq!(
                    profile[member], summary[summary_member],
                    "case {case:?}/{name:?}: the read's {member} and the summary's \
                     {summary_member} describe one profile, got {profile} and {summary}"
                );
            }
        }
    }
}

/// RULE: the listing reports what the store holds, so a profile a caller created joins it
/// (as a customer-managed profile beside the provisioned ones) and a profile a delete removed
/// leaves it, while the provisioned set stays whatever the caller does to its own profiles.
#[tokio::test]
async fn a_created_profile_joins_the_listing_and_a_deleted_one_leaves_it() {
    // The rows differ along how many profiles the caller added and along the names themselves,
    // including one carrying the punctuation the name's published expression admits
    // (`smithy_query(query="operation",operation="CreateSecurityProfile")` ->
    // `SecurityProfileName` pattern `^[ a-zA-Z0-9_@-]+$`).
    for (case, names) in [
        ("one added profile", vec!["FloorAgent"]),
        ("several added profiles", vec!["Supervisor", "RecordingsAnalyst", "Team_Lead@-1"]),
    ] {
        let connect = Connect::new();
        let (instance_id, _arn) = connect
            .create_instance(connect_managed(&format!("listing-{}", names.len())))
            .await;

        let mut created: Vec<(String, String)> = Vec::new();
        for name in &names {
            created.push((
                (*name).to_string(),
                profile_named(&connect, &instance_id, name).await,
            ));
        }

        let listed = connect.list_security_profiles(&instance_id, None, None).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected HTTP 200, got {} {}",
            listed.status, listed.body
        );
        let summaries = summaries_by_name(&listed);
        assert_eq!(
            summaries.len(),
            connect_state::DEFAULT_SECURITY_PROFILE_NAMES.len() + names.len(),
            "case {case:?}: expected the provisioned set plus {} created profiles, got {}",
            names.len(),
            listed.body
        );
        for (name, id) in &created {
            let summary = summaries
                .get(name)
                .unwrap_or_else(|| panic!("case {case:?}: {name:?} is missing from {}", listed.body));
            assert_eq!(
                summary["Id"],
                json!(id),
                "case {case:?}/{name:?}: the summary carries the id the create minted, got {summary}"
            );
            assert_eq!(
                summary["Type"],
                json!(connect_state::SECURITY_PROFILE_TYPE_CUSTOMER_MANAGED),
                "case {case:?}/{name:?}: a created profile is customer managed, got {summary}"
            );
        }

        // Deleting the first created profile takes it out of the listing and leaves every
        // other profile of the instance where it was.
        let (dropped_name, dropped_id) = created.remove(0);
        let deleted = drop_profile(&connect, &instance_id, &dropped_id).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: DeleteSecurityProfile got {} {}",
            deleted.status, deleted.body
        );

        let after = connect.list_security_profiles(&instance_id, None, None).await;
        let remaining = summaries_by_name(&after);
        assert!(
            !remaining.contains_key(&dropped_name),
            "case {case:?}: expected {dropped_name:?} to be gone from {}",
            after.body
        );
        for name in connect_state::DEFAULT_SECURITY_PROFILE_NAMES {
            assert!(
                remaining.contains_key(name),
                "case {case:?}: the provisioned profile {name:?} survives a delete of another, \
                 got {}",
                after.body
            );
        }
        for (name, id) in &created {
            assert_eq!(
                remaining.get(name).map(|summary| summary["Id"].clone()),
                Some(json!(id)),
                "case {case:?}/{name:?}: a profile nobody deleted stays in the listing, got {}",
                after.body
            );
        }
    }
}

/// RULE: the listing is cut into `MaxResults`-sized pages in identifier order, each page
/// carrying a cursor only while profiles remain beyond it, so walking the cursors covers every
/// profile of the instance exactly once whatever the page size.
#[tokio::test]
async fn the_listing_pages_over_every_profile_exactly_once() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("profile-pages"))
        .await;
    for index in 0..3 {
        profile_named(&connect, &instance_id, &format!("Added{index}")).await;
    }
    let population = connect_state::DEFAULT_SECURITY_PROFILE_NAMES.len() + 3;

    // The whole listing, as the service orders it, read in one page.
    let whole = connect
        .list_security_profiles(&instance_id, Some(MAX_RESULTS_MAXIMUM), None)
        .await;
    assert_eq!(
        whole.status, 200,
        "the published page-size maximum is served, got {} {}",
        whole.status, whole.body
    );
    let every_id = summary_ids(&whole);
    assert_eq!(
        every_id.len(),
        population,
        "expected every profile of the instance in one page, got {}",
        whole.body
    );
    let mut ordered = every_id.clone();
    ordered.sort();
    assert_eq!(
        every_id, ordered,
        "expected the page in ascending identifier order, got {every_id:?}"
    );

    // Both published bounds of the page size, the sizes between them, the population itself,
    // one past it, and no page size at all.
    let sizes: Vec<(String, Option<i32>)> = vec![
        ("no page size at all".to_string(), None),
        (
            format!("the range minimum ({MAX_RESULTS_MINIMUM})"),
            Some(MAX_RESULTS_MINIMUM),
        ),
        ("two at a time".to_string(), Some(2)),
        ("the whole population".to_string(), Some(population as i32)),
        ("one past the population".to_string(), Some(population as i32 + 1)),
        (
            format!("the range maximum ({MAX_RESULTS_MAXIMUM})"),
            Some(MAX_RESULTS_MAXIMUM),
        ),
    ];
    for (case, max_results) in sizes {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let answer = connect
                .list_security_profiles(&instance_id, max_results, token.as_deref())
                .await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected HTTP 200, got {} {}",
                answer.status, answer.body
            );
            let page = summary_ids(&answer);
            if let Some(size) = max_results {
                assert!(
                    page.len() <= size as usize,
                    "case {case:?}: a page holds at most {size} summaries, got {}",
                    answer.body
                );
            }
            walked.extend(page);
            pages += 1;
            assert!(
                pages <= population + 1,
                "case {case:?}: the walk must terminate, got {pages} pages for {population} \
                 profiles"
            );
            token = answer.body["NextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            walked, every_id,
            "case {case:?}: the walk covers every profile exactly once, in order, got \
             {walked:?}"
        );
    }
}

/// One request the store cannot serve a listing for: the instance label it addresses, the page
/// cursor it carries, and the refusal it must answer.
struct Refusal {
    case: String,
    instance: String,
    token: Option<String>,
    status: u16,
    error_code: &'static str,
    message: String,
}

/// RULE: a listing the store cannot serve is refused in the class of the cause — an instance
/// this account does not hold is the service's modelled 404 in its fixed not-found sentence, a
/// label of a form this service never mints is the modelled 400 naming the member, and a
/// cursor this service never issued is the modelled 400 in the invalid-token sentence —
/// never an empty page and never a 501.
#[tokio::test]
async fn a_listing_the_store_cannot_serve_is_refused() {
    let connect = Connect::new();
    let (instance_id, _arn) = connect
        .create_instance(connect_managed("profile-listing-misses"))
        .await;
    let (retired_id, _retired_arn) = connect
        .create_instance(connect_managed("profile-listing-retired"))
        .await;
    let gone = connect
        .send_answer("DELETE", &format!("/instance/{retired_id}"), None)
        .await;
    assert_eq!(
        gone.status, 200,
        "the fixture's DeleteInstance must be served, got {} {}",
        gone.status, gone.body
    );

    // The rows differ along WHICH part of the request the store cannot act on: the instance
    // label (never allocated, retired by a delete, or of a form this service does not mint)
    // and the page cursor (text that is no token, an odd hex length, hex that decodes to
    // bytes which are not UTF-8).
    let mut rows: Vec<Refusal> = vec![
        Refusal {
            case: "an instance identifier the account was never given".to_string(),
            instance: ABSENT_ID.to_string(),
            token: None,
            status: 404,
            error_code: "ResourceNotFoundException",
            message: RESOURCE_NOT_FOUND.to_string(),
        },
        Refusal {
            case: "an instance identifier a delete retired".to_string(),
            instance: retired_id.clone(),
            token: None,
            status: 404,
            error_code: "ResourceNotFoundException",
            message: RESOURCE_NOT_FOUND.to_string(),
        },
        Refusal {
            case: "a label of a form this service never mints".to_string(),
            instance: "not-an-identifier".to_string(),
            token: None,
            status: 400,
            error_code: "InvalidParameterException",
            message: "Invalid parameter: InstanceId".to_string(),
        },
    ];
    for token in ["not-a-token", "zz", "0", "ff"] {
        rows.push(Refusal {
            case: format!("a page cursor this service never issued ({token})"),
            instance: instance_id.clone(),
            token: Some(token.to_string()),
            status: 400,
            error_code: "InvalidParameterException",
            message: connect_state::INVALID_NEXT_TOKEN_MESSAGE.to_string(),
        });
    }

    for row in rows {
        let Refusal {
            case,
            instance,
            token,
            status,
            error_code,
            message,
        } = row;
        let answer = connect
            .list_security_profiles(&instance, None, token.as_deref())
            .await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected HTTP {status}, got {} {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code, error_code,
            "case {case:?}: expected {error_code}, got {:?} {}",
            answer.error_code, answer.body
        );
        assert_eq!(
            answer.body["Message"].as_str(),
            Some(message.as_str()),
            "case {case:?}: expected the plane's sentence {message:?}, got {}",
            answer.body
        );
    }
}
