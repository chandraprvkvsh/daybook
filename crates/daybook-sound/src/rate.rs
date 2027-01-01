/// Changes the sample rate: a mean over each step when it falls, a line between samples when it rises. Good enough for
/// speech.
pub struct Resampler {
    step: f64,
    /// Where the next output sample is in `kept`.
    at: f64,
    kept: Vec<f32>,
}

impl Resampler {
    pub fn new(from: usize, to: usize) -> Self {
        Self {
            step: from as f64 / to as f64,
            at: 0.0,
            kept: Vec::new(),
        }
    }

    pub fn push(&mut self, input: &[f32], out: &mut Vec<f32>) {
        self.kept.extend(input);
        let width = self.step.max(1.0).ceil() as usize;
        while (self.at as usize) + width < self.kept.len() {
            let i = self.at as usize;
            out.push(if self.step > 1.0 {
                self.kept[i..i + width].iter().sum::<f32>() / width as f32
            } else {
                let part = (self.at - i as f64) as f32;
                self.kept[i] * (1.0 - part) + self.kept[i + 1] * part
            });
            self.at += self.step;
        }
        let used = (self.at as usize).min(self.kept.len());
        self.kept.drain(..used);
        self.at -= used as f64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_keeps_its_pitch_and_length_in_pieces() {
        for (from, to) in [(48_000, 16_000), (44_100, 16_000), (24_000, 48_000), (24_000, 44_100)] {
            let tone: Vec<f32> = (0..from)
                .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / from as f32).sin())
                .collect();
            let (mut r, mut out) = (Resampler::new(from, to), Vec::new());
            tone.chunks(333).for_each(|c| r.push(c, &mut out));
            assert!(out.len().abs_diff(to) < 10, "{from} {to}: {}", out.len());
            let crossings = out.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
            assert!(crossings.abs_diff(440) <= 1, "{from} {to}: {crossings}");
        }
    }
}
