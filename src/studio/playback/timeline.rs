use motarjem::media::Cue;

#[derive(Default)]
pub(in crate::studio) struct Timeline {
    position: u64,
    duration: u64,
    selected: Option<usize>,
}

impl Timeline {
    pub fn position(&self) -> u64 {
        self.position
    }
    pub fn duration(&self) -> u64 {
        self.duration
    }
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn set_duration(&mut self, duration: u64, cues: &[Cue]) {
        self.duration = duration;
        self.set_position(self.position, cues);
    }

    pub fn set_position(&mut self, time: u64, cues: &[Cue]) {
        self.position = time.min(self.duration);
        self.selected = cues
            .iter()
            .position(|cue| cue.start <= self.position && self.position < cue.end);
    }

    // Editing targets the chosen cue even if video duration isn't available yet.
    pub fn select_cue(&mut self, index: usize, cues: &[Cue]) {
        self.position = cues[index].start;
        self.selected = Some(index);
    }

    pub fn previous_cue(&self, cues: &[Cue]) -> Option<u64> {
        cues.iter()
            .rev()
            .find(|c| c.start < self.position)
            .map(|c| c.start)
    }

    pub fn next_cue(&self, cues: &[Cue]) -> Option<u64> {
        cues.iter()
            .find(|c| c.start > self.position)
            .map(|c| c.start)
    }

    pub fn near_end(&self) -> bool {
        self.position >= self.duration.saturating_sub(80)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cues() -> Vec<Cue> {
        vec![
            Cue {
                start: 100,
                end: 200,
                text: "a".into(),
            },
            Cue {
                start: 300,
                end: 400,
                text: "b".into(),
            },
        ]
    }

    #[test]
    fn active_intervals_are_half_open_and_gaps_clear_selection() {
        let cues = cues();
        let mut t = Timeline::default();
        t.set_duration(400, &cues);
        t.set_position(100, &cues);
        assert_eq!(t.selected(), Some(0));
        t.set_position(199, &cues);
        assert_eq!(t.selected(), Some(0));
        t.set_position(200, &cues);
        assert_eq!(t.selected(), None);
        t.set_position(300, &cues);
        assert_eq!(t.selected(), Some(1));
    }

    #[test]
    fn clamps_end_and_refreshes_selection_on_completion() {
        let cues = cues();
        let mut t = Timeline::default();
        t.set_duration(400, &cues);
        t.set_position(300, &cues);
        assert_eq!(t.selected(), Some(1));
        t.set_position(t.duration(), &cues);
        assert_eq!(t.selected(), None);
        t.set_position(399, &cues);
        assert_eq!(t.selected(), Some(1));
        t.set_position(999, &cues);
        assert_eq!(t.position(), 400);
        assert_eq!(t.selected(), None);
    }

    #[test]
    fn cue_navigation_uses_strictly_neighboring_starts() {
        let cues = cues();
        let mut t = Timeline::default();
        t.set_duration(400, &cues);
        t.set_position(300, &cues);
        assert_eq!(t.previous_cue(&cues), Some(100));
        assert_eq!(t.next_cue(&cues), None);
        t.set_position(100, &cues);
        assert_eq!(t.previous_cue(&cues), None);
        assert_eq!(t.next_cue(&cues), Some(300));
    }

    #[test]
    fn restart_is_near_end_and_selection_can_be_explicit_without_duration() {
        let cues = cues();
        let mut t = Timeline::default();
        t.select_cue(1, &cues);
        assert_eq!(t.position(), 300);
        assert_eq!(t.selected(), Some(1));
        t.set_duration(1000, &cues);
        t.set_position(920, &cues);
        assert!(t.near_end());
        t.set_position(919, &cues);
        assert!(!t.near_end());
    }
}
