//! Where phrases start and end in speech that is still going on, and which of them is worth
//! recognizing next.
//!
//! The model has no streaming mode: it takes a whole piece of sound. So the open phrase is
//! recognized again from its start as it grows, which is the draft, and frozen once the speaker
//! pauses. Nothing is queued: whoever has time asks what is worth doing now, and gets the
//! latest sound, however long the last answer took.

use std::ops::Range;
use std::time::Duration;

pub const SAMPLE_RATE: usize = 16_000;
/// What one probability of the voice detector covers.
pub const FRAME: usize = 512;

const SPEECH: f32 = 0.5;
/// Below this a voice that was heard is gone; in between nothing changes.
const SILENCE: f32 = 0.35;
/// So many frames of voice open a phrase: a click is shorter.
const OPENS_AFTER: usize = 4;
/// A silence this long ends the phrase.
const PAUSE: usize = seconds(0.7);
/// Kept before the first and after the last sound of a voice: consonants the detector misses.
const PADDING: usize = seconds(0.3);
/// A phrase that goes on for longer is cut, so that a draft stays quick to make.
const LONGEST: usize = seconds(18.0);
/// Where the cut of a long phrase is looked for, counted back from its end.
const CUT_FROM: usize = seconds(8.0);
const CUT_TO: usize = seconds(1.0);
const CUT_WINDOW: usize = seconds(0.16);

/// New sound worth another draft.
const DRAFT_EVERY: usize = seconds(0.5);
/// Drafts take at most this share of the time.
const DRAFT_SHARE: f64 = 0.5;
/// A machine that needs longer for one draft shows text at the pauses only.
const SLOWEST_DRAFT: f64 = 1.5;

const fn seconds(seconds: f64) -> usize {
    (seconds * SAMPLE_RATE as f64) as usize
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Job {
    /// Recognize the open phrase as far as it goes.
    Draft(Range<usize>),
    /// Recognize a phrase that ended, for good.
    Freeze(Range<usize>),
}

impl Job {
    pub fn range(&self) -> Range<usize> {
        match self {
            Self::Draft(range) | Self::Freeze(range) => range.clone(),
        }
    }
}

struct Open {
    start: usize,
    /// The end of the last frame with a voice in it.
    voice_end: usize,
}

/// Follows one recording. Positions are samples from its start.
#[derive(Default)]
pub struct Phrases {
    heard: usize,
    voiced_run: usize,
    open: Option<Open>,
    /// Phrases that ended and wait to be recognized.
    ended: Vec<Range<usize>>,
    /// Sound before this belongs to phrases that ended.
    taken: usize,
    voice: Option<Range<usize>>,
    /// How far the last draft reached.
    drafted: usize,
    /// Seconds of work per second of sound, as measured last and the time before.
    costs: (f64, f64),
    committed: String,
    draft: String,
}

impl Phrases {
    /// The next frames, by the probability of a voice in each. `sound` is the whole recording
    /// so far, these frames included.
    pub fn hear(&mut self, probabilities: &[f32], sound: &[f32]) {
        for &probability in probabilities {
            let frame = self.heard..self.heard + FRAME;
            self.heard = frame.end;
            self.hear_frame(probability, frame);
            self.cut_long(sound);
        }
    }

    fn hear_frame(&mut self, probability: f32, frame: Range<usize>) {
        let voiced = probability >= if self.open.is_some() { SILENCE } else { SPEECH };
        if voiced {
            self.voiced_run += 1;
        } else {
            self.voiced_run = 0;
        }
        match &mut self.open {
            Some(open) if voiced => {
                open.voice_end = frame.end;
                self.extend_voice(frame);
            }
            Some(open) if frame.end - open.voice_end >= PAUSE => {
                let phrase = open.start..(open.voice_end + PADDING).min(frame.end);
                self.end_phrase(phrase);
                self.open = None;
            }
            Some(_) => {}
            None if self.voiced_run >= OPENS_AFTER => {
                let first = frame.end - self.voiced_run * FRAME;
                let start = first.saturating_sub(PADDING).max(self.taken);
                self.open = Some(Open { start, voice_end: frame.end });
                // Counted from the voice: of less than that the model makes any word.
                self.drafted = first;
                self.extend_voice(first..frame.end);
            }
            None => {}
        }
    }

    fn extend_voice(&mut self, frame: Range<usize>) {
        let start = self.voice.as_ref().map_or(frame.start, |voice| voice.start);
        self.voice = Some(start..frame.end);
    }

    fn end_phrase(&mut self, phrase: Range<usize>) {
        self.taken = phrase.end;
        self.ended.push(phrase);
    }

    fn cut_long(&mut self, sound: &[f32]) {
        let heard = self.heard.min(sound.len());
        let Some(open) = &mut self.open else { return };
        if heard.saturating_sub(open.start) < LONGEST {
            return;
        }
        let from = heard - CUT_FROM;
        let cut = from + quietest(&sound[from..heard - CUT_TO]);
        let phrase = open.start..cut;
        open.start = cut;
        self.drafted = cut;
        self.end_phrase(phrase);
    }

    /// What is worth recognizing now.
    pub fn next_job(&self) -> Option<Job> {
        if let Some(phrase) = self.ended.first() {
            return Some(Job::Freeze(phrase.clone()));
        }
        let open = self.open.as_ref()?;
        // Only silence since the last draft: the same words again.
        if open.voice_end <= self.drafted {
            return None;
        }
        // One slow run says little: the first after a model is loaded, or a machine busy for a
        // moment. Two in a row do.
        let cost = self.costs.0.min(self.costs.1);
        let expected = cost * samples_to_seconds(self.heard - open.start);
        if expected > SLOWEST_DRAFT {
            return None;
        }
        let wait = seconds(expected / DRAFT_SHARE).max(DRAFT_EVERY);
        (self.heard - self.drafted >= wait).then_some(Job::Draft(open.start..self.heard))
    }

    /// The text of `job`, and how long it took. Returns whether anything shown changed.
    pub fn done(&mut self, job: &Job, text: &str, took: Duration) -> bool {
        let range = job.range();
        let cost = took.as_secs_f64() / samples_to_seconds(range.len()).max(1.0);
        self.costs = (cost, self.costs.0);
        let text = text.trim();
        match job {
            Job::Draft(_) => {
                self.drafted = range.end;
                // The model ends whatever it hears with a full stop, which would come and go.
                let text = text.strip_suffix('.').unwrap_or(text);
                if self.draft == text {
                    return false;
                }
                self.draft = text.to_owned();
            }
            Job::Freeze(_) => {
                self.ended.retain(|ended| *ended != range);
                self.draft.clear();
                if !text.is_empty() {
                    if !self.committed.is_empty() {
                        self.committed.push(' ');
                    }
                    self.committed.push_str(text);
                }
            }
        }
        true
    }

    pub fn committed(&self) -> &str {
        &self.committed
    }

    pub fn draft(&self) -> &str {
        &self.draft
    }

    /// From the first sound of a voice to the last, with some room around; none when nobody
    /// spoke. The model is given nothing else: on silence it makes words up.
    pub fn voice(&self) -> Option<Range<usize>> {
        let voice = self.voice.as_ref()?;
        Some(voice.start.saturating_sub(PADDING)..voice.end + PADDING)
    }
}

fn samples_to_seconds(samples: usize) -> f64 {
    samples as f64 / SAMPLE_RATE as f64
}

/// The middle of the quietest moment: most likely between two words.
fn quietest(sound: &[f32]) -> usize {
    let step = CUT_WINDOW / 4;
    let energy = |start: usize| -> f32 {
        sound[start..start + CUT_WINDOW].iter().map(|sample| sample * sample).sum()
    };
    (0..=sound.len().saturating_sub(CUT_WINDOW) / step)
        .map(|index| index * step)
        .filter(|start| start + CUT_WINDOW <= sound.len())
        .min_by(|a, b| energy(*a).total_cmp(&energy(*b)))
        .map_or(sound.len(), |start| start + CUT_WINDOW / 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUICK: Duration = Duration::from_millis(50);

    struct Recording {
        phrases: Phrases,
        sound: Vec<f32>,
    }

    impl Recording {
        fn new() -> Self {
            Self { phrases: Phrases::default(), sound: Vec::new() }
        }

        fn add(&mut self, length: f64, probability: f32, loudness: f32) {
            for _ in 0..seconds(length) / FRAME {
                self.sound.extend([loudness; FRAME]);
                self.phrases.hear(&[probability], &self.sound);
            }
        }

        fn speak(&mut self, length: f64) {
            self.add(length, 0.9, 0.5);
        }

        fn pause(&mut self, length: f64) {
            self.add(length, 0.01, 0.0);
        }

        fn answer(&mut self, text: &str, took: Duration) -> Job {
            let job = self.phrases.next_job().expect("something to recognize");
            self.phrases.done(&job, text, took);
            job
        }
    }

    #[test]
    fn silence_and_clicks_are_never_recognized() {
        let mut recording = Recording::new();
        recording.pause(5.0);
        recording.speak(0.07);
        recording.pause(5.0);
        assert_eq!(recording.phrases.next_job(), None);
        assert_eq!(recording.phrases.voice(), None);
    }

    #[test]
    fn an_open_phrase_is_drafted_again_from_its_start() {
        let mut recording = Recording::new();
        recording.pause(2.0);
        recording.speak(0.6);
        let first = recording.answer("add", QUICK);
        assert_eq!(recording.phrases.next_job(), None, "nothing new was said yet");
        recording.speak(0.6);
        let second = recording.answer("add a wave", QUICK);
        assert!(matches!((&first, &second), (Job::Draft(_), Job::Draft(_))));
        assert_eq!(first.range().start, second.range().start);
        assert!(second.range().end > first.range().end);
        assert!(first.range().start < seconds(2.0) && first.range().start > seconds(1.5));
        assert_eq!((recording.phrases.committed(), recording.phrases.draft()), ("", "add a wave"));
    }

    #[test]
    fn a_pause_freezes_the_phrase_and_the_next_one_starts_after_it() {
        let mut recording = Recording::new();
        recording.speak(1.5);
        recording.answer("add a wav", QUICK);
        recording.pause(1.0);
        let frozen = recording.answer("Add a wave.", QUICK);
        assert!(matches!(frozen, Job::Freeze(_)));
        assert_eq!((recording.phrases.committed(), recording.phrases.draft()), ("Add a wave.", ""));
        assert_eq!(recording.phrases.next_job(), None, "silence after a phrase is left alone");

        recording.speak(1.0);
        let next = recording.answer("then", QUICK);
        assert!(next.range().start >= frozen.range().end);
        assert_eq!(recording.phrases.committed(), "Add a wave.");
        recording.pause(1.0);
        recording.answer("Then commit it.", QUICK);
        assert_eq!(recording.phrases.committed(), "Add a wave. Then commit it.");
    }

    #[test]
    fn a_short_break_keeps_the_phrase_open_and_costs_no_draft() {
        let mut recording = Recording::new();
        recording.speak(1.0);
        recording.pause(0.1);
        let draft = recording.answer("one", QUICK);
        recording.pause(0.5);
        assert_eq!(recording.phrases.next_job(), None);
        recording.speak(0.5);
        assert_eq!(recording.answer("one two", QUICK).range().start, draft.range().start);
    }

    #[test]
    fn a_long_phrase_is_cut_where_it_is_quietest() {
        let mut recording = Recording::new();
        recording.speak(13.0);
        // Between two words: too short for the detector, but quiet.
        recording.add(0.2, 0.6, 0.0);
        recording.speak(6.0);
        let job = recording.answer("the first part", QUICK);
        let Job::Freeze(range) = job else { panic!("not frozen: {job:?}") };
        assert!(range.end > seconds(12.9) && range.end < seconds(13.3), "{range:?}");
        let rest = recording.answer("the rest", QUICK);
        assert_eq!(rest.range().start, range.end, "no sound is lost at the cut");
        assert_eq!(recording.phrases.committed(), "the first part");
        assert_eq!(recording.phrases.draft(), "the rest");
    }

    #[test]
    fn one_slow_draft_does_not_stop_the_live_text() {
        let mut recording = Recording::new();
        recording.speak(1.0);
        recording.answer("one", Duration::from_secs(3));
        recording.speak(3.0);
        assert!(matches!(recording.phrases.next_job(), Some(Job::Draft(_))));
    }

    #[test]
    fn a_slow_machine_drafts_less_often_and_then_only_at_pauses() {
        let mut recording = Recording::new();
        recording.speak(2.0);
        // 0.25 s of work per second of sound.
        recording.answer("one", Duration::from_millis(500));
        recording.speak(0.6);
        recording.answer("one", Duration::from_millis(650));
        recording.speak(0.6);
        assert_eq!(recording.phrases.next_job(), None, "half a second is not enough here");
        recording.speak(2.4);
        let caught_up = recording.answer("one two", Duration::from_secs(4));
        assert_eq!(caught_up.range().end, recording.phrases.heard, "one draft, of all there is");
        recording.speak(8.0);
        assert_eq!(recording.phrases.next_job(), None, "a draft would take too long");
        recording.pause(1.0);
        assert!(matches!(recording.phrases.next_job(), Some(Job::Freeze(_))));
    }
}
