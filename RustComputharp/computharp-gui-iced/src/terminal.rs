//! Console look shared by every "little screen": Hack, near-black
//! panels, off-white text, wood-yellow accents and solid-block progress bars.

use computharp_core::input::{multitouch_hull, multitouch_pair};
use iced::widget::{canvas, column, container, row, stack, text, Space};
use iced::{Border, Color, Element, Font, Length};

pub const FONT_REGULAR_BYTES: &[u8] = include_bytes!("../assets/fonts/Hack-Regular.ttf");
pub const FONT_BOLD_BYTES: &[u8] = include_bytes!("../assets/fonts/Hack-Bold.ttf");
/// Text size shared by the interface's screens.
pub const TEXT_PX: f32 = 12.0;
pub const MONO: Font = Font::with_name("Hack");

pub const SCREEN: Color = Color::BLACK;
pub const TEXT: Color = Color::from_rgb(0.88, 0.87, 0.84);
pub const DIM: Color = Color::from_rgb(0.45, 0.44, 0.42);
/// Average of the brightest light-wood texture pixels, so accents match the frame.
pub const ACCENT: Color = Color::from_rgb(0.70, 0.53, 0.29);
pub const WARN: Color = Color::from_rgb(1.0, 0.72, 0.25);
pub const ERROR: Color = Color::from_rgb(1.0, 0.38, 0.35);

/// Cells of a progress bar: opaque blocks, at most one translucent block,
/// then empty ones. `partial` is that block's opacity (0.0 < alpha < 1.0).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarCells {
    pub full: usize,
    pub partial: Option<f32>,
    pub empty: usize,
}

pub fn bar_cells(value: f32, width: usize) -> BarCells {
    let fraction = if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 };
    let scaled = f64::from(fraction) * width as f64;
    let full = (scaled.floor() as usize).min(width);
    let remainder = (scaled - full as f64) as f32;
    let partial = (full < width && remainder > 0.0).then_some(remainder);
    BarCells { full, partial, empty: width - full - usize::from(partial.is_some()) }
}

const BAR_CELL: (f32, f32) = (5.0, 10.0);
const BAR_GAP: f32 = 2.0;
pub const LEVEL_ROW_HEIGHT: f32 = 16.0;

fn with_alpha(color: Color, alpha: f32) -> Color {
    Color { a: alpha, ..color }
}

fn screen_background(transparency: u8) -> Color {
    with_alpha(SCREEN, 1.0 - f32::from(transparency) / 100.0)
}

struct LevelBar(f32);

impl<Message> canvas::Program<Message> for LevelBar {
    type State = ();

    fn draw(&self, _: &(), renderer: &iced::Renderer, _: &iced::Theme, bounds: iced::Rectangle,
        _: iced::mouse::Cursor) -> Vec<canvas::Geometry>
    {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let width = ((bounds.width + BAR_GAP) / (BAR_CELL.0 + BAR_GAP)).floor().max(0.0) as usize;
        let cells = bar_cells(self.0, width);
        for index in 0..cells.full + usize::from(cells.partial.is_some()) {
            let alpha = if index < cells.full { 1.0 } else { cells.partial.unwrap() };
            frame.fill_rectangle(iced::Point::new(index as f32 * (BAR_CELL.0 + BAR_GAP), 0.0),
                iced::Size::new(BAR_CELL.0, BAR_CELL.1), with_alpha(TEXT, alpha));
        }
        vec![frame.into_geometry()]
    }
}

/// Level 0..=127 with its label and numeric value, as one console line.
pub fn level<'a, M: 'a>(label: &str, value: Option<u8>) -> Element<'a, M> {
    let label: String = label.chars().take(LEVEL_LABEL).collect();
    row![
        text(label).font(MONO).size(TEXT_PX).color(DIM).width(Length::FillPortion(1))
            .wrapping(iced::widget::text::Wrapping::None),
        row![
            canvas::Canvas::new(LevelBar(value.map_or(0.0, |value| f32::from(value) / 127.0)))
                .width(Length::Fill).height(BAR_CELL.1),
            text(value.map_or_else(|| "  -".into(), |value| format!("{value:>3}")))
                .font(MONO).size(TEXT_PX).color(TEXT),
        ].spacing(3).align_y(iced::Alignment::Center).width(Length::FillPortion(1)),
    ].spacing(3).align_y(iced::Alignment::Center).width(Length::Fill).height(LEVEL_ROW_HEIGHT).into()
}

/// Characters reserved for a level's name.
pub const LEVEL_LABEL: usize = 26;

pub fn line<'a, M: 'a>(label: &'a str, value: impl Into<String>) -> Element<'a, M> {
    row![
        text(format!("{label:<10}")).font(MONO).size(TEXT_PX).color(DIM),
        text(value.into()).font(MONO).size(TEXT_PX).color(TEXT),
    ].into()
}

/// Black rectangular screen.
pub fn screen<'a, M: 'a>(body: Element<'a, M>) -> Element<'a, M> {
    screen_sized(body, Length::Fill, Length::Shrink, 0)
}

pub fn screen_sized<'a, M: 'a>(body: Element<'a, M>, width: Length, height: Length, transparency: u8) -> Element<'a, M> {
    container(body)
        .padding(10)
        .width(width)
        .height(height)
        .style(move |_| container::Style {
            background: Some(screen_background(transparency).into()),
            ..Default::default()
        })
        .into()
}

/// Space around the inner panel, optionally outlined.
pub fn frame<'a, M: 'a>(body: Element<'a, M>, show_border: bool, transparency: u8) -> container::Container<'a, M> {
    container(body).padding(2).style(move |_| {
        if show_border {
            container::Style::default().border(Border {
                color: with_alpha(Color::from_rgb(0.85, 0.85, 0.85), 1.0 - f32::from(transparency) / 100.0),
                width: 1.0,
                radius: 0.0.into(),
            })
        } else {
            container::Style::default()
        }
    })
}

/// A screen with a dim title line above its content.
pub fn titled<'a, M: 'a>(title: &'a str, body: Element<'a, M>, transparency: u8) -> Element<'a, M> {
    screen_sized(column![text(title).font(MONO).size(TEXT_PX).color(ACCENT), body].spacing(2).into(),
        Length::Fill, Length::Fill, transparency)
}

const DOT: f32 = 12.0;

fn clock_sector_points(phase: Option<f64>, radius: f32) -> Vec<iced::Point> {
    let Some(phase) = phase.filter(|phase| phase.is_finite() && *phase > 0.0) else { return Vec::new() };
    let phase = phase.min(1.0);
    let segments = (phase * 64.0).ceil() as usize;
    let mut points = vec![iced::Point::ORIGIN];
    points.extend((0..=segments).map(|step| {
        let angle = -std::f64::consts::FRAC_PI_2
            + std::f64::consts::TAU * phase * step as f64 / segments as f64;
        iced::Point::new(angle.cos() as f32 * radius, angle.sin() as f32 * radius)
    }));
    points
}

struct ClockDial(Option<f64>);

impl<Message> canvas::Program<Message> for ClockDial {
    type State = ();

    fn draw(&self, _: &(), renderer: &iced::Renderer, _: &iced::Theme, bounds: iced::Rectangle,
        _: iced::mouse::Cursor) -> Vec<canvas::Geometry>
    {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let center = iced::Point::new(bounds.width / 2.0, bounds.height / 2.0);
        let radius = bounds.width.min(bounds.height) / 2.0 - 1.0;
        frame.fill(&canvas::Path::circle(center, radius), with_alpha(DIM, 0.2));
        let points = clock_sector_points(self.0, radius);
        if !points.is_empty() {
            let path = canvas::Path::new(|builder| {
                builder.move_to(center);
                for point in points.iter().skip(1) {
                    builder.line_to(iced::Point::new(center.x + point.x, center.y + point.y));
                }
                builder.close();
            });
            frame.fill(&path, ACCENT);
        }
        vec![frame.into_geometry()]
    }
}

pub fn clock_dial<'a, M: 'a>(phase: Option<f64>, size: f32) -> Element<'a, M> {
    canvas::Canvas::new(ClockDial(phase)).width(size).height(size).into()
}

/// Top-left offset of the dot inside a square pad of `size`, from a point in 0..=1
/// (y grows downward). `None` when there is no finite touch.
pub fn xy_dot_offset(point: Option<(f64, f64)>, size: f32) -> Option<(f32, f32)> {
    let (x, y) = point.filter(|(x, y)| x.is_finite() && y.is_finite())?;
    let travel = size - DOT;
    Some((x.clamp(0.0, 1.0) as f32 * travel, y.clamp(0.0, 1.0) as f32 * travel))
}

pub fn xy_dot_offsets(points: &[(f64, f64)], size: f32) -> Vec<(f32, f32)> {
    points.iter().filter_map(|&(x, y)| xy_dot_offset(Some((x, y)), size)).collect()
}

fn xy_touch_shape(points: &[(f64, f64)], size: f32) -> Option<TouchShape> {
    if points.iter().any(|point| !point.0.is_finite() || !point.1.is_finite()) {
        return None;
    }
    let (vertices, closed) = if let Some(pair) = multitouch_pair(points) {
        (pair.to_vec(), false)
    } else if points.len() >= 3 {
        (multitouch_hull(points), true)
    } else {
        return None;
    };
    let center = |point| xy_dot_offset(Some(point), size)
        .map(|(left, top)| iced::Point::new(left + DOT / 2.0, top + DOT / 2.0));
    Some(TouchShape { vertices: vertices.into_iter().map(center).collect::<Option<Vec<_>>>()?, closed })
}

struct TouchShape {
    vertices: Vec<iced::Point>,
    closed: bool,
}

impl<Message> canvas::Program<Message> for TouchShape {
    type State = ();

    fn draw(
        &self, _state: &(), renderer: &iced::Renderer, _theme: &iced::Theme,
        bounds: iced::Rectangle, _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let path = canvas::Path::new(|builder| {
            if let Some(first) = self.vertices.first() {
                builder.move_to(*first);
                for point in self.vertices.iter().skip(1) { builder.line_to(*point); }
                if self.closed { builder.close(); }
            }
        });
        if self.closed {
            frame.fill(&path, with_alpha(Color::WHITE, 0.12));
        }
        frame.stroke(&path, canvas::Stroke::default().with_color(Color::WHITE).with_width(1.5));
        vec![frame.into_geometry()]
    }
}

/// Black XY pad with a continuous centre cross and a dot for the touch.
pub fn xy_pad<'a, M: 'a>(label: &'a str, point: Option<(f64, f64)>, size: f32) -> Element<'a, M> {
    let points: Vec<_> = point.into_iter().collect();
    xy_pad_contacts(label, &points, size, false, 0)
}

pub fn xy_pad_contacts<'a, M: 'a>(
    label: &'a str, points: &[(f64, f64)], size: f32, held: bool, transparency: u8,
) -> Element<'a, M> {
    let line = |width: Length, height: Length| container(Space::new(width, height))
        .style(|_| container::Style::default().background(DIM));
    let mut layers = stack![
        container(line(Length::Fill, Length::Fixed(1.0))).width(Length::Fill).height(Length::Fill)
            .align_y(iced::Alignment::Center),
        container(line(Length::Fixed(1.0), Length::Fill)).width(Length::Fill).height(Length::Fill)
            .align_x(iced::Alignment::Center),
    ];
    if let Some(shape) = xy_touch_shape(points, size) {
        layers = layers.push(canvas::Canvas::new(shape).width(size).height(size));
    }
    const DOT_COLORS: [Color; 5] = [
        Color::WHITE,
        Color::from_rgb(0.35, 0.78, 0.88),
        Color::from_rgb(0.78, 0.48, 0.78),
        Color::from_rgb(0.55, 0.78, 0.40),
        Color::from_rgb(0.90, 0.48, 0.36),
    ];
    for (index, (left, top)) in xy_dot_offsets(points, size).into_iter().enumerate() {
        let color = DOT_COLORS[index % DOT_COLORS.len()];
        let color = if held { with_alpha(color, 0.5) } else { color };
        layers = layers.push(container(container(Space::new(DOT, DOT)).style(move |_| container::Style {
            background: Some(color.into()),
            border: Border { radius: (DOT / 2.0).into(), ..Default::default() },
            ..Default::default()
        })).padding(iced::Padding { top, left, right: 0.0, bottom: 0.0 })
            .width(Length::Fill).height(Length::Fill));
    }
    let pad = container(layers).width(size).height(size);
    screen_sized(column![text(label).font(MONO).size(TEXT_PX).color(ACCENT), pad].spacing(2).into(),
        Length::Shrink, Length::Shrink, transparency)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_divides_its_width_equally_between_label_and_bar() {
        use iced::advanced::{layout::Limits, widget::Tree};
        let renderer = iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(iced::Font::DEFAULT, 14.0.into()));
        for width in [200.0, 400.0] {
            let element: Element<'_, ()> = level("A long mapping label", Some(64));
            let widget = element.as_widget();
            let mut tree = Tree::new(widget);
            let node = widget.layout(&mut tree, &renderer, &Limits::new(iced::Size::ZERO, iced::Size::new(width, 50.0)));
            let label = &node.children()[0];
            let bar = &node.children()[1];
            assert!((label.size().width - bar.size().width).abs() < 0.1);
            assert!(bar.children()[0].size().width > 0.0);
            assert_eq!(node.size().height, LEVEL_ROW_HEIGHT);
        }
    }

    #[test]
    fn clock_sector_sweeps_clockwise_from_twelve_and_clears_without_phase() {
        for phase in [None, Some(0.0), Some(f64::NAN)] {
            assert!(clock_sector_points(phase, 10.0).is_empty());
        }
        for (phase, end) in [(0.25, (10.0, 0.0)), (0.5, (0.0, 10.0)), (0.75, (-10.0, 0.0)), (1.0, (0.0, -10.0))] {
            let points = clock_sector_points(Some(phase), 10.0);
            assert_eq!(points[0], iced::Point::ORIGIN);
            assert!(points[1].x.abs() < 0.001 && (points[1].y + 10.0).abs() < 0.001);
            let last = points.last().unwrap();
            assert!((last.x - end.0).abs() < 0.001 && (last.y - end.1).abs() < 0.001);
        }
    }

    #[test]
    fn wood_frame_draws_border_only_when_requested() {
        use iced::advanced::{layout::{Layout, Limits}, renderer, widget::Tree};
        for (show_border, transparency) in [(false, 0), (true, 0), (true, 50), (true, 100)] {
            let element: Element<'_, ()> = frame(Space::new(10.0, 10.0).into(), show_border, transparency).into();
            let widget = element.as_widget();
            let mut renderer = iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(iced::Font::DEFAULT, 14.0.into()));
            let mut tree = Tree::new(widget);
            let limits = Limits::new(iced::Size::ZERO, iced::Size::new(100.0, 100.0));
            let node = widget.layout(&mut tree, &renderer, &limits);
            assert_eq!(node.size(), iced::Size::new(14.0, 14.0));
            widget.draw(&tree, &mut renderer, &iced::Theme::Dark, &renderer::Style::default(),
                Layout::new(&node), iced::mouse::Cursor::Unavailable, &iced::Rectangle::with_size(node.size()));
            let iced::Renderer::Secondary(renderer) = &mut renderer else { unreachable!() };
            let borders: Vec<_> = renderer.layers().iter().flat_map(|layer| &layer.quads)
                .filter(|(quad, _)| quad.border.width > 0.0).map(|(quad, _)| quad.border).collect();
            if show_border {
                assert_eq!(borders.len(), 1);
                assert_eq!(borders[0].width, 1.0);
                assert_eq!(borders[0].color, with_alpha(Color::from_rgb(0.85, 0.85, 0.85),
                    1.0 - f32::from(transparency) / 100.0));
            } else {
                assert!(borders.is_empty());
            }
        }
    }

    #[test]
    fn screen_background_uses_requested_transparency() {
        assert_eq!(screen_background(0), Color::BLACK);
        assert_eq!(screen_background(50), Color { a: 0.5, ..Color::BLACK });
        assert_eq!(screen_background(100), Color::TRANSPARENT);
    }

    #[test]
    fn multitouch_shape_joins_dot_centers_and_uses_a_convex_polygon_above_two_contacts() {
        assert!(xy_touch_shape(&[(0.0, 0.0)], 120.0).is_none());
        let line = xy_touch_shape(&[(0.0, 0.0), (1.0, 1.0)], 120.0).unwrap();
        assert!(!line.closed);
        assert_eq!(line.vertices, [iced::Point::new(6.0, 6.0), iced::Point::new(114.0, 114.0)]);
        let polygon = xy_touch_shape(&[(0.0, 0.0), (1.0, 1.0), (1.0, 0.0), (0.0, 1.0), (0.5, 0.5)], 120.0).unwrap();
        assert!(polygon.closed);
        assert_eq!(polygon.vertices, [
            iced::Point::new(6.0, 6.0), iced::Point::new(114.0, 6.0),
            iced::Point::new(114.0, 114.0), iced::Point::new(6.0, 114.0),
        ]);
        assert!(xy_touch_shape(&[(f64::NAN, 0.0), (1.0, 1.0)], 120.0).is_none());
    }

    #[test]
    fn bars_are_solid_with_one_translucent_block_at_the_end_of_the_fill() {
        assert_eq!(bar_cells(0.0, 10), BarCells { full: 0, partial: None, empty: 10 });
        assert_eq!(bar_cells(1.0, 10), BarCells { full: 10, partial: None, empty: 0 });
        let half = bar_cells(0.55, 10);
        assert_eq!((half.full, half.empty), (5, 4));
        assert!(half.partial.is_some_and(|alpha| alpha > 0.2 && alpha < 1.0));
        for width in [1, 7, 20] {
            for step in 0..=127 {
                let cells = bar_cells(step as f32 / 127.0, width);
                assert_eq!(cells.full + usize::from(cells.partial.is_some()) + cells.empty, width);
            }
        }
        assert_eq!(bar_cells(f32::NAN, 4), bar_cells(0.0, 4));
        assert_eq!(bar_cells(2.0, 4), bar_cells(1.0, 4));
    }

    #[test]
    fn partial_opacity_grows_with_the_remainder() {
        let low = bar_cells(0.51, 10).partial.unwrap();
        let high = bar_cells(0.59, 10).partial.unwrap();
        assert!(high > low);
    }

    #[test]
    fn xy_dot_stays_inside_the_pad_and_ignores_missing_or_invalid_touches() {
        assert_eq!(xy_dot_offset(None, 100.0), None);
        assert_eq!(xy_dot_offset(Some((f64::NAN, 0.5)), 100.0), None);
        assert_eq!(xy_dot_offset(Some((0.0, 0.0)), 100.0), Some((0.0, 0.0)));
        assert_eq!(xy_dot_offset(Some((1.0, 1.0)), 100.0), Some((88.0, 88.0)));
        assert_eq!(xy_dot_offset(Some((0.5, 0.5)), 100.0), Some((44.0, 44.0)));
        assert_eq!(xy_dot_offset(Some((2.0, -1.0)), 100.0), Some((88.0, 0.0)));
        assert_eq!(xy_dot_offsets(&[(0.0, 0.0), (0.5, 0.5), (f64::NAN, 1.0)], 100.0),
            [(0.0, 0.0), (44.0, 44.0)]);
    }
}
