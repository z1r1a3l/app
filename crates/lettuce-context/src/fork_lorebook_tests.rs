use lettuce_types::{LorebookEntryId, LorebookId, Revision, TimestampMillis};

use super::*;
use crate::{DetectionPolicy, LifecycleStatus, Lorebook, LorebookBehaviorVersion, validate_entries};

fn entry(book: LorebookId, ordinal: u32, title: &str, content: &str) -> LorebookEntry {
    LorebookEntry {
        id: LorebookEntryId::new(),
        lorebook_id: book,
        title: title.into(),
        enabled: true,
        always_active: false,
        keywords: vec![title.to_lowercase()],
        secondary_keywords: Vec::new(),
        secondary_logic: SecondaryKeywordLogic::default(),
        case_sensitive: false,
        match_mode: KeywordMatchMode::Literal,
        content: content.into(),
        priority: 0,
        ordinal,
        revision: Revision::INITIAL,
        created_at: TimestampMillis::new(1),
        updated_at: TimestampMillis::new(1),
    }
}

fn book() -> LorebookDetails {
    let id = LorebookId::new();
    LorebookDetails {
        book: Lorebook {
            id,
            status: LifecycleStatus::Active,
            name: "World".into(),
            detection_policy: DetectionPolicy::RecentMessageWindow,
            icon_asset_id: None,
            behavior_version: LorebookBehaviorVersion::LegacyV1,
            revision: Revision::INITIAL,
            created_at: TimestampMillis::new(1),
            updated_at: TimestampMillis::new(1),
        },
        entries: vec![entry(id, 0, "Аква", "богиня"), entry(id, 1, "Город", "Аксель")],
    }
}

fn row(id: &str, entry_id: &str, kind: OverlayKind, after: serde_json::Value, anchor: &str, variant: &str, at: i64) -> OverlayRow {
    OverlayRow {
        id: id.into(),
        entry_id: entry_id.into(),
        kind,
        after,
        anchor_message_id: anchor.into(),
        anchor_variant: variant.into(),
        created_at: at,
    }
}

fn path(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items.iter().map(|(id, variant)| ((*id).into(), (*variant).into())).collect()
}

fn content_patch(text: &str) -> serde_json::Value {
    serde_json::to_value(EntryPatch {
        content: Some(text.into()),
        ..EntryPatch::default()
    })
    .expect("patch")
}

#[test]
fn an_edit_counts_only_on_paths_that_hold_its_anchor_and_variant() {
    let details = book();
    let aqua = details.entries[0].id.to_string();
    let rows = vec![row("r1", &aqua, OverlayKind::Edit, content_patch("бесполезная богиня"), "m2", "c:1", 5)];

    let on = resolve(&details, &rows, &path(&[("m1", "r:1"), ("m2", "c:1"), ("m3", "r:2")]));
    assert_eq!(on.details.entries[0].content, "бесполезная богиня");
    assert_eq!(on.details.entries[0].keywords, vec!["аква"], "untouched fields follow the shared book");
    assert_eq!(on.states.get(&aqua), Some(&EntryOverlayState::Changed));

    // A branch from before the anchor, a swiped anchor, a deleted anchor.
    for other in [path(&[("m1", "r:1")]), path(&[("m1", "r:1"), ("m2", "c:2")]), path(&[("m1", "r:1"), ("m3", "r:2")])] {
        let off = resolve(&details, &rows, &other);
        assert_eq!(off.details, details);
        assert!(off.states.is_empty());
    }
}

#[test]
fn changes_fold_in_path_order_and_reset_returns_to_the_shared_entry() {
    let details = book();
    let aqua = details.entries[0].id.to_string();
    let title = serde_json::to_value(EntryPatch {
        title: Some("Аква-сама".into()),
        ..EntryPatch::default()
    })
    .expect("patch");
    let rows = vec![
        // Stored out of order: the path position decides, not the row order.
        row("r2", &aqua, OverlayKind::Edit, content_patch("v2"), "m3", "", 1),
        row("r1", &aqua, OverlayKind::Edit, content_patch("v1"), "m1", "", 9),
        row("r3", &aqua, OverlayKind::Edit, title, "m3", "", 2),
        row("r4", &aqua, OverlayKind::Reset, serde_json::Value::Null, "m5", "", 3),
    ];
    let three = resolve(&details, &rows, &path(&[("m1", "a"), ("m3", "b")]));
    assert_eq!(three.details.entries[0].content, "v2");
    assert_eq!(three.details.entries[0].title, "Аква-сама");
    let five = resolve(&details, &rows, &path(&[("m1", "a"), ("m3", "b"), ("m5", "c")]));
    assert_eq!(five.details, details);
}

#[test]
fn chat_adds_and_deletes_keep_the_book_valid() {
    let details = book();
    let town = details.entries[1].id.to_string();
    let mut added = entry(LorebookId::new(), 7, "Даркнесс", "крестоносец");
    added.id = LorebookEntryId::new();
    let added_id = added.id.to_string();
    let rows = vec![
        row("r1", &town, OverlayKind::Delete, serde_json::Value::Null, "m1", "", 1),
        row("r2", &added_id, OverlayKind::Add, serde_json::to_value(&added).expect("entry"), "m1", "", 2),
        row("r3", &added_id, OverlayKind::Edit, content_patch("рыцарь"), "m2", "", 3),
        row("r4", "gone-entry", OverlayKind::Edit, content_patch("orphan"), "m1", "", 4),
    ];
    let seen = resolve(&details, &rows, &path(&[("m1", ""), ("m2", "")]));
    let titles = seen.details.entries.iter().map(|e| e.title.as_str()).collect::<Vec<_>>();
    assert_eq!(titles, vec!["Аква", "Даркнесс"]);
    assert_eq!(seen.details.entries[1].content, "рыцарь");
    assert_eq!(seen.deleted.len(), 1);
    assert_eq!(seen.states.get(&town), Some(&EntryOverlayState::Deleted));
    assert_eq!(seen.states.get(&added_id), Some(&EntryOverlayState::Added));
    validate_entries(details.book.id, &seen.details.entries).expect("ordinals, book ids and ids stay valid");
}

#[test]
fn a_patch_between_two_entries_holds_only_changed_fields() {
    let details = book();
    let before = details.entries[0].clone();
    let mut after = before.clone();
    after.content = "x".into();
    after.revision = Revision::new(9);
    let patch = EntryPatch::between(&before, &after);
    assert_eq!(serde_json::to_value(&patch).expect("json"), serde_json::json!({ "content": "x" }));
    assert!(EntryPatch::between(&before, &before).is_empty());
}
