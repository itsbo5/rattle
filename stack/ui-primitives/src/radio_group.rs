//! A radio group: one item may be selected at a time, and nothing has
//! to be selected at first. Right and Down select the next enabled item,
//! Left and Up the previous one, going round the ends; Home and End jump
//! to the first and last. Space selects the focused item. Only the
//! selected item (or the first enabled item when nothing is selected)
//! takes Tab; disabled items are announced and skipped.

use crate::part::{bool_text, Part};
use crate::roving::{first, step, Orientation};
use crate::{Key, Reply, Target};
use ui::element::{BuildError, Element};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RadioGroup {
    id: String,
    labels: Vec<String>,
    disabled: Vec<bool>,
    selected: Option<usize>,
    focused: Option<usize>,
}

impl RadioGroup {
    /// A radio group with `items` (label, disabled) and nothing selected.
    pub fn new(id: &str, items: &[(&str, bool)]) -> RadioGroup {
        let disabled: Vec<bool> = items.iter().map(|(_, disabled)| *disabled).collect();
        RadioGroup {
            id: id.to_string(),
            labels: items.iter().map(|(label, _)| label.to_string()).collect(),
            selected: None,
            focused: first(&disabled),
            disabled,
        }
    }

    /// The selected item index, or `None` when nothing is selected.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// An item was clicked or chosen: selected unless disabled.
    pub fn select(&mut self, item: usize) -> Reply {
        if self.disabled.get(item) != Some(&false) {
            return Reply::default();
        }
        self.selected = Some(item);
        self.focused = Some(item);
        Reply { focus: Some(Target::Item(item)), chose: Some(item) }
    }

    pub fn key(&mut self, key: Key) -> Reply {
        if key == Key::Space {
            return match self.focused {
                Some(item) => self.select(item),
                None => Reply::default(),
            };
        }
        let Some(anchor) = self.focused.or(self.selected) else {
            return Reply::default();
        };
        let next = step(&self.disabled, anchor, key, Orientation::Horizontal, true)
            .or_else(|| step(&self.disabled, anchor, key, Orientation::Vertical, true));
        match next {
            Some(item) => self.select(item),
            None => Reply::default(),
        }
    }

    /// The radio group, named `label`.
    pub fn view(&self, label: &str) -> Result<Element, BuildError> {
        let selected = self.selected.filter(|&at| self.disabled.get(at) == Some(&false));
        let tab_stop = selected
            .or_else(|| self.focused.filter(|&at| self.disabled.get(at) == Some(&false)))
            .or_else(|| first(&self.disabled));
        let items = self.labels.iter().enumerate().map(|(at, text)| {
            let checked = selected == Some(at);
            let focusable = tab_stop == Some(at);
            Part::new("button", "item")
                .attr("type", "button")
                .attr("role", "radio")
                .attr("id", format!("{}-radio-{at}", self.id))
                .attr("aria-checked", bool_text(checked))
                .attr("tabindex", if focusable { "0" } else { "-1" })
                .attr_if(self.disabled[at], "aria-disabled", "true")
                .attr("data-state", if checked { "checked" } else { "unchecked" })
                .text(text)
                .build()
        });
        Part::new("div", "root")
            .attr("role", "radiogroup")
            .attr("aria-label", label)
            .children(items)
            .build()
    }
}
