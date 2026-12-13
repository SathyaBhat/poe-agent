//! Classifies patch-notes change lines into [`PatchChange`]s.
//!
//! Lines go to a [`ChangeClassifier`] in batches. Deterministic code around it checks the output:
//! every line must come back exactly once, and entity names must appear in the line, its parent
//! bullets or its section path, so the model can't invent entities. Lines missing after one retry
//! and dropped entities go in the [`ExtractionReport`].

use std::collections::HashMap;

use async_trait::async_trait;
use poe_core::patch::{ChangeKind, Direction, Entity, PatchChange};
use poe_sources::patch_sections::Section;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use strands::{Agent, InvokeOptions, ModelSource};

use crate::{AgentError, TokenUsage};

/// Lines per model call.
pub const DEFAULT_BATCH_SIZE: usize = 40;

/// A change line to classify, with its context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineInput {
    /// Position in the extraction input; the classifier echoes it back.
    pub id: usize,
    pub section_path: Vec<String>,
    pub parents: Vec<String>,
    pub text: String,
}

/// The classification of one line, as the model returns it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LineClassification {
    /// The id in brackets before the line.
    pub id: usize,
    /// Named entities the line changes. Empty when it names none.
    pub entities: Vec<Entity>,
    pub kind: ChangeKind,
    /// Before choosing the direction: each value or behaviour that changed, as `old -> new`, and
    /// whether that part is better or worse for a player using the entity. Short, one item per
    /// part.
    pub comparison: Vec<String>,
    pub direction: Direction,
    /// One sentence restating the change, keeping the numbers from the line.
    pub summary: String,
}

/// Structured output of one model call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ClassifiedBatch {
    /// One entry per input line.
    pub lines: Vec<LineClassification>,
}

/// Classifies a batch of lines. Implemented on Strands by [`StrandsClassifier`].
#[async_trait]
pub trait ChangeClassifier: Send {
    async fn classify(
        &mut self,
        lines: &[LineInput],
    ) -> Result<(ClassifiedBatch, TokenUsage), AgentError>;
}

/// A line that could not be classified.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnclassifiedLine {
    pub section_path: Vec<String>,
    pub text: String,
    pub reason: String,
}

/// An entity the model named that does not appear in the line's text or context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DroppedEntity {
    pub name: String,
    pub raw_line: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ExtractionReport {
    pub lines_in: usize,
    pub classified: usize,
    pub model_calls: usize,
    pub unclassified: Vec<UnclassifiedLine>,
    pub dropped_entities: Vec<DroppedEntity>,
    /// Errors from failed model calls, in order.
    pub errors: Vec<String>,
    #[serde(skip)]
    pub usage: TokenUsage,
}

impl ExtractionReport {
    /// True when every line was classified.
    pub fn is_complete(&self) -> bool {
        self.unclassified.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extraction {
    /// Classified lines, in input order.
    pub changes: Vec<PatchChange>,
    pub report: ExtractionReport,
}

/// The change lines of `sections` as [`LineInput`]s, in document order.
pub fn lines_of(sections: &[Section]) -> Vec<LineInput> {
    sections
        .iter()
        .flat_map(|section| {
            section.changes.iter().map(move |change| {
                let mut path = section.path.clone();
                path.extend(change.group.clone());
                (path, change)
            })
        })
        .enumerate()
        .map(|(id, (section_path, change))| LineInput {
            id,
            section_path,
            parents: change.parents.clone(),
            text: change.text.clone(),
        })
        .collect()
}

/// Classifies `lines` in batches of `batch_size`, retrying lines that are missing once.
///
/// Line ids must be unique. Never fails: failed calls and missing lines go in the report.
pub async fn extract(
    classifier: &mut dyn ChangeClassifier,
    lines: &[LineInput],
    batch_size: usize,
) -> Extraction {
    let batch_size = batch_size.max(1);
    let mut report = ExtractionReport {
        lines_in: lines.len(),
        ..ExtractionReport::default()
    };
    let by_id: HashMap<usize, &LineInput> = lines.iter().map(|line| (line.id, line)).collect();
    let mut results: HashMap<usize, LineClassification> = HashMap::new();
    let mut last_error: HashMap<usize, String> = HashMap::new();

    let mut pending: Vec<&LineInput> = lines.iter().collect();
    for _attempt in 0..2 {
        for batch in pending.chunks(batch_size) {
            let batch: Vec<LineInput> = batch.iter().map(|&line| line.clone()).collect();
            report.model_calls += 1;
            match classifier.classify(&batch).await {
                Ok((output, usage)) => {
                    add_usage(&mut report.usage, usage);
                    for line in output.lines {
                        if by_id.contains_key(&line.id) && !results.contains_key(&line.id) {
                            results.insert(line.id, line);
                        }
                    }
                    for line in &batch {
                        last_error
                            .entry(line.id)
                            .or_insert_with(|| "not in the model output".to_owned());
                    }
                }
                Err(error) => {
                    let message = error.to_string();
                    tracing::warn!(lines = batch.len(), error = %message, "classifying a batch failed");
                    for line in &batch {
                        last_error.insert(line.id, message.clone());
                    }
                    report.errors.push(message);
                }
            }
        }
        pending.retain(|line| !results.contains_key(&line.id));
        if pending.is_empty() {
            break;
        }
    }

    let mut changes = Vec::with_capacity(results.len());
    for line in lines {
        let Some(classified) = results.remove(&line.id) else {
            report.unclassified.push(UnclassifiedLine {
                section_path: line.section_path.clone(),
                text: line.text.clone(),
                reason: last_error.remove(&line.id).unwrap_or_default(),
            });
            continue;
        };
        changes.push(to_change(line, classified, &mut report.dropped_entities));
    }
    report.classified = changes.len();
    Extraction { changes, report }
}

fn to_change(
    line: &LineInput,
    classified: LineClassification,
    dropped: &mut Vec<DroppedEntity>,
) -> PatchChange {
    let context = normalize(&format!(
        "{}\n{}\n{}",
        line.text,
        line.parents.join("\n"),
        line.section_path.join("\n")
    ));
    let mut entities: Vec<Entity> = Vec::new();
    for mut entity in classified.entities {
        entity.name = entity.name.trim().trim_end_matches(':').trim().to_owned();
        if entity.name.is_empty() || entities.contains(&entity) {
            continue;
        }
        if context.contains(&normalize(&entity.name)) {
            entities.push(entity);
        } else {
            dropped.push(DroppedEntity {
                name: entity.name,
                raw_line: line.text.clone(),
            });
        }
    }
    PatchChange {
        section_path: line.section_path.clone(),
        parents: line.parents.clone(),
        raw_line: line.text.clone(),
        entities,
        kind: classified.kind,
        direction: classified.direction,
        summary: classified.summary,
    }
}

/// Lowercases and unifies apostrophes and quotes, so "Ruzhan’s" matches "Ruzhan's".
fn normalize(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{2018}' | '\u{2019}' | '`' => '\'',
            '\u{201C}' | '\u{201D}' => '"',
            c => c,
        })
        .collect::<String>()
        .to_lowercase()
}

fn add_usage(total: &mut TokenUsage, usage: TokenUsage) {
    total.input += usage.input;
    total.output += usage.output;
    total.total += usage.total;
    total.cache_read += usage.cache_read;
    total.cache_write += usage.cache_write;
}

const SYSTEM_PROMPT: &str = "\
You classify lines from Path of Exile 2 patch notes. Each line is shown as `[id] text`, under its \
section headings and, when nested, the bullet it sits under (`Under:`). Return one entry per line, \
with the same id.

- entities: the named skills, supports, ascendancy passives, passive nodes, unique items, item \
bases, mechanics, monsters or features the line changes, named exactly as written. Use the \
`Under:` bullet when the line itself doesn't name the thing, as in a list of changes under \
\"Reworked Unique item: X\". Leave it empty when nothing is named.
- kind and direction: follow the schema descriptions. Judge direction for a player who uses the \
entity, comparing the new values with the `(previously ...)` ones:
  - buff: higher damage, duration, chance or defence; lower cost, cast time or cooldown; a limit \
loosened; an extra bonus added to an existing one; less damage taken; a downside removed; a bug \
fix that makes something work as intended.
  - nerf: the opposite of a buff, or the entity removed or no longer obtainable.
  - mixed: only when the comparison has at least one better part and at least one worse part, \
such as one bonus replaced by a different one. If every part is better it is a buff; if every \
part is worse it is a nerf, however many parts there are.
  - neutral: new content, renames, clarifications and interface changes.
  - unclear: only when the line has no values or behaviour to compare.
- summary: one plain sentence restating the change with its numbers. Don't add facts that are not \
in the line.";

/// [`ChangeClassifier`] on a Strands agent. Each batch starts a fresh conversation.
pub struct StrandsClassifier {
    agent: Agent,
}

impl StrandsClassifier {
    pub fn new(model: impl Into<ModelSource>) -> Result<Self, AgentError> {
        let agent = Agent::builder()
            .model(model)
            .system_prompt(SYSTEM_PROMPT)
            .printer(false)
            .build()?;
        Ok(Self { agent })
    }
}

#[async_trait]
impl ChangeClassifier for StrandsClassifier {
    async fn classify(
        &mut self,
        lines: &[LineInput],
    ) -> Result<(ClassifiedBatch, TokenUsage), AgentError> {
        self.agent.messages_mut().clear();
        let result = self
            .agent
            .invoke_with(
                render(lines),
                InvokeOptions::default().structured_output_schema::<ClassifiedBatch>(),
            )
            .await?;
        let batch = result.structured_output::<ClassifiedBatch>()?;
        Ok((batch, crate::strands_agent::usage_of(&result)))
    }
}

/// Renders lines grouped under their section headings.
fn render(lines: &[LineInput]) -> String {
    let mut out = String::new();
    let mut current: Option<&[String]> = None;
    for line in lines {
        if current != Some(line.section_path.as_slice()) {
            out.push_str("\n## ");
            out.push_str(&line.section_path.join(" > "));
            out.push('\n');
            current = Some(&line.section_path);
        }
        if let Some(parent) = line.parents.last() {
            out.push_str("Under: ");
            out.push_str(parent);
            out.push('\n');
        }
        out.push_str(&format!("[{}] {}\n", line.id, line.text));
    }
    out
}

#[cfg(test)]
mod tests {
    use poe_core::patch::EntityKind;

    use super::*;

    fn line(id: usize, text: &str) -> LineInput {
        LineInput {
            id,
            section_path: vec!["Skill Changes".into()],
            parents: vec![],
            text: text.into(),
        }
    }

    fn classified(id: usize, name: &str) -> LineClassification {
        LineClassification {
            id,
            entities: vec![Entity {
                name: name.into(),
                kind: EntityKind::Skill,
            }],
            kind: ChangeKind::Changed,
            comparison: vec![],
            direction: Direction::Buff,
            summary: "s".into(),
        }
    }

    type Answer =
        Box<dyn FnMut(&[LineInput]) -> Result<Vec<LineClassification>, AgentError> + Send>;

    /// Answers from a script and records the ids of each batch.
    struct Scripted {
        answer: Answer,
        batches: Vec<Vec<usize>>,
    }

    #[async_trait]
    impl ChangeClassifier for Scripted {
        async fn classify(
            &mut self,
            lines: &[LineInput],
        ) -> Result<(ClassifiedBatch, TokenUsage), AgentError> {
            self.batches.push(lines.iter().map(|l| l.id).collect());
            let lines = (self.answer)(lines)?;
            let usage = TokenUsage {
                input: 10,
                output: 5,
                total: 15,
                ..TokenUsage::default()
            };
            Ok((ClassifiedBatch { lines }, usage))
        }
    }

    #[tokio::test]
    async fn batches_retries_missing_lines_once_and_reports_the_rest() {
        let lines: Vec<LineInput> = (0..5)
            .map(|id| line(id, &format!("Skill{id}: more damage")))
            .collect();
        let mut classifier = Scripted {
            // Line 3 is skipped on the first pass and line 4 always.
            answer: Box::new({
                let mut calls = 0;
                move |batch| {
                    calls += 1;
                    Ok(batch
                        .iter()
                        .filter(|l| l.id != 4 && (l.id != 3 || calls > 2))
                        .map(|l| classified(l.id, &format!("Skill{}", l.id)))
                        .collect())
                }
            }),
            batches: vec![],
        };

        let out = extract(&mut classifier, &lines, 2).await;

        assert_eq!(
            classifier.batches,
            [vec![0, 1], vec![2, 3], vec![4], vec![3, 4]]
        );
        assert_eq!(out.changes.len(), 4);
        assert_eq!(out.changes[3].raw_line, "Skill3: more damage");
        assert_eq!(out.report.classified, 4);
        assert_eq!(out.report.model_calls, 4);
        assert_eq!(out.report.usage.total, 60);
        assert_eq!(out.report.unclassified.len(), 1);
        assert_eq!(out.report.unclassified[0].text, "Skill4: more damage");
        assert_eq!(out.report.unclassified[0].reason, "not in the model output");
    }

    #[tokio::test]
    async fn failed_calls_are_reported_with_their_error() {
        let lines = vec![line(0, "Comet: slower")];
        let mut classifier = Scripted {
            answer: Box::new(|_| Err(AgentError::NoResult)),
            batches: vec![],
        };
        let out = extract(&mut classifier, &lines, 10).await;
        assert!(out.changes.is_empty());
        assert_eq!(out.report.errors.len(), 2);
        assert_eq!(
            out.report.unclassified[0].reason,
            AgentError::NoResult.to_string()
        );
    }

    #[tokio::test]
    async fn drops_entities_not_in_the_line_or_its_context() {
        let mut input = line(0, "Now has 20% more Area of Effect.");
        input.parents = vec!["Reworked Unique item: Ruzhan’s Fang.".into()];
        let mut classifier = Scripted {
            answer: Box::new(|_| {
                let mut c = classified(0, "Ruzhan's Fang:");
                c.entities.push(Entity {
                    name: "Fireball".into(),
                    kind: EntityKind::Skill,
                });
                c.entities.push(Entity {
                    name: "Skill Changes".into(),
                    kind: EntityKind::Other,
                });
                Ok(vec![c])
            }),
            batches: vec![],
        };
        let out = extract(&mut classifier, &[input], 10).await;
        let names: Vec<&str> = out.changes[0]
            .entities
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert_eq!(names, ["Ruzhan's Fang", "Skill Changes"]);
        assert_eq!(out.report.dropped_entities[0].name, "Fireball");
    }

    #[test]
    fn render_groups_lines_under_headings() {
        let mut a = line(0, "A: x");
        a.parents = vec!["Reworked Unique item: X.".into()];
        let b = line(1, "B: y");
        let mut c = line(2, "C: z");
        c.section_path = vec!["Item Changes".into()];
        assert_eq!(
            render(&[a, b, c]),
            "\n## Skill Changes\nUnder: Reworked Unique item: X.\n[0] A: x\n[1] B: y\n\n## Item Changes\n[2] C: z\n"
        );
    }

    #[test]
    fn classifier_schema_lists_the_enum_values() {
        let schema =
            serde_json::to_string(&strands::tools::schema_for::<ClassifiedBatch>()).unwrap();
        for value in ["unique_item", "reworked", "unclear", "mixed"] {
            assert!(schema.contains(value), "{value} missing from {schema}");
        }
    }
}
