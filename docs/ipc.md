# EventKit service protocol

The Rust UI and the Swift service talk over newline-delimited JSON on stdin and stdout. Every
message carries protocol v4. Every request has a numeric `id`, a `method` and a `params` object.
A response repeats the `id` and holds either `result` or a typed `error`. A reader ignores
unknown fields, so a later version can add fields.

```json
{"protocol":4,"id":1,"method":"fetchEvents","params":{"start":"2026-08-01T00:00:00Z","end":"2026-09-01T00:00:00Z","calendarIds":[],"fetchRequest":{"instantRange":{"start":"2026-08-01T00:00:00Z","end":"2026-09-01T00:00:00Z"},"allDayRange":{"startDate":"2026-08-01","endDateExclusive":"2026-09-01"}}}}
{"protocol":4,"id":1,"result":[]}
```

The service can send a change notification without a request:

```json
{"protocol":4,"notification":"storeChanged"}
```

The notification thread only marks the store as changed. The helper resets its EventKit store
before it handles the next request, on the request thread.

The methods:

| Method | Purpose |
| --- | --- |
| `authorizationStatus` | Read the EventKit permission state |
| `requestAccess` | Request full event access |
| `listCalendars` | List the EventKit calendars and their source data. Each calendar object has `isDefault`: `true` for the calendar of `EKEventStore.defaultCalendarForNewEvents`, else `false` |
| `fetchEvents` | Fetch the expanded EventKit occurrences of a UTC range, with an optional calendar-date range |
| `createEvent` | Create an `EKEvent` |
| `updateEvent` | Update one occurrence or the future occurrences of a recurring event |
| `deleteEvent` | Delete one occurrence or the future occurrences of a recurring event |
| `calendar.capabilities` | Report which calendar changes the helper supports |
| `calendar.sources` | List the stable EventKit sources |
| `calendar.create` | Create an event calendar in a selected source |
| `calendar.rename` | Rename one calendar by its stable ID |
| `calendar.setColor` | Change the `#RRGGBB` display color of one calendar |
| `calendar.delete` | Remove one calendar by its stable ID. The removal is destructive |

Calendar-domain errors use stable snake-case `error.code` values such as `permission_denied`,
`not_found`, `unsupported`, `invalid`, `read_only` and `source_not_found`. The message is for the
user. A client must branch on the code. The Rust client reads `unsupported` by method. From a
`calendar.*` method it becomes `CalendarError::Unsupported`. From an event method it becomes
`BackendError::Unsupported` and keeps the helper message for the user.

The event writes `createEvent`, `updateEvent` and `deleteEvent` check the Calendar access first,
like `fetchEvents`. Without full access, they fail with the camel-case code `permissionDenied`,
the same code as `fetchEvents`. Only the `calendar.*` methods use `permission_denied`. After each
failed request, the helper resets the EventKit store, so that unsaved changes do not reach the
next request.

## IPC troubleshooting and recovery

The Rust client treats the helper boundary as fail-closed. Each transport failure has a type:

- A helper EOF is **helper exited**.
- A request deadline is **timeout**.
- Invalid JSON is **malformed JSON**.
- An envelope without a valid notification or response shape is **unknown message schema**.
- A protocol version other than v4 is **version mismatch**.

These are transport failures, not calendar-domain errors. The client retries no EventKit
mutation and synthesizes none.

After a helper exit, a corrupted response or a version mismatch, all pending IPC requests fail at
once. The cached UI state stays available.

- After a helper exit or a corrupted response, the backend reports its disconnected or
  restarting state, and the reconnect supervisor starts a fresh helper. The delay before each
  start grows from 1 s to 30 s (1, 2, 5, 10, 30). Only a helper that sent at least one message
  resets the delay to 1 s. So a helper that crashes at launch does not restart once per second.
- After a version mismatch, the client does not start the helper again, because a new start of
  the same helper gives the same mismatch. The state stays `ProtocolMismatch`, and each later
  request fails with the same version mismatch. Rebuild or reinstall the matching helper, then
  start agendr again.

If the helper crashes or sends a malformed response, run `agendr doctor`. Collect the
diagnostics from the helper path that it reports.

Each request waits 30 s for its reply. `requestAccess` waits 75 s, because the helper waits up to
60 s for the answer to the permission dialog. So the helper reports a permission timeout before
the client reports a timeout.

## Alarm update intent

`createEvent` carries its concrete `event.alarms` array. `updateEvent` also carries
`alarmMutation`. `{"kind":"preserve"}` leaves the existing native `EKAlarm` objects untouched.
`{"kind":"replace","alarms":[...]}` replaces them in one step. An empty replacement clears the
alarms. Each replacement alarm must hold exactly one of `relativeSeconds` or `absoluteDate`. A
malformed entry fails the complete update. The helper drops no entry. Event payloads include
`isEditable`. If an older cached payload has no such metadata, the client treats the alarm as
protected. Current clients always send an explicit mutation. For an older client, the helper
reads an omitted update field as `preserve`, never as a replacement.

An event payload can include `timeZoneProvenance`. `explicitEvent` means that EventKit supplied
`event.timeZone`. `helperFallback` means that the helper supplied its current time zone only for
compatibility. A missing field decodes as `unknown`. The field is additive since IPC v2. It stops
the all-day absolute-alarm editing from reading a fallback time zone as provider metadata.

### All-day calendar-date identity

For newly fetched all-day events, the helper also gives the optional fields `allDayStartDate`
and `allDayEndDateExclusive` as ISO calendar dates (`YYYY-MM-DD`). They identify the
authoritative floating interval `[startDate, endDateExclusive)` at the EventKit boundary,
independent of the legacy UTC `start` and `end` compatibility instants. A one-day event on
10 September is `2026-09-10` through `2026-09-11`. An event that shows from 10 through
12 September ends exclusively on `2026-09-13`.

The fields are additive since IPC v2 and absent from older cached payloads. If the fields are
missing, no trusted all-day date identity exists. A client must not reconstruct it from the
legacy UTC timestamps. The staged migration has this order:

1. The metadata transport.
2. The rendering and the search.
3. The editor and the save.
4. The insert line and the provider mutations.
5. The audit of the ranges and the recurring boundaries.

For an update of an existing event, `timeMutation` is explicit. `{"kind":"preserve"}` leaves the
EventKit `startDate`, `endDate`, `isAllDay` and `timeZone` untouched.
`{"kind":"replaceAllDay","startDate":"YYYY-MM-DD","endDateExclusive":"YYYY-MM-DD"}` replaces a
trusted floating all-day interval with its exclusive domain end. The helper builds the provider
dates. Rust never sends UTC midnight instants for it. A timed update keeps the `replaceLegacy`
behavior. For an edit of an unrelated field, an ambiguous legacy all-day payload uses
`preserve`. The helper does not reconstruct it from the compatibility timestamps.

## Fields that an update keeps

An `updateEvent` request carries the full draft, but the helper writes only the fields that the
user changed. So a move or an edit keeps the EventKit data that agendr does not show or edit.

- **Title.** The helper sends the real title. An event without a title has the title `""`. The
  Rust UI shows a placeholder (`Event::display_title`). An update with an empty title succeeds
  in one case: the stored title is empty or missing. Then the stored title stays unchanged. A create
  needs a title that is not blank.
- **URL.** A non-empty `url` that Foundation cannot read fails with `invalid` and changes
  nothing. An empty `url` clears the URL.
- **Time zone.** An empty or unknown `timeZone` keeps the stored zone. A floating event stays
  floating. A draft of a floating event (`timeZoneProvenance` is `helperFallback`) sends `""`
  (`Event::draft_time_zone`). Older drafts send the fallback zone back. When the event has no
  zone and the request zone is the machine zone of the save, the event also stays floating.
  Another zone in the request pins the event to that zone.
  If a legacy update makes an all-day event timed, the event takes the request zone. If the
  request has no zone, the event takes the machine zone. The event does not stay floating.
- **Availability.** If the value did not change, the helper does not write the availability. The
  helper never writes `notSupported` or an unknown value. When the calendar supports no availability
  (`EKCalendar.supportedEventAvailabilities` is empty), the helper ignores the value. When the
  calendar supports availability but not the changed value, the update fails with `invalid`. A
  create does not fail, because its value is the default and not a choice of the user.
- **Recurrence.** agendr models only the frequency, the interval, the weekdays and the end. When
  the `recurrence` array of the request equals the reduced form of the existing rules, the helper
  keeps the existing rules. When a rule keeps its frequency and its weekdays, only its interval
  or its end changed. Then the helper copies `daysOfTheMonth`, `monthsOfTheYear`,
  `weeksOfTheYear`, `daysOfTheYear` and `setPositions` from the existing rule at the same index.
  A changed frequency or changed weekdays replace the rule with the reduced model.
  The helper compares the weekdays as a set, without their order. agendr sends them
  Monday-first.

### Updates that the event form sends

- A recurrence `endDate` from the editor is 23:59:59 local time on the end date, in the zone of
  the event.
- A switch of a timed event to all-day sends `replaceAllDay`. Its `event` payload has
  `allDay: true` and the dates at 00:00 UTC.
- A switch of an all-day event to timed sends `replaceLegacy` with `allDay: false`.

## Create-time temporal input

`EventDraft.time` is the only temporal authority for a new event. A timed draft uses
`{"kind":"timed","start":"<ISO-8601 UTC>","end":"<ISO-8601 UTC>"}`. An all-day draft uses
`{"kind":"allDay","startDate":"YYYY-MM-DD","endDateExclusive":"YYYY-MM-DD"}`. It represents the
floating, half-open calendar-date interval `[startDate, endDateExclusive)`. Rust must not build
all-day events from UTC midnight timestamps.

The `createEvent` request carries this typed `time` object as it is. Swift parses the timed ISO
instants as before. For an all-day creation, Swift converts only `startDate` and
`endDateExclusive` through the shared EventKit calendar component helper. Rust never creates
all-day UTC midnight timestamps. An old serialized all-day draft decodes only as
`legacyAllDayUnknown`. That is an explicit compatibility state, and its UTC instants are no
calendar-date identity. The helper rejects a create request with that state and does not guess.

The structured EventForm emits the `allDay` create input from its `YYYY-MM-DD` start buffer and
its inclusive end-date buffer. It converts the inclusive end of the UI to the exclusive domain
end with calendar-date arithmetic. An update of an existing event uses `timeMutation`. The insert
line and the duplicate creation have their own staged compatibility migrations.

The insert line follows the same split. A line without a time gives `EventTimeInput::AllDay` for
the selected day. A timed line stays instant-based in the configured local time zone. The insert
line rejects relative alerts for all-day events. The duplicate creation uses the trusted all-day
date metadata as it is. It rejects an old all-day event without that metadata and does not guess
from its compatibility instants.

## Fetch and cache boundaries

RangeLoader sends spans of at most 1095 days per `fetchEvents` request, because EventKit
`predicateForEvents` matches only the first 4 years of a span. So a long cache window needs
several requests.

An empty `calendarIds` list reads all calendars. A list that names calendars reads only the
calendars that exist. If no named calendar exists, the result is an empty array. EventKit can
read an empty calendar list as all calendars, so the helper does not send one.

RangeLoader and `fetchEvents` keep their half-open UTC transport intervals for the provider
queries, the fetched-range coverage and the timed events. When the helper returns an all-day
event, its trusted `[allDayStartDate, allDayEndDateExclusive)` interval is authoritative for the
cache reload and the UI membership. The intersection rule is
`eventStart < queryEnd && eventEnd > queryStart`. The rule ignores the compatibility `start` and
`end` instants, because their values depend on the time zone and are no all-day identity.

EventKit returns expanded occurrences from its event predicate. The helper serializes each
occurrence through the same `eventJSON` path, so recurring all-day instances carry the same
optional trusted date metadata. An older payload without it stays on the isolated legacy
compatibility path.

The current provider request protocol carries UTC instants only. So it does not express a
calendar-date query that is independent of the helper time zone. The trusted dates become
authoritative only after the helper returned an event. A future guarantee of inclusion across
time zones needs an additive calendar-date span next to each UTC transport range. RangeLoader
must carry that span through its gap handling, and the EventKit predicate must merge and
deduplicate the results. This migration does not infer that span from time zone offsets.

`fetchEvents` also carries `fetchRequest`:

```json
{
  "instantRange": {"start":"2026-09-10T00:00:00Z","end":"2026-09-11T00:00:00Z"},
  "allDayRange": {"startDate":"2026-09-10","endDateExclusive":"2026-09-11"}
}
```

`instantRange` stays required for the timed-event transport and the cache coverage.
`allDayRange` is optional and has its own half-open calendar-date semantics. The current Swift
helper accepts this forward-compatible request but still uses its established UTC predicate. It
does not claim that the instant range equals the floating all-day inclusion.

### EventKit date-query audit

The helper uses the public EventKit query
`EKEventStore.predicateForEvents(withStart:end:calendars:)`. Its `start` and `end` parameters
are absolute `Date` values. The helper parses the legacy ISO-8601 `start` and `end` request
fields and sends this one predicate. The predicate returns the timed and the all-day occurrences
together. EventKit has no public calendar-date or floating-all-day predicate that reads
`allDayRange`.

A second all-day query needs absolute `Date` bounds in a chosen time zone. That is the offset or
synthetic-midnight approach that this protocol forbids. So the provider-side all-day path waits.
The current one-predicate path needs no merge and no deduplication. If EventKit later gives a
true calendar-date predicate, the two result sets must merge by `eventIdentifier` before the
single `eventJSON` normalization path runs. The existing `calendarItemIdentifier` fallback
stays.

Internally, the editor distinguishes `RelativeBasic`, `AbsoluteBasic` and `Protected` alarms. A
`RelativeBasic` alarm is an editable relative offset in whole minutes. An `AbsoluteBasic` alarm
is a UTC instant without loss and without unsupported provider metadata. Absolute alarms exist
only as a structure: no date or time controls show them yet, and the relative-alarm manager
keeps a collection with one read-only entry. Older cached alarm records and any provider alarm
without explicit editability metadata stay `Protected`.

The start and end fields of the event editor are local wall-clock input. The Rust `Local` time
zone converts them to UTC. Absolute alarms stay canonical UTC instants. A future absolute-alarm
UI must select its input time zone and handle DST gaps and overlaps before it builds the
instant. This protocol infers neither.

## Recurring mutation scopes

A prepared update or delete request can include `recurrenceScope` only as `thisEvent` or
`futureEvents`. A recurring mutation needs a scope before the dispatch. A non-recurring mutation
omits it. Rust sends no other value. The helper reads each value other than `futureEvents` as
`thisEvent`, so an unknown scope changes only the one occurrence. The Rust `RecurrenceMutationScope` maps to
`EKSpan.thisEvent` and `EKSpan.futureEvents` of EventKit at the provider boundary.

The `id` of an `updateEvent` event and of a `deleteEvent` request is the `providerId` of the
event, never its `id`. The `id` of a recurring occurrence (`occ-v1:…`) is a cache key, and its
start can be stale. The helper rejects such an ID with `invalid` and changes nothing.

The helper finds the target event by `eventIdentifier ?? calendarItemIdentifier`, the same value
that `eventJSON` sends as `providerId`. An occurrence matches when its start differs by less
than 1 s from the requested start, because the wire start has whole seconds.

### Recurring all-day identity

The EventKit predicate expansion returns `EKEvent` occurrences. The helper passes each
occurrence through `eventJSON` on its own. If the occurrence is all-day, the existing
`normalizedAllDayDateRange` serializer emits its trusted `allDayStartDate` and
`allDayEndDateExclusive` fields. This holds for weekly and monthly occurrences, also for
intervals across a DST change, without elapsed-hour arithmetic and without a time zone
conversion in Rust.

`updateEvent` also serializes the EventKit object after the save with `EKSpan.thisEvent` or
`EKSpan.futureEvents`. The recurrence scope is no alternate all-day serialization path. The
cache reconciliation stores the same raw payload. If the trusted half-open date interval is
present, the search and the visible-date filters use it. A detached or split series has its
provider event ID as identity. The selection reconciliation uses that stable ID, not the title
or the time.

### `calendar.create`

Creates an event calendar in the selected EventKit source. The request params are
`{"calendar":{"title":"Work","color":"#336699","sourceId":"<EKSource.sourceIdentifier>"}}`. The
title must not be blank. The color is `#RRGGBB`. `sourceId` is mandatory. The helper never
falls back to a source title, the default source or the first writable source. The result is
`CalendarInfo` with its ID, title, color, `sourceId`, permissions and `isDefault`. The stable
errors include `invalid_title`, `invalid_color`, `source_not_found`, `permission_denied` and
`unsupported`.

The service is the only component that links EventKit. The UI model and the cache are
provider-neutral, and the mock backend can drive them.

## Offline conflict-handling audit

The SQLite cache stores the provider event payloads by stable event ID. It uses authoritative
range refreshes after a mutation. It is no authoritative event store and has no mutation queue.
An update or a delete sends the cached event ID to EventKit as it is. A successful provider
response and the following targeted refresh replace the cache state.

EventKit exposes `EKCalendarItem.lastModifiedDate`. The public `saveEvent` and `removeEvent`
APIs accept no expected-version token and no conditional-save precondition. The current IPC
payload does not transport that date. A comparison of a cached timestamp with a separately
fetched timestamp before the save leaves a time-of-check/time-of-use race. It can still
overwrite a newer remote change. So the application advertises no stale-mutation detection and
builds no timestamp-only conflict model.

A future conflict-safe design for offline edits needs an opaque revision or compare-and-save
contract from the provider. A provider operation with an equivalent atomic precondition also
works. The
event payloads and the mutation requests must carry it. Until then, the provider response wins
after each mutation. An authoritative refresh shows a remote deletion. agendr does not recreate
the event locally.

### `calendar.rename`

Renames a calendar by its stable `calendarId`:
`{"calendar":{"calendarId":"<EKCalendar.calendarIdentifier>","title":"Work Renamed"}}`. The
response is the updated provider-neutral `CalendarInfo`. The helper rejects a blank title with
`invalid_title`. If the calendar cannot change, the helper returns `not_found`,
`permission_denied` or `cannot_modify_metadata`. A client must read
`calendar.capabilities.canUpdate` before it calls this method.

### `calendar.setColor`

Changes the display color of a calendar with
`{"calendar":{"calendarId":"<EKCalendar.calendarIdentifier>","color":"#336699"}}`. The response
is the updated `CalendarInfo`. The helper accepts only `#RRGGBB`. A malformed value returns
`invalid_color`. If the calendar cannot change, the helper returns `not_found`,
`permission_denied` or `cannot_modify_metadata`. A client must read
`calendar.capabilities.canChangeColor` before it calls this method.

### `calendar.delete`

Deletes a calendar with `{"calendar":{"calendarId":"<EKCalendar.calendarIdentifier>"}}`. After
EventKit confirms the removal, it returns `{"calendarId":"..."}`. CAUTION: The deletion is
destructive. The UI must ask the user for an explicit confirmation before it calls this method.
The deletion of a calendar is not the deletion of an event. The helper selects no fallback
calendar and no fallback source. Each calendar that is not immutable reports `canDelete`, in
every source. An immutable calendar, for example the birthdays, cannot go. For every other
calendar, EventKit decides. If EventKit rejects the operation, the helper returns
`not_found`, `permission_denied`, `cannot_delete` or `unsupported`. A client must read
`calendar.capabilities.canDelete` before it calls this method.
