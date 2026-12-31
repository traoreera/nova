//! `std::time` (nova.md §23.26) : horloges, dates civiles UTC, formats ISO 8601 et HTTP.

mod support;

const PROGRAMME: &str = r####"
use std::time;
use std::time::DateTime;
use std::time::Instant;

fn main() -> i32 {
    let mut failures: i64 = 0
    let epoch = DateTime::from_unix(0)
    check(&mut failures, epoch.to_iso8601() == "1970-01-01T00:00:00Z", "epoque")
    check(&mut failures, epoch.to_http_date() == "Thu, 01 Jan 1970 00:00:00 GMT", "epoque http")
    let d = DateTime::from_unix(1798586323)
    check(&mut failures, d.to_iso8601() == "2026-12-29T23:18:43Z", "2026-12-29")
    check(&mut failures, d.to_http_date() == "Tue, 29 Dec 2026 23:18:43 GMT", "2026 http")
    check(&mut failures, d.to_unix() == 1798586323, "aller-retour")
    let bissextile = DateTime::from_unix(951782400)
    check(&mut failures, bissextile.to_iso8601() == "2000-02-29T00:00:00Z", "29 fevrier 2000")
    let avant = DateTime::from_unix(-1)
    check(&mut failures, avant.to_iso8601() == "1969-12-31T23:59:59Z" && avant.weekday == 3, "avant 1970")
    let siecle = DateTime::from_unix(-2208988800)
    check(&mut failures, siecle.to_iso8601() == "1900-01-01T00:00:00Z" && siecle.weekday == 1, "1900")
    let lu = time::parse_iso8601("2026-12-29T23:18:43Z")
    check(&mut failures, lu.is_some() && lu.unwrap().to_unix() == 1798586323, "parse_iso8601")
    check(&mut failures, time::parse_iso8601("2026-02-30T00:00:00Z").is_none(), "30 fevrier refuse")
    check(&mut failures, time::parse_iso8601("2026-12-29 23:18:43").is_none(), "format refuse")
    check(&mut failures, time::days_in_month(2024, 2) == 29 && time::days_in_month(2100, 2) == 28 && time::days_in_month(2000, 2) == 29, "annees bissextiles")
    let mut s: i64 = 0
    let mut ok = true
    while s < 4000000000 {
        let dt = DateTime::from_unix(s)
        let text: string = dt.to_iso8601()
        let back = time::parse_iso8601(&text)
        if back.is_none() || back.unwrap().to_unix() != s {
            ok = false
        }
        s += 86399 * 7 + 13
    }
    check(&mut failures, ok, "aller-retour sur 130 ans")
    let debut = Instant::now()
    check(&mut failures, debut.elapsed_nanos() >= 0 && time::unix_seconds() > 1700000000 && time::unix_millis() > 1700000000000, "horloges")
    return finish(failures)
}
"####;

#[test]
fn dates_et_horloges() {
    support::verifier("temps", PROGRAMME);
}
