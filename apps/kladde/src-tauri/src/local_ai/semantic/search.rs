use super::{INDEX_KEY, chunks, controls, engine};

use crate::{
    local_ai::{
        embedding::DIMENSIONS,
        models::{self, SEARCH_MODEL},
    },
    notebook::vault::Vault,
};

use kladde_store::{PassageVector, SearchHit};
use std::collections::HashSet;
use tauri::{AppHandle, Manager};
use uuid::Uuid;

const QUERY_CHARS: usize = 256;
const MATCHES: usize = 8;
const MIN_SCORE: f32 = 0.65;
const MAX_GAP: f32 = 0.1;
const FLOAT_BYTES: usize = 4;
const QUERY_PREFIX: &str = "task: search result | query: ";
const INVALID: &str = "Invalid request";
const MAX_HIDDEN: usize = 100_000;

fn score(wanted: &[f32], stored: &[u8]) -> Option<f32> {
    if stored.len() != DIMENSIONS * FLOAT_BYTES {
        return None;
    }

    let values = stored
        .as_chunks::<FLOAT_BYTES>()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes));

    Some(wanted.iter().zip(values).map(|(a, b)| a * b).sum())
}

fn best_passages(wanted: &[f32], vectors: &[PassageVector]) -> Vec<i64> {
    let mut scored: Vec<(f32, &PassageVector)> = vectors
        .iter()
        .filter_map(|passage| Some((score(wanted, &passage.vector)?, passage)))
        .collect();
    let mut seen = HashSet::new();

    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    let floor = scored
        .first()
        .map_or(MIN_SCORE, |(best, _)| MIN_SCORE.max(best - MAX_GAP));

    scored
        .into_iter()
        .take_while(|(score, _)| *score >= floor)
        .filter(|(_, passage)| seen.insert(passage.source.as_str()))
        .take(MATCHES)
        .map(|(_, passage)| passage.id)
        .collect()
}

fn source_doc(source: &str) -> &str {
    source.split_once('/').map_or(source, |(doc, _)| doc)
}

fn similar(
    app: &AppHandle,
    space: Uuid,
    query: &str,
    parent: Option<Uuid>,
    hidden: &HashSet<String>,
) -> Result<Vec<SearchHit>, String> {
    let wanted = engine::embedded(app, &format!("{QUERY_PREFIX}{query}"))?;
    let vault = app.state::<Vault>();
    let mut vectors = vault.access(app, |store| store.passage_vectors(space, INDEX_KEY, parent))?;

    vectors.retain(|passage| !hidden.contains(source_doc(&passage.source)));
    let best = best_passages(&wanted, &vectors);

    vault.access(app, |store| {
        best.iter()
            .filter_map(|id| store.found_passage(*id).transpose())
            .collect()
    })
}

fn search_query(text: &str) -> Option<String> {
    let query = chunks::plain(text).replace('\n', " ");
    let query = query.trim();
    let length = query.chars().count();

    (length > 0 && length <= QUERY_CHARS).then(|| query.to_owned())
}

fn hidden_docs(hidden: Vec<Uuid>) -> Option<HashSet<String>> {
    (hidden.len() <= MAX_HIDDEN).then(|| hidden.iter().map(Uuid::to_string).collect())
}

fn searchable(app: &AppHandle, space: Uuid) -> bool {
    crate::local_ai::SUPPORTED
        && models::installed(app, &SEARCH_MODEL).is_some()
        && controls::enabled(app, &app.state::<Vault>(), space)
}

#[tauri::command]
pub async fn semantic_search(
    app: AppHandle,
    space: Uuid,
    query: String,
    parent: Option<Uuid>,
    hidden: Option<Vec<Uuid>>,
) -> Result<Vec<SearchHit>, String> {
    let query = search_query(&query).ok_or(INVALID)?;
    let hidden = hidden_docs(hidden.unwrap_or_default()).ok_or(INVALID)?;

    tauri::async_runtime::spawn_blocking(move || {
        if !searchable(&app, space) {
            return Ok(vec![]);
        }

        similar(&app, space, &query, parent, &hidden)
    })
    .await
    .map_err(|_| "failed")?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit() -> Vec<f32> {
        vec![1.0 / (DIMENSIONS as f32).sqrt(); DIMENSIONS]
    }

    #[test]
    fn stored_vectors_of_the_wrong_size_are_ignored() {
        let wanted = unit();
        let stored = engine::vector_bytes(&wanted);

        assert!((score(&wanted, &stored).unwrap() - 1.0).abs() < 1e-4);
        assert!(score(&wanted, &stored[..stored.len() - 4]).is_none());
    }

    #[test]
    fn only_close_matches_above_the_floor_are_kept() {
        let wanted = unit();
        let stored = |id: i64, scale: f32, source: &str| PassageVector {
            id,
            source: source.into(),
            vector: engine::vector_bytes(&wanted.iter().map(|v| v * scale).collect::<Vec<_>>()),
        };

        let vectors = [
            stored(1, 0.80, "a/"),
            stored(2, 0.78, "a/"),
            stored(3, 0.74, "b/"),
            stored(4, 0.68, "c/"),
        ];

        assert_eq!(best_passages(&wanted, &vectors), vec![1, 3]);
        assert!(best_passages(&wanted, &[stored(5, 0.6, "d/")]).is_empty());
    }

    #[test]
    fn queries_are_checked_and_cleaned() {
        assert_eq!(
            search_query("  Arzt\u{0}termin\n "),
            Some("Arzt termin".into())
        );
        assert!(search_query("   ").is_none());
        assert!(search_query(&"a".repeat(QUERY_CHARS + 1)).is_none());
    }
}
