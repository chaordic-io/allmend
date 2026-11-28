// R-3.6.60, R-3.6.61, R-3.1.67: which projects the Projects filter shows, which the pickers
// offer, and what a project's menu offers
// (docs/decisions/2026-11-28-done-and-archived-projects-leave-the-lists-behind-a-status-f.md).
import { act, renderHook } from "@testing-library/react";
import fc from "fast-check";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ProjectStatus, VaultId } from "../../core/types";
import {
  actionStatus,
  filterProjects,
  hiddenProjectFolders,
  inFilter,
  isClosed,
  pickableProjects,
  projectActions,
  rememberedProjectFilter,
  rememberProjectFilter,
  shownStatus,
  closedThrough,
  useProjectFilter,
  type ProjectFilter,
} from "./projectFilter";

const v = "v" as VaultId;
const project = (folder: string, status: ProjectStatus, vault: VaultId = v) => ({ vault, folder, status, title: folder });
const STATUSES: readonly ProjectStatus[] = ["active", "paused", "done", "archived"];

afterEach(() => {
  window.localStorage.clear();
  vi.restoreAllMocks();
});

describe("R-3.6.60: the Projects filter", () => {
  it("R-3.6.60: Active shows active and paused projects, Done the done, Archived the archived, All every one", () => {
    const want: Record<ProjectFilter, readonly ProjectStatus[]> = { active: ["active", "paused"], done: ["done"], archived: ["archived"], all: STATUSES };
    for (const [filter, statuses] of Object.entries(want) as [ProjectFilter, readonly ProjectStatus[]][]) {
      expect(STATUSES.filter((s) => inFilter(s, filter)), filter).toEqual(statuses);
    }
    expect(STATUSES.filter(isClosed)).toEqual(["done", "archived"]);
  });

  it("R-3.1.67: a project inside a closed one's folder shows as closed; the nearest closed one decides", () => {
    const all = [project("Trips", "archived"), project("Trips/Rome", "active"), project("Trips/Rome/Food", "paused"), project("Work", "done"), project("Work/Hiring", "archived"), project("Garden", "paused")];
    const shown = all.map((p) => shownStatus(p, all));
    expect(shown).toEqual(["archived", "archived", "archived", "done", "archived", "paused"]);
    // Another vault's folder of the same path is not it, nor is a folder that only starts alike.
    expect(shownStatus(project("Trips/Rome", "active", "w" as VaultId), all)).toBe("active");
    expect(shownStatus(project("Tripsy", "active"), all)).toBe("active");
    expect(filterProjects(all, "active").map((p) => p.folder)).toEqual(["Garden"]);
    expect(filterProjects(all, "archived").map((p) => p.folder)).toEqual(["Trips", "Trips/Rome", "Trips/Rome/Food", "Work/Hiring"]);
  });

  it("R-3.6.61: the project that closes one through its folder is the nearest closed outer one; none for a project closed by its own status", () => {
    const all = [project("Trips", "archived"), project("Trips/Rome", "done"), project("Trips/Rome/Food", "active"), project("Trips/Oslo", "paused"), project("Garden", "active")];
    const outer = all.map((p) => closedThrough(p, all)?.folder ?? null);
    expect(outer).toEqual([null, null, "Trips/Rome", "Trips", null]);
    expect(closedThrough(project("Trips/Oslo", "active", "w" as VaultId), all)).toBeNull();
  });

  it("R-3.6.60: the pickers offer active and paused projects only, whatever the filter", () => {
    const all = STATUSES.map((s) => project(s, s));
    rememberProjectFilter("archived");
    expect(pickableProjects(all).map((p) => p.status)).toEqual(["active", "paused"]);
  });

  it("R-3.6.60: the notes tree hides the folders of the projects the filter leaves out, by vault", () => {
    const all = [project("A", "active"), project("B", "done"), project("C", "archived", "w" as VaultId)];
    expect([...hiddenProjectFolders(all, "active")]).toEqual(["v|B", "w|C"]);
    expect([...hiddenProjectFolders(all, "done")]).toEqual(["v|A", "w|C"]);
    expect([...hiddenProjectFolders(all, "all")]).toEqual([]);
  });

  it("R-3.6.60: every project is in exactly one of Active, Done and Archived, and in All (property)", () => {
    fc.assert(
      fc.property(fc.constantFrom(...STATUSES), (status) => {
        expect((["active", "done", "archived"] as const).filter((f) => inFilter(status, f))).toHaveLength(1);
        expect(inFilter(status, "all")).toBe(true);
      }),
    );
  });
});

describe("R-3.6.60: the filter's choice is remembered on the device", () => {
  it("R-3.6.60: is Active by default, and keeps a choice", () => {
    expect(rememberedProjectFilter()).toBe("active");
    rememberProjectFilter("done");
    expect(rememberedProjectFilter()).toBe("done");
    expect(window.localStorage.getItem("projectFilter")).toBe("done");
    rememberProjectFilter("active");
    expect(window.localStorage.getItem("projectFilter")).toBeNull();
    window.localStorage.setItem("projectFilter", "bogus");
    expect(rememberedProjectFilter()).toBe("active");
  });

  it("R-3.6.60: storage that refuses means Active, and the filters on screen still follow a choice", () => {
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
      throw new Error("denied");
    });
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("denied");
    });
    vi.spyOn(Storage.prototype, "removeItem").mockImplementation(() => {
      throw new Error("denied");
    });
    expect(rememberedProjectFilter()).toBe("active");
    const first = renderHook(() => useProjectFilter());
    const second = renderHook(() => useProjectFilter());
    expect(first.result.current[0]).toBe("active");
    act(() => {
      first.result.current[1]("archived");
    });
    expect(first.result.current[0]).toBe("archived");
    expect(second.result.current[0]).toBe("archived");
    act(() => {
      first.result.current[1]("active");
    });
    expect(second.result.current[0]).toBe("active");
    // Storage that works again takes the choice back from memory.
    vi.restoreAllMocks();
    rememberProjectFilter("done");
    expect(renderHook(() => useProjectFilter()).result.current[0]).toBe("done");
  });
});

describe("R-3.6.61: a project's menu", () => {
  it("R-3.6.61: offers Mark done and Archive when active or paused, Reopen and Archive when done, Unarchive when archived", () => {
    expect(projectActions("active")).toEqual(["markDone", "archive"]);
    expect(projectActions("paused")).toEqual(["markDone", "archive"]);
    expect(projectActions("done")).toEqual(["reopen", "archive"]);
    expect(projectActions("archived")).toEqual(["unarchive"]);
  });

  it("R-3.6.61: each action sets its status; reopening and unarchiving make the project active", () => {
    expect(actionStatus("markDone")).toBe("done");
    expect(actionStatus("archive")).toBe("archived");
    expect(actionStatus("reopen")).toBe("active");
    expect(actionStatus("unarchive")).toBe("active");
  });
});
