import { CheckCircle2, Circle, ListChecks } from "lucide-react";
import type { PlanTodo } from "../lib/api";
import { Badge } from "./ui";

export default function PlanTodoList({
  todos,
  onToggleTodo,
  compact = false,
  hideHeader = false,
  testIdPrefix = "plan-todo",
}: {
  todos: PlanTodo[];
  onToggleTodo?: (todo: PlanTodo) => void;
  compact?: boolean;
  hideHeader?: boolean;
  testIdPrefix?: string;
}) {
  const doneCount = todos.filter((t) => t.status === "completed").length;

  return (
    <div>
      {!hideHeader && (
        <div className="mb-2 flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wide text-zinc-400">
          <ListChecks size={12} className="text-sky-400" />
          Todos ({doneCount}/{todos.length})
        </div>
      )}
      <div className="divide-y divide-white/5 rounded-md border border-white/10 bg-black/25">
        {todos.map((td) => {
          const done = td.status === "completed";
          const active = td.status === "in_progress";
          return (
            <button
              key={td.id}
              type="button"
              data-testid={`${testIdPrefix}-${td.id}`}
              disabled={!onToggleTodo}
              onClick={() => onToggleTodo?.(td)}
              className={`flex w-full items-center gap-2 text-left transition ${
                compact ? "px-2.5 py-1 text-[11.5px]" : "px-2.5 py-1.5 text-xs"
              } ${onToggleTodo ? "hover:bg-white/[0.04]" : "cursor-default"}`}
            >
              {done ? (
                <CheckCircle2
                  size={compact ? 12 : 13}
                  className="shrink-0 text-emerald-400"
                />
              ) : active ? (
                <Circle
                  size={compact ? 12 : 13}
                  className="shrink-0 text-amber-400"
                />
              ) : (
                <Circle
                  size={compact ? 12 : 13}
                  className="shrink-0 text-zinc-500"
                />
              )}
              <span
                className={`flex-1 ${
                  done ? "text-zinc-500 line-through" : "text-zinc-200"
                }`}
              >
                {td.content}
              </span>
              {td.status !== "pending" && (
                <Badge tone={done ? "green" : active ? "amber" : "red"}>
                  {td.status}
                </Badge>
              )}
            </button>
          );
        })}
      </div>
    </div>
  );
}
