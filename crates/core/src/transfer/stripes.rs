//! Sharing one file out among several channels.

use std::{collections::VecDeque, sync::Mutex};

use super::lock;

/// Hands out the pieces of a file, and knows up to where it is surely written.
///
/// A server only lets a certain amount of data wait in each channel. On distant
/// servers that is what limits the speed, so a large file uses several.
#[derive(Debug)]
pub(super) struct Stripes {
    size: u64,
    stripe: u64,
    /// Pieces of each channel that may not have been confirmed.
    unconfirmed: usize,
    state: Mutex<State>,
}

#[derive(Debug)]
struct State {
    next: u64,
    /// Where the latest pieces of each channel start, oldest first.
    recent: Vec<VecDeque<u64>>,
}

impl Stripes {
    /// `window` is what a channel sends without waiting for confirmation.
    pub(super) fn new(offset: u64, size: u64, stripe: u64, window: u64, channels: usize) -> Self {
        // One more for the piece being sent, and another one for the ends of the
        // window, which may fall in the middle of a piece.
        let unconfirmed = usize::try_from(window / stripe).unwrap_or(usize::MAX - 3) + 3;
        Self {
            size,
            stripe,
            unconfirmed,
            state: Mutex::new(State {
                next: offset,
                recent: vec![VecDeque::new(); channels],
            }),
        }
    }

    /// Whether everything fits in one piece.
    pub(super) fn is_single(&self) -> bool {
        self.size <= self.stripe
    }

    /// Gives a channel its next piece, as its position and length.
    pub(super) fn claim(&self, channel: usize) -> Option<(u64, u64)> {
        let mut state = lock(&self.state);
        let start = state.next;
        if start >= self.size {
            return None;
        }
        let length = self.stripe.min(self.size - start);
        state.next = start + length;
        let recent = &mut state.recent[channel];
        recent.push_back(start);
        if recent.len() > self.unconfirmed {
            recent.pop_front();
        }
        Some((start, length))
    }

    /// Everything before this position has been written.
    pub(super) fn confirmed(&self) -> u64 {
        let state = lock(&self.state);
        state
            .recent
            .iter()
            .filter_map(|recent| recent.front().copied())
            .min()
            .unwrap_or(state.next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_should_cover_the_rest_of_the_file_once() {
        let stripes = Stripes::new(5, 30, 10, 0, 2);
        let pieces: Vec<_> = [0, 1, 0, 1].map(|channel| stripes.claim(channel)).into();
        assert_eq!(pieces, [Some((5, 10)), Some((15, 10)), Some((25, 5)), None]);
    }

    #[test]
    fn nothing_should_be_confirmed_while_it_may_be_travelling() {
        let stripes = Stripes::new(0, 1000, 10, 20, 1);
        for _ in 0..5 {
            stripes.claim(0);
        }
        assert_eq!(stripes.confirmed(), 0);
    }

    #[test]
    fn slowest_channel_should_decide_what_is_confirmed() {
        let stripes = Stripes::new(0, 1000, 10, 0, 2);
        stripes.claim(0);
        for _ in 0..20 {
            stripes.claim(1);
        }
        assert_eq!(stripes.confirmed(), 0);
    }

    #[test]
    fn old_pieces_should_be_confirmed() {
        let stripes = Stripes::new(0, 1000, 10, 0, 1);
        for _ in 0..5 {
            stripes.claim(0);
        }
        assert_eq!(stripes.confirmed(), 20);
    }
}
