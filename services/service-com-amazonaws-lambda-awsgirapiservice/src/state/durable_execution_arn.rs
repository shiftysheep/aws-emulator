// SPDX-License-Identifier: CC0-1.0

//! How a `DurableExecutionArn` is READ, and the answers a value that addresses no execution of
//! this endpoint gets.
//!
//! # The rule this module implements
//!
//! The operations of the durable-execution API date address ONE execution by a single
//! composite identifier — `<function-arn>:<version>/durable-execution/<name>/<id>`, the one
//! form the model's `DurableExecutionArn` pattern admits — so the value is read as a REQUEST
//! first and as a resource second, and the things that can be wrong with it are different
//! answers:
//!
//! * the value does not READ as that identifier — it does not split into the parts the
//!   identifier composes, or one of those parts is outside the form or the width the model
//!   declares for the thing that part names (the Region field naming no Region among them) — so
//!   there is nothing here to address a resource
//!   with: a parameter violation that QUOTES the value back
//!   ([`invalid_durable_execution_arn_message`]), stated before anything is looked up;
//! * the value reads as that identifier and names a PARTITION this endpoint does not serve:
//!   a parameter violation worded as the fixed sentence that carries nothing of the request
//!   ([`INVALID_DURABLE_EXECUTION_ARN_MESSAGE`]);
//! * the FUNCTION the identifier names is not one this account holds at the version it names —
//!   or is not a DURABLE function at that version, which holds no durable execution either:
//!   the missing resource is the function, named with the whole sentence this API date gives
//!   it ([`DURABLE_FUNCTION_NOT_FOUND_MESSAGE`], the same one
//!   `ListDurableExecutionsByFunction` answers for a `FunctionName` that resolves to nothing);
//! * the function is held and holds no such execution: the missing resource is the execution
//!   ([`DURABLE_EXECUTION_DOES_NOT_EXIST_MESSAGE`]).
//!
//! Only the FIRST of them carries anything of the request: the value a caller sent is the one
//! thing that tells which of several handles was the one refused, so a refusal AWS words from
//! the handle's own text — its parts and their widths — quotes it. The other three are fixed
//! text naming the parameter or the resource that is missing and nothing else.
//!
//! Which modelled error each operation answers them with is the operation's own: the reads
//! and the lifecycle moves carry `ResourceNotFoundException` for the two absent resources,
//! while `CheckpointDurableExecution` and `GetDurableExecutionState` model no 404 at all and
//! refuse every one of them as the parameter value it is. The MESSAGE belongs to the condition
//! rather than to the operation, so the same value draws the same sentence whichever operation
//! of the surface was asked.
//!
//! ## Which PARTS are read, and against what
//!
//! The FORM the member declares — its `@length(min: 1, max: 1024)` and its `@pattern`
//! (`smithy_query(query="shape",shape="DurableExecutionArn")`) — never reaches this module:
//! the framework's own boundary walk refuses a value outside it ahead of every handler, as the
//! modelled constraint violation it is. So the pattern already settles what each part of the
//! identifier may carry: the partition, the Region, the twelve-digit account, the function's
//! name, the version the execution runs under (`$LATEST`, its published pointer, or a run of
//! digits), the execution's name and the execution's own id.
//!
//! What is read HERE is only what the model cannot state, and it is read in two steps. First,
//! whether the value READS as the identifier at all: it splits into those parts at the infix,
//! the function part is a FULL function ARN carrying a version, and each of the parts the model
//! writes as an unbounded run of its alphabet is no WIDER than the thing it names may be — the
//! function's bare name ([`super::MAX_BARE_FUNCTION_NAME_LEN`]), the execution's own name
//! ([`MAX_DURABLE_EXECUTION_NAME_LEN`]) and the execution's own id
//! ([`MAX_EXECUTION_ID_LEN`]) — while the version the function part is qualified by names one
//! this endpoint could have minted ([`names_a_mintable_version`]) and its Region field names a
//! Region AWS has at all ([`names_a_region`]); a value failing any of those is quoted back.
//!
//! Then, whether what it reads as is addressable HERE: the PARTITION the function ARN names is
//! the one this endpoint serves — an ARN of any other partition addresses an execution of
//! another partition, which this one could never resolve — and it draws the fixed sentence that
//! quotes nothing.
//!
//! Nothing beyond that is a parameter violation. WHICH Region the handle names, once it names
//! one, is part of the FUNCTION the handle carries, and it is read exactly as every other
//! operation of this service reads the Region of a `FunctionName` given as a full ARN: a Lambda
//! function is a regional resource, so a handle naming another Region names a function this
//! endpoint does not hold — the FUNCTION is the missing resource, with the whole sentence this
//! API date gives it ([`DURABLE_FUNCTION_NOT_FOUND_MESSAGE`]), rather than a value that failed
//! to read as the
//! identifier. The widths the parts happen to have in the values this service MINTS are not part
//! of the identifier's grammar either, so an ARN whose parts are within their declared widths is
//! looked UP however those parts are written — and a function this account does not hold at the
//! version named is the missing resource, whatever the shape of the execution name and id
//! carried with it.
//!
//! Nothing here can panic: the value a caller sends is UNTRUSTED text, and it is only ever
//! split on `/` and `:` and compared — the ARN form goes through the crate's one shared
//! reading of a `FunctionName` ([`super::parse_function_reference`]).

use super::*;

/// Why a `DurableExecutionArn` names no durable execution this emulator holds. Each variant
/// carries the sentence the condition is refused with; see the module header.
#[derive(Debug, Clone)]
pub enum DurableExecutionFailure {
    /// The value is not a durable-execution ARN of this endpoint: either it does not READ as
    /// the identifier, in which case the sentence quotes the value back, or it reads as one
    /// that is not addressable here, in which case the sentence quotes nothing.
    InvalidArn(String),
    /// The ARN is well formed and the function it names, at the version it names, is not one
    /// this account holds.
    FunctionAbsent(String),
    /// The function is held; it holds no execution under the name and id the ARN carries.
    ExecutionAbsent(String),
}

impl DurableExecutionFailure {
    /// The sentence this failure is refused with, for an operation that answers all three
    /// through one modelled error.
    #[must_use]
    pub fn into_message(self) -> String {
        match self {
            Self::InvalidArn(message)
            | Self::FunctionAbsent(message)
            | Self::ExecutionAbsent(message) => message,
        }
    }
}

/// The WHOLE refusal a handle that READS as a durable-execution ARN but addresses another
/// PARTITION gets: the sentence names the parameter that is wrong and carries nothing of the
/// request — not the value the caller sent, which this refusal deliberately does not echo.
///
/// It is the partition's refusal alone. A handle of another REGION names a function of that
/// Region, which this endpoint does not hold, so it draws the not-found of the FUNCTION
/// ([`DURABLE_FUNCTION_NOT_FOUND_MESSAGE`]).
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, trace
/// `lambda.get-durable-execution-arn-in-a-foreign-partition-rejected`, where a read of an
/// execution handle whose partition is not this endpoint's is answered `400
/// InvalidParameterValueException` with `message` exactly this — rather than with the
/// not-found of an execution, which such a value never addressed, and rather than with the
/// quoted-value refusal below, which belongs to a value that does not read as the identifier
/// at all.
pub const INVALID_DURABLE_EXECUTION_ARN_MESSAGE: &str = "Invalid Durable Execution ARN";

/// The FIXED text the refusal of a value that does not read as a durable-execution ARN opens
/// with; what follows it is the value itself, single-quoted
/// ([`invalid_durable_execution_arn_message`]).
pub const UNREADABLE_DURABLE_EXECUTION_ARN_PREFIX: &str = "Invalid durable execution arn: ";

/// The WHOLE refusal a value that does not READ as a durable-execution ARN gets: the fixed
/// text above, then the value the request sent in single quotes — the message's one variable
/// part, taken verbatim from the request, because the handle a caller sent is the only thing
/// that tells which of several handles was the one refused.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, traces
/// `lambda.get-durable-execution-arn-past-1024-chars-rejected` and
/// `lambda.checkpoint-durable-execution-arn-over-1024-chars-rejected`, where a handle padded in
/// its trailing segments out to the member's own 1024-character maximum — inside the member's
/// `@pattern` and its `@length`, so the framework hands it to the handler — is answered `400
/// InvalidParameterValueException` with `message` exactly this; and corpus
/// `simparity-wire-aws-v1`, fixture `lambda-get-durable-execution-well-formed-arn-refusals`,
/// step `task#3`, where a handle whose Region field is a token naming no Region is answered
/// this same sentence over that handle ([`names_a_region`]).
#[must_use]
pub fn invalid_durable_execution_arn_message(execution_arn: &str) -> String {
    format!("{UNREADABLE_DURABLE_EXECUTION_ARN_PREFIX}'{execution_arn}'")
}

/// The WHOLE sentence the durable-execution API date answers for a function it cannot
/// resolve: it names the resource that is missing and nothing of the request — not the
/// identifier the caller sent, and not the ARN this service resolved it to.
///
/// Recorded behaviour: corpus `simparity-wire-aws-v1`, fixture
/// `lambda-get-durable-execution-well-formed-arn-refusals`, step `task#1`, where
/// `GetDurableExecution` on an ARN naming a function nobody created is answered `404
/// ResourceNotFoundException` with `Message` exactly this; the same sentence
/// `ListDurableExecutionsByFunction` answers for a `FunctionName`/`Qualifier` pair that
/// resolves to no function (fixture `lambda-durable-execution-list-and-callback-errors`,
/// step `task#1`); and corpus `simparity-behavioral-aws-v1`, trace
/// `lambda.durable-execution-arn-naming-another-region-rejected`, where a read of an execution
/// under a handle rewritten to another Region — a function of a Region this endpoint does not
/// serve — is answered that same sentence.
pub const DURABLE_FUNCTION_NOT_FOUND_MESSAGE: &str = "Function not found";

/// The WHOLE sentence a well-formed handle this account holds no execution under is refused
/// with: it names the resource that is missing and nothing of the request — not the handle the
/// caller sent and not the ARN this service read it as.
///
/// It is the durable-execution surface's ONE sentence for that condition, so every operation
/// that addresses an execution by its handle answers it — the reads, the lifecycle moves and
/// the stop alike — rather than wording a second one per operation.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, traces
/// `lambda.stop-durable-execution-unknown-execution-rejected` (where both the stop and the
/// read of an execution the function never ran are answered `404 ResourceNotFoundException`
/// with `Message` exactly this) and
/// `lambda.stop-durable-execution-name-past-64-chars-rejected`, whose handle carrying a name
/// of exactly the width that member admits is answered this same sentence — while the handle
/// one character wider is no identifier at all
/// ([`invalid_durable_execution_arn_message`]); and corpus
/// `simparity-wire-aws-v1`, fixture `lambda-durable-execution-pause-resume-delete`, steps
/// `task#14` and `task#15`, where a `GetDurableExecution` and a `DeleteDurableExecution` of an
/// execution already deleted are answered that same sentence.
pub const DURABLE_EXECUTION_DOES_NOT_EXIST_MESSAGE: &str = "Durable Execution does not exist";

/// The widest the EXECUTION ID part of a `DurableExecutionArn` may be written: the `@length`
/// maximum the model gives the id an operation of an execution is identified by
/// (`smithy_query(query="shape",shape="Operation")`, `Operation$Id` — 1..64).
///
/// The execution's own operation IS the execution
/// ([`crate::ops::get_durable_execution_state`] reports it under exactly this id), so the id
/// the identifier ends in is bounded by the member that reports it: a wider run is an id no
/// execution of this endpoint was ever minted under.
///
/// Counted in CHARACTERS, the way `@length` counts a string — which is why this is not the same
/// constant as `super::durable_callbacks`'s own 64-wide bound on `OperationUpdate$OperationId`:
/// that one bounds a run of BYTES being split out of an opaque token, a different member read a
/// different way. Neither is a restatement of the other.
pub const MAX_EXECUTION_ID_LEN: usize = 64;

/// The widest the EXECUTION NAME part of a `DurableExecutionArn` may be written: the `@length`
/// maximum the model gives the name an execution is started and addressed under
/// (`smithy_query(query="shape",shape="DurableExecutionName")` — 1..64, `^[a-zA-Z0-9-_]+$`).
///
/// The two trailing segments of the identifier are the execution's NAME and its id
/// (`GetDurableExecution` pairs `DurableExecutionArn` with `DurableExecutionName`), and the
/// member's `@pattern` writes each as an unbounded run of its alphabet — so this is what the
/// model states about the name's width elsewhere, and a wider run is a name no execution of
/// this endpoint could have been started under.
///
/// Counted in CHARACTERS, the way `@length` counts a string.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, traces
/// `lambda.resume-durable-execution-name-past-64-chars-rejected` and
/// `lambda.stop-durable-execution-name-past-64-chars-rejected`, where a handle whose name
/// segment is exactly this wide is well formed and answers the not-found of the EXECUTION,
/// while one of a single character more is answered `400 InvalidParameterValueException` with
/// the quoted-value refusal of a value that does not read as the identifier
/// ([`invalid_durable_execution_arn_message`]).
pub const MAX_DURABLE_EXECUTION_NAME_LEN: usize = 64;

/// The id the handle of the execution `execution_name` of the function version
/// `function_reference` ends in.
///
/// The handle a start answers is DETERMINED by the request: the partition, Region and account
/// the endpoint serves, the function and the version the start names, and the execution's own
/// `DurableExecutionName`. Nothing of the particular start enters it, so the id its last
/// segment carries is DERIVED from the same parts rather than drawn fresh — which is what lets
/// a client address an execution purely from (function, qualifier, name): the handle it
/// computed for a name addresses whatever execution that name holds, including the one a later
/// start registers after the name was freed by a `DeleteDurableExecution`. It is also what
/// makes the name a de-duplication key rather than a label on a handle only this service could
/// have told the caller.
///
/// The FORM is the one the model's `DurableExecutionArn` pattern ends in
/// (`/durable-execution/<execution-name>/([a-zA-Z0-9_-]+)`): a UUID in its canonical
/// hyphenated spelling (`8-4-4-4-12`), which that alphabet admits, hyphen included. A UUID
/// derived from a NAME is version 5 — the hash of a fixed namespace and the name, which is
/// exactly what is wanted here — so the parts above are hashed as the name they are, in the
/// one namespace this derivation is taken in. So the handle a durable invocation answers
/// carries an identifier of the same form whichever endpoint answered it, and two starts of
/// one name under one function version answer one handle.
///
/// Recorded behaviour: corpus `simparity-wire-aws-v1`, fixture
/// `lambda-durable-pause-resume-delete-unknown-execution`, step `task#9`, where the
/// `X-Amz-Durable-Execution-Arn` of an accepted durable invocation ends in a hyphenated UUID
/// rather than in an unhyphenated run of hexadecimal; and corpus `simparity-behavioral-aws-v1`,
/// trace `lambda.delete-durable-execution-of-running-execution-rejected`, where a start that
/// re-uses the name of an execution already stopped, deleted and gone is answered the handle
/// the deleted execution had, byte for byte.
#[must_use]
pub fn durable_execution_id(function_reference: &str, execution_name: &str) -> String {
    // The name hashed is the handle without its last segment — the function ARN at its
    // version, then the infix, then the execution's name — so every part the handle is
    // determined by is in it and nothing else is.
    let name = format!("{function_reference}/{DURABLE_EXECUTION_ARN_INFIX}/{execution_name}");
    ::uuid::Uuid::new_v5(&DURABLE_EXECUTION_ID_NAMESPACE, name.as_bytes())
        .hyphenated()
        .to_string()
}

/// The namespace [`durable_execution_id`] derives an execution's id in: one fixed value, so
/// the derivation is the same in every process that serves this endpoint. It is an arbitrary
/// constant — a namespace UUID carries no meaning of its own beyond keeping one derivation's
/// names apart from another's.
const DURABLE_EXECUTION_ID_NAMESPACE: ::uuid::Uuid = ::uuid::Uuid::from_bytes([
    0x1d, 0x2d, 0x6b, 0x7a, 0x9f, 0x4c, 0x4c, 0x1e, 0x8f, 0x7a, 0x1b, 0x0d, 0x2c, 0x3e, 0x4f,
    0x50,
]);

/// Whether the function ARN `function_reference` carries names the PARTITION this endpoint
/// serves.
///
/// Every ARN this emulator mints carries that one partition
/// ([`super::runtime_version::SERVED_PARTITION`], the one statement of that fact in this
/// crate), so a durable execution of this account lives in it and nowhere else: a handle whose
/// partition field names another one addresses a resource of another partition, which this
/// endpoint could never resolve. The field is read off the ARN by the tree's one reading of
/// one (`service_common::arn`), so nothing here indexes untrusted text.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, trace
/// `lambda.get-durable-execution-arn-in-a-foreign-partition-rejected`, where a read of a
/// durable execution whose handle names another partition is refused rather than answered
/// with the execution of this one.
fn names_the_served_partition(function_reference: &str) -> bool {
    ::service_common::arn::parse(function_reference)
        .is_some_and(|arn| arn.partition == super::runtime_version::SERVED_PARTITION)
}

/// Whether `region` NAMES a Region of AWS at all.
///
/// The Region field of a durable-execution handle is read in two steps, because two different
/// things can be wrong with it. The first is read HERE: the member's `@pattern` writes that
/// field as an unbounded run of its alphabet, so a value inside the pattern need name no Region
/// — and a token that names none is no part of any identifier this endpoint could have minted,
/// whatever function it is carried beside. What AWS publishes about Regions is the Account
/// API's own catalog (`service_com_amazonaws_account_account::state::region_kind`, the one
/// statement of that catalog in this tree, which `super::region_opt_in` reads for the same
/// reason), so the question is asked of it rather than of a shape this module would guess at.
///
/// The second step is not a fact about the handle at all: a token that DOES name a Region, and
/// is not the one serving the request, names a function of that Region — and a Lambda function
/// is a regional resource, so the handle addresses a function this endpoint does not hold
/// ([`DURABLE_FUNCTION_NOT_FOUND_MESSAGE`], answered by the resolution below, exactly as every
/// other operation of this service answers a `FunctionName` of another Region).
///
/// Recorded behaviour: corpus `simparity-wire-aws-v1`, fixture
/// `lambda-get-durable-execution-well-formed-arn-refusals`, step `task#3`, where a handle whose
/// Region field is a token naming no Region is answered `400 InvalidParameterValueException`
/// with the quoted-value refusal ([`invalid_durable_execution_arn_message`]); and corpus
/// `simparity-behavioral-aws-v1`, trace
/// `lambda.durable-execution-arn-naming-another-region-rejected`, where a handle rewritten to
/// another Region of that catalog is answered the not-found of the FUNCTION instead.
fn names_a_region(region: &str) -> bool {
    ::service_com_amazonaws_account_account::state::region_kind(region).is_some()
}

/// Whether `qualifier` names a VERSION this endpoint could have minted.
///
/// The function part of the handle is qualified by the version the execution runs under, and
/// the member's `@pattern` writes that part as `$LATEST`, its published pointer, or an
/// UNBOUNDED run of digits. A published version is a NUMBER, and this service reads one as the
/// whole number its own versions are counted in ([`super::FunctionRecord::resolved_version`] and
/// every other reading of a version qualifier in this crate parse it as a `u64`), so a run of
/// digits that is no such number is a version no function of this account could be at: the
/// handle carrying it addresses nothing this endpoint could resolve, while every digit run that
/// IS one is looked up and answers the function it fails to find.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, trace
/// `lambda.checkpoint-durable-execution-arn-over-1024-chars-rejected`, where a handle padded
/// out to the member's own 1024-character maximum is refused as the identifier it fails to be
/// rather than looked up.
fn names_a_mintable_version(qualifier: &str) -> bool {
    qualifier == VERSION_LATEST
        || qualifier == VERSION_LATEST_PUBLISHED
        || qualifier.parse::<u64>().is_ok()
}

/// The refusal a `DurableExecutionArn` earns for being no handle of this endpoint AT ALL, read
/// off the VALUE alone, and `None` for one that addresses something here.
///
/// The first of the two steps the module header states — whether the value READS as the
/// composite identifier, and whether what it reads as is addressable in this partition — and
/// the whole of what can be settled without looking anything up: no store, no Region of the
/// request, no clock. So it is also what an operation carrying a `DurableExecutionArn` BESIDE
/// another opaque handle answers first, before it examines that other handle, because a value
/// that addresses nothing here is a fact about the request rather than about any state the
/// other handle might identify.
#[must_use]
pub fn unaddressable_durable_execution_arn(execution_arn: &str) -> Option<DurableExecutionFailure> {
    // A value that does not READ as the identifier is quoted back, because the handle the
    // caller sent is the only thing that tells WHICH of several handles was the one refused.
    let unreadable =
        || DurableExecutionFailure::InvalidArn(invalid_durable_execution_arn_message(execution_arn));
    // …while a value that reads as one and addresses another PARTITION is refused with the
    // fixed sentence that carries nothing of the request.
    let foreign = || {
        DurableExecutionFailure::InvalidArn(INVALID_DURABLE_EXECUTION_ARN_MESSAGE.to_string())
    };
    let infix = format!("/{DURABLE_EXECUTION_ARN_INFIX}/");
    let Some((function_reference, execution)) = execution_arn.split_once(infix.as_str()) else {
        return Some(unreadable());
    };
    let Some((name, execution_id)) = execution.split_once('/') else {
        return Some(unreadable());
    };
    // The value has to SPLIT into the parts the identifier composes; which characters each
    // part may carry is the member's `@pattern`, walked ahead of this handler.
    if name.is_empty() || execution_id.is_empty() {
        return Some(unreadable());
    }
    // …and each of those two parts is no WIDER than the model declares the thing it names to
    // be: the execution's NAME is the name it was started under
    // ([`MAX_DURABLE_EXECUTION_NAME_LEN`]) and its id is the id its own operation is identified
    // by ([`MAX_EXECUTION_ID_LEN`]). The member's `@pattern` writes each part as an unbounded
    // run, so these are the things about their widths the model states elsewhere — and a part
    // past its bound names nothing this endpoint could ever have minted, so the value is read
    // as the identifier it fails to be rather than looked up. `@length` counts characters, so
    // the parts are measured in characters too.
    if name.chars().count() > MAX_DURABLE_EXECUTION_NAME_LEN
        || execution_id.chars().count() > MAX_EXECUTION_ID_LEN
    {
        return Some(unreadable());
    }
    // The function part of the identifier is a FULL function ARN qualified by the version the
    // execution runs under: a value whose function part is not one, or is qualified by a
    // version no function of this endpoint could be at, or names a function wider than a
    // function may be named, does not READ as the identifier at all — the model's `@pattern`
    // writes each of those parts as an unbounded run of its alphabet, so these are the facts
    // about them the model cannot state.
    let Some(reference) = parse_function_reference(function_reference) else {
        return Some(unreadable());
    };
    let reads_as_the_identifier = reference.was_arn
        && reference
            .qualifier
            .as_deref()
            .is_some_and(names_a_mintable_version)
        // …and the REGION the ARN names is one AWS has: the field is an unbounded run of the
        // pattern's alphabet too, so a token naming no Region of the published catalog is part
        // of no handle this endpoint could have minted ([`names_a_region`]). A token that DOES
        // name one and is not this endpoint's own is not a fact about the handle: it names a
        // function of that Region, which the resolution below reports as the function it does
        // not hold.
        && reference.region.as_deref().is_some_and(names_a_region)
        // …and the FUNCTION the ARN names is one a function could be named: the handle
        // carries the BARE name ("if you specify only the function name, it is limited to 64
        // characters in length", `super::MAX_BARE_FUNCTION_NAME_LEN`), so a wider run of the
        // pattern's alphabet names no function this account could hold — the same reading the
        // execution's id is given above.
        && reference.name.chars().count() <= super::MAX_BARE_FUNCTION_NAME_LEN;
    if !reads_as_the_identifier {
        return Some(unreadable());
    }
    // …and a durable execution is a resource of the PARTITION the function ARN names: every ARN
    // this emulator mints carries the one partition it serves, so a handle naming another
    // addresses an execution of another partition and is refused ahead of every lookup — with
    // the sentence AWS reserves for a handle that is not addressable here, which quotes nothing
    // of the request.
    if !names_the_served_partition(function_reference) {
        return Some(foreign());
    }
    None
}

/// Resolve a `DurableExecutionArn` to the function record that holds the execution and the
/// name the execution is keyed by.
///
/// The ARN is read as the composite identifier the module header states: the function ARN it
/// carries (resolved exactly the way every other operation resolves a `FunctionName`, which
/// is also what brings the record up to whatever the clock made due) plus the execution's
/// name and id. The id is CHECKED against the stored execution, because an ARN that names the
/// right name under a different id names an execution this emulator never started.
pub fn resolve_durable_execution<'a>(
    store: &'a mut ComAmazonawsLambdaAwsgirapiserviceState,
    execution_arn: &str,
    region: &str,
    now: SystemTime,
) -> Result<(&'a mut FunctionRecord, String), DurableExecutionFailure> {
    // Whether the value is a handle of this endpoint at all is settled on the VALUE
    // ([`unaddressable_durable_execution_arn`]), which is the same reading the operations that
    // answer it ahead of another handle of their own take.
    if let Some(failure) = unaddressable_durable_execution_arn(execution_arn) {
        return Err(failure);
    }
    // …so the value SPLITS into the parts the identifier composes: the reading above admitted
    // it, which is exactly the fact that it does.
    let infix = format!("/{DURABLE_EXECUTION_ARN_INFIX}/");
    let (function_reference, execution) = execution_arn.split_once(infix.as_str()).unwrap_or_default();
    let (name, execution_id) = execution.split_once('/').unwrap_or_default();
    let (record, version) = resolve_function(store, function_reference, None, region, now)
        // A function this emulator does not hold — at the version the identifier names —
        // holds no execution either, and this API date names the FUNCTION as the missing
        // resource rather than the execution derived from it.
        .map_err(|_| {
            DurableExecutionFailure::FunctionAbsent(DURABLE_FUNCTION_NOT_FOUND_MESSAGE.to_string())
        })?;
    // …while a function this endpoint DOES hold, at the version the identifier names, but which
    // is not configured for durable execution ("durable functions", `DurableConfig`) has simply
    // never started an execution: the FUNCTION the handle names is a resource of this account,
    // so what the handle fails to address is the EXECUTION — the same missing resource a handle
    // naming an execution a durable function never started gets. What a function may start is
    // decided by its configuration; whether it EXISTS is not.
    //
    // Recorded behaviour: corpus `simparity-behavioral-aws-v1`, trace
    // `lambda.get-durable-execution-under-a-non-durable-function-rejected`, where a read
    // addressed by a handle whose function part names a function without a durable
    // configuration is answered the not-found of the EXECUTION rather than of the function.
    if record
        .config_of(&version)
        .is_none_or(|config| config.durable_config.is_none())
    {
        return Err(DurableExecutionFailure::ExecutionAbsent(
            DURABLE_EXECUTION_DOES_NOT_EXIST_MESSAGE.to_string(),
        ));
    }
    let held = record
        .durable_executions
        .get(name)
        .filter(|held| held.execution_id == execution_id && held.version == version);
    match held {
        Some(_) => Ok((record, name.to_string())),
        None => Err(DurableExecutionFailure::ExecutionAbsent(
            DURABLE_EXECUTION_DOES_NOT_EXIST_MESSAGE.to_string(),
        )),
    }
}
