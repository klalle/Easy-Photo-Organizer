//! Takt och förlopp. Pauser längre än en minut räknas inte in i takten.

use std::time::{Duration, Instant};

const IDLE: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Stats {
    /// Bilder som redan låg i save/delete/kategorier när mappen öppnades.
    pub already_sorted: usize,
    /// Netto sorterade den här sessionen (ångra räknar ner).
    pub session_sorted: i64,
    active: Duration,
    last: Option<Instant>,
}

impl Stats {
    pub fn new(already_sorted: usize) -> Stats {
        Stats {
            already_sorted,
            ..Default::default()
        }
    }

    pub fn record(&mut self, n: i64) {
        let now = Instant::now();
        if let Some(l) = self.last {
            let d = now - l;
            if d < IDLE {
                self.active += d;
            }
        }
        self.last = Some(now);
        self.session_sorted += n;
    }

    pub fn sorted_total(&self) -> usize {
        (self.already_sorted as i64 + self.session_sorted).max(0) as usize
    }

    /// Bilder per minut, eller `None` innan det finns tillräckligt underlag.
    pub fn rate(&self) -> Option<f64> {
        let secs = self.active.as_secs_f64();
        (secs > 5.0 && self.session_sorted > 2).then_some(self.session_sorted as f64 * 60.0 / secs)
    }

    pub fn eta(&self, remaining: usize) -> Option<Duration> {
        let r = self.rate()?;
        (r > 0.0).then(|| Duration::from_secs_f64(remaining as f64 / r * 60.0))
    }
}

pub fn fmt_duration(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{} h {} min", s / 3600, (s % 3600) / 60)
    } else if s >= 60 {
        format!("{} min", s / 60)
    } else {
        format!("{s} s")
    }
}
