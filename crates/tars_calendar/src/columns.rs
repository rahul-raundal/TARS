/// Where an event is in its day, if others happen at the same time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Column {
    /// Counted from the left.
    pub index: usize,
    /// How many are beside each other.
    pub of: usize,
}

/// Puts events of one day beside each other where they would overlap. Each has
/// the minutes at which it starts and ends.
pub fn columns(events: &[(u16, u16)]) -> Vec<Column> {
    let mut order: Vec<_> = (0..events.len()).collect();
    // Of those that start together, the longest is at the left.
    order.sort_by_key(|index| {
        let (start, end) = events[*index];
        (start, u16::MAX - end)
    });
    let mut placed = vec![Column { index: 0, of: 1 }; events.len()];
    // Events that overlap, directly or through others, share the width.
    let mut group: Vec<usize> = Vec::new();
    let mut ends: Vec<u16> = Vec::new();
    for index in order {
        let (start, end) = events[index];
        if ends.iter().all(|end| *end <= start) {
            for event in group.drain(..) {
                placed[event].of = ends.len();
            }
            ends.clear();
        }
        let column = ends.iter().position(|end| *end <= start);
        let column = column.unwrap_or_else(|| {
            ends.push(0);
            ends.len() - 1
        });
        ends[column] = end;
        placed[index].index = column;
        group.push(index);
    }
    for event in group {
        placed[event].of = ends.len();
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(events: &[(u16, u16)]) -> Vec<(usize, usize)> {
        let columns = columns(events).into_iter();
        columns.map(|column| (column.index, column.of)).collect()
    }

    #[test]
    fn events_at_the_same_time_share_the_width() {
        assert_eq!(found(&[]), []);
        // One after the other has the whole width.
        assert_eq!(found(&[(0, 60), (60, 90)]), [(0, 1), (0, 1)]);
        assert_eq!(found(&[(0, 60), (30, 90)]), [(0, 2), (1, 2)]);
        // The third fits under the first, and the last is by itself.
        assert_eq!(
            found(&[(30, 120), (0, 60), (60, 90), (120, 130)]),
            [(1, 2), (0, 2), (0, 2), (0, 1)]
        );
        // The longer one is at the left.
        assert_eq!(found(&[(0, 30), (0, 60)]), [(1, 2), (0, 2)]);
    }
}
