//! A structured decision's run: a prompt and typed questions, answered
//! with probabilities.
//!
//! The rules:
//!
//! 1. **The decision is said back first**, as one chunk, before
//!    anything else: that is the decision taken.
//! 2. **The answer is one chunk**: for every question, by its id, the
//!    probabilities and nothing else. The daemon works out the choice
//!    and the score from them.
//! 3. **The run ends after the answer.** Nothing is enqueued onto a
//!    decision's run.
//!
//! The scaffold reads nothing of the decision and answers every
//! question evenly. A real agent puts the decision's `content` and
//! each question's `instructions` to its model here.

use diverge_sdk::provider::endpoints::containers::agents::run::server::response::{AgenticLoopChunk, StructuredDecisionsResponseChunk, UserStructuredDecisionsChunk};
use diverge_sdk::shared::containers::structured_decisions::{Answer, Choice, Decision, Noul, Question, Score};
use indexmap::IndexMap;
use rust_decimal::Decimal;

use crate::chunks::Out;
use crate::claim::Claim;

/// One part in `parts`, as a probability.
fn even(parts: usize) -> Decimal {
    Decimal::ONE / Decimal::from(parts.max(1))
}

/// An answer to every question, by its id, each even. The rules:
///
/// 1. A `noul`, a yes or a no, is one half.
/// 2. A `choice` is a probability for every option, by its `value`.
/// 3. A `score` is a probability for every level, in order.
pub fn answers(questions: &[Question]) -> IndexMap<String, Answer> {
    questions
        .iter()
        .map(|question| {
            let answer = match question {
                Question::Noul { .. } => Answer::Noul(Noul { noul: even(2) }),
                Question::Choice { options, .. } => Answer::Choice(Choice { probabilities: options.iter().map(|option| (option.value.clone(), even(options.len()))).collect() }),
                Question::Score { levels, .. } => Answer::Score(Score { probabilities: vec![even(levels.len()); levels.len()] }),
            };
            (question.id().to_string(), answer)
        })
        .collect()
}

/// The run.
pub async fn run(claim: Claim, decision: Decision, out: Out) -> Option<()> {
    // Held for the run's life: one run at a time.
    let _claim = claim;
    let decisions = answers(&decision.questions);
    // Rule 1.
    out.say(AgenticLoopChunk::UserStructuredDecisions(UserStructuredDecisionsChunk { r#type: Default::default(), decision, meta: None })).await?;
    // Rule 2.
    out.say(AgenticLoopChunk::StructuredDecisionsResponse(StructuredDecisionsResponseChunk { r#type: Default::default(), decisions, meta: None })).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_question_is_answered_evenly() {
        let questions: Vec<Question> = serde_json::from_value(serde_json::json!([
            { "type": "noul", "id": "ship", "instructions": [] },
            { "type": "choice", "id": "colour", "instructions": [], "options": [{ "value": "red" }, { "value": "blue" }] },
            { "type": "score", "id": "quality", "instructions": [], "levels": [[], [], [], []] },
        ]))
        .expect("three questions");
        let answers = answers(&questions);
        assert_eq!(answers.keys().collect::<Vec<_>>(), ["ship", "colour", "quality"]);
        assert_eq!(serde_json::to_value(&answers).expect("JSON"), serde_json::json!({ "ship": { "noul": 0.5 }, "colour": { "probabilities": { "red": 0.5, "blue": 0.5 } }, "quality": { "probabilities": [0.25, 0.25, 0.25, 0.25] } }));
    }
}
