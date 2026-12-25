// SPDX-License-Identifier: CC0-1.0

//! The `NextToken` every listing of this service honours: one it ISSUED, and nothing
//! else.
//!
//! The position a continuation token names travels INSIDE the token — there is no page
//! kept on the side to look up — so a listing that only checks a token's SHAPE honours
//! any value of that shape, and a caller can name a position the service never offered:
//! a start key no record is stored under, one past every stored record (answered as a
//! success reporting an empty collection), or a position in a sibling collection. What
//! this API documents for such a value is a refusal, so these cases drive all six
//! listings over the classes of value a caller can assemble and over the cursors the
//! other listings issue.
//!
//! Every assertion goes over the wire, through the same router the emulator mounts. The
//! one exception is the two association kinds AppIntegrations publishes no create for,
//! which the harness seeds into the store the router serves from.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use super::harness::{encode_label, Emulator, Reply, SeededEventIntegrationAssociation, REGION};

/// The one wording every listing of this service refuses a `NextToken` it did not issue
/// with, carried by the modelled `InvalidRequestException` (HTTP 400).
const NOT_VALID_MESSAGE: &str = "The specified NextToken is not valid.";

/// One listing under test: the operation it answers for, the path it is bound to, the
/// query parameters that narrow it, the output member carrying the page, and the store
/// keys its records are held under — which is what a cursor of this listing names a
/// position by.
struct Listing {
    label: String,
    path: String,
    filter: String,
    member: &'static str,
    keys: Vec<String>,
}

/// The query string a request to `listing` carries: the parameters that narrow the
/// listing, plus whatever the case adds.
fn query_of(listing: &Listing, extra: &str) -> String {
    [listing.filter.as_str(), extra]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("&")
}

/// One page of `listing`, with `extra` appended to the parameters that narrow it.
async fn page(emulator: &Emulator, listing: &Listing, extra: &str) -> Reply {
    let query = query_of(listing, extra);
    let uri = if query.is_empty() {
        listing.path.clone()
    } else {
        format!("{}?{query}", listing.path)
    };
    emulator.send("GET", &uri, REGION, None).await
}

/// The `NextToken` `listing` issues for a page of one record, or `None` when it holds
/// too few records to leave a cursor behind.
async fn issued_token(emulator: &Emulator, listing: &Listing) -> Option<String> {
    let reply = page(emulator, listing, "maxResults=1").await;
    assert_eq!(
        reply.status,
        200,
        "case {}: expected HTTP 200 from the first page, got {} / {}",
        listing.label,
        reply.status,
        reply.body
    );
    reply.string("NextToken")
}

/// Assert `listing` refuses `token` as a position, in the class and the wording this
/// service gives that fault, and reports no page for it.
async fn assert_refused(emulator: &Emulator, listing: &Listing, case: &str, token: &str) {
    let reply = page(emulator, listing, &format!("nextToken={token}")).await;
    assert_eq!(
        (reply.status, reply.error_type.as_str()),
        (400, "InvalidRequestException"),
        "case {} / {case}: expected the token to be refused, got {} / {:?} with {}",
        listing.label,
        reply.status,
        reply.error_type,
        reply.body
    );
    assert_eq!(
        reply.message().as_deref(),
        Some(NOT_VALID_MESSAGE),
        "case {} / {case}: expected the refusal to say {NOT_VALID_MESSAGE:?}, got {:?}",
        listing.label,
        reply.message()
    );
    assert!(
        reply.field(listing.member).is_none(),
        "case {} / {case}: expected no page beside the refusal, got {}",
        listing.label,
        reply.body
    );
}

/// Create one application of `application_type` and answer its `(Id, Arn)`.
async fn create_application(
    emulator: &Emulator,
    name: &str,
    application_type: &str,
) -> (String, String) {
    let reply = emulator
        .send(
            "POST",
            "/applications",
            REGION,
            Some(json!({
                "Name": name,
                "Namespace": format!("{name}-namespace"),
                "ApplicationSourceConfig": {
                    "ExternalUrlConfig": { "AccessUrl": format!("https://example.com/{name}") }
                },
                "ApplicationType": application_type,
            })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "CreateApplication {name:?} must succeed so a listing has a record, got {} / {}",
        reply.status, reply.body
    );
    (
        reply.string("Id").expect("the create reported an Id"),
        reply.string("Arn").expect("the create reported an ARN"),
    )
}

/// Create one event integration under `name`.
async fn create_event_integration(emulator: &Emulator, name: &str) {
    let reply = emulator
        .send(
            "POST",
            "/eventIntegrations",
            REGION,
            Some(json!({
                "Name": name,
                "EventBridgeBus": "default",
                "EventFilter": { "Source": format!("aws.partner/demo/{name}") },
            })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "CreateEventIntegration {name:?} must succeed so a listing has a record, got {} / {}",
        reply.status, reply.body
    );
}

/// Create one data integration and answer its `Id`.
async fn create_data_integration(emulator: &Emulator, kms_key: &str, name: &str) -> String {
    let reply = emulator
        .send(
            "POST",
            "/dataIntegrations",
            REGION,
            Some(json!({
                "Name": name,
                "KmsKey": kms_key,
                "SourceURI": "s3://feed-bucket",
            })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "CreateDataIntegration {name:?} must succeed so a listing has a record, got {} / {}",
        reply.status, reply.body
    );
    reply.string("Id").expect("the create reported an Id")
}

/// Associate the data integration `id` with one client and answer the association's id.
/// A DataIntegration takes a single association, which is why that listing's sequence is
/// one record long.
async fn create_data_integration_association(emulator: &Emulator, id: &str, client: &str) -> String {
    let reply = emulator
        .send(
            "POST",
            &format!("/dataIntegrations/{}/associations", encode_label(id)),
            REGION,
            Some(json!({ "ClientId": client })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "CreateDataIntegrationAssociation for {id:?} must succeed so that listing has a record, \
         got {} / {}",
        reply.status, reply.body
    );
    reply
        .string("DataIntegrationAssociationId")
        .expect("the create reported the association id")
}

/// A store with every resource the six listings report, and the listings themselves —
/// including the two a cursor's scope distinguishes by the parent they walk under and the
/// filter they were called with.
async fn seeded_listings(emulator: &Emulator) -> Vec<Listing> {
    let kms_key = emulator.create_kms_key(REGION).await;

    let mut applications = Vec::new();
    // Two application types, so the type FILTER narrows the sequence a cursor belongs to
    // and a filtered listing of its own still leaves a cursor behind.
    for index in 0..3 {
        applications.push(
            create_application(emulator, &format!("cursor-app-{index}"), "STANDARD").await,
        );
    }
    let mut service_applications = Vec::new();
    for index in 0..2 {
        service_applications.push(
            create_application(emulator, &format!("cursor-service-app-{index}"), "SERVICE").await,
        );
    }

    let mut event_integrations = Vec::new();
    for index in 0..3 {
        let name = format!("cursor-integration-{index}");
        create_event_integration(emulator, &name).await;
        event_integrations.push(name);
    }

    let mut data_integrations = Vec::new();
    let mut data_integration_associations = Vec::new();
    for index in 0..2 {
        let id = create_data_integration(emulator, &kms_key, &format!("cursor-feed-{index}")).await;
        data_integration_associations.push(
            create_data_integration_association(emulator, &id, &format!("feed-client-{index}"))
                .await,
        );
        data_integrations.push(id);
    }

    // The two association kinds this API publishes no create for come into being on the
    // client's side, so the harness puts them in the store the router serves from. Two
    // parents apiece, so a cursor of one parent's associations can be replayed against
    // the other's.
    let (first_application, first_application_arn) = applications[0].clone();
    let (second_application, second_application_arn) = applications[1].clone();
    let first_application_associations: Vec<String> = emulator
        .seed_application_associations(
            &first_application,
            &first_application_arn,
            &["client-a", "client-b", "client-c"],
        )
        .into_iter()
        .map(|record| record.id)
        .collect();
    let second_application_associations: Vec<String> = emulator
        .seed_application_associations(
            &second_application,
            &second_application_arn,
            &["client-d", "client-e"],
        )
        .into_iter()
        .map(|record| record.id)
        .collect();

    let clients = |labels: &[&str]| -> Vec<SeededEventIntegrationAssociation> {
        labels
            .iter()
            .map(|label| {
                (
                    Some((*label).to_string()),
                    Some(format!("rule-{label}")),
                    BTreeMap::new(),
                )
            })
            .collect()
    };
    let first_event_associations: Vec<String> = emulator
        .seed_event_integration_associations(
            &event_integrations[0],
            &clients(&["client-f", "client-g", "client-h"]),
        )
        .into_iter()
        .map(|record| record.id)
        .collect();
    let second_event_associations: Vec<String> = emulator
        .seed_event_integration_associations(
            &event_integrations[1],
            &clients(&["client-i", "client-j"]),
        )
        .into_iter()
        .map(|record| record.id)
        .collect();

    let sorted = |keys: Vec<String>| -> Vec<String> {
        keys.into_iter().collect::<BTreeSet<_>>().into_iter().collect()
    };
    let every_application = sorted(
        applications
            .iter()
            .chain(service_applications.iter())
            .map(|(id, _)| id.clone())
            .collect(),
    );
    let service_application_ids: Vec<String> = service_applications
        .into_iter()
        .map(|(id, _)| id)
        .collect();

    vec![
        Listing {
            label: "ListApplications".to_string(),
            path: "/applications".to_string(),
            filter: String::new(),
            member: "Applications",
            keys: every_application,
        },
        Listing {
            label: "ListApplications filtered on SERVICE".to_string(),
            path: "/applications".to_string(),
            filter: "applicationType=SERVICE".to_string(),
            member: "Applications",
            keys: sorted(service_application_ids),
        },
        Listing {
            label: "ListEventIntegrations".to_string(),
            path: "/eventIntegrations".to_string(),
            filter: String::new(),
            member: "EventIntegrations",
            keys: sorted(event_integrations.clone()),
        },
        Listing {
            label: "ListDataIntegrations".to_string(),
            path: "/dataIntegrations".to_string(),
            filter: String::new(),
            member: "DataIntegrations",
            keys: sorted(data_integrations.clone()),
        },
        Listing {
            label: "ListApplicationAssociations of the first application".to_string(),
            path: format!(
                "/applications/{}/associations",
                encode_label(&first_application)
            ),
            filter: String::new(),
            member: "ApplicationAssociations",
            keys: sorted(first_application_associations),
        },
        Listing {
            label: "ListApplicationAssociations of the second application".to_string(),
            path: format!(
                "/applications/{}/associations",
                encode_label(&second_application)
            ),
            filter: String::new(),
            member: "ApplicationAssociations",
            keys: sorted(second_application_associations),
        },
        Listing {
            label: "ListEventIntegrationAssociations of the first integration".to_string(),
            path: format!("/eventIntegrations/{}/associations", event_integrations[0]),
            filter: String::new(),
            member: "EventIntegrationAssociations",
            keys: sorted(first_event_associations),
        },
        Listing {
            label: "ListEventIntegrationAssociations of the second integration".to_string(),
            path: format!("/eventIntegrations/{}/associations", event_integrations[1]),
            filter: String::new(),
            member: "EventIntegrationAssociations",
            keys: sorted(second_event_associations),
        },
        Listing {
            label: "ListDataIntegrationAssociations of the first integration".to_string(),
            path: format!(
                "/dataIntegrations/{}/associations",
                encode_label(&data_integrations[0])
            ),
            filter: String::new(),
            member: "DataIntegrationAssociations",
            keys: vec![data_integration_associations[0].clone()],
        },
        Listing {
            label: "ListDataIntegrationAssociations of the second integration".to_string(),
            path: format!(
                "/dataIntegrations/{}/associations",
                encode_label(&data_integrations[1])
            ),
            filter: String::new(),
            member: "DataIntegrationAssociations",
            keys: vec![data_integration_associations[1].clone()],
        },
    ]
}

/// The values a caller can assemble that `listing` must refuse as a position, each with
/// the reason it is not a cursor this listing issued. `issued` is a token the listing did
/// hand out, where it holds enough records to leave one behind: the cases built from it
/// have the SHAPE of an issued token, which is what only the authenticator can tell apart.
fn assembled_tokens(listing: &Listing, issued: Option<&str>) -> Vec<(String, String)> {
    let first_key = listing.keys.first().cloned().unwrap_or_default();
    let last_key = listing.keys.last().cloned().unwrap_or_default();
    let mut tokens = vec![
        (
            "text that is not hexadecimal at all".to_string(),
            "not-a-token".to_string(),
        ),
        (
            "hexadecimal of an odd width".to_string(),
            "abc".to_string(),
        ),
        (
            "hexadecimal of bytes that are no utf-8".to_string(),
            "ff".to_string(),
        ),
        (
            "hexadecimal of text sorting before every stored key".to_string(),
            ::hex::encode("aa"),
        ),
        (
            "hexadecimal of text sorting after every stored key".to_string(),
            ::hex::encode("z"),
        ),
        (
            "hexadecimal of the first key the store really holds".to_string(),
            ::hex::encode(&first_key),
        ),
        (
            "hexadecimal of the last key the store really holds".to_string(),
            ::hex::encode(&last_key),
        ),
        (
            "a run of hexadecimal as long as an issued token".to_string(),
            "61".repeat(issued.map_or(128, |token| token.len() / 2)),
        ),
    ];
    if let Some(token) = issued {
        let mut flipped = token.to_string();
        // One hexadecimal digit of an issued token changed: the same length and the same
        // shape, carrying an authenticator that does not match the cursor it travels with.
        let last = flipped.pop().expect("an issued token is not empty");
        flipped.push(if last == '0' { '1' } else { '0' });
        tokens.push((
            "an issued token with one hexadecimal digit changed".to_string(),
            flipped,
        ));
        tokens.push((
            "an issued token cut in half".to_string(),
            token[..token.len() / 2].to_string(),
        ));
        tokens.push((
            "an issued token with a byte appended".to_string(),
            format!("{token}61"),
        ));
    }
    tokens
}

/// RULE: a continuation token is a position a listing ISSUED, so a listing resumes only at
/// a position it handed out and refuses every other value with the modelled
/// `InvalidRequestException` (HTTP 400) instead of reporting a page. The table's rows are
/// every paginated listing of this service and, per listing, the classes of value a caller
/// can assemble: text that is not a token's rendering at all, a rendering that decodes to
/// a start key (one sorting before the stored keys, one sorting after all of them — the
/// value a success reporting an empty collection would have come back for — and the keys
/// the store really holds), and values with the exact shape of a token the listing itself
/// issued.
#[tokio::test]
async fn every_listing_refuses_a_next_token_it_did_not_issue() {
    let emulator = Emulator::new();
    let listings = seeded_listings(&emulator).await;

    for listing in &listings {
        let issued = issued_token(&emulator, listing).await;
        for (case, token) in assembled_tokens(listing, issued.as_deref()) {
            assert_refused(&emulator, listing, &case, &token).await;
        }
    }
}

/// RULE: a cursor names a position in ONE sequence — the collection walked, the parent it
/// was taken under, the filter in force — so a listing refuses a cursor of another
/// sequence rather than seeking into its own walk with it. Every ordered pair of listings
/// whose issuer left a cursor behind is a row, which covers a sibling collection, another
/// parent of the same collection and another filter over the same collection.
#[tokio::test]
async fn a_cursor_of_another_sequence_names_no_position_in_this_one() {
    let emulator = Emulator::new();
    let listings = seeded_listings(&emulator).await;

    let mut tokens = Vec::new();
    for listing in &listings {
        tokens.push(issued_token(&emulator, listing).await);
    }
    assert!(
        tokens.iter().filter(|token| token.is_some()).count() >= 2,
        "case setup: expected at least two listings to issue a cursor, got {tokens:?}"
    );

    for (issuer, token) in listings.iter().zip(&tokens) {
        let Some(token) = token else { continue };
        for reader in &listings {
            if reader.label == issuer.label {
                continue;
            }
            assert_refused(
                &emulator,
                reader,
                &format!("a cursor issued by {}", issuer.label),
                token,
            )
            .await;
        }
    }
}

/// RULE: the cursors a listing issues still carry its walk to the end — authenticating a
/// token changes which values are a position, not where a position is — so following them
/// reports every record of the sequence exactly once and stops.
#[tokio::test]
async fn a_listing_follows_the_cursors_it_issued_to_the_end() {
    let emulator = Emulator::new();
    let listings = seeded_listings(&emulator).await;

    for listing in &listings {
        let mut reported: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let extra = match token.as_deref() {
                // One record a page, so every page but the last leaves a cursor behind.
                None => "maxResults=1".to_string(),
                Some(cursor) => format!("maxResults=1&nextToken={cursor}"),
            };
            let reply = page(&emulator, listing, &extra).await;
            assert_eq!(
                reply.status,
                200,
                "case {}: expected HTTP 200 while following the listing's own cursors, got {} / {}",
                listing.label,
                reply.status,
                reply.body
            );
            for record in reply
                .field(listing.member)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
            {
                reported.push(record.to_string());
            }
            pages += 1;
            assert!(
                pages <= listing.keys.len() + 1,
                "case {}: expected the cursors to run out after at most {} pages, still reporting \
                 {reported:?}",
                listing.label,
                listing.keys.len() + 1
            );
            match reply.string("NextToken") {
                Some(next) => token = Some(next),
                None => break,
            }
        }

        assert_eq!(
            reported.len(),
            listing.keys.len(),
            "case {}: expected the {} stored records reported once each, got {reported:?}",
            listing.label,
            listing.keys.len()
        );
        assert_eq!(
            reported.iter().cloned().collect::<BTreeSet<_>>().len(),
            listing.keys.len(),
            "case {}: expected every reported record to be a different one, got {reported:?}",
            listing.label
        );
    }
}
