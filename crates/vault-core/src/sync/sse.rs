// SPDX-License-Identifier: AGPL-3.0-or-later
//! Server-sent events (`GET /vaults/{id}/events`, R-3.4.28, R-3.9.15), read line by line as the
//! HTML standard's event stream says. One reader for every client of the stream: the sync
//! runner's ([`crate::sync::HttpTransport`]) and the desktop shell's live stream.

/// One server-sent event: its name (`message` when the server names none) and its data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    /// The `event:` field.
    pub event: String,
    /// The `data:` lines, joined by line feeds.
    pub data: String,
}

/// What a line of the stream completed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SseLine {
    /// A comment line (`: keep-alive`) between events: the server is still there.
    KeepAlive,
    /// An event, ended by an empty line.
    Event(SseEvent),
}

/// Reads server-sent events line by line: `field: value` lines (one space after the colon
/// dropped), comment lines (`:`) skipped, an empty line ending the event; an event without data
/// is none.
#[derive(Debug, Default)]
pub struct SseReader {
    event: String,
    data: Option<String>,
}

impl SseReader {
    /// One line of the stream, without its line ending: the event it ends, or a keep-alive for a
    /// comment between events.
    pub fn line(&mut self, line: &str) -> Option<SseLine> {
        if line.is_empty() {
            let event = std::mem::take(&mut self.event);
            return self.data.take().map(|data| {
                SseLine::Event(SseEvent {
                    event: if event.is_empty() {
                        "message".to_owned()
                    } else {
                        event
                    },
                    data,
                })
            });
        }
        if line.starts_with(':') {
            let between = self.event.is_empty() && self.data.is_none();
            return between.then_some(SseLine::KeepAlive);
        }
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "event" => value.clone_into(&mut self.event),
            "data" => match &mut self.data {
                Some(data) => {
                    data.push('\n');
                    data.push_str(value);
                }
                None => self.data = Some(value.to_owned()),
            },
            _ => {}
        }
        None
    }

    /// [`Self::line`], the events only.
    pub fn event(&mut self, line: &str) -> Option<SseEvent> {
        match self.line(line)? {
            SseLine::Event(event) => Some(event),
            SseLine::KeepAlive => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn events(text: &str) -> Vec<SseEvent> {
        let mut reader = SseReader::default();
        text.lines().filter_map(|l| reader.event(l)).collect()
    }

    #[test]
    fn r_3_9_15_reads_the_live_streams_events_as_the_standard_says() {
        let heard = events(
            ": keep-alive\n\nevent: head\ndata: {\"rev\":3}\n\nevent:presence\ndata:{\"open\":[]}\n\n\
             data: a\ndata: b\n\nevent: nothing\n\nevent: relay\nid: 7\ndata\n\n",
        );
        let pairs: Vec<(&str, &str)> = heard
            .iter()
            .map(|e| (e.event.as_str(), e.data.as_str()))
            .collect();
        assert_eq!(
            pairs,
            [
                ("head", "{\"rev\":3}"),
                ("presence", "{\"open\":[]}"),
                ("message", "a\nb"),
                ("relay", ""),
            ]
        );
    }

    #[test]
    fn r_3_4_28_a_comment_between_events_is_a_keep_alive_and_inside_one_is_skipped() {
        let mut reader = SseReader::default();
        let read: Vec<Option<SseLine>> =
            [": keep-alive", "", "event: rev", ": inside", "data: 1", ""]
                .iter()
                .map(|l| reader.line(l))
                .collect();
        assert_eq!(
            read,
            [
                Some(SseLine::KeepAlive),
                None,
                None,
                None,
                None,
                Some(SseLine::Event(SseEvent {
                    event: "rev".to_owned(),
                    data: "1".to_owned()
                })),
            ]
        );
    }

    proptest! {
        /// Whatever events the server sends, with keep-alives between them, the reader gives
        /// back each one as sent.
        #[test]
        fn r_3_9_15_every_event_sent_is_read_back(
            sent in proptest::collection::vec(("[a-z]{1,10}", "[^\r\n]{0,40}", any::<bool>()), 0..12),
        ) {
            let mut text = String::new();
            for (event, data, keep_alive) in &sent {
                if *keep_alive {
                    text.push_str(":\n\n");
                }
                text.push_str("event: ");
                text.push_str(event);
                text.push_str("\ndata: ");
                text.push_str(data);
                text.push_str("\n\n");
            }
            let read = events(&text);
            let wanted: Vec<SseEvent> = sent
                .iter()
                .map(|(event, data, _)| SseEvent { event: event.clone(), data: data.clone() })
                .collect();
            prop_assert_eq!(read, wanted);
        }
    }
}
