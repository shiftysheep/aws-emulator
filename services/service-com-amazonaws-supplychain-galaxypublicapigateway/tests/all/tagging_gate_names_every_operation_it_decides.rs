// SPDX-License-Identifier: CC0-1.0

//! The tagging gate's own statement of WHICH operations take its decision names exactly the
//! handlers that take it.
//!
//! THE RULE UNDER TEST: where a module of this crate holds one rule for several operations and
//! its documentation ENUMERATES the operations that take it, that enumeration is the set of
//! this crate's handlers that call the module — no operation whose handler calls it is left
//! out, and no operation whose handler does not is named. An enumeration one operation short
//! tells a reader the omitted operation is outside the rule while the code puts it inside, and
//! an edit that later trims the module to the names its own header lists would drop the rule
//! from that operation without contradicting anything the crate states.
//!
//! WHY THAT IS PINNED HERE: nothing in `cargo check`, `cargo clippy` or the test run compares
//! a prose census against the call sites it claims to count, so a handler brought under the
//! gate afterwards leaves the header's list silently one short. This suite is what fails
//! instead.
//!
//! HOW THE TWO SIDES ARE READ, so no expectation is restated here: the operations are read off
//! the crate's own handler files under `src/ops/` — each one's `const NAME`, the operation name
//! the framework routes it under; the CALL side is whether that file's CODE calls the gate; and
//! the DOC side is whether the gate module's own `//!` header names that operation. Both sides
//! come off disk, so an operation added later is judged too, and a name the header carries only
//! inside a longer identifier is not a mention of the operation.

/// The crate's handler files: every operation of this service lives in exactly one file here.
const OPS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/ops");

/// The module whose header states which operations take the tagging decision.
const GATE_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/service/authorization.rs");

/// The path a handler takes that decision by.
const GATE_CALL: &str = "crate::service::authorization::refusal";

/// The CODE of `source`: the lines that are not comments, so a path or a name that appears only
/// in prose is not mistaken for something the file does.
fn code(source: &str) -> String {
    let mut text = String::new();
    for line in source.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") {
            continue;
        }
        let kept = match line.find("//") {
            Some(at) if !line[..at].contains('"') => &line[..at],
            _ => line,
        };
        text.push_str(kept);
        text.push('\n');
    }
    text
}

/// The text of `source`'s MODULE documentation — its `//!` lines, which are where a module
/// states the surface the rule it holds governs.
fn module_documentation(source: &str) -> String {
    let mut text = String::new();
    for line in source.lines() {
        if let Some(rest) = line.trim_start().strip_prefix("//!") {
            text.push_str(rest);
            text.push('\n');
        }
    }
    text
}

/// Whether `text` names `operation`: the name stands on its own there rather than appearing
/// inside a longer identifier, so a shape or a function whose name merely contains it is not a
/// mention of the operation.
fn names_operation(text: &str, operation: &str) -> bool {
    let bytes = text.as_bytes();
    let joined = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let mut from = 0;
    while let Some(at) = text[from..].find(operation) {
        let start = from + at;
        let end = start + operation.len();
        let before_joins = start > 0 && joined(bytes[start - 1]);
        let after_joins = bytes.get(end).copied().is_some_and(joined);
        if !before_joins && !after_joins {
            return true;
        }
        from = start + 1;
    }
    false
}

/// The operation name a handler's code declares — the `const NAME` the framework routes it
/// under — or `None` for a file under `src/ops/` that is no handler.
fn operation_name(code: &str) -> Option<String> {
    let (_, after) = code.split_once("const NAME")?;
    let (_, quoted) = after.split_once('"')?;
    let (name, _) = quoted.split_once('"')?;
    Some(name.to_string())
}

/// Whether a handler's code takes the tagging decision.
fn calls_gate(code: &str) -> bool {
    code.contains(GATE_CALL)
}

/// One operation of this service, as its own handler file states it.
struct Handler {
    /// The operation name the framework routes the handler under.
    operation: String,
    /// Whether the handler's code calls the tagging gate.
    calls_gate: bool,
}

/// Every operation of this service, read off the handler files on disk.
fn handlers() -> Vec<Handler> {
    let entries = std::fs::read_dir(OPS_DIR)
        .unwrap_or_else(|error| panic!("{OPS_DIR} must be readable: {error}"));
    let mut handlers = Vec::new();
    for entry in entries {
        let path = entry
            .unwrap_or_else(|error| panic!("{OPS_DIR} must be readable: {error}"))
            .path();
        if !path.extension().is_some_and(|extension| extension == "rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("{} must be readable: {error}", path.display()));
        let code = code(&text);
        let Some(operation) = operation_name(&code) else {
            continue;
        };
        handlers.push(Handler {
            operation,
            calls_gate: calls_gate(&code),
        });
    }
    handlers.sort_by(|left, right| left.operation.cmp(&right.operation));
    handlers
}

/// THE RULE, over EVERY operation this service carries: the gate's header names an operation
/// exactly when that operation's handler takes the gate's decision.
#[test]
fn the_tagging_gate_names_exactly_the_operations_whose_handlers_take_it() {
    let gate = std::fs::read_to_string(GATE_PATH)
        .unwrap_or_else(|error| panic!("{GATE_PATH} must be readable: {error}"));
    let header = module_documentation(&gate);
    let handlers = handlers();

    // The census is only worth its assertions if it saw the crate's handlers at all: this
    // service carries more than twenty operations.
    assert!(
        handlers.len() > 20,
        "this service's handler files declare its operations, read {}",
        handlers.len()
    );

    let mut deciding = Vec::new();
    for handler in &handlers {
        let operation = &handler.operation;
        let named = names_operation(&header, operation);
        assert_eq!(
            named, handler.calls_gate,
            "case {operation:?}: the gate's header must name exactly the operations whose \
             handlers call it; the header names this one: {named}, its handler calls the gate: \
             {}",
            handler.calls_gate
        );
        if handler.calls_gate {
            deciding.push(operation.clone());
        }
    }

    assert!(
        !deciding.is_empty(),
        "the gate decides this service's tagging operations, found no handler calling {GATE_CALL}"
    );
}

/// One row of the judgement table: a header and a handler as this crate's files write them, and
/// what each side of the rule says of them.
struct Row {
    /// What the row covers.
    case: &'static str,
    /// A stand-in for the gate module's header.
    header: &'static str,
    /// A stand-in for one operation's handler file.
    handler: &'static str,
    /// The operation the row is about.
    operation: &'static str,
    /// Whether the header names that operation.
    named: bool,
    /// Whether the handler takes the gate's decision.
    calls: bool,
}

/// A stand-in handler whose CODE takes the gate's decision, written as the crate's three
/// tagging handlers write it.
const HANDLER_TAKING_THE_DECISION: &str = r#"
    const NAME: &'static str = "TagResource";
    // IAM decides the call BEFORE anything is read or written.
    if let Some(refusal) = crate::service::authorization::refusal(
        &*self.engine,
        ctx,
        Self::NAME,
        input.resource_arn.as_str(),
    ) {
        return Err(refused(refusal));
    }
"#;

/// A stand-in handler that takes no such decision.
const HANDLER_TAKING_NO_DECISION: &str = r#"
    const NAME: &'static str = "GetInstance";
    let state = crate::state::service_state(&*self.engine);
"#;

/// A stand-in handler that only MENTIONS the gate, in its own prose.
const HANDLER_MENTIONING_THE_GATE: &str = r#"
    /// Takes no crate::service::authorization::refusal of its own; the route ahead of it does.
    const NAME: &'static str = "TagResource";
    let state = crate::state::service_state(&*self.engine);
"#;

/// The rows span the ways a census and its call sites can stand to each other: the two agreeing
/// shapes, the two disagreeing ones, and the mentions that are no census entry at all — a name
/// an ordinary comment carries, a name inside a longer identifier, a name the header carries
/// only as part of an action, and a gate path a handler mentions only in prose.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an operation the header names and whose handler calls the gate",
            header: "//! the decision `TagResource` takes before it touches a tag.",
            handler: HANDLER_TAKING_THE_DECISION,
            operation: "TagResource",
            named: true,
            calls: true,
        },
        Row {
            case: "an operation the header leaves out whose handler calls the gate",
            header: "//! the decision `TagResource` takes before it touches a tag.",
            handler: HANDLER_TAKING_THE_DECISION,
            operation: "UntagResource",
            named: false,
            calls: true,
        },
        Row {
            case: "an operation the header names whose handler does not call the gate",
            header: "//! the decision `GetInstance` takes before it touches a tag.",
            handler: HANDLER_TAKING_NO_DECISION,
            operation: "GetInstance",
            named: true,
            calls: false,
        },
        Row {
            case: "an operation neither the header nor its handler mentions",
            header: "//! the decision `TagResource` takes before it touches a tag.",
            handler: HANDLER_TAKING_NO_DECISION,
            operation: "GetInstance",
            named: false,
            calls: false,
        },
        Row {
            case: "a name only an ordinary comment of the gate carries",
            header: "// UntagResource is named in an ordinary comment, not in the header.",
            handler: HANDLER_TAKING_THE_DECISION,
            operation: "UntagResource",
            named: false,
            calls: true,
        },
        Row {
            case: "a name the header carries only inside a longer identifier",
            header: "//! the shape `UntagResourceInput` the request deserializes into.",
            handler: HANDLER_TAKING_THE_DECISION,
            operation: "UntagResource",
            named: false,
            calls: true,
        },
        Row {
            case: "a name the header carries as part of the action it asks about",
            header: "//! a policy statement spells one of its actions `scn:UntagResource`.",
            handler: HANDLER_TAKING_THE_DECISION,
            operation: "UntagResource",
            named: true,
            calls: true,
        },
        Row {
            case: "a handler mentioning the gate only in its own prose",
            header: "//! the decision `TagResource` takes before it touches a tag.",
            handler: HANDLER_MENTIONING_THE_GATE,
            operation: "TagResource",
            named: true,
            calls: false,
        },
    ]
}

/// The judgement itself, over those rows: each side of the rule reads what the files say, so the
/// census above is neither blind to a surface the header miscounts nor noisy about one it states
/// correctly.
#[test]
fn a_census_is_judged_against_the_call_sites_it_counts() {
    for row in rows() {
        let named = names_operation(&module_documentation(row.header), row.operation);
        assert_eq!(
            named, row.named,
            "case {:?}: the header names {:?}: expected {}, got {named}",
            row.case, row.operation, row.named
        );
        let handler_code = code(row.handler);
        let calls = calls_gate(&handler_code);
        assert_eq!(
            calls, row.calls,
            "case {:?}: the handler of {:?} calls the gate: expected {}, got {calls}",
            row.case, row.operation, row.calls
        );
        let declared = operation_name(&handler_code);
        assert!(
            declared.is_some(),
            "case {:?}: a handler declares the operation it serves, got {declared:?}",
            row.case
        );
    }
}
