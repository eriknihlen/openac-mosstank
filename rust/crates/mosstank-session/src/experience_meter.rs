//! The experience and luminance meters: what was earned since the last
//! reset, the rate over that whole time and over the last five minutes,
//! and when the next level comes at that rate.
//!
//! How it counts: the meter starts over at each
//! login and at a reset; it reads the character's total experience and
//! available luminance as they are now. Once a minute from the reset it
//! records both in a ring of six, so the five-minute rate is the difference
//! between the newest record and the one five records before it over the
//! time between them (five minutes, unless minutes went by with no reading),
//! shown once the ring has gone round. What the next level
//! still needs is the client's own count, on the game's level table.
//!
//! The lines are MossTank's own words. Nothing here calls the client: the
//! shell hands the meter the character's numbers and the clock.

use openac_plugin_compat::number;

/// How often a record goes in the ring, milliseconds.
const SAMPLE_INTERVAL_MS: u64 = 60_000;
/// The ring's size: six records, five minutes apart end to end.
const RING: usize = 6;
/// Milliseconds in an hour.
const MS_PER_HOUR: f64 = 3_600_000.0;
/// Milliseconds in a day.
const MS_PER_DAY: i64 = 86_400_000;
/// The longest time a clock line shows (`TimeSpan.MaxValue`, milliseconds).
const LONGEST_MS: f64 = 922_337_203_685_477.0;

/// The level ETA at the top of the level table.
const NO_NEXT_LEVEL: &str = "no next level";

/// The window's rows, in order.
const ROW_NAMES: [&str; 8] = [
    "XP earned",
    "Luminance earned",
    "XP/hour",
    "Lum/hour",
    "XP/hour (5 min)",
    "Lum/hour (5 min)",
    "Time since reset",
    "Level ETA",
];

/// What the character shows now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExperienceReading {
    /// Total experience.
    pub total_experience: i64,
    /// Available luminance.
    pub luminance: i64,
    /// Level.
    pub level: i32,
    /// The experience the next level still needs, as the client counts it
    /// on the game's level table; none at the top of the table.
    pub to_next_level: Option<i64>,
}

/// The meters' numbers at one moment.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ExperienceRates {
    /// Milliseconds since the reset.
    pub elapsed_ms: u64,
    /// Experience earned since the reset.
    pub experience: i64,
    /// Experience an hour since the reset.
    pub experience_per_hour: f64,
    /// Experience an hour over the last five minutes, once known.
    pub experience_per_hour_5min: Option<f64>,
    /// Luminance gained since the reset (spent luminance takes from it).
    pub luminance: i64,
    /// Luminance an hour since the reset.
    pub luminance_per_hour: f64,
    /// Luminance an hour over the last five minutes, once known.
    pub luminance_per_hour_5min: Option<f64>,
}

/// One minute's record: when it was taken, total experience, luminance.
#[derive(Debug, Clone, Copy)]
struct Record {
    at_ms: u64,
    experience: i64,
    luminance: i64,
}

/// The meters.
#[derive(Debug, Clone, Default)]
pub struct ExperienceMeter {
    started: bool,
    start_ms: u64,
    start_experience: i64,
    start_luminance: i64,
    current: ExperienceReading,
    ring: [Option<Record>; RING],
    newest: usize,
    next_sample_ms: u64,
}

impl ExperienceMeter {
    /// Whether the meters count (after a login or a reset).
    #[must_use]
    pub fn started(&self) -> bool {
        self.started
    }

    /// Starts over from what the character shows now.
    pub fn reset(&mut self, now_ms: u64, reading: ExperienceReading) {
        self.started = true;
        self.start_ms = now_ms;
        self.start_experience = reading.total_experience;
        self.start_luminance = reading.luminance;
        self.current = reading;
        self.ring = [None; RING];
        self.newest = 0;
        self.record(now_ms);
        self.next_sample_ms = now_ms.saturating_add(SAMPLE_INTERVAL_MS);
    }

    /// A reset the next reading starts from: the character logged in,
    /// or the player asked for one with no character to read.
    pub fn restart(&mut self) {
        self.started = false;
    }

    /// One frame: what the character shows now (none while out of the
    /// world). The first reading after a login or a restart starts the
    /// meters; each minute after that one is recorded.
    pub fn tick(&mut self, now_ms: u64, reading: Option<ExperienceReading>) {
        let Some(reading) = reading else {
            return;
        };
        if !self.started {
            self.reset(now_ms, reading);
            return;
        }
        self.current = reading;
        if now_ms >= self.next_sample_ms {
            self.newest = (self.newest + 1) % RING;
            self.record(now_ms);
            // The next record is due a whole minute from the reset, not a
            // minute after this one was taken (a read comes a little after
            // its minute, and that lateness would add up); minutes no read
            // came in are passed over.
            let missed = (now_ms - self.next_sample_ms) / SAMPLE_INTERVAL_MS;
            self.next_sample_ms = self
                .next_sample_ms
                .saturating_add((missed + 1).saturating_mul(SAMPLE_INTERVAL_MS));
        }
    }

    /// The character as read now, as the newest ring record.
    fn record(&mut self, now_ms: u64) {
        self.ring[self.newest] = Some(Record {
            at_ms: now_ms,
            experience: self.current.total_experience,
            luminance: self.current.luminance,
        });
    }

    /// The character as last read.
    #[must_use]
    pub fn current(&self) -> ExperienceReading {
        self.current
    }

    /// The meters' numbers now; all zero before they start.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn rates(&self, now_ms: u64) -> ExperienceRates {
        if !self.started {
            return ExperienceRates::default();
        }
        let elapsed_ms = now_ms.saturating_sub(self.start_ms);
        let hours = elapsed_ms as f64 / MS_PER_HOUR;
        let per_hour = |amount: i64| {
            if hours > 0.0 {
                amount as f64 / hours
            } else {
                0.0
            }
        };
        let experience = self.current.total_experience - self.start_experience;
        let luminance = self.current.luminance - self.start_luminance;
        let oldest = (self.newest + 1) % RING;
        // Over the time between the two records, which is more than five
        // minutes when minutes went by with no reading.
        let five = match (self.ring[self.newest], self.ring[oldest]) {
            (Some(newest), Some(oldest)) if newest.at_ms > oldest.at_ms => {
                let span_hours = (newest.at_ms - oldest.at_ms) as f64 / MS_PER_HOUR;
                Some((
                    (newest.experience - oldest.experience) as f64 / span_hours,
                    (newest.luminance - oldest.luminance) as f64 / span_hours,
                ))
            }
            _ => None,
        };
        ExperienceRates {
            elapsed_ms,
            experience,
            experience_per_hour: per_hour(experience),
            experience_per_hour_5min: five.map(|(xp, _)| xp),
            luminance,
            luminance_per_hour: per_hour(luminance),
            luminance_per_hour_5min: five.map(|(_, lum)| lum),
        }
    }

    /// The experience still needed for the next level: 0 once it is
    /// earned, while the server has yet to send the new level.
    #[must_use]
    pub fn experience_to_level(&self) -> Option<i64> {
        self.current.to_next_level.map(|needed| needed.max(0))
    }

    /// How long the next level takes at the rate since the reset: a clock
    /// line, "never" when a minute or more has brought no experience, `---`
    /// before the meters start, before there is a rate to judge by, or while
    /// a level already earned waits for the server, or "no next level" at
    /// the top of the level table.
    #[must_use]
    pub fn level_eta(&self, rates: &ExperienceRates) -> String {
        // Before a start, the character last read may be gone.
        if !self.started {
            return "---".to_owned();
        }
        let Some(needed) = self.experience_to_level() else {
            return NO_NEXT_LEVEL.to_owned();
        };
        if needed == 0 {
            return "---".to_owned();
        }
        if rates.experience_per_hour <= 0.0 {
            // No experience yet: "never" only once a minute has gone by
            // with none, before that there is no rate to judge by.
            return if rates.elapsed_ms < SAMPLE_INTERVAL_MS {
                "---".to_owned()
            } else {
                "never".to_owned()
            };
        }
        #[allow(clippy::cast_precision_loss)]
        let needed = needed as f64;
        let ms = (needed / rates.experience_per_hour * MS_PER_HOUR).round();
        if !ms.is_finite() || ms.abs() > LONGEST_MS {
            return "never".to_owned();
        }
        #[allow(clippy::cast_possible_truncation)]
        duration_text(ms as i64)
    }

    /// The meters as the window lists them: each row's name and value.
    #[must_use]
    pub fn rows(&self, now_ms: u64) -> [(&'static str, String); 8] {
        let rates = self.rates(now_ms);
        std::array::from_fn(|index| (ROW_NAMES[index], self.row_value(&rates, index)))
    }

    /// One row's value as [`Self::rows`] lists it, worked out alone (the
    /// window asks for each value by itself); empty past the last row.
    #[must_use]
    pub fn row(&self, now_ms: u64, index: usize) -> String {
        if index >= ROW_NAMES.len() {
            return String::new();
        }
        self.row_value(&self.rates(now_ms), index)
    }

    /// Row `index`'s value from `rates`.
    fn row_value(&self, rates: &ExperienceRates, index: usize) -> String {
        let five = |rate: Option<f64>, unit: &str| {
            rate.map_or_else(|| "---".to_owned(), |rate| format!("{} {unit}", n0(rate)))
        };
        match index {
            0 => whole(rates.experience),
            1 => whole(rates.luminance),
            2 => format!("{} xp/h", n0(rates.experience_per_hour)),
            3 => format!("{} lum/h", n0(rates.luminance_per_hour)),
            4 => five(rates.experience_per_hour_5min, "xp/h"),
            5 => five(rates.luminance_per_hour_5min, "lum/h"),
            6 => duration_text(i64::try_from(rates.elapsed_ms).unwrap_or(i64::MAX)),
            _ => self.level_eta(rates),
        }
    }

    /// The meters as one line, for the player or for a channel.
    #[must_use]
    pub fn report(&self, now_ms: u64) -> String {
        let rates = self.rates(now_ms);
        let mut line = format!(
            "Earned {} XP in {}, {} XP/h",
            whole(rates.experience),
            duration_text(i64::try_from(rates.elapsed_ms).unwrap_or(i64::MAX)),
            n0(rates.experience_per_hour)
        );
        if let Some(rate) = rates.experience_per_hour_5min {
            line += &format!(" (last 5 min {} XP/h)", n0(rate));
        }
        match self.experience_to_level() {
            Some(needed) => {
                line += &format!(
                    ". {} XP to level {}, ETA {}.",
                    whole(needed),
                    self.current.level + 1,
                    self.level_eta(&rates)
                );
            }
            None => line += ". No next level.",
        }
        if rates.luminance > 0 {
            line += &format!(
                " Luminance {} at {} lum/h",
                whole(rates.luminance),
                n0(rates.luminance_per_hour)
            );
            if let Some(rate) = rates.luminance_per_hour_5min {
                line += &format!(" (last 5 min {} lum/h)", n0(rate));
            }
            line.push('.');
        }
        line
    }
}

/// A rate with thousands separators and no decimals.
fn n0(value: f64) -> String {
    number::format_f64(value, "N0").unwrap_or_default()
}

/// A count with thousands separators.
fn whole(value: i64) -> String {
    number::format_i64(value, "N0").unwrap_or_default()
}

/// A length of time as `hh:mm:ss`, or `N days, hh:mm:ss` from a day on (`1 day`).
#[must_use]
pub fn duration_text(ms: i64) -> String {
    let two = |value: i64| {
        if value < 0 {
            format!("-{:02}", -value)
        } else {
            format!("{value:02}")
        }
    };
    let hours = two(ms / 3_600_000 % 24);
    let minutes = two(ms / 60_000 % 60);
    let seconds = two(ms / 1000 % 60);
    if ms >= MS_PER_DAY {
        let days = ms / MS_PER_DAY;
        let unit = if days == 1 { "day" } else { "days" };
        format!("{days} {unit}, {hours}:{minutes}:{seconds}")
    } else {
        format!("{hours}:{minutes}:{seconds}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The total experience the tests' next level begins at, unless a test
    /// says what the next level still needs.
    const NEXT_LEVEL_AT: i64 = 1_000_000_000_000;

    fn reading(total_experience: i64, luminance: i64, level: i32) -> Option<ExperienceReading> {
        toward(
            total_experience,
            luminance,
            level,
            Some(NEXT_LEVEL_AT - total_experience),
        )
    }

    /// A reading with what the next level still needs as the client counts
    /// it (none at the top of the level table).
    fn toward(
        total_experience: i64,
        luminance: i64,
        level: i32,
        to_next_level: Option<i64>,
    ) -> Option<ExperienceReading> {
        Some(ExperienceReading {
            total_experience,
            luminance,
            level,
            to_next_level,
        })
    }

    #[test]
    fn the_next_level_is_the_clients_count_and_the_top_has_none() {
        let mut meter = ExperienceMeter::default();
        meter.tick(0, toward(100_000, 0, 10, Some(500)));
        assert_eq!(meter.experience_to_level(), Some(500));

        meter.tick(0, toward(100_000, 0, 275, None));
        meter.tick(3_600_000, toward(102_000, 0, 275, None));
        assert_eq!(meter.experience_to_level(), None);
        assert_eq!(meter.rows(3_600_000)[7].1, "no next level");
        assert_eq!(
            meter.report(3_600_000),
            "Earned 2,000 XP in 01:00:00, 2,000 XP/h. No next level."
        );
    }

    #[test]
    fn nothing_counts_before_the_first_reading() {
        let mut meter = ExperienceMeter::default();
        meter.tick(1_000, None);
        assert!(!meter.started());
        assert_eq!(meter.rates(5_000), ExperienceRates::default());
    }

    #[test]
    fn the_first_reading_starts_and_later_ones_count() {
        let mut meter = ExperienceMeter::default();
        meter.tick(10_000, reading(1_000_000, 50, 100));
        meter.tick(10_000 + 1_800_000, reading(1_500_000, 150, 100));
        let rates = meter.rates(10_000 + 1_800_000);
        assert_eq!(rates.experience, 500_000);
        assert_eq!(rates.luminance, 100);
        assert!((rates.experience_per_hour - 1_000_000.0).abs() < 1e-6);
        assert!((rates.luminance_per_hour - 200.0).abs() < 1e-6);
        assert_eq!(rates.elapsed_ms, 1_800_000);
    }

    #[test]
    fn the_five_minute_rate_waits_for_the_ring_to_fill() {
        let mut meter = ExperienceMeter::default();
        meter.tick(0, reading(0, 0, 10));
        for minute in 1..=4u64 {
            meter.tick(minute * 60_000, reading((minute * 1_000) as i64, 0, 10));
            assert_eq!(meter.rates(minute * 60_000).experience_per_hour_5min, None);
        }
        meter.tick(5 * 60_000, reading(5_000, 10, 10));
        let rates = meter.rates(5 * 60_000);
        assert_eq!(rates.experience_per_hour_5min, Some(60_000.0));
        assert_eq!(rates.luminance_per_hour_5min, Some(120.0));
        // Between records the rate holds; the newest record moves it.
        meter.tick(5 * 60_000 + 30_000, reading(9_000, 10, 10));
        assert_eq!(
            meter.rates(5 * 60_000 + 30_000).experience_per_hour_5min,
            Some(60_000.0)
        );
        meter.tick(6 * 60_000, reading(10_000, 10, 10));
        assert_eq!(
            meter.rates(6 * 60_000).experience_per_hour_5min,
            Some(12.0 * 9_000.0)
        );
    }

    #[test]
    fn a_reset_starts_over_from_now() {
        let mut meter = ExperienceMeter::default();
        meter.tick(0, reading(0, 0, 10));
        meter.tick(60_000, reading(1_000, 0, 10));
        meter.reset(60_000, reading(1_000, 0, 10).unwrap());
        assert_eq!(meter.rates(60_000).experience, 0);
        meter.restart();
        meter.tick(90_000, reading(7_000, 0, 10));
        assert_eq!(meter.rates(90_000).experience, 0);
        assert_eq!(meter.rates(90_000).elapsed_ms, 0);
    }

    #[test]
    fn the_rows_and_the_report_say_the_numbers() {
        let mut meter = ExperienceMeter::default();
        meter.tick(0, reading(1_000, 0, 1));
        meter.tick(3_600_000, toward(1_002, 0, 1, Some(2)));
        let rows = meter.rows(3_600_000);
        assert_eq!(rows[0], ("XP earned", "2".to_owned()));
        assert_eq!(rows[2], ("XP/hour", "2 xp/h".to_owned()));
        assert_eq!(rows[4], ("XP/hour (5 min)", "---".to_owned()));
        assert_eq!(rows[6], ("Time since reset", "01:00:00".to_owned()));
        // 2 XP still needed at 2 XP/h.
        assert_eq!(rows[7], ("Level ETA", "01:00:00".to_owned()));
        assert_eq!(
            meter.report(3_600_000),
            "Earned 2 XP in 01:00:00, 2 XP/h. 2 XP to level 2, ETA 01:00:00."
        );

        let mut meter = ExperienceMeter::default();
        meter.tick(0, reading(0, 0, 274));
        meter.tick(90_000_000, reading(2_500_000_000, 1_250, 274));
        let report = meter.report(90_000_000);
        assert!(report.starts_with("Earned 2,500,000,000 XP in 1 day, 01:00:00, 100,000,000 XP/h"));
        assert!(report.ends_with(" Luminance 1,250 at 50 lum/h."));
    }

    #[test]
    fn a_level_earned_but_not_yet_sent_has_no_time_to_it() {
        // The experience has reached level 2 but the level is still 1 until
        // the server sends the new one: the client counts 0 still needed.
        let mut meter = ExperienceMeter::default();
        meter.tick(0, toward(900, 0, 1, Some(104)));
        meter.tick(3_600_000, toward(1_100, 0, 1, Some(0)));
        assert_eq!(meter.experience_to_level(), Some(0));
        assert_eq!(meter.rows(3_600_000)[7].1, "---");
        assert!(
            meter
                .report(3_600_000)
                .ends_with(". 0 XP to level 2, ETA ---."),
            "{}",
            meter.report(3_600_000)
        );
    }

    #[test]
    fn each_row_is_worked_out_alone_as_the_window_lists_it() {
        let mut meter = ExperienceMeter::default();
        let check = |meter: &ExperienceMeter, now: u64| {
            let rows = meter.rows(now);
            for (index, (_, value)) in rows.iter().enumerate() {
                assert_eq!(&meter.row(now, index), value, "row {index} at {now}");
            }
            assert_eq!(meter.row(now, rows.len()), "");
        };
        check(&meter, 0);
        meter.tick(0, reading(1_000, 500, 20));
        check(&meter, 0);
        for minute in 1..=7u64 {
            meter.tick(
                minute * 60_000,
                reading(1_000 + 7_000 * minute as i64, 480, 20),
            );
            check(&meter, minute * 60_000 + 5_000);
        }
    }

    #[test]
    fn no_eta_is_shown_before_the_meters_start() {
        let mut meter = ExperienceMeter::default();
        assert_eq!(meter.rows(0)[7].1, "---");
        // A character counted, then gone (logged out, or a reset with no
        // character to read): nothing of it is shown.
        meter.tick(0, toward(1_000, 0, 10, Some(500)));
        meter.tick(3_600_000, toward(1_250, 0, 10, Some(250)));
        assert_eq!(meter.rows(3_600_000)[7].1, "01:00:00");
        meter.restart();
        assert_eq!(meter.rows(3_700_000)[7].1, "---");
    }

    #[test]
    fn the_eta_waits_for_a_rate_to_judge_by() {
        let mut meter = ExperienceMeter::default();
        meter.tick(0, reading(5, 0, 1));
        // Just started: no time has passed, so there is no rate yet.
        assert_eq!(meter.rows(0)[7].1, "---");
        // Half a minute with no experience is not yet "never".
        meter.tick(30_000, reading(5, 0, 1));
        assert_eq!(meter.rows(30_000)[7].1, "---");
        // Experience coming in gives a time at once.
        let mut quick = ExperienceMeter::default();
        quick.tick(0, toward(0, 0, 1, Some(1_000)));
        quick.tick(30_000, toward(500, 0, 1, Some(500)));
        assert_eq!(quick.rows(30_000)[7].1, "00:00:30");
    }

    #[test]
    fn no_experience_never_levels() {
        let mut meter = ExperienceMeter::default();
        meter.tick(0, reading(5, 0, 1));
        assert_eq!(meter.rows(60_000)[7].1, "never");
    }

    #[test]
    fn the_five_minute_rate_keeps_to_the_last_five_minutes_lap_after_lap() {
        // 1,000 XP a minute for the first ten minutes, then 3,000 a minute:
        // after three laps of the ring the rate is the newest five minutes'.
        let mut meter = ExperienceMeter::default();
        let mut total = 0i64;
        meter.tick(0, reading(total, 0, 50));
        for minute in 1..=18u64 {
            total += if minute <= 10 { 1_000 } else { 3_000 };
            meter.tick(minute * 60_000, reading(total, 0, 50));
            if minute >= 5 {
                let expected = if minute <= 10 {
                    60_000.0
                } else if minute >= 15 {
                    180_000.0
                } else {
                    // Some minutes at each rate.
                    let fast = (minute - 10) as f64;
                    12.0 * (fast * 3_000.0 + (5.0 - fast) * 1_000.0)
                };
                assert_eq!(
                    meter.rates(minute * 60_000).experience_per_hour_5min,
                    Some(expected),
                    "minute {minute}"
                );
            }
        }
    }

    #[test]
    fn minutes_with_no_reading_do_not_inflate_the_five_minute_rate() {
        // 1,000 XP a minute; the reads stop after minute 5 and come back at
        // 8:30. The two records the rate is taken over are 7.5 minutes
        // apart, not five: the rate is still 60,000 XP/h.
        let mut meter = ExperienceMeter::default();
        for minute in 0..=5u64 {
            meter.tick(minute * 60_000, reading(1_000 * minute as i64, 0, 50));
        }
        meter.tick(510_000, reading(8_500, 0, 50));
        let rate = meter.rates(510_000).experience_per_hour_5min.unwrap();
        assert!((rate - 60_000.0).abs() < 1e-6, "{rate} XP/h");
    }

    #[test]
    fn the_minute_records_keep_to_the_resets_clock() {
        // Read a little over once a second, as the shell does, at one XP
        // a millisecond (3,600,000 XP/h). A record taken late must not push
        // the next one later: the five minutes stay five minutes.
        let mut meter = ExperienceMeter::default();
        let mut now = 0u64;
        while now <= 30 * 60_000 {
            meter.tick(now, reading(i64::try_from(now).unwrap(), 0, 50));
            now += 1_010;
        }
        let rate = meter
            .rates(now)
            .experience_per_hour_5min
            .expect("the ring has gone round");
        let error = (rate - 3_600_000.0).abs() / 3_600_000.0;
        assert!(error < 0.005, "{rate} XP/h is {:.2}% off", error * 100.0);
    }

    #[test]
    fn spent_luminance_takes_from_the_luminance_earned() {
        let mut meter = ExperienceMeter::default();
        meter.tick(0, reading(0, 10_000, 200));
        meter.tick(3_600_000, reading(0, 4_000, 200));
        let rates = meter.rates(3_600_000);
        assert_eq!(rates.luminance, -6_000);
        assert!((rates.luminance_per_hour + 6_000.0).abs() < 1e-6);
        // The report says luminance only when some was gained.
        assert!(!meter.report(3_600_000).contains("Luminance"));
    }

    #[test]
    fn the_level_eta_is_the_experience_still_needed_at_the_rate_so_far() {
        let mut meter = ExperienceMeter::default();
        meter.tick(0, toward(100_000, 0, 10, Some(15_645)));
        meter.tick(1_800_000, toward(105_645, 0, 10, Some(10_000)));
        assert_eq!(meter.experience_to_level(), Some(10_000));
        // 5,645 XP in half an hour is 11,290 XP/h: 10,000 XP more takes
        // 10,000 / 11,290 h = 3,188.66 s.
        let rates = meter.rates(1_800_000);
        assert_eq!(meter.level_eta(&rates), "00:53:08");
        // A rate too slow for any clock never comes.
        let crawl = ExperienceRates {
            experience_per_hour: 1e-9,
            ..rates
        };
        assert_eq!(meter.level_eta(&crawl), "never");
    }

    #[test]
    fn durations_read_as_clocks() {
        assert_eq!(duration_text(0), "00:00:00");
        assert_eq!(duration_text(3_723_000), "01:02:03");
        assert_eq!(duration_text(MS_PER_DAY + 3_723_000), "1 day, 01:02:03");
        assert_eq!(duration_text(2 * MS_PER_DAY + 5_000), "2 days, 00:00:05");
    }
}
