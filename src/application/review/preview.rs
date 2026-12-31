use super::*;
use crate::state::AppState;
use serde_json::json;
pub async fn probe(state: &AppState, cfg: &ReviewConfig) -> Result<(), AppError> {
    let mut trial = Round::new(&state.runtime.review, "[preview]", cfg, Profile::General);
    for e in [&cfg.primary]
        .into_iter()
        .chain(cfg.fallback.iter())
        .chain(cfg.media.iter())
    {
        trial.remaining = cfg.max_calls;
        let start = Instant::now();
        let result = trial
            .provider(
                e,
                &[input::Item::text("user", "Classify a short greeting.")],
                None,
            )
            .await;
        state
            .runtime
            .review
            .finish("[preview]", &trial.reviewer, result, start, false, false);
        result.map_err(failure)?;
    }
    Ok(())
}

pub async fn preview_sample(
    state: &AppState,
    cfg: &ReviewConfig,
    profile: Profile,
    sample: String,
) -> Result<Value, AppError> {
    let start = Instant::now();
    let items = input::prepare(&json!({"prompt":sample}), false, false, cfg.redaction).map_err(failure)?;
    let mut round = Round::new(&state.runtime.review, "[preview]", &cfg, profile);
    let result = round.run(&items, None).await;
    state
        .runtime
        .review
        .finish("[preview]", &round.reviewer, result, start, round.fallback, false);
    Ok(
        json!({"verdict":result.map_err(failure)?,"reviewer":round.reviewer,"duration_ms":start.elapsed().as_millis()}),
    )
}
