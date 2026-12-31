// SPDX-License-Identifier: CC0-1.0

//! The ORDER IAM decides a request's refusals in, end to end over the awsQuery wire.
//!
//! One rule, in the stages a request passes through: IAM answers the FIRST stage that
//! rejects a value, and says nothing about the stages behind it.
//!
//! * a member's declared BOUND is taken before the FORM its value has to take, so a value
//!   outside both is stated as the bound alone — one clause, not two;
//! * a member whose published form IAM takes ITSELF is answered with that form's one fixed
//!   sentence rather than with the model-level walk's clause, and that sentence answers for a
//!   value of no characters at all, since every such expression requires at least one;
//! * a member documented as an ARN is read by IAM's ARN PARSER before anything is said about
//!   the resource it names: an identifier past the length IAM publishes for that resource
//!   names nothing that could exist, so it is answered as a value the parser cannot read and
//!   never reaches a lookup, and the SERVICE field it carries is decided before the resource
//!   type is;
//! * an ARGUMENT the service does not serve is refused before the entity the request
//!   addresses is resolved, since the fault is in the argument.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: which
//! member carries the value, which operation takes it, which stage rejects it, and HOW the
//! value misses (both published bounds, a character outside the class, no characters at all,
//! an identifier one past a published length and one at it).
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour (status, awsQuery error code, `Message`) rather than a handler called directly.
//! The awsQuery harness is the one `tests/all/user_lifecycle.rs` owns and every suite in this
//! crate shares.

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::role_lifecycle::{borrowed, param};
use crate::user_lifecycle::{account_id, call, element, error_code, router};

/// The ONE code this service answers every refusal of a request's INPUT under, written out
/// rather than read from the implementation: what this suite pins is the code a client
/// branches on.
const VALUE_REFUSAL_CODE: &str = "ValidationError";

/// The awsQuery code the operations' own modelled client-input error renders
/// (`InvalidInputException`'s `awsQueryError`).
const MODELLED_INPUT_CODE: &str = "InvalidInput";

/// AWS's sentence for a value its ARN parser cannot read: the ARN it managed to read sits
/// between two fixed halves, and there is no reading, so the slot renders empty — the two
/// spaces after the colon belong to the template. Written out here rather than read from the
/// implementation, because what this suite pins is the text on the WIRE.
const UNPARSEABLE_ARN: &str = "Invalid ARN:  Could not be parsed!";

/// AWS's sentence for the stage that reads an ARN's SERVICE field.
const WRONG_SERVICE_IN_ARN: &str = "Invalid service in ARN";

/// AWS's sentence for a locale the service does not serve: entirely fixed text.
const LOCALE_NOT_SUPPORTED: &str = "Locale is not supported";

/// A managed policy document inside every form a policy document publishes, so a row about
/// another member is not also a row about this one.
const POLICY_DOCUMENT: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#;

/// A trust policy `CreateRole` accepts, for the rows whose subject is another member.
const TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The envelope the model-level walk states one clause in.
fn one_clause(member: &str, requirement: &str) -> String {
    format!("1 validation error detected: Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// One row of a refusal table: the call to make and the whole message it must carry.
struct Row {
    case: &'static str,
    action: &'static str,
    params: Vec<(String, String)>,
    expected: String,
}

/// RULE: a value outside BOTH its member's declared bound and the form its value has to take
/// is refused for the BOUND alone — IAM takes the bound first, so the envelope counts one
/// validation error and says nothing about the form.
#[tokio::test]
async fn a_value_outside_both_its_bound_and_its_form_states_the_bound_alone() {
    let router = router();
    // An access key id outside its alphabet AND past its maximum: `accessKeyIdType` is length
    // 16..128 with pattern `^[\w]+$`, so a 129-character value carrying a `/` breaks both.
    let past_the_maximum = format!("{}/", "A".repeat(128));
    // A service name with no characters at all: `CreateServiceLinkedRole$AWSServiceName` is
    // length 1..128 with pattern `^[\w+=,.@-]+$`, so an empty value breaks both.
    let rows = vec![
        Row {
            case: "an empty service name, under its minimum and outside its class",
            action: "CreateServiceLinkedRole",
            params: vec![param("AWSServiceName", "")],
            expected: one_clause(
                "aWSServiceName",
                "Member must have length greater than or equal to 1",
            ),
        },
        Row {
            case: "an empty instance profile name, on another operation and another member",
            action: "CreateInstanceProfile",
            params: vec![param("InstanceProfileName", "")],
            expected: one_clause(
                "instanceProfileName",
                "Member must have length greater than or equal to 1",
            ),
        },
        Row {
            case: "an empty access key id, whose minimum is not one",
            action: "DeleteAccessKey",
            params: vec![param("AccessKeyId", "")],
            expected: one_clause(
                "accessKeyId",
                "Member must have length greater than or equal to 16",
            ),
        },
        Row {
            case: "an access key id past its maximum and outside its alphabet",
            action: "DeleteAccessKey",
            params: vec![param("AccessKeyId", &past_the_maximum)],
            expected: one_clause(
                "accessKeyId",
                "Member must have length less than or equal to 128",
            ),
        },
        Row {
            // The CONTROL: a value inside its bound and outside its form is stated as the
            // form, so the rule above is about the order of the two and not about dropping
            // the form clause.
            case: "an access key id inside its bound and outside its alphabet",
            action: "DeleteAccessKey",
            params: vec![param("AccessKeyId", "AKIA/NOT/VALID/ID")],
            expected: one_clause(
                "accessKeyId",
                r"Member must satisfy regular expression pattern: [\w]+",
            ),
        },
    ];

    for Row {
        case,
        action,
        params,
        expected,
    } in rows
    {
        let (status, body) = call(&router, action, &borrowed(&params)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            VALUE_REFUSAL_CODE,
            "case {case:?}: expected {VALUE_REFUSAL_CODE:?}, got {:?}: {body}",
            error_code(&body)
        );
        let message = element(&body, "Message");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// RULE (the other half): the bound outranks the form of the SAME member only — a clause
/// about ANOTHER member states a requirement the bound says nothing about, so both are
/// stated.
#[tokio::test]
async fn a_clause_about_another_member_is_stated_beside_the_bound() {
    let router = router();
    // `existingUserNameType` is length 1..128, so a 129-character name of ordinary characters
    // breaks that bound and nothing else, while the access key id breaks only its alphabet.
    let past_the_user_name_maximum = "u".repeat(129);
    let params = vec![
        param("AccessKeyId", "AKIA/NOT/VALID/ID"),
        param("UserName", &past_the_user_name_maximum),
    ];
    let (status, body) = call(&router, "DeleteAccessKey", &borrowed(&params)).await;
    assert_eq!(status, 400, "expected HTTP 400, got {status}: {body}");
    let message = element(&body, "Message");
    assert!(
        message.starts_with("2 validation errors detected: "),
        "expected both members to be stated, got {message:?}"
    );
    assert!(
        message.contains(
            r"Value at 'accessKeyId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w]+"
        ),
        "expected the other member's form clause to survive, got {message:?}"
    );
    assert!(
        message.contains(
            "Value at 'userName' failed to satisfy constraint: Member must have length less \
             than or equal to 128"
        ),
        "expected the bound clause of the member that broke one, got {message:?}"
    );
}

/// AWS's sentence for a value outside the printable class a password is written in.
fn printable_text_sentence(member: &str) -> String {
    format!(
        "The specified value for {member} is invalid. It must contain only printable ASCII \
         characters."
    )
}

/// RULE: the `Password` a login profile is created or updated with is taken by IAM ITSELF
/// against the printable class its shape publishes, so a value outside that class — including
/// one of no characters at all — is answered with that form's one fixed sentence and with no
/// envelope, no clause and nothing of the value.
#[tokio::test]
async fn a_login_profile_password_outside_the_printable_class_states_that_forms_sentence() {
    let router = router();
    // `passwordType` publishes `^[\u0009\u000A\u000D\u0020-\u00FF]+$`: the class runs to
    // U+00FF and admits only three characters below the space.
    let above_the_class = format!("S3cret{}", '\u{0100}');
    let below_the_class = format!("S3cret{}", '\u{0001}');
    let rows = vec![
        Row {
            case: "a created password carrying a character above the class",
            action: "CreateLoginProfile",
            params: vec![
                param("UserName", "password-holder"),
                param("Password", &above_the_class),
            ],
            expected: printable_text_sentence("password"),
        },
        Row {
            case: "a created password carrying a control character the class leaves out",
            action: "CreateLoginProfile",
            params: vec![
                param("UserName", "password-holder"),
                param("Password", &below_the_class),
            ],
            expected: printable_text_sentence("password"),
        },
        Row {
            case: "a created password of no characters at all",
            action: "CreateLoginProfile",
            params: vec![
                param("UserName", "password-holder"),
                param("Password", ""),
            ],
            expected: printable_text_sentence("password"),
        },
        Row {
            case: "the same member on the UPDATE of a login profile",
            action: "UpdateLoginProfile",
            params: vec![
                param("UserName", "password-holder"),
                param("Password", &above_the_class),
            ],
            expected: printable_text_sentence("password"),
        },
        Row {
            // The CONTRAST: the password members of a password CHANGE are taken by the
            // model-level walk, so they keep that walk's clause even though their shape
            // publishes the very same class. The sentence is per MEMBER.
            case: "the old password of a password change, which the walk takes",
            action: "ChangePassword",
            params: vec![
                param("OldPassword", &above_the_class),
                param("NewPassword", "N3w-password"),
            ],
            expected: one_clause(
                "oldPassword",
                r"Member must satisfy regular expression pattern: [\u0009\u000A\u000D\u0020-\u00FF]+",
            ),
        },
    ];

    for Row {
        case,
        action,
        params,
        expected,
    } in rows
    {
        let (status, body) = call(&router, action, &borrowed(&params)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            VALUE_REFUSAL_CODE,
            "case {case:?}: expected {VALUE_REFUSAL_CODE:?}, got {:?}: {body}",
            error_code(&body)
        );
        let message = element(&body, "Message");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert!(
            !body.contains("S3cret"),
            "case {case:?}: no refusal may echo the password, got {body}"
        );
    }
}

/// AWS's sentence for a `path` outside the form a path publishes.
const INVALID_PATH: &str = "The specified value for path is invalid. It must begin and end with \
                            / and contain only alphanumeric characters and/or / characters.";

/// RULE: the `Path` a resource is filed under is taken against the published form of a path,
/// whichever shape the operation's member targets — the policy path and the entity path
/// publish the same form, so one sentence answers for both.
#[tokio::test]
async fn a_path_outside_its_published_form_states_the_path_sentence() {
    let router = router();
    let rows = vec![
        Row {
            case: "a policy path with neither delimiter",
            action: "CreatePolicy",
            params: vec![
                param("PolicyName", "a-policy"),
                param("PolicyDocument", POLICY_DOCUMENT),
                param("Path", "eng"),
            ],
            expected: INVALID_PATH.to_string(),
        },
        Row {
            case: "a policy path that does not end with the delimiter",
            action: "CreatePolicy",
            params: vec![
                param("PolicyName", "a-policy"),
                param("PolicyDocument", POLICY_DOCUMENT),
                param("Path", "/eng"),
            ],
            expected: INVALID_PATH.to_string(),
        },
        Row {
            case: "a policy path carrying a character outside the class",
            action: "CreatePolicy",
            params: vec![
                param("PolicyName", "a-policy"),
                param("PolicyDocument", POLICY_DOCUMENT),
                param("Path", "/eng west/"),
            ],
            expected: INVALID_PATH.to_string(),
        },
        Row {
            // The SAME member on an operation whose `Path` targets the entity path shape:
            // the sentence belongs to the member and the form, not to one shape.
            case: "a user path with no delimiter at all",
            action: "CreateUser",
            params: vec![param("UserName", "a-user"), param("Path", "eng")],
            expected: INVALID_PATH.to_string(),
        },
        Row {
            case: "an instance profile path with no delimiter at all",
            action: "CreateInstanceProfile",
            params: vec![
                param("InstanceProfileName", "a-profile"),
                param("Path", "eng"),
            ],
            expected: INVALID_PATH.to_string(),
        },
    ];

    for Row {
        case,
        action,
        params,
        expected,
    } in rows
    {
        let (status, body) = call(&router, action, &borrowed(&params)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            VALUE_REFUSAL_CODE,
            "case {case:?}: expected {VALUE_REFUSAL_CODE:?}, got {:?}: {body}",
            error_code(&body)
        );
        let message = element(&body, "Message");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // The CONTROL: a path INSIDE the published form reaches the handler, so the sentence is
    // about the form and not a blanket refusal of the member.
    let params = vec![
        param("PolicyName", "inside-the-form"),
        param("PolicyDocument", POLICY_DOCUMENT),
        param("Path", "/eng/west/"),
    ];
    let (status, body) = call(&router, "CreatePolicy", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "a path inside the published form must reach the handler, got {status}: {body}"
    );
}

/// The six operations addressed by a `SAMLProviderArn`, with the parameters each needs
/// besides that member.
///
/// SOURCE: the operations whose input carries `SAMLProviderArn`
/// (`smithy_query(query="digest")` over this service's model) — the read, the tag read, the
/// update, the two tag writes and the delete.
fn provider_operations() -> Vec<(&'static str, Vec<(String, String)>)> {
    vec![
        ("GetSAMLProvider", Vec::new()),
        ("ListSAMLProviderTags", Vec::new()),
        (
            "UpdateSAMLProvider",
            vec![param("AssertionEncryptionMode", "Allowed")],
        ),
        (
            "TagSAMLProvider",
            vec![
                param("Tags.member.1.Key", "owner"),
                param("Tags.member.1.Value", "identity"),
            ],
        ),
        ("UntagSAMLProvider", vec![param("TagKeys.member.1", "owner")]),
        ("DeleteSAMLProvider", Vec::new()),
    ]
}

/// RULE: a SAML provider's ARN is read by IAM's ARN parser before the store is consulted, so
/// an ARN whose provider name is past the length IAM publishes for one — a provider that
/// could not exist — is refused as a value the parser cannot read, while an ARN whose name is
/// INSIDE that length reaches the lookup and is answered as the absence it is.
#[tokio::test]
async fn a_saml_provider_arn_past_the_published_name_length_cannot_be_parsed() {
    let router = router();
    let account = account_id();
    // `SAMLProviderNameType` is length 1..128, so 129 characters is one past the published
    // maximum and 128 is at it.
    let past_the_maximum = format!("arn:aws:iam::{account}:saml-provider/{}", "n".repeat(129));
    let at_the_maximum = format!("arn:aws:iam::{account}:saml-provider/{}", "n".repeat(128));

    for (action, extra) in provider_operations() {
        let mut params = vec![param("SAMLProviderArn", &past_the_maximum)];
        params.extend(extra.iter().cloned());
        let case = format!("{action} with a provider name one past the published maximum");
        let (status, body) = call(&router, action, &borrowed(&params)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            VALUE_REFUSAL_CODE,
            "case {case:?}: expected {VALUE_REFUSAL_CODE:?}, got {:?}: {body}",
            error_code(&body)
        );
        assert_eq!(
            element(&body, "Message"),
            UNPARSEABLE_ARN,
            "case {case:?}: expected the parser's own sentence, got {body}"
        );
        assert!(
            !body.contains(&"n".repeat(129)),
            "case {case:?}: the parser's refusal must quote nothing of the value, got {body}"
        );

        // The same call at the published maximum reaches the lookup: the account holds no
        // such provider, which is the DIFFERENT answer the entity-absent error carries.
        let mut params = vec![param("SAMLProviderArn", &at_the_maximum)];
        params.extend(extra.iter().cloned());
        let case = format!("{action} with a provider name at the published maximum");
        let (status, body) = call(&router, action, &borrowed(&params)).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "NoSuchEntity",
            "case {case:?}: expected NoSuchEntity, got {:?}: {body}",
            error_code(&body)
        );
        // The DELETE words that absence as the provider itself not being found, where the
        // reads and the tag writes word it as the metadata manifest not being found.
        let expected = if action == "DeleteSAMLProvider" {
            format!("Provider with ARN {at_the_maximum} could not be found")
        } else {
            format!("Manifest not found for arn {at_the_maximum}")
        };
        assert_eq!(
            element(&body, "Message"),
            expected,
            "case {case:?}: expected {expected:?}, got {body}"
        );
    }
}

/// RULE: the ARN a policy listing is addressed by is read the same way — an identifier past
/// the length IAM publishes for the identity it names cannot be parsed, the SERVICE it names
/// is decided before the resource type, and only an ARN that reads reaches the lookup.
#[tokio::test]
async fn an_identity_arn_is_read_stage_by_stage_before_the_lookup() {
    let router = router();
    let account = account_id();
    // The published name lengths differ by identity kind: `userNameType` 1..64,
    // `roleNameType` 1..64, `groupNameType` 1..128 (`smithy_query(query="shape",
    // shape="userNameType,roleNameType,groupNameType")`), so each row is one past its own.
    let rows: Vec<(&str, String, &str, String)> = vec![
        (
            "a user name one past the published maximum",
            format!("arn:aws:iam::{account}:user/{}", "u".repeat(65)),
            VALUE_REFUSAL_CODE,
            UNPARSEABLE_ARN.to_string(),
        ),
        (
            "a role name one past the published maximum",
            format!("arn:aws:iam::{account}:role/{}", "r".repeat(65)),
            VALUE_REFUSAL_CODE,
            UNPARSEABLE_ARN.to_string(),
        ),
        (
            "a group name one past the published maximum",
            format!("arn:aws:iam::{account}:group/{}", "g".repeat(129)),
            VALUE_REFUSAL_CODE,
            UNPARSEABLE_ARN.to_string(),
        ),
        (
            "a resource of another service",
            "arn:aws:s3:::a-bucket-named-here".to_string(),
            VALUE_REFUSAL_CODE,
            WRONG_SERVICE_IN_ARN.to_string(),
        ),
        (
            "another service's ARN carrying an over-long resource name",
            format!("arn:aws:sqs:us-east-1:{account}:{}", "q".repeat(200)),
            VALUE_REFUSAL_CODE,
            WRONG_SERVICE_IN_ARN.to_string(),
        ),
        (
            "an IAM resource type this listing cannot act on",
            format!("arn:aws:iam::{account}:instance-profile/Build"),
            MODELLED_INPUT_CODE,
            format!("Invalid Entity Arn: arn:aws:iam::{account}:instance-profile/Build is not supported."),
        ),
    ];

    for (case, arn, expected_code, expected_message) in rows {
        let params = vec![
            param("Arn", &arn),
            param("ServiceNamespaces.member.1", "s3"),
        ];
        let (status, body) = call(
            &router,
            "ListPoliciesGrantingServiceAccess",
            &borrowed(&params),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            expected_code,
            "case {case:?}: expected {expected_code:?}, got {:?}: {body}",
            error_code(&body)
        );
        assert_eq!(
            element(&body, "Message"),
            expected_message,
            "case {case:?}: expected {expected_message:?}, got {body}"
        );
    }

    // A user name AT the published maximum reads as an identity, so it reaches the lookup and
    // is answered as the absence it is.
    let at_the_maximum = format!("arn:aws:iam::{account}:user/{}", "u".repeat(64));
    let params = vec![
        param("Arn", &at_the_maximum),
        param("ServiceNamespaces.member.1", "s3"),
    ];
    let (status, body) = call(
        &router,
        "ListPoliciesGrantingServiceAccess",
        &borrowed(&params),
    )
    .await;
    assert_eq!(
        status, 404,
        "a name at the published maximum must reach the lookup, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        "NoSuchEntity",
        "a name at the published maximum must be answered as an absence, got {body}"
    );
}

/// RULE: a `Locale` the service does not serve is refused before the entity the request
/// addresses is resolved — the fault is in the argument, so the caller is not told the entity
/// is missing — while a locale it does serve lets the read reach that resolution.
#[tokio::test]
async fn an_unsupported_locale_is_refused_before_the_entity_is_resolved() {
    let router = router();
    // An identifier `delegationRequestIdType` admits, under which the account holds nothing:
    // whichever stage answers, no delegation request is there to be found.
    let entity_arn = state::delegation_request_arn("never-created-0001");

    // `localeType` is length 2..12, so every row is inside the bound and what decides it is
    // the language the tag names.
    let unserved = [
        ("a language the console publishes nothing for", "xx"),
        ("another unpublished language with a region", "zz-ZZ"),
        ("a word that is no language tag", "english"),
        ("a published language refined past its region", "zh-Hant-TW"),
        ("a published language with a region of another shape", "en-USA"),
        ("the longest value the member admits", "aaaaaaaaaaaa"),
    ];
    for (case, locale) in unserved {
        let params = vec![param("EntityArn", &entity_arn), param("Locale", locale)];
        let (status, body) = call(&router, "GetHumanReadableSummary", &borrowed(&params)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            VALUE_REFUSAL_CODE,
            "case {case:?}: expected {VALUE_REFUSAL_CODE:?}, got {:?}: {body}",
            error_code(&body)
        );
        assert_eq!(
            element(&body, "Message"),
            LOCALE_NOT_SUPPORTED,
            "case {case:?}: expected the locale sentence, got {body}"
        );
    }

    // A locale the console publishes — a language on its own, one with the region it is
    // written for, and one spelled in another case — lets the read reach the resolution of
    // the entity, which answers the absence instead.
    for locale in ["en", "pt-BR", "fr-ca"] {
        let params = vec![param("EntityArn", &entity_arn), param("Locale", locale)];
        let (status, body) = call(&router, "GetHumanReadableSummary", &borrowed(&params)).await;
        assert_eq!(
            status, 404,
            "case {locale:?}: a served locale must reach the lookup, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "NoSuchEntity",
            "case {locale:?}: expected NoSuchEntity, got {:?}: {body}",
            error_code(&body)
        );
        assert_eq!(
            element(&body, "Message"),
            "DelegationRequest not found: never-created-0001",
            "case {locale:?}: expected the missing-entity sentence, got {body}"
        );
    }
}

/// RULE: a `PermissionsBoundary` is refused under the class of the READING that rejected it —
/// a value IAM's ARN parser cannot read at all is the generic input refusal, while an ARN
/// that reads and names another service or another resource type reached IAM's own reading of
/// the member and is the operation's own modelled client-input error.
#[tokio::test]
async fn a_boundary_is_refused_under_the_class_of_the_reading_that_rejected_it() {
    let router = router();
    let account = account_id();
    // Rows: the value, the code its reading is answered under, and the sentence — which is
    // this member's own, naming the value, whichever reading rejected it.
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "an ARN naming no resource type at all",
            "arn:aws:iam::aws:pol".to_string(),
            MODELLED_INPUT_CODE,
        ),
        (
            "an ARN of another service",
            "arn:aws:s3:::a-bucket-named-here".to_string(),
            MODELLED_INPUT_CODE,
        ),
        (
            "an ARN of another IAM resource type",
            format!("arn:aws:iam::{account}:user/not-a-policy"),
            MODELLED_INPUT_CODE,
        ),
        (
            "a value that is no ARN at all",
            "not-an-arn-but-long-enough-to-pass".to_string(),
            VALUE_REFUSAL_CODE,
        ),
        (
            "a policy name past the length IAM publishes for one",
            format!("arn:aws:iam::{account}:policy/{}", "p".repeat(129)),
            VALUE_REFUSAL_CODE,
        ),
    ];

    for (case, boundary, expected_code) in rows {
        // Both creates that carry a boundary, and both puts that set one, read the member the
        // same way.
        let calls: Vec<(&str, Vec<(String, String)>)> = vec![
            (
                "CreateRole",
                vec![
                    param("RoleName", "bounded-role"),
                    param("AssumeRolePolicyDocument", TRUST_POLICY),
                    param("PermissionsBoundary", &boundary),
                ],
            ),
            (
                "CreateUser",
                vec![
                    param("UserName", "bounded-user"),
                    param("PermissionsBoundary", &boundary),
                ],
            ),
            (
                "PutRolePermissionsBoundary",
                vec![
                    param("RoleName", "bounded-role"),
                    param("PermissionsBoundary", &boundary),
                ],
            ),
            (
                "PutUserPermissionsBoundary",
                vec![
                    param("UserName", "bounded-user"),
                    param("PermissionsBoundary", &boundary),
                ],
            ),
        ];
        for (action, params) in calls {
            let case = format!("{action} with {case}");
            let (status, body) = call(&router, action, &borrowed(&params)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status}: {body}"
            );
            assert_eq!(
                error_code(&body),
                expected_code,
                "case {case:?}: expected {expected_code:?}, got {:?}: {body}",
                error_code(&body)
            );
            let expected_message = if expected_code == VALUE_REFUSAL_CODE
                && boundary.starts_with("arn:")
            {
                // The parser read an ARN and could not read the identifier it carries, which
                // is its own refusal and quotes nothing of the value.
                UNPARSEABLE_ARN.to_string()
            } else {
                // Every other reading of this member's family NAMES the value.
                format!("ARN {boundary} is not valid.")
            };
            assert_eq!(
                element(&body, "Message"),
                expected_message,
                "case {case:?}: expected {expected_message:?}, got {body}"
            );
        }
    }
}
