// SPDX-License-Identifier: AGPL-3.0-or-later
//! A small structured model of a note, rendered to markdown, with random edits on it. The
//! generators build realistic notes (frontmatter, headings, paragraphs, nested task lists with
//! ids, tokens and descriptions, code blocks, CRLF) and the edits a user or agent makes.

use std::fmt::Write as _;

/// `SplitMix64`: a deterministic generator driven by a proptest seed.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `0..n` (`n > 0`).
    pub fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % (n as u64)).unwrap_or(0)
    }

    pub fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

pub const WORDS: [&str; 16] = [
    "call", "Bob", "buy", "milk", "draft", "report", "review", "plan", "water", "plants", "fix",
    "bug", "send", "invoice", "book", "flight",
];
const DATES: [&str; 6] = [
    "2026-11-25",
    "2026-11-28",
    "2026-12-01",
    "2026-12-05T09:00",
    "2027-01-10",
    "2026-11-30",
];
const PEOPLE: [&str; 4] = ["sam", "kim", "lee", "ana"];
const LEVELS: [&str; 3] = ["high", "medium", "low"];
const STATES: [&str; 3] = ["In progress", "Blocked", "Waiting"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub id: Option<String>,
    pub status: char,
    pub title: Vec<String>,
    pub due: Option<String>,
    /// An in-between status, `@status` (R-3.1.65).
    pub state: Option<&'static str>,
    pub p: Option<&'static str>,
    pub assign: Vec<String>,
    pub done: Option<String>,
    pub every: Option<String>,
    pub prev: Option<String>,
    pub desc: Vec<String>,
    pub subtasks: Vec<Task>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Heading(String),
    Para(Vec<String>),
    Tasks(Vec<Task>),
    Code(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub fm: Option<Vec<(String, String)>>,
    pub blocks: Vec<Block>,
    pub eol: &'static str,
    pub final_newline: bool,
}

/// Unique words and ids within one generated history.
pub struct Names {
    counter: u32,
    prefix: u32,
}

impl Names {
    pub fn new(prefix: u32) -> Self {
        Self { counter: 0, prefix }
    }

    pub fn word(&mut self) -> String {
        self.counter += 1;
        format!("w{}x{}", self.prefix, self.counter)
    }

    pub fn id(&mut self) -> String {
        self.counter += 1;
        format!("t-{:x}{:03x}", self.prefix, self.counter)
    }
}

impl Task {
    fn line(&self, indent: usize) -> String {
        let mut s = format!(
            "{}- [{}] {}",
            " ".repeat(indent),
            self.status,
            self.title.join(" ")
        );
        // Canonical token order (R-3.1.16): status, due, every, p, assign, done, prev, id.
        if let Some(st) = self.state {
            let _ = write!(s, " @status({st})");
        }
        if let Some(d) = &self.due {
            let _ = write!(s, " @due({d})");
        }
        if let Some(e) = &self.every {
            let _ = write!(s, " @every({e})");
        }
        if let Some(p) = self.p {
            let _ = write!(s, " @p({p})");
        }
        for a in &self.assign {
            let _ = write!(s, " @assign({a})");
        }
        if let Some(d) = &self.done {
            let _ = write!(s, " @done({d})");
        }
        if let Some(p) = &self.prev {
            let _ = write!(s, " @prev({p})");
        }
        if let Some(i) = &self.id {
            let _ = write!(s, " @id({i})");
        }
        s
    }

    fn render(&self, indent: usize, out: &mut Vec<String>) {
        out.push(self.line(indent));
        for d in &self.desc {
            out.push(format!("{}{d}", " ".repeat(indent + 2)));
        }
        for t in &self.subtasks {
            t.render(indent + 2, out);
        }
    }
}

impl Note {
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(fm) = &self.fm {
            out.push("---".to_owned());
            for (k, v) in fm {
                out.push(format!("{k}: {v}"));
            }
            out.push("---".to_owned());
        }
        for (i, b) in self.blocks.iter().enumerate() {
            if i > 0 || self.fm.is_some() {
                out.push(String::new());
            }
            match b {
                Block::Heading(h) => out.push(format!("## {h}")),
                Block::Para(lines) => out.extend(lines.iter().cloned()),
                Block::Tasks(ts) => {
                    for t in ts {
                        t.render(0, &mut out);
                    }
                }
                Block::Code(lines) => {
                    out.push("```".to_owned());
                    out.extend(lines.iter().cloned());
                    out.push("```".to_owned());
                }
            }
        }
        out
    }

    pub fn render(&self) -> String {
        let lines = self.lines();
        let mut s = String::new();
        for (i, l) in lines.iter().enumerate() {
            s.push_str(l);
            if i + 1 < lines.len() || self.final_newline {
                s.push_str(self.eol);
            }
        }
        s
    }
}

fn words(rng: &mut Rng, names: &mut Names, n: usize) -> Vec<String> {
    let mut w: Vec<String> = (0..n).map(|_| (*rng.pick(&WORDS)).to_owned()).collect();
    // A unique word keeps every line distinct, so alignments are unambiguous.
    w.push(names.word());
    w
}

pub fn gen_task(rng: &mut Rng, names: &mut Names, depth: usize) -> Task {
    let status = *rng.pick(&[' ', ' ', ' ', 'x', '-']);
    let n = 1 + rng.below(3);
    Task {
        id: rng.chance(80).then(|| names.id()),
        status,
        title: words(rng, names, n),
        due: rng.chance(40).then(|| (*rng.pick(&DATES)).to_owned()),
        state: (status == ' ' && rng.chance(20)).then(|| *rng.pick(&STATES)),
        p: rng.chance(30).then(|| *rng.pick(&LEVELS)),
        assign: if rng.chance(25) {
            vec![(*rng.pick(&PEOPLE)).to_owned()]
        } else {
            vec![]
        },
        done: (status == 'x' && rng.chance(70)).then(|| (*rng.pick(&DATES)).to_owned()),
        every: rng.chance(10).then(|| "week".to_owned()),
        prev: None,
        desc: if rng.chance(20) {
            vec![words(rng, names, 2).join(" ")]
        } else {
            vec![]
        },
        subtasks: if depth < 2 && rng.chance(25) {
            (0..=rng.below(2))
                .map(|_| gen_task(rng, names, depth + 1))
                .collect()
        } else {
            vec![]
        },
    }
}

fn gen_block(rng: &mut Rng, names: &mut Names) -> Block {
    match rng.below(10) {
        0 | 1 => Block::Heading(words(rng, names, 1).join(" ")),
        2..=4 => Block::Para(
            (0..=rng.below(3))
                .map(|_| words(rng, names, 2).join(" "))
                .collect(),
        ),
        5..=8 => Block::Tasks(
            (0..=rng.below(4))
                .map(|_| gen_task(rng, names, 0))
                .collect(),
        ),
        _ => Block::Code(vec![format!("- [ ] not a task @id({})", names.id())]),
    }
}

/// A random note.
pub fn gen_note(seed: u64, names: &mut Names) -> Note {
    let mut rng = Rng::new(seed);
    let fm = rng.chance(40).then(|| {
        let mut keys = vec![
            ("title".to_owned(), words(&mut rng, names, 1).join(" ")),
            ("status".to_owned(), "draft".to_owned()),
        ];
        if rng.chance(50) {
            keys.push(("owner".to_owned(), (*rng.pick(&PEOPLE)).to_owned()));
        }
        keys
    });
    let n = 2 + rng.below(7);
    Note {
        fm,
        blocks: (0..n).map(|_| gen_block(&mut rng, names)).collect(),
        eol: if rng.chance(30) { "\r\n" } else { "\n" },
        final_newline: rng.chance(85),
    }
}

/// Which side makes the edits, for keeping the two sides' edits apart.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Who {
    Local,
    Remote,
}

impl Who {
    /// Blocks whose structure this side may change in disjoint mode.
    fn owns(self, block: usize) -> bool {
        match self {
            Who::Local => block.is_multiple_of(4),
            Who::Remote => block % 4 == 2,
        }
    }

    /// Blocks whose task fields this side may change in disjoint mode.
    fn may_edit_fields(self, block: usize) -> bool {
        match self {
            Who::Local => block % 4 != 2,
            Who::Remote => !block.is_multiple_of(4),
        }
    }
}

/// Every task in a list, depth first, as index paths.
fn task_paths(ts: &[Task], prefix: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
    for (i, t) in ts.iter().enumerate() {
        prefix.push(i);
        out.push(prefix.clone());
        task_paths(&t.subtasks, prefix, out);
        prefix.pop();
    }
}

fn task_at<'a>(ts: &'a mut [Task], path: &[usize]) -> &'a mut Task {
    let t = &mut ts[path[0]];
    if path.len() == 1 {
        t
    } else {
        task_at(&mut t.subtasks, &path[1..])
    }
}

/// Field edits a side makes in disjoint mode: local and remote touch different fields.
fn field_edit(rng: &mut Rng, names: &mut Names, t: &mut Task, who: Who, disjoint: bool) {
    let choice = rng.below(3);
    match (who, choice, disjoint) {
        (Who::Local, 0, true) | (_, 0, false) => {
            // Complete or reopen.
            if t.status == ' ' {
                t.status = 'x';
                t.done = Some((*rng.pick(&DATES)).to_owned());
            } else {
                t.status = ' ';
                t.done = None;
            }
        }
        (Who::Local, 1, true) | (_, 1, false) => {
            t.due = if rng.chance(20) {
                None
            } else {
                Some((*rng.pick(&DATES)).to_owned())
            };
        }
        (Who::Local, _, true) => {
            if t.id.is_some() {
                t.title.insert(0, names.word());
            }
        }
        (Who::Remote, 0, true) => {
            t.p = Some(*rng.pick(&LEVELS));
            t.state = Some(*rng.pick(&STATES));
        }
        (Who::Remote, 1, true) => {
            let who = (*rng.pick(&PEOPLE)).to_owned();
            if !t.assign.contains(&who) {
                t.assign.push(who);
                t.assign.sort();
            }
        }
        (Who::Remote, _, true) => {
            if t.id.is_some() {
                t.title.push(names.word());
            }
        }
        (_, _, false) => match rng.below(3) {
            0 => t.title.push(names.word()),
            1 => t.p = Some(*rng.pick(&LEVELS)),
            _ => t.state = rng.chance(70).then(|| *rng.pick(&STATES)),
        },
    }
}

/// Frontmatter edits: in disjoint mode local changes `title` or adds keys and remote changes
/// `status`.
fn edit_frontmatter(note: &mut Note, rng: &mut Rng, who: Who, disjoint: bool, names: &mut Names) {
    if let Some(fm) = &mut note.fm {
        match (who, disjoint) {
            (Who::Local, true) => {
                if rng.chance(50) {
                    fm[0].1 = names.word();
                } else {
                    fm.push((format!("k{}", names.word()), "v".to_owned()));
                }
            }
            (Who::Remote, true) => fm[1].1 = names.word(),
            (_, false) => {
                let i = rng.below(fm.len());
                if rng.chance(20) && fm.len() > 1 {
                    fm.remove(i);
                } else {
                    fm[i].1 = names.word();
                }
            }
        }
    }
}

/// Applies `n` random edits by `who`. In disjoint mode the edits of the two sides never touch
/// the same block structure or the same task field, so a merge must combine them exactly.
pub fn edit(note: &mut Note, seed: u64, who: Who, disjoint: bool, names: &mut Names) {
    let mut rng = Rng::new(seed);
    let n = 1 + rng.below(4);
    for _ in 0..n {
        let nb = note.blocks.len();
        let kind = rng.below(8);
        let structural = kind < 4;
        // In disjoint mode, pick among the blocks this side may touch for this kind of edit.
        let eligible: Vec<usize> = (0..nb)
            .filter(|&b| {
                !disjoint
                    || kind == 7
                    || if structural {
                        who.owns(b)
                    } else {
                        who.may_edit_fields(b) && matches!(note.blocks[b], Block::Tasks(_))
                    }
            })
            .collect();
        if eligible.is_empty() {
            continue;
        }
        let b = *rng.pick(&eligible);
        if kind == 7 {
            edit_frontmatter(note, &mut rng, who, disjoint, names);
            continue;
        }
        let eol_word = names.word();
        match &mut note.blocks[b] {
            Block::Heading(h) if structural => *h = format!("{h} {eol_word}"),
            Block::Para(lines) if structural => {
                let i = rng.below(lines.len());
                match rng.below(3) {
                    0 => lines[i] = words(&mut rng, names, 2).join(" "),
                    1 => lines.insert(i, words(&mut rng, names, 1).join(" ")),
                    _ if lines.len() > 1 => {
                        lines.remove(i);
                    }
                    _ => lines.push(eol_word),
                }
            }
            Block::Tasks(ts) if structural => {
                let mut paths = Vec::new();
                task_paths(ts, &mut Vec::new(), &mut paths);
                match rng.below(4) {
                    0 => {
                        let mut t = gen_task(&mut rng, names, 2);
                        if disjoint {
                            t.id = Some(names.id());
                        }
                        let at = rng.below(ts.len() + 1);
                        ts.insert(at, t);
                    }
                    1 if ts.len() > 1 => {
                        let i = rng.below(ts.len());
                        ts.remove(i);
                    }
                    2 if ts.len() > 1 => {
                        // Move a top-level task within the list.
                        let i = rng.below(ts.len());
                        let t = ts.remove(i);
                        let at = rng.below(ts.len() + 1);
                        ts.insert(at, t);
                    }
                    _ => {
                        let path = rng.pick(&paths).clone();
                        let t = task_at(ts, &path);
                        t.desc.push(words(&mut rng, names, 1).join(" "));
                    }
                }
            }
            Block::Code(lines) if structural => lines.push(eol_word),
            Block::Tasks(ts) => {
                if disjoint && !who.may_edit_fields(b) {
                    continue;
                }
                let mut paths = Vec::new();
                task_paths(ts, &mut Vec::new(), &mut paths);
                let path = rng.pick(&paths).clone();
                let t = task_at(ts, &path);
                field_edit(&mut rng, names, t, who, disjoint);
            }
            _ => {}
        }
        if !disjoint && rng.chance(10) && nb > 1 {
            // A whole block moved or deleted.
            let blk = note.blocks.remove(b);
            if rng.chance(50) {
                let at = rng.below(note.blocks.len() + 1);
                note.blocks.insert(at, blk);
            }
        }
    }
}

/// Line-level edits like an agent or `sed` makes, which need not respect the note's
/// structure: insert, delete, duplicate, swap or rewrite lines, including task lines, fences
/// and frontmatter markers.
pub fn raw_edit(text: &str, seed: u64) -> String {
    let mut rng = Rng::new(seed);
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_owned).collect();
    let pool = [
        "- [ ] new task @id(t-9a01)\n",
        "- [x] done thing @done(2026-11-25) @id(t-9a02)\n",
        "  - [ ] nested @p(high)\n",
        "plain words\n",
        "---\n",
        "```\n",
        "> quoted\n",
        "## Heading\n",
        "\n",
        "key: value\n",
        "- [ ] Water @every(week) @prev(t-1001) @id(t-9a03)\n",
    ];
    for _ in 0..=rng.below(4) {
        let n = lines.len();
        match rng.below(6) {
            0 => {
                let at = rng.below(n + 1);
                lines.insert(at, (*rng.pick(&pool)).to_owned());
            }
            1 if n > 0 => {
                lines.remove(rng.below(n));
            }
            2 if n > 0 => {
                let i = rng.below(n);
                let l = lines[i].clone();
                lines.insert(rng.below(n + 1), l);
            }
            3 if n > 1 => {
                let (i, j) = (rng.below(n), rng.below(n));
                lines.swap(i, j);
            }
            4 if n > 0 => {
                let i = rng.below(n);
                let body = lines[i].trim_end_matches(['\n', '\r']).to_owned();
                let end = lines[i][body.len()..].to_owned();
                let changed = match rng.below(4) {
                    0 => body.replacen("[ ]", "[x]", 1),
                    1 => format!("{body} @due(2026-12-0{})", 1 + rng.below(9)),
                    2 => format!("{body} {}", rng.pick(&WORDS)),
                    _ => body.replacen(' ', "  ", 1),
                };
                lines[i] = format!("{changed}{end}");
            }
            _ => {}
        }
    }
    lines.concat()
}
