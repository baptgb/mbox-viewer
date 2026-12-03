import { describe, expect, it } from "vitest";
import messagesDoc from "../../docs/messages.md?raw";
import { ERRORS, SOURCE_WARNINGS, WARNINGS } from "./mockMessages";

/** `[code, message]` of the rows of the docs/messages.md section starting at `heading`. */
function rowsOf(heading: string): [string, string][] {
  const start = messagesDoc.indexOf(heading);
  const section = messagesDoc.slice(start, messagesDoc.indexOf("\n## ", start + 1));
  return [...section.matchAll(/^\|[^|]*\| `([a-z_]+)` \|[^|]*\| `(.+)` \|$/gm)].map((m) => [m[1] ?? "", m[2] ?? ""]);
}

describe("mock message tables follow docs/messages.md", () => {
  it("error codes and English templates", () => {
    const rows = [...rowsOf("## Annotations"), ...rowsOf("## Opening a source"), ...rowsOf("## Dynamic folders and export")];
    expect(rows.length).toBeGreaterThanOrEqual(28);
    expect(Object.entries(ERRORS).sort()).toEqual(rows.sort());
  });

  it("warning codes and English templates (`other` has no template)", () => {
    const rows = rowsOf("## Search warnings").filter(([code]) => code !== "other");
    expect(rows.length).toBeGreaterThanOrEqual(17);
    expect(Object.entries(WARNINGS).sort()).toEqual(rows.sort());
  });

  it("mailbox warning codes and English templates (v0.8)", () => {
    const rows = rowsOf("## Mailbox warnings");
    expect(rows.length).toBeGreaterThanOrEqual(1);
    expect(Object.entries(SOURCE_WARNINGS).sort()).toEqual(rows.sort());
  });
});
