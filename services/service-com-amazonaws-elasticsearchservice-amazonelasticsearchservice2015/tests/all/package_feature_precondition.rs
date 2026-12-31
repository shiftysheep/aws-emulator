// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule of `AssociatePackage`: the DOMAIN's package-feature
//! precondition is what this operation reports about the domain, and it is reported
//! before the domain is resolved as a resource.
//!
//! A package is installed only on a domain the control plane can CONFIRM is on the
//! latest service software. Two kinds of domain fail that: one still provisioning a
//! change, and a name this Region holds no domain under at all — nothing confirms a
//! record that is not there. Both are refused with **HTTP 400** `ValidationException`
//! carrying the service's fixed software-version sentence, which has no variable part
//! (no domain name, no package id, no version is interpolated into it, and it ends in a
//! space). The operation therefore never answers a domain-lookup miss: the modelled
//! `ResourceNotFoundException` — and the status this API answers a missing DOMAIN with
//! on the operations that do resolve one (`super::missing_resource_not_found_status`) —
//! is no part of this operation's answers.
//!
//! The rule is asserted over a TABLE rather than one call: the rows differ along what
//! the rule generalises over — which Region holds the name, and the form of the name
//! itself at the published bounds of `DomainName` (length 3..28, `^[a-z][a-z0-9\-]+$`).
//! A control follows: the SAME route, the same package and a domain whose provisioning
//! HAS settled answers 200 and the association is readable back, so the refusal is the
//! precondition and not the route.
//!
//! The members and errors asserted are this model's own:
//!
//! ```text
//! smithy_query(query="operation",operation="AssociatePackage",model_path="services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json")
//! ```

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_elasticsearchservice_amazonelasticsearchservice2015::state::NOT_ON_LATEST_SOFTWARE_MESSAGE;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, router, Answer};

/// The Region every call is signed for unless a case says otherwise.
const REGION: &str = "us-east-1";

/// A second Region, used to hold a domain that is therefore absent in [`REGION`].
const OTHER_REGION: &str = "eu-central-1";

/// The class every refusal below carries, and the status it carries it on.
const REFUSED_CLASS: &str = "ValidationException";
const REFUSED_STATUS: u16 = 400;

/// How long a settled domain is waited FOR before the wait is called a failure. Generous
/// on purpose: the emulator's provisioning span is far shorter, and nothing here is
/// timed — the loop below waits for the CONDITION the domain reports.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long the poll loop pauses between two reads of the domain's own status.
const SETTLE_POLL: Duration = Duration::from_millis(20);

/// Create a domain in `region`, asserting the create landed.
async fn create_domain(router: &MultiServiceRouter, region: &str, name: &str) -> String {
    let created = call_in(
        router,
        region,
        "POST",
        "/2015-01-01/es/domain",
        Some(&json!({"DomainName": name, "ElasticsearchVersion": "7.10"})),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {name:?} in {region:?}: the create must answer 200, got {} {}",
        created.status, created.body
    );
    name.to_string()
}

/// Create a package in [`REGION`], returning the id the service minted.
async fn create_package(router: &MultiServiceRouter, name: &str) -> String {
    let created = call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/packages",
        Some(&json!({
            "PackageName": name,
            "PackageType": "TXT-DICTIONARY",
            "PackageSource": {"S3BucketName": "pkg-bucket", "S3Key": "dict.txt"}
        })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: the package create must answer 200, got {} {}",
        created.status, created.body
    );
    created.text(name, "/PackageDetails/PackageID")
}

/// One associate call, signed for `region`.
async fn associate(
    router: &MultiServiceRouter,
    region: &str,
    package_id: &str,
    domain_name: &str,
) -> Answer {
    call_in(
        router,
        region,
        "POST",
        &format!("/2015-01-01/packages/associate/{package_id}/{domain_name}"),
        None,
    )
    .await
}

/// Wait until the domain reports it is no longer provisioning — the CONDITION, read
/// from the domain's own `DomainStatus.Processing`, rather than a fixed pause.
async fn settled(router: &MultiServiceRouter, domain: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = call_in(
            router,
            REGION,
            "GET",
            &format!("/2015-01-01/es/domain/{domain}"),
            None,
        )
        .await;
        if described.at(domain, "/DomainStatus/Processing") == &Value::Bool(false) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {domain:?}: the domain never left Processing, got {}",
            described.body
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// RULE: an associate naming a domain this Region holds no record of is refused with the
/// domain's software-version precondition — HTTP 400 `ValidationException` and the
/// service's fixed sentence — and never as a domain that does not exist.
#[tokio::test]
async fn a_domain_the_region_cannot_confirm_is_refused_with_the_software_version_sentence() {
    let router = router();
    // A package that DOES resolve, so each refusal below is about the domain half of
    // the route and not about the package half.
    let package_id = create_package(&router, "precondition-dict").await;
    // A domain held by another Region's control plane, so absent in `REGION`.
    let elsewhere = create_domain(&router, OTHER_REGION, "elsewhere-domain").await;

    for (case, domain) in [
        ("the shortest allowed name", "abc".to_string()),
        ("a hyphenated name", "never-created-domain".to_string()),
        ("a name carrying digits", "domain-7-probe-42".to_string()),
        (
            "the longest allowed name",
            "a-very-long-absent-domain-nm".to_string(),
        ),
        ("a name held only by another Region", elsewhere.clone()),
    ] {
        assert!(
            domain.len() >= 3 && domain.len() <= 28,
            "case {case:?}: {domain:?} is outside the modelled DomainName length 3..28"
        );
        let refused = associate(&router, REGION, &package_id, &domain).await;
        assert_eq!(
            refused.status, REFUSED_STATUS,
            "case {case:?}: the associate must be refused with {REFUSED_STATUS}, got {} {}",
            refused.status, refused.body
        );
        assert!(
            refused.error_type.contains(REFUSED_CLASS),
            "case {case:?}: the error must be {REFUSED_CLASS}, got {:?} / {}",
            refused.error_type,
            refused.body
        );
        assert_eq!(
            refused.text(case, "/message"),
            NOT_ON_LATEST_SOFTWARE_MESSAGE,
            "case {case:?}: expected {NOT_ON_LATEST_SOFTWARE_MESSAGE:?}, got {}",
            refused.body
        );
    }

    // No refusal wrote anything: the package still holds no association at all.
    let listed = call_in(
        &router,
        REGION,
        "GET",
        &format!("/2015-01-01/packages/{package_id}/domains"),
        None,
    )
    .await;
    assert_eq!(
        listed.at("after the table", "/DomainPackageDetailsList"),
        &json!([]),
        "after the table: a refused associate must write nothing, got {}",
        listed.body
    );
}

/// The control: the same route, the same package and a domain whose provisioning has
/// SETTLED is served — so the refusals above are the precondition and not the route, and
/// the association the success reports is readable back.
#[tokio::test]
async fn a_domain_on_the_latest_software_takes_the_package() {
    let router = router();
    let package_id = create_package(&router, "control-dict").await;
    let domain = create_domain(&router, REGION, "control-domain").await;
    settled(&router, &domain).await;

    let associated = associate(&router, REGION, &package_id, &domain).await;
    assert_eq!(
        associated.status, 200,
        "case {domain:?}: a settled domain must take the package, got {} {}",
        associated.status, associated.body
    );
    assert_eq!(
        associated.text(&domain, "/DomainPackageDetails/DomainName"),
        domain,
        "case {domain:?}: the answer must name the domain, got {}",
        associated.body
    );

    let listed = call_in(
        &router,
        REGION,
        "GET",
        &format!("/2015-01-01/domain/{domain}/packages"),
        None,
    )
    .await;
    assert_eq!(
        listed
            .at(&domain, "/DomainPackageDetailsList")
            .as_array()
            .map(Vec::len),
        Some(1),
        "case {domain:?}: the stored association must be readable back, got {}",
        listed.body
    );
    assert_eq!(
        listed.text(&domain, "/DomainPackageDetailsList/0/PackageID"),
        package_id,
        "case {domain:?}: the association must name the package, got {}",
        listed.body
    );
}
