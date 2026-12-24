// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS FORM a signed request reached the endpoint in, against the canonical request its
//! signature is taken over.
//!
//! Every assertion drives a real HTTP request through an emulator with request authentication
//! ON (the harness the signature suites in this crate own), signed with the key pair that
//! emulator published.
//!
//! The rule under test, the companion of the query reading pinned beside this suite
//! ([`super::signed_query_as_sent`]): the canonical request SigV4 fixes is built from the
//! request AS SENT — the path it put on the wire and the query it put on the wire — so a
//! VIRTUAL-HOSTED request, whose bucket is the first label of its host and whose path is the
//! root alone, signs `/` and the host it addressed, and is authenticated on that signature even
//! though this service reads the bucket out of the host and serves the request as the
//! path-style address of the same resource. A client that signs one form and has its request
//! served as the other would otherwise be refused for its credential.
//!
//! The rows differ along the address form (virtual-hosted and path-style) and along what the
//! listing asks for (a page bound a listing serves, and one that is no integer of the member's
//! type), so each row is answered by what it ASKED FOR rather than refused for its signature.

use service_com_amazonaws_s3_amazons3::state::INVALID_ARGUMENT_CODE;

use super::bucket_lifecycle::Answer;
use super::signature_refusal_wording::{Emulator, REGIONAL_ENDPOINT_HOST};
use super::zz_probe_query::{signed_get, unverified_authorization};

/// The bucket the listings address.
const BUCKET: &str = "signed-address-forms";

/// Send `GET <host><path>?<query>`, signed over the path and the query AS SENT.
async fn listing(emulator: &Emulator, host: &str, path: &str, query: &str) -> Answer {
    signed_get(emulator, host, path, query, query).await
}

#[tokio::test]
async fn a_signed_listing_is_authenticated_in_either_address_form() {
    let mut emulator = Emulator::new();
    // The bucket is created with signatures OFF: standing the fixture up is not what this
    // suite asserts about.
    emulator.enforce_signatures(false);
    let created = emulator
        .send(
            "PUT",
            &format!("/{BUCKET}"),
            &[unverified_authorization(&emulator.access_key_id)],
        )
        .await;
    assert_eq!(
        created.status,
        200,
        "the bucket the rows list must be created first, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    emulator.enforce_signatures(true);

    // (case, the host the request is addressed to, the path it sends)
    let addresses: [(&str, String, &str); 2] = [
        (
            "the path-style address",
            REGIONAL_ENDPOINT_HOST.to_string(),
            "/signed-address-forms",
        ),
        (
            "the virtual-hosted address",
            format!("{BUCKET}.{REGIONAL_ENDPOINT_HOST}"),
            "/",
        ),
    ];

    for (address_case, host, path) in &addresses {
        // A bound the listing SERVES: the request is authenticated and answered with a page.
        let served = listing(&emulator, host, path, "list-type=2&max-keys=10").await;
        assert_eq!(
            served.status,
            200,
            "case {address_case:?}: a request signed over the address it sent is \
             authenticated, got {} with body {:?}",
            served.status,
            String::from_utf8_lossy(&served.body)
        );
        assert_eq!(
            served.element("Name").as_deref(),
            Some(BUCKET),
            "case {address_case:?}: the listing names the bucket the address resolved to, got \
             {:?}",
            served.element("Name")
        );

        // And a bound that is no integer of the member's type: authenticated just the same,
        // and answered on the parameter.
        let refused = listing(&emulator, host, path, "list-type=2&max-keys=many").await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, INVALID_ARGUMENT_CODE.to_string()),
            "case {address_case:?}: expected the parameter refusal, got {} / {:?} with body \
             {:?}",
            refused.status,
            refused.error_code(),
            String::from_utf8_lossy(&refused.body)
        );
    }
}
