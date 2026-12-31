/// Incremental check: replacing a base grant only releases its previous amount.
pub fn fits(capacity: i64, allocated: i64, replaced: i64, requested: i64) -> bool {
    i128::from(allocated) - i128::from(replaced) + i128::from(requested) <= i128::from(capacity)
}

pub struct Debit {
    pub taken: i64,
    pub used: i64,
    pub exhausted: bool,
}
pub fn debit(amount: i64, used: i64, remaining: i64) -> Option<Debit> {
    let available = (amount - used).max(0);
    if available == 0 || remaining <= 0 {
        return None;
    }
    let taken = available.min(remaining);
    Some(Debit {
        taken,
        used: used + taken,
        exhausted: used + taken >= amount,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replacement_is_source_scoped() {
        assert!(fits(1000, 700, 200, 450));
        assert!(!fits(1000, 700, 200, 550));
        assert!(!fits(1000, 700, 0, 450));
        assert!(!fits(i64::MAX, i64::MAX, 0, 1));
    }
    #[test]
    fn partial_and_exhausted() {
        let d = debit(80, 20, 30).unwrap();
        assert_eq!((d.taken, d.used, d.exhausted), (30, 50, false));
        let d = debit(80, 50, 60).unwrap();
        assert_eq!((d.taken, d.used, d.exhausted), (30, 80, true));
        assert!(debit(80, 100, 1).is_none());
    }
}

use jiff::civil::Date;

pub fn compute_period_start(today: Date, reset_day: i32) -> Date {
    let day = reset_day.clamp(1, 28) as i8;
    let start =
        Date::new(today.year(), today.month(), day).expect("days 1 through 28 are valid in every month");
    if today.day() >= day {
        start
    } else {
        start.checked_sub(jiff::Span::new().months(1)).unwrap_or(today)
    }
}

#[test]
fn monthly_reset_across_leap_day_and_year_end() {
    use jiff::civil::date;
    assert_eq!(compute_period_start(date(2024, 2, 29), 28), date(2024, 2, 28));
    assert_eq!(compute_period_start(date(2024, 1, 1), 28), date(2023, 12, 28));
    for day in 1..=28 {
        assert_eq!(
            compute_period_start(date(2024, 3, day), i32::from(day)),
            date(2024, 3, day)
        );
    }
}
