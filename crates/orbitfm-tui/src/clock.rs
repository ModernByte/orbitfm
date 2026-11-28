//! Часы шапки без внешних зависимостей.
//!
//! Время выводится в UTC и явно помечается `UTC`: локальная зона потребовала
//! бы `chrono`/`time` или чтения tzdata, а TUI остаётся лёгким крейтом
//! (`docs/modules/19-tui.md` §2). Формат — `HH:MM UTC · Mon DD, YYYY`.

use std::time::{SystemTime, UNIX_EPOCH};

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Показания часов для шапки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    pub hour: u32,
    pub minute: u32,
    pub day: u32,
    pub month: u32,
    pub year: i64,
}

impl Clock {
    /// Текущее время UTC.
    pub fn now() -> Self {
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or(0);
        Self::from_unix(seconds)
    }

    /// Время UTC из секунд эпохи (тестируемо).
    pub fn from_unix(seconds: i64) -> Self {
        let days = seconds.div_euclid(86_400);
        let of_day = seconds.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        Self {
            hour: (of_day / 3600) as u32,
            minute: ((of_day % 3600) / 60) as u32,
            day,
            month,
            year,
        }
    }

    /// `12:14 UTC · Nov 29, 2026`.
    pub fn stamp(&self) -> String {
        let month = MONTHS[(self.month.clamp(1, 12) - 1) as usize];
        format!(
            "{:02}:{:02} UTC · {month} {:02}, {}",
            self.hour, self.minute, self.day, self.year
        )
    }

    /// `12:14 UTC` без даты — для узких терминалов.
    pub fn time(&self) -> String {
        format!("{:02}:{:02} UTC", self.hour, self.minute)
    }
}

/// Гражданская дата из числа дней от 1970-01-01 (алгоритм Говарда Хиннанта).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if month <= 2 { year + 1 } else { year },
        month as u32,
        day as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_is_thursday_1970() {
        let clock = Clock::from_unix(0);
        assert_eq!(
            (clock.year, clock.month, clock.day, clock.hour, clock.minute),
            (1970, 1, 1, 0, 0)
        );
        assert_eq!(clock.stamp(), "00:00 UTC · Jan 01, 1970");
    }

    #[test]
    fn known_instant_roundtrips() {
        // 2023-11-14T22:13:20Z
        let clock = Clock::from_unix(1_700_000_000);
        assert_eq!(
            (clock.year, clock.month, clock.day, clock.hour, clock.minute),
            (2023, 11, 14, 22, 13)
        );
    }

    #[test]
    fn leap_day_and_month_edges() {
        // 2024-02-29T12:00:00Z
        let clock = Clock::from_unix(1_709_208_000);
        assert_eq!((clock.year, clock.month, clock.day), (2024, 2, 29));
        // 2026-11-29T12:14:00Z — дата из эскиза.
        let clock = Clock::from_unix(1_795_954_440);
        assert_eq!((clock.year, clock.month, clock.day), (2026, 11, 29));
        assert_eq!(clock.time(), "12:14 UTC");
    }
}
