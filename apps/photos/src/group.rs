//! The library's order: newest first, in one group per month ("July 2023"), by when each photo
//! was taken (its EXIF date), or else when its file was last changed.

use crate::exif::Stamp;

pub const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November",
    "December",
];

/// One month's photos, newest first, as indexes into the caller's list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub year: u16,
    pub month: u8,
    pub items: Vec<usize>,
}

impl Group {
    /// "July 2023".
    pub fn title(&self) -> String {
        let name = MONTHS.get(self.month.saturating_sub(1) as usize).copied().unwrap_or("Undated");
        format!("{name} {}", self.year)
    }
}

/// Groups `stamps` (one per photo, in the caller's order) by month, newest month first and newest
/// photo first within each. Photos taken at the same moment keep the caller's order.
pub fn by_month(stamps: &[Stamp]) -> Vec<Group> {
    let mut order: Vec<usize> = (0..stamps.len()).collect();
    order.sort_by(|&a, &b| stamps[b].cmp(&stamps[a]).then(a.cmp(&b)));
    let mut groups: Vec<Group> = Vec::new();
    for i in order {
        let s = stamps[i];
        match groups.last_mut() {
            Some(g) if g.year == s.year && g.month == s.month => g.items.push(i),
            _ => groups.push(Group { year: s.year, month: s.month, items: vec![i] }),
        }
    }
    groups
}

/// A date from a Windows file time (100 ns ticks since 1601, UTC), shifted by `offset_minutes`
/// to local time. The library uses it for photos without a taken date.
pub fn stamp_from_filetime(ticks: u64, offset_minutes: i64) -> Stamp {
    const TICKS_PER_SEC: i64 = 10_000_000;
    // Seconds from 1601-01-01 to 1970-01-01.
    const EPOCH_DIFF: i64 = 11_644_473_600;
    let secs = (ticks as i64) / TICKS_PER_SEC - EPOCH_DIFF + offset_minutes * 60;
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    Stamp {
        year: year.clamp(0, 9999) as u16,
        month,
        day,
        hour: (rest / 3600) as u8,
        minute: (rest % 3600 / 60) as u8,
        second: (rest % 60) as u8,
    }
}

/// The calendar date `days` after 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u8, u8) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// "14 July 2023, 18:05", for the info panel.
pub fn long_date(s: Stamp) -> String {
    let month = MONTHS.get(s.month.saturating_sub(1) as usize).copied().unwrap_or("");
    format!("{} {month} {}, {:02}:{:02}", s.day, s.year, s.hour, s.minute)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: u16, month: u8, day: u8, hour: u8) -> Stamp {
        Stamp { year, month, day, hour, minute: 0, second: 0 }
    }

    #[test]
    fn photos_fall_into_months_newest_first() {
        let stamps = [
            at(2023, 7, 14, 18),
            at(2024, 1, 2, 9),
            at(2023, 7, 30, 8),
            at(2022, 12, 31, 23),
            at(2023, 7, 14, 18),
            at(2024, 1, 1, 0),
        ];
        let g = by_month(&stamps);
        let titles: Vec<String> = g.iter().map(Group::title).collect();
        assert_eq!(titles, ["January 2024", "July 2023", "December 2022"]);
        assert_eq!(g[0].items, [1, 5]);
        // Same moment: the caller's order is kept.
        assert_eq!(g[1].items, [2, 0, 4]);
        assert_eq!(g[2].items, [3]);
        assert!(by_month(&[]).is_empty());
    }

    #[test]
    fn the_same_month_of_different_years_stays_apart() {
        let g = by_month(&[at(2021, 5, 1, 0), at(2022, 5, 1, 0)]);
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].title(), "May 2022");
    }

    #[test]
    fn file_times_become_calendar_dates() {
        // 2023-07-14 18:05:09 UTC is 1689357909 s after 1970.
        let ticks = (1_689_357_909u64 + 11_644_473_600) * 10_000_000;
        assert_eq!(stamp_from_filetime(ticks, 0), Stamp { year: 2023, month: 7, day: 14, hour: 18, minute: 5, second: 9 });
        // An hour ahead, then across midnight and a year's end.
        assert_eq!(stamp_from_filetime(ticks, 60).hour, 19);
        let new_year = (1_704_067_200u64 + 11_644_473_600) * 10_000_000; // 2024-01-01 00:00 UTC
        assert_eq!(stamp_from_filetime(new_year, -30), Stamp { year: 2023, month: 12, day: 31, hour: 23, minute: 30, second: 0 });
        // A leap day.
        let leap = (1_709_164_800u64 + 11_644_473_600) * 10_000_000; // 2024-02-29
        assert_eq!((stamp_from_filetime(leap, 0).month, stamp_from_filetime(leap, 0).day), (2, 29));
    }

    #[test]
    fn long_dates_read_naturally() {
        assert_eq!(long_date(Stamp { year: 2023, month: 7, day: 4, hour: 8, minute: 5, second: 0 }), "4 July 2023, 08:05");
    }
}
