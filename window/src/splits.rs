//! How a tab's area is divided between its panes.

use egui::{Pos2, Rect, Vec2};

pub type PaneId = u64;

/// The width of the line between two panes.
const LINE: f32 = 2.0;
/// How far from the line it can still be grabbed.
const GRAB: f32 = 3.0;
/// The smallest part of a split that a pane can be resized to.
const MIN_RATIO: f32 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// Panes side by side.
    Horizontal,
    /// Panes above each other.
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    fn axis(self) -> Axis {
        match self {
            Self::Left | Self::Right => Axis::Horizontal,
            Self::Up | Self::Down => Axis::Vertical,
        }
    }

    fn is_forward(self) -> bool {
        matches!(self, Self::Right | Self::Down)
    }
}

/// A pane, or two parts next to each other.
#[derive(Debug, PartialEq)]
pub enum Splits {
    Pane(PaneId),
    Pair {
        axis: Axis,
        /// The first part's share of the space.
        ratio: f32,
        parts: Box<[Splits; 2]>,
    },
}

/// The line between the two parts of a pair.
pub struct Divider {
    pub axis: Axis,
    pub line: Rect,
    /// The area of the whole pair.
    area: Rect,
}

impl Divider {
    pub fn grab_area(&self) -> Rect {
        self.line.expand(GRAB).intersect(self.area)
    }

    /// The ratio that puts the line at a position.
    pub fn ratio_at(&self, pos: Pos2) -> f32 {
        let part = (pos - self.area.min) / self.area.size();
        match self.axis {
            Axis::Horizontal => part.x,
            Axis::Vertical => part.y,
        }
    }
}

/// Where everything in a tab is.
#[derive(Default)]
pub struct Placement {
    pub panes: Vec<(PaneId, Rect)>,
    /// In the order that `Splits::set_ratio` counts them.
    pub dividers: Vec<Divider>,
}

impl Placement {
    pub fn pane_at(&self, pos: Pos2) -> Option<PaneId> {
        if self.dividers.iter().any(|d| d.grab_area().contains(pos)) {
            return None;
        }
        let pane = self.panes.iter().find(|(_, rect)| rect.contains(pos));
        pane.map(|(id, _)| *id)
    }

    /// The pane next to `id`. If there are several, the one that shares the longest edge.
    pub fn neighbor(&self, id: PaneId, direction: Direction) -> Option<PaneId> {
        let (_, from) = self.panes.iter().find(|(pane, _)| *pane == id)?;
        let shared_edge = |to: &Rect| {
            let gap = match direction {
                Direction::Left => from.min.x - to.max.x,
                Direction::Right => to.min.x - from.max.x,
                Direction::Up => from.min.y - to.max.y,
                Direction::Down => to.min.y - from.max.y,
            };
            let shared = from.intersect(*to).size();
            let shared = match direction.axis() {
                Axis::Horizontal => shared.y,
                Axis::Vertical => shared.x,
            };
            ((-0.5..LINE + 0.5).contains(&gap) && shared > 0.0).then_some(shared)
        };
        self.panes
            .iter()
            .filter_map(|(pane, rect)| Some((*pane, shared_edge(rect)?)))
            .max_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(pane, _)| pane)
    }

    pub fn any_neighbor(&self, id: PaneId) -> Option<PaneId> {
        use Direction::{Down, Left, Right, Up};
        [Left, Up, Right, Down]
            .into_iter()
            .find_map(|direction| self.neighbor(id, direction))
    }
}

impl Splits {
    pub fn contains(&self, id: PaneId) -> bool {
        match self {
            Self::Pane(pane) => *pane == id,
            Self::Pair { parts, .. } => parts.iter().any(|part| part.contains(id)),
        }
    }

    pub fn first(&self) -> PaneId {
        match self {
            Self::Pane(pane) => *pane,
            Self::Pair { parts, .. } => parts[0].first(),
        }
    }

    /// Gives half of a pane's space to a new pane.
    pub fn split(&mut self, id: PaneId, axis: Axis, new: PaneId) {
        match self {
            Self::Pane(pane) if *pane == id => {
                *self = Self::Pair {
                    axis,
                    ratio: 0.5,
                    parts: Box::new([Self::Pane(id), Self::Pane(new)]),
                };
            }
            Self::Pane(_) => {}
            Self::Pair { parts, .. } => {
                for part in parts.iter_mut() {
                    part.split(id, axis, new);
                }
            }
        }
    }

    /// Takes a pane out. Its neighbor in the pair gets the space. None if nothing is left.
    pub fn without(self, id: PaneId) -> Option<Self> {
        match self {
            Self::Pane(pane) => (pane != id).then_some(self),
            Self::Pair { axis, ratio, parts } => {
                let [first, second] = *parts;
                match (first.without(id), second.without(id)) {
                    (Some(first), Some(second)) => Some(Self::Pair {
                        axis,
                        ratio,
                        parts: Box::new([first, second]),
                    }),
                    (first, second) => first.or(second),
                }
            }
        }
    }

    pub fn place(&self, area: Rect) -> Placement {
        let mut placement = Placement::default();
        self.place_into(area, &mut placement);
        placement
    }

    fn place_into(&self, area: Rect, placement: &mut Placement) {
        let (axis, ratio, parts) = match self {
            Self::Pane(id) => return placement.panes.push((*id, area)),
            Self::Pair { axis, ratio, parts } => (*axis, *ratio, parts),
        };
        let mut first = area;
        let mut second = area;
        let line = match axis {
            Axis::Horizontal => {
                let middle = area.min.x + area.width() * ratio;
                first.max.x = middle - LINE / 2.0;
                second.min.x = middle + LINE / 2.0;
                Rect::from_min_max(first.right_top(), second.left_bottom())
            }
            Axis::Vertical => {
                let middle = area.min.y + area.height() * ratio;
                first.max.y = middle - LINE / 2.0;
                second.min.y = middle + LINE / 2.0;
                Rect::from_min_max(first.left_bottom(), second.right_top())
            }
        };
        placement.dividers.push(Divider { axis, line, area });
        parts[0].place_into(first, placement);
        parts[1].place_into(second, placement);
    }

    /// Moves a divider, given its index in `Placement::dividers`.
    pub fn set_ratio(&mut self, divider: usize, new: f32) {
        self.set_ratio_from(divider, new);
    }

    /// Counts down through the pairs. None once the divider was found.
    fn set_ratio_from(&mut self, divider: usize, new: f32) -> Option<usize> {
        let Self::Pair { ratio, parts, .. } = self else {
            return Some(divider);
        };
        let Some(rest) = divider.checked_sub(1) else {
            *ratio = new.clamp(MIN_RATIO, 1.0 - MIN_RATIO);
            return None;
        };
        let rest = parts[0].set_ratio_from(rest, new)?;
        parts[1].set_ratio_from(rest, new)
    }

    /// Moves the closest divider around a pane that can go in that direction. False if there is none.
    pub fn nudge(&mut self, id: PaneId, direction: Direction) -> bool {
        const STEP: f32 = 0.05;
        let Self::Pair { axis, ratio, parts } = self else {
            return false;
        };
        let Some(part) = parts.iter_mut().find(|part| part.contains(id)) else {
            return false;
        };
        if part.nudge(id, direction) {
            return true;
        }
        if *axis != direction.axis() {
            return false;
        }
        let step = if direction.is_forward() { STEP } else { -STEP };
        *ratio = (*ratio + step).clamp(MIN_RATIO, 1.0 - MIN_RATIO);
        true
    }
}

/// Whether a pane is big enough to split.
pub fn can_split(size: Vec2, axis: Axis) -> bool {
    match axis {
        Axis::Horizontal => size.x >= 160.0,
        Axis::Vertical => size.y >= 100.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        min: Pos2::new(0.0, 20.0),
        max: Pos2::new(1000.0, 620.0),
    };

    /// 1 on the left, 2 above 3 on the right.
    fn three() -> Splits {
        let mut splits = Splits::Pane(1);
        splits.split(1, Axis::Horizontal, 2);
        splits.split(2, Axis::Vertical, 3);
        splits
    }

    fn rect_of(placement: &Placement, id: PaneId) -> Rect {
        placement
            .panes
            .iter()
            .find(|(pane, _)| *pane == id)
            .unwrap()
            .1
    }

    #[test]
    fn places_panes_without_overlap() {
        let placement = three().place(AREA);
        let rect = |min: [f32; 2], max: [f32; 2]| Rect::from_min_max(min.into(), max.into());
        assert_eq!(rect_of(&placement, 1), rect([0.0, 20.0], [499.0, 620.0]));
        assert_eq!(rect_of(&placement, 2), rect([501.0, 20.0], [1000.0, 319.0]));
        assert_eq!(
            rect_of(&placement, 3),
            rect([501.0, 321.0], [1000.0, 620.0])
        );
        assert_eq!(placement.dividers.len(), 2);
        assert_eq!(placement.pane_at(Pos2::new(700.0, 500.0)), Some(3));
        assert_eq!(placement.pane_at(Pos2::new(500.0, 100.0)), None);
        assert_eq!(placement.pane_at(Pos2::new(700.0, 10.0)), None);
    }

    #[test]
    fn finds_neighbors() {
        let mut splits = three();
        let placement = splits.place(AREA);
        assert_eq!(placement.neighbor(2, Direction::Left), Some(1));
        assert_eq!(placement.neighbor(3, Direction::Left), Some(1));
        assert_eq!(placement.neighbor(3, Direction::Up), Some(2));
        assert_eq!(placement.neighbor(2, Direction::Down), Some(3));
        assert_eq!(placement.neighbor(2, Direction::Right), None);
        assert_eq!(placement.neighbor(1, Direction::Up), None);

        splits.set_ratio(1, 0.3);
        let placement = splits.place(AREA);
        assert_eq!(placement.neighbor(1, Direction::Right), Some(3));
    }

    #[test]
    fn closing_gives_space_to_the_neighbor() {
        let splits = three().without(1).unwrap();
        assert_eq!(splits.place(AREA).panes[0].1.width(), AREA.width());
        let splits = splits.without(3).unwrap();
        assert_eq!(splits, Splits::Pane(2));
        assert_eq!(splits.without(2), None);
    }

    #[test]
    fn moves_dividers() {
        let mut splits = three();
        let right = |splits: &Splits| rect_of(&splits.place(AREA), 3);

        let ratio = splits.place(AREA).dividers[1].ratio_at(Pos2::new(700.0, 170.0));
        splits.set_ratio(1, ratio);
        assert_eq!(right(&splits).min, Pos2::new(501.0, 171.0));
        splits.set_ratio(0, -5.0);
        assert_eq!(right(&splits).min, Pos2::new(101.0, 171.0));

        assert!(splits.nudge(3, Direction::Right));
        assert_eq!(right(&splits).min, Pos2::new(151.0, 171.0));
        assert!(!splits.nudge(1, Direction::Down));
    }
}
