//! Calendar integration: reads an ICS feed and lists the events of a time window (recurrences expanded).

use anyhow::{bail, Result};
use chrono::{DateTime, Duration, FixedOffset, NaiveDate, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct CalendarPerson {
    pub name: String,
    pub email: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct CalendarEvent {
    pub id: String,
    #[serde(rename = "seriesId", skip_serializing_if = "String::is_empty")]
    pub series_id: String,
    pub title: String,
    #[serde(rename = "startTimeUtc")]
    pub start_time_utc: String,
    #[serde(rename = "endTimeUtc")]
    pub end_time_utc: String,
    #[serde(rename = "lastModifiedTimeUtc")]
    pub last_modified_time_utc: String,
    #[serde(rename = "startTime")]
    pub start_time: String,
    #[serde(rename = "endTime")]
    pub end_time: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub locations: Vec<String>,
    #[serde(rename = "responseStatus")]
    pub response_status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub organizer: Option<CalendarPerson>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub attendees: Vec<CalendarPerson>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CalendarEventsResponse {
    #[serde(rename = "retrievedAtUtc")]
    pub retrieved_at_utc: String,
    pub events: Vec<CalendarEvent>,
}

const CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(5 * 60);
const MAX_FEED_BYTES: usize = 32 << 20;

/// url -> (feed, fetched at)
type FeedCache = Mutex<HashMap<String, (Vec<u8>, Instant)>>;

fn cache() -> &'static FeedCache {
    static C: OnceLock<FeedCache> = OnceLock::new();
    C.get_or_init(Default::default)
}

async fn fetch(url: &str, insecure: bool, reach: super::net::Reach) -> Result<Vec<u8>> {
    if let Some((data, at)) = cache().lock().unwrap().get(url) {
        if at.elapsed() < CACHE_TTL {
            return Ok(data.clone());
        }
    }
    super::net::check_url(url, reach)?;
    let client = super::net::client(insecure, reach, std::time::Duration::from_secs(30))?;
    let resp = client.get(url).send().await?;
    if resp.status() != reqwest::StatusCode::OK {
        bail!("fetching ICS: status {}", resp.status().as_u16());
    }
    let data = super::net::read_capped(resp, MAX_FEED_BYTES as u64).await.map_err(|_| anyhow::anyhow!("ICS feed too large"))?;
    cache().lock().unwrap().insert(url.to_string(), (data.clone(), Instant::now()));
    Ok(data)
}

pub async fn list_events(url: &str, insecure: bool, reach: super::net::Reach, start: DateTime<Utc>, end: DateTime<Utc>) -> Result<CalendarEventsResponse> {
    let data = fetch(url, insecure, reach).await?;
    let events = events_in_window(&String::from_utf8_lossy(&data), start, end);
    Ok(CalendarEventsResponse { retrieved_at_utc: crate::util::now_rfc3339nano(), events })
}

struct Prop {
    name: String,
    params: HashMap<String, String>,
    value: String,
}

fn parse_line(line: &str) -> Option<Prop> {
    // name[;param=value...]:value, parameter values may be quoted and contain ':' or ';'
    let mut in_quotes = false;
    let mut split = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_quotes = !in_quotes,
            ':' if !in_quotes => {
                split = Some(i);
                break;
            }
            _ => {}
        }
    }
    let i = split?;
    let (head, value) = (&line[..i], &line[i + 1..]);
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    in_quotes = false;
    for c in head.chars() {
        match c {
            '"' => in_quotes = !in_quotes,
            ';' if !in_quotes => parts.push(std::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    parts.push(cur);
    let name = parts.remove(0).to_uppercase();
    let params = parts.into_iter().filter_map(|p| p.split_once('=').map(|(k, v)| (k.to_uppercase(), v.to_string()))).collect();
    Some(Prop { name, params, value: value.to_string() })
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Outlook writes Windows zone names into TZID.
fn windows_zone(name: &str) -> Option<&'static str> {
    Some(match name {
        "AUS Central Standard Time" => "Australia/Darwin",
        "AUS Eastern Standard Time" => "Australia/Sydney",
        "Afghanistan Standard Time" => "Asia/Kabul",
        "Alaskan Standard Time" => "America/Anchorage",
        "Arab Standard Time" => "Asia/Riyadh",
        "Arabian Standard Time" => "Asia/Dubai",
        "Arabic Standard Time" => "Asia/Baghdad",
        "Argentina Standard Time" => "America/Argentina/Buenos_Aires",
        "Atlantic Standard Time" => "America/Halifax",
        "Azerbaijan Standard Time" => "Asia/Baku",
        "Azores Standard Time" => "Atlantic/Azores",
        "Canada Central Standard Time" => "America/Regina",
        "Cape Verde Standard Time" => "Atlantic/Cape_Verde",
        "Central America Standard Time" => "America/Guatemala",
        "Central Asia Standard Time" => "Asia/Almaty",
        "Central Brazilian Standard Time" => "America/Cuiaba",
        "Central Europe Standard Time" => "Europe/Budapest",
        "Central European Standard Time" => "Europe/Warsaw",
        "Central Pacific Standard Time" => "Pacific/Guadalcanal",
        "Central Standard Time" => "America/Chicago",
        "Central Standard Time (Mexico)" => "America/Mexico_City",
        "China Standard Time" => "Asia/Shanghai",
        "E. Africa Standard Time" => "Africa/Nairobi",
        "E. Australia Standard Time" => "Australia/Brisbane",
        "E. Europe Standard Time" => "Europe/Chisinau",
        "E. South America Standard Time" => "America/Sao_Paulo",
        "Eastern Standard Time" => "America/New_York",
        "Egypt Standard Time" => "Africa/Cairo",
        "FLE Standard Time" => "Europe/Kiev",
        "GMT Standard Time" => "Europe/London",
        "GTB Standard Time" => "Europe/Bucharest",
        "Georgian Standard Time" => "Asia/Tbilisi",
        "Greenland Standard Time" => "America/Godthab",
        "Greenwich Standard Time" => "Atlantic/Reykjavik",
        "Hawaiian Standard Time" => "Pacific/Honolulu",
        "India Standard Time" => "Asia/Calcutta",
        "Iran Standard Time" => "Asia/Tehran",
        "Israel Standard Time" => "Asia/Jerusalem",
        "Jordan Standard Time" => "Asia/Amman",
        "Korea Standard Time" => "Asia/Seoul",
        "Mauritius Standard Time" => "Indian/Mauritius",
        "Middle East Standard Time" => "Asia/Beirut",
        "Mountain Standard Time" => "America/Denver",
        "Mountain Standard Time (Mexico)" => "America/Chihuahua",
        "Myanmar Standard Time" => "Asia/Rangoon",
        "N. Central Asia Standard Time" => "Asia/Novosibirsk",
        "Namibia Standard Time" => "Africa/Windhoek",
        "Nepal Standard Time" => "Asia/Katmandu",
        "New Zealand Standard Time" => "Pacific/Auckland",
        "Newfoundland Standard Time" => "America/St_Johns",
        "North Asia East Standard Time" => "Asia/Irkutsk",
        "North Asia Standard Time" => "Asia/Krasnoyarsk",
        "Pacific SA Standard Time" => "America/Santiago",
        "Pacific Standard Time" => "America/Los_Angeles",
        "Pacific Standard Time (Mexico)" => "America/Tijuana",
        "Pakistan Standard Time" => "Asia/Karachi",
        "Romance Standard Time" => "Europe/Paris",
        "Russia Time Zone 3" => "Europe/Samara",
        "Russian Standard Time" => "Europe/Moscow",
        "SA Eastern Standard Time" => "America/Cayenne",
        "SA Pacific Standard Time" => "America/Bogota",
        "SA Western Standard Time" => "America/La_Paz",
        "SE Asia Standard Time" => "Asia/Bangkok",
        "Singapore Standard Time" => "Asia/Singapore",
        "South Africa Standard Time" => "Africa/Johannesburg",
        "Sri Lanka Standard Time" => "Asia/Colombo",
        "Taipei Standard Time" => "Asia/Taipei",
        "Tasmania Standard Time" => "Australia/Hobart",
        "Tokyo Standard Time" => "Asia/Tokyo",
        "Turkey Standard Time" => "Europe/Istanbul",
        "US Eastern Standard Time" => "America/Indianapolis",
        "US Mountain Standard Time" => "America/Phoenix",
        "UTC" => "UTC",
        "Venezuela Standard Time" => "America/Caracas",
        "W. Australia Standard Time" => "Australia/Perth",
        "W. Central Africa Standard Time" => "Africa/Lagos",
        "W. Europe Standard Time" => "Europe/Berlin",
        "West Asia Standard Time" => "Asia/Tashkent",
        "West Pacific Standard Time" => "Pacific/Port_Moresby",
        "Yakutsk Standard Time" => "Asia/Yakutsk",
        _ => return None,
    })
}

fn load_timezone(tzid: &str) -> Tz {
    let tzid = tzid.trim_matches('"');
    tzid.parse::<Tz>().ok().or_else(|| windows_zone(tzid).and_then(|z| z.parse().ok())).unwrap_or_else(|| {
        tracing::warn!("[ics] unknown timezone {tzid:?}, falling back to UTC");
        Tz::UTC
    })
}

/// A DTSTART/DTEND style value in its own zone.
fn parse_time(p: &Prop) -> Option<DateTime<Tz>> {
    let v = p.value.trim();
    if v.len() == 8 {
        let d = NaiveDate::parse_from_str(v, "%Y%m%d").ok()?;
        return Tz::UTC.from_local_datetime(&d.and_hms_opt(0, 0, 0)?).single();
    }
    if let Some(utc) = v.strip_suffix('Z') {
        let n = NaiveDateTime::parse_from_str(utc, "%Y%m%dT%H%M%S").ok()?;
        return Some(Tz::UTC.from_utc_datetime(&n));
    }
    let n = NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M%S").ok()?;
    let tz = p.params.get("TZID").map(|t| load_timezone(t)).unwrap_or(Tz::UTC);
    // a local time skipped or repeated by a DST change resolves to the earlier instant
    tz.from_local_datetime(&n).earliest().or_else(|| tz.from_local_datetime(&(n + Duration::hours(1))).earliest())
}

fn parse_duration(v: &str) -> Option<Duration> {
    let (neg, v) = match v.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, v.strip_prefix('+').unwrap_or(v)),
    };
    let v = v.strip_prefix('P')?;
    let mut total = Duration::zero();
    let mut num = String::new();
    for c in v.chars() {
        match c {
            '0'..='9' => num.push(c),
            'T' => {}
            unit => {
                let n: i64 = num.parse().ok()?;
                num.clear();
                total += match unit {
                    'W' => Duration::weeks(n),
                    'D' => Duration::days(n),
                    'H' => Duration::hours(n),
                    'M' => Duration::minutes(n),
                    'S' => Duration::seconds(n),
                    _ => return None,
                };
            }
        }
    }
    Some(if neg { -total } else { total })
}

#[derive(Default)]
struct RawEvent {
    uid: String,
    summary: String,
    location: String,
    start: Option<DateTime<Tz>>,
    end: Option<DateTime<Tz>>,
    all_day: bool,
    rrule: Option<String>,
    exdates: Vec<DateTime<Tz>>,
    recurrence_id: Option<DateTime<Tz>>,
    last_modified: Option<DateTime<Tz>>,
    stamp: Option<DateTime<Tz>>,
    organizer: Option<CalendarPerson>,
    attendees: Vec<(CalendarPerson, String)>,
    cancelled: bool,
}

fn person(p: &Prop) -> CalendarPerson {
    let lower = p.value.to_lowercase();
    let email = lower.strip_prefix("mailto:").unwrap_or(&lower).to_string();
    let name = p.params.get("CN").map(|c| c.trim_matches('"').to_string()).filter(|c| !c.is_empty()).unwrap_or_else(|| email.clone());
    CalendarPerson { name, email }
}

fn parse_events(ics: &str) -> Vec<RawEvent> {
    // unfold: a line starting with a space or tab continues the previous one
    let mut lines: Vec<String> = Vec::new();
    for raw in ics.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        match raw.strip_prefix(' ').or_else(|| raw.strip_prefix('\t')) {
            Some(cont) if !lines.is_empty() => lines.last_mut().unwrap().push_str(cont),
            _ => lines.push(raw.to_string()),
        }
    }
    let mut events = Vec::new();
    let mut cur: Option<RawEvent> = None;
    let mut nested = 0;
    for line in lines {
        let Some(p) = parse_line(&line) else { continue };
        match (p.name.as_str(), p.value.to_uppercase().as_str()) {
            ("BEGIN", "VEVENT") => {
                cur = Some(RawEvent::default());
                continue;
            }
            ("END", "VEVENT") => {
                if let Some(mut e) = cur.take() {
                    if e.end.is_none() {
                        e.end = e.start.map(|s| if e.all_day { s + Duration::days(1) } else { s });
                    }
                    events.push(e);
                }
                continue;
            }
            ("BEGIN", _) if cur.is_some() => nested += 1,
            ("END", _) if cur.is_some() => nested -= 1,
            _ => {}
        }
        let Some(e) = cur.as_mut() else { continue };
        if nested > 0 {
            continue;
        }
        match p.name.as_str() {
            "UID" => e.uid = p.value.clone(),
            "SUMMARY" => e.summary = unescape(&p.value),
            "LOCATION" => e.location = unescape(&p.value),
            "DTSTART" => {
                e.all_day = p.value.trim().len() == 8;
                e.start = parse_time(&p);
            }
            "DTEND" => e.end = parse_time(&p),
            "DURATION" => {
                if let (Some(s), Some(d)) = (e.start, parse_duration(p.value.trim())) {
                    e.end = Some(s + d);
                }
            }
            "RRULE" => e.rrule = Some(p.value.trim().to_string()),
            "EXDATE" => {
                for v in p.value.split(',') {
                    let one = Prop { name: String::new(), params: p.params.clone(), value: v.to_string() };
                    e.exdates.extend(parse_time(&one));
                }
            }
            "RECURRENCE-ID" => e.recurrence_id = parse_time(&p),
            "LAST-MODIFIED" => e.last_modified = parse_time(&p),
            "DTSTAMP" => e.stamp = parse_time(&p),
            "STATUS" => e.cancelled = p.value.trim().eq_ignore_ascii_case("CANCELLED"),
            "ORGANIZER" => e.organizer = Some(person(&p)),
            "ATTENDEE" => e.attendees.push((person(&p), p.params.get("PARTSTAT").cloned().unwrap_or_default())),
            _ => {}
        }
    }
    events
}

/// Occurrence starts of a recurring event that can touch the window.
fn occurrences(e: &RawEvent, start: DateTime<Tz>, from: DateTime<Utc>, to: DateTime<Utc>) -> Vec<DateTime<Tz>> {
    let Some(rule) = &e.rrule else { return vec![start] };
    let tz = start.timezone();
    let dtstart = if tz == Tz::UTC { format!("DTSTART:{}", start.format("%Y%m%dT%H%M%SZ")) } else { format!("DTSTART;TZID={}:{}", tz.name(), start.format("%Y%m%dT%H%M%S")) };
    let set = match format!("{dtstart}\nRRULE:{rule}").parse::<rrule::RRuleSet>() {
        Ok(s) => s,
        Err(err) => {
            tracing::warn!("[ics] cannot expand rule {rule:?} of {}: {err}", e.uid);
            return vec![start];
        }
    };
    let utc = rrule::Tz::UTC;
    let result = set.after(from.with_timezone(&utc)).before(to.with_timezone(&utc)).all(2000);
    result.dates.into_iter().map(|d| d.with_timezone(&Utc).with_timezone(&tz)).collect()
}

const UTC_FMT: &str = "%Y-%m-%dT%H:%M:%SZ";

fn local_fmt(t: DateTime<Tz>) -> String {
    let fixed: DateTime<FixedOffset> = t.fixed_offset();
    fixed.format("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

fn convert(e: &RawEvent, start: DateTime<Tz>, end: DateTime<Tz>, recurring: bool) -> CalendarEvent {
    let last_mod = e.last_modified.or(e.stamp).map(|t| t.with_timezone(&Utc)).unwrap_or_else(Utc::now);
    let mut response_status = "accepted";
    for (_, status) in &e.attendees {
        match status.to_uppercase().as_str() {
            "ACCEPTED" => response_status = "accepted",
            "DECLINED" => response_status = "declined",
            "TENTATIVE" => response_status = "tentative",
            _ => {}
        }
    }
    CalendarEvent {
        id: if recurring { format!("{}_{}", e.uid, start.with_timezone(&Utc).format("%Y%m%dT%H%M%SZ")) } else { e.uid.clone() },
        series_id: if recurring { e.uid.clone() } else { String::new() },
        title: e.summary.clone(),
        start_time_utc: start.with_timezone(&Utc).format(UTC_FMT).to_string(),
        end_time_utc: end.with_timezone(&Utc).format(UTC_FMT).to_string(),
        last_modified_time_utc: last_mod.format(UTC_FMT).to_string(),
        start_time: local_fmt(start),
        end_time: local_fmt(end),
        locations: if e.location.is_empty() { vec![] } else { vec![e.location.clone()] },
        response_status: response_status.into(),
        organizer: e.organizer.clone(),
        attendees: e.attendees.iter().map(|a| a.0.clone()).collect(),
    }
}

/// All events overlapping [from, to), recurrences expanded, sorted by start.
pub fn events_in_window(ics: &str, from: DateTime<Utc>, to: DateTime<Utc>) -> Vec<CalendarEvent> {
    let raw = parse_events(ics);
    // occurrences replaced by a rescheduled instance (RECURRENCE-ID)
    let overrides: HashSet<(String, i64)> = raw.iter().filter_map(|e| e.recurrence_id.map(|r| (e.uid.clone(), r.timestamp()))).collect();
    let mut out = Vec::new();
    for e in &raw {
        let (Some(start), Some(end)) = (e.start, e.end) else { continue };
        if e.cancelled {
            continue;
        }
        let duration = end.signed_duration_since(start).max(Duration::zero());
        let recurring = e.rrule.is_some() || e.recurrence_id.is_some();
        let exdates: HashSet<i64> = e.exdates.iter().map(|d| d.timestamp()).collect();
        for occ in occurrences(e, start, from - duration - Duration::seconds(1), to) {
            let occ_end = occ + duration;
            let ts = occ.timestamp();
            if exdates.contains(&ts) || (e.rrule.is_some() && overrides.contains(&(e.uid.clone(), ts))) {
                continue;
            }
            // an instant event counts when it starts inside the window
            let overlaps = occ.with_timezone(&Utc) < to && (occ_end.with_timezone(&Utc) > from || (duration.is_zero() && occ.with_timezone(&Utc) >= from));
            if overlaps {
                out.push(convert(e, occ, occ_end, recurring));
            }
        }
    }
    out.sort_by(|a, b| a.start_time_utc.cmp(&b.start_time_utc));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().to_utc()
    }

    const FEED: &str = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:single\r\nSUMMARY:Lunch\\, with\r\n  friends\r\nLOCATION:Cafe\r\nDTSTART;TZID=Europe/Berlin:20260112T120000\r\nDTEND;TZID=Europe/Berlin:20260112T130000\r\nDTSTAMP:20260101T000000Z\r\nORGANIZER;CN=\"Boss: The One\":MAILTO:Boss@Example.com\r\nATTENDEE;CN=Me;PARTSTAT=TENTATIVE:mailto:me@example.com\r\nBEGIN:VALARM\r\nSUMMARY:not the title\r\nEND:VALARM\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:weekly\r\nSUMMARY:Standup\r\nDTSTART;TZID=W. Europe Standard Time:20260105T090000\r\nDURATION:PT30M\r\nRRULE:FREQ=DAILY\r\nEXDATE;TZID=W. Europe Standard Time:20260113T090000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:weekly\r\nRECURRENCE-ID;TZID=W. Europe Standard Time:20260114T090000\r\nSUMMARY:Standup (moved)\r\nDTSTART;TZID=W. Europe Standard Time:20260114T110000\r\nDTEND;TZID=W. Europe Standard Time:20260114T113000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:old\r\nSUMMARY:Past\r\nDTSTART:20200101T100000Z\r\nDTEND:20200101T110000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:allday\r\nSUMMARY:Holiday\r\nDTSTART;VALUE=DATE:20260113\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:gone\r\nSTATUS:CANCELLED\r\nDTSTART:20260112T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn window_recurrence_and_overrides() {
        let ev = events_in_window(FEED, utc("2026-01-12T00:00:00Z"), utc("2026-01-15T00:00:00Z"));
        let got: Vec<(&str, &str)> = ev.iter().map(|e| (e.title.as_str(), e.start_time_utc.as_str())).collect();
        assert_eq!(
            got,
            [
                ("Standup", "2026-01-12T08:00:00Z"),
                ("Lunch, with friends", "2026-01-12T11:00:00Z"),
                ("Holiday", "2026-01-13T00:00:00Z"),
                ("Standup (moved)", "2026-01-14T10:00:00Z"),
            ]
        );
        let lunch = &ev[1];
        assert_eq!(lunch.start_time, "2026-01-12T12:00:00+01:00");
        assert_eq!(lunch.end_time_utc, "2026-01-12T12:00:00Z");
        assert_eq!(lunch.organizer, Some(CalendarPerson { name: "Boss: The One".into(), email: "boss@example.com".into() }));
        assert_eq!(lunch.response_status, "tentative");
        assert_eq!(lunch.locations, ["Cafe"]);
        assert_eq!(lunch.last_modified_time_utc, "2026-01-01T00:00:00Z");
        assert_eq!((ev[0].id.as_str(), ev[0].series_id.as_str()), ("weekly_20260112T080000Z", "weekly"));
        assert_eq!(ev[0].end_time_utc, "2026-01-12T08:30:00Z");
        let json = serde_json::to_value(&ev[2]).unwrap();
        assert!(json.get("seriesId").is_none() && json.get("organizer").is_none() && json.get("attendees").is_none());
    }

    #[test]
    fn durations_and_garbage() {
        assert_eq!(parse_duration("P1DT2H30M"), Some(Duration::minutes(26 * 60 + 30)));
        assert_eq!(parse_duration("-PT15M"), Some(Duration::minutes(-15)));
        assert!(parse_duration("15M").is_none());
        assert!(events_in_window("not a calendar", utc("2026-01-01T00:00:00Z"), utc("2026-01-02T00:00:00Z")).is_empty());
        assert_eq!(load_timezone("Nowhere/None"), Tz::UTC);
    }
}
