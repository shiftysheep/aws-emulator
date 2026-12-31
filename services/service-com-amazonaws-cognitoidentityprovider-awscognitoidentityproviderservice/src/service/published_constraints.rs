// SPDX-License-Identifier: CC0-1.0

//! What Amazon Cognito PUBLISHES for one member of one operation, where that is not the text
//! this model declares: the `@pattern` expression a refusal of that member quotes and the
//! member admits, and the value set an enumerated member's refusal lists.
//!
//! # The rule
//!
//! A constraint refusal of this API advertises the grammar the OPERATION's own validation
//! layer holds for the member it refused, which is not always the expression this model
//! declares for the shape that member targets. The SAME member name carries different
//! grammars on different operations — an app client id's refusal quotes the modelled
//! `[\w+]+` on the reads of a client, and the hyphen-admitting `[\w+-]+` on the
//! administrative sign-in and on the self-service password reset — so a row here is keyed by
//! the operation AND the member, never by either alone, and every member of every other
//! operation keeps the renderings [`super::pattern_as_stated`] applies to the modelled text.
//!
//! Two things follow from a published expression, and nothing else does:
//!
//! * a value OUTSIDE it is refused with the clause quoting it even where the modelled pattern
//!   admits that value ([`refused_by_the_published_expression`], and [`expression`] for the
//!   text quoted), so an attribute name carrying whitespace is refused for its form rather
//!   than carried to the handler;
//! * a value it ADMITS is served past the modelled pattern
//!   ([`published_expression_admits_the_submitted_value`], reached from
//!   [`super::served_despite`]) — a username carrying a space is answered by the user lookup
//!   that operation performs rather than refused as malformed, and a hyphen-bearing app client
//!   id by the client lookup — WHERE that operation is observed serving such a value
//!   ([`PublishedExpression::observed_serving_the_wider_class`]).
//!
//! The second does not follow from the first. An operation whose refusals quote a wider
//! expression than the model declares is not thereby observed ADMITTING a value the modelled
//! `@pattern` refuses. So a row carries the two facts separately: the text a refusal of a value
//! outside the published expression quotes, and whether the publication also stands in for the
//! modelled check. Where it does not, the modelled `@pattern` decides the request and a value
//! the published expression admits earns the modelled text in its clause
//! ([`super::pattern_as_stated`]). The self-service password reset is one of those: a client id
//! the hyphen-admitting class it quotes admits and the modelled `@pattern` refuses is recorded
//! REFUSED by that reset, as an invalid parameter whose clause quotes the MODELLED text — so on
//! that operation the publication is the text a value outside it earns, and the modelled class
//! is still what decides the request.
//!
//! So the expression a clause advertises is always the one that refused the value.
//!
//! The ORDER a member's clauses are stated in follows from neither: it is keyed by the
//! operation and the member together in its own table ([`super::clause_order`]), so a row here
//! neither lifts a member's expression clause nor holds it back.
//!
//! Those are the two halves [`super::satisfies_the_published_expression`] and
//! [`super::refused_by_the_published_expression`] apply to the publications keyed by the
//! MEMBER and by the DECLARED TEXT, under the one rule; this module is the same rule for the
//! publications that are one OPERATION's, which neither of those keys can express — the same
//! member name carries the modelled grammar on every other operation. A row whose expression
//! a shape-keyed publication states as well is here for the CHECK, which that keying cannot
//! drive at this position: a value no modelled rule broke carries no violation, so the
//! declared text that table is keyed by is not among the facts a request offers, and this
//! file's own test pins the two publications of one member to the same text so they cannot
//! drift apart.
//!
//! An enumerated member's published value SET is listed by a refusal
//! ([`ENUM_VALUE_SETS_PUBLISHED`]) and decides nothing else: which values a member admits is
//! the enum that member targets, so a value this model does not declare is still refused —
//! the same split `service_common::validation_message::stated_enum_value_set` draws.
//!
//! The CHECK the model declares still stands everywhere else: a member with no row here is
//! held to its modelled `@pattern` exactly as before, the clause each other member earns is
//! untouched, and every declared length, range and enumerated set still refuses exactly what
//! it refused before — a published expression replaces the modelled one for its own member of
//! its own operation and nothing besides.

use ::std::sync::LazyLock;

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::regex::Regex;
use ::service_common::validation::{submitted_request_leaves, SubmittedEcho, MAX_VIOLATIONS};
use ::service_common::validation_message::StatedEnumValueSets;
use ::smithy_server_runtime::{Operation, ServerHttpProtocol};

/// The character class Amazon Cognito publishes, and admits, in the USERNAME an
/// administrative call names its user by: this model's letter, mark, symbol, number and
/// punctuation classes for `UsernameType` plus six WHITESPACE code points — tab, newline and
/// carriage return as the escapes the source spells them with, then a space, a no-break space
/// as the character itself, and an ideographic space as an escape again, which is how the
/// recorded clause quotes the source.
///
/// Both halves are recorded on the administrative delete: a username carrying a SPACE is
/// admitted past validation and answered by the user lookup, and the refusal of an empty
/// username quotes this expression rather than the modelled
/// `^[\p{L}\p{M}\p{S}\p{N}\p{P}]+$` (`smithy_query(query="shape",shape="UsernameType")`).
const USERNAME_CLASS_PUBLISHED: &str = concat!(
    r"[\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r ",
    "\u{a0}",
    r"\u3000]+"
);

/// The character class Amazon Cognito publishes, and holds a member to, for an ATTRIBUTE
/// NAME: the letter, mark, symbol, number and punctuation classes alone, without the tab,
/// newline, carriage return and space `AttributeNameType` declares
/// (`smithy_query(query="shape",shape="AttributeNameType")`).
///
/// Recorded on the two operations below, both ways: their clauses quote this narrower class,
/// and an attribute name carrying a space or a tab — which the modelled expression admits — is
/// refused by them for its FORM rather than carried through to the handler.
const ATTRIBUTE_NAME_CLASS_PUBLISHED: &str = r"[\p{L}\p{M}\p{S}\p{N}\p{P}]+";

/// The character class Amazon Cognito publishes, and admits, in the APP CLIENT ID of the
/// operations below: the word characters and the plus sign `ClientIdType` declares
/// (`smithy_query(query="shape",shape="ClientIdType")`) and the HYPHEN beside them.
///
/// Recorded on those operations: the administrative sign-in's refusal of an empty client id
/// quotes this class and the self-service password reset's refusal of a value carrying a full
/// stop quotes it too, and the operations that resolve an app client of a named pool are
/// recorded answering a HYPHEN-bearing client id with that lookup rather than refusing it as
/// malformed. The reset is NOT among those: it is recorded refusing a hyphen-bearing client id
/// as an invalid parameter, with the clause quoting the modelled class, so for that operation
/// this is the text a value outside it earns and nothing more. The operations that hold the
/// member to the modelled class throughout have no row, and a read of one app client is among
/// those: it refuses a client id outside the modelled class quoting `[\w+]+`.
const CLIENT_ID_CLASS_PUBLISHED: &str = r"[\w+-]+";

/// The character class Amazon Cognito publishes, and holds a member to, in the NAME an app
/// client is created under: the word, whitespace and punctuation characters `ClientNameType`
/// declares (`smithy_query(query="shape",shape="ClientNameType")`) and the PARENTHESES beside
/// them.
///
/// Recorded on the app-client create, whose refusal of a name outside the class quotes this
/// expression rather than the modelled `^[\w\s+=,.@-]+$` — so a parenthesis is a character that
/// create admits in a client's name. Every other operation carrying a `ClientName` has no row
/// and keeps the modelled class.
const CLIENT_NAME_CLASS_PUBLISHED: &str = r"[\w\s+=,.@()-]+";

/// One member of one operation whose grammar this API publishes itself.
#[derive(Debug)]
struct PublishedExpression {
    /// The operation, as the model names it and the routing table keys it.
    operation: &'static str,
    /// The member, as a validation path's last segment spells it (lowerCamel) — so a member
    /// nested in a list element is matched by the member it is, whatever position the element
    /// sat at.
    member: &'static str,
    /// The expression a clause about it quotes, and the whole-value grammar that member is
    /// held to on this operation.
    expression: &'static str,
    /// Whether this operation is OBSERVED serving a value this expression admits and the
    /// modelled `@pattern` refuses — which is what makes the publication stand in for that
    /// pattern as the grammar the operation holds the member to
    /// ([`published_expression_admits_the_submitted_value`]).
    ///
    /// `false` where the operation is observed REFUSING such a value: the publication is then
    /// the text a refusal of a value outside it quotes, and nothing more — the modelled pattern
    /// still decides the request, ahead of any lookup, and states its own text in the clause.
    /// A row says `true` only on that observation, never by default.
    observed_serving_the_wider_class: bool,
    /// Whether the model marks that member `@sensitive`, so a clause about it states NO
    /// value.
    ///
    ///
    /// The validating walk says so on each violation it records itself
    /// ([`super::withholds_the_submitted_value`]); a clause this file adds for a value only
    /// the published expression refuses ([`refused_by_the_published_expression`]) has no such
    /// violation to read it from, so the fact is held here and checked against the model by
    /// this file's own test.
    value_withheld: bool,
}

/// Every member of every operation this API publishes a grammar of its own for, with the
/// recorded refusal each row comes from.
///
/// Keyed by the operation and the member together (see the module docs). A member absent
/// from this table — the same member on another operation included — keeps the modelled
/// text under the renderings [`super::pattern_as_stated`] applies.
const PATTERN_PUBLISHED_BY_OPERATION: &[PublishedExpression] = &[
    // The administrative delete, whose recorded refusal of an empty username quotes the
    // whitespace-admitting class, and which serves a username carrying a space through to its
    // user lookup.
    PublishedExpression {
        operation: "AdminDeleteUser",
        member: "username",
        expression: USERNAME_CLASS_PUBLISHED,
        observed_serving_the_wider_class: true,
        value_withheld: true,
    },
    // The administrative deactivation of a user profile, recorded answering a username
    // outside the MODELLED class with the user lookup it performs — `UserNotFoundException`
    // and the sentence that reports no user was found — rather than refusing it for its form.
    PublishedExpression {
        operation: "AdminDisableUser",
        member: "username",
        expression: USERNAME_CLASS_PUBLISHED,
        observed_serving_the_wider_class: true,
        value_withheld: true,
    },
    // The administrative write of a user's MFA options, whose recorded refusals quote the
    // narrow class for an empty `MFAOptions` attribute name and refuse one carrying a space
    // for its form.
    PublishedExpression {
        operation: "AdminSetUserSettings",
        member: "attributeName",
        expression: ATTRIBUTE_NAME_CLASS_PUBLISHED,
        observed_serving_the_wider_class: true,
        value_withheld: false,
    },
    // The self-service request for an attribute's verification code, whose recorded refusals
    // quote the same narrow class for an attribute name carrying a vertical tab and for one
    // carrying a tab, which the modelled expression admits.
    PublishedExpression {
        operation: "GetUserAttributeVerificationCode",
        member: "attributeName",
        expression: ATTRIBUTE_NAME_CLASS_PUBLISHED,
        observed_serving_the_wider_class: true,
        value_withheld: false,
    },
    // The administrative sign-in, whose recorded refusal of an empty client id quotes the
    // hyphen-admitting class.
    PublishedExpression {
        operation: "AdminInitiateAuth",
        member: "clientId",
        expression: CLIENT_ID_CLASS_PUBLISHED,
        observed_serving_the_wider_class: true,
        value_withheld: true,
    },
    // The self-service password reset, whose recorded refusal of a client id carrying a full
    // stop quotes the hyphen-admitting class — while a client id carrying a HYPHEN, which that
    // class admits and the modelled one refuses, is recorded refused by this same operation with
    // the clause quoting the MODELLED class. So the publication is the text alone here: the
    // modelled expression is the grammar this reset holds the member to, ahead of any lookup.
    PublishedExpression {
        operation: "ForgotPassword",
        member: "clientId",
        expression: CLIENT_ID_CLASS_PUBLISHED,
        observed_serving_the_wider_class: false,
        value_withheld: true,
    },
    // The operations that resolve an app client of a NAMED pool and are recorded answering a
    // hyphen-bearing client id with that lookup: the update and the delete of an app client,
    // the branding create and the branding read that address one, and the two operations that
    // work on an app client's secrets.
    PublishedExpression {
        operation: "UpdateUserPoolClient",
        member: "clientId",
        expression: CLIENT_ID_CLASS_PUBLISHED,
        observed_serving_the_wider_class: true,
        value_withheld: true,
    },
    PublishedExpression {
        operation: "DeleteUserPoolClient",
        member: "clientId",
        expression: CLIENT_ID_CLASS_PUBLISHED,
        observed_serving_the_wider_class: true,
        value_withheld: true,
    },
    // The branding create, whose `ClientId` this model targets at the OPTIONAL app client id
    // — the one a style created for no app client carries — which the model leaves unmarked,
    // so the mark this row records is the one that member has: none.
    PublishedExpression {
        operation: "CreateManagedLoginBranding",
        member: "clientId",
        expression: CLIENT_ID_CLASS_PUBLISHED,
        observed_serving_the_wider_class: true,
        value_withheld: false,
    },
    PublishedExpression {
        operation: "DescribeManagedLoginBrandingByClient",
        member: "clientId",
        expression: CLIENT_ID_CLASS_PUBLISHED,
        observed_serving_the_wider_class: true,
        value_withheld: true,
    },
    PublishedExpression {
        operation: "ListUserPoolClientSecrets",
        member: "clientId",
        expression: CLIENT_ID_CLASS_PUBLISHED,
        observed_serving_the_wider_class: true,
        value_withheld: true,
    },
    PublishedExpression {
        operation: "DeleteUserPoolClientSecret",
        member: "clientId",
        expression: CLIENT_ID_CLASS_PUBLISHED,
        observed_serving_the_wider_class: true,
        value_withheld: true,
    },
    // The two operations that read and write an app client's hosted-UI branding, recorded
    // answering a hyphen-bearing client id with the app-client lookup each performs.
    PublishedExpression {
        operation: "GetUICustomization",
        member: "clientId",
        expression: CLIENT_ID_CLASS_PUBLISHED,
        observed_serving_the_wider_class: true,
        value_withheld: true,
    },
    PublishedExpression {
        operation: "SetUICustomization",
        member: "clientId",
        expression: CLIENT_ID_CLASS_PUBLISHED,
        observed_serving_the_wider_class: true,
        value_withheld: true,
    },
    // The app-client create, whose recorded refusal of a name outside the class quotes the
    // parenthesis-admitting one. The model leaves `ClientName` unmarked, so a clause about it
    // states the name the request carried.
    PublishedExpression {
        operation: "CreateUserPoolClient",
        member: "clientName",
        expression: CLIENT_NAME_CLASS_PUBLISHED,
        observed_serving_the_wider_class: true,
        value_withheld: false,
    },
];

/// The whole-value matcher of each row's published expression, compiled once and indexed as
/// the table above is.
///
/// A published expression describes the WHOLE value, exactly as the modelled `@pattern` it
/// stands in for does, so it is anchored at both ends here while the clause quotes it with no
/// anchors at all.
///
/// Its SHORTHAND classes are compiled as the ASCII sets the engine Amazon Cognito validates
/// with means by them
/// ([`::service_common::unapplied_patterns::with_ascii_shorthand_classes`]), the same reading
/// every DECLARED expression of this endpoint is held to: a published expression is the grammar
/// an operation holds its member to, so a value outside the ASCII sets those escapes name is no
/// more admissible under one than under the other. The text a clause QUOTES is the row's own,
/// untouched.
static ADMITTED: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    PATTERN_PUBLISHED_BY_OPERATION
        .iter()
        .map(|published| {
            Regex::new(&format!(
                "^(?:{})$",
                ::service_common::unapplied_patterns::with_ascii_shorthand_classes(
                    published.expression
                )
            ))
            .expect("every published expression is one this crate's regex engine compiles")
        })
        .collect()
});

/// The values `ChallengeNameType` declares in this model
/// (`smithy_query(query="shape",shape="ChallengeNameType")`), which is the set a violation
/// carries and the set a challenge name is still admitted from.
///
/// The row below is found by matching this half as a SET, so a member targeting that enum is
/// stated alike wherever it is carried; this file's own test reads the model to check it is
/// still exactly what the model declares.
const CHALLENGE_NAMES_DECLARED: &[&str] = &[
    "SMS_MFA",
    "EMAIL_OTP",
    "SOFTWARE_TOKEN_MFA",
    "SELECT_MFA_TYPE",
    "MFA_SETUP",
    "PASSWORD_VERIFIER",
    "CUSTOM_CHALLENGE",
    "SELECT_CHALLENGE",
    "DEVICE_SRP_AUTH",
    "DEVICE_PASSWORD_VERIFIER",
    "ADMIN_NO_SRP_AUTH",
    "NEW_PASSWORD_REQUIRED",
    "SMS_OTP",
    "PASSWORD",
    "WEB_AUTHN",
    "PASSWORD_SRP",
];

/// The challenge names Amazon Cognito PUBLISHES: the declared ones above and the two newer
/// challenges the live service enumerates beside them — the magic link it mails and the
/// backup code it accepts in place of an MFA code.
///
/// Recorded on the administrative challenge response, whose refusal of a value that is no
/// challenge name at all lists eighteen names. The order a clause states them in is NOT this
/// one: it is computed from the values themselves, in the order the table holding them is
/// walked (`service_common::validation_message::in_hashed_enum_order`), so this list is the
/// SET and the two additions are written where the model's own declaration ends.
const CHALLENGE_NAMES_PUBLISHED: &[&str] = &[
    "SMS_MFA",
    "EMAIL_OTP",
    "SOFTWARE_TOKEN_MFA",
    "SELECT_MFA_TYPE",
    "MFA_SETUP",
    "PASSWORD_VERIFIER",
    "CUSTOM_CHALLENGE",
    "SELECT_CHALLENGE",
    "DEVICE_SRP_AUTH",
    "DEVICE_PASSWORD_VERIFIER",
    "ADMIN_NO_SRP_AUTH",
    "NEW_PASSWORD_REQUIRED",
    "SMS_OTP",
    "PASSWORD",
    "WEB_AUTHN",
    "PASSWORD_SRP",
    "EMAIL_MAGIC_LINK",
    "MFA_BACKUP_CODE",
];

/// The enumerated types whose admissible set a refusal of this endpoint lists as the SERVICE
/// publishes it rather than as this model declares it: the challenge names.
///
/// Every other enumerated type of this model has no row, so its clause lists the values the
/// violation carried — which are the model's — in the order this endpoint states a set in.
pub(super) const ENUM_VALUE_SETS_PUBLISHED: &StatedEnumValueSets<'static> =
    &[(CHALLENGE_NAMES_DECLARED, CHALLENGE_NAMES_PUBLISHED)];

/// The member a validation path names: its LAST segment, so a member at any depth is decided
/// by the member it is rather than by the position it sat at — the reading
/// [`super::pattern_as_stated`] applies to a path.
fn member_of(path: &str) -> &str {
    path.split('.').next_back().unwrap_or(path)
}

/// The row this endpoint publishes for `operation`'s member at `path`, and its position in
/// the table, or `None` for a member whose grammar is the model's.
fn published(operation: &str, path: &str) -> Option<(usize, &'static PublishedExpression)> {
    let member = member_of(path);
    PATTERN_PUBLISHED_BY_OPERATION
        .iter()
        .enumerate()
        .find(|(_, published)| published.operation == operation && published.member == member)
}

/// The expression a clause about `operation`'s member at `path` quotes, where this endpoint
/// publishes one of its own, for the value `submitted` the request carried there.
///
/// The expression a refusal advertises is always the rule that refused the value, so which of
/// the two texts a row states follows from `submitted`:
///
/// * a row that DECIDES the request states its expression on every clause about that member —
///   it is the grammar that operation holds the member to, and a value it admits is served
///   rather than refused, so no clause about such a value is ever stated;
/// * a row that publishes the TEXT ALONE states it for a value that expression refuses, which
///   is the violation this module raised; a value it admits was refused by the MODELLED
///   pattern, whose own text the clause then states ([`super::pattern_as_stated`]).
///
/// A value the renderers held back is quoted as the published text, which is the text every
/// clause about that member stated before any value could be read: the fail-safe direction.
pub(super) fn expression(
    operation: &str,
    path: &str,
    submitted: Option<&str>,
) -> Option<&'static str> {
    let (at, published) = published(operation, path)?;
    if !published.observed_serving_the_wider_class
        && submitted.is_some_and(|value| ADMITTED[at].is_match(value))
    {
        return None;
    }
    Some(published.expression)
}

/// Whether the expression this endpoint publishes for `operation`'s member at `path` admits
/// the WHOLE of `value`.
///
/// A member with no published expression admits what the model's own pattern admits, so this
/// answers `false` for one: the refusal stands.
pub(super) fn admits(operation: &str, path: &str, value: &str) -> bool {
    published(operation, path).is_some_and(|(at, _)| ADMITTED[at].is_match(value))
}

/// Whether this endpoint publishes an expression for `operation`'s member at `path` that is
/// the grammar deciding the REQUEST as well as the text a clause states — which it is where
/// that operation is observed serving a value only this expression admits
/// ([`PublishedExpression::observed_serving_the_wider_class`]).
fn decides_the_request(operation: &str, path: &str) -> bool {
    published(operation, path)
        .is_some_and(|(_, published)| published.observed_serving_the_wider_class)
}

/// Whether `violation` is a `@pattern` refusal of a value the expression this endpoint
/// PUBLISHES for that member of `operation` admits, on an operation that publication DECIDES
/// the request for — the one class of refusal this publication
/// serves rather than states.
///
/// The submitted value comes from the echo, the one bounded rendering of what the request
/// carried: the walk withholds the value of a member the model marks, and a username is one
/// of those, so the violation alone cannot answer this. A value the echo declined to render
/// is left refused, which is the fail-safe direction.
pub(super) fn published_expression_admits_the_submitted_value(
    operation: &str,
    violation: &Violation,
    echo: &SubmittedEcho,
) -> bool {
    if !matches!(violation.kind, ViolationKind::Pattern(_)) {
        return false;
    }
    let SubmittedEcho::Rendered(submitted) = echo else {
        return false;
    };
    decides_the_request(operation, &violation.path)
        && admits(operation, &violation.path, submitted)
}

/// Whether `operation` publishes a grammar for any member at all, which is what decides
/// whether the request has to be read for one.
fn publishes_a_grammar(operation: &str) -> bool {
    PATTERN_PUBLISHED_BY_OPERATION
        .iter()
        .any(|published| published.operation == operation)
}

/// The violations a request for `O` earns for a submitted value the expression this endpoint
/// publishes for that member of that operation REFUSES, where this model's own `@pattern` for
/// the member ADMITTED it.
///
/// The other direction of the same rule, and the sibling of
/// [`super::refused_by_the_published_expression`] for the publications that are one
/// operation's: the published expression is the grammar the operation holds that member to,
/// so a value outside it is refused for its form even where the modelled pattern admits that
/// value — an attribute name carrying whitespace is recorded refused that way, and the
/// modelled expression for that member admits whitespace.
///
/// The clause such a violation earns is the ordinary one: the member path the walk would have
/// reported, the same `@pattern` class of requirement, the published expression quoted in it
/// ([`expression`]) and the value stated unless the model marks the member. A value the
/// MODELLED expression refused too earns the same clause twice, and one refusal states a
/// clause once (`super::stated_report`), so no request is reported for more rules than it
/// broke.
///
/// Read from the REQUEST, because a value no rule broke reaches no violation: the leaves come
/// from the same deserializer and the same walk every other reading of this service's
/// requests uses, under the bounds that walk states, so a value it declined to render adds no
/// clause — the fail-safe direction. An operation publishing nothing reads nothing, and the
/// count is bounded by [`MAX_VIOLATIONS`], the ceiling the framework's own walk collects
/// under.
pub(super) fn refused_by_the_published_expression<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    if !publishes_a_grammar(O::NAME) {
        return Vec::new();
    }
    refused_leaves(O::NAME, submitted_request_leaves::<O>(protocol, req))
}

/// [`refused_by_the_published_expression`] over the leaves the request carried, which the
/// per-operation shim above reads: nothing here is about the input TYPE those leaves were
/// carried in, so one copy of this body serves every operation of this service instead of one
/// copy per operation.
fn refused_leaves(operation: &str, submitted: Vec<(String, String)>) -> Vec<Violation> {
    submitted
        .into_iter()
        .filter_map(|(path, submitted)| {
            let (at, published) = published(operation, &path)?;
            if ADMITTED[at].is_match(&submitted) {
                return None;
            }
            Some(Violation {
                path,
                kind: ViolationKind::Pattern(published.expression.to_string()),
                // The submitted text is carried whatever the member's mark, and the mark is
                // stated beside it: which of the two a CLAUSE states is the refusal seam's
                // to decide ([`super::withholds_the_submitted_value`], and
                // [`super::VALUE_STATED_DESPITE_THE_MARK`] for the one marked member whose
                // value this endpoint quotes anyway), exactly as it decides it for a
                // violation the walk itself recorded — which carries the submitted text in
                // its ECHO. Dropping the text here instead would both state a withheld
                // member's clause as though the request had submitted no text at all, and
                // leave a value the MODELLED pattern refused too reported twice, once with
                // the text and once without.
                value: Some(submitted),
                sensitive: published.value_withheld,
            })
        })
        .take(MAX_VIOLATIONS)
        .collect()
}

#[cfg(test)]
mod tests {
    //! Every row of the two tables above is checked against the MODEL that generated this
    //! crate, so a renamed operation, a renamed member or a rewritten expression fails here
    //! rather than leaving a stale row behind, and the whole-value matchers are checked
    //! against the grammars the rows publish.

    use super::{
        admits, expression, member_of, published_expression_admits_the_submitted_value, ADMITTED,
        CHALLENGE_NAMES_DECLARED, CHALLENGE_NAMES_PUBLISHED, PATTERN_PUBLISHED_BY_OPERATION,
    };
    use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
    use ::service_common::validation::SubmittedEcho;

    /// This service's Smithy model, as it ships beside this crate. Read at test time rather
    /// than embedded: it is megabytes of JSON that no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice.json"
    );

    /// The model's `shapes` object.
    fn shapes() -> serde_json::Map<String, serde_json::Value> {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes")
            .clone()
    }

    /// RULE: every row names an OPERATION this model declares and a MEMBER this model
    /// declares at a position whose target carries a `@pattern`, and publishes an expression
    /// that is neither the modelled text nor the modelled text without its anchors — so a
    /// row cannot name something this API has not got, or restate what the default
    /// rendering already states.
    #[test]
    fn every_published_expression_names_a_patterned_member_of_this_model() {
        let shapes = shapes();
        for published in PATTERN_PUBLISHED_BY_OPERATION {
            let operation = format!(
                "com.amazonaws.cognitoidentityprovider#{}",
                published.operation
            );
            assert_eq!(
                shapes.get(&operation).map(|shape| &shape["type"]),
                Some(&serde_json::json!("operation")),
                "case {:?}: the row names an operation this model declares",
                published.operation
            );

            // The patterns declared by the target of every structure member of this model
            // whose lowerCamel name is this row's member.
            let patterns: Vec<&str> = shapes
                .values()
                .filter(|shape| shape["type"] == "structure")
                .filter_map(|shape| shape["members"].as_object())
                .flat_map(|members| members.iter())
                .filter(|(name, _)| {
                    ::aws_smithy_schema_server::constraints::path::member(name) == published.member
                })
                .filter_map(|(_, declaration)| {
                    shapes
                        .get(declaration["target"].as_str()?)?
                        .get("traits")?
                        .get("smithy.api#pattern")?
                        .as_str()
                })
                .collect();
            assert!(
                !patterns.is_empty(),
                "case {:?} at {:?}: the row names a member this model declares with a declared \
                 @pattern; the model has no such patterned member",
                published.operation,
                published.member
            );
            for pattern in patterns {
                assert_ne!(
                    published.expression, pattern,
                    "case {:?} at {:?}: a row publishes an expression of its own, not the \
                     modelled text",
                    published.operation, published.member
                );
                let unanchored = ::service_common::validation::unanchored(pattern);
                assert_ne!(
                    published.expression, unanchored,
                    "case {:?} at {:?}: a row publishes an expression of its own, not the one \
                     the default rendering already states",
                    published.operation, published.member
                );
            }

            // Whether a clause about that member states its value is the model's own mark on
            // it: the mark on the member THIS OPERATION's input declares, or on the shape
            // that member targets. A member the input does not declare itself is reached
            // through a nested structure, and a violation carries only the member's name, so
            // for one of those the mark is read over EVERY member of this model spelled that
            // way and a name marked in one place and not in another is not withheld.
            let marked: Vec<bool> = shapes
                .values()
                .filter(|shape| shape["type"] == "structure")
                .filter_map(|shape| shape["members"].as_object())
                .flat_map(|members| members.iter())
                .filter(|(name, _)| {
                    ::aws_smithy_schema_server::constraints::path::member(name) == published.member
                })
                .map(|(_, declaration)| marks_the_value(&shapes, declaration))
                .collect();
            let on_this_input: Option<bool> = shapes
                .get(&operation)
                .and_then(|shape| shape["input"]["target"].as_str())
                .and_then(|target| shapes.get(target))
                .and_then(|input| input["members"].as_object())
                .and_then(|members| {
                    members.iter().find(|(name, _)| {
                        ::aws_smithy_schema_server::constraints::path::member(name)
                            == published.member
                    })
                })
                .map(|(_, declaration)| marks_the_value(&shapes, declaration));
            assert_eq!(
                published.value_withheld,
                on_this_input.unwrap_or_else(|| marked.iter().all(|marked| *marked)),
                "case {:?} at {:?}: whether a clause states the value is the model's mark on \
                 that member, got {on_this_input:?} on this input and {marked:?} across the \
                 model",
                published.operation,
                published.member
            );

            // Where a SHAPE-keyed publication states an expression for the same member, the
            // two state the SAME text: the operation-keyed row carries the check that keying
            // cannot drive at this position, never a second grammar.
            for pattern in declared_patterns(&shapes, published.member) {
                if let Some(shaped) = super::super::published_expression(published.member, pattern)
                {
                    assert_eq!(
                        shaped, published.expression,
                        "case {:?} at {:?}: the shape-keyed publication of that member states \
                         {shaped:?}",
                        published.operation, published.member
                    );
                }
            }
        }
    }

    /// Whether the model marks one member's value `@sensitive`, on the member's own
    /// declaration or on the shape it targets — the two places the generated member schema
    /// reads it from.
    fn marks_the_value(
        shapes: &serde_json::Map<String, serde_json::Value>,
        declaration: &serde_json::Value,
    ) -> bool {
        let on_the_member = declaration["traits"].get("smithy.api#sensitive").is_some();
        let on_its_target = declaration["target"]
            .as_str()
            .and_then(|target| shapes.get(target))
            .is_some_and(|target| target["traits"].get("smithy.api#sensitive").is_some());
        on_the_member || on_its_target
    }

    /// The `@pattern` every member of this model spelled `member` targets.
    fn declared_patterns<'m>(
        shapes: &'m serde_json::Map<String, serde_json::Value>,
        member: &str,
    ) -> Vec<&'m str> {
        shapes
            .values()
            .filter(|shape| shape["type"] == "structure")
            .filter_map(|shape| shape["members"].as_object())
            .flat_map(|members| members.iter())
            .filter(|(name, _)| {
                ::aws_smithy_schema_server::constraints::path::member(name) == member
            })
            .filter_map(|(_, declaration)| {
                shapes
                    .get(declaration["target"].as_str()?)?
                    .get("traits")?
                    .get("smithy.api#pattern")?
                    .as_str()
            })
            .collect()
    }

    /// One row of the quoting table: the case, the operation, the member path, the value the
    /// request carried there, and the expression a clause about it then quotes.
    type QuotedRow = (
        &'static str,
        &'static str,
        &'static str,
        Option<&'static str>,
        Option<&'static str>,
    );

    /// RULE: a published expression is read by the member it names, at any depth and on that
    /// operation alone, and the text a clause quotes is the grammar that REFUSED the value:
    /// the published one where it decides the request or refuses the submitted value, and the
    /// modelled one where the publication states only what it refuses and the value is one it
    /// admits.
    #[test]
    fn a_published_expression_is_read_by_its_operation_and_its_member() {
        // (case, operation, path, the value submitted there, the expression published there)
        let rows: &[QuotedRow] = &[
            (
                "the member the row names, on the operation it names",
                "AdminDeleteUser",
                "username",
                None,
                Some(super::USERNAME_CLASS_PUBLISHED),
            ),
            (
                "the same member on another operation, which publishes nothing of its own",
                "AdminGetUser",
                "username",
                None,
                None,
            ),
            (
                "a member nested in a list element, named by the member it is",
                "AdminSetUserSettings",
                "mFAOptions.1.member.attributeName",
                None,
                Some(super::ATTRIBUTE_NAME_CLASS_PUBLISHED),
            ),
            (
                "a member nested at another position of the same list",
                "AdminSetUserSettings",
                "mFAOptions.7.member.attributeName",
                None,
                Some(super::ATTRIBUTE_NAME_CLASS_PUBLISHED),
            ),
            (
                "another member of an operation that publishes one",
                "AdminDeleteUser",
                "userPoolId",
                None,
                None,
            ),
            (
                "the app client id of the administrative sign-in",
                "AdminInitiateAuth",
                "clientId",
                None,
                Some(super::CLIENT_ID_CLASS_PUBLISHED),
            ),
            (
                "a value that operation's published class admits, which it also serves",
                "AdminInitiateAuth",
                "clientId",
                Some("1h57kf5cpq17m0-EXAMPLE"),
                Some(super::CLIENT_ID_CLASS_PUBLISHED),
            ),
            (
                "a client id outside the class the self-service password reset publishes",
                "ForgotPassword",
                "clientId",
                Some("4fj2n8.p0xw6t3c"),
                Some(super::CLIENT_ID_CLASS_PUBLISHED),
            ),
            (
                "a client id that class admits, which the reset refuses by the modelled class",
                "ForgotPassword",
                "clientId",
                Some("4fj2n8-p0xw6t3c"),
                None,
            ),
            (
                "a client id of the reset whose value the renderers hold back",
                "ForgotPassword",
                "clientId",
                None,
                Some(super::CLIENT_ID_CLASS_PUBLISHED),
            ),
            (
                "the app client id of a read of one app client, which publishes nothing of its \
                 own",
                "DescribeUserPoolClient",
                "clientId",
                None,
                None,
            ),
        ];

        for (case, operation, path, submitted, published) in rows {
            let actual = expression(operation, path, *submitted);
            assert_eq!(
                actual, *published,
                "case {case:?}: expected {published:?}, got {actual:?}"
            );
        }

        assert_eq!(member_of("mFAOptions.1.member.attributeName"), "attributeName");
    }

    /// RULE: a published expression admits exactly the values its grammar describes, whole,
    /// and the refusal of anything else stands.
    #[test]
    fn a_published_expression_admits_what_its_grammar_describes() {
        // (case, operation, path, value, admitted)
        let rows: &[(&str, &str, &str, &str, bool)] = &[
            (
                "a username carrying a space, which the modelled class refuses",
                "AdminDeleteUser",
                "username",
                "sim2real probe spaced",
                true,
            ),
            (
                "a username carrying a no-break space",
                "AdminDeleteUser",
                "username",
                "jane\u{a0}doe",
                true,
            ),
            (
                "a username carrying an ideographic space",
                "AdminDeleteUser",
                "username",
                "jane\u{3000}doe",
                true,
            ),
            (
                "a username carrying a tab, a newline and a carriage return",
                "AdminDeleteUser",
                "username",
                "jane\t\n\rdoe",
                true,
            ),
            (
                "a username carrying a vertical tab, which no published class admits",
                "AdminDeleteUser",
                "username",
                "jane\u{b}doe",
                false,
            ),
            (
                "an empty username, which a one-or-more class cannot match",
                "AdminDeleteUser",
                "username",
                "",
                false,
            ),
            (
                "a username the modelled class already admits",
                "AdminDeleteUser",
                "username",
                "jane.doe",
                true,
            ),
            (
                "a username with a space on an operation publishing no grammar",
                "AdminGetUser",
                "username",
                "jane doe",
                false,
            ),
            (
                "a hyphen-bearing client id on the administrative sign-in",
                "AdminInitiateAuth",
                "clientId",
                "1h57kf5cpq17m0-EXAMPLE",
                true,
            ),
            (
                "a client id carrying a character no class admits",
                "AdminInitiateAuth",
                "clientId",
                "1h57kf5cpq17m0 EXAMPLE",
                false,
            ),
            (
                "an attribute name carrying a space, which the narrower class refuses",
                "GetUserAttributeVerificationCode",
                "attributeName",
                "email address",
                false,
            ),
            (
                "an attribute name the narrower class admits",
                "GetUserAttributeVerificationCode",
                "attributeName",
                "email",
                true,
            ),
        ];

        for (case, operation, path, value, admitted) in rows {
            let actual = admits(operation, path, value);
            assert_eq!(
                actual, *admitted,
                "case {case:?}: expected admitted == {admitted}, got {actual}"
            );
        }

        assert_eq!(
            ADMITTED.len(),
            PATTERN_PUBLISHED_BY_OPERATION.len(),
            "one matcher per row, so the index a lookup uses names its own row"
        );
    }

    /// RULE: only a `@pattern` refusal whose submitted value the published expression admits
    /// is served; every other violation of the same member, and a value the echo did not
    /// render, stay refused.
    #[test]
    fn only_an_admitted_pattern_violation_is_served() {
        /// A violation of `kind` at `path`, as the walk records one for a marked member.
        fn violation(path: &str, kind: ViolationKind) -> Violation {
            Violation {
                path: path.to_string(),
                kind,
                value: None,
                sensitive: true,
            }
        }

        let admitted_value = SubmittedEcho::Rendered("jane doe".to_string());
        // (case, violation, echo, served)
        let rows: Vec<(&str, Violation, SubmittedEcho, bool)> = vec![
            (
                "the expression of a value the published class admits",
                violation(
                    "username",
                    ViolationKind::Pattern(r"^[\p{L}\p{M}\p{S}\p{N}\p{P}]+$".to_string()),
                ),
                admitted_value.clone(),
                true,
            ),
            (
                "the LENGTH of that same value, which this publication decides nothing about",
                violation("username", ViolationKind::MaxLength(128)),
                admitted_value.clone(),
                false,
            ),
            (
                "a value the echo declined to render",
                violation(
                    "username",
                    ViolationKind::Pattern(r"^[\p{L}\p{M}\p{S}\p{N}\p{P}]+$".to_string()),
                ),
                SubmittedEcho::Unrendered,
                false,
            ),
            (
                "a member the request left out",
                violation("username", ViolationKind::MissingRequiredMember),
                SubmittedEcho::Absent,
                false,
            ),
            (
                "a value outside the published class too",
                violation(
                    "username",
                    ViolationKind::Pattern(r"^[\p{L}\p{M}\p{S}\p{N}\p{P}]+$".to_string()),
                ),
                SubmittedEcho::Rendered("jane\u{b}doe".to_string()),
                false,
            ),
        ];

        for (case, violation, echo, served) in rows {
            let actual = published_expression_admits_the_submitted_value(
                "AdminDeleteUser",
                &violation,
                &echo,
            );
            assert_eq!(
                actual, served,
                "case {case:?}: expected served == {served}, got {actual}"
            );
        }

        // An app client id the published class admits is served past the modelled pattern on
        // every operation whose publication DECIDES the request — the administrative sign-in
        // among them — while an operation publishing nothing of its own, and one publishing the
        // TEXT alone (the self-service password reset), hold the member to the modelled text.
        let hyphenated = SubmittedEcho::Rendered("4fj2n8-p0xw6t3c".to_string());
        let client_id = violation(
            "clientId",
            ViolationKind::Pattern(r"^[\w+]+$".to_string()),
        );
        for (operation, served) in [
            ("ForgotPassword", false),
            ("AdminInitiateAuth", true),
            ("DescribeUserPoolClient", false),
        ] {
            let actual = published_expression_admits_the_submitted_value(
                operation,
                &client_id,
                &hyphenated,
            );
            assert_eq!(
                actual, served,
                "case {operation:?}: expected served == {served}, got {actual}"
            );
        }
    }

    /// RULE: the declared half of the published challenge-name set is exactly the set this
    /// model declares, and the published half holds all of those values and the two the live
    /// service enumerates beside them.
    #[test]
    fn the_published_challenge_names_extend_the_set_this_model_declares() {
        let shapes = shapes();
        let declared: std::collections::BTreeSet<String> = shapes
            ["com.amazonaws.cognitoidentityprovider#ChallengeNameType"]["members"]
            .as_object()
            .expect("the model declares the challenge names as an enum's members")
            .keys()
            .cloned()
            .collect();
        let stated: std::collections::BTreeSet<String> = CHALLENGE_NAMES_DECLARED
            .iter()
            .map(|value| (*value).to_string())
            .collect();
        assert_eq!(
            stated, declared,
            "the declared half is matched against the violation's own set, so it must be \
             exactly the set this model declares"
        );

        for value in CHALLENGE_NAMES_DECLARED {
            assert!(
                CHALLENGE_NAMES_PUBLISHED.contains(value),
                "case {value:?}: a published set lists every value the model declares"
            );
        }
        assert_eq!(
            CHALLENGE_NAMES_PUBLISHED.len(),
            CHALLENGE_NAMES_DECLARED.len() + 2,
            "the published set adds the two challenges the live service enumerates beside the \
             declared ones, got {:?}",
            CHALLENGE_NAMES_PUBLISHED
        );
    }
}
