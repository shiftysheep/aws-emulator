// SPDX-License-Identifier: CC0-1.0

//! The published FORMS an input member's value is taken against, and the sentences IAM
//! refuses a value outside one with.
//!
//! IAM answers one fixed sentence for a form, where the model-level constraint walk states
//! one clause per broken constraint and echoes the value. Three readings of that:
//! [`super::MEMBER_FORMAT_REFUSALS`] names the members whose refusal is one sentence, with
//! the constraint classes that sentence answers for; [`pattern_refusal`] here answers for
//! a value outside the published PATTERN of the shape a member targets, naming that member,
//! while the member's LENGTH stays the walk's own clause — each of these sentences states a
//! form and no length; and [`clause_quotes_the_submitted_value`] names the members whose
//! walk clause quotes the value the request supplied, where every other member's states the
//! member and the requirement alone. All three are read by [`crate::service`], where a
//! refusal raised before any handler ran is worded.

#[allow(unused_imports)]
use super::*;

/// The character class IAM publishes for an entity NAME: "upper and lowercase alphanumeric
/// characters with no spaces. You can also include any of the following characters: _+=,.@-"
/// (`DetachUserPolicy$UserName`, the same prose on every name member). It is the `@pattern`
/// of every name shape in the model (`smithy_query(query="shape",
/// shape="userNameType,roleNameType,groupNameType,instanceProfileNameType,policyNameType")`).
const ENTITY_NAME_CHARACTER_CLASS: &str = r"^[\w+=,.@-]+$";

/// AWS's sentence for a value outside [`ENTITY_NAME_CHARACTER_CLASS`], with the offending
/// input member in place of `{member}` and nothing of the value.
const ENTITY_NAME_REFUSAL: &str = "The specified value for {member} is invalid. It must \
                                   contain only alphanumeric characters and/or the \
                                   following: +=,.@_-";

/// The pattern IAM publishes for an entity PATH: "either a forward slash (/) by itself or a
/// string that must begin and end with forward slashes" (`CreateUser$Path`), which is
/// `pathType`'s `@pattern` (`smithy_query(query="shape", shape="pathType")`), spelled as the
/// model spells it.
const ENTITY_PATH_PATTERN: &str = r"^(\u002F)|(\u002F[\u0021-\u007E]+\u002F)$";

/// The pattern IAM publishes for the path a MANAGED POLICY is filed under, which the model
/// declares as its own expression rather than as `pathType`'s (`policyPathType`,
/// `smithy_query(query="shape", shape="policyPathType")`), spelled as the model spells it.
///
/// A separate expression for the same published FORM: both state a value delimited by `/` at
/// both ends over an alphabet of ordinary characters, which is why both answer the one
/// sentence below — the sentence names the member and the form, and the member is the same
/// `path` whichever shape the operation's own member targets.
const POLICY_PATH_PATTERN: &str = r"^((/[A-Za-z0-9\.,\+@=_-]+)*)/$";

/// AWS's sentence for a value outside [`ENTITY_PATH_PATTERN`]. A path is delimited at BOTH
/// ends, where a path PREFIX only has to open with the delimiter
/// (`super::INVALID_PATH_PREFIX`) — two published forms, so two sentences. Shared with
/// [`super::entity_path`], which takes the same form where the walk cannot.
pub(super) const ENTITY_PATH_REFUSAL: &str = "The specified value for {member} is invalid. \
                                              It must begin and end with / and contain only \
                                              alphanumeric characters and/or / characters.";

/// The published patterns IAM states a sentence of its OWN for: `(the pattern as the model
/// declares it, AWS's sentence with `{member}` where the member goes)`.
///
/// Keyed by the PATTERN rather than by the member, because the sentence states the form that
/// pattern describes: one entry answers for every member of every operation whose shape
/// publishes that form, and names whichever member the request broke it on.
///
/// SOURCE, for adding a pattern: AWS's own sentence for a value outside it — the recorded
/// refusal, or the format statement in the IAM API Reference — which reads `The specified
/// value for <member> is invalid. It must <the published form>`. A pattern nobody has such a
/// statement for is absent and keeps the model-level clause
/// (`tests/all/range_refusal_wording.rs` reads those back).
/// The pattern IAM publishes for the pattern a workload identity template renders workload
/// identifiers from: "slash-delimited segments with no leading slash, no trailing slash and no
/// empty segment. Each segment is either a plain literal or exactly one whole placeholder,
/// never a mix of the two, and at least one placeholder is required"
/// (`WorkloadIdentityTemplatePathPatternType`, `smithy_query(query="shape",
/// shape="WorkloadIdentityTemplatePathPatternType")`), spelled as the model spells it.
///
/// The form itself is taken by [`super::is_workload_identity_template_path_pattern`], since
/// the two "not followed by" clauses are lookaheads the constraint walk's regex engine does
/// not compile; the entry here is what words the refusal if that walk ever does take it.
const WORKLOAD_IDENTITY_TEMPLATE_PATH_PATTERN: &str = r"^(?=.*\{)(?:\{[A-Za-z0-9:/._-]+\}|(?!\.{1,2}(?:/|$))[A-Za-z0-9._-]+)(?:/(?:\{[A-Za-z0-9:/._-]+\}|(?!\.{1,2}(?:/|$))[A-Za-z0-9._-]+))*$";

/// AWS's sentence for a value outside [`WORKLOAD_IDENTITY_TEMPLATE_PATH_PATTERN`]: the whole
/// published form in prose, with the offending input member in place of `{member}` and
/// nothing of the value. Shared with
/// [`super::invalid_workload_identity_template_path_pattern`], which states the same sentence
/// where the walk cannot take the form.
pub(super) const WORKLOAD_IDENTITY_TEMPLATE_PATH_PATTERN_REFUSAL: &str =
    "The specified value for {member} is invalid. It must be a relative pattern with no \
     leading or trailing slash and no empty segment. It must contain at least one \
     condition-key placeholder enclosed in braces, and each segment must be either one whole \
     placeholder or a literal containing only alphanumeric characters, periods (.), \
     underscores (_), or hyphens (-). Literal segments must not be '.' or '..'.";

/// The character class IAM publishes for the PRINTABLE TEXT a certificate body, a
/// certificate chain, a private key and a policy document are written in: the tab, the line
/// feed and the carriage return, and the printable range from the space upwards. It is the
/// `@pattern` of every one of those shapes (`smithy_query(query="shape",
/// shape="certificateBodyType,certificateChainType,privateKeyType,policyDocumentType")`).
const PRINTABLE_TEXT_CHARACTER_CLASS: &str = r"^[\u0009\u000A\u000D\u0020-\u00FF]+$";

/// AWS's sentence for a value outside [`PRINTABLE_TEXT_CHARACTER_CLASS`], with the offending
/// input member in place of `{member}` and nothing of the value.
const PRINTABLE_TEXT_REFUSAL: &str = "The specified value for {member} is invalid. It must \
                                      contain only printable ASCII characters.";

/// The character class IAM publishes for an IDENTIFIER it mints — a signing certificate's id
/// (`certificateIdType`), an access key's id (`accessKeyIdType`) and the unique id of an
/// entity (`idType`), all three of which declare it (`smithy_query(query="shape",
/// shape="certificateIdType,accessKeyIdType,idType")`).
const MINTED_IDENTIFIER_CHARACTER_CLASS: &str = r"^[\w]+$";

/// AWS's sentence for a value outside [`MINTED_IDENTIFIER_CHARACTER_CLASS`], with the
/// offending input member in place of `{member}` and nothing of the value.
const MINTED_IDENTIFIER_REFUSAL: &str = "The specified value for {member} is invalid. It must \
                                         contain only alphanumeric characters.";

/// The character class IAM publishes for an MFA authentication code: decimal digits, over a
/// shape whose length is fixed at six (`authenticationCodeType`, `smithy_query(query="shape",
/// shape="authenticationCodeType")`: length 6..6, pattern `^[\d]+$`).
const AUTHENTICATION_CODE_CHARACTER_CLASS: &str = r"^[\d]+$";

/// AWS's sentence for a value outside [`AUTHENTICATION_CODE_CHARACTER_CLASS`]. It states the
/// form the WHOLE shape publishes — six characters, each a digit — and names the code member
/// by the name IAM publishes for that form rather than by the numbered member a request
/// carried one at (`AuthenticationCode1`, `AuthenticationCode2`), so both codes of an
/// enrolment and of a resynchronisation are refused with the same sentence. It carries no
/// `{member}` for that reason.
const AUTHENTICATION_CODE_REFUSAL: &str = "The specified value for authenticationCode is \
                                           invalid. It must be a six-digit decimal number.";

const PATTERN_REFUSALS: &[(&str, &str)] = &[
    (ENTITY_NAME_CHARACTER_CLASS, ENTITY_NAME_REFUSAL),
    (ENTITY_PATH_PATTERN, ENTITY_PATH_REFUSAL),
    (POLICY_PATH_PATTERN, ENTITY_PATH_REFUSAL),
    (
        WORKLOAD_IDENTITY_TEMPLATE_PATH_PATTERN,
        WORKLOAD_IDENTITY_TEMPLATE_PATH_PATTERN_REFUSAL,
    ),
    (PRINTABLE_TEXT_CHARACTER_CLASS, PRINTABLE_TEXT_REFUSAL),
    (MINTED_IDENTIFIER_CHARACTER_CLASS, MINTED_IDENTIFIER_REFUSAL),
    (
        AUTHENTICATION_CODE_CHARACTER_CLASS,
        AUTHENTICATION_CODE_REFUSAL,
    ),
];

/// The members a recorded refusal shows IAM does NOT take itself, whichever form their shape
/// publishes: their values are taken by the model-level constraint walk, so a value outside
/// the pattern is answered with that walk's clause rather than with a sentence above.
///
/// A published FORM is shared by many shapes — every entity-name shape in the model declares
/// the same character class — but which members IAM validates ITSELF is not a property of the
/// form: it is per member, and only a recorded refusal shows it. `instanceProfileName` is
/// recorded refused with the walk's clause (`1 validation error detected: Value at
/// 'instanceProfileName' failed to satisfy constraint: Member must satisfy regular expression
/// pattern: …`) where `userName` and `roleName` are recorded refused with the fixed sentence,
/// so the pattern alone cannot decide and this is what splits them.
///
/// SOURCE, for adding a member: AWS's own refusal of a value outside that member's pattern,
/// showing the model-level envelope instead of a sentence. The member is named by the path a
/// refusal names it by, so ONE entry answers for every operation carrying it
/// (`tests/all/validation_error_clauses.rs` reads that back across the operations that take
/// this one).
const WALK_TAKEN_MEMBERS: &[&str] = &[
    "instanceProfileName",
    // The password members of a PASSWORD CHANGE, which target `passwordType` — the same
    // printable-text class a certificate body and a policy document declare, so the form alone
    // cannot split them: a `ChangePassword` whose `OldPassword` carries a character outside
    // that class is recorded refused with the walk's own clause, while a certificate body —
    // and the `Password` a login profile is created with — are recorded refused with the
    // sentence above. The member is what splits them, which is what this list is keyed by.
    "oldPassword",
    "newPassword",
    // The service a SERVICE-LINKED ROLE is created for, which targets the same entity-name
    // class every name member of this model declares: a `CreateServiceLinkedRole` whose
    // `AWSServiceName` is outside that class is recorded refused inside the model-level
    // walk's envelope rather than with the name sentence above, so the sentence is not this
    // member's.
    "aWSServiceName",
    // An ACCESS KEY's id, which targets the same minted-identifier class a signing
    // certificate's id does: an `AccessKeyId` off that pattern is recorded refused with the
    // walk's clause, quoting the expression without the pair of anchors the model writes
    // (`tests/all/enum_refusal_wording.rs`).
    "accessKeyId",
    // The private key a SAML PROVIDER decrypts assertions with, which targets the same
    // printable-text class a certificate body and a policy document declare: a
    // `CreateSAMLProvider` whose `AddPrivateKey` carries a character outside that class is
    // recorded refused inside the model-level walk's envelope, quoting the class AWS publishes
    // for that member ([`PUBLISHED_MEMBER_CLASSES`]), where the certificate's own `PrivateKey` —
    // the same shape, another member — is recorded refused with the sentence above. The member
    // is what splits them.
    "addPrivateKey",
    // The resource-based policy either SIMULATION is given, which targets the policy-document
    // class every policy member of this model declares: a `SimulatePrincipalPolicy` whose
    // `ResourcePolicy` carries no characters at all is recorded refused inside the walk's
    // envelope — quoting the value and the class AWS publishes for a document — where
    // `PolicyDocument` and `AssumeRolePolicyDocument` are recorded refused with the sentence.
    "resourcePolicy",
    // The id of a SERVICE-SPECIFIC CREDENTIAL, which targets the same minted-identifier class
    // a signing certificate's id does: a `ServiceSpecificCredentialId` off that pattern is
    // recorded refused with the walk's clause on both operations that address one
    // (`DeleteServiceSpecificCredential`, `ResetServiceSpecificCredential`), quoting the
    // expression without the pair of anchors the model writes, where a signing certificate's
    // own id is recorded refused with the sentence above. The member is what splits them.
    "serviceSpecificCredentialId",
    // The key material an SSH PUBLIC KEY is uploaded with, which targets the same
    // printable-text class a certificate body and a policy document declare: an
    // `UploadSSHPublicKey` whose `SSHPublicKeyBody` carries a character outside that class is
    // recorded refused inside the model-level walk's envelope, quoting the class as the model
    // declares it — the collapsed range, not the split one `addPrivateKey`'s own clause states
    // ([`PUBLISHED_MEMBER_CLASSES`]) — where the certificate's `PrivateKey` is recorded
    // refused with the sentence above.
    "sSHPublicKeyBody",
];

/// The input members whose model-level clause QUOTES the value the request supplied —
/// `Value '<the value>' at '<member>' failed to satisfy constraint: …`, the clause the
/// framework writes — where every other member's states the member and the requirement alone.
///
/// Which half a clause carries is per member, exactly as which members IAM takes itself is
/// ([`WALK_TAKEN_MEMBERS`]), and only a recorded refusal shows it: the member a simulation
/// names the principal whose policies it reads by (`SimulatePrincipalPolicy`,
/// `GetContextKeysForPrincipalPolicy`), the member it names the policies to LEAVE OUT by
/// (`SimulatePrincipalPolicy$PolicyExclusionList`) and the member either simulation is given a
/// resource-based policy in are recorded refused with the value quoted, where
/// `maxSessionDuration`, `description`, `roleName`, `pathPrefix` and every other recorded
/// refusal of this service states no value at all.
///
/// SOURCE, for adding a member: AWS's own refusal of a value outside one of that member's
/// declared constraints, showing the submitted value inside the clause. A member nobody has
/// such a recording for is absent and states the value-free clause this service words every
/// other one with (`tests/all/range_refusal_wording.rs`,
/// `tests/all/validation_error_clauses.rs` read those back).
///
/// A COLLECTION member named here needs the collection itself in the clause, which the
/// framework's walk renders only as its own size summary: the operations carrying one are
/// served behind the layer that restores it (`crate::service::management_events`).
///
/// The member is named by the path a refusal names it by (lowerCamel, as
/// `aws_smithy_schema_server::constraints::path::member` builds it), so ONE entry answers for
/// every operation that carries that member.
const VALUE_QUOTING_MEMBERS: &[&str] = &[
    "policySourceArn",
    "policyExclusionList",
    // The resource-based policy a simulation is given
    // (`SimulateCustomPolicy$ResourcePolicy`, `SimulatePrincipalPolicy$ResourcePolicy`): a
    // document outside the class its shape declares is recorded refused with the document
    // quoted in the clause, which is what tells a caller WHICH of a simulation's policy inputs
    // was rejected — except past that member's own ceiling
    // ([`MEMBERS_WITHHOLDING_A_VALUE_PAST_THEIR_CEILING`]).
    "resourcePolicy",
    // The kind of a context key a simulation is given
    // (`ContextEntry$ContextKeyType`): a value outside that type's set is recorded refused with
    // the value quoted beside the set the type admits.
    "contextKeyType",
];

/// The members whose length-CEILING clause states NO value, where every other clause of theirs
/// quotes the value the request carried ([`VALUE_QUOTING_MEMBERS`]).
///
/// A value past its member's own `@length` maximum is longer than the refusal echoes, so the
/// clause stating that maximum names the member and the requirement alone; the same member's
/// other clauses — the class its shape publishes, the minimum it fell under — still quote the
/// value, which is how a caller sees WHICH input was rejected when the value is short enough
/// to read.
///
/// RECORDED: a simulation given a resource-based policy one character past the 131072 its
/// member admits is refused with the ceiling clause and no value in it
/// (`iam-simulate-custom-policy-resource-policy-length-bound`), where the same member carrying
/// NO characters at all is refused with the value quoted. A COLLECTION member is not one of
/// these: its maximum counts elements, so the list a clause renders is not measured against it.
///
/// SOURCE, for adding a member: AWS's own refusal of a value past that member's maximum,
/// showing the clause with no value in it.
const MEMBERS_WITHHOLDING_A_VALUE_PAST_THEIR_CEILING: &[&str] = &["resourcePolicy"];

/// Whether the length-CEILING clause for the member `path` names states no value
/// ([`MEMBERS_WITHHOLDING_A_VALUE_PAST_THEIR_CEILING`]).
///
/// The LAST path segment names the member, as everywhere else this crate reads a member out of
/// a clause's path.
pub fn ceiling_clause_withholds_the_submitted_value(path: &str) -> bool {
    path.split('.')
        .next_back()
        .is_some_and(|member| MEMBERS_WITHHOLDING_A_VALUE_PAST_THEIR_CEILING.contains(&member))
}

/// Whether the clause the model-level walk states for the member `path` names QUOTES the
/// value the request supplied ([`VALUE_QUOTING_MEMBERS`]).
///
/// The LAST path segment names the member, the way every other reading of a clause's path in
/// this crate takes it ([`pattern_refusal`], [`super::member_format_refusal`]).
pub fn clause_quotes_the_submitted_value(path: &str) -> bool {
    path.split('.')
        .next_back()
        .is_some_and(|member| VALUE_QUOTING_MEMBERS.contains(&member))
}

/// The input members whose refusal states a clause for EVERY constraint the value broke, the
/// FORM its value has to take before the member's own BOUND — where every other member's
/// refusal states the bound alone, because IAM takes a member's bound first
/// (`crate::service::stated_refusal`, which owns that ordering).
///
/// Which of the two a member gets is per member, exactly as the other readings of a refusal in
/// this module are, and only a recorded refusal shows it: a simulation whose `ResourcePolicy`
/// carries no characters at all — under the member's published minimum AND outside the class
/// its shape declares — is recorded refused with BOTH clauses, the class first, where an empty
/// `AWSServiceName`, `InstanceProfileName` and `AccessKeyId` are each recorded refused with the
/// length clause alone (`tests/all/input_refusal_stage_order.rs` reads those back).
///
/// SOURCE, for adding a member: AWS's own refusal of a value outside both that member's bound
/// and its form, showing a clause for each. A member nobody has such a recording for is absent
/// and states the bound alone.
const MEMBERS_STATING_EVERY_BROKEN_CONSTRAINT: &[&str] = &["resourcePolicy"];

/// Whether a refusal states every constraint the value at `path` broke
/// ([`MEMBERS_STATING_EVERY_BROKEN_CONSTRAINT`]).
///
/// The LAST path segment names the member, as everywhere else this crate reads a member out of
/// a clause's path.
pub fn states_every_broken_constraint(path: &str) -> bool {
    path.split('.')
        .next_back()
        .is_some_and(|member| MEMBERS_STATING_EVERY_BROKEN_CONSTRAINT.contains(&member))
}

/// AWS's sentence for a value that broke the `@pattern` `pattern` on the member `path`
/// names, or `None` when IAM states no sentence of its own for that pattern — or states one
/// for the pattern but takes that MEMBER through the model-level walk
/// ([`WALK_TAKEN_MEMBERS`]).
///
/// The LAST path segment names the member, already spelled the way a refusal names it
/// (lowerCamel, as `aws_smithy_schema_server::constraints::path::member` builds it).
pub fn pattern_refusal(path: &str, pattern: &str) -> Option<String> {
    let member = path.split('.').next_back()?;
    if WALK_TAKEN_MEMBERS.contains(&member) {
        return None;
    }
    let sentence = PATTERN_REFUSALS
        .iter()
        .find_map(|(published, sentence)| (*published == pattern).then_some(*sentence))?;
    Some(sentence.replace("{member}", member))
}
