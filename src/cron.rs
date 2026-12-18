use chrono::{DateTime, Datelike, Timelike, Utc};
use chrono_tz::Tz;

struct Field {
    bits: u64,
    wild: bool,
}
impl Field {
    fn parse(raw: &str, min: u32, max: u32, names: &[&str]) -> Option<Self> {
        let number = |v: &str| {
            names
                .iter()
                .position(|n| n.eq_ignore_ascii_case(v))
                .map(|i| min + i as u32)
                .or_else(|| v.parse().ok())
        };
        let mut field = Self {
            bits: 0,
            wild: false,
        };
        for item in raw.split(',').filter(|s| !s.is_empty()) {
            let (range, stride) = item
                .split_once('/')
                .map_or((item, None), |(r, s)| (r, Some(s)));
            let step = stride.unwrap_or("1").parse::<usize>().ok()?;
            if step == 0 {
                return None;
            }
            let (first, last) = if matches!(range, "*" | "?") {
                field.wild |= step == 1;
                (min, max)
            } else if let Some((a, b)) = range.split_once('-') {
                (number(a)?, number(b)?)
            } else {
                let n = number(range)?;
                (n, if stride.is_some() { max } else { n })
            };
            if first < min || last > max || first > last {
                return None;
            }
            for n in (first..=last).step_by(step) {
                field.bits |= 1u64 << n;
            }
        }
        Some(field)
    }
    fn has(&self, n: u32) -> bool {
        self.bits & (1u64 << n) != 0
    }
}
pub(crate) struct Schedule {
    zone: Tz,
    min: Field,
    hour: Field,
    dom: Field,
    month: Field,
    dow: Field,
}
impl Schedule {
    pub(crate) fn parse(spec: &str, zone: Tz) -> Option<Self> {
        let mut fields = spec.split_whitespace();
        let first = fields.next()?;
        let (zone, minute) = if let Some(tz) = first
            .strip_prefix("TZ=")
            .or_else(|| first.strip_prefix("CRON_TZ="))
        {
            (tz.parse::<Tz>().ok()?, fields.next()?)
        } else {
            (zone, first)
        };
        let min = Field::parse(minute, 0, 59, &[])?;
        let hour = Field::parse(fields.next()?, 0, 23, &[])?;
        let dom = Field::parse(fields.next()?, 1, 31, &[])?;
        let month = Field::parse(
            fields.next()?,
            1,
            12,
            &[
                "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
            ],
        )?;
        let dow = Field::parse(
            fields.next()?,
            0,
            6,
            &["sun", "mon", "tue", "wed", "thu", "fri", "sat"],
        )?;
        if fields.next().is_some() {
            return None;
        }
        Some(Self {
            zone,
            min,
            hour,
            dom,
            month,
            dow,
        })
    }

    pub(crate) fn timezone(&self) -> Tz {
        self.zone
    }

    fn day_matches(&self, date: chrono::NaiveDate) -> bool {
        let weekday = self.dow.has(date.weekday().num_days_from_sunday());
        let monthday = self.dom.has(date.day());
        self.month.has(date.month())
            && if self.dom.wild || self.dow.wild {
                monthday && weekday
            } else {
                monthday || weekday
            }
    }
    fn matches(&self, now: DateTime<Utc>) -> bool {
        let time = now.with_timezone(&self.zone);
        self.day_matches(time.date_naive())
            && self.hour.has(time.hour())
            && self.min.has(time.minute())
    }
    pub(crate) fn next(&self, from: DateTime<Utc>) -> Option<DateTime<Utc>> {
        use chrono::{LocalResult, TimeZone};
        let mut day = from.with_timezone(&self.zone).date_naive();
        let last_year = day.year() + 5;
        while day.year() <= last_year {
            if self.day_matches(day) {
                let mut next = None;
                for hour in (0..24).filter(|h| self.hour.has(*h)) {
                    for minute in (0..60).filter(|m| self.min.has(*m)) {
                        let local = day.and_hms_opt(hour, minute, 0)?;
                        let mut consider = |v: DateTime<Tz>| {
                            let utc = v.to_utc();
                            if utc > from && next.is_none_or(|best| utc < best) {
                                next = Some(utc);
                            }
                        };
                        match self.zone.from_local_datetime(&local) {
                            LocalResult::None => (),
                            LocalResult::Single(v) => consider(v),
                            LocalResult::Ambiguous(a, b) => {
                                consider(a);
                                consider(b);
                            }
                        }
                    }
                }
                if next.is_some() {
                    return next;
                }
            }
            day = day.succ_opt()?;
        }
        None
    }
}
pub(crate) fn due(spec: &str, zone: Tz, now: DateTime<Utc>) -> Option<bool> {
    Some(Schedule::parse(spec, zone)?.matches(now))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_run_crosses_both_dst_boundaries() {
        let next = |spec: &str, start: &str| {
            Schedule::parse(spec, chrono_tz::America::New_York)
                .unwrap()
                .next(start.parse().unwrap())
        };
        assert_eq!(
            next("30 1 * * *", "2024-11-03T05:30:00Z"),
            Some("2024-11-03T06:30:00Z".parse().unwrap())
        );
        assert_eq!(
            next("30 2 * * *", "2024-03-10T05:00:00Z"),
            Some("2024-03-11T06:30:00Z".parse().unwrap())
        );
        assert!(next("0 0 30 feb *", "2024-01-01T00:00:00Z").is_none());
    }

    #[test]
    fn calendar_and_dst_rules() {
        let check = |spec: &str, iso: &str| due(spec, chrono_tz::UTC, iso.parse().unwrap());
        // New York sees 01:30 twice on the fall transition.
        for iso in ["2024-11-03T05:30:00Z", "2024-11-03T06:30:00Z"] {
            assert_eq!(
                check("CRON_TZ=America/New_York 30 1 * NOV SUN", iso),
                Some(true)
            );
        }
        let monday = "2024-11-04T02:00:00Z";
        assert_eq!(check("0 2 1-3 * mon", monday), Some(true));
        assert_eq!(check("0 2 */1 * tue", monday), Some(false));
        assert_eq!(check("0 2 ? nov mon-fri", monday), Some(true));
        assert_eq!(check("0 2 * * 1-7", monday), None);
    }
}
