//! `view.chart`: a line, bar or scatter chart of named series.
//!
//! The data is a series value (`{"labels": [...], "series": [{"name",
//! "values"}]}`, what `tf.series_extract` makes), or items: the `x` prop
//! names the label field and `y` the number fields, one series each (the
//! first number field when none is named). A click on a mark is reported
//! as the key of the item at that label, when the data is items.

use egui::Ui;
use panel_spec::slice::{ModelSlice, SliceItem};
use serde_json::Value;

use crate::fields::json_text;
use crate::states;
use crate::view::{ComponentState, Props, ViewComponent, ViewCx, ViewResponse};
use crate::views::item_title;

use super::chart_plot::{self as plot, Kind, Plot};

/// What a chart with no numbers says.
pub const NO_SERIES: &str = "Nothing to chart yet";

/// The labels and the named series of a chart.
type Data = (Vec<String>, Vec<(String, Vec<Option<f64>>)>);

/// `view.chart`.
pub struct Chart;

/// The labels and series of a series value.
fn from_value(value: &Value) -> Option<Data> {
    let labels = value
        .get("labels")
        .and_then(Value::as_array)
        .map(|labels| labels.iter().map(json_text).collect())
        .unwrap_or_default();
    let series = value
        .get("series")
        .and_then(Value::as_array)?
        .iter()
        .map(|line| {
            let name = line.get("name").and_then(Value::as_str).unwrap_or_default();
            let values = line
                .get("values")
                .and_then(Value::as_array)
                .map(|values| values.iter().map(Value::as_f64).collect())
                .unwrap_or_default();
            (name.to_owned(), values)
        })
        .collect();
    Some((labels, series))
}

/// The labels and series of `items`: `x` labels each, each of `y` is a series.
fn from_items(items: &[SliceItem], x: Option<&str>, y: &[String]) -> Data {
    let labels = items
        .iter()
        .map(|item| match x {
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
            let values = items
                .iter()
                .map(|item| item.fields.get(&name).and_then(Value::as_f64))
                .collect();
            (name, values)
        })
        .collect();
    (labels, series)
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
        let (items, data) = match slice {
            ModelSlice::Value { value } => (&[][..], from_value(value)),
            ModelSlice::Collection { items } => (
                items.as_slice(),
                Some(from_items(items, props.str("x"), &props.strings("y"))),
            ),
            other => {
                states::unsupported(ui, cx.theme, self.id(), other);
                return ViewResponse::default();
            }
        };
        let Some((labels, series)) = data.filter(|(_, series)| !series.is_empty()) else {
            states::empty(ui, cx.theme, NO_SERIES);
            return ViewResponse::default();
        };
        let plot = Plot::new(Kind::parse(props.str("kind")), false, &labels, series);
        if plot.names.len() > 1 {
            plot::legend(ui, cx.theme, &plot);
        }
        let hit = plot::draw(ui, cx.theme, &plot, plot::HEIGHT);
        let mut out = ViewResponse::default();
        if let Some(Some((_, index))) = hit {
            out.clicked = items.get(index).map(|item| item.key.clone());
        }
        out
    }
}

#[cfg(test)]
mod tests;
