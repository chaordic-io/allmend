// SPDX-License-Identifier: AGPL-3.0-or-later
//! Captures error-level log events so tests fail on errors they did not expect (CLAUDE.md
//! "Observable, with quiet logs").
//!
//! Each event is attributed to the `trace_id` of the innermost span that has one: the server's
//! `request` span (whose id the test client chose) or the runner's `case` span. Every case owns a
//! trace-id prefix, so cases running in parallel only see their own errors.

use std::fmt::{self, Write as _};
use std::sync::{Mutex, OnceLock};

use opentelemetry_sdk::trace::{InMemorySpanExporter, SdkTracerProvider};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::{Context, Layer, SubscriberExt as _};
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::util::SubscriberInitExt as _;

/// One captured error event.
#[derive(Debug, Clone)]
pub struct Captured {
    /// The trace id of the span it happened in, if any.
    pub trace_id: Option<String>,
    /// The message and fields, as text.
    pub text: String,
}

fn captured() -> &'static Mutex<Vec<Captured>> {
    static ERRORS: OnceLock<Mutex<Vec<Captured>>> = OnceLock::new();
    ERRORS.get_or_init(|| Mutex::new(Vec::new()))
}

/// The spans every server in this run exported, through the same OpenTelemetry layer `allmend-server`
/// installs in production, into memory.
pub fn spans() -> Vec<opentelemetry_sdk::trace::SpanData> {
    span_exporter().get_finished_spans().unwrap_or_default()
}

fn span_exporter() -> &'static InMemorySpanExporter {
    static EXPORTER: OnceLock<InMemorySpanExporter> = OnceLock::new();
    EXPORTER.get_or_init(InMemorySpanExporter::default)
}

/// Installs the capturing subscriber, the OpenTelemetry layer (into memory), and readable output
/// at `RUST_LOG` (default off: the runner prints any unexpected error itself).
pub fn install() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("off"));
    let output = tracing_subscriber::fmt::layer()
        .with_test_writer()
        .with_filter(filter);
    let provider = SdkTracerProvider::builder()
        .with_simple_exporter(span_exporter().clone())
        .build();
    let layer = allmend_server::telemetry::otel_layer(&provider);
    // The provider lives for the whole run.
    std::mem::forget(provider);
    let _ = tracing_subscriber::registry()
        .with(CaptureLayer)
        .with(layer)
        .with(output)
        .try_init();
}

/// Removes and returns the errors whose trace id starts with `prefix`.
pub fn take(prefix: &str) -> Vec<Captured> {
    take_where(|c| c.trace_id.as_deref().is_some_and(|t| t.starts_with(prefix)))
}

/// Removes and returns the errors `matches` picks, for code that logs under its own trace id.
pub fn take_where(matches: impl Fn(&Captured) -> bool) -> Vec<Captured> {
    let mut all = captured()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (mine, rest): (Vec<_>, Vec<_>) = all.drain(..).partition(|c| matches(c));
    *all = rest;
    mine
}

/// Removes and returns every remaining error.
pub fn take_all() -> Vec<Captured> {
    std::mem::take(
        &mut *captured()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    )
}

struct TraceId(String);

struct CaptureLayer;

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for CaptureLayer {
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let mut visitor = TraceVisitor(None);
        attrs.record(&mut visitor);
        if let (Some(trace), Some(span)) = (visitor.0, ctx.span(id)) {
            span.extensions_mut().insert(TraceId(trace));
        }
    }

    fn on_record(&self, id: &Id, values: &tracing::span::Record<'_>, ctx: Context<'_, S>) {
        let mut visitor = TraceVisitor(None);
        values.record(&mut visitor);
        if let (Some(trace), Some(span)) = (visitor.0, ctx.span(id)) {
            span.extensions_mut().replace(TraceId(trace));
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        if *event.metadata().level() != Level::ERROR {
            return;
        }
        let trace_id = ctx.event_scope(event).and_then(|scope| {
            scope
                .into_iter()
                .find_map(|span| span.extensions().get::<TraceId>().map(|t| t.0.clone()))
        });
        let mut text = TextVisitor(String::new());
        event.record(&mut text);
        captured()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(Captured {
                trace_id,
                text: text.0,
            });
    }
}

struct TraceVisitor(Option<String>);

impl Visit for TraceVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "trace_id" {
            self.0 = Some(format!("{value:?}"));
        }
    }
}

struct TextVisitor(String);

impl Visit for TextVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if !self.0.is_empty() {
            self.0.push(' ');
        }
        let _ = write!(self.0, "{}={value:?}", field.name());
    }
}
