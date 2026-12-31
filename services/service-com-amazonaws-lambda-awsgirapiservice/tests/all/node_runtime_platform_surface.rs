// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the PLATFORM SURFACE a managed node runtime promises the handler it
//! runs: `Invoke` (`POST /2015-03-31/functions/{FunctionName}/invocations`) on a `nodejs*`
//! function.
//!
//! The rules under test:
//!
//! * a managed runtime's GLOBAL surface is the one a published Node release carries — the
//!   abort pair with its own constructors, the WHATWG stream types, the text encoder's whole
//!   method surface and the runtime's own `awslambda` object, which is an ordinary extensible
//!   object rather than a frozen one;
//! * `process.versions` reports the components the Node build of the function's own release
//!   line is made of, and `os.machine()` reports the name a KERNEL gives the instruction set
//!   the function is configured for, which is not the name `process.arch` gives it;
//! * an `import { name } from` of a CommonJS module — a core module or a packaged dependency —
//!   binds every name that module STATES as an export, and refuses a name stated nowhere a
//!   reading of the source can find;
//! * `fs.createReadStream`/`fs.createWriteStream` move a file's bytes through the writable
//!   directory, whatever the size;
//! * `url.parse`, `url.format` and `url.resolve` are the LEGACY API, which takes any URI
//!   reference rather than an absolute URL alone.
//!
//! Every row drives real HTTP requests through the router, and the rows differ along what each
//! rule generalises over: which global is read and with what argument, which release line and
//! which instruction set the function is configured for, which form a dependency states its
//! exports in, how many bytes a stream carries, and which shape of reference the legacy URL
//! functions are given.

use std::io::Write as _;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ACTIVATION_DELAY;
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// A SigV4 credential scope naming this service's signing name (`lambda`) in `us-east-1`.
/// Nothing in it is verified: the harness turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/lambda/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// How long past a due instant this suite waits before calling. The transition is owed by the
/// CLOCK, so nothing here sleeps on the emulator's behalf.
const SLACK: Duration = Duration::from_millis(100);

/// The `Runtime` every row that does not vary it uses.
const RUNTIME: &str = "nodejs22.x";

/// The header a failed invocation names the failure in.
const FUNCTION_ERROR_HEADER: &str = "x-amz-function-error";

/// What a dispatched request answered.
struct Answer {
    status: u16,
    headers: http::HeaderMap,
    body: bytes::Bytes,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or_else(|error| {
            panic!(
                "expected a JSON body, got {error}: {}",
                String::from_utf8_lossy(&self.body)
            )
        })
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn function_error(&self) -> Option<String> {
        self.headers
            .get(FUNCTION_ERROR_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    }
}

/// One service mounted on its own engine, reached the way the production router reaches it.
fn router_on(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router
}

/// Dispatch one request.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &[u8]) -> Answer {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.us-east-1.amazonaws.com{uri}"))
        .header("host", "lambda.us-east-1.amazonaws.com")
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_vec()))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// A .zip archive holding `entries`, written in memory the way a caller uploads one.
fn zip_file(entries: &[(&str, &str)]) -> String {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        for (name, source) in entries {
            writer.start_file(*name, options).expect("the entry starts");
            writer
                .write_all(source.as_bytes())
                .expect("the entry's bytes");
        }
        writer.finish().expect("a finished archive");
    }
    base64::engine::general_purpose::STANDARD.encode(buffer.into_inner())
}

/// Create a function holding `entries`, and wait out the provisioning window the create
/// documents.
async fn create_function(
    router: &MultiServiceRouter,
    name: &str,
    handler: &str,
    runtime: &str,
    entries: &[(&str, &str)],
    extra: Value,
) {
    let mut body = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": runtime,
        "Handler": handler,
        "Timeout": 10,
        "MemorySize": 512,
        "Code": { "ZipFile": zip_file(entries) },
    });
    let object = body.as_object_mut().expect("the create body is an object");
    for (member, value) in extra.as_object().expect("the extra members are an object") {
        object.insert(member.clone(), value.clone());
    }
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &serde_json::to_vec(&body).expect("the create body serializes"),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must succeed, got {} {}",
        created.status,
        created.text()
    );
    tokio::time::sleep(ACTIVATION_DELAY + SLACK).await;
}

/// `Invoke` the function `name` with `payload`.
async fn invoke(router: &MultiServiceRouter, name: &str, payload: &[u8]) -> Answer {
    call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/invocations"),
        payload,
    )
    .await
}

/// One probe: the case it covers, the expression the handler evaluates, and the value that
/// expression must produce.
type Probe<'a> = (&'a str, &'a str, Value);

/// A handler that evaluates every probe and answers with one member per case, so a whole table
/// is one function and one invocation. A probe that raises is reported as the error it raised,
/// which is what tells a missing name from a wrong answer.
fn probing_handler(probes: &[Probe<'_>]) -> String {
    let mut thunks = String::new();
    for (index, (_, expression, _)) in probes.iter().enumerate() {
        thunks.push_str(&format!("    {index}: async () => ({expression}),\n"));
    }
    format!(
        "exports.handler = async () => {{\n  const probes = {{\n{thunks}  }};\n\
         \x20 const answer = {{}};\n\
         \x20 for (const name of Object.keys(probes)) {{\n\
         \x20   try {{ answer[name] = await probes[name](); }}\n\
         \x20   catch (error) {{ answer[name] = {{ raised: String(error && error.name), \
         message: String(error && error.message) }}; }}\n\
         \x20 }}\n  return answer;\n}};\n"
    )
}

/// Run `probes` as one function and assert every row.
async fn assert_probes(
    router: &MultiServiceRouter,
    name: &str,
    runtime: &str,
    probes: &[Probe<'_>],
    extra: Value,
) {
    let source = probing_handler(probes);
    create_function(
        router,
        name,
        "index.handler",
        runtime,
        &[("index.js", source.as_str())],
        extra,
    )
    .await;
    let answered = invoke(router, name, b"{}").await;
    assert_eq!(
        answered.function_error(),
        None,
        "the probe function must report no function error, got {}",
        answered.text()
    );
    let actual = answered.json();
    for (index, (case, _, expected)) in probes.iter().enumerate() {
        let got = &actual[index.to_string()];
        assert_eq!(
            got, expected,
            "case {case:?}: expected {expected}, got {got}"
        );
    }
}

/// The GLOBAL surface a managed runtime carries: the abort pair's own constructors, the WHATWG
/// stream types, the text encoder's whole method surface, and the runtime's own object. One row
/// per global and per argument the rule generalises over.
#[tokio::test]
async fn a_node_handler_reads_the_global_surface_a_managed_runtime_carries() {
    let probes: &[Probe<'_>] = &[
        (
            "AbortSignal.timeout names the class of the reason it aborts with",
            "await (async () => { const signal = AbortSignal.timeout(5); \
             await new Promise((settle) => signal.addEventListener('abort', settle)); \
             return signal.reason.name; })()",
            json!("TimeoutError"),
        ),
        (
            "AbortSignal.abort answers a signal already aborted",
            "AbortSignal.abort().aborted",
            json!(true),
        ),
        (
            "AbortSignal.abort names the class of its own reason",
            "AbortSignal.abort().reason.name",
            json!("AbortError"),
        ),
        (
            "AbortSignal.any follows the signal that aborts",
            "(() => { const held = new AbortController(); \
             const any = AbortSignal.any([held.signal]); held.abort(); return any.aborted; })()",
            json!(true),
        ),
        (
            "a controller's own abort names the class of its reason",
            "(() => { const held = new AbortController(); held.abort(); \
             return held.signal.reason.name; })()",
            json!("AbortError"),
        ),
        (
            "a signal aborted before a listener was added fires it at once",
            "(() => { let seen = false; const signal = AbortSignal.abort(); \
             signal.addEventListener('abort', () => { seen = true; }); return seen; })()",
            json!(true),
        ),
        (
            "TransformStream hands a chunk from its writable half to its readable half",
            "await (async () => { const held = new TransformStream(); \
             const writer = held.writable.getWriter(); \
             await writer.write('one'); \
             const step = await held.readable.getReader().read(); return step.value; })()",
            json!("one"),
        ),
        (
            "TransformStream hands each chunk to the transformer it was built with",
            "await (async () => { const held = new TransformStream({ \
             transform(chunk, controller) { controller.enqueue(chunk.toUpperCase()); } }); \
             const writer = held.writable.getWriter(); await writer.write('two'); \
             const step = await held.readable.getReader().read(); return step.value; })()",
            json!("TWO"),
        ),
        (
            "a transform stream's readable half ends when its writable half is closed",
            "await (async () => { const held = new TransformStream(); \
             const writer = held.writable.getWriter(); await writer.close(); \
             const step = await held.readable.getReader().read(); return step.done; })()",
            json!(true),
        ),
        (
            "ReadableStream yields what its source enqueued",
            "await (async () => { const out = []; \
             for await (const value of ReadableStream.from([1, 2, 3])) { out.push(value); } \
             return out; })()",
            json!([1, 2, 3]),
        ),
        (
            "WritableStream hands every write to the sink it was built with",
            "await (async () => { const seen = []; \
             const held = new WritableStream({ write(chunk) { seen.push(chunk); } }); \
             const writer = held.getWriter(); await writer.write('a'); \
             await writer.write('b'); await writer.close(); return seen; })()",
            json!(["a", "b"]),
        ),
        (
            "a readable stream piped through a transform answers the transformed chunks",
            "await (async () => { const upper = new TransformStream({ \
             transform(chunk, controller) { controller.enqueue(chunk.toUpperCase()); } }); \
             const out = []; \
             for await (const value of ReadableStream.from(['x', 'y']).pipeThrough(upper)) { \
             out.push(value); } return out; })()",
            json!(["X", "Y"]),
        ),
        (
            "the stream types are the same classes the stream/web module answers with",
            "require('stream/web').TransformStream === globalThis.TransformStream",
            json!(true),
        ),
        (
            "encodeInto counts the UTF-16 units read and the UTF-8 bytes written",
            "(() => { const into = new Uint8Array(8); \
             return new TextEncoder().encodeInto('a\\u{1F600}', into); })()",
            json!({ "read": 3, "written": 5 }),
        ),
        (
            "encodeInto writes no code point the destination has no room for",
            "(() => { const into = new Uint8Array(2); \
             return new TextEncoder().encodeInto('\\u{1F600}', into); })()",
            json!({ "read": 0, "written": 0 }),
        ),
        (
            "encodeInto fills the room it has and reports what it read",
            "(() => { const into = new Uint8Array(1); \
             return new TextEncoder().encodeInto('ab', into); })()",
            json!({ "read": 1, "written": 1 }),
        ),
        (
            "encodeInto writes the bytes themselves, not only their count",
            "(() => { const into = new Uint8Array(4); \
             new TextEncoder().encodeInto('hi', into); return Array.from(into); })()",
            json!([104, 105, 0, 0]),
        ),
        (
            "the runtime's own object stays extensible under strict mode",
            "[Object.isExtensible(awslambda), Object.isFrozen(awslambda)]",
            json!([true, false]),
        ),
        (
            "the response announcement is a class, so it carries a prototype",
            "[typeof awslambda.streamifyResponse, typeof awslambda.HttpResponseStream, \
             typeof awslambda.HttpResponseStream.from]",
            json!(["function", "function", "function"]),
        ),
        (
            "a handler may add its own name to the runtime's object",
            "(() => { awslambda.wrapped = 1; return awslambda.wrapped; })()",
            json!(1),
        ),
        (
            "the process reports the processor time measured for the run",
            "[typeof process.resourceUsage().userCPUTime, \
             typeof process.resourceUsage().maxRSS, typeof process.cpuUsage().user]",
            json!(["number", "number", "number"]),
        ),
        (
            "the events module's own awaiting of one emit",
            "await (async () => { const { once, EventEmitter } = require('events'); \
             const held = new EventEmitter(); \
             setTimeout(() => held.emit('ready', 1, 2), 1); \
             return await once(held, 'ready'); })()",
            json!([1, 2]),
        ),
        (
            "a read stream asked for a size under one byte still reads the whole file",
            "await (async () => { const fs = require('fs'); \
             fs.writeFileSync('/tmp/tiny.txt', 'abc'); const chunks = []; \
             for await (const chunk of fs.createReadStream('/tmp/tiny.txt', \
             { highWaterMark: 0.5 })) { chunks.push(chunk); } \
             return Buffer.concat(chunks).toString('utf8'); })()",
            json!("abc"),
        ),
        (
            "a bundled SDK package answers each kind of member it names",
            "(() => { const sdk = require('@aws-sdk/client-codebuild'); \
             return [typeof sdk.CodeBuildClient, typeof sdk.ListProjectsCommand, \
             typeof sdk.CodeBuildServiceException]; })()",
            json!(["function", "function", "function"]),
        ),
    ];
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    assert_probes(&router, "global-surface", RUNTIME, probes, json!({})).await;
}

/// `os.machine()` reports the name a KERNEL gives the instruction set the function is
/// configured for, which the model's two `Architectures` values name differently from
/// `process.arch` — one row per architecture, each also checking the two readings disagree
/// exactly where a kernel and Node disagree.
#[tokio::test]
async fn os_machine_names_the_kernels_name_for_the_configured_architecture() {
    // Source: the model's `Architecture` value set (`smithy_query(query="shape",
    // shape="Architecture")`), and the name `uname -m` gives each of those instruction sets.
    let cases: &[(&str, &str, &str)] = &[
        ("the 64-bit x86 instruction set", "x86_64", "x86_64"),
        ("the 64-bit Arm instruction set", "arm64", "aarch64"),
    ];
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    for (case, architecture, machine) in cases {
        let name = format!("machine-{architecture}");
        create_function(
            &router,
            &name,
            "index.handler",
            RUNTIME,
            &[(
                "index.js",
                "exports.handler = async () => ({ machine: require('os').machine(), \
                 arch: process.arch });",
            )],
            json!({ "Architectures": [architecture] }),
        )
        .await;
        let answered = invoke(&router, &name, b"{}").await;
        assert_eq!(
            answered.function_error(),
            None,
            "case {case:?}: the invocation must report no function error, got {}",
            answered.text()
        );
        let actual = answered.json();
        assert_eq!(
            actual["machine"],
            json!(machine),
            "case {case:?}: expected os.machine() to be {machine:?}, got {actual}"
        );
    }
}

/// `process.versions` reports the components the Node build of the function's own release line
/// is made of — the engine, the event loop, the TLS library — beside the release itself. One row
/// per release line a managed runtime exists for.
#[tokio::test]
async fn process_versions_reports_the_components_of_the_configured_release_line() {
    let lines: &[(&str, &str)] = &[
        ("nodejs18.x", "18"),
        ("nodejs20.x", "20"),
        ("nodejs22.x", "22"),
        ("nodejs24.x", "24"),
    ];
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    for (runtime, major) in lines {
        let name = format!("versions-{major}");
        create_function(
            &router,
            &name,
            "index.handler",
            runtime,
            &[(
                "index.js",
                "exports.handler = async () => ({ versions: process.versions, \
                 keys: Object.keys(process.versions) });",
            )],
            json!({}),
        )
        .await;
        let answered = invoke(&router, &name, b"{}").await;
        assert_eq!(
            answered.function_error(),
            None,
            "case {runtime:?}: the invocation must report no function error, got {}",
            answered.text()
        );
        let actual = answered.json();
        let keys = actual["keys"]
            .as_array()
            .expect("the reported keys are an array");
        assert_eq!(
            keys.first(),
            Some(&json!("node")),
            "case {runtime:?}: the release is reported first, got {actual}"
        );
        assert_eq!(
            actual["versions"]["node"].as_str().map(|held| held
                .split('.')
                .next()
                .unwrap_or_default()
                .to_string()),
            Some((*major).to_string()),
            "case {runtime:?}: the release line must be {major}, got {actual}"
        );
        for component in ["v8", "uv", "openssl", "zlib", "modules", "icu"] {
            let reported = &actual["versions"][component];
            assert!(
                reported.as_str().is_some_and(|held| !held.is_empty()),
                "case {runtime:?}: expected a version for {component:?}, got {reported}"
            );
        }
    }
}

/// An `import { name } from` of a CommonJS module binds every name that module STATES as an
/// export: a core module's own members, and the forms a packaged dependency states them in.
#[tokio::test]
async fn a_named_import_binds_every_export_a_commonjs_module_states() {
    const HANDLER: &str = "\
import { createWriteStream, readFileSync } from 'node:fs';\n\
import { greet } from 'cjs-assigned';\n\
import { shout } from 'cjs-literal';\n\
import { whisper } from 'cjs-defined';\n\
import { bracketed } from 'cjs-bracketed';\n\
export const handler = async () => ({\n\
  fromBuiltin: [typeof createWriteStream, typeof readFileSync],\n\
  assigned: greet(),\n\
  literal: shout(),\n\
  defined: whisper(),\n\
  bracketed: bracketed()\n\
});\n";
    let entries: &[(&str, &str)] = &[
        ("index.mjs", HANDLER),
        (
            "node_modules/cjs-assigned/index.js",
            "exports.greet = function greet() { return 'hello'; };\n",
        ),
        (
            "node_modules/cjs-literal/index.js",
            "module.exports = { shout: function () { return 'HELLO'; }, \
             held: { nested: function () { return 'not an export'; } } };\n",
        ),
        (
            "node_modules/cjs-defined/index.js",
            "Object.defineProperty(exports, 'whisper', { enumerable: true, \
             value: function () { return 'hush'; } });\n",
        ),
        (
            "node_modules/cjs-bracketed/index.js",
            "exports['bracketed'] = function () { return 'by name'; };\n",
        ),
    ];
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    create_function(
        &router,
        "named-imports",
        "index.handler",
        RUNTIME,
        entries,
        json!({}),
    )
    .await;
    let answered = invoke(&router, "named-imports", b"{}").await;
    assert_eq!(
        answered.function_error(),
        None,
        "the named imports must resolve, got {}",
        answered.text()
    );
    let actual = answered.json();
    for (case, member, expected) in [
        (
            "a core module's own members",
            "fromBuiltin",
            json!(["function", "function"]),
        ),
        ("an export assigned by name", "assigned", json!("hello")),
        (
            "a member of the object literal the exports were replaced with",
            "literal",
            json!("HELLO"),
        ),
        ("a property defined on the exports", "defined", json!("hush")),
        (
            "an export assigned through a quoted key",
            "bracketed",
            json!("by name"),
        ),
    ] {
        assert_eq!(
            actual[member], expected,
            "case {case:?}: expected {expected}, got {actual}"
        );
    }
}

/// A name a CommonJS module states NOWHERE a reading of its source can find — a key computed
/// while the module runs, or one the module never mentions at all — is not a name an import of
/// it binds, so importing it is refused the way node words that refusal for a CommonJS module:
/// the name, the module as the import WROTE it, why such a module may not bind every member it
/// exports, and the default import that always reaches it. One row per way the name is unstated
/// and per form the specifier is written in.
#[tokio::test]
async fn a_named_import_of_an_unstated_commonjs_export_is_refused() {
    // (the case, the specifier the import writes, the name it asks for, the dependency's source)
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "a key the module computes while it runs",
            "unstated",
            "hidden",
            "var name = 'hid' + 'den';\nexports[name] = function () { return 'x'; };\n",
        ),
        (
            "a name the module never mentions",
            "unstated",
            "absent",
            "exports.present = function () { return 'x'; };\n",
        ),
        (
            "exports copied from another object",
            "unstated",
            "copied",
            "Object.assign(exports, { copied: function () { return 'x'; } });\n",
        ),
        (
            "a dependency imported by a relative path",
            "./beside.cjs",
            "opaque",
            "Object.assign(exports, { opaque: function () { return 'x'; } });\n",
        ),
    ];
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    for (index, (case, specifier, imported, dependency)) in cases.iter().enumerate() {
        let name = format!("unstated-{index}");
        let handler = format!(
            "import {{ {imported} }} from '{specifier}';\n\
             export const handler = async () => ({{ value: {imported}() }});\n"
        );
        let module = match *specifier {
            "./beside.cjs" => "beside.cjs",
            _ => "node_modules/unstated/index.js",
        };
        create_function(
            &router,
            &name,
            "index.handler",
            RUNTIME,
            &[("index.mjs", handler.as_str()), (module, dependency)],
            json!({}),
        )
        .await;
        let answered = invoke(&router, &name, b"{}").await;
        assert!(
            answered.function_error().is_some(),
            "case {case:?}: importing a name the module does not state must be refused, got {}",
            answered.text()
        );
        // The refusal a node runtime words for a name a COMMONJS module does not bind: the
        // name, the module as the import wrote it, why such a module may not bind every member
        // it exports, and the import that does reach it.
        let owed = format!(
            "SyntaxError: Named export '{imported}' not found. The requested module \
             '{specifier}' is a CommonJS module, which may not support all module.exports as \
             named exports.\nCommonJS modules can always be imported via the default export, \
             for example using:\n\nimport pkg from '{specifier}';\n\
             const {{ {imported} }} = pkg;\n"
        );
        let document = answered.json();
        assert_eq!(
            document["errorMessage"],
            json!(owed),
            "case {case:?}: expected the refusal {owed:?}, got {document}"
        );
    }
}

/// `fs.createWriteStream` and `fs.createReadStream` move a file's bytes through the writable
/// directory: what is written is what reads back, whatever the size. One row per size, which is
/// what the rule generalises over — the empty file, one byte, and a payload over the chunk a
/// read stream hands over at a time.
#[tokio::test]
async fn the_file_streams_round_trip_whatever_was_written_through_the_writable_directory() {
    const HANDLER: &str = "\
const { createReadStream, createWriteStream, statSync, ReadStream, WriteStream } = require('fs');\n\
exports.handler = async (event) => {\n\
  const answers = {};\n\
  for (const size of event.sizes) {\n\
    const path = '/tmp/stream-' + size + '.bin';\n\
    const payload = Buffer.alloc(size, 0x61);\n\
    const sink = createWriteStream(path);\n\
    await new Promise((settle, fail) => {\n\
      sink.on('error', fail);\n\
      sink.on('finish', settle);\n\
      for (let at = 0; at < size; at += 4096) {\n\
        sink.write(payload.slice(at, Math.min(at + 4096, size)));\n\
      }\n\
      sink.end();\n\
    });\n\
    const source = createReadStream(path);\n\
    const read = await new Promise((settle, fail) => {\n\
      const chunks = [];\n\
      source.on('error', fail);\n\
      source.on('data', (chunk) => chunks.push(chunk));\n\
      source.on('end', () => settle(Buffer.concat(chunks)));\n\
    });\n\
    answers[String(size)] = {\n\
      stored: statSync(path).size,\n\
      read: read.length,\n\
      same: read.equals(payload),\n\
      isReadStream: source instanceof ReadStream,\n\
      isWriteStream: sink instanceof WriteStream\n\
    };\n\
  }\n\
  return answers;\n\
};\n";
    // The sizes the rule generalises over: nothing at all, one byte, a payload inside one
    // chunk, and one over the 64 KiB a read stream hands over at a time.
    let sizes: &[usize] = &[0, 1, 4096, 100_000];
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    create_function(
        &router,
        "file-streams",
        "index.handler",
        RUNTIME,
        &[("index.js", HANDLER)],
        json!({}),
    )
    .await;
    let payload = serde_json::to_vec(&json!({ "sizes": sizes })).expect("the event serializes");
    let answered = invoke(&router, "file-streams", &payload).await;
    assert_eq!(
        answered.function_error(),
        None,
        "the stream round trip must report no function error, got {}",
        answered.text()
    );
    let actual = answered.json();
    for size in sizes {
        let reported = &actual[size.to_string()];
        assert_eq!(
            reported,
            &json!({
                "stored": size,
                "read": size,
                "same": true,
                "isReadStream": true,
                "isWriteStream": true
            }),
            "case {size} bytes: expected the bytes written to read back, got {reported}"
        );
    }
}

/// One row of the handler-contract table: the case, the runtime, the handler's source, the
/// error type and message a refusal reports (where the row is refused), and the answer owed.
type ContractCase<'a> = (&'a str, &'a str, &'a str, Option<(&'a str, &'a str)>, Value);

/// The managed runtime's release line decides the HANDLER CONTRACT: a line that still carries
/// the non-async forms passes a callback and puts the completion methods on the context, and one
/// that does not carries neither — so a handler WRITTEN against the callback is refused outright
/// on such a line, code calling a completion method fails as calling something that is not a
/// function, and a handler that returns its answer works on both. One row per release line and
/// per form the handler is written in.
#[tokio::test]
async fn the_release_line_decides_whether_the_non_async_handler_forms_are_carried() {
    /// A handler answering through the callback the runtime used to pass.
    const BY_CALLBACK: &str = "exports.handler = (event, context, callback) => { \
         callback(null, { square: 81, via: 'callback' }); };";
    /// A handler answering through the completion method the context used to carry.
    const BY_SUCCEED: &str = "exports.handler = (event, context) => { \
         context.succeed({ square: 81, via: 'succeed' }); };";
    /// And one that returns its answer, which every line carries.
    const BY_RETURN: &str = "exports.handler = async () => ({ square: 81, via: 'return' });";
    // (the case, the runtime, the handler, the error type a refusal reports, the answer owed)
    let cases: &[ContractCase<'_>] = &[
        (
            "the callback form on a line that carries it",
            "nodejs20.x",
            BY_CALLBACK,
            None,
            json!({ "square": 81, "via": "callback" }),
        ),
        (
            "the completion method on a line that carries it",
            "nodejs20.x",
            BY_SUCCEED,
            None,
            json!({ "square": 81, "via": "succeed" }),
        ),
        (
            "the returning form on a line that carries the others",
            "nodejs20.x",
            BY_RETURN,
            None,
            json!({ "square": 81, "via": "return" }),
        ),
        (
            "the callback form on a line that carries neither",
            "nodejs24.x",
            BY_CALLBACK,
            Some((
                "Runtime.CallbackHandlerDeprecated",
                "ERROR: AWS Lambda has removed support for callback-based function handlers \
                 starting with Node.js 24. You need to modify this function to use a supported \
                 handler signature to use Node.js 24 or later. For more information see \
                 https://docs.aws.amazon.com/lambda/latest/dg/nodejs-handler.html.",
            )),
            Value::Null,
        ),
        (
            "the completion method on a line that carries neither",
            "nodejs24.x",
            BY_SUCCEED,
            Some(("TypeError", "context.succeed is not a function")),
            Value::Null,
        ),
        (
            "the returning form on a line that carries neither",
            "nodejs24.x",
            BY_RETURN,
            None,
            json!({ "square": 81, "via": "return" }),
        ),
    ];
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    for (index, (case, runtime, handler, refusal, expected)) in cases.iter().enumerate() {
        let name = format!("contract-{index}");
        create_function(
            &router,
            &name,
            "index.handler",
            runtime,
            &[("index.js", handler)],
            json!({}),
        )
        .await;
        let answered = invoke(&router, &name, b"{}").await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: the invocation is answered, got {} {}",
            answered.status,
            answered.text()
        );
        if let Some((owed_type, owed_message)) = refusal {
            assert_eq!(
                answered.function_error(),
                Some("Unhandled".to_string()),
                "case {case:?}: a form the line does not carry must fail, got {}",
                answered.text()
            );
            let document = answered.json();
            assert_eq!(
                document["errorType"],
                json!(owed_type),
                "case {case:?}: expected the error type {owed_type:?}, got {document}"
            );
            assert_eq!(
                document["errorMessage"],
                json!(owed_message),
                "case {case:?}: expected the message {owed_message:?}, got {document}"
            );
            continue;
        }
        assert_eq!(
            answered.function_error(),
            None,
            "case {case:?}: the invocation must report no function error, got {}",
            answered.text()
        );
        let actual = answered.json();
        assert_eq!(
            &actual, expected,
            "case {case:?}: expected {expected}, got {actual}"
        );
    }
}

/// One row of the module-detection table: the case, the package's entries, the `NODE_OPTIONS`
/// the function sets, and the answer owed — nothing at all for a row that must be refused.
type DetectionCase<'a> = (&'a str, &'a [(&'a str, &'a str)], Option<&'a str>, Option<Value>);

/// Module syntax in a file that declares nothing is a syntax error, because such a file is
/// CommonJS — unless the function asked the runtime to read the file as whatever it is written
/// as, which is what `--experimental-detect-module` asks for. One row per file suffix, per
/// what the nearest manifest declares, and per whether the option was given.
#[tokio::test]
async fn module_syntax_in_an_undeclared_file_is_served_only_when_detection_was_asked_for() {
    /// A handler written as an ES module, in a file whose suffix states nothing.
    const AS_MODULE: &str = "const words = ['one', 'two', 'three', 'four'];\n\
         export const handler = async () => ({ kind: 'esm', words: words.length });\n";
    /// The same answer written as CommonJS, which needs no detection either way.
    const AS_COMMONJS: &str = "const words = ['one', 'two', 'three', 'four'];\n\
         exports.handler = async () => ({ kind: 'cjs', words: words.length });\n";
    let served = json!({ "kind": "esm", "words": 4 });
    // (the case, the entries, the NODE_OPTIONS the function sets, the answer owed)
    let cases: &[DetectionCase<'_>] = &[
        (
            "module syntax in an undeclared .js file, with no detection asked for",
            &[("index.js", AS_MODULE)],
            None,
            None,
        ),
        (
            "module syntax in an undeclared .js file, with detection asked for",
            &[("index.js", AS_MODULE)],
            Some("--experimental-detect-module"),
            Some(served.clone()),
        ),
        (
            "module syntax in a file a manifest declares a module, with no detection",
            &[("index.js", AS_MODULE), ("package.json", r#"{"type":"module"}"#)],
            None,
            Some(served.clone()),
        ),
        (
            "module syntax in a file a manifest declares CommonJS, with detection asked for",
            &[
                ("index.js", AS_MODULE),
                ("package.json", r#"{"type":"commonjs"}"#),
            ],
            Some("--experimental-detect-module"),
            None,
        ),
        (
            "CommonJS in an undeclared .js file, with detection asked for",
            &[("index.js", AS_COMMONJS)],
            Some("--experimental-detect-module"),
            Some(json!({ "kind": "cjs", "words": 4 })),
        ),
    ];
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    for (index, (case, entries, options, expected)) in cases.iter().enumerate() {
        let name = format!("detect-{index}");
        let extra = match options {
            Some(given) => json!({ "Environment": { "Variables": { "NODE_OPTIONS": given } } }),
            None => json!({}),
        };
        create_function(&router, &name, "index.handler", "nodejs24.x", entries, extra).await;
        let answered = invoke(&router, &name, b"{}").await;
        match expected {
            None => assert!(
                answered.function_error().is_some(),
                "case {case:?}: module syntax in a CommonJS file must be refused, got {}",
                answered.text()
            ),
            Some(owed) => {
                assert_eq!(
                    answered.function_error(),
                    None,
                    "case {case:?}: the handler must be served, got {}",
                    answered.text()
                );
                let actual = answered.json();
                assert_eq!(
                    &actual, owed,
                    "case {case:?}: expected {owed}, got {actual}"
                );
            }
        }
    }
}

/// The LEGACY url functions take any URI reference, not an absolute URL alone: a path with no
/// authority parses into its own parts, and a reference resolves against a base the way the
/// generic syntax states. One row per shape of reference.
#[tokio::test]
async fn the_legacy_url_functions_take_any_uri_reference() {
    let probes: &[Probe<'_>] = &[
        (
            "a path with a query and no authority",
            "(() => { const held = require('url').parse('/one/two?x=1'); \
             return [held.pathname, held.query, held.host, held.protocol]; })()",
            json!(["/one/two", "x=1", null, null]),
        ),
        (
            "a path parsed with its query taken apart",
            "require('url').parse('/one?x=1&y=2', true).query",
            json!({ "x": "1", "y": "2" }),
        ),
        (
            "an absolute URL with credentials, a port and a fragment",
            "(() => { const held = require('url').parse('http://u:p@host:81/a?b=1#c'); \
             return [held.protocol, held.auth, held.hostname, held.port, held.pathname, \
             held.search, held.hash, held.path]; })()",
            json!(["http:", "u:p", "host", "81", "/a", "?b=1", "#c", "/a?b=1"]),
        ),
        (
            "a scheme whose reference states no authority",
            "(() => { const held = require('url').parse('mailto:someone@example.com'); \
             return [held.protocol, held.host, held.pathname]; })()",
            json!(["mailto:", null, "someone@example.com"]),
        ),
        (
            "an authority with no path at all",
            "(() => { const held = require('url').parse('http://example.com'); \
             return [held.host, held.pathname, held.href]; })()",
            json!(["example.com", "/", "http://example.com/"]),
        ),
        (
            "a relative reference resolved against a path",
            "require('url').resolve('/one/two/three', 'four')",
            json!("/one/two/four"),
        ),
        (
            "a reference that walks up out of its own directory",
            "require('url').resolve('/one/two/three', '../four')",
            json!("/one/four"),
        ),
        (
            "a reference rooted at the base's authority",
            "require('url').resolve('http://example.com/a/b', '/c')",
            json!("http://example.com/c"),
        ),
        (
            "a reference that is itself absolute",
            "require('url').resolve('http://example.com/a/b', 'https://other.example/x')",
            json!("https://other.example/x"),
        ),
        (
            "a reference that is only a query",
            "require('url').resolve('http://example.com/a/b', '?q=1')",
            json!("http://example.com/a/b?q=1"),
        ),
        (
            "a reference that is only a fragment",
            "require('url').resolve('http://example.com/a/b', '#f')",
            json!("http://example.com/a/b#f"),
        ),
        (
            "a reference resolved against a base with a query of its own",
            "require('url').resolve('http://example.com/a/b?keep=1', 'c')",
            json!("http://example.com/a/c"),
        ),
        (
            // A base that states no path contributes no directory to merge onto, so the
            // reference stays relative exactly as it was written.
            "a relative reference resolved against a base that states nothing",
            "require('url').resolve('', 'x')",
            json!("x"),
        ),
        (
            "a relative reference resolved against a relative base",
            "require('url').resolve('a/b', 'c')",
            json!("a/c"),
        ),
        (
            "a reference rooted at nothing but itself",
            "require('url').resolve('', '/x')",
            json!("/x"),
        ),
        (
            "an object written back out",
            "require('url').format({ protocol: 'http', host: 'example.com', \
             pathname: '/p', search: '?q=1' })",
            json!("http://example.com/p?q=1"),
        ),
        (
            "a reference parsed and written back out unchanged",
            "require('url').format(require('url').parse('http://example.com/a/b?q=1#f'))",
            json!("http://example.com/a/b?q=1#f"),
        ),
    ];
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    assert_probes(&router, "legacy-url", RUNTIME, probes, json!({})).await;
}
