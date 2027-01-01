//! Dates and times on the user's own clock. "Nine tomorrow" means nine wherever the user is by then, so no time zone
//! is stored.

use chrono::{Datelike, Days, Months, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Weekday};

pub type Date = NaiveDate;
pub type Time = NaiveTime;
pub type Moment = NaiveDateTime;

pub const MORNING: Time = NaiveTime::from_hms_opt(9, 0, 0).unwrap();

pub fn now() -> Moment {
    chrono::Local::now()
        .naive_local()
        .with_nanosecond(0)
        .unwrap_or_default()
}

/// Exactly `YYYY-MM-DD`.
pub fn date(s: &str) -> Option<Date> {
    (s.len() == 10 && !s.starts_with('+')).then(|| Date::parse_from_str(s, "%Y-%m-%d").ok())?
}

/// Exactly `HH:MM`.
pub fn time(s: &str) -> Option<Time> {
    (s.len() == 5).then(|| Time::parse_from_str(s, "%H:%M").ok())?
}

/// A calendar for the model, which is bad at counting days.
pub fn calendar(now: Moment) -> String {
    let today = now.date();
    let day = |n: u64| today + Days::new(n);
    let mut out = format!(
        "now: {} {}\ntoday: {today}\ntomorrow (kal): {}\nday after tomorrow (parso): {}\n",
        now.format("%A %Y-%m-%d %H:%M"),
        if now.hour() < 12 {
            "(before noon)"
        } else {
            "(after noon)"
        },
        day(1),
        day(2)
    );
    for n in 1..=7 {
        out += &format!("{}: {}\n", day(n).format("%A"), day(n));
    }
    let saturday = (1..=7).map(day).find(|d| d.weekday() == Weekday::Sat).unwrap_or(today);
    let first = today.with_day(1).unwrap_or(today);
    let next = first + Months::new(1);
    let last = next - Days::new(1);
    out + &format!(
        "weekend: {saturday}\none week from today: {}\nend of this month: {last}\nnext month: {} to {}\n",
        day(7),
        next,
        first + Months::new(2) - Days::new(1)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_forms_are_read() {
        assert!(date("2027-02-28").is_some() && time("23:59").is_some());
        for bad in [
            "2027-02-30",
            "2027-2-3",
            "tomorrow",
            "",
            "2027-02-28T10:00",
            "+2027-1-01",
        ] {
            assert!(date(bad).is_none(), "{bad}");
        }
        for bad in ["24:00", "9:00", "09:00:00", "", "noon!"] {
            assert!(time(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn the_calendar_knows_the_ends_of_months_and_years() {
        let c = calendar(date("2027-12-31").unwrap().and_time(time("21:00").unwrap()));
        for line in [
            "now: Friday 2027-12-31 21:00 (after noon)",
            "tomorrow (kal): 2028-01-01",
            "Friday: 2028-01-07",
            "weekend: 2028-01-01",
            "end of this month: 2027-12-31",
            "next month: 2028-01-01 to 2028-01-31",
        ] {
            assert!(c.lines().any(|l| l == line), "{line}\n{c}");
        }
    }
}
