// SPDX-License-Identifier: CC0-1.0

//! What `CreateSession` publishes about the credential it vends: that it is a credential for
//! the ZONAL endpoint of ONE directory bucket and not an account credential at all.
//!
//! RULE: the credentials a session vends are "scoped to the bucket" and carry "associated
//! permissions to access the Zonal endpoint API operations" (`CreateSession`'s own
//! documentation), so the vend records them in the register every service of this emulator
//! reads to resolve a presented credential
//! (`service_common::data_plane_session_credentials`): the record names the signing names
//! THIS service claims a request under and the bucket the session was created for, so the key
//! resolves at this service's own endpoints and at the endpoint of no other service. A session
//! the clock has expired is forgotten from that register as it is released, because a record
//! must not outlive the credential it describes.
//!
//! The rows differ along what the rule generalises over: the bucket (and the zone) the session
//! is taken on, how many sessions one bucket has vended, and the signing name the credential
//! is then asked about under — this service's two, the same names spelled differently, and the
//! names of four other services.
//!
//! What the refusal of such a credential at another service's endpoint LOOKS LIKE is that
//! service's own answer, pinned where that endpoint is served (the token service's
//! `sigv4_front_door_refusals` suite is the shape); what this suite pins is the one fact every
//! one of them reads.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_s3_amazons3::state::ComAmazonawsS3Amazons3State;
use service_common::data_plane_session_credentials::{
    vended_for_another_service, DataPlaneSession, DataPlaneSessionCredentials,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router_with_engine, send, Answer};
use super::directory_bucket_sessions_and_appends::directory_bucket;
use super::object_and_tagging_roundtrip::text;

/// `GET /<bucket>?session` — `CreateSession`.
async fn create_session(router: &MultiServiceRouter, name: &str) -> Answer {
    send(router, "GET", &format!("/{name}?session"), &[], "").await
}

/// The access key id a served session vended.
fn vended_key_id(case: &str, session: &Answer) -> String {
    assert_eq!(
        session.status,
        200,
        "case {case:?}: CreateSession must be served, got {} with body {:?}",
        session.status,
        text(session)
    );
    session
        .element("AccessKeyId")
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the session must vend an AccessKeyId, got {:?}",
                text(session)
            )
        })
}

/// RULE: every vended session is recorded as a credential of this service's own data plane,
/// scoped to the bucket it was created for, so it resolves under this service's signing names
/// and under no other service's.
#[tokio::test]
async fn a_vended_session_is_recorded_as_a_credential_of_this_services_data_plane() {
    let (router, engine) = router_with_engine();

    // (case, the zone the bucket is placed in, the bucket the session is taken on)
    let rows: [(&str, &str, &str); 3] = [
        ("a bucket in us-east-1", "use1-az4", "scope-one--use1-az4--x-s3"),
        ("a bucket in another zone", "use1-az5", "scope-two--use1-az5--x-s3"),
        (
            "a second session on the first bucket",
            "use1-az4",
            "scope-one--use1-az4--x-s3",
        ),
    ];

    let mut vended: Vec<(&str, String, &str)> = Vec::new();
    for (case, zone, bucket) in rows {
        if !vended.iter().any(|(_, _, held)| *held == bucket) {
            directory_bucket(&router, bucket, zone).await;
        }
        let session = create_session(&router, bucket).await;
        vended.push((case, vended_key_id(case, &session), bucket));
    }

    // Every one of them is in the register, scoped to its own bucket and signing for this
    // service's two names — the general purpose one and the Zonal one an SDK signs a directory
    // bucket's data-plane call for.
    let register = engine.state::<DataPlaneSessionCredentials>();
    for (case, key_id, bucket) in &vended {
        let held = register.lock();
        let recorded = held.session(key_id).cloned();
        let Some(recorded) = recorded else {
            panic!(
                "case {case:?}: the vended credential {key_id:?} must be recorded as scoped to \
                 {bucket:?}, and the register holds {} record(s)",
                held.len()
            );
        };
        assert_eq!(
            recorded.scope, *bucket,
            "case {case:?}: expected the record to name {bucket:?}, got {:?}",
            recorded.scope
        );

        // (the signing name the credential is asked about under, whether that endpoint reads
        //  it as vended for ANOTHER service's data plane)
        let asked: [(&str, bool); 8] = [
            ("s3", false),
            ("s3express", false),
            ("S3Express", false),
            ("sts", true),
            ("iam", true),
            ("secretsmanager", true),
            ("kms", true),
            ("sqs", true),
        ];
        for (signing_name, expected) in asked {
            let actual = !recorded.signs_for(signing_name);
            assert_eq!(
                actual, expected,
                "case {case:?} under {signing_name:?}: expected vended-elsewhere={expected}, \
                 got {actual} for the record {recorded:?}"
            );
        }
    }

    // And the same question asked of the register the way a service deciding a request asks it,
    // over the shared engine rather than over a record in hand.
    let (_, first_key, first_bucket) = vended.first().expect("the table vends a session").clone();
    for (signing_name, expected) in [("s3express", false), ("sts", true), ("secretsmanager", true)] {
        let actual = vended_for_another_service(&*engine, &first_key, signing_name);
        assert_eq!(
            actual, expected,
            "case the session on {first_bucket:?} asked about under {signing_name:?}: expected \
             vended-elsewhere={expected}, got {actual}"
        );
    }

    // A credential NOTHING vended is no such credential: the register holds no record of it, so
    // every endpoint resolves it the way it resolves any account credential.
    assert!(
        !vended_for_another_service(&*engine, "AKIAORDINARYACCOUNT01", "sts"),
        "case \"a credential nothing vended\": expected it to read as an ordinary credential"
    );
}

/// RULE: a session the clock has expired is forgotten from the register as it is released, so
/// no record outlives the credential it describes.
#[tokio::test]
async fn a_released_session_is_forgotten_from_the_register() {
    let (router, engine) = router_with_engine();
    let bucket = "released--use1-az4--x-s3";
    directory_bucket(&router, bucket, "use1-az4").await;

    // A session this process vended and the clock has since passed, held in both places a
    // vended session is held: this service's own store, which releases it, and the shared
    // register, which the release must forget it from. Seeded directly, the way this crate's
    // session-bound suite seeds the store, so the expiry is reached without waiting for it.
    let expired = "EMULATORAKEXPIREDSESSION";
    let past = SystemTime::now() - Duration::from_secs(60);
    engine
        .state::<ComAmazonawsS3Amazons3State>()
        .lock()
        .record_vended_session_on(expired, past, bucket, "a token of the expired session");
    engine.state::<DataPlaneSessionCredentials>().lock().remember(
        expired,
        DataPlaneSession {
            signing_names: vec!["s3".to_string(), "s3express".to_string()],
            scope: bucket.to_string(),
            expires_at: past,
        },
        past - Duration::from_secs(1),
    );

    let session = create_session(&router, bucket).await;
    let fresh = vended_key_id("a vend that releases an expired session", &session);

    let register = engine.state::<DataPlaneSessionCredentials>();
    let held = register.lock();
    assert!(
        held.session(expired).is_none(),
        "case \"a session the clock has expired\": expected its record forgotten, got {:?}",
        held.session(expired)
    );
    assert!(
        held.session(&fresh).is_some(),
        "case \"the session the same call vended\": expected it recorded, and the register holds \
         {} record(s)",
        held.len()
    );
}
