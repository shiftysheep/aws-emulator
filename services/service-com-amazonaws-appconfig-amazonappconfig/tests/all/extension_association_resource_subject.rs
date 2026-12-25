// SPDX-License-Identifier: CC0-1.0

//! WHICH resource an extension association's `ResourceIdentifier` is refused for: the
//! subject of the `ResourceNotFoundException` `CreateExtensionAssociation` answers an
//! identifier that addresses nothing.
//!
//! The rule under test, one level more general than any single request: `ResourceIdentifier`
//! is "the ARN of an application, configuration profile, or environment"
//! (`smithy_query(query="doc",shape="CreateExtensionAssociationRequest",member="ResourceIdentifier")`),
//! so the identifier CARRIES the kind of resource it addresses, and the HTTP 404
//! `ResourceNotFoundException` names that kind — `Application`, `Environment` or
//! `Configuration Profile`, each spelled as that kind's own refusals spell it — echoes the
//! identifier as the request sent it under the label `ARN`, and reports the serving account.
//! The generic `Resource` subject is kept only for an identifier that addresses no kind an
//! association binds at all.
//!
//! The table spans what the rule generalises over: which of the three associable kinds the
//! ARN addresses, WHICH segment of its path is the unresolvable one (the leaf, or the
//! application the leaf hangs off), the Region and the id shape the ARN carries, and — for
//! the fallback — an ARN naming a kind no association binds and an ARN of another service.
//! The three ARNs that DO resolve are the positive control: each is associated and read back
//! through `GetExtensionAssociation`.
//!
//! A value that is no ARN at all never reaches this lookup — it is refused on the input
//! before it, which `extension_association_resource_identifier_arn_shape` is the suite for.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::appconfig_workflow::{
    account, create_application, create_environment, create_profile, router, Answer,
};
use crate::extension_associations::{associate, authored_without_parameter, get_association};
use crate::resource_tags::arn;

/// The error code of a refusal, without its namespace.
fn code(answer: &Answer) -> String {
    answer
        .error_code()
        .split('#')
        .next_back()
        .unwrap_or_default()
        .to_string()
}

/// The refusal sentence the rule asks for: the kind the identifier addresses, the
/// identifier as sent, and the account the lookup was scoped to.
fn expected(subject: &str, identifier: &str) -> String {
    format!(
        "{subject} with ARN {identifier} could not be found for account {}.",
        account()
    )
}

/// Ask for an association of the one AWS-authored extension that declares no parameter, so
/// the request reaches the `ResourceIdentifier` lookup on its own.
async fn associate_resource(router: &MultiServiceRouter, identifier: &str) -> Answer {
    associate(
        router,
        &json!({
            "ExtensionIdentifier": authored_without_parameter(),
            "ResourceIdentifier": identifier,
        }),
    )
    .await
}

#[tokio::test]
async fn an_unresolvable_resource_identifier_is_refused_for_the_kind_it_addresses() {
    let router = router();
    let application = create_application(&router, "subject-app").await;
    let environment = create_environment(&router, &application, "subject-env").await;
    let profile = create_profile(&router, &application, "subject-profile").await;

    // A 7-character id of the shape this service mints, held by nothing.
    let absent = "zz00zz0";
    // An id at the long end of what an AppConfig ARN carries, likewise held by nothing.
    let absent_long = "a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6";

    let rows: Vec<(String, String, &str)> = vec![
        (
            "an application ARN no application answers to".to_string(),
            arn(&format!("application/{absent}")),
            "Application",
        ),
        (
            "an environment ARN under a real application, naming no environment".to_string(),
            arn(&format!("application/{application}/environment/{absent}")),
            "Environment",
        ),
        (
            "an environment ARN whose application segment names none".to_string(),
            arn(&format!("application/{absent}/environment/{environment}")),
            "Environment",
        ),
        (
            "an environment ARN with neither segment resolving".to_string(),
            arn(&format!("application/{absent}/environment/{absent_long}")),
            "Environment",
        ),
        (
            // The kind is read off the ARN's resource portion, so the Region section does
            // not change the subject — and the identifier is echoed exactly as sent.
            "an environment ARN minted in another Region".to_string(),
            engine::emulator_arn(
                "appconfig",
                "eu-west-1",
                &format!("application/{application}/environment/{absent}"),
            ),
            "Environment",
        ),
        (
            "a configuration profile ARN under a real application, naming no profile"
                .to_string(),
            arn(&format!(
                "application/{application}/configurationprofile/{absent}"
            )),
            "Configuration Profile",
        ),
        (
            "a configuration profile ARN whose application segment names none".to_string(),
            arn(&format!("application/{absent}/configurationprofile/{profile}")),
            "Configuration Profile",
        ),
        (
            // Not one of the three kinds an association binds: nothing on the path is named,
            // so the generic subject stands.
            "a deployment ARN, a kind no association binds".to_string(),
            arn(&format!(
                "application/{application}/environment/{environment}/deployment/7"
            )),
            "Resource",
        ),
        (
            "a deployment strategy ARN".to_string(),
            arn(&format!("deploymentstrategy/{absent}")),
            "Resource",
        ),
        (
            "an extension version ARN".to_string(),
            arn(&format!("extension/{absent}/1")),
            "Resource",
        ),
        (
            "an ARN of another service entirely".to_string(),
            format!("arn:aws:sqs:us-east-1:{}:lifecycle-events", account()),
            "Resource",
        ),
    ];

    for (case, identifier, subject) in &rows {
        let answer = associate_resource(&router, identifier).await;
        assert_eq!(
            answer.status,
            404,
            "case {case:?}: expected 404, got {} / {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        assert_eq!(
            code(&answer),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {}",
            answer.error_code()
        );
        let wanted = expected(subject, identifier);
        assert_eq!(
            answer.string("Message").as_deref(),
            Some(wanted.as_str()),
            "case {case:?}: expected message {wanted:?}, got {:?}",
            answer.string("Message")
        );
    }

    // The positive control: each of the three kinds, addressed by an ARN that DOES resolve,
    // is associated and reports that resource back through the reader.
    let resolving = [
        ("an application", arn(&format!("application/{application}"))),
        (
            "an environment",
            arn(&format!("application/{application}/environment/{environment}")),
        ),
        (
            "a configuration profile",
            arn(&format!(
                "application/{application}/configurationprofile/{profile}"
            )),
        ),
    ];
    for (case, identifier) in &resolving {
        let answer = associate_resource(&router, identifier).await;
        assert_eq!(
            answer.status,
            201,
            "case {case:?}: expected 201, got {} / {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        let id = answer
            .string("Id")
            .unwrap_or_else(|| panic!("case {case:?}: the create answered no Id"));
        let read = get_association(&router, &id).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: GetExtensionAssociation expected 200, got {} / {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        assert_eq!(
            read.string("ResourceArn").as_deref(),
            Some(identifier.as_str()),
            "case {case:?}: expected the bound resource {identifier:?}, got {:?}",
            read.string("ResourceArn")
        );
    }
}
