# LettuceAI Next fork: feature overview for the upstream team

- **Fork:** https://github.com/z1r1a3l/app, branch `fork/next` (license: AGPL-3.0, same as upstream).
- **Compared:** `origin/fork/next` @ `17404edb3` (APK `fork.37`) against `upstream/refactor/lettuceai-next` @ `a6140cc1e` (2026-11-30). The fork has merged that upstream head; upstream's own `a6140cc1e` (runtime cancellation for lorebook and soul-writer jobs) is **not** a fork change and is not listed.
- **Size of the net difference:** 331 files, +38,450 / −213 lines. 202 new files hold about 90% of the added lines (34,772 of 38,450; this includes the generated bindings, fixtures and locale files). Edits to upstream files are mostly one- to ten-line hooks.
- **Build:** an Android APK (aarch64) built by a fork-only GitHub workflow. The app installs next to the official app (separate application id).
- **What this document is:** the features as they work in the fork *today*. It is not a history. Each entry says what it does, how it is built, and what it depends on, so it can be picked on its own.

## How the fork is organised (useful for cherry-picking)

- **New code lives in new files named `fork_*`** (Rust) or `fork-*` / own folders (UI). The same name tells you what to take with a feature.
- **Migrations use ids 9001 to 9010** (`crates/lettuce-database/migrations/`, plus lines in `checksums.txt`). They are far from the sequential ids on purpose, so a rebase never collides. If you take any, renumber to your next free id and recompute the checksum. Every fork table is prefixed `fork_`.
- **Process-wide sources instead of new trait parameters.** Prompt assembly is generic over many repository traits. Rather than thread one more trait through every caller, the composition root registers a source once: `fork_regex::set_regex_source`, `fork_macros::set_var_store`, `fork_helper::set_state_source`, `lettuce_memory::set_chapter_recall_source`, `fork_lorebook::set_overlay_source` (`composition.rs`). With no source registered (tests, isolated previews) the feature does nothing.
- **Commands.** Each feature has `crates/lettuce-contracts/src/fork_*.rs` (DTOs), `crates/lettuce-app/src/api/fork_*.rs` (API) and `apps/tauri/src/commands/fork_*.rs` (thin wrappers). They are registered in `apps/tauri/src/bindings.rs`. `apps/ui/src/api/generated/bindings.ts` is regenerated with `bun run bindings:generate` (+634 lines).
- **Backup and sync.** Every fork table is in `.lettuce` backups (`crates/lettuce-transfer/src/backup/fork_*_backup.rs`, `backup_graph.rs`, `restore_plan.rs`, `backup_adapter.rs`, `restore_writer.rs`). Row codecs for sync are registered in `sync_adapter.rs`. The `fork_` prefix is excluded from the media-asset scan in `purge/media_gc.rs`.
- **Only new dependency:** the Rust crate `regress` 0.12 (ECMAScript regex, `prohibit-unsafe`), used by the regex engine. No new npm packages; `marked`, `dompurify` and `diff` were already in `apps/ui/package.json`.
- **UI strings:** the fork namespaces (`regex`, `macros`, `helper`, `fork-lorebook`, `fork-ui`) exist in English and Russian only. The memory strings (turns, always-recall) were added to every locale.

### Dependency map

| Feature | Needs | Notes |
|---|---|---|
| 1a Memory turn ranges (9003, 9009) | nothing | independent |
| 1b Summary solo-compress | nothing | independent |
| 1c Chapter recall (9006) + always-recall pins (9008) | 1c only; `generation/fork_chapter_recall.rs` calls `fork_helper_run::item_text` (a small text helper that lives in the helper feature, trivial to inline) | Needs the backup/sync plumbing for its tables |
| 2a Chat lorebook shortcut | upstream `lorebookEntryDraft`; adds props to `LorebookEntrySheet` | UI only; 2c upgrades its writes |
| 2c Lorebook history, revert and per-chat versions (9010) | 2a for the chat UI (history and revert also work from the library editor alone) | Needs the backup/sync plumbing for its table |
| 3 Regex scripts + HUD (9001, 9007) | engine uses `fork_macros` for macros in replacements | The biggest feature; 4, 5, 6 and 7 build on it |
| 4 Macros and variables (9002) | nothing (3 optionally calls it) | |
| 5 Helper model (9004, 9005) | UI plaque renders through 3's `RichMessageBody` | Reuses `JobKind::CreationRun`; no new job kind |
| 6 AetherKit adapter | 3 (`fork_regex` types) and 4 (`{{setvar}}` output) | Vexa/AetherKit specific |
| 7 Preset import and prompt editor | 3 for script binding; the detection fix and soft placeholders are independent | |
| 8 Discover tab | the regular import flow; the preset sheet uses `commitImport` | Replaces upstream's "coming soon" page |
| 9 UI and mobile fixes | each is independent | |
| 10 Provider robustness | independent | Small and high value |

---

## 1. Memory, chapters, arcs

### 1a. Memory turn ranges you can set by hand (migrations 9003, 9009)

- **What and why:** model-written memories show a message range such as "10-20" (`cycle_label`). Manually created or edited memories had none. The memory editor now has From/To fields (and Clear) that store a range and show it in the same label. Ranges may start at 0, because model windows do ("0-53").
- **How:**
  - Table `fork_memory_turns(memory_id, space_id, turn_start, turn_end)`. 9009 rebuilds it with `>= 0` checks.
  - Rust: `lettuce-database/src/fork_memory_turns.rs` and `lettuce-app/src/api/memory/fork_memory_turns.rs`. The hooks are in `memory/mod.rs` (the edit path) and `memory/read.rs` (label lookup, falling back to the model label).
  - Contract: `MemoryTurnRange` and `MemoryTurnsChange` in `lettuce-contracts/src/memory.rs`; `turns` on the add/edit requests.
  - UI: `conversations/memory/fork-turns.ts`, `MemoryItems.tsx`, `save-memory.ts`.
  - Backup and sync: yes.
- **Depends on:** nothing.

### 1b. Summary parts that cannot merge are compressed one by one

- **What and why:** with a small summary budget (4096 tokens) and a large chapter, no merge could converge, so the summary stalled over budget. When a chapter merge cannot run or does not shrink the budget, the largest cycle or chapter unit is now compressed toward the free room.
- **How:**
  - `lettuce-app/src/companion/fork_summary_compact.rs` (`select_solo_compress`, `solo_word_limit`).
  - A hook in `companion_memory_summary.rs`.
  - UI: `nextCompress` in `summary-parts.ts`, "will compress" and "compresses next" hints in `SummaryPartsPanel.tsx` (all locales).
- **Depends on:** nothing.

### 1c. Folded-chapter recall and always-recall pins (migrations 9006, 9008)

- **What and why:** once chapters are folded into the summary, their detail is gone from the prompt.
  - **Global switch (off by default) and limit of 1 or 2.** The switch is in Settings → Memory. When on, up to that many folded chapters whose text overlaps the keywords of the last 12 messages are appended to the memory summary under "Earlier chapters:". The text is capped at about 280 tokens and is not a user setting.
  - **Per-chapter/arc "Always recall" pins.** These are set in the summary-part drawer. Pinned units are injected even when the scene does not mention them, and even with the global switch off. They are not counted against the 1–2 limit.
- **How:**
  - `lettuce-memory/src/fork_chapter_recall.rs`: keyword scoring and selection. `select_chapters` takes pinned units first, then the best-scoring unpinned ones.
  - DB: `lettuce-database/src/fork_chapter_recall.rs` and `fork_chapter_always_recall.rs`. Tables `fork_chapter_recall_config` and `fork_chapter_always_recall`.
  - Hook: `generation/fork_chapter_recall.rs`, called at the two places in `conversation_generation_input.rs` that build the summary.
  - Commands: `chapter_recall_config_get/set`, `chapter_always_recall_list/set`.
  - UI: `settings/memory/ChapterRecallRows.tsx`, the switch in `SummaryPartsPanel.tsx`.
- **Depends on:** the `fork_helper_run::item_text` helper noted above.

### 1d. Companion memory timestamp guard

- In `companion_memory_dispatch.rs`, `fork_fresh_at` raises a job mutation's timestamp to the job's stored `updated_at`. A run can outlast the `now` captured before inference, which otherwise produced a timestamp regression. Small and independent.

---

## 2. Lorebooks

### 2a. Lorebook shortcut in the chat header

- **What and why:** a book icon in the chat header opens the lorebooks of the current chat in one tap. From there you can:
  - create entries from chat history;
  - propose updates to existing entries from chat history, shown as a word diff, with nothing written until you tick entries and apply;
  - open any entry in the normal entry editor.
- **How:**
  - UI only: `features/fork-lorebook/` (`ChatLorebooksSheet`, `DraftForm`, `ProposalReview`, `WordDiff`) and `conversations/components/ForkLorebookButton.tsx`. The button is lazy-loaded.
  - It calls the existing upstream commands `lorebookEntryDraft`, `lorebookEntriesMutate`, `lorebookTriggerPreview`, `memoryGet` and `jobCancel`.
  - Touches in upstream files:
    - `ChatHeader.tsx`: an `extra` prop;
    - `ConversationPage.tsx`: two lines;
    - `LorebookEntrySheet.tsx`: an `initial` prop to prefill a draft;
    - `library/index.ts`: two re-exports.
- **Depends on:** nothing in the fork.

### 2b. Lorebook writer jobs: thinking-model tolerance and diagnostics

- The structured fallback reply is cleaned before it is parsed: `<think>`, `<thinking>` and `<reasoning>` blocks are removed, and prose around a fenced JSON/XML block is dropped (`lettuce-creation/src/fork_fallback_clean.rs`, hooked in `lorebook_entry.rs`).
- The native attempt's error and fallback parse failures are now logged instead of swallowed (`lorebook_entry_execution.rs`). The logs carry the reply shape, never its text.
- Both are independent of the rest. They are the application side of section 10.

### 2c. Lorebook change history, revert, and per-chat versions (migration 9010)

- **What and why:** the lorebook writer (and manual edits) used to overwrite the shared book with no trace, and a branch, regenerated reply or new chat could see facts from a scene that never happened there.
  - **History and revert.** Every added, edited or deleted entry of an existing book is recorded with the previous version, where it came from (library editor, chat review, chat editor, revert) and, for chat writes, the chat, branch, anchor message and draft job. History has a list with word diffs and "Revert to previous" (asks again if the entry changed since). A revert is itself a change. No count limit; only rows of deleted books or chats are pruned.
  - **Only this chat / whole lorebook.** Writes from the chat lorebook sheet (review of drafted updates, manual add, edit and delete) offer both. "Only this chat" is the default and the last choice is remembered. A chat-only change stores just the changed fields as the chat's own version, anchored at the newest source message of the draft (or the chat head) and the variant that message shows. It is visible on branches whose shown path contains that message and variant, so a branch forked earlier, a regenerated anchor reply, a rewind, and new chats all see the shared book. Entries show "Changed in this chat" / "Only in this chat", hidden ones are listed with Restore, and "Reset to lorebook" drops them all from the current message on.
  - **Move to lorebook** promotes one chat version into the shared book (overwrite, add or delete), recorded in history; the chat then follows the book for that entry.
  - Duplicating a chat with messages, or branching into a new chat, carries the chat's versions anchored at copied messages (re-anchored; variant cleared). Prompt sources label entries that are the chat's own version.
- **How:**
  - Migration `9010_fork_lorebook_changes.sql`: one append-only table `fork_lorebook_changes` (`scope` global or chat, `kind`, `origin`, anchor, `before_json`, `after_json`, `promoted_at`).
  - `lettuce-database/src/fork_lorebook_changes.rs`: recording hook at the end of `replace_lorebook_details` (one thin call in `lorebook_adapter.rs`), the chat apply/reset/promote storage, the shown-path query and the `copy_overlay_in` hook called from `conversation_copy_adapter.rs`.
  - `lettuce-context/src/fork_lorebook.rs` (pure): `EntryPatch`, `resolve` (folds visible rows over the shared entries) and the process-wide overlay source registered in `composition.rs`. Applied in `context_assembler.rs` (`turn_lore`, `live_lorebook_tiers`; path from `fork_prompt_helper::overlay_path`) and `lorebook_entry_preparation.rs`, so activation uses chat-edited keywords.
  - Commands: `fork_lorebook_history`, `fork_lorebook_apply` (global or chat scope), `fork_lorebook_revert`, `fork_lorebook_chat_view`, `fork_lorebook_chat_reset`, `fork_lorebook_promote` (`api/lorebooks/fork_history.rs`, `contracts/fork_lorebook.rs`, `commands/fork_lorebook.rs`).
  - Backup field `fork_lorebook` (`fork_lorebook_backup.rs`, omitted when empty so upstream builds still read the backup) and sync kind `fork_lorebook_change`.
  - UI: `features/fork-lorebook-history/` (history list, `WordDiff`, chat-book query) and `features/fork-lorebook/scope.ts`, `ScopeChoice.tsx`; `LorebookEntrySheet` gained `write` and `footerExtra` props; History button in `LorebookEditorPage`; a badge in `MessageSources.tsx`.
- **Depends on:** the chat UI part builds on 2a. Backend and history work without it.
- **Tested:** Rust and UI tests, plus a device test of APK `fork.37` (chat-only edit hidden on an earlier branch, history and revert, move to lorebook).
- **Known limits:** the prompt-source label shows the chat's current version, not the state at generation time. A chat-only change cannot be reverted from the history list; use Restore or Reset in the chat.

---

## 3. Regex scripts and rich HUDs (migrations 9001, 9007)

**What and why:** SillyTavern-compatible regex scripts, so presets such as Vexa and Sola work. They can rewrite the prompt sent to the model and/or the text shown in chat. HTML/CSS results (phone HUDs, tabs, popovers) render safely in the chat.

- **Scripts** keep SillyTavern's JSON shape (`scriptName`, `findRegex`, `replaceString`, `markdownOnly`, `promptOnly`, depth range, trim strings, macro substitution, placements). ST, Tavo and preset files round-trip without loss.
- **Scopes:** global, prompt preset, character, and a chat's own scripts. Each scope has an enabled switch.
- **Scripts that come from a file wait for permission.** A scope created by importing a character card or a preset is *pending*. The UI offers Allow / Keep off / Review, as ST asks before running card scripts.
- **Per chat** ("Regex and macros" in chat settings):
  - skip the global scripts;
  - skip the character scripts;
  - add the chat's own scripts;
  - add the chat's own `{{key}}` macros.
- **Settings → Regex scripts** page: ordered lists per scope, an editor sheet with a live tester, import, and copy between scopes.
- **Imports:**
  - an ST regex export (one script or an array);
  - an ST/Tavo chat-completion preset (`extensions.regex_scripts`);
  - an ST character card, JSON or PNG (V2/V3 `data.extensions.regex_scripts`);
  - a Lumiverse regex pack.

### How

- **Engine (Rust):** `lettuce-context/src/fork_regex/` (`engine.rs`, `import.rs`, `macros.rs`, `provider.rs`). It is a port of ST's `engine.js` on `regress`, so lookbehind and named groups behave like V8. Golden tests run Node's V8 over three real Vexa replies × six targets/depths and require byte-identical output. Fixtures are in `crates/lettuce-context/tests/fixtures/vexa/`.
- **Engine (UI):** `features/regex/engine.ts` is the same algorithm on the WebView's own `RegExp`, with the same goldens in vitest.
- **Prompt side:** `generation/fork_prompt_regex.rs`, hooked in `context_assembler.rs`. It applies "alter outgoing prompt" scripts to the history messages. Depth counts from the newest message. Stored text is never changed. Scope order is global, the chat's prompt preset, then the character(s). Memory, summaries and Eidos read the regex-cleaned text through `clean_memory_sources`.
- **Display side:**
  - `features/regex/`: `RegexDisplayProvider`, `useRegexDisplay` and `RegexedBody`.
  - Hooks in `MessageRow.tsx`, `StreamingReply.tsx` and `Timeline.tsx` (which wraps the chat in `RegexDisplayProvider`).
- **Storage:**
  - Tables `fork_regex_scripts` and `fork_regex_scopes`, in `lettuce-database/src/fork_regex.rs`.
  - 9007 adds the `chat` scope kind (SQLite cannot alter a CHECK, so both tables are rebuilt) and `fork_chat_overrides`.
  - API and commands: `regex_scope_get`, `regex_scope_replace`, `regex_scope_state_set`, `regex_import_parse`, `regex_preset_import`, `regex_test`, `regex_conversation_scripts`, `regex_pending_scopes`, `regex_scopes_list`, `chat_regex_settings_get`, `chat_regex_settings_set`.
- **Import hook:** `after_entity_import` (called from `api/entity_files/mod.rs`) stores a preset's or a card's scripts as pending when that file is imported through the normal import sheets.
- **Safe rich rendering:** `features/regex/rich-html.ts` and `RichMessageBody.tsx`.
  - `marked` renders markdown. Complete HTML blocks are kept whole first, as ST does, so blank lines never turn a styled panel into a code block.
  - DOMPurify keeps markup and CSS (style tags, classes, details, form controls, popovers). It drops scripts, frames, forms, event handlers and non-`data:` CSS `url()`.
  - The result lives in its own Shadow DOM, so styles never leak either way.
- **Phone layout for HUD messages** (`features/regex/mobile-hud.ts`), at 640 px and below:
  - a message whose display regex produced HTML hides the avatar column and uses the widest bubble;
  - the Shadow DOM base CSS makes the HUD scroll horizontally instead of being clipped, caps popovers to the viewport, sets `touch-action: manipulation` on controls and lets tables scroll.
  - The preset's markup is never edited.
- **HUD stability and speed:**
  - Display regex uses a seeded random per message and role (`seededRandom`), so a HUD built with `{{random}}` ids renders identically each time.
  - The depth map is keyed by the joined message ids.
  - `RichMessageBody` postpones an HTML rewrite while a pointer is down inside it. Before this, a rewrite between pointerdown and click made taps miss.
  - HUD hosts use `content-visibility: auto`.
  - `backdrop-filter` is disabled inside HUDs on touch screens (`pointer: coarse`), at the cost of the frosted look.
- **Backup and sync:** yes (`fork_regex_backup.rs`, row codecs).
- **Depends on:** `fork_macros` for macros in replacements. Items 5, 6 and 7 use it.

---

## 4. SillyTavern macros and variables (migration 9002)

- **What and why:** Vexa-style presets keep state in variables and compute with macros. The fork evaluates them when the prompt is built.
- **Supported:**
  - `{{// comment}}`, `trim`, `noop`, `newline`, `space`, `user`, `char`;
  - `setvar`, `getvar`, `addvar`, `incvar`, `decvar`, `hasvar`, `deletevar` and the `globalvar` twins;
  - `roll`, `random`, `pick`, `reverse`, `input`, `lastMessage`, `lastUserMessage`, `lastCharMessage`;
  - `{{if}}…{{else}}…{{/if}}`;
  - scoped blocks;
  - `{{.var}}` and `{{$var}}` with their operators;
  - `getvarkey` and `setvarkey`.
  - Anything else, including the app's own `{{char.desc}}` placeholders, is left as written. Number parsing and formatting copy JavaScript's, so arithmetic matches ST byte for byte.
- **Where it runs:** over the assembled non-history messages, in the order the model reads them (the relative block first, then in-chat entries by final position). Chat history is never evaluated, as in ST. A real generation saves variable writes and logs the dice rolled. A preview does neither.
- **UI:**
  - Chat tools → "Variables": a per-chat and global variable editor (for example to switch a preset's theme).
  - "Prompt details" → dice rolled by that reply's prompt.
  - The prompt preview shows entries after macros and the variables they leave.
- **How:**
  - `lettuce-context/src/fork_macros/` (`engine.rs`, `blocks.rs`, `paths.rs`, `number.rs`, `store.rs`).
  - Hook: `generation/fork_prompt_macros.rs`, called from `context_assembler.rs`. It only touches messages that contain `{{`.
  - Tables `fork_chat_vars`, `fork_global_vars` and `fork_macro_rolls`. Dice are found again by a fingerprint of the sent prompt. Variables of deleted chats are pruned at start.
  - Commands: `macro_vars_get`, `macro_vars_replace`, `macro_preview`, `macro_message_rolls`.
  - UI: `features/macros/`, hooks in `ChatTools.tsx`, `MessagePromptDetails.tsx` and `settings/prompts/PromptPreview.tsx`.
  - Backup and sync: yes.
- **Depends on:** nothing. The macro pass runs on every prompt that contains `{{`, with no on/off switch. Devs may want to gate it.

---

## 5. Helper model: trackers and Notebook (migrations 9004, 9005)

- **What and why:** after each reply, a separate cheap model reads the exchange and writes only what changed (for example `[Characters] Aqua · Outfit: blue dress -> bath towel`). The app keeps those change lines per reply variant, folds the ones on the shown path into a full state, and puts one compact "Current state" block into the main prompt. So the main model writes prose only, and swipe/edit/delete rolls the state back for free.
- **Trackers:** Scene, Characters, Bonds, Inventory, NPCs, Notebook. Each has its own switch.
  - **Notebook:** hidden truths with breadcrumbs. At most three unrevealed truths are kept. Each clue the helper claims is checked against the reply (a whole-phrase match, or at least 60% of its words, ignoring endings), and the author's notebook stays out of the visible plaque.
  - **Locks:** the user can freeze a bond (migration 9005). The helper's changes to a locked name are dropped, and locks survive swipes.
- **Switching on:** off by default. It is enabled per character or per chat (the chat wins), and it then runs after each completed reply. There is a "Stop" button while it reads.
- **UI:**
  - Chat tools → helper panel: switches, trackers, helper model, an editable prompt and history length (0–40), and state/notebook editors.
  - A collapsible plaque under each reply shows what changed.
  - The helper model must be a cloud chat model (not Ollama, llama.cpp or Stable Diffusion).
- **How:**
  - Pure logic: `lettuce-context/src/fork_helper/` (`model`, `delta` parser, `clue`, `locks`, `render`, `prompt`, `store`).
  - Run: `generation/fork_helper_run.rs`. Prompt block: `generation/fork_prompt_helper.rs`, called from `context_assembler.rs`.
  - Job: `api/jobs/fork_helper.rs`. One job per reply variant, one lane per chat, and it reuses `JobKind::CreationRun`. The handler is registered in `jobs/mod.rs`.
  - After-reply trigger: `start_auto` in `api/worker.rs`.
  - API and commands: `helper_config_get/set`, `helper_chat_get`, `helper_status`, `helper_scope_set`, `helper_state_set`, `helper_message`.
  - Tables `fork_helper_config`, `fork_helper_scopes`, `fork_helper_deltas` and `fork_helper_locks`.
  - UI: `features/fork-helper/`, hooks in `ChatTools.tsx` and `MessageRow.tsx`.
  - Backup and sync: yes.
- **Depends on:** `RichMessageBody` from section 3 for the plaque.
- **Fork-specific:** the default helper prompt tells the model to write values in Russian. Change it before upstreaming.

---

## 6. AetherKit shorthand adapter (experimental)

- **What:** cards written for AetherKit declare flags, hooks, arc/track specs, a state block and custom dice with `[[…]]` shorthand. SillyTavern is meant to convert these into the `flagN`, `hookCallN`, `plugin*` variables that Vexa's System Vars block declares. The official conversion regex is not public, so the fork converts them deterministically from the SDK examples. A card that already ships a conversion script wins, and the adapter stays out.
- **How:**
  - `lettuce-context/src/fork_aether/` (parser).
  - Hook: `generation/fork_prompt_aether.rs`. It runs on non-history messages after history prompt-regex and before macros, so the `{{setvar}}` it emits is visible to later macros.
  - An end-to-end test is in `fork_prompt_aether_e2e.rs`.
- **Depends on:** sections 3 and 4.
- **Caveat:** the stored value formats are inferred, not specified. `KEEP_SPEC_BODIES_VISIBLE` is tuned for public Vexa v1.0. Probably not for upstream.

---

## 7. Prompts and preset import

### 7a. Whole SillyTavern preset import

- **What and why:** an ST/Tavo preset such as Vexa (78 prompts, 143 regex scripts) now imports as a prompt preset *with* its scripts bound to it, pending permission, instead of the scripts landing in the global list.
- **Where:**
  - Prompts page → Import. The toast reports how many scripts were bound.
  - Regex page → Import with the full preset. It asks for confirmation, creates the prompt via `regex_preset_import` (`api/fork_preset_import.rs`), and binds the scripts.
- **Ordering fix:** preset blocks that ST orders after `chatHistory` are placed after history (in-chat depth 0) instead of joining the system prompt before it (`lettuce-transfer/src/files/prompt_transfer.rs`).
- **Detection fix** (`api/files/file_kind.rs`): `json_kind` used to try the world-info reader before the prompt reader. World info only requires a string `name` (missing `entries` default to none), so any named JSON object parsed as a lorebook with zero entries. A named ST preset such as Tavo Vexa was therefore previewed as a lorebook, and the Prompts page failed with "not supported here". A shape check (`prompts` list with `identifier` entries or a `prompt_order`, and no `entries`) now runs first. Presets without a `name` fell through to the prompt reader and imported fine. Suggestion for upstream: make the world-info detector require non-empty `entries`.
- **Depends on:** section 3 for script binding. The detection fix stands alone.

### 7b. Missing service placeholders only warn

- **What and why:** the prompt editor refused to save, and `prompt_create`/`prompt_update` returned `invalid_input`, when a chat prompt lacked a required placeholder. Such presets cannot be edited or saved at all. Third-party presets such as a 232-entry "Celia" preset lack them. The missing placeholders were `{{scene}}`, `{{scene_direction}}`, `{{char.name}}`, `{{persona.name}}`, `{{persona.desc}}`, `{{context_summary}}` and `{{key_memories}}`.
- **Now:** for Direct chat, Companion chat, Group chat and both reply-helper kinds, the missing list is an amber warning ("…but you can save without them"). Nothing is inserted or rewritten, and an absent placeholder simply renders nothing.
- **Task prompts keep the hard rule** (lorebook writers, summarizers, avatar/scene writers…), because their placeholders carry the job's input.
- **How:** `prompt_placeholders_are_soft` in `api/library/prompts.rs`, mirrored by `settings/prompts/fork-soft-placeholders.ts` and `PromptEditor.tsx`. `prompt_validate` still reports the names. Tests are in `prompts_tests.rs` and `prompts.test.tsx`.
- **Depends on:** nothing.

---

## 8. Discover tab

- **What and why:** upstream's Discover tab is a "coming soon" page. The fork turns it into a browser for public character-card hubs with one-tap import.
- **Hubs and what each offers:**

| Hub | Characters | Lorebooks | Presets |
|---|---|---|---|
| Chub | yes | yes | no |
| Character Tavern | yes | no | no |
| Wyvern | yes (linked lorebooks, up to 5, are merged into the card's `character_book`) | no | no |
| Botbooru | yes | no | no |
| Illarin | yes | yes | yes |

- **Browsing:** search, per-hub sort lists, include and exclude tags with per-hub tag suggestions, and an NSFW toggle. Chub also has an NSFL toggle. A detail sheet shows the description, greeting and stats.
- **Import:** a card downloads to the app cache and then goes through the *normal* import preview and commit. Presets go through a small confirm sheet.
- **How:**
  - `lettuce-app/src/fork_discover/` has one adapter per hub plus `card_png.rs` (writes a Tavern card into a PNG with `chara` and `ccv3` chunks), `devalue.rs` (SvelteKit `__data.json`), `tags.rs`, fixtures and tests.
  - All requests go through `lettuce-network`'s JSON client. Image URLs from hubs are accepted only for public `https` hosts.
  - Commands: `discover_search`, `discover_detail`, `discover_tags`, `discover_download`. Downloads older than 24 h are swept.
  - UI: `features/discover/`, replacing `DiscoverPage.tsx`. The route is unchanged.
- **Depends on:** the regular import flow only.
- **Caveats:** the adapters scrape hub APIs that can change or rate-limit (Botbooru answers 429, Chub blocks some regions). Devs may not want to ship third-party scrapers.

---

## 9. UI and mobile

- **Archive view** (`home/components/ForkArchiveButton.tsx`, `fork-ui` strings): an Archive button on the Chats tab lists archived chats of every character and group, with open and restore. It is a sheet over `conversationsList` with the `archived` lifecycle and `conversationRestore`. Archiving a chat now shows a hint toast (`SettingsRoot.tsx`).
- **Markdown character descriptions** (`features/fork-markdown`): descriptions render through `marked` and DOMPurify (images included, http(s) URLs only) on home cards, the info widget and the discover detail. It replaces crisp's `InlineMarkdown`, which has no images.
- **Android 15 safe areas:** `MainActivity.kt` pushes system-bar and cutout insets into the `--safe-top/right/bottom/left` CSS variables, because the WebView often reports `env(safe-area-inset-*)` as 0. It sets bottom to 0 while the keyboard is up. `styles/index.css` pads the last row of full-screen pages above the 3-button bar (`data-nav` on `AppShell`), and `apps/tauri/README.md` documents the behaviour.
- **Scroll containment** (`styles/index.css`): inner scrollers set `overscroll-behavior: contain`, and the filter bar gets a trailing spacer so its last chip is not flush with the edge.
- **Long labels** (`styles/fork-overflow.css`):
  - Row titles wrap to two lines on phones instead of being cut with an ellipsis.
  - Segmented controls wrap only at spaces, never mid-word. Options keep their longest word, labels shrink with a clamped font on narrow screens, and the group scrolls sideways as a last resort.
  - The CSS applies to all `role=radiogroup` controls. It was written for Russian labels.
- **i18n:** the memory and summary labels are in every locale. The fork namespaces are `en` and `ru` only.

---

## 10. Provider and thinking-model robustness

- **Forced `tool_choice` vs. thinking models.** DeepSeek V4 thinks by default, and thinking mode rejects `tool_choice: "required"` or a named function with HTTP 400. Every job that forces a tool therefore failed its native attempt. That covers the lorebook writers, the staged lorebook and the memory tools.
  - `lettuce-providers/src/providers/deepseek.rs`: `extend_body` adds `"thinking": {"type": "disabled"}` whenever `tool_choice` is not `auto`. Chat requests are untouched. There is a test against a captured response.
  - Provider-agnostic: `generation/fork_forced_tool_retry.rs`, wired in `provider_runtime.rs`. When a forced-tool request gets a 400 or 422 that mentions tool choice, thinking or reasoning, it is retried once with `tool_choice: auto` plus a "you MUST call <tool>" instruction. A reply without the tool call is reported as an invalid response, so callers use their structured fallback.
  - Independent of the fork.
- Section 2b above (fallback cleaning, logging) is the same problem seen from the lorebook writer.

---

## 11. Fork-only items that upstream probably does not want

- **`.github/workflows/fork-android.yml`:** builds a signed APK on push to `fork/**` (paths ignore `**.md`) or by manual dispatch, and publishes a prerelease.
  - It sets a separate application id (`com.lettuceai.app.fork`) and app name.
  - The version is `<tauri.conf version>-fork.<run_number>` and the tag is `fork-android-<run_number>`, so the "APK N" label is the Actions run number.
  - Signing uses fork secrets.
- **Built-in prompt wording** (`crates/lettuce-app/resources/built-in-prompts/v1.json` and `v1.snap`): memory, summary and lorebook-writer prompts now say "Respond in Russian", "NSFW/NSFL allowed; all descriptions explicit" and "Ignore header/status/info blocks in replies; never include them in memories/summaries". The memory rules also say "few facts per entry" instead of "exactly one". These are personal tuning. Take none of them blindly. The "ignore header/status blocks" rule is the only part that could matter for HUD presets.
- **Helper default prompt in Russian** (section 5).
- **Third-party test fixtures:** `crates/lettuce-context/tests/fixtures/vexa/` holds the Vexa v1.0 regex pack and sample replies (about 2,400 lines). Check the preset's license before upstreaming. Some tests also read the official Vexa files from outside the repo (`VEXA_OFFICIAL_DIR`, or a fixed `/workspace/vexa-official` path in one `file_kind.rs` test) and are no-ops without them.
- **Live test** `api/lorebooks/fork_entry_live_tests.rs`: `#[ignore]`d, needs `LETTUCE_TEST_API_KEY`.
- **Merge leftover in `lettuce-settings/src/global.rs` and `api/app/settings.rs`:** `skip_serializing_if` on the three chapter-summary memory fields and `fork_fill_memory_defaults`. Upstream fixed the same problem the other way (`e7cf0fd9d`, always serialize). The fork's shim is redundant and can be dropped.
- **`apps/ui/vitest.config.ts`:** `server.fs.allow ["../.."]`, so the regex tests can read the golden fixtures under `crates/`.
- Not in this branch: any rebrand (name, icon, About page). That lives in a separate private copy.

---

## 12. Suggested order for picking features

1. **Low risk, high value, standalone:** section 10 (provider robustness), 7b (soft placeholders), the 7a detection fix, 1a, 1b, 1d.
2. **Standalone UI and mobile:** section 9 (archive, markdown descriptions, safe areas, segmented labels), section 2a (lorebook shortcut), then 2c (history and per-chat versions; it needs migration 9010 and the backup/sync plumbing).
3. **Memory add-ons:** 1c (chapter recall and pins). Take `item_text` with it.
4. **The SillyTavern stack, in this order:** 4 (macros) → 3 (regex and HUD) → 7a (preset import) → 5 (helper) → 6 (AetherKit). Each step needs the previous one.
5. **Section 8 (Discover)** is large and separate. It is a product decision, not a code dependency.
