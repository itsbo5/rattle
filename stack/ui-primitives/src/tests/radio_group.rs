use super::{attr, with_role};
use crate::radio_group::RadioGroup;
use crate::{Key, Target};
use ui::a11y::{focus_order, tree, Role};

fn sizes() -> RadioGroup {
    RadioGroup::new(
        "size",
        &[("Small", false), ("Medium", true), ("Large", false), ("Extra Large", false)],
    )
}

#[test]
fn right_and_down_go_forward_and_left_and_up_go_back_skipping_disabled() {
    let mut group = RadioGroup::new("size", &[("Small", false), ("Medium", true), ("Large", false)]);
    assert_eq!(group.selected(), None);

    let reply = group.key(Key::Right);
    assert_eq!((reply.focus, reply.chose), (Some(Target::Item(2)), Some(2)), "Medium is disabled");
    assert_eq!(group.key(Key::Down).chose, Some(0), "Down wraps from last to first");
    assert_eq!(group.key(Key::Up).chose, Some(2), "Up wraps from first to last");
    assert_eq!(group.key(Key::Left).chose, Some(0), "Left skips disabled Medium");
    assert_eq!(group.key(Key::End).chose, Some(2));
    assert_eq!(group.key(Key::Home).chose, Some(0));
    assert_eq!(group.select(1).chose, None, "a disabled radio cannot be clicked");
    assert_eq!(group.selected(), Some(0));
}

#[test]
fn space_selects_the_focused_item_when_nothing_was_selected() {
    let mut group = RadioGroup::new("size", &[("Small", true), ("Medium", false), ("Large", false)]);
    assert_eq!(group.selected(), None);

    let view = group.view("Size").unwrap();
    let radios = with_role(&view, Role::Radio);
    assert_eq!(
        radios.iter().map(|node| node.states.checked).collect::<Vec<_>>(),
        [Some(false), Some(false), Some(false)],
        "nothing is checked at first"
    );
    assert_eq!(
        focus_order(&view),
        vec![radios[1].path.clone()],
        "first enabled item takes Tab when nothing is selected"
    );

    let reply = group.key(Key::Space);
    assert_eq!((reply.focus, reply.chose), (Some(Target::Item(1)), Some(1)));
    assert_eq!(group.selected(), Some(1));
}

#[test]
fn the_tree_has_a_labeled_radiogroup_and_checked_state_and_tab_stop() {
    let mut group = sizes();
    group.key(Key::Up);
    let view = group.view("Size").unwrap();
    assert!(ui::a11y::check(&view).is_empty());

    let root = tree(&view);
    assert_eq!(root.role, Role::Other("radiogroup".to_string()));
    assert_eq!(root.name, "Size");

    let radios = with_role(&view, Role::Radio);
    assert_eq!(radios.len(), 4);
    assert!(radios[1].states.disabled);
    assert_eq!(
        radios.iter().map(|node| node.states.checked).collect::<Vec<_>>(),
        [Some(false), Some(false), Some(false), Some(true)]
    );
    assert_eq!(attr(&view, &radios[3].path, "data-state"), Some("checked".to_string()));
    assert_eq!(attr(&view, &radios[0].path, "data-state"), Some("unchecked".to_string()));
    assert_eq!(
        focus_order(&view),
        vec![radios[3].path.clone()],
        "only the selected radio takes Tab"
    );
}

#[test]
fn no_radio_takes_tab_or_space_when_all_are_disabled() {
    let mut group = RadioGroup::new("size", &[("Small", true), ("Large", true)]);
    assert_eq!(group.key(Key::Space).chose, None);
    assert_eq!(group.key(Key::Right).chose, None);
    assert_eq!(group.selected(), None);

    let view = group.view("Size").unwrap();
    let radios = with_role(&view, Role::Radio);
    assert_eq!(radios.len(), 2);
    assert!(radios.iter().all(|node| node.states.disabled && node.states.checked == Some(false)));
    assert!(focus_order(&view).is_empty());
}
