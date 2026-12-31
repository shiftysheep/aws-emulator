// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule of this API's Cognito options: the role ARN they carry
//! has to be a well-formed IAM ROLE ARN, and a value that is not one is refused for NOT
//! BEING ONE.
//!
//! `CognitoOptions$RoleArn` targets a shape carrying `@length` 20..2048 and NO `@pattern`
//! (`smithy_query(query="shape",shape="CognitoOptions,RoleArn")`), so the modelled
//! constraints cannot express the form the service requires. The service states the form
//! as the REASON: **HTTP 400** `ValidationException` whose message is the fixed text
//! `Invalid Role Arn : ` followed by the ARN exactly as the request supplied it. That
//! reason is independent of the length bound in both directions, which is what the table
//! below spans:
//!
//! * a malformed value SHORT enough to break the modelled minimum as well is still
//!   refused for its form — not with the framework's `Member must have length greater
//!   than or equal to 20` clause, which would tell a caller to pad a value that no
//!   padding turns into a role ARN;
//! * a malformed value well clear of both bounds is refused too, where enforcing the
//!   length alone would have ACCEPTED it and stored Cognito options AWS rejects;
//! * a WELL-FORMED role ARN past the modelled maximum keeps the framework's own length
//!   clause, because its form is not what is wrong with it.
//!
//! Every operation that takes `CognitoOptions` is a row — the domain create and the
//! configuration update — and a control proves the accepted forms round-trip into the
//! stored configuration.
//!
//! The members and errors asserted are this model's own:
//!
//! ```text
//! smithy_query(query="operation",operation="CreateElasticsearchDomain,UpdateElasticsearchDomainConfig",model_path="services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json")
//! ```

use serde_json::json;
use service_com_amazonaws_elasticsearchservice_amazonelasticsearchservice2015::state::INVALID_ROLE_ARN_PREFIX;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, router, Answer};

/// The Region every call is signed for.
const REGION: &str = "us-east-1";

/// The class every refusal below carries, and the status it carries it on.
const REFUSED_CLASS: &str = "ValidationException";
const REFUSED_STATUS: u16 = 400;

/// The modelled maximum length of `RoleArn`, read off the member's own `@length`.
const ROLE_ARN_MAX: usize = 2048;

/// A domain name that is legal for `DomainName` and unique per case.
fn domain_name(index: usize) -> String {
    format!("cognito-arn-{index}")
}

/// Create a domain carrying `cognito`, if any, and answer what the service said.
async fn create(
    router: &MultiServiceRouter,
    name: &str,
    cognito: Option<serde_json::Value>,
) -> Answer {
    let mut body = json!({"DomainName": name, "ElasticsearchVersion": "7.10"});
    if let Some(cognito) = cognito {
        body["CognitoOptions"] = cognito;
    }
    call_in(router, REGION, "POST", "/2015-01-01/es/domain", Some(&body)).await
}

/// Update `name`'s configuration with `cognito`, and answer what the service said.
async fn update(
    router: &MultiServiceRouter,
    name: &str,
    cognito: serde_json::Value,
) -> Answer {
    call_in(
        router,
        REGION,
        "POST",
        &format!("/2015-01-01/es/domain/{name}/config"),
        Some(&json!({"CognitoOptions": cognito})),
    )
    .await
}

/// The role ARNs this API refuses the FORM of, each with what is wrong with it.
///
/// The forms come from what an IAM role ARN IS —
/// `arn:<partition>:iam::<account>:role<path><name>`, a partition-global ARN of six
/// fields — so each row breaks one part of it: the field count, the entity type, the
/// vendor, the Region field, the name, and the ARN shape itself. Lengths span the
/// modelled bound: the first row is shorter than the modelled minimum of 20 and every
/// other row is well clear of it, so the refusal cannot be the length bound wearing
/// another sentence.
fn malformed_role_arns() -> Vec<(&'static str, String)> {
    vec![
        (
            "an ARN missing the account field, shorter than the modelled minimum",
            "arn:aws:iam::role/x".to_string(),
        ),
        (
            "an ARN missing the account field, longer than the modelled minimum",
            "arn:aws:iam::role/elasticsearch-cognito-access".to_string(),
        ),
        (
            "an IAM USER rather than a role",
            "arn:aws:iam::123456789012:user/kibana-reader".to_string(),
        ),
        (
            "another service's ARN",
            "arn:aws:es:us-east-1:123456789012:domain/searchdomain".to_string(),
        ),
        (
            "an IAM ARN carrying a Region",
            "arn:aws:iam:us-east-1:123456789012:role/kibana".to_string(),
        ),
        (
            "a role ARN with no role name",
            "arn:aws:iam::123456789012:role/".to_string(),
        ),
        (
            "a value that is no ARN at all",
            "cognito-access-role-for-kibana".to_string(),
        ),
    ]
}

/// The role ARNs this API accepts the form of: a role at the account root, one under an
/// IAM PATH, one in another partition, and one naming another account (whose roles are
/// well formed whatever this account holds).
fn well_formed_role_arns() -> Vec<(&'static str, String)> {
    vec![
        (
            "a role at the account root",
            "arn:aws:iam::123456789012:role/kibana-access".to_string(),
        ),
        (
            "a role under an IAM path",
            "arn:aws:iam::123456789012:role/service-role/CognitoAccessForAmazonES".to_string(),
        ),
        (
            "a role in another partition",
            "arn:aws-us-gov:iam::123456789012:role/kibana-access".to_string(),
        ),
        (
            "a role of another account",
            "arn:aws:iam::210987654321:role/kibana-access".to_string(),
        ),
    ]
}

/// Assert one refusal: the status, the class, and the whole message — the fixed reason
/// followed by the ARN as submitted.
fn assert_invalid_role_arn(case: &str, role_arn: &str, answer: &Answer) {
    assert_eq!(
        answer.status, REFUSED_STATUS,
        "case {case:?}: expected HTTP {REFUSED_STATUS}, got {} {}",
        answer.status, answer.body
    );
    assert!(
        answer.error_type.contains(REFUSED_CLASS),
        "case {case:?}: the error must be {REFUSED_CLASS}, got {:?} / {}",
        answer.error_type,
        answer.body
    );
    let expected = format!("{INVALID_ROLE_ARN_PREFIX}{role_arn}");
    assert_eq!(
        answer.text(case, "/message"),
        expected,
        "case {case:?}: expected {expected:?}, got {}",
        answer.body
    );
}

/// RULE: a Cognito role ARN that is not a well-formed IAM role ARN is refused with the
/// service's own form refusal, on the domain create and on the configuration update
/// alike — whether or not the value also breaks the member's modelled length bound.
#[tokio::test]
async fn a_cognito_role_arn_of_the_wrong_form_is_refused_for_its_form() {
    let router = router();
    // A domain that exists, so the update rows are refused on the request's own value
    // and not on a domain that is not there.
    let held = domain_name(0);
    let created = create(&router, &held, None).await;
    assert_eq!(
        created.status, 200,
        "case {held:?}: the create must answer 200, got {} {}",
        created.status, created.body
    );

    for (index, (form, role_arn)) in malformed_role_arns().into_iter().enumerate() {
        let options = json!({"Enabled": true, "RoleArn": role_arn});
        let case = format!("CreateElasticsearchDomain with {form}");
        let refused = create(&router, &domain_name(index + 1), Some(options.clone())).await;
        assert_invalid_role_arn(&case, &role_arn, &refused);

        let case = format!("UpdateElasticsearchDomainConfig with {form}");
        let refused = update(&router, &held, options).await;
        assert_invalid_role_arn(&case, &role_arn, &refused);

        // The refused create stored nothing: the name it named is still free.
        let described = call_in(
            &router,
            REGION,
            "GET",
            &format!("/2015-01-01/es/domain/{}", domain_name(index + 1)),
            None,
        )
        .await;
        assert_eq!(
            described.status, 404,
            "case {form:?}: a refused create must store no domain, got {} {}",
            described.status, described.body
        );
    }

    // And the refused updates left the held domain's configuration carrying no Cognito
    // role at all.
    let config = call_in(
        &router,
        REGION,
        "GET",
        &format!("/2015-01-01/es/domain/{held}/config"),
        None,
    )
    .await;
    assert!(
        config.missing("/DomainConfig/CognitoOptions/Options/RoleArn"),
        "after the table: a refused update must store no role ARN, got {}",
        config.body
    );
}

/// The control on the other side of the rule: a well-formed role ARN is accepted and
/// round-trips into the stored configuration, so the refusals above are the form of the
/// value and not the member.
#[tokio::test]
async fn a_well_formed_cognito_role_arn_is_stored_and_read_back() {
    let router = router();
    for (index, (form, role_arn)) in well_formed_role_arns().into_iter().enumerate() {
        let name = format!("cognito-ok-{index}");
        let created = create(
            &router,
            &name,
            Some(json!({"Enabled": true, "RoleArn": role_arn})),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {form:?}: a well-formed role ARN must be accepted, got {} {}",
            created.status, created.body
        );
        let config = call_in(
            &router,
            REGION,
            "GET",
            &format!("/2015-01-01/es/domain/{name}/config"),
            None,
        )
        .await;
        assert_eq!(
            config.text(form, "/DomainConfig/CognitoOptions/Options/RoleArn"),
            role_arn,
            "case {form:?}: the stored configuration must report the ARN as supplied, got {}",
            config.body
        );
    }
}

/// The OTHER bound of the member: a role ARN whose form is right and whose LENGTH is one
/// past the modelled maximum keeps the framework's own length clause, because the form is
/// not what is wrong with it — so the form refusal has not replaced the modelled report.
#[tokio::test]
async fn a_well_formed_role_arn_past_the_modelled_maximum_keeps_the_length_clause() {
    let router = router();
    let prefix = "arn:aws:iam::123456789012:role/";
    let over = format!(
        "{prefix}{}",
        "x".repeat(ROLE_ARN_MAX + 1 - prefix.chars().count())
    );
    assert_eq!(
        over.chars().count(),
        ROLE_ARN_MAX + 1,
        "case the maximum: the value must be exactly one past {ROLE_ARN_MAX}, got {}",
        over.chars().count()
    );

    let refused = create(
        &router,
        "cognito-too-long",
        Some(json!({"Enabled": true, "RoleArn": over})),
    )
    .await;
    assert_eq!(
        refused.status, REFUSED_STATUS,
        "case the maximum: expected HTTP {REFUSED_STATUS}, got {} {}",
        refused.status, refused.body
    );
    let message = refused.text("the maximum", "/message");
    assert!(
        message.contains(&ROLE_ARN_MAX.to_string()) && !message.contains(INVALID_ROLE_ARN_PREFIX),
        "case the maximum: expected the modelled length clause naming {ROLE_ARN_MAX}, got \
         {message:?}"
    );

    // And a value AT the maximum, whose form is right, is accepted.
    let at = format!(
        "{prefix}{}",
        "x".repeat(ROLE_ARN_MAX - prefix.chars().count())
    );
    let created = create(
        &router,
        "cognito-at-maximum",
        Some(json!({"Enabled": true, "RoleArn": at})),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case at the maximum: a role ARN of exactly {ROLE_ARN_MAX} characters must be accepted, \
         got {} {}",
        created.status, created.body
    );
}
