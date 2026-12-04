//! Limits on what the air can make the driver keep or do. Whoever is in range can send any
//! frame that is not encrypted, with any sender's address, as fast as the channel carries them:
//! nothing kept for such frames may grow without bound, and nothing done for them may keep the
//! driver from its other work. Nothing here touches the card.

use std::collections::VecDeque;

/// A queue that holds so many items and refuses the rest.
pub struct Bounded<T> {
    items: VecDeque<T>,
    max: usize,
    /// How many items were refused, for the log.
    pub refused: u64,
}

impl<T> Bounded<T> {
    pub fn new(max: usize) -> Bounded<T> {
        Bounded {
            items: VecDeque::new(),
            max,
            refused: 0,
        }
    }

    /// Puts an item at the end, unless the queue is full. Says whether it was taken.
    pub fn push(&mut self, item: T) -> bool {
        if self.items.len() >= self.max {
            self.refused += 1;
            return false;
        }
        self.items.push_back(item);
        true
    }

    /// Takes out what one turn of the driver's loop acts on: the oldest items, `most` at most,
    /// however many wait. The rest stays for the turns to come.
    pub fn turn(&mut self, most: usize) -> Vec<T> {
        let count = self.items.len().min(most);
        self.items.drain(..count).collect()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }
}

/// So many times and no more: answers to a handshake's first message, lines in the log.
#[derive(Debug, Clone, Copy)]
pub struct Quota {
    left: u32,
}

impl Quota {
    pub fn new(times: u32) -> Quota {
        Quota { left: times }
    }

    /// Takes one of what is left. False when nothing is.
    pub fn take(&mut self) -> bool {
        if self.left == 0 {
            return false;
        }
        self.left -= 1;
        true
    }

    pub fn spent(&self) -> bool {
        self.left == 0
    }
}

/// Whether an EAPOL frame, from its 802.1X header, is the first message of the four-way
/// handshake: a key frame for the pairwise key without an integrity code. It is the one frame of
/// the handshake that nothing authenticates, so anyone can send it.
pub fn is_handshake_message_1(eapol: &[u8]) -> bool {
    const EAPOL_KEY: u8 = 3;
    const KEY_INFO_PAIRWISE: u16 = 0x0008;
    const KEY_INFO_MIC: u16 = 0x0100;
    // The 802.1X header (version, type, length) and the descriptor's type come before the key
    // information, which is big-endian.
    let (Some(&packet_type), Some(info)) = (eapol.get(1), eapol.get(5..7)) else {
        return false;
    };
    let info = u16::from_be_bytes([info[0], info[1]]);
    packet_type == EAPOL_KEY && info & KEY_INFO_PAIRWISE != 0 && info & KEY_INFO_MIC == 0
}

/// Overwrites what must not stay in memory: a passphrase, a key. As good as it gets without
/// the compiler's promise.
pub fn wipe(bytes: &mut [u8]) {
    bytes.fill(0);
    std::hint::black_box(bytes);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bounded_queue_refuses_what_is_too_much() {
        let mut queue = Bounded::new(3);
        for item in 0..10 {
            assert_eq!(queue.push(item), item < 3);
        }
        assert_eq!(queue.len(), 3);
        assert_eq!(queue.refused, 7);
        // In the order given, and with room again for as many as were taken out.
        assert_eq!(queue.turn(1), [0]);
        assert!(queue.push(10));
        assert!(!queue.push(11));
        assert_eq!(queue.turn(100), [1, 2, 10]);
        assert!(queue.is_empty());
        assert!(queue.turn(100).is_empty());
        queue.push(1);
        queue.clear();
        assert!(queue.is_empty());
    }

    /// A flood as `Mvm::work` meets it: frames arrive faster than they are acted on, turn after
    /// turn. Each turn acts on its share and no more, and what waits never grows.
    #[test]
    fn a_turn_handles_a_bounded_number_of_items() {
        const MAX: usize = 16;
        const PER_TURN: usize = 8;
        let mut queue = Bounded::new(MAX);
        let mut arrived = 0u32;
        let mut handled = Vec::new();
        for _ in 0..100 {
            for _ in 0..1000 {
                queue.push(arrived);
                arrived += 1;
            }
            assert_eq!(queue.len(), MAX);
            let turn = queue.turn(PER_TURN);
            assert_eq!(turn.len(), PER_TURN);
            assert_eq!(queue.len(), MAX - PER_TURN);
            handled.extend(turn);
        }
        assert_eq!(handled.len(), 100 * PER_TURN);
        // Oldest first, none twice.
        assert!(handled.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(
            queue.refused,
            100 * 1000 - 100 * PER_TURN as u64 - (MAX - PER_TURN) as u64
        );
    }

    #[test]
    fn a_quota_runs_out() {
        let mut quota = Quota::new(2);
        assert!(!quota.spent());
        assert!(quota.take());
        assert!(quota.take());
        assert!(quota.spent());
        assert!(!quota.take());
        assert!(!quota.take());
        assert!(Quota::new(0).spent());
    }

    /// An EAPOL-Key frame with this key information.
    fn key_frame(info: u16) -> Vec<u8> {
        let mut frame = vec![2, 3, 0, 95, 2];
        frame.extend_from_slice(&info.to_be_bytes());
        frame.resize(99, 0);
        frame
    }

    #[test]
    fn the_first_message_of_the_handshake_is_told_from_the_others() {
        // Version 2, pairwise, ACK: message 1.
        assert!(is_handshake_message_1(&key_frame(0x008a)));
        // Message 3: with MIC, install, secure, encrypted data.
        assert!(!is_handshake_message_1(&key_frame(0x13ca)));
        // The group key handshake's message: not pairwise, with MIC.
        assert!(!is_handshake_message_1(&key_frame(0x1382)));
        // Not a key frame, and too short to tell.
        let mut start = key_frame(0x008a);
        start[1] = 1;
        assert!(!is_handshake_message_1(&start));
        assert!(!is_handshake_message_1(&[2, 3, 0, 95, 2, 0]));
        assert!(!is_handshake_message_1(&[]));
    }

    #[test]
    fn wiping_leaves_zeros() {
        let mut secret = *b"segredo";
        wipe(&mut secret);
        assert_eq!(secret, [0; 7]);
    }
}
