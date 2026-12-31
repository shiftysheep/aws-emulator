// SPDX-License-Identifier: CC0-1.0

//! The DOMAIN VERIFICATION slice: what a start stores, what a read of it reports, and what a
//! delete takes away.
//!
//! RULE under test: **a domain verification is a resource of this service's own — "Starts the
//! domain verification process for a custom domain name" (`StartDomainVerification`'s own
//! documentation) — so one start per domain name of the account persists a record carrying a
//! `dv-` id, the ARN of the request's region and account, the domain the caller named, the TXT
//! record challenge its owner has to publish and the tags the start sent; every later read
//! reports that stored record rather than echoing a request, a second start for a domain the
//! account already verifies is the modelled `ConflictException` (409), and a delete removes the
//! record so a later read is the modelled `ResourceNotFoundException` (404) and the domain can
//! be verified again.**
//!
//! The rows differ along what the rule generalises over: the FORM of the domain name (two
//! labels, a sub-domain, a hyphenated label, a digit-leading label, the shortest name the
//! modelled `@length` admits, a spelling in upper case, a spelling carrying the root dot),
//! whether the start carries TAGS, whether it carries a `clientToken`, and the FORM the later
//! read addresses the verification in (the bare id, the ARN).
//!
//! The refusal rows differ along WHY the request cannot be carried out: a `domainName` that is
//! no domain name at all (each refused form on its own row), a domain the account already
//! verifies, a `clientToken` replayed for another domain, and an identifier that names no
//! stored verification — before and after a delete, in both identifier forms.
//!
//! Every case drives the service the way a client does — one signed restJson1 request through
//! the router that mounts it — and reads the effect back out of a LATER request, so no row can
//! pass on a canned body.

use serde_json::{json, Value};

use crate::resource_not_found_messages::{absent_id, assert_not_found};
use crate::vpclattice_service_slice::{
    as_label, expected_arn, is_lattice_id, is_timestamp, message_of, Answer, Lattice,
};

/// The ARN resource kind and the id prefix of a domain verification, as the modelled patterns
/// spell them (`DomainVerificationArn`: `…:domainverification/dv-…`, `DomainVerificationId`:
/// `^dv-[a-fA-F0-9]{17}$`). Written out here rather than read from the service, so no row can
/// pass by agreeing with the code under test.
const VERIFICATION_KIND: &str = "domainverification";
const VERIFICATION_PREFIX: &str = "dv-";

/// The name an error MESSAGE calls this resource by, per the PATH that raises the refusal.
///
/// SOURCE: recorded AWS behaviour — a READ of a verification the account does not hold is
/// refused with `"DomainVerification <identifier> cannot be found."`, the construction every
/// kind of this service follows, while the DELETE of one is refused with
/// `"CustomDomainVerification <identifier> not found"`, which carries another name for the
/// resource and no closing period. Written out here rather than read from the service, so no
/// row can pass by agreeing with the code under test.
const READ_LABEL: &str = "DomainVerification";
const DELETE_LABEL: &str = "CustomDomainVerification";

/// Assert one DELETE refused because its identifier names no stored verification: the modelled
/// 404, the wire code, AWS's sentence for that path over the submitted identifier, and the
/// exception's required structured members.
fn assert_delete_not_found(case: &str, answer: &Answer, identifier: &str) {
    assert_eq!(
        answer.status, 404,
        "case {case:?}: expected 404, got {} / {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code.as_deref(),
        Some("ResourceNotFoundException"),
        "case {case:?}: expected the ResourceNotFoundException wire code, got {:?} / {}",
        answer.error_code,
        answer.body
    );
    let message = message_of(case, answer);
    assert_eq!(
        message,
        format!("{DELETE_LABEL} {identifier} not found"),
        "case {case:?}: expected AWS's sentence for a delete of an absent verification, got \
         {message:?}"
    );
    assert_eq!(
        answer.body["resourceId"].as_str(),
        Some(identifier),
        "case {case:?}: expected resourceId to name the requested verification, got {}",
        answer.body
    );
    assert!(
        answer.body["resourceType"]
            .as_str()
            .is_some_and(|kind| !kind.is_empty()),
        "case {case:?}: the exception must carry the required resourceType member, got {}",
        answer.body
    );
}

/// The status a verification whose challenge has not been read carries, from the modelled
/// enum (`smithy_query(query="shape",shape="VerificationStatus")`).
const STATUS_PENDING: &str = "PENDING";

/// The label the TXT record challenge is published under, prefixed onto the domain being
/// verified.
const CHALLENGE_LABEL: &str = "_vpc-lattice-domain-verification";

/// Start the verification of one domain.
async fn start_verification(lattice: &Lattice, body: Value) -> Answer {
    lattice.call("POST", "/domainverifications", Some(body)).await
}

/// Read one verification back, by whichever form the caller holds.
async fn get_verification(lattice: &Lattice, identifier: &str) -> Answer {
    lattice
        .call(
            "GET",
            &format!("/domainverifications/{}", as_label(identifier)),
            None,
        )
        .await
}

/// Delete one verification, by whichever form the caller holds.
async fn delete_verification(lattice: &Lattice, identifier: &str) -> Answer {
    lattice
        .call(
            "DELETE",
            &format!("/domainverifications/{}", as_label(identifier)),
            None,
        )
        .await
}

/// One page of the account's verifications.
async fn list_verifications(lattice: &Lattice, query: &str) -> Answer {
    let path = if query.is_empty() {
        "/domainverifications".to_string()
    } else {
        format!("/domainverifications?{query}")
    };
    lattice.call("GET", &path, None).await
}

/// A domain name as names are COMPARED: without the trailing dot that spells the root, and
/// case-folded (RFC 4343). Written out here so the expected challenge name is built in the
/// test rather than read from the service.
fn folded(domain_name: &str) -> String {
    let named = domain_name.trim();
    named
        .strip_suffix('.')
        .unwrap_or(named)
        .to_ascii_lowercase()
}

/// Whether `value` is a challenge value of the form this service issues: lowercase hex, long
/// enough that two verifications are never told to publish one value.
fn is_challenge_value(value: &str) -> bool {
    value.len() >= 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

/// Assert the members every answer about one verification carries, whichever operation
/// answered it: the id and ARN the service minted, the domain the request named, the pending
/// status and the challenge published under that domain.
fn assert_verification(case: &str, answer: &Answer, domain_name: &str) -> (String, String) {
    let id = answer.body["id"].as_str().unwrap_or_else(|| {
        panic!("case {case:?}: the answer must carry the required id member, got {}", answer.body)
    });
    assert!(
        is_lattice_id(id, VERIFICATION_PREFIX),
        "case {case:?}: expected an id of the modelled `dv-` form, got {id:?}"
    );
    let arn = answer.body["arn"].as_str().unwrap_or_else(|| {
        panic!("case {case:?}: the answer must carry the required arn member, got {}", answer.body)
    });
    assert_eq!(
        arn,
        expected_arn(VERIFICATION_KIND, id),
        "case {case:?}: expected the ARN of the request's region and the emulator's account, \
         got {arn:?}"
    );
    assert_eq!(
        answer.body["domainName"].as_str(),
        Some(domain_name),
        "case {case:?}: expected the domain name the request named, got {}",
        answer.body
    );
    assert_eq!(
        answer.body["status"].as_str(),
        Some(STATUS_PENDING),
        "case {case:?}: expected the pending status, got {}",
        answer.body
    );
    let challenge_name = answer.body["txtMethodConfig"]["name"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the answer must carry the TXT record name, got {}",
                answer.body
            )
        });
    assert_eq!(
        challenge_name,
        format!("{CHALLENGE_LABEL}.{}", folded(domain_name)),
        "case {case:?}: expected the challenge published under the domain itself, got \
         {challenge_name:?}"
    );
    let challenge_value = answer.body["txtMethodConfig"]["value"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the answer must carry the TXT record value, got {}",
                answer.body
            )
        });
    assert!(
        is_challenge_value(challenge_value),
        "case {case:?}: expected a drawn challenge value, got {challenge_value:?}"
    );
    (id.to_string(), challenge_value.to_string())
}

/// RULE: a start persists one verification of the domain it names and every later read of it —
/// by the bare id and by the ARN — reports that stored record.
#[tokio::test]
async fn a_started_verification_is_stored_and_read_back() {
    // (case, the domain name as the request spells it, the tags the start sends)
    let rows: &[(&str, &str, Option<Value>)] = &[
        ("two labels", "example.com", None),
        ("a sub-domain", "lattice.example.com", Some(json!({"team": "platform"}))),
        ("a hyphenated label", "my-lattice-domain.example.net", None),
        ("a digit-leading label", "7lattice.example.org", Some(json!({"env": "test", "owner": "a"}))),
        // The shortest name the modelled `@length(3, 255)` admits that is still a name.
        ("the shortest modelled name", "a.co", None),
        ("a spelling in upper case", "Upper.EXAMPLE.com", None),
        ("a spelling carrying the root dot", "rooted.example.com.", None),
    ];
    let lattice = Lattice::new();
    let mut challenges: Vec<String> = Vec::new();
    for (case, domain_name, tags) in rows {
        let mut body = json!({"domainName": domain_name});
        if let Some(tags) = tags {
            body["tags"] = tags.clone();
        }
        let started = start_verification(&lattice, body).await;
        assert_eq!(
            started.status, 201,
            "case {case:?}: expected the modelled 201, got {} / {}",
            started.status, started.body
        );
        let (id, challenge) = assert_verification(case, &started, domain_name);
        assert!(
            !challenges.contains(&challenge),
            "case {case:?}: expected a challenge no other verification was told to publish, \
             got {challenge:?} again"
        );
        challenges.push(challenge.clone());

        // Read back in both modelled identifier forms: the same stored record each time.
        let arn = started.str_field("arn");
        for (form, identifier) in [("by id", id.clone()), ("by arn", arn)] {
            let read = get_verification(&lattice, &identifier).await;
            assert_eq!(
                read.status, 200,
                "case {case:?} {form}: expected 200, got {} / {}",
                read.status, read.body
            );
            let (read_id, read_challenge) = assert_verification(case, &read, domain_name);
            assert_eq!(
                read_id, id,
                "case {case:?} {form}: expected the stored verification {id:?}, got {read_id:?}"
            );
            assert_eq!(
                read_challenge, challenge,
                "case {case:?} {form}: expected the challenge the start issued {challenge:?}, \
                 got {read_challenge:?}"
            );
            assert!(
                is_timestamp(&read.body["createdAt"]),
                "case {case:?} {form}: expected a createdAt instant, got {}",
                read.body
            );
            assert!(
                read.body["lastVerifiedTime"].is_null(),
                "case {case:?} {form}: a challenge nothing has read must leave \
                 lastVerifiedTime absent, got {}",
                read.body
            );
            assert_eq!(
                &read.body["tags"],
                tags.as_ref().unwrap_or(&json!({})),
                "case {case:?} {form}: expected the tags the start stored, got {}",
                read.body
            );
        }
    }
}

/// RULE: the account verifies one domain once — a second start for a domain it already
/// verifies, however that domain is spelled, is the modelled conflict over the record that
/// holds it, and the stored verification is untouched.
#[tokio::test]
async fn a_second_start_for_one_domain_is_a_conflict() {
    // (case, the spelling the second start sends for the domain `example.com`)
    let rows: &[(&str, &str)] = &[
        ("the same spelling", "second.example.com"),
        ("another case", "SECOND.example.com"),
        ("the root dot", "second.example.com."),
    ];
    for (case, spelling) in rows {
        let lattice = Lattice::new();
        let first = start_verification(&lattice, json!({"domainName": "second.example.com"})).await;
        assert_eq!(
            first.status, 201,
            "case {case:?}: the first start must succeed, got {} / {}",
            first.status, first.body
        );
        let id = first.str_field("id");

        let again = start_verification(&lattice, json!({"domainName": spelling})).await;
        assert_eq!(
            again.status, 409,
            "case {case:?}: expected the modelled 409, got {} / {}",
            again.status, again.body
        );
        assert_eq!(
            again.error_code.as_deref(),
            Some("ConflictException"),
            "case {case:?}: expected the ConflictException wire code, got {:?} / {}",
            again.error_code,
            again.body
        );
        let message = message_of(case, &again);
        assert!(
            message.contains(spelling) && message.contains("already exists"),
            "case {case:?}: expected a conflict naming the submitted domain {spelling:?}, \
             got {message:?}"
        );
        assert_eq!(
            again.body["resourceId"].as_str(),
            Some(id.as_str()),
            "case {case:?}: expected the conflict to name the verification that holds the \
             domain, got {}",
            again.body
        );

        // Nothing was changed by the refusal: the first verification is still there.
        let read = get_verification(&lattice, &id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the stored verification must survive the refusal, got {} / {}",
            read.status, read.body
        );
    }
}

/// RULE: a `clientToken` retry answers the verification the first start created — challenge
/// included — while the same token replayed for another domain is the modelled conflict.
#[tokio::test]
async fn a_client_token_retry_answers_the_first_verification() {
    let lattice = Lattice::new();
    let token = "idempotent-domain-verification-1";
    let first = start_verification(
        &lattice,
        json!({"domainName": "token.example.com", "clientToken": token}),
    )
    .await;
    assert_eq!(
        first.status, 201,
        "the first start must succeed, got {} / {}",
        first.status, first.body
    );
    let retried = start_verification(
        &lattice,
        json!({"domainName": "token.example.com", "clientToken": token}),
    )
    .await;
    assert_eq!(
        retried.status, 201,
        "case \"a retry of the same start\": expected the modelled 201, got {} / {}",
        retried.status, retried.body
    );
    assert_eq!(
        retried.body, first.body,
        "case \"a retry of the same start\": expected the first verification back, got {}",
        retried.body
    );

    let reused = start_verification(
        &lattice,
        json!({"domainName": "other.example.com", "clientToken": token}),
    )
    .await;
    assert_eq!(
        reused.status, 409,
        "case \"the token replayed for another domain\": expected the modelled 409, got {} / {}",
        reused.status, reused.body
    );
    assert_eq!(
        reused.error_code.as_deref(),
        Some("ConflictException"),
        "case \"the token replayed for another domain\": expected the ConflictException wire \
         code, got {:?} / {}",
        reused.error_code,
        reused.body
    );
}

/// RULE: a delete takes the verification away — a later read of it, in either identifier form,
/// is the modelled not-found, deleting it again is too, and the domain can be verified again
/// under a NEW verification with a new challenge.
#[tokio::test]
async fn a_deleted_verification_reads_not_found() {
    // (case, the identifier form the delete addresses the verification in)
    let rows: &[(&str, bool)] = &[("deleted by id", false), ("deleted by arn", true)];
    for (case, by_arn) in rows {
        let lattice = Lattice::new();
        let started =
            start_verification(&lattice, json!({"domainName": "deleted.example.com"})).await;
        assert_eq!(
            started.status, 201,
            "case {case:?}: the start must succeed, got {} / {}",
            started.status, started.body
        );
        let id = started.str_field("id");
        let arn = started.str_field("arn");
        let challenge = started.body["txtMethodConfig"]["value"]
            .as_str()
            .expect("the start answers a challenge value")
            .to_string();
        let addressed = if *by_arn { arn.clone() } else { id.clone() };

        let deleted = delete_verification(&lattice, &addressed).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected the modelled 200, got {} / {}",
            deleted.status, deleted.body
        );
        assert!(
            deleted
                .body
                .as_object()
                .is_none_or(serde_json::Map::is_empty),
            "case {case:?}: a response the model gives no member must carry none, got {}",
            deleted.body
        );

        // The record is gone for every reader, in both identifier forms.
        for (form, identifier) in [("by id", id.clone()), ("by arn", arn.clone())] {
            let read = get_verification(&lattice, &identifier).await;
            assert_not_found(
                &read,
                &format!("{case} read {form}"),
                READ_LABEL,
                &identifier,
            );
        }
        let again = delete_verification(&lattice, &addressed).await;
        assert_delete_not_found(&format!("{case} deleted twice"), &again, &addressed);

        // The domain is free again, and the verification that takes it is a NEW one.
        let restarted =
            start_verification(&lattice, json!({"domainName": "deleted.example.com"})).await;
        assert_eq!(
            restarted.status, 201,
            "case {case:?}: the domain must be verifiable again, got {} / {}",
            restarted.status, restarted.body
        );
        let (new_id, new_challenge) =
            assert_verification(case, &restarted, "deleted.example.com");
        assert_ne!(
            new_id, id,
            "case {case:?}: expected a verification of its own after the delete, got {new_id:?}"
        );
        assert_ne!(
            new_challenge, challenge,
            "case {case:?}: expected a challenge of its own after the delete, got \
             {new_challenge:?}"
        );
    }
}

/// RULE: the listing reports every verification the account holds exactly once, in one stable
/// order, honouring `maxResults` and round-tripping `nextToken`; a verification that was
/// deleted is not in it, and a token this service never issued is the modelled
/// `ValidationException`.
#[tokio::test]
async fn the_listing_reports_every_stored_verification_once() {
    let lattice = Lattice::new();
    // Enough domains that a page smaller than the set has to be resumed, each a name of its
    // own so every row is one verification.
    let domains: Vec<String> = (0..5)
        .map(|index| format!("listed-{index}.example.com"))
        .collect();
    let mut stored: Vec<String> = Vec::new();
    for domain in &domains {
        let started = start_verification(&lattice, json!({"domainName": domain})).await;
        assert_eq!(
            started.status, 201,
            "case {domain:?}: the start must succeed, got {} / {}",
            started.status, started.body
        );
        stored.push(started.str_field("id"));
    }

    // (case, the page size the request asks for)
    let rows: &[(&str, Option<u32>)] = &[
        ("no maxResults", None),
        ("one item a page", Some(1)),
        ("two items a page", Some(2)),
        ("a page larger than the set", Some(100)),
    ];
    for (case, max_results) in rows {
        let mut listed: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // One page per stored verification is the worst case; the bound stops a broken token
        // round-trip from looping forever instead of failing.
        for _ in 0..16 {
            let mut query: Vec<String> = Vec::new();
            if let Some(max) = max_results {
                query.push(format!("maxResults={max}"));
            }
            if let Some(next) = &token {
                query.push(format!("nextToken={next}"));
            }
            let page = list_verifications(&lattice, &query.join("&")).await;
            assert_eq!(
                page.status, 200,
                "case {case:?}: expected 200, got {} / {}",
                page.status, page.body
            );
            let items = page.body["items"].as_array().cloned().unwrap_or_default();
            if let Some(max) = max_results {
                assert!(
                    items.len() <= *max as usize,
                    "case {case:?}: expected at most {max} items a page, got {}",
                    items.len()
                );
            }
            for item in &items {
                let id = item["id"].as_str().unwrap_or_else(|| {
                    panic!("case {case:?}: every item must carry its id, got {item}")
                });
                assert_eq!(
                    item["status"].as_str(),
                    Some(STATUS_PENDING),
                    "case {case:?}: expected the pending status in the summary, got {item}"
                );
                assert!(
                    item["txtMethodConfig"]["name"]
                        .as_str()
                        .is_some_and(|name| name.starts_with(CHALLENGE_LABEL)),
                    "case {case:?}: expected the challenge in the summary, got {item}"
                );
                assert!(
                    is_timestamp(&item["createdAt"]),
                    "case {case:?}: expected a createdAt instant in the summary, got {item}"
                );
                listed.push(id.to_string());
            }
            token = page.body["nextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        let mut sorted = listed.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(
            sorted.len(),
            listed.len(),
            "case {case:?}: expected no verification twice across the pages, got {listed:?}"
        );
        assert_eq!(
            listed, stored,
            "case {case:?}: expected every stored verification in creation order, got {listed:?}"
        );
    }

    // A deleted verification leaves the listing.
    let deleted = delete_verification(&lattice, &stored[0]).await;
    assert_eq!(
        deleted.status, 200,
        "the delete must succeed, got {} / {}",
        deleted.status, deleted.body
    );
    let page = list_verifications(&lattice, "").await;
    let remaining: Vec<String> = page.body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|item| item["id"].as_str().map(str::to_string))
        .collect();
    assert_eq!(
        remaining,
        stored[1..].to_vec(),
        "case \"after a delete\": expected the deleted verification to leave the listing, \
         got {remaining:?}"
    );

    // A token this service never issued is refused rather than read as the first page.
    let refused = list_verifications(&lattice, "nextToken=not-a-token-this-service-issued").await;
    assert_eq!(
        refused.status, 400,
        "case \"a token nothing issued\": expected the modelled 400, got {} / {}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.error_code.as_deref(),
        Some("ValidationException"),
        "case \"a token nothing issued\": expected the ValidationException wire code, got {:?} / {}",
        refused.error_code,
        refused.body
    );
}

/// RULE: an identifier that names no stored verification is the modelled not-found, whichever
/// operation of the slice resolves it.
#[tokio::test]
async fn an_identifier_that_names_nothing_is_not_found() {
    let lattice = Lattice::new();
    let absent = absent_id(VERIFICATION_PREFIX, "a");
    let absent_arn = expected_arn(VERIFICATION_KIND, &absent);
    // (case, the identifier, whether the delete or the read resolves it)
    let rows: &[(&str, &str, bool)] = &[
        ("read by an absent id", absent.as_str(), false),
        ("read by an absent arn", absent_arn.as_str(), false),
        ("delete by an absent id", absent.as_str(), true),
        ("delete by an absent arn", absent_arn.as_str(), true),
    ];
    for (case, identifier, deleting) in rows {
        if *deleting {
            let answer = delete_verification(&lattice, identifier).await;
            assert_delete_not_found(case, &answer, identifier);
        } else {
            let answer = get_verification(&lattice, identifier).await;
            assert_not_found(&answer, case, READ_LABEL, identifier);
        }
    }
}

/// RULE: the domain a verification is for has to BE a domain name — the challenge is a record
/// published under it — so a value of the modelled length that is no name is the modelled
/// `ValidationException` (400) over the member that carried it, and nothing is stored.
#[tokio::test]
async fn a_value_that_is_no_domain_name_is_refused() {
    // (case, the value sent as `domainName`) — each satisfies the modelled `@length(3, 255)`,
    // so every row reaches the handler rather than the request boundary.
    let rows: &[(&str, &str)] = &[
        ("one label", "nodots"),
        ("an empty label", "a..example.com"),
        ("an empty top-level label", "example."),
        ("a label starting with a hyphen", "-bad.example.com"),
        ("a label ending with a hyphen", "bad-.example.com"),
        ("a character no label carries", "exa mple.com"),
        ("an underscore", "under_score.example.com"),
        ("an address literal", "192.0.2.1"),
    ];
    let lattice = Lattice::new();
    for (case, domain_name) in rows {
        let refused = start_verification(&lattice, json!({"domainName": domain_name})).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected the modelled 400, got {} / {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected the ValidationException wire code, got {:?} / {}",
            refused.error_code,
            refused.body
        );
        let message = message_of(case, &refused);
        assert!(
            message.contains(domain_name),
            "case {case:?}: expected the refusal to quote the submitted value \
             {domain_name:?}, got {message:?}"
        );
        assert_eq!(
            refused.body["fieldList"][0]["name"].as_str(),
            Some("domainName"),
            "case {case:?}: expected the refusal to name the member it is about, got {}",
            refused.body
        );
    }

    // Nothing was stored for any refused row: a verification of one of them would be
    // readable, and a later start of a NAME is the first verification of the account.
    let accepted = start_verification(&lattice, json!({"domainName": "stored.example.com"})).await;
    assert_eq!(
        accepted.status, 201,
        "case \"a name after the refusals\": expected the modelled 201, got {} / {}",
        accepted.status, accepted.body
    );
}
