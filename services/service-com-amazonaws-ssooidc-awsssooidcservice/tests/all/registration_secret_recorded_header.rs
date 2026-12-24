// SPDX-License-Identifier: CC0-1.0

//! WHERE the protected header of a `RegisterClient` secret sits, with the header itself read
//! off the service's own model FILE rather than transcribed into this suite.
//!
//! RULE: a registration's `clientSecret` is vended in the compact serialization of a JWS
//! (RFC 7515 §7.1) — three base64url segments separated by `.` — whose FIRST segment is the
//! protected header, a JSON object naming the key the credential was authenticated under
//! and the MAC algorithm that authenticated it, in that member order. Only the key's own
//! id and the claims the header covers vary from one issued credential to the next.
//!
//! Where the header sits is what the serialization states: RFC 7515 §7.1 puts the
//! base64url of the protected header first, the payload it covers second and the
//! authenticator over the two last. What the header SAYS is the service's own, and this
//! suite reads that where it is published instead of restating it: the `CreateToken`
//! examples of this service's model
//! (`smithy_query(query="operation",operation="CreateToken")`, `smithy.api#examples`, whose
//! `clientId`/`clientSecret` are a `RegisterClient`-issued pair) are parsed out of
//! `smithy-model/*.json` at test time, the header is LOCATED in the published secret by
//! decoding alone, and every secret the service then mints is required to lead with its own
//! header carrying those same members in that same order. `ClientSecret` is a bare
//! `@sensitive` string with no `@length` and no `@pattern`
//! (`smithy_query(query="shape",shape="ClientSecret")`), so the example is the whole of
//! what the model states about the value, and the key's creation instant and the claims are
//! what the service draws per registration — no case here expects a recorded secret.
//!
//! The suites beside this one assert the rest of the pair, and none of it is restated
//! here: that each member wears its own form over a table of Regions
//! (`registration_credential_form.rs`), what the LAST segment of the serialization is and
//! what the claims between the two carry, over a table of registration metadata
//! (`registration_secret_recorded_tail.rs`), what a registration may publish
//! (`registration_secret_publishes_no_key_material.rs`) and the binding of the pair to its
//! registration (`client_secret_binding.rs`). What is left to THIS suite is the one thing
//! none of them can carry: the header taken from the model FILE, and the PLACE it sits in
//! across the Regions a registration can be made at.
//!
//! Every case drives the service through the router the production emulator serves, using
//! the harness the device-flow suite beside this file builds.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::{json, Value};

use service_com_amazonaws_ssooidc_awsssooidcservice as ssooidc;
use service_common::jwt::decode_base64url;
use ssooidc::state::{client_secret_segments, CLIENT_SECRET_ALGORITHM};

use crate::device_authorization_flow::{text, Emulator};

/// The members the protected header of a registration secret names: the two of the header
/// this service's own model publishes for such a secret
/// (`smithy_query(query="operation",operation="CreateToken")`, `smithy.api#examples`) —
/// `{"kid":…,"alg":…}`. Written out as the SET to compare the published header against; the
/// ORDER the two appear in is taken from that header's own text and not from this list.
const HEADER_MEMBERS: [&str; 2] = ["kid", "alg"];

/// The Regions the table spans: a request's Region is the one its SigV4 credential scope
/// names, and where the header sits may not vary with it. The metadata a registration
/// carries is varied by the suite beside this one, so the rows here vary the Region alone.
const REGIONS: [&str; 3] = ["us-east-1", "eu-central-1", "ap-southeast-2"];

/// The registration every row makes: the required members and nothing else, so what differs
/// from row to row is the Region alone.
fn registration() -> Value {
    json!({"clientName": "aws-cli", "clientType": "public"})
}

/// The one Smithy model of this crate, as it ships beside the sources.
fn model_path() -> PathBuf {
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("smithy-model");
    let mut models: Vec<PathBuf> = std::fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("no model directory at {directory:?}: {error}"))
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            (path.extension()? == "json").then_some(path)
        })
        .collect();
    models.sort();
    assert_eq!(
        models.len(),
        1,
        "expected one Smithy model beside the sources, got {models:?}"
    );
    models.remove(0)
}

/// Every `clientSecret` the model writes out as a STRING: the secret of the
/// `RegisterClient`-issued pair its `CreateToken` examples carry. The member declarations
/// of the same name are objects and are not values, so only strings are collected, and the
/// search is over the whole document rather than over a path this suite would have to
/// restate.
fn published_client_secrets(value: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::Object(members) => {
            for (member, value) in members {
                if member == "clientSecret" {
                    if let Some(secret) = value.as_str() {
                        found.insert(secret.to_string());
                    }
                }
                published_client_secrets(value, found);
            }
        }
        Value::Array(items) => {
            for item in items {
                published_client_secrets(item, found);
            }
        }
        _ => {}
    }
}

/// The `clientSecret` values this service's model publishes, each a row of the table below.
fn model_example_secrets() -> Vec<String> {
    let path = model_path();
    let document: Value = ::serde_json::from_slice(
        &std::fs::read(&path).unwrap_or_else(|error| panic!("cannot read {path:?}: {error}")),
    )
    .unwrap_or_else(|error| panic!("{path:?} is no JSON document: {error}"));
    let mut found = BTreeSet::new();
    published_client_secrets(&document, &mut found);
    assert!(
        !found.is_empty(),
        "the model publishes no clientSecret to read the form off: {path:?}"
    );
    found.into_iter().collect()
}

/// The protected header `segment` decodes to, or `None` when it decodes to no such header:
/// a JSON object carrying the `kid` the rule names, so a random segment that happens to
/// decode to some other object is not read as one.
fn decoded_header(segment: &str) -> Option<Value> {
    let decoded = decode_base64url(segment)?;
    ::serde_json::from_slice::<Value>(&decoded)
        .ok()
        .filter(|value| value.get("kid").is_some_and(Value::is_string))
}

/// The protected header published inside `client_secret`, located by DECODING alone: the
/// shortest run of characters anywhere in the value that decodes to one. The model's own
/// example carries the header inside a value whose other characters stand in for what the
/// service draws per registration, so what this reads off the model is the header's TEXT —
/// its members and their order — and nothing about where a vended credential carries it.
fn published_header(case: &str, client_secret: &str) -> (String, Value) {
    (1..=client_secret.len())
        .flat_map(|width| {
            (0..=client_secret.len().saturating_sub(width)).map(move |at| (at, width))
        })
        .find_map(|(at, width)| {
            let run = client_secret.get(at..at.checked_add(width)?)?;
            decoded_header(run).map(|header| (run.to_string(), header))
        })
        .unwrap_or_else(|| {
            panic!("case {case:?}: nothing inside the clientSecret decodes to a protected header: {client_secret:?}")
        })
}

/// What a published header states: exactly the two members the rule names. Reports its own
/// text and the object it decodes to, so a minted header can be compared with it member by
/// member.
fn assert_header_members(case: &str, segment: &str, header: &Value) -> String {
    let members: BTreeSet<&str> = header
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: the header is no object: {header}"))
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        members,
        HEADER_MEMBERS.into_iter().collect::<BTreeSet<&str>>(),
        "case {case:?}: expected a protected header of exactly {HEADER_MEMBERS:?}, got {header}"
    );
    let decoded = decode_base64url(segment)
        .unwrap_or_else(|| panic!("case {case:?}: the header segment {segment:?} is no base64url"));
    String::from_utf8(decoded)
        .unwrap_or_else(|error| panic!("case {case:?}: the header is no text: {error}"))
}

/// The `kid` a protected header names its key by.
fn key_id(case: &str, header: &Value) -> String {
    header["kid"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no kid in the protected header {header}"))
        .to_string()
}

/// RULE (above): the secret AWS publishes for a registration carries a protected header of
/// exactly those two members, with that `alg` — so every case below is a comparison with
/// the published header and not with this implementation, the member order included.
#[test]
fn every_secret_the_model_publishes_carries_a_protected_header() {
    for secret in model_example_secrets() {
        let case = format!("the model's published secret {secret:?}");
        let (segment, header) = published_header(&case, &secret);
        let header_text = assert_header_members(&case, &segment, &header);
        assert_eq!(
            header["alg"].as_str(),
            Some(CLIENT_SECRET_ALGORITHM),
            "case {case:?}: the published header names an algorithm this service does not \
             authenticate secrets with: {header_text:?}"
        );
    }
}

/// RULE (above): every registration is answered with a credential whose FIRST segment is
/// its own protected header, carrying the published members in the published order,
/// whichever Region it was addressed to.
#[tokio::test]
async fn every_registration_secret_leads_with_the_protected_header_the_model_publishes() {
    // The published headers, each as its own text beside the key id it names: the template
    // every minted header is compared against, read off the model and not written out.
    let published: Vec<(String, String)> = model_example_secrets()
        .iter()
        .map(|secret| {
            let case = "the model's published secret";
            let (segment, header) = published_header(case, secret);
            let header_text = assert_header_members(case, &segment, &header);
            (header_text, key_id(case, &header))
        })
        .collect();
    let emulator = Emulator::new();

    for region in REGIONS {
        let case = format!("a registration made in {region}");
        let (status, response) = emulator
            .post("/client/register", region, &registration())
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {response}"
        );
        let client_secret = text(&response, "clientSecret");
        let [header_segment, claims_segment, authenticator_segment] =
            client_secret_segments(&client_secret).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the clientSecret is not the compact serialization of a JWS: \
                     {client_secret:?}"
                )
            });

        // The header is the FIRST segment: it is the serialization's leading segment and
        // neither of the two behind it decodes to one.
        let header = decoded_header(header_segment).unwrap_or_else(|| {
            panic!(
                "case {case:?}: the first segment of the clientSecret is no protected header: \
                 {client_secret:?}"
            )
        });
        for (which, segment) in [
            ("the claims", claims_segment),
            ("the authenticator", authenticator_segment),
        ] {
            assert!(
                decoded_header(segment).is_none(),
                "case {case:?}: {which} segment decodes to a protected header too: {segment:?}"
            );
        }
        let header_text = assert_header_members(&case, header_segment, &header);

        // The header is the published one member by member: the same text, with the epoch
        // second this key was created in place of the published one. That is what pins the
        // member ORDER and the algorithm to the model rather than to a template written out
        // here.
        let minted_key_id = key_id(&case, &header);
        assert!(
            published.iter().any(|(published_header, published_key_id)| {
                published_header.replace(published_key_id, &minted_key_id) == header_text
            }),
            "case {case:?}: the protected header {header_text:?} is not the published header \
             with this key's own id in it: {published:?}"
        );
    }
}
