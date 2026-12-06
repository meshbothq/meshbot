import { useCallback, useEffect, useMemo, useState } from "react";
import {
  FileCode2,
  FolderOpen,
  Plus,
  RefreshCw,
  Search,
  Sparkles,
  Trash2,
} from "lucide-react";
import {
  api,
  type Overview,
  type SkillDetail,
  type SkillInfo,
} from "../../lib/api";
import { ask } from "../Dialogs";
import { Badge, btn, btnPrimary } from "../ui";

function sourceLabel(src: string): string {
  switch (src) {
    case "meshbot":
      return "MeshBot Custom";
    case "workspace":
      return "Workspace";
    case "global_claude":
      return "Global Claude";
    case "global_cursor":
      return "Global Cursor";
    case "global_agents":
      return "Global Agents";
    default:
      return src;
  }
}

function sourceTone(src: string): "green" | "amber" | "zinc" | "red" {
  switch (src) {
    case "meshbot":
      return "green";
    case "workspace":
      return "amber";
    default:
      return "zinc";
  }
}

export default function SkillsPanel({ ov }: { ov: Overview }) {
  const workspaces = useMemo(() => {
    const seen = new Set<string>();
    const out: { label: string; path: string }[] = [];
    for (const r of ov.rooms ?? []) {
      const p = r.workspacePath?.trim();
      if (p && !seen.has(p)) {
        seen.add(p);
        out.push({ label: `${r.title || r.id} (${p})`, path: p });
      }
    }
    return out;
  }, [ov.rooms]);

  const [workspace, setWorkspace] = useState(workspaces[0]?.path ?? "");
  const [skills, setSkills] = useState<SkillInfo[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [detail, setDetail] = useState<SkillDetail | null>(null);
  const [search, setSearch] = useState("");
  const [sourceFilter, setSourceFilter] = useState<
    "all" | "meshbot" | "workspace" | "global"
  >("all");
  const [loading, setLoading] = useState(false);

  // Create / Edit custom skill state
  const [creating, setCreating] = useState(false);
  const [editing, setEditing] = useState(false);
  const [slug, setSlug] = useState("");
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [triggersText, setTriggersText] = useState("");
  const [body, setBody] = useState("");
  const [saving, setSaving] = useState(false);
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);

  const loadSkills = useCallback(async () => {
    setLoading(true);
    try {
      const list = await api.listSkills(workspace || undefined);
      setSkills(list);
      if (list.length > 0 && !selectedId && !creating) {
        setSelectedId(list[0].id);
      }
    } catch (e) {
      setMsg({ ok: false, text: String(e) });
    } finally {
      setLoading(false);
    }
  }, [workspace, selectedId, creating]);

  useEffect(() => {
    loadSkills();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [workspace]);

  useEffect(() => {
    if (!selectedId || creating) {
      setDetail(null);
      return;
    }
    api
      .getSkill(selectedId, workspace || undefined)
      .then((d) => {
        setDetail(d);
        setEditing(false);
      })
      .catch(() => setDetail(null));
  }, [selectedId, workspace, creating]);

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return skills.filter((s) => {
      if (sourceFilter === "meshbot" && s.source !== "meshbot") return false;
      if (sourceFilter === "workspace" && s.source !== "workspace") return false;
      if (sourceFilter === "global" && !s.source.startsWith("global_"))
        return false;
      if (!q) return true;
      return (
        s.slug.toLowerCase().includes(q) ||
        s.name.toLowerCase().includes(q) ||
        s.description.toLowerCase().includes(q) ||
        (s.repoHint ?? "").toLowerCase().includes(q)
      );
    });
  }, [skills, search, sourceFilter]);

  const startNew = () => {
    setCreating(true);
    setEditing(false);
    setSelectedId(null);
    setDetail(null);
    setSlug("");
    setName("");
    setDescription("");
    setTriggersText("");
    setBody("# Instructions\n\nDescribe when and how the Bot should apply this skill.\n");
    setMsg(null);
  };

  const startEdit = (d: SkillDetail) => {
    setCreating(false);
    setEditing(true);
    setSlug(d.info.slug);
    setName(d.info.name);
    setDescription(d.info.description);
    setTriggersText((d.info.triggers ?? []).join(", "));
    setBody(d.body);
    setMsg(null);
  };

  const handleSave = async () => {
    const cleanSlug = (slug || name)
      .trim()
      .toLowerCase()
      .replace(/[^a-z0-9_-]+/g, "-")
      .replace(/^-+|-+$/g, "");
    if (!cleanSlug || !name.trim() || !body.trim()) {
      setMsg({ ok: false, text: "Slug, name, and instructions body are required." });
      return;
    }
    setSaving(true);
    setMsg(null);
    try {
      const triggers = triggersText
        .split(",")
        .map((t) => t.trim())
        .filter(Boolean);
      const saved = await api.saveSkill({
        slug: cleanSlug,
        name: name.trim(),
        description: description.trim(),
        body,
        triggers,
      });
      setCreating(false);
      setEditing(false);
      setSelectedId(saved.info.id);
      setDetail(saved);
      setMsg({ ok: true, text: `Saved ~/.meshbot/skills/${saved.info.slug}/SKILL.md` });
      await loadSkills();
    } catch (e) {
      setMsg({ ok: false, text: String(e) });
    } finally {
      setSaving(false);
    }
  };

  const handleDelete = async (s: SkillInfo) => {
    if (!s.editable) return;
    const ok = await ask({
      title: `Delete custom skill "${s.name}"?`,
      message: `This removes ~/.meshbot/skills/${s.slug}/SKILL.md from disk.`,
      confirm: "Delete skill",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.deleteSkill(s.slug);
      setSelectedId(null);
      setDetail(null);
      setMsg({ ok: true, text: `Deleted skill '${s.slug}'.` });
      await loadSkills();
    } catch (e) {
      setMsg({ ok: false, text: String(e) });
    }
  };

  return (
    <div data-testid="settings-skills-panel" className="space-y-3 text-xs">
      <div className="flex flex-wrap items-center gap-2">
        <div className="min-w-0 flex-1">
          <h3 className="flex items-center gap-1.5 font-display text-sm font-semibold text-white">
            <Sparkles size={14} className="text-sky-400" />
            Skills Registry
          </h3>
          <p className="mt-0.5 text-[11px] text-zinc-400">
            Discovers <code className="text-zinc-300">SKILL.md</code> from{" "}
            <code className="text-zinc-300">~/.meshbot/skills/</code>, room workspaces (
            <code className="text-zinc-300">.cursor</code>,{" "}
            <code className="text-zinc-300">.claude</code>,{" "}
            <code className="text-zinc-300">.agents</code>), and global agent folders.
          </p>
        </div>
        <button
          type="button"
          data-testid="new-skill-btn"
          onClick={startNew}
          className={btnPrimary}
        >
          <Plus size={12} /> New Skill
        </button>
      </div>

      {/* Filters */}
      <div className="flex flex-wrap items-center gap-2">
        <div className="relative min-w-[180px] flex-1">
          <Search
            size={12}
            className="pointer-events-none absolute left-2.5 top-2 text-zinc-500"
          />
          <input
            data-testid="skills-search-input"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="Filter skills by name, slug, repo…"
            className="w-full select-text rounded-md border border-white/10 bg-black/40 py-1.5 pl-7 pr-2.5 text-xs text-zinc-100 outline-none focus:border-white/25"
          />
        </div>
        <select
          value={workspace}
          onChange={(e) => setWorkspace(e.target.value)}
          className="max-w-[230px] rounded-md border border-white/10 bg-black/40 px-2 py-1.5 text-xs text-zinc-200 outline-none"
          title="Workspace to scan for repo skills"
        >
          <option value="">Global only (no workspace)</option>
          {workspaces.map((w) => (
            <option key={w.path} value={w.path}>
              {w.label}
            </option>
          ))}
        </select>
        <button
          type="button"
          onClick={loadSkills}
          className={btn}
          title="Rescan skill directories"
        >
          <RefreshCw size={12} className={loading ? "animate-spin" : ""} />
        </button>
      </div>

      <div className="flex flex-wrap gap-1">
        {(
          [
            ["all", `All (${skills.length})`],
            ["meshbot", `Custom (${skills.filter((s) => s.source === "meshbot").length})`],
            ["workspace", `Workspace (${skills.filter((s) => s.source === "workspace").length})`],
            ["global", `Global (${skills.filter((s) => s.source.startsWith("global_")).length})`],
          ] as const
        ).map(([k, lbl]) => (
          <button
            key={k}
            type="button"
            onClick={() => setSourceFilter(k)}
            className={`rounded-full border px-2.5 py-0.5 text-[11px] transition ${
              sourceFilter === k
                ? "border-sky-500/40 bg-sky-500/15 text-sky-200"
                : "border-white/10 bg-black/25 text-zinc-400 hover:text-zinc-200"
            }`}
          >
            {lbl}
          </button>
        ))}
      </div>

      {msg && (
        <div
          className={`rounded-md border px-3 py-1.5 text-[11px] ${
            msg.ok
              ? "border-emerald-500/30 bg-emerald-950/40 text-emerald-200"
              : "border-red-500/30 bg-red-950/40 text-red-200"
          }`}
        >
          {msg.text}
        </div>
      )}

      {/* Master-Detail Split */}
      <div className="grid grid-cols-1 gap-3 md:grid-cols-12">
        <div className="max-h-[340px] divide-y divide-white/5 overflow-y-auto rounded-lg border border-white/10 bg-black/25 md:col-span-5">
          {filtered.length === 0 ? (
            <div className="p-4 text-center text-[11px] text-zinc-500">
              {loading ? "Scanning skill folders…" : "No matching skills found."}
            </div>
          ) : (
            filtered.map((s) => {
              const active = !creating && selectedId === s.id;
              return (
                <button
                  key={s.id}
                  type="button"
                  data-testid={`skill-row-${s.slug}`}
                  onClick={() => {
                    setCreating(false);
                    setSelectedId(s.id);
                  }}
                  className={`block w-full px-3 py-2 text-left transition ${
                    active ? "bg-white/10" : "hover:bg-white/[0.04]"
                  }`}
                >
                  <div className="flex items-center gap-1.5">
                    <span className="truncate font-medium text-zinc-100">
                      {s.name}
                    </span>
                    <Badge tone={sourceTone(s.source)}>
                      {s.source === "meshbot" ? "custom" : s.source.replace("global_", "")}
                    </Badge>
                  </div>
                  <div className="mt-0.5 flex items-center gap-2 font-mono text-[10px] text-zinc-500">
                    <span className="truncate">{s.slug}</span>
                    {s.repoHint && (
                      <span className="truncate text-amber-300/70">
                        · {s.repoHint}
                      </span>
                    )}
                  </div>
                </button>
              );
            })
          )}
        </div>

        <div className="min-h-[340px] rounded-lg border border-white/10 bg-black/25 p-3 md:col-span-7">
          {creating || editing ? (
            <div className="space-y-2.5">
              <div className="flex items-center justify-between">
                <span className="font-display text-xs font-semibold text-white">
                  {creating ? "Create Custom MeshBot Skill" : `Edit Skill: ${slug}`}
                </span>
                <button
                  type="button"
                  className={btn}
                  onClick={() => {
                    setCreating(false);
                    setEditing(false);
                  }}
                >
                  Cancel
                </button>
              </div>
              <div className="grid grid-cols-2 gap-2">
                <div>
                  <label className="mb-1 block text-[10.5px] text-zinc-400">
                    Name
                  </label>
                  <input
                    data-testid="skill-name-input"
                    value={name}
                    onChange={(e) => {
                      setName(e.target.value);
                      if (creating && !slug) {
                        // keep slug reactive only while blank
                      }
                    }}
                    placeholder="Apito Go Style"
                    className="w-full select-text rounded border border-white/10 bg-black/40 px-2 py-1 text-xs text-zinc-100 outline-none"
                  />
                </div>
                <div>
                  <label className="mb-1 block text-[10.5px] text-zinc-400">
                    Slug (folder name)
                  </label>
                  <input
                    data-testid="skill-slug-input"
                    value={slug}
                    disabled={!creating}
                    onChange={(e) => setSlug(e.target.value)}
                    placeholder="apito-go-style"
                    className="w-full select-text rounded border border-white/10 bg-black/40 px-2 py-1 font-mono text-xs text-zinc-100 outline-none disabled:opacity-60"
                  />
                </div>
              </div>
              <div>
                <label className="mb-1 block text-[10.5px] text-zinc-400">
                  Description (used for Auto matching)
                </label>
                <input
                  data-testid="skill-desc-input"
                  value={description}
                  onChange={(e) => setDescription(e.target.value)}
                  placeholder="Use when writing or reviewing Go tests in apito/engine"
                  className="w-full select-text rounded border border-white/10 bg-black/40 px-2 py-1 text-xs text-zinc-100 outline-none"
                />
              </div>
              <div>
                <label className="mb-1 block text-[10.5px] text-zinc-400">
                  Triggers (comma-separated keywords, optional)
                </label>
                <input
                  data-testid="skill-triggers-input"
                  value={triggersText}
                  onChange={(e) => setTriggersText(e.target.value)}
                  placeholder="AccessPolicyEnforce, local_schema_staging"
                  className="w-full select-text rounded border border-white/10 bg-black/40 px-2 py-1 font-mono text-xs text-zinc-100 outline-none"
                />
              </div>
              <div>
                <label className="mb-1 block text-[10.5px] text-zinc-400">
                  SKILL.md Body
                </label>
                <textarea
                  data-testid="skill-body-input"
                  value={body}
                  onChange={(e) => setBody(e.target.value)}
                  rows={8}
                  className="w-full select-text rounded border border-white/10 bg-black/40 p-2 font-mono text-[11px] leading-relaxed text-zinc-100 outline-none"
                />
              </div>
              <div className="flex justify-end">
                <button
                  type="button"
                  data-testid="save-skill-btn"
                  disabled={saving}
                  onClick={handleSave}
                  className={btnPrimary}
                >
                  {saving ? "Saving…" : "Save Skill"}
                </button>
              </div>
            </div>
          ) : detail ? (
            <div className="flex h-full flex-col space-y-2.5">
              <div className="flex flex-wrap items-start gap-2 border-b border-white/10 pb-2">
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <FileCode2 size={14} className="text-sky-400" />
                    <span className="font-display text-sm font-semibold text-white">
                      {detail.info.name}
                    </span>
                    <Badge tone={sourceTone(detail.info.source)}>
                      {sourceLabel(detail.info.source)}
                    </Badge>
                  </div>
                  <div className="mt-1 flex items-center gap-1.5 font-mono text-[10px] text-zinc-500">
                    <FolderOpen size={10} />
                    <span className="truncate">{detail.info.path}</span>
                  </div>
                </div>
                {detail.info.editable && (
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      data-testid="edit-skill-btn"
                      className={btn}
                      onClick={() => startEdit(detail)}
                    >
                      Edit
                    </button>
                    <button
                      type="button"
                      data-testid="delete-skill-btn"
                      onClick={() => handleDelete(detail.info)}
                      className="inline-flex items-center gap-1 rounded-md border border-red-500/30 bg-red-500/10 px-2 py-1 text-[11px] text-red-200 hover:bg-red-500/20"
                    >
                      <Trash2 size={11} /> Delete
                    </button>
                  </div>
                )}
              </div>

              {detail.info.description && (
                <p className="text-[11.5px] leading-relaxed text-zinc-300">
                  {detail.info.description}
                </p>
              )}

              {detail.info.triggers.length > 0 && (
                <div className="flex flex-wrap gap-1">
                  {detail.info.triggers.map((t) => (
                    <span
                      key={t}
                      className="rounded border border-white/10 bg-white/5 px-1.5 py-0.5 font-mono text-[10px] text-zinc-300"
                    >
                      {t}
                    </span>
                  ))}
                </div>
              )}

              <pre className="max-h-[210px] flex-1 select-text overflow-auto whitespace-pre-wrap rounded border border-white/10 bg-black/45 p-2.5 font-mono text-[10.5px] leading-relaxed text-zinc-300">
                {detail.body}
              </pre>
            </div>
          ) : (
            <div className="flex h-full items-center justify-center text-[11px] text-zinc-500">
              Select a skill to inspect its instructions, or click + New Skill to create one.
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
