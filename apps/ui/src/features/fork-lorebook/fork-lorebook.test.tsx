import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { createMemoryHistory } from "@tanstack/react-router";
import { toast } from "@lettuceai/crisp";
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  ForkLorebookApplyRequest_Deserialize,
  ForkLorebookChangeView,
  ForkLorebookChatResetRequest,
  ForkLorebookPromoteRequest,
  ForkLorebookRevertRequest,
  LorebookEntriesMutateRequest,
  LorebookEntryDraftRequest,
  LorebookView_Serialize,
} from "@/api/generated/bindings";
import { createMockTransport, mockAppStatus, type MockCallHandlers } from "@/api/mock-transport";
import { App } from "@/app/bootstrap/App";
import { createAppRuntime } from "@/app/bootstrap/runtime";
import { createTestI18n } from "@/shared/testing/i18n";
import { defaultTemplates, fillTemplate, recentMessageIds } from "./data";
import { fixtureBook, fixtureEntry, fixtureJob, fixtureMemory, fixtureMessage, fixtureSettings, fixtureView } from "./fixtures";

vi.mock("@/api/window-controls", () => ({ createWindowController: vi.fn().mockResolvedValue(null) }));
vi.mock("@/api/haptics", () => ({ typingHaptic: vi.fn().mockResolvedValue(undefined) }));

afterEach(() => {
  toast.dismiss();
  cleanup();
  localStorage.clear();
});

const ok = <T,>(data: T) => ({ status: "ok" as const, data });

const messages = [
  fixtureMessage("u1", "user", "Who runs the Salt Anchor now?"),
  fixtureMessage("a1", "assistant", "Mara bought the tavern from old Bren last winter."),
  fixtureMessage("u2", "user", "And the cellar?"),
  fixtureMessage("a2", "assistant", "She sealed the cellar after the flood."),
];

function backend(drafts: Record<string, Parameters<typeof fixtureJob>[1]> = {}) {
  let world: LorebookView_Serialize = fixtureBook("world", "Harbour world", [
    fixtureEntry("e1", "Salt Anchor", "A tavern run by Bren.", ["salt anchor", "tavern"]),
    fixtureEntry("e2", "Lighthouse", "Abandoned lighthouse on the cape.", ["lighthouse"]),
  ]);
  const terms = fixtureBook("terms", "Terminology", [fixtureEntry("t1", "Knot", "Unit of speed.", ["knot"])]);
  const draftRequests: LorebookEntryDraftRequest[] = [];
  const writes: LorebookEntriesMutateRequest[] = [];
  const applies: ForkLorebookApplyRequest_Deserialize[] = [];
  const reverts: ForkLorebookRevertRequest[] = [];
  const history: ForkLorebookChangeView[] = [];
  const resets: ForkLorebookChatResetRequest[] = [];
  const promotes: ForkLorebookPromoteRequest[] = [];
  /** What this chat changed in "world" (the chat view lays it over the book). */
  const overlay: { changed: string[]; deleted: string[] } = { changed: [], deleted: [] };
  const chatView = (id: string) => {
    const book = id === "terms" ? terms : world;
    if (id === "terms") return { book, changed: [], added: [], deleted: [] };
    return {
      book: { ...book, entries: book.entries.filter((entry) => !overlay.deleted.includes(entry.id)) },
      changed: overlay.changed,
      added: [],
      deleted: book.entries.filter((entry) => overlay.deleted.includes(entry.id)),
    };
  };
  let jobs = 0;
  const calls: MockCallHandlers = {
    appStatus: () => ok({ ...mockAppStatus, ui_state: { onboarding: { completed: true } } }),
    conversationOpen: () => ok(fixtureView(messages)),
    conversationSettingsGet: () => ok(fixtureSettings),
    modelsList: () => ok({ models: [], default_model_id: null, revision: 1 }),
    providerAccountsList: () => ok([]),
    memoryGet: () => ok(fixtureMemory([{ id: "m1", text: "Mara owns the Salt Anchor." }], "Hunter arrived at the harbour.")),
    llmMetricsForMessage: () => ok(null),
    messageUsage: () => ok(null),
    charactersList: () => ok({ items: [], next_cursor: null }),
    conversationsLatestByCharacter: () => ok({ items: [], next_cursor: null }),
    conversationsList: () => ok({ items: [], next_cursor: null }),
    lorebookTriggerPreview: () => ok({ entries: [], skipped: [], scan_depth: 4, scanned_message_ids: [], active_lorebook_ids: ["world", "terms"] }),
    lorebooksList: () => ok({ items: [world.lorebook, terms.lorebook] as never, next_cursor: null }),
    lorebookGet: ({ lorebook_id }) => ok(lorebook_id === "terms" ? terms : world),
    lorebookEntryDraft: (request) => {
      draftRequests.push(request);
      jobs += 1;
      return ok({ job_id: `job-${jobs}` });
    },
    lorebookEntriesMutate: (request) => {
      writes.push(request);
      world = { ...world, lorebook: { ...world.lorebook, revision: world.lorebook.revision + 1 } };
      return ok(world);
    },
    forkLorebookApply: (request) => {
      applies.push(request);
      writes.push({ ...request, mutations: request.changes.map((change) => change.mutation) } as never);
      if (request.scope === "global") world = { ...world, lorebook: { ...world.lorebook, revision: world.lorebook.revision + 1 } };
      return ok(chatView(request.lorebook_id));
    },
    forkLorebookChatView: ({ lorebook_id }) => ok(chatView(lorebook_id)),
    forkLorebookPromote: (request) => {
      promotes.push(request);
      overlay.changed = overlay.changed.filter((id) => id !== request.entry_id);
      overlay.deleted = overlay.deleted.filter((id) => id !== request.entry_id);
      world = { ...world, lorebook: { ...world.lorebook, revision: world.lorebook.revision + 1 } };
      return ok(chatView(request.lorebook_id));
    },
    forkLorebookChatReset: (request) => {
      resets.push(request);
      overlay.changed = [];
      overlay.deleted = [];
      return ok(chatView(request.lorebook_id));
    },
    forkLorebookHistory: () => ok({ changes: history }),
    forkLorebookRevert: (request) => {
      reverts.push(request);
      if (!request.force) return { status: "error" as const, error: { code: "conflict" as const, message: "lorebook_entry_changed_since", details: null } };
      world = { ...world, lorebook: { ...world.lorebook, revision: world.lorebook.revision + 1 } };
      return ok(world);
    },
  };
  const streams = {
    jobWatch: (args: unknown) => {
      const job_id = (Array.isArray(args) ? args[0] : args).job_id as string;
      const request = draftRequests[Number(job_id.split("-")[1]) - 1]!;
      const key = request.direction?.includes("Entry title: ") ? /Entry title: (.*)/.exec(request.direction)![1]! : "create";
      return ok(fixtureJob(job_id, drafts[key] ?? { type: "lorebook_no_entry", reason: "Nothing new." }));
    },
  };
  return { calls, streams, draftRequests, writes, applies, reverts, history, resets, promotes, overlay };
}

async function open(store: ReturnType<typeof backend>) {
  const runtime = await createAppRuntime({
    transport: createMockTransport({ calls: store.calls, streams: store.streams as never }),
    history: createMemoryHistory({ initialEntries: ["/chat/c1"] }),
    i18n: await createTestI18n("en"),
  });
  await act(async () => {
    render(<App runtime={runtime} />);
  });
  fireEvent.click(await screen.findByRole("button", { name: "Open chat lorebooks" }));
  return within(await screen.findByRole("dialog"));
}

async function pickBook(sheet: ReturnType<typeof within>, name: string) {
  fireEvent.click(sheet.getByRole("combobox", { name: "Lorebook" }));
  fireEvent.click(await screen.findByRole("option", { name }));
}

describe("chat lorebook shortcut", () => {
  it("lists the chat's active lorebooks and their entries", async () => {
    const sheet = await open(backend());
    expect(await sheet.findByText("Harbour world")).toBeTruthy();
    expect(sheet.getByText("Terminology")).toBeTruthy();
    fireEvent.click(sheet.getByText("Harbour world"));
    expect(await sheet.findByText("Salt Anchor")).toBeTruthy();
    expect(sheet.getByText("2 entries")).toBeTruthy();
  });

  it("drafts a new entry from recent messages and opens it for review", async () => {
    const store = backend({
      create: { type: "lorebook_entry_draft", draft: { title: "Mara", content: "Owner of the Salt Anchor.", keywords: ["mara"], always_active: false } },
    });
    const sheet = await open(store);
    fireEvent.click(await sheet.findByText("New entry from chat"));
    const submit = await sheet.findByRole("button", { name: "Generate draft" });
    expect((submit as HTMLButtonElement).disabled).toBe(true);
    await pickBook(sheet, "Harbour world");
    fireEvent.click(submit);
    const editor = await screen.findByDisplayValue("Mara");
    expect(editor).toBeTruthy();
    expect(store.draftRequests[0]).toMatchObject({
      conversation_id: "c1", lorebook_id: "world", source: "messages", message_ids: ["u1", "a1", "u2", "a2"], memory_ids: [], force: false,
    });
    fireEvent.click(screen.getByRole("button", { name: "Save entry" }));
    await waitFor(() => expect(store.writes).toHaveLength(1));
    expect(store.writes[0]!.mutations[0]).toMatchObject({ type: "add", entry: { title: "Mara", content: "Owner of the Salt Anchor." } });
  });

  it("reviews only the chosen lorebook and writes nothing until changes are applied", async () => {
    const store = backend({
      "Salt Anchor": { type: "lorebook_entry_draft", draft: { title: "Salt Anchor", content: "A tavern run by Mara since last winter.", keywords: ["salt anchor", "tavern", "mara"], always_active: false } },
    });
    const sheet = await open(store);
    fireEvent.click(await sheet.findByText("Review a lorebook"));
    const submit = await sheet.findByRole("button", { name: "Start review" });
    expect((submit as HTMLButtonElement).disabled).toBe(true);
    await pickBook(sheet, "Harbour world");
    fireEvent.click(submit);
    expect(await sheet.findByText("1 entry needs changes. Tick what to keep.")).toBeTruthy();
    expect(store.draftRequests.map((request) => request.lorebook_id)).toEqual(["world", "world"]);
    expect(store.draftRequests.every((request) => request.force === false)).toBe(true);
    expect(store.writes).toHaveLength(0);
    fireEvent.click(sheet.getByRole("button", { name: "Apply 1" }));
    await waitFor(() => expect(store.writes).toHaveLength(1));
    expect(store.writes[0]).toMatchObject({
      lorebook_id: "world",
      mutations: [{ type: "update", entry_id: "e1", entry: { content: "A tavern run by Mara since last winter.", keywords: ["salt anchor", "tavern", "mara"] } }],
    });
    // Recorded in the lorebook history with this chat, the newest source message and the draft job.
    expect(store.applies[0]).toMatchObject({
      scope: "chat",
      origin: "chat_review",
      conversation_id: "c1",
      anchor_message_id: "a2",
      changes: [{ job_id: "job-1" }],
    });
  });

  it("rejected proposals are never written", async () => {
    const store = backend({
      "Salt Anchor": { type: "lorebook_entry_draft", draft: { title: "Salt Anchor", content: "Changed.", keywords: [], always_active: false } },
      Lighthouse: { type: "lorebook_entry_draft", draft: { title: "Lighthouse", content: "Relit by Mara.", keywords: [], always_active: false } },
    });
    const sheet = await open(store);
    fireEvent.click(await sheet.findByText("Review a lorebook"));
    await pickBook(sheet, "Harbour world");
    fireEvent.click(sheet.getByRole("button", { name: "Start review" }));
    expect(await sheet.findByText("2 entries need changes. Tick what to keep.")).toBeTruthy();
    fireEvent.click(sheet.getAllByRole("button", { name: "Reject" })[0]!);
    fireEvent.click(sheet.getByRole("button", { name: "Apply 1" }));
    await waitFor(() => expect(store.writes).toHaveLength(1));
    expect(store.writes[0]!.mutations).toHaveLength(1);
    expect(store.writes[0]!.mutations[0]).toMatchObject({ entry_id: "e2" });
  });
});

describe("chat-only lorebook changes", () => {
  it("defaults to this chat, remembers the whole-lorebook choice, and labels it", async () => {
    const drafts = {
      "Salt Anchor": { type: "lorebook_entry_draft" as const, draft: { title: "Salt Anchor", content: "Run by Mara.", keywords: ["salt anchor"], always_active: false } },
    };
    const store = backend(drafts);
    const sheet = await open(store);
    fireEvent.click(await sheet.findByText("Review a lorebook"));
    await pickBook(sheet, "Harbour world");
    fireEvent.click(sheet.getByRole("button", { name: "Start review" }));
    expect(await sheet.findByText("1 entry needs changes. Tick what to keep.")).toBeTruthy();
    const choice = sheet.getByRole("radiogroup", { name: "Where to save" });
    expect(within(choice).getByRole("radio", { name: "Only in this chat" }).getAttribute("aria-checked")).toBe("true");
    expect(sheet.getByText(/Other chats and earlier branches/)).toBeTruthy();
    fireEvent.click(within(choice).getByRole("radio", { name: "Whole lorebook" }));
    fireEvent.click(sheet.getByRole("button", { name: "Apply 1" }));
    await waitFor(() => expect(store.applies).toHaveLength(1));
    expect(store.applies[0]).toMatchObject({ scope: "global" });
    expect(localStorage.getItem("lettuce.fork.lorebookScope")).toBe("global");
  });

  it("marks entries changed or deleted in this chat and restores them", async () => {
    const store = backend();
    store.overlay.changed = ["e1"];
    store.overlay.deleted = ["e2"];
    const sheet = await open(store);
    fireEvent.click(await sheet.findByText("Harbour world"));
    expect(await sheet.findByText("Changed in this chat")).toBeTruthy();
    expect(sheet.getByText("Deleted in this chat (1)")).toBeTruthy();
    expect(sheet.getByText("2 entries differ in this chat.")).toBeTruthy();
    fireEvent.click(sheet.getByRole("button", { name: "Restore" }));
    await waitFor(() => expect(store.resets).toHaveLength(1));
    expect(store.resets[0]).toMatchObject({ conversation_id: "c1", lorebook_id: "world", entry_id: "e2" });
    expect(await sheet.findByText("Lighthouse")).toBeTruthy();
    expect(sheet.queryByText("Changed in this chat")).toBeNull();
  });

  it("moves a chat version into the lorebook", async () => {
    const store = backend();
    store.overlay.changed = ["e1"];
    const sheet = await open(store);
    fireEvent.click(await sheet.findByText("Harbour world"));
    fireEvent.click(await sheet.findByText("Salt Anchor"));
    fireEvent.click(await screen.findByRole("button", { name: "Move to lorebook" }));
    await waitFor(() => expect(store.promotes).toHaveLength(1));
    expect(store.promotes[0]).toMatchObject({ conversation_id: "c1", lorebook_id: "world", entry_id: "e1", expected_revision: 3 });
  });

  it("saves and deletes an entry from the chat sheet only in this chat by default", async () => {
    const store = backend();
    const sheet = await open(store);
    fireEvent.click(await sheet.findByText("Harbour world"));
    fireEvent.click(await sheet.findByText("Lighthouse"));
    fireEvent.click(await screen.findByRole("button", { name: "Delete entry" }));
    await waitFor(() => expect(store.applies).toHaveLength(1));
    expect(store.applies[0]).toMatchObject({
      scope: "chat",
      origin: "chat_editor",
      conversation_id: "c1",
      changes: [{ mutation: { type: "remove", entry_id: "e2" } }],
    });
  });
});

describe("lorebook history", () => {
  it("shows a book's changes and reverts one, asking again when the entry changed since", async () => {
    const store = backend();
    const before = fixtureEntry("e1", "Salt Anchor", "A tavern run by Bren.", ["salt anchor"]);
    store.history.push({
      id: "ch1",
      lorebook_id: "world",
      entry_id: "e1",
      scope: "global",
      kind: "edit",
      origin: "chat_review",
      conversation_id: "c1",
      branch_id: "b1",
      anchor_message_id: "a2",
      job_id: "job-9",
      reverts_change_id: "",
      before,
      after: { ...before, content: "A tavern run by Mara." },
      promoted_at: null,
      created_at: 1_700_000_000_000,
    });
    const sheet = await open(store);
    fireEvent.click(await sheet.findByText("Harbour world"));
    fireEvent.click(await sheet.findByRole("button", { name: "History" }));
    expect(await sheet.findByText("Changed")).toBeTruthy();
    expect(sheet.getByText(/Update from chat \(from a chat\)/)).toBeTruthy();
    fireEvent.click(sheet.getByRole("button", { name: "Revert to previous" }));
    expect(await sheet.findByText(/has changed again since/)).toBeTruthy();
    fireEvent.click(sheet.getByRole("button", { name: "Revert anyway" }));
    await waitFor(() => expect(store.reverts).toHaveLength(2));
    expect(store.reverts[0]).toMatchObject({ change_id: "ch1", expected_revision: 3, force: false });
    expect(store.reverts[1]).toMatchObject({ change_id: "ch1", force: true });
  });
});

describe("fork lorebook helpers", () => {
  it("picks the newest text messages and fills the update instruction", () => {
    expect(recentMessageIds(messages, 2)).toEqual(["u2", "a2"]);
    const text = fillTemplate(defaultTemplates.single, fixtureEntry("e", "Gate", "Old gate.", ["gate"]), "");
    expect(text).toContain("Entry title: Gate");
    expect(text).toContain("Old gate.");
    expect(text).toContain("User direction: (none)");
  });
});

describe("word diff tokens", () => {
  it("keeps Cyrillic words whole", async () => {
    const { tokens } = await import("./data");
    expect(tokens("Таверна в порту, Солт.")).toEqual(["Таверна", " ", "в", " ", "порту", ",", " ", "Солт", "."]);
  });
});
