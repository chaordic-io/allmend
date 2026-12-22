// SPDX-License-Identifier: AGPL-3.0-or-later
//! Following the history log from outside a session (R-3.10.1, R-3.6.87): the files another
//! Allmend process (the CLI, `allmend mcp`, an `allmend watch` in a sandbox) changed since the
//! last look, for an app on a mount that reports no change events.

use jiff::Timestamp;

use super::{last_line, log_path, parse_log};
use crate::paths::VaultPath;
use crate::vault::{Fs, FsError};

/// Where a reader of `log.jsonl` has got to: the bytes it read, the last complete line (to
/// notice a rewrite) and the time of the newest record it saw.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogTail {
    offset: u64,
    tail: Vec<u8>,
    newest: Option<Timestamp>,
}

impl LogTail {
    /// A reader at the log's current end: what is there now counts as seen.
    ///
    /// # Errors
    /// Storage errors.
    pub fn at_end(fs: &dyn Fs) -> Result<Self, FsError> {
        let mut tail = Self::default();
        tail.poll(fs)?; // what is there now was there before: not reported
        Ok(tail)
    }

    /// The files named by the records appended since the last look (a rename's old path
    /// too), each once, in log order. A log rewritten meanwhile (compaction, R-3.3.12) is read
    /// again and names the files of the records no older than the newest seen before; a log
    /// that is gone names none.
    ///
    /// # Errors
    /// Storage errors.
    pub fn poll(&mut self, fs: &dyn Fs) -> Result<Vec<VaultPath>, FsError> {
        let start = self.offset.saturating_sub(self.tail.len() as u64);
        let Some(bytes) = fs.read_from(&log_path(), start)? else {
            *self = Self::default();
            return Ok(Vec::new());
        };
        let (records, consumed, base) = if bytes.starts_with(&self.tail) {
            let rest = &bytes[self.tail.len()..];
            let (records, consumed, _) = parse_log(rest);
            if consumed > 0 {
                self.tail = last_line(&rest[..consumed]).to_vec();
            }
            (records, consumed, self.offset)
        } else {
            // Rewritten underneath: read it whole, keep what may be new.
            let whole = fs.read(&log_path())?.unwrap_or_default();
            let (records, consumed, _) = parse_log(&whole);
            self.tail = last_line(&whole[..consumed]).to_vec();
            let since = self.newest;
            let records = records
                .into_iter()
                .filter(|r| since.is_none_or(|t| r.time >= t))
                .collect();
            (records, consumed, 0)
        };
        self.offset = base + consumed as u64;
        // Each path once, in log order; the set keeps a bulk append (a sync pull, an import)
        // linear.
        let mut seen: std::collections::HashSet<&VaultPath> = std::collections::HashSet::new();
        let mut out: Vec<VaultPath> = Vec::new();
        for r in &records {
            self.newest = self.newest.max(Some(r.time));
            for p in r.from.iter().chain(std::iter::once(&r.path)) {
                if seen.insert(p) {
                    out.push(p.clone());
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::history::{Actor, ChangeId, ChangeOp, ChangeRecord, History};
    use crate::vault::{ContentHash, MemoryFs};

    fn record(path: &str, from: Option<&str>, secs: i64) -> ChangeRecord {
        ChangeRecord {
            id: ChangeId::new(Timestamp::from_second(secs).unwrap(), 7),
            time: Timestamp::from_second(secs).unwrap(),
            actor: Actor::Cli,
            op: if from.is_some() {
                ChangeOp::Rename
            } else {
                ChangeOp::Create
            },
            path: VaultPath::new(path).unwrap(),
            from: from.map(|f| VaultPath::new(f).unwrap()),
            before: None,
            after: Some(ContentHash::of(path.as_bytes())),
            undoes: None,
            restores: None,
            merged: 0,
            merge: None,
            conflicts: Vec::new(),
            claim: None,
            agent: None,
            extra: std::collections::BTreeMap::new(),
        }
    }

    fn names(paths: &[VaultPath]) -> Vec<&str> {
        paths.iter().map(VaultPath::as_str).collect()
    }

    #[test]
    fn r_3_6_87_names_the_files_of_records_appended_since_the_last_look() {
        let fs = Arc::new(MemoryFs::new());
        let history = History::new(fs.clone());
        let mut tail = LogTail::at_end(fs.as_ref()).unwrap();
        assert!(tail.poll(fs.as_ref()).unwrap().is_empty(), "no log yet");
        history.append(&record("Old.md", None, 10)).unwrap();
        let mut late = LogTail::at_end(fs.as_ref()).unwrap();
        assert!(late.poll(fs.as_ref()).unwrap().is_empty(), "there before");
        assert_eq!(names(&tail.poll(fs.as_ref()).unwrap()), ["Old.md"]);
        history.append(&record("A.md", None, 20)).unwrap();
        history.append(&record("B.md", Some("A.md"), 21)).unwrap();
        assert_eq!(names(&tail.poll(fs.as_ref()).unwrap()), ["A.md", "B.md"]);
        assert_eq!(names(&late.poll(fs.as_ref()).unwrap()), ["A.md", "B.md"]);
        assert!(tail.poll(fs.as_ref()).unwrap().is_empty(), "each once");
        // A line still being written waits for its end.
        fs.append(&log_path(), b"{\"partial").unwrap();
        assert!(tail.poll(fs.as_ref()).unwrap().is_empty(), "nothing more");
    }

    #[test]
    fn r_3_6_87_a_rewritten_log_names_what_may_be_new() {
        let fs = Arc::new(MemoryFs::new());
        let history = History::new(fs.clone());
        history.append(&record("A.md", None, 10)).unwrap();
        history.append(&record("B.md", None, 20)).unwrap();
        let mut tail = LogTail::at_end(fs.as_ref()).unwrap();
        // Compaction rewrote it (merging A's records), and a write came after.
        let mut merged = record("A.md", None, 10);
        merged.merged = 2;
        let lines = [merged, record("B.md", None, 20), record("C.md", None, 30)]
            .iter()
            .map(ChangeRecord::to_line)
            .collect::<String>();
        fs.write_atomic(&log_path(), lines.as_bytes()).unwrap();
        assert_eq!(names(&tail.poll(fs.as_ref()).unwrap()), ["B.md", "C.md"]);
        assert!(tail.poll(fs.as_ref()).unwrap().is_empty(), "nothing more");
        fs.remove(&log_path()).unwrap();
        assert!(tail.poll(fs.as_ref()).unwrap().is_empty(), "gone");
    }
}
