use motarjem::{
    library::{Library, Settings},
    media::Cue,
};

/// A draft owns only provisional values. Cancelling simply drops it.
pub(in crate::studio) struct CaptionDraft {
    pub index: usize,
    pub cue: Cue,
    pub position: (u8, u8),
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::studio) enum Change {
    Unchanged,
    PositionOnly,
    Text,
}

impl CaptionDraft {
    pub fn new(index: usize, cues: &[Cue], prefs: &Settings) -> Self {
        let cue = &cues[index];
        Self {
            index,
            cue: cue.clone(),
            position: (prefs.caption_x, prefs.caption_y),
        }
    }

    pub fn moved(&self, prefs: &Settings) -> bool {
        self.position != (prefs.caption_x, prefs.caption_y)
    }

    pub fn change(&self, cues: &[Cue], prefs: &Settings) -> Change {
        if self.cue.text.trim() != cues[self.index].text {
            Change::Text
        } else if self.moved(prefs) {
            Change::PositionOnly
        } else {
            Change::Unchanged
        }
    }

    pub fn apply(
        &self,
        cues: &mut [Cue],
        prefs: &mut Settings,
        db: &Library,
    ) -> anyhow::Result<Change> {
        let change = self.change(cues, prefs);
        // A failed write must leave the original cue and preferences intact for retry.
        if self.moved(prefs) {
            save_position(db, prefs, self.position)?;
        }
        if change == Change::Text {
            cues[self.index].text = self.cue.text.trim().to_owned();
        }
        Ok(change)
    }
}

pub(in crate::studio) fn save_position(
    db: &Library,
    prefs: &mut Settings,
    position: (u8, u8),
) -> anyhow::Result<()> {
    let mut next = prefs.clone();
    (next.caption_x, next.caption_y) = position;
    db.save(&next)?;
    *prefs = next;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn captions() -> [Cue; 1] {
        [Cue {
            start: 10,
            end: 50,
            text: "سلام دنیا".into(),
        }]
    }

    #[test]
    fn failed_save_keeps_both_changes_for_retry() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Library(dir.path().to_owned());
        let mut prefs = Settings::default();
        let mut cues = captions();
        db.save(&prefs)?;
        let mut draft = CaptionDraft::new(0, &cues, &prefs);
        draft.cue.text = "  سلام ۱۲۳ 🌍  ".into();
        draft.position = (60, 50);
        let blocked = Library(db.0.join("preferences.json"));
        assert!(draft.apply(&mut cues, &mut prefs, &blocked).is_err());
        assert_eq!(cues[0].text, "سلام دنیا");
        assert_eq!((prefs.caption_x, prefs.caption_y), (50, 75));
        assert_eq!(draft.change(&cues, &prefs), Change::Text);
        assert!(draft.moved(&prefs));
        assert_eq!(draft.apply(&mut cues, &mut prefs, &db)?, Change::Text);
        assert_eq!(cues[0].text, "سلام ۱۲۳ 🌍");
        let saved = db.load();
        assert_eq!((saved.caption_x, saved.caption_y), (60, 50));
        assert_eq!(draft.change(&cues, &prefs), Change::Unchanged);
        Ok(())
    }

    #[test]
    fn cancelled_position_stays_out_of_unrelated_saves() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Library(dir.path().to_owned());
        let mut prefs = Settings::default();
        let mut cues = captions();
        let mut draft = CaptionDraft::new(0, &cues, &prefs);
        draft.position = (65, 50);
        draft.cue.text.clear();
        prefs.zoom = 110;
        db.save(&prefs)?;
        drop(draft);
        let mut reopened = CaptionDraft::new(0, &cues, &db.load());
        assert_eq!(reopened.position, (50, 75));
        assert_eq!(reopened.cue.text, "سلام دنیا");
        reopened.position = (40, 20);
        assert_eq!(
            reopened.apply(&mut cues, &mut prefs, &db)?,
            Change::PositionOnly
        );
        let saved = db.load();
        assert_eq!(
            (saved.caption_x, saved.caption_y, saved.zoom),
            (40, 20, 110)
        );
        Ok(())
    }

    #[test]
    fn hiding_a_caption_needs_no_preferences_write() -> anyhow::Result<()> {
        let mut prefs = Settings::default();
        let mut cues = captions();
        let mut draft = CaptionDraft::new(0, &cues, &prefs);
        draft.cue.text = "  \n ".into();
        let dir = tempfile::tempdir()?;
        let db = Library(dir.path().join("unused"));
        assert_eq!(draft.apply(&mut cues, &mut prefs, &db)?, Change::Text);
        assert!(cues[0].text.is_empty());
        assert!(!db.0.exists());
        Ok(())
    }

    #[test]
    fn editor_draft_keeps_raw_cue_digits_until_an_edit() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Library(dir.path().to_owned());
        let mut prefs = Settings::default();
        let mut cues = [Cue {
            start: 0,
            end: 10,
            text: "Take 12 and ۳".into(),
        }];
        let draft = CaptionDraft::new(0, &cues, &prefs);
        assert_eq!(draft.cue.text, "Take 12 and ۳");
        assert_eq!(draft.change(&cues, &prefs), Change::Unchanged);
        assert_eq!(draft.apply(&mut cues, &mut prefs, &db)?, Change::Unchanged);
        assert_eq!(cues[0].text, "Take 12 and ۳");
        Ok(())
    }
}
