// SPDX-License-Identifier: CC0-1.0

//! What the engine of a web function run answers, and what bounds and contains it.
//!
//! Every case drives [`super::run_bounded`] — the ONE path a request to a published
//! endpoint takes — over a package staged as the registry holds one, so a rule proved here
//! is the rule the data plane applies.

use std::collections::BTreeMap;
use std::time::Duration;

use super::super::code_package::DeploymentPackage;
use super::{run_bounded, Bounds, HandlerOutcome, HandlerRequest, RUN_ENGINE_CHECKS};

/// The runtime identifier the cases that go through [`super::serve_handler`] run under, as a
/// build configuration names one.
const RUNTIME: &str = "nodejs24.x";

/// A package of the files `entries`.
fn package(entries: &[(&str, &str)]) -> DeploymentPackage {
    DeploymentPackage {
        files: entries
            .iter()
            .map(|(path, source)| ((*path).to_string(), (*source).to_string()))
            .collect(),
    }
}

/// A `GET` of `url`, as a client sends one to a published address.
fn get(url: &str) -> HandlerRequest {
    HandlerRequest {
        method: "GET".to_string(),
        url: url.to_string(),
        headers: vec![("host".to_string(), "127.0.0.1:8080".to_string())],
        body: Vec::new(),
    }
}

/// Run `files` against `request` with the budget one request has.
fn served(files: &[(&str, &str)], request: &HandlerRequest) -> HandlerOutcome {
    run_bounded(
        &package(files),
        &BTreeMap::new(),
        "24.0.0",
        Bounds::new(Duration::from_secs(5), RUN_ENGINE_CHECKS),
        request,
    )
    .outcome
}

/// The status and body of an answer, or a panic naming what the run came to instead.
fn answered(case: &str, outcome: &HandlerOutcome) -> (u16, String) {
    match outcome {
        HandlerOutcome::Answered(answer) => (
            answer.status,
            String::from_utf8_lossy(&answer.body).to_string(),
        ),
        other => panic!("case {case:?}: expected the web function to answer, got {other:?}"),
    }
}

/// One row of the served table: the case, the package's files, and the status and body the
/// code answers with.
type ServedRow<'a> = (&'a str, Vec<(&'a str, &'a str)>, u16, &'a str);

/// One row of the no-response table: the case, the package's files, and what the outcome's
/// clause must name.
type NoResponseRow<'a> = (&'a str, Vec<(&'a str, &'a str)>, &'a str);

/// RULE: what a client is served at an endpoint's address is the response the revision's
/// own code produced — its status, its headers and its body — whatever module form the
/// package ships that code in and however the code answers.
///
/// The rows span the forms a Node.js package takes: a CommonJS entry, an ES module entry, an
/// entry named by `package.json`'s `main`, a `require` of a sibling file, an `import` of
/// one, a bundled dependency under `node_modules`, a JSON import, an asynchronous handler
/// and a handler that answers from a timer.
#[test]
fn a_request_is_answered_by_the_code_the_package_ships() {
    // (case, the package's files, the expected status, the expected body)
    let rows: Vec<ServedRow<'_>> = vec![
        (
            "a CommonJS entry",
            vec![(
                "index.js",
                "const http = require('http');\n\
                 http.createServer((req, res) => {\n\
                   res.writeHead(200, { 'content-type': 'text/plain' });\n\
                   res.end('hello from commonjs');\n\
                 }).listen(8080);\n",
            )],
            200,
            "hello from commonjs",
        ),
        (
            "an ES module entry",
            vec![(
                "index.mjs",
                "import http from 'node:http';\n\
                 http.createServer((req, res) => {\n\
                   res.statusCode = 201;\n\
                   res.end('hello from esm');\n\
                 }).listen(8080);\n",
            )],
            201,
            "hello from esm",
        ),
        (
            "an entry named by package.json main",
            vec![
                ("package.json", "{\"main\": \"server/app.js\"}"),
                (
                    "server/app.js",
                    "require('http').createServer((req, res) => res.end('from main')).listen(3000);",
                ),
            ],
            200,
            "from main",
        ),
        (
            "a .js entry read as an ES module because the package says so",
            vec![
                ("package.json", "{\"type\": \"module\"}"),
                (
                    "index.js",
                    "import { createServer } from 'http';\n\
                     createServer((req, res) => res.end('typed module')).listen(8080);\n",
                ),
            ],
            200,
            "typed module",
        ),
        (
            "a require of a sibling file",
            vec![
                (
                    "index.js",
                    "const { greet } = require('./lib/greet');\n\
                     require('http').createServer((req, res) => res.end(greet())).listen(8080);\n",
                ),
                (
                    "lib/greet.js",
                    "exports.greet = () => 'from a sibling';",
                ),
            ],
            200,
            "from a sibling",
        ),
        (
            "an import of a sibling ES module",
            vec![
                (
                    "index.mjs",
                    "import http from 'http';\n\
                     import { greet } from './lib/greet.mjs';\n\
                     http.createServer((req, res) => res.end(greet())).listen(8080);\n",
                ),
                (
                    "lib/greet.mjs",
                    "export const greet = () => 'from an imported module';",
                ),
            ],
            200,
            "from an imported module",
        ),
        (
            "an import of a CommonJS sibling",
            vec![
                (
                    "index.mjs",
                    "import http from 'http';\n\
                     import greeter from './lib/greet.cjs';\n\
                     http.createServer((req, res) => res.end(greeter.greet())).listen(8080);\n",
                ),
                ("lib/greet.cjs", "module.exports.greet = () => 'from cjs';"),
            ],
            200,
            "from cjs",
        ),
        (
            "a bundled dependency under node_modules",
            vec![
                (
                    "index.js",
                    "const { body } = require('tiny-app');\n\
                     require('http').createServer((req, res) => res.end(body)).listen(8080);\n",
                ),
                (
                    "node_modules/tiny-app/package.json",
                    "{\"main\": \"lib/index.js\"}",
                ),
                (
                    "node_modules/tiny-app/lib/index.js",
                    "module.exports = { body: 'from a dependency' };",
                ),
            ],
            200,
            "from a dependency",
        ),
        (
            "a JSON file the code reads",
            vec![
                (
                    "index.js",
                    "const held = require('./data.json');\n\
                     require('http').createServer((req, res) => res.end(held.body)).listen(8080);\n",
                ),
                ("data.json", "{\"body\": \"from json\"}"),
            ],
            200,
            "from json",
        ),
        (
            "an asynchronous handler",
            vec![(
                "index.js",
                "const http = require('http');\n\
                 const later = () => new Promise((resolve) => resolve('after a promise'));\n\
                 http.createServer(async (req, res) => {\n\
                   res.end(await later());\n\
                 }).listen(8080);\n",
            )],
            200,
            "after a promise",
        ),
        (
            "a handler that answers from a timer",
            vec![(
                "index.js",
                "require('http').createServer((req, res) => {\n\
                   setTimeout(() => res.end('after a timer'), 1500);\n\
                 }).listen(8080);\n",
            )],
            200,
            "after a timer",
        ),
        (
            "a server registered from a settled promise",
            vec![(
                "index.mjs",
                "const http = await import('node:http');\n\
                 http.default.createServer((req, res) => res.end('late server')).listen(8080);\n",
            )],
            200,
            "late server",
        ),
    ];
    for (case, files, status, body) in rows {
        let outcome = served(&files, &get("/"));
        let (answered_status, answered_body) = answered(case, &outcome);
        assert_eq!(
            (answered_status, answered_body.as_str()),
            (status, body),
            "case {case:?}: expected {status} {body:?}, got {answered_status} {answered_body:?}"
        );
    }
}

/// RULE: the request the code is handed is the request the client sent — its method, its
/// path and query, its headers and its body — so a handler that answers from them answers
/// about that request.
#[test]
fn the_code_is_handed_the_request_the_client_sent() {
    let files = [(
        "index.js",
        "const http = require('http');\n\
         http.createServer((req, res) => {\n\
           let body = '';\n\
           req.on('data', (chunk) => { body += chunk; });\n\
           req.on('end', () => {\n\
             res.setHeader('content-type', 'application/json');\n\
             res.end(JSON.stringify({ method: req.method, url: req.url,\n\
                                      host: req.headers.host, sent: body }));\n\
           });\n\
         }).listen(8080);\n",
    )];
    // (case, the method, the path and query, the body)
    let rows: [(&str, &str, &str, &str); 5] = [
        ("a GET of the root", "GET", "/", ""),
        ("a GET deeper in the path", "GET", "/items/42", ""),
        ("a GET with a query", "GET", "/items?page=2&q=a+b", ""),
        ("a POST with a body", "POST", "/orders", "{\"id\":7}"),
        ("a DELETE", "DELETE", "/sessions/9", ""),
    ];
    for (case, method, url, body) in rows {
        let request = HandlerRequest {
            method: method.to_string(),
            url: url.to_string(),
            headers: vec![("host".to_string(), "127.0.0.1:8080".to_string())],
            body: body.as_bytes().to_vec(),
        };
        let outcome = served(&files, &request);
        let (status, answered_body) = answered(case, &outcome);
        let read: ::serde_json::Value =
            ::serde_json::from_str(&answered_body).unwrap_or_default();
        let member = |name: &str| {
            read.get(name)
                .and_then(::serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        assert_eq!(status, 200, "case {case:?}: expected 200, got {status}");
        assert_eq!(
            (
                member("method"),
                member("url"),
                member("host"),
                member("sent")
            ),
            (
                method.to_string(),
                url.to_string(),
                "127.0.0.1:8080".to_string(),
                body.to_string()
            ),
            "case {case:?}: the handler saw {read:?}"
        );
    }
}

/// RULE: the headers the code set are the headers the client is served, in the order it set
/// them, and a header it replaced is served once.
#[test]
fn the_headers_the_code_set_are_the_headers_served() {
    let outcome = served(
        &[(
            "index.js",
            "require('http').createServer((req, res) => {\n\
               res.setHeader('x-first', 'one');\n\
               res.setHeader('X-Second', 'two');\n\
               res.setHeader('x-first', 'replaced');\n\
               res.end('headers');\n\
             }).listen(8080);\n",
        )],
        &get("/"),
    );
    let HandlerOutcome::Answered(answer) = outcome else {
        panic!("expected the web function to answer, got {outcome:?}");
    };
    assert_eq!(
        answer.headers,
        vec![
            ("X-Second".to_string(), "two".to_string()),
            ("x-first".to_string(), "replaced".to_string()),
        ],
        "expected the headers the code set, got {:?}",
        answer.headers
    );
}

/// RULE: the environment variables a revision configured are what the code reads, nothing of
/// the process this emulator runs in is reachable through them, and what the code reads about
/// the process it IS — its version, its architecture and the module it was started on — is
/// what this runtime was told rather than a fixed value.
#[test]
fn the_code_reads_the_revisions_own_environment() {
    let mut environment = BTreeMap::new();
    environment.insert("STAGE".to_string(), "beta".to_string());
    environment.insert("GREETING".to_string(), "hei".to_string());
    let outcome = run_bounded(
        &package(&[
            ("package.json", "{\"main\": \"src/server.js\"}"),
            (
                "src/server.js",
                "require('http').createServer((req, res) => {\n\
                   res.end(JSON.stringify({ stage: process.env.STAGE,\n\
                                            greeting: process.env.GREETING,\n\
                                            path: process.env.PATH === undefined,\n\
                                            home: process.env.HOME === undefined,\n\
                                            version: process.version,\n\
                                            arch: process.arch,\n\
                                            started: process.argv[1] }));\n\
                 }).listen(8080);\n",
            ),
        ]),
        &environment,
        "24.0.0",
        Bounds::new(Duration::from_secs(5), RUN_ENGINE_CHECKS),
        &get("/"),
    );
    let (_, body) = answered("the revision's environment", &outcome.outcome);
    let read: ::serde_json::Value = ::serde_json::from_str(&body).unwrap_or_default();
    assert_eq!(
        read,
        ::serde_json::json!({
            "stage": "beta",
            "greeting": "hei",
            "path": true,
            "home": true,
            "version": "v24.0.0",
            // The architecture Node itself reports, which is not the machine's own spelling
            // of it.
            "arch": "x64",
            // The module Node was pointed at, which is the entry this package resolved to.
            "started": "/var/task/src/server.js",
        }),
        "expected the revision's own environment, got {read:?}"
    );
}

/// RULE: a run that produces no response is reported as the run it was, and never as a
/// response — a package that registers no server, code that answers nothing, and code that
/// raises while ANSWERING. Code that raises while it is being LOADED is reported apart from
/// these, as the initialization failure it is
/// ([`a_run_whose_code_raised_while_loading_is_reported_as_an_initialization_failure`]).
#[test]
fn a_run_that_answers_nothing_is_reported_as_what_it_was() {
    // (case, the package's files, what the outcome's clause must name)
    let rows: Vec<NoResponseRow<'_>> = vec![
        (
            "a package that registers no server",
            vec![("index.js", "const held = 1 + 1;")],
            "registered no HTTP server",
        ),
        (
            "a handler that raises",
            vec![(
                "index.js",
                "require('http').createServer(() => { throw new Error('handler failed'); })\n\
                   .listen(8080);\n",
            )],
            "handler failed",
        ),
        (
            "a handler that answers nothing",
            vec![(
                "index.js",
                "require('http').createServer((req, res) => { res.statusCode = 204; })\n\
                   .listen(8080);\n",
            )],
            "did not answer the request",
        ),
        (
            "a package with no entry module",
            vec![("readme.md", "no code here")],
            "no module to start",
        ),
    ];
    for (case, files, expected) in rows {
        let outcome = served(&files, &get("/"));
        let HandlerOutcome::NoResponse(reason) = &outcome else {
            panic!("case {case:?}: expected no response, got {outcome:?}");
        };
        assert!(
            reason.contains(expected),
            "case {case:?}: expected a clause naming {expected:?}, got {reason:?}"
        );
    }
}

/// One row of the init-failure table: the case, the package's files, what the failure's
/// message must name, and the lines the code wrote before it raised.
type InitFailureRow<'a> = (&'a str, Vec<(&'a str, &'a str)>, &'a str, Vec<&'a str>);

/// RULE: code that raises while it is being LOADED never reached the point of serving, so the
/// run is reported as the INITIALIZATION failure it is, carrying the message the code's own
/// error worded — and the lines the code wrote before it raised are reported with it, because
/// they are what the function's log groups receive.
///
/// The rows span what the rule generalises over: the module form the package ships
/// (CommonJS, ES module), the kind of error the load raises (one the code threw itself, one
/// the module resolution raised, one the language raised while compiling) and whether the
/// code had written anything before it raised.
#[test]
fn a_run_whose_code_raised_while_loading_is_reported_as_an_initialization_failure() {
    // (case, the package's files, what the failure's message must name, the lines the code
    // wrote before it raised)
    let rows: Vec<InitFailureRow<'_>> = vec![
        (
            "a CommonJS package whose code throws",
            vec![("index.js", "throw new Error('no good');")],
            "no good",
            Vec::new(),
        ),
        (
            "an ES module whose code throws",
            vec![("index.mjs", "throw new Error('no good either');")],
            "no good either",
            Vec::new(),
        ),
        (
            "code that logs and then throws",
            vec![(
                "index.js",
                "console.log('marker boot');\nthrow new Error('marker refused to start');\n",
            )],
            "marker refused to start",
            vec!["marker boot"],
        ),
        (
            "a require of a module that is not there",
            vec![("index.js", "require('./missing');")],
            "Cannot find module",
            Vec::new(),
        ),
        (
            "an entry module that does not compile",
            vec![("index.js", "const held = ;")],
            "unexpected token",
            Vec::new(),
        ),
    ];
    for (case, files, expected, wrote) in rows {
        let report = run_bounded(
            &package(&files),
            &BTreeMap::new(),
            "24.0.0",
            Bounds::new(Duration::from_secs(5), RUN_ENGINE_CHECKS),
            &get("/"),
        );
        let HandlerOutcome::InitFailed(raised) = &report.outcome else {
            panic!("case {case:?}: expected an initialization failure, got {report:?}");
        };
        assert!(
            raised.contains(expected),
            "case {case:?}: expected the message the code raised to name {expected:?}, got \
             {raised:?}"
        );
        assert_eq!(
            report.output, wrote,
            "case {case:?}: expected the lines the code wrote before it raised, got {:?}",
            report.output
        );
    }
}

/// RULE: a package's INITIALIZATION finishes before the request reaches it, as it does in
/// Node: by the time the code is handed a request, the callbacks its startup scheduled for
/// NOW have run — the one a server reports itself listening in, an immediate, a zero-delay
/// timer — and a callback it scheduled for LATER has not, because that instant has not come.
///
/// Asserted FROM GUEST CODE: the handler answers with the list of callbacks that had already
/// run when it was called, so what is read back is the code's own account of its startup.
#[test]
fn a_packages_startup_finishes_before_the_request_reaches_it() {
    let report = run_bounded(
        &package(&[(
            "index.js",
            "const ran = [];\n\
             console.log('boot');\n\
             setImmediate(() => { ran.push('immediate'); });\n\
             setTimeout(() => { ran.push('zero delay'); }, 0);\n\
             setTimeout(() => { ran.push('later'); }, 5000);\n\
             require('http').createServer((req, res) => {\n\
               res.writeHead(200, { 'content-type': 'application/json' });\n\
               res.end(JSON.stringify(ran));\n\
             }).listen(8080, () => { ran.push('listening'); console.log('listening'); });\n",
        )]),
        &BTreeMap::new(),
        "24.0.0",
        Bounds::new(Duration::from_secs(5), RUN_ENGINE_CHECKS),
        &get("/"),
    );
    let (_, body) = answered("a package that reports its own startup", &report.outcome);
    let read: ::serde_json::Value = ::serde_json::from_str(&body).unwrap_or_default();
    assert_eq!(
        read,
        ::serde_json::json!(["immediate", "zero delay", "listening"]),
        "expected the startup's own due callbacks to have run before the request, got {read:?}"
    );
    assert_eq!(
        report.output,
        vec!["boot".to_string(), "listening".to_string()],
        "expected the lines the startup wrote, got {:?}",
        report.output
    );
}

/// RULE: a run reports WHERE in its output the lines it wrote while SERVING the request
/// begin. Everything the code wrote while it was being loaded and initialized comes before
/// that boundary; everything from it on it wrote with the request in hand — which is what the
/// records of those lines report them as (`super::super::function_logs`). A run the request
/// never reached, one whose code raised while loading among them, has every line of its
/// output before the boundary.
///
/// The rows span what the rule generalises over: lines written in one phase, in both, in
/// neither, and a run that never got past loading at all.
#[test]
fn a_run_reports_which_of_its_lines_it_wrote_while_serving() {
    /// A server that logs `serving` for each request it answers.
    const SERVER: &str = "require('http').createServer((req, res) => {\n\
                            console.log('serving');\n\
                            res.writeHead(200, { 'content-type': 'text/plain' });\n\
                            res.end('ok');\n\
                          }).listen(8080);\n";
    // (case, the package's source, the lines the run wrote, where the ones it wrote while
    // serving begin)
    let rows: [(&str, String, &[&str], usize); 5] = [
        (
            "a line written while loading and one written while serving",
            format!("console.log('boot');\n{SERVER}"),
            &["boot", "serving"],
            1,
        ),
        (
            "two lines written while loading",
            format!("console.log('boot');\nconsole.log('ready');\n{SERVER}"),
            &["boot", "ready", "serving"],
            2,
        ),
        (
            "nothing written while loading",
            SERVER.to_string(),
            &["serving"],
            0,
        ),
        (
            "a server that writes nothing at all",
            "require('http').createServer((req, res) => { res.writeHead(200); res.end('ok'); })\n\
             .listen(8080);\n"
                .to_string(),
            &[],
            0,
        ),
        (
            "a run whose code raised while loading",
            "console.log('boot');\nthrow new Error('refused to start');\n".to_string(),
            &["boot"],
            1,
        ),
    ];
    for (case, source, wrote, serving_from) in rows {
        let report = run_bounded(
            &package(&[("index.js", &source)]),
            &BTreeMap::new(),
            "24.0.0",
            Bounds::new(Duration::from_secs(5), RUN_ENGINE_CHECKS),
            &get("/"),
        );
        let expected: Vec<String> = wrote.iter().map(|line| (*line).to_string()).collect();
        assert_eq!(
            (report.output.clone(), report.serving_from),
            (expected, serving_from),
            "case {case:?}: expected the lines the run wrote and where the served ones begin, \
             got {:?} from {}",
            report.output,
            report.serving_from
        );
    }
}

/// RULE: a message the GUEST worded is held and reported at the size ONE entry may carry,
/// whatever size the guest built it at — the lines it wrote and the message its error carried
/// are the same output channel, so a run cannot make this process hold, or a log group
/// receive, a string of its own sizing.
///
/// The rows span both halves of that channel and both sides of the ceiling.
#[test]
fn a_message_the_guest_worded_is_reported_at_the_entry_ceiling() {
    // How many characters the guest builds its oversized message from: far past the ceiling,
    // and well inside the memory one run may hold.
    let oversized = super::MAX_LOG_ENTRY_BYTES * 5;
    // (case, the package's source, what the run then holds)
    let rows: [(&str, String, bool); 3] = [
        (
            "an error message far past the ceiling",
            format!("throw new Error('x'.repeat({oversized}));"),
            true,
        ),
        (
            "a written line far past the ceiling",
            format!("console.log('y'.repeat({oversized}));\nthrow new Error('short');"),
            true,
        ),
        (
            "a message inside the ceiling",
            "console.log('a short line');\nthrow new Error('a short raise');".to_string(),
            false,
        ),
    ];
    for (case, source, oversize) in rows {
        let report = run_bounded(
            &package(&[("index.js", source.as_str())]),
            &BTreeMap::new(),
            "24.0.0",
            Bounds::new(Duration::from_secs(5), RUN_ENGINE_CHECKS),
            &get("/"),
        );
        let HandlerOutcome::InitFailed(raised) = &report.outcome else {
            panic!("case {case:?}: expected an initialization failure, got {report:?}");
        };
        assert!(
            raised.len() <= super::MAX_LOG_ENTRY_BYTES,
            "case {case:?}: expected the raise to be held within {} bytes, got {}",
            super::MAX_LOG_ENTRY_BYTES,
            raised.len()
        );
        for line in &report.output {
            assert!(
                line.len() <= super::MAX_LOG_ENTRY_BYTES,
                "case {case:?}: expected a written line to be held within {} bytes, got {}",
                super::MAX_LOG_ENTRY_BYTES,
                line.len()
            );
        }
        if !oversize {
            assert_eq!(
                (raised.as_str(), report.output.as_slice()),
                ("a short raise", ["a short line".to_string()].as_slice()),
                "case {case:?}: expected a message inside the ceiling to be kept whole, got \
                 {raised:?} and {:?}",
                report.output
            );
        }
    }
}

/// RULE: a run that STARTED the revision's own code is reported apart from a request that
/// reached no run of it at all — which is the fact that decides whether the function's log
/// groups hear about the request: a run that never loaded any of the code has no output to
/// report and no initialization to report the outcome of.
///
/// The rows span the ways a request reaches no code: a runtime this emulator runs no engine
/// for, and a package holding no module to start, beside a package that does run.
#[tokio::test]
async fn only_a_run_that_started_the_revisions_code_reports_one() {
    let server = package(&[(
        "index.js",
        "console.log('up');\nrequire('http').createServer((req, res) => res.end('ok'))\n  \
         .listen(8080);\n",
    )]);
    let served = super::serve_handler(
        ::std::sync::Arc::new(server.clone()),
        BTreeMap::new(),
        3,
        RUNTIME.to_string(),
        get("/"),
    )
    .await;
    assert!(
        served.started && served.output == vec!["up".to_string()],
        "expected a run that started the code to report it, got {served:?}"
    );

    let no_engine = super::serve_handler(
        ::std::sync::Arc::new(server),
        BTreeMap::new(),
        3,
        "python3.13".to_string(),
        get("/"),
    )
    .await;
    assert!(
        !no_engine.started && no_engine.output.is_empty(),
        "expected a request that reached no run to report none, got {no_engine:?}"
    );

    let no_module = run_bounded(
        &package(&[("readme.md", "no code here")]),
        &BTreeMap::new(),
        "24.0.0",
        Bounds::new(Duration::from_secs(5), RUN_ENGINE_CHECKS),
        &get("/"),
    );
    assert!(
        !no_module.started && no_module.output.is_empty(),
        "expected a package with no module to start to report no run, got {no_module:?}"
    );
}

/// RULE: the host reaches nothing from inside a run — no filesystem, no socket, no child
/// process, no host thread and no host library — so a module this runtime implements no
/// object model for at all is not there, and a run that asks for one is refused from inside
/// the engine. The standard-library modules this runtime DOES supply without the capability
/// behind them are the other half of the same rule: they load and refuse the CALL
/// ([`the_code_runs_under_the_environment_the_runtime_identifier_names`]), and reach no host
/// function either.
///
/// Asserted FROM GUEST CODE: each row is the code's own attempt, and the answer it serves is
/// the refusal it got.
#[test]
fn no_host_surface_is_reachable_from_a_run() {
    // The module names Node registers for the host surfaces this runtime implements nothing
    // of: a filesystem, a stream socket, a child process, a host thread, a host library and
    // the engine's own internals.
    let refused = [
        "fs",
        "node:fs",
        "net",
        "child_process",
        "node:child_process",
        "worker_threads",
        "vm",
        "tls",
        "module",
        "v8",
    ];
    for name in refused {
        let source = format!(
            "require('http').createServer((req, res) => {{\n\
               try {{ require('{name}'); res.end('reached'); }}\n\
               catch (error) {{ res.end('refused:' + error.code); }}\n\
             }}).listen(8080);\n"
        );
        let outcome = served(&[("index.js", source.as_str())], &get("/"));
        let (_, body) = answered(name, &outcome);
        assert_eq!(
            body, "refused:MODULE_NOT_FOUND",
            "case {name:?}: the module must not be reachable from a run, got {body:?}"
        );
    }
    // The other half: the standard-library modules this runtime SUPPLIES without the
    // capability behind them. The release the runtime identifier names ships each, so the
    // IMPORT loads — what is refused is the call that would need the capability, which the
    // environment table asserts — and what the module can reach of the host is still nothing.
    for name in [
        "http2",
        "node:http2",
        "dgram",
        "cluster",
        "inspector",
        "node:inspector/promises",
        "repl",
        "wasi",
        "trace_events",
    ] {
        let source = format!(
            "require('http').createServer((req, res) => {{\n\
               try {{\n\
                 const held = require('{name}');\n\
                 const host = Object.keys(globalThis)\n\
                   .filter((named) => /^__lambdaWebHost/.test(named));\n\
                 res.end('loaded:' + typeof held + ':' + host.length);\n\
               }} catch (error) {{ res.end('refused:' + error.code); }}\n\
             }}).listen(8080);\n"
        );
        let outcome = served(&[("index.js", source.as_str())], &get("/"));
        let (_, body) = answered(name, &outcome);
        assert_eq!(
            body, "loaded:object:0",
            "case {name:?}: the module the release ships must load, reaching no host \
             function, got {body:?}"
        );
    }
}

/// RULE: the host functions the runtime is built over are not reachable from the guest's
/// code: the response sink and the log writer are taken off the global object before any of
/// the package's code is compiled, so a package looking for them finds nothing.
#[test]
fn the_host_functions_are_not_reachable_from_a_run() {
    let outcome = served(
        &[(
            "index.js",
            "require('http').createServer((req, res) => {\n\
               const held = Object.keys(globalThis).filter((name) => /^__lambdaWebHost/.test(name));\n\
               res.end(JSON.stringify({ held, respond: typeof globalThis.__lambdaWebHostRespond,\n\
                                        log: typeof globalThis.__lambdaWebHostLog }));\n\
             }).listen(8080);\n",
        )],
        &get("/"),
    );
    let (_, body) = answered("the host seams", &outcome);
    let read: ::serde_json::Value = ::serde_json::from_str(&body).unwrap_or_default();
    assert_eq!(
        read,
        ::serde_json::json!({ "held": [], "respond": "undefined", "log": "undefined" }),
        "no host function may be reachable from a run, got {read:?}"
    );
}

/// RULE: a run is stopped by the bounds this module holds — its wall clock and its step
/// budget — and the stop is LATCHED, so code that catches what the engine raises in it
/// cannot make the run report a response.
#[test]
fn a_run_past_its_bounds_is_stopped_whatever_the_code_catches() {
    // (case, the package's files, the wall clock, the step budget, what the stop must name)
    let rows: Vec<(&str, &str, Duration, u64, &str)> = vec![
        (
            "a handler that never returns",
            "require('http').createServer(() => { for (;;) { } }).listen(8080);",
            Duration::from_millis(250),
            RUN_ENGINE_CHECKS,
            "seconds without answering",
        ),
        (
            "a handler that catches the stop and answers anyway",
            "require('http').createServer((req, res) => {\n\
               try { for (;;) { } } catch (error) { res.end('caught'); }\n\
             }).listen(8080);",
            Duration::from_millis(250),
            RUN_ENGINE_CHECKS,
            "without answering",
        ),
        (
            "code that loops while the package is starting",
            "for (;;) { }",
            Duration::from_millis(250),
            RUN_ENGINE_CHECKS,
            "without answering",
        ),
        (
            "a step budget spent before the clock",
            "require('http').createServer(() => { for (;;) { } }).listen(8080);",
            Duration::from_secs(600),
            4_096,
            "engine steps without answering",
        ),
    ];
    for (case, source, clock, budget, expected) in rows {
        let outcome = run_bounded(
            &package(&[("index.js", source)]),
            &BTreeMap::new(),
            "24.0.0",
            Bounds::new(clock, budget),
            &get("/"),
        );
        let HandlerOutcome::Stopped(reason) = &outcome.outcome else {
            panic!("case {case:?}: expected the run to be stopped, got {outcome:?}");
        };
        assert!(
            reason.contains(expected),
            "case {case:?}: expected a stop naming {expected:?}, got {reason:?}"
        );
    }
}

/// RULE: a run cannot outlast its bounds by waiting, because nothing a guest can reach
/// sleeps: its timers run on its own clock, so a handler that waits an hour before
/// answering costs the client no wall-clock time at all.
#[test]
fn a_waiting_run_spends_the_guests_clock_and_not_the_hosts() {
    let outcome = run_bounded(
        &package(&[(
            "index.js",
            "require('http').createServer((req, res) => {\n\
               setTimeout(() => res.end('an hour later'), 3600000);\n\
             }).listen(8080);\n",
        )]),
        &BTreeMap::new(),
        "24.0.0",
        // A clock far shorter than the wait the guest asked for: the run still answers,
        // because the guest's wait is virtual and nothing of the host's clock is spent on
        // it.
        Bounds::new(Duration::from_secs(5), RUN_ENGINE_CHECKS),
        &get("/"),
    );
    let (status, body) = answered("a virtual wait", &outcome.outcome);
    assert_eq!(
        (status, body.as_str()),
        (200, "an hour later"),
        "expected the handler's own answer, got {status} {body:?}"
    );
}

/// RULE: the response one request may answer with is capped, and a response over the cap is
/// not served at all — a PREFIX of what the code wrote is not the response it wrote, so the
/// run is reported as having produced none.
#[test]
fn a_response_past_the_ceiling_is_not_served() {
    let outcome = served(
        &[(
            "index.js",
            "require('http').createServer((req, res) => {\n\
               let chunk = 'x'.repeat(1024 * 1024);\n\
               for (let i = 0; i < 16; i += 1) { res.write(chunk); }\n\
               res.end();\n\
             }).listen(8080);\n",
        )],
        &get("/"),
    );
    let HandlerOutcome::NoResponse(reason) = &outcome else {
        panic!("expected the oversize response not to be served, got {outcome:?}");
    };
    assert!(
        reason.contains(&super::MAX_RESPONSE_BYTES.to_string()),
        "expected a clause naming the {} byte ceiling, got {reason:?}",
        super::MAX_RESPONSE_BYTES
    );
}

/// RULE: a response WITHIN the ceiling is served whole, so the cap refuses only what is over
/// it.
#[test]
fn a_response_within_the_ceiling_is_served_whole() {
    let outcome = served(
        &[(
            "index.js",
            "require('http').createServer((req, res) => {\n\
               res.end('y'.repeat(64 * 1024));\n\
             }).listen(8080);\n",
        )],
        &get("/"),
    );
    let (status, body) = answered("a response within the ceiling", &outcome);
    assert_eq!(
        (status, body.len()),
        (200, 64 * 1024),
        "expected the whole body the code wrote, got {status} and {} bytes",
        body.len()
    );
}

/// RULE: a run that answered twice answered once — the first response is the one the client
/// reads, as a server that has already flushed its headers cannot take them back.
#[test]
fn a_run_that_answers_twice_serves_its_first_answer() {
    let outcome = served(
        &[(
            "index.js",
            "require('http').createServer((req, res) => {\n\
               res.end('first');\n\
               res.finished = false;\n\
               res.end('second');\n\
             }).listen(8080);\n",
        )],
        &get("/"),
    );
    let (status, body) = answered("two answers", &outcome);
    assert_eq!(
        (status, body.as_str()),
        (200, "first"),
        "expected the first answer, got {status} {body:?}"
    );
}

/// RULE: the GUEST's timeout is the revision's own `timeoutSeconds`, clamped to the range
/// the model allows (3..900) and to this module's own ceiling, so a caller-chosen timeout
/// decides when the code is stopped and never how long this process holds a thread.
///
/// The rows span the published bounds and one past each of them.
#[test]
fn a_runs_clock_is_the_configured_timeout_within_the_modelled_range() {
    // (case, the stored timeoutSeconds, the clock the run gets)
    let rows: [(&str, i32, Duration); 7] = [
        ("the modelled default", 30, super::RUN_WALL_CLOCK_CEILING),
        ("the smallest value the model allows", 3, Duration::from_secs(3)),
        ("the largest value the model allows", 900, super::RUN_WALL_CLOCK_CEILING),
        ("a value under the modelled range", 0, Duration::from_secs(3)),
        ("a negative value", -5, Duration::from_secs(3)),
        ("a value over the modelled range", 10_000, super::RUN_WALL_CLOCK_CEILING),
        ("a value under this module's ceiling", 5, Duration::from_secs(5)),
    ];
    for (case, configured, expected) in rows {
        let clock = super::run_clock(configured);
        assert_eq!(
            clock, expected,
            "case {case:?}: expected a clock of {expected:?}, got {clock:?}"
        );
    }
}

/// RULE: this emulator runs an engine for the Node.js runtime family and says so for any
/// other — a revision naming a runtime nothing here executes reports that nothing ran,
/// rather than a response nothing produced.
#[tokio::test]
async fn only_a_runtime_this_emulator_runs_an_engine_for_is_run() {
    // (case, the runtime identifier, whether a run happens)
    let rows: [(&str, &str, bool); 6] = [
        ("a Node.js runtime", "nodejs24.x", true),
        ("an older Node.js runtime", "nodejs18.x", true),
        ("a Python runtime", "python3.13", false),
        ("a Java runtime", "java21", false),
        ("a runtime naming no version", "nodejs", false),
        ("a provided runtime", "provided.al2023", false),
    ];
    let files = package(&[(
        "index.js",
        "require('http').createServer((req, res) => res.end('ran')).listen(8080);",
    )]);
    for (case, runtime, runs) in rows {
        let outcome = super::serve_handler(
            ::std::sync::Arc::new(files.clone()),
            BTreeMap::new(),
            3,
            runtime.to_string(),
            get("/"),
        )
        .await;
        let answered =
            matches!(&outcome.outcome, HandlerOutcome::Answered(answer) if answer.body == b"ran");
        assert_eq!(
            answered, runs,
            "case {case:?}: expected a run {runs}, got {outcome:?}"
        );
        if !runs {
            let HandlerOutcome::Unavailable(reason) = &outcome.outcome else {
                panic!("case {case:?}: expected nothing to have run, got {outcome:?}");
            };
            assert!(
                reason.contains("no engine"),
                "case {case:?}: expected a clause naming the missing engine, got {reason:?}"
            );
        }
    }
}

/// RULE: the version the runtime identifier names is the one the code reads, and an
/// identifier that names no Node.js release names no engine.
#[test]
fn the_runtime_identifier_states_the_release() {
    // (case, the identifier, the release it names)
    let rows: [(&str, &str, Option<&str>); 6] = [
        ("a major-line identifier", "nodejs24.x", Some("24.0.0")),
        ("another major line", "nodejs18.x", Some("18.0.0")),
        ("a two-part line", "nodejs8.10", Some("8.10.0")),
        ("no version at all", "nodejs", None),
        ("another language", "python3.13", None),
        ("a provided runtime", "provided.al2023", None),
    ];
    for (case, runtime, expected) in rows {
        let named = super::node_version(runtime);
        assert_eq!(
            named.as_deref(),
            expected,
            "case {case:?}: expected {expected:?}, got {named:?}"
        );
    }
}

/// RULE: what the runs of this process hold at once is bounded by a count of their THREADS,
/// taken before a run starts and given back where its thread ends — so a run that was given
/// up on holds exactly one place for as long as it lasts, a request that finds every place
/// live is refused rather than started, and a place is never leaked on any exit path.
#[test]
fn a_runs_place_is_held_by_its_thread_and_given_back_when_it_ends() {
    let admission = ::std::sync::Arc::new(super::RunAdmission::new(2));
    assert_eq!(admission.live(), 0, "a fresh admission holds no run");

    let first = admission.admit();
    let second = admission.admit();
    assert!(
        first.is_some() && second.is_some(),
        "the places under the ceiling must be admitted"
    );
    assert_eq!(
        admission.live(),
        2,
        "expected both places held, got {}",
        admission.live()
    );
    assert!(
        admission.admit().is_none(),
        "a run past the ceiling must be refused rather than started"
    );

    // A run whose thread ended gives its place back, and the next run takes it.
    drop(first);
    assert_eq!(
        admission.live(),
        1,
        "expected the ended run's place to be back, got {}",
        admission.live()
    );
    let third = admission.admit();
    assert!(
        third.is_some(),
        "the place an ended run gave back must be admitted again"
    );
    assert!(
        admission.admit().is_none(),
        "the ceiling still holds once the freed place is taken"
    );
    drop(second);
    drop(third);
    assert_eq!(
        admission.live(),
        0,
        "every place must be back once every run has ended, got {}",
        admission.live()
    );
}

/// RULE: a body is BYTES in both directions — the bytes a client sent reach the code as the
/// `Buffer` a Node.js server hands its request handler, and the bytes the code wrote are the
/// bytes the run answers with — so a body that is no UTF-8 text at all is carried through
/// unchanged rather than transcoded into one that is.
///
/// The rows span what the rule generalises over: the byte values (ASCII, multi-byte UTF-8,
/// bytes that are no UTF-8, NUL, every value a byte takes) and the size.
#[test]
fn a_body_of_any_bytes_is_carried_through_a_run_unchanged() {
    let files = [(
        "index.js",
        "const http = require('http');\n\
         http.createServer((req, res) => {\n\
           const chunks = [];\n\
           req.on('data', (chunk) => { chunks.push(chunk); });\n\
           req.on('end', () => {\n\
             const body = Buffer.concat(chunks);\n\
             res.setHeader('x-body-bytes', String(body.length));\n\
             res.setHeader('x-is-buffer', String(Buffer.isBuffer(body)));\n\
             res.end(body);\n\
           });\n\
         }).listen(8080);\n",
    )];
    // (case, the bytes the client sends)
    let rows: [(&str, Vec<u8>); 7] = [
        ("an empty body", Vec::new()),
        ("ASCII text", b"{\"id\":7}".to_vec()),
        (
            "text whose characters are multi-byte UTF-8",
            "h\u{e9}llo \u{2615}".as_bytes().to_vec(),
        ),
        (
            "the JPEG start-of-image marker, which is not UTF-8",
            vec![0xff, 0xd8, 0xff, 0xe0],
        ),
        (
            "a gzip member header, which carries NUL bytes",
            vec![0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03],
        ),
        ("every byte value, once each", (0..=255u8).collect()),
        (
            "more bytes than one block of the host seam carries",
            (0..5_000u32)
                .map(|at| u8::try_from(at % 256).unwrap_or(0))
                .collect(),
        ),
    ];
    for (case, body) in rows {
        let request = HandlerRequest {
            method: "POST".to_string(),
            url: "/".to_string(),
            headers: vec![
                ("host".to_string(), "127.0.0.1:8080".to_string()),
                ("content-length".to_string(), body.len().to_string()),
            ],
            body: body.clone(),
        };
        let outcome = served(&files, &request);
        let HandlerOutcome::Answered(answer) = &outcome else {
            panic!("case {case:?}: expected the web function to answer, got {outcome:?}");
        };
        let header = |name: &str| {
            answer
                .headers
                .iter()
                .find(|(held, _)| held.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
                .unwrap_or_default()
        };
        assert_eq!(
            answer.body,
            body,
            "case {case:?}: expected the {} bytes sent to come back, got {:?}",
            body.len(),
            answer.body
        );
        assert_eq!(
            header("x-body-bytes"),
            body.len().to_string(),
            "case {case:?}: expected the code to be handed {} bytes, got {:?}",
            body.len(),
            header("x-body-bytes")
        );
        assert_eq!(
            header("x-is-buffer"),
            "true",
            "case {case:?}: expected the body to reach the code as a Buffer, got {:?}",
            header("x-is-buffer")
        );
    }
}

/// RULE: a run is SERVED under its own ceiling, and the two bounds are separate — the
/// serving slot is held only while a caller is being served, so a run that was given up on
/// does not hold one.
#[tokio::test]
async fn a_served_run_holds_its_slot_only_while_the_caller_is_served() {
    let files = package(&[(
        "index.js",
        "require('http').createServer((req, res) => res.end('served')).listen(8080);",
    )]);
    // Every run here answers, so the slot each took is back before the next one starts: more
    // runs than the ceiling are served one after another.
    for round in 0..(super::MAX_LIVE_RUNS + 2) {
        let outcome = super::serve_handler(
            ::std::sync::Arc::new(files.clone()),
            BTreeMap::new(),
            3,
            RUNTIME.to_string(),
            get("/"),
        )
        .await;
        let HandlerOutcome::Answered(answer) = &outcome.outcome else {
            panic!("round {round}: expected the web function to answer, got {outcome:?}");
        };
        assert_eq!(
            answer.body, b"served",
            "round {round}: expected the code's own answer, got {outcome:?}"
        );
    }
}

/// The CommonJS dependency a revision BUNDLES, which a server requires by name exactly as it
/// requires a module of the runtime itself.
const BUNDLED_DEPENDENCY: [(&str, &str); 2] = [
    (
        "node_modules/greeting/package.json",
        "{\"main\": \"index.js\"}",
    ),
    ("node_modules/greeting/index.js", "module.exports = () => 'hello';"),
];

/// The files of a package whose entry is `entry`, bundling [`BUNDLED_DEPENDENCY`].
fn with_dependency(entry: &str) -> Vec<(&str, &str)> {
    let mut files = vec![("index.js", entry)];
    files.extend(BUNDLED_DEPENDENCY);
    files
}

/// One row of the environment table: the case, the package's files, and the report the
/// server answers with.
type EnvironmentRow<'a> = (&'a str, Vec<(&'a str, &'a str)>, ::serde_json::Value);

/// RULE: a revision runs under the EXECUTION ENVIRONMENT of the managed Node.js release its
/// runtime identifier names — every standard-library module of that release resolves under
/// both its bare and its `node:` name, through a `require` and through a dynamic `import()`
/// alike, with only the CALL that needs a capability this runtime holds none of refused, and
/// every global that release defines without an import is bound before a line of the
/// package's own code is compiled.
///
/// The rows span what that environment is read through: the dynamic import of a module the
/// issue's own report named (`http2`) and of one it did not (`querystring`, `cluster`,
/// `dgram`, `trace_events`, `wasi`), the two spellings of one module resolving to one object,
/// the refusal of a call rather than of an import, the fetch types computing over a request
/// and a response, and `fetch` itself reading a scheme that carries its own bytes while
/// rejecting one it can send no request for. The documented values asserted on — the HTTP/2
/// default `initialWindowSize` and the `:path` pseudo-header — are node's own
/// (`smithy_query(query="shape", shape="RuntimeConfig")` models only the identifier, so what
/// the identifier PROVIDES is the release's documented standard library).
#[test]
fn the_code_runs_under_the_environment_the_runtime_identifier_names() {
    // (case, the package's files, the report the server answers with)
    let rows: Vec<EnvironmentRow<'_>> = vec![
        (
            "a bundled dependency, a dynamic import of a node: builtin and the fetch globals",
            with_dependency(
                "const greet = require('greeting');\n\
                 require('http').createServer(async (req, res) => {\n\
                   const held = { required: greet(), imported: 'failed' };\n\
                   try {\n\
                     const http2 = await import('node:http2');\n\
                     held.imported = typeof http2.connect === 'function'\n\
                       ? 'ok' : typeof http2.connect;\n\
                   } catch (err) { held.imported = 'failed:' + err.code; }\n\
                   held.fetch = typeof fetch;\n\
                   held.Request = typeof Request;\n\
                   held.Response = typeof Response;\n\
                   held.Headers = typeof Headers;\n\
                   res.end(JSON.stringify(held));\n\
                 }).listen(8080);\n",
            ),
            ::serde_json::json!({
                "required": "hello",
                "imported": "ok",
                "fetch": "function",
                "Request": "function",
                "Response": "function",
                "Headers": "function",
            }),
        ),
        (
            "a dynamic import under the bare name, read as a namespace and as a default",
            vec![(
                "index.js",
                "require('http').createServer(async (req, res) => {\n\
                   const held = await import('http2');\n\
                   res.end(JSON.stringify({\n\
                     connect: typeof held.connect,\n\
                     byDefault: typeof held.default.connect,\n\
                     window: held.default.getDefaultSettings().initialWindowSize,\n\
                     pseudoHeader: held.constants.HTTP2_HEADER_PATH }));\n\
                 }).listen(8080);\n",
            )],
            ::serde_json::json!({
                "connect": "function",
                "byDefault": "function",
                // The default `initialWindowSize` node documents for a session.
                "window": 65535,
                "pseudoHeader": ":path",
            }),
        ),
        (
            "both spellings of one module, and the CALL refused rather than the import",
            vec![(
                "index.js",
                "const http2 = require('http2');\n\
                 require('http').createServer((req, res) => {\n\
                   let refused = 'none';\n\
                   try { http2.getPackedSettings({}); } catch (err) { refused = err.code; }\n\
                   res.end(JSON.stringify({\n\
                     oneModule: require('node:http2') === http2,\n\
                     refused: refused,\n\
                     server: typeof http2.createSecureServer }));\n\
                 }).listen(8080);\n",
            )],
            ::serde_json::json!({
                "oneModule": true,
                // A call needing a capability this runtime holds none of is the failure a
                // host answers for a system call that is not there.
                "refused": "ENOSYS",
                "server": "function",
            }),
        ),
        (
            "the fetch types computing over a request and a response",
            vec![(
                "index.js",
                "require('http').createServer(async (req, res) => {\n\
                   const headers = new Headers({ 'X-One': '1' });\n\
                   headers.append('x-one', '2');\n\
                   const sent = new Request('https://example.test/p',\n\
                                            { method: 'post', body: 'written' });\n\
                   const answered = new Response('{\\\"n\\\":7}', { status: 201 });\n\
                   res.end(JSON.stringify({\n\
                     joined: headers.get('x-one'),\n\
                     method: sent.method,\n\
                     body: await sent.text(),\n\
                     status: answered.status,\n\
                     ok: answered.ok,\n\
                     read: (await answered.json()).n,\n\
                     cloned: structuredClone({ held: [1, 2] }).held[1],\n\
                     blob: typeof Blob,\n\
                     form: typeof FormData,\n\
                     agent: navigator.userAgent }));\n\
                 }).listen(8080);\n",
            )],
            ::serde_json::json!({
                // "returns … all the values … joined by ', '".
                "joined": "1, 2",
                "method": "POST",
                "body": "written",
                "status": 201,
                "ok": true,
                "read": 7,
                "cloned": 2,
                "blob": "function",
                "form": "function",
                // The release the runtime identifier named, which the globals read their own
                // execution environment off.
                "agent": "Node.js/24",
            }),
        ),
        (
            "a fetch reading a scheme that carries its own bytes, and one it cannot send",
            vec![(
                "index.js",
                "require('http').createServer(async (req, res) => {\n\
                   const held = await fetch('data:text/plain;charset=utf-8,hi%20there');\n\
                   let network = 'sent';\n\
                   try { await fetch('https://example.test/'); }\n\
                   catch (err) { network = err.name + ': ' + err.message; }\n\
                   res.end(JSON.stringify({\n\
                     status: held.status,\n\
                     type: held.headers.get('content-type'),\n\
                     body: await held.text(),\n\
                     network: network }));\n\
                 }).listen(8080);\n",
            )],
            ::serde_json::json!({
                "status": 200,
                "type": "text/plain;charset=utf-8",
                "body": "hi there",
                // This runtime serves the requests its code is handed and sends none of its
                // own, so a fetch of a network scheme is a request that could not be made.
                "network": "TypeError: fetch failed",
            }),
        ),
        (
            "a dynamic import of a pure core module the report never named",
            vec![(
                "index.js",
                "require('http').createServer(async (req, res) => {\n\
                   const held = await import('node:querystring');\n\
                   res.end(JSON.stringify({\n\
                     parsed: held.parse('a=1&b=2').b,\n\
                     stringify: typeof held.stringify }));\n\
                 }).listen(8080);\n",
            )],
            ::serde_json::json!({ "parsed": "2", "stringify": "function" }),
        ),
        (
            "the rest of the standard library whose capability this runtime holds none of",
            vec![(
                "index.js",
                "require('http').createServer(async (req, res) => {\n\
                   const held = {};\n\
                   held.cluster = (await import('node:cluster')).default.isPrimary;\n\
                   held.dgram = typeof require('dgram').createSocket;\n\
                   held.trace = require('trace_events').getEnabledCategories();\n\
                   held.repl = typeof require('repl').start;\n\
                   try { new (require('wasi').WASI)(); held.refused = 'none'; }\n\
                   catch (err) { held.refused = err.code; }\n\
                   res.end(JSON.stringify(held));\n\
                 }).listen(8080);\n",
            )],
            ::serde_json::json!({
                // "the primary process … can fork worker processes": a run happens in one
                // process, and that process is the primary.
                "cluster": true,
                "dgram": "function",
                "trace": "",
                "repl": "function",
                "refused": "ENOSYS",
            }),
        ),
    ];
    for (case, files, expected) in rows {
        let outcome = served(&files, &get("/probe"));
        let (status, body) = answered(case, &outcome);
        let read: ::serde_json::Value = ::serde_json::from_str(&body).unwrap_or_default();
        assert_eq!(status, 200, "case {case:?}: expected 200, got {status}");
        assert_eq!(
            read, expected,
            "case {case:?}: expected the server to report {expected:?}, got {read:?}"
        );
    }
}
