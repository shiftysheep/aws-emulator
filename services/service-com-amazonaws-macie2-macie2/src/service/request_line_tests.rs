// SPDX-License-Identifier: CC0-1.0

//! What this service does with a value a request binds to its REQUEST LINE,
//! end to end through the production router.
//!
//! The rule under test: a value bound to the request line — an `@httpLabel`
//! path segment, an `@httpQuery` parameter — is read against the form its own
//! documentation states BEFORE any handler consults this account's Macie state,
//! and a value outside that form is refused 400 naming the member and quoting
//! what the request sent. Whether Macie is enabled makes no difference to such a
//! request: it was never a request this service could act on, so every case
//! below runs against an emulator with no session and against one where Macie is
//! enabled, and both must answer the same refusal.
//!
//! WHICH class the refusal carries belongs to the OPERATION that answers it: a
//! value the member's documented type admits no reading of is refused with the
//! reading layer's `SerializationException`, sentence in the capitalised
//! `Message`, where the protocol layer converts the member (`ListMembers`), and
//! with the modelled `ValidationException` this service words a request's syntax
//! error in, clause in the lowercase `message`, where the operation reads the
//! member itself (`DeleteAllowList`) and wherever a value WAS read and then
//! broke a rule its documentation states.
//!
//! Its companion rule, which is what makes the ordering observable: the
//! DOCUMENTED value of each of those members clears validation, so the same call
//! spelled legally is refused for some other reason (no Macie session) or
//! served.

use super::test_emulator::{call, emulator, enable, encoded, error_code, error_message};

/// The region every case signs for.
const REGION: &str = "us-west-2";

/// How the service refuses a call made before anything enabled Macie in the
/// region it addresses. Written out here rather than read from the crate, so
/// this expectation can fail.
const NOT_ENABLED_MESSAGE: &str = "Macie is not enabled";

/// The modelled error a value that WAS read and then broke a rule earns
/// (`@httpError(400)`).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The error type the layer that READS a request into an operation's input
/// refuses a value it could not read with. Not a shape this service's model
/// declares: the value never became a value, so no rule about values was broken.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The modelled error a call made without a Macie session earns
/// (`@httpError(403)`).
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";

/// One call, as a case makes it.
struct Call {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: &'static str,
}

/// An edit body carrying the members `UpdateAllowList` requires, so what the
/// request is refused for is the id in its path rather than its body.
const EDIT_BODY: &str = r#"{"name":"edited","criteria":{"regex":"[0-9]+"}}"#;

/// The grammar of an allow list's id, as a clause quotes the expression
/// (`GetAllowListResponse$id` is `^[a-z0-9]{22}$`).
const ALLOW_LIST_ID_PATTERN: &str = "[a-z0-9]{22}";

/// The requirements an account id has to satisfy, in the order a clause states
/// them: twelve characters at most, twelve at least, and digits.
const ACCOUNT_ID_REQUIREMENTS: &str = "Member must have length less than or equal to 12, \
                                       Member must have length greater than or equal to 12, \
                                       Member must satisfy regular expression pattern: [0-9]*";

/// The requirement one account id has to satisfy, as a clause quotes the
/// expression: twelve decimal digits.
const ACCOUNT_ID_PATTERN: &str = "[0-9]{12}";

/// An account id, spelled legally: twelve decimal digits.
const AN_ACCOUNT_ID: &str = "111122223333";

/// The clause a value outside a member's documented pattern earns, as AWS words
/// one: the envelope, the value as sent, the member it sat at, and the
/// expression it had to satisfy. Written out here rather than read from the
/// crate.
fn pattern_clause(value: &str, member: &str, pattern: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {pattern}"
    )
}

/// The clause a number above a member's documented ceiling earns.
fn ceiling_clause(value: &str, member: &str, ceiling: usize) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: Member must have value less than or equal to {ceiling}"
    )
}

/// The clause a list whose ENTRIES break their constraints earns: stated at the
/// list's own member, quoting the list as sent, with the whole set of
/// requirements an entry has to satisfy nested inside it.
fn entry_clause(rendered_list: &str, member: &str, requirements: &str) -> String {
    format!(
        "1 validation error detected: Value '{rendered_list}' at '{member}' failed to satisfy \
         constraint: Member must satisfy constraint: [{requirements}]"
    )
}

/// The sentence a query value that could not be read as the Boolean its member
/// documents earns.
fn unconvertible_boolean(value: &str) -> String {
    format!("'{value}' can not be converted to Boolean")
}

/// Whether `message` is a refusal of the FORM of a request-line value: the
/// envelope a clause about a member's constraint is stated in, or the sentence a
/// value that could not be read as its documented type earns. Written out here
/// rather than read from the crate, so a case can tell such a refusal from one
/// about the STATE the value names.
fn is_a_form_refusal(message: &str) -> bool {
    message.contains("failed to satisfy constraint")
        || message.contains("can not be converted to")
}

/// The refusal a case expects: which layer answered, and the sentence it states.
enum Expected {
    /// A value the operation reads itself: the modelled `ValidationException`,
    /// whose sentence travels in the lowercase `message` — a value that WAS read
    /// and then broke a rule its documentation states, and a value the operation
    /// could not read as its documented type at all.
    Constraint(String),
    /// A value the type its member documents admits no reading of: the reading
    /// layer's `SerializationException`, whose sentence travels in the
    /// capitalised `Message`.
    Unreadable(String),
}

impl Expected {
    /// The error code the class is answered under.
    fn code(&self) -> &'static str {
        match self {
            Self::Constraint(_) => VALIDATION_EXCEPTION,
            Self::Unreadable(_) => SERIALIZATION_EXCEPTION,
        }
    }

    /// The sentence the refusal states.
    fn sentence(&self) -> &str {
        match self {
            Self::Constraint(sentence) | Self::Unreadable(sentence) => sentence,
        }
    }

    /// That sentence as the response carries it: the member a refusal of this
    /// class words itself in, and nothing under the other one.
    fn stated(&self, reply: &serde_json::Value) -> String {
        match self {
            Self::Constraint(_) => reply["message"].as_str().unwrap_or_default().to_string(),
            Self::Unreadable(_) => reply["Message"].as_str().unwrap_or_default().to_string(),
        }
    }
}

/// Every malformed request-line value, with the refusal it earns.
///
/// The rows span what the rule generalises over: the KIND of binding (a path
/// label and a query parameter), the KIND of form (a pattern, a Boolean's two
/// words, a numeric ceiling, a per-entry constraint on a list), the operations
/// each member is bound to, and — for every form — several spellings of a value
/// outside it, including spellings the issue did not cite.
fn malformed() -> Vec<(Call, Expected)> {
    // The ids are 22 characters with one uppercase letter, 22 lowercase with a
    // character an id may not carry, and lengths either side of 22 — each
    // outside the grammar for a different reason.
    let bad_ids = [
        "ABCDEFGHIJ0123456789ZZ",
        "zyxwvutsrq9876543210aA",
        "zyxwvutsrq-876543210aa",
        "zyxwvutsrq9876543210a",
        "zyxwvutsrq9876543210aaa",
        "nosuchlist",
    ];
    let mut rows: Vec<(Call, Expected)> = Vec::new();
    for id in bad_ids {
        let clause = pattern_clause(id, "id", ALLOW_LIST_ID_PATTERN);
        rows.push((
            Call {
                case: "GetAllowList with an id outside the grammar",
                method: "GET",
                uri: format!("/allow-lists/{id}"),
                body: "",
            },
            Expected::Constraint(clause.clone()),
        ));
        rows.push((
            Call {
                case: "DeleteAllowList with an id outside the grammar",
                method: "DELETE",
                uri: format!("/allow-lists/{id}"),
                body: "",
            },
            Expected::Constraint(clause.clone()),
        ));
        rows.push((
            Call {
                case: "UpdateAllowList with an id outside the grammar",
                method: "PUT",
                uri: format!("/allow-lists/{id}"),
                body: EDIT_BODY,
            },
            Expected::Constraint(clause),
        ));
    }

    // An id addressing ONE member account that is not an account id: too few
    // digits, too many, a stray letter at either end, a hyphenated id, a word,
    // and twelve digits that are not ASCII digits — each outside the form for a
    // different reason, at each operation that binds such an id to its path.
    let bad_account_ids = [
        "12345678901",
        "12345678901a",
        "1234567890",
        "1111222233334",
        "x11112222333",
        "1111-2222-333",
        "not-an-account",
        "\u{ff11}\u{ff11}\u{ff11}\u{ff11}\u{ff12}\u{ff12}\u{ff12}\u{ff12}\u{ff13}\u{ff13}\u{ff13}\u{ff13}",
    ];
    for id in bad_account_ids {
        // AWS reports the clause at the account id the label holds rather than
        // at the model's own member name for it.
        let clause = pattern_clause(id, "accountId", ACCOUNT_ID_PATTERN);
        for (case, method, uri) in [
            (
                "GetMember with an id that is not an account id",
                "GET",
                format!("/members/{}", encoded(id)),
            ),
            (
                "DeleteMember with an id that is not an account id",
                "DELETE",
                format!("/members/{}", encoded(id)),
            ),
            (
                "DisassociateMember with an id that is not an account id",
                "POST",
                format!("/members/disassociate/{}", encoded(id)),
            ),
        ] {
            rows.push((
                Call {
                    case,
                    method,
                    uri,
                    body: "",
                },
                Expected::Constraint(clause.clone()),
            ));
        }
    }

    // A value that is neither of a Boolean's two words, at each member
    // documented as one. The class is the operation's own: `DeleteAllowList`
    // reads the member itself and refuses it as a syntax error in the request,
    // `ListMembers` has it converted by the layer that reads a request.
    for asked in ["sometimes", "1", "yes", "0", "maybe"] {
        rows.push((
            Call {
                case: "DeleteAllowList with a non-Boolean ignoreJobChecks",
                method: "DELETE",
                uri: format!("/allow-lists/zyxwvutsrq9876543210aa?ignoreJobChecks={asked}"),
                body: "",
            },
            Expected::Constraint(unconvertible_boolean(asked)),
        ));
        rows.push((
            Call {
                case: "ListMembers with a non-Boolean onlyAssociated",
                method: "GET",
                uri: format!("/members?onlyAssociated={asked}"),
                body: "",
            },
            Expected::Unreadable(unconvertible_boolean(asked)),
        ));
    }

    // A page size past the ceiling `ListAllowLists` documents (10): one past it,
    // and every larger size the shared `MaxResults` range still admits.
    for asked in [11, 12, 24, 25] {
        rows.push((
            Call {
                case: "ListAllowLists with a page size past its ceiling",
                method: "GET",
                uri: format!("/allow-lists?maxResults={asked}"),
                body: "",
            },
            Expected::Constraint(ceiling_clause(&asked.to_string(), "maxResults", 10)),
        ));
    }

    // An `accountIds` entry that is not twelve digits: a stray character, too
    // few digits, too many, and a well-formed entry beside a malformed one — the
    // clause is about the member, so it quotes the whole list as sent.
    for (rendered, query) in [
        ("[11112222333x]", "accountIds=11112222333x"),
        ("[11112222333]", "accountIds=11112222333"),
        ("[1111222233334]", "accountIds=1111222233334"),
        ("[1111-2222-333]", "accountIds=1111-2222-333"),
        (
            "[111122223333, x11112222333]",
            "accountIds=111122223333&accountIds=x11112222333",
        ),
    ] {
        rows.push((
            Call {
                case: "ListAutomatedDiscoveryAccounts with an entry that is not an account id",
                method: "GET",
                uri: format!("/automated-discovery/accounts?{query}"),
                body: "",
            },
            Expected::Constraint(entry_clause(
                rendered,
                "accountIds",
                ACCOUNT_ID_REQUIREMENTS,
            )),
        ));
    }

    rows
}

/// The documented value of each of those members, spelled legally: the same
/// calls, which validation has nothing to say about.
fn well_formed() -> Vec<Call> {
    let mut rows: Vec<Call> = vec![
        Call {
            case: "GetAllowList with a well-formed id",
            method: "GET",
            uri: "/allow-lists/zyxwvutsrq9876543210aa".to_string(),
            body: "",
        },
        Call {
            case: "UpdateAllowList with a well-formed id",
            method: "PUT",
            uri: "/allow-lists/zyxwvutsrq9876543210aa".to_string(),
            body: EDIT_BODY,
        },
        Call {
            case: "ListAllowLists at the documented ceiling",
            method: "GET",
            uri: "/allow-lists?maxResults=10".to_string(),
            body: "",
        },
        Call {
            case: "ListAllowLists at the documented floor",
            method: "GET",
            uri: "/allow-lists?maxResults=1".to_string(),
            body: "",
        },
        Call {
            case: "ListAutomatedDiscoveryAccounts naming an account id",
            method: "GET",
            uri: "/automated-discovery/accounts?accountIds=111122223333".to_string(),
            body: "",
        },
        Call {
            case: "GetMember with an account id",
            method: "GET",
            uri: format!("/members/{AN_ACCOUNT_ID}"),
            body: "",
        },
        Call {
            case: "DeleteMember with an account id",
            method: "DELETE",
            uri: format!("/members/{AN_ACCOUNT_ID}"),
            body: "",
        },
        Call {
            case: "DisassociateMember with an account id",
            method: "POST",
            uri: format!("/members/disassociate/{AN_ACCOUNT_ID}"),
            body: "",
        },
    ];
    // Both words of a Boolean, in the spellings a caller sends them in.
    for asked in ["true", "false", "TRUE", "False"] {
        rows.push(Call {
            case: "DeleteAllowList with a Boolean ignoreJobChecks",
            method: "DELETE",
            uri: format!("/allow-lists/zyxwvutsrq9876543210aa?ignoreJobChecks={asked}"),
            body: "",
        });
        rows.push(Call {
            case: "ListMembers with a Boolean onlyAssociated",
            method: "GET",
            uri: format!("/members?onlyAssociated={asked}"),
            body: "",
        });
    }
    rows
}

/// A malformed request-line value is refused 400, in the class of the layer that
/// refused it and with the sentence its member earns — whether or not Macie is
/// enabled in the region the request addresses, because the form of a value is
/// settled before anything about a session is consulted.
#[tokio::test]
async fn a_malformed_request_line_value_is_refused_whether_or_not_macie_is_enabled() {
    for enabled in [false, true] {
        let router = emulator();
        if enabled {
            enable(&router, REGION).await;
        }
        for (made, expected) in malformed() {
            let case = format!("{} with Macie enabled == {enabled}", made.case);
            let (status, reply) = call(&router, REGION, made.method, &made.uri, made.body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: {} {} must answer 400, got {status} with {reply:?}",
                made.method, made.uri
            );
            let code = expected.code();
            assert_eq!(
                error_code(&reply),
                code,
                "case {case:?}: {} {} expected {code}, got {reply:?}",
                made.method,
                made.uri
            );
            let sentence = expected.sentence();
            let stated = expected.stated(&reply);
            assert_eq!(
                stated, sentence,
                "case {case:?}: {} {} expected {sentence:?}, got {stated:?}",
                made.method, made.uri
            );
        }
    }
}

/// The documented value of each of those members clears the reading of the
/// request line: with no Macie session the same call is refused 403 for the
/// session instead, and with Macie enabled it is never refused for the FORM of
/// the value again — whatever the state of the resource it then names.
///
/// With Macie enabled the SENTENCE is what separates the two, not the error
/// class: an account this administrator holds no association for is refused in
/// the same modelled `ValidationException` as a malformed id, so a case that
/// asked only for another class would pass for a handler that never read the
/// form at all. Neither of the two sentences a form refusal states may appear.
#[tokio::test]
async fn the_documented_value_of_each_member_clears_validation() {
    let without_session = emulator();
    for made in well_formed() {
        let (status, reply) = call(
            &without_session,
            REGION,
            made.method,
            &made.uri,
            made.body,
        )
        .await;
        assert_eq!(
            status, 403,
            "case {:?}: {} {} must reach the session gate, got {status} with {reply:?}",
            made.case, made.method, made.uri
        );
        assert_eq!(
            error_code(&reply),
            ACCESS_DENIED_EXCEPTION,
            "case {:?}: {} {} expected {ACCESS_DENIED_EXCEPTION}, got {reply:?}",
            made.case,
            made.method,
            made.uri
        );
        assert_eq!(
            error_message(&reply),
            NOT_ENABLED_MESSAGE,
            "case {:?}: {} {} expected {NOT_ENABLED_MESSAGE:?}, got {:?}",
            made.case,
            made.method,
            made.uri,
            error_message(&reply)
        );
    }

    let enabled = emulator();
    enable(&enabled, REGION).await;
    for made in well_formed() {
        let (status, reply) = call(&enabled, REGION, made.method, &made.uri, made.body).await;
        // Once Macie is enabled the call is answered on the state the value
        // names — served, or refused for what that state is (an allow list no
        // one created, an account this administrator holds no association for).
        // What it is never again is a refusal of the value's own FORM, in
        // either of the two classes such a refusal carries, so neither sentence
        // those layers state may appear. It is the SENTENCE that separates them
        // here and not the class: an account this administrator holds no
        // association for is refused in the same modelled `ValidationException`
        // as a malformed id, so a case asking only for another class would pass
        // for a handler that never read the form at all.
        for stated in [
            error_message(&reply),
            reply["Message"].as_str().unwrap_or_default(),
        ] {
            assert!(
                !is_a_form_refusal(stated),
                "case {:?}: {} {} must clear the reading of its request line once Macie is \
                 enabled, got {status} with {reply:?}",
                made.case,
                made.method,
                made.uri
            );
        }
    }
}
