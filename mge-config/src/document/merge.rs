use toml_edit::{InlineTable, Item, TableLike, Value};

use super::separate_from_preceding_table;

/// Inserts `item` under `key`, reusing the template key's decoration so comments follow.
fn insert_with_template_decor(
    destination: &mut toml_edit::Table,
    template: Option<&toml_edit::Table>,
    key: &str,
    item: Item,
) {
    match template.and_then(|template| template.get_key_value(key)) {
        Some((template_key, _)) => destination.insert_formatted(template_key, item),
        None => destination.insert(key, item),
    };
}

pub(super) fn current_value_at_path(current: &toml_edit::Table, segments: &[&str]) -> Option<toml_edit::Value> {
    let (segment, remaining) = segments.split_first()?;
    current_value_from_item(current.get(segment)?, remaining)
}

fn current_value_from_item(item: &Item, segments: &[&str]) -> Option<toml_edit::Value> {
    if segments.is_empty() {
        return item.as_value().cloned();
    }
    if let Some(table) = item.as_table() {
        return current_value_at_path(table, segments);
    }
    current_value_from_inline(item.as_inline_table()?, segments)
}

fn current_value_from_inline(table: &toml_edit::InlineTable, segments: &[&str]) -> Option<toml_edit::Value> {
    let (segment, remaining) = segments.split_first()?;
    let value = table.get(segment)?;
    if remaining.is_empty() {
        Some(value.clone())
    } else {
        current_value_from_inline(value.as_inline_table()?, remaining)
    }
}

pub(super) fn force_value_into_table(destination: &mut toml_edit::Table, segments: &[&str], current: toml_edit::Value) {
    let Some((segment, remaining)) = segments.split_first() else {
        return;
    };
    if !remaining.is_empty() {
        if let Some(table) = destination.get_mut(segment).and_then(Item::as_table_mut) {
            force_value_into_table(table, remaining, current);
            return;
        }
        if let Some(table) = destination.get_mut(segment).and_then(Item::as_inline_table_mut) {
            force_value_into_inline(table, remaining, current);
            return;
        }
        destination.insert(segment, Item::Table(toml_edit::Table::new()));
        if let Some(table) = destination.get_mut(segment).and_then(Item::as_table_mut) {
            force_value_into_table(table, remaining, current);
        }
        return;
    }

    if let Some(destination_item) = destination.get_mut(segment) {
        let decor = destination_item.as_value().map(|value| value.decor().clone());
        *destination_item = Item::Value(current);
        if let (Some(decor), Some(value)) = (decor, destination_item.as_value_mut()) {
            *value.decor_mut() = decor;
        }
    } else {
        destination.insert(segment, Item::Value(current));
    }
}

fn force_value_into_inline(destination: &mut toml_edit::InlineTable, segments: &[&str], current: toml_edit::Value) {
    let Some((segment, remaining)) = segments.split_first() else {
        return;
    };
    if !remaining.is_empty() {
        if !destination.get(segment).is_some_and(|value| value.is_inline_table()) {
            destination.insert(
                (*segment).to_owned(),
                toml_edit::Value::InlineTable(toml_edit::InlineTable::new()),
            );
        }
        if let Some(table) = destination.get_mut(segment).and_then(toml_edit::Value::as_inline_table_mut) {
            force_value_into_inline(table, remaining, current);
        }
        return;
    }

    if let Some(destination_value) = destination.get_mut(segment) {
        let decor = destination_value.decor().clone();
        *destination_value = current;
        *destination_value.decor_mut() = decor;
    } else {
        destination.insert((*segment).to_owned(), current);
    }
}

/// Writes the entries that changed from `baseline` to `current` into `destination`.
///
/// An entry equal to its baseline is left alone, also when the destination leaves it out, so a
/// save never adds an entry that the file does not have (D284). A changed entry that the
/// destination lacks comes in alone, with the template's comment. A table that the destination
/// lacks comes in with its changed entries only, after every table that is already there.
pub(super) fn merge_changed_tables(
    destination: &mut toml_edit::Table,
    baseline: &dyn TableLike,
    current: &dyn TableLike,
    template: Option<&toml_edit::Table>,
    next: &mut isize,
) {
    for (key, current_item) in current.iter() {
        let baseline_item = baseline.get(key).unwrap_or(&Item::None);
        if same_item(baseline_item, current_item) {
            continue;
        }
        let template_item = template.and_then(|template| template.get(key));
        match destination.get_mut(key) {
            Some(destination_item) => merge_changed_item(destination_item, baseline_item, current_item, template_item, next),
            None => insert_changed_item(destination, template, key, baseline_item, current_item, next),
        }
    }

    for key in removed_keys(baseline, current) {
        destination.remove(&key);
    }
}

/// The keys that `baseline` has and `current` does not: settings that the player removed, such
/// as a cleared key remap. They leave the file too. The baseline holds schema keys only, so
/// `[generation]` and the entries that the schema does not know stay.
fn removed_keys(baseline: &dyn TableLike, current: &dyn TableLike) -> Vec<String> {
    baseline
        .iter()
        .map(|(key, _)| key)
        .filter(|key| current.get(key).is_none())
        .map(str::to_owned)
        .collect()
}

/// Inserts a changed entry that the destination lacks. A table of the template comes in as a
/// table with only its changed entries; any other entry comes in as its whole value.
fn insert_changed_item(
    destination: &mut toml_edit::Table,
    template: Option<&toml_edit::Table>,
    key: &str,
    baseline: &Item,
    current: &Item,
    next: &mut isize,
) {
    let template_item = template.and_then(|template| template.get(key));
    let (Some(template_table), Some(current_table)) = (template_item.and_then(Item::as_table), current.as_table_like())
    else {
        let mut item = current.clone();
        if let (Some(value), Some(template_value)) = (item.as_value_mut(), template_item.and_then(Item::as_value)) {
            *value.decor_mut() = template_value.decor().clone();
        }
        insert_with_template_decor(destination, template, key, item);
        return;
    };

    let mut changed = toml_edit::Table::new();
    *changed.decor_mut() = template_table.decor().clone();
    separate_from_preceding_table(&mut changed);
    // The header goes before the headers of its sub-tables, which the merge below numbers.
    changed.set_position(Some(*next));
    *next += 1;
    let no_baseline = toml_edit::Table::new();
    merge_changed_tables(
        &mut changed,
        baseline.as_table_like().unwrap_or(&no_baseline),
        current_table,
        Some(template_table),
        next,
    );
    // A table that holds only sub-tables needs no header of its own.
    let only_sub_tables = changed.iter().all(|(_, item)| item.is_table() || item.is_array_of_tables());
    changed.set_implicit(only_sub_tables);
    if !changed.is_empty() {
        insert_with_template_decor(destination, template, key, Item::Table(changed));
    }
}

fn merge_changed_item(destination: &mut Item, baseline: &Item, current: &Item, template: Option<&Item>, next: &mut isize) {
    if let Some(current_table) = current.as_table_like() {
        let no_baseline = toml_edit::Table::new();
        let baseline_table = baseline.as_table_like().unwrap_or(&no_baseline);
        if let Some(destination_table) = destination.as_table_mut() {
            merge_changed_tables(
                destination_table,
                baseline_table,
                current_table,
                template.and_then(Item::as_table),
                next,
            );
            return;
        }
        // The file writes this table inline: the changed entries go into it, and the
        // unchanged ones stay out.
        if let Some(destination_inline) = destination.as_inline_table_mut() {
            merge_into_inline(destination_inline, baseline_table, current_table);
            return;
        }
    }

    let decor = destination.as_value().map(|value| value.decor().clone());
    *destination = current.clone();
    if let (Some(decor), Some(value)) = (decor, destination.as_value_mut()) {
        *value.decor_mut() = decor;
    }
}

/// Writes the changed entries of a table into the inline table that the file has in its place.
fn merge_into_inline(destination: &mut InlineTable, baseline: &dyn TableLike, current: &dyn TableLike) {
    let no_baseline = toml_edit::Table::new();
    for (key, current_item) in current.iter() {
        let baseline_item = baseline.get(key).unwrap_or(&Item::None);
        if same_item(baseline_item, current_item) {
            continue;
        }
        let baseline_table = baseline_item.as_table_like().unwrap_or(&no_baseline);

        if let Some(existing) = destination.get_mut(key) {
            match (existing.as_inline_table_mut(), current_item.as_table_like()) {
                (Some(child), Some(current_child)) => merge_into_inline(child, baseline_table, current_child),
                _ => {
                    if let Ok(value) = current_item.clone().into_value() {
                        let decor = existing.decor().clone();
                        *existing = value;
                        *existing.decor_mut() = decor;
                    }
                }
            }
            continue;
        }

        let value = match current_item.as_table_like() {
            Some(current_child) => {
                let mut child = InlineTable::new();
                merge_into_inline(&mut child, baseline_table, current_child);
                Value::InlineTable(child)
            }
            None => match current_item.clone().into_value() {
                Ok(value) => value,
                Err(_) => continue,
            },
        };
        append_to_inline(destination, key, value);
    }

    for key in removed_keys(baseline, current) {
        destination.remove(&key);
    }
}

/// Appends an entry to an inline table, moving the space before its closing brace after it.
fn append_to_inline(destination: &mut InlineTable, key: &str, mut value: Value) {
    let closing_space = destination.iter_mut().last().and_then(|(_, last)| {
        let suffix = last.decor().suffix().cloned();
        last.decor_mut().set_suffix("");
        suffix
    });
    if let Some(closing_space) = closing_space {
        value.decor_mut().set_suffix(closing_space);
    }
    destination.insert(key, value);
}

fn same_item(left: &Item, right: &Item) -> bool {
    left.to_string() == right.to_string()
}
