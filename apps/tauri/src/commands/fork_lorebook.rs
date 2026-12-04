//! Fork-only: lorebook change history, revert and per-chat versions.

use lettuce_app::api::{self, ApiContextSlot};
use lettuce_contracts::{self as dto, ApiError};
use tauri::State;

#[tauri::command]
#[specta::specta]
pub async fn fork_lorebook_history(
    context: State<'_, ApiContextSlot>,
    request: dto::ForkLorebookHistoryRequest,
) -> Result<dto::ForkLorebookHistoryView, ApiError> {
    let context = context.snapshot()?;
    api::fork_lorebook_history(&context, request).await
}

#[tauri::command]
#[specta::specta]
pub async fn fork_lorebook_apply(
    context: State<'_, ApiContextSlot>,
    request: dto::ForkLorebookApplyRequest,
) -> Result<dto::ForkLorebookChatBookView, ApiError> {
    let context = context.snapshot()?;
    api::fork_lorebook_apply(&context, request).await
}

#[tauri::command]
#[specta::specta]
pub async fn fork_lorebook_revert(
    context: State<'_, ApiContextSlot>,
    request: dto::ForkLorebookRevertRequest,
) -> Result<dto::LorebookView, ApiError> {
    let context = context.snapshot()?;
    api::fork_lorebook_revert(&context, request).await
}

#[tauri::command]
#[specta::specta]
pub async fn fork_lorebook_chat_view(
    context: State<'_, ApiContextSlot>,
    request: dto::ForkLorebookChatViewRequest,
) -> Result<dto::ForkLorebookChatBookView, ApiError> {
    let context = context.snapshot()?;
    api::fork_lorebook_chat_view(&context, request).await
}

#[tauri::command]
#[specta::specta]
pub async fn fork_lorebook_chat_reset(
    context: State<'_, ApiContextSlot>,
    request: dto::ForkLorebookChatResetRequest,
) -> Result<dto::ForkLorebookChatBookView, ApiError> {
    let context = context.snapshot()?;
    api::fork_lorebook_chat_reset(&context, request).await
}

#[tauri::command]
#[specta::specta]
pub async fn fork_lorebook_promote(
    context: State<'_, ApiContextSlot>,
    request: dto::ForkLorebookPromoteRequest,
) -> Result<dto::ForkLorebookChatBookView, ApiError> {
    let context = context.snapshot()?;
    api::fork_lorebook_promote(&context, request).await
}
