import { afterEach, describe, expect, it } from "vitest";
import { setLang } from "../i18n";
import { MAIL_FILE_EXTENSIONS, isMessageFile, mailFileFilters, planOpen } from "./sources";

describe("mail sources", () => {
  afterEach(() => setLang("en"));

  it("the file dialog accepts mbox, mbx, eml and emlx", () => {
    expect([...MAIL_FILE_EXTENSIONS]).toEqual(["mbox", "mbx", "eml", "emlx"]);
    expect(mailFileFilters()).toEqual([{ name: "Mail files", extensions: ["mbox", "mbx", "eml", "emlx"] }]);
    setLang("fr");
    expect(mailFileFilters()[0]?.name).toBe("Fichiers mail");
  });

  it("recognizes single message files, whatever the case", () => {
    expect(isMessageFile("/a/b/Hello.eml")).toBe(true);
    expect(isMessageFile("C:\\Mail\\12345.EMLX")).toBe(true);
    expect(isMessageFile("/a/All mail.mbox")).toBe(false);
    expect(isMessageFile("/a/folder")).toBe(false);
    expect(isMessageFile("/a/notes.eml.txt")).toBe(false);
  });

  it("one path per call, except several message files that become a single open_messages call", () => {
    expect(planOpen(["/a/All mail.mbox", "/b/Archive.mbx"])).toEqual([
      { type: "path", path: "/a/All mail.mbox" },
      { type: "path", path: "/b/Archive.mbx" },
    ]);
    expect(planOpen(["/m/one.eml"])).toEqual([{ type: "path", path: "/m/one.eml" }]);
    expect(planOpen(["/m/one.eml", "/m/two.EMLX", "/m/three.eml"])).toEqual([
      { type: "messages", paths: ["/m/one.eml", "/m/two.EMLX", "/m/three.eml"] },
    ]);
  });

  it("keeps the order, the message group taking the place of its first file", () => {
    expect(planOpen(["/a/x.mbox", "/m/one.eml", "/f/Exported", "/m/two.eml"])).toEqual([
      { type: "path", path: "/a/x.mbox" },
      { type: "messages", paths: ["/m/one.eml", "/m/two.eml"] },
      { type: "path", path: "/f/Exported" },
    ]);
  });

  it("no extension check for anything else: folders (even with a dot) and unknown files go to the backend", () => {
    expect(planOpen(["/Users/emma/Mail.backup", "/tmp/notes.txt"])).toEqual([
      { type: "path", path: "/Users/emma/Mail.backup" },
      { type: "path", path: "/tmp/notes.txt" },
    ]);
  });

  it("ignores blank paths and duplicates", () => {
    expect(planOpen(["", "  ", "/a/x.mbox", "/a/x.mbox", "/m/1.eml", "/m/1.eml"])).toEqual([
      { type: "path", path: "/a/x.mbox" },
      { type: "path", path: "/m/1.eml" },
    ]);
  });
});
