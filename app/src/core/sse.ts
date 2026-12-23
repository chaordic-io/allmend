// SPDX-License-Identifier: AGPL-3.0-or-later
// Server-sent events as the live stream carries them (R-3.9.15, R-3.9.16): `event:` and `data:`
// lines ended by an empty line, read from chunks cut anywhere (even inside a line or a character's
// bytes, which the decoder before this keeps). The sync's own stream is read by vault-core's one
// implementation (vault-wasm); this reads only the live stream, which the app opens itself.

/** One event: its name (`message` when it names none) and its data lines joined by `\n`. */
export interface ServerEvent {
  readonly event: string;
  readonly data: string;
}

/** Reads events from text fed in pieces. */
export class EventReader {
  private buffer = "";
  private event = "";
  private data: string[] = [];

  /** The events `text` completes, in order. */
  feed(text: string): ServerEvent[] {
    this.buffer += text;
    const out: ServerEvent[] = [];
    for (;;) {
      const end = this.buffer.search(/\r\n|\r|\n/);
      if (end < 0) break;
      // A CR at the very end may be the first half of a CRLF still to come.
      if (this.buffer[end] === "\r" && end === this.buffer.length - 1) break;
      const line = this.buffer.slice(0, end);
      this.buffer = this.buffer.slice(end + (this.buffer.startsWith("\r\n", end) ? 2 : 1));
      const done = this.line(line);
      if (done !== null) out.push(done);
    }
    return out;
  }

  /** The events the end of the text completes: a CR it ended with ends a line. */
  end(): ServerEvent[] {
    if (!this.buffer.endsWith("\r")) return [];
    const out = this.feed("\n");
    return out;
  }

  private line(line: string): ServerEvent | null {
    if (line === "") {
      if (this.data.length === 0) {
        this.event = "";
        return null;
      }
      const done = { event: this.event === "" ? "message" : this.event, data: this.data.join("\n") };
      this.event = "";
      this.data = [];
      return done;
    }
    // A comment (the server's keep-alive).
    if (line.startsWith(":")) return null;
    const colon = line.indexOf(":");
    const field = colon < 0 ? line : line.slice(0, colon);
    let value = colon < 0 ? "" : line.slice(colon + 1);
    if (value.startsWith(" ")) value = value.slice(1);
    if (field === "event") this.event = value;
    else if (field === "data") this.data.push(value);
    return null;
  }
}

/**
 * Reads the events of a streamed response body until it ends or `signal` aborts; `onEvent` hears
 * each. Resolves when the stream ends; rejects when reading fails.
 */
export async function readEvents(body: ReadableStream<Uint8Array>, onEvent: (event: ServerEvent) => void): Promise<void> {
  const reader = body.getReader();
  const decoder = new TextDecoder();
  const events = new EventReader();
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      for (const event of events.feed(decoder.decode(value, { stream: true }))) onEvent(event);
    }
    for (const event of events.end()) onEvent(event);
  } finally {
    reader.releaseLock();
  }
}
