// SPDX-License-Identifier: AGPL-3.0-or-later
// The live stream's events (R-3.9.15, R-3.9.16), read from chunks cut anywhere.
import fc from "fast-check";
import { describe, expect, it } from "vitest";
import { EventReader, readEvents, type ServerEvent } from "./sse";

const event = fc.record({ event: fc.stringMatching(/^[a-z]{1,8}$/), data: fc.stringMatching(/^[^\r\n]{1,20}$/) });

describe("EventReader", () => {
  it("reads the same events however the text is cut and whatever line breaks it uses", () => {
    fc.assert(
      fc.property(fc.array(event, { maxLength: 6 }), fc.constantFrom("\n", "\r\n", "\r"), fc.array(fc.nat(), { maxLength: 8 }), (events, eol, cuts) => {
        const text = events.map((e) => `: keep-alive${eol}${eol}event: ${e.event}${eol}data: ${e.data}${eol}${eol}`).join("");
        const reader = new EventReader();
        const got: ServerEvent[] = [];
        let from = 0;
        for (const cut of [...cuts.map((c) => c % (text.length + 1))].sort((a, b) => a - b)) {
          got.push(...reader.feed(text.slice(from, Math.max(from, cut))));
          from = Math.max(from, cut);
        }
        got.push(...reader.feed(text.slice(from)), ...reader.end());
        expect(got).toEqual(events);
      }),
      { numRuns: 300 },
    );
  });

  it("joins data lines, names an unnamed event `message` and skips empty ones", () => {
    const reader = new EventReader();
    expect(reader.feed("data: a\ndata:b\n\nevent: x\n\nevent: y\ndata\n\n")).toEqual([
      { event: "message", data: "a\nb" },
      { event: "y", data: "" },
    ]);
  });

  it("reads a streamed body to its end", async () => {
    const bytes = new TextEncoder().encode("event: presence\ndata: {\"open\":[]}\n\nevent: relay\ndata: é\n\n");
    const body = new ReadableStream<Uint8Array>({
      start(controller) {
        // Cut inside the two bytes of "é".
        controller.enqueue(bytes.slice(0, bytes.length - 3));
        controller.enqueue(bytes.slice(bytes.length - 3));
        controller.close();
      },
    });
    const got: ServerEvent[] = [];
    await readEvents(body, (e) => got.push(e));
    expect(got).toEqual([
      { event: "presence", data: '{"open":[]}' },
      { event: "relay", data: "é" },
    ]);
  });
});
