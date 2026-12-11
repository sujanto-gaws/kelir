//! The backup timer the provisioner writes meets NFR-AVA-004's RPO of 24 hours
//! ([#1037](https://github.com/sujanto-gaws/kelir/issues/1037)).
//!
//! **Catches:** a `kelir-backup.timer` whose worst-case gap between two
//! backups, the interval between its elapses plus the most
//! `RandomizedDelaySec` can add, is over 86,400 s. That is how
//! `load/drill.mjs` reads it, and `RandomizedDelaySec=15m` read 87,300 s.
//! **Does not catch:** `AccuracySec`, which lets systemd coalesce an elapse by
//! up to a minute by default, or a `Persistent=true` catch-up after the host
//! was down, neither of which the drill models; whether the timer is enabled
//! on a host; or whether a backup succeeds.
//!
//! **The reading is closed, and fails on what it cannot read.** The timer is
//! the heredoc after `cat > /etc/systemd/system/kelir-backup.timer <<'EOF'`,
//! quoted, so the shell expands nothing in it. Only `[Timer]` is read, and a
//! line starting `#` or `;` is a comment, as systemd reads it. `OnCalendar`
//! must appear once, as daily `*-*-* HH:MM:SS`, so `daily` is refused rather
//! than guessed. `RandomizedDelaySec` may appear once, as a whole number of
//! seconds, alone or with `s`, `m`, `min` or `h`; absent, it is 0, systemd's
//! default.

use std::{fs, path::PathBuf};

const RPO_SECONDS: u64 = 24 * 3600;
const OPENING: &str = "cat > /etc/systemd/system/kelir-backup.timer <<'EOF'";

fn provisioner() -> String {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../deploy/staging/provision-ubuntu-24.sh");
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// The timer unit's text, between its quoted heredoc opening and `EOF`.
fn timer_heredoc(script: &str) -> String {
    let mut lines = script.lines().skip_while(|line| line.trim_end() != OPENING);
    assert!(
        lines.next().is_some(),
        "provision-ubuntu-24.sh: no line `{OPENING}`; the timer is not written from a quoted heredoc"
    );
    let body: Vec<&str> = lines.by_ref().take_while(|line| *line != "EOF").collect();
    body.join("\n")
}

/// One `[Timer]` setting's values, comments skipped.
fn timer_settings<'a>(unit: &'a str, key: &str) -> Vec<&'a str> {
    let mut section = "";
    let mut values = Vec::new();
    for line in unit.lines().map(str::trim) {
        if line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') {
            section = line;
        } else if section == "[Timer]" {
            if let Some((name, value)) = line.split_once('=') {
                if name.trim() == key {
                    values.push(value.trim());
                }
            }
        }
    }
    values
}

/// Daily `*-*-* HH:MM:SS`, and nothing else: its interval in seconds.
fn interval_of(on_calendar: &str) -> u64 {
    let time = on_calendar
        .strip_prefix("*-*-* ")
        .unwrap_or_else(|| panic!("OnCalendar={on_calendar} is not daily `*-*-* HH:MM:SS`"));
    let parts: Vec<u64> = time
        .split(':')
        .map(|part| match part.parse() {
            Ok(n) if part.len() == 2 => n,
            _ => panic!("OnCalendar={on_calendar} is not daily `*-*-* HH:MM:SS`"),
        })
        .collect();
    assert!(
        parts.len() == 3 && parts[0] < 24 && parts[1] < 60 && parts[2] < 60,
        "OnCalendar={on_calendar} is not daily `*-*-* HH:MM:SS`"
    );
    RPO_SECONDS
}

/// A whole number, alone or with `s`, `m`, `min` or `h`: its seconds.
fn seconds_of(delay: &str) -> u64 {
    let digits = delay.chars().take_while(char::is_ascii_digit).count();
    let (number, unit) = delay.split_at(digits);
    let scale = match unit {
        "" | "s" => 1,
        "m" | "min" => 60,
        "h" => 3600,
        _ => 0,
    };
    match number.parse::<u64>() {
        Ok(n) if scale > 0 => n * scale,
        _ => panic!("RandomizedDelaySec={delay} is not a form this test reads"),
    }
}

/// The worst-case gap between two backups, and what it was read from.
fn worst_case_gap(unit: &str) -> (u64, String) {
    let calendars = timer_settings(unit, "OnCalendar");
    assert_eq!(
        calendars.len(),
        1,
        "[Timer] needs one OnCalendar, found {calendars:?}"
    );
    let delays = timer_settings(unit, "RandomizedDelaySec");
    assert!(
        delays.len() <= 1,
        "[Timer] has more than one RandomizedDelaySec: {delays:?}"
    );
    let delay = delays.first().copied().unwrap_or("0");
    (
        interval_of(calendars[0]) + seconds_of(delay),
        format!("OnCalendar={}, RandomizedDelaySec={delay}", calendars[0]),
    )
}

#[test]
fn the_provisioned_timer_backs_up_at_least_every_24_hours() {
    let unit = timer_heredoc(&provisioner());
    let (gap, read) = worst_case_gap(&unit);
    eprintln!("{read}: worst-case gap {gap} s");
    assert!(
        gap <= RPO_SECONDS,
        "kelir-backup.timer ({read}): the worst-case gap between two backups is {gap} s, over \
         NFR-AVA-004's RPO of {RPO_SECONDS} s"
    );
}

fn timer_with(lines: &str) -> String {
    format!("[Unit]\nDescription=t\n\n[Timer]\n{lines}\nPersistent=true\n\n[Install]\nWantedBy=timers.target")
}

/// `load/drill.mjs`'s `READER_CASES`: the delay, and the gap it must give.
#[test]
fn the_reader_gives_the_drills_three_readings() {
    for (delay, expected) in [
        ("0", 24 * 3600),
        ("15min", 24 * 3600 + 900),
        ("2h", 26 * 3600),
    ] {
        let unit = timer_with(&format!(
            "OnCalendar=*-*-* 02:30:00\nRandomizedDelaySec={delay}"
        ));
        assert_eq!(
            worst_case_gap(&unit).0,
            expected,
            "RandomizedDelaySec={delay}"
        );
    }
}

#[test]
fn the_reader_takes_each_spelling_and_skips_comments() {
    for (lines, expected) in [
        ("OnCalendar=*-*-* 02:30:00", 86_400),
        ("OnCalendar=*-*-* 02:30:00\nRandomizedDelaySec=15m", 87_300),
        ("OnCalendar=*-*-* 02:30:00\nRandomizedDelaySec=900", 87_300),
        ("OnCalendar=*-*-* 02:30:00\nRandomizedDelaySec=900s", 87_300),
        ("OnCalendar=*-*-* 02:30:00\nRandomizedDelaySec=25h", 176_400),
        (
            "OnCalendar=*-*-* 02:30:00\n# RandomizedDelaySec=15m",
            86_400,
        ),
        (
            "OnCalendar=*-*-* 02:30:00\n; RandomizedDelaySec=15m",
            86_400,
        ),
    ] {
        assert_eq!(worst_case_gap(&timer_with(lines)).0, expected, "{lines}");
    }
}

#[test]
#[should_panic(expected = "is not daily")]
fn a_calendar_word_is_refused_not_guessed() {
    worst_case_gap(&timer_with("OnCalendar=daily"));
}

#[test]
#[should_panic(expected = "more than one RandomizedDelaySec")]
fn a_second_delay_is_refused() {
    worst_case_gap(&timer_with(
        "OnCalendar=*-*-* 02:30:00\nRandomizedDelaySec=0\nRandomizedDelaySec=15m",
    ));
}

#[test]
#[should_panic(expected = "is not a form this test reads")]
fn a_compound_delay_is_refused() {
    worst_case_gap(&timer_with(
        "OnCalendar=*-*-* 02:30:00\nRandomizedDelaySec=1h 30min",
    ));
}

#[test]
#[should_panic(expected = "not written from a quoted heredoc")]
fn an_unquoted_heredoc_is_refused() {
    timer_heredoc("cat > /etc/systemd/system/kelir-backup.timer <<EOF\n[Timer]\nEOF\n");
}

/// **The timer sets nothing the reader does not model, and nothing outside
/// the heredoc changes it.** Added by `test-engineer`'s campaign on
/// 2026-12-11, where an `AccuracySec=1h` line, an `OnUnitActiveSec` line, a
/// dropped `Persistent=true` and a `kelir-backup.timer.d` drop-in adding
/// `RandomizedDelaySec=15m` each passed the reading above: the first two widen
/// the gap the reading holds to 24 hours without its seeing them, the third
/// drops the catch-up AC-1037-4 keeps, and the last is merged by systemd over
/// the unit this test reads. A new setting is a change to this test.
#[test]
fn the_provisioned_timer_sets_only_what_the_reader_models() {
    let script = provisioner();
    let unit = timer_heredoc(&script);
    let mut section = "";
    let mut keys = Vec::new();
    for line in unit.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') {
            section = line;
        } else if section == "[Timer]" {
            keys.push(line.split_once('=').map_or(line, |(key, _)| key.trim()));
        }
    }
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["OnCalendar", "Persistent", "RandomizedDelaySec"],
        "kelir-backup.timer's [Timer] sets something other than what this test reads"
    );
    assert_eq!(timer_settings(&unit, "Persistent"), ["true"]);
    assert!(
        !script.contains("kelir-backup.timer.d"),
        "provision-ubuntu-24.sh writes a drop-in for kelir-backup.timer, which this test does \
         not read"
    );
}
