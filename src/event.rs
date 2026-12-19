//! The outfit an event of the story puts on Lucia, kept on her while it loads.
//!
//! At a load the game dresses her in the save's outfit, about a second later in the event's, and
//! half a second after that in what she wears by then, read from her ped (with the mod off, the
//! event's outfit again, seen 2026-12-14 05:40). On the character's own model the event's outfit is
//! made here and its files are not in yet at that moment: the game read the outfit before it and put
//! that back on for good (seen 2026-12-15 00:37, 01:24, 11:26 and 11:53).

use std::time::{Duration, Instant};

/// How long the outfit before the event's is taken for that reading; while its files load, longer.
const SETTLES: Duration = Duration::from_secs(10);
const AT_MOST: Duration = Duration::from_secs(30);

/// Garments, by component, in order. (The variant of a necklace changes with what is over it.)
type Clothes = Vec<u32>;

pub struct Event {
    /// What she wears: as the game asked for it, and as it was made here.
    worn: [Clothes; 2],
    /// The event's outfit: the look made here, what she wore before it, and since when.
    kept: Option<(usize, [Clothes; 2], Instant)>,
}

impl Event {
    pub const fn new() -> Event {
        Event { worn: [Vec::new(), Vec::new()], kept: None }
    }

    /// The look kept for the event, if any.
    pub fn look(&self) -> Option<usize> {
        self.kept.as_ref().map(|k| k.0)
    }

    /// A session starts, in the clothes of the look picked.
    pub fn starts(&mut self, clothes: Clothes) {
        *self = Event { worn: [clothes.clone(), clothes], kept: None };
    }

    /// The event's look, if the outfit asked for is the one she wore before it. `whole`: it comes
    /// with Lucia's own body, as the outfits of the story do and what is read from her does not.
    pub fn instead(&self, asked: &[u32], whole: bool, now: Instant, loaded: impl Fn(usize) -> bool) -> Option<usize> {
        let (look, before, since) = self.kept.as_ref()?;
        let passed = now.saturating_duration_since(*since);
        let open = passed < SETTLES || (passed < AT_MOST && !loaded(*look));
        (open && !whole && !asked.is_empty() && before.iter().any(|b| b == asked)).then_some(*look)
    }

    /// She is dressed in `look`, made of the outfit asked for.
    pub fn dressed(&mut self, look: usize, asked: Clothes, made: Clothes, whole: bool, now: Instant) {
        let new = [asked, made];
        if new[1] == self.worn[1] {
            return;
        }
        let before = std::mem::replace(&mut self.worn, new);
        self.kept = whole.then_some((look, before, now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(list: &[u32]) -> Clothes {
        let mut l = list.to_vec();
        l.sort_unstable();
        l
    }
    /// Filed ce86f241 and d363d05e: what the save holds.
    fn save() -> Clothes {
        sorted(&[0xafea_d15f, 0x843b_3916, 0xc3a0_87dc, 0x4653_283c, 0x6539_db49, 0xdc09_f658])
    }
    /// Filed 05165d7e: the work clothes.
    fn work() -> Clothes {
        sorted(&[0x843b_3916, 0xc353_91d3, 0xe981_162f, 0x0faf_09fa, 0x56d5_1673, 0xdc09_f658, 0xc3a0_87dc, 0x4f4a_1246, 0x6dc2_d25e, 0x0e60_a265])
    }
    /// Barefoot at home, as a mission puts it on.
    fn sleep() -> Clothes {
        sorted(&[0xafea_d15f, 0x843b_3916, 0xc3a0_87dc, 0x4653_283c, 0x6539_db49])
    }
    fn after(t: Instant, ms: u64) -> Instant {
        t + Duration::from_millis(ms)
    }

    /// 2026-12-15 11:53:36 to 11:53:38, as logged: the save's, the event's, the save's three times.
    #[test]
    fn the_load_of_11_53() {
        let t = Instant::now();
        let mut e = Event::new();
        e.starts(sorted(&[1, 2, 3]));
        assert_eq!(e.instead(&save(), false, t, |_| false), None);
        e.dressed(10, save(), save(), false, t);
        assert_eq!(e.instead(&work(), true, after(t, 960), |_| false), None);
        e.dressed(20, work(), work(), true, after(t, 960));
        for ms in [1611, 2005, 2718] {
            assert_eq!(e.instead(&save(), false, after(t, ms), |_| false), Some(20));
            e.dressed(20, work(), work(), false, after(t, ms));
        }
    }

    /// Her sleeping clothes asked for by the story, after another outfit, go on; and stay on.
    #[test]
    fn sleeping_clothes_are_an_event_too() {
        let t = Instant::now();
        let mut e = Event::new();
        e.starts(work());
        assert_eq!(e.instead(&sleep(), true, t, |_| true), None);
        e.dressed(30, sleep(), sleep(), true, t);
        assert_eq!(e.instead(&sleep(), false, after(t, 500), |_| true), None);
        assert_eq!(e.instead(&work(), false, after(t, 500), |_| true), Some(30));
    }

    /// The wardrobe, there and back: no event, nothing is kept.
    #[test]
    fn the_wardrobe_goes_back() {
        let t = Instant::now();
        let mut e = Event::new();
        e.starts(save());
        e.dressed(40, work(), work(), false, t);
        assert_eq!(e.instead(&save(), false, after(t, 300), |_| true), None);
    }

    /// Another outfit after the event's ends it; so does time, once its files are in.
    #[test]
    fn it_ends() {
        let t = Instant::now();
        let mut e = Event::new();
        e.starts(save());
        e.dressed(50, work(), work(), true, t);
        assert_eq!(e.instead(&save(), false, after(t, 15_000), |_| false), Some(50));
        assert_eq!(e.instead(&save(), false, after(t, 15_000), |_| true), None);
        assert_eq!(e.instead(&save(), false, after(t, 31_000), |_| false), None);
        assert_eq!(e.instead(&save(), true, after(t, 500), |_| false), None);
        e.dressed(60, sorted(&[7, 8]), sorted(&[7, 8]), false, after(t, 1000));
        assert_eq!(e.instead(&save(), false, after(t, 1500), |_| false), None);
    }
}
