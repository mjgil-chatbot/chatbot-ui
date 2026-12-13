use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub id: u64,
    pub height: f32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    pub id: u64,
    pub within: f32,
}

/// Exact row geometry for the resident window. Unfetched pages have no
/// speculative extent. Coordinates stay small even after many page loads.
pub struct Geometry {
    pub rows: Vec<Row>,
    tops: Vec<f32>,
    gap: f32,
}
impl Geometry {
    pub fn new(rows: Vec<Row>, gap: f32) -> Self {
        assert!(gap.is_finite() && gap >= 0.0);
        let mut tops = Vec::with_capacity(rows.len() + 1);
        tops.push(0.0);
        let mut ids = std::collections::HashSet::new();
        for row in &rows {
            assert!(row.height.is_finite() && row.height > 0.0);
            assert!(ids.insert(row.id), "row IDs must be unique");
            tops.push(tops.last().unwrap() + row.height + gap);
        }
        Self { rows, tops, gap }
    }
    pub fn total(&self) -> f32 {
        (self.tops.last().unwrap() - self.gap).max(0.0)
    }
    pub fn top(&self, index: usize) -> f32 {
        self.tops[index]
    }
    pub fn visible(&self, offset: f32, height: f32, overscan: f32) -> Range<usize> {
        if self.rows.is_empty() {
            return 0..0;
        }
        let start = (offset - overscan).max(0.0);
        let end = offset + height + overscan;
        let first = self
            .tops
            .partition_point(|y| *y <= start)
            .saturating_sub(1)
            .min(self.rows.len());
        let last = self.tops[..self.rows.len()]
            .partition_point(|y| *y < end)
            .max(first);
        first..last
    }
    pub fn anchor(&self, offset: f32) -> Option<Anchor> {
        if self.rows.is_empty() {
            return None;
        }
        let mut i = self
            .tops
            .partition_point(|y| *y <= offset)
            .saturating_sub(1)
            .min(self.rows.len() - 1);
        // A gap belongs to the next row, with a negative intra-row offset.
        if offset - self.tops[i] > self.rows[i].height && i + 1 < self.rows.len() {
            i += 1;
        }
        Some(Anchor {
            id: self.rows[i].id,
            within: offset - self.tops[i],
        })
    }
    pub fn restore(&self, anchor: Anchor, viewport: f32) -> Option<f32> {
        let i = self.rows.iter().position(|r| r.id == anchor.id)?;
        Some(
            (self.tops[i] + anchor.within.clamp(-self.gap, self.rows[i].height))
                .clamp(0.0, self.max_offset(viewport)),
        )
    }
    pub fn max_offset(&self, viewport: f32) -> f32 {
        (self.total() - viewport).max(0.0)
    }
    pub fn reconcile(
        &self,
        new: &Self,
        offset: f32,
        old_viewport: f32,
        new_viewport: f32,
        follow: bool,
    ) -> f32 {
        if follow && (self.max_offset(old_viewport) - offset).abs() <= 1.0 {
            return new.max_offset(new_viewport);
        }
        self.anchor(offset)
            .and_then(|a| new.restore(a, new_viewport))
            .unwrap_or_else(|| offset.clamp(0.0, new.max_offset(new_viewport)))
    }
}
