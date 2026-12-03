//! Fork-only: import a whole SillyTavern preset (prompts plus its
//! `extensions.regex_scripts`) from the Regex page. The prompt preset is
//! created and the scripts are bound to it, waiting for permission, instead of
//! being added to the global list.

use lettuce_context::{PromptBehaviorVersion, PromptMetadataDraft};
use lettuce_contracts::{self as dto, ApiError};
use lettuce_database::RegexScopeKind;

use super::ApiContext;
use super::conversations::messages::operation;
use super::error::{IntoApiError, invalid_field};
use super::lorebooks::Failure;

pub async fn regex_preset_import(
    context: &ApiContext,
    request: dto::RegexPresetImportRequest,
) -> Result<dto::RegexPresetImportResult, ApiError> {
    if request.json.len() > 64 * 1024 * 1024 {
        return Err(invalid_field("json", "file is too large"));
    }
    let stem = request
        .file_name
        .as_deref()
        .map(|name| name.rsplit_once('.').map_or(name, |(stem, _)| stem))
        .map(str::trim)
        .filter(|stem| !stem.is_empty())
        .map(str::to_owned);
    let imported = lettuce_transfer::parse_prompt_import(
        &request.json,
        stem.as_deref(),
        "Imported entry",
        "Imported preset",
    )
    .map_err(|error| invalid_field("json", error.to_string()))?;
    let token = operation(
        request.client_operation_id.clone(),
        &[b"fork_regex_preset_import", request.json.as_bytes()],
    )?;
    let key = request.client_operation_id;
    let json = request.json;
    let file_name = request.file_name.unwrap_or_default();
    context
        .blocking(move |context| {
            let now = context.now();
            let database = context.backend().database();
            let name = imported.name.clone();
            let id = database
                .commit_api_operation(
                    "fork_regex_preset_import",
                    &key,
                    token.request_digest.as_str(),
                    now,
                    |scope| {
                        scope
                            .create_prompt(
                                PromptMetadataDraft {
                                    name: imported.name,
                                    purpose: imported.purpose,
                                    condense: imported.condense,
                                    behavior_version: PromptBehaviorVersion::LegacyV1,
                                },
                                imported.entries,
                                now,
                            )
                            .map(|document| document.id.to_string())
                            .map_err(|error| Failure(error.into_api_error()))
                    },
                )
                .map_err(|failure| failure.0)?;
            super::fork_regex::after_entity_import(
                database,
                dto::FileKind::PromptPreset,
                &file_name,
                json.as_bytes(),
                &id,
            );
            let scripts = bound_scripts(database, &id);
            Ok(dto::RegexPresetImportResult {
                prompt_id: id,
                name,
                scripts,
            })
        })
        .await
}

/// How many regex scripts are bound to a prompt preset.
pub(crate) fn bound_scripts(database: &lettuce_database::Database, prompt_id: &str) -> u32 {
    database
        .fork_regex_list(RegexScopeKind::Preset, prompt_id)
        .map(|scripts| u32::try_from(scripts.len()).unwrap_or(u32::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn full_vexa_preset_binds_its_scripts_to_the_new_prompt() {
        let Ok(json) = std::fs::read_to_string("/workspace/vexa-official/ST.+.Tavo.Vexa.v1.0.json") else {
            return; // third-party fixture kept outside the repo
        };
        let imported =
            lettuce_transfer::parse_prompt_import(&json, Some("Vexa"), "e", "p").expect("prompt");
        assert!(!imported.entries.is_empty());
        let backend = crate::AppBackend::open_in_memory(lettuce_types::TimestampMillis::new(1))
            .expect("backend");
        let database = backend.database();
        let id = uuid::Uuid::new_v4().to_string();
        super::super::fork_regex::after_entity_import(
            database,
            lettuce_contracts::FileKind::PromptPreset,
            "Vexa.json",
            json.as_bytes(),
            &id,
        );
        assert_eq!(super::bound_scripts(database, &id), 143);
        assert!(
            database
                .fork_regex_list(lettuce_database::RegexScopeKind::Global, "")
                .expect("global")
                .is_empty()
        );
    }
}
