import { useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  ExternalLink,
  FileText,
  Play,
  Shield,
} from "lucide-react";
import { api, type PlanTodo, type ThreadPlan } from "../lib/api";
import PlanTodoList from "./PlanTodoList";
import { Badge } from "./ui";

export interface ParsedPlanDispatch {
  approved: boolean;
  title: string;
  planId: string;
  filePath: string;
  fallbackTodos: PlanTodo[];
}

export function parsePlanDispatchMessage(
  text: string,
): ParsedPlanDispatch | null {
  const m = text.match(
    /^\[(APPROVED PLAN EXECUTION|PLAN REVIEW ONLY)\]\s+Execute plan "([^"]+)"\s+\(planId=([^,\s)]+)(?:,\s*file=([^)]+))?\)/,
  );
  if (!m) return null;

  const fallbackTodos: PlanTodo[] = [];
  const todosMatch = text.match(/\nTodos:\n([\s\S]*?)(?:\n\nUpdate todo progress|\n\nExecution instructions|$)/);
  if (todosMatch) {
    for (const line of todosMatch[1].split("\n")) {
      const tm = line.match(/^- \[(x| )\] \(([^)]+)\) (.+)$/);
      if (tm) {
        fallbackTodos.push({
          id: tm[2],
          content: tm[3].trim(),
          status: tm[1] === "x" ? "completed" : "pending",
        });
      }
    }
  }

  return {
    approved: m[1] === "APPROVED PLAN EXECUTION",
    title: m[2],
    planId: m[3],
    filePath: m[4] ?? "",
    fallbackTodos,
  };
}

export default function PlanExecutionCard({
  dispatch,
  livePlan,
  rawText,
  onPlanUpdated,
  onOpenPlan,
}: {
  dispatch: ParsedPlanDispatch;
  livePlan?: ThreadPlan;
  rawText: string;
  onPlanUpdated?: () => void;
  onOpenPlan?: (planId: string) => void;
}) {
  const [showRaw, setShowRaw] = useState(false);

  const title = livePlan?.title || dispatch.title;
  const todos = livePlan?.todos ?? dispatch.fallbackTodos;
  const status = livePlan?.status ?? "executing";
  const doneCount = todos.filter((t) => t.status === "completed").length;

  const statusTone =
    status === "completed"
      ? "green"
      : status === "failed"
        ? "red"
        : status === "executing" || status === "needs_clarification"
          ? "amber"
          : "zinc";

  const handleToggleTodo = livePlan
    ? async (todo: PlanTodo) => {
        const nextStatus: PlanTodo["status"] =
          todo.status === "completed" ? "pending" : "completed";
        await api.updateThreadPlan(livePlan.id, {
          todoStatus: [{ id: todo.id, status: nextStatus }],
        });
        onPlanUpdated?.();
      }
    : undefined;

  return (
    <div
      data-testid={`plan-exec-card-${dispatch.planId}`}
      className="mt-1.5 overflow-hidden rounded-xl border border-white/10 bg-[#14151a]"
    >
      {/* Card Header */}
      <div className="flex flex-wrap items-center gap-2 border-b border-white/10 bg-black/30 px-3 py-2 text-xs">
        <span
          className={`flex h-6 w-6 shrink-0 items-center justify-center rounded-md ${
            dispatch.approved
              ? "bg-emerald-500/15 text-emerald-300"
              : "bg-sky-500/15 text-sky-300"
          }`}
        >
          {dispatch.approved ? <Play size={12} /> : <Shield size={12} />}
        </span>
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-1.5">
            <span className="truncate font-display text-[13px] font-semibold text-zinc-100">
              {title}
            </span>
            <Badge tone={statusTone}>{status}</Badge>
            {todos.length > 0 && (
              <span className="rounded bg-white/10 px-1.5 py-0.5 font-mono text-[10px] text-zinc-300">
                {doneCount}/{todos.length}
              </span>
            )}
            <Badge tone={dispatch.approved ? "amber" : "zinc"}>
              {dispatch.approved ? "Approved Run" : "Review Only"}
            </Badge>
          </div>
          {livePlan?.overview && (
            <div className="mt-0.5 line-clamp-1 text-[11px] text-zinc-400">
              {livePlan.overview}
            </div>
          )}
        </div>
        {onOpenPlan && (
          <button
            type="button"
            data-testid={`open-plan-card-${dispatch.planId}`}
            onClick={() => onOpenPlan(dispatch.planId)}
            className="inline-flex items-center gap-1 rounded-md border border-white/10 bg-white/[0.04] px-2 py-1 text-[11px] text-zinc-300 hover:bg-white/10 hover:text-white"
          >
            <FileText size={11} /> Plans <ExternalLink size={10} />
          </button>
        )}
      </div>

      {/* Live Synced Todos Body */}
      {todos.length > 0 && (
        <div className="p-2.5">
          <PlanTodoList
            todos={todos}
            onToggleTodo={handleToggleTodo}
            compact
            hideHeader
            testIdPrefix={`chat-plan-todo-${dispatch.planId}`}
          />
        </div>
      )}

      {/* Collapsible Raw Prompt Disclosure */}
      <div className="border-t border-white/5 px-3 py-1.5">
        <button
          type="button"
          onClick={() => setShowRaw((v) => !v)}
          className="inline-flex items-center gap-1 text-[10.5px] text-zinc-500 hover:text-zinc-300"
        >
          {showRaw ? <ChevronDown size={11} /> : <ChevronRight size={11} />}
          {showRaw ? "Hide execution prompt" : "View execution prompt"}
        </button>
        {showRaw && (
          <pre className="mt-2 max-h-60 select-text overflow-auto whitespace-pre-wrap rounded-md border border-white/10 bg-black/50 p-2.5 font-mono text-[10.5px] leading-relaxed text-zinc-400">
            {rawText}
          </pre>
        )}
      </div>
    </div>
  );
}
