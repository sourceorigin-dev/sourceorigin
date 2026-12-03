//! Charts drawn as SVG on the server: they need no script, so no exception to
//! the Content-Security-Policy. Hovering a time on a line chart shows its
//! crosshair and a readout of every series' value there, in CSS alone; the
//! chart's frame, focused, shows the latest. Every chart of several series has
//! a legend, and every chart shows its numbers as a table too, which keyboard
//! and screen-reader users read instead of the hover. Series colors are the
//! `--series-*` tokens, which the light and dark themes each set; a second line
//! in one plot is dashed too, for whoever can't tell them apart. A drawing
//! scrolls sideways in its frame on a narrow screen, so the frame takes the
//! keyboard's focus; the drawing inside names the chart.

use std::fmt::Write as _;
use topcoat::{
    Result,
    view::{View, component, view},
};

/// One mark: its label, on the axis, in its tooltip and in the table, and its
/// value.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    /// Such as `14:00`.
    pub label: String,
    /// Its value.
    pub value: f64,
}

/// What a page of charts shows: why it has none, or its charts' rows.
#[derive(Clone, Debug, PartialEq)]
pub enum Charted<T> {
    /// Auth reads no analytics back.
    Off,
    /// The analytics database didn't answer.
    Unavailable,
    /// What it counted.
    Shown(T),
}

impl<T> Charted<T> {
    /// What it shows, its rows made by `make`.
    pub fn map<U>(self, make: impl FnOnce(T) -> U) -> Charted<U> {
        match self {
            Self::Off => Charted::Off,
            Self::Unavailable => Charted::Unavailable,
            Self::Shown(rows) => Charted::Shown(make(rows)),
        }
    }
}

/// A mark's color: one of the `--series-*` tokens, by its class.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hue {
    /// `--series-1`, blue: what a chart counts first.
    #[default]
    First,
    /// `--series-2`, orange: a second series, or what went wrong.
    Second,
    /// `--series-3`, teal: a second kind among the first's.
    Third,
}

impl Hue {
    /// The class that colors a mark with it.
    #[must_use]
    pub const fn class(self) -> &'static str {
        match self {
            Self::First => "s1",
            Self::Second => "s2",
            Self::Third => "s3",
        }
    }

    /// The `n`th series' hue, from 0; past the third, the third.
    const fn nth(n: usize) -> Self {
        match n {
            0 => Self::First,
            1 => Self::Second,
            _ => Self::Third,
        }
    }
}

/// One bar of a bar chart: its label, its length, what it says at its tip and
/// in the table, such as `1,284` or `25+`, and how it stands among the others.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    /// Such as `Sign-in page`.
    pub label: String,
    /// Its length, zero for none.
    pub value: f64,
    /// What it says.
    pub shown: String,
    /// Its share of a whole, such as `52%`, in a column of its own.
    pub share: Option<String>,
    /// Its color.
    pub hue: Hue,
    /// Whether a gap sets it apart from the bar above, as outcomes from steps.
    pub apart: bool,
}

impl Bar {
    /// A bar of `value`, saying it, in the first hue.
    #[must_use]
    pub fn of(label: impl Into<String>, value: f64) -> Self {
        Self {
            label: label.into(),
            value,
            shown: compact(value),
            share: None,
            hue: Hue::First,
            apart: false,
        }
    }
}

/// One series of a line chart: its name and its points, one per label.
#[derive(Clone, Debug)]
pub struct Series<'a> {
    /// Its name, in the legend, the readout and the table.
    pub name: &'a str,
    /// Its values, one per point of the chart's labels.
    pub values: Vec<f64>,
}

/// The drawing's width, in its own units; it scales to its card, which is
/// about as wide on a laptop, so its text is about as large as the page's.
const WIDTH: f64 = 880.0;
/// Room left of the plot for the value axis's labels.
const LEFT: f64 = 44.0;
/// Room right of the plot, so an end marker isn't cut.
const RIGHT: f64 = 8.0;
/// The radius of a bar's data end.
const ROUND: f64 = 4.0;

/// `count` as a coordinate: charts hold far fewer marks than lose precision.
fn float(count: usize) -> f64 {
    f64::from(u32::try_from(count).unwrap_or(u32::MAX))
}

/// A plot's top and base, in drawing units.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Panel {
    /// Where its top tick sits.
    top: f64,
    /// Where zero sits.
    base: f64,
}

/// Where a line chart's parts sit: its height, its plot, the strip below it
/// when it has one, with the baselines of their titles, and its time labels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    /// The drawing's height.
    height: f64,
    /// The plot of its lines.
    main: Panel,
    /// The strip of its columns, and where the titles of both sit.
    strip: Option<(Panel, f64, f64)>,
    /// The baseline of the time labels.
    labels: f64,
}

impl Layout {
    /// A chart of lines alone.
    const SINGLE: Self = Self {
        height: 240.0,
        main: Panel {
            top: 8.0,
            base: 214.0,
        },
        strip: None,
        labels: 234.0,
    };
    /// A chart of lines above a strip of columns.
    const SPLIT: Self = Self {
        height: 292.0,
        main: Panel {
            top: 22.0,
            base: 172.0,
        },
        strip: Some((
            Panel {
                top: 206.0,
                base: 266.0,
            },
            14.0,
            198.0,
        )),
        labels: 286.0,
    };

    /// The lowest base: where the crosshair ends.
    fn bottom(&self) -> f64 {
        self.strip
            .map_or(self.main.base, |(strip, _, _)| strip.base)
    }
}

/// A value axis: round steps from zero past `max`.
#[derive(Clone, Debug, PartialEq)]
struct Scale {
    /// Every tick, from zero.
    ticks: Vec<f64>,
    /// The plot it spans.
    panel: Panel,
}

impl Scale {
    /// The scale that holds `max` in about `steps` steps over `panel`. Counts
    /// are whole, so a step under 10 is too.
    fn of(max: f64, steps: f64, panel: Panel) -> Self {
        let max = if max > 0.0 { max } else { 1.0 };
        let rough = max / steps;
        let magnitude = 10_f64.powf(rough.log10().floor());
        let factors: &[f64] = if magnitude >= 10.0 {
            &[1.0, 2.0, 2.5, 5.0, 10.0]
        } else {
            &[1.0, 2.0, 5.0, 10.0]
        };
        let step = factors
            .iter()
            .map(|factor| factor * magnitude)
            .find(|step| *step >= rough)
            .unwrap_or(magnitude * 10.0)
            .max(1.0);
        let mut ticks = vec![0.0];
        while ticks.last().is_some_and(|tick| *tick < max) {
            ticks.push(step * float(ticks.len()));
        }
        Self { ticks, panel }
    }

    /// The top tick.
    fn top(&self) -> f64 {
        self.ticks.last().copied().unwrap_or(1.0)
    }

    /// Where `value` sits, from its panel's top to its base.
    fn y(&self, value: f64) -> f64 {
        let Panel { top, base } = self.panel;
        base - (value / self.top()) * (base - top)
    }
}

/// `value` as an axis or a tip writes it: `1,284`, `12.9K`, `4.2M`.
#[must_use]
pub fn compact(value: f64) -> String {
    let rounded = |value: f64, unit: &str| {
        let text = format!("{value:.1}");
        format!("{}{unit}", text.trim_end_matches(".0"))
    };
    match value.abs() {
        v if v >= 999_950.0 => rounded(value / 1e6, "M"),
        v if v >= 9_999.95 => rounded(value / 1e3, "K"),
        v if v.fract() == 0.0 => {
            let digits = format!("{value:.0}");
            let mut grouped = String::new();
            for (i, digit) in digits.chars().enumerate() {
                if i > 0 && (digits.len() - i) % 3 == 0 && digit.is_ascii_digit() {
                    grouped.push(',');
                }
                grouped.push(digit);
            }
            grouped
        }
        _ => format!("{value:.1}"),
    }
}

/// `part` of `whole` as a share: `52%`, with a digit under ten (`0.8%`) and near
/// the whole (`99.6%`), `<0.1%` or `>99.9%` for a part, or what the whole
/// lacks, too small to show otherwise, a dash of nothing.
#[must_use]
pub fn share(part: f64, whole: f64) -> String {
    if whole <= 0.0 {
        return "—".to_owned();
    }
    let percent = part / whole * 100.0;
    if percent > 0.0 && percent < 0.05 {
        return "<0.1%".to_owned();
    }
    if (99.95..100.0).contains(&percent) {
        return ">99.9%".to_owned();
    }
    let digits = usize::from(percent < 9.95 || (99.5..100.0).contains(&percent));
    let written = format!("{percent:.digits$}");
    format!("{}%", written.strip_suffix(".0").unwrap_or(&written))
}

/// Whether the `i`th of `count` labels shows, every `every`th counting back
/// from the last, which always shows, so the newest is always named and no
/// two crowd each other.
const fn labelled(i: usize, count: usize, every: usize) -> bool {
    (count - 1 - i).is_multiple_of(if every == 0 { 1 } else { every })
}

/// The value axis's gridlines and labels.
#[component]
async fn value_axis<'a>(
    /// The axis to draw.
    scale: &'a Scale,
) -> Result<impl View> {
    Ok(view! {
        for tick in &scale.ticks {
            let y = format!("{:.1}", scale.y(*tick));
            <line class="grid" x1=(format!("{LEFT}")) x2=(format!("{}", WIDTH - RIGHT)) y1=(y.clone()) y2=(y.clone())></line>
            <text class="axis" x=(format!("{}", LEFT - 8.0)) y=(y) text-anchor="end" dominant-baseline="middle">(compact(*tick))</text>
        }
    })
}

/// One series of a line chart, drawn.
struct Line<'a> {
    /// Its color.
    hue: Hue,
    /// The path through its points.
    path: String,
    /// The wash under it, when it is its plot's only line.
    area: Option<String>,
    /// Where its end marker sits.
    end: (f64, f64),
    /// Its series' name.
    name: &'a str,
}

/// One row of a readout: its series' name, its value there, its color, and
/// whether its key is a column's rather than a line's.
struct Reading<'a> {
    /// The series' name.
    name: &'a str,
    /// Its value there, as the readout writes it.
    value: String,
    /// Its color.
    hue: Hue,
    /// Whether it is drawn as columns.
    column: bool,
}

/// One time of a line chart, which hovering shows: where it sits, its strip's
/// column, its lines' dots, and its readout's box.
struct Slot<'a> {
    /// The time's label, the readout's heading.
    label: &'a str,
    /// Its x.
    x: f64,
    /// The span the pointer hovers it in.
    hit: (f64, f64),
    /// Its strip's column, `(x, y, width, height)`, if it counted any.
    column: Option<(f64, f64, f64, f64)>,
    /// Each line's dot, with its color.
    dots: Vec<(f64, Hue)>,
    /// The readout's left edge.
    left: f64,
    /// Its rows.
    readings: Vec<Reading<'a>>,
}

/// A line chart, laid out: its plots' scales, its lines, and its times.
struct Drawing<'a> {
    /// Where its parts sit.
    layout: Layout,
    /// The lines' scale.
    scale: Scale,
    /// The strip's series' name and scale, if it has one.
    strip: Option<(&'a str, Scale)>,
    /// The strip's color, after the lines'.
    strip_hue: Hue,
    /// How far its first time sits right of the plot's left edge: half a
    /// column, when it has a strip, so no column passes the plot.
    inset: f64,
    /// How far apart its times sit.
    step: f64,
    /// Its lines.
    lines: Vec<Line<'a>>,
    /// Its times.
    slots: Vec<Slot<'a>>,
    /// The readouts' width and height.
    readout: (f64, f64),
}

/// The widest a strip's column is drawn.
const COLUMN: f64 = 14.0;

/// The readout's top, below its plot's top.
const READOUT: f64 = 4.0;

/// The largest of `values`, or zero.
fn peak(values: &[f64]) -> f64 {
    values.iter().copied().fold(0.0, f64::max)
}

/// The `i`th of `values`, or zero past its end.
fn value_at(values: &[f64], i: usize) -> f64 {
    values.get(i).copied().unwrap_or(0.0)
}

impl<'a> Drawing<'a> {
    /// `series` drawn over `labels`, with `strip` below them, if any.
    fn new(labels: &'a [String], series: &[Series<'a>], strip: Option<&Series<'a>>) -> Self {
        let layout = if strip.is_some() {
            Layout::SPLIT
        } else {
            Layout::SINGLE
        };
        let top = series
            .iter()
            .map(|series| peak(&series.values))
            .fold(0.0, f64::max);
        let inset = if strip.is_some() { COLUMN / 2.0 } else { 0.0 };
        let mut drawing = Self {
            scale: Scale::of(top, 4.0, layout.main),
            strip: strip.zip(layout.strip).map(|(strip, (panel, _, _))| {
                (strip.name, Scale::of(peak(&strip.values), 2.0, panel))
            }),
            strip_hue: Hue::nth(series.len()),
            inset,
            step: (WIDTH - LEFT - RIGHT - 2.0 * inset)
                / float(labels.len().saturating_sub(1).max(1)),
            layout,
            lines: Vec::new(),
            slots: Vec::new(),
            readout: (0.0, 0.0),
        };
        drawing.lines = drawing.lines(series);
        let widest = |text: &str| float(text.chars().count());
        let (name_room, value_room) =
            series
                .iter()
                .chain(strip)
                .fold((0.0, 0.0), |(name, value), series| {
                    let longest = series
                        .values
                        .iter()
                        .map(|value| widest(&compact(*value)))
                        .fold(0.0, f64::max);
                    (
                        f64::max(name, widest(series.name)),
                        f64::max(value, longest),
                    )
                });
        drawing.readout = (
            (54.0 + 7.5 * name_room + 8.5 * value_room).max(140.0),
            34.0 + 20.0 * float(series.len() + usize::from(strip.is_some())),
        );
        drawing.slots = labels
            .iter()
            .enumerate()
            .map(|(i, label)| drawing.slot(i, label, series, strip))
            .collect();
        drawing
    }

    /// Where the `i`th time sits.
    fn x(&self, i: usize) -> f64 {
        LEFT + self.inset + self.step * float(i)
    }

    /// A line per series, washed under when it is the only one.
    fn lines(&self, series: &[Series<'a>]) -> Vec<Line<'a>> {
        let base = self.layout.main.base;
        series
            .iter()
            .enumerate()
            .map(|(n, one)| {
                let mut path = String::new();
                for (i, value) in one.values.iter().enumerate() {
                    let command = if i == 0 { 'M' } else { 'L' };
                    write!(
                        path,
                        "{command}{:.1},{:.1}",
                        self.x(i),
                        self.scale.y(*value)
                    )
                    .ok();
                }
                let last = one.values.len().saturating_sub(1);
                let area = (series.len() == 1)
                    .then(|| format!("{path}L{:.1},{base}L{:.1},{base}Z", self.x(last), self.x(0)));
                Line {
                    hue: Hue::nth(n),
                    path,
                    area,
                    end: (self.x(last), self.scale.y(value_at(&one.values, last))),
                    name: one.name,
                }
            })
            .collect()
    }

    /// The `i`th time, `label`: its strip's column, its lines' dots, and its
    /// readout, placed right of it, or left where it would pass the plot.
    fn slot(
        &self,
        i: usize,
        label: &'a str,
        series: &[Series<'a>],
        strip: Option<&Series<'a>>,
    ) -> Slot<'a> {
        let x = self.x(i);
        let column = strip
            .zip(self.strip.as_ref())
            .and_then(|(strip, (_, scale))| {
                let value = value_at(&strip.values, i);
                let width = (self.step * 0.6).min(COLUMN);
                (value > 0.0).then(|| {
                    let top = scale.y(value);
                    (x - width / 2.0, top, width, scale.panel.base - top)
                })
            });
        let readings = series
            .iter()
            .zip(&self.lines)
            .map(|(one, line)| Reading {
                name: one.name,
                value: compact(value_at(&one.values, i)),
                hue: line.hue,
                column: false,
            })
            .chain(strip.map(|strip| Reading {
                name: strip.name,
                value: compact(value_at(&strip.values, i)),
                hue: self.strip_hue,
                column: true,
            }))
            .collect();
        let right = x + 12.0;
        Slot {
            label,
            x,
            hit: (
                (x - self.step / 2.0).max(LEFT),
                (x + self.step / 2.0).min(WIDTH - RIGHT),
            ),
            column,
            dots: series
                .iter()
                .zip(&self.lines)
                .map(|(one, line)| (self.scale.y(value_at(&one.values, i)), line.hue))
                .collect(),
            left: if right + self.readout.0 > WIDTH - RIGHT {
                x - 12.0 - self.readout.0
            } else {
                right
            },
            readings,
        }
    }
}

/// One total a chart's card opens with, keyed as its series is drawn.
pub struct Figure<'a> {
    /// Its series' name.
    pub name: &'a str,
    /// Its series' color.
    pub hue: Hue,
    /// Whether its series is drawn as columns, rather than a line.
    pub column: bool,
    /// The total.
    pub value: String,
    /// What it is of a whole, such as `0.8% of requests`.
    pub detail: Option<String>,
}

/// A chart card's totals, the first largest: its legend too, so a line
/// chart below them is `keyed`.
#[component]
pub async fn figures<'a>(
    /// The totals, the chart's lines' first.
    totals: Vec<Figure<'a>>,
) -> Result<impl View> {
    Ok(view! {
        <dl class="figures">
            for figure in &totals {
                <div>
                    <dt><span class=(format!("key {}{}", if figure.column { "col " } else { "" }, figure.hue.class()))></span>(figure.name)</dt>
                    <dd>
                        (figure.value.as_str())
                        if let Some(detail) = &figure.detail {
                            " "<small>(detail.as_str())</small>
                        }
                    </dd>
                </div>
            }
        </dl>
    })
}

/// A line per series over `labels`, labelling every `every`th on the axis,
/// with a legend when a plot holds several and nothing else keys them, a
/// marker at each line's end, and `strip`'s columns in a plot of their own
/// below, on their own scale. Hovering a time shows its values.
#[component]
pub async fn line_chart<'a>(
    /// What the chart shows, for screen readers and the table.
    caption: &'a str,
    /// The points along the axis, in order.
    labels: &'a [String],
    /// A line each, with a value per label.
    series: Vec<Series<'a>>,
    /// A series drawn as columns below the lines, such as the failures among
    /// what they count, whose scale would flatten them beside the lines.
    #[default]
    strip: Option<Series<'a>>,
    /// Whether [`figures`] above it key its series, so it needs no legend.
    #[default]
    keyed: bool,
    /// How many points apart the axis labels them.
    every: usize,
) -> Result<impl View> {
    let drawing = Drawing::new(labels, &series, strip.as_ref());
    let Layout { height, main, .. } = drawing.layout;
    Ok(view! {
        <figure class="chart">
            if !keyed && drawing.lines.len() > 1 {
                <ul class="legend">
                    for line in &drawing.lines {
                        <li><span class=(format!("key {}", line.hue.class()))></span>(line.name)</li>
                    }
                </ul>
            }
            <div class="chart-frame" tabindex="0">
                <svg viewBox=(format!("0 0 {WIDTH} {height}")) role="img" aria-label=(caption)>
                    value_axis(scale: &drawing.scale)
                    if let (Some((strip_name, strip_scale)), Some((_, title, strip_title))) = (&drawing.strip, drawing.layout.strip) {
                        value_axis(scale: strip_scale)
                        if let [line] = drawing.lines.as_slice() {
                            <text class="panel-title" x=(format!("{LEFT}")) y=(format!("{title}"))>(line.name)</text>
                        }
                        <text class="panel-title" x=(format!("{LEFT}")) y=(format!("{strip_title}"))>(*strip_name)</text>
                    }
                    for (i, label) in labels.iter().enumerate() {
                        if labelled(i, labels.len(), every) {
                            <text class="axis" x=(format!("{:.1}", drawing.x(i))) y=(format!("{}", drawing.layout.labels)) text-anchor=(if i == 0 { "start" } else if i + 1 == labels.len() { "end" } else { "middle" })>(label.as_str())</text>
                        }
                    }
                    for line in &drawing.lines {
                        if let Some(area) = &line.area {
                            <path class=(format!("area {}", line.hue.class())) d=(area.as_str())></path>
                        }
                    }
                    <line class="baseline" x1=(format!("{LEFT}")) x2=(format!("{}", WIDTH - RIGHT)) y1=(format!("{}", main.base)) y2=(format!("{}", main.base))></line>
                    for line in &drawing.lines {
                        <path class=(format!("line {}", line.hue.class())) d=(line.path.as_str())></path>
                        <circle class=(format!("marker {}", line.hue.class())) cx=(format!("{:.1}", line.end.0)) cy=(format!("{:.1}", line.end.1)) r="4"></circle>
                    }
                    times(drawing: &drawing)
                </svg>
            </div>
            chart_table(caption: caption, labels: labels.iter().map(String::as_str).collect(), columns: series.iter().chain(strip.as_ref()).map(|series| (series.name, series.values.iter().map(|value| compact(*value)).collect())).collect())
        </figure>
    })
}

/// A line chart's times, each hovered over its full height: its strip's
/// column, then, hidden until hovered, its crosshair, its lines' dots and its
/// readout.
#[component]
async fn times<'a>(
    /// The chart.
    drawing: &'a Drawing<'a>,
) -> Result<impl View> {
    let Layout { height, main, .. } = drawing.layout;
    let (width, readout_height) = drawing.readout;
    Ok(view! {
        <g class="slots" aria-hidden="true">
            for slot in &drawing.slots {
                <g class="slot">
                    <rect class="hit" x=(format!("{:.1}", slot.hit.0)) y="0" width=(format!("{:.1}", slot.hit.1 - slot.hit.0)) height=(format!("{height}"))></rect>
                    if let Some((x, y, width, height)) = slot.column {
                        <rect class=(format!("col {}", drawing.strip_hue.class())) x=(format!("{x:.1}")) y=(format!("{y:.1}")) width=(format!("{width:.1}")) height=(format!("{height:.1}")) rx="2"></rect>
                    }
                    <g class="tip">
                        <line class="crosshair" x1=(format!("{:.1}", slot.x)) x2=(format!("{:.1}", slot.x)) y1=(format!("{}", main.top)) y2=(format!("{}", drawing.layout.bottom()))></line>
                        for (y, hue) in &slot.dots {
                            <circle class=(format!("marker {}", hue.class())) cx=(format!("{:.1}", slot.x)) cy=(format!("{y:.1}")) r="4.5"></circle>
                        }
                        readout(slot: slot, top: main.top + READOUT, width: width, height: readout_height)
                    </g>
                </g>
            }
        </g>
    })
}

/// A time's readout: a box at `slot.left` and `top`, `width` by `height`,
/// headed by the time, then a row per series: its key, its name and its value.
#[component]
async fn readout<'a>(
    /// The time it reads.
    slot: &'a Slot<'a>,
    /// Its top.
    top: f64,
    /// Its width.
    width: f64,
    /// Its height.
    height: f64,
) -> Result<impl View> {
    let left = slot.left;
    Ok(view! {
        <rect class="tip-box" x=(format!("{left:.1}")) y=(format!("{top:.1}")) width=(format!("{width:.1}")) height=(format!("{height:.1}")) rx="6"></rect>
        <text class="tip-head" x=(format!("{:.1}", left + 10.0)) y=(format!("{:.1}", top + 19.0))>(slot.label)</text>
        for (n, reading) in slot.readings.iter().enumerate() {
            let y = top + 20.0 + 20.0 * float(n + 1);
            if reading.column {
                <rect class=(format!("tip-key col {}", reading.hue.class())) x=(format!("{:.1}", left + 13.0)) y=(format!("{:.1}", y - 9.0)) width="6" height="10"></rect>
            } else {
                <line class=(format!("tip-key {}", reading.hue.class())) x1=(format!("{:.1}", left + 10.0)) x2=(format!("{:.1}", left + 22.0)) y1=(format!("{:.1}", y - 4.0)) y2=(format!("{:.1}", y - 4.0))></line>
            }
            <text class="tip-name" x=(format!("{:.1}", left + 28.0)) y=(format!("{y:.1}"))>(reading.name)</text>
            <text class="tip-value" x=(format!("{:.1}", left + width - 10.0)) y=(format!("{y:.1}")) text-anchor="end">(reading.value.as_str())</text>
        }
    })
}

/// A horizontal bar per point, longest for the largest, with what it says at
/// its tip, which the bars leave room for, and its share, when it has one, in
/// a column at the right: for counts of a few named things. Hovering a row
/// marks it and dims the others.
#[component]
pub async fn bar_chart<'a>(
    /// What the chart shows, for screen readers and the table.
    caption: &'a str,
    /// A bar each, in order.
    points: &'a [Bar],
) -> Result<impl View> {
    const WIDTH: f64 = 440.0;
    const ROW: f64 = 30.0;
    const GAP: f64 = 10.0;
    const LABEL: f64 = 160.0;
    const THICK: f64 = 16.0;
    /// The widest a character of a bar's value is drawn, at its 13px: a `0`.
    const CHARACTER: f64 = 9.0;
    /// The least room left for values, which a short count fits.
    const VALUE: f64 = 56.0;
    /// The room of the share column, which `100%` fits.
    const SHARE: f64 = 44.0;
    let value_room = points
        .iter()
        .filter(|point| point.value > 0.0)
        .map(|point| float(point.shown.chars().count()) * CHARACTER + 6.0)
        .fold(VALUE, f64::max);
    let share_room = if points.iter().any(|point| point.share.is_some()) {
        SHARE + 10.0
    } else {
        0.0
    };
    let max = points
        .iter()
        .map(|point| point.value)
        .fold(0.0, f64::max)
        .max(1.0);
    let mut row_top = 0.0;
    let bars: Vec<(f64, String, String, &Bar)> = points
        .iter()
        .map(|point| {
            if point.apart {
                row_top += GAP;
            }
            let top_of_row = row_top;
            row_top += ROW;
            let middle = top_of_row + ROW / 2.0;
            let length = (point.value / max) * (WIDTH - LABEL - value_room - share_room);
            let (top, end) = (middle - THICK / 2.0, LABEL + length);
            let radius = ROUND.min(length / 2.0).max(0.0);
            let path = format!(
                "M{LABEL},{top:.1}H{:.1}Q{end:.1},{top:.1} {end:.1},{:.1}V{:.1}Q{end:.1},{:.1} {:.1},{:.1}H{LABEL}Z",
                end - radius,
                top + radius,
                top + THICK - radius,
                top + THICK,
                end - radius,
                top + THICK,
            );
            (top_of_row, path, format!("{:.1}", end + 6.0), point)
        })
        .collect();
    let height = row_top.max(ROW);
    Ok(view! {
        <figure class="chart">
            <div class="chart-frame" tabindex="0">
                <svg class="bars" viewBox=(format!("0 0 {WIDTH} {height}")) role="img" aria-label=(caption)>
                    for (top, path, tip_x, point) in &bars {
                        let y = format!("{:.1}", top + ROW / 2.0);
                        <g class="row">
                            <rect class="wash" x="0" y=(format!("{top:.1}")) width=(format!("{WIDTH}")) height=(format!("{ROW}")) rx="4"></rect>
                            <text class="label" x="6" y=(y.clone()) dominant-baseline="middle">(point.label.as_str())</text>
                            if point.value > 0.0 {
                                <path class=(format!("mark {}", point.hue.class())) d=(path.as_str())></path>
                            }
                            <text class="value" x=(tip_x.as_str()) y=(y.clone()) dominant-baseline="middle">(point.shown.as_str())</text>
                            if let Some(share) = &point.share {
                                <text class="share" x=(format!("{}", WIDTH - 6.0)) y=(y) text-anchor="end" dominant-baseline="middle">(share.as_str())</text>
                            }
                        </g>
                    }
                </svg>
            </div>
            chart_table(
                caption: caption,
                labels: points.iter().map(|point| point.label.as_str()).collect(),
                columns: if share_room > 0.0 {
                    vec![
                        ("Count", points.iter().map(|point| point.shown.clone()).collect()),
                        ("Share", points.iter().map(|point| point.share.clone().unwrap_or_default()).collect()),
                    ]
                } else {
                    vec![("Count", points.iter().map(|point| point.shown.clone()).collect())]
                },
            )
        </figure>
    })
}

/// A short bar in a table's cell, `value` of `max` long, in `hue`: how a row
/// compares with the others at a glance. It says nothing a reader of the
/// table's numbers misses, so screen readers skip it.
#[component]
pub async fn meter(
    /// Its length.
    value: f64,
    /// The length of a full one.
    max: f64,
    /// Its color.
    #[default]
    hue: Hue,
) -> Result<impl View> {
    const LONG: f64 = 96.0;
    let length = if max > 0.0 && value > 0.0 {
        (value / max * LONG).max(3.0)
    } else {
        0.0
    };
    Ok(view! {
        <svg class=(format!("meter {}", hue.class())) viewBox=(format!("0 0 {LONG} 6")) preserveAspectRatio="none" aria-hidden="true">
            <rect width=(format!("{length:.1}")) height="6" rx="3"></rect>
        </svg>
    })
}

/// One span of an interval chart: what it is, how deep it nests, where it
/// starts and how long it takes, in milliseconds from the first's start, and
/// whether it failed.
#[derive(Clone, Debug, PartialEq)]
pub struct Interval {
    /// Such as `GET /login`.
    pub label: String,
    /// How deep it nests: 0 at the top.
    pub depth: usize,
    /// Its start.
    pub start: f64,
    /// How long it takes.
    pub length: f64,
    /// Whether it failed, which its label and table say, beside its color.
    pub failed: bool,
}

/// A bar per interval, each on its own row, indented by its depth and placed
/// on one time axis, with how long it took at the right: what a trace's spans
/// did, and when.
#[component]
pub async fn interval_chart<'a>(
    /// What the chart shows, for screen readers and the table.
    caption: &'a str,
    /// A row each, in order.
    intervals: &'a [Interval],
) -> Result<impl View> {
    const ROW: f64 = 24.0;
    const LABEL: f64 = 300.0;
    const INDENT: f64 = 14.0;
    const THICK: f64 = 12.0;
    /// Room right of the plot for each interval's length.
    const LENGTH: f64 = 80.0;
    /// The longest a label at the top shows, in characters, so it fits its
    /// room; each level deeper shows two fewer.
    const SHOWN: usize = 30;
    /// The deepest level a label is indented to, showing 8 characters; deeper
    /// spans are drawn at this level, so their labels stay clear of the bars.
    const DEEPEST: usize = 11;
    let end = intervals
        .iter()
        .map(|interval| interval.start + interval.length)
        .fold(0.0, f64::max)
        .max(1.0);
    let x = |ms: f64| LABEL + ms / end * (WIDTH - LABEL - LENGTH - RIGHT);
    let height = ROW * float(intervals.len().max(1));
    let rows: Vec<(String, f64, f64, String, String, &Interval)> = intervals
        .iter()
        .enumerate()
        .map(|(i, interval)| {
            let middle = ROW * float(i) + ROW / 2.0;
            let depth = interval.depth.min(DEEPEST);
            let shown = SHOWN - 2 * depth;
            let mut label: String = interval.label.chars().take(shown).collect();
            if interval.label.chars().count() > shown {
                label.push('…');
            }
            if interval.failed {
                label.push_str(" (failed)");
            }
            let (left, right) = (x(interval.start), x(interval.start + interval.length));
            let bar = format!(
                "M{left:.1},{:.1}h{:.1}v{THICK}h{:.1}Z",
                middle - THICK / 2.0,
                (right - left).max(2.0),
                -(right - left).max(2.0),
            );
            let tip = format!(
                "{}: from {:.1} ms, for {:.1} ms{}",
                interval.label,
                interval.start,
                interval.length,
                if interval.failed { ", failed" } else { "" }
            );
            (label, INDENT * float(depth), middle, bar, tip, interval)
        })
        .collect();
    Ok(view! {
        <figure class="chart">
            <div class="chart-frame" tabindex="0">
                <svg viewBox=(format!("0 0 {WIDTH} {height}")) role="img" aria-label=(caption)>
                    for (label, indent, middle, bar, tip, interval) in &rows {
                        <g>
                            <title>(tip.as_str())</title>
                            <text class="label" x=(format!("{indent:.1}")) y=(format!("{middle:.1}")) dominant-baseline="middle">(label.as_str())</text>
                            <path class=(if interval.failed { "mark failed" } else { "mark s1" }) d=(bar.as_str())></path>
                            <text class="value" x=(format!("{}", WIDTH - RIGHT)) y=(format!("{middle:.1}")) text-anchor="end" dominant-baseline="middle">(format!("{:.1} ms", interval.length))</text>
                        </g>
                    }
                </svg>
            </div>
            chart_table(
                caption: caption,
                labels: intervals.iter().map(|interval| interval.label.as_str()).collect(),
                columns: vec![
                    ("Depth", intervals.iter().map(|interval| interval.depth.to_string()).collect()),
                    ("Starts", intervals.iter().map(|interval| format!("{:.1} ms", interval.start)).collect()),
                    ("Takes", intervals.iter().map(|interval| format!("{:.1} ms", interval.length)).collect()),
                    ("Failed", intervals.iter().map(|interval| if interval.failed { "Yes" } else { "No" }.to_owned()).collect()),
                ],
            )
        </figure>
    })
}

/// What a chart shows, as a table a screen reader or a curious reader opens.
#[component]
async fn chart_table<'a>(
    /// What the chart shows.
    caption: &'a str,
    /// Each row's label.
    labels: Vec<&'a str>,
    /// Each column's name, and a cell per row.
    columns: Vec<(&'a str, Vec<String>)>,
) -> Result<impl View> {
    Ok(view! {
        <details class="chart-table">
            <summary>"Show as a table"<span class="visually-hidden">(format!(": {caption}"))</span></summary>
            <div class="table-wrap">
                <table>
                    <caption class="visually-hidden">(caption)</caption>
                    <thead>
                        <tr>
                            <td></td>
                            for (name, _) in &columns {
                                <th scope="col">(*name)</th>
                            }
                        </tr>
                    </thead>
                    <tbody>
                        for (i, label) in labels.iter().enumerate() {
                            <tr>
                                <th scope="row">(*label)</th>
                                for (_, cells) in &columns {
                                    <td>(cells.get(i).map_or("", String::as_str))</td>
                                }
                            </tr>
                        }
                    </tbody>
                </table>
            </div>
        </details>
    })
}

#[cfg(test)]
mod tests;
