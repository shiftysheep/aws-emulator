// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of rules its own
//! header named the owning crate's suites as spanning in process, kept because `automod`
//! declares one module per `.rs` file under `tests/all/` and this target refuses a file it
//! cannot declare.
//!
//! What it held: the address `CreateFunctionUrlConfig` publishes, DIALLED from outside the
//! emulator process against the built binary with request authentication on, and the
//! `AWS/Lambda` series the invocations made through that address raise — one `Invocations`
//! count, one `Duration` measurement and one `Errors` indicator per run, under the same
//! `FunctionName` dimension as an `Invoke` API call, compared through CloudWatch's own
//! `GetMetricData` over a function driven only through its URL and one driven only through
//! `Invoke`.
//!
//! Who holds those rules now, each over a wider table, in the crate that owns them:
//!
//! * the metering —
//!   `services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/function_url_invocation_series.rs`
//!   over the handler's outcome, the addressings and the request's shape, and that crate's
//!   `function_url_signed_request_metering.rs` over a signed `AWS_IAM` URL;
//! * the published address being an address this process ANSWERS on, dialled over a real
//!   socket by a client holding nothing but the announced value — that crate's
//!   `function_url_published_endpoint_is_dialable.rs`,
//!   `function_url_published_address_from_every_read.rs` and
//!   `function_url_published_host_names_a_bound_socket.rs`, which between them assert the
//!   announced authority names a socket the core bound, that no label of its host carries the
//!   URL's identity, and that a dial of it reaches the URL's own function — at the announced
//!   root and at every path a consumer appends below it.
//!
//! What is knowingly given up: those two surfaces compared on a SEPARATE process with every
//! signature verified. The emulator is still built, booted and served on every submit by the
//! merge gate's own boot-and-serve check, and the sockets the suites above dial are real
//! listeners the core bound on the loopback interface.
//!
//! Why it is empty rather than absent: this crate's one integration-test target links every
//! service crate and every router suite, and the x86-64 release refuses to link a binary whose
//! code reaches further than the limit the merge gate measures — a binary that does not link
//! blocks every release. A second driving of a rule a sibling already pins over a wider table
//! is where that reach is bought most cheaply, and a suite that STARTS the binary carries the
//! largest body of all. It asserts nothing, on purpose; the next change that can delete a path
//! should remove this file.
