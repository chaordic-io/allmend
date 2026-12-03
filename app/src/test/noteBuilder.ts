// SPDX-License-Identifier: AGPL-3.0-or-later
// Test and demo fixtures only: builds a note's text and the ParsedNote the core would return for
// it, together, piece by piece. It never reads markdown back (E12): every span is recorded while
// the text is written.
import type {
  CodeBlock,
  Heading,
  Link,
  NotePath,
  ParsedNote,
  QueryBlock,
  Span,
  TagOccurrence,
  Task,
  TaskStatus,
  Token,
} from "../core/types";

const bytes = (text: string) => new TextEncoder().encode(text).length;

/**
 * A piece of inline text: plain, a `[[link]]` (with its `|text`), an `![[embed]]` (with its `|alt`), a markdown
 * image `![alt](dest)` (`target` as the core decodes it, `external` for a URL) or a `#tag`.
 */
export type Inline =
  | string
  | { readonly link: string; readonly text?: string }
  | { readonly embed: string; readonly alt?: string }
  | { readonly image: { readonly dest: string; readonly alt: string; readonly target?: string; readonly external?: boolean } }
  | { readonly tag: string };

/** An inline piece as written. */
function written(p: Inline): string {
  if (typeof p === "string") return p;
  if ("link" in p) return `[[${p.link}${p.text === undefined ? "" : `|${p.text}`}]]`;
  if ("embed" in p) return `![[${p.embed}${p.alt === undefined ? "" : `|${p.alt}`}]]`;
  if ("image" in p) return `![${p.image.alt}](${p.image.dest})`;
  return `#${p.tag}`;
}

export interface TaskSpec {
  readonly title: readonly Inline[];
  readonly status?: TaskStatus;
  readonly tokens?: readonly (readonly [string, string | null])[];
  readonly indent?: number;
  readonly description?: readonly string[];
}

export class NoteBuilder {
  private text = "";
  private line = 1;
  private readonly headings: Heading[] = [];
  private readonly codeBlocks: CodeBlock[] = [];
  private readonly queryBlocks: QueryBlock[] = [];
  private readonly tasks: Task[] = [];
  private readonly markers: { marker: Span; checkbox: Span }[] = [];
  private readonly links: Link[] = [];
  private readonly tags: TagOccurrence[] = [];
  private readonly headingPath: string[] = [];
  private readonly openParents: { indent: number; index: number }[] = [];

  readonly path: string;
  private readonly title: string;

  constructor(path: string, title: string) {
    this.path = path;
    this.title = title;
  }

  private get offset(): number {
    return bytes(this.text);
  }

  private write(piece: string): Span {
    const start = this.offset;
    this.text += piece;
    return { start, end: this.offset };
  }

  private endLine(): void {
    this.text += "\n";
    this.line += 1;
  }

  /** Writes inline pieces, recording links and tags; returns their spans. */
  private inline(pieces: readonly Inline[]): { links: Link[]; tags: TagOccurrence[] } {
    const links: Link[] = [];
    const tags: TagOccurrence[] = [];
    for (const piece of pieces) {
      if (typeof piece === "string") this.write(piece);
      else if ("link" in piece) {
        const start = this.offset;
        this.write(`[[${piece.link}`);
        let text: Pick<Link, "text" | "text_span"> = { text: null };
        if (piece.text !== undefined) {
          this.write("|");
          text = { text: piece.text, text_span: this.write(piece.text) };
        }
        this.write("]]");
        links.push({ kind: "note", syntax: "wiki", target: piece.link, heading: null, ...text, span: { start, end: this.offset } });
      } else if ("embed" in piece) {
        links.push({ kind: "embed", syntax: "wiki", target: piece.embed, heading: null, text: piece.alt ?? null, span: this.write(written(piece)) });
      } else if ("image" in piece) {
        const { alt, dest, target, external = false } = piece.image;
        const span = this.write(written(piece));
        links.push({ kind: external ? "external" : "embed", syntax: "markdown", target: target ?? dest, heading: null, text: alt === "" ? null : alt, span, ...(external ? { image: true } : {}) });
      } else tags.push({ tag: piece.tag, span: this.write(`#${piece.tag}`) });
    }
    this.links.push(...links);
    this.tags.push(...tags);
    return { links, tags };
  }

  heading(level: number, text: string): this {
    const start = this.offset;
    const marker = this.write("#".repeat(level));
    this.write(` ${text}`);
    this.endLine();
    this.headings.push({ level, text, line: this.line - 1, span: { start, end: this.offset }, marker_span: marker });
    this.headingPath.splice(level - 1, this.headingPath.length, text);
    return this;
  }

  paragraph(...pieces: Inline[]): this {
    this.inline(pieces);
    this.endLine();
    return this;
  }

  blank(): this {
    this.endLine();
    return this;
  }

  task(spec: TaskSpec): this {
    const indent = spec.indent ?? 0;
    const status = spec.status ?? "open";
    const start = this.offset;
    const line = this.line;
    this.write(" ".repeat(indent));
    const marker = this.write("-");
    this.write(" ");
    const checkbox = this.write(status === "open" ? "[ ]" : status === "done" ? "[x]" : "[-]");
    this.markers.push({ marker, checkbox });
    this.write(" ");
    const { links, tags } = this.inline(spec.title);
    const tokens: Token[] = [];
    for (const [key, value] of spec.tokens ?? []) {
      this.write(" ");
      tokens.push({ key, value, span: this.write(value === null ? `@${key}` : `@${key}(${value})`) });
    }
    const lineSpan = { start, end: this.offset };
    this.endLine();
    const description = (spec.description ?? []).map((text) => {
      const lineStart = this.offset;
      this.write(`${" ".repeat(indent + 2)}${text}`);
      const span = { start: lineStart, end: this.offset };
      this.endLine();
      return { line: this.line - 1, span, text };
    });
    while (this.openParents.length > 0 && (this.openParents.at(-1)?.indent ?? 0) >= indent) this.openParents.pop();
    const parent = this.openParents.at(-1)?.index ?? null;
    const index = this.tasks.length;
    const plain = spec.title.map(written).join("");
    this.tasks.push({
      status,
      title: plain.trim(),
      tags: tags.map((t) => t.tag),
      links,
      tokens,
      parent,
      subtasks: [],
      description,
      location: {
        path: this.path as NotePath,
        line,
        last_line: this.line - 1,
        line_span: lineSpan,
        span: { start, end: this.offset },
        heading_path: [...this.headingPath],
      },
    });
    if (parent !== null) {
      const p = this.tasks[parent];
      if (p !== undefined) this.tasks[parent] = { ...p, subtasks: [...p.subtasks, index] };
    }
    this.openParents.push({ indent, index });
    return this;
  }

  query(text: string): this {
    const { firstLine, span, content } = this.fenced("query", text);
    // As the core reports it (R-3.1.9): the text inside the fences, its last line break included.
    this.queryBlocks.push({ query: `${text}\n`, line: firstLine, span, content_span: { start: content.start, end: content.end + 1 } });
    return this;
  }

  /** A fenced code block with this info string (`mermaid`, `sh`), as the core reports it. */
  code(info: string, text: string): this {
    this.fenced(info, text);
    return this;
  }

  private fenced(info: string, text: string): { firstLine: number; span: Span; content: Span } {
    const start = this.offset;
    const firstLine = this.line;
    const open = this.write("```");
    this.write(info);
    this.endLine();
    const content = this.write(text);
    this.endLine();
    this.line += text.split("\n").length - 1;
    const close = this.write("```");
    this.endLine();
    const span = { start, end: this.offset };
    this.codeBlocks.push({ fenced: true, info, line: firstLine, last_line: this.line - 1, span, content_span: content, code: text, fence_spans: [open, close] });
    return { firstLine, span, content };
  }

  /** Raw text with no structure (a conflict callout's lines, for example); returns its span. */
  raw(text: string): Span {
    const span = this.write(text);
    this.line += text.split("\n").length - 1;
    return span;
  }

  build(): { text: string; parsed: ParsedNote } {
    return {
      text: this.text,
      parsed: {
        path: this.path as NotePath,
        title: this.title,
        frontmatter: null,
        headings: this.headings,
        code_blocks: this.codeBlocks,
        query_blocks: this.queryBlocks,
        stats_blocks: [],
        list_items: this.tasks.map((task, i) => ({
          line: task.location.line,
          last_line: task.location.last_line,
          line_span: task.location.line_span,
          span: task.location.span,
          parent: task.parent,
          task: i,
          marker_span: this.markers[i]?.marker ?? task.location.line_span,
          ...(this.markers[i] === undefined ? {} : { checkbox_span: this.markers[i].checkbox }),
        })),
        tasks: this.tasks,
        links: this.links,
        tags: this.tags,
      },
    };
  }
}
