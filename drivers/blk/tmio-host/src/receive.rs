//! Bounded PIO cursor. A ready indication authorizes exactly one block.
use core::ops::Range;

pub const MAX_READ_BLOCKS: u32 = 64;

pub(crate) struct Receive {
    pub(crate) remaining: u16,
    offset: usize,
    size: usize,
}

impl Receive {
    pub(crate) fn new(blocks: u16, size: u16) -> Self {
        Self {
            remaining: blocks,
            offset: 0,
            size: usize::from(size),
        }
    }

    pub(crate) fn multi(&self) -> bool {
        self.offset > self.size
    }

    pub(crate) fn next_block(&mut self) -> Option<Range<usize>> {
        self.remaining = self.remaining.checked_sub(1)?;
        let start = self.offset;
        self.offset += self.size;
        Some(start..self.offset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_ready_consumes_one_distinct_block_and_never_wraps() {
        for blocks in 1..=MAX_READ_BLOCKS as u16 {
            let mut transfer = Receive::new(blocks, 512);
            for index in 0..usize::from(blocks) {
                assert_eq!(transfer.next_block(), Some(index * 512..(index + 1) * 512));
                assert_eq!(
                    usize::from(transfer.remaining),
                    usize::from(blocks) - index - 1
                );
            }
            assert_eq!(transfer.multi(), blocks > 1);
            assert_eq!(transfer.next_block(), None);
            assert_eq!(transfer.next_block(), None);
        }
    }
}
