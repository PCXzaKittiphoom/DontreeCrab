//! Sample-accurate stereo delay lines used by plug-in delay compensation.
//!
//! A mixer path that carries a latency-inducing plug-in is padded with a delay
//! line so that it lines up with the other paths summed into the same bus or
//! master. The delay is measured in samples, not blocks, so a plug-in that
//! reports an arbitrary latency still stays phase accurate.

/// Largest delay one line may apply, in samples.
///
/// This bounds the memory used when a plug-in reports a broken latency value.
/// 65,536 samples is about 1.5 seconds at 44.1 kHz, well above the latency of
/// normal EQ, compressor and convolution plug-ins.
pub(crate) const MAX_DELAY_SAMPLES: usize = 65_536;

/// A stereo delay line with a settable delay in samples.
#[derive(Debug, Default)]
pub(crate) struct StereoDelay {
    left: Vec<f32>,
    right: Vec<f32>,
    /// Next write position in the ring buffer.
    position: usize,
    /// Delay in samples; 0 bypasses the line entirely.
    delay: usize,
}

impl StereoDelay {
    /// Current delay in samples.
    pub(crate) fn delay(&self) -> usize {
        self.delay
    }

    /// Sets the delay in samples. A delay of 0 releases the buffer.
    ///
    /// `block_size` is the number of samples processed per render block; the
    /// ring buffer keeps an extra block so a whole block can be written before
    /// the delayed copy is read.
    pub(crate) fn set_delay(&mut self, delay: usize, block_size: usize) {
        let delay = delay.min(MAX_DELAY_SAMPLES);
        if delay == 0 {
            self.delay = 0;
            self.left.clear();
            self.right.clear();
            self.position = 0;
            return;
        }
        let needed = delay.saturating_add(block_size.max(1));
        if self.left.len() < needed {
            // Resizing discards the history, which only happens when a
            // plug-in chain changes; the following block is muted briefly
            // instead of replaying stale audio.
            self.left = vec![0.0; needed];
            self.right = vec![0.0; needed];
            self.position = 0;
        }
        self.delay = delay;
        if self.position >= self.left.len() {
            self.position = 0;
        }
    }

    /// Processes a stereo block in place, replacing it with the delayed copy.
    pub(crate) fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        if self.delay == 0 {
            return;
        }
        let capacity = self.left.len();
        if capacity == 0 || self.delay >= capacity {
            return;
        }
        let frames = left.len().min(right.len()).min(capacity);
        for index in 0..frames {
            let read = (self.position + capacity - self.delay) % capacity;
            let input_left = left[index];
            let input_right = right[index];
            left[index] = self.left[read];
            right[index] = self.right[read];
            self.left[self.position] = input_left;
            self.right[self.position] = input_right;
            self.position += 1;
            if self.position == capacity {
                self.position = 0;
            }
        }
    }

    /// Drops the buffered history without changing the configured delay.
    ///
    /// Used after a seek so audio from before the jump cannot be heard in the
    /// compensated path.
    pub(crate) fn clear(&mut self) {
        self.left.fill(0.0);
        self.right.fill(0.0);
        self.position = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_impulse_moves_by_the_exact_sample_count() {
        let mut delay = StereoDelay::default();
        delay.set_delay(7, 32);
        let mut left = vec![0.0f32; 32];
        let mut right = vec![0.0f32; 32];
        left[0] = 1.0;
        right[0] = -1.0;
        delay.process(&mut left, &mut right);
        assert_eq!(left[7], 1.0);
        assert_eq!(right[7], -1.0);
        assert!(left[..7].iter().all(|sample| *sample == 0.0));
        assert!(left[8..].iter().all(|sample| *sample == 0.0));
        assert!(right[..7].iter().all(|sample| *sample == 0.0));
        assert!(right[8..].iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn a_zero_delay_is_a_passthrough() {
        let mut delay = StereoDelay::default();
        delay.set_delay(0, 16);
        let mut left = vec![0.25f32; 16];
        let mut right = vec![-0.5f32; 16];
        let original = left.clone();
        delay.process(&mut left, &mut right);
        assert_eq!(left, original);
    }

    #[test]
    fn clear_drops_the_buffered_history() {
        let mut delay = StereoDelay::default();
        delay.set_delay(4, 16);
        let mut left = vec![0.0f32; 16];
        let mut right = vec![0.0f32; 16];
        left[0] = 1.0;
        right[0] = 1.0;
        delay.process(&mut left, &mut right);
        delay.clear();
        let mut left = vec![0.0f32; 16];
        let mut right = vec![0.0f32; 16];
        delay.process(&mut left, &mut right);
        assert!(
            left.iter().chain(right.iter()).all(|sample| *sample == 0.0),
            "the delay line replayed audio from before the seek"
        );
    }
}
