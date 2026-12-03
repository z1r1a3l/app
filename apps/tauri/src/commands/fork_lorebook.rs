//! Fork-only: lorebook change history and revert.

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
) -> Result<dto::LorebookView, ApiError> {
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
