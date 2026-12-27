// SPDX-License-Identifier: CC0-1.0

//! STANDARD LOGGING judged against the log bucket's ObjectOwnership AT THE MOMENT the
//! configuration is submitted — however, and whenever, that setting was established.
//!
//! CloudFront delivers a standard access log by writing an object into the bucket the
//! configuration names, as the log-delivery account, through a grant on that bucket's access
//! control list — so whether a configuration enabling standard logging may be stored at all is
//! a fact about the BUCKET's current state rather than about the payload that named it. A
//! bucket whose ACLs are disabled can carry no such grant, so the configuration is refused
//! (`InvalidArgument`, HTTP 400, naming the bucket exactly as the request specified it) and
//! nothing changes; the very same payload is accepted, and leaves the log-delivery account
//! holding `FULL_CONTROL` on the bucket, once that bucket's ACLs are enabled again.
//!
//! The sibling suite [`crate::standard_logging_bucket`] states the rule over buckets whose
//! setting was fixed by their CREATE. This one varies the other thing the rule generalises
//! over — WHEN the setting was established — by turning a live bucket's Object Ownership over
//! with Amazon S3's own `PutBucketOwnershipControls`, in both directions, and submitting one
//! unchanged configuration across the flip:
//!
//! * the create path: the same document is refused while the bucket's ACLs are off and
//!   accepted once they are on, and the refusal creates nothing (which the later create under
//!   the SAME caller reference proves, by being a create rather than a replay);
//! * the update path: the same document is refused while they are off and accepted once they
//!   are on, and the refused update leaves the distribution's version and its whole
//!   configuration — the `Logging` block among it — exactly as they were, which is why the
//!   version it was submitted under still governs the accepted one.
//!
//! The rows differ along the FORM of the bucket's endpoint host (the region-less global one
//! and a regional one), whether the bucket's own name carries dots, the Region the bucket
//! LIVES in beside the one its address states, and whether the configuration names a prefix.

use aws_sdk_s3::types::{ObjectOwnership, OwnershipControls, OwnershipControlsRule};
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{call, complete_behavior_flags, Answer, API_VERSION};
use crate::standard_logging_bucket::{
    acl_access_not_enabled, Emulator, Ownership, OTHER_REGION, REGION,
};

// ---------------------------------------------------------------------------
// The buckets, and the one configuration submitted across a flip of their setting
// ---------------------------------------------------------------------------

/// One log bucket and the configuration that names it.
#[derive(Debug, Clone)]
struct Row {
    case: &'static str,
    bucket: &'static str,
    /// The Region the bucket LIVES in — the `LocationConstraint` it is created with — or
    /// `None` for the suite's own Region, which a create naming no constraint places it in.
    created_in: Option<&'static str>,
    /// The Region the bucket's endpoint host addresses, or `None` for the GLOBAL host form
    /// (`<bucket>.s3.amazonaws.com`), which addresses none.
    host_region: Option<&'static str>,
    prefix: &'static str,
}

impl Row {
    /// The Region the bucket lives in, which is the endpoint its own client addresses.
    fn region(&self) -> &'static str {
        self.created_in.unwrap_or(REGION)
    }

    /// `LoggingConfig$Bucket`: "The Amazon S3 bucket to store the access logs in, for
    /// example, `amzn-s3-demo-bucket.s3.amazonaws.com`" — the bucket's endpoint host.
    fn logging_host(&self) -> String {
        match self.host_region {
            Some(region) => format!("{}.s3.{region}.amazonaws.com", self.bucket),
            None => format!("{}.s3.amazonaws.com", self.bucket),
        }
    }

    /// The `DistributionConfig` document for this row, with standard logging `enabled` or
    /// not.
    ///
    /// A configuration that enables none states the empty elements the service documents for
    /// it — "specify `false` for `Enabled`, and specify empty `Bucket` and `Prefix`
    /// elements" — so the only difference between the two documents is the logging
    /// configuration itself.
    fn config(&self, reference: &str, enabled: bool) -> String {
        let (bucket, prefix) = match enabled {
            true => (self.logging_host(), self.prefix.to_string()),
            false => (String::new(), String::new()),
        };
        format!(
            "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
             <CallerReference>{reference}</CallerReference>\
             <Origins><Quantity>1</Quantity><Items><Origin><Id>primary</Id>\
             <DomainName>origin.example.com</DomainName>\
             <CustomOriginConfig><HTTPPort>80</HTTPPort><HTTPSPort>443</HTTPSPort>\
             <OriginProtocolPolicy>https-only</OriginProtocolPolicy></CustomOriginConfig>\
             </Origin></Items></Origins>\
             <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
             <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
             <ForwardedValues><QueryString>false</QueryString>\
             <Cookies><Forward>none</Forward></Cookies></ForwardedValues>\
             <MinTTL>0</MinTTL></DefaultCacheBehavior>\
             <Comment>standard logging ownership state</Comment>\
             <Logging><Enabled>{enabled}</Enabled><IncludeCookies>false</IncludeCookies>\
             <Bucket>{bucket}</Bucket><Prefix>{prefix}</Prefix></Logging>\
             <PriceClass>PriceClass_All</PriceClass><Enabled>true</Enabled>\
             </DistributionConfig>"
        )
    }
}

/// The rows: both forms of the bucket's endpoint host, a dotted bucket name, a bucket living
/// outside the Region its address states, and a configuration with and without a prefix.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the region-less global endpoint host",
            bucket: "cf-logs-turned-over",
            created_in: None,
            host_region: None,
            prefix: "cf-acl/",
        },
        Row {
            case: "a regional endpoint host, dotted bucket name",
            bucket: "cf.logs.turned.over.regional",
            created_in: None,
            host_region: Some(OTHER_REGION),
            prefix: "",
        },
        Row {
            case: "a bucket living in another Region, named by the region-less global host",
            bucket: "cf-logs-turned-over-elsewhere",
            created_in: Some(OTHER_REGION),
            host_region: None,
            prefix: "elsewhere/",
        },
    ]
}

/// Turn the bucket's Object Ownership over to `setting`, through the ONE call Amazon S3
/// publishes for it — so the state the rule is judged against is the state the object store
/// itself reports, established after the bucket was created.
async fn turn_ownership_over(emulator: &Emulator, row: &Row, setting: ObjectOwnership) {
    let rule = OwnershipControlsRule::builder()
        .object_ownership(setting.clone())
        .build()
        .expect("an ownership-controls rule names its setting");
    let controls = OwnershipControls::builder()
        .rules(rule)
        .build()
        .expect("an ownership-controls container carries its rules");
    emulator
        .s3_in(row.region())
        .put_bucket_ownership_controls()
        .bucket(row.bucket)
        .ownership_controls(controls)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!(
                "case {:?}: putting {setting:?} on {} must succeed, got {error:?}",
                row.case, row.bucket
            )
        });
}

/// `CreateDistribution` with `config`.
async fn create(router: &MultiServiceRouter, config: &str) -> Answer {
    call(
        router,
        "POST",
        &format!("/{API_VERSION}/distribution"),
        Some(config),
        None,
    )
    .await
}

/// `GetDistributionConfig`: the configuration the distribution runs under, and the version it
/// is at.
async fn get_config(router: &MultiServiceRouter, id: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/{API_VERSION}/distribution/{id}/config"),
        None,
        None,
    )
    .await
}

/// `UpdateDistribution` submitting `config` at the version `etag`.
async fn update(router: &MultiServiceRouter, id: &str, config: &str, etag: &str) -> Answer {
    call(
        router,
        "PUT",
        &format!("/{API_VERSION}/distribution/{id}/config"),
        Some(&complete_behavior_flags(config)),
        Some(etag),
    )
    .await
}

/// Assert that `answered` is the refusal of a log bucket whose ACLs are disabled, naming
/// `specified` — the value the request's own `Logging.Bucket` carried.
fn assert_refused_for_acl_access(answered: &Answer, case: &str, specified: &str) {
    assert_eq!(
        answered.status, 400,
        "case {case:?}: expected the configuration to be refused 400, got {} and {}",
        answered.status, answered.raw
    );
    assert_eq!(
        answered.error_code(),
        "InvalidArgument",
        "case {case:?}: expected InvalidArgument, got {:?} in {}",
        answered.error_code(),
        answered.raw
    );
    let message = answered.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        message,
        acl_access_not_enabled(specified),
        "case {case:?}: expected the refusal to name the bucket as specified, got {message:?}"
    );
}

// ---------------------------------------------------------------------------
// The rules
// ---------------------------------------------------------------------------

/// RULE, over the CREATE: one unchanged configuration enabling standard logging is refused
/// while the bucket it names has its ACLs disabled and accepted once they are enabled again —
/// the verdict is the bucket's current state, whenever that state was established — and the
/// refusal creates nothing and touches no ACL.
#[tokio::test]
async fn a_create_follows_the_log_buckets_current_object_ownership() {
    let emulator = Emulator::new();
    for row in rows() {
        let case = row.case;
        // The bucket is created with its ACLs ENABLED and turned over afterwards, so what the
        // refusal rests on is a setting established by a later call rather than by the create.
        emulator
            .bucket_in(row.bucket, Ownership::BucketOwnerPreferred, row.created_in)
            .await;
        turn_ownership_over(&emulator, &row, ObjectOwnership::BucketOwnerEnforced).await;
        let owner_grants = emulator.acl_grants_in(row.bucket, row.region()).await;
        let reference = format!("ownership-create-{}", row.bucket);
        let config = row.config(&reference, true);

        let refused = create(&emulator.router, &config).await;

        assert_refused_for_acl_access(&refused, case, &row.logging_host());
        assert!(
            refused.root().find_text("Id").is_none(),
            "case {case:?}: expected no distribution to be reported, got {}",
            refused.raw
        );
        let after = emulator.acl_grants_in(row.bucket, row.region()).await;
        assert_eq!(
            after, owner_grants,
            "case {case:?}: expected a refused create to leave the bucket's ACL alone, got \
             {after:?}"
        );

        // ACLs on again, and the SAME document — byte for byte, caller reference included — is
        // accepted. A 201 is also what proves the refused create stored nothing: a repeat of a
        // stored caller reference is answered with the distribution it already names.
        turn_ownership_over(&emulator, &row, ObjectOwnership::BucketOwnerPreferred).await;

        let accepted = create(&emulator.router, &config).await;

        assert_eq!(
            accepted.status, 201,
            "case {case:?}: expected the same configuration to be accepted 201 once the \
             bucket's ACLs are enabled, got {} and {}",
            accepted.status, accepted.raw
        );
        let granted = emulator
            .log_delivery_grants_in(row.bucket, row.region())
            .await;
        assert_eq!(
            granted, 1,
            "case {case:?}: expected the log-delivery account to hold FULL_CONTROL once, got \
             {granted} in {:?}",
            emulator.acl_grants_in(row.bucket, row.region()).await
        );
    }
}

/// RULE, over the UPDATE: the same two answers hold when an update turns standard logging on —
/// and the refused update changes NOTHING, so the distribution's version and its whole stored
/// configuration are what they were, and the version the refusal was submitted under still
/// governs the update that is accepted once the bucket's ACLs are enabled.
#[tokio::test]
async fn an_update_follows_it_too_and_a_refused_update_changes_nothing() {
    let emulator = Emulator::new();
    for row in rows() {
        let case = row.case;
        emulator
            .bucket_in(row.bucket, Ownership::BucketOwnerPreferred, row.created_in)
            .await;
        let reference = format!("ownership-update-{}", row.bucket);
        let created = create(&emulator.router, &row.config(&reference, false)).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: expected a distribution logging nowhere to be created, got {} and {}",
            created.status, created.raw
        );
        let id = created
            .root()
            .find_text("Id")
            .expect("a created distribution reports its id")
            .to_string();

        turn_ownership_over(&emulator, &row, ObjectOwnership::BucketOwnerEnforced).await;
        let before = get_config(&emulator.router, &id).await;
        assert_eq!(
            before.status, 200,
            "case {case:?}: expected the stored configuration to be readable, got {} and {}",
            before.status, before.raw
        );
        let etag = before.header("etag").to_string();
        let enabling = row.config(&reference, true);

        let refused = update(&emulator.router, &id, &enabling, &etag).await;

        assert_refused_for_acl_access(&refused, case, &row.logging_host());
        let after = get_config(&emulator.router, &id).await;
        assert_eq!(
            after.header("etag"),
            etag,
            "case {case:?}: expected a refused update to mint no version, got {:?}",
            after.header("etag")
        );
        assert_eq!(
            after.raw, before.raw,
            "case {case:?}: expected the stored configuration to be unchanged, got {}",
            after.raw
        );
        let granted = emulator
            .log_delivery_grants_in(row.bucket, row.region())
            .await;
        assert_eq!(
            granted, 0,
            "case {case:?}: expected a refused update to grant nothing, got {granted}"
        );

        // ACLs on again: the same document, at the same version the refusal was submitted
        // under, is accepted — and the grant the stored configuration owes is on the bucket.
        turn_ownership_over(&emulator, &row, ObjectOwnership::BucketOwnerPreferred).await;

        let accepted = update(&emulator.router, &id, &enabling, &etag).await;

        assert_eq!(
            accepted.status, 200,
            "case {case:?}: expected the same update to be accepted 200 once the bucket's ACLs \
             are enabled, got {} and {}",
            accepted.status, accepted.raw
        );
        let granted = emulator
            .log_delivery_grants_in(row.bucket, row.region())
            .await;
        assert_eq!(
            granted, 1,
            "case {case:?}: expected the log-delivery account to hold FULL_CONTROL once, got \
             {granted} in {:?}",
            emulator.acl_grants_in(row.bucket, row.region()).await
        );
        let stored = get_config(&emulator.router, &id).await;
        let logging = stored
            .root()
            .descendant("Logging")
            .unwrap_or_else(|| panic!("case {case:?}: expected a Logging block in {}", stored.raw));
        assert_eq!(
            logging.find_text("Enabled").unwrap_or_default(),
            "true",
            "case {case:?}: expected the stored configuration to report logging on, got {}",
            stored.raw
        );
        assert_eq!(
            logging.find_text("Bucket").unwrap_or_default(),
            row.logging_host(),
            "case {case:?}: expected the stored configuration to name the log bucket, got {}",
            stored.raw
        );
    }
}
