//! A proposal's draft spec, checked before it is kept and drawn.
//!
//! The draft is held to what a built panel is held to (the catalog, the
//! model, the buttons' agents, a page it shows), so what the user agrees
//! to is a panel that can be built. One thing differs: the model it is
//! checked against is the project's with what the proposal's brief says is
//! made first laid over it ([`Proposed`]): a kind, an item or a command a
//! need lists can be bound as if it were there, since it will be by the
//! time the panel is built. Until then it is drawn empty.

use std::collections::BTreeMap;

use panel_spec::PanelError;
use panel_spec::catalog::Catalog;
use panel_spec::model::{KindInfo, ModelInfo};
use panel_spec::shape::Shape;
use polywright_core::kind::COMMAND;
use polywright_core::panel_proposal::{FieldSketch, NeedFirst, PanelProposal};

use super::brief::command_key;
use crate::known_agents::KnownAgents;
use crate::service::Service;

/// What a draft written before its proposal is told.
pub(crate) const BRIEF_FIRST: &str = "Call set_proposal first: the draft is checked against \
    what the proposal says the panel is and what the project gets first.";

/// What a draft that doesn't pass is sent back under.
pub(crate) const FIX_DRAFT: &str = "The draft wasn't kept. Make each of these edits and call \
    draft_panel again with the whole spec:";

/// What a draft that passed but could not be written says, before why.
pub(crate) const NOT_KEPT: &str = "The draft passed the check, but PolyWright couldn't keep it: ";

/// What a draft that passed says: which draft it is, then the check's
/// `notes`, which never hold it back.
pub(crate) fn passed(revision: u32, notes: &[String]) -> String {
    let mut said = format!(
        "The draft passed the check and is drawn for the user (draft {revision}). Say in a \
         sentence or two what you proposed or changed."
    );
    if !notes.is_empty() {
        said.push_str(&format!(
            "\nNotes, for your next draft:\n- {}",
            notes.join("\n- ")
        ));
    }
    said
}

/// The shape a field a proposal sketches `holds`: text, a number, a
/// boolean, an enum's choices (`a|b|c`), or anything when it says
/// something else.
pub(crate) fn field_shape(holds: &str) -> Shape {
    let holds = holds.trim();
    match holds {
        "text" => Shape::Text,
        "number" | "integer" => Shape::Number,
        "boolean" => Shape::Bool,
        choices if choices.contains('|') => Shape::Enum(
            choices
                .split('|')
                .map(|choice| choice.trim().to_owned())
                .filter(|choice| !choice.is_empty())
                .collect(),
        ),
        _ => Shape::Any,
    }
}

/// A kind a proposal sketches with `fields`, as a model has it: its
/// values by name, with the name every sketched kind is given
/// ([`super::needs::sketched_kind`]), and its links.
pub(crate) fn sketched_info(fields: &[FieldSketch]) -> KindInfo {
    let named = fields
        .iter()
        .any(|field| super::needs::NAMES.contains(&field.name.as_str()));
    let name = (!named).then(|| (super::needs::NAMES[0].to_owned(), Shape::Text));
    let record = fields
        .iter()
        .filter(|field| field.link().is_none())
        .map(|FieldSketch { name, holds, .. }| (name.clone(), field_shape(holds)));
    let info = KindInfo::new(Shape::Record(name.into_iter().chain(record).collect()));
    fields
        .iter()
        .filter_map(|field| Some((&field.name, field.link()?.0)))
        .fold(info, |info, (name, kind)| info.link(name, Some(kind)))
}

/// A model with what a proposal's needs make laid over it: their kinds,
/// items and commands are there, as they will be once the panel is built.
pub(crate) struct Proposed<'a> {
    /// The model asked everything else.
    model: &'a dyn ModelInfo,
    /// The kinds the needs make, by id.
    kinds: BTreeMap<String, KindInfo>,
    /// The items the needs make, by key, each with its kind.
    items: BTreeMap<String, String>,
}

impl<'a> Proposed<'a> {
    /// `model` with what `needs` make.
    pub(crate) fn new(model: &'a dyn ModelInfo, needs: &[NeedFirst]) -> Self {
        let mut kinds = BTreeMap::new();
        let mut items = BTreeMap::new();
        for need in needs {
            match need {
                NeedFirst::Kind { id, fields, .. } => {
                    kinds.insert(id.clone(), sketched_info(fields));
                }
                NeedFirst::Items {
                    kind,
                    items: wanted,
                    ..
                } => {
                    for item in wanted {
                        items.insert(format!("{kind}/{}", item.id), kind.clone());
                    }
                }
                NeedFirst::Command { id, .. } => {
                    items.insert(command_key(id), COMMAND.to_owned());
                }
                NeedFirst::LiveView { .. } | NeedFirst::Task { .. } => {}
            }
        }
        Self {
            model,
            kinds,
            items,
        }
    }
}

impl ModelInfo for Proposed<'_> {
    fn kind(&self, id: &str) -> Option<KindInfo> {
        self.kinds.get(id).cloned().or_else(|| self.model.kind(id))
    }

    fn kind_ids(&self) -> Vec<String> {
        let mut ids = self.model.kind_ids();
        ids.extend(self.kinds.keys().cloned());
        ids
    }

    fn item_kind(&self, key: &str) -> Option<String> {
        self.items
            .get(key)
            .cloned()
            .or_else(|| self.model.item_kind(key))
    }

    fn item_keys(&self) -> Vec<String> {
        let mut keys = self.model.item_keys();
        keys.extend(self.items.keys().cloned());
        keys
    }

    fn panels(&self) -> Vec<(String, String)> {
        self.model.panels()
    }

    fn agents(&self) -> Option<Vec<String>> {
        self.model.agents()
    }

    fn item_part_mime(&self, key: &str, slot: &str) -> Option<String> {
        self.model.item_part_mime(key, slot)
    }

    fn agent_kinds(&self, id: &str) -> Option<panel_spec::AgentKinds> {
        self.model.agent_kinds(id)
    }

    fn file_part(&self, path: &str) -> Option<(String, String)> {
        self.model.file_part(path)
    }
}

impl Service {
    /// Check `text`, the draft spec written for `proposal`: the check's
    /// notes when it passes, else every problem with the edit that fixes
    /// it, as the proposer is told.
    pub(crate) fn check_draft(
        &self,
        proposal: &PanelProposal,
        text: &str,
    ) -> Result<Vec<String>, String> {
        let brief = proposal
            .brief
            .as_ref()
            .ok_or_else(|| BRIEF_FIRST.to_string())?;
        let refused = |errors: Vec<PanelError>| {
            let lines: Vec<String> = errors.iter().map(PanelError::to_string).collect();
            format!("{FIX_DRAFT}\n- {}", lines.join("\n- "))
        };
        let spec = match panel_spec::yaml::parse_panel(text) {
            Ok(spec) => spec,
            Err(error) => return Err(refused(crate::spec_fixes::coach(None, vec![error]))),
        };
        let agents = KnownAgents::new(self.model(), self.button_agents());
        let mut needs = brief.needs_first.clone();
        needs.extend(self.needs_beside(proposal));
        let model = Proposed::new(&agents, &needs);
        let catalog = Catalog::builtin();
        let options = panel_spec::ValidateOptions {
            writing: true,
            ..Default::default()
        };
        let mut found = panel_spec::validate_all(&spec, &catalog, &model, &options);
        // A page it shows is one the project has.
        let places = [self.project.root.as_path()];
        found.extend(crate::run_docs::page_errors(&spec, &catalog, &places));
        let found = crate::spec_fixes::coach(Some(&spec), found);
        let (errors, notes): (Vec<PanelError>, Vec<PanelError>) =
            found.into_iter().partition(PanelError::is_error);
        let mut lines: Vec<String> = errors.iter().map(PanelError::to_string).collect();
        if spec.panel_id != brief.panel_id {
            lines.push(format!(
                "panel_id: the proposal's panel is {}, and the draft's is {}; use the \
                 proposal's.",
                brief.panel_id, spec.panel_id
            ));
        }
        // What the proposal says the panel is for must be in its draft.
        let placed = || spec.components.iter().chain(&spec.header);
        if let Some(main) = &brief.main
            && !placed().any(|placed| placed.component.as_deref() == Some(&main.component))
        {
            lines.push(format!(
                "the draft has no {}, which the proposal says the panel is for ({}); add it, \
                 in the panel's largest area.",
                main.component, main.what
            ));
        }
        match lines.is_empty() {
            true => Ok(notes.iter().map(PanelError::to_string).collect()),
            false => Err(format!("{FIX_DRAFT}\n- {}", lines.join("\n- "))),
        }
    }
}
