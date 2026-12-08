import { useEffect, useState } from "react";
import { Brain, ChevronDown, ChevronRight, Wrench } from "lucide-react";
import { agentMeta, type TicketStreamState } from "../lib/api";
import Markdown from "./Markdown";
import { Avatar, BotWorkIndicator, TypingDots, type BotWorkStage } from "./ui";

function formatElapsed(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const m = Math.floor(s / 60);
  const rem = s % 60;
  return m > 0 ? `${m}m ${rem.toString().padStart(2, "0")}s` : `${s}s`;
}

export default function StreamingMessageCard({
  stream,
  ticketId,
  agent,
  stage,
  fromAgent,
  onCancel,
}: {
  stream?: TicketStreamState;
  ticketId: string;
  agent: string;
  stage: BotWorkStage;
  fromAgent?: string;
  onCancel?: () => void;
}) {
  return (
    <StreamingCardInner
      stream={stream}
      ticketId={ticketId}
      agent={agent}
      stage={stage}
      fromAgent={fromAgent}
      onCancel={onCancel}
    />
  );
}

function StreamingCardInner({
  stream,
  ticketId,
  agent,
  stage,
  fromAgent,
  onCancel,
}: {
  stream?: TicketStreamState;
  ticketId: string;
  agent: string;
  stage: BotWorkStage;
  fromAgent?: string;
  onCancel?: () => void;
}) {
  const [thinkingOpen, setThinkingOpen] = useState(true);
  const [startedAt] = useState(() => Date.now());
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, []);

  const thinking = stream?.thinking ?? "";
  const tools = stream?.tools ?? [];
  const text = stream?.text ?? "";
  const lastStatus = stream?.lastStatus ?? "";
  const hasThinking = thinking.trim().length > 0;
  const hasTools = tools.length > 0;
  const hasText = text.trim().length > 0;
  const latestTool = tools[tools.length - 1];
  const elapsedMs = now - startedAt;

  const resolvedAgent = stream?.agent || agent;
  const meta = agentMeta(resolvedAgent);
  const phaseLabel = hasText
    ? "Streaming response"
    : latestTool
      ? latestTool
      : hasThinking
        ? "Thinking"
        : lastStatus || "Working";

  return (
    <div
      data-testid={`stream-card-${ticketId}`}
      className="flex gap-3 rounded-xl border border-white/10 bg-[#14171f]/80 px-4 py-3"
    >
      <Avatar id={resolvedAgent} size={28} />
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-2 text-xs">
          <span className="font-display font-semibold text-zinc-100">
            {meta.name}
          </span>
          {fromAgent && (
            <span className="text-[11px] text-zinc-500">
              replying to @{fromAgent}
            </span>
          )}
          <span className="inline-flex items-center gap-1.5 rounded-full border border-emerald-500/25 bg-emerald-500/10 px-2 py-0.5 text-[10.5px] text-emerald-300">
            <BotWorkIndicator stage={stage} />
            <span className="max-w-[340px] truncate">{phaseLabel}</span>
            <TypingDots className="text-emerald-300" />
          </span>
          <span className="font-mono text-[10px] text-zinc-500">
            {formatElapsed(elapsedMs)} · {ticketId}
          </span>
          {onCancel && (
            <button
              type="button"
              onClick={onCancel}
              className="ml-auto rounded border border-amber-400/30 px-1.5 py-0.5 text-[10px] text-amber-200 hover:bg-amber-400/10"
            >
              Cancel
            </button>
          )}
        </div>

        {(hasThinking || hasTools) && (
          <div className="mt-2 rounded-lg border border-white/8 bg-black/30">
            <button
              type="button"
              onClick={() => setThinkingOpen((v) => !v)}
              className="flex w-full items-center gap-1.5 px-2.5 py-1.5 text-left text-[11px] text-zinc-400 hover:text-zinc-200"
            >
              {thinkingOpen ? <ChevronDown size={11} /> : <ChevronRight size={11} />}
              <Brain size={11} className="text-sky-400" />
              <span>
                {hasThinking ? "Thinking" : "Activity"}
                {hasTools ? ` · ${tools.length} tool step${tools.length === 1 ? "" : "s"}` : ""}
              </span>
              {latestTool && !thinkingOpen && (
                <span className="ml-auto truncate font-mono text-[10px] text-zinc-500">
                  {latestTool}
                </span>
              )}
            </button>
            {thinkingOpen && (
              <div className="space-y-1.5 border-t border-white/5 px-2.5 py-2">
                {hasTools && (
                  <div className="flex flex-wrap gap-1">
                    {tools.slice(-8).map((tool, i) => (
                      <span
                        key={`${tool}-${i}`}
                        className="inline-flex items-center gap-1 rounded border border-white/10 bg-white/[0.04] px-1.5 py-0.5 font-mono text-[10px] text-zinc-300"
                      >
                        <Wrench size={9} className="text-amber-300" />
                        <span className="max-w-[260px] truncate">{tool}</span>
                      </span>
                    ))}
                  </div>
                )}
                {hasThinking && (
                  <pre className="max-h-36 select-text overflow-y-auto whitespace-pre-wrap font-mono text-[11px] leading-relaxed text-zinc-400">
                    {thinking}
                  </pre>
                )}
              </div>
            )}
          </div>
        )}

        {hasText && (
          <div className="mt-2 text-[13px] leading-relaxed text-zinc-200">
            <Markdown text={text} />
            <span className="ml-0.5 inline-block h-3.5 w-1.5 animate-pulse bg-emerald-400/80 align-middle" />
          </div>
        )}
      </div>
    </div>
  );
}
