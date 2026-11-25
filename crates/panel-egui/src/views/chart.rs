//! `view.chart`: a line, bar or scatter chart of numbers across items.
//!
//! Bound to items, the `x` prop names the field each item is labelled by
//! (what the item is called, when it names none) and `y` the number
//! fields plotted, one series each (the first number field an item holds,
//! when it names none). Items whose `x` is a number are plotted in its
//! order, so a line over the years runs from the first year to the last
//! whatever order the items were made in; a scatter chart then places
//! each mark at its `x` along the axis. A click on a mark is reported as
//! the key of the item it is of.
//!
//! An item worked out from others that holds `points` (pairs of numbers,
//! what an old panel's `tf.series_extract` step makes) is plotted as one
//! series of them.
//!
//! Bound to a CSV or TSV file, it plots the file's number columns over
//! its first column of words, as [`super::table_file`] reads them.
//!
//! With nothing to plot it says so, and what is missing: the list's own
//! hint while there are no items, and once there are some,
//! "Nothing to chart yet: no finding has an effect".

use egui::Ui;
use panel_spec::schema::humanize;
use panel_spec::slice::{ModelSlice, SliceItem};
use serde_json::Value;

use crate::fields::json_text;
use crate::states;
use crate::view::{ComponentState, Props, ViewComponent, ViewCx, ViewResponse};
use crate::views::item_title;

use super::chart_plot::{self as plot, Kind, Plot};

/// What a chart with no numbers says, before what is missing.
pub const NO_SERIES: &str = "Nothing to chart yet";

/// `view.chart`.
pub struct Chart;

/// What a chart plots.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Charted {
    /// What each point along the x axis is called.
    pub labels: Vec<String>,
    /// The named series, each a value for every label; `None` is a gap.
    pub series: Vec<(String, Vec<Option<f64>>)>,
    /// The item each point is of, by key, when it is of one.
    pub keys: Vec<Option<String>>,
    /// Where each point is along the x axis, when every one is a number.
    pub xs: Option<Vec<f64>>,
}

impl Charted {
    /// Whether it has any number to plot.
    pub fn has_numbers(&self) -> bool {
        let mut values = self.series.iter().flat_map(|(_, values)| values);
        values.any(Option::is_some)
    }
}

/// The one series of `item`'s `points`, pairs of an x and a y, named by
/// its `y`, when it is worked out from other items and holds some;
/// `None` for any other item.
pub fn from_points(item: &SliceItem) -> Option<Charted> {
    let points = item.fields.get("points").filter(|_| item.derived);
    let points = points.and_then(Value::as_array)?;
    let pairs: Vec<(&Value, f64, f64)> = points
        .iter()
        .filter_map(|point| {
            let x = point.get(0)?;
            Some((x, x.as_f64()?, point.get(1)?.as_f64()?))
        })
        .collect();
    let name = item.fields.get("y").map(json_text).unwrap_or_default();
    Some(Charted {
        labels: pairs.iter().map(|(said, _, _)| json_text(said)).collect(),
        series: vec![(name, pairs.iter().map(|(_, _, y)| Some(*y)).collect())],
        keys: vec![None; pairs.len()],
        xs: Some(pairs.iter().map(|(_, x, _)| *x).collect()),
    })
}

/// What `items` plot: `x` labels each (its name, with no `x`), and each
/// of `y` is a series (the first number field there is, with no `y`). In
/// the order of `x` when every item's is a number.
pub fn from_items(items: &[SliceItem], x: Option<&str>, y: &[String]) -> Charted {
    let at = |item: &SliceItem| x.and_then(|x| item.fields.get(x)).and_then(Value::as_f64);
    let mut placed: Vec<(&SliceItem, Option<f64>)> =
        items.iter().map(|item| (item, at(item))).collect();
    let numbered = !placed.is_empty() && placed.iter().all(|(_, at)| at.is_some());
    if numbered {
        placed.sort_by(|a, b| a.1.unwrap_or_default().total_cmp(&b.1.unwrap_or_default()));
    }
    let labels = placed
        .iter()
        .map(|(item, _)| match x {
            Some(field) => item.fields.get(field).map_or_else(String::new, json_text),
            None => item_title(item),
        })
        .collect();
    let numeric: Vec<String> = match y {
        [] => items
            .iter()
            .flat_map(|item| item.fields.iter())
            .find(|(_, value)| value.is_number())
            .map(|(name, _)| name.clone())
            .into_iter()
            .collect(),
        named => named.to_vec(),
    };
    let series = numeric
        .into_iter()
        .map(|name| {
            let values = placed
                .iter()
                .map(|(item, _)| item.fields.get(&name).and_then(Value::as_f64))
                .collect();
            (name, values)
        })
        .collect();
    Charted {
        labels,
        series,
        keys: placed
            .iter()
            .map(|(item, _)| Some(item.key.clone()))
            .collect(),
        xs: numbered.then(|| placed.iter().filter_map(|(_, at)| *at).collect()),
    }
}

/// What a chart of items of `kind` says while none of them holds a
/// number in any of the `y` fields: [`NO_SERIES`], and what is missing
/// ("no finding has an effect").
pub fn nothing(kind: &str, y: &[String]) -> String {
    let lower = |name: &str| humanize(name).to_lowercase();
    let wanted: Vec<String> = y
        .iter()
        .map(|name| states::with_article(&lower(name)))
        .collect();
    let what = match wanted.is_empty() {
        true => "a number".to_owned(),
        false => wanted.join(" or "),
    };
    format!("{NO_SERIES}: no {} has {what}", lower(kind))
}

/// What a chart of a file with no column of numbers says.
pub const NO_COLUMNS: &str = "Nothing to chart yet: the file has no column of numbers";

/// What the file in `slot` of `item` plots, a CSV or TSV read as
/// [`super::table_file`] reads it; else why it plots nothing.
fn from_file(ui: &Ui, cx: &ViewCx<'_>, item: &SliceItem, slot: &str) -> Result<Charted, String> {
    let part = item.parts.iter().find(|part| part.slot == slot);
    let read = part
        .filter(|part| crate::media::is_made(part))
        .and_then(|part| super::table_file::loaded(ui, cx.id, part, true));
    let Some(read) = read else {
        return Err(crate::media::NOT_MADE.to_owned());
    };
    super::table_file::charted(&read).ok_or_else(|| NO_COLUMNS.to_owned())
}

impl ViewComponent for Chart {
    fn id(&self) -> &'static str {
        "view.chart"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        props: &Props<'_>,
        _state: &mut ComponentState,
    ) -> ViewResponse {
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return ViewResponse::default();
        }
        let charted = match slice {
            ModelSlice::Collection { items } => {
                let Some(first) = items.first() else {
                    states::empty(ui, cx.theme, cx.empty_hint);
                    return ViewResponse::default();
                };
                let y = props.strings("y");
                let (x, kind) = (props.str("x"), cx.kind.unwrap_or(&first.kind));
                let charted = from_points(first).unwrap_or_else(|| from_items(items, x, &y));
                charted
                    .has_numbers()
                    .then_some(charted)
                    .ok_or_else(|| nothing(kind, &y))
            }
            ModelSlice::Asset { item, slot } => from_file(ui, cx, item, slot),
            _ => {
                states::unsupported(ui, cx.theme, self.id(), slice);
                return ViewResponse::default();
            }
        };
        let charted = match charted {
            Ok(charted) => charted,
            Err(why) => {
                states::empty(ui, cx.theme, &why);
                return ViewResponse::default();
            }
        };
        let Charted {
            labels,
            series,
            keys,
            xs,
        } = charted;
        let plot = Plot::new(Kind::parse(props.str("kind")), &labels, series).along(xs);
        if plot.names.len() > 1 {
            plot::legend(ui, cx.theme, &plot);
        }
        let hit = plot::draw(ui, cx.theme, &plot, plot::HEIGHT);
        let mut out = ViewResponse::default();
        if let Some(Some((_, index))) = hit {
            out.clicked = keys.get(index).cloned().flatten();
        }
        out
    }
}

#[cfg(test)]
mod tests;
