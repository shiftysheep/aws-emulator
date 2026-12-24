// SPDX-License-Identifier: CC0-1.0

//! The agreements BETWEEN two members of one `Origin`, end to end over HTTP — and what a create
//! the service refuses for one of them leaves behind.
//!
//! RULE 1: `Origin$ResponseCompletionTimeout` is "the time (in seconds) that a request from
//! CloudFront to the origin can stay open and wait for a response", and the member states the
//! agreement it has with the response timeout the SAME origin is read under: "the value for
//! `ResponseCompletionTimeout` must be equal to or greater than the value for
//! `OriginReadTimeout`. If you don't set a value for `ResponseCompletionTimeout`, CloudFront
//! doesn't enforce a maximum value"
//! (`smithy_query(query="shape",shape="Origin",model_path="services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json")`).
//! So a configuration whose completion timeout is shorter than the read timeout its origin runs
//! under is refused with `InvalidArgument` (HTTP 400) and nothing is stored, and the read timeout
//! it is weighed against is the one the origin RUNS under — the value the request stated, or the
//! one the service supplies for an origin that states none ("the default (if you don't specify
//! otherwise) is 30 seconds"). The rows span what the rule generalises over: which of the two
//! members the request states, the kind of origin configuration carrying the read timeout, each
//! published bound of that read timeout, and which origin of a multi-origin configuration carries
//! the pair.
//!
//! RULE 2: `OriginShield$OriginShieldRegion` states the agreement inside that element — "when you
//! enable CloudFront Origin Shield, you must specify the Amazon Web Services Region for Origin
//! Shield", out of the Regions the Developer Guide publishes for it ("Choosing the Amazon Web
//! Services Region for Origin Shield", linked from that member's own documentation) — so an
//! enabled shield that names no Region, or one that is no Region a shield runs in, is refused
//! with `InvalidArgument` (HTTP 400) naming the Region the request stated, while a shield that is
//! OFF runs nowhere and is admitted whatever it names.
//!
//! RULE 3: a create the service REFUSES creates nothing, so the `CallerReference` it carried names
//! no distribution: the corrected configuration submitted under that same reference is created
//! (HTTP 201) with the `Distribution` payload, its `ETag` and its `Location`, and a read answers
//! the configuration that was accepted. `CreateDistribution`'s `DistributionAlreadyExists` is "the
//! caller reference you attempted to create the distribution with is associated with" ANOTHER
//! distribution, and a refused create leaves none to be associated with.
//!
//! The wire harness is the lifecycle suite's, reused rather than copied;
//! `origin_connection_members.rs` holds the companion rule for the values ONE origin member admits
//! by itself.

use crate::distribution_lifecycle::{
    create_distribution, emulator, get_distribution, is_distribution_id, list_distributions,
    update_distribution, Answer, API_VERSION,
};
use smithy_server_runtime::MultiServiceRouter;

/// The AWS-managed cache policy `Managed-CachingOptimized`, named by the id CloudFront publishes
/// for it: the cache key every behaviour below attaches, so no row states the deprecated group.
const MANAGED_CACHE_POLICY: &str = "658327ea-f89d-4fab-a63d-7e88639e58f6";

/// The wire code and status every refusal below carries.
const INVALID_ARGUMENT: &str = "InvalidArgument";
const BAD_REQUEST: u16 = 400;
const CREATED: u16 = 201;

/// The sentence RULE 1 is refused with. A LITERAL here rather than the crate's own constant, so a
/// reworded refusal fails this suite.
const COMPLETION_BELOW_READ: &str = "The value for ResponseCompletionTimeout must be equal or \
                                     greater than the value for OriginReadTimeout.";

/// The sentence RULE 2 is refused with, around the Region the request stated. A LITERAL for the
/// same reason, including the service's own doubled space before `does`.
fn no_such_shield_region(region: &str) -> String {
    format!("The parameter region {region}  does not exist!.")
}

/// How CloudFront names the Region of a shield a configuration enabled without naming one.
const ABSENT_REGION: &str = "null";

/// The seconds the service supplies for an origin that states no response timeout: "the default
/// (if you don't specify otherwise) is 30 seconds" on each origin configuration's
/// `OriginReadTimeout`.
const SUPPLIED_READ_TIMEOUT: i32 = 30;

/// Which kind of origin configuration an origin of a row carries. Both declare the same
/// `OriginReadTimeout`, which is why the rule is read off the ORIGIN rather than off the kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Custom,
    S3,
}

/// The Origin Shield a row's origin carries: whether it is on, and the Region it names.
#[derive(Debug, Clone, Copy)]
struct Shield {
    enabled: bool,
    region: Option<&'static str>,
}

/// One origin a row states: a member left `None` is one the request omits.
#[derive(Debug, Clone, Copy)]
struct OriginSpec {
    id: &'static str,
    kind: Kind,
    /// `CustomOriginConfig$OriginReadTimeout` / `S3OriginConfig$OriginReadTimeout`.
    read: Option<i32>,
    /// `Origin$ResponseCompletionTimeout`.
    completion: Option<i32>,
    /// `Origin$OriginShield`.
    shield: Option<Shield>,
}

impl OriginSpec {
    /// An origin stating nothing but what its origin configuration requires.
    fn plain(id: &'static str) -> Self {
        Self {
            id,
            kind: Kind::Custom,
            read: None,
            completion: None,
            shield: None,
        }
    }

    /// An origin of `kind` whose read and completion timeouts are the pair RULE 1 weighs.
    fn timeouts(id: &'static str, kind: Kind, read: Option<i32>, completion: Option<i32>) -> Self {
        Self {
            id,
            kind,
            read,
            completion,
            shield: None,
        }
    }

    /// An origin carrying `shield`, and no timeout of its own.
    fn shielded(id: &'static str, shield: Shield) -> Self {
        Self {
            id,
            kind: Kind::Custom,
            read: None,
            completion: None,
            shield: Some(shield),
        }
    }

    /// This origin's `DomainName`, derived from its id so each origin of a row differs in it.
    fn domain(&self) -> String {
        match self.kind {
            Kind::Custom => format!("{}.origin.example.com", self.id),
            Kind::S3 => format!("{}-bucket.s3.amazonaws.com", self.id),
        }
    }

    /// The `Origin` element a client sends for this origin, with its members in the order the
    /// shape declares them (`smithy_query(query="shape",shape="Origin")`).
    fn xml(&self) -> String {
        let read = match self.read {
            Some(seconds) => format!("<OriginReadTimeout>{seconds}</OriginReadTimeout>"),
            None => String::new(),
        };
        let config = match self.kind {
            Kind::Custom => format!(
                "<CustomOriginConfig><HTTPPort>80</HTTPPort><HTTPSPort>443</HTTPSPort>\
                 <OriginProtocolPolicy>https-only</OriginProtocolPolicy>{read}\
                 </CustomOriginConfig>"
            ),
            Kind::S3 => format!(
                "<S3OriginConfig><OriginAccessIdentity></OriginAccessIdentity>{read}\
                 </S3OriginConfig>"
            ),
        };
        let completion = match self.completion {
            Some(seconds) => {
                format!("<ResponseCompletionTimeout>{seconds}</ResponseCompletionTimeout>")
            }
            None => String::new(),
        };
        let shield = match self.shield {
            Some(shield) => {
                let region = match shield.region {
                    Some(region) => format!("<OriginShieldRegion>{region}</OriginShieldRegion>"),
                    None => String::new(),
                };
                format!(
                    "<OriginShield><Enabled>{}</Enabled>{region}</OriginShield>",
                    shield.enabled
                )
            }
            None => String::new(),
        };
        format!(
            "<Origin><Id>{id}</Id><DomainName>{domain}</DomainName>{config}{completion}{shield}\
             </Origin>",
            id = self.id,
            domain = self.domain(),
        )
    }
}

/// The `DistributionConfig` document a row submits: its origins in the order it lists them, and a
/// default cache behaviour targeting the first of them.
fn config_xml(reference: &str, origins: &[OriginSpec]) -> String {
    let items: String = origins.iter().map(OriginSpec::xml).collect();
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>{count}</Quantity><Items>{items}</Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>{target}</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <CachePolicyId>{MANAGED_CACHE_POLICY}</CachePolicyId>\
         </DefaultCacheBehavior>\
         <Comment>the members of one origin that have to agree</Comment>\
         <PriceClass>PriceClass_All</PriceClass>\
         <Enabled>true</Enabled>\
         </DistributionConfig>",
        count = origins.len(),
        target = origins[0].id,
    )
}

/// How many distributions the account holds, which is what says a refused create stored nothing.
async fn stored_count(router: &MultiServiceRouter) -> usize {
    let listed = list_distributions(router, "").await;
    listed
        .root()
        .find_text("Quantity")
        .unwrap_or_default()
        .parse()
        .unwrap_or_default()
}

/// Hold `answer` to being the refusal `message` states, announcing no resource at all.
fn assert_refused(case: &str, answer: &Answer, message: &str) {
    assert_eq!(
        answer.status, BAD_REQUEST,
        "case {case:?}: expected HTTP {BAD_REQUEST}, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        INVALID_ARGUMENT,
        "case {case:?}: expected the error code {INVALID_ARGUMENT}, got {:?} in {}",
        answer.error_code(),
        answer.raw
    );
    let reported = answer.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        reported, message,
        "case {case:?}: expected {message:?}, got {reported:?}"
    );
    assert_eq!(
        answer.header("location"),
        "",
        "case {case:?}: a refused create announces no resource, got {:?}",
        answer.header("location")
    );
}

/// Hold `answer` to being a create the service took, and answer the id it minted.
fn assert_created(case: &str, answer: &Answer) -> String {
    assert_eq!(
        answer.status, CREATED,
        "case {case:?}: expected HTTP {CREATED}, got {} with {}",
        answer.status, answer.raw
    );
    let id = answer.root().text_at("Id").unwrap_or_default().to_string();
    assert!(
        is_distribution_id(&id),
        "case {case:?}: expected a distribution id, got {id:?} in {}",
        answer.raw
    );
    id
}

// ---------------------------------------------------------------------------
// RULE 1: the completion timeout agrees with the read timeout its origin runs under
// ---------------------------------------------------------------------------

/// One row of RULE 1: the origins a configuration states, and the refusal it earns — `None` for a
/// configuration the service takes.
struct PairRow {
    case: &'static str,
    origins: Vec<OriginSpec>,
    refused: bool,
}

/// Every row RULE 1 is asserted over.
fn pair_rows() -> Vec<PairRow> {
    vec![
        PairRow {
            case: "a stated read timeout, with the completion timeout one second short of it",
            origins: vec![OriginSpec::timeouts(
                "primary",
                Kind::Custom,
                Some(30),
                Some(29),
            )],
            refused: true,
        },
        PairRow {
            case: "the completion timeout equal to the stated read timeout",
            origins: vec![OriginSpec::timeouts(
                "primary",
                Kind::Custom,
                Some(30),
                Some(30),
            )],
            refused: false,
        },
        PairRow {
            case: "the completion timeout past the stated read timeout",
            origins: vec![OriginSpec::timeouts(
                "primary",
                Kind::Custom,
                Some(30),
                Some(31),
            )],
            refused: false,
        },
        PairRow {
            case: "no read timeout stated, with the completion timeout one second short of the \
                   one the service supplies",
            origins: vec![OriginSpec::timeouts(
                "primary",
                Kind::Custom,
                None,
                Some(SUPPLIED_READ_TIMEOUT - 1),
            )],
            refused: true,
        },
        PairRow {
            case: "no read timeout stated, with the completion timeout at the one the service \
                   supplies",
            origins: vec![OriginSpec::timeouts(
                "primary",
                Kind::Custom,
                None,
                Some(SUPPLIED_READ_TIMEOUT),
            )],
            refused: false,
        },
        PairRow {
            case: "the read timeout at the top of the seconds it admits, with the completion \
                   timeout one short of it",
            origins: vec![OriginSpec::timeouts(
                "primary",
                Kind::Custom,
                Some(120),
                Some(119),
            )],
            refused: true,
        },
        PairRow {
            case: "the read timeout at the bottom of the seconds it admits, with the completion \
                   timeout equal to it",
            origins: vec![OriginSpec::timeouts(
                "primary",
                Kind::Custom,
                Some(1),
                Some(1),
            )],
            refused: false,
        },
        PairRow {
            case: "an S3 origin's read timeout, with the completion timeout one second short of it",
            origins: vec![OriginSpec::timeouts("primary", Kind::S3, Some(45), Some(44))],
            refused: true,
        },
        PairRow {
            case: "an S3 origin's read timeout, with the completion timeout equal to it",
            origins: vec![OriginSpec::timeouts("primary", Kind::S3, Some(45), Some(45))],
            refused: false,
        },
        PairRow {
            case: "the longest read timeout there is and no completion timeout at all, for which \
                   no maximum is enforced",
            origins: vec![OriginSpec::timeouts(
                "primary",
                Kind::Custom,
                Some(120),
                None,
            )],
            refused: false,
        },
        PairRow {
            case: "two origins, the SECOND of which states a completion timeout short of its own \
                   read timeout",
            origins: vec![
                OriginSpec::timeouts("primary", Kind::Custom, Some(10), Some(60)),
                OriginSpec::timeouts("secondary", Kind::Custom, Some(90), Some(60)),
            ],
            refused: true,
        },
        PairRow {
            case: "two origins whose pairs both agree",
            origins: vec![
                OriginSpec::timeouts("primary", Kind::Custom, Some(10), Some(60)),
                OriginSpec::timeouts("secondary", Kind::S3, Some(60), Some(60)),
            ],
            refused: false,
        },
    ]
}

/// RULE 1 on the create: a completion timeout below the read timeout its origin runs under is
/// refused with nothing stored, and every pair that agrees is stored and reported back.
#[tokio::test]
async fn a_completion_timeout_below_its_origins_read_timeout_is_refused() {
    let router = emulator();
    let mut expected_stored = 0;

    for (index, row) in pair_rows().into_iter().enumerate() {
        let reference = format!("completion-pair-{index}");
        let answer = create_distribution(&router, &config_xml(&reference, &row.origins)).await;
        if row.refused {
            assert_refused(row.case, &answer, COMPLETION_BELOW_READ);
            let count = stored_count(&router).await;
            assert_eq!(
                count, expected_stored,
                "case {:?}: expected the refused create to store nothing, so the account holds \
                 {expected_stored} distributions, got {count}",
                row.case
            );
            continue;
        }
        let id = assert_created(row.case, &answer);
        expected_stored += 1;
        // The configuration a read answers carries the pair that was accepted, origin by origin.
        let read = get_distribution(&router, &id).await;
        let origins = read
            .root()
            .descendant("Origins")
            .unwrap_or_else(|| panic!("case {:?}: no Origins in {}", row.case, read.raw));
        let reported: Vec<Option<String>> = origins
            .descendant("Items")
            .map(|items| {
                items
                    .children_named("Origin")
                    .into_iter()
                    .map(|origin| {
                        origin
                            .find_text("ResponseCompletionTimeout")
                            .map(str::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let expected: Vec<Option<String>> = row
            .origins
            .iter()
            .map(|origin| origin.completion.map(|seconds| seconds.to_string()))
            .collect();
        assert_eq!(
            reported, expected,
            "case {:?}: expected the stored configuration to report {expected:?}, got \
             {reported:?} in {}",
            row.case, read.raw
        );
    }
}

/// RULE 1 and RULE 2 on the UPDATE: the rules are about the configuration, so a write that carries
/// one the service refuses leaves the stored configuration and its version exactly as they were.
#[tokio::test]
async fn a_write_carrying_a_disagreeing_origin_is_refused_on_the_update_too() {
    let router = emulator();
    let reference = "origin-agreement-update-subject";
    let created = create_distribution(
        &router,
        &config_xml(reference, &[OriginSpec::plain("primary")]),
    )
    .await;
    let id = assert_created("the subject distribution", &created);
    let etag = created.header("etag").to_string();

    let refusals: Vec<(&str, Vec<OriginSpec>, String)> = vec![
        (
            "a completion timeout below the read timeout the origin runs under",
            vec![OriginSpec::timeouts(
                "primary",
                Kind::Custom,
                Some(60),
                Some(59),
            )],
            COMPLETION_BELOW_READ.to_string(),
        ),
        (
            "an enabled origin shield naming no Region",
            vec![OriginSpec::shielded(
                "primary",
                Shield {
                    enabled: true,
                    region: None,
                },
            )],
            no_such_shield_region(ABSENT_REGION),
        ),
    ];
    for (case, origins, message) in refusals {
        let answer =
            update_distribution(&router, &id, &config_xml(reference, &origins), Some(&etag)).await;
        assert_refused(case, &answer, &message);
        let read = get_distribution(&router, &id).await;
        assert_eq!(
            read.header("etag"),
            etag,
            "case {case:?}: expected the refused update to leave the version at {etag:?}, got {:?}",
            read.header("etag")
        );
    }

    // A configuration whose members agree IS written, under the version the refusals left
    // standing.
    let accepted = update_distribution(
        &router,
        &id,
        &config_xml(
            reference,
            &[OriginSpec::timeouts(
                "primary",
                Kind::Custom,
                Some(60),
                Some(60),
            )],
        ),
        Some(&etag),
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "an agreeing configuration must be written, got {} with {}",
        accepted.status, accepted.raw
    );
}

// ---------------------------------------------------------------------------
// RULE 2: an enabled origin shield names a Region it can run in
// ---------------------------------------------------------------------------

/// One row of RULE 2: the shield an origin carries, and the Region the refusal names — `None` for
/// a shield the service admits.
struct ShieldRow {
    case: &'static str,
    shield: Shield,
    refused_region: Option<&'static str>,
}

/// Every row RULE 2 is asserted over.
///
/// The Regions admitted below are entries of the published Origin Shield list the report that
/// drove this rule does not cite — `ap-northeast-1`, `sa-east-1` and the `us-east-2` the member's
/// own documentation names as its example — and the refused ones are values written as a Region
/// code (`OriginShieldRegion` carries a `@pattern` of `([a-z]+-){2,3}\d+`, so a value shaped like
/// anything else is refused by the model before a handler runs) that name no Region a shield runs
/// in: one in no area there is, and one past the last number its area publishes.
fn shield_rows() -> Vec<ShieldRow> {
    vec![
        ShieldRow {
            case: "an enabled shield naming no Region",
            shield: Shield {
                enabled: true,
                region: None,
            },
            refused_region: Some(ABSENT_REGION),
        },
        ShieldRow {
            case: "an enabled shield in the Region the member's documentation names",
            shield: Shield {
                enabled: true,
                region: Some("us-east-2"),
            },
            refused_region: None,
        },
        ShieldRow {
            case: "an enabled shield in another published Region",
            shield: Shield {
                enabled: true,
                region: Some("ap-northeast-1"),
            },
            refused_region: None,
        },
        ShieldRow {
            case: "an enabled shield in the southernmost published Region",
            shield: Shield {
                enabled: true,
                region: Some("sa-east-1"),
            },
            refused_region: None,
        },
        ShieldRow {
            case: "an enabled shield naming something that is no Region",
            shield: Shield {
                enabled: true,
                region: Some("xx-nowhere-1"),
            },
            refused_region: Some("xx-nowhere-1"),
        },
        ShieldRow {
            case: "an enabled shield naming a Region number its area does not publish",
            shield: Shield {
                enabled: true,
                region: Some("eu-west-9"),
            },
            refused_region: Some("eu-west-9"),
        },
        ShieldRow {
            case: "a shield that is off and names no Region",
            shield: Shield {
                enabled: false,
                region: None,
            },
            refused_region: None,
        },
        ShieldRow {
            case: "a shield that is off beside a Region no shield could run in",
            shield: Shield {
                enabled: false,
                region: Some("xx-nowhere-1"),
            },
            refused_region: None,
        },
    ]
}

/// RULE 2 on the create: an enabled shield that names no Region it could run in is refused with
/// nothing stored, and every shield the service admits is stored and reported back.
#[tokio::test]
async fn an_enabled_origin_shield_names_a_region_it_can_run_in() {
    let router = emulator();
    let mut expected_stored = 0;

    for (index, row) in shield_rows().into_iter().enumerate() {
        let reference = format!("origin-shield-{index}");
        let origins = vec![OriginSpec::shielded("primary", row.shield)];
        let answer = create_distribution(&router, &config_xml(&reference, &origins)).await;
        match row.refused_region {
            Some(region) => {
                assert_refused(row.case, &answer, &no_such_shield_region(region));
                let count = stored_count(&router).await;
                assert_eq!(
                    count, expected_stored,
                    "case {:?}: expected the refused create to store nothing, so the account \
                     holds {expected_stored} distributions, got {count}",
                    row.case
                );
            }
            None => {
                let id = assert_created(row.case, &answer);
                expected_stored += 1;
                let read = get_distribution(&router, &id).await;
                let shield = read.root().descendant("OriginShield").unwrap_or_else(|| {
                    panic!("case {:?}: no OriginShield in {}", row.case, read.raw)
                });
                let enabled = shield.text_at("Enabled").unwrap_or_default();
                assert_eq!(
                    enabled,
                    row.shield.enabled.to_string(),
                    "case {:?}: expected the shield to be reported {}, got {enabled:?} in {}",
                    row.case,
                    row.shield.enabled,
                    read.raw
                );
                let reported = shield.text_at("OriginShieldRegion");
                assert_eq!(
                    reported,
                    row.shield.region,
                    "case {:?}: expected the stored shield to name {:?}, got {reported:?} in {}",
                    row.case,
                    row.shield.region,
                    read.raw
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// RULE 3: a refused create leaves its caller reference free
// ---------------------------------------------------------------------------

/// RULE 3: whichever member earned the refusal, the reference the refused create carried names no
/// distribution, so the corrected configuration under the SAME reference is created.
#[tokio::test]
async fn a_refused_create_leaves_its_caller_reference_free() {
    let router = emulator();

    let rows: Vec<(&str, Vec<OriginSpec>, String, Vec<OriginSpec>)> = vec![
        (
            "a completion timeout below the read timeout the origin runs under",
            vec![OriginSpec::timeouts(
                "primary",
                Kind::Custom,
                Some(60),
                Some(30),
            )],
            COMPLETION_BELOW_READ.to_string(),
            vec![OriginSpec::timeouts(
                "primary",
                Kind::Custom,
                Some(60),
                Some(60),
            )],
        ),
        (
            "an enabled origin shield naming no Region",
            vec![OriginSpec::shielded(
                "primary",
                Shield {
                    enabled: true,
                    region: None,
                },
            )],
            no_such_shield_region(ABSENT_REGION),
            vec![OriginSpec::shielded(
                "primary",
                Shield {
                    enabled: true,
                    region: Some("eu-west-1"),
                },
            )],
        ),
    ];

    for (index, (case, refused, message, corrected)) in rows.into_iter().enumerate() {
        let reference = format!("reference-freed-{index}");
        let answer = create_distribution(&router, &config_xml(&reference, &refused)).await;
        assert_refused(case, &answer, &message);
        // Every row before this one created exactly one distribution, and this row's refusal
        // created none.
        let count = stored_count(&router).await;
        assert_eq!(
            count, index,
            "case {case:?}: expected the refused create to store nothing, so the account holds \
             {index} distributions, got {count}"
        );

        let retry = create_distribution(&router, &config_xml(&reference, &corrected)).await;
        let id = assert_created(case, &retry);
        assert!(
            retry.header("location").ends_with(&id),
            "case {case:?}: expected the create to announce the distribution it made, got {:?}",
            retry.header("location")
        );
        assert!(
            !retry.header("etag").is_empty(),
            "case {case:?}: expected the create to report the version it wrote, got no ETag"
        );
        let read = get_distribution(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected the created distribution to be readable, got {} with {}",
            read.status, read.raw
        );
        let stored_reference = read.root().find_text("CallerReference").unwrap_or_default();
        assert_eq!(
            stored_reference, reference,
            "case {case:?}: expected the stored distribution to carry the reference the create \
             used, got {stored_reference:?}"
        );
    }
}
