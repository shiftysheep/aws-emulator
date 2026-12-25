// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the framework refused before any handler ran.
//!
//! AWS IoT answers a request its validation layer will not accept with the error shape
//! this service's front door names for one — `InvalidRequestException`, the legacy IoT
//! exception family, rather than the generic constraint shape the framework picks — and
//! with AWS's own envelope over one clause per constraint the request broke:
//! `N validation error(s) detected: Value '<value>' at '<member path>' failed to satisfy
//! constraint: <requirement>`. The envelope and the clauses are
//! [`::service_common::validation_message::aws_validation_refusal_withholding_violations`]'s
//! — the member paths and every requirement are the framework's, so this service cannot
//! drift from them — and only the error code is this service's own.
//!
//! The ENVELOPE itself is the framework's counted one everywhere but at one member and one
//! class: the statement of a commands-plane command id outside its `@length` carries no error
//! count at all — `Validation error detected: <clause>`
//! ([`::service_common::validation_message::envelope_over_without_the_error_count`],
//! [`MEMBERS_STATED_WITHOUT_THE_ERROR_COUNT`]) — which is what this service's recorded
//! refusals of a command created, read, updated or deleted under an over-long id show against
//! its recorded refusals of that very member outside its `@pattern` and of a software
//! package's name and a command parameter name outside their own bounds. Like the value halves
//! below, that is read off the MEMBER and the class rather than off the operation or the
//! request, so it holds for every operation carrying such a member; the clauses inside either
//! envelope are the same shared ones.
//!
//! The other thing chosen here is the VALUE half of a clause, per constraint CLASS:
//!
//! * a member the request did not carry is stated with the `null` the validating walk read
//!   for it — `Value null at '<member path>' failed to satisfy constraint: Member must not be
//!   null` — wherever the walk looked for it: inside a structure or a collection element the
//!   request carried, where the absent member is a null OF the value it submitted, and at the
//!   level the request BINDS itself alike. The few members whose own recorded refusals state
//!   NO value at all are the exception ([`MEMBERS_STATED_WITHOUT_THE_WALKS_NULL`]), held per
//!   member like the exceptions the classes below carry: this service's recorded refusal of a
//!   policy created without its document states `Value at 'policyDocument'`, against its
//!   recorded refusals of a topic rule whose action omits the role it assumes and of a bulk
//!   thing registration started without its template body, which state the null. The
//!   exception is read off the MEMBER and the default off nothing at all, so a `@required`
//!   member of any operation is stated the way AWS states one without a row per member;
//! * a STRING member outside its `@pattern` or outside either end of its `@length` is stated
//!   WITH the text the request submitted, single-quoted, beside the expression it had to
//!   match or the bound it broke — `Value '<value>' at '<member path>' failed to satisfy
//!   constraint: Member must have length less than or equal to <bound>`. The text is the one
//!   part of such a clause the caller cannot reconstruct from the model, and a caller
//!   sweeping many ids, names or tokens recovers the refused one from it. The few members
//!   whose recorded refusals name the expression or the bound ALONE are the exception, held
//!   as reference data about the member
//!   ([`PATTERN_MEMBERS_STATED_WITHOUT_THE_REJECTED_VALUE`],
//!   [`LENGTH_BOUND_MEMBERS_STATED_WITHOUT_THE_REJECTED_VALUE`]) — the members a certificate,
//!   a policy, a certificate provider or a domain configuration is addressed by and a policy
//!   version id outside their expressions, a certificate id and a policy name past their
//!   bounds, and a transfer's target account outside both its expression and its bound. A
//!   member is named there, not an operation or
//!   a request, so the decision holds for every operation that carries that member, in
//!   whatever binding and against whatever expression or bound its own type declares;
//! * a COLLECTION member outside its `@length` is the one length clause that DOES state a
//!   value, and the value is the collection ITSELF — a list as `[…]`, a map as `{…}`. The
//!   framework's walk, which length-checks the member before it descends into the entries,
//!   has only a summary of its SIZE (`<n> items`, `<n> entries`) and no value any caller
//!   sent, so there is nothing of the caller's own to say twice. A summary of size ZERO
//!   determines that collection completely, so the clause states it from the summary alone
//!   ([`::service_common::validation_message::quoting_an_empty_submitted_collection`], where
//!   the rendering lives); a summary of any other size needs the request's own elements,
//!   which this seam is not handed, and keeps the framework's valueless clause;
//! * a member outside either end of its `@range` splits the way the `@pattern` class does,
//!   and along the same kind of reference datum: the member a listing's row count is asked
//!   for through is stated WITH the number that fell outside the bound
//!   ([`NUMERIC_MEMBERS_STATED_WITH_THE_REJECTED_VALUE`]) — `Value '<value>' at
//!   '<member path>' failed to satisfy constraint: Member must have value less than or
//!   equal to <bound>` — while every OTHER numeric member names the bound alone, which is
//!   what this service's recorded refusals of a role alias's credential duration past its
//!   maximum and of a listing's `pageSize` past 250 show against its recorded refusal of a
//!   listing's `maxResults` past 250;
//! * a value outside an ENUMERATED set is quoted beside the set it had to be in, which is
//!   what the framework already states, except at the members — AT THEIR TYPES — whose sets
//!   this service advertises alone ([`ENUM_MEMBERS_STATED_WITHOUT_THE_REJECTED_VALUE`]): the
//!   status a registration of a certificate proposes and the status an update moves a domain
//!   configuration to, whose recorded refusals state the set and no
//!   value, against the recorded refusals that quote a log target type, the status an
//!   update moves a certificate to, the status a listing of command executions filters on and
//!   the job-execution status a Jobs listing filters by — the last two of which carry the very
//!   member name of the first against another enumerated type, which is why such a row is held
//!   per member AND type;
//! * a constraint a list's ELEMENTS broke is ONE clause stated at the COLLECTION member —
//!   quoting the list the request submitted and listing the element shape's whole declared
//!   constraint set, `Value '<list>' at '<member>' failed to satisfy constraint: Member must
//!   satisfy constraint: [<requirement>, …]` — rather than one clause per offending element
//!   at its own position naming only the bound that element broke. The grouping and the set
//!   are the shared ones
//!   ([`::service_common::validation_message::aws_validation_refusal_over_elements_quoting_withholding_violations`]),
//!   read off the operation input the clause's member belongs to; the list itself is the
//!   value that member held, which no violation carries, so it is passed in by the layer
//!   holding the request ([`super::modelled_refusal`]) and a clause stated without it keeps
//!   its value half empty;
//! * every other class keeps the value the request submitted, which is what the framework
//!   already states.
//!
//! The second thing chosen here is how a `@pattern` requirement QUOTES its expression: the
//! expression inside the whole-value anchors the model wraps it in, except where what those
//! anchors enclose carries an anchor of its OWN — an alternation whose branches are each
//! anchored — which is quoted as the model declares it, anchors included
//! ([`::service_common::validation::unanchored_keeping_inner_anchors`], whose own docs carry
//! the derivation: dropping that pair from such a text states a requirement of neither
//! branch, so what a caller lifts out of the message would admit values this service
//! refuses). That reading is decided from the expression's own syntax, so it belongs to the
//! `@pattern` and covers every member of every operation that carries one; the expressions
//! this service publishes with their OPENING anchor kept
//! ([`EXPRESSIONS_PUBLISHED_KEEPING_THE_OPENING_ANCHOR`],
//! [`::service_common::validation::unanchored_at_the_close`]) and the ones it publishes with
//! BOTH anchors kept ([`EXPRESSIONS_PUBLISHED_AS_THE_MODEL_DECLARES_THEM`] — the software
//! package catalog's names, a command parameter name and a topic rule's name) belong to the
//! SHAPE that
//! declares them and so cover every member targeting it. The CHECK always runs the model's
//! pattern as written.
//!
//! The next thing chosen here is the ORDER an enumerated type's value set is listed in: the
//! front door in front of this service holds a type's admissible values in a HASH TABLE
//! keyed on each value's own text and enumerates that table, so the set is stated in
//! ascending bucket order rather than in the order the model declares the type
//! ([`::service_common::validation_message::in_hashed_enum_order`], whose own docs carry the
//! derivation). It is computed from the declared values themselves, so it belongs to the
//! enumerated TYPE: every enum of this model is listed that way and a type the model gains
//! needs nothing here.
//!
//! Nothing here is keyed to an operation or to a submitted value, so one rule covers every
//! `@required` member, every `@length` and `@range` bound, every `@pattern` and every enum
//! of every operation alike — and the exceptions the classes carry are read off the MEMBER the
//! model binds, and off the TYPE it binds that member to, rather than off the request: the
//! handful of members whose recorded refusals
//! name an expression or a length bound alone against every other string member, the member a
//! listing's row count is asked for through against every other numeric member, and the
//! statuses a certificate registration and a domain-configuration update propose against every
//! other enumerated member — the same
//! member name at another enumerated type included.
//!
//! The error-shape NAME this chooses is the bare one, because naming it on the wire is not
//! this seam's: the shape name a chosen refusal carries is reduced by the framework to the
//! characters a shape id holds, so the namespace AWS IoT qualifies it with cannot travel
//! through here. `ShapeNamespacedErrorType`, in front of every operation, is what writes
//! that name — for this shape wherever it comes from, so a refusal worded here and one a
//! handler answers name it identically.
//!
//! WHICH shape is named is a property of the OPERATION, not of this seam: the classic IoT
//! surface refuses an invalid request with the legacy exception above, while the planes
//! whose operations model `ValidationException` name that one. This seam is handed the
//! violations alone and never the operation they were found in, so it states the classic
//! surface's shape, and the other planes are served in front of it
//! ([`super::modelled_refusal`]) — which states the same envelopes, clauses and value
//! rendering under the shape those operations model.

use std::collections::HashSet;

use ::aws_smithy_schema::Schema;
use ::smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// How this service states `refusal`, or `None` to keep the framework's own wording.
///
/// `None` covers both what this service does not reword (an authentication refusal is no
/// input-constraint failure, and its code and status are not this service's to change) and
/// a refusal with nothing to state.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    refused_under(
        refusal,
        super::INVALID_REQUEST_EXCEPTION,
        &HashSet::new(),
        &[],
        &|_| None,
    )
}

/// The same statement of `refusal`, under the error shape `code` and with the member paths
/// in `quoting_a_collection` stated WITH their value — for the planes of this service whose
/// operations model ANOTHER shape for an invalid request ([`super::modelled_refusal`]), so
/// one envelope, one clause set and one value rendering serve every operation and only the
/// shape name differs.
///
/// A path belongs in that set when the CALLER of this function has already put the submitted
/// COLLECTION into the clause's value half — which the layer holding the request can do for a
/// collection of any size, where this seam can only do it for an empty one
/// ([`as_this_service_states`]).
///
/// `input_schemas` are the operation inputs whose own members a clause about a collection's
/// ELEMENTS is read off, and `quoted_collection` answers, for the collection member such a
/// clause is stated at, the collection the request carried. Both are the caller's because
/// only a layer holding the request has them: with neither, an element's violation keeps the
/// framework's per-element clause, which is the fail-safe direction.
pub(crate) fn refused_under(
    refusal: &Refusal,
    code: &str,
    quoting_a_collection: &HashSet<String>,
    input_schemas: &[&'static Schema],
    quoted_collection: &dyn Fn(&str) -> Option<String>,
) -> Option<Refused> {
    let (stated, mut stating_collections) = as_this_service_states(refusal);
    stating_collections.extend(quoting_a_collection.iter().cloned());
    let withholds_value = |violation: &Violation| states_no_value(violation, &stating_collections);
    if states_no_error_count(&stated) {
        // The clauses are the shared ones either way; only the envelope over them differs,
        // and a refusal stated without the count carries no clause this service groups at a
        // collection member (the classes it covers are read off scalar members), so the
        // ungrouped clause list is the whole message.
        let clauses = ::service_common::validation_message::stated_clauses(
            &stated,
            quoted_expression,
            withholds_value,
        );
        return ::service_common::validation_message::envelope_over_without_the_error_count(
            &clauses,
        )
        .map(|message| Refused {
            code: code.to_owned(),
            message,
        });
    }
    ::service_common::validation_message::aws_validation_refusal_over_elements_quoting_withholding_violations(
        &stated,
        input_schemas,
        quoted_expression,
        quoted_collection,
        withholds_value,
    )
    .map(|stated| Refused {
        code: code.to_owned(),
        message: stated.message,
    })
}

/// Whether this service opens the statement of `refusal` with the envelope that carries NO
/// error count — `Validation error detected: ` — rather than with the counted one every
/// other refusal of this service opens with.
///
/// Which envelope a refusal carries is reference data about the MEMBER and the constraint
/// CLASS, read the same way as the value halves below and holding for every operation that
/// carries such a member: it is the statement of a commands-plane command id outside its
/// `@length` that this service's recordings show without the count
/// ([`MEMBERS_STATED_WITHOUT_THE_ERROR_COUNT`]), against the statement of the SAME member
/// outside its `@pattern`, and of a software package's name and a command parameter name
/// outside either of theirs, which carry it. A refusal stating a clause of any other class is
/// therefore counted: the count is dropped only where every clause the refusal states is one
/// of that member's, so a request that also breaks something else is still told how many
/// things it broke.
fn states_no_error_count(refusal: &Refusal) -> bool {
    let Refusal::Invalid(violations) = refusal else {
        return false;
    };
    !violations.is_empty() && violations.iter().all(stated_without_the_error_count)
}

/// Whether the clause for `violation` is one of the class stated without the error count: a
/// member [`MEMBERS_STATED_WITHOUT_THE_ERROR_COUNT`] names, outside either end of whatever
/// `@length` bound its own type declares.
fn stated_without_the_error_count(violation: &Violation) -> bool {
    matches!(
        violation.kind,
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
    ) && MEMBERS_STATED_WITHOUT_THE_ERROR_COUNT.contains(&member_of(&violation.path))
}

/// The members whose `@length` clause this service states under the UNCOUNTED envelope: the
/// id a command of the commands plane is addressed by.
///
/// The same kind of reference data about the MEMBER as the value-half lists below, and read
/// off the same kind of recording: this service's recorded refusals of a command created,
/// read, updated or deleted under an id past `CommandId`'s maximum
/// (`smithy_query(query="shape",shape="CommandId")`: `length 1..64`) open with
/// `Validation error detected: `, while its recorded refusals of that very member outside the
/// expression the same shape declares, and of a software package's name and a command
/// parameter name outside their own bounds and expressions, open with the counted envelope.
/// A row here holds for every operation that carries such a member, in whatever binding and
/// at either end of whatever bound that member's own type declares; every other member is
/// stated under the counted envelope.
const MEMBERS_STATED_WITHOUT_THE_ERROR_COUNT: &[&str] = &["commandId"];

/// `refusal` with the two things this service states of its own — every enumerated type's
/// value set in the order its front door states it, and the EMPTY collection a clause about
/// a collection member quotes where the framework's walk summarised its size
/// ([`::service_common::validation_message::quoting_an_empty_submitted_collection`]) — beside
/// the member paths whose clause now states such a collection.
///
/// The paths are collected HERE, where the rewriting happens, rather than read back off the
/// rewritten value: whether a clause states a collection is a fact about what this service
/// put there, not about how the value happens to be spelled. Every other violation is
/// untouched.
fn as_this_service_states(refusal: &Refusal) -> (Refusal, HashSet<String>) {
    let Refusal::Invalid(violations) = refusal else {
        return (refusal.clone(), HashSet::new());
    };
    let mut stating_collections = HashSet::new();
    let stated = violations
        .iter()
        .map(::service_common::validation_message::in_hashed_enum_order)
        .map(|violation| {
            let path = violation.path.clone();
            let value = violation.value.clone();
            let quoted =
                ::service_common::validation_message::quoting_an_empty_submitted_collection(
                    violation,
                );
            if quoted.value != value {
                stating_collections.insert(path);
            }
            quoted
        })
        .collect();
    (Refusal::Invalid(stated), stating_collections)
}

/// How a clause of this service quotes the expression a `@pattern` requirement names.
///
/// The published `@pattern` is the expression this service advertises with the whole-value
/// anchors written around it by the model, so a clause quotes it with that pair dropped —
/// except where what the pair encloses carries an anchor of its OWN, which is already a
/// whole-value expression before any wrapping and is quoted as the model declares it, and
/// except at the expressions this service publishes with the anchor that OPENS them kept
/// ([`EXPRESSIONS_PUBLISHED_KEEPING_THE_OPENING_ANCHOR`]). Both readings of an anchor are the
/// shared ones ([`::service_common::validation::unanchored_keeping_inner_anchors`] and
/// [`::service_common::validation::unanchored_at_the_close`], whose own docs carry the
/// derivation: dropping a pair from a text whose branches anchor themselves states a
/// requirement of neither branch, so what a caller lifts out of the message would admit values
/// this service refuses), called rather than restated; only WHICH of them an expression takes
/// is chosen here, and the check a violation comes from always ran the model's pattern as
/// written.
fn quoted_expression(expression: &str) -> String {
    if EXPRESSIONS_PUBLISHED_AS_THE_MODEL_DECLARES_THEM.contains(&expression) {
        return expression.to_owned();
    }
    if EXPRESSIONS_PUBLISHED_KEEPING_THE_OPENING_ANCHOR.contains(&expression) {
        return ::service_common::validation::unanchored_at_the_close(expression);
    }
    ::service_common::validation::unanchored_keeping_inner_anchors(expression)
}

/// The expressions this service publishes exactly as the model declares them, whole-value
/// anchors included.
///
/// The same kind of reference data about the SHAPE as
/// [`EXPRESSIONS_PUBLISHED_KEEPING_THE_OPENING_ANCHOR`], and read the same way: this
/// service's recorded refusal of a topic rule whose name is outside `com.amazonaws.iot#RuleName`,
/// `pattern ^[a-zA-Z0-9_]+$` (`smithy_query(query="shape",shape="RuleName")`), quotes the
/// expression with both anchors, where the registry's own names are quoted with neither.
///
/// A row is keyed on the EXPRESSION rather than on the shape id because a violation carries
/// the `@pattern` it broke and not the shape that declared it — the framework's walk reports
/// the expression — so a shape id cannot be read here at all. Two shapes declaring the same
/// expression are therefore published the same way; that is the whole collision this keying
/// admits, and `^[a-zA-Z0-9_]+$` is declared by `RuleName` alone in this model (every
/// `@pattern` of every operation input is listed in the crate's `OPERATIONS.md`, where that
/// expression appears only at `ruleName`).
///
/// The software package catalog's and the commands plane's own expressions are read the same
/// way: this service's recorded refusals of a package or a version named outside
/// `com.amazonaws.iot#PackageName` / `com.amazonaws.iot#VersionName`,
/// `pattern ^[a-zA-Z0-9-_.]+$` (`smithy_query(query="shape",shape="PackageName,VersionName")`),
/// and of a command listing filtered on a parameter name outside
/// `com.amazonaws.iot#CommandParameterName`, `pattern ^[.$a-zA-Z0-9_-]+$`
/// (`smithy_query(query="shape",shape="CommandParameterName")`), quote those expressions with
/// both anchors, against the recorded refusals of a command id, a thing name, a
/// domain-configuration name, a policy version id and a transfer's target account, which
/// quote theirs with neither. Each row holds for every member targeting a shape that declares
/// that expression, on every operation and in whatever binding.
const EXPRESSIONS_PUBLISHED_AS_THE_MODEL_DECLARES_THEM: &[&str] = &[
    "^[.$a-zA-Z0-9_-]+$",
    "^[a-zA-Z0-9-_.]+$",
    "^[a-zA-Z0-9_]+$",
];

/// The expressions this service publishes with the `^` that OPENS them kept and only the `$`
/// that closes them dropped.
///
/// Which rendering a shape is published with cannot be read off the text — every one of them
/// is spelled `^…$` in the model — so it is reference data about the SHAPE: this service's
/// recorded refusal of a managed job template asked for at a version outside
/// `com.amazonaws.iot#ManagedTemplateVersion`, `pattern ^[1-9]+.[0-9]+$`
/// (`smithy_query(query="shape",shape="ManagedTemplateVersion")`), quotes `^[1-9]+.[0-9]+`,
/// while its recorded refusals of a thing name, of a domain-configuration name, of a policy
/// version id and of a transfer's target account quote theirs with both anchors dropped. A row
/// here holds for every member targeting the shape that declares it, on every operation and in
/// whatever binding; an expression no row names is quoted with the whole-value pair dropped.
const EXPRESSIONS_PUBLISHED_KEEPING_THE_OPENING_ANCHOR: &[&str] = &["^[1-9]+.[0-9]+$"];

/// The members whose `@pattern` clause this service states WITHOUT the value that missed the
/// expression: the members a certificate, a policy, a certificate provider or a domain
/// configuration is addressed by, the id of a policy version and the account a certificate
/// transfer names.
///
/// A clause states the text the request submitted, so this list is the EXCEPTION and not the
/// rule, and which members are on it is reference data about the MEMBER rather than something
/// readable off the request or off the requirement: this service's recorded refusals of a
/// certificate id, of a policy name, of a certificate-provider name, of a
/// domain-configuration name and of a policy version id outside their expressions, and of a
/// transfer's target account outside both its expression and its bound, name the expression
/// alone, while its recorded refusals of a thing name, of a job id, of a mitigation-action
/// task id, of a command execution id, of a command id and of a software package's name
/// outside theirs quote what was submitted. A row here holds for every operation that carries
/// such a member, in whatever binding and against whatever expression that member's own type
/// declares; every other member is stated with the text the request sent.
const PATTERN_MEMBERS_STATED_WITHOUT_THE_REJECTED_VALUE: &[&str] = &[
    "certificateId",
    "certificateProviderName",
    "domainConfigurationName",
    "policyName",
    "policyVersionId",
    "targetAwsAccount",
];

/// The NUMERIC members whose `@range` clause this service states the rejected number beside:
/// the row count a paginated reader is asked for, under the one name this model gives that
/// member.
///
/// Like [`PATTERN_MEMBERS_STATED_WITHOUT_THE_REJECTED_VALUE`], which half of such a clause is
/// stated is reference data about the member rather than something readable off the request:
/// this
/// service's recorded refusal of a listing asked for more rows than `maxResults`'s maximum
/// quotes the number that was asked for, while its recorded refusals of a listing asked for
/// more than `pageSize`'s maximum and of a role alias's credential duration past its own
/// maximum name the bound alone. Both page-size members are `@range`-bound integers of the
/// same width
/// (`smithy_query(query="shape",shape="RegistryMaxResults,PageSize,MaxResults,TopicRuleDestinationMaxResults")`
/// are the types they target), so neither the class nor the bound tells them apart and the
/// decision is the member's own: a row here holds for every listing operation of every
/// resource family that carries that member and for either end of whatever bound its own type
/// declares — and a numeric member no row names, `pageSize` included, keeps the valueless
/// clause.
const NUMERIC_MEMBERS_STATED_WITH_THE_REJECTED_VALUE: &[&str] = &["maxResults"];

/// The members whose `@length` clause this service states WITHOUT the text that broke the
/// bound: the id a certificate is addressed by, the name a policy and the name a certificate
/// provider are addressed by, the function a certificate provider delegates to, the reason a
/// certificate transfer is refused with, and the account a certificate transfer names.
///
/// The exception to the same default, read off the same kind of reference datum as
/// [`PATTERN_MEMBERS_STATED_WITHOUT_THE_REJECTED_VALUE`]: this service's recorded refusal of a
/// transfer's target account, `length 12..12, pattern ^[0-9]+$`
/// (`smithy_query(query="operation",operation="TransferCertificate")`), states neither its
/// length clause nor its expression clause with a value, and so do its recorded refusals of a
/// certificate id past `CertificateId`'s fixed length and of a policy name past
/// `PolicyName`'s maximum
/// (`smithy_query(query="shape",shape="CertificateId,PolicyName")`), of a certificate-provider
/// name past `CertificateProviderName`'s maximum, of the function ARN it delegates to past
/// `CertificateProviderFunctionArn`'s and of a transfer's reject reason past `Message`'s
/// (`smithy_query(query="shape",shape="CertificateProviderName,CertificateProviderFunctionArn,Message")`:
/// `length 1..128`, `length 0..2048` and `length 0..128`), while its recorded
/// refusals of a
/// thing name, a thing type name, a job id, a job template's id, a managed job template's
/// name, a task id, a command execution id, an audit finding's id, a cancellation reason code,
/// a destination confirmation token, a mitigation action's name and an audit suppression's
/// description past their own bounds all quote the text that broke them. A row here holds for
/// every operation that carries such a member, in whatever binding and at either end of
/// whatever bound its own type declares; every other string member is stated with the text the
/// request sent.
const LENGTH_BOUND_MEMBERS_STATED_WITHOUT_THE_REJECTED_VALUE: &[&str] = &[
    "certificateId",
    "certificateProviderName",
    "lambdaFunctionArn",
    "policyName",
    "rejectReason",
    "targetAwsAccount",
];

/// The members whose ENUMERATED-set clause this service states with NO value, each beside the
/// value set of the enumerated TYPE it is stated that way for: the status a registration of a
/// certificate PROPOSES and the status an update moves a DOMAIN CONFIGURATION to, each under
/// the one name this model gives it and against its own type's set.
///
/// The enumerated class is the one whose requirement is a set of admissible values, which
/// every other member of this service is stated BESIDE the value that was rejected — a log
/// target type outside its set, a certificate status an update would move a certificate TO
/// (`newStatus`), a command execution's status a listing filters on, a job execution's status
/// a listing of a job's or a thing's executions filters on — and this service's
/// recorded refusals of a `status` outside `CertificateStatus` and of a
/// `domainConfigurationStatus` outside `DomainConfigurationStatus`
/// (`smithy_query(query="shape",shape="DomainConfigurationStatus")`: `ENABLED`, `DISABLED`)
/// state the advertised set alone.
/// Which half such a clause states is therefore the same kind of reference data about the
/// MEMBER the three lists above hold, held for the member AND the type it targets rather than
/// for the member name alone: ONE member name is bound to a different enumerated type on
/// different planes of this service (`status` targets `CertificateStatus` where a certificate
/// is registered and `CommandExecutionStatus` where command executions are listed,
/// `smithy_query(query="shape",shape="CertificateStatus,CommandExecutionStatus")`), and ONE
/// type is carried by members stated differently, so neither half of the key determines the
/// decision on its own. A row holds for every operation that carries that member at that type
/// — both registration paths of the certificate plane, and every operation that moves a domain
/// configuration's status — and every other member, and the same
/// member at another type, keeps the value the request submitted.
const ENUM_MEMBERS_STATED_WITHOUT_THE_REJECTED_VALUE: &[(&str, &[&str])] = &[
    (
        "domainConfigurationStatus",
        crate::ops::types::shared_types::DOMAIN_CONFIGURATION_STATUS_VALUES,
    ),
    (
        "status",
        crate::ops::types::shared_types::CERTIFICATE_STATUS_VALUES,
    ),
];

/// The members an ABSENT-member clause of this service states with NO value, where every
/// other absent member is stated with the `null` the validating walk read for it.
///
/// A member the request did not carry is a null wherever the walk looked for it, so the
/// clause states that null — `Value null at '<member path>' failed to satisfy constraint:
/// Member must not be null` — whether the member sits inside a shape the request carried or
/// at the level the request binds itself. This list is the EXCEPTION, and which members are
/// on it is reference data about the MEMBER, read off the same kind of recording the four
/// lists above are: this service's recorded refusal of a policy created without its document
/// states `Value at 'policyDocument'` with no value token at all, while its recorded refusals
/// of a bulk thing registration started without the template body it provisions from, or
/// without the bucket or the key of its input file, state that null. A row here holds for
/// every operation that carries such a member, in whatever binding, and a member no row names
/// states the walk's null — so a `@required` member this service gains is stated the way AWS
/// states one without a row being added for it.
const MEMBERS_STATED_WITHOUT_THE_WALKS_NULL: &[&str] = &["policyDocument"];

/// Whether the set a clause's requirement advertises is the set `declared` holds, whatever
/// ORDER each is in: the admissible values are stated in the order this service's front door
/// walks its table of them ([`as_this_service_states`]), which is neither the declaration
/// order nor a sorted one, so a type is recognised by the values themselves.
fn advertises_the_value_set(declared: &[&str], advertised: &[String]) -> bool {
    declared.len() == advertised.len()
        && declared
            .iter()
            .all(|value| advertised.iter().any(|stated| stated == value))
}

/// The member a violation's path names, with any enclosing structures dropped: a listing's
/// row count is bound to the query string and so arrives at the top level, while the walk
/// states a nested member as `<parent>.<member>`, and it is the MEMBER that carries the
/// reference datum above.
fn member_of(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// Whether `path` names a member reached INSIDE a shape the request carried — a member of a
/// structure the request submitted, or of one the walk stepped into through a collection
/// element — rather than a member the request binds directly.
///
/// The validating walk names a member the request binds by itself (a body member at the top
/// level, a URI label, a query parameter) by that member alone, and spells every member below
/// that level under the steps it was reached by — `<enclosing>.…<member>`, a collection step
/// written as the element's position and the `member` keyword. The presence of an enclosing
/// step is therefore the whole of this reading, and it is a fact about where the MODEL binds
/// the member rather than about the request: every member of a given shape is reached the same
/// way on every operation that carries that shape.
fn reached_inside_a_carried_shape(path: &str) -> bool {
    path.contains('.')
}

/// Whether the clause for `violation` states no value: it is a member the request did not
/// carry at a position the request itself binds; it fell outside the `@pattern` or the
/// `@length` of one of the few members this service states the expression or the bound alone
/// for, or outside the `@range` of a member it does not publish the number with, or it is a
/// value outside a set this service advertises alone; the value half the framework stored is
/// the validating walk's own SUMMARY of a COLLECTION rather than anything a caller sent; or it
/// is one this service never discloses.
///
/// What a clause states by default is the value the REQUEST submitted, for a string outside
/// its expression as for one outside its length bound: the member name, the bound and the
/// expression all come from the model, so the submitted text is the one part of the sentence
/// a caller cannot reconstruct, and the member classes whose recorded refusals name the
/// requirement alone are held as the two exception lists
/// ([`PATTERN_MEMBERS_STATED_WITHOUT_THE_REJECTED_VALUE`],
/// [`LENGTH_BOUND_MEMBERS_STATED_WITHOUT_THE_REJECTED_VALUE`]). The `@range` class runs the
/// other way round — the number is withheld except for the members
/// [`NUMERIC_MEMBERS_STATED_WITH_THE_REJECTED_VALUE`] names — and so does the enumerated
/// class, whose set the framework already states beside the rejected value and which this
/// service withholds for the two members at the two enumerated types it advertises alone
/// ([`ENUM_MEMBERS_STATED_WITHOUT_THE_REJECTED_VALUE`]).
/// This is therefore asked about the VIOLATION and not about its member path alone: one
/// member path states its value for one requirement and withholds it for another of the very
/// same type.
///
/// A `@length` broken by a COLLECTION is the one case where the stored value half is no
/// caller's text at all: the walk renders a size it counted (`<n> items`, `<n> entries`) in
/// place of a value it cannot spell, so the clause states the collection the request carried
/// where a layer holding that request restored it — `quoting_a_collection` names those member
/// paths — and the requirement alone where nobody could restore it, rather than a size nobody
/// submitted. That reading is the shared one
/// ([`::service_common::validation_message::submitted_collection`], which owns the one
/// collision it accepts); the walk's summary of a BLOB is NOT read here, because telling it
/// from a caller's own text of the same spelling needs the KIND of shape that broke the bound,
/// which a violation does not carry — the shared collecting walk is where that would be added.
fn states_no_value(violation: &Violation, quoting_a_collection: &HashSet<String>) -> bool {
    let withheld_by_class = match &violation.kind {
        // The expression comes from the model and the value that missed it from the request,
        // so the clause states that value — except at the few members whose recorded refusals
        // name the expression alone.
        ViolationKind::Pattern(_) => PATTERN_MEMBERS_STATED_WITHOUT_THE_REJECTED_VALUE
            .contains(&member_of(&violation.path)),
        // A member the request did not carry is a null wherever the walk looked for it, so the
        // clause states that null — inside a shape the request carried, and at the level the
        // request binds itself alike — which is what this service's recorded refusals of a
        // rule action without the role it assumes and of a bulk thing registration without the
        // template body it provisions from show. The few members whose own recorded refusals
        // state no value at all are the exception
        // ([`MEMBERS_STATED_WITHOUT_THE_WALKS_NULL`]), and a member below the level the
        // request binds is never one of them: inside a value the request submitted the absent
        // member is a null OF that value.
        ViolationKind::MissingRequiredMember => {
            !reached_inside_a_carried_shape(&violation.path)
                && MEMBERS_STATED_WITHOUT_THE_WALKS_NULL.contains(&member_of(&violation.path))
        }
        // A numeric bound already states the interval the value had to lie in, so for most
        // members the number that fell outside it says the same thing twice, exactly as the
        // text that broke a length bound does. The member a listing's row count is asked for
        // through is the one this service's recordings state the asked-for number beside.
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_) => {
            !NUMERIC_MEMBERS_STATED_WITH_THE_REJECTED_VALUE.contains(&member_of(&violation.path))
        }
        // The text that broke a length bound is the caller's own, so the clause states it —
        // except at the members whose recorded refusals name the bound alone. A COLLECTION has
        // no such text: the walk stored the size it counted, so that clause states the
        // collection a layer holding the request restored and nothing otherwise.
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_) => {
            if ::service_common::validation_message::submitted_collection(violation).is_some() {
                !quoting_a_collection.contains(&violation.path)
            } else {
                LENGTH_BOUND_MEMBERS_STATED_WITHOUT_THE_REJECTED_VALUE
                    .contains(&member_of(&violation.path))
            }
        }
        // The classes whose requirement is a SET of admissible values, or the elements
        // themselves, are stated BESIDE the value they rejected — except for the member
        // whose set this service advertises alone, at the enumerated type it advertises it
        // alone for ([`ENUM_MEMBERS_STATED_WITHOUT_THE_REJECTED_VALUE`]).
        ViolationKind::EnumValue(advertised) => ENUM_MEMBERS_STATED_WITHOUT_THE_REJECTED_VALUE
            .iter()
            .any(|(member, declared)| {
                *member == member_of(&violation.path)
                    && advertises_the_value_set(declared, advertised)
            }),
        ViolationKind::UniqueItems => false,
        // `ViolationKind` is `#[non_exhaustive]`, so a class the framework gains cannot be
        // named here: until this service's recordings say otherwise it keeps the framework's
        // own value half, which is the value the request submitted.
        _ => false,
    };
    withheld_by_class || violation.sensitive
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `kind` at `path`, holding `value`.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: value.map(str::to_owned),
            sensitive: false,
        }
    }

    /// RULE: a member the request did not carry is stated with the `null` the walk read for it
    /// wherever the walk looked — inside a structure or a collection element the request
    /// carried, and at the level the request binds itself alike — except at the few members
    /// whose own recorded refusals state no value at all; a STRING outside its `@pattern` or
    /// outside
    /// either end of its `@length` is stated WITH the text the request submitted, except at
    /// the few members whose recorded refusals name the expression or the bound alone; a
    /// member outside the `@range` of a member this service does not publish with the
    /// rejected number is stated with NO value, while the member a listing's row count is
    /// asked for through is stated with it; a COLLECTION outside its `@length` is stated with
    /// the collection
    /// itself where the walk's summary determines it and with no value where nothing can
    /// restore it; every other constraint class states the value the request submitted,
    /// except the sets this service advertises alone; a `@pattern` is quoted without
    /// the whole-value anchors a model wraps it in, unless what they enclose carries an
    /// anchor of its own or the expression is one this service publishes as declared, in which
    /// case the model's own text is quoted; and the envelope carries the error count except
    /// over the one member and class stated without it.
    #[test]
    fn each_withheld_class_states_no_value_and_an_absent_nested_member_states_null() {
        // The rows span the classes the framework reports: an absent member the request
        // binds itself whose own recordings state no value, one it binds itself that states
        // the walk's null, and
        // two absent members reached inside a shape it carried (one a
        // structure member, one reached through a list element), a value
        // outside a pattern (stated with the text that missed it — one against an
        // expression that anchors its own branches and three against expressions this service
        // publishes as the model declares them — and one of a member stated without it),
        // one past each end of a length bound of a member stated with its text, one of the
        // member stated without it and one of the member stated without the error count, one
        // past each end of a range bound of a member stated
        // without its value and one of a member stated with it, and one outside an
        // enumerated set.
        let rows = [
            (
                "a member the request binds itself whose clause states no value",
                violation("policyDocument", ViolationKind::MissingRequiredMember, None),
                "1 validation error detected: Value at 'policyDocument' failed to satisfy \
                 constraint: Member must not be null",
            ),
            (
                // Every other member at that same level states the null the walk read.
                "a member the request binds itself whose clause states the walk's null",
                violation("templateBody", ViolationKind::MissingRequiredMember, None),
                "1 validation error detected: Value null at 'templateBody' failed to satisfy \
                 constraint: Member must not be null",
            ),
            (
                // Below the level the request binds, the absent member is a null OF the
                // structure the request carried, and the clause states it.
                "a member of a structure the request carried",
                violation(
                    "logTarget.targetType",
                    ViolationKind::MissingRequiredMember,
                    None,
                ),
                "1 validation error detected: Value null at 'logTarget.targetType' failed to \
                 satisfy constraint: Member must not be null",
            ),
            (
                // The same, reached through a collection ELEMENT: the walk's path carries
                // the element's position and the `member` step, and the clause states the
                // null all the same.
                "a member of a structure inside a list element",
                violation(
                    "topicRulePayload.actions.1.member.dynamoDBv2.roleArn",
                    ViolationKind::MissingRequiredMember,
                    None,
                ),
                "1 validation error detected: Value null at \
                 'topicRulePayload.actions.1.member.dynamoDBv2.roleArn' failed to satisfy \
                 constraint: Member must not be null",
            ),
            (
                // A registry NAME is quoted beside the expression it missed: the same
                // expression covers a thing, a thing group, a thing type and a billing
                // group, so this row stands for all four.
                "a registry name outside its expression",
                violation(
                    "thingName",
                    ViolationKind::Pattern("^[a-zA-Z0-9:_-]+$".to_owned()),
                    Some("not a thing name"),
                ),
                "1 validation error detected: Value 'not a thing name' at 'thingName' \
                 failed to satisfy constraint: Member must satisfy regular expression \
                 pattern: [a-zA-Z0-9:_-]+",
            ),
            (
                // The exception: a domain configuration's name is one of the members whose
                // recorded refusal names the expression alone.
                "a member stated without the value that missed its pattern",
                violation(
                    "domainConfigurationName",
                    ViolationKind::Pattern("^[\\w.-]+$".to_owned()),
                    Some("IoT:reserved"),
                ),
                "1 validation error detected: Value at 'domainConfigurationName' \
                 failed to satisfy constraint: Member must satisfy regular expression \
                 pattern: [\\w.-]+",
            ),
            (
                // An expression whose own BRANCHES carry the anchors: the pair at the two
                // ends of the text belongs to those branches, so the expression is quoted as
                // the model declares it, with the value that missed it beside it.
                "a day of month outside its expression",
                violation(
                    "dayOfMonth",
                    ViolationKind::Pattern(
                        "^([1-9]|[12][0-9]|3[01])$|^LAST$".to_owned(),
                    ),
                    Some("99"),
                ),
                "1 validation error detected: Value '99' at 'dayOfMonth' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: \
                 ^([1-9]|[12][0-9]|3[01])$|^LAST$",
            ),
            (
                // Every member carrying `^[a-zA-Z0-9_-]+$` is stated the same way, whichever
                // plane addresses a run, an execution or a definition by it.
                "a task id outside its expression",
                violation(
                    "taskId",
                    ViolationKind::Pattern("^[a-zA-Z0-9_-]+$".to_owned()),
                    Some("mtask.v2"),
                ),
                "1 validation error detected: Value 'mtask.v2' at 'taskId' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_-]+",
            ),
            (
                "an execution id outside its expression",
                violation(
                    "executionId",
                    ViolationKind::Pattern("^[a-zA-Z0-9_-]+$".to_owned()),
                    Some("exec.v2"),
                ),
                "1 validation error detected: Value 'exec.v2' at 'executionId' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: \
                 [a-zA-Z0-9_-]+",
            ),
            (
                "a command id outside the very same expression",
                violation(
                    "commandId",
                    ViolationKind::Pattern("^[a-zA-Z0-9_-]+$".to_owned()),
                    Some("cmd.v2"),
                ),
                "1 validation error detected: Value 'cmd.v2' at 'commandId' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_-]+",
            ),
            (
                // The expressions this service publishes as the model declares them, both
                // anchors kept: the software package catalog's names and the parameter name a
                // command listing filters on.
                "a package name outside its expression",
                violation(
                    "packageName",
                    ViolationKind::Pattern("^[a-zA-Z0-9-_.]+$".to_owned()),
                    Some("probe:package"),
                ),
                "1 validation error detected: Value 'probe:package' at 'packageName' failed \
                 to satisfy constraint: Member must satisfy regular expression pattern: \
                 ^[a-zA-Z0-9-_.]+$",
            ),
            (
                "a version name outside the very same expression",
                violation(
                    "versionName",
                    ViolationKind::Pattern("^[a-zA-Z0-9-_.]+$".to_owned()),
                    Some("probe:version"),
                ),
                "1 validation error detected: Value 'probe:version' at 'versionName' failed \
                 to satisfy constraint: Member must satisfy regular expression pattern: \
                 ^[a-zA-Z0-9-_.]+$",
            ),
            (
                "a command parameter name outside its expression",
                violation(
                    "commandParameterName",
                    ViolationKind::Pattern("^[.$a-zA-Z0-9_-]+$".to_owned()),
                    Some("probe!level"),
                ),
                "1 validation error detected: Value 'probe!level' at 'commandParameterName' \
                 failed to satisfy constraint: Member must satisfy regular expression \
                 pattern: ^[.$a-zA-Z0-9_-]+$",
            ),
            (
                "a member past its length maximum",
                violation("thingName", ViolationKind::MaxLength(128), Some("tttt")),
                "1 validation error detected: Value 'tttt' at 'thingName' failed to satisfy \
                 constraint: Member must have length less than or equal to 128",
            ),
            (
                // The one member and class this service states under the UNCOUNTED envelope,
                // at either end of the bound; the SAME member outside its expression, two
                // rows above, carries the counted one.
                "a command id past its length maximum",
                violation(
                    "commandId",
                    ViolationKind::MaxLength(64),
                    Some("cmd-past-the-bound"),
                ),
                "Validation error detected: Value 'cmd-past-the-bound' at 'commandId' failed \
                 to satisfy constraint: Member must have length less than or equal to 64",
            ),
            (
                "a command id short of its length minimum",
                violation("commandId", ViolationKind::MinLength(1), Some("")),
                "Validation error detected: Value '' at 'commandId' failed to satisfy \
                 constraint: Member must have length greater than or equal to 1",
            ),
            (
                // Another member of the SAME plane past its own bound keeps the counted
                // envelope, so the row above is about the member and not about the plane.
                "a command parameter name past its length maximum",
                violation(
                    "commandParameterName",
                    ViolationKind::MaxLength(192),
                    Some("probe-level"),
                ),
                "1 validation error detected: Value 'probe-level' at 'commandParameterName' \
                 failed to satisfy constraint: Member must have length less than or equal to \
                 192",
            ),
            (
                // The members the CERTIFICATE and POLICY planes are addressed by are stated
                // without the text that broke their bound, at either class: a policy name
                // past its maximum here, a certificate id past its fixed length below.
                "a policy name past its length maximum",
                violation("policyName", ViolationKind::MaxLength(128), Some("pppp")),
                "1 validation error detected: Value at 'policyName' failed to satisfy \
                 constraint: Member must have length less than or equal to 128",
            ),
            (
                "a certificate id past its fixed length",
                violation(
                    "certificateId",
                    ViolationKind::MaxLength(64),
                    Some(&"a".repeat(65)),
                ),
                "1 validation error detected: Value at 'certificateId' failed to satisfy \
                 constraint: Member must have length less than or equal to 64",
            ),
            (
                // The name a certificate PROVIDER is addressed by is stated without its text
                // at the length class as at the expression class below.
                "a certificate provider name past its length maximum",
                violation(
                    "certificateProviderName",
                    ViolationKind::MaxLength(128),
                    Some(&"c".repeat(129)),
                ),
                "1 validation error detected: Value at 'certificateProviderName' failed to \
                 satisfy constraint: Member must have length less than or equal to 128",
            ),
            (
                // The free-text reason a certificate transfer is REFUSED with, the other
                // member whose recorded refusal names its bound alone.
                "a transfer reject reason past its length maximum",
                violation(
                    "rejectReason",
                    ViolationKind::MaxLength(128),
                    Some(&"r".repeat(129)),
                ),
                "1 validation error detected: Value at 'rejectReason' failed to satisfy \
                 constraint: Member must have length less than or equal to 128",
            ),
            (
                // The same members outside their EXPRESSIONS, the other class the two lists
                // cover: one addressed through a certificate, one through a policy and one
                // through a certificate provider.
                "a certificate id outside its expression",
                violation(
                    "certificateId",
                    ViolationKind::Pattern("^(0x)?[a-fA-F0-9]+$".to_owned()),
                    Some("9629f4a110287117ad3d2d237f827a99524b81e220acb6f5a09ab8dfd818ec5g"),
                ),
                "1 validation error detected: Value at 'certificateId' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: \
                 (0x)?[a-fA-F0-9]+",
            ),
            (
                "a policy name outside its expression",
                violation(
                    "policyName",
                    ViolationKind::Pattern("^[\\w+=,.@-]+$".to_owned()),
                    Some("policy!"),
                ),
                "1 validation error detected: Value at 'policyName' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: [\\w+=,.@-]+",
            ),
            (
                "a certificate provider name outside its expression",
                violation(
                    "certificateProviderName",
                    ViolationKind::Pattern("^[\\w=,@-]+$".to_owned()),
                    Some("provider!"),
                ),
                "1 validation error detected: Value at 'certificateProviderName' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: \
                 [\\w=,@-]+",
            ),
            (
                // The exception at the other end of a bound: a transfer's target account is
                // the member whose recorded refusal names the bound alone.
                "a member stated without the text short of its length minimum",
                violation("targetAwsAccount", ViolationKind::MinLength(12), Some("12345")),
                "1 validation error detected: Value at 'targetAwsAccount' failed to satisfy \
                 constraint: Member must have length greater than or equal to 12",
            ),
            (
                // The id of a TASK, under the one name this model gives it, so this row
                // stands for the bulk thing-provisioning task and for the audit and
                // mitigation-action runs alike — at either end of whatever bound their own
                // id types declare.
                "a task id past its length maximum",
                violation(
                    "taskId",
                    ViolationKind::MaxLength(40),
                    Some("01234567890123456789012345678901234567890"),
                ),
                "1 validation error detected: Value '01234567890123456789012345678901234567890' \
                 at 'taskId' failed to satisfy constraint: Member must have length less than \
                 or equal to 40",
            ),
            (
                "a task id short of its length minimum",
                violation("taskId", ViolationKind::MinLength(1), Some("")),
                "1 validation error detected: Value '' at 'taskId' failed to satisfy \
                 constraint: Member must have length greater than or equal to 1",
            ),
            (
                // The id and the name a TEMPLATE catalog of this service is addressed by
                // are stated the same way, so these two rows stand for every operation that
                // addresses the account's job templates or the managed catalog.
                "a job template id past its length maximum",
                violation(
                    "jobTemplateId",
                    ViolationKind::MaxLength(64),
                    Some("template-past-the-bound"),
                ),
                "1 validation error detected: Value 'template-past-the-bound' at \
                 'jobTemplateId' failed to satisfy constraint: Member must have length less \
                 than or equal to 64",
            ),
            (
                "a managed job template name past its length maximum",
                violation(
                    "templateName",
                    ViolationKind::MaxLength(64),
                    Some("managed-past-the-bound"),
                ),
                "1 validation error detected: Value 'managed-past-the-bound' at \
                 'templateName' failed to satisfy constraint: Member must have length less \
                 than or equal to 64",
            ),
            (
                "a member past its range maximum",
                violation(
                    "credentialDurationSeconds",
                    ViolationKind::MaxValue("43200".to_owned()),
                    Some("46800"),
                ),
                "1 validation error detected: Value at 'credentialDurationSeconds' \
                 failed to satisfy constraint: Member must have value less than or equal to \
                 43200",
            ),
            (
                "a member short of its range minimum",
                violation(
                    "credentialDurationSeconds",
                    ViolationKind::MinValue("900".to_owned()),
                    Some("899"),
                ),
                "1 validation error detected: Value at 'credentialDurationSeconds' \
                 failed to satisfy constraint: Member must have value greater than or equal \
                 to 900",
            ),
            (
                // The member a listing's row count is asked for through is the one numeric
                // member class stated WITH the number that was asked for, at either end of
                // its bound.
                "a maxResults past its range maximum",
                violation(
                    "maxResults",
                    ViolationKind::MaxValue("250".to_owned()),
                    Some("251"),
                ),
                "1 validation error detected: Value '251' at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to 250",
            ),
            (
                "a maxResults short of its range minimum",
                violation(
                    "maxResults",
                    ViolationKind::MinValue("1".to_owned()),
                    Some("0"),
                ),
                "1 validation error detected: Value '0' at 'maxResults' failed to satisfy \
                 constraint: Member must have value greater than or equal to 1",
            ),
            (
                // The OTHER name this model gives a listing's row count names the bound
                // alone, at either end of it: the decision is the member's own and not the
                // class's.
                "a pageSize past its range maximum",
                violation(
                    "pageSize",
                    ViolationKind::MaxValue("250".to_owned()),
                    Some("251"),
                ),
                "1 validation error detected: Value at 'pageSize' failed to satisfy \
                 constraint: Member must have value less than or equal to 250",
            ),
            (
                "a pageSize short of its range minimum",
                violation("pageSize", ViolationKind::MinValue("1".to_owned()), Some("0")),
                "1 validation error detected: Value at 'pageSize' failed to satisfy \
                 constraint: Member must have value greater than or equal to 1",
            ),
            (
                // A member outside its value set keeps the value the request submitted,
                // except at the status a registration proposes, whose clause states the
                // advertised set alone — the row for which is the enumerated-class table
                // below, where the sets are the types' own.
                "a member outside its value set",
                violation(
                    "newStatus",
                    ViolationKind::EnumValue(vec!["ACTIVE".to_owned()]),
                    Some("MAYBE"),
                ),
                "1 validation error detected: Value 'MAYBE' at 'newStatus' failed to satisfy \
                 constraint: Member must satisfy enum value set: [ACTIVE]",
            ),
            (
                // The one member AT the one enumerated type whose clause states the set
                // alone: the status a registration PROPOSES, against `CertificateStatus`'s
                // own value set as this crate declares it. The ORDER the set is listed in is
                // the front door's own and is pinned by the suite that drives the wire path
                // (`tests/all/client_error_response_wording.rs`); what this row states is the
                // value half ahead of it.
                "the status a registration proposes outside its value set",
                violation(
                    "status",
                    ViolationKind::EnumValue(
                        crate::ops::types::shared_types::CERTIFICATE_STATUS_VALUES
                            .iter()
                            .map(|value| (*value).to_owned())
                            .collect(),
                    ),
                    Some("MAYBE"),
                ),
                "1 validation error detected: Value at 'status' failed to satisfy \
                 constraint: Member must satisfy enum value set: [TRANSITION_TO_TRUST_CHAIN, \
                 ACTIVE, REGISTER_INACTIVE, INACTIVE, PENDING_TRANSFER, REVOKED, \
                 PENDING_ACTIVATION]",
            ),
            (
                // The SAME member name at ANOTHER enumerated type: a command execution's
                // status is stated beside the value that was rejected, so the row above is
                // about the member and the type together and not about the name `status`.
                "a command execution status outside its value set",
                violation(
                    "status",
                    ViolationKind::EnumValue(
                        crate::ops::types::shared_types::COMMAND_EXECUTION_STATUS_VALUES
                            .iter()
                            .map(|value| (*value).to_owned())
                            .collect(),
                    ),
                    Some("CANCELED"),
                ),
                "1 validation error detected: Value 'CANCELED' at 'status' failed to satisfy \
                 constraint: Member must satisfy enum value set: [SUCCEEDED, TIMED_OUT, \
                 IN_PROGRESS, CREATED, FAILED, REJECTED]",
            ),
            (
                // The walk summarises an empty list as `0 items`, which no caller sent;
                // the clause states the collection itself.
                "an empty list at a member whose length has a minimum",
                violation(
                    "mandatoryParameters",
                    ViolationKind::MinLength(1),
                    Some("0 items"),
                ),
                "1 validation error detected: Value '[]' at 'mandatoryParameters' failed to \
                 satisfy constraint: Member must have length greater than or equal to 1",
            ),
            (
                "an empty map at a member whose length has a minimum",
                violation(
                    "tokenSigningPublicKeys",
                    ViolationKind::MinLength(1),
                    Some("0 entries"),
                ),
                "1 validation error detected: Value '{}' at 'tokenSigningPublicKeys' failed \
                 to satisfy constraint: Member must have length greater than or equal to 1",
            ),
            (
                // A collection the summary does not determine: the elements are not here,
                // so the clause states the requirement and no value rather than a size
                // nobody submitted.
                "a list past its length maximum",
                violation("queries", ViolationKind::MaxLength(1), Some("2 items")),
                "1 validation error detected: Value at 'queries' failed to satisfy \
                 constraint: Member must have length less than or equal to 1",
            ),
            (
                // `LogTargetType`, declared DEFAULT, THING_GROUP, CLIENT_ID, SOURCE_IP,
                // PRINCIPAL_ID (`smithy_query(query="shape",shape="LogTargetType")`), is
                // stated in its hash table's bucket order — 1, 11, 12, 14, 15 — which is
                // neither the declaration order nor the alphabetical one.
                "a member outside a value set of several members",
                violation(
                    "targetType",
                    ViolationKind::EnumValue(vec![
                        "DEFAULT".to_owned(),
                        "THING_GROUP".to_owned(),
                        "CLIENT_ID".to_owned(),
                        "SOURCE_IP".to_owned(),
                        "PRINCIPAL_ID".to_owned(),
                    ]),
                    Some("NOT_A_REAL_TYPE"),
                ),
                "1 validation error detected: Value 'NOT_A_REAL_TYPE' at 'targetType' failed \
                 to satisfy constraint: Member must satisfy enum value set: [DEFAULT, \
                 SOURCE_IP, PRINCIPAL_ID, THING_GROUP, CLIENT_ID]",
            ),
        ];

        for (case, violation, expected) in rows {
            let stated = refused(&Refusal::Invalid(vec![violation]))
                .unwrap_or_else(|| panic!("case {case:?}: expected a stated refusal"));
            assert_eq!(
                stated.code,
                super::super::INVALID_REQUEST_EXCEPTION,
                "case {case:?}: expected this service's own refusal class, got {:?}",
                stated.code
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// One row of the enumerated-class table: the case, the member the model binds, the
    /// values its type declares, the value the request sent, and whether the clause states
    /// that value.
    struct EnumCase {
        case: &'static str,
        member_path: &'static str,
        declared: &'static [&'static str],
        submitted: &'static str,
        states_the_value: bool,
    }

    /// RULE: a value outside an enumerated set is refused with the rejected value quoted
    /// beside the set it had to be in; the members whose recorded refusals state the set
    /// ALONE are read off the enumerated TYPE the member targets and not off the member's
    /// bare name, so one name bound to two enums is stated each way.
    ///
    /// The rows differ along what the rule generalises over: the member name, the type it
    /// targets (including the one member name this model binds to two different enums),
    /// the size of the value set, and the value the request sent.
    #[test]
    fn the_enum_clause_quotes_the_value_except_for_the_type_it_is_withheld_for() {
        // The value sets are this crate's own declarations of the model's enumerated types
        // (`crate::ops::types::shared_types`), so a model revision moves the rows with it.
        use crate::ops::types::shared_types::{
            CERTIFICATE_STATUS_VALUES as CERTIFICATE_STATUS,
            DOMAIN_CONFIGURATION_STATUS_VALUES as DOMAIN_CONFIGURATION_STATUS,
            JOB_EXECUTION_STATUS_VALUES as JOB_EXECUTION_STATUS,
            LOG_TARGET_TYPE_VALUES as LOG_TARGET_TYPE,
        };

        let rows: [EnumCase; 6] = [
            EnumCase {
                // The other member whose recorded refusal names the advertised set alone,
                // at a type of two values against the certificate status type's seven.
                case: "the status an update moves a domain configuration to",
                member_path: "domainConfigurationStatus",
                declared: DOMAIN_CONFIGURATION_STATUS,
                submitted: "PAUSED",
                states_the_value: false,
            },
            EnumCase {
                // The one member whose recorded refusal names the advertised set alone.
                case: "the status a certificate registration proposes",
                member_path: "status",
                declared: CERTIFICATE_STATUS,
                submitted: "MAYBE",
                states_the_value: false,
            },
            EnumCase {
                // The SAME member name against another type: a Jobs listing's filter,
                // whose recorded refusal quotes what was asked for.
                case: "the status a job-execution listing filters by",
                member_path: "status",
                declared: JOB_EXECUTION_STATUS,
                submitted: "ACTIVE",
                states_the_value: true,
            },
            EnumCase {
                case: "the status an update moves a certificate to",
                member_path: "newStatus",
                declared: CERTIFICATE_STATUS,
                submitted: "MAYBE",
                states_the_value: true,
            },
            EnumCase {
                case: "a log target type",
                member_path: "targetType",
                declared: LOG_TARGET_TYPE,
                submitted: "NOT_A_REAL_TYPE",
                states_the_value: true,
            },
            EnumCase {
                case: "a job-execution status reached inside a carried shape",
                member_path: "jobExecutionSummary.status",
                declared: JOB_EXECUTION_STATUS,
                submitted: "NOT_A_STATUS",
                states_the_value: true,
            },
        ];

        for EnumCase {
            case,
            member_path,
            declared,
            submitted,
            states_the_value,
        } in rows
        {
            let stated = refused(&Refusal::Invalid(vec![violation(
                member_path,
                ViolationKind::EnumValue(declared.iter().map(|value| (*value).to_owned()).collect()),
                Some(submitted),
            )]))
            .unwrap_or_else(|| panic!("case {case:?}: expected a stated refusal"));
            // The set is listed in the order the front door walks its table in, which is
            // the shared reading of it and belongs to the TYPE.
            let set =
                ::service_common::validation_message::hashed_enum_order(declared).join(", ");
            let value_half = if states_the_value {
                format!("Value '{submitted}' ")
            } else {
                "Value ".to_string()
            };
            let expected = format!(
                "1 validation error detected: {value_half}at '{member_path}' failed to satisfy \
                 constraint: Member must satisfy enum value set: [{set}]"
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: a refusal that is no constraint violation keeps the framework's own wording.
    #[test]
    fn a_refusal_that_is_no_constraint_violation_is_left_alone() {
        for (case, refusal) in [
            ("no violations at all", Refusal::Invalid(Vec::new())),
            ("an unauthenticated caller", Refusal::Unauthenticated),
        ] {
            assert!(
                refused(&refusal).is_none(),
                "case {case:?}: expected the framework's own wording to stand"
            );
        }
    }
}
