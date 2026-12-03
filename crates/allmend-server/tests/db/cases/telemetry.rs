// SPDX-License-Identifier: AGPL-3.0-or-later
//! OpenTelemetry (E9): every request is a server span in the caller's trace and is counted and
//! timed by route template, method and status class.

use allmend_server::telemetry::{GC_PASS_DURATION, GC_VAULTS, REQUEST_DURATION};
use opentelemetry::KeyValue;
use opentelemetry::metrics::MeterProvider as _;
use opentelemetry::trace::{SpanId, SpanKind};
use opentelemetry_sdk::metrics::data::{AggregatedMetrics, MetricData};
use opentelemetry_sdk::metrics::{InMemoryMetricExporter, PeriodicReader, SdkMeterProvider};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::support::{Ctx, logs};

fn attr<'a>(attrs: impl IntoIterator<Item = &'a KeyValue>, key: &str) -> Option<String> {
    attrs
        .into_iter()
        .find(|kv| kv.key.as_str() == key)
        .map(|kv| kv.value.to_string())
}

/// (route, method, status class, count) of every request-duration data point.
fn histogram_points(exporter: &InMemoryMetricExporter) -> Vec<(String, String, String, u64)> {
    let mut points: Vec<(String, String, String, u64)> = Vec::new();
    for resource in exporter.get_finished_metrics().unwrap() {
        for scope in resource.scope_metrics() {
            for metric in scope.metrics().filter(|m| m.name() == REQUEST_DURATION) {
                let AggregatedMetrics::F64(MetricData::Histogram(h)) = metric.data() else {
                    panic!("{REQUEST_DURATION} is an f64 histogram")
                };
                for p in h.data_points() {
                    let a = |k| attr(p.attributes(), k).unwrap_or_default();
                    points.push((
                        a("http.route"),
                        a("http.request.method"),
                        a("http.response.status_class"),
                        p.count(),
                    ));
                }
            }
        }
    }
    points
}

// R-3.8.14
pub async fn requests_are_traced_and_measured(ctx: Ctx) {
    let exporter = InMemoryMetricExporter::default();
    let provider = SdkMeterProvider::builder()
        .with_reader(PeriodicReader::builder(exporter.clone()).build())
        .build();
    let app = ctx.app_with_meter("", &provider.meter("test")).await;
    let (_, token) = app.user("me@example.com").await;
    let vault = app.vault(&token, "Home").await;
    let ok = app
        .get(&format!("/vaults/{vault}"), &token)
        .await
        .expect(200);
    app.get(&format!("/vaults/{vault}"), &token)
        .await
        .expect(200);
    app.send("GET", "/me", None, None).await.expect(401);
    app.send("GET", &format!("/no/{vault}"), None, None)
        .await
        .expect(404);

    // Spans: a server span per request, a child of the caller's traceparent, same trace id.
    let trace = ok.header("x-trace-id").unwrap().to_owned();
    let spans = logs::spans();
    let span = spans
        .iter()
        .find(|s| format!("{:032x}", s.span_context.trace_id()) == trace)
        .expect("the request's span was exported");
    assert_eq!(span.name, "GET /vaults/{vault_id}");
    assert_eq!(span.span_kind, SpanKind::Server);
    assert_eq!(
        span.parent_span_id,
        SpanId::from_hex("00f067aa0ba902b7").unwrap()
    );
    assert!(span.parent_span_is_remote);
    assert_eq!(
        attr(&span.attributes, "http.route").as_deref(),
        Some("/vaults/{vault_id}")
    );
    assert_eq!(
        attr(&span.attributes, "http.response.status_code").as_deref(),
        Some("200")
    );
    assert!(
        !format!("{:?}", span.attributes).contains(vault.as_str()),
        "no ids in span attributes"
    );

    // Without a traceparent the server starts a trace, and the id it returns is that trace's.
    let mut stream = tokio::net::TcpStream::connect(app.addr).await.unwrap();
    stream
        .write_all(b"GET /healthz HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).await.unwrap();
    let fresh = raw
        .lines()
        .find_map(|l| l.strip_prefix("x-trace-id: "))
        .expect("x-trace-id header")
        .to_owned();
    let root = logs::spans()
        .into_iter()
        .find(|s| format!("{:032x}", s.span_context.trace_id()) == fresh)
        .expect("the healthz span was exported");
    assert_eq!(root.parent_span_id, SpanId::INVALID);

    // Metrics: one histogram, by route template (never the raw path), method and status class.
    provider.force_flush().unwrap();
    let points = histogram_points(&exporter);
    let count = |route: &str, class: &str| {
        points
            .iter()
            .filter(|(r, m, c, _)| r == route && m == "GET" && c == class)
            .map(|p| p.3)
            .max()
            .unwrap_or(0)
    };
    assert_eq!(count("/vaults/{vault_id}", "2xx"), 2, "{points:?}");
    assert_eq!(count("/me", "4xx"), 1, "{points:?}");
    assert_eq!(count("unmatched", "4xx"), 1, "{points:?}");
    assert!(
        count("/vaults", "2xx") == 0 && points.iter().any(|p| p.0 == "/vaults" && p.1 == "POST"),
        "{points:?}"
    );
    assert!(
        !format!("{points:?}").contains(vault.as_str()),
        "no ids in metric labels"
    );
    provider.shutdown().unwrap();
}

/// The GC vault counts by outcome, and the number of passes timed.
fn gc_points(exporter: &InMemoryMetricExporter) -> (Vec<(String, u64)>, u64) {
    let (mut vaults, mut passes) = (Vec::new(), 0);
    for resource in exporter.get_finished_metrics().unwrap() {
        for scope in resource.scope_metrics() {
            for metric in scope.metrics() {
                match metric.data() {
                    AggregatedMetrics::U64(MetricData::Sum(sum)) if metric.name() == GC_VAULTS => {
                        for p in sum.data_points() {
                            vaults.push((
                                attr(p.attributes(), "outcome").unwrap_or_default(),
                                p.value(),
                            ));
                        }
                    }
                    AggregatedMetrics::F64(MetricData::Histogram(h))
                        if metric.name() == GC_PASS_DURATION =>
                    {
                        passes = h
                            .data_points()
                            .map(opentelemetry_sdk::metrics::data::HistogramDataPoint::count)
                            .max()
                            .unwrap_or(0);
                    }
                    _ => {}
                }
            }
        }
    }
    (vaults, passes)
}

// E9: a GC pass is timed and counts its vaults by outcome, and the trace id in its log lines is
// the id of the trace it exported.
pub async fn gc_passes_are_traced_and_measured(ctx: Ctx) {
    let exporter = InMemoryMetricExporter::default();
    let provider = SdkMeterProvider::builder()
        .with_reader(PeriodicReader::builder(exporter.clone()).build())
        .build();
    let fault = test_support::Proxy::start(&ctx.seaweed.endpoint, &[]).await;
    let app = ctx
        .app_with_meter_via(&provider.meter("test"), &fault.endpoint)
        .await;
    let (_, token) = app.user("me@example.com").await;
    let mut ids = Vec::new();
    for name in ["A", "B"] {
        ids.push(app.vault(&token, name).await.to_string());
    }
    allmend_server::server::gc_once(&app.state, &allmend_server::config::GcConfig::default()).await;
    provider.force_flush().unwrap();
    let (vaults, passes) = gc_points(&exporter);
    assert_eq!(passes, 1);
    let count = |outcome: &str| {
        vaults
            .iter()
            .filter(|(o, _)| o == outcome)
            .map(|p| p.1)
            .max()
            .unwrap_or(0)
    };
    assert_eq!(count("collected"), 2, "{vaults:?}");
    assert_eq!(count("failed"), 0, "{vaults:?}");
    // A pass while the store is down: its one error names the trace the pass exported.
    fault.set_failing(true);
    allmend_server::server::gc_once(&app.state, &allmend_server::config::GcConfig::default()).await;
    fault.set_failing(false);
    let errors = logs::take_where(|c| ids.iter().any(|id| c.text.contains(id.as_str())));
    assert_eq!(errors.len(), 1, "{errors:#?}");
    let trace = errors[0].trace_id.clone().expect("a trace id");
    assert!(
        logs::spans()
            .iter()
            .any(|s| s.name == "gc" && format!("{:032x}", s.span_context.trace_id()) == trace),
        "the gc span with trace {trace} was exported"
    );
    provider.force_flush().unwrap();
    let (vaults, passes) = gc_points(&exporter);
    assert_eq!(passes, 2);
    let failed = vaults
        .iter()
        .filter(|(o, _)| o == "failed")
        .map(|p| p.1)
        .max()
        .unwrap_or(0);
    assert_eq!(failed, 2, "{vaults:?}");
    provider.shutdown().unwrap();
}
