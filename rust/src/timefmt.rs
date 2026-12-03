use std::time::{SystemTime, UNIX_EPOCH};

pub fn time_parts(time: SystemTime) -> (i64, u32) {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => (duration.as_secs() as i64, duration.subsec_nanos()),
        Err(error) => {
            let duration = error.duration();
            if duration.subsec_nanos() == 0 {
                (-(duration.as_secs() as i64), 0)
            } else {
                (
                    -(duration.as_secs() as i64) - 1,
                    1_000_000_000 - duration.subsec_nanos(),
                )
            }
        }
    }
}

pub fn time_json_into(output: &mut Vec<u8>, seconds: i64, nanos: u32) {
    let unix_ms = seconds * 1000 + (nanos / 1_000_000) as i64;
    output.clear();
    output.extend_from_slice(b"{\"time\":\"");
    append_rfc3339_nano(output, seconds, nanos);
    output.extend_from_slice(b"\",\"unix\":");
    append_i64(output, seconds);
    output.extend_from_slice(b",\"unixMs\":");
    append_i64(output, unix_ms);
    output.extend_from_slice(b"}\n");
}

pub fn append_rfc3339_nano(output: &mut Vec<u8>, seconds: i64, nanos: u32) {
    let mut days = seconds / 86_400;
    let mut second_of_day = seconds % 86_400;
    if second_of_day < 0 {
        second_of_day += 86_400;
        days -= 1;
    }
    let (year, month, day) = civil_from_days(days);
    let hour = second_of_day / 3_600;
    let minute = (second_of_day % 3_600) / 60;
    let second = second_of_day % 60;
    if year < 0 {
        output.push(b'-');
        append_uint(output, year.wrapping_neg() as u64, 4);
    } else {
        append_uint(output, year as u64, 4);
    }
    output.push(b'-');
    append_uint(output, month as u64, 2);
    output.push(b'-');
    append_uint(output, day as u64, 2);
    output.push(b'T');
    append_uint(output, hour as u64, 2);
    output.push(b':');
    append_uint(output, minute as u64, 2);
    output.push(b':');
    append_uint(output, second as u64, 2);
    if nanos != 0 {
        output.push(b'.');
        let fraction_start = output.len();
        append_uint(output, nanos as u64, 9);
        while output.len() > fraction_start && output.last() == Some(&b'0') {
            output.pop();
        }
    }
    output.push(b'Z');
}

fn append_i64(output: &mut Vec<u8>, value: i64) {
    if value < 0 {
        output.push(b'-');
        append_uint(output, value.wrapping_neg() as u64, 0);
    } else {
        append_uint(output, value as u64, 0);
    }
}

fn append_uint(output: &mut Vec<u8>, mut value: u64, min_width: usize) {
    let mut buffer = [0u8; 20];
    let mut index = buffer.len();
    loop {
        index -= 1;
        buffer[index] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    let digits = &buffer[index..];
    for _ in 0..min_width.saturating_sub(digits.len()) {
        output.push(b'0');
    }
    output.extend_from_slice(digits);
}

// Gregorian civil date from days since 1970-01-01.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rendered_time(seconds: i64, nanos: u32) -> String {
        let mut output = Vec::new();
        append_rfc3339_nano(&mut output, seconds, nanos);
        String::from_utf8(output).unwrap()
    }

    #[test]
    fn rfc3339_nano_trims_fraction_and_handles_dates() {
        assert_eq!(rendered_time(0, 0), "1970-01-01T00:00:00Z");
        assert_eq!(rendered_time(0, 123_000_000), "1970-01-01T00:00:00.123Z");
        assert_eq!(rendered_time(951_782_400, 0), "2000-02-29T00:00:00Z");
        assert_eq!(
            rendered_time(1_704_067_200, 1),
            "2024-01-01T00:00:00.000000001Z"
        );
        assert_eq!(
            rendered_time(-1, 999_999_999),
            "1969-12-31T23:59:59.999999999Z"
        );
        assert_eq!(rendered_time(-86_400, 0), "1969-12-31T00:00:00Z");
    }

    #[test]
    fn time_json_matches_go_response_shape() {
        let mut output = Vec::new();
        time_json_into(&mut output, 0, 123_000_000);
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "{\"time\":\"1970-01-01T00:00:00.123Z\",\"unix\":0,\"unixMs\":123}\n"
        );
    }

    #[test]
    fn time_body_buffer_is_reused() {
        let mut output = Vec::with_capacity(128);
        time_json_into(&mut output, 0, 123_000_000);
        let pointer = output.as_ptr();
        let capacity = output.capacity();
        time_json_into(&mut output, 1_704_067_200, 1);
        assert_eq!(output.as_ptr(), pointer);
        assert_eq!(output.capacity(), capacity);
    }

    #[test]
    fn system_time_before_epoch_has_normalized_fraction() {
        // Windows SystemTime precision may be coarser than one nanosecond.
        let (seconds, nanos) = time_parts(UNIX_EPOCH - std::time::Duration::new(2, 1));
        assert!(seconds == -2 || seconds == -3);
        assert!(nanos == 0 || nanos == 999_999_999);
    }
}
