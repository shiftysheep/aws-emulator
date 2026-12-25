// SPDX-License-Identifier: CC0-1.0

//! The standard-library modules whose whole CAPABILITY this runtime has none of: `http2`,
//! `dgram`, `cluster`, `inspector` (and its promise form), `repl`, `wasi` and `trace_events`.
//!
//! Not written here: a managed `nodejs*` runtime is a promise about the standard library that
//! comes with its interpreter, and which of that library's modules an in-process engine of
//! this emulator holds no capability for is the same question for every service that runs
//! caller-supplied Node.js code, so these are the source this emulator keeps ONCE for all of
//! them ([`::service_common::node_guest_modules::absent_capability`]): the module is supplied
//! on the resolver path and the CALL that needs the absent capability is what is refused,
//! never the import. The same decision stands behind this crate's socket modules
//! ([`super::sockets`]) and for the same reason: the whole host surface of a run is what
//! [`super::super::install_host`] installs, and none of them is a datagram socket, an HTTP/2
//! session, a host process to fork, an inspector, a terminal to read a REPL from or a
//! WebAssembly system interface.
//!
//! What a handler CAN reach of the network is the one request this runtime sends for it,
//! which is the `http`/`https` client ([`super::http`]) and the HTTP server of this run those
//! two modules serve; what it can reach of concurrency is `worker_threads`
//! ([`super::worker_threads`]).

pub(super) use ::service_common::node_guest_modules::absent_capability::{
    CLUSTER_SOURCE, DGRAM_SOURCE, HTTP2_SOURCE, INSPECTOR_PROMISES_SOURCE, INSPECTOR_SOURCE,
    REPL_SOURCE, TRACE_EVENTS_SOURCE, WASI_SOURCE,
};
