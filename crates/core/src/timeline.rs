//! Cutting and moving things along the timeline.

use crate::project::{Clip, MediaSegment};

pub const MIN_SEGMENT: f64 = 0.1;
pub const MIN_CLIP: f64 = 0.05;

/// A stretch of the timeline that was removed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cut {
    pub start: f64,
    pub end: f64,
}

/// The segment playing at a timeline time. The last segment includes its own end.
pub fn segment_at(segments: &[MediaSegment], time: f64) -> Option<&MediaSegment> {
    let last = segments.len().checked_sub(1)?;
    segments.iter().enumerate().find_map(|(index, segment)| {
        let inside = time >= segment.timeline_start
            && (time < segment.timeline_end || (index == last && time <= segment.timeline_end));
        inside.then_some(segment)
    })
}

/// Where a moment of the recording is on the timeline. None when it was cut out of the picture.
pub fn timeline_at(segments: &[MediaSegment], source: f64) -> Option<f64> {
    segments
        .iter()
        .filter(|segment| segment.video_enabled)
        .find(|segment| {
            source >= segment.source_start
                && (source < segment.source_end || (source - segment.source_end).abs() <= 1e-4)
        })
        .map(|segment| segment.timeline_start + (source - segment.source_start) / segment.speed)
}

fn split_key(time: f64) -> i64 {
    (time * 1000.0).round() as i64
}

/// Splits the segment under `time` in two; no change when it is too close to an edge.
pub fn split_segments(segments: &mut Vec<MediaSegment>, time: f64) -> bool {
    let Some(index) = segments.iter().position(|segment| {
        time > segment.timeline_start + MIN_SEGMENT && time < segment.timeline_end - MIN_SEGMENT
    }) else {
        return false;
    };
    let whole = segments[index].clone();
    // A sped-up segment covers more of the recording than of the timeline.
    let source = whole.source_at(time);
    let key = split_key(time);
    let mut left = whole.clone();
    left.id = format!("{}-a-{key}", whole.id);
    left.timeline_end = time;
    left.source_end = source;
    let mut right = whole.clone();
    right.id = format!("{}-b-{key}", whole.id);
    right.timeline_start = time;
    right.source_start = source;
    segments.splice(index..=index, [left, right]);
    true
}

/// Takes `cut` out of the timeline and closes the gap.
pub fn remove_range(segments: &mut Vec<MediaSegment>, cut: Cut) {
    let length = cut.end - cut.start;
    let mut kept = Vec::with_capacity(segments.len() + 1);
    for segment in segments.drain(..) {
        if segment.timeline_end <= cut.start {
            kept.push(segment);
            continue;
        }
        if segment.timeline_start >= cut.end {
            let mut moved = segment;
            moved.timeline_start -= length;
            moved.timeline_end -= length;
            kept.push(moved);
            continue;
        }
        let key = split_key(cut.start);
        if segment.timeline_start < cut.start {
            let mut left = segment.clone();
            left.source_end = segment.source_at(cut.start);
            left.timeline_end = cut.start;
            left.id = format!("{}-a-{key}", segment.id);
            kept.push(left);
        }
        if segment.timeline_end > cut.end {
            let mut right = segment.clone();
            right.source_start = segment.source_at(cut.end);
            right.timeline_start = cut.start;
            right.timeline_end = segment.timeline_end - length;
            right.id = format!("{}-b-{key}", segment.id);
            kept.push(right);
        }
    }
    kept.retain(|segment| segment.timeline_end - segment.timeline_start >= 1e-6);
    *segments = kept;
}

/// Shortens, shifts or drops clips to follow `cut`.
pub fn ripple_clips<C: Clip>(clips: &mut Vec<C>, cut: Cut) {
    let length = cut.end - cut.start;
    let mut kept = Vec::with_capacity(clips.len());
    for mut clip in clips.drain(..) {
        let (start, end) = clip.span();
        // Where each end lands once the cut is closed.
        let close = |time: f64| {
            if time <= cut.start {
                time
            } else if time >= cut.end {
                time - length
            } else {
                cut.start
            }
        };
        let (start, end) = (close(start), close(end));
        if end - start >= MIN_CLIP {
            clip.set_span(start, end);
            kept.push(clip);
        }
    }
    *clips = kept;
}

/// Plays a segment faster or slower, moving everything after it. Returns the new end.
pub fn set_segment_speed(segments: &mut [MediaSegment], index: usize, speed: f64) -> Cut {
    let segment = &mut segments[index];
    let old_end = segment.timeline_end;
    let new_end = segment.timeline_start + (segment.source_end - segment.source_start) / speed;
    segment.speed = speed;
    segment.timeline_end = new_end;
    for later in &mut segments[index + 1..] {
        later.timeline_start += new_end - old_end;
        later.timeline_end += new_end - old_end;
    }
    Cut {
        start: old_end,
        end: new_end,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{Extra, MaskClip};

    fn segment(start: f64, end: f64, speed: f64) -> MediaSegment {
        MediaSegment {
            timeline_start: start,
            timeline_end: end,
            source_start: start,
            source_end: start + (end - start) * speed,
            speed,
            ..MediaSegment::whole_recording(0.0)
        }
    }

    fn mask(start: f64, end: f64) -> MaskClip {
        MaskClip {
            id: "m".into(),
            start,
            end,
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
            kind: "blur".into(),
            blur_amount: 8.0,
            color: "#000".into(),
            extra: Extra::new(),
        }
    }

    #[test]
    fn a_split_keeps_every_frame_once() {
        let mut segments = vec![segment(0.0, 10.0, 2.0)];
        assert!(split_segments(&mut segments, 4.0));
        assert_eq!(segments.len(), 2);
        // 4 timeline seconds at 2x are 8 recorded ones.
        assert_eq!(segments[0].source_end, 8.0);
        assert_eq!(segments[1].source_start, 8.0);
        assert_eq!(segments[1].source_end, 20.0);
    }

    #[test]
    fn a_split_at_an_edge_changes_nothing() {
        let mut segments = vec![segment(0.0, 10.0, 1.0)];
        assert!(!split_segments(&mut segments, 0.05));
        assert_eq!(segments.len(), 1);
    }

    #[test]
    fn removing_a_range_closes_the_gap() {
        let mut segments = vec![segment(0.0, 10.0, 1.0)];
        remove_range(
            &mut segments,
            Cut {
                start: 2.0,
                end: 5.0,
            },
        );
        assert_eq!(segments.len(), 2);
        assert_eq!(
            (segments[0].timeline_end, segments[0].source_end),
            (2.0, 2.0)
        );
        assert_eq!(
            (segments[1].timeline_start, segments[1].source_start),
            (2.0, 5.0)
        );
        assert_eq!(segments[1].timeline_end, 7.0);
    }

    #[test]
    fn clips_follow_a_cut() {
        let cut = Cut {
            start: 2.0,
            end: 5.0,
        };
        let mut clips = vec![
            mask(0.0, 1.0),
            mask(1.0, 3.0),
            mask(2.5, 4.0),
            mask(4.0, 8.0),
            mask(6.0, 7.0),
        ];
        ripple_clips(&mut clips, cut);
        let spans: Vec<_> = clips.iter().map(|clip| clip.span()).collect();
        assert_eq!(spans, [(0.0, 1.0), (1.0, 2.0), (2.0, 5.0), (3.0, 4.0)]);
    }

    #[test]
    fn speed_moves_what_comes_after() {
        let mut segments = vec![segment(0.0, 4.0, 1.0), segment(4.0, 6.0, 1.0)];
        set_segment_speed(&mut segments, 0, 2.0);
        assert_eq!(segments[0].timeline_end, 2.0);
        assert_eq!(
            (segments[1].timeline_start, segments[1].timeline_end),
            (2.0, 4.0)
        );
        assert_eq!(segments[1].source_start, 4.0);
    }
}
