// SPDX-License-Identifier: AGPL-3.0-or-later
// A title edit's project (R-3.7.15; docs/proposals/open-vaults-and-unknown-projects.md): a new
// `#Name` typed into a task's title is read as capture reads it, and one naming no project asks
// "Create project “Name”?" before anything is saved, as every route that would give a task a
// project does (docs/decisions/2026-12-26-a-task-is-never-given-a-project-that-does-not-exist-silently.md).
import { useRef, useState, type ReactNode } from "react";
import { useCore } from "../../core/CoreProvider";
import type { Op, TaskRow, VaultId } from "../../core/types";
import { answerFields, CreateProjectDialog, type ProjectAnswer } from "../notes/ProjectFolder";
import { refOf } from "./useTaskActions";

/** What `titleOp` asks about, and who waits for the answer. */
interface Asking {
  readonly vault: VaultId;
  readonly name: string;
  readonly answer: (answer: ProjectAnswer | null) => void;
}

/**
 * The op that saves `title` as `row`'s new title (`edit_title`), asking first when its new `#Name`
 * names no project; null when the question was cancelled (nothing is saved, the edit stays
 * open). `question` is the dialog, to be rendered while it asks. A preview that fails rejects.
 */
export function useTitleProject(): { readonly titleOp: (row: TaskRow, title: string) => Promise<Op | null>; readonly question: ReactNode } {
  const core = useCore();
  const [asking, setAsking] = useState<Asking | null>(null);
  const settled = useRef<Asking | null>(null);
  const titleOp = async (row: TaskRow, title: string): Promise<Op | null> => {
    const task = refOf(row);
    const project = await core.titleProject(task, title);
    if (project === null || project.exists) return { kind: "edit_title", task, title };
    const answer = await new Promise<ProjectAnswer | null>((resolve) => {
      setAsking({ vault: row.vault, name: project.name, answer: resolve });
    });
    if (answer === null) return null;
    return { kind: "edit_title", task, title, ...answerFields(answer, project.name) };
  };
  const finish = (ask: Asking, answer: ProjectAnswer | null) => {
    // Answered once: a cancel after an answer (the dialog closing) changes nothing.
    if (settled.current === ask) return;
    settled.current = ask;
    setAsking(null);
    ask.answer(answer);
  };
  const question =
    asking === null ? null : (
      <CreateProjectDialog
        vault={asking.vault}
        name={asking.name}
        onAnswer={(answer) => {
          finish(asking, answer);
        }}
        onCancel={() => {
          finish(asking, null);
        }}
      />
    );
  return { titleOp, question };
}
