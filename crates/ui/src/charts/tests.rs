//! How charts scale and write their numbers.

use super::*;

/// The value axis rounds up to a few round steps, whatever the largest value.
#[test]
fn scales_round_up_in_round_steps() {
    assert_eq!(Scale::of(0.0, 4.0, Layout::SINGLE.main).ticks, [0.0, 1.0]);
    assert_eq!(
        Scale::of(3.0, 4.0, Layout::SINGLE.main).ticks,
        [0.0, 1.0, 2.0, 3.0]
    );
    assert_eq!(
        Scale::of(1_284.0, 4.0, Layout::SINGLE.main).ticks,
        [0.0, 500.0, 1_000.0, 1_500.0]
    );
}

/// A share keeps a digit under ten, and never rounds a part down to none nor
/// up to the whole.
#[test]
fn shares_never_hide_a_part() {
    assert_eq!(share(52.0, 100.0), "52%");
    assert_eq!(share(8.0, 1_000.0), "0.8%");
    assert_eq!(share(15.0, 35_040.0), "<0.1%");
    assert_eq!(share(5.0, 100.0), "5%");
    assert_eq!(share(9.96, 100.0), "10%");
    assert_eq!(share(99.6, 100.0), "99.6%");
    assert_eq!(share(9_996.0, 10_000.0), ">99.9%");
    assert_eq!(share(10_000.0, 10_000.0), "100%");
    assert_eq!(share(0.0, 100.0), "0%");
    assert_eq!(share(1.0, 0.0), "—");
}

/// Numbers are grouped below ten thousand, and compact above.
#[test]
fn numbers_are_written_compactly() {
    assert_eq!(compact(1_284.0), "1,284");
    assert_eq!(compact(12_900.0), "12.9K");
    assert_eq!(compact(4_200_000.0), "4.2M");
    assert_eq!(compact(999_960.0), "1M");
    assert_eq!(compact(9_999.96), "10K");
    assert_eq!(compact(20_000.0), "20K");
    assert_eq!(compact(2.5), "2.5");
}

/// A time's readout says every series' value there, the strip's as a column,
/// and stays inside the drawing, flipping left of the times near its right
/// edge; no strip's column passes the plot.
#[test]
fn readouts_say_every_value_and_stay_inside() {
    let labels: Vec<String> = (0..24).map(|hour| format!("{hour:02}:00")).collect();
    let series = [Series {
        name: "Requests",
        values: (0..24).map(f64::from).collect(),
    }];
    let mut errors = vec![0.0; 24];
    errors[0] = 3.0;
    errors[23] = 19.0;
    let strip = Series {
        name: "Server errors",
        values: errors,
    };
    let drawing = Drawing::new(&labels, &series, Some(&strip));
    let last = drawing.slots.last().expect("the last hour");
    let readings: Vec<_> = last
        .readings
        .iter()
        .map(|reading| (reading.name, reading.value.as_str(), reading.column))
        .collect();
    assert_eq!(
        readings,
        [("Requests", "23", false), ("Server errors", "19", true)]
    );
    for slot in &drawing.slots {
        assert!(
            slot.left >= 0.0 && slot.left + drawing.readout.0 <= WIDTH - RIGHT,
            "{}'s readout at {}",
            slot.label,
            slot.left
        );
        if let Some((x, _, width, _)) = slot.column {
            assert!(
                x >= LEFT && x + width <= WIDTH - RIGHT,
                "{}'s column at {x}",
                slot.label
            );
        }
    }
    assert!(drawing.slots[1].column.is_none(), "a column for no error");
}
