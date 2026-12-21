// SPDX-License-Identifier: AGPL-3.0-or-later
//! Logging and trace ids (CLAUDE.md "Observable, with quiet logs", E9).
//!
//! Every request runs in a `request` span that carries its `trace_id`, so every log line written
//! while handling it carries the id (in JSON output: the `span` object). The id comes from an
//! incoming W3C `traceparent` header when there is a valid one, otherwise it is new. It is also
//! returned in the `x-trace-id` header and in every problem+json error body.
//!
//! With `[telemetry] otlp_endpoint`, spans and metrics are exported over OTLP/HTTP: each request
//! is a server span (a child of the caller's `traceparent`, so the trace id is the same in the
//! caller, the logs, the error body and the trace backend), and every request is recorded in the
//! `http.server.request.duration` histogram by route template, method and status class.
//!
//! Levels: `error` only for real failures (a broken invariant, a failed dependency, a bug), once,
//! where handled. Expected outcomes (401, 403, 404, validation, rate limits) are `debug`.
//! No secrets or personal data in any field.

use std::fmt;
use std::time::Duration;

use opentelemetry::KeyValue;
use opentelemetry::metrics::{Counter, Histogram, Meter};
use opentelemetry::propagation::TextMapPropagator as _;
use opentelemetry::trace::TracerProvider as _;
use opentelemetry_otlp::{Protocol, WithExportConfig as _};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::metrics::{PeriodicReader, SdkMeterProvider};
use opentelemetry_sdk::propagation::TraceContextPropagator;
use opentelemetry_sdk::trace::{SdkTracer, SdkTracerProvider};
use rand::Rng as _;
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;
use tracing_subscriber::{EnvFilter, Layer as _};

use crate::config::{LogConfig, LogFormat, TelemetryConfig};

/// A 128-bit trace id, as 32 lowercase hex characters (W3C trace context).
#[derive(Clone, PartialEq, Eq)]
pub struct TraceId(String);

impl TraceId {
    /// A new random trace id.
    #[must_use]
    pub fn random() -> Self {
        let mut bytes = [0_u8; 16];
        rand::rng().fill_bytes(&mut bytes);
        Self(hex::encode(bytes))
    }

    /// The trace id of a `traceparent` header (`00-<trace id>-<parent id>-<flags>`), if valid.
    #[must_use]
    pub fn from_traceparent(header: &str) -> Option<Self> {
        let mut parts = header.trim().split('-');
        let (version, trace, parent, flags) =
            (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        let hex_of = |s: &str, n: usize| {
            s.len() == n && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        };
        let valid = parts.next().is_none()
            && hex_of(version, 2)
            && version != "ff"
            && hex_of(trace, 32)
            && trace != "0".repeat(32)
            && hex_of(parent, 16)
            && hex_of(flags, 2);
        valid.then(|| Self(trace.to_owned()))
    }

    /// The id of an OpenTelemetry trace.
    #[must_use]
    pub fn from_otel(id: opentelemetry::trace::TraceId) -> Self {
        Self(format!("{id:032x}"))
    }

    /// The id.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TraceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for TraceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TraceId({})", self.0)
    }
}

tokio::task_local! {
    static CURRENT: TraceId;
}

/// Runs `fut` with `trace_id` as the current request's trace id.
pub async fn with_trace_id<F: Future>(trace_id: TraceId, fut: F) -> F::Output {
    CURRENT.scope(trace_id, fut).await
}

/// The trace id of the request being handled, if any.
#[must_use]
pub fn current_trace_id() -> Option<TraceId> {
    CURRENT.try_with(Clone::clone).ok()
}

/// A logging or telemetry setup that cannot be installed.
#[derive(Debug, thiserror::Error)]
#[error("cannot set up logging: {0}")]
pub struct TelemetryError(String);

/// The OpenTelemetry providers while export is on. [`Telemetry::shutdown`] flushes what is
/// buffered; call it when the server stops.
#[derive(Debug, Default)]
pub struct Telemetry {
    tracer: Option<SdkTracerProvider>,
    meter: Option<SdkMeterProvider>,
}

impl Telemetry {
    /// Whether traces and metrics are exported.
    #[must_use]
    pub fn exporting(&self) -> bool {
        self.tracer.is_some()
    }

    /// Flushes and stops the exporters.
    pub fn shutdown(self) {
        if let Some(tracer) = self.tracer {
            let _ = tracer.shutdown();
        }
        if let Some(meter) = self.meter {
            let _ = meter.shutdown();
        }
    }
}

/// The `service.name` resource attribute.
pub const SERVICE_NAME: &str = "allmend-server";

fn resource() -> Resource {
    Resource::builder()
        .with_service_name(SERVICE_NAME)
        .with_attribute(KeyValue::new("service.version", env!("CARGO_PKG_VERSION")))
        .build()
}

/// The `tracing` layer that turns spans into OpenTelemetry spans of `provider`.
#[must_use]
pub fn otel_layer<S>(
    provider: &SdkTracerProvider,
) -> tracing_opentelemetry::OpenTelemetryLayer<S, SdkTracer>
where
    S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
{
    tracing_opentelemetry::layer().with_tracer(provider.tracer(SERVICE_NAME))
}

/// Installs the global log subscriber and, with `[telemetry] otlp_endpoint`, OTLP/HTTP export of
/// traces (every `tracing` span) and metrics (the global meter provider). `RUST_LOG`, when set,
/// overrides the configured level.
///
/// # Errors
/// When the filter or an exporter cannot be built, or a subscriber is already installed.
pub fn init(log: &LogConfig, otel: &TelemetryConfig) -> Result<Telemetry, TelemetryError> {
    let filter = match std::env::var("RUST_LOG") {
        Ok(env) if !env.is_empty() => EnvFilter::try_new(env),
        _ => EnvFilter::try_new(&log.level),
    }
    .map_err(|e| TelemetryError(e.to_string()))?;
    let telemetry = match &otel.otlp_endpoint {
        Some(endpoint) => exporters(endpoint, Duration::from_secs(otel.metrics_interval_secs))?,
        None => Telemetry::default(),
    };
    let otel_layer = telemetry.tracer.as_ref().map(otel_layer);
    tracing_subscriber::registry()
        .with(filter)
        .with(log_layer(log.format, std::io::stderr))
        .with(otel_layer)
        .try_init()
        .map_err(|e| TelemetryError(e.to_string()))?;
    if let Some(meter) = &telemetry.meter {
        opentelemetry::global::set_meter_provider(meter.clone());
    }
    Ok(telemetry)
}

/// The layer that writes log lines in `format` to `writer` (stderr in the server; a buffer in
/// tests that check what the lines look like).
pub fn log_layer<S, W>(
    format: LogFormat,
    writer: W,
) -> Box<dyn tracing_subscriber::Layer<S> + Send + Sync>
where
    S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
    W: for<'w> tracing_subscriber::fmt::MakeWriter<'w> + Send + Sync + 'static,
{
    let fmt = tracing_subscriber::fmt::layer().with_writer(writer);
    match format {
        LogFormat::Json => fmt
            .json()
            .with_current_span(true)
            .with_span_list(false)
            .boxed(),
        LogFormat::Pretty => fmt.boxed(),
    }
}

fn exporters(endpoint: &str, interval: Duration) -> Result<Telemetry, TelemetryError> {
    let base = endpoint.trim_end_matches('/');
    let spans = opentelemetry_otlp::SpanExporter::builder()
        .with_http()
        .with_protocol(Protocol::HttpBinary)
        .with_endpoint(format!("{base}/v1/traces"))
        .build()
        .map_err(|e| TelemetryError(e.to_string()))?;
    let metrics = opentelemetry_otlp::MetricExporter::builder()
        .with_http()
        .with_protocol(Protocol::HttpBinary)
        .with_endpoint(format!("{base}/v1/metrics"))
        .build()
        .map_err(|e| TelemetryError(e.to_string()))?;
    let tracer = SdkTracerProvider::builder()
        .with_resource(resource())
        .with_batch_exporter(spans)
        .build();
    let reader = PeriodicReader::builder(metrics)
        .with_interval(interval)
        .build();
    let meter = SdkMeterProvider::builder()
        .with_resource(resource())
        .with_reader(reader)
        .build();
    Ok(Telemetry {
        tracer: Some(tracer),
        meter: Some(meter),
    })
}

/// The W3C trace context of an incoming request (`traceparent`, `tracestate`), as an
/// OpenTelemetry parent context.
#[must_use]
pub fn extract_parent(headers: &axum::http::HeaderMap) -> opentelemetry::Context {
    struct Headers<'a>(&'a axum::http::HeaderMap);
    impl opentelemetry::propagation::Extractor for Headers<'_> {
        fn get(&self, key: &str) -> Option<&str> {
            self.0.get(key).and_then(|v| v.to_str().ok())
        }
        fn keys(&self) -> Vec<&str> {
            self.0.keys().map(axum::http::HeaderName::as_str).collect()
        }
    }
    TraceContextPropagator::new().extract(&Headers(headers))
}

/// The request metrics (E9: rate, errors and duration per endpoint).
#[derive(Debug, Clone)]
pub struct HttpMetrics {
    duration: Histogram<f64>,
    client_errors: Counter<u64>,
}

/// The counter of errors apps reported (`POST /client-errors`, R-3.8.18), by `platform` and
/// `code`; never by user, device or path (R-3.8.14).
pub const CLIENT_ERRORS: &str = "allmend_server.client_errors";

/// The histogram of request durations; its count is the request count.
pub const REQUEST_DURATION: &str = "http.server.request.duration";

impl HttpMetrics {
    /// The instruments, from `meter`.
    #[must_use]
    pub fn new(meter: &Meter) -> Self {
        Self {
            duration: meter
                .f64_histogram(REQUEST_DURATION)
                .with_unit("s")
                .with_description("Duration of HTTP requests, by route, method and status class")
                .build(),
            client_errors: meter
                .u64_counter(CLIENT_ERRORS)
                .with_description("Errors apps reported, by platform and code")
                .build(),
        }
    }

    /// Counts one reported client error.
    pub fn client_error(&self, platform: &str, code: &str) {
        self.client_errors.add(
            1,
            &[
                KeyValue::new("platform", platform.to_owned()),
                KeyValue::new("code", code.to_owned()),
            ],
        );
    }

    /// Records one request. `route` is the route template (never the raw path, so ids never
    /// become metric labels).
    pub fn record(&self, route: &str, method: &str, status: u16, seconds: f64) {
        let attributes = [
            KeyValue::new("http.route", route.to_owned()),
            KeyValue::new("http.request.method", method.to_owned()),
            KeyValue::new("http.response.status_class", status_class(status)),
        ];
        self.duration.record(seconds, &attributes);
    }
}

/// A root span for a background job (a GC pass, the replica relay), with its own trace. Its
/// `trace_id` field is the id the trace exporter gives the span, so the job's log lines name a
/// trace the backend has; random when nothing exports (E9).
#[must_use]
pub fn job_span(name: &'static str) -> tracing::Span {
    use opentelemetry::trace::TraceContextExt as _;
    use tracing_opentelemetry::OpenTelemetrySpanExt as _;
    let span = tracing::info_span!(parent: None, "job", otel.name = name, trace_id = tracing::field::Empty);
    let otel_trace = span.context().span().span_context().trace_id();
    let trace_id = if otel_trace == opentelemetry::trace::TraceId::INVALID {
        TraceId::random()
    } else {
        TraceId::from_otel(otel_trace)
    };
    span.record("trace_id", tracing::field::display(&trace_id));
    span
}

/// The GC metrics (E9): how long each pass took, and what became of each vault in it.
#[derive(Debug, Clone)]
pub struct GcMetrics {
    duration: Histogram<f64>,
    vaults: Counter<u64>,
    purges: Counter<u64>,
}

/// The histogram of GC pass durations; its count is the number of passes.
pub const GC_PASS_DURATION: &str = "allmend_server.gc.pass.duration";

/// The counter of vaults a GC pass handled, by `outcome`: `collected`, `leased` (another
/// process held its lease), `failed` or `skipped` (the pass stopped before it).
pub const GC_VAULTS: &str = "allmend_server.gc.vaults";

/// The counter of deleted vaults a GC pass purged (R-3.8.12), by `outcome`: `purged` or
/// `failed` (tried again by the next pass).
pub const GC_PURGED_VAULTS: &str = "allmend_server.gc.purged_vaults";

/// What became of the vaults in one GC pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GcPass {
    /// Collected.
    pub collected: u64,
    /// Left alone: another process held the lease.
    pub leased: u64,
    /// Failed.
    pub failed: u64,
    /// Not reached: the pass stopped first.
    pub skipped: u64,
    /// Deleted vaults purged (R-3.8.12).
    pub purged: u64,
    /// Deleted vaults whose purge failed.
    pub purge_failed: u64,
}

impl GcMetrics {
    /// The instruments, from `meter`.
    #[must_use]
    pub fn new(meter: &Meter) -> Self {
        Self {
            duration: meter
                .f64_histogram(GC_PASS_DURATION)
                .with_unit("s")
                .with_description("Duration of GC passes")
                .build(),
            vaults: meter
                .u64_counter(GC_VAULTS)
                .with_description("Vaults handled by GC passes, by outcome")
                .build(),
            purges: meter
                .u64_counter(GC_PURGED_VAULTS)
                .with_description("Deleted vaults purged by GC passes, by outcome")
                .build(),
        }
    }

    /// Records one pass, once, when it ends.
    pub fn record(&self, seconds: f64, pass: GcPass) {
        self.duration.record(seconds, &[]);
        for (outcome, n) in [
            ("collected", pass.collected),
            ("leased", pass.leased),
            ("failed", pass.failed),
            ("skipped", pass.skipped),
        ] {
            self.vaults.add(n, &[KeyValue::new("outcome", outcome)]);
        }
        for (outcome, n) in [("purged", pass.purged), ("failed", pass.purge_failed)] {
            self.purges.add(n, &[KeyValue::new("outcome", outcome)]);
        }
    }
}

/// `2xx`, `4xx`, … for a status code.
#[must_use]
pub fn status_class(status: u16) -> &'static str {
    match status {
        100..=199 => "1xx",
        200..=299 => "2xx",
        300..=399 => "3xx",
        400..=499 => "4xx",
        _ => "5xx",
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn adopts_valid_traceparent_ids_only() {
        let id = "4bf92f3577b34da6a3ce929d0e0e4736";
        let header = format!("00-{id}-00f067aa0ba902b7-01");
        assert_eq!(TraceId::from_traceparent(&header).unwrap().as_str(), id);
        for bad in [
            String::new(),
            format!("00-{id}-00f067aa0ba902b7"),
            format!("00-{id}-00f067aa0ba902b7-01-extra"),
            format!("ff-{id}-00f067aa0ba902b7-01"),
            format!("00-{}-00f067aa0ba902b7-01", "0".repeat(32)),
            format!("00-{}-00f067aa0ba902b7-01", id.to_uppercase()),
            format!("00-{id}-00f067aa0ba902-01"),
        ] {
            assert!(TraceId::from_traceparent(&bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn random_ids_are_32_hex() {
        let id = TraceId::random();
        assert_eq!(id.as_str().len(), 32);
        assert_eq!(id.to_string(), id.as_str());
        assert!(format!("{id:?}").contains(id.as_str()));
        assert_ne!(TraceId::random(), id);
    }

    #[tokio::test]
    async fn the_current_id_is_scoped_to_the_request() {
        assert!(current_trace_id().is_none());
        let id = TraceId::random();
        let seen = with_trace_id(id.clone(), async { current_trace_id() }).await;
        assert_eq!(seen, Some(id));
    }

    // R-3.8.14
    #[test]
    fn status_classes_and_trace_ids() {
        for (status, class) in [
            (101, "1xx"),
            (200, "2xx"),
            (304, "3xx"),
            (404, "4xx"),
            (500, "5xx"),
            (999, "5xx"),
        ] {
            assert_eq!(status_class(status), class);
        }
        let otel =
            opentelemetry::trace::TraceId::from_hex("4bf92f3577b34da6a3ce929d0e0e4736").unwrap();
        assert_eq!(
            TraceId::from_otel(otel).as_str(),
            "4bf92f3577b34da6a3ce929d0e0e4736"
        );
        let leading_zeros = opentelemetry::trace::TraceId::from_hex("1").unwrap();
        assert_eq!(
            TraceId::from_otel(leading_zeros).as_str(),
            format!("{}1", "0".repeat(31))
        );
    }

    // R-3.8.14
    #[test]
    fn extracts_the_callers_trace_context() {
        use opentelemetry::trace::TraceContextExt as _;
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            "traceparent",
            "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"
                .parse()
                .unwrap(),
        );
        let cx = extract_parent(&headers);
        let remote = cx.span().span_context().clone();
        assert!(remote.is_remote());
        assert_eq!(
            format!("{:032x}", remote.trace_id()),
            "4bf92f3577b34da6a3ce929d0e0e4736"
        );
        let none = extract_parent(&axum::http::HeaderMap::new());
        assert!(!none.span().span_context().is_valid());
    }

    // R-3.8.14
    #[test]
    fn builds_otlp_exporters_and_shuts_them_down() {
        let telemetry = exporters("http://127.0.0.1:9/", Duration::from_secs(3600)).unwrap();
        assert!(telemetry.exporting());
        telemetry.shutdown();
        assert!(!Telemetry::default().exporting());
        Telemetry::default().shutdown();
    }

    /// The test harness's error-log guard (`test_support::is_error_line`, E9) recognises the
    /// error lines of allmend-server's own JSON log, and only those.
    #[test]
    fn the_test_harness_finds_the_server_s_error_lines() {
        use tracing_subscriber::layer::SubscriberExt as _;
        #[derive(Clone, Default)]
        struct Buffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
        impl std::io::Write for Buffer {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let buffer = Buffer::default();
        let out = buffer.clone();
        let subscriber =
            tracing_subscriber::registry().with(log_layer(LogFormat::Json, move || out.clone()));
        tracing::subscriber::with_default(subscriber, || {
            tracing::error!(error = "boom", "a failed dependency");
            tracing::warn!("ERROR in a message is not an error line");
            tracing::info!(level = "ERROR", "nor is a field called level");
        });
        let text = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{text}");
        let errors: Vec<&str> = lines
            .iter()
            .copied()
            .filter(|l| test_support::is_error_line(l))
            .collect();
        assert_eq!(errors.len(), 1, "{text}");
        assert!(errors[0].contains("a failed dependency"), "{text}");
    }

    #[test]
    fn refuses_a_bad_filter() {
        // RUST_LOG would override the configured level; only check when it is unset.
        if std::env::var("RUST_LOG").is_err() {
            let bad = LogConfig {
                format: LogFormat::Json,
                level: "[[[".to_owned(),
            };
            assert!(init(&bad, &TelemetryConfig::default()).is_err());
        }
    }
}
