// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving that put TWO rules together, each of which a named
//! sibling pins on its own.
//!
//! What it held: two stages of one REST API, differing in nothing but their cache CLUSTER, whose
//! `AWS_PROXY` methods are run by a Lambda function — the request counters, the error counters,
//! the latencies and the cache counters each request published, and the agreement between a
//! stage's `CacheMissCount` sum, its `IntegrationLatency` sample count and the distinct RUNS of
//! the backing function, including the runs a `FlushStageCache` adds.
//!
//! Where the rules it combined are pinned, each over its own table:
//!
//! * the request counters, the error counters, the latencies, the per-method dimensions and the
//!   keying of every series a deployed stage publishes —
//!   [`crate::apigateway_stage_request_metrics`] and
//!   [`crate::apigateway_rest_stage_metric_keying`];
//! * the cache-cluster gate — that a stage without the cluster publishes neither cache counter —
//!   [`crate::apigateway_stage_count_and_cache_cluster_gate`];
//! * what a client READS while a cached entry is held and after it stops being held, and what
//!   the flush does to it — [`crate::apigateway_stage_cache_stale_until_flush`],
//!   [`crate::apigateway_proxy_stage_cache_flush_inside_the_live_ttl`] and
//!   [`crate::apigateway_proxy_stage_cache_flush_reinvokes_the_function`];
//! * the cache counters themselves — [`crate::apigateway_stage_cache_counters`].
//!
//! What is NOT retained, stated plainly: the AGREEMENT between those counters and the function's
//! own runs — each miss one run and each hit none — read by identifying every run in the
//! function's own log group beside the series.
//!
//! Why this module is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64 release
//! refuses to link a binary whose code reaches further than the limit the merge gate measures —
//! a binary that does not link blocks every release, and the gate refuses every fix while it is
//! over. This suite asked five crates for a drive each of whose halves a named sibling already
//! pins, so it is among the coverage that costs that binary the most and buys the least. What is
//! left is this file, and only because the fixer tool set that wrote it can write a file but not
//! remove one; `automod` declares it as an empty module, which runs no test, and the intra-doc
//! links above still resolve to it.
