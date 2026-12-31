// SPDX-License-Identifier: CC0-1.0

//! Which Certificate Manager certificate a SIGNING PROFILE of this service signs with, as
//! the service that HOLDS that certificate has to see it.
//!
//! A signing profile signs with a certificate this service does not own: `signingMaterial`
//! names "the Amazon Resource Name (ARN) of the certificates that is used to sign your
//! code" (`smithy_query(query="doc", shape="SigningMaterial", member="certificateArn")`),
//! and that certificate is Certificate Manager's resource. That service reports the
//! resources using a certificate and protects one while any of them does, and it cannot see
//! this store — so the fact has to be written where it can read it: the ONE shared directory
//! ([`::service_common::acm_certificate_associations::CertificateAssociationDirectory`]),
//! which the engine keys by TYPE, so a copy of its own in this service's state would be
//! invisible to the reader.
//!
//! THE CONSUMER IS THE PROFILE: the resource an ACM report names for a certificate a
//! profile signs with is that profile, by its own ARN
//! ([`super::SigningProfileRecord::arn`]) — the ARN this service hands back from the create
//! and every read of the profile.
//!
//! A PROFILE USES ITS CERTIFICATE WHILE IT CAN SIGN. A profile that can no longer start a
//! signing job ([`super::SigningProfileRecord::can_sign`] — one canceled, one revoked) is
//! presenting nothing, so the record follows the status the store holds NOW: the whole set
//! is rewritten by [`record_certificate_consumers`] on every call that creates a profile or
//! moves its status, and a reference the store no longer holds cannot survive the call.
//!
//! LOCK ORDER: the caller holds this service's own store and this module takes the directory
//! under it, never the other way round, so two services cannot invert the order between
//! them.

use std::time::{Duration, SystemTime};

use ::service_common::acm_certificate_associations::CertificateAssociationDirectory;

use super::{ComAmazonawsSignerWallabyserviceState as State, SigningProfileRecord};

/// How long a reference a signing profile gives up stays accounted for: NO time at all.
///
/// A profile gives its certificate up by reaching a status in which it signs nothing, and
/// that status is applied inside the call that moves it — a canceled profile "cannot perform
/// new signing jobs" from that moment, and a revoked one's signatures are untrusted from the
/// instant the revocation names. There is no endpoint left presenting the certificate and no
/// work outstanding after the call, so the record follows the record this store holds rather
/// than holding a reference the profile itself no longer has.
const RELEASE_IS_IMMEDIATE: Duration = Duration::ZERO;

/// The Certificate Manager certificate `profile` is USING, or `None` when it uses none.
///
/// A profile uses the certificate its `signingMaterial` names while it can sign; one that
/// can sign nothing uses none, and so does one created on a platform AWS Signer issues the
/// certificate for itself, which names no material at all.
///
/// Only a certificate of Certificate Manager is one this directory is about
/// ([`::service_common::arn::ACM_CERTIFICATE`]): a value naming a resource of another
/// service is no certificate that service holds, so it records no use of one.
#[must_use]
pub fn used_certificate_arn(profile: &SigningProfileRecord) -> Option<&str> {
    if !profile.can_sign() {
        return None;
    }
    profile
        .signing_material
        .as_ref()
        .map(|material| material.certificate_arn.as_str())
        .filter(|arn| ::service_common::arn::ACM_CERTIFICATE.admits(arn))
}

/// Record in the shared directory exactly which certificate the signing profile
/// `profile_name` of `region` is using, as `store` now holds it.
///
/// Called by every operation that creates a profile or moves its status, with this service's
/// own store already locked and holding the result of the change. The directory entry is
/// REPLACED, so a reference the stored record no longer carries cannot survive the call, and
/// a profile this store holds nothing for is left using nothing.
///
/// An engine vending no directory is left unwritten: the record is an aid to the service that
/// holds the certificate, never part of this operation's own answer, so such an engine still
/// serves the call.
pub fn record_certificate_consumers<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &State,
    region: &str,
    profile_name: &str,
    now: SystemTime,
) {
    let Some(directory) = CertificateAssociationDirectory::of_engine(engine) else {
        return;
    };
    let profile = store.profile(region, profile_name);
    // The profile's own ARN is the consumer. A name this store holds no profile for still
    // has the ARN the region and the name make, so a release is recorded for it rather than
    // left behind.
    let resource_arn = profile.map_or_else(
        || super::profile_arn(profile_name, region),
        |profile| profile.arn.clone(),
    );
    directory.lock().record_resource(
        &resource_arn,
        profile.and_then(used_certificate_arn),
        now,
        RELEASE_IS_IMMEDIATE,
    );
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::ops::types::SigningMaterial;
    use crate::state::{
        profile_arn, PROFILE_STATUS_ACTIVE, PROFILE_STATUS_CANCELED, PROFILE_STATUS_REVOKED,
    };

    /// A stored profile of `status` whose `signingMaterial` names `certificate_arn`, built
    /// the way a create stores one.
    fn profile(status: &str, certificate_arn: Option<&str>) -> SigningProfileRecord {
        SigningProfileRecord {
            profile_name: "Consumer_Profile".to_string(),
            profile_version: "AbCdEfGhIj".to_string(),
            arn: profile_arn("Consumer_Profile", "us-west-2"),
            profile_version_arn: "arn".to_string(),
            profile_token: "token".to_string(),
            platform_id: "AmazonFreeRTOS-Default".to_string(),
            platform_display_name: None,
            signing_material: certificate_arn.map(|certificate_arn| SigningMaterial {
                certificate_arn: certificate_arn.to_string(),
            }),
            signature_validity_period: None,
            overrides: None,
            signing_parameters: BTreeMap::new(),
            status: status.to_string(),
            status_reason: None,
            revocation_record: None,
            tags: BTreeMap::new(),
            created_at: SystemTime::UNIX_EPOCH,
            payload_signing_key: None,
        }
    }

    /// A profile uses the Certificate Manager certificate it signs with exactly while it can
    /// sign, whatever status it is in and whatever its material names.
    #[test]
    fn a_profile_uses_its_certificate_while_it_can_sign() {
        let acm = "arn:aws:acm:us-west-2:000000000000:certificate/\
                   11111111-2222-3333-4444-555555555555";
        // Rows span the statuses `SigningProfileStatus` publishes and the forms the stored
        // material takes: an ACM certificate, a resource of another service, a blank value
        // and no material at all.
        let rows: &[(&str, &str, Option<&str>, Option<&str>)] = &[
            (
                "an active profile",
                PROFILE_STATUS_ACTIVE,
                Some(acm),
                Some(acm),
            ),
            (
                "a canceled profile",
                PROFILE_STATUS_CANCELED,
                Some(acm),
                None,
            ),
            (
                "a revoked profile",
                PROFILE_STATUS_REVOKED,
                Some(acm),
                None,
            ),
            (
                "an active profile naming a resource of another service",
                PROFILE_STATUS_ACTIVE,
                Some("arn:aws:iam::000000000000:server-certificate/not-acm"),
                None,
            ),
            (
                "an active profile naming no certificate at all",
                PROFILE_STATUS_ACTIVE,
                None,
                None,
            ),
        ];

        for (case, status, material, expected) in rows {
            let record = profile(status, *material);
            let actual = used_certificate_arn(&record);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the used certificate {expected:?}, got {actual:?}"
            );
        }
    }
}

/// What the SHARED directory holds after the operations that write it have been served over
/// HTTP — the question asked from the CERTIFICATE side, exactly as the service that holds the
/// certificate asks it.
///
/// Driven through the router rather than against the store, so each case exercises routing,
/// the credential scope the region is read from, the handler and the record it leaves.
#[cfg(test)]
mod served {
    use std::sync::Arc;
    use std::time::SystemTime;

    use ::bytes::Bytes;
    use ::serde_json::{json, Value};
    use ::service_common::acm_certificate_associations::CertificateAssociationDirectory;
    use ::smithy_server_runtime::MultiServiceRouter;

    /// One emulator: a router carrying only this service, over one shared engine — the
    /// engine the directory lives on, so the test reads what the handlers wrote.
    fn emulator() -> (MultiServiceRouter, Arc<::engine::InMemoryEngine>) {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        (router, engine)
    }

    /// The resources the shared directory reports as using `certificate_arn`, read the way
    /// its reader reads it: every release the clock has already made due applied first, then
    /// the question asked from the certificate side.
    fn consumers(engine: &Arc<::engine::InMemoryEngine>, certificate_arn: &str) -> Vec<String> {
        let directory = engine.state::<CertificateAssociationDirectory>();
        let mut directory = directory.lock();
        directory.materialize_due(SystemTime::now());
        directory.resources_using(certificate_arn)
    }

    /// A SigV4 `Authorization` header whose credential scope names `region` and the `signer`
    /// signing name: what routes the request to this service and what the region of the
    /// endpoint is read from.
    fn authorization(region: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/signer/aws4_request, \
             SignedHeaders=host, Signature=abc"
        )
    }

    /// Serve one request and answer its status and JSON body (`Value::Null` for an empty
    /// one).
    async fn call(
        router: &MultiServiceRouter,
        region: &str,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let payload = body.map(|value| value.to_string()).unwrap_or_default();
        let mut builder = ::http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("signer.{region}.amazonaws.com"))
            .header("authorization", authorization(region));
        if !payload.is_empty() {
            builder = builder.header("content-type", "application/json");
        }
        let request = builder
            .body(Bytes::from(payload))
            .expect("the test request is well formed");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let parsed = if raw.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Create one profile, requiring the 200, and answer `(arn, profileVersion)` as the
    /// service reported them.
    async fn put_profile(
        router: &MultiServiceRouter,
        case: &str,
        region: &str,
        name: &str,
        platform: &str,
        certificate_arn: Option<&str>,
    ) -> (String, String) {
        let mut body = json!({ "platformId": platform });
        if let Some(certificate_arn) = certificate_arn {
            body["signingMaterial"] = json!({ "certificateArn": certificate_arn });
        }
        let (status, answered) = call(
            router,
            region,
            "PUT",
            &format!("/signing-profiles/{name}"),
            Some(body),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutSigningProfile({name}) expected 200, got {status} with {answered}"
        );
        (
            answered["arn"].as_str().unwrap_or_default().to_string(),
            answered["profileVersion"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        )
    }

    /// An ACM certificate ARN, numbered — the form `service_common::arn::ACM_CERTIFICATE`
    /// admits (`arn:aws:acm:<region>:<account>:certificate/<id>`).
    fn acm_certificate(region: &str, index: u8) -> String {
        format!("arn:aws:acm:{region}:000000000000:certificate/{index:08x}-1111-2222-3333-444444444444")
    }

    /// One row of the registration table.
    struct Row {
        case: &'static str,
        region: &'static str,
        /// A platform this service publishes; the device-signing ones require the material,
        /// the AWS-issued ones take it without requiring it.
        platform: &'static str,
        /// What the create's `signingMaterial` names, or nothing at all.
        material: Option<&'static str>,
        /// How many profiles of the row name that certificate.
        profiles: usize,
        /// Whether those profiles are the certificate's consumers.
        recorded: bool,
    }

    /// RULE: a signing profile created with `signingMaterial` naming a Certificate Manager
    /// certificate is recorded, by its own ARN, as a resource using that certificate — once
    /// per profile — and a profile naming no such certificate is recorded for none.
    #[tokio::test]
    async fn a_profile_signing_with_a_certificate_is_recorded_as_using_it() {
        // Rows differ along the platform, the Region, the form the named ARN takes, whether
        // the material is named at all and how many profiles name the same certificate.
        let rows: &[Row] = &[
            Row {
                case: "a FreeRTOS profile naming an ACM certificate",
                region: "us-west-2",
                platform: "AmazonFreeRTOS-Default",
                material: Some("acm"),
                profiles: 1,
                recorded: true,
            },
            Row {
                case: "a device-management profile in another Region",
                region: "eu-west-1",
                platform: "AWSIoTDeviceManagement-SHA256-ECDSA",
                material: Some("acm"),
                profiles: 1,
                recorded: true,
            },
            Row {
                case: "two profiles naming one certificate",
                region: "ap-southeast-1",
                platform: "AmazonFreeRTOS-TI-CC3220SF",
                material: Some("acm"),
                profiles: 2,
                recorded: true,
            },
            Row {
                case: "a profile on a platform that issues its own certificate",
                region: "us-east-1",
                platform: "AWSLambda-SHA384-ECDSA",
                material: None,
                profiles: 1,
                recorded: false,
            },
            Row {
                case: "a profile naming a resource of another service",
                region: "us-west-2",
                platform: "AmazonFreeRTOS-Default",
                material: Some("arn:aws:iam::000000000000:server-certificate/not-acm"),
                profiles: 1,
                recorded: false,
            },
        ];

        for row in rows {
            let case = row.case;
            let (router, engine) = emulator();
            let certificate = acm_certificate(row.region, 1);
            let named = match row.material {
                Some("acm") => Some(certificate.as_str()),
                other => other,
            };
            let unused = acm_certificate(row.region, 9);

            assert!(
                consumers(&engine, &certificate).is_empty(),
                "case {case:?}: nothing uses the certificate yet, got {:?}",
                consumers(&engine, &certificate)
            );

            let mut expected: Vec<String> = Vec::new();
            for which in 0..row.profiles {
                let name = format!("Consumer_{which}");
                let (arn, _) =
                    put_profile(&router, case, row.region, &name, row.platform, named).await;
                assert!(
                    arn.ends_with(&format!("/signing-profiles/{name}")),
                    "case {case:?}: expected the create to answer the profile ARN, got {arn:?}"
                );
                if row.recorded {
                    expected.push(arn);
                }
            }
            expected.sort();

            assert_eq!(
                consumers(&engine, &certificate),
                expected,
                "case {case:?}: expected {expected:?} to be using the certificate, got {:?}",
                consumers(&engine, &certificate)
            );
            assert!(
                consumers(&engine, &unused).is_empty(),
                "case {case:?}: a certificate no profile names must have no user, got {:?}",
                consumers(&engine, &unused)
            );
        }
    }

    /// How one row of the release table takes the profile off the certificate.
    #[derive(Clone, Copy, Debug)]
    enum Released {
        /// `CancelSigningProfile`, after which the profile "cannot perform new signing jobs".
        Canceled,
        /// `RevokeSigningProfile`, after which its signatures are no longer trusted.
        Revoked,
    }

    /// RULE, from the other end: a profile that can no longer sign is using no certificate,
    /// so the reference is released — while another profile still naming the same certificate
    /// keeps it in use.
    #[tokio::test]
    async fn a_profile_that_can_no_longer_sign_releases_its_certificate() {
        // Both rows are on a platform that publishes the revocation capability, so the same
        // profile could have been taken off the certificate either way.
        let rows: &[(&str, Released, &str)] = &[
            (
                "the profile canceled",
                Released::Canceled,
                "AWSLambda-SHA384-ECDSA",
            ),
            (
                "the profile revoked",
                Released::Revoked,
                "Notation-OCI-SHA384-ECDSA",
            ),
        ];

        for (case, released, platform) in rows {
            let region = "us-west-2";
            let (router, engine) = emulator();
            let certificate = acm_certificate(region, 2);

            let (released_arn, version) = put_profile(
                &router,
                case,
                region,
                "Released_Profile",
                platform,
                Some(&certificate),
            )
            .await;
            let (kept_arn, _) = put_profile(
                &router,
                case,
                region,
                "Kept_Profile",
                platform,
                Some(&certificate),
            )
            .await;
            let mut both = vec![released_arn.clone(), kept_arn.clone()];
            both.sort();
            assert_eq!(
                consumers(&engine, &certificate),
                both,
                "case {case:?}: both profiles must be using the certificate first, got {:?}",
                consumers(&engine, &certificate)
            );

            let (status, answered) = match released {
                Released::Canceled => {
                    call(
                        &router,
                        region,
                        "DELETE",
                        "/signing-profiles/Released_Profile",
                        None,
                    )
                    .await
                }
                Released::Revoked => {
                    call(
                        &router,
                        region,
                        "PUT",
                        "/signing-profiles/Released_Profile/revoke",
                        Some(json!({
                            "profileVersion": version,
                            "reason": "key-compromise",
                            "effectiveTime": 1_700_000_000,
                        })),
                    )
                    .await
                }
            };
            assert_eq!(
                status, 204,
                "case {case:?}: the call taking the profile off the certificate expected 204, \
                 got {status} with {answered}"
            );

            assert_eq!(
                consumers(&engine, &certificate),
                vec![kept_arn.clone()],
                "case {case:?}: expected only {kept_arn} to be left using the certificate, got {:?}",
                consumers(&engine, &certificate)
            );
        }
    }
}
