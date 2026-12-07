import { useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  ExternalLink,
  FileDiff,
  Wrench,
} from "lucide-react";
import type { ActivitySummary, FileChangeSummary } from "../lib/api";

function fileExtTag(path: string): { label: string; cls: string } {
  const base = path.split("/").pop() ?? path;
  const ext = base.includes(".") ? base.split(".").pop()!.toLowerCase() : "";
  switch (ext) {
    case "ts":
    case "tsx":
      return { label: ext.toUpperCase(), cls: "text-sky-300 border-sky-500/30 bg-sky-500/10" };
    case "js":
    case "jsx":
      return { label: ext.toUpperCase(), cls: "text-amber-300 border-amber-500/30 bg-amber-500/10" };
    case "rs":
      return { label: "RS", cls: "text-orange-300 border-orange-500/30 bg-orange-500/10" };
    case "go":
      return { label: "GO", cls: "text-cyan-300 border-cyan-500/30 bg-cyan-500/10" };
    case "py":
      return { label: "PY", cls: "text-emerald-300 border-emerald-500/30 bg-emerald-500/10" };
    case "md":
      return { label: "MD", cls: "text-zinc-300 border-white/15 bg-white/5" };
    case "json":
    case "yaml":
    case "yml":
    case "toml":
      return { label: ext.toUpperCase(), cls: "text-violet-300 border-violet-500/30 bg-violet-500/10" };
    default:
      return {
        label: (ext || "FILE").slice(0, 4).toUpperCase(),
        cls: "text-zinc-300 border-white/15 bg-white/5",
      };
  }
}

export function formatActivityLabel(act?: ActivitySummary | null): string | null {
  if (!act) return null;
  const parts: string[] = [];
  if (act.reads > 0) parts.push(`${act.reads} read${act.reads === 1 ? "" : "s"}`);
  if (act.searches > 0) parts.push(`${act.searches} search${act.searches === 1 ? "" : "es"}`);
  if (act.edits > 0) parts.push(`${act.edits} edit${act.edits === 1 ? "" : "s"}`);
  if (act.commands > 0) parts.push(`${act.commands} command${act.commands === 1 ? "" : "s"}`);
  if (act.other > 0 && parts.length === 0) {
    parts.push(`${act.other} tool${act.other === 1 ? "" : "s"}`);
  }
  return parts.length > 0 ? parts.join(", ") : null;
}

export default function MessageFileChanges({
  fileChanges,
  activity,
  onOpenFileChange,
}: {
  fileChanges?: FileChangeSummary[];
  activity?: ActivitySummary;
  onOpenFileChange?: (target: { worktree?: string; path: string }) => void;
}) {
  const [activityOpen, setActivityOpen] = useState(false);
  const [expanded, setExpanded] = useState(true);

  const changes = fileChanges ?? [];
  const actLabel = formatActivityLabel(activity);

  if (changes.length === 0 && !actLabel) {
    return null;
  }

  const totalAdd = changes.reduce((s, c) => s + (c.additions || 0), 0);
  const totalDel = changes.reduce((s, c) => s + (c.deletions || 0), 0);

  return (
    <div className="mt-2.5 space-y-2">
      {actLabel && (
        <div className="text-[11px] text-zinc-400">
          <button
            type="button"
            onClick={() => setActivityOpen((v) => !v)}
            className="inline-flex items-center gap-1.5 rounded-md border border-white/8 bg-white/[0.03] px-2 py-0.5 text-zinc-400 hover:border-white/15 hover:text-zinc-200"
          >
            <Wrench size={10} className="text-zinc-400" />
            <span>Explored &amp; ran {actLabel}</span>
            {activity?.items && activity.items.length > 0 && (
              activityOpen ? <ChevronDown size={10} /> : <ChevronRight size={10} />
            )}
          </button>
          {activityOpen && activity?.items && activity.items.length > 0 && (
            <div className="mt-1.5 flex flex-wrap gap-1">
              {activity.items.map((item, idx) => (
                <span
                  key={`${item}-${idx}`}
                  className="rounded border border-white/8 bg-black/30 px-1.5 py-0.5 font-mono text-[10px] text-zinc-400"
                >
                  {item}
                </span>
              ))}
            </div>
          )}
        </div>
      )}

      {changes.length > 0 && (
        <div
          data-testid="message-file-changes"
          className="space-y-1.5"
        >
          <div className="flex items-center gap-2 text-[11px] text-zinc-400">
            <button
              type="button"
              onClick={() => setExpanded((v) => !v)}
              className="inline-flex items-center gap-1 font-medium text-zinc-300 hover:text-white"
            >
              {expanded ? <ChevronDown size={11} /> : <ChevronRight size={11} />}
              <FileDiff size={11} className="text-amber-300" />
              <span>
                Changed {changes.length} file{changes.length === 1 ? "" : "s"}
              </span>
              <span className="font-mono text-[10.5px] text-emerald-400">
                +{totalAdd}
              </span>
              {totalDel > 0 && (
                <span className="font-mono text-[10.5px] text-red-400">
                  -{totalDel}
                </span>
              )}
            </button>
            {onOpenFileChange && (
              <button
                type="button"
                onClick={() =>
                  onOpenFileChange({
                    worktree: changes[0].worktree || changes[0].repo,
                    path: changes[0].path,
                  })
                }
                className="ml-auto inline-flex items-center gap-1 rounded border border-white/10 bg-white/[0.03] px-2 py-0.5 text-[10.5px] text-zinc-300 hover:bg-white/10 hover:text-white"
              >
                Open Changes <ExternalLink size={9} />
              </button>
            )}
          </div>

          {expanded && (
            <div className="space-y-1.5">
              {changes.map((fc) => {
                const ext = fileExtTag(fc.path);
                const filename = fc.path.split("/").pop() ?? fc.path;
                const dir = fc.path.includes("/")
                  ? fc.path.slice(0, fc.path.lastIndexOf("/"))
                  : "";
                return (
                  <button
                    key={`${fc.worktree ?? fc.repo ?? ""}:${fc.path}`}
                    type="button"
                    data-testid={`chat-file-card-${fc.path}`}
                    onClick={() =>
                      onOpenFileChange?.({
                        worktree: fc.worktree || fc.repo,
                        path: fc.path,
                      })
                    }
                    className="block w-full overflow-hidden rounded-lg border border-white/10 bg-[#12141a] text-left transition hover:border-sky-500/40 hover:bg-[#161922]"
                  >
                    <div className="flex items-center gap-2 border-b border-white/5 bg-black/25 px-2.5 py-1.5 text-[11px]">
                      <span
                        className={`rounded border px-1 py-0.5 font-mono text-[9px] font-semibold ${ext.cls}`}
                      >
                        {ext.label}
                      </span>
                      <span className="truncate font-mono font-medium text-zinc-100">
                        {filename}
                      </span>
                      {dir && (
                        <span className="hidden truncate font-mono text-[10px] text-zinc-500 sm:inline">
                          {dir}
                        </span>
                      )}
                      <span className="ml-auto flex shrink-0 items-center gap-1.5 font-mono text-[10.5px]">
                        {fc.additions > 0 && (
                          <span className="text-emerald-400">+{fc.additions}</span>
                        )}
                        {fc.deletions > 0 && (
                          <span className="text-red-400">-{fc.deletions}</span>
                        )}
                        {fc.status === "A" && (
                          <span className="rounded bg-emerald-500/15 px-1 text-[9.5px] text-emerald-300">
                            New
                          </span>
                        )}
                        {fc.status === "D" && (
                          <span className="rounded bg-red-500/15 px-1 text-[9.5px] text-red-300">
                            Del
                          </span>
                        )}
                        <ExternalLink size={10} className="text-zinc-500" />
                      </span>
                    </div>

                    {fc.preview && fc.preview.length > 0 && (
                      <div className="divide-y divide-white/[0.03] font-mono text-[10.5px] leading-5">
                        {fc.preview.slice(0, 4).map((ln, idx) => (
                          <div
                            key={idx}
                            className={`flex gap-2 px-2.5 ${
                              ln.kind === "add"
                                ? "bg-emerald-500/[0.08] text-emerald-200/90"
                                : ln.kind === "del"
                                  ? "bg-red-500/[0.08] text-red-200/90"
                                  : "text-zinc-400"
                            }`}
                          >
                            <span className="w-7 shrink-0 select-none text-right text-zinc-600">
                              {ln.lineNo}
                            </span>
                            <span className="w-3 shrink-0 select-none">
                              {ln.kind === "add" ? "+" : ln.kind === "del" ? "-" : " "}
                            </span>
                            <span className="min-w-0 flex-1 truncate">
                              {ln.text}
                            </span>
                          </div>
                        ))}
                      </div>
                    )}
                  </button>
                );
              })}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
